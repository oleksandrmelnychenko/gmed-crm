//! Consolidated integration test binary: `leads_suite`.
//! Groups domain test modules into one executable to avoid linking 130
//! separate binaries against `gmed_server` while preserving per-test
//! process isolation under `cargo-nextest`.

mod lead_citizenships_backfill_api;
mod lead_contact_email_check_api;
mod lead_documents_render_api;
mod lead_identification_api;
mod lead_parent_country_questions_api;
mod lead_payer_api;
mod lead_payer_link_api;
mod lead_payer_package_api;
mod lead_portal_api;
mod lead_portal_login_email_api;
mod lead_portal_plan_requests_api;
mod lead_representatives_api;
mod lead_risk_api;
mod lead_scenarios_api;
mod lead_scenarios_more_api;
mod lead_source_person_api;
mod leads_api;
mod parent_account_lifecycle_api;
mod parent_identity_screening_api;
mod sanctions_api;
mod support;
