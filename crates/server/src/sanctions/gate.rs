//! Server-side blocks from sanctions hits and the blocked-country policy.
//!
//! | block | qualify / convert | agency countersignature | other order / contract work |
//! |---|---|---|---|
//! | confirmed hit (permanent, nobody can lift it) | blocked | blocked | blocked |
//! | open hit (until the CEO decides) | blocked | blocked | blocked |
//! | blocked country (CEO can lift per lead or patient) | blocked | blocked | allowed |
//!
//! The countersignature is `signed_agency` on the order, a framework contract
//! set to `signed`, an e-signature package with an agency signer and a paper
//! signature of an order or contract document. The client's own paper
//! signature of a document only the patient side signs (consents, the lead's
//! patient form) is other work, also when the document names an order.
//!
//! A false-positive decision unblocks. Winding down stays possible: cancelling
//! an order or an order service, terminating a framework contract, rejecting
//! or deleting a quote, supplier invoices and dunning are never blocked.
//!
//! A hit of a patient's relation that pays or receives the invoices
//! (`patient_relation`) or of a free-text payer contact of the patient's
//! orders and invoices (`payer_contact`) belongs to the patient and holds
//! like the patient's own. Their countries are the patient's for the
//! blocked-country row (2026-10-12, like the lead's payer and invoice
//! recipient): the agency countersignature waits until the CEO lifts the
//! block for the patient. Invoices are not guarded for anybody (bookkeeping
//! of services already rendered, GoBD); the hold is on new orders, contracts
//! and signatures.
//!
//! Another patient record named as payer of an order or invoice
//! (`payer_patient_id`) is screened as its own patient; its own open or
//! confirmed hit and its countries also hold the patient it pays for (and
//! the lead whose order names it), like a paying relation's (2026-10-12,
//! [`Scope::payer_patient_ids`]). The CEO lifts its country for the patient
//! it pays for. Nothing of it reaches the paid-for patient, the lead or the
//! payer (no tipping-off): the gate answers staff only.
//!
//! The gate is one middleware on the protected router ([`middleware`]) so the
//! rule lives in one place instead of in every handler. [`classify`] maps the
//! guarded routes; its tests pin the list.

use axum::{
    Json,
    body::Body,
    extract::{Request, State},
    http::{Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use chrono::NaiveDate;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use super::policy::{self, CountryOverride};
use super::screening::{self, SubjectRecord};
use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::state::AppState;

/// Largest JSON body the gate reads (the axum default limit).
const MAX_GATE_BODY: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GateAction {
    QualifyOrConvert,
    AgencyCountersign,
    OrderContractWork,
}

impl GateAction {
    fn as_str(self) -> &'static str {
        match self {
            Self::QualifyOrConvert => "qualify_or_convert",
            Self::AgencyCountersign => "agency_countersign",
            Self::OrderContractWork => "order_contract_work",
        }
    }
}

/// Leads and patients one request concerns.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scope {
    pub lead_ids: Vec<Uuid>,
    pub patient_ids: Vec<Uuid>,
    /// Other patient records an order or invoice of the scope names as payer
    /// (`payer_patient_id`, also of the head order of a family order), filled
    /// by [`Scope::expand`] (2026-10-12). Such a record is screened as its own
    /// patient; its own open or confirmed hit (`subject_kind = 'patient'`)
    /// and its citizenships and residence hold the patient it pays for like
    /// a paying relation's would. Its other work stays its own: the hits of
    /// its relations, payer contacts and leads, and its own lifts, do not
    /// count here.
    pub payer_patient_ids: Vec<Uuid>,
}

/// The patient records named as payer (`payer_patient_id`) on the orders of
/// the patients `$1` or leads `$2`, on the head orders of those orders and on
/// the patients' invoices — whatever their status, like a relation an order
/// names as payer — other than the patients themselves.
const PAYING_PATIENTS_SQL: &str = r#"
    SELECT DISTINCT payer FROM (
        SELECT o.payer_patient_id AS payer
        FROM orders o
        WHERE o.patient_id = ANY($1) OR o.source_lead_id = ANY($2)
        UNION ALL
        SELECT head.payer_patient_id
        FROM orders o
        JOIN orders head ON head.id = o.head_order_id
        WHERE o.patient_id = ANY($1) OR o.source_lead_id = ANY($2)
        UNION ALL
        SELECT i.payer_patient_id
        FROM invoices i
        WHERE i.patient_id = ANY($1)
    ) payers
    WHERE payer IS NOT NULL AND payer <> ALL($1)
    ORDER BY payer"#;

impl Scope {
    pub fn lead(lead_id: Uuid) -> Self {
        Self {
            lead_ids: vec![lead_id],
            ..Self::default()
        }
    }

    pub fn patient(patient_id: Uuid) -> Self {
        Self {
            patient_ids: vec![patient_id],
            ..Self::default()
        }
    }

    fn add_lead(&mut self, lead_id: Option<Uuid>) {
        if let Some(lead_id) = lead_id
            && !self.lead_ids.contains(&lead_id)
        {
            self.lead_ids.push(lead_id);
        }
    }

    fn add_patient(&mut self, patient_id: Option<Uuid>) {
        if let Some(patient_id) = patient_id
            && !self.patient_ids.contains(&patient_id)
        {
            self.patient_ids.push(patient_id);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.lead_ids.is_empty() && self.patient_ids.is_empty()
    }

    /// Adds the lead a patient came from and the patient a lead became, then
    /// the patient records that pay for them ([`Scope::payer_patient_ids`]).
    pub async fn expand(mut self, db: &gmed_db::DbPool) -> Result<Self, sqlx::Error> {
        if self.is_empty() {
            return Ok(self);
        }
        let rows = sqlx::query(
            r#"SELECT id, converted_patient_id, prospect_patient_id
               FROM leads
               WHERE id = ANY($1)
                  OR converted_patient_id = ANY($2)
                  OR prospect_patient_id = ANY($2)"#,
        )
        .bind(&self.lead_ids)
        .bind(&self.patient_ids)
        .fetch_all(db)
        .await?;
        for row in rows {
            self.add_lead(row.try_get("id")?);
            self.add_patient(row.try_get("converted_patient_id")?);
            self.add_patient(row.try_get("prospect_patient_id")?);
        }
        let payers: Vec<Uuid> = sqlx::query_scalar(PAYING_PATIENTS_SQL)
            .bind(&self.patient_ids)
            .bind(&self.lead_ids)
            .fetch_all(db)
            .await?;
        self.payer_patient_ids
            .retain(|payer| !self.patient_ids.contains(payer));
        for payer in payers {
            if !self.payer_patient_ids.contains(&payer) {
                self.payer_patient_ids.push(payer);
            }
        }
        Ok(self)
    }
}

/// The patient records that pay for each of `patient_ids`
/// ([`PAYING_PATIENTS_SQL`] per patient), for the CEO's «Страны» tab.
async fn paying_patients_by_patient(
    db: &gmed_db::DbPool,
    patient_ids: &[Uuid],
) -> Result<std::collections::HashMap<Uuid, Vec<Uuid>>, sqlx::Error> {
    let mut by_patient: std::collections::HashMap<Uuid, Vec<Uuid>> =
        std::collections::HashMap::new();
    if patient_ids.is_empty() {
        return Ok(by_patient);
    }
    let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(
        r#"SELECT DISTINCT patient_id, payer FROM (
               SELECT o.patient_id, o.payer_patient_id AS payer
               FROM orders o
               WHERE o.patient_id = ANY($1)
               UNION ALL
               SELECT o.patient_id, head.payer_patient_id
               FROM orders o
               JOIN orders head ON head.id = o.head_order_id
               WHERE o.patient_id = ANY($1)
               UNION ALL
               SELECT i.patient_id, i.payer_patient_id
               FROM invoices i
               WHERE i.patient_id = ANY($1)
           ) payers
           WHERE payer IS NOT NULL AND payer <> patient_id
           ORDER BY patient_id, payer"#,
    )
    .bind(patient_ids)
    .fetch_all(db)
    .await?;
    for (patient_id, payer) in rows {
        by_patient.entry(patient_id).or_default().push(payer);
    }
    Ok(by_patient)
}

/// Citizenships and residence of the patient records that pay
/// ([`Scope::payer_patient_ids`]): the person only, like a relation linked to
/// a patient record.
async fn payer_patient_countries(
    db: &gmed_db::DbPool,
    payer_patient_ids: &[Uuid],
) -> Result<Vec<String>, sqlx::Error> {
    let mut countries: Vec<String> = Vec::new();
    for subject in payer_patient_subjects(db, payer_patient_ids).await? {
        for code in subject.countries() {
            if !countries.contains(&code) {
                countries.push(code);
            }
        }
    }
    Ok(countries)
}

/// The person of each patient record that pays ([`Scope::payer_patient_ids`]).
async fn payer_patient_subjects(
    db: &gmed_db::DbPool,
    payer_patient_ids: &[Uuid],
) -> Result<Vec<SubjectRecord>, sqlx::Error> {
    let mut subjects = Vec::new();
    for payer in payer_patient_ids {
        if let Some(subject) = screening::load_patient_subject(db, *payer).await? {
            subjects.push(subject);
        }
    }
    Ok(subjects)
}

/// A person or organisation whose citizenship or residence is a blocked
/// country, for the CEO's «Страны» tab: the CEO sees who triggers the block
/// before lifting it (QA 2026-10-12 B2-11).
#[derive(Debug, Clone, Serialize)]
pub struct CountrySubject {
    /// `patient`, `patient_relation`, `payer_contact`, `paying_patient`, or a
    /// lead's subject (`lead_patient`, `lead_guardian`, `lead_payer`,
    /// `lead_recipient`).
    pub kind: &'static str,
    pub name: String,
    /// The role of a relation (`default_payer`, `invoice_payer`,
    /// `legal_representative`), of a guardian as entered, or `payer_contact`.
    pub role: Option<String>,
    pub organisation: bool,
    /// The blocked countries of this subject among those found.
    pub countries: Vec<String>,
}

/// The subject as a [`CountrySubject`] if it carries one of `found`.
pub fn country_subject(
    record: &SubjectRecord,
    kind: &'static str,
    found: &[String],
) -> Option<CountrySubject> {
    let countries: Vec<String> = record
        .countries()
        .into_iter()
        .filter(|code| found.contains(code))
        .collect();
    if countries.is_empty() {
        return None;
    }
    let subject = &record.subject;
    let name = if subject.organisation {
        subject.last_name.trim().to_string()
    } else {
        [
            subject.first_name.as_str(),
            subject.middle_name.as_deref().unwrap_or_default(),
            subject.last_name.as_str(),
        ]
        .into_iter()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
    };
    Some(CountrySubject {
        kind,
        name,
        role: record
            .relation
            .as_deref()
            .map(str::trim)
            .filter(|role| !role.is_empty())
            .map(ToOwned::to_owned),
        organisation: subject.organisation,
        countries,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockKind {
    SanctionsConfirmed,
    SanctionsReviewPending,
    BlockedCountry,
}

impl BlockKind {
    pub fn code(self) -> &'static str {
        match self {
            Self::SanctionsConfirmed => "sanctions_confirmed",
            Self::SanctionsReviewPending => "sanctions_review_pending",
            Self::BlockedCountry => "blocked_country",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Block {
    pub kind: BlockKind,
    pub code: &'static str,
    pub message: String,
    /// A confirmed hit is final; nobody lifts it.
    pub permanent: bool,
    pub countries: Vec<String>,
}

impl Block {
    fn sanctions(confirmed: bool) -> Self {
        if confirmed {
            Self {
                kind: BlockKind::SanctionsConfirmed,
                code: BlockKind::SanctionsConfirmed.code(),
                message: "Confirmed EU sanctions list match: work with this person or organisation is permanently stopped".into(),
                permanent: true,
                countries: Vec::new(),
            }
        } else {
            Self {
                kind: BlockKind::SanctionsReviewPending,
                code: BlockKind::SanctionsReviewPending.code(),
                message: "Possible EU sanctions list match awaiting the CEO's review: blocked until the CEO decides".into(),
                permanent: false,
                countries: Vec::new(),
            }
        }
    }

    fn country(countries: Vec<String>) -> Self {
        Self {
            kind: BlockKind::BlockedCountry,
            code: BlockKind::BlockedCountry.code(),
            message: format!(
                "Blocked country ({}): qualification, conversion and the agency countersignature need the CEO to lift the block for this lead or patient",
                countries.join(", ")
            ),
            permanent: false,
            countries,
        }
    }

    pub fn response(&self) -> Response {
        (
            StatusCode::CONFLICT,
            Json(json!({
                "error": self.code,
                "message": self.message,
                "permanent": self.permanent,
                "countries": self.countries,
                "countries_label": self.countries.join(", "),
            })),
        )
            .into_response()
    }
}

/// Open and confirmed hits of the expanded scope: every hit of its leads and
/// patients, and the own hit of a patient record that pays for them.
async fn hit_counts(db: &gmed_db::DbPool, scope: &Scope) -> Result<(i64, i64), sqlx::Error> {
    let row = sqlx::query(
        r#"SELECT COUNT(*) FILTER (WHERE status = 'open') AS open_hits,
                  COUNT(*) FILTER (WHERE status = 'confirmed') AS confirmed_hits
           FROM sanctions_hits
           WHERE lead_id = ANY($1)
              OR patient_id = ANY($2)
              OR (patient_id = ANY($3) AND subject_kind = 'patient')"#,
    )
    .bind(&scope.lead_ids)
    .bind(&scope.patient_ids)
    .bind(&scope.payer_patient_ids)
    .fetch_one(db)
    .await?;
    Ok((row.try_get("open_hits")?, row.try_get("confirmed_hits")?))
}

/// Citizenship and residence codes of every subject in the scope: the
/// leads' subjects and the patients' (the patient, the relations that pay or
/// receive the invoices, the payer contacts of its orders and invoices), and
/// the patient records that pay for them.
pub async fn scope_countries(
    db: &gmed_db::DbPool,
    scope: &Scope,
) -> Result<Vec<String>, sqlx::Error> {
    let mut countries: Vec<String> = Vec::new();
    let mut push = |codes: Vec<String>| {
        for code in codes {
            if !countries.contains(&code) {
                countries.push(code);
            }
        }
    };
    for lead in screening::load_leads_subjects(db, &scope.lead_ids).await? {
        for subject in lead.subjects {
            push(subject.countries());
        }
    }
    let mut patients = screening::load_patients_subjects(db, &scope.patient_ids).await?;
    for patient_id in &scope.patient_ids {
        for subject in patients.remove(patient_id).unwrap_or_default() {
            push(subject.countries());
        }
    }
    push(payer_patient_countries(db, &scope.payer_patient_ids).await?);
    Ok(countries)
}

/// The block for `action` on `scope`, if any. Before a decision point the
/// scope is screened once more, so a payer added a minute ago is covered.
pub async fn evaluate(
    state: &AppState,
    scope: Scope,
    action: GateAction,
) -> Result<Option<Block>, sqlx::Error> {
    let scope = scope.expand(&state.db).await?;
    if scope.is_empty() {
        return Ok(None);
    }
    if action != GateAction::OrderContractWork {
        for lead_id in &scope.lead_ids {
            screening::screen_lead(state, *lead_id).await?;
        }
        for patient_id in scope.patient_ids.iter().chain(&scope.payer_patient_ids) {
            screening::screen_patient(state, *patient_id).await?;
        }
    }
    let (open_hits, confirmed_hits) = hit_counts(&state.db, &scope).await?;
    if confirmed_hits > 0 {
        return Ok(Some(Block::sanctions(true)));
    }
    if open_hits > 0 {
        return Ok(Some(Block::sanctions(false)));
    }
    if action == GateAction::OrderContractWork {
        return Ok(None);
    }
    let blocked = policy::blocked_countries(&state.db).await?;
    if blocked.is_empty() {
        return Ok(None);
    }
    let countries = scope_countries(&state.db, &scope).await?;
    let overrides =
        policy::active_overrides(&state.db, &scope.lead_ids, &scope.patient_ids).await?;
    let evaluation = policy::evaluate_countries(&countries, &blocked, &overrides);
    if evaluation.blocking.is_empty() {
        Ok(None)
    } else {
        Ok(Some(Block::country(evaluation.blocking)))
    }
}

/// What the gate guards on a route.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    Always(GateAction),
    /// `status: "qualified"` qualifies; other statuses pass.
    LeadQualify,
    /// `status: "cancelled"` winds the order down and passes.
    OrderStatus,
    /// `signed_agency: true` is the countersignature.
    OrderCommercialBasis,
    /// `action: "confirm"` signs the order for both sides: the countersignature.
    OrderIntake,
    /// `status: "signed"` is the countersignature.
    ContractStatus,
    /// Rejecting or letting a quote expire passes.
    QuoteStatus,
    /// A package with an agency signer is the countersignature.
    SignatureRequest,
    /// A signature recorded on paper (multipart scan): the countersignature
    /// for order and contract documents, other work for the rest
    /// ([`paper_signature_is_countersign`]).
    PaperSignature,
    /// `POST /document-signature-requests/{id}/resolve-review`: `decision:
    /// "accept"` promotes the signed result and applies legal effects;
    /// `"reject"` winds down and passes.
    SignatureReviewResolve,
}

impl Rule {
    fn needs_body(self) -> bool {
        !matches!(self, Rule::Always(_) | Rule::PaperSignature)
    }

    /// The action of a request, or `None` when it passes.
    pub fn action(self, body: &Value) -> Option<GateAction> {
        let status = body
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or_default();
        match self {
            Rule::Always(action) => Some(action),
            Rule::PaperSignature => Some(GateAction::OrderContractWork),
            Rule::SignatureReviewResolve => (body.get("decision").and_then(Value::as_str)
                == Some("accept"))
            .then_some(GateAction::OrderContractWork),
            Rule::LeadQualify => (status == "qualified").then_some(GateAction::QualifyOrConvert),
            Rule::OrderStatus => (status != "cancelled").then_some(GateAction::OrderContractWork),
            Rule::OrderCommercialBasis => Some(
                if body.get("signed_agency").and_then(Value::as_bool) == Some(true) {
                    GateAction::AgencyCountersign
                } else {
                    GateAction::OrderContractWork
                },
            ),
            Rule::OrderIntake => Some(
                if body.get("action").and_then(Value::as_str) == Some("confirm") {
                    GateAction::AgencyCountersign
                } else {
                    GateAction::OrderContractWork
                },
            ),
            Rule::ContractStatus => Some(if status == "signed" {
                GateAction::AgencyCountersign
            } else {
                GateAction::OrderContractWork
            }),
            Rule::QuoteStatus => {
                (!matches!(status, "rejected" | "expired")).then_some(GateAction::OrderContractWork)
            }
            Rule::SignatureRequest => {
                let agency = body
                    .get("signers")
                    .and_then(Value::as_array)
                    .is_some_and(|signers| {
                        signers.iter().any(|signer| {
                            signer.get("role").and_then(Value::as_str) == Some("agency")
                        })
                    });
                Some(if agency {
                    GateAction::AgencyCountersign
                } else {
                    GateAction::OrderContractWork
                })
            }
        }
    }
}

/// Whose request it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Lead(Uuid),
    Patient(Uuid),
    Order(Uuid),
    Contract(Uuid),
    Quote(Uuid),
    Document(Uuid),
    SignatureRequest(Uuid),
    /// Scope from the body: `patient_id`, `source_lead_id` / `lead_id`.
    BodySubjects,
    /// Scope from the body's `document_ids`.
    BodyDocuments,
}

/// A guarded route whose id segment is no UUID: the request is refused instead
/// of passing as "not guarded" (fail closed).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MalformedId;

impl MalformedId {
    pub fn response(self) -> Response {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "error": "invalid_path_id",
                "message": "The id in the path is not valid",
            })),
        )
            .into_response()
    }
}

/// Decodes `%XX` like axum does before `Path<Uuid>`; a segment that is not
/// valid percent-encoded UTF-8 stays as it is (and is no id).
fn percent_decode(segment: &str) -> String {
    if !segment.contains('%') {
        return segment.to_owned();
    }
    let hex = |byte: u8| (byte as char).to_digit(16).map(|digit| digit as u8);
    let bytes = segment.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && let Some(high) = bytes.get(index + 1).copied().and_then(hex)
            && let Some(low) = bytes.get(index + 2).copied().and_then(hex)
        {
            decoded.push(high * 16 + low);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).unwrap_or_else(|_| segment.to_owned())
}

/// The path segments below `/api/v1`, as sent.
fn raw_segments(path: &str) -> Vec<&str> {
    let path = path.strip_prefix("/api/v1").unwrap_or(path);
    path.trim_matches('/').split('/').collect()
}

/// The path segments below `/api/v1`, percent-decoded one by one (an encoded
/// slash never splits a segment).
pub(crate) fn decoded_segments(path: &str) -> Vec<String> {
    let mut segments: Vec<String> = path
        .trim_matches('/')
        .split('/')
        .map(percent_decode)
        .collect();
    if segments.len() >= 2 && segments[0] == "api" && segments[1] == "v1" {
        segments.drain(..2);
    }
    segments
}

/// Maps a mutating request to its target and rule; `None` = not guarded. A
/// guarded route with a malformed id is `None` here; the middleware uses
/// [`route`], which refuses it.
pub fn classify(method: &Method, path: &str) -> Option<(Target, Rule)> {
    route(method, path).ok().flatten()
}

/// [`classify`] on the path as axum routes it: the handler gets percent-decoded
/// path parameters, so the segments are decoded before matching. A route
/// counts as guarded when either the decoded or the raw segments say so (an
/// encoded literal never moves a request into an unguarded arm).
pub fn route(method: &Method, path: &str) -> Result<Option<(Target, Rule)>, MalformedId> {
    let decoded = decoded_segments(path);
    let decoded: Vec<&str> = decoded.iter().map(String::as_str).collect();
    let raw = raw_segments(path);
    match classify_segments(method, &decoded) {
        Ok(None) if decoded != raw => classify_segments(method, &raw),
        outcome => outcome,
    }
}

fn classify_segments(
    method: &Method,
    segments: &[&str],
) -> Result<Option<(Target, Rule)>, MalformedId> {
    if !matches!(
        *method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    ) {
        return Ok(None);
    }
    let id = |value: &str| Uuid::parse_str(value).map_err(|_| MalformedId);
    use GateAction::*;
    Ok(match segments {
        ["leads", lead, "qualify"] => Some((Target::Lead(id(lead)?), Rule::LeadQualify)),
        ["leads", lead, "convert" | "wizard-convert"] => {
            Some((Target::Lead(id(lead)?), Rule::Always(QualifyOrConvert)))
        }
        // Payer signature package sending and payer link issuance must also be
        // gated against sanctions hits / blocked countries (CAB-01).
        ["leads", lead, "payer-signature-package", "send"] if *method == Method::POST => {
            Some((Target::Lead(id(lead)?), Rule::Always(AgencyCountersign)))
        }
        ["leads", lead, "payer-link"] if *method == Method::POST => {
            Some((Target::Lead(id(lead)?), Rule::Always(OrderContractWork)))
        }
        ["orders"] if *method == Method::POST => {
            Some((Target::BodySubjects, Rule::Always(OrderContractWork)))
        }
        // The rule comes first: an unguarded route stays unguarded whatever
        // its id segment is.
        ["orders", order, rest @ ..] => {
            let rule = match rest {
                ["status"] => Rule::OrderStatus,
                ["commercial-basis"] => Rule::OrderCommercialBasis,
                ["intake"] => Rule::OrderIntake,
                // Winding down and bookkeeping stay possible.
                ["external-invoices", ..]
                | ["debt-management"]
                | ["ungroup"]
                | ["leistungen", _, "cancel"] => return Ok(None),
                // Correcting the payer (a mistyped name, the organisation
                // box) stays possible while a hit is open (QA 2026-10-12):
                // the order is queued and screened again, and the hold stays
                // until the CEO decides the old hit — an open hit counts
                // also when its subject is gone (`still_matches = false`),
                // so renaming the payer lifts nothing. Only an UNCHANGED
                // subject that no longer matches closes its hit by itself
                // (`no_longer_matches`, owner 2026-11-16, QA fix-91).
                ["payer"] => return Ok(None),
                [] if *method == Method::DELETE => return Ok(None),
                _ => Rule::Always(OrderContractWork),
            };
            Some((Target::Order(id(order)?), rule))
        }
        ["patients", patient, "order-intakes"] => Some((
            Target::Patient(id(patient)?),
            Rule::Always(OrderContractWork),
        )),
        ["framework-contracts"] if *method == Method::POST => {
            Some((Target::BodySubjects, Rule::ContractStatus))
        }
        ["framework-contracts", contract, rest @ ..] => {
            let rule = match rest {
                ["terminate"] => return Ok(None),
                [] if *method == Method::DELETE => return Ok(None),
                ["status"] => Rule::ContractStatus,
                _ => Rule::Always(OrderContractWork),
            };
            Some((Target::Contract(id(contract)?), rule))
        }
        ["quotes", quote, "status"] => Some((Target::Quote(id(quote)?), Rule::QuoteStatus)),
        ["quotes", _] if *method == Method::DELETE => None,
        ["signature-packages"] if *method == Method::POST => {
            Some((Target::BodyDocuments, Rule::SignatureRequest))
        }
        ["documents", document, "signature-requests"] if *method == Method::POST => {
            Some((Target::Document(id(document)?), Rule::SignatureRequest))
        }
        // A signature confirmed by staff ("Подтвердить подпись") is a signature
        // on paper too: the same rule, else it signs past an open or confirmed
        // hit what the scan route refuses (QA 2026-10-10, C3-e).
        ["documents", document, "paper-signature" | "mark-signed"] if *method == Method::POST => {
            Some((Target::Document(id(document)?), Rule::PaperSignature))
        }
        ["document-signature-requests", request_id, "resolve-review"]
            if *method == Method::POST =>
        {
            Some((
                Target::SignatureRequest(id(request_id)?),
                Rule::SignatureReviewResolve,
            ))
        }
        _ => None,
    })
}

fn body_uuid(body: &Value, key: &str) -> Option<Uuid> {
    body.get(key)
        .and_then(Value::as_str)
        .and_then(|value| Uuid::parse_str(value.trim()).ok())
}

async fn documents_scope(
    db: &gmed_db::DbPool,
    document_ids: &[Uuid],
    scope: &mut Scope,
) -> Result<(), sqlx::Error> {
    if document_ids.is_empty() {
        return Ok(());
    }
    let rows = sqlx::query(
        r#"SELECT d.patient_id, d.lead_id, o.patient_id AS order_patient_id,
                  o.source_lead_id AS order_lead_id
           FROM documents d
           LEFT JOIN orders o ON o.id = d.order_id
           WHERE d.id = ANY($1)"#,
    )
    .bind(document_ids)
    .fetch_all(db)
    .await?;
    for row in rows {
        scope.add_patient(row.try_get("patient_id")?);
        scope.add_lead(row.try_get("lead_id")?);
        scope.add_patient(row.try_get("order_patient_id")?);
        scope.add_lead(row.try_get("order_lead_id")?);
    }
    Ok(())
}

/// All document ids covered by a signature request (source + package members).
pub(crate) async fn signature_request_document_ids(
    db: &gmed_db::DbPool,
    request_id: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT DISTINCT doc_id FROM (
               SELECT source_document_id AS doc_id
               FROM document_signature_requests
               WHERE id = $1
               UNION ALL
               SELECT document_id AS doc_id
               FROM document_signature_members
               WHERE request_id = $1
           ) docs
           WHERE doc_id IS NOT NULL"#,
    )
    .bind(request_id)
    .fetch_all(db)
    .await
}

/// The leads and patients of a target.
pub async fn resolve_scope(
    db: &gmed_db::DbPool,
    target: Target,
    body: &Value,
) -> Result<Scope, sqlx::Error> {
    let mut scope = Scope::default();
    match target {
        Target::Lead(lead_id) => scope.add_lead(Some(lead_id)),
        Target::Patient(patient_id) => scope.add_patient(Some(patient_id)),
        Target::Order(order_id) => {
            if let Some(row) =
                sqlx::query("SELECT patient_id, source_lead_id FROM orders WHERE id = $1")
                    .bind(order_id)
                    .fetch_optional(db)
                    .await?
            {
                scope.add_patient(row.try_get("patient_id")?);
                scope.add_lead(row.try_get("source_lead_id")?);
            }
        }
        Target::Contract(contract_id) => {
            if let Some(row) =
                sqlx::query("SELECT patient_id, lead_id FROM framework_contracts WHERE id = $1")
                    .bind(contract_id)
                    .fetch_optional(db)
                    .await?
            {
                scope.add_patient(row.try_get("patient_id")?);
                scope.add_lead(row.try_get("lead_id")?);
            }
        }
        Target::Quote(quote_id) => {
            if let Some(row) = sqlx::query(
                r#"SELECT o.patient_id, o.source_lead_id
                   FROM quotes q JOIN orders o ON o.id = q.order_id
                   WHERE q.id = $1"#,
            )
            .bind(quote_id)
            .fetch_optional(db)
            .await?
            {
                scope.add_patient(row.try_get("patient_id")?);
                scope.add_lead(row.try_get("source_lead_id")?);
            }
        }
        Target::Document(document_id) => documents_scope(db, &[document_id], &mut scope).await?,
        Target::SignatureRequest(request_id) => {
            let ids = signature_request_document_ids(db, request_id).await?;
            documents_scope(db, &ids, &mut scope).await?;
        }
        Target::BodySubjects => {
            scope.add_patient(body_uuid(body, "patient_id"));
            scope.add_lead(body_uuid(body, "source_lead_id"));
            scope.add_lead(body_uuid(body, "lead_id"));
        }
        Target::BodyDocuments => {
            let ids: Vec<Uuid> = body
                .get("document_ids")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .filter_map(|value| Uuid::parse_str(value).ok())
                        .collect()
                })
                .unwrap_or_default();
            documents_scope(db, &ids, &mut scope).await?;
        }
    }
    Ok(scope)
}

/// Whether a paper signature of the document is the agency's countersignature:
/// order and contract documents (framework contract, single order, cost
/// coverage declaration) and anything else attached to an order that the
/// agency signs. Consents and the lead's patient form are signed by the
/// patient side only ([`crate::document_signatures::signed_by_patient_side_only`]):
/// their paper signature is the client's own, other work, also when the
/// document names an order (QA 2026-10-10: the blocked-country rule held the
/// client's signature of the patient form).
async fn paper_signature_is_countersign(
    db: &gmed_db::DbPool,
    document_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let Some(row) = sqlx::query(
        r#"SELECT order_id IS NOT NULL AS on_order,
                  generated_template_id, compliance_kind, COALESCE(art, '') AS art
           FROM documents WHERE id = $1"#,
    )
    .bind(document_id)
    .fetch_optional(db)
    .await?
    else {
        return Ok(false);
    };
    let template: Option<String> = row.try_get("generated_template_id")?;
    let compliance_kind: Option<String> = row.try_get("compliance_kind")?;
    let art: String = row.try_get("art")?;
    let on_order: bool = row.try_get("on_order")?;
    Ok(paper_signature_countersigns(
        on_order,
        template.as_deref(),
        compliance_kind.as_deref(),
        &art,
    ))
}

/// The rule of [`paper_signature_is_countersign`] on the document's columns.
fn paper_signature_countersigns(
    on_order: bool,
    template: Option<&str>,
    compliance_kind: Option<&str>,
    art: &str,
) -> bool {
    const CONTRACT_DOCUMENTS: [&str; 3] = [
        "framework_contract",
        "single_order",
        "cost_coverage_declaration",
    ];
    if crate::document_signatures::signed_by_patient_side_only(template, compliance_kind, art) {
        return false;
    }
    on_order
        || template.is_some_and(|template| CONTRACT_DOCUMENTS.contains(&template))
        || CONTRACT_DOCUMENTS.contains(&art)
}

/// The DSGVO consent and the identity document are never held by the
/// sanctions rules (owner decision 2026-10-10): confirming them is no work
/// with the person and no money, and the lead needs them while the CEO decides
/// a match. Paper signature and "mark signed" alike. The kind is recorded only
/// when the document is signed, so an unsigned consent is known by its
/// template or type (QA 2026-10-10: the unsigned "Einverständniserklärung zur
/// Datenübermittlung" was held).
fn exempt_from_sanctions_hold(
    compliance_kind: Option<&str>,
    generated_template_id: Option<&str>,
    art: &str,
) -> bool {
    crate::routes::documents::is_dsgvo_consent_or_identity_document(
        compliance_kind,
        generated_template_id,
        art,
    )
}

async fn paper_signature_exempt(
    db: &gmed_db::DbPool,
    document_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let row: Option<(Option<String>, Option<String>, String)> = sqlx::query_as(
        "SELECT compliance_kind, generated_template_id, COALESCE(art, '') FROM documents WHERE id = $1",
    )
    .bind(document_id)
    .fetch_optional(db)
    .await?;
    Ok(row.is_some_and(|(kind, template, art)| {
        exempt_from_sanctions_hold(kind.as_deref(), template.as_deref(), &art)
    }))
}

async fn signature_request_exempt(
    db: &gmed_db::DbPool,
    request_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let ids = signature_request_document_ids(db, request_id).await?;
    if ids.is_empty() {
        return Ok(false);
    }
    let rows: Vec<(Option<String>, Option<String>, String)> = sqlx::query_as(
        "SELECT compliance_kind, generated_template_id, COALESCE(art, '') FROM documents WHERE id = ANY($1)",
    )
    .bind(&ids)
    .fetch_all(db)
    .await?;
    Ok(!rows.is_empty()
        && rows.iter().all(|(kind, template, art)| {
            exempt_from_sanctions_hold(kind.as_deref(), template.as_deref(), art)
        }))
}

async fn signature_request_is_countersign(
    db: &gmed_db::DbPool,
    request_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let has_agency: Option<bool> = sqlx::query_scalar(
        r#"SELECT EXISTS(
               SELECT 1
               FROM jsonb_array_elements(
                   CASE WHEN jsonb_typeof(signers) = 'array' THEN signers ELSE '[]'::jsonb END
               ) AS s
               WHERE s->>'role' = 'agency'
           )
           FROM document_signature_requests
           WHERE id = $1"#,
    )
    .bind(request_id)
    .fetch_optional(db)
    .await?;
    Ok(has_agency.unwrap_or(false))
}

/// Defense-in-depth sanctions gate for accepting a signature review
/// (`POST /document-signature-requests/{id}/resolve-review` with `decision = "accept"`).
pub(crate) async fn check_signature_review_accept(
    state: &AppState,
    request_id: Uuid,
) -> Result<Option<Block>, sqlx::Error> {
    if signature_request_exempt(&state.db, request_id).await? {
        return Ok(None);
    }
    let action = if signature_request_is_countersign(&state.db, request_id).await? {
        GateAction::AgencyCountersign
    } else {
        GateAction::OrderContractWork
    };
    let scope = resolve_scope(
        &state.db,
        Target::SignatureRequest(request_id),
        &Value::Null,
    )
    .await?;
    evaluate(state, scope, action).await
}

/// Pre-check whether `auth` could legitimately execute a mutating route guarded
/// by `(target, rule)`. Callers lacking the route's base capability (e.g.
/// `Patient`, `ItAdmin`, read-only `CeoAssistant`, or unrelated staff roles)
/// skip the gate so the handler returns `403 Forbidden` without leaking
/// sanctions status or triggering screening side-effects (RBAC-06).
fn caller_may_reach_route(auth: &AuthUser, target: Target, rule: Rule) -> bool {
    use gmed_domain::access::capabilities::Capability as C;
    use gmed_domain::role::Role;

    if auth.role == Role::Ceo {
        return true;
    }
    if matches!(
        auth.role,
        Role::Patient | Role::ItAdmin | Role::CeoAssistant
    ) {
        return false;
    }
    match target {
        Target::Lead(_) => match rule {
            Rule::Always(GateAction::QualifyOrConvert) => auth.can(C::LeadsConvert),
            _ => auth.can_any(&[C::LeadsEdit, C::LeadsConvert]),
        },
        Target::Order(_) | Target::Patient(_) | Target::Quote(_) | Target::BodySubjects => auth
            .can_any(&[
                C::OrdersEdit,
                C::ContractsEdit,
                C::LeadsEdit,
                C::PatientsEdit,
            ]),
        Target::Contract(_) => auth.can_any(&[C::ContractsEdit, C::OrdersEdit]),
        Target::Document(_) | Target::BodyDocuments | Target::SignatureRequest(_) => {
            auth.can_any(&[
                C::DocumentsUpload,
                C::DocumentsManage,
                C::DocumentsIntake,
                C::LeadsEdit,
                C::OrdersEdit,
                C::ContractsEdit,
            ])
        }
    }
}

/// Middleware on the protected router: blocks guarded requests.
pub async fn middleware(State(state): State<AppState>, request: Request, next: Next) -> Response {
    // The gates hold staff actions and name the reason. A client's login reaches
    // none of these routes (the handler refuses it) and must not learn of a hit
    // or a hold from the gate, which runs before those checks (tipping-off,
    // QA 2026-10-30).
    let auth_snapshot = request.extensions().get::<AuthUser>().cloned();
    if auth_snapshot
        .as_ref()
        .is_some_and(|auth| auth.role == gmed_domain::role::Role::Patient)
    {
        return next.run(request).await;
    }
    let (target, rule) = match route(request.method(), request.uri().path()) {
        Ok(Some(guarded)) => guarded,
        Ok(None) => return next.run(request).await,
        Err(malformed) => return malformed.response(),
    };
    if let Some(ref auth) = auth_snapshot
        && !caller_may_reach_route(auth, target, rule)
    {
        return next.run(request).await;
    }
    let needs_body =
        rule.needs_body() || matches!(target, Target::BodySubjects | Target::BodyDocuments);
    let (request, body) = if needs_body {
        let (parts, body) = request.into_parts();
        let bytes = match axum::body::to_bytes(body, MAX_GATE_BODY).await {
            Ok(bytes) => bytes,
            Err(_) => {
                return (
                    StatusCode::PAYLOAD_TOO_LARGE,
                    Json(json!({"error": "payload_too_large", "message": "Request body is too large"})),
                )
                    .into_response();
            }
        };
        let value: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (Request::from_parts(parts, Body::from(bytes)), value)
    } else {
        (request, Value::Null)
    };
    let Some(action) = rule.action(&body) else {
        return next.run(request).await;
    };
    if let (Rule::PaperSignature, Target::Document(document_id)) = (rule, target)
        && matches!(
            paper_signature_exempt(&state.db, document_id).await,
            Ok(true)
        )
    {
        return next.run(request).await;
    }
    if let (Rule::SignatureReviewResolve, Target::SignatureRequest(request_id)) = (rule, target)
        && matches!(
            signature_request_exempt(&state.db, request_id).await,
            Ok(true)
        )
    {
        return next.run(request).await;
    }
    let outcome = async {
        let mut action = action;
        if let (Rule::PaperSignature, Target::Document(document_id)) = (rule, target)
            && paper_signature_is_countersign(&state.db, document_id).await?
        {
            action = GateAction::AgencyCountersign;
        }
        if let (Rule::SignatureReviewResolve, Target::SignatureRequest(request_id)) = (rule, target)
            && signature_request_is_countersign(&state.db, request_id).await?
        {
            action = GateAction::AgencyCountersign;
        }
        let scope = resolve_scope(&state.db, target, &body).await?;
        let block = evaluate(&state, scope.clone(), action).await?;
        Ok::<_, sqlx::Error>((scope, block, action))
    }
    .await;
    match outcome {
        Ok((_, None, _)) => next.run(request).await,
        Ok((scope, Some(block), action)) => {
            let user_id = request
                .extensions()
                .get::<AuthUser>()
                .map(|auth| auth.user_id);
            let (entity_type, entity_id) = match (scope.lead_ids.first(), scope.patient_ids.first())
            {
                (Some(lead), _) => ("lead", Some(*lead)),
                (None, Some(patient)) => ("patient", Some(*patient)),
                (None, None) => ("lead", None),
            };
            state.audit_sender.try_send(audit::domain_event(
                "sanctions_gate_blocked",
                user_id,
                entity_type,
                entity_id,
                json!({
                    "action": action.as_str(),
                    "block": block.code,
                    "countries": block.countries,
                    "path": request.uri().path(),
                    "method": request.method().as_str(),
                    "lead_ids": scope.lead_ids,
                    "patient_ids": scope.patient_ids,
                    "payer_patient_ids": scope.payer_patient_ids,
                }),
            ));
            block.response()
        }
        Err(error) => {
            tracing::error!(error = %error, "Sanctions gate could not evaluate a request");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({
                    "error": "sanctions_gate_unavailable",
                    "message": "The sanctions check is unavailable; try again",
                })),
            )
                .into_response()
        }
    }
}

/// Screening and block state of a lead for the wizard banner.
#[derive(Debug, Clone, Serialize)]
pub struct LeadSanctionsStatus {
    pub lead_id: Uuid,
    pub list_version_date: Option<NaiveDate>,
    pub list_available: bool,
    pub list_stale: bool,
    /// `not_screened` (no list), `clear`, `review_pending`, `confirmed`.
    pub screening: &'static str,
    pub open_hits: i64,
    pub confirmed_hits: i64,
    /// Sanctions block (applies to every guarded action).
    pub sanctions_block: Option<Block>,
    pub country: CountryStatus,
}

#[derive(Debug, Clone, Serialize)]
pub struct CountryStatus {
    pub blocked_countries: Vec<String>,
    /// Blocked codes the lead's subjects have.
    pub found: Vec<String>,
    /// Of those, the codes no lift covers.
    pub blocking: Vec<String>,
    pub lift: Option<CountryOverride>,
}

pub async fn lead_status(
    state: &AppState,
    lead_id: Uuid,
) -> Result<LeadSanctionsStatus, sqlx::Error> {
    let list = super::store::list_status(&state.db).await?;
    let scope = Scope::lead(lead_id).expand(&state.db).await?;
    let (open_hits, confirmed_hits) = hit_counts(&state.db, &scope).await?;
    let blocked = policy::blocked_countries(&state.db).await?;
    let countries = scope_countries(&state.db, &scope).await?;
    let overrides =
        policy::active_overrides(&state.db, &scope.lead_ids, &scope.patient_ids).await?;
    let evaluation = policy::evaluate_countries(&countries, &blocked, &overrides);
    let sanctions_block = if confirmed_hits > 0 {
        Some(Block::sanctions(true))
    } else if open_hits > 0 {
        Some(Block::sanctions(false))
    } else {
        None
    };
    Ok(LeadSanctionsStatus {
        lead_id,
        list_version_date: list.active.as_ref().map(|version| version.list_date),
        list_available: list.active.is_some(),
        list_stale: list.stale,
        screening: if confirmed_hits > 0 {
            "confirmed"
        } else if open_hits > 0 {
            "review_pending"
        } else if list.active.is_some() {
            "clear"
        } else {
            "not_screened"
        },
        open_hits,
        confirmed_hits,
        sanctions_block,
        country: CountryStatus {
            blocked_countries: blocked,
            found: evaluation.found,
            blocking: evaluation.blocking,
            lift: overrides.into_iter().next(),
        },
    })
}

/// A flag for the leads list.
#[derive(Debug, Clone, Serialize)]
pub struct LeadFlag {
    pub lead_id: Uuid,
    /// `confirmed`, `review_pending`, `blocked_country` or `country_lifted`.
    pub flag: &'static str,
}

/// Flags of all open leads with a sanctions or country block, one per lead
/// for the leads list (a sanctions flag wins over the country's).
pub async fn lead_flags(state: &AppState) -> Result<Vec<LeadFlag>, sqlx::Error> {
    let mut flags = sanctions_flags(state).await?;
    let flagged: Vec<Uuid> = flags.iter().map(|flag| flag.lead_id).collect();
    flags.extend(
        country_flags(state)
            .await?
            .into_iter()
            .filter(|flag| !flagged.contains(&flag.lead_id)),
    );
    Ok(flags)
}

/// The sanctions flag of every lead with an open or confirmed hit.
async fn sanctions_flags(state: &AppState) -> Result<Vec<LeadFlag>, sqlx::Error> {
    let mut flags: Vec<LeadFlag> = Vec::new();
    let rows = sqlx::query(
        r#"SELECT h.lead_id,
                  bool_or(h.status = 'confirmed') AS confirmed,
                  bool_or(h.status = 'open') AS open
           FROM sanctions_hits h
           WHERE h.lead_id IS NOT NULL AND h.status IN ('open', 'confirmed')
           GROUP BY h.lead_id"#,
    )
    .fetch_all(&state.db)
    .await?;
    for row in rows {
        let lead_id: Uuid = row.try_get("lead_id")?;
        let confirmed: bool = row
            .try_get::<Option<bool>, _>("confirmed")?
            .unwrap_or(false);
        flags.push(LeadFlag {
            lead_id,
            flag: if confirmed {
                "confirmed"
            } else {
                "review_pending"
            },
        });
    }
    Ok(flags)
}

/// The country flag (`blocked_country` / `country_lifted`) of every open
/// lead a blocked country concerns — also of a lead with a sanctions hit:
/// the CEO's «Страны» tab lists it and the country block is lifted on its
/// own (QA 2026-10-11 A-38a).
pub async fn country_flags(state: &AppState) -> Result<Vec<LeadFlag>, sqlx::Error> {
    let mut flags: Vec<LeadFlag> = Vec::new();
    let blocked = policy::blocked_countries(&state.db).await?;
    if blocked.is_empty() {
        return Ok(flags);
    }
    let open_leads: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT id FROM leads
           WHERE qualification_status NOT IN ('converted', 'deleted')
             AND COALESCE(failed_outcome_status, 'none') <> 'delete_anonymized'"#,
    )
    .fetch_all(&state.db)
    .await?;
    let leads = screening::load_leads_subjects(&state.db, &open_leads).await?;
    let lead_ids: Vec<Uuid> = leads.iter().map(|lead| lead.lead_id).collect();
    let overrides = policy::active_overrides(&state.db, &lead_ids, &[]).await?;
    for lead in leads {
        let mut countries: Vec<String> = Vec::new();
        for subject in &lead.subjects {
            for code in subject.countries() {
                if !countries.contains(&code) {
                    countries.push(code);
                }
            }
        }
        let lead_overrides: Vec<CountryOverride> = overrides
            .iter()
            .filter(|lift| lift.lead_id == Some(lead.lead_id))
            .cloned()
            .collect();
        let evaluation = policy::evaluate_countries(&countries, &blocked, &lead_overrides);
        if !evaluation.blocking.is_empty() {
            flags.push(LeadFlag {
                lead_id: lead.lead_id,
                flag: "blocked_country",
            });
        } else if !evaluation.found.is_empty() {
            flags.push(LeadFlag {
                lead_id: lead.lead_id,
                flag: "country_lifted",
            });
        }
    }
    Ok(flags)
}

/// A patient a blocked country concerns, for the CEO's «Страны» tab.
#[derive(Debug, Clone, Serialize)]
pub struct PatientCountryFlag {
    pub patient_id: Uuid,
    /// `blocked_country` or `country_lifted`.
    pub flag: &'static str,
    pub found: Vec<String>,
    pub blocking: Vec<String>,
    pub lift: Option<CountryOverride>,
    /// Who carries the found countries: the patient, a paying relation or
    /// payer organisation, a payer contact, a paying patient record or a
    /// subject of the patient's lead.
    pub subjects: Vec<CountrySubject>,
}

/// Every active or inactive patient a blocked country concerns (2026-10-12):
/// the patient's own citizenships and residence, those of the relations that
/// pay or receive the invoices and of the payer contacts of its orders and
/// invoices, and — as the gate expands a patient's scope ([`Scope::expand`])
/// — those of the leads the patient came from. A lift for the patient or for
/// one of those leads counts. Open leads are listed by [`country_flags`]; a
/// prospective patient is covered by its lead.
pub async fn patient_country_flags(
    state: &AppState,
) -> Result<Vec<PatientCountryFlag>, sqlx::Error> {
    let blocked = policy::blocked_countries(&state.db).await?;
    if blocked.is_empty() {
        return Ok(Vec::new());
    }
    let patient_ids: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT id FROM patients
           WHERE lifecycle_status IN ('active', 'inactive')
             AND NOT COALESCE(legal_status ? 'anonymized_at', false)
           ORDER BY last_name, first_name, id"#,
    )
    .fetch_all(&state.db)
    .await?;
    if patient_ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut subjects = screening::load_patients_subjects(&state.db, &patient_ids).await?;
    let lead_rows: Vec<(Uuid, Option<Uuid>, Option<Uuid>)> = sqlx::query_as(
        r#"SELECT id, converted_patient_id, prospect_patient_id
           FROM leads
           WHERE converted_patient_id = ANY($1) OR prospect_patient_id = ANY($1)"#,
    )
    .bind(&patient_ids)
    .fetch_all(&state.db)
    .await?;
    let lead_ids: Vec<Uuid> = lead_rows.iter().map(|(id, _, _)| *id).collect();
    let lead_subjects: Vec<(Uuid, Vec<SubjectRecord>)> =
        screening::load_leads_subjects(&state.db, &lead_ids)
            .await?
            .into_iter()
            .map(|lead| (lead.lead_id, lead.subjects))
            .collect();
    let overrides = policy::active_overrides(&state.db, &lead_ids, &patient_ids).await?;
    let mut paying = paying_patients_by_patient(&state.db, &patient_ids).await?;
    let mut flags = Vec::new();
    for patient_id in patient_ids {
        let own_leads: Vec<Uuid> = lead_rows
            .iter()
            .filter(|(_, converted, prospect)| {
                *converted == Some(patient_id) || *prospect == Some(patient_id)
            })
            .map(|(lead_id, _, _)| *lead_id)
            .collect();
        let mut countries: Vec<String> = Vec::new();
        let patient_subjects = subjects.remove(&patient_id).unwrap_or_default();
        // The patient records that pay for the patient.
        let payer_subjects =
            payer_patient_subjects(&state.db, &paying.remove(&patient_id).unwrap_or_default())
                .await?;
        let own_lead_subjects: Vec<&SubjectRecord> = lead_subjects
            .iter()
            .filter(|(lead_id, _)| own_leads.contains(lead_id))
            .flat_map(|(_, records)| records.iter())
            .collect();
        for code in patient_subjects
            .iter()
            .chain(own_lead_subjects.iter().copied())
            .chain(payer_subjects.iter())
            .flat_map(SubjectRecord::countries)
        {
            if !countries.contains(&code) {
                countries.push(code);
            }
        }
        let patient_overrides: Vec<CountryOverride> = overrides
            .iter()
            .filter(|lift| {
                lift.patient_id == Some(patient_id)
                    || lift
                        .lead_id
                        .is_some_and(|lead_id| own_leads.contains(&lead_id))
            })
            .cloned()
            .collect();
        let evaluation = policy::evaluate_countries(&countries, &blocked, &patient_overrides);
        if evaluation.found.is_empty() {
            continue;
        }
        let found = &evaluation.found;
        let mut country_subjects: Vec<CountrySubject> = Vec::new();
        for record in &patient_subjects {
            country_subjects.extend(country_subject(record, record.kind.as_str(), found));
        }
        for record in &payer_subjects {
            country_subjects.extend(country_subject(record, "paying_patient", found));
        }
        for record in own_lead_subjects {
            // The lead's patient is the patient: named once.
            if record.kind == screening::SubjectKind::LeadPatient
                && country_subjects
                    .iter()
                    .any(|subject| subject.kind == "patient")
            {
                continue;
            }
            country_subjects.extend(country_subject(record, record.kind.as_str(), found));
        }
        flags.push(PatientCountryFlag {
            patient_id,
            flag: if evaluation.blocking.is_empty() {
                "country_lifted"
            } else {
                "blocked_country"
            },
            found: evaluation.found.clone(),
            blocking: evaluation.blocking,
            lift: patient_overrides.into_iter().next(),
            subjects: country_subjects,
        });
    }
    Ok(flags)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "11111111-2222-3333-4444-555555555555";

    fn uuid() -> Uuid {
        Uuid::parse_str(ID).unwrap()
    }

    fn post(path: &str) -> Option<(Target, Rule)> {
        classify(&Method::POST, &path.replace("{id}", ID))
    }

    #[test]
    fn a_percent_encoded_path_is_classified_like_the_plain_one() {
        // `%31` = `1`, `%2D` = `-`, `%63` = `c`.
        let encoded = ID.replacen('1', "%31", 1).replacen('-', "%2D", 1);
        for path in [
            "/leads/{id}/qualify",
            "/leads/{id}/convert",
            "/api/v1/leads/{id}/wizard-convert",
            "/orders/{id}/status",
            "/orders/{id}",
            "/patients/{id}/order-intakes",
            "/framework-contracts/{id}/status",
            "/quotes/{id}/status",
            "/documents/{id}/signature-requests",
            "/documents/{id}/mark-signed",
            // Unguarded routes stay unguarded.
            "/orders/{id}/payer",
            "/orders/{id}/external-invoices",
            "/framework-contracts/{id}/terminate",
            "/leads/{id}/update",
        ] {
            let plain = route(&Method::POST, &path.replace("{id}", ID));
            assert_eq!(
                route(&Method::POST, &path.replace("{id}", &encoded)),
                plain,
                "{path}"
            );
            // A trailing slash changes nothing.
            assert_eq!(
                route(&Method::POST, &format!("{}/", path.replace("{id}", ID))),
                plain,
                "{path}/"
            );
        }
        assert_eq!(
            route(&Method::POST, &format!("/leads/{encoded}/convert")),
            Ok(Some((
                Target::Lead(uuid()),
                Rule::Always(GateAction::QualifyOrConvert)
            )))
        );
        assert_eq!(
            route(&Method::POST, &format!("/leads/{ID}/%63onvert")),
            route(&Method::POST, &format!("/leads/{ID}/convert"))
        );
        assert_eq!(
            route(&Method::POST, &format!("/%61pi/v1/leads/{encoded}/convert")),
            route(&Method::POST, &format!("/leads/{ID}/convert"))
        );
        // An encoded literal never moves a guarded request into an open arm.
        assert_eq!(
            route(&Method::POST, &format!("/orders/{ID}/%70ayer")),
            Ok(Some((
                Target::Order(uuid()),
                Rule::Always(GateAction::OrderContractWork)
            )))
        );
    }

    #[test]
    fn a_malformed_id_on_a_guarded_route_is_refused() {
        for path in [
            "/leads/not-an-id/convert",
            "/leads/%ZZ/qualify",
            "/leads/11111111-2222-3333-4444-55555555555%2F/convert",
            "/orders/not-an-id/status",
            "/orders/not-an-id",
            "/patients/x/order-intakes",
            "/framework-contracts/x/status",
            "/quotes/x/status",
            "/documents/x/paper-signature",
        ] {
            assert_eq!(route(&Method::POST, path), Err(MalformedId), "{path}");
            assert_eq!(classify(&Method::POST, path), None, "{path}");
        }
        // Unguarded shapes and methods are left to the handler.
        for path in [
            "/orders/x/payer",
            "/orders/x/external-invoices",
            "/framework-contracts/x/terminate",
            "/leads/x/update",
        ] {
            assert_eq!(route(&Method::POST, path), Ok(None), "{path}");
        }
        assert_eq!(route(&Method::GET, "/orders/debt-management"), Ok(None));
        assert_eq!(route(&Method::DELETE, "/orders/x"), Ok(None));
    }

    #[test]
    fn percent_decoding_matches_the_router() {
        assert_eq!(percent_decode("%31a%2d"), "1a-");
        assert_eq!(percent_decode("a%2Fb"), "a/b");
        assert_eq!(percent_decode("%zz%4"), "%zz%4");
        // Invalid UTF-8 stays as sent.
        assert_eq!(percent_decode("%ff"), "%ff");
        assert_eq!(
            decoded_segments("/api/v1/leads/%31/x/"),
            vec!["leads", "1", "x"]
        );
    }

    #[test]
    fn qualification_and_conversion_are_guarded() {
        assert_eq!(
            post("/leads/{id}/qualify"),
            Some((Target::Lead(uuid()), Rule::LeadQualify))
        );
        assert_eq!(
            post("/api/v1/leads/{id}/convert"),
            Some((
                Target::Lead(uuid()),
                Rule::Always(GateAction::QualifyOrConvert)
            ))
        );
        assert_eq!(
            post("/leads/{id}/wizard-convert"),
            Some((
                Target::Lead(uuid()),
                Rule::Always(GateAction::QualifyOrConvert)
            ))
        );
        // Editing a lead, its prospect and its failed flow stay open.
        assert_eq!(post("/leads/{id}/update"), None);
        assert_eq!(post("/leads/{id}/failed-flow"), None);
        assert_eq!(
            classify(&Method::GET, &format!("/leads/{ID}/qualify")),
            None
        );
    }

    #[test]
    fn countersignature_routes_are_guarded() {
        assert_eq!(
            post("/orders/{id}/commercial-basis"),
            Some((Target::Order(uuid()), Rule::OrderCommercialBasis))
        );
        assert_eq!(
            post("/framework-contracts/{id}/status"),
            Some((Target::Contract(uuid()), Rule::ContractStatus))
        );
        assert_eq!(
            post("/framework-contracts"),
            Some((Target::BodySubjects, Rule::ContractStatus))
        );
        assert_eq!(
            post("/signature-packages"),
            Some((Target::BodyDocuments, Rule::SignatureRequest))
        );
        assert_eq!(
            post("/documents/{id}/signature-requests"),
            Some((Target::Document(uuid()), Rule::SignatureRequest))
        );
        // A signature on paper: the scan is multipart, the document decides.
        assert_eq!(
            post("/documents/{id}/paper-signature"),
            Some((Target::Document(uuid()), Rule::PaperSignature))
        );
        // A signature confirmed by staff follows the same rule.
        assert_eq!(
            post("/documents/{id}/mark-signed"),
            Some((Target::Document(uuid()), Rule::PaperSignature))
        );
        // Accepting a signature review promotes the result and applies legal effects.
        assert_eq!(
            post("/document-signature-requests/{id}/resolve-review"),
            Some((
                Target::SignatureRequest(uuid()),
                Rule::SignatureReviewResolve
            ))
        );
        assert_eq!(
            Rule::SignatureReviewResolve.action(&json!({"decision": "accept"})),
            Some(GateAction::OrderContractWork)
        );
        assert_eq!(
            Rule::SignatureReviewResolve.action(&json!({"decision": "reject"})),
            None
        );
        assert!(!Rule::PaperSignature.needs_body());
        // The DSGVO consent and the identity document are never held (owner 2026-10-10).
        assert!(exempt_from_sanctions_hold(Some("dsgvo"), None, "consent"));
        assert!(exempt_from_sanctions_hold(Some("identity"), None, ""));
        assert!(exempt_from_sanctions_hold(None, None, "Passport"));
        assert!(!exempt_from_sanctions_hold(
            None,
            None,
            "framework_contract"
        ));
        assert!(!exempt_from_sanctions_hold(
            Some("confidentiality_release"),
            None,
            "consent"
        ));
        // Unsigned, the consent has no kind yet: its template or type tells
        // (QA 2026-10-10, the wizard's "Einverständniserklärung zur
        // Datenübermittlung").
        assert!(exempt_from_sanctions_hold(
            None,
            Some("privacy_consents"),
            "privacy_consents"
        ));
        assert!(exempt_from_sanctions_hold(None, None, "privacy_consents"));
        assert!(exempt_from_sanctions_hold(
            Some(""),
            Some("consent_data_release"),
            ""
        ));
        assert!(!exempt_from_sanctions_hold(
            None,
            Some("patient_form"),
            "privacy_consents"
        ));
        assert!(!exempt_from_sanctions_hold(
            None,
            Some("confidentiality_release"),
            ""
        ));
        // Another person's identity document is not the lead's own.
        assert!(!exempt_from_sanctions_hold(None, None, "payer_identity"));
        assert_eq!(
            Rule::PaperSignature.action(&Value::Null),
            Some(GateAction::OrderContractWork)
        );
    }

    #[test]
    fn order_and_contract_work_is_guarded_but_winding_down_is_not() {
        for path in [
            "/orders/{id}/phase",
            "/orders/{id}/leistungen",
            "/orders/{id}/leistungen/{id}/deliver",
            "/orders/{id}/quotes",
            "/orders/{id}/amendments",
            "/framework-contracts/{id}/contracting-party",
        ] {
            assert!(
                matches!(
                    post(path),
                    Some((_, Rule::Always(GateAction::OrderContractWork)))
                ),
                "{path}"
            );
        }
        assert_eq!(
            post("/orders"),
            Some((
                Target::BodySubjects,
                Rule::Always(GateAction::OrderContractWork)
            ))
        );
        assert_eq!(
            post("/patients/{id}/order-intakes"),
            Some((
                Target::Patient(uuid()),
                Rule::Always(GateAction::OrderContractWork)
            ))
        );
        for path in [
            "/orders/{id}/external-invoices",
            "/orders/{id}/external-invoices/{id}/update",
            "/orders/{id}/debt-management",
            "/orders/{id}/ungroup",
            "/orders/{id}/leistungen/{id}/cancel",
            "/framework-contracts/{id}/terminate",
            // Correcting the payer while a hit is open (QA 2026-10-12): the
            // hold stays with the open hit, the new data is screened.
            "/orders/{id}/payer",
        ] {
            assert_eq!(post(path), None, "{path}");
        }
        assert_eq!(classify(&Method::DELETE, &format!("/quotes/{ID}")), None);
        assert_eq!(
            classify(&Method::DELETE, &format!("/framework-contracts/{ID}")),
            None
        );
        assert_eq!(post("/patients/{id}/update"), None);
    }

    #[test]
    fn body_rules_pick_the_action() {
        assert_eq!(
            Rule::LeadQualify.action(&json!({"status": "qualified"})),
            Some(GateAction::QualifyOrConvert)
        );
        assert_eq!(
            Rule::LeadQualify.action(&json!({"status": "not_qualified"})),
            None
        );
        assert_eq!(
            Rule::OrderStatus.action(&json!({"status": "cancelled"})),
            None
        );
        assert_eq!(
            Rule::OrderStatus.action(&json!({"status": "active"})),
            Some(GateAction::OrderContractWork)
        );
        assert_eq!(
            Rule::OrderCommercialBasis.action(&json!({"signed_agency": true})),
            Some(GateAction::AgencyCountersign)
        );
        assert_eq!(
            Rule::OrderCommercialBasis.action(&json!({"total_estimated": "100"})),
            Some(GateAction::OrderContractWork)
        );
        assert_eq!(
            Rule::ContractStatus.action(&json!({"status": "signed"})),
            Some(GateAction::AgencyCountersign)
        );
        assert_eq!(
            Rule::QuoteStatus.action(&json!({"status": "rejected"})),
            None
        );
        assert_eq!(
            Rule::QuoteStatus.action(&json!({"status": "accepted"})),
            Some(GateAction::OrderContractWork)
        );
        assert_eq!(
            Rule::SignatureRequest
                .action(&json!({"signers": [{"role": "client"}, {"role": "agency"}]})),
            Some(GateAction::AgencyCountersign)
        );
        assert_eq!(
            Rule::SignatureRequest.action(&json!({"signers": [{"role": "client"}]})),
            Some(GateAction::OrderContractWork)
        );
    }

    #[test]
    fn paper_signature_of_a_patient_side_document_is_not_the_countersignature() {
        // Contract documents and the agency's documents of an order are.
        assert!(paper_signature_countersigns(
            false,
            Some("framework_contract"),
            None,
            "framework_contract"
        ));
        assert!(paper_signature_countersigns(
            false,
            None,
            None,
            "cost_coverage_declaration"
        ));
        assert!(paper_signature_countersigns(true, None, None, "other"));
        // The client's own signature of the patient form or a consent is
        // other work, also when the document names the lead's order.
        assert!(!paper_signature_countersigns(
            true,
            Some("lead_self_disclosure"),
            None,
            "lead_self_disclosure"
        ));
        assert!(!paper_signature_countersigns(
            true,
            Some("privacy_consents"),
            Some("dsgvo"),
            "privacy_consents"
        ));
        assert!(!paper_signature_countersigns(
            false,
            Some("confidentiality_release"),
            None,
            "confidentiality_release"
        ));
    }

    #[test]
    fn block_responses_carry_a_code_and_the_countries() {
        let block = Block::country(vec!["BY".into(), "RU".into()]);
        assert_eq!(block.code, "blocked_country");
        assert!(block.message.contains("BY, RU"));
        assert!(Block::sanctions(true).permanent);
        assert!(!Block::sanctions(false).permanent);
        assert_eq!(Block::sanctions(false).code, "sanctions_review_pending");
    }
}
