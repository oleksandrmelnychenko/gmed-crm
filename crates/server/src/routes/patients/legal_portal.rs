use super::*;

#[derive(Deserialize)]
pub(super) struct ActivatePatientPortalAccountRequest {
    pub(super) email: String,
    pub(super) password: Option<String>,
}

#[allow(clippy::result_large_err)]
pub(super) fn profile_value_blank(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => true,
        Some(Value::String(text)) => text.trim().is_empty(),
        Some(Value::Array(items)) => items.is_empty(),
        _ => false,
    }
}

pub(super) const PROFILE_COUNTRY_FIELDS: &[&str] =
    &["nationality", "residence_country", "address_country"];

pub(crate) fn changed_profile_fields(before: &Value, after: &Value) -> Vec<String> {
    let Value::Object(after) = after else {
        return Vec::new();
    };
    let mut changed = after
        .iter()
        .filter(|(key, value)| {
            let previous = before.get(key.as_str());
            if profile_value_blank(previous) && profile_value_blank(Some(*value)) {
                return false;
            }
            match (previous, value) {
                (Some(Value::String(old)), Value::String(new))
                    if PROFILE_COUNTRY_FIELDS.contains(&key.as_str()) =>
                {
                    match (
                        crate::sanctions::normalize::country_code(old),
                        crate::sanctions::normalize::country_code(new),
                    ) {
                        (Some(old_code), Some(new_code)) => old_code != new_code,
                        _ => old.trim() != new.trim(),
                    }
                }
                (Some(Value::String(old)), Value::String(new)) => old.trim() != new.trim(),
                (previous, value) => previous != Some(*value),
            }
        })
        .map(|(key, _)| key.clone())
        .collect::<Vec<_>>();
    changed.sort();
    changed
}

pub(super) fn shown_citizenships(stored: Vec<String>, nationality: Option<&str>) -> Vec<String> {
    if !stored.is_empty() {
        return stored;
    }
    nationality
        .and_then(crate::sanctions::normalize::country_code)
        .map(|code| vec![code])
        .unwrap_or_default()
}

pub(super) type ProfileContact = (String, String, String, bool, Option<String>);

pub(super) fn contact_list_changed_beyond_legacy_fields(
    stored: &[ProfileContact],
    next: &[ProfileContact],
    before: &Value,
    after: &Value,
) -> bool {
    let mut removed: Vec<&ProfileContact> =
        stored.iter().filter(|row| !next.contains(row)).collect();
    let mut added: Vec<&ProfileContact> = next.iter().filter(|row| !stored.contains(row)).collect();
    let text = |profile: &Value, key: &str| {
        profile
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    for (field, kind) in [
        ("phone_primary", "phone"),
        ("phone_secondary", "phone"),
        ("email", "email"),
    ] {
        let old = text(before, field);
        let new = text(after, field);
        if old == new {
            continue;
        }
        if let Some(old) = old
            && let Some(index) = removed
                .iter()
                .position(|row| row.0 == kind && row.2.trim() == old)
        {
            removed.remove(index);
        }
        if let Some(new) = new
            && let Some(index) = added
                .iter()
                .position(|row| row.0 == kind && row.2.trim() == new)
        {
            added.remove(index);
        }
    }
    !removed.is_empty() || !added.is_empty()
}

pub(crate) fn legal_status_changed_keys(stored: &Value, next: &Value) -> Vec<String> {
    let Value::Object(next) = next else {
        return Vec::new();
    };
    let mut changed = next
        .iter()
        .filter(|(key, value)| {
            let previous = stored.get(key.as_str());
            match value {
                Value::Bool(flag) => previous.and_then(Value::as_bool).unwrap_or(false) != *flag,
                Value::Null => !profile_value_blank(previous),
                Value::String(text) => {
                    let default = if key.as_str() == "contract_status" {
                        "not_started"
                    } else {
                        ""
                    };
                    let stored_text = previous
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|stored| !stored.is_empty())
                        .unwrap_or(default);
                    stored_text != text.trim()
                }
                other => previous != Some(*other),
            }
        })
        .map(|(key, _)| key.clone())
        .collect::<Vec<_>>();
    changed.sort();
    changed
}

pub(crate) struct DocumentBoundLegalItem {
    pub(crate) key: &'static str,
    pub(crate) compliance_kind: &'static str,
    pub(crate) template_id: &'static str,
    pub(crate) consent_type: &'static str,
    pub(crate) revoked_key: &'static str,
    pub(super) revoked_reason: &'static str,
}

pub(crate) static DOCUMENT_BOUND_LEGAL_ITEMS: [DocumentBoundLegalItem; 2] = [
    DocumentBoundLegalItem {
        key: "dsgvo_signed",
        compliance_kind: "dsgvo",
        template_id: "privacy_consents",
        consent_type: "dsgvo_data_transfer",
        revoked_key: "dsgvo_revoked_at",
        revoked_reason: "DSGVO consent was revoked on",
    },
    DocumentBoundLegalItem {
        key: "confidentiality_release_signed",
        compliance_kind: "confidentiality_release",
        template_id: "confidentiality_release",
        consent_type: "schweigepflicht_release",
        revoked_key: "confidentiality_release_revoked_at",
        revoked_reason: "Medical confidentiality release was revoked on",
    },
];

pub(crate) async fn withdraw_document_bound_items<'e, E>(
    executor: E,
    patient_id: Uuid,
    consent_types: &[&str],
    revoked_at: chrono::DateTime<chrono::Utc>,
) -> Result<Vec<&'static str>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let mut patch = Map::new();
    let mut withdrawn = Vec::new();
    for item in DOCUMENT_BOUND_LEGAL_ITEMS
        .iter()
        .filter(|item| consent_types.contains(&item.consent_type))
    {
        patch.insert(item.key.to_string(), Value::Bool(false));
        patch.insert(
            item.revoked_key.to_string(),
            Value::String(revoked_at.to_rfc3339()),
        );
        withdrawn.push(item.key);
    }
    if withdrawn.is_empty() {
        return Ok(withdrawn);
    }
    sqlx::query(
        r#"UPDATE patients
           SET legal_status = COALESCE(legal_status, '{}'::jsonb) || $2
                   || CASE WHEN COALESCE(legal_status, '{}'::jsonb)->'compliance_completed'
                                = 'true'::jsonb
                           THEN jsonb_build_object(
                                    'compliance_completed', false,
                                    'compliance_reopened_at', $3::text,
                                    'compliance_reopened_reason', 'consent_revoked',
                                    'compliance_reopened_items', $4::jsonb)
                           ELSE '{}'::jsonb END,
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .bind(Value::Object(patch))
    .bind(revoked_at.to_rfc3339())
    .bind(json!(withdrawn))
    .execute(executor)
    .await?;
    Ok(withdrawn)
}

pub(super) fn compliance_requires_active_consents(items: &[&str]) -> axum::response::Response {
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": "compliance_requires_active_consents",
            "message": "Compliance can be completed only once the revoked consent is signed again",
            "items": items,
        })),
    )
        .into_response()
}

pub(super) fn active_consent_revocations(
    legal_status: &Value,
) -> Vec<(
    &'static DocumentBoundLegalItem,
    chrono::DateTime<chrono::Utc>,
)> {
    DOCUMENT_BOUND_LEGAL_ITEMS
        .iter()
        .filter(|item| legal_status.get(item.key).and_then(Value::as_bool) != Some(true))
        .filter_map(|item| {
            legal_status
                .get(item.revoked_key)
                .and_then(Value::as_str)
                .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
                .map(|value| (item, value.with_timezone(&chrono::Utc)))
        })
        .collect()
}

pub(super) fn consent_revocation_reason(
    item: &DocumentBoundLegalItem,
    revoked_at: chrono::DateTime<chrono::Utc>,
) -> String {
    format!(
        "{} {}",
        item.revoked_reason,
        crate::app_time::date_of(revoked_at).format("%d.%m.%Y")
    )
}

pub(crate) fn manual_document_bound_changes(stored: &Value, sent: &Value) -> Vec<&'static str> {
    DOCUMENT_BOUND_LEGAL_ITEMS
        .iter()
        .filter(|item| {
            sent.get(item.key)
                .and_then(Value::as_bool)
                .is_some_and(|flag| {
                    stored
                        .get(item.key)
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                        != flag
                })
        })
        .map(|item| item.key)
        .collect()
}

pub(super) fn legal_status_requires_signed_document(items: &[&str]) -> axum::response::Response {
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": "legal_status_requires_signed_document",
            "message": "DSGVO consent and the confidentiality release are set only by a signed document (paper-signature scan or electronic signature), not by hand",
            "items": items,
        })),
    )
        .into_response()
}

pub(super) fn without_document_bound_items(mut value: Value) -> Value {
    if let Value::Object(map) = &mut value {
        for item in &DOCUMENT_BOUND_LEGAL_ITEMS {
            map.remove(item.key);
        }
    }
    value
}

pub(super) async fn load_legal_status_evidence(
    state: &AppState,
    patient_id: Uuid,
    legal_status: &Value,
) -> Result<Value, axum::response::Response> {
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, %patient_id, "load legal status evidence");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient legal status",
        )
    };
    let kinds = DOCUMENT_BOUND_LEGAL_ITEMS
        .iter()
        .map(|item| item.compliance_kind.to_string())
        .collect::<Vec<_>>();
    let signed_rows = sqlx::query(
        r#"SELECT d.compliance_kind, d.generated_template_id, d.art,
                  d.id, d.document_number, d.signed_at,
                  COALESCE(NULLIF(btrim(d.auto_name), ''), d.original_filename, 'Document') AS name,
                  CASE WHEN d.ursprung = 'paper_signature' THEN 'paper_signature'
                       WHEN d.signed_by IS NULL THEN 'electronic_signature'
                       ELSE 'signed_document' END AS source
           FROM documents d
           WHERE d.patient_id = $1
             AND d.compliance_kind = ANY($2)
             AND d.signed_at IS NOT NULL
             -- The signed version stays in force while its new version waits
             -- for the signature (fix-98).
             AND (d.status = 'active' OR document_signed_predecessor_in_force(d.id))
             AND d.file_deleted_at IS NULL
           ORDER BY d.signed_at DESC, d.created_at DESC
           LIMIT 200"#,
    )
    .bind(patient_id)
    .bind(&kinds)
    .fetch_all(&state.db)
    .await
    .map_err(failed)?;
    let unsigned_rows = sqlx::query(
        r#"SELECT d.id, d.document_number, d.generated_template_id, d.art,
                  COALESCE(NULLIF(btrim(d.auto_name), ''), d.original_filename, 'Document') AS name,
                  EXISTS(
                      SELECT 1 FROM document_signature_requests request
                      WHERE request.status IN ('submitting', 'submission_unknown', 'pending')
                        AND (request.source_document_id = d.id
                             OR EXISTS(SELECT 1 FROM document_signature_members member
                                       WHERE member.request_id = request.id
                                         AND member.document_id = d.id))
                  ) AS signature_pending
           FROM documents d
           WHERE d.patient_id = $1
             AND d.signed_at IS NULL
             AND d.status <> 'archived'
             AND d.file_deleted_at IS NULL
             AND COALESCE(d.is_medical, false) = false
             AND NOT EXISTS (
                 SELECT 1 FROM documents newer WHERE newer.replaces_document_id = d.id
             )
           ORDER BY d.created_at DESC, d.id DESC
           LIMIT 500"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    .map_err(failed)?;

    let covers = |row: &PgRow, compliance_kind: Option<&str>, item: &DocumentBoundLegalItem| {
        let template = row
            .try_get::<Option<String>, _>("generated_template_id")
            .ok()
            .flatten();
        let art = row.try_get::<String, _>("art").unwrap_or_default();
        compliance_kind.is_some_and(|kind| {
            crate::routes::documents::legal_status_kinds_of_signed_document(
                kind,
                template.as_deref(),
                &art,
            )
            .contains(&item.compliance_kind)
        })
    };
    let revocations = active_consent_revocations(legal_status);

    let mut evidence = serde_json::Map::new();
    for item in &DOCUMENT_BOUND_LEGAL_ITEMS {
        let set = legal_status
            .get(item.key)
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let revoked_at = revocations
            .iter()
            .find(|(revoked, _)| revoked.key == item.key)
            .map(|(_, at)| *at);
        let signed_document = signed_rows
            .iter()
            .find(|row| {
                let kind = row
                    .try_get::<Option<String>, _>("compliance_kind")
                    .ok()
                    .flatten();
                covers(row, kind.as_deref(), item)
            })
            .map(|row| {
                json!({
                    "id": row.try_get::<Uuid, _>("id").ok(),
                    "document_number": row.try_get::<Option<String>, _>("document_number").ok().flatten(),
                    "name": row.try_get::<String, _>("name").unwrap_or_default(),
                    "signed_at": row
                        .try_get::<chrono::DateTime<chrono::Utc>, _>("signed_at")
                        .ok()
                        .map(|value| value.to_rfc3339()),
                    "source": row.try_get::<String, _>("source").unwrap_or_default(),
                })
            });
        let pending_document = unsigned_rows
            .iter()
            .find(|row| {
                let template = row
                    .try_get::<Option<String>, _>("generated_template_id")
                    .ok()
                    .flatten();
                let art = row.try_get::<String, _>("art").unwrap_or_default();
                let kind = crate::routes::documents::compliance_kind_for_signed_document(
                    template.as_deref(),
                    &art,
                );
                covers(row, kind, item)
            })
            .map(|row| {
                json!({
                    "id": row.try_get::<Uuid, _>("id").ok(),
                    "document_number": row.try_get::<Option<String>, _>("document_number").ok().flatten(),
                    "name": row.try_get::<String, _>("name").unwrap_or_default(),
                    "generated_template_id": row.try_get::<Option<String>, _>("generated_template_id").ok().flatten(),
                    "signature_pending": row.try_get::<bool, _>("signature_pending").unwrap_or(false),
                })
            });
        let state_label = match (set, signed_document.is_some(), revoked_at.is_some()) {
            (true, true, _) => "signed",
            (true, false, _) => "manual",
            (false, _, true) => "revoked",
            (false, _, false) => "missing",
        };
        evidence.insert(
            item.compliance_kind.to_string(),
            json!({
                "key": item.key,
                "set": set,
                "state": state_label,
                "revoked_at": revoked_at.map(|value| value.to_rfc3339()),
                "signed_document": signed_document,
                "pending_document": pending_document,
                "template_id": item.template_id,
            }),
        );
    }
    Ok(Value::Object(evidence))
}

pub(super) fn normalize_legal_status(value: Value) -> Result<Value, axum::response::Response> {
    let Value::Object(map) = value else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "legal_status must be an object",
        ));
    };

    let dsgvo_signed = extract_bool_field(&map, "dsgvo_signed")?;
    let confidentiality_release_signed =
        extract_bool_field(&map, "confidentiality_release_signed")?;
    let identity_verified = extract_bool_field(&map, "identity_verified")?;
    let document_pack_complete = extract_bool_field(&map, "document_pack_complete")?;
    let compliance_completed = extract_bool_field(&map, "compliance_completed")?;
    let contract_status = extract_optional_string_field(&map, "contract_status", 100)?;
    let notes = extract_optional_string_field(&map, "notes", 2000)?;

    if let Some(ref status) = contract_status {
        match status.as_str() {
            "not_started" | "pending" | "sent" | "signed" | "expired" | "terminated" => {}
            _ => {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Invalid contract_status",
                ));
            }
        }
    }

    Ok(json!({
        "dsgvo_signed": dsgvo_signed,
        "confidentiality_release_signed": confidentiality_release_signed,
        "identity_verified": identity_verified,
        "document_pack_complete": document_pack_complete,
        "compliance_completed": compliance_completed,
        "contract_status": contract_status,
        "notes": notes,
    }))
}

#[allow(clippy::result_large_err)]
pub(super) fn extract_bool_field(
    map: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<bool, axum::response::Response> {
    match map.get(key) {
        Some(Value::Bool(value)) => Ok(*value),
        Some(_) => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{key} must be a boolean"),
        )),
        None => Ok(false),
    }
}

#[allow(clippy::result_large_err)]
pub(super) fn extract_optional_string_field(
    map: &serde_json::Map<String, Value>,
    key: &str,
    max_len: usize,
) -> Result<Option<String>, axum::response::Response> {
    match map.get(key) {
        Some(Value::String(value)) => {
            let trimmed = value.trim();
            if trimmed.len() > max_len {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    &format!("{key} too long"),
                ));
            }
            if trimmed.is_empty() {
                Ok(None)
            } else {
                Ok(Some(trimmed.to_string()))
            }
        }
        Some(Value::Null) | None => Ok(None),
        Some(_) => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{key} must be a string"),
        )),
    }
}

pub(super) async fn activate_patient_portal_account(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Json(body): Json<ActivatePatientPortalAccountRequest>,
) -> Result<(StatusCode, Json<Value>), axum::response::Response> {
    auth.require_capability(Capability::PatientsEdit)?;

    if !has_patient_edit_access(&state, &auth, patient_uuid).await? {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }

    let email = body.email.trim().to_lowercase();
    if !crate::email_address::is_valid_email(&email) {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid email"));
    }

    let patient = sqlx::query(
        r#"SELECT first_name, last_name, is_active, birth_date
           FROM patients
           WHERE id = $1"#,
    )
    .bind(patient_uuid)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, patient_id = %patient_uuid, "load patient for portal activation");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to activate patient account",
        )
    })?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Patient not found"))?;

    if !patient.try_get::<bool, _>("is_active").unwrap_or(false) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Patient must be active before portal activation",
        ));
    }

    if crate::routes::leads::is_minor_on(
        patient
            .try_get::<Option<chrono::NaiveDate>, _>("birth_date")
            .ok()
            .flatten(),
        crate::app_time::today(),
    ) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A minor gets no own login; the parents use their account",
        ));
    }

    let first_name = patient
        .try_get::<String, _>("first_name")
        .unwrap_or_default();
    let last_name = patient
        .try_get::<String, _>("last_name")
        .unwrap_or_default();
    let patient_name = format!("{first_name} {last_name}").trim().to_string();
    let mut tx = state.db.begin().await.map_err(|error| {
        tracing::error!(%error, patient_id = %patient_uuid, "begin patient portal activation");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to activate patient account",
        )
    })?;

    let linked_accounts = sqlx::query(
        r#"SELECT u.id
           FROM patient_assignments assignment
           JOIN users u ON u.id = assignment.user_id
           WHERE assignment.patient_id = $1
             AND assignment.revoked_at IS NULL
             AND assignment.source <> 'lead_guardian'
             AND u.role = 'patient'
           ORDER BY assignment.assigned_at DESC
           LIMIT 2"#,
    )
    .bind(patient_uuid)
    .fetch_all(&mut *tx)
    .await
    .map_err(|error| {
        tracing::error!(%error, patient_id = %patient_uuid, "inspect linked patient portal account");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to activate patient account",
        )
    })?;

    if linked_accounts.len() > 1 {
        return Err(err(
            StatusCode::CONFLICT,
            "Patient is linked to multiple portal accounts",
        ));
    }

    let reusable_guardian = if linked_accounts.is_empty() {
        crate::routes::lead_portal_account::reusable_guardian_scoped_in_tx(
            &mut tx,
            &email,
            &patient_name,
            patient
                .try_get::<Option<chrono::NaiveDate>, _>("birth_date")
                .ok()
                .flatten(),
            None,
            Some(patient_uuid),
            true,
        )
        .await
        .map_err(|error| {
            tracing::error!(%error,"check guardian account identity");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to activate patient account",
            )
        })?
    } else {
        None
    };
    let converted_request_login: Option<(Uuid, Uuid)> = if linked_accounts.is_empty()
        && reusable_guardian.is_none()
    {
        sqlx::query_as(
            r#"SELECT l.id AS lead_id, u.id AS user_id
               FROM leads l
               JOIN users u ON u.id = l.portal_user_id AND u.role = 'patient'
               WHERE l.converted_patient_id = $1
                 AND lower(btrim(u.email)) = $2
                 AND NOT EXISTS (
                     SELECT 1 FROM lead_portal_access a
                     WHERE a.user_id = u.id AND a.kind = 'guardian'
                 )
                 AND NOT EXISTS (
                     SELECT 1 FROM patient_assignments pa
                     WHERE pa.user_id = u.id AND pa.patient_id <> $1 AND pa.revoked_at IS NULL
                 )
               ORDER BY l.created_at DESC, l.id DESC
               LIMIT 1
               FOR UPDATE OF u"#,
        )
        .bind(patient_uuid)
        .bind(&email)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| {
            tracing::error!(%error, patient_id = %patient_uuid, "find converted lead login during portal activation");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to activate patient account",
            )
        })?
    } else {
        None
    };
    let reused = reusable_guardian.is_some();
    let password_hash = if reused {
        None
    } else {
        let supplied = body.password.as_deref().ok_or_else(|| {
            err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Password is required for a new account or a password reset",
            )
        })?;
        crate::auth::password_policy::validate_password_policy(supplied)
            .map_err(|message| err(StatusCode::UNPROCESSABLE_ENTITY, message))?;
        Some(
            password::hash_password_async(supplied.to_string())
                .await
                .map_err(|error| {
                    tracing::error!(%error,"hash patient portal password");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to activate patient account",
                    )
                })?,
        )
    };
    let mut created = false;
    let user_id = if let Some(linked) = linked_accounts.first() {
        let linked_user_id = linked.try_get::<Uuid, _>("id").map_err(|error| {
            tracing::error!(%error, patient_id = %patient_uuid, "decode linked portal account");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to activate patient account",
            )
        })?;
        crate::routes::lead_portal_account::require_credential_management_scope(
            &state,
            &auth,
            linked_user_id,
            Some(patient_uuid),
        )
        .await?;
        let conflicting_owner = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM users WHERE lower(trim(email)) = $1 AND id <> $2 LIMIT 1",
        )
        .bind(&email)
        .bind(linked_user_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| {
            tracing::error!(%error, patient_id = %patient_uuid, "check portal email ownership");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to activate patient account",
            )
        })?;
        if conflicting_owner.is_some() {
            return Err(err(StatusCode::CONFLICT, "Email already exists"));
        }
        linked_user_id
    } else if let Some(ref guardian) = reusable_guardian {
        guardian.user_id
    } else if let Some((_, converted_user_id)) = converted_request_login {
        converted_user_id
    } else if let Some(owner) =
        crate::routes::lead_portal_account::email_owner(&mut *tx, &email, None)
            .await
            .map_err(|error| {
                tracing::error!(%error,"inspect patient account owner");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to activate patient account",
                )
            })?
    {
        drop(tx);
        return Err(
            crate::routes::lead_portal_account::email_taken_response_for_caller(
                &state, &auth, owner,
            )
            .await,
        );
    } else {
        created = true;
        sqlx::query_scalar::<_, Uuid>(
            r#"INSERT INTO users (email, password_hash, name, role, is_active)
               VALUES ($1, $2, $3, 'patient', true)
               RETURNING id"#,
        )
        .bind(&email)
        .bind(&password_hash)
        .bind(&patient_name)
        .fetch_one(&mut *tx)
        .await
        .map_err(|error| {
            tracing::error!(%error, patient_id = %patient_uuid, "create patient portal account");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to activate patient account",
            )
        })?
    };

    if !created && !reused {
        sqlx::query(
            r#"UPDATE users
               SET email = $2,
                   name = $3,
                   password_history = COALESCE(password_history, '[]'::jsonb)
                                      || jsonb_build_array(password_hash),
                   password_hash = $4,
                   password_changed_at = now(),
                   password_reset_required = false,
                   failed_login_attempts = 0,
                   locked_until = NULL,
                   is_active = true,
                   updated_at = now()
               WHERE id = $1"#,
        )
        .bind(user_id)
        .bind(&email)
        .bind(&patient_name)
        .bind(&password_hash)
        .execute(&mut *tx)
        .await
        .map_err(|error| {
            tracing::error!(%error, patient_id = %patient_uuid, user_id = %user_id, "reactivate patient portal account");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to activate patient account",
            )
        })?;
    }

    sqlx::query(
        r#"INSERT INTO patient_assignments (patient_id, user_id, assigned_by)
           VALUES ($1, $2, $3)
           ON CONFLICT (patient_id, user_id)
           DO UPDATE SET revoked_at = NULL, assigned_by = $3, assigned_at = now(), source = 'manual'"#,
    )
    .bind(patient_uuid)
    .bind(user_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| {
        tracing::error!(%error, patient_id = %patient_uuid, user_id = %user_id, "link patient portal account");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to activate patient account",
        )
    })?;

    sqlx::query("UPDATE patients SET email = $2, updated_at = now() WHERE id = $1")
        .bind(patient_uuid)
        .bind(&email)
        .execute(&mut *tx)
        .await
        .map_err(|error| {
            tracing::error!(%error, patient_id = %patient_uuid, "sync patient portal email");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to activate patient account",
            )
        })?;

    if !reused {
        sqlx::query(
        "UPDATE pending_logins SET status = 'rejected', resolved_at = now()
         WHERE user_id = $1 AND status IN ('pending', 'approved')",
    )
    .bind(user_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| {
        tracing::error!(%error, patient_id = %patient_uuid, user_id = %user_id, "reject pending logins during portal activation");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to activate patient account",
        )
    })?;
    }
    if let Some((lead_id, _)) = converted_request_login {
        sqlx::query(
            "UPDATE consent_records SET patient_id = $2 WHERE lead_id = $1 AND patient_id IS NULL",
        )
        .bind(lead_id)
        .bind(patient_uuid)
        .execute(&mut *tx)
        .await
        .map_err(|error| {
            tracing::error!(%error, patient_id = %patient_uuid, %lead_id, "link converted lead consents");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to activate patient account",
            )
        })?;
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "link_request_login_to_patient",
                Some(auth.user_id),
                "patient",
                Some(patient_uuid),
                json!({
                    "portal_user_id": user_id,
                    "lead_id": lead_id,
                    "reason": "patient_of_age",
                }),
            ),
        )
        .await
        .map_err(|error| {
            tracing::error!(%error, patient_id = %patient_uuid, "audit converted request login");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to activate patient account",
            )
        })?;
    }
    if let Some(guardian) = reusable_guardian {
        if guardian.deactivated_by_coming_of_age {
            sqlx::query(
                "UPDATE users SET is_active = true, updated_at = now()
                 WHERE id = $1 AND role = 'patient' AND NOT is_active",
            )
            .bind(user_id)
            .execute(&mut *tx)
            .await
            .map_err(|error| {
                tracing::error!(%error, patient_id = %patient_uuid, user_id = %user_id, "reactivate coming-of-age guardian login");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to activate patient account",
                )
            })?;
            audit::write_in_transaction(
                &mut tx,
                &audit::domain_event(
                    "reactivate_guardian_for_own_patient",
                    Some(auth.user_id),
                    "patient",
                    Some(patient_uuid),
                    json!({
                        "portal_user_id": user_id,
                        "deactivated_reason": crate::services::coming_of_age::REVOKE_REASON,
                        "password_changed": false,
                    }),
                ),
            )
            .await
            .map_err(|error| {
                tracing::error!(%error, "audit guardian reactivation");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to activate patient account",
                )
            })?;
        }
        crate::routes::lead_portal_account::link_guardian_relationships_in_tx(
            &mut tx,
            user_id,
            patient_uuid,
            auth.user_id,
        )
        .await
        .map_err(|error| {
            tracing::error!(%error,"link guardian relationships");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to activate patient account",
            )
        })?;
        audit::write_in_transaction(&mut tx,&audit::domain_event("reuse_guardian_for_own_patient",Some(auth.user_id),"patient",Some(patient_uuid),json!({"portal_user_id":user_id,"password_changed":false,"child_access_preserved":true}))).await.map_err(|error| { tracing::error!(%error,"audit guardian reuse"); err(StatusCode::INTERNAL_SERVER_ERROR,"Failed to activate patient account") })?;
    }
    crate::routes::lead_portal_account::share_released_documents_in_tx(
        &mut tx,
        patient_uuid,
        auth.user_id,
    )
    .await
    .map_err(|error| {
        tracing::error!(%error, patient_id = %patient_uuid, "share released documents with the portal login");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to activate patient account",
        )
    })?;
    if !created && !reused {
        crate::auth::tokens::revoke_all_families_in_tx(
            &mut tx,
            user_id,
            "patient_account_activated",
        )
        .await
        .map_err(|error| {
            tracing::error!(%error, patient_id = %patient_uuid, user_id = %user_id, "revoke sessions during portal activation");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to activate patient account",
            )
        })?;
    }
    tx.commit().await.map_err(|error| {
        tracing::error!(%error, patient_id = %patient_uuid, user_id = %user_id, "commit patient portal activation");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to activate patient account",
        )
    })?;

    state.audit_sender.try_send(audit::domain_event(
        "activate_patient_portal_account",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "portal_user_id": user_id,
            "email": email,
            "created": created,
            "reused": reused,
            "password_changed": !reused,
        }),
    ));
    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.portal_account_activated",
        patient_uuid,
        json!({ "portal_user_id": user_id, "created": created }),
    )
    .await;

    Ok((
        if created {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
        Json(json!({
            "user_id": user_id,
            "email": email,
            "name": patient_name,
            "role": "patient",
            "is_active": true,
            "created": created,
            "reused": reused,
            "password_changed": !reused,
        })),
    ))
}
