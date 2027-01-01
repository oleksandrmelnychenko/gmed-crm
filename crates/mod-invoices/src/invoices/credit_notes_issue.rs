use super::*;

/// What a reader of the credit-note history may see.
#[derive(Clone, Copy)]
pub(super) struct CreditNoteHistoryView {
    pub(super) staff_view: bool,
    pub(super) amounts_visible: bool,
    /// Credited lines name invoice lines; hidden when invoice lines are.
    pub(super) lines_visible: bool,
    pub(super) pdf_visible: bool,
}

impl CreditNoteHistoryView {
    pub(super) fn staff() -> Self {
        Self {
            staff_view: true,
            amounts_visible: true,
            lines_visible: true,
            pdf_visible: true,
        }
    }
}

pub(super) fn invoice_credit_note_row_payload(
    row: &sqlx::postgres::PgRow,
    view: CreditNoteHistoryView,
) -> Value {
    let CreditNoteHistoryView {
        staff_view,
        amounts_visible,
        lines_visible,
        pdf_visible,
    } = view;
    let transaction_type = row
        .try_get::<String, _>("transaction_type")
        .unwrap_or_default();
    let amount_gross = row
        .try_get::<Decimal, _>("amount_gross")
        .unwrap_or(Decimal::ZERO);
    let effective_amount_gross = if transaction_type == "credit_note" {
        -amount_gross
    } else {
        amount_gross
    };
    let credited_lines = credit_notes::parse_credit_note_lines(
        row.try_get::<Option<Value>, _>("line_items")
            .unwrap_or_default()
            .as_ref(),
    );
    let (line_items, vat_breakdown) = match (&credited_lines, amounts_visible && lines_visible) {
        (Some(lines), true) => (
            Value::Array(
                lines
                    .iter()
                    .map(credit_notes::CreditNoteLine::to_json)
                    .collect(),
            ),
            credit_notes::vat_breakdown_json(lines),
        ),
        _ => (Value::Null, Value::Null),
    };
    let mut payload = serde_json::json!({
        "credit_mode": row.try_get::<String, _>("credit_mode").unwrap_or_else(|_| credit_notes::CREDIT_MODE_LEGACY.to_string()),
        "line_items": line_items,
        "vat_breakdown": vat_breakdown,
        "pdf_available": pdf_visible && amounts_visible,
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "invoice_id": row.try_get::<Uuid, _>("invoice_id").unwrap_or_default(),
        "transaction_type": transaction_type,
        "reverses_transaction_id": row.try_get::<Option<Uuid>, _>("reverses_transaction_id").unwrap_or_default(),
        "reversed_by_transaction_id": row.try_get::<Option<Uuid>, _>("reversed_by_transaction_id").unwrap_or_default(),
        "is_reversed": row.try_get::<bool, _>("is_reversed").unwrap_or(false),
        "document_number": row.try_get::<String, _>("document_number").unwrap_or_default(),
        "reason": row.try_get::<String, _>("reason").unwrap_or_default(),
        "amounts_visible": amounts_visible,
        "amount_net": if amounts_visible { serde_json::json!(decimal_to_string(row.try_get::<Decimal, _>("amount_net").unwrap_or(Decimal::ZERO))) } else { Value::Null },
        "amount_vat": if amounts_visible { serde_json::json!(decimal_to_string(row.try_get::<Decimal, _>("amount_vat").unwrap_or(Decimal::ZERO))) } else { Value::Null },
        "amount_gross": if amounts_visible { serde_json::json!(decimal_to_string(amount_gross)) } else { Value::Null },
        "effective_amount_gross": if amounts_visible { serde_json::json!(decimal_to_string(effective_amount_gross)) } else { Value::Null },
        "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
        "issued_on": row.try_get::<NaiveDate, _>("issued_on").map(|value| value.to_string()).unwrap_or_default(),
        "portal_visible": row.try_get::<bool, _>("portal_visible").unwrap_or(false),
        "created_at": row.try_get::<DateTime<Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
    });
    if staff_view && let Some(map) = payload.as_object_mut() {
        map.insert(
            "created_by".to_string(),
            serde_json::json!(row.try_get::<Uuid, _>("created_by").unwrap_or_default()),
        );
        map.insert(
            "created_by_name".to_string(),
            serde_json::json!(
                row.try_get::<String, _>("created_by_name")
                    .unwrap_or_default()
            ),
        );
        map.insert(
            "created_by_role".to_string(),
            serde_json::json!(
                row.try_get::<String, _>("created_by_role")
                    .unwrap_or_default()
            ),
        );
    }
    payload
}

pub(super) async fn load_invoice_credit_note_history(
    state: &AppState,
    invoice_id: Uuid,
    view: CreditNoteHistoryView,
) -> Result<Vec<Value>, sqlx::Error> {
    sqlx::query(
        r#"SELECT credit.id, credit.invoice_id, credit.transaction_type,
                  credit.reverses_transaction_id, credit.document_number,
                  credit.reason, credit.amount_net, credit.amount_vat,
                  credit.amount_gross, credit.currency, credit.issued_on,
                  credit.portal_visible, credit.created_by, credit.created_at,
                  credit.credit_mode, credit.line_items,
                  creator.name AS created_by_name, creator.role AS created_by_role,
                  reversal.id AS reversed_by_transaction_id,
                  (reversal.id IS NOT NULL) AS is_reversed
           FROM invoice_credit_note_transactions credit
           JOIN users creator ON creator.id = credit.created_by
           LEFT JOIN invoice_credit_note_transactions reversal
             ON reversal.reverses_transaction_id = credit.id
            AND reversal.transaction_type = 'reversal'
           WHERE credit.invoice_id = $1
             AND ($2::boolean = true OR credit.portal_visible = true)
           ORDER BY credit.issued_on DESC, credit.created_at DESC, credit.id DESC"#,
    )
    .bind(invoice_id)
    .bind(view.staff_view)
    .fetch_all(&state.db)
    .await
    .map(|rows| {
        rows.into_iter()
            .map(|row| invoice_credit_note_row_payload(&row, view))
            .collect()
    })
}

pub(super) async fn list_invoice_credit_notes<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if !can_read_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let patient_id = match sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT patient_id FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(patient_id)) => patient_id,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load invoice credit-note access");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load credit notes",
            );
        }
    };
    if let Err(resp) = ensure_invoice_access(&state, &auth, invoice_id, patient_id, &deps).await {
        return resp;
    }
    match load_invoice_credit_note_history(&state, invoice_id, CreditNoteHistoryView::staff()).await
    {
        Ok(items) => Json(serde_json::json!({ "items": items })).into_response(),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "list invoice credit notes");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load credit notes",
            )
        }
    }
}

pub(super) async fn list_my_invoice_credit_notes<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }
    let patient_id = match deps.resolve_self_patient_id(&state, &auth).await {
        Ok(patient_id) => patient_id,
        Err(resp) => return resp,
    };
    let invoice = match sqlx::query(
        r#"SELECT patient_id, status, released_at, portal_visible, hide_amounts_from_patient,
                  line_items_visible_to_patient, pdf_visible_to_patient
           FROM invoices WHERE id = $1"#,
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load portal credit-note access");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load credit notes",
            );
        }
    };
    if invoice
        .try_get::<Uuid, _>("patient_id")
        .map(|value| value != patient_id)
        .unwrap_or(true)
        || invoice
            .try_get::<Option<DateTime<Utc>>, _>("released_at")
            .unwrap_or_default()
            .is_none()
        || !invoice
            .try_get::<bool, _>("portal_visible")
            .unwrap_or(false)
        || !invoice_is_patient_visible(&invoice.try_get::<String, _>("status").unwrap_or_default())
    {
        return err(StatusCode::NOT_FOUND, "Invoice not found");
    }
    let amounts_visible = !invoice
        .try_get::<bool, _>("hide_amounts_from_patient")
        .unwrap_or(true);
    let view = CreditNoteHistoryView {
        staff_view: false,
        amounts_visible,
        lines_visible: invoice
            .try_get::<bool, _>("line_items_visible_to_patient")
            .unwrap_or(false),
        pdf_visible: invoice
            .try_get::<bool, _>("pdf_visible_to_patient")
            .unwrap_or(false),
    };
    match load_invoice_credit_note_history(&state, invoice_id, view).await {
        Ok(items) => Json(serde_json::json!({ "items": items })).into_response(),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "list portal invoice credit notes");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load credit notes",
            )
        }
    }
}

pub(super) async fn create_invoice_credit_note<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(invoice_id): Path<Uuid>,
    body: JsonBody<CreateInvoiceCreditNoteRequest>,
    deps: D,
) -> axum::response::Response {
    if !can_manage_invoice_finance(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let body = match read_json_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let reason = match normalize_optional(Some(body.reason.as_str())) {
        Some(value) if value.chars().count() <= 1000 => value,
        _ => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Credit-note reason is required",
            );
        }
    };
    let issued_on = match parse_optional_date(Some(body.issued_on.as_str())) {
        Ok(Some(value)) if value <= gmed_doc_engine::app_time::today() => value,
        _ => return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid credit-note date"),
    };
    let selection = match body.selection() {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let request_selection = selection.to_json();
    let request_id = body.request_id;
    let patient_id = match sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT patient_id FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(patient_id)) => patient_id,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load credit-note access");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create credit note",
            );
        }
    };
    if let Err(resp) = ensure_invoice_access(&state, &auth, invoice_id, patient_id, &deps).await {
        return resp;
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "begin credit-note transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create credit note",
            );
        }
    };
    let row = match sqlx::query(
        r#"SELECT invoice.order_id, invoice.patient_id, invoice.invoice_number,
                  invoice.status, invoice.issued_at, invoice.total_vat, invoice.total_gross,
                  invoice.credited_amount, invoice.prepayment_applied_amount,
                  invoice.line_items, invoice.currency
           FROM invoices invoice
           LEFT JOIN orders ON orders.id = invoice.order_id
           WHERE invoice.id = $1
           FOR UPDATE OF invoice"#,
    )
    .bind(invoice_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "lock invoice for credit note");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create credit note",
            );
        }
    };
    let context = InvoicePaymentContext {
        invoice_id,
        order_id: row
            .try_get::<Option<Uuid>, _>("order_id")
            .unwrap_or_default(),
        patient_id,
        invoice_number: row
            .try_get::<String, _>("invoice_number")
            .unwrap_or_default(),
        invoice_status: row.try_get::<String, _>("status").unwrap_or_default(),
        total_vat: row
            .try_get::<Decimal, _>("total_vat")
            .unwrap_or(Decimal::ZERO),
        total_gross: row
            .try_get::<Decimal, _>("total_gross")
            .unwrap_or(Decimal::ZERO),
        credited_amount: row
            .try_get::<Decimal, _>("credited_amount")
            .unwrap_or(Decimal::ZERO),
        prepayment_applied_amount: row
            .try_get::<Decimal, _>("prepayment_applied_amount")
            .unwrap_or(Decimal::ZERO),
        currency: row
            .try_get::<String, _>("currency")
            .unwrap_or_else(|_| "EUR".to_string()),
        line_items: row
            .try_get::<Value, _>("line_items")
            .unwrap_or_else(|_| serde_json::json!([])),
    };
    if matches!(context.invoice_status.as_str(), "draft" | "cancelled") {
        return err(
            StatusCode::CONFLICT,
            "Credit notes require an active released invoice",
        );
    }
    if issued_on
        < row
            .try_get::<DateTime<Utc>, _>("issued_at")
            .map(gmed_doc_engine::app_time::date_of)
            .unwrap_or(issued_on)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Credit-note date cannot precede the invoice date",
        );
    }
    let existing_request = match sqlx::query(
        r#"SELECT id, amount_gross, reason, issued_on, portal_visible, request_selection
           FROM invoice_credit_note_transactions
           WHERE invoice_id = $1
             AND request_id = $2
             AND transaction_type = 'credit_note'"#,
    )
    .bind(invoice_id)
    .bind(request_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, request_id = %request_id, "load credit-note idempotency key");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create credit note",
            );
        }
    };
    if let Some(existing) = existing_request {
        // Credit notes recorded before line-level credits kept only the amount.
        let same_selection = match existing
            .try_get::<Option<Value>, _>("request_selection")
            .unwrap_or_default()
        {
            Some(stored) => stored == request_selection,
            None => match &selection {
                credit_notes::CreditSelection::Amount(amount) => existing
                    .try_get::<Decimal, _>("amount_gross")
                    .is_ok_and(|value| value == *amount),
                _ => false,
            },
        };
        let exact_replay = same_selection
            && existing
                .try_get::<String, _>("reason")
                .is_ok_and(|value| value == reason)
            && existing
                .try_get::<NaiveDate, _>("issued_on")
                .is_ok_and(|value| value == issued_on)
            && existing
                .try_get::<bool, _>("portal_visible")
                .is_ok_and(|value| value == body.portal_visible.unwrap_or(true));
        if !exact_replay {
            return err(
                StatusCode::CONFLICT,
                "Credit-note request id was already used with different data",
            );
        }
        let existing_id = existing.try_get::<Uuid, _>("id").unwrap_or_default();
        if let Err(e) = transaction.commit().await {
            tracing::error!(error = %e, invoice_id = %invoice_id, "finish credit-note idempotent replay");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create credit note",
            );
        }
        return match load_invoice_detail(&state, invoice_id, &auth, &deps).await {
            Ok(Some(invoice)) => Json(serde_json::json!({
                "credit_note_transaction_id": existing_id,
                "invoice": invoice,
                "idempotent_replay": true,
            }))
            .into_response(),
            Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
            Err(resp) => resp,
        };
    }
    let mut issued = match issue_credit_note_locked(
        &mut transaction,
        &context,
        &CreditNoteIssue {
            selection: &selection,
            request_selection: &request_selection,
            reason: &reason,
            issued_on,
            portal_visible: body.portal_visible.unwrap_or(true),
            request_id,
            user_id: auth.user_id,
            source_order_leistung_id: None,
            final_release_invoice_id: None,
        },
        &deps,
    )
    .await
    {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    if let Err(e) = transaction.commit().await {
        tracing::error!(error = %e, invoice_id = %invoice_id, "commit invoice credit note");
        issued.discard_document(&deps).await;
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create credit note",
        );
    }
    issued.publish(&state, auth.user_id).await;
    match load_invoice_detail(&state, invoice_id, &auth, &deps).await {
        Ok(Some(invoice)) => (
            StatusCode::CREATED,
            Json(serde_json::json!({
                "credit_note_transaction_id": issued.id,
                "document_number": issued.document_number,
                "credit_mode": issued.mode,
                "amount_net": decimal_to_string(issued.net),
                "amount_vat": decimal_to_string(issued.vat),
                "amount_gross": decimal_to_string(issued.gross),
                "released_prepayment_gross": decimal_to_string(issued.released_prepayment_gross()),
                "reversed_supplier_cost_gross": decimal_to_string(issued.reversed_supplier_cost_gross()),
                "advance_credit_notes": issued.follow_ups_json(),
                "invoice": invoice,
            })),
        )
            .into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Invoice not found"),
        Err(resp) => resp,
    }
}

/// What a new credit note credits and why.
pub(super) struct CreditNoteIssue<'a> {
    pub selection: &'a credit_notes::CreditSelection,
    /// Normalised selection stored for idempotent replays.
    pub request_selection: &'a Value,
    pub reason: &'a str,
    pub issued_on: NaiveDate,
    pub portal_visible: bool,
    pub request_id: Uuid,
    pub user_id: Uuid,
    /// The order service cancelled together with this credit note.
    pub source_order_leistung_id: Option<Uuid>,
    /// The final invoice whose release issued this credit note on one of its
    /// advances; the Storno of that final reverses it.
    pub final_release_invoice_id: Option<Uuid>,
}

/// A credit note issued in a transaction that has not committed yet.
pub(super) struct IssuedCreditNote {
    pub id: Uuid,
    pub invoice_id: Uuid,
    pub patient_id: Option<Uuid>,
    pub invoice_number: String,
    pub document_number: String,
    pub mode: &'static str,
    pub net: Decimal,
    pub vat: Decimal,
    pub gross: Decimal,
    pub currency: String,
    pub(super) blob: Option<stored_documents::PendingBlob>,
    /// What the credit note released to keep the invoice's rules.
    pub room: advance_settlement::CreditRoom,
    /// Credit notes closing the rest of advances whose money this credit
    /// note released (same transaction).
    pub follow_ups: Vec<IssuedCreditNote>,
}

impl IssuedCreditNote {
    /// Removes the archived PDFs written for a transaction that did not commit.
    pub async fn discard_document<D: InvoicesDeps>(&mut self, deps: &D) {
        if let Some(blob) = self.blob.take() {
            blob.discard(deps).await;
        }
        for follow_up in &mut self.follow_ups {
            if let Some(blob) = follow_up.blob.take() {
                blob.discard(deps).await;
            }
        }
    }

    pub(super) async fn publish_one(&self, state: &AppState, user_id: Uuid) {
        gmed_server_core::realtime::publish_invoice_event(
            state,
            Some(user_id),
            "invoice.credit_note_created",
            self.invoice_id,
            serde_json::json!({
                "credit_note_transaction_id": self.id,
                "amount_gross": decimal_to_string(self.gross),
                "patient_id": self.patient_id,
            }),
        )
        .await;
        // A credit note shown in the portal is told to the patient (owner
        // 2026-11-10); a hidden one and a hidden invoice notify nobody.
        patient_notices::notify_patient(
            state,
            self.invoice_id,
            patient_notices::PatientInvoiceNotice::CreditNoteIssued {
                credit_note_id: self.id,
                amount_gross: self.gross,
            },
        )
        .await;
    }

    /// Realtime events after the commit.
    pub async fn publish(&self, state: &AppState, user_id: Uuid) {
        self.publish_one(state, user_id).await;
        for follow_up in &self.follow_ups {
            follow_up.publish_one(state, user_id).await;
        }
    }

    pub fn released_prepayment_gross(&self) -> Decimal {
        self.room
            .released_prepayments
            .iter()
            .map(|(_, amount)| *amount)
            .sum()
    }

    pub fn reversed_supplier_cost_gross(&self) -> Decimal {
        self.room
            .reversed_supplier_costs
            .iter()
            .map(|(_, amount)| *amount)
            .sum()
    }

    pub fn summary_json(&self) -> Value {
        serde_json::json!({
            "credit_note_transaction_id": self.id,
            "document_number": self.document_number,
            "invoice_id": self.invoice_id,
            "invoice_number": self.invoice_number,
            "amount_net": decimal_to_string(self.net),
            "amount_vat": decimal_to_string(self.vat),
            "amount_gross": decimal_to_string(self.gross),
            "currency": self.currency,
        })
    }

    pub fn follow_ups_json(&self) -> Vec<Value> {
        self.follow_ups.iter().map(Self::summary_json).collect()
    }
}

/// Issues a credit note on an invoice the transaction has locked (`context`
/// read `FOR UPDATE`): lines and VAT per rate, gapless number, balances,
/// archived PDF and the audit row, all in the caller's transaction. Advance
/// money credited into the invoice beyond its corrected total is released and
/// the rest of that advance closed (refundable), re-billed supplier costs
/// beyond it are unbilled again ([`advance_settlement`]). The caller commits
/// and, when the commit fails, discards the documents.
pub(super) async fn issue_credit_note_locked<D: InvoicesDeps>(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    context: &InvoicePaymentContext,
    issue: &CreditNoteIssue<'_>,
    deps: &D,
) -> Result<IssuedCreditNote, axum::response::Response> {
    let plan = plan_credit_note_tx(transaction, context, issue.selection).await?;
    let room =
        advance_settlement::make_room_for_credit_tx(transaction, context, &plan, issue.user_id)
            .await?;
    let mut issued = store_credit_note_tx(
        transaction,
        context,
        issue,
        &plan,
        &room.released_advances,
        room.audit_json(),
        deps,
    )
    .await?;
    issued.room = room;
    if let Err(error) = advance_settlement::link_reversed_allocations_to_credit_note_tx(
        transaction,
        &issued.room.reversed_allocation_ids,
        issued.id,
    )
    .await
    {
        tracing::error!(
            %error,
            invoice_id = %context.invoice_id,
            credit_note_id = %issued.id,
            "link reversed supplier allocations to credit note"
        );
        issued.discard_document(deps).await;
        return Err(err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create credit note",
        ));
    }
    // A credit note on a final that released advance money: the money is
    // applied to what the same final still asks first (owner 2026-11-17,
    // QA3 B S1-2): the advance's unused share is VAT-corrected and moved onto
    // the final as a payment, like at the release; only the rest stays
    // refundable. The rows carry this transaction's time, so the reversal of
    // this credit note finds them (B S1-3).
    let is_final = !issued.room.released_advance_ids().is_empty()
        && sqlx::query_scalar::<_, bool>(
            "SELECT invoice_type = 'final' FROM invoices WHERE id = $1",
        )
        .bind(context.invoice_id)
        .fetch_one(&mut **transaction)
        .await
        .unwrap_or(false);
    // The advance credit notes below name this credit note as their cause,
    // not the release of the final (QA T4-11).
    let credit_note_number = issued.document_number.clone();
    if is_final {
        match advance_settlement::apply_advance_rests_tx(
            transaction,
            context.invoice_id,
            issue.user_id,
            Some(&credit_note_number),
            deps,
        )
        .await
        {
            Ok(mut rests) => issued.follow_ups.append(&mut rests.credit_notes),
            Err(response) => {
                issued.discard_document(deps).await;
                return Err(response);
            }
        }
    }
    for advance_id in issued.room.released_advance_ids() {
        // The released money is no longer needed by this invoice: the
        // advance's unused rest is closed, so the cash is refundable. On a
        // final the close names it: its Storno and the reversal of this
        // credit note give the rest back.
        match advance_settlement::close_advance_rest_tx(
            transaction,
            advance_id,
            &context.invoice_number,
            issue.user_id,
            advance_settlement::AdvanceRest::Unused,
            is_final.then_some(context.invoice_id),
            Some(&credit_note_number),
            deps,
        )
        .await
        {
            Ok(Some(credit)) => issued.follow_ups.push(credit),
            Ok(None) => {}
            Err(response) => {
                issued.discard_document(deps).await;
                return Err(response);
            }
        }
    }
    Ok(issued)
}

/// Lines, VAT and totals of a credit note on a locked invoice.
pub(super) async fn plan_credit_note_tx(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    context: &InvoicePaymentContext,
    selection: &credit_notes::CreditSelection,
) -> Result<credit_notes::CreditNotePlan, axum::response::Response> {
    let invoice_id = context.invoice_id;
    let failed = || {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create credit note",
        )
    };
    // VAT follows the credited lines: a 0 % pass-through line credits no VAT.
    let existing_credits = credit_notes::load_active_credits(transaction, invoice_id)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, invoice_id = %invoice_id, "load active credit notes");
            failed()
        })?;
    // An invoice whose line snapshot carries no amounts takes credits by
    // amount, VAT as on the invoice (QA D-55/D-56).
    let creditable = credit_notes::creditable_lines_for_invoice(
        &context.line_items,
        &existing_credits,
        context.total_gross,
    );
    let planned = match (selection, creditable.is_empty()) {
        (credit_notes::CreditSelection::Amount(amount), true) => {
            Ok(credit_notes::CreditNotePlan::without_lines(
                *amount,
                context.total_vat,
                context.total_gross,
            ))
        }
        _ => credit_notes::plan_credit_note(&creditable, selection),
    };
    let plan = planned.map_err(|error| {
        err(
            if error.is_conflict() {
                StatusCode::CONFLICT
            } else {
                StatusCode::UNPROCESSABLE_ENTITY
            },
            error.message(),
        )
    })?;
    if context.credited_amount + plan.gross > context.total_gross {
        return Err(err(
            StatusCode::CONFLICT,
            "Credit note exceeds invoice total",
        ));
    }
    Ok(plan)
}

/// Stores a planned credit note: gapless number, journal row, balances,
/// archived PDF and the audit row (`extra_audit` merged into its context).
pub(super) async fn store_credit_note_tx<D: InvoicesDeps>(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    context: &InvoicePaymentContext,
    issue: &CreditNoteIssue<'_>,
    plan: &credit_notes::CreditNotePlan,
    released_advances: &[document::DeductedAdvance],
    extra_audit: Value,
    deps: &D,
) -> Result<IssuedCreditNote, axum::response::Response> {
    let invoice_id = context.invoice_id;
    let failed = || {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create credit note",
        )
    };
    // A credit note names the issuer like the invoice (§ 14 Abs. 4 Nr. 2
    // UStG): not issued while GMED's tax registration is missing (QA D2-09).
    // The document keeps the registration of this moment
    // (`issuer_tax_snapshot`, set by the database).
    release::ensure_issuer_tax_registration(transaction).await?;
    // Gapless: the counter row is locked until this transaction ends.
    let sequence = release::next_correction_number(transaction, release::SERIES_CREDIT_NOTE)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, invoice_id = %invoice_id, "allocate credit-note number");
            failed()
        })?;
    let document_number = release::credit_note_number("CN", issue.issued_on, sequence);
    let credit_note_id = match sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO invoice_credit_note_transactions (
                invoice_id, transaction_type, request_id, document_number, reason,
                amount_net, amount_vat, amount_gross, currency,
                issued_on, portal_visible, created_by,
                credit_mode, line_items, request_selection, source_order_leistung_id,
                released_advances, final_release_invoice_id
           ) VALUES ($1, 'credit_note', $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15,
                     $16, $17)
           RETURNING id"#,
    )
    .bind(invoice_id)
    .bind(issue.request_id)
    .bind(&document_number)
    .bind(issue.reason)
    .bind(plan.net)
    .bind(plan.vat)
    .bind(plan.gross)
    .bind(&context.currency)
    .bind(issue.issued_on)
    .bind(issue.portal_visible)
    .bind(issue.user_id)
    .bind(plan.mode)
    .bind(plan.line_items_json())
    .bind(issue.request_selection)
    .bind(issue.source_order_leistung_id)
    // What the document states as released: kept with it (GoBD, the PDF
    // never changes).
    .bind(
        (!released_advances.is_empty())
            .then(|| storno::deducted_advances_to_json(released_advances)),
    )
    .bind(issue.final_release_invoice_id)
    .fetch_one(&mut **transaction)
    .await
    {
        Ok(id) => id,
        Err(sqlx::Error::Database(db_error))
            if matches!(
                db_error.code().as_deref(),
                Some("23505" | "23514" | "P0001")
            ) =>
        {
            tracing::warn!(error = %db_error, invoice_id = %invoice_id, "credit note refused by invoice rules");
            return Err(coded_err(
                StatusCode::CONFLICT,
                "credit_note_balance_rules",
                "Credit note violates invoice balance rules",
                serde_json::json!({}),
            ));
        }
        Err(e) => {
            tracing::error!(error = %e, invoice_id = %invoice_id, "insert invoice credit note");
            return Err(failed());
        }
    };
    if let Err(e) = recompute_invoice_settlement_status(transaction, invoice_id).await {
        tracing::error!(error = %e, invoice_id = %invoice_id, "recompute invoice after credit note");
        return Err(failed());
    }
    // If this credit note brings credited_amount to 100% of total_gross, reopen
    // any F-C8 concierge services billed solely by this invoice back to `ready`
    // (matching full cancellation/Storno).
    let fully_credited: bool = sqlx::query_scalar(
        "SELECT total_gross > 0 AND COALESCE(credited_amount, 0) >= total_gross
         FROM invoices WHERE id = $1",
    )
    .bind(invoice_id)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, invoice_id = %invoice_id, "check full credit after credit note");
        failed()
    })?
    .unwrap_or(false);
    if fully_credited
        && let Err(e) =
            concierge_lines::reopen_after_cancellation(transaction, invoice_id, issue.user_id).await
    {
        tracing::error!(error = %e, invoice_id = %invoice_id, "reopen concierge services after 100% credit note");
        return Err(failed());
    }
    // GoBD: the document is rendered once, at issue, and kept.
    let document = credit_note_pdf::store_issued_credit_note(
        transaction,
        invoice_id,
        credit_note_id,
        issue.user_id,
        deps,
    )
    .await?;
    let mut issued = IssuedCreditNote {
        id: credit_note_id,
        invoice_id,
        patient_id: context.patient_id,
        invoice_number: context.invoice_number.clone(),
        document_number,
        mode: plan.mode,
        net: plan.net,
        vat: plan.vat,
        gross: plan.gross,
        currency: context.currency.clone(),
        blob: document.blob,
        room: advance_settlement::CreditRoom::default(),
        follow_ups: Vec::new(),
    };
    let mut audit_context = serde_json::json!({
        "document_sha256": document.sha256,
        "document_file_name": document.file_name,
        "credit_note_transaction_id": credit_note_id,
        "document_number": issued.document_number,
        "credit_mode": plan.mode,
        "credited_line_indexes": plan
            .lines
            .iter()
            .map(|line| line.invoice_line_index)
            .collect::<Vec<_>>(),
        "amount_net": decimal_to_string(plan.net),
        "amount_vat": decimal_to_string(plan.vat),
        "amount_gross": decimal_to_string(plan.gross),
        "currency": context.currency,
        "reason": issue.reason,
        "patient_id": context.patient_id,
        "source_order_leistung_id": issue.source_order_leistung_id,
    });
    if let (Some(target), Some(extra)) = (audit_context.as_object_mut(), extra_audit.as_object()) {
        for (key, value) in extra {
            target.insert(key.clone(), value.clone());
        }
    }
    let audited = write_invoice_audit_tx(
        transaction,
        issue.user_id,
        "credit_note_created",
        invoice_id,
        audit_context,
    )
    .await;
    if let Err(e) = audited {
        tracing::error!(error = %e, invoice_id = %invoice_id, "audit invoice credit note");
        issued.discard_document(deps).await;
        return Err(failed());
    }
    Ok(issued)
}

/// Reads what the credit-note rules need of an invoice, with its invoice
/// date; `lock` locks the invoice row for a credit note in this transaction.
pub(super) async fn load_invoice_for_credit_note(
    conn: &mut sqlx::PgConnection,
    invoice_id: Uuid,
    lock: bool,
) -> Result<Option<(InvoicePaymentContext, Option<DateTime<Utc>>)>, sqlx::Error> {
    let sql = format!(
        r#"SELECT invoice.order_id, invoice.patient_id, invoice.invoice_number,
                  invoice.status, invoice.issued_at, invoice.total_vat, invoice.total_gross,
                  invoice.credited_amount, invoice.prepayment_applied_amount,
                  invoice.line_items, invoice.currency
           FROM invoices invoice
           WHERE invoice.id = $1
           {}"#,
        if lock { "FOR UPDATE OF invoice" } else { "" }
    );
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe::<&str>(&sql))
        .bind(invoice_id)
        .fetch_optional(&mut *conn)
        .await?
    else {
        return Ok(None);
    };
    let context = InvoicePaymentContext {
        invoice_id,
        order_id: row
            .try_get::<Option<Uuid>, _>("order_id")
            .unwrap_or_default(),
        patient_id: row.try_get::<Option<Uuid>, _>("patient_id")?,
        invoice_number: row
            .try_get::<Option<String>, _>("invoice_number")
            .unwrap_or_default()
            .unwrap_or_default(),
        invoice_status: row.try_get::<String, _>("status").unwrap_or_default(),
        total_vat: row
            .try_get::<Decimal, _>("total_vat")
            .unwrap_or(Decimal::ZERO),
        total_gross: row
            .try_get::<Decimal, _>("total_gross")
            .unwrap_or(Decimal::ZERO),
        credited_amount: row
            .try_get::<Decimal, _>("credited_amount")
            .unwrap_or(Decimal::ZERO),
        prepayment_applied_amount: row
            .try_get::<Decimal, _>("prepayment_applied_amount")
            .unwrap_or(Decimal::ZERO),
        currency: row
            .try_get::<String, _>("currency")
            .unwrap_or_else(|_| "EUR".to_string()),
        line_items: row
            .try_get::<Value, _>("line_items")
            .unwrap_or_else(|_| serde_json::json!([])),
    };
    let issued_at = row
        .try_get::<Option<DateTime<Utc>>, _>("issued_at")
        .unwrap_or_default();
    Ok(Some((context, issued_at)))
}
