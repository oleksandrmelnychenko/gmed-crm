use super::*;

#[derive(Default)]
struct SettlementFilter {
    order_id: Option<Uuid>,
    patient_id: Option<Uuid>,
    status: Option<String>,
}

async fn load_settlement_payloads(
    state: &AppState,
    filter: SettlementFilter,
) -> Result<Vec<(Uuid, Value)>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT settlement.id, settlement.order_id, settlement.patient_id, settlement.contract_id,
                  settlement.terminated_at, settlement.currency, settlement.status,
                  settlement.accrued_net, settlement.accrued_gross, settlement.invoiced_gross,
                  settlement.paid_gross, settlement.balance_gross, settlement.uninvoiced_gross,
                  settlement.to_credit_gross,
                  settlement.lines, settlement.final_invoice_id, settlement.settled_at,
                  settlement.settlement_note, settlement.settlement_forced,
                  settlement.settled_balance_gross, settlement.created_at,
                  patient_order.order_number, patient_order.status AS order_status,
                  patient.patient_id AS patient_pid,
                  CONCAT_WS(' ', patient.first_name, patient.last_name) AS patient_name,
                  contract.contract_number,
                  settler.name AS settled_by_name,
                  creator.name AS created_by_name,
                  final_invoice.invoice_number AS final_invoice_number,
                  final_invoice.status AS final_invoice_status,
                  final_invoice.total_gross AS final_invoice_total_gross
           FROM order_termination_settlements settlement
           JOIN orders patient_order ON patient_order.id = settlement.order_id
           JOIN patients patient ON patient.id = settlement.patient_id
           LEFT JOIN framework_contracts contract ON contract.id = settlement.contract_id
           LEFT JOIN users settler ON settler.id = settlement.settled_by
           LEFT JOIN users creator ON creator.id = settlement.created_by
           LEFT JOIN invoices final_invoice ON final_invoice.id = settlement.final_invoice_id
           WHERE ($1::uuid IS NULL OR settlement.order_id = $1)
             AND ($2::uuid IS NULL OR settlement.patient_id = $2)
             AND ($3::text IS NULL OR settlement.status = $3)
           ORDER BY settlement.terminated_at DESC, settlement.id DESC
           LIMIT 500"#,
    )
    .bind(filter.order_id)
    .bind(filter.patient_id)
    .bind(filter.status)
    .fetch_all(&state.db)
    .await?;

    let mut connection = state.db.acquire().await?;
    let mut payloads = Vec::with_capacity(rows.len());
    for row in rows {
        let order_id = row.try_get::<Uuid, _>("order_id")?;
        let patient_id = row.try_get::<Uuid, _>("patient_id")?;
        let current = compute_order_settlement(&mut connection, order_id).await?;
        let decimal = |column: &str| {
            decimal_to_string(row.try_get::<Decimal, _>(column).unwrap_or(Decimal::ZERO))
        };
        let final_invoice_id = row
            .try_get::<Option<Uuid>, _>("final_invoice_id")
            .unwrap_or_default();
        let status = row.try_get::<String, _>("status").unwrap_or_default();
        let (current_json, can_settle) = match current.as_ref() {
            Some(current) => {
                let mut amounts = current.amounts_json();
                amounts["warnings"] = json!(current.warnings);
                (amounts, status == "open" && current.is_balanced())
            }
            None => (Value::Null, false),
        };
        payloads.push((
            patient_id,
            json!({
                "id": row.try_get::<Uuid, _>("id")?,
                "order_id": order_id,
                "order_number": row.try_get::<String, _>("order_number").unwrap_or_default(),
                "order_status": row.try_get::<String, _>("order_status").unwrap_or_default(),
                "patient_id": patient_id,
                "patient_pid": row.try_get::<String, _>("patient_pid").unwrap_or_default(),
                "patient_name": row.try_get::<String, _>("patient_name").unwrap_or_default(),
                "contract_id": row.try_get::<Uuid, _>("contract_id").ok(),
                "contract_number": row.try_get::<Option<String>, _>("contract_number").unwrap_or_default(),
                "terminated_at": row.try_get::<DateTime<Utc>, _>("terminated_at").ok().map(|value| value.to_rfc3339()),
                "currency": row.try_get::<String, _>("currency").unwrap_or_default(),
                "status": status,
                "snapshot": {
                    "accrued_net": decimal("accrued_net"),
                    "accrued_gross": decimal("accrued_gross"),
                    "invoiced_gross": decimal("invoiced_gross"),
                    "paid_gross": decimal("paid_gross"),
                    "balance_gross": decimal("balance_gross"),
                    "uninvoiced_gross": decimal("uninvoiced_gross"),
                    "to_credit_gross": decimal("to_credit_gross"),
                },
                "current": current_json,
                "can_settle": can_settle,
                "lines": row.try_get::<Value, _>("lines").unwrap_or_else(|_| json!([])),
                "final_invoice": final_invoice_id.map(|id| json!({
                    "id": id,
                    "invoice_number": row.try_get::<Option<String>, _>("final_invoice_number").unwrap_or_default(),
                    "status": row.try_get::<Option<String>, _>("final_invoice_status").unwrap_or_default(),
                    "total_gross": row.try_get::<Option<Decimal>, _>("final_invoice_total_gross").unwrap_or_default().map(decimal_to_string),
                })),
                "settled_at": row.try_get::<Option<DateTime<Utc>>, _>("settled_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                "settled_by_name": row.try_get::<Option<String>, _>("settled_by_name").unwrap_or_default(),
                "settlement_note": row.try_get::<Option<String>, _>("settlement_note").unwrap_or_default(),
                "settlement_forced": row.try_get::<bool, _>("settlement_forced").unwrap_or(false),
                "settled_balance_gross": row.try_get::<Option<Decimal>, _>("settled_balance_gross").unwrap_or_default().map(decimal_to_string),
                "created_at": row.try_get::<DateTime<Utc>, _>("created_at").ok().map(|value| value.to_rfc3339()),
                "created_by_name": row.try_get::<Option<String>, _>("created_by_name").unwrap_or_default(),
            }),
        ));
    }
    Ok(payloads)
}

pub(super) async fn load_order_settlement_payload(
    state: &AppState,
    order_id: Uuid,
) -> Result<Option<Value>, axum::response::Response> {
    load_settlement_payloads(
        state,
        SettlementFilter {
            order_id: Some(order_id),
            ..SettlementFilter::default()
        },
    )
    .await
    .map(|mut payloads| payloads.pop().map(|(_, payload)| payload))
    .map_err(|error| {
        tracing::error!(%error, %order_id, "load termination settlement");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load termination settlement",
        )
    })
}

pub(super) async fn load_settlement_patient(
    state: &AppState,
    order_id: Uuid,
) -> Result<Uuid, axum::response::Response> {
    match sqlx::query_scalar::<_, Uuid>(
        "SELECT patient_id FROM order_termination_settlements WHERE order_id = $1",
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(patient_id)) => Ok(patient_id),
        Ok(None) => Err(err(
            StatusCode::NOT_FOUND,
            "Order has no termination settlement",
        )),
        Err(error) => {
            tracing::error!(%error, %order_id, "load termination settlement patient");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load termination settlement",
            ))
        }
    }
}

pub(super) async fn get_order_termination_settlement<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if !auth.role.can(Capability::InvoicesView) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let patient_id = match load_settlement_patient(&state, order_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if let Err(response) = ensure_patient_access(&state, &auth, patient_id, &deps).await {
        return response;
    }
    match load_order_settlement_payload(&state, order_id).await {
        Ok(Some(payload)) => Json(payload).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Order has no termination settlement"),
        Err(response) => response,
    }
}

pub(super) async fn list_patient_termination_settlements<D: InvoicesDeps>(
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
    match load_settlement_payloads(
        &state,
        SettlementFilter {
            patient_id: Some(patient_id),
            ..SettlementFilter::default()
        },
    )
    .await
    {
        Ok(payloads) => Json(
            payloads
                .into_iter()
                .map(|(_, payload)| payload)
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(error) => {
            tracing::error!(%error, %patient_id, "list patient termination settlements");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load termination settlements",
            )
        }
    }
}

#[derive(Deserialize)]
pub(super) struct ListTerminationSettlementsQuery {
    status: Option<String>,
}

pub(super) async fn list_termination_settlements<D: InvoicesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListTerminationSettlementsQuery>,
    deps: D,
) -> axum::response::Response {
    if !can_read_invoices(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let status = match query.status.as_deref().map(str::trim) {
        None | Some("") | Some("open") => Some("open".to_string()),
        Some("settled") => Some("settled".to_string()),
        Some("all") => None,
        Some(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "status must be open, settled or all",
            );
        }
    };
    let payloads = match load_settlement_payloads(
        &state,
        SettlementFilter {
            status,
            ..SettlementFilter::default()
        },
    )
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(%error, "list termination settlements");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load termination settlements",
            );
        }
    };
    let mut visible = Vec::with_capacity(payloads.len());
    for (patient_id, payload) in payloads {
        match can_access_patient(&state, &auth, patient_id, &deps).await {
            Ok(true) => visible.push(payload),
            Ok(false) => {}
            Err(response) => return response,
        }
    }
    Json(visible).into_response()
}
