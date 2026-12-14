use super::*;

async fn require_patient_clinical_access<D: CasesDeps>(
    deps: &D,
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    auth.require_capability(Capability::PatientsMedicalEdit)?;
    let exists =
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM patients WHERE id = $1)")
            .bind(patient_id)
            .fetch_one(&state.db)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, patient_id = %patient_id, "load patient subject");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
            })?;
    if !exists {
        return Err(err(StatusCode::NOT_FOUND, "Patient not found"));
    }
    ensure_patient_access(deps, state, auth, patient_id).await
}

pub(super) async fn require_patient_clinical_write_access<D: CasesDeps>(
    deps: &D,
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    require_patient_clinical_access(deps, state, auth, patient_id).await?;
    ensure_patient_write_access(deps, state, auth, patient_id).await
}

pub(super) async fn require_patient_clinical_read_access<D: CasesDeps>(
    deps: &D,
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    if auth.role != Role::CeoAssistant {
        return require_patient_clinical_access(deps, state, auth, patient_id).await;
    }
    let exists =
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM patients WHERE id = $1)")
            .bind(patient_id)
            .fetch_one(&state.db)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, patient_id = %patient_id, "load patient subject");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
            })?;
    if !exists {
        return Err(err(StatusCode::NOT_FOUND, "Patient not found"));
    }
    if deps.has_patient_access(state, auth, patient_id).await? {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
    }
}

async fn ensure_patient_access<D: CasesDeps>(
    deps: &D,
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    if deps.has_patient_access(state, auth, patient_id).await? {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
    }
}

pub(super) async fn ensure_patient_write_access<D: CasesDeps>(
    deps: &D,
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    ensure_patient_access(deps, state, auth, patient_id).await?;
    if deps
        .has_patient_edit_access(state, auth, patient_id)
        .await?
    {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
    }
}

pub(super) async fn can_access_case<D: CasesDeps>(
    deps: &D,
    state: &AppState,
    auth: &AuthUser,
    case_id: Uuid,
    patient_id: Option<Uuid>,
) -> Result<bool, axum::response::Response> {
    can_access_case_subject(deps, state, auth, case_id, patient_id, None).await
}

pub(super) async fn can_write_case<D: CasesDeps>(
    deps: &D,
    state: &AppState,
    auth: &AuthUser,
    case_id: Uuid,
) -> Result<bool, axum::response::Response> {
    if !can_access_case(deps, state, auth, case_id, None).await? {
        return Ok(false);
    }
    let patient_id =
        sqlx::query_scalar::<_, Option<Uuid>>("SELECT patient_id FROM cases WHERE id = $1")
            .bind(case_id)
            .fetch_optional(&state.db)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, case_id = %case_id, "load case patient for write");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate case access",
                )
            })?
            .flatten();
    match patient_id {
        Some(patient_id) => deps.has_patient_edit_access(state, auth, patient_id).await,
        None => Ok(true),
    }
}

pub(super) async fn can_access_case_subject<D: CasesDeps>(
    deps: &D,
    state: &AppState,
    auth: &AuthUser,
    case_id: Uuid,
    patient_id: Option<Uuid>,
    lead_id: Option<Uuid>,
) -> Result<bool, axum::response::Response> {
    if auth.role.has_full_access() {
        return Ok(true);
    }

    let (patient_id, lead_id, manager_id) = if patient_id.is_none() && lead_id.is_none() {
        let row = sqlx::query(
            "SELECT patient_id, lead_id, manager_id FROM cases WHERE id = $1",
        )
            .bind(case_id)
            .fetch_optional(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, case_id = %case_id, "Failed to load case access context");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate case access")
            })?;

        let Some(row) = row else {
            return Ok(false);
        };
        let manager_id: Uuid = row.try_get("manager_id").map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode case access context",
            )
        })?;
        (
            row.try_get::<Option<Uuid>, _>("patient_id")
                .unwrap_or_default(),
            row.try_get::<Option<Uuid>, _>("lead_id")
                .unwrap_or_default(),
            Some(manager_id),
        )
    } else {
        (patient_id, lead_id, None)
    };

    if let Some(patient_id) = patient_id {
        return deps.has_patient_access(state, auth, patient_id).await;
    }

    if lead_id.is_some() {
        if auth.role == Role::CeoAssistant {
            return Ok(true);
        }
        let manager_id = match manager_id {
            Some(value) => value,
            None => sqlx::query_scalar::<_, Uuid>("SELECT manager_id FROM cases WHERE id = $1")
                .bind(case_id)
                .fetch_optional(&state.db)
                .await
                .map_err(|error| {
                    tracing::error!(error = %error, case_id = %case_id, "load lead case manager");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to validate case access",
                    )
                })?
                .unwrap_or_else(Uuid::nil),
        };
        return Ok(manager_id == auth.user_id);
    }

    Ok(false)
}

pub(super) async fn resolve_case_doctor_label(
    state: &AppState,
    doctor_id: Option<Uuid>,
    free_text: Option<&str>,
) -> Result<Option<String>, axum::response::Response> {
    let normalized_free_text = free_text
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned);

    let Some(doctor_id) = doctor_id else {
        return Ok(normalized_free_text);
    };

    let row = sqlx::query("SELECT name FROM provider_doctors WHERE id = $1")
        .bind(doctor_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, doctor_id = %doctor_id, "resolve case doctor");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate doctor",
            )
        })?;

    let Some(row) = row else {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Doctor not found"));
    };

    let doctor_name = row.try_get::<String, _>("name").unwrap_or_default();
    if doctor_name.trim().is_empty() {
        return Ok(normalized_free_text);
    }

    Ok(Some(normalized_free_text.unwrap_or(doctor_name)))
}
