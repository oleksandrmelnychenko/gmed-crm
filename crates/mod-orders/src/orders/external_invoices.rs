use super::*;

pub(super) const EXTERNAL_INVOICE_CHECK_INTERVAL_SECS: u64 = 60 * 60 * 6;

#[derive(Default, Clone, Copy, Debug)]
pub struct ExternalInvoiceDeadlineRunSummary {
    pub overdue_marked: u64,
    pub notifications_created: u64,
}

pub(super) fn is_valid_external_invoice_status(value: &str) -> bool {
    matches!(
        value,
        "expected" | "received" | "approved" | "paid" | "overdue" | "cancelled"
    )
}

pub(super) fn is_valid_external_invoice_paid_by(value: &str) -> bool {
    matches!(value, "patient" | "agency" | "unpaid")
}

pub(super) fn external_invoice_payment_state_is_consistent(status: &str, paid_by: &str) -> bool {
    (status == "paid") == (paid_by != "unpaid")
}

pub(super) fn can_decide_external_invoice_payment(role: Role, status: &str) -> bool {
    !matches!(status, "approved" | "paid" | "overdue")
        || role.has_full_access()
        || matches!(role, Role::Billing)
}

pub(super) fn external_invoice_payment_decision_forbidden() -> axum::response::Response {
    err(
        StatusCode::FORBIDDEN,
        "Only billing or the CEO can approve a supplier invoice or record its payment",
    )
}

pub async fn external_invoice_active_allocation_count(
    executor: impl sqlx::PgExecutor<'_>,
    external_invoice_id: Uuid,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT COUNT(*)
           FROM external_invoice_patient_invoice_allocations allocation
           JOIN invoices patient_invoice ON patient_invoice.id = allocation.patient_invoice_id
           WHERE allocation.external_invoice_id = $1
             AND allocation.reversed_at IS NULL
             AND patient_invoice.status <> 'cancelled'"#,
    )
    .bind(external_invoice_id)
    .fetch_one(executor)
    .await
}

pub const EXTERNAL_INVOICE_ALLOCATIONS_BLOCK_CANCELLATION: &str =
    "Reverse the patient-invoice allocations of this supplier invoice before cancelling it";

pub(super) fn external_invoice_allocations_block_cancellation() -> axum::response::Response {
    err(
        StatusCode::CONFLICT,
        EXTERNAL_INVOICE_ALLOCATIONS_BLOCK_CANCELLATION,
    )
}

pub(super) fn is_valid_external_invoice_transition(current: &str, next: &str) -> bool {
    current == next
        || matches!(
            (current, next),
            ("expected", "received" | "cancelled")
                | ("received", "approved" | "cancelled")
                | ("approved", "paid" | "overdue" | "cancelled")
                | ("overdue", "paid" | "cancelled")
        )
}

pub(super) async fn list_external_invoices<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::InvoicesView) {
        return e;
    }
    match can_access_order(&state, &auth, order_id, None, &deps).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    match sqlx::query(
        r#"SELECT ei.id, ei.source_document_id, ei.provider_id, ei.order_leistung_id, ei.external_invoice_number, ei.invoice_date,
                  ei.due_date, ei.amount_net, ei.amount_vat, ei.amount_gross, ei.currency,
                  ei.status, ei.paid_by, ei.service_delivered,
                  receivable.patient_receivable_gross,
                  -- «К выплате партнёру»: approved invoices only (QA T5-39).
                  CASE WHEN ei.status IN ('approved', 'overdue', 'paid')
                       THEN provider_settlement.remaining_provider_liability_gross
                       ELSE 0
                  END AS remaining_provider_liability_gross,
                  provider_settlement.company_paid_gross,
                  provider_settlement.settlement_status,
                  receivable.allocated_receivable_gross,
                  receivable.remaining_receivable_gross,
                  receivable.order_service_billed,
                  ei.received_at, ei.paid_at, ei.notes, ei.created_at, ei.updated_at,
                  COALESCE(pr.name, NULLIF(BTRIM(ei.supplier_name), '')) AS provider_name,
                  provider_taxonomy.id AS provider_taxonomy_node_id,
                  provider_taxonomy.code AS provider_taxonomy_node_code,
                  provider_taxonomy.name_de AS provider_taxonomy_node_name_de,
                  provider_taxonomy.name_ru AS provider_taxonomy_node_name_ru
           FROM external_invoices ei
           JOIN external_invoice_receivable_balances receivable
             ON receivable.external_invoice_id = ei.id
           JOIN external_invoice_provider_settlement_balances provider_settlement
             ON provider_settlement.external_invoice_id = ei.id
           LEFT JOIN providers pr ON pr.id = ei.provider_id
           LEFT JOIN LATERAL (
               SELECT ptn.id, ptn.code, ptn.name_de, ptn.name_ru
               FROM provider_taxonomy_assignments pta
               JOIN provider_taxonomy_nodes ptn ON ptn.id = pta.taxonomy_node_id
               WHERE pta.provider_id = pr.id
               ORDER BY pta.is_primary DESC, ptn.sort_order, ptn.name_de
               LIMIT 1
           ) provider_taxonomy ON true
           WHERE ei.order_id = $1
           ORDER BY ei.created_at DESC"#,
    )
    .bind(order_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
                items.push(serde_json::json!({
                    "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                    "provider_id": row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default(),
                    "order_leistung_id": row.try_get::<Option<Uuid>, _>("order_leistung_id").unwrap_or_default(),
                    "provider_name": row.try_get::<Option<String>, _>("provider_name").unwrap_or_default(),
                    "provider_taxonomy_node_id": row.try_get::<Option<Uuid>, _>("provider_taxonomy_node_id").unwrap_or_default(),
                    "provider_taxonomy_node_code": row.try_get::<Option<String>, _>("provider_taxonomy_node_code").unwrap_or_default(),
                    "provider_taxonomy_node_name_de": row.try_get::<Option<String>, _>("provider_taxonomy_node_name_de").unwrap_or_default(),
                    "provider_taxonomy_node_name_ru": row.try_get::<Option<String>, _>("provider_taxonomy_node_name_ru").unwrap_or_default(),
                    "external_invoice_number": row.try_get::<String, _>("external_invoice_number").unwrap_or_default(),
                    "source_document_id": row.try_get::<Option<Uuid>, _>("source_document_id").ok().flatten(),
                    "invoice_date": row.try_get::<Option<chrono::NaiveDate>, _>("invoice_date").unwrap_or_default().map(|value| value.to_string()),
                    "due_date": row.try_get::<Option<chrono::NaiveDate>, _>("due_date").unwrap_or_default().map(|value| value.to_string()),
                    "amount_net": row.try_get::<rust_decimal::Decimal, _>("amount_net").unwrap_or(rust_decimal::Decimal::ZERO),
                    "amount_vat": row.try_get::<rust_decimal::Decimal, _>("amount_vat").unwrap_or(rust_decimal::Decimal::ZERO),
                    "amount_gross": row.try_get::<rust_decimal::Decimal, _>("amount_gross").unwrap_or(rust_decimal::Decimal::ZERO),
                    "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
                    "status": row.try_get::<String, _>("status").unwrap_or_default(),
                    "paid_by": row.try_get::<String, _>("paid_by").unwrap_or_else(|_| "unpaid".to_string()),
                    "service_delivered": row.try_get::<bool, _>("service_delivered").unwrap_or(false),
                    "patient_receivable_gross": row.try_get::<rust_decimal::Decimal, _>("patient_receivable_gross").unwrap_or(rust_decimal::Decimal::ZERO),
                    "allocated_receivable_gross": row.try_get::<rust_decimal::Decimal, _>("allocated_receivable_gross").unwrap_or(rust_decimal::Decimal::ZERO),
                    "remaining_receivable_gross": row.try_get::<rust_decimal::Decimal, _>("remaining_receivable_gross").unwrap_or(rust_decimal::Decimal::ZERO),
                    "order_service_billed": row.try_get::<bool, _>("order_service_billed").unwrap_or(false),
                    "provider_liability_gross": row.try_get::<rust_decimal::Decimal, _>("remaining_provider_liability_gross").unwrap_or(rust_decimal::Decimal::ZERO),
                    "company_paid_gross": row.try_get::<rust_decimal::Decimal, _>("company_paid_gross").unwrap_or(rust_decimal::Decimal::ZERO),
                    "provider_settlement_status": row.try_get::<String, _>("settlement_status").unwrap_or_default(),
                    "received_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("received_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                    "paid_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("paid_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                    "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
                    "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").unwrap_or_else(|_| chrono::Utc::now()).to_rfc3339(),
                    "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").unwrap_or_else(|_| chrono::Utc::now()).to_rfc3339(),
                }));
            }
            Json(items).into_response()
        }
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "list external invoices");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load external invoices",
            )
        }
    }
}

pub(super) async fn create_company_external_invoice<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CreateExternalInvoiceRequest>,
    deps: D,
) -> axum::response::Response {
    create_unassigned_external_invoice(state, auth, body, None, &deps).await
}

pub(super) async fn create_patient_external_invoice<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    Json(body): Json<CreateExternalInvoiceRequest>,
    deps: D,
) -> axum::response::Response {
    create_unassigned_external_invoice(state, auth, body, Some(patient_id), &deps).await
}

pub(super) async fn create_unassigned_external_invoice(
    state: AppState,
    auth: AuthUser,
    body: CreateExternalInvoiceRequest,
    patient_id: Option<Uuid>,
    deps: &impl OrdersDeps,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::OrdersEconomics) {
        return response;
    }
    if body.patient_id.is_some() && body.patient_id != patient_id {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invoice patient must match the selected context",
        );
    }
    if body.order_leistung_id.is_some() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invoice service requires an order",
        );
    }
    if let Some(patient_id) = patient_id {
        if auth.role == Role::PatientManager
            && let Err(response) = ensure_patient_access(&state, &auth, patient_id, deps).await
        {
            return response;
        }
        match sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM patients WHERE id = $1)")
            .bind(patient_id)
            .fetch_one(&state.db)
            .await
        {
            Ok(true) => {}
            Ok(false) => return err(StatusCode::NOT_FOUND, "Patient not found"),
            Err(_) => {
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate patient",
                );
            }
        }
    }
    let invoice_scope = if patient_id.is_some() {
        "patient_order"
    } else {
        "company"
    };
    let status = "received";

    let Some(source_document_id) = body.source_document_id else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invoice source document is required",
        );
    };
    let external_invoice_number = body.external_invoice_number.trim();
    if external_invoice_number.is_empty() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "External invoice number is required",
        );
    }
    let supplier_name = body
        .supplier_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let Some(supplier_name) = supplier_name else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invoice supplier is required",
        );
    };
    if supplier_name.chars().count() > 500 || external_invoice_number.chars().count() > 250 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Company invoice supplier or number is too long",
        );
    }
    if let Err(response) = validate_provider_doctor_context(&state, body.provider_id, None).await {
        return response;
    }

    let invoice_date = match parse_optional_invoice_date(body.invoice_date.as_deref()) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let due_date = match parse_optional_order_date(body.due_date.as_deref()) {
        Ok(value) => value,
        Err(response) => return response,
    };
    if let Err(response) = ensure_due_not_before_invoice_date(invoice_date, due_date) {
        return response;
    }
    let amount_net = match money_decimal_from_f64(
        body.amount_net.unwrap_or(0.0),
        "Company invoice net amount",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let amount_vat = match money_decimal_from_f64(
        body.amount_vat.unwrap_or(0.0),
        "Company invoice VAT amount",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let amount_gross =
        match money_decimal_from_f64(body.amount_gross, "Company invoice gross amount") {
            Ok(value) => value,
            Err(response) => return response,
        };
    let (amount_net, amount_vat, amount_gross) =
        match validate_money_components(amount_net, amount_vat, amount_gross, "Company invoice") {
            Ok(values) => values,
            Err(response) => return response,
        };
    let currency = body
        .currency
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("EUR")
        .to_uppercase();
    if currency.len() != 3
        || !currency
            .chars()
            .all(|character| character.is_ascii_uppercase())
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Company invoice currency must be a three-letter code",
        );
    }
    let notes = body
        .notes
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if notes.is_some_and(|value| value.chars().count() > 10_000) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invoice notes are too long",
        );
    }

    let document_is_valid = match sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1 FROM documents
               WHERE id = $1
                 AND patient_id IS NOT DISTINCT FROM $2::uuid
                 AND order_id IS NULL
                 AND lead_id IS NULL
                 AND appointment_id IS NULL
                 AND is_medical = false
                 AND file_deleted_at IS NULL
           )"#,
    )
    .bind(source_document_id)
    .bind(patient_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, source_document_id = %source_document_id, "validate company invoice source document");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate company invoice document",
            );
        }
    };
    if !document_is_valid {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invoice source document must belong to the same patient context without an order",
        );
    }
    if let Err(response) =
        basket_documents::ensure_document_visible(&state, &auth, source_document_id, deps).await
    {
        return response;
    }

    let mut transaction = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, "begin create company external invoice transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create company invoice",
            );
        }
    };
    match sqlx::query(
        r#"INSERT INTO external_invoices (
               invoice_scope, source_document_id, supplier_name,
               external_invoice_number, invoice_date, due_date,
               amount_net, amount_vat, amount_gross, currency,
               status, paid_by, service_delivered, notes,
               received_at, created_by, provider_id, patient_id
           ) VALUES (
               $13, $1, $2, $3, $4, $5,
               $6, $7, $8, $9,
               $14, 'unpaid', false, $10,
               now(), $11, $12, $15
           )
           RETURNING id"#,
    )
    .bind(source_document_id)
    .bind(supplier_name)
    .bind(external_invoice_number)
    .bind(invoice_date)
    .bind(due_date)
    .bind(amount_net)
    .bind(amount_vat)
    .bind(amount_gross)
    .bind(&currency)
    .bind(notes)
    .bind(auth.user_id)
    .bind(body.provider_id)
    .bind(invoice_scope)
    .bind(status)
    .bind(patient_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(row) => {
            let id = row.try_get::<Uuid, _>("id").unwrap_or_default();
            if let Err(error) = audit::write_in_transaction(
                &mut transaction,
                &audit::domain_event(
                    if patient_id.is_some() {
                        "create_patient_external_invoice"
                    } else {
                        "create_company_external_invoice"
                    },
                    Some(auth.user_id),
                    "external_invoice",
                    Some(id),
                    serde_json::json!({
                        "patient_id": patient_id,
                        "invoice_scope": invoice_scope,
                        "source_document_id": source_document_id,
                        "supplier_name": supplier_name,
                        "provider_id": body.provider_id,
                        "external_invoice_number": external_invoice_number,
                        "amount_gross": amount_gross.to_string(),
                        "currency": currency,
                    }),
                ),
            )
            .await
            {
                tracing::error!(error = %error, external_invoice_id = %id, "audit company external invoice create");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create company invoice",
                );
            }
            if let Err(error) = transaction.commit().await {
                tracing::error!(error = %error, external_invoice_id = %id, "commit company external invoice create");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create company invoice",
                );
            }
            gmed_server_core::realtime::publish_company_finance_event(
                &state,
                Some(auth.user_id),
                "provider_invoice.created",
                "external_invoice",
                id,
                serde_json::json!({
                    "invoice_scope": invoice_scope,
                    "patient_id": patient_id,
                    "supplier_name": supplier_name,
                    "provider_id": body.provider_id,
                    "external_invoice_number": external_invoice_number,
                }),
            )
            .await;
            (StatusCode::CREATED, Json(serde_json::json!({ "id": id }))).into_response()
        }
        Err(error) => {
            if error
                .as_database_error()
                .is_some_and(|database_error| database_error.is_unique_violation())
            {
                return err(
                    StatusCode::CONFLICT,
                    "This invoice has already been imported",
                );
            }
            tracing::error!(error = %error, "create company external invoice");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create company invoice",
            )
        }
    }
}

pub const EXTERNAL_INVOICE_SERVICE_REQUIRED: &str = "external_invoice_service_required";

pub(super) async fn create_external_invoice<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<CreateExternalInvoiceRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEconomics) {
        return e;
    }
    match can_access_order(&state, &auth, order_id, None, &deps).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let external_invoice_number = body.external_invoice_number.trim();
    if external_invoice_number.is_empty() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "External invoice number is required",
        );
    }
    let supplier_name = body
        .supplier_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if supplier_name.is_some_and(|value| value.chars().count() > 500) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "External invoice supplier is too long",
        );
    }
    let status = body.status.as_deref().unwrap_or("expected");
    if !is_valid_external_invoice_status(status) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid external invoice status",
        );
    }
    if !can_decide_external_invoice_payment(auth.role, status) {
        return external_invoice_payment_decision_forbidden();
    }
    if matches!(status, "approved" | "overdue") {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Create the supplier invoice in review, then approve it",
        );
    }
    let paid_by = body
        .paid_by
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(if status == "paid" { "agency" } else { "unpaid" });
    if !is_valid_external_invoice_paid_by(paid_by) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid external invoice payer",
        );
    }
    if !external_invoice_payment_state_is_consistent(status, paid_by) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Paid external invoices require patient or agency as payer",
        );
    }
    if status == "paid" && paid_by == "agency" {
        return err(
            StatusCode::CONFLICT,
            "Create the provider invoice first, then record the company payment",
        );
    }
    let service_delivered = body.service_delivered.unwrap_or(status == "paid");
    if let Err(resp) = validate_provider_doctor_context(&state, body.provider_id, None).await {
        return resp;
    }
    let invoice_date = match parse_optional_invoice_date(body.invoice_date.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let due_date = match parse_optional_order_date(body.due_date.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    if let Err(response) = ensure_due_not_before_invoice_date(invoice_date, due_date) {
        return response;
    }
    let amount_net = match money_decimal_from_f64(
        body.amount_net.unwrap_or(0.0),
        "External invoice net amount",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let amount_vat = match money_decimal_from_f64(
        body.amount_vat.unwrap_or(0.0),
        "External invoice VAT amount",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let amount_gross =
        match money_decimal_from_f64(body.amount_gross, "External invoice gross amount") {
            Ok(value) => value,
            Err(response) => return response,
        };
    let (amount_net, amount_vat, amount_gross) =
        match validate_money_components(amount_net, amount_vat, amount_gross, "External invoice") {
            Ok(values) => values,
            Err(response) => return response,
        };
    let currency = body
        .currency
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("EUR")
        .to_uppercase();
    let notes = body
        .notes
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let patient_id =
        match ensure_order_access(&state, &auth, order_id, "Order not found", &deps).await {
            Ok(Some(value)) => value,
            Ok(None) => return err(StatusCode::UNPROCESSABLE_ENTITY, "patient_required"),
            Err(resp) => return resp,
        };
    let economics_context = match sqlx::query(
        r#"SELECT UPPER(order_row.currency) AS order_currency,
                  service.id AS service_id,
                  service.order_id AS service_order_id,
                  UPPER(service.currency) AS service_currency,
                  service.provider_id AS service_provider_id,
                  EXISTS (
                      SELECT 1 FROM order_leistungen pass_through
                      WHERE pass_through.order_id = order_row.id
                        AND pass_through.is_cost_passthrough
                        AND pass_through.status <> 'cancelled'
                  ) AS has_pass_through
           FROM orders order_row
           LEFT JOIN order_leistungen service ON service.id = $2
           WHERE order_row.id = $1"#,
    )
    .bind(order_id)
    .bind(body.order_leistung_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "validate external invoice economics context");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create external invoice",
            );
        }
    };
    let order_currency = economics_context
        .try_get::<String, _>("order_currency")
        .unwrap_or_else(|_| "EUR".to_string());
    if currency != order_currency {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "External invoice currency must match order currency",
        );
    }
    if body.order_leistung_id.is_some()
        && (economics_context
            .try_get::<Option<Uuid>, _>("service_id")
            .unwrap_or_default()
            .is_none()
            || economics_context
                .try_get::<Option<Uuid>, _>("service_order_id")
                .unwrap_or_default()
                != Some(order_id)
            || economics_context
                .try_get::<Option<String>, _>("service_currency")
                .unwrap_or_default()
                .as_deref()
                != Some(order_currency.as_str())
            || (body.provider_id.is_some()
                && economics_context
                    .try_get::<Option<Uuid>, _>("service_provider_id")
                    .unwrap_or_default()
                    .is_some()
                && economics_context
                    .try_get::<Option<Uuid>, _>("service_provider_id")
                    .unwrap_or_default()
                    != body.provider_id))
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "External invoice service must belong to the same order and currency",
        );
    }
    if body.order_leistung_id.is_none()
        && economics_context
            .try_get::<bool, _>("has_pass_through")
            .unwrap_or(false)
    {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({
                "error": EXTERNAL_INVOICE_SERVICE_REQUIRED,
                "code": EXTERNAL_INVOICE_SERVICE_REQUIRED,
                "field": "order_leistung_id",
                "message": "Choose the order service this supplier invoice belongs to",
            })),
        )
            .into_response();
    }

    if body
        .patient_id
        .is_some_and(|expected| expected != patient_id)
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invoice patient must match the selected order",
        );
    }
    if let Some(document_id) = body.source_document_id {
        let valid = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM documents WHERE id = $1 AND patient_id = $2 AND order_id = $3 AND is_medical = false AND file_deleted_at IS NULL)",
        ).bind(document_id).bind(patient_id).bind(order_id).fetch_one(&state.db).await;
        match valid {
            Ok(true) => {}
            Ok(false) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Invoice source document must belong to the same patient and order",
                );
            }
            Err(_) => {
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate invoice document",
                );
            }
        }
        if let Err(response) =
            basket_documents::ensure_document_visible(&state, &auth, document_id, &deps).await
        {
            return response;
        }
    }
    let mut transaction = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, order_id = %order_id, "begin create external invoice transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create external invoice",
            );
        }
    };
    match sqlx::query(
        r#"INSERT INTO external_invoices (
                order_id, patient_id, provider_id, order_leistung_id,
                external_invoice_number, invoice_date,
                due_date, amount_net, amount_vat, amount_gross, currency, status,
                paid_by, service_delivered, notes,
                received_at, paid_at, created_by, source_document_id, supplier_name
           ) VALUES (
                $1, $2, $3, $4, $5, $6,
                $7, $8, $9, $10, $11, $12, $13, $14, $15,
                CASE WHEN $12 IN ('received', 'approved', 'paid', 'overdue') THEN now() ELSE NULL END,
                CASE WHEN $12 = 'paid' THEN now() ELSE NULL END,
                $16, $17, $18
           )
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(body.provider_id)
    .bind(body.order_leistung_id)
    .bind(external_invoice_number)
    .bind(invoice_date)
    .bind(due_date)
    .bind(amount_net)
    .bind(amount_vat)
    .bind(amount_gross)
    .bind(&currency)
    .bind(status)
    .bind(paid_by)
    .bind(service_delivered)
    .bind(notes)
    .bind(auth.user_id)
    .bind(body.source_document_id)
    .bind(supplier_name)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(row) => {
            let id: Uuid = row.try_get("id").unwrap_or_default();
            match gmed_mod_invoices::invoices::sync_external_invoice_accounting_entries_tx(
                &mut transaction,
                id,
                Some(auth.user_id),
            )
            .await
            {
                Ok(None) => {}
                Ok(Some(available)) => {
                    return gmed_mod_finance_ops::company_financial_accounts::cash_account_insufficient_balance(available);
                }
                Err(error) => {
                    tracing::error!(error = %error, order_id = %order_id, external_invoice_id = %id, "sync external invoice accounting entries on create");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to create external invoice accounting ledger",
                    );
                }
            }
            if let Err(error) = audit::write_in_transaction(
                &mut transaction,
                &audit::domain_event(
                    "create_external_invoice".to_string(),
                    Some(auth.user_id),
                    "order",
                    Some(order_id),
                    serde_json::json!({
                        "external_invoice_id": id,
                        "external_invoice_number": external_invoice_number,
                        "order_leistung_id": body.order_leistung_id,
                        "source_document_id": body.source_document_id,
                        "status": status,
                        "paid_by": paid_by,
                        "service_delivered": service_delivered,
                        "amount_gross": amount_gross.to_string(),
                    }),
                ),
            )
            .await
            {
                tracing::error!(error = %error, order_id = %order_id, external_invoice_id = %id, "audit external invoice create");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create external invoice",
                );
            }
            if let Err(error) = transaction.commit().await {
                if let Some(response) =
                    gmed_mod_finance_ops::company_financial_accounts::cash_account_insufficient_balance_response(
                        &error,
                    )
                {
                    return response;
                }
                tracing::error!(error = %error, order_id = %order_id, external_invoice_id = %id, "commit external invoice create");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create external invoice",
                );
            }
            if status != "paid" && paid_by == "unpaid" {
                create_incoming_invoice_work_center_task(
                    &state.db,
                    order_id,
                    Some(patient_id),
                    body.provider_id,
                    supplier_name,
                    Some(external_invoice_number),
                    &amount_gross.to_string(),
                    &currency,
                    due_date,
                    auth.user_id,
                )
                .await;
            }
            gmed_server_core::realtime::publish_order_event(
                &state,
                Some(auth.user_id),
                "order.external_invoice_created",
                order_id,
                serde_json::json!({
                    "external_invoice_id": id,
                    "external_invoice_number": external_invoice_number,
                    "status": status,
                    "paid_by": paid_by,
                    "service_delivered": service_delivered,
                    "amount_gross": amount_gross.to_string(),
                }),
            )
            .await;
            (StatusCode::CREATED, Json(serde_json::json!({ "id": id }))).into_response()
        }
        Err(error) => {
            if error.as_database_error().is_some_and(|error| error.is_unique_violation()) {
                return err(StatusCode::CONFLICT, "This invoice number or source document has already been imported");
            }
            let database_message = error.to_string();
            if database_message.contains("must match order currency")
                || database_message.contains("must belong to the same order")
                || database_message.contains("must match order service provider")
                || database_message.contains("external_invoices_amount")
                || database_message.contains("Invoice source document must belong")
            {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "External invoice economics data is inconsistent with the selected order service",
                );
            }
            tracing::error!(error = %error, order_id = %order_id, "create external invoice");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create external invoice",
            )
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn create_incoming_invoice_work_center_task(
    db: &sqlx::PgPool,
    order_id: Uuid,
    patient_id: Option<Uuid>,
    provider_id: Option<Uuid>,
    supplier_name: Option<&str>,
    invoice_number: Option<&str>,
    amount_gross: &str,
    currency: &str,
    due_date: Option<chrono::NaiveDate>,
    actor_id: Uuid,
) {
    let assigned_to = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT id
           FROM users
           WHERE is_active = true
             AND role IN ('billing', 'ceo')
           ORDER BY CASE role WHEN 'billing' THEN 0 ELSE 1 END, created_at ASC
           LIMIT 1"#,
    )
    .fetch_optional(db)
    .await
    .ok()
    .flatten()
    .unwrap_or(actor_id);

    let label = match (
        supplier_name.map(str::trim).filter(|s| !s.is_empty()),
        invoice_number.map(str::trim).filter(|s| !s.is_empty()),
    ) {
        (Some(supplier), Some(num)) => format!("{supplier} ({num})"),
        (Some(supplier), None) => supplier.to_string(),
        (None, Some(num)) => num.to_string(),
        (None, None) => "счёт клиники/партнёра".to_string(),
    };
    let title = format!("Входящий счёт: {label}");
    let description =
        format!("Проверить и оплатить входящий счёт на сумму {amount_gross} {currency}.");
    let due_at = due_date.and_then(|d| d.and_hms_opt(12, 0, 0).map(|dt| dt.and_utc()));

    let _ = sqlx::query(
        r#"INSERT INTO tasks (
               title, description, assigned_to, assigned_by, due_date, priority,
               task_scope, task_kind, task_audience, order_id, patient_id, provider_id
           ) VALUES ($1, $2, $3, $4, $5, 'normal', 'general', 'task', 'internal', $6, $7, $8)"#,
    )
    .bind(&title)
    .bind(&description)
    .bind(assigned_to)
    .bind(actor_id)
    .bind(due_at)
    .bind(order_id)
    .bind(patient_id)
    .bind(provider_id)
    .execute(db)
    .await;
}

pub fn external_invoice_guard_response(error: &sqlx::Error) -> Option<axum::response::Response> {
    let database_message = error.to_string();
    if database_message.contains("reverse active patient-invoice allocations before cancelling") {
        return Some(external_invoice_allocations_block_cancellation());
    }
    if database_message.contains("locked by active allocations")
        || database_message.contains("cannot be lower than active allocations")
        || database_message.contains("cancelled external invoices cannot be reactivated")
    {
        return Some(err(
            StatusCode::CONFLICT,
            "Reverse or reassign active patient-invoice allocations first",
        ));
    }
    if database_message.contains("locked by provider payments")
        || database_message.contains("locked once paid or settled")
        || database_message.contains("reverse provider payments before")
        || database_message.contains("record the full provider payment")
    {
        return Some(err(
            StatusCode::CONFLICT,
            "Reverse the company payments of this invoice first",
        ));
    }
    if database_message.contains("posted concierge expense")
        || database_message.contains("reverse the concierge expense review")
    {
        return Some(err(
            StatusCode::CONFLICT,
            "This invoice comes from a posted concierge receipt; reverse the receipt review first",
        ));
    }
    if database_message.contains("must match order currency")
        || database_message.contains("must belong to the same order")
        || database_message.contains("must match order service provider")
        || database_message.contains("external_invoices_amount")
    {
        return Some(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "External invoice economics data is inconsistent with the selected order service",
        ));
    }
    None
}

pub(super) async fn resolve_external_invoice_notification_recipients(
    state: &AppState,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let billing_users = sqlx::query_scalar(
        r#"SELECT id
           FROM users
           WHERE is_active = true
             AND role = 'billing'
           ORDER BY created_at"#,
    )
    .fetch_all(&state.db)
    .await?;

    if !billing_users.is_empty() {
        return Ok(billing_users);
    }

    let fallback = sqlx::query_scalar(
        r#"SELECT id
           FROM users
           WHERE is_active = true
             AND role IN ('ceo', 'ceo_assistant')
           ORDER BY CASE role
               WHEN 'ceo' THEN 0
               ELSE 1
           END,
           created_at
           LIMIT 1"#,
    )
    .fetch_optional(&state.db)
    .await?;

    Ok(fallback.into_iter().collect())
}

pub async fn run_external_invoice_deadline_scheduler_once(
    state: &AppState,
) -> Result<ExternalInvoiceDeadlineRunSummary, sqlx::Error> {
    let today = gmed_doc_engine::app_time::today();
    let mut summary = ExternalInvoiceDeadlineRunSummary::default();
    let recipients = resolve_external_invoice_notification_recipients(state).await?;

    let candidates = sqlx::query(
        r#"SELECT ei.id, ei.order_id, ei.patient_id, ei.external_invoice_number, ei.due_date,
                  ei.amount_gross, ei.currency, o.order_number,
                  COALESCE(provider.name, ei.supplier_name) AS supplier_name
           FROM external_invoices ei
           -- Company invoices carry no order; they are tracked in company finance.
           LEFT JOIN orders o ON o.id = ei.order_id
           LEFT JOIN providers provider ON provider.id = ei.provider_id
           WHERE ei.due_date IS NOT NULL
             AND ei.due_date < $1
             AND ei.status = 'approved'
           ORDER BY ei.due_date, ei.created_at"#,
    )
    .bind(today)
    .fetch_all(&state.db)
    .await?;

    for row in candidates {
        let external_invoice_id: Uuid = row.try_get("id").unwrap_or_default();
        let order_id: Option<Uuid> = row.try_get("order_id").unwrap_or_default();
        let patient_id: Option<Uuid> = row.try_get("patient_id").unwrap_or_default();
        let external_invoice_number: String =
            row.try_get("external_invoice_number").unwrap_or_default();
        let (entity_type, entity_id) = match order_id {
            Some(order_id) => ("order", order_id),
            None => ("external_invoice", external_invoice_id),
        };
        let due_date: chrono::NaiveDate = row.try_get("due_date").unwrap_or(today);
        let amount_gross: rust_decimal::Decimal = row
            .try_get("amount_gross")
            .unwrap_or(rust_decimal::Decimal::ZERO);
        let currency: String = row
            .try_get("currency")
            .unwrap_or_else(|_| "EUR".to_string());
        let subject = row
            .try_get::<Option<String>, _>("order_number")
            .unwrap_or_default()
            .or(row.try_get("supplier_name").unwrap_or_default())
            .unwrap_or_else(|| external_invoice_number.clone());

        let mut transaction = state.db.begin().await?;
        let result = sqlx::query(
            r#"UPDATE external_invoices
               SET status = 'overdue'
               WHERE id = $1
                 AND status = 'approved'"#,
        )
        .bind(external_invoice_id)
        .execute(&mut *transaction)
        .await?;

        if result.rows_affected() == 0 {
            continue;
        }
        audit::write_in_transaction(
            &mut transaction,
            &audit::domain_event(
                "auto_mark_external_invoice_overdue".to_string(),
                None,
                entity_type,
                Some(entity_id),
                serde_json::json!({
                    "external_invoice_id": external_invoice_id,
                    "external_invoice_number": external_invoice_number,
                    "patient_id": patient_id,
                    "due_date": due_date.to_string(),
                    "previous_status": "approved",
                    "status": "overdue",
                }),
            ),
        )
        .await?;
        transaction.commit().await?;

        summary.overdue_marked += result.rows_affected();

        for recipient_id in &recipients {
            let notification_row = sqlx::query(
                r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
                   VALUES ($1, $2, $3, $4, $5, $6)
                   RETURNING id, user_id"#,
            )
            .bind(recipient_id)
            .bind("external_invoice_overdue")
            .bind(format!("External invoice overdue for {subject}"))
            .bind(format!(
                "External invoice {} became overdue on {} ({} {}).",
                external_invoice_number,
                due_date,
                amount_gross,
                currency
            ))
            .bind(entity_type)
            .bind(entity_id)
            .fetch_one(&state.db)
            .await?;
            let notification_id: Uuid = notification_row.try_get("id").unwrap_or_default();
            let user_id: Uuid = notification_row.try_get("user_id").unwrap_or_default();
            if !notification_id.is_nil() && !user_id.is_nil() {
                gmed_server_core::realtime::publish_notification_event(
                    state,
                    user_id,
                    "notification.created",
                    Some(notification_id),
                    serde_json::json!({
                        "entity_type": entity_type,
                        "entity_id": entity_id,
                    }),
                )
                .await;
            }
            summary.notifications_created += 1;
        }

        let Some(order_id) = order_id else {
            continue;
        };
        gmed_server_core::realtime::publish_order_event(
            state,
            None,
            "order.external_invoice_overdue",
            order_id,
            serde_json::json!({
                "external_invoice_id": external_invoice_id,
                "external_invoice_number": external_invoice_number,
                "patient_id": patient_id,
                "due_date": due_date.to_string(),
            }),
        )
        .await;
    }

    Ok(summary)
}

pub fn spawn_external_invoice_deadline_scheduler(state: AppState) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(
            EXTERNAL_INVOICE_CHECK_INTERVAL_SECS,
        ));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        interval.tick().await;

        loop {
            interval.tick().await;
            match run_external_invoice_deadline_scheduler_once(&state).await {
                Ok(summary) => {
                    if summary.overdue_marked > 0 || summary.notifications_created > 0 {
                        tracing::info!(
                            overdue_marked = summary.overdue_marked,
                            notifications_created = summary.notifications_created,
                            "External invoice deadline scheduler applied updates"
                        );
                    }
                }
                Err(error) => {
                    tracing::error!(error = %error, "External invoice deadline scheduler failed");
                }
            }
        }
    });
}
