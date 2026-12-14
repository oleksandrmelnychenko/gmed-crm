use axum::{Router, response::Response};
use rust_decimal::Decimal;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_analytics::stats::*;

#[derive(Clone, Copy)]
struct ServerStatsDeps;

impl StatsDeps for ServerStatsDeps {
    fn patient_not_denied_sql(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_col: &str,
    ) -> impl std::future::Future<Output = Result<String, Response>> + Send {
        super::patients::patient_not_denied_sql(state, auth, patient_col)
    }

    fn is_blocked_slot(&self, auth: &AuthUser, appointment_type: &str) -> bool {
        super::appointments::is_blocked_slot(auth, appointment_type)
    }

    fn open_patient_receivables(
        &self,
        db: &sqlx::PgPool,
        currency: &str,
    ) -> impl std::future::Future<Output = Result<Decimal, sqlx::Error>> + Send {
        super::company_financials::open_patient_receivables(db, currency)
    }

    fn open_advance_requests(
        &self,
        db: &sqlx::PgPool,
        currency: &str,
    ) -> impl std::future::Future<Output = Result<Decimal, sqlx::Error>> + Send {
        super::company_financials::open_advance_requests(db, currency)
    }

    fn is_country_code(&self, code: &str) -> bool {
        crate::services::citizenships::is_country_code(code)
    }

    fn sanctions_country_code(&self, value: &str) -> Option<String> {
        crate::sanctions::normalize::country_code(value)
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerStatsDeps)
}
