use super::*;

pub(super) fn is_order_tariff(package_key: &str) -> bool {
    subscription_kind(package_key) != "other"
}

pub(super) async fn order_patient(
    state: &AppState,
    order_id: Uuid,
) -> Result<Uuid, axum::response::Response> {
    match sqlx::query_scalar::<_, Option<Uuid>>("SELECT patient_id FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(Some(patient_id))) => Ok(patient_id),
        Ok(Some(None)) => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The order has no patient yet",
        )),
        Ok(None) => Err(err(StatusCode::NOT_FOUND, "Order not found")),
        Err(error) => {
            tracing::error!(%error, %order_id, "load order patient");
            Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"))
        }
    }
}

pub(super) async fn order_subscription_payload(
    state: &AppState,
    order_id: Uuid,
    can_edit: bool,
) -> Result<Value, sqlx::Error> {
    let current = sqlx::query(
        r#"SELECT psp.id, psp.package_id, psp.status, psp.starts_on, psp.ends_on,
                  sp.package_key, sp.name,
                  EXISTS(
                      SELECT 1 FROM service_package_consumptions consumption
                      WHERE consumption.patient_service_package_id = psp.id
                  ) AS has_consumption
           FROM patient_service_packages psp
           JOIN service_packages sp ON sp.id = psp.package_id
           WHERE psp.order_id = $1 AND psp.status IN ('draft', 'active', 'paused')
           ORDER BY psp.assigned_at DESC
           LIMIT 1"#,
    )
    .bind(order_id)
    .fetch_optional(&state.db)
    .await?;
    let options = sqlx::query(
        r#"SELECT id, package_key, name, base_price_gross, currency
           FROM service_packages
           WHERE is_active
           ORDER BY name"#,
    )
    .fetch_all(&state.db)
    .await?;
    let order_open = sqlx::query_scalar::<_, bool>(
        "SELECT status NOT IN ('completed', 'cancelled') FROM orders WHERE id = $1",
    )
    .bind(order_id)
    .fetch_one(&state.db)
    .await?;
    Ok(serde_json::json!({
        "current": current.map(|row| {
            let package_key: String = row.try_get("package_key").unwrap_or_default();
            serde_json::json!({
                "patient_service_package_id": row.try_get::<Uuid, _>("id").ok(),
                "package_id": row.try_get::<Uuid, _>("package_id").ok(),
                "kind": subscription_kind(&package_key),
                "package_key": package_key,
                "name": row.try_get::<String, _>("name").ok(),
                "status": row.try_get::<String, _>("status").ok(),
                "starts_on": row.try_get::<Option<NaiveDate>, _>("starts_on").ok().flatten(),
                "ends_on": row.try_get::<Option<NaiveDate>, _>("ends_on").ok().flatten(),
                "has_consumption": row.try_get::<bool, _>("has_consumption").unwrap_or(false),
            })
        }),
        "options": options
            .iter()
            .filter_map(|row| {
                let package_key: String = row.try_get("package_key").ok()?;
                is_order_tariff(&package_key).then(|| {
                    serde_json::json!({
                        "id": row.try_get::<Uuid, _>("id").ok(),
                        "kind": subscription_kind(&package_key),
                        "package_key": package_key,
                        "name": row.try_get::<String, _>("name").ok(),
                        "base_price_gross": row
                            .try_get::<Decimal, _>("base_price_gross")
                            .ok()
                            .map(decimal_to_string),
                        "currency": row.try_get::<String, _>("currency").ok(),
                    })
                })
            })
            .collect::<Vec<_>>(),
        "can_edit": can_edit && order_open,
    }))
}

pub(super) fn may_set_order_subscription(role: Role) -> bool {
    role.can(Capability::OrdersEdit) || can_manage_patient_packages(role)
}

pub(super) async fn get_order_subscription(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::OrdersView) {
        return response;
    }
    if let Err(response) = crate::routes::orders::require_full_order_read(&auth) {
        return response;
    }
    let patient_id = match order_patient(&state, order_id).await {
        Ok(patient_id) => patient_id,
        Err(response) => return response,
    };
    match crate::routes::patients::has_patient_access(&state, &auth, patient_id).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    match order_subscription_payload(&state, order_id, may_set_order_subscription(auth.role)).await
    {
        Ok(payload) => Json(payload).into_response(),
        Err(error) => {
            tracing::error!(%error, %order_id, "load order subscription");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

pub(super) async fn set_order_subscription(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
    Json(body): Json<SetOrderSubscriptionRequest>,
) -> axum::response::Response {
    if !may_set_order_subscription(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let patient_id = match order_patient(&state, order_id).await {
        Ok(patient_id) => patient_id,
        Err(response) => return response,
    };
    match crate::routes::patients::has_patient_edit_access(&state, &auth, patient_id).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let starts_on = match parse_optional_date(body.starts_on.as_deref(), "starts_on") {
        Ok(value) => value.unwrap_or_else(crate::app_time::today),
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    let ends_on = match parse_optional_date(body.ends_on.as_deref(), "ends_on") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    if ends_on.is_some_and(|ends_on| ends_on < starts_on) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "ends_on must not be before starts_on",
        );
    }
    if let Some(package_id) = body.package_id {
        let package_key = sqlx::query_scalar::<_, String>(
            "SELECT package_key FROM service_packages WHERE id = $1 AND is_active",
        )
        .bind(package_id)
        .fetch_optional(&state.db)
        .await;
        match package_key {
            Ok(Some(key)) if is_order_tariff(&key) => {}
            Ok(_) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Choose GMED One, GMED Reserve or the organisation of a treatment",
                );
            }
            Err(error) => {
                tracing::error!(%error, %order_id, "check tariff");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }

    let result: Result<Option<(bool, Vec<Uuid>)>, sqlx::Error> = async {
        let mut tx = state.db.begin().await?;
        let status: String =
            sqlx::query_scalar("SELECT status FROM orders WHERE id = $1 FOR UPDATE")
                .bind(order_id)
                .fetch_one(&mut *tx)
                .await?;
        if matches!(status.as_str(), "completed" | "cancelled") {
            return Ok(None);
        }
        let current = sqlx::query_scalar::<_, Uuid>(
            r#"SELECT package_id FROM patient_service_packages
               WHERE order_id = $1 AND status IN ('draft', 'active', 'paused')"#,
        )
        .bind(order_id)
        .fetch_all(&mut *tx)
        .await?;
        if let Some(package_id) = body.package_id
            && current.len() == 1
            && current[0] == package_id
        {
            tx.commit().await?;
            return Ok(Some((false, current)));
        }
        sqlx::query(
            r#"UPDATE patient_service_packages
               SET status = 'cancelled', updated_at = now()
               WHERE order_id = $1 AND status IN ('draft', 'active', 'paused')"#,
        )
        .bind(order_id)
        .execute(&mut *tx)
        .await?;
        if let Some(package_id) = body.package_id {
            sqlx::query(INSERT_PATIENT_PACKAGE_SQL)
                .bind(patient_id)
                .bind(Some(order_id))
                .bind(package_id)
                .bind(if status == "paused" {
                    "paused"
                } else {
                    "active"
                })
                .bind(Some(starts_on))
                .bind(ends_on)
                .bind(None::<String>)
                .bind(None::<String>)
                .bind(None::<String>)
                .bind(None::<String>)
                .bind(true)
                .bind(None::<String>)
                .bind(auth.user_id)
                .fetch_one(&mut *tx)
                .await?;
        }
        crate::audit::write_in_transaction(
            &mut tx,
            &crate::audit::domain_event(
                "set_order_subscription",
                Some(auth.user_id),
                "order",
                Some(order_id),
                serde_json::json!({
                    "patient_id": patient_id,
                    "package_id": body.package_id,
                    "replaced_package_ids": current,
                    "starts_on": starts_on,
                    "ends_on": ends_on,
                }),
            ),
        )
        .await?;
        tx.commit().await?;
        Ok(Some((true, current)))
    }
    .await;
    let (changed, replaced) = match result {
        Ok(Some(outcome)) => outcome,
        Ok(None) => return crate::routes::orders::order_closed_for_new_services(),
        Err(error) => {
            tracing::error!(%error, %order_id, "set order subscription");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to set the tariff",
            );
        }
    };
    if changed {
        if let Some(package_id) = body.package_id {
            notify_patient_of_subscription(
                &state,
                patient_id,
                package_id,
                "subscription_assigned",
                "Subscription assigned",
                "A subscription was added to your portal.",
            )
            .await;
        } else if let Some(package_id) = replaced.first().copied() {
            notify_patient_of_subscription(
                &state,
                patient_id,
                package_id,
                "subscription_ended",
                "Subscription ended",
                "Your subscription has ended.",
            )
            .await;
        }
    }
    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "service_package.assigned",
        patient_id,
        serde_json::json!({ "order_id": order_id, "package_id": body.package_id }),
    )
    .await;
    match order_subscription_payload(&state, order_id, true).await {
        Ok(payload) => Json(payload).into_response(),
        Err(error) => {
            tracing::error!(%error, %order_id, "load order subscription");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}
