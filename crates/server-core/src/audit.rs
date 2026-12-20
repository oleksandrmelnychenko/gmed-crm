use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use axum::body::Body;
use axum::extract::{ConnectInfo, Extension, MatchedPath, Request, State};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::Response;
use gmed_db::DbPool;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::state::AppState;

pub const CHANNEL_CAPACITY: usize = 10_000;

pub const DEFAULT_TECHNICAL_RETENTION_DAYS: i64 = 3;
pub const DEFAULT_MEANINGFUL_RETENTION_DAYS: i64 = 365;

const HTTP_ACTION: &str = "http_request";
const HTTP_ENTITY_TYPE: &str = "http";
const UNMATCHED_ROUTE: &str = "<unmatched>";
const ROUTINE_READ_ROUTE_SUFFIXES: &[&str] = &[
    // The viewer loads a study image by image; opening the study is recorded once.
    "/imaging/instances/{instance_id}/file",
    "/admin/activity",
    "/me",
    "/messages/unread-total",
    "/notifications/unread-count",
    "/stats/leads/by-status",
    "/users/online",
    "/video-calls/active",
    "/video-calls/recent",
    "/video-calls/callable",
    "/video-calls/{call_id}",
];

#[derive(Debug, Clone)]
pub struct AuditEvent {
    pub user_id: Option<Uuid>,
    pub action: String,
    pub entity_type: String,
    pub entity_id: Option<Uuid>,
    pub context: Value,
    pub old_value: Option<Value>,
    pub new_value: Option<Value>,
    pub ip_hash: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditRetentionReport {
    pub deleted: u64,
    pub technical_days: i64,
    pub meaningful_days: i64,
}

#[derive(Debug, Clone, Default)]
pub struct AuditContext(Arc<Mutex<AuditAnnotation>>);

#[derive(Debug, Clone, Default)]
struct AuditAnnotation {
    entity_type: Option<String>,
    entity_id: Option<Uuid>,
    action: Option<String>,
    context: Option<Value>,
    old_value: Option<Value>,
    new_value: Option<Value>,
}

impl AuditContext {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, AuditAnnotation> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn set_entity(&self, entity_type: impl Into<String>, entity_id: Uuid) {
        let mut slot = self.lock();
        slot.entity_type = Some(entity_type.into());
        slot.entity_id = Some(entity_id);
    }

    pub fn set_action(&self, action: impl Into<String>) {
        self.lock().action = Some(action.into());
    }

    pub fn set_context(&self, context: Value) {
        self.lock().context = Some(context);
    }

    pub fn set_old_value(&self, value: Value) {
        self.lock().old_value = Some(value);
    }

    pub fn set_new_value(&self, value: Value) {
        self.lock().new_value = Some(value);
    }

    fn take(&self) -> AuditAnnotation {
        self.lock().clone()
    }
}

#[derive(Clone)]
enum SenderInner {
    Real {
        tx: mpsc::Sender<AuditEvent>,
        ip_salt: Arc<String>,
    },
    NoOp,
}

#[derive(Clone)]
pub struct AuditSender {
    inner: SenderInner,
}

impl AuditSender {
    pub fn noop() -> Self {
        Self {
            inner: SenderInner::NoOp,
        }
    }

    pub fn try_send(&self, event: AuditEvent) {
        match &self.inner {
            SenderInner::Real { tx, .. } => {
                if let Err(e) = tx.try_send(event) {
                    metrics::counter!(crate::business_metrics::AUDIT_EVENTS_DROPPED_TOTAL)
                        .increment(1);
                    tracing::warn!(error = %e, "audit_log channel saturated, event dropped");
                }
            }
            SenderInner::NoOp => {}
        }
    }

    pub fn hash_ip(&self, ip: IpAddr) -> String {
        hash_client_ip(ip, self.salt())
    }

    pub fn hash_login_subject(&self, email: &str) -> String {
        crate::auth::login_throttle::subject_hash_with_salt(email, self.salt())
    }

    fn salt(&self) -> &str {
        match &self.inner {
            SenderInner::Real { ip_salt, .. } => ip_salt.as_str(),
            SenderInner::NoOp => "noop-salt",
        }
    }

    pub fn hash_ip_from_str(&self, raw: &str) -> Option<String> {
        raw.parse::<IpAddr>().ok().map(|ip| self.hash_ip(ip))
    }
}

pub fn auth_event(
    action: impl Into<String>,
    user_id: Option<Uuid>,
    ip_hash: Option<String>,
    context: Value,
) -> AuditEvent {
    AuditEvent {
        user_id,
        action: action.into(),
        entity_type: "auth".to_string(),
        entity_id: user_id,
        context,
        old_value: None,
        new_value: None,
        ip_hash,
    }
}

pub fn domain_event(
    action: impl Into<String>,
    user_id: Option<Uuid>,
    entity_type: impl Into<String>,
    entity_id: Option<Uuid>,
    context: Value,
) -> AuditEvent {
    AuditEvent {
        user_id,
        action: action.into(),
        entity_type: entity_type.into(),
        entity_id,
        context,
        old_value: None,
        new_value: None,
        ip_hash: None,
    }
}

pub fn domain_diff_event(
    action: impl Into<String>,
    user_id: Option<Uuid>,
    entity_type: impl Into<String>,
    entity_id: Option<Uuid>,
    old_value: Value,
    new_value: Value,
) -> AuditEvent {
    AuditEvent {
        user_id,
        action: action.into(),
        entity_type: entity_type.into(),
        entity_id,
        context: json!({}),
        old_value: Some(old_value),
        new_value: Some(new_value),
        ip_hash: None,
    }
}

pub struct AuditWriterHandle {
    drain_tx: Option<tokio::sync::oneshot::Sender<()>>,
    task: tokio::task::JoinHandle<()>,
}

impl AuditWriterHandle {
    pub async fn shutdown(mut self) {
        if let Some(tx) = self.drain_tx.take() {
            let _ = tx.send(());
        }
        match tokio::time::timeout(std::time::Duration::from_secs(5), &mut self.task).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                tracing::warn!(error = %error, "audit_log writer task failed on shutdown")
            }
            Err(_) => {
                tracing::warn!("audit_log writer timed out draining queued events on shutdown")
            }
        }
    }
}

pub fn spawn_writer_with_handle(pool: DbPool, ip_salt: String) -> (AuditSender, AuditWriterHandle) {
    let (tx, mut rx) = mpsc::channel::<AuditEvent>(CHANNEL_CAPACITY);
    let (drain_tx, mut drain_rx) = tokio::sync::oneshot::channel::<()>();

    let task = tokio::spawn(async move {
        let mut drain_armed = true;
        loop {
            tokio::select! {
                maybe_event = rx.recv() => {
                    let Some(event) = maybe_event else {
                        break;
                    };
                    if let Err(e) = write_event(&pool, &event).await {
                        tracing::error!(error = %e, action = %event.action, "failed to persist audit_log row");
                    }
                }
                drain_result = &mut drain_rx, if drain_armed => {
                    match drain_result {
                        Ok(()) => {
                            rx.close();
                            while let Some(event) = rx.recv().await {
                                if let Err(e) = write_event(&pool, &event).await {
                                    tracing::error!(error = %e, action = %event.action, "failed to flush audit_log row on shutdown");
                                }
                            }
                            break;
                        }
                        Err(_) => {
                            drain_armed = false;
                        }
                    }
                }
            }
        }
    });

    (
        AuditSender {
            inner: SenderInner::Real {
                tx,
                ip_salt: Arc::new(ip_salt),
            },
        },
        AuditWriterHandle {
            drain_tx: Some(drain_tx),
            task,
        },
    )
}

pub fn spawn_writer(pool: DbPool, ip_salt: String) -> AuditSender {
    let (sender, _handle) = spawn_writer_with_handle(pool, ip_salt);
    sender
}

pub async fn write_in_transaction(
    conn: &mut sqlx::PgConnection,
    event: &AuditEvent,
) -> Result<(), sqlx::Error> {
    write_event(conn, event).await
}

async fn write_event<'e, E>(executor: E, event: &AuditEvent) -> Result<(), sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    sqlx::query(
        r#"
        INSERT INTO audit_log
            (user_id, action, entity_type, entity_id, old_value, new_value, context, ip_address)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        "#,
    )
    .bind(event.user_id)
    .bind(&event.action)
    .bind(&event.entity_type)
    .bind(event.entity_id)
    .bind(event.old_value.as_ref())
    .bind(event.new_value.as_ref())
    .bind(&event.context)
    .bind(event.ip_hash.as_deref())
    .execute(executor)
    .await
    .map(|_| ())
}

fn normalize_retention_days(raw: Option<&str>, default: i64) -> i64 {
    raw.and_then(|value| value.trim().parse::<i64>().ok())
        .unwrap_or(default)
        .clamp(1, 3_650)
}

async fn retention_days(pool: &DbPool, key: &str, default: i64) -> Result<i64, sqlx::Error> {
    let raw = sqlx::query_scalar::<_, String>(
        "SELECT value #>> '{}' FROM system_settings WHERE key = $1",
    )
    .bind(key)
    .fetch_optional(pool)
    .await?;

    Ok(normalize_retention_days(raw.as_deref(), default))
}

pub async fn configured_retention_days(pool: &DbPool) -> Result<(i64, i64), sqlx::Error> {
    let technical_days = retention_days(
        pool,
        "cleanup_audit_http_days",
        DEFAULT_TECHNICAL_RETENTION_DAYS,
    )
    .await?;
    let meaningful_days = retention_days(
        pool,
        "cleanup_audit_log_days",
        DEFAULT_MEANINGFUL_RETENTION_DAYS,
    )
    .await?;
    Ok((technical_days, meaningful_days))
}

pub async fn purge_expired(pool: &DbPool) -> Result<AuditRetentionReport, sqlx::Error> {
    let (technical_days, meaningful_days) = configured_retention_days(pool).await?;

    let mut tx = pool.begin().await?;
    sqlx::query("SET LOCAL gmed.audit_retention_cleanup = 'on'")
        .execute(&mut *tx)
        .await?;
    let result = sqlx::query(
        r#"
        DELETE FROM audit_log
        WHERE (action = 'http_request'
               AND created_at < now() - make_interval(days => $1))
           OR (action <> 'http_request'
               AND entity_type NOT IN (
                   'invoice', 'external_invoice', 'payment', 'mollie_payment',
                   'financial_account', 'company_financial_account', 'financial_account_transfer',
                   'tax_profile', 'datev', 'accounting_entry', 'credit_note', 'dunning',
                   'provider_settlement', 'concierge_expense',
                   'patient', 'document', 'consent', 'privacy_request', 'clinical_record',
                   'personnel_integrity', 'key_rotation'
               )
               AND created_at < now() - make_interval(days => $2))
           OR (action <> 'http_request'
               AND created_at < now() - make_interval(days => 3650))
        "#,
    )
    .bind(technical_days as i32)
    .bind(meaningful_days as i32)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(AuditRetentionReport {
        deleted: result.rows_affected(),
        technical_days,
        meaningful_days,
    })
}

pub fn hash_client_ip(ip: IpAddr, salt: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(ip.to_string().as_bytes());
    hasher.update(b"::");
    hasher.update(salt.as_bytes());
    format!("sha256:{}", hex::encode(hasher.finalize()))
}

pub async fn middleware(
    State(state): State<AppState>,
    mut request: Request<Body>,
    next: Next,
) -> Response {
    let context = AuditContext::new();
    request.extensions_mut().insert(context.clone());

    let method = request.method().clone();
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map(|m| m.as_str().to_string())
        .unwrap_or_else(|| UNMATCHED_ROUTE.to_string());
    let user_id = request.extensions().get::<AuthUser>().map(|u| u.user_id);
    let peer_ip = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip());
    let client_ip = gmed_ops_core::rate_limit::effective_client_ip(request.headers(), peer_ip);

    let started = std::time::Instant::now();
    let response = next.run(request).await;
    let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

    let annotation = context.take();
    let is_annotated = annotation.action.is_some()
        || annotation.entity_type.is_some()
        || annotation.entity_id.is_some();
    if !is_annotated && is_routine_background_read(&method, &route, response.status().as_u16()) {
        return response;
    }
    let base_context = build_context_json(&method, &route, response.status().as_u16(), latency_ms);
    let merged_context = match annotation.context {
        Some(overlay) => merge_json_objects(base_context, overlay),
        None => base_context,
    };
    let event = AuditEvent {
        user_id,
        action: annotation.action.unwrap_or_else(|| HTTP_ACTION.to_string()),
        entity_type: annotation
            .entity_type
            .unwrap_or_else(|| HTTP_ENTITY_TYPE.to_string()),
        entity_id: annotation.entity_id,
        context: merged_context,
        old_value: annotation.old_value,
        new_value: annotation.new_value,
        ip_hash: client_ip.map(|ip| state.audit_sender.hash_ip(ip)),
    };
    state.audit_sender.try_send(event);

    response
}

fn is_routine_background_read(method: &Method, route: &str, status: u16) -> bool {
    (method == Method::GET || method == Method::HEAD || method == Method::OPTIONS)
        && status < 400
        && ROUTINE_READ_ROUTE_SUFFIXES
            .iter()
            .any(|suffix| route.ends_with(suffix))
}

fn build_context_json(method: &Method, route: &str, status: u16, latency_ms: u64) -> Value {
    json!({
        "method": method.as_str(),
        "route": route,
        "status": status,
        "latency_ms": latency_ms,
    })
}

fn merge_json_objects(base: Value, overlay: Value) -> Value {
    match (base, overlay) {
        (Value::Object(mut base_map), Value::Object(overlay_map)) => {
            for (k, v) in overlay_map {
                base_map.insert(k, v);
            }
            Value::Object(base_map)
        }
        (_, overlay) => overlay,
    }
}

pub type AuditExtension = Extension<AuditContext>;

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    #[test]
    fn hash_client_ip_is_deterministic_per_salt() {
        let ip = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 42));
        let a = hash_client_ip(ip, "salt-a");
        let b = hash_client_ip(ip, "salt-a");
        assert_eq!(a, b);
        assert!(a.starts_with("sha256:"));
    }

    #[test]
    fn different_salts_produce_different_hashes() {
        let ip = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 42));
        let a = hash_client_ip(ip, "salt-a");
        let b = hash_client_ip(ip, "salt-b");
        assert_ne!(a, b);
    }

    #[test]
    fn different_ips_produce_different_hashes() {
        let a = hash_client_ip(IpAddr::V4(Ipv4Addr::new(1, 2, 3, 4)), "s");
        let b = hash_client_ip(IpAddr::V4(Ipv4Addr::new(1, 2, 3, 5)), "s");
        assert_ne!(a, b);
    }

    #[test]
    fn hash_does_not_contain_the_raw_ip() {
        let ip = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 99));
        let hash = hash_client_ip(ip, "salt");
        assert!(!hash.contains("203"));
        assert!(!hash.contains("113"));
    }

    #[test]
    fn retention_days_are_bounded_and_fall_back_safely() {
        assert_eq!(normalize_retention_days(Some("14"), 7), 14);
        assert_eq!(normalize_retention_days(Some("0"), 7), 1);
        assert_eq!(normalize_retention_days(Some("99999"), 7), 3_650);
        assert_eq!(normalize_retention_days(Some("invalid"), 7), 7);
        assert_eq!(normalize_retention_days(None, 365), 365);
    }

    #[test]
    fn successful_background_polls_are_not_audit_events() {
        for route in [
            "/api/v1/me",
            "/api/v1/users/online",
            "/api/v1/notifications/unread-count",
            "/api/v1/messages/unread-total",
            "/api/v1/stats/leads/by-status",
            "/api/v1/admin/activity",
        ] {
            assert!(is_routine_background_read(&Method::GET, route, 200));
        }
    }

    #[test]
    fn the_active_calls_read_is_routine() {
        assert!(is_routine_background_read(
            &Method::GET,
            "/api/v1/video-calls/active",
            200
        ));
        assert!(!is_routine_background_read(
            &Method::POST,
            "/api/v1/video-calls/active",
            200
        ));
    }

    #[test]
    fn reading_one_call_is_routine_and_its_changes_stay_audited() {
        assert!(is_routine_background_read(
            &Method::GET,
            "/api/v1/video-calls/{call_id}",
            200
        ));
        assert!(!is_routine_background_read(
            &Method::GET,
            "/api/v1/video-calls/{call_id}",
            404
        ));
        for action in ["join", "leave", "decline", "end"] {
            assert!(!is_routine_background_read(
                &Method::POST,
                &format!("/api/v1/video-calls/{{call_id}}/{action}"),
                204
            ));
        }
        assert!(!is_routine_background_read(
            &Method::POST,
            "/api/v1/video-calls",
            201
        ));
    }

    #[test]
    fn mutations_and_failed_background_reads_remain_audited() {
        assert!(!is_routine_background_read(
            &Method::POST,
            "/api/v1/users/online",
            200
        ));
        assert!(!is_routine_background_read(
            &Method::GET,
            "/api/v1/users/online",
            500
        ));
        assert!(!is_routine_background_read(
            &Method::GET,
            "/api/v1/patients",
            200
        ));
    }

    #[test]
    fn audit_context_stores_entity_and_action() {
        let ctx = AuditContext::new();
        let id = Uuid::new_v4();
        ctx.set_entity("patient", id);
        ctx.set_action("read_patient");
        let taken = ctx.take();
        assert_eq!(taken.entity_type.as_deref(), Some("patient"));
        assert_eq!(taken.entity_id, Some(id));
        assert_eq!(taken.action.as_deref(), Some("read_patient"));
    }

    #[test]
    fn audit_context_default_is_empty() {
        let taken = AuditContext::new().take();
        assert_eq!(taken.entity_type, None);
        assert_eq!(taken.entity_id, None);
        assert_eq!(taken.action, None);
    }

    #[test]
    fn noop_sender_does_not_panic_when_draining_events() {
        let sender = AuditSender::noop();
        for i in 0..1000 {
            sender.try_send(AuditEvent {
                user_id: None,
                action: "noop".into(),
                entity_type: "t".into(),
                entity_id: None,
                context: json!({ "i": i }),
                old_value: None,
                new_value: None,
                ip_hash: None,
            });
        }
    }

    #[test]
    fn noop_sender_hashes_ips_deterministically() {
        let sender = AuditSender::noop();
        let ip = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1));
        assert_eq!(sender.hash_ip(ip), sender.hash_ip(ip));
    }

    #[test]
    fn build_context_json_has_the_expected_shape() {
        let v = build_context_json(&Method::GET, "/api/v1/patients/{id}", 200, 42);
        assert_eq!(v["method"], "GET");
        assert_eq!(v["route"], "/api/v1/patients/{id}");
        assert_eq!(v["status"], 200);
        assert_eq!(v["latency_ms"], 42);
    }

    #[test]
    fn hash_ip_from_str_parses_valid_ipv4() {
        let sender = AuditSender::noop();
        let hash = sender.hash_ip_from_str("203.0.113.1");
        assert!(hash.is_some());
        assert!(hash.unwrap().starts_with("sha256:"));
    }

    #[test]
    fn hash_ip_from_str_parses_valid_ipv6() {
        let sender = AuditSender::noop();
        assert!(sender.hash_ip_from_str("2001:db8::1").is_some());
    }

    #[test]
    fn hash_ip_from_str_returns_none_on_garbage() {
        let sender = AuditSender::noop();
        assert!(sender.hash_ip_from_str("not-an-ip").is_none());
        assert!(sender.hash_ip_from_str("").is_none());
    }

    #[test]
    fn auth_event_has_stable_entity_type_and_copies_user_id_to_entity_id() {
        let uid = Uuid::new_v4();
        let event = auth_event("login_success", Some(uid), None, json!({ "k": "v" }));
        assert_eq!(event.action, "login_success");
        assert_eq!(event.entity_type, "auth");
        assert_eq!(event.entity_id, Some(uid));
        assert_eq!(event.user_id, Some(uid));
    }

    #[test]
    fn auth_event_with_no_user_leaves_entity_id_none() {
        let event = auth_event("login_failure", None, None, json!({}));
        assert_eq!(event.user_id, None);
        assert_eq!(event.entity_id, None);
    }

    #[test]
    fn audit_context_stores_context_old_and_new_value() {
        let ctx = AuditContext::new();
        ctx.set_context(json!({ "viewed_sections": ["diagnosis", "notes"] }));
        ctx.set_old_value(json!({ "status": "draft" }));
        ctx.set_new_value(json!({ "status": "signed" }));
        let taken = ctx.take();
        assert_eq!(
            taken.context,
            Some(json!({ "viewed_sections": ["diagnosis", "notes"] }))
        );
        assert_eq!(taken.old_value, Some(json!({ "status": "draft" })));
        assert_eq!(taken.new_value, Some(json!({ "status": "signed" })));
    }

    #[test]
    fn merge_json_objects_overlays_handler_keys_on_base() {
        let base = json!({ "method": "GET", "route": "/x", "status": 200 });
        let overlay = json!({ "status": 418, "handler_field": "value" });
        let merged = merge_json_objects(base, overlay);
        assert_eq!(merged["method"], "GET");
        assert_eq!(merged["route"], "/x");
        assert_eq!(merged["status"], 418);
        assert_eq!(merged["handler_field"], "value");
    }

    #[test]
    fn merge_json_objects_with_non_object_overlay_keeps_overlay() {
        let merged = merge_json_objects(json!({ "a": 1 }), json!("not an object"));
        assert_eq!(merged, json!("not an object"));
    }

    #[test]
    fn merge_json_objects_with_non_object_base_keeps_overlay() {
        let merged = merge_json_objects(json!(42), json!({ "a": 1 }));
        assert_eq!(merged, json!({ "a": 1 }));
    }

    #[test]
    fn auth_event_sets_old_and_new_value_to_none() {
        let event = auth_event("login_success", Some(Uuid::new_v4()), None, json!({}));
        assert!(event.old_value.is_none());
        assert!(event.new_value.is_none());
    }

    #[test]
    fn domain_event_carries_supplied_entity_and_no_ip() {
        let actor = Uuid::new_v4();
        let target = Uuid::new_v4();
        let event = domain_event(
            "anonymize_patient",
            Some(actor),
            "patient",
            Some(target),
            json!({ "article": "Art. 17" }),
        );
        assert_eq!(event.action, "anonymize_patient");
        assert_eq!(event.entity_type, "patient");
        assert_eq!(event.entity_id, Some(target));
        assert_eq!(event.user_id, Some(actor));
        assert!(event.ip_hash.is_none());
        assert!(event.old_value.is_none());
        assert!(event.new_value.is_none());
    }

    #[test]
    fn domain_diff_event_populates_old_and_new() {
        let actor = Uuid::new_v4();
        let target = Uuid::new_v4();
        let event = domain_diff_event(
            "update_case",
            Some(actor),
            "case",
            Some(target),
            json!({ "status": "draft" }),
            json!({ "status": "signed" }),
        );
        assert_eq!(event.old_value, Some(json!({ "status": "draft" })));
        assert_eq!(event.new_value, Some(json!({ "status": "signed" })));
        assert_eq!(event.action, "update_case");
    }

    #[test]
    fn the_recent_calls_read_is_routine() {
        assert!(is_routine_background_read(
            &Method::GET,
            "/api/v1/video-calls/recent",
            200
        ));
        assert!(!is_routine_background_read(
            &Method::GET,
            "/api/v1/video-calls/recent",
            403
        ));
        assert!(!is_routine_background_read(
            &Method::POST,
            "/api/v1/video-calls/recent",
            200
        ));
    }

    #[test]
    fn the_callable_read_is_routine() {
        assert!(is_routine_background_read(
            &Method::GET,
            "/api/v1/video-calls/callable",
            200
        ));
        assert!(!is_routine_background_read(
            &Method::GET,
            "/api/v1/video-calls/callable",
            403
        ));
        assert!(!is_routine_background_read(
            &Method::POST,
            "/api/v1/video-calls/callable",
            200
        ));
    }
}
