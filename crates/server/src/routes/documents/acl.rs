use super::*;

pub(crate) async fn caller_can_view_document(
    state: &AppState,
    auth: &AuthUser,
    document_id: Uuid,
    assignments: &DocumentPatientScope,
) -> Result<bool, axum::response::Response> {
    let Some(row) = fetch_document_row(state, document_id, auth.user_id).await? else {
        return Ok(false);
    };
    let baseline = can_view_document_row(auth, &row, assignments);
    document_row_capability_allowed(state, auth, &row, AccessCapability::View, baseline).await
}

pub(crate) async fn signature_document_access(
    state: &AppState,
    auth: &AuthUser,
    id: Uuid,
    write: bool,
) -> Result<sqlx::postgres::PgRow, axum::response::Response> {
    auth.require_capability(Capability::DocumentsManage)?;
    let (assignments, row) = tokio::try_join!(
        load_assignment_set(state, auth),
        fetch_document_row(state, id, auth.user_id),
    )?;
    let row = row.ok_or_else(|| err(StatusCode::NOT_FOUND, "Document not found"))?;
    let baseline = can_view_document_row(auth, &row, &assignments);
    let (can_view, can_download, can_edit) = tokio::try_join!(
        document_row_capability_allowed(state, auth, &row, AccessCapability::View, baseline),
        document_row_capability_allowed(state, auth, &row, AccessCapability::Download, baseline),
        async {
            if write {
                document_row_capability_allowed(state, auth, &row, AccessCapability::Edit, baseline)
                    .await
            } else {
                Ok(true)
            }
        },
    )?;
    if !can_view || !can_download || !can_edit {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }
    if write
        && let Some(patient_id) = row
            .try_get::<Option<Uuid>, _>("patient_id")
            .unwrap_or_default()
    {
        crate::routes::patients::ensure_patient_processing_allows(
            state,
            patient_id,
            "signing or updating signature status of a document",
        )
        .await?;
    }
    Ok(row)
}

#[derive(Default)]
pub(crate) struct DocumentPatientScope {
    pub(super) assigned: HashSet<Uuid>,
    pub(super) view_rules: crate::routes::patients::PatientViewRuleScope,
}

impl std::ops::Deref for DocumentPatientScope {
    type Target = HashSet<Uuid>;

    fn deref(&self) -> &HashSet<Uuid> {
        &self.assigned
    }
}

impl From<HashSet<Uuid>> for DocumentPatientScope {
    fn from(assigned: HashSet<Uuid>) -> Self {
        Self {
            assigned,
            view_rules: Default::default(),
        }
    }
}

impl DocumentPatientScope {
    pub(crate) fn patient_denied(&self, patient_id: Uuid) -> bool {
        self.view_rules.decision(patient_id) == Some(false)
    }
}

pub(crate) async fn load_assignment_set(
    state: &AppState,
    auth: &AuthUser,
) -> Result<DocumentPatientScope, axum::response::Response> {
    if !access::requires_patient_assignment(auth.role) {
        let view_rules = crate::routes::patients::load_patient_view_rule_scope(state, auth).await?;
        return Ok(DocumentPatientScope {
            assigned: HashSet::new(),
            view_rules,
        });
    }

    let assignments_fut = async {
        sqlx::query(
            r#"SELECT patient_id
               FROM patient_assignments
               WHERE user_id = $1
                 AND revoked_at IS NULL"#,
        )
        .bind(auth.user_id)
        .fetch_all(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, user_id = %auth.user_id, "load patient assignments for documents");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate document access",
            )
        })
    };
    let concierge_fut = async {
        if auth.role == Role::Concierge {
            access::load_active_concierge_task_patient_access_set(&state.db, auth.user_id)
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, user_id = %auth.user_id, "load Concierge task patient scope for documents");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to validate document access",
                    )
                })
        } else {
            Ok(HashSet::new())
        }
    };

    let (view_rules, rows, concierge_ids) = tokio::try_join!(
        crate::routes::patients::load_patient_view_rule_scope(state, auth),
        assignments_fut,
        concierge_fut,
    )?;

    let mut patient_ids = rows
        .into_iter()
        .filter_map(|row| row.try_get::<Uuid, _>("patient_id").ok())
        .collect::<HashSet<_>>();
    patient_ids.extend(concierge_ids);

    Ok(DocumentPatientScope {
        assigned: patient_ids,
        view_rules,
    })
}

pub(super) async fn require_generated_document_patient_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    if crate::routes::patients::has_patient_edit_access(state, auth, patient_id).await? {
        Ok(())
    } else {
        Err(err(
            StatusCode::FORBIDDEN,
            "You are not assigned to this patient",
        ))
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct DocumentAclCandidate {
    pub(super) resource_id: Option<Uuid>,
    pub(super) source: AccessRuleSource,
    pub(super) source_priority: i32,
    pub(super) specificity: i32,
    pub(super) deny: bool,
}

#[derive(Debug, Default)]
pub(crate) struct DocumentAclCandidates {
    pub(super) candidates: Vec<DocumentAclCandidate>,
}

impl DocumentAclCandidates {
    pub(crate) fn decision(
        &self,
        role: Role,
        document_id: Uuid,
        capability: AccessCapability,
        is_medical: bool,
    ) -> ResourceAccessDecision {
        if role == Role::Ceo {
            return ResourceAccessDecision::Allow(AccessRuleSource::Ceo);
        }

        let request = ResourceAccessRequest {
            resource_type: ResourceType::Document,
            resource_id: document_id,
            capability,
            is_medical,
        };
        if !passes_absolute_resource_boundary(role, &request) {
            return ResourceAccessDecision::DenySystemBoundary;
        }

        let candidate = self
            .candidates
            .iter()
            .filter(|candidate| {
                candidate.resource_id.is_none() || candidate.resource_id == Some(document_id)
            })
            .max_by_key(|candidate| {
                (
                    candidate.source_priority,
                    candidate.specificity,
                    i32::from(candidate.deny),
                )
            });

        match candidate {
            Some(candidate) if candidate.deny => ResourceAccessDecision::Deny(candidate.source),
            Some(candidate) => ResourceAccessDecision::Allow(candidate.source),
            None => ResourceAccessDecision::NoExplicitRule,
        }
    }
}

pub(crate) async fn load_document_acl_candidates(
    state: &AppState,
    auth: &AuthUser,
    capability: AccessCapability,
) -> Result<DocumentAclCandidates, axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(DocumentAclCandidates::default());
    }
    let Some(role_name) = access::role_db_name(auth.role) else {
        return Ok(DocumentAclCandidates::default());
    };

    let rows = sqlx::query(
        r#"SELECT direct.resource_id,
                  direct.effect,
                  'user'::text AS source,
                  2::int AS source_priority,
                  CASE direct.scope_type WHEN 'record' THEN 2 ELSE 1 END AS specificity
           FROM staff_user_access_rules direct
           WHERE direct.user_id = $1
             AND direct.granted_for_role = $2
             AND direct.resource_type = 'document'
             AND direct.capability = $3
             AND direct.revoked_at IS NULL
             AND direct.valid_from <= now()
             AND (direct.valid_until IS NULL OR direct.valid_until > now())

           UNION ALL

           SELECT rule.resource_id,
                  rule.effect,
                  'profile'::text AS source,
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
             AND rule.resource_type = 'document'
             AND rule.capability = $3"#,
    )
    .bind(auth.user_id)
    .bind(role_name)
    .bind(capability.as_str())
    .fetch_all(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, user_id = %auth.user_id, "load document ACL candidates");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate document access",
        )
    })?;

    let candidates = rows
        .into_iter()
        .filter_map(|row| {
            let source = match row.try_get::<String, _>("source").ok()?.as_str() {
                "user" => AccessRuleSource::UserRule,
                "profile" => AccessRuleSource::ProfileRule,
                _ => return None,
            };
            Some(DocumentAclCandidate {
                resource_id: row.try_get::<Option<Uuid>, _>("resource_id").ok()?,
                source,
                source_priority: row.try_get::<i32, _>("source_priority").ok()?,
                specificity: row.try_get::<i32, _>("specificity").ok()?,
                deny: row.try_get::<String, _>("effect").ok()?.as_str() == "deny",
            })
        })
        .collect();

    Ok(DocumentAclCandidates { candidates })
}

pub(super) async fn resolve_document_explicit_access(
    state: &AppState,
    auth: &AuthUser,
    document_id: Uuid,
    capability: AccessCapability,
    is_medical: bool,
) -> Result<ResourceAccessDecision, axum::response::Response> {
    access::resolve_explicit_resource_access(
        &state.db,
        auth.user_id,
        auth.role,
        ResourceAccessRequest {
            resource_type: ResourceType::Document,
            resource_id: document_id,
            capability,
            is_medical,
        },
    )
    .await
    .map_err(|error| {
        tracing::error!(error = %error, user_id = %auth.user_id, document_id = %document_id, "resolve explicit document access");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate document access",
        )
    })
}

pub(super) async fn has_explicit_all_document_upload_allow(
    state: &AppState,
    auth: &AuthUser,
) -> Result<bool, axum::response::Response> {
    let Some(role_name) = access::role_db_name(auth.role) else {
        return Ok(false);
    };
    let effect = sqlx::query_scalar::<_, String>(
        r#"WITH candidates AS (
               SELECT direct.effect,
                      2::int AS source_priority
               FROM staff_user_access_rules direct
               WHERE direct.user_id = $1
                 AND direct.granted_for_role = $2
                 AND direct.resource_type = 'document'
                 AND direct.scope_type = 'all'
                 AND direct.capability = 'upload'
                 AND direct.revoked_at IS NULL
                 AND direct.valid_from <= now()
                 AND (direct.valid_until IS NULL OR direct.valid_until > now())

               UNION ALL

               SELECT rule.effect,
                      1::int AS source_priority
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
                 AND rule.resource_type = 'document'
                 AND rule.scope_type = 'all'
                 AND rule.capability = 'upload'
           )
           SELECT effect
           FROM candidates
           ORDER BY source_priority DESC,
                    CASE effect WHEN 'deny' THEN 1 ELSE 0 END DESC
           LIMIT 1"#,
    )
    .bind(auth.user_id)
    .bind(role_name)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, user_id = %auth.user_id, "resolve all-document upload access");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate document upload access",
        )
    })?;

    Ok(effect.as_deref() == Some("allow"))
}

pub(super) async fn require_existing_document_upload_access(
    state: &AppState,
    auth: &AuthUser,
    document_id: Uuid,
) -> Result<(), axum::response::Response> {
    let row = fetch_document_row(state, document_id, auth.user_id)
        .await?
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "Replacement document not found"))?;
    let assignment_set = load_assignment_set(state, auth).await?;
    let baseline_view = can_view_document_row(auth, &row, &assignment_set);

    for capability in [AccessCapability::View, AccessCapability::Upload] {
        if !document_row_capability_allowed(state, auth, &row, capability, baseline_view).await? {
            return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
        }
    }

    Ok(())
}

pub(super) fn is_concierge_expense_receipt_row(row: &sqlx::postgres::PgRow) -> bool {
    row.try_get::<Option<String>, _>("ursprung")
        .unwrap_or_default()
        .as_deref()
        == Some("concierge_expense_receipt")
}

pub(super) fn explicit_document_policy_boundary_allows(
    auth: &AuthUser,
    row: &sqlx::postgres::PgRow,
) -> bool {
    let visibility = row
        .try_get::<String, _>("visibility")
        .unwrap_or_else(|_| "internal".to_string());
    let Some(share_status) = parse_share_status(&visibility) else {
        return false;
    };
    let sensitivity = infer_document_sensitivity(
        row.try_get::<bool, _>("is_medical").unwrap_or(false),
        row.try_get::<Option<String>, _>("art").unwrap_or_default(),
        row.try_get::<Option<String>, _>("category")
            .unwrap_or_default(),
        row.try_get::<Option<String>, _>("access_category")
            .ok()
            .flatten()
            .as_deref(),
        share_status,
    );

    if auth.role == Role::Concierge && sensitivity == DataSensitivity::Internal {
        return true;
    }

    policy::check_access(&AccessContext {
        role: auth.role,
        user_id: auth.user_id,
        is_assigned: true,
        data_sensitivity: sensitivity,
        share_status: Some(share_status),
    })
    .allowed
}

pub(super) const CONSENT_DOCUMENT_CODES: &[&str] = &[
    "confidentiality_release",
    "privacy_consents",
    "privacy_information",
    "consent_data_release",
    "consent_data_release_child",
    "consent_data_release_single",
    "consent",
    "consent_form",
    "gdpr_consent",
    "einverstaendniserklaerung",
];

pub(crate) fn is_consent_document_row(row: &sqlx::postgres::PgRow) -> bool {
    let code = |column: &str| {
        row.try_get::<Option<String>, _>(column)
            .unwrap_or_default()
            .map(|value| value.trim().to_lowercase())
            .unwrap_or_default()
    };
    let category = code("category");
    let art = code("art");
    let template = code("generated_template_id");
    let compliance_kind = code("compliance_kind");
    category == "consent"
        || CONSENT_DOCUMENT_CODES.contains(&art.as_str())
        || CONSENT_DOCUMENT_CODES.contains(&template.as_str())
        || matches!(
            compliance_kind.as_str(),
            "dsgvo" | "confidentiality_release"
        )
        || row
            .try_get::<bool, _>("bundles_consent_document")
            .unwrap_or(false)
        || row
            .try_get::<bool, _>("translates_consent_document")
            .unwrap_or(false)
}

pub(super) fn is_gwg_statement_row(row: &sqlx::postgres::PgRow) -> bool {
    const GWG_STATEMENTS: [&str; 4] = [
        "gwg_identification",
        "lead_self_disclosure",
        "payer_self_disclosure",
        "patient_payer_statement",
    ];
    ["art", "generated_template_id"].iter().any(|column| {
        row.try_get::<Option<String>, _>(*column)
            .unwrap_or_default()
            .is_some_and(|value| GWG_STATEMENTS.contains(&value.trim()))
    })
}

pub(crate) fn consent_document_closed_to_role(role: Role, row: &sqlx::postgres::PgRow) -> bool {
    let art = row.try_get::<Option<String>, _>("art").unwrap_or_default();
    (matches!(role, Role::Concierge | Role::Billing)
        && (is_consent_document_row(row) || is_gwg_statement_row(row) || is_aml_paper(row)))
        || gwg_identity_copy_closed_to_role(role, art.as_deref())
        || funds_evidence_closed_to_role(role, art.as_deref())
}

pub(crate) fn funds_evidence_closed_to_role(role: Role, art: Option<&str>) -> bool {
    matches!(role, Role::Billing | Role::Concierge)
        && art
            .map(str::trim)
            .is_some_and(|art| AML_ASSET_ORIGIN_EVIDENCE_ARTS.contains(&art))
}

pub(crate) fn gwg_identity_copy_closed_to_role(role: Role, art: Option<&str>) -> bool {
    role == Role::Concierge
        && matches!(
            art.map(str::trim),
            Some(
                crate::routes::lead_representatives::UPLOAD_IDENTITY
                    | crate::routes::lead_representatives::UPLOAD_AUTHORITY
                    | "payer_identity"
                    | "payer_funds_proof"
            )
        )
}

// Owner 2026-12-19: the concierge sees a medical visit, never its papers. The
// generated confirmation lists only medical visits and may carry no appointment.
pub(crate) fn appointment_confirmation_closed_to_role(
    role: Role,
    art: Option<&str>,
    generated_template_id: Option<&str>,
) -> bool {
    role == Role::Concierge
        && [art, generated_template_id]
            .into_iter()
            .any(|value| value.map(str::trim) == Some("appointment_confirmation"))
}

// `appointment_type` is None when the row did not read the type: a bound
// document then stays closed, a document without an appointment stays open.
pub(crate) fn medical_appointment_document_closed_to_role(
    role: Role,
    has_appointment: bool,
    appointment_type: Option<&str>,
) -> bool {
    role == Role::Concierge
        && has_appointment
        && appointment_type.is_none_or(|value| value.trim() == "medical")
}

pub(super) fn medical_visit_document_closed_to_role(
    role: Role,
    row: &sqlx::postgres::PgRow,
) -> bool {
    if role != Role::Concierge {
        return false;
    }
    let text = |column: &str| row.try_get::<Option<String>, _>(column).unwrap_or_default();
    let has_appointment = row
        .try_get::<Option<Uuid>, _>("appointment_id")
        .unwrap_or_default()
        .is_some();
    appointment_confirmation_closed_to_role(
        role,
        text("art").as_deref(),
        text("generated_template_id").as_deref(),
    ) || medical_appointment_document_closed_to_role(
        role,
        has_appointment,
        text("linked_appointment_type").as_deref(),
    )
        // A translation or signed copy repeats its source and carries none
        // of the marks above (document_derives_from_medical_visit_paper).
        || row
            .try_get::<bool, _>("derives_from_medical_visit_paper")
            .unwrap_or(false)
}

pub(super) async fn ensure_document_appointment_open_to_role(
    state: &AppState,
    auth: &AuthUser,
    appointment_id: Option<Uuid>,
) -> Result<(), axum::response::Response> {
    let Some(appointment_id) = appointment_id.filter(|_| auth.role == Role::Concierge) else {
        return Ok(());
    };
    let appointment_type =
        sqlx::query_scalar::<_, String>("SELECT appointment_type FROM appointments WHERE id = $1")
            .bind(appointment_id)
            .fetch_optional(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, appointment_id = %appointment_id, "validate document appointment type");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate appointment context",
                )
            })?;
    if medical_appointment_document_closed_to_role(auth.role, true, appointment_type.as_deref()) {
        return Err(err(
            StatusCode::FORBIDDEN,
            "Documents cannot be linked to a medical appointment",
        ));
    }
    Ok(())
}

pub(crate) fn document_access_allowed(
    auth: &AuthUser,
    row: &sqlx::postgres::PgRow,
    baseline_allowed: bool,
    explicit: ResourceAccessDecision,
) -> bool {
    if consent_document_closed_to_role(auth.role, row)
        || medical_visit_document_closed_to_role(auth.role, row)
    {
        return false;
    }
    if is_concierge_expense_receipt_row(row) && !baseline_allowed {
        return false;
    }

    match explicit {
        ResourceAccessDecision::DenySystemBoundary | ResourceAccessDecision::Deny(_) => false,
        ResourceAccessDecision::Allow(_) => {
            baseline_allowed || explicit_document_policy_boundary_allows(auth, row)
        }
        ResourceAccessDecision::NoExplicitRule => baseline_allowed,
    }
}

pub(super) async fn document_row_capability_allowed(
    state: &AppState,
    auth: &AuthUser,
    row: &sqlx::postgres::PgRow,
    capability: AccessCapability,
    baseline_allowed: bool,
) -> Result<bool, axum::response::Response> {
    let document_id = row.try_get::<Uuid, _>("id").map_err(|error| {
        tracing::error!(error = %error, "decode document id for ACL");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate document access",
        )
    })?;
    let is_medical = row.try_get::<bool, _>("is_medical").unwrap_or(false);
    let explicit =
        resolve_document_explicit_access(state, auth, document_id, capability, is_medical).await?;
    Ok(document_access_allowed(
        auth,
        row,
        baseline_allowed,
        explicit,
    ))
}

pub(crate) fn can_view_document_row(
    auth: &AuthUser,
    row: &sqlx::postgres::PgRow,
    assignment_set: &DocumentPatientScope,
) -> bool {
    if consent_document_closed_to_role(auth.role, row)
        || medical_visit_document_closed_to_role(auth.role, row)
    {
        return false;
    }
    if row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default()
        .is_some_and(|patient_id| assignment_set.patient_denied(patient_id))
    {
        return false;
    }
    let is_concierge_expense_receipt = row
        .try_get::<Option<String>, _>("ursprung")
        .unwrap_or_default()
        .as_deref()
        == Some("concierge_expense_receipt");
    if is_concierge_expense_receipt {
        let uploaded_by = row
            .try_get::<Option<Uuid>, _>("uploaded_by")
            .unwrap_or_default();
        return matches!(auth.role, Role::Ceo | Role::Billing | Role::CeoAssistant)
            || (auth.role == Role::Concierge && uploaded_by == Some(auth.user_id));
    }
    let visibility = row
        .try_get::<String, _>("visibility")
        .unwrap_or_else(|_| "internal".to_string());
    let Some(share_status) = parse_share_status(&visibility) else {
        return false;
    };

    let explicit_share = row.try_get::<bool, _>("shared_to_current").unwrap_or(false)
        || row
            .try_get::<bool, _>("translation_assigned_to_current")
            .unwrap_or(false)
        || (auth.role == Role::Interpreter && is_own_translation_document(row));
    if auth.role == Role::Interpreter
        && !explicit_share
        && !is_own_upload(auth.user_id, row)
        && (!is_document_of_own_appointment(auth.user_id, row)
            || is_closed_to_interpreter_team(row))
    {
        return false;
    }
    if auth.role == Role::TeamleadInterpreter
        && !explicit_share
        && !is_own_upload(auth.user_id, row)
        && !is_interpreter_team_document(row)
    {
        return false;
    }
    if can_view_general_provider_document(
        auth.role,
        row.try_get::<bool, _>("general_provider_document")
            .unwrap_or(false),
        row.try_get::<bool, _>("hotel_provider_link")
            .unwrap_or(false),
    ) {
        return true;
    }
    let patient_id: Option<Uuid> = row.try_get("patient_id").unwrap_or_default();
    let lead_id: Option<Uuid> = row.try_get("lead_id").unwrap_or_default();
    let own_unlinked_intake = auth.role == Role::PatientManager
        && patient_id.is_none()
        && lead_id.is_none()
        && matches!(
            row.try_get::<Option<String>, _>("ursprung")
                .unwrap_or_default()
                .as_deref(),
            Some("manual_intake" | "invoice_import")
        )
        && row
            .try_get::<Option<Uuid>, _>("uploaded_by")
            .unwrap_or_default()
            == Some(auth.user_id);
    let is_assigned = if explicit_share
        || own_unlinked_intake
        || (lead_id.is_some() && auth.role == Role::PatientManager)
    {
        true
    } else if access::requires_patient_assignment(auth.role) {
        patient_id
            .map(|id| assignment_set.contains(&id))
            .unwrap_or(false)
    } else {
        true
    };

    let sensitivity = infer_document_sensitivity(
        row.try_get::<bool, _>("is_medical").unwrap_or(false),
        row.try_get::<Option<String>, _>("art").unwrap_or_default(),
        row.try_get::<Option<String>, _>("category")
            .unwrap_or_default(),
        row.try_get::<Option<String>, _>("access_category")
            .ok()
            .flatten()
            .as_deref(),
        share_status,
    );

    let assigned_by_name = row
        .try_get::<bool, _>("translation_assigned_to_current")
        .unwrap_or(false)
        || is_own_translation_document(row);
    if matches!(auth.role, Role::Interpreter | Role::TeamleadInterpreter) {
        if assigned_by_name && sensitivity != DataSensitivity::Medical && !is_aml_paper(row) {
            return true;
        }
        if auth.role == Role::Interpreter
            && is_own_translation_document(row)
            && is_own_upload(auth.user_id, row)
            && !is_aml_paper(row)
        {
            return true;
        }
        if auth.role == Role::Interpreter
            && row
                .try_get::<bool, _>("translation_assigned_to_current")
                .unwrap_or(false)
            && !is_aml_paper(row)
        {
            return true;
        }
        if is_aml_paper(row)
            && !row.try_get::<bool, _>("shared_to_current").unwrap_or(false)
            && !is_own_upload(auth.user_id, row)
        {
            return false;
        }
    }

    // The concierge keeps sight of what he uploaded himself: a paper without a
    // telling type lands as an internal document, which his role does not read
    // (owner decision 2026-12-20: he enters and sees his own). Medical,
    // financial and closed papers never reach this line for him.
    if auth.role == Role::Concierge
        && is_assigned
        && sensitivity == DataSensitivity::Internal
        && is_own_upload(auth.user_id, row)
    {
        return true;
    }

    policy::check_access(&AccessContext {
        role: auth.role,
        user_id: auth.user_id,
        is_assigned,
        data_sensitivity: sensitivity,
        share_status: Some(share_status),
    })
    .allowed
}

pub(super) fn is_document_of_own_appointment(user_id: Uuid, row: &sqlx::postgres::PgRow) -> bool {
    let appointment_id = row
        .try_get::<Option<Uuid>, _>("appointment_id")
        .unwrap_or_default();
    let interpreter_id = row
        .try_get::<Option<Uuid>, _>("appointment_interpreter_id")
        .unwrap_or_default();
    let owner_user_id = row
        .try_get::<Option<Uuid>, _>("appointment_owner_id")
        .unwrap_or_default();
    let scope = access::AppointmentScope::for_role(Role::Interpreter);
    appointment_id.is_some()
        && scope.admits_directly(user_id, interpreter_id, owner_user_id) == Some(true)
}

pub(super) fn is_own_upload(user_id: Uuid, row: &sqlx::postgres::PgRow) -> bool {
    row.try_get::<Option<Uuid>, _>("uploaded_by")
        .unwrap_or_default()
        == Some(user_id)
}

pub(super) fn is_own_translation_document(row: &sqlx::postgres::PgRow) -> bool {
    row.try_get::<bool, _>("own_translation_document")
        .unwrap_or(false)
}

pub(super) fn is_closed_to_interpreter_team(row: &sqlx::postgres::PgRow) -> bool {
    let code = |column: &str| {
        row.try_get::<Option<String>, _>(column)
            .unwrap_or_default()
            .map(|value| value.trim().to_lowercase())
            .unwrap_or_default()
    };
    let category = code("category");
    let art = code("art");
    let template = code("generated_template_id");
    let compliance_kind = code("compliance_kind");
    let closed_type =
        |value: &str| crate::routes::admin_compliance::PORTAL_EXPORT_CLOSED_TYPES.contains(&value);
    is_consent_document_row(row)
        || category == "compliance_aml"
        || closed_type(&art)
        || closed_type(&template)
        || closed_type(&compliance_kind)
        || compliance_kind == "identity"
        || is_identity_document_classification(&art, Some(&category))
        || row
            .try_get::<bool, _>("translates_closed_paper")
            .unwrap_or(true)
}

pub(super) const AML_PAPER_SQL: &str = "(COALESCE(d.category, '') = 'compliance_aml'
    OR lower(COALESCE(d.art, '')) LIKE 'gwg\\_%'
    OR lower(COALESCE(d.art, '')) = 'enhanced_due_diligence'
    OR COALESCE(d.generated_template_id, '') LIKE 'gwg\\_%'
    OR COALESCE(d.generated_template_id, '') = 'enhanced_due_diligence')";

pub(super) fn is_aml_paper_parts(
    category: Option<&str>,
    art: Option<&str>,
    generated_template_id: Option<&str>,
) -> bool {
    let norm = |value: Option<&str>| value.unwrap_or_default().trim().to_lowercase();
    let aml = |value: String| value.starts_with("gwg_") || value == "enhanced_due_diligence";
    norm(category) == "compliance_aml" || aml(norm(art)) || aml(norm(generated_template_id))
}

pub(super) fn is_aml_paper(row: &sqlx::postgres::PgRow) -> bool {
    let col = |column: &str| row.try_get::<Option<String>, _>(column).unwrap_or_default();
    is_aml_paper_parts(
        col("category").as_deref(),
        col("art").as_deref(),
        col("generated_template_id").as_deref(),
    )
}

pub(super) async fn refuse_aml_paper_assignment(
    state: &AppState,
    document_id: Uuid,
    assignee: Uuid,
) -> Result<(), axum::response::Response> {
    let refused = sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(format!(
        r#"SELECT EXISTS(
               SELECT 1
               FROM documents d
               JOIN users assignee ON assignee.id = $2
               WHERE d.id = $1
                 AND assignee.role IN ('interpreter', 'teamlead_interpreter')
                 AND {AML_PAPER_SQL}
                 AND NOT EXISTS (
                     SELECT 1 FROM document_shares share
                     WHERE share.document_id = d.id
                       AND share.shared_with_user_id = $2
                       AND share.revoked_at IS NULL
                 )
           )"#
    )))
    .bind(document_id)
    .bind(assignee)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, %document_id, "check the paper of a translation assignment");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate translation assignee",
        )
    })?;
    if refused {
        return Err((
            StatusCode::CONFLICT,
            Json(json!({
                "error": "translation_aml_paper_not_assignable",
                "message": "An AML paper is not assigned to an interpreter",
            })),
        )
            .into_response());
    }
    Ok(())
}

pub(super) const MEDICAL_TRANSLATION_ASSIGNEE_ROLES_SQL: &str =
    "('ceo', 'patient_manager', 'interpreter')";

pub(super) async fn refuse_medical_paper_assignment(
    state: &AppState,
    document_id: Uuid,
    assignee: Uuid,
) -> Result<(), axum::response::Response> {
    let refused = sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(format!(
        r#"SELECT EXISTS(
               SELECT 1
               FROM documents d
               JOIN users assignee ON assignee.id = $2
               WHERE d.id = $1
                 AND d.is_medical
                 AND assignee.role NOT IN {MEDICAL_TRANSLATION_ASSIGNEE_ROLES_SQL}
           )"#
    )))
    .bind(document_id)
    .bind(assignee)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, %document_id, "check the medical paper of a translation assignment");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate translation assignee",
        )
    })?;
    if refused {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({
                "error": "translation_medical_paper_not_assignable",
                "message": "A medical document is assigned only to someone who may open it",
            })),
        )
            .into_response());
    }
    Ok(())
}

pub(super) fn is_interpreter_team_document(row: &sqlx::postgres::PgRow) -> bool {
    let interpreter_upload = row
        .try_get::<Option<String>, _>("ursprung")
        .unwrap_or_default()
        .as_deref()
        == Some("interpreter_upload");
    let translation_document = row
        .try_get::<bool, _>("translation_request_document")
        .unwrap_or(false);
    let interpreter_appointment = row
        .try_get::<Option<Uuid>, _>("appointment_interpreter_id")
        .unwrap_or_default()
        .is_some();
    interpreter_upload
        || ((translation_document || interpreter_appointment)
            && !is_closed_to_interpreter_team(row))
}

pub(super) fn interpreter_sees_only_own_translation_requests(role: Role) -> bool {
    role == Role::Interpreter
}

pub(super) fn teamlead_distributes_translation_request(
    role: Role,
    request_status: &str,
    row: &sqlx::postgres::PgRow,
) -> bool {
    if role != Role::TeamleadInterpreter || !matches!(request_status, "pending" | "in_progress") {
        return false;
    }
    if is_aml_paper(row) || is_closed_to_interpreter_team(row) {
        return false;
    }
    let is_medical = row.try_get::<bool, _>("is_medical").unwrap_or(true);
    let released = row
        .try_get::<String, _>("visibility")
        .ok()
        .and_then(|visibility| parse_share_status(&visibility))
        .is_some_and(|status| status != ShareStatus::InternalOnly);
    !is_medical || released
}

pub(super) fn distribution_only_translation_request_json(
    row: &sqlx::postgres::PgRow,
) -> serde_json::Value {
    let mut item = document_translation_request_json(row);
    item["source_text"] = serde_json::Value::Null;
    item["translated_text"] = serde_json::Value::Null;
    item["can_open_document"] = json!(false);
    item
}

pub(crate) async fn current_user_can_view_document(
    state: &AppState,
    auth: &AuthUser,
    document_id: Uuid,
) -> Result<bool, axum::response::Response> {
    let Some(row) = fetch_document_row(state, document_id, auth.user_id).await? else {
        return Ok(false);
    };
    let assignment_set = load_assignment_set(state, auth).await?;
    let baseline_view = can_view_document_row(auth, &row, &assignment_set);
    document_row_capability_allowed(state, auth, &row, AccessCapability::View, baseline_view).await
}

pub(crate) async fn current_user_can_use_document(
    state: &AppState,
    auth: &AuthUser,
    document_id: Uuid,
) -> Result<bool, axum::response::Response> {
    let Some(row) = fetch_document_row(state, document_id, auth.user_id).await? else {
        return Ok(false);
    };
    let assignment_set = load_assignment_set(state, auth).await?;
    let baseline_view = can_view_document_row(auth, &row, &assignment_set);
    let can_view =
        document_row_capability_allowed(state, auth, &row, AccessCapability::View, baseline_view)
            .await?;
    let can_use =
        document_row_capability_allowed(state, auth, &row, AccessCapability::Use, baseline_view)
            .await?;
    Ok(can_view && can_use)
}

pub(super) fn can_view_general_provider_document(role: Role, general: bool, hotel: bool) -> bool {
    general
        && (matches!(role, Role::PatientManager | Role::Billing)
            || (role == Role::Concierge && hotel))
}

pub(super) fn translation_status_transition_allowed(current: &str, next: &str, role: Role) -> bool {
    if current == next {
        return true;
    }
    match (current, next) {
        ("pending", "in_progress" | "completed" | "cancelled") => true,
        ("in_progress", "completed" | "cancelled" | "pending") => true,
        ("completed", "in_progress") => matches!(role, Role::Ceo | Role::TeamleadInterpreter),
        ("cancelled", "pending") => true,
        _ => false,
    }
}

#[cfg(test)]
mod translation_status_transition_tests {
    use super::*;

    #[test]
    fn open_requests_follow_the_workflow() {
        assert!(translation_status_transition_allowed(
            "pending",
            "pending",
            Role::Interpreter
        ));
        assert!(translation_status_transition_allowed(
            "pending",
            "in_progress",
            Role::Interpreter
        ));
        assert!(translation_status_transition_allowed(
            "pending",
            "completed",
            Role::Concierge
        ));
        assert!(translation_status_transition_allowed(
            "in_progress",
            "completed",
            Role::Interpreter
        ));
        assert!(translation_status_transition_allowed(
            "in_progress",
            "pending",
            Role::PatientManager
        ));
        assert!(translation_status_transition_allowed(
            "cancelled",
            "pending",
            Role::PatientManager
        ));
    }

    #[test]
    fn finished_requests_are_protected() {
        assert!(!translation_status_transition_allowed(
            "cancelled",
            "completed",
            Role::Ceo
        ));
        assert!(!translation_status_transition_allowed(
            "completed",
            "pending",
            Role::Ceo
        ));
        assert!(!translation_status_transition_allowed(
            "completed",
            "cancelled",
            Role::Ceo
        ));
        assert!(!translation_status_transition_allowed(
            "completed",
            "in_progress",
            Role::Interpreter
        ));
        assert!(translation_status_transition_allowed(
            "completed",
            "in_progress",
            Role::TeamleadInterpreter
        ));
        assert!(translation_status_transition_allowed(
            "completed",
            "in_progress",
            Role::Ceo
        ));
    }
}

#[cfg(test)]
mod hotel_access_tests {
    use super::*;

    #[test]
    fn concierge_contract_access_requires_general_document_and_hotel_link() {
        assert!(can_view_general_provider_document(
            Role::Concierge,
            true,
            true
        ));
        assert!(!can_view_general_provider_document(
            Role::Concierge,
            true,
            false
        ));
        assert!(!can_view_general_provider_document(
            Role::Concierge,
            false,
            true
        ));
        for role in [
            Role::Patient,
            Role::Interpreter,
            Role::Sales,
            Role::CeoAssistant,
        ] {
            assert!(!can_view_general_provider_document(role, true, true));
        }
        assert!(can_view_general_provider_document(
            Role::Billing,
            true,
            false
        ));
        assert!(can_view_general_provider_document(
            Role::PatientManager,
            true,
            false
        ));
    }
}

pub(super) fn can_review_document_intake_row(
    auth: &AuthUser,
    row: &sqlx::postgres::PgRow,
    assignment_set: &DocumentPatientScope,
) -> bool {
    if auth.role == Role::TeamleadInterpreter {
        let uploaded_by_role = row
            .try_get::<Option<String>, _>("uploaded_by_role")
            .unwrap_or_default();
        let ursprung = row
            .try_get::<Option<String>, _>("ursprung")
            .unwrap_or_default();
        let status = row
            .try_get::<Option<String>, _>("status")
            .unwrap_or_default();
        let patient_id: Option<Uuid> = row.try_get("patient_id").unwrap_or_default();
        let is_assigned = patient_id
            .map(|id| assignment_set.contains(&id))
            .unwrap_or(false);

        if is_assigned
            && is_interpreter_review_document(
                uploaded_by_role.as_deref(),
                ursprung.as_deref(),
                status.as_deref(),
            )
        {
            return true;
        }
    }

    if !can_view_document_row(auth, row, assignment_set) {
        return false;
    }

    match auth.role {
        role if role.has_full_access() => true,
        Role::PatientManager => true,
        Role::TeamleadInterpreter => {
            let uploaded_by_role = row
                .try_get::<Option<String>, _>("uploaded_by_role")
                .unwrap_or_default();
            let ursprung = row
                .try_get::<Option<String>, _>("ursprung")
                .unwrap_or_default();
            let status = row
                .try_get::<Option<String>, _>("status")
                .unwrap_or_default();
            is_interpreter_review_document(
                uploaded_by_role.as_deref(),
                ursprung.as_deref(),
                status.as_deref(),
            )
        }
        _ => false,
    }
}

#[allow(clippy::result_large_err)]
pub(super) fn validate_teamlead_document_review_update(
    body: &UpdateDocumentRequest,
) -> Result<(), axum::response::Response> {
    if body.patient_id.is_some()
        || body.order_id.is_some()
        || body.appointment_id.is_some()
        || body.auto_name.is_some()
        || body.visibility.is_some()
        || body.klinik.is_some()
        || body.ursprung.is_some()
    {
        return Err(err(
            StatusCode::FORBIDDEN,
            "Teamlead review may update only document classification fields",
        ));
    }

    if let Some(status) = body.status.as_deref()
        && status != "active"
    {
        return Err(err(
            StatusCode::FORBIDDEN,
            "Teamlead review may only release the document into active status",
        ));
    }

    Ok(())
}

pub(super) async fn validate_document_context(
    state: &AppState,
    mut patient_id: Option<Uuid>,
    mut lead_id: Option<Uuid>,
    mut order_id: Option<Uuid>,
    appointment_id: Option<Uuid>,
) -> Result<(Option<Uuid>, Option<Uuid>, Option<Uuid>, Option<Uuid>), axum::response::Response> {
    if let Some(appointment_id) = appointment_id {
        if lead_id.is_some() {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Appointment documents cannot use lead context",
            ));
        }
        let row = sqlx::query("SELECT patient_id, order_id FROM appointments WHERE id = $1")
            .bind(appointment_id)
            .fetch_optional(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, appointment_id = %appointment_id, "validate document appointment context");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate appointment context")
            })?;

        let Some(row) = row else {
            return Err(err(StatusCode::NOT_FOUND, "Appointment not found"));
        };
        let appointment_patient_id: Uuid =
            row.try_get("patient_id").unwrap_or_else(|_| Uuid::nil());
        let appointment_order_id: Option<Uuid> = row.try_get("order_id").unwrap_or_default();

        if let Some(existing) = patient_id {
            if existing != appointment_patient_id {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Appointment and patient context do not match",
                ));
            }
        } else {
            patient_id = Some(appointment_patient_id);
        }

        if let Some(existing) = order_id {
            if appointment_order_id.is_some() && appointment_order_id != Some(existing) {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Appointment and order context do not match",
                ));
            }
        } else if appointment_order_id.is_some() {
            order_id = appointment_order_id;
        }
    }

    if let Some(order_id_value) = order_id {
        let row = sqlx::query(
            "SELECT o.patient_id, o.source_lead_id,
                    COALESCE(l.converted_patient_id IS NULL AND l.repeat_patient_id=o.patient_id,false) AS repeat_draft
             FROM orders o LEFT JOIN leads l ON l.id=o.source_lead_id WHERE o.id=$1",
        )
            .bind(order_id_value)
            .fetch_optional(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, order_id = %order_id_value, "validate document order context");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate order context")
            })?;

        let Some(row) = row else {
            return Err(err(StatusCode::NOT_FOUND, "Order not found"));
        };
        let order_patient_id: Option<Uuid> = row.try_get("patient_id").unwrap_or_default();
        let order_lead_id: Option<Uuid> = row.try_get("source_lead_id").unwrap_or_default();

        if let Some(existing) = patient_id {
            if Some(existing) != order_patient_id {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Order and patient context do not match",
                ));
            }
        } else if lead_id.is_some() && row.try_get::<bool, _>("repeat_draft").unwrap_or(false) {
            if lead_id != order_lead_id {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Order and lead context do not match",
                ));
            }
        } else if order_patient_id.is_some() {
            if lead_id.is_some() && lead_id != order_lead_id {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Order and lead context do not match",
                ));
            }
            patient_id = order_patient_id;
            lead_id = None;
        } else if let Some(existing) = lead_id {
            if Some(existing) != order_lead_id {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Order and lead context do not match",
                ));
            }
        } else {
            lead_id = order_lead_id;
        }
    }

    if patient_id.is_some() && lead_id.is_some() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Document cannot use patient and lead context at the same time",
        ));
    }

    if let Some(lead_id) = lead_id {
        let converted_patient_id = sqlx::query_scalar::<_, Option<Uuid>>(
            "SELECT converted_patient_id FROM leads WHERE id = $1",
        )
        .bind(lead_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, lead_id = %lead_id, "validate document lead context");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate lead context",
            )
        })?;
        match converted_patient_id {
            Some(None) => {}
            Some(Some(_)) => {
                return Err(err(
                    StatusCode::CONFLICT,
                    "Converted lead must use its patient context",
                ));
            }
            None => return Err(err(StatusCode::NOT_FOUND, "Lead not found")),
        }
    }

    Ok((patient_id, lead_id, order_id, appointment_id))
}

pub(super) async fn provider_in_order_or_appointment(
    state: &AppState,
    provider_id: Uuid,
    order_id: Option<Uuid>,
    appointment_id: Option<Uuid>,
) -> Result<bool, axum::response::Response> {
    if let Some(appointment_id) = appointment_id {
        let row = sqlx::query(
            r#"SELECT EXISTS(
                    SELECT 1 FROM appointments
                    WHERE id = $1 AND provider_id = $2
                )"#,
        )
        .bind(appointment_id)
        .bind(provider_id)
        .fetch_one(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, appointment_id = %appointment_id, provider_id = %provider_id, "validate provider share appointment context");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate provider share context",
            )
        })?;
        return row.try_get(0).map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate provider share context",
            )
        });
    }

    if let Some(order_id) = order_id {
        let row = sqlx::query(
            r#"SELECT EXISTS(
                    SELECT 1 FROM order_leistungen
                    WHERE order_id = $1 AND provider_id = $2
                ) OR EXISTS(
                    SELECT 1 FROM appointments
                    WHERE order_id = $1 AND provider_id = $2
                )"#,
        )
        .bind(order_id)
        .bind(provider_id)
        .fetch_one(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, order_id = %order_id, provider_id = %provider_id, "validate provider share context");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate provider share context",
            )
        })?;
        return row.try_get(0).map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate provider share context",
            )
        });
    }

    Ok(true)
}

pub(super) async fn provider_matches_medical_document_specialty(
    state: &AppState,
    provider_id: Uuid,
    appointment_id: Option<Uuid>,
) -> Result<bool, axum::response::Response> {
    let Some(appointment_id) = appointment_id else {
        return Ok(true);
    };

    let appointment_specialty = sqlx::query(
        r#"SELECT COALESCE(
                    NULLIF(lower(trim(doctor.fachbereich)), ''),
                    NULLIF(lower(trim(provider.fachbereich)), '')
               ) AS appointment_specialty
           FROM appointments a
           LEFT JOIN provider_doctors doctor ON doctor.id = a.doctor_id
           LEFT JOIN providers provider ON provider.id = a.provider_id
           WHERE a.id = $1"#,
    )
    .bind(appointment_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, provider_id = %provider_id, "load appointment specialty context");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate provider specialty context",
        )
    })?;

    let Some(appointment_specialty) = appointment_specialty.and_then(|row| {
        row.try_get::<Option<String>, _>("appointment_specialty")
            .ok()
            .flatten()
    }) else {
        return Ok(true);
    };

    sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1
               FROM providers p
               WHERE p.id = $1
                 AND lower(trim(COALESCE(p.fachbereich, ''))) = $2
           ) OR EXISTS(
               SELECT 1
               FROM provider_doctor_links l
               JOIN provider_doctors d ON d.id = l.doctor_id
               WHERE l.provider_id = $1
                 AND lower(trim(COALESCE(d.fachbereich, ''))) = $2
           )"#,
    )
    .bind(provider_id)
    .bind(appointment_specialty)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, appointment_id = %appointment_id, provider_id = %provider_id, "validate provider specialty match");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate provider specialty context",
        )
    })
}
