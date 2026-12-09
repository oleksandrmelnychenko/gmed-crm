use std::str::FromStr;

use axum::{
    Json, Router,
    extract::{
        DefaultBodyLimit, Extension, Multipart, Path, Query, State, rejection::JsonRejection,
    },
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::{Datelike, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use crate::{
    audit,
    auth::middleware::AuthUser,
    file_scan::{FileScanOutcome, scan_upload_bytes},
    file_sniff::validate_upload_magic_bytes,
    money::CommercialRounding,
    routes::documents::{
        MAX_FILE_SIZE, read_document_storage_bytes, remove_document_blob, store_document_blob,
    },
    state::AppState,
};
use gmed_domain::role::Role;

fn max_money() -> Decimal {
    Decimal::new(999_999_999_999, 2)
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/concierge-expenses", get(list_expense_review_queue))
        .route(
            "/tasks/{task_id}/expense-context",
            get(get_task_expense_context),
        )
        .route(
            "/tasks/{task_id}/expenses",
            get(list_task_expenses).post(submit_task_expense),
        )
        .route(
            "/tasks/{task_id}/expenses/{expense_id}/receipt",
            get(download_task_receipt),
        )
        .route(
            "/tasks/{task_id}/expenses/{expense_id}/post",
            post(post_task_expense),
        )
        .route(
            "/tasks/{task_id}/expenses/{expense_id}/reject",
            post(reject_task_expense),
        )
        .route(
            "/tasks/{task_id}/expenses/{expense_id}/reverse",
            post(reverse_task_expense),
        )
        .route(
            "/concierge-services/{service_id}/expense-context",
            get(get_expense_context),
        )
        .route(
            "/concierge-services/{service_id}/expenses",
            get(list_expenses).post(submit_expense),
        )
        .route(
            "/concierge-services/{service_id}/expenses/{expense_id}/receipt",
            get(download_receipt),
        )
        .route(
            "/concierge-services/{service_id}/expenses/{expense_id}/post",
            post(post_expense),
        )
        .route(
            "/concierge-services/{service_id}/expenses/{expense_id}/reject",
            post(reject_expense),
        )
        .route(
            "/concierge-services/{service_id}/expenses/{expense_id}/reverse",
            post(reverse_expense),
        )
        .layer(DefaultBodyLimit::max(MAX_FILE_SIZE + 1024 * 1024))
}

#[derive(Clone)]
struct ServiceContext {
    patient_id: Uuid,
    assigned_concierge_id: Option<Uuid>,
    provider_id: Option<Uuid>,
    currency: String,
    task_id: Option<Uuid>,
}

#[derive(Clone)]
struct TaskContext {
    patient_id: Option<Uuid>,
    assigned_to: Uuid,
    assigned_by: Uuid,
    provider_id: Option<Uuid>,
    currency: String,
    title: String,
}

#[derive(Clone, Copy)]
enum ExpenseScope {
    Service(Uuid),
    Task(Uuid),
}

impl ExpenseScope {
    fn service_id(self) -> Option<Uuid> {
        match self {
            Self::Service(id) => Some(id),
            Self::Task(_) => None,
        }
    }

    fn task_id(self) -> Option<Uuid> {
        match self {
            Self::Service(_) => None,
            Self::Task(id) => Some(id),
        }
    }
}

#[derive(Clone)]
struct FinancialContext {
    patient_id: Option<Uuid>,
    provider_id: Option<Uuid>,
    currency: String,
    assigned_to: Option<Uuid>,
    assigned_by: Option<Uuid>,
    task_id: Option<Uuid>,
}

#[derive(Default)]
struct ExpenseMultipart {
    request_id: Option<Uuid>,
    order_id: Option<Uuid>,
    order_leistung_id: Option<Uuid>,
    vendor: Option<String>,
    expense_date: Option<NaiveDate>,
    amount_net: Option<Decimal>,
    amount_vat: Option<Decimal>,
    amount_gross: Option<Decimal>,
    currency: Option<String>,
    paid_by: Option<String>,
    service_delivered: Option<bool>,
    document_missing: Option<bool>,
    note: Option<String>,
    file_data: Option<Vec<u8>>,
    file_name: Option<String>,
    declared_mime: Option<String>,
}

struct PreparedReceipt {
    data: Vec<u8>,
    file_name: String,
    mime_type: String,
    sha256: String,
}

#[derive(Deserialize)]
struct PostExpenseRequest {
    request_id: Uuid,
    order_id: Option<Uuid>,
    order_leistung_id: Option<Uuid>,
    financial_account_id: Option<Uuid>,
    paid_on: Option<NaiveDate>,
    payment_method: Option<String>,
    payment_reference: Option<String>,
}

#[derive(Deserialize)]
struct RejectExpenseRequest {
    request_id: Uuid,
    reason: String,
}

#[derive(Deserialize)]
struct ReverseExpenseRequest {
    request_id: Uuid,
    reason: String,
    reversed_on: NaiveDate,
}

#[derive(Deserialize)]
struct ExpenseReviewQueueQuery {
    page: Option<i64>,
    page_size: Option<i64>,
}

struct LockedExpense {
    id: Uuid,
    patient_id: Uuid,
    submitted_order_id: Option<Uuid>,
    submitted_order_leistung_id: Option<Uuid>,
    receipt_document_id: Option<Uuid>,
    vendor_name: String,
    expense_date: NaiveDate,
    amount_net: Decimal,
    amount_vat: Decimal,
    amount_gross: Decimal,
    currency: String,
    paid_by: String,
    service_delivered: bool,
    note: Option<String>,
}

#[derive(Clone, Copy)]
struct NotificationDelivery {
    notification_id: Uuid,
    user_id: Uuid,
}

/// Notification bodies carry the receipt facts as JSON; the staff UI words
/// them in its language (the stored titles are English fallbacks).
fn expense_notification_body(vendor: &str, amount_gross: Decimal, currency: &str) -> String {
    serde_json::json!({
        "vendor": vendor,
        "amount_gross": amount_gross.round_cents().to_string(),
        "currency": currency,
    })
    .to_string()
}

fn expense_reason_notification_body(reason: &str) -> String {
    serde_json::json!({ "reason": reason }).to_string()
}

async fn insert_finance_review_notifications(
    transaction: &mut Transaction<'_, Postgres>,
    expense_id: Uuid,
    actor_user_id: Uuid,
    vendor: &str,
    amount_gross: Decimal,
    currency: &str,
) -> Result<Vec<NotificationDelivery>, sqlx::Error> {
    let rows = sqlx::query(
        r#"INSERT INTO user_notifications (
               user_id, kind, title, body, entity_type, entity_id
           )
           SELECT finance_user.id,
                  'concierge_expense_submitted',
                  'Concierge expense requires review',
                  $3,
                  'concierge_expense',
                  $1
           FROM users finance_user
           WHERE finance_user.is_active = true
             AND finance_user.role IN ('ceo', 'billing')
             AND finance_user.id <> $2
           RETURNING id, user_id"#,
    )
    .bind(expense_id)
    .bind(actor_user_id)
    .bind(expense_notification_body(vendor, amount_gross, currency))
    .fetch_all(&mut **transaction)
    .await?;

    Ok(rows
        .into_iter()
        .filter_map(|row| {
            Some(NotificationDelivery {
                notification_id: row.try_get("id").ok()?,
                user_id: row.try_get("user_id").ok()?,
            })
        })
        .collect())
}

async fn insert_concierge_decision_notifications(
    transaction: &mut Transaction<'_, Postgres>,
    expense_id: Uuid,
    service_id: Uuid,
    actor_user_id: Uuid,
    kind: &str,
    title: &str,
    body: &str,
) -> Result<Vec<NotificationDelivery>, sqlx::Error> {
    let rows = sqlx::query(
        r#"INSERT INTO user_notifications (
               user_id, kind, title, body, entity_type, entity_id
           )
           SELECT DISTINCT target_user.id, $4, $5, $6, 'concierge_expense', $1
           FROM concierge_expense_submissions submission
           JOIN concierge_services service
             ON service.id = submission.concierge_service_id
           JOIN users target_user
             ON target_user.id IN (submission.submitted_by, service.assigned_concierge_id)
           WHERE submission.id = $1
             AND submission.concierge_service_id = $2
             AND target_user.id <> $3
             AND target_user.is_active = true
             AND target_user.role = 'concierge'
           RETURNING id, user_id"#,
    )
    .bind(expense_id)
    .bind(service_id)
    .bind(actor_user_id)
    .bind(kind)
    .bind(title)
    .bind(body)
    .fetch_all(&mut **transaction)
    .await?;

    Ok(rows
        .into_iter()
        .filter_map(|row| {
            Some(NotificationDelivery {
                notification_id: row.try_get("id").ok()?,
                user_id: row.try_get("user_id").ok()?,
            })
        })
        .collect())
}

async fn insert_task_decision_notifications(
    transaction: &mut Transaction<'_, Postgres>,
    expense_id: Uuid,
    task_id: Uuid,
    actor_user_id: Uuid,
    kind: &str,
    title: &str,
    body: &str,
) -> Result<Vec<NotificationDelivery>, sqlx::Error> {
    let rows = sqlx::query(
        r#"INSERT INTO user_notifications (
               user_id, kind, title, body, entity_type, entity_id
           )
           SELECT DISTINCT target_user.id, $4, $5, $6, 'concierge_expense', $1
           FROM concierge_expense_submissions submission
           JOIN tasks task ON task.id = submission.task_id
           JOIN users target_user
             ON target_user.id IN (submission.submitted_by, task.assigned_to, task.assigned_by)
           WHERE submission.id = $1
             AND submission.task_id = $2
             AND target_user.id <> $3
             AND target_user.is_active = true
           RETURNING id, user_id"#,
    )
    .bind(expense_id)
    .bind(task_id)
    .bind(actor_user_id)
    .bind(kind)
    .bind(title)
    .bind(body)
    .fetch_all(&mut **transaction)
    .await?;

    Ok(rows
        .into_iter()
        .filter_map(|row| {
            Some(NotificationDelivery {
                notification_id: row.try_get("id").ok()?,
                user_id: row.try_get("user_id").ok()?,
            })
        })
        .collect())
}

#[allow(clippy::too_many_arguments)]
async fn insert_decision_notifications_for_scope(
    transaction: &mut Transaction<'_, Postgres>,
    scope: ExpenseScope,
    expense_id: Uuid,
    actor_user_id: Uuid,
    kind: &str,
    title: &str,
    body: &str,
) -> Result<Vec<NotificationDelivery>, sqlx::Error> {
    match scope {
        ExpenseScope::Service(service_id) => {
            insert_concierge_decision_notifications(
                transaction,
                expense_id,
                service_id,
                actor_user_id,
                kind,
                title,
                body,
            )
            .await
        }
        ExpenseScope::Task(task_id) => {
            insert_task_decision_notifications(
                transaction,
                expense_id,
                task_id,
                actor_user_id,
                kind,
                title,
                body,
            )
            .await
        }
    }
}

async fn publish_notification_deliveries(
    state: &AppState,
    deliveries: Vec<NotificationDelivery>,
    entity_id: Uuid,
) {
    for delivery in deliveries {
        crate::realtime::publish_notification_event(
            state,
            delivery.user_id,
            "notification.created",
            Some(delivery.notification_id),
            json!({
                "entity_type": "concierge_expense",
                "entity_id": entity_id,
            }),
        )
        .await;
    }
}

fn err(status: StatusCode, message: &str) -> Response {
    (
        status,
        Json(json!({
            "error": status.canonical_reason().unwrap_or("error"),
            "message": message,
        })),
    )
        .into_response()
}

fn hash_json(value: &Value) -> String {
    let mut hasher = Sha256::new();
    hasher.update(value.to_string().as_bytes());
    hex::encode(hasher.finalize())
}

fn hash_bytes(value: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(value);
    hex::encode(hasher.finalize())
}

fn clean_text(value: Option<String>, max: usize) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .map(|value| value.chars().take(max).collect())
}

fn parse_money(value: &str, field: &'static str) -> Result<Decimal, Response> {
    let parsed = Decimal::from_str(value.trim()).map_err(|_| {
        err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{field} must be a decimal amount"),
        )
    })?;
    if parsed.scale() > 2 || parsed < Decimal::ZERO || parsed > max_money() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{field} must be a non-negative amount with at most two decimals"),
        ));
    }
    Ok(parsed.round_cents())
}

fn validate_amounts(net: Decimal, vat: Decimal, gross: Decimal) -> Result<(), Response> {
    let Some(sum) = net.checked_add(vat) else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Amounts are out of range",
        ));
    };
    if gross <= Decimal::ZERO || sum != gross {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "amount_net plus amount_vat must equal amount_gross",
        ));
    }
    Ok(())
}

fn normalize_currency(value: &str) -> Result<String, Response> {
    let currency = value.trim().to_ascii_uppercase();
    if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "currency must be an ISO 4217 three-letter code",
        ));
    }
    Ok(currency)
}

fn normalize_payment_method(value: Option<&str>) -> Result<String, Response> {
    let value = value.unwrap_or("other").trim().to_ascii_lowercase();
    if !matches!(value.as_str(), "bank_transfer" | "cash" | "card" | "other") {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "payment_method must be bank_transfer, cash, card, or other",
        ));
    }
    Ok(value)
}

async fn load_service_context(
    state: &AppState,
    service_id: Uuid,
) -> Result<ServiceContext, Response> {
    match sqlx::query(
        r#"SELECT COALESCE(task.patient_id, service.patient_id) AS patient_id,
                  service.assigned_concierge_id,
                  COALESCE(task.provider_id, service.provider_id) AS provider_id,
                  UPPER(COALESCE(task.currency, service.currency)) AS currency,
                  task.id AS task_id
           FROM concierge_services service
           LEFT JOIN LATERAL (
               SELECT candidate.id, candidate.patient_id, candidate.provider_id,
                      candidate.currency
               FROM tasks candidate
               WHERE candidate.concierge_service_id = service.id
                 AND candidate.deleted_at IS NULL
               ORDER BY (candidate.task_scope = 'concierge_operational') DESC,
                        candidate.created_at, candidate.id
               LIMIT 1
           ) task ON true
           WHERE service.id = $1"#,
    )
    .bind(service_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => Ok(ServiceContext {
            patient_id: row.try_get("patient_id").map_err(|_| {
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to decode service",
                )
            })?,
            assigned_concierge_id: row.try_get("assigned_concierge_id").unwrap_or_default(),
            provider_id: row.try_get("provider_id").unwrap_or_default(),
            currency: row
                .try_get("currency")
                .unwrap_or_else(|_| "EUR".to_string()),
            task_id: row.try_get("task_id").unwrap_or_default(),
        }),
        Ok(None) => Err(err(StatusCode::NOT_FOUND, "Concierge service not found")),
        Err(error) => {
            tracing::error!(error = %error, service_id = %service_id, "load concierge expense service context");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load service",
            ))
        }
    }
}

async fn lock_service_context(
    transaction: &mut Transaction<'_, Postgres>,
    service_id: Uuid,
) -> Result<ServiceContext, Response> {
    match sqlx::query(
        r#"SELECT COALESCE(task.patient_id, service.patient_id) AS patient_id,
                  service.assigned_concierge_id,
                  COALESCE(task.provider_id, service.provider_id) AS provider_id,
                  UPPER(COALESCE(task.currency, service.currency)) AS currency,
                  task.id AS task_id
           FROM concierge_services service
           LEFT JOIN LATERAL (
               SELECT candidate.id, candidate.patient_id, candidate.provider_id,
                      candidate.currency
               FROM tasks candidate
               WHERE candidate.concierge_service_id = service.id
                 AND candidate.deleted_at IS NULL
               ORDER BY (candidate.task_scope = 'concierge_operational') DESC,
                        candidate.created_at, candidate.id
               LIMIT 1
           ) task ON true
           WHERE service.id = $1
           FOR UPDATE OF service"#,
    )
    .bind(service_id)
    .fetch_optional(&mut **transaction)
    .await
    {
        Ok(Some(row)) => Ok(ServiceContext {
            patient_id: row.try_get("patient_id").map_err(|_| {
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to decode service",
                )
            })?,
            assigned_concierge_id: row.try_get("assigned_concierge_id").unwrap_or_default(),
            provider_id: row.try_get("provider_id").unwrap_or_default(),
            currency: row
                .try_get("currency")
                .unwrap_or_else(|_| "EUR".to_string()),
            task_id: row.try_get("task_id").unwrap_or_default(),
        }),
        Ok(None) => Err(err(StatusCode::NOT_FOUND, "Concierge service not found")),
        Err(error) => {
            tracing::error!(error = %error, service_id = %service_id, "lock concierge expense service context");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load service",
            ))
        }
    }
}

async fn load_task_context(state: &AppState, task_id: Uuid) -> Result<TaskContext, Response> {
    match sqlx::query(
        r#"SELECT patient_id, assigned_to, assigned_by, provider_id,
                  UPPER(currency) AS currency, title
           FROM tasks
           WHERE id = $1 AND deleted_at IS NULL"#,
    )
    .bind(task_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => Ok(TaskContext {
            patient_id: row.try_get("patient_id").unwrap_or_default(),
            assigned_to: row
                .try_get("assigned_to")
                .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to decode task"))?,
            assigned_by: row
                .try_get("assigned_by")
                .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to decode task"))?,
            provider_id: row.try_get("provider_id").unwrap_or_default(),
            currency: row
                .try_get("currency")
                .unwrap_or_else(|_| "EUR".to_string()),
            title: row.try_get("title").unwrap_or_default(),
        }),
        Ok(None) => Err(err(StatusCode::NOT_FOUND, "Task not found")),
        Err(error) => {
            tracing::error!(error = %error, task_id = %task_id, "load task expense context");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load task",
            ))
        }
    }
}

async fn lock_task_context(
    transaction: &mut Transaction<'_, Postgres>,
    task_id: Uuid,
) -> Result<TaskContext, Response> {
    match sqlx::query(
        r#"SELECT patient_id, assigned_to, assigned_by, provider_id,
                  UPPER(currency) AS currency, title
           FROM tasks
           WHERE id = $1 AND deleted_at IS NULL
           FOR UPDATE"#,
    )
    .bind(task_id)
    .fetch_optional(&mut **transaction)
    .await
    {
        Ok(Some(row)) => Ok(TaskContext {
            patient_id: row.try_get("patient_id").unwrap_or_default(),
            assigned_to: row
                .try_get("assigned_to")
                .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to decode task"))?,
            assigned_by: row
                .try_get("assigned_by")
                .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to decode task"))?,
            provider_id: row.try_get("provider_id").unwrap_or_default(),
            currency: row
                .try_get("currency")
                .unwrap_or_else(|_| "EUR".to_string()),
            title: row.try_get("title").unwrap_or_default(),
        }),
        Ok(None) => Err(err(StatusCode::NOT_FOUND, "Task not found")),
        Err(error) => {
            tracing::error!(error = %error, task_id = %task_id, "lock task expense context");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load task",
            ))
        }
    }
}

impl From<ServiceContext> for FinancialContext {
    fn from(value: ServiceContext) -> Self {
        Self {
            patient_id: Some(value.patient_id),
            provider_id: value.provider_id,
            currency: value.currency,
            assigned_to: value.assigned_concierge_id,
            assigned_by: None,
            task_id: value.task_id,
        }
    }
}

impl From<TaskContext> for FinancialContext {
    fn from(value: TaskContext) -> Self {
        Self {
            patient_id: value.patient_id,
            provider_id: value.provider_id,
            currency: value.currency,
            assigned_to: Some(value.assigned_to),
            assigned_by: Some(value.assigned_by),
            task_id: None,
        }
    }
}

async fn load_financial_context(
    state: &AppState,
    scope: ExpenseScope,
) -> Result<FinancialContext, Response> {
    match scope {
        ExpenseScope::Service(id) => load_service_context(state, id).await.map(Into::into),
        ExpenseScope::Task(id) => load_task_context(state, id).await.map(|value| {
            let mut context: FinancialContext = value.into();
            context.task_id = Some(id);
            context
        }),
    }
}

async fn lock_financial_context(
    transaction: &mut Transaction<'_, Postgres>,
    scope: ExpenseScope,
) -> Result<FinancialContext, Response> {
    match scope {
        ExpenseScope::Service(id) => {
            let service = lock_service_context(transaction, id).await?;
            let Some(task_id) = service.task_id else {
                return Ok(service.into());
            };
            let task = lock_task_context(transaction, task_id).await?;
            Ok(FinancialContext {
                patient_id: task.patient_id.or(Some(service.patient_id)),
                provider_id: task.provider_id.or(service.provider_id),
                currency: task.currency,
                assigned_to: service.assigned_concierge_id,
                assigned_by: None,
                task_id: Some(task_id),
            })
        }
        ExpenseScope::Task(id) => lock_task_context(transaction, id).await.map(|value| {
            let mut context: FinancialContext = value.into();
            context.task_id = Some(id);
            context
        }),
    }
}

/// Finance readers of every expense: CEO and Billing, and the CEO Assistant
/// read-only (QA D2-07; reviewing, posting and reversing stay with
/// [`require_finance`]).
fn reads_all_expenses(auth: &AuthUser) -> bool {
    matches!(auth.role, Role::Ceo | Role::Billing | Role::CeoAssistant)
}

fn can_read_expenses(auth: &AuthUser, context: &ServiceContext) -> bool {
    reads_all_expenses(auth)
        || (auth.role == Role::Concierge && context.assigned_concierge_id == Some(auth.user_id))
}

fn can_read_task_expenses(auth: &AuthUser, context: &TaskContext) -> bool {
    reads_all_expenses(auth)
        || context.assigned_to == auth.user_id
        || context.assigned_by == auth.user_id
}

fn can_read_scope(auth: &AuthUser, scope: ExpenseScope, context: &FinancialContext) -> bool {
    match scope {
        ExpenseScope::Service(_) => {
            reads_all_expenses(auth)
                || (auth.role == Role::Concierge && context.assigned_to == Some(auth.user_id))
        }
        ExpenseScope::Task(_) => {
            reads_all_expenses(auth)
                || context.assigned_to == Some(auth.user_id)
                || context.assigned_by == Some(auth.user_id)
        }
    }
}

fn can_submit_scope(auth: &AuthUser, scope: ExpenseScope, context: &FinancialContext) -> bool {
    match scope {
        ExpenseScope::Service(_) => {
            auth.role == Role::Ceo
                || (auth.role == Role::Concierge && context.assigned_to == Some(auth.user_id))
        }
        // As before the assistant's read access (QA D2-07): finance or the
        // people of the task.
        ExpenseScope::Task(_) => {
            matches!(auth.role, Role::Ceo | Role::Billing)
                || context.assigned_to == Some(auth.user_id)
                || context.assigned_by == Some(auth.user_id)
        }
    }
}

fn require_finance(auth: &AuthUser) -> Result<(), Response> {
    if matches!(auth.role, Role::Ceo | Role::Billing) {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
    }
}

/// The review queue: finance and, read-only, the CEO Assistant.
fn require_finance_read(auth: &AuthUser) -> Result<(), Response> {
    if reads_all_expenses(auth) {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
    }
}

async fn get_expense_context(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
) -> Response {
    let context = match load_service_context(&state, service_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !can_read_expenses(&auth, &context) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    if let Err(response) =
        crate::routes::concierge_services::ensure_task_for_service(&state, service_id).await
    {
        return response;
    }
    let context = match load_service_context(&state, service_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };

    let patient = match sqlx::query(
        r#"SELECT id, patient_id, first_name, last_name
           FROM patients WHERE id = $1"#,
    )
    .bind(context.patient_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "display_name": format!(
                "{} {}",
                row.try_get::<String, _>("first_name").unwrap_or_default(),
                row.try_get::<String, _>("last_name").unwrap_or_default(),
            ).trim(),
            "pid": row.try_get::<String, _>("patient_id").unwrap_or_default(),
        }),
        Err(error) => {
            tracing::error!(error = %error, patient_id = %context.patient_id, "load concierge expense patient context");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load context");
        }
    };
    let service = match sqlx::query(
        r#"SELECT id, title, UPPER(currency) AS currency, provider_id
           FROM concierge_services WHERE id = $1"#,
    )
    .bind(service_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "title": row.try_get::<String, _>("title").unwrap_or_default(),
            "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
            "provider_id": row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default(),
        }),
        Err(error) => {
            tracing::error!(error = %error, service_id = %service_id, "load concierge expense service display context");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load context");
        }
    };

    let mut orders: Vec<Value> = Vec::new();
    if matches!(auth.role, Role::Ceo | Role::Billing) {
        let rows = match sqlx::query(
        r#"SELECT order_row.id AS order_id, order_row.order_number,
                  UPPER(order_row.currency) AS currency, order_row.status,
                  service.id AS service_id,
                  COALESCE(service.agency_service_name_snapshot, service.description) AS service_name,
                  COALESCE(service.agency_service_description_snapshot, service.description) AS service_description,
                  service.provider_id,
                  COALESCE(service.is_cost_passthrough AND service.status <> 'cancelled', false) AS is_cost_passthrough
           FROM orders order_row
           LEFT JOIN order_leistungen service
             ON service.order_id = order_row.id
            AND UPPER(service.currency) = UPPER(order_row.currency)
           WHERE order_row.patient_id = $1
             AND order_row.status <> 'cancelled'
           ORDER BY order_row.created_at DESC, service.created_at, service.id"#,
    )
        .bind(context.patient_id)
        .fetch_all(&state.db)
        .await
        {
            Ok(rows) => rows,
            Err(error) => {
                tracing::error!(error = %error, patient_id = %context.patient_id, "load concierge expense order context");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load context");
            }
        };
        for row in rows {
            let order_id = row.try_get::<Uuid, _>("order_id").unwrap_or_default();
            let order_id_text = order_id.to_string();
            if orders
                .last()
                .and_then(|value| value.get("id"))
                .and_then(Value::as_str)
                != Some(order_id_text.as_str())
            {
                orders.push(json!({
                    "id": order_id,
                    "order_number": row.try_get::<String, _>("order_number").unwrap_or_default(),
                    "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
                    "status": row.try_get::<String, _>("status").unwrap_or_default(),
                    "leistungen": [],
                }));
            }
            if let Some(order_service_id) = row
                .try_get::<Option<Uuid>, _>("service_id")
                .unwrap_or_default()
                && let Some(leistungen) = orders
                    .last_mut()
                    .and_then(|value| value.get_mut("leistungen"))
                    .and_then(Value::as_array_mut)
            {
                leistungen.push(json!({
                    "id": order_service_id,
                    "name": row.try_get::<String, _>("service_name").unwrap_or_default(),
                    "description": row.try_get::<String, _>("service_description").unwrap_or_default(),
                    "provider_id": row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default(),
                    "is_cost_passthrough": row.try_get::<bool, _>("is_cost_passthrough").unwrap_or(false),
                }));
            }
        }
    }

    let linked_order = if orders.is_empty() {
        None
    } else {
        match linked_expense_order_id(&state, Some(service_id), context.task_id).await {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, service_id = %service_id, "load service expense linked order");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load context");
            }
        }
    };

    Json(json!({
        "patient": patient,
        "service": service,
        "mapped_order": mapped_order_from(linked_order, &orders),
        "eligible_orders": orders,
    }))
    .into_response()
}

async fn get_task_expense_context(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(task_id): Path<Uuid>,
) -> Response {
    let context = match load_task_context(&state, task_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !can_read_task_expenses(&auth, &context) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }

    let patient = if let Some(patient_id) = context.patient_id {
        match sqlx::query(
            r#"SELECT id, patient_id, first_name, last_name
               FROM patients WHERE id = $1"#,
        )
        .bind(patient_id)
        .fetch_optional(&state.db)
        .await
        {
            Ok(Some(row)) => json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                "display_name": format!(
                    "{} {}",
                    row.try_get::<String, _>("first_name").unwrap_or_default(),
                    row.try_get::<String, _>("last_name").unwrap_or_default(),
                ).trim(),
                "pid": row.try_get::<String, _>("patient_id").unwrap_or_default(),
            }),
            Ok(None) => Value::Null,
            Err(error) => {
                tracing::error!(error = %error, patient_id = %patient_id, "load task expense patient context");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load context");
            }
        }
    } else {
        Value::Null
    };

    let mut orders: Vec<Value> = Vec::new();
    if matches!(auth.role, Role::Ceo | Role::Billing)
        && let Some(patient_id) = context.patient_id
    {
        let rows = match sqlx::query(
            r#"SELECT order_row.id AS order_id, order_row.order_number,
                      UPPER(order_row.currency) AS currency, order_row.status,
                      service.id AS service_id,
                      COALESCE(service.agency_service_name_snapshot, service.description) AS service_name,
                      COALESCE(service.agency_service_description_snapshot, service.description) AS service_description,
                      service.provider_id,
                      COALESCE(service.is_cost_passthrough AND service.status <> 'cancelled', false) AS is_cost_passthrough
               FROM orders order_row
               LEFT JOIN order_leistungen service
                 ON service.order_id = order_row.id
                AND UPPER(service.currency) = UPPER(order_row.currency)
               WHERE order_row.patient_id = $1
                 AND order_row.status <> 'cancelled'
               ORDER BY order_row.created_at DESC, service.created_at, service.id"#,
        )
        .bind(patient_id)
        .fetch_all(&state.db)
        .await
        {
            Ok(rows) => rows,
            Err(error) => {
                tracing::error!(error = %error, patient_id = %patient_id, "load task expense order context");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load context");
            }
        };
        for row in rows {
            let order_id = row.try_get::<Uuid, _>("order_id").unwrap_or_default();
            let order_id_text = order_id.to_string();
            if orders
                .last()
                .and_then(|value| value.get("id"))
                .and_then(Value::as_str)
                != Some(order_id_text.as_str())
            {
                orders.push(json!({
                    "id": order_id,
                    "order_number": row.try_get::<String, _>("order_number").unwrap_or_default(),
                    "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
                    "status": row.try_get::<String, _>("status").unwrap_or_default(),
                    "leistungen": [],
                }));
            }
            if let Some(order_service_id) = row
                .try_get::<Option<Uuid>, _>("service_id")
                .unwrap_or_default()
                && let Some(leistungen) = orders
                    .last_mut()
                    .and_then(|value| value.get_mut("leistungen"))
                    .and_then(Value::as_array_mut)
            {
                leistungen.push(json!({
                    "id": order_service_id,
                    "name": row.try_get::<String, _>("service_name").unwrap_or_default(),
                    "description": row.try_get::<String, _>("service_description").unwrap_or_default(),
                    "provider_id": row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default(),
                    "is_cost_passthrough": row.try_get::<bool, _>("is_cost_passthrough").unwrap_or(false),
                }));
            }
        }
    }

    let linked_order = if orders.is_empty() {
        None
    } else {
        match linked_expense_order_id(&state, None, Some(task_id)).await {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, task_id = %task_id, "load task expense linked order");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load context");
            }
        }
    };

    Json(json!({
        "patient": patient,
        "task": {
            "id": task_id,
            "title": context.title,
            "currency": context.currency,
            "provider_id": context.provider_id,
            "assigned_to": context.assigned_to,
            "assigned_by": context.assigned_by,
        },
        "service": Value::Null,
        "mapped_order": mapped_order_from(linked_order, &orders),
        "eligible_orders": orders,
    }))
    .into_response()
}

/// The order a Concierge service is linked to: directly, through its
/// appointment, or (for a task without a service link) the task's own
/// order. The review dialog proposes it so the re-billed revenue lands in
/// the order economics (QA 2026-11-12 C-1).
async fn linked_expense_order_id(
    state: &AppState,
    service_id: Option<Uuid>,
    task_id: Option<Uuid>,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar::<_, Option<Uuid>>(
        r#"SELECT COALESCE(
                      service.order_id,
                      service_appointment.order_id,
                      task.order_id,
                      task_appointment.order_id
                  )
           FROM (SELECT $1::uuid AS service_id, $2::uuid AS task_id) requested
           LEFT JOIN tasks task
             ON task.id = requested.task_id AND task.deleted_at IS NULL
           LEFT JOIN concierge_services service
             ON service.id = COALESCE(requested.service_id, task.concierge_service_id)
           LEFT JOIN appointments service_appointment
             ON service_appointment.id = service.appointment_id
           LEFT JOIN appointments task_appointment
             ON task_appointment.id = task.appointment_id"#,
    )
    .bind(service_id)
    .bind(task_id)
    .fetch_one(&state.db)
    .await
}

/// The linked order as the dialog lists it, only when it is one of the
/// eligible orders (same patient, not cancelled).
fn mapped_order_from(linked_order: Option<Uuid>, orders: &[Value]) -> Value {
    let Some(linked_order) = linked_order else {
        return Value::Null;
    };
    let linked_text = linked_order.to_string();
    orders
        .iter()
        .find(|order| order.get("id").and_then(Value::as_str) == Some(linked_text.as_str()))
        .cloned()
        .unwrap_or(Value::Null)
}

async fn parse_expense_multipart(mut multipart: Multipart) -> Result<ExpenseMultipart, Response> {
    let mut input = ExpenseMultipart::default();
    loop {
        let field = match multipart.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            Err(error) => {
                tracing::warn!(error = %error, "read concierge expense multipart field");
                return Err(err(error.status(), "Invalid multipart request"));
            }
        };
        let name = field.name().unwrap_or_default().to_string();
        if name == "file" {
            if input.file_data.is_some() {
                return Err(err(
                    StatusCode::BAD_REQUEST,
                    "Only one receipt file is allowed",
                ));
            }
            input.file_name = field.file_name().map(ToOwned::to_owned);
            input.declared_mime = field.content_type().map(ToOwned::to_owned);
            let bytes = field.bytes().await.map_err(|error| {
                tracing::warn!(error = %error, "read concierge receipt file");
                crate::file_sniff::upload_read_failure(&error, MAX_FILE_SIZE)
            })?;
            if bytes.len() > MAX_FILE_SIZE {
                return Err(crate::file_sniff::upload_too_large(MAX_FILE_SIZE));
            }
            input.file_data = Some(bytes.to_vec());
            continue;
        }

        let value = field.text().await.map_err(|error| {
            err(
                error.status(),
                &format!("Failed to read multipart field {name}"),
            )
        })?;
        match name.as_str() {
            "request_id" => {
                input.request_id = Some(Uuid::parse_str(value.trim()).map_err(|_| {
                    err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "request_id must be a UUID",
                    )
                })?)
            }
            "order_id" if !value.trim().is_empty() => {
                input.order_id = Some(Uuid::parse_str(value.trim()).map_err(|_| {
                    err(StatusCode::UNPROCESSABLE_ENTITY, "order_id must be a UUID")
                })?)
            }
            "order_leistung_id" if !value.trim().is_empty() => {
                input.order_leistung_id = Some(Uuid::parse_str(value.trim()).map_err(|_| {
                    err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "order_leistung_id must be a UUID",
                    )
                })?)
            }
            "vendor" => input.vendor = clean_text(Some(value), 200),
            "expense_date" => {
                input.expense_date = Some(
                    NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d").map_err(|_| {
                        err(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            "expense_date must be YYYY-MM-DD",
                        )
                    })?,
                )
            }
            "amount_net" => input.amount_net = Some(parse_money(&value, "amount_net")?),
            "amount_vat" => input.amount_vat = Some(parse_money(&value, "amount_vat")?),
            "amount_gross" => input.amount_gross = Some(parse_money(&value, "amount_gross")?),
            "currency" => input.currency = Some(normalize_currency(&value)?),
            "paid_by" => input.paid_by = Some(value.trim().to_ascii_lowercase()),
            "service_delivered" => {
                input.service_delivered = Some(match value.trim().to_ascii_lowercase().as_str() {
                    "true" | "1" | "yes" => true,
                    "false" | "0" | "no" => false,
                    _ => {
                        return Err(err(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            "service_delivered must be true or false",
                        ));
                    }
                })
            }
            "document_missing" => {
                input.document_missing = Some(match value.trim().to_ascii_lowercase().as_str() {
                    "true" | "1" | "yes" => true,
                    "false" | "0" | "no" => false,
                    _ => {
                        return Err(err(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            "document_missing must be true or false",
                        ));
                    }
                })
            }
            "note" => input.note = clean_text(Some(value), 2000),
            _ => {}
        }
    }
    Ok(input)
}

async fn submit_expense(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
    multipart: Multipart,
) -> Response {
    submit_expense_for_scope(state, auth, ExpenseScope::Service(service_id), multipart).await
}

async fn submit_task_expense(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(task_id): Path<Uuid>,
    multipart: Multipart,
) -> Response {
    submit_expense_for_scope(state, auth, ExpenseScope::Task(task_id), multipart).await
}

async fn submit_expense_for_scope(
    state: AppState,
    auth: AuthUser,
    scope: ExpenseScope,
    multipart: Multipart,
) -> Response {
    let initial_context = match load_financial_context(&state, scope).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !can_submit_scope(&auth, scope, &initial_context) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    if let ExpenseScope::Service(service_id) = scope
        && let Err(response) =
            crate::routes::concierge_services::ensure_task_for_service(&state, service_id).await
    {
        return response;
    }
    let mut input = match parse_expense_multipart(multipart).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let request_id = match input.request_id {
        Some(value) => value,
        None => return err(StatusCode::UNPROCESSABLE_ENTITY, "request_id is required"),
    };
    if input.order_leistung_id.is_some() && input.order_id.is_none() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "order_leistung_id requires order_id",
        );
    }
    let vendor = match input.vendor.take() {
        Some(value) => value,
        None => return err(StatusCode::UNPROCESSABLE_ENTITY, "vendor is required"),
    };
    let expense_date = match input.expense_date {
        Some(value) if value <= crate::app_time::today() => value,
        Some(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "expense_date cannot be in the future",
            );
        }
        None => return err(StatusCode::UNPROCESSABLE_ENTITY, "expense_date is required"),
    };
    let amount_net = match input.amount_net {
        Some(value) => value,
        None => return err(StatusCode::UNPROCESSABLE_ENTITY, "amount_net is required"),
    };
    let amount_vat = match input.amount_vat {
        Some(value) => value,
        None => return err(StatusCode::UNPROCESSABLE_ENTITY, "amount_vat is required"),
    };
    let amount_gross = match input.amount_gross {
        Some(value) => value,
        None => return err(StatusCode::UNPROCESSABLE_ENTITY, "amount_gross is required"),
    };
    if let Err(response) = validate_amounts(amount_net, amount_vat, amount_gross) {
        return response;
    }
    let currency = match input.currency.take() {
        Some(value) => value,
        None => return err(StatusCode::UNPROCESSABLE_ENTITY, "currency is required"),
    };
    let paid_by = match input.paid_by.take() {
        Some(value) if matches!(value.as_str(), "patient" | "agency" | "unpaid") => value,
        _ => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "paid_by must be patient, agency, or unpaid",
            );
        }
    };
    let service_delivered = match input.service_delivered {
        Some(value) => value,
        None => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "service_delivered is required",
            );
        }
    };
    let document_missing = input.document_missing.unwrap_or(false);
    let receipt = match (document_missing, input.file_data.take()) {
        (true, Some(data)) if !data.is_empty() => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "A receipt file cannot be supplied when document_missing is true",
            );
        }
        (true, _) => None,
        (false, Some(data)) if !data.is_empty() => {
            let file_name = input
                .file_name
                .take()
                .unwrap_or_else(|| "receipt".to_string());
            let declared_mime = input
                .declared_mime
                .take()
                .unwrap_or_else(|| "application/octet-stream".to_string());
            let mime_type = match validate_upload_magic_bytes(
                Some(file_name.as_str()),
                Some(declared_mime.as_str()),
                &data,
            ) {
                Ok(Some(value)) => value,
                Ok(None) => {
                    return super::contracts::coded_err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "receipt_file_type_not_allowed",
                        "Receipt must be a PDF, JPEG, PNG, or WEBP file",
                    );
                }
                Err(message) => return crate::file_sniff::upload_refusal(message),
            };
            if !matches!(
                mime_type.as_str(),
                "application/pdf" | "image/jpeg" | "image/png" | "image/webp"
            ) {
                return super::contracts::coded_err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "receipt_file_type_not_allowed",
                    "Receipt must be a PDF, JPEG, PNG, or WEBP file",
                );
            }
            match scan_upload_bytes(Some(file_name.as_str()), &data).await {
                Ok(FileScanOutcome::Clean) => {}
                Ok(FileScanOutcome::Skipped) => {
                    tracing::warn!(
                        size_bytes = data.len(),
                        "virus scanner unavailable; concierge receipt scan skipped"
                    );
                }
                Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, &message),
            }
            let sha256 = hash_bytes(&data);
            Some(PreparedReceipt {
                data,
                file_name,
                mime_type,
                sha256,
            })
        }
        (false, _) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "receipt file is required unless document_missing is true",
            );
        }
    };
    let receipt_sha256 = receipt.as_ref().map(|value| value.sha256.as_str());
    let payload_value = json!({
        "concierge_service_id": scope.service_id(),
        "task_id": scope.task_id(),
        "order_id": input.order_id,
        "order_leistung_id": input.order_leistung_id,
        "vendor": vendor,
        "expense_date": expense_date,
        "amount_net": amount_net.to_string(),
        "amount_vat": amount_vat.to_string(),
        "amount_gross": amount_gross.to_string(),
        "currency": currency,
        "paid_by": paid_by,
        "service_delivered": service_delivered,
        "note": input.note,
        "document_missing": document_missing,
        "receipt_sha256": receipt_sha256,
        "mime_type": receipt.as_ref().map(|value| value.mime_type.as_str()),
        "original_filename": receipt.as_ref().map(|value| value.file_name.as_str()),
    });
    let payload_hash = hash_json(&payload_value);

    let mut transaction = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "begin concierge expense submission");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to submit expense",
            );
        }
    };
    let context = match lock_financial_context(&mut transaction, scope).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !can_submit_scope(&auth, scope, &context) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let patient_id = match context.patient_id {
        Some(value) => value,
        None => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Task must have a patient before expenses can be submitted",
            );
        }
    };
    let task_id = match context.task_id {
        Some(value) => value,
        None => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Concierge service must be linked to a task before expenses can be submitted",
            );
        }
    };
    if context.currency != currency {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Expense currency must match the task or Concierge service",
        );
    }

    let existing_result = sqlx::query(
        r#"SELECT id, payload_hash
           FROM concierge_expense_submissions
           WHERE task_id = $1 AND request_id = $2
           FOR UPDATE"#,
    )
    .bind(task_id)
    .bind(request_id)
    .fetch_optional(&mut *transaction)
    .await;
    let existing = match existing_result {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "load expense submission replay");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to submit expense",
            );
        }
    };
    if let Some(row) = existing {
        let expense_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
        let same_payload =
            row.try_get::<String, _>("payload_hash").unwrap_or_default() == payload_hash;
        drop(transaction);
        if !same_payload {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used with different data",
            );
        }
        return expense_mutation_response_for_scope(
            &state,
            &auth,
            scope,
            expense_id,
            true,
            StatusCode::OK,
        )
        .await;
    }

    if let Some(receipt_sha256) = receipt_sha256 {
        let duplicate_result = sqlx::query_scalar::<_, Uuid>(
            r#"SELECT id FROM concierge_expense_submissions
               WHERE task_id = $1 AND receipt_sha256 = $2
               FOR UPDATE"#,
        )
        .bind(task_id)
        .bind(receipt_sha256)
        .fetch_optional(&mut *transaction)
        .await;
        let duplicate_receipt = match duplicate_result {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, "check duplicate expense receipt");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to submit expense",
                );
            }
        };
        if duplicate_receipt.is_some() {
            // A code the dialog translates (release QA 2026-11-13, F-B2).
            return (
                StatusCode::CONFLICT,
                Json(json!({
                    "error": "concierge_expense_duplicate_receipt",
                    "message": "This receipt was already submitted for this task or Concierge service",
                })),
            )
                .into_response();
        }
    }

    // A receipt for an order's concierge work (e.g. the automatic tasks of an
    // appointment) belongs to that order unless the concierge chose another.
    if input.order_id.is_none() {
        input.order_id = match sqlx::query_scalar::<_, Uuid>(
            r#"SELECT linked_order.id
               FROM tasks task
               LEFT JOIN appointments appointment ON appointment.id = task.appointment_id
               LEFT JOIN concierge_services service ON service.id = task.concierge_service_id
               LEFT JOIN appointments service_appointment
                 ON service_appointment.id = service.appointment_id
               JOIN orders linked_order
                 ON linked_order.id = COALESCE(
                     task.order_id, appointment.order_id, service.order_id, service_appointment.order_id
                 )
               WHERE task.id = $1
                 AND linked_order.patient_id = $2
                 AND UPPER(linked_order.currency) = $3
                 AND linked_order.status <> 'cancelled'"#,
        )
        .bind(task_id)
        .bind(patient_id)
        .bind(&currency)
        .fetch_optional(&mut *transaction)
        .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, task_id = %task_id, "derive concierge expense order");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to submit expense",
                );
            }
        };
    }
    if let Some(order_id) = input.order_id {
        let order = match sqlx::query(
            r#"SELECT patient_id, UPPER(currency) AS currency, status
               FROM orders WHERE id = $1 FOR UPDATE"#,
        )
        .bind(order_id)
        .fetch_optional(&mut *transaction)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => return err(StatusCode::UNPROCESSABLE_ENTITY, "Order not found"),
            Err(error) => {
                tracing::error!(error = %error, order_id = %order_id, "validate concierge expense order");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to submit expense",
                );
            }
        };
        if order.try_get::<Uuid, _>("patient_id").ok() != Some(patient_id)
            || order.try_get::<String, _>("currency").unwrap_or_default() != currency
            || order.try_get::<String, _>("status").unwrap_or_default() == "cancelled"
        {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Order must be active, use the same patient, and match the currency",
            );
        }
    }
    if let Some(order_leistung_id) = input.order_leistung_id {
        let valid = match sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS(
                   SELECT 1 FROM order_leistungen
                   WHERE id = $1 AND order_id = $2 AND UPPER(currency) = $3
                     AND status <> 'cancelled'
               )"#,
        )
        .bind(order_leistung_id)
        .bind(input.order_id)
        .bind(&currency)
        .fetch_one(&mut *transaction)
        .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, order_leistung_id = %order_leistung_id, "validate concierge expense order service");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to submit expense",
                );
            }
        };
        if !valid {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Order service must belong to the selected order and currency",
            );
        }
    }

    let expense_id = Uuid::new_v4();
    let mut stored_blob_key: Option<String> = None;
    let document_id = if let Some(receipt) = receipt.as_ref() {
        let (file_size, storage_key, original_filename) =
            match store_document_blob(&receipt.data, receipt.file_name.as_str()).await {
                Ok(value) => value,
                Err(response) => return response,
            };
        stored_blob_key = Some(storage_key.clone());
        let document_id = Uuid::new_v4();
        let document_insert = sqlx::query(
            r#"INSERT INTO documents (
                   id, patient_id, order_id, auto_name, original_filename,
                   art, category, status, visibility, is_medical, mime_type, file_size,
                   storage_key, klinik, ursprung, notes,
                   document_direction, document_variant, access_category,
                   document_date, source_person, source_institution,
                   addressee_institution, financial_status,
                   version_root_document_id, version_number, uploaded_by
               ) VALUES (
                   $1, $2, $3, $4, $5,
                   'receipt', 'payment', 'active', 'internal', false, $6, $7,
                   $8, $9, 'concierge_expense_receipt', $10,
                   'incoming', 'original', 'financial',
                   $11, $12, $9,
                   'GMED', 'open',
                   $1, 1, $13
               )"#,
        )
        .bind(document_id)
        .bind(patient_id)
        .bind(input.order_id)
        // Stored document titles are German like the printed documents (QA T7-13).
        .bind(format!("Beleg - {vendor}"))
        .bind(&original_filename)
        .bind(&receipt.mime_type)
        .bind(file_size)
        .bind(&storage_key)
        .bind(&vendor)
        .bind(input.note.as_deref())
        .bind(expense_date)
        .bind(match scope {
            ExpenseScope::Service(service_id) => format!("Concierge service {service_id}"),
            ExpenseScope::Task(task_id) => format!("Task {task_id}"),
        })
        .bind(auth.user_id)
        .execute(&mut *transaction)
        .await;
        if let Err(error) = document_insert {
            tracing::error!(error = %error, "insert expense receipt document");
            remove_document_blob(&storage_key).await;
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to save receipt");
        }
        Some(document_id)
    } else {
        None
    };

    let expense_insert = sqlx::query(
        r#"INSERT INTO concierge_expense_submissions (
               id, concierge_service_id, task_id, request_id, patient_id, order_id,
               order_leistung_id, receipt_document_id, vendor_name, expense_date,
               amount_net, amount_vat, amount_gross, currency, paid_by,
               service_delivered, note, payload_hash, receipt_sha256,
               submitted_by
           ) VALUES (
               $1, $2, $3, $4, $5, $6,
               $7, $8, $9, $10,
               $11, $12, $13, $14, $15,
               $16, $17, $18, $19,
               $20
           )"#,
    )
    .bind(expense_id)
    .bind(scope.service_id())
    .bind(task_id)
    .bind(request_id)
    .bind(patient_id)
    .bind(input.order_id)
    .bind(input.order_leistung_id)
    .bind(document_id)
    .bind(&vendor)
    .bind(expense_date)
    .bind(amount_net)
    .bind(amount_vat)
    .bind(amount_gross)
    .bind(&currency)
    .bind(&paid_by)
    .bind(service_delivered)
    .bind(input.note.as_deref())
    .bind(&payload_hash)
    .bind(receipt_sha256)
    .bind(auth.user_id)
    .execute(&mut *transaction)
    .await;
    if let Err(error) = expense_insert {
        tracing::warn!(error = %error, "insert expense submission rejected");
        if let Some(storage_key) = stored_blob_key.as_deref() {
            remove_document_blob(storage_key).await;
        }
        return err(StatusCode::CONFLICT, "Expense submission was rejected");
    }
    let notification_deliveries = match insert_finance_review_notifications(
        &mut transaction,
        expense_id,
        auth.user_id,
        &vendor,
        amount_gross,
        &currency,
    )
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, expense_id = %expense_id, "create Concierge expense review notifications");
            if let Some(storage_key) = stored_blob_key.as_deref() {
                remove_document_blob(storage_key).await;
            }
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to notify financial review",
            );
        }
    };
    if let Err(error) = audit::write_in_transaction(
        &mut transaction,
        &audit::domain_event(
            "submit_concierge_expense_receipt",
            Some(auth.user_id),
            "concierge_expense",
            Some(expense_id),
            json!({
                "concierge_service_id": scope.service_id(),
                "task_id": task_id,
                "patient_id": patient_id,
                "order_id": input.order_id,
                "receipt_document_id": document_id,
                "document_missing": document_missing,
                "amount_gross": amount_gross.to_string(),
                "currency": currency,
                "paid_by": paid_by,
                "status": "pending_review",
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %error, expense_id = %expense_id, "audit concierge expense submission");
        if let Some(storage_key) = stored_blob_key.as_deref() {
            remove_document_blob(storage_key).await;
        }
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to submit expense",
        );
    }
    if let Err(error) = transaction.commit().await {
        tracing::error!(error = %error, expense_id = %expense_id, "commit concierge expense submission");
        if let Some(storage_key) = stored_blob_key.as_deref() {
            remove_document_blob(storage_key).await;
        }
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to submit expense",
        );
    }
    match scope {
        ExpenseScope::Service(service_id) => {
            crate::realtime::publish_concierge_service_event(
                &state,
                Some(auth.user_id),
                "concierge_expense.submitted",
                service_id,
                json!({ "expense_id": expense_id, "status": "pending_review" }),
            )
            .await;
        }
        ExpenseScope::Task(task_id) => {
            crate::realtime::publish_task_event(
                &state,
                Some(auth.user_id),
                "task.expense_submitted",
                task_id,
                json!({ "expense_id": expense_id, "status": "pending_review" }),
            )
            .await;
        }
    }
    publish_notification_deliveries(&state, notification_deliveries, expense_id).await;

    expense_mutation_response_for_scope(
        &state,
        &auth,
        scope,
        expense_id,
        false,
        StatusCode::CREATED,
    )
    .await
}

fn decimal_string(row: &sqlx::postgres::PgRow, column: &str) -> String {
    row.try_get::<Decimal, _>(column)
        .unwrap_or(Decimal::ZERO)
        .round_cents()
        .to_string()
}

async fn load_expense_item_for_scope(
    state: &AppState,
    scope: ExpenseScope,
    expense_id: Uuid,
) -> Result<Option<Value>, Response> {
    let row = match sqlx::query(
        r#"SELECT submission.id, submission.concierge_service_id, submission.task_id,
                  submission.patient_id, submission.order_id AS submitted_order_id,
                  submission.order_leistung_id AS submitted_order_leistung_id,
                  submission.vendor_name, submission.expense_date,
                  submission.amount_net, submission.amount_vat,
                  submission.amount_gross, submission.currency,
                  submission.paid_by, submission.service_delivered,
                  submission.note, submission.submitted_by,
                  submission.created_at,
                  submitter.name AS submitter_name,
                  document.id AS document_id, document.original_filename,
                  document.mime_type, document.file_size,
                  initial.id AS initial_review_id,
                  initial.action AS initial_action,
                  initial.reason AS initial_reason,
                  initial.external_invoice_id,
                  initial.provider_payment_transaction_id,
                  initial.decided_by AS initial_decided_by,
                  initial.created_at AS initial_decided_at,
                  initial_actor.name AS initial_actor_name,
                  reversal.id AS reversal_id,
                  reversal.reason AS reversal_reason,
                  reversal.decided_by AS reversal_decided_by,
                  reversal.created_at AS reversal_decided_at,
                  reversal_actor.name AS reversal_actor_name,
                  external.status AS external_status,
                  external.paid_by AS external_paid_by,
                  external.service_delivered AS external_service_delivered,
                  external.source_document_id AS external_source_document_id,
                  external.order_id AS posted_order_id,
                  external.order_leistung_id AS posted_order_leistung_id,
                  receivable.patient_receivable_gross,
                  external.provider_liability_gross,
                  settlement.company_paid_gross,
                  settlement.remaining_provider_liability_gross,
                  settlement.settlement_status,
                  order_row.order_number,
                  COALESCE(service.agency_service_name_snapshot, service.description)
                      AS order_leistung_name,
                  CASE WHEN external.id IS NOT NULL
                       THEN COALESCE(receivable.order_service_billed, false)
                       ELSE COALESCE(service.status <> 'cancelled', false)
                  END AS order_service_billed
           FROM concierge_expense_submissions submission
           JOIN users submitter ON submitter.id = submission.submitted_by
           LEFT JOIN documents document ON document.id = submission.receipt_document_id
           LEFT JOIN concierge_expense_review_events initial
             ON initial.expense_id = submission.id
            AND initial.action IN ('posted', 'rejected')
           LEFT JOIN users initial_actor ON initial_actor.id = initial.decided_by
           LEFT JOIN concierge_expense_review_events reversal
             ON reversal.reverses_event_id = initial.id
            AND reversal.action = 'reversed'
           LEFT JOIN users reversal_actor ON reversal_actor.id = reversal.decided_by
           LEFT JOIN external_invoices external ON external.id = initial.external_invoice_id
           LEFT JOIN external_invoice_provider_settlement_balances settlement
             ON settlement.external_invoice_id = external.id
           LEFT JOIN external_invoice_receivable_balances receivable
             ON receivable.external_invoice_id = external.id
           LEFT JOIN orders order_row
             ON order_row.id = COALESCE(external.order_id, submission.order_id)
           LEFT JOIN order_leistungen service
             ON service.id = COALESCE(external.order_leistung_id, submission.order_leistung_id)
           WHERE submission.id = $3
             AND (($1::uuid IS NOT NULL AND submission.concierge_service_id = $1)
               OR ($2::uuid IS NOT NULL AND submission.task_id = $2))"#,
    )
    .bind(scope.service_id())
    .bind(scope.task_id())
    .bind(expense_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, expense_id = %expense_id, "load concierge expense item");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load expense",
            ));
        }
    };
    let Some(row) = row else {
        return Ok(None);
    };

    let initial_action = row
        .try_get::<Option<String>, _>("initial_action")
        .unwrap_or_default();
    let reversed = row
        .try_get::<Option<Uuid>, _>("reversal_id")
        .unwrap_or_default()
        .is_some();
    let status = if reversed {
        "reversed"
    } else {
        initial_action.as_deref().unwrap_or("pending_review")
    };
    let amount_gross = row
        .try_get::<Decimal, _>("amount_gross")
        .unwrap_or(Decimal::ZERO);
    let paid_by = row
        .try_get::<String, _>("paid_by")
        .unwrap_or_else(|_| "unpaid".to_string());
    let service_delivered = row.try_get::<bool, _>("service_delivered").unwrap_or(false);
    let posted = status == "posted";
    // The patient's share of an agency-paid or not yet paid receipt is the
    // whole amount; for a not yet paid one it is booked once the service is
    // delivered, which the flag below tells the reviewer. A receipt of an
    // order service billed to the patient is GMED's cost of that service.
    let order_service_billed = row
        .try_get::<bool, _>("order_service_billed")
        .unwrap_or(false);
    let intended_receivable =
        if (paid_by == "agency" || paid_by == "unpaid") && !order_service_billed {
            amount_gross
        } else {
            Decimal::ZERO
        };
    let receivable_after_delivery =
        paid_by == "unpaid" && !service_delivered && !order_service_billed;
    let intended_company_paid = if paid_by == "agency" {
        amount_gross
    } else {
        Decimal::ZERO
    };
    let intended_liability = if paid_by == "unpaid" {
        amount_gross
    } else {
        Decimal::ZERO
    };
    let patient_receivable = if posted {
        row.try_get::<Option<Decimal>, _>("patient_receivable_gross")
            .unwrap_or_default()
            .unwrap_or(Decimal::ZERO)
    } else {
        Decimal::ZERO
    };
    let provider_liability = if posted {
        row.try_get::<Option<Decimal>, _>("remaining_provider_liability_gross")
            .unwrap_or_default()
            .or_else(|| {
                row.try_get::<Option<Decimal>, _>("provider_liability_gross")
                    .unwrap_or_default()
            })
            .unwrap_or(Decimal::ZERO)
    } else {
        Decimal::ZERO
    };
    let company_paid = if posted {
        row.try_get::<Option<Decimal>, _>("company_paid_gross")
            .unwrap_or_default()
            .unwrap_or(Decimal::ZERO)
    } else {
        Decimal::ZERO
    };

    let mut history = Vec::new();
    history.push(json!({
        "action": "submitted",
        "actor": {
            "id": row.try_get::<Uuid, _>("submitted_by").unwrap_or_default(),
            "display_name": row.try_get::<String, _>("submitter_name").unwrap_or_default(),
        },
        "reason": Value::Null,
        "created_at": row.try_get::<chrono::DateTime<Utc>, _>("created_at").ok(),
    }));
    if let Some(action) = initial_action.as_deref() {
        history.push(json!({
            "action": action,
            "actor": {
                "id": row.try_get::<Option<Uuid>, _>("initial_decided_by").unwrap_or_default(),
                "display_name": row.try_get::<Option<String>, _>("initial_actor_name").unwrap_or_default(),
            },
            "reason": row.try_get::<Option<String>, _>("initial_reason").unwrap_or_default(),
            "created_at": row.try_get::<Option<chrono::DateTime<Utc>>, _>("initial_decided_at").unwrap_or_default(),
        }));
    }
    if reversed {
        history.push(json!({
            "action": "reversed",
            "actor": {
                "id": row.try_get::<Option<Uuid>, _>("reversal_decided_by").unwrap_or_default(),
                "display_name": row.try_get::<Option<String>, _>("reversal_actor_name").unwrap_or_default(),
            },
            "reason": row.try_get::<Option<String>, _>("reversal_reason").unwrap_or_default(),
            "created_at": row.try_get::<Option<chrono::DateTime<Utc>>, _>("reversal_decided_at").unwrap_or_default(),
        }));
    }

    let receipt = row
        .try_get::<Option<Uuid>, _>("document_id")
        .unwrap_or_default()
        .map(|document_id| json!({
            "document_id": document_id,
            "original_filename": row.try_get::<Option<String>, _>("original_filename").unwrap_or_default(),
            "mime_type": row.try_get::<Option<String>, _>("mime_type").unwrap_or_default(),
            "file_size": row.try_get::<Option<i64>, _>("file_size").unwrap_or_default(),
            "download_url": match scope {
                ExpenseScope::Service(service_id) => format!("/api/v1/concierge-services/{service_id}/expenses/{expense_id}/receipt"),
                ExpenseScope::Task(task_id) => format!("/api/v1/tasks/{task_id}/expenses/{expense_id}/receipt"),
            },
        }));

    Ok(Some(json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
        "concierge_service_id": row.try_get::<Option<Uuid>, _>("concierge_service_id").unwrap_or_default(),
        "task_id": row.try_get::<Option<Uuid>, _>("task_id").unwrap_or_default(),
        "patient_id": row.try_get::<Uuid, _>("patient_id").unwrap_or_default(),
        "order_id": row.try_get::<Option<Uuid>, _>("posted_order_id").unwrap_or_default()
            .or_else(|| row.try_get::<Option<Uuid>, _>("submitted_order_id").unwrap_or_default()),
        "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
        "order_leistung_id": row.try_get::<Option<Uuid>, _>("posted_order_leistung_id").unwrap_or_default()
            .or_else(|| row.try_get::<Option<Uuid>, _>("submitted_order_leistung_id").unwrap_or_default()),
        "order_leistung_name": row.try_get::<Option<String>, _>("order_leistung_name").unwrap_or_default(),
        "vendor": row.try_get::<String, _>("vendor_name").unwrap_or_default(),
        "expense_date": row.try_get::<NaiveDate, _>("expense_date").ok(),
        "amount_net": decimal_string(&row, "amount_net"),
        "amount_vat": decimal_string(&row, "amount_vat"),
        "amount_gross": amount_gross.round_cents().to_string(),
        "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
        "paid_by": paid_by,
        "service_delivered": service_delivered,
        "note": row.try_get::<Option<String>, _>("note").unwrap_or_default(),
        "status": status,
        "submitted_by": {
            "id": row.try_get::<Uuid, _>("submitted_by").unwrap_or_default(),
            "display_name": row.try_get::<String, _>("submitter_name").unwrap_or_default(),
        },
        "submitted_at": row.try_get::<chrono::DateTime<Utc>, _>("created_at").ok(),
        "document_missing": receipt.is_none(),
        "receipt": receipt,
        "external_invoice": row.try_get::<Option<Uuid>, _>("external_invoice_id").unwrap_or_default().map(|id| json!({
            "id": id,
            "source_document_id": row.try_get::<Option<Uuid>, _>("external_source_document_id").unwrap_or_default(),
            "status": row.try_get::<Option<String>, _>("external_status").unwrap_or_default(),
            "paid_by": row.try_get::<Option<String>, _>("external_paid_by").unwrap_or_default(),
            "service_delivered": row.try_get::<Option<bool>, _>("external_service_delivered").unwrap_or_default(),
            "provider_payment_transaction_id": row.try_get::<Option<Uuid>, _>("provider_payment_transaction_id").unwrap_or_default(),
            "settlement_status": row.try_get::<Option<String>, _>("settlement_status").unwrap_or_default(),
        })),
        "balance_consequence": {
            "posting_pending": status == "pending_review",
            "patient_receivable_gross": patient_receivable.round_cents().to_string(),
            "company_paid_gross": company_paid.round_cents().to_string(),
            "provider_liability_gross": provider_liability.round_cents().to_string(),
            "intended_patient_receivable_gross": intended_receivable.round_cents().to_string(),
            "patient_receivable_after_delivery": receivable_after_delivery,
            "order_service_billed": order_service_billed,
            "intended_company_paid_gross": intended_company_paid.round_cents().to_string(),
            "intended_provider_liability_gross": intended_liability.round_cents().to_string(),
        },
        "history": history,
    })))
}

async fn expense_mutation_response_for_scope(
    state: &AppState,
    auth: &AuthUser,
    scope: ExpenseScope,
    expense_id: Uuid,
    idempotent_replay: bool,
    status: StatusCode,
) -> Response {
    let context = match load_financial_context(state, scope).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !can_read_scope(auth, scope, &context) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    match load_expense_item_for_scope(state, scope, expense_id).await {
        Ok(Some(item)) => (
            status,
            Json(json!({
                "item": item,
                "idempotent_replay": idempotent_replay,
            })),
        )
            .into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "Expense not found"),
        Err(response) => response,
    }
}

async fn list_expense_review_queue(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ExpenseReviewQueueQuery>,
) -> Response {
    if let Err(response) = require_finance_read(&auth) {
        return response;
    }

    let page = query.page.unwrap_or(1);
    let page_size = query.page_size.unwrap_or(100);
    if page < 1 || !(1..=100).contains(&page_size) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "page must be at least 1 and page_size must be between 1 and 100",
        );
    }
    let offset = page.saturating_sub(1).saturating_mul(page_size);

    let total =
        match sqlx::query_scalar::<_, i64>("SELECT count(*) FROM concierge_expense_submissions")
            .fetch_one(&state.db)
            .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, "count Concierge expense review queue");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load expense review queue",
                );
            }
        };

    let rows = match sqlx::query(
        r#"SELECT submission.id AS expense_id,
                  submission.concierge_service_id,
                  submission.task_id,
                  submission.patient_id,
                  trim(concat_ws(' ', patient.first_name, patient.last_name)) AS patient_name,
                  patient.patient_id AS patient_pid,
                  COALESCE(task.title, service.title) AS title,
                  COALESCE(task.status, service.status) AS service_status,
                  UPPER(submission.currency) AS service_currency,
                  COALESCE(task.provider_id, service.provider_id) AS provider_id,
                  provider.name AS provider_name
           FROM concierge_expense_submissions submission
           JOIN tasks task ON task.id = submission.task_id
           LEFT JOIN concierge_services service ON service.id = submission.concierge_service_id
           JOIN patients patient ON patient.id = submission.patient_id
           LEFT JOIN providers provider
             ON provider.id = COALESCE(task.provider_id, service.provider_id)
           LEFT JOIN LATERAL (
               SELECT event.id, event.action
               FROM concierge_expense_review_events event
               WHERE event.expense_id = submission.id
                 AND event.action IN ('posted', 'rejected')
               ORDER BY event.created_at DESC, event.id DESC
               LIMIT 1
           ) initial ON true
           LEFT JOIN LATERAL (
               SELECT event.id
               FROM concierge_expense_review_events event
               WHERE event.reverses_event_id = initial.id
                 AND event.action = 'reversed'
               ORDER BY event.created_at DESC, event.id DESC
               LIMIT 1
           ) reversal ON true
           ORDER BY CASE
                        WHEN reversal.id IS NOT NULL THEN 3
                        WHEN initial.action = 'posted' THEN 1
                        WHEN initial.action = 'rejected' THEN 2
                        ELSE 0
                    END,
                    submission.created_at DESC,
                    submission.id DESC
           LIMIT $1 OFFSET $2"#,
    )
    .bind(page_size)
    .bind(offset)
    .fetch_all(&state.db)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, page, page_size, "load Concierge expense review queue page");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load expense review queue",
            );
        }
    };

    let loaded_count = rows.len() as i64;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let expense_id = row.try_get::<Uuid, _>("expense_id").unwrap_or_default();
        let service_id = row
            .try_get::<Option<Uuid>, _>("concierge_service_id")
            .unwrap_or_default();
        let task_id = row.try_get::<Uuid, _>("task_id").unwrap_or_default();
        let service = json!({
            "id": service_id,
            "task_id": task_id,
            "patient_id": row.try_get::<Uuid, _>("patient_id").unwrap_or_default(),
            "patient_name": row.try_get::<String, _>("patient_name").unwrap_or_default(),
            "patient_pid": row.try_get::<String, _>("patient_pid").unwrap_or_default(),
            "title": row.try_get::<String, _>("title").unwrap_or_default(),
            "status": row.try_get::<String, _>("service_status").unwrap_or_default(),
            "currency": row.try_get::<String, _>("service_currency").unwrap_or_else(|_| "EUR".to_string()),
            "provider_id": row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default(),
            "provider_name": row.try_get::<Option<String>, _>("provider_name").unwrap_or_default(),
        });
        match load_expense_item_for_scope(&state, ExpenseScope::Task(task_id), expense_id).await {
            Ok(Some(mut item)) => {
                if let Some(object) = item.as_object_mut() {
                    object.insert("service".to_string(), service);
                }
                items.push(item);
            }
            Ok(None) => {}
            Err(response) => return response,
        }
    }

    Json(json!({
        "items": items,
        "page": page,
        "page_size": page_size,
        "total": total,
        "has_more": offset.saturating_add(loaded_count) < total,
    }))
    .into_response()
}

async fn list_expenses(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(service_id): Path<Uuid>,
) -> Response {
    let context = match load_service_context(&state, service_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !can_read_expenses(&auth, &context) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    // Receipts sent from the service's task carry only the task: the normal
    // flow is service → «Открыть задачу» → «Добавить расход» (QA 2026-11-13,
    // F-B3). They belong to the service as well.
    let ids = match sqlx::query_as::<_, (Uuid, Option<Uuid>, Option<Uuid>)>(
        r#"SELECT submission.id, submission.concierge_service_id, submission.task_id
           FROM concierge_expense_submissions submission
           WHERE submission.concierge_service_id = $1
              OR submission.task_id IN (
                  SELECT task.id FROM tasks task
                  WHERE task.concierge_service_id = $1 AND task.deleted_at IS NULL
              )
           ORDER BY submission.created_at DESC, submission.id DESC"#,
    )
    .bind(service_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, service_id = %service_id, "list concierge expense ids");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to list expenses");
        }
    };
    let mut items = Vec::with_capacity(ids.len());
    for (expense_id, expense_service_id, expense_task_id) in ids {
        let scope = match (expense_service_id, expense_task_id) {
            (Some(id), _) if id == service_id => ExpenseScope::Service(service_id),
            (_, Some(task_id)) => ExpenseScope::Task(task_id),
            _ => continue,
        };
        match load_expense_item_for_scope(&state, scope, expense_id).await {
            Ok(Some(item)) => items.push(item),
            Ok(None) => {}
            Err(response) => return response,
        }
    }
    Json(json!({ "items": items })).into_response()
}

async fn list_task_expenses(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(task_id): Path<Uuid>,
) -> Response {
    let context = match load_task_context(&state, task_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !can_read_task_expenses(&auth, &context) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let ids = match sqlx::query_scalar::<_, Uuid>(
        r#"SELECT id FROM concierge_expense_submissions
           WHERE task_id = $1
           ORDER BY created_at DESC, id DESC"#,
    )
    .bind(task_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, task_id = %task_id, "list task expense ids");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to list expenses");
        }
    };
    let mut items = Vec::with_capacity(ids.len());
    for expense_id in ids {
        match load_expense_item_for_scope(&state, ExpenseScope::Task(task_id), expense_id).await {
            Ok(Some(item)) => items.push(item),
            Ok(None) => {}
            Err(response) => return response,
        }
    }
    Json(json!({ "items": items })).into_response()
}

async fn download_receipt(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((service_id, expense_id)): Path<(Uuid, Uuid)>,
) -> Response {
    download_receipt_for_scope(state, auth, ExpenseScope::Service(service_id), expense_id).await
}

async fn download_task_receipt(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((task_id, expense_id)): Path<(Uuid, Uuid)>,
) -> Response {
    download_receipt_for_scope(state, auth, ExpenseScope::Task(task_id), expense_id).await
}

async fn download_receipt_for_scope(
    state: AppState,
    auth: AuthUser,
    scope: ExpenseScope,
    expense_id: Uuid,
) -> Response {
    let context = match load_financial_context(&state, scope).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if !can_read_scope(&auth, scope, &context) {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let row = match sqlx::query(
        r#"SELECT document.id, document.storage_key, document.mime_type,
                  document.original_filename, document.auto_name
           FROM concierge_expense_submissions submission
           JOIN documents document ON document.id = submission.receipt_document_id
           WHERE submission.id = $3
             AND (($1::uuid IS NOT NULL AND submission.concierge_service_id = $1)
               OR ($2::uuid IS NOT NULL AND submission.task_id = $2))"#,
    )
    .bind(scope.service_id())
    .bind(scope.task_id())
    .bind(expense_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Receipt not found"),
        Err(error) => {
            tracing::error!(error = %error, expense_id = %expense_id, "load concierge receipt");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load receipt");
        }
    };
    let document_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
    let storage_key = row
        .try_get::<Option<String>, _>("storage_key")
        .unwrap_or_default();
    let Some(storage_key) = storage_key else {
        return err(StatusCode::NOT_FOUND, "Receipt file is not stored");
    };
    let mime_type = row
        .try_get::<Option<String>, _>("mime_type")
        .unwrap_or_default()
        .unwrap_or_else(|| "application/octet-stream".to_string());
    let auto_name = row
        .try_get::<String, _>("auto_name")
        .unwrap_or_else(|_| "receipt".to_string());
    let filename = row
        .try_get::<Option<String>, _>("original_filename")
        .unwrap_or_default()
        .unwrap_or_else(|| auto_name.clone());
    let data = match read_document_storage_bytes(
        document_id,
        storage_key.as_str(),
        Some(mime_type.as_str()),
        Some(filename.as_str()),
        Some(auto_name.as_str()),
    )
    .await
    {
        Ok(value) => value,
        Err(_) => {
            return super::contracts::coded_err(
                StatusCode::NOT_FOUND,
                "document_file_missing",
                "Receipt file not found on disk",
            );
        }
    };
    let disposition = crate::content_disposition::attachment(&filename);
    (
        [
            (header::CONTENT_TYPE, mime_type),
            (header::CONTENT_DISPOSITION, disposition),
            (header::CACHE_CONTROL, "private, no-store".to_string()),
        ],
        data,
    )
        .into_response()
}

async fn lock_expense_for_scope(
    transaction: &mut Transaction<'_, Postgres>,
    scope: ExpenseScope,
    expense_id: Uuid,
) -> Result<LockedExpense, Response> {
    match sqlx::query(
        r#"SELECT id, patient_id, order_id, order_leistung_id, receipt_document_id,
                  vendor_name, expense_date, amount_net, amount_vat, amount_gross,
                  currency, paid_by, service_delivered, note
           FROM concierge_expense_submissions
           WHERE id = $3
             AND (($1::uuid IS NOT NULL AND concierge_service_id = $1)
               OR ($2::uuid IS NOT NULL AND task_id = $2))
           FOR UPDATE"#,
    )
    .bind(scope.service_id())
    .bind(scope.task_id())
    .bind(expense_id)
    .fetch_optional(&mut **transaction)
    .await
    {
        Ok(Some(row)) => Ok(LockedExpense {
            id: row
                .try_get("id")
                .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"))?,
            patient_id: row
                .try_get("patient_id")
                .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"))?,
            submitted_order_id: row.try_get("order_id").unwrap_or_default(),
            submitted_order_leistung_id: row.try_get("order_leistung_id").unwrap_or_default(),
            receipt_document_id: row.try_get("receipt_document_id").unwrap_or_default(),
            vendor_name: row.try_get("vendor_name").unwrap_or_default(),
            expense_date: row
                .try_get("expense_date")
                .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"))?,
            amount_net: row
                .try_get("amount_net")
                .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"))?,
            amount_vat: row
                .try_get("amount_vat")
                .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"))?,
            amount_gross: row
                .try_get("amount_gross")
                .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"))?,
            currency: row
                .try_get("currency")
                .unwrap_or_else(|_| "EUR".to_string()),
            paid_by: row
                .try_get("paid_by")
                .unwrap_or_else(|_| "unpaid".to_string()),
            service_delivered: row.try_get("service_delivered").unwrap_or(false),
            note: row.try_get("note").unwrap_or_default(),
        }),
        Ok(None) => Err(err(StatusCode::NOT_FOUND, "Expense not found")),
        Err(error) => {
            tracing::error!(error = %error, expense_id = %expense_id, "lock concierge expense");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load expense",
            ))
        }
    }
}

async fn review_request_replay(
    transaction: &mut Transaction<'_, Postgres>,
    expense_id: Uuid,
    request_id: Uuid,
    expected_action: &str,
    payload_hash: &str,
) -> Result<Option<bool>, Response> {
    let row = sqlx::query(
        r#"SELECT action, payload_hash
           FROM concierge_expense_review_events
           WHERE expense_id = $1 AND request_id = $2
           FOR UPDATE"#,
    )
    .bind(expense_id)
    .bind(request_id)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, expense_id = %expense_id, "load concierge expense review replay");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to review expense")
    })?;
    let Some(row) = row else {
        return Ok(None);
    };
    let same = row.try_get::<String, _>("action").unwrap_or_default() == expected_action
        && row.try_get::<String, _>("payload_hash").unwrap_or_default() == payload_hash;
    Ok(Some(same))
}

async fn has_initial_review(
    transaction: &mut Transaction<'_, Postgres>,
    expense_id: Uuid,
) -> Result<bool, Response> {
    sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1 FROM concierge_expense_review_events
               WHERE expense_id = $1 AND action IN ('posted', 'rejected')
           )"#,
    )
    .bind(expense_id)
    .fetch_one(&mut **transaction)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, expense_id = %expense_id, "check concierge expense initial review");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to review expense")
    })
}

/// Formats a yearly sequential external invoice number for a posted Concierge
/// receipt expense (`CON-YYYY-NNNN`, e.g. `CON-2026-0001`).
fn concierge_external_invoice_number_on(posted_on: NaiveDate, seq: i64) -> String {
    format!("CON-{:04}-{seq:04}", posted_on.year())
}

/// Allocates the next gapless yearly sequential Concierge external invoice
/// number (`CON-YYYY-NNNN`) inside the posting transaction. The per-year
/// counter row stays locked until the transaction ends, so a rolled-back post
/// does not leave a gap and each calendar year starts at `0001`.
async fn next_concierge_external_invoice_number(
    transaction: &mut Transaction<'_, Postgres>,
    posted_on: NaiveDate,
) -> Result<String, sqlx::Error> {
    let year = posted_on.year();
    let seq: i64 = sqlx::query_scalar(
        r#"INSERT INTO concierge_expense_invoice_number_counters (year, last_value)
           VALUES ($1, 1)
           ON CONFLICT (year) DO UPDATE
               SET last_value = concierge_expense_invoice_number_counters.last_value + 1
           RETURNING last_value"#,
    )
    .bind(year)
    .fetch_one(&mut **transaction)
    .await?;
    Ok(concierge_external_invoice_number_on(posted_on, seq))
}

async fn post_expense(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((service_id, expense_id)): Path<(Uuid, Uuid)>,
    body: Result<Json<PostExpenseRequest>, JsonRejection>,
) -> Response {
    post_expense_for_scope(
        state,
        auth,
        ExpenseScope::Service(service_id),
        expense_id,
        body,
    )
    .await
}

async fn post_task_expense(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((task_id, expense_id)): Path<(Uuid, Uuid)>,
    body: Result<Json<PostExpenseRequest>, JsonRejection>,
) -> Response {
    post_expense_for_scope(state, auth, ExpenseScope::Task(task_id), expense_id, body).await
}

async fn post_expense_for_scope(
    state: AppState,
    auth: AuthUser,
    scope: ExpenseScope,
    expense_id: Uuid,
    body: Result<Json<PostExpenseRequest>, JsonRejection>,
) -> Response {
    if let Err(response) = require_finance(&auth) {
        return response;
    }
    let body = match crate::routes::company_financial_accounts::read_body(body) {
        Ok(body) => body,
        Err(rejection) => return rejection,
    };
    let payment_method = match normalize_payment_method(body.payment_method.as_deref()) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let payment_reference = clean_text(body.payment_reference.clone(), 500);
    let payload_hash = hash_json(&json!({
        "action": "posted",
        "order_id": body.order_id,
        "order_leistung_id": body.order_leistung_id,
        "financial_account_id": body.financial_account_id,
        "paid_on": body.paid_on,
        "payment_method": payment_method,
        "payment_reference": payment_reference,
    }));
    let mut transaction = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "begin concierge expense post");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to post expense");
        }
    };
    let context = match lock_financial_context(&mut transaction, scope).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let expense = match lock_expense_for_scope(&mut transaction, scope, expense_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if context.patient_id != Some(expense.patient_id) || context.currency != expense.currency {
        return err(
            StatusCode::CONFLICT,
            "Task financial context changed after the expense was submitted",
        );
    }
    let agency_paid_on = if expense.paid_by == "agency" {
        match body.paid_on {
            Some(value) if value >= expense.expense_date && value <= crate::app_time::today() => {
                Some(value)
            }
            Some(_) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "paid_on must be between the expense date and today",
                );
            }
            None => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "paid_on is required for an agency-paid expense",
                );
            }
        }
    } else {
        None
    };
    match review_request_replay(
        &mut transaction,
        expense_id,
        body.request_id,
        "posted",
        &payload_hash,
    )
    .await
    {
        Ok(Some(true)) => {
            drop(transaction);
            return expense_mutation_response_for_scope(
                &state,
                &auth,
                scope,
                expense_id,
                true,
                StatusCode::OK,
            )
            .await;
        }
        Ok(Some(false)) => {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used with different data",
            );
        }
        Ok(None) => {}
        Err(response) => return response,
    }
    match has_initial_review(&mut transaction, expense_id).await {
        Ok(false) => {}
        Ok(true) => return err(StatusCode::CONFLICT, "Expense was already reviewed"),
        Err(response) => return response,
    }
    if expense
        .submitted_order_id
        .is_some_and(|value| Some(value) != body.order_id)
        || expense
            .submitted_order_leistung_id
            .is_some_and(|value| Some(value) != body.order_leistung_id)
    {
        return err(
            StatusCode::CONFLICT,
            "Finance mapping cannot replace an order mapping captured with the receipt",
        );
    }
    if let Some(order_id) = body.order_id {
        let order = match sqlx::query(
            r#"SELECT patient_id, UPPER(currency) AS currency, status,
                      EXISTS (
                          SELECT 1 FROM order_leistungen pass_through
                          WHERE pass_through.order_id = orders.id
                            AND pass_through.is_cost_passthrough
                            AND pass_through.status <> 'cancelled'
                      ) AS has_pass_through
               FROM orders WHERE id = $1 FOR UPDATE"#,
        )
        .bind(order_id)
        .fetch_optional(&mut *transaction)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => return err(StatusCode::UNPROCESSABLE_ENTITY, "Order not found"),
            Err(error) => {
                tracing::error!(error = %error, order_id = %order_id, "load finance-mapped expense order");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to post expense");
            }
        };
        if order.try_get::<Uuid, _>("patient_id").ok() != Some(expense.patient_id)
            || order.try_get::<String, _>("currency").unwrap_or_default() != expense.currency
            || order.try_get::<String, _>("status").unwrap_or_default() == "cancelled"
        {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Order must be active, belong to the same patient, and match the expense currency",
            );
        }
        // The supplier invoice of an order with pass-through lines names the
        // order service it pays, as `POST /orders/{id}/external-invoices`
        // requires (owner 2026-11-30).
        if body.order_leistung_id.is_none()
            && order
                .try_get::<bool, _>("has_pass_through")
                .unwrap_or(false)
        {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({
                    "error": crate::routes::orders::EXTERNAL_INVOICE_SERVICE_REQUIRED,
                    "code": crate::routes::orders::EXTERNAL_INVOICE_SERVICE_REQUIRED,
                    "field": "order_leistung_id",
                    "message": "Choose the order service this supplier invoice belongs to",
                })),
            )
                .into_response();
        }
    } else if body.order_leistung_id.is_some() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Order service cannot be selected without an order",
        );
    }

    let line_provider_id = if let Some(order_leistung_id) = body.order_leistung_id {
        let order_id = body
            .order_id
            .expect("order presence validated for selected order service");
        let row = match sqlx::query(
            r#"SELECT provider_id FROM order_leistungen
               WHERE id = $1 AND order_id = $2 AND UPPER(currency) = $3
                 AND status <> 'cancelled'
               FOR UPDATE"#,
        )
        .bind(order_leistung_id)
        .bind(order_id)
        .bind(&expense.currency)
        .fetch_optional(&mut *transaction)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Order service must belong to the selected order and currency",
                );
            }
            Err(error) => {
                tracing::error!(error = %error, order_leistung_id = %order_leistung_id, "load finance-mapped order service");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to post expense");
            }
        };
        row.try_get::<Option<Uuid>, _>("provider_id")
            .unwrap_or_default()
    } else {
        None
    };
    if context.provider_id.is_some()
        && line_provider_id.is_some()
        && context.provider_id != line_provider_id
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Concierge partner and order service provider must match",
        );
    }
    // The receipt names its vendor. When that is not the partner of the
    // service or task (the concierge typed another one: a taxi beside the
    // hotel booking), the supplier invoice belongs to that vendor and the
    // partner's balance stays what the partner charged (QA 2026-12-08,
    // T7-03: the hotel owed 473,80 instead of 450,00). The provider of a
    // chosen order service still decides.
    let context_provider_id = match context.provider_id {
        Some(partner_id) if line_provider_id.is_none() => {
            match sqlx::query_scalar::<_, bool>(
                r#"SELECT btrim($2) = ''
                          OR EXISTS(
                              SELECT 1 FROM providers
                              WHERE id = $1 AND lower(btrim(name)) = lower(btrim($2))
                          )"#,
            )
            .bind(partner_id)
            .bind(&expense.vendor_name)
            .fetch_one(&mut *transaction)
            .await
            {
                Ok(true) => Some(partner_id),
                Ok(false) => None,
                Err(error) => {
                    tracing::error!(error = %error, provider_id = %partner_id, "compare Concierge expense vendor with the partner");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to post expense");
                }
            }
        }
        other => other,
    };
    let provider_id = line_provider_id.or(context_provider_id);
    // An unpaid expense stays owed to a partner, so it needs one. A receipt
    // GMED already paid (a restaurant or florist that is no registered
    // partner) is posted against the vendor named on the receipt.
    if provider_id.is_none() && expense.paid_by == "unpaid" && context.provider_id.is_some() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The unpaid receipt names another vendor than the partner of this service: register that vendor as a partner first",
        );
    }
    if provider_id.is_none()
        && (expense.paid_by == "unpaid"
            || (expense.paid_by == "agency" && expense.vendor_name.trim().is_empty()))
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A non-medical partner or service provider is required before posting",
        );
    }
    if let Some(provider_id) = provider_id {
        let valid = match sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS(
                   SELECT 1 FROM providers
                   WHERE id = $1 AND provider_type = 'non_medical' AND is_active
               )"#,
        )
        .bind(provider_id)
        .fetch_one(&mut *transaction)
        .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, provider_id = %provider_id, "validate Concierge expense provider");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to post expense");
            }
        };
        if !valid {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Expense provider must be an active non-medical partner",
            );
        }
    }

    let financial_account_id = if expense.paid_by == "agency" {
        let account_id = if let Some(value) = body.financial_account_id {
            value
        } else {
            match sqlx::query_scalar::<_, Uuid>(
                r#"SELECT id FROM company_financial_accounts
                   WHERE currency = $1 AND is_default AND is_active
                   ORDER BY created_at, id LIMIT 1
                   FOR SHARE"#,
            )
            .bind(&expense.currency)
            .fetch_optional(&mut *transaction)
            .await
            {
                Ok(Some(value)) => value,
                Ok(None) => {
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "An active financial account is required for an agency-paid expense",
                    );
                }
                Err(error) => {
                    tracing::error!(error = %error, "resolve expense financial account");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to post expense");
                }
            }
        };
        // Locked for update: a cash account's balance is checked below.
        let account = match sqlx::query(
            r#"SELECT currency, opening_balance_on, is_active, account_type
               FROM company_financial_accounts WHERE id = $1 FOR UPDATE"#,
        )
        .bind(account_id)
        .fetch_optional(&mut *transaction)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Financial account not found",
                );
            }
            Err(error) => {
                tracing::error!(error = %error, "load expense financial account");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to post expense");
            }
        };
        if account.try_get::<String, _>("currency").unwrap_or_default() != expense.currency
            || !account.try_get::<bool, _>("is_active").unwrap_or(false)
            || account
                .try_get::<NaiveDate, _>("opening_balance_on")
                .is_ok_and(|date| agency_paid_on.is_some_and(|paid_on| paid_on < date))
        {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Financial account must be active, use the same currency, and cover the expense date",
            );
        }
        // A cash box never pays out more than it holds (same rule as
        // transfers and supplier payments).
        if account
            .try_get::<String, _>("account_type")
            .unwrap_or_default()
            == "cash"
        {
            let balance = match crate::routes::company_financial_accounts::account_balance(
                &mut transaction,
                account_id,
            )
            .await
            {
                Ok(value) => value,
                Err(error) => {
                    tracing::error!(error = %error, "load expense cash account balance");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to post expense");
                }
            };
            if balance - expense.amount_gross < Decimal::ZERO {
                return crate::routes::company_financial_accounts::cash_account_insufficient_balance(
                    balance,
                );
            }
        }
        Some(account_id)
    } else {
        None
    };

    let external_invoice_id = Uuid::new_v4();
    let external_invoice_number = match next_concierge_external_invoice_number(
        &mut transaction,
        crate::app_time::today(),
    )
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, expense_id = %expense_id, "assign Concierge external invoice number");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to post expense");
        }
    };
    let initial_status = match expense.paid_by.as_str() {
        "patient" => "paid",
        "agency" => "approved",
        _ if expense.service_delivered => "approved",
        _ => "received",
    };
    let initial_paid_by = if expense.paid_by == "patient" {
        "patient"
    } else {
        "unpaid"
    };
    let paid_at = if expense.paid_by == "patient" {
        Some(expense.expense_date)
    } else {
        None
    };
    if let Err(error) = sqlx::query(
        r#"INSERT INTO external_invoices (
               id, order_id, patient_id, provider_id, order_leistung_id,
               source_concierge_expense_id, source_document_id,
               external_invoice_number, invoice_date,
               amount_net, amount_vat, amount_gross, currency,
               status, paid_by, service_delivered, received_at, paid_at,
               notes, created_by, supplier_name
           ) VALUES (
               $1, $2, $3, $4, $5,
               $6, $7,
               $8, $9,
               $10, $11, $12, $13,
               $14, $15, $16, now(), $17::date + TIME '12:00',
               $18, $19, $20
           )"#,
    )
    .bind(external_invoice_id)
    .bind(body.order_id)
    .bind(expense.patient_id)
    .bind(provider_id)
    .bind(body.order_leistung_id)
    .bind(expense.id)
    .bind(expense.receipt_document_id)
    .bind(&external_invoice_number)
    .bind(expense.expense_date)
    .bind(expense.amount_net)
    .bind(expense.amount_vat)
    .bind(expense.amount_gross)
    .bind(&expense.currency)
    .bind(initial_status)
    .bind(initial_paid_by)
    .bind(expense.service_delivered)
    .bind(paid_at)
    // German like the printed documents, without the technical id (QA T7-13).
    .bind(format!(
        "Concierge-Beleg - {}{}",
        expense.vendor_name,
        expense
            .note
            .as_deref()
            .map(|value| format!(" - {value}"))
            .unwrap_or_default(),
    ))
    .bind(auth.user_id)
    // Without a partner the receipt's vendor is the invoice's supplier.
    .bind(
        provider_id
            .is_none()
            .then(|| expense.vendor_name.trim().to_string()),
    )
    .execute(&mut *transaction)
    .await
    {
        tracing::warn!(error = %error, expense_id = %expense_id, "insert canonical external invoice for Concierge expense");
        return err(StatusCode::CONFLICT, "Expense could not be posted");
    }

    let mut provider_payment_transaction_id = None;
    if expense.paid_by == "agency" {
        let account_id = financial_account_id.expect("agency financial account validated");
        let payment_id = Uuid::new_v4();
        if let Err(error) = sqlx::query(
            r#"INSERT INTO external_invoice_provider_payment_transactions (
                   id, external_invoice_id, financial_account_id, transaction_type,
                   request_id, amount_gross, currency, paid_on, payment_method,
                   reference, note, created_by
               ) VALUES (
                   $1, $2, $3, 'payment',
                   $4, $5, $6, $7, $8,
                   $9, $10, $11
               )"#,
        )
        .bind(payment_id)
        .bind(external_invoice_id)
        .bind(account_id)
        .bind(body.request_id)
        .bind(expense.amount_gross)
        .bind(&expense.currency)
        .bind(agency_paid_on.expect("agency payment date validated"))
        .bind(&payment_method)
        .bind(payment_reference.as_deref())
        .bind(Some(format!("Concierge expense {}", expense.id)))
        .bind(auth.user_id)
        .execute(&mut *transaction)
        .await
        {
            tracing::warn!(error = %error, expense_id = %expense_id, "insert Concierge provider payment");
            return err(StatusCode::CONFLICT, "Provider payment was rejected");
        }
        if let Err(error) = sqlx::query(
            r#"INSERT INTO accounting_entries (
                   entry_kind, direction, category, source_external_invoice_id,
                   source_external_provider_payment_transaction_id,
                   order_id, patient_id, entry_date, description,
                   amount_net, amount_vat, amount_gross, currency, metadata,
                   created_by, financial_account_id
               ) VALUES (
                   'external_invoice_payment', 'expense', 'provider_expense', $1,
                   $2, $3, $4, $5, $6,
                   $7, $8, $9, $10, $11,
                   $12, $13
               )"#,
        )
        .bind(external_invoice_id)
        .bind(payment_id)
        .bind(body.order_id)
        .bind(expense.patient_id)
        .bind(agency_paid_on.expect("agency payment date validated"))
        .bind(format!(
            "Concierge partner payment {external_invoice_number}"
        ))
        .bind(expense.amount_net)
        .bind(expense.amount_vat)
        .bind(expense.amount_gross)
        .bind(&expense.currency)
        .bind(json!({
            "concierge_expense_id": expense.id,
            "external_invoice_number": external_invoice_number,
            "provider_payment_transaction_id": payment_id,
            "payment_method": payment_method,
            "payment_reference": payment_reference,
        }))
        .bind(auth.user_id)
        .bind(account_id)
        .execute(&mut *transaction)
        .await
        {
            tracing::error!(error = %error, expense_id = %expense_id, "insert Concierge expense accounting entry");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to post expense");
        }
        if let Err(error) = sqlx::query(
            r#"UPDATE external_invoices
               SET provider_settlement_base_status = 'approved',
                   status = 'paid', paid_by = 'agency',
                   paid_at = $2::date + TIME '12:00', updated_at = now()
               WHERE id = $1"#,
        )
        .bind(external_invoice_id)
        .bind(agency_paid_on.expect("agency payment date validated"))
        .execute(&mut *transaction)
        .await
        {
            tracing::warn!(error = %error, expense_id = %expense_id, "settle Concierge external invoice");
            return err(StatusCode::CONFLICT, "Expense settlement was rejected");
        }
        provider_payment_transaction_id = Some(payment_id);
    }

    let review_event_id = Uuid::new_v4();
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_expense_review_events (
               id, expense_id, request_id, action, external_invoice_id,
               provider_payment_transaction_id, payload_hash, decided_by
           ) VALUES ($1, $2, $3, 'posted', $4, $5, $6, $7)"#,
    )
    .bind(review_event_id)
    .bind(expense_id)
    .bind(body.request_id)
    .bind(external_invoice_id)
    .bind(provider_payment_transaction_id)
    .bind(&payload_hash)
    .bind(auth.user_id)
    .execute(&mut *transaction)
    .await
    {
        tracing::warn!(error = %error, expense_id = %expense_id, "insert Concierge expense post review");
        return err(StatusCode::CONFLICT, "Expense review was rejected");
    }
    let notification_deliveries = match insert_decision_notifications_for_scope(
        &mut transaction,
        scope,
        expense_id,
        auth.user_id,
        "concierge_expense_posted",
        "Concierge expense approved",
        &expense_notification_body(
            &expense.vendor_name,
            expense.amount_gross,
            &expense.currency,
        ),
    )
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, expense_id = %expense_id, "create Concierge expense approval notifications");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to notify Concierge about the review",
            );
        }
    };
    if let Err(error) = audit::write_in_transaction(
        &mut transaction,
        &audit::domain_event(
            "post_concierge_expense",
            Some(auth.user_id),
            "concierge_expense",
            Some(expense_id),
            json!({
                "concierge_service_id": scope.service_id(),
                "task_id": scope.task_id(),
                "review_event_id": review_event_id,
                "external_invoice_id": external_invoice_id,
                "external_invoice_number": external_invoice_number,
                "source_document_id": expense.receipt_document_id,
                "provider_payment_transaction_id": provider_payment_transaction_id,
                "patient_id": expense.patient_id,
                "order_id": body.order_id,
                "amount_gross": expense.amount_gross.to_string(),
                "currency": expense.currency,
                "paid_by": expense.paid_by,
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %error, expense_id = %expense_id, "audit Concierge expense post");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to post expense");
    }
    if let Err(error) = transaction.commit().await {
        if let Some(response) =
            crate::routes::company_financial_accounts::cash_account_insufficient_balance_response(
                &error,
            )
        {
            return response;
        }
        tracing::error!(error = %error, expense_id = %expense_id, "commit Concierge expense post");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to post expense");
    }
    match scope {
        ExpenseScope::Service(service_id) => {
            crate::realtime::publish_concierge_service_event(
                &state,
                Some(auth.user_id),
                "concierge_expense.posted",
                service_id,
                json!({
                    "expense_id": expense_id,
                    "external_invoice_id": external_invoice_id,
                    "status": "posted",
                }),
            )
            .await;
        }
        ExpenseScope::Task(task_id) => {
            crate::realtime::publish_task_event(
                &state,
                Some(auth.user_id),
                "task.expense_posted",
                task_id,
                json!({
                    "expense_id": expense_id,
                    "external_invoice_id": external_invoice_id,
                    "status": "posted",
                }),
            )
            .await;
        }
    }
    publish_notification_deliveries(&state, notification_deliveries, expense_id).await;
    expense_mutation_response_for_scope(&state, &auth, scope, expense_id, false, StatusCode::OK)
        .await
}

fn validate_reason(value: &str) -> Result<String, Response> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > 2000 {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "reason must contain between 1 and 2000 characters",
        ));
    }
    Ok(value.to_string())
}

async fn reject_expense(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((service_id, expense_id)): Path<(Uuid, Uuid)>,
    body: Result<Json<RejectExpenseRequest>, JsonRejection>,
) -> Response {
    reject_expense_for_scope(
        state,
        auth,
        ExpenseScope::Service(service_id),
        expense_id,
        body,
    )
    .await
}

async fn reject_task_expense(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((task_id, expense_id)): Path<(Uuid, Uuid)>,
    body: Result<Json<RejectExpenseRequest>, JsonRejection>,
) -> Response {
    reject_expense_for_scope(state, auth, ExpenseScope::Task(task_id), expense_id, body).await
}

async fn reject_expense_for_scope(
    state: AppState,
    auth: AuthUser,
    scope: ExpenseScope,
    expense_id: Uuid,
    body: Result<Json<RejectExpenseRequest>, JsonRejection>,
) -> Response {
    if let Err(response) = require_finance(&auth) {
        return response;
    }
    let body = match crate::routes::company_financial_accounts::read_body(body) {
        Ok(body) => body,
        Err(rejection) => return rejection,
    };
    let reason = match validate_reason(&body.reason) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let payload_hash = hash_json(&json!({ "action": "rejected", "reason": reason }));
    let mut transaction = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "begin Concierge expense rejection");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reject expense",
            );
        }
    };
    if let Err(response) = lock_financial_context(&mut transaction, scope).await {
        return response;
    }
    if let Err(response) = lock_expense_for_scope(&mut transaction, scope, expense_id).await {
        return response;
    }
    match review_request_replay(
        &mut transaction,
        expense_id,
        body.request_id,
        "rejected",
        &payload_hash,
    )
    .await
    {
        Ok(Some(true)) => {
            drop(transaction);
            return expense_mutation_response_for_scope(
                &state,
                &auth,
                scope,
                expense_id,
                true,
                StatusCode::OK,
            )
            .await;
        }
        Ok(Some(false)) => {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used with different data",
            );
        }
        Ok(None) => {}
        Err(response) => return response,
    }
    match has_initial_review(&mut transaction, expense_id).await {
        Ok(false) => {}
        Ok(true) => return err(StatusCode::CONFLICT, "Expense was already reviewed"),
        Err(response) => return response,
    }
    let event_id = Uuid::new_v4();
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_expense_review_events (
               id, expense_id, request_id, action, reason, payload_hash, decided_by
           ) VALUES ($1, $2, $3, 'rejected', $4, $5, $6)"#,
    )
    .bind(event_id)
    .bind(expense_id)
    .bind(body.request_id)
    .bind(&reason)
    .bind(&payload_hash)
    .bind(auth.user_id)
    .execute(&mut *transaction)
    .await
    {
        tracing::warn!(error = %error, expense_id = %expense_id, "insert Concierge expense rejection");
        return err(StatusCode::CONFLICT, "Expense review was rejected");
    }
    let notification_deliveries = match insert_decision_notifications_for_scope(
        &mut transaction,
        scope,
        expense_id,
        auth.user_id,
        "concierge_expense_rejected",
        "Concierge expense rejected",
        &expense_reason_notification_body(&reason),
    )
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, expense_id = %expense_id, "create Concierge expense rejection notifications");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to notify Concierge about the review",
            );
        }
    };
    if let Err(error) = audit::write_in_transaction(
        &mut transaction,
        &audit::domain_event(
            "reject_concierge_expense",
            Some(auth.user_id),
            "concierge_expense",
            Some(expense_id),
            json!({
                "concierge_service_id": scope.service_id(),
                "task_id": scope.task_id(),
                "review_event_id": event_id,
                "reason": reason,
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %error, expense_id = %expense_id, "audit Concierge expense rejection");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reject expense",
        );
    }
    if let Err(error) = transaction.commit().await {
        tracing::error!(error = %error, expense_id = %expense_id, "commit Concierge expense rejection");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reject expense",
        );
    }
    match scope {
        ExpenseScope::Service(service_id) => {
            crate::realtime::publish_concierge_service_event(
                &state,
                Some(auth.user_id),
                "concierge_expense.rejected",
                service_id,
                json!({ "expense_id": expense_id, "status": "rejected" }),
            )
            .await;
        }
        ExpenseScope::Task(task_id) => {
            crate::realtime::publish_task_event(
                &state,
                Some(auth.user_id),
                "task.expense_rejected",
                task_id,
                json!({ "expense_id": expense_id, "status": "rejected" }),
            )
            .await;
        }
    }
    publish_notification_deliveries(&state, notification_deliveries, expense_id).await;
    expense_mutation_response_for_scope(&state, &auth, scope, expense_id, false, StatusCode::OK)
        .await
}

async fn reverse_expense(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((service_id, expense_id)): Path<(Uuid, Uuid)>,
    body: Result<Json<ReverseExpenseRequest>, JsonRejection>,
) -> Response {
    reverse_expense_for_scope(
        state,
        auth,
        ExpenseScope::Service(service_id),
        expense_id,
        body,
    )
    .await
}

async fn reverse_task_expense(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((task_id, expense_id)): Path<(Uuid, Uuid)>,
    body: Result<Json<ReverseExpenseRequest>, JsonRejection>,
) -> Response {
    reverse_expense_for_scope(state, auth, ExpenseScope::Task(task_id), expense_id, body).await
}

async fn reverse_expense_for_scope(
    state: AppState,
    auth: AuthUser,
    scope: ExpenseScope,
    expense_id: Uuid,
    body: Result<Json<ReverseExpenseRequest>, JsonRejection>,
) -> Response {
    if let Err(response) = require_finance(&auth) {
        return response;
    }
    let body = match crate::routes::company_financial_accounts::read_body(body) {
        Ok(body) => body,
        Err(rejection) => return rejection,
    };
    let reason = match validate_reason(&body.reason) {
        Ok(value) => value,
        Err(response) => return response,
    };
    if body.reversed_on > crate::app_time::today() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "reversed_on cannot be in the future",
        );
    }
    let payload_hash = hash_json(&json!({
        "action": "reversed",
        "reason": reason,
        "reversed_on": body.reversed_on,
    }));
    let mut transaction = match state.db.begin().await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, "begin Concierge expense reversal");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse expense",
            );
        }
    };
    if let Err(response) = lock_financial_context(&mut transaction, scope).await {
        return response;
    }
    let expense = match lock_expense_for_scope(&mut transaction, scope, expense_id).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    if body.reversed_on < expense.expense_date {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "reversed_on cannot precede the expense date",
        );
    }
    match review_request_replay(
        &mut transaction,
        expense_id,
        body.request_id,
        "reversed",
        &payload_hash,
    )
    .await
    {
        Ok(Some(true)) => {
            drop(transaction);
            return expense_mutation_response_for_scope(
                &state,
                &auth,
                scope,
                expense_id,
                true,
                StatusCode::OK,
            )
            .await;
        }
        Ok(Some(false)) => {
            return err(
                StatusCode::CONFLICT,
                "request_id was already used with different data",
            );
        }
        Ok(None) => {}
        Err(response) => return response,
    }

    let posted = match sqlx::query(
        r#"SELECT id, external_invoice_id, provider_payment_transaction_id
           FROM concierge_expense_review_events
           WHERE expense_id = $1 AND action = 'posted'
           FOR UPDATE"#,
    )
    .bind(expense_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return err(
                StatusCode::CONFLICT,
                "Only a posted expense can be reversed",
            );
        }
        Err(error) => {
            tracing::error!(error = %error, expense_id = %expense_id, "load posted Concierge expense review");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse expense",
            );
        }
    };
    let posted_event_id = posted.try_get::<Uuid, _>("id").unwrap_or_default();
    let external_invoice_id = posted
        .try_get::<Uuid, _>("external_invoice_id")
        .unwrap_or_default();
    let provider_payment_id = posted
        .try_get::<Option<Uuid>, _>("provider_payment_transaction_id")
        .unwrap_or_default();
    let already_reversed = match sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1 FROM concierge_expense_review_events
               WHERE reverses_event_id = $1 AND action = 'reversed'
           )"#,
    )
    .bind(posted_event_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, expense_id = %expense_id, "check Concierge expense reversal");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse expense",
            );
        }
    };
    if already_reversed {
        return err(StatusCode::CONFLICT, "Expense was already reversed");
    }
    let external = match sqlx::query(
        r#"SELECT order_id, patient_id, external_invoice_number, status,
                  paid_by, amount_net, amount_vat, amount_gross, currency
           FROM external_invoices WHERE id = $1 FOR UPDATE"#,
    )
    .bind(external_invoice_id)
    .fetch_optional(&mut *transaction)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::CONFLICT, "Posted external invoice is missing"),
        Err(error) => {
            tracing::error!(error = %error, external_invoice_id = %external_invoice_id, "lock Concierge external invoice for reversal");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse expense",
            );
        }
    };
    if external.try_get::<String, _>("status").unwrap_or_default() == "cancelled" {
        return err(
            StatusCode::CONFLICT,
            "Posted external invoice is already cancelled",
        );
    }

    if let Err(error) = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT patient_invoice.id
           FROM external_invoice_patient_invoice_allocations allocation
           JOIN invoices patient_invoice ON patient_invoice.id = allocation.patient_invoice_id
           WHERE allocation.external_invoice_id = $1
           ORDER BY patient_invoice.id
           FOR UPDATE OF patient_invoice"#,
    )
    .bind(external_invoice_id)
    .fetch_all(&mut *transaction)
    .await
    {
        tracing::error!(error = %error, external_invoice_id = %external_invoice_id, "lock patient invoices before Concierge expense reversal");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse expense",
        );
    }
    let active_allocation_count = match sqlx::query_scalar::<_, i64>(
        r#"SELECT count(*)
           FROM external_invoice_patient_invoice_allocations allocation
           JOIN invoices patient_invoice ON patient_invoice.id = allocation.patient_invoice_id
           WHERE allocation.external_invoice_id = $1
             AND allocation.reversed_at IS NULL
             AND patient_invoice.status <> 'cancelled'"#,
    )
    .bind(external_invoice_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, external_invoice_id = %external_invoice_id, "check Concierge expense patient allocations before reversal");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse expense",
            );
        }
    };
    if active_allocation_count > 0 {
        return err(
            StatusCode::CONFLICT,
            "Reverse the patient invoice allocation before reversing this expense",
        );
    }
    let uncorrected_patient_invoice_count = match sqlx::query_scalar::<_, i64>(
        r#"WITH latest_allocations AS (
               SELECT DISTINCT ON (allocation.patient_invoice_id)
                      allocation.patient_invoice_id,
                      allocation.amount_gross,
                      patient_invoice.total_gross,
                      COALESCE(patient_invoice.credited_amount, 0) AS credited_amount
               FROM external_invoice_patient_invoice_allocations allocation
               JOIN invoices patient_invoice ON patient_invoice.id = allocation.patient_invoice_id
               WHERE allocation.external_invoice_id = $1
                 AND patient_invoice.status NOT IN ('draft', 'cancelled')
               ORDER BY allocation.patient_invoice_id,
                        (allocation.reversed_at IS NULL) DESC,
                        allocation.created_at DESC,
                        allocation.id DESC
           )
           SELECT count(*)
           FROM latest_allocations
           WHERE NOT (total_gross > 0 AND credited_amount >= total_gross)
             AND credited_amount < amount_gross"#,
    )
    .bind(external_invoice_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, external_invoice_id = %external_invoice_id, "check patient invoice correction before Concierge expense reversal");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse expense",
            );
        }
    };
    if uncorrected_patient_invoice_count > 0 {
        return err(
            StatusCode::CONFLICT,
            "Cancel or credit the patient invoice for the allocated amount before reversing this expense",
        );
    }

    let net_provider_paid = match sqlx::query_scalar::<_, Decimal>(
        r#"SELECT COALESCE(SUM(
               CASE WHEN transaction_type = 'payment' THEN amount_gross ELSE -amount_gross END
           ), 0)
           FROM external_invoice_provider_payment_transactions
           WHERE external_invoice_id = $1"#,
    )
    .bind(external_invoice_id)
    .fetch_one(&mut *transaction)
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, external_invoice_id = %external_invoice_id, "sum provider payments before Concierge expense reversal");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse expense",
            );
        }
    };
    if provider_payment_id.is_none() && net_provider_paid > Decimal::ZERO {
        return err(
            StatusCode::CONFLICT,
            "Reverse all provider payments before reversing this expense",
        );
    }
    if provider_payment_id.is_some()
        && net_provider_paid != expense.amount_gross
        && net_provider_paid != Decimal::ZERO
    {
        return err(
            StatusCode::CONFLICT,
            "Provider settlement changed; reverse it through the provider payment journal first",
        );
    }
    if let Some(payment_id) = provider_payment_id
        && net_provider_paid == Decimal::ZERO
    {
        let canonical_payment_reversed = match sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS(
                   SELECT 1
                   FROM external_invoice_provider_payment_transactions reversal
                   WHERE reversal.reverses_transaction_id = $1
                     AND reversal.transaction_type = 'reversal'
               )"#,
        )
        .bind(payment_id)
        .fetch_one(&mut *transaction)
        .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, payment_id = %payment_id, "verify canonical Concierge provider payment reversal");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to reverse expense",
                );
            }
        };
        if !canonical_payment_reversed {
            return err(
                StatusCode::CONFLICT,
                "Provider settlement must be reversed through the canonical journal first",
            );
        }
    }

    let mut provider_reversal_id = None;
    if let Some(payment_id) = provider_payment_id.filter(|_| net_provider_paid > Decimal::ZERO) {
        let original_already_reversed = match sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS(
                   SELECT 1
                   FROM external_invoice_provider_payment_transactions reversal
                   WHERE reversal.reverses_transaction_id = $1
                     AND reversal.transaction_type = 'reversal'
               )"#,
        )
        .bind(payment_id)
        .fetch_one(&mut *transaction)
        .await
        {
            Ok(value) => value,
            Err(error) => {
                tracing::error!(error = %error, payment_id = %payment_id, "check Concierge provider payment reversal state");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to reverse expense",
                );
            }
        };
        if original_already_reversed {
            return err(
                StatusCode::CONFLICT,
                "Provider settlement changed; reverse it through the provider payment journal first",
            );
        }
        let payment = match sqlx::query(
            r#"SELECT financial_account_id, amount_gross, currency, paid_on,
                      payment_method, reference
               FROM external_invoice_provider_payment_transactions
               WHERE id = $1 AND external_invoice_id = $2
                 AND transaction_type = 'payment'
               FOR UPDATE"#,
        )
        .bind(payment_id)
        .bind(external_invoice_id)
        .fetch_optional(&mut *transaction)
        .await
        {
            Ok(Some(row)) => row,
            Ok(None) => return err(StatusCode::CONFLICT, "Provider payment is missing"),
            Err(error) => {
                tracing::error!(error = %error, payment_id = %payment_id, "load Concierge provider payment for reversal");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to reverse expense",
                );
            }
        };
        let paid_on = payment
            .try_get::<NaiveDate, _>("paid_on")
            .unwrap_or(expense.expense_date);
        if body.reversed_on < paid_on {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "reversed_on cannot precede the provider payment",
            );
        }
        let reversal_id = Uuid::new_v4();
        let account_id = payment
            .try_get::<Uuid, _>("financial_account_id")
            .unwrap_or_default();
        let payment_method = payment
            .try_get::<String, _>("payment_method")
            .unwrap_or_else(|_| "other".to_string());
        let reference = payment
            .try_get::<Option<String>, _>("reference")
            .unwrap_or_default();
        if let Err(error) = sqlx::query(
            r#"INSERT INTO external_invoice_provider_payment_transactions (
                   id, external_invoice_id, financial_account_id, transaction_type,
                   request_id, reverses_transaction_id, amount_gross, currency,
                   paid_on, payment_method, reference, note, created_by
               ) VALUES (
                   $1, $2, $3, 'reversal',
                   $4, $5, $6, $7,
                   $8, $9, $10, $11, $12
               )"#,
        )
        .bind(reversal_id)
        .bind(external_invoice_id)
        .bind(account_id)
        .bind(body.request_id)
        .bind(payment_id)
        .bind(expense.amount_gross)
        .bind(&expense.currency)
        .bind(body.reversed_on)
        .bind(&payment_method)
        .bind(reference.as_deref())
        .bind(Some(reason.as_str()))
        .bind(auth.user_id)
        .execute(&mut *transaction)
        .await
        {
            tracing::warn!(error = %error, expense_id = %expense_id, "insert Concierge provider payment reversal");
            return err(
                StatusCode::CONFLICT,
                "Provider payment reversal was rejected",
            );
        }
        if let Err(error) = sqlx::query(
            r#"INSERT INTO accounting_entries (
                   entry_kind, direction, category, source_external_invoice_id,
                   source_external_provider_payment_transaction_id,
                   order_id, patient_id, entry_date, description,
                   amount_net, amount_vat, amount_gross, currency, metadata,
                   created_by, financial_account_id
               ) VALUES (
                   'external_invoice_payment', 'expense', 'provider_expense', $1,
                   $2, $3, $4, $5, $6,
                   $7, $8, $9, $10, $11,
                   $12, $13
               )"#,
        )
        .bind(external_invoice_id)
        .bind(reversal_id)
        .bind(
            external
                .try_get::<Option<Uuid>, _>("order_id")
                .unwrap_or_default(),
        )
        .bind(
            external
                .try_get::<Uuid, _>("patient_id")
                .unwrap_or_default(),
        )
        .bind(body.reversed_on)
        .bind(format!(
            "Concierge partner payment reversal {}",
            external
                .try_get::<String, _>("external_invoice_number")
                .unwrap_or_default()
        ))
        .bind(-expense.amount_net)
        .bind(-expense.amount_vat)
        .bind(-expense.amount_gross)
        .bind(&expense.currency)
        .bind(json!({
            "concierge_expense_id": expense.id,
            "provider_payment_transaction_id": reversal_id,
            "reverses_provider_payment_transaction_id": payment_id,
            "reason": reason,
        }))
        .bind(auth.user_id)
        .bind(account_id)
        .execute(&mut *transaction)
        .await
        {
            tracing::error!(error = %error, expense_id = %expense_id, "insert Concierge expense reversal accounting entry");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reverse expense",
            );
        }
        provider_reversal_id = Some(reversal_id);
    }

    let reversal_event_id = Uuid::new_v4();
    if let Err(error) = sqlx::query(
        r#"INSERT INTO concierge_expense_review_events (
               id, expense_id, request_id, action, reason, reverses_event_id,
               external_invoice_id, payload_hash, decided_by
           ) VALUES ($1, $2, $3, 'reversed', $4, $5, $6, $7, $8)"#,
    )
    .bind(reversal_event_id)
    .bind(expense_id)
    .bind(body.request_id)
    .bind(&reason)
    .bind(posted_event_id)
    .bind(external_invoice_id)
    .bind(&payload_hash)
    .bind(auth.user_id)
    .execute(&mut *transaction)
    .await
    {
        tracing::warn!(error = %error, expense_id = %expense_id, "insert Concierge expense reversal review");
        return err(StatusCode::CONFLICT, "Expense reversal was rejected");
    }
    if let Err(error) = sqlx::query(
        r#"UPDATE external_invoices
           SET status = 'cancelled', paid_by = 'unpaid', paid_at = NULL,
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(external_invoice_id)
    .execute(&mut *transaction)
    .await
    {
        tracing::warn!(error = %error, expense_id = %expense_id, "cancel reversed Concierge external invoice");
        return err(
            StatusCode::CONFLICT,
            "Expense reversal could not cancel its financial record",
        );
    }
    let notification_deliveries = match insert_decision_notifications_for_scope(
        &mut transaction,
        scope,
        expense_id,
        auth.user_id,
        "concierge_expense_reversed",
        "Concierge expense reversed",
        &expense_reason_notification_body(&reason),
    )
    .await
    {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, expense_id = %expense_id, "create Concierge expense reversal notifications");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to notify Concierge about the reversal",
            );
        }
    };
    if let Err(error) = audit::write_in_transaction(
        &mut transaction,
        &audit::domain_event(
            "reverse_concierge_expense",
            Some(auth.user_id),
            "concierge_expense",
            Some(expense_id),
            json!({
                "concierge_service_id": scope.service_id(),
                "task_id": scope.task_id(),
                "review_event_id": reversal_event_id,
                "reverses_review_event_id": posted_event_id,
                "external_invoice_id": external_invoice_id,
                "provider_payment_reversal_id": provider_reversal_id,
                "reason": reason,
                "reversed_on": body.reversed_on,
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %error, expense_id = %expense_id, "audit Concierge expense reversal");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse expense",
        );
    }
    if let Err(error) = transaction.commit().await {
        if let Some(response) =
            crate::routes::company_financial_accounts::cash_account_insufficient_balance_response(
                &error,
            )
        {
            return response;
        }
        tracing::error!(error = %error, expense_id = %expense_id, "commit Concierge expense reversal");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reverse expense",
        );
    }
    match scope {
        ExpenseScope::Service(service_id) => {
            crate::realtime::publish_concierge_service_event(
                &state,
                Some(auth.user_id),
                "concierge_expense.reversed",
                service_id,
                json!({ "expense_id": expense_id, "status": "reversed" }),
            )
            .await;
        }
        ExpenseScope::Task(task_id) => {
            crate::realtime::publish_task_event(
                &state,
                Some(auth.user_id),
                "task.expense_reversed",
                task_id,
                json!({ "expense_id": expense_id, "status": "reversed" }),
            )
            .await;
        }
    }
    publish_notification_deliveries(&state, notification_deliveries, expense_id).await;
    expense_mutation_response_for_scope(&state, &auth, scope, expense_id, false, StatusCode::OK)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(value: &str) -> NaiveDate {
        NaiveDate::parse_from_str(value, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn concierge_external_invoice_numbers_use_yearly_sequential_format() {
        assert_eq!(
            concierge_external_invoice_number_on(day("2026-12-09"), 1),
            "CON-2026-0001"
        );
        assert_eq!(
            concierge_external_invoice_number_on(day("2026-06-15"), 42),
            "CON-2026-0042"
        );
        assert_eq!(
            concierge_external_invoice_number_on(day("2026-12-31"), 9999),
            "CON-2026-9999"
        );
        assert_eq!(
            concierge_external_invoice_number_on(day("2026-12-31"), 10_000),
            "CON-2026-10000"
        );
        assert_eq!(
            concierge_external_invoice_number_on(day("2027-01-01"), 1),
            "CON-2027-0001"
        );
    }
}
