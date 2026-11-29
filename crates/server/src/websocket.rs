use std::time::Duration;

use axum::extract::ws::{Message, WebSocket};
use axum::http::{HeaderMap, header};

// Handlers send a ping during their 15-second authorization check. Bound both
// silent peers and stalled writes so they cannot retain connection permits.
pub(crate) const PONG_TIMEOUT: Duration = Duration::from_secs(45);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);

// Bound WebSocket frame and message buffering well below tungstenite's 64 MiB
// default: both transports accept only tiny auth JSON frames and ping/pong.
pub(crate) const MAX_WS_MESSAGE_BYTES: usize = 16 * 1024;
pub(crate) const MAX_WS_FRAME_BYTES: usize = 16 * 1024;

/// Verifies the browser `Origin` header on WebSocket upgrades against
/// `CORS_ORIGIN` (and same-origin `Host`) to block Cross-Site WebSocket
/// Hijacking (CSWSH). Non-browser clients that omit `Origin` remain allowed
/// because authentication still requires a valid JWT in the first frame.
pub(crate) fn is_allowed_ws_origin(headers: &HeaderMap, cors_origin: &str) -> bool {
    let Some(raw_origin) = headers.get(header::ORIGIN) else {
        return true;
    };
    let Ok(origin_str) = raw_origin.to_str() else {
        return false;
    };
    let origin = origin_str.trim().trim_end_matches('/');
    if origin.is_empty() || origin.eq_ignore_ascii_case("null") {
        return false;
    }

    // Allow configured CORS origins (exact scheme + host + optional port match).
    for allowed in cors_origin
        .split(',')
        .map(|entry| entry.trim().trim_end_matches('/'))
        .filter(|entry| !entry.is_empty())
    {
        if allowed == "*" {
            return origin.starts_with("https://") || origin.starts_with("http://");
        }
        if origin.eq_ignore_ascii_case(allowed) {
            return true;
        }
    }

    // Allow exact same-origin upgrades behind reverse proxies (e.g. Caddy/nginx
    // where `Origin` matches the request's `Host` / `X-Forwarded-Host`).
    let origin_authority = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"));
    if let Some(authority) = origin_authority {
        if let Some(host) = headers
            .get(header::HOST)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            && !host.is_empty()
            && authority.eq_ignore_ascii_case(host)
        {
            return true;
        }
        if let Some(fwd_host) = headers
            .get("x-forwarded-host")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(',').next())
            .map(str::trim)
            && !fwd_host.is_empty()
            && authority.eq_ignore_ascii_case(fwd_host)
        {
            return true;
        }
    }

    false
}

pub(crate) async fn send_before_expiry(
    socket: &mut WebSocket,
    message: Message,
    expires_at: chrono::DateTime<chrono::Utc>,
) -> bool {
    let Ok(remaining) = (expires_at - chrono::Utc::now()).to_std() else {
        return false;
    };
    if remaining.is_zero() {
        return false;
    }
    matches!(
        tokio::time::timeout(remaining.min(WRITE_TIMEOUT), socket.send(message)).await,
        Ok(Ok(()))
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn ws_origin_validation_blocks_cross_site_and_allows_configured_or_same_host() {
        let empty = HeaderMap::new();
        assert!(is_allowed_ws_origin(&empty, "https://app.gmed.de"));

        let mut allowed = HeaderMap::new();
        allowed.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://app.gmed.de"),
        );
        assert!(is_allowed_ws_origin(
            &allowed,
            "https://app.gmed.de,https://portal.gmed.de"
        ));

        let mut evil = HeaderMap::new();
        evil.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://evil.example"),
        );
        evil.insert(header::HOST, HeaderValue::from_static("app.gmed.de"));
        assert!(!is_allowed_ws_origin(&evil, "https://app.gmed.de"));

        let mut same_host = HeaderMap::new();
        same_host.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://dev.gmed.de"),
        );
        same_host.insert(header::HOST, HeaderValue::from_static("dev.gmed.de"));
        assert!(is_allowed_ws_origin(&same_host, "http://localhost:5173"));

        let mut null_origin = HeaderMap::new();
        null_origin.insert(header::ORIGIN, HeaderValue::from_static("null"));
        assert!(!is_allowed_ws_origin(&null_origin, "*"));
    }
}
