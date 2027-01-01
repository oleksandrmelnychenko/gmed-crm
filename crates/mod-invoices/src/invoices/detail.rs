use super::*;

/// Staff figures of the invoice detail (money QA 2026-11-15):
///
/// * for an issued advance, its VAT categories with what is paid and open
///   in each, and whether a payment split can still be set (the payment
///   dialog's «Распределить вручную»);
/// * for a final-invoice draft, the advance money its release would deduct,
///   planned per VAT category as the release does.
pub(super) async fn advance_detail_figures_on(
    conn: &mut sqlx::PgConnection,
    invoice_id: Uuid,
    row: &sqlx::postgres::PgRow,
) -> Result<(Value, Option<Decimal>), axum::response::Response> {
    let invoice_type = row.try_get::<String, _>("invoice_type").unwrap_or_default();
    let status = row.try_get::<String, _>("status").unwrap_or_default();
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, %invoice_id, "load advance figures");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
    };
    if invoice_type == "advance" && !matches!(status.as_str(), "draft" | "cancelled") {
        let (rows, paid) = advance_rows::advance_paid(conn, invoice_id)
            .await
            .map_err(failed)?;
        let frozen: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM invoice_prepayment_allocations WHERE advance_invoice_id = $1)",
        )
        .bind(invoice_id)
        .fetch_one(&mut *conn)
        .await
        .map_err(failed)?;
        let categories = rows
            .iter()
            .map(|row| {
                let key = advance_rows::category_of(row);
                let paid_gross: Decimal = paid
                    .iter()
                    .filter(|item| advance_rows::category_of(item) == key)
                    .map(|item| item.gross)
                    .sum();
                json!({
                    "kind": advance_rows::kind_key(key.0),
                    "vat_rate": decimal_to_string(key.1),
                    "gross": decimal_to_string(row.gross),
                    "paid_gross": decimal_to_string(paid_gross),
                    "open_gross": decimal_to_string((row.gross - paid_gross).max(Decimal::ZERO)),
                })
            })
            .collect::<Vec<_>>();
        return Ok((
            json!({ "split_frozen": frozen, "categories": categories }),
            None,
        ));
    }
    if invoice_type == "final" && status == "draft" {
        let order_id = row
            .try_get::<Option<Uuid>, _>("order_id")
            .unwrap_or_default();
        let Some(order_id) = order_id else {
            return Ok((Value::Null, None));
        };
        let sql = format!(
            r#"SELECT advance.id,
                      invoice_recipient_identity(advance.recipient_snapshot) AS advance_identity,
                      advance.recipient_snapshot ->> 'name' AS advance_name,
                      advance.recipient_snapshot ->> 'payer_role' AS advance_role,
                      invoice_recipient_identity(resolved_final.recipient) AS final_identity,
                      resolved_final.recipient ->> 'name' AS final_name,
                      COALESCE(final_invoice.payer_role, resolved_final.recipient ->> 'payer_role') AS final_role
               FROM invoices final_invoice
               CROSS JOIN LATERAL (
                   SELECT COALESCE(final_invoice.recipient_snapshot, invoice_recipient_resolve(
                       final_invoice.patient_id, final_invoice.payer_patient_id,
                       final_invoice.payer_patient_relation_id,
                       final_invoice.payer_contact_name, final_invoice.payer_contact_email,
                       final_invoice.payer_address_street, final_invoice.payer_address_zip,
                       final_invoice.payer_address_city, final_invoice.payer_address_country,
                       final_invoice.payer_address_supplement)) AS recipient
               ) resolved_final
               JOIN invoices advance
                 ON advance.order_id = final_invoice.order_id
                AND advance.patient_id = final_invoice.patient_id
                AND advance.invoice_type = 'advance'
                AND advance.status NOT IN ('draft', 'cancelled')
                AND advance.paid_amount > 0
                AND {covers}
               WHERE final_invoice.id = $1 AND advance.order_id = $2
               ORDER BY advance.release_sequence NULLS FIRST, advance.issued_at, advance.id"#,
            covers = advance_settlement::FINAL_QUOTE_COVERS_ADVANCE,
        );
        let candidate_rows = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
            .bind(invoice_id)
            .bind(order_id)
            .fetch_all(&mut *conn)
            .await
            .map_err(failed)?;
        let advance_ids: Vec<Uuid> = candidate_rows
            .into_iter()
            .filter_map(|candidate| {
                let adv_id: Uuid = candidate.try_get("id").ok()?;
                let adv_ident: Option<String> =
                    candidate.try_get("advance_identity").unwrap_or_default();
                let final_ident: Option<String> =
                    candidate.try_get("final_identity").unwrap_or_default();
                let same_ident = adv_ident == final_ident;
                let same_person = if same_ident {
                    true
                } else {
                    let adv_name: Option<String> =
                        candidate.try_get("advance_name").unwrap_or_default();
                    let adv_role: Option<String> =
                        candidate.try_get("advance_role").unwrap_or_default();
                    let final_name: String = candidate
                        .try_get::<Option<String>, _>("final_name")
                        .unwrap_or_default()
                        .unwrap_or_default();
                    let final_role: Option<String> =
                        candidate.try_get("final_role").unwrap_or_default();
                    payer::advance_names_same_person(
                        adv_name.as_deref(),
                        adv_role.as_deref(),
                        &final_name,
                        final_role.as_deref(),
                    )
                };
                same_person.then_some(adv_id)
            })
            .collect();
        let Some(target_open) = advance_rows::target_open_rows(conn, invoice_id)
            .await
            .map_err(failed)?
        else {
            return Ok((Value::Null, None));
        };
        let total: Decimal = target_open.iter().map(|row| row.gross).sum();
        let mut advances = Vec::with_capacity(advance_ids.len());
        for advance_id in advance_ids {
            let available = advance_rows::advance_available_rows(conn, advance_id)
                .await
                .map_err(failed)?;
            advances.push(advance_rows::SetOffAdvance {
                available_gross: available.iter().map(|row| row.gross).sum(),
                available_rows: Some(available),
                rest_allowed: true,
            });
        }
        // The release's plan: deductions per category, then the paid rests
        // set off as payments (owner 2026-11-17).
        let expected = advance_rows::plan_final_set_off(&target_open, total, &advances)
            .iter()
            .map(|plan| plan.deduction + plan.rest_applied)
            .sum();
        return Ok((Value::Null, Some(expected)));
    }
    Ok((Value::Null, None))
}

pub(super) async fn load_invoice_detail<D: InvoicesDeps>(
    state: &AppState,
    invoice_id: Uuid,
    auth: &AuthUser,
    deps: &D,
) -> Result<Option<Value>, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT i.id, i.invoice_scope, i.quote_id, i.order_id, i.patient_id, i.invoice_number, i.invoice_type,
                  i.status, i.issued_at, i.due_date, i.total_net, i.total_vat, i.total_gross,
                  i.paid_amount, i.credited_amount, i.prepayment_applied_amount, i.paid_at, i.line_items, i.notes,
                  i.internal_note, i.payment_received_on, i.payment_received_amount,
                  i.payment_received_method, i.service_period_from, i.service_period_to,
                  (SELECT value #>> '{}' FROM system_settings WHERE key = 'invoice_payment_term_days') AS payment_term_days_setting,
                  i.created_at, i.updated_at, i.released_at,
                  i.portal_visible, i.hide_amounts_from_patient, i.line_items_visible_to_patient,
                  i.pdf_visible_to_patient, i.visibility_note, i.visibility_updated_at,
                  i.payer_patient_relation_id, i.payer_contact_name, i.payer_contact_email,
                  i.payer_contact_phone, i.payer_contact_relationship, i.payer_notes,
                  i.payer_address_supplement, i.payer_address_street, i.payer_address_zip,
                  i.payer_address_city, i.payer_address_country,
                  i.payer_updated_at, i.payer_patient_id, i.payer_role,
                  i.payer_contact_is_organisation,
                  i.recipient_provider_id, i.recipient_provider_doctor_id,
                  i.recipient_entity_type, i.recipient_entity_id,
                  i.payer_vat_id, i.payer_tax_number, i.payer_buyer_reference,
                  i.recipient_language,
                  rprov.name AS recipient_provider_name,
                  COALESCE(NULLIF(trim(rdoc.display_name), ''), rdoc.name) AS recipient_provider_doctor_name,
                  NULLIF(trim(concat_ws(' ', payer_person.first_name, payer_person.last_name)), '') AS payer_patient_name,
                  payer_person.patient_id AS payer_patient_pid,
                  o.order_number, i.currency, o.contract_id, q.quote_number,
                  o.payer_contact_name AS order_payer_contact_name,
                  p.first_name, p.last_name, p.patient_id AS patient_pid,
                  pr.relation_type AS payer_relation_type,
                  COALESCE(NULLIF(trim(concat_ws(' ', rp.first_name, rp.last_name)), ''), pr.related_name) AS payer_relation_patient_name,
                  rp.patient_id AS payer_relation_patient_pid,
                  i.related_order_id, related_order.order_number AS related_order_number,
                  related_order.patient_id AS related_order_patient_id,
                  related_patient.patient_id AS related_order_patient_pid
           FROM invoices i
           LEFT JOIN orders related_order ON related_order.id = i.related_order_id
           LEFT JOIN patients related_patient ON related_patient.id = related_order.patient_id
           LEFT JOIN orders o ON o.id = i.order_id
           LEFT JOIN patients p ON p.id = i.patient_id
           LEFT JOIN providers rprov ON rprov.id = i.recipient_provider_id
           LEFT JOIN provider_doctors rdoc ON rdoc.id = i.recipient_provider_doctor_id
           LEFT JOIN quotes q ON q.id = i.quote_id
           LEFT JOIN patient_relations pr ON pr.id = i.payer_patient_relation_id
           LEFT JOIN patients rp ON rp.id = pr.related_patient_id
           LEFT JOIN patients payer_person ON payer_person.id = i.payer_patient_id
           WHERE i.id = $1"#,
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice detail");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
    })?;

    let Some(row) = row else {
        return Ok(None);
    };

    let patient_id = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    ensure_invoice_access(state, auth, invoice_id, patient_id, deps).await?;

    let total_gross = row
        .try_get::<Decimal, _>("total_gross")
        .unwrap_or(Decimal::ZERO);
    let paid_amount = row
        .try_get::<Decimal, _>("paid_amount")
        .unwrap_or(Decimal::ZERO);
    let credited_amount = row
        .try_get::<Decimal, _>("credited_amount")
        .unwrap_or(Decimal::ZERO);
    let prepayment_applied_amount = row
        .try_get::<Decimal, _>("prepayment_applied_amount")
        .unwrap_or(Decimal::ZERO);
    let raw_line_items = row
        .try_get::<Value, _>("line_items")
        .unwrap_or_else(|_| serde_json::json!([]));
    let direct_document_ids = extract_external_document_ids(&raw_line_items);
    let source_line_ids = extract_source_line_ids(&raw_line_items);
    let invoice_order_id = row
        .try_get::<Option<Uuid>, _>("order_id")
        .unwrap_or_default();
    let invoice_status = row.try_get::<String, _>("status").unwrap_or_default();
    let detail_invoice_type = row.try_get::<String, _>("invoice_type").unwrap_or_default();
    let invoice_currency = row
        .try_get::<String, _>("currency")
        .unwrap_or_else(|_| "EUR".to_string());
    let invoice_number_opt = row
        .try_get::<Option<String>, _>("invoice_number")
        .unwrap_or_default();
    let is_unreleased = row
        .try_get::<Option<DateTime<Utc>>, _>("released_at")
        .unwrap_or_default()
        .is_none();
    let balance_due = invoice_balance_due(
        &invoice_status,
        total_gross,
        credited_amount,
        paid_amount,
        prepayment_applied_amount,
    );
    let credit_balance = (paid_amount + prepayment_applied_amount
        - (total_gross - credited_amount))
        .max(Decimal::ZERO);
    let refundable_cash_amount = (paid_amount
        - (total_gross - credited_amount - prepayment_applied_amount).max(Decimal::ZERO))
    .max(Decimal::ZERO);

    // Wave 1 (bounded to <= 4 concurrent pool checkouts, no open transaction):
    // reuse one PgConnection per connection-based group instead of acquiring
    // separate connections sequentially.
    let conn_a_fut = async {
        let mut conn = state.db.acquire().await.map_err(|e| {
            tracing::error!(error = %e, invoice_id = %invoice_id, "acquire connection for invoice detail metadata");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
        })?;
        // What each line can still be credited, for the credit-note form.
        let credits = credit_notes::load_active_credits(&mut conn, invoice_id)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice credit notes");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
            })?;
        let creditable_lines =
            credit_notes::creditable_lines_for_invoice(&raw_line_items, &credits, total_gross)
                .iter()
                .map(credit_notes::CreditableLine::to_json)
                .collect::<Vec<_>>();
        let recipient = document::load_invoice_recipient(&mut conn, invoice_id, deps)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice recipient");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
            })?;
        // The archived document of an issued invoice (GoBD), when stored.
        let stored_document = stored_documents::load(&mut conn, invoice_id, None)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, invoice_id = %invoice_id, "load stored invoice document");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
            })?
            .map(|document| {
                json!({
                    "file_name": document.file_name,
                    "sha256": document.sha256,
                    "generation_trigger": document.generation_trigger,
                    "generated_at": document.generated_at.to_rfc3339(),
                })
            });
        let storno_document = storno::load_storno_summary(&mut conn, invoice_id)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, invoice_id = %invoice_id, "load cancellation document");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
            })?;
        let dunning_block = dunning_blocks::load_dunning_block_state(&mut conn, invoice_id)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, invoice_id = %invoice_id, "load dunning block");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
            })?;
        let release_advance_rest =
            advance_settlement::release_rest_transfers_gross(&mut conn, invoice_id)
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, invoice_id = %invoice_id, "load release rests");
                    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
                })?;
        Ok::<_, axum::response::Response>((
            creditable_lines,
            recipient,
            stored_document,
            storno_document,
            dunning_block,
            release_advance_rest,
        ))
    };

    let conn_b_fut = async {
        let mut conn = state.db.acquire().await.map_err(|e| {
            tracing::error!(error = %e, invoice_id = %invoice_id, "acquire connection for invoice advance state");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
        })?;
        // The most a credit note may still take (QA D2-01): an advance cannot be
        // credited below the money already credited from it into a settlement
        // invoice (`credit_note_below_applied_advance`), any other invoice down
        // to zero.
        let applied_from_advance = if detail_invoice_type == "advance" {
            sqlx::query_scalar::<_, Decimal>(
                r#"SELECT COALESCE(SUM(amount_gross), 0)
                   FROM invoice_prepayment_allocations
                   WHERE advance_invoice_id = $1"#,
            )
            .bind(invoice_id)
            .fetch_one(&mut *conn)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, invoice_id = %invoice_id, "load advance allocations for credit limit");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
            })?
        } else {
            Decimal::ZERO
        };
        let credit_note_limit_gross =
            (total_gross - credited_amount - applied_from_advance).max(Decimal::ZERO);
        // An advance invoice that a released final invoice settles: where to
        // record further payments and what rest a credit note still closes.
        let advance_settlement_state = if detail_invoice_type == "advance"
            && !matches!(invoice_status.as_str(), "draft" | "cancelled")
        {
            advance_settlement::advance_settlement_json(
                &mut conn,
                invoice_id,
                total_gross,
                credited_amount,
                paid_amount,
            )
            .await
            .map_err(|e| {
                tracing::error!(error = %e, invoice_id = %invoice_id, "load advance settlement");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
            })?
        } else {
            Value::Null
        };
        let (advance_categories, expected_prepayment) =
            advance_detail_figures_on(&mut conn, invoice_id, &row).await?;
        // A draft shows what its release will check about the recipient (missing
        // address, minor patient, recipient other than the contracting party).
        let release_checks = if is_unreleased {
            payer::draft_release_checks(&mut conn, invoice_id, auth.user_id, deps)
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice release checks");
                    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
                })?
        } else {
            Value::Null
        };
        Ok::<_, axum::response::Response>((
            credit_note_limit_gross,
            advance_settlement_state,
            advance_categories,
            expected_prepayment,
            release_checks,
        ))
    };

    let line_and_docs_fut = async {
        let line_items = enrich_invoice_line_items(state, &raw_line_items).await?;
        let supporting_documents = if direct_document_ids.is_empty() && source_line_ids.is_empty() {
            Vec::new()
        } else {
            // A medical document linked to a service line stays medical data: a
            // reader without `patients.medical.view` (billing) does not learn its
            // name here either (docs/backlog/02_rbac-matrix_ua.md).
            sqlx::query(
                r#"SELECT DISTINCT d.id, d.auto_name, d.original_filename, d.art, d.category
                   FROM documents d
                   WHERE d.status <> 'archived'
                     AND d.file_deleted_at IS NULL
                     AND (
                            d.id = ANY($1)
                         OR d.id IN (
                                SELECT ol.external_document_id
                                FROM order_leistungen ol
                                WHERE ol.external_document_id IS NOT NULL
                                  AND ol.id = ANY($2)
                            )
                     )
                     AND (
                            $3::boolean
                         OR NOT (
                                COALESCE(d.is_medical, false)
                             OR d.access_category IS NOT DISTINCT FROM 'medical'
                            )
                     )
                   ORDER BY d.auto_name, d.id DESC"#,
            )
            .bind(&direct_document_ids)
            .bind(&source_line_ids)
            .bind(auth.can(Capability::PatientsMedicalView))
            .fetch_all(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice supporting documents");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load invoice supporting documents",
                )
            })?
            .into_iter()
            .map(|doc| {
                serde_json::json!({
                    "id": doc.try_get::<Uuid, _>("id").unwrap_or_default(),
                    "auto_name": doc.try_get::<String, _>("auto_name").unwrap_or_default(),
                    "original_filename": doc.try_get::<Option<String>, _>("original_filename").unwrap_or_default(),
                    "art": doc.try_get::<String, _>("art").unwrap_or_default(),
                    "category": doc.try_get::<Option<String>, _>("category").unwrap_or_default(),
                })
            })
            .collect::<Vec<_>>()
        };
        // Payment proofs the patient uploaded in the portal for this invoice
        // (matched like the portal does: invoice number or id in name or note).
        let payment_proofs = match invoice_number_opt.as_deref() {
            Some(number) if !number.trim().is_empty() => sqlx::query(
                r#"SELECT d.id, d.auto_name, d.original_filename, d.notes, d.created_at,
                          d.financial_status
                   FROM documents d
                   WHERE d.patient_id = $1
                     AND d.order_id IS NOT DISTINCT FROM $2
                     AND d.art = 'payment_proof'
                     AND d.status <> 'archived'
                     AND (
                          d.auto_name ILIKE '%' || $3 || '%'
                       OR COALESCE(d.notes, '') ILIKE '%' || $3 || '%'
                       OR COALESCE(d.notes, '') ILIKE '%' || $4::text || '%'
                     )
                   ORDER BY d.created_at DESC"#,
            )
            .bind(patient_id)
            .bind(invoice_order_id)
            .bind(number.trim())
            .bind(invoice_id)
            .fetch_all(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice payment proofs");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
            })?
            .into_iter()
            .map(|document| {
                json!({
                    "id": document.try_get::<Uuid, _>("id").unwrap_or_default(),
                    "auto_name": document.try_get::<String, _>("auto_name").unwrap_or_default(),
                    "original_filename": document.try_get::<Option<String>, _>("original_filename").unwrap_or_default(),
                    "notes": document.try_get::<Option<String>, _>("notes").unwrap_or_default(),
                    "financial_status": document.try_get::<Option<String>, _>("financial_status").unwrap_or_default(),
                    "uploaded_at": document.try_get::<DateTime<Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                })
            })
            .collect::<Vec<_>>(),
            _ => Vec::new(),
        };
        Ok::<_, axum::response::Response>((line_items, supporting_documents, payment_proofs))
    };

    let prepayments_fut = async {
        // Advances are credited only against released invoices (see
        // `apply_invoice_prepayment`), so a draft offers none.
        let available_prepayments = if detail_invoice_type == "advance"
            || invoice_order_id.is_none()
            || matches!(invoice_status.as_str(), "draft" | "cancelled")
        {
            Vec::new()
        } else {
            sqlx::query(
                r#"SELECT advance.id, advance.invoice_number, advance.total_gross,
                          advance.credited_amount, advance.paid_amount,
                          COALESCE(SUM(allocation.amount_gross), 0) AS allocated_amount,
                          GREATEST(
                              LEAST(advance.paid_amount, advance.total_gross - advance.credited_amount)
                              - COALESCE(SUM(allocation.amount_gross), 0),
                              0
                          ) AS available_amount,
                          advance.recipient_snapshot ->> 'name' AS recipient_name,
                          advance.payer_role AS advance_payer_role,
                          target.recipient_snapshot ->> 'name' AS target_recipient_name,
                          target.payer_role AS target_payer_role,
                          (invoice_recipient_identity(advance.recipient_snapshot)
                              IS NOT DISTINCT FROM invoice_recipient_identity(target.recipient_snapshot)
                           OR COALESCE(
                                  target.recipient_snapshot -> 'confirmations'
                                      -> 'advance_recipient_mismatch' -> 'advance_invoice_numbers',
                                  '[]'::jsonb
                              ) ? COALESCE(advance.invoice_number, '')) AS same_recipient
                   FROM invoices advance
                   JOIN invoices target ON target.id = $3
                   LEFT JOIN invoice_prepayment_allocations allocation
                     ON allocation.advance_invoice_id = advance.id
                   WHERE advance.order_id = $1
                     AND advance.patient_id = $2
                     AND advance.invoice_type = 'advance'
                     AND advance.status <> 'cancelled'
                     AND advance.paid_amount > 0
                   GROUP BY advance.id, target.id
                   HAVING LEAST(advance.paid_amount, advance.total_gross - advance.credited_amount)
                          - COALESCE(SUM(allocation.amount_gross), 0) > 0
                   ORDER BY advance.issued_at, advance.id"#,
            )
            .bind(invoice_order_id)
            .bind(patient_id)
            .bind(invoice_id)
            .fetch_all(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, invoice_id = %invoice_id, "load available invoice prepayments");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load invoice prepayments",
                )
            })?
            .into_iter()
            // Only the same recipient person's advances are offered (owner
            // decision 2026-11-12; the patient's own name at another address
            // counts as the same person).
            .filter(|advance| {
                advance
                    .try_get::<Option<bool>, _>("same_recipient")
                    .unwrap_or_default()
                    .unwrap_or(false)
                    || payer::advance_names_same_person(
                        advance
                            .try_get::<Option<String>, _>("recipient_name")
                            .unwrap_or_default()
                            .as_deref(),
                        advance
                            .try_get::<Option<String>, _>("advance_payer_role")
                            .unwrap_or_default()
                            .as_deref(),
                        advance
                            .try_get::<Option<String>, _>("target_recipient_name")
                            .unwrap_or_default()
                            .as_deref()
                            .unwrap_or_default(),
                        advance
                            .try_get::<Option<String>, _>("target_payer_role")
                            .unwrap_or_default()
                            .as_deref(),
                    )
            })
            .map(|advance| {
                serde_json::json!({
                    "invoice_id": advance.try_get::<Uuid, _>("id").unwrap_or_default(),
                    "invoice_number": advance.try_get::<String, _>("invoice_number").unwrap_or_default(),
                    "total_gross": decimal_to_string(advance.try_get::<Decimal, _>("total_gross").unwrap_or(Decimal::ZERO)),
                    "credited_amount": decimal_to_string(advance.try_get::<Decimal, _>("credited_amount").unwrap_or(Decimal::ZERO)),
                    "paid_amount": decimal_to_string(advance.try_get::<Decimal, _>("paid_amount").unwrap_or(Decimal::ZERO)),
                    "allocated_amount": decimal_to_string(advance.try_get::<Decimal, _>("allocated_amount").unwrap_or(Decimal::ZERO)),
                    "available_amount": decimal_to_string(advance.try_get::<Decimal, _>("available_amount").unwrap_or(Decimal::ZERO)),
                    "recipient_name": advance.try_get::<Option<String>, _>("recipient_name").unwrap_or_default(),
                    "same_recipient": true,
                })
            })
            .collect::<Vec<_>>()
        };
        // Offer only what the set-off accepts: per VAT category within what the
        // invoice still bills there (verify2-A S2-1: an offer the server
        // refuses with `prepayment_exceeds_vat_category` is gone).
        let available_prepayments = if available_prepayments.is_empty() {
            available_prepayments
        } else {
            let mut conn = state.db.acquire().await.map_err(|e| {
                tracing::error!(error = %e, invoice_id = %invoice_id, "acquire connection for prepayment offers");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
            })?;
            let mut offers = Vec::with_capacity(available_prepayments.len());
            for mut offer in available_prepayments {
                let advance_id = offer
                    .get("invoice_id")
                    .and_then(Value::as_str)
                    .and_then(|value| Uuid::parse_str(value).ok())
                    .unwrap_or_default();
                let available = offer
                    .get("available_amount")
                    .and_then(Value::as_str)
                    .and_then(|value| Decimal::from_str_exact(value).ok())
                    .unwrap_or(Decimal::ZERO);
                let planned = advance_rows::plan_allocation(
                    &mut conn, advance_id, invoice_id, available,
                )
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, invoice_id = %invoice_id, "plan prepayment offer");
                    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
                })?;
                if let Some(rows) = planned {
                    let capped: Decimal = rows.iter().map(|row| row.gross).sum();
                    if capped <= Decimal::ZERO {
                        continue;
                    }
                    offer["available_amount"] = json!(decimal_to_string(capped.min(available)));
                }
                offers.push(offer);
            }
            offers
        };
        // Advances credited automatically on release share one transaction
        // timestamp; within it they are listed in the order they were applied
        // (oldest advance first), not by the random allocation id.
        let prepayment_allocations = sqlx::query(
            r#"SELECT allocation.id, allocation.advance_invoice_id,
                      allocation.amount_gross, allocation.created_at,
                      advance.invoice_number AS advance_invoice_number
               FROM invoice_prepayment_allocations allocation
               JOIN invoices advance ON advance.id = allocation.advance_invoice_id
               WHERE allocation.target_invoice_id = $1
               ORDER BY allocation.created_at, advance.issued_at, advance.id, allocation.id"#,
        )
        .bind(invoice_id)
        .fetch_all(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice prepayment allocations");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load invoice prepayment allocations",
            )
        })?
        .into_iter()
        .map(|allocation| {
            serde_json::json!({
                "id": allocation.try_get::<Uuid, _>("id").unwrap_or_default(),
                "advance_invoice_id": allocation.try_get::<Uuid, _>("advance_invoice_id").unwrap_or_default(),
                "advance_invoice_number": allocation.try_get::<String, _>("advance_invoice_number").unwrap_or_default(),
                "amount_gross": decimal_to_string(allocation.try_get::<Decimal, _>("amount_gross").unwrap_or(Decimal::ZERO)),
                "created_at": allocation.try_get::<DateTime<Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            })
        })
        .collect::<Vec<_>>();
        Ok::<_, axum::response::Response>((available_prepayments, prepayment_allocations))
    };

    let (
        (
            creditable_lines,
            recipient,
            stored_document,
            storno_document,
            dunning_block,
            release_advance_rest,
        ),
        (
            credit_note_limit_gross,
            advance_settlement_state,
            advance_categories,
            expected_prepayment,
            release_checks,
        ),
        (mut line_items, supporting_documents, payment_proofs),
        (available_prepayments, prepayment_allocations),
    ) = tokio::try_join!(
        Box::pin(conn_a_fut),
        Box::pin(conn_b_fut),
        Box::pin(line_and_docs_fut),
        Box::pin(prepayments_fut),
    )?;

    let attach_line_days = !recipient
        .as_ref()
        .is_some_and(|recipient| recipient.is_third_party_payer());
    let recipient = recipient.map(|recipient| recipient.to_json());

    // Wave 2 (bounded to <= 4 concurrent pool checkouts, no open transaction).
    let line_days_and_supplier_fut = async {
        // The day each position was rendered, exactly as the printed invoice
        // dates it: the invoice of a third-party payer carries no visit days.
        if attach_line_days
            && let Err(e) = line_dates::attach_invoice_line_days(&state.db, &mut line_items).await
        {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load the service days of invoice positions");
        }
        // Re-billed supplier costs this invoice bills: a credit note below them
        // unbills the credited part (shown in the credit-note form).
        let supplier_cost_allocated_gross = sqlx::query_scalar::<_, Decimal>(
            r#"SELECT COALESCE(SUM(allocation.amount_gross), 0)
               FROM external_invoice_patient_invoice_allocations allocation
               JOIN external_invoices external ON external.id = allocation.external_invoice_id
               WHERE allocation.patient_invoice_id = $1
                 AND allocation.reversed_at IS NULL
                 AND external.status <> 'cancelled'"#,
        )
        .bind(invoice_id)
        .fetch_one(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice supplier cost allocations");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
        })?;
        Ok::<_, axum::response::Response>((line_items, supplier_cost_allocated_gross))
    };

    let advance_balances_fut = async {
        // Paid advances of the order not applied yet reduce what this invoice
        // still needs from the patient (same rule as the account statement).
        let advance_credit_available = if balance_due > Decimal::ZERO {
            advance_application::advance_credit_shares(&state.db, &[invoice_id])
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice advance credit");
                    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
                })?
                .get(&invoice_id)
                .copied()
                .unwrap_or(Decimal::ZERO)
        } else {
            Decimal::ZERO
        };
        // What a reminder may demand: the own open amount, less an unapplied paid
        // advance of the order. The dialog says so before submit (QA 2026-11-01,
        // R4-4). Credit on the recipient's other invoices is not netted; it is
        // named as available for Billing's credit transfer (owner decision
        // 2026-11-12).
        let reminder_amount = advance_application::invoice_amount_to_pay(&state.db, invoice_id)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice amount to pay");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
            })?
            .unwrap_or(balance_due);
        let recipient_credit_available = if balance_due > Decimal::ZERO {
            advance_application::recipient_credit_available(&state.db, invoice_id)
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, invoice_id = %invoice_id, "load recipient credit available");
                    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
                })?
        } else {
            Decimal::ZERO
        };
        Ok::<_, axum::response::Response>((
            advance_credit_available,
            reminder_amount,
            recipient_credit_available,
        ))
    };

    let credit_transfers_fut = async {
        let credit_transfers_history = credit_transfers::load_invoice_credit_transfers(
            state, invoice_id,
        )
        .await
        .map_err(|e| {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice credit transfers");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
        })?;
        let credit_transfer_targets = if refundable_cash_amount > Decimal::ZERO
            && !matches!(invoice_status.as_str(), "draft" | "cancelled")
        {
            credit_transfers::load_credit_transfer_targets(
                state,
                invoice_id,
                patient_id,
                &invoice_currency,
            )
            .await
            .map_err(|e| {
                tracing::error!(error = %e, invoice_id = %invoice_id, "load credit transfer targets");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
            })?
        } else {
            Vec::new()
        };
        Ok::<_, axum::response::Response>((credit_transfers_history, credit_transfer_targets))
    };

    let relations_and_mollie_fut = async {
        // Relatives of the patient the payer can be picked from (staff only).
        let payer_relation_options = if let Some(pid) = patient_id {
            sqlx::query(
                r#"SELECT relation.id, relation.related_name, relation.relation_type,
                          relative.patient_id AS related_patient_pid,
                          NULLIF(btrim(concat_ws(' ', relative.first_name, relative.last_name)), '')
                              AS related_patient_name,
                          (COALESCE(btrim(relation.address_street), '') <> ''
                           OR COALESCE(btrim(relative.address_street), '') <> '') AS has_address,
                          relation.is_default_payer
                   FROM patient_relations relation
                   LEFT JOIN patients relative ON relative.id = relation.related_patient_id
                   WHERE relation.patient_id = $1
                   ORDER BY relation.is_default_payer DESC, relation.is_emergency_contact DESC,
                            relation.created_at, relation.id"#,
            )
            .bind(pid)
            .fetch_all(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice payer relations");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
            })?
            .into_iter()
            .map(|relation| {
                json!({
                    "id": relation.try_get::<Uuid, _>("id").unwrap_or_default(),
                    "related_name": relation.try_get::<String, _>("related_name").unwrap_or_default(),
                    "relation_type": relation.try_get::<String, _>("relation_type").unwrap_or_default(),
                    "related_patient_pid": relation.try_get::<Option<String>, _>("related_patient_pid").unwrap_or_default(),
                    "related_patient_name": relation.try_get::<Option<String>, _>("related_patient_name").unwrap_or_default(),
                    "has_address": relation.try_get::<bool, _>("has_address").unwrap_or(false),
                    "is_default_payer": relation.try_get::<bool, _>("is_default_payer").unwrap_or(false),
                })
            })
            .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let mollie_issues = sqlx::query(
            r#"SELECT id, mollie_id, status, amount_gross, currency,
                      booking_problem, amount_refunded, amount_charged_back, updated_at
               FROM mollie_payments
               WHERE invoice_id = $1
                 AND (booking_problem IS NOT NULL
                      OR amount_refunded > 0
                      OR amount_charged_back > 0)
               ORDER BY updated_at DESC"#,
        )
        .bind(invoice_id)
        .fetch_all(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice mollie issues");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice")
        })?
        .into_iter()
        .map(|issue| {
            json!({
                "id": issue.try_get::<Uuid, _>("id").unwrap_or_default(),
                "mollie_id": issue.try_get::<String, _>("mollie_id").unwrap_or_default(),
                "status": issue.try_get::<String, _>("status").unwrap_or_default(),
                "amount_gross": decimal_to_string(issue.try_get::<Decimal, _>("amount_gross").unwrap_or(Decimal::ZERO)),
                "currency": issue.try_get::<String, _>("currency").unwrap_or_else(|_| invoice_currency.clone()),
                "booking_problem": issue.try_get::<Option<String>, _>("booking_problem").unwrap_or_default(),
                "amount_refunded": decimal_to_string(issue.try_get::<Decimal, _>("amount_refunded").unwrap_or(Decimal::ZERO)),
                "amount_charged_back": decimal_to_string(issue.try_get::<Decimal, _>("amount_charged_back").unwrap_or(Decimal::ZERO)),
                "updated_at": issue.try_get::<DateTime<Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            })
        })
        .collect::<Vec<_>>();
        Ok::<_, axum::response::Response>((payer_relation_options, mollie_issues))
    };

    let (
        (line_items, supplier_cost_allocated_gross),
        (advance_credit_available, reminder_amount, recipient_credit_available),
        (credit_transfers_history, credit_transfer_targets),
        (payer_relation_options, mollie_issues),
    ) = tokio::try_join!(
        Box::pin(line_days_and_supplier_fut),
        Box::pin(advance_balances_fut),
        Box::pin(credit_transfers_fut),
        Box::pin(relations_and_mollie_fut),
    )?;

    let patient_name_opt = patient_id.map(|_| {
        format!(
            "{} {}",
            row.try_get::<Option<String>, _>("first_name")
                .unwrap_or_default()
                .unwrap_or_default(),
            row.try_get::<Option<String>, _>("last_name")
                .unwrap_or_default()
                .unwrap_or_default()
        )
        .trim()
        .to_string()
    });
    let patient_pid_opt = row
        .try_get::<Option<String>, _>("patient_pid")
        .unwrap_or_default();

    let payer_json = serde_json::json!({
        "patient_id": row.try_get::<Option<Uuid>, _>("payer_patient_id").unwrap_or_default(),
        "patient_name": row.try_get::<Option<String>, _>("payer_patient_name").unwrap_or_default(),
        "patient_pid": row.try_get::<Option<String>, _>("payer_patient_pid").unwrap_or_default(),
        "role": row.try_get::<Option<String>, _>("payer_role").unwrap_or_default(),
        "patient_relation_id": row.try_get::<Option<Uuid>, _>("payer_patient_relation_id").unwrap_or_default(),
        "contact_name": row.try_get::<Option<String>, _>("payer_contact_name").unwrap_or_default(),
        // Who pays by the order: a parent may only receive the invoice
        // while the other pays and contracts (QA 2026-11-01, V3).
        "order_contact_name": row.try_get::<Option<String>, _>("order_payer_contact_name").unwrap_or_default(),
        // The box "Организация" of the payer dialog: the stored answer,
        // else how the screening takes the name (legal form).
        "contact_is_organisation": payer::contact_organisation_shown_with(
            row.try_get::<Option<String>, _>("payer_contact_name").unwrap_or_default(),
            row.try_get::<Option<bool>, _>("payer_contact_is_organisation").unwrap_or_default(),
            |name| deps.contact_name_is_organisation(name),
        ),
        "contact_email": row.try_get::<Option<String>, _>("payer_contact_email").unwrap_or_default(),
        "contact_phone": row.try_get::<Option<String>, _>("payer_contact_phone").unwrap_or_default(),
        "contact_relationship": row.try_get::<Option<String>, _>("payer_contact_relationship").unwrap_or_default(),
        "relation_type": row.try_get::<Option<String>, _>("payer_relation_type").unwrap_or_default(),
        "relation_patient_name": row.try_get::<Option<String>, _>("payer_relation_patient_name").unwrap_or_default(),
        "relation_patient_pid": row.try_get::<Option<String>, _>("payer_relation_patient_pid").unwrap_or_default(),
        "address_supplement": row.try_get::<Option<String>, _>("payer_address_supplement").unwrap_or_default(),
        "address_street": row.try_get::<Option<String>, _>("payer_address_street").unwrap_or_default(),
        "address_zip": row.try_get::<Option<String>, _>("payer_address_zip").unwrap_or_default(),
        "address_city": row.try_get::<Option<String>, _>("payer_address_city").unwrap_or_default(),
        "address_country": row.try_get::<Option<String>, _>("payer_address_country").unwrap_or_default(),
        "vat_id": row.try_get::<Option<String>, _>("payer_vat_id").unwrap_or_default(),
        "tax_number": row.try_get::<Option<String>, _>("payer_tax_number").unwrap_or_default(),
        "buyer_reference": row.try_get::<Option<String>, _>("payer_buyer_reference").unwrap_or_default(),
        "provider_id": row.try_get::<Option<Uuid>, _>("recipient_provider_id").unwrap_or_default(),
        "provider_name": row.try_get::<Option<String>, _>("recipient_provider_name").unwrap_or_default(),
        "provider_doctor_id": row.try_get::<Option<Uuid>, _>("recipient_provider_doctor_id").unwrap_or_default(),
        "provider_doctor_name": row.try_get::<Option<String>, _>("recipient_provider_doctor_name").unwrap_or_default(),
        "entity_type": row.try_get::<Option<String>, _>("recipient_entity_type").unwrap_or_default(),
        "entity_id": row.try_get::<Option<Uuid>, _>("recipient_entity_id").unwrap_or_default(),
        "notes": row.try_get::<Option<String>, _>("payer_notes").unwrap_or_default(),
        "updated_at": row.try_get::<Option<DateTime<Utc>>, _>("payer_updated_at").unwrap_or_default().map(|v| v.to_rfc3339()),
    });

    let mut detail = serde_json::json!({
        "advance_categories": advance_categories,
        "expected_prepayment_gross": expected_prepayment.map(decimal_to_string),
        "release_advance_rest_gross": decimal_to_string(release_advance_rest),
        "mollie_issues": mollie_issues,
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "quote_id": row.try_get::<Option<Uuid>, _>("quote_id").unwrap_or_default(),
        "quote_number": row
            .try_get::<Option<String>, _>("quote_number")
            .unwrap_or_default()
            .filter(|_| invoice_bills_quote(&detail_invoice_type, &line_items)),
        "recipient": recipient,
        "release_checks": release_checks,
        "stored_document": stored_document,
        "storno_document": storno_document,
        "dunning_block": dunning_block,
        "payer_relation_options": payer_relation_options,
        "order_id": invoice_order_id,
        "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
        "contract_id": row.try_get::<Option<Uuid>, _>("contract_id").unwrap_or_default(),
        "patient_id": patient_id,
        "patient_name": patient_name_opt,
        "patient_pid": patient_pid_opt,
        "invoice_number": row.try_get::<Option<String>, _>("invoice_number").unwrap_or_default(),
        "released_at": row.try_get::<Option<DateTime<Utc>>, _>("released_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "invoice_type": detail_invoice_type,
                    "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
        "status": row.try_get::<String, _>("status").unwrap_or_default(),
        "display_status": invoice_display_status(&invoice_status, total_gross, credited_amount),
        "issued_at": row.try_get::<DateTime<Utc>, _>("issued_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
        "due_date": row.try_get::<Option<NaiveDate>, _>("due_date").unwrap_or_default().map(|v| v.to_string()),
        // The term a release without a due date gives (invoice date + days).
        "payment_term_days": payment_term_days_from(row.try_get::<Option<String>, _>("payment_term_days_setting").unwrap_or_default().as_deref()),
        // Noted on the draft, recorded and printed with the release.
        "payment_received": row
            .try_get::<Option<NaiveDate>, _>("payment_received_on")
            .unwrap_or_default()
            .map(|received_on| json!({
                "received_on": received_on.to_string(),
                "amount_gross": row
                    .try_get::<Option<Decimal>, _>("payment_received_amount")
                    .unwrap_or_default()
                    .map(decimal_to_string),
                "payment_method": row
                    .try_get::<Option<String>, _>("payment_received_method")
                    .unwrap_or_default(),
            })),
        "service_period": row
            .try_get::<Option<NaiveDate>, _>("service_period_to")
            .unwrap_or_default()
            .map(|to| json!({
                "from": row
                    .try_get::<Option<NaiveDate>, _>("service_period_from")
                    .unwrap_or_default()
                    .map(|from| from.to_string()),
                "to": to.to_string(),
            })),
        "total_net": decimal_to_string(row.try_get::<Decimal, _>("total_net").unwrap_or(Decimal::ZERO)),
        "total_vat": decimal_to_string(row.try_get::<Decimal, _>("total_vat").unwrap_or(Decimal::ZERO)),
        "total_gross": decimal_to_string(total_gross),
        "credited_amount": decimal_to_string(credited_amount),
        "adjusted_total_gross": decimal_to_string((total_gross - credited_amount).max(Decimal::ZERO)),
        "paid_amount": decimal_to_string(paid_amount),
        "prepayment_applied_amount": decimal_to_string(prepayment_applied_amount),
        "balance_due": decimal_to_string(balance_due),
        "advance_credit_available": decimal_to_string(advance_credit_available),
        "amount_to_pay": decimal_to_string((balance_due - advance_credit_available).max(Decimal::ZERO)),
        "reminder_amount": decimal_to_string(reminder_amount),
        "credit_balance": decimal_to_string(credit_balance),
        "refundable_cash_amount": decimal_to_string(refundable_cash_amount),
        "credit_transfers": credit_transfers_history,
        "credit_transfer_targets": credit_transfer_targets,
        "available_prepayments": available_prepayments,
        "prepayment_allocations": prepayment_allocations,
        "advance_settlement": advance_settlement_state,
        "payment_proofs": payment_proofs,
        "supplier_cost_allocated_gross": decimal_to_string(supplier_cost_allocated_gross),
        "paid_at": row.try_get::<Option<DateTime<Utc>>, _>("paid_at").unwrap_or_default().map(|v| v.to_rfc3339()),
        "line_items": line_items,
        "creditable_lines": creditable_lines,
        "credit_note_limit_gross": decimal_to_string(credit_note_limit_gross),
        "supporting_documents": supporting_documents,
        "portal_visible": row.try_get::<bool, _>("portal_visible").unwrap_or(true),
        "hide_amounts_from_patient": row.try_get::<bool, _>("hide_amounts_from_patient").unwrap_or(false),
        "line_items_visible_to_patient": row.try_get::<bool, _>("line_items_visible_to_patient").unwrap_or(true),
        "pdf_visible_to_patient": row.try_get::<bool, _>("pdf_visible_to_patient").unwrap_or(true),
        "portal_visibility": row_invoice_portal_visibility(&row),
        "visibility_note": row.try_get::<Option<String>, _>("visibility_note").unwrap_or_default(),
        "visibility_updated_at": row.try_get::<Option<DateTime<Utc>>, _>("visibility_updated_at").unwrap_or_default().map(|v| v.to_rfc3339()),
        "payer": payer_json,
        "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
        // Staff only (removed for the portal, see STAFF_ONLY_INVOICE_KEYS).
        "internal_note": row.try_get::<Option<String>, _>("internal_note").unwrap_or_default(),
        "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
        "updated_at": row.try_get::<DateTime<Utc>, _>("updated_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
    });
    // Credit on the recipient's other invoices: named, not netted (owner
    // decision 2026-11-12). Set here to keep the long json! object above
    // within the macro recursion limit.
    detail["recipient_credit_available"] =
        serde_json::json!(decimal_to_string(recipient_credit_available));
    detail["invoice_scope"] = json!(
        row.try_get::<String, _>("invoice_scope")
            .unwrap_or_else(|_| "patient".to_string())
    );
    // The order a counterparty invoice was earned on: internal, staff only
    // (see STAFF_ONLY_INVOICE_KEYS).
    detail["related_order_id"] = json!(
        row.try_get::<Option<Uuid>, _>("related_order_id")
            .unwrap_or_default()
    );
    detail["related_order_number"] = json!(
        row.try_get::<Option<String>, _>("related_order_number")
            .unwrap_or_default()
    );
    detail["related_order_patient_id"] = json!(
        row.try_get::<Option<Uuid>, _>("related_order_patient_id")
            .unwrap_or_default()
    );
    detail["related_order_patient_pid"] = json!(
        row.try_get::<Option<String>, _>("related_order_patient_pid")
            .unwrap_or_default()
    );
    detail["recipient_language"] = json!(
        row.try_get::<Option<String>, _>("recipient_language")
            .unwrap_or_default()
    );
    detail["recipient_provider_id"] = json!(
        row.try_get::<Option<Uuid>, _>("recipient_provider_id")
            .unwrap_or_default()
    );
    detail["recipient_provider_name"] = json!(
        row.try_get::<Option<String>, _>("recipient_provider_name")
            .unwrap_or_default()
    );
    detail["recipient_provider_doctor_id"] = json!(
        row.try_get::<Option<Uuid>, _>("recipient_provider_doctor_id")
            .unwrap_or_default()
    );
    detail["recipient_provider_doctor_name"] = json!(
        row.try_get::<Option<String>, _>("recipient_provider_doctor_name")
            .unwrap_or_default()
    );
    detail["recipient_entity_type"] = json!(
        row.try_get::<Option<String>, _>("recipient_entity_type")
            .unwrap_or_default()
    );
    detail["recipient_entity_id"] = json!(
        row.try_get::<Option<Uuid>, _>("recipient_entity_id")
            .unwrap_or_default()
    );
    detail["payer_vat_id"] = json!(
        row.try_get::<Option<String>, _>("payer_vat_id")
            .unwrap_or_default()
    );
    detail["payer_tax_number"] = json!(
        row.try_get::<Option<String>, _>("payer_tax_number")
            .unwrap_or_default()
    );
    detail["payer_buyer_reference"] = json!(
        row.try_get::<Option<String>, _>("payer_buyer_reference")
            .unwrap_or_default()
    );
    Ok(Some(detail))
}

pub(super) async fn get_invoice<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if !can_read_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    match load_invoice_detail(&state, invoice_id, &auth, &deps).await {
        Ok(Some(invoice)) => Json(invoice).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(resp) => resp,
    }
}
