use serde_json::{Map, Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
use uuid::Uuid;

use crate::routes::lead_payer::{
    self, Declaration, INVOICE_TO_OTHER, INVOICE_TO_PAYER, INVOICE_TO_SELF, RELATIONSHIP_KINDS,
};
use crate::routes::lead_portal_intake::{
    FieldError, clean_city, clean_long_text, clean_name, clean_phone, clean_text, field_error,
};
use crate::services::citizenships::normalize_country_code;

mod model;
mod payer_sync;
mod section_seven;
#[cfg(test)]
mod tests;

use model::RELATIONSHIP_KIND_OTHER;

#[allow(unused_imports)]
pub(crate) use model::{
    LeadRecipient, PAYER_REPLACEMENT_CONFIRMED_KEY, PAYER_REPLACEMENT_UNCONFIRMED,
    RECIPIENT_EXPECTED_KEY, RECIPIENT_KEYS, RECIPIENT_NOT_CONTRACTING, RECIPIENT_SELF,
    RECIPIENT_THIRD_PARTY, RECIPIENT_TYPE_ORGANISATION, RECIPIENT_TYPE_PERSON, Recipient, load,
    load_for_lead, names_the_non_paying_parent, recipient_changed_since,
};
#[allow(unused_imports)]
pub(crate) use payer_sync::{
    default_parent_to_viewer, follow_paying_parent, follow_staff_payer, following_payer, missing,
    parent_choice_missing, parent_recipient_missing, payer_fits, payer_input_for_recipient,
    payer_question_reached, recipient_matches_payer, record_as_payer, replaces_third_party_payer,
    resolve_parent, same_name,
};
#[allow(unused_imports)]
pub(crate) use section_seven::{
    SectionSeven, apply, audit_section_seven_change, changed_keys, fill_section_seven,
    forget_removed_parent, store,
};
