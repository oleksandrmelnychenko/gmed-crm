use super::*;

const QUEUE_POLL_SECONDS: u64 = 15;
const QUEUE_BATCH: i64 = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveStatus {
    Clear,
    PossibleMatch,
    Unavailable,
}

#[derive(Debug, Clone, Serialize)]
pub struct LiveCheck {
    pub status: LiveStatus,
    pub list_version_date: Option<NaiveDate>,
}

pub async fn live_check(state: &AppState, subject: Subject) -> Result<LiveCheck, sqlx::Error> {
    let Some(index) = store::active_index(&state.db).await? else {
        return Ok(LiveCheck {
            status: LiveStatus::Unavailable,
            list_version_date: None,
        });
    };
    let shared = index.index.clone();
    let possible = tokio::task::spawn_blocking(move || !shared.screen(&subject).is_empty())
        .await
        .map_err(|error| sqlx::Error::Protocol(format!("sanctions live check: {error}")))?;
    Ok(LiveCheck {
        status: if possible {
            LiveStatus::PossibleMatch
        } else {
            LiveStatus::Clear
        },
        list_version_date: Some(index.list_date),
    })
}

const MANUAL_CHECK_MATCHES: usize = 20;

/// One name against the active list, with the entries it may mean.
pub async fn manual_check(
    state: &AppState,
    subject: Subject,
    bank: bool,
) -> Result<serde_json::Value, sqlx::Error> {
    let Some(index) = store::active_index(&state.db).await? else {
        return Ok(json!({ "status": "unavailable", "list_version_date": null, "matches": [] }));
    };
    let screenable = if bank {
        subject.is_screenable_bank()
    } else {
        subject.is_screenable()
    };
    if !screenable {
        return Ok(json!({
            "status": "too_general",
            "list_version_date": index.list_date,
            "matches": [],
        }));
    }
    let shared = index.index.clone();
    let matches = tokio::task::spawn_blocking(move || {
        let mut found = if bank {
            shared.screen_bank(&subject)
        } else {
            shared.screen(&subject)
        };
        found.sort_by(|left, right| right.score.total_cmp(&left.score));
        found
            .iter()
            .take(MANUAL_CHECK_MATCHES)
            .map(|item| {
                json!({
                    "entry": shared.entry(item.entry_index),
                    "score": item.score,
                    "matched_name": item.matched_name,
                    "dob": item.dob,
                })
            })
            .collect::<Vec<_>>()
    })
    .await
    .map_err(|error| sqlx::Error::Protocol(format!("sanctions manual check: {error}")))?;
    Ok(json!({
        "status": if matches.is_empty() { "clear" } else { "possible_match" },
        "list_version_date": index.list_date,
        "matches": matches,
    }))
}

pub async fn process_queue(state: &AppState) -> Result<usize, sqlx::Error> {
    let items: Vec<(String, Uuid)> = sqlx::query_as(
        r#"DELETE FROM sanctions_screening_queue
           WHERE (subject_type, subject_id) IN (
               SELECT subject_type, subject_id
               FROM sanctions_screening_queue
               ORDER BY queued_at
               LIMIT $1
               FOR UPDATE SKIP LOCKED
           )
           RETURNING subject_type, subject_id"#,
    )
    .bind(QUEUE_BATCH)
    .fetch_all(&state.db)
    .await?;
    if items.is_empty() {
        return Ok(0);
    }
    if store::active_version(&state.db).await?.is_none() {
        return Ok(items.len());
    }
    for (subject_type, subject_id) in &items {
        let result = match subject_type.as_str() {
            "lead" => screen_lead(state, *subject_id).await.map(|_| ()),
            "patient" => screen_patient(state, *subject_id).await.map(|_| ()),
            _ => Ok(()),
        };
        if let Err(error) = result {
            tracing::error!(error = %error, subject_type, subject_id = %subject_id, "Sanctions screening failed; queued again");
            let _ = sqlx::query(
                r#"INSERT INTO sanctions_screening_queue (subject_type, subject_id)
                   VALUES ($1, $2) ON CONFLICT DO NOTHING"#,
            )
            .bind(subject_type)
            .bind(subject_id)
            .execute(&state.db)
            .await;
        }
    }
    Ok(items.len())
}

pub fn spawn_screening_worker(state: AppState) {
    tokio::spawn(async move {
        match enqueue_open_hit_owners(&state.db).await {
            Ok(queued) if queued > 0 => {
                tracing::info!(
                    queued,
                    "Open sanctions hits queued for re-screening at start"
                );
            }
            Ok(_) => {}
            Err(error) => {
                tracing::error!(error = %error, "Queueing open sanctions hits at start failed");
            }
        }
        let mut ticker = tokio::time::interval(Duration::from_secs(QUEUE_POLL_SECONDS));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            ticker.tick().await;
            if let Err(error) = process_queue(&state).await {
                tracing::error!(error = %error, "Sanctions screening queue failed");
            }
        }
    });
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct RescreenReport {
    pub leads: usize,
    pub patients: usize,
    pub new_hits: usize,
    pub errors: usize,
}

pub async fn rescreen_all(state: &AppState) -> Result<RescreenReport, sqlx::Error> {
    let lead_ids: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT id FROM leads
           WHERE qualification_status NOT IN ('converted', 'archived', 'deleted')
             AND COALESCE(failed_outcome_status, 'none') <> 'delete_anonymized'
             AND NOT (first_name = $1 AND last_name = 'Lead')
           UNION
           SELECT DISTINCT lead_id FROM sanctions_hits
           WHERE lead_id IS NOT NULL AND status IN ('open', 'confirmed')"#,
    )
    .bind(crate::routes::leads::ANONYMIZED_FIRST_NAME)
    .fetch_all(&state.db)
    .await?;
    let patient_ids: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT id FROM patients
           WHERE lifecycle_status IN ('active', 'inactive')
             AND NOT (legal_status ? 'anonymized_at')
           UNION
           SELECT DISTINCT patient_id FROM sanctions_hits
           WHERE patient_id IS NOT NULL AND status IN ('open', 'confirmed')"#,
    )
    .fetch_all(&state.db)
    .await?;
    let mut report = RescreenReport::default();
    for lead_id in lead_ids {
        match screen_lead(state, lead_id).await {
            Ok(result) => {
                report.leads += 1;
                report.new_hits += result.new_hits.len();
            }
            Err(error) => {
                report.errors += 1;
                tracing::error!(error = %error, lead_id = %lead_id, "Sanctions re-screening of a lead failed");
            }
        }
    }
    for patient_id in patient_ids {
        match screen_patient(state, patient_id).await {
            Ok(result) => {
                report.patients += 1;
                report.new_hits += result.new_hits.len();
            }
            Err(error) => {
                report.errors += 1;
                tracing::error!(error = %error, patient_id = %patient_id, "Sanctions re-screening of a patient failed");
            }
        }
    }
    Ok(report)
}

pub async fn purge_for_lead_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"DELETE FROM user_notifications
           WHERE entity_type = $2
             AND entity_id IN (
                 SELECT h.id FROM sanctions_hits h
                 WHERE h.lead_id = $1
                    OR h.patient_id = (
                        SELECT l.prospect_patient_id FROM leads l
                        WHERE l.id = $1 AND l.converted_patient_id IS NULL
                    )
             )"#,
    )
    .bind(lead_id)
    .bind(HIT_ENTITY_TYPE)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        r#"DELETE FROM sanctions_hits
           WHERE lead_id = $1
              OR patient_id = (
                  SELECT l.prospect_patient_id FROM leads l
                  WHERE l.id = $1 AND l.converted_patient_id IS NULL
              )"#,
    )
    .bind(lead_id)
    .execute(&mut **tx)
    .await?;
    sqlx::query("DELETE FROM sanctions_country_overrides WHERE lead_id = $1")
        .bind(lead_id)
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "DELETE FROM sanctions_screening_queue WHERE subject_type = 'lead' AND subject_id = $1",
    )
    .bind(lead_id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub async fn purge_for_relations_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    relation_ids: &[Uuid],
) -> Result<(), sqlx::Error> {
    if relation_ids.is_empty() {
        return Ok(());
    }
    let subject_refs: Vec<String> = relation_ids.iter().map(Uuid::to_string).collect();
    sqlx::query(
        r#"DELETE FROM user_notifications
           WHERE entity_type = $2
             AND entity_id IN (
                 SELECT h.id FROM sanctions_hits h
                 WHERE h.subject_kind = 'patient_relation' AND h.subject_ref = ANY($1)
             )"#,
    )
    .bind(&subject_refs)
    .bind(HIT_ENTITY_TYPE)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "DELETE FROM sanctions_hits WHERE subject_kind = 'patient_relation' AND subject_ref = ANY($1)",
    )
    .bind(&subject_refs)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub async fn purge_for_patient_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"DELETE FROM user_notifications
           WHERE entity_type = $2
             AND entity_id IN (SELECT id FROM sanctions_hits WHERE patient_id = $1)"#,
    )
    .bind(patient_id)
    .bind(HIT_ENTITY_TYPE)
    .execute(&mut **tx)
    .await?;
    sqlx::query("DELETE FROM sanctions_hits WHERE patient_id = $1")
        .bind(patient_id)
        .execute(&mut **tx)
        .await?;
    sqlx::query("DELETE FROM sanctions_country_overrides WHERE patient_id = $1")
        .bind(patient_id)
        .execute(&mut **tx)
        .await?;
    sqlx::query(
        "DELETE FROM sanctions_screening_queue WHERE subject_type = 'patient' AND subject_id = $1",
    )
    .bind(patient_id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
