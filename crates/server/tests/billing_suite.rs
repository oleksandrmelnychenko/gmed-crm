//! Consolidated integration test binary: `billing_suite`.
//! Groups domain test modules into one executable to avoid linking 130
//! separate binaries against `gmed_server` while preserving per-test
//! process isolation under `cargo-nextest`.

mod accounting_audit_api;
#[allow(dead_code)]
mod billing_qa114_api;
mod company_financial_account_transfers_api;
mod company_financial_accounts_api;
mod company_financial_position_api;
mod company_provider_settlements_api;
mod contract_termination_settlement_api;
mod contracts_quotes_api;
mod counterparty_invoices_api;
mod datev_connection_api;
mod datev_setup_api;
mod external_invoice_allocations_api;
mod external_invoices_api;
mod financial_phase2_api;
mod invoice_credit_notes_api;
mod invoice_drafts_api;
mod invoice_gobd_corrections_api;
mod invoice_line_comments_api;
mod invoice_payer_api;
mod invoice_payment_transactions_api;
mod invoices_api;
mod mollie_payments_api;
mod patient_account_statement_api;
mod patient_balance_adjustments_api;
mod patient_payer_summary_api;
mod service_billing_reversal_api;
mod supplier_cost_order_service_api;
mod support;
