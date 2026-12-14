use super::*;

pub(super) async fn ensure_patient_exists(
    state: &AppState,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    let exists = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM patients WHERE id = $1 AND is_active = true)",
    )
    .bind(patient_id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "validate patient");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate patient",
        )
    })?;

    if exists {
        Ok(())
    } else {
        Err(err(StatusCode::NOT_FOUND, "Patient not found"))
    }
}

pub(super) async fn ensure_patient_access<D: PatientRecommendationsDeps>(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    deps: &D,
) -> Result<(), axum::response::Response> {
    deps.ensure_assigned_patient_access(state, auth, patient_id)
        .await
}

pub(super) async fn ensure_patient_change_access<D: PatientRecommendationsDeps>(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    deps: &D,
) -> Result<(), axum::response::Response> {
    ensure_patient_access(state, auth, patient_id, deps).await?;
    if deps
        .patient_denied_by_explicit_rule(state, auth, patient_id, true)
        .await?
    {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }
    Ok(())
}

pub(super) async fn validate_sources(
    state: &AppState,
    patient_id: Uuid,
    source_doctor_id: Option<Uuid>,
    source_appointment_id: Option<Uuid>,
    source_document_id: Option<Uuid>,
    source_order_id: Option<Uuid>,
) -> Result<(), axum::response::Response> {
    if let Some(order_id) = source_order_id {
        let belongs = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM orders WHERE id = $1 AND patient_id = $2)",
        )
        .bind(order_id)
        .bind(patient_id)
        .fetch_one(&state.db)
        .await
        .unwrap_or(false);
        if !belongs {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Source order does not belong to patient",
            ));
        }
    }

    if let Some(appointment_id) = source_appointment_id {
        let belongs = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM appointments WHERE id = $1 AND patient_id = $2)",
        )
        .bind(appointment_id)
        .bind(patient_id)
        .fetch_one(&state.db)
        .await
        .unwrap_or(false);
        if !belongs {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Source appointment does not belong to patient",
            ));
        }
    }

    if let Some(document_id) = source_document_id {
        let belongs = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM documents WHERE id = $1 AND patient_id = $2)",
        )
        .bind(document_id)
        .bind(patient_id)
        .fetch_one(&state.db)
        .await
        .unwrap_or(false);
        if !belongs {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Source document does not belong to patient",
            ));
        }
    }

    if let Some(doctor_id) = source_doctor_id {
        let exists = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM provider_doctors WHERE id = $1)",
        )
        .bind(doctor_id)
        .fetch_one(&state.db)
        .await
        .unwrap_or(false);
        if !exists {
            return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Unknown doctor"));
        }
    }

    Ok(())
}

pub(super) fn normalize_required_text(
    value: &str,
    message: &str,
) -> Result<String, axum::response::Response> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        Err(err(StatusCode::UNPROCESSABLE_ENTITY, message))
    } else {
        Ok(trimmed.to_string())
    }
}

pub(super) fn normalize_optional_text(value: Option<&str>) -> Option<String> {
    let trimmed = value?.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

pub(super) fn validate_optional_date(
    value: Option<&str>,
) -> Result<Option<String>, axum::response::Response> {
    let Some(raw) = value.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    let bytes = raw.as_bytes();
    let well_formed = raw.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && raw.char_indices().all(|(i, c)| {
            if i == 4 || i == 7 {
                c == '-'
            } else {
                c.is_ascii_digit()
            }
        })
        && chrono::NaiveDate::parse_from_str(raw, "%Y-%m-%d").is_ok();
    if well_formed {
        Ok(Some(raw.to_string()))
    } else {
        Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid date, expected YYYY-MM-DD",
        ))
    }
}

pub(super) fn validate_period(
    valid_from: Option<&str>,
    valid_to: Option<&str>,
) -> Result<(), axum::response::Response> {
    match (valid_from, valid_to) {
        (Some(from), Some(to)) if to < from => Err(crate::coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "recommendation_period_inverted",
            "The end of the validity period lies before its start",
        )),
        _ => Ok(()),
    }
}

pub(super) fn validate_lead_days(
    value: Option<i32>,
) -> Result<Option<i32>, axum::response::Response> {
    match value {
        Some(v) if !(0..=365).contains(&v) => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "reminder_lead_days must be between 0 and 365",
        )),
        other => Ok(other),
    }
}

pub(super) fn normalize_recommendation_type(
    value: Option<&str>,
) -> Result<String, axum::response::Response> {
    let normalized = value.unwrap_or("follow_up").trim().to_lowercase();
    if matches!(
        normalized.as_str(),
        "follow_up"
            | "consultation"
            | "lab_test"
            | "imaging"
            | "document"
            | "medication_review"
            | "other"
    ) {
        Ok(normalized)
    } else {
        Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid recommendation type",
        ))
    }
}

pub(super) fn normalize_priority(value: Option<&str>) -> Result<String, axum::response::Response> {
    let normalized = value.unwrap_or("normal").trim().to_lowercase();
    if matches!(normalized.as_str(), "low" | "normal" | "high" | "urgent") {
        Ok(normalized)
    } else {
        Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid priority"))
    }
}

pub(super) fn normalize_status(value: &str) -> Result<&'static str, axum::response::Response> {
    match value.trim().to_lowercase().as_str() {
        "active" => Ok("active"),
        "completed" => Ok("completed"),
        "declined" => Ok("declined"),
        "cancelled" | "canceled" => Ok("cancelled"),
        "superseded" => Ok("superseded"),
        _ => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid recommendation status",
        )),
    }
}

pub(super) fn lifecycle_for_status(status: &str) -> &'static str {
    match status {
        "active" => "aktiv",
        "completed" => "erfolg",
        "declined" | "cancelled" => "nicht_erfolgt",
        _ => "unbekannt",
    }
}

pub(super) fn status_for_lifecycle(lifecycle: &str, current_status: &str) -> &'static str {
    match lifecycle {
        "aktiv" => "active",
        "erfolg" => "completed",
        "nicht_erfolgt" if current_status == "declined" => "declined",
        "nicht_erfolgt" => "cancelled",
        _ => "superseded",
    }
}

#[allow(clippy::result_large_err)]
pub(super) fn resolve_recommendation_state(
    current_status: &str,
    current_lifecycle: &str,
    status: Option<&'static str>,
    lifecycle: Option<&'static str>,
) -> Result<(String, String), axum::response::Response> {
    let resolved = match (status, lifecycle) {
        (None, None) => (current_status.to_string(), current_lifecycle.to_string()),
        (Some(status), None) => (status.to_string(), lifecycle_for_status(status).to_string()),
        (None, Some(lifecycle)) if lifecycle == lifecycle_for_status(current_status) => {
            (current_status.to_string(), lifecycle.to_string())
        }
        (None, Some(lifecycle)) => (
            status_for_lifecycle(lifecycle, current_status).to_string(),
            lifecycle.to_string(),
        ),
        (Some(status), Some(lifecycle)) if lifecycle_for_status(status) == lifecycle => {
            (status.to_string(), lifecycle.to_string())
        }
        (Some(status), Some(lifecycle)) if lifecycle == current_lifecycle => {
            (status.to_string(), lifecycle_for_status(status).to_string())
        }
        (Some(status), Some(lifecycle)) if status == current_status => (
            status_for_lifecycle(lifecycle, current_status).to_string(),
            lifecycle.to_string(),
        ),
        (Some(_), Some(_)) => {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Recommendation status and lifecycle status do not match",
            ));
        }
    };
    Ok(resolved)
}

pub(super) fn normalize_lifecycle_status(
    value: &str,
) -> Result<&'static str, axum::response::Response> {
    match value.trim().to_lowercase().as_str() {
        "aktiv" => Ok("aktiv"),
        "erfolg" => Ok("erfolg"),
        "nicht_erfolgt" => Ok("nicht_erfolgt"),
        "unbekannt" => Ok("unbekannt"),
        _ => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid lifecycle status",
        )),
    }
}

pub(super) fn normalize_patient_decision(
    value: &str,
) -> Result<&'static str, axum::response::Response> {
    match value.trim().to_lowercase().as_str() {
        "schedule" | "scheduled" | "appointment" => Ok("schedule"),
        "already_done" | "done" => Ok("already_done"),
        "need_consultation" | "consultation" => Ok("need_consultation"),
        "decline" | "declined" => Ok("declined"),
        _ => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Decision must be schedule, already_done, need_consultation or decline",
        )),
    }
}

pub(super) fn parse_due_at(
    value: Option<String>,
) -> Result<Option<DateTime<Utc>>, axum::response::Response> {
    let Some(raw) = value else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }

    if let Ok(value) = DateTime::parse_from_rfc3339(trimmed) {
        return Ok(Some(value.with_timezone(&Utc)));
    }

    if let Ok(date) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        let Some(naive) = date.and_hms_opt(12, 0, 0) else {
            return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid due_at"));
        };
        return Ok(Some(app_time::from_local(naive)));
    }

    Err(err(
        StatusCode::UNPROCESSABLE_ENTITY,
        "Invalid due_at (use RFC3339 or YYYY-MM-DD)",
    ))
}
