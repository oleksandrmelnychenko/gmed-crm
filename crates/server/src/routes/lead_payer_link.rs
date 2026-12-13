//! The payer's own link (owner spec "Patientenformular (Lead-Link)", section
//! 10, phase 3a, 2026-10-06).
//!
//! A third-party payer states itself what the GwG asks of it — identity,
//! identity document, relationship to the patient, source of the funds, the
//! payment route (section 8) and the legal questions — through a one-time link
//! without an account:
//!
//! 1. Staff send the link (`POST /leads/{id}/payer-link`, `leads.edit`) once
//!    the lead sent the request, named a third party and agreed that GMED
//!    contacts it. The invitation carries the short Art. 14 DSGVO notice and
//!    records that the payer was informed. One active link per lead; a resend
//!    revokes the previous one; the link works 30 days.
//! 2. The page reads the token from the URL fragment and sends it in the
//!    header `X-Payer-Link`. Opening shows the patient's name and the masked
//!    address only; a six-digit code mailed to the link's address yields a
//!    session secret (header `X-Payer-Session`, 60 minutes, renewed by every
//!    call). Only SHA-256 hashes of token, code and session are stored, no
//!    route takes them in a path or query, and none of them is logged.
//!    Wrong codes are counted in the database (5 per code, 10 per link lock
//!    it); opening, sending and checking codes sit behind a tight per-IP
//!    limiter of their own (`lib.rs`); the page's read-only poll whether a
//!    code waits (`/public/payer-link/code-status`) uses the general one.
//! 3. The payer acknowledges the privacy notice, answers (stored in
//!    `lead_payer_statements`; the declaration is untouched while the payer
//!    drafts, reads show the statement's value or else the declaration's),
//!    uploads its identity document and — at check level 2 — the proof of
//!    funds, and submits: the answers are completed and frozen, and the
//!    payer's identity is adopted into the declaration.
//!
//! A paying parent with a cabinet login gets no link: the same questions are
//! a section of that parent's cabinet (`/me/lead-requests/{id}/payer-
//! questionnaire`), with the person and identity data of the parent's
//! representative row and the payment route of the cabinet's billing section.
//!
//! The payer sees the patient's name and its own data only — no lead id,
//! nothing medical, no staff names, neither the check reasons nor the
//! expected total. A change of the payer revokes the link and clears the
//! answers ([`payer_changed_in_tx`]); conversion revokes the link and keeps
//! the statement; the purge of an unconverted lead deletes both. Every payer
//! write is audited in its transaction (field names, never values or
//! secrets) and published as `lead.portal_updated` with `change =
//! "payer_link"`. See docs/architecture/lead-payer-declaration_ua.md and
//! lead-patient-portal_ua.md.

use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Extension, Multipart, Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware,
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
};
use chrono::{DateTime, Duration, NaiveDate, SecondsFormat, SubsecRound, Utc};
use rand::RngExt;
use serde_json::{Map, Value, json};
use sqlx::{PgConnection, Postgres, Row, Transaction, postgres::PgRow};
use uuid::Uuid;

use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::auth::tokens::hash_token;
use crate::mail::connection::current_mailer;
use crate::mail::templates::{self, MailLanguage, PayerCodeEmail, PayerInvitationEmail};
use crate::mail::{MailError, OutgoingEmail, error_response};
use crate::routes::documents::{MAX_FILE_SIZE, NewStoredDocument, persist_document_file};
use crate::routes::invoices::payer::is_plausible_email;
use crate::routes::lead_enhanced_check::{self, EnhancedCheck};
use crate::routes::lead_payer::{
    self, Declaration, PaymentRouteBy, PortalBillingError, PortalBillingPatch,
};
use crate::routes::lead_portal_intake::{
    self as intake, FieldError, PORTAL_LEAD_SQL, UploadKind, coded, field_error,
};
use crate::routes::lead_representatives::{self, Representative};
use crate::services::citizenships::{normalize_citizenships, normalize_country_code};
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

/// Header of the link token (64 hex characters from the URL fragment).
pub const HEADER_LINK: &str = "x-payer-link";
/// Header of the session secret a verified code yields.
pub const HEADER_SESSION: &str = "x-payer-session";

/// Random bytes of a token and of a session secret (hex: twice as many
/// characters).
const SECRET_BYTES: usize = 32;
/// Owner defaults (contract 8.1): link 30 days, code 15 minutes, session 60
/// minutes idle, 60 seconds between codes, at most five codes an hour.
const LINK_VALID_DAYS: i64 = 30;
const CODE_VALID_MINUTES: i64 = 15;
const SESSION_IDLE_MINUTES: i64 = 60;
const CODE_RESEND_SECONDS: i64 = 60;
const CODES_PER_HOUR: usize = 5;
/// Wrong tries of one code before it is void, and of all codes before the
/// link is locked for good.
const CODE_ATTEMPTS: i32 = 5;
const LOCK_AFTER_FAILED: i32 = 10;
/// Version of the privacy notice the payer acknowledges.
pub(crate) const PRIVACY_TEXT_VERSION: &str = "payer-privacy-2026-10-06";
/// Active payer uploads per lead.
const MAX_PAYER_UPLOADS: usize = 10;
/// The name prefix of a previous payer's archived copy (owner 2026-10-24).
pub(crate) const PREVIOUS_PAYER_PREFIX: &str = "Früherer Zahler – ";
const MAX_BENEFICIAL_OWNERS: usize = 10;
/// `numeric(12, 2)`: at most 9 999 999 999.99.
#[cfg(test)]
const MAX_TOTAL_CENTS: i64 = 999_999_999_999;
/// 100 %, in hundredths.
const FULL_SHARE: i64 = 10_000;

/// The languages of the payer page, its e-mails and the payer's answer; a
/// Ukrainian one stored before stays readable but is no choice any more
/// (owner 2026-12-09, QA T9-15).
const LANGUAGES: [&str; 3] = ["de", "en", "ru"];
const SALUTATIONS: [&str; 3] = ["mr", "ms", "none"];
const CONTACT_CHANNELS: [&str; 3] = ["email", "phone", "messenger"];
const STATEMENT_TEXT_MAX: usize = 2000;

/// What the payer answers (API keys = columns of `lead_payer_statements`), in
/// column order.
const ANSWER_KEYS: [&str; 48] = [
    "salutation",
    "first_name",
    "last_name",
    "former_names",
    "date_of_birth",
    "birth_place",
    "birth_country",
    "citizenships",
    "address_supplement",
    "street",
    "city",
    "zip",
    "country",
    "habitual_residence_country",
    "phone",
    "language",
    "id_document_type",
    "id_document_number",
    "id_issuing_authority",
    "id_issuing_country",
    "id_issued_on",
    "id_valid_until",
    "organisation_name",
    "register_court",
    "register_number",
    "representative_first_name",
    "representative_last_name",
    "representative_role",
    "beneficial_owners",
    "beneficial_owners_none",
    "relationship_kind",
    "relationship",
    "occupation",
    "industry",
    "funds_sources",
    "funds_description",
    "pep_self",
    "pep_self_details",
    "pep_related",
    "pep_related_details",
    "high_risk_country",
    "high_risk_country_code",
    "sanctions_links",
    "sanctions_links_details",
    "legal_form",
    "vat_id",
    "payment_reason",
    "representative_citizenships",
];

/// The answer keys [`effective_answers`] may complete with a default from
/// the declaration (or the organisation's mask). Once the writer empties one,
/// its default is not offered again (`Answers::cleared`; recheck 2026-11-11
/// N2: an emptied street came back a second later and «Weiter» went on).
const DEFAULTED_KEYS: [&str; 17] = [
    "first_name",
    "last_name",
    "date_of_birth",
    "citizenships",
    "address_supplement",
    "street",
    "city",
    "zip",
    "country",
    "phone",
    "organisation_name",
    "register_number",
    "representative_first_name",
    "representative_last_name",
    "relationship",
    "legal_form",
    "payment_reason",
];

/// Keys only a natural person answers.
const PERSON_KEYS: [&str; 10] = [
    "salutation",
    "first_name",
    "last_name",
    "former_names",
    "date_of_birth",
    "birth_place",
    "birth_country",
    "citizenships",
    "habitual_residence_country",
    "occupation",
];

/// Keys only a company, an organisation or an insurer answers.
const ORGANISATION_KEYS: [&str; 13] = [
    "organisation_name",
    "legal_form",
    "vat_id",
    "payment_reason",
    "register_court",
    "register_number",
    "representative_first_name",
    "representative_last_name",
    "representative_role",
    "representative_citizenships",
    "beneficial_owners",
    "beneficial_owners_none",
    "industry",
];

/// What a paying parent answers in the cabinet section; the person and the
/// identity document are the representative's (edited there), the payment
/// route is the billing section's.
const CABINET_KEYS: [&str; 15] = [
    "salutation",
    "former_names",
    "habitual_residence_country",
    "language",
    "occupation",
    "funds_sources",
    "funds_description",
    "pep_self",
    "pep_self_details",
    "pep_related",
    "pep_related_details",
    "high_risk_country",
    "high_risk_country_code",
    "sanctions_links",
    "sanctions_links_details",
];

/// Section 8 of the form, written to the declaration.
const PAYMENT_ROUTE_KEYS: [&str; 7] = [
    "payment_method",
    "payment_method_details",
    "account_country",
    "account_holder",
    "bank_name",
    "via_third_party",
    "via_third_party_details",
];

/// The fields of one beneficial owner.
const OWNER_KEYS: [&str; 11] = [
    "first_name",
    "last_name",
    "date_of_birth",
    "birth_place",
    "citizenships",
    "address_supplement",
    "street",
    "zip",
    "city",
    "country",
    "share_percent",
];

/// Sources of funds of a company, an organisation or an insurer (QA
/// 2026-10-06, C7-b), in form order; a person chooses from the declaration's
/// list ([`lead_payer::SOURCE_OF_FUNDS`]). The questionnaire shows the list of
/// its payer type as `funds_source_options`.
const ORGANISATION_FUNDS_SOURCES: [&str; 6] = [
    "business_revenue",
    "equity",
    "loan",
    "insurance_benefit",
    "donation",
    "other",
];

/// The sources of funds the payer type chooses from, in form order.
fn funds_source_options(organisation: bool) -> &'static [&'static str] {
    if organisation {
        &ORGANISATION_FUNDS_SOURCES
    } else {
        lead_payer::SOURCE_OF_FUNDS
    }
}

// ----------------------------------------------------------------------------
// Routers
// ----------------------------------------------------------------------------

/// Opening the link, sending a code, checking it (behind the tight limiter).
pub fn public_tight_router() -> Router<AppState> {
    Router::new()
        .route("/public/payer-link", get(open_link))
        .route("/public/payer-link/code", post(send_code))
        .route("/public/payer-link/verify", post(verify_code))
        .layer(middleware::from_fn(payer_link_guard))
}

/// The questionnaire under a verified session (behind the general limiter).
pub fn public_router() -> Router<AppState> {
    Router::new()
        .route(
            "/public/payer-link/questionnaire",
            get(get_questionnaire).post(patch_questionnaire),
        )
        .route("/public/payer-link/consent", post(give_consent))
        .route(
            "/public/payer-link/identity-document",
            post(upload_identity_document)
                .layer(DefaultBodyLimit::max(MAX_FILE_SIZE + 1024 * 1024)),
        )
        .route(
            "/public/payer-link/register-extract",
            post(upload_register_extract).layer(DefaultBodyLimit::max(MAX_FILE_SIZE + 1024 * 1024)),
        )
        .route(
            "/public/payer-link/funds-proof",
            post(upload_funds_proof).layer(DefaultBodyLimit::max(MAX_FILE_SIZE + 1024 * 1024)),
        )
        .route(
            "/public/payer-link/documents/{document_id}",
            delete(withdraw_upload),
        )
        .route(
            "/public/payer-link/documents/{document_id}/identity-recognition",
            post(recognize_upload),
        )
        .route("/public/payer-link/submit", post(submit))
        // Polled by the code step (fix-86): here, not behind the tight
        // limiter, so waiting for a code never uses up the budget of
        // opening, sending and checking codes.
        .route("/public/payer-link/code-status", get(code_status))
        .layer(middleware::from_fn(payer_link_guard))
}

/// Staff (send, revoke, the answers) and the paying parent's section of the
/// lead cabinet. The staff "expected total" is gone (T10/T11 retired
/// 2026-10-12, endpoint removed 2026-10-22); the column keeps its history.
pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/leads/{lead_id}/payer-link",
            get(staff_get).post(staff_send),
        )
        .route("/leads/{lead_id}/payer-link/revoke", post(staff_revoke))
        // The CEO hands the code over by phone when the e-mail cannot reach
        // the payer (owner decision 2026-11-16).
        .route(
            "/leads/{lead_id}/payer-link/manual-code",
            post(staff_manual_code),
        )
        // Staff enter the payer's signed paper Selbstauskunft (owner 2026-10-30).
        .route(
            "/leads/{lead_id}/payer-questionnaire",
            get(paper_get).post(paper_patch),
        )
        .route(
            "/leads/{lead_id}/payer-questionnaire/consent",
            post(paper_consent),
        )
        .route(
            "/leads/{lead_id}/payer-questionnaire/identity-document",
            post(paper_identity_document).layer(DefaultBodyLimit::max(MAX_FILE_SIZE + 1024 * 1024)),
        )
        // The payer's link asks for the copy only; staff enter its data
        // (owner 2026-11-21), also after the payer sent the questionnaire.
        .route(
            "/leads/{lead_id}/payer-questionnaire/identity-document-data",
            put(paper_identity_data),
        )
        .route(
            "/leads/{lead_id}/payer-questionnaire/funds-proof",
            post(paper_funds_proof).layer(DefaultBodyLimit::max(MAX_FILE_SIZE + 1024 * 1024)),
        )
        .route(
            "/leads/{lead_id}/payer-questionnaire/submit",
            post(paper_submit),
        )
        .route(
            "/leads/{lead_id}/payer-questionnaire/reopen",
            post(paper_reopen),
        )
        .route(
            "/me/lead-requests/{lead_id}/payer-questionnaire",
            get(cabinet_get).post(cabinet_patch),
        )
        .route(
            "/me/lead-requests/{lead_id}/payer-questionnaire/consent",
            post(cabinet_consent),
        )
        .route(
            "/me/lead-requests/{lead_id}/payer-questionnaire/funds-proof",
            post(cabinet_funds_proof).layer(DefaultBodyLimit::max(MAX_FILE_SIZE + 1024 * 1024)),
        )
        .route(
            "/me/lead-requests/{lead_id}/payer-questionnaire/submit",
            post(cabinet_submit),
        )
}

/// The token and the session travel only in headers: a payer route asked
/// with a query string answers like an unknown route, so a link with the
/// token in its query never works. Answers are never cached.
async fn payer_link_guard(request: axum::extract::Request, next: middleware::Next) -> Response {
    if request.uri().query().is_some() {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "not_found", "message": "API route not found" })),
        )
            .into_response();
    }
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

// ----------------------------------------------------------------------------
// Secrets
// ----------------------------------------------------------------------------

/// 32 random bytes from the thread's CSPRNG, hex (as the refresh tokens).
fn new_secret() -> String {
    let mut bytes = [0u8; SECRET_BYTES];
    rand::rng().fill(&mut bytes);
    hex::encode(bytes)
}

/// Six random digits.
fn new_code() -> String {
    format!("{:06}", rand::rng().random_range(0..1_000_000u32))
}

/// A token or a session as issued: 64 lower-case hex characters.
fn is_secret(value: &str) -> bool {
    value.len() == SECRET_BYTES * 2
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// The stored hash of a code: bound to its link.
fn code_hash(link_id: Uuid, code: &str) -> String {
    hash_token(&format!("{link_id}:{code}"))
}

/// Compares two hashes in constant time without stopping at the first difference.
pub(crate) fn same_hash(left: &str, right: &str) -> bool {
    use subtle::ConstantTimeEq;
    let left_bytes = left.as_bytes();
    let right_bytes = right.as_bytes();
    left_bytes.len() == right_bytes.len() && bool::from(left_bytes.ct_eq(right_bytes))
}

/// Derives the client IP using right-to-left proxy hop peeling instead of
/// blindly trusting a spoofable leftmost `X-Forwarded-For` entry (CAB-09).
fn client_ip(headers: &HeaderMap) -> Option<String> {
    crate::rate_limit::extract_forwarded_client_ip(headers).map(|ip| ip.to_string())
}

fn normalized_email(value: Option<&str>) -> Option<String> {
    value
        .map(|value| value.trim().to_lowercase())
        .filter(|value| !value.is_empty())
}

/// `v***r@example.com`: first and last character of the local part.
fn mask_email(email: &str) -> String {
    let email = email.trim();
    let Some((local, domain)) = email.rsplit_once('@') else {
        return "***".to_string();
    };
    let characters = local.chars().collect::<Vec<_>>();
    let masked = match characters.as_slice() {
        [] => "***".to_string(),
        [only] => format!("{only}***"),
        [first, .., last] => format!("{first}***{last}"),
    };
    format!("{masked}@{domain}")
}

// ----------------------------------------------------------------------------
// Amounts
// ----------------------------------------------------------------------------

/// Hundredths of a decimal with at most two decimals (`.` or `,`), at most
/// `max`; `None` for anything else.
fn parse_cents(text: &str, max: i64) -> Option<i64> {
    let text = text.trim().replace(',', ".");
    let (whole, fraction) = text.split_once('.').unwrap_or((text.as_str(), ""));
    if whole.is_empty()
        || whole.len() > 12
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || fraction.len() > 2
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let whole: i64 = whole.parse().ok()?;
    let fraction: i64 = format!("{fraction:0<2}").parse().ok()?;
    let cents = whole.checked_mul(100)?.checked_add(fraction)?;
    (cents <= max).then_some(cents)
}

/// A JSON number or numeric text as hundredths.
fn cents_of(value: &Value, max: i64) -> Option<i64> {
    match value {
        Value::Number(number) => parse_cents(&number.to_string(), max),
        Value::String(text) => parse_cents(text, max),
        _ => None,
    }
}

fn cents_text(cents: i64) -> String {
    format!("{}.{:02}", cents / 100, cents % 100)
}

fn share_value(cents: i64) -> Value {
    serde_json::Number::from_f64(cents as f64 / 100.0)
        .map(Value::Number)
        .unwrap_or(Value::Null)
}

fn date_text(date: Option<NaiveDate>) -> Option<String> {
    date.map(|date| date.format("%Y-%m-%d").to_string())
}

// ----------------------------------------------------------------------------
// The payer's answers
// ----------------------------------------------------------------------------

/// One beneficial owner of a company.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Owner {
    first_name: String,
    last_name: String,
    date_of_birth: Option<NaiveDate>,
    birth_place: Option<String>,
    /// ISO 3166-1 alpha-2 codes (client decision 2026-11-02: several may be
    /// entered); screened with the owner.
    citizenships: Vec<String>,
    address_supplement: Option<String>,
    street: Option<String>,
    zip: Option<String>,
    city: Option<String>,
    country: Option<String>,
    /// Share in hundredths of a percent.
    share_cents: i64,
}

impl Owner {
    fn to_json(&self) -> Value {
        json!({
            "first_name": self.first_name,
            "last_name": self.last_name,
            "date_of_birth": date_text(self.date_of_birth),
            "birth_place": self.birth_place,
            "citizenships": self.citizenships,
            "address_supplement": self.address_supplement,
            "street": self.street,
            "zip": self.zip,
            "city": self.city,
            "country": self.country,
            "share_percent": share_value(self.share_cents),
        })
    }

    /// An owner as stored (written by [`owners_of`]).
    fn from_stored(value: &Value) -> Option<Self> {
        let text = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        };
        Some(Owner {
            first_name: text("first_name")?,
            last_name: text("last_name")?,
            date_of_birth: text("date_of_birth")
                .and_then(|value| NaiveDate::parse_from_str(&value, "%Y-%m-%d").ok()),
            birth_place: text("birth_place"),
            citizenships: value
                .get("citizenships")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect::<Vec<_>>()
                })
                .and_then(|codes| normalize_citizenships(&codes).ok())
                .unwrap_or_default(),
            address_supplement: text("address_supplement"),
            street: text("street"),
            zip: text("zip"),
            city: text("city"),
            country: text("country"),
            share_cents: value
                .get("share_percent")
                .and_then(|share| cents_of(share, FULL_SHARE))
                .unwrap_or(0),
        })
    }
}

/// What the payer states about itself (section 10 of the form), as stored or
/// — completed from the declaration or the representative — as effective.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Answers {
    salutation: Option<String>,
    first_name: Option<String>,
    last_name: Option<String>,
    former_names: Option<String>,
    date_of_birth: Option<NaiveDate>,
    birth_place: Option<String>,
    birth_country: Option<String>,
    citizenships: Vec<String>,
    address_supplement: Option<String>,
    street: Option<String>,
    city: Option<String>,
    zip: Option<String>,
    country: Option<String>,
    habitual_residence_country: Option<String>,
    phone: Option<String>,
    language: Option<String>,
    id_document_type: Option<String>,
    id_document_number: Option<String>,
    id_issuing_authority: Option<String>,
    id_issuing_country: Option<String>,
    id_issued_on: Option<NaiveDate>,
    id_valid_until: Option<NaiveDate>,
    organisation_name: Option<String>,
    register_court: Option<String>,
    register_number: Option<String>,
    representative_first_name: Option<String>,
    representative_last_name: Option<String>,
    representative_role: Option<String>,
    /// The signing representative's citizenships, ISO codes (client decision
    /// 2026-11-02); screened with the representative.
    representative_citizenships: Vec<String>,
    beneficial_owners: Vec<Owner>,
    beneficial_owners_none: Option<bool>,
    relationship_kind: Option<String>,
    relationship: Option<String>,
    occupation: Option<String>,
    industry: Option<String>,
    funds_sources: Vec<String>,
    funds_description: Option<String>,
    pep_self: Option<bool>,
    pep_self_details: Option<String>,
    pep_related: Option<bool>,
    pep_related_details: Option<String>,
    high_risk_country: Option<bool>,
    high_risk_country_code: Option<String>,
    sanctions_links: Option<bool>,
    sanctions_links_details: Option<String>,
    /// Block E of the risk assessment (an organisation): legal form, VAT id
    /// and why the organisation pays.
    legal_form: Option<String>,
    vat_id: Option<String>,
    payment_reason: Option<String>,
    /// Keys of [`DEFAULTED_KEYS`] the writer emptied, sorted
    /// (`cleared_defaults`): no default fills them again.
    cleared: Vec<String>,
}

impl Answers {
    /// Whether the writer emptied `key`, so that no default fills it.
    fn is_cleared(&self, key: &str) -> bool {
        self.cleared.iter().any(|cleared| cleared == key)
    }

    /// The value of one answer key as the API shows it.
    fn value(&self, key: &str) -> Value {
        match key {
            "salutation" => json!(self.salutation),
            "first_name" => json!(self.first_name),
            "last_name" => json!(self.last_name),
            "former_names" => json!(self.former_names),
            "date_of_birth" => json!(date_text(self.date_of_birth)),
            "birth_place" => json!(self.birth_place),
            "birth_country" => json!(self.birth_country),
            "citizenships" => json!(self.citizenships),
            "address_supplement" => json!(self.address_supplement),
            "street" => json!(self.street),
            "city" => json!(self.city),
            "zip" => json!(self.zip),
            "country" => json!(self.country),
            "habitual_residence_country" => json!(self.habitual_residence_country),
            "phone" => json!(self.phone),
            "language" => json!(self.language),
            "id_document_type" => json!(self.id_document_type),
            "id_document_number" => json!(self.id_document_number),
            "id_issuing_authority" => json!(self.id_issuing_authority),
            "id_issuing_country" => json!(self.id_issuing_country),
            "id_issued_on" => json!(date_text(self.id_issued_on)),
            "id_valid_until" => json!(date_text(self.id_valid_until)),
            "organisation_name" => json!(self.organisation_name),
            "register_court" => json!(self.register_court),
            "register_number" => json!(self.register_number),
            "representative_first_name" => json!(self.representative_first_name),
            "representative_last_name" => json!(self.representative_last_name),
            "representative_role" => json!(self.representative_role),
            "representative_citizenships" => json!(self.representative_citizenships),
            "beneficial_owners" => {
                Value::Array(self.beneficial_owners.iter().map(Owner::to_json).collect())
            }
            "beneficial_owners_none" => json!(self.beneficial_owners_none),
            "relationship_kind" => json!(self.relationship_kind),
            "relationship" => json!(self.relationship),
            "occupation" => json!(self.occupation),
            "industry" => json!(self.industry),
            "funds_sources" => json!(self.funds_sources),
            "funds_description" => json!(self.funds_description),
            "pep_self" => json!(self.pep_self),
            "pep_self_details" => json!(self.pep_self_details),
            "pep_related" => json!(self.pep_related),
            "pep_related_details" => json!(self.pep_related_details),
            "high_risk_country" => json!(self.high_risk_country),
            "high_risk_country_code" => json!(self.high_risk_country_code),
            "sanctions_links" => json!(self.sanctions_links),
            "sanctions_links_details" => json!(self.sanctions_links_details),
            "legal_form" => json!(self.legal_form),
            "vat_id" => json!(self.vat_id),
            "payment_reason" => json!(self.payment_reason),
            _ => Value::Null,
        }
    }

    /// Every answer key; the keys of the other payer type are `null`.
    fn to_json(&self, organisation: bool) -> Value {
        Value::Object(
            ANSWER_KEYS
                .iter()
                .map(|key| {
                    let value = if applies(key, organisation) {
                        self.value(key)
                    } else {
                        Value::Null
                    };
                    (key.to_string(), value)
                })
                .collect(),
        )
    }

    /// The payer's name: the organisation, or first and last name.
    fn display_name(&self, organisation: bool) -> Option<String> {
        let name = if organisation {
            self.organisation_name.clone().unwrap_or_default()
        } else {
            [self.first_name.as_deref(), self.last_name.as_deref()]
                .into_iter()
                .flatten()
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        };
        let name = name.trim().to_string();
        (!name.is_empty()).then_some(name)
    }
}

/// Whether an answer key belongs to the payer type.
fn applies(key: &str, organisation: bool) -> bool {
    if organisation {
        !PERSON_KEYS.contains(&key)
    } else {
        !ORGANISATION_KEYS.contains(&key)
    }
}

/// The row of `lead_payer_statements`.
#[derive(Clone, Debug, Default)]
struct Statement {
    /// `link`, `cabinet` or `staff` (staff entered the signed paper
    /// Selbstauskunft, owner 2026-10-30).
    source: Option<String>,
    link_id: Option<Uuid>,
    privacy_ack_at: Option<DateTime<Utc>>,
    privacy_text_version: Option<String>,
    privacy_ip: Option<String>,
    contact_channels: Vec<String>,
    confirmed_email: Option<String>,
    email_confirmed_at: Option<DateTime<Utc>>,
    answers: Answers,
    declared_correct_at: Option<DateTime<Utc>>,
    submitted_at: Option<DateTime<Utc>>,
    adopted_at: Option<DateTime<Utc>>,
    updated_at: Option<DateTime<Utc>>,
}

const STATEMENT_COLUMNS: &str = "source, link_id, privacy_ack_at, privacy_text_version, privacy_ip, \
     contact_channels, confirmed_email, email_confirmed_at, salutation, first_name, last_name, \
     former_names, date_of_birth, birth_place, birth_country, citizenships, address_supplement, street, city, zip, \
     country, habitual_residence_country, phone, language, id_document_type, id_document_number, \
     id_issuing_authority, id_issuing_country, id_issued_on, id_valid_until, organisation_name, \
     register_court, register_number, representative_first_name, representative_last_name, \
     representative_role, beneficial_owners, beneficial_owners_none, relationship_kind, \
     relationship, occupation, industry, funds_sources, funds_description, pep_self, \
     pep_self_details, pep_related, pep_related_details, high_risk_country, \
     high_risk_country_code, sanctions_links, sanctions_links_details, legal_form, vat_id, \
     payment_reason, representative_citizenships, cleared_defaults, declared_correct_at, \
     submitted_at, adopted_at, updated_at";

/// `lead_payer_statements.source` of the answers staff entered from the
/// signed paper Selbstauskunft (owner 2026-10-30).
pub(crate) const SOURCE_STAFF: &str = "staff";

impl Statement {
    /// Staff entered these answers from the payer's signed paper
    /// Selbstauskunft («внёс сотрудник»).
    fn by_staff(&self) -> bool {
        self.source.as_deref() == Some(SOURCE_STAFF)
    }

    fn from_row(row: &PgRow) -> Self {
        let text = |column: &str| {
            row.try_get::<Option<String>, _>(column)
                .ok()
                .flatten()
                .filter(|value| !value.trim().is_empty())
        };
        let date = |column: &str| row.try_get::<Option<NaiveDate>, _>(column).ok().flatten();
        let time = |column: &str| {
            row.try_get::<Option<DateTime<Utc>>, _>(column)
                .ok()
                .flatten()
        };
        let answer = |column: &str| row.try_get::<Option<bool>, _>(column).ok().flatten();
        let list = |column: &str| row.try_get::<Vec<String>, _>(column).unwrap_or_default();
        let owners = row
            .try_get::<Value, _>("beneficial_owners")
            .ok()
            .and_then(|value| value.as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(Owner::from_stored)
            .collect();
        Statement {
            source: text("source"),
            link_id: row.try_get("link_id").ok().flatten(),
            privacy_ack_at: time("privacy_ack_at"),
            privacy_text_version: text("privacy_text_version"),
            privacy_ip: text("privacy_ip"),
            contact_channels: list("contact_channels"),
            confirmed_email: text("confirmed_email"),
            email_confirmed_at: time("email_confirmed_at"),
            answers: Answers {
                salutation: text("salutation"),
                first_name: text("first_name"),
                last_name: text("last_name"),
                former_names: text("former_names"),
                date_of_birth: date("date_of_birth"),
                birth_place: text("birth_place"),
                birth_country: text("birth_country"),
                citizenships: list("citizenships"),
                address_supplement: text("address_supplement"),
                street: text("street"),
                city: text("city"),
                zip: text("zip"),
                country: text("country"),
                habitual_residence_country: text("habitual_residence_country"),
                phone: text("phone"),
                language: text("language"),
                id_document_type: text("id_document_type"),
                id_document_number: text("id_document_number"),
                id_issuing_authority: text("id_issuing_authority"),
                id_issuing_country: text("id_issuing_country"),
                id_issued_on: date("id_issued_on"),
                id_valid_until: date("id_valid_until"),
                organisation_name: text("organisation_name"),
                register_court: text("register_court"),
                register_number: text("register_number"),
                representative_first_name: text("representative_first_name"),
                representative_last_name: text("representative_last_name"),
                representative_role: text("representative_role"),
                representative_citizenships: list("representative_citizenships"),
                beneficial_owners: owners,
                beneficial_owners_none: answer("beneficial_owners_none"),
                relationship_kind: text("relationship_kind"),
                relationship: text("relationship"),
                occupation: text("occupation"),
                industry: text("industry"),
                funds_sources: list("funds_sources"),
                funds_description: text("funds_description"),
                pep_self: answer("pep_self"),
                pep_self_details: text("pep_self_details"),
                pep_related: answer("pep_related"),
                pep_related_details: text("pep_related_details"),
                high_risk_country: answer("high_risk_country"),
                high_risk_country_code: text("high_risk_country_code"),
                sanctions_links: answer("sanctions_links"),
                sanctions_links_details: text("sanctions_links_details"),
                legal_form: text("legal_form"),
                vat_id: text("vat_id"),
                payment_reason: text("payment_reason"),
                cleared: list("cleared_defaults"),
            },
            declared_correct_at: time("declared_correct_at"),
            submitted_at: time("submitted_at"),
            adopted_at: time("adopted_at"),
            updated_at: time("updated_at"),
        }
    }
}

async fn load_statement(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<Statement>, sqlx::Error> {
    Ok(sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {STATEMENT_COLUMNS} FROM lead_payer_statements WHERE lead_id = $1"
    )))
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    .as_ref()
    .map(Statement::from_row))
}

/// Writes every answer of the statement row (the row exists).
async fn store_answers(
    conn: &mut PgConnection,
    lead_id: Uuid,
    answers: &Answers,
    answered_by: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let owners = Value::Array(
        answers
            .beneficial_owners
            .iter()
            .map(Owner::to_json)
            .collect(),
    );
    sqlx::query(
        r#"UPDATE lead_payer_statements SET
               salutation = $2, first_name = $3, last_name = $4, former_names = $5,
               date_of_birth = $6, birth_place = $7, birth_country = $8, citizenships = $9,
               address_supplement = $51, street = $10, city = $11, zip = $12, country = $13,
               habitual_residence_country = $14, phone = $15, language = $16,
               id_document_type = $17, id_document_number = $18, id_issuing_authority = $19,
               id_issuing_country = $20, id_issued_on = $21, id_valid_until = $22,
               organisation_name = $23, register_court = $24, register_number = $25,
               representative_first_name = $26, representative_last_name = $27,
               representative_role = $28, beneficial_owners = $29,
               beneficial_owners_none = $30, relationship_kind = $31, relationship = $32,
               occupation = $33, industry = $34, funds_sources = $35, funds_description = $36,
               pep_self = $37, pep_self_details = $38, pep_related = $39,
               pep_related_details = $40, high_risk_country = $41,
               high_risk_country_code = $42, sanctions_links = $43,
               sanctions_links_details = $44, legal_form = $45, vat_id = $46,
               payment_reason = $47, answered_by_user = $48,
               representative_citizenships = $49, cleared_defaults = $50, updated_at = now()
           WHERE lead_id = $1"#,
    )
    .bind(lead_id)
    .bind(&answers.salutation)
    .bind(&answers.first_name)
    .bind(&answers.last_name)
    .bind(&answers.former_names)
    .bind(answers.date_of_birth)
    .bind(&answers.birth_place)
    .bind(&answers.birth_country)
    .bind(&answers.citizenships)
    .bind(&answers.street)
    .bind(&answers.city)
    .bind(&answers.zip)
    .bind(&answers.country)
    .bind(&answers.habitual_residence_country)
    .bind(&answers.phone)
    .bind(&answers.language)
    .bind(&answers.id_document_type)
    .bind(&answers.id_document_number)
    .bind(&answers.id_issuing_authority)
    .bind(&answers.id_issuing_country)
    .bind(answers.id_issued_on)
    .bind(answers.id_valid_until)
    .bind(&answers.organisation_name)
    .bind(&answers.register_court)
    .bind(&answers.register_number)
    .bind(&answers.representative_first_name)
    .bind(&answers.representative_last_name)
    .bind(&answers.representative_role)
    .bind(owners)
    .bind(answers.beneficial_owners_none)
    .bind(&answers.relationship_kind)
    .bind(&answers.relationship)
    .bind(&answers.occupation)
    .bind(&answers.industry)
    .bind(&answers.funds_sources)
    .bind(&answers.funds_description)
    .bind(answers.pep_self)
    .bind(&answers.pep_self_details)
    .bind(answers.pep_related)
    .bind(&answers.pep_related_details)
    .bind(answers.high_risk_country)
    .bind(&answers.high_risk_country_code)
    .bind(answers.sanctions_links)
    .bind(&answers.sanctions_links_details)
    .bind(&answers.legal_form)
    .bind(&answers.vat_id)
    .bind(&answers.payment_reason)
    .bind(answered_by)
    .bind(&answers.representative_citizenships)
    .bind(&answers.cleared)
    .bind(&answers.address_supplement)
    .execute(&mut *conn)
    .await
    .map(|_| ())
}

// ----------------------------------------------------------------------------
// Effective values, check level and what is missing
// ----------------------------------------------------------------------------

/// `target` keeps its value; without one it takes `fallback` while that fits
/// the statement's limit (a longer declaration value is asked again).
fn fill(target: &mut Option<String>, fallback: Option<&String>, max: usize) {
    if target.is_none() {
        *target = fallback
            .filter(|value| !value.trim().is_empty() && value.chars().count() <= max)
            .cloned();
    }
}

/// What the lead entered in the cabinet's mask of a paying organisation
/// (`lead_payer_declarations.organisation_*`): defaults of the payer link.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct OrganisationMask {
    legal_form: Option<String>,
    register_number: Option<String>,
    contact_name: Option<String>,
    /// Why the payment goes through the organisation, as the lead answered it
    /// in the cabinet (`lead_gwg_declarations.payment_background`): the
    /// default of the organisation's own "why do you pay" (QA 2026-10-11
    /// A-36c: the organisation answered the same question again).
    payment_reason: Option<String>,
}

async fn load_organisation_mask(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<OrganisationMask, sqlx::Error> {
    let row = sqlx::query(
        r#"SELECT d.organisation_legal_form, d.organisation_register_number,
                  d.organisation_contact_name, g.payment_background
           FROM lead_payer_declarations d
           LEFT JOIN lead_gwg_declarations g ON g.lead_id = d.lead_id
           WHERE d.lead_id = $1"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?;
    let text = |column: &str| {
        row.as_ref()
            .and_then(|row| row.try_get::<Option<String>, _>(column).ok().flatten())
            .filter(|value| !value.trim().is_empty())
    };
    Ok(OrganisationMask {
        legal_form: text("organisation_legal_form"),
        register_number: text("organisation_register_number"),
        contact_name: text("organisation_contact_name"),
        payment_reason: text("payment_background"),
    })
}

/// A contact person's name in one field, as first and last name: the last
/// word is the last name.
fn split_name(name: &str) -> (Option<String>, Option<String>) {
    let name = name.split_whitespace().collect::<Vec<_>>();
    match name.split_last() {
        None => (None, None),
        Some((last, [])) => (None, Some(last.to_string())),
        Some((last, first)) => (Some(first.join(" ")), Some(last.to_string())),
    }
}

/// The answers as the payer sees and submits them (D2): the statement's
/// value, otherwise — through the link — what the lead entered about the
/// payer in the declaration as editable defaults; for a paying parent the
/// person and the identity document are the representative's (phase 1b-2),
/// whatever the statement holds for them.
///
/// Defaults (owner 2026-10-10, QA C4-f / A4-d, replacing the names-only rule
/// of QA 2026-10-06): the name, the date of birth, the citizenships, the
/// address and the phone of a person; the name, the legal form, the register
/// number, the contact person, the seat and the phone of an organisation;
/// the relationship. Never the patient's own data, nothing medical, no risk
/// data, no identity document. A declaration whose identity a payer stated
/// on an earlier link (`identity_adopted_at`) gives the name and the
/// relationship only: whoever holds a new address never sees the previous
/// payer's answers (QA 2026-10-06, S1). The e-mail is the link's own.
fn effective_answers(
    stored: &Answers,
    declaration: &Declaration,
    parent: Option<&Representative>,
    mask: &OrganisationMask,
) -> Answers {
    let mut answers = stored.clone();
    if let Some(parent) = parent {
        let extras = &parent.extras;
        let own = |value: &str| {
            let value = value.trim();
            (!value.is_empty()).then(|| value.to_string())
        };
        answers.first_name = own(&parent.first_name);
        answers.last_name = own(&parent.last_name);
        answers.date_of_birth = parent.date_of_birth.or(declaration.date_of_birth);
        answers.birth_place = extras.birth_place.clone();
        answers.birth_country = extras.birth_country.clone();
        answers.citizenships = if extras.citizenships.is_empty() {
            declaration.citizenships.clone()
        } else {
            extras.citizenships.clone()
        };
        answers.address_supplement = extras.address_supplement.clone();
        answers.street = extras.street.clone();
        answers.zip = extras.zip.clone();
        answers.city = extras.city.clone();
        answers.country = extras.country.clone();
        answers.phone = parent.phone.clone();
        answers.id_document_type = extras.id_document_type.clone();
        answers.id_document_number = extras.id_document_number.clone();
        answers.id_issuing_authority = extras.id_issuing_authority.clone();
        answers.id_issuing_country = extras.id_issuing_country.clone();
        answers.id_issued_on = extras.id_issued_on;
        answers.id_valid_until = extras.id_valid_until;
        for (target, fallback, max) in [
            (
                &mut answers.first_name,
                declaration.first_name.as_ref(),
                100,
            ),
            (&mut answers.last_name, declaration.last_name.as_ref(), 100),
            (
                &mut answers.birth_place,
                declaration.place_of_birth.as_ref(),
                200,
            ),
            (
                &mut answers.address_supplement,
                declaration.address_supplement.as_ref(),
                200,
            ),
            (&mut answers.street, declaration.street.as_ref(), 200),
            (&mut answers.zip, declaration.zip.as_ref(), 20),
            (&mut answers.city, declaration.city.as_ref(), 200),
            (&mut answers.country, declaration.country.as_ref(), 2),
            (&mut answers.phone, declaration.phone.as_ref(), 200),
        ] {
            fill(target, fallback, max);
        }
        answers.relationship_kind = declaration.relationship_kind.clone();
        answers.relationship = declaration.relationship.clone();
        // A paying representative (2026-10-19) keeps no relationship on the
        // declaration, and the cabinet section may not state one: it is the
        // representative's own relation to the child — a parent, or a
        // guardian described in words. Without it the section could never be
        // sent (scenario test 2026-10-23).
        if answers.relationship_kind.is_none() {
            if crate::routes::leads::is_legal_guardian_relation(parent.relation.as_deref()) {
                answers.relationship_kind = Some("other".to_string());
                answers.relationship = Some("Vormund".to_string());
            } else {
                answers.relationship_kind = Some("parent".to_string());
            }
        }
        // A parent is a person: nothing of an organisation.
        answers.organisation_name = None;
        answers.register_court = None;
        answers.register_number = None;
        answers.representative_first_name = None;
        answers.representative_last_name = None;
        answers.representative_role = None;
        answers.representative_citizenships = Vec::new();
        answers.beneficial_owners = Vec::new();
        answers.beneficial_owners_none = None;
        answers.industry = None;
        answers.legal_form = None;
        answers.vat_id = None;
        answers.payment_reason = None;
        return answers;
    }
    // An answer the payer emptied stays empty: its default is not offered
    // again (recheck 2026-11-11 N2).
    let offered = |key: &str| !stored.is_cleared(key);
    for (key, target, fallback, max) in [
        (
            "first_name",
            &mut answers.first_name,
            declaration.first_name.as_ref(),
            100,
        ),
        (
            "last_name",
            &mut answers.last_name,
            declaration.last_name.as_ref(),
            100,
        ),
        (
            "organisation_name",
            &mut answers.organisation_name,
            declaration.organisation_name.as_ref(),
            200,
        ),
        (
            "relationship",
            &mut answers.relationship,
            declaration.relationship.as_ref(),
            200,
        ),
    ] {
        if offered(key) {
            fill(target, fallback, max);
        }
    }
    if declaration.identity_adopted_at.is_none() {
        for (key, target, fallback, max) in [
            (
                "address_supplement",
                &mut answers.address_supplement,
                declaration.address_supplement.as_ref(),
                200,
            ),
            (
                "street",
                &mut answers.street,
                declaration.street.as_ref(),
                200,
            ),
            ("zip", &mut answers.zip, declaration.zip.as_ref(), 20),
            ("city", &mut answers.city, declaration.city.as_ref(), 200),
            (
                "country",
                &mut answers.country,
                declaration.country.as_ref(),
                2,
            ),
            ("phone", &mut answers.phone, declaration.phone.as_ref(), 200),
        ] {
            if offered(key) {
                fill(target, fallback, max);
            }
        }
        if declaration.is_organisation() {
            let (first, last) = mask
                .contact_name
                .as_deref()
                .map(split_name)
                .unwrap_or_default();
            for (key, target, fallback, max) in [
                (
                    "legal_form",
                    &mut answers.legal_form,
                    mask.legal_form.as_ref(),
                    100,
                ),
                (
                    "register_number",
                    &mut answers.register_number,
                    mask.register_number.as_ref(),
                    60,
                ),
                (
                    "representative_first_name",
                    &mut answers.representative_first_name,
                    first.as_ref(),
                    100,
                ),
                (
                    "representative_last_name",
                    &mut answers.representative_last_name,
                    last.as_ref(),
                    100,
                ),
                (
                    "payment_reason",
                    &mut answers.payment_reason,
                    mask.payment_reason.as_ref(),
                    STATEMENT_TEXT_MAX,
                ),
            ] {
                if offered(key) {
                    fill(target, fallback, max);
                }
            }
        } else {
            if answers.date_of_birth.is_none() && offered("date_of_birth") {
                answers.date_of_birth = declaration.date_of_birth;
            }
            if answers.citizenships.is_empty() && offered("citizenships") {
                answers.citizenships =
                    normalize_citizenships(&declaration.citizenships).unwrap_or_default();
            }
        }
    }
    if answers.relationship_kind.is_none() {
        answers.relationship_kind = declaration.relationship_kind.clone();
    }
    // The words describe the kind `other` only.
    if answers.relationship_kind.as_deref() != Some("other") {
        answers.relationship = None;
    }
    answers
}

/// The check level of the payer (D4, computed, never stored): level 2 when
/// the enhanced check of the lead is required by the owner's rule of
/// 2026-10-07 ([`lead_enhanced_check`]: a black-list residence or
/// citizenship of the patient or of the payer, or a confirmed sanctions match
/// of either), else level 1. Level 2 asks for the proof of funds. The reasons
/// are the rule's keys, `sanctions_review_pending` among them as information
/// on either level. A PEP, a country of the longer high-risk list, cash or
/// crypto and staff's expected total are information for staff and never
/// raise the level.
fn check_level(check: &EnhancedCheck) -> (u8, Vec<&'static str>) {
    (1 + u8::from(check.required), check.reasons.clone())
}

/// What the submit needs besides the answers.
struct Requirements<'a> {
    privacy_acknowledged: bool,
    payer_type: &'a str,
    id_uploaded: bool,
    /// An organisation's register extract is on file (filed by staff): it
    /// stands for the representative's ID (owner 2026-10-30), on the paper
    /// path and on the payer's link alike.
    register_extract: bool,
    /// The enhanced check is required: the payer states the source of the
    /// funds (client and owner 2026-10-19: asked only by a trigger).
    funds_required: bool,
    funds_proof_required: bool,
    funds_proof_uploaded: bool,
    /// Section 8 as stored, when this questionnaire asks it (the link; a
    /// paying parent answers it in the billing section).
    payment_route: Option<&'a Declaration>,
    /// Block E of the risk assessment is open: an organisation states its
    /// legal form and why it pays.
    organisation_follow_up: bool,
    today: NaiveDate,
}

/// What is still missing before the payer can submit, in form order
/// (contract 3.5). An identity document that has expired counts as missing.
fn missing_for_submit(answers: &Answers, required: &Requirements<'_>) -> Vec<&'static str> {
    let filled = |value: &Option<String>| {
        value
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty())
    };
    let organisation = required.payer_type != lead_payer::PAYER_TYPE_PERSON;
    let company = required.payer_type == "company";
    // The beneficial owners (or "nobody holds more than 25 %") of every legal
    // entity: a company and an organisation (QA 2026-10-11 A-36b: the cabinet
    // names every company an organisation, so a GmbH skipped them); an insurer
    // stays optional (supervised, § 14 GwG).
    let owners_required = company || required.payer_type == "organisation";
    let id_valid = answers
        .id_valid_until
        .is_some_and(|date| date >= required.today);
    let relationship_described =
        answers.relationship_kind.as_deref() != Some("other") || filled(&answers.relationship);
    let identity_document = [
        ("id_document_type", answers.id_document_type.is_some()),
        ("id_document_number", filled(&answers.id_document_number)),
        (
            "id_issuing_authority",
            filled(&answers.id_issuing_authority),
        ),
        ("id_issuing_country", answers.id_issuing_country.is_some()),
        ("id_valid_until", id_valid),
        ("id_document_upload", required.id_uploaded),
    ];
    let address = [
        ("street", filled(&answers.street)),
        ("zip", filled(&answers.zip)),
        ("city", filled(&answers.city)),
        ("country", answers.country.is_some()),
    ];
    let mut checks: Vec<(&'static str, bool)> =
        vec![("privacy_ack", required.privacy_acknowledged)];
    if organisation {
        checks.push(("organisation_name", filled(&answers.organisation_name)));
        if required.organisation_follow_up {
            checks.push(("legal_form", filled(&answers.legal_form)));
        }
        checks.extend(address);
        if company {
            checks.push(("register_court", filled(&answers.register_court)));
            checks.push(("register_number", filled(&answers.register_number)));
        }
        checks.push((
            "representative_first_name",
            filled(&answers.representative_first_name),
        ));
        checks.push((
            "representative_last_name",
            filled(&answers.representative_last_name),
        ));
        if required.register_extract {
            checks.push(("id_document_upload", true));
        } else {
            checks.extend(identity_document);
        }
        if owners_required {
            checks.push((
                "beneficial_owners",
                answers.beneficial_owners_none == Some(true)
                    || !answers.beneficial_owners.is_empty(),
            ));
        }
        checks.push(("relationship_kind", answers.relationship_kind.is_some()));
        checks.push(("relationship", relationship_described));
        if required.organisation_follow_up {
            checks.push(("payment_reason", filled(&answers.payment_reason)));
        }
        // The industry only with the enhanced check, like a person's
        // occupation (owner 2026-10-07, applied 2026-10-24): the name, the
        // register, the seat and the contact person stay required.
        if required.funds_required {
            checks.push(("industry", filled(&answers.industry)));
        }
    } else {
        checks.extend([
            ("first_name", filled(&answers.first_name)),
            ("last_name", filled(&answers.last_name)),
            ("date_of_birth", answers.date_of_birth.is_some()),
            ("birth_place", filled(&answers.birth_place)),
            ("birth_country", answers.birth_country.is_some()),
            ("citizenships", !answers.citizenships.is_empty()),
        ]);
        checks.extend(address);
        checks.extend(identity_document);
        checks.push(("relationship_kind", answers.relationship_kind.is_some()));
        checks.push(("relationship", relationship_described));
        // The occupation only with the enhanced check (owner 2026-10-07:
        // funds, occupation and sector only when it fires; QA 2026-10-24,
        // C-3); the relationship stays required. An answer given is kept.
        if required.funds_required {
            checks.push(("occupation", filled(&answers.occupation)));
        }
    }
    if required.funds_required {
        checks.push(("funds_sources", !answers.funds_sources.is_empty()));
        checks.push((
            "funds_description",
            !answers.funds_sources.iter().any(|source| source == "other")
                || filled(&answers.funds_description),
        ));
    }
    checks.push((
        "funds_proof_upload",
        !required.funds_proof_required || required.funds_proof_uploaded,
    ));
    let mut missing: Vec<&'static str> = checks
        .into_iter()
        .filter(|(_, filled)| !filled)
        .map(|(key, _)| key)
        .collect();
    if let Some(route) = required.payment_route {
        missing.extend(
            lead_payer::portal_missing_billing(Some(route), PaymentRouteBy::Patient)
                .into_iter()
                .filter(|key| !key.starts_with("invoice_")),
        );
    }
    // No question about a high-risk third country (owner 2026-10-22): GMED
    // checks the country itself from the address and the citizenships. An
    // old stored answer stays in the row and is never required.
    for (question, answer, details, has_details) in [
        (
            "pep_self",
            answers.pep_self,
            "pep_self_details",
            filled(&answers.pep_self_details),
        ),
        (
            "pep_related",
            answers.pep_related,
            "pep_related_details",
            filled(&answers.pep_related_details),
        ),
        (
            "sanctions_links",
            answers.sanctions_links,
            "sanctions_links_details",
            filled(&answers.sanctions_links_details),
        ),
    ] {
        match answer {
            None => missing.push(question),
            Some(true) if !has_details => missing.push(details),
            Some(_) => {}
        }
    }
    missing
}

// ----------------------------------------------------------------------------
// Patches
// ----------------------------------------------------------------------------

fn invalid_field(field: &str, message: &str) -> Response {
    coded(
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_field",
        message,
        json!({ "field": field }),
    )
}

/// Which keys a writer may send.
#[derive(Clone, Copy)]
struct PatchScope {
    organisation: bool,
    cabinet: bool,
}

/// A body split into the answer keys and the keys of section 8.
type SplitPatch = (Map<String, Value>, Map<String, Value>);

/// Splits a body into answers and section 8. An unknown key — section 7 and
/// the staff fields included —, a key of the other payer type and, in the
/// cabinet, a key the parent edits elsewhere are refused with the key.
fn split_patch(body: &[u8], scope: PatchScope) -> Result<SplitPatch, Response> {
    let value: Value = if body.iter().all(u8::is_ascii_whitespace) {
        json!({})
    } else {
        serde_json::from_slice(body)
            .map_err(|_| invalid_field("body", "A JSON object is expected"))?
    };
    let Value::Object(object) = value else {
        return Err(invalid_field("body", "A JSON object is expected"));
    };
    let (mut answers, mut route) = (Map::new(), Map::new());
    for (key, value) in object {
        let name = key.as_str();
        if PAYMENT_ROUTE_KEYS.contains(&name) {
            if scope.cabinet {
                return Err(invalid_field(
                    name,
                    "The payment route is answered in the billing section",
                ));
            }
            route.insert(key, value);
        } else if ANSWER_KEYS.contains(&name) {
            if !applies(name, scope.organisation) {
                return Err(invalid_field(
                    name,
                    "This field does not apply to the payer type",
                ));
            }
            if scope.cabinet && !CABINET_KEYS.contains(&name) {
                return Err(invalid_field(
                    name,
                    "This field is edited in the representatives section",
                ));
            }
            answers.insert(key, value);
        } else {
            return Err(invalid_field(name, "Unknown field"));
        }
    }
    Ok((answers, route))
}

/// `null` clears like an empty text.
fn text_of<'a>(value: &'a Value, field: &'static str) -> Result<&'a str, FieldError> {
    match value {
        Value::Null => Ok(""),
        Value::String(text) => Ok(text),
        _ => Err(field_error(field, "A text is expected")),
    }
}

fn bool_of(value: &Value, field: &'static str) -> Result<Option<bool>, FieldError> {
    match value {
        Value::Null => Ok(None),
        Value::Bool(answer) => Ok(Some(*answer)),
        _ => Err(field_error(field, "true, false or null is expected")),
    }
}

fn list_of(value: &Value, field: &'static str) -> Result<Vec<String>, FieldError> {
    match value {
        Value::Null => Ok(Vec::new()),
        Value::Array(items) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| field_error(field, "A list of texts is expected"))
            })
            .collect(),
        _ => Err(field_error(field, "A list is expected")),
    }
}

fn country_of(value: &str, field: &'static str) -> Result<Option<String>, FieldError> {
    normalize_country_code(Some(value))
        .map_err(|_| field_error(field, "Use an ISO 3166-1 alpha-2 country code"))
}

/// A date that has happened: not in the future, not before 1900.
fn past_date(
    value: &str,
    field: &'static str,
    today: NaiveDate,
) -> Result<Option<NaiveDate>, FieldError> {
    let date = intake::optional_date(value, field)?;
    if date.is_some_and(|date| date > today) {
        return Err(field_error(field, "The date is in the future"));
    }
    if date
        .is_some_and(|date| NaiveDate::from_ymd_opt(1900, 1, 1).is_some_and(|first| date < first))
    {
        return Err(field_error(field, "The date is too early"));
    }
    Ok(date)
}

/// A free text over several lines: only the ends are trimmed.
fn long_text(value: &str, field: &'static str) -> Result<Option<String>, FieldError> {
    let value = value.replace("\r\n", "\n").replace('\r', "\n");
    let value = value.trim();
    if value.chars().count() > STATEMENT_TEXT_MAX {
        return Err(field_error(field, "Too long"));
    }
    if value
        .chars()
        .any(|character| character.is_control() && character != '\n' && character != '\t')
    {
        return Err(field_error(field, "Invalid characters"));
    }
    Ok((!value.is_empty()).then(|| value.to_string()))
}

/// The beneficial owners: at most ten, each named, with a share above 0 and
/// at most 100 % with two decimals; together at most 100 %.
fn owners_of(value: &Value, today: NaiveDate) -> Result<Vec<Owner>, FieldError> {
    const FIELD: &str = "beneficial_owners";
    let invalid = |message: &'static str| field_error(FIELD, message);
    let items = match value {
        Value::Null => return Ok(Vec::new()),
        Value::Array(items) => items,
        _ => return Err(invalid("A list is expected")),
    };
    if items.len() > MAX_BENEFICIAL_OWNERS {
        return Err(invalid("At most 10 beneficial owners"));
    }
    let mut owners = Vec::with_capacity(items.len());
    let mut total = 0;
    for item in items {
        let Value::Object(item) = item else {
            return Err(invalid("Each beneficial owner is an object"));
        };
        if item.keys().any(|key| !OWNER_KEYS.contains(&key.as_str())) {
            return Err(invalid("Unknown field of a beneficial owner"));
        }
        let text = |key: &str, max: usize| -> Result<Option<String>, FieldError> {
            match item.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(value)) => intake::clean_text(value, FIELD, max),
                Some(_) => Err(invalid("A text is expected")),
            }
        };
        let first_name = text("first_name", 100)?.ok_or_else(|| invalid("The name is required"))?;
        let last_name = text("last_name", 100)?.ok_or_else(|| invalid("The name is required"))?;
        let date_of_birth = match text("date_of_birth", 10)? {
            None => None,
            Some(value) => past_date(&value, FIELD, today)?,
        };
        let country = match text("country", 10)? {
            None => None,
            Some(value) => country_of(&value, FIELD)?,
        };
        let share_cents = item
            .get("share_percent")
            .and_then(|share| cents_of(share, FULL_SHARE))
            .filter(|share| *share > 0)
            .ok_or_else(|| {
                invalid("The share is above 0 and at most 100 percent with two decimals")
            })?;
        total += share_cents;
        let citizenships = match item.get("citizenships") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(values)) => {
                let codes = values
                    .iter()
                    .map(|value| value.as_str().map(str::to_string))
                    .collect::<Option<Vec<_>>>()
                    .ok_or_else(|| invalid("Use ISO 3166-1 alpha-2 country codes"))?;
                normalize_citizenships(&codes)
                    .map_err(|_| invalid("Use ISO 3166-1 alpha-2 country codes"))?
            }
            Some(_) => return Err(invalid("Use ISO 3166-1 alpha-2 country codes")),
        };
        owners.push(Owner {
            first_name,
            last_name,
            date_of_birth,
            birth_place: text("birth_place", 200)?,
            citizenships,
            address_supplement: text("address_supplement", 200)?,
            street: text("street", 200)?,
            zip: text("zip", 20)?,
            city: text("city", 200)?,
            country,
            share_cents,
        });
    }
    if total > FULL_SHARE {
        return Err(invalid("The shares add up to more than 100 percent"));
    }
    Ok(owners)
}

/// The payer's phone (owner decision 2026-10-22): a new or changed number
/// follows the payer declaration's rule
/// ([`super::lead_payer::is_valid_payer_phone`]); the stored number (an older
/// one may not) stays acceptable as it is.
fn payer_phone(value: &str, stored: Option<&str>) -> Result<Option<String>, FieldError> {
    let phone = intake::clean_text(value, "phone", 200)?;
    match &phone {
        Some(phone)
            if stored != Some(phone.as_str())
                && !super::lead_payer::is_valid_payer_phone(phone) =>
        {
            Err(FieldError {
                code: "payer_phone_invalid",
                field: "phone",
                message: "Invalid phone number",
            })
        }
        _ => Ok(phone),
    }
}

/// Applies the sent answer keys to the stored answers; the result is what
/// gets stored. Details belong to a "yes", "nobody over 25 %" clears the
/// list; the sources of funds are those of the payer type
/// (`organisation`); the rules that look at the declaration too are applied
/// by the caller ([`save_patch`]). An expired identity document is refused.
fn apply_answers_patch(
    current: &Answers,
    patch: &Map<String, Value>,
    organisation: bool,
    today: NaiveDate,
) -> Result<Answers, FieldError> {
    apply_answers_patch_with(current, patch, organisation, today, false)
}

/// [`apply_answers_patch`]; `allow_expired` stores an expired identity
/// document (staff entering its data from the copy, qa-fix-117: as the
/// patient's, recorded but never identifying — the conversion readiness and
/// the payer's GwG sheet name it).
fn apply_answers_patch_with(
    current: &Answers,
    patch: &Map<String, Value>,
    organisation: bool,
    today: NaiveDate,
    allow_expired: bool,
) -> Result<Answers, FieldError> {
    let mut next = current.clone();
    for key in ANSWER_KEYS {
        let Some(value) = patch.get(key) else {
            continue;
        };
        match key {
            "salutation" => {
                next.salutation = intake::one_of(text_of(value, key)?, key, &SALUTATIONS)?
            }
            "first_name" => next.first_name = intake::clean_name(text_of(value, key)?, key)?,
            "last_name" => next.last_name = intake::clean_name(text_of(value, key)?, key)?,
            "former_names" => {
                next.former_names = intake::clean_text(text_of(value, key)?, key, 200)?;
            }
            "date_of_birth" => next.date_of_birth = past_date(text_of(value, key)?, key, today)?,
            "birth_place" => next.birth_place = intake::clean_text(text_of(value, key)?, key, 200)?,
            "birth_country" => next.birth_country = country_of(text_of(value, key)?, key)?,
            "citizenships" => {
                next.citizenships = normalize_citizenships(&list_of(value, key)?)
                    .map_err(|_| field_error(key, "Use ISO 3166-1 alpha-2 country codes"))?;
            }
            "address_supplement" => {
                next.address_supplement = intake::clean_text(text_of(value, key)?, key, 200)?
            }
            "street" => next.street = intake::clean_text(text_of(value, key)?, key, 200)?,
            // The shared city rule for a new or changed city; a stored one stays.
            "city" => {
                let typed = text_of(value, key)?;
                next.city =
                    if crate::services::person_fields::changed(typed, current.city.as_deref()) {
                        intake::clean_city(typed, key)?
                    } else {
                        current.city.clone()
                    };
            }
            "zip" => next.zip = intake::clean_text(text_of(value, key)?, key, 20)?,
            "country" => next.country = country_of(text_of(value, key)?, key)?,
            "habitual_residence_country" => {
                next.habitual_residence_country = country_of(text_of(value, key)?, key)?;
            }
            "phone" => next.phone = payer_phone(text_of(value, key)?, current.phone.as_deref())?,
            "language" => next.language = intake::one_of(text_of(value, key)?, key, &LANGUAGES)?,
            "id_document_type" => {
                next.id_document_type =
                    intake::one_of(text_of(value, key)?, key, &intake::ID_DOCUMENT_TYPE_VALUES)?;
            }
            "id_document_number" => {
                next.id_document_number =
                    crate::services::identity_document::document_number(text_of(value, key)?, key)?;
            }
            "id_issuing_authority" => {
                next.id_issuing_authority = intake::clean_text(text_of(value, key)?, key, 200)?;
            }
            "id_issuing_country" => {
                next.id_issuing_country = country_of(text_of(value, key)?, key)?;
            }
            "id_issued_on" => next.id_issued_on = past_date(text_of(value, key)?, key, today)?,
            "id_valid_until" => {
                let valid_until = intake::optional_date(text_of(value, key)?, key)?;
                // The last day of validity still counts.
                if !allow_expired && valid_until.is_some_and(|date| date < today) {
                    return Err(FieldError {
                        code: "id_document_expired",
                        field: key,
                        message: "The identity document has expired",
                    });
                }
                next.id_valid_until = valid_until;
            }
            "organisation_name" => {
                next.organisation_name = intake::clean_text(text_of(value, key)?, key, 200)?;
            }
            "register_court" => {
                next.register_court = intake::clean_text(text_of(value, key)?, key, 200)?;
            }
            "register_number" => {
                next.register_number = intake::clean_text(text_of(value, key)?, key, 60)?;
            }
            "representative_first_name" => {
                next.representative_first_name =
                    intake::clean_text(text_of(value, key)?, key, 100)?;
            }
            "representative_last_name" => {
                next.representative_last_name = intake::clean_text(text_of(value, key)?, key, 100)?;
            }
            "representative_role" => {
                next.representative_role = intake::clean_text(text_of(value, key)?, key, 100)?;
            }
            "representative_citizenships" => {
                next.representative_citizenships = normalize_citizenships(&list_of(value, key)?)
                    .map_err(|_| field_error(key, "Use ISO 3166-1 alpha-2 country codes"))?;
            }
            "beneficial_owners" => next.beneficial_owners = owners_of(value, today)?,
            "beneficial_owners_none" => next.beneficial_owners_none = bool_of(value, key)?,
            "relationship_kind" => {
                next.relationship_kind =
                    intake::one_of(text_of(value, key)?, key, lead_payer::RELATIONSHIP_KINDS)?;
            }
            "relationship" => {
                next.relationship = intake::clean_text(text_of(value, key)?, key, 200)?
            }
            "occupation" => next.occupation = intake::clean_text(text_of(value, key)?, key, 200)?,
            "industry" => next.industry = intake::clean_text(text_of(value, key)?, key, 200)?,
            "legal_form" => next.legal_form = intake::clean_text(text_of(value, key)?, key, 100)?,
            "vat_id" => next.vat_id = intake::clean_text(text_of(value, key)?, key, 20)?,
            "payment_reason" => next.payment_reason = long_text(text_of(value, key)?, key)?,
            "funds_sources" => {
                let options = funds_source_options(organisation);
                let chosen = list_of(value, key)?;
                if chosen
                    .iter()
                    .any(|source| !options.contains(&source.trim()))
                {
                    return Err(field_error(key, "Not one of the sources of funds"));
                }
                next.funds_sources = options
                    .iter()
                    .filter(|source| chosen.iter().any(|value| value.trim() == **source))
                    .map(|source| source.to_string())
                    .collect();
            }
            "funds_description" => next.funds_description = long_text(text_of(value, key)?, key)?,
            "pep_self" => next.pep_self = bool_of(value, key)?,
            "pep_self_details" => next.pep_self_details = long_text(text_of(value, key)?, key)?,
            "pep_related" => next.pep_related = bool_of(value, key)?,
            "pep_related_details" => {
                next.pep_related_details = long_text(text_of(value, key)?, key)?;
            }
            "high_risk_country" => next.high_risk_country = bool_of(value, key)?,
            "high_risk_country_code" => {
                next.high_risk_country_code = country_of(text_of(value, key)?, key)?;
            }
            "sanctions_links" => next.sanctions_links = bool_of(value, key)?,
            "sanctions_links_details" => {
                next.sanctions_links_details = long_text(text_of(value, key)?, key)?;
            }
            _ => {}
        }
    }
    if next.pep_self != Some(true) {
        next.pep_self_details = None;
    }
    if next.pep_related != Some(true) {
        next.pep_related_details = None;
    }
    if next.high_risk_country != Some(true) {
        next.high_risk_country_code = None;
    }
    if next.sanctions_links != Some(true) {
        next.sanctions_links_details = None;
    }
    if next.beneficial_owners_none == Some(true) {
        next.beneficial_owners.clear();
    }
    // A sent key with a default is remembered as emptied while it is empty,
    // so that no default fills it again (recheck 2026-11-11 N2); an answer
    // given again forgets it.
    for key in DEFAULTED_KEYS {
        if !patch.contains_key(key) {
            continue;
        }
        let value = next.value(key);
        let empty = value.is_null() || value.as_array().is_some_and(Vec::is_empty);
        next.cleared.retain(|cleared| cleared != key);
        if empty {
            next.cleared.push(key.to_string());
        }
    }
    next.cleared.sort();
    // The document's dates fit together and the payer's birth, checked only
    // when one of them changes (an old stored answer still loads).
    if ["id_issued_on", "id_valid_until"]
        .iter()
        .any(|key| patch.contains_key(*key))
    {
        crate::services::identity_document::check_dates(
            next.id_issued_on,
            next.id_valid_until,
            next.date_of_birth,
            today,
        )?;
    }
    Ok(next)
}

// ----------------------------------------------------------------------------
// The lead, its payer and the statement
// ----------------------------------------------------------------------------

/// A file of the payer (`lead_portal_uploads` of a payer kind).
#[derive(Clone, Debug)]
struct PayerUpload {
    document_id: Uuid,
    kind: String,
    access_kind: String,
    uploaded_by: Option<Uuid>,
    uploaded_at: Option<DateTime<Utc>>,
    file_name: Option<String>,
    size_bytes: Option<i64>,
    mime_type: Option<String>,
    reviewed: bool,
    /// Staff use the file: reviewed, signed, shared, in a review, moved.
    locked: bool,
    /// An organisation's register extract, filed as a payer identity copy
    /// and told apart by its note ([`REGISTER_EXTRACT_NOTE`]).
    register_extract: bool,
}

async fn load_payer_uploads(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Vec<PayerUpload>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT u.document_id, u.kind, u.access_kind, u.uploaded_by, u.created_at,
                  u.reviewed_at, d.original_filename, d.auto_name, d.file_size, d.mime_type,
                  d.patient_id, d.signed_at,
                  (u.kind = 'payer_identity'
                   AND COALESCE(d.notes, '') LIKE 'Handelsregisterauszug%') AS register_extract,
                  EXISTS(SELECT 1 FROM document_shares s WHERE s.document_id = d.id) AS shared,
                  EXISTS(SELECT 1 FROM document_review_events r WHERE r.document_id = d.id)
                      AS in_review
           FROM lead_portal_uploads u
           JOIN documents d ON d.id = u.document_id
           WHERE u.lead_id = $1
             AND u.kind IN ('payer_identity', 'payer_funds_proof')
             AND u.withdrawn_at IS NULL
             AND d.file_deleted_at IS NULL
           ORDER BY u.created_at, u.document_id"#,
    )
    .bind(lead_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let reviewed = intake::upload_taken_over(row);
            let moved = row
                .try_get::<Option<Uuid>, _>("patient_id")
                .ok()
                .flatten()
                .is_some();
            Some(PayerUpload {
                document_id: row.try_get("document_id").ok()?,
                kind: row.try_get("kind").ok()?,
                access_kind: row.try_get("access_kind").ok()?,
                uploaded_by: row.try_get::<Option<Uuid>, _>("uploaded_by").ok().flatten(),
                uploaded_at: row.try_get::<DateTime<Utc>, _>("created_at").ok(),
                file_name: intake::upload_file_name(row),
                size_bytes: row.try_get::<Option<i64>, _>("file_size").ok().flatten(),
                mime_type: row.try_get::<Option<String>, _>("mime_type").ok().flatten(),
                reviewed,
                locked: reviewed
                    || moved
                    || row.try_get::<bool, _>("shared").unwrap_or(true)
                    || row.try_get::<bool, _>("in_review").unwrap_or(true),
                register_extract: row.try_get::<bool, _>("register_extract").unwrap_or(false),
            })
        })
        .collect())
}

/// How the payer answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    /// The payer's own link.
    Link,
    /// A paying parent with a cabinet login, in the cabinet (D5).
    Cabinet,
}

impl Mode {
    fn as_str(self) -> &'static str {
        match self {
            Mode::Link => "link",
            Mode::Cabinet => "cabinet",
        }
    }
}

/// Who looks at the questionnaire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Viewer {
    Payer,
    Parent(Uuid),
    Staff,
}

/// Everything about the lead the link and the questionnaire need.
struct LeadContext {
    patient_name: String,
    primary_language: Option<String>,
    converted: bool,
    /// Served by the portal: neither deleted nor converted.
    open: bool,
    request_submitted_at: Option<DateTime<Utc>>,
    /// Staff fill the request themselves ("Заполняю сам", the wizard's
    /// default fill mode): their entries stand for the request the lead
    /// would send from the cabinet (walk-through 2026-10-24).
    staff_fills: bool,
    /// Staff recorded the consent after the form was sent (another payer was
    /// named on it): it is current though later than the request.
    contact_consent_by_staff: bool,
    declaration: Option<Declaration>,
    /// The organisation mask the lead entered (defaults of the link).
    organisation_mask: OrganisationMask,
    loaded: lead_representatives::Loaded,
    statement: Option<Statement>,
    uploads: Vec<PayerUpload>,
    /// A current "Ausweis (Zahler/in)" / proof of the payer's funds is among
    /// the lead's documents: the paper path files them through the document
    /// upload, not the link, and they count for the answers staff enter.
    identity_on_file: bool,
    /// One of those copies is the organisation's register extract.
    register_extract_on_file: bool,
    funds_proof_on_file: bool,
}

async fn load_context(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<LeadContext>, sqlx::Error> {
    let Some(lead) = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT l.first_name, l.last_name, l.primary_language, l.portal_submitted_at,
                  l.converted_patient_id, ({PORTAL_LEAD_SQL}) AS open,
                  l.wizard_state->>'step1_fill_mode' AS fill_mode,
                  EXISTS (SELECT 1 FROM lead_payer_declarations declaration
                          WHERE declaration.lead_id = l.id
                            AND declaration.contact_consent_recorded_how IS NOT NULL)
                      AS contact_consent_by_staff
           FROM leads l
           WHERE l.id = $1"#
    )))
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(None);
    };
    let patient_name = ["first_name", "last_name"]
        .iter()
        .filter_map(|column| lead.try_get::<Option<String>, _>(*column).ok().flatten())
        .map(|part| part.trim().to_string())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let declaration = lead_payer::load_declaration(conn, lead_id).await?;
    let organisation_mask = load_organisation_mask(conn, lead_id).await?;
    let loaded = lead_representatives::load(conn, lead_id)
        .await?
        .unwrap_or_default();
    let statement = load_statement(conn, lead_id).await?;
    let uploads = load_payer_uploads(conn, lead_id).await?;
    let (identity_on_file, register_extract_on_file, funds_proof_on_file): (bool, bool, bool) =
        sqlx::query_as(
            r#"SELECT
               EXISTS (SELECT 1 FROM documents d
                       WHERE d.lead_id = $1 AND d.art = 'payer_identity'
                         AND d.status <> 'archived' AND d.file_deleted_at IS NULL),
               EXISTS (SELECT 1 FROM documents d
                       WHERE d.lead_id = $1 AND d.art = 'payer_identity'
                         AND d.notes LIKE 'Handelsregisterauszug%'
                         AND d.status <> 'archived' AND d.file_deleted_at IS NULL),
               EXISTS (SELECT 1 FROM documents d
                       WHERE d.lead_id = $1 AND d.art = 'payer_funds_proof'
                         AND d.status <> 'archived' AND d.file_deleted_at IS NULL)"#,
        )
        .bind(lead_id)
        .fetch_one(&mut *conn)
        .await?;
    Ok(Some(LeadContext {
        patient_name,
        primary_language: lead
            .try_get::<Option<String>, _>("primary_language")
            .ok()
            .flatten(),
        converted: lead
            .try_get::<Option<Uuid>, _>("converted_patient_id")
            .ok()
            .flatten()
            .is_some(),
        open: lead.try_get::<bool, _>("open").unwrap_or(false),
        request_submitted_at: lead
            .try_get::<Option<DateTime<Utc>>, _>("portal_submitted_at")
            .ok()
            .flatten(),
        staff_fills: staff_fill_mode(
            lead.try_get::<Option<String>, _>("fill_mode")
                .ok()
                .flatten()
                .as_deref(),
        ),
        contact_consent_by_staff: lead
            .try_get::<bool, _>("contact_consent_by_staff")
            .unwrap_or(false),
        declaration,
        organisation_mask,
        loaded,
        statement,
        uploads,
        identity_on_file,
        register_extract_on_file,
        funds_proof_on_file,
    }))
}

/// The wizard's step 1 mode as stored: staff fill the data in unless the
/// patient was chosen ("Заполняю сам" is the default), as for the patient
/// form (`documents::self_disclosure_source_ready`).
fn staff_fill_mode(fill_mode: Option<&str>) -> bool {
    fill_mode.map(str::trim) != Some("patient")
}

impl LeadContext {
    fn third_party(&self) -> Option<&Declaration> {
        self.declaration
            .as_ref()
            .filter(|declaration| declaration.is_third_party())
    }

    /// The minor's representative who is the payer, if any: named as such
    /// (kind `representative`, owner decision 2026-10-19) or a third party
    /// of before who is one of the representatives.
    fn paying_parent(&self) -> Option<&Representative> {
        let declaration = self.declaration.as_ref()?;
        let id = lead_representatives::payer_same_person(
            &self.loaded.representation,
            Some(declaration),
        )?;
        self.loaded.representation.find(id)
    }

    /// How the payer answers; `None` without a third party or a paying
    /// representative. A paying parent with a cabinet login answers there; a
    /// representative named as payer never gets a payer's link.
    fn mode(&self) -> Option<Mode> {
        let declaration = self.declaration.as_ref()?;
        if declaration.is_representative() {
            return self
                .paying_parent()
                .filter(|parent| parent.has_login())
                .map(|_| Mode::Cabinet);
        }
        self.third_party()?;
        Some(match self.paying_parent() {
            Some(parent) if parent.has_login() => Mode::Cabinet,
            _ => Mode::Link,
        })
    }

    /// Why staff may not send the link (D3), in check order.
    fn blocked_reason(&self) -> Option<&'static str> {
        if self.converted {
            return Some("lead_converted");
        }
        if !self.open {
            return Some("lead_deleted");
        }
        // A lead in the cabinet sends the request first; in mode "Заполняю
        // сам" staff's entries are that request (walk-through 2026-10-24).
        if self.request_submitted_at.is_none() && !self.staff_fills {
            return Some("request_not_submitted");
        }
        // A minor's paying parent is the contracting party: no payer's link
        // (owner decision 2026-10-19).
        if self
            .declaration
            .as_ref()
            .is_some_and(Declaration::is_representative)
        {
            return Some("payer_is_representative");
        }
        let Some(declaration) = self.third_party() else {
            return Some("no_third_party");
        };
        if self.mode() == Some(Mode::Cabinet) {
            return Some("payer_has_cabinet_login");
        }
        // A third party of before who is the minor's parent: no link either.
        if self.paying_parent().is_some() {
            return Some("payer_is_representative");
        }
        if declaration.contact_consent_at.is_none() {
            return Some("contact_consent_missing");
        }
        // The cabinet's request carries the current consent; staff record
        // it themselves in mode "Заполняю сам".
        if !self.staff_fills
            && !self.contact_consent_by_staff
            && declaration.contact_consent_at > self.request_submitted_at
        {
            return Some("request_not_submitted");
        }
        if !declaration.email.as_deref().is_some_and(is_plausible_email) {
            return Some("payer_email_missing");
        }
        None
    }

    fn submitted_at(&self) -> Option<DateTime<Utc>> {
        self.statement
            .as_ref()
            .and_then(|statement| statement.submitted_at)
    }
}

/// One file in the questionnaire.
struct DocumentItem {
    id: Uuid,
    file_name: Option<String>,
    size_bytes: Option<i64>,
    mime_type: Option<String>,
    uploaded_at: Option<DateTime<Utc>>,
    reviewed: bool,
    can_delete: bool,
    /// The organisation's register extract among the identity copies: the
    /// page names it as such and offers no reading of an ID for it (QA
    /// 2026-11-10).
    register_extract: bool,
    from_patient_record: bool,
    from_earlier_request: bool,
    from_other_request: bool,
}

impl DocumentItem {
    fn to_json(&self) -> Value {
        let mut value = json!({
            "id": self.id,
            "file_name": self.file_name,
            "size_bytes": self.size_bytes,
            "mime_type": self.mime_type,
            "uploaded_at": self.uploaded_at,
            "reviewed": self.reviewed,
            "can_delete": self.can_delete,
            "register_extract": self.register_extract,
        });
        if self.from_patient_record {
            value["from_patient_record"] = json!(true);
        }
        if self.from_earlier_request {
            value["from_earlier_request"] = json!(true);
        }
        if self.from_other_request {
            value["from_other_request"] = json!(true);
        }
        value
    }
}

/// The questionnaire as the payer, a paying parent or staff see it.
struct Questionnaire {
    patient_name: String,
    mode: Mode,
    payer_type: String,
    organisation: bool,
    email: Option<String>,
    statement: Statement,
    answers: Answers,
    route: Declaration,
    asked: bool,
    identity_documents: Vec<DocumentItem>,
    funds_proof_documents: Vec<DocumentItem>,
    register_extract_on_file: bool,
    level: u8,
    reasons: Vec<&'static str>,
    missing: Vec<&'static str>,
}

/// `check` is the check the payer form asks by ([`lead_enhanced_check::payer_form_check`]:
/// the stored assessment as if the draft were sent); it sets the check level.
fn questionnaire(
    context: &LeadContext,
    viewer: Viewer,
    check: &EnhancedCheck,
    today: NaiveDate,
) -> Questionnaire {
    let declaration = context.declaration.clone().unwrap_or_default();
    let parent = match context.mode() {
        Some(Mode::Cabinet) => context.paying_parent(),
        _ => None,
    };
    let mode = if parent.is_some() {
        Mode::Cabinet
    } else {
        Mode::Link
    };
    let statement = context.statement.clone().unwrap_or_default();
    let organisation = declaration.is_organisation();
    let payer_type = declaration
        .payer_type
        .clone()
        .unwrap_or_else(|| lead_payer::PAYER_TYPE_PERSON.to_string());
    let answers = effective_answers(
        &statement.answers,
        &declaration,
        parent,
        &context.organisation_mask,
    );
    let submitted = statement.submitted_at.is_some();
    let may_delete = |access_kind: &str, uploaded_by: Option<Uuid>, locked: bool| {
        !locked
            && !submitted
            && match viewer {
                Viewer::Payer => access_kind == "payer",
                Viewer::Parent(user) => uploaded_by == Some(user),
                Viewer::Staff => false,
            }
    };
    let item = |upload: &PayerUpload| DocumentItem {
        id: upload.document_id,
        file_name: upload.file_name.clone(),
        size_bytes: upload.size_bytes,
        mime_type: upload.mime_type.clone(),
        uploaded_at: upload.uploaded_at,
        reviewed: upload.reviewed,
        can_delete: may_delete(&upload.access_kind, upload.uploaded_by, upload.locked),
        register_extract: upload.register_extract,
        from_patient_record: false,
        from_earlier_request: false,
        from_other_request: false,
    };
    let identity_documents: Vec<DocumentItem> = match parent {
        // The parent's identity document is the representative's copy.
        Some(parent) => context
            .loaded
            .uploads
            .iter()
            .filter(|upload| {
                upload.representative_id == parent.id
                    && upload.kind == lead_representatives::UPLOAD_IDENTITY
            })
            .map(|upload| DocumentItem {
                id: upload.document_id,
                file_name: upload.file_name.clone(),
                size_bytes: upload.size_bytes,
                mime_type: upload.mime_type.clone(),
                uploaded_at: upload.uploaded_at,
                reviewed: upload.reviewed,
                can_delete: may_delete("guardian", upload.uploaded_by, upload.locked),
                register_extract: false,
                from_patient_record: upload.from_patient_record,
                from_earlier_request: upload.from_earlier_request,
                from_other_request: upload.from_other_request,
            })
            .collect(),
        None => context
            .uploads
            .iter()
            .filter(|upload| upload.kind == UploadKind::PayerIdentity.as_str())
            .map(&item)
            .collect(),
    };
    let funds_proof_documents: Vec<DocumentItem> = context
        .uploads
        .iter()
        .filter(|upload| upload.kind == UploadKind::PayerFundsProof.as_str())
        .map(&item)
        .collect();
    let (level, reasons) = check_level(check);
    let asked = mode == Mode::Link;
    // Staff count the payer's copies filed on the paper path too ("Ausweis
    // (Zahler/in)" uploaded as a lead document, owner 2026-10-30): the payer
    // handed them over on paper, not through the link.
    let staff = viewer == Viewer::Staff;
    let mut missing = missing_for_submit(
        &answers,
        &Requirements {
            privacy_acknowledged: statement.privacy_ack_at.is_some(),
            payer_type: &payer_type,
            id_uploaded: !identity_documents.is_empty() || (staff && context.identity_on_file),
            // Whoever files it: the extract staff hold lifts the representative's
            // ID on the payer's own page too (owner 2026-10-30, QA 2026-10-31 C S2).
            register_extract: context.register_extract_on_file,
            funds_required: level == 2,
            funds_proof_required: level == 2,
            funds_proof_uploaded: !funds_proof_documents.is_empty()
                || (staff && context.funds_proof_on_file),
            payment_route: asked.then_some(&declaration),
            organisation_follow_up: check.organisation_follow_up,
            today,
        },
    );
    // A paying parent's identity document data are staff's (like the lead's own,
    // contract 3.1), and the birth place and country are asked only with the
    // enhanced check (block K, owner 2026-10-09): the cabinet section has no
    // fields for them, so they never hold its sending (QA 2026-10-10, the
    // parent could not send).
    if mode == Mode::Cabinet {
        missing.retain(|key| {
            !matches!(
                *key,
                "birth_place"
                    | "birth_country"
                    | "id_document_type"
                    | "id_document_number"
                    | "id_issuing_authority"
                    | "id_issuing_country"
                    | "id_issued_on"
                    | "id_valid_until"
            )
        });
    } else if viewer == Viewer::Payer {
        // The payer's own link asks for the copy of the identity document
        // only (owner 2026-11-21): its data are staff's, entered from the
        // copy (`PUT …/payer-questionnaire/identity-document-data`). Staff's
        // view and the paper path keep requiring them.
        missing.retain(|key| !crate::risk::cabinet::ID_DATA_KEYS.contains(key));
    }
    let email = statement
        .confirmed_email
        .clone()
        .or_else(|| declaration.email.clone())
        // A representative named as payer: the representative's own address.
        .or_else(|| parent.and_then(|parent| parent.email.clone()));
    Questionnaire {
        patient_name: context.patient_name.clone(),
        mode,
        payer_type,
        organisation,
        email,
        statement,
        answers,
        route: declaration,
        asked,
        identity_documents,
        funds_proof_documents,
        register_extract_on_file: context.register_extract_on_file,
        level,
        reasons,
        missing,
    }
}

impl Questionnaire {
    /// The object of contract 3.5.
    fn to_payer_json(&self) -> Value {
        let route = &self.route;
        json!({
            "patient_name": self.patient_name,
            "source": self.mode.as_str(),
            "payer_type": self.payer_type,
            "state": if self.statement.submitted_at.is_some() { "submitted" } else { "draft" },
            "email": self.email,
            "email_confirmed_at": self.statement.email_confirmed_at,
            "privacy": {
                "acknowledged_at": self.statement.privacy_ack_at,
                "text_version": self
                    .statement
                    .privacy_text_version
                    .as_deref()
                    .unwrap_or(PRIVACY_TEXT_VERSION),
                "contact_channels": self.statement.contact_channels,
            },
            "answers": self.answers.to_json(self.organisation),
            // The sources of funds of the payer type, in form order.
            "funds_source_options": funds_source_options(self.organisation),
            "payment_route": {
                "payment_method": route.payment_method,
                "payment_method_details": route.payment_method_details,
                "account_country": route.account_country,
                "account_holder": route.account_holder,
                "bank_name": route.bank_name,
                "via_third_party": route.via_third_party,
                "via_third_party_details": route.via_third_party_details,
                "account_holder_suggestion": self.answers.display_name(self.organisation),
                "asked": self.asked,
            },
            "identity_documents": self
                .identity_documents
                .iter()
                .map(DocumentItem::to_json)
                .collect::<Vec<_>>(),
            "funds_proof_documents": self
                .funds_proof_documents
                .iter()
                .map(DocumentItem::to_json)
                .collect::<Vec<_>>(),
            "funds_required": self.level == 2,
            "funds_proof_required": self.level == 2,
            "register_extract_on_file": self.register_extract_on_file,
            "missing_for_submit": self.missing,
            "declared_correct_at": self.statement.declared_correct_at,
            "submitted_at": self.statement.submitted_at,
        })
    }

    /// For staff: with the check level and its reasons, the IP of the
    /// privacy acknowledgement and when the answers changed and were adopted.
    fn to_staff_json(&self) -> Value {
        let mut value = self.to_payer_json();
        value["check_level"] = json!(self.level);
        value["check_reasons"] = json!(self.reasons);
        value["privacy"]["ip"] = json!(self.statement.privacy_ip);
        value["updated_at"] = json!(self.statement.updated_at);
        value["adopted_at"] = json!(self.statement.adopted_at);
        // Staff entered the answers from the signed paper Selbstauskunft
        // («внёс сотрудник», owner 2026-10-30).
        value["entered_by_staff"] = json!(self.statement.by_staff());
        value
    }
}

async fn questionnaire_json(
    state: &AppState,
    lead_id: Uuid,
    viewer: Viewer,
) -> Result<Value, sqlx::Error> {
    let mut conn = state.db.acquire().await?;
    let Some(context) = load_context(&mut conn, lead_id).await? else {
        return Ok(Value::Null);
    };
    let check = lead_enhanced_check::payer_form_check(&mut conn, lead_id).await?;
    let built = questionnaire(&context, viewer, &check, crate::app_time::today());
    Ok(match viewer {
        Viewer::Staff => built.to_staff_json(),
        Viewer::Payer | Viewer::Parent(_) => {
            // The payer's own view of its signature package (phase 3b): a
            // status and two dates, nothing else.
            let mut value = built.to_payer_json();
            value["signature_package"] = crate::routes::lead_payer_package::payer_view(
                &mut conn,
                lead_id,
                built.statement.confirmed_email.as_deref(),
            )
            .await?;
            value
        }
    })
}

async fn questionnaire_response(
    state: &AppState,
    lead_id: Uuid,
    viewer: Viewer,
    status: StatusCode,
) -> Response {
    match questionnaire_json(state, lead_id, viewer).await {
        Ok(value) => (status, Json(value)).into_response(),
        Err(error) => intake::internal(error, "load payer questionnaire"),
    }
}

async fn publish(state: &AppState, actor: Option<Uuid>, lead_id: Uuid, access_kind: Option<&str>) {
    let mut payload = json!({ "change": "payer_link" });
    if let Some(access_kind) = access_kind {
        payload["access_kind"] = json!(access_kind);
    }
    crate::realtime::publish_lead_event(state, actor, "lead.portal_updated", lead_id, payload)
        .await;
}

// ----------------------------------------------------------------------------
// Links
// ----------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Link {
    id: Uuid,
    lead_id: Uuid,
    email: String,
    language: String,
    payer_key: Value,
    sent_by: Uuid,
    created_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
    opened_at: Option<DateTime<Utc>>,
    verified_at: Option<DateTime<Utc>>,
    code_hash: Option<String>,
    code_sent_at: Option<DateTime<Utc>>,
    code_expires_at: Option<DateTime<Utc>>,
    code_attempts: i32,
    code_delivery_channel: String,
    failed_attempts: i32,
    locked_at: Option<DateTime<Utc>>,
    session_hash: Option<String>,
    session_expires_at: Option<DateTime<Utc>>,
    revoked_at: Option<DateTime<Utc>>,
    revoked_reason: Option<String>,
}

const LINK_COLUMNS: &str = "k.id, k.lead_id, k.email, k.language, k.payer_key, k.sent_by, \
     k.created_at, k.expires_at, k.opened_at, k.verified_at, k.code_hash, k.code_sent_at, \
     k.code_expires_at, k.code_attempts, k.code_delivery_channel, k.failed_attempts, k.locked_at, k.session_hash, \
     k.session_expires_at, k.revoked_at, k.revoked_reason";

impl Link {
    fn from_row(row: &PgRow) -> Result<Self, sqlx::Error> {
        Ok(Link {
            id: row.try_get("id")?,
            lead_id: row.try_get("lead_id")?,
            email: row.try_get("email")?,
            language: row.try_get("language")?,
            payer_key: row.try_get("payer_key")?,
            sent_by: row.try_get("sent_by")?,
            created_at: row.try_get("created_at")?,
            expires_at: row.try_get("expires_at")?,
            opened_at: row.try_get("opened_at")?,
            verified_at: row.try_get("verified_at")?,
            code_hash: row.try_get("code_hash")?,
            code_sent_at: row.try_get("code_sent_at")?,
            code_expires_at: row.try_get("code_expires_at")?,
            code_attempts: row.try_get("code_attempts")?,
            code_delivery_channel: row
                .try_get::<Option<String>, _>("code_delivery_channel")
                .ok()
                .flatten()
                .unwrap_or_else(|| "email".to_string()),
            failed_attempts: row.try_get("failed_attempts")?,
            locked_at: row.try_get("locked_at")?,
            session_hash: row.try_get("session_hash")?,
            session_expires_at: row.try_get("session_expires_at")?,
            revoked_at: row.try_get("revoked_at")?,
            revoked_reason: row.try_get("revoked_reason")?,
        })
    }

    /// The status staff see.
    fn status(&self, statement: Option<&Statement>, now: DateTime<Utc>) -> &'static str {
        if self.revoked_at.is_some() {
            "revoked"
        } else if statement.is_some_and(|statement| {
            statement.submitted_at.is_some() && statement.link_id == Some(self.id)
        }) {
            "submitted"
        } else if self.locked_at.is_some() {
            "locked"
        } else if self.expires_at <= now {
            "expired"
        } else if self.verified_at.is_some() {
            "verified"
        } else if self.opened_at.is_some() {
            "opened"
        } else {
            "sent"
        }
    }
}

/// Why a call of the payer's link is refused.
enum Refusal {
    LinkInvalid,
    LinkRevoked,
    LinkExpired,
    LinkLocked,
    SessionRequired,
    SessionExpired,
    Database(sqlx::Error),
}

impl From<sqlx::Error> for Refusal {
    fn from(error: sqlx::Error) -> Self {
        Refusal::Database(error)
    }
}

impl Refusal {
    fn into_response(self) -> Response {
        let (status, code, message) = match self {
            Refusal::LinkInvalid => (
                StatusCode::UNAUTHORIZED,
                "link_invalid",
                "This link is not valid",
            ),
            Refusal::LinkRevoked => (
                StatusCode::GONE,
                "link_revoked",
                "This link is no longer valid",
            ),
            Refusal::LinkExpired => (StatusCode::GONE, "link_expired", "This link has expired"),
            Refusal::LinkLocked => (
                StatusCode::LOCKED,
                "link_locked",
                "This link is locked after too many wrong codes",
            ),
            Refusal::SessionRequired => (
                StatusCode::UNAUTHORIZED,
                "session_required",
                "Please confirm the code first",
            ),
            Refusal::SessionExpired => (
                StatusCode::UNAUTHORIZED,
                "session_expired",
                "The session has ended; please confirm a new code",
            ),
            Refusal::Database(error) => return intake::internal(error, "payer link"),
        };
        coded(status, code, message, json!({}))
    }
}

/// Resolves the token of the `X-Payer-Link` header and locks the lead row,
/// then the link row — the order of the cabinet's and staff's writes, which
/// lock the lead before they touch its links, so a payer's write and a
/// change of the payer never interleave. Unknown → `link_invalid`; revoked,
/// lead gone (deleted, converted, closed), the declaration no longer names a
/// third party or names another payer or another address than the link was
/// sent for → `link_revoked`; past its time → `link_expired`; locked →
/// `link_locked`.
async fn resolve_link(conn: &mut PgConnection, headers: &HeaderMap) -> Result<Link, Refusal> {
    resolve_link_with(conn, headers, true).await
}

/// As [`resolve_link`]; `lock: false` reads the link without the row locks
/// (the code-status poll changes nothing and must not queue behind writes).
async fn resolve_link_with(
    conn: &mut PgConnection,
    headers: &HeaderMap,
    lock: bool,
) -> Result<Link, Refusal> {
    let Some(token) = headers
        .get(HEADER_LINK)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| is_secret(value))
    else {
        return Err(Refusal::LinkInvalid);
    };
    let token_hash = hash_token(token);
    let Some(lead_id) =
        sqlx::query_scalar::<_, Uuid>("SELECT lead_id FROM lead_payer_links WHERE token_hash = $1")
            .bind(&token_hash)
            .fetch_optional(&mut *conn)
            .await?
    else {
        return Err(Refusal::LinkInvalid);
    };
    if lock {
        sqlx::query("SELECT 1 FROM leads WHERE id = $1 FOR UPDATE")
            .bind(lead_id)
            .execute(&mut *conn)
            .await?;
    }
    let lock_clause = if lock { "FOR UPDATE OF k" } else { "" };
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT {LINK_COLUMNS}, ({PORTAL_LEAD_SQL}) AS lead_open
           FROM lead_payer_links k
           JOIN leads l ON l.id = k.lead_id
           WHERE k.token_hash = $1
           {lock_clause}"#
    )))
    .bind(token_hash)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Err(Refusal::LinkInvalid);
    };
    let link = Link::from_row(&row)?;
    let lead_open = row.try_get::<bool, _>("lead_open").unwrap_or(false);
    check_usable(conn, &link, lead_open).await?;
    Ok(link)
}

/// Whether a loaded link still works: not revoked, its lead open, the
/// declaration still naming this third party at this address (no paying
/// parent), within its time and not locked. Shared by the payer's calls and
/// the CEO's manual code, so no code is issued for a link the payer could
/// not use.
async fn check_usable(
    conn: &mut PgConnection,
    link: &Link,
    lead_open: bool,
) -> Result<(), Refusal> {
    if link.revoked_at.is_some() || !lead_open {
        return Err(Refusal::LinkRevoked);
    }
    let declaration = lead_payer::load_declaration(conn, link.lead_id).await?;
    let current = declaration.filter(|declaration| {
        declaration.is_third_party()
            && declaration.contact_consent_at.is_some()
            // The link's snapshot is the earlier key: a date of birth staff
            // added since completes the same payer (QA 2026-10-25, F-G2).
            && lead_payer::same_payer_key(&link.payer_key, &declaration.payer_key())
            && normalized_email(declaration.email.as_deref()) == normalized_email(Some(&link.email))
    });
    if current.is_none() {
        return Err(Refusal::LinkRevoked);
    }
    // A minor's parent who pays is the contracting party, with or without a
    // cabinet login: no payer's link (owner decision 2026-10-19).
    if payer_is_representative(conn, link.lead_id, current.as_ref()).await? {
        return Err(Refusal::LinkRevoked);
    }
    if link.expires_at <= Utc::now() {
        return Err(Refusal::LinkExpired);
    }
    if link.locked_at.is_some() {
        return Err(Refusal::LinkLocked);
    }
    Ok(())
}

/// The `X-Payer-Session` header against the link's current session.
fn check_session(link: &Link, headers: &HeaderMap, now: DateTime<Utc>) -> Result<(), Refusal> {
    let Some(raw) = headers.get(HEADER_SESSION) else {
        return Err(Refusal::SessionRequired);
    };
    let Some(session) = raw
        .to_str()
        .ok()
        .map(str::trim)
        .filter(|value| is_secret(value))
    else {
        return Err(Refusal::SessionExpired);
    };
    match (&link.session_hash, link.session_expires_at) {
        (Some(stored), Some(until)) if until > now && same_hash(&hash_token(session), stored) => {
            Ok(())
        }
        _ => Err(Refusal::SessionExpired),
    }
}

/// A call under a verified session: the link locked, the session checked
/// and renewed (sliding), in the returned transaction.
async fn payer_session(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(Transaction<'static, Postgres>, Link), Response> {
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|error| intake::internal(error, "begin payer call"))?;
    let link = resolve_link(&mut tx, headers)
        .await
        .map_err(Refusal::into_response)?;
    let now = Utc::now();
    check_session(&link, headers, now).map_err(Refusal::into_response)?;
    sqlx::query(
        "UPDATE lead_payer_links SET session_expires_at = $2, last_seen_at = $3 WHERE id = $1",
    )
    .bind(link.id)
    .bind(now + Duration::minutes(SESSION_IDLE_MINUTES))
    .bind(now)
    .execute(&mut *tx)
    .await
    .map_err(|error| intake::internal(error, "renew payer session"))?;
    Ok((tx, link))
}

/// Ends a refused call: only the session renewal was written, so it is kept.
/// A handler that wrote before refusing rolls its savepoint back first
/// (`patch_questionnaire`, `submit`), so a refusal never commits partial work
/// nor commits a transaction a database error left aborted.
async fn refuse(tx: Transaction<'static, Postgres>, response: Response) -> Response {
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer session");
    }
    response
}

/// Revokes the active link of a lead, audited per link.
async fn revoke_active(
    conn: &mut PgConnection,
    lead_id: Uuid,
    reason: &str,
    actor: Option<Uuid>,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let revoked: Vec<Uuid> = sqlx::query_scalar(
        r#"UPDATE lead_payer_links
           SET revoked_at = now(), revoked_by = $3, revoked_reason = $2,
               session_hash = NULL, session_expires_at = NULL,
               code_hash = NULL, code_expires_at = NULL
           WHERE lead_id = $1 AND revoked_at IS NULL
           RETURNING id"#,
    )
    .bind(lead_id)
    .bind(reason)
    .bind(actor)
    .fetch_all(&mut *conn)
    .await?;
    for link_id in &revoked {
        audit::write_in_transaction(
            conn,
            &audit::domain_event(
                "payer_link_revoked",
                actor,
                "lead",
                Some(lead_id),
                json!({ "link_id": link_id, "reason": reason }),
            ),
        )
        .await?;
    }
    Ok(revoked)
}

/// Who writes the payer's answers: the payer through its link (no login,
/// the hashed client IP on the audit row), a paying parent in the cabinet,
/// or staff entering the payer's signed paper Selbstauskunft (owner rule
/// 2026-10-29: what the payer does online, staff can do from the wizard).
enum Writer {
    Link {
        link_id: Uuid,
        ip_hash: Option<String>,
    },
    Parent {
        user_id: Uuid,
    },
    Staff {
        user_id: Uuid,
    },
}

impl Writer {
    fn actor(&self) -> Option<Uuid> {
        match self {
            Writer::Link { .. } => None,
            Writer::Parent { user_id } | Writer::Staff { user_id } => Some(*user_id),
        }
    }

    fn link_id(&self) -> Option<Uuid> {
        match self {
            Writer::Link { link_id, .. } => Some(*link_id),
            Writer::Parent { .. } | Writer::Staff { .. } => None,
        }
    }

    fn access_kind(&self) -> &'static str {
        match self {
            Writer::Link { .. } => "payer",
            Writer::Parent { .. } => "guardian",
            Writer::Staff { .. } => "staff",
        }
    }

    /// A domain event of this writer: the link or the access kind in the
    /// context, never a value or a secret.
    fn event(
        &self,
        action: &str,
        entity_type: &str,
        entity_id: Uuid,
        mut context: Value,
    ) -> audit::AuditEvent {
        match self {
            Writer::Link { link_id, .. } => context["link_id"] = json!(link_id),
            Writer::Parent { .. } => context["access_kind"] = json!("guardian"),
            // Staff transcribe the payer's signed paper form.
            Writer::Staff { .. } => {
                context["access_kind"] = json!("staff");
                context["recorded_how"] = json!("paper");
            }
        }
        let mut event =
            audit::domain_event(action, self.actor(), entity_type, Some(entity_id), context);
        if let Writer::Link { ip_hash, .. } = self {
            event.ip_hash = ip_hash.clone();
        }
        event
    }
}

fn consent_required() -> Response {
    coded(
        StatusCode::FORBIDDEN,
        "payer_consent_required",
        "Please read and acknowledge the privacy notice first",
        json!({}),
    )
}

fn already_submitted() -> Response {
    coded(
        StatusCode::CONFLICT,
        "payer_submitted",
        "The answers are sent; GMED reopens them for corrections",
        json!({}),
    )
}

fn database(error: sqlx::Error) -> Response {
    intake::internal(error, "payer questionnaire")
}

fn billing_error(error: PortalBillingError) -> Response {
    match error {
        PortalBillingError::Invalid { field, message } => invalid_field(&field, message),
        PortalBillingError::Database(error) => database(error),
        PortalBillingError::RouteByPayer | PortalBillingError::NotDeclared => {
            invalid_field("payment_method", "The payment route cannot be saved")
        }
    }
}

// ----------------------------------------------------------------------------
// Writes shared by the link and the cabinet
// ----------------------------------------------------------------------------

/// The acknowledgement of the privacy notice (D7): the first one keeps its
/// time, text version, language and IP; the contact channels follow the
/// latest answer. Nothing else is writable before it. `payer_informed` is
/// whether the acknowledgement recorded the payer as informed on the
/// declaration (the link, the paying parent's cabinet, the paper form).
#[allow(clippy::too_many_arguments)]
async fn record_consent(
    conn: &mut PgConnection,
    context: &LeadContext,
    writer: &Writer,
    lead_id: Uuid,
    body: &[u8],
    ip: Option<&str>,
    default_language: Option<&str>,
    payer_informed: Option<bool>,
) -> Result<(), Response> {
    if context.submitted_at().is_some() {
        return Err(already_submitted());
    }
    let value: Value = serde_json::from_slice(body)
        .map_err(|_| invalid_field("body", "A JSON object is expected"))?;
    if value.get("acknowledged") != Some(&Value::Bool(true)) {
        return Err(invalid_field(
            "acknowledged",
            "Please acknowledge the privacy notice",
        ));
    }
    let stored = context.statement.as_ref();
    let channels = match value.get("contact_channels") {
        None => stored
            .map(|statement| statement.contact_channels.clone())
            .unwrap_or_default(),
        Some(channels) => {
            let chosen =
                list_of(channels, "contact_channels").map_err(FieldError::into_response)?;
            if chosen
                .iter()
                .any(|channel| !CONTACT_CHANNELS.contains(&channel.trim()))
            {
                return Err(invalid_field("contact_channels", "Not one of the channels"));
            }
            CONTACT_CHANNELS
                .iter()
                .filter(|channel| chosen.iter().any(|value| value.trim() == **channel))
                .map(|channel| channel.to_string())
                .collect()
        }
    };
    let language = match value.get("language") {
        // A link's Ukrainian of before is no language of the notice (QA T9-15).
        None | Some(Value::Null) => default_language
            .filter(|language| LANGUAGES.contains(language))
            .map(str::to_string),
        Some(Value::String(language)) if LANGUAGES.contains(&language.trim()) => {
            Some(language.trim().to_string())
        }
        Some(_) => return Err(invalid_field("language", "Not one of the languages")),
    };
    let first = stored.is_none_or(|statement| statement.privacy_ack_at.is_none());
    sqlx::query(
        r#"UPDATE lead_payer_statements
           SET privacy_ack_at = COALESCE(privacy_ack_at, now()),
               privacy_text_version = CASE WHEN privacy_ack_at IS NULL THEN $2
                                           ELSE privacy_text_version END,
               privacy_language = CASE WHEN privacy_ack_at IS NULL THEN $3
                                       ELSE privacy_language END,
               privacy_ip = CASE WHEN privacy_ack_at IS NULL THEN $4 ELSE privacy_ip END,
               contact_channels = $5,
               updated_at = now()
           WHERE lead_id = $1"#,
    )
    .bind(lead_id)
    .bind(PRIVACY_TEXT_VERSION)
    .bind(language)
    .bind(ip)
    .bind(channels)
    .execute(&mut *conn)
    .await
    .map_err(database)?;
    let mut audit_context = json!({ "first": first, "text_version": PRIVACY_TEXT_VERSION });
    if let Some(recorded) = payer_informed {
        audit_context["payer_informed_recorded"] = json!(recorded);
    }
    audit::write_in_transaction(
        conn,
        &writer.event(
            "payer_questionnaire_consent",
            "lead",
            lead_id,
            audit_context,
        ),
    )
    .await
    .map_err(database)
}

/// Saves the changed answer keys and, through the link, section 8 of the
/// declaration (phase 2's validation and dependent clearing). Returns
/// whether anything changed.
async fn save_patch(
    conn: &mut PgConnection,
    context: &LeadContext,
    writer: &Writer,
    lead_id: Uuid,
    body: &[u8],
    today: NaiveDate,
) -> Result<bool, Response> {
    // Staff transcribe the paper form in any order (the privacy notice the
    // payer signed on paper stays "missing" until recorded); the payer and
    // the paying parent acknowledge it first.
    let staff = matches!(writer, Writer::Staff { .. });
    let Some(statement) = context
        .statement
        .as_ref()
        .filter(|statement| staff || statement.privacy_ack_at.is_some())
    else {
        return Err(consent_required());
    };
    if statement.submitted_at.is_some() {
        return Err(already_submitted());
    }
    let declaration = context.declaration.clone().unwrap_or_default();
    let parent = match writer {
        Writer::Parent { .. } => context.paying_parent(),
        Writer::Link { .. } | Writer::Staff { .. } => None,
    };
    let organisation = declaration.is_organisation();
    let (answers_patch, route_patch) = split_patch(
        body,
        PatchScope {
            organisation,
            cabinet: matches!(writer, Writer::Parent { .. }),
        },
    )?;
    let mut next = apply_answers_patch(&statement.answers, &answers_patch, organisation, today)
        .map_err(FieldError::into_response)?;
    // The rules that look at what the payer sees: the words describe the
    // kind `other`; a habitual residence is asked only when it differs.
    let effective = effective_answers(&next, &declaration, parent, &context.organisation_mask);
    if effective.relationship_kind.as_deref() != Some("other") {
        next.relationship = None;
    }
    if effective.habitual_residence_country.is_some()
        && effective.habitual_residence_country == effective.country
    {
        next.habitual_residence_country = None;
    }
    let route = if route_patch.is_empty() {
        None
    } else {
        let patch =
            PortalBillingPatch::parse(&Value::Object(route_patch)).map_err(billing_error)?;
        Some(lead_payer::apply_payment_route_patch(&declaration, &patch).map_err(billing_error)?)
    };
    let mut changed: Vec<&'static str> = ANSWER_KEYS
        .iter()
        .copied()
        .filter(|key| {
            // Emptying an answer shown from a default changes no stored value,
            // but its default must not come back (recheck 2026-11-11 N2).
            statement.answers.value(key) != next.value(key)
                || statement.answers.is_cleared(key) != next.is_cleared(key)
        })
        .collect();
    if let Some((_, route_changed)) = &route {
        changed.extend(route_changed.iter().copied());
    }
    if changed.is_empty() {
        return Ok(false);
    }
    if next != statement.answers {
        store_answers(conn, lead_id, &next, writer.actor())
            .await
            .map_err(database)?;
    }
    if let Some((declaration, route_changed)) = &route
        && !route_changed.is_empty()
    {
        if let Writer::Staff { user_id } = writer {
            // Staff's transcription of the paper form counts at once, like
            // the staff route block (owner 2026-10-26 / 2026-10-30).
            lead_payer::store_payment_route_by_staff(conn, lead_id, declaration, *user_id)
                .await
                .map_err(database)?;
        } else {
            lead_payer::store_payment_route(conn, lead_id, declaration)
                .await
                .map_err(database)?;
            mark_payment_route(conn, lead_id).await.map_err(database)?;
        }
    }
    audit::write_in_transaction(
        conn,
        &writer.event(
            "payer_questionnaire_update",
            "lead",
            lead_id,
            json!({ "fields": changed }),
        ),
    )
    .await
    .map_err(database)?;
    // The payer's draft counts once submitted (owner decision 2026-10-25
    // «Рахувати лише відправлене», extended 2026-10-26 to the payment
    // route): its T6 / T14 / T15 and the route's T8 / T9 wait as pending.
    crate::risk::store::reassess(conn, lead_id, crate::risk::store::Cause::PayerLink, None)
        .await
        .map_err(database)?;
    Ok(true)
}

/// Key of the payer link's route marker in [`payment_route_marker`].
const PAYMENT_ROUTE_MARKER_KEY: &str = "payer_link_payment_route";

/// Digest of section 8 of `declaration` as the payer link wrote it
/// (`lead_payer_statements.payment_route_marker`). Section 8 is kept on the
/// declaration as the payer types it, yet counts only once the statement is
/// sent (owner decision 2026-10-26, extending «Рахувати лише відправлене»):
/// while the statement is unsent and the declaration's route still matches
/// this digest, its T8 / T9 are pending ([`crate::risk::inputs::load`]). A
/// route staff change afterwards no longer matches and counts at once.
pub(crate) fn payment_route_marker(lead_id: Uuid, declaration: &Declaration) -> String {
    intake::value_marker(
        lead_id,
        PAYMENT_ROUTE_MARKER_KEY,
        Some(&declaration.payment_route_marker_value()),
    )
}

/// Records that section 8 as now stored is the payer link's own.
async fn mark_payment_route(conn: &mut PgConnection, lead_id: Uuid) -> Result<(), sqlx::Error> {
    // The stored row, so the digest reads what the risk inputs read.
    let Some(stored) = lead_payer::load_declaration(conn, lead_id).await? else {
        return Ok(());
    };
    sqlx::query("UPDATE lead_payer_statements SET payment_route_marker = $2 WHERE lead_id = $1")
        .bind(lead_id)
        .bind(payment_route_marker(lead_id, &stored))
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// Why no upload of staff's paper transcription is taken now: staff need no
/// recorded privacy notice first (like their answers, [`save_patch`]), and the
/// statement row is created with the upload.
fn staff_upload_refusal(context: &LeadContext) -> Option<Response> {
    if context.submitted_at().is_some() {
        return Some(already_submitted());
    }
    (context.uploads.len() >= MAX_PAYER_UPLOADS).then(|| {
        coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "too_many_documents",
            "Too many documents of the payer",
            json!({ "max_documents": MAX_PAYER_UPLOADS }),
        )
    })
}

/// Why no upload is taken now.
fn upload_refusal(context: &LeadContext) -> Option<Response> {
    let statement = context
        .statement
        .as_ref()
        .filter(|statement| statement.privacy_ack_at.is_some());
    match statement {
        None => Some(consent_required()),
        Some(statement) if statement.submitted_at.is_some() => Some(already_submitted()),
        Some(_) if context.uploads.len() >= MAX_PAYER_UPLOADS => Some(coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "too_many_documents",
            "Too many documents of the payer",
            json!({ "max_documents": MAX_PAYER_UPLOADS }),
        )),
        Some(_) => None,
    }
}

/// The note that marks a payer identity upload as the organisation's register
/// extract (`register_extract_on_file`, the GwG sheet of a legal entity).
const REGISTER_EXTRACT_NOTE: &str = "Handelsregisterauszug (vom Zahler über den Link hochgeladen)";

/// A stored payer file, not yet registered.
struct StoredFile {
    document_id: Uuid,
    file_size: i64,
    storage_key: String,
    mime_type: String,
    sha256: String,
}

/// Reads, checks (type, content, malware scan) and stores a payer file as a
/// document of the lead (D6): not medical, internal, named after the payer.
/// `uploaded_by` is the staff member who sent the link (the document needs a
/// user) or the paying parent.
#[allow(clippy::too_many_arguments)]
async fn store_payer_file(
    state: &AppState,
    lead_id: Uuid,
    kind: UploadKind,
    payer_name: &str,
    uploaded_by: Uuid,
    ursprung: &str,
    register_extract: bool,
    multipart: &mut Multipart,
) -> Result<StoredFile, Response> {
    let (file_name, content_type, data) = intake::read_upload_file(multipart).await?;
    if intake::is_heic_upload(&file_name, content_type.as_deref(), &data) {
        return Err(intake::unsupported_upload(true));
    }
    // The same file in the same place is not stored again (owner 2026-10-24).
    let sha256 = intake::content_sha256(&data);
    let mut conn = state.db.acquire().await.map_err(database)?;
    if intake::is_duplicate_upload(&mut conn, lead_id, kind, None, &sha256)
        .await
        .map_err(database)?
    {
        return Err(intake::duplicate_document());
    }
    drop(conn);
    let mime_type =
        crate::routes::leads::validate_lead_attachment(&file_name, content_type.as_deref(), &data)
            .await?;
    if !intake::IDENTITY_DOCUMENT_MIME_TYPES.contains(&mime_type.as_str()) {
        return Err(intake::unsupported_upload(false));
    }
    // German names, like every document of the lead (QA 2026-10-10).
    let (auto_name, category) = match kind {
        // An organisation's register extract stands for the representative's
        // ID (owner 2026-10-30); the organisation uploads it itself on the
        // link (owner decision 2026-11-10). The note marks it as the extract.
        UploadKind::PayerIdentity if register_extract => {
            (format!("Handelsregisterauszug – {payer_name}"), "identity")
        }
        UploadKind::PayerIdentity => (
            format!("Ausweisdokument – Zahler/in {payer_name}"),
            "identity",
        ),
        _ => (
            format!("Nachweis der Mittelherkunft – {payer_name}"),
            "administrative",
        ),
    };
    let input = NewStoredDocument {
        medical_specialty: None,
        document_id: None,
        document_number: None,
        patient_id: None,
        lead_id: Some(lead_id),
        order_id: None,
        appointment_id: None,
        auto_name: &auto_name,
        original_filename: &file_name,
        art: kind.as_str(),
        category: Some(category),
        status: "active",
        visibility: "internal",
        is_medical: false,
        mime_type: &mime_type,
        klinik: None,
        ursprung: Some(ursprung),
        notes: register_extract.then_some(REGISTER_EXTRACT_NOTE),
        document_direction: Some("incoming"),
        document_variant: Some("original"),
        document_language: None,
        access_category: Some("internal"),
        document_date: Some(crate::app_time::today()),
        source_person: Some("payer"),
        source_institution: None,
        addressee_person: None,
        addressee_institution: Some("GMED"),
        financial_status: None,
        payment_due_date: None,
        payment_date: None,
        payment_method: None,
        generated_template_id: None,
        generated_bindings: None,
        generated_manual_text: None,
        version_root_document_id: None,
        replaces_document_id: None,
        version_number: 1,
        uploaded_by,
    };
    let (document_id, file_size, _, storage_key) =
        persist_document_file(state, &data, &input).await?;
    Ok(StoredFile {
        document_id,
        file_size,
        storage_key,
        mime_type,
        sha256,
    })
}

/// Registers a stored payer file in `lead_portal_uploads`, audited; 409
/// `duplicate_document` when the same file won meanwhile.
async fn register_payer_file(
    conn: &mut PgConnection,
    lead_id: Uuid,
    kind: UploadKind,
    writer: &Writer,
    file: &StoredFile,
) -> Result<(), Response> {
    if intake::is_duplicate_upload(conn, lead_id, kind, None, &file.sha256)
        .await
        .map_err(database)?
    {
        return Err(intake::duplicate_document());
    }
    sqlx::query(
        r#"INSERT INTO lead_portal_uploads
               (document_id, lead_id, uploaded_by, access_kind, consent_record_id, kind,
                payer_link_id, content_sha256)
           VALUES ($1, $2, $3, $4, NULL, $5, $6, $7)"#,
    )
    .bind(file.document_id)
    .bind(lead_id)
    .bind(writer.actor())
    .bind(writer.access_kind())
    .bind(kind.as_str())
    .bind(writer.link_id())
    .bind(&file.sha256)
    .execute(&mut *conn)
    .await
    .map_err(database)?;
    audit::write_in_transaction(
        conn,
        &writer.event(
            "payer_questionnaire_upload",
            "document",
            file.document_id,
            json!({
                "lead_id": lead_id,
                "kind": kind.as_str(),
                "mime_type": file.mime_type,
                "file_size": file.file_size,
            }),
        ),
    )
    .await
    .map_err(database)
}

/// The payer's own identity adopted into the declaration (D8). The payer's
/// source of funds is not copied: the sent statement is the payer's funds
/// itself (one source per person, owner decision 2026-10-23,
/// [`crate::routes::lead_funds`]).
fn adopted_declaration(current: &Declaration, answers: &Answers) -> Declaration {
    let mut next = current.clone();
    // A paying representative's identity is the representative's row, never
    // copied onto the declaration (owner decision 2026-10-19).
    if !current.is_representative() {
        adopt_identity(&mut next, answers);
    }
    next
}

/// The payer's identity, address, phone and relationship of
/// [`adopted_declaration`].
fn adopt_identity(next: &mut Declaration, answers: &Answers) {
    fn set(target: &mut Option<String>, value: &Option<String>) {
        if value.is_some() {
            target.clone_from(value);
        }
    }
    if next.is_organisation() {
        set(&mut next.organisation_name, &answers.organisation_name);
    } else {
        set(&mut next.first_name, &answers.first_name);
        set(&mut next.last_name, &answers.last_name);
        if answers.date_of_birth.is_some() {
            next.date_of_birth = answers.date_of_birth;
        }
        set(&mut next.place_of_birth, &answers.birth_place);
        if !answers.citizenships.is_empty() {
            next.citizenships.clone_from(&answers.citizenships);
        }
    }
    set(&mut next.address_supplement, &answers.address_supplement);
    set(&mut next.street, &answers.street);
    set(&mut next.zip, &answers.zip);
    set(&mut next.city, &answers.city);
    set(&mut next.country, &answers.country);
    set(&mut next.phone, &answers.phone);
    if let Some(kind) = &answers.relationship_kind {
        next.relationship_kind = Some(kind.clone());
        next.relationship = if kind == "other" {
            answers.relationship.clone()
        } else {
            None
        };
    }
}

/// The German label of a source of funds, as the wizard and the payer page
/// show it.
pub(crate) fn funds_source_label(source: &str) -> &str {
    match source {
        "employment" => "Gehalt / nichtselbständige Arbeit",
        "business_income" => "Einkünfte aus Unternehmen / selbständiger Tätigkeit",
        "savings" => "Ersparnisse",
        "asset_sale" => "Verkauf von Vermögenswerten",
        "inheritance_gift" => "Erbschaft / Schenkung",
        "business_revenue" => "Geschäftstätigkeit / Umsatz",
        "equity" => "Eigenkapital",
        "loan" => "Darlehen / Kredit",
        "insurance_benefit" => "Versicherungsleistung",
        "donation" => "Spende / Zuwendung",
        "other" => "Sonstiges",
        other => other,
    }
}

/// "Submit" (D8): everything answered and confirmed → the effective answers
/// are frozen into the statement, the payer's identity is adopted into the
/// declaration (with the order payer), the payer-key snapshots of the active
/// link and of the statement follow it. Returns the check level.
async fn submit_in_tx(
    conn: &mut PgConnection,
    context: &LeadContext,
    writer: &Writer,
    viewer: Viewer,
    lead_id: Uuid,
    declared_correct: bool,
) -> Result<u8, Response> {
    if context.submitted_at().is_some() {
        return Err(already_submitted());
    }
    // The answers are stored as they are typed, so the rule reads the
    // payer's countries of this submit.
    let check = lead_enhanced_check::payer_form_check(conn, lead_id)
        .await
        .map_err(database)?;
    let built = questionnaire(context, viewer, &check, crate::app_time::today());
    if !built.missing.is_empty() {
        return Err(coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "questionnaire_incomplete",
            "Please complete the questionnaire first",
            json!({ "missing": built.missing }),
        ));
    }
    if !declared_correct {
        return Err(coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "declaration_required",
            "Please confirm that your details are complete and correct",
            json!({}),
        ));
    }
    store_answers(conn, lead_id, &built.answers, writer.actor())
        .await
        .map_err(database)?;
    sqlx::query(
        r#"UPDATE lead_payer_statements
           SET declared_correct_at = now(), submitted_at = now(), adopted_at = now()
           WHERE lead_id = $1"#,
    )
    .bind(lead_id)
    .execute(&mut *conn)
    .await
    .map_err(database)?;
    if let Writer::Staff { user_id } = writer {
        // The answers are the payer's signed paper form as staff entered it:
        // marked as staff's, and a link still out would let somebody else
        // answer again — it ends (owner 2026-10-30).
        sqlx::query(
            "UPDATE lead_payer_statements SET source = $2, answered_by_user = $3 WHERE lead_id = $1",
        )
        .bind(lead_id)
        .bind(SOURCE_STAFF)
        .bind(user_id)
        .execute(&mut *conn)
        .await
        .map_err(database)?;
        revoke_active(conn, lead_id, "paper_answers", Some(*user_id))
            .await
            .map_err(database)?;
    }
    let adopted = adopted_declaration(&built.route, &built.answers);
    lead_payer::adopt_payer_identity(conn, lead_id, &adopted, writer.actor(), writer.link_id())
        .await
        .map_err(database)?;
    let payer_key = adopted.payer_key();
    sqlx::query(
        "UPDATE lead_payer_links SET payer_key = $2 WHERE lead_id = $1 AND revoked_at IS NULL",
    )
    .bind(lead_id)
    .bind(&payer_key)
    .execute(&mut *conn)
    .await
    .map_err(database)?;
    sqlx::query("UPDATE lead_payer_statements SET payer_key = $2 WHERE lead_id = $1")
        .bind(lead_id)
        .bind(payer_key)
        .execute(&mut *conn)
        .await
        .map_err(database)?;
    audit::write_in_transaction(
        conn,
        &writer.event(
            "payer_questionnaire_submitted",
            "lead",
            lead_id,
            json!({ "check_level": built.level, "check_reasons": built.reasons }),
        ),
    )
    .await
    .map_err(database)?;
    crate::risk::store::reassess(conn, lead_id, crate::risk::store::Cause::PayerLink, None)
        .await
        .map_err(database)?;
    Ok(built.level)
}

async fn notify_submitted(state: &AppState, lead_id: Uuid, level: u8) {
    intake::notify_lead_staff_with(
        state,
        lead_id,
        "lead_payer_submitted",
        "Payer sent the cost coverage details",
        &format!(
            "The payer's details are in the lead wizard under \"Angaben des Zahlers\" (check level {level})."
        ),
        Some(json!({ "level": level })),
    )
    .await;
}

fn declared_correct(body: &[u8]) -> bool {
    serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|value| value.get("declared_correct").and_then(Value::as_bool))
        .unwrap_or(false)
}

// ----------------------------------------------------------------------------
// Public handlers (the payer)
// ----------------------------------------------------------------------------

/// `GET /public/payer-link/code-status`: whether a code waits to be entered,
/// polled by the page while it offers to send one, so a code the CEO issued
/// by hand (fix-84) shows the field without a reload. Read only: no lock, no
/// `last_seen_at`, no audit, no event; the link's refusals as everywhere.
/// Answers what `GET /public/payer-link` already shows, nothing more.
async fn code_status(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin payer code status"),
    };
    let link = match resolve_link_with(&mut tx, &headers, false).await {
        Ok(link) => link,
        Err(refusal) => return refusal.into_response(),
    };
    if let Err(error) = tx.rollback().await {
        return intake::internal(error, "end payer code status");
    }
    let now = Utc::now();
    let code_pending =
        link.code_hash.is_some() && link.code_expires_at.is_some_and(|until| until > now);
    Json(json!({
        "code_pending": code_pending,
        "code_sent_at": link.code_sent_at,
    }))
    .into_response()
}

/// `GET /public/payer-link` (3.1): what the opened link shows before the code.
async fn open_link(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin payer link"),
    };
    let link = match resolve_link(&mut tx, &headers).await {
        Ok(link) => link,
        Err(refusal) => return refusal.into_response(),
    };
    let now = Utc::now();
    let session_valid = check_session(&link, &headers, now).is_ok();
    if let Err(error) = sqlx::query(
        r#"UPDATE lead_payer_links
           SET opened_at = COALESCE(opened_at, $2), last_seen_at = $2,
               session_expires_at = CASE WHEN $3 THEN $4 ELSE session_expires_at END
           WHERE id = $1"#,
    )
    .bind(link.id)
    .bind(now)
    .bind(session_valid)
    .bind(now + Duration::minutes(SESSION_IDLE_MINUTES))
    .execute(&mut *tx)
    .await
    {
        return intake::internal(error, "open payer link");
    }
    let context = match load_context(&mut tx, link.lead_id).await {
        Ok(Some(context)) => context,
        Ok(None) => return Refusal::LinkRevoked.into_response(),
        Err(error) => return intake::internal(error, "load payer link lead"),
    };
    // The payer's signature package (phase 3b): sent or signed, for the
    // address this link confirmed; no titles, ids or request data.
    let signature_package = match crate::routes::lead_payer_package::payer_view(
        &mut tx,
        link.lead_id,
        context
            .statement
            .as_ref()
            .and_then(|statement| statement.confirmed_email.as_deref()),
    )
    .await
    {
        Ok(value) => value,
        Err(error) => return intake::internal(error, "load payer signature package"),
    };
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer link");
    }
    if link.opened_at.is_none() {
        publish(&state, None, link.lead_id, Some("payer")).await;
    }
    let state_name = if context.submitted_at().is_some() {
        "submitted"
    } else if session_valid {
        "active"
    } else {
        "code_required"
    };
    let payer_type = context
        .declaration
        .as_ref()
        .and_then(|declaration| declaration.payer_type.clone())
        .unwrap_or_else(|| lead_payer::PAYER_TYPE_PERSON.to_string());
    // A code that can still be entered: mailed, neither used nor used up by
    // wrong tries, and within its time. `code_sent_at` alone also names the
    // code of an earlier visit (QA 2026-11-10: the page said "we have sent a
    // code" for one that no longer worked, and no new one went out).
    let code_pending =
        link.code_hash.is_some() && link.code_expires_at.is_some_and(|until| until > now);
    Json(json!({
        "state": state_name,
        "patient_name": context.patient_name,
        "payer_type": payer_type,
        "email_masked": mask_email(&link.email),
        "language": link.language,
        "expires_at": link.expires_at,
        "code_sent_at": link.code_sent_at,
        "code_pending": code_pending,
        "session_valid": session_valid,
        "signature_package": signature_package,
    }))
    .into_response()
}

fn mail_unavailable(code: &str) -> Response {
    crate::mail::coded(
        StatusCode::SERVICE_UNAVAILABLE,
        code,
        "Mail connection unavailable",
    )
}

/// The language of the payer page sent with "send the code" (`language`),
/// when it is one the page offers; `None` without a body, without the key or
/// for anything else — the e-mail then follows the link's language.
fn page_language(body: &[u8]) -> Option<String> {
    let value: Value = serde_json::from_slice(body).ok()?;
    let language = value.get("language")?.as_str()?.trim();
    LANGUAGES.contains(&language).then(|| language.to_string())
}

/// `POST /public/payer-link/code` (3.2): mails a new six-digit code to the
/// link's address, in the language the payer reads the page in (`language`
/// of the body; else the link's). At most one a minute and five an hour.
async fn send_code(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    let mailer = match current_mailer(&state).await {
        Ok(mailer) => mailer,
        Err(code) => return mail_unavailable(code),
    };
    let Some(console_url) = mailer.console_url().map(str::to_string) else {
        return error_response(&MailError::NotConfigured);
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin payer code"),
    };
    let link = match resolve_link(&mut tx, &headers).await {
        Ok(link) => link,
        Err(refusal) => return refusal.into_response(),
    };
    let already_submitted: bool = match sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM lead_payer_statements WHERE lead_id = $1 AND submitted_at IS NOT NULL)",
    )
    .bind(link.lead_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => return intake::internal(error, "check submitted payer statement"),
    };
    if already_submitted {
        return coded(
            StatusCode::CONFLICT,
            "statement_already_submitted",
            "The payer statement has already been submitted",
            json!({}),
        );
    }
    let now = Utc::now().trunc_subsecs(6);
    let rate_limited = |wait: i64| {
        coded(
            StatusCode::TOO_MANY_REQUESTS,
            "code_rate_limited",
            "Please wait before asking for another code",
            json!({ "retry_after_seconds": wait.max(1) }),
        )
    };
    if let Some(sent_at) = link.code_sent_at {
        let wait = CODE_RESEND_SECONDS - (now - sent_at).num_seconds();
        if wait > 0 {
            return rate_limited(wait);
        }
    }
    let recent: Vec<DateTime<Utc>> = match sqlx::query_scalar(
        r#"SELECT created_at FROM lead_payer_link_emails
           WHERE link_id = $1 AND kind = 'code' AND status = 'sent' AND created_at > $2
           ORDER BY created_at"#,
    )
    .bind(link.id)
    .bind(now - Duration::hours(1))
    .fetch_all(&mut *tx)
    .await
    {
        Ok(recent) => recent,
        Err(error) => return intake::internal(error, "count payer codes"),
    };
    if recent.len() >= CODES_PER_HOUR {
        let oldest = recent.first().copied().unwrap_or(now);
        return rate_limited((oldest + Duration::hours(1) - now).num_seconds());
    }
    let code = new_code();
    if let Err(error) = sqlx::query(
        r#"UPDATE lead_payer_links
           SET code_hash = $2, code_sent_at = $3, code_expires_at = $4, code_attempts = 0,
               code_delivery_channel = 'email'
           WHERE id = $1"#,
    )
    .bind(link.id)
    .bind(code_hash(link.id, &code))
    .bind(now)
    .bind(now + Duration::minutes(CODE_VALID_MINUTES))
    .execute(&mut *tx)
    .await
    {
        return intake::internal(error, "store payer code");
    }
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer code");
    }

    let agency = crate::mail::agency_identity(&state.db).await;
    let logo_url = templates::logo_url(&console_url);
    // The payer switched the page to another language than the link was sent
    // in (QA 2026-11-10: a German code e-mail for a Russian page): the code
    // follows the page. The e-mail log names the language it was mailed in.
    let language = MailLanguage::from_code(Some(
        page_language(&body)
            .as_deref()
            .unwrap_or(link.language.as_str()),
    ));
    let link = Link {
        language: language.code().to_string(),
        ..link
    };
    let rendered = templates::payer_code(&PayerCodeEmail {
        language,
        code: &code,
        agency: &agency,
        logo_url: Some(&logo_url),
    });
    let outgoing = OutgoingEmail {
        to: link.email.clone(),
        subject: rendered.subject,
        text: rendered.text,
        html: rendered.html,
        idempotency_key: format!(
            "payer-code:{}:{}",
            link.id,
            now.to_rfc3339_opts(SecondsFormat::Micros, true)
        ),
    };
    let result = mailer.send(&outgoing).await;
    let ip_hash = client_ip(&headers).and_then(|ip| state.audit_sender.hash_ip_from_str(&ip));
    let logged = async {
        let mut tx = state.db.begin().await?;
        log_email(&mut tx, &link, "code", &result, None).await?;
        if result.is_err() {
            // An undelivered code does not hold back the next one.
            sqlx::query(
                r#"UPDATE lead_payer_links
                   SET code_hash = NULL, code_sent_at = NULL, code_expires_at = NULL
                   WHERE id = $1 AND code_sent_at = $2"#,
            )
            .bind(link.id)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        }
        let writer = Writer::Link {
            link_id: link.id,
            ip_hash,
        };
        let context = match &result {
            Ok(_) => json!({}),
            Err(error) => json!({ "error_code": error.code() }),
        };
        audit::write_in_transaction(
            &mut tx,
            &writer.event(
                if result.is_ok() {
                    "payer_link_code_sent"
                } else {
                    "payer_link_code_failed"
                },
                "lead",
                link.lead_id,
                context,
            ),
        )
        .await?;
        tx.commit().await
    }
    .await;
    if let Err(error) = logged {
        // The code may be on its way; the log row is what failed.
        tracing::error!(%error, lead_id = %link.lead_id, "log payer code e-mail");
    }
    publish(&state, None, link.lead_id, Some("payer")).await;
    match result {
        Ok(_) => (
            StatusCode::ACCEPTED,
            Json(json!({ "sent_at": now, "resend_after_seconds": CODE_RESEND_SECONDS })),
        )
            .into_response(),
        Err(error) => error_response(&error),
    }
}

/// Logs an e-mail of a link (metadata only).
async fn log_email(
    conn: &mut PgConnection,
    link: &Link,
    kind: &str,
    result: &Result<crate::mail::SentEmail, MailError>,
    sent_by: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let (status, message_id, error_code) = match result {
        Ok(sent) => ("sent", Some(sent.message_id.clone()), None),
        Err(error) => ("failed", None, Some(error.code())),
    };
    sqlx::query(
        r#"INSERT INTO lead_payer_link_emails
               (lead_id, link_id, kind, recipient, language, status, provider_message_id,
                error_code, sent_by)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)"#,
    )
    .bind(link.lead_id)
    .bind(link.id)
    .bind(kind)
    .bind(&link.email)
    .bind(&link.language)
    .bind(status)
    .bind(message_id)
    .bind(error_code)
    .bind(sent_by)
    .execute(&mut *conn)
    .await
    .map(|_| ())
}

/// 422 `code_expired`: no valid code. `reason` says why — `too_many_attempts`
/// when wrong tries used the code up, `expired` otherwise (none was sent, its
/// time passed, or it was used).
fn code_expired(too_many_attempts: bool) -> Response {
    let (reason, message) = if too_many_attempts {
        (
            "too_many_attempts",
            "Too many wrong tries; please ask for a new code",
        )
    } else {
        ("expired", "Please ask for a new code")
    };
    coded(
        StatusCode::UNPROCESSABLE_ENTITY,
        "code_expired",
        message,
        json!({ "reason": reason }),
    )
}

/// `POST /public/payer-link/verify` (3.3): checks the code; a right one
/// yields the session (a new one replaces the old), a wrong one counts.
async fn verify_code(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    let code = serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|value| {
            value
                .get("code")
                .and_then(Value::as_str)
                .map(|code| code.trim().to_string())
        })
        .filter(|code| !code.is_empty());
    let Some(code) = code else {
        return invalid_field("code", "The code is missing");
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin payer verify"),
    };
    let link = match resolve_link(&mut tx, &headers).await {
        Ok(link) => link,
        Err(refusal) => return refusal.into_response(),
    };
    let already_submitted: bool = match sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM lead_payer_statements WHERE lead_id = $1 AND submitted_at IS NOT NULL)",
    )
    .bind(link.lead_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(value) => value,
        Err(error) => return intake::internal(error, "check submitted payer statement"),
    };
    if already_submitted {
        return coded(
            StatusCode::CONFLICT,
            "statement_already_submitted",
            "The payer statement has already been submitted",
            json!({}),
        );
    }
    let now = Utc::now();
    let Some(expected) = link
        .code_hash
        .as_deref()
        .filter(|_| link.code_expires_at.is_some_and(|until| until > now))
    else {
        // A code used up by wrong tries keeps its count until the next code
        // (QA 2026-10-06: the page says why, not "expired").
        let used_up = link.code_hash.is_none() && link.code_attempts >= CODE_ATTEMPTS;
        return code_expired(used_up);
    };
    let writer = Writer::Link {
        link_id: link.id,
        ip_hash: client_ip(&headers).and_then(|ip| state.audit_sender.hash_ip_from_str(&ip)),
    };
    let right = code.len() == 6
        && code.bytes().all(|byte| byte.is_ascii_digit())
        && same_hash(&code_hash(link.id, &code), expected);
    if !right {
        let attempts = link.code_attempts + 1;
        let failed = link.failed_attempts + 1;
        let lock = failed >= LOCK_AFTER_FAILED;
        let void = lock || attempts >= CODE_ATTEMPTS;
        let counted = async {
            sqlx::query(
                r#"UPDATE lead_payer_links
                   SET code_attempts = $2, failed_attempts = $3,
                       code_hash = CASE WHEN $4 THEN NULL ELSE code_hash END,
                       code_expires_at = CASE WHEN $4 THEN NULL ELSE code_expires_at END,
                       locked_at = CASE WHEN $5 THEN $6 ELSE locked_at END,
                       session_hash = CASE WHEN $5 THEN NULL ELSE session_hash END,
                       session_expires_at = CASE WHEN $5 THEN NULL ELSE session_expires_at END
                   WHERE id = $1"#,
            )
            .bind(link.id)
            .bind(attempts)
            .bind(failed)
            .bind(void)
            .bind(lock)
            .bind(now)
            .execute(&mut *tx)
            .await?;
            if lock {
                audit::write_in_transaction(
                    &mut tx,
                    &writer.event(
                        "payer_link_locked",
                        "lead",
                        link.lead_id,
                        json!({ "failed_attempts": failed }),
                    ),
                )
                .await?;
            }
            tx.commit().await
        }
        .await;
        if let Err(error) = counted {
            return intake::internal(error, "count wrong payer code");
        }
        if lock {
            publish(&state, None, link.lead_id, Some("payer")).await;
            return Refusal::LinkLocked.into_response();
        }
        if void {
            return code_expired(true);
        }
        return coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "code_invalid",
            "The code is not correct",
            json!({ "attempts_left": CODE_ATTEMPTS - attempts }),
        );
    }
    let session = new_secret();
    let session_expires_at = now + Duration::minutes(SESSION_IDLE_MINUTES);
    let verified = async {
        sqlx::query(
            r#"UPDATE lead_payer_links
               SET code_hash = NULL, code_expires_at = NULL, code_attempts = 0,
                   session_hash = $2, session_expires_at = $3,
                   verified_at = COALESCE(verified_at, $4), last_seen_at = $4
               WHERE id = $1"#,
        )
        .bind(link.id)
        .bind(hash_token(&session))
        .bind(session_expires_at)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        // Only a code actually delivered by e-mail proves control of the
        // payer's inbox (CAB-09). A phone/manual fallback code opens the
        // session without falsely marking `confirmed_email` / `email_confirmed_at`.
        let email_verified = link.code_delivery_channel == "email";
        let confirmed_email: Option<&str> = email_verified.then_some(link.email.as_str());
        let email_confirmed_at: Option<DateTime<Utc>> = email_verified.then_some(now);
        sqlx::query(
            r#"INSERT INTO lead_payer_statements
                   (lead_id, source, link_id, payer_key, confirmed_email, email_confirmed_at)
               VALUES ($1, 'link', $2, $3, $4, $5)
               ON CONFLICT (lead_id) DO UPDATE SET
                   source = 'link',
                   link_id = EXCLUDED.link_id,
                   payer_key = EXCLUDED.payer_key,
                   email_confirmed_at = CASE
                       WHEN EXCLUDED.confirmed_email IS NULL THEN lead_payer_statements.email_confirmed_at
                       WHEN lead_payer_statements.confirmed_email
                                IS DISTINCT FROM EXCLUDED.confirmed_email
                            OR lead_payer_statements.email_confirmed_at IS NULL
                           THEN EXCLUDED.email_confirmed_at
                       ELSE lead_payer_statements.email_confirmed_at
                   END,
                   confirmed_email = COALESCE(EXCLUDED.confirmed_email, lead_payer_statements.confirmed_email)"#,
        )
        .bind(link.lead_id)
        .bind(link.id)
        .bind(&link.payer_key)
        .bind(confirmed_email)
        .bind(email_confirmed_at)
        .execute(&mut *tx)
        .await?;
        audit::write_in_transaction(
            &mut tx,
            &writer.event(
                "payer_link_verified",
                "lead",
                link.lead_id,
                json!({
                    "first": link.verified_at.is_none(),
                    "delivery_channel": link.code_delivery_channel,
                }),
            ),
        )
        .await?;
        tx.commit().await
    }
    .await;
    if let Err(error) = verified {
        return intake::internal(error, "verify payer code");
    }
    publish(&state, None, link.lead_id, Some("payer")).await;
    match questionnaire_json(&state, link.lead_id, Viewer::Payer).await {
        Ok(questionnaire) => crate::routes::lead_portal_account::with_no_store(
            Json(json!({
                "session": session,
                "session_expires_at": session_expires_at,
                "questionnaire": questionnaire,
            }))
            .into_response(),
        ),
        Err(error) => intake::internal(error, "load payer questionnaire"),
    }
}

/// `GET /public/payer-link/questionnaire`.
async fn get_questionnaire(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (tx, link) = match payer_session(&state, &headers).await {
        Ok(found) => found,
        Err(response) => return response,
    };
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer session");
    }
    crate::routes::lead_portal_account::with_no_store(
        questionnaire_response(&state, link.lead_id, Viewer::Payer, StatusCode::OK).await,
    )
}

fn link_writer(state: &AppState, link: &Link, headers: &HeaderMap) -> Writer {
    Writer::Link {
        link_id: link.id,
        ip_hash: client_ip(headers).and_then(|ip| state.audit_sender.hash_ip_from_str(&ip)),
    }
}

/// `POST /public/payer-link/consent`.
async fn give_consent(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    let (mut tx, link) = match payer_session(&state, &headers).await {
        Ok(found) => found,
        Err(response) => return response,
    };
    let context = match load_context(&mut tx, link.lead_id).await {
        Ok(Some(context)) => context,
        Ok(None) => return Refusal::LinkRevoked.into_response(),
        Err(error) => return intake::internal(error, "load payer link lead"),
    };
    if context.statement.is_none() {
        let email_verified = link.code_delivery_channel == "email";
        let confirmed_email: Option<&str> = email_verified.then_some(link.email.as_str());
        let email_confirmed_at: Option<DateTime<Utc>> = email_verified.then_some(Utc::now());
        if let Err(error) = sqlx::query(
            r#"INSERT INTO lead_payer_statements
                   (lead_id, source, link_id, payer_key, confirmed_email, email_confirmed_at)
               VALUES ($1, 'link', $2, $3, $4, $5)
               ON CONFLICT (lead_id) DO NOTHING"#,
        )
        .bind(link.lead_id)
        .bind(link.id)
        .bind(&link.payer_key)
        .bind(confirmed_email)
        .bind(email_confirmed_at)
        .execute(&mut *tx)
        .await
        {
            return intake::internal(error, "create payer statement");
        }
    }
    let writer = link_writer(&state, &link, &headers);
    let ip = client_ip(&headers);
    // The payer read the notice in its own link: the payer is informed
    // (Art. 14 DSGVO; owner decision 2026-11-13), also when the link was
    // handed over without the e-mailed invitation. Recorded once, with the
    // time and the link as its source (no staff member), and only while the
    // declaration still names the link's payer. The manual tick stays for
    // paper and phone. In a savepoint with the consent: a refused consent
    // records nothing (`refuse` commits the session renewal).
    let mut savepoint = match sqlx::Connection::begin(&mut *tx).await {
        Ok(savepoint) => savepoint,
        Err(error) => return intake::internal(error, "begin payer consent"),
    };
    let informed = match record_informed_by_link(&mut savepoint, &context, &link).await {
        Ok(informed) => informed,
        Err(error) => return intake::internal(error, "record payer informed"),
    };
    if let Err(response) = record_consent(
        &mut savepoint,
        &context,
        &writer,
        link.lead_id,
        &body,
        ip.as_deref(),
        Some(&link.language),
        Some(informed),
    )
    .await
    {
        if let Err(error) = savepoint.rollback().await {
            return intake::internal(error, "roll back payer consent");
        }
        return refuse(tx, response).await;
    }
    if let Err(error) = savepoint.commit().await {
        return intake::internal(error, "release payer consent");
    }
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer consent");
    }
    publish(&state, None, link.lead_id, Some("payer")).await;
    questionnaire_response(&state, link.lead_id, Viewer::Payer, StatusCode::OK).await
}

/// Records the link's payer as informed (see [`give_consent`]): only a third
/// party the declaration still names, and only the first time. A request
/// that is already sent records nothing (the consent refuses it anyway).
async fn record_informed_by_link(
    conn: &mut PgConnection,
    context: &LeadContext,
    link: &Link,
) -> Result<bool, sqlx::Error> {
    if context.submitted_at().is_some() {
        return Ok(false);
    }
    let names_link_payer = context.declaration.as_ref().is_some_and(|declaration| {
        declaration.is_third_party()
            && lead_payer::same_payer_key(&link.payer_key, &declaration.payer_key())
    });
    if !names_link_payer {
        return Ok(false);
    }
    let done = sqlx::query(
        r#"UPDATE lead_payer_declarations
           SET payer_informed_at = now(), payer_informed_by = NULL,
               payer_informed_via = $2, updated_at = now()
           WHERE lead_id = $1 AND payer_informed_at IS NULL"#,
    )
    .bind(link.lead_id)
    .bind(lead_payer::INFORMED_VIA_LINK)
    .execute(&mut *conn)
    .await?;
    Ok(done.rows_affected() > 0)
}

/// `POST /public/payer-link/questionnaire`: autosave of the changed keys.
async fn patch_questionnaire(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (mut tx, link) = match payer_session(&state, &headers).await {
        Ok(found) => found,
        Err(response) => return response,
    };
    let context = match load_context(&mut tx, link.lead_id).await {
        Ok(Some(context)) => context,
        Ok(None) => return Refusal::LinkRevoked.into_response(),
        Err(error) => return intake::internal(error, "load payer link lead"),
    };
    let writer = link_writer(&state, &link, &headers);
    // The answers in a savepoint: a refusal (or a database error) rolls back
    // what was written so far; only the session renewal is committed.
    let mut savepoint = match sqlx::Connection::begin(&mut *tx).await {
        Ok(savepoint) => savepoint,
        Err(error) => return intake::internal(error, "begin payer answers"),
    };
    let changed = match save_patch(
        &mut savepoint,
        &context,
        &writer,
        link.lead_id,
        &body,
        crate::app_time::today(),
    )
    .await
    {
        Ok(changed) => changed,
        Err(response) => {
            if let Err(error) = savepoint.rollback().await {
                return intake::internal(error, "roll back payer answers");
            }
            return refuse(tx, response).await;
        }
    };
    if let Err(error) = savepoint.commit().await {
        return intake::internal(error, "release payer answers");
    }
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer answers");
    }
    if changed {
        publish(&state, None, link.lead_id, Some("payer")).await;
    }
    questionnaire_response(&state, link.lead_id, Viewer::Payer, StatusCode::OK).await
}

async fn upload_identity_document(
    State(state): State<AppState>,
    headers: HeaderMap,
    multipart: Multipart,
) -> Response {
    link_upload(state, headers, multipart, UploadKind::PayerIdentity, false).await
}

/// `POST /public/payer-link/register-extract`: an organisation payer uploads
/// its Handelsregisterauszug instead of the representative's ID (owner
/// decision 2026-11-10). A person payer is refused.
async fn upload_register_extract(
    State(state): State<AppState>,
    headers: HeaderMap,
    multipart: Multipart,
) -> Response {
    link_upload(state, headers, multipart, UploadKind::PayerIdentity, true).await
}

async fn upload_funds_proof(
    State(state): State<AppState>,
    headers: HeaderMap,
    multipart: Multipart,
) -> Response {
    link_upload(
        state,
        headers,
        multipart,
        UploadKind::PayerFundsProof,
        false,
    )
    .await
}

/// `POST /public/payer-link/identity-document` and `…/funds-proof`: checked
/// under the session before the file is read, stored, and registered after
/// the same checks again (the stored file goes when they fail meanwhile).
async fn link_upload(
    state: AppState,
    headers: HeaderMap,
    mut multipart: Multipart,
    kind: UploadKind,
    register_extract: bool,
) -> Response {
    let (mut tx, link) = match payer_session(&state, &headers).await {
        Ok(found) => found,
        Err(response) => return response,
    };
    let context = match load_context(&mut tx, link.lead_id).await {
        Ok(Some(context)) => context,
        Ok(None) => return Refusal::LinkRevoked.into_response(),
        Err(error) => return intake::internal(error, "load payer link lead"),
    };
    if let Some(response) = upload_refusal(&context) {
        return refuse(tx, response).await;
    }
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer session");
    }
    // Only the payer's name is read here, which the check level does not touch.
    let built = questionnaire(
        &context,
        Viewer::Payer,
        &EnhancedCheck::default(),
        crate::app_time::today(),
    );
    if register_extract && !built.organisation {
        return coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "register_extract_organisation_only",
            "Only an organisation uploads a register extract",
            json!({}),
        );
    }
    let payer_name = built
        .answers
        .display_name(built.organisation)
        .unwrap_or_else(|| "payer".to_string());
    let file = match store_payer_file(
        &state,
        link.lead_id,
        kind,
        &payer_name,
        link.sent_by,
        "payer_link",
        register_extract,
        &mut multipart,
    )
    .await
    {
        Ok(file) => file,
        Err(response) => return response,
    };
    let registered = async {
        let mut tx = state
            .db
            .begin()
            .await
            .map_err(|error| intake::internal(error, "begin payer upload"))?;
        let current = resolve_link(&mut tx, &headers)
            .await
            .map_err(Refusal::into_response)?;
        check_session(&current, &headers, Utc::now()).map_err(Refusal::into_response)?;
        let context = load_context(&mut tx, current.lead_id)
            .await
            .map_err(database)?
            .ok_or_else(|| Refusal::LinkRevoked.into_response())?;
        if let Some(response) = upload_refusal(&context) {
            return Err(response);
        }
        let writer = link_writer(&state, &current, &headers);
        register_payer_file(&mut tx, current.lead_id, kind, &writer, &file).await?;
        tx.commit().await.map_err(database)
    }
    .await;
    if let Err(response) = registered {
        intake::discard_stored_document(&state, file.document_id, &file.storage_key).await;
        return response;
    }
    publish(&state, None, link.lead_id, Some("payer")).await;
    questionnaire_response(&state, link.lead_id, Viewer::Payer, StatusCode::CREATED).await
}

/// `POST /public/payer-link/documents/{document_id}/identity-recognition`:
/// the machine readable zone of an identity copy the payer uploaded through
/// this link, as a proposal for the payer's own form. The file is read on
/// this server and nothing is stored; the payer confirms or corrects the
/// values. Recorded without any value of the document. An organisation's
/// register extract is no identity document: it is not read (404).
async fn recognize_upload(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(document_id): Path<Uuid>,
) -> Response {
    let (mut tx, link) = match payer_session(&state, &headers).await {
        Ok(found) => found,
        Err(response) => return response,
    };
    // Reject OCR recognition after submission (CAB-09) and cap total
    // OCR calls per payer link to bound CPU/OCR abuse.
    let submitted: bool = match sqlx::query_scalar(
        "SELECT submitted_at IS NOT NULL FROM lead_payer_statements WHERE lead_id = $1",
    )
    .bind(link.lead_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(v)) => v,
        Ok(None) => false,
        Err(error) => return intake::internal(error, "check payer submission state"),
    };
    if submitted {
        return refuse(
            tx,
            coded(
                StatusCode::CONFLICT,
                "payer_submitted",
                "The questionnaire has already been submitted",
                json!({}),
            ),
        )
        .await;
    }
    const MAX_RECOGNITIONS_PER_LINK: i64 = 10;
    let recognition_count: i64 = match sqlx::query_scalar(
        r#"SELECT count(*) FROM audit_log
           WHERE action = 'identity_document_recognized'
             AND context->>'link_id' = $1"#,
    )
    .bind(link.id.to_string())
    .fetch_one(&mut *tx)
    .await
    {
        Ok(count) => count,
        Err(error) => return intake::internal(error, "count payer recognitions"),
    };
    if recognition_count >= MAX_RECOGNITIONS_PER_LINK {
        return refuse(
            tx,
            coded(
                StatusCode::TOO_MANY_REQUESTS,
                "recognition_rate_limited",
                "Recognition limit reached for this link; please enter the details manually",
                json!({}),
            ),
        )
        .await;
    }
    let upload = match sqlx::query(
        r#"SELECT d.storage_key, d.mime_type
           FROM lead_portal_uploads u
           JOIN documents d ON d.id = u.document_id
           WHERE u.document_id = $1
             AND u.lead_id = $2
             AND u.access_kind = 'payer'
             AND u.kind = 'payer_identity'
             AND COALESCE(d.notes, '') NOT LIKE 'Handelsregisterauszug%'
             AND u.withdrawn_at IS NULL
             AND d.file_deleted_at IS NULL"#,
    )
    .bind(document_id)
    .bind(link.lead_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(found) => found,
        Err(error) => return intake::internal(error, "load payer upload"),
    };
    let writer = link_writer(&state, &link, &headers);
    // The session renewal is kept; the reading itself holds no transaction.
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer session");
    }
    let storage_key = upload.as_ref().and_then(|row| {
        row.try_get::<Option<String>, _>("storage_key")
            .ok()
            .flatten()
    });
    let Some(storage_key) = storage_key else {
        return coded(
            StatusCode::NOT_FOUND,
            "not_found",
            "Document not found",
            json!({}),
        );
    };
    let mime_type = upload
        .as_ref()
        .and_then(|row| row.try_get::<Option<String>, _>("mime_type").ok().flatten());
    let data = match crate::routes::documents::read_document_storage_bytes(
        document_id,
        &storage_key,
        mime_type.as_deref(),
        None,
        None,
    )
    .await
    {
        Ok(data) => data,
        Err(_) => {
            return coded(
                StatusCode::NOT_FOUND,
                "not_found",
                "Document not found",
                json!({}),
            );
        }
    };
    let found = match crate::services::identity_recognition::recognize(
        &data,
        crate::app_time::today(),
    )
    .await
    {
        Ok(found) => found,
        Err(reason) => {
            tracing::warn!(document_id = %document_id, ?reason, "payer identity recognition failed");
            return super::identity_recognition::recognition_error_response(reason);
        }
    };
    let event = writer.event(
        "identity_document_recognized",
        "document",
        document_id,
        json!({
            "lead_id": link.lead_id,
            "outcome": super::identity_recognition::recognition_status(found.as_ref()),
        }),
    );
    let recorded = async {
        let mut conn = state.db.acquire().await?;
        audit::write_in_transaction(&mut conn, &event).await
    }
    .await;
    if let Err(error) = recorded {
        return intake::internal(error, "record payer identity recognition");
    }
    (
        [
            (axum::http::header::CACHE_CONTROL, "private, no-store"),
            (axum::http::header::PRAGMA, "no-cache"),
            (axum::http::header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        Json(super::identity_recognition::recognition_json(
            found.as_ref(),
        )),
    )
        .into_response()
}

/// `DELETE /public/payer-link/documents/{document_id}`: a file of the payer's
/// link that staff have not taken over, before the submit.
async fn withdraw_upload(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(document_id): Path<Uuid>,
) -> Response {
    let (mut tx, link) = match payer_session(&state, &headers).await {
        Ok(found) => found,
        Err(response) => return response,
    };
    match payer_submitted_at(&mut tx, link.lead_id).await {
        Ok(None) => {}
        Ok(Some(_)) => return refuse(tx, already_submitted()).await,
        Err(error) => return intake::internal(error, "load payer statement"),
    }
    let upload = match sqlx::query(
        r#"SELECT u.reviewed_at, u.kind, d.storage_key, d.patient_id, d.lead_id, d.signed_at,
                  EXISTS(SELECT 1 FROM document_shares s WHERE s.document_id = d.id) AS shared,
                  EXISTS(SELECT 1 FROM document_review_events r WHERE r.document_id = d.id)
                      AS in_review
           FROM lead_portal_uploads u
           JOIN documents d ON d.id = u.document_id
           WHERE u.document_id = $1
             AND u.lead_id = $2
             AND u.access_kind = 'payer'
             AND u.kind IN ('payer_identity', 'payer_funds_proof')
             AND u.withdrawn_at IS NULL
             AND d.file_deleted_at IS NULL
           FOR UPDATE OF u, d"#,
    )
    .bind(document_id)
    .bind(link.lead_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return refuse(
                tx,
                coded(
                    StatusCode::NOT_FOUND,
                    "not_found",
                    "Document not found",
                    json!({}),
                ),
            )
            .await;
        }
        Err(error) => return intake::internal(error, "lock payer upload"),
    };
    let in_use = intake::upload_taken_over(&upload)
        || upload
            .try_get::<Option<Uuid>, _>("patient_id")
            .ok()
            .flatten()
            .is_some()
        || upload.try_get::<Option<Uuid>, _>("lead_id").ok().flatten() != Some(link.lead_id)
        || upload.try_get::<bool, _>("shared").unwrap_or(true)
        || upload.try_get::<bool, _>("in_review").unwrap_or(true);
    if in_use {
        return refuse(
            tx,
            coded(
                StatusCode::CONFLICT,
                "upload_reviewed",
                "GMED has already taken over this document; ask GMED to remove it",
                json!({}),
            ),
        )
        .await;
    }
    let storage_key: Option<String> = upload.try_get("storage_key").ok().flatten();
    let kind: String = upload.try_get("kind").unwrap_or_default();
    let staged =
        match crate::routes::documents::stage_document_file_delete(storage_key.as_deref()).await {
            Ok(staged) => staged,
            Err(response) => return response,
        };
    let writer = link_writer(&state, &link, &headers);
    let result = async {
        sqlx::query(
            r#"UPDATE documents
               SET status = 'archived',
                   visibility = 'internal',
                   storage_key = NULL,
                   file_deleted_at = now(),
                   file_deleted_by = NULL,
                   file_delete_reason = 'Removed by the payer through the payer link before review'
               WHERE id = $1"#,
        )
        .bind(document_id)
        .execute(&mut *tx)
        .await?;
        // What was derived from the file goes with it, translations made as
        // documents of their own included (same procedure as a deleted file).
        let derived = crate::routes::documents::purge_document_derived_content_in_tx(
            &mut tx,
            &[document_id],
            None,
        )
        .await?;
        sqlx::query("UPDATE lead_portal_uploads SET withdrawn_at = now() WHERE document_id = $1")
            .bind(document_id)
            .execute(&mut *tx)
            .await?;
        audit::write_in_transaction(
            &mut tx,
            &writer.event(
                "payer_questionnaire_withdraw_upload",
                "document",
                document_id,
                json!({
                    "lead_id": link.lead_id,
                    "kind": kind,
                    "file_removed_from_disk": staged.is_some(),
                    "derived_content_removed": derived,
                }),
            ),
        )
        .await?;
        tx.commit().await?;
        Ok::<_, sqlx::Error>(derived)
    }
    .await;
    let derived = match result {
        Ok(derived) => derived,
        Err(error) => {
            if let Some(staged) = staged.as_ref() {
                crate::routes::documents::rollback_staged_document_delete(staged).await;
            }
            return intake::internal(error, "withdraw payer upload");
        }
    };
    if let Some(staged) = staged.as_ref() {
        crate::routes::documents::finalize_staged_document_delete(staged).await;
    }
    for storage_key in &derived.translated_document_files {
        crate::routes::documents::remove_document_blob(storage_key).await;
    }
    publish(&state, None, link.lead_id, Some("payer")).await;
    questionnaire_response(&state, link.lead_id, Viewer::Payer, StatusCode::OK).await
}

/// `POST /public/payer-link/submit`.
async fn submit(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    let (mut tx, link) = match payer_session(&state, &headers).await {
        Ok(found) => found,
        Err(response) => return response,
    };
    let context = match load_context(&mut tx, link.lead_id).await {
        Ok(Some(context)) => context,
        Ok(None) => return Refusal::LinkRevoked.into_response(),
        Err(error) => return intake::internal(error, "load payer link lead"),
    };
    let writer = link_writer(&state, &link, &headers);
    // The submit in a savepoint: a refusal (or a database error) rolls back
    // what was written so far; only the session renewal is committed.
    let mut savepoint = match sqlx::Connection::begin(&mut *tx).await {
        Ok(savepoint) => savepoint,
        Err(error) => return intake::internal(error, "begin payer submit"),
    };
    let level = match submit_in_tx(
        &mut savepoint,
        &context,
        &writer,
        Viewer::Payer,
        link.lead_id,
        declared_correct(&body),
    )
    .await
    {
        Ok(level) => level,
        Err(response) => {
            if let Err(error) = savepoint.rollback().await {
                return intake::internal(error, "roll back payer submit");
            }
            return refuse(tx, response).await;
        }
    };
    if let Err(error) = savepoint.commit().await {
        return intake::internal(error, "release payer submit");
    }
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer submit");
    }
    notify_submitted(&state, link.lead_id, level).await;
    publish(&state, None, link.lead_id, Some("payer")).await;
    questionnaire_response(&state, link.lead_id, Viewer::Payer, StatusCode::OK).await
}

// ----------------------------------------------------------------------------
// The paying parent's section of the lead cabinet (5.2)
// ----------------------------------------------------------------------------

/// The lead's context when `user_id` is the paying parent with a cabinet
/// login (`payment_route_by = guardian`); `None` otherwise (404).
fn parent_context(context: LeadContext, user_id: Uuid) -> Option<LeadContext> {
    let route_by = intake::payment_route_by(
        context.declaration.as_ref(),
        &context.loaded.representation,
        Some(user_id),
    );
    (context.open && route_by == PaymentRouteBy::Guardian).then_some(context)
}

/// `GET /me/lead-requests/{lead_id}/payer-questionnaire`.
async fn cabinet_get(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
) -> Response {
    if let Err(response) = intake::require_cabinet_editor(&auth) {
        return response;
    }
    // Only a request the login still reaches: a parent's access ends with
    // the 18th birthday as it does for every other read of the cabinet.
    match intake::my_lead_access(&state, lead_id, auth.user_id).await {
        Ok(Some(_)) => {}
        Ok(None) => return intake::not_found(),
        Err(error) => return intake::internal(error, "resolve request"),
    }
    let found = async {
        let mut conn = state.db.acquire().await?;
        Ok::<_, sqlx::Error>(
            load_context(&mut conn, lead_id)
                .await?
                .and_then(|context| parent_context(context, auth.user_id))
                .is_some(),
        )
    }
    .await;
    match found {
        Ok(true) => {
            questionnaire_response(
                &state,
                lead_id,
                Viewer::Parent(auth.user_id),
                StatusCode::OK,
            )
            .await
        }
        Ok(false) => intake::not_found(),
        Err(error) => intake::internal(error, "load payer questionnaire"),
    }
}

/// Locks the caller's lead and returns its context while the caller is the
/// paying parent.
async fn lock_parent(
    tx: &mut Transaction<'static, Postgres>,
    lead_id: Uuid,
    user_id: Uuid,
) -> Result<LeadContext, Response> {
    match intake::lock_my_lead(tx, lead_id, user_id).await {
        Ok(Some(_)) => {}
        Ok(None) => return Err(intake::not_found()),
        Err(error) => return Err(intake::internal(error, "lock request")),
    }
    let context = load_context(tx, lead_id)
        .await
        .map_err(|error| intake::internal(error, "load payer questionnaire"))?
        .ok_or_else(intake::not_found)?;
    parent_context(context, user_id).ok_or_else(intake::not_found)
}

/// `POST /me/lead-requests/{lead_id}/payer-questionnaire`.
async fn cabinet_patch(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    body: Bytes,
) -> Response {
    if let Err(response) = intake::require_cabinet_editor(&auth) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin"),
    };
    let context = match lock_parent(&mut tx, lead_id, auth.user_id).await {
        Ok(context) => context,
        Err(response) => return response,
    };
    let writer = Writer::Parent {
        user_id: auth.user_id,
    };
    let changed = match save_patch(
        &mut tx,
        &context,
        &writer,
        lead_id,
        &body,
        crate::app_time::today(),
    )
    .await
    {
        Ok(changed) => changed,
        Err(response) => return response,
    };
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer answers");
    }
    if changed {
        publish(&state, Some(auth.user_id), lead_id, Some("guardian")).await;
    }
    questionnaire_response(
        &state,
        lead_id,
        Viewer::Parent(auth.user_id),
        StatusCode::OK,
    )
    .await
}

/// `POST /me/lead-requests/{lead_id}/payer-questionnaire/consent`: the
/// paying parent acknowledges the payer's privacy notice once more (owner
/// default 8.12); the confirmed address is the declaration's, else the
/// login's.
async fn cabinet_consent(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if let Err(response) = intake::require_patient(&auth) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin"),
    };
    let context = match lock_parent(&mut tx, lead_id, auth.user_id).await {
        Ok(context) => context,
        Err(response) => return response,
    };
    let declaration = context.declaration.clone().unwrap_or_default();
    let login_email: Option<String> =
        match sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
            .bind(auth.user_id)
            .fetch_optional(&mut *tx)
            .await
        {
            Ok(email) => email,
            Err(error) => return intake::internal(error, "load login e-mail"),
        };
    let confirmed_email = declaration
        .email
        .clone()
        .filter(|email| is_plausible_email(email))
        .or(login_email);
    if let Err(error) = sqlx::query(
        r#"INSERT INTO lead_payer_statements
               (lead_id, source, payer_key, confirmed_email, email_confirmed_at, answered_by_user)
           VALUES ($1, 'cabinet', $2, $3, now(), $4)
           ON CONFLICT (lead_id) DO UPDATE SET
               source = 'cabinet',
               payer_key = EXCLUDED.payer_key,
               confirmed_email = COALESCE(lead_payer_statements.confirmed_email,
                                          EXCLUDED.confirmed_email),
               email_confirmed_at = COALESCE(lead_payer_statements.email_confirmed_at,
                                             EXCLUDED.email_confirmed_at)"#,
    )
    .bind(lead_id)
    .bind(declaration.payer_key())
    .bind(confirmed_email)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    {
        return intake::internal(error, "create payer statement");
    }
    // The paying parent read the payer's notice: the payer is informed
    // (Art. 13/14 DSGVO), recorded once like the link's invitation does —
    // by the parent's login. Rolled back with the consent if that fails.
    let informed = match sqlx::query(
        r#"UPDATE lead_payer_declarations
           SET payer_informed_at = now(), payer_informed_by = $2, updated_at = now()
           WHERE lead_id = $1 AND payer_informed_at IS NULL"#,
    )
    .bind(lead_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    {
        Ok(done) => done.rows_affected() > 0,
        Err(error) => return intake::internal(error, "record payer informed"),
    };
    let writer = Writer::Parent {
        user_id: auth.user_id,
    };
    let ip = client_ip(&headers);
    if let Err(response) = record_consent(
        &mut tx,
        &context,
        &writer,
        lead_id,
        &body,
        ip.as_deref(),
        None,
        Some(informed),
    )
    .await
    {
        return response;
    }
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer consent");
    }
    publish(&state, Some(auth.user_id), lead_id, Some("guardian")).await;
    questionnaire_response(
        &state,
        lead_id,
        Viewer::Parent(auth.user_id),
        StatusCode::OK,
    )
    .await
}

/// `POST /me/lead-requests/{lead_id}/payer-questionnaire/funds-proof`: the
/// paying parent's proof of funds. Withdrawn through the cabinet's DELETE.
async fn cabinet_funds_proof(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    mut multipart: Multipart,
) -> Response {
    if let Err(response) = intake::require_cabinet_editor(&auth) {
        return response;
    }
    let checked = async {
        let mut conn = state.db.acquire().await.map_err(database)?;
        let context = load_context(&mut conn, lead_id)
            .await
            .map_err(database)?
            .and_then(|context| parent_context(context, auth.user_id))
            .ok_or_else(intake::not_found)?;
        if let Some(response) = upload_refusal(&context) {
            return Err(response);
        }
        Ok(context)
    }
    .await;
    let context = match checked {
        Ok(context) => context,
        Err(response) => return response,
    };
    // Only the parent's name is read here, which the check level does not touch.
    let built = questionnaire(
        &context,
        Viewer::Parent(auth.user_id),
        &EnhancedCheck::default(),
        crate::app_time::today(),
    );
    let payer_name = built
        .answers
        .display_name(false)
        .unwrap_or_else(|| "payer".to_string());
    let kind = UploadKind::PayerFundsProof;
    let file = match store_payer_file(
        &state,
        lead_id,
        kind,
        &payer_name,
        auth.user_id,
        "lead_portal",
        false,
        &mut multipart,
    )
    .await
    {
        Ok(file) => file,
        Err(response) => return response,
    };
    let registered = async {
        let mut tx = state.db.begin().await.map_err(database)?;
        let context = lock_parent(&mut tx, lead_id, auth.user_id).await?;
        if let Some(response) = upload_refusal(&context) {
            return Err(response);
        }
        let writer = Writer::Parent {
            user_id: auth.user_id,
        };
        register_payer_file(&mut tx, lead_id, kind, &writer, &file).await?;
        tx.commit().await.map_err(database)
    }
    .await;
    if let Err(response) = registered {
        intake::discard_stored_document(&state, file.document_id, &file.storage_key).await;
        return response;
    }
    publish(&state, Some(auth.user_id), lead_id, Some("guardian")).await;
    questionnaire_response(
        &state,
        lead_id,
        Viewer::Parent(auth.user_id),
        StatusCode::CREATED,
    )
    .await
}

/// `POST /me/lead-requests/{lead_id}/payer-questionnaire/submit`.
async fn cabinet_submit(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    body: Bytes,
) -> Response {
    if let Err(response) = intake::require_patient(&auth) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin"),
    };
    let context = match lock_parent(&mut tx, lead_id, auth.user_id).await {
        Ok(context) => context,
        Err(response) => return response,
    };
    let writer = Writer::Parent {
        user_id: auth.user_id,
    };
    let level = match submit_in_tx(
        &mut tx,
        &context,
        &writer,
        Viewer::Parent(auth.user_id),
        lead_id,
        declared_correct(&body),
    )
    .await
    {
        Ok(level) => level,
        Err(response) => return response,
    };
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer submit");
    }
    notify_submitted(&state, lead_id, level).await;
    publish(&state, Some(auth.user_id), lead_id, Some("guardian")).await;
    questionnaire_response(
        &state,
        lead_id,
        Viewer::Parent(auth.user_id),
        StatusCode::OK,
    )
    .await
}

// ----------------------------------------------------------------------------
// Staff
// ----------------------------------------------------------------------------

async fn mail_available(state: &AppState) -> bool {
    current_mailer(state)
        .await
        .is_ok_and(|mailer| mailer.capability().available && mailer.console_url().is_some())
}

/// The newest invitation and code e-mail of a link with what the mail provider
/// reported about their delivery (owner request 2026-10-24), for the wizard's
/// payer panel. Metadata only: no address, no content.
async fn link_emails(conn: &mut PgConnection, link_id: Uuid) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT DISTINCT ON (kind) kind, status, error_code, created_at,
                  delivery_status, delivery_updated_at
           FROM lead_payer_link_emails
           WHERE link_id = $1
           ORDER BY kind, created_at DESC"#,
    )
    .bind(link_id)
    .fetch_all(&mut *conn)
    .await?;
    let mut emails: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "kind": row.try_get::<String, _>("kind").ok(),
                "status": row.try_get::<String, _>("status").ok(),
                "error_code": row.try_get::<Option<String>, _>("error_code").ok().flatten(),
                "sent_at": row.try_get::<DateTime<Utc>, _>("created_at").ok(),
                "delivery_status": row.try_get::<Option<String>, _>("delivery_status").ok().flatten(),
                "delivery_updated_at": row
                    .try_get::<Option<DateTime<Utc>>, _>("delivery_updated_at")
                    .ok()
                    .flatten(),
            })
        })
        .collect();
    // The invitation first, then the code.
    emails.sort_by_key(|email| email["kind"] != json!("invitation"));
    Ok(emails)
}

/// The newest link of a lead (revoked or not), who sent it and how its last
/// invitation went.
async fn newest_link(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<(Link, Option<String>, Option<String>)>, sqlx::Error> {
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT {LINK_COLUMNS}, u.name AS sent_by_name,
                  (SELECT e.status FROM lead_payer_link_emails e
                   WHERE e.link_id = k.id AND e.kind = 'invitation'
                   ORDER BY e.created_at DESC LIMIT 1) AS last_email_status
           FROM lead_payer_links k
           LEFT JOIN users u ON u.id = k.sent_by
           WHERE k.lead_id = $1
           ORDER BY k.created_at DESC, k.id DESC
           LIMIT 1"#
    )))
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(None);
    };
    Ok(Some((
        Link::from_row(&row)?,
        row.try_get::<Option<String>, _>("sent_by_name")
            .ok()
            .flatten(),
        row.try_get::<Option<String>, _>("last_email_status")
            .ok()
            .flatten(),
    )))
}

/// `GET /leads/{id}/payer-link` (4.2).
async fn staff_payload(state: &AppState, auth: &AuthUser, lead_id: Uuid) -> Response {
    let loaded = async {
        let mut conn = state.db.acquire().await?;
        let Some(context) = load_context(&mut conn, lead_id).await? else {
            return Ok(None);
        };
        let link = newest_link(&mut conn, lead_id).await?;
        let emails = match &link {
            Some((link, _, _)) => link_emails(&mut conn, link.id).await?,
            None => Vec::new(),
        };
        let manual = match &link {
            Some((link, _, _)) => manual_codes(&mut conn, link.id).await?,
            None => Vec::new(),
        };
        // Whether the CEO could issue a code now: the checks of the payer's
        // own calls (the declaration still names this payer and address).
        let usable = match &link {
            Some((link, _, _)) if link.revoked_at.is_none() && !context.converted => {
                match check_usable(&mut conn, link, context.open).await {
                    Ok(()) => true,
                    Err(Refusal::Database(error)) => return Err(error),
                    Err(_) => false,
                }
            }
            _ => false,
        };
        let check = lead_enhanced_check::payer_form_check(&mut conn, lead_id).await?;
        // The stored assessment only (the send itself reassesses in the gate).
        let risk = crate::risk::store::load(&mut conn, lead_id).await?;
        let previous = previous_questionnaires(&mut conn, lead_id).await?;
        Ok::<_, sqlx::Error>(Some((
            context, link, emails, check, risk, previous, manual, usable,
        )))
    }
    .await;
    let (context, link, emails, check, risk, previous, manual, usable) = match loaded {
        Ok(Some(found)) => found,
        Ok(None) => return intake::err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(error) => return intake::internal(error, "load payer link"),
    };
    let mail_available = mail_available(state).await;
    let blocked_reason = context.blocked_reason();
    // The risk gate holds the link (QA 2026-10-10: the panel still said "can be
    // sent now" at level 3): `rejected`, or `review` until a decision or block D.
    let risk_hold = risk
        .as_ref()
        .filter(|assessment| assessment.holds_payer_link())
        .map(|assessment| {
            if assessment.status == crate::risk::store::STATUS_REJECTED {
                "rejected"
            } else {
                "review"
            }
        });
    let now = Utc::now();
    let link_json = link.map(|(link, sent_by_name, last_email_status)| {
        let status = link.status(context.statement.as_ref(), now);
        let prepared = status == "sent" && last_email_status.as_deref() != Some("sent");
        let sent_at = emails
            .iter()
            .find(|email| email["kind"] == "invitation" && email["status"] == "sent")
            .and_then(|email| email.get("sent_at"))
            .cloned();
        json!({
            "id": link.id,
            "status": if prepared { "prepared" } else { status },
            "email": link.email,
            "language": link.language,
            "sent_at": sent_at,
            "created_at": link.created_at,
            "sent_by_name": sent_by_name,
            "expires_at": link.expires_at,
            "opened_at": link.opened_at,
            "verified_at": link.verified_at,
            "revoked_at": link.revoked_at,
            "revoked_reason": link.revoked_reason,
            "last_email_status": last_email_status,
            // The newest invitation and code with their delivery.
            "emails": emails,
            // The codes the CEO issued by hand, newest first (2026-11-16).
            "manual_codes": manual,
            "can_issue_manual_code": auth.role == Role::Ceo && usable && status != "submitted",
        })
    });
    let questionnaire_value = context.statement.as_ref().map(|_| {
        questionnaire(&context, Viewer::Staff, &check, crate::app_time::today()).to_staff_json()
    });
    Json(json!({
        "mode": context.mode().map(Mode::as_str),
        "can_send": blocked_reason.is_none() && mail_available && auth.can(Capability::LeadsEdit),
        "can_prepare": blocked_reason.is_none() && state.mail_config.console_url.is_some() && auth.can(Capability::LeadsEdit),
        "blocked_reason": blocked_reason,
        "risk_hold": risk_hold,
        "mail_available": mail_available,
        "link": link_json,
        "questionnaire": questionnaire_value,
        // The sent statements of previous payers, newest first (map item 95).
        "previous_questionnaires": previous,
    }))
    .into_response()
}

async fn staff_get(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
) -> Response {
    if !lead_payer::may_view(&auth) {
        return intake::err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    staff_payload(&state, &auth, lead_id).await
}

/// Locks the lead row for a staff write; `None` for an unknown lead.
async fn lock_lead(conn: &mut PgConnection, lead_id: Uuid) -> Result<bool, sqlx::Error> {
    Ok(
        sqlx::query_scalar::<_, Uuid>("SELECT id FROM leads WHERE id = $1 FOR UPDATE")
            .bind(lead_id)
            .fetch_optional(&mut *conn)
            .await?
            .is_some(),
    )
}

// ----------------------------------------------------------------------------
// Staff enter the payer's paper answers (owner 2026-10-30)
// ----------------------------------------------------------------------------
//
// The paper path of a third-party payer (re-check V-A7) ends with the signed
// paper Selbstauskunft. Owner rule 2026-10-29: everything the payer does on
// the link, staff can do from the wizard — so staff transcribe that paper
// form into the very questionnaire the link fills (`/leads/{id}/payer-
// questionnaire…`): the same answers, validation and "missing" list, the
// privacy notice recorded as given on paper, the copies, and "send". The
// sent answers carry `source = 'staff'` («внёс сотрудник»), are audited with
// `access_kind = staff`, `recorded_how = paper`, and count everywhere a sent
// questionnaire counts: risk blocks C/D, the GwG sheets, the payer package.
// No risk decision is needed to record them (it is what the decision reads);
// only the signatures wait for it.

/// Why staff may not enter the paper answers now; `None` when they may.
fn paper_refusal(context: &LeadContext) -> Option<Response> {
    let conflict =
        |code: &str, message: &str| Some(coded(StatusCode::CONFLICT, code, message, json!({})));
    if context.converted {
        return conflict("lead_converted", "The lead is converted");
    }
    if !context.open {
        return conflict("lead_deleted", "The lead is deleted");
    }
    // A paying parent answers in the own cabinet or on the representative's
    // sheet; only a third party of its own has a payer questionnaire here.
    if context.mode() != Some(Mode::Link) || context.paying_parent().is_some() {
        return conflict("no_third_party", "No third party pays");
    }
    None
}

/// Locks the lead and loads its context for a staff write of the paper answers.
async fn lock_paper_context(
    tx: &mut Transaction<'static, Postgres>,
    lead_id: Uuid,
) -> Result<LeadContext, Response> {
    match lock_lead(tx, lead_id).await {
        Ok(true) => {}
        Ok(false) => return Err(intake::err(StatusCode::NOT_FOUND, "Lead not found")),
        Err(error) => return Err(intake::internal(error, "lock lead")),
    }
    let context = load_context(tx, lead_id)
        .await
        .map_err(|error| intake::internal(error, "load payer questionnaire"))?
        .ok_or_else(|| intake::err(StatusCode::NOT_FOUND, "Lead not found"))?;
    match paper_refusal(&context) {
        Some(response) => Err(response),
        None => Ok(context),
    }
}

/// The statement row staff write into: created as staff's when the payer
/// never opened a link; a draft the payer began stays one row (last writer
/// wins, as for the payment route).
async fn ensure_staff_statement(
    conn: &mut PgConnection,
    context: &LeadContext,
    lead_id: Uuid,
    user_id: Uuid,
) -> Result<(), Response> {
    if context.statement.is_some() {
        return Ok(());
    }
    let payer_key = context
        .declaration
        .as_ref()
        .map(Declaration::payer_key)
        .unwrap_or(Value::Null);
    sqlx::query(
        r#"INSERT INTO lead_payer_statements (lead_id, source, payer_key, answered_by_user)
           VALUES ($1, $2, $3, $4)
           ON CONFLICT (lead_id) DO NOTHING"#,
    )
    .bind(lead_id)
    .bind(SOURCE_STAFF)
    .bind(payer_key)
    .bind(user_id)
    .execute(&mut *conn)
    .await
    .map(|_| ())
    .map_err(database)
}

/// `GET /leads/{id}/payer-questionnaire`: the payer's questionnaire as staff
/// enter it from paper (the payer link's shape, plus staff's fields).
async fn paper_get(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
) -> Response {
    if !lead_payer::may_view(&auth) {
        return intake::err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let refusal = async {
        let mut conn = state.db.acquire().await?;
        Ok::<_, sqlx::Error>(
            load_context(&mut conn, lead_id)
                .await?
                .map(|context| paper_refusal(&context)),
        )
    }
    .await;
    match refusal {
        Ok(None) => intake::err(StatusCode::NOT_FOUND, "Lead not found"),
        Ok(Some(Some(response))) => response,
        Ok(Some(None)) => {
            questionnaire_response(&state, lead_id, Viewer::Staff, StatusCode::OK).await
        }
        Err(error) => intake::internal(error, "load payer questionnaire"),
    }
}

/// `POST /leads/{id}/payer-questionnaire/consent`: the payer acknowledged the
/// privacy notice on the paper form (staff record it; the first time is kept).
async fn paper_consent(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    body: Bytes,
) -> Response {
    if let Err(response) = auth.require_capability(Capability::LeadsEdit) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin"),
    };
    let context = match lock_paper_context(&mut tx, lead_id).await {
        Ok(context) => context,
        Err(response) => return response,
    };
    if let Err(response) = ensure_staff_statement(&mut tx, &context, lead_id, auth.user_id).await {
        return response;
    }
    // The payer read the notice on the paper form: the payer is informed
    // (Art. 14 DSGVO), recorded once by the staff member, as the cabinet's
    // acknowledgement does (DEV QA 2026-10-30: «Кто платит» stayed
    // incomplete until the checkbox was ticked by hand).
    let informed = match sqlx::query(
        r#"UPDATE lead_payer_declarations
           SET payer_informed_at = now(), payer_informed_by = $2, updated_at = now()
           WHERE lead_id = $1 AND payer_informed_at IS NULL"#,
    )
    .bind(lead_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    {
        Ok(done) => done.rows_affected() > 0,
        Err(error) => return intake::internal(error, "record payer informed"),
    };
    let writer = Writer::Staff {
        user_id: auth.user_id,
    };
    if let Err(response) = record_consent(
        &mut tx,
        &context,
        &writer,
        lead_id,
        &body,
        None,
        Some("de"),
        Some(informed),
    )
    .await
    {
        return response;
    }
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer consent");
    }
    publish(&state, Some(auth.user_id), lead_id, Some("staff")).await;
    questionnaire_response(&state, lead_id, Viewer::Staff, StatusCode::OK).await
}

/// `POST /leads/{id}/payer-questionnaire`: staff's autosave of the paper
/// answers (the link's keys and validation, section 8 included).
async fn paper_patch(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    body: Bytes,
) -> Response {
    if let Err(response) = auth.require_capability(Capability::LeadsEdit) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin"),
    };
    let mut context = match lock_paper_context(&mut tx, lead_id).await {
        Ok(context) => context,
        Err(response) => return response,
    };
    if context.statement.is_none() {
        if let Err(response) =
            ensure_staff_statement(&mut tx, &context, lead_id, auth.user_id).await
        {
            return response;
        }
        context.statement = match load_statement(&mut tx, lead_id).await {
            Ok(statement) => statement,
            Err(error) => return database(error),
        };
    }
    let writer = Writer::Staff {
        user_id: auth.user_id,
    };
    let changed = match save_patch(
        &mut tx,
        &context,
        &writer,
        lead_id,
        &body,
        crate::app_time::today(),
    )
    .await
    {
        Ok(changed) => changed,
        Err(response) => return response,
    };
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer answers");
    }
    if changed {
        publish(&state, Some(auth.user_id), lead_id, Some("staff")).await;
    }
    questionnaire_response(&state, lead_id, Viewer::Staff, StatusCode::OK).await
}

/// `PUT /leads/{id}/payer-questionnaire/identity-document-data`
/// (`leads.edit`): staff enter the data of the third-party payer's identity
/// document from the copy the payer uploaded. Since 2026-11-21 (owner) the
/// payer's own link asks for the copy only, so staff write these six answers
/// also after the payer sent the questionnaire; every other answer stays
/// frozen. `id_document_unreadable` of the shared staff form is ignored.
async fn paper_identity_data(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    body: Bytes,
) -> Response {
    if let Err(response) = auth.require_capability(Capability::LeadsEdit) {
        return response;
    }
    let mut patch: Map<String, Value> = match serde_json::from_slice::<Value>(&body) {
        Ok(Value::Object(map)) => map,
        _ => return invalid_field("body", "A JSON object is expected"),
    };
    patch.remove("id_document_unreadable");
    if let Some(key) = patch
        .keys()
        .find(|key| !crate::risk::cabinet::ID_DATA_KEYS.contains(&key.as_str()))
    {
        return invalid_field(key, "Only the identity document's data are accepted here");
    }
    let today = crate::app_time::today();
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin"),
    };
    let context = match lock_paper_context(&mut tx, lead_id).await {
        Ok(context) => context,
        Err(response) => return response,
    };
    // Only the payer's (or staff's paper) statement takes the data: staff
    // never start one here.
    let Some(statement) = context.statement.as_ref() else {
        return coded(
            StatusCode::CONFLICT,
            "payer_statement_missing",
            "The payer has not answered yet",
            json!({}),
        );
    };
    let organisation = context
        .declaration
        .as_ref()
        .is_some_and(Declaration::is_organisation);
    // An expired document is stored, as the patient's (qa-fix-117): the
    // readiness and the payer's GwG sheet say it does not identify.
    let next = match apply_answers_patch_with(&statement.answers, &patch, organisation, today, true)
    {
        Ok(next) => next,
        Err(error) => return error.into_response(),
    };
    let changed: Vec<&'static str> = crate::risk::cabinet::ID_DATA_KEYS
        .iter()
        .copied()
        .filter(|key| statement.answers.value(key) != next.value(key))
        .collect();
    if !changed.is_empty() {
        let writer = Writer::Staff {
            user_id: auth.user_id,
        };
        let stored = async {
            // These six columns only: who answered the statement stays as it
            // was (a payer's statement never becomes staff's).
            sqlx::query(
                r#"UPDATE lead_payer_statements SET
                       id_document_type = $2, id_document_number = $3,
                       id_issuing_authority = $4, id_issuing_country = $5,
                       id_issued_on = $6, id_valid_until = $7, updated_at = now()
                   WHERE lead_id = $1"#,
            )
            .bind(lead_id)
            .bind(&next.id_document_type)
            .bind(&next.id_document_number)
            .bind(&next.id_issuing_authority)
            .bind(&next.id_issuing_country)
            .bind(next.id_issued_on)
            .bind(next.id_valid_until)
            .execute(&mut *tx)
            .await?;
            audit::write_in_transaction(
                &mut tx,
                &writer.event(
                    "payer_identity_document_data_updated",
                    "lead",
                    lead_id,
                    json!({ "fields": changed }),
                ),
            )
            .await?;
            crate::risk::store::reassess(
                &mut tx,
                lead_id,
                crate::risk::store::Cause::Staff,
                Some(auth.user_id),
            )
            .await
        }
        .await;
        if let Err(error) = stored {
            return database(error);
        }
    }
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer identity data");
    }
    if !changed.is_empty() {
        publish(&state, Some(auth.user_id), lead_id, Some("staff")).await;
    }
    questionnaire_response(&state, lead_id, Viewer::Staff, StatusCode::OK).await
}

async fn paper_identity_document(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    multipart: Multipart,
) -> Response {
    paper_upload(state, auth, lead_id, multipart, UploadKind::PayerIdentity).await
}

async fn paper_funds_proof(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    multipart: Multipart,
) -> Response {
    paper_upload(state, auth, lead_id, multipart, UploadKind::PayerFundsProof).await
}

/// `POST /leads/{id}/payer-questionnaire/identity-document` and
/// `…/funds-proof`: the copy the payer handed over, uploaded by staff
/// (`access_kind = staff`).
async fn paper_upload(
    state: AppState,
    auth: AuthUser,
    lead_id: Uuid,
    mut multipart: Multipart,
    kind: UploadKind,
) -> Response {
    if let Err(response) = auth.require_capability(Capability::LeadsEdit) {
        return response;
    }
    let context = match async {
        let mut conn = state.db.acquire().await.map_err(database)?;
        let context = load_context(&mut conn, lead_id)
            .await
            .map_err(database)?
            .ok_or_else(|| intake::err(StatusCode::NOT_FOUND, "Lead not found"))?;
        if let Some(response) = paper_refusal(&context).or_else(|| staff_upload_refusal(&context)) {
            return Err(response);
        }
        Ok(context)
    }
    .await
    {
        Ok(context) => context,
        Err(response) => return response,
    };
    let built = questionnaire(
        &context,
        Viewer::Staff,
        &EnhancedCheck::default(),
        crate::app_time::today(),
    );
    let payer_name = built
        .answers
        .display_name(built.organisation)
        .unwrap_or_else(|| "payer".to_string());
    let file = match store_payer_file(
        &state,
        lead_id,
        kind,
        &payer_name,
        auth.user_id,
        "staff_paper_path",
        false,
        &mut multipart,
    )
    .await
    {
        Ok(file) => file,
        Err(response) => return response,
    };
    let writer = Writer::Staff {
        user_id: auth.user_id,
    };
    let registered = async {
        let mut tx = state
            .db
            .begin()
            .await
            .map_err(|error| intake::internal(error, "begin payer upload"))?;
        let context = lock_paper_context(&mut tx, lead_id).await?;
        if let Some(response) = staff_upload_refusal(&context) {
            return Err(response);
        }
        ensure_staff_statement(&mut tx, &context, lead_id, auth.user_id).await?;
        register_payer_file(&mut tx, lead_id, kind, &writer, &file).await?;
        tx.commit().await.map_err(database)
    }
    .await;
    if let Err(response) = registered {
        intake::discard_stored_document(&state, file.document_id, &file.storage_key).await;
        return response;
    }
    publish(&state, Some(auth.user_id), lead_id, Some("staff")).await;
    questionnaire_response(&state, lead_id, Viewer::Staff, StatusCode::CREATED).await
}

/// `POST /leads/{id}/payer-questionnaire/submit`: staff confirm that the
/// entered answers are the payer's signed paper Selbstauskunft
/// (`declared_correct`). The statement is sent as staff's, an active link is
/// revoked (`paper_answers`) and the risk is reassessed.
async fn paper_submit(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    body: Bytes,
) -> Response {
    if let Err(response) = auth.require_capability(Capability::LeadsEdit) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin"),
    };
    let context = match lock_paper_context(&mut tx, lead_id).await {
        Ok(context) => context,
        Err(response) => return response,
    };
    let writer = Writer::Staff {
        user_id: auth.user_id,
    };
    if let Err(response) = submit_in_tx(
        &mut tx,
        &context,
        &writer,
        Viewer::Staff,
        lead_id,
        declared_correct(&body),
    )
    .await
    {
        return response;
    }
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer submit");
    }
    publish(&state, Some(auth.user_id), lead_id, Some("staff")).await;
    questionnaire_response(&state, lead_id, Viewer::Staff, StatusCode::OK).await
}

/// `POST /leads/{id}/payer-questionnaire/reopen`: staff open the sent answers
/// again to correct them (the answers stay, the confirmation goes), like the
/// link's "reopen".
async fn paper_reopen(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
) -> Response {
    if let Err(response) = auth.require_capability(Capability::LeadsEdit) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin"),
    };
    let context = match lock_paper_context(&mut tx, lead_id).await {
        Ok(context) => context,
        Err(response) => return response,
    };
    if context.submitted_at().is_none() {
        return questionnaire_response(&state, lead_id, Viewer::Staff, StatusCode::OK).await;
    }
    let result = async {
        sqlx::query(
            r#"UPDATE lead_payer_statements
               SET submitted_at = NULL, declared_correct_at = NULL
               WHERE lead_id = $1"#,
        )
        .bind(lead_id)
        .execute(&mut *tx)
        .await?;
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "payer_questionnaire_reopened",
                Some(auth.user_id),
                "lead",
                Some(lead_id),
                json!({ "access_kind": "staff" }),
            ),
        )
        .await?;
        crate::risk::store::reassess(
            &mut tx,
            lead_id,
            crate::risk::store::Cause::Staff,
            Some(auth.user_id),
        )
        .await?;
        tx.commit().await
    }
    .await;
    if let Err(error) = result {
        return intake::internal(error, "reopen payer statement");
    }
    publish(&state, Some(auth.user_id), lead_id, Some("staff")).await;
    questionnaire_response(&state, lead_id, Viewer::Staff, StatusCode::OK).await
}

/// `POST /leads/{id}/payer-link`: prepare a manual link or send an invitation.
/// A prepared token can be mailed without rotation; failed delivery leaves it
/// available for manual sharing. Legacy direct sends still revoke on failure.
/// A sent invitation records that
/// the payer was informed (Art. 14 notice) unless that is recorded already.
async fn staff_send(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    body: Bytes,
) -> Response {
    if let Err(response) = auth.require_capability(Capability::LeadsEdit) {
        return response;
    }
    // Defense-in-depth sanctions gate alongside router middleware (CAB-01).
    match crate::sanctions::gate::evaluate(
        &state,
        crate::sanctions::gate::Scope::lead(lead_id),
        crate::sanctions::gate::GateAction::OrderContractWork,
    )
    .await
    {
        Ok(Some(block)) => return block.response(),
        Ok(None) => {}
        Err(error) => return intake::internal(error, "evaluate sanctions gate for payer link"),
    }
    let body: Value = if body.iter().all(u8::is_ascii_whitespace) {
        json!({})
    } else {
        match serde_json::from_slice(&body) {
            Ok(value) => value,
            Err(_) => return invalid_field("body", "A JSON object is expected"),
        }
    };
    let language = match body.get("language") {
        None | Some(Value::Null) => None,
        Some(Value::String(language)) if LANGUAGES.contains(&language.trim()) => {
            Some(language.trim().to_string())
        }
        Some(_) => return invalid_field("language", "Not one of the languages"),
    };
    let manual = match body.get("delivery").and_then(Value::as_str) {
        None | Some("email") => false,
        Some("manual") => true,
        Some(_) => return invalid_field("delivery", "Unknown delivery method"),
    };
    let existing_token = match body.get("token") {
        None | Some(Value::Null) => None,
        Some(Value::String(token)) if is_secret(token) && !manual => Some(token.clone()),
        Some(_) => return invalid_field("token", "Invalid prepared link"),
    };
    let reuse = existing_token.is_some();
    let reopen = body.get("reopen").and_then(Value::as_bool).unwrap_or(false);
    if reuse && reopen {
        return invalid_field("reopen", "Prepare a new link to reopen the questionnaire");
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin payer link"),
    };
    match lock_lead(&mut tx, lead_id).await {
        Ok(true) => {}
        Ok(false) => return intake::err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(error) => return intake::internal(error, "lock lead"),
    }
    let context = match load_context(&mut tx, lead_id).await {
        Ok(Some(context)) => context,
        Ok(None) => return intake::err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(error) => return intake::internal(error, "load payer link"),
    };
    if let Some(reason) = context.blocked_reason() {
        return coded(
            StatusCode::CONFLICT,
            reason,
            "The payer link cannot be sent now",
            json!({}),
        );
    }
    let Some(declaration) = context.third_party().cloned() else {
        return coded(
            StatusCode::CONFLICT,
            "no_third_party",
            "No third party pays",
            json!({}),
        );
    };
    if context.submitted_at().is_some() && !reopen {
        return coded(
            StatusCode::CONFLICT,
            "payer_already_submitted",
            "The payer has sent the answers; reopen them to send the link again",
            json!({}),
        );
    }
    // Preparing a shareable link does not send mail. Email remains a separate
    // action; its failure must not invalidate a link already copied by staff.
    let mailer = if manual {
        None
    } else {
        match current_mailer(&state).await {
            Ok(mailer) => Some(mailer),
            Err(code) => return mail_unavailable(code),
        }
    };
    let Some(console_url) = state
        .mail_config
        .console_url
        .as_deref()
        .map(|url| url.trim_end_matches('/').to_string())
    else {
        return error_response(&MailError::NotConfigured);
    };
    if context.submitted_at().is_some() {
        // Reopened for corrections: the answers stay, the confirmation goes.
        if let Err(error) = sqlx::query(
            r#"UPDATE lead_payer_statements
               SET submitted_at = NULL, declared_correct_at = NULL
               WHERE lead_id = $1"#,
        )
        .bind(lead_id)
        .execute(&mut *tx)
        .await
        {
            return intake::internal(error, "reopen payer statement");
        }
        // The reopen commits here, before the e-mail goes out: its audit row
        // commits with it, whatever the mail later does.
        if let Err(error) = audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "payer_questionnaire_reopened",
                Some(auth.user_id),
                "lead",
                Some(lead_id),
                json!({}),
            ),
        )
        .await
        {
            return intake::internal(error, "audit payer statement reopen");
        }
        if let Err(error) = crate::risk::store::reassess(
            &mut tx,
            lead_id,
            crate::risk::store::Cause::Staff,
            Some(auth.user_id),
        )
        .await
        {
            return intake::internal(error, "reassess risk after payer statement reopen");
        }
    }
    if !reuse
        && let Err(error) = revoke_active(&mut tx, lead_id, "resent", Some(auth.user_id)).await
    {
        return intake::internal(error, "revoke payer link");
    }
    let language = language
        .or_else(|| {
            context
                .statement
                .as_ref()
                .and_then(|statement| statement.answers.language.clone())
                // A Ukrainian answer of before counts as none (QA T9-15).
                .filter(|language| LANGUAGES.contains(&language.as_str()))
        })
        .unwrap_or_else(|| {
            MailLanguage::from_code(context.primary_language.as_deref())
                .code()
                .to_string()
        });
    let token = existing_token.unwrap_or_else(new_secret);
    let email = declaration
        .email
        .clone()
        .unwrap_or_default()
        .trim()
        .to_string();
    let link = if reuse {
        // Bind the token to this lead before reading its link; never accept an
        // expired, revoked, locked or reassigned payer invitation.
        let row = match sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {LINK_COLUMNS} FROM lead_payer_links k WHERE k.lead_id = $1 AND k.token_hash = $2 FOR UPDATE"
        ))).bind(lead_id).bind(hash_token(&token)).fetch_optional(&mut *tx).await {
            Ok(row) => row,
            Err(error) => return intake::internal(error, "load prepared payer link"),
        };
        let mut link = match row.as_ref().map(Link::from_row).transpose() {
            Ok(Some(link))
                if link.revoked_at.is_none()
                    && link.locked_at.is_none()
                    && link.expires_at > Utc::now()
                    && lead_payer::same_payer_key(&link.payer_key, &declaration.payer_key())
                    && normalized_email(Some(&link.email)) == normalized_email(Some(&email)) =>
            {
                link
            }
            Ok(_) => {
                return coded(
                    StatusCode::CONFLICT,
                    "payer_link_stale",
                    "Prepare a new payer link",
                    json!({}),
                );
            }
            Err(error) => return intake::internal(error, "read prepared payer link"),
        };
        if let Err(error) = sqlx::query("UPDATE lead_payer_links SET language = $2 WHERE id = $1")
            .bind(link.id)
            .bind(&language)
            .execute(&mut *tx)
            .await
        {
            return intake::internal(error, "update payer invitation language");
        }
        link.language = language;
        link
    } else {
        let inserted = sqlx::query(sqlx::AssertSqlSafe(format!(
            r#"INSERT INTO lead_payer_links AS k
               (lead_id, token_hash, email, language, payer_key, sent_by, expires_at)
           VALUES ($1, $2, $3, $4, $5, $6, now() + make_interval(days => $7))
           RETURNING {LINK_COLUMNS}"#
        )))
        .bind(lead_id)
        .bind(hash_token(&token))
        .bind(email)
        .bind(language)
        .bind(declaration.payer_key())
        .bind(auth.user_id)
        .bind(LINK_VALID_DAYS as i32)
        .fetch_one(&mut *tx)
        .await
        .and_then(|row| Link::from_row(&row));
        let link = match inserted {
            Ok(link) => link,
            Err(error) => return intake::internal(error, "store payer link"),
        };
        if manual
            && let Err(error) = audit::write_in_transaction(
                &mut tx,
                &audit::domain_event(
                    "payer_link_prepared",
                    Some(auth.user_id),
                    "lead",
                    Some(lead_id),
                    json!({ "link_id": link.id, "language": link.language, "delivery": "manual" }),
                ),
            )
            .await
        {
            return intake::internal(error, "audit prepared payer link");
        }
        link
    };
    // An organisation is greeted by the contact person the lead named, not
    // by "Guten Tag," alone (QA 2026-10-12, round 3).
    let contact_name = if declaration.is_organisation() {
        match crate::risk::cabinet::payer_extras(&mut tx, lead_id).await {
            Ok((mask, _)) => mask["organisation_contact_name"]
                .as_str()
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_string),
            Err(error) => return intake::internal(error, "load the organisation's contact"),
        }
    } else {
        None
    };
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer link");
    }

    let agency = crate::mail::agency_identity(&state.db).await;
    let logo_url = templates::logo_url(&console_url);
    let link_url = format!("{console_url}/payer#{token}");
    let privacy_url = format!("{console_url}/legal#privacy");
    if manual {
        let mut messages = Map::new();
        for language in LANGUAGES {
            let rendered = templates::payer_invitation(&PayerInvitationEmail {
                language: MailLanguage::from_code(Some(language)),
                payer_name: declaration.payer_name().as_deref().unwrap_or_default(),
                organisation: declaration.is_organisation(),
                contact_name: contact_name.as_deref(),
                patient_name: &context.patient_name,
                link_url: &link_url,
                expires_on: crate::app_time::date_of(link.expires_at),
                privacy_url: &privacy_url,
                agency: &agency,
                logo_url: Some(&logo_url),
            });
            messages.insert(language.to_string(), json!(rendered.text));
        }
        publish(&state, Some(auth.user_id), lead_id, None).await;
        // The raw link is returned once, never persisted in audit or exposed by GET.
        return (
            [(header::CACHE_CONTROL, "no-store")],
            Json(json!({
                "id": link.id, "token": token, "url": link_url, "email": link.email,
                "expires_at": link.expires_at, "messages": messages,
            })),
        )
            .into_response();
    }
    let mail_language = MailLanguage::from_code(Some(&link.language));
    let rendered = templates::payer_invitation(&PayerInvitationEmail {
        language: mail_language,
        payer_name: declaration.payer_name().as_deref().unwrap_or_default(),
        organisation: declaration.is_organisation(),
        contact_name: contact_name.as_deref(),
        patient_name: &context.patient_name,
        link_url: &link_url,
        expires_on: crate::app_time::date_of(link.expires_at),
        privacy_url: &privacy_url,
        agency: &agency,
        logo_url: Some(&logo_url),
    });
    let outgoing = OutgoingEmail {
        to: link.email.clone(),
        subject: rendered.subject,
        text: rendered.text,
        html: rendered.html,
        idempotency_key: format!("payer-link:{}:{}", link.id, mail_language.code()),
    };
    let Some(mailer) = mailer else {
        return error_response(&MailError::NotConfigured);
    };
    let result = mailer.send(&outgoing).await;
    let logged = async {
        let mut tx = state.db.begin().await?;
        log_email(&mut tx, &link, "invitation", &result, Some(auth.user_id)).await?;
        match &result {
            Ok(_) => {
                let informed = sqlx::query(
                    r#"UPDATE lead_payer_declarations
                       SET payer_informed_at = now(), payer_informed_by = $2, updated_at = now()
                       WHERE lead_id = $1 AND payer_informed_at IS NULL"#,
                )
                .bind(lead_id)
                .bind(auth.user_id)
                .execute(&mut *tx)
                .await?
                .rows_affected()
                    > 0;
                audit::write_in_transaction(
                    &mut tx,
                    &audit::domain_event(
                        "payer_link_sent",
                        Some(auth.user_id),
                        "lead",
                        Some(lead_id),
                        json!({
                            "link_id": link.id,
                            "language": link.language,
                            "payer_informed_recorded": informed,
                            "reopened": reopen,
                        }),
                    ),
                )
                .await?;
            }
            Err(error) => {
                if !reuse {
                    sqlx::query(
                        r#"UPDATE lead_payer_links
                       SET revoked_at = now(), revoked_by = $2, revoked_reason = 'email_failed'
                       WHERE id = $1 AND revoked_at IS NULL"#,
                    )
                    .bind(link.id)
                    .bind(auth.user_id)
                    .execute(&mut *tx)
                    .await?;
                }
                audit::write_in_transaction(
                    &mut tx,
                    &audit::domain_event(
                        "payer_link_send_failed",
                        Some(auth.user_id),
                        "lead",
                        Some(lead_id),
                        json!({ "link_id": link.id, "error_code": error.code() }),
                    ),
                )
                .await?;
            }
        }
        tx.commit().await
    }
    .await;
    if let Err(error) = logged {
        tracing::error!(%error, %lead_id, "log payer link e-mail");
        if result.is_err() && !reuse {
            // The link must not stay live without its e-mail.
            let _ = sqlx::query(
                r#"UPDATE lead_payer_links
                   SET revoked_at = now(), revoked_by = $2, revoked_reason = 'email_failed'
                   WHERE id = $1 AND revoked_at IS NULL"#,
            )
            .bind(link.id)
            .bind(auth.user_id)
            .execute(&state.db)
            .await;
        }
    }
    publish(&state, Some(auth.user_id), lead_id, None).await;
    match result {
        Ok(_) => staff_payload(&state, &auth, lead_id).await,
        Err(error) => error_response(&error),
    }
}

/// `POST /leads/{id}/payer-link/revoke`.
async fn staff_revoke(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
) -> Response {
    if let Err(response) = auth.require_capability(Capability::LeadsEdit) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin payer link"),
    };
    let context = match lock_lead(&mut tx, lead_id).await {
        Ok(true) => match load_context(&mut tx, lead_id).await {
            Ok(Some(context)) => context,
            Ok(None) => return intake::err(StatusCode::NOT_FOUND, "Lead not found"),
            Err(error) => return intake::internal(error, "load payer link"),
        },
        Ok(false) => return intake::err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(error) => return intake::internal(error, "lock lead"),
    };
    if context.converted {
        return coded(
            StatusCode::CONFLICT,
            "lead_converted",
            "The lead is converted",
            json!({}),
        );
    }
    let revoked = match revoke_active(&mut tx, lead_id, "staff_revoked", Some(auth.user_id)).await {
        Ok(revoked) => revoked,
        Err(error) => return intake::internal(error, "revoke payer link"),
    };
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit payer link");
    }
    if !revoked.is_empty() {
        publish(&state, Some(auth.user_id), lead_id, None).await;
    }
    staff_payload(&state, &auth, lead_id).await
}

/// 409 `payer_link_inactive`: no link a code could be issued for; `reason`
/// is `none`, `revoked`, `expired`, `locked` or `submitted`.
fn payer_link_inactive(reason: &str) -> Response {
    coded(
        StatusCode::CONFLICT,
        "payer_link_inactive",
        "The payer link is not active",
        json!({ "reason": reason }),
    )
}

/// `POST /leads/{id}/payer-link/manual-code` (owner decision 2026-11-16):
/// when the code e-mail cannot reach the payer, the CEO — and only the CEO —
/// issues the code of the active link and hands it over by phone after
/// identifying the payer. The code is made like a mailed one (six digits,
/// the same hash, time and wrong tries) and replaces any earlier code; the
/// answer carries it once. It is never stored in plain text, logged,
/// audited or published: the audit row and the history row name the link
/// and the expiry only. At most one a minute and five an hour per link.
async fn staff_manual_code(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
) -> Response {
    // The CEO holds every capability: the role itself decides.
    if let Err(response) = auth.require_exact_role(&[Role::Ceo]) {
        return response;
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin payer manual code"),
    };
    let context = match lock_lead(&mut tx, lead_id).await {
        Ok(true) => match load_context(&mut tx, lead_id).await {
            Ok(Some(context)) => context,
            Ok(None) => return intake::err(StatusCode::NOT_FOUND, "Lead not found"),
            Err(error) => return intake::internal(error, "load payer link"),
        },
        Ok(false) => return intake::err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(error) => return intake::internal(error, "lock lead"),
    };
    if context.converted {
        return coded(
            StatusCode::CONFLICT,
            "lead_converted",
            "The lead is converted",
            json!({}),
        );
    }
    let row = match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT {LINK_COLUMNS}, ({PORTAL_LEAD_SQL}) AS lead_open
           FROM lead_payer_links k
           JOIN leads l ON l.id = k.lead_id
           WHERE k.lead_id = $1 AND k.revoked_at IS NULL
           ORDER BY k.created_at DESC, k.id DESC
           LIMIT 1
           FOR UPDATE OF k"#
    )))
    .bind(lead_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return payer_link_inactive("none"),
        Err(error) => return intake::internal(error, "load payer link"),
    };
    let link = match Link::from_row(&row) {
        Ok(link) => link,
        Err(error) => return intake::internal(error, "read payer link"),
    };
    let lead_open = row.try_get::<bool, _>("lead_open").unwrap_or(false);
    if let Err(refusal) = check_usable(&mut tx, &link, lead_open).await {
        return match refusal {
            Refusal::LinkExpired => payer_link_inactive("expired"),
            Refusal::LinkLocked => payer_link_inactive("locked"),
            Refusal::Database(error) => intake::internal(error, "check payer link"),
            _ => payer_link_inactive("revoked"),
        };
    }
    let now = Utc::now().trunc_subsecs(6);
    if link.status(context.statement.as_ref(), now) == "submitted" {
        return payer_link_inactive("submitted");
    }
    // Counted on the manual codes alone: a mailed code that bounced must not
    // hold back the code this route exists for.
    let recent: Vec<DateTime<Utc>> = match sqlx::query_scalar(
        r#"SELECT created_at FROM lead_payer_link_manual_codes
           WHERE link_id = $1 AND created_at > $2
           ORDER BY created_at"#,
    )
    .bind(link.id)
    .bind(now - Duration::hours(1))
    .fetch_all(&mut *tx)
    .await
    {
        Ok(recent) => recent,
        Err(error) => return intake::internal(error, "count manual payer codes"),
    };
    let rate_limited = |wait: i64| {
        coded(
            StatusCode::TOO_MANY_REQUESTS,
            "code_rate_limited",
            "Please wait before issuing another code",
            json!({ "retry_after_seconds": wait.max(1) }),
        )
    };
    if let Some(last) = recent.last() {
        let wait = CODE_RESEND_SECONDS - (now - *last).num_seconds();
        if wait > 0 {
            return rate_limited(wait);
        }
    }
    if recent.len() >= CODES_PER_HOUR {
        let oldest = recent.first().copied().unwrap_or(now);
        return rate_limited((oldest + Duration::hours(1) - now).num_seconds());
    }
    let code = new_code();
    let expires_at = now + Duration::minutes(CODE_VALID_MINUTES);
    let issued = async {
        // A fresh `code_sent_at` also keeps the clean-up of a code e-mail
        // still on its way (`send_code`) from clearing this code.
        sqlx::query(
            r#"UPDATE lead_payer_links
               SET code_hash = $2, code_sent_at = $3, code_expires_at = $4, code_attempts = 0,
                   code_delivery_channel = 'manual_phone'
               WHERE id = $1"#,
        )
        .bind(link.id)
        .bind(code_hash(link.id, &code))
        .bind(now)
        .bind(expires_at)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            r#"INSERT INTO lead_payer_link_manual_codes
                   (lead_id, link_id, issued_by, created_at, expires_at)
               VALUES ($1, $2, $3, $4, $5)"#,
        )
        .bind(lead_id)
        .bind(link.id)
        .bind(auth.user_id)
        .bind(now)
        .bind(expires_at)
        .execute(&mut *tx)
        .await?;
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "payer_link_manual_code_issued",
                Some(auth.user_id),
                "lead",
                Some(lead_id),
                json!({ "link_id": link.id, "expires_at": expires_at }),
            ),
        )
        .await?;
        tx.commit().await
    }
    .await;
    if let Err(error) = issued {
        return intake::internal(error, "issue manual payer code");
    }
    publish(&state, Some(auth.user_id), lead_id, None).await;
    let mut response = Json(json!({
        "code": code,
        "expires_at": expires_at,
        "link_id": link.id,
    }))
    .into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// The codes the CEO issued by hand for a link, newest first (who, when,
/// until when — never the code).
async fn manual_codes(conn: &mut PgConnection, link_id: Uuid) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT m.created_at, m.expires_at, u.name AS issued_by_name
           FROM lead_payer_link_manual_codes m
           LEFT JOIN users u ON u.id = m.issued_by
           WHERE m.link_id = $1
           ORDER BY m.created_at DESC
           LIMIT 5"#,
    )
    .bind(link_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .iter()
        .map(|row| {
            json!({
                "issued_at": row.try_get::<DateTime<Utc>, _>("created_at").ok(),
                "expires_at": row.try_get::<DateTime<Utc>, _>("expires_at").ok(),
                "issued_by_name": row.try_get::<Option<String>, _>("issued_by_name").ok().flatten(),
            })
        })
        .collect())
}

// ----------------------------------------------------------------------------
// Hooks of the other modules
// ----------------------------------------------------------------------------

/// Whether this payer was informed through its own channel: a link with it
/// was ever mailed successfully for the lead (the invitation carries the
/// notice), the payer acknowledged the notice in its own link (owner
/// decision 2026-11-13: also a link handed over without e-mail), or the
/// paying parent acknowledged the payer's notice in the cabinet. The staff
/// save keeps the record either way.
///
/// The stored keys hold the raw names; they match through
/// [`lead_payer::same_payer_key`], so a cosmetic correction of the name by
/// staff ("Olga" to "OLGA ") keeps the record (QA 2026-10-24, C-5), and so
/// does a date of birth staff added after the link went out (QA 2026-10-25,
/// F-G2): `payer_key` is the current key, the stored ones the earlier.
pub(crate) async fn link_sent_for(
    conn: &mut PgConnection,
    lead_id: Uuid,
    payer_key: &Value,
) -> Result<bool, sqlx::Error> {
    let informed_keys: Vec<Option<Value>> = sqlx::query_scalar(
        r#"SELECT k.payer_key FROM lead_payer_links k
           JOIN lead_payer_link_emails e
             ON e.link_id = k.id AND e.kind = 'invitation' AND e.status = 'sent'
           WHERE k.lead_id = $1
           UNION ALL
           SELECT s.payer_key FROM lead_payer_statements s
           WHERE s.lead_id = $1 AND s.source IN ('cabinet', 'staff', 'link')
             AND s.privacy_ack_at IS NOT NULL"#,
    )
    .bind(lead_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(informed_keys
        .iter()
        .flatten()
        .any(|key| lead_payer::same_payer_key(key, payer_key)))
}

/// Whether the payer named in `declaration` answered through its own link
/// (QA 2026-10-06): the statement came from the link, was sent — or was
/// adopted and is reopened for corrections — and belongs to this payer. Its
/// identity is then the payer's own statement: the lead's cabinet shows only
/// the name, type and relationship and no longer changes the payer (staff
/// do).
///
/// The declaration's own record of the adoption counts independently of the
/// statement (QA retest 2026-10-06, R2-a): staff changing only the payer's
/// e-mail reset the statement, but the declaration still holds the identity
/// the payer stated, which the lead never entered. Only another payer (staff
/// change the name, the date of birth or the type) lifts the lock.
pub(crate) async fn answered_by_payer(
    conn: &mut PgConnection,
    lead_id: Uuid,
    declaration: Option<&Declaration>,
) -> Result<bool, sqlx::Error> {
    let Some(declaration) = declaration.filter(|declaration| declaration.is_third_party()) else {
        return Ok(false);
    };
    if declaration.identity_adopted_for_current_payer() {
        return Ok(true);
    }
    let payer_key = sqlx::query_scalar::<_, Option<Value>>(
        r#"SELECT payer_key FROM lead_payer_statements
           WHERE lead_id = $1 AND source = 'link'
             AND (submitted_at IS NOT NULL OR adopted_at IS NOT NULL)"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    .flatten();
    Ok(payer_key.is_some_and(|key| lead_payer::same_payer_key(&key, &declaration.payer_key())))
}

/// When the payer's answers were sent, if they are.
pub(crate) async fn payer_submitted_at(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<DateTime<Utc>>, sqlx::Error> {
    Ok(sqlx::query_scalar::<_, Option<DateTime<Utc>>>(
        "SELECT submitted_at FROM lead_payer_statements WHERE lead_id = $1",
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    .flatten())
}

/// Whether staff may send the payer's link now (D3); for the notification
/// after the lead's "send to the manager".
pub(crate) async fn link_can_be_sent(state: &AppState, lead_id: Uuid) -> Result<bool, sqlx::Error> {
    let mut conn = state.db.acquire().await?;
    Ok(load_context(&mut conn, lead_id)
        .await?
        .is_some_and(|context| context.blocked_reason().is_none()))
}

/// The payer named in `payer` is one of the minor's representatives.
async fn payer_is_representative(
    conn: &mut PgConnection,
    lead_id: Uuid,
    payer: Option<&Declaration>,
) -> Result<bool, sqlx::Error> {
    let loaded = lead_representatives::load(conn, lead_id)
        .await?
        .unwrap_or_default();
    Ok(lead_representatives::payer_same_person(&loaded.representation, payer).is_some())
}

async fn payer_has_cabinet_login(
    conn: &mut PgConnection,
    lead_id: Uuid,
    payer: Option<&Declaration>,
) -> Result<bool, sqlx::Error> {
    let loaded = lead_representatives::load(conn, lead_id)
        .await?
        .unwrap_or_default();
    Ok(
        lead_representatives::payer_same_person(&loaded.representation, payer)
            .and_then(|id| loaded.representation.find(id))
            .is_some_and(|parent| parent.has_login()),
    )
}

pub(crate) async fn revoke_for_cabinet_payer(
    conn: &mut PgConnection,
    lead_id: Uuid,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    let payer = lead_payer::load_declaration(conn, lead_id).await?;
    if payer_has_cabinet_login(conn, lead_id, payer.as_ref()).await? {
        revoke_active(conn, lead_id, "payer_has_cabinet_login", Some(actor)).await?;
    }
    Ok(())
}

/// D10: the declaration changed (called after it is stored, in the same
/// transaction). Another payer (kind or key): the active link is revoked
/// (`payer_changed`), the statement's answers are cleared — all but staff's
/// expected total — and the payer's files are withdrawn (the documents stay
/// with the lead).
///
/// The same payer at another address: the link is revoked
/// (`email_changed`). When that payer answers through its own link (not a
/// paying parent with a cabinet login), the change counts as another payer
/// as well (QA 2026-10-06): whoever holds the new address must not see what
/// the holder of the old one stated — the answers are cleared and the files
/// withdrawn like above, and section 8 of the declaration, which the payer
/// answered through the link, is cleared too (in `next` and in the stored
/// row, so the caller's audit names the changed fields).
pub(crate) async fn payer_changed_in_tx(
    conn: &mut PgConnection,
    lead_id: Uuid,
    previous: Option<&Declaration>,
    next: &mut Declaration,
    actor: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let Some(previous) = previous else {
        return Ok(());
    };
    let mut payer_changed = previous.payer_kind != next.payer_kind
        || previous.payer_representative_id != next.payer_representative_id
        || (next.is_third_party() && !previous.same_payer(next));
    // A third-party row of before that named the minor's parent, now
    // recorded as that representative (owner decision 2026-10-19): the same
    // person, whose answers in the own cabinet stay.
    if payer_changed && previous.is_third_party() && next.is_representative() {
        let loaded = lead_representatives::load(conn, lead_id)
            .await?
            .unwrap_or_default();
        payer_changed =
            lead_representatives::payer_same_person(&loaded.representation, Some(previous))
                != next.payer_representative_id;
    }
    if payer_changed {
        sqlx::query("UPDATE lead_payer_declarations SET organisation_legal_form = NULL, organisation_register_number = NULL, organisation_contact_name = NULL WHERE lead_id = $1")
            .bind(lead_id).execute(&mut *conn).await?;
        // Staff's PEP review was of the previous payer: it must not stand on
        // the new payer's GwG sheet (question 5 b), "geprüft am … von …").
        let cleared = sqlx::query(
            r#"UPDATE leads
               SET wizard_state = wizard_state #- '{aml_enhanced_due_diligence,pepReviews,payer}'
               WHERE id = $1
                 AND wizard_state #> '{aml_enhanced_due_diligence,pepReviews,payer}' IS NOT NULL"#,
        )
        .bind(lead_id)
        .execute(&mut *conn)
        .await?
        .rows_affected();
        if cleared > 0 {
            audit::write_in_transaction(
                conn,
                &audit::domain_event(
                    "lead_pep_review_changed",
                    actor,
                    "lead",
                    Some(lead_id),
                    json!({
                        "lead_id": lead_id,
                        "subject": crate::services::pep_review::SUBJECT_PAYER,
                        "pep_status_checked": false,
                        "is_pep": false,
                        "reason": "payer_changed",
                    }),
                ),
            )
            .await?;
        }
        revoke_active(conn, lead_id, "payer_changed", actor).await?;
        return reset_statement(conn, lead_id, previous, "payer_changed", actor, &[]).await;
    }
    // Nobody but a third party answers through a link: once the payer is the
    // patient or a paying parent — the same parent the third-party row of
    // before named included, whose answers stay — no link may stay open.
    if !next.is_third_party() {
        revoke_active(conn, lead_id, "payer_changed", actor).await?;
    }
    if previous.contact_consent_at.is_some() && next.contact_consent_at.is_none() {
        revoke_active(conn, lead_id, "consent_withdrawn", actor).await?;
    }
    // An address added where there was none completes the same payer (QA
    // 2026-10-25, F-G2): no link went to an address before, and taking one
    // away already reset the answers given through a link.
    let previous_email = normalized_email(previous.email.as_deref());
    if !next.is_third_party()
        || previous_email.is_none()
        || previous_email == normalized_email(next.email.as_deref())
    {
        return Ok(());
    }
    revoke_active(conn, lead_id, "email_changed", actor).await?;
    let representation = lead_representatives::load(conn, lead_id)
        .await?
        .unwrap_or_default();
    let route_by = intake::payment_route_by(Some(&*next), &representation.representation, None);
    if route_by != PaymentRouteBy::Payer {
        // A paying parent with a cabinet login answers in the cabinet; no
        // link reaches anybody else.
        return Ok(());
    }
    let route_cleared = next.take_payment_route();
    if !route_cleared.is_empty() {
        sqlx::query(
            r#"UPDATE lead_payer_declarations
               SET payment_method = NULL, payment_method_details = NULL,
                   account_country = NULL, account_holder = NULL, bank_name = NULL,
                   via_third_party = NULL, via_third_party_details = NULL, via_third_party_kind = NULL,
                   updated_at = now()
               WHERE lead_id = $1"#,
        )
        .bind(lead_id)
        .execute(&mut *conn)
        .await?;
    }
    reset_statement(
        conn,
        lead_id,
        previous,
        "email_changed",
        actor,
        &route_cleared,
    )
    .await
}

/// Whether something of the payer on file would go with another payer
/// ([`payer_changed_in_tx`]): a link not yet revoked, a statement the payer
/// sent (on the link or on paper through staff), the payer's files, or an
/// unsigned GwG sheet or paper prepared for that payer. The cabinet replaces
/// such a payer only with the person's confirmation (release QA 2026-11-11,
/// F2); read before the save, which clears all of it.
pub(crate) async fn payer_has_records(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS (SELECT 1 FROM lead_payer_links k
                          WHERE k.lead_id = $1 AND k.revoked_at IS NULL)
               OR EXISTS (SELECT 1 FROM lead_payer_statements s
                          WHERE s.lead_id = $1
                            AND (s.submitted_at IS NOT NULL OR s.adopted_at IS NOT NULL))
               OR EXISTS (SELECT 1 FROM lead_portal_uploads u
                          WHERE u.lead_id = $1
                            AND u.kind IN ('payer_identity', 'payer_funds_proof')
                            AND u.withdrawn_at IS NULL)
               OR EXISTS (SELECT 1 FROM documents d
                          WHERE (d.lead_id = $1
                                 OR d.order_id IN (SELECT o.id FROM orders o
                                                   WHERE o.source_lead_id = $1))
                            AND d.status = 'active'
                            AND d.signed_at IS NULL
                            AND ((d.generated_template_id LIKE 'gwg_%'
                                  AND d.generated_bindings -> 'gwg_identification' ->> 'subject' = 'payer')
                                 OR d.generated_template_id IN ('cost_coverage_declaration',
                                                                'patient_payer_statement',
                                                                'payer_cost_estimate',
                                                                'payer_self_disclosure')))"#,
    )
    .bind(lead_id)
    .fetch_one(&mut *conn)
    .await
}

/// Whether `next` names another payer than the third party `previous` named,
/// by the rule of [`payer_changed_in_tx`]: another kind, another parent, or
/// another person or organisation — but not the minor's parent a third-party
/// row of before named, now recorded as that representative.
pub(crate) async fn names_another_payer(
    conn: &mut PgConnection,
    lead_id: Uuid,
    previous: &Declaration,
    next: &Declaration,
) -> Result<bool, sqlx::Error> {
    let changed = previous.payer_kind != next.payer_kind
        || previous.payer_representative_id != next.payer_representative_id
        || (next.is_third_party() && !previous.same_payer(next));
    if changed && previous.is_third_party() && next.is_representative() {
        let loaded = lead_representatives::load(&mut *conn, lead_id)
            .await?
            .unwrap_or_default();
        return Ok(
            lead_representatives::payer_same_person(&loaded.representation, Some(previous))
                != next.payer_representative_id,
        );
    }
    Ok(changed)
}

/// Clears the payer's answers (all but staff's expected total, with the
/// privacy acknowledgement, the confirmed address and the submit), withdraws
/// the payer's files and audits the reset with the field names of section 8
/// that went with it. A statement the previous payer had sent is copied to
/// `lead_payer_statement_archive` first (QA 2026-10-25, map item 95): staff
/// keep seeing what the previous payer stated, listed by `GET
/// /leads/{id}/payer-link` as `previous_questionnaires`. `previous` is the
/// declaration the statement belonged to (its kind, type and name when the
/// statement itself names nobody).
async fn reset_statement(
    conn: &mut PgConnection,
    lead_id: Uuid,
    previous: &Declaration,
    reason: &str,
    actor: Option<Uuid>,
    payment_route_cleared: &[&'static str],
) -> Result<(), sqlx::Error> {
    let superseded = sent_statement_snapshot(conn, lead_id, previous).await?;
    let cleared: Option<bool> = sqlx::query_scalar(
        r#"UPDATE lead_payer_statements
               SET answered_by_user = NULL, link_id = NULL, payer_key = NULL,
                   privacy_ack_at = NULL, privacy_text_version = NULL, privacy_language = NULL,
                   privacy_ip = NULL, contact_channels = '{}', confirmed_email = NULL,
                   email_confirmed_at = NULL, salutation = NULL, first_name = NULL,
                   last_name = NULL, former_names = NULL, date_of_birth = NULL,
                   birth_place = NULL, birth_country = NULL, citizenships = '{}',
                   address_supplement = NULL, street = NULL, city = NULL, zip = NULL, country = NULL,
                   habitual_residence_country = NULL, phone = NULL, language = NULL,
                   id_document_type = NULL, id_document_number = NULL,
                   id_issuing_authority = NULL, id_issuing_country = NULL,
                   id_issued_on = NULL, id_valid_until = NULL, organisation_name = NULL,
                   register_court = NULL, register_number = NULL,
                   representative_first_name = NULL, representative_last_name = NULL,
                   representative_role = NULL, representative_citizenships = '{}',
                   beneficial_owners = '[]'::jsonb,
                   beneficial_owners_none = NULL, relationship_kind = NULL,
                   relationship = NULL, occupation = NULL, industry = NULL,
                   funds_sources = '{}', funds_description = NULL, pep_self = NULL,
                   pep_self_details = NULL, pep_related = NULL, pep_related_details = NULL,
                   high_risk_country = NULL, high_risk_country_code = NULL,
                   sanctions_links = NULL, sanctions_links_details = NULL,
                   legal_form = NULL, vat_id = NULL, payment_reason = NULL,
                   cleared_defaults = '{}',
                   declared_correct_at = NULL, submitted_at = NULL, adopted_at = NULL,
                   payment_route_marker = NULL, updated_at = now()
               WHERE lead_id = $1
               RETURNING true"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?;
    // Another person pays now — or the payer's address changed, whose holder
    // may be somebody else (QA 2026-10-06): the previous payer's copies are
    // archived as "früherer Zahler" — kept with the lead for retention and
    // audit, never shown as current nor carried to the patient (owner
    // 2026-10-24).
    let archived_copies: Vec<(Uuid, String)> = if matches!(
        reason,
        "payer_changed" | "email_changed"
    ) {
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
                r#"UPDATE documents d
               SET status = 'archived',
                   auto_name = CASE WHEN d.auto_name LIKE '{PREVIOUS_PAYER_PREFIX}%' THEN d.auto_name
                                    ELSE '{PREVIOUS_PAYER_PREFIX}' || d.auto_name END,
                   notes = concat_ws(E'\n', NULLIF(d.notes, ''),
                       'Archiviert: Zahler oder E-Mail-Adresse des Zahlers geändert (' || to_char(now() AT TIME ZONE 'Europe/Berlin', 'DD.MM.YYYY') || ')'),
                   updated_at = now()
               FROM lead_portal_uploads u
               WHERE u.document_id = d.id
                 AND u.lead_id = $1
                 AND u.kind IN ('payer_identity', 'payer_funds_proof')
                 AND u.withdrawn_at IS NULL
                 AND d.lead_id = $1
               RETURNING d.id, u.kind"#
            )))
            .bind(lead_id)
            .fetch_all(&mut *conn)
            .await?
    } else {
        Vec::new()
    };
    // The unsigned GwG sheet of that payer would stay on the list as current
    // (QA 2026-10-31), and so would the unsigned papers that name that payer
    // (QA 2026-11-01, Z2 BUG-1); a signed one stays as the record of what was
    // done.
    if matches!(reason, "payer_changed" | "email_changed") {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            r#"UPDATE documents d
               SET status = 'archived',
                   auto_name = '{PREVIOUS_PAYER_PREFIX}' || d.auto_name,
                   updated_at = now()
               WHERE (d.lead_id = $1
                      OR d.order_id IN (SELECT o.id FROM orders o WHERE o.source_lead_id = $1))
                 AND d.status = 'active'
                 AND d.signed_at IS NULL
                 AND NOT EXISTS (SELECT 1 FROM documents n WHERE n.replaces_document_id = d.id)
                 AND ((d.generated_template_id LIKE 'gwg_%'
                       AND d.generated_bindings -> 'gwg_identification' ->> 'subject' = 'payer')
                      OR d.generated_template_id IN ('cost_coverage_declaration',
                                                     'patient_payer_statement',
                                                     'payer_cost_estimate',
                                                     'payer_self_disclosure'))"#
        )))
        .bind(lead_id)
        .execute(&mut *conn)
        .await?;
    }
    let archived: Vec<Uuid> = archived_copies.iter().map(|(id, _)| *id).collect();
    // The previous payer's sent statement stays readable for staff, with its
    // archived identity document when there is one (else the proof of funds).
    let archived_statement: Option<Uuid> = match superseded {
        Some(snapshot) if matches!(reason, "payer_changed" | "email_changed") => {
            let document_id = archived_copies
                .iter()
                .find(|(_, kind)| kind == "payer_identity")
                .or_else(|| archived_copies.first())
                .map(|(id, _)| *id);
            Some(
                sqlx::query_scalar(
                    r#"INSERT INTO lead_payer_statement_archive
                       (lead_id, source, payer_kind, payer_type, payer_name, submitted_at,
                        archived_reason, archived_by, document_id, statement)
                       VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
                       RETURNING id"#,
                )
                .bind(lead_id)
                .bind(&snapshot.source)
                .bind(&snapshot.payer_kind)
                .bind(&snapshot.payer_type)
                .bind(&snapshot.payer_name)
                .bind(snapshot.submitted_at)
                .bind(reason)
                .bind(actor)
                .bind(document_id)
                .bind(&snapshot.statement)
                .fetch_one(&mut *conn)
                .await?,
            )
        }
        _ => None,
    };
    let withdrawn = sqlx::query(
        r#"UPDATE lead_portal_uploads SET withdrawn_at = now()
               WHERE lead_id = $1
                 AND kind IN ('payer_identity', 'payer_funds_proof')
                 AND withdrawn_at IS NULL"#,
    )
    .bind(lead_id)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if cleared.is_some() || withdrawn > 0 || !payment_route_cleared.is_empty() {
        audit::write_in_transaction(
            conn,
            &audit::domain_event(
                "payer_questionnaire_reset",
                actor,
                "lead",
                Some(lead_id),
                json!({
                    "reason": reason,
                    "withdrawn_uploads": withdrawn,
                    "archived_previous_payer_documents": archived,
                    "archived_statement": archived_statement,
                    "payment_route_cleared": payment_route_cleared,
                }),
            ),
        )
        .await?;
    }
    Ok(())
}

/// The sent statement of a lead as it is copied to the archive on a reset.
struct SentStatementSnapshot {
    source: String,
    payer_kind: String,
    payer_type: String,
    payer_name: Option<String>,
    submitted_at: DateTime<Utc>,
    /// The statement as staff read it: the answers under their API keys,
    /// the confirmed address, the privacy acknowledgement and the times.
    statement: Value,
}

/// The statement of `lead_id` if the payer has sent it (a draft is not
/// archived: nothing was stated to GMED yet), with the kind, type and — when
/// the statement names nobody — the name of `declaration`, the declaration
/// it belonged to.
async fn sent_statement_snapshot(
    conn: &mut PgConnection,
    lead_id: Uuid,
    declaration: &Declaration,
) -> Result<Option<SentStatementSnapshot>, sqlx::Error> {
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT source, {STATEMENT_COLUMNS} FROM lead_payer_statements \
         WHERE lead_id = $1 AND submitted_at IS NOT NULL"
    )))
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(None);
    };
    let statement = Statement::from_row(&row);
    let Some(submitted_at) = statement.submitted_at else {
        return Ok(None);
    };
    let organisation = declaration.is_organisation();
    let payer_type = declaration
        .payer_type
        .clone()
        .unwrap_or_else(|| lead_payer::PAYER_TYPE_PERSON.to_string());
    let payer_name = statement
        .answers
        .display_name(organisation)
        .or_else(|| declaration.payer_name());
    let source: String = row.try_get("source").unwrap_or_else(|_| "link".to_string());
    let snapshot = json!({
        "source": source,
        "payer_type": payer_type,
        "email": statement.confirmed_email,
        "email_confirmed_at": statement.email_confirmed_at,
        "privacy": {
            "acknowledged_at": statement.privacy_ack_at,
            "text_version": statement.privacy_text_version,
            "contact_channels": statement.contact_channels,
        },
        "answers": statement.answers.to_json(organisation),
        "declared_correct_at": statement.declared_correct_at,
        "submitted_at": submitted_at,
        "adopted_at": statement.adopted_at,
    });
    Ok(Some(SentStatementSnapshot {
        source,
        payer_kind: declaration.payer_kind.clone(),
        payer_type,
        payer_name,
        submitted_at,
        statement: snapshot,
    }))
}

/// The sent statements of previous payers of a lead, newest first (QA
/// 2026-10-25, map item 95), for the wizard's payer panel: who stated, when,
/// when the statement was superseded and the archived identity document to
/// open. Names and dates only — the answers stay in the archive.
async fn previous_questionnaires(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT id, payer_kind, payer_type, payer_name, submitted_at, archived_at,
                  archived_reason, document_id
           FROM lead_payer_statement_archive
           WHERE lead_id = $1
           ORDER BY archived_at DESC, id DESC"#,
    )
    .bind(lead_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .iter()
        .map(|row| {
            json!({
                "statement_id": row.try_get::<Uuid, _>("id").ok(),
                "payer_name": row.try_get::<Option<String>, _>("payer_name").ok().flatten(),
                "payer_kind": row.try_get::<String, _>("payer_kind").ok(),
                "payer_type": row.try_get::<String, _>("payer_type").ok(),
                "submitted_at": row.try_get::<DateTime<Utc>, _>("submitted_at").ok(),
                "archived_at": row.try_get::<DateTime<Utc>, _>("archived_at").ok(),
                "archived_reason": row.try_get::<String, _>("archived_reason").ok(),
                "document_id": row.try_get::<Option<Uuid>, _>("document_id").ok().flatten(),
            })
        })
        .collect())
}

/// Conversion: the link ends (`lead_converted`); the statement stays with the
/// lead as GwG evidence.
pub(crate) async fn revoke_for_conversion(
    conn: &mut PgConnection,
    lead_id: Uuid,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    revoke_active(conn, lead_id, "lead_converted", Some(actor))
        .await
        .map(|_| ())
}

pub(crate) async fn revoke_for_archive(
    conn: &mut PgConnection,
    lead_id: Uuid,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    revoke_active(conn, lead_id, "staff_revoked", Some(actor))
        .await
        .map(|_| ())
}

/// The purge of an unconverted lead: the statement with the archived
/// statements of previous payers, the links with their e-mails and the
/// payer's signature packages (phase 3b; their documents
/// follow the lead's documents). A converted lead keeps them (§ 8 Abs. 4
/// GwG).
pub(crate) async fn purge_in_tx(conn: &mut PgConnection, lead_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"DELETE FROM lead_payer_signature_packages payer_package
           USING leads lead
           WHERE payer_package.lead_id = $1
             AND lead.id = payer_package.lead_id
             AND lead.converted_patient_id IS NULL"#,
    )
    .bind(lead_id)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        r#"DELETE FROM lead_payer_statements payer_statement
           USING leads lead
           WHERE payer_statement.lead_id = $1
             AND lead.id = payer_statement.lead_id
             AND lead.converted_patient_id IS NULL"#,
    )
    .bind(lead_id)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        r#"DELETE FROM lead_payer_statement_archive archived_statement
           USING leads lead
           WHERE archived_statement.lead_id = $1
             AND lead.id = archived_statement.lead_id
             AND lead.converted_patient_id IS NULL"#,
    )
    .bind(lead_id)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        r#"DELETE FROM lead_payer_links payer_link
           USING leads lead
           WHERE payer_link.lead_id = $1
             AND lead.id = payer_link.lead_id
             AND lead.converted_patient_id IS NULL"#,
    )
    .bind(lead_id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// The payer's answers as sent (D9), the start of phase 3b (the
/// Kostenübernahmeerklärung with QES).
#[allow(dead_code)]
pub(crate) struct SubmittedPayer {
    pub email: Option<String>,
    pub submitted_at: DateTime<Utc>,
    /// `link` or `cabinet`.
    pub source: String,
    pub link_id: Option<Uuid>,
}

/// The payer of a lead who has sent the answers, if any.
pub(crate) async fn submitted_payer(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<SubmittedPayer>, sqlx::Error> {
    let row = sqlx::query(
        r#"SELECT confirmed_email, submitted_at, source, link_id
           FROM lead_payer_statements
           WHERE lead_id = $1 AND submitted_at IS NOT NULL"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.and_then(|row| {
        Some(SubmittedPayer {
            email: row
                .try_get::<Option<String>, _>("confirmed_email")
                .ok()
                .flatten(),
            submitted_at: row.try_get("submitted_at").ok()?,
            source: row.try_get("source").ok()?,
            link_id: row.try_get::<Option<Uuid>, _>("link_id").ok().flatten(),
        })
    }))
}

/// The third-party payer as its signature package sees it (phase 3b): how it
/// answers, whether and when its answers were sent, and who signs — the
/// payer, the paying parent, or the legal representative of an organisation
/// with the organisation it acts for. The e-mail is always the confirmed
/// address of the statement.
pub(crate) struct PackageSubject {
    /// `link` or `cabinet`.
    pub mode: &'static str,
    pub submitted_at: Option<DateTime<Utc>>,
    pub confirmed_email: Option<String>,
    pub signer_first_name: Option<String>,
    pub signer_last_name: Option<String>,
    pub acting_for: Option<String>,
    /// The function of an organisation's legal representative.
    pub signer_role: Option<String>,
    /// The language the payer chose (`de`, `en`, `uk`, `ru`), if any.
    pub language: Option<String>,
    /// Staff entered the answers from the payer's signed paper Selbstauskunft
    /// (owner 2026-10-30): the payer's documents are signed on paper too, so
    /// no confirmed e-mail is needed to make them.
    pub paper: bool,
}

/// `None` while the declaration names no third party.
pub(crate) async fn package_subject(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<PackageSubject>, sqlx::Error> {
    let Some(context) = load_context(conn, lead_id).await? else {
        return Ok(None);
    };
    let Some(mode) = context.mode() else {
        return Ok(None);
    };
    // Only the answers are needed here, not the check level.
    let built = questionnaire(
        &context,
        Viewer::Staff,
        &EnhancedCheck::default(),
        crate::app_time::today(),
    );
    let answers = &built.answers;
    let (first_name, last_name, acting_for, role) = if built.organisation {
        (
            answers.representative_first_name.clone(),
            answers.representative_last_name.clone(),
            answers.display_name(true).or_else(|| {
                context
                    .declaration
                    .as_ref()
                    .and_then(|declaration| declaration.organisation_name.clone())
            }),
            answers.representative_role.clone(),
        )
    } else {
        (
            answers.first_name.clone(),
            answers.last_name.clone(),
            None,
            None,
        )
    };
    let statement = context.statement.as_ref();
    Ok(Some(PackageSubject {
        mode: mode.as_str(),
        submitted_at: statement.and_then(|statement| statement.submitted_at),
        confirmed_email: statement
            .and_then(|statement| normalized_email(statement.confirmed_email.as_deref())),
        signer_first_name: first_name,
        signer_last_name: last_name,
        acting_for,
        signer_role: role,
        language: answers.language.clone(),
        paper: statement.is_some_and(Statement::by_staff),
    }))
}

/// One beneficial owner of an organisation as the self-disclosure prints it.
#[derive(Clone, Debug, Default)]
pub(crate) struct PayerOwnerLine {
    pub name: String,
    pub date_of_birth: Option<NaiveDate>,
    pub birth_place: Option<String>,
    /// ISO codes (client decision 2026-11-02).
    pub citizenships: Vec<String>,
    pub address_supplement: Option<String>,
    pub street: Option<String>,
    pub zip: Option<String>,
    pub city: Option<String>,
    pub country: Option<String>,
    /// "25.00".
    pub share_percent: String,
}

/// What the payer sent, for its self-disclosure ("Selbstauskunft der
/// zahlenden Person", phase 3b): the effective answers of the submitted
/// statement (a paying parent's person and identity document are the
/// representative's), the payment route of the declaration, whether the
/// copies were sent and the privacy acknowledgement. Never the check level or
/// anything staff assessed.
#[derive(Clone, Debug, Default)]
pub(crate) struct PayerSelfDisclosure {
    /// `link` or `cabinet`.
    pub mode: &'static str,
    pub organisation: bool,
    pub payer_type: String,
    pub submitted_at: DateTime<Utc>,
    pub confirmed_email: Option<String>,
    pub salutation: Option<String>,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub former_names: Option<String>,
    pub date_of_birth: Option<NaiveDate>,
    pub birth_place: Option<String>,
    pub birth_country: Option<String>,
    pub citizenships: Vec<String>,
    pub address_supplement: Option<String>,
    pub street: Option<String>,
    pub zip: Option<String>,
    pub city: Option<String>,
    pub country: Option<String>,
    pub habitual_residence_country: Option<String>,
    pub phone: Option<String>,
    pub occupation: Option<String>,
    pub organisation_name: Option<String>,
    pub legal_form: Option<String>,
    pub vat_id: Option<String>,
    pub payment_reason: Option<String>,
    pub register_court: Option<String>,
    pub register_number: Option<String>,
    pub industry: Option<String>,
    pub representative_first_name: Option<String>,
    pub representative_last_name: Option<String>,
    pub representative_role: Option<String>,
    /// ISO codes (client decision 2026-11-02).
    pub representative_citizenships: Vec<String>,
    pub id_document_type: Option<String>,
    pub id_document_number: Option<String>,
    pub id_issuing_authority: Option<String>,
    pub id_issuing_country: Option<String>,
    pub id_issued_on: Option<NaiveDate>,
    pub id_valid_until: Option<NaiveDate>,
    pub id_copy_on_file: bool,
    /// Staff filed the organisation's register extract instead of an ID.
    pub register_extract_on_file: bool,
    pub beneficial_owners: Vec<PayerOwnerLine>,
    pub beneficial_owners_none: Option<bool>,
    pub relationship_kind: Option<String>,
    pub relationship: Option<String>,
    /// German labels of the sources of funds.
    pub funds_sources: Vec<String>,
    pub funds_description: Option<String>,
    pub funds_proof_on_file: bool,
    /// Section 8 of the declaration.
    pub payment_route: Declaration,
    pub pep_self: Option<bool>,
    pub pep_self_details: Option<String>,
    pub pep_related: Option<bool>,
    pub pep_related_details: Option<String>,
    pub high_risk_country: Option<bool>,
    pub high_risk_country_code: Option<String>,
    pub sanctions_links: Option<bool>,
    pub sanctions_links_details: Option<String>,
    pub privacy_ack_at: Option<DateTime<Utc>>,
    pub privacy_text_version: Option<String>,
    pub contact_channels: Vec<String>,
    /// The paper form (re-check V-A7): the payer has sent nothing; what staff
    /// recorded is printed and every other field is a line the payer fills
    /// in by hand before signing. `submitted_at` means nothing then.
    pub paper: bool,
}

/// `None` while no third party is named or its answers are not sent.
pub(crate) async fn self_disclosure(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<PayerSelfDisclosure>, sqlx::Error> {
    let Some(context) = load_context(conn, lead_id).await? else {
        return Ok(None);
    };
    let (Some(mode), Some(submitted_at)) = (context.mode(), context.submitted_at()) else {
        return Ok(None);
    };
    Ok(Some(disclosure_of(&context, mode, submitted_at, false)))
}

/// The paper Selbstauskunft of a third-party payer who answers neither on
/// the link nor in a cabinet (DEV re-check V-A7: no e-mail, or the payer
/// prefers paper): the sent answers when there are any, else what staff
/// recorded in the payer declaration with blank lines for the rest. `None`
/// without a third-party payer of the link (no payer, a paying parent, a
/// parent who answers in the cabinet).
pub(crate) async fn paper_self_disclosure(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<PayerSelfDisclosure>, sqlx::Error> {
    let Some(context) = load_context(conn, lead_id).await? else {
        return Ok(None);
    };
    if context.mode() != Some(Mode::Link) || context.paying_parent().is_some() {
        return Ok(None);
    }
    Ok(Some(match context.submitted_at() {
        Some(submitted_at) => disclosure_of(&context, Mode::Link, submitted_at, false),
        None => disclosure_of(&context, Mode::Link, Utc::now(), true),
    }))
}

fn disclosure_of(
    context: &LeadContext,
    mode: Mode,
    submitted_at: DateTime<Utc>,
    paper: bool,
) -> PayerSelfDisclosure {
    // The self-disclosure prints no check level: only the answers count.
    let built = questionnaire(
        context,
        Viewer::Staff,
        &EnhancedCheck::default(),
        crate::app_time::today(),
    );
    let answers = built.answers.clone();
    let statement = &built.statement;
    let owner = |owner: &Owner| PayerOwnerLine {
        name: format!("{} {}", owner.first_name.trim(), owner.last_name.trim())
            .trim()
            .to_string(),
        date_of_birth: owner.date_of_birth,
        birth_place: owner.birth_place.clone(),
        citizenships: owner.citizenships.clone(),
        address_supplement: owner.address_supplement.clone(),
        street: owner.street.clone(),
        zip: owner.zip.clone(),
        city: owner.city.clone(),
        country: owner.country.clone(),
        share_percent: cents_text(owner.share_cents),
    };
    PayerSelfDisclosure {
        // Answers staff entered from the paper form say so (owner 2026-10-30).
        mode: if statement.by_staff() && !paper {
            SOURCE_STAFF
        } else {
            mode.as_str()
        },
        organisation: built.organisation,
        payer_type: built.payer_type.clone(),
        submitted_at,
        confirmed_email: statement.confirmed_email.clone().or_else(|| {
            context
                .declaration
                .as_ref()
                .and_then(|declaration| normalized_email(declaration.email.as_deref()))
        }),
        beneficial_owners: answers.beneficial_owners.iter().map(owner).collect(),
        funds_sources: answers
            .funds_sources
            .iter()
            .map(|source| funds_source_label(source).to_string())
            .collect(),
        id_copy_on_file: !built.identity_documents.is_empty(),
        register_extract_on_file: context.register_extract_on_file,
        funds_proof_on_file: !built.funds_proof_documents.is_empty(),
        payment_route: built.route.clone(),
        privacy_ack_at: statement.privacy_ack_at,
        privacy_text_version: statement.privacy_text_version.clone(),
        contact_channels: statement.contact_channels.clone(),
        salutation: answers.salutation,
        first_name: answers.first_name,
        last_name: answers.last_name,
        former_names: answers.former_names,
        date_of_birth: answers.date_of_birth,
        birth_place: answers.birth_place,
        birth_country: answers.birth_country,
        citizenships: answers.citizenships,
        address_supplement: answers.address_supplement,
        street: answers.street,
        zip: answers.zip,
        city: answers.city,
        country: answers.country,
        habitual_residence_country: answers.habitual_residence_country,
        phone: answers.phone,
        occupation: answers.occupation,
        organisation_name: answers.organisation_name,
        legal_form: answers.legal_form,
        vat_id: answers.vat_id,
        payment_reason: answers.payment_reason,
        register_court: answers.register_court,
        register_number: answers.register_number,
        industry: answers.industry,
        representative_first_name: answers.representative_first_name,
        representative_last_name: answers.representative_last_name,
        representative_role: answers.representative_role,
        representative_citizenships: answers.representative_citizenships,
        id_document_type: answers.id_document_type,
        id_document_number: answers.id_document_number,
        id_issuing_authority: answers.id_issuing_authority,
        id_issuing_country: answers.id_issuing_country,
        id_issued_on: answers.id_issued_on,
        id_valid_until: answers.id_valid_until,
        beneficial_owners_none: answers.beneficial_owners_none,
        relationship_kind: answers.relationship_kind,
        relationship: answers.relationship,
        funds_description: answers.funds_description,
        pep_self: answers.pep_self,
        pep_self_details: answers.pep_self_details,
        pep_related: answers.pep_related,
        pep_related_details: answers.pep_related_details,
        high_risk_country: answers.high_risk_country,
        high_risk_country_code: answers.high_risk_country_code,
        sanctions_links: answers.sanctions_links,
        sanctions_links_details: answers.sanctions_links_details,
        paper,
    }
}

/// `payer_link` of `GET /leads/{id}/portal-intake`: how far the link is and
/// the check level; `null` while no third party is named and nothing exists.
pub(crate) async fn intake_summary(state: &AppState, lead_id: Uuid) -> Result<Value, sqlx::Error> {
    let mut conn = state.db.acquire().await?;
    let Some(context) = load_context(&mut conn, lead_id).await? else {
        return Ok(Value::Null);
    };
    let link = newest_link(&mut conn, lead_id).await?;
    let submitted = submitted_payer(&mut conn, lead_id).await?;
    let mode = context.mode();
    if mode.is_none() && link.is_none() && context.statement.is_none() {
        return Ok(Value::Null);
    }
    let now = Utc::now();
    let level = match context.statement.as_ref() {
        Some(_) => {
            let check = lead_enhanced_check::payer_form_check(&mut conn, lead_id).await?;
            Some(questionnaire(&context, Viewer::Staff, &check, crate::app_time::today()).level)
        }
        None => None,
    };
    // Who gave the answers and the route (DEV QA 2026-10-30: the statements
    // still said "the payer states it on the link" after the paper path).
    let route_by_staff: bool = sqlx::query_scalar(
        "SELECT COALESCE(payment_route_entered_by = 'staff', false) FROM lead_payer_declarations WHERE lead_id = $1",
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    .unwrap_or(false);
    Ok(json!({
        "mode": mode.map(Mode::as_str),
        "status": link
            .as_ref()
            .map(|(link, _, _)| link.status(context.statement.as_ref(), now)),
        "sent_at": link.as_ref().map(|(link, _, _)| link.created_at),
        "submitted_at": submitted.map(|payer| payer.submitted_at),
        "check_level": level,
        "entered_by_staff": context.statement.as_ref().is_some_and(Statement::by_staff),
        "payment_route_by_staff": route_by_staff,
    }))
}

/// `payer_questionnaire` of the request object for the paying parent:
/// whether the section is there, when it was sent and how much is missing.
pub(crate) async fn cabinet_summary(
    state: &AppState,
    lead_id: Uuid,
    user_id: Uuid,
) -> Result<Value, sqlx::Error> {
    let mut conn = state.db.acquire().await?;
    let Some(context) = load_context(&mut conn, lead_id)
        .await?
        .and_then(|context| parent_context(context, user_id))
    else {
        return Ok(Value::Null);
    };
    let check = lead_enhanced_check::payer_form_check(&mut conn, lead_id).await?;
    // A paying parent is the contracting party, not a third-party payer
    // (owner 2026-10-19): occupation, PEP and sanctions questions of the payer
    // are asked only when the enhanced check is required (owner 2026-10-21).
    if !check.required {
        return Ok(Value::Null);
    }
    let built = questionnaire(
        &context,
        Viewer::Parent(user_id),
        &check,
        crate::app_time::today(),
    );
    let signature_package = crate::routes::lead_payer_package::payer_view(
        &mut conn,
        lead_id,
        built.statement.confirmed_email.as_deref(),
    )
    .await?;
    Ok(json!({
        "available": true,
        "submitted_at": built.statement.submitted_at,
        "missing_count": built.missing.len(),
        // The parent's own signature package as the payer (phase 3b).
        "signature_package": signature_package,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 10, 6).unwrap()
    }

    fn person_payer() -> Declaration {
        Declaration {
            payer_kind: lead_payer::PAYER_KIND_THIRD_PARTY.to_string(),
            payer_type: Some("person".into()),
            first_name: Some("Viktor".into()),
            last_name: Some("Zahler".into()),
            date_of_birth: NaiveDate::from_ymd_opt(1970, 5, 1),
            country: Some("AT".into()),
            citizenships: vec!["AT".into()],
            relationship_kind: Some("friend".into()),
            email: Some("viktor.zahler@example.com".into()),
            ..Declaration::default()
        }
    }

    fn patch(body: Value) -> Map<String, Value> {
        body.as_object().cloned().unwrap()
    }

    #[test]
    fn invitation_requires_the_current_consent_to_be_in_the_submitted_request() {
        let at = Utc::now();
        let mut payer = person_payer();
        payer.contact_consent_at = Some(at);
        let mut context = LeadContext {
            patient_name: "Synthetic Patient".into(),
            primary_language: None,
            converted: false,
            open: true,
            request_submitted_at: Some(at - Duration::minutes(1)),
            staff_fills: false,
            contact_consent_by_staff: false,
            declaration: Some(payer),
            organisation_mask: OrganisationMask::default(),
            loaded: lead_representatives::Loaded::default(),
            statement: None,
            uploads: Vec::new(),
            identity_on_file: false,
            register_extract_on_file: false,
            funds_proof_on_file: false,
        };
        assert_eq!(context.blocked_reason(), Some("request_not_submitted"));
        context.request_submitted_at = Some(at);
        assert_eq!(context.blocked_reason(), None);
        context.declaration.as_mut().unwrap().contact_consent_at = None;
        assert_eq!(context.blocked_reason(), Some("contact_consent_missing"));

        // "Заполняю сам" (walk-through 2026-10-24): nothing sent from the
        // cabinet, staff's entries stand for the request.
        context.declaration.as_mut().unwrap().contact_consent_at = Some(at);
        context.request_submitted_at = None;
        assert_eq!(context.blocked_reason(), Some("request_not_submitted"));
        context.staff_fills = true;
        assert_eq!(context.blocked_reason(), None);
        context.declaration.as_mut().unwrap().email = None;
        assert_eq!(context.blocked_reason(), Some("payer_email_missing"));
        assert!(staff_fill_mode(None) && staff_fill_mode(Some("staff")));
        assert!(!staff_fill_mode(Some("patient")));
    }

    #[test]
    fn secrets_are_random_hex_and_codes_six_digits() {
        let (first, second) = (new_secret(), new_secret());
        assert!(is_secret(&first) && is_secret(&second));
        assert_ne!(first, second);
        assert!(!is_secret(&first.to_uppercase()));
        assert!(!is_secret(&first[..63]));
        let code = new_code();
        assert_eq!(code.len(), 6);
        assert!(code.bytes().all(|byte| byte.is_ascii_digit()));
        let link = Uuid::new_v4();
        assert_ne!(
            code_hash(link, "123456"),
            code_hash(Uuid::new_v4(), "123456")
        );
        assert!(same_hash(
            &code_hash(link, "123456"),
            &code_hash(link, "123456")
        ));
        assert!(!same_hash(
            &code_hash(link, "123456"),
            &code_hash(link, "123457")
        ));
    }

    /// QA 2026-11-10: the code e-mail follows the language of the page, when
    /// the page names one it offers; anything else leaves it to the link.
    #[test]
    fn the_code_email_takes_only_a_language_the_page_offers() {
        assert_eq!(
            page_language(br#"{"language":"ru"}"#).as_deref(),
            Some("ru")
        );
        assert_eq!(
            page_language(br#"{"language":" en "}"#).as_deref(),
            Some("en")
        );
        // No Ukrainian any more (owner 2026-12-09, QA T9-15).
        let refused: [&[u8]; 8] = [
            b"",
            b"{}",
            br#"{"language":null}"#,
            br#"{"language":"uk"}"#,
            br#"{"language":"fr"}"#,
            br#"{"language":7}"#,
            b"[]",
            b"not json",
        ];
        for body in refused {
            assert_eq!(page_language(body), None);
        }
    }

    #[test]
    fn the_address_is_masked_and_amounts_are_hundredths() {
        assert_eq!(mask_email("viktor.zahler@example.com"), "v***r@example.com");
        assert_eq!(mask_email("v@example.com"), "v***@example.com");
        assert_eq!(parse_cents("12000", MAX_TOTAL_CENTS), Some(1_200_000));
        assert_eq!(parse_cents("12000,5", MAX_TOTAL_CENTS), Some(1_200_050));
        assert_eq!(parse_cents("33.33", FULL_SHARE), Some(3333));
        assert_eq!(parse_cents("1.234", MAX_TOTAL_CENTS), None);
        assert_eq!(parse_cents("-1", MAX_TOTAL_CENTS), None);
        assert_eq!(parse_cents("100.01", FULL_SHARE), None);
        assert_eq!(cents_of(&json!(25.5), FULL_SHARE), Some(2550));
        assert_eq!(cents_text(1_200_000), "12000.00");
        assert_eq!(share_value(3333), json!(33.33));
    }

    #[test]
    fn the_answers_patch_validates_each_key_and_clears_what_depends() {
        let stored = Answers::default();
        let next = apply_answers_patch(
            &stored,
            &patch(json!({
                "salutation": "MR",
                "citizenships": ["at", "DE", "AT"],
                "funds_sources": ["savings", "employment"],
                "pep_self": false,
                "pep_self_details": "stray",
                "high_risk_country": true,
                "high_risk_country_code": "ir",
                "id_valid_until": "2030-01-01"
            })),
            false,
            today(),
        )
        .unwrap();
        assert_eq!(next.salutation.as_deref(), Some("mr"));
        assert_eq!(next.citizenships, ["AT", "DE"]);
        assert_eq!(next.funds_sources, ["employment", "savings"], "form order");
        assert!(next.pep_self_details.is_none());
        assert_eq!(next.high_risk_country_code.as_deref(), Some("IR"));
        for (body, field) in [
            (json!({ "salutation": "dr" }), "salutation"),
            (json!({ "country": "Austria" }), "country"),
            (json!({ "date_of_birth": "2999-01-01" }), "date_of_birth"),
            (json!({ "funds_sources": ["lottery"] }), "funds_sources"),
            (json!({ "pep_self": "yes" }), "pep_self"),
            (json!({ "first_name": "x".repeat(101) }), "first_name"),
            (
                json!({ "relationship_kind": "neighbour" }),
                "relationship_kind",
            ),
        ] {
            let error = apply_answers_patch(&stored, &patch(body), false, today()).unwrap_err();
            assert_eq!(error.field, field);
            assert_eq!(error.code, "invalid_field");
        }
        let expired = apply_answers_patch(
            &stored,
            &patch(json!({ "id_valid_until": "2026-10-05" })),
            false,
            today(),
        )
        .unwrap_err();
        assert_eq!(expired.code, "id_document_expired");
        // Staff entering the data from the copy store it (qa-fix-117).
        let stored_expired = apply_answers_patch_with(
            &stored,
            &patch(json!({ "id_valid_until": "2026-10-05" })),
            false,
            today(),
            true,
        )
        .unwrap();
        assert_eq!(
            stored_expired.id_valid_until,
            NaiveDate::from_ymd_opt(2026, 10, 5)
        );
    }

    /// A new phone needs six digits, the payer declaration's rule (owner decision
    /// 2026-10-22); the stored number may stay, empty clears it.
    #[test]
    fn a_new_payer_phone_follows_the_phone_rule() {
        let stored = Answers::default();
        // The server counts digits only (is_valid_payer_phone); the client also
        // limits the characters around them.
        for phone in ["call me", "12345", "+43 1 23"] {
            let error =
                apply_answers_patch(&stored, &patch(json!({ "phone": phone })), false, today())
                    .unwrap_err();
            assert_eq!((error.code, error.field), ("payer_phone_invalid", "phone"));
        }
        let next = apply_answers_patch(
            &stored,
            &patch(json!({ "phone": "+43 (1) 234-567" })),
            false,
            today(),
        )
        .unwrap();
        assert_eq!(next.phone.as_deref(), Some("+43 (1) 234-567"));
        let older = Answers {
            phone: Some("12345".into()),
            ..Answers::default()
        };
        let kept = apply_answers_patch(&older, &patch(json!({ "phone": "12345" })), false, today())
            .unwrap();
        assert_eq!(kept.phone.as_deref(), Some("12345"));
        let cleared =
            apply_answers_patch(&older, &patch(json!({ "phone": "" })), false, today()).unwrap();
        assert_eq!(cleared.phone, None);
    }

    /// An organisation chooses from its own sources of funds; the person's
    /// list and the organisation's share only "other" (QA 2026-10-06, C7-b).
    #[test]
    fn an_organisation_states_its_own_sources_of_funds() {
        let stored = Answers::default();
        let next = apply_answers_patch(
            &stored,
            &patch(json!({ "funds_sources": ["loan", "other", "business_revenue"] })),
            true,
            today(),
        )
        .unwrap();
        assert_eq!(
            next.funds_sources,
            ["business_revenue", "loan", "other"],
            "form order"
        );
        for (sources, organisation) in [
            (json!(["employment"]), true),
            (json!(["inheritance_gift", "equity"]), true),
            (json!(["equity"]), false),
            (json!(["donation"]), false),
        ] {
            let error = apply_answers_patch(
                &stored,
                &patch(json!({ "funds_sources": sources })),
                organisation,
                today(),
            )
            .unwrap_err();
            assert_eq!(
                (error.code, error.field),
                ("invalid_field", "funds_sources")
            );
        }
        assert_eq!(funds_source_options(true), ORGANISATION_FUNDS_SOURCES);
        assert_eq!(funds_source_options(false), lead_payer::SOURCE_OF_FUNDS);
    }

    #[test]
    fn beneficial_owners_need_names_and_shares_up_to_a_hundred_percent() {
        let owner = |share: Value| json!({ "first_name": "Anna", "last_name": "Muster", "country": "de", "share_percent": share });
        let owners = owners_of(&json!([owner(json!(60)), owner(json!("40.00"))]), today()).unwrap();
        assert_eq!(owners.len(), 2);
        assert_eq!(owners[0].country.as_deref(), Some("DE"));
        assert_eq!(owners[1].share_cents, 4000);
        for invalid in [
            json!([owner(json!(60)), owner(json!(40.01))]),
            json!([owner(json!(0))]),
            json!([owner(json!(12.345))]),
            json!([{ "first_name": "Anna", "share_percent": 10 }]),
            json!([{ "first_name": "Anna", "last_name": "Muster", "share_percent": 10, "email": "x" }]),
            Value::Array((0..11).map(|_| owner(json!(1))).collect()),
        ] {
            assert_eq!(
                owners_of(&invalid, today()).unwrap_err().field,
                "beneficial_owners"
            );
        }
        let cleared = apply_answers_patch(
            &Answers {
                beneficial_owners: owners,
                ..Answers::default()
            },
            &patch(json!({ "beneficial_owners_none": true })),
            true,
            today(),
        )
        .unwrap();
        assert!(cleared.beneficial_owners.is_empty());
    }

    #[test]
    fn the_patch_takes_only_the_keys_of_the_payer_type_and_writer() {
        let person = PatchScope {
            organisation: false,
            cabinet: false,
        };
        let refused = |body: Value, scope: PatchScope| {
            split_patch(body.to_string().as_bytes(), scope).is_err()
        };
        assert!(refused(
            json!({ "organisation_name": "Beispiel GmbH" }),
            person
        ));
        assert!(refused(json!({ "invoice_to": "payer" }), person));
        assert!(refused(json!({ "email": "x@example.com" }), person));
        let (answers, route) = split_patch(
            json!({ "first_name": "Viktor", "payment_method": "card" })
                .to_string()
                .as_bytes(),
            person,
        )
        .unwrap();
        assert!(answers.contains_key("first_name"));
        assert!(route.contains_key("payment_method"));
        let organisation = PatchScope {
            organisation: true,
            cabinet: false,
        };
        assert!(refused(json!({ "first_name": "Viktor" }), organisation));
        let cabinet = PatchScope {
            organisation: false,
            cabinet: true,
        };
        assert!(refused(json!({ "first_name": "Anna" }), cabinet));
        assert!(refused(json!({ "payment_method": "card" }), cabinet));
        assert!(!refused(
            json!({ "occupation": "Lehrerin", "pep_self": false }),
            cabinet
        ));
    }

    #[test]
    fn the_link_takes_what_the_lead_entered_about_the_payer_as_defaults() {
        // Everything the lead may have entered about the payer.
        let declaration = Declaration {
            place_of_birth: Some("Graz".into()),
            street: Some("Ringstraße 9".into()),
            zip: Some("1010".into()),
            city: Some("Wien".into()),
            phone: Some("+43 1 000000".into()),
            relationship_kind: Some("other".into()),
            relationship: Some("Onkel".into()),
            ..person_payer()
        };
        let stored = Answers {
            first_name: Some("Viktor Paul".into()),
            ..Answers::default()
        };
        let none = OrganisationMask::default();
        let answers = effective_answers(&stored, &declaration, None, &none);
        assert_eq!(answers.first_name.as_deref(), Some("Viktor Paul"));
        assert_eq!(answers.last_name.as_deref(), Some("Zahler"));
        assert_eq!(answers.relationship_kind.as_deref(), Some("other"));
        assert_eq!(answers.relationship.as_deref(), Some("Onkel"));
        // Editable defaults (owner 2026-10-10, QA C4-f): date of birth,
        // citizenships, address and phone the lead entered.
        assert_eq!(answers.date_of_birth, NaiveDate::from_ymd_opt(1970, 5, 1));
        assert_eq!(answers.citizenships, ["AT"]);
        assert_eq!(
            (
                answers.street.as_deref(),
                answers.zip.as_deref(),
                answers.city.as_deref(),
                answers.country.as_deref(),
                answers.phone.as_deref()
            ),
            (
                Some("Ringstraße 9"),
                Some("1010"),
                Some("Wien"),
                Some("AT"),
                Some("+43 1 000000")
            )
        );
        // Not the birth place, never an identity document.
        assert_eq!(answers.birth_place, None);
        assert_eq!(answers.id_document_number, None);
        // What the payer states is the effective value.
        let stated = Answers {
            date_of_birth: NaiveDate::from_ymd_opt(1962, 4, 12),
            citizenships: vec!["DE".into()],
            street: Some("Zahlerstraße 5".into()),
            ..Answers::default()
        };
        let answers = effective_answers(&stated, &declaration, None, &none);
        assert_eq!(answers.date_of_birth, NaiveDate::from_ymd_opt(1962, 4, 12));
        assert_eq!(answers.citizenships, ["DE"]);
        assert_eq!(answers.street.as_deref(), Some("Zahlerstraße 5"));
        assert_eq!(answers.first_name.as_deref(), Some("Viktor"));
        // A declaration a payer already answered for (another address now):
        // the name and the relationship only (QA 2026-10-06, S1).
        let adopted = Declaration {
            identity_adopted_at: Some(Utc::now()),
            ..declaration.clone()
        };
        let answers = effective_answers(&Answers::default(), &adopted, None, &none);
        assert_eq!(answers.first_name.as_deref(), Some("Viktor"));
        assert_eq!(answers.date_of_birth, None);
        assert!(answers.citizenships.is_empty());
        assert_eq!((&answers.street, &answers.phone), (&None, &None));
        // An organisation: the seat and the mask the lead entered.
        let company = Declaration {
            payer_type: Some("company".into()),
            organisation_name: Some("Beispiel GmbH".into()),
            first_name: None,
            last_name: None,
            ..declaration.clone()
        };
        let mask = OrganisationMask {
            legal_form: Some("GmbH".into()),
            register_number: Some("HRB 12345".into()),
            contact_name: Some("Anna Maria Muster".into()),
            payment_reason: Some("Der Arbeitgeber übernimmt die Kosten.".into()),
        };
        let answers = effective_answers(&Answers::default(), &company, None, &mask);
        assert_eq!(answers.organisation_name.as_deref(), Some("Beispiel GmbH"));
        assert_eq!(answers.legal_form.as_deref(), Some("GmbH"));
        // Why it pays, as the lead answered it (QA 2026-10-11 A-36c).
        assert_eq!(
            answers.payment_reason.as_deref(),
            Some("Der Arbeitgeber übernimmt die Kosten.")
        );
        assert_eq!(answers.register_number.as_deref(), Some("HRB 12345"));
        assert_eq!(
            answers.representative_first_name.as_deref(),
            Some("Anna Maria")
        );
        assert_eq!(answers.representative_last_name.as_deref(), Some("Muster"));
        assert_eq!(answers.street.as_deref(), Some("Ringstraße 9"));
        assert_eq!(answers.date_of_birth, None, "a person's data only");
        assert!(answers.citizenships.is_empty());
        assert_eq!(split_name(" Muster "), (None, Some("Muster".into())));
        assert_eq!(split_name("  "), (None, None));
        // A declaration name over the statement's limit is asked again.
        let long = Declaration {
            last_name: Some("Z".repeat(101)),
            ..person_payer()
        };
        assert!(
            effective_answers(
                &Answers::default(),
                &long,
                None,
                &OrganisationMask::default()
            )
            .last_name
            .is_none()
        );
    }

    #[test]
    fn an_emptied_default_is_not_offered_again() {
        // Recheck 2026-11-11 N2: the payer empties the street and the first
        // name shown from the declaration; a second later both were back.
        let declaration = Declaration {
            street: Some("Zahlerweg 3".into()),
            zip: Some("1010".into()),
            ..person_payer()
        };
        let none = OrganisationMask::default();
        let emptied = apply_answers_patch(
            &Answers::default(),
            &patch(json!({ "street": "", "first_name": "", "citizenships": [] })),
            false,
            today(),
        )
        .unwrap();
        assert_eq!(emptied.cleared, ["citizenships", "first_name", "street"]);
        let answers = effective_answers(&emptied, &declaration, None, &none);
        assert_eq!((&answers.street, &answers.first_name), (&None, &None));
        assert!(answers.citizenships.is_empty());
        // The defaults not touched stay offered.
        assert_eq!(answers.zip.as_deref(), Some("1010"));
        assert_eq!(answers.last_name.as_deref(), Some("Zahler"));
        let required = Requirements {
            privacy_acknowledged: true,
            payer_type: "person",
            id_uploaded: true,
            register_extract: false,
            funds_required: false,
            funds_proof_required: false,
            funds_proof_uploaded: false,
            payment_route: None,
            organisation_follow_up: false,
            today: today(),
        };
        let missing = missing_for_submit(&answers, &required);
        assert!(missing.contains(&"street") && missing.contains(&"first_name"));
        // Given again, the key is forgotten; emptied again, it is remembered.
        let given = apply_answers_patch(
            &emptied,
            &patch(json!({ "street": "Neue Gasse 1" })),
            false,
            today(),
        )
        .unwrap();
        assert_eq!(given.cleared, ["citizenships", "first_name"]);
        assert_eq!(
            effective_answers(&given, &declaration, None, &none)
                .street
                .as_deref(),
            Some("Neue Gasse 1")
        );
        // A key without a default is never remembered.
        let other = apply_answers_patch(
            &Answers::default(),
            &patch(json!({ "birth_place": "" })),
            false,
            today(),
        )
        .unwrap();
        assert!(other.cleared.is_empty());
        // An organisation's legal form from the cabinet's mask.
        let company = Declaration {
            payer_type: Some("company".into()),
            organisation_name: Some("Beispiel GmbH".into()),
            ..person_payer()
        };
        let mask = OrganisationMask {
            legal_form: Some("GmbH".into()),
            ..OrganisationMask::default()
        };
        let emptied = apply_answers_patch(
            &Answers::default(),
            &patch(json!({ "legal_form": "" })),
            true,
            today(),
        )
        .unwrap();
        assert_eq!(
            effective_answers(&emptied, &company, None, &mask).legal_form,
            None
        );
    }

    #[test]
    fn the_check_level_follows_the_enhanced_check() {
        use crate::routes::lead_enhanced_check::{Screening, Subjects, evaluate};

        // Nothing on the black list: level 1, whatever else the payer says.
        assert_eq!(check_level(&EnhancedCheck::default()), (1, vec![]));
        let russia = evaluate(&Subjects {
            patient_citizenships: vec!["RU".into()],
            payer_residence: vec!["RU".into()],
            ..Subjects::default()
        });
        assert_eq!(check_level(&russia), (1, vec![]), "the high-risk list");
        // A black-list country of the payer or of the patient: level 2.
        let payer = evaluate(&Subjects {
            payer_residence: vec!["AT".into(), "IR".into()],
            ..Subjects::default()
        });
        assert_eq!(check_level(&payer), (2, vec!["payer_residence_blacklist"]));
        let patient = evaluate(&Subjects {
            patient_citizenships: vec!["KP".into()],
            ..Subjects::default()
        });
        assert_eq!(
            check_level(&patient),
            (2, vec!["patient_citizenship_blacklist"])
        );
        // An open match is named, the level stays 1.
        let pending = evaluate(&Subjects {
            payer_screening: Screening::ReviewPending,
            review_pending: true,
            ..Subjects::default()
        });
        assert_eq!(check_level(&pending), (1, vec!["sanctions_review_pending"]));
    }

    #[test]
    fn a_pep_cash_and_a_high_total_leave_the_proof_of_funds_optional() {
        let declaration = Declaration {
            payment_method: Some("cash".into()),
            ..person_payer()
        };
        let answers = Answers {
            country: Some("AT".into()),
            citizenships: vec!["AT".into()],
            pep_self: Some(true),
            pep_related: Some(true),
            high_risk_country: Some(true),
            ..effective_answers(
                &Answers::default(),
                &declaration,
                None,
                &OrganisationMask::default(),
            )
        };
        let required = |level: u8| Requirements {
            privacy_acknowledged: true,
            payer_type: "person",
            id_uploaded: true,
            register_extract: false,
            funds_required: level == 2,
            funds_proof_required: level == 2,
            funds_proof_uploaded: false,
            payment_route: None,
            organisation_follow_up: false,
            today: today(),
        };
        let (level, reasons) = check_level(&EnhancedCheck::default());
        assert_eq!((level, reasons), (1, vec![]));
        assert!(!missing_for_submit(&answers, &required(level)).contains(&"funds_proof_upload"));
        assert!(missing_for_submit(&answers, &required(2)).contains(&"funds_proof_upload"));
        // An old "yes" to the retired high-risk country question without a
        // country never blocks (owner 2026-10-22).
        for key in ["high_risk_country", "high_risk_country_code"] {
            assert!(!missing_for_submit(&answers, &required(2)).contains(&key));
            assert!(!missing_for_submit(&Answers::default(), &required(1)).contains(&key));
        }
        // The source of funds is asked only by a trigger (2026-10-19).
        assert!(!missing_for_submit(&answers, &required(1)).contains(&"funds_sources"));
        assert!(missing_for_submit(&answers, &required(2)).contains(&"funds_sources"));
        // The occupation too (owner 2026-10-07; QA 2026-10-24, C-3).
        assert!(answers.occupation.is_none());
        assert!(!missing_for_submit(&answers, &required(1)).contains(&"occupation"));
        assert!(missing_for_submit(&answers, &required(2)).contains(&"occupation"));
    }

    #[test]
    fn the_missing_list_follows_the_form_order() {
        // Nothing the link could take over besides the name.
        let declaration = Declaration {
            date_of_birth: None,
            citizenships: Vec::new(),
            country: None,
            ..person_payer()
        };
        let answers = effective_answers(
            &Answers::default(),
            &declaration,
            None,
            &OrganisationMask::default(),
        );
        let required = Requirements {
            privacy_acknowledged: false,
            payer_type: "person",
            id_uploaded: false,
            register_extract: false,
            funds_required: true,
            funds_proof_required: true,
            funds_proof_uploaded: false,
            payment_route: Some(&declaration),
            organisation_follow_up: false,
            today: today(),
        };
        assert_eq!(
            missing_for_submit(&answers, &required),
            [
                "privacy_ack",
                "date_of_birth",
                "birth_place",
                "birth_country",
                "citizenships",
                "street",
                "zip",
                "city",
                "country",
                "id_document_type",
                "id_document_number",
                "id_issuing_authority",
                "id_issuing_country",
                "id_valid_until",
                "id_document_upload",
                "occupation",
                "funds_sources",
                "funds_proof_upload",
                "payment_method",
                "via_third_party",
                "pep_self",
                "pep_related",
                // No high-risk country question (owner 2026-10-22).
                "sanctions_links",
            ]
        );
        let company = Declaration {
            payer_type: Some("company".into()),
            organisation_name: Some("Beispiel GmbH".into()),
            first_name: None,
            last_name: None,
            date_of_birth: None,
            citizenships: Vec::new(),
            country: None,
            ..person_payer()
        };
        let answers = effective_answers(
            &Answers::default(),
            &company,
            None,
            &OrganisationMask::default(),
        );
        let required = Requirements {
            privacy_acknowledged: true,
            payer_type: "company",
            id_uploaded: true,
            register_extract: false,
            funds_required: false,
            funds_proof_required: false,
            funds_proof_uploaded: false,
            payment_route: None,
            organisation_follow_up: false,
            today: today(),
        };
        let missing = missing_for_submit(&answers, &required);
        assert_eq!(
            &missing[..6],
            [
                "street",
                "zip",
                "city",
                "country",
                "register_court",
                "register_number"
            ]
        );
        assert!(missing.contains(&"representative_first_name"));
        assert!(missing.contains(&"beneficial_owners"));
        assert!(missing.contains(&"id_document_number"));
        // A register extract on file (staff, paper path) stands for the
        // representative's ID (owner 2026-10-30).
        let with_extract = missing_for_submit(
            &answers,
            &Requirements {
                register_extract: true,
                ..required
            },
        );
        for key in [
            "id_document_type",
            "id_document_number",
            "id_issuing_authority",
            "id_issuing_country",
            "id_valid_until",
            "id_document_upload",
        ] {
            assert!(!with_extract.contains(&key), "{key}");
        }
        assert!(with_extract.contains(&"representative_first_name"));
        // The industry only with the enhanced check, like the occupation
        // (owner 2026-10-07, applied 2026-10-24).
        assert!(!missing.contains(&"industry"));
        assert!(
            missing_for_submit(
                &answers,
                &Requirements {
                    funds_required: true,
                    ..required
                },
            )
            .contains(&"industry")
        );
        assert!(!missing.contains(&"first_name"));
        assert!(!missing.contains(&"payment_method"), "not asked here");
        assert!(!missing.contains(&"legal_form"), "only with block E");
        // Block E open: the legal form after the name, why it pays after the
        // relationship and before the industry (asked here: level 2).
        let missing = missing_for_submit(
            &answers,
            &Requirements {
                organisation_follow_up: true,
                funds_required: true,
                ..required
            },
        );
        let at = |key: &str| missing.iter().position(|known| *known == key);
        assert_eq!(at("legal_form"), Some(0));
        assert!(at("payment_reason") > at("relationship") && at("payment_reason") < at("industry"));
        let answered = Answers {
            legal_form: Some("GmbH".into()),
            payment_reason: Some("Arbeitgeber".into()),
            ..answers.clone()
        };
        let missing = missing_for_submit(
            &answered,
            &Requirements {
                organisation_follow_up: true,
                ..required
            },
        );
        assert!(!missing.contains(&"legal_form") && !missing.contains(&"payment_reason"));
        // An organisation (the cabinet names every company so, QA 2026-10-11
        // A-36b) states its beneficial owners too, without the register; an
        // insurer does not have to.
        let organisation = missing_for_submit(
            &answers,
            &Requirements {
                payer_type: "organisation",
                ..required
            },
        );
        assert!(organisation.contains(&"beneficial_owners"));
        assert!(
            !organisation.contains(&"register_court") && !organisation.contains(&"register_number")
        );
        let none = Answers {
            beneficial_owners_none: Some(true),
            ..answers.clone()
        };
        assert!(
            !missing_for_submit(
                &none,
                &Requirements {
                    payer_type: "organisation",
                    ..required
                },
            )
            .contains(&"beneficial_owners")
        );
        let insurer = missing_for_submit(
            &answers,
            &Requirements {
                payer_type: "insurance",
                ..required
            },
        );
        assert!(!insurer.contains(&"beneficial_owners"));
    }

    #[test]
    fn adoption_takes_the_identity_and_leaves_the_funds_to_the_statement() {
        let declaration = person_payer();
        let answers = Answers {
            first_name: Some("Viktor".into()),
            last_name: Some("Zahler".into()),
            birth_place: Some("Graz".into()),
            street: Some("Hauptstraße 1".into()),
            relationship_kind: Some("other".into()),
            relationship: Some("Onkel".into()),
            funds_sources: vec!["employment".into(), "savings".into()],
            funds_description: Some("Gehalt und Sparbuch".into()),
            ..Answers::default()
        };
        let adopted = adopted_declaration(&declaration, &answers);
        assert_eq!(adopted.place_of_birth.as_deref(), Some("Graz"));
        assert_eq!(adopted.street.as_deref(), Some("Hauptstraße 1"));
        assert_eq!(adopted.relationship.as_deref(), Some("Onkel"));
        assert_eq!(
            adopted.email, declaration.email,
            "the address never changes"
        );
        // One source per person (owner decision 2026-10-23): the payer's
        // funds stay the sent statement, never a copy on the declaration.
        assert_eq!(adopted.source_of_funds, declaration.source_of_funds);
        assert_eq!(
            adopted.source_of_funds_description,
            declaration.source_of_funds_description
        );
        assert_eq!(
            adopted.source_of_funds_document_id,
            declaration.source_of_funds_document_id
        );
        let statement = crate::routes::lead_funds::StatementFunds {
            sources: answers.funds_sources.clone(),
            description: answers.funds_description.clone(),
        };
        let funds = crate::routes::lead_funds::lead_funds(Some(&adopted), Some(&statement));
        assert_eq!(funds.relevant().entered_by, Some("payer"));
        assert_eq!(
            funds.relevant().text().as_deref(),
            Some("Gehalt / nichtselbständige Arbeit, Ersparnisse: Gehalt und Sparbuch")
        );
    }

    /// Every source the payer page offers has a German label for the
    /// documents (QA 2026-10-06).
    #[test]
    fn every_source_of_the_payer_has_a_label() {
        for source in ORGANISATION_FUNDS_SOURCES
            .iter()
            .chain(lead_payer::SOURCE_OF_FUNDS)
        {
            assert_ne!(funds_source_label(source), *source, "{source} has a label");
        }
    }
}
