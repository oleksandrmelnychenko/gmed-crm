use axum::{Router, response::Response};
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_platform::user_notifications::*;

#[derive(Clone, Copy)]
struct ServerUserNotificationsDeps;

impl UserNotificationsDeps for ServerUserNotificationsDeps {
    fn resolve_linked_patient_id(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Option<Uuid>, Response>> + Send {
        super::me::resolve_linked_patient_id(state, auth)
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
    router_with_deps(ServerUserNotificationsDeps)
}
