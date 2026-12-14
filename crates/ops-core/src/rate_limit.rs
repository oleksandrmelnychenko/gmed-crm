use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use axum::Router;
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Request};
use tower_governor::GovernorLayer;
use tower_governor::errors::GovernorError;
use tower_governor::governor::GovernorConfigBuilder;
use tower_governor::key_extractor::{KeyExtractor, PeerIpKeyExtractor};

const AUTH_BURST: u32 = 10;
const AUTH_REFILL: Duration = Duration::from_secs(6);

const GENERAL_BURST: u32 = 600;
const GENERAL_REFILL: Duration = Duration::from_millis(100);

const PAY_LINK_BURST: u32 = 20;
const PAY_LINK_REFILL: Duration = Duration::from_secs(2);

const WEBHOOK_BURST: u32 = 60;
const WEBHOOK_REFILL: Duration = Duration::from_secs(1);

pub fn limiter_disabled_for_e2e(is_production: bool) -> bool {
    if is_production {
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

pub fn is_proxy_internal_ip(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => {
            v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_unspecified()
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

pub fn effective_client_ip(headers: &HeaderMap, peer_ip: Option<IpAddr>) -> Option<IpAddr> {
    if trust_forwarded_headers() && peer_ip.is_none_or(is_proxy_internal_ip) {
        extract_forwarded_client_ip(headers).or(peer_ip)
    } else {
        peer_ip
    }
}

pub fn extract_forwarded_client_ip(headers: &HeaderMap) -> Option<IpAddr> {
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

fn build_and_wrap<S>(
    router: Router<S>,
    burst: u32,
    refill: Duration,
    is_production: bool,
) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    if limiter_disabled_for_e2e(is_production) {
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

pub fn apply_auth_tight<S>(router: Router<S>, is_production: bool) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    build_and_wrap(router, AUTH_BURST, AUTH_REFILL, is_production)
}

pub fn apply_general<S>(router: Router<S>, is_production: bool) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    build_and_wrap(router, GENERAL_BURST, GENERAL_REFILL, is_production)
}

pub fn apply_pay_link<S>(router: Router<S>, is_production: bool) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    build_and_wrap(router, PAY_LINK_BURST, PAY_LINK_REFILL, is_production)
}

pub fn apply_webhook<S>(router: Router<S>, is_production: bool) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    build_and_wrap(router, WEBHOOK_BURST, WEBHOOK_REFILL, is_production)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::routing::get;

    const _: () = {
        assert!(AUTH_BURST <= GENERAL_BURST);
        assert!(AUTH_REFILL.as_nanos() >= GENERAL_REFILL.as_nanos());
    };

    #[test]
    fn apply_auth_tight_wraps_a_router_without_panicking() {
        let _router: Router =
            apply_auth_tight(Router::new().route("/", get(|| async { "ok" })), true);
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
        headers.insert(
            "x-forwarded-for",
            "198.51.100.99, 203.0.113.7, 10.0.0.2".parse().unwrap(),
        );
        assert_eq!(
            client_ip_with(true, &headers, Some(peer)).as_deref(),
            Some("203.0.113.7")
        );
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
        let _router: Router = apply_general(Router::new().route("/", get(|| async { "ok" })), true);
    }
}
