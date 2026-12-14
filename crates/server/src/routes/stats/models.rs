use super::*;

#[derive(Deserialize)]
pub(super) struct PeriodQuery {
    pub(super) period: Option<String>,
}

#[derive(Deserialize, Default)]
pub(super) struct ReportsWorkspaceQuery {
    pub(super) taxonomy_node_id: Option<uuid::Uuid>,
    pub(super) taxonomy_code: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct ReportsExportQuery {
    pub(super) section: Option<String>,
    pub(super) provider_id: Option<uuid::Uuid>,
    pub(super) taxonomy_node_id: Option<uuid::Uuid>,
    pub(super) taxonomy_code: Option<String>,
}

pub(super) struct ReportTaxonomyFilter {
    pub(super) node_id: Option<uuid::Uuid>,
    pub(super) code: Option<String>,
}

impl ReportTaxonomyFilter {
    pub(super) fn new(node_id: Option<uuid::Uuid>, code: Option<String>) -> Self {
        let code = code.and_then(|value| {
            let trimmed = value.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        });

        Self { node_id, code }
    }

    pub(super) fn code_param(&self) -> Option<&str> {
        self.code.as_deref()
    }
}

pub(super) fn decimal_to_string(value: Decimal) -> String {
    crate::money::money_string(value)
}

pub(super) fn quote_status_weight(status: &str) -> Decimal {
    match status {
        "accepted" => Decimal::ONE,
        "sent" => Decimal::new(60, 2),
        "draft" => Decimal::new(25, 2),
        _ => Decimal::ZERO,
    }
}

pub(super) fn optional_decimal_to_f64(value: Option<Decimal>) -> Option<f64> {
    value.and_then(|current| current.round_commercial(2).to_f64())
}

pub(super) fn percentage(value: i64, total: i64) -> Option<f64> {
    if total <= 0 {
        None
    } else {
        Some(((value as f64 / total as f64) * 100.0 * 10.0).round() / 10.0)
    }
}

pub(super) fn decimal_percentage(value: Decimal, total: Decimal) -> Option<f64> {
    if total <= Decimal::ZERO {
        None
    } else {
        ((value / total) * Decimal::from(100))
            .round_commercial(1)
            .to_f64()
    }
}

pub(super) fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (status, Json(serde_json::json!({ "error": status.canonical_reason().unwrap_or("error"), "message": message }))).into_response()
}
