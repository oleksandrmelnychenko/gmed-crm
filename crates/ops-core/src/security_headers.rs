use axum::Router;
use http::{HeaderName, HeaderValue, header};
use tower_http::set_header::SetResponseHeaderLayer;

const HSTS_VALUE: &str = "max-age=63072000; includeSubDomains";
const X_FRAME_OPTIONS_VALUE: &str = "DENY";
const REFERRER_POLICY_VALUE: &str = "no-referrer";
const CSP_VALUE: &str = "default-src 'none'; frame-ancestors 'none'";
const PERMISSIONS_POLICY_VALUE: &str =
    "accelerometer=(), camera=(), geolocation=(), gyroscope=(), microphone=(), payment=(), usb=()";

fn permissions_policy_name() -> HeaderName {
    HeaderName::from_static("permissions-policy")
}

pub fn apply<S>(router: Router<S>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    router
        .layer(SetResponseHeaderLayer::overriding(
            header::STRICT_TRANSPORT_SECURITY,
            HeaderValue::from_static(HSTS_VALUE),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static(X_FRAME_OPTIONS_VALUE),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::REFERRER_POLICY,
            HeaderValue::from_static(REFERRER_POLICY_VALUE),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(CSP_VALUE),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            permissions_policy_name(),
            HeaderValue::from_static(PERMISSIONS_POLICY_VALUE),
        ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, routing::get};
    use http::{HeaderMap, StatusCode};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn test_app() -> Router {
        apply(Router::new().route("/", get(|| async { "ok" })))
    }

    async fn get_root(app: Router) -> (StatusCode, HeaderMap) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream
            .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).await.unwrap();
        server.abort();

        let raw = String::from_utf8(buf).unwrap();
        let head = raw.split("\r\n\r\n").next().unwrap();
        let mut lines = head.split("\r\n");
        let status_line = lines.next().unwrap();
        let status_code: u16 = status_line
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        let mut headers = HeaderMap::new();
        for line in lines {
            if let Some((name, value)) = line.split_once(':') {
                headers.append(
                    HeaderName::from_bytes(name.trim().as_bytes()).unwrap(),
                    HeaderValue::from_str(value.trim()).unwrap(),
                );
            }
        }
        (StatusCode::from_u16(status_code).unwrap(), headers)
    }

    #[tokio::test]
    async fn every_baseline_header_is_present_on_a_response() {
        let (status, headers) = get_root(test_app()).await;

        assert_eq!(status, StatusCode::OK);

        assert_eq!(
            headers
                .get(header::STRICT_TRANSPORT_SECURITY)
                .and_then(|v| v.to_str().ok()),
            Some(HSTS_VALUE)
        );
        assert_eq!(
            headers
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .and_then(|v| v.to_str().ok()),
            Some("nosniff")
        );
        assert_eq!(
            headers
                .get(header::X_FRAME_OPTIONS)
                .and_then(|v| v.to_str().ok()),
            Some(X_FRAME_OPTIONS_VALUE)
        );
        assert_eq!(
            headers
                .get(header::REFERRER_POLICY)
                .and_then(|v| v.to_str().ok()),
            Some(REFERRER_POLICY_VALUE)
        );
        assert_eq!(
            headers
                .get(header::CONTENT_SECURITY_POLICY)
                .and_then(|v| v.to_str().ok()),
            Some(CSP_VALUE)
        );
        assert_eq!(
            headers
                .get(permissions_policy_name())
                .and_then(|v| v.to_str().ok()),
            Some(PERMISSIONS_POLICY_VALUE)
        );
    }

    #[tokio::test]
    async fn overriding_beats_handler_set_header() {
        async fn bad_handler() -> impl axum::response::IntoResponse {
            ([(header::X_FRAME_OPTIONS, "ALLOWALL")], "weakening attempt")
        }
        let app = apply(Router::new().route("/", get(bad_handler)));

        let (_status, headers) = get_root(app).await;

        assert_eq!(
            headers
                .get(header::X_FRAME_OPTIONS)
                .and_then(|v| v.to_str().ok()),
            Some(X_FRAME_OPTIONS_VALUE)
        );
    }
}
