use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::routes::invoices::payer::{
    PAYER_ROLE_CONTRACTING_PARTY, PAYER_ROLE_COST_BEARER, PayerRecord, payer_columns,
};
use crate::routes::lead_representatives;
use crate::services::citizenships::{normalize_citizenships, normalize_country_code};
use crate::state::AppState;
use axum::{
    Json, Router,
    extract::{Extension, Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
use uuid::Uuid;

mod declaration;
mod handlers;
mod portal_billing_funds;
mod portal_payer;
mod readiness;
#[cfg(test)]
mod tests;

use declaration::*;
use handlers::*;
use portal_billing_funds::*;
use portal_payer::*;
use readiness::*;

pub use declaration::{
    COST_ASSUMPTION_TEMPLATE, FIRST_CIRCLE_RELATIONSHIPS, INVOICE_TO_OTHER, INVOICE_TO_PAYER,
    INVOICE_TO_SELF, INVOICE_TO_VALUES, PAYER_IDENTITY_BINDING_KEY, PAYER_KIND_REPRESENTATIVE,
    PAYER_KIND_SELF, PAYER_KIND_THIRD_PARTY, PAYER_TYPE_PERSON, PAYER_TYPES,
    PAYMENT_METHOD_BANK_TRANSFER, PAYMENT_METHOD_CARD, PAYMENT_METHOD_CASH, PAYMENT_METHOD_CRYPTO,
    PAYMENT_METHOD_OTHER, PAYMENT_METHODS, RELATIONSHIP_KINDS, SOURCE_OF_FUNDS,
    STATED_FUNDS_SOURCES,
};
#[allow(unused_imports)]
pub(crate) use declaration::{
    Declaration, INFORMED_VIA_LINK, fit_to_representation, is_valid_payer_phone,
    outside_first_circle, stated_funds_source_label,
};
#[allow(unused_imports)]
pub(crate) use handlers::{
    contact_consent_required, may_view, organisation_full_name, payer_legal_form,
};
#[allow(unused_imports)]
pub(crate) use portal_billing_funds::{
    PaymentRouteBy, PortalBillingError, PortalBillingPatch, PortalFundsError, PortalFundsPatch,
    apply_billing_patch, apply_funds_patch, changed_funds_fields, portal_billing_payload,
    portal_missing_billing, save_billing_from_portal, save_funds_from_portal,
};
#[allow(unused_imports)]
pub(crate) use portal_payer::{
    PatientDeclaration, PortalPayerError, PortalPayerInput, adopt_payer_identity,
    apply_payment_route_patch, load_declaration, outdate_framework_for_contracting_parents,
    patient_declaration, payment_route_source, portal_marker_value, portal_missing,
    portal_missing_contact, portal_missing_own_account, portal_payload,
    preset_order_payer_from_patient, preset_patient_order_payer, same_payer_key, save_from_portal,
    save_own_account_from_portal, store_payment_route, store_payment_route_by_staff,
    sync_lead_order_payers,
};
#[allow(unused_imports)]
pub(crate) use readiness::{
    CostAssumptionDocument, CostAssumptionPayer, PayerIdentification, PayerReadiness, PayerReason,
    PayerState, SigningDocument, carry_over_to_patient, check_contract_agency_signature,
    check_order_agency_signature, check_signature_request, cost_assumption_payer, gate_response,
    load_payer_identification, load_payer_readiness_with_context, load_payer_state,
    load_payer_state_with_context, open_lead_of_order, payer_is_representative,
    payer_person_document_missing, payer_person_document_problems, representative_pays,
    set_lead_citizenships,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/leads/{lead_id}/payer-declaration",
            get(get_payer_declaration).post(save_payer_declaration),
        )
        .route(
            "/leads/{lead_id}/payer-declaration/payment-route",
            post(save_staff_payment_route),
        )
}
