use metrics::{Unit, describe_counter, describe_gauge, describe_histogram};

pub const LOGIN_ATTEMPTS_TOTAL: &str = "gmed_login_attempts_total";

pub const MEDICATION_AI_JOBS_TOTAL: &str = "gmed_medication_ai_jobs_total";

pub const MEDICATION_AI_FENCED_ATTEMPTS_TOTAL: &str = "gmed_medication_ai_fenced_attempts_total";

pub const MEDICATION_AI_PROVIDER_DURATION_SECONDS: &str =
    "gmed_medication_ai_provider_duration_seconds";

pub const CHAT_WEBSOCKET_CONNECTIONS: &str = "gmed_chat_websocket_connections";

pub const CHAT_WEBSOCKET_REJECTIONS_TOTAL: &str = "gmed_chat_websocket_rejections_total";

pub const CHAT_REALTIME_REPLAY_EVENTS: &str = "gmed_chat_realtime_replay_events";

pub const CHAT_LIFECYCLE_PURGED_TOTAL: &str = "gmed_chat_lifecycle_purged_total";

pub const CHAT_PURGE_LAG_SECONDS: &str = "gmed_chat_purge_lag_seconds";

pub const CHAT_ATTACHMENT_STORAGE_BYTES: &str = "gmed_chat_attachment_storage_bytes";

pub const CHAT_MESSAGES_ACCEPTED_TOTAL: &str = "gmed_chat_messages_accepted_total";

pub const AUDIT_EVENTS_DROPPED_TOTAL: &str = "gmed_audit_events_dropped_total";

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
