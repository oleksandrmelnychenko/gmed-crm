#![recursion_limit = "256"]
#![allow(clippy::result_large_err)]

pub mod basket_billing_queue;
pub mod company_provider_settlements;
pub mod concierge_expenses;
pub mod hotel_statistics;
pub mod order_service_groups;
pub mod stats;
pub mod tax_profiles;

#[cfg(test)]
mod router_wiring_tests {
    use axum::{
        http::StatusCode,
        response::{IntoResponse, Response},
    };
    use gmed_domain::access::resource_access::AccessCapability;
    use gmed_server_core::auth::middleware::AuthUser;
    use gmed_server_core::state::AppState;
    use gmed_shared::money::LineAmounts;
    use rust_decimal::Decimal;
    use serde_json::Value;
    use uuid::Uuid;

    use crate::{
        basket_billing_queue::BasketBillingQueueDeps,
        company_provider_settlements::CompanyProviderSettlementsDeps,
        concierge_expenses::ConciergeExpensesDeps,
        hotel_statistics::HotelStatisticsDeps,
        order_service_groups::{
            GenerateServiceGroupLinesError, GeneratedServiceGroupLinesData, OrderServiceGroupsDeps,
        },
        stats::StatsDeps,
    };

    #[derive(Clone, Copy)]
    struct StubDeps;

    struct StubScope;

    impl BasketBillingQueueDeps for StubDeps {
        fn line_billed_sql(&self) -> &'static str {
            "FALSE"
        }

        fn line_billed_quantity_sql(&self) -> &'static str {
            "0"
        }

        fn open_quantity(&self, quantity: Decimal, _on_invoice: bool, _billed: Decimal) -> Decimal {
            quantity
        }

        fn line_amounts(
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

        async fn patient_not_denied_sql(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_col: &str,
        ) -> Result<String, Response> {
            Ok("TRUE".to_string())
        }
    }

    impl CompanyProviderSettlementsDeps for StubDeps {
        async fn patient_not_denied_sql(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_col: &str,
        ) -> Result<String, Response> {
            Ok("TRUE".to_string())
        }
    }

    impl ConciergeExpensesDeps for StubDeps {
        fn max_file_size(&self) -> usize {
            25 * 1024 * 1024
        }

        fn external_invoice_service_required(&self) -> &'static str {
            "external_invoice_service_required"
        }

        fn coded_err(&self, status: StatusCode, _code: &str, _message: &str) -> Response {
            status.into_response()
        }

        async fn can_access_order(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _order_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn ensure_task_for_service(
            &self,
            _state: &AppState,
            _service_id: Uuid,
        ) -> Result<Uuid, Response> {
            Ok(Uuid::nil())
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
    }

    impl HotelStatisticsDeps for StubDeps {
        type ProviderScope = StubScope;

        async fn patient_denied_by_explicit_rule(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
            _change: bool,
        ) -> Result<bool, Response> {
            Ok(false)
        }

        async fn patient_not_denied_sql(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_col: &str,
        ) -> Result<String, Response> {
            Ok("TRUE".to_string())
        }

        async fn load_provider_rule_scope(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _capability: AccessCapability,
        ) -> Result<Self::ProviderScope, Response> {
            Ok(StubScope)
        }

        async fn can_access_provider_with_scope(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _provider_id: Uuid,
            _provider_type: &str,
            _capability: AccessCapability,
            _scope: &Self::ProviderScope,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn ensure_provider_access(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _provider_id: Uuid,
            _require_edit: bool,
        ) -> Result<(), Response> {
            Ok(())
        }
    }

    impl OrderServiceGroupsDeps for StubDeps {
        fn service_line_amounts(
            &self,
            quantity: Decimal,
            unit_price: Decimal,
            vat_rate: Decimal,
        ) -> Result<(Decimal, Decimal, Decimal), &'static str> {
            Ok((quantity, unit_price, vat_rate))
        }

        async fn generate_order_service_group_lines_checked(
            &self,
            _pool: &gmed_db::DbPool,
            _group_id: Uuid,
            _override_duplicates: bool,
            _confirm_signature_reset: bool,
            _actor: Option<Uuid>,
        ) -> Result<GeneratedServiceGroupLinesData, GenerateServiceGroupLinesError> {
            Ok(GeneratedServiceGroupLinesData {
                generated_count: 0,
                updated_count: 0,
                skipped_duplicate_count: 0,
                leistung_ids: Vec::new(),
            })
        }

        async fn preview_order_service_group_lines(
            &self,
            _pool: &gmed_db::DbPool,
            _group_id: Uuid,
            _override_duplicates: bool,
        ) -> Result<Value, sqlx::Error> {
            Ok(Value::Null)
        }

        fn order_closed_for_new_services(&self) -> Response {
            StatusCode::CONFLICT.into_response()
        }

        fn order_paused_for_new_work(&self) -> Response {
            StatusCode::CONFLICT.into_response()
        }

        fn require_full_order_read(&self, _auth: &AuthUser) -> Result<(), Response> {
            Ok(())
        }

        async fn can_access_order_preparation(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _order_id: Uuid,
            _patient_id: Option<Uuid>,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn owns_lead_order(
            &self,
            _state: &AppState,
            _user_id: Uuid,
            _order_id: Uuid,
        ) -> Result<bool, Response> {
            Ok(true)
        }

        async fn patient_denied_by_explicit_rule(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_id: Uuid,
            _change: bool,
        ) -> Result<bool, Response> {
            Ok(false)
        }
    }

    impl StatsDeps for StubDeps {
        async fn patient_not_denied_sql(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_col: &str,
        ) -> Result<String, Response> {
            Ok("TRUE".to_string())
        }

        fn is_blocked_slot(&self, _auth: &AuthUser, _appointment_type: &str) -> bool {
            false
        }

        async fn open_patient_receivables(
            &self,
            _db: &sqlx::PgPool,
            _currency: &str,
        ) -> Result<Decimal, sqlx::Error> {
            Ok(Decimal::ZERO)
        }

        async fn open_advance_requests(
            &self,
            _db: &sqlx::PgPool,
            _currency: &str,
        ) -> Result<Decimal, sqlx::Error> {
            Ok(Decimal::ZERO)
        }

        fn is_country_code(&self, _code: &str) -> bool {
            false
        }

        fn sanctions_country_code(&self, _value: &str) -> Option<String> {
            None
        }
    }

    #[test]
    fn all_extracted_routers_construct_without_route_conflicts() {
        let _protected = axum::Router::<AppState>::new()
            .merge(crate::stats::router_with_deps(StubDeps))
            .merge(crate::concierge_expenses::router_with_deps(StubDeps))
            .merge(crate::company_provider_settlements::router_with_deps(
                StubDeps,
            ))
            .merge(crate::order_service_groups::router_with_deps(StubDeps))
            .merge(crate::tax_profiles::router())
            .merge(crate::hotel_statistics::router_with_deps(StubDeps))
            .merge(crate::basket_billing_queue::router_with_deps(StubDeps));
    }
}
