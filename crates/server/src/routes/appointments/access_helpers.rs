use super::*;

pub(in crate::routes) fn initial_interpreter_response(
    auth: &AuthUser,
    interpreter_id: Option<Uuid>,
) -> Option<&'static str> {
    interpreter_id.map(|id| {
        if auth.role == Role::Ceo && id == auth.user_id {
            "accepted"
        } else {
            "pending"
        }
    })
}

pub(super) async fn load_active_interpreter_role(
    state: &AppState,
    auth: &AuthUser,
    user_id: Uuid,
) -> Result<Option<String>, axum::response::Response> {
    match load_active_user_role(state, user_id).await? {
        Some(role) if matches!(role.as_str(), "interpreter" | "teamlead_interpreter") => {
            match crate::services::assignment_eligibility::interpreter_block_reason(
                &state.db, user_id,
            )
            .await
            {
                Ok(None) => Ok(Some(role)),
                Ok(Some(reason)) => Err(err(StatusCode::UNPROCESSABLE_ENTITY, reason)),
                Err(e) => {
                    tracing::error!(error = %e, user_id = %user_id, "Failed to check interpreter status");
                    Err(err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to validate interpreter",
                    ))
                }
            }
        }
        Some(role) if role == "ceo" && auth.role == Role::Ceo && user_id == auth.user_id => {
            Ok(Some(role))
        }
        _ => Ok(None),
    }
}

pub(in crate::routes) const CEO_INTERPRETER_SELF_ONLY_CODE: &str = "ceo_interpreter_self_only";

pub(in crate::routes) const CEO_INTERPRETER_SELF_ONLY_MESSAGE: &str =
    "Only the CEO can book themselves as interpreter";

pub(in crate::routes) async fn is_active_ceo(
    state: &AppState,
    user_id: Uuid,
) -> Result<bool, axum::response::Response> {
    Ok(load_active_user_role(state, user_id).await?.as_deref() == Some("ceo"))
}

pub(super) fn is_appointment_owner_role(role: Role) -> bool {
    let scope = access::AppointmentScope::for_role(role).for_change();
    role.can(Capability::AppointmentsView)
        && role.can(Capability::AppointmentsEdit)
        && (scope.all || scope.as_owner)
}

pub(super) const APPOINTMENT_OWNER_REFUSED: &str = "owner_user_id must reference an active user who can open and work on appointments (CEO, patient manager, interpreter team lead or concierge)";

pub(super) async fn load_active_appointment_owner_role(
    state: &AppState,
    user_id: Uuid,
) -> Result<Option<String>, axum::response::Response> {
    let role = sqlx::query_scalar::<_, String>(
        "SELECT role FROM users WHERE id = $1 AND is_active = true",
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, user_id = %user_id, "Failed to load appointment owner role");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate owner",
        )
    })?;
    Ok(role.filter(|role| {
        crate::auth::middleware::parse_role(role).is_some_and(is_appointment_owner_role)
    }))
}

#[allow(clippy::result_large_err)]
pub(super) fn validate_owner_assignment_rules(
    auth: &AuthUser,
    owner_user_id: Uuid,
    owner_role: &str,
) -> Result<(), axum::response::Response> {
    match auth.role {
        Role::Ceo | Role::PatientManager => Ok(()),
        Role::TeamleadInterpreter => {
            if owner_user_id == auth.user_id || owner_role == "teamlead_interpreter" {
                Ok(())
            } else {
                Err(err(
                    StatusCode::FORBIDDEN,
                    "Teamlead can only assign ownership to self or another interpreter team lead",
                ))
            }
        }
        Role::Concierge => {
            if owner_user_id == auth.user_id && owner_role == "concierge" {
                Ok(())
            } else {
                Err(err(
                    StatusCode::FORBIDDEN,
                    "Concierge can only assign ownership to self",
                ))
            }
        }
        _ => Err(err(StatusCode::FORBIDDEN, "Insufficient permissions")),
    }
}

pub(super) fn resolve_owner_user_id_for_write(
    auth: &AuthUser,
    owner_user_id: Option<Uuid>,
) -> Option<Uuid> {
    owner_user_id.or(match auth.role {
        Role::TeamleadInterpreter | Role::Concierge => Some(auth.user_id),
        _ => None,
    })
}

pub(super) async fn load_active_user_role(
    state: &AppState,
    user_id: Uuid,
) -> Result<Option<String>, axum::response::Response> {
    let row = sqlx::query("SELECT role FROM users WHERE id = $1 AND is_active = true")
        .bind(user_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, user_id = %user_id, "Failed to load user role");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate user")
        })?;

    let Some(row) = row else {
        return Ok(None);
    };

    let role: String = row
        .try_get("role")
        .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate user"))?;

    if matches!(
        role.as_str(),
        "interpreter"
            | "teamlead_interpreter"
            | "patient_manager"
            | "concierge"
            | "billing"
            | "ceo"
            | "ceo_assistant"
            | "it_admin"
    ) {
        Ok(Some(role))
    } else {
        Ok(None)
    }
}

pub(super) async fn ensure_provider_accepts_new_work(
    state: &AppState,
    provider_id: Option<Uuid>,
) -> Result<(), axum::response::Response> {
    let Some(provider_id) = provider_id else {
        return Ok(());
    };
    match crate::services::assignment_eligibility::provider_accepts_new_work(&state.db, provider_id)
        .await
    {
        Ok(Some(false)) => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            crate::services::assignment_eligibility::INACTIVE_PROVIDER_MESSAGE,
        )),
        Ok(_) => Ok(()),
        Err(e) => {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to check provider status");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate provider",
            ))
        }
    }
}

pub(super) async fn validate_provider_doctor_context(
    state: &AppState,
    provider_id: Option<Uuid>,
    doctor_id: Option<Uuid>,
    appointment_type: &str,
) -> Result<(), axum::response::Response> {
    let Some(provider_id) = provider_id else {
        return if doctor_id.is_some() {
            Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "doctor_id requires provider_id",
            ))
        } else {
            Ok(())
        };
    };

    let provider_row = sqlx::query("SELECT provider_type FROM providers WHERE id = $1")
        .bind(provider_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, provider_id = %provider_id, "Failed to validate provider");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate provider",
            )
        })?;
    let Some(provider_row) = provider_row else {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Provider not found"));
    };
    if matches!(appointment_type, "medical" | "non_medical") {
        let provider_type = provider_row
            .try_get::<String, _>("provider_type")
            .unwrap_or_default();
        if provider_type != appointment_type {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Providertyp passt nicht zum Termintyp",
            ));
        }
    }

    if let Some(doctor_id) = doctor_id {
        let row = sqlx::query(
            r#"SELECT doctor_id
               FROM provider_doctor_links
               WHERE provider_id = $1 AND doctor_id = $2"#,
        )
        .bind(provider_id)
        .bind(doctor_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, provider_id = %provider_id, doctor_id = %doctor_id, "Failed to validate provider doctor");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate provider doctor",
            )
        })?;
        if row.is_none() {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Doctor does not belong to provider",
            ));
        }
    }

    Ok(())
}

pub(super) fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (status, Json(serde_json::json!({ "error": status.canonical_reason().unwrap_or("error"), "message": message }))).into_response()
}

pub(in crate::routes) fn coded_err(
    status: StatusCode,
    code: &str,
    message: &str,
) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({ "error": code, "message": message })),
    )
        .into_response()
}

pub(super) fn err_with_details(
    status: StatusCode,
    message: &str,
    details: serde_json::Value,
) -> axum::response::Response {
    let mut body = serde_json::json!({ "error": status.canonical_reason().unwrap_or("error"), "message": message });
    if let (Some(body), Some(details)) = (body.as_object_mut(), details.as_object()) {
        for (key, value) in details {
            body.insert(key.clone(), value.clone());
        }
    }
    (status, Json(body)).into_response()
}

pub(super) async fn ensure_patient_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    crate::routes::patients::ensure_assigned_patient_access(state, auth, patient_id).await
}

pub(super) async fn ensure_patient_change_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    ensure_patient_access(state, auth, patient_id).await?;
    if patient_denied_by_explicit_rule(state, auth, patient_id, true).await? {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }
    Ok(())
}

pub(crate) async fn patient_denied_by_explicit_rule(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    change: bool,
) -> Result<bool, axum::response::Response> {
    if matches!(auth.role, Role::Ceo | Role::Patient) {
        return Ok(false);
    }
    let capabilities: &[AccessCapability] = if change {
        &[AccessCapability::View, AccessCapability::Edit]
    } else {
        &[AccessCapability::View]
    };
    for capability in capabilities {
        let decision = access::resolve_explicit_resource_access(
            &state.db,
            auth.user_id,
            auth.role,
            ResourceAccessRequest {
                resource_type: ResourceType::Patient,
                resource_id: patient_id,
                capability: *capability,
                is_medical: false,
            },
        )
        .await
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = %patient_id, "Failed to resolve explicit patient access");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate patient access",
            )
        })?;
        if matches!(
            decision,
            ResourceAccessDecision::Deny(_) | ResourceAccessDecision::DenySystemBoundary
        ) {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) async fn can_access_appointment(
    state: &AppState,
    auth: &AuthUser,
    appointment_id: Uuid,
    patient_id: Option<Uuid>,
    interpreter_id: Option<Uuid>,
    owner_user_id: Option<Uuid>,
) -> Result<bool, axum::response::Response> {
    appointment_in_scope(
        state,
        auth,
        appointment_id,
        patient_id,
        interpreter_id,
        owner_user_id,
        access::AppointmentAccess::Read,
    )
    .await
}

pub(super) async fn can_change_appointment(
    state: &AppState,
    auth: &AuthUser,
    appointment_id: Uuid,
    patient_id: Option<Uuid>,
    interpreter_id: Option<Uuid>,
    owner_user_id: Option<Uuid>,
) -> Result<bool, axum::response::Response> {
    appointment_in_scope(
        state,
        auth,
        appointment_id,
        patient_id,
        interpreter_id,
        owner_user_id,
        access::AppointmentAccess::Change,
    )
    .await
}

pub(super) async fn appointment_in_scope(
    state: &AppState,
    auth: &AuthUser,
    appointment_id: Uuid,
    patient_id: Option<Uuid>,
    interpreter_id: Option<Uuid>,
    owner_user_id: Option<Uuid>,
    mode: access::AppointmentAccess,
) -> Result<bool, axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(true);
    }

    let (patient_id, interpreter_id, owner_user_id) = match patient_id {
        Some(patient_id) => (patient_id, interpreter_id, owner_user_id),
        None => {
            let row = sqlx::query("SELECT patient_id, interpreter_id, owner_user_id FROM appointments WHERE id = $1")
                .bind(appointment_id)
                .fetch_optional(&state.db)
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, appointment_id = %appointment_id, "Failed to load appointment access context");
                    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate appointment access")
                })?;

            let Some(row) = row else {
                return Ok(false);
            };
            let decode = |_| {
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to decode appointment access context",
                )
            };
            (
                row.try_get::<Uuid, _>("patient_id").map_err(decode)?,
                row.try_get::<Option<Uuid>, _>("interpreter_id")
                    .map_err(decode)?,
                row.try_get::<Option<Uuid>, _>("owner_user_id")
                    .map_err(decode)?,
            )
        }
    };

    let in_scope = access::can_view_appointment_row(
        &state.db,
        access::AppointmentRow {
            role: auth.role,
            user_id: auth.user_id,
            appointment_id,
            patient_id,
            interpreter_id,
            owner_user_id,
        },
        mode,
    )
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, patient_id = %patient_id, "Failed to validate appointment assignment");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate appointment access")
    })?;
    if !in_scope {
        return Ok(false);
    }
    let denied = patient_denied_by_explicit_rule(
        state,
        auth,
        patient_id,
        mode == access::AppointmentAccess::Change,
    )
    .await?;
    Ok(!denied)
}

pub(super) async fn ensure_appointment_order_link_allowed(
    state: &AppState,
    auth: &AuthUser,
    appointment_patient_id: Uuid,
    order_id: Uuid,
) -> Result<(), axum::response::Response> {
    let row = sqlx::query(
        "SELECT patient_id, order_role, status, intake_state FROM orders WHERE id = $1",
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, order_id = %order_id, "Failed to load appointment order link");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate appointment order",
        )
    })?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Order not found"))?;

    let order_status: String = row.try_get("status").unwrap_or_default();
    if matches!(order_status.as_str(), "completed" | "cancelled") {
        return Err(err(
            StatusCode::CONFLICT,
            "Cannot link an appointment to a completed or cancelled order",
        ));
    }
    if order_status == "paused" {
        return Err(crate::routes::orders::order_paused_for_new_work());
    }
    let intake_state: String = row.try_get("intake_state").unwrap_or_default();
    if intake_state == "draft" {
        return Err(err(
            StatusCode::CONFLICT,
            "Cannot link an appointment to a draft order",
        ));
    }
    let order_patient_id: Uuid = match row.try_get::<Option<Uuid>, _>("patient_id") {
        Ok(Some(value)) => value,
        Ok(None) => {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Order has no linked patient yet",
            ));
        }
        Err(_) => {
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode appointment order",
            ));
        }
    };
    let order_role: String = row.try_get("order_role").unwrap_or_default();

    if auth.role == Role::Patient {
        if order_patient_id != appointment_patient_id && order_role != "main" {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Order does not belong to patient",
            ));
        }
    } else if !matches!(auth.role, Role::Ceo) && access::requires_patient_assignment(auth.role) {
        let assigned = access::has_active_patient_assignment(&state.db, order_patient_id, auth.user_id)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, order_id = %order_id, patient_id = %order_patient_id, "Failed to validate appointment order assignment");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate appointment order access",
                )
            })?;
        if !assigned
            || !crate::routes::patients::has_patient_access(state, auth, order_patient_id).await?
        {
            return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
        }
    }

    if order_patient_id == appointment_patient_id {
        return Ok(());
    }

    if order_role != "main" {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Order does not belong to patient",
        ));
    }

    let group_covers_patient = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1
               FROM orders grouped
               WHERE (grouped.id = $1 OR grouped.head_order_id = $1)
                 AND grouped.patient_id = $2
               UNION
               SELECT 1
               FROM appointments a
               JOIN orders grouped_order ON grouped_order.id = a.order_id
               WHERE (grouped_order.id = $1 OR grouped_order.head_order_id = $1)
                 AND a.patient_id = $2
           )"#,
    )
    .bind(order_id)
    .bind(appointment_patient_id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, order_id = %order_id, patient_id = %appointment_patient_id, "Failed to validate appointment order group coverage");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate appointment order",
        )
    })?;

    if group_covers_patient {
        return Ok(());
    }

    let family_relation_covers_patient = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1
               FROM patient_relations pr
               WHERE pr.relation_type IN ('parent', 'mother', 'father', 'child', 'spouse', 'wife', 'husband', 'sibling', 'relative', 'guardian', 'ward', 'caregiver')
                 AND (
                   (pr.patient_id = $1 AND pr.related_patient_id = $2)
                   OR (pr.patient_id = $2 AND pr.related_patient_id = $1)
                 )
           )"#,
    )
    .bind(order_patient_id)
    .bind(appointment_patient_id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, order_id = %order_id, order_patient_id = %order_patient_id, patient_id = %appointment_patient_id, "Failed to validate appointment order family relation");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate appointment order",
        )
    })?;

    if family_relation_covers_patient {
        return Ok(());
    }

    Err(err(
        StatusCode::UNPROCESSABLE_ENTITY,
        "Order does not belong to patient",
    ))
}
