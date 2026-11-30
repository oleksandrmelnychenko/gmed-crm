use axum::{
    Json, Router,
    body::to_bytes,
    extract::{Extension, Request},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use gmed_domain::role::Role;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;

use crate::{auth::middleware::AuthUser, state::AppState};

const MAX_FILE_BYTES: usize = 25 * 1024 * 1024;
const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
const RATE_LIMIT_WINDOW: Duration = Duration::from_secs(60);
const RATE_LIMIT_USER_PER_MIN: usize = 15;
const RATE_LIMIT_MAX_BUCKETS: usize = 2048;
static PARSE_SLOTS: OnceLock<Semaphore> = OnceLock::new();
static INVOICE_PARSER_CLIENT: OnceLock<Result<reqwest::Client, ()>> = OnceLock::new();
static RATE_LIMITS: OnceLock<Mutex<HashMap<String, VecDeque<Instant>>>> = OnceLock::new();

pub fn router() -> Router<AppState> {
    Router::new().route("/invoices/import-preview", post(parse_invoice))
}

fn no_store_headers() -> [(header::HeaderName, &'static str); 3] {
    [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::PRAGMA, "no-cache"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ]
}

fn error(status: StatusCode, code: &str) -> Response {
    (
        status,
        no_store_headers(),
        Json(json!({"error": code, "message": code})),
    )
        .into_response()
}

fn check_rate_limit(key: &str, max_requests: usize, now: Instant) -> bool {
    let Ok(mut buckets) = RATE_LIMITS.get_or_init(Default::default).lock() else {
        return true;
    };
    if buckets.len() >= RATE_LIMIT_MAX_BUCKETS {
        buckets.retain(|_, entries| {
            entries.retain(|ts| now.duration_since(*ts) < RATE_LIMIT_WINDOW);
            !entries.is_empty()
        });
    }
    let entries = buckets.entry(key.to_string()).or_default();
    while entries
        .front()
        .is_some_and(|ts| now.duration_since(*ts) >= RATE_LIMIT_WINDOW)
    {
        entries.pop_front();
    }
    if entries.len() >= max_requests {
        return false;
    }
    entries.push_back(now);
    true
}

fn validate_parser_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    let rest = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))?;
    let authority = rest.split('/').next().unwrap_or_default();
    if authority.is_empty()
        || authority.contains('@')
        || trimmed
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return None;
    }
    Some(trimmed.to_string())
}

fn shared_invoice_client() -> Result<&'static reqwest::Client, ()> {
    INVOICE_PARSER_CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(190))
                .build()
                .map_err(|_| ())
        })
        .as_ref()
        .map_err(|_| ())
}

fn supported_signature(mime: &str, bytes: &[u8]) -> bool {
    match mime {
        "application/pdf" => bytes.starts_with(b"%PDF-"),
        "image/png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "image/jpeg" => bytes.starts_with(b"\xff\xd8\xff"),
        "application/xml" | "text/xml" => std::str::from_utf8(bytes).is_ok_and(|text| {
            text.trim_start_matches('\u{feff}')
                .trim_start()
                .starts_with('<')
        }),
        _ => false,
    }
}

async fn parse_invoice(Extension(auth): Extension<AuthUser>, request: Request) -> Response {
    if let Err(response) = auth.require_any_role(&[Role::PatientManager, Role::Billing, Role::Ceo])
    {
        return response;
    }
    if !check_rate_limit(
        &format!("user:{}", auth.user_id),
        RATE_LIMIT_USER_PER_MIN,
        Instant::now(),
    ) {
        return error(StatusCode::TOO_MANY_REQUESTS, "invoice_parser_rate_limited");
    }
    let Ok(_permit) = PARSE_SLOTS.get_or_init(|| Semaphore::new(2)).try_acquire() else {
        return error(StatusCode::TOO_MANY_REQUESTS, "invoice_parser_busy");
    };
    let Ok(url) = std::env::var("INVOICE_PARSER_URL") else {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "invoice_parser_unavailable",
        );
    };
    let Some(base_url) = validate_parser_url(&url) else {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "invoice_parser_unavailable",
        );
    };
    let key = std::env::var("INVOICE_PARSER_API_KEY").unwrap_or_default();
    if key.len() < 32 {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "invoice_parser_unavailable",
        );
    }
    let mime = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if !matches!(
        mime.as_str(),
        "application/pdf" | "image/png" | "image/jpeg" | "application/xml" | "text/xml"
    ) {
        return error(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "invoice_file_type_unsupported",
        );
    }
    let maximum = if matches!(mime.as_str(), "application/xml" | "text/xml") {
        5 * 1024 * 1024
    } else {
        MAX_FILE_BYTES
    };
    let data = match tokio::time::timeout(
        Duration::from_secs(30),
        to_bytes(request.into_body(), maximum),
    )
    .await
    {
        Ok(Ok(data)) => data,
        Ok(Err(_)) => return error(StatusCode::PAYLOAD_TOO_LARGE, "invoice_file_too_large"),
        Err(_) => return error(StatusCode::REQUEST_TIMEOUT, "invoice_upload_timeout"),
    };
    if !supported_signature(&mime, &data) {
        return error(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "invoice_file_type_unsupported",
        );
    }
    match proxy_invoice(&base_url, &key, &mime, data.to_vec()).await {
        Ok(payload) => (no_store_headers(), Json(payload)).into_response(),
        Err(response) => response,
    }
}

fn is_valid_xml_invoice_result(result: &Value) -> bool {
    if result["source_format"] != "xml" || result["structured"]["import_allowed"] != true {
        return false;
    }
    let fields = &result["fields"];
    let required_present = [
        "external_invoice_number",
        "invoice_date",
        "amount_gross",
        "currency",
    ]
    .iter()
    .all(|key| {
        fields[key]
            .as_str()
            .is_some_and(|value| !value.trim().is_empty())
    });
    if !required_present {
        return false;
    }
    let has_currency_mismatch = result["warnings"].as_array().is_some_and(|warnings| {
        warnings
            .iter()
            .any(|warning| warning.as_str() == Some("structured_currency_mismatch"))
    });
    !has_currency_mismatch
}

// Invoice XML is the only exception to the shared active-document upload ban.
// Re-validate the exact bytes server-side before storing them as a binary
// download. Preview state supplied by the browser is never trusted here.
pub(crate) async fn validate_xml_invoice_source(data: &[u8]) -> Result<(), Response> {
    if data.len() > 5 * 1024 * 1024 || !supported_signature("application/xml", data) {
        return Err(error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_invoice_xml",
        ));
    }
    let Ok(_permit) = PARSE_SLOTS.get_or_init(|| Semaphore::new(2)).try_acquire() else {
        return Err(error(StatusCode::TOO_MANY_REQUESTS, "invoice_parser_busy"));
    };
    let url = std::env::var("INVOICE_PARSER_URL").unwrap_or_default();
    let Some(base_url) = validate_parser_url(&url) else {
        return Err(error(
            StatusCode::SERVICE_UNAVAILABLE,
            "invoice_parser_unavailable",
        ));
    };
    let key = std::env::var("INVOICE_PARSER_API_KEY").unwrap_or_default();
    if key.len() < 32 {
        return Err(error(
            StatusCode::SERVICE_UNAVAILABLE,
            "invoice_parser_unavailable",
        ));
    }
    let result = proxy_invoice(&base_url, &key, "application/xml", data.to_vec()).await?;
    if !is_valid_xml_invoice_result(&result) {
        return Err(error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "unsupported_invoice_xml",
        ));
    }
    Ok(())
}

async fn proxy_invoice(url: &str, key: &str, mime: &str, data: Vec<u8>) -> Result<Value, Response> {
    let Some(base_url) = validate_parser_url(url) else {
        return Err(error(
            StatusCode::SERVICE_UNAVAILABLE,
            "invoice_parser_unavailable",
        ));
    };
    // Configuration is server-owned; the browser never receives this credential
    // and cannot choose an OCR destination. Redirects must not forward the key.
    let client = shared_invoice_client().map_err(|_| {
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "invoice_parser_unavailable",
        )
    })?;
    let mut response = client
        .post(format!("{base_url}/v1/parse"))
        .bearer_auth(key)
        .header(header::CONTENT_TYPE, mime)
        .body(data)
        .send()
        .await
        .map_err(|_| {
            error(
                StatusCode::SERVICE_UNAVAILABLE,
                "invoice_parser_unavailable",
            )
        })?;
    if !response.status().is_success() {
        let (status, code) = match response.status().as_u16() {
            429 => (StatusCode::TOO_MANY_REQUESTS, "invoice_parser_busy"),
            504 => (StatusCode::GATEWAY_TIMEOUT, "invoice_parser_timeout"),
            413 => (StatusCode::PAYLOAD_TOO_LARGE, "invoice_file_too_large"),
            400 | 415 | 422 => (StatusCode::UNPROCESSABLE_ENTITY, "invoice_parse_failed"),
            _ => (
                StatusCode::SERVICE_UNAVAILABLE,
                "invoice_parser_unavailable",
            ),
        };
        return Err(error(status, code));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "invoice_parse_failed"))?
    {
        if bytes.len() + chunk.len() > MAX_RESPONSE_BYTES {
            return Err(error(StatusCode::BAD_GATEWAY, "invoice_parse_failed"));
        }
        bytes.extend_from_slice(&chunk);
    }
    let payload: Value = serde_json::from_slice(&bytes)
        .map_err(|_| error(StatusCode::BAD_GATEWAY, "invoice_parse_failed"))?;
    if payload["schema_version"] != "1.0"
        || payload["requires_review"] != true
        || !payload["fields"].is_object()
        || !payload["warnings"].is_array()
    {
        return Err(error(StatusCode::BAD_GATEWAY, "invoice_parse_failed"));
    }
    Ok(payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invoice_upload_requires_matching_binary_signature() {
        assert!(supported_signature("application/pdf", b"%PDF-1.4"));
        assert!(supported_signature("image/png", b"\x89PNG\r\n\x1a\n"));
        assert!(!supported_signature(
            "application/pdf",
            b"<html>invoice</html>"
        ));
        assert!(!supported_signature("image/svg+xml", b"<svg/>"));
        assert!(supported_signature(
            "application/xml",
            b"\xef\xbb\xbf  <?xml version='1.0'?><Invoice/>"
        ));
        assert!(!supported_signature("application/xml", b"\xff\xfe<\0"));
    }

    #[tokio::test]
    async fn service_errors_never_expose_document_or_credentials() {
        let app = Router::new().route(
            "/v1/parse",
            post(|| async { (StatusCode::UNAUTHORIZED, "private invoice and service key") }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let result = proxy_invoice(
            &format!("http://{address}"),
            "private-key",
            "application/pdf",
            b"%PDF-test".to_vec(),
        )
        .await;
        server.abort();
        let response = result.unwrap_err();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let bytes = to_bytes(response.into_body(), 1024).await.unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("private"));
    }

    #[test]
    fn xml_validation_requires_essential_fields_and_consistent_currency() {
        let base = json!({
            "source_format": "xml",
            "structured": { "import_allowed": true },
            "fields": {
                "external_invoice_number": "INV-2026-001",
                "invoice_date": "2026-11-28",
                "amount_gross": "119.00",
                "currency": "EUR",
            },
            "warnings": [],
        });
        assert!(is_valid_xml_invoice_result(&base));

        for field in [
            "external_invoice_number",
            "invoice_date",
            "amount_gross",
            "currency",
        ] {
            let mut missing = base.clone();
            missing["fields"][field] = Value::Null;
            assert!(!is_valid_xml_invoice_result(&missing), "missing {field}");

            let mut blank = base.clone();
            blank["fields"][field] = json!("   ");
            assert!(!is_valid_xml_invoice_result(&blank), "blank {field}");
        }

        let mut mismatch = base.clone();
        mismatch["warnings"] = json!(["structured_currency_mismatch"]);
        assert!(!is_valid_xml_invoice_result(&mismatch));

        let mut disallowed = base;
        disallowed["structured"]["import_allowed"] = json!(false);
        assert!(!is_valid_xml_invoice_result(&disallowed));
    }

    #[test]
    fn parser_url_validation_rejects_non_http_and_embedded_credentials() {
        assert_eq!(
            validate_parser_url("http://invoice-parser:8093/").as_deref(),
            Some("http://invoice-parser:8093")
        );
        assert_eq!(
            validate_parser_url("https://parser.internal:8443").as_deref(),
            Some("https://parser.internal:8443")
        );
        assert!(validate_parser_url("http://user:pass@invoice-parser:8093").is_none());
        assert!(validate_parser_url("file:///etc/passwd").is_none());
        assert!(validate_parser_url("http://invoice-parser:8093\r\nX-Inject: 1").is_none());
        assert!(validate_parser_url("").is_none());
    }
}
