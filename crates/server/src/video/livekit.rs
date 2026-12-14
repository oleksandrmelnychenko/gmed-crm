use chrono::Utc;
use gmed_ops_core::video::livekit::{
    MAX_RESPONSE_BYTES, TwirpAnswer, TwirpRequest, delete_room_request, list_participants_request,
    list_rooms_request, parse_list_participants_answer, parse_list_rooms_answer,
    parse_twirp_response, remove_participant_request,
};
use secrecy::ExposeSecret;
use uuid::Uuid;

use super::VideoService;

pub use gmed_ops_core::video::livekit::{LiveKitError, RoomParticipant};

impl VideoService {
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
}
