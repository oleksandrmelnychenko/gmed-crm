//! Closed patient cabinet (owner decision 2026-11-30).
//!
//! CEO and patient managers close the patient portal of one patient from the
//! patient card (`POST /patients/{id}/portal-closure`). While it is closed,
//! every portal login of the patient — the own login and parents — sees
//! nothing of the patient after the lead: documents, invoices and payments,
//! orders and plans, visits, recommendations, the medical record, the chat
//! and notifications. Sign-in, the account pages, privacy requests and
//! consents stay; the lead cabinet before conversion is not touched. Items
//! staff left unchecked in the closing dialog stay visible
//! (`patient_portal_closure_exceptions`); opening lifts everything again.
//!
//! The rule is enforced on the server in three places:
//! * the list reads of the portal add `portal_item_visible(...)` (migration
//!   `20261130173000_patient_portal_closure.sql`) to their own visibility
//!   rules, so they answer with their normal empty states;
//! * [`middleware`] answers every portal path that names one item (a
//!   document, an invoice, a recommendation, an order's service) with 404
//!   when that item is hidden, and refuses new requests, uploads, the data
//!   export and any portal path not classified here with 403
//!   `portal_closed` — unknown paths fail closed;
//! * the chat, the notifications and the realtime events ask [`gate_for`]
//!   themselves.

use std::collections::{BTreeMap, HashSet};

use axum::{
    Json, Router,
    extract::{Extension, Path, Request, State},
    http::{Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::mail::coded;
use crate::state::AppState;
use gmed_domain::role::Role;

/// Item kinds staff can keep visible, in the order the dialog groups them.
pub(crate) const ITEM_KINDS: &[&str] = &[
    "document",
    "invoice",
    "order",
    "appointment",
    "recommendation",
    "clinical",
    "chat",
];

/// Sections of the medical record (`GET /me/clinical`): the section key and
/// the response fields it covers.
pub(crate) const CLINICAL_SECTIONS: &[(&str, &[&str])] = &[
    ("diagnoses", &["diagnoses"]),
    ("allergies", &["allergies"]),
    ("medications", &["medications", "medication_list"]),
    ("procedures", &["procedures"]),
    ("examinations", &["examinations"]),
    ("lab_results", &["lab_results"]),
    ("vitals", &["vitals_history"]),
    (
        "vaccination",
        &[
            "vaccination",
            "vaccination_overview",
            "vaccination_updated_at",
        ],
    ),
    ("doctors", &["doctors"]),
];

pub fn router() -> Router<AppState> {
    Router::new().route(
        "/patients/{patient_id}/portal-closure",
        get(get_portal_closure).post(set_portal_closure),
    )
}

/// What one portal login may see of one patient.
#[derive(Debug, Clone, Default)]
pub(crate) struct PortalGate {
    closed: bool,
    kept: HashSet<(String, String)>,
}

impl PortalGate {
    pub(crate) fn open() -> Self {
        Self::default()
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.closed
    }

    pub(crate) fn allows(&self, kind: &str, item_ref: &str) -> bool {
        !self.closed
            || self
                .kept
                .contains(&(kind.to_string(), item_ref.to_ascii_lowercase()))
    }

    pub(crate) fn allows_id(&self, kind: &str, id: Uuid) -> bool {
        self.allows(kind, &id.to_string())
    }

    pub(crate) fn keeps_any(&self, kind: &str) -> bool {
        self.kept.iter().any(|(k, _)| k == kind)
    }
}

/// The gate of one patient, read fresh (no cache: staff expect the switch to
/// act on the next request).
pub(crate) async fn load_gate(
    db: &sqlx::PgPool,
    patient_id: Uuid,
) -> Result<PortalGate, sqlx::Error> {
    let closed: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM patient_portal_closures WHERE patient_id = $1)",
    )
    .bind(patient_id)
    .fetch_one(db)
    .await?;
    if !closed {
        return Ok(PortalGate::open());
    }
    let rows = sqlx::query(
        "SELECT item_kind, item_ref FROM patient_portal_closure_exceptions WHERE patient_id = $1",
    )
    .bind(patient_id)
    .fetch_all(db)
    .await?;
    Ok(PortalGate {
        closed: true,
        kept: rows
            .into_iter()
            .map(|row| {
                (
                    row.get::<String, _>("item_kind"),
                    row.get::<String, _>("item_ref").to_ascii_lowercase(),
                )
            })
            .collect(),
    })
}

/// [`load_gate`] for a handler that already resolved the portal's patient.
pub(crate) async fn gate_for(state: &AppState, patient_id: Uuid) -> Result<PortalGate, Response> {
    load_gate(&state.db, patient_id).await.map_err(|error| {
        tracing::error!(%error, %patient_id, "load portal closure");
        internal()
    })
}

/// The gate of the patient a portal request is about; staff get an open gate.
/// A login none of whose patients is closed is answered without resolving
/// the patient.
pub(crate) async fn gate_for_request(
    state: &AppState,
    auth: &AuthUser,
) -> Result<PortalGate, Response> {
    if auth.role != Role::Patient {
        return Ok(PortalGate::open());
    }
    let any_closed: bool = sqlx::query_scalar(
        "SELECT EXISTS(
             SELECT 1 FROM patient_assignments a
             JOIN patient_portal_closures c ON c.patient_id = a.patient_id
             WHERE a.user_id = $1 AND a.revoked_at IS NULL)",
    )
    .bind(auth.user_id)
    .fetch_one(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, user_id = %auth.user_id, "check portal closures of a login");
        internal()
    })?;
    if !any_closed {
        return Ok(PortalGate::open());
    }
    match super::me::resolve_linked_patient_id(state, auth).await? {
        Some(patient_id) => gate_for(state, patient_id).await,
        None => Ok(PortalGate::open()),
    }
}

fn internal() -> Response {
    coded(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal",
        "Failed to check portal access",
    )
}

/// Refusal of a portal action while the cabinet is closed; the portal words
/// it from `error` (`api_portal_closed`).
pub(crate) fn portal_closed() -> Response {
    (
        StatusCode::FORBIDDEN,
        Json(json!({
            "error": "portal_closed",
            "code": "portal_closed",
            "message": "This action is not available in the patient portal",
        })),
    )
        .into_response()
}

fn hidden_item() -> Response {
    coded(StatusCode::NOT_FOUND, "not_found", "Not found")
}

// ---------------------------------------------------------------------------
// Middleware
// ---------------------------------------------------------------------------

/// How the closure treats a portal path.
#[derive(Debug, PartialEq, Eq)]
enum PortalPath {
    /// Open while closed, or the handler filters itself.
    Pass,
    /// Names one item: hidden → 404.
    Item(&'static str, String),
    /// A new request, upload or export: refused while closed.
    Refused,
}

fn within(path: &str, root: &str) -> bool {
    path == root
        || path
            .strip_prefix(root)
            .is_some_and(|tail| tail.starts_with('/'))
}

fn classify(method: &Method, path: &str) -> PortalPath {
    let path = path.strip_prefix("/api/v1").unwrap_or(path);
    let path = path.trim_end_matches('/');
    // Account, legal texts, the lead cabinet, the patient's own privacy
    // requests and consents, feedback and announcements stay open; the
    // listed portal reads filter in their handlers.
    const OPEN_EXACT: &[&str] = &[
        "/me",
        "/me/profile",
        "/me/appearance",
        "/me/password",
        "/me/email-check",
        "/users/online",
        "/me/documents",
        "/me/documents/uploads",
        "/me/document-alerts",
        "/me/translation-requests",
        "/me/invoices",
        "/me/account-statement",
        "/me/appointments",
        "/me/clinical",
        "/me/subscriptions",
        "/me/followup-milestones",
        "/me/next-actions",
        "/me/recommendations",
    ];
    const OPEN_ROOTS: &[&str] = &[
        "/auth",
        "/me/totp",
        "/legal",
        "/public",
        "/me/lead-requests",
        "/me/privacy-requests",
        "/me/consent-choices",
        "/me/feedback",
        "/announcements",
        "/translations",
        "/messages",
        "/notifications",
        "/video-calls",
    ];
    if OPEN_EXACT.contains(&path) || OPEN_ROOTS.iter().any(|root| within(path, root)) {
        return PortalPath::Pass;
    }
    if matches!(path, "/me/appointment-requests" | "/me/concierge-services") {
        return if method == Method::GET {
            PortalPath::Pass
        } else {
            PortalPath::Refused
        };
    }
    let segments: Vec<&str> = path.split('/').skip(1).collect();
    match segments.as_slice() {
        ["me", "documents", "uploads", id, ..] => PortalPath::Item("document", id.to_string()),
        ["me", "documents", "upload"] => PortalPath::Refused,
        ["me", "documents", id, ..] => PortalPath::Item("document", id.to_string()),
        ["me", "invoices", id, ..] => PortalPath::Item("invoice", id.to_string()),
        ["me", "recommendations", id, ..] => PortalPath::Item("recommendation", id.to_string()),
        ["me", "concierge-services", id, ..] => {
            PortalPath::Item("concierge_service", id.to_string())
        }
        _ => PortalPath::Refused,
    }
}

/// Protected-route middleware for patient logins (see the module docs).
pub async fn middleware(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let Some(auth) = req
        .extensions()
        .get::<AuthUser>()
        .filter(|auth| auth.role == Role::Patient)
        .cloned()
    else {
        return next.run(req).await;
    };
    let class = classify(req.method(), req.uri().path());
    if class == PortalPath::Pass {
        return next.run(req).await;
    }
    let gate = match gate_for_request(&state, &auth).await {
        Ok(gate) => gate,
        Err(response) => return response,
    };
    if !gate.is_closed() {
        return next.run(req).await;
    }
    match class {
        PortalPath::Pass => next.run(req).await,
        PortalPath::Refused => portal_closed(),
        PortalPath::Item(kind, raw_id) => {
            let Ok(id) = raw_id.parse::<Uuid>() else {
                return hidden_item();
            };
            let visible = if kind == "concierge_service" {
                // A service shows with its order.
                match sqlx::query_scalar::<_, Option<Uuid>>(
                    "SELECT order_id FROM concierge_services WHERE id = $1",
                )
                .bind(id)
                .fetch_optional(&state.db)
                .await
                {
                    Ok(order) => order
                        .flatten()
                        .is_some_and(|order| gate.allows_id("order", order)),
                    Err(error) => {
                        tracing::error!(%error, service_id = %id, "check closed portal service");
                        return internal();
                    }
                }
            } else {
                gate.allows_id(kind, id)
            };
            if visible {
                next.run(req).await
            } else {
                hidden_item()
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Medical record sections
// ---------------------------------------------------------------------------

/// Empties the sections of `/me/clinical` the closed cabinet hides. The head
/// (the patient's master data) shows only with a kept section.
pub(crate) fn apply_clinical_gate(view: &mut Value, gate: &PortalGate) {
    if !gate.is_closed() {
        return;
    }
    for (section, fields) in CLINICAL_SECTIONS {
        if gate.allows("clinical", section) {
            continue;
        }
        for field in *fields {
            if let Some(value) = view.get_mut(*field) {
                *value = if value.is_array() {
                    json!([])
                } else {
                    Value::Null
                };
            }
        }
    }
    if !gate.keeps_any("clinical")
        && let Some(head) = view.get_mut("patient")
    {
        *head = Value::Null;
    }
}

fn section_has_content(view: &Value, fields: &[&str]) -> bool {
    fields.iter().any(|field| match view.get(*field) {
        Some(Value::Array(rows)) => !rows.is_empty(),
        Some(Value::String(text)) => !text.trim().is_empty(),
        Some(Value::Null) | None => false,
        Some(_) => true,
    })
}

// ---------------------------------------------------------------------------
// Staff endpoints
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
struct KeptItem {
    kind: String,
    id: String,
}

#[derive(Debug, Deserialize)]
struct SetClosureRequest {
    closed: bool,
    #[serde(default)]
    keep_visible: Vec<KeptItem>,
}

async fn require_manager(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), Response> {
    if !super::lead_portal_account::may_issue_portal_password(auth.role) {
        return Err(coded(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Only the CEO or a patient manager can close the patient portal",
        ));
    }
    if !super::patients::has_patient_edit_access(state, auth, patient_id).await? {
        return Err(coded(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Insufficient permissions",
        ));
    }
    Ok(())
}

async fn patient_exists(state: &AppState, patient_id: Uuid) -> Result<(), Response> {
    let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM patients WHERE id = $1)")
        .bind(patient_id)
        .fetch_one(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(%error, %patient_id, "load patient for portal closure");
            internal()
        })?;
    if exists {
        Ok(())
    } else {
        Err(coded(
            StatusCode::NOT_FOUND,
            "patient_not_found",
            "Patient not found",
        ))
    }
}

/// `GET /patients/{id}/portal-closure`: whether the cabinet is closed, which
/// items are kept, and — for the roles that switch it — everything the
/// patient's portal shows while it is open, grouped by kind for the dialog.
async fn get_portal_closure(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
) -> Response {
    // Staff only: a portal login is assigned to its patient too.
    if auth.role == Role::Patient
        || !super::patients::has_patient_access(&state, &auth, patient_id)
            .await
            .unwrap_or(false)
    {
        return coded(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Insufficient permissions",
        );
    }
    if let Err(response) = patient_exists(&state, patient_id).await {
        return response;
    }
    let state_row = match sqlx::query(
        r#"SELECT c.closed_at, u.name AS closed_by_name
           FROM patient_portal_closures c
           LEFT JOIN users u ON u.id = c.closed_by
           WHERE c.patient_id = $1"#,
    )
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(%error, %patient_id, "load portal closure");
            return internal();
        }
    };
    let kept = match sqlx::query(
        "SELECT item_kind, item_ref FROM patient_portal_closure_exceptions
         WHERE patient_id = $1 ORDER BY item_kind, item_ref",
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows
            .into_iter()
            .map(|row| json!({"kind": row.get::<String, _>("item_kind"), "id": row.get::<String, _>("item_ref")}))
            .collect::<Vec<_>>(),
        Err(error) => {
            tracing::error!(%error, %patient_id, "load portal closure exceptions");
            return internal();
        }
    };
    let manages = if super::lead_portal_account::may_issue_portal_password(auth.role) {
        match super::patients::has_patient_edit_access(&state, &auth, patient_id).await {
            Ok(allowed) => allowed,
            Err(response) if response.status() == StatusCode::LOCKED => false,
            Err(response) => return response,
        }
    } else {
        false
    };
    let items = if manages {
        match visible_portal_items(&state, patient_id).await {
            Ok(items) => Value::Array(items),
            Err(response) => return response,
        }
    } else {
        Value::Null
    };
    Json(json!({
        "patient_id": patient_id,
        "closed": state_row.is_some(),
        "closed_at": state_row.as_ref().and_then(|row| row.try_get::<chrono::DateTime<chrono::Utc>, _>("closed_at").ok()),
        "closed_by_name": state_row.as_ref().and_then(|row| row.try_get::<Option<String>, _>("closed_by_name").ok().flatten()),
        "keep_visible": kept,
        "can_manage": manages,
        "items": items,
    }))
    .into_response()
}

/// `POST /patients/{id}/portal-closure` `{closed, keep_visible: [{kind, id}]}`.
/// Closing stores the kept items (each must be one the portal shows now);
/// opening deletes the closure with its kept items. The audit row is written
/// in the same transaction; a request that changes nothing writes none.
async fn set_portal_closure(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    Json(body): Json<SetClosureRequest>,
) -> Response {
    if let Err(response) = require_manager(&state, &auth, patient_id).await {
        return response;
    }
    if let Err(response) = patient_exists(&state, patient_id).await {
        return response;
    }

    let mut keep: Vec<(String, String)> = Vec::new();
    if body.closed {
        if body.keep_visible.len() > 2000 {
            return coded(
                StatusCode::UNPROCESSABLE_ENTITY,
                "too_many_items",
                "Too many items to keep visible",
            );
        }
        let visible = match visible_portal_items(&state, patient_id).await {
            Ok(items) => items
                .iter()
                .filter_map(|item| {
                    Some((
                        item.get("kind")?.as_str()?.to_string(),
                        item.get("id")?.as_str()?.to_ascii_lowercase(),
                    ))
                })
                .collect::<HashSet<_>>(),
            Err(response) => return response,
        };
        for item in &body.keep_visible {
            let entry = (
                item.kind.trim().to_string(),
                item.id.trim().to_ascii_lowercase(),
            );
            if !visible.contains(&entry) {
                return coded(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "portal_item_not_visible",
                    "An item to keep is not visible in the patient portal",
                );
            }
            if !keep.contains(&entry) {
                keep.push(entry);
            }
        }
        keep.sort();
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(%error, %patient_id, "begin portal closure");
            return internal();
        }
    };
    let result = async {
        // One switch at a time per patient.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text, 31))")
            .bind(patient_id)
            .execute(&mut *tx)
            .await?;
        let was_closed: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM patient_portal_closures WHERE patient_id = $1)",
        )
        .bind(patient_id)
        .fetch_one(&mut *tx)
        .await?;
        let previous: Vec<(String, String)> = sqlx::query_as(
            "SELECT item_kind, item_ref FROM patient_portal_closure_exceptions
             WHERE patient_id = $1 ORDER BY item_kind, item_ref",
        )
        .bind(patient_id)
        .fetch_all(&mut *tx)
        .await?;

        let action = if body.closed {
            if was_closed && previous == keep {
                return Ok::<_, sqlx::Error>(false);
            }
            if !was_closed {
                sqlx::query(
                    "INSERT INTO patient_portal_closures (patient_id, closed_by) VALUES ($1, $2)",
                )
                .bind(patient_id)
                .bind(auth.user_id)
                .execute(&mut *tx)
                .await?;
            }
            sqlx::query("DELETE FROM patient_portal_closure_exceptions WHERE patient_id = $1")
                .bind(patient_id)
                .execute(&mut *tx)
                .await?;
            for (kind, item_ref) in &keep {
                sqlx::query(
                    "INSERT INTO patient_portal_closure_exceptions (patient_id, item_kind, item_ref)
                     VALUES ($1, $2, $3)",
                )
                .bind(patient_id)
                .bind(kind)
                .bind(item_ref)
                .execute(&mut *tx)
                .await?;
            }
            if was_closed {
                "patient_portal_closure_updated"
            } else {
                "patient_portal_closed"
            }
        } else {
            if !was_closed {
                return Ok(false);
            }
            sqlx::query("DELETE FROM patient_portal_closures WHERE patient_id = $1")
                .bind(patient_id)
                .execute(&mut *tx)
                .await?;
            "patient_portal_opened"
        };
        let kept_json = |items: &[(String, String)]| {
            items
                .iter()
                .map(|(kind, id)| json!({"kind": kind, "id": id}))
                .collect::<Vec<_>>()
        };
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                action,
                Some(auth.user_id),
                "patient",
                Some(patient_id),
                json!({
                    "closed": body.closed,
                    "keep_visible": kept_json(&keep),
                    "previous_keep_visible": kept_json(&previous),
                    "was_closed": was_closed,
                }),
            ),
        )
        .await?;
        Ok(true)
    }
    .await;
    let changed = match result {
        Ok(changed) => changed,
        Err(error) => {
            tracing::error!(%error, %patient_id, "save portal closure");
            return internal();
        }
    };
    if let Err(error) = tx.commit().await {
        tracing::error!(%error, %patient_id, "commit portal closure");
        return internal();
    }
    if changed {
        crate::realtime::publish_patient_event(
            &state,
            Some(auth.user_id),
            "patient.portal_closure_changed",
            patient_id,
            json!({ "closed": body.closed }),
        )
        .await;
    }
    get_portal_closure(State(state), Extension(auth), Path(patient_id)).await
}

/// Everything the patient's portal shows while it is open (the rules of the
/// portal reads, for every active portal login of the patient), as
/// `{kind, id, label, date, detail}`.
pub(crate) async fn visible_portal_items(
    state: &AppState,
    patient_id: Uuid,
) -> Result<Vec<Value>, Response> {
    let today = crate::app_time::today();
    let db_error = |what: &'static str| {
        move |error: sqlx::Error| {
            tracing::error!(%error, %patient_id, what, "list visible portal items");
            internal()
        }
    };
    // Active portal logins of the patient: the own login and parents.
    let logins: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT DISTINCT a.user_id
           FROM patient_assignments a
           JOIN users u ON u.id = a.user_id AND u.role = 'patient'
           JOIN patients p ON p.id = a.patient_id
           WHERE a.patient_id = $1 AND a.revoked_at IS NULL
             AND NOT (a.source = 'lead_guardian' AND p.birth_date IS NOT NULL
                      AND p.birth_date <= ($2::date - INTERVAL '18 years')::date)"#,
    )
    .bind(patient_id)
    .bind(today)
    .fetch_all(&state.db)
    .await
    .map_err(db_error("logins"))?;

    let mut items = Vec::new();
    let mut push =
        |kind: &str, id: String, label: String, date: Option<String>, detail: Option<String>| {
            items.push(
                json!({"kind": kind, "id": id, "label": label, "date": date, "detail": detail}),
            );
        };

    let documents = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT d.id,
                  COALESCE(NULLIF(btrim(d.original_filename), ''), d.auto_name) AS label,
                  d.art,
                  COALESCE(max(ds.shared_at), d.created_at) AS at
           FROM documents d
           LEFT JOIN document_shares ds
                  ON ds.document_id = d.id AND ds.revoked_at IS NULL
                 AND ds.shared_with_user_id = ANY($2)
           WHERE d.patient_id = $1
             AND (
                 (ds.id IS NOT NULL AND d.visibility = 'patient_visible'
                  AND {current})
                 OR (d.ursprung = 'patient_portal' AND d.uploaded_by = ANY($2))
             )
           GROUP BY d.id
           ORDER BY at DESC"#,
        current = super::me::PORTAL_CURRENT_DOCUMENT_SQL
    )))
    .bind(patient_id)
    .bind(&logins)
    .fetch_all(&state.db)
    .await
    .map_err(db_error("documents"))?;
    for row in documents {
        push(
            "document",
            row.get::<Uuid, _>("id").to_string(),
            row.try_get::<String, _>("label").unwrap_or_default(),
            row.try_get::<chrono::DateTime<chrono::Utc>, _>("at")
                .ok()
                .map(|at| at.to_rfc3339()),
            row.try_get::<String, _>("art").ok(),
        );
    }

    let invoices = sqlx::query(
        r#"SELECT id, invoice_number, invoice_type, issued_at, total_gross, currency
           FROM invoices
           WHERE patient_id = $1 AND released_at IS NOT NULL AND portal_visible = true
           ORDER BY issued_at DESC NULLS LAST, created_at DESC"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    .map_err(db_error("invoices"))?;
    for row in invoices {
        let total = row
            .try_get::<rust_decimal::Decimal, _>("total_gross")
            .map(|value| {
                format!(
                    "{} {}",
                    crate::money::CommercialRounding::round_cents(value),
                    row.try_get::<String, _>("currency").unwrap_or_default()
                )
            })
            .ok();
        push(
            "invoice",
            row.get::<Uuid, _>("id").to_string(),
            row.try_get::<String, _>("invoice_number")
                .unwrap_or_default(),
            row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("issued_at")
                .ok()
                .flatten()
                .map(|at| at.to_rfc3339()),
            total,
        );
    }

    // Orders the portal shows something of: a released subscription, a
    // concierge service, or the follow-up milestones of a closing order.
    let orders = sqlx::query(
        r#"SELECT o.id, o.order_number, o.status, o.created_at
           FROM orders o
           WHERE o.patient_id = $1
             AND (
                 EXISTS (SELECT 1 FROM patient_service_packages psp
                         WHERE psp.order_id = o.id AND psp.patient_id = $1
                           AND psp.portal_visible = true)
                 OR EXISTS (SELECT 1 FROM concierge_services cs
                            LEFT JOIN appointments a ON a.id = cs.appointment_id
                            WHERE COALESCE(cs.order_id, a.order_id) = o.id AND cs.patient_id = $1
                              AND (a.id IS NULL OR a.portal_released_at IS NOT NULL))
                 OR (o.status <> 'cancelled' AND o.phase IN ('closure', 'followup'))
             )
           ORDER BY o.created_at DESC"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    .map_err(db_error("orders"))?;
    for row in orders {
        push(
            "order",
            row.get::<Uuid, _>("id").to_string(),
            row.try_get::<String, _>("order_number").unwrap_or_default(),
            row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                .ok()
                .map(|at| at.to_rfc3339()),
            row.try_get::<String, _>("status").ok(),
        );
    }

    let appointments = sqlx::query(
        r#"SELECT id, title, date, status
           FROM appointments
           WHERE patient_id = $1 AND appointment_type <> 'internal'
             AND portal_released_at IS NOT NULL
           ORDER BY date DESC, time_start DESC NULLS LAST"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    .map_err(db_error("appointments"))?;
    for row in appointments {
        push(
            "appointment",
            row.get::<Uuid, _>("id").to_string(),
            row.try_get::<Option<String>, _>("title")
                .ok()
                .flatten()
                .unwrap_or_default(),
            row.try_get::<chrono::NaiveDate, _>("date")
                .ok()
                .map(|day| day.to_string()),
            row.try_get::<String, _>("status").ok(),
        );
    }

    let recommendations = sqlx::query(
        r#"SELECT id, title, created_at, status
           FROM patient_recommendations
           WHERE patient_id = $1 AND portal_visible = true
           ORDER BY created_at DESC"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    .map_err(db_error("recommendations"))?;
    for row in recommendations {
        push(
            "recommendation",
            row.get::<Uuid, _>("id").to_string(),
            row.try_get::<String, _>("title").unwrap_or_default(),
            row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                .ok()
                .map(|at| at.to_rfc3339()),
            row.try_get::<String, _>("status").ok(),
        );
    }

    // A record without clinical data has no sections to list.
    if let Ok(view) = super::me_clinical::portal_clinical_view(state, patient_id).await {
        for (section, fields) in CLINICAL_SECTIONS {
            if section_has_content(&view, fields) {
                push(
                    "clinical",
                    section.to_string(),
                    section.to_string(),
                    None,
                    None,
                );
            }
        }
    }

    // Conversations of the patient's logins with staff, as the portal chat
    // lists them (messages of this patient; untagged ones stay hidden there).
    let chats = sqlx::query(
        r#"SELECT peer.id, peer.name, peer.role, max(m.created_at) AS last_at
           FROM direct_messages m
           JOIN users peer ON peer.id = CASE WHEN m.from_user = ANY($2) THEN m.to_user ELSE m.from_user END
           WHERE (m.from_user = ANY($2) OR m.to_user = ANY($2))
             AND peer.role <> 'patient' AND peer.is_active = true
             AND m.patient_id = $1
             AND m.deleted_at IS NULL AND m.redacted_at IS NULL
             AND (m.expires_at IS NULL OR m.expires_at > now())
           GROUP BY peer.id, peer.name, peer.role
           ORDER BY last_at DESC"#,
    )
    .bind(patient_id)
    .bind(&logins)
    .fetch_all(&state.db)
    .await
    .map_err(db_error("chats"))?;
    for row in chats {
        push(
            "chat",
            row.get::<Uuid, _>("id").to_string(),
            row.try_get::<String, _>("name").unwrap_or_default(),
            row.try_get::<chrono::DateTime<chrono::Utc>, _>("last_at")
                .ok()
                .map(|at| at.to_rfc3339()),
            row.try_get::<String, _>("role").ok(),
        );
    }

    // Stable grouping in the dialog's order.
    let mut grouped: BTreeMap<usize, Vec<Value>> = BTreeMap::new();
    for item in items {
        let kind = item.get("kind").and_then(Value::as_str).unwrap_or_default();
        let order = ITEM_KINDS
            .iter()
            .position(|k| *k == kind)
            .unwrap_or(ITEM_KINDS.len());
        grouped.entry(order).or_default().push(item);
    }
    Ok(grouped.into_values().flatten().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_call_paths_pass_a_closed_cabinet() {
        for (method, path) in [
            (Method::GET, "/video-calls/active"),
            (Method::POST, "/api/v1/video-calls/abc/join"),
            (Method::POST, "/video-calls/abc/decline"),
            (Method::GET, "/video-calls/abc"),
        ] {
            assert_eq!(classify(&method, path), PortalPath::Pass, "{method} {path}");
        }
        assert_eq!(classify(&Method::GET, "/video-callsx"), PortalPath::Refused);
    }

    #[test]
    fn portal_paths_are_classified_and_unknown_ones_fail_closed() {
        for path in [
            "/me",
            "/api/v1/me/profile",
            "/me/documents",
            "/me/documents/uploads",
            "/me/invoices",
            "/me/clinical",
            "/me/totp/setup",
            "/me/lead-requests/abc/documents",
            "/me/privacy-requests",
            "/me/consent-choices",
            "/messages/conversations",
            "/messages/abc",
            "/notifications/unread-count",
            "/auth/sessions",
        ] {
            assert_eq!(classify(&Method::GET, path), PortalPath::Pass, "{path}");
        }
        assert_eq!(
            classify(&Method::GET, "/me/appointment-requests"),
            PortalPath::Pass
        );
        assert_eq!(
            classify(&Method::POST, "/me/appointment-requests"),
            PortalPath::Refused
        );
        assert_eq!(
            classify(&Method::POST, "/me/appointment-requests/x/withdraw"),
            PortalPath::Refused
        );
        assert_eq!(
            classify(&Method::POST, "/me/concierge-services"),
            PortalPath::Refused
        );
        assert_eq!(
            classify(&Method::POST, "/me/documents/upload"),
            PortalPath::Refused
        );
        assert_eq!(classify(&Method::GET, "/me/export"), PortalPath::Refused);
        assert_eq!(
            classify(&Method::POST, "/documents/a/shares/b/confirm"),
            PortalPath::Refused
        );
        assert_eq!(
            classify(&Method::GET, "/me/documentsX"),
            PortalPath::Refused
        );
        assert_eq!(
            classify(&Method::GET, "/api/v1/me/documents/d1/download"),
            PortalPath::Item("document", "d1".into())
        );
        assert_eq!(
            classify(&Method::GET, "/me/documents/uploads/d2/download"),
            PortalPath::Item("document", "d2".into())
        );
        assert_eq!(
            classify(&Method::POST, "/me/documents/d3/translation-requests"),
            PortalPath::Item("document", "d3".into())
        );
        assert_eq!(
            classify(&Method::GET, "/me/invoices/i1/credit-notes/c1/pdf"),
            PortalPath::Item("invoice", "i1".into())
        );
        assert_eq!(
            classify(&Method::POST, "/me/recommendations/r1/decision"),
            PortalPath::Item("recommendation", "r1".into())
        );
        assert_eq!(
            classify(&Method::POST, "/me/concierge-services/s1/cancel"),
            PortalPath::Item("concierge_service", "s1".into())
        );
    }

    #[test]
    fn a_closed_gate_keeps_only_the_listed_items() {
        let open = PortalGate::open();
        assert!(open.allows("document", "x"));
        let id = Uuid::new_v4();
        let gate = PortalGate {
            closed: true,
            kept: [("invoice".to_string(), id.to_string())]
                .into_iter()
                .collect(),
        };
        assert!(gate.allows_id("invoice", id));
        assert!(gate.allows("invoice", &id.to_string().to_ascii_uppercase()));
        assert!(!gate.allows_id("document", id));
        assert!(gate.keeps_any("invoice"));
        assert!(!gate.keeps_any("chat"));
    }

    #[test]
    fn hidden_clinical_sections_are_emptied() {
        let mut view = json!({
            "diagnoses": [{"id": "d"}],
            "medications": [{"id": "m"}],
            "medication_list": [{"id": "m"}],
            "vaccination": "vollständig",
            "patient": {"birth_date": "2000-01-01"},
        });
        let gate = PortalGate {
            closed: true,
            kept: [("clinical".to_string(), "diagnoses".to_string())]
                .into_iter()
                .collect(),
        };
        apply_clinical_gate(&mut view, &gate);
        assert_eq!(view["diagnoses"], json!([{"id": "d"}]));
        assert_eq!(view["medications"], json!([]));
        assert_eq!(view["medication_list"], json!([]));
        assert_eq!(view["vaccination"], Value::Null);
        assert!(view["patient"].is_object());
        let mut view = json!({"diagnoses": [1], "patient": {}});
        apply_clinical_gate(
            &mut view,
            &PortalGate {
                closed: true,
                kept: HashSet::new(),
            },
        );
        assert_eq!(view["diagnoses"], json!([]));
        assert_eq!(view["patient"], Value::Null);
    }
}
