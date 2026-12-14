use super::*;

pub fn screen_subject(
    index: &crate::sanctions::matching::SanctionsIndex,
    record: &SubjectRecord,
) -> Vec<Match> {
    if record.kind == SubjectKind::LeadBank {
        index.screen_bank(&record.subject)
    } else {
        index.screen(&record.subject)
    }
}

pub fn subject_fingerprint(subject: &Subject) -> String {
    let mut tokens: Vec<String> = name_tokens(&format!(
        "{} {} {}",
        subject.first_name,
        subject.middle_name.as_deref().unwrap_or_default(),
        subject.last_name
    ))
    .into_iter()
    .map(|token| token.canon)
    .collect();
    tokens.sort();
    let mut citizenships = subject.citizenships.clone();
    citizenships.sort();
    let material = json!({
        "tokens": tokens,
        "dob": subject.date_of_birth,
        "citizenships": citizenships,
        "organisation": subject.organisation,
    });
    hex::encode(Sha256::digest(material.to_string().as_bytes()))
}

pub fn entry_fingerprint(entry: &ListEntry) -> String {
    let mut names: Vec<String> = entry.names.iter().map(|name| name.display()).collect();
    names.sort();
    let mut citizenships = entry.citizenships.clone();
    citizenships.sort();
    let material = json!({
        "names": names,
        "birth_dates": entry.birth_dates,
        "citizenships": citizenships,
    });
    hex::encode(Sha256::digest(material.to_string().as_bytes()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    Lead(Uuid),
    Patient(Uuid),
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ScreenReport {
    pub list_version_date: Option<NaiveDate>,
    pub new_hits: Vec<Uuid>,
}

pub async fn screen_lead(state: &AppState, lead_id: Uuid) -> Result<ScreenReport, sqlx::Error> {
    let Some(index) = store::active_index(&state.db).await? else {
        return Ok(ScreenReport::default());
    };
    let subjects = load_lead_subjects(&state.db, lead_id)
        .await?
        .map(|lead| lead.subjects)
        .unwrap_or_default();
    let report = screen_owner(state, &index, Owner::Lead(lead_id), subjects).await?;
    let mut tx = state.db.begin().await?;
    crate::risk::store::reassess(&mut tx, lead_id, crate::risk::store::Cause::Screening, None)
        .await?;
    tx.commit().await?;
    Ok(report)
}

pub async fn screen_patient(
    state: &AppState,
    patient_id: Uuid,
) -> Result<ScreenReport, sqlx::Error> {
    let Some(index) = store::active_index(&state.db).await? else {
        return Ok(ScreenReport::default());
    };
    let subjects = load_patient_subjects(&state.db, patient_id).await?;
    screen_owner(state, &index, Owner::Patient(patient_id), subjects).await
}

async fn compute_matches(
    index: &ActiveIndex,
    subjects: Vec<SubjectRecord>,
) -> Result<Vec<(SubjectRecord, Vec<(ListEntry, Match)>)>, sqlx::Error> {
    let index = index.index.clone();
    tokio::task::spawn_blocking(move || {
        subjects
            .into_iter()
            .map(|record| {
                let matches = screen_subject(&index, &record)
                    .into_iter()
                    .map(|found| (index.entry(found.entry_index).clone(), found))
                    .collect();
                (record, matches)
            })
            .collect()
    })
    .await
    .map_err(|error| sqlx::Error::Protocol(format!("sanctions screening task: {error}")))
}

struct ExistingHit {
    id: Uuid,
    key: (String, String, String),
    status: String,
    subject_fingerprint: String,
    entry_fingerprint: String,
    score: f64,
}

pub const HIT_STATUS_NO_LONGER_MATCHES: &str = "no_longer_matches";
pub const NO_LONGER_MATCHES_REASON: &str =
    "Automatically closed: the unchanged subject no longer matches the active list";

pub fn closes_as_no_longer_matching(
    status: &str,
    hit_subject_fingerprint: &str,
    current: Option<&str>,
    found_again: bool,
) -> bool {
    status == "open" && !found_again && current == Some(hit_subject_fingerprint)
}

#[derive(Debug, Clone)]
pub struct LeadHit {
    pub kind: String,
    pub logical_id: String,
    pub subject_fingerprint: String,
    pub entry_fingerprint: String,
    pub status: String,
}

pub fn covered_by_lead_hit(
    kind: SubjectKind,
    logical_id: &str,
    subject_fingerprint: &str,
    entry_fingerprint: &str,
    lead_hits: &[LeadHit],
) -> bool {
    let kinds: &[&str] = match kind {
        SubjectKind::Patient => &["lead_patient"],
        SubjectKind::LeadPatient => &["patient", "lead_patient"],
        SubjectKind::PayerContact => &["lead_payer", "lead_recipient", "payer_contact"],
        SubjectKind::PatientRelation => &["lead_guardian"],
        SubjectKind::LeadGuardian => &["lead_guardian", "patient_relation"],
        _ => return false,
    };
    lead_hits.iter().any(|hit| {
        kinds.contains(&hit.kind.as_str())
            && hit.logical_id == logical_id
            && hit.subject_fingerprint == subject_fingerprint
            && match hit.status.as_str() {
                "false_positive" => hit.entry_fingerprint == entry_fingerprint,
                "open" | "confirmed" => kind == SubjectKind::PayerContact,
                _ => false,
            }
    })
}

async fn screen_owner(
    state: &AppState,
    index: &ActiveIndex,
    owner: Owner,
    subjects: Vec<SubjectRecord>,
) -> Result<ScreenReport, sqlx::Error> {
    let computed = compute_matches(index, subjects).await?;
    let (owner_column, owner_id) = match owner {
        Owner::Lead(id) => ("lead_id", id),
        Owner::Patient(id) => ("patient_id", id),
    };

    let mut tx = state.db.begin().await?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT id, subject_kind, subject_ref, list_logical_id, status,
                  subject_fingerprint, entry_fingerprint, score
           FROM sanctions_hits
           WHERE {owner_column} = $1
           FOR UPDATE"#
    )))
    .bind(owner_id)
    .fetch_all(&mut *tx)
    .await?;
    let mut existing = Vec::with_capacity(rows.len());
    for row in rows {
        existing.push(ExistingHit {
            id: row.try_get("id")?,
            key: (
                row.try_get("subject_kind")?,
                row.try_get("subject_ref")?,
                row.try_get("list_logical_id")?,
            ),
            status: row.try_get("status")?,
            subject_fingerprint: row.try_get("subject_fingerprint")?,
            entry_fingerprint: row.try_get("entry_fingerprint")?,
            score: row.try_get("score")?,
        });
    }

    let lead_hits: Vec<LeadHit> = match owner {
        Owner::Patient(patient_id) => {
            sqlx::query_as::<_, (String, String, String, String, String)>(
                r#"SELECT h.subject_kind, h.list_logical_id, h.subject_fingerprint,
                          h.entry_fingerprint, h.status
                   FROM sanctions_hits h
                   JOIN leads l ON l.id = h.lead_id
                   WHERE l.converted_patient_id = $1 OR l.prospect_patient_id = $1"#,
            )
            .bind(patient_id)
            .fetch_all(&mut *tx)
            .await?
            .into_iter()
            .map(
                |(kind, logical_id, subject_fingerprint, entry_fingerprint, status)| LeadHit {
                    kind,
                    logical_id,
                    subject_fingerprint,
                    entry_fingerprint,
                    status,
                },
            )
            .collect()
        }
        Owner::Lead(lead_id) => sqlx::query_as::<_, (String, String, String, String, String)>(
            r#"WITH owner AS (
                   SELECT COALESCE(prospect_patient_id, repeat_patient_id, converted_patient_id) AS patient_id
                   FROM leads WHERE id = $1
               )
               SELECT h.subject_kind, h.list_logical_id, h.subject_fingerprint,
                      h.entry_fingerprint, h.status
               FROM sanctions_hits h, owner o
               WHERE o.patient_id IS NOT NULL
                 AND (h.patient_id = o.patient_id
                      OR h.lead_id IN (SELECT l.id FROM leads l
                                       WHERE l.id <> $1
                                         AND o.patient_id IN (l.prospect_patient_id,
                                                              l.repeat_patient_id,
                                                              l.converted_patient_id)))"#,
        )
        .bind(lead_id)
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(
            |(kind, logical_id, subject_fingerprint, entry_fingerprint, status)| LeadHit {
                kind,
                logical_id,
                subject_fingerprint,
                entry_fingerprint,
                status,
            },
        )
        .collect(),
    };

    let current_fingerprints: HashMap<(String, String), String> = computed
        .iter()
        .map(|(record, _)| {
            (
                (record.kind.as_str().to_string(), record.subject_ref.clone()),
                subject_fingerprint(&record.subject),
            )
        })
        .collect();
    let mut seen: HashSet<(String, String, String)> = HashSet::new();
    let mut new_hits = Vec::new();
    for (record, matches) in computed {
        let subject_fp = subject_fingerprint(&record.subject);
        for (entry, found) in matches {
            let key = (
                record.kind.as_str().to_string(),
                record.subject_ref.clone(),
                entry.logical_id.clone(),
            );
            seen.insert(key.clone());
            let entry_fp = entry_fingerprint(&entry);
            let same_key: Vec<&ExistingHit> =
                existing.iter().filter(|hit| hit.key == key).collect();
            let details = json!({
                "score": found.score,
                "name_score": found.name_score,
                "matched_name": found.matched_name,
                "dob": found.dob,
                "citizenship": found.citizenship,
            });
            let entry_json = serde_json::to_value(&entry)
                .map_err(|error| sqlx::Error::Protocol(format!("serialize entry: {error}")))?;

            if let Some(open) = same_key.iter().find(|hit| hit.status == "open") {
                sqlx::query(
                    r#"UPDATE sanctions_hits
                       SET score = $2, match_details = $3, list_version_id = $4,
                           list_entry = $5, entry_fingerprint = $6,
                           subject_snapshot = $7, subject_fingerprint = $8,
                           still_matches = true, last_screened_at = now(), updated_at = now()
                       WHERE id = $1"#,
                )
                .bind(open.id)
                .bind(found.score)
                .bind(&details)
                .bind(index.version_id)
                .bind(&entry_json)
                .bind(&entry_fp)
                .bind(record.snapshot())
                .bind(&subject_fp)
                .execute(&mut *tx)
                .await?;
                continue;
            }
            let decided = same_key.iter().find(|hit| {
                hit.status == "confirmed"
                    || (hit.status == "false_positive"
                        && hit.subject_fingerprint == subject_fp
                        && hit.entry_fingerprint == entry_fp)
            });
            if let Some(decided) = decided {
                sqlx::query(
                    r#"UPDATE sanctions_hits
                       SET still_matches = true, last_screened_at = now(), updated_at = now()
                       WHERE id = $1"#,
                )
                .bind(decided.id)
                .execute(&mut *tx)
                .await?;
                continue;
            }
            if covered_by_lead_hit(
                record.kind,
                &entry.logical_id,
                &subject_fp,
                &entry_fp,
                &lead_hits,
            ) {
                continue;
            }

            let (lead_id, patient_id) = match owner {
                Owner::Lead(id) => (Some(id), None),
                Owner::Patient(id) => (None, Some(id)),
            };
            let inserted: Option<Uuid> = sqlx::query_scalar(
                r#"INSERT INTO sanctions_hits
                       (subject_kind, lead_id, patient_id, subject_ref, subject_snapshot,
                        subject_fingerprint, list_version_id, list_logical_id, list_entry,
                        entry_fingerprint, score, match_details)
                   VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
                   ON CONFLICT DO NOTHING
                   RETURNING id"#,
            )
            .bind(record.kind.as_str())
            .bind(lead_id)
            .bind(patient_id)
            .bind(&record.subject_ref)
            .bind(record.snapshot())
            .bind(&subject_fp)
            .bind(index.version_id)
            .bind(&entry.logical_id)
            .bind(&entry_json)
            .bind(&entry_fp)
            .bind(found.score)
            .bind(&details)
            .fetch_optional(&mut *tx)
            .await?;
            if let Some(hit_id) = inserted {
                audit::write_in_transaction(
                    &mut tx,
                    &audit::domain_event(
                        "sanctions_hit_created",
                        None,
                        HIT_ENTITY_TYPE,
                        Some(hit_id),
                        json!({
                            "subject_kind": record.kind.as_str(),
                            "lead_id": lead_id,
                            "patient_id": patient_id,
                            "list_version_id": index.version_id,
                            "list_logical_id": entry.logical_id,
                            "eu_reference": entry.eu_reference,
                            "score": found.score,
                        }),
                    ),
                )
                .await?;
                new_hits.push(hit_id);
            }
        }
    }

    let mut auto_closed = 0usize;
    for hit in &existing {
        let found_again = seen.contains(&hit.key);
        let current = current_fingerprints
            .get(&(hit.key.0.clone(), hit.key.1.clone()))
            .map(String::as_str);
        if closes_as_no_longer_matching(&hit.status, &hit.subject_fingerprint, current, found_again)
        {
            close_no_longer_matching(&mut tx, hit, owner, index.version_id).await?;
            auto_closed += 1;
            continue;
        }
        if matches!(hit.status.as_str(), "open" | "confirmed") && !found_again {
            sqlx::query(
                r#"UPDATE sanctions_hits
                   SET still_matches = false, last_screened_at = now(), updated_at = now()
                   WHERE id = $1"#,
            )
            .bind(hit.id)
            .execute(&mut *tx)
            .await?;
        }
    }
    if auto_closed > 0
        && let Owner::Patient(patient_id) = owner
    {
        let leads: Vec<Uuid> = sqlx::query_scalar(
            r#"SELECT id FROM leads
               WHERE prospect_patient_id = $1 OR converted_patient_id = $1"#,
        )
        .bind(patient_id)
        .fetch_all(&mut *tx)
        .await?;
        for lead_id in leads {
            crate::risk::store::reassess(
                &mut tx,
                lead_id,
                crate::risk::store::Cause::Screening,
                None,
            )
            .await?;
        }
    }
    tx.commit().await?;

    if !new_hits.is_empty() {
        notify_ceo_about_hits(state, &new_hits).await;
    }
    Ok(ScreenReport {
        list_version_date: Some(index.list_date),
        new_hits,
    })
}

async fn close_no_longer_matching(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    hit: &ExistingHit,
    owner: Owner,
    list_version_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"UPDATE sanctions_hits
           SET status = $2, decided_at = now(), decided_by = NULL, decision_reason = $3,
               still_matches = false, last_screened_at = now(), updated_at = now()
           WHERE id = $1 AND status = 'open'"#,
    )
    .bind(hit.id)
    .bind(HIT_STATUS_NO_LONGER_MATCHES)
    .bind(NO_LONGER_MATCHES_REASON)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "UPDATE user_notifications SET is_read = true WHERE entity_type = $1 AND entity_id = $2",
    )
    .bind(HIT_ENTITY_TYPE)
    .bind(hit.id)
    .execute(&mut **tx)
    .await?;
    let (lead_id, patient_id) = match owner {
        Owner::Lead(id) => (Some(id), None),
        Owner::Patient(id) => (None, Some(id)),
    };
    audit::write_in_transaction(
        tx,
        &audit::domain_event(
            "sanctions_hit_auto_closed",
            None,
            HIT_ENTITY_TYPE,
            Some(hit.id),
            json!({
                "status": HIT_STATUS_NO_LONGER_MATCHES,
                "subject_kind": hit.key.0,
                "lead_id": lead_id,
                "patient_id": patient_id,
                "list_logical_id": hit.key.2,
                "list_version_id": list_version_id,
                "old_score": hit.score,
            }),
        ),
    )
    .await
}

pub async fn enqueue_open_hit_owners(db: &gmed_db::DbPool) -> Result<u64, sqlx::Error> {
    let queued = sqlx::query(
        r#"INSERT INTO sanctions_screening_queue (subject_type, subject_id)
           SELECT DISTINCT 'lead', lead_id FROM sanctions_hits
           WHERE status = 'open' AND lead_id IS NOT NULL
           UNION
           SELECT DISTINCT 'patient', patient_id FROM sanctions_hits
           WHERE status = 'open' AND patient_id IS NOT NULL
           ON CONFLICT (subject_type, subject_id) DO NOTHING"#,
    )
    .execute(db)
    .await?;
    Ok(queued.rows_affected())
}

async fn notify_ceo_about_hits(state: &AppState, hits: &[Uuid]) {
    let recipients: Vec<Uuid> = match sqlx::query_scalar(
        "SELECT id FROM users WHERE is_active = true AND role = 'ceo' ORDER BY created_at",
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(recipients) => recipients,
        Err(error) => {
            tracing::error!(error = %error, "Load CEO recipients for sanctions hits");
            return;
        }
    };
    for hit_id in hits {
        for recipient in &recipients {
            let inserted: Result<Uuid, sqlx::Error> = sqlx::query_scalar(
                r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
                   VALUES ($1, $2, 'Possible EU sanctions list match',
                           'Review the possible match on the sanctions page.', $3, $4)
                   RETURNING id"#,
            )
            .bind(recipient)
            .bind(POSSIBLE_MATCH_NOTIFICATION_KIND)
            .bind(HIT_ENTITY_TYPE)
            .bind(hit_id)
            .fetch_one(&state.db)
            .await;
            match inserted {
                Ok(notification_id) => {
                    crate::realtime::publish_notification_event(
                        state,
                        *recipient,
                        "notification.created",
                        Some(notification_id),
                        json!({ "entity_type": HIT_ENTITY_TYPE, "entity_id": hit_id }),
                    )
                    .await;
                }
                Err(error) => {
                    tracing::error!(error = %error, hit_id = %hit_id, "Notify CEO about sanctions hit");
                }
            }
        }
    }
}
