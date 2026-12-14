use super::*;

const RECOMMENDATION_REMINDER_CHECK_INTERVAL_SECS: u64 = 60 * 60;

#[allow(clippy::too_many_arguments)]
async fn notify_staff_user(
    state: &AppState,
    user_id: Uuid,
    patient_id: Uuid,
    recommendation_id: Uuid,
    kind: &str,
    title: &str,
    body: &str,
    params: &Value,
) {
    let role_name = match sqlx::query_scalar::<_, String>(
        "SELECT role FROM users WHERE id = $1 AND is_active = true AND role <> 'patient'",
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(role)) => role,
        _ => return,
    };
    let Some(role) = Role::parse(&role_name) else {
        return;
    };
    if !crate::access::staff_user_can_view_patient(&state.db, user_id, role, patient_id)
        .await
        .unwrap_or(false)
    {
        return;
    }
    if let Ok(rows) = sqlx::query(
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, patient_id, params)
           VALUES ($1, $2, $3, $4, 'recommendation', $5, $6, $7)
           RETURNING id, user_id"#,
    )
    .bind(user_id)
    .bind(kind)
    .bind(title)
    .bind(body)
    .bind(recommendation_id)
    .bind(patient_id)
    .bind(params.clone())
    .fetch_all(&state.db)
    .await
    {
        publish_notification_rows(state, rows).await;
    }
}

pub async fn run_recommendation_reminder_scheduler_once(state: &AppState) -> i64 {
    let due = match sqlx::query(
        r#"UPDATE patient_recommendations
           SET reminder_sent_at = now()
           WHERE status = 'active'
             AND lifecycle_status = 'aktiv'
             AND reminder_sent_at IS NULL
             AND (
               (reminder_at IS NOT NULL
                AND reminder_at <= to_char(now() AT TIME ZONE 'Europe/Berlin', 'YYYY-MM-DD'))
               OR (valid_to IS NOT NULL AND reminder_lead_days IS NOT NULL
                   AND (valid_to::date - reminder_lead_days)
                       <= (now() AT TIME ZONE 'Europe/Berlin')::date)
             )
           RETURNING id, patient_id, title, created_by, portal_visible"#,
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, "Recommendation reminder scheduler query failed");
            return 0;
        }
    };

    let mut delivered = 0_i64;
    for row in due {
        let id = match row.try_get::<Uuid, _>("id") {
            Ok(value) => value,
            Err(error) => {
                tracing::warn!(error = %error, "Skipping recommendation reminder with unreadable id");
                continue;
            }
        };
        let patient_id = match row.try_get::<Uuid, _>("patient_id") {
            Ok(value) => value,
            Err(error) => {
                tracing::warn!(
                    error = %error,
                    recommendation_id = %id,
                    "Skipping recommendation reminder with unreadable patient_id"
                );
                continue;
            }
        };
        let title: String = row.try_get("title").unwrap_or_default();
        let created_by: Option<Uuid> = row.try_get("created_by").ok().flatten();
        let portal_visible: bool = row.try_get("portal_visible").unwrap_or(false);

        let reminder_body = format!("Erinnerung: {title}");
        send_recommendation_reminder(
            state,
            &ReminderTarget {
                recommendation_id: id,
                patient_id,
                created_by,
                portal_visible,
            },
            "recommendation_reminder",
            "Erinnerung an Empfehlung",
            &reminder_body,
            &json!({ "title": title }),
        )
        .await;
        delivered += 1;
    }

    delivered + deliver_due_date_reminders(state).await
}

struct ReminderTarget {
    recommendation_id: Uuid,
    patient_id: Uuid,
    created_by: Option<Uuid>,
    portal_visible: bool,
}

async fn send_recommendation_reminder(
    state: &AppState,
    target: &ReminderTarget,
    kind: &str,
    title: &str,
    body: &str,
    params: &Value,
) {
    if target.portal_visible {
        notify_patient_users(
            state,
            target.patient_id,
            target.recommendation_id,
            kind,
            title,
            body,
            params,
        )
        .await;
    }

    let mut staff_params = params.clone();
    if let Some(obj) = staff_params.as_object_mut() {
        obj.entry("patient_id")
            .or_insert_with(|| json!(target.patient_id.to_string()));
    }
    if let Some(author) = target.created_by {
        notify_staff_user(
            state,
            author,
            target.patient_id,
            target.recommendation_id,
            kind,
            title,
            body,
            &staff_params,
        )
        .await;
    }
    notify_assigned_staff_excluding(
        state,
        target.patient_id,
        target.recommendation_id,
        kind,
        title,
        body,
        &staff_params,
        target.created_by,
        false,
    )
    .await;
}

const DEFAULT_DUE_REMINDER_LEAD_DAYS: i64 = 3;

const DUE_DAY_REMINDER_CATCH_UP_DAYS: i64 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DueReminder {
    Soon,
    Today,
}

impl DueReminder {
    pub(super) fn kind(self) -> &'static str {
        match self {
            DueReminder::Soon => "recommendation_due_soon",
            DueReminder::Today => "recommendation_due_today",
        }
    }
}

pub(super) fn due_reminder_for(
    today: NaiveDate,
    due_day: NaiveDate,
    lead_days: Option<i32>,
    soon_sent: bool,
    today_sent: bool,
) -> Option<DueReminder> {
    let days_left = (due_day - today).num_days();
    if days_left <= 0 {
        return (!today_sent && days_left >= -DUE_DAY_REMINDER_CATCH_UP_DAYS)
            .then_some(DueReminder::Today);
    }
    let lead = match lead_days {
        Some(days) if days > 0 => i64::from(days),
        _ => DEFAULT_DUE_REMINDER_LEAD_DAYS,
    };
    (!soon_sent && days_left <= lead).then_some(DueReminder::Soon)
}

async fn deliver_due_date_reminders(state: &AppState) -> i64 {
    let candidates = match sqlx::query(
        r#"SELECT id, due_at, reminder_lead_days,
                  due_lead_reminder_sent_at IS NOT NULL AS soon_sent,
                  due_day_reminder_sent_at IS NOT NULL AS today_sent
           FROM patient_recommendations
           WHERE status = 'active'
             AND lifecycle_status = 'aktiv'
             AND due_at IS NOT NULL
             AND (due_lead_reminder_sent_at IS NULL OR due_day_reminder_sent_at IS NULL)
             AND due_at >= now() - interval '4 days'
             AND due_at <= now() + interval '367 days'
           ORDER BY due_at, id"#,
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, "Recommendation due reminder query failed");
            return 0;
        }
    };

    let today = crate::app_time::today();
    let mut delivered = 0_i64;
    for candidate in candidates {
        let (Ok(id), Ok(due_at)) = (
            candidate.try_get::<Uuid, _>("id"),
            candidate.try_get::<DateTime<Utc>, _>("due_at"),
        ) else {
            tracing::warn!("Skipping recommendation due reminder with an unreadable row");
            continue;
        };
        let due_day = crate::app_time::date_of(due_at);
        let Some(reminder) = due_reminder_for(
            today,
            due_day,
            candidate
                .try_get::<Option<i32>, _>("reminder_lead_days")
                .unwrap_or_default(),
            candidate.try_get::<bool, _>("soon_sent").unwrap_or(true),
            candidate.try_get::<bool, _>("today_sent").unwrap_or(true),
        ) else {
            continue;
        };

        let claim_sql = match reminder {
            DueReminder::Soon => {
                r#"UPDATE patient_recommendations
                   SET due_lead_reminder_sent_at = now()
                   WHERE id = $1
                     AND status = 'active'
                     AND lifecycle_status = 'aktiv'
                     AND due_at = $2
                     AND due_lead_reminder_sent_at IS NULL
                   RETURNING patient_id, title, created_by, portal_visible"#
            }
            DueReminder::Today => {
                r#"UPDATE patient_recommendations
                   SET due_day_reminder_sent_at = now(),
                       due_lead_reminder_sent_at = COALESCE(due_lead_reminder_sent_at, now())
                   WHERE id = $1
                     AND status = 'active'
                     AND lifecycle_status = 'aktiv'
                     AND due_at = $2
                     AND due_day_reminder_sent_at IS NULL
                   RETURNING patient_id, title, created_by, portal_visible"#
            }
        };
        let claimed = match sqlx::query(claim_sql)
            .bind(id)
            .bind(due_at)
            .fetch_optional(&state.db)
            .await
        {
            Ok(Some(row)) => row,
            Ok(None) => continue,
            Err(error) => {
                tracing::error!(error = %error, recommendation_id = %id, "claim recommendation due reminder");
                continue;
            }
        };
        let Ok(patient_id) = claimed.try_get::<Uuid, _>("patient_id") else {
            tracing::warn!(recommendation_id = %id, "Skipping recommendation due reminder with unreadable patient_id");
            continue;
        };
        let title: String = claimed.try_get("title").unwrap_or_default();
        let due_text = due_day.format("%d.%m.%Y").to_string();
        let (fallback_title, body) = match reminder {
            DueReminder::Soon => ("Empfehlung bald fällig", format!("{due_text} · {title}")),
            DueReminder::Today => ("Empfehlung heute fällig", title.clone()),
        };
        send_recommendation_reminder(
            state,
            &ReminderTarget {
                recommendation_id: id,
                patient_id,
                created_by: claimed
                    .try_get::<Option<Uuid>, _>("created_by")
                    .ok()
                    .flatten(),
                portal_visible: claimed
                    .try_get::<bool, _>("portal_visible")
                    .unwrap_or(false),
            },
            reminder.kind(),
            fallback_title,
            &body,
            &json!({
                "title": title,
                "due_date": due_day.format("%Y-%m-%d").to_string(),
            }),
        )
        .await;
        delivered += 1;
    }

    delivered
}

pub fn spawn_recommendation_reminder_scheduler(state: AppState) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(
            RECOMMENDATION_REMINDER_CHECK_INTERVAL_SECS,
        ));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            interval.tick().await;
            let delivered = run_recommendation_reminder_scheduler_once(&state).await;
            if delivered > 0 {
                tracing::info!(
                    delivered,
                    "Recommendation reminder scheduler delivered reminders"
                );
            }
        }
    });
}
