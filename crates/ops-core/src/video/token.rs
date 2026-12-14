use std::fmt;

use chrono::{DateTime, Utc};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub const JOIN_TOKEN_SECONDS: i64 = 120;
pub const ADMIN_TOKEN_SECONDS: i64 = 60;
const WEBHOOK_CLOCK_SKEW_SECONDS: i64 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebhookAuthError {
    Missing,
    InvalidToken,
    Expired,
    NotYetValid,
    BodyMismatch,
}

impl fmt::Display for WebhookAuthError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::Missing => "webhook authorization missing",
            Self::InvalidToken => "webhook authorization invalid",
            Self::Expired => "webhook authorization expired",
            Self::NotYetValid => "webhook authorization not yet valid",
            Self::BodyMismatch => "webhook body does not match its signature",
        };
        formatter.write_str(message)
    }
}

impl std::error::Error for WebhookAuthError {}

const BASE64_STANDARD_TABLE: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn encode_base64_standard(input: &[u8]) -> String {
    let mut output = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        output.push(BASE64_STANDARD_TABLE[((triple >> 18) & 0x3f) as usize] as char);
        output.push(BASE64_STANDARD_TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            output.push(BASE64_STANDARD_TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            output.push('=');
        }
        if chunk.len() > 2 {
            output.push(BASE64_STANDARD_TABLE[(triple & 0x3f) as usize] as char);
        } else {
            output.push('=');
        }
    }
    output
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&a, &b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    std::hint::black_box(diff) == 0
}

fn sign(secret: &str, claims: &Value) -> String {
    let key =
        EncodingKey::from_secret(secret.as_bytes()).expect("the LiveKit API secret is not empty");
    jsonwebtoken::encode(&Header::new(Algorithm::HS256), claims, &key)
        .expect("HS256 signing of JSON claims does not fail")
}

pub fn join_token(
    api_key: &str,
    secret: &str,
    room: &str,
    user_id: Uuid,
    now: DateTime<Utc>,
) -> String {
    let nbf = now.timestamp();
    sign(
        secret,
        &json!({
            "iss": api_key,
            "sub": user_id.to_string(),
            "nbf": nbf,
            "exp": nbf + JOIN_TOKEN_SECONDS,
            "video": {
                "roomJoin": true,
                "room": room,
                "canPublish": true,
                "canSubscribe": true,
                "canPublishData": false,
                "canPublishSources": ["camera", "microphone", "screen_share", "screen_share_audio"],
            },
        }),
    )
}

pub fn admin_token(api_key: &str, secret: &str, video: Value, now: DateTime<Utc>) -> String {
    let nbf = now.timestamp();
    sign(
        secret,
        &json!({
            "iss": api_key,
            "nbf": nbf,
            "exp": nbf + ADMIN_TOKEN_SECONDS,
            "video": video,
        }),
    )
}

#[derive(Deserialize)]
struct WebhookClaims {
    exp: i64,
    nbf: i64,
    sha256: String,
}

pub fn verify_webhook(
    api_key: &str,
    secret: &str,
    authorization: &str,
    body: &[u8],
    now: DateTime<Utc>,
) -> Result<(), WebhookAuthError> {
    let authorization = authorization.trim();
    let token = authorization
        .strip_prefix("Bearer ")
        .unwrap_or(authorization)
        .trim();
    if token.is_empty() {
        return Err(WebhookAuthError::Missing);
    }
    let key =
        DecodingKey::from_secret(secret.as_bytes()).map_err(|_| WebhookAuthError::InvalidToken)?;
    let mut validation = Validation::new(Algorithm::HS256);
    validation.validate_exp = false;
    validation.validate_nbf = false;
    validation.set_required_spec_claims(&["iss", "exp", "nbf"]);
    validation.set_issuer(&[api_key]);
    let claims = jsonwebtoken::decode::<WebhookClaims>(token, &key, &validation)
        .map_err(|_| WebhookAuthError::InvalidToken)?
        .claims;

    let now = now.timestamp();
    if claims.nbf > now.saturating_add(WEBHOOK_CLOCK_SKEW_SECONDS) {
        return Err(WebhookAuthError::NotYetValid);
    }
    if claims.exp < now.saturating_sub(WEBHOOK_CLOCK_SKEW_SECONDS) {
        return Err(WebhookAuthError::Expired);
    }
    let body_hash = encode_base64_standard(&Sha256::digest(body));
    if !constant_time_eq(body_hash.as_bytes(), claims.sha256.as_bytes()) {
        return Err(WebhookAuthError::BodyMismatch);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{DateTime, Utc};
    use jsonwebtoken::{Algorithm, DecodingKey, Validation};
    use serde_json::{Value, json};
    use uuid::Uuid;

    const TEST_SECRET: &str = "fake-livekit-secret-for-unit-tests-only-0000";
    const PROBE_KEY_FILE: &str =
        include_str!("../../../server/tests/fixtures/livekit/probe-key.txt");

    const CAPTURED: [(&[u8], &str, i64, i64); 5] = [
        (
            include_bytes!("../../../server/tests/fixtures/livekit/participant_joined.json"),
            include_str!(
                "../../../server/tests/fixtures/livekit/participant_joined.authorization.txt"
            ),
            1_797_181_301,
            1_797_181_601,
        ),
        (
            include_bytes!("../../../server/tests/fixtures/livekit/participant_left.json"),
            include_str!(
                "../../../server/tests/fixtures/livekit/participant_left.authorization.txt"
            ),
            1_797_181_324,
            1_797_181_624,
        ),
        (
            include_bytes!("../../../server/tests/fixtures/livekit/room_finished.json"),
            include_str!("../../../server/tests/fixtures/livekit/room_finished.authorization.txt"),
            1_797_181_346,
            1_797_181_646,
        ),
        (
            include_bytes!("../../../server/tests/fixtures/livekit/reconnect_left.json"),
            include_str!("../../../server/tests/fixtures/livekit/reconnect_left.authorization.txt"),
            1_797_181_316,
            1_797_181_616,
        ),
        (
            include_bytes!("../../../server/tests/fixtures/livekit/reconnect_joined.json"),
            include_str!(
                "../../../server/tests/fixtures/livekit/reconnect_joined.authorization.txt"
            ),
            1_797_181_316,
            1_797_181_616,
        ),
    ];

    fn probe_value(name: &str) -> String {
        PROBE_KEY_FILE
            .lines()
            .find_map(|line| line.trim().strip_prefix(&format!("{name}=")))
            .unwrap_or_else(|| panic!("{name} in probe-key.txt"))
            .trim()
            .to_string()
    }

    fn probe_credentials() -> (String, String) {
        (probe_value("key"), probe_value("secret"))
    }

    fn at(seconds: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(seconds, 0).unwrap()
    }

    #[test]
    fn base64_standard_matches_rfc_4648_vectors() {
        assert_eq!(encode_base64_standard(b""), "");
        assert_eq!(encode_base64_standard(b"f"), "Zg==");
        assert_eq!(encode_base64_standard(b"fo"), "Zm8=");
        assert_eq!(encode_base64_standard(b"foo"), "Zm9v");
        assert_eq!(encode_base64_standard(b"foob"), "Zm9vYg==");
        assert_eq!(encode_base64_standard(b"fooba"), "Zm9vYmE=");
        assert_eq!(encode_base64_standard(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn join_token_carries_exactly_the_agreed_grants() {
        let user_id = Uuid::new_v4();
        let room = "gmed-0123456789abcdef0123456789abcdef";
        let now = at(1_797_181_301);
        let token = join_token("test-key", TEST_SECRET, room, user_id, now);

        let header = jsonwebtoken::decode_header(&token).unwrap();
        assert_eq!(header.alg, Algorithm::HS256);

        let mut validation = Validation::new(Algorithm::HS256);
        validation.validate_exp = false;
        validation.set_required_spec_claims(&["iss", "sub", "nbf", "exp"]);
        let claims = jsonwebtoken::decode::<Value>(
            &token,
            &DecodingKey::from_secret(TEST_SECRET.as_bytes()).unwrap(),
            &validation,
        )
        .unwrap()
        .claims;

        assert_eq!(claims["iss"], "test-key");
        assert_eq!(claims["sub"], user_id.to_string());
        assert_eq!(claims["nbf"], json!(now.timestamp()));
        assert_eq!(
            claims["exp"].as_i64().unwrap() - claims["nbf"].as_i64().unwrap(),
            120
        );
        assert_eq!(
            claims["video"],
            json!({
                "roomJoin": true,
                "room": room,
                "canPublish": true,
                "canSubscribe": true,
                "canPublishData": false,
                "canPublishSources": ["camera", "microphone", "screen_share", "screen_share_audio"],
            })
        );
        assert!(claims.get("name").is_none(), "{claims}");
        assert!(claims.get("metadata").is_none(), "{claims}");
        let mut keys = claims
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>();
        keys.sort_unstable();
        assert_eq!(keys, ["exp", "iss", "nbf", "sub", "video"]);
    }

    #[test]
    fn the_captured_webhook_passes_with_the_probe_key() {
        let (key, secret) = probe_credentials();
        for (body, authorization, nbf, exp) in CAPTURED {
            assert_eq!(
                verify_webhook(&key, &secret, authorization, body, at(nbf)),
                Ok(()),
                "{authorization}"
            );
            assert_eq!(
                verify_webhook(&key, &secret, authorization, body, at(exp)),
                Ok(())
            );
            assert_eq!(
                verify_webhook(
                    &key,
                    &secret,
                    &format!("Bearer {authorization}"),
                    body,
                    at(nbf + 60)
                ),
                Ok(())
            );
        }
    }

    #[test]
    fn a_changed_body_fails() {
        let (key, secret) = probe_credentials();
        let (body, authorization, nbf, _) = CAPTURED[0];
        let mut trailing_space = body.to_vec();
        trailing_space.push(b' ');
        assert_eq!(
            verify_webhook(&key, &secret, authorization, &trailing_space, at(nbf)),
            Err(WebhookAuthError::BodyMismatch)
        );
        assert_eq!(
            verify_webhook(&key, &secret, authorization, CAPTURED[1].0, at(nbf)),
            Err(WebhookAuthError::BodyMismatch)
        );
        assert_eq!(
            verify_webhook(&key, &secret, authorization, b"", at(nbf)),
            Err(WebhookAuthError::BodyMismatch)
        );
    }

    #[test]
    fn a_wrong_secret_fails() {
        let (key, secret) = probe_credentials();
        let (body, authorization, nbf, _) = CAPTURED[0];
        assert_eq!(
            verify_webhook(&key, TEST_SECRET, authorization, body, at(nbf)),
            Err(WebhookAuthError::InvalidToken)
        );
        assert_eq!(
            verify_webhook("test-key", &secret, authorization, body, at(nbf)),
            Err(WebhookAuthError::InvalidToken)
        );
        for broken in ["", "Bearer ", "not-a-jwt", "a.b.c"] {
            assert!(verify_webhook(&key, &secret, broken, body, at(nbf)).is_err());
        }
    }

    #[test]
    fn an_expired_signature_fails() {
        let (key, secret) = probe_credentials();
        for (body, authorization, _, exp) in CAPTURED {
            assert_eq!(
                verify_webhook(&key, &secret, authorization, body, at(exp + 10)),
                Ok(())
            );
            assert_eq!(
                verify_webhook(&key, &secret, authorization, body, at(exp + 11)),
                Err(WebhookAuthError::Expired)
            );
            assert_eq!(
                verify_webhook(&key, &secret, authorization, body, at(exp + 86_400)),
                Err(WebhookAuthError::Expired)
            );
        }
    }

    #[test]
    fn a_signature_from_the_future_fails() {
        let (key, secret) = probe_credentials();
        let (body, authorization, nbf, _) = CAPTURED[0];
        assert_eq!(
            verify_webhook(&key, &secret, authorization, body, at(nbf - 10)),
            Ok(())
        );
        assert_eq!(
            verify_webhook(&key, &secret, authorization, body, at(nbf - 11)),
            Err(WebhookAuthError::NotYetValid)
        );
    }
}
