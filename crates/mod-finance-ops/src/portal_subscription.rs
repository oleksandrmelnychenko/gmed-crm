use axum::{
    Json,
    extract::Request,
    http::{Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use gmed_domain::role::Role;
use uuid::Uuid;

use gmed_server_core::{auth::middleware::AuthUser, state::AppState};

pub trait PortalSubscriptionDeps: Clone + Send + Sync + 'static {
    fn resolve_self_patient_id(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Uuid, Response>> + Send;
}

pub const ACTIVE_SUBSCRIPTION_SQL: &str = "EXISTS(
    SELECT 1 FROM patient_service_packages subscription
    JOIN orders subscription_order ON subscription_order.id = subscription.order_id
      AND subscription_order.patient_id = subscription.patient_id
    WHERE subscription.patient_id = p.id AND subscription.status = 'active'
      AND subscription.portal_visible = true AND subscription_order.status <> 'cancelled'
      AND (subscription.starts_on IS NULL OR subscription.starts_on <= (now() AT TIME ZONE 'Europe/Berlin')::date)
      AND (subscription.ends_on IS NULL OR subscription.ends_on >= (now() AT TIME ZONE 'Europe/Berlin')::date)
)";

pub const PAUSED_SUBSCRIPTION_SQL: &str = "EXISTS(
    SELECT 1 FROM patient_service_packages subscription
    JOIN orders subscription_order ON subscription_order.id = subscription.order_id
      AND subscription_order.patient_id = subscription.patient_id
    WHERE subscription.patient_id = p.id AND subscription.status = 'paused'
      AND subscription.portal_visible = true AND subscription_order.status <> 'cancelled'
)";

pub async fn has_active_subscription(state: &AppState, patient_id: Uuid) -> Result<bool, Response> {
    subscription_matches(state, patient_id, ACTIVE_SUBSCRIPTION_SQL).await
}

async fn has_paused_subscription(state: &AppState, patient_id: Uuid) -> Result<bool, Response> {
    subscription_matches(state, patient_id, PAUSED_SUBSCRIPTION_SQL).await
}

async fn subscription_matches(
    state: &AppState,
    patient_id: Uuid,
    condition: &str,
) -> Result<bool, Response> {
    sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(format!(
        "SELECT {condition} FROM patients p WHERE p.id = $1"
    )))
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    .map(|value| value.unwrap_or(false))
    .map_err(|error| {
        tracing::error!(%error, %patient_id, "check portal subscription");
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({
                "error": "internal", "message": "Failed to validate portal subscription"
            })),
        )
            .into_response()
    })
}

async fn portal_patient_id<D: PortalSubscriptionDeps>(
    deps: &D,
    state: &AppState,
    auth: &AuthUser,
) -> Result<Uuid, Response> {
    match deps.resolve_self_patient_id(state, auth).await {
        Ok(id) => Ok(id),
        Err(response) if response.status() == StatusCode::NOT_FOUND => Err(subscription_required()),
        Err(response) => Err(response),
    }
}

pub async fn require_subscription_or_pause_with_deps<D: PortalSubscriptionDeps>(
    deps: &D,
    state: &AppState,
    auth: &AuthUser,
) -> Result<(), Response> {
    if auth.role != Role::Patient {
        return Ok(());
    }
    let patient_id = portal_patient_id(deps, state, auth).await?;
    if has_active_subscription(state, patient_id).await?
        || has_paused_subscription(state, patient_id).await?
    {
        Ok(())
    } else {
        Err(subscription_required())
    }
}

fn subscription_required() -> Response {
    (
        StatusCode::FORBIDDEN,
        Json(serde_json::json!({
            "error": "subscription_required",
            "message": "An active subscription in the patient's order is required"
        })),
    )
        .into_response()
}

fn within(path: &str, root: &str) -> bool {
    path == root
        || path
            .strip_prefix(root)
            .is_some_and(|tail| tail.starts_with('/'))
}

fn basic_path(path: &str) -> bool {
    let path = path.strip_prefix("/api/v1").unwrap_or(path);
    [
        "/me",
        "/me/profile",
        "/me/appearance",
        "/me/password",
        "/me/export",
        "/me/account-statement",
        "/me/document-alerts",
        "/me/translation-requests",
        "/me/email-check",
    ]
    .contains(&path)
        || [
            "/auth",
            "/me/totp",
            "/me/privacy-requests",
            "/me/consent-choices",
            "/me/documents",
            "/me/invoices",
            "/me/lead-requests",
            "/legal",
            "/notifications",
            "/video-calls",
        ]
        .iter()
        .any(|root| within(path, root))
}

fn tariff_path(method: &Method, path: &str) -> bool {
    let path = path.strip_prefix("/api/v1").unwrap_or(path);
    (method == Method::POST && path == "/me/concierge-services") || chat_path(path)
}

fn chat_path(path: &str) -> bool {
    let path = path.strip_prefix("/api/v1").unwrap_or(path);
    within(path, "/messages")
}

fn pause_closed_path(method: &Method, path: &str) -> bool {
    let path = path.strip_prefix("/api/v1").unwrap_or(path);
    let path = path.trim_end_matches('/');
    method == Method::POST
        && (within(path, "/me/appointment-requests")
            || (path.starts_with("/me/recommendations/") && path.ends_with("/appointment-request")))
}

pub async fn middleware_with_deps<D: PortalSubscriptionDeps>(
    deps: &D,
    state: AppState,
    req: Request,
    next: Next,
) -> Response {
    if let Some(auth) = req.extensions().get::<AuthUser>()
        && auth.role == Role::Patient
        && !basic_path(req.uri().path())
    {
        let path = req.uri().path();
        let patient_id = match portal_patient_id(deps, &state, auth).await {
            Ok(id) => id,
            Err(response) => return response,
        };
        let needs_tariff = tariff_path(req.method(), path);
        if needs_tariff || pause_closed_path(req.method(), path) {
            let active = match has_active_subscription(&state, patient_id).await {
                Ok(value) => value,
                Err(response) => return response,
            };
            if !active {
                let paused = match has_paused_subscription(&state, patient_id).await {
                    Ok(value) => value,
                    Err(response) => return response,
                };
                let allowed = if needs_tariff {
                    paused && chat_path(path)
                } else {
                    !paused
                };
                if !allowed {
                    return subscription_required();
                }
            }
        }
    }
    next.run(req).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_access_does_not_include_paid_modules_or_similar_prefixes() {
        for path in [
            "/me",
            "/me/profile",
            "/me/appearance",
            "/auth/sessions",
            "/me/totp/setup",
            "/me/privacy-requests",
            "/me/consent-choices",
            "/me/documents/a/download",
            "/me/invoices/a/payments",
            "/me/lead-requests/a",
            "/me/account-statement",
            "/me/email-check",
        ] {
            assert!(basic_path(path), "{path}");
            assert!(basic_path(&format!("/api/v1{path}")), "{path}");
        }
        for path in [
            "/me/appointments",
            "/me/subscriptions",
            "/messages/conversations",
            "/me/recommendations",
            "/me/clinical",
            "/me/documents-extra",
            "/patients/a/clinical",
        ] {
            assert!(!basic_path(path), "{path}");
        }
    }

    #[test]
    fn notification_paths_need_no_tariff_and_open_for_lead_cabinet() {
        for (method, path) in [
            (Method::GET, "/notifications"),
            (Method::GET, "/api/v1/notifications"),
            (Method::GET, "/notifications/unread-count"),
            (Method::POST, "/api/v1/notifications/a/read"),
            (Method::POST, "/notifications/read-all"),
        ] {
            assert!(basic_path(path), "{method} {path}");
            assert!(!tariff_path(&method, path), "{method} {path}");
        }
        assert!(!basic_path("/notificationsx"));
    }

    #[test]
    fn video_call_paths_need_no_tariff() {
        for (method, path) in [
            (Method::GET, "/video-calls/active"),
            (Method::POST, "/video-calls"),
            (Method::POST, "/api/v1/video-calls/a/join"),
            (Method::POST, "/video-calls/a/decline"),
        ] {
            assert!(basic_path(path), "{method} {path}");
            assert!(!tariff_path(&method, path), "{method} {path}");
        }
        assert!(!basic_path("/video-callsx"));
    }

    #[test]
    fn only_a_new_concierge_request_and_the_chat_need_a_tariff() {
        for (method, path) in [
            (Method::POST, "/me/concierge-services"),
            (Method::POST, "/api/v1/me/concierge-services"),
            (Method::GET, "/messages/conversations"),
            (Method::POST, "/messages/a/upload"),
            (Method::GET, "/api/v1/messages/unread-total"),
        ] {
            assert!(tariff_path(&method, path), "{method} {path}");
        }
        for (method, path) in [
            (Method::GET, "/me/concierge-services"),
            (Method::POST, "/me/concierge-services/a/cancel"),
            (Method::GET, "/me/appointments"),
            (Method::GET, "/me/appointment-requests"),
            (Method::POST, "/me/appointment-requests"),
            (Method::GET, "/me/followup-milestones"),
            (Method::GET, "/me/subscriptions"),
            (Method::GET, "/me/recommendations"),
            (Method::GET, "/me/next-actions"),
            (Method::GET, "/notifications"),
            (Method::POST, "/notifications/a/read"),
            (Method::GET, "/messagesX"),
        ] {
            assert!(!tariff_path(&method, path), "{method} {path}");
        }
    }

    #[test]
    fn a_pause_closes_new_appointment_requests_only() {
        assert!(pause_closed_path(&Method::POST, "/me/appointment-requests"));
        assert!(pause_closed_path(
            &Method::POST,
            "/api/v1/me/appointment-requests/a/withdraw"
        ));
        assert!(pause_closed_path(
            &Method::POST,
            "/me/recommendations/rec-1/appointment-request"
        ));
        assert!(pause_closed_path(
            &Method::POST,
            "/api/v1/me/recommendations/rec-1/appointment-request/"
        ));
        assert!(!pause_closed_path(
            &Method::GET,
            "/me/recommendations/rec-1/appointment-request"
        ));
        assert!(!pause_closed_path(&Method::GET, "/me/appointment-requests"));
        assert!(!pause_closed_path(&Method::GET, "/me/appointments"));
        assert!(!pause_closed_path(
            &Method::POST,
            "/me/appointment-requestsX"
        ));
    }
}
