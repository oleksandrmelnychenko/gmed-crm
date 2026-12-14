#![recursion_limit = "256"]
#![allow(clippy::result_large_err)]

pub mod account;
pub mod admin_security;
pub mod auth;
pub mod custom_fields;
pub mod feedback;
pub mod key_rotation;
pub mod messages;
pub mod patient_document_requests;
pub mod patient_next_actions;
pub mod retention;
pub mod totp;
pub mod user_notifications;

#[cfg(test)]
mod router_wiring_tests {
    use std::collections::BTreeMap;

    use axum::{
        http::StatusCode,
        response::{IntoResponse, Response},
    };
    use gmed_mod_finance_ops::patient_portal_closure::PortalGate;
    use gmed_server_core::auth::middleware::AuthUser;
    use gmed_server_core::state::AppState;
    use rust_decimal::Decimal;
    use uuid::Uuid;

    use crate::{
        account::AccountDeps,
        admin_security::AdminSecurityDeps,
        auth::AuthDeps,
        custom_fields::CustomFieldsDeps,
        feedback::FeedbackDeps,
        messages::{E2eAesDecryptError, MessagesDeps},
        patient_document_requests::PatientDocumentRequestsDeps,
        patient_next_actions::PatientNextActionsDeps,
        retention::RetentionDeps,
        totp::TotpDeps,
        user_notifications::UserNotificationsDeps,
    };

    #[derive(Clone, Copy)]
    struct StubDeps;

    struct StubScope;

    impl AccountDeps for StubDeps {
        fn portal_lead_sql(&self) -> &'static str {
            "true"
        }

        fn own_login_closed_sql(&self) -> &'static str {
            "true"
        }

        async fn is_lead_only_login(
            &self,
            _db: &gmed_db::DbPool,
            _user_id: Uuid,
        ) -> Result<bool, sqlx::Error> {
            Ok(false)
        }
    }

    impl AdminSecurityDeps for StubDeps {
        fn legacy_governance_review_id(&self) -> &'static str {
            "legacy-unrecorded"
        }
    }

    impl AuthDeps for StubDeps {
        fn record_login_attempt(&self, _outcome: &'static str, _reason: &'static str) {}
    }

    impl CustomFieldsDeps for StubDeps {
        async fn has_patient_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn has_patient_edit_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        fn lead_converted_response(&self, _patient_id: Uuid) -> Response {
            StatusCode::CONFLICT.into_response()
        }
    }

    impl FeedbackDeps for StubDeps {
        async fn resolve_self_patient_id(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<Uuid, Response> {
            Ok(Uuid::nil())
        }

        async fn has_patient_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }
    }

    impl MessagesDeps for StubDeps {
        type PatientViewRuleScope = StubScope;

        fn coded_err(&self, status: StatusCode, _code: &str, _message: &str) -> Response {
            status.into_response()
        }

        fn decrypt_aes256_gcm(
            &self,
            _key: &[u8],
            _nonce: &[u8],
            _ciphertext: &[u8],
        ) -> Result<Vec<u8>, E2eAesDecryptError> {
            Ok(Vec::new())
        }

        fn set_chat_attachment_storage_bytes(&self, _bytes: f64) {}

        fn record_chat_message_accepted(&self, _kind: &'static str, _e2e: &'static str) {}

        fn increment_chat_lifecycle_purged(&self, _count: u64) {}

        fn set_chat_purge_lag_seconds(&self, _seconds: f64) {}

        async fn resolve_self_patient_id(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<Uuid, Response> {
            Ok(Uuid::nil())
        }

        async fn has_patient_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn ensure_patient_processing_not_restricted(
            &self,
            _state: &AppState,
            _patient_id: Uuid,
        ) -> Result<(), Response> {
            Ok(())
        }

        async fn load_patient_view_rule_scope(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<Self::PatientViewRuleScope, Response> {
            Ok(StubScope)
        }

        fn patient_view_rule_decision(
            &self,
            _scope: &Self::PatientViewRuleScope,
            _patient_id: Uuid,
        ) -> Option<bool> {
            None
        }

        async fn is_lead_only_login(
            &self,
            _db: &gmed_db::DbPool,
            _user_id: Uuid,
        ) -> Result<bool, sqlx::Error> {
            Ok(false)
        }

        async fn require_subscription_or_pause(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<(), Response> {
            Ok(())
        }

        async fn gate_for_request(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<PortalGate, Response> {
            Ok(PortalGate::open())
        }
    }

    impl PatientDocumentRequestsDeps for StubDeps {
        fn portal_current_document_sql(&self) -> &'static str {
            "true"
        }

        async fn resolve_self_patient_id(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<Uuid, Response> {
            Ok(Uuid::nil())
        }
    }

    impl PatientNextActionsDeps for StubDeps {
        fn portal_current_document_sql(&self) -> &'static str {
            "true"
        }

        fn counted_quantity_sql(&self) -> &'static str {
            "0"
        }

        fn other_representative_payer_sql(&self, _invoice: &str, _viewer: &str) -> String {
            "false".to_string()
        }

        async fn resolve_self_patient_id(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<Uuid, Response> {
            Ok(Uuid::nil())
        }

        async fn invoice_amounts_to_pay(
            &self,
            _pool: &sqlx::PgPool,
            _invoice_ids: &[Uuid],
        ) -> Result<BTreeMap<Uuid, Decimal>, sqlx::Error> {
            Ok(BTreeMap::new())
        }
    }

    impl RetentionDeps for StubDeps {
        async fn has_open_business_in_tx(
            &self,
            _tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
            _patient_id: Uuid,
        ) -> Result<bool, sqlx::Error> {
            Ok(false)
        }
    }

    impl TotpDeps for StubDeps {
        fn generate_secret(&self) -> zeroize::Zeroizing<[u8; 20]> {
            zeroize::Zeroizing::new([0u8; 20])
        }

        fn base32_encode(&self, _bytes: &[u8]) -> String {
            String::new()
        }

        fn otpauth_uri(&self, _issuer: &str, _account: &str, _secret: &[u8]) -> String {
            String::new()
        }

        fn verify(
            &self,
            _secret: &[u8],
            _code: &str,
            _unix_seconds: u64,
            _last_used_step: Option<i64>,
        ) -> Option<i64> {
            None
        }

        async fn is_lead_only_login(
            &self,
            _db: &gmed_db::DbPool,
            _user_id: Uuid,
        ) -> Result<bool, sqlx::Error> {
            Ok(false)
        }
    }

    impl UserNotificationsDeps for StubDeps {
        async fn resolve_linked_patient_id(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<Option<Uuid>, Response> {
            Ok(None)
        }

        async fn patient_not_denied_sql(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_col: &str,
        ) -> Result<String, Response> {
            Ok("TRUE".to_string())
        }
    }

    #[test]
    fn all_extracted_routers_construct_without_route_conflicts() {
        let _public = axum::Router::<AppState>::new()
            .merge(crate::auth::public_router_with_deps(StubDeps))
            .merge(crate::totp::public_router_with_deps(StubDeps))
            .merge(crate::messages::public_router_with_deps(StubDeps));
        let _protected = axum::Router::<AppState>::new()
            .merge(crate::account::router_with_deps(StubDeps))
            .merge(crate::admin_security::router_with_deps(StubDeps))
            .merge(crate::auth::protected_router())
            .merge(crate::custom_fields::router_with_deps(StubDeps))
            .merge(crate::feedback::router_with_deps(StubDeps))
            .merge(crate::key_rotation::router())
            .merge(crate::messages::router_with_deps(StubDeps))
            .merge(crate::patient_document_requests::router_with_deps(StubDeps))
            .merge(crate::patient_next_actions::router_with_deps(StubDeps))
            .merge(crate::totp::protected_router_with_deps(StubDeps))
            .merge(crate::user_notifications::router_with_deps(StubDeps));
        let _retention_hook_compiles =
            crate::retention::flag_expired_patient_files_with_deps::<StubDeps>;
    }
}
