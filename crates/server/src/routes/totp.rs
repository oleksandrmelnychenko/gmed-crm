use axum::Router;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::auth::totp;
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_platform::totp::*;

#[derive(Clone, Copy)]
struct ServerTotpDeps;

impl TotpDeps for ServerTotpDeps {
    fn generate_secret(&self) -> Zeroizing<[u8; 20]> {
        totp::generate_secret()
    }

    fn base32_encode(&self, bytes: &[u8]) -> String {
        totp::base32_encode(bytes)
    }

    fn otpauth_uri(&self, issuer: &str, account: &str, secret: &[u8]) -> String {
        totp::otpauth_uri(issuer, account, secret)
    }

    fn verify(
        &self,
        secret: &[u8],
        code: &str,
        unix_seconds: u64,
        last_used_step: Option<i64>,
    ) -> Option<i64> {
        totp::verify(secret, code, unix_seconds, last_used_step)
    }

    fn is_lead_only_login(
        &self,
        db: &gmed_db::DbPool,
        user_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, sqlx::Error>> + Send {
        super::lead_portal_intake::is_lead_only_login(db, user_id)
    }
}

pub fn public_router() -> Router<AppState> {
    public_router_with_deps(ServerTotpDeps)
}

pub fn protected_router() -> Router<AppState> {
    protected_router_with_deps(ServerTotpDeps)
}
