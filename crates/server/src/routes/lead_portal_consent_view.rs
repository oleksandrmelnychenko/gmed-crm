use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

const OPTION_KEYS: [&str; 8] = [
    "agency_processing",
    "doctors_to_agency",
    "data_system",
    "named_recipients",
    "channel_email",
    "channel_threema",
    "channel_whatsapp",
    "channel_telegram",
];

fn choice_values(value: &Value) -> Value {
    let options = OPTION_KEYS
        .into_iter()
        .map(|key| {
            (
                key.to_string(),
                value
                    .get(key)
                    .and_then(Value::as_bool)
                    .map(Value::Bool)
                    .unwrap_or(Value::Null),
            )
        })
        .collect();
    Value::Object(options)
}

fn representative_role(minor: bool, role: &str, guardian: bool) -> &'static str {
    use super::lead_representatives::{ROLE_AUTHORISED_REPRESENTATIVE, ROLE_LEGAL_GUARDIAN};
    if minor {
        return if guardian {
            "Vormund"
        } else {
            "Personensorgeberechtigte/r"
        };
    }
    match role {
        ROLE_LEGAL_GUARDIAN => "rechtliche Betreuung",
        ROLE_AUTHORISED_REPRESENTATIVE => "bevollmächtigte Person",
        _ => "Vertreter/in",
    }
}

pub(super) async fn load(
    db: &gmed_db::DbPool,
    lead_id: Uuid,
    subject_name: &str,
) -> Result<Value, sqlx::Error> {
    let supported: bool =
        sqlx::query_scalar("SELECT to_regclass('consent_form_choices') IS NOT NULL")
            .fetch_one(db)
            .await?;
    if !supported {
        return Ok(Value::Null);
    }
    let row = sqlx::query(
        r#"
        SELECT c.choices, c.text_version, c.chosen_at, c.chosen_by, c.access_kind,
               c.recorded_how, c.recorded_note,
               COALESCE(to_jsonb(c) -> 'recipients', '[]'::jsonb) AS recipients,
               to_jsonb(c) -> 'disclosure' AS disclosure
        FROM consent_form_choices c
        LEFT JOIN leads subject ON subject.id = c.lead_id
        WHERE c.template_id = 'privacy_consents' AND c.lead_id = $1
          AND NOT (
              c.access_kind = 'self' AND subject.date_of_birth IS NOT NULL
              AND subject.date_of_birth
                  > ((c.chosen_at AT TIME ZONE 'Europe/Berlin')::date - INTERVAL '18 years')
          )
        ORDER BY c.seq DESC LIMIT 1
    "#,
    )
    .bind(lead_id)
    .fetch_optional(db)
    .await?;
    let Some(row) = row else {
        return Ok(json!({ "choices": null, "chosen_at": null }));
    };
    let choices: Value = row.try_get("choices")?;
    let chooser: Option<Uuid> = row.try_get("chosen_by")?;
    let access_kind: String = row.try_get("access_kind")?;
    let recorded_how: Option<String> = row.try_get("recorded_how")?;
    let recorded_note: Option<String> = row.try_get("recorded_note")?;
    let mut disclosure: Option<Value> = row.try_get("disclosure")?;

    let guardian_user_id = (access_kind == "guardian").then_some(chooser).flatten();
    let disclosure_chosen_at = disclosure
        .as_ref()
        .filter(|d| d.is_object())
        .and_then(|d| d.get("chosen_at"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let disclosure_user_id = disclosure
        .as_ref()
        .filter(|d| d.get("chosen_by_name").is_none())
        .and_then(|d| d.get("chosen_by"))
        .and_then(Value::as_str)
        .and_then(|s| Uuid::parse_str(s).ok());

    let (guardian_identity, disclosure_origin, disclosure_chooser_name) = tokio::try_join!(
        async {
            let Some(user_id) = guardian_user_id else {
                return Ok::<(Option<String>, Option<&'static str>), sqlx::Error>((None, None));
            };
            let contact: Option<Option<Uuid>> = sqlx::query_scalar(
                r#"
                SELECT trusted_contact_id FROM lead_portal_access
                WHERE lead_id = $1 AND user_id = $2 AND kind = 'guardian'
                ORDER BY (revoked_at IS NULL) DESC, created_at DESC LIMIT 1
            "#,
            )
            .bind(lead_id)
            .bind(user_id)
            .fetch_optional(db)
            .await?;
            let mut guardian_name = None;
            let mut guardian_role = None;
            if let Some(contact_id) = contact.flatten() {
                let mut conn = db.acquire().await?;
                if let Some(loaded) = super::lead_representatives::load(&mut conn, lead_id).await?
                    && let Some(person) = loaded.representation.find(contact_id)
                {
                    guardian_name = Some(person.name()).filter(|name| !name.is_empty());
                    guardian_role = Some(representative_role(
                        loaded.representation.minor,
                        person.role,
                        person.is_guardian_of_minor(loaded.representation.answers.custody()),
                    ));
                }
            }
            if guardian_name.is_none() {
                guardian_name =
                    sqlx::query_scalar::<_, String>("SELECT name FROM users WHERE id = $1")
                        .bind(user_id)
                        .fetch_optional(db)
                        .await?
                        .map(|name| name.trim().to_string())
                        .filter(|name| !name.is_empty());
            }
            Ok((guardian_name, guardian_role))
        },
        async {
            let Some(chosen_at) = disclosure_chosen_at.as_deref() else {
                return Ok::<Option<(Option<String>, Option<String>)>, sqlx::Error>(None);
            };
            sqlx::query_as(
                r#"
                SELECT c.recorded_how, c.recorded_note FROM consent_form_choices c
                WHERE c.template_id = 'privacy_consents' AND c.lead_id = $1
                  AND to_jsonb(c) -> 'disclosure' ->> 'chosen_at' = $2
                ORDER BY c.seq ASC LIMIT 1
            "#,
            )
            .bind(lead_id)
            .bind(chosen_at)
            .fetch_optional(db)
            .await
        },
        async {
            let Some(user_id) = disclosure_user_id else {
                return Ok::<Option<Option<String>>, sqlx::Error>(None);
            };
            sqlx::query_scalar::<_, String>("SELECT name FROM users WHERE id = $1")
                .bind(user_id)
                .fetch_optional(db)
                .await
                .map(Some)
        },
    )?;

    let (name, role) = if guardian_user_id.is_some() {
        guardian_identity
    } else {
        (
            (access_kind == "self")
                .then(|| subject_name.trim().to_string())
                .filter(|name| !name.is_empty() && chooser.is_some()),
            None,
        )
    };
    if let Some(d) = disclosure.as_mut().filter(|d| d.is_object())
        && let Some((Some(how), note)) = disclosure_origin
    {
        d["recorded_how"] = json!(how);
        d["recorded_note"] = json!(note);
    }
    if let Some(d) = disclosure
        .as_mut()
        .filter(|d| d.get("chosen_by_name").is_none())
        && let Some(original_name) = disclosure_chooser_name
    {
        d["chosen_by_name"] = json!(original_name);
    }
    let core_unanswered = disclosure.is_some()
        && serde_json::from_value::<crate::consent_choices::ConsentChoices>(choices.clone())
            .is_ok_and(|c| !c.has_core());
    Ok(json!({
        "version": row.try_get::<String, _>("text_version")?,
        "choices": if core_unanswered { Value::Null } else { choice_values(&choices) },
        "recipients": row.try_get::<Value, _>("recipients")?,
        "disclosure": disclosure,
        "chosen_at": row.try_get::<DateTime<Utc>, _>("chosen_at")?,
        "chosen_by": chooser,
        "chosen_by_name": name,
        "chosen_by_role": role,
        "access_kind": access_kind,
        "recorded_how": recorded_how,
        "recorded_note": recorded_note,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unrecorded_answers_are_unknown_and_false_is_preserved() {
        let choices = choice_values(&json!({
            "agency_processing": true, "channel_email": false,
            "channel_telegram": "true", "extra": true
        }));
        assert_eq!(choices["agency_processing"], true);
        assert_eq!(choices["channel_email"], false);
        assert!(choices["doctors_to_agency"].is_null());
        assert!(choices["channel_telegram"].is_null());
        assert!(choices.get("extra").is_none());
        assert_eq!(choices.as_object().unwrap().len(), 8);
    }

    #[test]
    fn describes_the_actual_representative_role() {
        assert_eq!(
            representative_role(true, "legal_representative", true),
            "Vormund"
        );
        assert_eq!(
            representative_role(true, "legal_representative", false),
            "Personensorgeberechtigte/r"
        );
        assert_eq!(
            representative_role(false, "legal_guardian", false),
            "rechtliche Betreuung"
        );
        assert_eq!(
            representative_role(false, "authorised_representative", false),
            "bevollmächtigte Person"
        );
    }
}
