use super::*;

pub(crate) fn feedback_role_redacts_clinical(role: Role) -> bool {
    matches!(role, Role::Concierge | Role::TeamleadInterpreter)
        || (!role.can(Capability::PatientsMedicalView) && role != Role::Patient)
}

pub(crate) fn role_can_see_feedback_scores(
    role: Role,
    interpreter_score: Option<i32>,
    concierge_score: Option<i32>,
) -> bool {
    match role {
        role if role.has_full_access() => true,
        Role::CeoAssistant | Role::PatientManager => true,
        Role::TeamleadInterpreter => interpreter_score.is_some(),
        Role::Concierge => concierge_score.is_some(),
        _ => false,
    }
}

pub(crate) fn role_can_see_feedback_row(auth: &AuthUser, row: &sqlx::postgres::PgRow) -> bool {
    role_can_see_feedback_scores(
        auth.role,
        row.try_get::<Option<i32>, _>("interpreter_score")
            .unwrap_or_default(),
        row.try_get::<Option<i32>, _>("concierge_score")
            .unwrap_or_default(),
    )
}

pub(super) async fn filter_accessible_feedback_rows(
    state: &AppState,
    auth: &AuthUser,
    rows: Vec<sqlx::postgres::PgRow>,
) -> Result<Vec<sqlx::postgres::PgRow>, axum::response::Response> {
    let mut allowed_patients: HashMap<Uuid, bool> = HashMap::new();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        if !role_can_see_feedback_row(auth, &row) {
            continue;
        }
        if !auth.role.has_full_access() {
            let patient_id = row
                .try_get::<Uuid, _>("patient_id")
                .unwrap_or_else(|_| Uuid::nil());
            let allowed = if let Some(&cached) = allowed_patients.get(&patient_id) {
                cached
            } else {
                let decision =
                    crate::routes::patients::has_patient_access(state, auth, patient_id).await?;
                allowed_patients.insert(patient_id, decision);
                decision
            };
            if !allowed {
                continue;
            }
        }
        out.push(row);
    }
    Ok(out)
}

pub(super) async fn ensure_feedback_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    interpreter_score: Option<i32>,
    concierge_score: Option<i32>,
) -> Result<(), axum::response::Response> {
    if !role_can_see_feedback_scores(auth.role, interpreter_score, concierge_score) {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }
    if auth.role.has_full_access() {
        return Ok(());
    }
    let allowed = crate::routes::patients::has_patient_access(state, auth, patient_id).await?;
    if !allowed {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }
    Ok(())
}

pub(super) fn feedback_row_json(
    row: sqlx::postgres::PgRow,
    include_internal: bool,
    redact_clinical: bool,
) -> Value {
    let is_medical_provider = row
        .try_get::<Option<String>, _>("provider_type")
        .ok()
        .flatten()
        .as_deref()
        != Some("non_medical");
    let is_medical_appointment = row
        .try_get::<Option<String>, _>("appointment_type")
        .ok()
        .flatten()
        .as_deref()
        == Some("medical");
    let mut object = serde_json::Map::from_iter([
        (
            "id".to_string(),
            json!(row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil())),
        ),
        (
            "patient_id".to_string(),
            json!(
                row.try_get::<Uuid, _>("patient_id")
                    .unwrap_or_else(|_| Uuid::nil())
            ),
        ),
        (
            "patient_pid".to_string(),
            json!(
                row.try_get::<Option<String>, _>("patient_pid")
                    .unwrap_or_default()
            ),
        ),
        (
            "patient_name".to_string(),
            json!(row.try_get::<String, _>("patient_name").unwrap_or_default()),
        ),
        (
            "appointment_id".to_string(),
            json!(
                row.try_get::<Option<Uuid>, _>("appointment_id")
                    .unwrap_or_default()
            ),
        ),
        (
            "appointment_title".to_string(),
            if redact_clinical && is_medical_appointment {
                Value::Null
            } else {
                json!(
                    row.try_get::<Option<String>, _>("appointment_title")
                        .unwrap_or_default()
                )
            },
        ),
        (
            "appointment_date".to_string(),
            json!(
                row.try_get::<Option<chrono::NaiveDate>, _>("appointment_date")
                    .unwrap_or_default()
                    .map(|value| value.to_string())
            ),
        ),
        (
            "provider_id".to_string(),
            if redact_clinical && is_medical_provider {
                Value::Null
            } else {
                json!(
                    row.try_get::<Option<Uuid>, _>("provider_id")
                        .unwrap_or_default()
                )
            },
        ),
        (
            "provider_name".to_string(),
            if redact_clinical && is_medical_provider {
                Value::Null
            } else {
                json!(
                    row.try_get::<Option<String>, _>("provider_name")
                        .unwrap_or_default()
                )
            },
        ),
        (
            "doctor_id".to_string(),
            if redact_clinical {
                Value::Null
            } else {
                json!(
                    row.try_get::<Option<Uuid>, _>("doctor_id")
                        .unwrap_or_default()
                )
            },
        ),
        (
            "doctor_name".to_string(),
            if redact_clinical {
                Value::Null
            } else {
                json!(
                    row.try_get::<Option<String>, _>("doctor_name")
                        .unwrap_or_default()
                )
            },
        ),
        (
            "patient_manager_id".to_string(),
            json!(
                row.try_get::<Option<Uuid>, _>("patient_manager_id")
                    .unwrap_or_default()
            ),
        ),
        (
            "patient_manager_name".to_string(),
            json!(
                row.try_get::<Option<String>, _>("patient_manager_name")
                    .unwrap_or_default()
            ),
        ),
        (
            "interpreter_id".to_string(),
            json!(
                row.try_get::<Option<Uuid>, _>("interpreter_id")
                    .unwrap_or_default()
            ),
        ),
        (
            "interpreter_name".to_string(),
            json!(
                row.try_get::<Option<String>, _>("interpreter_name")
                    .unwrap_or_default()
            ),
        ),
        (
            "concierge_id".to_string(),
            json!(
                row.try_get::<Option<Uuid>, _>("concierge_id")
                    .unwrap_or_default()
            ),
        ),
        (
            "concierge_name".to_string(),
            json!(
                row.try_get::<Option<String>, _>("concierge_name")
                    .unwrap_or_default()
            ),
        ),
        (
            "source".to_string(),
            json!(row.try_get::<String, _>("source").unwrap_or_default()),
        ),
        (
            "status".to_string(),
            json!(row.try_get::<String, _>("status").unwrap_or_default()),
        ),
        (
            "overall_score".to_string(),
            json!(row.try_get::<i32, _>("overall_score").unwrap_or(0)),
        ),
        (
            "patient_manager_score".to_string(),
            json!(
                row.try_get::<Option<i32>, _>("patient_manager_score")
                    .unwrap_or_default()
            ),
        ),
        (
            "interpreter_score".to_string(),
            json!(
                row.try_get::<Option<i32>, _>("interpreter_score")
                    .unwrap_or_default()
            ),
        ),
        (
            "concierge_score".to_string(),
            json!(
                row.try_get::<Option<i32>, _>("concierge_score")
                    .unwrap_or_default()
            ),
        ),
        (
            "treatment_score".to_string(),
            if redact_clinical {
                Value::Null
            } else {
                json!(
                    row.try_get::<Option<i32>, _>("treatment_score")
                        .unwrap_or_default()
                )
            },
        ),
        (
            "doctor_score".to_string(),
            if redact_clinical {
                Value::Null
            } else {
                json!(
                    row.try_get::<Option<i32>, _>("doctor_score")
                        .unwrap_or_default()
                )
            },
        ),
        (
            "organization_score".to_string(),
            json!(
                row.try_get::<Option<i32>, _>("organization_score")
                    .unwrap_or_default()
            ),
        ),
        (
            "service_score".to_string(),
            json!(
                row.try_get::<Option<i32>, _>("service_score")
                    .unwrap_or_default()
            ),
        ),
        (
            "infrastructure_score".to_string(),
            json!(
                row.try_get::<Option<i32>, _>("infrastructure_score")
                    .unwrap_or_default()
            ),
        ),
        (
            "price_value_score".to_string(),
            json!(
                row.try_get::<Option<i32>, _>("price_value_score")
                    .unwrap_or_default()
            ),
        ),
        (
            "treatment_success".to_string(),
            if redact_clinical {
                Value::Null
            } else {
                json!(
                    row.try_get::<Option<String>, _>("treatment_success")
                        .unwrap_or_default()
                )
            },
        ),
        (
            "complication_reported".to_string(),
            if redact_clinical {
                Value::Null
            } else {
                json!(
                    row.try_get::<bool, _>("complication_reported")
                        .unwrap_or(false)
                )
            },
        ),
        (
            "nps_score".to_string(),
            json!(row.try_get::<i32, _>("nps_score").unwrap_or(0)),
        ),
        (
            "comments".to_string(),
            json!(
                row.try_get::<Option<String>, _>("comments")
                    .unwrap_or_default()
            ),
        ),
        (
            "improvement_notes".to_string(),
            json!(
                row.try_get::<Option<String>, _>("improvement_notes")
                    .unwrap_or_default()
            ),
        ),
        (
            "submitted_at".to_string(),
            json!(
                row.try_get::<DateTime<Utc>, _>("submitted_at")
                    .map(|value| value.to_rfc3339())
                    .unwrap_or_default()
            ),
        ),
        (
            "reviewed_at".to_string(),
            json!(
                row.try_get::<Option<DateTime<Utc>>, _>("reviewed_at")
                    .unwrap_or_default()
                    .map(|value| value.to_rfc3339())
            ),
        ),
    ]);

    if include_internal {
        if !redact_clinical {
            object.insert(
                "internal_note".to_string(),
                json!(
                    row.try_get::<Option<String>, _>("internal_note")
                        .unwrap_or_default()
                ),
            );
            object.insert(
                "review_note".to_string(),
                json!(
                    row.try_get::<Option<String>, _>("review_note")
                        .unwrap_or_default()
                ),
            );
        }
        object.insert(
            "submitted_by_name".to_string(),
            json!(
                row.try_get::<Option<String>, _>("submitted_by_name")
                    .unwrap_or_default()
            ),
        );
        object.insert(
            "reviewed_by_name".to_string(),
            json!(
                row.try_get::<Option<String>, _>("reviewed_by_name")
                    .unwrap_or_default()
            ),
        );
    }

    Value::Object(object)
}

#[allow(clippy::result_large_err)]
pub(super) fn validate_feedback_scores(
    body: &CreateFeedbackRequest,
) -> Result<(), axum::response::Response> {
    validate_score_1_5(body.overall_score, "Overall score")?;
    validate_optional_score_1_5(body.patient_manager_score, "Patient manager score")?;
    validate_optional_score_1_5(body.interpreter_score, "Interpreter score")?;
    validate_optional_score_1_5(body.concierge_score, "Concierge score")?;
    validate_optional_score_1_5(body.treatment_score, "Treatment score")?;
    validate_optional_score_1_5(body.doctor_score, "Doctor score")?;
    validate_optional_score_1_5(body.organization_score, "Organization score")?;
    validate_optional_score_1_5(body.service_score, "Service score")?;
    validate_optional_score_1_5(body.infrastructure_score, "Infrastructure score")?;
    validate_optional_score_1_5(body.price_value_score, "Price/value score")?;
    validate_treatment_success(body.treatment_success.as_deref())?;

    if !(0..=10).contains(&body.nps_score) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "NPS score must be between 0 and 10",
        ));
    }

    Ok(())
}

#[allow(clippy::result_large_err)]
pub(super) fn validate_score_1_5(value: i32, label: &str) -> Result<(), axum::response::Response> {
    if (1..=5).contains(&value) {
        Ok(())
    } else {
        Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{label} must be between 1 and 5"),
        ))
    }
}

#[allow(clippy::result_large_err)]
pub(super) fn validate_optional_score_1_5(
    value: Option<i32>,
    label: &str,
) -> Result<(), axum::response::Response> {
    if let Some(value) = value {
        validate_score_1_5(value, label)?;
    }
    Ok(())
}

pub(super) fn appointment_took_place(
    status: &str,
    date: Option<chrono::NaiveDate>,
    time_start: Option<chrono::NaiveTime>,
    time_end: Option<chrono::NaiveTime>,
    now: chrono::NaiveDateTime,
) -> bool {
    if status == "cancelled" {
        return false;
    }
    if status == "completed" {
        return true;
    }
    let Some(date) = date else {
        return false;
    };
    match time_end.or(time_start) {
        Some(time) => date.and_time(time) <= now,
        None => date < now.date(),
    }
}

pub(super) fn normalize_optional(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

pub(super) fn feedback_role_can_review(role: Role) -> bool {
    role != Role::CeoAssistant
}

#[allow(clippy::result_large_err)]
pub(super) fn validate_treatment_success(
    value: Option<&str>,
) -> Result<(), axum::response::Response> {
    match normalize_feedback_treatment_success(value) {
        Some(normalized) if matches!(normalized.as_str(), "no" | "partial" | "yes") => Ok(()),
        Some(_) => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Treatment success must be one of: no, partial, yes",
        )),
        None => Ok(()),
    }
}

pub(super) fn normalize_feedback_treatment_success(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.to_ascii_lowercase())
}

pub(super) async fn load_patient_label(state: &AppState, patient_id: Uuid) -> Option<String> {
    sqlx::query(
        r#"SELECT trim(concat_ws(' ', first_name, last_name)) AS patient_name
           FROM patients
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten()
    .and_then(|row| row.try_get::<String, _>("patient_name").ok())
    .filter(|value| !value.trim().is_empty())
}

pub(super) fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(json!({
            "error": status.canonical_reason().unwrap_or("error"),
            "message": message,
        })),
    )
        .into_response()
}

pub(super) fn coded_err(status: StatusCode, code: &str, message: &str) -> axum::response::Response {
    (status, Json(json!({ "error": code, "message": message }))).into_response()
}
