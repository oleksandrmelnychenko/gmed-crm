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

    pub fn join_token(&self, room: &str, user_id: Uuid, now: DateTime<Utc>) -> String {
        token::join_token(
            &self.config.api_key,
            &self.config.api_secret,
            room,
            user_id,
            now,
        )
    }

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
