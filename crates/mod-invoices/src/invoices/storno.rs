use gmed_billing_core::advance_rows::{VatBreakdownRow as CoreRow, VatGroupKind as CoreKind};
use gmed_billing_core::storno as core;
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

use super::document::{DeductedAdvance, VatBreakdownRow, VatGroupKind};
use super::release;

#[allow(unused_imports)]
pub(crate) use gmed_billing_core::storno::{
    IssuedStorno, StornoPlan, load_storno_summary, plan_storno,
};

fn to_core_advance(advance: &DeductedAdvance) -> core::DeductedAdvance {
    core::DeductedAdvance {
        invoice_number: advance.invoice_number.clone(),
        issue_date: advance.issue_date,
        rows: advance
            .rows
            .iter()
            .map(|row| CoreRow {
                kind: match row.kind {
                    VatGroupKind::Taxed => CoreKind::Taxed,
                    VatGroupKind::ZeroRated => CoreKind::ZeroRated,
                    VatGroupKind::Passthrough => CoreKind::Passthrough,
                },
                rate: row.rate,
                net: row.net,
                vat: row.vat,
                gross: row.gross,
            })
            .collect(),
    }
}

fn from_core_advance(advance: core::DeductedAdvance) -> DeductedAdvance {
    DeductedAdvance {
        invoice_number: advance.invoice_number,
        issue_date: advance.issue_date,
        rows: advance
            .rows
            .into_iter()
            .map(|row| VatBreakdownRow {
                kind: match row.kind {
                    CoreKind::Taxed => VatGroupKind::Taxed,
                    CoreKind::ZeroRated => VatGroupKind::ZeroRated,
                    CoreKind::Passthrough => VatGroupKind::Passthrough,
                },
                rate: row.rate,
                net: row.net,
                vat: row.vat,
                gross: row.gross,
            })
            .collect(),
    }
}

pub(crate) async fn issue_storno_tx(
    conn: &mut PgConnection,
    invoice_id: Uuid,
    reason: &str,
    deducted_advances: &[DeductedAdvance],
    actor: Uuid,
) -> Result<IssuedStorno, sqlx::Error> {
    let core_advances = deducted_advances
        .iter()
        .map(to_core_advance)
        .collect::<Vec<_>>();
    core::issue_storno_tx_with(
        conn,
        invoice_id,
        reason,
        &core_advances,
        actor,
        release::SERIES_INVOICE_STORNO,
        release::storno_number,
    )
    .await
}

pub(crate) fn deducted_advances_to_json(advances: &[DeductedAdvance]) -> Value {
    let core_advances = advances.iter().map(to_core_advance).collect::<Vec<_>>();
    core::deducted_advances_to_json(&core_advances)
}

pub(super) fn deducted_advances_from_json(value: Option<&Value>) -> Vec<DeductedAdvance> {
    core::deducted_advances_from_json(value)
        .into_iter()
        .map(from_core_advance)
        .collect()
}
