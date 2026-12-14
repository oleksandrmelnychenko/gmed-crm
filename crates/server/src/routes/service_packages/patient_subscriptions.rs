use super::*;

pub(super) async fn list_patient_service_packages(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
) -> axum::response::Response {
    if !can_read_packages(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    if let Err(resp) = ensure_patient_access(&state, &auth, patient_id).await {
        return resp;
    }

    match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT psp.id, psp.package_id, psp.order_id, sp.name AS package_name, psp.status,
                  psp.portal_visible,
                  psp.starts_on, psp.ends_on, psp.assigned_at, psp.notes,
                  psp.payer_contact_name, psp.payer_contact_relationship,
                  psp.package_price_version_id, psp.base_price_net_snapshot,
                  psp.base_price_vat_snapshot, psp.base_price_gross_snapshot,
                  psp.currency_snapshot, psp.tax_profile_id_snapshot,
                  o.order_number,
                  spi.id AS package_item_id, COALESCE(c.service_key, spi.service_key) AS service_key,
                  c.service_name AS agency_service_name, spi.description, spi.included_quantity,
                  spi.unit_label, spi.requires_patient_approval,
                  COALESCE(SUM({COUNTED_QUANTITY_SQL}), 0) AS used_quantity,
                  COALESCE(SUM(spc.overage_quantity) FILTER (WHERE spc.approval_status <> 'declined'), 0) AS overage_quantity,
                  COALESCE(SUM(spc.overage_quantity) FILTER (WHERE spc.approval_status = 'pending'), 0) AS pending_overage_quantity,
                  COALESCE(SUM({OVERAGE_GROSS_SQL}) FILTER (WHERE spc.approval_status = 'pending'), 0) AS pending_overage_gross,
                  COALESCE(SUM(spc.overage_quantity) FILTER (WHERE spc.approval_status = 'approved'), 0) AS approved_overage_quantity,
                  COALESCE(SUM(spc.overage_quantity) FILTER (WHERE spc.approval_status = 'approved' AND spc.invoice_id IS NULL), 0) AS unbilled_approved_overage_quantity,
                  COALESCE(SUM(spc.overage_quantity) FILTER (WHERE spc.approval_status = 'declined'), 0) AS declined_overage_quantity,
                  COUNT(spc.id) FILTER (WHERE spc.approval_status = 'pending') AS pending_consumption_count,
                  MAX(spc.consumed_at) AS latest_consumed_at
           FROM patient_service_packages psp
           JOIN service_packages sp ON sp.id = psp.package_id
           LEFT JOIN orders o ON o.id = psp.order_id
           LEFT JOIN service_package_items spi ON spi.package_id = sp.id
           LEFT JOIN agency_service_catalog c ON c.id = spi.agency_service_id
           LEFT JOIN service_package_consumptions spc
                  ON spc.patient_service_package_id = psp.id
                 AND (spc.package_item_id = spi.id OR (spc.package_item_id IS NULL AND spi.id IS NULL))
           WHERE psp.patient_id = $1
           GROUP BY psp.id, psp.package_id, psp.order_id, sp.name, psp.status,
                    psp.portal_visible,
                    psp.starts_on, psp.ends_on, psp.assigned_at, psp.notes,
                    psp.payer_contact_name, psp.payer_contact_relationship,
                    psp.package_price_version_id, psp.base_price_net_snapshot,
                    psp.base_price_vat_snapshot, psp.base_price_gross_snapshot,
                    psp.currency_snapshot, psp.tax_profile_id_snapshot,
                    o.order_number, spi.id, COALESCE(c.service_key, spi.service_key), c.service_name,
                    spi.description, spi.included_quantity,
                    spi.unit_label, spi.requires_patient_approval
           ORDER BY psp.assigned_at DESC, spi.sort_order"#,
    )))
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let items = rows
                .into_iter()
                .map(|row| {
                    let included = row
                        .try_get::<Decimal, _>("included_quantity")
                        .unwrap_or(Decimal::ZERO);
                    let used = row
                        .try_get::<Decimal, _>("used_quantity")
                        .unwrap_or(Decimal::ZERO);
                    let remaining = (included - used).max(Decimal::ZERO);
                    serde_json::json!({
                        "patient_service_package_id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                        "package_id": row.try_get::<Uuid, _>("package_id").unwrap_or_default(),
                        "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
                        "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
                        "package_name": row.try_get::<String, _>("package_name").unwrap_or_default(),
                        "status": row.try_get::<String, _>("status").unwrap_or_default(),
                        "package_price_version_id": row.try_get::<Option<Uuid>, _>("package_price_version_id").unwrap_or_default(),
                        "base_price_net_snapshot": decimal_to_string(row.try_get::<Decimal, _>("base_price_net_snapshot").unwrap_or(Decimal::ZERO)),
                        "base_price_vat_snapshot": decimal_to_string(row.try_get::<Decimal, _>("base_price_vat_snapshot").unwrap_or(Decimal::ZERO)),
                        "base_price_gross_snapshot": decimal_to_string(row.try_get::<Decimal, _>("base_price_gross_snapshot").unwrap_or(Decimal::ZERO)),
                        "currency_snapshot": row.try_get::<String, _>("currency_snapshot").unwrap_or_else(|_| "EUR".to_string()),
                        "tax_profile_id_snapshot": row.try_get::<Option<Uuid>, _>("tax_profile_id_snapshot").unwrap_or_default(),
                        "portal_visible": row.try_get::<bool, _>("portal_visible").unwrap_or(true),
                        "starts_on": row.try_get::<Option<NaiveDate>, _>("starts_on").unwrap_or_default().map(|value| value.to_string()),
                        "ends_on": row.try_get::<Option<NaiveDate>, _>("ends_on").unwrap_or_default().map(|value| value.to_string()),
                        "assigned_at": row.try_get::<chrono::DateTime<Utc>, _>("assigned_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                        "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
                        "payer_contact_name": row.try_get::<Option<String>, _>("payer_contact_name").unwrap_or_default(),
                        "payer_contact_relationship": row.try_get::<Option<String>, _>("payer_contact_relationship").unwrap_or_default(),
                        "package_item_id": row.try_get::<Option<Uuid>, _>("package_item_id").unwrap_or_default(),
                        "service_key": row.try_get::<Option<String>, _>("service_key").unwrap_or_default(),
                        "agency_service_name": row.try_get::<Option<String>, _>("agency_service_name").unwrap_or_default(),
                        "description": row.try_get::<Option<String>, _>("description").unwrap_or_default(),
                        "included_quantity": decimal_to_string(included),
                        "unit_label": row.try_get::<Option<String>, _>("unit_label").unwrap_or_default(),
                        "used_quantity": decimal_to_string(used),
                        "remaining_quantity": decimal_to_string(remaining),
                        "overage_quantity": decimal_to_string(row.try_get::<Decimal, _>("overage_quantity").unwrap_or(Decimal::ZERO)),
                        "pending_overage_quantity": decimal_to_string(row.try_get::<Decimal, _>("pending_overage_quantity").unwrap_or(Decimal::ZERO)),
                        "pending_overage_gross": decimal_to_string(row.try_get::<Decimal, _>("pending_overage_gross").unwrap_or(Decimal::ZERO)),
                        "approved_overage_quantity": decimal_to_string(row.try_get::<Decimal, _>("approved_overage_quantity").unwrap_or(Decimal::ZERO)),
                        "unbilled_approved_overage_quantity": decimal_to_string(row.try_get::<Decimal, _>("unbilled_approved_overage_quantity").unwrap_or(Decimal::ZERO)),
                        "declined_overage_quantity": decimal_to_string(row.try_get::<Decimal, _>("declined_overage_quantity").unwrap_or(Decimal::ZERO)),
                        "pending_consumption_count": row.try_get::<i64, _>("pending_consumption_count").unwrap_or(0),
                        "latest_consumed_at": row.try_get::<Option<chrono::DateTime<Utc>>, _>("latest_consumed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "requires_patient_approval": row.try_get::<bool, _>("requires_patient_approval").unwrap_or(false),
                    })
                })
                .collect::<Vec<_>>();
            Json(items).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "list patient packages");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load patient service packages",
            )
        }
    }
}

pub(super) async fn list_my_subscriptions(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if auth.role != Role::Patient {
        return err(StatusCode::FORBIDDEN, "Patient portal access required");
    }

    let patient_id = match resolve_self_patient_id(&state, &auth).await {
        Ok(patient_id) => patient_id,
        Err(resp) => return resp,
    };

    let today = crate::app_time::today();
    let rows = match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT psp.id, psp.package_id, psp.order_id, psp.status,
                  psp.starts_on, psp.ends_on, psp.assigned_at, psp.portal_visible,
                  sp.name AS package_name, sp.description AS package_description,
                  sp.currency, o.order_number,
                  spi.id AS package_item_id,
                  COALESCE(NULLIF(c.service_name, ''), NULLIF(spi.description, ''), 'Service') AS service_name,
                  COALESCE(c.service_key, spi.service_key) AS service_key,
                  spi.description AS service_description,
                  spi.included_quantity, spi.unit_label, spi.requires_patient_approval,
                  COALESCE(SUM({COUNTED_QUANTITY_SQL}), 0) AS used_quantity,
                  COALESCE(SUM(spc.overage_quantity) FILTER (
                      WHERE spc.approval_status <> 'declined'
                  ), 0) AS overage_quantity,
                  COALESCE(SUM(spc.overage_quantity) FILTER (
                      WHERE spc.approval_status = 'pending'
                  ), 0) AS pending_overage_quantity,
                  COALESCE(SUM(spc.overage_quantity) FILTER (
                      WHERE spc.approval_status = 'declined'
                  ), 0) AS declined_overage_quantity,
                  finance.visible_invoice_count,
                  finance.overdue_invoice_count,
                  finance.settled_amount,
                  finance.balance_due,
                  finance.amounts_visible,
                  finance.linked_subscription_count
           FROM patient_service_packages psp
           JOIN service_packages sp ON sp.id = psp.package_id
           LEFT JOIN orders o ON o.id = psp.order_id AND o.patient_id = psp.patient_id
           LEFT JOIN service_package_items spi ON spi.package_id = sp.id
           LEFT JOIN agency_service_catalog c ON c.id = spi.agency_service_id
           LEFT JOIN service_package_consumptions spc
                  ON spc.patient_service_package_id = psp.id
                 AND spc.package_item_id = spi.id
           LEFT JOIN LATERAL (
               WITH eligible_invoices AS (
                   SELECT invoice.id,
                          invoice.invoice_type,
                          invoice.status,
                          invoice.issued_at,
                          invoice.paid_amount,
                          invoice.prepayment_applied_amount,
                          invoice.hide_amounts_from_patient,
                          COALESCE(invoice_recipient_identity(rcpt.value), '') AS recipient,
                          GREATEST(
                              invoice.total_gross
                              - invoice.credited_amount
                              - invoice.paid_amount
                              - invoice.prepayment_applied_amount,
                              0
                          ) AS raw_due,
                          CASE
                              WHEN invoice.invoice_type = 'advance' THEN GREATEST(
                                  LEAST(
                                      invoice.paid_amount,
                                      GREATEST(invoice.total_gross - invoice.credited_amount, 0)
                                  ) - COALESCE((
                                      SELECT SUM(allocation.amount_gross)
                                      FROM invoice_prepayment_allocations allocation
                                      WHERE allocation.advance_invoice_id = invoice.id
                                  ), 0),
                                  0
                              )
                              ELSE 0
                          END AS advance_available
                   FROM invoices invoice
                   LEFT JOIN orders ON orders.id = invoice.order_id
                   CROSS JOIN LATERAL (SELECT {invoice_recipient_value} AS value) rcpt
                   WHERE psp.order_id IS NOT NULL
                     AND invoice.order_id = psp.order_id
                     AND invoice.patient_id = psp.patient_id
                     AND invoice.portal_visible = true
                     AND portal_item_visible(invoice.patient_id, 'invoice', invoice.id::text)
                     AND invoice.status NOT IN ('draft', 'cancelled')
                     AND UPPER(invoice.currency) = UPPER(sp.currency)
                     AND NOT ({third_party_payer})
                     AND NOT {other_representative}
               ), recipient_advance_pool AS (
                   SELECT recipient,
                          COALESCE(SUM(advance_available), 0) AS available
                   FROM eligible_invoices
                   GROUP BY recipient
               ), netted_invoices AS (
                   SELECT inv.status,
                          inv.paid_amount,
                          inv.prepayment_applied_amount,
                          inv.hide_amounts_from_patient,
                          inv.raw_due,
                          CASE
                              WHEN inv.invoice_type = 'advance' THEN 0::numeric
                              ELSE LEAST(
                                  inv.raw_due,
                                  GREATEST(
                                      COALESCE(pool.available, 0) - COALESCE(
                                          SUM(CASE WHEN inv.invoice_type <> 'advance' THEN inv.raw_due ELSE 0 END)
                                              OVER (
                                                  PARTITION BY inv.recipient
                                                  ORDER BY inv.issued_at, inv.id
                                                  ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING
                                              ),
                                          0
                                      ),
                                      0
                                  )
                              )
                          END AS advance_credit
                   FROM eligible_invoices inv
                   LEFT JOIN recipient_advance_pool pool ON pool.recipient = inv.recipient
               )
               SELECT COUNT(*)::BIGINT AS visible_invoice_count,
                      COUNT(*) FILTER (
                          WHERE netted.status = 'overdue'
                            AND GREATEST(netted.raw_due - netted.advance_credit, 0) > 0
                      )::BIGINT AS overdue_invoice_count,
                      COALESCE(SUM(
                          netted.paid_amount + netted.prepayment_applied_amount
                      ), 0) AS settled_amount,
                      COALESCE(SUM(GREATEST(
                          netted.raw_due - netted.advance_credit,
                          0
                      )), 0) AS balance_due,
                      COALESCE(BOOL_AND(NOT netted.hide_amounts_from_patient), true) AS amounts_visible,
                      (
                          SELECT COUNT(*)::BIGINT
                          FROM patient_service_packages sibling
                          WHERE psp.order_id IS NOT NULL
                            AND sibling.patient_id = psp.patient_id
                            AND sibling.order_id = psp.order_id
                            AND sibling.portal_visible = true
                            AND sibling.status IN ('active', 'paused', 'completed')
                      ) AS linked_subscription_count
               FROM netted_invoices netted
           ) finance ON true
           WHERE psp.patient_id = $1
             AND psp.portal_visible = true
             AND psp.status IN ('active', 'paused', 'completed')
             AND o.status IS DISTINCT FROM 'cancelled'
             -- A closed cabinet shows the tariffs of a kept order only.
             AND portal_item_visible(psp.patient_id, 'order', psp.order_id::text)
           GROUP BY psp.id, psp.package_id, psp.order_id, psp.status,
                    psp.starts_on, psp.ends_on, psp.assigned_at, psp.portal_visible,
                    sp.name, sp.description, sp.currency, o.order_number,
                    spi.id, c.service_name, c.service_key, spi.service_key,
                    spi.description, spi.included_quantity, spi.unit_label,
                    spi.requires_patient_approval,
                    finance.visible_invoice_count, finance.overdue_invoice_count,
                    finance.settled_amount, finance.balance_due, finance.amounts_visible,
                    finance.linked_subscription_count
           ORDER BY
               CASE
                   WHEN psp.status = 'completed' OR psp.ends_on < $3 THEN 3
                   WHEN psp.starts_on > $3 THEN 2
                   ELSE 1
               END,
               psp.starts_on NULLS FIRST,
               psp.assigned_at DESC,
               spi.sort_order,
               spi.created_at"#,
        invoice_recipient_value = crate::routes::patient_financials::INVOICE_RECIPIENT_VALUE,
        third_party_payer = crate::routes::patient_financials::THIRD_PARTY_PAYER,
        other_representative =
            crate::routes::invoices::payer::other_representative_payer_sql("invoice", "$2"),
    )))
    .bind(patient_id)
    .bind(auth.user_id)
    .bind(today)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "list patient portal subscriptions");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load subscriptions",
            );
        }
    };

    let mut subscriptions = Vec::<Value>::new();
    let mut subscription_indexes = HashMap::<Uuid, usize>::new();

    for row in rows {
        let subscription_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
        let subscription_index = if let Some(index) = subscription_indexes.get(&subscription_id) {
            *index
        } else {
            let starts_on = row
                .try_get::<Option<NaiveDate>, _>("starts_on")
                .unwrap_or_default();
            let ends_on = row
                .try_get::<Option<NaiveDate>, _>("ends_on")
                .unwrap_or_default();
            let status = row.try_get::<String, _>("status").unwrap_or_default();
            let lifecycle = if status == "completed" || ends_on.is_some_and(|date| date < today) {
                "completed"
            } else if starts_on.is_some_and(|date| date > today) {
                "upcoming"
            } else {
                "active"
            };
            let visible_invoice_count = row
                .try_get::<i64, _>("visible_invoice_count")
                .unwrap_or_default();
            let overdue_invoice_count = row
                .try_get::<i64, _>("overdue_invoice_count")
                .unwrap_or_default();
            let settled_amount = row
                .try_get::<Decimal, _>("settled_amount")
                .unwrap_or(Decimal::ZERO);
            let balance_due = row
                .try_get::<Decimal, _>("balance_due")
                .unwrap_or(Decimal::ZERO);
            let amounts_visible = row.try_get::<bool, _>("amounts_visible").unwrap_or(true);
            let linked_subscription_count = row
                .try_get::<i64, _>("linked_subscription_count")
                .unwrap_or_default();
            let balance_disclosure = if !amounts_visible {
                "hidden_by_invoice"
            } else if linked_subscription_count > 1 {
                "shared_order"
            } else {
                "visible"
            };
            let balance_visible = balance_disclosure == "visible";
            let financial_status = if visible_invoice_count == 0 {
                "not_invoiced"
            } else if !amounts_visible {
                "amount_hidden"
            } else if balance_due <= Decimal::ZERO {
                "paid"
            } else if overdue_invoice_count > 0 {
                "overdue"
            } else if settled_amount > Decimal::ZERO {
                "partially_paid"
            } else {
                "open"
            };
            let index = subscriptions.len();
            subscriptions.push(serde_json::json!({
                "id": subscription_id,
                "package_id": row.try_get::<Uuid, _>("package_id").unwrap_or_default(),
                "package_name": row.try_get::<String, _>("package_name").unwrap_or_default(),
                "description": row.try_get::<Option<String>, _>("package_description").unwrap_or_default(),
                "status": status,
                "lifecycle": lifecycle,
                "starts_on": starts_on.map(|date| date.to_string()),
                "ends_on": ends_on.map(|date| date.to_string()),
                "assigned_at": row.try_get::<chrono::DateTime<Utc>, _>("assigned_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
                "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
                "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
                "portal_visible": true,
                "financial": {
                    "scope": "linked_order",
                    "status": financial_status,
                    "visible_invoice_count": visible_invoice_count,
                    "linked_subscription_count": linked_subscription_count,
                    "amounts_visible": balance_visible,
                    "balance_disclosure": balance_disclosure,
                    "balance_due": if balance_visible {
                        serde_json::json!(decimal_to_string(balance_due))
                    } else {
                        Value::Null
                    },
                },
                "services": [],
            }));
            subscription_indexes.insert(subscription_id, index);
            index
        };

        let Some(package_item_id) = row
            .try_get::<Option<Uuid>, _>("package_item_id")
            .unwrap_or_default()
        else {
            continue;
        };
        let included_quantity = row
            .try_get::<Decimal, _>("included_quantity")
            .unwrap_or(Decimal::ZERO);
        let used_quantity = row
            .try_get::<Decimal, _>("used_quantity")
            .unwrap_or(Decimal::ZERO);
        let remaining_quantity = (included_quantity - used_quantity).max(Decimal::ZERO);
        if let Some(services) = subscriptions[subscription_index]
            .get_mut("services")
            .and_then(Value::as_array_mut)
        {
            services.push(serde_json::json!({
                "id": package_item_id,
                "service_key": row.try_get::<Option<String>, _>("service_key").unwrap_or_default(),
                "name": row.try_get::<String, _>("service_name").unwrap_or_else(|_| "Service".to_string()),
                "description": row.try_get::<Option<String>, _>("service_description").unwrap_or_default(),
                "included_quantity": decimal_to_string(included_quantity),
                "used_quantity": decimal_to_string(used_quantity),
                "remaining_quantity": decimal_to_string(remaining_quantity),
                "overage_quantity": decimal_to_string(row.try_get::<Decimal, _>("overage_quantity").unwrap_or(Decimal::ZERO)),
                "pending_overage_quantity": decimal_to_string(row.try_get::<Decimal, _>("pending_overage_quantity").unwrap_or(Decimal::ZERO)),
                "declined_overage_quantity": decimal_to_string(row.try_get::<Decimal, _>("declined_overage_quantity").unwrap_or(Decimal::ZERO)),
                "unit_label": row.try_get::<String, _>("unit_label").unwrap_or_else(|_| "unit".to_string()),
                "requires_patient_approval": row.try_get::<bool, _>("requires_patient_approval").unwrap_or(false),
            }));
        }
    }

    let total = subscriptions.len();
    Json(serde_json::json!({
        "items": subscriptions,
        "total": total,
    }))
    .into_response()
}

pub(super) const INSERT_PATIENT_PACKAGE_SQL: &str = r#"INSERT INTO patient_service_packages (
                patient_id, order_id, package_id, status, starts_on, ends_on,
                payer_contact_name, payer_contact_email, payer_contact_phone,
                payer_contact_relationship, portal_visible, notes, assigned_by,
                package_price_version_id, base_price_net_snapshot,
                base_price_vat_snapshot, base_price_gross_snapshot,
                currency_snapshot, tax_profile_id_snapshot
           )
           SELECT $1, $2, package.id, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13,
                  price.id,
                  COALESCE(price.base_price_net, package.base_price_net),
                  COALESCE(price.base_price_vat, package.base_price_vat),
                  COALESCE(price.base_price_gross, package.base_price_gross),
                  UPPER(COALESCE(price.currency, package.currency)),
                  CASE
                      WHEN price.id IS NOT NULL THEN price.tax_profile_id
                      ELSE package.tax_profile_id
                  END
           FROM service_packages package
           LEFT JOIN LATERAL (
               SELECT version.id, version.base_price_net, version.base_price_vat,
                      version.base_price_gross, version.currency, version.tax_profile_id
               FROM service_package_price_versions version
               WHERE version.package_id = package.id
                 AND version.valid_from <= COALESCE($5, CURRENT_DATE)
                 AND (version.valid_to IS NULL OR version.valid_to >= COALESCE($5, CURRENT_DATE))
               ORDER BY version.valid_from DESC, version.created_at DESC
               LIMIT 1
           ) price ON true
           WHERE package.id = $3
             AND package.is_active
             AND (
                   price.id IS NOT NULL
                   OR (
                       package.valid_from <= COALESCE($5, CURRENT_DATE)
                       AND (package.valid_to IS NULL OR package.valid_to >= COALESCE($5, CURRENT_DATE))
                   )
             )
           RETURNING id"#;

pub(super) fn subscription_notice_texts(
    kind: &str,
    title: &str,
    body: &str,
) -> (
    crate::patient_notice_language::Texts,
    crate::patient_notice_language::Texts,
) {
    use crate::patient_notice_language::Texts;
    match kind {
        "subscription_assigned" => (
            Texts::new("Neues Abonnement", "Новая подписка", "Нова підписка", title),
            Texts::new(
                "Ein Abonnement wurde Ihrem Portal hinzugefügt.",
                "Подписка добавлена в ваш портал.",
                "Підписку додано до вашого порталу.",
                body,
            ),
        ),
        "subscription_paused" => (
            Texts::new(
                "Abonnement pausiert",
                "Подписка приостановлена",
                "Підписку призупинено",
                title,
            ),
            Texts::new(
                "Ihr Abonnement ist pausiert.",
                "Ваша подписка приостановлена.",
                "Вашу підписку призупинено.",
                body,
            ),
        ),
        "subscription_ended" => (
            Texts::new(
                "Abonnement beendet",
                "Подписка завершена",
                "Підписку завершено",
                title,
            ),
            Texts::new(
                "Ihr Abonnement ist beendet.",
                "Ваша подписка завершена.",
                "Вашу підписку завершено.",
                body,
            ),
        ),
        _ => (Texts::same(title), Texts::same(body)),
    }
}

pub(super) async fn notify_patient_of_subscription(
    state: &AppState,
    patient_id: Uuid,
    package_id: Uuid,
    kind: &str,
    title: &str,
    body: &str,
) {
    let today = crate::app_time::today();
    let (title_texts, body_texts) = subscription_notice_texts(kind, title, body);
    let insert_sql = format!(
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, patient_id, params)
           SELECT pa.user_id, $3,
                  {title_sql},
                  {body_sql},
                  'service_package', $2, $1,
                  jsonb_build_object(
                      'package_name', (SELECT name FROM service_packages WHERE id = $2)
                  )
           FROM patient_assignments pa
           JOIN patients p ON p.id = pa.patient_id
           JOIN users u ON u.id = pa.user_id
           WHERE pa.patient_id = $1
             AND pa.revoked_at IS NULL
             AND p.is_active = true
             AND p.lifecycle_status = 'active'
             AND NOT (
                 pa.source = 'lead_guardian'
                 AND p.birth_date IS NOT NULL
                 AND p.birth_date <= ($6::date - INTERVAL '18 years')::date
             )
             AND u.is_active = true
             AND u.role = 'patient'
           RETURNING id, user_id"#,
        title_sql = crate::patient_notice_language::text_sql("$4", "u", "pa.patient_id"),
        body_sql = crate::patient_notice_language::text_sql("$5", "u", "pa.patient_id"),
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe::<&str>(&insert_sql))
        .bind(patient_id)
        .bind(package_id)
        .bind(kind)
        .bind(title_texts.to_json())
        .bind(body_texts.to_json())
        .bind(today)
        .fetch_all(&state.db)
        .await;
    let rows = match rows {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, kind, "notify patient of subscription");
            return;
        }
    };
    for row in rows {
        if let (Ok(notification_id), Ok(user_id)) = (
            row.try_get::<Uuid, _>("id"),
            row.try_get::<Uuid, _>("user_id"),
        ) {
            crate::realtime::publish_notification_event(
                state,
                user_id,
                "notification.created",
                Some(notification_id),
                serde_json::json!({ "entity_type": "service_package", "entity_id": package_id }),
            )
            .await;
        }
    }
}

pub(super) async fn assign_patient_service_package(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    Json(body): Json<AssignPatientPackageRequest>,
) -> axum::response::Response {
    if !can_manage_patient_packages(auth.role) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    if let Err(resp) = ensure_patient_access(&state, &auth, patient_id).await {
        return resp;
    }
    if let Err(resp) =
        crate::routes::patients::ensure_patient_processing_not_restricted(&state, patient_id).await
    {
        return resp;
    }
    match crate::routes::appointments::patient_denied_by_explicit_rule(
        &state, &auth, patient_id, true,
    )
    .await
    {
        Ok(false) => {}
        Ok(true) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let status = body.status.unwrap_or_else(|| "active".to_string());
    if !is_valid_patient_package_status(&status) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid package status");
    }
    let starts_on = match parse_optional_date(body.starts_on.as_deref(), "starts_on") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    let ends_on = match parse_optional_date(body.ends_on.as_deref(), "ends_on") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
    };
    if let (Some(starts_on), Some(ends_on)) = (starts_on, ends_on)
        && ends_on < starts_on
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "ends_on must not be before starts_on",
        );
    }
    if let Some(order_id) = body.order_id {
        let order_status = sqlx::query_scalar::<_, String>(
            "SELECT status FROM orders WHERE id = $1 AND patient_id = $2",
        )
        .bind(order_id)
        .bind(patient_id)
        .fetch_optional(&state.db)
        .await
        .unwrap_or(None);
        match order_status.as_deref() {
            None => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Order does not belong to patient",
                );
            }
            Some("completed" | "cancelled") => {
                return err(StatusCode::CONFLICT, "Order is closed");
            }
            Some(_) => {}
        }
    }

    let patient_notice = match (body.portal_visible.unwrap_or(true), status.as_str()) {
        (true, "active") => Some((
            "subscription_assigned",
            "Subscription assigned",
            "A subscription was added to your portal.",
        )),
        (true, "paused") => Some((
            "subscription_paused",
            "Subscription paused",
            "Your subscription is paused.",
        )),
        _ => None,
    };

    match sqlx::query(INSERT_PATIENT_PACKAGE_SQL)
        .bind(patient_id)
        .bind(body.order_id)
        .bind(body.package_id)
        .bind(status)
        .bind(starts_on)
        .bind(ends_on)
        .bind(normalize_optional(body.payer_contact_name.as_deref()))
        .bind(normalize_optional(body.payer_contact_email.as_deref()))
        .bind(normalize_optional(body.payer_contact_phone.as_deref()))
        .bind(normalize_optional(
            body.payer_contact_relationship.as_deref(),
        ))
        .bind(body.portal_visible.unwrap_or(true))
        .bind(normalize_optional(body.notes.as_deref()))
        .bind(auth.user_id)
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(row)) => {
            let patient_service_package_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
            crate::realtime::publish_patient_event(
                &state,
                Some(auth.user_id),
                "service_package.assigned",
                patient_id,
                serde_json::json!({
                    "patient_service_package_id": patient_service_package_id,
                    "package_id": body.package_id,
                }),
            )
            .await;
            if let Some((kind, title, text)) = patient_notice {
                notify_patient_of_subscription(
                    &state,
                    patient_id,
                    body.package_id,
                    kind,
                    title,
                    text,
                )
                .await;
            }
            Json(serde_json::json!({
                "id": patient_service_package_id,
                "patient_id": patient_id,
                "package_id": body.package_id,
            }))
            .into_response()
        }
        Ok(None) => err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Package has no active price for the package start date",
        ),
        Err(sqlx::Error::Database(db_error)) if db_error.code().as_deref() == Some("23503") => {
            err(StatusCode::UNPROCESSABLE_ENTITY, "Package not found")
        }
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, package_id = %body.package_id, "assign patient package");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to assign patient service package",
            )
        }
    }
}
