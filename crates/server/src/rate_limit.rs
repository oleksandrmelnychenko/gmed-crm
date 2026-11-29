//! Per-client rate limiting for the public API surface.
//!
//! Two independent GCRA (Generic Cell Rate Algorithm) limiters are exposed,
//! each backed by its own token bucket so traffic on one does not starve the
//! other:
//!
//! - [`apply_auth_tight`] — wraps the unauthenticated auth endpoints
//!   (`/auth/login`, `/auth/totp`, `/auth/refresh`, `/auth/pending/{id}`) with 10 requests
//!   per 60 seconds per peer IP. The ceiling is a deliberate compromise:
//!   strict enough to break credential-stuffing and password-spray campaigns,
//!   lax enough that a real user who fat-fingers a password three times
//!   still gets in.
//! - [`apply_general`] — wraps every other public and authenticated route
//!   with 100 requests per 60 seconds per peer IP. This is not a security
//!   control against targeted attackers; it is a soft ceiling that stops
//!   buggy clients and runaway scripts from consuming the whole database
//!   pool.
//!
//! ## Client identification
//!
//! Two key-extraction modes are supported, selected at startup by the
//! `TRUST_FORWARDED_HEADERS` environment variable.
//!
//! - **Unset / `false` (default)** — `PeerIpKeyExtractor` keys off the TCP
//!   peer address. Correct when the server is reached directly (local
//!   dev, single-tenant VM with no proxy). Any `X-Forwarded-For` header
//!   in this mode would be attacker-controlled and is ignored.
//! - **`true`** — `SmartIpKeyExtractor` reads the client IP from
//!   `Forwarded` / `X-Forwarded-For` / `X-Real-IP`, in that order. Set
//!   this only when the listener is **always** behind a trusted reverse
//!   proxy that strips client-supplied forwarding headers and writes its
//!   own. In our Hetzner topology that proxy is Caddy (in front of the
//!   frontend nginx, which appends its own hop), so the resulting chain
//!   is `client, caddy_ip` and `SmartIpKeyExtractor` picks the leftmost
//!   entry as the client.
//!
//! Flipping the switch with no proxy in place is a footgun: clients can
//! spoof their bucket key. The deployment unit that sets
//! `TRUST_FORWARDED_HEADERS=true` MUST also close the backend port to
//! anything except the proxy.
//!
//! ## Rejected requests
//!
//! `tower_governor` responds to a rejected request with HTTP 429 and a
//! `Retry-After` header computed from the bucket state, which is exactly
//! the behaviour ISO 27001 A.8.6 and BSI C5 OPS-13 expect from an effective
//! "capacity management" control.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use axum::Router;
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Request};
use tower_governor::GovernorLayer;
use tower_governor::errors::GovernorError;
use tower_governor::governor::GovernorConfigBuilder;
use tower_governor::key_extractor::{KeyExtractor, PeerIpKeyExtractor};

/// Allowed auth request burst before the bucket begins throttling.
const AUTH_BURST: u32 = 10;
/// Refill interval for the auth bucket — one token every six seconds gives
/// a steady-state of 10 requests per minute after the initial burst.
const AUTH_REFILL: Duration = Duration::from_secs(6);

/// Allowed general request burst.
const GENERAL_BURST: u32 = 600;
/// Refill interval for the general bucket — one token every 100 ms gives
/// a steady-state of 600 requests per minute after the initial burst.
const GENERAL_REFILL: Duration = Duration::from_millis(100);

/// Public pay link (`/public/pay/{token}`): protects outbound Mollie API quota
/// while still allowing a payer to return and poll a few times.
const PAY_LINK_BURST: u32 = 20;
const PAY_LINK_REFILL: Duration = Duration::from_secs(2);

/// Mollie webhook (`/public/mollie/webhook`): own bucket so Mollie's delivery
/// servers are neither starved by general traffic nor abusable at 600 req/min.
const WEBHOOK_BURST: u32 = 60;
const WEBHOOK_REFILL: Duration = Duration::from_secs(1);

fn limiter_disabled_for_e2e() -> bool {
    if crate::config::is_production_env_from_process() {
        return false;
    }
    std::env::var("ENABLE_E2E_SUPPORT")
        .ok()
        .as_deref()
        .is_some_and(|value| matches!(value, "1" | "true" | "TRUE" | "yes" | "YES"))
}

fn trust_forwarded_headers() -> bool {
    std::env::var("TRUST_FORWARDED_HEADERS")
        .ok()
        .as_deref()
        .is_some_and(|value| matches!(value, "1" | "true" | "TRUE" | "yes" | "YES"))
}

/// True for private, loopback, link-local, or ULA addresses used by trusted
/// internal proxy hops (Caddy / nginx / Docker bridge).
pub(crate) fn is_proxy_internal_ip(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => {
            v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_unspecified()
                // RFC 6598 CGNAT (100.64.0.0/10) often used for container/mesh overlays
                || (v4.octets()[0] == 100 && (v4.octets()[1] & 0b1100_0000) == 64)
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_unique_local()
                || v6.is_unicast_link_local()
        }
    }
}

/// Resolve the effective client IP for audit and security logging, honouring
/// forwarded headers only when `TRUST_FORWARDED_HEADERS=true` and the direct
/// peer is an internal proxy hop.
pub(crate) fn effective_client_ip(headers: &HeaderMap, peer_ip: Option<IpAddr>) -> Option<IpAddr> {
    if trust_forwarded_headers() && peer_ip.is_none_or(is_proxy_internal_ip) {
        extract_forwarded_client_ip(headers).or(peer_ip)
    } else {
        peer_ip
    }
}

/// Right-to-left proxy-hop peeling on `X-Forwarded-For` (falling back to
/// `X-Real-IP`), immune to spoofed leftmost entries. Only call when the
/// immediate peer is a trusted proxy or `TRUST_FORWARDED_HEADERS` is enabled.
pub(crate) fn extract_forwarded_client_ip(headers: &HeaderMap) -> Option<IpAddr> {
    if let Some(xff) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
        let parsed: Vec<IpAddr> = xff
            .split(',')
            .filter_map(|part| part.trim().parse::<IpAddr>().ok())
            .map(|ip| ip.to_canonical())
            .collect();
        if !parsed.is_empty() {
            if let Some(&edge_client) = parsed.iter().rev().find(|ip| !is_proxy_internal_ip(**ip)) {
                return Some(edge_client);
            }
            return Some(parsed[0]);
        }
    }
    headers
        .get("x-real-ip")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<IpAddr>().ok())
        .map(|ip| ip.to_canonical())
}

/// Extract the client IP using right-to-left proxy hop peeling on
/// `X-Forwarded-For` so a client-spoofed leftmost entry cannot bypass rate
/// limits or IP allowlists. Falls back to `X-Real-IP`, then TCP peer.
fn extract_client_ip_with(
    trust_forwarded: bool,
    headers: &HeaderMap,
    peer: Option<SocketAddr>,
) -> Option<IpAddr> {
    if trust_forwarded && let Some(ip) = extract_forwarded_client_ip(headers) {
        return Some(ip);
    }
    peer.map(|addr| addr.ip().to_canonical())
}

/// The client address the sign-in handlers use (IP allow-list, sign-in
/// throttle, audit), derived like the limiter's bucket key: the forwarding
/// headers count only with `TRUST_FORWARDED_HEADERS`, otherwise (or when they
/// carry no address) the TCP peer. `None` when neither is known — a header
/// sent by the client is never trusted with the flag off.
pub fn client_ip(headers: &HeaderMap, peer: Option<SocketAddr>) -> Option<String> {
    client_ip_with(trust_forwarded_headers(), headers, peer)
}

fn client_ip_with(
    trust_forwarded: bool,
    headers: &HeaderMap,
    peer: Option<SocketAddr>,
) -> Option<String> {
    extract_client_ip_with(trust_forwarded, headers, peer).map(|ip| ip.to_string())
}

/// Rate-limit key extractor that applies the exact same right-to-left trusted
/// proxy peeling as [`client_ip`], ignoring attacker-controlled `Forwarded`
/// headers and leftmost spoofed `X-Forwarded-For` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TrustedProxyIpKeyExtractor;

impl KeyExtractor for TrustedProxyIpKeyExtractor {
    type Key = IpAddr;

    fn extract<T>(&self, req: &Request<T>) -> Result<Self::Key, GovernorError> {
        let peer = req
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ci| ci.0);
        extract_client_ip_with(true, req.headers(), peer).ok_or(GovernorError::UnableToExtractKey)
    }
}

fn build_and_wrap<S>(router: Router<S>, burst: u32, refill: Duration) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    if limiter_disabled_for_e2e() {
        return router;
    }

    if trust_forwarded_headers() {
        let config = GovernorConfigBuilder::default()
            .period(refill)
            .burst_size(burst)
            .key_extractor(TrustedProxyIpKeyExtractor)
            .finish()
            .expect("rate-limit quota constants are static and non-zero");
        router.layer(GovernorLayer::new(config))
    } else {
        let config = GovernorConfigBuilder::default()
            .period(refill)
            .burst_size(burst)
            .key_extractor(PeerIpKeyExtractor)
            .finish()
            .expect("rate-limit quota constants are static and non-zero");
        router.layer(GovernorLayer::new(config))
    }
}

/// Wrap a router in the tight auth-endpoint limiter.
pub fn apply_auth_tight<S>(router: Router<S>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    build_and_wrap(router, AUTH_BURST, AUTH_REFILL)
}

/// Wrap a router in the general API limiter.
pub fn apply_general<S>(router: Router<S>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    build_and_wrap(router, GENERAL_BURST, GENERAL_REFILL)
}

/// Wrap the public pay-link router in a tighter per-IP limiter.
pub fn apply_pay_link<S>(router: Router<S>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    build_and_wrap(router, PAY_LINK_BURST, PAY_LINK_REFILL)
}

/// Wrap the public payment webhook router in its own per-IP limiter.
pub fn apply_webhook<S>(router: Router<S>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    build_and_wrap(router, WEBHOOK_BURST, WEBHOOK_REFILL)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::routing::get;

    // Compile-time sanity check: auth must always be at least as tight as
    // general. If a future change accidentally swaps the constants, this
    // fails the build before a single test runs.
    const _: () = {
        assert!(AUTH_BURST <= GENERAL_BURST);
        assert!(AUTH_REFILL.as_nanos() >= GENERAL_REFILL.as_nanos());
    };

    #[test]
    fn apply_auth_tight_wraps_a_router_without_panicking() {
        // Validates that the quota constants yield a valid GovernorConfig
        // and that the layer can be attached to a Router<()>.
        let _router: Router = apply_auth_tight(Router::new().route("/", get(|| async { "ok" })));
    }

    #[test]
    fn forwarded_headers_count_only_when_trusted() {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", "203.0.113.7, 10.0.0.2".parse().unwrap());
        let peer: SocketAddr = "192.0.2.1:40000".parse().unwrap();

        assert_eq!(
            client_ip_with(true, &headers, Some(peer)).as_deref(),
            Some("203.0.113.7")
        );
        // Spoofed leftmost X-Forwarded-For entry must be ignored in favour of
        // the rightmost public edge client observed by the reverse proxy.
        headers.insert(
            "x-forwarded-for",
            "198.51.100.99, 203.0.113.7, 10.0.0.2".parse().unwrap(),
        );
        assert_eq!(
            client_ip_with(true, &headers, Some(peer)).as_deref(),
            Some("203.0.113.7")
        );
        // Flag off: the header is the client's own claim.
        assert_eq!(
            client_ip_with(false, &headers, Some(peer)).as_deref(),
            Some("192.0.2.1")
        );
        assert_eq!(client_ip_with(false, &headers, None), None);
    }

    #[test]
    fn an_unusable_forwarded_header_falls_back_to_the_peer() {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", "not-an-address".parse().unwrap());
        let peer: SocketAddr = "[::ffff:192.0.2.9]:40000".parse().unwrap();
        assert_eq!(
            client_ip_with(true, &headers, Some(peer)).as_deref(),
            Some("192.0.2.9")
        );

        let mut headers = HeaderMap::new();
        headers.insert("x-real-ip", "198.51.100.4".parse().unwrap());
        assert_eq!(
            client_ip_with(true, &headers, None).as_deref(),
            Some("198.51.100.4")
        );
    }

    #[test]
    fn apply_general_wraps_a_router_without_panicking() {
        let _router: Router = apply_general(Router::new().route("/", get(|| async { "ok" })));
    }
}
