use super::*;

pub(super) fn is_valid_lead_status(value: &str) -> bool {
    matches!(
        value,
        "new"
            | "in_progress"
            | "qualified"
            | "not_qualified"
            | "converted"
            | "archived"
            | "deleted"
    )
}

pub(super) fn is_valid_lead_type(value: &str) -> bool {
    matches!(value, "form" | "questionnaire" | "console")
}

pub(super) fn normalize_lead_origin(value: &str) -> String {
    value.trim().to_ascii_lowercase().replace(['-', ' '], "_")
}

pub(super) fn lead_type_from_origin(
    console_promoted: bool,
    intake_source: Option<&str>,
    source: Option<&str>,
    flow: Option<&str>,
) -> &'static str {
    if console_promoted {
        return "console";
    }

    let intake_source = intake_source.map(normalize_lead_origin);
    let source = source.map(normalize_lead_origin);
    let flow = flow.map(normalize_lead_origin);

    if intake_source
        .as_deref()
        .is_some_and(|value| matches!(value, "manual" | "crm_manual" | "console"))
    {
        return "console";
    }

    if intake_source
        .as_deref()
        .is_some_and(|value| matches!(value, "website_contact" | "website_form" | "contact_form"))
        || source
            .as_deref()
            .is_some_and(|value| matches!(value, "website_contact_form" | "contact_form"))
        || flow.as_deref() == Some("contact")
    {
        return "form";
    }

    if intake_source.as_deref().is_some_and(|value| {
        matches!(
            value,
            "visitor_facade" | "website_wizard" | "wizard" | "questionnaire" | "oprosnik"
        )
    }) || source.as_deref().is_some_and(|value| {
        matches!(
            value,
            "website_wizard" | "website_questionnaire" | "visitor_facade"
        )
    }) {
        return "questionnaire";
    }

    "console"
}

pub(super) fn is_valid_compliance_status(value: &str) -> bool {
    matches!(value, "pending" | "documents_sent" | "signed" | "rejected")
}

pub(super) const MANUAL_COMPLIANCE_SIGNED_REFUSED: &str =
    "Compliance becomes signed only through a signed DSGVO document";

pub(super) fn manual_compliance_update(
    current: &str,
    requested: Option<&str>,
) -> Result<Option<String>, &'static str> {
    match requested {
        None => Ok(None),
        Some("signed") if current == "signed" => Ok(None),
        Some("signed") => Err(MANUAL_COMPLIANCE_SIGNED_REFUSED),
        Some(value) => Ok(Some(value.to_string())),
    }
}

pub(super) fn is_valid_legal_sex(value: &str) -> bool {
    matches!(value, "female" | "male" | "diverse" | "no_entry")
}

pub(super) fn is_valid_failed_lead_resolution(value: &str) -> bool {
    matches!(value, "archive" | "delete")
}

pub(super) fn current_lead_stage(
    qualification_status: &str,
    failed_outcome_status: &str,
) -> String {
    if failed_outcome_status == "delete_anonymized" {
        "deleted".to_string()
    } else {
        qualification_status.to_string()
    }
}

pub(super) fn lead_status_transition_allowed(from: &str, to: &str) -> bool {
    if from == to {
        return true;
    }
    matches!(
        (from, to),
        ("new", "in_progress")
            | ("new", "qualified")
            | ("new", "not_qualified")
            | ("new", "archived")
            | ("in_progress", "qualified")
            | ("in_progress", "not_qualified")
            | ("in_progress", "archived")
            | ("qualified", "converted")
            | ("qualified", "in_progress")
            | ("qualified", "not_qualified")
            | ("qualified", "archived")
            | ("not_qualified", "in_progress")
            | ("not_qualified", "archived")
            | ("archived", "in_progress")
            | ("archived", "deleted")
    )
}

pub(super) fn failed_outcome_payload(row: &sqlx::postgres::PgRow) -> Value {
    json!({
        "status": row
            .try_get::<String, _>("failed_outcome_status")
            .unwrap_or_else(|_| "none".to_string()),
        "from_status": row.try_get::<Option<String>, _>("failed_from_status").unwrap_or_default(),
        "reason": row.try_get::<Option<String>, _>("failed_reason").unwrap_or_default(),
        "note": row.try_get::<Option<String>, _>("failed_note").unwrap_or_default(),
        "processed_at": row
            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("failed_processed_at")
            .unwrap_or_default()
            .map(|value| value.to_rfc3339()),
        "processed_by": row.try_get::<Option<Uuid>, _>("failed_processed_by").unwrap_or_default(),
    })
}

pub(super) struct LeadConversionReadiness {
    pub(super) qualification_ready: bool,
    pub(super) conversion_ready: bool,
    pub(super) qualification_reasons: Vec<String>,
    pub(super) conversion_reasons: Vec<String>,
    pub(super) payload: Value,
}

pub(super) fn readiness_decimal(value: Option<&Value>) -> String {
    let parsed = value.and_then(|value| match value {
        Value::Number(number) => number.as_f64(),
        Value::String(raw) => raw.trim().replace(',', ".").parse::<f64>().ok(),
        _ => None,
    });
    format!("{:.4}", parsed.unwrap_or_default())
}

pub(super) fn readiness_line_signatures(value: &Value) -> Vec<String> {
    let mut signatures = value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
        .map(|item| {
            format!(
                "{}|{}|{}|{}|{}",
                item.get("description")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .trim(),
                readiness_decimal(item.get("quantity")),
                readiness_decimal(item.get("unit_price")),
                readiness_decimal(item.get("vat_rate")),
                readiness_decimal(item.get("discount_percent")),
            )
        })
        .collect::<Vec<_>>();
    signatures.sort();
    signatures
}

pub(crate) fn normalized_patient_relation_type(value: Option<&str>) -> &'static str {
    let normalized = value.unwrap_or_default().trim().to_lowercase();
    if normalized.contains("spouse")
        || normalized.contains("partner")
        || normalized.contains("ehe")
        || normalized.contains("супруг")
        || normalized.contains("чолов")
        || normalized.contains("друж")
    {
        "spouse"
    } else if ["mother", "mutter", "мать", "мам", "мати"]
        .iter()
        .any(|value| normalized.contains(value))
    {
        "mother"
    } else if ["father", "vater", "отец", "пап"]
        .iter()
        .any(|value| normalized.contains(value))
        || (normalized.contains("батьк")
            && !normalized.contains("батьки")
            && !normalized.contains("батьків"))
    {
        "father"
    } else if normalized.contains("parent")
        || normalized.contains("eltern")
        || normalized.contains("родител")
        || normalized.contains("бать")
    {
        "parent"
    } else if normalized.contains("child")
        || normalized.contains("son")
        || normalized.contains("daughter")
        || normalized.contains("kind")
        || normalized.contains("сын")
        || normalized.contains("доч")
        || normalized.contains("син")
    {
        "child"
    } else if normalized.contains("sibling")
        || normalized.contains("brother")
        || normalized.contains("sister")
        || normalized.contains("bruder")
        || normalized.contains("schwester")
        || normalized.contains("брат")
        || normalized.contains("сестр")
    {
        "sibling"
    } else if normalized.contains("guardian")
        || normalized.contains("vormund")
        || normalized.contains("опек")
        || normalized.contains("піклув")
    {
        "guardian"
    } else if normalized.contains("caregiver")
        || normalized.contains("betreuer")
        || normalized.contains("ухаж")
        || normalized.contains("догляд")
    {
        "caregiver"
    } else if normalized.contains("friend")
        || normalized.contains("freund")
        || normalized.contains("друг")
    {
        "friend"
    } else if normalized.contains("relative")
        || normalized.contains("verwand")
        || normalized.contains("родствен")
        || normalized.contains("родич")
    {
        "relative"
    } else {
        "other"
    }
}

pub(super) fn emergency_contact_of(
    contacts: &Value,
) -> (Option<String>, Option<String>, Option<String>) {
    let text = |contact: &Value, key: &str| {
        contact
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    contacts
        .as_array()
        .into_iter()
        .flatten()
        .find(|contact| {
            contact
                .get("is_emergency_contact")
                .and_then(Value::as_bool)
                .unwrap_or(false)
                && text(contact, "name").is_some()
        })
        .map(|contact| {
            (
                text(contact, "name"),
                text(contact, "phone"),
                text(contact, "relation"),
            )
        })
        .unwrap_or_default()
}

pub(super) fn emergency_contact_for_patient(
    contacts: &Value,
    legacy: (Option<String>, Option<String>, Option<String>),
) -> (Option<String>, Option<String>, Option<String>) {
    let marked = emergency_contact_of(contacts);
    if marked.0.is_some() {
        return marked;
    }
    let represented = contacts.as_array().into_iter().flatten().any(|contact| {
        is_parent_or_guardian_relation(contact.get("relation").and_then(Value::as_str))
    });
    if represented
        || legacy
            .0
            .as_deref()
            .is_none_or(|name| name.trim().is_empty())
    {
        return (None, None, None);
    }
    legacy
}

pub(super) fn payer_relation_type(kind: Option<&str>) -> &'static str {
    match kind {
        Some("parent") => "parent",
        Some("spouse") => "spouse",
        Some("child") => "child",
        Some("sibling") => "sibling",
        Some("grandparent" | "relative") => "relative",
        Some("friend") => "friend",
        _ => "other",
    }
}

pub(super) async fn add_payer_relation_on_conversion(
    conn: &mut sqlx::PgConnection,
    patient_id: Uuid,
    payer: &crate::routes::lead_payer::Declaration,
) -> Result<(), sqlx::Error> {
    let name = [payer.first_name.as_deref(), payer.last_name.as_deref()]
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if name.is_empty() {
        return Ok(());
    }
    sqlx::query(
        r#"INSERT INTO patient_relations (
                patient_id, related_name, relation_type, phone, email,
                address_supplement, address_street, address_zip, address_city, address_country,
                birth_date, citizenships, notes
           )
           SELECT $1, $2, $3, $4, $5, $13, $6, $7, $8, $9, $10, $11, $12
           WHERE NOT EXISTS (
               SELECT 1 FROM patient_relations existing
               WHERE existing.patient_id = $1
                 AND lower(regexp_replace(btrim(existing.related_name), '\s+', ' ', 'g'))
                     = lower($2)
           )"#,
    )
    .bind(patient_id)
    .bind(&name)
    .bind(payer_relation_type(payer.relationship_kind.as_deref()))
    .bind(payer.phone.as_deref())
    .bind(payer.email.as_deref())
    .bind(payer.street.as_deref())
    .bind(payer.zip.as_deref())
    .bind(payer.city.as_deref())
    .bind(payer.country.as_deref())
    .bind(payer.date_of_birth)
    .bind(&payer.citizenships)
    .bind("Плательщик")
    .bind(payer.address_supplement.as_deref())
    .execute(conn)
    .await
    .map(|_| ())
}

pub(crate) fn is_parent_or_guardian_relation(value: Option<&str>) -> bool {
    matches!(
        normalized_patient_relation_type(value),
        "parent" | "mother" | "father" | "guardian"
    )
}

pub(crate) fn is_legal_guardian_relation(value: Option<&str>) -> bool {
    normalized_patient_relation_type(value) == "guardian"
}

pub(crate) fn is_minor_on(date_of_birth: Option<NaiveDate>, today: NaiveDate) -> bool {
    let Some(date_of_birth) = date_of_birth else {
        return false;
    };
    let mut age = today.year() - date_of_birth.year();
    if (today.month(), today.day()) < (date_of_birth.month(), date_of_birth.day()) {
        age -= 1;
    }
    age < 18
}

pub(super) fn normalized_identity_email(value: Option<&str>) -> Option<String> {
    normalized_contact_text(value).map(|value| value.to_lowercase())
}

pub(super) fn normalized_identity_phone(value: Option<&str>) -> Option<String> {
    let mut digits = value
        .unwrap_or_default()
        .chars()
        .filter(|character| character.is_ascii_digit())
        .collect::<String>();
    if let Some(international) = digits.strip_prefix("00") {
        digits = international.to_string();
    }
    (digits.len() >= 6).then_some(digits)
}

pub(super) fn normalized_person_name(first_name: &str, last_name: &str) -> String {
    format!("{first_name} {last_name}")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

pub(super) fn guardian_contact_matches_owner(
    guardians: &Value,
    owner_id: Option<Uuid>,
    owner_name: &str,
    contact_kind: &str,
    normalized_contact: &str,
) -> bool {
    guardians.as_array().is_some_and(|contacts| {
        contacts.iter().any(|contact| {
            if !is_parent_or_guardian_relation(contact.get("relation").and_then(Value::as_str)) {
                return false;
            }
            let linked = owner_id.is_some_and(|owner_id| {
                contact
                    .get("related_patient_id")
                    .and_then(Value::as_str)
                    .and_then(|value| Uuid::parse_str(value).ok())
                    == Some(owner_id)
            });
            let contact_name = contact
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase();
            let same_contact = match contact_kind {
                "email" => {
                    normalized_identity_email(contact.get("email").and_then(Value::as_str))
                        .as_deref()
                        == Some(normalized_contact)
                }
                "phone" => {
                    normalized_identity_phone(contact.get("phone").and_then(Value::as_str))
                        .as_deref()
                        == Some(normalized_contact)
                }
                _ => false,
            };
            linked
                || (owner_id.is_none()
                    && !contact_name.is_empty()
                    && contact_name == owner_name
                    && same_contact)
        })
    })
}

pub(super) struct LeadContactIdentity<'a> {
    pub(super) lead_id: Option<Uuid>,
    pub(super) patient_ids: Vec<Uuid>,
    pub(super) first_name: &'a str,
    pub(super) last_name: &'a str,
    pub(super) date_of_birth: Option<NaiveDate>,
    pub(super) email: Option<&'a str>,
    pub(super) phone: Option<&'a str>,
    pub(super) guardians: &'a Value,
}

pub(super) async fn validate_lead_contact_identity(
    state: &AppState,
    candidate: &LeadContactIdentity<'_>,
) -> Result<(), axum::response::Response> {
    validate_lead_contact_identity_from(state, candidate, None).await
}

pub(super) async fn validate_lead_contact_identity_from(
    state: &AppState,
    candidate: &LeadContactIdentity<'_>,
    source: Option<&crate::routes::lead_source_person::SourcePersonData>,
) -> Result<(), axum::response::Response> {
    let email = normalized_identity_email(candidate.email);
    let phone = normalized_identity_phone(candidate.phone);
    if email.is_none() && phone.is_none() {
        return Ok(());
    }

    async fn fetch_conflicts(
        state: &AppState,
        kind: &'static str,
        normalized: Option<&str>,
    ) -> Result<Vec<sqlx::postgres::PgRow>, axum::response::Response> {
        let Some(normalized) = normalized else {
            return Ok(Vec::new());
        };
        sqlx::query(
            r#"SELECT l.id AS owner_lead_id,
                      COALESCE(l.prospect_patient_id, l.repeat_patient_id, l.converted_patient_id) AS owner_patient_id,
                      l.first_name, l.last_name, l.date_of_birth,
                      l.trusted_contacts AS guardians
                 FROM leads l
                WHERE l.qualification_status <> 'archived'
                  AND COALESCE(l.failed_outcome_status, 'none') = 'none'
                  AND (
                    ($1 = 'email' AND lower(btrim(COALESCE(l.email, ''))) = $2)
                    OR ($1 = 'phone' AND (
                      regexp_replace(phone_digits(l.phone), '^00', '') = $2
                      OR regexp_replace(phone_digits(l.whatsapp_number), '^00', '') = $2
                      OR EXISTS (
                        SELECT 1
                          FROM jsonb_array_elements(
                            CASE WHEN jsonb_typeof(l.phones) = 'array' THEN l.phones ELSE '[]'::jsonb END
                          ) item
                         WHERE regexp_replace(phone_digits(item->>'number'), '^00', '') = $2
                      )
                    ))
                  )
                UNION ALL
               SELECT p.source_lead_id AS owner_lead_id, p.id AS owner_patient_id,
                      p.first_name, p.last_name, p.birth_date AS date_of_birth,
                      COALESCE(
                        CASE WHEN jsonb_typeof(p.intake_profile->'trusted_contacts') = 'array'
                          THEN p.intake_profile->'trusted_contacts' ELSE '[]'::jsonb END,
                        '[]'::jsonb
                      ) || COALESCE((
                        SELECT jsonb_agg(jsonb_build_object(
                          'related_patient_id', pr.related_patient_id,
                          'name', COALESCE(NULLIF(btrim(concat_ws(' ', rp.first_name, rp.last_name)), ''), pr.related_name),
                          -- A relation without a patient record carries its own
                          -- e-mail (the conversion and the patient card write it).
                          'email', COALESCE(NULLIF(btrim(rp.email), ''), pr.email),
                          'phone', COALESCE(rp.phone_primary, pr.phone),
                          'relation', pr.relation_type
                        ))
                          FROM patient_relations pr
                          LEFT JOIN patients rp ON rp.id = pr.related_patient_id
                         WHERE pr.patient_id = p.id
                           AND pr.relation_type IN ('parent', 'mother', 'father', 'guardian')
                      ), '[]'::jsonb) AS guardians
                 FROM patients p
                WHERE p.lifecycle_status IN ('prospective', 'active', 'inactive')
                  AND (
                    ($1 = 'email' AND (
                      lower(btrim(COALESCE(p.email, ''))) = $2
                      OR EXISTS (
                        SELECT 1 FROM patient_contacts pc
                         WHERE pc.patient_id = p.id AND pc.contact_kind = 'email'
                           AND lower(btrim(pc.value)) = $2
                      )
                    ))
                    OR ($1 = 'phone' AND (
                      regexp_replace(phone_digits(p.phone_primary), '^00', '') = $2
                      OR regexp_replace(phone_digits(p.phone_secondary), '^00', '') = $2
                      OR EXISTS (
                        SELECT 1 FROM patient_contacts pc
                         WHERE pc.patient_id = p.id AND pc.contact_kind = 'phone'
                           AND regexp_replace(phone_digits(pc.value), '^00', '') = $2
                      )
                    ))
                  )"#,
        )
        .bind(kind)
        .bind(normalized)
        .fetch_all(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(%error, contact_kind = kind, "validate lead contact identity");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate contact identity",
            )
        })
    }

    let (email_conflicts, phone_conflicts) = tokio::try_join!(
        fetch_conflicts(state, "email", email.as_deref()),
        fetch_conflicts(state, "phone", phone.as_deref()),
    )?;

    for (kind, normalized, conflicts) in [
        ("email", email, email_conflicts),
        ("phone", phone, phone_conflicts),
    ] {
        let Some(normalized) = normalized else {
            continue;
        };

        for conflict in conflicts {
            let owner_lead_id: Option<Uuid> = conflict.try_get("owner_lead_id").unwrap_or_default();
            let owner_patient_id: Option<Uuid> =
                conflict.try_get("owner_patient_id").unwrap_or_default();
            if candidate
                .lead_id
                .is_some_and(|lead_id| owner_lead_id == Some(lead_id))
                || owner_patient_id.is_some_and(|id| candidate.patient_ids.contains(&id))
                || source.is_some_and(|source| source.owns(owner_lead_id, owner_patient_id))
            {
                continue;
            }

            let owner_first: String = conflict.try_get("first_name").unwrap_or_default();
            let owner_last: String = conflict.try_get("last_name").unwrap_or_default();
            let owner_name = normalized_person_name(&owner_first, &owner_last);
            let owner_birth_date: Option<NaiveDate> =
                conflict.try_get("date_of_birth").unwrap_or_default();
            let owner_guardians: Value =
                conflict.try_get("guardians").unwrap_or_else(|_| json!([]));
            let candidate_name = normalized_person_name(candidate.first_name, candidate.last_name);
            let today = crate::app_time::today();
            let candidate_is_minor = is_minor_on(candidate.date_of_birth, today);
            let owner_is_minor = is_minor_on(owner_birth_date, today);
            let guardian_exception = (candidate_is_minor
                && !owner_is_minor
                && guardian_contact_matches_owner(
                    candidate.guardians,
                    owner_patient_id,
                    &owner_name,
                    kind,
                    &normalized,
                ))
                || (owner_is_minor
                    && !candidate_is_minor
                    && guardian_contact_matches_owner(
                        &owner_guardians,
                        candidate.patient_ids.first().copied(),
                        &candidate_name,
                        kind,
                        &normalized,
                    ));
            if guardian_exception {
                continue;
            }

            return Err(field_err(
                kind,
                if kind == "email" {
                    "Email is already used by another person"
                } else {
                    "Phone is already used by another person"
                },
            ));
        }
    }

    Ok(())
}
