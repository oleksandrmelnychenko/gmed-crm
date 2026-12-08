use rust_decimal::Decimal;
use serde::Serialize;
use sqlx::Row;
use uuid::Uuid;

use crate::money::CommercialRounding;

#[derive(Debug, Serialize)]
pub struct InterpreterSuggestion {
    pub interpreter_id: Uuid,
    pub interpreter_name: String,
    pub role: String,
    pub preference: String,
    pub language_status: String,
    pub languages: Vec<String>,
    pub previous_appointment_count: i64,
    pub completed_appointment_count: i64,
    pub approved_report_count: i64,
    pub total_report_hours: String,
    pub average_feedback_score: Option<f64>,
    pub last_worked_at: Option<String>,
    /// Booked on another visit that overlaps this one (concierge QA
    /// 2026-11-12, E F2): such an interpreter is never the recommendation,
    /// and assigning him would be refused with 409.
    pub is_busy: bool,
    /// Declined this very appointment (QA T2-05): listed last, never the
    /// recommendation. Taking the booking back again clears it.
    pub declined: bool,
    pub score: i64,
    pub reasons: Vec<String>,
}

pub async fn load_appointment_interpreter_suggestions(
    pool: &gmed_db::DbPool,
    appointment_id: Uuid,
) -> Result<Vec<InterpreterSuggestion>, sqlx::Error> {
    load_appointment_interpreter_suggestions_for_actor(pool, appointment_id, None).await
}

pub async fn load_appointment_interpreter_suggestions_for_actor(
    pool: &gmed_db::DbPool,
    appointment_id: Uuid,
    include_ceo_user_id: Option<Uuid>,
) -> Result<Vec<InterpreterSuggestion>, sqlx::Error> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"WITH target AS (
                SELECT a.id, a.patient_id, a.date, a.end_date, a.time_start, a.time_end,
                       a.interpreter_id, a.interpreter_response,
                       COALESCE(p.languages, ARRAY[]::text[]) AS patient_languages
                FROM appointments a
                JOIN patients p ON p.id = a.patient_id
                WHERE a.id = $1
           ),
           -- Interpreters whose last answer to this appointment was a decline,
           -- also when the visit was given to someone else since.
           declined_before AS (
                SELECT latest.interpreter_id
                FROM (
                    SELECT DISTINCT ON (log.context ->> 'interpreter_id')
                           log.context ->> 'interpreter_id' AS interpreter_id,
                           log.context ->> 'to' AS response
                    FROM audit_log log
                    WHERE log.entity_type = 'appointment'
                      AND log.entity_id = $1
                      AND log.action = 'interpreter_response'
                    ORDER BY log.context ->> 'interpreter_id', log.created_at DESC
                ) latest
                WHERE latest.response = 'declined'
           ),
           history AS (
                SELECT a.interpreter_id,
                       COUNT(*)::bigint AS previous_appointment_count,
                       COUNT(*) FILTER (WHERE a.status = 'completed')::bigint AS completed_appointment_count,
                       COUNT(ir.id) FILTER (WHERE ir.approval_status = 'approved')::bigint AS approved_report_count,
                       COALESCE(SUM(ir.hours) FILTER (WHERE ir.approval_status = 'approved'), 0) AS total_report_hours,
                       MAX(a.date) AS last_worked_at
                FROM appointments a
                LEFT JOIN interpreter_reports ir
                       ON ir.appointment_id = a.id
                      AND ir.interpreter_id = a.interpreter_id
                WHERE a.patient_id = (SELECT patient_id FROM target)
                  AND a.interpreter_id IS NOT NULL
                  AND a.interpreter_response IS DISTINCT FROM 'declined'
                  AND a.id <> $1
                  -- "Worked before": visits that took place, not cancelled
                  -- or future ones (concierge QA 2026-11-12, E F5).
                  AND a.status <> 'cancelled'
                  AND a.date <= (now() AT TIME ZONE 'Europe/Berlin')::date
                GROUP BY a.interpreter_id
           ),
           -- Interpreters booked on another visit at the same time: the same
           -- overlap rule as the 409 check of the assignment.
           busy AS (
                SELECT DISTINCT other.interpreter_id
                FROM target
                JOIN appointments other
                  ON other.id <> target.id
                WHERE other.interpreter_id IS NOT NULL
                  AND other.status <> 'cancelled'
                  AND other.interpreter_response IS DISTINCT FROM 'declined'
                  -- From the start on the first day to the end on the last
                  -- one; a visit without times takes its days in full.
                  AND tsrange(
                        target.date::timestamp + COALESCE(target.time_start, time '00:00'),
                        CASE
                            WHEN target.time_start IS NULL
                                THEN (COALESCE(target.end_date, target.date) + 1)::timestamp
                            ELSE COALESCE(target.end_date, target.date)::timestamp + target.time_end
                        END,
                        '[)'
                      )
                      && tsrange(
                        other.date::timestamp + COALESCE(other.time_start, time '00:00'),
                        CASE
                            WHEN other.time_start IS NULL
                                THEN (COALESCE(other.end_date, other.date) + 1)::timestamp
                            ELSE COALESCE(other.end_date, other.date)::timestamp + other.time_end
                        END,
                        '[)'
                      )
           ),
           feedback AS (
                SELECT interpreter_id,
                       AVG(interpreter_score)::float8 AS average_feedback_score,
                       COUNT(*)::bigint AS feedback_count
                FROM patient_feedback_forms
                WHERE patient_id = (SELECT patient_id FROM target)
                  AND interpreter_id IS NOT NULL
                  AND interpreter_score IS NOT NULL
                GROUP BY interpreter_id
           ),
           languages AS (
                SELECT interpreter_id,
                       ARRAY_AGG(language_code ORDER BY language_code) AS languages
                FROM interpreter_languages
                WHERE is_active = true
                GROUP BY interpreter_id
           )
           SELECT u.id,
                  u.name,
                  u.role,
                  COALESCE(pref.preference, 'neutral') AS preference,
                  COALESCE(lang.languages, ARRAY[]::text[]) AS languages,
                  target.patient_languages,
                  COALESCE(history.previous_appointment_count, 0)::bigint AS previous_appointment_count,
                  COALESCE(history.completed_appointment_count, 0)::bigint AS completed_appointment_count,
                  COALESCE(history.approved_report_count, 0)::bigint AS approved_report_count,
                  COALESCE(history.total_report_hours, 0) AS total_report_hours,
                  feedback.average_feedback_score,
                  history.last_worked_at,
                  (busy.interpreter_id IS NOT NULL) AS is_busy,
                  -- The booked interpreter's own answer wins over the log.
                  CASE
                      WHEN target.interpreter_id = u.id
                          THEN target.interpreter_response IS NOT DISTINCT FROM 'declined'
                      ELSE EXISTS (
                          SELECT 1 FROM declined_before
                          WHERE declined_before.interpreter_id = u.id::text
                      )
                  END AS declined
           FROM target
           JOIN users u ON u.is_active = true
                       AND (
                           u.role IN ('interpreter', 'teamlead_interpreter')
                           OR ($2::uuid IS NOT NULL AND u.id = $2)
                       )
           LEFT JOIN interpreter_patient_preferences pref
                  ON pref.patient_id = target.patient_id
                 AND pref.interpreter_id = u.id
           LEFT JOIN history ON history.interpreter_id = u.id
           LEFT JOIN feedback ON feedback.interpreter_id = u.id
           LEFT JOIN languages lang ON lang.interpreter_id = u.id
           LEFT JOIN busy ON busy.interpreter_id = u.id
           WHERE COALESCE(pref.preference, 'neutral') <> 'avoid'
             -- not blocked, terminated or without AVV (owner decision 2026-09-28)
             AND {assignable}
           ORDER BY COALESCE(history.previous_appointment_count, 0) DESC,
                    feedback.average_feedback_score DESC NULLS LAST,
                    u.name"#,
        assignable = crate::services::assignment_eligibility::INTERPRETER_ASSIGNABLE_SQL
    )))
    .bind(appointment_id)
    .bind(include_ceo_user_id)
    .fetch_all(pool)
    .await?;

    let mut suggestions = Vec::with_capacity(rows.len());
    for row in rows {
        let preference = row
            .try_get::<String, _>("preference")
            .unwrap_or_else(|_| "neutral".to_string());
        let languages = row
            .try_get::<Vec<String>, _>("languages")
            .unwrap_or_default();
        let patient_languages = row
            .try_get::<Vec<String>, _>("patient_languages")
            .unwrap_or_default();
        let previous_appointment_count = row
            .try_get::<i64, _>("previous_appointment_count")
            .unwrap_or_default();
        let completed_appointment_count = row
            .try_get::<i64, _>("completed_appointment_count")
            .unwrap_or_default();
        let approved_report_count = row
            .try_get::<i64, _>("approved_report_count")
            .unwrap_or_default();
        let total_report_hours = row
            .try_get::<Decimal, _>("total_report_hours")
            .unwrap_or(Decimal::ZERO);
        let average_feedback_score = row
            .try_get::<Option<f64>, _>("average_feedback_score")
            .unwrap_or_default();
        let last_worked_at = row
            .try_get::<Option<chrono::NaiveDate>, _>("last_worked_at")
            .unwrap_or_default()
            .map(|value| value.to_string());
        let is_busy = row.try_get::<bool, _>("is_busy").unwrap_or(false);
        let declined = row.try_get::<bool, _>("declined").unwrap_or(false);

        let language_status = language_status(&languages, &patient_languages);
        let (score, reasons) = suggestion_score(
            &preference,
            &language_status,
            previous_appointment_count,
            completed_appointment_count,
            approved_report_count,
            total_report_hours,
            average_feedback_score,
        );

        suggestions.push(InterpreterSuggestion {
            interpreter_id: row.try_get::<Uuid, _>("id").unwrap_or_default(),
            interpreter_name: row.try_get::<String, _>("name").unwrap_or_default(),
            role: row.try_get::<String, _>("role").unwrap_or_default(),
            preference,
            language_status,
            languages,
            previous_appointment_count,
            completed_appointment_count,
            approved_report_count,
            total_report_hours: total_report_hours
                .round_commercial(2)
                .normalize()
                .to_string(),
            average_feedback_score,
            last_worked_at,
            is_busy,
            declined,
            score,
            reasons,
        });
    }

    // Free interpreters first: the top entry is the recommendation. Whoever
    // declined this appointment comes last (QA T2-05).
    suggestions.sort_by(|left, right| {
        left.declined
            .cmp(&right.declined)
            .then_with(|| left.is_busy.cmp(&right.is_busy))
            .then_with(|| right.score.cmp(&left.score))
            .then_with(|| left.interpreter_name.cmp(&right.interpreter_name))
    });
    suggestions.truncate(50);
    Ok(suggestions)
}

fn language_status(languages: &[String], patient_languages: &[String]) -> String {
    if languages.is_empty() {
        return "language unknown".to_string();
    }

    let normalized_patient_languages = patient_languages
        .iter()
        .map(|value| value.trim().to_lowercase())
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>();

    if normalized_patient_languages.is_empty() {
        return "patient language unknown".to_string();
    }

    let matches_patient_language = languages.iter().any(|language| {
        let normalized = language.trim().to_lowercase();
        normalized_patient_languages
            .iter()
            .any(|patient_language| patient_language == &normalized)
    });

    if matches_patient_language {
        "language match".to_string()
    } else {
        "language listed".to_string()
    }
}

fn suggestion_score(
    preference: &str,
    language_status: &str,
    previous_appointment_count: i64,
    completed_appointment_count: i64,
    approved_report_count: i64,
    total_report_hours: Decimal,
    average_feedback_score: Option<f64>,
) -> (i64, Vec<String>) {
    let mut score = 0;
    let mut reasons = Vec::new();

    if preference == "preferred" {
        score += 100;
        reasons.push("preferred for this patient".to_string());
    }
    if previous_appointment_count > 0 {
        score += previous_appointment_count.saturating_mul(10);
        reasons.push(format!(
            "worked before ({previous_appointment_count} appointments)"
        ));
    }
    if completed_appointment_count > 0 {
        score += completed_appointment_count.saturating_mul(4);
    }
    if approved_report_count > 0 {
        score += approved_report_count.saturating_mul(3);
    }
    let hour_bonus = total_report_hours
        .trunc()
        .to_string()
        .parse::<i64>()
        .unwrap_or(0);
    score += hour_bonus.min(20);

    if let Some(avg) = average_feedback_score {
        if avg >= 4.5 {
            score += 25;
            reasons.push("high feedback".to_string());
        } else if avg >= 4.0 {
            score += 15;
            reasons.push("good feedback".to_string());
        }
    }

    match language_status {
        "language match" => {
            score += 15;
            reasons.push("language match".to_string());
        }
        "language unknown" => reasons.push("language unknown".to_string()),
        _ => {}
    }

    if reasons.is_empty() {
        reasons.push("available interpreter".to_string());
    }

    (score, reasons)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferred_history_and_language_raise_interpreter_score() {
        let (preferred_score, preferred_reasons) = suggestion_score(
            "preferred",
            "language match",
            4,
            3,
            2,
            Decimal::new(65, 1),
            Some(4.8),
        );
        let (neutral_score, neutral_reasons) =
            suggestion_score("neutral", "language listed", 0, 0, 0, Decimal::ZERO, None);

        assert!(preferred_score > neutral_score);
        assert!(
            preferred_reasons
                .iter()
                .any(|reason| reason == "preferred for this patient")
        );
        assert!(
            preferred_reasons
                .iter()
                .any(|reason| reason == "language match")
        );
        assert!(
            neutral_reasons
                .iter()
                .any(|reason| reason == "available interpreter")
        );
    }

    #[test]
    fn language_unknown_is_reason_but_not_blocker() {
        let (score, reasons) =
            suggestion_score("neutral", "language unknown", 1, 1, 0, Decimal::ZERO, None);

        assert!(score > 0);
        assert!(reasons.iter().any(|reason| reason == "language unknown"));
    }
}
