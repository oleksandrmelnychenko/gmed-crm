pub mod access;
pub mod calls;
mod chat;
pub mod lifecycle;
pub use gmed_ops_core::video::livekit;
pub mod notify;
pub mod privacy;
pub mod reconcile;
pub mod recordings;
pub mod token;
pub mod webhook;

pub use gmed_server_core::video_service::VideoService;
pub use livekit::{LiveKitError, RoomParticipant};
pub use token::WebhookAuthError;

pub fn router() -> axum::Router<crate::state::AppState> {
    calls::router()
        .merge(recordings::router())
        .merge(chat::router())
}

pub fn public_webhook_router() -> axum::Router<crate::state::AppState> {
    webhook::public_router()
}
