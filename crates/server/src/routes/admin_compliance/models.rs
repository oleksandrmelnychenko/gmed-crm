use super::*;

pub(super) const CHAT_UPLOAD_DIR: &str = "uploads/chat";

#[derive(Deserialize)]
pub(super) struct UpsertPatientConsentRequest {
    pub(super) consent_type: String,
    pub(super) action: String,
    pub(super) note: Option<String>,
    pub(super) expires_at: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct CreatePrivacyRequestRequest {
    pub(super) request_type: String,
    pub(super) source: Option<String>,
    pub(super) reason: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct LiftProcessingRestrictionRequest {
    pub(super) reason: String,
}

#[derive(Deserialize)]
pub(super) struct PrivacyRequestStepRequest {
    pub(super) step: String,
    pub(super) method: Option<String>,
    pub(super) note: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct ReviewPrivacyRequestRequest {
    pub(super) action: String,
    pub(super) note: Option<String>,
    pub(super) reason: Option<String>,
    pub(super) retention_days: Option<i64>,
    pub(super) restrict_processing: Option<bool>,
}

pub(super) const HOLD_REASON_RETENTION: &str = "retention";

pub(super) const HOLD_REASON_OPEN_BUSINESS: &str = "open_business";

pub(super) const HOLD_REASON_DATE: &str = "date";

pub(super) const PRIVACY_REGISTER_READERS: &[Capability] = &[
    Capability::AdminCompliance,
    Capability::PatientsMedicalEdit,
    Capability::ComplianceView,
];

#[allow(clippy::result_large_err)]
pub(super) fn require_consent_reader(auth: &AuthUser) -> Result<(), axum::response::Response> {
    if auth.can(Capability::ComplianceView) {
        return Ok(());
    }
    auth.require_capability(Capability::PatientsEdit)
}

pub(super) struct PrivacyRequestMeta {
    pub(super) id: Uuid,
    pub(super) patient_id: Uuid,
    pub(super) request_type: String,
    pub(super) source: String,
    pub(super) status: String,
    pub(super) reason: Option<String>,
    pub(super) identity_verified: bool,
}

pub(super) const MIN_DECISION_REASON_CHARS: usize = 10;

pub(super) const MAX_DECISION_REASON_CHARS: usize = 2000;

pub(super) const CLINICAL_RETENTION_LEGAL_BASIS: &str =
    "§ 630f Abs. 3 BGB; Art. 17 Abs. 3 lit. b DSGVO; Art. 18 DSGVO, § 35 Abs. 3 BDSG";

pub(super) const PRIVACY_REQUEST_COLUMNS: &str = r#"pr.id, pr.patient_id, p.patient_id AS patient_pid,
                  concat_ws(' ', p.first_name, p.last_name) AS patient_name,
                  rq.name AS requested_by_name,
                  rv.name AS reviewed_by_name,
                  ex.name AS executed_by_name,
                  pr.request_type, pr.source, pr.status, pr.reason, pr.due_at,
                  pr.retention_until, pr.review_note, pr.decision_reason, pr.requested_at,
                  pr.reviewed_at, pr.executed_at, pr.context,
                  CASE WHEN p.clinical_retention_until > now()
                       THEN p.clinical_retention_until END AS patient_retention_until,
                  p.languages AS patient_languages,
                  (EXISTS (SELECT 1 FROM orders open_order
                           WHERE open_order.patient_id = pr.patient_id
                             AND open_order.status IN ('active', 'paused')
                             AND open_order.intake_state IS DISTINCT FROM 'draft')
                   OR EXISTS (SELECT 1 FROM invoices invoice
                              WHERE invoice.patient_id = pr.patient_id
                                AND invoice.status <> 'cancelled'
                                AND (COALESCE(invoice.total_gross, 0)
                                         - COALESCE(invoice.credited_amount, 0)
                                         - COALESCE(invoice.paid_amount, 0)
                                         - COALESCE(invoice.prepayment_applied_amount, 0) > 0
                                     OR (invoice.invoice_type = 'advance'
                                         AND invoice.status <> 'draft'
                                         AND LEAST(COALESCE(invoice.paid_amount, 0),
                                                   COALESCE(invoice.total_gross, 0)
                                                       - COALESCE(invoice.credited_amount, 0))
                                             - COALESCE((
                                                 SELECT SUM(allocation.amount_gross)
                                                 FROM invoice_prepayment_allocations allocation
                                                 WHERE allocation.advance_invoice_id = invoice.id
                                             ), 0) > 0))))
                      AS patient_open_business"#;

pub(super) const PATIENT_RETENTION_SNAPSHOT_SQL: &str = "(SELECT CASE WHEN clinical_retention_until > now() \
     THEN clinical_retention_until END FROM patients WHERE id = $1)";

pub(super) async fn running_clinical_retention(
    executor: impl sqlx::PgExecutor<'_>,
    patient_id: Uuid,
) -> Result<Option<DateTime<Utc>>, sqlx::Error> {
    sqlx::query_scalar::<_, Option<DateTime<Utc>>>(
        r#"SELECT CASE WHEN clinical_retention_until > now()
                       THEN clinical_retention_until END
           FROM patients
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .fetch_optional(executor)
    .await
    .map(Option::flatten)
}

pub(super) fn erasure_blocked_by_retention(
    retention_until: DateTime<Utc>,
) -> axum::response::Response {
    let display = crate::app_time::local(retention_until)
        .format("%d.%m.%Y")
        .to_string();
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": "erasure_blocked_by_retention",
            "message": format!(
                "The patient's medical documentation must be kept until {display} \
                 (§ 630f Abs. 3 BGB); erasure is excluded until then (Art. 17 Abs. 3 \
                 lit. b DSGVO). Restrict processing instead (Art. 18 DSGVO, § 35 Abs. 3 \
                 BDSG) or reject the request with this reason."
            ),
            "retention_until": retention_until.to_rfc3339(),
            "retention_until_display": display,
            "legal_basis": CLINICAL_RETENTION_LEGAL_BASIS,
        })),
    )
        .into_response()
}

#[derive(Debug, Default)]
pub(crate) struct OpenBusiness {
    pub(super) orders: Vec<String>,
    pub(super) invoices: Vec<String>,
    pub(super) invoice_drafts: usize,
}

impl OpenBusiness {
    pub(crate) fn is_empty(&self) -> bool {
        self.orders.is_empty() && self.invoices.is_empty() && self.invoice_drafts == 0
    }
}

pub(crate) async fn load_open_business(
    state: &AppState,
    patient_id: Uuid,
) -> Result<OpenBusiness, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    let open = load_open_business_in_tx(&mut tx, patient_id).await?;
    tx.rollback().await?;
    Ok(open)
}

pub(crate) async fn load_open_business_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
) -> Result<OpenBusiness, sqlx::Error> {
    let orders: Vec<String> = sqlx::query_scalar(
        r#"SELECT order_number
           FROM orders
           WHERE patient_id = $1 AND status IN ('active', 'paused')
             AND intake_state IS DISTINCT FROM 'draft'
           ORDER BY created_at, order_number"#,
    )
    .bind(patient_id)
    .fetch_all(&mut **tx)
    .await?;
    let invoices: Vec<Option<String>> = sqlx::query_scalar(
        r#"SELECT invoice.invoice_number
           FROM invoices invoice
           WHERE invoice.patient_id = $1
             AND invoice.status <> 'cancelled'
             AND (
                 COALESCE(invoice.total_gross, 0) - COALESCE(invoice.credited_amount, 0)
                     - COALESCE(invoice.paid_amount, 0)
                     - COALESCE(invoice.prepayment_applied_amount, 0) > 0
                 OR (
                     invoice.invoice_type = 'advance'
                     AND invoice.status <> 'draft'
                     AND LEAST(COALESCE(invoice.paid_amount, 0),
                               COALESCE(invoice.total_gross, 0)
                                   - COALESCE(invoice.credited_amount, 0))
                         - COALESCE((
                             SELECT SUM(allocation.amount_gross)
                             FROM invoice_prepayment_allocations allocation
                             WHERE allocation.advance_invoice_id = invoice.id
                         ), 0) > 0
                 )
             )
           ORDER BY invoice.created_at, invoice.invoice_number"#,
    )
    .bind(patient_id)
    .fetch_all(&mut **tx)
    .await?;
    let invoice_drafts = invoices.iter().filter(|number| number.is_none()).count();
    Ok(OpenBusiness {
        orders,
        invoices: invoices.into_iter().flatten().collect(),
        invoice_drafts,
    })
}

pub(super) fn erasure_blocked_by_open_business(open: &OpenBusiness) -> axum::response::Response {
    let label = |numbers: &[String]| {
        if numbers.is_empty() {
            "—".to_string()
        } else {
            numbers.join(", ")
        }
    };
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": "erasure_blocked_by_open_business",
            "message": format!(
                "The patient still has open orders ({}) or open invoices ({}; drafts: {}). \
                 Complete or cancel them first, or hold or reject the request.",
                label(&open.orders),
                label(&open.invoices),
                open.invoice_drafts,
            ),
            "open_orders": open.orders,
            "open_invoices": open.invoices,
            "open_invoice_drafts": open.invoice_drafts,
            "open_orders_label": label(&open.orders),
            "open_invoices_label": label(&open.invoices),
        })),
    )
        .into_response()
}

pub(super) fn open_privacy_request_exists() -> axum::response::Response {
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": "privacy_request_open_exists",
            "message": "An open privacy request of this type already exists",
        })),
    )
        .into_response()
}

pub(crate) fn privacy_request_requires_identity_verification(
    source: &str,
    request_type: &str,
) -> bool {
    source == "patient_request" && matches!(request_type, "access" | "portability" | "erasure")
}

#[allow(clippy::result_large_err)]
pub(super) fn decision_reason(
    value: Option<&str>,
) -> Result<Option<String>, axum::response::Response> {
    let Some(reason) = normalize_optional(value) else {
        return Ok(None);
    };
    let chars = reason.chars().count();
    if !(MIN_DECISION_REASON_CHARS..=MAX_DECISION_REASON_CHARS).contains(&chars) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The reason must be between 10 and 2000 characters",
        ));
    }
    Ok(Some(reason))
}

#[derive(Deserialize)]
pub(super) struct PatientLookupQuery {
    pub(super) search: Option<String>,
}

pub(super) const DEFAULT_CONSENT_VALIDITY_DAYS: i64 = 365;

pub(super) fn default_consent_expires_at(granted_at: DateTime<Utc>) -> DateTime<Utc> {
    granted_at + Duration::days(DEFAULT_CONSENT_VALIDITY_DAYS)
}

#[allow(clippy::result_large_err)]
pub(super) fn resolve_consent_expires_at(
    value: Option<&str>,
    granted_at: DateTime<Utc>,
) -> Result<DateTime<Utc>, axum::response::Response> {
    let parsed = match value.map(str::trim) {
        None | Some("") => default_consent_expires_at(granted_at),
        Some(raw) => {
            if let Ok(timestamp) = DateTime::parse_from_rfc3339(raw) {
                timestamp.with_timezone(&Utc)
            } else if let Ok(date) = NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
                let Some(naive) = date.and_hms_opt(23, 59, 59) else {
                    return Err(err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "Consent expiry date is invalid",
                    ));
                };
                crate::app_time::from_local(naive)
            } else {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Consent expiry must be YYYY-MM-DD or RFC3339 timestamp",
                ));
            }
        }
    };

    if parsed <= granted_at {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Consent expiry must be later than the consent grant time",
        ));
    }

    Ok(parsed)
}

#[allow(clippy::result_large_err)]
pub(super) fn normalize_consent_type(value: &str) -> Result<String, axum::response::Response> {
    let normalized = value.trim().to_lowercase().replace([' ', '-'], "_");

    if normalized.is_empty() || normalized.len() > 80 {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Consent type is required",
        ));
    }

    if !normalized
        .chars()
        .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Consent type must use letters, digits, spaces or hyphens",
        ));
    }

    Ok(normalized)
}

#[allow(clippy::result_large_err)]
pub(super) fn normalize_privacy_request_type(
    value: &str,
) -> Result<String, axum::response::Response> {
    let normalized = value.trim().to_lowercase();

    if matches!(
        normalized.as_str(),
        "erasure"
            | "restriction"
            | "third_party_revoke"
            | "access"
            | "rectification"
            | "portability"
            | "objection"
    ) {
        Ok(normalized)
    } else {
        Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Unknown privacy request type",
        ))
    }
}

#[allow(clippy::result_large_err)]
pub(super) fn normalize_privacy_request_source(
    value: Option<&str>,
) -> Result<String, axum::response::Response> {
    let normalized = value.unwrap_or("patient_request").trim().to_lowercase();

    if matches!(
        normalized.as_str(),
        "patient_request" | "admin_intake" | "legal_hold"
    ) {
        Ok(normalized)
    } else {
        Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Privacy request source is invalid",
        ))
    }
}

#[allow(clippy::result_large_err)]
pub(super) fn normalize_privacy_review_action(
    value: &str,
) -> Result<String, axum::response::Response> {
    let normalized = value.trim().to_lowercase();

    if matches!(normalized.as_str(), "approve" | "hold" | "reject") {
        Ok(normalized)
    } else {
        Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Privacy review action is invalid",
        ))
    }
}

pub(super) fn normalize_optional(value: Option<&str>) -> Option<String> {
    let trimmed = value?.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

pub(super) fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (status, Json(serde_json::json!({ "error": status.canonical_reason().unwrap_or("error"), "message": message }))).into_response()
}
