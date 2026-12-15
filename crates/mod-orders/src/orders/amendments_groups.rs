use super::*;

#[derive(Deserialize)]
pub(super) struct CreateOrderAmendmentRequest {
    pub(super) delta_amount: String,
    pub(super) agreed_note: String,
    pub(super) currency: Option<String>,
    pub(super) vat_treatment: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct DecideOrderAmendmentRequest {
    pub(super) decision: String,
    pub(super) note: Option<String>,
    pub(super) vat_treatment: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct BillOrderAmendmentRequest {
    pub(super) vat_treatment: Option<String>,
}

pub(super) const ORDER_AMENDMENT_SELECT: &str =
    "SELECT a.id, a.order_id, a.delta_amount, a.currency, a.agreed_note, a.status,
            a.requested_by, a.decided_by, a.decided_at, a.decision_note, a.created_at,
            a.vat_treatment, a.vat_rate, a.is_cost_passthrough,
            line.id AS order_leistung_id, line.status AS order_leistung_status
     FROM order_amendments a
     LEFT JOIN order_leistungen line ON line.source_order_amendment_id = a.id";

pub(super) const ORDER_AMENDMENT_VAT_TREATMENTS: [&str; 4] = [
    "standard_vat",
    "termin_fee_0",
    "vat_exempt_0",
    "cost_passthrough",
];

pub(super) fn normalize_amendment_vat_treatment(
    value: Option<&str>,
) -> Result<Option<&'static str>, axum::response::Response> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    ORDER_AMENDMENT_VAT_TREATMENTS
        .into_iter()
        .find(|treatment| *treatment == value)
        .map(Some)
        .ok_or_else(|| err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid vat_treatment"))
}

pub(super) struct AmendmentVat {
    pub(super) treatment: &'static str,
    pub(super) vat_rate: rust_decimal::Decimal,
    pub(super) is_cost_passthrough: bool,
    pub(super) tax_profile_id: Option<Uuid>,
}

pub(super) async fn resolve_amendment_vat(
    conn: &mut sqlx::PgConnection,
    treatment: &'static str,
) -> Result<AmendmentVat, sqlx::Error> {
    if treatment == "cost_passthrough" {
        let profile = line_tax::pass_through_profile(&mut *conn).await?;
        return Ok(AmendmentVat {
            treatment,
            vat_rate: rust_decimal::Decimal::ZERO,
            is_cost_passthrough: true,
            tax_profile_id: profile.map(|profile| profile.id),
        });
    }
    let profile = sqlx::query(
        r#"SELECT id, vat_rate
           FROM tax_profiles
           WHERE profile_key = $1
             AND is_active
             AND valid_from <= CURRENT_DATE
             AND (valid_to IS NULL OR valid_to >= CURRENT_DATE)
           LIMIT 1"#,
    )
    .bind(treatment)
    .fetch_optional(&mut *conn)
    .await?;
    let fallback_rate = if treatment == "standard_vat" {
        rust_decimal::Decimal::new(19, 0)
    } else {
        rust_decimal::Decimal::ZERO
    };
    Ok(match profile {
        Some(row) => AmendmentVat {
            treatment,
            vat_rate: row
                .try_get::<rust_decimal::Decimal, _>("vat_rate")
                .unwrap_or(fallback_rate)
                .round_commercial(2),
            is_cost_passthrough: false,
            tax_profile_id: row.try_get::<Uuid, _>("id").ok(),
        },
        None => AmendmentVat {
            treatment,
            vat_rate: fallback_rate,
            is_cost_passthrough: false,
            tax_profile_id: None,
        },
    })
}

pub(super) fn stored_amendment_vat(row: &sqlx::postgres::PgRow) -> Option<AmendmentVat> {
    let treatment = row
        .try_get::<Option<String>, _>("vat_treatment")
        .ok()
        .flatten()?;
    let treatment = ORDER_AMENDMENT_VAT_TREATMENTS
        .into_iter()
        .find(|known| *known == treatment)?;
    Some(AmendmentVat {
        treatment,
        vat_rate: row
            .try_get::<Option<rust_decimal::Decimal>, _>("vat_rate")
            .ok()
            .flatten()
            .unwrap_or(rust_decimal::Decimal::ZERO),
        is_cost_passthrough: row
            .try_get::<bool, _>("is_cost_passthrough")
            .unwrap_or(false),
        tax_profile_id: row
            .try_get::<Option<Uuid>, _>("tax_profile_id")
            .ok()
            .flatten(),
    })
}

pub(super) fn order_amendment_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    let status = row.try_get::<String, _>("status").unwrap_or_default();
    let delta = row
        .try_get::<rust_decimal::Decimal, _>("delta_amount")
        .unwrap_or_default();
    let order_leistung_id = row
        .try_get::<Option<Uuid>, _>("order_leistung_id")
        .unwrap_or_default();
    serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
        "order_id": row.try_get::<Uuid, _>("order_id").unwrap_or_else(|_| Uuid::nil()),
        "delta_amount": delta.to_string(),
        "currency": row.try_get::<String, _>("currency").unwrap_or_default(),
        "agreed_note": row.try_get::<String, _>("agreed_note").unwrap_or_default(),
        "status": status,
        "requested_by": row.try_get::<Uuid, _>("requested_by").unwrap_or_else(|_| Uuid::nil()),
        "decided_by": row.try_get::<Option<Uuid>, _>("decided_by").unwrap_or_default(),
        "decided_at": row
            .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("decided_at")
            .unwrap_or_default()
            .map(|value| value.to_rfc3339()),
        "decision_note": row.try_get::<Option<String>, _>("decision_note").unwrap_or_default(),
        "created_at": row
            .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
            .ok()
            .map(|value| value.to_rfc3339()),
        "vat_treatment": row.try_get::<Option<String>, _>("vat_treatment").unwrap_or_default(),
        "vat_rate": row
            .try_get::<Option<rust_decimal::Decimal>, _>("vat_rate")
            .unwrap_or_default()
            .map(|value| value.normalize().to_string()),
        "is_cost_passthrough": row.try_get::<bool, _>("is_cost_passthrough").unwrap_or(false),
        "order_leistung_id": order_leistung_id,
        "order_leistung_status": row.try_get::<Option<String>, _>("order_leistung_status").unwrap_or_default(),
        "billable": status == "approved"
            && order_leistung_id.is_none()
            && delta > rust_decimal::Decimal::ZERO,
    })
}

pub(super) async fn load_order_amendment_json(
    state: &AppState,
    amendment_id: Uuid,
) -> serde_json::Value {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "{ORDER_AMENDMENT_SELECT} WHERE a.id = $1"
    )))
    .bind(amendment_id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten()
    .map(|row| order_amendment_json(&row))
    .unwrap_or(serde_json::Value::Null)
}

pub(super) async fn load_order_total_estimated(state: &AppState, order_id: Uuid) -> Option<String> {
    sqlx::query_scalar::<_, Option<rust_decimal::Decimal>>(
        "SELECT COALESCE(order_service_total_gross(id), total_estimated) FROM orders WHERE id = $1",
    )
    .bind(order_id)
    .fetch_one(&state.db)
    .await
    .ok()
    .flatten()
    .map(money::money_string)
}

pub async fn sync_order_total_estimated(
    conn: &mut sqlx::PgConnection,
    order_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"UPDATE orders
           SET total_estimated = COALESCE(order_service_total_gross(id), total_estimated),
               updated_at = now()
           WHERE id = $1
             AND total_estimated IS DISTINCT FROM COALESCE(order_service_total_gross(id), total_estimated)"#,
    )
    .bind(order_id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

pub(super) async fn lock_order_for_amendment(
    conn: &mut sqlx::PgConnection,
    order_id: Uuid,
) -> Result<Result<(Uuid, String), &'static str>, sqlx::Error> {
    let Some(row) = sqlx::query(
        r#"SELECT o.status, o.intake_state, UPPER(o.currency) AS currency,
                  COALESCE(o.patient_id, l.converted_patient_id) AS patient_id
           FROM orders o
           LEFT JOIN leads l ON l.id = o.source_lead_id
           WHERE o.id = $1
           FOR UPDATE OF o"#,
    )
    .bind(order_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(Err("Order not found"));
    };
    let status = row.try_get::<String, _>("status").unwrap_or_default();
    if matches!(status.as_str(), "cancelled" | "completed") {
        return Ok(Err(
            "Amount amendments are closed for a cancelled or completed order",
        ));
    }
    if row.try_get::<String, _>("intake_state").unwrap_or_default() == "draft" {
        return Ok(Err(
            "Complete the order preparation before amending the order amount",
        ));
    }
    let Some(patient_id) = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default()
    else {
        return Ok(Err(
            "Order must be linked to a patient before an amendment is billed",
        ));
    };
    Ok(Ok((
        patient_id,
        row.try_get::<String, _>("currency")
            .unwrap_or_else(|_| "EUR".to_string()),
    )))
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn insert_amendment_billing_line(
    conn: &mut sqlx::PgConnection,
    order_id: Uuid,
    patient_id: Uuid,
    amendment_id: Uuid,
    approver_id: Uuid,
    delta: rust_decimal::Decimal,
    currency: &str,
    agreed_note: &str,
    vat: &AmendmentVat,
    note: &str,
) -> Result<Uuid, sqlx::Error> {
    let unit_price = money::net_for_gross(delta, vat.vat_rate);
    let agreed: String = agreed_note.trim().chars().take(300).collect();
    let description = format!("Anpassung: {agreed}");
    sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO order_leistungen (
                order_id, patient_id, description, quantity, unit_price, currency, vat_rate,
                is_cost_passthrough, status, delivered_at, approved_by, approved_at, notes,
                tax_profile_id, vat_source, source_order_amendment_id
           ) VALUES (
                $1, $2, $3, 1, $4, $5, $6,
                $7, 'approved', now(), $8, now(), $9,
                $10, $11, $12
           )
           RETURNING id"#,
    )
    .bind(order_id)
    .bind(patient_id)
    .bind(description)
    .bind(unit_price)
    .bind(currency)
    .bind(vat.vat_rate)
    .bind(vat.is_cost_passthrough)
    .bind(approver_id)
    .bind(note)
    .bind(vat.tax_profile_id)
    .bind(if vat.tax_profile_id.is_some() {
        "tax_profile"
    } else {
        "manual"
    })
    .bind(amendment_id)
    .fetch_one(&mut *conn)
    .await
}

pub(super) async fn list_order_amendments<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersView) {
        return e;
    }
    if let Err(e) = require_full_order_read(&auth) {
        return e;
    }
    if let Err(resp) = ensure_order_access(&state, &auth, order_id, "Order not found", &deps).await
    {
        return resp;
    }
    match sqlx::query(sqlx::AssertSqlSafe(format!(
        "{ORDER_AMENDMENT_SELECT} WHERE a.order_id = $1 ORDER BY a.created_at DESC"
    )))
    .bind(order_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(rows.iter().map(order_amendment_json).collect::<Vec<_>>()).into_response(),
        Err(e) => {
            tracing::error!(error = %e, "list order amendments");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to list amendments",
            )
        }
    }
}

pub(super) async fn create_order_amendment<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<CreateOrderAmendmentRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEconomics) {
        return e;
    }

    let Ok(delta) = body.delta_amount.trim().parse::<rust_decimal::Decimal>() else {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid delta_amount");
    };
    if delta == rust_decimal::Decimal::ZERO {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "delta_amount must be non-zero",
        );
    }
    if delta < rust_decimal::Decimal::ZERO {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "An amendment raises the order amount; reduce or cancel the service line, or credit the invoice instead",
        );
    }
    if delta.round_cents() != delta {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "delta_amount must have at most two decimal places",
        );
    }
    let agreed_note = body.agreed_note.trim();
    if agreed_note.is_empty() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "agreed_note is required (what was agreed with the patient)",
        );
    }
    let treatment = match normalize_amendment_vat_treatment(body.vat_treatment.as_deref()) {
        Ok(Some(value)) => value,
        Ok(None) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "vat_treatment is required (how the amended amount is taxed)",
            );
        }
        Err(resp) => return resp,
    };

    if let Err(resp) = ensure_order_access(&state, &auth, order_id, "Order not found", &deps).await
    {
        return resp;
    }

    let failed = |e: sqlx::Error| {
        tracing::error!(error = %e, %order_id, "create order amendment");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create amendment",
        )
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => return failed(e),
    };
    let order_currency = match lock_order_for_amendment(&mut tx, order_id).await {
        Ok(Ok((_, currency))) => currency,
        Ok(Err("Order not found")) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Ok(Err(message)) => return err(StatusCode::CONFLICT, message),
        Err(e) => return failed(e),
    };
    let currency = body
        .currency
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_uppercase)
        .unwrap_or_else(|| order_currency.clone());
    if currency != order_currency {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Amendment currency must match the order currency",
        );
    }
    let vat = match resolve_amendment_vat(&mut tx, treatment).await {
        Ok(value) => value,
        Err(e) => return failed(e),
    };

    let amendment_id = match sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO order_amendments (
             order_id, delta_amount, currency, agreed_note, requested_by,
             vat_treatment, vat_rate, is_cost_passthrough, tax_profile_id
         )
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING id",
    )
    .bind(order_id)
    .bind(delta)
    .bind(&currency)
    .bind(agreed_note)
    .bind(auth.user_id)
    .bind(vat.treatment)
    .bind(vat.vat_rate)
    .bind(vat.is_cost_passthrough)
    .bind(vat.tax_profile_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(id) => id,
        Err(e) => return failed(e),
    };
    if let Err(e) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "create_order_amendment",
            Some(auth.user_id),
            "order",
            Some(order_id),
            serde_json::json!({
                "amendment_id": amendment_id,
                "status": "pending",
                "delta_amount": delta.to_string(),
                "currency": currency,
                "vat_treatment": vat.treatment,
                "vat_rate": vat.vat_rate.normalize().to_string(),
            }),
        ),
    )
    .await
    {
        return failed(e);
    }
    if let Err(e) = tx.commit().await {
        return failed(e);
    }

    (
        StatusCode::CREATED,
        Json(load_order_amendment_json(&state, amendment_id).await),
    )
        .into_response()
}

pub(super) async fn decide_order_amendment<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, amendment_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<DecideOrderAmendmentRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEconomics) {
        return e;
    }

    let decision = match body.decision.trim() {
        "approve" => "approved",
        "reject" => "rejected",
        _ => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "decision must be 'approve' or 'reject'",
            );
        }
    };
    let requested_treatment = match normalize_amendment_vat_treatment(body.vat_treatment.as_deref())
    {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    if let Err(resp) = ensure_order_access(&state, &auth, order_id, "Order not found", &deps).await
    {
        return resp;
    }

    let failed = |e: sqlx::Error| {
        tracing::error!(error = %e, %order_id, %amendment_id, "decide order amendment");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => return failed(e),
    };

    let order_lock = if decision == "approved" {
        match lock_order_for_amendment(&mut tx, order_id).await {
            Ok(value) => Some(value),
            Err(e) => return failed(e),
        }
    } else {
        None
    };

    let existing = match sqlx::query(
        "SELECT status, delta_amount, requested_by, currency, agreed_note,
                vat_treatment, vat_rate, is_cost_passthrough, tax_profile_id
         FROM order_amendments WHERE id = $1 AND order_id = $2 FOR UPDATE",
    )
    .bind(amendment_id)
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Amendment not found"),
        Err(e) => return failed(e),
    };

    let status: String = existing.try_get("status").unwrap_or_default();
    if status != "pending" {
        return err(StatusCode::CONFLICT, "Amendment has already been decided");
    }
    let requested_by: Uuid = existing
        .try_get("requested_by")
        .unwrap_or_else(|_| Uuid::nil());
    if decision == "approved" && requested_by == auth.user_id {
        return err(
            StatusCode::FORBIDDEN,
            "An amendment must be approved by someone other than its requester",
        );
    }
    let delta: rust_decimal::Decimal = existing.try_get("delta_amount").unwrap_or_default();

    let mut billing_line: Option<(Uuid, AmendmentVat)> = None;
    if decision == "approved" {
        let (patient_id, order_currency) = match order_lock {
            Some(Ok(value)) => value,
            Some(Err("Order not found")) => {
                return err(StatusCode::NOT_FOUND, "Order not found");
            }
            Some(Err(message)) => return err(StatusCode::CONFLICT, message),
            None => return failed(sqlx::Error::RowNotFound),
        };
        if delta <= rust_decimal::Decimal::ZERO {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "An amendment raises the order amount; reduce or cancel the service line, or credit the invoice instead",
            );
        }
        let currency = existing
            .try_get::<String, _>("currency")
            .unwrap_or_default()
            .to_uppercase();
        if currency != order_currency {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Amendment currency must match the order currency",
            );
        }
        let vat = match stored_amendment_vat(&existing) {
            Some(value) => value,
            None => {
                let Some(treatment) = requested_treatment else {
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "vat_treatment is required (how the amended amount is taxed)",
                    );
                };
                let vat = match resolve_amendment_vat(&mut tx, treatment).await {
                    Ok(value) => value,
                    Err(e) => return failed(e),
                };
                if let Err(e) = sqlx::query(
                    "UPDATE order_amendments
                     SET vat_treatment = $2, vat_rate = $3, is_cost_passthrough = $4, tax_profile_id = $5
                     WHERE id = $1",
                )
                .bind(amendment_id)
                .bind(vat.treatment)
                .bind(vat.vat_rate)
                .bind(vat.is_cost_passthrough)
                .bind(vat.tax_profile_id)
                .execute(&mut *tx)
                .await
                {
                    return failed(e);
                }
                vat
            }
        };
        let agreed_note: String = existing.try_get("agreed_note").unwrap_or_default();
        let line_id = match insert_amendment_billing_line(
            &mut tx,
            order_id,
            patient_id,
            amendment_id,
            auth.user_id,
            delta,
            &currency,
            &agreed_note,
            &vat,
            "Genehmigte Betragsänderung",
        )
        .await
        {
            Ok(id) => id,
            Err(e) => return failed(e),
        };
        billing_line = Some((line_id, vat));
    }

    let decision_result = match sqlx::query(
        "UPDATE order_amendments
         SET status = $3, decided_by = $4, decided_at = now(), decision_note = $5
         WHERE id = $1 AND order_id = $2 AND status = 'pending'",
    )
    .bind(amendment_id)
    .bind(order_id)
    .bind(decision)
    .bind(auth.user_id)
    .bind(
        body.note
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty()),
    )
    .execute(&mut *tx)
    .await
    {
        Ok(result) => result,
        Err(e) => return failed(e),
    };
    if decision_result.rows_affected() != 1 {
        return err(StatusCode::CONFLICT, "Amendment has already been decided");
    }

    if billing_line.is_some()
        && let Err(e) = sync_order_total_estimated(&mut tx, order_id).await
    {
        return failed(e);
    }

    if let Err(e) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "decide_order_amendment",
            Some(auth.user_id),
            "order",
            Some(order_id),
            serde_json::json!({
                "amendment_id": amendment_id,
                "decision": decision,
                "previous_status": status,
                "delta_amount": delta.to_string(),
                "order_leistung_id": billing_line.as_ref().map(|(id, _)| *id),
                "vat_treatment": billing_line.as_ref().map(|(_, vat)| vat.treatment),
                "vat_rate": billing_line
                    .as_ref()
                    .map(|(_, vat)| vat.vat_rate.normalize().to_string()),
            }),
        ),
    )
    .await
    {
        return failed(e);
    }
    if let Err(e) = tx.commit().await {
        return failed(e);
    }

    if let Some((line_id, _)) = billing_line.as_ref() {
        gmed_server_core::realtime::publish_order_event(
            &state,
            Some(auth.user_id),
            "order.leistung_added",
            order_id,
            serde_json::json!({ "leistung_id": line_id, "amendment_id": amendment_id }),
        )
        .await;
    }

    Json(serde_json::json!({
        "amendment": load_order_amendment_json(&state, amendment_id).await,
        "order_total_estimated": load_order_total_estimated(&state, order_id).await,
        "order_leistung_id": billing_line.as_ref().map(|(id, _)| *id),
    }))
    .into_response()
}

pub(super) async fn bill_order_amendment<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((order_id, amendment_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<BillOrderAmendmentRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEconomics) {
        return e;
    }
    let requested_treatment = match normalize_amendment_vat_treatment(body.vat_treatment.as_deref())
    {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    if let Err(resp) = ensure_order_access(&state, &auth, order_id, "Order not found", &deps).await
    {
        return resp;
    }

    let failed = |e: sqlx::Error| {
        tracing::error!(error = %e, %order_id, %amendment_id, "bill order amendment");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => return failed(e),
    };
    let (patient_id, order_currency) = match lock_order_for_amendment(&mut tx, order_id).await {
        Ok(Ok(value)) => value,
        Ok(Err("Order not found")) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Ok(Err(message)) => return err(StatusCode::CONFLICT, message),
        Err(e) => return failed(e),
    };
    let existing = match sqlx::query(
        "SELECT a.status, a.delta_amount, a.currency, a.agreed_note,
                a.vat_treatment, a.vat_rate, a.is_cost_passthrough, a.tax_profile_id,
                EXISTS (SELECT 1 FROM order_leistungen line
                        WHERE line.source_order_amendment_id = a.id) AS billed
         FROM order_amendments a
         WHERE a.id = $1 AND a.order_id = $2
         FOR UPDATE OF a",
    )
    .bind(amendment_id)
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Amendment not found"),
        Err(e) => return failed(e),
    };
    if existing.try_get::<String, _>("status").unwrap_or_default() != "approved" {
        return err(
            StatusCode::CONFLICT,
            "Only an approved amendment can be billed",
        );
    }
    if existing.try_get::<bool, _>("billed").unwrap_or(false) {
        return err(StatusCode::CONFLICT, "Amendment has already been billed");
    }
    let delta: rust_decimal::Decimal = existing.try_get("delta_amount").unwrap_or_default();
    if delta <= rust_decimal::Decimal::ZERO {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "An amendment raises the order amount; reduce or cancel the service line, or credit the invoice instead",
        );
    }
    let currency = existing
        .try_get::<String, _>("currency")
        .unwrap_or_default()
        .to_uppercase();
    if currency != order_currency {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Amendment currency must match the order currency",
        );
    }
    let vat = match stored_amendment_vat(&existing) {
        Some(value) => value,
        None => {
            let Some(treatment) = requested_treatment else {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "vat_treatment is required (how the amended amount is taxed)",
                );
            };
            let vat = match resolve_amendment_vat(&mut tx, treatment).await {
                Ok(value) => value,
                Err(e) => return failed(e),
            };
            if let Err(e) = sqlx::query(
                "UPDATE order_amendments
                 SET vat_treatment = $2, vat_rate = $3, is_cost_passthrough = $4, tax_profile_id = $5
                 WHERE id = $1",
            )
            .bind(amendment_id)
            .bind(vat.treatment)
            .bind(vat.vat_rate)
            .bind(vat.is_cost_passthrough)
            .bind(vat.tax_profile_id)
            .execute(&mut *tx)
            .await
            {
                return failed(e);
            }
            vat
        }
    };
    let agreed_note: String = existing.try_get("agreed_note").unwrap_or_default();
    let line_id = match insert_amendment_billing_line(
        &mut tx,
        order_id,
        patient_id,
        amendment_id,
        auth.user_id,
        delta,
        &currency,
        &agreed_note,
        &vat,
        "Nachträglich abgerechnete genehmigte Betragsänderung",
    )
    .await
    {
        Ok(id) => id,
        Err(e) => return failed(e),
    };
    if let Err(e) = sync_order_total_estimated(&mut tx, order_id).await {
        return failed(e);
    }
    if let Err(e) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "bill_order_amendment",
            Some(auth.user_id),
            "order",
            Some(order_id),
            serde_json::json!({
                "amendment_id": amendment_id,
                "delta_amount": delta.to_string(),
                "order_leistung_id": line_id,
                "vat_treatment": vat.treatment,
                "vat_rate": vat.vat_rate.normalize().to_string(),
            }),
        ),
    )
    .await
    {
        return failed(e);
    }
    if let Err(e) = tx.commit().await {
        return failed(e);
    }

    gmed_server_core::realtime::publish_order_event(
        &state,
        Some(auth.user_id),
        "order.leistung_added",
        order_id,
        serde_json::json!({ "leistung_id": line_id, "amendment_id": amendment_id }),
    )
    .await;

    Json(serde_json::json!({
        "amendment": load_order_amendment_json(&state, amendment_id).await,
        "order_total_estimated": load_order_total_estimated(&state, order_id).await,
        "order_leistung_id": line_id,
    }))
    .into_response()
}
