//! Patients' birthdays for staff (owner request 2026-12-10).
//!
//! A patient (never a lead; children too) has a birthday on a Europe/Berlin
//! calendar day ([`crate::app_time::today`]) when month and day match, one
//! year old at least; born on 29 February, on 28 February in other years
//! (SQL `patient_birthday_on`, migration 20261210183000, and [`age_on`]).
//! Only active patients count: not prospective, deleted, anonymised or
//! restricted ([`active_birthday_condition`]).
//!
//! At the start of the Berlin day ([`spawn_scheduler`]) the staff responsible
//! for the patient get a bell notice «День рождения: <name> (<age>)»
//! ([`NOTIFICATION_KIND`]), once per patient and day
//! (`patient_birthday_notices`), so a restart or a second instance sends
//! nothing again. The header count and the list filter live in
//! `routes::patient_birthdays` and `routes::patients`.

use chrono::{Datelike, Duration, NaiveDate};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::audit;
use crate::state::AppState;
use gmed_domain::role::Role;

/// `user_notifications.kind` of the notice.
pub const NOTIFICATION_KIND: &str = "patient_birthday";
/// Audit action of a notice the job sent.
pub const NOTIFIED_ACTION: &str = "notify_patient_birthday";

/// SQL condition on the patient alias `p`: a birthday on `day_sql` (a date
/// expression, `CURRENT_DATE` in the Berlin session or a bind) of an active
/// patient.
pub fn active_birthday_condition(day_sql: &str) -> String {
    format!(
        "(patient_birthday_on(p.birth_date, {day_sql}) \
          AND p.is_active = true \
          AND p.lifecycle_status NOT IN ('prospective', 'deleted') \
          AND (p.legal_status->>'anonymized_at') IS NULL \
          AND NOT COALESCE((p.legal_status->>'processing_restricted')::boolean, false))"
    )
}

/// The age the patient turns on `day`, when `day` is the birthday (the SQL
/// `patient_birthday_on` in Rust).
pub fn age_on(birth_date: NaiveDate, day: NaiveDate) -> Option<i32> {
    let age = day.year() - birth_date.year();
    if age < 1 {
        return None;
    }
    let same_day = birth_date.month() == day.month() && birth_date.day() == day.day();
    let leap_day_moved = birth_date.month() == 2
        && birth_date.day() == 29
        && day.month() == 2
        && day.day() == 28
        && (day + Duration::days(1)).month() == 3;
    (same_day || leap_day_moved).then_some(age)
}

/// What one run did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BirthdayNoticeReport {
    pub patients: usize,
    pub notifications: usize,
}

/// Staff responsible for the patient: every active CEO and CEO assistant and
/// every active staff member assigned to the patient (patient manager, team
/// lead, interpreter, concierge). Parents' logins (`role = 'patient'`) never;
/// a view rule that keeps someone away from the patient is applied after.
const RECIPIENTS_SQL: &str = r#"
    SELECT u.id, u.role
    FROM users u
    WHERE u.is_active = true
      AND u.role <> 'patient'
      AND (
          u.role IN ('ceo', 'ceo_assistant')
          OR EXISTS (
              SELECT 1 FROM patient_assignments pa
              WHERE pa.patient_id = $1
                AND pa.user_id = u.id
                AND pa.revoked_at IS NULL
          )
      )
    ORDER BY u.id"#;

/// Runs the notices for the German calendar day `today`.
pub async fn run_on(
    state: &AppState,
    today: NaiveDate,
) -> Result<BirthdayNoticeReport, sqlx::Error> {
    let sql = format!(
        r#"SELECT p.id
           FROM patients p
           WHERE {condition}
             AND NOT EXISTS (
                 SELECT 1 FROM patient_birthday_notices n
                 WHERE n.patient_id = p.id AND n.birthday_on = $1
             )
           ORDER BY p.id"#,
        condition = active_birthday_condition("$1::date"),
    );
    let candidates: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(today)
        .fetch_all(&state.db)
        .await?;
    let mut report = BirthdayNoticeReport::default();
    for patient_id in candidates {
        match notify_patient(state, patient_id, today).await {
            Ok(notices) if !notices.is_empty() => {
                report.patients += 1;
                report.notifications += notices.len();
                for (recipient, notification_id) in notices {
                    crate::realtime::publish_notification_event(
                        state,
                        recipient,
                        "notification.created",
                        Some(notification_id),
                        json!({
                            "entity_type": "patient",
                            "entity_id": patient_id,
                            "kind": NOTIFICATION_KIND,
                        }),
                    )
                    .await;
                }
            }
            Ok(_) => {}
            // One patient's failure never blocks the others; the next run
            // picks it up again.
            Err(error) => tracing::warn!(%error, %patient_id, "patient birthday notice"),
        }
    }
    Ok(report)
}

/// One patient, in its own transaction: the marker row first (a repeated run
/// or a second instance stops there), the notices and the audit event.
/// Returns `(recipient, notification id)` for the realtime events after the
/// commit.
async fn notify_patient(
    state: &AppState,
    patient_id: Uuid,
    today: NaiveDate,
) -> Result<Vec<(Uuid, Uuid)>, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    let sql = format!(
        r#"SELECT p.birth_date, p.patient_id AS code,
                  btrim(coalesce(p.first_name, '') || ' ' || coalesce(p.last_name, '')) AS name
           FROM patients p
           WHERE p.id = $2 AND {condition}
           FOR UPDATE OF p"#,
        condition = active_birthday_condition("$1::date"),
    );
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(today)
        .bind(patient_id)
        .fetch_optional(&mut *tx)
        .await?
    else {
        tx.rollback().await?;
        return Ok(Vec::new());
    };
    let birth_date: NaiveDate = row.try_get("birth_date")?;
    let Some(age) = age_on(birth_date, today) else {
        tx.rollback().await?;
        return Ok(Vec::new());
    };
    let marked = sqlx::query(
        r#"INSERT INTO patient_birthday_notices (patient_id, birthday_on)
           VALUES ($1, $2)
           ON CONFLICT DO NOTHING"#,
    )
    .bind(patient_id)
    .bind(today)
    .execute(&mut *tx)
    .await?;
    if marked.rows_affected() == 0 {
        tx.rollback().await?;
        return Ok(Vec::new());
    }
    let code: Option<String> = row.try_get("code")?;
    let name: String = row.try_get("name")?;
    let name = if name.is_empty() {
        code.clone().unwrap_or_default()
    } else {
        name
    };

    let rows = sqlx::query(RECIPIENTS_SQL)
        .bind(patient_id)
        .fetch_all(&mut *tx)
        .await?;
    let mut recipients = Vec::with_capacity(rows.len());
    for row in rows {
        let user_id: Uuid = row.try_get("id")?;
        let role_name: String = row.try_get("role")?;
        let Some(role) = Role::parse(&role_name) else {
            continue;
        };
        if crate::access::staff_user_can_view_patient(&state.db, user_id, role, patient_id).await? {
            recipients.push(user_id);
        }
    }

    let title = format!("Birthday: {name} ({age})");
    let mut notices = Vec::with_capacity(recipients.len());
    for recipient in &recipients {
        let notification_id: Uuid = sqlx::query_scalar(
            r#"INSERT INTO user_notifications
                   (user_id, kind, title, body, entity_type, entity_id, params)
               VALUES ($1, $2, $3, NULL, 'patient', $4, $5)
               RETURNING id"#,
        )
        .bind(recipient)
        .bind(NOTIFICATION_KIND)
        .bind(&title)
        .bind(patient_id)
        .bind(json!({
            "patient_name": name,
            "patient_code": code,
            "age": age,
            "birth_date": birth_date.to_string(),
            "birthday_on": today.to_string(),
        }))
        .fetch_one(&mut *tx)
        .await?;
        notices.push((*recipient, notification_id));
    }
    sqlx::query(
        r#"UPDATE patient_birthday_notices SET recipients = $3
           WHERE patient_id = $1 AND birthday_on = $2"#,
    )
    .bind(patient_id)
    .bind(today)
    .bind(&recipients)
    .execute(&mut *tx)
    .await?;
    audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            NOTIFIED_ACTION,
            None,
            "patient",
            Some(patient_id),
            json!({
                "birthday_on": today.to_string(),
                "recipients": recipients,
            }),
        ),
    )
    .await?;
    tx.commit().await?;
    Ok(notices)
}

/// Time until a few seconds after the next Berlin midnight.
fn until_next_berlin_day() -> std::time::Duration {
    let now = chrono::Utc::now();
    let tomorrow = crate::app_time::today() + Duration::days(1);
    let midnight = crate::app_time::from_local(tomorrow.and_hms_opt(0, 0, 5).unwrap_or_default());
    (midnight - now)
        .to_std()
        .unwrap_or(std::time::Duration::from_secs(60))
}

/// A run shortly after boot (catches up a missed day start), then at every
/// Berlin midnight; at least hourly, so a failed run is retried. The run is
/// idempotent.
pub fn spawn_scheduler(state: AppState) {
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        loop {
            match run_on(&state, crate::app_time::today()).await {
                Ok(report) if report != BirthdayNoticeReport::default() => tracing::info!(
                    patients = report.patients,
                    notifications = report.notifications,
                    "Staff told of patients' birthdays"
                ),
                Ok(_) => {}
                Err(error) => tracing::warn!(%error, "Patient birthday sweep failed"),
            }
            let wait = until_next_berlin_day().min(std::time::Duration::from_secs(3_600));
            tokio::time::sleep(wait).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn birthday_is_month_and_day() {
        assert_eq!(age_on(day("1980-12-10"), day("2026-12-10")), Some(46));
        assert_eq!(age_on(day("2020-12-10"), day("2026-12-10")), Some(6));
        assert_eq!(age_on(day("1980-12-11"), day("2026-12-10")), None);
        assert_eq!(age_on(day("1980-11-10"), day("2026-12-10")), None);
    }

    #[test]
    fn born_today_is_no_birthday() {
        assert_eq!(age_on(day("2026-12-10"), day("2026-12-10")), None);
    }

    #[test]
    fn leap_day_birthday_on_28_february_in_other_years() {
        assert_eq!(age_on(day("2024-02-29"), day("2027-02-28")), Some(3));
        assert_eq!(age_on(day("2024-02-29"), day("2027-03-01")), None);
        assert_eq!(age_on(day("2024-02-29"), day("2028-02-28")), None);
        assert_eq!(age_on(day("2024-02-29"), day("2028-02-29")), Some(4));
        assert_eq!(age_on(day("2000-02-28"), day("2028-02-28")), Some(28));
    }
}
