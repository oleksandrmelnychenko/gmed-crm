use axum::{Router, response::Response};
use serde_json::Value;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_finance_ops::me_clinical::*;

#[derive(Clone, Copy)]
struct ServerMeClinicalDeps;

impl MeClinicalDeps for ServerMeClinicalDeps {
    fn resolve_self_patient_id(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<uuid::Uuid, Response>> + Send {
        super::me::resolve_self_patient_id(state, auth)
    }

    fn load_vaccination_overview(
        &self,
        db: &sqlx::PgPool,
        patient_id: uuid::Uuid,
    ) -> impl std::future::Future<
        Output = Result<(Vec<Value>, Option<chrono::DateTime<chrono::Utc>>), sqlx::Error>,
    > + Send {
        super::patient_vaccinations::load_overview(db, patient_id)
    }

    fn load_clinical_report_data(
        &self,
        state: &AppState,
        patient_id: uuid::Uuid,
        today: &str,
    ) -> impl std::future::Future<Output = Result<Option<Value>, sqlx::Error>> + Send {
        super::patients::load_clinical_report_data(state, patient_id, today)
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerMeClinicalDeps)
}

pub(crate) async fn portal_clinical_view(
    state: &AppState,
    patient_id: uuid::Uuid,
) -> Result<Value, Response> {
    portal_clinical_view_with_deps(&ServerMeClinicalDeps, state, patient_id).await
}
