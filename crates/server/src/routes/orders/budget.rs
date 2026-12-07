//! Contract budget of an order (owner decision 2026-11-17).
//!
//! The order the client signed states a sum for GMED's own services. While
//! staff keep adding services the order must not silently run over it: the
//! order workspace, the service forms, the planning grid, the concierge form
//! and the new-invoice dialog show the contract sum, what is planned and what
//! is left. Nothing is ever blocked — the figures only warn.
//!
//! Only GMED's own services count (agency services, interpreter and
//! organisation fees, concierge sale prices: every line that is not a
//! pass-through). Provider, doctor and clinic costs re-billed at cost
//! (`is_cost_passthrough`, receipts, external invoices) never do.
//!
//! The contract sum is built from what the client signed, oldest first:
//!
//! * the signed single order (`orders.client_signed_terms`, the order's whole
//!   not-cancelled service list at the last client signature; it stays after a
//!   staff change reset the signature, as the last version the client signed)
//!   replaces everything signed before it;
//! * an accepted quote (Kostenvoranschlag signed by the client, or accepted by
//!   staff) signed later adds its lines by order line: a follow-up quote
//!   covers only the services not invoiced yet, so the lines signed before
//!   stay; a line it prices again takes the new price (a line already billed
//!   in part keeps the larger amount, the quote prices only its rest);
//! * approved order amendments (the agreed extra amount, `order_amendments`)
//!   whose order line is not in a signed version add their own-service amount.
//!
//! Without a client signature and without an accepted quote the order has no
//! contract sum.

use std::collections::{BTreeMap, HashMap};

use axum::{
    Json, Router,
    extract::{Extension, Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::get,
};
use chrono::{DateTime, Utc};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use rust_decimal::Decimal;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::money::{self, CommercialRounding, LineAmounts};
use crate::state::AppState;

pub(super) fn router() -> Router<AppState> {
    Router::new().route("/orders/{order_id}/budget", get(get_order_budget))
}

/// Net and gross of an amount of own services.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Amounts {
    pub net: Decimal,
    pub gross: Decimal,
}

impl Amounts {
    fn of(line: LineAmounts) -> Self {
        Self {
            net: line.net,
            gross: line.gross,
        }
    }

    fn add(&mut self, other: Amounts) {
        self.net += other.net;
        self.gross += other.gross;
    }
}

/// One own-service line of a signed version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SignedLine {
    /// The order line it names; `None` for a legacy quote line without one.
    pub order_line_id: Option<Uuid>,
    pub amounts: Amounts,
    /// Wording and unit price, to find the line a legacy quote line without
    /// an order line prices (`None` when unreadable).
    pub match_key: Option<String>,
}

/// What the client signed, in the order it was signed.
#[derive(Debug, Clone)]
pub(crate) enum SignedVersion {
    /// The signed single order: the whole service list at that signature.
    Order {
        signed_at: Option<DateTime<Utc>>,
        document_id: Option<Uuid>,
        lines: Vec<SignedLine>,
    },
    /// An accepted quote: the services it priced.
    Quote {
        quote_id: Uuid,
        quote_number: String,
        signed_at: Option<DateTime<Utc>>,
        lines: Vec<SignedLine>,
    },
}

impl SignedVersion {
    fn signed_at(&self) -> Option<DateTime<Utc>> {
        match self {
            Self::Order { signed_at, .. } | Self::Quote { signed_at, .. } => *signed_at,
        }
    }
}

/// An approved amendment of the order amount.
#[derive(Debug, Clone)]
pub(crate) struct ApprovedAmendment {
    /// The order line its approval created (if any and not cancelled).
    pub order_line_id: Option<Uuid>,
    /// Own-service amount: of its order line, or of the approved delta.
    pub amounts: Amounts,
    /// A pass-through amendment re-bills a cost and never counts.
    pub is_cost_passthrough: bool,
    pub decided_at: Option<DateTime<Utc>>,
}

/// The contract sum and the version it comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Contract {
    pub amounts: Amounts,
    /// `order_signature` or `quote`: the latest signed version used.
    pub source: &'static str,
    pub signed_at: Option<DateTime<Utc>>,
    pub document_id: Option<Uuid>,
    pub quote_number: Option<String>,
    /// Signed quotes overlaid on the basis.
    pub quotes: usize,
    /// Approved amendments added on top.
    pub amendments: usize,
}

/// The contract sum of an order from its signed versions and approved
/// amendments (see the module docs). `partly_billed` names order lines that
/// an invoice already billed (a later quote prices only their rest).
pub(crate) fn contract_sum(
    mut versions: Vec<SignedVersion>,
    amendments: &[ApprovedAmendment],
    partly_billed: &dyn Fn(Uuid) -> bool,
) -> Option<Contract> {
    if versions.is_empty() {
        return None;
    }
    // Oldest first; an unknown time sorts first. At the same instant the
    // order signature comes first and the quote is laid over it.
    versions.sort_by_key(|version| {
        (
            version.signed_at(),
            matches!(version, SignedVersion::Quote { .. }),
        )
    });
    let mut lines: BTreeMap<String, Amounts> = BTreeMap::new();
    // Match key of every counted line, for legacy quote lines without an
    // order line (QA verify2 D-F1).
    let mut match_keys: BTreeMap<String, String> = BTreeMap::new();
    let mut source = "order_signature";
    let mut signed_at = None;
    let mut document_id = None;
    let mut quote_number = None;
    let mut quotes = 0;
    let mut first_signed_at = None;
    for version in versions {
        if first_signed_at.is_none() {
            first_signed_at = version.signed_at();
        }
        match version {
            SignedVersion::Order {
                signed_at: at,
                document_id: document,
                lines: signed,
            } => {
                lines.clear();
                match_keys.clear();
                quotes = 0;
                for (index, line) in signed.into_iter().enumerate() {
                    let key = line
                        .order_line_id
                        .map_or_else(|| format!("order:{index}"), |id| id.to_string());
                    if let Some(match_key) = line.match_key {
                        match_keys.insert(key.clone(), match_key);
                    }
                    lines.insert(key, line.amounts);
                }
                source = "order_signature";
                signed_at = at;
                document_id = document;
                quote_number = None;
            }
            SignedVersion::Quote {
                quote_id,
                quote_number: number,
                signed_at: at,
                lines: signed,
            } => {
                // A quote line without an order line (legacy/seed quotes)
                // prices the counted line of the same wording and unit price,
                // each at most once. When one of them matches none, the
                // quote replaces what was signed before instead of adding to
                // it: the contract is never counted twice (QA verify2 D-F1).
                let mut taken: Vec<String> = Vec::new();
                let mut unlinked: Vec<Option<String>> = Vec::new();
                for line in signed.iter().filter(|line| line.order_line_id.is_none()) {
                    let found = line.match_key.as_ref().and_then(|wanted| {
                        match_keys
                            .iter()
                            .find(|(key, candidate)| *candidate == wanted && !taken.contains(*key))
                            .map(|(key, _)| key.clone())
                    });
                    if let Some(key) = &found {
                        taken.push(key.clone());
                    }
                    unlinked.push(found);
                }
                if unlinked.iter().any(Option::is_none) && !lines.is_empty() {
                    lines.clear();
                    match_keys.clear();
                    unlinked.iter_mut().for_each(|found| *found = None);
                }
                let mut unlinked = unlinked.into_iter();
                for (index, line) in signed.into_iter().enumerate() {
                    match line.order_line_id {
                        Some(id) => {
                            let key = id.to_string();
                            if let Some(match_key) = line.match_key {
                                match_keys.insert(key.clone(), match_key);
                            }
                            let amounts = match lines.get(&key) {
                                Some(previous)
                                    if partly_billed(id) && previous.gross > line.amounts.gross =>
                                {
                                    *previous
                                }
                                _ => line.amounts,
                            };
                            lines.insert(key, amounts);
                        }
                        None => {
                            let key = unlinked
                                .next()
                                .flatten()
                                .unwrap_or_else(|| format!("quote:{quote_id}:{index}"));
                            if let Some(match_key) = line.match_key {
                                match_keys.insert(key.clone(), match_key);
                            }
                            lines.insert(key, line.amounts);
                        }
                    }
                }
                quotes += 1;
                source = "quote";
                signed_at = at;
                document_id = None;
                quote_number = Some(number);
            }
        }
    }
    let mut total = Amounts::default();
    for amounts in lines.values() {
        total.add(*amounts);
    }
    let mut counted_amendments = 0;
    for amendment in amendments {
        if amendment.is_cost_passthrough {
            continue;
        }
        match amendment.order_line_id {
            // Signed with its line already.
            Some(id) if lines.contains_key(&id.to_string()) => continue,
            Some(_) => {}
            // A legacy amendment without a line: counted when decided after
            // the first signature (before it, the signed total had it).
            None => {
                let after_signature = match (amendment.decided_at, first_signed_at) {
                    (Some(decided), Some(signed)) => decided > signed,
                    _ => false,
                };
                if !after_signature {
                    continue;
                }
            }
        }
        total.add(amendment.amounts);
        counted_amendments += 1;
    }
    Some(Contract {
        amounts: Amounts {
            net: total.net.round_cents(),
            gross: total.gross.round_cents(),
        },
        source,
        signed_at,
        document_id,
        quote_number,
        quotes,
        amendments: counted_amendments,
    })
}

/// One billable, non-cancelled order service line considered for the planned
/// own-services sum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OrderBudgetServiceLine {
    pub is_basket_item: bool,
    pub is_cost_passthrough: bool,
    pub amounts: Amounts,
}

/// Sums the planned own-service amounts of an order.
///
/// Basket items (`basket_added_at IS NOT NULL`) are delivered billing actuals,
/// not part of the planned estimate (`order_service_total_gross`,
/// `contracts.rs`). Whenever the order has at least one non-cancelled
/// patient-billable planned service, basket items are excluded so recording
/// actuals in the basket never double-counts against the estimate. Orders
/// holding nothing but basket items keep summing them so their planned total
/// matches the basket-backed quote.
pub(crate) fn planned_own_service_amounts(
    lines: &[OrderBudgetServiceLine],
    has_planned_billable: bool,
) -> Amounts {
    let mut total = Amounts::default();
    for line in lines {
        if line.is_cost_passthrough || (has_planned_billable && line.is_basket_item) {
            continue;
        }
        total.add(line.amounts);
    }
    total
}

/// Visits that will add a treatment-organisation line when completed: the
/// pending medical visits beyond the units the order's lines still have.
/// Returns (visits not covered, units still free after the pending visits).
pub(crate) fn visit_coverage(
    organisation_units: Decimal,
    completed_visits: i64,
    pending_visits: i64,
) -> (i64, i64) {
    use rust_decimal::prelude::ToPrimitive;
    let unconsumed = (organisation_units.floor() - Decimal::from(completed_visits.max(0)))
        .max(Decimal::ZERO)
        .to_i64()
        .unwrap_or(i64::MAX);
    let pending = pending_visits.max(0);
    ((pending - unconsumed).max(0), (unconsumed - pending).max(0))
}

/// Own-service amounts of a stored line (`quantity`, `unit_price`,
/// `vat_rate`, `is_cost_passthrough`, optional `line_net` / `line_gross`);
/// `None` for a pass-through or unreadable line.
fn own_line_amounts(item: &Value) -> Option<Amounts> {
    if crate::money::json_line_pass_through(&item) {
        return None;
    }
    let decimal = |key: &str| -> Option<Decimal> {
        match item.get(key)? {
            Value::String(value) => value.trim().parse::<Decimal>().ok(),
            Value::Number(value) => value.to_string().parse::<Decimal>().ok(),
            _ => None,
        }
    };
    if let (Some(net), Some(gross)) = (decimal("line_net"), decimal("line_gross")) {
        return Some(Amounts { net, gross });
    }
    let quantity = decimal("quantity")?;
    let unit_price = decimal("unit_price")?;
    let vat_rate = decimal("vat_rate").unwrap_or(Decimal::ZERO);
    Some(Amounts::of(money::line_amounts(
        quantity,
        unit_price,
        vat_rate,
        money::json_discount_percent(item),
    )))
}

fn line_id(item: &Value, key: &str) -> Option<Uuid> {
    item.get(key)
        .and_then(Value::as_str)
        .and_then(|value| value.parse::<Uuid>().ok())
}

/// Wording (case and spacing ignored) and unit price of a stored line.
fn line_match_key(item: &Value) -> Option<String> {
    let description = item
        .get("description")
        .and_then(Value::as_str)?
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    if description.is_empty() {
        return None;
    }
    let unit_price = match item.get("unit_price")? {
        Value::String(value) => value.trim().parse::<Decimal>().ok(),
        Value::Number(value) => value.to_string().parse::<Decimal>().ok(),
        _ => None,
    }?;
    Some(format!("{description}|{}", unit_price.normalize()))
}

fn own_lines(items: &Value, id_key: &str) -> Vec<SignedLine> {
    items
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some(SignedLine {
                        order_line_id: line_id(item, id_key),
                        amounts: own_line_amounts(item)?,
                        match_key: line_match_key(item),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn money_value(value: Decimal) -> String {
    money::money_string(value)
}

/// Sums per-line net and gross of concierge services using the same rounding
/// model as `invoices/concierge_lines.rs` (VAT rounded per line, not on the
/// aggregate net).
fn concierge_planned_amounts(lines: &[(Decimal, Decimal)], vat_rate: Decimal) -> Amounts {
    let mut total = Amounts::default();
    for &(quantity, unit_price) in lines {
        let amounts = money::line_amounts(
            quantity.round_commercial(2),
            unit_price.round_cents(),
            vat_rate,
            Decimal::ZERO,
        );
        total.add(Amounts::of(amounts));
    }
    total
}

fn fail(error: sqlx::Error, order_id: Uuid, what: &str) -> axum::response::Response {
    tracing::error!(error = %error, order_id = %order_id, what, "load order budget");
    super::err(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Failed to load order budget",
    )
}

/// `GET /orders/{order_id}/budget`
async fn get_order_budget(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(order_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::OrdersView) {
        return response;
    }
    // Order sums belong to the full order view. The concierge, who reads
    // only the service part of the order, gets the totals for the concierge
    // service form (owner decision 2026-11-17): contract sum, planned,
    // remaining and over-by — no line prices, invoiced amounts or contract
    // details. The interpreter team lead stays out.
    let totals_only = auth.role == Role::Concierge;
    if !totals_only && let Err(response) = super::require_full_order_read(&auth) {
        return response;
    }
    if let Err(response) =
        super::ensure_order_access(&state, &auth, order_id, "Order not found").await
    {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return fail(error, order_id, "begin"),
    };
    if let Err(error) = sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await
    {
        return fail(error, order_id, "snapshot");
    }

    let order = match sqlx::query(
        r#"SELECT UPPER(currency) AS currency, client_signed_terms
           FROM orders WHERE id = $1"#,
    )
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return super::err(StatusCode::NOT_FOUND, "Order not found"),
        Err(error) => return fail(error, order_id, "order"),
    };
    let currency = order
        .try_get::<String, _>("currency")
        .unwrap_or_else(|_| "EUR".to_string());

    let mut versions = Vec::new();
    if let Some(terms) = order
        .try_get::<Option<Value>, _>("client_signed_terms")
        .unwrap_or_default()
    {
        let lines = own_lines(terms.get("lines").unwrap_or(&Value::Null), "id");
        // A snapshot without readable lines is no contract sum.
        let has_lines = terms
            .get("lines")
            .and_then(Value::as_array)
            .is_some_and(|lines| !lines.is_empty());
        if has_lines {
            versions.push(SignedVersion::Order {
                signed_at: terms
                    .get("signed_at")
                    .and_then(Value::as_str)
                    .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
                    .map(|value| value.with_timezone(&Utc)),
                document_id: line_id(&terms, "document_id"),
                lines,
            });
        }
    }

    // Accepted quotes, also those a later quote closed after acceptance (their
    // accepted version is kept in `quote_versions`).
    let quotes = match sqlx::query(
        r#"SELECT q.id, q.quote_number,
                  COALESCE(accepted.line_items, q.line_items) AS line_items,
                  COALESCE(accepted.created_at, q.updated_at) AS signed_at
           FROM quotes q
           LEFT JOIN LATERAL (
               SELECT version.line_items, version.created_at
               FROM quote_versions version
               WHERE version.quote_id = q.id AND version.status = 'accepted'
               ORDER BY version.created_at DESC, version.version_number DESC
               LIMIT 1
           ) accepted ON true
           WHERE q.order_id = $1
             AND (q.status = 'accepted'
                  OR (q.status = 'superseded' AND accepted.created_at IS NOT NULL))"#,
    )
    .bind(order_id)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(error) => return fail(error, order_id, "quotes"),
    };
    for row in &quotes {
        versions.push(SignedVersion::Quote {
            quote_id: row.try_get("id").unwrap_or_default(),
            quote_number: row.try_get("quote_number").unwrap_or_default(),
            signed_at: row.try_get("signed_at").ok(),
            lines: own_lines(
                &row.try_get::<Value, _>("line_items").unwrap_or(Value::Null),
                "source_order_leistung_id",
            ),
        });
    }

    // The order lines: the plan, and which are billed already.
    let services = match sqlx::query(
        r#"SELECT service.id, service.status, service.is_cost_passthrough,
                  service.patient_billable,
                  service.basket_added_at IS NOT NULL AS basket_item,
                  UPPER(service.currency) AS currency,
                  service.quantity, service.unit_price_snapshot, service.vat_rate_snapshot,
                  service.discount_percent,
                  COALESCE(
                      service.quantity > 0
                      AND service.quantity <= 1000000
                      AND service.unit_price_snapshot >= 0
                      AND service.unit_price_snapshot <= 9999999999.99
                      AND service.vat_rate_snapshot BETWEEN 0 AND 100
                      AND service.quantity * service.unit_price_snapshot <= 9999999999.99,
                      false
                  ) AS calculation_valid,
                  (service.status = 'invoiced' OR EXISTS (
                      SELECT 1 FROM invoice_order_line_allocations allocation
                      JOIN invoices invoice ON invoice.id = allocation.invoice_id
                      WHERE allocation.order_leistung_id = service.id
                        AND invoice.status NOT IN ('draft', 'cancelled')
                        AND (invoice.total_gross <= 0 OR invoice.credited_amount < invoice.total_gross)
                  )) AS billed
           FROM order_leistungen service
           WHERE service.order_id = $1"#,
    )
    .bind(order_id)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(error) => return fail(error, order_id, "services"),
    };
    let mut line_amounts_by_id: HashMap<Uuid, (bool, Amounts)> = HashMap::new();
    let mut billed_lines = std::collections::HashSet::new();
    let mut has_planned_billable = false;
    let mut eligible_lines: Vec<OrderBudgetServiceLine> = Vec::new();
    for row in &services {
        let id: Uuid = row.try_get("id").unwrap_or_default();
        let cancelled = row
            .try_get::<String, _>("status")
            .is_ok_and(|status| status == "cancelled");
        let basket_item = row.try_get::<bool, _>("basket_item").unwrap_or(false);
        let passthrough = row
            .try_get::<bool, _>("is_cost_passthrough")
            .unwrap_or(false);
        let valid = row.try_get::<bool, _>("calculation_valid").unwrap_or(false)
            && row
                .try_get::<String, _>("currency")
                .is_ok_and(|value| value == currency);
        if row.try_get::<bool, _>("billed").unwrap_or(false) {
            billed_lines.insert(id);
        }
        // «Erfasst, nicht berechnen»: work done, nothing owed — no part of
        // the money the budget compares with the contract sum.
        let billable = row.try_get::<bool, _>("patient_billable").unwrap_or(true);
        if !cancelled && billable && !basket_item {
            has_planned_billable = true;
        }
        if cancelled || !valid || !billable {
            continue;
        }
        let amounts = Amounts::of(money::line_amounts(
            row.try_get("quantity").unwrap_or(Decimal::ZERO),
            row.try_get("unit_price_snapshot").unwrap_or(Decimal::ZERO),
            if passthrough {
                Decimal::ZERO
            } else {
                row.try_get("vat_rate_snapshot").unwrap_or(Decimal::ZERO)
            },
            row.try_get("discount_percent").unwrap_or(Decimal::ZERO),
        ));
        line_amounts_by_id.insert(id, (passthrough, amounts));
        eligible_lines.push(OrderBudgetServiceLine {
            is_basket_item: basket_item,
            is_cost_passthrough: passthrough,
            amounts,
        });
    }
    let planned_services = planned_own_service_amounts(&eligible_lines, has_planned_billable);

    let amendment_rows = match sqlx::query(
        r#"SELECT amendment.delta_amount, amendment.vat_rate, amendment.is_cost_passthrough,
                  amendment.decided_at, UPPER(amendment.currency) AS currency,
                  line.id AS line_id
           FROM order_amendments amendment
           LEFT JOIN order_leistungen line
                  ON line.source_order_amendment_id = amendment.id
                 AND line.status <> 'cancelled'
           WHERE amendment.order_id = $1 AND amendment.status = 'approved'"#,
    )
    .bind(order_id)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(error) => return fail(error, order_id, "amendments"),
    };
    let amendments = amendment_rows
        .iter()
        .filter(|row| {
            row.try_get::<String, _>("currency")
                .is_ok_and(|value| value == currency)
        })
        .map(|row| {
            let line = row
                .try_get::<Option<Uuid>, _>("line_id")
                .unwrap_or_default();
            let delta = row
                .try_get::<Decimal, _>("delta_amount")
                .unwrap_or(Decimal::ZERO);
            let rate = row
                .try_get::<Option<Decimal>, _>("vat_rate")
                .unwrap_or_default()
                .unwrap_or(Decimal::ZERO);
            let (line_passthrough, amounts) = line
                .and_then(|id| line_amounts_by_id.get(&id).copied())
                .unwrap_or((
                    false,
                    Amounts {
                        net: money::net_for_gross(delta, rate),
                        gross: delta.round_cents(),
                    },
                ));
            ApprovedAmendment {
                order_line_id: line,
                amounts,
                is_cost_passthrough: line_passthrough
                    || row
                        .try_get::<bool, _>("is_cost_passthrough")
                        .unwrap_or(false),
                decided_at: row.try_get("decided_at").unwrap_or_default(),
            }
        })
        .collect::<Vec<_>>();

    // Concierge services at their sale price, VAT of GMED's default tax
    // profile per line like their invoice lines (`invoices/concierge_lines.rs`).
    // Services billed via a linked supplier receipt at cost are excluded
    // (one billing path per concierge cost, QA D-02).
    let concierge_vat_rate = match sqlx::query_scalar::<_, Decimal>(
        r#"SELECT vat_rate FROM tax_profiles
           WHERE is_default AND is_active
             AND valid_from <= CURRENT_DATE
             AND (valid_to IS NULL OR valid_to >= CURRENT_DATE)
           ORDER BY valid_from DESC
           LIMIT 1"#,
    )
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(rate) => rate.unwrap_or(Decimal::ZERO).round_commercial(2),
        Err(error) => return fail(error, order_id, "concierge vat rate"),
    };
    let concierge_rows = match sqlx::query_as::<_, (Decimal, Decimal)>(
        r#"SELECT service.quantity, service.unit_price
           FROM concierge_services service
           LEFT JOIN appointments appointment ON appointment.id = service.appointment_id
           WHERE COALESCE(service.order_id, appointment.order_id) = $1
             AND service.status <> 'cancelled'
             AND service.billing_status NOT IN ('waived', 'reversed')
             AND service.unit_price IS NOT NULL
             AND service.unit_price > 0
             AND service.quantity > 0
             AND UPPER(service.currency) = $2
             AND NOT EXISTS (
                 SELECT 1
                 FROM concierge_receipt_services receipt_service
                 JOIN external_invoices external
                   ON external.id = receipt_service.external_invoice_id
                  AND external.status <> 'cancelled'
                 JOIN external_invoice_patient_invoice_allocations allocation
                   ON allocation.external_invoice_id = receipt_service.external_invoice_id
                  AND allocation.reversed_at IS NULL
                 JOIN invoices rebilling ON rebilling.id = allocation.patient_invoice_id
                 WHERE receipt_service.concierge_service_id = service.id
                   AND rebilling.status <> 'cancelled'
                   AND NOT (rebilling.total_gross > 0
                            AND COALESCE(rebilling.credited_amount, 0) >= rebilling.total_gross)
             )"#,
    )
    .bind(order_id)
    .bind(&currency)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(error) => return fail(error, order_id, "concierge"),
    };
    let concierge_amounts = concierge_planned_amounts(&concierge_rows, concierge_vat_rate);

    // Medical visits add a treatment-organisation line when completed, unless
    // a line of the order already has a unit for them (`appointments.rs`).
    let visits = match sqlx::query(
        r#"SELECT
               (SELECT COALESCE(SUM(line.quantity), 0)
                FROM order_leistungen line
                LEFT JOIN agency_service_catalog catalog ON catalog.id = line.agency_service_id
                WHERE line.order_id = $1
                  AND line.status <> 'cancelled'
                  AND line.patient_billable
                  AND line.source_service_group_id IS NULL
                  AND (
                      line.basket_added_at IS NULL
                      OR NOT EXISTS (
                          SELECT 1 FROM order_leistungen planned
                          WHERE planned.order_id = line.order_id
                            AND planned.basket_added_at IS NULL
                            AND planned.status <> 'cancelled'
                            AND planned.patient_billable
                      )
                  )
                  AND COALESCE(line.agency_service_key_snapshot, catalog.service_key)
                      = 'treatment_organization') AS units,
               (SELECT COUNT(*) FROM appointments appointment
                WHERE appointment.order_id = $1
                  AND appointment.appointment_type = 'medical'
                  AND appointment.status = 'completed') AS completed,
               -- A visit with a line of its own («Добавить в смету») delivers
               -- that line on completion and adds no fee; a linked
               -- treatment-organisation line is among the units above.
               (SELECT COUNT(*) FROM appointments appointment
                WHERE appointment.order_id = $1
                  AND appointment.appointment_type = 'medical'
                  AND appointment.status NOT IN ('completed', 'cancelled')
                  AND NOT EXISTS (
                      SELECT 1
                      FROM order_leistungen own
                      LEFT JOIN agency_service_catalog own_catalog
                             ON own_catalog.id = own.agency_service_id
                      WHERE own.source_medical_appointment_id = appointment.id
                        AND own.status <> 'cancelled'
                        AND NOT (own.source_service_group_id IS NULL
                                 AND COALESCE(own.agency_service_key_snapshot,
                                              own_catalog.service_key)
                                     IS NOT DISTINCT FROM 'treatment_organization')
                  )) AS pending,
               fee.unit_price, fee.vat_rate, UPPER(fee.currency) AS currency
           FROM (SELECT 1) one
           LEFT JOIN LATERAL (
               SELECT COALESCE(price.unit_price, catalog.unit_price) AS unit_price,
                      COALESCE(price.currency, catalog.currency) AS currency,
                      COALESCE(price.vat_rate, catalog.vat_rate) AS vat_rate
               FROM agency_service_catalog catalog
               LEFT JOIN LATERAL (
                   SELECT version.unit_price, version.currency, version.vat_rate
                   FROM agency_service_price_versions version
                   WHERE version.agency_service_id = catalog.id
                     AND version.valid_from <= CURRENT_DATE
                     AND (version.valid_to IS NULL OR version.valid_to >= CURRENT_DATE)
                   ORDER BY version.valid_from DESC, version.created_at DESC
                   LIMIT 1
               ) price ON true
               WHERE catalog.service_key = 'treatment_organization'
                 AND catalog.is_active = true
               ORDER BY catalog.created_at DESC
               LIMIT 1
           ) fee ON true"#,
    )
    .bind(order_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(error) => return fail(error, order_id, "visits"),
    };
    let visit_fee = match (
        visits
            .try_get::<Option<Decimal>, _>("unit_price")
            .unwrap_or_default(),
        visits
            .try_get::<Option<String>, _>("currency")
            .unwrap_or_default(),
    ) {
        (Some(price), Some(fee_currency)) if fee_currency == currency && price > Decimal::ZERO => {
            Some(Amounts::of(money::line_amounts(
                Decimal::ONE,
                price,
                visits
                    .try_get::<Option<Decimal>, _>("vat_rate")
                    .unwrap_or_default()
                    .unwrap_or(Decimal::ZERO),
                Decimal::ZERO,
            )))
        }
        _ => None,
    };
    let (uncovered_visits, free_visit_units) = visit_coverage(
        visits.try_get("units").unwrap_or(Decimal::ZERO),
        visits.try_get("completed").unwrap_or(0),
        visits.try_get("pending").unwrap_or(0),
    );
    // Part of the plan (see below).
    let mut planned_visits = Amounts::default();
    if let Some(fee) = visit_fee {
        planned_visits = Amounts {
            net: fee.net * Decimal::from(uncovered_visits),
            gross: fee.gross * Decimal::from(uncovered_visits),
        };
    }

    // Own services billed by issued invoices (advances are payments on
    // account; pass-through and re-billed lines are costs), less line-level
    // credit notes where present and any remaining legacy credit notes pro rata.
    let settled = match sqlx::query(
        r#"WITH line_credits AS (
               SELECT transaction.invoice_id,
                      NULLIF(credited.value ->> 'invoice_line_index', '')::INTEGER AS invoice_line_index,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note' THEN 1 ELSE -1 END
                                   * COALESCE(NULLIF(credited.value ->> 'line_net', '')::NUMERIC, 0)), 0) AS amount_net,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note' THEN 1 ELSE -1 END
                                   * COALESCE(NULLIF(credited.value ->> 'line_gross', '')::NUMERIC, 0)), 0) AS amount_gross
               FROM invoice_credit_note_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               CROSS JOIN LATERAL jsonb_array_elements(transaction.line_items) AS credited(value)
               WHERE (
                   invoice.order_id = $1
                   OR (
                       invoice.order_id IS NULL
                       AND EXISTS (
                           SELECT 1 FROM invoice_service_billings billing
                           WHERE billing.invoice_id = invoice.id
                             AND billing.order_id = $1
                       )
                   )
               )
                 AND UPPER(invoice.currency) = $2
                 AND transaction.line_items IS NOT NULL
                 AND jsonb_typeof(transaction.line_items) = 'array'
               GROUP BY 1, 2
           ), line_credit_totals AS (
               SELECT transaction.invoice_id,
                      COALESCE(SUM(CASE WHEN transaction.transaction_type = 'credit_note'
                                        THEN transaction.amount_gross ELSE -transaction.amount_gross END), 0) AS amount_gross
               FROM invoice_credit_note_transactions transaction
               JOIN invoices invoice ON invoice.id = transaction.invoice_id
               WHERE (
                   invoice.order_id = $1
                   OR (
                       invoice.order_id IS NULL
                       AND EXISTS (
                           SELECT 1 FROM invoice_service_billings billing
                           WHERE billing.invoice_id = invoice.id
                             AND billing.order_id = $1
                       )
                   )
               )
                 AND UPPER(invoice.currency) = $2
                 AND transaction.line_items IS NOT NULL
               GROUP BY transaction.invoice_id
           ), own_lines AS (
               SELECT invoice.id,
                      invoice.total_gross,
                      GREATEST(invoice.credited_amount - COALESCE(lct.amount_gross, 0), 0) AS legacy_credited_gross,
                      COALESCE(NULLIF(line.value ->> 'line_net', '')::NUMERIC, 0) AS line_net,
                      COALESCE(NULLIF(line.value ->> 'line_gross', '')::NUMERIC, 0) AS line_gross,
                      COALESCE(lc.amount_net, 0) AS credited_net,
                      COALESCE(lc.amount_gross, 0) AS credited_gross
               FROM invoices invoice
               CROSS JOIN LATERAL jsonb_array_elements(
                   CASE WHEN jsonb_typeof(invoice.line_items) = 'array'
                        THEN invoice.line_items ELSE '[]'::jsonb END
               ) WITH ORDINALITY AS line(value, position)
               LEFT JOIN line_credit_totals lct ON lct.invoice_id = invoice.id
               LEFT JOIN line_credits lc
                      ON lc.invoice_id = invoice.id
                     AND lc.invoice_line_index = (line.position - 1)::INTEGER
               WHERE (
                   invoice.order_id = $1
                   OR (
                       invoice.order_id IS NULL
                       AND EXISTS (
                           SELECT 1 FROM invoice_service_billings billing
                           WHERE billing.invoice_id = invoice.id
                             AND billing.order_id = $1
                             AND billing.invoice_line_index = (line.position - 1)::INTEGER
                       )
                   )
               )
                 AND UPPER(invoice.currency) = $2
                 AND invoice.invoice_type <> 'advance'
                 AND invoice.status IN ('sent', 'partially_paid', 'paid', 'overdue')
                 AND NOT COALESCE((line.value ->> 'is_cost_passthrough')::BOOLEAN, false)
                 AND COALESCE(line.value ->> 'source', '') <> 'external_invoice'
           )
           SELECT id,
                  COALESCE(SUM(CASE WHEN line_net < 0 THEN line_net
                      ELSE GREATEST(
                          CASE WHEN total_gross > 0
                               THEN line_net * GREATEST(total_gross - legacy_credited_gross, 0) / total_gross
                               ELSE line_net END - credited_net,
                          0
                      ) END), 0) AS net,
                  COALESCE(SUM(CASE WHEN line_gross < 0 THEN line_gross
                      ELSE GREATEST(
                          CASE WHEN total_gross > 0
                               THEN line_gross * GREATEST(total_gross - legacy_credited_gross, 0) / total_gross
                               ELSE line_gross END - credited_gross,
                          0
                      ) END), 0) AS gross
           FROM own_lines
           GROUP BY id"#,
    )
    .bind(order_id)
    .bind(&currency)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(error) => return fail(error, order_id, "invoiced"),
    };
    let advance = match sqlx::query(
        r#"WITH advance_own AS (
               -- Paid advance money on own services not set off yet: billed
               -- to the client already (QA3 B S3). An advance covers own
               -- services first (owner 2026-11-14); what a settlement
               -- invoice deducted is counted there.
               SELECT advance.id,
                      COALESCE(SUM(COALESCE(NULLIF(line.value ->> 'line_net', '')::NUMERIC, 0)), 0) AS net,
                      COALESCE(SUM(COALESCE(NULLIF(line.value ->> 'line_gross', '')::NUMERIC, 0)), 0) AS gross,
                      LEAST(advance.paid_amount, advance.total_gross - advance.credited_amount)
                          - COALESCE((SELECT SUM(allocation.amount_gross)
                                      FROM invoice_prepayment_allocations allocation
                                      WHERE allocation.advance_invoice_id = advance.id), 0)
                          AS unapplied_paid
               FROM invoices advance
               CROSS JOIN LATERAL jsonb_array_elements(
                   CASE WHEN jsonb_typeof(advance.line_items) = 'array'
                        THEN advance.line_items ELSE '[]'::jsonb END
               ) AS line(value)
               WHERE advance.order_id = $1
                 AND UPPER(advance.currency) = $2
                 AND advance.invoice_type = 'advance'
                 AND advance.status IN ('sent', 'partially_paid', 'paid', 'overdue')
                 AND NOT COALESCE((line.value ->> 'is_cost_passthrough')::BOOLEAN, false)
               GROUP BY advance.id, advance.paid_amount, advance.total_gross, advance.credited_amount
           ), advance_billed AS (
               SELECT LEAST(GREATEST(unapplied_paid, 0), gross) AS gross,
                      CASE WHEN gross > 0
                           THEN net * LEAST(GREATEST(unapplied_paid, 0), gross) / gross
                           ELSE 0 END AS net
               FROM advance_own
           )
           SELECT COALESCE(SUM(net), 0) AS net, COALESCE(SUM(gross), 0) AS gross
           FROM advance_billed"#,
    )
    .bind(order_id)
    .bind(&currency)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(error) => return fail(error, order_id, "invoiced advances"),
    };
    if let Err(error) = tx.commit().await {
        return fail(error, order_id, "commit");
    }

    let contract = contract_sum(versions, &amendments, &|id| billed_lines.contains(&id));
    let mut planned = planned_services;
    planned.add(concierge_amounts);
    // Pending medical visits beyond the order's treatment-organisation units
    // count with the fee their completion adds (`appointments.rs`), the same
    // way the planning grid projects them before they are created: creating
    // the visits never takes the amount back out (QA 2026-11-30 D-4). A
    // completed visit's own line then replaces its estimate.
    planned.add(planned_visits);
    let amounts_of = |row: &sqlx::postgres::PgRow| Amounts {
        net: row.try_get::<Decimal, _>("net").unwrap_or(Decimal::ZERO),
        gross: row.try_get::<Decimal, _>("gross").unwrap_or(Decimal::ZERO),
    };
    let settled = settled
        .iter()
        .filter_map(|row| Some((row.try_get::<Uuid, _>("id").ok()?, amounts_of(row))))
        .collect::<Vec<_>>();
    // Paid advance money the issued settlement invoices take (the release of
    // a final sets it off, an interim waits for it): billed once, not as the
    // advance and again as the invoice it covers. An advance covers own
    // services first (owner 2026-11-14).
    let settled_ids = settled.iter().map(|(id, _)| *id).collect::<Vec<_>>();
    let advance_shares = match crate::routes::invoices::advance_application::advance_credit_shares(
        &state.db,
        &settled_ids,
    )
    .await
    {
        Ok(shares) => shares,
        Err(error) => return fail(error, order_id, "advance shares"),
    };
    let covered_gross = settled
        .iter()
        .map(|(id, own)| {
            advance_shares
                .get(id)
                .copied()
                .unwrap_or(Decimal::ZERO)
                .min(own.gross)
                .max(Decimal::ZERO)
        })
        .sum::<Decimal>();
    let mut settled_total = Amounts::default();
    for (_, own) in &settled {
        settled_total.add(*own);
    }
    let (invoiced, open_advance) =
        invoiced_with_advances(settled_total, amounts_of(&advance), covered_gross);
    if totals_only {
        return Json(totals_payload(
            order_id,
            &currency,
            contract.as_ref(),
            planned,
            concierge_vat_rate,
        ))
        .into_response();
    }
    let mut payload = budget_payload(
        order_id,
        &currency,
        contract.as_ref(),
        planned,
        invoiced,
        BudgetParts {
            services: planned_services,
            concierge: concierge_amounts,
            visits: planned_visits,
            uncovered_visits,
            free_visit_units,
            visit_fee,
            concierge_vat_rate,
        },
    );
    // The part of the invoiced figure that is advance money no issued invoice
    // takes yet: the next settlement invoice uses it up before it adds to the
    // figure (the new-invoice dialog projects with it).
    payload["invoiced_own_services_advance_gross"] = json!(money_value(open_advance.gross));
    Json(payload).into_response()
}

/// Own services billed so far, and the part of that figure that is paid
/// advance money no issued settlement invoice takes yet. `covered_gross` is
/// the advance money the issued invoices take for their own services: it is
/// counted with those invoices, not a second time as the advance (owner
/// 2026-11-28: «Превышение» beside every paid advance and its interim).
pub(crate) fn invoiced_with_advances(
    settled: Amounts,
    advance: Amounts,
    covered_gross: Decimal,
) -> (Amounts, Amounts) {
    let open_gross = (advance.gross - covered_gross.max(Decimal::ZERO)).max(Decimal::ZERO);
    let open_advance = Amounts {
        net: if advance.gross > Decimal::ZERO {
            (advance.net * open_gross / advance.gross).round_cents()
        } else {
            Decimal::ZERO
        },
        gross: open_gross.round_cents(),
    };
    let invoiced = Amounts {
        net: (settled.net.round_cents() + open_advance.net).round_cents(),
        gross: (settled.gross.round_cents() + open_advance.gross).round_cents(),
    };
    (invoiced, open_advance)
}

/// How the planned own-service amount is made up.
pub(crate) struct BudgetParts {
    pub services: Amounts,
    pub concierge: Amounts,
    pub visits: Amounts,
    pub uncovered_visits: i64,
    pub free_visit_units: i64,
    pub visit_fee: Option<Amounts>,
    pub concierge_vat_rate: Decimal,
}

pub(crate) fn budget_payload(
    order_id: Uuid,
    currency: &str,
    contract: Option<&Contract>,
    planned: Amounts,
    invoiced: Amounts,
    parts: BudgetParts,
) -> Value {
    // Each invoice rounds the VAT of its own lines (owner rule), so a line
    // split over invoices may pass the contract gross by cents while the nets
    // agree: the comparison follows the nets, a gross below the contract only
    // by that rounding is no overrun (QA3 A S3-4 / D S3-1).
    let remaining = contract.map(|contract| {
        let net = contract.amounts.net - planned.net;
        let gross = contract.amounts.gross - planned.gross;
        Amounts {
            net,
            gross: if net >= Decimal::ZERO && gross < Decimal::ZERO && gross >= Decimal::new(-5, 2)
            {
                Decimal::ZERO
            } else {
                gross
            },
        }
    });
    let over_by = remaining
        .filter(|remaining| remaining.gross < Decimal::ZERO)
        .map(|remaining| Amounts {
            net: (-remaining.net).max(Decimal::ZERO),
            gross: -remaining.gross,
        });
    json!({
        "order_id": order_id,
        "currency": currency,
        "contract": contract.map(|contract| json!({
            "source": contract.source,
            "signed_at": contract.signed_at.map(|value| value.to_rfc3339()),
            "document_id": contract.document_id,
            "quote_number": contract.quote_number,
            "quotes": contract.quotes,
            "amendments": contract.amendments,
        })),
        "contract_own_services_net": contract.map(|contract| money_value(contract.amounts.net)),
        "contract_own_services_gross": contract.map(|contract| money_value(contract.amounts.gross)),
        "planned_own_services_net": money_value(planned.net),
        "planned_own_services_gross": money_value(planned.gross),
        "invoiced_own_services_net": money_value(invoiced.net),
        "invoiced_own_services_gross": money_value(invoiced.gross),
        "remaining_net": remaining.map(|value| money_value(value.net)),
        "remaining_gross": remaining.map(|value| money_value(value.gross)),
        "over_by_net": over_by.map(|value| money_value(value.net)),
        "over_by_gross": over_by.map(|value| money_value(value.gross)),
        "planned_parts": {
            "services_gross": money_value(parts.services.gross),
            "concierge_gross": money_value(parts.concierge.gross),
            "pending_visits_fee_gross": money_value(parts.visits.gross),
            "pending_visits_uncovered": parts.uncovered_visits,
        },
        // For projections of an action before it is saved.
        "free_visit_units": parts.free_visit_units,
        "visit_fee_net": parts.visit_fee.map(|fee| money_value(fee.net)),
        "visit_fee_gross": parts.visit_fee.map(|fee| money_value(fee.gross)),
        "concierge_vat_rate": money_value(parts.concierge_vat_rate),
    })
}

/// The fields the concierge reads: an allowlist built on its own, so a field
/// added to [`budget_payload`] never reaches the concierge by accident. The
/// VAT rate of concierge sale prices lets the form project the service being
/// entered; it is a tax rate, not a price.
pub(crate) fn totals_payload(
    order_id: Uuid,
    currency: &str,
    contract: Option<&Contract>,
    planned: Amounts,
    concierge_vat_rate: Decimal,
) -> Value {
    let full = budget_payload(
        order_id,
        currency,
        contract,
        planned,
        Amounts::default(),
        BudgetParts {
            services: Amounts::default(),
            concierge: Amounts::default(),
            visits: Amounts::default(),
            uncovered_visits: 0,
            free_visit_units: 0,
            visit_fee: None,
            concierge_vat_rate,
        },
    );
    let mut totals = serde_json::Map::new();
    for key in TOTALS_FIELDS {
        totals.insert(key.to_string(), full[key].clone());
    }
    Value::Object(totals)
}

/// What [`totals_payload`] returns.
pub(crate) const TOTALS_FIELDS: [&str; 11] = [
    "order_id",
    "currency",
    "contract_own_services_net",
    "contract_own_services_gross",
    "planned_own_services_net",
    "planned_own_services_gross",
    "remaining_net",
    "remaining_gross",
    "over_by_net",
    "over_by_gross",
    "concierge_vat_rate",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_paid_advance_and_the_invoice_it_covers_are_billed_once() {
        let amounts = |net: i64, gross: i64| Amounts {
            net: Decimal::from(net),
            gross: Decimal::from(gross),
        };
        // No settlement invoice yet: the paid advance is what was billed.
        assert_eq!(
            invoiced_with_advances(Amounts::default(), amounts(1000, 1190), Decimal::ZERO),
            (amounts(1000, 1190), amounts(1000, 1190))
        );
        // An interim over the whole advance: the advance is inside it.
        assert_eq!(
            invoiced_with_advances(
                amounts(3000, 3570),
                amounts(1000, 1190),
                Decimal::from(1190)
            ),
            (amounts(3000, 3570), Amounts::default())
        );
        // A smaller interim takes a part; the rest of the advance still counts.
        assert_eq!(
            invoiced_with_advances(amounts(500, 595), amounts(1000, 1190), Decimal::from(595)),
            (amounts(1000, 1190), amounts(500, 595))
        );
        // Never below the issued invoices, whatever the cover says.
        assert_eq!(
            invoiced_with_advances(amounts(500, 595), amounts(100, 119), Decimal::from(595)),
            (amounts(500, 595), Amounts::default())
        );
    }

    fn amounts(net: i64, gross: i64) -> Amounts {
        Amounts {
            net: Decimal::from(net),
            gross: Decimal::from(gross),
        }
    }

    fn at(seconds: i64) -> Option<DateTime<Utc>> {
        DateTime::from_timestamp(1_800_000_000 + seconds, 0)
    }

    fn line(id: Uuid, net: i64, gross: i64) -> SignedLine {
        SignedLine {
            order_line_id: Some(id),
            amounts: amounts(net, gross),
            match_key: None,
        }
    }

    fn legacy(id: Option<Uuid>, key: &str, net: i64, gross: i64) -> SignedLine {
        SignedLine {
            order_line_id: id,
            amounts: amounts(net, gross),
            match_key: Some(key.to_string()),
        }
    }

    /// QA verify2 D-F1: a client-signature snapshot older than an accepted
    /// legacy quote whose lines name no order line counts the contract once.
    #[test]
    fn legacy_quote_lines_price_the_signed_line_of_the_same_wording() {
        let a = Uuid::new_v4();
        let contract = contract_sum(
            vec![
                SignedVersion::Order {
                    signed_at: at(0),
                    document_id: None,
                    lines: vec![legacy(Some(a), "treatment package|1000", 1000, 1000)],
                },
                SignedVersion::Quote {
                    quote_id: Uuid::new_v4(),
                    quote_number: "QU-1".into(),
                    signed_at: at(1),
                    lines: vec![legacy(None, "treatment package|1000", 1000, 1000)],
                },
            ],
            &[],
            &|_| false,
        )
        .unwrap();
        assert_eq!(contract.amounts, amounts(1000, 1000));

        // A line it cannot match: the quote replaces, never adds.
        let contract = contract_sum(
            vec![
                SignedVersion::Order {
                    signed_at: at(0),
                    document_id: None,
                    lines: vec![
                        legacy(Some(a), "treatment package|1000", 1000, 1000),
                        legacy(Some(Uuid::new_v4()), "transfer|50", 50, 50),
                    ],
                },
                SignedVersion::Quote {
                    quote_id: Uuid::new_v4(),
                    quote_number: "QU-1".into(),
                    signed_at: at(1),
                    lines: vec![
                        legacy(None, "treatment package|1000", 1000, 1000),
                        legacy(None, "behandlungspaket|1200", 1200, 1200),
                    ],
                },
            ],
            &[],
            &|_| false,
        )
        .unwrap();
        assert_eq!(contract.amounts, amounts(2200, 2200));

        // Two equal lines are matched one to one.
        let contract = contract_sum(
            vec![
                SignedVersion::Order {
                    signed_at: at(0),
                    document_id: None,
                    lines: vec![
                        legacy(Some(a), "visit|100", 100, 100),
                        legacy(Some(Uuid::new_v4()), "visit|100", 100, 100),
                    ],
                },
                SignedVersion::Quote {
                    quote_id: Uuid::new_v4(),
                    quote_number: "QU-1".into(),
                    signed_at: at(1),
                    lines: vec![
                        legacy(None, "visit|100", 100, 100),
                        legacy(None, "visit|100", 100, 100),
                    ],
                },
            ],
            &[],
            &|_| false,
        )
        .unwrap();
        assert_eq!(contract.amounts, amounts(200, 200));

        // An unlinked quote with nothing signed before still counts.
        let contract = contract_sum(
            vec![SignedVersion::Quote {
                quote_id: Uuid::new_v4(),
                quote_number: "QU-1".into(),
                signed_at: at(1),
                lines: vec![legacy(None, "visit|100", 100, 100)],
            }],
            &[],
            &|_| false,
        )
        .unwrap();
        assert_eq!(contract.amounts, amounts(100, 100));
        assert_eq!(
            line_match_key(
                &json!({"description": " Treatment   Package ", "unit_price": "1000.00"})
            ),
            Some("treatment package|1000".to_string())
        );
    }

    #[test]
    fn no_signed_version_has_no_contract() {
        assert_eq!(contract_sum(Vec::new(), &[], &|_| false), None);
    }

    #[test]
    fn signed_order_counts_its_own_lines() {
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let contract = contract_sum(
            vec![SignedVersion::Order {
                signed_at: at(0),
                document_id: None,
                lines: vec![line(a, 1000, 1190), line(b, 500, 595)],
            }],
            &[],
            &|_| false,
        )
        .unwrap();
        assert_eq!(contract.amounts, amounts(1500, 1785));
        assert_eq!(contract.source, "order_signature");
    }

    #[test]
    fn own_line_amounts_skip_passthrough() {
        let own = json!({"quantity": "2", "unit_price": "100", "vat_rate": "19",
                         "is_cost_passthrough": false});
        let passthrough = json!({"quantity": "1", "unit_price": "900", "vat_rate": "0",
                                 "is_cost_passthrough": true});
        assert_eq!(own_line_amounts(&own), Some(amounts(200, 238)));
        assert_eq!(own_line_amounts(&passthrough), None);
        let lines = own_lines(&json!([own, passthrough]), "id");
        assert_eq!(lines.len(), 1);
    }

    #[test]
    fn follow_up_quote_adds_to_the_signed_order() {
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let contract = contract_sum(
            vec![
                SignedVersion::Quote {
                    quote_id: Uuid::new_v4(),
                    quote_number: "KV-2".into(),
                    signed_at: at(100),
                    lines: vec![line(b, 300, 357)],
                },
                SignedVersion::Order {
                    signed_at: at(0),
                    document_id: None,
                    lines: vec![line(a, 1000, 1190)],
                },
            ],
            &[],
            &|_| false,
        )
        .unwrap();
        assert_eq!(contract.amounts, amounts(1300, 1547));
        assert_eq!(contract.source, "quote");
        assert_eq!(contract.quote_number.as_deref(), Some("KV-2"));
    }

    #[test]
    fn later_order_signature_replaces_earlier_quotes() {
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let contract = contract_sum(
            vec![
                SignedVersion::Quote {
                    quote_id: Uuid::new_v4(),
                    quote_number: "KV-1".into(),
                    signed_at: at(0),
                    lines: vec![line(a, 1000, 1190), line(b, 300, 357)],
                },
                SignedVersion::Order {
                    signed_at: at(50),
                    document_id: None,
                    lines: vec![line(a, 800, 952)],
                },
            ],
            &[],
            &|_| false,
        )
        .unwrap();
        assert_eq!(contract.amounts, amounts(800, 952));
    }

    #[test]
    fn requote_of_a_partly_billed_line_keeps_the_larger_amount() {
        let a = Uuid::new_v4();
        let versions = vec![
            SignedVersion::Order {
                signed_at: at(0),
                document_id: None,
                lines: vec![line(a, 1000, 1190)],
            },
            SignedVersion::Quote {
                quote_id: Uuid::new_v4(),
                quote_number: "KV-3".into(),
                signed_at: at(10),
                lines: vec![line(a, 400, 476)],
            },
        ];
        let billed = contract_sum(versions.clone(), &[], &|_| true).unwrap();
        assert_eq!(billed.amounts, amounts(1000, 1190));
        let repriced = contract_sum(versions, &[], &|_| false).unwrap();
        assert_eq!(repriced.amounts, amounts(400, 476));
    }

    #[test]
    fn approved_amendments_add_unless_signed_or_passthrough() {
        let (a, extra, signed_extra) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let contract = contract_sum(
            vec![SignedVersion::Order {
                signed_at: at(0),
                document_id: None,
                lines: vec![line(a, 1000, 1190), line(signed_extra, 100, 119)],
            }],
            &[
                ApprovedAmendment {
                    order_line_id: Some(extra),
                    amounts: amounts(200, 238),
                    is_cost_passthrough: false,
                    decided_at: at(5),
                },
                ApprovedAmendment {
                    order_line_id: Some(signed_extra),
                    amounts: amounts(100, 119),
                    is_cost_passthrough: false,
                    decided_at: at(-5),
                },
                ApprovedAmendment {
                    order_line_id: Some(Uuid::new_v4()),
                    amounts: amounts(700, 700),
                    is_cost_passthrough: true,
                    decided_at: at(5),
                },
                // Legacy amendment without a line, decided before signing.
                ApprovedAmendment {
                    order_line_id: None,
                    amounts: amounts(50, 50),
                    is_cost_passthrough: false,
                    decided_at: at(-10),
                },
                // ... and one decided after.
                ApprovedAmendment {
                    order_line_id: None,
                    amounts: amounts(60, 60),
                    is_cost_passthrough: false,
                    decided_at: at(10),
                },
            ],
            &|_| false,
        )
        .unwrap();
        assert_eq!(contract.amounts, amounts(1360, 1607));
        assert_eq!(contract.amendments, 2);
    }

    #[test]
    fn visit_coverage_counts_pending_visits_beyond_free_units() {
        // 3 units, 1 visit done, 4 pending: 2 units free, 2 visits uncovered.
        assert_eq!(visit_coverage(Decimal::from(3), 1, 4), (2, 0));
        // 5 units, 1 done, 2 pending: 2 still free afterwards.
        assert_eq!(visit_coverage(Decimal::from(5), 1, 2), (0, 2));
        assert_eq!(visit_coverage(Decimal::ZERO, 3, 0), (0, 0));
    }

    #[test]
    fn payload_reports_remaining_and_overrun() {
        let contract = Contract {
            amounts: amounts(1700, 2000),
            source: "order_signature",
            signed_at: None,
            document_id: None,
            quote_number: None,
            quotes: 0,
            amendments: 0,
        };
        let parts = || BudgetParts {
            services: Amounts::default(),
            concierge: Amounts::default(),
            visits: Amounts::default(),
            uncovered_visits: 0,
            free_visit_units: 0,
            visit_fee: None,
            concierge_vat_rate: Decimal::from(19),
        };
        let within = budget_payload(
            Uuid::nil(),
            "EUR",
            Some(&contract),
            amounts(1550, 1850),
            Amounts::default(),
            parts(),
        );
        assert_eq!(within["remaining_gross"], "150");
        assert_eq!(within["over_by_gross"], Value::Null);
        let over = budget_payload(
            Uuid::nil(),
            "EUR",
            Some(&contract),
            amounts(1800, 2100),
            Amounts::default(),
            parts(),
        );
        assert_eq!(over["remaining_gross"], "-100");
        assert_eq!(over["over_by_gross"], "100");
        assert_eq!(over["over_by_net"], "100");
        let none = budget_payload(
            Uuid::nil(),
            "EUR",
            None,
            amounts(1800, 2100),
            Amounts::default(),
            parts(),
        );
        assert_eq!(none["contract_own_services_gross"], Value::Null);
        assert_eq!(none["remaining_gross"], Value::Null);
    }

    #[test]
    fn concierge_planned_amounts_rounds_vat_per_line() {
        // Two 0.5h services at 95 EUR with 19% VAT:
        // Each line: net 47.50, VAT round(9.025) = 9.03, gross 56.53.
        // Per-line sum: net 95.00, gross 113.06 (aggregate VAT would give 113.05).
        let total = concierge_planned_amounts(
            &[
                (Decimal::new(5, 1), Decimal::from(95)),
                (Decimal::new(5, 1), Decimal::from(95)),
            ],
            Decimal::from(19),
        );
        assert_eq!(total.net, Decimal::from(95));
        assert_eq!(total.gross, Decimal::new(11306, 2));
    }

    #[test]
    fn planned_own_services_exclude_basket_actuals_when_planned_services_exist() {
        let entry =
            |is_basket_item: bool, is_cost_passthrough: bool, net: i64, gross_cents: i64| {
                OrderBudgetServiceLine {
                    is_basket_item,
                    is_cost_passthrough,
                    amounts: Amounts {
                        net: Decimal::from(net),
                        gross: Decimal::new(gross_cents, 2),
                    },
                }
            };
        // Exact A-20261117-0012 scenario: 3 planned own services (285.60 +
        // 428.40 + 238.00 = 952.00) alongside 2 basket actuals (428.40 +
        // 238.00 = 666.40) and a pass-through line.
        let lines = vec![
            entry(false, false, 240, 28560),
            entry(false, false, 360, 42840),
            entry(false, false, 200, 23800),
            entry(false, true, 500, 50000),
            entry(true, false, 360, 42840),
            entry(true, false, 200, 23800),
            entry(true, true, 150, 15000),
        ];
        let total = planned_own_service_amounts(&lines, true);
        assert_eq!(total.net, Decimal::from(800));
        assert_eq!(total.gross, Decimal::new(95200, 2));
    }

    #[test]
    fn planned_own_services_count_basket_items_on_basket_only_order() {
        let lines = vec![
            OrderBudgetServiceLine {
                is_basket_item: true,
                is_cost_passthrough: false,
                amounts: Amounts {
                    net: Decimal::from(360),
                    gross: Decimal::new(42840, 2),
                },
            },
            OrderBudgetServiceLine {
                is_basket_item: true,
                is_cost_passthrough: false,
                amounts: Amounts {
                    net: Decimal::from(200),
                    gross: Decimal::new(23800, 2),
                },
            },
            OrderBudgetServiceLine {
                is_basket_item: true,
                is_cost_passthrough: true,
                amounts: Amounts {
                    net: Decimal::from(500),
                    gross: Decimal::new(50000, 2),
                },
            },
        ];
        let total = planned_own_service_amounts(&lines, false);
        assert_eq!(total.net, Decimal::from(560));
        assert_eq!(total.gross, Decimal::new(66640, 2));
    }
}
