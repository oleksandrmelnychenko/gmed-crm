use super::*;

#[derive(Deserialize)]
pub(super) struct GroupOrderRequest {
    pub(super) head_order_id: Uuid,
}

#[derive(Deserialize)]
pub(super) struct MergeOrdersRequest {
    pub(super) source_order_ids: Vec<Uuid>,
}

pub(super) async fn order_group_payload(
    db: &sqlx::PgPool,
    head_id: Uuid,
    deps: &impl OrdersDeps,
) -> Result<serde_json::Value, axum::response::Response> {
    let head = sqlx::query(
        "SELECT id, order_number, patient_id, order_role, status,
                COALESCE(order_service_total_gross(id), total_estimated) AS total_estimated, currency,
                payer_patient_relation_id, payer_contact_name, payer_contact_email,
                payer_contact_phone, payer_contact_relationship, payer_notes,
                payer_patient_id, payer_address_supplement, payer_address_street, payer_address_zip,
                payer_address_city, payer_address_country, payer_role,
                payer_contact_is_organisation,
                (SELECT NULLIF(btrim(concat_ws(' ', person.first_name, person.last_name)), '')
                   FROM patients person WHERE person.id = orders.payer_patient_id)
                    AS payer_patient_name,
                (SELECT person.patient_id FROM patients person
                  WHERE person.id = orders.payer_patient_id) AS payer_patient_pid
         FROM orders WHERE id = $1",
    )
    .bind(head_id)
    .fetch_optional(db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "load order group head");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load order group",
        )
    })?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Order not found"))?;

    let sub_rows = sqlx::query(
        "SELECT id, order_number, patient_id, status,
                COALESCE(order_service_total_gross(id), total_estimated) AS total_estimated
         FROM orders WHERE head_order_id = $1 ORDER BY created_at",
    )
    .bind(head_id)
    .fetch_all(db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "load order group subs");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load order group",
        )
    })?;

    let covered = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT DISTINCT patient_id FROM (
               SELECT patient_id FROM orders WHERE id = $1 OR head_order_id = $1
               UNION
               SELECT a.patient_id
               FROM appointments a
               JOIN orders o ON o.id = a.order_id
               WHERE (o.id = $1 OR o.head_order_id = $1) AND a.patient_id IS NOT NULL
               UNION
               SELECT service.patient_id
               FROM order_leistungen service
               JOIN orders o ON o.id = service.order_id
               WHERE o.id = $1 OR o.head_order_id = $1
           ) grp WHERE patient_id IS NOT NULL"#,
    )
    .bind(head_id)
    .fetch_all(db)
    .await
    .unwrap_or_default();

    let rollup = sqlx::query_scalar::<_, Option<rust_decimal::Decimal>>(
        "SELECT SUM(COALESCE(order_service_total_gross(id), total_estimated)) FROM orders
         WHERE (id = $1 OR head_order_id = $1) AND status <> 'cancelled'",
    )
    .bind(head_id)
    .fetch_one(db)
    .await
    .ok()
    .flatten()
    .map(|value| value.to_string());

    let subs: Vec<serde_json::Value> = sub_rows
        .iter()
        .map(|row| {
            serde_json::json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                "order_number": row.try_get::<String, _>("order_number").unwrap_or_default(),
                "patient_id": row.try_get::<Option<Uuid>, _>("patient_id").unwrap_or_default(),
                "status": row.try_get::<String, _>("status").unwrap_or_default(),
                "total_estimated": row
                    .try_get::<Option<rust_decimal::Decimal>, _>("total_estimated")
                    .ok()
                    .flatten()
                    .map(|value| value.to_string()),
            })
        })
        .collect();

    Ok(serde_json::json!({
        "head": {
            "id": head.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
            "order_number": head.try_get::<String, _>("order_number").unwrap_or_default(),
            "patient_id": head.try_get::<Option<Uuid>, _>("patient_id").unwrap_or_default(),
            "order_role": head.try_get::<String, _>("order_role").unwrap_or_default(),
            "status": head.try_get::<String, _>("status").unwrap_or_default(),
            "total_estimated": head
                .try_get::<Option<rust_decimal::Decimal>, _>("total_estimated")
                .ok()
                .flatten()
                .map(|value| value.to_string()),
            "currency": head.try_get::<String, _>("currency").unwrap_or_default(),
            "payer_patient_relation_id": head
                .try_get::<Option<Uuid>, _>("payer_patient_relation_id")
                .unwrap_or_default(),
            "payer_contact_name": head
                .try_get::<Option<String>, _>("payer_contact_name")
                .unwrap_or_default(),
            "payer_contact_is_organisation": deps.contact_organisation_shown(
                head.try_get::<Option<String>, _>("payer_contact_name").unwrap_or_default(),
                head.try_get::<Option<bool>, _>("payer_contact_is_organisation").unwrap_or_default(),
            ),
            "payer_contact_email": head
                .try_get::<Option<String>, _>("payer_contact_email")
                .unwrap_or_default(),
            "payer_contact_phone": head
                .try_get::<Option<String>, _>("payer_contact_phone")
                .unwrap_or_default(),
            "payer_contact_relationship": head
                .try_get::<Option<String>, _>("payer_contact_relationship")
                .unwrap_or_default(),
            "payer_notes": head
                .try_get::<Option<String>, _>("payer_notes")
                .unwrap_or_default(),
            "payer_patient_id": head
                .try_get::<Option<Uuid>, _>("payer_patient_id")
                .unwrap_or_default(),
            "payer_patient_name": head
                .try_get::<Option<String>, _>("payer_patient_name")
                .unwrap_or_default(),
            "payer_patient_pid": head
                .try_get::<Option<String>, _>("payer_patient_pid")
                .unwrap_or_default(),
            "payer_address_supplement": head
                .try_get::<Option<String>, _>("payer_address_supplement")
                .unwrap_or_default(),
            "payer_address_street": head
                .try_get::<Option<String>, _>("payer_address_street")
                .unwrap_or_default(),
            "payer_address_zip": head
                .try_get::<Option<String>, _>("payer_address_zip")
                .unwrap_or_default(),
            "payer_address_city": head
                .try_get::<Option<String>, _>("payer_address_city")
                .unwrap_or_default(),
            "payer_address_country": head
                .try_get::<Option<String>, _>("payer_address_country")
                .unwrap_or_default(),
            "payer_role": head
                .try_get::<Option<String>, _>("payer_role")
                .unwrap_or_default(),
        },
        "subs": subs,
        "covered_patient_ids": covered,
        "rollup_total_estimated": rollup,
    }))
}

pub(super) async fn get_order_group<D: OrdersDeps>(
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
    let row = match sqlx::query("SELECT order_role, head_order_id FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(e) => {
            tracing::error!(error = %e, "load order for group");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let role: String = row.try_get("order_role").unwrap_or_default();
    let head_id = if role == "sub" {
        row.try_get::<Option<Uuid>, _>("head_order_id")
            .ok()
            .flatten()
            .unwrap_or(order_id)
    } else {
        order_id
    };
    if head_id != order_id
        && let Err(resp) =
            ensure_order_access(&state, &auth, head_id, "Head order not found", &deps).await
    {
        return resp;
    }
    match order_group_payload(&state.db, head_id, &deps).await {
        Ok(payload) => Json(payload).into_response(),
        Err(resp) => resp,
    }
}

pub(super) async fn group_order<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<GroupOrderRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEconomics) {
        return e;
    }
    if order_id == body.head_order_id {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "An order cannot be grouped under itself",
        );
    }
    if let Err(resp) = ensure_order_access(&state, &auth, order_id, "Order not found", &deps).await
    {
        return resp;
    }
    if let Err(resp) = ensure_order_access(
        &state,
        &auth,
        body.head_order_id,
        "Head order not found",
        &deps,
    )
    .await
    {
        return resp;
    }
    let this_role: Option<String> =
        sqlx::query_scalar("SELECT order_role FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten();
    let Some(this_role) = this_role else {
        return err(StatusCode::NOT_FOUND, "Order not found");
    };
    let head_role: Option<String> =
        sqlx::query_scalar("SELECT order_role FROM orders WHERE id = $1")
            .bind(body.head_order_id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten();
    let Some(head_role) = head_role else {
        return err(StatusCode::NOT_FOUND, "Head order not found");
    };
    if this_role != "standalone" {
        return err(
            StatusCode::CONFLICT,
            "Only a standalone order can be grouped under a head",
        );
    }
    if head_role == "sub" {
        return err(
            StatusCode::CONFLICT,
            "Cannot group under a sub-order (one level only)",
        );
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "begin group tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = sqlx::query(
        r#"UPDATE orders
           SET order_role = 'sub',
               head_order_id = $2,
               case_id = COALESCE(case_id, (SELECT h.case_id FROM orders h WHERE h.id = $2)),
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(order_id)
    .bind(body.head_order_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, "group sub order");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = sqlx::query(
        "UPDATE orders SET order_role = 'main', updated_at = now() WHERE id = $1 AND order_role = 'standalone'",
    )
    .bind(body.head_order_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, "promote head order");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, "commit group");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    state.audit_sender.try_send(audit::domain_event(
        "group_order",
        Some(auth.user_id),
        "order",
        Some(order_id),
        serde_json::json!({ "head_order_id": body.head_order_id }),
    ));

    match order_group_payload(&state.db, body.head_order_id, &deps).await {
        Ok(payload) => Json(payload).into_response(),
        Err(resp) => resp,
    }
}

pub(super) async fn merge_orders<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<MergeOrdersRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEconomics) {
        return e;
    }

    let mut sources: Vec<Uuid> = body
        .source_order_ids
        .into_iter()
        .filter(|id| *id != order_id)
        .collect();
    sources.sort();
    sources.dedup();
    if sources.is_empty() {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "No orders to merge");
    }
    if let Err(resp) =
        ensure_order_access(&state, &auth, order_id, "Target order not found", &deps).await
    {
        return resp;
    }
    if let Err(resp) = ensure_order_ids_access(
        &state,
        &auth,
        &sources,
        "One or more orders to merge not found",
        &deps,
    )
    .await
    {
        return resp;
    }
    let reparented_subs = match load_sub_order_ids(&state.db, &sources).await {
        Ok(ids) => ids,
        Err(resp) => return resp,
    };
    if let Err(resp) = ensure_order_ids_access(
        &state,
        &auth,
        &reparented_subs,
        "One or more orders to merge not found",
        &deps,
    )
    .await
    {
        return resp;
    }

    let target_role: Option<String> =
        sqlx::query_scalar("SELECT order_role FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten();
    let Some(target_role) = target_role else {
        return err(StatusCode::NOT_FOUND, "Target order not found");
    };
    if target_role == "sub" {
        return err(
            StatusCode::CONFLICT,
            "Target cannot be a sub-order (one level only)",
        );
    }

    let found: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM orders WHERE id = ANY($1)")
        .bind(&sources)
        .fetch_one(&state.db)
        .await
        .unwrap_or(0);
    if found != sources.len() as i64 {
        return err(
            StatusCode::NOT_FOUND,
            "One or more orders to merge not found",
        );
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "begin merge tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = sqlx::query(
        "UPDATE orders SET head_order_id = $1, updated_at = now()
         WHERE head_order_id = ANY($2) AND id <> $1",
    )
    .bind(order_id)
    .bind(&sources)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, "reparent merged subs");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = sqlx::query(
        "UPDATE orders SET order_role = 'sub', head_order_id = $1, updated_at = now()
         WHERE id = ANY($2)",
    )
    .bind(order_id)
    .bind(&sources)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, "fold sources into target");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = sqlx::query(
        "UPDATE orders SET order_role = 'main', updated_at = now()
         WHERE id = $1 AND order_role = 'standalone'",
    )
    .bind(order_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, "promote merge target");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = sqlx::query(
        "UPDATE orders o SET order_role = 'standalone', updated_at = now()
         WHERE o.order_role = 'main' AND o.id <> $1
           AND NOT EXISTS (SELECT 1 FROM orders s WHERE s.head_order_id = o.id)",
    )
    .bind(order_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, "revert empty heads after merge");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, "commit merge");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    state.audit_sender.try_send(audit::domain_event(
        "merge_orders",
        Some(auth.user_id),
        "order",
        Some(order_id),
        serde_json::json!({ "source_order_ids": sources }),
    ));

    match order_group_payload(&state.db, order_id, &deps).await {
        Ok(payload) => Json(payload).into_response(),
        Err(resp) => resp,
    }
}

pub(super) async fn ungroup_order<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::OrdersEconomics) {
        return e;
    }
    if let Err(resp) = ensure_order_access(&state, &auth, order_id, "Order not found", &deps).await
    {
        return resp;
    }
    let row = match sqlx::query("SELECT order_role, head_order_id FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(e) => {
            tracing::error!(error = %e, "load order for ungroup");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let role: String = row.try_get("order_role").unwrap_or_default();
    let head_id: Option<Uuid> = row.try_get("head_order_id").ok().flatten();
    if role != "sub" || head_id.is_none() {
        return err(StatusCode::CONFLICT, "Order is not grouped");
    }
    let head_id = head_id.unwrap();
    if let Err(resp) =
        ensure_order_access(&state, &auth, head_id, "Head order not found", &deps).await
    {
        return resp;
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "begin ungroup tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = sqlx::query(
        "UPDATE orders SET order_role = 'standalone', head_order_id = NULL, updated_at = now() WHERE id = $1",
    )
    .bind(order_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, "ungroup order");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = sqlx::query(
        "UPDATE orders SET order_role = 'standalone', updated_at = now()
         WHERE id = $1 AND order_role = 'main'
           AND NOT EXISTS (SELECT 1 FROM orders WHERE head_order_id = $1)",
    )
    .bind(head_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, "revert empty head");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, "commit ungroup");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    state.audit_sender.try_send(audit::domain_event(
        "ungroup_order",
        Some(auth.user_id),
        "order",
        Some(order_id),
        serde_json::json!({ "head_order_id": head_id }),
    ));

    Json(serde_json::json!({ "ok": true, "head_order_id": head_id })).into_response()
}

pub(super) async fn set_order_payer<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(mut body): Json<payer::PayerInput>,
    deps: D,
) -> axum::response::Response {
    const FAILED: &str = "Failed to set payer";
    if let Err(e) = auth.require_capability(Capability::InvoicesPayer) {
        return e;
    }
    if let Err(error) = body.resolve_patient_pid(&state.db).await {
        return payer::payer_pid_error(error);
    }
    let order_patient_id =
        match ensure_order_access(&state, &auth, order_id, "Order not found", &deps).await {
            Ok(patient_id) => patient_id,
            Err(resp) => return resp,
        };
    let record = match payer::payer_from_input(&body, order_patient_id) {
        Ok(record) => record,
        Err((code, message)) => return coded_err(StatusCode::UNPROCESSABLE_ENTITY, code, message),
    };
    if record.payer_patient_relation_id.is_some() && order_patient_id.is_none() {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "patient_required");
    }

    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(error) => {
            tracing::error!(%error, %order_id, "begin order payer transaction");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    if let Some(patient_id) = order_patient_id {
        match payer::validate_payer_links(&mut transaction, &record, patient_id).await {
            Ok(None) => {}
            Ok(Some((code, message))) => {
                return coded_err(StatusCode::UNPROCESSABLE_ENTITY, code, message);
            }
            Err(error) => {
                tracing::error!(%error, %order_id, "validate order payer");
                return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
            }
        }
    }
    let previous = match sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {} FROM orders o WHERE o.id = $1 FOR UPDATE",
        payer::payer_columns("o", "")
    )))
    .bind(order_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => payer::PayerRecord::from_row(&row, ""),
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => {
            tracing::error!(%error, %order_id, "lock order payer");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    let mut record = record;
    record.keep_organisation_answer_of(&previous);

    if let Err(error) = sqlx::query(
        "UPDATE orders SET
            payer_patient_id = $2,
            payer_patient_relation_id = $3,
            payer_contact_name = $4,
            payer_contact_email = $5,
            payer_contact_phone = $6,
            payer_contact_relationship = $7,
            payer_notes = $8,
            payer_address_supplement = $16,
            payer_address_street = $9,
            payer_address_zip = $10,
            payer_address_city = $11,
            payer_address_country = $12,
            payer_role = $13,
            payer_updated_by = $14,
            payer_updated_at = now(),
            updated_at = now(),
            payer_contact_is_organisation = $15
         WHERE id = $1",
    )
    .bind(order_id)
    .bind(record.payer_patient_id)
    .bind(record.payer_patient_relation_id)
    .bind(&record.contact_name)
    .bind(&record.contact_email)
    .bind(&record.contact_phone)
    .bind(&record.contact_relationship)
    .bind(&record.notes)
    .bind(&record.address_street)
    .bind(&record.address_zip)
    .bind(&record.address_city)
    .bind(&record.address_country)
    .bind(&record.payer_role)
    .bind(auth.user_id)
    .bind(record.contact_is_organisation)
    .bind(&record.address_supplement)
    .execute(&mut *transaction)
    .await
    {
        tracing::error!(%error, %order_id, "set order payer");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    let mut event = audit::domain_diff_event(
        "set_order_payer",
        Some(auth.user_id),
        "order",
        Some(order_id),
        previous.to_audit_json(),
        record.to_audit_json(),
    );
    event.context = serde_json::json!({ "patient_id": order_patient_id });
    if let Err(error) = audit::write_in_transaction(&mut transaction, &event).await {
        tracing::error!(%error, %order_id, "audit order payer");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    if let Err(error) = transaction.commit().await {
        tracing::error!(%error, %order_id, "commit order payer");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }

    Json(serde_json::json!({
        "ok": true,
        "order_id": order_id,
        "payer_patient_id": record.payer_patient_id,
        "payer_patient_relation_id": record.payer_patient_relation_id,
        "payer_contact_name": record.contact_name,
        "payer_contact_email": record.contact_email,
        "payer_contact_phone": record.contact_phone,
        "payer_contact_relationship": record.contact_relationship,
        "payer_notes": record.notes,
        "payer_address_supplement": record.address_supplement,
        "payer_address_street": record.address_street,
        "payer_address_zip": record.address_zip,
        "payer_address_city": record.address_city,
        "payer_address_country": record.address_country,
        "payer_role": record.payer_role,
        "payer_contact_is_organisation": record.contact_is_organisation_shown(),
    }))
    .into_response()
}

#[derive(Deserialize)]
pub(super) struct SetContractingPartyRequest {
    pub(super) contracting_party: Option<String>,
    #[serde(default)]
    pub(super) contracting_relation_ids: Vec<Uuid>,
}

pub(super) async fn validate_contracting_party(
    conn: &mut sqlx::PgConnection,
    patient_id: Uuid,
    body: &SetContractingPartyRequest,
) -> Result<Option<&'static str>, sqlx::Error> {
    if let Some(kind) = body.contracting_party.as_deref()
        && !contracting_party::is_valid_party_kind(kind)
    {
        return Ok(Some("contracting_party_invalid"));
    }
    if body.contracting_relation_ids.len() > 4 {
        return Ok(Some("contracting_relations_too_many"));
    }
    if !body.contracting_relation_ids.is_empty() {
        let found = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM patient_relations WHERE patient_id = $1 AND id = ANY($2)",
        )
        .bind(patient_id)
        .bind(&body.contracting_relation_ids)
        .fetch_one(conn)
        .await?;
        if found != body.contracting_relation_ids.len() as i64 {
            return Ok(Some("contracting_relation_mismatch"));
        }
    }
    Ok(None)
}

pub(super) async fn set_order_contracting_party<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<SetContractingPartyRequest>,
    deps: D,
) -> axum::response::Response {
    const FAILED: &str = "Failed to set contracting party";
    if let Err(e) = auth.require_capability(Capability::ContractsEdit) {
        return e;
    }
    let patient_id =
        match ensure_order_access(&state, &auth, order_id, "Order not found", &deps).await {
            Ok(Some(patient_id)) => patient_id,
            Ok(None) => return err(StatusCode::UNPROCESSABLE_ENTITY, "patient_required"),
            Err(resp) => return resp,
        };
    let mut transaction = match state.db.begin().await {
        Ok(transaction) => transaction,
        Err(error) => {
            tracing::error!(%error, %order_id, "begin contracting party transaction");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    match validate_contracting_party(&mut transaction, patient_id, &body).await {
        Ok(None) => {}
        Ok(Some(code)) => {
            return coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                code,
                "Invalid contracting party",
            );
        }
        Err(error) => {
            tracing::error!(%error, %order_id, "validate contracting party");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    }
    let previous = match sqlx::query(
        "SELECT contracting_party, contracting_relation_ids FROM orders WHERE id = $1 FOR UPDATE",
    )
    .bind(order_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => serde_json::json!({
            "contracting_party": row.try_get::<Option<String>, _>("contracting_party").unwrap_or_default(),
            "contracting_relation_ids": row.try_get::<Vec<Uuid>, _>("contracting_relation_ids").unwrap_or_default(),
        }),
        Ok(None) => return err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => {
            tracing::error!(%error, %order_id, "lock contracting party");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    if let Err(error) = sqlx::query(
        "UPDATE orders SET contracting_party = $2, contracting_relation_ids = $3, updated_at = now() WHERE id = $1",
    )
    .bind(order_id)
    .bind(&body.contracting_party)
    .bind(&body.contracting_relation_ids)
    .execute(&mut *transaction)
    .await
    {
        tracing::error!(%error, %order_id, "set contracting party");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    let event = audit::domain_diff_event(
        "set_order_contracting_party",
        Some(auth.user_id),
        "order",
        Some(order_id),
        previous,
        serde_json::json!({
            "contracting_party": body.contracting_party,
            "contracting_relation_ids": body.contracting_relation_ids,
        }),
    );
    if let Err(error) = audit::write_in_transaction(&mut transaction, &event).await {
        tracing::error!(%error, %order_id, "audit contracting party");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    let party = match contracting_party::resolve(
        &mut transaction,
        patient_id,
        Some(order_id),
        None,
        gmed_doc_engine::app_time::today(),
    )
    .await
    {
        Ok(party) => party,
        Err(error) => {
            tracing::error!(%error, %order_id, "resolve contracting party");
            return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
        }
    };
    if let Err(error) = transaction.commit().await {
        tracing::error!(%error, %order_id, "commit contracting party");
        return err(StatusCode::INTERNAL_SERVER_ERROR, FAILED);
    }
    Json(serde_json::json!({ "order_id": order_id, "contracting_party": party.to_json() }))
        .into_response()
}

pub(super) async fn get_order_contracting_party<D: OrdersDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    deps: D,
) -> axum::response::Response {
    let patient_id =
        match ensure_order_access(&state, &auth, order_id, "Order not found", &deps).await {
            Ok(Some(patient_id)) => patient_id,
            Ok(None) => return err(StatusCode::UNPROCESSABLE_ENTITY, "patient_required"),
            Err(resp) => return resp,
        };
    if let Err(e) = auth.require_capability(Capability::ContractsView) {
        return e;
    }
    let mut conn = match state.db.acquire().await {
        Ok(conn) => conn,
        Err(error) => {
            tracing::error!(%error, %order_id, "acquire contracting party connection");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load contracting party",
            );
        }
    };
    match contracting_party::resolve(
        &mut conn,
        patient_id,
        Some(order_id),
        None,
        gmed_doc_engine::app_time::today(),
    )
    .await
    {
        Ok(party) => Json(serde_json::json!({
            "order_id": order_id,
            "contracting_party": party.to_json(),
        }))
        .into_response(),
        Err(error) => {
            tracing::error!(%error, %order_id, "resolve contracting party");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load contracting party",
            )
        }
    }
}
