use axum::Router;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_invoices::company_financials::{open_advance_requests, open_patient_receivables};

struct ServerPatientViewRuleScope(super::patients::PatientViewRuleScope);

impl gmed_mod_invoices::PatientViewRuleScope for ServerPatientViewRuleScope {
    fn decision(&self, patient_id: Uuid) -> Option<bool> {
        self.0.decision(patient_id)
    }

    fn not_denied_sql(&self, patient_col: &str) -> String {
        self.0.not_denied_sql(patient_col)
    }
}

#[derive(Clone, Copy)]
struct ServerCompanyFinancialsDeps;

impl gmed_mod_invoices::company_financials::CompanyFinancialsDeps for ServerCompanyFinancialsDeps {
    type PatientViewRules = ServerPatientViewRuleScope;

    async fn load_patient_view_rule_scope(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> Result<Self::PatientViewRules, axum::response::Response> {
        super::patients::load_patient_view_rule_scope(state, auth)
            .await
            .map(ServerPatientViewRuleScope)
    }
}

pub fn router() -> Router<AppState> {
    gmed_mod_invoices::company_financials::router_with_deps(ServerCompanyFinancialsDeps)
}
