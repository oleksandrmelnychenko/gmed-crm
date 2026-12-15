use std::fmt;

use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use uuid::Uuid;

use super::token::admin_token;

pub const MAX_RESPONSE_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveKitError {
    Unavailable,
    Status(u16),
    InvalidResponse,
}

impl fmt::Display for LiveKitError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable => formatter.write_str("LiveKit could not be reached"),
            Self::Status(status) => write!(formatter, "LiveKit answered with status {status}"),
            Self::InvalidResponse => formatter.write_str("LiveKit sent an unreadable answer"),
        }
    }
}

impl std::error::Error for LiveKitError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomParticipant {
    pub identity: String,
    pub user_id: Option<Uuid>,
    pub session_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TwirpRequest {
    pub method: &'static str,
    pub url: String,
    pub authorization: String,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TwirpAnswer {
    Body(Value),
    NotFound,
}

pub fn build_twirp_request(
    livekit_url: &str,
    api_key: &str,
    api_secret: &str,
    method: &'static str,
    body: Value,
    grant: Value,
    now: DateTime<Utc>,
) -> Result<TwirpRequest, LiveKitError> {
    let token = admin_token(api_key, api_secret, grant, now);
    let body = serde_json::to_vec(&body).map_err(|_| LiveKitError::InvalidResponse)?;
    Ok(TwirpRequest {
        method,
        url: format!("{livekit_url}/twirp/livekit.RoomService/{method}"),
        authorization: format!("Bearer {token}"),
        body,
    })
}

pub fn list_rooms_request(
    livekit_url: &str,
    api_key: &str,
    api_secret: &str,
    now: DateTime<Utc>,
) -> Result<TwirpRequest, LiveKitError> {
    build_twirp_request(
        livekit_url,
        api_key,
        api_secret,
        "ListRooms",
        json!({}),
        json!({ "roomList": true }),
        now,
    )
}

pub fn list_participants_request(
    livekit_url: &str,
    api_key: &str,
    api_secret: &str,
    room: &str,
    now: DateTime<Utc>,
) -> Result<TwirpRequest, LiveKitError> {
    build_twirp_request(
        livekit_url,
        api_key,
        api_secret,
        "ListParticipants",
        json!({ "room": room }),
        json!({ "roomAdmin": true, "room": room }),
        now,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CreateRoomSpec<'a> {
    pub room: &'a str,
    pub max_participants: u32,
    pub empty_timeout_seconds: u32,
    pub departure_timeout_seconds: u32,
}

pub fn create_room_request(
    livekit_url: &str,
    api_key: &str,
    api_secret: &str,
    spec: CreateRoomSpec<'_>,
    now: DateTime<Utc>,
) -> Result<TwirpRequest, LiveKitError> {
    build_twirp_request(
        livekit_url,
        api_key,
        api_secret,
        "CreateRoom",
        json!({
            "name": spec.room,
            "max_participants": spec.max_participants,
            "empty_timeout": spec.empty_timeout_seconds,
            "departure_timeout": spec.departure_timeout_seconds,
        }),
        json!({ "roomCreate": true }),
        now,
    )
}

pub fn remove_participant_identity_request(
    livekit_url: &str,
    api_key: &str,
    api_secret: &str,
    room: &str,
    identity: &str,
    now: DateTime<Utc>,
) -> Result<TwirpRequest, LiveKitError> {
    build_twirp_request(
        livekit_url,
        api_key,
        api_secret,
        "RemoveParticipant",
        json!({ "room": room, "identity": identity }),
        json!({ "roomAdmin": true, "room": room }),
        now,
    )
}

pub fn remove_participant_request(
    livekit_url: &str,
    api_key: &str,
    api_secret: &str,
    room: &str,
    user_id: Uuid,
    now: DateTime<Utc>,
) -> Result<TwirpRequest, LiveKitError> {
    let identity = user_id.to_string();
    remove_participant_identity_request(livekit_url, api_key, api_secret, room, &identity, now)
}

pub fn delete_room_request(
    livekit_url: &str,
    api_key: &str,
    api_secret: &str,
    room: &str,
    now: DateTime<Utc>,
) -> Result<TwirpRequest, LiveKitError> {
    build_twirp_request(
        livekit_url,
        api_key,
        api_secret,
        "DeleteRoom",
        json!({ "room": room }),
        json!({ "roomCreate": true }),
        now,
    )
}

pub fn parse_twirp_response(
    method: &str,
    status: u16,
    bytes: &[u8],
) -> Result<TwirpAnswer, LiveKitError> {
    if bytes.len() > MAX_RESPONSE_BYTES {
        return Err(LiveKitError::InvalidResponse);
    }
    let value = serde_json::from_slice::<Value>(bytes).ok();
    if (200..300).contains(&status) {
        return value.map(TwirpAnswer::Body).ok_or_else(|| {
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
        return Ok(TwirpAnswer::NotFound);
    }
    tracing::warn!(method, status, "livekit refused the request");
    Err(LiveKitError::Status(status))
}

pub fn parse_list_rooms_answer(answer: TwirpAnswer) -> Result<Vec<String>, LiveKitError> {
    let TwirpAnswer::Body(value) = answer else {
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

pub fn parse_list_participants_answer(
    answer: TwirpAnswer,
) -> Result<Vec<RoomParticipant>, LiveKitError> {
    let TwirpAnswer::Body(value) = answer else {
        return Ok(Vec::new());
    };
    let Some(participants) = array_field(&value, "participants")? else {
        return Ok(Vec::new());
    };
    Ok(participants
        .iter()
        .filter_map(|participant| {
            let identity = participant
                .get("identity")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())?;
            let session_id = participant.get("sid").and_then(Value::as_str)?;
            Some(RoomParticipant {
                identity: identity.to_string(),
                user_id: Uuid::parse_str(identity).ok(),
                session_id: session_id.to_string(),
            })
        })
        .collect())
}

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
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use axum::Router;
    use axum::body::Bytes;
    use axum::extract::State;
    use axum::http::{HeaderMap, StatusCode, Uri};
    use axum::response::{IntoResponse, Response};
    use jsonwebtoken::{Algorithm, DecodingKey, Validation};
    use serde_json::{Value, json};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use uuid::Uuid;

    const TEST_SECRET: &str = "fake-livekit-secret-for-unit-tests-only-0000";
    const ROOM: &str = "gmed-0123456789abcdef0123456789abcdef";

    struct Seen {
        path: String,
        content_type: String,
        authorization: String,
        body: Value,
    }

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

    struct TestVideoClient {
        livekit_url: String,
        api_key: String,
        api_secret: String,
    }

    impl TestVideoClient {
        async fn send(&self, request: TwirpRequest) -> Result<TwirpAnswer, LiveKitError> {
            let without_scheme = request
                .url
                .strip_prefix("http://")
                .expect("test server uses http://");
            let (host_port, path) = without_scheme
                .split_once('/')
                .map(|(host, rest)| (host, format!("/{rest}")))
                .expect("request URL contains path");
            let mut stream = tokio::net::TcpStream::connect(host_port)
                .await
                .map_err(|_| LiveKitError::Unavailable)?;
            let header = format!(
                "POST {path} HTTP/1.1\r\nHost: {host_port}\r\nContent-Type: application/json\r\nAuthorization: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                request.authorization,
                request.body.len()
            );
            stream
                .write_all(header.as_bytes())
                .await
                .map_err(|_| LiveKitError::Unavailable)?;
            stream
                .write_all(&request.body)
                .await
                .map_err(|_| LiveKitError::Unavailable)?;
            let mut raw = Vec::new();
            stream
                .read_to_end(&mut raw)
                .await
                .map_err(|_| LiveKitError::Unavailable)?;
            let split = raw
                .windows(4)
                .position(|window| window == b"\r\n\r\n")
                .ok_or(LiveKitError::InvalidResponse)?;
            let head =
                std::str::from_utf8(&raw[..split]).map_err(|_| LiveKitError::InvalidResponse)?;
            let status: u16 = head
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .and_then(|code| code.parse().ok())
                .ok_or(LiveKitError::InvalidResponse)?;
            let body = &raw[split + 4..];
            parse_twirp_response(request.method, status, body)
        }

        async fn list_rooms(&self) -> Result<Vec<String>, LiveKitError> {
            let request = list_rooms_request(
                &self.livekit_url,
                &self.api_key,
                &self.api_secret,
                Utc::now(),
            )?;
            let answer = self.send(request).await?;
            parse_list_rooms_answer(answer)
        }

        async fn list_participants(
            &self,
            room: &str,
        ) -> Result<Vec<RoomParticipant>, LiveKitError> {
            let request = list_participants_request(
                &self.livekit_url,
                &self.api_key,
                &self.api_secret,
                room,
                Utc::now(),
            )?;
            let answer = self.send(request).await?;
            parse_list_participants_answer(answer)
        }

        async fn remove_participant(&self, room: &str, user_id: Uuid) -> Result<(), LiveKitError> {
            let request = remove_participant_request(
                &self.livekit_url,
                &self.api_key,
                &self.api_secret,
                room,
                user_id,
                Utc::now(),
            )?;
            self.send(request).await.map(|_| ())
        }

        async fn delete_room(&self, room: &str) -> Result<(), LiveKitError> {
            let request = delete_room_request(
                &self.livekit_url,
                &self.api_key,
                &self.api_secret,
                room,
                Utc::now(),
            )?;
            self.send(request).await.map(|_| ())
        }
    }

    async fn start_fake_twirp() -> (TestVideoClient, FakeTwirp) {
        let fake = FakeTwirp::default();
        let router = Router::new().fallback(fake_twirp).with_state(fake.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        let video = TestVideoClient {
            livekit_url: format!("http://{address}"),
            api_key: "test-key".into(),
            api_secret: TEST_SECRET.to_string(),
        };
        (video, fake)
    }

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
                    identity: first.to_string(),
                    user_id: Some(first),
                    session_id: "PA_first00000001".into()
                },
                RoomParticipant {
                    identity: "not-a-uuid".into(),
                    user_id: None,
                    session_id: "PA_notauser00001".into()
                },
                RoomParticipant {
                    identity: second.to_string(),
                    user_id: Some(second),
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
