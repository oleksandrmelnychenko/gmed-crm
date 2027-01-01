use super::*;

/// Longest staff-only note on a quote or an invoice (DB check as well).
pub const INTERNAL_NOTE_MAX_CHARS: usize = 4000;

/// Longest text Billing gives the line of a re-billed receipt.
pub(super) const REBILLED_LINE_TEXT_MAX_CHARS: usize = 500;

/// Error code: the staff-only note is longer than [`INTERNAL_NOTE_MAX_CHARS`].
pub const INTERNAL_NOTE_TOO_LONG: &str = "internal_note_too_long";

/// The staff-only note of a quote or an invoice: trimmed, empty means none.
/// It is never printed, never copied into another document and never given
/// to the patient portal or a payer, so it is not part of the issued (GoBD)
/// invoice and stays editable after release.
pub fn normalize_internal_note(value: Option<&str>) -> Result<Option<String>, &'static str> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if value.chars().count() > INTERNAL_NOTE_MAX_CHARS {
        return Err(INTERNAL_NOTE_TOO_LONG);
    }
    Ok(Some(value.to_string()))
}

pub fn internal_note_too_long() -> axum::response::Response {
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({
            "error": INTERNAL_NOTE_TOO_LONG,
            "message": "The internal note can have at most 4000 characters",
            "max_length": INTERNAL_NOTE_MAX_CHARS,
        })),
    )
        .into_response()
}

/// 409 for a receipt above the open balance that billing did not confirm as
/// an overpayment; names the excess so the UI can ask.
pub(super) fn payment_exceeds_balance(
    balance_due: Decimal,
    overpayment: Decimal,
) -> axum::response::Response {
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": "payment_exceeds_balance",
            "message": "Payment exceeds invoice balance; confirm the overpayment to record the excess as patient credit",
            "balance_due": decimal_to_string(balance_due),
            "overpayment_gross": decimal_to_string(overpayment),
            // The release of a draft with a payment received before it
            // asks for the same confirmation.
            "confirm_field": "confirm_overpayment",
        })),
    )
        .into_response()
}

pub(super) fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({
            "error": status.canonical_reason().unwrap_or("error"),
            "message": message
        })),
    )
        .into_response()
}

/// An error with a machine-readable `error` code (mapped by the UI) and extra
/// fields, e.g. which confirmation flag lets the request through.
pub(super) fn coded_err(
    status: StatusCode,
    code: &str,
    message: &str,
    extra: Value,
) -> axum::response::Response {
    let mut body = serde_json::json!({ "error": code, "message": message });
    if let (Some(body), Some(extra)) = (body.as_object_mut(), extra.as_object()) {
        for (key, value) in extra {
            body.insert(key.clone(), value.clone());
        }
    }
    (status, Json(body)).into_response()
}

/// Error code: a released invoice was to be cancelled without a reason of 3
/// to 1000 characters for its cancellation document (QA T4-14).
pub(super) const STORNO_REASON_REQUIRED: &str = "storno_reason_required";

/// Error code: an interim invoice was asked to bill the estimated outlays or
/// a pass-through cost not incurred yet (QA3 C S1-1).
pub(super) const INTERIM_UNDELIVERED_PASS_THROUGH: &str = "interim_undelivered_pass_through";

/// Error code: an estimate line's service changed its price, discount or
/// VAT after the estimate; what is billed is the signed estimate, so a new
/// KV/EA version comes first (QA3 D S2-2).
pub(super) const ESTIMATE_TERMS_OUTDATED: &str = "estimate_terms_outdated";

pub(super) const ESTIMATE_DISCOUNT_BELOW_QUOTE: &str = "estimate_discount_below_quote";

pub(super) const ESTIMATE_DISCOUNT_WHOLE_LINE: &str = "estimate_discount_whole_line";

/// The amounts of an estimate line billed with a discount above the quote's:
/// only the whole line at once, so a later part can never take back the
/// extra discount from the line total.
#[allow(clippy::too_many_arguments)]
pub(super) fn raised_discount_part(
    discount: Option<Decimal>,
    line_index: usize,
    already_allocated: Decimal,
    billed_net: Decimal,
    selected_quantity: Decimal,
    quoted_quantity: Decimal,
    unit_price: Decimal,
    vat_rate: Decimal,
) -> Result<Option<money::LineAmounts>, axum::response::Response> {
    let Some(discount) = discount else {
        return Ok(None);
    };
    if already_allocated > Decimal::ZERO
        || billed_net != Decimal::ZERO
        || selected_quantity < quoted_quantity
    {
        return Err(coded_err(
            StatusCode::CONFLICT,
            ESTIMATE_DISCOUNT_WHOLE_LINE,
            "A discount above the estimate applies only when the whole estimate line is billed at once",
            json!({ "line_index": line_index }),
        ));
    }
    Ok(Some(money::line_amounts(
        selected_quantity,
        unit_price,
        vat_rate,
        discount,
    )))
}

/// Error code: the quantities asked for are reserved by an unreleased draft
/// of the order (QA3 D S3-9).
pub(super) const QUANTITIES_HELD_BY_DRAFT: &str = "quote_quantities_held_by_draft";

/// A 409 about quote quantities that an unreleased draft of the order holds
/// says so (and names the draft) instead of «fully invoiced» (QA3 D S3-9).
pub(super) async fn quantities_held_by_draft(
    state: &AppState,
    order_id: Uuid,
    response: axum::response::Response,
) -> axum::response::Response {
    if response.status() != StatusCode::CONFLICT {
        return response;
    }
    let (parts, body) = response.into_parts();
    let bytes = axum::body::to_bytes(body, 64 * 1024)
        .await
        .unwrap_or_default();
    let quantity_conflict = serde_json::from_slice::<Value>(&bytes)
        .ok()
        .and_then(|value| {
            value
                .get("message")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .is_some_and(|message| {
            matches!(
                message.as_str(),
                "A selected quote line has already been fully invoiced"
                    | "Selected quantity exceeds the remaining quote line quantity"
                    | "This quote has no remaining quantities to invoice"
            )
        });
    if !quantity_conflict {
        return axum::response::Response::from_parts(parts, axum::body::Body::from(bytes));
    }
    let draft = sqlx::query(
        r#"SELECT id, invoice_type FROM invoices
           WHERE order_id = $1 AND status = 'draft'
           ORDER BY created_at DESC, id DESC
           LIMIT 1"#,
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await;
    match draft {
        Ok(Some(row)) => coded_err(
            StatusCode::CONFLICT,
            QUANTITIES_HELD_BY_DRAFT,
            "An unreleased draft invoice of this order reserves these quantities; release or delete the draft first",
            json!({
                "draft_invoice_id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "draft_invoice_type": row.try_get::<String, _>("invoice_type").unwrap_or_default(),
            }),
        ),
        _ => axum::response::Response::from_parts(parts, axum::body::Body::from(bytes)),
    }
}

/// Error code: an invoice line contradicts its tax profile (rate or category;
/// guard trigger `validate_invoice_line_tax_profiles`, QA3 D S2-2).
pub const INVOICE_LINE_PROFILE_MISMATCH: &str = "invoice_line_tax_profile_mismatch";

/// The guard's refusal as a 422 instead of a server error.
pub fn invoice_line_profile_conflict(error: &sqlx::Error) -> Option<axum::response::Response> {
    let sqlx::Error::Database(db_error) = error else {
        return None;
    };
    (db_error.constraint() == Some("invoice_line_tax_profile_consistent")).then(|| {
        coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            INVOICE_LINE_PROFILE_MISMATCH,
            "An invoice line's VAT rate or category contradicts its tax profile; create a new version of the cost estimate",
            json!({}),
        )
    })
}

/// Error code of an invoice whose positions add up to less than nothing: the
/// credit for what an earlier invoice billed and the order never delivered
/// is larger than what the invoice bills.
pub(super) const INVOICE_TOTAL_NEGATIVE: &str = "invoice_total_negative";

/// An invoice never has a negative amount: money billed too much on an
/// earlier invoice is given back with a credit note on that invoice. Checked
/// once the services outside the estimate have joined the positions — they
/// may outweigh the credit (hours paid ahead and fewer worked, owner
/// 2026-11-29).
pub(super) fn ensure_invoice_total_not_negative(
    snapshot: &InvoiceCreationSnapshot,
) -> Result<(), axum::response::Response> {
    if snapshot.total_gross >= Decimal::ZERO {
        return Ok(());
    }
    Err(coded_err(
        StatusCode::CONFLICT,
        INVOICE_TOTAL_NEGATIVE,
        "The positions add up to a negative amount: more was billed before than was delivered. Credit the difference with a credit note on the earlier invoice",
        json!({ "credit_gross": money::money_string(-snapshot.total_gross) }),
    ))
}

pub(super) fn estimate_terms_outdated(line_index: usize) -> axum::response::Response {
    coded_err(
        StatusCode::CONFLICT,
        ESTIMATE_TERMS_OUTDATED,
        "The estimate is outdated: the terms of a position changed. Create a new version of the cost estimate and the single order first",
        json!({ "line_index": line_index }),
    )
}

pub(super) fn can_read_invoices(role: Role) -> bool {
    role.can(Capability::InvoicesView)
}

pub(super) fn can_create_invoices(role: Role) -> bool {
    role.can(Capability::InvoicesCreate)
}

pub(super) fn can_manage_invoice_finance(role: Role) -> bool {
    role.can(Capability::InvoicesFinance)
}

pub(super) fn can_manage_invoice_visibility(role: Role) -> bool {
    role.can(Capability::InvoicesVisibility)
}

pub(super) fn can_read_accounting_ledger(role: Role) -> bool {
    role.can(Capability::AccountingView)
}

pub(super) fn normalize_invoice_list_page(page: Option<usize>) -> Result<usize, &'static str> {
    match page {
        Some(0) => Err("Invalid invoice page"),
        Some(value) => Ok(value),
        None => Ok(1),
    }
}

pub(super) fn normalize_invoice_list_per_page(
    per_page: Option<usize>,
) -> Result<usize, &'static str> {
    match per_page {
        Some(0) => Err("Invalid invoice page size"),
        Some(value) => Ok(value.min(50)),
        None => Ok(12),
    }
}

pub(super) fn is_valid_invoice_type(value: &str) -> bool {
    matches!(value, "advance" | "interim" | "final")
}

pub(super) fn is_valid_invoice_status(value: &str) -> bool {
    matches!(
        value,
        "draft" | "sent" | "partially_paid" | "paid" | "overdue" | "cancelled"
    )
}

/// Manual invoice status moves. `paid` and `partially_paid` are derived from
/// the payment journal, so asking for `sent` on a settled invoice only
/// re-normalises it through `recompute_invoice_settlement_status`. A released
/// invoice never returns to draft: it is corrected by cancelling it.
/// Status filters of the invoice lists: the stored statuses and `credited`,
/// the display status of a fully credited invoice.
pub(super) fn is_valid_invoice_status_filter(value: &str) -> bool {
    is_valid_invoice_status(value)
        || value == INVOICE_DISPLAY_CREDITED
        || value == INVOICE_FILTER_ADVANCE_COVERED
}

/// List filter «Покрывается авансом» (QA2 S3): an open settlement invoice
/// the order's paid advances, not set off yet, cover in full.
pub(super) const INVOICE_FILTER_ADVANCE_COVERED: &str = "advance_covered";

/// Display status of a released invoice whose credit notes cover its whole
/// total (RU "Закрыт кредит-нотой", DE "Gutgeschrieben"); SQL `invoice_display_status`.
pub const INVOICE_DISPLAY_CREDITED: &str = "credited";

/// The status shown to users: `credited` for a released invoice fully
/// covered by credit notes (it is settled by the correction, not paid), else
/// the stored status. A partly credited invoice keeps its paid/open status.
pub fn invoice_display_status(
    status: &str,
    total_gross: Decimal,
    credited_amount: Decimal,
) -> &str {
    if !matches!(status, "draft" | "cancelled")
        && total_gross > Decimal::ZERO
        && credited_amount >= total_gross
    {
        INVOICE_DISPLAY_CREDITED
    } else {
        status
    }
}

pub(super) fn is_valid_invoice_status_transition(from: &str, to: &str) -> bool {
    if from == to {
        return true;
    }
    match from {
        "draft" => matches!(to, "sent" | "cancelled"),
        "sent" => matches!(to, "overdue" | "cancelled"),
        "partially_paid" => matches!(to, "sent" | "overdue" | "cancelled"),
        "paid" => matches!(to, "sent"),
        "overdue" => matches!(to, "sent" | "cancelled"),
        _ => false,
    }
}

pub(super) fn is_valid_dunning_level(value: &str) -> bool {
    matches!(value, "first" | "second" | "collections")
}

pub(super) fn is_valid_invoice_payment_method(value: &str) -> bool {
    matches!(
        value,
        "bank_transfer" | "card" | "cash" | "direct_debit" | "cheque" | "other"
    )
}

/// Methods accepted when recording a manual refund; includes `mollie` so
/// billing can mirror refunds issued in the Mollie Dashboard.
pub(super) fn is_valid_invoice_refund_method(value: &str) -> bool {
    is_valid_invoice_payment_method(value) || value == "mollie"
}

pub(super) fn invoice_is_patient_visible(status: &str) -> bool {
    status != "draft"
}

pub(super) fn invoice_portal_visibility_payload(
    portal_visible: bool,
    hide_amounts_from_patient: bool,
    line_items_visible_to_patient: bool,
    pdf_visible_to_patient: bool,
) -> Value {
    let visible_to_patient = portal_visible;
    let amounts_visible_to_patient = visible_to_patient && !hide_amounts_from_patient;
    let line_items_visible_to_patient = amounts_visible_to_patient && line_items_visible_to_patient;
    let pdf_visible_to_patient =
        visible_to_patient && amounts_visible_to_patient && pdf_visible_to_patient;

    let redaction_reason = if !visible_to_patient {
        Some("invoice_hidden_from_patient")
    } else if !amounts_visible_to_patient {
        Some("amounts_hidden_from_patient")
    } else if !line_items_visible_to_patient {
        Some("line_items_hidden_from_patient")
    } else {
        None
    };

    serde_json::json!({
        "visible_to_patient": visible_to_patient,
        "amounts_visible_to_patient": amounts_visible_to_patient,
        "line_items_visible_to_patient": line_items_visible_to_patient,
        "pdf_visible_to_patient": pdf_visible_to_patient,
        "redaction_reason": redaction_reason,
    })
}

pub(super) fn row_invoice_portal_visibility(row: &sqlx::postgres::PgRow) -> Value {
    invoice_portal_visibility_payload(
        row.try_get::<bool, _>("portal_visible").unwrap_or(true),
        row.try_get::<bool, _>("hide_amounts_from_patient")
            .unwrap_or(false),
        row.try_get::<bool, _>("line_items_visible_to_patient")
            .unwrap_or(true),
        row.try_get::<bool, _>("pdf_visible_to_patient")
            .unwrap_or(true),
    )
}

/// Staff working context in the invoice detail that the patient portal must
/// not receive: internal visibility notes, the staff-only internal note,
/// advances available for crediting, the supporting documents list, the
/// contract link, the credit-note form data, credit transfers (internal
/// notes, other invoices), the patient's relatives offered as payers and the
/// order a counterparty invoice is linked to.
pub(super) const STAFF_ONLY_INVOICE_KEYS: [&str; 22] = [
    "related_order_id",
    "related_order_number",
    "related_order_patient_id",
    "related_order_patient_pid",
    "advance_categories",
    "expected_prepayment_gross",
    "release_advance_rest_gross",
    "dunning_block",
    "visibility_note",
    "internal_note",
    "available_prepayments",
    "supporting_documents",
    "contract_id",
    "creditable_lines",
    "credit_note_limit_gross",
    "credit_transfers",
    "credit_transfer_targets",
    "payer_relation_options",
    "advance_settlement",
    "payment_proofs",
    "supplier_cost_allocated_gross",
    "mollie_issues",
];

/// Internal pricing and sourcing fields of an invoice line (VAT source
/// explanation, tax profile, provider/doctor and source record ids).
pub(super) const STAFF_ONLY_INVOICE_LINE_KEYS: [&str; 15] = [
    "vat_source",
    "vat_source_explanation",
    "tax_profile_id",
    "tax_profile_key",
    "tax_profile_name",
    "tax_profile_vat_rate",
    "doctor_id",
    "provider_id",
    "source_order_leistung_id",
    "source_order_id",
    "source_document_id",
    "source_external_invoice_id",
    "external_document_id",
    "quote_line_index",
    "quoted_quantity",
];

pub(super) fn redact_patient_invoice_payload(invoice: &mut Value) {
    if let Some(map) = invoice.as_object_mut() {
        for key in STAFF_ONLY_INVOICE_KEYS {
            map.remove(key);
        }
        if let Some(payer) = map.get_mut("payer").and_then(Value::as_object_mut) {
            payer.remove("notes");
        }
        if let Some(items) = map.get_mut("line_items").and_then(Value::as_array_mut) {
            for item in items.iter_mut().filter_map(Value::as_object_mut) {
                for key in STAFF_ONLY_INVOICE_LINE_KEYS {
                    item.remove(key);
                }
            }
        }
    }
    let Some(visibility) = invoice.get("portal_visibility").cloned() else {
        return;
    };
    let amounts_visible = visibility
        .get("amounts_visible_to_patient")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let line_items_visible = visibility
        .get("line_items_visible_to_patient")
        .and_then(Value::as_bool)
        .unwrap_or(amounts_visible);

    let Some(map) = invoice.as_object_mut() else {
        return;
    };

    if !amounts_visible {
        for key in [
            "total_net",
            "total_vat",
            "total_gross",
            "credited_amount",
            "adjusted_total_gross",
            "paid_amount",
            "prepayment_applied_amount",
            "balance_due",
            "advance_credit_available",
            "amount_to_pay",
            "reminder_amount",
            "recipient_credit_available",
            "credit_balance",
            "refundable_cash_amount",
        ] {
            map.insert(key.to_string(), Value::Null);
        }
        // Each credited advance carries its amount.
        map.insert("prepayment_allocations".to_string(), serde_json::json!([]));
        // Money received before the invoice repeats an amount (Portal-3).
        if let Some(received) = map
            .get_mut("payment_received")
            .and_then(Value::as_object_mut)
        {
            received.insert("amount_gross".to_string(), Value::Null);
        }
        // The cancellation document repeats the invoice's amounts (QA 2026-10-31).
        if let Some(storno) = map
            .get_mut("storno_document")
            .and_then(Value::as_object_mut)
        {
            for key in ["amount_net", "amount_vat", "amount_gross"] {
                storno.insert(key.to_string(), Value::Null);
            }
            storno.insert("vat_breakdown".to_string(), serde_json::json!([]));
        }
    }

    if !line_items_visible {
        map.insert("line_items".to_string(), serde_json::json!([]));
    }
}

/// An invoice or a quote in the patient's own Art. 15 download, as the portal
/// shows it (QA 2026-10-31): `row` carries the portal visibility columns. The
/// download leaves the visibility itself out.
pub fn redact_row_for_patient_export(item: &mut Value, row: &sqlx::postgres::PgRow) {
    let visibility = row_invoice_portal_visibility(row);
    if let Some(map) = item.as_object_mut() {
        map.insert("portal_visibility".to_string(), visibility);
    }
    redact_patient_invoice_payload(item);
    if let Some(map) = item.as_object_mut() {
        map.remove("portal_visibility");
    }
}

/// Invoice number assigned at release: the invoice date and the next value
/// of the gapless counter (see `release`).
pub(super) fn gen_invoice_number(invoice_date: NaiveDate, seq: i64) -> String {
    format!("INV-{}-{:04}", invoice_date.format("%Y%m%d"), seq)
}

pub(super) fn parse_optional_date(value: Option<&str>) -> Result<Option<NaiveDate>, &'static str> {
    match value {
        Some(raw) if !raw.trim().is_empty() => NaiveDate::parse_from_str(raw, "%Y-%m-%d")
            .map(Some)
            .map_err(|_| "Invalid date (YYYY-MM-DD)"),
        _ => Ok(None),
    }
}

pub(super) fn normalize_optional(value: Option<&str>) -> Option<String> {
    let trimmed = value?.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Whether `requested` would change the stored remark of a released invoice.
/// No remark in the request leaves the stored one as it is.
pub(super) fn changes_released_notes(requested: Option<&str>, stored: Option<&str>) -> bool {
    normalize_optional(requested)
        .is_some_and(|requested| Some(requested.as_str()) != stored.map(str::trim))
}

pub(super) fn decimal_to_string(value: Decimal) -> String {
    money::money_string(value)
}

/// Amount still owed on an invoice. A cancelled invoice owes nothing, whatever
/// its stored totals: the portal and the staff lists showed its full total as
/// open.
pub(super) fn invoice_balance_due(
    status: &str,
    total_gross: Decimal,
    credited_amount: Decimal,
    paid_amount: Decimal,
    prepayment_applied_amount: Decimal,
) -> Decimal {
    if status == "cancelled" {
        return Decimal::ZERO;
    }
    (total_gross - credited_amount - paid_amount - prepayment_applied_amount).max(Decimal::ZERO)
}

pub(super) fn round_accounting_money(value: Decimal) -> Decimal {
    money::round_cents(value)
}

pub(super) fn value_to_decimal(value: &Value) -> Decimal {
    match value {
        Value::String(text) => Decimal::from_str(text).unwrap_or(Decimal::ZERO),
        Value::Number(number) => Decimal::from_str(&number.to_string()).unwrap_or(Decimal::ZERO),
        _ => Decimal::ZERO,
    }
}

pub(super) fn compute_invoice_line_parts(
    quantity: Decimal,
    unit_price_net: Decimal,
    vat_rate: Decimal,
    discount_percent: Decimal,
) -> (Decimal, Decimal, Decimal) {
    let amounts = money::line_amounts(quantity, unit_price_net, vat_rate, discount_percent);
    (amounts.net, amounts.vat, amounts.gross)
}

pub(super) fn proportional_share(amount: Decimal, part: Decimal, total: Decimal) -> Decimal {
    if amount == Decimal::ZERO || part == Decimal::ZERO || total == Decimal::ZERO {
        Decimal::ZERO
    } else {
        round_accounting_money(amount * part / total)
    }
}

pub(super) fn invoice_passthrough_totals(line_items: &Value) -> (Decimal, Decimal, Decimal) {
    let Some(items) = line_items.as_array() else {
        return (Decimal::ZERO, Decimal::ZERO, Decimal::ZERO);
    };

    items.iter().fold(
        (Decimal::ZERO, Decimal::ZERO, Decimal::ZERO),
        |(net, vat, gross), item| {
            let is_cost_passthrough = gmed_shared::money::json_line_pass_through(&item);
            if !is_cost_passthrough {
                return (net, vat, gross);
            }
            (
                net + value_to_decimal(item.get("line_net").unwrap_or(&Value::Null)),
                vat + value_to_decimal(item.get("line_vat").unwrap_or(&Value::Null)),
                gross + value_to_decimal(item.get("line_gross").unwrap_or(&Value::Null)),
            )
        },
    )
}

pub(super) async fn write_invoice_audit(
    state: &AppState,
    user_id: Uuid,
    action: &str,
    invoice_id: Uuid,
    context: Value,
) {
    state.audit_sender.try_send(audit::domain_event(
        action.to_string(),
        Some(user_id),
        "invoice",
        Some(invoice_id),
        context,
    ));
}

/// Audit row of an invoice change written in the changing transaction: it
/// commits or rolls back with the change and cannot be lost to a full queue.
pub(super) async fn write_invoice_audit_tx(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
    action: &str,
    invoice_id: Uuid,
    context: Value,
) -> Result<(), sqlx::Error> {
    audit::write_in_transaction(
        conn,
        &audit::domain_event(
            action.to_string(),
            Some(user_id),
            "invoice",
            Some(invoice_id),
            context,
        ),
    )
    .await
}

pub(super) async fn can_access_patient<D: InvoicesDeps>(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    deps: &D,
) -> Result<bool, axum::response::Response> {
    // The patient portal reads its own invoices (`/me/invoices…`, payments,
    // credit notes, Mollie) through its assignment, as before the staff rule
    // of 750d4035c: a patient has no `PatientsView`, so that rule refused it.
    if auth.role == Role::Patient {
        return gmed_ops_core::access::has_active_patient_assignment(
            &state.db,
            patient_id,
            auth.user_id,
        )
        .await
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = %patient_id, "validate own patient access");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate patient access",
            )
        });
    }
    deps.has_billing_patient_access(state, auth, patient_id)
        .await
}

pub(super) async fn ensure_patient_access<D: InvoicesDeps>(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    deps: &D,
) -> Result<(), axum::response::Response> {
    match can_access_patient(state, auth, patient_id, deps).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(err(StatusCode::FORBIDDEN, "Insufficient permissions")),
        Err(resp) => Err(resp),
    }
}

/// The patient a counterparty invoice (`invoices i`) is addressed to, if any.
pub(super) const ADDRESSED_PATIENT_SQL: &str = "CASE WHEN i.patient_id IS NULL THEN COALESCE(i.payer_patient_id, \
     CASE WHEN i.recipient_entity_type = 'patient' THEN i.recipient_entity_id END) END";

pub(super) async fn can_access_invoice<D: InvoicesDeps>(
    state: &AppState,
    auth: &AuthUser,
    invoice_id: Uuid,
    patient_id: Option<Uuid>,
    deps: &D,
) -> Result<bool, axum::response::Response> {
    if let Some(patient_id) = patient_id {
        return can_access_patient(state, auth, patient_id, deps).await;
    }
    if !matches!(auth.role, Role::Ceo | Role::CeoAssistant | Role::Billing) {
        return Ok(false);
    }
    // A counterparty invoice has no patient of its own, but it may be addressed
    // to one and then carries their name and address: the caller's patient
    // rules apply to that person (security assessment 2027-01-01, AUTHZ-02/03).
    let addressed_patient = sqlx::query_scalar::<_, Option<Uuid>>(sqlx::AssertSqlSafe(format!(
        "SELECT {} FROM invoices i WHERE i.id = $1",
        ADDRESSED_PATIENT_SQL
    )))
    .bind(invoice_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, %invoice_id, "load the patient a counterparty invoice is addressed to");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate invoice access",
        )
    })?
    .flatten();
    match addressed_patient {
        Some(patient_id) => can_access_patient(state, auth, patient_id, deps).await,
        None => Ok(true),
    }
}

pub(super) async fn ensure_invoice_access<D: InvoicesDeps>(
    state: &AppState,
    auth: &AuthUser,
    invoice_id: Uuid,
    patient_id: Option<Uuid>,
    deps: &D,
) -> Result<(), axum::response::Response> {
    match can_access_invoice(state, auth, invoice_id, patient_id, deps).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(err(StatusCode::FORBIDDEN, "Insufficient permissions")),
        Err(resp) => Err(resp),
    }
}
