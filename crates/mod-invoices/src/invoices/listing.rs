use std::collections::HashSet;

use crate::PatientViewRuleScope;

use super::*;

/// Preloaded per-request RBAC scope for `GET /invoices`, avoiding the N+1
/// per-row `can_access_invoice` database loop while preserving 100% identical
/// authorization semantics across all roles (`Ceo`, `CeoAssistant`, `Billing`,
/// `ItAdmin`, `Patient`, `PatientManager`, `TeamleadInterpreter`, `Interpreter`,
/// `Concierge`, `Sales`).
enum InvoiceListAccessScope<R> {
    Ceo,
    ItAdmin,
    Patient {
        assigned_patients: HashSet<Uuid>,
    },
    Billing {
        view_rules: R,
        can_view_patients: bool,
    },
    AssignedStaff {
        view_rules: R,
        assigned_patients: HashSet<Uuid>,
        can_view_patients: bool,
    },
}

impl<R: PatientViewRuleScope> InvoiceListAccessScope<R> {
    async fn load<D>(
        state: &AppState,
        auth: &AuthUser,
        deps: &D,
    ) -> Result<Self, axum::response::Response>
    where
        D: InvoicesDeps<PatientViewRules = R>,
    {
        match auth.role {
            Role::Ceo => Ok(Self::Ceo),
            Role::ItAdmin => Ok(Self::ItAdmin),
            Role::Patient => {
                let assigned_patients =
                    gmed_ops_core::access::load_active_patient_assignment_set(
                        &state.db,
                        auth.user_id,
                    )
                    .await
                    .map_err(|e| {
                        tracing::error!(error = %e, user_id = %auth.user_id, "validate own patient access");
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to validate patient access",
                        )
                    })?;
                Ok(Self::Patient { assigned_patients })
            }
            Role::CeoAssistant | Role::Billing => {
                let view_rules = deps.load_patient_view_rule_scope(state, auth).await?;
                Ok(Self::Billing {
                    view_rules,
                    can_view_patients: auth.can(Capability::PatientsView),
                })
            }
            _ => {
                let assignments_fut = async {
                    gmed_ops_core::access::load_active_patient_assignment_set(
                        &state.db,
                        auth.user_id,
                    )
                    .await
                    .map_err(|e| {
                        tracing::error!(error = %e, user_id = %auth.user_id, "Failed to validate patient assignment");
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to validate patient access",
                        )
                    })
                };
                let (view_rules, assigned_patients) = tokio::try_join!(
                    deps.load_patient_view_rule_scope(state, auth),
                    assignments_fut,
                )?;
                Ok(Self::AssignedStaff {
                    view_rules,
                    assigned_patients,
                    can_view_patients: auth.can(Capability::PatientsView),
                })
            }
        }
    }

    fn can_access_invoice(&self, patient_id: Option<Uuid>) -> bool {
        match (self, patient_id) {
            (Self::Ceo, _) => true,
            (Self::Billing { .. }, None) => true,
            (Self::ItAdmin | Self::Patient { .. } | Self::AssignedStaff { .. }, None) => false,
            (Self::ItAdmin, Some(_)) => false,
            (Self::Patient { assigned_patients }, Some(pid)) => assigned_patients.contains(&pid),
            (
                Self::Billing {
                    view_rules,
                    can_view_patients,
                },
                Some(pid),
            ) => view_rules.decision(pid).unwrap_or(*can_view_patients),
            (
                Self::AssignedStaff {
                    view_rules,
                    assigned_patients,
                    can_view_patients,
                },
                Some(pid),
            ) => {
                if !assigned_patients.contains(&pid) {
                    return false;
                }
                match view_rules.decision(pid) {
                    Some(false) => false,
                    Some(true) => true,
                    None => *can_view_patients,
                }
            }
        }
    }
}

pub(super) async fn list_my_invoices<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListMyInvoicesQuery>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }

    if let Some(ref status) = query.status
        && !is_valid_invoice_status_filter(status)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid invoice status");
    }

    let patient_id = match deps.resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let filter_advance_covered = query.status.as_deref() == Some("advance_covered");
    let sql_status_filter = if filter_advance_covered {
        None
    } else {
        query.status.clone()
    };

    match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT i.id, i.quote_id, i.order_id, i.patient_id, i.invoice_number, i.invoice_type,
                  i.status, i.issued_at, i.due_date, i.total_net, i.total_vat, i.total_gross,
                  i.paid_amount, i.credited_amount, i.prepayment_applied_amount, i.paid_at, i.notes,
                  i.created_at, i.updated_at, i.released_at,
                  i.portal_visible, i.hide_amounts_from_patient, i.line_items_visible_to_patient,
                  i.pdf_visible_to_patient, i.line_items,
                  o.order_number, i.currency, q.quote_number,
                  -- A minor's invoice to the other parent (the contracting
                  -- one): that parent pays it (owner decision 2026-11-13).
                  {other_representative} AS other_representative_payer,
                  EXISTS (
                    SELECT 1 FROM invoice_storno_documents storno WHERE storno.invoice_id = i.id
                  ) AS has_storno_document,
                  -- A third party (Kostenübernehmer) receives and pays it:
                  -- not the patient's own debt (owner decision 2026-11-12).
                  COALESCE((i.recipient_snapshot ->> 'is_payer')::boolean, false)
                  AND (CASE WHEN i.payer_patient_id IS NOT NULL
                                 OR i.payer_patient_relation_id IS NOT NULL
                                 OR NULLIF(btrim(i.payer_contact_name), '') IS NOT NULL
                            THEN i.payer_role ELSE o.payer_role END)
                      IS NOT DISTINCT FROM 'cost_bearer' AS third_party_payer,
                  i.recipient_snapshot ->> 'name' AS third_party_payer_name,
                  COALESCE((
                    SELECT count(*)::bigint
                    FROM documents d
                    WHERE d.patient_id = i.patient_id
                      AND d.order_id IS NOT DISTINCT FROM i.order_id
                      AND d.uploaded_by = $1
                      AND d.ursprung = 'patient_portal'
                      AND d.art = 'payment_proof'
                      AND (
                           d.auto_name ILIKE '%' || i.invoice_number || '%'
                        OR COALESCE(d.notes, '') ILIKE '%' || i.invoice_number || '%'
                        OR COALESCE(d.notes, '') ILIKE '%' || i.id::text || '%'
                      )
                  ), 0) AS payment_proof_count,
                  (
                    SELECT max(d.created_at)
                    FROM documents d
                    WHERE d.patient_id = i.patient_id
                      AND d.order_id IS NOT DISTINCT FROM i.order_id
                      AND d.uploaded_by = $1
                      AND d.ursprung = 'patient_portal'
                      AND d.art = 'payment_proof'
                      AND (
                           d.auto_name ILIKE '%' || i.invoice_number || '%'
                        OR COALESCE(d.notes, '') ILIKE '%' || i.invoice_number || '%'
                        OR COALESCE(d.notes, '') ILIKE '%' || i.id::text || '%'
                      )
                  ) AS last_payment_proof_at
           FROM invoices i
           LEFT JOIN orders o ON o.id = i.order_id
           LEFT JOIN quotes q ON q.id = i.quote_id
           WHERE i.patient_id = $2
             -- Issued invoices only: a draft, or a draft cancelled before
             -- release, never reached the patient.
             AND i.released_at IS NOT NULL
             AND i.portal_visible = true
             AND portal_item_visible(i.patient_id, 'invoice', i.id::text)
             AND ($3::text IS NULL
                  OR invoice_display_status(i.status, i.total_gross, i.credited_amount) = $3)
           ORDER BY i.issued_at DESC, i.created_at DESC"#,
        other_representative = payer::other_representative_payer_sql("i", "$1"),
    )))
    .bind(auth.user_id)
    .bind(patient_id)
    .bind(sql_status_filter)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let invoice_ids: Vec<Uuid> = rows
                .iter()
                .filter_map(|row| row.try_get::<Uuid, _>("id").ok())
                .collect();
            let amounts_to_pay =
                advance_application::invoice_amounts_to_pay(&state.db, &invoice_ids)
                    .await
                    .unwrap_or_default();
            let mut items = rows
                .into_iter()
                .filter_map(|row| {
                    let id = row.try_get::<Uuid, _>("id").unwrap_or_default();
                    let status_str = row.try_get::<String, _>("status").unwrap_or_default();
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
                    let balance_due = invoice_balance_due(
                        &status_str,
                        total_gross,
                        credited_amount,
                        paid_amount,
                        prepayment_applied_amount,
                    );
                    let amount_to_pay = amounts_to_pay
                        .get(&id)
                        .copied()
                        .unwrap_or(balance_due)
                        .clamp(Decimal::ZERO, balance_due);
                    let advance_credit_available =
                        (balance_due - amount_to_pay).max(Decimal::ZERO).round_cents();
                    if filter_advance_covered
                        && !(balance_due > Decimal::ZERO
                            && amount_to_pay == Decimal::ZERO
                            && advance_credit_available > Decimal::ZERO)
                    {
                        return None;
                    }

                    let invoice_type = row.try_get::<String, _>("invoice_type").unwrap_or_default();
                    let line_items = row
                        .try_get::<Value, _>("line_items")
                        .unwrap_or_else(|_| Value::Array(Vec::new()));
                    let mut invoice = serde_json::json!({
                        "id": id,
                        "quote_id": row.try_get::<Option<Uuid>, _>("quote_id").unwrap_or_default(),
                        "quote_number": row
                            .try_get::<Option<String>, _>("quote_number")
                            .unwrap_or_default()
                            .filter(|_| invoice_bills_quote(&invoice_type, &line_items)),
                        "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
                        "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
                        "patient_id": row.try_get::<Uuid, _>("patient_id").unwrap_or_default(),
                        "invoice_number": row.try_get::<Option<String>, _>("invoice_number").unwrap_or_default(),
                        "released_at": row.try_get::<Option<DateTime<Utc>>, _>("released_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "invoice_type": invoice_type,
                        "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
                        "status": status_str,
                        "display_status": invoice_display_status(&status_str, total_gross, credited_amount),
                        "has_storno_document": row.try_get::<bool, _>("has_storno_document").unwrap_or(false),
                        "issued_at": row.try_get::<DateTime<Utc>, _>("issued_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                        "due_date": row.try_get::<Option<NaiveDate>, _>("due_date").unwrap_or_default().map(|value| value.to_string()),
                        "total_net": decimal_to_string(row.try_get::<Decimal, _>("total_net").unwrap_or(Decimal::ZERO)),
                        "total_vat": decimal_to_string(row.try_get::<Decimal, _>("total_vat").unwrap_or(Decimal::ZERO)),
                        "total_gross": decimal_to_string(total_gross),
                        "credited_amount": decimal_to_string(credited_amount),
                        "adjusted_total_gross": decimal_to_string((total_gross - credited_amount).max(Decimal::ZERO)),
                        "paid_amount": decimal_to_string(paid_amount),
                        "prepayment_applied_amount": decimal_to_string(prepayment_applied_amount),
                        "balance_due": decimal_to_string(balance_due),
                        "advance_credit_available": decimal_to_string(advance_credit_available),
                        "amount_to_pay": decimal_to_string(amount_to_pay),
                        "credit_balance": decimal_to_string((paid_amount + prepayment_applied_amount - (total_gross - credited_amount)).max(Decimal::ZERO)),
                        "paid_at": row.try_get::<Option<DateTime<Utc>>, _>("paid_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
                        "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                        "updated_at": row.try_get::<DateTime<Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                        "payment_proof_count": row.try_get::<i64, _>("payment_proof_count").unwrap_or(0),
                        "last_payment_proof_at": row.try_get::<Option<DateTime<Utc>>, _>("last_payment_proof_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "portal_visibility": row_invoice_portal_visibility(&row),
                    });
                    let cost_bearer = row.try_get::<bool, _>("third_party_payer").unwrap_or(false);
                    // The other parent's invoice is shown like a third
                    // party's: not the viewer's debt, no payment proof
                    // (owner decision 2026-11-13).
                    let other_representative = !cost_bearer
                        && row
                            .try_get::<bool, _>("other_representative_payer")
                            .unwrap_or(false);
                    let third_party = cost_bearer || other_representative;
                    invoice["third_party_payer"] = serde_json::json!(third_party);
                    invoice["payer_is_representative"] = serde_json::json!(other_representative);
                    invoice["third_party_payer_name"] = if third_party {
                        serde_json::json!(row.try_get::<Option<String>, _>("third_party_payer_name").unwrap_or_default())
                    } else {
                        Value::Null
                    };
                    redact_patient_invoice_payload(&mut invoice);
                    Some(invoice)
                })
                .collect::<Vec<_>>();
            online_payment::mark_online_payment(&state, auth.user_id, patient_id, &mut items).await;
            Json(items).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, user_id = %auth.user_id, "list my invoices");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to list invoices")
        }
    }
}

pub(super) async fn get_my_invoice<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }

    let patient_id = match deps.resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    let Some(mut invoice) = (match load_invoice_detail(&state, invoice_id, &auth, &deps).await {
        Ok(value) => value,
        Err(resp) => return resp,
    }) else {
        return err(StatusCode::NOT_FOUND, "Invoice not found");
    };

    if invoice
        .get("patient_id")
        .and_then(Value::as_str)
        .map(|value| value != patient_id.to_string())
        .unwrap_or(true)
    {
        return err(StatusCode::NOT_FOUND, "Invoice not found");
    }
    // Only issued invoices reach the patient; a draft cancelled before its
    // release was never issued.
    if invoice.get("released_at").is_none_or(Value::is_null) {
        return err(StatusCode::NOT_FOUND, "Invoice not found");
    }
    if !invoice
        .get("portal_visibility")
        .and_then(|value| value.get("visible_to_patient"))
        .and_then(Value::as_bool)
        .unwrap_or(true)
    {
        return err(StatusCode::NOT_FOUND, "Invoice not found");
    }

    let invoice_number = invoice
        .get("invoice_number")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    let proof_row = match sqlx::query(
        r#"SELECT COALESCE(count(*)::bigint, 0) AS payment_proof_count,
                  max(created_at) AS last_payment_proof_at
           FROM documents
           WHERE patient_id = $1
             AND order_id IS NOT DISTINCT FROM $2
             AND uploaded_by = $3
             AND ursprung = 'patient_portal'
             AND art = 'payment_proof'
             AND (
                  auto_name ILIKE '%' || $4 || '%'
               OR COALESCE(notes, '') ILIKE '%' || $4 || '%'
               OR COALESCE(notes, '') ILIKE '%' || $5::text || '%'
             )"#,
    )
    .bind(patient_id)
    .bind(
        invoice
            .get("order_id")
            .and_then(Value::as_str)
            .and_then(|value| Uuid::parse_str(value).ok()),
    )
    .bind(auth.user_id)
    .bind(invoice_number)
    .bind(invoice_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load my invoice proof summary");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load invoice");
        }
    };

    if let Some(map) = invoice.as_object_mut() {
        let has_storno_document = map
            .get("storno_document")
            .is_some_and(|value| !value.is_null());
        map.insert(
            "has_storno_document".to_string(),
            serde_json::json!(has_storno_document),
        );
        map.insert(
            "payment_proof_count".to_string(),
            serde_json::json!(
                proof_row
                    .try_get::<i64, _>("payment_proof_count")
                    .unwrap_or(0)
            ),
        );
        map.insert(
            "last_payment_proof_at".to_string(),
            serde_json::json!(
                proof_row
                    .try_get::<Option<DateTime<Utc>>, _>("last_payment_proof_at")
                    .unwrap_or_default()
                    .map(|value| value.to_rfc3339())
            ),
        );
    }

    redact_patient_invoice_payload(&mut invoice);
    let mut single = vec![invoice];
    online_payment::mark_online_payment(&state, auth.user_id, patient_id, &mut single).await;
    let invoice = single.pop().unwrap_or(Value::Null);
    Json(invoice).into_response()
}

pub(super) async fn list_invoices<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListInvoicesQuery>,
    deps: D,
) -> axum::response::Response {
    if !can_read_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    if let Some(ref status) = query.status
        && !is_valid_invoice_status_filter(status)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid invoice status");
    }
    if let Some(ref invoice_type) = query.invoice_type
        && !is_valid_invoice_type(invoice_type)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid invoice type");
    }
    let scope_filter = match query.scope.as_deref().map(str::trim) {
        None | Some("") | Some("all") => None,
        Some("patient") => Some("patient"),
        Some("counterparty") => Some("counterparty"),
        Some(_) => return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid invoice scope"),
    };
    let page = match normalize_invoice_list_page(query.page) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let per_page = match normalize_invoice_list_per_page(query.per_page) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let overdue_filter = query.status.as_deref() == Some("overdue");
    let advance_covered_filter = query.status.as_deref() == Some(INVOICE_FILTER_ADVANCE_COVERED);

    match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT i.id, {ADDRESSED_PATIENT_SQL} AS addressed_patient_id, i.invoice_scope, i.quote_id, i.order_id, i.patient_id, i.invoice_number, i.invoice_type,
                  i.status, i.issued_at, i.due_date, i.total_net, i.total_vat, i.total_gross,
                  i.paid_amount, i.credited_amount, i.prepayment_applied_amount, i.paid_at, i.created_at, i.updated_at,
                  i.released_at,
                  i.portal_visible, i.hide_amounts_from_patient, i.line_items_visible_to_patient,
                  i.pdf_visible_to_patient, i.payer_contact_name, i.payer_contact_relationship,
                  i.recipient_provider_id, i.recipient_provider_doctor_id,
                  i.recipient_entity_type, i.recipient_entity_id,
                  i.payer_vat_id, i.payer_tax_number, i.payer_buyer_reference,
                  i.recipient_language, i.line_items,
                  rcpt.value ->> 'name' AS recipient_name,
                  COALESCE((rcpt.value ->> 'is_payer')::boolean, false) AS recipient_is_payer,
                  rcpt.value ->> 'kind' AS recipient_kind,
                  rcpt.value ->> 'entity_type' AS resolved_entity_type,
                  o.order_number, i.currency, q.quote_number, p.first_name, p.last_name, p.patient_id AS patient_pid,
                  block.reason AS dunning_block_reason, block.blocked_at AS dunning_blocked_at,
                  i.related_order_id, related_order.order_number AS related_order_number
           FROM invoices i
           LEFT JOIN invoice_dunning_blocks block
             ON block.invoice_id = i.id AND block.cleared_at IS NULL
           LEFT JOIN orders related_order ON related_order.id = i.related_order_id
           LEFT JOIN orders o ON o.id = i.order_id
           LEFT JOIN patients p ON p.id = i.patient_id
           LEFT JOIN providers rprov ON rprov.id = i.recipient_provider_id
           LEFT JOIN provider_doctors rdoc ON rdoc.id = i.recipient_provider_doctor_id
           LEFT JOIN quotes q ON q.id = i.quote_id
           CROSS JOIN LATERAL (
               SELECT COALESCE(i.recipient_snapshot, invoice_recipient_resolve(
                   i.patient_id, i.payer_patient_id, i.payer_patient_relation_id,
                   i.payer_contact_name, i.payer_contact_email,
                   i.payer_address_street, i.payer_address_zip, i.payer_address_city,
                   i.payer_address_country, i.payer_address_supplement,
                   i.recipient_provider_id, i.recipient_provider_doctor_id,
                   i.recipient_entity_type, i.recipient_entity_id,
                   i.payer_vat_id, i.payer_tax_number, i.payer_buyer_reference)) AS value
           ) rcpt
           WHERE ($1::text IS NULL
                   OR de_normalize(concat_ws(' ',
                        i.invoice_number, o.order_number, related_order.order_number,
                        i.currency, q.quote_number,
                        p.patient_id, p.first_name, p.last_name,
                        p.email, p.phone_primary, p.phone_secondary,
                        rprov.name, rprov.legal_name, rdoc.name, rdoc.display_name,
                        i.payer_contact_name, i.payer_contact_email, i.payer_contact_phone,
                        i.payer_vat_id, i.payer_buyer_reference,
                        rcpt.value ->> 'name', rcpt.value ->> 'email'
                      )) LIKE de_normalize($1)
                   -- The numbers of its credit notes (CN-, CNR-) and its
                   -- cancellation document (STORNO-) find the invoice (QA T5-28).
                   OR EXISTS (
                       SELECT 1 FROM invoice_credit_note_transactions credit
                       WHERE credit.invoice_id = i.id
                         AND de_normalize(credit.document_number) LIKE de_normalize($1))
                   OR EXISTS (
                       SELECT 1 FROM invoice_storno_documents storno
                       WHERE storno.invoice_id = i.id
                         AND de_normalize(storno.document_number) LIKE de_normalize($1))
                   OR (length(regexp_replace($1, '\D', '', 'g')) >= 3
                       AND phone_digits(concat_ws(' ', p.phone_primary, p.phone_secondary)) LIKE '%' || regexp_replace($1, '\D', '', 'g') || '%'))
             AND ($2::uuid IS NULL OR i.patient_id = $2)
             AND ($3::uuid IS NULL OR i.order_id = $3
                  OR ($10::bool IS TRUE
                      AND i.order_id IS NULL
                      AND EXISTS (
                          SELECT 1 FROM orders lined_order
                          WHERE lined_order.id = $3
                            AND i.patient_id = lined_order.patient_id
                            AND UPPER(i.currency) = UPPER(lined_order.currency))
                      AND EXISTS (
                          SELECT 1
                          FROM jsonb_array_elements(
                              CASE WHEN jsonb_typeof(i.line_items) = 'array'
                                   THEN i.line_items ELSE '[]'::jsonb END) AS line(value)
                          WHERE line.value ->> 'source_order_id' = $3::text)))
             AND ($4::uuid IS NULL OR i.quote_id = $4)
             AND ($5::text IS NULL
                  OR invoice_display_status(i.status, i.total_gross, i.credited_amount) = $5
                  OR ($5::text = 'advance_covered'
                      AND i.invoice_type <> 'advance'
                      AND i.status IN ('sent', 'partially_paid', 'overdue')))
             AND ($6::text IS NULL OR i.invoice_type = $6)
             -- A deleted draft (cancelled before its release, see `drafts`)
             -- is left out unless cancelled invoices are asked for.
             AND (i.status <> 'cancelled' OR i.released_at IS NOT NULL
                  OR $5::text = 'cancelled')
             -- The rule of `invoices_30d` in stats.rs (load_billing_kpis).
             AND ($7::int IS NULL
                  OR (i.created_at >= now() - make_interval(days => $7::int)
                      AND i.status NOT IN ('draft', 'cancelled')))
             -- The rule of `open_advance_requests` in company_financials.rs.
             AND ($8::bool IS NOT TRUE
                  OR (i.status IN ('sent', 'partially_paid', 'overdue')
                      AND i.total_gross - i.credited_amount - i.paid_amount > 0))
             AND ($9::text IS NULL OR i.invoice_scope = $9)
           ORDER BY i.issued_at DESC, i.created_at DESC"#
    )))
    .bind(query.search.as_ref().map(|value| format!("%{}%", value.trim())))
    .bind(query.patient_id)
    .bind(query.order_id)
    .bind(query.quote_id)
    .bind(query.status)
    .bind(query.invoice_type)
    .bind(query.created_within_days.map(|days| days.clamp(1, 3660)))
    .bind(query.open)
    .bind(scope_filter)
    .bind(query.order_lines)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let access_scope = if rows.is_empty() {
                None
            } else {
                match InvoiceListAccessScope::load(&state, &auth, &deps).await {
                    Ok(scope) => Some(scope),
                    Err(resp) => return resp,
                }
            };
            let mut items = Vec::new();
            for row in rows {
                let patient_id = row
                    .try_get::<Option<Uuid>, _>("patient_id")
                    .unwrap_or_default();
                let addressed_patient_id = row
                    .try_get::<Option<Uuid>, _>("addressed_patient_id")
                    .unwrap_or_default();
                if let Some(ref scope) = access_scope
                    && !(scope.can_access_invoice(patient_id)
                        && addressed_patient_id
                            .is_none_or(|addressed| scope.can_access_invoice(Some(addressed))))
                {
                    continue;
                }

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

                let invoice_type = row.try_get::<String, _>("invoice_type").unwrap_or_default();
                let line_items = row
                    .try_get::<Value, _>("line_items")
                    .unwrap_or_else(|_| Value::Array(Vec::new()));
                items.push(serde_json::json!({
                    "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                    "invoice_scope": row.try_get::<String, _>("invoice_scope").unwrap_or_else(|_| "patient".to_string()),
                    "quote_id": row.try_get::<Option<Uuid>, _>("quote_id").unwrap_or_default(),
                    "quote_number": row
                        .try_get::<Option<String>, _>("quote_number")
                        .unwrap_or_default()
                        .filter(|_| invoice_bills_quote(&invoice_type, &line_items)),
                    "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
                    "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
                    "related_order_id": row.try_get::<Option<Uuid>, _>("related_order_id").unwrap_or_default(),
                    "related_order_number": row.try_get::<Option<String>, _>("related_order_number").unwrap_or_default(),
                    "patient_id": patient_id,
                    "patient_name": patient_name_opt,
                    "patient_pid": patient_pid_opt,
                    "recipient_provider_id": row.try_get::<Option<Uuid>, _>("recipient_provider_id").unwrap_or_default(),
                    "recipient_provider_doctor_id": row.try_get::<Option<Uuid>, _>("recipient_provider_doctor_id").unwrap_or_default(),
                    "recipient_entity_type": row.try_get::<Option<String>, _>("recipient_entity_type").unwrap_or_default(),
                    "recipient_entity_id": row.try_get::<Option<Uuid>, _>("recipient_entity_id").unwrap_or_default(),
                    "payer_vat_id": row.try_get::<Option<String>, _>("payer_vat_id").unwrap_or_default(),
                    "payer_tax_number": row.try_get::<Option<String>, _>("payer_tax_number").unwrap_or_default(),
                    "payer_buyer_reference": row.try_get::<Option<String>, _>("payer_buyer_reference").unwrap_or_default(),
                    "recipient_language": row.try_get::<Option<String>, _>("recipient_language").unwrap_or_default(),
                    "invoice_number": row.try_get::<Option<String>, _>("invoice_number").unwrap_or_default(),
                    "released_at": row.try_get::<Option<DateTime<Utc>>, _>("released_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                    "invoice_type": invoice_type,
                    "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
                    "status": row.try_get::<String, _>("status").unwrap_or_default(),
                    "display_status": invoice_display_status(&row.try_get::<String, _>("status").unwrap_or_default(), total_gross, credited_amount),
                    "dunning_block": row.try_get::<Option<String>, _>("dunning_block_reason").unwrap_or_default().map(|reason| json!({
                        "reason": reason,
                        "blocked_at": row.try_get::<Option<DateTime<Utc>>, _>("dunning_blocked_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                    })),
                    "issued_at": row.try_get::<DateTime<Utc>, _>("issued_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                    "due_date": row.try_get::<Option<NaiveDate>, _>("due_date").unwrap_or_default().map(|v| v.to_string()),
                    "total_net": decimal_to_string(row.try_get::<Decimal, _>("total_net").unwrap_or(Decimal::ZERO)),
                    "total_vat": decimal_to_string(row.try_get::<Decimal, _>("total_vat").unwrap_or(Decimal::ZERO)),
                    "total_gross": decimal_to_string(total_gross),
                    "credited_amount": decimal_to_string(credited_amount),
                    "adjusted_total_gross": decimal_to_string((total_gross - credited_amount).max(Decimal::ZERO)),
                    "paid_amount": decimal_to_string(paid_amount),
                    "prepayment_applied_amount": decimal_to_string(prepayment_applied_amount),
                    "balance_due": decimal_to_string(invoice_balance_due(&row.try_get::<String, _>("status").unwrap_or_default(), total_gross, credited_amount, paid_amount, prepayment_applied_amount)),
                    "credit_balance": decimal_to_string((paid_amount + prepayment_applied_amount - (total_gross - credited_amount)).max(Decimal::ZERO)),
                    "paid_at": row.try_get::<Option<DateTime<Utc>>, _>("paid_at").unwrap_or_default().map(|v| v.to_rfc3339()),
                    "portal_visible": row.try_get::<bool, _>("portal_visible").unwrap_or(true),
                    "hide_amounts_from_patient": row.try_get::<bool, _>("hide_amounts_from_patient").unwrap_or(false),
                    "line_items_visible_to_patient": row.try_get::<bool, _>("line_items_visible_to_patient").unwrap_or(true),
                    "pdf_visible_to_patient": row.try_get::<bool, _>("pdf_visible_to_patient").unwrap_or(true),
                    "portal_visibility": row_invoice_portal_visibility(&row),
                    "payer": {
                        "contact_name": row.try_get::<Option<String>, _>("payer_contact_name").unwrap_or_default(),
                        "contact_relationship": row.try_get::<Option<String>, _>("payer_contact_relationship").unwrap_or_default(),
                    },
                    // Rechnungsempfänger as printed: a relative, another
                    // patient, a clinic/doctor, or a contact.
                    "recipient": {
                        "name": row.try_get::<Option<String>, _>("recipient_name").unwrap_or_default(),
                        "is_payer": row.try_get::<bool, _>("recipient_is_payer").unwrap_or(false),
                        "kind": row.try_get::<Option<String>, _>("recipient_kind").unwrap_or_default(),
                        "entity_type": row.try_get::<Option<String>, _>("resolved_entity_type").unwrap_or_default(),
                    },
                    "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                    "updated_at": row.try_get::<DateTime<Utc>, _>("updated_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                }));
            }
            // An invoice a credit balance or a paid advance covers asks for
            // nothing: the overdue list follows the statement's "to pay", as
            // the reminder does (QA 2026-11-01, R4-1).
            if overdue_filter {
                let ids = items
                    .iter()
                    .filter_map(|item| item["id"].as_str().and_then(|id| Uuid::parse_str(id).ok()))
                    .collect::<Vec<_>>();
                let to_pay = match advance_application::invoice_amounts_to_pay(&state.db, &ids)
                    .await
                {
                    Ok(value) => value,
                    Err(e) => {
                        tracing::error!(error = %e, "load overdue invoice amounts to pay");
                        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to list invoices");
                    }
                };
                items.retain(|item| {
                    item["id"]
                        .as_str()
                        .and_then(|id| Uuid::parse_str(id).ok())
                        .and_then(|id| to_pay.get(&id))
                        .is_none_or(|amount| *amount > Decimal::ZERO)
                });
            }
            if advance_covered_filter {
                let ids = items
                    .iter()
                    .filter_map(|item| item["id"].as_str().and_then(|id| Uuid::parse_str(id).ok()))
                    .collect::<Vec<_>>();
                let shares = match advance_application::advance_credit_shares(&state.db, &ids)
                    .await
                {
                    Ok(value) => value,
                    Err(e) => {
                        tracing::error!(error = %e, "load invoices covered by advances");
                        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to list invoices");
                    }
                };
                items.retain(|item| {
                    let share = item["id"]
                        .as_str()
                        .and_then(|id| Uuid::parse_str(id).ok())
                        .and_then(|id| shares.get(&id).copied())
                        .unwrap_or(Decimal::ZERO);
                    let balance = item["balance_due"]
                        .as_str()
                        .and_then(|value| Decimal::from_str(value).ok())
                        .unwrap_or(Decimal::ZERO);
                    share > Decimal::ZERO && balance > Decimal::ZERO && share >= balance
                });
            }
            let total = items.len();
            let total_pages = total.div_ceil(per_page).max(1);
            let page = page.min(total_pages);
            let offset = (page - 1) * per_page;
            let mut items = items
                .into_iter()
                .skip(offset)
                .take(per_page)
                .collect::<Vec<_>>();
            // "To pay" net of the order's paid advances not applied yet.
            let open_ids = items
                .iter()
                .filter(|item| {
                    item["invoice_type"] != "advance"
                        && item["balance_due"]
                            .as_str()
                            .and_then(|value| Decimal::from_str(value).ok())
                            .is_some_and(|value| value > Decimal::ZERO)
                })
                .filter_map(|item| item["id"].as_str().and_then(|id| Uuid::parse_str(id).ok()))
                .collect::<Vec<_>>();
            let shares = match advance_application::advance_credit_shares(&state.db, &open_ids)
                .await
            {
                Ok(value) => value,
                Err(e) => {
                    tracing::error!(error = %e, "load invoice advance credit");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to list invoices");
                }
            };
            for item in &mut items {
                let share = item["id"]
                    .as_str()
                    .and_then(|id| Uuid::parse_str(id).ok())
                    .and_then(|id| shares.get(&id).copied())
                    .unwrap_or(Decimal::ZERO);
                let balance = item["balance_due"]
                    .as_str()
                    .and_then(|value| Decimal::from_str(value).ok())
                    .unwrap_or(Decimal::ZERO);
                if let Some(map) = item.as_object_mut() {
                    map.insert(
                        "advance_credit_available".to_string(),
                        json!(decimal_to_string(share)),
                    );
                    map.insert(
                        "amount_to_pay".to_string(),
                        json!(decimal_to_string((balance - share).max(Decimal::ZERO))),
                    );
                }
            }

            Json(json!({
                "items": items,
                "page": page,
                "per_page": per_page,
                "total": total,
                "total_pages": total_pages,
            }))
            .into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "list invoices");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to list invoices")
        }
    }
}

pub(super) async fn get_patient_billing_workspace<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if !can_read_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    if let Err(response) = ensure_patient_access(&state, &auth, patient_id, &deps).await {
        return response;
    }

    let payload = sqlx::query_scalar::<_, Value>(
        r#"SELECT jsonb_build_object(
            'patient_id', patient.id,
            'patient_pid', patient.patient_id,
            'patient_name', CONCAT_WS(' ', patient.first_name, patient.last_name),
            'orders', COALESCE((
                SELECT jsonb_agg(jsonb_build_object(
                    'id', patient_order.id,
                    'order_number', patient_order.order_number,
                    'status', patient_order.status,
                    'phase', patient_order.phase,
                    'currency', UPPER(patient_order.currency),
                    'package_coverage_status', patient_order.package_coverage_status,
                    'cancellation_reason', patient_order.cancellation_reason,
                    'termination_settlement', (
                        SELECT jsonb_build_object(
                            'id', settlement.id,
                            'status', settlement.status,
                            'terminated_at', settlement.terminated_at,
                            'accrued_gross', settlement.accrued_gross::text,
                            'balance_gross', settlement.balance_gross::text,
                            'uninvoiced_gross', settlement.uninvoiced_gross::text,
                            'final_invoice_id', settlement.final_invoice_id
                        )
                        FROM order_termination_settlements settlement
                        WHERE settlement.order_id = patient_order.id
                    ),
                    'services', COALESCE((
                        SELECT jsonb_agg(jsonb_build_object(
                            'id', service.id,
                            'status', service.status,
                            -- A transit line and re-billed receipts may bill the
                            -- same costs; the tab warns (owner 2026-11-12, C-2).
                            'is_cost_passthrough', service.is_cost_passthrough,
                            'name', COALESCE(service.agency_service_name_snapshot, service.description)
                        ) ORDER BY service.created_at, service.id)
                        FROM order_leistungen service
                        WHERE service.order_id = patient_order.id
                    ), '[]'::jsonb),
                    'updated_at', patient_order.updated_at
                ) ORDER BY
                    CASE patient_order.status WHEN 'active' THEN 0 WHEN 'paused' THEN 1
                         WHEN 'completed' THEN 2 ELSE 3 END,
                    patient_order.updated_at DESC)
                FROM orders patient_order
                WHERE patient_order.patient_id = patient.id
                  AND (
                      patient_order.status <> 'cancelled'
                      -- Orders stopped by contract termination stay billable
                      -- until their final settlement is closed.
                      OR EXISTS (
                          SELECT 1 FROM order_termination_settlements open_settlement
                          WHERE open_settlement.order_id = patient_order.id
                            AND open_settlement.status = 'open'
                      )
                  )
            ), '[]'::jsonb),
            'expenses', COALESCE((
                SELECT jsonb_agg(jsonb_build_object(
                    'id', external.id,
                    'external_invoice_number', external.external_invoice_number,
                    -- A Concierge receipt names the vendor the concierge
                    -- entered, as the expense review does, not the service's
                    -- partner (QA 2026-11-16 B-3).
                    'provider_name', COALESCE(
                        (SELECT NULLIF(BTRIM(receipt_vendor.vendor_name), '')
                         FROM concierge_expense_submissions receipt_vendor
                         WHERE receipt_vendor.id = external.source_concierge_expense_id),
                        NULLIF(BTRIM(provider.name), ''),
                        external.supplier_name),
                    'invoice_date', external.invoice_date,
                    'status', external.status,
                    'paid_by', external.paid_by,
                    'currency', UPPER(external.currency),
                    'amount_gross', external.amount_gross::text,
                    'company_paid_gross', settlement.company_paid_gross::text,
                    'remaining_provider_liability_gross', settlement.remaining_provider_liability_gross::text,
                    'patient_receivable_gross', receivable.patient_receivable_gross::text,
                    'allocated_receivable_gross', receivable.allocated_receivable_gross::text,
                    'remaining_receivable_gross', receivable.remaining_receivable_gross::text,
                    'order_service_billed', receivable.order_service_billed,
                    -- Parts GMED bears instead of re-billing (rebilling_waivers).
                    'waived_receivable_gross', receivable.waived_receivable_gross::text,
                    'rebilling_waivers', COALESCE((
                        SELECT jsonb_agg(jsonb_build_object(
                            'id', waiver.id,
                            'amount_gross', waiver.amount_gross::text,
                            'reason', waiver.reason,
                            'created_at', waiver.created_at,
                            'created_by_name', creator.name,
                            'reversed_at', waiver.reversed_at,
                            'reversal_reason', waiver.reversal_reason
                        ) ORDER BY waiver.created_at, waiver.id)
                        FROM external_invoice_rebilling_waivers waiver
                        LEFT JOIN users creator ON creator.id = waiver.created_by
                        WHERE waiver.external_invoice_id = external.id
                    ), '[]'::jsonb),
                    'source_order_id', external.order_id,
                    'source_order_number', source_order.order_number,
                    -- The order the cost belongs to: its own, else the order of
                    -- the Concierge service of the receipt (QA 2026-11-12 C-1).
                    'proposed_order_id', COALESCE(external.order_id, concierge_link.order_id),
                    'concierge_receipt', external.source_concierge_expense_id IS NOT NULL,
                    -- The default text of its re-billing line, as the patient
                    -- invoice names it unless Billing writes its own
                    -- (QA 2026-12-08 T7-06).
                    'line_description', COALESCE(
                        (SELECT COALESCE(
                                    -- what the concierge wrote was done, as in the basket
                                    NULLIF(BTRIM(receipt_text_task.work_summary), ''),
                                    NULLIF(BTRIM(receipt_text_service.title), ''),
                                    NULLIF(BTRIM(receipt_text_task_service.title), ''),
                                    NULLIF(BTRIM(receipt_text_task.title), '')
                                )
                         FROM concierge_expense_submissions receipt_text
                         LEFT JOIN concierge_services receipt_text_service
                           ON receipt_text_service.id = receipt_text.concierge_service_id
                         LEFT JOIN tasks receipt_text_task
                           ON receipt_text_task.id = receipt_text.task_id
                         LEFT JOIN concierge_services receipt_text_task_service
                           ON receipt_text_task_service.id = receipt_text_task.concierge_service_id
                         WHERE receipt_text.id = external.source_concierge_expense_id),
                        COALESCE(NULLIF(BTRIM(provider.name), ''), external.supplier_name, 'Provider')
                            || ' · ' || COALESCE(external.external_invoice_number, '')
                    ),
                    -- One billing path per concierge cost (QA D-02): the
                    -- receipt's service, and the live invoice that bills it
                    -- at its sale price.
                    'concierge_service_id', concierge_sale.service_id,
                    'concierge_sale_billed', receivable.concierge_sale_billed,
                    'concierge_sale_invoice_id', concierge_sale.invoice_id,
                    'concierge_sale_invoice_number', concierge_sale.invoice_number,
                    -- A closed settlement keeps its waivers (rebilling_waivers).
                    'settlement_closed', EXISTS (
                        SELECT 1 FROM order_termination_settlements closed_settlement
                        WHERE closed_settlement.order_id = external.order_id
                          AND closed_settlement.status = 'settled'
                    ),
                    'latest_patient_invoice_id', allocation_summary.latest_invoice_id,
                    'latest_patient_invoice_number', allocation_summary.latest_invoice_number,
                    'latest_patient_invoice_status', allocation_summary.latest_invoice_status,
                    'billable', external.status = 'paid'
                        AND external.paid_by = 'agency'
                        AND settlement.remaining_provider_liability_gross = 0
                        AND receivable.remaining_receivable_gross > 0
                ) ORDER BY external.invoice_date DESC NULLS LAST, external.created_at DESC)
                FROM external_invoices external
                LEFT JOIN providers provider ON provider.id = external.provider_id
                LEFT JOIN orders source_order ON source_order.id = external.order_id
                JOIN external_invoice_provider_settlement_balances settlement
                  ON settlement.external_invoice_id = external.id
                JOIN external_invoice_receivable_balances receivable
                  ON receivable.external_invoice_id = external.id
                LEFT JOIN LATERAL (
                    SELECT invoice.id AS latest_invoice_id,
                           invoice.invoice_number AS latest_invoice_number,
                           invoice.status AS latest_invoice_status
                    FROM external_invoice_patient_invoice_allocations allocation
                    JOIN invoices invoice ON invoice.id = allocation.patient_invoice_id
                    WHERE allocation.external_invoice_id = external.id
                      AND allocation.reversed_at IS NULL
                      AND invoice.status <> 'cancelled'
                    ORDER BY allocation.created_at DESC
                    LIMIT 1
                ) allocation_summary ON true
                LEFT JOIN LATERAL (
                    SELECT COALESCE(
                               linked_service.order_id,
                               service_appointment.order_id,
                               linked_task.order_id,
                               task_appointment.order_id
                           ) AS order_id
                    FROM concierge_expense_submissions receipt
                    LEFT JOIN tasks linked_task ON linked_task.id = receipt.task_id
                    LEFT JOIN concierge_services linked_service
                      ON linked_service.id = COALESCE(receipt.concierge_service_id, linked_task.concierge_service_id)
                    LEFT JOIN appointments service_appointment
                      ON service_appointment.id = linked_service.appointment_id
                    LEFT JOIN appointments task_appointment
                      ON task_appointment.id = linked_task.appointment_id
                    WHERE receipt.id = external.source_concierge_expense_id
                ) concierge_link ON true
                LEFT JOIN LATERAL (
                    SELECT receipt_service.concierge_service_id AS service_id,
                           sale.invoice_id, sale.invoice_number
                    FROM concierge_receipt_services receipt_service
                    LEFT JOIN LATERAL (
                        SELECT invoice.id AS invoice_id, invoice.invoice_number
                        FROM invoice_concierge_service_lines link
                        JOIN invoices invoice ON invoice.id = link.invoice_id
                        WHERE link.concierge_service_id = receipt_service.concierge_service_id
                          AND invoice.status <> 'cancelled'
                          AND NOT (invoice.total_gross > 0 AND COALESCE(invoice.credited_amount, 0) >= invoice.total_gross)
                        ORDER BY link.created_at DESC
                        LIMIT 1
                    ) sale ON true
                    WHERE receipt_service.external_invoice_id = external.id
                ) concierge_sale ON true
                WHERE external.patient_id = patient.id
                  AND external.invoice_scope = 'patient_order'
                  AND external.status <> 'cancelled'
            ), '[]'::jsonb),
            -- Ready concierge services billed at their sale price (F-C8):
            -- net quantity × unit price, VAT of the default tax profile. A
            -- service without a price, or one a live draft already bills, is
            -- listed but not billable.
            'concierge_vat_rate', (
                SELECT profile.vat_rate::text
                FROM tax_profiles profile
                WHERE profile.is_default AND profile.is_active
                  AND profile.valid_from <= CURRENT_DATE
                  AND (profile.valid_to IS NULL OR profile.valid_to >= CURRENT_DATE)
                ORDER BY profile.valid_from DESC
                LIMIT 1
            ),
            'concierge_services', COALESCE((
                SELECT jsonb_agg(jsonb_build_object(
                    'id', service.id,
                    'title', service.title,
                    'service_kind', service.service_kind,
                    'order_id', COALESCE(service.order_id, appointment.order_id),
                    'order_number', service_order.order_number,
                    'service_date', COALESCE(service.starts_at, service.completed_at),
                    'currency', UPPER(service.currency),
                    'quantity', service.quantity::text,
                    'unit_price', service.unit_price::text,
                    'sale_price_net', CASE WHEN service.unit_price > 0 AND service.quantity > 0
                        THEN ROUND(service.quantity * service.unit_price, 2)::text END,
                    'invoice_id', reservation.invoice_id,
                    'invoice_number', reservation.invoice_number,
                    -- Receipts of the service, and the live invoice that
                    -- re-bills one of them (one billing path, QA D-02).
                    'receipt_external_invoice_ids', COALESCE((
                        SELECT jsonb_agg(receipt_service.external_invoice_id)
                        FROM concierge_receipt_services receipt_service
                        JOIN external_invoices receipt_external
                          ON receipt_external.id = receipt_service.external_invoice_id
                         AND receipt_external.status <> 'cancelled'
                        WHERE receipt_service.concierge_service_id = service.id
                    ), '[]'::jsonb),
                    'receipt_invoice_id', receipt_rebilling.invoice_id,
                    'receipt_invoice_number', receipt_rebilling.invoice_number,
                    'billable', COALESCE(service.unit_price > 0 AND service.quantity > 0, FALSE)
                        AND reservation.invoice_id IS NULL
                        AND receipt_rebilling.invoice_id IS NULL
                ) ORDER BY COALESCE(service.starts_at, service.completed_at, service.created_at), service.id)
                FROM concierge_services service
                LEFT JOIN appointments appointment ON appointment.id = service.appointment_id
                LEFT JOIN orders service_order
                  ON service_order.id = COALESCE(service.order_id, appointment.order_id)
                LEFT JOIN LATERAL (
                    SELECT invoice.id AS invoice_id, invoice.invoice_number
                    FROM invoice_concierge_service_lines link
                    JOIN invoices invoice ON invoice.id = link.invoice_id
                    WHERE link.concierge_service_id = service.id
                      AND invoice.status <> 'cancelled'
                      AND NOT (invoice.total_gross > 0 AND COALESCE(invoice.credited_amount, 0) >= invoice.total_gross)
                    ORDER BY link.created_at DESC
                    LIMIT 1
                ) reservation ON true
                LEFT JOIN LATERAL (
                    SELECT invoice.id AS invoice_id, invoice.invoice_number
                    FROM concierge_receipt_services receipt_service
                    JOIN external_invoices receipt_external
                      ON receipt_external.id = receipt_service.external_invoice_id
                     AND receipt_external.status <> 'cancelled'
                    JOIN external_invoice_patient_invoice_allocations allocation
                      ON allocation.external_invoice_id = receipt_service.external_invoice_id
                     AND allocation.reversed_at IS NULL
                    JOIN invoices invoice ON invoice.id = allocation.patient_invoice_id
                    WHERE receipt_service.concierge_service_id = service.id
                      AND invoice.status <> 'cancelled'
                      AND NOT (invoice.total_gross > 0 AND COALESCE(invoice.credited_amount, 0) >= invoice.total_gross)
                    ORDER BY allocation.created_at DESC
                    LIMIT 1
                ) receipt_rebilling ON true
                WHERE service.patient_id = patient.id
                  AND service.billing_status = 'ready'
                  AND service.status <> 'cancelled'
            ), '[]'::jsonb)
        )
        FROM patients patient
        WHERE patient.id = $1"#,
    )
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await;

    match payload {
        Ok(Some(mut value)) => {
            let open_services_sql = format!(
                r#"SELECT line.id,
                          line.order_id,
                          linked_order.order_number,
                          linked_order.status AS order_status,
                          line.status,
                          line.description,
                          COALESCE(
                              NULLIF(BTRIM(line.agency_service_name_snapshot), ''),
                              catalog.service_name,
                              line.description
                          ) AS name,
                          COALESCE(
                              line.agency_service_unit_label_snapshot,
                              catalog.unit_label
                          ) AS unit,
                          {rendered_day} AS service_date,
                          {rendered_until} AS service_date_to,
                          line.quantity,
                          COALESCE(line.unit_price_snapshot, line.unit_price) AS unit_price,
                          COALESCE(
                              CASE WHEN line.tax_profile_id IS NOT NULL THEN profile.vat_rate END,
                              line.vat_rate_snapshot,
                              line.vat_rate
                          ) AS vat_rate,
                          line.discount_percent,
                          UPPER(COALESCE(line.currency_snapshot, line.currency)) AS currency,
                          line.is_cost_passthrough,
                          line.outlay_kind,
                          line.invoice_note,
                          performer.name AS performed_by_name,
                          {billed} AS on_invoice,
                          {billed_quantity} AS billed_quantity
                   FROM order_leistungen line
                   JOIN orders linked_order ON linked_order.id = line.order_id
                   LEFT JOIN agency_service_catalog catalog ON catalog.id = line.agency_service_id
                   LEFT JOIN tax_profiles profile ON profile.id = line.tax_profile_id
                   LEFT JOIN users performer ON performer.id = line.performed_by
                   WHERE linked_order.patient_id = $1
                     AND linked_order.status <> 'cancelled'
                     AND line.billing_waived_at IS NULL
                     AND COALESCE(line.patient_billable, true)
                     AND line.quantity > 0
                     AND NOT {billed}
                     AND (
                         line.status IN ('delivered', 'approved')
                         OR (
                             line.status = 'invoiced'
                             AND EXISTS (
                                 SELECT 1 FROM invoices credited
                                 WHERE (credited.order_id = line.order_id
                                        OR credited.patient_id = line.patient_id)
                                   AND credited.status <> 'cancelled'
                                   AND credited.total_gross > 0
                                   AND credited.credited_amount >= credited.total_gross
                                   AND (
                                       EXISTS (
                                           SELECT 1 FROM invoice_order_line_allocations allocation
                                           WHERE allocation.invoice_id = credited.id
                                             AND allocation.order_leistung_id = line.id
                                       )
                                       OR credited.line_items @> jsonb_build_array(
                                           jsonb_build_object('source_order_leistung_id', line.id::text)
                                       )
                                   )
                             )
                         )
                     )
                   ORDER BY {rendered_day},
                            line.created_at, line.id"#,
                rendered_day = gmed_ops_core::service_day::rendered_day_sql("line"),
                rendered_until = gmed_ops_core::service_day::rendered_until_sql("line"),
                billed = deps.line_billed_sql(),
                billed_quantity = deps.line_billed_quantity_sql(),
            );
            let rows = match sqlx::query(sqlx::AssertSqlSafe::<&str>(&open_services_sql))
                .bind(patient_id)
                .fetch_all(&state.db)
                .await
            {
                Ok(rows) => rows,
                Err(error) => {
                    tracing::error!(%error, %patient_id, "load patient billing open services");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to load patient billing workspace",
                    );
                }
            };
            let mut open_services = Vec::with_capacity(rows.len());
            for row in rows {
                let quantity = row.try_get::<Decimal, _>("quantity").unwrap_or_default();
                let unit_price = row.try_get::<Decimal, _>("unit_price").unwrap_or_default();
                let vat_rate = row.try_get::<Decimal, _>("vat_rate").unwrap_or_default();
                let discount = row
                    .try_get::<Decimal, _>("discount_percent")
                    .unwrap_or_default();
                let pass_through = row
                    .try_get::<bool, _>("is_cost_passthrough")
                    .unwrap_or(false);
                let on_invoice = row.try_get::<bool, _>("on_invoice").unwrap_or(false);
                let billed_quantity = row
                    .try_get::<Decimal, _>("billed_quantity")
                    .unwrap_or_default();
                let open = deps.open_quantity(quantity, on_invoice, billed_quantity);
                if open <= Decimal::ZERO {
                    continue;
                }
                let amounts =
                    deps.order_line_amounts(quantity, unit_price, vat_rate, discount, pass_through);
                let open_amounts =
                    deps.order_line_amounts(open, unit_price, vat_rate, discount, pass_through);
                let service_date = row
                    .try_get::<Option<NaiveDate>, _>("service_date")
                    .unwrap_or_default();
                open_services.push(json!({
                    "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                    "order_id": row.try_get::<Uuid, _>("order_id").unwrap_or_default(),
                    "order_number": row.try_get::<String, _>("order_number").unwrap_or_default(),
                    "order_status": row.try_get::<String, _>("order_status").unwrap_or_default(),
                    "status": row.try_get::<String, _>("status").unwrap_or_default(),
                    "description": row.try_get::<String, _>("description").unwrap_or_default(),
                    "name": row.try_get::<String, _>("name").unwrap_or_default(),
                    "unit": row.try_get::<Option<String>, _>("unit").unwrap_or_default(),
                    "service_date": service_date.map(|day| day.to_string()),
                    "service_date_to": row
                        .try_get::<Option<NaiveDate>, _>("service_date_to")
                        .unwrap_or_default()
                        .map(|day| day.to_string()),
                    "quantity": money::money_string(quantity.round_commercial(2)),
                    "billed_quantity": money::money_string(billed_quantity.round_commercial(2)),
                    "open_quantity": money::money_string(open.round_commercial(2)),
                    "unit_price": money::money_string(unit_price),
                    "vat_rate": money::money_string(money::billed_vat_rate(pass_through, vat_rate)),
                    "discount_percent": money::money_string(discount),
                    "currency": row
                        .try_get::<String, _>("currency")
                        .unwrap_or_else(|_| "EUR".to_string()),
                    "net": money::money_string(amounts.net),
                    "vat": money::money_string(amounts.vat),
                    "gross": money::money_string(amounts.gross),
                    "open_gross": money::money_string(open_amounts.gross),
                    "is_cost_passthrough": pass_through,
                    "outlay_kind": row.try_get::<Option<String>, _>("outlay_kind").unwrap_or_default(),
                    "invoice_note": row.try_get::<Option<String>, _>("invoice_note").unwrap_or_default(),
                    "performed_by_name": row.try_get::<Option<String>, _>("performed_by_name").unwrap_or_default(),
                }));
            }
            if let Some(map) = value.as_object_mut() {
                map.insert("open_services".to_string(), Value::Array(open_services));
            }
            Json(value).into_response()
        }
        Ok(None) => err(StatusCode::NOT_FOUND, "Patient not found"),
        Err(error) => {
            tracing::error!(%error, %patient_id, "load patient billing workspace");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load patient billing workspace",
            )
        }
    }
}

#[cfg(test)]
mod list_access_tests {
    use super::*;
    use std::collections::HashMap;

    struct MapRules(HashMap<Uuid, bool>);

    impl PatientViewRuleScope for MapRules {
        fn decision(&self, patient_id: Uuid) -> Option<bool> {
            self.0.get(&patient_id).copied()
        }

        fn not_denied_sql(&self, _patient_col: &str) -> String {
            "TRUE".to_string()
        }
    }

    #[test]
    fn invoice_list_access_scope_preserves_exact_role_semantics() {
        let p_assigned = Uuid::new_v4();
        let p_other = Uuid::new_v4();
        let p_denied = Uuid::new_v4();
        let p_allowed = Uuid::new_v4();

        // CEO sees every invoice (patient and counterparty).
        let ceo: InvoiceListAccessScope<MapRules> = InvoiceListAccessScope::Ceo;
        assert!(ceo.can_access_invoice(None));
        assert!(ceo.can_access_invoice(Some(p_other)));

        // IT Admin is blocked by absolute boundary on every invoice.
        let it_admin: InvoiceListAccessScope<MapRules> = InvoiceListAccessScope::ItAdmin;
        assert!(!it_admin.can_access_invoice(None));
        assert!(!it_admin.can_access_invoice(Some(p_assigned)));

        // Patient sees only assigned patient invoices, never counterparty.
        let patient: InvoiceListAccessScope<MapRules> = InvoiceListAccessScope::Patient {
            assigned_patients: HashSet::from([p_assigned]),
        };
        assert!(!patient.can_access_invoice(None));
        assert!(patient.can_access_invoice(Some(p_assigned)));
        assert!(!patient.can_access_invoice(Some(p_other)));

        // Billing / CeoAssistant: sees counterparty, sees all patients unless explicitly denied,
        // and respects explicit allow even if baseline PatientsView were false.
        let billing = InvoiceListAccessScope::Billing {
            view_rules: MapRules(HashMap::from([(p_denied, false), (p_allowed, true)])),
            can_view_patients: true,
        };
        assert!(billing.can_access_invoice(None));
        assert!(billing.can_access_invoice(Some(p_other)));
        assert!(!billing.can_access_invoice(Some(p_denied)));
        assert!(billing.can_access_invoice(Some(p_allowed)));

        let billing_no_baseline = InvoiceListAccessScope::Billing {
            view_rules: MapRules(HashMap::from([(p_allowed, true)])),
            can_view_patients: false,
        };
        assert!(billing_no_baseline.can_access_invoice(None));
        assert!(!billing_no_baseline.can_access_invoice(Some(p_other)));
        assert!(billing_no_baseline.can_access_invoice(Some(p_allowed)));

        // PatientManager / other staff: never sees counterparty, always requires active assignment,
        // explicit deny overrides assignment, explicit allow overrides missing PatientsView only if assigned.
        let pm = InvoiceListAccessScope::AssignedStaff {
            view_rules: MapRules(HashMap::from([(p_denied, false), (p_allowed, true)])),
            assigned_patients: HashSet::from([p_assigned, p_denied, p_allowed]),
            can_view_patients: true,
        };
        assert!(!pm.can_access_invoice(None));
        assert!(pm.can_access_invoice(Some(p_assigned)));
        assert!(!pm.can_access_invoice(Some(p_other)));
        assert!(!pm.can_access_invoice(Some(p_denied)));
        assert!(pm.can_access_invoice(Some(p_allowed)));

        let staff_without_view_cap = InvoiceListAccessScope::AssignedStaff {
            view_rules: MapRules(HashMap::from([(p_allowed, true)])),
            assigned_patients: HashSet::from([p_assigned, p_allowed]),
            can_view_patients: false,
        };
        assert!(!staff_without_view_cap.can_access_invoice(Some(p_assigned)));
        assert!(staff_without_view_cap.can_access_invoice(Some(p_allowed)));
        // Unassigned even with explicit allow rule is still denied by has_assigned_patient_access.
        let staff_unassigned_allowed = InvoiceListAccessScope::AssignedStaff {
            view_rules: MapRules(HashMap::from([(p_allowed, true)])),
            assigned_patients: HashSet::new(),
            can_view_patients: true,
        };
        assert!(!staff_unassigned_allowed.can_access_invoice(Some(p_allowed)));
    }
}
