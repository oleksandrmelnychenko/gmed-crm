use super::*;

#[derive(Default, Clone, Copy, Debug)]
pub struct MedicationExpiryRunSummary {
    pub events_created: u64,
    pub notifications_created: u64,
}

const MEDICATION_EXPIRY_CHECK_INTERVAL_SECS: u64 = 6 * 60 * 60;

struct PatientMedicationExpiryCandidate {
    patient_medication_id: Uuid,
    patient_id: Uuid,
    patient_code: String,
    patient_name: String,
    medication_name: String,
    expiry_date: chrono::NaiveDate,
}

async fn resolve_medication_expiry_notification_recipients(
    state: &AppState,
    patient_id: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let assigned: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT pa.user_id
           FROM patient_assignments pa
           JOIN users u ON u.id = pa.user_id
           WHERE pa.patient_id = $1
             AND pa.revoked_at IS NULL
             AND u.is_active = true
             AND u.role = 'patient_manager'
           ORDER BY pa.assigned_at"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await?;
    let assigned: Vec<Uuid> =
        crate::access::retain_notification_recipients(&state.db, &assigned, patient_id, None)
            .await?;

    if !assigned.is_empty() {
        return Ok(assigned);
    }

    let fallback: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT id
           FROM users
           WHERE is_active = true
             AND role IN ('ceo', 'ceo_assistant')
           ORDER BY CASE role
               WHEN 'ceo' THEN 0
               ELSE 1
           END,
           created_at"#,
    )
    .fetch_all(&state.db)
    .await?;
    let fallback =
        crate::access::retain_notification_recipients(&state.db, &fallback, patient_id, None)
            .await?;

    Ok(fallback.into_iter().take(1).collect())
}

async fn load_patient_medication_expiry_candidates(
    state: &AppState,
    today: chrono::NaiveDate,
) -> Result<Vec<PatientMedicationExpiryCandidate>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT m.id AS patient_medication_id,
                  m.patient_id,
                  p.patient_id AS patient_code,
                  p.first_name,
                  p.last_name,
                  m.handelsname,
                  m.wirkstoff,
                  m.einnahme_bis::date AS expiry_date
           FROM patient_medications m
           JOIN patients p ON p.id = m.patient_id
           LEFT JOIN medication_expiry_events mee
                  ON mee.patient_medication_id = m.id
                 AND (
                     mee.status = 'pending_confirmation'
                     OR (mee.status = 'confirmed' AND mee.expiry_date = m.einnahme_bis::date)
                 )
           WHERE m.category = 'dauer'
             AND m.status = 'aktiv'
             AND m.superseded_at IS NULL
             AND p.is_active = true
             AND COALESCE(p.lifecycle_status, 'active') = 'active'
             AND m.einnahme_bis ~ '^\d{4}-\d{2}-\d{2}$'
             AND m.einnahme_bis::date < $1
             AND mee.id IS NULL
           ORDER BY m.einnahme_bis, m.created_at"#,
    )
    .bind(today)
    .fetch_all(&state.db)
    .await?;

    let mut candidates = Vec::new();
    for row in rows {
        let trade_name = row.try_get::<String, _>("handelsname").unwrap_or_default();
        let medication_name = if trade_name.trim().is_empty() {
            row.try_get::<Option<String>, _>("wirkstoff")
                .unwrap_or_default()
                .unwrap_or_default()
        } else {
            trade_name
        };
        candidates.push(PatientMedicationExpiryCandidate {
            patient_medication_id: row
                .try_get::<Uuid, _>("patient_medication_id")
                .unwrap_or_default(),
            patient_id: row.try_get::<Uuid, _>("patient_id").unwrap_or_default(),
            patient_code: row.try_get::<String, _>("patient_code").unwrap_or_default(),
            patient_name: format!(
                "{} {}",
                row.try_get::<String, _>("first_name").unwrap_or_default(),
                row.try_get::<String, _>("last_name").unwrap_or_default()
            )
            .trim()
            .to_string(),
            medication_name,
            expiry_date: row
                .try_get::<chrono::NaiveDate, _>("expiry_date")
                .unwrap_or(today),
        });
    }
    Ok(candidates)
}

pub async fn run_medication_expiry_scheduler_once(
    state: &AppState,
) -> Result<MedicationExpiryRunSummary, sqlx::Error> {
    let today = crate::app_time::today();
    let mut summary = MedicationExpiryRunSummary::default();

    for candidate in load_patient_medication_expiry_candidates(state, today).await? {
        let inserted = sqlx::query(
            r#"INSERT INTO medication_expiry_events (
                    patient_medication_id, patient_id, expiry_date
               ) VALUES ($1, $2, $3)
               ON CONFLICT DO NOTHING
               RETURNING id"#,
        )
        .bind(candidate.patient_medication_id)
        .bind(candidate.patient_id)
        .bind(candidate.expiry_date)
        .fetch_optional(&state.db)
        .await?;

        let Some(inserted) = inserted else {
            continue;
        };
        let medication_expiry_event_id: Uuid = inserted.try_get("id").unwrap_or_default();

        summary.events_created += 1;
        let recipients =
            resolve_medication_expiry_notification_recipients(state, candidate.patient_id).await?;

        for recipient_id in recipients {
            let notification_row = sqlx::query(
                r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, params)
                   VALUES ($1, $2, $3, $4, 'patient', $5, $6)
                   RETURNING id, user_id"#,
            )
            .bind(recipient_id)
            .bind("medication_expiry_confirmation")
            .bind(format!(
                "Medication review required for {}",
                candidate.patient_code
            ))
            .bind(format!(
                "{} ({}) reached its intake end date {} and now requires confirmation. Patient: {}.",
                candidate.medication_name,
                candidate.patient_code,
                candidate.expiry_date,
                candidate.patient_name
            ))
            .bind(candidate.patient_id)
            .bind(serde_json::json!({
                "medication_name": candidate.medication_name,
                "patient_code": candidate.patient_code,
                "patient_name": candidate.patient_name,
                "expiry_date": candidate.expiry_date.to_string(),
            }))
            .fetch_one(&state.db)
            .await?;
            let notification_id: Uuid = notification_row.try_get("id").unwrap_or_default();
            let user_id: Uuid = notification_row.try_get("user_id").unwrap_or_default();
            if !notification_id.is_nil() && !user_id.is_nil() {
                crate::realtime::publish_notification_event(
                    state,
                    user_id,
                    "notification.created",
                    Some(notification_id),
                    serde_json::json!({
                        "entity_type": "patient",
                        "entity_id": candidate.patient_id,
                    }),
                )
                .await;
            }
            summary.notifications_created += 1;
        }

        state.audit_sender.try_send(audit::domain_event(
            "auto_flag_medication_expiry".to_string(),
            None,
            "patient",
            Some(candidate.patient_id),
            serde_json::json!({
                "patient_medication_id": candidate.patient_medication_id,
                "medication_name": candidate.medication_name.clone(),
                "expiry_date": candidate.expiry_date.to_string(),
            }),
        ));
        crate::realtime::publish_patient_event(
            state,
            None,
            "patient.medication_expiry_flagged",
            candidate.patient_id,
            serde_json::json!({
                "medication_expiry_event_id": medication_expiry_event_id,
                "patient_medication_id": candidate.patient_medication_id,
                "expiry_date": candidate.expiry_date.to_string(),
            }),
        )
        .await;
    }

    Ok(summary)
}

pub fn spawn_medication_expiry_scheduler(state: AppState) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(
            MEDICATION_EXPIRY_CHECK_INTERVAL_SECS,
        ));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        interval.tick().await;

        loop {
            interval.tick().await;
            match run_medication_expiry_scheduler_once(&state).await {
                Ok(summary) => {
                    if summary.events_created > 0 || summary.notifications_created > 0 {
                        tracing::info!(
                            events_created = summary.events_created,
                            notifications_created = summary.notifications_created,
                            "Medication expiry scheduler created confirmation work"
                        );
                    }
                }
                Err(error) => {
                    tracing::error!(error = %error, "Medication expiry scheduler failed");
                }
            }
        }
    });
}
