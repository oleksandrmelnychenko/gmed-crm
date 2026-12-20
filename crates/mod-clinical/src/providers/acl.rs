use super::*;

#[derive(Default)]
pub struct ProviderRuleScope {
    pub(super) record_rule_ids: HashSet<Uuid>,
    pub(super) record_allow_ids: HashSet<Uuid>,
    pub(super) has_all_rule: bool,
    pub(super) has_all_allow: bool,
}

pub async fn load_provider_rule_scope(
    state: &AppState,
    auth: &AuthUser,
    capability: AccessCapability,
) -> Result<ProviderRuleScope, axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(ProviderRuleScope::default());
    }
    let Some(role_name) = role_db_name(auth.role) else {
        return Ok(ProviderRuleScope::default());
    };
    let rows = match sqlx::query(
        r#"SELECT scope_type, resource_id, effect
           FROM (
               SELECT direct.scope_type, direct.resource_id, direct.effect
               FROM staff_user_access_rules direct
               WHERE direct.user_id = $1
                 AND direct.granted_for_role = $2
                 AND direct.resource_type = 'provider'
                 AND direct.capability = $3
                 AND direct.revoked_at IS NULL
                 AND direct.valid_from <= now()
                 AND (direct.valid_until IS NULL OR direct.valid_until > now())

               UNION

               SELECT rule.scope_type, rule.resource_id, rule.effect
               FROM staff_access_profile_assignments assignment
               JOIN staff_access_profiles profile
                 ON profile.id = assignment.profile_id
                AND profile.is_active = true
               JOIN staff_access_profile_roles profile_role
                 ON profile_role.profile_id = profile.id
                AND profile_role.role = $2
               JOIN staff_access_profile_rules rule
                 ON rule.profile_id = profile.id
               WHERE assignment.user_id = $1
                 AND assignment.assigned_for_role = $2
                 AND assignment.revoked_at IS NULL
                 AND assignment.valid_from <= now()
                 AND (assignment.valid_until IS NULL OR assignment.valid_until > now())
                 AND rule.resource_type = 'provider'
                 AND rule.capability = $3
           ) candidates"#,
    )
    .bind(auth.user_id)
    .bind(role_name)
    .bind(capability.as_str())
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, user_id = %auth.user_id, "Failed to load provider access candidates");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to authorize provider access",
            ));
        }
    };

    let mut scope = ProviderRuleScope::default();
    for row in rows {
        let scope_type = row.try_get::<String, _>("scope_type").unwrap_or_default();
        let is_allow = matches!(row.try_get::<String, _>("effect").as_deref(), Ok("allow"));
        if scope_type == "all" {
            scope.has_all_rule = true;
            scope.has_all_allow |= is_allow;
            continue;
        }
        let Ok(provider_id) = row.try_get::<Uuid, _>("resource_id") else {
            continue;
        };
        scope.record_rule_ids.insert(provider_id);
        if is_allow {
            scope.record_allow_ids.insert(provider_id);
        }
    }
    Ok(scope)
}

pub(super) async fn resolve_provider_access(
    state: &AppState,
    auth: &AuthUser,
    provider_id: Uuid,
    provider_type: &str,
    capability: AccessCapability,
) -> Result<bool, axum::response::Response> {
    let decision = resolve_explicit_resource_access(
        &state.db,
        auth.user_id,
        auth.role,
        ResourceAccessRequest {
            resource_type: ResourceType::Provider,
            resource_id: provider_id,
            capability,
            is_medical: false,
        },
    )
    .await
    .map_err(|e| {
        tracing::error!(
            error = %e,
            user_id = %auth.user_id,
            provider_id = %provider_id,
            ?capability,
            "Failed to resolve provider access"
        );
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to authorize provider access",
        )
    })?;

    Ok(match decision {
        ResourceAccessDecision::Allow(_) => true,
        ResourceAccessDecision::DenySystemBoundary | ResourceAccessDecision::Deny(_) => false,
        ResourceAccessDecision::NoExplicitRule => {
            auth.role != Role::Concierge || provider_type == "non_medical"
        }
    })
}

pub(super) async fn can_access_provider(
    state: &AppState,
    auth: &AuthUser,
    provider_id: Uuid,
    provider_type: &str,
    capability: AccessCapability,
) -> Result<bool, axum::response::Response> {
    resolve_provider_access(state, auth, provider_id, provider_type, capability).await
}

pub async fn ensure_provider_access(
    state: &AppState,
    auth: &AuthUser,
    provider_id: Uuid,
    require_edit: bool,
) -> Result<(), axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(());
    }
    auth.require_capability(if require_edit {
        Capability::ProvidersEdit
    } else {
        Capability::ProvidersView
    })?;

    let provider_type = load_provider_type(state, provider_id).await?;
    let capability_count = if require_edit { 2 } else { 1 };
    for capability in [AccessCapability::View, AccessCapability::Edit]
        .into_iter()
        .take(capability_count)
    {
        if !can_access_provider(state, auth, provider_id, &provider_type, capability).await? {
            return Err(err(StatusCode::FORBIDDEN, "Provider is outside user scope"));
        }
    }

    Ok(())
}

pub async fn can_access_provider_with_scope(
    state: &AppState,
    auth: &AuthUser,
    provider_id: Uuid,
    provider_type: &str,
    capability: AccessCapability,
    scope: &ProviderRuleScope,
) -> Result<bool, axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(true);
    }
    if auth.role == Role::Concierge
        && provider_type == "medical"
        && !scope.has_all_allow
        && !scope.record_allow_ids.contains(&provider_id)
    {
        return Ok(false);
    }
    let needs_explicit_resolution = (auth.role == Role::Concierge && provider_type == "medical")
        || scope.has_all_rule
        || scope.record_rule_ids.contains(&provider_id);
    if !needs_explicit_resolution {
        return Ok(true);
    }

    can_access_provider(state, auth, provider_id, provider_type, capability).await
}

pub(super) async fn ensure_cross_provider_use_access(
    state: &AppState,
    auth: &AuthUser,
    source_provider_id: Uuid,
    target_provider_id: Uuid,
) -> Result<(), axum::response::Response> {
    if source_provider_id == target_provider_id || auth.role == Role::Ceo {
        return Ok(());
    }
    let provider_type = load_provider_type(state, target_provider_id).await?;
    for capability in [AccessCapability::View, AccessCapability::Use] {
        if !can_access_provider(state, auth, target_provider_id, &provider_type, capability).await?
        {
            return Err(err(
                StatusCode::FORBIDDEN,
                "Target provider is outside user scope",
            ));
        }
    }
    Ok(())
}

pub(super) fn redact_provider_patient_metrics(item: &mut Value) {
    let Some(object) = item.as_object_mut() else {
        return;
    };
    object.insert("patient_count".to_string(), json!(0));
    object.insert("appointment_count".to_string(), json!(0));
    object.insert("last_interaction_at".to_string(), Value::Null);
}

pub struct LinkedPatientScope {
    pub none: bool,
    pub finance_only: bool,
    pub requires_assignment: bool,
    pub baseline_patient_ids: Vec<Uuid>,
    pub allowed_record_ids: Vec<Uuid>,
    pub record_rule_ids: Vec<Uuid>,
    pub all_decision: Option<bool>,
}

pub async fn load_linked_patient_scope_with_deps<D: ProvidersDeps>(
    deps: &D,
    state: &AppState,
    auth: &AuthUser,
) -> Result<LinkedPatientScope, axum::response::Response> {
    let requires_assignment = access::requires_patient_assignment(auth.role);
    if !can_see_linked_patients(auth.role) {
        return Ok(LinkedPatientScope {
            none: true,
            finance_only: false,
            requires_assignment,
            baseline_patient_ids: Vec::new(),
            allowed_record_ids: Vec::new(),
            record_rule_ids: Vec::new(),
            all_decision: Some(false),
        });
    }
    let rules = deps.load_patient_view_rules(state, auth).await?;
    let mut baseline_patient_ids = HashSet::new();
    if requires_assignment {
        let scope_error = |e: sqlx::Error| {
            tracing::error!(error = %e, user_id = %auth.user_id, "Failed to load linked patient scope");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to authorize provider filter",
            )
        };
        baseline_patient_ids = access::load_active_patient_assignment_set(&state.db, auth.user_id)
            .await
            .map_err(scope_error)?;
        if auth.role == Role::Concierge {
            baseline_patient_ids.extend(
                access::load_active_concierge_task_patient_access_set(&state.db, auth.user_id)
                    .await
                    .map_err(scope_error)?,
            );
        }
    }
    Ok(LinkedPatientScope {
        none: false,
        finance_only: linked_patients_finance_only(auth.role),
        requires_assignment,
        baseline_patient_ids: baseline_patient_ids.into_iter().collect(),
        allowed_record_ids: rules.allowed_record_ids,
        record_rule_ids: rules.record_rule_ids,
        all_decision: rules.all_decision,
    })
}

pub(super) fn can_see_linked_patients(role: Role) -> bool {
    role.can(Capability::PatientsView)
}

pub(super) fn linked_patients_finance_only(role: Role) -> bool {
    role.can(Capability::PatientsView) && !role.can(Capability::AppointmentsView)
}

pub(super) struct ProviderLinkedPatients {
    pub(super) items: Vec<Value>,
    pub(super) restricted: bool,
}

pub async fn can_access_linked_patient(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<bool, axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(true);
    }
    if !can_see_linked_patients(auth.role) {
        return Ok(false);
    }

    let decision = resolve_explicit_resource_access(
        &state.db,
        auth.user_id,
        auth.role,
        ResourceAccessRequest {
            resource_type: ResourceType::Patient,
            resource_id: patient_id,
            capability: AccessCapability::View,
            is_medical: false,
        },
    )
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, user_id = %auth.user_id, "Failed to authorize patient-linked provider filter");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to authorize provider filter",
        )
    })?;
    match decision {
        ResourceAccessDecision::Allow(_) => return Ok(true),
        ResourceAccessDecision::DenySystemBoundary | ResourceAccessDecision::Deny(_) => {
            return Ok(false);
        }
        ResourceAccessDecision::NoExplicitRule => {}
    }

    if !access::requires_patient_assignment(auth.role) {
        return Ok(true);
    }
    if access::has_active_patient_assignment(&state.db, patient_id, auth.user_id)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = %patient_id, user_id = %auth.user_id, "Failed to validate patient assignment for provider filter");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to authorize provider filter",
            )
        })?
    {
        return Ok(true);
    }
    if auth.role != Role::Concierge {
        return Ok(false);
    }

    access::has_active_concierge_task_patient_access(
        &state.db,
        patient_id,
        auth.user_id,
    )
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, user_id = %auth.user_id, "Failed to validate concierge patient task for provider filter");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to authorize provider filter",
        )
    })
}

pub(super) async fn filter_accessible_patient_items(
    state: &AppState,
    auth: &AuthUser,
    items: Vec<Value>,
    patient_id_key: &str,
) -> Result<Vec<Value>, axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(items);
    }

    let mut visible = Vec::with_capacity(items.len());
    for item in items {
        let Some(patient_id) = item
            .get(patient_id_key)
            .and_then(Value::as_str)
            .and_then(|value| Uuid::parse_str(value).ok())
        else {
            continue;
        };
        if can_access_linked_patient(state, auth, patient_id).await? {
            visible.push(item);
        }
    }
    Ok(visible)
}

pub(super) async fn filter_doctor_linked_patient_items(
    state: &AppState,
    auth: &AuthUser,
    doctors: &mut [Value],
) -> Result<(), axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(());
    }

    for doctor in doctors {
        let linked_patients = doctor
            .as_object_mut()
            .and_then(|object| object.remove("linked_patients"))
            .and_then(|value| value.as_array().cloned())
            .unwrap_or_default();
        let original_count = linked_patients.len();
        let linked_patients =
            filter_accessible_patient_items(state, auth, linked_patients, "id").await?;
        let visible_count = linked_patients.len();
        let Some(object) = doctor.as_object_mut() else {
            continue;
        };
        object.insert("linked_patients".to_string(), json!(linked_patients));
        object.insert("patient_count".to_string(), json!(visible_count));
        if visible_count != original_count {
            object.insert("appointment_count".to_string(), json!(0));
        }
    }
    Ok(())
}

#[allow(clippy::result_large_err)]
pub(super) fn require_provider_catalog_read(
    auth: &AuthUser,
    portal_and_admin: bool,
) -> Result<(), axum::response::Response> {
    if auth.can(Capability::ProvidersView)
        || (portal_and_admin && matches!(auth.role, Role::Patient | Role::ItAdmin))
    {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
    }
}

#[allow(clippy::result_large_err)]
pub(super) fn require_provider_directory_read(
    auth: &AuthUser,
) -> Result<(), axum::response::Response> {
    auth.require_capability(Capability::ProvidersView)
}

pub(super) fn provider_prices_hidden(role: Role) -> bool {
    matches!(role, Role::Interpreter | Role::TeamleadInterpreter)
}

/// The price range of a work type is the price of a medical service. The
/// interpreter team reads no provider prices at all; the concierge keeps the
/// prices of his own non-medical partners, but not this range (owner decision
/// 2026-12-20: the concierge sees no money of the medical side).
pub(super) fn work_type_prices_hidden(role: Role) -> bool {
    provider_prices_hidden(role) || role == Role::Concierge
}

pub(super) fn without_work_type_prices(mut item: serde_json::Value) -> serde_json::Value {
    if let Some(object) = item.as_object_mut() {
        object.insert("min_price_eur".to_string(), serde_json::Value::Null);
        object.insert("max_price_eur".to_string(), serde_json::Value::Null);
    }
    item
}

pub(super) async fn audit(
    state: &AppState,
    user_id: Uuid,
    action: &str,
    entity_type: &str,
    entity_id: Option<Uuid>,
    new_value: Option<serde_json::Value>,
) -> Result<(), sqlx::Error> {
    let context = match new_value {
        Some(value) => serde_json::json!({ "new_value": value }),
        None => serde_json::json!({}),
    };
    state.audit_sender.try_send(audit_mod::domain_event(
        action.to_string(),
        Some(user_id),
        entity_type.to_string(),
        entity_id,
        context,
    ));
    Ok(())
}

pub(super) fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(json!({ "error": status.canonical_reason().unwrap_or("error"), "message": message })),
    )
        .into_response()
}
