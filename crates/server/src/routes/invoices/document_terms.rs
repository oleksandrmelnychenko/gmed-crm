use chrono::NaiveDate;
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

use super::document;

#[allow(unused_imports)]
pub(super) use gmed_billing_core::document_terms::*;

pub(super) async fn default_service_period(
    conn: &mut PgConnection,
    invoice_type: &str,
    order_id: Option<Uuid>,
    line_items: &Value,
) -> Result<Option<(NaiveDate, NaiveDate)>, sqlx::Error> {
    let (period, _) =
        document::load_invoice_service_timing(conn, invoice_type, order_id, line_items).await?;
    match (period, order_id) {
        (Some(period), _) => Ok(Some(period)),
        (None, Some(order_id)) => document::order_planned_period(conn, order_id).await,
        (None, None) => Ok(None),
    }
}
