//! Consolidated integration test binary: `patients_suite`.
//! Groups domain test modules into one executable to avoid linking 130
//! separate binaries against `gmed_server` while preserving per-test
//! process isolation under `cargo-nextest`.

mod assignment_eligibility_api;
mod care_decisions_api;
mod case_anamnesis_api;
mod dsgvo_decisions_api;
mod me_api;
mod patient_birthdays_api;
mod patient_clinical_api;
mod patient_coming_of_age_api;
mod patient_consent_choices_api;
mod patient_legal_status_api;
mod patient_portal_access_api;
mod patient_portal_agent2_api;
mod patient_portal_subscriptions_api;
mod patient_repeat_intake_api;
mod patient_resource_access_api;
mod patient_vaccinations_api;
mod portal_access_request_api;
mod portal_subscription_gate_api;
mod security_review_guardian_chat_api;
mod security_review_notification_deny_api;
mod security_review_patient_deny_api;
mod support;
