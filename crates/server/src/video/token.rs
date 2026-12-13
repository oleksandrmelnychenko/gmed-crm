//! LiveKit access tokens (HS256 JWT signed with the API secret) and the
//! check of the token LiveKit signs its webhooks with.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use chrono::{DateTime, Utc};
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use uuid::Uuid;

/// Lifetime of a join token: enough to connect, useless when leaked later.
pub const JOIN_TOKEN_SECONDS: i64 = 120;
/// Lifetime of the token of one room API request.
pub const ADMIN_TOKEN_SECONDS: i64 = 60;
/// Clock difference to LiveKit tolerated on `nbf` and `exp` of a webhook.
const WEBHOOK_CLOCK_SKEW_SECONDS: i64 = 10;

/// Why a webhook was refused. Carries no part of the token or the body.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum WebhookAuthError {
    #[error("webhook authorization missing")]
    Missing,
    /// Malformed, wrong algorithm, wrong signature, wrong issuer or a
    /// required claim is missing.
    #[error("webhook authorization invalid")]
    InvalidToken,
    #[error("webhook authorization expired")]
    Expired,
    #[error("webhook authorization not yet valid")]
    NotYetValid,
    #[error("webhook body does not match its signature")]
    BodyMismatch,
}

fn sign(secret: &SecretString, claims: &Value) -> String {
    let key = EncodingKey::from_secret(secret.expose_secret().as_bytes())
        .expect("the LiveKit API secret is not empty");
    jsonwebtoken::encode(&Header::new(Algorithm::HS256), claims, &key)
        .expect("HS256 signing of JSON claims does not fail")
}

/// `iss` = API key, `sub` = GMED user id, valid from `now` for 2 minutes,
/// and only the grants of the agreed list: no name, metadata or admin grant.
pub fn join_token(
    api_key: &str,
    secret: &SecretString,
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

/// The bearer token of one room API request with the given `video` grant.
pub(crate) fn admin_token(
    api_key: &str,
    secret: &SecretString,
    video: Value,
    now: DateTime<Utc>,
) -> String {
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
    /// Standard base64 of the SHA-256 of the raw body.
    sha256: String,
}

/// LiveKit sends a bare JWT (a `Bearer ` prefix is accepted too): HS256 only,
/// issuer = our API key, `nbf`/`exp` checked against `now` with 10 s of
/// skew, and its `sha256` claim equal to the hash of `body` (constant time).
pub fn verify_webhook(
    api_key: &str,
    secret: &SecretString,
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
    let key = DecodingKey::from_secret(secret.expose_secret().as_bytes())
        .map_err(|_| WebhookAuthError::InvalidToken)?;
    let mut validation = Validation::new(Algorithm::HS256);
    // `jsonwebtoken` compares exp/nbf with the system clock; they are checked
    // against `now` below instead.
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
    let body_hash = STANDARD.encode(Sha256::digest(body));
    if !bool::from(body_hash.as_bytes().ct_eq(claims.sha256.as_bytes())) {
        return Err(WebhookAuthError::BodyMismatch);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::VideoConfig;
    use crate::video::VideoService;
    use chrono::{DateTime, Utc};
    use jsonwebtoken::{Algorithm, DecodingKey, Validation};
    use secrecy::SecretString;
    use serde_json::{Value, json};
    use uuid::Uuid;

    const TEST_SECRET: &str = "fake-livekit-secret-for-unit-tests-only-0000";
    const PROBE_KEY_FILE: &str = include_str!("../../tests/fixtures/livekit/probe-key.txt");

    /// (body, Authorization value, `nbf`, `exp`) of each captured webhook;
    /// the windows are those of the fixtures README.
    const CAPTURED: [(&[u8], &str, i64, i64); 5] = [
        (
            include_bytes!("../../tests/fixtures/livekit/participant_joined.json"),
            include_str!("../../tests/fixtures/livekit/participant_joined.authorization.txt"),
            1_797_181_301,
            1_797_181_601,
        ),
        (
            include_bytes!("../../tests/fixtures/livekit/participant_left.json"),
            include_str!("../../tests/fixtures/livekit/participant_left.authorization.txt"),
            1_797_181_324,
            1_797_181_624,
        ),
        (
            include_bytes!("../../tests/fixtures/livekit/room_finished.json"),
            include_str!("../../tests/fixtures/livekit/room_finished.authorization.txt"),
            1_797_181_346,
            1_797_181_646,
        ),
        (
            include_bytes!("../../tests/fixtures/livekit/reconnect_left.json"),
            include_str!("../../tests/fixtures/livekit/reconnect_left.authorization.txt"),
            1_797_181_316,
            1_797_181_616,
        ),
        (
            include_bytes!("../../tests/fixtures/livekit/reconnect_joined.json"),
            include_str!("../../tests/fixtures/livekit/reconnect_joined.authorization.txt"),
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

    fn service(key: &str, secret: &str) -> VideoService {
        VideoService::new(VideoConfig {
            livekit_url: "http://127.0.0.1:9".into(),
            api_key: key.into(),
            api_secret: SecretString::from(secret.to_string()),
        })
    }

    fn probe_service() -> VideoService {
        service(&probe_value("key"), &probe_value("secret"))
    }

    fn at(seconds: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(seconds, 0).unwrap()
    }

    #[test]
    fn join_token_carries_exactly_the_agreed_grants() {
        let video = service("test-key", TEST_SECRET);
        let user_id = Uuid::new_v4();
        let room = "gmed-0123456789abcdef0123456789abcdef";
        let now = at(1_797_181_301);
        let token = video.join_token(room, user_id, now);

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
        let video = probe_service();
        for (body, authorization, nbf, exp) in CAPTURED {
            assert_eq!(
                video.verify_webhook(authorization, body, at(nbf)),
                Ok(()),
                "{authorization}"
            );
            assert_eq!(video.verify_webhook(authorization, body, at(exp)), Ok(()));
            assert_eq!(
                video.verify_webhook(&format!("Bearer {authorization}"), body, at(nbf + 60)),
                Ok(())
            );
        }
    }

    #[test]
    fn a_changed_body_fails() {
        let video = probe_service();
        let (body, authorization, nbf, _) = CAPTURED[0];
        let mut trailing_space = body.to_vec();
        trailing_space.push(b' ');
        assert_eq!(
            video.verify_webhook(authorization, &trailing_space, at(nbf)),
            Err(WebhookAuthError::BodyMismatch)
        );
        // Another captured body under this signature.
        assert_eq!(
            video.verify_webhook(authorization, CAPTURED[1].0, at(nbf)),
            Err(WebhookAuthError::BodyMismatch)
        );
        assert_eq!(
            video.verify_webhook(authorization, b"", at(nbf)),
            Err(WebhookAuthError::BodyMismatch)
        );
    }

    #[test]
    fn a_wrong_secret_fails() {
        let (body, authorization, nbf, _) = CAPTURED[0];
        let wrong_secret = service(&probe_value("key"), TEST_SECRET);
        assert_eq!(
            wrong_secret.verify_webhook(authorization, body, at(nbf)),
            Err(WebhookAuthError::InvalidToken)
        );
        // Right secret, but the token was issued for another key.
        let wrong_key = service("test-key", &probe_value("secret"));
        assert_eq!(
            wrong_key.verify_webhook(authorization, body, at(nbf)),
            Err(WebhookAuthError::InvalidToken)
        );
        let video = probe_service();
        for broken in ["", "Bearer ", "not-a-jwt", "a.b.c"] {
            assert!(video.verify_webhook(broken, body, at(nbf)).is_err());
        }
    }

    #[test]
    fn an_expired_signature_fails() {
        let video = probe_service();
        for (body, authorization, _, exp) in CAPTURED {
            // Ten seconds of clock skew are allowed, not more.
            assert_eq!(
                video.verify_webhook(authorization, body, at(exp + 10)),
                Ok(())
            );
            assert_eq!(
                video.verify_webhook(authorization, body, at(exp + 11)),
                Err(WebhookAuthError::Expired)
            );
            assert_eq!(
                video.verify_webhook(authorization, body, at(exp + 86_400)),
                Err(WebhookAuthError::Expired)
            );
        }
    }

    #[test]
    fn a_signature_from_the_future_fails() {
        let video = probe_service();
        let (body, authorization, nbf, _) = CAPTURED[0];
        assert_eq!(
            video.verify_webhook(authorization, body, at(nbf - 10)),
            Ok(())
        );
        assert_eq!(
            video.verify_webhook(authorization, body, at(nbf - 11)),
            Err(WebhookAuthError::NotYetValid)
        );
    }
}
