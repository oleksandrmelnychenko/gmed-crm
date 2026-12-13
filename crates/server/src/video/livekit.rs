//! The few calls of LiveKit's room API (Twirp JSON over HTTP) GMED needs:
//! which rooms exist, who is in a room, remove a person, close a room.
//!
//! Each request carries its own 60-second token with only the grant it needs.
//! Twirp answers snake_case JSON; an unknown room or participant is a 404
//! with `"code":"not_found"`, which counts as "nothing there".

use chrono::Utc;
use serde_json::{Value, json};
use uuid::Uuid;

use super::VideoService;
use super::token::admin_token;

const MAX_RESPONSE_BYTES: usize = 1024 * 1024;

/// A failed room API call. Carries no token and no response body.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LiveKitError {
    #[error("LiveKit could not be reached")]
    Unavailable,
    #[error("LiveKit answered with status {0}")]
    Status(u16),
    #[error("LiveKit sent an unreadable answer")]
    InvalidResponse,
}

/// One connection in a room: the GMED user and LiveKit's participant `sid`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomParticipant {
    pub user_id: Uuid,
    pub session_id: String,
}

enum Answer {
    Body(Value),
    NotFound,
}

impl VideoService {
    async fn twirp(&self, method: &str, body: Value, grant: Value) -> Result<Answer, LiveKitError> {
        let token = admin_token(
            &self.config.api_key,
            &self.config.api_secret,
            grant,
            Utc::now(),
        );
        let body = serde_json::to_vec(&body).map_err(|_| LiveKitError::InvalidResponse)?;
        let mut response = self
            .client
            .post(format!(
                "{}/twirp/livekit.RoomService/{method}",
                self.config.livekit_url
            ))
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header(reqwest::header::AUTHORIZATION, format!("Bearer {token}"))
            .body(body)
            .send()
            .await
            .map_err(|error| {
                tracing::warn!(method, error = %error.without_url(), "livekit request failed");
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
        let value = serde_json::from_slice::<Value>(&bytes).ok();
        if (200..300).contains(&status) {
            return value.map(Answer::Body).ok_or_else(|| {
                tracing::warn!(method, status, "livekit answer is not JSON");
                LiveKitError::InvalidResponse
            });
        }
        let not_found = status == 404
            && value
                .as_ref()
                .and_then(|value| value.get("code"))
                .and_then(Value::as_str)
                == Some("not_found");
        if not_found {
            return Ok(Answer::NotFound);
        }
        tracing::warn!(method, status, "livekit refused the request");
        Err(LiveKitError::Status(status))
    }

    /// Names of the rooms that exist on the server.
    pub async fn list_rooms(&self) -> Result<Vec<String>, LiveKitError> {
        let answer = self
            .twirp("ListRooms", json!({}), json!({ "roomList": true }))
            .await?;
        // ListRooms has no "unknown" case: a 404 is a fault, never "no rooms".
        let Answer::Body(value) = answer else {
            return Err(LiveKitError::Status(404));
        };
        let Some(rooms) = array_field(&value, "rooms")? else {
            return Ok(Vec::new());
        };
        Ok(rooms
            .iter()
            .filter_map(|room| room.get("name").and_then(Value::as_str))
            .map(str::to_string)
            .collect())
    }

    /// Who is connected to `room`; an unknown room is empty. Identities that
    /// are not a GMED user id are skipped.
    pub async fn list_participants(
        &self,
        room: &str,
    ) -> Result<Vec<RoomParticipant>, LiveKitError> {
        let answer = self
            .twirp(
                "ListParticipants",
                json!({ "room": room }),
                json!({ "roomAdmin": true, "room": room }),
            )
            .await?;
        let Answer::Body(value) = answer else {
            return Ok(Vec::new());
        };
        let Some(participants) = array_field(&value, "participants")? else {
            return Ok(Vec::new());
        };
        Ok(participants
            .iter()
            .filter_map(|participant| {
                let user_id = participant
                    .get("identity")
                    .and_then(Value::as_str)
                    .and_then(|identity| Uuid::parse_str(identity).ok())?;
                let session_id = participant.get("sid").and_then(Value::as_str)?;
                Some(RoomParticipant {
                    user_id,
                    session_id: session_id.to_string(),
                })
            })
            .collect())
    }

    /// Disconnects `user_id` from `room`; already gone is fine.
    pub async fn remove_participant(&self, room: &str, user_id: Uuid) -> Result<(), LiveKitError> {
        self.twirp(
            "RemoveParticipant",
            json!({ "room": room, "identity": user_id.to_string() }),
            json!({ "roomAdmin": true, "room": room }),
        )
        .await
        .map(|_| ())
    }

    /// Closes `room` for everyone in it; an unknown room is fine.
    pub async fn delete_room(&self, room: &str) -> Result<(), LiveKitError> {
        self.twirp(
            "DeleteRoom",
            json!({ "room": room }),
            json!({ "roomCreate": true }),
        )
        .await
        .map(|_| ())
    }
}

/// A missing field is an empty list (Twirp omits empty repeated fields);
/// anything other than an array is an unreadable answer.
fn array_field<'a>(value: &'a Value, name: &str) -> Result<Option<&'a Vec<Value>>, LiveKitError> {
    match value.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(items)) => Ok(Some(items)),
        Some(_) => Err(LiveKitError::InvalidResponse),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::VideoConfig;
    use crate::video::VideoService;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use axum::Router;
    use axum::body::Bytes;
    use axum::extract::State;
    use axum::http::{HeaderMap, StatusCode, Uri};
    use axum::response::{IntoResponse, Response};
    use jsonwebtoken::{Algorithm, DecodingKey, Validation};
    use secrecy::SecretString;
    use serde_json::{Value, json};
    use uuid::Uuid;

    const TEST_SECRET: &str = "fake-livekit-secret-for-unit-tests-only-0000";
    const ROOM: &str = "gmed-0123456789abcdef0123456789abcdef";

    struct Seen {
        path: String,
        content_type: String,
        authorization: String,
        body: Value,
    }

    /// A stand-in Twirp RoomService: answers per method, records requests.
    #[derive(Clone, Default)]
    struct FakeTwirp {
        answers: Arc<Mutex<HashMap<String, (u16, String)>>>,
        seen: Arc<Mutex<Vec<Seen>>>,
    }

    impl FakeTwirp {
        fn answer(&self, method: &str, status: u16, body: &str) {
            self.answers
                .lock()
                .unwrap()
                .insert(method.to_string(), (status, body.to_string()));
        }

        fn last(&self) -> Seen {
            self.seen.lock().unwrap().pop().expect("a request")
        }
    }

    async fn fake_twirp(
        State(fake): State<FakeTwirp>,
        uri: Uri,
        headers: HeaderMap,
        body: Bytes,
    ) -> Response {
        let header = |name: &str| {
            headers
                .get(name)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default()
                .to_string()
        };
        let path = uri.path().to_string();
        let method = path.rsplit('/').next().unwrap_or_default().to_string();
        fake.seen.lock().unwrap().push(Seen {
            path,
            content_type: header("content-type"),
            authorization: header("authorization"),
            body: serde_json::from_slice(&body).unwrap_or(Value::Null),
        });
        let (status, body) = fake
            .answers
            .lock()
            .unwrap()
            .get(&method)
            .cloned()
            .unwrap_or((404, "404 page not found".to_string()));
        (StatusCode::from_u16(status).unwrap(), body).into_response()
    }

    async fn start_fake_twirp() -> (VideoService, FakeTwirp) {
        let fake = FakeTwirp::default();
        let router = Router::new().fallback(fake_twirp).with_state(fake.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        let video = VideoService::new(VideoConfig {
            livekit_url: format!("http://{address}"),
            api_key: "test-key".into(),
            api_secret: SecretString::from(TEST_SECRET.to_string()),
        });
        (video, fake)
    }

    /// The claims of the bearer token a request carried.
    fn bearer_claims(seen: &Seen) -> Value {
        let token = seen
            .authorization
            .strip_prefix("Bearer ")
            .expect("bearer token");
        let mut validation = Validation::new(Algorithm::HS256);
        validation.set_required_spec_claims(&["iss", "nbf", "exp"]);
        validation.set_issuer(&["test-key"]);
        jsonwebtoken::decode::<Value>(
            token,
            &DecodingKey::from_secret(TEST_SECRET.as_bytes()).unwrap(),
            &validation,
        )
        .unwrap()
        .claims
    }

    fn assert_twirp_request(seen: &Seen, method: &str, body: Value, video: Value) {
        assert_eq!(seen.path, format!("/twirp/livekit.RoomService/{method}"));
        assert_eq!(seen.content_type, "application/json");
        assert_eq!(seen.body, body);
        let claims = bearer_claims(seen);
        assert_eq!(claims["video"], video, "{claims}");
        assert_eq!(
            claims["exp"].as_i64().unwrap() - claims["nbf"].as_i64().unwrap(),
            60
        );
        assert!(claims.get("sub").is_none(), "{claims}");
    }

    #[tokio::test]
    async fn list_participants_returns_user_ids_and_session_ids() {
        let (video, fake) = start_fake_twirp().await;
        let first = Uuid::new_v4();
        let second = Uuid::new_v4();
        fake.answer(
            "ListParticipants",
            200,
            &json!({ "participants": [
                { "sid": "PA_first00000001", "identity": first.to_string(), "state": "ACTIVE",
                  "joined_at": "1797181436", "permission": { "can_publish": true } },
                { "sid": "PA_notauser00001", "identity": "not-a-uuid", "state": "ACTIVE" },
                { "sid": "PA_second0000001", "identity": second.to_string(), "state": "ACTIVE" },
            ] })
            .to_string(),
        );

        let participants = video.list_participants(ROOM).await.unwrap();

        assert_eq!(
            participants,
            vec![
                RoomParticipant {
                    user_id: first,
                    session_id: "PA_first00000001".into()
                },
                RoomParticipant {
                    user_id: second,
                    session_id: "PA_second0000001".into()
                },
            ]
        );
        assert_twirp_request(
            &fake.last(),
            "ListParticipants",
            json!({ "room": ROOM }),
            json!({ "roomAdmin": true, "room": ROOM }),
        );
    }

    #[tokio::test]
    async fn an_unknown_room_is_empty_not_an_error() {
        let (video, fake) = start_fake_twirp().await;
        for answer in [
            (200, r#"{"participants":[]}"#),
            (200, "{}"),
            (
                404,
                r#"{"code":"not_found","msg":"requested room does not exist"}"#,
            ),
        ] {
            fake.answer("ListParticipants", answer.0, answer.1);
            assert_eq!(video.list_participants(ROOM).await, Ok(Vec::new()));
        }

        fake.answer(
            "RemoveParticipant",
            404,
            r#"{"code":"not_found","msg":"participant does not exist"}"#,
        );
        assert_eq!(video.remove_participant(ROOM, Uuid::new_v4()).await, Ok(()));
        fake.answer(
            "DeleteRoom",
            404,
            r#"{"code":"not_found","msg":"requested room does not exist"}"#,
        );
        assert_eq!(video.delete_room(ROOM).await, Ok(()));
    }

    #[tokio::test]
    async fn a_404_without_not_found_and_other_statuses_are_errors() {
        let (video, fake) = start_fake_twirp().await;
        // No answer configured: a plain 404 such as a wrong path or proxy.
        assert_eq!(
            video.list_participants(ROOM).await,
            Err(LiveKitError::Status(404))
        );
        assert_eq!(
            video.delete_room(ROOM).await,
            Err(LiveKitError::Status(404))
        );
        assert_eq!(
            video.remove_participant(ROOM, Uuid::new_v4()).await,
            Err(LiveKitError::Status(404))
        );
        fake.answer(
            "ListParticipants",
            404,
            r#"{"code":"bad_route","msg":"no handler"}"#,
        );
        assert_eq!(
            video.list_participants(ROOM).await,
            Err(LiveKitError::Status(404))
        );
        fake.answer(
            "DeleteRoom",
            401,
            r#"{"code":"unauthenticated","msg":"permissions denied"}"#,
        );
        assert_eq!(
            video.delete_room(ROOM).await,
            Err(LiveKitError::Status(401))
        );
        fake.answer(
            "ListRooms",
            404,
            r#"{"code":"not_found","msg":"requested room does not exist"}"#,
        );
        assert_eq!(video.list_rooms().await, Err(LiveKitError::Status(404)));
        fake.answer("ListRooms", 500, "oops");
        assert_eq!(video.list_rooms().await, Err(LiveKitError::Status(500)));
        fake.answer("ListParticipants", 200, "not json");
        assert_eq!(
            video.list_participants(ROOM).await,
            Err(LiveKitError::InvalidResponse)
        );
        fake.answer("ListRooms", 200, r#"{"rooms":"nope"}"#);
        assert_eq!(video.list_rooms().await, Err(LiveKitError::InvalidResponse));
    }

    #[tokio::test]
    async fn delete_room_sends_the_room_create_grant() {
        let (video, fake) = start_fake_twirp().await;
        fake.answer("DeleteRoom", 200, "{}");
        assert_eq!(video.delete_room(ROOM).await, Ok(()));
        assert_twirp_request(
            &fake.last(),
            "DeleteRoom",
            json!({ "room": ROOM }),
            json!({ "roomCreate": true }),
        );
    }

    #[tokio::test]
    async fn list_rooms_and_remove_participant_send_their_grants() {
        let (video, fake) = start_fake_twirp().await;
        fake.answer(
            "ListRooms",
            200,
            &json!({ "rooms": [
                { "sid": "RM_one", "name": ROOM, "num_participants": 2 },
                { "sid": "RM_two", "name": "gmed-ffffffffffffffffffffffffffffffff" },
            ] })
            .to_string(),
        );
        assert_eq!(
            video.list_rooms().await,
            Ok(vec![
                ROOM.to_string(),
                "gmed-ffffffffffffffffffffffffffffffff".to_string()
            ])
        );
        assert_twirp_request(
            &fake.last(),
            "ListRooms",
            json!({}),
            json!({ "roomList": true }),
        );
        fake.answer("ListRooms", 200, "{}");
        assert_eq!(video.list_rooms().await, Ok(Vec::new()));

        let user_id = Uuid::new_v4();
        fake.answer("RemoveParticipant", 200, "{}");
        assert_eq!(video.remove_participant(ROOM, user_id).await, Ok(()));
        assert_twirp_request(
            &fake.last(),
            "RemoveParticipant",
            json!({ "room": ROOM, "identity": user_id.to_string() }),
            json!({ "roomAdmin": true, "room": ROOM }),
        );
    }
}
