use super::*;

pub(super) fn package_period_covers(
    starts_on: Option<NaiveDate>,
    ends_on: Option<NaiveDate>,
    today: NaiveDate,
) -> bool {
    starts_on.is_none_or(|date| date <= today) && ends_on.is_none_or(|date| date >= today)
}

pub(super) async fn load_patient_package_context(
    state: &AppState,
    patient_id: Uuid,
    patient_service_package_id: Uuid,
) -> Result<Option<PatientPackageContext>, axum::response::Response> {
    sqlx::query(
        r#"SELECT psp.package_id, psp.status, psp.order_id, psp.starts_on, psp.ends_on,
                  EXISTS(
                      SELECT 1 FROM service_package_items item
                      WHERE item.package_id = psp.package_id
                  ) AS has_items
           FROM patient_service_packages psp
           WHERE psp.id = $1 AND psp.patient_id = $2"#,
    )
    .bind(patient_service_package_id)
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    .map(|row| {
        row.map(|row| PatientPackageContext {
            package_id: row.try_get::<Uuid, _>("package_id").unwrap_or_default(),
            status: row.try_get::<String, _>("status").unwrap_or_default(),
            order_id: row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
            starts_on: row
                .try_get::<Option<NaiveDate>, _>("starts_on")
                .unwrap_or_default(),
            ends_on: row
                .try_get::<Option<NaiveDate>, _>("ends_on")
                .unwrap_or_default(),
            has_items: row.try_get::<bool, _>("has_items").unwrap_or(false),
        })
    })
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, patient_service_package_id = %patient_service_package_id, "load patient package context");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient service package",
        )
    })
}

pub(super) async fn create_package_consumption<D: ServicePackagesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_id, patient_service_package_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<CreatePackageConsumptionRequest>,
    deps: D,
) -> axum::response::Response {
    if !can_manage_patient_packages(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    if let Err(resp) = ensure_patient_access(&state, &auth, patient_id, &deps).await {
        return resp;
    }
    if body.quantity <= Decimal::ZERO {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "quantity must be greater than zero",
        );
    }

    let Some(package) =
        (match load_patient_package_context(&state, patient_id, patient_service_package_id).await {
            Ok(value) => value,
            Err(resp) => return resp,
        })
    else {
        return err(StatusCode::NOT_FOUND, "Patient service package not found");
    };
    let package_id = package.package_id;
    if !matches!(package.status.as_str(), "active" | "draft") {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Package is not active for consumption",
        );
    }
    if !package_period_covers(package.starts_on, package.ends_on, app_time::today()) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The date is outside the package period",
        );
    }
    if package.has_items && body.package_item_id.is_none() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Choose the package item that was used",
        );
    }
    let order_id = body.order_id.or(package.order_id);
    let closed_order = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1 FROM orders
               WHERE (id = ANY($1) AND status = 'cancelled')
                  OR (id = $2 AND status = 'completed')
           )"#,
    )
    .bind(
        [order_id, package.order_id]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>(),
    )
    .bind(order_id)
    .fetch_one(&state.db)
    .await;
    match closed_order {
        Ok(false) => {}
        Ok(true) => return deps.order_closed_for_new_services(),
        Err(e) => {
            tracing::error!(error = %e, patient_service_package_id = %patient_service_package_id, "check package order");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load package consumption",
            );
        }
    }

    let item_context = if let Some(package_item_id) = body.package_item_id {
        match sqlx::query(
            r#"SELECT item.id, item.included_quantity, item.requires_patient_approval,
                      -- Pricing precedence is intentionally stable:
                      -- pinned catalog version, manual package override, then the
                      -- catalog version effective on the consumption date.
                      CASE
                          WHEN pinned_price.id IS NOT NULL THEN pinned_price.id
                          WHEN item.overage_unit_price_net IS NULL THEN automatic_price.id
                          ELSE NULL
                      END AS agency_service_price_version_id,
                      COALESCE(
                          pinned_price.unit_price,
                          item.overage_unit_price_net,
                          automatic_price.unit_price,
                          catalog.unit_price,
                          0
                      )
                          AS unit_price_net,
                      UPPER(COALESCE(
                          pinned_price.currency,
                          automatic_price.currency,
                          catalog.currency,
                          package.currency,
                          'EUR'
                      ))
                          AS currency,
                      COALESCE(
                          item_tax.vat_rate,
                          pinned_price.vat_rate,
                          automatic_price.vat_rate,
                          catalog.vat_rate,
                          package_tax.vat_rate,
                          0
                      ) AS vat_rate,
                      CASE
                          WHEN item_tax.id IS NOT NULL THEN item_tax.id
                          WHEN catalog.id IS NOT NULL THEN NULL
                          ELSE package_tax.id
                      END AS tax_profile_id
               FROM service_package_items item
               JOIN service_packages package ON package.id = item.package_id
               LEFT JOIN agency_service_catalog catalog ON catalog.id = item.agency_service_id
               LEFT JOIN agency_service_price_versions pinned_price
                 ON pinned_price.id = item.agency_service_price_version_id
                AND pinned_price.agency_service_id = item.agency_service_id
               LEFT JOIN tax_profiles item_tax ON item_tax.id = item.tax_profile_id
               LEFT JOIN tax_profiles package_tax ON package_tax.id = package.tax_profile_id
               LEFT JOIN LATERAL (
                   SELECT version.id, version.unit_price, version.currency, version.vat_rate
                   FROM agency_service_price_versions version
                   WHERE version.agency_service_id = item.agency_service_id
                     AND version.valid_from <= CURRENT_DATE
                     AND (version.valid_to IS NULL OR version.valid_to >= CURRENT_DATE)
                   ORDER BY version.valid_from DESC, version.created_at DESC
                   LIMIT 1
               ) automatic_price ON true
               WHERE item.id = $1
                 AND item.package_id = $2
                 AND (
                       pinned_price.id IS NOT NULL
                       OR item.overage_unit_price_net IS NOT NULL
                       OR item.agency_service_id IS NULL
                       OR automatic_price.id IS NOT NULL
                       OR (
                           catalog.valid_from <= CURRENT_DATE
                           AND (catalog.valid_to IS NULL OR catalog.valid_to >= CURRENT_DATE)
                       )
                 )"#,
        )
        .bind(package_item_id)
        .bind(package_id)
        .fetch_optional(&state.db)
        .await
        {
            Ok(Some(row)) => Some(PackageItemConsumptionContext {
                id: row.try_get::<Uuid, _>("id").unwrap_or_default(),
                included_quantity: row
                    .try_get::<Decimal, _>("included_quantity")
                    .unwrap_or(Decimal::ZERO),
                requires_patient_approval: row
                    .try_get::<bool, _>("requires_patient_approval")
                    .unwrap_or(false),
                agency_service_price_version_id: row
                    .try_get::<Option<Uuid>, _>("agency_service_price_version_id")
                    .unwrap_or_default(),
                unit_price_net: row
                    .try_get::<Decimal, _>("unit_price_net")
                    .unwrap_or(Decimal::ZERO),
                currency: row
                    .try_get::<String, _>("currency")
                    .unwrap_or_else(|_| "EUR".to_string()),
                vat_rate: row
                    .try_get::<Decimal, _>("vat_rate")
                    .unwrap_or(Decimal::ZERO),
                tax_profile_id: row
                    .try_get::<Option<Uuid>, _>("tax_profile_id")
                    .unwrap_or_default(),
            }),
            Ok(None) => return err(StatusCode::UNPROCESSABLE_ENTITY, "Package item not found"),
            Err(e) => {
                tracing::error!(error = %e, package_item_id = %package_item_id, "load package item");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load package item",
                );
            }
        }
    } else {
        None
    };

    if let Some(order_id) = order_id {
        let belongs = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM orders WHERE id = $1 AND patient_id = $2)",
        )
        .bind(order_id)
        .bind(patient_id)
        .fetch_one(&state.db)
        .await
        .unwrap_or(false);
        if !belongs {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Order does not belong to patient",
            );
        }
    }
    if let Some(order_leistung_id) = body.order_leistung_id {
        let belongs = sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS(
                SELECT 1
                FROM order_leistungen ol
                JOIN orders o ON o.id = ol.order_id
                WHERE ol.id = $1
                  AND o.patient_id = $2
                  AND ($3::uuid IS NULL OR ol.order_id = $3)
            )"#,
        )
        .bind(order_leistung_id)
        .bind(patient_id)
        .bind(order_id)
        .fetch_one(&state.db)
        .await
        .unwrap_or(false);
        if !belongs {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Order service does not belong to patient/order",
            );
        }
    }

    let included_quantity = item_context
        .as_ref()
        .map(|context| context.included_quantity)
        .unwrap_or(Decimal::ZERO);
    let item_requires_approval = item_context
        .as_ref()
        .map(|context| context.requires_patient_approval)
        .unwrap_or(false);
    let package_item_id = item_context.as_ref().map(|context| context.id);
    let used_quantity = match sqlx::query_scalar::<_, Decimal>(sqlx::AssertSqlSafe(format!(
        r#"SELECT COALESCE(SUM({COUNTED_QUANTITY_SQL}), 0)
           FROM service_package_consumptions spc
           WHERE spc.patient_service_package_id = $1
             AND (
                    ($2::uuid IS NULL AND spc.package_item_id IS NULL)
                 OR spc.package_item_id = $2
             )"#,
    )))
    .bind(patient_service_package_id)
    .bind(package_item_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_service_package_id = %patient_service_package_id, "load package used quantity");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load package consumption",
            );
        }
    };
    let remaining_quantity = (included_quantity - used_quantity).max(Decimal::ZERO);
    let overage_quantity = (body.quantity - remaining_quantity).max(Decimal::ZERO);
    if overage_quantity > Decimal::ZERO && order_id.is_none() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Overage needs an order to be billed on",
        );
    }
    let overage_priced = item_context
        .as_ref()
        .is_some_and(|context| context.unit_price_net > Decimal::ZERO);
    if overage_quantity > Decimal::ZERO && !overage_priced {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Overage needs a price on the package item",
        );
    }
    let requires_patient_approval = item_requires_approval || overage_quantity > Decimal::ZERO;
    let approval_status = if requires_patient_approval {
        "pending"
    } else {
        "not_required"
    };

    match sqlx::query(
        r#"INSERT INTO service_package_consumptions (
                patient_service_package_id, package_item_id, order_id, order_leistung_id,
                quantity, overage_quantity, requires_patient_approval,
                approval_status, notes, created_by,
                agency_service_price_version_id, unit_price_net_snapshot,
                currency_snapshot, vat_rate_snapshot, tax_profile_id_snapshot
           ) VALUES (
                $1, $2, $3, $4, $5, $6, $7, $8, $9, $10,
                $11, $12, $13, $14, $15
           )
           RETURNING id, consumed_at"#,
    )
    .bind(patient_service_package_id)
    .bind(package_item_id)
    .bind(order_id)
    .bind(body.order_leistung_id)
    .bind(body.quantity.round_commercial(2))
    .bind(overage_quantity.round_commercial(2))
    .bind(requires_patient_approval)
    .bind(approval_status)
    .bind(normalize_optional(body.notes.as_deref()))
    .bind(auth.user_id)
    .bind(
        item_context
            .as_ref()
            .and_then(|context| context.agency_service_price_version_id),
    )
    .bind(
        item_context
            .as_ref()
            .map(|context| context.unit_price_net)
            .unwrap_or(Decimal::ZERO),
    )
    .bind(
        item_context
            .as_ref()
            .map(|context| context.currency.as_str())
            .unwrap_or("EUR"),
    )
    .bind(
        item_context
            .as_ref()
            .map(|context| context.vat_rate)
            .unwrap_or(Decimal::ZERO),
    )
    .bind(
        item_context
            .as_ref()
            .and_then(|context| context.tax_profile_id),
    )
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => {
            let consumption_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
            realtime::publish_patient_event(
                &state,
                Some(auth.user_id),
                "service_package.consumed",
                patient_id,
                serde_json::json!({
                    "patient_service_package_id": patient_service_package_id,
                    "package_item_id": package_item_id,
                    "consumption_id": consumption_id,
                }),
            )
            .await;
            Json(serde_json::json!({
                "id": consumption_id,
                "patient_service_package_id": patient_service_package_id,
                "package_item_id": package_item_id,
                "quantity": decimal_to_string(body.quantity),
                "overage_quantity": decimal_to_string(overage_quantity),
                "requires_patient_approval": requires_patient_approval,
                "approval_status": approval_status,
                "consumed_at": row.try_get::<chrono::DateTime<Utc>, _>("consumed_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            }))
            .into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, patient_service_package_id = %patient_service_package_id, "create package consumption");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to record package consumption",
            )
        }
    }
}

pub(super) async fn update_overage_approval<D: ServicePackagesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_id, patient_service_package_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpdateOverageApprovalRequest>,
    deps: D,
) -> axum::response::Response {
    if !matches!(auth.role, Role::Ceo | Role::Billing) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    if !is_valid_approval_status(&body.approval_status) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid approval_status");
    }
    let notes = normalize_optional(body.notes.as_deref());
    if body.withdraw_approved && body.approval_status != "declined" {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Only a decline takes back an approved overage",
        );
    }
    if body.withdraw_approved && notes.is_none() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Declining an approved overage needs a reason",
        );
    }
    if let Err(resp) = ensure_patient_access(&state, &auth, patient_id, &deps).await {
        return resp;
    }
    let Some(PatientPackageContext { package_id, .. }) =
        (match load_patient_package_context(&state, patient_id, patient_service_package_id).await {
            Ok(value) => value,
            Err(resp) => return resp,
        })
    else {
        return err(StatusCode::NOT_FOUND, "Patient service package not found");
    };
    if let Some(package_item_id) = body.package_item_id {
        let belongs = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM service_package_items WHERE id = $1 AND package_id = $2)",
        )
        .bind(package_item_id)
        .bind(package_id)
        .fetch_one(&state.db)
        .await
        .unwrap_or(false);
        if !belongs {
            return err(StatusCode::UNPROCESSABLE_ENTITY, "Package item not found");
        }
    }

    let result: Result<u64, sqlx::Error> = async {
        let mut tx = state.db.begin().await?;
        let updated = sqlx::query(
            r#"UPDATE service_package_consumptions
           SET approval_status = $3,
               -- The note covers the whole row, the reason only its overage:
               -- a withdrawal adds to it (QA 2026-11-01, Z1 N4).
               notes = CASE WHEN $5 THEN concat_ws(E'\n', NULLIF(notes, ''), $4)
                            ELSE COALESCE($4, notes) END
           WHERE patient_service_package_id = $1
             AND (
                    ($2::uuid IS NULL AND package_item_id IS NULL)
                 OR package_item_id = $2
             )
             -- Also an item that asks for approval without overage: it stayed
             -- pending for good (QA 2026-11-01, T3-5). An approved overage that
             -- nothing can bill is taken back with a reason, else it held the
             -- order for good (QA 2026-11-01, Y2 B2, B3).
             AND CASE WHEN $5
                      THEN approval_status = 'approved'
                           AND invoice_id IS NULL
                           AND overage_quantity > 0
                      ELSE approval_status = 'pending'
                 END
           RETURNING id, overage_quantity,
                     ROUND(overage_quantity * COALESCE(unit_price_net_snapshot, 0), 2)
                         AS amount_net"#,
        )
        .bind(patient_service_package_id)
        .bind(body.package_item_id)
        .bind(body.approval_status.clone())
        .bind(notes.clone())
        .bind(body.withdraw_approved)
        .fetch_all(&mut *tx)
        .await?;
        let rows_affected = updated.len() as u64;
        if rows_affected > 0 {
            let consumptions: Vec<serde_json::Value> = updated
                .iter()
                .map(|row| {
                    serde_json::json!({
                        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                        "overage_quantity": row
                            .try_get::<Decimal, _>("overage_quantity")
                            .map(decimal_to_string)
                            .unwrap_or_default(),
                        "amount_net": row
                            .try_get::<Decimal, _>("amount_net")
                            .map(decimal_to_string)
                            .unwrap_or_default(),
                    })
                })
                .collect();
            audit::write_in_transaction(
                &mut tx,
                &audit::domain_event(
                    "update_package_overage_approval",
                    Some(auth.user_id),
                    "patient",
                    Some(patient_id),
                    serde_json::json!({
                        "patient_service_package_id": patient_service_package_id,
                        "package_item_id": body.package_item_id,
                        "approval_status": body.approval_status,
                        "updated_count": rows_affected,
                        "withdrawn_approved": body.withdraw_approved,
                        "reason": if body.withdraw_approved { notes.clone() } else { None },
                        "consumptions": consumptions,
                    }),
                ),
            )
            .await?;
        }
        tx.commit().await?;
        Ok(rows_affected)
    }
    .await;
    match result {
        Ok(0) => err(
            StatusCode::CONFLICT,
            if body.withdraw_approved {
                "No approved overage of this item is left to decline"
            } else {
                "No overage of this item awaits a decision"
            },
        ),
        Ok(updated_count) => {
            realtime::publish_patient_event(
                &state,
                Some(auth.user_id),
                "service_package.overage_updated",
                patient_id,
                serde_json::json!({
                    "patient_service_package_id": patient_service_package_id,
                    "package_item_id": body.package_item_id,
                    "approval_status": body.approval_status.clone(),
                    "updated_count": updated_count,
                }),
            )
            .await;
            Json(serde_json::json!({
                "patient_service_package_id": patient_service_package_id,
                "package_item_id": body.package_item_id,
                "approval_status": body.approval_status,
                "updated_count": updated_count,
            }))
            .into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, patient_service_package_id = %patient_service_package_id, "update overage approval");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update overage approval",
            )
        }
    }
}
