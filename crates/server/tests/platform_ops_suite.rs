//! Consolidated integration test binary: `platform_ops_suite`.
//! Groups domain test modules into one executable to avoid linking 130
//! separate binaries against `gmed_server` while preserving per-test
//! process isolation under `cargo-nextest`.

mod account_api;
mod admin_compliance_api;
mod admin_mfa_api;
mod admin_security_api;
mod announcements_api;
mod auth_sessions_api;
mod custom_fields_api;
mod db_session_time_zone;
mod feedback_api;
mod internal_notes_visibility_api;
mod messages_api;
mod messages_portal_api;
mod rbac_audit_fixes_api;
mod staff_access_api;
mod stats_api;
mod support;
mod user_notifications_api;
mod users_api;
mod video_calls_api;
mod video_conference_api;
mod websocket_lifecycle_api;
mod workspace_filters_api;
