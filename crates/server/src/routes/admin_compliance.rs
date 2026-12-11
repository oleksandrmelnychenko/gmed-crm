use std::io::{Cursor, Write};

use axum::{
    Json, Router,
    body::Body,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use sqlx::postgres::PgRow;
use uuid::Uuid;
use zip::write::SimpleFileOptions;

use crate::access;
use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

const CHAT_UPLOAD_DIR: &str = "uploads/chat";

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/admin/compliance/patient/{patient_id}/export",
            get(export_patient_data),
        )
        // The direct `…/anonymize` endpoint is retired (QA 2026-10-11): an
        // erasure goes only through the register (request → review →
        // identity check → execution), with its retention and identity checks.
        .route(
            "/admin/compliance/patient/{patient_id}/restriction/lift",
            post(lift_processing_restriction),
        )
        .route(
            "/admin/compliance/patient/{patient_id}/recipients",
            get(list_patient_recipients),
        )
        .route(
            "/admin/compliance/patient/{patient_id}/consents",
            get(list_patient_consents).post(upsert_patient_consent),
        )
        .route(
            "/admin/compliance/patient/{patient_id}/privacy-requests",
            get(list_patient_privacy_requests).post(create_patient_privacy_request),
        )
        .route("/admin/compliance/patient-lookup", get(patient_lookup))
        .route("/admin/compliance/consents", get(consent_dashboard))
        .route("/admin/compliance/consents/expired", get(expired_consents))
        .route(
            "/admin/compliance/privacy-requests",
            get(list_privacy_requests),
        )
        .route(
            "/admin/compliance/privacy-requests/{request_id}/review",
            post(review_privacy_request),
        )
        .route(
            "/admin/compliance/privacy-requests/{request_id}/step",
            post(record_privacy_request_step),
        )
        .route(
            "/admin/compliance/privacy-requests/{request_id}/execute",
            post(execute_privacy_request),
        )
}

#[derive(Deserialize)]
struct UpsertPatientConsentRequest {
    consent_type: String,
    action: String,
    note: Option<String>,
    expires_at: Option<String>,
}

#[derive(Deserialize)]
struct CreatePrivacyRequestRequest {
    request_type: String,
    source: Option<String>,
    reason: Option<String>,
}

#[derive(Deserialize)]
struct LiftProcessingRestrictionRequest {
    reason: String,
}

#[derive(Deserialize)]
struct PrivacyRequestStepRequest {
    step: String,
    method: Option<String>,
    note: Option<String>,
}

#[derive(Deserialize)]
struct ReviewPrivacyRequestRequest {
    action: String,
    /// Internal review note; never shown to the data subject.
    note: Option<String>,
    /// Reason told to the data subject (Art. 12 Abs. 4 DSGVO): required to
    /// reject a request and to revise an approved one; shown in the portal.
    reason: Option<String>,
    retention_days: Option<i64>,
    /// A hold of an erasure that waits only for open orders or invoices
    /// restricts processing (Art. 18 DSGVO) only when the handler asks for it:
    /// the open order still has to be carried out (QA 2026-10-12 B2-10). A
    /// retention hold always restricts.
    restrict_processing: Option<bool>,
}

/// Why a request is on hold (`context.hold_reason` of a `retention_hold`):
/// the retention of the medical documentation (until its end), open orders or
/// invoices (until they are closed, re-checked by the retention sweep), or a
/// date the handler chose (or the configured default).
const HOLD_REASON_RETENTION: &str = "retention";
const HOLD_REASON_OPEN_BUSINESS: &str = "open_business";
const HOLD_REASON_DATE: &str = "date";

/// Who reads the privacy request register and the Art. 19 recipients: the
/// handlers (compliance, patient manager) and the read-only DSGVO view of the
/// CEO Assistant, who reads everything and writes nothing (QA 2026-10-12
/// B3-11). Every write of this module keeps its own, stricter check.
const PRIVACY_REGISTER_READERS: &[Capability] = &[
    Capability::AdminCompliance,
    Capability::PatientsMedicalEdit,
    Capability::ComplianceView,
];

/// Who reads the consent records: CEO and patient manager (who also grant and
/// revoke them) and the read-only DSGVO view (CEO Assistant, QA B3-11).
#[allow(clippy::result_large_err)]
fn require_consent_reader(auth: &AuthUser) -> Result<(), axum::response::Response> {
    if auth.can(Capability::ComplianceView) {
        return Ok(());
    }
    auth.require_capability(Capability::PatientsEdit)
}

struct PrivacyRequestMeta {
    id: Uuid,
    patient_id: Uuid,
    request_type: String,
    source: String,
    status: String,
    reason: Option<String>,
    identity_verified: bool,
}

/// Length of a reason told to the data subject or recorded for a revision.
const MIN_DECISION_REASON_CHARS: usize = 10;
const MAX_DECISION_REASON_CHARS: usize = 2000;

/// Why an erasure waits while the medical documentation must be kept: the
/// retention duty (§ 630f Abs. 3 BGB) excludes the right to erasure (Art. 17
/// Abs. 3 lit. b DSGVO), and the restriction of processing takes its place
/// (Art. 18 DSGVO, § 35 Abs. 3 BDSG).
const CLINICAL_RETENTION_LEGAL_BASIS: &str =
    "§ 630f Abs. 3 BGB; Art. 17 Abs. 3 lit. b DSGVO; Art. 18 DSGVO, § 35 Abs. 3 BDSG";

/// Columns of a privacy request as the register lists it (alias `pr`, the
/// patient `p`, the users `rq`, `rv`, `ex`); [`map_privacy_request_row`]
/// reads them.
const PRIVACY_REQUEST_COLUMNS: &str = r#"pr.id, pr.patient_id, p.patient_id AS patient_pid,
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

/// The snapshot a new request takes of the patient's retention (`$1` is the
/// patient): the end of the medical documentation's retention while it runs.
const PATIENT_RETENTION_SNAPSHOT_SQL: &str = "(SELECT CASE WHEN clinical_retention_until > now() \
     THEN clinical_retention_until END FROM patients WHERE id = $1)";

/// The end of the retention of the patient's medical documentation
/// (`clinical_retention_until`) while it runs. Every clinical entry moves it
/// further, so decisions read it live instead of the request's snapshot.
async fn running_clinical_retention(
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

/// The refusal of an erasure while the medical documentation must be kept.
/// The code carries the date and the legal basis; the staff UI shows it in
/// RU/DE and offers the restriction of processing or a reasoned rejection.
fn erasure_blocked_by_retention(retention_until: DateTime<Utc>) -> axum::response::Response {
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

/// The business with a patient that is still open (audit 2026-10-01, item 6):
/// running orders and invoices with an amount still to settle.
#[derive(Debug, Default)]
pub(crate) struct OpenBusiness {
    /// Numbers of the orders still `active` or `paused`.
    orders: Vec<String>,
    /// Numbers of issued invoices with an open amount, or paid advances not
    /// yet set off against a final invoice.
    invoices: Vec<String>,
    /// Invoice drafts not yet issued (they have no number).
    invoice_drafts: usize,
}

impl OpenBusiness {
    pub(crate) fn is_empty(&self) -> bool {
        self.orders.is_empty() && self.invoices.is_empty() && self.invoice_drafts == 0
    }
}

/// [`load_open_business_in_tx`] outside a decision: a read of its own.
pub(crate) async fn load_open_business(
    state: &AppState,
    patient_id: Uuid,
) -> Result<OpenBusiness, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    let open = load_open_business_in_tx(&mut tx, patient_id).await?;
    tx.rollback().await?;
    Ok(open)
}

/// The patient's open business, read in the erasure transaction: orders not
/// completed or cancelled (an unconfirmed draft is no business yet, QA
/// 2026-10-31); invoices not cancelled whose gross amount is not settled by
/// credit notes, payments and applied advances (a draft too), and advance
/// invoices whose paid amount is not yet applied to a final invoice (the
/// patient's money the agency still holds).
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

/// The refusal of an erasure while business with the patient is open: the
/// code names the open orders and invoices (the staff UI words it in RU/DE);
/// the request stays as it is, and the handler can hold or reject it.
fn erasure_blocked_by_open_business(open: &OpenBusiness) -> axum::response::Response {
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

/// A second open request of the same type for the patient (the register
/// keeps one per type).
fn open_privacy_request_exists() -> axum::response::Response {
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": "privacy_request_open_exists",
            "message": "An open privacy request of this type already exists",
        })),
    )
        .into_response()
}

/// Requests the data subject files themselves are executed only after a
/// recorded identity check for the types that disclose or delete the record
/// (Art. 12 Abs. 6 DSGVO): access, portability and erasure.
pub(crate) fn privacy_request_requires_identity_verification(
    source: &str,
    request_type: &str,
) -> bool {
    source == "patient_request" && matches!(request_type, "access" | "portability" | "erasure")
}

/// The reason of a rejection or revision, trimmed and bounded.
#[allow(clippy::result_large_err)]
fn decision_reason(value: Option<&str>) -> Result<Option<String>, axum::response::Response> {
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

#[derive(Deserialize, Default)]
pub(crate) struct PatientExportQuery {
    pub(crate) format: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PatientExportFormat {
    Json,
    Zip,
}

#[allow(clippy::result_large_err)]
pub(crate) fn parse_patient_export_format(
    raw: Option<&str>,
) -> Result<PatientExportFormat, axum::response::Response> {
    match raw.unwrap_or("json").trim().to_ascii_lowercase().as_str() {
        "" | "json" => Ok(PatientExportFormat::Json),
        "zip" => Ok(PatientExportFormat::Zip),
        _ => Err(err(
            StatusCode::BAD_REQUEST,
            "Unsupported export format. Use json or zip",
        )),
    }
}

#[allow(clippy::result_large_err)]
fn require_patient_export_section<T>(
    result: Result<T, sqlx::Error>,
    section: &'static str,
) -> Result<T, axum::response::Response> {
    result.map_err(|_| {
        tracing::error!(export_section = section, "patient export section failed");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to build complete patient export",
        )
    })
}

async fn export_patient_data(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    Query(query): Query<PatientExportQuery>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsEdit) {
        return e;
    }

    if let Err(e) = ensure_patient_visible(&state, &auth, patient_id).await {
        return e;
    }

    let format = match parse_patient_export_format(query.format.as_deref()) {
        Ok(value) => value,
        Err(resp) => return resp,
    };

    match export_patient_data_response(
        &state,
        patient_id,
        auth.user_id,
        format,
        PatientExportAudience::StaffHandler,
    )
    .await
    {
        Ok(response) => response,
        Err(resp) => resp,
    }
}

/// Who receives a patient data export (Art. 15 DSGVO).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PatientExportAudience {
    /// The staff member handling the access request (CEO, patient manager),
    /// who reviews the export before handing it over: it includes the
    /// staff-only internal notes of quotes and invoices, which are personal
    /// data about the patient too (owner 2026-10-12).
    StaffHandler,
    /// The patient's own download in the portal: no staff-only internal
    /// notes, which the patient never sees directly.
    PatientPortal,
}

impl PatientExportAudience {
    fn includes_internal_notes(self) -> bool {
        self == Self::StaffHandler
    }

    /// The login the patient's own download is limited to: it holds what that
    /// login sees in the portal (`actor_id` is the login there). The staff
    /// handler gets the whole file and reviews it before handing it over.
    fn portal_login(self, actor_id: Uuid) -> Option<Uuid> {
        (self == Self::PatientPortal).then_some(actor_id)
    }

    fn name(self) -> &'static str {
        match self {
            Self::StaffHandler => "staff_handler",
            Self::PatientPortal => "patient_portal",
        }
    }
}

/// Types closed to the patient's own download even with a share (QA
/// 2026-10-31): the AML/GwG evidence and what it holds about a risk (§ 47
/// GwG, no tipping-off) and a third party's files
/// ([`super::documents::OTHER_PERSON_DOCUMENT_ARTS`]). Compared with the
/// document's type, template and compliance kind.
pub(crate) const PORTAL_EXPORT_CLOSED_TYPES: [&str; 12] = [
    "enhanced_due_diligence",
    "gwg_identification",
    "lead_self_disclosure",
    "payer_self_disclosure",
    "patient_payer_statement",
    "payer_cost_estimate",
    "self_funds_proof",
    "relationship_proof",
    "representative_identity",
    "representative_authority",
    "payer_identity",
    "payer_funds_proof",
];

/// Document types that hold another person's data than the patient's (QA
/// 2026-11-13 F-B2, Art. 15 Abs. 4 DSGVO): the files of a representative and
/// of a third-party payer ([`super::documents::OTHER_PERSON_DOCUMENT_ARTS`]),
/// the payer's Selbstauskunft, the declaration on the third party's cost
/// coverage and the payer's copy of the cost estimate. Compared with the
/// document's type, template and compliance kind.
pub(crate) const OTHER_PERSON_EXPORT_TYPES: [&str; 7] = [
    "representative_identity",
    "representative_authority",
    "payer_identity",
    "payer_funds_proof",
    "payer_self_disclosure",
    "patient_payer_statement",
    "payer_cost_estimate",
];

/// A document of `documents d` that holds another person's data: one of
/// [`OTHER_PERSON_EXPORT_TYPES`], a cabinet or payer-link upload of such a
/// person, or a GwG sheet of the payer (person or organisation, with its
/// beneficial owners) or of a representative. A later version (a signed
/// scan, a replacement) counts like the document it replaces.
fn other_person_document_sql() -> String {
    let types = OTHER_PERSON_EXPORT_TYPES
        .iter()
        .map(|kind| format!("'{kind}'"))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        r#"(EXISTS (
               SELECT 1 FROM documents tp
               WHERE tp.id IN (d.id,
                               COALESCE(d.version_root_document_id, d.id),
                               COALESCE(d.replaces_document_id, d.id))
                 AND (lower(COALESCE(tp.art, '')) IN ({types})
                      OR COALESCE(tp.generated_template_id, '') IN ({types})
                      OR COALESCE(tp.compliance_kind, '') IN ({types})
                      OR ((COALESCE(tp.generated_template_id, '') = 'gwg_identification'
                           OR lower(COALESCE(tp.art, '')) = 'gwg_identification')
                          AND (COALESCE(tp.generated_bindings -> 'gwg_identification' ->> 'subject', '') = 'payer'
                               OR COALESCE(tp.generated_bindings -> 'gwg_identification' ->> 'subject', '') LIKE 'representative%'
                               OR (COALESCE(tp.generated_bindings -> 'gwg_identification' ->> 'form', '') = 'legal_entity'
                                   AND COALESCE(tp.generated_bindings -> 'gwg_identification' ->> 'subject', '') <> 'contract_partner'))))
           )
           OR EXISTS (
               SELECT 1 FROM lead_portal_uploads tpu
               WHERE tpu.document_id = d.id
                 AND tpu.kind IN ({types})
           ))"#
    )
}

/// The one selection of the documents of an Art. 15 export, for the staff
/// handler and the patient's own download alike (`documents d`, `$2` the
/// portal login or NULL for the staff handler, `$3`
/// [`PORTAL_EXPORT_CLOSED_TYPES`]). Neither export holds the content of
/// another person's document ([`other_person_document_sql`]): the staff
/// export names it as not included, the patient's download leaves it out.
/// The patient's own download is narrowed further
/// ([`portal_export_documents_sql`]).
fn export_documents_selection_sql() -> String {
    format!(
        "($2::uuid IS NULL OR (NOT {} AND ({})))",
        other_person_document_sql(),
        portal_export_documents_sql()
    )
}

/// The documents of the patient's own download (`documents d`, `$2` the login,
/// `$3` [`PORTAL_EXPORT_CLOSED_TYPES`]): the versions released to this login
/// and what it uploaded in the portal itself. A cabinet upload is not one of
/// them: that is the GwG file of the request, the payer's papers included.
fn portal_export_documents_sql() -> String {
    format!(
        r#"NOT (COALESCE(d.category, '') = 'compliance_aml'
                OR lower(COALESCE(d.art, '')) = ANY($3::text[])
                OR COALESCE(d.generated_template_id, '') = ANY($3::text[])
                OR COALESCE(d.compliance_kind, '') = ANY($3::text[]))
           AND ((d.uploaded_by = $2 AND d.ursprung = 'patient_portal')
                OR (d.visibility = 'patient_visible'
                    AND {}
                    AND EXISTS (
                        SELECT 1 FROM document_shares ds
                        WHERE ds.document_id = d.id
                          AND ds.shared_with_user_id = $2
                          AND ds.revoked_at IS NULL
                    )))"#,
        super::me::PORTAL_CURRENT_DOCUMENT_SQL
    )
}

/// What the patient's own download keeps (QA 2026-10-31). An allow-list on
/// purpose: a section or a field added to the export stays with the staff
/// handler until somebody decides the patient gets it. Staff notes, the
/// consents' context (it holds the staff note), the working tasks and
/// reminders, the AI analyses and the labels hidden from the patient
/// (`access_policies`) are not listed; nor is the staff clinical record: the
/// patient's download gets the medical record as the portal shows it instead
/// (`medical_record`, QA T6-07).
const PORTAL_EXPORT_FIELDS: [(&str, &[&str]); 14] = [
    // As the portal's privacy page shows it (no staff names or notes; built
    // so by `export_history`).
    (
        "consent_choice_history",
        &[
            "id",
            "chosen_at",
            "source",
            "source_label",
            "access_kind",
            "chosen_by_name",
            "recorded_how",
            "recorded_how_label",
            "options",
            "channels",
            "trusted_persons",
            "changes",
            "signed",
        ],
    ),
    (
        "patient",
        &[
            "id",
            "patient_id",
            "first_name",
            "last_name",
            "birth_date",
            "gender",
            "email",
            "phone_primary",
            "phone_secondary",
            "nationality",
            "citizenships",
            "residence_country",
            "address_supplement",
            "address_street",
            "address_zip",
            "address_city",
            "address_country",
            "languages",
            "insurance_type",
            "insurance_provider",
            "insurance_number",
            "is_active",
            "created_at",
            "updated_at",
        ],
    ),
    (
        "appointments",
        &[
            "id",
            "title",
            "date",
            "time_start",
            "time_end",
            "end_date",
            "type",
            "status",
            "location",
        ],
    ),
    (
        "cases",
        &["id", "case_id", "status", "hauptanfragegrund", "created_at"],
    ),
    (
        "orders",
        &["id", "order_number", "phase", "status", "created_at"],
    ),
    ("assignments", &["user_name", "role", "assigned_at"]),
    (
        "consents",
        &[
            "id",
            "consent_type",
            "granted",
            "granted_at",
            "expires_at",
            "revoked_at",
            "managed_by_name",
            "created_at",
        ],
    ),
    (
        "documents",
        &[
            "id",
            "order_id",
            "appointment_id",
            "auto_name",
            "original_filename",
            "art",
            "category",
            "status",
            "visibility",
            "is_medical",
            "mime_type",
            "file_size",
            "klinik",
            "ursprung",
            "version_number",
            "created_at",
            "updated_at",
        ],
    ),
    (
        "invoices",
        &[
            "id",
            "quote_id",
            "order_id",
            "invoice_number",
            "invoice_type",
            "status",
            "issued_at",
            "due_date",
            "total_net",
            "total_vat",
            "total_gross",
            "paid_amount",
            "paid_at",
            "line_items",
            "notes",
            "created_at",
            "updated_at",
        ],
    ),
    (
        "invoice_dunning_events",
        &[
            "id",
            "invoice_id",
            "level",
            "due_date_snapshot",
            "balance_due",
            "sent_at",
            "created_at",
        ],
    ),
    (
        "quotes",
        &[
            "id",
            "order_id",
            "quote_number",
            "status",
            "valid_until",
            "total_net",
            "total_vat",
            "total_gross",
            "paid_amount",
            "paid_at",
            "line_items",
            "created_at",
            "updated_at",
        ],
    ),
    (
        "messages",
        &[
            "id",
            "from_user",
            "from_user_name",
            "from_user_role",
            "to_user",
            "to_user_name",
            "to_user_role",
            "message",
            "is_read",
            "read_at",
            "created_at",
            "attachment_filename",
            "attachment_mime",
            "attachment_size",
            "redacted_at",
            "redaction_reason",
        ],
    ),
    // As `/me/recommendations` shows them, without the staff's outcome
    // tracking and notes.
    (
        "recommendations",
        &[
            "id",
            "title",
            "description",
            "recommendation_type",
            "due_at",
            "priority",
            "status",
            "recommended_on",
            "valid_from",
            "valid_to",
            "patient_decision",
            "decision_note",
            "decided_at",
            "created_at",
        ],
    ),
    // As `/me/feedback` shows it, without the staff's notes on it.
    (
        "feedback",
        &[
            "id",
            "appointment_id",
            "source",
            "status",
            "overall_score",
            "patient_manager_score",
            "interpreter_score",
            "concierge_score",
            "treatment_score",
            "doctor_score",
            "organization_score",
            "service_score",
            "infrastructure_score",
            "price_value_score",
            "treatment_success",
            "complication_reported",
            "nps_score",
            "comments",
            "improvement_notes",
            "submitted_at",
            "reviewed_at",
        ],
    ),
];

/// The export as the patient's own download: [`PORTAL_EXPORT_FIELDS`] of it.
fn narrow_export_for_patient(export: &Value) -> Value {
    let keep = |row: &Value, fields: &[&str]| -> Value {
        Value::Object(
            fields
                .iter()
                .filter_map(|field| Some(((*field).to_string(), row.get(*field)?.clone())))
                .collect(),
        )
    };
    let mut narrowed = serde_json::Map::new();
    for key in ["export_type", "exported_at", "exported_by"] {
        if let Some(value) = export.get(key) {
            narrowed.insert(key.to_string(), value.clone());
        }
    }
    for (section, fields) in PORTAL_EXPORT_FIELDS {
        let Some(value) = export.get(section) else {
            continue;
        };
        let value = match value.as_array() {
            Some(rows) => Value::Array(rows.iter().map(|row| keep(row, fields)).collect()),
            None => keep(value, fields),
        };
        narrowed.insert(section.to_string(), value);
    }
    Value::Object(narrowed)
}

/// What the staff export says about another person's document instead of its
/// name, notes and file (QA 2026-11-13 F-B2): its id, type and date only.
const OTHER_PERSON_DOCUMENT_NOTE: &str =
    "Dokument einer anderen Person – nicht enthalten / документ третьего лица — не включён";

fn other_person_document_entry(row: &sqlx::postgres::PgRow) -> Value {
    json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
        "art": row.try_get::<String, _>("art").unwrap_or_default(),
        "created_at": row
            .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
            .map(|value| value.to_rfc3339())
            .unwrap_or_default(),
        "other_person": true,
        "not_included": OTHER_PERSON_DOCUMENT_NOTE,
    })
}

/// Adds the staff-only `internal_note` of a quote or an invoice to its export
/// row for the staff handler of an access request; the patient's own download
/// shows the row as the portal does instead.
fn with_internal_note(
    mut item: Value,
    row: &sqlx::postgres::PgRow,
    audience: PatientExportAudience,
) -> Value {
    if audience.includes_internal_notes() {
        if let Some(object) = item.as_object_mut() {
            object.insert(
                "internal_note".to_string(),
                json!(
                    row.try_get::<Option<String>, _>("internal_note")
                        .unwrap_or_default()
                ),
            );
        }
    } else {
        super::invoices::redact_row_for_patient_export(&mut item, row);
    }
    item
}

/// The chat in the staff handler's export (QA 2026-10-31). A login's chat is
/// one conversation over every record it reaches, so only a login whose one
/// active record is this patient goes in; the chat of a guardian with another
/// child, an own record or an own request, or of a login whose access ended,
/// holds other people's data too: it is named for manual handling instead.
/// Returns the logins to export and the ones to handle by hand.
async fn load_patient_export_chat_logins(
    state: &AppState,
    patient_id: Uuid,
) -> Result<(Vec<Uuid>, Vec<Value>), axum::response::Response> {
    let rows = require_patient_export_section(
        sqlx::query(
            r#"SELECT u.id, u.name,
                      pa.revoked_at IS NULL
                      AND NOT EXISTS (
                          SELECT 1 FROM patient_assignments other
                          WHERE other.user_id = u.id
                            AND other.patient_id <> $1
                            AND other.revoked_at IS NULL
                      )
                      AND NOT EXISTS (
                          SELECT 1 FROM leads l
                          WHERE (l.portal_user_id = u.id
                                 OR EXISTS (
                                     SELECT 1 FROM lead_portal_access access
                                     WHERE access.lead_id = l.id
                                       AND access.user_id = u.id
                                       AND access.revoked_at IS NULL
                                 ))
                            AND l.qualification_status <> 'deleted'
                            AND l.converted_patient_id IS DISTINCT FROM $1
                            AND l.prospect_patient_id IS DISTINCT FROM $1
                            AND l.repeat_patient_id IS DISTINCT FROM $1
                      ) AS only_this_patient,
                      (SELECT count(*) FROM direct_messages dm
                       WHERE (dm.from_user = u.id OR dm.to_user = u.id)
                         AND dm.patient_id IS NULL) AS message_count
               FROM patient_assignments pa
               JOIN users u ON u.id = pa.user_id
               WHERE pa.patient_id = $1
                 AND u.role = 'patient'"#,
        )
        .bind(patient_id)
        .fetch_all(&state.db)
        .await,
        "patient_users",
    )?;
    let mut logins = Vec::new();
    let mut manual_review = Vec::new();
    for row in rows {
        let user_id =
            require_patient_export_section(row.try_get::<Uuid, _>("id"), "patient_users_decode")?;
        if row.try_get::<bool, _>("only_this_patient").unwrap_or(false) {
            logins.push(user_id);
            continue;
        }
        let message_count = row.try_get::<i64, _>("message_count").unwrap_or(0);
        if message_count > 0 {
            manual_review.push(json!({
                "user_id": user_id,
                "user_name": row.try_get::<String, _>("name").unwrap_or_default(),
                "message_count": message_count,
            }));
        }
    }
    Ok((logins, manual_review))
}

pub(crate) async fn build_patient_export_payload(
    state: &AppState,
    patient_id: Uuid,
    actor_id: Uuid,
    audience: PatientExportAudience,
) -> Result<Value, axum::response::Response> {
    let patient = sqlx::query!(
        r#"SELECT id, patient_id, first_name, last_name, birth_date, gender, email,
                  phone_primary, phone_secondary, nationality, languages, functional_labels,
                  insurance_type, insurance_provider, insurance_number,
                  notes, is_active, created_at, updated_at
           FROM patients WHERE id = $1"#,
        patient_id
    )
    .fetch_optional(&state.db)
    .await;

    let patient = require_patient_export_section(patient, "patient")?
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "Patient not found"))?;
    // The address and the citizenships belong to the copy as well (QA T6-07).
    let patient_residence = require_patient_export_section(
        sqlx::query_scalar::<_, Value>(
            r#"SELECT jsonb_build_object(
                   'address_supplement', address_supplement,
                   'address_street', address_street,
                   'address_zip', address_zip,
                   'address_city', address_city,
                   'address_country', address_country,
                   'residence_country', residence_country,
                   'citizenships', COALESCE(to_jsonb(citizenships), '[]'::jsonb))
               FROM patients WHERE id = $1"#,
        )
        .bind(patient_id)
        .fetch_one(&state.db)
        .await,
        "patient",
    )?;

    let portal_login = audience.portal_login(actor_id);
    let portal = portal_login.is_some();

    let appointments = require_patient_export_section(sqlx::query!(
        "SELECT id, title, date, time_start, time_end, appointment_type, status, location, notes, end_date FROM appointments WHERE patient_id = $1 ORDER BY date DESC",
        patient_id
    ).fetch_all(&state.db).await, "appointments")?;
    // The portal's own download lists the appointments the portal shows: a
    // planned visit not yet released to the patient stays out of it (owner
    // decision 2026-11-02); the staff export keeps every row.
    let unreleased_appointment_ids: std::collections::HashSet<Uuid> = if portal {
        require_patient_export_section(
            sqlx::query_scalar::<_, Uuid>(
                "SELECT id FROM appointments WHERE patient_id = $1 AND portal_released_at IS NULL",
            )
            .bind(patient_id)
            .fetch_all(&state.db)
            .await,
            "appointments",
        )?
        .into_iter()
        .collect()
    } else {
        std::collections::HashSet::new()
    };

    let cases =require_patient_export_section(sqlx::query(
        "SELECT id, case_id, status, hauptanfragegrund, intake_snapshot, notes, created_at FROM cases WHERE patient_id = $1 ORDER BY created_at DESC",
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await, "cases")?;

    let orders = require_patient_export_section(sqlx::query!(
        "SELECT id, order_number, phase, status, notes, created_at FROM orders WHERE patient_id = $1 ORDER BY created_at DESC",
        patient_id
    ).fetch_all(&state.db).await, "orders")?;

    let assignments = require_patient_export_section(sqlx::query!(
        r#"SELECT pa.user_id, u.name AS "user_name!", u.role AS "role!", pa.assigned_at
           FROM patient_assignments pa JOIN users u ON u.id = pa.user_id WHERE pa.patient_id = $1 AND pa.revoked_at IS NULL"#,
        patient_id
    ).fetch_all(&state.db).await, "assignments")?;

    let consents = require_patient_export_section(sqlx::query(
        r#"SELECT cr.id, cr.consent_type, cr.granted, cr.granted_at, cr.expires_at, cr.revoked_at,
                  cr.context, cr.created_at, u.name AS managed_by_name
           FROM consent_records cr
           JOIN users u ON u.id = cr.user_id
           WHERE cr.patient_id = $1
           ORDER BY cr.created_at DESC"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await, "consents")?;

    let documents = require_patient_export_section(
        sqlx::query(sqlx::AssertSqlSafe(format!(
            r#"SELECT d.id, d.order_id, d.appointment_id, d.auto_name, d.original_filename, d.art,
                  d.category, d.status, d.visibility, d.is_medical, d.mime_type, d.file_size,
                  d.klinik, d.ursprung, d.notes, d.version_number, d.created_at, d.updated_at,
                  {} AS other_person
           FROM documents d
           WHERE d.patient_id = $1
             AND {}
           ORDER BY d.created_at DESC"#,
            other_person_document_sql(),
            export_documents_selection_sql()
        )))
        .bind(patient_id)
        .bind(portal_login)
        .bind(&PORTAL_EXPORT_CLOSED_TYPES[..])
        .fetch_all(&state.db)
        .await,
        "documents",
    )?;

    // The patient's own download lists an invoice as the portal does: issued,
    // not hidden from the patient (QA 2026-10-31).
    let invoices = require_patient_export_section(
        sqlx::query(
            r#"SELECT id, quote_id, order_id, invoice_number, invoice_type, status, issued_at,
                  due_date, total_net, total_vat, total_gross, paid_amount, paid_at,
                  line_items, notes, internal_note, created_at, updated_at,
                  portal_visible, hide_amounts_from_patient, line_items_visible_to_patient,
                  pdf_visible_to_patient
           FROM invoices
           WHERE patient_id = $1
             AND ($2::boolean = false OR (released_at IS NOT NULL AND portal_visible = true))
           ORDER BY issued_at DESC, created_at DESC"#,
        )
        .bind(patient_id)
        .bind(portal)
        .fetch_all(&state.db)
        .await,
        "invoices",
    )?;

    let invoice_dunning_events = require_patient_export_section(
        sqlx::query(
            r#"SELECT ide.id, ide.invoice_id, ide.level, ide.note, ide.due_date_snapshot,
                  ide.balance_due, ide.sent_at, ide.created_at
           FROM invoice_dunning_events ide
           JOIN invoices i ON i.id = ide.invoice_id
           WHERE i.patient_id = $1
             AND ($2::boolean = false
                  OR (i.released_at IS NOT NULL AND i.portal_visible = true
                      AND i.hide_amounts_from_patient = false
                      AND i.pdf_visible_to_patient = true))
           ORDER BY ide.sent_at DESC, ide.created_at DESC"#,
        )
        .bind(patient_id)
        .bind(portal)
        .fetch_all(&state.db)
        .await,
        "invoice_dunning_events",
    )?;

    // The portal has no quote of its own: the patient's download holds the
    // ones sent, without the amounts of an order whose invoice hides them
    // (a third party pays for a minor) (QA 2026-10-31). The columns below let
    // the row go through the invoice redaction.
    let quotes = require_patient_export_section(
        sqlx::query(
            r#"SELECT q.id, q.order_id, q.quote_number, q.status, q.valid_until,
                  q.total_net, q.total_vat, q.total_gross, q.paid_amount, q.paid_at,
                  q.line_items, q.notes, q.internal_note, q.created_at, q.updated_at,
                  true AS portal_visible,
                  EXISTS (
                      SELECT 1 FROM invoices hidden
                      WHERE hidden.order_id = q.order_id
                        AND (hidden.hide_amounts_from_patient OR NOT hidden.portal_visible)
                  ) AS hide_amounts_from_patient,
                  true AS line_items_visible_to_patient,
                  true AS pdf_visible_to_patient
           FROM quotes q
           JOIN orders o ON o.id = q.order_id
           WHERE o.patient_id = $1
             AND ($2::boolean = false OR q.status IN ('sent', 'accepted', 'rejected', 'expired'))
           ORDER BY q.created_at DESC"#,
        )
        .bind(patient_id)
        .bind(portal)
        .fetch_all(&state.db)
        .await,
        "quotes",
    )?;

    let tasks = require_patient_export_section(
        sqlx::query(
            r#"SELECT DISTINCT t.id, t.title, t.description, t.assigned_to, t.assigned_by,
                  t.patient_id, t.order_id, t.appointment_id, t.due_date, t.priority,
                  t.status, t.completed_at, t.created_at, t.updated_at,
                  assignee.name AS assigned_to_name,
                  creator.name AS assigned_by_name
           FROM tasks t
           LEFT JOIN users assignee ON assignee.id = t.assigned_to
           LEFT JOIN users creator ON creator.id = t.assigned_by
           WHERE t.patient_id = $1
              OR t.order_id IN (SELECT id FROM orders WHERE patient_id = $1)
              OR t.appointment_id IN (SELECT id FROM appointments WHERE patient_id = $1)
           ORDER BY t.created_at DESC"#,
        )
        .bind(patient_id)
        .fetch_all(&state.db)
        .await,
        "tasks",
    )?;

    let reminders = require_patient_export_section(
        sqlx::query(
            r#"SELECT r.id, r.appointment_id, r.user_id, r.remind_at, r.title, r.description,
                  r.is_completed, r.completed_at, r.created_at,
                  u.name AS user_name,
                  a.title AS appointment_title,
                  a.date AS appointment_date
           FROM reminders r
           JOIN appointments a ON a.id = r.appointment_id
           LEFT JOIN users u ON u.id = r.user_id
           WHERE a.patient_id = $1
           ORDER BY r.remind_at DESC, r.created_at DESC"#,
        )
        .bind(patient_id)
        .fetch_all(&state.db)
        .await,
        "reminders",
    )?;

    // The patient's own download holds the chat of the login that asks, never
    // the other parent's (QA 2026-10-31).
    let (patient_user_ids, messages_manual_review) = match portal_login {
        Some(login) => (vec![login], Vec::new()),
        None => load_patient_export_chat_logins(state, patient_id).await?,
    };

    let messages = if portal_login.is_some() {
        // Portal Art. 15 export: only this login's own thread scoped to this
        // child (never another child's messages on a multi-child guardian).
        require_patient_export_section(
            sqlx::query(
                r#"SELECT dm.id, dm.from_user, dm.to_user, dm.message, dm.message_ciphertext,
                      dm.message_nonce, dm.encryption_key_id, dm.is_read, dm.read_at, dm.created_at,
                      dm.attachment_filename, dm.attachment_mime, dm.attachment_size,
                      dm.redacted_at, dm.redaction_reason,
                      fu.name AS from_user_name, fu.role AS from_user_role,
                      tu.name AS to_user_name, tu.role AS to_user_role
               FROM direct_messages dm
               LEFT JOIN users fu ON fu.id = dm.from_user
               LEFT JOIN users tu ON tu.id = dm.to_user
               WHERE (dm.from_user = ANY($1::uuid[]) OR dm.to_user = ANY($1::uuid[]))
                 AND (dm.patient_id IS NULL OR dm.patient_id = $2)
               ORDER BY dm.created_at DESC"#,
            )
            .bind(&patient_user_ids)
            .bind(patient_id)
            .fetch_all(&state.db)
            .await,
            "messages",
        )?
    } else {
        // Admin Art. 15 export: all messages explicitly tagged with this
        // patient_id (even for multi-child guardians) plus legacy NULL-tagged
        // messages belonging solely to this patient's logins.
        require_patient_export_section(
            sqlx::query(
                r#"SELECT dm.id, dm.from_user, dm.to_user, dm.message, dm.message_ciphertext,
                      dm.message_nonce, dm.encryption_key_id, dm.is_read, dm.read_at, dm.created_at,
                      dm.attachment_filename, dm.attachment_mime, dm.attachment_size,
                      dm.redacted_at, dm.redaction_reason,
                      fu.name AS from_user_name, fu.role AS from_user_role,
                      tu.name AS to_user_name, tu.role AS to_user_role
               FROM direct_messages dm
               LEFT JOIN users fu ON fu.id = dm.from_user
               LEFT JOIN users tu ON tu.id = dm.to_user
               WHERE dm.patient_id = $2
                  OR (dm.patient_id IS NULL
                      AND (dm.from_user = ANY($1::uuid[]) OR dm.to_user = ANY($1::uuid[])))
               ORDER BY dm.created_at DESC"#,
            )
            .bind(&patient_user_ids)
            .bind(patient_id)
            .fetch_all(&state.db)
            .await,
            "messages",
        )?
    };

    // The clinical record, the recommendations and the feedback belong to the
    // copy too (QA 2026-11-01). The patient's download keeps what the portal
    // shows: published recommendations and the listed fields.
    let clinical_record = if portal {
        Value::Null
    } else {
        require_patient_export_section(
            super::patients::load_patient_clinical_record_export(state, patient_id).await,
            "clinical_record",
        )?
    };

    let recommendations = require_patient_export_section(
        sqlx::query_scalar::<_, Value>(
            r#"SELECT to_jsonb(r) - 'patient_id'
           FROM patient_recommendations r
           WHERE r.patient_id = $1
             AND ($2::boolean = false OR r.portal_visible = true)
           ORDER BY r.created_at DESC"#,
        )
        .bind(patient_id)
        .bind(portal)
        .fetch_all(&state.db)
        .await,
        "recommendations",
    )?;

    let feedback = require_patient_export_section(
        sqlx::query_scalar::<_, Value>(
            r#"SELECT to_jsonb(f) - 'patient_id'
           FROM patient_feedback_forms f
           WHERE f.patient_id = $1
           ORDER BY f.submitted_at DESC, f.created_at DESC"#,
        )
        .bind(patient_id)
        .fetch_all(&state.db)
        .await,
        "feedback",
    )?;

    let medication_evidence_reviews = require_patient_export_section(
        sqlx::query(
            r#"SELECT request.id, request.status, request.requested_by,
                  request.requested_at, request.completed_at,
                  bundle.id AS bundle_id, bundle.bundle_version,
                  bundle.intelligence_fingerprint, bundle.evidence_snapshot,
                  bundle.created_at AS bundle_created_at,
                  draft.id AS draft_id, draft.status AS draft_status,
                  draft.evidence_summary, draft.verification_questions,
                  draft.limitations, draft.citation_refs,
                  draft.created_at AS draft_created_at
           FROM medication_evidence_review_requests request
           JOIN medication_evidence_bundles bundle ON bundle.id = request.bundle_id
           LEFT JOIN medication_evidence_review_drafts draft ON draft.request_id = request.id
           WHERE request.patient_id = $1
           ORDER BY request.requested_at DESC, request.id DESC"#,
        )
        .bind(patient_id)
        .fetch_all(&state.db)
        .await,
        "medication_evidence_reviews",
    )?;

    let medication_ai_analyses = require_patient_export_section(
        sqlx::query(
            r#"SELECT id, review_id, bundle_id, status, provider_kind, provider_model,
                  input_schema_version, prompt_version, input_fingerprint,
                  requested_by, requested_at, started_at, completed_at,
                  output_json, output_fingerprint, provider_response_id,
                  provider_response_model, error_code, updated_at
           FROM medication_ai_analyses
           WHERE patient_id = $1
           ORDER BY requested_at DESC, id DESC"#,
        )
        .bind(patient_id)
        .fetch_all(&state.db)
        .await,
        "medication_ai_analyses",
    )?;

    let medication_ai_analysis_events = require_patient_export_section(
        sqlx::query(
            r#"SELECT event.id, event.analysis_id, event.from_status, event.to_status,
                  event.reason_code, event.actor_id, event.created_at
           FROM medication_ai_analysis_events event
           JOIN medication_ai_analyses analysis ON analysis.id = event.analysis_id
           WHERE analysis.patient_id = $1
           ORDER BY event.created_at, event.id"#,
        )
        .bind(patient_id)
        .fetch_all(&state.db)
        .await,
        "medication_ai_analysis_events",
    )?;

    let medication_evidence_reviews = require_patient_export_section(
        medication_evidence_reviews
            .into_iter()
            .map(|row| -> Result<Value, sqlx::Error> {
                let completed_at: Option<chrono::DateTime<chrono::Utc>> =
                    row.try_get("completed_at")?;
                let draft_id: Option<Uuid> = row.try_get("draft_id")?;
                let draft_status: Option<String> = row.try_get("draft_status")?;
                let evidence_summary: Option<Value> = row.try_get("evidence_summary")?;
                let verification_questions: Option<Value> =
                    row.try_get("verification_questions")?;
                let limitations: Option<Value> = row.try_get("limitations")?;
                let citation_refs: Option<Value> = row.try_get("citation_refs")?;
                let draft_created_at: Option<chrono::DateTime<chrono::Utc>> =
                    row.try_get("draft_created_at")?;
                Ok(json!({
                    "id": row.try_get::<Uuid, _>("id")?,
                    "status": row.try_get::<String, _>("status")?,
                    "requested_by": row.try_get::<Uuid, _>("requested_by")?,
                    "requested_at": row
                        .try_get::<chrono::DateTime<chrono::Utc>, _>("requested_at")?
                        .to_rfc3339(),
                    "completed_at": completed_at.map(|value| value.to_rfc3339()),
                    "bundle": {
                        "id": row.try_get::<Uuid, _>("bundle_id")?,
                        "version": row.try_get::<String, _>("bundle_version")?,
                        "intelligence_fingerprint": row.try_get::<String, _>("intelligence_fingerprint")?,
                        "evidence_snapshot": row.try_get::<Value, _>("evidence_snapshot")?,
                        "created_at": row
                            .try_get::<chrono::DateTime<chrono::Utc>, _>("bundle_created_at")?
                            .to_rfc3339(),
                    },
                    "draft": draft_id.map(|draft_id| json!({
                        "id": draft_id,
                        "status": draft_status,
                        "evidence_summary": evidence_summary,
                        "verification_questions": verification_questions,
                        "limitations": limitations,
                        "citation_refs": citation_refs,
                        "created_at": draft_created_at.map(|value| value.to_rfc3339()),
                    })),
                }))
            })
            .collect::<Result<Vec<_>, _>>(),
        "medication_evidence_reviews_decode",
    )?;

    let medication_ai_analyses = require_patient_export_section(
        medication_ai_analyses
            .into_iter()
            .map(|row| -> Result<Value, sqlx::Error> {
                let started_at: Option<chrono::DateTime<chrono::Utc>> =
                    row.try_get("started_at")?;
                let completed_at: Option<chrono::DateTime<chrono::Utc>> =
                    row.try_get("completed_at")?;
                Ok(json!({
                    "id": row.try_get::<Uuid, _>("id")?,
                    "review_id": row.try_get::<Uuid, _>("review_id")?,
                    "bundle_id": row.try_get::<Uuid, _>("bundle_id")?,
                    "status": row.try_get::<String, _>("status")?,
                    "provider_kind": row.try_get::<String, _>("provider_kind")?,
                    "provider_model": row.try_get::<String, _>("provider_model")?,
                    "input_schema_version": row.try_get::<String, _>("input_schema_version")?,
                    "prompt_version": row.try_get::<String, _>("prompt_version")?,
                    "input_fingerprint": row.try_get::<String, _>("input_fingerprint")?,
                    "requested_by": row.try_get::<Uuid, _>("requested_by")?,
                    "requested_at": row
                        .try_get::<chrono::DateTime<chrono::Utc>, _>("requested_at")?
                        .to_rfc3339(),
                    "started_at": started_at.map(|value| value.to_rfc3339()),
                    "completed_at": completed_at.map(|value| value.to_rfc3339()),
                    "output": row.try_get::<Option<Value>, _>("output_json")?,
                    "output_fingerprint": row.try_get::<Option<String>, _>("output_fingerprint")?,
                    "provider_response_id": row.try_get::<Option<String>, _>("provider_response_id")?,
                    "provider_response_model": row.try_get::<Option<String>, _>("provider_response_model")?,
                    "error_code": row.try_get::<Option<String>, _>("error_code")?,
                    "updated_at": row
                        .try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at")?
                        .to_rfc3339(),
                }))
            })
            .collect::<Result<Vec<_>, _>>(),
        "medication_ai_analyses_decode",
    )?;

    let medication_ai_analysis_events = require_patient_export_section(
        medication_ai_analysis_events
            .into_iter()
            .map(|row| -> Result<Value, sqlx::Error> {
                Ok(json!({
                    "id": row.try_get::<Uuid, _>("id")?,
                    "analysis_id": row.try_get::<Uuid, _>("analysis_id")?,
                    "from_status": row.try_get::<Option<String>, _>("from_status")?,
                    "to_status": row.try_get::<String, _>("to_status")?,
                    "reason_code": row.try_get::<String, _>("reason_code")?,
                    "actor_id": row.try_get::<Option<Uuid>, _>("actor_id")?,
                    "created_at": row
                        .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")?
                        .to_rfc3339(),
                }))
            })
            .collect::<Result<Vec<_>, _>>(),
        "medication_ai_analysis_events_decode",
    )?;
    // Who changed the consent options and the trusted persons when (owner
    // 2026-11-16); the patient's own download without staff names and notes.
    let consent_choice_history = require_patient_export_section(
        crate::consent_choices::patient::export_history(&state.db, patient_id, !portal).await,
        "consent_choice_history",
    )?;

    let mut export = serde_json::json!({
        "export_type": "DSGVO Art. 15 - Right of Access",
        "exported_at": chrono::Utc::now(),
        "exported_by": actor_id,
        "patient": {
            "id": patient.id, "patient_id": patient.patient_id,
            "first_name": patient.first_name, "last_name": patient.last_name,
            "birth_date": patient.birth_date, "gender": patient.gender,
            "email": patient.email, "phone_primary": patient.phone_primary,
            "phone_secondary": patient.phone_secondary,
            "nationality": patient.nationality, "languages": patient.languages,
            "functional_labels": patient.functional_labels,
            "insurance_type": patient.insurance_type,
            "insurance_provider": patient.insurance_provider,
            "insurance_number": patient.insurance_number,
            "notes": patient.notes, "is_active": patient.is_active,
            "created_at": patient.created_at, "updated_at": patient.updated_at,
        },
        // An internal appointment never reaches the portal.
        "appointments": appointments.into_iter().filter(|a| !portal || (a.appointment_type != "internal" && !unreleased_appointment_ids.contains(&a.id))).map(|a| serde_json::json!({
            "id": a.id, "title": a.title, "date": a.date,
            "time_start": a.time_start, "time_end": a.time_end,
            "end_date": a.end_date,
            "type": a.appointment_type, "status": a.status,
            "location": a.location, "notes": a.notes,
        })).collect::<Vec<_>>(),
        "cases": cases.into_iter().map(|c| serde_json::json!({
            "id": c.try_get::<uuid::Uuid, _>("id").unwrap_or_default(),
            "case_id": c.try_get::<String, _>("case_id").unwrap_or_default(),
            "status": c.try_get::<String, _>("status").unwrap_or_default(),
            "hauptanfragegrund": c.try_get::<Option<String>, _>("hauptanfragegrund").unwrap_or_default(),
            "intake_snapshot": c.try_get::<Option<serde_json::Value>, _>("intake_snapshot").unwrap_or_default(),
            "notes": c.try_get::<Option<String>, _>("notes").unwrap_or_default(),
            "created_at": c.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").ok(),
        })).collect::<Vec<_>>(),
        "orders": orders.into_iter().map(|o| serde_json::json!({
            "id": o.id, "order_number": o.order_number, "phase": o.phase,
            "status": o.status, "notes": o.notes, "created_at": o.created_at,
        })).collect::<Vec<_>>(),
        "assignments": assignments.into_iter().map(|a| serde_json::json!({
            "user_id": a.user_id, "user_name": a.user_name,
            "role": a.role, "assigned_at": a.assigned_at,
        })).collect::<Vec<_>>(),
        "consents": consents.into_iter().map(|row| serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
            "consent_type": row.try_get::<String, _>("consent_type").unwrap_or_default(),
            "granted": row.try_get::<bool, _>("granted").unwrap_or(false),
            "granted_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("granted_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "expires_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("expires_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "revoked_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("revoked_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "managed_by_name": row.try_get::<String, _>("managed_by_name").unwrap_or_default(),
            "context": row.try_get::<Option<serde_json::Value>, _>("context").unwrap_or_default(),
            "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        })).collect::<Vec<_>>(),
        "documents": documents.into_iter().map(|row| if row.try_get::<bool, _>("other_person").unwrap_or(true) {
            other_person_document_entry(&row)
        } else { serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
            "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
            "appointment_id": row.try_get::<Option<Uuid>, _>("appointment_id").unwrap_or_default(),
            "auto_name": row.try_get::<String, _>("auto_name").unwrap_or_default(),
            "original_filename": row.try_get::<Option<String>, _>("original_filename").unwrap_or_default(),
            "art": row.try_get::<String, _>("art").unwrap_or_default(),
            "category": row.try_get::<Option<String>, _>("category").unwrap_or_default(),
            "status": row.try_get::<String, _>("status").unwrap_or_default(),
            "visibility": row.try_get::<String, _>("visibility").unwrap_or_default(),
            "is_medical": row.try_get::<bool, _>("is_medical").unwrap_or(false),
            "mime_type": row.try_get::<Option<String>, _>("mime_type").unwrap_or_default(),
            "file_size": row.try_get::<Option<i64>, _>("file_size").unwrap_or_default(),
            "klinik": row.try_get::<Option<String>, _>("klinik").unwrap_or_default(),
            "ursprung": row.try_get::<Option<String>, _>("ursprung").unwrap_or_default(),
            "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
            "version_number": row.try_get::<i32, _>("version_number").unwrap_or(1),
            "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        })}).collect::<Vec<_>>(),
        "invoices": invoices.into_iter().map(|row| with_internal_note(serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
            "quote_id": row.try_get::<Option<Uuid>, _>("quote_id").unwrap_or_default(),
            "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
            "invoice_number": row.try_get::<String, _>("invoice_number").unwrap_or_default(),
            "invoice_type": row.try_get::<String, _>("invoice_type").unwrap_or_default(),
            "status": row.try_get::<String, _>("status").unwrap_or_default(),
            "issued_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("issued_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            "due_date": row.try_get::<Option<chrono::NaiveDate>, _>("due_date").unwrap_or_default().map(|value| value.to_string()),
            "total_net": row.try_get::<rust_decimal::Decimal, _>("total_net").unwrap_or_default().to_string(),
            "total_vat": row.try_get::<rust_decimal::Decimal, _>("total_vat").unwrap_or_default().to_string(),
            "total_gross": row.try_get::<rust_decimal::Decimal, _>("total_gross").unwrap_or_default().to_string(),
            "paid_amount": row.try_get::<rust_decimal::Decimal, _>("paid_amount").unwrap_or_default().to_string(),
            "paid_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("paid_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "line_items": row.try_get::<serde_json::Value, _>("line_items").unwrap_or_else(|_| serde_json::json!([])),
            "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
            "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        }), &row, audience)).collect::<Vec<_>>(),
        "invoice_dunning_events": invoice_dunning_events.into_iter().map(|row| serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
            "invoice_id": row.try_get::<Uuid, _>("invoice_id").unwrap_or_else(|_| Uuid::nil()),
            "level": row.try_get::<String, _>("level").unwrap_or_default(),
            "note": row.try_get::<Option<String>, _>("note").unwrap_or_default(),
            "due_date_snapshot": row.try_get::<Option<chrono::NaiveDate>, _>("due_date_snapshot").unwrap_or_default().map(|value| value.to_string()),
            "balance_due": row.try_get::<rust_decimal::Decimal, _>("balance_due").unwrap_or_default().to_string(),
            "sent_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("sent_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        })).collect::<Vec<_>>(),
        "quotes": quotes.into_iter().map(|row| with_internal_note(serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
            "order_id": row.try_get::<Uuid, _>("order_id").unwrap_or_else(|_| Uuid::nil()),
            "quote_number": row.try_get::<String, _>("quote_number").unwrap_or_default(),
            "status": row.try_get::<String, _>("status").unwrap_or_default(),
            "valid_until": row.try_get::<Option<chrono::NaiveDate>, _>("valid_until").unwrap_or_default().map(|value| value.to_string()),
            "total_net": row.try_get::<rust_decimal::Decimal, _>("total_net").unwrap_or_default().to_string(),
            "total_vat": row.try_get::<rust_decimal::Decimal, _>("total_vat").unwrap_or_default().to_string(),
            "total_gross": row.try_get::<rust_decimal::Decimal, _>("total_gross").unwrap_or_default().to_string(),
            "paid_amount": row.try_get::<rust_decimal::Decimal, _>("paid_amount").unwrap_or_default().to_string(),
            "paid_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("paid_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "line_items": row.try_get::<serde_json::Value, _>("line_items").unwrap_or_else(|_| serde_json::json!([])),
            "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
            "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        }), &row, audience)).collect::<Vec<_>>(),
        "tasks": tasks.into_iter().map(|row| serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
            "title": row.try_get::<String, _>("title").unwrap_or_default(),
            "description": row.try_get::<Option<String>, _>("description").unwrap_or_default(),
            "assigned_to": row.try_get::<Uuid, _>("assigned_to").unwrap_or_else(|_| Uuid::nil()),
            "assigned_to_name": row.try_get::<Option<String>, _>("assigned_to_name").unwrap_or_default(),
            "assigned_by": row.try_get::<Uuid, _>("assigned_by").unwrap_or_else(|_| Uuid::nil()),
            "assigned_by_name": row.try_get::<Option<String>, _>("assigned_by_name").unwrap_or_default(),
            "patient_id": row.try_get::<Option<Uuid>, _>("patient_id").unwrap_or_default(),
            "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
            "appointment_id": row.try_get::<Option<Uuid>, _>("appointment_id").unwrap_or_default(),
            "due_date": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("due_date").unwrap_or_default().map(|value| value.to_rfc3339()),
            "priority": row.try_get::<String, _>("priority").unwrap_or_default(),
            "status": row.try_get::<String, _>("status").unwrap_or_default(),
            "completed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("completed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        })).collect::<Vec<_>>(),
        "reminders": reminders.into_iter().map(|row| serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
            "appointment_id": row.try_get::<Option<Uuid>, _>("appointment_id").unwrap_or_default(),
            "user_id": row.try_get::<Uuid, _>("user_id").unwrap_or_else(|_| Uuid::nil()),
            "user_name": row.try_get::<Option<String>, _>("user_name").unwrap_or_default(),
            "appointment_title": row.try_get::<Option<String>, _>("appointment_title").unwrap_or_default(),
            "appointment_date": row.try_get::<Option<chrono::NaiveDate>, _>("appointment_date").unwrap_or_default().map(|value| value.to_string()),
            "remind_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("remind_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            "title": row.try_get::<String, _>("title").unwrap_or_default(),
            "description": row.try_get::<Option<String>, _>("description").unwrap_or_default(),
            "is_completed": row.try_get::<bool, _>("is_completed").unwrap_or(false),
            "completed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("completed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        })).collect::<Vec<_>>(),
        "messages": messages.into_iter().map(|row| {
            let ciphertext = row.try_get::<Option<Vec<u8>>, _>("message_ciphertext").ok().flatten();
            let nonce = row.try_get::<Option<Vec<u8>>, _>("message_nonce").ok().flatten();
            let key_id = row
                .try_get::<Option<String>, _>("encryption_key_id")
                .ok()
                .flatten()
                .unwrap_or_else(|| crate::crypto::LEGACY_KEY_ID.to_string());
            let legacy_plain = row.try_get::<Option<String>, _>("message").unwrap_or_default();
            let from_user = row.try_get::<Uuid, _>("from_user").unwrap_or_else(|_| Uuid::nil());
            let to_user = row.try_get::<Uuid, _>("to_user").unwrap_or_else(|_| Uuid::nil());
            let body_aad = super::messages::message_body_aad(from_user, to_user);
            let message = match (ciphertext, nonce) {
                (Some(ciphertext), Some(nonce)) => state
                    .message_keys
                    .decrypt_to_string_aad(
                        &key_id,
                        crate::crypto::Domain::DirectMessages,
                        body_aad.as_bytes(),
                        &ciphertext,
                        &nonce,
                    )
                    .unwrap_or_else(|_| "[decryption failed]".to_string()),
                _ => legacy_plain.unwrap_or_default(),
            };
            serde_json::json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                "from_user": row.try_get::<Uuid, _>("from_user").unwrap_or_else(|_| Uuid::nil()),
                "from_user_name": row.try_get::<Option<String>, _>("from_user_name").unwrap_or_default(),
                "from_user_role": row.try_get::<Option<String>, _>("from_user_role").unwrap_or_default(),
                "to_user": row.try_get::<Uuid, _>("to_user").unwrap_or_else(|_| Uuid::nil()),
                "to_user_name": row.try_get::<Option<String>, _>("to_user_name").unwrap_or_default(),
                "to_user_role": row.try_get::<Option<String>, _>("to_user_role").unwrap_or_default(),
                "message": message,
                "is_read": row.try_get::<bool, _>("is_read").unwrap_or(false),
                "read_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("read_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                "attachment_filename": row.try_get::<Option<String>, _>("attachment_filename").unwrap_or_default(),
                "attachment_mime": row.try_get::<Option<String>, _>("attachment_mime").unwrap_or_default(),
                "attachment_size": row.try_get::<Option<i64>, _>("attachment_size").unwrap_or_default(),
                "redacted_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("redacted_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                "redaction_reason": row.try_get::<Option<String>, _>("redaction_reason").unwrap_or_default(),
            })
        }).collect::<Vec<_>>(),
        "messages_manual_review": messages_manual_review,
        "clinical_record": clinical_record,
        "recommendations": recommendations,
        "feedback": feedback,
        "medication_evidence_reviews": medication_evidence_reviews,
        "medication_ai_analyses": medication_ai_analyses,
        "medication_ai_analysis_events": medication_ai_analysis_events,
        "consent_choice_history": consent_choice_history,
    });
    if let (Some(fields), Value::Object(residence)) = (
        export.get_mut("patient").and_then(Value::as_object_mut),
        patient_residence,
    ) {
        fields.extend(residence);
    }
    // The patient's own download carries the medical record as the portal
    // shows it (`GET /me/clinical`, owner decision 2026-11-28), never the
    // staff copy above (QA T6-07).
    let portal_medical_record = if portal {
        Some(super::me_clinical::portal_clinical_view(state, patient_id).await?)
    } else {
        None
    };

    state.audit_sender.try_send(audit::domain_event(
        "dsgvo_data_export",
        Some(actor_id),
        "patient",
        Some(patient_id),
        json!({
            "article": "Art. 15",
            "audience": audience.name(),
            "internal_notes_included": audience.includes_internal_notes(),
        }),
    ));

    Ok(match audience {
        PatientExportAudience::StaffHandler => export,
        PatientExportAudience::PatientPortal => {
            let mut narrowed = narrow_export_for_patient(&export);
            if let (Some(fields), Some(record)) = (narrowed.as_object_mut(), portal_medical_record)
            {
                fields.insert("medical_record".to_string(), record);
            }
            narrowed
        }
    })
}

static DSAR_ZIP_EXPORT_SEMAPHORE: std::sync::OnceLock<tokio::sync::Semaphore> =
    std::sync::OnceLock::new();

fn dsar_zip_export_semaphore() -> &'static tokio::sync::Semaphore {
    DSAR_ZIP_EXPORT_SEMAPHORE.get_or_init(|| tokio::sync::Semaphore::new(2))
}

pub(crate) async fn export_patient_data_response(
    state: &AppState,
    patient_id: Uuid,
    actor_id: Uuid,
    format: PatientExportFormat,
    audience: PatientExportAudience,
) -> Result<axum::response::Response, axum::response::Response> {
    let payload = build_patient_export_payload(state, patient_id, actor_id, audience).await?;
    match format {
        PatientExportFormat::Json => Ok(Json(payload).into_response()),
        PatientExportFormat::Zip => {
            let _permit = match tokio::time::timeout(
                std::time::Duration::from_secs(30),
                dsar_zip_export_semaphore().acquire(),
            )
            .await
            {
                Ok(Ok(permit)) => permit,
                _ => {
                    return Err((
                        StatusCode::SERVICE_UNAVAILABLE,
                        Json(json!({
                            "error": "export_busy",
                            "message": "Another data export archive is currently being prepared. Please retry shortly."
                        })),
                    )
                        .into_response());
                }
            };
            let documents =
                load_patient_export_files(state, patient_id, audience.portal_login(actor_id))
                    .await?;
            let zip_bytes = build_patient_export_zip(&payload, &documents, audience)?;
            let disposition =
                crate::content_disposition::attachment(&patient_export_archive_name(&payload));
            axum::response::Response::builder()
                .header("content-type", "application/zip")
                .header("content-disposition", disposition)
                .header("cache-control", "private, no-store")
                .header("x-content-type-options", "nosniff")
                .body(Body::from(zip_bytes))
                .map_err(|error| {
                    tracing::error!(error = %error, "build patient export zip response");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to build patient export",
                    )
                })
        }
    }
}

fn patient_export_archive_name(payload: &Value) -> String {
    let patient_pid = payload
        .get("patient")
        .and_then(|value| value.get("patient_id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("patient");
    format!(
        "{patient_pid}-dsgvo-export-{}.zip",
        crate::app_time::today().format("%Y-%m-%d")
    )
}

/// Upper bound for the files packed into one export, so a patient with years of
/// imaging cannot exhaust the server's memory. What does not fit is listed in
/// the README and has to be handed over separately.
const EXPORT_FILES_BYTE_BUDGET: usize = 400 * 1024 * 1024;

struct ExportedDocumentFiles {
    files: Vec<(String, Vec<u8>)>,
    skipped: Vec<String>,
    /// Another person's documents, left out (Art. 15 Abs. 4 DSGVO).
    other_person: Vec<String>,
}

/// Art. 15 Abs. 3 DSGVO asks for a copy of the data, not a list of file names.
/// `portal_login` limits the files to that login's own download; the staff
/// handler gets every stored file and reviews them before handing them over.
async fn load_patient_export_files(
    state: &AppState,
    patient_id: Uuid,
    portal_login: Option<Uuid>,
) -> Result<ExportedDocumentFiles, axum::response::Response> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT d.id, d.auto_name, d.original_filename, d.mime_type, d.storage_key,
                  d.art, d.created_at, {} AS other_person
           FROM documents d
           WHERE d.patient_id = $1
             AND d.storage_key IS NOT NULL
             AND d.file_deleted_at IS NULL
             AND {}
           ORDER BY d.created_at"#,
        other_person_document_sql(),
        export_documents_selection_sql()
    )))
    .bind(patient_id)
    .bind(portal_login)
    .bind(&PORTAL_EXPORT_CLOSED_TYPES[..])
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "load patient export files");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to build patient export",
        )
    })?;

    let mut exported = ExportedDocumentFiles {
        files: Vec::new(),
        skipped: Vec::new(),
        other_person: Vec::new(),
    };
    let mut used = 0usize;
    for (index, row) in rows.iter().enumerate() {
        let id = row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil());
        // Another person's document: named by type and date, never by its
        // file or its name, which often carries that person's name (F-B2).
        if row.try_get::<bool, _>("other_person").unwrap_or(true) {
            let created = row
                .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                .map(|value| {
                    crate::app_time::date_of(value)
                        .format("%d.%m.%Y")
                        .to_string()
                })
                .unwrap_or_default();
            exported.other_person.push(format!(
                "{} ({created}, {id})",
                row.try_get::<String, _>("art").unwrap_or_default()
            ));
            continue;
        }
        let auto_name = row.try_get::<String, _>("auto_name").unwrap_or_default();
        let original = row
            .try_get::<Option<String>, _>("original_filename")
            .unwrap_or_default();
        let mime_type = row
            .try_get::<Option<String>, _>("mime_type")
            .unwrap_or_default();
        let storage_key = row
            .try_get::<Option<String>, _>("storage_key")
            .unwrap_or_default()
            .unwrap_or_default();
        let label = original.clone().unwrap_or_else(|| auto_name.clone());

        let bytes = match super::documents::read_document_storage_bytes(
            id,
            &storage_key,
            mime_type.as_deref(),
            original.as_deref(),
            Some(auto_name.as_str()),
        )
        .await
        {
            Ok(bytes) => bytes,
            Err(_) => {
                exported.skipped.push(format!("{label} (file missing)"));
                continue;
            }
        };
        if used + bytes.len() > EXPORT_FILES_BYTE_BUDGET {
            exported.skipped.push(format!("{label} (size limit)"));
            continue;
        }
        used += bytes.len();

        let safe: String = label
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        exported
            .files
            .push((format!("documents/{:03}-{}", index + 1, safe.trim()), bytes));
    }
    Ok(exported)
}

#[allow(clippy::result_large_err)]
fn build_patient_export_zip(
    payload: &Value,
    documents: &ExportedDocumentFiles,
    audience: PatientExportAudience,
) -> Result<Vec<u8>, axum::response::Response> {
    let export_json = serde_json::to_vec_pretty(payload).map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to build export bundle",
        )
    })?;
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let json_file_options =
        SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let readme_file_options =
        SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    archive
        .start_file("patient-export.json", json_file_options)
        .map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build export bundle",
            )
        })?;
    archive.write_all(&export_json).map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to build export bundle",
        )
    })?;

    archive
        .start_file("README.txt", readme_file_options)
        .map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build export bundle",
            )
        })?;
    let mut readme = String::from(match audience {
        PatientExportAudience::StaffHandler => {
            "DSGVO Art. 15 export bundle\r\n\r\nThis archive contains the structured patient export in patient-export.json\r\nand the stored files of the patient in the documents folder.\r\n"
        }
        // The patient reads the portal in German or Russian; the note is
        // written in both and in English (global QA 2026-11-10: English only).
        PatientExportAudience::PatientPortal => {
            "Datenexport nach Art. 15 DSGVO\r\n\r\nDieses Archiv enthält Ihre Daten aus dem Patientenportal in patient-export.json\r\nund im Ordner documents die für Sie freigegebenen Dokumente und Ihre eigenen Uploads.\r\nEine vollständige Kopie können Sie bei GMED anfordern.\r\n\r\nЭкспорт данных по ст. 15 DSGVO\r\n\r\nВ архиве — ваши данные из портала пациента в файле patient-export.json,\r\nа в папке documents — открытые для вас документы и ваши собственные загрузки.\r\nПолную копию можно запросить у GMED.\r\n\r\nDSGVO Art. 15 export bundle\r\n\r\nThis archive contains your data from the patient portal in patient-export.json,\r\nand in the documents folder the documents released to you and your own uploads.\r\nA complete copy can be requested from GMED.\r\n"
        }
    });
    if !documents.skipped.is_empty() {
        readme.push_str("\r\nNot included, hand over separately:\r\n");
        for label in &documents.skipped {
            readme.push_str(&format!("- {label}\r\n"));
        }
    }
    // QA 2026-11-13 F-B2: another person's documents are named, not packed.
    if !documents.other_person.is_empty() {
        readme.push_str(
            "\r\nDocuments of other persons (payer, representative), not included (Art. 15 Abs. 4 DSGVO):\r\n",
        );
        for label in &documents.other_person {
            readme.push_str(&format!("- {label}: {OTHER_PERSON_DOCUMENT_NOTE}\r\n"));
        }
    }
    // QA 2026-10-31: the chat of a login that reaches other records too.
    if let Some(logins) = payload["messages_manual_review"]
        .as_array()
        .filter(|logins| !logins.is_empty())
    {
        readme.push_str(
            "\r\nChat not included, it also concerns other records (review by hand):\r\n",
        );
        for login in logins {
            readme.push_str(&format!(
                "- {} ({} messages)\r\n",
                login["user_name"].as_str().unwrap_or_default(),
                login["message_count"]
            ));
        }
    }
    archive.write_all(readme.as_bytes()).map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to build export bundle",
        )
    })?;

    // Scans and PDFs are already compressed; storing them keeps the export fast.
    let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in &documents.files {
        archive.start_file(name.as_str(), stored).map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build export bundle",
            )
        })?;
        archive.write_all(bytes).map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build export bundle",
            )
        })?;
    }

    archive
        .finish()
        .map(|cursor| cursor.into_inner())
        .map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build export bundle",
            )
        })
}

async fn lift_processing_restriction(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    Json(body): Json<LiftProcessingRestrictionRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AdminCompliance) {
        return e;
    }
    if let Err(response) = ensure_patient_visible(&state, &auth, patient_id).await {
        return response;
    }

    // Lifting must be explained: the data subject has to be told before
    // processing resumes (Art. 18 Abs. 3 DSGVO), and the reason is the record.
    let reason = body.reason.trim();
    if reason.len() < 10 || reason.len() > 2000 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "reason must be between 10 and 2000 characters",
        );
    }

    let lifted_at = Utc::now();
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "begin lift processing restriction tx");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to lift processing restriction",
            );
        }
    };
    let lifted = sqlx::query_scalar::<_, Uuid>(
        r#"UPDATE patients
           SET legal_status = legal_status || $2,
               updated_at = now()
           WHERE id = $1
             AND COALESCE((legal_status->>'processing_restricted')::boolean, false)
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(json!({
        "processing_restricted": false,
        "processing_restriction_lifted_at": lifted_at.to_rfc3339(),
        "processing_restriction_lifted_by": auth.user_id.to_string(),
    }))
    .fetch_optional(&mut *tx)
    .await;

    match lifted {
        Ok(Some(_)) => {}
        Ok(None) => return err(StatusCode::CONFLICT, "patient processing is not restricted"),
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "lift processing restriction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to lift processing restriction",
            );
        }
    }

    if let Err(e) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "processing_restriction_lifted",
            Some(auth.user_id),
            "patient",
            Some(patient_id),
            json!({
                "reason": reason,
                "lifted_at": lifted_at.to_rfc3339(),
            }),
        ),
    )
    .await
    {
        tracing::error!(error = %e, patient_id = %patient_id, "audit lift processing restriction");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to lift processing restriction",
        );
    }

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, patient_id = %patient_id, "commit lift processing restriction");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to lift processing restriction",
        );
    }

    Json(json!({
        "ok": true,
        "patient_id": patient_id,
        "restricted": false,
        "lifted_at": lifted_at.to_rfc3339(),
    }))
    .into_response()
}

/// Everyone a patient's data went to (Art. 19 DSGVO): providers that received
/// documents, staff and interpreters with access, and the signature provider.
/// The list is what the officer works from when a rectification, erasure or
/// restriction has to be passed on.
async fn list_patient_recipients(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_capability(PRIVACY_REGISTER_READERS) {
        return e;
    }
    if let Err(response) = ensure_patient_visible(&state, &auth, patient_id).await {
        return response;
    }

    let rows = sqlx::query(
        r#"SELECT 'provider' AS kind, p.name AS recipient, ds.channel AS detail,
                  d.auto_name AS subject, ds.shared_at AS since, ds.revoked_at AS until,
                  p.email AS contact
           FROM document_shares ds
           JOIN documents d ON d.id = ds.document_id
           JOIN providers p ON p.id = ds.shared_with_provider_id
           WHERE d.patient_id = $1
           UNION ALL
           SELECT 'staff', u.name, u.role, NULL, pa.assigned_at, pa.revoked_at, u.email
           FROM patient_assignments pa
           JOIN users u ON u.id = pa.user_id
           WHERE pa.patient_id = $1 AND u.role <> 'patient'
           UNION ALL
           SELECT 'signature_provider', 'Skribble (' || r.provider_account || ')', r.status,
                  d.auto_name, r.created_at, NULL,
                  (SELECT string_agg(s->>'email', ', ') FROM jsonb_array_elements(r.signers) s)
           FROM document_signature_requests r
           JOIN documents d ON d.id = r.source_document_id
           WHERE d.patient_id = $1
           UNION ALL
           -- Every further document of a package went to the provider too.
           SELECT 'signature_provider', 'Skribble (' || r.provider_account || ')', r.status,
                  d.auto_name, r.created_at, NULL,
                  (SELECT string_agg(s->>'email', ', ') FROM jsonb_array_elements(r.signers) s)
           FROM document_signature_members m
           JOIN document_signature_requests r ON r.id = m.request_id
           JOIN documents d ON d.id = m.document_id
           WHERE d.patient_id = $1
           UNION ALL
           -- Informational attachments are sent to the provider as well.
           SELECT 'signature_provider', 'Skribble (' || r.provider_account || ')', r.status,
                  d.auto_name, r.created_at, NULL,
                  (SELECT string_agg(s->>'email', ', ') FROM jsonb_array_elements(r.signers) s)
           FROM document_signature_attachments a
           JOIN document_signature_requests r ON r.id = a.request_id
           JOIN documents d ON d.id = a.document_id
           WHERE d.patient_id = $1
           ORDER BY since DESC"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await;

    match rows {
        Ok(rows) => Json(
            rows.iter()
                .map(|row| {
                    json!({
                        "kind": row.try_get::<String, _>("kind").unwrap_or_default(),
                        "recipient": row.try_get::<String, _>("recipient").unwrap_or_default(),
                        "detail": row.try_get::<Option<String>, _>("detail").unwrap_or_default(),
                        "subject": row.try_get::<Option<String>, _>("subject").unwrap_or_default(),
                        "contact": row.try_get::<Option<String>, _>("contact").unwrap_or_default(),
                        "since": row.try_get::<Option<DateTime<Utc>>, _>("since").unwrap_or_default().map(|v| v.to_rfc3339()),
                        "until": row.try_get::<Option<DateTime<Utc>>, _>("until").unwrap_or_default().map(|v| v.to_rfc3339()),
                    })
                })
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "list patient recipients");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load recipients",
            )
        }
    }
}

async fn list_patient_consents(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = require_consent_reader(&auth) {
        return e;
    }

    if let Err(e) = ensure_patient_visible(&state, &auth, patient_id).await {
        return e;
    }

    match sqlx::query(
        r#"SELECT cr.id, cr.patient_id, p.patient_id AS patient_pid,
                  concat_ws(' ', p.first_name, p.last_name) AS patient_name,
                  u.name AS managed_by_name,
                  cr.consent_type, cr.granted, cr.granted_at, cr.expires_at, cr.revoked_at,
                  cr.context, cr.created_at
           FROM consent_records cr
           JOIN patients p ON p.id = cr.patient_id
           JOIN users u ON u.id = cr.user_id
           WHERE cr.patient_id = $1
           ORDER BY cr.created_at DESC"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let data = rows
                .into_iter()
                .map(|row| {
                    json!({
                        "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                        "patient_id": row.try_get::<Uuid, _>("patient_id").unwrap_or_else(|_| Uuid::nil()),
                        "patient_pid": row.try_get::<String, _>("patient_pid").unwrap_or_default(),
                        "patient_name": row.try_get::<String, _>("patient_name").unwrap_or_default(),
                        "managed_by_name": row.try_get::<String, _>("managed_by_name").unwrap_or_default(),
                        "consent_type": row.try_get::<String, _>("consent_type").unwrap_or_default(),
                        "granted": row.try_get::<bool, _>("granted").unwrap_or(false),
                        "granted_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("granted_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "expires_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("expires_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "revoked_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("revoked_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "note": row.try_get::<Option<serde_json::Value>, _>("context").unwrap_or_default().and_then(|value| value.get("note").cloned()),
                        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                    })
                })
                .collect::<Vec<_>>();
            Json(data).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "list patient consents");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load patient consents",
            )
        }
    }
}

async fn upsert_patient_consent(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    Json(body): Json<UpsertPatientConsentRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsEdit) {
        return e;
    }

    if let Err(e) = ensure_patient_visible(&state, &auth, patient_id).await {
        return e;
    }

    let consent_type = match normalize_consent_type(&body.consent_type) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let action = body.action.trim().to_lowercase();
    if !matches!(action.as_str(), "grant" | "revoke") {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid consent action");
    }
    let note = normalize_optional(body.note.as_deref());
    let happened_at = chrono::Utc::now();
    let expires_at = if action == "grant" {
        match resolve_consent_expires_at(body.expires_at.as_deref(), happened_at) {
            Ok(value) => Some(value),
            Err(response) => return response,
        }
    } else {
        None
    };

    // Closing the current grant and writing the new row happen together, so a
    // failed insert never leaves the consent silently withdrawn.
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "begin patient consent update");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update patient consent state",
            );
        }
    };
    let closed_active_rows = sqlx::query(
        "UPDATE consent_records SET revoked_at = $3 WHERE patient_id = $1 AND consent_type = $2 AND granted = true AND revoked_at IS NULL",
    )
    .bind(patient_id)
    .bind(&consent_type)
    .bind(happened_at)
    .execute(&mut *tx)
    .await;

    let closed_active_rows = match closed_active_rows {
        Ok(result) => result.rows_affected(),
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "close active patient consents");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update patient consent state",
            );
        }
    };

    let created = sqlx::query(
        r#"INSERT INTO consent_records (
                patient_id, user_id, consent_type, granted, granted_at, expires_at, revoked_at, context
           ) VALUES (
                $1, $2, $3, $4, $5, $6, $7, $8
           )
           RETURNING id, patient_id, consent_type, granted, granted_at, expires_at, revoked_at, context, created_at"#,
    )
    .bind(patient_id)
    .bind(auth.user_id)
    .bind(&consent_type)
    .bind(action == "grant")
    .bind(if action == "grant" {
        Some(happened_at)
    } else {
        None
    })
    .bind(expires_at)
    .bind(if action == "revoke" {
        Some(happened_at)
    } else {
        None
    })
    .bind(json!({
        "note": note.clone(),
        "action": action.clone(),
        "closed_active_rows": closed_active_rows,
    }))
    .fetch_one(&mut *tx)
    .await;

    let created = match created {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "insert patient consent");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to save patient consent",
            );
        }
    };
    // A withdrawn consent acts at once on what it covered (Art. 7 Abs. 3 DSGVO):
    // the open shares that relied on it are revoked with the consent.
    let revoked_shares = if action == "revoke" {
        match revoke_shares_covered_by_consent(
            &mut tx,
            patient_id,
            &consent_type,
            auth.user_id,
            happened_at,
        )
        .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, patient_id = %patient_id, "revoke shares of a withdrawn consent");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to save patient consent",
                );
            }
        }
    } else {
        RevokedConsentShares::default()
    };
    // A revoked DSGVO consent or Schweigepflichtsentbindung unticks its
    // legal-status item until a consent signed after it exists (owner
    // decision 2026-10-12). Internal only: nobody else is told.
    let legal_status_items_withdrawn = if action == "revoke" {
        match super::patients::withdraw_document_bound_items(
            &mut *tx,
            patient_id,
            &[consent_type.as_str()],
            happened_at,
        )
        .await
        {
            Ok(keys) => keys,
            Err(e) => {
                tracing::error!(error = %e, patient_id = %patient_id, "untick the legal status of a withdrawn consent");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to save patient consent",
                );
            }
        }
    } else {
        Vec::new()
    };
    let audit_action = if action == "grant" {
        "consent_granted"
    } else {
        "consent_revoked"
    };
    let consent_audit_event = audit::domain_event(
        audit_action,
        Some(auth.user_id),
        "patient",
        Some(patient_id),
        json!({
            "consent_type": consent_type,
            "note": note,
            "closed_active_rows": closed_active_rows,
            "expires_at": expires_at.as_ref().map(|value| value.to_rfc3339()),
            "revoked_share_count": revoked_shares.share_ids.len(),
            "third_party_sharing_revoked": revoked_shares.third_party_sharing_revoked,
            "legal_status_items_withdrawn": legal_status_items_withdrawn,
        }),
    );
    if let Err(e) = audit::write_in_transaction(&mut tx, &consent_audit_event).await {
        tracing::error!(error = %e, patient_id = %patient_id, "write patient consent audit");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to save patient consent",
        );
    }
    if !revoked_shares.share_ids.is_empty() {
        let share_audit_event = audit::domain_event(
            "revoke_document_share_bundle",
            Some(auth.user_id),
            "patient",
            Some(patient_id),
            json!({
                "mode": "consent_revoked",
                "consent_type": consent_type,
                "revoked_share_count": revoked_shares.share_ids.len(),
                "revoked_share_ids": revoked_shares.share_ids,
                "revoked_document_ids": revoked_shares.document_ids,
                "revoked_at": happened_at.to_rfc3339(),
            }),
        );
        if let Err(e) = audit::write_in_transaction(&mut tx, &share_audit_event).await {
            tracing::error!(error = %e, patient_id = %patient_id, "write revoked share bundle audit");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to save patient consent",
            );
        }
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, patient_id = %patient_id, "commit patient consent");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to save patient consent",
        );
    }

    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        if action == "grant" {
            "consent.granted"
        } else {
            "consent.revoked"
        },
        patient_id,
        json!({
            "consent_type": consent_type,
            "action": action,
            "closed_active_rows": closed_active_rows,
            "expires_at": expires_at.as_ref().map(|value| value.to_rfc3339()),
        }),
    )
    .await;

    (
        StatusCode::CREATED,
        Json(json!({
            "id": created.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
            "patient_id": created.try_get::<Uuid, _>("patient_id").unwrap_or_else(|_| Uuid::nil()),
            "consent_type": created.try_get::<String, _>("consent_type").unwrap_or_default(),
            "granted": created.try_get::<bool, _>("granted").unwrap_or(false),
            "granted_at": created.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("granted_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "expires_at": created.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("expires_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "revoked_at": created.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("revoked_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "note": created.try_get::<Option<serde_json::Value>, _>("context").unwrap_or_default().and_then(|value| value.get("note").cloned()),
            "created_at": created.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            "revoked_share_count": revoked_shares.share_ids.len(),
            "third_party_sharing_revoked": revoked_shares.third_party_sharing_revoked,
            "legal_status_items_withdrawn": legal_status_items_withdrawn,
        })),
    )
        .into_response()
}

#[derive(Default)]
struct RevokedConsentShares {
    share_ids: Vec<Uuid>,
    document_ids: Vec<Uuid>,
    third_party_sharing_revoked: bool,
}

/// Revokes the open document shares a withdrawn consent covered, in the
/// consent's transaction:
/// - a channel consent (`document_share_<channel>`): the patient's own shares
///   over that channel;
/// - a third-party consent (see `THIRD_PARTY_SHARING_CONSENTS`): every open
///   provider share, and `third_party_sharing_revoked_at` is recorded so no new
///   provider share is made until the patient consents again.
async fn revoke_shares_covered_by_consent(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
    consent_type: &str,
    actor_id: Uuid,
    revoked_at: DateTime<Utc>,
) -> Result<RevokedConsentShares, sqlx::Error> {
    let mut revoked = RevokedConsentShares::default();
    let rows = if let Some(channel) = consent_type.strip_prefix("document_share_") {
        sqlx::query(
            r#"UPDATE document_shares ds
               SET revoked_at = $3
               FROM documents d, users recipient
               WHERE ds.document_id = d.id
                 AND d.patient_id = $1
                 AND ds.revoked_at IS NULL
                 AND ds.channel = $2
                 AND recipient.id = ds.shared_with_user_id
                 AND recipient.role = 'patient'
               RETURNING ds.id, ds.document_id"#,
        )
        .bind(patient_id)
        .bind(channel)
        .bind(revoked_at)
        .fetch_all(&mut **tx)
        .await?
    } else if super::documents::THIRD_PARTY_SHARING_CONSENTS.contains(&consent_type) {
        sqlx::query(
            r#"UPDATE patients
               SET legal_status = COALESCE(legal_status, '{}'::jsonb) || $2,
                   updated_at = now()
               WHERE id = $1"#,
        )
        .bind(patient_id)
        .bind(json!({
            "third_party_sharing_revoked_at": revoked_at.to_rfc3339(),
            "third_party_sharing_revoked_by": actor_id.to_string(),
            "third_party_sharing_revoked_consent": consent_type,
        }))
        .execute(&mut **tx)
        .await?;
        revoked.third_party_sharing_revoked = true;
        sqlx::query(
            r#"UPDATE document_shares ds
               SET revoked_at = $2
               FROM documents d
               WHERE ds.document_id = d.id
                 AND d.patient_id = $1
                 AND ds.revoked_at IS NULL
                 AND ds.shared_with_provider_id IS NOT NULL
               RETURNING ds.id, ds.document_id"#,
        )
        .bind(patient_id)
        .bind(revoked_at)
        .fetch_all(&mut **tx)
        .await?
    } else {
        Vec::new()
    };
    for row in &rows {
        revoked.share_ids.push(row.try_get("id")?);
        let document_id: Uuid = row.try_get("document_id")?;
        if !revoked.document_ids.contains(&document_id) {
            revoked.document_ids.push(document_id);
        }
    }
    Ok(revoked)
}

async fn create_patient_privacy_request(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    Json(body): Json<CreatePrivacyRequestRequest>,
) -> axum::response::Response {
    if let Err(e) =
        auth.require_any_capability(&[Capability::AdminCompliance, Capability::PatientsMedicalEdit])
    {
        return e;
    }

    if let Err(e) = ensure_patient_visible(&state, &auth, patient_id).await {
        return e;
    }

    let request_type = match normalize_privacy_request_type(&body.request_type) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let source = match normalize_privacy_request_source(body.source.as_deref()) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let reason = normalize_optional(body.reason.as_deref());
    let due_days = load_numeric_setting(&state, "patient_erasure_due_days", 30).await;
    let due_at = Utc::now() + Duration::days(due_days.max(1));
    let record_summary = match load_patient_record_summary(&state, patient_id).await {
        Ok(summary) => summary,
        Err(response) => return response,
    };
    let open_request_exists =
        match has_open_privacy_request(&state, patient_id, &request_type).await {
            Ok(value) => value,
            Err(response) => return response,
        };

    if open_request_exists {
        return open_privacy_request_exists();
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "begin create privacy request");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create privacy request",
            );
        }
    };
    // The request takes a snapshot of the patient's retention, so the review
    // shows from the start until when the medical documentation is kept.
    let request_id = match sqlx::query_scalar::<_, Uuid>(sqlx::AssertSqlSafe(format!(
        r#"INSERT INTO patient_privacy_requests (
                patient_id, requested_by, request_type, source, status, reason, due_at, context,
                retention_until
           ) VALUES (
                $1, $2, $3, $4, 'requested', $5, $6, $7, {PATIENT_RETENTION_SNAPSHOT_SQL}
           )
           RETURNING id"#
    )))
    .bind(patient_id)
    .bind(auth.user_id)
    .bind(&request_type)
    .bind(&source)
    .bind(reason.clone())
    .bind(due_at)
    .bind(json!({
        "record_summary": record_summary,
        "created_via": "admin_compliance_workspace",
    }))
    .fetch_one(&mut *tx)
    .await
    {
        Ok(request_id) => request_id,
        Err(sqlx::Error::Database(db_err)) if db_err.code().as_deref() == Some("23505") => {
            return open_privacy_request_exists();
        }
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "create privacy request");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create privacy request",
            );
        }
    };

    let created_audit_event = audit::domain_event(
        "privacy_request_created",
        Some(auth.user_id),
        "patient",
        Some(patient_id),
        json!({
            "request_id": request_id,
            "request_type": request_type,
            "source": source,
            "reason": reason,
            "due_at": due_at.to_rfc3339(),
        }),
    );
    if let Err(e) = audit::write_in_transaction(&mut tx, &created_audit_event).await {
        tracing::error!(error = %e, patient_id = %patient_id, "write privacy request created audit");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create privacy request",
        );
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, patient_id = %patient_id, "commit create privacy request");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create privacy request",
        );
    }

    crate::realtime::publish_privacy_request_event(
        &state,
        Some(auth.user_id),
        "privacy_request.created",
        request_id,
        json!({
            "patient_id": patient_id,
            "request_type": request_type,
            "source": source,
            "status": "requested",
            "due_at": due_at.to_rfc3339(),
        }),
    )
    .await;

    match fetch_privacy_request_payload(&state, request_id).await {
        Ok(payload) => (StatusCode::CREATED, Json(payload)).into_response(),
        Err(response) => response,
    }
}

async fn list_patient_privacy_requests(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_capability(PRIVACY_REGISTER_READERS) {
        return e;
    }

    if let Err(e) = ensure_patient_visible(&state, &auth, patient_id).await {
        return e;
    }

    match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT {PRIVACY_REQUEST_COLUMNS}
           FROM patient_privacy_requests pr
           JOIN patients p ON p.id = pr.patient_id
           JOIN users rq ON rq.id = pr.requested_by
           LEFT JOIN users rv ON rv.id = pr.reviewed_by
           LEFT JOIN users ex ON ex.id = pr.executed_by
           WHERE pr.patient_id = $1
           ORDER BY pr.created_at DESC"#
    )))
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(
            rows.into_iter()
                .map(|row| map_privacy_request_row(&row))
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "list patient privacy requests");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load privacy requests",
            )
        }
    }
}

#[derive(Deserialize)]
struct PatientLookupQuery {
    search: Option<String>,
}

/// The patient picker of the DSGVO page for a compliance handler without
/// patient access (the IT admin handles data-subject requests, role-cabinets
/// plan § 2, «Compliance / DSGVO-запити: IT Admin W»): patient number and
/// name only, nothing else of the record (QA E-41, 2026-10-11).
async fn patient_lookup(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<PatientLookupQuery>,
) -> axum::response::Response {
    if let Err(e) =
        auth.require_any_capability(&[Capability::AdminCompliance, Capability::ComplianceView])
    {
        return e;
    }
    let search = query
        .search
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| format!("%{}%", value.replace('%', "\\%").replace('_', "\\_")));
    // Explicit patient deny rules before the search and LIMIT (F-015).
    let not_denied = match super::patients::patient_not_denied_sql(&state, &auth, "p.id").await {
        Ok(sql) => sql,
        Err(response) => return response,
    };
    match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT p.id, p.patient_id, p.first_name, p.last_name
           FROM patients p
           WHERE ($1::text IS NULL
              OR p.patient_id ILIKE $1
              OR concat_ws(' ', p.first_name, p.last_name) ILIKE $1)
             AND {not_denied}
           ORDER BY p.patient_id
           LIMIT 500"#
    )))
    .bind(search)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(
            rows.iter()
                .map(|row| {
                    json!({
                        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                        "patient_id": row.try_get::<String, _>("patient_id").unwrap_or_default(),
                        "first_name": row.try_get::<Option<String>, _>("first_name").unwrap_or_default(),
                        "last_name": row.try_get::<Option<String>, _>("last_name").unwrap_or_default(),
                    })
                })
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, "compliance patient lookup");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load patients")
        }
    }
}

async fn list_privacy_requests(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_capability(PRIVACY_REGISTER_READERS) {
        return e;
    }

    let requires_assignment = access::requires_patient_assignment(auth.role);
    // Explicit patient deny rules before the LIMIT (security review F-015).
    let not_denied =
        match super::patients::patient_not_denied_sql(&state, &auth, "pr.patient_id").await {
            Ok(sql) => sql,
            Err(response) => return response,
        };
    let rows = if requires_assignment {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            r#"SELECT {PRIVACY_REQUEST_COLUMNS}
               FROM patient_privacy_requests pr
               JOIN patients p ON p.id = pr.patient_id
               JOIN users rq ON rq.id = pr.requested_by
               LEFT JOIN users rv ON rv.id = pr.reviewed_by
               LEFT JOIN users ex ON ex.id = pr.executed_by
               WHERE EXISTS (
                     SELECT 1
                     FROM patient_assignments pa
                     WHERE pa.patient_id = pr.patient_id
                       AND pa.user_id = $1
                       AND pa.revoked_at IS NULL
               )
               AND {not_denied}
               ORDER BY pr.created_at DESC
               LIMIT 100"#
        )))
        .bind(auth.user_id)
        .fetch_all(&state.db)
        .await
    } else {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            r#"SELECT {PRIVACY_REQUEST_COLUMNS}
               FROM patient_privacy_requests pr
               JOIN patients p ON p.id = pr.patient_id
               JOIN users rq ON rq.id = pr.requested_by
               LEFT JOIN users rv ON rv.id = pr.reviewed_by
               LEFT JOIN users ex ON ex.id = pr.executed_by
               WHERE {not_denied}
               ORDER BY pr.created_at DESC
               LIMIT 100"#
        )))
        .fetch_all(&state.db)
        .await
    };

    match rows {
        Ok(rows) => Json(
            rows.into_iter()
                .map(|row| map_privacy_request_row(&row))
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, user_id = %auth.user_id, "list privacy requests");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load privacy requests",
            )
        }
    }
}

async fn review_privacy_request(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(request_id): Path<Uuid>,
    Json(body): Json<ReviewPrivacyRequestRequest>,
) -> axum::response::Response {
    if let Err(e) =
        auth.require_any_capability(&[Capability::AdminCompliance, Capability::PatientsMedicalEdit])
    {
        return e;
    }

    let request = match fetch_privacy_request_meta(&state, request_id).await {
        Ok(request) => request,
        Err(response) => return response,
    };

    if let Err(e) = ensure_patient_visible(&state, &auth, request.patient_id).await {
        return e;
    }

    if matches!(request.status.as_str(), "completed" | "rejected") {
        return err(
            StatusCode::CONFLICT,
            "Privacy request can no longer be reviewed",
        );
    }

    let action = match normalize_privacy_review_action(&body.action) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let reason = match decision_reason(body.reason.as_deref()) {
        Ok(value) => value,
        Err(response) => return response,
    };

    // An approved request is only revised, never approved twice: CEO or IT
    // admin may still reject it or put it on hold (for example when a legal
    // retention duty turns up), and must say why.
    let revises_approval = request.status == "approved";
    if revises_approval {
        if action == "approve" {
            return err(StatusCode::CONFLICT, "Privacy request is already approved");
        }
        if !auth.can(Capability::AdminCompliance) {
            return err(
                StatusCode::FORBIDDEN,
                "Only CEO or IT admin can revise an approved privacy request",
            );
        }
        if reason.is_none() {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Revising an approved request needs a reason of at least 10 characters",
            );
        }
    }
    // Art. 12 Abs. 4 DSGVO: the data subject is told why a request is refused.
    if action == "reject" && reason.is_none() {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Rejecting a request needs a reason of at least 10 characters for the data subject",
        );
    }

    let reviewed_at = Utc::now();
    let review_note = normalize_optional(body.note.as_deref());
    if review_note
        .as_deref()
        .is_some_and(|value| value.chars().count() > MAX_DECISION_REASON_CHARS)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "note too long");
    }

    // The retention of the medical documentation, read live (every clinical
    // entry moves it): an erasure is not approved while it runs (§ 630f
    // Abs. 3 BGB, Art. 17 Abs. 3 lit. b DSGVO). Holding it restricts the
    // processing until then instead (Art. 18 DSGVO, § 35 Abs. 3 BDSG), and a
    // reasoned rejection stays possible.
    let patient_retention = match running_clinical_retention(&state.db, request.patient_id).await {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, request_id = %request_id, "load patient retention for review");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to review privacy request",
            );
        }
    };
    let is_erasure = request.request_type == "erasure";
    if action == "approve"
        && is_erasure
        && let Some(retention_until) = patient_retention
    {
        return erasure_blocked_by_retention(retention_until);
    }

    // An erasure held without a running retention and without a chosen date
    // waits for the open orders and invoices instead (QA 2026-10-12 B2-10):
    // no date (the retention sweep re-checks the business and returns the
    // request to the queue once nothing is open), and a restriction of
    // processing only if the handler asks for it.
    let open_business = if action == "hold"
        && is_erasure
        && patient_retention.is_none()
        && body.retention_days.is_none()
    {
        match load_open_business(&state, request.patient_id).await {
            Ok(open) => Some(open).filter(|open| !open.is_empty()),
            Err(e) => {
                tracing::error!(error = %e, request_id = %request_id, "load open business for hold");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to review privacy request",
                );
            }
        }
    } else {
        None
    };
    let hold_reason = (action == "hold").then(|| {
        if open_business.is_some() {
            HOLD_REASON_OPEN_BUSINESS
        } else if patient_retention.is_some() && body.retention_days.is_none() {
            HOLD_REASON_RETENTION
        } else {
            HOLD_REASON_DATE
        }
    });

    // Approving or rejecting refreshes the retention snapshot (or keeps the
    // old one); a hold lasts until the retention ends, an explicit number of
    // days, or the configured default — a hold for open business has no date.
    let (next_status, retention_until) = match action.as_str() {
        "approve" => ("approved", patient_retention),
        "reject" => ("rejected", patient_retention),
        "hold" if open_business.is_some() => ("retention_hold", None),
        "hold" => {
            let until = match (body.retention_days, patient_retention) {
                (Some(days), _) => reviewed_at + Duration::days(days.max(1)),
                (None, Some(retention_until)) => retention_until,
                (None, None) => {
                    let days =
                        load_numeric_setting(&state, "patient_retention_hold_days", 3650).await;
                    reviewed_at + Duration::days(days.max(1))
                }
            };
            ("retention_hold", Some(until))
        }
        _ => unreachable!(),
    };
    // An erasure that waits for the retention to end is a restriction of
    // processing in the meantime (§ 35 Abs. 3 BDSG with Art. 18 DSGVO); one
    // that waits for open business only when the handler chose it.
    let restrict_processing = is_erasure
        && next_status == "retention_hold"
        && (open_business.is_none() || body.restrict_processing == Some(true));
    let clear_retention_until = open_business.is_some();
    // Approving clears an earlier hold reason; it no longer applies.
    let next_decision_reason = if action == "approve" {
        None
    } else {
        reason.clone()
    };

    let open_business_json = open_business.as_ref().map(|open| {
        json!({
            "orders": open.orders,
            "invoices": open.invoices,
            "invoice_drafts": open.invoice_drafts,
        })
    });
    let decision_entry = json!({
        "action": action,
        "from_status": request.status,
        "to_status": next_status,
        "reason": next_decision_reason,
        "hold_reason": hold_reason,
        "open_business": open_business_json,
        "processing_restricted": restrict_processing,
        "by": auth.user_id,
        "at": reviewed_at.to_rfc3339(),
    });
    let review_context = json!({
        "review_action": action,
        "reviewed_at": reviewed_at.to_rfc3339(),
        "retention_until": retention_until.map(|value| value.to_rfc3339()),
        // Null after an approval or rejection: only a hold has a reason.
        "hold_reason": hold_reason,
        "hold_open_business": open_business_json,
    });

    let failed = |e: sqlx::Error| {
        tracing::error!(error = %e, request_id = %request_id, "review privacy request");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to review privacy request",
        )
    };
    // The decision and the restriction it brings are one change.
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => return failed(e),
    };
    let updated = sqlx::query(
        r#"UPDATE patient_privacy_requests
           SET status = $2,
               retention_until = CASE WHEN $11 THEN NULL
                                      ELSE COALESCE($3, retention_until) END,
               review_note = COALESCE($4, review_note),
               reviewed_by = $5,
               reviewed_at = $6,
               decision_reason = $8,
               updated_at = now(),
               context = (COALESCE(context, '{}'::jsonb) || $7)
                         || jsonb_build_object(
                                'decision_history',
                                COALESCE(context->'decision_history', '[]'::jsonb)
                                    || jsonb_build_array($9::jsonb)
                            )
           WHERE id = $1 AND status = $10"#,
    )
    .bind(request_id)
    .bind(next_status)
    .bind(retention_until)
    .bind(review_note.clone())
    .bind(auth.user_id)
    .bind(reviewed_at)
    .bind(review_context)
    .bind(next_decision_reason.clone())
    .bind(&decision_entry)
    .bind(&request.status)
    .bind(clear_retention_until)
    .execute(&mut *tx)
    .await;

    match updated {
        Ok(result) if result.rows_affected() == 0 => {
            // Someone else decided in the meantime.
            return err(
                StatusCode::CONFLICT,
                "Privacy request can no longer be reviewed",
            );
        }
        Ok(_) => {}
        Err(e) => return failed(e),
    }

    if restrict_processing {
        // An earlier restriction keeps the day it started.
        if let Err(e) = sqlx::query(
            r#"UPDATE patients
               SET legal_status = COALESCE(legal_status, '{}'::jsonb) || $2
                       || CASE WHEN COALESCE((legal_status->>'processing_restricted')::boolean, false)
                                    AND legal_status ? 'processing_restricted_at'
                               THEN jsonb_build_object(
                                        'processing_restricted_at',
                                        legal_status->'processing_restricted_at')
                               ELSE '{}'::jsonb END,
                   updated_at = now()
               WHERE id = $1
                 AND (legal_status->>'anonymized_at') IS NULL"#,
        )
        .bind(request.patient_id)
        .bind(json!({
            "processing_restricted": true,
            "processing_restricted_at": reviewed_at.to_rfc3339(),
            "processing_restriction_request_id": request.id.to_string(),
            "processing_restriction_by": auth.user_id.to_string(),
            "processing_restriction_basis": if open_business.is_some() {
                "erasure_open_business_hold"
            } else {
                "erasure_retention_hold"
            },
            "processing_restricted_until": retention_until.map(|value| value.to_rfc3339()),
        }))
        .execute(&mut *tx)
        .await
        {
            return failed(e);
        }
    }
    let review_audit_event = audit::domain_event(
        if revises_approval {
            "privacy_request_decision_revised"
        } else {
            "privacy_request_reviewed"
        },
        Some(auth.user_id),
        "patient",
        Some(request.patient_id),
        json!({
            "request_id": request.id,
            "request_type": request.request_type,
            "source": request.source,
            "reason": request.reason,
            "review_action": action,
            "previous_status": request.status,
            "status": next_status,
            "retention_until": retention_until.map(|value| value.to_rfc3339()),
            "review_note": review_note,
            "decision_reason": next_decision_reason,
            "processing_restricted": restrict_processing,
            "hold_reason": hold_reason,
        }),
    );
    if let Err(e) = audit::write_in_transaction(&mut tx, &review_audit_event).await {
        return failed(e);
    }
    if let Err(e) = tx.commit().await {
        return failed(e);
    }

    crate::realtime::publish_privacy_request_event(
        &state,
        Some(auth.user_id),
        "privacy_request.reviewed",
        request.id,
        json!({
            "patient_id": request.patient_id,
            "request_type": request.request_type,
            "source": request.source,
            "review_action": action,
            "previous_status": request.status,
            "status": next_status,
            "retention_until": retention_until.map(|value| value.to_rfc3339()),
        }),
    )
    .await;

    // Art. 12 Abs. 4 DSGVO: the patient learns that the request was refused;
    // the reason is shown with the request on the privacy page.
    if next_status == "rejected" {
        notify_patient_of_privacy_outcome(
            &state,
            request.id,
            &request.request_type,
            "privacy_request_rejected",
            "Privacy request rejected",
            "Your privacy request was rejected. The reason is shown with the request.",
        )
        .await;
    }

    match fetch_privacy_request_payload(&state, request_id).await {
        Ok(payload) => Json(payload).into_response(),
        Err(response) => response,
    }
}

/// Records the Art. 12 DSGVO steps around a request without changing its
/// decision: who checked the requester's identity, a one-off extension of the
/// one-month deadline (with the reason owed to the data subject), and that the
/// data subject was told the outcome.
async fn record_privacy_request_step(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(request_id): Path<Uuid>,
    Json(body): Json<PrivacyRequestStepRequest>,
) -> axum::response::Response {
    if let Err(e) =
        auth.require_any_capability(&[Capability::AdminCompliance, Capability::PatientsMedicalEdit])
    {
        return e;
    }
    let request = match fetch_privacy_request_meta(&state, request_id).await {
        Ok(request) => request,
        Err(response) => return response,
    };
    if let Err(e) = ensure_patient_visible(&state, &auth, request.patient_id).await {
        return e;
    }

    let note = normalize_optional(body.note.as_deref());
    if note.as_deref().is_some_and(|value| value.len() > 2000) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "note too long");
    }
    let is_open = !matches!(request.status.as_str(), "completed" | "rejected");
    let now = Utc::now();
    let step = body.step.trim().to_lowercase();

    let (context_key, payload, extend_days) = match step.as_str() {
        "verify_identity" => {
            let method = body.method.as_deref().map(str::trim).unwrap_or_default();
            if !matches!(
                method,
                "portal_login" | "id_document" | "callback" | "signed_letter" | "in_person"
            ) {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Unknown identity verification method",
                );
            }
            (
                "identity_verification",
                json!({ "method": method, "at": now.to_rfc3339(), "by": auth.user_id, "note": note }),
                None,
            )
        }
        "extend_deadline" => {
            if !is_open {
                return err(StatusCode::CONFLICT, "Privacy request is already closed");
            }
            // Art. 12 Abs. 3: once, by up to two months, and only with a reason.
            let Some(reason) = note.clone().filter(|value| value.len() >= 10) else {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "An extension needs a reason of at least 10 characters",
                );
            };
            (
                "deadline_extension",
                json!({ "reason": reason, "at": now.to_rfc3339(), "by": auth.user_id, "days": 60 }),
                Some(60_i32),
            )
        }
        // Art. 19: recipients of the data are told about a rectification,
        // erasure or restriction; the note names who was informed.
        "notify_recipients" => {
            let channel = body.method.as_deref().map(str::trim).unwrap_or_default();
            if !matches!(
                channel,
                "email" | "portal" | "postal_mail" | "phone" | "in_person"
            ) {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Unknown notification channel",
                );
            }
            (
                "recipients_notification",
                json!({ "channel": channel, "at": now.to_rfc3339(), "by": auth.user_id, "note": note }),
                None,
            )
        }
        "notify_subject" => {
            let channel = body.method.as_deref().map(str::trim).unwrap_or_default();
            if !matches!(
                channel,
                "email" | "portal" | "postal_mail" | "phone" | "in_person"
            ) {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Unknown notification channel",
                );
            }
            (
                "subject_notification",
                json!({ "channel": channel, "at": now.to_rfc3339(), "by": auth.user_id, "note": note }),
                None,
            )
        }
        _ => return err(StatusCode::UNPROCESSABLE_ENTITY, "Unknown step"),
    };

    let updated = sqlx::query_scalar::<_, Uuid>(
        r#"UPDATE patient_privacy_requests
           SET context = COALESCE(context, '{}'::jsonb) || jsonb_build_object($2::text, $3::jsonb),
               due_at = CASE WHEN $4::int IS NULL THEN due_at
                             ELSE COALESCE(due_at, now()) + make_interval(days => $4::int) END,
               updated_at = now()
           WHERE id = $1
             AND ($4::int IS NULL OR NOT COALESCE(context, '{}'::jsonb) ? 'deadline_extension')
           RETURNING id"#,
    )
    .bind(request_id)
    .bind(context_key)
    .bind(&payload)
    .bind(extend_days)
    .fetch_optional(&state.db)
    .await;

    match updated {
        Ok(Some(_)) => {}
        Ok(None) => {
            return err(
                StatusCode::CONFLICT,
                "The deadline of this request was already extended once",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, request_id = %request_id, "record privacy request step");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to record privacy request step",
            );
        }
    }

    state.audit_sender.try_send(audit::domain_event(
        "privacy_request_step_recorded",
        Some(auth.user_id),
        "patient",
        Some(request.patient_id),
        json!({
            "request_id": request_id,
            "request_type": request.request_type,
            "step": context_key,
            "details": payload,
        }),
    ));

    Json(json!({ "ok": true, "request_id": request_id, "step": context_key, "details": payload }))
        .into_response()
}

async fn execute_privacy_request(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(request_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) =
        auth.require_any_capability(&[Capability::AdminCompliance, Capability::PatientsMedicalEdit])
    {
        return e;
    }

    let request = match fetch_privacy_request_meta(&state, request_id).await {
        Ok(request) => request,
        Err(response) => return response,
    };

    if let Err(e) = ensure_patient_visible(&state, &auth, request.patient_id).await {
        return e;
    }

    if request.status != "approved" {
        return err(
            StatusCode::CONFLICT,
            "Privacy request must be approved before execution",
        );
    }

    if auth.role == Role::PatientManager
        && matches!(request.request_type.as_str(), "erasure" | "restriction")
    {
        return err(
            StatusCode::FORBIDDEN,
            "Only CEO or IT admin can execute this privacy request type",
        );
    }

    // Disclosing or deleting a record on a request the data subject filed
    // needs a recorded identity check first (method, who, when).
    if privacy_request_requires_identity_verification(&request.source, &request.request_type)
        && !request.identity_verified
    {
        return err(
            StatusCode::CONFLICT,
            "Verify and record the requester's identity before executing this request",
        );
    }

    match complete_privacy_request_execution(
        &state,
        request.patient_id,
        request.id,
        &request.request_type,
        auth.user_id,
    )
    .await
    {
        Ok(payload) => Json(payload).into_response(),
        Err(response) => response,
    }
}

async fn consent_dashboard(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(e) = require_consent_reader(&auth) {
        return e;
    }

    let requires_assignment = access::requires_patient_assignment(auth.role);

    let total_query = if requires_assignment {
        sqlx::query_scalar::<_, i64>(
            r#"SELECT count(*)
               FROM consent_records cr
               WHERE cr.patient_id IS NOT NULL
                 AND EXISTS (
                     SELECT 1
                     FROM patient_assignments pa
                     WHERE pa.patient_id = cr.patient_id
                       AND pa.user_id = $1
                       AND pa.revoked_at IS NULL
               )"#,
        )
        .bind(auth.user_id)
        .fetch_one(&state.db)
        .await
    } else {
        sqlx::query_scalar::<_, i64>(
            r#"SELECT count(*)
               FROM consent_records
               WHERE patient_id IS NOT NULL"#,
        )
        .fetch_one(&state.db)
        .await
    };
    let total = total_query.unwrap_or(0);

    let granted_query = if requires_assignment {
        sqlx::query_scalar::<_, i64>(
            r#"SELECT count(*)
               FROM consent_records cr
               WHERE cr.patient_id IS NOT NULL
                 AND cr.granted = true
                 AND cr.revoked_at IS NULL
                 AND (cr.expires_at IS NULL OR cr.expires_at > now())
                 AND EXISTS (
                     SELECT 1
                     FROM patient_assignments pa
                     WHERE pa.patient_id = cr.patient_id
                       AND pa.user_id = $1
                       AND pa.revoked_at IS NULL
               )"#,
        )
        .bind(auth.user_id)
        .fetch_one(&state.db)
        .await
    } else {
        sqlx::query_scalar::<_, i64>(
            r#"SELECT count(*)
               FROM consent_records
               WHERE patient_id IS NOT NULL
                 AND granted = true
                 AND (expires_at IS NULL OR expires_at > now())
                 AND revoked_at IS NULL"#,
        )
        .fetch_one(&state.db)
        .await
    };
    let granted = granted_query.unwrap_or(0);

    let revoked_query = if requires_assignment {
        sqlx::query_scalar::<_, i64>(
            r#"SELECT count(*)
               FROM consent_records cr
               WHERE cr.patient_id IS NOT NULL
                 AND cr.revoked_at IS NOT NULL
                 AND EXISTS (
                     SELECT 1
                     FROM patient_assignments pa
                     WHERE pa.patient_id = cr.patient_id
                       AND pa.user_id = $1
                       AND pa.revoked_at IS NULL
               )"#,
        )
        .bind(auth.user_id)
        .fetch_one(&state.db)
        .await
    } else {
        sqlx::query_scalar::<_, i64>(
            r#"SELECT count(*)
               FROM consent_records
               WHERE patient_id IS NOT NULL
                 AND revoked_at IS NOT NULL"#,
        )
        .fetch_one(&state.db)
        .await
    };
    let revoked = revoked_query.unwrap_or(0);

    let by_type = if requires_assignment {
        sqlx::query(
            r#"SELECT cr.consent_type,
                      count(*) AS total_count,
                      count(*) FILTER (
                          WHERE cr.granted = true
                            AND cr.revoked_at IS NULL
                            AND (cr.expires_at IS NULL OR cr.expires_at > now())
                      ) AS active_count
               FROM consent_records cr
               WHERE cr.patient_id IS NOT NULL
                 AND EXISTS (
                     SELECT 1
                     FROM patient_assignments pa
                     WHERE pa.patient_id = cr.patient_id
                       AND pa.user_id = $1
                       AND pa.revoked_at IS NULL
               )
               GROUP BY cr.consent_type
               ORDER BY cr.consent_type"#,
        )
        .bind(auth.user_id)
        .fetch_all(&state.db)
        .await
        .unwrap_or_default()
    } else {
        sqlx::query(
            r#"SELECT cr.consent_type,
                      count(*) AS total_count,
                      count(*) FILTER (
                          WHERE cr.granted = true
                            AND cr.revoked_at IS NULL
                            AND (cr.expires_at IS NULL OR cr.expires_at > now())
                      ) AS active_count
               FROM consent_records cr
               WHERE cr.patient_id IS NOT NULL
               GROUP BY cr.consent_type
               ORDER BY cr.consent_type"#,
        )
        .fetch_all(&state.db)
        .await
        .unwrap_or_default()
    };

    let recent_changes = if requires_assignment {
        sqlx::query(
            r#"SELECT cr.id, cr.patient_id, p.patient_id AS patient_pid,
                      concat_ws(' ', p.first_name, p.last_name) AS patient_name,
                      u.name AS user_name, cr.consent_type, cr.granted, cr.granted_at, cr.expires_at, cr.revoked_at
               FROM consent_records cr
               JOIN users u ON u.id = cr.user_id
               JOIN patients p ON p.id = cr.patient_id
               WHERE cr.patient_id IS NOT NULL
                 AND EXISTS (
                     SELECT 1
                     FROM patient_assignments pa
                     WHERE pa.patient_id = cr.patient_id
                       AND pa.user_id = $1
                       AND pa.revoked_at IS NULL
               )
               ORDER BY cr.created_at DESC
               LIMIT 20"#,
        )
        .bind(auth.user_id)
        .fetch_all(&state.db)
        .await
        .unwrap_or_default()
    } else {
        sqlx::query(
            r#"SELECT cr.id, cr.patient_id, p.patient_id AS patient_pid,
                      concat_ws(' ', p.first_name, p.last_name) AS patient_name,
                      u.name AS user_name, cr.consent_type, cr.granted, cr.granted_at, cr.expires_at, cr.revoked_at
               FROM consent_records cr
               JOIN users u ON u.id = cr.user_id
               JOIN patients p ON p.id = cr.patient_id
               WHERE cr.patient_id IS NOT NULL
               ORDER BY cr.created_at DESC
               LIMIT 20"#,
        )
        .fetch_all(&state.db)
        .await
        .unwrap_or_default()
    };

    Json(serde_json::json!({
        "total": total,
        "granted_active": granted,
        "revoked": revoked,
        "by_type": by_type.into_iter().map(|row| serde_json::json!({
            "consent_type": row.try_get::<String, _>("consent_type").unwrap_or_default(),
            "total": row.try_get::<i64, _>("total_count").unwrap_or_default(),
            "active": row.try_get::<i64, _>("active_count").unwrap_or_default(),
        })).collect::<Vec<_>>(),
        "recent_changes": recent_changes.into_iter().map(|row| serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
            "patient_id": row.try_get::<Uuid, _>("patient_id").unwrap_or_else(|_| Uuid::nil()),
            "patient_pid": row.try_get::<String, _>("patient_pid").unwrap_or_default(),
            "patient_name": row.try_get::<String, _>("patient_name").unwrap_or_default(),
            "user_name": row.try_get::<String, _>("user_name").unwrap_or_default(),
            "consent_type": row.try_get::<String, _>("consent_type").unwrap_or_default(),
            "granted": row.try_get::<bool, _>("granted").unwrap_or(false),
            "granted_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("granted_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "expires_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("expires_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "revoked_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("revoked_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        })).collect::<Vec<_>>(),
    }))
    .into_response()
}

async fn expired_consents(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(e) = require_consent_reader(&auth) {
        return e;
    }

    let requires_assignment = access::requires_patient_assignment(auth.role);
    // Explicit patient deny rules before the LIMIT (security review F-015).
    let not_denied =
        match super::patients::patient_not_denied_sql(&state, &auth, "cr.patient_id").await {
            Ok(sql) => sql,
            Err(response) => return response,
        };
    let rows = if requires_assignment {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            r#"SELECT cr.id, cr.patient_id, p.patient_id AS patient_pid,
                      concat_ws(' ', p.first_name, p.last_name) AS patient_name,
                      u.name AS user_name, cr.consent_type, cr.granted_at, cr.expires_at
               FROM consent_records cr
               JOIN users u ON u.id = cr.user_id
               JOIN patients p ON p.id = cr.patient_id
               WHERE cr.patient_id IS NOT NULL
                 AND cr.granted = true
                 AND cr.revoked_at IS NULL
                 AND cr.expires_at IS NOT NULL
                 AND cr.expires_at < now()
                 AND EXISTS (
                     SELECT 1
                     FROM patient_assignments pa
                     WHERE pa.patient_id = cr.patient_id
                       AND pa.user_id = $1
                       AND pa.revoked_at IS NULL
               )
                 AND {not_denied}
               ORDER BY cr.expires_at ASC
               LIMIT 100"#
        )))
        .bind(auth.user_id)
        .fetch_all(&state.db)
        .await
    } else {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            r#"SELECT cr.id, cr.patient_id, p.patient_id AS patient_pid,
                      concat_ws(' ', p.first_name, p.last_name) AS patient_name,
                      u.name AS user_name, cr.consent_type, cr.granted_at, cr.expires_at
               FROM consent_records cr
               JOIN users u ON u.id = cr.user_id
               JOIN patients p ON p.id = cr.patient_id
               WHERE cr.patient_id IS NOT NULL
                 AND cr.granted = true
                 AND cr.revoked_at IS NULL
                 AND cr.expires_at IS NOT NULL
                 AND cr.expires_at < now()
                 AND {not_denied}
               ORDER BY cr.expires_at ASC
               LIMIT 100"#
        )))
        .fetch_all(&state.db)
        .await
    };

    match rows {
        Ok(rows) => {
            let data: Vec<serde_json::Value> = rows
                .into_iter()
                .map(|row| {
                    serde_json::json!({
                        "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                        "patient_id": row.try_get::<Uuid, _>("patient_id").unwrap_or_else(|_| Uuid::nil()),
                        "patient_pid": row.try_get::<String, _>("patient_pid").unwrap_or_default(),
                        "patient_name": row.try_get::<String, _>("patient_name").unwrap_or_default(),
                        "user_name": row.try_get::<String, _>("user_name").unwrap_or_default(),
                        "consent_type": row.try_get::<String, _>("consent_type").unwrap_or_default(),
                        "granted_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("granted_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "expires_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("expires_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                    })
                })
                .collect();
            Json(data).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "expired consents");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        }
    }
}

async fn ensure_patient_visible(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    let exists =
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM patients WHERE id = $1)")
            .bind(patient_id)
            .fetch_one(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, patient_id = %patient_id, "check patient existence");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate patient",
                )
            })?;

    if !exists {
        return Err(err(StatusCode::NOT_FOUND, "Patient not found"));
    }

    if auth.role == Role::Ceo {
        return Ok(());
    }

    // The card's rule (security review F-007/F-015): an explicit deny closes
    // the patient for every role; an assignment-scoped role needs its
    // assignment or an explicit allow.
    let failed = |e: sqlx::Error| {
        tracing::error!(error = %e, patient_id = %patient_id, "check patient access");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate patient access",
        )
    };
    let visible = if access::requires_patient_assignment(auth.role) {
        access::staff_user_can_view_patient(&state.db, auth.user_id, auth.role, patient_id)
            .await
            .map_err(failed)?
    } else {
        // Only an explicit rule closes the patient here: the IT admin reviews
        // privacy requests across the system boundary that keeps him off the
        // patient card.
        !matches!(
            access::resolve_explicit_resource_access(
                &state.db,
                auth.user_id,
                auth.role,
                gmed_domain::access::resource_access::ResourceAccessRequest {
                    resource_type: gmed_domain::access::resource_access::ResourceType::Patient,
                    resource_id: patient_id,
                    capability: gmed_domain::access::resource_access::AccessCapability::View,
                    is_medical: false,
                },
            )
            .await
            .map_err(failed)?,
            gmed_domain::access::resource_access::ResourceAccessDecision::Deny(_)
        )
    };

    if visible {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
    }
}

async fn fetch_privacy_request_meta(
    state: &AppState,
    request_id: Uuid,
) -> Result<PrivacyRequestMeta, axum::response::Response> {
    match sqlx::query(
        r#"SELECT id, patient_id, request_type, source, status, reason,
                  COALESCE(context, '{}'::jsonb) ? 'identity_verification' AS identity_verified
           FROM patient_privacy_requests
           WHERE id = $1"#,
    )
    .bind(request_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => Ok(PrivacyRequestMeta {
            id: row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
            patient_id: row
                .try_get::<Uuid, _>("patient_id")
                .unwrap_or_else(|_| Uuid::nil()),
            request_type: row.try_get::<String, _>("request_type").unwrap_or_default(),
            source: row.try_get::<String, _>("source").unwrap_or_default(),
            status: row.try_get::<String, _>("status").unwrap_or_default(),
            reason: row
                .try_get::<Option<String>, _>("reason")
                .unwrap_or_default(),
            identity_verified: row.try_get::<bool, _>("identity_verified").unwrap_or(false),
        }),
        Ok(None) => Err(err(StatusCode::NOT_FOUND, "Privacy request not found")),
        Err(e) => {
            tracing::error!(error = %e, request_id = %request_id, "load privacy request");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load privacy request",
            ))
        }
    }
}

async fn fetch_privacy_request_payload(
    state: &AppState,
    request_id: Uuid,
) -> Result<Value, axum::response::Response> {
    match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT {PRIVACY_REQUEST_COLUMNS}
           FROM patient_privacy_requests pr
           JOIN patients p ON p.id = pr.patient_id
           JOIN users rq ON rq.id = pr.requested_by
           LEFT JOIN users rv ON rv.id = pr.reviewed_by
           LEFT JOIN users ex ON ex.id = pr.executed_by
           WHERE pr.id = $1"#
    )))
    .bind(request_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => Ok(map_privacy_request_row(&row)),
        Ok(None) => Err(err(StatusCode::NOT_FOUND, "Privacy request not found")),
        Err(e) => {
            tracing::error!(error = %e, request_id = %request_id, "load privacy request payload");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load privacy request",
            ))
        }
    }
}

async fn load_patient_record_summary(
    state: &AppState,
    patient_id: Uuid,
) -> Result<Value, axum::response::Response> {
    match sqlx::query(
        r#"SELECT
               (SELECT count(*) FROM appointments WHERE patient_id = $1) AS appointments_count,
               (SELECT count(*) FROM cases WHERE patient_id = $1) AS cases_count,
               (SELECT count(*) FROM orders WHERE patient_id = $1) AS orders_count,
               (SELECT count(*) FROM documents WHERE patient_id = $1) AS documents_count,
               (SELECT count(*) FROM invoices WHERE patient_id = $1) AS invoices_count,
               (SELECT count(*) FROM patient_assignments WHERE patient_id = $1 AND revoked_at IS NULL) AS active_assignments_count"#,
    )
    .bind(patient_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => Ok(json!({
            "appointments": row.try_get::<i64, _>("appointments_count").unwrap_or_default(),
            "cases": row.try_get::<i64, _>("cases_count").unwrap_or_default(),
            "orders": row.try_get::<i64, _>("orders_count").unwrap_or_default(),
            "documents": row.try_get::<i64, _>("documents_count").unwrap_or_default(),
            "invoices": row.try_get::<i64, _>("invoices_count").unwrap_or_default(),
            "active_assignments": row.try_get::<i64, _>("active_assignments_count").unwrap_or_default(),
        })),
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "load patient record summary");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to inspect patient retention context",
            ))
        }
    }
}

async fn load_numeric_setting(state: &AppState, key: &str, default: i64) -> i64 {
    match sqlx::query(r#"SELECT value::TEXT AS value_text FROM system_settings WHERE key = $1"#)
        .bind(key)
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(row)) => row
            .try_get::<String, _>("value_text")
            .ok()
            .and_then(|value| value.trim_matches('"').parse::<i64>().ok())
            .unwrap_or(default),
        _ => default,
    }
}

async fn has_open_privacy_request(
    state: &AppState,
    patient_id: Uuid,
    request_type: &str,
) -> Result<bool, axum::response::Response> {
    sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1
               FROM patient_privacy_requests
               WHERE patient_id = $1
                 AND request_type = $2
                 AND status IN ('requested', 'retention_hold', 'approved')
           )"#,
    )
    .bind(patient_id)
    .bind(request_type)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, request_type, "check open privacy request");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate privacy request state",
        )
    })
}

/// Title and text of a privacy outcome notice in every language of the
/// stored patient notices; `title`/`body` are the English wording.
fn privacy_outcome_notice_texts(
    kind: &str,
    title: &str,
    body: &str,
) -> (
    crate::patient_notice_language::Texts,
    crate::patient_notice_language::Texts,
) {
    use crate::patient_notice_language::Texts;
    match kind {
        "privacy_request_completed" => (
            Texts::new(
                "Datenschutzanfrage erledigt",
                "Запрос по приватности выполнен",
                "Запит щодо приватності виконано",
                title,
            ),
            Texts::new(
                "Ihre Datenschutzanfrage wurde erledigt.",
                "Ваш запрос по приватности выполнен.",
                "Ваш запит щодо приватності виконано.",
                body,
            ),
        ),
        "privacy_request_rejected" => (
            Texts::new(
                "Datenschutzanfrage abgelehnt",
                "Запрос по приватности отклонён",
                "Запит щодо приватності відхилено",
                title,
            ),
            Texts::new(
                "Ihre Datenschutzanfrage wurde abgelehnt. Der Grund steht bei der Anfrage.",
                "Ваш запрос по приватности отклонён. Причина указана в запросе.",
                "Ваш запит щодо приватності відхилено. Причину вказано в запиті.",
                body,
            ),
        ),
        _ => (Texts::same(title), Texts::same(body)),
    }
}

/// Tells the patient that the privacy request they filed was completed or
/// refused (owner decision 2026-11-10; global QA: the portal promised «we
/// will tell you» and nothing arrived). Goes to the requester's portal login
/// and the patient's other active portal logins; a request staff or the
/// retention sweep raised (`admin_intake`, `legal_hold`) notifies nobody.
/// The portal words the notice from `kind` and `params.request_type`
/// (`frontend/src/lib/notification-copy.ts`); `title`/`body` are the English
/// fallback. It names no reason: the refusal's reason is on the privacy page.
async fn notify_patient_of_privacy_outcome(
    state: &AppState,
    request_id: Uuid,
    request_type: &str,
    kind: &str,
    title: &str,
    body: &str,
) {
    // Stored in the login's language (`crate::patient_notice_language`);
    // `title`/`body` are the English wording.
    let (title_texts, body_texts) = privacy_outcome_notice_texts(kind, title, body);
    let insert_sql = format!(
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, params)
           SELECT u.id, $2,
                  {title_sql},
                  {body_sql},
                  'privacy_request', pr.id, $5
           FROM patient_privacy_requests pr
           JOIN users u
             ON u.is_active = true
            AND u.role = 'patient'
            AND (
                u.id = pr.requested_by
                OR EXISTS (
                    SELECT 1 FROM patient_assignments pa
                    WHERE pa.user_id = u.id
                      AND pa.patient_id = pr.patient_id
                      AND pa.revoked_at IS NULL
                )
            )
           WHERE pr.id = $1
             AND pr.source = 'patient_request'
           RETURNING id, user_id"#,
        title_sql = crate::patient_notice_language::text_sql("$3", "u", "pr.patient_id"),
        body_sql = crate::patient_notice_language::text_sql("$4", "u", "pr.patient_id"),
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe::<&str>(&insert_sql))
        .bind(request_id)
        .bind(kind)
        .bind(title_texts.to_json())
        .bind(body_texts.to_json())
        .bind(json!({ "request_type": request_type }))
        .fetch_all(&state.db)
        .await;
    let rows = match rows {
        Ok(rows) => rows,
        Err(e) => {
            // The decision itself is stored; the audit records it.
            tracing::error!(error = %e, request_id = %request_id, kind, "notify patient of privacy outcome");
            return;
        }
    };
    for row in rows {
        let notification_id = row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil());
        let user_id = row
            .try_get::<Uuid, _>("user_id")
            .unwrap_or_else(|_| Uuid::nil());
        if notification_id != Uuid::nil() && user_id != Uuid::nil() {
            crate::realtime::publish_notification_event(
                state,
                user_id,
                "notification.created",
                Some(notification_id),
                json!({
                    "entity_type": "privacy_request",
                    "entity_id": request_id,
                }),
            )
            .await;
        }
    }
}

struct PrivacyExecutionOutcome {
    execution: Value,
    post_commit_cleanup_files: Vec<String>,
    post_commit_chat_attachments: Vec<String>,
    post_commit_audit_events: Vec<audit::AuditEvent>,
    post_commit_patient_events: Vec<(String, Value)>,
}

async fn complete_privacy_request_execution(
    state: &AppState,
    patient_id: Uuid,
    request_id: Uuid,
    request_type: &str,
    actor_id: Uuid,
) -> Result<Value, axum::response::Response> {
    let mut tx = state.db.begin().await.map_err(|e| {
        tracing::error!(error = %e, request_id = %request_id, "begin privacy request execution transaction");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to execute privacy request",
        )
    })?;

    // Lock the request row BEFORE performing any irreversible mutation so a
    // concurrent rejection or duplicate execution can never run erasure twice
    // or erase data after a request was rejected.
    let current_row = sqlx::query(
        r#"SELECT status, request_type, patient_id
           FROM patient_privacy_requests
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(request_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, request_id = %request_id, "lock privacy request for execution");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to execute privacy request",
        )
    })?;
    let Some(current_row) = current_row else {
        return Err(err(StatusCode::NOT_FOUND, "Privacy request not found"));
    };
    let locked_status: String = current_row.try_get("status").unwrap_or_default();
    if locked_status != "approved" {
        return Err(err(
            StatusCode::CONFLICT,
            if locked_status == "completed" {
                "Privacy request was already executed"
            } else {
                "Privacy request must be approved before execution"
            },
        ));
    }
    let locked_type: String = current_row
        .try_get("request_type")
        .unwrap_or_else(|_| request_type.to_string());
    let locked_patient_id: Uuid = current_row.try_get("patient_id").unwrap_or(patient_id);

    // Dispatch by name: an unknown type must never fall through to erasure.
    let outcome = match locked_type.as_str() {
        "restriction" => {
            apply_processing_restriction_in_tx(&mut tx, locked_patient_id, request_id, actor_id)
                .await?
        }
        "third_party_revoke" => {
            revoke_third_party_consents_in_tx(&mut tx, locked_patient_id, request_id, actor_id)
                .await?
        }
        "erasure" => {
            anonymize_patient_record_in_tx(
                &mut tx,
                &state.message_keys,
                locked_patient_id,
                request_id,
                actor_id,
            )
            .await?
        }
        // Answered by staff outside the system (export handed over, data
        // corrected, objection assessed); execution records that it was done.
        "access" | "rectification" | "portability" | "objection" => PrivacyExecutionOutcome {
            execution: json!({
                "mode": "manual_fulfilment",
                "request_type": locked_type,
            }),
            post_commit_cleanup_files: Vec::new(),
            post_commit_chat_attachments: Vec::new(),
            post_commit_audit_events: Vec::new(),
            post_commit_patient_events: Vec::new(),
        },
        _ => {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Unknown privacy request type",
            ));
        }
    };

    let executed_at = Utc::now();
    // Atomically mark the request completed inside the same transaction as the
    // mutation above.
    let completed = sqlx::query(
        r#"UPDATE patient_privacy_requests
           SET status = 'completed',
               executed_by = $2,
               executed_at = $3,
               updated_at = now(),
               context = COALESCE(context, '{}'::jsonb) || $4
           WHERE id = $1 AND status = 'approved'"#,
    )
    .bind(request_id)
    .bind(actor_id)
    .bind(executed_at)
    .bind(json!({ "execution": outcome.execution }))
    .execute(&mut *tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, request_id = %request_id, "complete privacy request");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to finalize privacy request",
        )
    })?;
    if completed.rows_affected() == 0 {
        return Err(err(
            StatusCode::CONFLICT,
            "Privacy request was already executed",
        ));
    }

    for event in &outcome.post_commit_audit_events {
        audit::write_in_transaction(&mut tx, event)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, request_id = %request_id, "write privacy execution audit");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to finalize privacy request",
                )
            })?;
    }

    tx.commit().await.map_err(|e| {
        tracing::error!(error = %e, request_id = %request_id, "commit privacy request execution");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to finalize privacy request",
        )
    })?;

    // Blobs and chat attachments are removed strictly AFTER commit so a rolled
    // back or conflicted execution never destroys files on disk.
    if !outcome.post_commit_chat_attachments.is_empty() {
        let _ = remove_redacted_chat_attachments(
            locked_patient_id,
            outcome.post_commit_chat_attachments,
        )
        .await;
    }
    for storage_key in &outcome.post_commit_cleanup_files {
        super::documents::remove_document_blob(storage_key).await;
    }
    for (event_type, payload) in outcome.post_commit_patient_events {
        crate::realtime::publish_patient_event(
            state,
            Some(actor_id),
            &event_type,
            locked_patient_id,
            payload,
        )
        .await;
    }

    let execution = outcome.execution;
    let request_type = locked_type.as_str();
    let patient_id = locked_patient_id;

    // A parent's login that stays (another child) lost the request with the
    // erased record: nothing in the portal said it was done (QA 2026-11-01,
    // R5-3). The notice names nobody; a disabled login gets none.
    if request_type == "erasure"
        && let Err(e) = sqlx::query(
            r#"INSERT INTO user_notifications (user_id, kind, title, body, params)
               SELECT u.id, 'privacy_erasure_completed', 'Erasure completed',
                      'The deletion you requested has been carried out.', '{}'::jsonb
               FROM patient_privacy_requests pr
               JOIN users u ON u.id = pr.requested_by
               WHERE pr.id = $1 AND u.role = 'patient' AND u.is_active"#,
        )
        .bind(request_id)
        .execute(&state.db)
        .await
    {
        // The erasure itself is done; the audit below records it.
        tracing::error!(error = %e, request_id = %request_id, "notify erasure requester");
    }
    // Every other request the patient filed: told that it is done. A data
    // copy is fetched by the patient («Export my data»); the portal says so.
    if request_type != "erasure" {
        notify_patient_of_privacy_outcome(
            state,
            request_id,
            request_type,
            "privacy_request_completed",
            "Privacy request completed",
            "Your privacy request has been completed.",
        )
        .await;
    }

    state.audit_sender.try_send(audit::domain_event(
        "privacy_request_executed",
        Some(actor_id),
        "patient",
        Some(patient_id),
        json!({
            "request_id": request_id,
            "request_type": request_type,
            "executed_at": executed_at.to_rfc3339(),
            "execution": execution,
        }),
    ));

    crate::realtime::publish_privacy_request_event(
        state,
        Some(actor_id),
        "privacy_request.executed",
        request_id,
        json!({
            "patient_id": patient_id,
            "request_type": request_type,
            "status": "completed",
            "executed_at": executed_at.to_rfc3339(),
            "execution": execution.clone(),
        }),
    )
    .await;

    Ok(json!({
        "ok": true,
        "request_id": request_id,
        "patient_id": patient_id,
        "request_type": request_type,
        "execution": execution,
    }))
}

async fn apply_processing_restriction_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
    request_id: Uuid,
    actor_id: Uuid,
) -> Result<PrivacyExecutionOutcome, axum::response::Response> {
    let restricted_at = Utc::now();
    let restriction_payload = json!({
        "processing_restricted": true,
        "processing_restricted_at": restricted_at.to_rfc3339(),
        "processing_restriction_request_id": request_id.to_string(),
        "processing_restriction_by": actor_id.to_string(),
    });

    sqlx::query(
        r#"UPDATE patients
           SET legal_status = COALESCE(legal_status, '{}'::jsonb) || $2,
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .bind(restriction_payload)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "apply processing restriction");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to apply processing restriction",
        )
    })?;

    Ok(PrivacyExecutionOutcome {
        execution: json!({
            "mode": "restriction",
            "restricted": true,
            "restricted_at": restricted_at.to_rfc3339(),
        }),
        post_commit_cleanup_files: Vec::new(),
        post_commit_chat_attachments: Vec::new(),
        post_commit_audit_events: Vec::new(),
        post_commit_patient_events: Vec::new(),
    })
}

/// Replaces everything that identifies a patient with the neutral label
/// `anon` and records `legal_status_patch` on the file. The single definition
/// of "anonymise a patient row": the Art. 17 erasure and the purge of a lead's
/// prospect that cannot be deleted both use it.
pub(crate) async fn anonymize_patient_identity(
    executor: impl sqlx::PgExecutor<'_>,
    patient_id: Uuid,
    anon: &str,
    legal_status_patch: Value,
) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
    // The log of sign-in e-mails names the address, so it goes in the same
    // statement as the identity.
    sqlx::query(
        r#"WITH removed_login_emails AS (
               DELETE FROM portal_login_emails WHERE patient_id = $1
           ), removed_custom_values AS (
               DELETE FROM custom_field_values WHERE entity_id = $1
                  AND field_id IN (SELECT id FROM custom_fields WHERE entity_type = 'patient')
           ), removed_consent_choices AS (
               -- The patient's own consent changes name trusted persons.
               DELETE FROM consent_form_choices WHERE patient_id = $1
                  AND source IN ('patient_staff', 'patient_portal')
           )
           UPDATE patients
           SET patient_id = $2,
               title = NULL,
               first_name = $2,
               last_name = $2,
               birth_date = DATE '1900-01-01',
               gender = 'diverse',
               nationality = NULL,
               residence_country = NULL,
               languages = '{}',
               functional_labels = '{}',
               phone_primary = NULL,
               phone_secondary = NULL,
               email = NULL,
               address_supplement = NULL,
               address_street = NULL,
               address_city = NULL,
               address_zip = NULL,
               address_country = NULL,
               insurance_provider = NULL,
               insurance_number = NULL,
               insurance_type = NULL,
               emergency_contact_name = NULL,
               emergency_contact_phone = NULL,
               emergency_contact_relation = NULL,
               notes = NULL,
               passport_number = NULL,
               passport_expiry = NULL,
               clinical_warnings = NULL,
               intake_profile = '{}'::jsonb,
               lead_snapshot = '{}'::jsonb,
               is_active = false,
               -- is_active is dual-written with the lifecycle: an erased
               -- file is no longer an active one.
               lifecycle_status = CASE WHEN lifecycle_status = 'active' THEN 'inactive'
                                       ELSE lifecycle_status END,
               inactive_since = CASE WHEN lifecycle_status IN ('active', 'inactive')
                                     THEN COALESCE(inactive_since, now())
                                     ELSE inactive_since END,
               legal_status = COALESCE(legal_status, '{}'::jsonb) || $3,
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .bind(anon)
    .bind(legal_status_patch)
    .execute(executor)
    .await
}

/// What the erasure did with the relatives, guardians and payers recorded on
/// the patient (`patient_relations`).
#[derive(Debug, Default, Clone, Copy, serde::Serialize)]
struct ErasedRelations {
    /// Deleted: no business record names them.
    removed: u64,
    /// Kept as the payer, invoice recipient or contracting party of an
    /// invoice, order or framework contract, without phone and notes.
    kept_for_business_records: u64,
    /// Relations of other patients that named the erased patient (linked to
    /// the record) and were deleted: no business record names them.
    linked_removed: u64,
    /// Such relations kept for a business record of the other patient,
    /// without phone and notes and unlinked from the erased record unless a
    /// released invoice is addressed to them (its recipient is frozen).
    linked_kept: u64,
}

/// A relation that an invoice, an order (payer or contracting party) or a
/// framework contract names (`relation` is the alias of `patient_relations`).
const RELATION_NAMED_BY_BUSINESS_RECORD_SQL: &str = r#"(
    EXISTS (SELECT 1 FROM invoices invoice
            WHERE invoice.payer_patient_relation_id = relation.id)
    OR EXISTS (SELECT 1 FROM orders o
               WHERE o.payer_patient_relation_id = relation.id
                  OR relation.id = ANY(o.contracting_relation_ids))
    OR EXISTS (SELECT 1 FROM framework_contracts contract
               WHERE relation.id = ANY(contract.contracting_relation_ids))
)"#;

/// The patient's relations (`patient_relations`: relatives, guardians,
/// payers). One that no invoice, order or framework contract names is deleted.
/// One they name is the payer, invoice recipient or contracting party of that
/// business record, which commercial and tax law oblige the agency to keep
/// (§ 14 Abs. 4 UStG, § 257 HGB, § 147 AO; Art. 17 Abs. 3 lit. b DSGVO): it
/// keeps its name and billing address, and loses the phone, the notes and the
/// emergency-contact and default-payer flags. A released invoice keeps its
/// frozen recipient (`recipient_snapshot`) either way. Runs before the
/// sanctions purge, which drops the screening these changes queue.
///
/// The relations of other patients that name the erased patient (linked to
/// the record, `related_patient_id`) are the erased person's data too and
/// follow the same rule: deleted with their screening results unless a
/// business record of that patient names them; a kept one loses phone, notes
/// and flags and is unlinked from the erased record, unless a released
/// invoice is addressed to it (the recipient identity it froze stays).
async fn erase_patient_relations_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
) -> Result<ErasedRelations, sqlx::Error> {
    let kept: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT relation.id
           FROM patient_relations relation
           WHERE relation.patient_id = $1
             AND {RELATION_NAMED_BY_BUSINESS_RECORD_SQL}
           FOR UPDATE OF relation"#
    )))
    .bind(patient_id)
    .fetch_all(&mut **tx)
    .await?;
    let linked_kept: Vec<(Uuid, bool)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        r#"SELECT relation.id,
                  EXISTS (SELECT 1 FROM invoices invoice
                          WHERE invoice.payer_patient_relation_id = relation.id
                            AND invoice.released_at IS NOT NULL) AS frozen
           FROM patient_relations relation
           WHERE relation.related_patient_id = $1
             AND relation.patient_id <> $1
             AND {RELATION_NAMED_BY_BUSINESS_RECORD_SQL}
           FOR UPDATE OF relation"#
    )))
    .bind(patient_id)
    .fetch_all(&mut **tx)
    .await?;
    let linked_kept_ids: Vec<Uuid> = linked_kept.iter().map(|(id, _)| *id).collect();
    let linked_frozen_ids: Vec<Uuid> = linked_kept
        .iter()
        .filter(|(_, frozen)| *frozen)
        .map(|(id, _)| *id)
        .collect();
    let linked_removed_ids: Vec<Uuid> = sqlx::query_scalar(
        r#"DELETE FROM patient_relations
           WHERE related_patient_id = $1
             AND patient_id <> $1
             AND NOT (id = ANY($2))
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(&linked_kept_ids)
    .fetch_all(&mut **tx)
    .await?;
    let linked_kept_count = sqlx::query(
        r#"UPDATE patient_relations
           SET phone = NULL,
               notes = NULL,
               is_emergency_contact = false,
               is_default_payer = false,
               related_patient_id = CASE WHEN id = ANY($2) THEN related_patient_id END
           WHERE id = ANY($1)"#,
    )
    .bind(&linked_kept_ids)
    .bind(&linked_frozen_ids)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    // The other patients' screening of a deleted relation went with it.
    crate::sanctions::screening::purge_for_relations_in_tx(tx, &linked_removed_ids).await?;
    let removed =
        sqlx::query("DELETE FROM patient_relations WHERE patient_id = $1 AND NOT (id = ANY($2))")
            .bind(patient_id)
            .bind(&kept)
            .execute(&mut **tx)
            .await?
            .rows_affected();
    let kept_for_business_records = sqlx::query(
        r#"UPDATE patient_relations
           SET phone = NULL,
               notes = NULL,
               is_emergency_contact = false,
               is_default_payer = false
           WHERE id = ANY($1)"#,
    )
    .bind(&kept)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    Ok(ErasedRelations {
        removed,
        kept_for_business_records,
        linked_removed: linked_removed_ids.len() as u64,
        linked_kept: linked_kept_count,
    })
}

/// What the erasure scrubbed in the free text of the patient's tasks and
/// appointments (rows whose text named the patient).
#[derive(Debug, Default, Clone, Copy, serde::Serialize)]
struct ScrubbedFreeText {
    tasks: u64,
    task_comments: u64,
    task_checklist_items: u64,
    /// Entries of the tasks' history (append-only except for the erasure).
    task_events: u64,
    appointments: u64,
    appointment_checklists: u64,
    appointment_communications: u64,
    interpreter_reports: u64,
    appointment_requests: u64,
    /// Shared internal notes that named the patient (they link to no patient,
    /// so only the strong identifiers are looked for).
    internal_notes: u64,
    /// Recommendations and the decisions on them (QA 2026-11-01): title, notes.
    recommendations: u64,
    /// Reminders of the patient's appointments and tasks.
    reminders: u64,
    /// Card entries, clinical notes and sections of the record that named the
    /// patient: diagnoses, medication, findings, warnings, the episode's rows.
    clinical_notes: u64,
    /// Entries of the record's version history (append-only except for the
    /// erasure) whose snapshots named the patient.
    clinical_versions: u64,
    /// Feedback forms: comments, improvement notes, staff notes.
    feedback: u64,
    /// Running notes of the patient's orders and interpreter preferences.
    order_notes: u64,
    /// Attachments of the patient's tasks whose files were deleted (the row
    /// stays as the record that a file was there).
    task_attachments_deleted: u64,
    removed_notifications: u64,
    /// Stored realtime events (catch-up of open pages) of the patient: they
    /// repeat titles with the name and the patient number.
    removed_realtime_events: u64,
}

/// The words that identify the patient in free text (see
/// [`load_identity_terms_in_tx`]).
struct IdentityTerms {
    /// Everything, for text linked to the patient.
    all: Vec<String>,
    /// Without the first or last name alone and without the street, for
    /// text that links to no patient (a common first name must not change
    /// unrelated notes).
    strong: Vec<String>,
}

/// The words that identify the patient in free text, read before the record
/// is anonymised: the names (alone and together), the patient number, e-mail,
/// phone numbers (also the extra contacts), passport and insurance number,
/// street, and the emergency contact. Two characters at least (a shorter name
/// is left as it is); the longest first, so a full name is replaced as one.
async fn load_identity_terms_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
) -> Result<IdentityTerms, sqlx::Error> {
    let Some(row) = sqlx::query(
        r#"SELECT patient_id, first_name, last_name, email, phone_primary, phone_secondary,
                  passport_number, insurance_number, address_supplement, address_street,
                  emergency_contact_name, emergency_contact_phone
           FROM patients WHERE id = $1"#,
    )
    .bind(patient_id)
    .fetch_optional(&mut **tx)
    .await?
    else {
        return Ok(IdentityTerms {
            all: Vec::new(),
            strong: Vec::new(),
        });
    };
    let text = |column: &str| {
        row.try_get::<Option<String>, _>(column)
            .ok()
            .flatten()
            .map(|value| value.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|value| !value.is_empty())
    };
    let first = text("first_name");
    let last = text("last_name");
    let mut terms: Vec<String> = Vec::new();
    if let (Some(first), Some(last)) = (&first, &last) {
        terms.push(format!("{first} {last}"));
        terms.push(format!("{last} {first}"));
        terms.push(format!("{last}, {first}"));
    }
    for column in [
        "patient_id",
        "email",
        "phone_primary",
        "phone_secondary",
        "passport_number",
        "insurance_number",
        "emergency_contact_name",
        "emergency_contact_phone",
    ] {
        terms.extend(text(column));
    }
    let contacts: Vec<String> =
        sqlx::query_scalar("SELECT value FROM patient_contacts WHERE patient_id = $1")
            .bind(patient_id)
            .fetch_all(&mut **tx)
            .await?;
    terms.extend(contacts.into_iter().map(|value| value.trim().to_string()));
    let tidy = |mut terms: Vec<String>| {
        let mut seen = std::collections::HashSet::new();
        terms.retain(|term| term.chars().count() >= 2 && seen.insert(term.to_lowercase()));
        terms.sort_by_key(|term| std::cmp::Reverse(term.chars().count()));
        terms
    };
    let strong = tidy(terms.clone());
    // The street, and either name alone, only where the text belongs to
    // the patient (a shared note may name the same street or first name).
    terms.extend(text("address_supplement"));
    terms.extend(text("address_street"));
    terms.extend(first);
    terms.extend(last);
    Ok(IdentityTerms {
        all: tidy(terms),
        strong,
    })
}

/// The `UPDATE` that replaces the patient's words in the text columns of the
/// rows `filter` selects (`$1` in the filter, `$2` the pattern, `$3` the
/// replacement). A column with a length limit keeps it: the replaced text is
/// cut to the limit, so the erasure never fails on a check constraint.
fn scrub_statement(table: &str, columns: &[(&str, Option<u32>)], filter: &str) -> String {
    let set = columns
        .iter()
        .map(|(column, limit)| match limit {
            Some(limit) => {
                format!("{column} = left(regexp_replace({column}, $2, $3, 'gi'), {limit})")
            }
            None => format!("{column} = regexp_replace({column}, $2, $3, 'gi')"),
        })
        .collect::<Vec<_>>()
        .join(", ");
    let matches = columns
        .iter()
        .map(|(column, _)| format!("{column} ~* $2"))
        .collect::<Vec<_>>()
        .join(" OR ");
    format!("UPDATE {table} SET {set} WHERE ({filter}) AND ({matches})")
}

/// The same for JSON columns: every text value of the column, at any depth;
/// keys, numbers and flags stay. Same placeholders as [`scrub_statement`].
fn scrub_jsonb_statement(table: &str, columns: &[&str], filter: &str) -> String {
    let scrubbed = |column: &str| format!("gmed_scrub_jsonb_text({column}, $2, $3)");
    let set = columns
        .iter()
        .map(|column| format!("{column} = {}", scrubbed(column)))
        .collect::<Vec<_>>()
        .join(", ");
    let changed = columns
        .iter()
        .map(|column| format!("{column} IS DISTINCT FROM {}", scrubbed(column)))
        .collect::<Vec<_>>()
        .join(" OR ");
    format!("UPDATE {table} SET {set} WHERE ({filter}) AND ({changed})")
}

/// A PostgreSQL regular expression (ARE) that finds any of the terms as a
/// whole word, case-insensitively with the flag `i`: the character before is
/// kept in group 1, the one after is only looked at. `None` without terms.
fn identity_terms_pattern(terms: &[String]) -> Option<String> {
    if terms.is_empty() {
        return None;
    }
    let escaped: Vec<String> = terms
        .iter()
        .map(|term| {
            term.chars()
                .flat_map(|ch| {
                    let special = matches!(
                        ch,
                        '\\' | '^'
                            | '$'
                            | '.'
                            | '|'
                            | '?'
                            | '*'
                            | '+'
                            | '('
                            | ')'
                            | '['
                            | ']'
                            | '{'
                            | '}'
                    );
                    special
                        .then_some('\\')
                        .into_iter()
                        .chain(std::iter::once(ch))
                })
                .collect()
        })
        .collect();
    Some(format!(
        "(^|[^[:alnum:]_])({})(?=[^[:alnum:]_]|$)",
        escaped.join("|")
    ))
}

/// The free text of the patient's tasks and appointments names the patient
/// (audit 2026-10-01, item 1/15): titles, descriptions, notes, locations,
/// comments and checklist items of the tasks of the patient, of the
/// patient's appointments and orders, the appointments' notes, checklists,
/// clinic communication and interpreter reports, and the patient's own
/// appointment requests. Every mention of the patient (names, number,
/// contacts) becomes the anonymised label; dates, statuses, hours and amounts
/// stay for the business records. A text with a length limit is cut to it
/// after the replacement, so a long label never fails the erasure. The shared
/// internal notes link to no patient: there only the strong identifiers are
/// replaced (full name, number, contacts, documents), not a first or last
/// name alone. Notifications about these tasks and appointments go, like the
/// patient's own. Runs before the record is anonymised (the terms come from
/// it).
fn build_identity_terms_regexes(terms: &[String]) -> Option<(regex::Regex, Vec<regex::Regex>)> {
    if terms.is_empty() {
        return None;
    }
    let escaped: Vec<String> = terms.iter().map(|term| regex::escape(term)).collect();
    let combined = regex::Regex::new(&format!("(?i)(?:{})", escaped.join("|"))).ok()?;
    let anchored = escaped
        .into_iter()
        .filter_map(|part| regex::Regex::new(&format!("(?i)\\A(?:{part})")).ok())
        .collect();
    Some((combined, anchored))
}

fn is_identity_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn scrub_text_whole_words(
    text: &str,
    combined: &regex::Regex,
    anchored: &[regex::Regex],
    anon: &str,
    limit: Option<usize>,
) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut last_copied = 0usize;
    let mut cursor = 0usize;
    let mut changed = false;

    while cursor < text.len() {
        let Some(m) = combined.find_at(text, cursor) else {
            break;
        };
        let left_ok = text[..m.start()]
            .chars()
            .next_back()
            .is_none_or(|c| !is_identity_word_char(c));
        let matched_end = if left_ok {
            let right_ok = text[m.end()..]
                .chars()
                .next()
                .is_none_or(|c| !is_identity_word_char(c));
            if right_ok {
                Some(m.end())
            } else {
                anchored.iter().find_map(|re| {
                    let sub = re.find(&text[m.start()..])?;
                    let abs_end = m.start() + sub.end();
                    let sub_right_ok = text[abs_end..]
                        .chars()
                        .next()
                        .is_none_or(|c| !is_identity_word_char(c));
                    sub_right_ok.then_some(abs_end)
                })
            }
        } else {
            None
        };

        if let Some(end) = matched_end {
            out.push_str(&text[last_copied..m.start()]);
            out.push_str(anon);
            last_copied = end;
            cursor = end;
            changed = true;
        } else {
            let step = text[m.start()..].chars().next().map_or(1, char::len_utf8);
            cursor = m.start() + step;
        }
    }

    if !changed {
        return None;
    }
    out.push_str(&text[last_copied..]);
    if let Some(max_chars) = limit
        && out.chars().count() > max_chars
    {
        out = out.chars().take(max_chars).collect();
    }
    Some(out)
}

async fn scrub_patient_free_text_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    keys: &crate::crypto::KeyRegistry,
    patient_id: Uuid,
    anon: &str,
) -> Result<ScrubbedFreeText, sqlx::Error> {
    let terms = load_identity_terms_in_tx(tx, patient_id).await?;
    let mut scrubbed = ScrubbedFreeText::default();
    let appointment_ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM appointments WHERE patient_id = $1")
            .bind(patient_id)
            .fetch_all(&mut **tx)
            .await?;
    let task_ids: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT id FROM tasks
           WHERE patient_id = $1
              OR appointment_id = ANY($2)
              OR order_id IN (SELECT id FROM orders WHERE patient_id = $1)"#,
    )
    .bind(patient_id)
    .bind(&appointment_ids)
    .fetch_all(&mut **tx)
    .await?;
    scrubbed.removed_notifications = sqlx::query(
        r#"DELETE FROM user_notifications
           WHERE (entity_type = 'task' AND entity_id = ANY($1))
              OR (entity_type IN ('appointment', 'appointment_request') AND entity_id = ANY($2))
              OR (entity_type = 'appointment_request'
                  AND entity_id IN (SELECT id FROM patient_appointment_requests
                                    WHERE patient_id = $3))"#,
    )
    .bind(&task_ids)
    .bind(&appointment_ids)
    .bind(patient_id)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    // As the purge of a lead does; an anonymised patient needs none of them
    // (QA 2026-11-01, Y3 BUG-1).
    scrubbed.removed_realtime_events = sqlx::query(
        r#"DELETE FROM realtime_events
           WHERE patient_id = $3
              OR (entity_type = 'task' AND entity_id = ANY($1))
              OR (entity_type IN ('appointment', 'appointment_request') AND entity_id = ANY($2))
              OR (entity_type = 'appointment_request'
                  AND entity_id IN (SELECT id FROM patient_appointment_requests
                                    WHERE patient_id = $3))"#,
    )
    .bind(&task_ids)
    .bind(&appointment_ids)
    .bind(patient_id)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    let Some(pattern) = identity_terms_pattern(&terms.all) else {
        return Ok(scrubbed);
    };
    let replacement = format!("\\1{anon}");
    // One statement per table: every listed text column of the rows, with
    // the length limit the schema sets for it.
    let statements = [
        (
            scrub_statement(
                "tasks",
                &[("title", None), ("description", None), ("location", None)],
                "id = ANY($1)",
            ),
            &task_ids,
        ),
        (
            scrub_statement(
                "concierge_operational_task_comments",
                &[("body", Some(4000))],
                "task_id = ANY($1)",
            ),
            &task_ids,
        ),
        (
            scrub_statement(
                "concierge_operational_task_checklist_items",
                &[("label", Some(500))],
                "task_id = ANY($1)",
            ),
            &task_ids,
        ),
        (
            scrub_statement(
                "appointments",
                &[
                    ("title", None),
                    ("location", None),
                    ("notes", None),
                    ("preparation_notes", None),
                    ("followup_notes", None),
                    ("interpreter_response_comment", Some(1000)),
                ],
                "id = ANY($1)",
            ),
            &appointment_ids,
        ),
        (
            scrub_statement(
                "appointment_checklists",
                &[("item_text", None)],
                "appointment_id = ANY($1)",
            ),
            &appointment_ids,
        ),
        (
            scrub_statement(
                "appointment_communications",
                &[("subject", None), ("message", None)],
                "appointment_id = ANY($1)",
            ),
            &appointment_ids,
        ),
        (
            scrub_statement(
                "interpreter_reports",
                &[("report_text", None), ("notes", None)],
                "appointment_id = ANY($1)",
            ),
            &appointment_ids,
        ),
    ];
    let mut counts = Vec::with_capacity(statements.len());
    for (statement, ids) in &statements {
        counts.push(
            sqlx::query(sqlx::AssertSqlSafe::<&str>(statement))
                .bind(*ids)
                .bind(&pattern)
                .bind(&replacement)
                .execute(&mut **tx)
                .await?
                .rows_affected(),
        );
    }
    scrubbed.tasks = counts[0];
    scrubbed.task_comments = counts[1];
    scrubbed.task_checklist_items = counts[2];
    scrubbed.appointments = counts[3];
    scrubbed.appointment_checklists = counts[4];
    scrubbed.appointment_communications = counts[5];
    scrubbed.interpreter_reports = counts[6];
    scrubbed.task_events = scrub_task_history_in_tx(tx, &task_ids, &pattern, &replacement).await?;
    scrubbed.appointment_requests = sqlx::query(sqlx::AssertSqlSafe::<&str>(&scrub_statement(
        "patient_appointment_requests",
        &[
            ("reason", None),
            ("notes", None),
            ("review_note", None),
            ("cancellation_reason", None),
        ],
        "patient_id = $1",
    )))
    .bind(patient_id)
    .bind(&pattern)
    .bind(&replacement)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    // QA 2026-11-01 (R5-1, Art. 17): the recommendations kept "Paul Empfehlung"
    // and the staff note after the erasure, in no report.
    scrubbed.recommendations = sqlx::query(sqlx::AssertSqlSafe::<&str>(&scrub_statement(
        "patient_recommendations",
        &[
            ("title", None),
            ("description", None),
            ("decision_note", None),
            ("outcome_note", None),
            ("note_intern", None),
        ],
        "patient_id = $1",
    )))
    .bind(patient_id)
    .bind(&pattern)
    .bind(&replacement)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    scrubbed.recommendations += sqlx::query(sqlx::AssertSqlSafe::<&str>(&scrub_statement(
        "patient_recommendation_decisions",
        &[("note", None)],
        "recommendation_id IN (SELECT id FROM patient_recommendations WHERE patient_id = $1)",
    )))
    .bind(patient_id)
    .bind(&pattern)
    .bind(&replacement)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    scrubbed.reminders = sqlx::query(sqlx::AssertSqlSafe::<&str>(&scrub_statement(
        "reminders",
        &[("title", None), ("description", None)],
        "appointment_id = ANY($1)",
    )))
    .bind(&appointment_ids)
    .bind(&pattern)
    .bind(&replacement)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    // The same for the record's own notes: the medical text stays, the words
    // that name the patient go.
    let clinical_notes = [
        scrub_statement(
            "patient_card_entries",
            &[("content", None)],
            "patient_id = $1",
        ),
        scrub_statement(
            "patient_clinical_verlauf",
            &[("note", None)],
            "patient_id = $1",
        ),
        scrub_statement(
            "patient_clinical_narrative",
            &[
                ("anamnese_aktuelle", None),
                ("anamnese_vorgeschichte", None),
                ("anamnese_vegetative", None),
                ("anamnese_sozial", None),
                ("untersuchungsbefund", None),
                ("beurteilung", None),
                ("verlauf", None),
                ("red_flags", None),
                ("anamnese_familie", None),
            ],
            "patient_id = $1",
        ),
        // QA 2026-11-01 (X2 bug 1, Art. 17): the structured sections kept the
        // name, «… Lotte Kranzböck» in a diagnosis label, in no report.
        scrub_statement(
            "patient_narrative_specializations",
            &[("narrative_text", None), ("assessment_text", None)],
            "narrative_id IN (SELECT id FROM patient_clinical_narrative WHERE patient_id = $1)",
        ),
        scrub_statement(
            "patient_diagnoses",
            &[("label", None), ("note", None), ("red_flags", None)],
            "patient_id = $1",
        ),
        scrub_statement(
            "patient_medications",
            &[
                ("hinweis", None),
                ("grund", None),
                ("sonstige_vermerke", None),
                ("hold_note", None),
                ("source_raw_text", None),
            ],
            "patient_id = $1",
        ),
        scrub_statement(
            "patient_examinations",
            &[
                ("title", None),
                ("result", None),
                ("note", None),
                ("red_flags", None),
            ],
            "patient_id = $1",
        ),
        scrub_statement(
            "patient_procedures",
            &[("label", None), ("note", None)],
            "patient_id = $1",
        ),
        scrub_statement(
            "patient_clinical_warnings",
            &[("label", None), ("reaction", None), ("note", None)],
            "patient_id = $1",
        ),
        scrub_statement(
            "patient_medical_orders",
            &[("title", None), ("instructions", None)],
            "patient_id = $1",
        ),
        scrub_statement(
            "patient_lab_results",
            &[
                ("result_text", None),
                ("correction_note", Some(500)),
                ("deletion_note", Some(500)),
                ("interpretation_note", Some(4000)),
            ],
            "patient_id = $1",
        ),
        scrub_statement(
            "patient_vital_measurements",
            &[("notes", None)],
            "patient_id = $1",
        ),
        scrub_statement(
            "patient_impfstatus",
            &[("status_text", None)],
            "patient_id = $1",
        ),
        scrub_statement(
            "patient_vaccinations",
            &[
                ("note", Some(2000)),
                ("administered_by", Some(200)),
                ("administered_doctor", Some(200)),
                ("deletion_note", Some(500)),
            ],
            "patient_id = $1",
        ),
        // The episode's residue, older than the patient-level record.
        scrub_statement(
            "cases",
            &[
                ("hauptanfragegrund", None),
                ("notes", None),
                ("closed_reason", None),
            ],
            "patient_id = $1",
        ),
        scrub_jsonb_statement("cases", &["intake_snapshot"], "patient_id = $1"),
        scrub_statement(
            "pain_records",
            &[
                ("lokalisierung", None),
                ("ursache", None),
                ("qualitaet", None),
                ("entwicklung", None),
                ("ausstrahlung", None),
                ("auftreten", None),
            ],
            "patient_id = $1",
        ),
        scrub_statement("symptome", &[("beschreibung", None)], "patient_id = $1"),
        scrub_statement(
            "case_cardiology_assessments",
            &[
                ("known_diagnosis", None),
                ("prior_cardiac_workup", None),
                ("cardiovascular_risk_factors", None),
                ("anticoagulation", None),
                ("family_history", None),
                ("red_flags", None),
                ("notes", None),
            ],
            "patient_id = $1",
        ),
        scrub_statement(
            "case_gastroenterology_assessments",
            &[
                ("prior_endoscopy", None),
                ("bowel_habits", None),
                ("liver_history", None),
                ("food_intolerance", None),
                ("red_flags", None),
                ("notes", None),
            ],
            "patient_id = $1",
        ),
        scrub_statement(
            "case_neurology_assessments",
            &[
                ("prior_neuro_imaging", None),
                ("prior_neurology_workup", None),
                ("cognitive_changes", None),
                ("red_flags", None),
                ("notes", None),
            ],
            "patient_id = $1",
        ),
        scrub_statement(
            "case_orthopedics_assessments",
            &[
                ("prior_imaging", None),
                ("assistive_devices", None),
                ("physiotherapy_history", None),
                ("pain_triggers", None),
                ("red_flags", None),
                ("notes", None),
            ],
            "patient_id = $1",
        ),
        scrub_statement(
            "case_pulmonology_assessments",
            &[
                ("smoking_history", None),
                ("prior_chest_imaging", None),
                ("inhaler_therapy", None),
                ("sleep_apnea_history", None),
                ("red_flags", None),
                ("notes", None),
            ],
            "patient_id = $1",
        ),
        scrub_statement(
            "case_urology_assessments",
            &[
                ("prior_urology_workup", None),
                ("catheter_history", None),
                ("stone_history", None),
                ("red_flags", None),
                ("notes", None),
            ],
            "patient_id = $1",
        ),
        scrub_statement(
            "case_clinical_reconciliation_items",
            &[("resolution_note", None)],
            "case_id IN (SELECT id FROM cases WHERE patient_id = $1)",
        ),
        scrub_jsonb_statement(
            "case_clinical_reconciliation_items",
            &["source_payload", "target_payload"],
            "case_id IN (SELECT id FROM cases WHERE patient_id = $1)",
        ),
    ];
    for statement in &clinical_notes {
        scrubbed.clinical_notes += sqlx::query(sqlx::AssertSqlSafe::<&str>(statement))
            .bind(patient_id)
            .bind(&pattern)
            .bind(&replacement)
            .execute(&mut **tx)
            .await?
            .rows_affected();
    }
    scrubbed.clinical_versions =
        scrub_clinical_history_in_tx(tx, patient_id, &pattern, &replacement).await?;
    scrubbed.feedback = sqlx::query(sqlx::AssertSqlSafe::<&str>(&scrub_statement(
        "patient_feedback_forms",
        &[
            ("comments", None),
            ("improvement_notes", None),
            ("internal_note", None),
            ("review_note", None),
        ],
        "patient_id = $1",
    )))
    .bind(patient_id)
    .bind(&pattern)
    .bind(&replacement)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    // The running notes of the orders; amounts and statuses stay for the
    // business records. Invoices and quotes are not touched: their texts are
    // the issued documents (§ 147 AO, § 14b UStG).
    let order_filter = "order_id IN (SELECT id FROM orders WHERE patient_id = $1)";
    let order_notes = [
        scrub_statement(
            "orders",
            &[
                ("needs_description", None),
                ("notes", None),
                ("package_coverage_note", None),
                ("cancellation_reason", None),
            ],
            "patient_id = $1",
        ),
        scrub_statement(
            "order_leistungen",
            &[
                ("notes", None),
                ("cancellation_reason", None),
                // Basket remarks (≤ 300 characters by constraint).
                ("invoice_note", Some(300)),
                ("not_billable_reason", Some(300)),
            ],
            order_filter,
        ),
        scrub_statement(
            "order_planning_preparation",
            &[("treatment_plan_note", None)],
            order_filter,
        ),
        scrub_statement(
            "order_execution_flows",
            &[("deviation_note", None), ("execution_summary", None)],
            order_filter,
        ),
        scrub_statement(
            "order_followup_flows",
            &[("followup_summary", None)],
            order_filter,
        ),
        scrub_statement(
            "order_debt_management",
            &[("note", None), ("resolution_note", None)],
            order_filter,
        ),
        scrub_statement(
            "order_amendments",
            &[("agreed_note", None), ("decision_note", None)],
            order_filter,
        ),
        scrub_statement(
            "interpreter_patient_preferences",
            &[("note", None)],
            "patient_id = $1",
        ),
    ];
    for statement in &order_notes {
        scrubbed.order_notes += sqlx::query(sqlx::AssertSqlSafe::<&str>(statement))
            .bind(patient_id)
            .bind(&pattern)
            .bind(&replacement)
            .execute(&mut **tx)
            .await?
            .rows_affected();
    }
    // The shared internal notes link to no patient: every note (archived
    // ones too) is searched, for the strong identifiers only. `$1` is unused.
    if let Some(strong_pattern) = identity_terms_pattern(&terms.strong) {
        scrubbed.internal_notes = sqlx::query(sqlx::AssertSqlSafe::<&str>(&scrub_statement(
            "internal_notes",
            &[("title", Some(255)), ("body", Some(20000))],
            "$1::uuid IS NOT NULL AND encryption_key_id IS NULL",
        )))
        .bind(patient_id)
        .bind(&strong_pattern)
        .bind(&replacement)
        .execute(&mut **tx)
        .await?
        .rows_affected();

        if let Some((strong_re, strong_anchored)) = build_identity_terms_regexes(&terms.strong) {
            let encrypted_rows = sqlx::query(
                r#"SELECT id, title, body,
                          title_ciphertext, title_nonce,
                          body_ciphertext, body_nonce,
                          encryption_key_id
                   FROM internal_notes
                   WHERE encryption_key_id IS NOT NULL
                   FOR UPDATE"#,
            )
            .fetch_all(&mut **tx)
            .await?;

            for row in encrypted_rows {
                let note_id: Uuid = row.try_get("id")?;
                let Some(key_id) = row.try_get::<Option<String>, _>("encryption_key_id")? else {
                    continue;
                };
                let title_aad = crate::routes::internal_notes::note_title_aad(note_id);
                let body_aad = crate::routes::internal_notes::note_body_aad(note_id);

                let title_ct: Option<Vec<u8>> = row.try_get("title_ciphertext")?;
                let title_nonce: Option<Vec<u8>> = row.try_get("title_nonce")?;
                let title = match (title_ct.as_deref(), title_nonce.as_deref()) {
                    (Some(ct), Some(nonce)) => keys
                        .decrypt_to_string_aad(
                            &key_id,
                            crate::crypto::Domain::InternalNotes,
                            title_aad.as_bytes(),
                            ct,
                            nonce,
                        )
                        .map_err(|e| {
                            sqlx::Error::Protocol(format!(
                                "decrypt internal_notes title {note_id}: {e}"
                            ))
                        })?,
                    _ => row.try_get::<String, _>("title")?,
                };

                let body_ct: Option<Vec<u8>> = row.try_get("body_ciphertext")?;
                let body_nonce: Option<Vec<u8>> = row.try_get("body_nonce")?;
                let body: Option<String> = match (body_ct.as_deref(), body_nonce.as_deref()) {
                    (Some(ct), Some(nonce)) => Some(
                        keys.decrypt_to_string_aad(
                            &key_id,
                            crate::crypto::Domain::InternalNotes,
                            body_aad.as_bytes(),
                            ct,
                            nonce,
                        )
                        .map_err(|e| {
                            sqlx::Error::Protocol(format!(
                                "decrypt internal_notes body {note_id}: {e}"
                            ))
                        })?,
                    ),
                    _ => row.try_get("body")?,
                };

                let new_title =
                    scrub_text_whole_words(&title, &strong_re, &strong_anchored, anon, Some(255));
                let new_body = body.as_deref().and_then(|text| {
                    scrub_text_whole_words(text, &strong_re, &strong_anchored, anon, Some(20000))
                });

                if new_title.is_none() && new_body.is_none() {
                    continue;
                }

                let final_title = new_title.as_deref().unwrap_or(&title);
                let final_body = match (&new_body, &body) {
                    (Some(scrubbed_body), _) => Some(scrubbed_body.as_str()),
                    (None, Some(orig_body)) => Some(orig_body.as_str()),
                    (None, None) => None,
                };

                let (enc_title_ct, enc_title_nonce, active_key_id) = keys
                    .encrypt_str_aad(
                        crate::crypto::Domain::InternalNotes,
                        title_aad.as_bytes(),
                        final_title,
                    )
                    .map_err(|e| {
                        sqlx::Error::Protocol(format!(
                            "encrypt internal_notes title {note_id}: {e}"
                        ))
                    })?;

                let (enc_body_ct, enc_body_nonce) = match final_body {
                    Some(text) if !text.is_empty() => {
                        let (ct, nonce, _) = keys
                            .encrypt_str_aad(
                                crate::crypto::Domain::InternalNotes,
                                body_aad.as_bytes(),
                                text,
                            )
                            .map_err(|e| {
                                sqlx::Error::Protocol(format!(
                                    "encrypt internal_notes body {note_id}: {e}"
                                ))
                            })?;
                        (Some(ct), Some(nonce))
                    }
                    _ => (None, None),
                };

                sqlx::query(
                    r#"UPDATE internal_notes
                       SET title = '', body = NULL,
                           title_ciphertext = $1, title_nonce = $2,
                           body_ciphertext = $3, body_nonce = $4,
                           encryption_key_id = $5
                       WHERE id = $6"#,
                )
                .bind(enc_title_ct)
                .bind(enc_title_nonce)
                .bind(enc_body_ct.as_deref())
                .bind(enc_body_nonce.as_deref())
                .bind(active_key_id)
                .bind(note_id)
                .execute(&mut **tx)
                .await?;
                scrubbed.internal_notes += 1;
            }
        }
    }
    Ok(scrubbed)
}

/// The version history of the record repeats every earlier text of the
/// record: the snapshots of `patient_clinical_versions` and `case_versions`,
/// and the reviewed evidence of `patient_medication_import_history`. All three
/// are append-only; a version snapshot is not the audit log. The exception is
/// the one the task history has (migrations
/// `20261101083100_dsgvo_erasure_clinical_history_scrub.sql` and
/// `20261101090000_dsgvo_erasure_import_source_identifiers.sql`,
/// docs/engineering/02_audit-migration-policy_ua.md): only while
/// `gmed.dsgvo_erasure` is on, only an UPDATE, only the text values of the
/// snapshots, so the medical words stay and the name goes. The setting is on
/// for these statements only; `dsgvo_anonymize` records the count.
async fn scrub_clinical_history_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
    pattern: &str,
    replacement: &str,
) -> Result<u64, sqlx::Error> {
    let statements = [
        scrub_jsonb_statement(
            "patient_clinical_versions",
            &["old_value", "new_value"],
            "patient_id = $1",
        ),
        scrub_jsonb_statement(
            "case_versions",
            &["old_value", "new_value"],
            "patient_id = $1 OR case_id IN (SELECT id FROM cases WHERE patient_id = $1)",
        ),
        scrub_jsonb_statement(
            "patient_medication_import_history",
            // `source_identifiers` is a free object of the import's caller, so a
            // name can land there (QA 2026-11-01, Y3 BUG-2).
            &["old_value", "new_value", "source_identifiers"],
            "patient_id = $1",
        ),
        scrub_jsonb_statement(
            "patient_medications",
            &["source_identifiers"],
            "patient_id = $1",
        ),
        scrub_statement(
            "patient_medication_import_history",
            &[("source_raw_text", None)],
            "patient_id = $1",
        ),
    ];
    sqlx::query("SELECT set_config('gmed.dsgvo_erasure', 'on', true)")
        .execute(&mut **tx)
        .await?;
    let mut scrubbed = 0;
    for statement in &statements {
        scrubbed += sqlx::query(sqlx::AssertSqlSafe::<&str>(statement))
            .bind(patient_id)
            .bind(pattern)
            .bind(replacement)
            .execute(&mut **tx)
            .await?
            .rows_affected();
    }
    sqlx::query("SELECT set_config('gmed.dsgvo_erasure', 'off', true)")
        .execute(&mut **tx)
        .await?;
    Ok(scrubbed)
}

/// The history of the patient's tasks repeats earlier texts in its payloads:
/// the previous body of an edited or deleted comment, the previous text of a
/// checklist item, attachment names, earlier titles. The history is
/// append-only; the one exception (owner decision 2026-10-12, Art. 17 DSGVO,
/// migration `20261012160000_dsgvo_erasure_task_event_scrub.sql`) lets the
/// erasure change the text values of a payload while the transaction-local
/// setting `gmed.dsgvo_erasure` is on: same keys and structure, no other
/// column, no delete. The setting is switched on only for this statement.
/// The same replacement as in the tasks themselves; a changed text under a
/// key that mirrors a column with a limit is cut to that limit.
async fn scrub_task_history_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    task_ids: &[Uuid],
    pattern: &str,
    replacement: &str,
) -> Result<u64, sqlx::Error> {
    if task_ids.is_empty() {
        return Ok(0);
    }
    let limits = json!({
        "body": 4000,
        "previous_body": 4000,
        "label": 500,
        "previous_label": 500,
        "file_name": 255,
    });
    sqlx::query("SELECT set_config('gmed.dsgvo_erasure', 'on', true)")
        .execute(&mut **tx)
        .await?;
    let scrubbed = sqlx::query(
        r#"WITH scrubbed AS (
               SELECT id, gmed_scrub_jsonb_text(payload, $2, $3, $4) AS payload
               FROM concierge_operational_task_events
               WHERE task_id = ANY($1)
           )
           UPDATE concierge_operational_task_events event
           SET payload = scrubbed.payload
           FROM scrubbed
           WHERE event.id = scrubbed.id
             AND event.payload IS DISTINCT FROM scrubbed.payload"#,
    )
    .bind(task_ids)
    .bind(pattern)
    .bind(replacement)
    .bind(&limits)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    sqlx::query("SELECT set_config('gmed.dsgvo_erasure', 'off', true)")
        .execute(&mut **tx)
        .await?;
    Ok(scrubbed)
}

/// Erasure of the files attached to the patient's tasks, like the files of
/// the erased documents: the stored file goes (after the commit, so a failed
/// erasure keeps it), the row stays with type, size, uploader and dates as
/// the record that a file was there, and the name (which may name the
/// patient) becomes a neutral one with the original extension. An attachment
/// deleted earlier keeps its deletion stamp and gets the neutral name too.
/// Returns the count of attachments deleted now and their stored files.
async fn erase_patient_task_attachments_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
    actor_id: Uuid,
) -> Result<(u64, Vec<String>), sqlx::Error> {
    const NEUTRAL_NAME: &str =
        r#"'erased-file' || COALESCE(substring(file_name from '\.[A-Za-z0-9]{1,8}$'), '')"#;
    let task_filter = r#"task_id IN (
               SELECT id FROM tasks
               WHERE patient_id = $1
                  OR appointment_id IN (SELECT id FROM appointments WHERE patient_id = $1)
                  OR order_id IN (SELECT id FROM orders WHERE patient_id = $1))"#;
    let storage_keys: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"UPDATE concierge_operational_task_attachments
           SET deleted_at = now(), deleted_by = $2, file_name = {NEUTRAL_NAME}
           WHERE {task_filter} AND deleted_at IS NULL
           RETURNING storage_key"#
    )))
    .bind(patient_id)
    .bind(actor_id)
    .fetch_all(&mut **tx)
    .await?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"UPDATE concierge_operational_task_attachments
           SET file_name = {NEUTRAL_NAME}
           WHERE {task_filter} AND deleted_at IS NOT NULL
             AND file_name <> {NEUTRAL_NAME}"#
    )))
    .bind(patient_id)
    .execute(&mut **tx)
    .await?;
    let deleted = storage_keys.len() as u64;
    Ok((
        deleted,
        storage_keys
            .into_iter()
            .filter(|key| !key.trim().is_empty())
            .collect(),
    ))
}

/// What the erasure cleared in the order preparations of the patient.
#[derive(Debug, Default, Clone, Copy, serde::Serialize)]
struct ErasedOrderIntakeFacts {
    order_intakes: u64,
    fact_reviews: u64,
    document_contexts: u64,
}

/// The copies of the patient's record an order preparation keeps
/// (`order_intakes`: the draft, the prepared and confirmed facts, the
/// confirmation snapshot; `order_intake_fact_reviews`; the context stored on
/// the order's documents): the insurance, phone, e-mail and address go, as on
/// the record itself, and so do the copies of the identity. The order, its
/// lines and prices stay (§ 257 HGB), and so do the GwG answers (PEP,
/// representative) the record keeps as well (§ 8 Abs. 4 GwG).
async fn erase_order_intake_facts_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
) -> Result<ErasedOrderIntakeFacts, sqlx::Error> {
    use super::order_intakes::{erase_personal_data, erase_personal_facts};

    #[derive(sqlx::FromRow)]
    struct StoredIntake {
        order_id: Uuid,
        data: Value,
        prepared_data: Option<Value>,
        baseline_facts: Value,
        confirmed_facts: Option<Value>,
        confirmation_snapshot: Option<Value>,
    }

    let mut erased = ErasedOrderIntakeFacts::default();
    let intakes: Vec<StoredIntake> = sqlx::query_as(
        r#"SELECT intake.order_id, intake.data, intake.prepared_data, intake.baseline_facts,
                  intake.confirmed_facts, intake.confirmation_snapshot
           FROM order_intakes intake
           JOIN orders o ON o.id = intake.order_id
           WHERE o.patient_id = $1
           FOR UPDATE OF intake"#,
    )
    .bind(patient_id)
    .fetch_all(&mut **tx)
    .await?;
    for intake in intakes {
        let StoredIntake {
            order_id,
            mut data,
            prepared_data: mut prepared,
            baseline_facts: mut baseline,
            confirmed_facts: mut confirmed,
            confirmation_snapshot: mut snapshot,
        } = intake;
        let mut changed = erase_personal_data(&mut data);
        changed |= prepared.as_mut().is_some_and(erase_personal_data);
        changed |= erase_personal_facts(&mut baseline);
        changed |= confirmed.as_mut().is_some_and(erase_personal_facts);
        changed |= snapshot.as_mut().is_some_and(erase_personal_data);
        if !changed {
            continue;
        }
        sqlx::query(
            r#"UPDATE order_intakes
               SET data = $2, prepared_data = $3, baseline_facts = $4,
                   confirmed_facts = $5, confirmation_snapshot = $6
               WHERE order_id = $1"#,
        )
        .bind(order_id)
        .bind(&data)
        .bind(&prepared)
        .bind(&baseline)
        .bind(&confirmed)
        .bind(&snapshot)
        .execute(&mut **tx)
        .await?;
        erased.order_intakes += 1;
    }

    let reviews: Vec<(Uuid, Value, Value)> = sqlx::query_as(
        r#"SELECT review.id, review.before_facts, review.after_facts
           FROM order_intake_fact_reviews review
           JOIN orders o ON o.id = review.order_id
           WHERE o.patient_id = $1
           FOR UPDATE OF review"#,
    )
    .bind(patient_id)
    .fetch_all(&mut **tx)
    .await?;
    for (review_id, mut before, mut after) in reviews {
        let changed = erase_personal_facts(&mut before) | erase_personal_facts(&mut after);
        if !changed {
            continue;
        }
        sqlx::query(
            "UPDATE order_intake_fact_reviews SET before_facts = $2, after_facts = $3 WHERE id = $1",
        )
        .bind(review_id)
        .bind(&before)
        .bind(&after)
        .execute(&mut **tx)
        .await?;
        erased.fact_reviews += 1;
    }

    // The kept documents of the order (contract, order, estimate) carry the
    // same context; the erased ones lose it entirely further on.
    let contexts: Vec<(Uuid, Value)> = sqlx::query_as(
        r#"SELECT d.id, d.order_intake_context
           FROM documents d
           WHERE d.order_intake_context IS NOT NULL
             AND (d.patient_id = $1
                  OR d.order_id IN (SELECT o.id FROM orders o WHERE o.patient_id = $1))
           FOR UPDATE OF d"#,
    )
    .bind(patient_id)
    .fetch_all(&mut **tx)
    .await?;
    for (document_id, mut context) in contexts {
        if !erase_personal_data(&mut context) {
            continue;
        }
        sqlx::query("UPDATE documents SET order_intake_context = $2 WHERE id = $1")
            .bind(document_id)
            .bind(&context)
            .execute(&mut **tx)
            .await?;
        erased.document_contexts += 1;
    }
    Ok(erased)
}

async fn anonymize_patient_record_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    message_keys: &crate::crypto::KeyRegistry,
    patient_id: Uuid,
    request_id: Uuid,
    actor_id: Uuid,
) -> Result<PrivacyExecutionOutcome, axum::response::Response> {
    let anon = format!("ANON-{}", &patient_id.to_string()[..8]);
    let anonymized_at = Utc::now();
    let failed = |e: sqlx::Error, step: &'static str| {
        tracing::error!(error = %e, patient_id = %patient_id, step, "patient erasure");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to anonymize patient",
        )
    };

    // Never while the medical documentation must be kept (§ 630f Abs. 3 BGB,
    // Art. 17 Abs. 3 lit. b DSGVO). Checked on the locked row, so a clinical
    // entry saved meanwhile cannot slip past an approval made before it.
    let running_retention = sqlx::query_scalar::<_, Option<DateTime<Utc>>>(
        r#"SELECT CASE WHEN clinical_retention_until > now()
                       THEN clinical_retention_until END
           FROM patients
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(patient_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| failed(e, "lock patient"))?
    .flatten();
    if let Some(retention_until) = running_retention {
        return Err(erasure_blocked_by_retention(retention_until));
    }
    // Nor while the business with the patient is still open: a running order
    // or an invoice with an amount still to settle (also a draft, and a paid
    // advance not yet set off against a final invoice). The handler can hold
    // or reject the request meanwhile.
    let open_business = load_open_business_in_tx(tx, patient_id)
        .await
        .map_err(|e| failed(e, "check open orders and invoices"))?;
    if !open_business.is_empty() {
        return Err(erasure_blocked_by_open_business(&open_business));
    }
    // The name as notifications print it, read before the record loses it.
    let notified_name = sqlx::query_scalar::<_, String>(
        "SELECT LOWER(BTRIM(concat_ws(' ', first_name, last_name))) FROM patients WHERE id = $1",
    )
    .bind(patient_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| failed(e, "load patient name"))?;
    // The free text of tasks and appointments, while the record still names
    // the patient (the words to replace come from it).
    let mut scrubbed_free_text = scrub_patient_free_text_in_tx(tx, message_keys, patient_id, &anon)
        .await
        .map_err(|e| failed(e, "scrub tasks and appointments"))?;
    let (task_attachments_deleted, task_attachment_files) =
        erase_patient_task_attachments_in_tx(tx, patient_id, actor_id)
            .await
            .map_err(|e| failed(e, "erase task attachments"))?;
    scrubbed_free_text.task_attachments_deleted = task_attachments_deleted;

    let update = anonymize_patient_identity(
        &mut **tx,
        patient_id,
        &anon,
        json!({
            "processing_restricted": false,
            "anonymized_at": anonymized_at.to_rfc3339(),
            "anonymized_request_id": request_id.to_string(),
            "anonymized_by": actor_id.to_string(),
            "privacy_request_status": "completed",
        }),
    )
    .await;

    if let Err(e) = update {
        tracing::error!(error = %e, patient_id = %patient_id, "anonymize patient");
        return Err(err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to anonymize patient",
        ));
    }

    // Relatives and payers, and the copies an order preparation keeps; before
    // the sanctions purge, which also drops the screening these changes queue.
    let erased_relations = erase_patient_relations_in_tx(tx, patient_id)
        .await
        .map_err(|e| failed(e, "erase patient relations"))?;
    let erased_order_intakes = erase_order_intake_facts_in_tx(tx, patient_id)
        .await
        .map_err(|e| failed(e, "erase order preparation facts"))?;

    // Sanctions screening results follow the patient's retention.
    if let Err(e) = crate::sanctions::screening::purge_for_patient_in_tx(tx, patient_id).await {
        tracing::error!(error = %e, patient_id = %patient_id, "remove sanctions hits during patient erasure");
        return Err(err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to anonymize patient",
        ));
    }

    let assignments_revoked = sqlx::query(
        "UPDATE patient_assignments SET revoked_at = now() WHERE patient_id = $1 AND revoked_at IS NULL",
    )
    .bind(patient_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "revoke assignments during patient erasure");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to anonymize patient",
        )
    })?
    .rows_affected();

    let consents_revoked = sqlx::query(
        "UPDATE consent_records SET revoked_at = $2 WHERE patient_id = $1 AND granted = true AND revoked_at IS NULL",
    )
    .bind(patient_id)
    .bind(anonymized_at)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "revoke consents during patient erasure");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to anonymize patient",
        )
    })?
    .rows_affected();

    // The lead the patient came from holds the same identity once more.
    let source_lead_ids: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT l.id
           FROM leads l
           WHERE l.converted_patient_id = $1
              OR l.prospect_patient_id = $1
              OR l.repeat_patient_id = $1
              OR l.id = (SELECT source_lead_id FROM patients WHERE id = $1)"#,
    )
    .bind(patient_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "load source leads for erasure");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to anonymize patient",
        )
    })?;
    for lead_id in &source_lead_ids {
        // An unfinished repeat request of the patient ends with the erasure:
        // its draft orders are withdrawn like those of a deleted lead
        // (cancelled_at, planned services, checklist). This replaces the
        // database trigger `archive_repeat_intake_orders`, which only set the
        // status (migration 20261113210000, QA F10).
        let open_repeat_request: bool = sqlx::query_scalar(
            r#"SELECT EXISTS(
                   SELECT 1 FROM leads
                   WHERE id = $1
                     AND repeat_patient_id IS NOT NULL
                     AND failed_outcome_status = 'none')"#,
        )
        .bind(*lead_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| failed(e, "check open repeat request"))?;
        if open_repeat_request {
            crate::routes::orders::withdraw_lead_orders_in_tx(
                tx,
                *lead_id,
                actor_id,
                crate::routes::orders::LEAD_DELETED_CANCELLATION_REASON,
                "dsgvo_erasure",
            )
            .await?;
        }
        super::lead_portal_account::disable_for_lead_in_tx(tx, *lead_id, Some(actor_id))
            .await
            .map_err(|e| {
                tracing::error!(error = %e, lead_id = %lead_id, "purge source lead portal for erasure");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to anonymize patient")
            })?;
        super::leads::anonymize_lead_pii(
            tx,
            *lead_id,
            None,
            "dsgvo_erasure",
            None,
            Some(actor_id),
        )
        .await
        .map_err(|e| {
            tracing::error!(error = %e, lead_id = %lead_id, "anonymize source lead for erasure");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to anonymize patient",
            )
        })?;
    }

    // Documents go too, except what commercial and tax law oblige the agency
    // to keep (invoices, contracts, orders: § 257 HGB, § 147 AO). Those stay
    // restricted to that purpose; Art. 17 Abs. 3 lit. b DSGVO covers the
    // exception. An erased document keeps an empty row for its history: no
    // file, no name of the person (the generated name repeats it), no text.
    let erased_documents: Vec<(Uuid, Option<String>)> = sqlx::query_as(
        r#"SELECT id, storage_key
           FROM documents
           WHERE patient_id = $1
             AND lower(concat_ws(' ', category, art)) !~
                 '(invoice|rechnung|kosten|payment|financ|contract|vertrag|order|auftrag)'
             -- Signed PDFs and signature evidence are the legal originals of
             -- contracts and consents; they follow the retention of the
             -- underlying contract (Art. 17 Abs. 3 lit. b, e DSGVO).
             AND NOT (
                 COALESCE(ursprung, '') IN ('electronic_signature', 'electronic_signature_package')
                 AND NOT EXISTS (
                     SELECT 1 FROM document_signature_requests signature_request
                     WHERE signature_request.result_document_id = documents.id
                       AND signature_request.test_mode
                 )
                 AND NOT EXISTS (
                     SELECT 1 FROM document_signature_members signature_member
                     JOIN document_signature_requests signature_request
                       ON signature_request.id = signature_member.request_id
                     WHERE signature_member.result_document_id = documents.id
                       AND signature_request.test_mode
                 )
             )
           FOR UPDATE"#,
    )
    .bind(patient_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| failed(e, "load patient documents"))?;
    let erased_document_ids: Vec<Uuid> = erased_documents.iter().map(|(id, _)| *id).collect();
    let mut erased_file_keys: Vec<String> = erased_documents
        .into_iter()
        .filter_map(|(_, key)| key.filter(|key| !key.trim().is_empty()))
        .collect();
    // The SET expressions read the row before the update: only a document
    // that still had its file gets the deletion stamp.
    sqlx::query(
        r#"UPDATE documents
           SET status = 'archived',
               visibility = 'internal',
               storage_key = NULL,
               auto_name = COALESCE(NULLIF(btrim(art), ''), 'document'),
               original_filename = NULL,
               notes = NULL,
               source_person = NULL,
               addressee_person = NULL,
               order_intake_context = NULL,
               file_deleted_at = CASE WHEN storage_key IS NOT NULL AND file_deleted_at IS NULL
                                      THEN now() ELSE file_deleted_at END,
               file_deleted_by = CASE WHEN storage_key IS NOT NULL AND file_deleted_at IS NULL
                                      THEN $2 ELSE file_deleted_by END,
               file_delete_reason = CASE WHEN storage_key IS NOT NULL AND file_deleted_at IS NULL
                                         THEN 'dsgvo_erasure' ELSE file_delete_reason END
           WHERE id = ANY($1)"#,
    )
    .bind(&erased_document_ids)
    .bind(actor_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| failed(e, "erase patient documents"))?;
    // With it the translations generated from them as documents of their own,
    // also where such a translation belongs to no patient (a lead's document).
    let derived_content = super::documents::purge_document_derived_content_in_tx(
        tx,
        &erased_document_ids,
        Some(actor_id),
    )
    .await
    .map_err(|e| failed(e, "erase derived document content"))?;
    erased_file_keys.extend(derived_content.translated_document_files.iter().cloned());

    // Further copies of the identity: the extra phone numbers and e-mail
    // addresses, the identity block of imported medication plans, and
    // notifications that name the patient or one of the erased documents.
    let removed_contacts = sqlx::query("DELETE FROM patient_contacts WHERE patient_id = $1")
        .bind(patient_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| failed(e, "remove patient contacts"))?
        .rows_affected();
    let removed_medication_plan_imports =
        sqlx::query("DELETE FROM patient_bmp_imports WHERE patient_id = $1")
            .bind(patient_id)
            .execute(&mut **tx)
            .await
            .map_err(|e| failed(e, "remove medication plan imports"))?
            .rows_affected();
    // QA 2026-10-31 (R2-B): every notification about the person goes, whatever
    // record it hangs on (the lead's "New lead: …", a recommendation shown to
    // the parent), and any other that prints the full name.
    let removed_notifications = sqlx::query(
        r#"DELETE FROM user_notifications
           WHERE (entity_type = 'patient' AND entity_id = $1)
              OR (entity_type = 'document' AND entity_id = ANY($2))
              OR (entity_type = 'lead' AND entity_id = ANY($3))
              OR (entity_type = 'recommendation' AND entity_id IN (
                      SELECT id FROM patient_recommendations WHERE patient_id = $1))
              OR (entity_type = 'order' AND entity_id IN (
                      SELECT id FROM orders WHERE patient_id = $1))
              OR (entity_type = 'case' AND entity_id IN (
                      SELECT id FROM cases WHERE patient_id = $1))
              OR (entity_type = 'invoice' AND entity_id IN (
                      SELECT id FROM invoices WHERE patient_id = $1))
              OR ($4 <> '' AND (
                      strpos(LOWER(title), $4) > 0
                      OR strpos(LOWER(COALESCE(body, '')), $4) > 0
                      OR strpos(LOWER(COALESCE(params::text, '')), $4) > 0))"#,
    )
    .bind(patient_id)
    .bind(&erased_document_ids)
    .bind(&source_lead_ids)
    .bind(&notified_name)
    .execute(&mut **tx)
    .await
    .map_err(|e| failed(e, "remove patient notifications"))?
    .rows_affected();

    let disabled_portal_accounts =
        disable_patient_portal_accounts_in_tx(tx, patient_id, &source_lead_ids)
            .await
            .map_err(|e| failed(e, "disable patient portal accounts"))?;
    // Only the chat of the logins that went with this patient (QA 2026-10-31):
    // a login that still reaches another record or request is one person's
    // whole chat, the other child's included, and stays.
    let (redacted_messages, attachment_keys) =
        redact_patient_direct_messages(tx, patient_id, &disabled_portal_accounts).await?;

    let removed_attachments_count = attachment_keys.len() as u64;
    let erased_file_count = erased_file_keys.len();
    let mut cleanup_files = erased_file_keys;
    cleanup_files.extend(task_attachment_files);

    let audit_event = audit::domain_event(
        "dsgvo_anonymize",
        Some(actor_id),
        "patient",
        Some(patient_id),
        json!({
            "article": "Art. 17",
            "anonymized_to": anon,
            "request_id": request_id,
            "assignments_revoked": assignments_revoked,
            "consents_revoked": consents_revoked,
            "redacted_messages": redacted_messages,
            "removed_message_attachments": removed_attachments_count,
            "erased_document_files": erased_file_count,
            "erased_documents": erased_document_ids.len(),
            "erased_document_content": derived_content,
            "erased_relations": erased_relations,
            "erased_order_intake_facts": erased_order_intakes,
            "scrubbed_free_text": scrubbed_free_text,
            "removed_contacts": removed_contacts,
            "removed_medication_plan_imports": removed_medication_plan_imports,
            "removed_notifications": removed_notifications,
            "disabled_portal_accounts": disabled_portal_accounts.len(),
            "anonymized_source_leads": source_lead_ids.len(),
        }),
    );

    tracing::warn!(admin = %actor_id, patient = %patient_id, "Patient anonymized (DSGVO Art. 17)");

    Ok(PrivacyExecutionOutcome {
        execution: json!({
            "mode": "erasure",
            "anonymized_name": anon,
            "anonymized_at": anonymized_at.to_rfc3339(),
            "assignments_revoked": assignments_revoked,
            "consents_revoked": consents_revoked,
            "redacted_messages": redacted_messages,
            "removed_message_attachments": removed_attachments_count,
            "erased_document_files": erased_file_count,
            "erased_documents": erased_document_ids.len(),
            "erased_document_content": derived_content,
            "erased_relations": erased_relations,
            "erased_order_intake_facts": erased_order_intakes,
            "scrubbed_free_text": scrubbed_free_text,
            "removed_contacts": removed_contacts,
            "removed_medication_plan_imports": removed_medication_plan_imports,
            "removed_notifications": removed_notifications,
            "disabled_portal_accounts": disabled_portal_accounts.len(),
            "anonymized_source_leads": source_lead_ids.len(),
        }),
        post_commit_cleanup_files: cleanup_files,
        post_commit_chat_attachments: attachment_keys,
        post_commit_audit_events: vec![audit_event],
        post_commit_patient_events: Vec::new(),
    })
}

/// Switches off the patient's own portal login (and a guardian's login that
/// served only this patient) in the erasure transaction: no name, no e-mail,
/// an unusable password, revoked sessions and pending sign-ins. A login that
/// still reaches another patient record or request is left alone. The rows
/// stay because audit rows and documents refer to them. Returns the accounts.
async fn disable_patient_portal_accounts_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
    source_lead_ids: &[Uuid],
) -> Result<Vec<Uuid>, sqlx::Error> {
    let accounts: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT DISTINCT u.id
           FROM patient_assignments pa
           JOIN users u ON u.id = pa.user_id
           WHERE pa.patient_id = $1
             AND u.role = 'patient'
             AND NOT EXISTS (
                 SELECT 1 FROM patient_assignments other
                 WHERE other.user_id = u.id
                   AND other.patient_id <> $1
                   AND other.revoked_at IS NULL
             )
             AND NOT EXISTS (
                 SELECT 1 FROM leads l
                 WHERE l.portal_user_id = u.id
                   AND NOT (l.id = ANY($2))
                   AND l.qualification_status <> 'deleted'
             )
             AND NOT EXISTS (
                 SELECT 1 FROM lead_portal_access access
                 WHERE access.user_id = u.id
                   AND NOT (access.lead_id = ANY($2))
                   AND access.revoked_at IS NULL
             )"#,
    )
    .bind(patient_id)
    .bind(source_lead_ids)
    .fetch_all(&mut **tx)
    .await?;
    if accounts.is_empty() {
        return Ok(accounts);
    }
    let unusable_hash = crate::auth::password::hash_password(
        &crate::auth::password_policy::generate_one_time_password(),
    )
    .map_err(|error| sqlx::Error::Protocol(format!("hash portal password: {error}")))?;
    sqlx::query(
        r#"UPDATE users
           SET email = 'deleted-patient-' || id::text || '@invalid',
               name = 'Deleted patient',
               phone = NULL,
               password_hash = $2,
               password_history = '[]'::jsonb,
               mfa_backup_codes = NULL,
               is_active = false,
               updated_at = now()
           WHERE id = ANY($1)"#,
    )
    .bind(&accounts)
    .bind(&unusable_hash)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "UPDATE token_families SET is_revoked = true, revoked_reason = 'patient_erased'
         WHERE user_id = ANY($1) AND NOT is_revoked",
    )
    .bind(&accounts)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "UPDATE pending_logins SET status = 'rejected', resolved_at = now()
         WHERE user_id = ANY($1) AND status IN ('pending', 'approved')",
    )
    .bind(&accounts)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "UPDATE lead_portal_access SET revoked_at = now(), revoked_reason = 'patient_erased'
         WHERE user_id = ANY($1) AND revoked_at IS NULL",
    )
    .bind(&accounts)
    .execute(&mut **tx)
    .await?;
    Ok(accounts)
}

async fn redact_patient_direct_messages(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
    patient_user_ids: &[Uuid],
) -> Result<(u64, Vec<String>), axum::response::Response> {
    // Always redact messages explicitly tagged with `patient_id` (even when a
    // multi-child guardian account stays active for another child), plus any
    // legacy untagged rows belonging solely to disabled single-patient logins.
    let attachment_rows = sqlx::query(
        r#"SELECT attachment_key
           FROM direct_messages
           WHERE (patient_id = $2
                  OR (patient_id IS NULL
                      AND (from_user = ANY($1) OR to_user = ANY($1))))
             AND attachment_key IS NOT NULL"#,
    )
    .bind(patient_user_ids)
    .bind(patient_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "load patient message attachments");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to anonymize patient",
        )
    })?;

    let redacted_messages = sqlx::query(
        r#"UPDATE direct_messages
           SET message = '[redacted due to DSGVO erasure]',
               message_ciphertext = NULL,
               message_nonce = NULL,
               encryption_key_id = NULL,
               e2e_algorithm = NULL,
               e2e_ciphertext = NULL,
               e2e_nonce = NULL,
               e2e_salt = NULL,
               sender_key_fingerprint = NULL,
               recipient_key_fingerprint = NULL,
               attachment_filename = NULL,
               attachment_mime = NULL,
               attachment_size = NULL,
               attachment_key = NULL,
               attachment_nonce = NULL,
               attachment_e2e_algorithm = NULL,
               attachment_e2e_nonce = NULL,
               attachment_e2e_salt = NULL,
               is_read = true,
               read_at = COALESCE(read_at, now()),
               redacted_at = now(),
               redaction_reason = 'dsgvo_erasure'
           WHERE (patient_id = $2
                  OR (patient_id IS NULL
                      AND (from_user = ANY($1) OR to_user = ANY($1))))
             AND redacted_at IS NULL"#,
    )
    .bind(patient_user_ids)
    .bind(patient_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "redact patient direct messages");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to anonymize patient",
        )
    })?
    .rows_affected();

    if let Err(e) = sqlx::query(
        r#"DELETE FROM user_notifications
           WHERE entity_type = 'message_peer'
             AND kind IN ('direct_message', 'direct_message_attachment')
             AND (user_id = ANY($1) OR entity_id = ANY($1))"#,
    )
    .bind(patient_user_ids)
    .execute(&mut **tx)
    .await
    {
        tracing::error!(error = %e, patient_id = %patient_id, "delete patient chat notifications during erasure");
        return Err(err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to anonymize patient",
        ));
    }

    let attachment_keys = attachment_rows
        .into_iter()
        .filter_map(|row| {
            row.try_get::<Option<String>, _>("attachment_key")
                .unwrap_or_default()
        })
        .collect();

    Ok((redacted_messages, attachment_keys))
}

async fn remove_redacted_chat_attachments(patient_id: Uuid, attachment_keys: Vec<String>) -> u64 {
    let mut removed_attachments = 0_u64;
    for attachment_key in attachment_keys {
        let file_name_matches = std::path::Path::new(&attachment_key)
            .file_name()
            .and_then(|value| value.to_str())
            .is_some_and(|value| value == attachment_key);
        if !file_name_matches {
            tracing::warn!(
                patient_id = %patient_id,
                attachment_key = %attachment_key,
                "refused unsafe redacted chat attachment path"
            );
            continue;
        }

        let path = std::path::Path::new(CHAT_UPLOAD_DIR).join(&attachment_key);
        match tokio::fs::remove_file(&path).await {
            Ok(_) => removed_attachments += 1,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                tracing::warn!(
                    error = %error,
                    patient_id = %patient_id,
                    attachment_key = %attachment_key,
                    "failed to remove redacted chat attachment"
                );
            }
        }
    }
    removed_attachments
}

async fn revoke_third_party_consents_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
    request_id: Uuid,
    actor_id: Uuid,
) -> Result<PrivacyExecutionOutcome, axum::response::Response> {
    let revoked_at = Utc::now();
    let revoked_rows = sqlx::query(
        r#"UPDATE consent_records
           SET revoked_at = $2
           WHERE patient_id = $1
             AND granted = true
             AND revoked_at IS NULL
             AND (expires_at IS NULL OR expires_at > now())
             AND consent_type IN (
                 'dsgvo_data_transfer',
                 'third_party_sharing',
                 'schweigepflicht_release'
             )
           RETURNING consent_type"#,
    )
    .bind(patient_id)
    .bind(revoked_at)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "revoke third-party consents");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to revoke third-party consents",
        )
    })?;

    let mut revoked_types = Vec::new();
    for row in &revoked_rows {
        let consent_type = row.try_get::<String, _>("consent_type").unwrap_or_default();
        if !consent_type.is_empty() && !revoked_types.contains(&consent_type) {
            revoked_types.push(consent_type);
        }
    }

    let revoked_count = revoked_rows.len() as u64;
    let revoked_document_share_rows = sqlx::query(
        r#"UPDATE document_shares ds
           SET revoked_at = $2
           FROM documents d
           WHERE ds.document_id = d.id
             AND d.patient_id = $1
             AND ds.revoked_at IS NULL
             AND ds.shared_with_provider_id IS NOT NULL
           RETURNING ds.id, ds.document_id, ds.shared_with_provider_id"#,
    )
    .bind(patient_id)
    .bind(revoked_at)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "revoke third-party document shares");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to revoke third-party document shares",
        )
    })?;

    let revoked_document_share_count = revoked_document_share_rows.len() as u64;
    let mut revoked_document_ids = Vec::new();
    let mut revoked_provider_ids = Vec::new();
    let mut revoked_share_ids = Vec::new();
    for row in &revoked_document_share_rows {
        let share_id = row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil());
        if share_id != Uuid::nil() && !revoked_share_ids.contains(&share_id) {
            revoked_share_ids.push(share_id);
        }

        let document_id = row
            .try_get::<Uuid, _>("document_id")
            .unwrap_or_else(|_| Uuid::nil());
        if document_id != Uuid::nil() && !revoked_document_ids.contains(&document_id) {
            revoked_document_ids.push(document_id);
        }

        let provider_id = row
            .try_get::<Option<Uuid>, _>("shared_with_provider_id")
            .unwrap_or_default()
            .unwrap_or_else(Uuid::nil);
        if provider_id != Uuid::nil() && !revoked_provider_ids.contains(&provider_id) {
            revoked_provider_ids.push(provider_id);
        }
    }

    let legal_status_payload = json!({
        "third_party_sharing_revoked_at": revoked_at.to_rfc3339(),
        "third_party_sharing_request_id": request_id.to_string(),
        "third_party_sharing_revoked_by": actor_id.to_string(),
        "third_party_document_shares_revoked_count": revoked_document_share_count,
    });

    sqlx::query(
        r#"UPDATE patients
           SET legal_status = COALESCE(legal_status, '{}'::jsonb) || $2,
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .bind(legal_status_payload)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "persist third-party revoke legal status");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to persist third-party revoke status",
        )
    })?;
    // The request withdraws the DSGVO data transfer and the
    // Schweigepflichtsentbindung: both legal-status items are unticked until
    // a consent signed after it exists (owner decision 2026-10-12).
    let legal_status_items_withdrawn = super::patients::withdraw_document_bound_items(
        &mut **tx,
        patient_id,
        &["dsgvo_data_transfer", "schweigepflicht_release"],
        revoked_at,
    )
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "untick the legal status after a third-party revoke");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to persist third-party revoke status",
        )
    })?;

    let mut post_commit_audit_events = vec![audit::domain_event(
        "consent_revoked",
        Some(actor_id),
        "patient",
        Some(patient_id),
        json!({
            "request_id": request_id,
            "mode": "third_party_revoke",
            "consent_type": "third_party_sharing_bundle",
            "revoked_types": revoked_types,
            "revoked_count": revoked_count,
            "revoked_at": revoked_at.to_rfc3339(),
            "legal_status_items_withdrawn": legal_status_items_withdrawn,
        }),
    )];

    if revoked_document_share_count > 0 {
        post_commit_audit_events.push(audit::domain_event(
            "revoke_document_share_bundle",
            Some(actor_id),
            "patient",
            Some(patient_id),
            json!({
                "request_id": request_id,
                "mode": "third_party_revoke",
                "revoked_share_count": revoked_document_share_count,
                "revoked_share_ids": revoked_share_ids,
                "revoked_document_ids": revoked_document_ids,
                "revoked_provider_ids": revoked_provider_ids,
                "revoked_at": revoked_at.to_rfc3339(),
            }),
        ));
    }

    let post_commit_patient_events = vec![(
        "consent.revoked".to_string(),
        json!({
            "request_id": request_id,
            "mode": "third_party_revoke",
            "consent_type": "third_party_sharing_bundle",
            "revoked_types": revoked_types,
            "revoked_count": revoked_count,
            "revoked_at": revoked_at.to_rfc3339(),
        }),
    )];

    Ok(PrivacyExecutionOutcome {
        execution: json!({
            "mode": "third_party_revoke",
            "revoked_count": revoked_count,
            "revoked_types": revoked_types,
            "revoked_document_share_count": revoked_document_share_count,
            "revoked_document_ids": revoked_document_ids,
            "revoked_provider_ids": revoked_provider_ids,
            "revoked_at": revoked_at.to_rfc3339(),
        }),
        post_commit_cleanup_files: Vec::new(),
        post_commit_chat_attachments: Vec::new(),
        post_commit_audit_events,
        post_commit_patient_events,
    })
}

fn map_privacy_request_row(row: &PgRow) -> Value {
    let context = row
        .try_get::<Option<Value>, _>("context")
        .unwrap_or_default()
        .unwrap_or_else(|| json!({}));
    let due_at = row
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("due_at")
        .unwrap_or_default();
    let source = row.try_get::<String, _>("source").unwrap_or_default();
    let request_type = row.try_get::<String, _>("request_type").unwrap_or_default();
    let status = row.try_get::<String, _>("status").unwrap_or_default();
    let identity_verification_required =
        privacy_request_requires_identity_verification(&source, &request_type);
    // The live retention of the patient's medical documentation (the
    // request's `retention_until` is the snapshot taken when it was filed).
    let patient_retention_until = row
        .try_get::<Option<DateTime<Utc>>, _>("patient_retention_until")
        .unwrap_or_default();
    let is_open = matches!(status.as_str(), "requested" | "retention_hold" | "approved");
    // A decided hold has answered the data subject (Art. 12 Abs. 3 DSGVO);
    // only a request still waiting for a decision or its execution is late.
    let is_overdue = matches!(status.as_str(), "requested" | "approved")
        && due_at.is_some_and(|value| value < Utc::now());

    json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
        "patient_id": row.try_get::<Uuid, _>("patient_id").unwrap_or_else(|_| Uuid::nil()),
        "patient_pid": row.try_get::<String, _>("patient_pid").unwrap_or_default(),
        "patient_name": row.try_get::<String, _>("patient_name").unwrap_or_default(),
        "requested_by_name": row.try_get::<String, _>("requested_by_name").unwrap_or_default(),
        "reviewed_by_name": row.try_get::<Option<String>, _>("reviewed_by_name").unwrap_or_default(),
        "executed_by_name": row.try_get::<Option<String>, _>("executed_by_name").unwrap_or_default(),
        "erasure_blocked_by_retention": is_open
            && request_type == "erasure"
            && patient_retention_until.is_some(),
        "request_type": request_type,
        "source": source,
        // How the request reached the register: the patient portal, the
        // compliance workspace (staff recorded it) or the retention sweep;
        // older rows also the retired direct erasure endpoint.
        "created_via": context
            .get("created_via")
            .and_then(Value::as_str)
            .or_else(|| context.get("origin").and_then(Value::as_str)),
        "status": status,
        "reason": row.try_get::<Option<String>, _>("reason").unwrap_or_default(),
        "due_at": due_at.map(|value| value.to_rfc3339()),
        "retention_until": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("retention_until").unwrap_or_default().map(|value| value.to_rfc3339()),
        "patient_retention_until": patient_retention_until.map(|value| value.to_rfc3339()),
        "review_note": row.try_get::<Option<String>, _>("review_note").unwrap_or_default(),
        "decision_reason": row.try_get::<Option<String>, _>("decision_reason").unwrap_or_default(),
        "decision_history": context.get("decision_history").cloned().unwrap_or_else(|| json!([])),
        "identity_verification_required": identity_verification_required,
        "requested_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("requested_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        "reviewed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("reviewed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "executed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("executed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "record_summary": context.get("record_summary").cloned(),
        // Set on rows of the retired direct erasure endpoint only.
        "manual_override": context.get("manual_override").and_then(Value::as_bool).unwrap_or(false),
        "is_overdue": is_overdue,
        "identity_verification": context.get("identity_verification").cloned(),
        "deadline_extension": context.get("deadline_extension").cloned(),
        "subject_notification": context.get("subject_notification").cloned(),
        "recipients_notification": context.get("recipients_notification").cloned(),
        // Why a held request waits: `retention`, `open_business` or `date`.
        "hold_reason": (status == "retention_hold")
            .then(|| context.get("hold_reason").and_then(Value::as_str))
            .flatten(),
        "hold_open_business": (status == "retention_hold")
            .then(|| context.get("hold_open_business").cloned())
            .flatten(),
        // Running orders or invoices with an open amount right now: the
        // review offers the open-business hold only then (QA 2026-10-12 B3-05).
        "patient_open_business": row
            .try_get::<Option<bool>, _>("patient_open_business")
            .unwrap_or_default()
            .unwrap_or(false),
        // The languages the patient speaks: the reason told to the patient is
        // written in the first one the templates know (QA 2026-10-12 B2-08).
        "patient_languages": row
            .try_get::<Option<Vec<String>>, _>("patient_languages")
            .unwrap_or_default()
            .unwrap_or_default(),
    })
}

const DEFAULT_CONSENT_VALIDITY_DAYS: i64 = 365;

fn default_consent_expires_at(granted_at: DateTime<Utc>) -> DateTime<Utc> {
    granted_at + Duration::days(DEFAULT_CONSENT_VALIDITY_DAYS)
}

#[allow(clippy::result_large_err)]
fn resolve_consent_expires_at(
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
fn normalize_consent_type(value: &str) -> Result<String, axum::response::Response> {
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
fn normalize_privacy_request_type(value: &str) -> Result<String, axum::response::Response> {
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
fn normalize_privacy_request_source(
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
fn normalize_privacy_review_action(value: &str) -> Result<String, axum::response::Response> {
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

fn normalize_optional(value: Option<&str>) -> Option<String> {
    let trimmed = value?.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (status, Json(serde_json::json!({ "error": status.canonical_reason().unwrap_or("error"), "message": message }))).into_response()
}

#[cfg(test)]
mod tests {
    use super::{
        OTHER_PERSON_EXPORT_TYPES, PORTAL_EXPORT_CLOSED_TYPES, export_documents_selection_sql,
        identity_terms_pattern, narrow_export_for_patient, portal_export_documents_sql,
        scrub_statement,
    };
    use serde_json::json;

    #[test]
    fn the_patients_download_keeps_only_what_is_listed() {
        let narrowed = narrow_export_for_patient(&json!({
            "export_type": "DSGVO Art. 15 - Right of Access",
            "patient": {"first_name": "Anna", "notes": "staff", "functional_labels": ["vip"]},
            "appointments": [{"title": "Termin", "notes": "staff"}],
            "cases": [{"case_id": "C-1", "notes": "staff", "intake_snapshot": {"a": 1}}],
            "orders": [{"order_number": "O-1", "notes": "staff"}],
            "consents": [{"consent_type": "dsgvo", "context": {"note": "staff"}}],
            "documents": [{"auto_name": "Plan", "notes": "staff"}],
            "invoice_dunning_events": [{"level": "first", "note": "staff"}],
            "quotes": [{"quote_number": "Q-1", "notes": "staff", "internal_note": "staff"}],
            "invoices": [{"invoice_number": "R-1", "internal_note": "staff"}],
            "tasks": [{"title": "staff"}],
            "reminders": [{"title": "staff"}],
            "clinical_record": {"diagnoses": [{"title": "staff"}]},
            "recommendations": [{
                "title": "Kontrolle", "note_intern": "staff", "outcome_note": "staff",
                "lifecycle_status": "staff", "created_by": "staff",
            }],
            "feedback": [{"comments": "Gut", "internal_note": "staff", "review_note": "staff"}],
            "messages_manual_review": [{"user_name": "staff"}],
            "medication_evidence_reviews": [{"status": "staff"}],
            "medication_ai_analyses": [{"status": "staff"}],
            "medication_ai_analysis_events": [{"to_status": "staff"}],
            "a_section_added_later": [{"title": "staff"}],
        }));
        assert_eq!(narrowed["patient"], json!({"first_name": "Anna"}));
        assert_eq!(narrowed["orders"], json!([{"order_number": "O-1"}]));
        assert_eq!(narrowed["invoices"], json!([{"invoice_number": "R-1"}]));
        assert!(!narrowed.to_string().contains("staff"), "{narrowed}");
        assert_eq!(narrowed["recommendations"], json!([{"title": "Kontrolle"}]));
        assert_eq!(narrowed["feedback"], json!([{"comments": "Gut"}]));
        for section in [
            "tasks",
            "reminders",
            "clinical_record",
            "a_section_added_later",
        ] {
            assert!(narrowed.get(section).is_none(), "{section}");
        }
    }

    #[test]
    fn no_third_partys_file_is_open_to_the_patients_download() {
        for art in crate::routes::documents::OTHER_PERSON_DOCUMENT_ARTS {
            assert!(PORTAL_EXPORT_CLOSED_TYPES.contains(&art), "{art}");
            assert!(OTHER_PERSON_EXPORT_TYPES.contains(&art), "{art}");
        }
        for kind in OTHER_PERSON_EXPORT_TYPES {
            assert!(PORTAL_EXPORT_CLOSED_TYPES.contains(&kind), "{kind}");
        }
    }

    #[test]
    fn both_exports_share_the_other_person_selection() {
        let selection = export_documents_selection_sql();
        assert!(selection.starts_with("($2::uuid IS NULL OR (NOT (EXISTS"));
        for kind in OTHER_PERSON_EXPORT_TYPES {
            assert!(selection.contains(&format!("'{kind}'")), "{kind}");
        }
        assert!(selection.contains("->> 'subject', '') = 'payer'"));
        assert!(selection.contains("->> 'form', '') = 'legal_entity'"));
        assert!(selection.contains(&portal_export_documents_sql()));
    }

    #[test]
    fn the_identity_pattern_escapes_the_terms_and_matches_whole_words() {
        assert_eq!(identity_terms_pattern(&[]), None);
        let pattern =
            identity_terms_pattern(&["Anna Muster".to_string(), "+49 (30) 1234.567".to_string()])
                .unwrap();
        assert_eq!(
            pattern,
            r"(^|[^[:alnum:]_])(Anna Muster|\+49 \(30\) 1234\.567)(?=[^[:alnum:]_]|$)"
        );
    }

    #[test]
    fn a_scrubbed_column_with_a_length_limit_is_cut_to_it() {
        assert_eq!(
            scrub_statement(
                "internal_notes",
                &[("title", Some(255)), ("body", None)],
                "id = ANY($1)",
            ),
            "UPDATE internal_notes SET title = left(regexp_replace(title, $2, $3, 'gi'), 255), \
             body = regexp_replace(body, $2, $3, 'gi') \
             WHERE (id = ANY($1)) AND (title ~* $2 OR body ~* $2)"
        );
    }
}
