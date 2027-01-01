use axum::{
    Json,
    extract::{Extension, Path, State},
    http::StatusCode,
    response::IntoResponse,
};
use chrono::{NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
use uuid::Uuid;

use super::{
    InvoicesDeps, coded_err, document, ensure_invoice_access, ensure_patient_access, err,
    load_invoice_detail, normalize_optional,
};
use gmed_domain::access::capabilities::Capability;
use gmed_ops_core::contracting_party::{self, ContractingParty, PartyKind, is_minor_on};
use gmed_server_core::audit;
use gmed_server_core::auth::middleware::AuthUser;
use gmed_server_core::state::AppState;

pub const RECIPIENT_NOT_CONTRACTING: &str = "recipient_not_contracting";
pub const INVOICE_TO_SELF: &str = "self";
pub const INVOICE_TO_OTHER: &str = "other";

/// Snapshot of a patient's declared lead payer and invoice-recipient fields,
/// resolved via [`PayerLeadDeps::load_declared_payer_snapshot`].
#[derive(Clone, Debug, Default)]
pub struct DeclaredPayerSnapshot {
    pub invoice_to: Option<String>,
    pub is_third_party: bool,
    pub is_representative: bool,
    pub invoice_email: Option<String>,
    pub invoice_vat_id: Option<String>,
    pub invoice_tax_number: Option<String>,
    pub invoice_address_record: Option<PayerRecord>,
    pub order_payer_record_with_legal_form: Option<PayerRecord>,
    pub order_payer_record_without_legal_form: Option<PayerRecord>,
    pub synced_parent_record: Option<PayerRecord>,
    pub payer_name: Option<String>,
}

pub trait PayerLeadDeps: Clone + Send + Sync + 'static {
    fn load_declared_payer_snapshot(
        &self,
        conn: &mut PgConnection,
        patient_id: Uuid,
        include_synced_parent: bool,
    ) -> impl std::future::Future<Output = Result<Option<DeclaredPayerSnapshot>, sqlx::Error>> + Send;

    fn is_minor_representative_name(
        &self,
        conn: &mut PgConnection,
        patient_id: Uuid,
        name: &str,
    ) -> impl std::future::Future<Output = Result<bool, sqlx::Error>> + Send;
}

#[allow(unused_imports)]
pub use gmed_doc_pdfs::invoices::types::{InvoiceRecipient, missing_address_parts};

mod inheritance;
mod records;
mod release_checks;
#[cfg(test)]
mod tests;
mod updates;

use inheritance::*;

#[allow(unused_imports)]
pub use inheritance::{InheritedPayer, inherited_cost_bearer, inherited_invoice_payer};
#[allow(unused_imports)]
pub use inheritance::{
    add_declared_recipient_details, recipient_is_named_party, store_invoice_payer,
};
#[allow(unused_imports)]
pub use records::PayerRecord;
#[allow(unused_imports)]
pub use records::{
    PAYER_ROLE_CONTRACTING_PARTY, PAYER_ROLE_COST_BEARER, PAYER_ROLE_INVOICE_ADDRESS, PayerInput,
    adapt_payer_to_patient, contact_organisation_shown, contact_organisation_shown_with,
    is_plausible_email, other_representative_payer_sql, payer_columns, payer_from_input,
    payer_pid_error, validate_payer_links,
};
#[allow(unused_imports)]
pub(super) use release_checks::advance_names_same_person;
#[allow(unused_imports)]
pub use release_checks::{
    PAYER_NOT_IDENTIFIED, ReleaseConfirmations, ReleaseRecipientBlock, draft_release_checks,
    party_summary, release_recipient_snapshot,
};
#[allow(unused_imports)]
pub(crate) use updates::update_invoice_payer;
