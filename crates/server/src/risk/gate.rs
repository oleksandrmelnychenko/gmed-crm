//! The risk gate (contract 5): a lead whose assessment is level ≥ 2 and not
//! released — or that staff rejected — waits for the staff decision before
//! qualification, conversion, the documents for signature (the DSGVO consent
//! stays signable, else the 14-day retention purges held leads, and the
//! identity document stays confirmable — owner decision 2026-10-10), the agency
//! countersignature of a framework contract or an order and the payer's
//! signature package. At level 3 the payer's link waits too, unless staff
//! requested block D. Drafting (orders, quotes, prepare) stays open; nothing
//! is ever rejected or cancelled by the gate (P1).
//!
//! The gate first reassesses the lead (cause `gate`); a lead that is neither
//! started nor grandfathered is started by its first gated call, so a lead
//! staff work without a cabinet submit is scored too. It is one middleware
//! on the protected router, right after the sanctions gate, and reuses its
//! route map ([`crate::sanctions::gate::classify`]).

use axum::{
    Json,
    body::Body,
    extract::{Request, State},
    http::{Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use super::store::{self, Cause};
use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::sanctions::gate::{
    self as sanctions_gate, GateAction, MalformedId, Rule, Scope, Target,
};
use crate::state::AppState;

/// Largest JSON body the gate reads (the axum default limit).
const MAX_GATE_BODY: usize = 2 * 1024 * 1024;

pub const ERROR_CODE: &str = "risk_review_required";

/// A route the risk gate guards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RiskRoute {
    /// A route of the sanctions gate's map, judged by its rule.
    Mapped(Target, Rule),
    /// `POST /leads/{id}/payer-signature-package/send`.
    PayerPackageSend(Uuid),
    /// `POST /leads/{id}/payer-link` (level 3 only, unless D was requested).
    PayerLink(Uuid),
}

/// Maps a request to the risk gate; `None` = not guarded. A guarded route with
/// a malformed id is `None` here; the middleware uses [`route`], which refuses
/// it.
#[cfg(test)]
pub fn classify(method: &Method, path: &str) -> Option<RiskRoute> {
    route(method, path).ok().flatten()
}

/// [`classify`] on the percent-decoded path (what the handler's `Path<Uuid>`
/// sees); a guarded route whose id is no UUID is refused, not passed.
pub fn route(method: &Method, path: &str) -> Result<Option<RiskRoute>, MalformedId> {
    if *method != Method::POST {
        return Ok(None);
    }
    let decoded = sanctions_gate::decoded_segments(path);
    let segments: Vec<&str> = decoded.iter().map(String::as_str).collect();
    let id = |value: &str| Uuid::parse_str(value).map_err(|_| MalformedId);
    match segments.as_slice() {
        ["leads", lead, "payer-signature-package", "send"] => {
            return Ok(Some(RiskRoute::PayerPackageSend(id(lead)?)));
        }
        ["leads", lead, "payer-link"] => {
            return Ok(Some(RiskRoute::PayerLink(id(lead)?)));
        }
        // A signature confirmed by staff is a paper signature too (QA 2026-10-10);
        // the DSGVO consent and the identity document stay open here
        // (`document_leads`). The sanctions
        // gate maps the route itself (same rule as `paper-signature`).
        ["documents", document, "mark-signed"] => {
            return Ok(Some(RiskRoute::Mapped(
                Target::Document(id(document)?),
                Rule::PaperSignature,
            )));
        }
        _ => {}
    }
    let Some((target, rule)) = sanctions_gate::route(method, path)? else {
        return Ok(None);
    };
    let guarded = matches!(
        rule,
        Rule::LeadQualify
            | Rule::Always(GateAction::QualifyOrConvert)
            | Rule::SignatureRequest
            | Rule::PaperSignature
            | Rule::SignatureReviewResolve
            | Rule::ContractStatus
            | Rule::OrderCommercialBasis
            | Rule::OrderIntake
    );
    Ok(guarded.then_some(RiskRoute::Mapped(target, rule)))
}

impl RiskRoute {
    fn needs_body(self) -> bool {
        match self {
            RiskRoute::Mapped(target, rule) => {
                !matches!(rule, Rule::Always(_) | Rule::PaperSignature)
                    || matches!(target, Target::BodySubjects | Target::BodyDocuments)
            }
            _ => false,
        }
    }

    /// Whether the request is a guarded action at all (body rules).
    fn applies(self, body: &Value) -> bool {
        match self {
            RiskRoute::Mapped(_, rule @ (Rule::LeadQualify | Rule::Always(_))) => {
                rule.action(body) == Some(GateAction::QualifyOrConvert)
            }
            RiskRoute::Mapped(
                _,
                rule @ (Rule::ContractStatus | Rule::OrderCommercialBasis | Rule::OrderIntake),
            ) => rule.action(body) == Some(GateAction::AgencyCountersign),
            RiskRoute::Mapped(_, Rule::SignatureReviewResolve) => {
                body.get("decision").and_then(Value::as_str) == Some("accept")
            }
            _ => true,
        }
    }
}

/// The leads of documents that are neither the DSGVO consent nor the identity
/// document (owner decision 2026-10-10: both stay open while staff decide).
/// Unsigned, a document has no compliance kind yet; its template or type
/// tells ([`crate::routes::documents::is_dsgvo_consent_or_identity_document`]).
async fn document_leads(db: &gmed_db::DbPool, document_ids: &[Uuid]) -> Result<Scope, sqlx::Error> {
    let mut scope = Scope::default();
    if document_ids.is_empty() {
        return Ok(scope);
    }
    let rows = sqlx::query(
        r#"SELECT d.lead_id, o.source_lead_id, d.patient_id, o.patient_id AS order_patient_id,
                  d.compliance_kind, d.generated_template_id, COALESCE(d.art, '') AS art
           FROM documents d
           LEFT JOIN orders o ON o.id = d.order_id
           WHERE d.id = ANY($1)"#,
    )
    .bind(document_ids)
    .fetch_all(db)
    .await?;
    for row in rows {
        let compliance_kind: Option<String> = row.try_get("compliance_kind")?;
        let template: Option<String> = row.try_get("generated_template_id")?;
        let art: String = row.try_get("art")?;
        if crate::routes::documents::is_dsgvo_consent_or_identity_document(
            compliance_kind.as_deref(),
            template.as_deref(),
            &art,
        ) {
            continue;
        }
        for column in ["lead_id", "source_lead_id"] {
            if let Some(id) = row.try_get::<Option<Uuid>, _>(column)?
                && !scope.lead_ids.contains(&id)
            {
                scope.lead_ids.push(id);
            }
        }
        for column in ["patient_id", "order_patient_id"] {
            if let Some(id) = row.try_get::<Option<Uuid>, _>(column)?
                && !scope.patient_ids.contains(&id)
            {
                scope.patient_ids.push(id);
            }
        }
    }
    Ok(scope)
}

async fn scope_of(
    state: &AppState,
    route: RiskRoute,
    body: &Value,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let scope = match route {
        RiskRoute::PayerPackageSend(lead) | RiskRoute::PayerLink(lead) => Scope::lead(lead),
        RiskRoute::Mapped(Target::Document(document), _) => {
            document_leads(&state.db, &[document]).await?
        }
        RiskRoute::Mapped(Target::SignatureRequest(request_id), _) => {
            let ids = sanctions_gate::signature_request_document_ids(&state.db, request_id).await?;
            document_leads(&state.db, &ids).await?
        }
        RiskRoute::Mapped(Target::BodyDocuments, _) => {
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
            document_leads(&state.db, &ids).await?
        }
        RiskRoute::Mapped(target, _) => {
            sanctions_gate::resolve_scope(&state.db, target, body).await?
        }
    };
    if scope.is_empty() {
        return Ok(Vec::new());
    }
    // The open lead of a patient (repeat intake) and the lead a patient came
    // from count too.
    let scope = scope.expand(&state.db).await?;
    // Deleted leads are never held.
    let leads: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM leads WHERE id = ANY($1) AND qualification_status <> 'deleted' ORDER BY id",
    )
    .bind(&scope.lead_ids)
    .fetch_all(&state.db)
    .await?;
    Ok(leads)
}

/// Whether the assessment of `lead_id` holds `route` (after starting or
/// reassessing it).
pub async fn holds(
    state: &AppState,
    lead_id: Uuid,
    route: RiskRoute,
    actor: Option<Uuid>,
    may_start: bool,
) -> Result<bool, sqlx::Error> {
    // A converted lead is frozen: new triggers from its old data (a passport that
    // expired since) would void a release nobody can renew (QA 2026-10-30).
    let converted: bool =
        sqlx::query_scalar("SELECT converted_patient_id IS NOT NULL FROM leads WHERE id = $1")
            .bind(lead_id)
            .fetch_optional(&state.db)
            .await?
            .unwrap_or(false);
    let mut tx = state.db.begin().await?;
    // A read-only caller starts nothing: its write is refused by the handler
    // anyway, and the log would name it as the one who started the
    // assessment (release QA E F-5).
    let assessment = if converted || !may_start {
        store::load(&mut tx, lead_id).await?
    } else {
        store::ensure_started(&mut tx, lead_id, Cause::Gate, actor).await?
    };
    tx.commit().await?;
    let Some(assessment) = assessment else {
        return Ok(false);
    };
    Ok(match route {
        RiskRoute::PayerLink(_) => assessment.holds_payer_link(),
        _ => assessment.holds(),
    })
}

/// The refusal; after a reject it says so (QA 2026-10-10: it still read
/// "waits for a staff decision").
fn blocked(rejected: bool) -> Response {
    let message = if rejected {
        "The risk assessment of this lead was rejected"
    } else {
        "The risk assessment of this lead waits for a staff decision"
    };
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": ERROR_CODE,
            "code": ERROR_CODE,
            "message": message,
            "rejected": rejected,
        })),
    )
        .into_response()
}

/// Pre-check whether `auth` has base staff capability to reach `risk_route`
/// so unauthorized roles (e.g. `ItAdmin`, `CeoAssistant`, `Interpreter`) get
/// `403 Forbidden` from the handler without probing AML/risk status or
/// mutating state via `ensure_started` (RBAC-06).
fn caller_may_reach_risk_route(auth: &AuthUser, risk_route: RiskRoute) -> bool {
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
    match risk_route {
        RiskRoute::PayerPackageSend(_) | RiskRoute::PayerLink(_) => {
            auth.can_any(&[C::LeadsEdit, C::LeadsConvert])
        }
        RiskRoute::Mapped(target, rule) => match target {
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
            Target::Document(_) | Target::BodyDocuments | Target::SignatureRequest(_) => auth
                .can_any(&[
                    C::DocumentsUpload,
                    C::DocumentsManage,
                    C::DocumentsIntake,
                    C::LeadsEdit,
                    C::OrdersEdit,
                    C::ContractsEdit,
                ]),
        },
    }
}

/// Defense-in-depth risk gate for accepting a signature review
/// (`POST /document-signature-requests/{id}/resolve-review` with `decision = "accept"`).
pub(crate) async fn check_signature_review_accept(
    state: &AppState,
    request_id: Uuid,
    actor: Option<Uuid>,
    may_start: bool,
) -> Result<Option<Response>, sqlx::Error> {
    let route = RiskRoute::Mapped(
        Target::SignatureRequest(request_id),
        Rule::SignatureReviewResolve,
    );
    let mut held = Vec::new();
    for lead_id in scope_of(state, route, &Value::Null).await? {
        if holds(state, lead_id, route, actor, may_start).await? {
            held.push(lead_id);
        }
    }
    if held.is_empty() {
        return Ok(None);
    }
    let rejected = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM lead_risk_assessments WHERE lead_id = ANY($1) AND status = $2)",
    )
    .bind(&held)
    .bind(store::STATUS_REJECTED)
    .fetch_one(&state.db)
    .await
    .unwrap_or(false);
    Ok(Some(blocked(rejected)))
}

/// Middleware on the protected router (after the sanctions gate).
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
    let route = match route(request.method(), request.uri().path()) {
        Ok(Some(route)) => route,
        Ok(None) => return next.run(request).await,
        Err(malformed) => return malformed.response(),
    };
    if let Some(ref auth) = auth_snapshot
        && !caller_may_reach_risk_route(auth, route)
    {
        return next.run(request).await;
    }
    let (request, body) = if route.needs_body() {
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
    if !route.applies(&body) {
        return next.run(request).await;
    }
    // Detailed representative validation belongs to authorized handlers and
    // their write transactions, so missing identity fields are not disclosed
    // before the caller's role and subject access have been checked.
    let actor = request
        .extensions()
        .get::<AuthUser>()
        .map(|auth| auth.user_id);
    // The CEO assistant reads everything and changes nothing (owner
    // 2026-10-11): its calls never start an assessment.
    let may_start = !request
        .extensions()
        .get::<AuthUser>()
        .is_some_and(|auth| auth.role == gmed_domain::role::Role::CeoAssistant);
    let outcome = async {
        let mut held = Vec::new();
        for lead_id in scope_of(&state, route, &body).await? {
            if holds(&state, lead_id, route, actor, may_start).await? {
                held.push(lead_id);
            }
        }
        Ok::<_, sqlx::Error>(held)
    }
    .await;
    match outcome {
        Ok(held) if held.is_empty() => next.run(request).await,
        Ok(held) => {
            state.audit_sender.try_send(audit::domain_event(
                "risk_gate_blocked",
                actor,
                "lead",
                held.first().copied(),
                json!({
                    "path": request.uri().path(),
                    "method": request.method().as_str(),
                    "lead_ids": held,
                }),
            ));
            let rejected = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (SELECT 1 FROM lead_risk_assessments WHERE lead_id = ANY($1) AND status = $2)",
            )
            .bind(&held)
            .bind(store::STATUS_REJECTED)
            .fetch_one(&state.db)
            .await
            .unwrap_or(false);
            blocked(rejected)
        }
        Err(error) => {
            tracing::error!(error = %error, "Risk gate could not evaluate a request");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({
                    "error": "risk_gate_unavailable",
                    "message": "The risk assessment is unavailable; try again",
                })),
            )
                .into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "11111111-2222-3333-4444-555555555555";

    fn post(path: &str) -> Option<RiskRoute> {
        classify(&Method::POST, &path.replace("{id}", ID))
    }

    #[test]
    fn the_guarded_routes_are_pinned() {
        let id = Uuid::parse_str(ID).unwrap();
        for path in [
            "/leads/{id}/qualify",
            "/leads/{id}/convert",
            "/api/v1/leads/{id}/wizard-convert",
            "/signature-packages",
            "/documents/{id}/signature-requests",
            "/documents/{id}/paper-signature",
            "/documents/{id}/mark-signed",
            "/document-signature-requests/{id}/resolve-review",
            "/framework-contracts/{id}/status",
            "/framework-contracts",
            "/orders/{id}/commercial-basis",
        ] {
            assert!(post(path).is_some(), "{path}");
        }
        assert_eq!(
            post("/leads/{id}/payer-signature-package/send"),
            Some(RiskRoute::PayerPackageSend(id))
        );
        assert_eq!(
            post("/leads/{id}/payer-link"),
            Some(RiskRoute::PayerLink(id))
        );
        // Drafting stays open.
        for path in [
            "/orders",
            "/orders/{id}/quotes",
            "/orders/{id}/status",
            "/leads/{id}/payer-signature-package/prepare",
            "/leads/{id}/payer-link/revoke",
            "/leads/{id}/payer-link/manual-code",
            "/leads/{id}/update",
            "/framework-contracts/{id}/terminate",
        ] {
            assert_eq!(post(path), None, "{path}");
        }
        assert_eq!(
            classify(&Method::GET, &format!("/leads/{ID}/payer-link")),
            None
        );
    }

    #[test]
    fn a_percent_encoded_id_is_guarded_like_the_plain_one() {
        // `%31` = `1`, `%2D` = `-`, `%70` = `p`.
        let encoded = ID.replacen('1', "%31", 1).replacen('-', "%2D", 1);
        let id = Uuid::parse_str(ID).unwrap();
        for path in [
            "/leads/{id}/qualify",
            "/leads/{id}/convert",
            "/api/v1/leads/{id}/wizard-convert",
            "/leads/{id}/payer-signature-package/send",
            "/leads/{id}/payer-link",
            "/documents/{id}/signature-requests",
            "/documents/{id}/mark-signed",
            "/framework-contracts/{id}/status",
            "/orders/{id}/commercial-basis",
            // Drafting stays open.
            "/orders/{id}/quotes",
            "/leads/{id}/payer-link/revoke",
            "/framework-contracts/{id}/terminate",
        ] {
            assert_eq!(
                route(&Method::POST, &path.replace("{id}", &encoded)),
                route(&Method::POST, &path.replace("{id}", ID)),
                "{path}"
            );
        }
        assert_eq!(
            route(&Method::POST, &format!("/leads/{encoded}/payer-link")),
            Ok(Some(RiskRoute::PayerLink(id)))
        );
        assert_eq!(
            route(&Method::POST, &format!("/leads/{ID}/%70ayer-link")),
            Ok(Some(RiskRoute::PayerLink(id)))
        );
    }

    #[test]
    fn a_malformed_id_on_a_guarded_route_is_refused() {
        for path in [
            "/leads/x/convert",
            "/leads/x/payer-link",
            "/leads/%ZZ/payer-signature-package/send",
            "/documents/x/mark-signed",
            "/framework-contracts/x/status",
        ] {
            assert_eq!(route(&Method::POST, path), Err(MalformedId), "{path}");
            assert_eq!(classify(&Method::POST, path), None, "{path}");
        }
        for path in ["/leads/x/update", "/leads/x/payer-link/revoke"] {
            assert_eq!(route(&Method::POST, path), Ok(None), "{path}");
        }
        assert_eq!(route(&Method::GET, "/leads/x/payer-link"), Ok(None));
    }

    #[test]
    fn body_rules_decide_whether_the_gate_applies() {
        let qualify = post("/leads/{id}/qualify").unwrap();
        assert!(qualify.applies(&json!({"status": "qualified"})));
        assert!(!qualify.applies(&json!({"status": "not_qualified"})));
        let contract = post("/framework-contracts/{id}/status").unwrap();
        assert!(contract.applies(&json!({"status": "signed"})));
        assert!(!contract.applies(&json!({"status": "sent"})));
        let order = post("/orders/{id}/commercial-basis").unwrap();
        assert!(order.applies(&json!({"signed_agency": true})));
        assert!(!order.applies(&json!({"total_estimated": "10"})));
        let convert = post("/leads/{id}/convert").unwrap();
        assert!(convert.applies(&Value::Null));
        let signature = post("/documents/{id}/signature-requests").unwrap();
        assert!(signature.applies(&json!({"signers": [{"role": "client"}]})));
        let review = post("/document-signature-requests/{id}/resolve-review").unwrap();
        assert!(review.applies(&json!({"decision": "accept"})));
        assert!(!review.applies(&json!({"decision": "reject"})));
    }
}
