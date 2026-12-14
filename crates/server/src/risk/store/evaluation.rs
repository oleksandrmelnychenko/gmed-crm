use super::*;

pub async fn preview(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<(Vec<Fired>, Score, RiskConfig)>, sqlx::Error> {
    let config = load_config(conn).await?;
    let Some((fired, score)) = preview_with_config(conn, lead_id, &config).await? else {
        return Ok(None);
    };
    Ok(Some((fired, score, config)))
}

pub async fn preview_with_config(
    conn: &mut PgConnection,
    lead_id: Uuid,
    config: &RiskConfig,
) -> Result<Option<(Vec<Fired>, Score)>, sqlx::Error> {
    let Some(inputs) = crate::risk::inputs::load_with_config(conn, lead_id, config).await? else {
        return Ok(None);
    };
    let fired = inputs.sent_evaluation(config);
    let score = crate::risk::score_fired(&fired, config);
    Ok(Some((fired, score)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PayerFormPreview {
    pub level: i16,
    pub organisation_follow_up: bool,
}

pub async fn payer_form_preview(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<PayerFormPreview, sqlx::Error> {
    let Some(stored) = load(conn, lead_id).await?.filter(Assessment::started) else {
        return Ok(PayerFormPreview {
            level: 1,
            organisation_follow_up: false,
        });
    };
    let config = load_config(conn).await?;
    let Some(inputs) = crate::risk::inputs::load_with_payer_draft(conn, lead_id).await? else {
        return Ok(PayerFormPreview {
            level: stored.level(),
            organisation_follow_up: block_open(conn, lead_id, "E").await?,
        });
    };
    let merged = merge_pending(
        &crate::risk::cap_to_config(&stored.triggers, &config),
        &inputs.sent_evaluation(&config),
        Utc::now(),
        &inputs.t16_kept_for(),
        &inputs.pending_unsent,
    );
    let level = score(&merged.triggers, &config).level.max(stored.level());
    let decided =
        matches!(stored.status.as_str(), STATUS_RELEASED | STATUS_REJECTED) && !merged.raised;
    let organisation_follow_up = !decided
        && block_states(
            &merged.triggers,
            level,
            &stored.requested_blocks,
            &config,
            &BlockAnswers::default(),
        )
        .get("E")
        .is_some_and(|state| state.open);
    Ok(PayerFormPreview {
        level,
        organisation_follow_up,
    })
}

pub async fn reassess(
    conn: &mut PgConnection,
    lead_id: Uuid,
    cause: Cause,
    actor: Option<Uuid>,
) -> Result<Option<Assessment>, sqlx::Error> {
    let Some(stored) = load_for_update(conn, lead_id).await? else {
        return Ok(None);
    };
    if !stored.started() {
        return Ok(Some(stored));
    }
    evaluate_and_store(conn, stored, cause, actor, false)
        .await
        .map(Some)
}

pub async fn start(
    conn: &mut PgConnection,
    lead_id: Uuid,
    cause: Cause,
    actor: Option<Uuid>,
    restart_grandfathered: bool,
) -> Result<Option<Assessment>, sqlx::Error> {
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM leads WHERE id = $1)")
        .bind(lead_id)
        .fetch_one(&mut *conn)
        .await?;
    if !exists {
        return Ok(None);
    }
    sqlx::query(
        r#"INSERT INTO lead_risk_assessments (lead_id, started_at, status)
           VALUES ($1, NULL, 'clear')
           ON CONFLICT (lead_id) DO NOTHING"#,
    )
    .bind(lead_id)
    .execute(&mut *conn)
    .await?;
    let Some(stored) = load_for_update(conn, lead_id).await? else {
        return Ok(None);
    };
    if stored.started() {
        return evaluate_and_store(conn, stored, cause, actor, false)
            .await
            .map(Some);
    }
    if stored.status == STATUS_GRANDFATHERED && !restart_grandfathered {
        return Ok(Some(stored));
    }
    evaluate_and_store(conn, stored, cause, actor, true)
        .await
        .map(Some)
}

pub async fn ensure_started(
    conn: &mut PgConnection,
    lead_id: Uuid,
    cause: Cause,
    actor: Option<Uuid>,
) -> Result<Option<Assessment>, sqlx::Error> {
    start(conn, lead_id, cause, actor, false).await
}

const REPRESENTATIVE_PRINT: &str = "representative:";

pub(super) fn upgraded_release(released: &str, current: &str) -> String {
    released
        .split(',')
        .filter(|part| !part.is_empty() && !part.starts_with(REPRESENTATIVE_PRINT))
        .chain(
            current
                .split(',')
                .filter(|part| part.starts_with(REPRESENTATIVE_PRINT)),
        )
        .collect::<Vec<_>>()
        .join(",")
}

async fn never_sent_triggers(
    conn: &mut PgConnection,
    lead_id: Uuid,
    triggers: &[Sticky],
    inputs: &Inputs,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    let mut found = Vec::new();
    for trigger in triggers {
        let Some(inactive_since) = trigger.inactive_since else {
            continue;
        };
        if trigger.active
            || !matches!(trigger.key.as_str(), "T14" | "T15")
            || !matches!(
                trigger.subject.as_str(),
                crate::risk::SUBJECT_PATIENT | crate::risk::SUBJECT_REPRESENTATIVE
            )
            || inputs.pending(&trigger.key, &trigger.subject)
        {
            continue;
        }
        let never_sent: bool = sqlx::query_scalar(
            r#"SELECT EXISTS (
                   SELECT 1 FROM lead_risk_events e
                   WHERE e.lead_id = $1 AND e.kind = 'raised' AND e.cause = 'cabinet'
                     AND e.at BETWEEN $2 - interval '1 minute' AND $2
                     AND e.triggers @> jsonb_build_array(
                         jsonb_build_object('key', $4::text, 'subject', $5::text))
               ) AND NOT EXISTS (
                   SELECT 1 FROM (
                       SELECT l.portal_submitted_at AS at FROM leads l WHERE l.id = $1
                       UNION ALL
                       SELECT ra.follow_up_answered_at FROM lead_risk_assessments ra
                       WHERE ra.lead_id = $1
                       UNION ALL
                       SELECT e.at FROM lead_risk_events e
                       WHERE e.lead_id = $1
                         AND (e.kind = 'follow_up_answered'
                              OR (e.kind = 'started' AND e.cause = 'cabinet'))
                       UNION ALL
                       SELECT a.created_at FROM audit_log a
                       WHERE a.entity_type = 'lead' AND a.entity_id = $1
                         AND a.action = 'lead_portal_submit'
                   ) sends
                   WHERE sends.at >= $2 - interval '5 seconds' AND sends.at < $3
               )"#,
        )
        .bind(lead_id)
        .bind(trigger.first_fired_at)
        .bind(inactive_since)
        .bind(&trigger.key)
        .bind(&trigger.subject)
        .fetch_one(&mut *conn)
        .await?;
        if never_sent {
            found.push((trigger.key.clone(), trigger.subject.clone()));
        }
    }
    Ok(found)
}

async fn evaluate_and_store(
    conn: &mut PgConnection,
    stored: Assessment,
    cause: Cause,
    actor: Option<Uuid>,
    starting: bool,
) -> Result<Assessment, sqlx::Error> {
    let lead_id = stored.lead_id;
    let config = load_config(conn).await?;
    let Some(inputs) = crate::risk::inputs::load(conn, lead_id).await? else {
        return Ok(stored);
    };
    let now = Utc::now();
    let live = inputs.sent_evaluation(&config);
    let previous_triggers = if starting {
        Vec::new()
    } else {
        crate::risk::cap_to_config(&stored.triggers, &config)
    };
    let mut merged = merge_pending(
        &previous_triggers,
        &live,
        now,
        &inputs.t16_kept_for(),
        &inputs.pending_unsent,
    );
    let never_sent = never_sent_triggers(conn, lead_id, &merged.triggers, &inputs).await?;
    if !never_sent.is_empty() {
        merged.triggers.retain(|trigger| {
            !never_sent
                .iter()
                .any(|(key, subject)| trigger.key == *key && trigger.subject == *subject)
        });
        merged
            .withdrawn
            .extend(never_sent.into_iter().map(|(key, _)| key));
    }
    let score = score(&merged.triggers, &config);
    let representative_country_ids =
        representative_ids(&inputs, &config, &stored.representative_country_ids);
    let mut print = fingerprint(&merged.triggers);
    let mut legacy_print = print.clone();
    let mut print_before_answers = print.clone();
    for person in inputs
        .representatives
        .iter()
        .filter(|person| representative_country_ids.contains(&person.id))
    {
        use sha2::{Digest, Sha256};
        let digest = hex::encode(Sha256::digest(person.identity_fingerprint.as_bytes()));
        print.push_str(&format!(",{REPRESENTATIVE_PRINT}{}:{digest}", person.id));
        print_before_answers.push_str(&format!(",{REPRESENTATIVE_PRINT}{}:{digest}", person.id));
        let legacy = hex::encode(Sha256::digest(
            format!("{}:{}", person.legacy_identity_fingerprint, person.fields).as_bytes(),
        ));
        legacy_print.push_str(&format!(",{REPRESENTATIVE_PRINT}{}:{legacy}", person.id));
    }
    for person in &inputs.representatives {
        for key in ["pep_self", "pep_related", "sanctions_links"] {
            if person.fields[key] == true {
                print.push_str(&format!(",{REPRESENTATIVE_PRINT}{}:{key}", person.id));
            }
        }
    }
    let released_print = stored.released_fingerprint.as_deref().unwrap_or("");
    let released_before_answers =
        !released_print.contains(":pep_") && !released_print.contains(":sanctions_links");
    let release_upgraded = stored.status == STATUS_RELEASED
        && !within_release(&print, released_print)
        && (within_release(&legacy_print, released_print)
            || (released_before_answers && within_release(&print_before_answers, released_print)));
    let mut answers = load_block_answers(conn, lead_id, &inputs, None).await?;
    answers.representatives = representative_questions(&inputs, &representative_country_ids);
    let states = block_states(
        &merged.triggers,
        score.level,
        &stored.requested_blocks,
        &config,
        &answers,
    );
    let country_answers_pending = ["F", "R"].iter().any(|block| {
        states
            .get(block)
            .is_some_and(|state| state.open && !state.missing.is_empty())
    });
    let pending = pending_proposal_id(conn, lead_id).await?;
    let status: String = if starting {
        computed_status(score.level, &states).to_string()
    } else if stored.status == STATUS_REJECTED {
        STATUS_REJECTED.to_string()
    } else if stored.status == STATUS_RELEASED
        && (within_release(&print, released_print) || release_upgraded)
    {
        STATUS_RELEASED.to_string()
    } else if pending.is_some() {
        STATUS_PROPOSED.to_string()
    } else {
        computed_status(score.level, &states).to_string()
    };
    let started_at = if starting {
        Some(now)
    } else {
        stored.started_at
    };
    let changed = starting
        || merged.triggers != stored.triggers
        || score != stored.score
        || status != stored.status
        || config.version != stored.config_version
        || print != stored.fingerprint
        || representative_country_ids != stored.representative_country_ids
        || country_answers_pending != stored.country_answers_pending;
    if !changed {
        return Ok(stored);
    }
    let released_fingerprint = if status == STATUS_RELEASED && release_upgraded {
        Some(upgraded_release(released_print, &print))
    } else if status == STATUS_RELEASED {
        stored.released_fingerprint.clone()
    } else {
        None
    };
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"UPDATE lead_risk_assessments
           SET started_at = $2, config_version = $3, patient_points = $4, payer_points = $5,
               points = $6, knockout = $7, level = $8, triggers = $9, fingerprint = $10,
               status = $11, released_fingerprint = $12, representative_country_ids = $13,
               country_answers_pending = $14, updated_at = now()
           WHERE lead_id = $1
           RETURNING {ASSESSMENT_COLUMNS}"#
    )))
    .bind(lead_id)
    .bind(started_at)
    .bind(config.version)
    .bind(score.patient_points)
    .bind(score.payer_points)
    .bind(score.points)
    .bind(score.knockout)
    .bind(score.level)
    .bind(triggers_json(&merged.triggers))
    .bind(&print)
    .bind(&status)
    .bind(&released_fingerprint)
    .bind(&representative_country_ids)
    .bind(country_answers_pending)
    .fetch_one(&mut *conn)
    .await?;
    let updated = Assessment::from_row(&row);
    if starting {
        write_event(
            conn,
            lead_id,
            "started",
            &score,
            &merged.triggers,
            &status,
            cause,
            actor,
        )
        .await?;
    } else {
        if merged.raised {
            write_event(
                conn,
                lead_id,
                "raised",
                &score,
                &merged.triggers,
                &status,
                cause,
                actor,
            )
            .await?;
        }
        if !merged.withdrawn.is_empty() {
            write_event(
                conn,
                lead_id,
                "trigger_withdrawn",
                &score,
                &merged.triggers,
                &status,
                cause,
                actor,
            )
            .await?;
        }
        if status != stored.status {
            write_event(
                conn,
                lead_id,
                "status",
                &score,
                &merged.triggers,
                &status,
                cause,
                actor,
            )
            .await?;
        }
    }
    let became_review = status == STATUS_REVIEW && (starting || stored.status != STATUS_REVIEW);
    if became_review {
        let reviewers = reviewer_ids(conn, &config).await?;
        notify(
            conn,
            &reviewers,
            lead_id,
            NOTIFY_REVIEW_REQUIRED,
            "Risk review required",
        )
        .await?;
    }
    Ok(updated)
}

pub async fn follow_up_answered(
    conn: &mut PgConnection,
    lead_id: Uuid,
    actor: Uuid,
) -> Result<Option<Assessment>, sqlx::Error> {
    let Some(stored) = load_for_update(conn, lead_id).await? else {
        return Ok(None);
    };
    let answered_at = crate::routes::lead_portal_intake::portal_update_time(&mut *conn).await?;
    sqlx::query(
        "UPDATE lead_risk_assessments SET follow_up_answered_at = $2, updated_at = now() WHERE lead_id = $1",
    )
    .bind(lead_id)
    .bind(answered_at)
    .execute(&mut *conn)
    .await?;
    write_event(
        conn,
        lead_id,
        "follow_up_answered",
        &stored.score,
        &stored.triggers,
        &stored.status,
        Cause::Cabinet,
        Some(actor),
    )
    .await?;
    reassess(conn, lead_id, Cause::Cabinet, Some(actor)).await
}
