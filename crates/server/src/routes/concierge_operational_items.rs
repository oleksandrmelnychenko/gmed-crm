use axum::{
    Json, Router,
    extract::{Extension, Path, State},
};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

use gmed_mod_concierge::PatientViewRuleLookup;
#[allow(unused_imports)]
pub use gmed_mod_concierge::concierge_operational_items::*;

struct ServerPatientViewRules(super::patients::PatientViewRuleScope);

impl PatientViewRuleLookup for ServerPatientViewRules {
    fn decision(&self, patient_id: Uuid) -> Option<bool> {
        self.0.decision(patient_id)
    }
}

#[derive(Clone, Copy)]
struct ServerConciergeOperationalItemsDeps;

impl ConciergeOperationalItemsDeps for ServerConciergeOperationalItemsDeps {
    type PatientViewRules = ServerPatientViewRules;

    async fn load_patient_view_rule_scope(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> Result<Self::PatientViewRules, axum::response::Response> {
        super::patients::load_patient_view_rule_scope(state, auth)
            .await
            .map(ServerPatientViewRules)
    }

    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send {
        super::patients::has_patient_access(state, auth, patient_id)
    }

    fn cancel_slot_of_cancelled_service_in_tx(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        service_id: Uuid,
        cancelled_by: Uuid,
    ) -> impl std::future::Future<
        Output = Result<Option<(Uuid, Option<Uuid>)>, axum::response::Response>,
    > + Send {
        super::appointments::cancel_slot_of_cancelled_service_in_tx(tx, service_id, cancelled_by)
    }

    fn publish_cancelled_service_slot(
        &self,
        state: &AppState,
        actor_user_id: Uuid,
        slot: Option<(Uuid, Option<Uuid>)>,
    ) -> impl std::future::Future<Output = ()> + Send {
        super::appointments::publish_cancelled_service_slot(state, actor_user_id, slot)
    }

    fn read_document_storage_bytes(
        &self,
        document_id: Uuid,
        storage_key: &str,
        mime_type: Option<&str>,
        original_filename: Option<&str>,
        auto_name: Option<&str>,
    ) -> impl std::future::Future<Output = Result<Vec<u8>, std::io::Error>> + Send {
        super::documents::read_document_storage_bytes(
            document_id,
            storage_key,
            mime_type,
            original_filename,
            auto_name,
        )
    }

    fn store_document_blob(
        &self,
        data: &[u8],
        original_filename: &str,
    ) -> impl std::future::Future<Output = Result<(i64, String, String), axum::response::Response>> + Send
    {
        super::documents::store_document_blob(data, original_filename)
    }

    fn remove_document_blob(
        &self,
        storage_key: &str,
    ) -> impl std::future::Future<Output = ()> + Send {
        super::documents::remove_document_blob(storage_key)
    }
}

pub(crate) async fn update_item_status(
    state: State<AppState>,
    auth: Extension<AuthUser>,
    item_id: Path<Uuid>,
    body: Json<UpdateItemStatusRequest>,
) -> axum::response::Response {
    update_item_status_with_deps(
        state,
        auth,
        item_id,
        body,
        ServerConciergeOperationalItemsDeps,
    )
    .await
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerConciergeOperationalItemsDeps)
}
