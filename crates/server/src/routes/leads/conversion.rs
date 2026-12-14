use super::*;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct LeadPatientContact {
    pub(super) contact_kind: &'static str,
    pub(super) contact_type: &'static str,
    pub(super) value: String,
    pub(super) is_primary: bool,
    pub(super) notes: Option<String>,
}

pub(super) fn contact_key(kind: &str, value: &str) -> String {
    if kind == "phone" {
        value
            .chars()
            .filter(|character| character.is_ascii_digit())
            .collect()
    } else {
        value.trim().to_lowercase()
    }
}

pub(super) fn push_lead_contact(
    contacts: &mut Vec<LeadPatientContact>,
    contact_kind: &'static str,
    contact_type: &'static str,
    value: &str,
    is_primary: bool,
    note: Option<&str>,
) {
    let value = value.trim();
    if value.is_empty() {
        return;
    }
    let key = contact_key(contact_kind, value);
    if key.is_empty() {
        return;
    }

    if let Some(existing) = contacts.iter_mut().find(|contact| {
        contact.contact_kind == contact_kind
            && contact_key(contact.contact_kind, &contact.value) == key
    }) {
        existing.is_primary |= is_primary;
        if let Some(note) = note.filter(|note| !note.trim().is_empty()) {
            match existing.notes.as_mut() {
                Some(notes) if !notes.split("; ").any(|item| item == note) => {
                    notes.push_str("; ");
                    notes.push_str(note);
                }
                None => existing.notes = Some(note.to_string()),
                _ => {}
            }
        }
        return;
    }

    contacts.push(LeadPatientContact {
        contact_kind,
        contact_type,
        value: value.to_string(),
        is_primary,
        notes: note.map(str::to_string),
    });
}

pub(super) fn patient_contact_type(value: Option<&str>) -> (&'static str, Option<&'static str>) {
    match value.unwrap_or_default().trim().to_lowercase().as_str() {
        "work" | "business" => ("work", Some("Work")),
        "mobile" | "cell" => ("private", Some("Mobile")),
        "home" => ("private", Some("Home")),
        "private" => ("private", None),
        "" => ("private", None),
        _ => ("other", Some("Other")),
    }
}

pub(super) fn questionnaire_contact_consent_note(value: Option<bool>) -> Option<&'static str> {
    match value {
        Some(true) => Some("Questionnaire contact consent: granted"),
        Some(false) => Some("Questionnaire contact consent: declined"),
        None => None,
    }
}

pub(super) fn lead_patient_contacts(
    email: Option<&str>,
    email_consent: Option<bool>,
    primary_phone: Option<&str>,
    phones: &Value,
    whatsapp_number: Option<&str>,
    whatsapp_consent: Option<bool>,
) -> Vec<LeadPatientContact> {
    let mut contacts = Vec::new();
    if let Some(email) = email {
        push_lead_contact(
            &mut contacts,
            "email",
            "private",
            email,
            true,
            questionnaire_contact_consent_note(email_consent),
        );
    }
    if let Some(phone) = primary_phone {
        push_lead_contact(&mut contacts, "phone", "private", phone, true, None);
    }

    if let Some(entries) = phones.as_array() {
        for entry in entries {
            let Some(number) = entry.get("number").and_then(Value::as_str) else {
                continue;
            };
            let (contact_type, note) =
                patient_contact_type(entry.get("type").and_then(Value::as_str));
            let has_primary_phone = contacts
                .iter()
                .any(|contact| contact.contact_kind == "phone" && contact.is_primary);
            push_lead_contact(
                &mut contacts,
                "phone",
                contact_type,
                number,
                !has_primary_phone,
                note,
            );
        }
    }

    if let Some(number) = whatsapp_number {
        let has_primary_phone = contacts
            .iter()
            .any(|contact| contact.contact_kind == "phone" && contact.is_primary);
        push_lead_contact(
            &mut contacts,
            "phone",
            "private",
            number,
            !has_primary_phone,
            Some("WhatsApp"),
        );
        if let Some(note) = questionnaire_contact_consent_note(whatsapp_consent) {
            push_lead_contact(
                &mut contacts,
                "phone",
                "private",
                number,
                !has_primary_phone,
                Some(note),
            );
        }
    }

    contacts
}

pub(super) fn patient_country(value: Option<&str>) -> Option<String> {
    let value = value?.trim();
    if value.is_empty() {
        return None;
    }
    let normalized = value.to_uppercase();
    let canonical = match normalized.as_str() {
        "DE" | "GERMANY" => "Germany",
        "UA" | "UKRAINE" => "Ukraine",
        "AT" | "AUSTRIA" => "Austria",
        "CH" | "SWITZERLAND" => "Switzerland",
        "PL" | "POLAND" => "Poland",
        "CZ" | "CZECH REPUBLIC" => "Czech Republic",
        "DK" | "DENMARK" => "Denmark",
        "LV" | "LATVIA" => "Latvia",
        "GR" | "GREECE" => "Greece",
        "TR" | "TURKEY" => "Turkey",
        "AE" | "UNITED ARAB EMIRATES" => "United Arab Emirates",
        "SA" | "SAUDI ARABIA" => "Saudi Arabia",
        "EG" | "EGYPT" => "Egypt",
        "NG" | "NIGERIA" => "Nigeria",
        "GH" | "GHANA" => "Ghana",
        "BR" | "BRAZIL" => "Brazil",
        "CN" | "CHINA" => "China",
        "RU" | "RUSSIA" => "Russia",
        "PK" | "PAKISTAN" => "Pakistan",
        "GB" | "UNITED KINGDOM" => "United Kingdom",
        "US" | "UNITED STATES" => "United States",
        _ => value,
    };
    Some(canonical.to_string())
}

pub(super) fn lead_country_code(value: Option<&str>) -> Option<String> {
    let value = value?.trim();
    if value.is_empty() {
        return None;
    }
    if let Some(code) = crate::services::lead_guardian_identity::iso_country(value) {
        return Some(code);
    }
    crate::routes::patients::ISO_3166_ALPHA_2_COUNTRY_CODES
        .iter()
        .find(|code| {
            patient_country(Some(**code)).is_some_and(|name| name.eq_ignore_ascii_case(value))
        })
        .map(|code| (*code).to_string())
}

pub(super) fn lead_wizard_text(wizard_state: &Value, key: &str) -> Option<String> {
    wizard_state
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

pub(super) fn lead_nationality(
    lead: &sqlx::postgres::PgRow,
    wizard_state: &Value,
) -> Option<String> {
    let stored: Vec<String> = lead.try_get("citizenships").unwrap_or_default();
    crate::services::citizenships::lead_citizenships(
        &stored,
        lead_wizard_text(wizard_state, "registration_country").as_deref(),
    )
    .into_iter()
    .next()
}

pub(super) fn lead_wizard_date(wizard_state: &Value, key: &str) -> Option<NaiveDate> {
    lead_wizard_text(wizard_state, key)
        .and_then(|value| NaiveDate::parse_from_str(&value, "%Y-%m-%d").ok())
}

#[derive(Deserialize)]
pub(super) struct ProspectRequest {
    pub(super) attach_patient_id: Option<Uuid>,
    pub(super) force_create: Option<bool>,
    pub(super) hauptanfragegrund: Option<String>,
    pub(super) zuweiser: Option<String>,
}

pub(super) async fn ensure_prospect_case(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    patient_id: Uuid,
    manager_id: Uuid,
    concern: &str,
    zuweiser: &str,
    retention_years: i64,
) -> Result<(Uuid, String), sqlx::Error> {
    let existing = sqlx::query(
        r#"SELECT id, case_id
           FROM cases
           WHERE lead_id = $1 OR source_lead_id = $1
           ORDER BY (source_lead_id IS NOT DISTINCT FROM $1) DESC, created_at DESC, id DESC
           LIMIT 1"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(row) = existing {
        let id: Uuid = row.try_get("id")?;
        let code: String = row.try_get("case_id")?;
        sqlx::query(
            r#"UPDATE cases
               SET patient_id = $2,
                   lead_id = NULL,
                   source_lead_id = $1,
                   hauptanfragegrund = COALESCE(NULLIF(btrim($3), ''), hauptanfragegrund),
                   zuweiser = COALESCE(NULLIF(btrim($4), ''), zuweiser),
                   retention_until = GREATEST(
                       COALESCE(retention_until, now()),
                       now() + make_interval(years => $5::int)
                   ),
                   updated_at = now()
               WHERE id = $6"#,
        )
        .bind(lead_id)
        .bind(patient_id)
        .bind(concern)
        .bind(zuweiser)
        .bind(retention_years as i32)
        .bind(id)
        .execute(&mut **tx)
        .await?;
        return Ok((id, code));
    }

    let seq: i64 = sqlx::query_scalar::<_, i64>("SELECT nextval('case_id_seq')")
        .fetch_one(&mut **tx)
        .await?;
    let code = format!("C-{}-{:04}", crate::app_time::today().format("%Y%m%d"), seq);
    let id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO cases (case_id, patient_id, source_lead_id, manager_id,
                              hauptanfragegrund, zuweiser, retention_until)
           VALUES ($1, $2, $3, $4, NULLIF(btrim($5), ''),
                   NULLIF(btrim($6), ''), now() + make_interval(years => $7::int))
           RETURNING id"#,
    )
    .bind(&code)
    .bind(patient_id)
    .bind(lead_id)
    .bind(manager_id)
    .bind(concern)
    .bind(zuweiser)
    .bind(retention_years as i32)
    .fetch_one(&mut **tx)
    .await?;
    Ok((id, code))
}

pub(super) async fn ensure_prospect_assignments(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
    case_id: Uuid,
    actor_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"INSERT INTO patient_assignments (patient_id, user_id, assigned_by)
           SELECT $1, $2, $2
           UNION
           SELECT $1, c.manager_id, $2
           FROM cases c
           WHERE c.id = $3
           ON CONFLICT (patient_id, user_id) DO UPDATE
           SET assigned_by = EXCLUDED.assigned_by,
               assigned_at = now(),
               revoked_at = NULL,
               source = 'manual'"#,
    )
    .bind(patient_id)
    .bind(actor_id)
    .bind(case_id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(super) fn prospect_case_response(
    patient_id: Uuid,
    patient_pid: &str,
    case_id: Uuid,
    case_code: &str,
    lifecycle_status: &str,
    already_exists: bool,
    attached: bool,
) -> axum::response::Response {
    Json(json!({
        "patient_id": patient_id,
        "patient_pid": patient_pid,
        "case_id": case_id,
        "case_code": case_code,
        "lifecycle_status": lifecycle_status,
        "already_exists": already_exists,
        "attached": attached,
    }))
    .into_response()
}

pub(super) async fn require_repeat_patient_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    if crate::routes::patients::has_patient_edit_access(state, auth, patient_id).await? {
        Ok(())
    } else {
        Err(err(
            StatusCode::FORBIDDEN,
            "Insufficient permissions for this patient",
        ))
    }
}

pub(super) async fn create_prospect_patient(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    Json(body): Json<ProspectRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::LeadsConvert) {
        return e;
    }

    if let Some(patient_id) = body.attach_patient_id
        && let Err(response) = require_repeat_patient_access(&state, &auth, patient_id).await
    {
        return response;
    }

    let retention_years =
        crate::routes::patients::load_patient_clinical_retention_years(&state, 30).await;

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, lead_id = %lead_id, "begin prospect creation");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let lead = match sqlx::query(
        r#"SELECT id, first_name, middle_name, last_name, suffix,
                  date_of_birth, legal_sex, email, phone, phones, whatsapp_number,
                  country, primary_language, locale,
                  has_insurance, insurance_provider, insurance_number, insurance_type,
                  trusted_contacts,
                  address_supplement, street_address, city, zip_code, notes,
                  primary_concern_text, additional_concerns,
                  qualification_status, converted_patient_id, failed_outcome_status,
                  prospect_patient_id, intake_model, wizard_state, citizenships,
                  to_jsonb(leads) AS lead_snapshot
           FROM leads WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(error) => {
            tracing::error!(error = %error, lead_id = %lead_id, "load lead for prospect creation");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    if let Some(patient_id) = lead
        .try_get::<Option<Uuid>, _>("converted_patient_id")
        .unwrap_or_default()
    {
        return lead_converted_response(patient_id);
    }
    let failed_outcome_status: String = lead
        .try_get("failed_outcome_status")
        .unwrap_or_else(|_| "none".to_string());
    if failed_outcome_status != "none" {
        return err(
            StatusCode::CONFLICT,
            "Failed leads cannot receive a prospect patient",
        );
    }
    let intake_model: String = lead
        .try_get("intake_model")
        .unwrap_or_else(|_| "legacy".to_string());
    if intake_model != "patient_first" {
        return err(
            StatusCode::CONFLICT,
            "Legacy leads keep the copy-on-convert intake flow",
        );
    }

    let concern = body
        .hauptanfragegrund
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            lead.try_get::<Option<String>, _>("primary_concern_text")
                .ok()
                .flatten()
        })
        .unwrap_or_default();
    let zuweiser = body
        .zuweiser
        .as_deref()
        .map(str::trim)
        .unwrap_or_default()
        .to_string();

    if let Some(existing) = lead
        .try_get::<Option<Uuid>, _>("prospect_patient_id")
        .ok()
        .flatten()
    {
        if let Err(response) = require_repeat_patient_access(&state, &auth, existing).await {
            return response;
        }
        let patient =
            match sqlx::query("SELECT patient_id, lifecycle_status FROM patients WHERE id = $1")
                .bind(existing)
                .fetch_optional(&mut *tx)
                .await
            {
                Ok(Some(row)) => row,
                Ok(None) => return err(StatusCode::CONFLICT, "Prospect patient no longer exists"),
                Err(error) => {
                    tracing::error!(error = %error, lead_id = %lead_id, "load existing prospect");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            };
        let (case_uuid, case_code) = match ensure_prospect_case(
            &mut tx,
            lead_id,
            existing,
            auth.user_id,
            &concern,
            &zuweiser,
            retention_years,
        )
        .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, lead_id = %lead_id, "ensure prospect case");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        if let Err(error) =
            ensure_prospect_assignments(&mut tx, existing, case_uuid, auth.user_id).await
        {
            tracing::error!(error = %error, lead_id = %lead_id, patient_id = %existing, "assign existing prospect patient");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        if let Err(error) = tx.commit().await {
            tracing::error!(error = %error, lead_id = %lead_id, "commit prospect lookup");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        let pid: String = patient.try_get("patient_id").unwrap_or_default();
        let lifecycle: String = patient.try_get("lifecycle_status").unwrap_or_default();
        return prospect_case_response(
            existing, &pid, case_uuid, &case_code, &lifecycle, true, false,
        );
    }

    let first_name = [
        lead.try_get::<String, _>("first_name").unwrap_or_default(),
        lead.try_get::<Option<String>, _>("middle_name")
            .unwrap_or_default()
            .unwrap_or_default(),
    ]
    .into_iter()
    .filter(|value| !value.trim().is_empty())
    .collect::<Vec<_>>()
    .join(" ");
    let last_name = [
        lead.try_get::<String, _>("last_name").unwrap_or_default(),
        lead.try_get::<Option<String>, _>("suffix")
            .unwrap_or_default()
            .unwrap_or_default(),
    ]
    .into_iter()
    .filter(|value| !value.trim().is_empty())
    .collect::<Vec<_>>()
    .join(" ");
    let date_of_birth: Option<NaiveDate> = lead.try_get("date_of_birth").ok().flatten();
    let legal_sex: Option<String> = lead.try_get("legal_sex").ok().flatten();
    let gender = match legal_sex.as_deref() {
        Some("female") => Some("female"),
        Some("male") => Some("male"),
        Some("diverse") | Some("no_entry") => Some("diverse"),
        Some(_) | None => None,
    };

    let mut missing = Vec::new();
    if first_name.trim().is_empty() {
        missing.push("first_name");
    }
    if last_name.trim().is_empty() {
        missing.push("last_name");
    }
    if date_of_birth.is_none() {
        missing.push("date_of_birth");
    }
    if gender.is_none() {
        missing.push("legal_sex");
    }
    if !missing.is_empty() {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({
                "error": "Lead master data is incomplete for a prospect patient",
                "missing": missing,
            })),
        )
            .into_response();
    }
    let Some(birth_date) = date_of_birth else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Lead is missing date_of_birth",
        );
    };
    let Some(gender) = gender else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Lead is missing legal_sex",
        );
    };

    if let Some(attach_id) = body.attach_patient_id {
        let lead_email = lead
            .try_get::<Option<String>, _>("email")
            .ok()
            .flatten()
            .filter(|value| !value.trim().is_empty());
        let lead_phone_digits = lead
            .try_get::<Option<String>, _>("phone")
            .ok()
            .flatten()
            .map(|value| {
                value
                    .chars()
                    .filter(char::is_ascii_digit)
                    .collect::<String>()
            })
            .filter(|digits| !digits.is_empty());
        let attachable = match sqlx::query(
            r#"SELECT patient_id, lifecycle_status
               FROM patients
               WHERE id = $1
                 AND lifecycle_status IN ('active', 'inactive')
                 AND (
                   (lower(btrim(first_name)) = lower(btrim($2))
                    AND lower(btrim(last_name)) = lower(btrim($3))
                    AND birth_date = $4)
                   OR ($5::text IS NOT NULL AND lower(btrim(email)) = lower(btrim($5)))
                   OR ($6::text IS NOT NULL AND length($6) >= 6
                       AND phone_digits(phone_primary) LIKE '%' || $6 || '%')
                 )
               FOR UPDATE"#,
        )
        .bind(attach_id)
        .bind(&first_name)
        .bind(&last_name)
        .bind(birth_date)
        .bind(lead_email)
        .bind(lead_phone_digits)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Patient to attach was not found or is not attachable",
                );
            }
            Err(error) => {
                tracing::error!(error = %error, lead_id = %lead_id, "validate attach patient");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        if let Err(error) = sqlx::query(
            "UPDATE leads SET prospect_patient_id = $2, repeat_patient_id = $2 WHERE id = $1",
        )
        .bind(lead_id)
        .bind(attach_id)
        .execute(&mut *tx)
        .await
        {
            tracing::error!(error = %error, lead_id = %lead_id, "attach prospect patient");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        let (case_uuid, case_code) = match ensure_prospect_case(
            &mut tx,
            lead_id,
            attach_id,
            auth.user_id,
            &concern,
            &zuweiser,
            retention_years,
        )
        .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, lead_id = %lead_id, "create case for attached patient");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        if let Err(error) =
            ensure_prospect_assignments(&mut tx, attach_id, case_uuid, auth.user_id).await
        {
            tracing::error!(error = %error, lead_id = %lead_id, patient_id = %attach_id, "assign attached patient");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        if let Err(error) = audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "attach_prospect_patient",
                Some(auth.user_id),
                "lead",
                Some(lead_id),
                json!({ "patient_id": attach_id, "case_id": case_uuid }),
            ),
        )
        .await
        {
            tracing::error!(error = %error, lead_id = %lead_id, "audit prospect attach");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        if let Err(error) = tx.commit().await {
            tracing::error!(error = %error, lead_id = %lead_id, "commit prospect attach");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        crate::realtime::publish_lead_event(
            &state,
            Some(auth.user_id),
            "lead.updated",
            lead_id,
            json!({ "prospect_patient_id": attach_id }),
        )
        .await;
        let pid: String = attachable.try_get("patient_id").unwrap_or_default();
        let lifecycle: String = attachable.try_get("lifecycle_status").unwrap_or_default();
        return prospect_case_response(
            attach_id, &pid, case_uuid, &case_code, &lifecycle, false, true,
        );
    }

    if !body.force_create.unwrap_or(false) {
        let candidates = match sqlx::query(
            r#"SELECT id, patient_id, first_name, last_name, birth_date,
                      lifecycle_status, email, residence_country,
                      lower(btrim(first_name)) = lower(btrim($1))
                          AND lower(btrim(last_name)) = lower(btrim($2))
                          AND birth_date IS NOT DISTINCT FROM $3 AS name_birth_date_match,
                      COALESCE($4::text IS NOT NULL
                          AND lower(btrim(email)) = lower(btrim($4)), false) AS email_match,
                      COALESCE($5::text IS NOT NULL AND length($5) >= 6
                          AND phone_digits(phone_primary) LIKE '%' || $5 || '%', false)
                          AS phone_match
               FROM patients
               WHERE lifecycle_status IN ('active', 'inactive')
                 AND (
                   (lower(btrim(first_name)) = lower(btrim($1))
                    AND lower(btrim(last_name)) = lower(btrim($2))
                    AND birth_date = $3)
                   -- A returning patient often writes in with a new spelling or no
                   -- birth date; the same e-mail or phone still identifies them.
                   OR ($4::text IS NOT NULL AND lower(btrim(email)) = lower(btrim($4)))
                   OR ($5::text IS NOT NULL AND length($5) >= 6
                       AND phone_digits(phone_primary) LIKE '%' || $5 || '%')
                 )
               ORDER BY (lower(btrim(last_name)) = lower(btrim($2)) AND birth_date = $3) DESC,
                        created_at DESC
               LIMIT 5"#,
        )
        .bind(&first_name)
        .bind(&last_name)
        .bind(birth_date)
        .bind(
            lead.try_get::<Option<String>, _>("email")
                .ok()
                .flatten()
                .filter(|value| !value.trim().is_empty()),
        )
        .bind(
            lead.try_get::<Option<String>, _>("phone")
                .ok()
                .flatten()
                .map(|value| {
                    value
                        .chars()
                        .filter(char::is_ascii_digit)
                        .collect::<String>()
                })
                .filter(|digits| !digits.is_empty()),
        )
        .fetch_all(&mut *tx)
        .await
        {
            Ok(rows) => rows,
            Err(error) => {
                tracing::error!(error = %error, lead_id = %lead_id, "search duplicate patients");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        if !candidates.is_empty() {
            let mut payload = Vec::with_capacity(candidates.len());
            for row in candidates {
                let matched_on: Vec<&str> = [
                    ("name_birth_date_match", "name_birth_date"),
                    ("email_match", "email"),
                    ("phone_match", "phone"),
                ]
                .into_iter()
                .filter(|(column, _)| row.try_get::<bool, _>(*column).unwrap_or(false))
                .map(|(_, key)| key)
                .collect();
                let candidate_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
                let accessible =
                    match crate::routes::patients::has_patient_access(&state, &auth, candidate_id)
                        .await
                    {
                        Ok(open) => open,
                        Err(response) => return response,
                    };
                let mut candidate = json!({
                    "id": candidate_id,
                    "accessible": accessible,
                    "matched_on": matched_on,
                    "patient_id": row.try_get::<String, _>("patient_id").unwrap_or_default(),
                    "first_name": row.try_get::<String, _>("first_name").unwrap_or_default(),
                    "last_name": row.try_get::<String, _>("last_name").unwrap_or_default(),
                    "birth_date": "",
                    "lifecycle_status": row
                        .try_get::<String, _>("lifecycle_status")
                        .unwrap_or_default(),
                    "email": null,
                    "residence_country": null,
                });
                if accessible {
                    candidate["birth_date"] = json!(
                        row.try_get::<chrono::NaiveDate, _>("birth_date")
                            .map(|value| value.to_string())
                            .unwrap_or_default()
                    );
                    candidate["email"] = json!(
                        row.try_get::<Option<String>, _>("email")
                            .unwrap_or_default()
                    );
                    candidate["residence_country"] = json!(
                        row.try_get::<Option<String>, _>("residence_country")
                            .unwrap_or_default()
                    );
                }
                payload.push(candidate);
            }
            return Json(json!({ "duplicate_candidates": payload })).into_response();
        }
    }

    let email: Option<String> = lead.try_get("email").ok().flatten();
    let phone: Option<String> = lead.try_get("phone").ok().flatten();
    let lead_country: Option<String> = lead.try_get("country").ok().flatten();
    let country = patient_country(lead_country.as_deref());
    let primary_language: Option<String> = lead.try_get("primary_language").ok().flatten();
    let locale: Option<String> = lead.try_get("locale").ok().flatten();
    let languages: Vec<String> =
        converted_patient_languages(primary_language.as_deref(), locale.as_deref());
    let has_insurance: Option<bool> = lead.try_get("has_insurance").ok().flatten();
    let explicit_insurance_type: Option<String> = lead
        .try_get::<Option<String>, _>("insurance_type")
        .ok()
        .flatten();
    let insurance_type = match has_insurance {
        Some(false) => Some("self_pay".to_string()),
        Some(true) => explicit_insurance_type
            .or_else(|| (country.as_deref() != Some("Germany")).then(|| "foreign".to_string())),
        None => explicit_insurance_type,
    };
    let wizard_state: Value = lead.try_get("wizard_state").unwrap_or_else(|_| json!({}));
    let nationality = lead_nationality(&lead, &wizard_state);
    let identity_document = match load_staff_identity_document(&mut tx, lead_id, &wizard_state)
        .await
    {
        Ok(document) => document,
        Err(error) => {
            tracing::error!(error = %error, lead_id = %lead_id, "load identity document for prospect");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let passport_expiry = identity_document.valid_until;
    let lead_snapshot: Value = lead.try_get("lead_snapshot").unwrap_or_else(|_| json!({}));
    let lead_notes: Option<String> = lead.try_get("notes").ok().flatten();

    let enhanced_check_required =
        match crate::routes::lead_enhanced_check::enhanced_check_triggers(&mut tx, lead_id).await {
            Ok(check) => check.required,
            Err(error) => {
                tracing::error!(error = %error, lead_id = %lead_id, "load lead enhanced check");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };

    let legacy_text = |column: &str| {
        lead.try_get::<Option<String>, _>(column)
            .ok()
            .flatten()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    let prospect_emergency_contact = emergency_contact_for_patient(
        &lead
            .try_get::<Value, _>("trusted_contacts")
            .unwrap_or_else(|_| json!([])),
        (
            legacy_text("trusted_contact_name"),
            legacy_text("trusted_contact_phone"),
            legacy_text("trusted_contact_relation"),
        ),
    );
    let seq: i64 = match sqlx::query_scalar::<_, i64>("SELECT nextval('patient_id_seq')")
        .fetch_one(&mut *tx)
        .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, lead_id = %lead_id, "allocate prospect patient id");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let pid = format!("P-{}-{:04}", crate::app_time::today().format("%Y%m%d"), seq);

    let patient_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO patients (patient_id, first_name, last_name, birth_date, gender,
                                 email, phone_primary, residence_country, languages,
                                 address_supplement, address_street, address_city, address_zip, address_country,
                                 insurance_provider, insurance_number, insurance_type,
                                 emergency_contact_name, emergency_contact_phone,
                                 emergency_contact_relation, intake_profile, legal_status,
                                 notes, source_lead_id, lead_snapshot, created_by,
                                 nationality, passport_expiry, passport_number,
                                 id_document_type, id_issuing_authority, id_issuing_country,
                                 id_issued_on, lifecycle_status, is_active)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $33, $10, $11, $12, $13,
                   $14, $15, $16, $17, $18, $19, $20, $21, $22, $23, $24, $25,
                   $26, $27, $28, $29, $30, $31, $32, 'prospective', false)
           RETURNING id"#,
    )
    .bind(&pid)
    .bind(&first_name)
    .bind(&last_name)
    .bind(birth_date)
    .bind(gender)
    .bind(email)
    .bind(phone.as_deref())
    .bind(country.as_deref())
    .bind(&languages)
    .bind(
        lead.try_get::<Option<String>, _>("street_address")
            .ok()
            .flatten(),
    )
    .bind(lead.try_get::<Option<String>, _>("city").ok().flatten())
    .bind(lead.try_get::<Option<String>, _>("zip_code").ok().flatten())
    .bind(country.as_deref())
    .bind(
        lead.try_get::<Option<String>, _>("insurance_provider")
            .ok()
            .flatten(),
    )
    .bind(
        lead.try_get::<Option<String>, _>("insurance_number")
            .ok()
            .flatten(),
    )
    .bind(insurance_type)
    .bind(prospect_emergency_contact.0)
    .bind(prospect_emergency_contact.1)
    .bind(prospect_emergency_contact.2)
    .bind(json!({ "source": "lead_prospect", "source_lead_id": lead_id }))
    .bind(json!({
        "dsgvo_signed": false,
        "confidentiality_release_signed": false,
        "identity_verified": false,
        "document_pack_complete": false,
        "compliance_completed": false,
        "contract_status": "pending",
        "aml_enhanced_due_diligence_required": enhanced_check_required,
        "aml_enhanced_due_diligence": wizard_state
            .get("aml_enhanced_due_diligence")
            .cloned()
            .unwrap_or_else(|| json!({})),
        "notes": null,
    }))
    .bind(lead_notes.as_deref())
    .bind(lead_id)
    .bind(lead_snapshot)
    .bind(auth.user_id)
    .bind(nationality)
    .bind(passport_expiry)
    .bind(identity_document.number.as_deref())
    .bind(identity_document.document_type.as_deref())
    .bind(identity_document.issuing_authority.as_deref())
    .bind(identity_document.issuing_country.as_deref())
    .bind(identity_document.issued_on)
    .bind(
        lead.try_get::<Option<String>, _>("address_supplement")
            .ok()
            .flatten(),
    )
    .fetch_one(&mut *tx)
    .await
    {
        Ok(id) => id,
        Err(error) => {
            tracing::error!(error = %error, lead_id = %lead_id, "create prospect patient");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    if let Err(error) = sqlx::query("UPDATE leads SET prospect_patient_id = $2 WHERE id = $1")
        .bind(lead_id)
        .bind(patient_id)
        .execute(&mut *tx)
        .await
    {
        tracing::error!(error = %error, lead_id = %lead_id, "store prospect pointer");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) =
        crate::routes::lead_payer::carry_over_to_patient(&mut tx, lead_id, patient_id, false).await
    {
        tracing::error!(error = %error, lead_id = %lead_id, "copy prospect citizenships");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    let (case_uuid, case_code) = match ensure_prospect_case(
        &mut tx,
        lead_id,
        patient_id,
        auth.user_id,
        &concern,
        &zuweiser,
        retention_years,
    )
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, lead_id = %lead_id, "create prospect case");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    if let Err(error) =
        ensure_prospect_assignments(&mut tx, patient_id, case_uuid, auth.user_id).await
    {
        tracing::error!(error = %error, lead_id = %lead_id, patient_id = %patient_id, "assign prospect patient");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "create_prospect_patient",
            Some(auth.user_id),
            "lead",
            Some(lead_id),
            json!({
                "patient_id": patient_id,
                "patient_pid": pid.clone(),
                "case_id": case_uuid,
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %error, lead_id = %lead_id, "audit prospect creation");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, lead_id = %lead_id, "commit prospect creation");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    crate::realtime::publish_lead_event(
        &state,
        Some(auth.user_id),
        "lead.updated",
        lead_id,
        json!({ "prospect_patient_id": patient_id }),
    )
    .await;
    tracing::info!(by = %auth.user_id, lead = %lead_id, patient = %patient_id, "Prospect patient created");

    prospect_case_response(
        patient_id,
        &pid,
        case_uuid,
        &case_code,
        "prospective",
        false,
        false,
    )
}
