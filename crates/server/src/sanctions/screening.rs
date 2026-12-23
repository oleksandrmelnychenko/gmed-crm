use std::collections::{HashMap, HashSet};
use std::time::Duration;

use chrono::NaiveDate;
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::Row;
use uuid::Uuid;

use super::fsf::ListEntry;
use super::matching::{Match, Subject};
use super::normalize::{country_code, name_tokens};
use super::store::{self, ActiveIndex};
use super::{HIT_ENTITY_TYPE, POSSIBLE_MATCH_NOTIFICATION_KIND};
use crate::audit;
use crate::state::AppState;

mod engine;
mod lead_subjects;
mod models;
mod patient_subjects;
#[cfg(test)]
mod tests;
mod worker;

#[allow(unused_imports)]
use lead_subjects::minor_guardian_subjects;
#[cfg(test)]
use lead_subjects::{guardian_subject, representative_row};
use models::*;
#[cfg(test)]
use patient_subjects::{contact_subject, notes_birth_date};

pub use engine::{
    HIT_STATUS_NO_LONGER_MATCHES, LeadHit, NO_LONGER_MATCHES_REASON, Owner, ScreenReport,
    closes_as_no_longer_matching, covered_by_lead_hit, enqueue_open_hit_owners, entry_fingerprint,
    screen_lead, screen_patient, screen_subject, subject_fingerprint,
};
pub use lead_subjects::{
    bank_subjects, load_lead_subjects, load_leads_subjects, load_payer_rows, payer_subjects,
    recipient_subjects,
};
pub use models::{
    INVOICE_RECIPIENT_REF, INVOICE_RECIPIENT_RELATION, LeadSubjects, PATIENT_BANK_REF,
    PAYER_BANK_REF, PAYER_CONTACT_REF_PREFIX, PAYER_CONTACT_RELATION, PAYING_REPRESENTATIVE_NOTE,
    RECEIVING_REPRESENTATIVE_NOTE, RELATION_ROLE_DEFAULT_PAYER, RELATION_ROLE_INVOICE_PAYER,
    RELATION_ROLE_LEGAL_REPRESENTATIVE, SubjectKind, SubjectRecord, is_guardian_relation,
};
pub use patient_subjects::{
    contact_name_is_organisation, load_patient_subject, load_patient_subjects,
    load_patients_subjects, payer_contact_ref, payer_contact_subjects, relation_subjects,
};
pub use worker::{
    LiveCheck, LiveStatus, RescreenReport, live_check, manual_check, process_queue,
    purge_for_lead_in_tx, purge_for_patient_in_tx, purge_for_relations_in_tx, rescreen_all,
    spawn_screening_worker,
};
