use super::*;

pub(super) fn max_money() -> Decimal {
    Decimal::new(999_999_999_999, 2)
}

#[derive(Clone)]
pub(super) struct ServiceContext {
    pub(super) patient_id: Uuid,
    pub(super) assigned_concierge_id: Option<Uuid>,
    pub(super) provider_id: Option<Uuid>,
    pub(super) currency: String,
    pub(super) task_id: Option<Uuid>,
}

#[derive(Clone)]
pub(super) struct TaskContext {
    pub(super) patient_id: Option<Uuid>,
    pub(super) assigned_to: Uuid,
    pub(super) assigned_by: Uuid,
    pub(super) provider_id: Option<Uuid>,
    pub(super) currency: String,
    pub(super) title: String,
}

#[derive(Clone, Copy)]
pub(super) enum ExpenseScope {
    Service(Uuid),
    Task(Uuid),
}

impl ExpenseScope {
    pub(super) fn service_id(self) -> Option<Uuid> {
        match self {
            Self::Service(id) => Some(id),
            Self::Task(_) => None,
        }
    }

    pub(super) fn task_id(self) -> Option<Uuid> {
        match self {
            Self::Service(_) => None,
            Self::Task(id) => Some(id),
        }
    }
}

#[derive(Clone)]
pub(super) struct FinancialContext {
    pub(super) patient_id: Option<Uuid>,
    pub(super) provider_id: Option<Uuid>,
    pub(super) currency: String,
    pub(super) assigned_to: Option<Uuid>,
    pub(super) assigned_by: Option<Uuid>,
    pub(super) task_id: Option<Uuid>,
}

#[derive(Default)]
pub(super) struct ExpenseMultipart {
    pub(super) request_id: Option<Uuid>,
    pub(super) order_id: Option<Uuid>,
    pub(super) order_leistung_id: Option<Uuid>,
    pub(super) vendor: Option<String>,
    pub(super) expense_date: Option<NaiveDate>,
    pub(super) amount_net: Option<Decimal>,
    pub(super) amount_vat: Option<Decimal>,
    pub(super) amount_gross: Option<Decimal>,
    pub(super) currency: Option<String>,
    pub(super) paid_by: Option<String>,
    pub(super) paid_account_id: Option<Uuid>,
    pub(super) billing_suggestion: Option<String>,
    pub(super) service_delivered: Option<bool>,
    pub(super) document_missing: Option<bool>,
    pub(super) note: Option<String>,
    pub(super) file_data: Option<Vec<u8>>,
    pub(super) file_name: Option<String>,
    pub(super) declared_mime: Option<String>,
}

pub(super) struct PreparedReceipt {
    pub(super) data: Vec<u8>,
    pub(super) file_name: String,
    pub(super) mime_type: String,
    pub(super) sha256: String,
}

#[derive(Deserialize)]
pub(super) struct PostExpenseRequest {
    pub(super) request_id: Uuid,
    pub(super) order_id: Option<Uuid>,
    pub(super) order_leistung_id: Option<Uuid>,
    /// The partner the reviewer names when neither the task nor the order
    /// position has one.
    #[serde(default)]
    pub(super) provider_id: Option<Uuid>,
    pub(super) financial_account_id: Option<Uuid>,
    pub(super) paid_on: Option<NaiveDate>,
    pub(super) payment_method: Option<String>,
    pub(super) payment_reference: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct RejectExpenseRequest {
    pub(super) request_id: Uuid,
    pub(super) reason: String,
}

#[derive(Deserialize)]
pub(super) struct ReverseExpenseRequest {
    pub(super) request_id: Uuid,
    pub(super) reason: String,
    pub(super) reversed_on: NaiveDate,
}

#[derive(Deserialize)]
pub(super) struct ExpenseReviewQueueQuery {
    pub(super) page: Option<i64>,
    pub(super) page_size: Option<i64>,
}

pub(super) struct LockedExpense {
    pub(super) id: Uuid,
    pub(super) patient_id: Uuid,
    pub(super) submitted_order_id: Option<Uuid>,
    pub(super) submitted_order_leistung_id: Option<Uuid>,
    pub(super) receipt_document_id: Option<Uuid>,
    pub(super) vendor_name: String,
    pub(super) expense_date: NaiveDate,
    pub(super) amount_net: Decimal,
    pub(super) amount_vat: Decimal,
    pub(super) amount_gross: Decimal,
    pub(super) currency: String,
    pub(super) paid_by: String,
    /// The concierge paid it himself: GMED owes him the amount.
    pub(super) paid_by_submitter: bool,
    /// The company card its author paid with.
    pub(super) paid_account_id: Option<Uuid>,
    pub(super) service_delivered: bool,
    pub(super) note: Option<String>,
}

#[derive(Clone, Copy)]
pub(super) struct NotificationDelivery {
    pub(super) notification_id: Uuid,
    pub(super) user_id: Uuid,
}

pub(super) fn expense_notification_body(
    vendor: &str,
    amount_gross: Decimal,
    currency: &str,
) -> String {
    serde_json::json!({
        "vendor": vendor,
        "amount_gross": amount_gross.round_cents().to_string(),
        "currency": currency,
    })
    .to_string()
}

pub(super) fn expense_reason_notification_body(reason: &str) -> String {
    serde_json::json!({ "reason": reason }).to_string()
}

pub(super) async fn insert_finance_review_notifications(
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

pub(super) async fn insert_concierge_decision_notifications(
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
           SELECT DISTINCT target_user.id, $4, $5,
                  ($6::jsonb || jsonb_build_object('task_id', submission.task_id))::text,
                  'concierge_expense', $1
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

pub(super) async fn insert_task_decision_notifications(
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
           SELECT DISTINCT target_user.id, $4, $5,
                  ($6::jsonb || jsonb_build_object('task_id', submission.task_id))::text,
                  'concierge_expense', $1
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
pub(super) async fn insert_decision_notifications_for_scope(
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

pub(super) async fn publish_notification_deliveries(
    state: &AppState,
    deliveries: Vec<NotificationDelivery>,
    entity_id: Uuid,
) {
    for delivery in deliveries {
        realtime::publish_notification_event(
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

pub(super) fn err(status: StatusCode, message: &str) -> Response {
    (
        status,
        Json(json!({
            "error": status.canonical_reason().unwrap_or("error"),
            "message": message,
        })),
    )
        .into_response()
}

pub(super) fn hash_json(value: &Value) -> String {
    let mut hasher = Sha256::new();
    hasher.update(value.to_string().as_bytes());
    hex::encode(hasher.finalize())
}

pub(super) fn hash_bytes(value: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(value);
    hex::encode(hasher.finalize())
}

pub(super) fn clean_text(value: Option<String>, max: usize) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .map(|value| value.chars().take(max).collect())
}

pub(super) fn parse_money(value: &str, field: &'static str) -> Result<Decimal, Response> {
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

pub(super) fn validate_amounts(net: Decimal, vat: Decimal, gross: Decimal) -> Result<(), Response> {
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

pub(super) fn normalize_currency(value: &str) -> Result<String, Response> {
    let currency = value.trim().to_ascii_uppercase();
    if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "currency must be an ISO 4217 three-letter code",
        ));
    }
    Ok(currency)
}

pub(super) fn normalize_payment_method(value: Option<&str>) -> Result<String, Response> {
    let value = value.unwrap_or("other").trim().to_ascii_lowercase();
    if !matches!(value.as_str(), "bank_transfer" | "cash" | "card" | "other") {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "payment_method must be bank_transfer, cash, card, or other",
        ));
    }
    Ok(value)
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

pub(super) fn decimal_string(row: &sqlx::postgres::PgRow, column: &str) -> String {
    row.try_get::<Decimal, _>(column)
        .unwrap_or(Decimal::ZERO)
        .round_cents()
        .to_string()
}

pub(super) fn validate_reason(value: &str) -> Result<String, Response> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > 2000 {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "reason must contain between 1 and 2000 characters",
        ));
    }
    Ok(value.to_string())
}
