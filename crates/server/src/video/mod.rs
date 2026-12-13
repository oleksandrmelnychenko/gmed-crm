//! Video calls through a self-hosted LiveKit server (owner 2026-12-13,
//! docs/superpowers/specs/2026-12-13-video-calls-design.md).
//!
//! LiveKit carries media only. GMED issues the short-lived join tokens,
//! checks the signature of LiveKit's webhooks and asks the room API who is
//! in a room. The API secret is exposed only where a token is signed or
//! verified; no token, secret or response body goes into a log or an error.

use std::fmt;
use std::time::Duration;

use chrono::{DateTime, Utc};
use secrecy::ExposeSecret;
use uuid::Uuid;

use crate::config::VideoConfig;

pub mod access;
pub mod calls;
pub mod lifecycle;
pub mod livekit;
pub mod notify;
pub mod privacy;
pub mod reconcile;
pub mod token;
pub mod webhook;

pub use livekit::{LiveKitError, RoomParticipant};
pub use token::WebhookAuthError;

/// Signed-in routes under `/api/v1/video-calls`.
pub fn router() -> axum::Router<crate::state::AppState> {
    calls::router()
}

/// Without a sign-in: LiveKit's webhook (the signature is the credential).
pub fn public_webhook_router() -> axum::Router<crate::state::AppState> {
    webhook::public_router()
}

const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

pub struct VideoService {
    config: VideoConfig,
    client: reqwest::Client,
}

impl fmt::Debug for VideoService {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("VideoService")
            .field("livekit_url", &self.config.livekit_url)
            .field("api_key", &self.config.api_key)
            .finish_non_exhaustive()
    }
}

impl VideoService {
    pub fn new(config: VideoConfig) -> Self {
        assert!(
            !config.api_secret.expose_secret().is_empty(),
            "GMED_LIVEKIT_API_SECRET must not be empty"
        );
        let client = reqwest::Client::builder()
            .connect_timeout(REQUEST_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("HTTP client for the LiveKit room API");
        Self { config, client }
    }

    /// The 2-minute token one person joins one room with.
    pub fn join_token(&self, room: &str, user_id: Uuid, now: DateTime<Utc>) -> String {
        token::join_token(
            &self.config.api_key,
            &self.config.api_secret,
            room,
            user_id,
            now,
        )
    }

    /// Checks the `Authorization` value LiveKit sends with a webhook against
    /// the raw request body.
    pub fn verify_webhook(
        &self,
        authorization: &str,
        body: &[u8],
        now: DateTime<Utc>,
    ) -> Result<(), WebhookAuthError> {
        token::verify_webhook(
            &self.config.api_key,
            &self.config.api_secret,
            authorization,
            body,
            now,
        )
    }
}
