use super::*;

pub(super) async fn list_concierge_services<D: ConciergeServicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListConciergeServicesQuery>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ServicesView) {
        return e;
    }

    if let Some(ref value) = query.service_kind
        && !is_valid_service_kind(value)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid service_kind");
    }
    if let Some(ref value) = query.status
        && !is_valid_service_status(value)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }
    if let Some(ref value) = query.billing_status
        && !is_valid_billing_status(value)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid billing_status");
    }

    let mine_only = query.mine_only.unwrap_or(false);
    let search_pattern = format!("%{}%", query.search.unwrap_or_default());
    let effective_assignee = if mine_only && matches!(auth.role, Role::Concierge | Role::Billing) {
        Some(auth.user_id)
    } else {
        query.assigned_concierge_id
    };

    let redact_medical = !auth.role.can_see_medical_data();
    let role_scope_mode: &str =
        if auth.role.has_full_access() || matches!(auth.role, Role::CeoAssistant | Role::Billing) {
            "all"
        } else if auth.role == Role::Concierge {
            "concierge"
        } else if access::requires_patient_assignment(auth.role) {
            "assigned"
        } else {
            "none"
        };
    let role_db_name = access::role_db_name(auth.role).unwrap_or_default();

    let sql = format!(
        r#"{SERVICE_ROW_SELECT}
           WHERE ($1::text = '%%'
                  OR de_normalize(concat_ws(' ',
                       CASE
                           WHEN $11::bool AND (
                               (cs.appointment_id IS NOT NULL AND COALESCE(a.appointment_type, '') <> 'non_medical'
                                AND NOT ($15::bool AND a.appointment_type = 'medical'))
                               OR (cs.provider_id IS NOT NULL AND COALESCE(pr.provider_type, '') <> 'non_medical')
                           ) THEN ''
                           ELSE COALESCE(cs.title, '')
                       END,
                       CASE
                           WHEN $11::bool AND cs.provider_id IS NOT NULL AND COALESCE(pr.provider_type, '') <> 'non_medical' THEN ''
                           ELSE concat_ws(' ',
                               cs.booking_reference, cs.vendor_name, cs.vendor_contact,
                               pr.name, sc.service_name,
                               ptn.code, ptn.name_de, ptn.name_ru
                           )
                       END,
                       CASE
                           WHEN $11::bool AND (
                               (cs.appointment_id IS NOT NULL AND COALESCE(a.appointment_type, '') <> 'non_medical')
                               OR (cs.provider_id IS NOT NULL AND COALESCE(pr.provider_type, '') <> 'non_medical')
                           ) THEN ''
                           ELSE concat_ws(' ',
                               cs.service_notes, cs.patient_request_note, cs.patient_visible_note
                           )
                       END,
                       cs.billing_notes,
                       CASE
                           WHEN $11::bool AND cs.appointment_id IS NOT NULL AND COALESCE(a.appointment_type, '') <> 'non_medical'
                                AND NOT ($15::bool AND a.appointment_type = 'medical') THEN ''
                           ELSE COALESCE(a.title, '')
                       END,
                       u.name,
                       p.first_name, p.last_name, p.patient_id
                     )) LIKE de_normalize($1))
             AND ($2::uuid IS NULL OR cs.patient_id = $2)
             AND ($3::uuid IS NULL OR cs.appointment_id = $3)
             AND (
                 $4::uuid IS NULL
                 OR (
                     cs.provider_id = $4
                     AND (NOT $11::bool OR COALESCE(pr.provider_type, '') = 'non_medical')
                 )
             )
             AND ($5::uuid IS NULL OR cs.assigned_concierge_id = $5)
             AND ($6::text IS NULL OR cs.service_kind = $6)
             AND ($7::text IS NULL OR cs.status = $7)
             AND ($8::text IS NULL OR cs.billing_status = $8)
             AND (
                $9::uuid IS NULL
                OR (
                    (NOT $11::bool OR cs.provider_id IS NULL OR COALESCE(pr.provider_type, '') = 'non_medical')
                    AND EXISTS (
                        WITH RECURSIVE selected_taxonomy AS (
                            SELECT n.id
                            FROM provider_taxonomy_nodes n
                            WHERE n.id = $9

                            UNION ALL

                            SELECT child.id
                            FROM provider_taxonomy_nodes child
                            JOIN selected_taxonomy parent
                              ON child.parent_id = parent.id
                        )
                        SELECT 1
                        FROM selected_taxonomy st
                        WHERE st.id = cs.taxonomy_node_id
                    )
                )
             )
             AND ($10::uuid IS NULL OR COALESCE(cs.order_id, a.order_id) = $10)
             -- Apply role scope BEFORE LIMIT 200 so assigned patients' services
             -- are never truncated by newer services of other patients.
             AND (
                 $12::text = 'all'
                 OR ($12::text = 'concierge' AND (
                     cs.assigned_concierge_id = $13
                     OR EXISTS (
                         SELECT 1 FROM patient_assignments pa
                         WHERE pa.patient_id = cs.patient_id
                           AND pa.user_id = $13
                           AND pa.revoked_at IS NULL
                     )
                 ))
                 OR ($12::text = 'assigned' AND EXISTS (
                     SELECT 1 FROM patient_assignments pa
                     WHERE pa.patient_id = cs.patient_id
                       AND pa.user_id = $13
                       AND pa.revoked_at IS NULL
                 ))
             )
             AND (
                 $14::text = 'ceo'
                 OR NOT EXISTS (
                     SELECT 1 FROM staff_user_access_rules rar
                     WHERE rar.user_id = $13
                       AND rar.granted_for_role = $14
                       AND rar.resource_type = 'patient'
                       AND rar.capability = 'view'
                       AND rar.effect = 'deny'
                       AND rar.revoked_at IS NULL
                       AND rar.valid_from <= now()
                       AND (rar.valid_until IS NULL OR rar.valid_until > now())
                       AND (rar.scope_type = 'all' OR (rar.scope_type = 'record' AND rar.resource_id = cs.patient_id))
                 )
             )
           ORDER BY COALESCE(cs.starts_at, cs.created_at) DESC, cs.created_at DESC
           LIMIT 200"#
    );
    let rows = match sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(search_pattern)
        .bind(query.patient_id)
        .bind(query.appointment_id)
        .bind(query.provider_id)
        .bind(effective_assignee)
        .bind(query.service_kind)
        .bind(query.status)
        .bind(query.billing_status)
        .bind(query.taxonomy_node_id)
        .bind(query.order_id)
        .bind(redact_medical)
        .bind(role_scope_mode)
        .bind(auth.user_id)
        .bind(role_db_name)
        .bind(reads_medical_appointment_service_names(
            auth.role,
            Some("medical"),
        ))
        .fetch_all(&state.db)
        .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, "list concierge services");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let patient_id: Uuid = match row.try_get("patient_id") {
            Ok(value) => value,
            Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
        };
        let assigned_concierge_id = row
            .try_get::<Option<Uuid>, _>("assigned_concierge_id")
            .unwrap_or_default();
        match can_read_service(&state, &auth, patient_id, assigned_concierge_id, &deps).await {
            Ok(true) => items.push(build_service_json_for_actor(&row, &auth)),
            Ok(false) => {}
            Err(resp) => return resp,
        }
    }

    Json(items).into_response()
}

pub(super) async fn get_concierge_service<D: ConciergeServicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ServicesView) {
        return e;
    }

    match load_service_row(&state, service_id).await {
        Ok(Some(row)) => {
            let patient_id: Uuid = match row.try_get("patient_id") {
                Ok(value) => value,
                Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
            };
            let assigned_concierge_id = row
                .try_get::<Option<Uuid>, _>("assigned_concierge_id")
                .unwrap_or_default();
            match can_read_service(&state, &auth, patient_id, assigned_concierge_id, &deps).await {
                Ok(true) => Json(build_service_json_for_actor(&row, &auth)).into_response(),
                Ok(false) => err(StatusCode::FORBIDDEN, "Insufficient permissions"),
                Err(resp) => resp,
            }
        }
        Ok(None) => err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(resp) => resp,
    }
}

pub(super) async fn delete_concierge_service<D: ConciergeServicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
    Json(body): Json<DeleteConciergeServiceRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::ServicesEdit) {
        return response;
    }

    let expected_updated_at = match chrono::DateTime::parse_from_rfc3339(&body.expected_updated_at)
    {
        Ok(value) => value.with_timezone(&chrono::Utc),
        Err(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "expected_updated_at must be an RFC3339 timestamp",
            );
        }
    };

    let existing = match load_service_row(&state, service_id).await {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Concierge service not found"),
        Err(response) => return response,
    };
    let patient_id = match existing.try_get::<Uuid, _>("patient_id") {
        Ok(value) => value,
        Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
    };
    let assigned_concierge_id = existing
        .try_get::<Option<Uuid>, _>("assigned_concierge_id")
        .unwrap_or_default();
    match can_access_service(&state, &auth, patient_id, assigned_concierge_id, &deps).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }

    let billing_status = existing
        .try_get::<String, _>("billing_status")
        .unwrap_or_else(|_| "draft".to_string());
    if !matches!(billing_status.as_str(), "draft" | "waived") {
        return err(
            StatusCode::CONFLICT,
            "Concierge service with financial activity cannot be deleted",
        );
    }

    let has_expenses = match sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS (
               SELECT 1
               FROM concierge_expense_submissions e
               WHERE e.concierge_service_id = $1
                  OR e.task_id IN (SELECT t.id FROM tasks t WHERE t.concierge_service_id = $1)
           )"#,
    )
    .bind(service_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, service_id = %service_id, "check concierge service expenses before delete");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if has_expenses {
        return err(
            StatusCode::CONFLICT,
            "Concierge service with expense history cannot be deleted",
        );
    }
    let has_history = match sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS (
                   SELECT 1 FROM concierge_service_key_events ke
                   WHERE ke.concierge_service_id = $1
                      OR ke.task_id IN (SELECT t.id FROM tasks t WHERE t.concierge_service_id = $1)
               )
               OR EXISTS (
                   SELECT 1 FROM concierge_service_partner_interactions pi
                   WHERE pi.concierge_service_id = $1
                      OR pi.task_id IN (SELECT t.id FROM tasks t WHERE t.concierge_service_id = $1)
               )"#,
    )
    .bind(service_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, service_id = %service_id, "check concierge service history before delete");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if has_history {
        return err(
            StatusCode::CONFLICT,
            "Concierge service with key custody or partner history cannot be deleted; cancel it instead",
        );
    }

    let result = match sqlx::query(
        r#"DELETE FROM concierge_services
           WHERE id = $1
             AND updated_at = $2"#,
    )
    .bind(service_id)
    .bind(expected_updated_at)
    .execute(&state.db)
    .await
    {
        Ok(result) => result,
        Err(sqlx::Error::Database(error)) if error.code().as_deref() == Some("23503") => {
            return err(
                StatusCode::CONFLICT,
                "Concierge service has related financial records and cannot be deleted",
            );
        }
        Err(error) => {
            tracing::error!(error = %error, service_id = %service_id, "delete concierge service");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if result.rows_affected() == 0 {
        return err(
            StatusCode::CONFLICT,
            "Concierge service changed since it was opened. Refresh and try again",
        );
    }

    state.audit_sender.try_send(audit::domain_event(
        "delete_concierge_service",
        Some(auth.user_id),
        "concierge_service",
        Some(service_id),
        serde_json::json!({
            "patient_id": patient_id,
            "assigned_concierge_id": assigned_concierge_id,
        }),
    ));
    realtime::publish_deleted_concierge_service_event(
        &state,
        Some(auth.user_id),
        service_id,
        patient_id,
        assigned_concierge_id,
        serde_json::json!({
            "patient_id": patient_id,
            "assigned_concierge_id": assigned_concierge_id,
        }),
    )
    .await;

    StatusCode::NO_CONTENT.into_response()
}

pub(super) async fn create_concierge_service<D: ConciergeServicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CreateConciergeServiceRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::ServicesEdit) {
        return e;
    }

    if body.title.trim().is_empty() || body.title.len() > 255 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Service title is required (max 255)",
        );
    }
    if let Some(resp) = overlong_service_text(&[
        (
            "booking_reference",
            body.booking_reference.as_deref(),
            None,
            BOOKING_REFERENCE_MAX_CHARS,
        ),
        (
            "vendor_name",
            body.vendor_name.as_deref(),
            None,
            VENDOR_TEXT_MAX_CHARS,
        ),
        (
            "vendor_contact",
            body.vendor_contact.as_deref(),
            None,
            VENDOR_TEXT_MAX_CHARS,
        ),
        (
            "service_notes",
            body.service_notes.as_deref(),
            None,
            SERVICE_NOTE_MAX_CHARS,
        ),
        (
            "patient_visible_note",
            body.patient_visible_note.as_deref(),
            None,
            NOTE_FOR_PATIENT_MAX_CHARS,
        ),
        (
            "billing_notes",
            body.billing_notes.as_deref(),
            None,
            BILLING_NOTE_MAX_CHARS,
        ),
    ]) {
        return resp;
    }

    let appointment_ctx = match body.appointment_id {
        Some(appointment_id) => {
            match load_non_medical_appointment_context(&state, appointment_id).await {
                Ok(Some(ctx)) => Some(ctx),
                Ok(None) => {
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "appointment_id must reference a non-medical appointment",
                    );
                }
                Err(resp) => return resp,
            }
        }
        None => None,
    };

    if let Some(ctx) = appointment_ctx.as_ref()
        && ctx.patient_id != body.patient_id
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "patient_id must match the selected appointment",
        );
    }

    if let Err(resp) = ensure_patient_access(&state, &auth, body.patient_id, &deps).await {
        return resp;
    }

    if let Some(order_id) = body.order_id {
        if body.appointment_id.is_some() {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "order_id cannot be combined with appointment_id: the appointment's order counts",
            );
        }
        if let Err(resp) = validate_service_order(&state, body.patient_id, order_id, &deps).await {
            return resp;
        }
    } else if let Some(appointment_order_id) = appointment_ctx.as_ref().and_then(|ctx| ctx.order_id)
    {
        match sqlx::query_scalar::<_, bool>("SELECT status = 'paused' FROM orders WHERE id = $1")
            .bind(appointment_order_id)
            .fetch_optional(&state.db)
            .await
        {
            Ok(Some(true)) => return deps.order_paused_for_new_work(),
            Ok(_) => {}
            Err(error) => {
                tracing::error!(%error, order_id = %appointment_order_id, "check the appointment order pause for a concierge service");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }

    let provider_service_pricing = match body.provider_service_id {
        Some(provider_service_id) => {
            match load_provider_service_pricing(&state, provider_service_id).await {
                Ok(Some(value)) => Some(value),
                Ok(None) => {
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "provider_service_id must reference an active non-medical provider service",
                    );
                }
                Err(resp) => return resp,
            }
        }
        None => None,
    };

    let provider_id = match (
        body.provider_id,
        provider_service_pricing
            .as_ref()
            .map(|service| service.provider_id),
        appointment_ctx.as_ref().and_then(|ctx| ctx.provider_id),
    ) {
        (Some(provider_id), Some(service_provider_id), _) if provider_id != service_provider_id => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "provider_service_id must belong to provider_id",
            );
        }
        (Some(provider_id), _, _) => {
            if let Err(resp) = validate_non_medical_provider(&state, provider_id).await {
                return resp;
            }
            if let Err(resp) = ensure_provider_accepts_new_work(&state, provider_id).await {
                return resp;
            }
            Some(provider_id)
        }
        (None, Some(service_provider_id), _) => Some(service_provider_id),
        (None, None, some_provider) => some_provider,
    };
    let taxonomy_node_id = match body.taxonomy_node_id {
        Some(taxonomy_node_id) => {
            if let Err(resp) = validate_non_medical_taxonomy_node(&state, taxonomy_node_id).await {
                return resp;
            }
            Some(taxonomy_node_id)
        }
        None => provider_service_pricing
            .as_ref()
            .and_then(|service| service.taxonomy_node_id)
            .or(
                match load_primary_provider_taxonomy_node_id(&state, provider_id).await {
                    Ok(value) => value,
                    Err(resp) => return resp,
                },
            ),
    };

    let assigned_concierge_id = match body.assigned_concierge_id {
        Some(user_id) => match load_active_concierge_role(&state, user_id).await {
            Ok(Some(_)) => Some(user_id),
            Ok(None) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "assigned_concierge_id must reference an active concierge",
                );
            }
            Err(resp) => return resp,
        },
        None if auth.role == Role::Concierge => Some(auth.user_id),
        None => match load_first_assigned_concierge_id(&state, body.patient_id).await {
            Ok(value) => value,
            Err(resp) => return resp,
        },
    };

    let billing_status = match body.billing_status.as_deref().map(str::trim) {
        None | Some("") | Some("draft") => "draft",
        Some("waived") => {
            if !matches!(auth.role, Role::Ceo | Role::PatientManager) {
                return err(
                    StatusCode::FORBIDDEN,
                    "Only CEO or PatientManager can create a non-billable concierge service",
                );
            }
            "waived"
        }
        Some(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "billing_status at creation must be 'draft' or 'waived'",
            );
        }
    };

    let service_kind = match body.service_kind {
        Some(value) => {
            if !is_valid_service_kind(&value) {
                return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid service_kind");
            }
            value
        }
        None => derive_service_kind(
            load_taxonomy_code(&state, taxonomy_node_id)
                .await
                .as_deref(),
            appointment_ctx
                .as_ref()
                .and_then(|ctx| ctx.category.as_deref()),
            &body.title,
        ),
    };

    let service_details = match body.details.as_ref() {
        Some(value) => {
            let details_kind = details::details_kind(
                &service_kind,
                load_taxonomy_code(&state, taxonomy_node_id)
                    .await
                    .as_deref(),
            );
            match checked_details(details_kind, value) {
                Ok(value) => value,
                Err(resp) => return resp,
            }
        }
        None => serde_json::json!({}),
    };

    let starts_at = match parse_optional_datetime(body.starts_at.as_deref()) {
        Ok(Some(value)) => Some(value),
        Ok(None) => appointment_ctx.as_ref().and_then(|ctx| ctx.starts_at),
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let ends_at = match parse_optional_datetime(body.ends_at.as_deref()) {
        Ok(Some(value)) => Some(value),
        Ok(None) => appointment_ctx.as_ref().and_then(|ctx| ctx.ends_at),
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };

    if let (Some(starts_at), Some(ends_at)) = (starts_at, ends_at)
        && ends_at <= starts_at
    {
        return crate::coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "concierge_service_period_inverted",
            "ends_at must be later than starts_at",
        );
    }

    let quantity = match normalize_positive_number(body.quantity, 1.0, "quantity") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let unit_price = match provider_service_pricing.as_ref() {
        Some(service) => match service.unit_price {
            Some(value) => Some(value),
            None => match normalize_optional_non_negative(body.unit_price, "unit_price") {
                Ok(value) => value,
                Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
            },
        },
        None => match normalize_optional_non_negative(body.unit_price, "unit_price") {
            Ok(value) => value,
            Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        },
    };
    let requested_cost_estimate =
        match normalize_optional_non_negative(body.cost_estimate, "cost_estimate") {
            Ok(value) => value,
            Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        };
    let actual_cost = match normalize_optional_non_negative(body.actual_cost, "actual_cost") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let cost_estimate = match (requested_cost_estimate, unit_price) {
        (Some(value), _) => Some(round_money(value)),
        (None, Some(value)) if provider_service_pricing.is_some() => {
            Some(round_money(quantity * value))
        }
        (None, _) => None,
    };

    let currency = body
        .currency
        .or_else(|| {
            provider_service_pricing
                .as_ref()
                .map(|service| service.currency.clone())
        })
        .unwrap_or_else(|| "EUR".to_string());
    if currency.trim().len() != 3 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "currency must be 3 letters",
        );
    }

    let effective_order_id = body
        .order_id
        .or_else(|| appointment_ctx.as_ref().and_then(|ctx| ctx.order_id));

    match sqlx::query(
        r#"INSERT INTO concierge_services (
                patient_id, appointment_id, provider_id, provider_service_id, assigned_concierge_id, service_kind, taxonomy_node_id,
                title, status, booking_reference, vendor_name, vendor_contact,
                starts_at, ends_at, cost_estimate, actual_cost, quantity, unit_price, currency,
                billing_status, service_notes, billing_notes, request_source, created_by,
                patient_visible_note, order_id, details
           ) VALUES (
                $1, $2, $3, $4, $5, $6, $7,
                $8, 'planned', $9, $10, $11,
                $12, $13, $14, $15, $16, $17, $18,
                $25, $19, $20, 'staff', $21,
                $22, $23, $24
           ) RETURNING id"#,
    )
    .bind(body.patient_id)
    .bind(body.appointment_id)
    .bind(provider_id)
    .bind(body.provider_service_id)
    .bind(assigned_concierge_id)
    .bind(service_kind.clone())
    .bind(taxonomy_node_id)
    .bind(body.title.trim())
    .bind(body.booking_reference)
    .bind(body.vendor_name)
    .bind(body.vendor_contact)
    .bind(starts_at)
    .bind(ends_at)
    .bind(cost_estimate)
    .bind(actual_cost)
    .bind(quantity)
    .bind(unit_price)
    .bind(currency.to_uppercase())
    .bind(body.service_notes)
    .bind(body.billing_notes)
    .bind(auth.user_id)
    .bind(normalize_optional_text(
        body.patient_visible_note.as_deref(),
    ))
    .bind(effective_order_id)
    .bind(service_details)
    .bind(billing_status)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => {
            let service_id: Uuid = match row.try_get("id") {
                Ok(value) => value,
                Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
            };
            ensure_and_notify_service_task(&state, service_id, auth.user_id).await;
            state.audit_sender.try_send(audit::domain_event(
                "create_concierge_service",
                Some(auth.user_id),
                "concierge_service",
                Some(service_id),
                serde_json::json!({
                    "appointment_id": body.appointment_id,
                    "order_id": body.order_id,
                    "patient_id": body.patient_id,
                    "provider_id": provider_id,
                    "provider_service_id": body.provider_service_id,
                    "assigned_concierge_id": assigned_concierge_id,
                    "billing_status": billing_status,
                }),
            ));

            realtime::publish_concierge_service_event(
                &state,
                Some(auth.user_id),
                "concierge_service.created",
                service_id,
                serde_json::json!({
                    "appointment_id": body.appointment_id,
                    "request_source": "staff",
                    "service_kind": service_kind,
                    "status": "planned",
                }),
            )
            .await;

            match load_service_row(&state, service_id).await {
                Ok(Some(service)) => {
                    notify_patient_of_new_service(&state, &service, auth.user_id).await;
                    (
                        StatusCode::CREATED,
                        Json(build_service_json_for_actor(&service, &auth)),
                    )
                        .into_response()
                }
                Ok(None) => err(StatusCode::NOT_FOUND, "Concierge service not found"),
                Err(resp) => resp,
            }
        }
        Err(e) => {
            tracing::error!(error = %e, "create concierge service");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

pub(super) fn conflict_with_code(code: &str, message: &str) -> axum::response::Response {
    (
        StatusCode::CONFLICT,
        Json(serde_json::json!({
            "error": "Conflict",
            "code": code,
            "message": message,
        })),
    )
        .into_response()
}
