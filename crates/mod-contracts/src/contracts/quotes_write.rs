use super::*;

pub(super) async fn create_quote<D: ContractsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<CreateQuoteRequest>,
    deps: D,
) -> axum::response::Response {
    if !can_manage_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let order_ctx = match load_order_access_context(&state, order_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(resp) => return resp,
    };

    let order_subject = match order_ctx.subject() {
        Ok(subject) => subject,
        Err(error) => {
            tracing::error!(?error, order_id = %order_id, "invalid quote order subject");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Order has invalid subject",
            );
        }
    };
    if let Err(resp) = ensure_subject_write_access(&state, &auth, order_subject, &deps).await {
        return resp;
    }

    let valid_until = match parse_optional_date(body.valid_until.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if quote_validity_passed(valid_until, gmed_doc_engine::app_time::today()) {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "quote_valid_until_past",
            "The quote validity date cannot be in the past",
        );
    }
    let internal_note =
        match gmed_mod_invoices::invoices::normalize_internal_note(body.internal_note.as_deref()) {
            Ok(value) => value,
            Err(_) => return gmed_mod_invoices::invoices::internal_note_too_long(),
        };

    create_order_quote(
        &state,
        auth.user_id,
        order_id,
        &order_ctx,
        QuoteCreation {
            valid_until,
            notes: body.notes,
            internal_note,
            requested_line_items: body.line_items,
            only_when_lines_changed: false,
        },
    )
    .await
}

pub async fn refresh_order_quote_for_document(
    state: &AppState,
    user_id: Uuid,
    order_id: Uuid,
) -> Result<(), axum::response::Response> {
    let Some(order_ctx) = load_order_access_context(state, order_id).await? else {
        return Err(err(StatusCode::NOT_FOUND, "Order not found"));
    };
    let response = create_order_quote(
        state,
        user_id,
        order_id,
        &order_ctx,
        QuoteCreation {
            valid_until: None,
            notes: None,
            internal_note: None,
            requested_line_items: None,
            only_when_lines_changed: true,
        },
    )
    .await;
    if response.status().is_success() {
        Ok(())
    } else {
        Err(response)
    }
}

pub(super) async fn create_order_quote(
    state: &AppState,
    user_id: Uuid,
    order_id: Uuid,
    order_ctx: &OrderAccessContext,
    request: QuoteCreation,
) -> axum::response::Response {
    let QuoteCreation {
        mut valid_until,
        mut notes,
        mut internal_note,
        requested_line_items,
        only_when_lines_changed,
    } = request;
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "begin quote create transaction");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create quote");
        }
    };
    match sqlx::query_scalar::<_, Uuid>("SELECT id FROM orders WHERE id = $1 FOR UPDATE")
        .bind(order_id)
        .fetch_optional(&mut *tx)
        .await
    {
        Ok(Some(_)) => {}
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => {
            tracing::error!(%error, %order_id, "lock order for quote creation");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to prepare quote");
        }
    }
    let intake = match sqlx::query_scalar::<_, Uuid>(
        "SELECT order_id FROM order_intakes WHERE order_id=$1 FOR UPDATE",
    )
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value.is_some(),
        Err(e) => {
            tracing::error!(%e,"lock order intake quote");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to prepare quote");
        }
    };
    let repeat_intake = match sqlx::query_scalar::<_, Uuid>(
        "SELECT o.id FROM orders o JOIN leads l ON l.id=o.source_lead_id
         WHERE o.id=$1 AND o.intake_state='draft' AND o.status='active'
           AND l.repeat_patient_id=o.patient_id AND l.converted_patient_id IS NULL
           AND l.failed_outcome_status='none' FOR UPDATE OF o",
    )
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value.is_some(),
        Err(_) => {
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to prepare repeat quote",
            );
        }
    };
    let lead_order = match sqlx::query_scalar::<_, Uuid>(
        "SELECT o.id FROM orders o JOIN leads l ON l.id=o.source_lead_id
         WHERE o.id=$1 AND l.converted_patient_id IS NULL",
    )
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(value) => value.is_some(),
        Err(error) => {
            tracing::error!(%error, %order_id, "load lead order for quote");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to prepare quote");
        }
    };
    let intake = intake || repeat_intake || lead_order;
    if let Err(error) = lock_open_order_quotes_tx(&mut tx, order_id).await {
        tracing::error!(%error, %order_id, "lock open order quotes");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to prepare quote");
    }
    let persisted_line_items =
        match load_order_quote_lines_tx(&mut tx, order_id, only_when_lines_changed).await {
            Ok(items) if !items.is_empty() => items,
            Ok(_) if only_when_lines_changed => return StatusCode::NO_CONTENT.into_response(),
            Ok(_) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "No order services available for quote",
                );
            }
            Err(error) => {
                tracing::error!(%error, %order_id, "load canonical order services for quote");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to prepare quote");
            }
        };
    if only_when_lines_changed {
        let latest = sqlx::query(
            r#"SELECT q.line_items, q.valid_until, q.notes, q.internal_note
               FROM quotes q
               WHERE q.order_id = $1 AND q.status <> 'superseded'
               ORDER BY q.created_at DESC, q.id DESC
               LIMIT 1"#,
        )
        .bind(order_id)
        .fetch_optional(&mut *tx)
        .await;
        match latest {
            Ok(Some(latest)) => {
                if latest
                    .try_get::<Value, _>("line_items")
                    .is_ok_and(|stored| quote_lines_match_persisted(&stored, &persisted_line_items))
                {
                    return StatusCode::NO_CONTENT.into_response();
                }
                valid_until = latest
                    .try_get::<Option<NaiveDate>, _>("valid_until")
                    .ok()
                    .flatten()
                    .filter(|date| {
                        !quote_validity_passed(Some(*date), gmed_doc_engine::app_time::today())
                    });
                notes = latest.try_get::<Option<String>, _>("notes").ok().flatten();
                internal_note = latest
                    .try_get::<Option<String>, _>("internal_note")
                    .ok()
                    .flatten();
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!(%error, %order_id, "load the order quote a document prints");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to prepare quote");
            }
        }
    } else if valid_until.is_none() && notes.is_none() && internal_note.is_none() {
        let latest = sqlx::query(
            r#"SELECT q.valid_until, q.notes, q.internal_note
               FROM quotes q
               WHERE q.order_id = $1 AND q.status <> 'superseded'
               ORDER BY q.created_at DESC, q.id DESC
               LIMIT 1"#,
        )
        .bind(order_id)
        .fetch_optional(&mut *tx)
        .await;
        match latest {
            Ok(Some(latest)) => {
                valid_until = latest
                    .try_get::<Option<NaiveDate>, _>("valid_until")
                    .ok()
                    .flatten()
                    .filter(|date| {
                        !quote_validity_passed(Some(*date), gmed_doc_engine::app_time::today())
                    });
                notes = latest.try_get::<Option<String>, _>("notes").ok().flatten();
                internal_note = latest
                    .try_get::<Option<String>, _>("internal_note")
                    .ok()
                    .flatten();
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!(%error, %order_id, "load the remarks of the replaced quote");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to prepare quote");
            }
        }
    }
    if let Some(items) = requested_line_items
        .as_ref()
        .filter(|items| !items.is_empty())
    {
        let requested = match normalize_custom_line_items(items) {
            Ok(items) => items,
            Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        };
        let compare_tax_profiles = requested.iter().any(|item| item.tax_profile_id.is_some());
        if normalized_quote_line_signatures(&requested, compare_tax_profiles)
            != normalized_quote_line_signatures(&persisted_line_items, compare_tax_profiles)
        {
            return coded_err(
                StatusCode::CONFLICT,
                "quote_outdated",
                "Quote lines do not match the current order services",
            );
        }
    };
    let line_items = persisted_line_items;

    let replay = sqlx::query_scalar::<_,Value>("SELECT to_jsonb(q) FROM quotes q WHERE order_id=$1 AND line_items=$2
        AND valid_until IS NOT DISTINCT FROM $3 AND notes IS NOT DISTINCT FROM $4
        AND q.id=(SELECT latest.id FROM quotes latest WHERE latest.order_id=$1 AND latest.status<>'superseded' ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
        AND status NOT IN ('rejected','expired','superseded')
        AND ($5 OR (q.status='draft' AND q.internal_note IS NOT DISTINCT FROM $6
                    AND NOT EXISTS (SELECT 1 FROM invoices i WHERE i.quote_id=q.id)))
        ORDER BY created_at DESC,id DESC LIMIT 1")
        .bind(order_id).bind(serde_json::to_value(&line_items).unwrap_or_default()).bind(valid_until).bind(&notes)
        .bind(intake).bind(&internal_note)
        .fetch_optional(&mut *tx).await;
    match replay {
        Ok(Some(value)) => return Json(value).into_response(),
        Ok(None) => {}
        Err(e) => {
            tracing::error!(%e,"find prepared quote");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to prepare quote");
        }
    }

    match sqlx::query(
        r#"SELECT to_jsonb(q) AS quote, q.status, q.line_items
           FROM quotes q
           WHERE q.order_id = $1 AND q.status <> 'superseded'
           ORDER BY q.created_at DESC, q.id DESC
           LIMIT 1"#,
    )
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(current))
            if current
                .try_get::<String, _>("status")
                .is_ok_and(|status| status == "accepted")
                && current
                    .try_get::<Value, _>("line_items")
                    .is_ok_and(|stored| quote_lines_match_persisted(&stored, &line_items)) =>
        {
            return match current.try_get::<Value, _>("quote") {
                Ok(value) => Json(value).into_response(),
                Err(error) => {
                    tracing::error!(%error, %order_id, "read accepted quote");
                    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to prepare quote")
                }
            };
        }
        Ok(_) => {}
        Err(error) => {
            tracing::error!(%error, %order_id, "find accepted quote");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to prepare quote");
        }
    }

    let totals = compute_quote_totals(&line_items);
    let (carried_paid_amount, carried_paid_at): (Decimal, Option<DateTime<Utc>>) =
        (Decimal::ZERO, None);
    let seq: i64 = match sqlx::query_scalar("SELECT nextval('quote_number_seq')")
        .fetch_one(&mut *tx)
        .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, "quote sequence");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create quote");
        }
    };

    let quote_number = gen_quote_number(seq);
    let line_items_value = match serde_json::to_value(&line_items) {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, "serialize quote line items");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create quote");
        }
    };

    let row = match sqlx::query(
        r#"INSERT INTO quotes (
                order_id, quote_number, total_net, total_vat, total_gross,
                valid_until, paid_amount, paid_at, line_items, notes, created_by,
                internal_note
           ) VALUES (
                $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12
           )
           RETURNING id, created_at, updated_at"#,
    )
    .bind(order_id)
    .bind(quote_number.clone())
    .bind(totals.total_net)
    .bind(totals.total_vat)
    .bind(totals.total_gross)
    .bind(valid_until)
    .bind(carried_paid_amount)
    .bind(carried_paid_at)
    .bind(line_items_value.clone())
    .bind(notes.clone())
    .bind(user_id)
    .bind(&internal_note)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, "create quote");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create quote");
        }
    };

    let quote_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
    let snapshot = QuoteVersionSnapshotInput {
        quote_id,
        order_id,
        quote_number: quote_number.clone(),
        status: "draft".to_string(),
        total_net: totals.total_net,
        total_vat: totals.total_vat,
        total_gross: totals.total_gross,
        valid_until,
        paid_amount: carried_paid_amount,
        paid_at: carried_paid_at,
        line_items: line_items_value,
        notes: notes.clone(),
        change_reason: Some("initial_snapshot".to_string()),
        created_by: Some(user_id),
    };

    if let Err(e) = insert_quote_version_snapshot(&mut tx, &snapshot).await {
        tracing::error!(error = %e, quote_id = %quote_id, "insert initial quote version snapshot");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to persist quote version",
        );
    }

    let updated_order = sqlx::query_scalar::<_, Uuid>(
        r#"UPDATE orders
           SET total_estimated = COALESCE(order_service_total_gross(id), $2)
           WHERE id = $1
             AND (prepayment_amount IS NULL
                  OR prepayment_amount <= COALESCE(order_service_total_gross(id), $2))
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(totals.total_gross)
    .fetch_optional(&mut *tx)
    .await;
    match updated_order {
        Ok(Some(_)) => {}
        Ok(None) => {
            return coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "prepayment_exceeds_quote_total",
                "prepayment_amount cannot exceed the order total",
            );
        }
        Err(error) => {
            tracing::error!(%error, %order_id, "update order total_estimated from quote");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create quote");
        }
    }

    let superseded =
        match supersede_open_order_quotes_tx(&mut tx, order_id, quote_id, user_id).await {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(%error, %quote_id, %order_id, "supersede older order quotes");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create quote");
            }
        };

    if let Err(e) = sqlx::query(
        r#"INSERT INTO audit_log (user_id, action, entity_type, entity_id, old_value, new_value, context)
           SELECT $1, 'create_quote', 'quote', $2, NULL::jsonb, NULL::jsonb, $3
           UNION ALL
           SELECT $1, 'supersede_quote', 'quote', superseded.id,
                  jsonb_build_object('status', superseded.previous_status),
                  jsonb_build_object('status', 'superseded', 'superseded_by_quote_id', $2::uuid),
                  jsonb_build_object(
                      'quote_number', superseded.quote_number,
                      'superseded_by_quote_number', $4::text,
                      'order_id', $5::uuid,
                      'order_number', $6::text
                  )
           FROM jsonb_to_recordset($7::jsonb)
                AS superseded(id uuid, quote_number text, previous_status text)"#,
    )
    .bind(user_id)
    .bind(quote_id)
    .bind(serde_json::json!({
        "quote_number": quote_number,
        "order_id": order_id,
        "order_number": order_ctx.order_number,
        "total_gross": decimal_to_string(totals.total_gross),
        "superseded_quote_ids": superseded.iter().map(|quote| quote.id).collect::<Vec<_>>(),
    }))
    .bind(&quote_number)
    .bind(order_id)
    .bind(&order_ctx.order_number)
    .bind(Value::Array(
        superseded.iter().map(SupersededQuote::audit_json).collect(),
    ))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, quote_id = %quote_id, "audit quote creation");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create quote");
    }

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, quote_id = %quote_id, "commit quote create transaction");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to create quote");
    }

    gmed_server_core::realtime::publish_quote_event(
        state,
        Some(user_id),
        "quote.created",
        quote_id,
        serde_json::json!({
            "quote_number": quote_number.clone(),
            "order_id": order_id,
            "order_number": order_ctx.order_number.clone(),
            "patient_id": order_ctx.patient_id,
            "lead_id": order_ctx.lead_id,
            "status": "draft",
            "total_gross": decimal_to_string(totals.total_gross),
            "paid_amount": decimal_to_string(carried_paid_amount),
            "superseded_quote_ids": superseded.iter().map(|quote| quote.id).collect::<Vec<_>>(),
        }),
    )
    .await;
    for closed in &superseded {
        gmed_server_core::realtime::publish_quote_event(
            state,
            Some(user_id),
            "quote.status_changed",
            closed.id,
            serde_json::json!({
                "status": "superseded",
                "previous_status": closed.previous_status,
                "order_id": order_id,
                "superseded_by_quote_id": quote_id,
                "superseded_by_quote_number": quote_number.clone(),
            }),
        )
        .await;
    }

    (
        StatusCode::CREATED,
        Json(serde_json::json!({
            "id": quote_id,
            "quote_number": quote_number,
            "order_id": order_id,
            "contract_id": order_ctx.contract_id,
            "patient_id": order_ctx.patient_id,
            "lead_id": order_ctx.lead_id,
            "status": "draft",
            "total_net": decimal_to_string(totals.total_net),
            "total_vat": decimal_to_string(totals.total_vat),
            "total_gross": decimal_to_string(totals.total_gross),
            "valid_until": valid_until.map(|v| v.to_string()),
            "paid_amount": decimal_to_string(carried_paid_amount),
            "paid_at": carried_paid_at.map(|value| value.to_rfc3339()),
            "line_items": line_items,
            "notes": notes,
            "internal_note": internal_note,
            "version_count": 1,
            "current_version_number": 1,
            "superseded_by_quote_id": Value::Null,
            "superseded_by_quote_number": Value::Null,
            "superseded_at": Value::Null,
            "superseded_quotes": superseded
                .iter()
                .map(|quote| json!({ "id": quote.id, "quote_number": quote.quote_number }))
                .collect::<Vec<_>>(),
            "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
            "updated_at": row.try_get::<DateTime<Utc>, _>("updated_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
        })),
    )
        .into_response()
}

pub(super) async fn delete_quote<D: ContractsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(quote_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if !can_manage_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let subject = match load_quote_subject(&state, quote_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Quote not found"),
        Err(response) => return response,
    };
    if let Err(response) = ensure_subject_write_access(&state, &auth, subject, &deps).await {
        return response;
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(%error, %quote_id, "begin quote deletion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete quote");
        }
    };
    let quote = match sqlx::query(
        r#"SELECT q.order_id, q.quote_number, q.status, q.created_by, o.patient_id
           FROM quotes q
           JOIN orders o ON o.id = q.order_id
           WHERE q.id = $1
           FOR UPDATE OF q"#,
    )
    .bind(quote_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Quote not found"),
        Err(error) => {
            tracing::error!(%error, %quote_id, "lock quote for deletion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete quote");
        }
    };
    let status = quote.try_get::<String, _>("status").unwrap_or_default();
    if !matches!(status.as_str(), "draft" | "rejected" | "expired") {
        return err(
            StatusCode::CONFLICT,
            "Only draft, rejected, or expired quotes can be deleted",
        );
    }
    let was_ever_accepted = match sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM quote_versions WHERE quote_id = $1 AND status = 'accepted')",
    )
    .bind(quote_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(%error, %quote_id, "check accepted quote versions before deletion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete quote");
        }
    };
    if was_ever_accepted {
        return err(
            StatusCode::CONFLICT,
            "A quote that was accepted cannot be deleted",
        );
    }
    let has_invoices = match sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM invoices WHERE quote_id = $1)",
    )
    .bind(quote_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(%error, %quote_id, "check quote invoices before deletion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete quote");
        }
    };
    if has_invoices {
        return err(
            StatusCode::CONFLICT,
            "A quote with linked invoices cannot be deleted",
        );
    }
    let replaced_quotes = match sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM quotes WHERE superseded_by_quote_id = $1)",
    )
    .bind(quote_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(%error, %quote_id, "check superseded quotes before deletion");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete quote");
        }
    };
    if replaced_quotes {
        return err(
            StatusCode::CONFLICT,
            "A quote that replaced earlier quotes cannot be deleted; reject it instead",
        );
    }

    let order_id = quote.try_get::<Uuid, _>("order_id").unwrap_or_default();
    let quote_number = quote
        .try_get::<String, _>("quote_number")
        .unwrap_or_default();
    let quote_created_by = quote
        .try_get::<Option<Uuid>, _>("created_by")
        .unwrap_or_default();
    let quote_patient_id = quote
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();

    if let Err(error) = sqlx::query("DELETE FROM quotes WHERE id = $1")
        .bind(quote_id)
        .execute(&mut *tx)
        .await
    {
        tracing::error!(%error, %quote_id, "delete quote");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete quote");
    }
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "delete_quote",
            Some(auth.user_id),
            "quote",
            Some(quote_id),
            json!({
                "order_id": order_id,
                "quote_number": quote_number,
                "status": status,
            }),
        ),
    )
    .await
    {
        tracing::error!(%error, %quote_id, "audit quote deletion");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete quote");
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(%error, %quote_id, "commit quote deletion");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to delete quote");
    }

    gmed_server_core::realtime::publish_deleted_quote_event(
        &state,
        Some(auth.user_id),
        quote_id,
        quote_patient_id,
        quote_created_by,
        json!({ "order_id": order_id }),
    )
    .await;

    StatusCode::NO_CONTENT.into_response()
}

pub(super) async fn update_quote_status<D: ContractsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(quote_id): Path<Uuid>,
    Json(body): Json<UpdateQuoteStatusRequest>,
    deps: D,
) -> axum::response::Response {
    if !can_manage_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    if !is_valid_quote_status(&body.status) || body.status == "superseded" {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }

    if body.paid_amount.is_some() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Record payments through the released invoice payment journal",
        );
    }

    let subject = match load_quote_subject(&state, quote_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Quote not found"),
        Err(resp) => return resp,
    };

    if let Err(resp) = ensure_subject_write_access(&state, &auth, subject, &deps).await {
        return resp;
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "begin quote status update transaction");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
        }
    };

    let quote_context = match sqlx::query(
        r#"SELECT q.order_id, q.status, q.total_gross, q.paid_amount, q.line_items,
                  COALESCE(order_service_total_gross(o.id), o.total_estimated) AS total_estimated,
                  q.valid_until, q.quote_number,
                  o.status AS order_status,
                  EXISTS (
                      SELECT 1 FROM quotes other
                      WHERE other.order_id = q.order_id
                        AND other.id <> q.id
                        AND other.status IN ('draft', 'sent', 'accepted')
                  ) AS other_quote_open
           FROM quotes q
           JOIN orders o ON o.id = q.order_id
           WHERE q.id = $1
           FOR UPDATE OF q, o"#,
    )
    .bind(quote_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Quote not found"),
        Err(error) => {
            tracing::error!(%error, %quote_id, "lock quote commercial context");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
        }
    };
    let previous_status = quote_context
        .try_get::<String, _>("status")
        .unwrap_or_default();
    if previous_status == "superseded" {
        return coded_err(
            StatusCode::CONFLICT,
            "quote_superseded",
            "A superseded quote is closed; use the quote that replaced it",
        );
    }
    if previous_status == "accepted" && body.status != "accepted" {
        return coded_err(
            StatusCode::CONFLICT,
            "quote_accepted_locked",
            "An accepted quote is binding and cannot be reverted; create a new quote version instead",
        );
    }
    let valid_until = quote_context
        .try_get::<Option<NaiveDate>, _>("valid_until")
        .unwrap_or_default();
    let validity_passed = quote_validity_passed(valid_until, gmed_doc_engine::app_time::today());
    let expired_on = valid_until
        .map(|date| date.format("%d.%m.%Y").to_string())
        .unwrap_or_default();
    if body.status == "accepted" && previous_status == "expired" {
        return err(
            StatusCode::CONFLICT,
            "The quote has expired and cannot be accepted; create a new quote",
        );
    }
    if validity_passed
        && body.status != previous_status
        && matches!(body.status.as_str(), "draft" | "sent" | "accepted")
    {
        return err(
            StatusCode::CONFLICT,
            &format!("The quote was valid until {expired_on}; create a new quote"),
        );
    }
    let reopens = matches!(previous_status.as_str(), "rejected" | "expired")
        && matches!(body.status.as_str(), "draft" | "sent" | "accepted");
    if reopens {
        if quote_context
            .try_get::<String, _>("order_status")
            .is_ok_and(|status| status == "cancelled")
        {
            return err(
                StatusCode::CONFLICT,
                "The order is cancelled; its closed quotes cannot be reopened",
            );
        }
        if quote_context
            .try_get::<bool, _>("other_quote_open")
            .unwrap_or(false)
        {
            return err(
                StatusCode::CONFLICT,
                "Another quote of this order is open; reopen is not possible",
            );
        }
    }
    let order_id = quote_context
        .try_get::<Uuid, _>("order_id")
        .unwrap_or_default();
    let quote_total = quote_context
        .try_get::<Decimal, _>("total_gross")
        .unwrap_or(Decimal::ZERO);
    if body.status == "accepted" {
        let stored_for_match = quote_context
            .try_get::<Value, _>("line_items")
            .unwrap_or_else(|_| json!([]));
        let persisted_line_items = match matching_order_quote_lines_tx(
            &mut tx,
            order_id,
            &stored_for_match,
        )
        .await
        {
            Ok(items) if !items.is_empty() => items,
            Ok(_) => {
                return coded_err(
                    StatusCode::CONFLICT,
                    "quote_without_services",
                    "Quote cannot be accepted without current order services",
                );
            }
            Err(error) => {
                tracing::error!(%error, %quote_id, %order_id, "load current order services before quote acceptance");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
            }
        };
        let stored_line_items = quote_context
            .try_get::<Value, _>("line_items")
            .unwrap_or_else(|_| json!([]));
        let current_total = compute_quote_totals(&persisted_line_items).total_gross;
        let order_total = quote_context
            .try_get::<Option<Decimal>, _>("total_estimated")
            .unwrap_or_default();
        if !quote_lines_match_persisted(&stored_line_items, &persisted_line_items)
            || quote_total != current_total
            || order_total.is_none_or(|total| total < current_total)
        {
            return coded_err(
                StatusCode::CONFLICT,
                "quote_outdated",
                "Quote no longer matches the current order services",
            );
        }
        let newest_estimate = match newest_estimate_document_tx(&mut tx, order_id).await {
            Ok(document) => document,
            Err(error) => {
                tracing::error!(%error, %quote_id, %order_id, "check estimate document before quote acceptance");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
            }
        };
        if matches!(newest_estimate, Some((_, Some(false), _))) {
            return coded_err(
                StatusCode::CONFLICT,
                "estimate_document_outdated",
                "The cost estimate document is outdated; generate a new version first",
            );
        }
        let quote_number = quote_context
            .try_get::<String, _>("quote_number")
            .unwrap_or_default();
        if !matches!(&newest_estimate, Some((true, _, printed)) if estimate_names_quote(printed.as_deref(), &quote_number))
        {
            return coded_err(
                StatusCode::CONFLICT,
                "estimate_signature_required",
                "The cost estimate is accepted by its signature: sign it electronically or upload the scan of the signed copy",
            );
        }
    }

    let updated_row = match sqlx::query(
        r#"UPDATE quotes
           SET status = $2,
               notes = COALESCE($3, notes)
           WHERE id = $1
           RETURNING order_id, quote_number, status, total_net, total_vat, total_gross,
                     valid_until, quote_recorded_cash_paid(id) AS paid_amount, quote_recorded_cash_received_at(id) AS paid_at, line_items, notes"#,
    )
    .bind(quote_id)
    .bind(body.status.clone())
    .bind(body.notes.clone())
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Quote not found"),
        Err(e) => {
            tracing::error!(error = %e, quote_id = %quote_id, "update quote status");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
        }
    };

    let snapshot = QuoteVersionSnapshotInput {
        quote_id,
        order_id: updated_row
            .try_get::<Uuid, _>("order_id")
            .unwrap_or_default(),
        quote_number: updated_row
            .try_get::<String, _>("quote_number")
            .unwrap_or_default(),
        status: updated_row
            .try_get::<String, _>("status")
            .unwrap_or_default(),
        total_net: updated_row
            .try_get::<Decimal, _>("total_net")
            .unwrap_or(Decimal::ZERO),
        total_vat: updated_row
            .try_get::<Decimal, _>("total_vat")
            .unwrap_or(Decimal::ZERO),
        total_gross: updated_row
            .try_get::<Decimal, _>("total_gross")
            .unwrap_or(Decimal::ZERO),
        valid_until: updated_row
            .try_get::<Option<NaiveDate>, _>("valid_until")
            .unwrap_or_default(),
        paid_amount: updated_row
            .try_get::<Decimal, _>("paid_amount")
            .unwrap_or(Decimal::ZERO),
        paid_at: updated_row
            .try_get::<Option<DateTime<Utc>>, _>("paid_at")
            .unwrap_or_default(),
        line_items: updated_row
            .try_get::<Value, _>("line_items")
            .unwrap_or_else(|_| serde_json::json!([])),
        notes: updated_row
            .try_get::<Option<String>, _>("notes")
            .unwrap_or_default(),
        change_reason: Some("status_update".to_string()),
        created_by: Some(auth.user_id),
    };

    if let Err(e) = insert_quote_version_snapshot(&mut tx, &snapshot).await {
        tracing::error!(error = %e, quote_id = %quote_id, "insert quote version snapshot");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to persist quote version",
        );
    }

    if let Err(e) = sqlx::query(
        "INSERT INTO audit_log (user_id, action, entity_type, entity_id, context) VALUES ($1, $2, 'quote', $3, $4)",
    )
    .bind(auth.user_id)
    .bind("update_quote_status")
    .bind(quote_id)
    .bind(serde_json::json!({
        "previous_status": previous_status,
        "status": body.status,
    }))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, quote_id = %quote_id, "audit quote status update");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
    }

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, quote_id = %quote_id, "commit quote status update");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
    }

    gmed_server_core::realtime::publish_quote_event(
        &state,
        Some(auth.user_id),
        "quote.status_changed",
        quote_id,
        serde_json::json!({
        "status": body.status,
        }),
    )
    .await;

    match load_quote_detail(&state, quote_id, &auth, &deps).await {
        Ok(Some(value)) => Json(value).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Quote not found"),
        Err(resp) => resp,
    }
}

pub(super) async fn update_quote_internal_note<D: ContractsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(quote_id): Path<Uuid>,
    Json(body): Json<UpdateQuoteInternalNoteRequest>,
    deps: D,
) -> axum::response::Response {
    if !can_manage_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let internal_note =
        match gmed_mod_invoices::invoices::normalize_internal_note(body.internal_note.as_deref()) {
            Ok(value) => value,
            Err(_) => return gmed_mod_invoices::invoices::internal_note_too_long(),
        };
    let subject = match load_quote_subject(&state, quote_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Quote not found"),
        Err(resp) => return resp,
    };
    if let Err(resp) = ensure_subject_write_access(&state, &auth, subject, &deps).await {
        return resp;
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(%error, %quote_id, "begin quote internal note update");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
        }
    };
    let current = match sqlx::query(
        "SELECT quote_number, order_id, internal_note FROM quotes WHERE id = $1 FOR UPDATE",
    )
    .bind(quote_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Quote not found"),
        Err(error) => {
            tracing::error!(%error, %quote_id, "lock quote for internal note");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
        }
    };
    let previous = current
        .try_get::<Option<String>, _>("internal_note")
        .unwrap_or_default();
    if previous != internal_note {
        if let Err(error) = sqlx::query("UPDATE quotes SET internal_note = $2 WHERE id = $1")
            .bind(quote_id)
            .bind(&internal_note)
            .execute(&mut *tx)
            .await
        {
            tracing::error!(%error, %quote_id, "update quote internal note");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
        }
        let event = audit::AuditEvent {
            user_id: Some(auth.user_id),
            action: "update_quote_internal_note".to_string(),
            entity_type: "quote".to_string(),
            entity_id: Some(quote_id),
            context: json!({
                "quote_number": current.try_get::<String, _>("quote_number").unwrap_or_default(),
                "order_id": current.try_get::<Uuid, _>("order_id").unwrap_or_default(),
            }),
            old_value: Some(json!({ "internal_note": previous })),
            new_value: Some(json!({ "internal_note": internal_note })),
            ip_hash: None,
        };
        if let Err(error) = audit::write_in_transaction(&mut tx, &event).await {
            tracing::error!(%error, %quote_id, "audit quote internal note");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
        }
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(%error, %quote_id, "commit quote internal note");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
    }

    match load_quote_detail(&state, quote_id, &auth, &deps).await {
        Ok(Some(value)) => Json(value).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Quote not found"),
        Err(resp) => resp,
    }
}

pub(super) async fn extend_estimate_quote_validity<D: ContractsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(document_id): Path<Uuid>,
    Json(body): Json<ExtendEstimateQuoteValidityRequest>,
    deps: D,
) -> axum::response::Response {
    if !can_manage_contracts(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let valid_until = match parse_optional_date(body.valid_until.as_deref()) {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::UNPROCESSABLE_ENTITY, "valid_until is required"),
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if quote_validity_passed(Some(valid_until), gmed_doc_engine::app_time::today()) {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "quote_valid_until_past",
            "The quote validity date cannot be in the past",
        );
    }
    let document = match sqlx::query_as::<
        _,
        (Option<Uuid>, Option<String>, Option<String>, String, bool),
    >(sqlx::AssertSqlSafe(format!(
        r#"SELECT d.order_id, d.generated_template_id, {ESTIMATE_QUOTE_NUMBER}, d.status,
                      EXISTS (SELECT 1 FROM documents newer WHERE newer.replaces_document_id = d.id)
               FROM documents d
               WHERE d.id = $1"#
    )))
    .bind(document_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Document not found"),
        Err(error) => {
            tracing::error!(%error, %document_id, "load estimate for quote validity");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
        }
    };
    let (order_id, template_id, quote_number, document_status, replaced) = document;
    let (Some(order_id), Some("order_cost_estimate"), Some(quote_number)) =
        (order_id, template_id.as_deref(), quote_number)
    else {
        return coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "estimate_without_quote",
            "Only a cost estimate made for a quote takes its validity from the quote",
        );
    };
    if replaced || document_status == "archived" {
        return coded_err(
            StatusCode::CONFLICT,
            "document_not_current",
            "The document is no longer the current version",
        );
    }
    let order_ctx = match load_order_access_context(&state, order_id).await {
        Ok(Some(value)) => value,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(resp) => return resp,
    };
    let subject = match order_ctx.subject() {
        Ok(subject) => subject,
        Err(error) => {
            tracing::error!(?error, %order_id, "invalid quote order subject");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Order has invalid subject",
            );
        }
    };
    if let Err(resp) = ensure_subject_write_access(&state, &auth, subject, &deps).await {
        return resp;
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(%error, %document_id, "begin quote validity update");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
        }
    };
    match sqlx::query_scalar::<_, Uuid>("SELECT id FROM orders WHERE id = $1 FOR UPDATE")
        .bind(order_id)
        .fetch_optional(&mut *tx)
        .await
    {
        Ok(Some(_)) => {}
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => {
            tracing::error!(%error, %order_id, "lock order for quote validity");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
        }
    }
    if let Err(error) = lock_open_order_quotes_tx(&mut tx, order_id).await {
        tracing::error!(%error, %order_id, "lock order quotes for validity");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
    }
    let quote = match sqlx::query(
        r#"SELECT q.id, q.status, q.valid_until, q.quote_number, o.status AS order_status
           FROM quotes q
           JOIN orders o ON o.id = q.order_id
           WHERE q.order_id = $1 AND q.status <> 'superseded'
           ORDER BY q.created_at DESC, q.id DESC
           LIMIT 1
           FOR UPDATE OF q"#,
    )
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Quote not found"),
        Err(error) => {
            tracing::error!(%error, %order_id, "lock quote for validity");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
        }
    };
    if quote
        .try_get::<String, _>("order_status")
        .unwrap_or_default()
        == "cancelled"
    {
        return coded_err(
            StatusCode::CONFLICT,
            "order_cancelled",
            "Cannot extend quote validity on a cancelled order",
        );
    }
    if quote
        .try_get::<String, _>("quote_number")
        .unwrap_or_default()
        != quote_number
    {
        return coded_err(
            StatusCode::CONFLICT,
            "estimate_quote_not_current",
            "The estimate prints an earlier quote; its new version takes the current one",
        );
    }
    let quote_id = quote.try_get::<Uuid, _>("id").unwrap_or_default();
    let previous_status = quote.try_get::<String, _>("status").unwrap_or_default();
    let previous_valid_until = quote
        .try_get::<Option<NaiveDate>, _>("valid_until")
        .unwrap_or_default();
    match previous_status.as_str() {
        "superseded" => {
            return coded_err(
                StatusCode::CONFLICT,
                "quote_superseded",
                "A superseded quote is closed; use the quote that replaced it",
            );
        }
        "rejected" => {
            return coded_err(
                StatusCode::CONFLICT,
                "quote_rejected",
                "A rejected quote is closed; create a new quote",
            );
        }
        "accepted" => {
            return coded_err(
                StatusCode::CONFLICT,
                "quote_accepted_locked",
                "An accepted quote's validity cannot be changed",
            );
        }
        _ => {}
    }
    if previous_valid_until == Some(valid_until) && previous_status != "expired" {
        drop(tx);
        return match load_quote_detail(&state, quote_id, &auth, &deps).await {
            Ok(Some(value)) => Json(value).into_response(),
            Ok(None) => err(StatusCode::NOT_FOUND, "Quote not found"),
            Err(resp) => resp,
        };
    }
    let status = if previous_status == "expired" {
        match sqlx::query_scalar::<_, String>(
            r#"SELECT status FROM quote_versions
               WHERE quote_id = $1 AND status IN ('draft', 'sent')
               ORDER BY version_number DESC
               LIMIT 1"#,
        )
        .bind(quote_id)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(value) => value.unwrap_or_else(|| "sent".to_string()),
            Err(error) => {
                tracing::error!(%error, %quote_id, "load status before expiry");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
            }
        }
    } else {
        previous_status.clone()
    };
    let row = match sqlx::query(
        r#"UPDATE quotes SET valid_until = $2, status = $3
           WHERE id = $1
           RETURNING order_id, quote_number, total_net, total_vat, total_gross,
                     quote_recorded_cash_paid(id) AS paid_amount,
                     quote_recorded_cash_received_at(id) AS paid_at,
                     line_items, notes"#,
    )
    .bind(quote_id)
    .bind(valid_until)
    .bind(&status)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(%error, %quote_id, "update quote validity");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
        }
    };
    let snapshot = QuoteVersionSnapshotInput {
        quote_id,
        order_id,
        quote_number: quote_number.clone(),
        status: status.clone(),
        total_net: row.try_get::<Decimal, _>("total_net").unwrap_or_default(),
        total_vat: row.try_get::<Decimal, _>("total_vat").unwrap_or_default(),
        total_gross: row.try_get::<Decimal, _>("total_gross").unwrap_or_default(),
        valid_until: Some(valid_until),
        paid_amount: row
            .try_get::<Option<Decimal>, _>("paid_amount")
            .unwrap_or_default()
            .unwrap_or(Decimal::ZERO),
        paid_at: row
            .try_get::<Option<DateTime<Utc>>, _>("paid_at")
            .unwrap_or_default(),
        line_items: row.try_get::<Value, _>("line_items").unwrap_or_default(),
        notes: row
            .try_get::<Option<String>, _>("notes")
            .unwrap_or_default(),
        change_reason: Some("valid_until_extended".to_string()),
        created_by: Some(auth.user_id),
    };
    if let Err(error) = insert_quote_version_snapshot(&mut tx, &snapshot).await {
        tracing::error!(%error, %quote_id, "snapshot quote validity");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to persist quote version",
        );
    }
    let event = audit::AuditEvent {
        user_id: Some(auth.user_id),
        action: "update_quote_valid_until".to_string(),
        entity_type: "quote".to_string(),
        entity_id: Some(quote_id),
        context: json!({
            "quote_number": quote_number,
            "order_id": order_id,
            "order_number": order_ctx.order_number,
            "document_id": document_id,
        }),
        old_value: Some(json!({
            "valid_until": previous_valid_until.map(|date| date.to_string()),
            "status": previous_status,
        })),
        new_value: Some(json!({
            "valid_until": valid_until.to_string(),
            "status": status,
        })),
        ip_hash: None,
    };
    if let Err(error) = audit::write_in_transaction(&mut tx, &event).await {
        tracing::error!(%error, %quote_id, "audit quote validity");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(%error, %quote_id, "commit quote validity");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update quote");
    }
    if status != previous_status {
        gmed_server_core::realtime::publish_quote_event(
            &state,
            Some(auth.user_id),
            "quote.status_changed",
            quote_id,
            json!({
                "status": status,
                "previous_status": previous_status,
                "order_id": order_id,
                "reason": "valid_until_extended",
            }),
        )
        .await;
    }

    match load_quote_detail(&state, quote_id, &auth, &deps).await {
        Ok(Some(value)) => Json(value).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Quote not found"),
        Err(resp) => resp,
    }
}
