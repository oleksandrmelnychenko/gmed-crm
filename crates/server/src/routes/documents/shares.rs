use super::*;

pub(super) struct ShareableDocumentContext {
    pub(super) document_id: Uuid,
    pub(super) patient_id: Option<Uuid>,
    pub(super) order_id: Option<Uuid>,
    pub(super) appointment_id: Option<Uuid>,
    pub(super) share_status: ShareStatus,
    pub(super) sensitivity: DataSensitivity,
}

pub(super) fn parse_share_status(value: &str) -> Option<ShareStatus> {
    match value {
        "internal" => Some(ShareStatus::InternalOnly),
        "released_internal" => Some(ShareStatus::ReleasedInternal),
        "released_external" => Some(ShareStatus::ReleasedExternal),
        "patient_visible" => Some(ShareStatus::PatientVisible),
        _ => None,
    }
}

pub(super) fn parse_role_name(value: &str) -> Option<Role> {
    match value {
        "ceo" => Some(Role::Ceo),
        "ceo_assistant" => Some(Role::CeoAssistant),
        "patient_manager" => Some(Role::PatientManager),
        "teamlead_interpreter" => Some(Role::TeamleadInterpreter),
        "interpreter" => Some(Role::Interpreter),
        "concierge" => Some(Role::Concierge),
        "billing" => Some(Role::Billing),
        "sales" => Some(Role::Sales),
        "it_admin" => Some(Role::ItAdmin),
        "patient" => Some(Role::Patient),
        _ => None,
    }
}

#[allow(clippy::result_large_err)]
pub(super) fn normalize_share_channel(
    value: Option<&str>,
) -> Result<String, axum::response::Response> {
    let normalized = value
        .unwrap_or_default()
        .trim()
        .to_lowercase()
        .replace([' ', '-'], "_");

    if normalized.is_empty() {
        Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Share channel is required",
        ))
    } else {
        Ok(normalized)
    }
}

pub(super) fn is_allowed_internal_share_channel(value: &str) -> bool {
    matches!(
        value,
        "email" | "phone" | "portal" | "fax" | "whatsapp" | "other" | "patient_portal"
    )
}

pub(super) fn is_allowed_provider_share_channel(value: &str) -> bool {
    matches!(
        value,
        "email" | "phone" | "portal" | "postal_mail" | "secure_email"
    )
}

pub(super) fn is_allowed_patient_share_channel(value: &str) -> bool {
    matches!(
        value,
        "patient_portal" | "email" | "phone" | "whatsapp" | "postal_mail"
    )
}

pub(super) fn provider_has_registered_channel(
    channel: &str,
    email: Option<&str>,
    phone: Option<&str>,
    has_postal_address: bool,
) -> bool {
    match channel {
        "email" | "secure_email" => email.map(str::trim).is_some_and(|value| !value.is_empty()),
        "phone" => phone.map(str::trim).is_some_and(|value| !value.is_empty()),
        "postal_mail" => has_postal_address,
        "portal" => true,
        _ => false,
    }
}

pub(super) fn patient_share_consent_type(channel: &str) -> Option<&'static str> {
    match channel {
        "email" => Some("document_share_email"),
        "phone" => Some("document_share_phone"),
        "whatsapp" => Some("document_share_whatsapp"),
        "postal_mail" => Some("document_share_postal_mail"),
        "patient_portal" => None,
        _ => None,
    }
}

#[allow(clippy::result_large_err)]
pub(super) fn normalize_document_share_message(
    shared_with_provider_id: Option<Uuid>,
    value: Option<&str>,
) -> Result<Option<String>, axum::response::Response> {
    let normalized = value
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(ToOwned::to_owned);

    if shared_with_provider_id.is_some() && normalized.is_none() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Provider shares require a cover message",
        ));
    }

    if normalized
        .as_ref()
        .is_some_and(|text| text.chars().count() > 4000)
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Share message is too long",
        ));
    }

    Ok(normalized)
}

#[allow(clippy::result_large_err)]
pub(super) fn validate_share_target_count(
    shared_with_provider_id: Option<Uuid>,
    shared_with_user_id: Option<Uuid>,
) -> Result<(), axum::response::Response> {
    let target_count =
        usize::from(shared_with_provider_id.is_some()) + usize::from(shared_with_user_id.is_some());
    if target_count != 1 {
        Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Provide exactly one share target",
        ))
    } else {
        Ok(())
    }
}

#[allow(clippy::result_large_err)]
pub(super) fn shareable_document_context_from_row(
    row: &sqlx::postgres::PgRow,
) -> Result<ShareableDocumentContext, axum::response::Response> {
    let visibility = row
        .try_get::<String, _>("visibility")
        .unwrap_or_else(|_| "internal".to_string());
    let Some(share_status) = parse_share_status(&visibility) else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Document visibility is invalid",
        ));
    };

    Ok(ShareableDocumentContext {
        document_id: row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
        patient_id: row
            .try_get::<Option<Uuid>, _>("patient_id")
            .unwrap_or_default(),
        order_id: row
            .try_get::<Option<Uuid>, _>("order_id")
            .unwrap_or_default(),
        appointment_id: row
            .try_get::<Option<Uuid>, _>("appointment_id")
            .unwrap_or_default(),
        sensitivity: infer_document_sensitivity(
            row.try_get::<bool, _>("is_medical").unwrap_or(false),
            row.try_get::<Option<String>, _>("art").unwrap_or_default(),
            row.try_get::<Option<String>, _>("category")
                .unwrap_or_default(),
            row.try_get::<Option<String>, _>("access_category")
                .ok()
                .flatten()
                .as_deref(),
            share_status,
        ),
        share_status,
    })
}

pub(super) async fn has_active_patient_share_consent(
    state: &AppState,
    patient_id: Uuid,
    patient_user_id: Uuid,
    channel: &str,
) -> Result<bool, axum::response::Response> {
    let Some(consent_type) = patient_share_consent_type(channel) else {
        return Ok(false);
    };

    sqlx::query_scalar(
        r#"SELECT EXISTS(
               SELECT 1
               FROM consent_records consent
               WHERE consent.patient_id = $1
                 AND consent.consent_type = $3
                 AND consent.granted = true
                 AND consent.revoked_at IS NULL
                 AND (consent.expires_at IS NULL OR consent.expires_at > now())
                 AND EXISTS (
                     SELECT 1
                     FROM patient_assignments assignment
                     JOIN users target_user ON target_user.id = assignment.user_id
                     WHERE assignment.patient_id = consent.patient_id
                       AND assignment.user_id = $2
                       AND assignment.revoked_at IS NULL
                       AND target_user.role = 'patient'
                       AND target_user.is_active = true
                 )
           )"#,
    )
    .bind(patient_id)
    .bind(patient_user_id)
    .bind(consent_type)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, patient_user_id = %patient_user_id, channel, "load patient channel consent");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate patient sharing consent",
        )
    })
}

pub(crate) const THIRD_PARTY_SHARING_CONSENTS: [&str; 3] = [
    "dsgvo_data_transfer",
    "third_party_sharing",
    "schweigepflicht_release",
];

pub(super) async fn ensure_third_party_sharing_allowed(
    state: &AppState,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    let blocked = sqlx::query_scalar::<_, bool>(
        r#"SELECT (p.legal_status->>'third_party_sharing_revoked_at') IS NOT NULL
                  AND NOT EXISTS (
                      SELECT 1
                      FROM consent_records consent
                      WHERE consent.patient_id = p.id
                        AND consent.consent_type = ANY($2)
                        AND consent.granted = true
                        AND consent.revoked_at IS NULL
                        AND (consent.expires_at IS NULL OR consent.expires_at > now())
                        AND consent.granted_at >
                            (p.legal_status->>'third_party_sharing_revoked_at')::timestamptz
                  )
           FROM patients p
           WHERE p.id = $1"#,
    )
    .bind(patient_id)
    .bind(&THIRD_PARTY_SHARING_CONSENTS[..])
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "check third-party sharing revoke");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate third-party sharing consent",
        )
    })?
    .unwrap_or(false);
    if blocked {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The patient revoked sharing with third parties: documents go to providers again only after a new consent",
        ));
    }
    Ok(())
}

pub(super) async fn validate_document_share_target(
    state: &AppState,
    document: &ShareableDocumentContext,
    shared_with_provider_id: Option<Uuid>,
    shared_with_user_id: Option<Uuid>,
    channel: &str,
) -> Result<(), axum::response::Response> {
    if let Some(provider_id) = shared_with_provider_id {
        if let Some(patient_id) = document.patient_id {
            crate::routes::patients::ensure_patient_processing_allows(
                state,
                patient_id,
                "sharing the document with a provider",
            )
            .await?;
            ensure_third_party_sharing_allowed(state, patient_id).await?;
        }
        if !is_allowed_provider_share_channel(channel) {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Provider shares require an official registered channel",
            ));
        }

        let provider = sqlx::query(
            r#"SELECT provider_type, is_active, email, phone, address_street, address_city, address_country
               FROM providers
               WHERE id = $1"#,
        )
        .bind(provider_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, provider_id = %provider_id, "load provider for share");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate provider",
            )
        })?;

        let Some(provider) = provider else {
            return Err(err(StatusCode::NOT_FOUND, "Provider not found"));
        };

        let is_active = provider.try_get::<bool, _>("is_active").unwrap_or(false);
        if !is_active {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Target provider must be active",
            ));
        }

        let has_postal_address = provider
            .try_get::<Option<String>, _>("address_street")
            .unwrap_or_default()
            .as_deref()
            .map(str::trim)
            .is_some_and(|value| !value.is_empty())
            && provider
                .try_get::<Option<String>, _>("address_city")
                .unwrap_or_default()
                .as_deref()
                .map(str::trim)
                .is_some_and(|value| !value.is_empty())
            && provider
                .try_get::<Option<String>, _>("address_country")
                .unwrap_or_default()
                .as_deref()
                .map(str::trim)
                .is_some_and(|value| !value.is_empty());

        if !provider_has_registered_channel(
            channel,
            provider
                .try_get::<Option<String>, _>("email")
                .unwrap_or_default()
                .as_deref(),
            provider
                .try_get::<Option<String>, _>("phone")
                .unwrap_or_default()
                .as_deref(),
            has_postal_address,
        ) {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Selected provider does not have this channel registered in the system",
            ));
        }

        let provider_type: String = provider.try_get("provider_type").unwrap_or_default();
        let is_provider_in_context = provider_in_order_or_appointment(
            state,
            provider_id,
            document.order_id,
            document.appointment_id,
        )
        .await?;
        let decision = policy::can_share_with_provider(
            document.share_status,
            document.sensitivity,
            provider_type == "medical",
            is_provider_in_context,
        );
        if !decision.allowed {
            return Err(err(StatusCode::UNPROCESSABLE_ENTITY, decision.reason));
        }

        if document.sensitivity == DataSensitivity::Medical && provider_type == "medical" {
            let specialty_matches = provider_matches_medical_document_specialty(
                state,
                provider_id,
                document.appointment_id,
            )
            .await?;
            if !specialty_matches {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Selected provider specialty does not match the medical document context",
                ));
            }
        }
    }

    if let Some(user_id) = shared_with_user_id {
        let user_row = sqlx::query("SELECT role, is_active FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_optional(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, user_id = %user_id, "load user for document share");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate share target",
                )
            })?;

        let Some(user_row) = user_row else {
            return Err(err(StatusCode::NOT_FOUND, "User not found"));
        };

        let role_name: String = user_row.try_get("role").unwrap_or_default();
        let is_active: bool = user_row.try_get("is_active").unwrap_or(false);
        if !is_active {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Target user must be active",
            ));
        }
        let Some(role) = parse_role_name(&role_name) else {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Unsupported share target role",
            ));
        };

        if role != Role::Patient
            && let Some(patient_id) = document.patient_id
        {
            crate::routes::patients::ensure_patient_processing_allows(
                state,
                patient_id,
                "sharing the document with staff or interpreters",
            )
            .await?;
        }

        if role == Role::Patient {
            if !is_allowed_patient_share_channel(channel) {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Patient shares require a contractually allowed channel",
                ));
            }
            let Some(patient_id) = document.patient_id else {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Only patient-linked documents can be shared to patients",
                ));
            };
            let today = crate::app_time::today();
            let valid_portal_recipient = sqlx::query_scalar::<_, bool>(
                r#"SELECT EXISTS(
                       SELECT 1
                       FROM patient_assignments pa
                       JOIN patients p ON p.id = pa.patient_id
                       WHERE pa.patient_id = $1
                         AND pa.user_id = $2
                         AND pa.revoked_at IS NULL
                         AND NOT (
                             pa.source = 'lead_guardian'
                             AND p.birth_date IS NOT NULL
                             AND p.birth_date <= ($3::date - INTERVAL '18 years')::date
                         )
                   )"#,
            )
            .bind(patient_id)
            .bind(user_id)
            .bind(today)
            .fetch_one(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, patient_id = %patient_id, user_id = %user_id, "validate patient portal share recipient");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate share target",
                )
            })?;
            if !valid_portal_recipient {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Target patient user does not have active access to this patient",
                ));
            }
            if channel != "patient_portal" {
                let has_consent =
                    has_active_patient_share_consent(state, patient_id, user_id, channel).await?;
                if !has_consent {
                    return Err(err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "Selected patient channel is not covered by an active consent record",
                    ));
                }
            }
        } else if !is_allowed_internal_share_channel(channel) {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Unsupported internal share channel",
            ));
        }

        let decision = policy::check_access(&AccessContext {
            role,
            user_id,
            is_assigned: true,
            data_sensitivity: document.sensitivity,
            share_status: Some(document.share_status),
        });
        if !decision.allowed {
            return Err(err(StatusCode::UNPROCESSABLE_ENTITY, decision.reason));
        }
    }

    Ok(())
}

pub(super) async fn insert_document_share(
    state: &AppState,
    input: DocumentShareInsert<'_>,
) -> Result<Uuid, axum::response::Response> {
    sqlx::query(
        r#"INSERT INTO document_shares (
                document_id, shared_with_provider_id, shared_with_user_id, shared_by,
                channel, requires_confirmation, message
           ) VALUES ($1, $2, $3, $4, $5, $6, $7)
           RETURNING id"#,
    )
    .bind(input.document_id)
    .bind(input.shared_with_provider_id)
    .bind(input.shared_with_user_id)
    .bind(input.auth_user_id)
    .bind(input.channel)
    .bind(input.requires_confirmation)
    .bind(input.message)
    .fetch_one(&state.db)
    .await
    .map(|row| row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()))
    .map_err(|e| {
        tracing::error!(error = %e, document_id = %input.document_id, "create document share");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create share")
    })
}

pub(super) async fn list_document_shares(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::DocumentsSharesView) {
        return resp;
    }

    let (assignment_set, row) = match tokio::try_join!(
        load_assignment_set(&state, &auth),
        fetch_document_row(&state, id, auth.user_id),
    ) {
        Ok((assignment_set, Some(row))) => (assignment_set, row),
        Ok((_, None)) => return err(StatusCode::NOT_FOUND, "Document not found"),
        Err(resp) => return resp,
    };

    let baseline_view = can_view_document_row(&auth, &row, &assignment_set);
    let allowed = match document_row_capability_allowed(
        &state,
        &auth,
        &row,
        AccessCapability::View,
        baseline_view,
    )
    .await
    {
        Ok(allowed) => allowed,
        Err(response) => return response,
    };
    if !allowed {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    match sqlx::query(
        r#"SELECT ds.id, ds.document_id, ds.shared_with_provider_id, ds.shared_with_user_id,
                  ds.shared_by, ds.channel, ds.message, ds.requires_confirmation, ds.confirmed,
                  ds.confirmed_at, ds.shared_at, ds.revoked_at,
                  provider.name AS provider_name,
                  target_user.name AS target_user_name,
                  target_user.role AS target_user_role,
                  sharer.name AS shared_by_name
           FROM document_shares ds
           LEFT JOIN providers provider ON provider.id = ds.shared_with_provider_id
           LEFT JOIN users target_user ON target_user.id = ds.shared_with_user_id
           LEFT JOIN users sharer ON sharer.id = ds.shared_by
           WHERE ds.document_id = $1
           ORDER BY ds.shared_at DESC"#,
    )
    .bind(id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            // The concierge reads who received the document and whether it was
            // confirmed, not the covering text written for the recipient.
            let hides_message = auth.role == Role::Concierge;
            let items: Vec<_> = rows
                .iter()
                .map(document_share_json)
                .map(|mut item| {
                    if hides_message {
                        item["message"] = serde_json::Value::Null;
                    }
                    item
                })
                .collect();
            Json(items).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, document_id = %id, "list document shares");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load shares")
        }
    }
}

pub(super) async fn create_bulk_document_shares(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<BulkCreateShareRequest>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::DocumentsManage) {
        return resp;
    }

    if body.document_ids.is_empty() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Provide at least one document to share",
        );
    }
    if body.document_ids.len() > 50 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Bulk share supports up to 50 documents per request",
        );
    }
    if let Err(resp) =
        validate_share_target_count(body.shared_with_provider_id, body.shared_with_user_id)
    {
        return resp;
    }

    let channel = match normalize_share_channel(body.channel.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let requires_confirmation = body.requires_confirmation.unwrap_or(false);
    let share_message = match normalize_document_share_message(
        body.shared_with_provider_id,
        body.message.as_deref(),
    ) {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let mut unique_document_ids = Vec::new();
    let mut seen = HashSet::new();
    for document_id in body.document_ids {
        if seen.insert(document_id) {
            unique_document_ids.push(document_id);
        }
    }

    let assignment_set = match load_assignment_set(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let mut contexts = Vec::with_capacity(unique_document_ids.len());
    for document_id in unique_document_ids.iter().copied() {
        let row = match fetch_document_row(&state, document_id, auth.user_id).await {
            Ok(Some(row)) => row,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Document not found"),
            Err(resp) => return resp,
        };
        let baseline_view = can_view_document_row(&auth, &row, &assignment_set);
        let can_view = match document_row_capability_allowed(
            &state,
            &auth,
            &row,
            AccessCapability::View,
            baseline_view,
        )
        .await
        {
            Ok(allowed) => allowed,
            Err(response) => return response,
        };
        let can_edit = match document_row_capability_allowed(
            &state,
            &auth,
            &row,
            AccessCapability::Edit,
            baseline_view,
        )
        .await
        {
            Ok(allowed) => allowed,
            Err(response) => return response,
        };
        if !can_view || !can_edit {
            return err(StatusCode::FORBIDDEN, "Insufficient permissions");
        }
        let context = match shareable_document_context_from_row(&row) {
            Ok(value) => value,
            Err(resp) => return resp,
        };
        if let Err(resp) = validate_document_share_target(
            &state,
            &context,
            body.shared_with_provider_id,
            body.shared_with_user_id,
            &channel,
        )
        .await
        {
            return resp;
        }
        contexts.push(context);
    }

    let mut share_ids = Vec::with_capacity(contexts.len());
    for context in &contexts {
        let share_id = match insert_document_share(
            &state,
            DocumentShareInsert {
                document_id: context.document_id,
                auth_user_id: auth.user_id,
                shared_with_provider_id: body.shared_with_provider_id,
                shared_with_user_id: body.shared_with_user_id,
                channel: &channel,
                requires_confirmation,
                message: share_message.as_deref(),
            },
        )
        .await
        {
            Ok(value) => value,
            Err(resp) => return resp,
        };
        share_ids.push(share_id);
    }

    state.audit_sender.try_send(audit::domain_event(
        "bulk_share_documents",
        Some(auth.user_id),
        "document",
        Some(
            contexts
                .first()
                .map(|context| context.document_id)
                .unwrap_or_else(Uuid::nil),
        ),
        json!({
            "document_ids": contexts.iter().map(|context| context.document_id).collect::<Vec<_>>(),
            "share_ids": share_ids,
            "shared_with_provider_id": body.shared_with_provider_id,
            "shared_with_user_id": body.shared_with_user_id,
            "channel": channel,
            "message": share_message,
            "requires_confirmation": requires_confirmation,
        }),
    ));

    Json(json!({
        "ok": true,
        "document_count": contexts.len(),
        "share_count": share_ids.len(),
        "document_ids": contexts.into_iter().map(|context| context.document_id).collect::<Vec<_>>(),
        "share_ids": share_ids,
    }))
    .into_response()
}

pub(super) async fn create_document_share(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<CreateShareRequest>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::DocumentsManage) {
        return resp;
    }

    if let Err(resp) =
        validate_share_target_count(body.shared_with_provider_id, body.shared_with_user_id)
    {
        return resp;
    }

    let channel = match normalize_share_channel(body.channel.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let requires_confirmation = body.requires_confirmation.unwrap_or(false);
    let share_message = match normalize_document_share_message(
        body.shared_with_provider_id,
        body.message.as_deref(),
    ) {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let (assignment_set, row) = match tokio::try_join!(
        load_assignment_set(&state, &auth),
        fetch_document_row(&state, id, auth.user_id),
    ) {
        Ok((assignment_set, Some(row))) => (assignment_set, row),
        Ok((_, None)) => return err(StatusCode::NOT_FOUND, "Document not found"),
        Err(resp) => return resp,
    };
    let baseline_view = can_view_document_row(&auth, &row, &assignment_set);
    let can_view = match document_row_capability_allowed(
        &state,
        &auth,
        &row,
        AccessCapability::View,
        baseline_view,
    )
    .await
    {
        Ok(allowed) => allowed,
        Err(response) => return response,
    };
    let can_edit = match document_row_capability_allowed(
        &state,
        &auth,
        &row,
        AccessCapability::Edit,
        baseline_view,
    )
    .await
    {
        Ok(allowed) => allowed,
        Err(response) => return response,
    };
    if !can_view || !can_edit {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let document = match shareable_document_context_from_row(&row) {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    if let Err(resp) = validate_document_share_target(
        &state,
        &document,
        body.shared_with_provider_id,
        body.shared_with_user_id,
        &channel,
    )
    .await
    {
        return resp;
    }

    let share_id = match insert_document_share(
        &state,
        DocumentShareInsert {
            document_id: id,
            auth_user_id: auth.user_id,
            shared_with_provider_id: body.shared_with_provider_id,
            shared_with_user_id: body.shared_with_user_id,
            channel: &channel,
            requires_confirmation,
            message: share_message.as_deref(),
        },
    )
    .await
    {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    state.audit_sender.try_send(audit::domain_event(
        "share_document",
        Some(auth.user_id),
        "document",
        Some(id),
        json!({
            "share_id": share_id,
            "shared_with_provider_id": body.shared_with_provider_id,
            "shared_with_user_id": body.shared_with_user_id,
            "channel": channel,
            "message": share_message,
            "requires_confirmation": requires_confirmation,
        }),
    ));

    Json(json!({ "ok": true, "id": share_id })).into_response()
}

pub(super) async fn revoke_document_share(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((id, share_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::DocumentsManage) {
        return resp;
    }

    let (assignment_set, row) = match tokio::try_join!(
        load_assignment_set(&state, &auth),
        fetch_document_row(&state, id, auth.user_id),
    ) {
        Ok((assignment_set, Some(row))) => (assignment_set, row),
        Ok((_, None)) => return err(StatusCode::NOT_FOUND, "Document not found"),
        Err(resp) => return resp,
    };
    let baseline_view = can_view_document_row(&auth, &row, &assignment_set);
    let can_view = match document_row_capability_allowed(
        &state,
        &auth,
        &row,
        AccessCapability::View,
        baseline_view,
    )
    .await
    {
        Ok(allowed) => allowed,
        Err(response) => return response,
    };
    let can_edit = match document_row_capability_allowed(
        &state,
        &auth,
        &row,
        AccessCapability::Edit,
        baseline_view,
    )
    .await
    {
        Ok(allowed) => allowed,
        Err(response) => return response,
    };
    if !can_view || !can_edit {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let result = match sqlx::query(
        r#"UPDATE document_shares
           SET revoked_at = now()
           WHERE id = $1 AND document_id = $2 AND revoked_at IS NULL"#,
    )
    .bind(share_id)
    .bind(id)
    .execute(&state.db)
    .await
    {
        Ok(result) => result,
        Err(e) => {
            tracing::error!(error = %e, document_id = %id, share_id = %share_id, "revoke share");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to revoke share");
        }
    };
    if result.rows_affected() == 0 {
        return err(StatusCode::NOT_FOUND, "Share not found");
    }

    state.audit_sender.try_send(audit::domain_event(
        "revoke_document_share",
        Some(auth.user_id),
        "document",
        Some(id),
        json!({ "share_id": share_id }),
    ));

    Json(json!({ "ok": true })).into_response()
}

pub(super) async fn confirm_document_share(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((id, share_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    let share = match sqlx::query(
        r#"SELECT ds.shared_with_user_id, d.patient_id
           FROM document_shares ds
           JOIN documents d ON d.id = ds.document_id
           WHERE ds.id = $1 AND ds.document_id = $2 AND ds.revoked_at IS NULL"#,
    )
    .bind(share_id)
    .bind(id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Share not found"),
        Err(e) => {
            tracing::error!(error = %e, document_id = %id, share_id = %share_id, "load share");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load share");
        }
    };

    let shared_with_user_id: Option<Uuid> =
        share.try_get("shared_with_user_id").unwrap_or_default();
    let share_patient_id: Option<Uuid> = share.try_get("patient_id").unwrap_or_default();
    let is_recipient = shared_with_user_id == Some(auth.user_id);
    let can_confirm = is_recipient || matches!(auth.role, Role::Ceo | Role::PatientManager);
    if !can_confirm {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    if auth.role == Role::Patient {
        let Some(doc_patient_id) = share_patient_id else {
            return err(StatusCode::FORBIDDEN, "Insufficient permissions");
        };
        if auth
            .selected_patient_id
            .is_some_and(|selected| selected != doc_patient_id)
        {
            return err(StatusCode::FORBIDDEN, "Insufficient permissions");
        }
        let today = crate::app_time::today();
        match sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS(
                   SELECT 1
                   FROM patient_assignments pa
                   JOIN patients p ON p.id = pa.patient_id
                   WHERE pa.patient_id = $1
                     AND pa.user_id = $2
                     AND pa.revoked_at IS NULL
                     AND p.lifecycle_status = 'active'
                     AND p.is_active = true
                     AND NOT (pa.source = 'lead_guardian' AND p.birth_date IS NOT NULL
                              AND p.birth_date <= ($3::date - INTERVAL '18 years')::date)
               )"#,
        )
        .bind(doc_patient_id)
        .bind(auth.user_id)
        .bind(today)
        .fetch_one(&state.db)
        .await
        {
            Ok(true) => {}
            Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
            Err(e) => {
                tracing::error!(error = %e, document_id = %id, share_id = %share_id, "verify patient access for share confirmation");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to confirm share");
            }
        }
    }
    if !is_recipient {
        let assignments = match load_assignment_set(&state, &auth).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };
        match caller_can_view_document(&state, &auth, id, &assignments).await {
            Ok(true) => {}
            Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
            Err(resp) => return resp,
        }
    }

    match sqlx::query(
        r#"UPDATE document_shares
           SET confirmed = true, confirmed_at = COALESCE(confirmed_at, now())
           WHERE id = $1 AND document_id = $2 AND revoked_at IS NULL"#,
    )
    .bind(share_id)
    .bind(id)
    .execute(&state.db)
    .await
    {
        Ok(_) => {
            state.audit_sender.try_send(audit::domain_event(
                "confirm_document_share",
                Some(auth.user_id),
                "document",
                Some(id),
                json!({ "share_id": share_id }),
            ));
            crate::realtime::publish_document_event(
                &state,
                Some(auth.user_id),
                "document.confirmed",
                id,
                json!({
                    "share_id": share_id,
                }),
            )
            .await;
            Json(json!({ "ok": true })).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, document_id = %id, share_id = %share_id, "confirm share");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to confirm share")
        }
    }
}
