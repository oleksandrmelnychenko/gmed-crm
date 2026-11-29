//! Business-metric definitions and one-time descriptions.
//!
//! The `metrics` crate provides a thin macro facade
//! (`counter!`, `histogram!`, `gauge!`) that emits into the global
//! recorder installed by [`axum_prometheus`] at startup. This module
//! centralises:
//!
//!   - The canonical metric **names** as string constants. Importing
//!     them at the call site prevents typos that silently create two
//!     time series instead of one.
//!   - The **descriptions** registered up-front via [`describe_counter`]
//!     etc. The `# HELP` line then appears in the `/metrics` output
//!     so operators can read what a series means without grepping the
//!     codebase.
//!
//! Adding a new business metric is three small steps:
//!
//! 1. Add a `pub const NAME: &str = "gmed_<thing>_total";` constant
//!    here. Stick to Prometheus conventions: `lower_snake_case`,
//!    `_total` for counters, `_seconds` for time, no units in the
//!    label values.
//! 2. Register a description in [`describe_all`].
//! 3. Emit at the call site:
//!    ```rust,ignore
//!    metrics::counter!(metrics_names::PATIENT_CREATED_TOTAL, "role" => role).increment(1);
//!    ```
//!
//! Label cardinality is the only ongoing care: every distinct label
//! combination creates a separate time series in Prometheus. Bounded
//! enums (outcome / reason / role) are fine; anything user-controlled
//! (email, IP, free text) belongs in the audit log, not in a metric.

use metrics::{Unit, describe_counter, describe_gauge, describe_histogram};

// --- Names ----------------------------------------------------------------
//
// Every constant here gets a matching `describe_counter!`/`describe_gauge!`/
// `describe_histogram!` call in `describe_all` below. Keep the two lists in
// sync: a missing description is harmless but ugly; a name typo (or two
// constants pointing at the same series) is the kind of bug that only
// surfaces when an alert misfires at 03:00.

/// Counter: login attempts segmented by outcome and reason.
///
/// Labels:
///   - `outcome` = `success | failure | blocked | mfa_pending`
///   - `reason`  = `ok | unknown_email | wrong_password | account_inactive |
///                  account_locked | auto_locked | ip_whitelist | mfa_pending`
///
/// Bounded cardinality: 4 outcomes × ~8 reasons ≈ 32 series at the high
/// end. Comfortably under Prometheus's "high cardinality" threshold.
pub const LOGIN_ATTEMPTS_TOTAL: &str = "gmed_login_attempts_total";

/// Counter: lifecycle outcomes for privacy-minimised medication AI jobs.
///
/// Labels are closed server enums only:
///   - `outcome` = `requested | manual_retry | ready | retry_scheduled | failed`
///   - `reason` = a bounded provider/job reason code.
pub const MEDICATION_AI_JOBS_TOTAL: &str = "gmed_medication_ai_jobs_total";

/// Counter: worker attempts discarded by lease fencing.
///
/// Label `attempt_outcome` is the closed enum `success | error`. Job,
/// patient, review, actor, provider-response and lease identifiers are
/// deliberately excluded.
pub const MEDICATION_AI_FENCED_ATTEMPTS_TOTAL: &str = "gmed_medication_ai_fenced_attempts_total";

/// Histogram: duration of one OpenAI Responses API attempt.
///
/// Label `outcome` is `success | error`; patient, actor, model and response
/// identifiers are deliberately excluded from metric labels.
pub const MEDICATION_AI_PROVIDER_DURATION_SECONDS: &str =
    "gmed_medication_ai_provider_duration_seconds";

/// Gauge: active upgraded chat and general-realtime WebSocket transports,
/// including sockets waiting for their bounded first authentication frame.
pub const CHAT_WEBSOCKET_CONNECTIONS: &str = "gmed_chat_websocket_connections";

/// Counter: WebSocket admissions rejected by a bounded quota reason.
pub const CHAT_WEBSOCKET_REJECTIONS_TOTAL: &str = "gmed_chat_websocket_rejections_total";

/// Histogram: persisted events inspected by a realtime replay request.
pub const CHAT_REALTIME_REPLAY_EVENTS: &str = "gmed_chat_realtime_replay_events";

/// Counter: chat payloads removed by the expiry lifecycle sweeper.
pub const CHAT_LIFECYCLE_PURGED_TOTAL: &str = "gmed_chat_lifecycle_purged_total";

/// Gauge: age in seconds of the oldest expired payload still awaiting purge.
pub const CHAT_PURGE_LAG_SECONDS: &str = "gmed_chat_purge_lag_seconds";

/// Gauge: logical bytes currently charged to visible chat attachments.
pub const CHAT_ATTACHMENT_STORAGE_BYTES: &str = "gmed_chat_attachment_storage_bytes";

/// Counter: chat messages accepted, labelled by payload kind and E2E status.
pub const CHAT_MESSAGES_ACCEPTED_TOTAL: &str = "gmed_chat_messages_accepted_total";

/// Counter: asynchronous audit events dropped due to mpsc channel saturation.
pub const AUDIT_EVENTS_DROPPED_TOTAL: &str = "gmed_audit_events_dropped_total";

// --- Descriptions ---------------------------------------------------------

/// Register `# HELP` text for every metric defined in this module.
///
/// Must be called AFTER the Prometheus recorder is installed (which
/// happens inside `axum_prometheus::PrometheusMetricLayerBuilder::build_pair`).
/// Calling it before the recorder is installed silently no-ops, so
/// `main.rs` invokes it immediately after the builder returns.
pub fn describe_all() {
    describe_counter!(
        LOGIN_ATTEMPTS_TOTAL,
        Unit::Count,
        "Login attempts, labelled by outcome and the specific failure reason. \
         outcome=success counts only fully-authenticated logins; outcome=mfa_pending \
         counts logins that passed password but await MFA approval."
    );
    describe_counter!(
        MEDICATION_AI_JOBS_TOTAL,
        Unit::Count,
        "Medication Evidence AI job lifecycle outcomes. Labels contain only bounded outcome and reason codes; no patient or provider response identifiers."
    );
    describe_counter!(
        MEDICATION_AI_FENCED_ATTEMPTS_TOTAL,
        Unit::Count,
        "Medication Evidence AI worker attempts discarded because the worker no longer owned an unexpired lease. Labelled only by the bounded attempt outcome; no identifiers."
    );
    describe_histogram!(
        MEDICATION_AI_PROVIDER_DURATION_SECONDS,
        Unit::Seconds,
        "Duration of one external Medication Evidence AI provider attempt, labelled only by success or error."
    );
    describe_gauge!(
        CHAT_WEBSOCKET_CONNECTIONS,
        Unit::Count,
        "Current number of upgraded chat and realtime WebSocket transports, including pre-authentication handshakes."
    );
    describe_counter!(
        CHAT_WEBSOCKET_REJECTIONS_TOTAL,
        Unit::Count,
        "WebSocket connections rejected by the bounded global or per-user admission quota."
    );
    describe_histogram!(
        CHAT_REALTIME_REPLAY_EVENTS,
        Unit::Count,
        "Persisted realtime events inspected per replay attempt before delivery filtering or resync."
    );
    describe_counter!(
        CHAT_LIFECYCLE_PURGED_TOTAL,
        Unit::Count,
        "Expired chat payloads removed by foreground or scheduled lifecycle cleanup."
    );
    describe_gauge!(
        CHAT_PURGE_LAG_SECONDS,
        Unit::Seconds,
        "Age of the oldest expired chat payload still awaiting scheduled lifecycle cleanup."
    );
    describe_gauge!(
        CHAT_ATTACHMENT_STORAGE_BYTES,
        Unit::Bytes,
        "Logical bytes charged to active, non-redacted chat attachments."
    );
    describe_counter!(
        CHAT_MESSAGES_ACCEPTED_TOTAL,
        Unit::Count,
        "Accepted chat messages, labelled only by text or attachment kind and E2E status."
    );
    describe_counter!(
        AUDIT_EVENTS_DROPPED_TOTAL,
        Unit::Count,
        "Asynchronous audit_log events dropped because the background writer channel was saturated."
    );
}
