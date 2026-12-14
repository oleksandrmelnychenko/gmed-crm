use aes_gcm::{Aes256Gcm, KeyInit, Nonce, aead::Aead};
use axum::{Router, http::StatusCode, response::Response};
use serde_json::Value;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_platform::messages::*;

#[derive(Clone, Copy)]
struct ServerMessagesDeps;

impl MessagesDeps for ServerMessagesDeps {
    type PatientViewRuleScope = super::patients::PatientViewRuleScope;

    fn coded_err(&self, status: StatusCode, code: &str, message: &str) -> Response {
        super::contracts::coded_err(status, code, message)
    }

    fn decrypt_aes256_gcm(
        &self,
        key: &[u8],
        nonce: &[u8],
        ciphertext: &[u8],
    ) -> Result<Vec<u8>, E2eAesDecryptError> {
        let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| E2eAesDecryptError::InvalidKey)?;
        let nonce = Nonce::try_from(nonce).map_err(|_| E2eAesDecryptError::InvalidNonce)?;
        cipher
            .decrypt(&nonce, ciphertext)
            .map_err(|_| E2eAesDecryptError::DecryptFailed)
    }

    fn set_chat_attachment_storage_bytes(&self, bytes: f64) {
        metrics::gauge!(crate::business_metrics::CHAT_ATTACHMENT_STORAGE_BYTES).set(bytes);
    }

    fn record_chat_message_accepted(&self, kind: &'static str, e2e: &'static str) {
        metrics::counter!(
            crate::business_metrics::CHAT_MESSAGES_ACCEPTED_TOTAL,
            "kind" => kind,
            "e2e" => e2e
        )
        .increment(1);
    }

    fn increment_chat_lifecycle_purged(&self, count: u64) {
        metrics::counter!(crate::business_metrics::CHAT_LIFECYCLE_PURGED_TOTAL).increment(count);
    }

    fn set_chat_purge_lag_seconds(&self, seconds: f64) {
        metrics::gauge!(crate::business_metrics::CHAT_PURGE_LAG_SECONDS).set(seconds);
    }

    fn resolve_self_patient_id(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Uuid, Response>> + Send {
        super::me::resolve_self_patient_id(state, auth)
    }

    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, Response>> + Send {
        super::patients::has_patient_access(state, auth, patient_id)
    }

    fn ensure_patient_processing_not_restricted(
        &self,
        state: &AppState,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<(), Response>> + Send {
        super::patients::ensure_patient_processing_not_restricted(state, patient_id)
    }

    fn load_patient_view_rule_scope(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Self::PatientViewRuleScope, Response>> + Send
    {
        super::patients::load_patient_view_rule_scope(state, auth)
    }

    fn patient_view_rule_decision(
        &self,
        scope: &Self::PatientViewRuleScope,
        patient_id: Uuid,
    ) -> Option<bool> {
        scope.decision(patient_id)
    }

    fn is_lead_only_login(
        &self,
        db: &gmed_db::DbPool,
        user_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, sqlx::Error>> + Send {
        super::lead_portal_intake::is_lead_only_login(db, user_id)
    }

    fn require_subscription_or_pause(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<(), Response>> + Send {
        super::portal_subscription::require_subscription_or_pause(state, auth)
    }

    fn gate_for_request(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<
        Output = Result<gmed_mod_finance_ops::patient_portal_closure::PortalGate, Response>,
    > + Send {
        super::patient_portal_closure::gate_for_request(state, auth)
    }
}

pub fn public_router() -> Router<AppState> {
    public_router_with_deps(ServerMessagesDeps)
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerMessagesDeps)
}

pub async fn purge_expired_messages_batch(state: &AppState, user_id: Option<Uuid>) -> u64 {
    purge_expired_messages_batch_with_deps(&ServerMessagesDeps, state, user_id).await
}

pub async fn reconcile_orphan_chat_attachments_batch(state: &AppState) -> (u64, u64) {
    reconcile_orphan_chat_attachments_batch_with_deps(&ServerMessagesDeps, state).await
}

pub(crate) async fn ensure_message_peer_write_access(
    state: &AppState,
    auth: &AuthUser,
    peer_id: Uuid,
    explicit_patient_id: Option<Uuid>,
) -> Result<Option<Uuid>, Response> {
    ensure_message_peer_write_access_with_deps(
        &ServerMessagesDeps,
        state,
        auth,
        peer_id,
        explicit_patient_id,
    )
    .await
}

pub(crate) async fn load_callable_portal_rows(
    state: &AppState,
    auth: &AuthUser,
    search_pattern: &str,
) -> Result<Vec<sqlx::postgres::PgRow>, Response> {
    load_callable_portal_rows_with_deps(&ServerMessagesDeps, state, auth, search_pattern).await
}

pub(crate) async fn shared_patients_of_portal(
    state: &AppState,
    staff_auth: &AuthUser,
    portal_user_id: Uuid,
) -> Result<Vec<Value>, Response> {
    shared_patients_of_portal_with_deps(&ServerMessagesDeps, state, staff_auth, portal_user_id)
        .await
}
