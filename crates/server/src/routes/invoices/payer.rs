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
    coded_err, document, ensure_invoice_access, err, load_invoice_detail, normalize_optional,
};
use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::routes::lead_payer;
use crate::services::contracting_party::{self, ContractingParty, PartyKind, is_minor_on};
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;

pub(crate) use document::{InvoiceRecipient, missing_address_parts};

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
pub(crate) use inheritance::{
    add_declared_recipient_details, recipient_is_named_party, store_invoice_payer,
};
#[allow(unused_imports)]
pub use records::PayerRecord;
#[allow(unused_imports)]
pub(crate) use records::{
    PAYER_ROLE_CONTRACTING_PARTY, PAYER_ROLE_COST_BEARER, PAYER_ROLE_INVOICE_ADDRESS, PayerInput,
    adapt_payer_to_patient, contact_organisation_shown, is_plausible_email,
    other_representative_payer_sql, payer_columns, payer_from_input, payer_pid_error,
    validate_payer_links,
};
#[allow(unused_imports)]
pub(super) use release_checks::advance_names_same_person;
#[allow(unused_imports)]
pub(crate) use release_checks::{
    PAYER_NOT_IDENTIFIED, ReleaseConfirmations, ReleaseRecipientBlock, draft_release_checks,
    party_summary, release_recipient_snapshot,
};
#[allow(unused_imports)]
pub(crate) use updates::update_invoice_payer;
