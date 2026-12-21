use std::collections::HashMap;
use std::fmt;
use std::sync::Mutex;
use std::time::Duration;

use chrono::{DateTime, Utc};
use gmed_db::DbPool;
use gmed_ops_core::video::livekit::{
    CreateRoomSpec, LiveKitError, MAX_RESPONSE_BYTES, RoomParticipant, TwirpAnswer, TwirpRequest,
    create_room_request, delete_room_request, list_participants_request, list_rooms_request,
    parse_list_participants_answer, parse_list_rooms_answer, parse_twirp_response,
    remove_participant_identity_request, remove_participant_request,
};
use gmed_ops_core::video::token::{self, WebhookAuthError};
use secrecy::ExposeSecret;
use uuid::Uuid;

use crate::config::VideoConfig;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const WEBHOOK_REPLAY_TTL_SECONDS: i64 = 600;
const WEBHOOK_REPLAY_MAX_ENTRIES: usize = 10_000;

pub struct VideoService {
    config: VideoConfig,
    client: reqwest::Client,
    seen_webhook_ids: Mutex<HashMap<String, DateTime<Utc>>>,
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
        Self {
            config,
            client,
            seen_webhook_ids: Mutex::new(HashMap::new()),
        }
    }

    pub fn join_token(&self, room: &str, user_id: Uuid, now: DateTime<Utc>) -> String {
        token::join_token(
            &self.config.api_key,
            self.config.api_secret.expose_secret(),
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
            self.config.api_secret.expose_secret(),
            authorization,
            body,
            now,
        )
    }

    /// Returns `true` on the first sighting of `event_id` within the replay window,
    /// `false` if a duplicate/replayed webhook event should be ignored.
    pub fn remember_webhook_event(&self, event_id: &str, now: DateTime<Utc>) -> bool {
        if event_id.is_empty() {
            return true;
        }
        let mut map = self
            .seen_webhook_ids
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let cutoff = now - chrono::Duration::seconds(WEBHOOK_REPLAY_TTL_SECONDS);
        if map.len() >= WEBHOOK_REPLAY_MAX_ENTRIES {
            map.retain(|_, seen_at| *seen_at > cutoff);
        }
        if let Some(&seen_at) = map.get(event_id)
            && seen_at > cutoff
        {
            return false;
        }
        map.insert(event_id.to_string(), now);
        true
    }

    /// Lets LiveKit's retry of `event_id` be handled again after its handling
    /// failed.
    pub fn forget_webhook_event(&self, event_id: &str) {
        self.seen_webhook_ids
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(event_id);
    }

    async fn execute_twirp(&self, request: TwirpRequest) -> Result<TwirpAnswer, LiveKitError> {
        let mut response = self
            .client
            .post(request.url)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header(reqwest::header::AUTHORIZATION, request.authorization)
            .body(request.body)
            .send()
            .await
            .map_err(|error| {
                tracing::warn!(
                    method = request.method,
                    error = %error.without_url(),
                    "livekit request failed"
                );
                LiveKitError::Unavailable
            })?;
        let status = response.status().as_u16();
        if response
            .content_length()
            .is_some_and(|length| length > MAX_RESPONSE_BYTES as u64)
        {
            return Err(LiveKitError::InvalidResponse);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| LiveKitError::Unavailable)?
        {
            if bytes.len().saturating_add(chunk.len()) > MAX_RESPONSE_BYTES {
                return Err(LiveKitError::InvalidResponse);
            }
            bytes.extend_from_slice(&chunk);
        }
        parse_twirp_response(request.method, status, &bytes)
    }

    pub async fn list_rooms(&self) -> Result<Vec<String>, LiveKitError> {
        let request = list_rooms_request(
            &self.config.livekit_url,
            &self.config.api_key,
            self.config.api_secret.expose_secret(),
            Utc::now(),
        )?;
        let answer = self.execute_twirp(request).await?;
        parse_list_rooms_answer(answer)
    }

    pub async fn list_participants(
        &self,
        room: &str,
    ) -> Result<Vec<RoomParticipant>, LiveKitError> {
        let request = list_participants_request(
            &self.config.livekit_url,
            &self.config.api_key,
            self.config.api_secret.expose_secret(),
            room,
            Utc::now(),
        )?;
        let answer = self.execute_twirp(request).await?;
        parse_list_participants_answer(answer)
    }

    pub async fn create_room(
        &self,
        room: &str,
        max_participants: u32,
        empty_timeout_seconds: u32,
        departure_timeout_seconds: u32,
    ) -> Result<(), LiveKitError> {
        let request = create_room_request(
            &self.config.livekit_url,
            &self.config.api_key,
            self.config.api_secret.expose_secret(),
            CreateRoomSpec {
                room,
                max_participants,
                empty_timeout_seconds,
                departure_timeout_seconds,
            },
            Utc::now(),
        )?;
        self.execute_twirp(request).await.map(|_| ())
    }

    pub async fn remove_participant(&self, room: &str, user_id: Uuid) -> Result<(), LiveKitError> {
        let request = remove_participant_request(
            &self.config.livekit_url,
            &self.config.api_key,
            self.config.api_secret.expose_secret(),
            room,
            user_id,
            Utc::now(),
        )?;
        self.execute_twirp(request).await.map(|_| ())
    }

    pub async fn remove_participant_identity(
        &self,
        room: &str,
        identity: &str,
    ) -> Result<(), LiveKitError> {
        let request = remove_participant_identity_request(
            &self.config.livekit_url,
            &self.config.api_key,
            self.config.api_secret.expose_secret(),
            room,
            identity,
            Utc::now(),
        )?;
        self.execute_twirp(request).await.map(|_| ())
    }

    pub async fn delete_room(&self, room: &str) -> Result<(), LiveKitError> {
        let request = delete_room_request(
            &self.config.livekit_url,
            &self.config.api_key,
            self.config.api_secret.expose_secret(),
            room,
            Utc::now(),
        )?;
        self.execute_twirp(request).await.map(|_| ())
    }

    pub async fn disconnect_user_from_open_calls(&self, db: &DbPool, user_id: Uuid) {
        let rooms: Vec<String> = match sqlx::query_scalar(
            r#"SELECT DISTINCT c.room_name
               FROM video_calls c
               JOIN video_call_participants p ON p.call_id = c.id
               WHERE c.ended_at IS NULL
                 AND p.user_id = $1"#,
        )
        .bind(user_id)
        .fetch_all(db)
        .await
        {
            Ok(rooms) => rooms,
            Err(error) => {
                tracing::warn!(%user_id, %error, "load open video call rooms for user revocation");
                return;
            }
        };
        for room in rooms {
            if let Err(error) = self.remove_participant(&room, user_id).await {
                tracing::warn!(%user_id, %error, "disconnect revoked user from video call");
            }
        }
    }

    pub async fn disconnect_family_from_open_calls(&self, db: &DbPool, family_id: Uuid) {
        let rows: Vec<(Uuid, String)> = match sqlx::query_as(
            r#"SELECT DISTINCT p.user_id, c.room_name
               FROM video_calls c
               JOIN video_call_participants p ON p.call_id = c.id
               WHERE c.ended_at IS NULL
                 AND p.session_family_id = $1"#,
        )
        .bind(family_id)
        .fetch_all(db)
        .await
        {
            Ok(rows) => rows,
            Err(error) => {
                tracing::warn!(%family_id, %error, "load open video call rooms for session revocation");
                return;
            }
        };
        for (user_id, room) in rows {
            if let Err(error) = self.remove_participant(&room, user_id).await {
                tracing::warn!(%user_id, %family_id, %error, "disconnect revoked session from video call");
            }
        }
    }

    pub async fn delete_rooms(&self, rooms: &[String]) {
        for room in rooms {
            if let Err(error) = self.delete_room(room).await {
                tracing::warn!(%error, "delete LiveKit room after erasure");
            }
        }
    }
}
