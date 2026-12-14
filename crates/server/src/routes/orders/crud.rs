use super::*;

pub(crate) async fn ensure_created_order_state(
    state: &AppState,
    order_id: Uuid,
    actor_id: Uuid,
) -> Result<(), axum::response::Response> {
    let preparing: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM orders WHERE id=$1 AND intake_state='draft')",
    )
    .bind(order_id)
    .fetch_one(&state.db)
    .await
    .map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to initialize order",
        )
    })?;
    if preparing {
        return Ok(());
    }
    ensure_order_planning_preparation_state(state, order_id).await?;
    let source_lead_id = sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT source_lead_id FROM orders WHERE id = $1",
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, order_id = %order_id, "load created order source lead");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to initialize order",
        )
    })?
    .flatten();
    if let Some(source_lead_id) = source_lead_id {
        initialize_order_planning_from_lead(state, order_id, source_lead_id).await?;
    }
    ensure_order_execution_flow_state(state, order_id).await?;
    ensure_order_followup_flow_state(state, order_id).await?;
    crate::routes::debt_management::ensure_order_debt_management_state(state, order_id).await?;
    let patient_id =
        sqlx::query_scalar::<_, Option<Uuid>>("SELECT patient_id FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_optional(&state.db)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, order_id = %order_id, "load created order subject");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to initialize order",
                )
            })?
            .flatten();
    if patient_id.is_some() {
        crate::routes::workflow_checklists::ensure_default_order_workflow(
            state,
            order_id,
            Some(actor_id),
        )
        .await?;
    }
    Ok(())
}

pub(super) async fn initialize_order_planning_from_lead(
    state: &AppState,
    order_id: Uuid,
    lead_id: Uuid,
) -> Result<(), axum::response::Response> {
    sqlx::query(
        r#"UPDATE order_planning_preparation AS planning
           SET interpreter_required = source.requires_interpreter,
               interpreter_briefing_status = CASE
                   WHEN source.requires_interpreter THEN 'pending'
                   ELSE planning.interpreter_briefing_status
               END,
               non_medical_required = source.requires_non_medical
           FROM (
               SELECT
                   COALESCE(needs_interpreter, false)
                       OR COALESCE(services, ARRAY[]::text[])
                          && ARRAY['interpreter_support']::text[]
                       AS requires_interpreter,
                   COALESCE(services, ARRAY[]::text[])
                       && ARRAY[
                           'driver',
                           'concierge',
                           'concierge_support',
                           'medical-transport',
                           'medical_transport',
                           'air-ambulance',
                           'air_ambulance',
                           'business-aviation',
                           'business_aviation',
                           'document_translation',
                           'visa_support'
                       ]::text[]
                       AS requires_non_medical
               FROM leads
               WHERE id = $2
           ) AS source
           WHERE planning.order_id = $1
             AND planning.updated_at = planning.created_at"#,
    )
    .bind(order_id)
    .bind(lead_id)
    .execute(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, order_id = %order_id, lead_id = %lead_id, "initialize order planning from lead");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to initialize order",
        )
    })?;
    Ok(())
}

pub(crate) async fn carry_lead_needs_into_order_planning(
    state: &AppState,
    order_id: Uuid,
    lead_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"UPDATE order_planning_preparation AS planning
           SET interpreter_required = planning.interpreter_required OR source.requires_interpreter,
               interpreter_briefing_status = CASE
                   WHEN source.requires_interpreter
                        AND planning.interpreter_briefing_status = 'not_needed' THEN 'pending'
                   ELSE planning.interpreter_briefing_status
               END,
               non_medical_required = planning.non_medical_required OR source.requires_non_medical
           FROM (
               SELECT
                   COALESCE(needs_interpreter, false)
                       OR COALESCE(services, ARRAY[]::text[])
                          && ARRAY['interpreter_support']::text[]
                       AS requires_interpreter,
                   COALESCE(services, ARRAY[]::text[])
                       && ARRAY[
                           'driver',
                           'concierge',
                           'concierge_support',
                           'medical-transport',
                           'medical_transport',
                           'air-ambulance',
                           'air_ambulance',
                           'business-aviation',
                           'business_aviation',
                           'document_translation',
                           'visa_support'
                       ]::text[]
                       AS requires_non_medical
               FROM leads
               WHERE id = $2
           ) AS source
           WHERE planning.order_id = $1
             AND (source.requires_interpreter OR source.requires_non_medical)"#,
    )
    .bind(order_id)
    .bind(lead_id)
    .execute(&state.db)
    .await?;
    Ok(())
}

pub(super) async fn resolve_order_case(
    state: &AppState,
    case_id: Option<Uuid>,
    patient_id: Option<Uuid>,
    source_lead_id: Option<Uuid>,
) -> Result<Option<Uuid>, axum::response::Response> {
    if let Some(case_id) = case_id {
        let row = match sqlx::query(
            "SELECT patient_id, lead_id, source_lead_id FROM cases WHERE id = $1",
        )
        .bind(case_id)
        .fetch_optional(&state.db)
        .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, case_id = %case_id, "validate order case");
                return Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"));
            }
        };
        let Some(row) = row else {
            return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Case not found"));
        };
        let case_patient_id = row
            .try_get::<Option<Uuid>, _>("patient_id")
            .unwrap_or_default();
        let case_lead_id = row
            .try_get::<Option<Uuid>, _>("lead_id")
            .unwrap_or_default();
        let case_source_lead_id = row
            .try_get::<Option<Uuid>, _>("source_lead_id")
            .unwrap_or_default();
        let matches_patient = patient_id.is_some() && case_patient_id == patient_id;
        let matches_lead = source_lead_id.is_some()
            && (case_lead_id == source_lead_id || case_source_lead_id == source_lead_id);
        if !matches_patient && !matches_lead {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Case does not belong to the order subject",
            ));
        }
        return Ok(Some(case_id));
    }

    let Some(source_lead_id) = source_lead_id else {
        return Ok(None);
    };
    match sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM cases WHERE lead_id = $1 OR source_lead_id = $1",
    )
    .bind(source_lead_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(value) => Ok(value),
        Err(error) => {
            tracing::error!(error = %error, source_lead_id = %source_lead_id, "resolve lead case for order");
            Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"))
        }
    }
}

pub(super) async fn create_order(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CreateOrderRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEdit) {
        return e;
    }

    let CreateOrderRequest {
        patient_id,
        contract_id,
        needs_description,
        source_lead_id,
        case_id,
        date_from,
        date_to,
        prepayment_required,
        prepayment_amount,
        prepayment_due_at,
    } = body;
    let prepayment = match parse_create_order_prepayment(
        prepayment_required,
        prepayment_amount.as_deref(),
        prepayment_due_at.as_deref(),
    ) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    if prepayment.is_some() && !matches!(auth.role, Role::Ceo | Role::PatientManager) {
        return err(
            StatusCode::FORBIDDEN,
            "Only the CEO or a patient manager can require a prepayment",
        );
    }
    let date_from = match parse_optional_order_date(date_from.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let date_to = match parse_optional_order_date(date_to.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    if let Err(resp) = validate_order_date_range(date_from, date_to) {
        return resp;
    }
    if patient_id.is_none() && source_lead_id.is_none() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Order requires patient_id or source_lead_id",
        );
    }

    if let Some(source_lead_id) = source_lead_id {
        let existing = match sqlx::query(
            r#"SELECT id, order_number, patient_id, created_at
               FROM orders
               WHERE source_lead_id = $1"#,
        )
        .bind(source_lead_id)
        .fetch_optional(&state.db)
        .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, source_lead_id = %source_lead_id, "find source lead order");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        if let Some(row) = existing {
            let order_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
            match can_access_order_preparation(&state, &auth, order_id, None).await {
                Ok(true) => {}
                Ok(false) => {
                    return coded_err(
                        StatusCode::FORBIDDEN,
                        "lead_order_of_another_manager",
                        "Another manager prepares the order of this lead",
                    );
                }
                Err(resp) => return resp,
            }
            if let Err(resp) = ensure_created_order_state(&state, order_id, auth.user_id).await {
                return resp;
            }
            if let Err(resp) =
                initialize_order_planning_from_lead(&state, order_id, source_lead_id).await
            {
                return resp;
            }
            return (
                StatusCode::OK,
                Json(serde_json::json!({
                    "id": order_id,
                    "order_number": row.try_get::<String, _>("order_number").unwrap_or_default(),
                    "patient_id": row.try_get::<Option<Uuid>, _>("patient_id").unwrap_or_default(),
                    "lead_id": source_lead_id,
                    "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                    "idempotent_replay": true,
                })),
            )
                .into_response();
        }
    }

    if let Some(patient_id) = patient_id
        && let Err(resp) = ensure_patient_access(&state, &auth, patient_id).await
    {
        return resp;
    }
    if let Some(patient_id) = patient_id
        && let Err(resp) = crate::routes::patients::ensure_patient_processing_allows(
            &state,
            patient_id,
            "creating an order",
        )
        .await
    {
        return resp;
    }

    let lead_wizard_draft_allowed = if let Some(source_lead_id) = source_lead_id {
        let lead = match sqlx::query(
            "SELECT converted_patient_id, qualification_status FROM leads WHERE id = $1",
        )
        .bind(source_lead_id)
        .fetch_optional(&state.db)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => return err(StatusCode::NOT_FOUND, "Lead not found"),
            Err(error) => {
                tracing::error!(error = %error, source_lead_id = %source_lead_id, "validate source lead");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        let converted_patient_id = lead
            .try_get::<Option<Uuid>, _>("converted_patient_id")
            .unwrap_or_default();
        let qualification_status = lead
            .try_get::<String, _>("qualification_status")
            .unwrap_or_default();
        match patient_id {
            None if converted_patient_id.is_some() => {
                return err(
                    StatusCode::CONFLICT,
                    "Converted lead must use its patient context",
                );
            }
            Some(patient_id)
                if converted_patient_id != Some(patient_id)
                    || qualification_status != "converted" =>
            {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Source lead is not converted to this patient",
                );
            }
            _ => {}
        }
        patient_id.is_some()
    } else {
        false
    };

    if let Some(contract_id) = contract_id {
        let contract = match sqlx::query(
            "SELECT patient_id, lead_id, status FROM framework_contracts WHERE id = $1",
        )
        .bind(contract_id)
        .fetch_optional(&state.db)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Framework contract not found",
                );
            }
            Err(error) => {
                tracing::error!(error = %error, contract_id = %contract_id, "validate contract");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        if contract.try_get::<String, _>("status").unwrap_or_default() == "terminated" {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Framework contract was terminated; create a new contract",
            );
        }
        let contract_patient_id = contract
            .try_get::<Option<Uuid>, _>("patient_id")
            .unwrap_or_default();
        let contract_lead_id = contract
            .try_get::<Option<Uuid>, _>("lead_id")
            .unwrap_or_default();
        let belongs_to_subject = match patient_id {
            Some(patient_id) => contract_patient_id == Some(patient_id),
            None => {
                (source_lead_id.is_some() && contract_lead_id == source_lead_id)
                    || match can_reuse_patient_contract(
                        &state,
                        &auth,
                        source_lead_id,
                        contract_patient_id,
                    )
                    .await
                    {
                        Ok(allowed) => allowed,
                        Err(response) => return response,
                    }
            }
        };
        if !belongs_to_subject {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                if patient_id.is_some() {
                    "Framework contract does not belong to patient"
                } else {
                    "Framework contract does not belong to lead"
                },
            );
        }
    }

    if let Some(patient_id) = patient_id {
        let patient_recheck =
            match crate::routes::patients::load_patient_recheck_readiness(&state, patient_id).await
            {
                Ok(Some(readiness)) => readiness,
                Ok(None) => return err(StatusCode::NOT_FOUND, "Patient not found"),
                Err(resp) => return resp,
            };

        if !patient_recheck.can_create_order {
            if lead_wizard_draft_allowed {
                state.audit_sender.try_send(audit::domain_event(
                    "create_order_draft_before_recheck",
                    Some(auth.user_id),
                    "patient",
                    Some(patient_id),
                    serde_json::json!({
                        "source_lead_id": source_lead_id,
                        "blocking_reasons": patient_recheck.blocking_reasons.clone(),
                    }),
                ));
            } else {
                state.audit_sender.try_send(audit::domain_event(
                    "create_order_blocked_recheck",
                    Some(auth.user_id),
                    "patient",
                    Some(patient_id),
                    serde_json::json!({
                        "blocking_reasons": patient_recheck.blocking_reasons.clone(),
                        "recheck": patient_recheck.payload.clone(),
                    }),
                ));
                return patient_recheck_err(&patient_recheck);
            }
        }
    }

    let case_id = match resolve_order_case(&state, case_id, patient_id, source_lead_id).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let repeat_patient: Option<Uuid> = if let Some(lead_id) = source_lead_id {
        match sqlx::query_scalar(
            "SELECT repeat_patient_id FROM leads WHERE id=$1 AND converted_patient_id IS NULL",
        )
        .bind(lead_id)
        .fetch_optional(&state.db)
        .await
        {
            Ok(value) => value.flatten(),
            Err(_) => {
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load repeat intake",
                );
            }
        }
    } else {
        None
    };
    if let Some(patient_id) = repeat_patient
        && let Err(response) = ensure_patient_access(&state, &auth, patient_id).await
    {
        return response;
    }

    let contract_id = match (contract_id, patient_id.or(repeat_patient)) {
        (Some(id), _) => Some(id),
        (None, Some(owner_patient_id)) => {
            match sqlx::query_scalar::<_, Uuid>(
                r#"SELECT id
                   FROM framework_contracts
                   WHERE patient_id = $1
                     AND status = 'signed'
                   ORDER BY COALESCE(signed_at, created_at) DESC, created_at DESC
                   LIMIT 1"#,
            )
            .bind(owner_patient_id)
            .fetch_optional(&state.db)
            .await
            {
                Ok(value) => value,
                Err(error) => {
                    tracing::error!(error = %error, patient_id = %owner_patient_id, "resolve default framework contract");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            }
        }
        (None, None) => None,
    };

    let seq: i64 = match sqlx::query_scalar!("SELECT nextval('order_number_seq') AS \"v!\"")
        .fetch_one(&state.db)
        .await
    {
        Ok(v) => v,
        Err(e) => {
            tracing::error!(error = %e, "seq");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let num = gen_order_number(seq);

    match sqlx::query_as::<_, CreatedOrderRow>(
        r#"INSERT INTO orders (
               order_number,
               patient_id,
               contract_id,
               needs_description,
               source_lead_id,
               case_id,
               date_from,
               date_to,
               created_by, intake_state,
               prepayment_required, prepayment_amount, prepayment_due_at
           )
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
           ON CONFLICT (source_lead_id) WHERE source_lead_id IS NOT NULL DO NOTHING
           RETURNING id, order_number, created_at"#,
    )
    .bind(num)
    .bind(patient_id.or(repeat_patient))
    .bind(contract_id)
    .bind(needs_description)
    .bind(source_lead_id)
    .bind(case_id)
    .bind(date_from)
    .bind(date_to)
    .bind(auth.user_id)
    .bind(if repeat_patient.is_some() {
        "draft"
    } else {
        "legacy"
    })
    .bind(prepayment.is_some())
    .bind(prepayment.as_ref().map(|value| value.amount))
    .bind(prepayment.as_ref().and_then(|value| value.due_at))
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(r)) => {
            let order_number = r.order_number.clone();
            if let Err(resp) = ensure_created_order_state(&state, r.id, auth.user_id).await {
                return resp;
            }
            if let Some(source_lead_id) = source_lead_id
                && let Err(resp) =
                    initialize_order_planning_from_lead(&state, r.id, source_lead_id).await
            {
                return resp;
            }
            if let Some(source_lead_id) = source_lead_id
                && let Err(error) = crate::routes::lead_payer::sync_lead_order_payers(
                    &state.db,
                    source_lead_id,
                    auth.user_id,
                )
                .await
            {
                tracing::error!(%error, order_id = %r.id, "order payer from lead declaration");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
            if source_lead_id.is_none()
                && let Some(patient_id) = patient_id
                && let Err(error) = crate::routes::lead_payer::preset_patient_order_payer(
                    &state.db,
                    r.id,
                    patient_id,
                    auth.user_id,
                )
                .await
            {
                tracing::error!(%error, order_id = %r.id, "order payer from patient declaration");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
            state.audit_sender.try_send(audit::domain_event(
                "create_order",
                Some(auth.user_id),
                "order",
                Some(r.id),
                serde_json::json!({
                    "order_number": order_number.clone(),
                    "patient_id": patient_id,
                    "lead_id": source_lead_id,
                }),
            ));
            if let Err(resp) = crate::routes::workflow_lifecycle::record_event(
                &state,
                crate::routes::workflow_lifecycle::RecordEvent {
                    entity_type: "order",
                    entity_id: r.id,
                    from_stage: None,
                    to_stage: "discovery",
                    transition_kind: "created",
                    changed_by: Some(auth.user_id),
                    note: None,
                    metadata: serde_json::json!({
                        "order_number": order_number.clone(),
                        "patient_id": patient_id,
                        "lead_id": source_lead_id,
                    }),
                },
            )
            .await
            {
                return resp;
            }
            crate::realtime::publish_order_event(
                &state,
                Some(auth.user_id),
                "order.created",
                r.id,
                serde_json::json!({
                    "order_number": order_number.clone(),
                    "patient_id": patient_id,
                    "lead_id": source_lead_id,
                    "phase": "discovery",
                }),
            )
            .await;
            tracing::info!(by = %auth.user_id, order = %order_number, "Order created");
            (
                StatusCode::CREATED,
                Json(serde_json::json!({
                    "id": r.id,
                    "order_number": order_number,
                    "patient_id": patient_id,
                    "lead_id": source_lead_id,
                    "case_id": case_id,
                    "date_from": date_from.map(|value| value.to_string()),
                    "date_to": date_to.map(|value| value.to_string()),
                    "created_at": r.created_at,
                })),
            )
                .into_response()
        }
        Ok(None) => {
            let Some(source_lead_id) = source_lead_id else {
                tracing::error!("order insert returned no row without a source lead");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            };

            match sqlx::query_as::<_, CreatedOrderRow>(
                "SELECT id, order_number, created_at FROM orders WHERE source_lead_id = $1",
            )
            .bind(source_lead_id)
            .fetch_optional(&state.db)
            .await
            {
                Ok(Some(r)) => {
                    if let Err(resp) = ensure_created_order_state(&state, r.id, auth.user_id).await
                    {
                        return resp;
                    }
                    (
                        StatusCode::OK,
                        Json(serde_json::json!({
                            "id": r.id,
                            "order_number": r.order_number,
                            "patient_id": patient_id,
                            "lead_id": source_lead_id,
                            "created_at": r.created_at,
                            "idempotent_replay": true,
                        })),
                    )
                        .into_response()
                }
                Ok(None) => {
                    tracing::error!(source_lead_id = %source_lead_id, "conflicting source lead order not found");
                    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
                }
                Err(e) => {
                    tracing::error!(error = %e, source_lead_id = %source_lead_id, "load conflicting source lead order");
                    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
                }
            }
        }
        Err(e) => {
            tracing::error!(error = %e, "create order");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

pub(super) async fn update_order_commercial_basis(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<UpdateOrderCommercialBasisRequest>,
) -> axum::response::Response {
    if let Err(resp) = auth.require_capability(Capability::OrdersEdit) {
        return resp;
    }

    let order = match sqlx::query(
        r#"SELECT patient_id, source_lead_id, date_from, date_to,
                  total_estimated, order_service_total_gross(id) AS service_total,
                  prepayment_amount, signed_patient, signed_agency,
                  intake_state = 'draft' AND EXISTS (
                      SELECT 1 FROM leads l WHERE l.id = orders.source_lead_id
                      AND l.repeat_patient_id = orders.patient_id AND l.converted_patient_id IS NULL
                      AND l.failed_outcome_status = 'none'
                  ) AS repeat_draft
           FROM orders
           WHERE id = $1"#,
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "load order commercial subject");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let order_patient_id = order
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    let order_lead_id = order
        .try_get::<Option<Uuid>, _>("source_lead_id")
        .unwrap_or_default();
    let current_date_from = order
        .try_get::<Option<chrono::NaiveDate>, _>("date_from")
        .unwrap_or_default();
    let current_date_to = order
        .try_get::<Option<chrono::NaiveDate>, _>("date_to")
        .unwrap_or_default();
    let current_total_estimated = order
        .try_get::<Option<rust_decimal::Decimal>, _>("total_estimated")
        .unwrap_or_default();
    let service_total = order
        .try_get::<Option<rust_decimal::Decimal>, _>("service_total")
        .unwrap_or_default();
    let current_prepayment_amount = order
        .try_get::<Option<rust_decimal::Decimal>, _>("prepayment_amount")
        .unwrap_or_default();
    match can_access_order_preparation(&state, &auth, order_id, order_patient_id).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    if let Err(resp) = ensure_order_steps_open(&state, order_id).await {
        return resp;
    }

    if body.signed_patient == Some(true) && !order.get::<bool, _>("signed_patient") {
        return coded_err(
            StatusCode::CONFLICT,
            "order_signature_evidence_required",
            "The client's signature of the order is recorded only by its signed document: a qualified electronic signature or the scan of the signed copy",
        );
    }

    if order.get::<bool, _>("repeat_draft")
        && (body.signed_patient == Some(true) || body.signed_agency == Some(true))
    {
        let current_document = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM documents d WHERE d.order_id=$1
             AND d.generated_template_id='single_order' AND d.status='active' AND d.file_deleted_at IS NULL
             AND d.order_intake_context=repeat_order_document_context($1)
             AND NOT EXISTS(SELECT 1 FROM documents n WHERE n.replaces_document_id=d.id))")
            .bind(order_id).fetch_one(&state.db).await;
        match current_document {
            Ok(true) => {}
            Ok(false) => {
                return err(
                    StatusCode::CONFLICT,
                    "Generate the current order document before confirming its signatures",
                );
            }
            Err(_) => {
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to verify signed order version",
                );
            }
        }
    }

    if body.signed_agency == Some(true)
        && order_lead_id.is_some()
        && let Err(response) = crate::routes::lead_payer::check_order_agency_signature(
            &state.db,
            order_id,
            body.signed_patient,
        )
        .await
    {
        return response;
    }
    if body.signed_agency == Some(true) && !order.get::<bool, _>("signed_agency") {
        match sqlx::query_scalar::<_, bool>(
            crate::document_signatures::ORDER_COST_COVERAGE_PENDING_SQL,
        )
        .bind(order_id)
        .fetch_one(&state.db)
        .await
        {
            Ok(false) => {}
            Ok(true) => {
                return coded_err(
                    StatusCode::CONFLICT,
                    "order_agency_signature_waits_for_cost_coverage",
                    "GMED confirms the order only after the signed cost coverage declaration (Kostenübernahmeerklärung) is there",
                );
            }
            Err(error) => {
                tracing::error!(%error, %order_id, "check the order's cost coverage declaration");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to verify the cost coverage declaration",
                );
            }
        }
    }

    let total_estimated = match body.total_estimated.as_deref() {
        Some(raw) => match raw.trim().parse::<rust_decimal::Decimal>() {
            Ok(value) if value >= rust_decimal::Decimal::ZERO => Some(value),
            _ => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "total_estimated must be a non-negative decimal",
                );
            }
        },
        None => None,
    };
    let prepayment_amount = match body.prepayment_amount.as_deref() {
        Some(raw) => match raw.trim().parse::<rust_decimal::Decimal>() {
            Ok(value) if value >= rust_decimal::Decimal::ZERO => Some(value),
            _ => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "prepayment_amount must be a non-negative decimal",
                );
            }
        },
        None => None,
    };
    let prepayment_due_patch = match body.prepayment_due_at.as_deref() {
        None => None,
        Some("") => Some(None),
        Some(value) => match chrono::DateTime::parse_from_rfc3339(value) {
            Ok(date) => Some(Some(date.with_timezone(&chrono::Utc))),
            Err(_) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "prepayment_due_at must be an ISO date and time with timezone",
                );
            }
        },
    };
    let date_from_patch = match body.date_from.as_deref() {
        Some(value) => match parse_optional_order_date(Some(value)) {
            Ok(value) => Some(value),
            Err(resp) => return resp,
        },
        None => None,
    };
    let date_to_patch = match body.date_to.as_deref() {
        Some(value) => match parse_optional_order_date(Some(value)) {
            Ok(value) => Some(value),
            Err(resp) => return resp,
        },
        None => None,
    };
    let effective_date_from = date_from_patch.unwrap_or(current_date_from);
    let effective_date_to = date_to_patch.unwrap_or(current_date_to);
    if let Err(resp) = validate_order_date_range(effective_date_from, effective_date_to) {
        return resp;
    }
    let effective_total_estimated = service_total
        .or(total_estimated)
        .or(current_total_estimated);
    let effective_prepayment_amount = if body.prepayment_required == Some(false) {
        None
    } else {
        prepayment_amount.or(current_prepayment_amount)
    };
    let checks_prepayment =
        prepayment_amount.is_some() || (service_total.is_none() && total_estimated.is_some());
    if checks_prepayment
        && let (Some(amount), Some(total)) =
            (effective_prepayment_amount, effective_total_estimated)
        && amount > total
    {
        return prepayment_exceeds_total_err(Some(total));
    }

    if let Some(contract_id) = body.contract_id {
        let contract = match sqlx::query(
            "SELECT patient_id, lead_id, status FROM framework_contracts WHERE id = $1",
        )
        .bind(contract_id)
        .fetch_optional(&state.db)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Framework contract not found",
                );
            }
            Err(e) => {
                tracing::error!(error = %e, order_id = %order_id, contract_id = %contract_id, "validate order commercial contract");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        if contract.try_get::<String, _>("status").unwrap_or_default() == "terminated" {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Framework contract was terminated; create a new contract",
            );
        }
        let contract_patient_id = contract
            .try_get::<Option<Uuid>, _>("patient_id")
            .unwrap_or_default();
        let contract_lead_id = contract
            .try_get::<Option<Uuid>, _>("lead_id")
            .unwrap_or_default();
        let belongs_to_subject = match order_patient_id {
            Some(patient_id) => {
                contract_patient_id == Some(patient_id)
                    || (order.get::<bool, _>("repeat_draft")
                        && contract_patient_id.is_none()
                        && order_lead_id.is_some()
                        && contract_lead_id == order_lead_id)
            }
            None => {
                (order_lead_id.is_some() && contract_lead_id == order_lead_id)
                    || match can_reuse_patient_contract(
                        &state,
                        &auth,
                        order_lead_id,
                        contract_patient_id,
                    )
                    .await
                    {
                        Ok(allowed) => allowed,
                        Err(response) => return response,
                    }
            }
        };
        if !belongs_to_subject {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                if order_patient_id.is_some() {
                    "Framework contract does not belong to patient"
                } else {
                    "Framework contract does not belong to lead"
                },
            );
        }
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(error) => {
            tracing::error!(%error, %order_id, "begin order commercial basis update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update order commercial basis",
            );
        }
    };
    if body.contract_id.is_some()
        || body.signed_patient == Some(true)
        || body.signed_agency == Some(true)
    {
        match crate::routes::lead_representatives::contract_subject_details_missing(
            &mut transaction,
            order_lead_id,
            order_patient_id,
            Some(order_id),
        )
        .await
        {
            Ok(missing) if !missing.is_empty() => {
                return crate::routes::lead_representatives::contract_details_incomplete(&missing);
            }
            Ok(_) => {}
            Err(error) => {
                tracing::error!(%error, %order_id, "validate contracting representatives for commercial basis");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to check representatives",
                );
            }
        }
    }
    let terms_before = match client_terms::lock_before(&mut transaction, order_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => {
            tracing::error!(%error, %order_id, "lock order terms for commercial basis");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update order commercial basis",
            );
        }
    };

    let persisted_total_estimated = service_total.or(total_estimated);
    let updated = sqlx::query(
        r#"UPDATE orders
         SET total_estimated = COALESCE(order_service_total_gross(id), $2, total_estimated),
             contract_id = COALESCE($3, contract_id),
             signed_patient = COALESCE($4, signed_patient),
             signed_agency = COALESCE($5, signed_agency),
             prepayment_required = COALESCE($6, prepayment_required),
             prepayment_amount = CASE
                 WHEN $6 IS FALSE THEN NULL
                 ELSE COALESCE($7, prepayment_amount)
             END,
             prepayment_due_at = CASE WHEN $6 IS FALSE THEN NULL WHEN $13 THEN $14 ELSE prepayment_due_at END,
             needs_description = COALESCE($8, needs_description),
             date_from = CASE WHEN $9 THEN $10 ELSE date_from END,
             date_to = CASE WHEN $11 THEN $12 ELSE date_to END,
             signed_patient_at = CASE
                 WHEN $4 IS TRUE THEN COALESCE(signed_patient_at, now())
                 WHEN $4 IS FALSE THEN NULL
                 ELSE signed_patient_at
             END,
             signed_agency_at = CASE
                 WHEN $5 IS TRUE THEN COALESCE(signed_agency_at, now())
                 WHEN $5 IS FALSE THEN NULL
                 ELSE signed_agency_at
             END,
             signed_at = CASE
                 WHEN COALESCE($4, signed_patient) AND COALESCE($5, signed_agency)
                     THEN COALESCE(signed_at, now())
                 ELSE NULL
             END,
             updated_at = now()
         WHERE id = $1
           AND (
               NOT $15
               OR CASE
                   WHEN $6 IS FALSE THEN NULL
                   ELSE COALESCE($7, prepayment_amount)
               END IS NULL
               OR COALESCE(order_service_total_gross(id), $2, total_estimated) IS NULL
               OR CASE
                   WHEN $6 IS FALSE THEN NULL
                   ELSE COALESCE($7, prepayment_amount)
               END <= COALESCE(order_service_total_gross(id), $2, total_estimated)
           )
         RETURNING contract_id, total_estimated, signed_patient, signed_agency,
                   signed_patient_at, signed_agency_at, prepayment_required,
                   prepayment_amount, prepayment_due_at, signed_at,
                   date_from, date_to"#,
    )
    .bind(order_id)
    .bind(persisted_total_estimated)
    .bind(body.contract_id)
    .bind(body.signed_patient)
    .bind(body.signed_agency)
    .bind(body.prepayment_required)
    .bind(prepayment_amount)
    .bind(body.needs_description.as_deref())
    .bind(date_from_patch.is_some())
    .bind(date_from_patch.flatten())
    .bind(date_to_patch.is_some())
    .bind(date_to_patch.flatten())
    .bind(prepayment_due_patch.is_some())
    .bind(prepayment_due_patch.flatten())
    .bind(checks_prepayment)
    .fetch_optional(&mut *transaction)
    .await;
    let updated = match updated {
        Ok(Some(row)) => {
            match client_terms::settle(
                &mut transaction,
                order_id,
                &terms_before,
                body.confirm_signature_reset,
                Some(auth.user_id),
                "order_commercial_basis",
            )
            .await
            {
                Ok(change) => match transaction.commit().await {
                    Ok(()) => Ok(Some((row, change))),
                    Err(error) => Err(error),
                },
                Err(client_terms::TermsError::Refused(response)) => return response,
                Err(client_terms::TermsError::Database(error)) => Err(error),
            }
        }
        Ok(None) => Ok(None),
        Err(error) => Err(error),
    };
    match updated {
        Ok(Some((row, terms_change))) => {
            let signature_reset = terms_change.signature_reset();
            let contract_id = row
                .try_get::<Option<Uuid>, _>("contract_id")
                .unwrap_or_default();
            let total_estimated = row
                .try_get::<Option<rust_decimal::Decimal>, _>("total_estimated")
                .unwrap_or_default();
            let signed_patient =
                !signature_reset && row.try_get::<bool, _>("signed_patient").unwrap_or(false);
            let signed_agency =
                !signature_reset && row.try_get::<bool, _>("signed_agency").unwrap_or(false);
            let signed_patient_at = row
                .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("signed_patient_at")
                .unwrap_or_default()
                .filter(|_| !signature_reset);
            let signed_agency_at = row
                .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("signed_agency_at")
                .unwrap_or_default()
                .filter(|_| !signature_reset);
            let prepayment_required = row
                .try_get::<bool, _>("prepayment_required")
                .unwrap_or(false);
            let prepayment_amount = row
                .try_get::<Option<rust_decimal::Decimal>, _>("prepayment_amount")
                .unwrap_or_default();
            let signed_at = row
                .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("signed_at")
                .unwrap_or_default()
                .filter(|_| !signature_reset);
            let date_from = row
                .try_get::<Option<chrono::NaiveDate>, _>("date_from")
                .unwrap_or_default();
            let date_to = row
                .try_get::<Option<chrono::NaiveDate>, _>("date_to")
                .unwrap_or_default();
            state.audit_sender.try_send(audit::domain_event(
                "update_order_commercial_basis",
                Some(auth.user_id),
                "order",
                Some(order_id),
                serde_json::json!({
                    "contract_id": contract_id,
                    "total_estimated": total_estimated.map(|value| value.to_string()),
                    "signed_patient": signed_patient,
                    "signed_agency": signed_agency,
                    "prepayment_required": prepayment_required,
                    "prepayment_amount": prepayment_amount.map(|value| value.to_string()),
                    "prepayment_due_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("prepayment_due_at").unwrap_or_default(),
                    "date_from": date_from.map(|value| value.to_string()),
                    "date_to": date_to.map(|value| value.to_string()),
                }),
            ));
            if let Err(error) =
                crate::services::order_payment_tracking::sync_notifications(&state, Some(order_id))
                    .await
            {
                tracing::error!(%error, %order_id, "notify commercial payment deadline change");
            }
            crate::realtime::publish_order_event(
                &state,
                Some(auth.user_id),
                "order.updated",
                order_id,
                serde_json::json!({
                    "action": "update_order_commercial_basis",
                    "signature_reset": signature_reset,
                }),
            )
            .await;
            Json(serde_json::json!({
                "ok": true,
                "order_id": order_id,
                "patient_id": order_patient_id,
                "lead_id": order_lead_id,
                "contract_id": contract_id,
                "total_estimated": total_estimated.map(|value| value.to_string()),
                "signed_patient": signed_patient,
                "signed_agency": signed_agency,
                "signed_patient_at": signed_patient_at.map(|value| value.to_rfc3339()),
                "signed_agency_at": signed_agency_at.map(|value| value.to_rfc3339()),
                "signed_at": signed_at.map(|value| value.to_rfc3339()),
                "prepayment_required": prepayment_required,
                "prepayment_amount": prepayment_amount.map(|value| value.to_string()),
                    "prepayment_due_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("prepayment_due_at").unwrap_or_default(),
                "date_from": date_from.map(|value| value.to_string()),
                "date_to": date_to.map(|value| value.to_string()),
                "signature_reset": signature_reset,
            }))
            .into_response()
        }
        Ok(None) => prepayment_exceeds_total_err(effective_total_estimated),
        Err(e) => {
            tracing::error!(error = %e, order_id = %order_id, "update order commercial basis");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update order commercial basis",
            )
        }
    }
}
