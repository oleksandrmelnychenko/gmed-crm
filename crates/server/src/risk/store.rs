use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use super::{
    BLOCKS, Fired, Inputs, RiskConfig, Score, Sticky, blocks_of, fingerprint, merge_pending, score,
    within_release,
};
use crate::audit;
use crate::routes::lead_payer::{self, Declaration, PaymentRouteBy};
use crate::routes::lead_representatives;

mod blocks;
mod decisions;
mod evaluation;
mod events_reviewers;
mod models;
#[cfg(test)]
mod tests;

use blocks::*;
#[cfg(test)]
use evaluation::upgraded_release;
use events_reviewers::*;
use models::*;

pub use blocks::{
    BlockAnswers, FOLLOW_UP_SUBMIT, PAYER_FUNDS_KEYS, block_open, block_states,
    follow_up_requested_at, funds_asked, load_block_answers,
};
pub use decisions::{DecisionError, after_hit_decision, confirm, decide, review_notice, withdraw};
pub use evaluation::{
    ensure_started, follow_up_answered, payer_form_preview, preview, preview_with_config, reassess,
    start,
};
pub use events_reviewers::{is_reviewer, reviewer_counts, reviewer_ids, reviewer_role_eligible};
pub use models::{
    Assessment, Cause, NOTIFY_REVIEW_REQUIRED, PARTY_CABINET, PARTY_PAYER_LINK, STATUS_AWAITING,
    STATUS_CLEAR, STATUS_GRANDFATHERED, STATUS_PROPOSED, STATUS_REJECTED, STATUS_RELEASED,
    STATUS_REVIEW, load, load_config, load_many,
};
