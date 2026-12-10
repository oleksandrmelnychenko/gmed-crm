//! The client's signature of an order covers the terms it was given for (QA
//! C3-01, 2026-10-12).
//!
//! The terms are what the client agrees to with the single order
//! (Einzelauftrag): the not cancelled services (description, quantity, unit
//! price, VAT rate, pass-through), the programme period, the prepayment and
//! the gross total (`order_client_terms` in the database; on a repeat draft
//! also the purpose and the contract, which its documents print). A staff edit
//! that changes them — a service added or changed in the lead wizard or the
//! order workspace, a wizard line removed, a service cancelled in the order
//! workspace, the programme period moved, the prepayment changed — works like
//! this:
//!
//! * the order row is locked and its terms are read before the change;
//! * after the change the terms are read again; when they differ, the order
//!   records `client_terms_changed_at` (order documents generated before it
//!   are outdated and no longer count as the signed version);
//! * when the client had signed the order, the change is refused with 409
//!   `order_signed_terms_change` (the signed and the new total in German
//!   format, for the confirmation) unless the request confirms the reset; with
//!   the confirmation the client's and GMED's order signatures are reset in the
//!   same transaction and audited (`reset_order_client_signature`).
//!
//! Billing actuals — hours of an approved interpreter report, a completed
//! appointment, an approved amendment — do not pass through here: they keep
//! the signature, and the order shows the signed total next to the current
//! one. So does billing work on such a line or on a delivered, approved or
//! invoiced one ([`BILLING_ACTUAL_LINE_SQL`]): its storno (with or without a
//! credit note), its discount or VAT, a split of a delivered quantity — a
//! billing correction, not a change of what the client signed (PROD
//! 2026-12-10: the storno of a wrongly billed interpreter report line reset a
//! signed order). Such a change neither resets the signature nor outdates the
//! order documents (`client_terms_changed_at`).

use std::collections::HashMap;

use axum::{Json, http::StatusCode, response::IntoResponse};
use rust_decimal::Decimal;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use crate::audit;

/// Error code of a refused change of signed terms.
pub(crate) const SIGNED_TERMS_CHANGE: &str = "order_signed_terms_change";

/// SQL condition on an `order_leistungen` row aliased `line`, read before the
/// change: the line is a billing actual, not a planned service of the signed
/// terms — delivered, approved or invoiced, billed from an interpreter report
/// or an amendment, a basket item, or added keeping the signature. Cancelling
/// it or changing its discount keeps the order signatures and documents
/// ([`keep_signature_for_actual`] instead of [`settle`]).
pub(crate) const BILLING_ACTUAL_LINE_SQL: &str = r#"(
    line.status IN ('delivered', 'approved', 'invoiced')
    OR line.delivered_at IS NOT NULL
    OR line.source_interpreter_report_id IS NOT NULL
    OR line.source_order_amendment_id IS NOT NULL
    OR line.basket_added_at IS NOT NULL
    OR line.added_keeping_signature_at IS NOT NULL
)"#;

/// Error code of a refused `keep_signature` before execution (QA 2026-12-08,
/// T1-06): only a service added in execution or closure keeps the signature.
pub(crate) const KEEP_SIGNATURE_PHASE: &str = "order_keep_signature_phase";

/// The refusal of `keep_signature` outside execution and closure
/// ([`TermsBefore::allows_keep_signature_on_add`]).
pub(crate) fn keep_signature_phase_refusal() -> axum::response::Response {
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": KEEP_SIGNATURE_PHASE,
            "message": "A service keeps the client's signature only when it is added in execution or closure; reset the signature or cancel",
        })),
    )
        .into_response()
}

/// The order before a staff edit, read under its row lock.
pub(crate) struct TermsBefore {
    terms: Value,
    signed_patient: bool,
    signed_agency: bool,
    signed_terms: Option<Value>,
    /// What counts as signed when the signature has no recorded version (an
    /// order signed before the rule): the terms before this change without
    /// the billing actuals added since the signature — an approved
    /// interpreter report, a completed visit, an approved amendment never
    /// were part of what the client signed (QA 2026-11-30 D-5).
    recorded_terms: Value,
    currency: String,
    phase: String,
}

impl TermsBefore {
    pub(crate) fn is_signed_patient(&self) -> bool {
        self.signed_patient
    }

    /// Operational additions that preserve an existing client signature are
    /// only permitted once the order has entered execution or closure.
    pub(crate) fn allows_keep_signature_on_add(&self) -> bool {
        matches!(self.phase.as_str(), "execution" | "closure")
    }
}

/// What the edit did to the client's signature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TermsChange {
    /// The terms are the same (also: nothing was written).
    Unchanged,
    /// The terms changed on an order the client had not signed.
    Changed,
    /// The terms of a signed order changed with the confirmation: the order
    /// signatures were reset.
    SignatureReset,
}

impl TermsChange {
    pub(crate) fn signature_reset(self) -> bool {
        self == Self::SignatureReset
    }
}

/// Locks the order and reads its terms before an edit. `None`: no such order.
pub(crate) async fn lock_before(
    conn: &mut PgConnection,
    order_id: Uuid,
) -> Result<Option<TermsBefore>, sqlx::Error> {
    let row = sqlx::query(
        r#"SELECT signed_patient, signed_agency, client_signed_terms,
                  UPPER(currency) AS currency,
                  COALESCE(phase, 'intake') AS phase,
                  order_client_terms(id) AS terms
           FROM orders
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(order_id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let terms: Value = row.try_get("terms").unwrap_or(Value::Null);
    let signed_patient = row.try_get("signed_patient").unwrap_or(false);
    let signed_terms: Option<Value> = row.try_get("client_signed_terms").unwrap_or_default();
    let recorded_terms = if signed_patient && signed_terms.is_none() {
        terms_without_actuals(conn, order_id, &terms).await?
    } else {
        terms.clone()
    };
    Ok(Some(TermsBefore {
        terms,
        signed_patient,
        signed_agency: row.try_get("signed_agency").unwrap_or(false),
        signed_terms,
        recorded_terms,
        currency: row
            .try_get::<String, _>("currency")
            .unwrap_or_else(|_| "EUR".to_string()),
        phase: row
            .try_get::<String, _>("phase")
            .unwrap_or_else(|_| "intake".to_string()),
    }))
}

/// `terms` without the lines billing actuals added after the order's
/// signature (an approved interpreter report, a completed visit, an approved
/// amendment) and their gross in the total. Staff edits of a signed order
/// pass through [`settle`] and reset the signature, so a line created after
/// the signature on a still signed order comes from such actuals; without a
/// signature time only interpreter-report and amendment lines are known to be
/// actuals.
async fn terms_without_actuals(
    conn: &mut PgConnection,
    order_id: Uuid,
    terms: &Value,
) -> Result<Value, sqlx::Error> {
    sqlx::query_scalar::<_, Value>(
        r#"WITH signed AS (
               SELECT COALESCE(signed_patient_at, signed_at) AS signed_time
               FROM orders WHERE id = $1
           ),
           actual AS (
               SELECT line.id,
                      order_line_net(line.quantity, line.unit_price_snapshot, line.discount_percent)
                      + CASE WHEN line.is_cost_passthrough THEN 0
                             ELSE ROUND(order_line_net(line.quantity, line.unit_price_snapshot,
                                                       line.discount_percent)
                                        * line.vat_rate_snapshot / 100, 2)
                        END AS gross
               FROM order_leistungen line
               CROSS JOIN signed
               WHERE line.order_id = $1
                 AND line.status <> 'cancelled'
                 AND (
                     ((line.source_interpreter_report_id IS NOT NULL
                       OR line.source_order_amendment_id IS NOT NULL)
                      AND (signed.signed_time IS NULL OR line.created_at > signed.signed_time))
                     OR (line.source_medical_appointment_id IS NOT NULL
                         AND line.created_at > signed.signed_time)
                 )
           )
           SELECT CASE
               WHEN NOT EXISTS (SELECT 1 FROM actual) THEN $2::jsonb
               ELSE $2::jsonb
                    || jsonb_build_object(
                        'lines', COALESCE((
                            SELECT jsonb_agg(item.value ORDER BY item.position)
                            FROM jsonb_array_elements(COALESCE($2::jsonb -> 'lines', '[]'::jsonb))
                                 WITH ORDINALITY AS item(value, position)
                            WHERE NOT EXISTS (
                                SELECT 1 FROM actual WHERE actual.id::text = item.value ->> 'id'
                            )
                        ), '[]'::jsonb))
                    || CASE
                        WHEN jsonb_typeof($2::jsonb -> 'total_gross') = 'number'
                            THEN jsonb_build_object(
                                'total_gross',
                                ($2::jsonb ->> 'total_gross')::numeric
                                    - (SELECT COALESCE(SUM(gross), 0) FROM actual))
                        ELSE '{}'::jsonb
                    END
           END"#,
    )
    .bind(order_id)
    .bind(terms)
    .fetch_one(conn)
    .await
}

fn amount_of(terms: &Value, key: &str) -> Option<Decimal> {
    let total: Option<Decimal> = match terms.get(key)? {
        Value::Number(number) => number.to_string().parse().ok(),
        Value::String(text) => text.parse().ok(),
        _ => None,
    };
    total.map(|amount| amount.normalize())
}

fn total_of(terms: Option<&Value>) -> Option<Decimal> {
    amount_of(terms?, "total_gross")
}

/// How an order line counts towards the order total, by id: billed to the
/// patient, a basket item (`order_service_total_gross`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LineFlags {
    billable: bool,
    basket: bool,
}

/// The gross of GMED's own services in a signed version: its lines without
/// the pass-through costs (durchlaufende Posten), which the contract sum does
/// not limit (owner 2026-11-17). Counted like its total
/// (`order_service_total_gross`): lines billed to the patient, basket items
/// only without a planned line; a line no longer stored counts as planned.
/// The budget deviation of a signed order counts only these (QA 2026-12-08,
/// T1-23). `None` without lines or with an unreadable quantity or price.
fn own_total_of(terms: Option<&Value>, flags: &HashMap<Uuid, LineFlags>) -> Option<Decimal> {
    let lines = terms?.get("lines")?.as_array()?;
    let number = |line: &Value, key: &str| -> Option<Decimal> {
        match line.get(key)? {
            Value::Number(number) => number.to_string().parse().ok(),
            Value::String(text) => text.trim().replace(',', ".").parse().ok(),
            _ => None,
        }
    };
    let line_flags = |line: &Value| {
        line.get("id")
            .and_then(Value::as_str)
            .and_then(|id| id.parse::<Uuid>().ok())
            .and_then(|id| flags.get(&id).copied())
            .unwrap_or(LineFlags {
                billable: true,
                basket: false,
            })
    };
    let has_planned = lines.iter().any(|line| {
        let flags = line_flags(line);
        flags.billable && !flags.basket
    });
    let mut total = Decimal::ZERO;
    for line in lines {
        let flags = line_flags(line);
        if crate::money::json_line_pass_through(line)
            || !flags.billable
            || (has_planned && flags.basket)
        {
            continue;
        }
        total += crate::money::line_amounts(
            number(line, "quantity")?,
            number(line, "unit_price")?,
            number(line, "vat_rate").unwrap_or_default(),
            crate::money::json_discount_percent(line),
        )
        .gross;
    }
    Some(total.normalize())
}

/// The own-services gross of the signed version: the recorded one, or (an
/// order signed before the rule) the terms before this change without the
/// billing actuals.
async fn signed_own_total(
    conn: &mut PgConnection,
    before: &TermsBefore,
) -> Result<Option<Decimal>, sqlx::Error> {
    let terms = before
        .signed_terms
        .as_ref()
        .unwrap_or(&before.recorded_terms);
    let ids: Vec<Uuid> = terms
        .get("lines")
        .and_then(Value::as_array)
        .map(|lines| {
            lines
                .iter()
                .filter_map(|line| line.get("id")?.as_str()?.parse().ok())
                .collect()
        })
        .unwrap_or_default();
    let mut flags = HashMap::new();
    if !ids.is_empty() {
        let rows = sqlx::query(
            r#"SELECT id, patient_billable, basket_added_at IS NOT NULL AS basket
               FROM order_leistungen
               WHERE id = ANY($1)"#,
        )
        .bind(&ids)
        .fetch_all(conn)
        .await?;
        for row in rows {
            flags.insert(
                row.try_get::<Uuid, _>("id")?,
                LineFlags {
                    billable: row.try_get("patient_billable").unwrap_or(true),
                    basket: row.try_get("basket").unwrap_or(false),
                },
            );
        }
    }
    Ok(own_total_of(Some(terms), &flags))
}

/// The own-services gross of the order as it stands: `order_service_total_gross`
/// without the pass-through lines — the services billed to the patient, basket
/// items only on an order without planned services — so it never exceeds the
/// new total next to it (QA 2026-12-08, T1-23). `None` without a line.
async fn current_own_total(
    conn: &mut PgConnection,
    order_id: Uuid,
) -> Result<Option<Decimal>, sqlx::Error> {
    sqlx::query_scalar::<_, Option<Decimal>>(
        r#"SELECT CASE
                      WHEN COUNT(*) = 0 THEN NULL
                      ELSE COALESCE(SUM(
                          order_line_net(service.quantity, service.unit_price_snapshot,
                                         service.discount_percent)
                          + ROUND(order_line_net(service.quantity, service.unit_price_snapshot,
                                                 service.discount_percent)
                                  * service.vat_rate_snapshot / 100, 2)
                      ) FILTER (WHERE NOT service.is_cost_passthrough), 0)
                  END
           FROM order_leistungen service
           WHERE service.order_id = $1
             AND service.status <> 'cancelled'
             AND service.patient_billable
             AND (
                 service.basket_added_at IS NULL
                 OR NOT EXISTS (
                     SELECT 1 FROM order_leistungen planned
                     WHERE planned.order_id = $1
                       AND planned.basket_added_at IS NULL
                       AND planned.status <> 'cancelled'
                       AND planned.patient_billable
                 )
             )"#,
    )
    .bind(order_id)
    .fetch_one(conn)
    .await
    .map(|total| total.map(|value| value.normalize()))
}

fn money_label(value: Option<Decimal>, currency: &str) -> String {
    value
        .map(|amount| crate::order_document_texts::format_money_de(amount, currency))
        .unwrap_or_else(|| "—".to_string())
}

/// The refusal of a change of signed terms without the confirmation. The
/// labels are placeholders of the translated message ("889,15 €").
fn signed_terms_change_refusal(
    signed_total: Option<Decimal>,
    new_total: Option<Decimal>,
    own_totals: (Option<Decimal>, Option<Decimal>),
    currency: &str,
    signed_at: Option<&Value>,
    difference: &TermsDifference,
) -> axum::response::Response {
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": SIGNED_TERMS_CHANGE,
            "message": "The client signed this order; changing its services, period or prepayment resets the signature and needs a new signed order document. Confirm with confirm_signature_reset",
            "signed_total": signed_total.map(|value| value.to_string()),
            "new_total": new_total.map(|value| value.to_string()),
            "signed_own_total": own_totals.0.map(|value| value.to_string()),
            "new_own_total": own_totals.1.map(|value| value.to_string()),
            "signed_total_label": money_label(signed_total, currency),
            "new_total_label": money_label(new_total, currency),
            "signed_at": signed_at.cloned().unwrap_or(Value::Null),
            "changed_terms": difference.changed,
            "signed_prepayment_label": money_label(difference.signed_prepayment, currency),
            "new_prepayment_label": money_label(difference.new_prepayment, currency),
        })),
    )
        .into_response()
}

/// What differs from the signed version: the totals alone do not say it when
/// the prepayment, the period or a neutral line swap changed (QA 2026-11-01,
/// R3-4).
#[derive(Default)]
struct TermsDifference {
    /// `services`, `period`, `prepayment`, `purpose`, `contract`.
    changed: Vec<&'static str>,
    signed_prepayment: Option<Decimal>,
    new_prepayment: Option<Decimal>,
}

/// jsonb compares numbers by value, like [`matches_signed_terms`]. A key the
/// signed version does not have (signed before the prepayment rule) is compared
/// with the terms right before this change.
async fn terms_difference(
    conn: &mut PgConnection,
    before: &TermsBefore,
    after: &Value,
) -> Result<TermsDifference, sqlx::Error> {
    let base = match before.signed_terms.as_ref() {
        Some(signed) if signed.get("lines").is_some() => {
            let mut base = before.terms.clone();
            if let (Some(base), Some(signed)) = (base.as_object_mut(), signed.as_object()) {
                base.extend(signed.clone());
            }
            base
        }
        _ => before.terms.clone(),
    };
    let keys = sqlx::query_scalar::<_, String>(
        r#"SELECT base.key
           FROM jsonb_each($1::jsonb) AS base(key, value)
           WHERE base.key IN (
                     'date_from', 'date_to', 'lines', 'prepayment_required',
                     'prepayment_amount', 'prepayment_due_at', 'needs_description',
                     'contract_id'
                 )
             AND base.value IS DISTINCT FROM $2::jsonb -> base.key"#,
    )
    .bind(&base)
    .bind(after)
    .fetch_all(conn)
    .await?;
    let mut changed = Vec::new();
    for key in &keys {
        let category = match key.as_str() {
            "lines" => "services",
            "date_from" | "date_to" => "period",
            "needs_description" => "purpose",
            "contract_id" => "contract",
            _ => "prepayment",
        };
        if !changed.contains(&category) {
            changed.push(category);
        }
    }
    let prepayment_of = |terms: &Value| amount_of(terms, "prepayment_amount");
    Ok(TermsDifference {
        changed,
        signed_prepayment: prepayment_of(&base),
        new_prepayment: prepayment_of(after),
    })
}

/// The terms equal the signed version. Only the keys of the terms count: the
/// version also records when and by which document it was signed, and one
/// signed before the prepayment rule has no prepayment keys. jsonb compares
/// numbers by value (1 = 1.00).
async fn matches_signed_terms(
    conn: &mut PgConnection,
    terms: &Value,
    signed: &Value,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar::<_, bool>(
        r#"SELECT ($2::jsonb ? 'lines') AND NOT EXISTS (
               SELECT 1
               FROM jsonb_each($2::jsonb) AS signed(key, value)
               WHERE signed.key IN (
                         'date_from', 'date_to', 'currency', 'total_gross', 'lines',
                         'prepayment_required', 'prepayment_amount', 'prepayment_due_at',
                         'needs_description', 'contract_id'
                     )
                 AND signed.value IS DISTINCT FROM $1::jsonb -> signed.key
           )"#,
    )
    .bind(terms)
    .bind(signed)
    .fetch_one(conn)
    .await
}

/// Compares the terms after an edit with `before` (same transaction, the
/// order row still locked). See the module documentation.
pub(crate) async fn settle(
    conn: &mut PgConnection,
    order_id: Uuid,
    before: &TermsBefore,
    confirmed: bool,
    actor: Option<Uuid>,
    source: &str,
) -> Result<TermsChange, TermsError> {
    let row = sqlx::query(
        r#"SELECT order_client_terms($1) AS terms,
                  order_client_terms($1) IS DISTINCT FROM $2::jsonb AS changed"#,
    )
    .bind(order_id)
    .bind(&before.terms)
    .fetch_one(&mut *conn)
    .await
    .map_err(TermsError::Database)?;
    if !row.try_get::<bool, _>("changed").unwrap_or(false) {
        return Ok(TermsChange::Unchanged);
    }
    let after: Value = row.try_get("terms").unwrap_or(Value::Null);
    // The edit led back to what the client signed (a line added by actuals was
    // removed): nothing the signature covers changed (QA 2026-10-31, R3-3).
    if before.signed_patient
        && let Some(signed) = before
            .signed_terms
            .as_ref()
            .or(Some(&before.recorded_terms))
        && matches_signed_terms(conn, &after, signed)
            .await
            .map_err(TermsError::Database)?
    {
        return Ok(TermsChange::Unchanged);
    }
    let new_total = total_of(Some(&after));
    // The signed version: recorded at the signature, or (orders signed before
    // the rule without a record) the terms right before this change without
    // the billing actuals added since.
    let signed_total =
        total_of(before.signed_terms.as_ref()).or_else(|| total_of(Some(&before.recorded_terms)));

    if before.signed_patient && !confirmed {
        let difference = terms_difference(conn, before, &after)
            .await
            .map_err(TermsError::Database)?;
        return Err(TermsError::Refused(signed_terms_change_refusal(
            signed_total,
            new_total,
            (
                signed_own_total(conn, before)
                    .await
                    .map_err(TermsError::Database)?,
                current_own_total(conn, order_id)
                    .await
                    .map_err(TermsError::Database)?,
            ),
            &before.currency,
            before
                .signed_terms
                .as_ref()
                .and_then(|terms| terms.get("signed_at")),
            &difference,
        )));
    }

    let reset = before.signed_patient;
    sqlx::query(
        r#"UPDATE orders
           SET client_terms_changed_at = clock_timestamp(),
               client_terms_changed_by = $2,
               client_signed_terms = CASE
                   WHEN $3 AND client_signed_terms IS NULL
                       THEN $4::jsonb || jsonb_build_object(
                           'signed_at', COALESCE(signed_patient_at, signed_at),
                           'recorded_at_change', true)
                   ELSE client_signed_terms
               END,
               signed_patient = CASE WHEN $3 THEN false ELSE signed_patient END,
               signed_agency = CASE WHEN $3 THEN false ELSE signed_agency END,
               signed_patient_at = CASE WHEN $3 THEN NULL ELSE signed_patient_at END,
               signed_agency_at = CASE WHEN $3 THEN NULL ELSE signed_agency_at END,
               signed_at = CASE WHEN $3 THEN NULL ELSE signed_at END,
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(order_id)
    .bind(actor)
    .bind(reset)
    .bind(&before.recorded_terms)
    .execute(&mut *conn)
    .await
    .map_err(TermsError::Database)?;

    if !reset {
        return Ok(TermsChange::Changed);
    }
    audit::write_in_transaction(
        conn,
        &audit::domain_event(
            "reset_order_client_signature",
            actor,
            "order",
            Some(order_id),
            json!({
                "source": source,
                "reason": "terms_changed",
                "signed_total": signed_total.map(|value| value.to_string()),
                "new_total": new_total.map(|value| value.to_string()),
                "previous_signed_patient": before.signed_patient,
                "previous_signed_agency": before.signed_agency,
                "signed_terms": before.signed_terms,
                "previous_terms": before.terms,
                "new_terms": after,
            }),
        ),
    )
    .await
    .map_err(TermsError::Database)?;
    Ok(TermsChange::SignatureReset)
}

/// Preserves the client's and GMED's existing signatures when an operational
/// service is added in progress without re-signing the whole order. Ensures the
/// original signed total remains snapshotted in `client_signed_terms` next to
/// the updated `total_estimated`, and writes a transaction-coupled audit event.
pub(crate) async fn preserve_signature_for_added_service(
    conn: &mut PgConnection,
    order_id: Uuid,
    before: &TermsBefore,
    actor: Option<Uuid>,
    service_id: Uuid,
) -> Result<(), sqlx::Error> {
    keep_signature_for_actual(
        conn,
        order_id,
        before,
        actor,
        service_id,
        "keep_order_client_signature_on_service_add",
    )
    .await
}

/// Keeps the order signatures through a billing actual — a basket item
/// added, changed or removed (client requirement 2026-12-01): a delivered
/// fact is no change of the terms the client signed. Like
/// [`preserve_signature_for_added_service`], audited as `action`.
pub(crate) async fn keep_signature_for_actual(
    conn: &mut PgConnection,
    order_id: Uuid,
    before: &TermsBefore,
    actor: Option<Uuid>,
    service_id: Uuid,
    action: &str,
) -> Result<(), sqlx::Error> {
    if !before.signed_patient {
        return Ok(());
    }
    let after: Value = sqlx::query_scalar("SELECT order_client_terms($1)")
        .bind(order_id)
        .fetch_one(&mut *conn)
        .await?;
    let signed_total =
        total_of(before.signed_terms.as_ref()).or_else(|| total_of(Some(&before.recorded_terms)));
    let new_total = total_of(Some(&after));

    if before.signed_terms.is_none() {
        sqlx::query(
            r#"UPDATE orders
               SET client_signed_terms = $2::jsonb || jsonb_build_object(
                       'signed_at', COALESCE(signed_patient_at, signed_at),
                       'recorded_at_change', true),
                   updated_at = now()
               WHERE id = $1
                 AND client_signed_terms IS NULL"#,
        )
        .bind(order_id)
        .bind(&before.recorded_terms)
        .execute(&mut *conn)
        .await?;
    }

    audit::write_in_transaction(
        conn,
        &audit::domain_event(
            action,
            actor,
            "order",
            Some(order_id),
            json!({
                "service_id": service_id,
                "signed_total": signed_total.map(|value| value.to_string()),
                "new_total": new_total.map(|value| value.to_string()),
            }),
        ),
    )
    .await?;
    Ok(())
}

/// Why `settle` stopped the edit.
pub(crate) enum TermsError {
    /// A change of signed terms without the confirmation (409); the caller
    /// returns it and drops its transaction, so nothing is written.
    Refused(axum::response::Response),
    Database(sqlx::Error),
}

/// The client signature part of an order payload: the version the client
/// signed and whether changes made since wait for a new signature.
pub(crate) fn signature_payload(
    signed_patient: bool,
    signed_terms: Option<&Value>,
    terms_changed_at: Option<chrono::DateTime<chrono::Utc>>,
) -> Value {
    let signed_at = signed_terms
        .and_then(|terms| terms.get("signed_at"))
        .cloned()
        .unwrap_or(Value::Null);
    let signed_at_time = signed_at
        .as_str()
        .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
        .map(|value| value.with_timezone(&chrono::Utc));
    // Changes after the last signature: the order was signed once and its
    // terms were changed since (the change reset the signature).
    let changes_await_signature = !signed_patient
        && signed_terms.is_some()
        && terms_changed_at.is_some_and(|changed| signed_at_time.is_none_or(|at| changed > at));
    json!({
        "signed_total": total_of(signed_terms).map(|value| value.to_string()),
        "signed_date_from": signed_terms.and_then(|terms| terms.get("date_from")).cloned().unwrap_or(Value::Null),
        "signed_date_to": signed_terms.and_then(|terms| terms.get("date_to")).cloned().unwrap_or(Value::Null),
        "signed_at": signed_at,
        "signed_document_id": signed_terms.and_then(|terms| terms.get("document_id")).cloned().unwrap_or(Value::Null),
        "terms_changed_at": terms_changed_at.map(|value| value.to_rfc3339()),
        "changes_await_signature": changes_await_signature,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn total_reads_numbers_and_strings() {
        assert_eq!(
            total_of(Some(&json!({"total_gross": 889.15}))),
            Some(Decimal::new(88915, 2))
        );
        assert_eq!(
            total_of(Some(&json!({"total_gross": "1002.20"}))),
            Some(Decimal::new(100220, 2))
        );
        assert_eq!(total_of(Some(&json!({"total_gross": null}))), None);
        assert_eq!(total_of(None), None);
    }

    #[test]
    fn changes_await_signature_only_after_a_reset() {
        let signed = json!({"total_gross": 889.15, "signed_at": "2026-10-12T10:00:00Z"});
        let changed = chrono::DateTime::parse_from_rfc3339("2026-10-12T11:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let earlier = chrono::DateTime::parse_from_rfc3339("2026-10-12T09:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        // Signed, nothing changed since.
        assert_eq!(
            signature_payload(true, Some(&signed), None)["changes_await_signature"],
            json!(false)
        );
        // The change reset the signature.
        let payload = signature_payload(false, Some(&signed), Some(changed));
        assert_eq!(payload["changes_await_signature"], json!(true));
        assert_eq!(payload["signed_total"], json!("889.15"));
        // A change before the signature (unsigned draft) is not "awaiting".
        assert_eq!(
            signature_payload(false, Some(&signed), Some(earlier))["changes_await_signature"],
            json!(false)
        );
        // Never signed.
        assert_eq!(
            signature_payload(false, None, Some(changed))["changes_await_signature"],
            json!(false)
        );
    }

    #[test]
    fn refusal_names_both_totals_in_german_format() {
        let response = signed_terms_change_refusal(
            Some(Decimal::new(88915, 2)),
            Some(Decimal::new(100220, 2)),
            (None, None),
            "EUR",
            None,
            &TermsDifference::default(),
        );
        assert_eq!(response.status(), StatusCode::CONFLICT);
    }

    #[test]
    fn own_total_leaves_out_pass_through_lines() {
        // QA 2026-12-08 T1-23: 1,5 × 133,33 −12,5 % at 19 %, a pass-through
        // 2.500 and a 0 % line; only GMED's own services count.
        let terms = json!({
            "total_gross": 2808.20,
            "lines": [
                {"quantity": 1.5, "unit_price": 133.33, "vat_rate": 19, "discount_percent": 12.5, "is_cost_passthrough": false},
                {"quantity": 1, "unit_price": "2500.00", "vat_rate": "19", "is_cost_passthrough": true},
                {"quantity": "1", "unit_price": "99.99", "vat_rate": "0", "is_cost_passthrough": false}
            ]
        });
        // 199,995 → 200,00 − 25,00 = 175,00 + 33,25 VAT = 208,25; + 99,99.
        let none = HashMap::new();
        assert_eq!(
            own_total_of(Some(&terms), &none),
            Some(Decimal::new(30824, 2))
        );
        assert_eq!(own_total_of(Some(&json!({"total_gross": 10})), &none), None);
        assert_eq!(
            own_total_of(Some(&json!({"lines": []})), &none),
            Some(Decimal::ZERO)
        );
        assert_eq!(
            own_total_of(
                Some(&json!({"lines": [{"quantity": "x", "unit_price": 1}]})),
                &none
            ),
            None
        );
        // Like the order total: a basket item beside a planned line and a line
        // not billed to the patient do not count.
        let (planned, basket, unbilled) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let terms = json!({"lines": [
            {"id": planned.to_string(), "quantity": 1, "unit_price": 100, "vat_rate": 0},
            {"id": basket.to_string(), "quantity": 1, "unit_price": 40, "vat_rate": 0},
            {"id": unbilled.to_string(), "quantity": 1, "unit_price": 7, "vat_rate": 0}
        ]});
        let flags = HashMap::from([
            (
                planned,
                LineFlags {
                    billable: true,
                    basket: false,
                },
            ),
            (
                basket,
                LineFlags {
                    billable: true,
                    basket: true,
                },
            ),
            (
                unbilled,
                LineFlags {
                    billable: false,
                    basket: false,
                },
            ),
        ]);
        assert_eq!(own_total_of(Some(&terms), &flags), Some(Decimal::from(100)));
        // Without a planned line the basket items are the order.
        let basket_only = json!({"lines": [
            {"id": basket.to_string(), "quantity": 1, "unit_price": 40, "vat_rate": 0}
        ]});
        assert_eq!(
            own_total_of(Some(&basket_only), &flags),
            Some(Decimal::from(40))
        );
    }

    #[test]
    fn keep_signature_on_add_is_restricted_to_execution_and_closure() {
        let before_in_phase = |phase: &str| TermsBefore {
            terms: json!({}),
            signed_patient: true,
            signed_agency: true,
            signed_terms: None,
            recorded_terms: json!({}),
            currency: "EUR".to_string(),
            phase: phase.to_string(),
        };
        assert!(!before_in_phase("intake").allows_keep_signature_on_add());
        assert!(!before_in_phase("discovery").allows_keep_signature_on_add());
        assert!(!before_in_phase("planning").allows_keep_signature_on_add());
        assert!(before_in_phase("execution").allows_keep_signature_on_add());
        assert!(before_in_phase("closure").allows_keep_signature_on_add());
        assert!(!before_in_phase("followup").allows_keep_signature_on_add());
    }
}
