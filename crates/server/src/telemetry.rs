use axum::extract::MatchedPath;
use axum::http::Request;
use tower_http::trace::{MakeSpan, TraceLayer};
use tracing::Span;
use tracing_subscriber::EnvFilter;

const LOG_FORMAT_ENV: &str = "LOG_FORMAT";
const LOG_FORMAT_JSON: &str = "json";
const ROUTE_UNMATCHED: &str = "<unmatched>";

pub fn init_subscriber() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

    if wants_json_format() {
        tracing_subscriber::fmt()
            .with_env_filter(filter)
            .json()
            .flatten_event(true)
            .with_current_span(true)
            .with_span_list(false)
            .init();
    } else {
        tracing_subscriber::fmt().with_env_filter(filter).init();
    }
}

fn wants_json_format() -> bool {
    std::env::var(LOG_FORMAT_ENV)
        .map(|v| v.eq_ignore_ascii_case(LOG_FORMAT_JSON))
        .unwrap_or(false)
}

fn route_label_for<B>(request: &Request<B>) -> &str {
    request
        .extensions()
        .get::<MatchedPath>()
        .map(MatchedPath::as_str)
        .unwrap_or(ROUTE_UNMATCHED)
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PiiSafeMakeSpan;

impl<B> MakeSpan<B> for PiiSafeMakeSpan {
    fn make_span(&mut self, request: &Request<B>) -> Span {
        tracing::info_span!(
            "http.request",
            method = %request.method(),
            route = %route_label_for(request),
        )
    }
}

pub fn http_trace_layer() -> TraceLayer<
    tower_http::classify::SharedClassifier<tower_http::classify::ServerErrorsAsFailures>,
    PiiSafeMakeSpan,
> {
    TraceLayer::new_for_http().make_span_with(PiiSafeMakeSpan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Method, Request};

    #[test]
    fn unmatched_request_uses_the_literal_fallback() {
        let request = Request::builder()
            .method(Method::GET)
            .uri("/api/v1/patients/11111111-2222-3333-4444-555555555555")
            .body(Body::empty())
            .unwrap();

        assert_eq!(route_label_for(&request), ROUTE_UNMATCHED);
    }

    #[test]
    fn wants_json_format_reads_env_var_case_insensitively() {
        // SAFETY: tests run single-threaded within this test harness entry
        unsafe {
            std::env::remove_var(LOG_FORMAT_ENV);
        }
        assert!(!wants_json_format());

        unsafe {
            std::env::set_var(LOG_FORMAT_ENV, "text");
        }
        assert!(!wants_json_format());

        unsafe {
            std::env::set_var(LOG_FORMAT_ENV, "json");
        }
        assert!(wants_json_format());

        unsafe {
            std::env::set_var(LOG_FORMAT_ENV, "JSON");
        }
        assert!(wants_json_format());

        unsafe {
            std::env::remove_var(LOG_FORMAT_ENV);
        }
    }

    #[test]
    fn make_span_does_not_panic_on_unmatched_request() {
        let request = Request::builder()
            .method(Method::POST)
            .uri("/whatever")
            .body(Body::empty())
            .unwrap();

        let mut make_span = PiiSafeMakeSpan;
        let _span = MakeSpan::make_span(&mut make_span, &request);
    }
}
