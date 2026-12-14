use super::*;

#[derive(Debug, Clone)]
pub(super) struct FieldPolicy {
    pub(super) access_level: String,
    pub(super) condition_type: Option<String>,
}

#[derive(Clone, Copy)]
pub(super) struct PatientRuleCandidate {
    pub(super) allow: bool,
    pub(super) source_priority: i32,
    pub(super) specificity: i32,
}

#[derive(Default)]
pub(crate) struct PatientViewRuleScope {
    pub(super) all: Vec<PatientRuleCandidate>,
    pub(super) records: HashMap<Uuid, Vec<PatientRuleCandidate>>,
}

impl PatientViewRuleScope {
    pub(crate) fn decision(&self, patient_id: Uuid) -> Option<bool> {
        self.all
            .iter()
            .chain(
                self.records
                    .get(&patient_id)
                    .into_iter()
                    .flat_map(|rules| rules.iter()),
            )
            .max_by_key(|rule| {
                (
                    rule.source_priority,
                    rule.specificity,
                    if rule.allow { 0 } else { 1 },
                )
            })
            .map(|rule| rule.allow)
    }

    pub(crate) fn all_decision(&self) -> Option<bool> {
        self.all
            .iter()
            .max_by_key(|rule| {
                (
                    rule.source_priority,
                    rule.specificity,
                    if rule.allow { 0 } else { 1 },
                )
            })
            .map(|rule| rule.allow)
    }

    pub(crate) fn allowed_record_ids(&self) -> impl Iterator<Item = Uuid> + '_ {
        self.records
            .keys()
            .copied()
            .filter(|patient_id| self.decision(*patient_id) == Some(true))
    }

    pub(crate) fn record_rule_ids(&self) -> impl Iterator<Item = Uuid> + '_ {
        self.records.keys().copied()
    }

    pub(crate) fn not_denied_sql(&self, patient_col: &str) -> String {
        let uuid_array = |ids: Vec<Uuid>| {
            if ids.is_empty() {
                "ARRAY[]::uuid[]".to_string()
            } else {
                format!(
                    "ARRAY[{}]::uuid[]",
                    ids.iter()
                        .map(|id| format!("'{id}'"))
                        .collect::<Vec<_>>()
                        .join(",")
                )
            }
        };
        let denied: Vec<Uuid> = self
            .record_rule_ids()
            .filter(|id| self.decision(*id) == Some(false))
            .collect();
        if self.all_decision() == Some(false) {
            let ruled_allowed: Vec<Uuid> = self.allowed_record_ids().collect();
            return format!(
                "({patient_col} IS NULL OR {patient_col} = ANY({}))",
                uuid_array(ruled_allowed)
            );
        }
        if denied.is_empty() {
            return "TRUE".to_string();
        }
        format!(
            "({patient_col} IS NULL OR NOT ({patient_col} = ANY({})))",
            uuid_array(denied)
        )
    }
}

pub(crate) async fn patient_not_denied_sql(
    state: &AppState,
    auth: &AuthUser,
    patient_col: &str,
) -> Result<String, axum::response::Response> {
    Ok(load_patient_view_rule_scope(state, auth)
        .await?
        .not_denied_sql(patient_col))
}

pub(crate) async fn birth_date_visible(
    state: &AppState,
    auth: &AuthUser,
) -> Result<bool, axum::response::Response> {
    let policies = load_patient_field_policies(state, auth).await?;
    Ok(matches!(
        field_access(&policies, "birth_date", auth.role.has_full_access()),
        Some(FieldAccess::Visible)
    ))
}

pub(crate) async fn filter_list_visible_patients(
    state: &AppState,
    auth: &AuthUser,
    patient_ids: Vec<Uuid>,
) -> Result<Vec<Uuid>, axum::response::Response> {
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, user_id = %auth.user_id, "Failed to load patient access scope");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate patient access",
        )
    };
    let view_rule_scope = load_patient_view_rule_scope(state, auth).await?;
    let requires_patient_assignment = access::requires_patient_assignment(auth.role);
    let mut baseline = HashSet::new();
    if requires_patient_assignment {
        baseline = access::load_active_patient_assignment_set(&state.db, auth.user_id)
            .await
            .map_err(failed)?;
        if auth.role == Role::Concierge {
            baseline.extend(
                access::load_active_concierge_task_patient_access_set(&state.db, auth.user_id)
                    .await
                    .map_err(failed)?,
            );
        }
    }
    Ok(patient_ids
        .into_iter()
        .filter(|patient_id| {
            let baseline_allows = !requires_patient_assignment || baseline.contains(patient_id);
            view_rule_scope
                .decision(*patient_id)
                .unwrap_or(baseline_allows)
        })
        .collect())
}

pub(crate) async fn load_patient_view_rule_scope(
    state: &AppState,
    auth: &AuthUser,
) -> Result<PatientViewRuleScope, axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(PatientViewRuleScope::default());
    }
    let Some(role_name) = access::role_db_name(auth.role) else {
        return Ok(PatientViewRuleScope::default());
    };

    let rows = sqlx::query(
        r#"SELECT scope_type, resource_id, effect, source_priority, specificity
           FROM (
               SELECT direct.scope_type,
                      direct.resource_id,
                      direct.effect,
                      2::int AS source_priority,
                      CASE direct.scope_type WHEN 'record' THEN 2 ELSE 1 END AS specificity
               FROM staff_user_access_rules direct
               WHERE direct.user_id = $1
                 AND direct.granted_for_role = $2
                 AND direct.resource_type = 'patient'
                 AND direct.capability = 'view'
                 AND direct.revoked_at IS NULL
                 AND direct.valid_from <= now()
                 AND (direct.valid_until IS NULL OR direct.valid_until > now())

               UNION ALL

               SELECT rule.scope_type,
                      rule.resource_id,
                      rule.effect,
                      1::int AS source_priority,
                      CASE rule.scope_type WHEN 'record' THEN 2 ELSE 1 END AS specificity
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
                 AND rule.resource_type = 'patient'
                 AND rule.capability = 'view'
           ) candidates"#,
    )
    .bind(auth.user_id)
    .bind(role_name)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(
            error = %e,
            user_id = %auth.user_id,
            "Failed to load patient view access candidates"
        );
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate patient access",
        )
    })?;

    let mut scope = PatientViewRuleScope::default();
    for row in rows {
        let effect = row.try_get::<String, _>("effect").unwrap_or_default();
        let candidate = PatientRuleCandidate {
            allow: effect == "allow",
            source_priority: row.try_get("source_priority").unwrap_or_default(),
            specificity: row.try_get("specificity").unwrap_or_default(),
        };
        match row.try_get::<String, _>("scope_type").as_deref() {
            Ok("all") => scope.all.push(candidate),
            Ok("record") => {
                if let Ok(patient_id) = row.try_get::<Uuid, _>("resource_id") {
                    scope.records.entry(patient_id).or_default().push(candidate);
                }
            }
            _ => {}
        }
    }

    Ok(scope)
}

pub(super) fn can_read_clinical_record(auth: &AuthUser) -> bool {
    auth.can(Capability::PatientsMedicalView)
        && !matches!(auth.role, Role::Interpreter | Role::TeamleadInterpreter)
}

pub(crate) const CLINICAL_SECTION_READ_ROLES: &[Role] =
    &[Role::Ceo, Role::PatientManager, Role::CeoAssistant];

#[allow(clippy::result_large_err)]
pub(crate) fn require_clinical_record_access(
    auth: &AuthUser,
) -> Result<(), axum::response::Response> {
    if can_read_clinical_record(auth) {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
    }
}

pub(super) async fn ensure_patient_visible(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    let exists =
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM patients WHERE id = $1)")
            .bind(patient_id)
            .fetch_one(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, patient_id = %patient_id, "Failed to validate patient");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate patient",
                )
            })?;

    if !exists {
        return Err(err(StatusCode::NOT_FOUND, "Patient not found"));
    }

    if has_patient_access(state, auth, patient_id).await? {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
    }
}

pub(super) async fn ensure_patient_editable(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    let exists =
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM patients WHERE id = $1)")
            .bind(patient_id)
            .fetch_one(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, patient_id = %patient_id, "Failed to validate patient");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate patient access",
                )
            })?;

    if !exists {
        return Err(err(StatusCode::NOT_FOUND, "Patient not found"));
    }

    if has_patient_edit_access(state, auth, patient_id).await? {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
    }
}

pub(super) fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (status, Json(serde_json::json!({ "error": status.canonical_reason().unwrap_or("error"), "message": message }))).into_response()
}

pub(super) fn can_manage_assignment(role: Role) -> bool {
    if role.has_full_access() {
        return true;
    }

    matches!(role, Role::PatientManager | Role::TeamleadInterpreter)
}

pub(super) fn assignment_allowed(assigner_role: Role, target_role: &str) -> bool {
    if assigner_role.has_full_access() {
        return matches!(
            target_role,
            "patient_manager" | "teamlead_interpreter" | "interpreter" | "concierge"
        );
    }

    match assigner_role {
        Role::PatientManager => {
            matches!(
                target_role,
                "teamlead_interpreter" | "interpreter" | "concierge"
            )
        }
        Role::TeamleadInterpreter => matches!(target_role, "interpreter"),
        _ => false,
    }
}

pub(crate) async fn has_patient_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<bool, axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(true);
    }

    let decision =
        resolve_explicit_patient_access(state, auth, patient_id, AccessCapability::View).await?;
    match decision {
        ResourceAccessDecision::Allow(_) => return Ok(true),
        ResourceAccessDecision::DenySystemBoundary | ResourceAccessDecision::Deny(_) => {
            return Ok(false);
        }
        ResourceAccessDecision::NoExplicitRule => {}
    }

    has_baseline_patient_access(state, auth, patient_id).await
}

pub(crate) async fn has_assigned_patient_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<bool, axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(true);
    }

    match resolve_explicit_patient_access(state, auth, patient_id, AccessCapability::View).await? {
        ResourceAccessDecision::DenySystemBoundary | ResourceAccessDecision::Deny(_) => {
            return Ok(false);
        }
        ResourceAccessDecision::NoExplicitRule if !auth.can(Capability::PatientsView) => {
            return Ok(false);
        }
        ResourceAccessDecision::Allow(_) | ResourceAccessDecision::NoExplicitRule => {}
    }

    access::has_active_patient_assignment(&state.db, patient_id, auth.user_id)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = %patient_id, "Failed to validate patient assignment");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate patient access",
            )
        })
}

pub(crate) async fn ensure_assigned_patient_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    if has_assigned_patient_access(state, auth, patient_id).await? {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
    }
}

pub(crate) async fn has_billing_patient_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<bool, axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(true);
    }
    if matches!(auth.role, Role::CeoAssistant | Role::Billing) {
        return has_patient_access(state, auth, patient_id).await;
    }
    has_assigned_patient_access(state, auth, patient_id).await
}

pub(crate) async fn ensure_billing_patient_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    if has_billing_patient_access(state, auth, patient_id).await? {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
    }
}

pub(crate) async fn ensure_patient_processing_not_restricted(
    state: &AppState,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    let flags = sqlx::query_as::<_, (bool, bool)>(
        r#"SELECT COALESCE((legal_status->>'processing_restricted')::boolean, false),
                  (legal_status->>'anonymized_at') IS NOT NULL
           FROM patients
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "Failed to read processing restriction");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate patient access",
        )
    })?;

    match flags {
        Some((_, true)) => Err(err(StatusCode::LOCKED, "patient record is anonymized")),
        Some((true, false)) => Err(err(StatusCode::LOCKED, "patient processing is restricted")),
        _ => Ok(()),
    }
}

pub(crate) async fn ensure_patient_processing_allows(
    state: &AppState,
    patient_id: Uuid,
    blocked: &str,
) -> Result<(), axum::response::Response> {
    match ensure_patient_processing_not_restricted(state, patient_id).await {
        Err(response) if response.status() == StatusCode::LOCKED => {
            let anonymized = sqlx::query_scalar::<_, bool>(
                "SELECT (legal_status->>'anonymized_at') IS NOT NULL FROM patients WHERE id = $1",
            )
            .bind(patient_id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten()
            .unwrap_or(false);
            Err(err(
                StatusCode::LOCKED,
                &if anonymized {
                    format!(
                        "The patient record is anonymized (Art. 17 DSGVO): {blocked} is not possible"
                    )
                } else {
                    format!(
                        "Processing of this patient's data is restricted (Art. 18 DSGVO): {blocked} is not possible until the restriction is lifted"
                    )
                },
            ))
        }
        other => other,
    }
}

pub(crate) async fn has_patient_edit_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<bool, axum::response::Response> {
    ensure_patient_processing_not_restricted(state, patient_id).await?;
    has_patient_secondary_capability_access(state, auth, patient_id, AccessCapability::Edit).await
}

pub(super) async fn has_patient_use_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<bool, axum::response::Response> {
    has_patient_secondary_capability_access(state, auth, patient_id, AccessCapability::Use).await
}

pub(super) async fn has_patient_secondary_capability_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    capability: AccessCapability,
) -> Result<bool, axum::response::Response> {
    if !has_patient_access(state, auth, patient_id).await? {
        return Ok(false);
    }
    if auth.role == Role::Ceo {
        return Ok(true);
    }

    let decision = resolve_explicit_patient_access(state, auth, patient_id, capability).await?;
    match decision {
        ResourceAccessDecision::Allow(_) => Ok(true),
        ResourceAccessDecision::DenySystemBoundary | ResourceAccessDecision::Deny(_) => Ok(false),
        ResourceAccessDecision::NoExplicitRule => {
            has_baseline_patient_access(state, auth, patient_id).await
        }
    }
}

pub(super) async fn resolve_explicit_patient_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    capability: AccessCapability,
) -> Result<ResourceAccessDecision, axum::response::Response> {
    resolve_explicit_resource_access(
        &state.db,
        auth.user_id,
        auth.role,
        ResourceAccessRequest {
            resource_type: ResourceType::Patient,
            resource_id: patient_id,
            capability,
            is_medical: false,
        },
    )
    .await
    .map_err(|e| {
        tracing::error!(
            error = %e,
            user_id = %auth.user_id,
            patient_id = %patient_id,
            ?capability,
            "Failed to resolve explicit patient access"
        );
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate patient access",
        )
    })
}

pub(super) async fn has_baseline_patient_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<bool, axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(true);
    }

    if !auth.can(Capability::PatientsView) {
        return Ok(false);
    }

    if !access::requires_patient_assignment(auth.role) {
        return Ok(true);
    }

    let has_assignment = access::has_active_patient_assignment(&state.db, patient_id, auth.user_id)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = %patient_id, "Failed to validate patient assignment");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate patient access")
        })?;
    if has_assignment || auth.role != Role::Concierge {
        return Ok(has_assignment);
    }

    access::has_active_concierge_task_patient_access(&state.db, patient_id, auth.user_id)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = %patient_id, "Failed to validate Concierge task patient access");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate patient access")
        })
}

pub(super) async fn load_patient_field_policies(
    state: &AppState,
    auth: &AuthUser,
) -> Result<HashMap<String, FieldPolicy>, axum::response::Response> {
    if auth.role.has_full_access() {
        return Ok(HashMap::new());
    }

    let Some(role_name) = access::role_db_name(auth.role) else {
        return Ok(HashMap::new());
    };

    let rows = sqlx::query(
        r#"SELECT field_name, access_level, condition_type
           FROM field_access_policies
           WHERE role = $1
             AND entity_type = 'patient'"#,
    )
    .bind(role_name)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, role = role_name, "Failed to load patient field policies");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load access policies",
        )
    })?;

    let mut policies = HashMap::with_capacity(rows.len());
    for row in rows {
        let field_name: String = row.try_get("field_name").map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode access policy",
            )
        })?;
        let access_level: String = row.try_get("access_level").map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode access policy",
            )
        })?;
        let condition_type = row.try_get("condition_type").map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode access policy",
            )
        })?;

        policies.insert(
            field_name,
            FieldPolicy {
                access_level,
                condition_type,
            },
        );
    }

    Ok(policies)
}

#[derive(Debug)]
pub(super) struct PatientSummaryInput {
    pub(super) id: Uuid,
    pub(super) patient_id: String,
    pub(super) title: Option<String>,
    pub(super) first_name: String,
    pub(super) last_name: String,
    pub(super) birth_date: chrono::NaiveDate,
    pub(super) gender: String,
    pub(super) nationality: Option<String>,
    pub(super) residence_country: Option<String>,
    pub(super) languages: Vec<String>,
    pub(super) functional_labels: Vec<String>,
    pub(super) phone_primary: Option<String>,
    pub(super) email: Option<String>,
    pub(super) insurance_provider: Option<String>,
    pub(super) insurance_type: Option<String>,
    pub(super) is_active: bool,
    pub(super) lifecycle_status: String,
    pub(super) account_balance: Option<String>,
    pub(super) account_balance_currency: Option<String>,
    pub(super) account_balance_side: Option<String>,
    pub(super) created_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug)]
pub(super) struct PatientDetailInput {
    pub(super) id: Uuid,
    pub(super) patient_id: String,
    pub(super) title: Option<String>,
    pub(super) first_name: String,
    pub(super) last_name: String,
    pub(super) birth_date: chrono::NaiveDate,
    pub(super) gender: String,
    pub(super) nationality: Option<String>,
    pub(super) residence_country: Option<String>,
    pub(super) languages: Vec<String>,
    pub(super) functional_labels: Vec<String>,
    pub(super) phone_primary: Option<String>,
    pub(super) phone_secondary: Option<String>,
    pub(super) email: Option<String>,
    pub(super) contacts: Vec<PatientContactInput>,
    pub(super) address_supplement: Option<String>,
    pub(super) address_street: Option<String>,
    pub(super) address_city: Option<String>,
    pub(super) address_zip: Option<String>,
    pub(super) address_country: Option<String>,
    pub(super) insurance_provider: Option<String>,
    pub(super) insurance_number: Option<String>,
    pub(super) insurance_type: Option<String>,
    pub(super) emergency_contact_name: Option<String>,
    pub(super) emergency_contact_phone: Option<String>,
    pub(super) emergency_contact_relation: Option<String>,
    pub(super) passport_number: Option<String>,
    pub(super) passport_expiry: Option<chrono::NaiveDate>,
    pub(super) id_document_type: Option<String>,
    pub(super) id_issuing_authority: Option<String>,
    pub(super) id_issuing_country: Option<String>,
    pub(super) id_issued_on: Option<chrono::NaiveDate>,
    pub(super) intake_profile: serde_json::Value,
    pub(super) source_lead_id: Option<Uuid>,
    pub(super) lead_snapshot: serde_json::Value,
    pub(super) legal_status: serde_json::Value,
    pub(super) clinical_warnings: Option<String>,
    pub(super) notes: Option<String>,
    pub(super) is_active: bool,
    pub(super) lifecycle_status: String,
    pub(super) created_at: chrono::DateTime<chrono::Utc>,
    pub(super) updated_at: chrono::DateTime<chrono::Utc>,
}

pub(super) fn patient_portal_account_summary(row: &PgRow) -> Value {
    match row
        .try_get::<Option<Uuid>, _>("portal_user_id")
        .ok()
        .flatten()
    {
        Some(user_id) => json!({
            "user_id": user_id,
            "email": row.try_get::<Option<String>, _>("portal_email").ok().flatten(),
            "is_active": row
                .try_get::<Option<bool>, _>("portal_active")
                .ok()
                .flatten()
                .unwrap_or(false),
            "password_change_pending": row
                .try_get::<Option<bool>, _>("portal_password_change_pending")
                .ok()
                .flatten()
                .unwrap_or(false),
            "last_login_at": row
                .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("portal_last_login_at")
                .ok()
                .flatten(),
            "login_emailed_at": row
                .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("portal_login_emailed_at")
                .ok()
                .flatten(),
            "access_requested_at": row
                .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("portal_access_requested_at")
                .ok()
                .flatten(),
            "login_email_delivery": row
                .try_get::<Option<String>, _>("portal_login_email_delivery")
                .ok()
                .flatten(),
        }),
        None => Value::Null,
    }
}

pub(super) fn patient_subscription_summary(row: &PgRow) -> Value {
    match row
        .try_get::<Option<String>, _>("subscription_package_key")
        .ok()
        .flatten()
    {
        Some(package_key) => json!({
            "kind": crate::routes::service_packages::subscription_kind(&package_key),
            "package_key": package_key,
            "name": row.try_get::<Option<String>, _>("subscription_name").ok().flatten(),
            "status": row.try_get::<Option<String>, _>("subscription_status").ok().flatten(),
            "starts_on": row
                .try_get::<Option<chrono::NaiveDate>, _>("subscription_starts_on")
                .ok()
                .flatten(),
            "ends_on": row
                .try_get::<Option<chrono::NaiveDate>, _>("subscription_ends_on")
                .ok()
                .flatten(),
        }),
        None => Value::Null,
    }
}

pub(super) fn build_patient_summary_json(
    auth: &AuthUser,
    policies: &HashMap<String, FieldPolicy>,
    patient: PatientSummaryInput,
) -> Value {
    let mut data = Map::new();
    data.insert("id".to_string(), Value::String(patient.id.to_string()));
    data.insert("patient_id".to_string(), Value::String(patient.patient_id));
    data.insert("gender".to_string(), Value::String(patient.gender));
    data.insert("is_active".to_string(), Value::Bool(patient.is_active));
    data.insert(
        "lifecycle_status".to_string(),
        Value::String(patient.lifecycle_status),
    );
    data.insert(
        "created_at".to_string(),
        Value::String(patient.created_at.to_rfc3339()),
    );
    if let Some(account_balance) = patient.account_balance {
        data.insert(
            "account_balance".to_string(),
            Value::String(account_balance),
        );
    }
    if let Some(account_balance_currency) = patient.account_balance_currency {
        data.insert(
            "account_balance_currency".to_string(),
            Value::String(account_balance_currency),
        );
    }
    if let Some(account_balance_side) = patient.account_balance_side {
        data.insert(
            "account_balance_side".to_string(),
            Value::String(account_balance_side),
        );
    }

    insert_name_fields(
        &mut data,
        auth,
        policies,
        patient.title,
        patient.first_name,
        patient.last_name,
    );
    insert_birth_date(&mut data, auth, policies, patient.birth_date);
    insert_phone_fields(&mut data, auth, policies, patient.phone_primary, None);
    insert_email_field(&mut data, auth, policies, patient.email);
    insert_nationality_fields(
        &mut data,
        auth,
        policies,
        patient.nationality,
        patient.residence_country,
    );
    insert_languages_field(&mut data, auth, policies, patient.languages);
    insert_functional_labels_field(&mut data, auth, policies, patient.functional_labels);
    insert_insurance_fields(
        &mut data,
        auth,
        policies,
        patient.insurance_provider,
        None,
        patient.insurance_type,
    );

    Value::Object(data)
}

pub(super) fn build_patient_detail_json(
    auth: &AuthUser,
    policies: &HashMap<String, FieldPolicy>,
    patient: PatientDetailInput,
) -> Value {
    let mut data = build_patient_summary_json(
        auth,
        policies,
        PatientSummaryInput {
            id: patient.id,
            patient_id: patient.patient_id,
            title: patient.title.clone(),
            first_name: patient.first_name.clone(),
            last_name: patient.last_name.clone(),
            birth_date: patient.birth_date,
            gender: patient.gender.clone(),
            nationality: patient.nationality.clone(),
            residence_country: patient.residence_country.clone(),
            languages: patient.languages.clone(),
            functional_labels: patient.functional_labels.clone(),
            phone_primary: patient.phone_primary.clone(),
            email: patient.email.clone(),
            insurance_provider: patient.insurance_provider.clone(),
            insurance_type: patient.insurance_type.clone(),
            is_active: patient.is_active,
            lifecycle_status: patient.lifecycle_status.clone(),
            account_balance: None,
            account_balance_currency: None,
            account_balance_side: None,
            created_at: patient.created_at,
        },
    );

    if let Value::Object(ref mut map) = data {
        map.insert(
            "updated_at".to_string(),
            Value::String(patient.updated_at.to_rfc3339()),
        );

        if auth.role.has_full_access()
            || matches!(
                auth.role,
                Role::PatientManager | Role::Concierge | Role::CeoAssistant
            )
        {
            insert_optional_string(map, "address_supplement", patient.address_supplement);
            insert_optional_string(map, "address_street", patient.address_street);
            insert_optional_string(map, "address_city", patient.address_city);
            insert_optional_string(map, "address_zip", patient.address_zip);
            insert_optional_string(map, "address_country", patient.address_country);
            insert_optional_string(map, "passport_number", patient.passport_number);
            insert_optional_string(map, "id_document_type", patient.id_document_type);
            insert_optional_string(map, "id_issuing_authority", patient.id_issuing_authority);
            insert_optional_string(map, "id_issuing_country", patient.id_issuing_country);
            map.insert(
                "id_issued_on".to_string(),
                patient
                    .id_issued_on
                    .map(|date| Value::String(date.to_string()))
                    .unwrap_or(Value::Null),
            );
            {
                let (status, days) =
                    passport_compliance_status(patient.passport_expiry, crate::app_time::today());
                map.insert(
                    "passport_expiry".to_string(),
                    patient
                        .passport_expiry
                        .map(|expiry| Value::String(expiry.to_string()))
                        .unwrap_or(Value::Null),
                );
                map.insert(
                    "passport_status".to_string(),
                    Value::String(status.to_string()),
                );
                map.insert(
                    "passport_expired".to_string(),
                    Value::Bool(status == "expired"),
                );
                map.insert(
                    "passport_expiring".to_string(),
                    Value::Bool(status == "expiring"),
                );
                map.insert(
                    "passport_days_until_expiry".to_string(),
                    days.map(Value::from).unwrap_or(Value::Null),
                );
            }
            insert_optional_string(
                map,
                "emergency_contact_name",
                patient.emergency_contact_name,
            );
            insert_optional_string(
                map,
                "emergency_contact_phone",
                patient.emergency_contact_phone,
            );
            insert_optional_string(
                map,
                "emergency_contact_relation",
                patient.emergency_contact_relation,
            );
            let mut legal_status = patient.legal_status;
            if auth.role == Role::Concierge
                && let Value::Object(fields) = &mut legal_status
            {
                fields.retain(|key, _| {
                    !["aml", "pep", "payer", "sanction", "notes"]
                        .iter()
                        .any(|closed| key.contains(closed))
                });
            }
            map.insert("legal_status".to_string(), legal_status);
            if auth.role != Role::Concierge {
                map.insert("intake_profile".to_string(), patient.intake_profile);
                map.insert(
                    "source_lead_id".to_string(),
                    patient
                        .source_lead_id
                        .map(|value| Value::String(value.to_string()))
                        .unwrap_or(Value::Null),
                );
                map.insert("lead_snapshot".to_string(), patient.lead_snapshot);
                insert_internal_notes_field(map, auth, policies, patient.notes);
            }
            insert_insurance_fields(
                map,
                auth,
                policies,
                patient.insurance_provider,
                patient.insurance_number,
                patient.insurance_type,
            );
            insert_phone_fields(
                map,
                auth,
                policies,
                patient.phone_primary,
                patient.phone_secondary,
            );
            insert_patient_contacts_field(map, auth, policies, patient.contacts);
        }

        insert_clinical_warnings_field(map, auth, policies, patient.clinical_warnings);
        map.insert(
            "hidden_fields".to_string(),
            json!(patient_detail_hidden_fields(auth, policies)),
        );
    }

    data
}

pub(super) fn patient_detail_hidden_fields(
    auth: &AuthUser,
    policies: &HashMap<String, FieldPolicy>,
) -> Vec<&'static str> {
    let full_access = auth.role.has_full_access();
    let mut hidden = Vec::new();
    for (policy, group) in [
        ("name", "name"),
        ("birth_date", "birth_date"),
        ("phone", "phone"),
        ("email", "email"),
        ("nationality", "nationality"),
        ("languages", "languages"),
        ("functional_labels", "functional_labels"),
        ("insurance", "insurance"),
    ] {
        if matches!(
            field_access(policies, policy, full_access),
            Some(FieldAccess::Hidden) | None
        ) {
            hidden.push(group);
        }
    }
    if !(full_access
        || matches!(
            auth.role,
            Role::PatientManager | Role::Concierge | Role::CeoAssistant
        ))
    {
        hidden.extend([
            "address",
            "passport",
            "emergency_contact",
            "legal_status",
            "contacts",
            "insurance_number",
            "notes",
        ]);
    } else if auth.role == Role::Concierge {
        hidden.extend(["intake_profile", "notes"]);
    } else if matches!(
        field_access(policies, "internal_notes", full_access),
        Some(FieldAccess::Hidden) | None
    ) {
        hidden.push("notes");
    }
    hidden
}

pub(super) fn collect_visible_fields(value: &Value) -> Vec<String> {
    let Value::Object(map) = value else {
        return Vec::new();
    };

    let mut fields = map
        .keys()
        .filter(|key| key.as_str() != "hidden_fields")
        .cloned()
        .collect::<Vec<_>>();
    fields.sort();
    fields
}

pub(super) fn insert_name_fields(
    data: &mut Map<String, Value>,
    auth: &AuthUser,
    policies: &HashMap<String, FieldPolicy>,
    title: Option<String>,
    first_name: String,
    last_name: String,
) {
    match field_access(policies, "name", auth.role.has_full_access()) {
        Some(FieldAccess::Visible) => {
            insert_optional_string(data, "title", title);
            data.insert("first_name".to_string(), Value::String(first_name));
            data.insert("last_name".to_string(), Value::String(last_name));
        }
        Some(FieldAccess::Masked) => {
            insert_optional_string(data, "title", title);
            data.insert(
                "first_name".to_string(),
                Value::String(mask_text(&first_name)),
            );
            data.insert(
                "last_name".to_string(),
                Value::String(mask_text(&last_name)),
            );
        }
        Some(FieldAccess::Hidden) | None => {}
    }
}

pub(super) fn insert_birth_date(
    data: &mut Map<String, Value>,
    auth: &AuthUser,
    policies: &HashMap<String, FieldPolicy>,
    birth_date: chrono::NaiveDate,
) {
    match field_access(policies, "birth_date", auth.role.has_full_access()) {
        Some(FieldAccess::Visible) => {
            data.insert(
                "birth_date".to_string(),
                Value::String(birth_date.to_string()),
            );
        }
        Some(FieldAccess::Masked) => {
            let masked = format!("{}-**-**", birth_date.format("%Y"));
            data.insert("birth_date".to_string(), Value::String(masked));
        }
        Some(FieldAccess::Hidden) | None => {}
    }
}

pub(super) fn insert_phone_fields(
    data: &mut Map<String, Value>,
    auth: &AuthUser,
    policies: &HashMap<String, FieldPolicy>,
    phone_primary: Option<String>,
    phone_secondary: Option<String>,
) {
    match field_access(policies, "phone", auth.role.has_full_access()) {
        Some(FieldAccess::Visible) => {
            insert_optional_string(data, "phone_primary", phone_primary);
            insert_optional_string(data, "phone_secondary", phone_secondary);
        }
        Some(FieldAccess::Masked) => {
            if let Some(phone) = phone_primary {
                data.insert(
                    "phone_primary".to_string(),
                    Value::String(access::mask_phone(&phone)),
                );
            }
            if let Some(phone) = phone_secondary {
                data.insert(
                    "phone_secondary".to_string(),
                    Value::String(access::mask_phone(&phone)),
                );
            }
        }
        Some(FieldAccess::Hidden) | None => {}
    }
}

pub(super) fn insert_email_field(
    data: &mut Map<String, Value>,
    auth: &AuthUser,
    policies: &HashMap<String, FieldPolicy>,
    email: Option<String>,
) {
    match field_access(policies, "email", auth.role.has_full_access()) {
        Some(FieldAccess::Visible) => insert_optional_string(data, "email", email),
        Some(FieldAccess::Masked) => {
            if let Some(value) = email {
                data.insert(
                    "email".to_string(),
                    Value::String(access::mask_email(&value)),
                );
            }
        }
        Some(FieldAccess::Hidden) | None => {}
    }
}

pub(super) fn insert_patient_contacts_field(
    data: &mut Map<String, Value>,
    auth: &AuthUser,
    policies: &HashMap<String, FieldPolicy>,
    contacts: Vec<PatientContactInput>,
) {
    let mut values = Vec::new();
    for contact in contacts {
        let field_name = if contact.contact_kind == "email" {
            "email"
        } else {
            "phone"
        };
        let Some(access) = field_access(policies, field_name, auth.role.has_full_access()) else {
            continue;
        };
        let value = match access {
            FieldAccess::Visible => contact.value,
            FieldAccess::Masked => {
                if contact.contact_kind == "email" {
                    access::mask_email(&contact.value)
                } else {
                    access::mask_phone(&contact.value)
                }
            }
            FieldAccess::Hidden => continue,
        };
        values.push(json!({
            "id": contact.id,
            "contact_kind": contact.contact_kind,
            "contact_type": contact.contact_type,
            "value": value,
            "is_primary": contact.is_primary,
            "notes": contact.notes,
        }));
    }
    data.insert("contacts".to_string(), Value::Array(values));
}

pub(super) fn insert_nationality_fields(
    data: &mut Map<String, Value>,
    auth: &AuthUser,
    policies: &HashMap<String, FieldPolicy>,
    nationality: Option<String>,
    residence_country: Option<String>,
) {
    match field_access(policies, "nationality", auth.role.has_full_access()) {
        Some(FieldAccess::Visible) | Some(FieldAccess::Masked) => {
            insert_optional_string(data, "nationality", nationality);
            insert_optional_string(data, "residence_country", residence_country);
        }
        Some(FieldAccess::Hidden) | None => {}
    }
}

pub(super) fn insert_languages_field(
    data: &mut Map<String, Value>,
    auth: &AuthUser,
    policies: &HashMap<String, FieldPolicy>,
    languages: Vec<String>,
) {
    match field_access(policies, "languages", auth.role.has_full_access()) {
        Some(FieldAccess::Visible) | Some(FieldAccess::Masked) => {
            data.insert(
                "languages".to_string(),
                Value::Array(languages.into_iter().map(Value::String).collect()),
            );
        }
        Some(FieldAccess::Hidden) | None => {}
    }
}

pub(super) fn insert_functional_labels_field(
    data: &mut Map<String, Value>,
    auth: &AuthUser,
    policies: &HashMap<String, FieldPolicy>,
    functional_labels: Vec<String>,
) {
    match field_access(policies, "functional_labels", auth.role.has_full_access()) {
        Some(FieldAccess::Visible) | Some(FieldAccess::Masked) => {
            data.insert(
                "functional_labels".to_string(),
                Value::Array(functional_labels.into_iter().map(Value::String).collect()),
            );
        }
        Some(FieldAccess::Hidden) | None => {}
    }
}

pub(super) fn insert_insurance_fields(
    data: &mut Map<String, Value>,
    auth: &AuthUser,
    policies: &HashMap<String, FieldPolicy>,
    insurance_provider: Option<String>,
    insurance_number: Option<String>,
    insurance_type: Option<String>,
) {
    match field_access(policies, "insurance", auth.role.has_full_access()) {
        Some(FieldAccess::Visible) => {
            insert_optional_string(data, "insurance_provider", insurance_provider);
            insert_optional_string(data, "insurance_number", insurance_number);
            insert_optional_string(data, "insurance_type", insurance_type);
        }
        Some(FieldAccess::Masked) => {
            if let Some(provider) = insurance_provider {
                data.insert(
                    "insurance_provider".to_string(),
                    Value::String(mask_text(&provider)),
                );
            }
            if let Some(number) = insurance_number {
                data.insert(
                    "insurance_number".to_string(),
                    Value::String(mask_text(&number)),
                );
            }
            insert_optional_string(data, "insurance_type", insurance_type);
        }
        Some(FieldAccess::Hidden) | None => {}
    }
}

pub(super) fn insert_optional_string(
    data: &mut Map<String, Value>,
    key: &str,
    value: Option<String>,
) {
    if let Some(value) = value {
        data.insert(key.to_string(), Value::String(value));
    }
}

pub(super) fn insert_internal_notes_field(
    data: &mut Map<String, Value>,
    auth: &AuthUser,
    policies: &HashMap<String, FieldPolicy>,
    notes: Option<String>,
) {
    match field_access(policies, "internal_notes", auth.role.has_full_access()) {
        Some(FieldAccess::Visible) => insert_optional_string(data, "notes", notes),
        Some(FieldAccess::Masked) => {
            if let Some(value) = notes {
                data.insert("notes".to_string(), Value::String(mask_text(&value)));
            }
        }
        Some(FieldAccess::Hidden) | None => {}
    }
}

pub(super) fn patient_list_search_fields_sql(
    policies: &HashMap<String, FieldPolicy>,
    is_full_access: bool,
) -> (String, bool) {
    let is_visible = |field: &str| {
        matches!(
            field_access(policies, field, is_full_access),
            Some(FieldAccess::Visible)
        )
    };
    let mut columns: Vec<&'static str> = vec!["p.patient_id"];
    if is_visible("name") {
        columns.push("p.first_name");
        columns.push("p.last_name");
    }
    if is_visible("email") {
        columns.push("p.email");
    }
    let phone_visible = is_visible("phone");
    if phone_visible {
        columns.push("p.phone_primary");
        columns.push("p.phone_secondary");
    }
    if is_visible("insurance") {
        columns.push("p.insurance_provider");
        columns.push("p.insurance_number");
    }
    if is_visible("nationality") {
        columns.push("p.nationality");
        columns.push("p.residence_country");
    }
    if is_visible("languages") {
        columns.push("array_to_string(p.languages, ' ')");
    }
    (columns.join(", "), phone_visible)
}

pub(super) fn insert_clinical_warnings_field(
    data: &mut Map<String, Value>,
    auth: &AuthUser,
    policies: &HashMap<String, FieldPolicy>,
    clinical_warnings: Option<String>,
) {
    if !matches!(
        auth.role,
        Role::Ceo | Role::PatientManager | Role::CeoAssistant
    ) {
        return;
    }

    match field_access(policies, "vitals", auth.role.has_full_access()) {
        Some(FieldAccess::Visible) => {
            insert_optional_string(data, "clinical_warnings", clinical_warnings)
        }
        Some(FieldAccess::Masked) => {
            if let Some(value) = clinical_warnings {
                data.insert(
                    "clinical_warnings".to_string(),
                    Value::String(mask_text(&value)),
                );
            }
        }
        Some(FieldAccess::Hidden) | None => {}
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) enum FieldAccess {
    Visible,
    Masked,
    Hidden,
}

pub(super) fn field_access(
    policies: &HashMap<String, FieldPolicy>,
    field_name: &str,
    is_full_access: bool,
) -> Option<FieldAccess> {
    if is_full_access {
        return Some(FieldAccess::Visible);
    }
    if policies.is_empty() {
        return Some(FieldAccess::Hidden);
    }

    let policy = policies.get(field_name)?;

    match policy.access_level.as_str() {
        "full" => Some(FieldAccess::Visible),
        "masked" => Some(FieldAccess::Masked),
        "hidden" => Some(FieldAccess::Hidden),
        "conditional" => match policy.condition_type.as_deref() {
            Some("assigned_appointment") => Some(FieldAccess::Hidden),
            Some("freigegeben") => Some(FieldAccess::Hidden),
            Some("own_data") => Some(FieldAccess::Hidden),
            _ => Some(FieldAccess::Hidden),
        },
        _ => None,
    }
}

pub(super) fn mask_text(value: &str) -> String {
    match value.chars().next() {
        Some(first) => format!("{first}***"),
        None => String::new(),
    }
}
