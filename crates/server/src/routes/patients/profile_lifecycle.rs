use super::*;

#[allow(clippy::result_large_err)]
pub(super) fn normalize_optional_text(
    value: Option<String>,
    field_name: &str,
    max_len: usize,
) -> Result<Option<String>, axum::response::Response> {
    match value {
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.len() > max_len {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    &format!("{field_name} too long"),
                ));
            }
            Ok((!trimmed.is_empty()).then(|| trimmed.to_string()))
        }
        None => Ok(None),
    }
}

#[allow(clippy::result_large_err)]
pub(super) fn normalize_patient_text_patch(
    value: Option<Value>,
    current: Option<String>,
    field_name: &str,
) -> Result<Option<String>, axum::response::Response> {
    match value {
        None => Ok(current),
        Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => {
            let trimmed = value.trim();
            Ok((!trimmed.is_empty()).then(|| trimmed.to_string()))
        }
        Some(_) => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{field_name} must be a string or null"),
        )),
    }
}

#[allow(clippy::result_large_err)]
pub(super) fn normalize_patient_insurance_type_patch(
    value: Option<Value>,
    current: Option<String>,
) -> Result<Option<String>, axum::response::Response> {
    let normalized = normalize_patient_text_patch(value, current, "insurance_type")?;
    if let Some(ref insurance_type) = normalized {
        match insurance_type.as_str() {
            "private" | "public" | "self_pay" | "foreign" => {}
            _ => {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Invalid insurance type",
                ));
            }
        }
    }
    Ok(normalized)
}

#[allow(clippy::result_large_err)]
pub(super) fn normalize_optional_json_object(
    value: Option<Value>,
    field_name: &str,
) -> Result<Option<Value>, axum::response::Response> {
    match value {
        Some(Value::Object(map)) => Ok(Some(Value::Object(map))),
        Some(Value::Null) => Ok(None),
        Some(_) => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{field_name} must be a JSON object"),
        )),
        None => Ok(None),
    }
}

#[allow(clippy::result_large_err)]
pub(super) fn normalize_required_text(
    value: &str,
    field_name: &str,
    max_len: usize,
) -> Result<String, axum::response::Response> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{field_name} required"),
        ));
    }
    if trimmed.len() > max_len {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{field_name} too long"),
        ));
    }
    Ok(trimmed.to_string())
}

#[allow(clippy::result_large_err)]
pub(super) fn parse_optional_naive_date(
    value: Option<String>,
    field_name: &str,
) -> Result<Option<chrono::NaiveDate>, axum::response::Response> {
    match value {
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                return Ok(None);
            }
            chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
                .map(Some)
                .map_err(|_| {
                    err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        &format!("Invalid {field_name} format"),
                    )
                })
        }
        None => Ok(None),
    }
}

#[allow(clippy::result_large_err)]
pub(super) fn parse_optional_patch_naive_date(
    value: Option<String>,
    field_name: &str,
) -> Result<Option<Option<chrono::NaiveDate>>, axum::response::Response> {
    match value {
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                return Ok(Some(None));
            }
            chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
                .map(|parsed| Some(Some(parsed)))
                .map_err(|_| {
                    err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        &format!("Invalid {field_name} format"),
                    )
                })
        }
        None => Ok(None),
    }
}

#[allow(clippy::result_large_err)]
pub(super) fn normalize_functional_labels(
    value: Option<Vec<String>>,
) -> Result<Option<Vec<String>>, axum::response::Response> {
    let Some(values) = value else {
        return Ok(None);
    };

    let mut normalized = Vec::new();
    for raw in values {
        let label = raw.trim().to_lowercase().replace([' ', '-'], "_");
        if label.is_empty() {
            continue;
        }
        if !ALLOWED_PATIENT_FUNCTIONAL_LABELS.contains(&label.as_str()) {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid functional label",
            ));
        }
        if !normalized.iter().any(|existing| existing == &label) {
            normalized.push(label);
        }
    }

    Ok(Some(normalized))
}

pub(super) async fn activate_patient(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsEdit) {
        return e;
    }
    match has_patient_edit_access(&state, &auth, patient_id).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    match sqlx::query(
        r#"UPDATE patients
           SET lifecycle_status = 'active', is_active = true, inactive_since = NULL, updated_at = now()
           WHERE id = $1 AND lifecycle_status = 'inactive'"#,
    )
    .bind(patient_id)
    .execute(&state.db)
    .await
    {
        Ok(r) if r.rows_affected() > 0 => {
            state.audit_sender.try_send(audit::domain_event(
                "activate_patient",
                Some(auth.user_id),
                "patient",
                Some(patient_id),
                serde_json::json!({}),
            ));
            tracing::info!(by = %auth.user_id, patient = %patient_id, "Patient activated");
            crate::realtime::publish_patient_event(
                &state,
                Some(auth.user_id),
                "patient.activated",
                patient_id,
                serde_json::json!({}),
            )
            .await;
            Json(serde_json::json!({"ok": true})).into_response()
        }
        Ok(_) => {
            let lifecycle: Option<String> =
                sqlx::query_scalar("SELECT lifecycle_status FROM patients WHERE id = $1")
                    .bind(patient_id)
                    .fetch_optional(&state.db)
                    .await
                    .unwrap_or_default();
            match lifecycle.as_deref() {
                Some("prospective") => err(
                    StatusCode::CONFLICT,
                    "Prospective patients are activated through lead conversion",
                ),
                Some(_) => err(StatusCode::NOT_FOUND, "Patient not found or already active"),
                None => err(StatusCode::NOT_FOUND, "Patient not found or already active"),
            }
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to activate patient");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to activate patient",
            )
        }
    }
}

pub(super) async fn deactivate_patient(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsEdit) {
        return e;
    }
    match has_patient_secondary_capability_access(&state, &auth, patient_id, AccessCapability::Edit)
        .await
    {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let anonymized = match sqlx::query_scalar::<_, bool>(
        "SELECT (legal_status->>'anonymized_at') IS NOT NULL FROM patients WHERE id = $1",
    )
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(value) => value.unwrap_or(false),
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "Failed to read patient erasure state");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to deactivate patient",
            );
        }
    };
    if anonymized {
        return err(StatusCode::LOCKED, "patient record is anonymized");
    }
    match sqlx::query(
        r#"UPDATE patients
           SET lifecycle_status = 'inactive', is_active = false, inactive_since = now(), updated_at = now()
           WHERE id = $1 AND lifecycle_status = 'active'"#,
    )
    .bind(patient_id)
    .execute(&state.db)
    .await
    {
        Ok(r) if r.rows_affected() > 0 => {
            state.audit_sender.try_send(audit::domain_event(
                "deactivate_patient",
                Some(auth.user_id),
                "patient",
                Some(patient_id),
                serde_json::json!({}),
            ));
            tracing::info!(by = %auth.user_id, patient = %patient_id, "Patient deactivated");
            crate::realtime::publish_patient_event(
                &state,
                Some(auth.user_id),
                "patient.deactivated",
                patient_id,
                serde_json::json!({}),
            )
            .await;
            Json(serde_json::json!({"ok": true})).into_response()
        }
        Ok(_) => {
            let lifecycle: Option<String> =
                sqlx::query_scalar("SELECT lifecycle_status FROM patients WHERE id = $1")
                    .bind(patient_id)
                    .fetch_optional(&state.db)
                    .await
                    .unwrap_or_default();
            match lifecycle.as_deref() {
                Some("prospective") => err(
                    StatusCode::CONFLICT,
                    "Prospective patients follow the lead lifecycle",
                ),
                Some(_) => err(
                    StatusCode::NOT_FOUND,
                    "Patient not found or already inactive",
                ),
                None => err(
                    StatusCode::NOT_FOUND,
                    "Patient not found or already inactive",
                ),
            }
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to deactivate patient");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to deactivate patient",
            )
        }
    }
}

pub(super) async fn delete_patient(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[Role::Ceo]) {
        return e;
    }

    let exists =
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM patients WHERE id = $1)")
            .bind(patient_id)
            .fetch_one(&state.db)
            .await;

    match exists {
        Ok(true) => err(
            StatusCode::CONFLICT,
            "Direct patient deletion is disabled. Use the DSGVO compliance workflow.",
        ),
        Ok(false) => err(StatusCode::NOT_FOUND, "Patient not found"),
        Err(e) => {
            tracing::error!(error = %e, "Failed to validate patient deletion");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate patient deletion",
            )
        }
    }
}
