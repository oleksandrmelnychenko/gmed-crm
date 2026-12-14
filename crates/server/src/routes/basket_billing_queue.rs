use axum::{Router, response::Response};
use rust_decimal::Decimal;

use crate::auth::middleware::AuthUser;
use crate::money::LineAmounts;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_analytics::basket_billing_queue::*;

#[derive(Clone, Copy)]
struct ServerBasketBillingQueueDeps;

impl BasketBillingQueueDeps for ServerBasketBillingQueueDeps {
    fn line_billed_sql(&self) -> &'static str {
        super::orders::basket::LINE_BILLED_SQL
    }

    fn line_billed_quantity_sql(&self) -> &'static str {
        super::orders::basket::LINE_BILLED_QUANTITY_SQL
    }

    fn open_quantity(&self, quantity: Decimal, on_invoice: bool, billed: Decimal) -> Decimal {
        super::orders::basket::open_quantity(quantity, on_invoice, billed)
    }

    fn line_amounts(
        &self,
        quantity: Decimal,
        unit_price: Decimal,
        vat_rate: Decimal,
        discount: Decimal,
        pass_through: bool,
    ) -> LineAmounts {
        super::orders::basket::line_amounts(quantity, unit_price, vat_rate, discount, pass_through)
    }

    fn patient_not_denied_sql(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_col: &str,
    ) -> impl std::future::Future<Output = Result<String, Response>> + Send {
        super::patients::patient_not_denied_sql(state, auth, patient_col)
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerBasketBillingQueueDeps)
}
