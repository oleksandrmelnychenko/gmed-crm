use axum::{Router, response::Response};
use rust_decimal::Decimal;
use serde_json::Value;
use uuid::Uuid;

use crate::auth::middleware::AuthUser;
use crate::services::order_service_groups::{
    ServiceGroupLinesError, generate_order_service_group_lines_checked,
    preview_order_service_group_lines, service_line_amounts,
};
use crate::state::AppState;

#[allow(unused_imports)]
pub use gmed_mod_analytics::order_service_groups::*;

#[derive(Clone, Copy)]
struct ServerOrderServiceGroupsDeps;

impl OrderServiceGroupsDeps for ServerOrderServiceGroupsDeps {
    fn service_line_amounts(
        &self,
        quantity: Decimal,
        unit_price: Decimal,
        vat_rate: Decimal,
    ) -> Result<(Decimal, Decimal, Decimal), &'static str> {
        service_line_amounts(quantity, unit_price, vat_rate)
    }

    async fn generate_order_service_group_lines_checked(
        &self,
        pool: &gmed_db::DbPool,
        group_id: Uuid,
        override_duplicates: bool,
        confirm_signature_reset: bool,
        actor: Option<Uuid>,
    ) -> Result<GeneratedServiceGroupLinesData, GenerateServiceGroupLinesError> {
        match generate_order_service_group_lines_checked(
            pool,
            group_id,
            override_duplicates,
            confirm_signature_reset,
            actor,
        )
        .await
        {
            Ok(summary) => Ok(GeneratedServiceGroupLinesData {
                generated_count: summary.generated_count,
                updated_count: summary.updated_count,
                skipped_duplicate_count: summary.skipped_duplicate_count,
                leistung_ids: summary.leistung_ids,
            }),
            Err(ServiceGroupLinesError::Database(error)) => {
                Err(GenerateServiceGroupLinesError::Database(error))
            }
            Err(ServiceGroupLinesError::SignedTermsChange(response)) => {
                Err(GenerateServiceGroupLinesError::SignedTermsChange(response))
            }
            Err(ServiceGroupLinesError::OrderClosed) => {
                Err(GenerateServiceGroupLinesError::OrderClosed)
            }
            Err(ServiceGroupLinesError::OrderPaused) => {
                Err(GenerateServiceGroupLinesError::OrderPaused)
            }
            Err(ServiceGroupLinesError::InvalidLine(message)) => {
                Err(GenerateServiceGroupLinesError::InvalidLine(message))
            }
        }
    }

    async fn preview_order_service_group_lines(
        &self,
        pool: &gmed_db::DbPool,
        group_id: Uuid,
        override_duplicates: bool,
    ) -> Result<Value, sqlx::Error> {
        let summary =
            preview_order_service_group_lines(pool, group_id, override_duplicates).await?;
        serde_json::to_value(summary).map_err(|error| sqlx::Error::Protocol(error.to_string()))
    }

    fn order_closed_for_new_services(&self) -> Response {
        super::orders::order_closed_for_new_services()
    }

    fn order_paused_for_new_work(&self) -> Response {
        super::orders::order_paused_for_new_work()
    }

    fn require_full_order_read(&self, auth: &AuthUser) -> Result<(), Response> {
        super::orders::require_full_order_read(auth)
    }

    fn can_access_order_preparation(
        &self,
        state: &AppState,
        auth: &AuthUser,
        order_id: Uuid,
        patient_id: Option<Uuid>,
    ) -> impl std::future::Future<Output = Result<bool, Response>> + Send {
        super::orders::can_access_order_preparation(state, auth, order_id, patient_id)
    }

    fn owns_lead_order(
        &self,
        state: &AppState,
        user_id: Uuid,
        order_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, Response>> + Send {
        super::orders::owns_lead_order(state, user_id, order_id)
    }

    fn patient_denied_by_explicit_rule(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
        change: bool,
    ) -> impl std::future::Future<Output = Result<bool, Response>> + Send {
        super::appointments::patient_denied_by_explicit_rule(state, auth, patient_id, change)
    }
}

pub fn router() -> Router<AppState> {
    router_with_deps(ServerOrderServiceGroupsDeps)
}
