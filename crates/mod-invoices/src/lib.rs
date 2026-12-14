#![recursion_limit = "256"]
#![allow(clippy::result_large_err)]

#[allow(unused_imports)]
use gmed_sanctions_core as _;
use uuid::Uuid;

pub mod company_financials;
pub mod debt_management;
pub mod invoices;
pub mod patient_financials;
pub mod payments;
pub mod tax_exemptions;

/// Host-supplied patient view-rule scope (explicit allow/deny rules for the
/// current user), shared across invoices and company financials.
pub trait PatientViewRuleScope: Send + Sync {
    fn decision(&self, patient_id: Uuid) -> Option<bool>;
    fn not_denied_sql(&self, patient_col: &str) -> String;
}

/// CI/Release E-Invoice validation hook: exports the base EN 16931 / ZUGFeRD
/// validation samples.
pub fn export_zugferd_samples_for_external_validation() {
    gmed_einvoice::zugferd::export_samples_for_external_validation();
}

/// CI/Release E-Invoice validation hook: builds and exports the credit-note
/// and storno EN 16931 / ZUGFeRD validation samples.
pub fn export_correction_samples_for_external_validation() {
    invoices::export_correction_samples_for_external_validation();
}

/// CI/Release E-Invoice validation hook: asserts Cyrillic invoice PDF
/// rendering + hybrid ZUGFeRD XML embedding/extraction and exports the sample.
pub fn assert_and_export_invoice_pdf_cyrillic_sample() {
    invoices::assert_and_export_invoice_pdf_cyrillic_sample();
}

#[cfg(test)]
mod router_wiring_tests {
    use super::*;
    use axum::response::Response;
    use chrono::NaiveDate;
    use gmed_server_core::auth::middleware::AuthUser;
    use gmed_server_core::state::AppState;
    use gmed_shared::money::LineAmounts;
    use rust_decimal::Decimal;
    use sqlx::PgConnection;

    struct DummyScope;
    impl PatientViewRuleScope for DummyScope {
        fn decision(&self, _patient_id: Uuid) -> Option<bool> {
            None
        }
        fn not_denied_sql(&self, _patient_col: &str) -> String {
            "TRUE".to_string()
        }
    }

    #[derive(Clone)]
    struct DummyDeps;

    impl company_financials::CompanyFinancialsDeps for DummyDeps {
        type PatientViewRules = DummyScope;

        async fn load_patient_view_rule_scope(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<Self::PatientViewRules, Response> {
            Ok(DummyScope)
        }
    }

    impl patient_financials::PatientFinancialsDeps for DummyDeps {
        async fn resolve_self_patient_id(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<Uuid, Response> {
            Ok(Uuid::nil())
        }

        async fn has_patient_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn has_patient_edit_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }
    }

    impl payments::PaymentsDeps for DummyDeps {
        async fn resolve_self_patient_id(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<Uuid, Response> {
            Ok(Uuid::nil())
        }
    }

    impl invoices::payer::PayerLeadDeps for DummyDeps {
        async fn load_declared_payer_snapshot(
            &self,
            _conn: &mut PgConnection,
            _patient_id: Uuid,
            _include_synced_parent: bool,
        ) -> Result<Option<invoices::payer::DeclaredPayerSnapshot>, sqlx::Error> {
            Ok(None)
        }

        async fn is_minor_representative_name(
            &self,
            _conn: &mut PgConnection,
            _patient_id: Uuid,
            _name: &str,
        ) -> Result<bool, sqlx::Error> {
            Ok(false)
        }
    }

    impl invoices::InvoicesDeps for DummyDeps {
        type PatientViewRules = DummyScope;

        async fn resolve_self_patient_id(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<Uuid, Response> {
            Ok(Uuid::nil())
        }

        async fn has_billing_patient_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn load_patient_view_rule_scope(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
        ) -> Result<Self::PatientViewRules, Response> {
            Ok(DummyScope)
        }

        async fn patient_not_denied_sql(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_col: &str,
        ) -> Result<String, Response> {
            Ok("TRUE".to_string())
        }

        async fn read_document_storage_bytes(
            &self,
            _document_id: Uuid,
            _storage_key: &str,
            _mime_type: Option<&str>,
            _original_filename: Option<&str>,
            _auto_name: Option<&str>,
        ) -> Result<Vec<u8>, std::io::Error> {
            Ok(Vec::new())
        }

        async fn store_document_blob(
            &self,
            _data: &[u8],
            _original_filename: &str,
        ) -> Result<(i64, String, String), Response> {
            Ok((0, String::new(), String::new()))
        }

        async fn remove_document_blob(&self, _storage_key: &str) {}

        async fn payer_estimate_catalog_rows(
            &self,
            _conn: &mut PgConnection,
        ) -> Result<Vec<(String, String)>, sqlx::Error> {
            Ok(Vec::new())
        }

        async fn sync_order_total_estimated(
            &self,
            _conn: &mut PgConnection,
            _order_id: Uuid,
        ) -> Result<(), sqlx::Error> {
            Ok(())
        }

        fn line_billed_sql(&self) -> &'static str {
            "FALSE"
        }

        fn line_billed_quantity_sql(&self) -> &'static str {
            "0"
        }

        fn open_quantity(&self, quantity: Decimal, _on_invoice: bool, _billed: Decimal) -> Decimal {
            quantity
        }

        fn order_line_amounts(
            &self,
            _quantity: Decimal,
            _unit_price: Decimal,
            _vat_rate: Decimal,
            _discount: Decimal,
            _pass_through: bool,
        ) -> LineAmounts {
            LineAmounts {
                net: Decimal::ZERO,
                vat: Decimal::ZERO,
                gross: Decimal::ZERO,
            }
        }

        fn pass_through_profile_key(&self) -> &'static str {
            "pass_through"
        }

        async fn order_appointments_to_cancel_preview(
            &self,
            _conn: &mut PgConnection,
            _order_id: Uuid,
        ) -> Result<Vec<(Uuid, NaiveDate, Option<chrono::NaiveTime>)>, sqlx::Error> {
            Ok(Vec::new())
        }

        async fn publish_cancelled_order_appointments(
            &self,
            _state: &AppState,
            _actor_user_id: Uuid,
            _order_id: Uuid,
            _appointment_ids: &[Uuid],
            _reason: &'static str,
        ) {
        }

        fn contact_name_is_organisation(&self, _name: &str) -> bool {
            false
        }
    }

    #[test]
    fn all_mod_invoices_routers_merge_without_path_conflicts() {
        let _combined = axum::Router::<AppState>::new()
            .merge(company_financials::router_with_deps(DummyDeps))
            .merge(patient_financials::router_with_deps(DummyDeps))
            .merge(payments::router_with_deps(DummyDeps))
            .merge(payments::public_webhook_router())
            .merge(payments::public_pay_link_router())
            .merge(invoices::router_with_deps(DummyDeps));
    }
}
