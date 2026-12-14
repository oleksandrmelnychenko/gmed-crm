use axum::Router;
use uuid::Uuid;

use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_platform::account::*;

#[derive(Clone, Copy)]
struct ServerAccountDeps;

impl AccountDeps for ServerAccountDeps {
    fn portal_lead_sql(&self) -> &'static str {
        super::lead_portal_intake::PORTAL_LEAD_SQL
    }

    fn own_login_closed_sql(&self) -> &'static str {
        super::lead_portal_intake::OWN_LOGIN_CLOSED_SQL
    }

    fn is_lead_only_login(
        &self,
        db: &gmed_db::DbPool,
        user_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, sqlx::Error>> + Send {
        super::lead_portal_intake::is_lead_only_login(db, user_id)
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerAccountDeps)
}
