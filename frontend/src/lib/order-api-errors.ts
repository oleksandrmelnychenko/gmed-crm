/**
 * Server error codes of orders, framework contracts, quotes and the service
 * catalogues, mapped to translated texts (`uiText` keys in
 * `lib/i18n/catalogs/orders-ui.ts`). `apiFetch` shows the translation instead
 * of the English server message (QA 2026-10-11). Placeholders such as
 * `{order_total_label}` are filled from the fields of the error body.
 */
export const ORDER_API_ERROR_KEYS: Record<string, string> = {
  // Orders (crates/server/src/routes/orders.rs)
  prepayment_amount_required: "api_orders_prepayment_amount_required",
  prepayment_amount_invalid: "api_orders_prepayment_amount_invalid",
  prepayment_exceeds_order_total: "api_orders_prepayment_exceeds_order_total",
  order_period_invalid: "api_orders_period_invalid",
  order_closed_for_new_services: "api_orders_closed_for_new_services",
  // A paused order takes no new appointments or planned services (QA T2-34).
  order_paused: "api_orders_paused",
  // A pause needs its reason (3–1000 characters).
  order_pause_reason_length: "api_orders_pause_reason_length",
  // The order basket (orders/basket.rs) and the day of a delivered service.
  basket_item_invoiced: "api_orders_basket_item_invoiced",
  basket_quantity_above_delivered: "api_orders_basket_quantity_above_delivered",
  basket_item_quoted_terms: "api_orders_basket_item_quoted_terms",
  outlay_kind_required: "api_orders_basket_outlay_kind_required",
  basket_outlay_supplier_invoice_settled: "api_orders_basket_outlay_supplier_invoice_settled",
  basket_outlay_supplier_invoice_billed: "api_orders_basket_outlay_supplier_invoice_billed",
  // An amount, unit price or line total above the supported maximum (QA T3-08).
  basket_amount_out_of_range: "api_orders_basket_amount_out_of_range",
  service_date_after_period: "api_orders_service_date_after_period",
  // A cancelled or completed order takes no new or reopened checklist work (workflow_checklists.rs, QA F05).
  order_checklist_closed: "api_orders_checklist_closed",
  // A draft invoice reserves planned services: it is cancelled before the order.
  order_services_on_draft_invoice: "api_orders_services_on_draft_invoice",
  agency_service_currency_mismatch: "api_orders_agency_service_currency_mismatch",
  agency_service_price_version_mismatch: "api_orders_agency_service_price_version_mismatch",
  agency_service_no_active_price: "api_orders_agency_service_no_active_price",
  // A service counted in rides, pieces or appointments takes a whole quantity (QA T2-36).
  order_service_whole_quantity: "api_orders_service_whole_quantity",
  // A concierge service text longer than its limit (concierge_services.rs, QA T7-16).
  concierge_service_text_too_long: "api_concierge_service_text_too_long",
  // The client signed other terms: confirm the reset (QA C3-01, catalogs/orders-round3-ui.ts).
  order_signed_terms_change: "api_orders_signed_terms_change",
  // Keeping the signature for an added service before execution (QA 2026-12-08, T1-06).
  order_keep_signature_phase: "api_orders_keep_signature_phase",
  // An order document older than the last change of the order (paper signature).
  order_document_outdated: "api_orders_document_outdated",
  // An estimate PDF older than the last change of the amounts or the prepayment terms.
  estimate_document_outdated: "api_orders_estimate_outdated",
  // A framework document naming a parent who no longer contracts (QA 2026-11-01, W2 N1).
  framework_document_outdated: "api_orders_framework_outdated",
  // An AML paper reaches an interpreter by a share only (documents.rs, QA 2026-11-01).
  translation_aml_paper_not_assignable: "api_translation_aml_paper_not_assignable",
  // Framework contracts, quotes and the agency catalogue (contracts.rs)
  quote_valid_until_past: "api_quotes_valid_until_past",
  prepayment_exceeds_quote_total: "api_quotes_prepayment_exceeds_total",
  quote_superseded: "api_quotes_superseded",
  quote_outdated: "api_quotes_outdated",
  // An estimate is accepted by the client's signature on it (owner decision 2026-11-11).
  estimate_signature_required: "api_quotes_signature_required",
  quote_expired: "api_quotes_expired",
  quote_rejected: "api_quotes_rejected",
  quote_without_services: "api_quotes_without_services",
  framework_contract_terminated_locked: "api_contracts_terminated_locked",
  framework_contract_use_terminate: "api_contracts_use_terminate",
  framework_contract_cannot_start_terminated: "api_contracts_cannot_start_terminated",
  framework_contract_not_terminable: "api_contracts_not_terminable",
  framework_contract_signature_evidence_required: "api_contracts_signature_evidence_required",
  termination_reason_length: "api_contracts_termination_reason_length",
  signed_at_in_future: "api_contracts_signed_at_in_future",
  agency_service_key_taken: "api_catalog_agency_service_key_taken",
  price_version_date_taken: "api_catalog_price_version_date_taken",
  price_version_last: "api_catalog_price_version_last",
  price_version_used: "api_catalog_price_version_used",
  price_version_used_locked: "api_catalog_price_version_used_locked",
  tax_profile_system: "api_catalog_tax_profile_system",
  tax_profile_default: "api_catalog_tax_profile_default",
  // An archived profile is never chosen for a new price, package or line (QA round 14).
  tax_profile_inactive: "api_catalog_tax_profile_inactive",
  // A generated consent or contract is signed only with a signed scan or a QES.
  signature_evidence_required: "api_documents_signature_evidence_required",
  // Provider service catalogue (providers.rs)
  provider_service_price_range_invalid: "api_providers_service_price_range_invalid",
  provider_service_price_from_required: "api_providers_service_price_from_required",
  provider_service_name_required: "api_providers_service_name_required",
  provider_service_validity_invalid: "api_providers_service_validity_invalid",
};
