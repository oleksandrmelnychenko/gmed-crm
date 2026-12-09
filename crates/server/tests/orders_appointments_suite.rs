//! Consolidated integration test binary: `orders_appointments_suite`.
//! Groups domain test modules into one executable to avoid linking 130
//! separate binaries against `gmed_server` while preserving per-test
//! process isolation under `cargo-nextest`.

mod appointment_care_path_api;
mod appointment_multi_day_api;
mod appointments_portal_api;
mod cancelled_order_consistency_repair_api;
mod concierge_billing_queue_api;
mod concierge_booking_lifecycle_api;
mod concierge_expense_receipts_api;
mod concierge_key_custody_api;
mod concierge_operational_items_api;
mod concierge_partner_interactions_api;
mod concierge_service_task_backfill_api;
mod concierge_service_task_sync_api;
mod concierge_taxonomy_api;
mod interpreter_booking_links_api;
mod interpreters_api;
mod operations_p0_api;
mod order_appointments_batch_api;
mod order_basket_api;
mod order_billing_cycles_api;
mod order_budget_api;
mod order_economics_api;
mod order_intakes_api;
mod order_interpreter_batch_api;
mod order_signed_terms_api;
mod order_specialty_names_api;
mod order_workspace_access_api;
mod process_gates_api;
mod support;
mod workflow_checklists_api;
