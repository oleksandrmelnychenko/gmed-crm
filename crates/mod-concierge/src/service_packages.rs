#![allow(clippy::result_large_err)]

use axum::{
    Json, Router,
    extract::{Extension, Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use chrono::{NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::Value;
use sqlx::Row;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

use gmed_doc_engine::{app_time, patient_notice_language};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use gmed_server_core::{audit, auth::middleware::AuthUser, realtime, state::AppState};
use gmed_shared::money::{self, CommercialRounding};

mod catalog_mutations;
mod catalog_queries;
mod consumption;
mod models_helpers;
mod order_subscription;
mod patient_subscriptions;
#[cfg(test)]
mod tests;

use catalog_mutations::*;
use catalog_queries::*;
use consumption::*;
use models_helpers::*;
use order_subscription::*;
use patient_subscriptions::*;

#[allow(unused_imports)]
pub use models_helpers::{COUNTED_QUANTITY_SQL, subscription_kind};

pub trait ServicePackagesDeps: Clone + Send + Sync + 'static {
    fn resolve_self_patient_id(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<Uuid, axum::response::Response>> + Send;

    fn order_closed_for_new_services(&self) -> axum::response::Response;

    fn require_full_order_read(&self, auth: &AuthUser) -> Result<(), axum::response::Response>;

    fn ensure_billing_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<(), axum::response::Response>> + Send;

    fn has_patient_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn has_patient_edit_access(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn ensure_patient_processing_not_restricted(
        &self,
        state: &AppState,
        patient_id: Uuid,
    ) -> impl std::future::Future<Output = Result<(), axum::response::Response>> + Send;

    fn patient_denied_by_explicit_rule(
        &self,
        state: &AppState,
        auth: &AuthUser,
        patient_id: Uuid,
        change: bool,
    ) -> impl std::future::Future<Output = Result<bool, axum::response::Response>> + Send;

    fn other_representative_payer_sql(&self, invoice: &str, viewer: &str) -> String;

    fn invoice_recipient_value_sql(&self) -> &'static str;

    fn third_party_payer_sql(&self) -> &'static str;
}

pub fn router_with_deps<D: ServicePackagesDeps>(deps: D) -> Router<AppState> {
    let d_my_subs = deps.clone();
    let d_get_ord_sub = deps.clone();
    let d_set_ord_sub = deps.clone();
    let d_list_pt = deps.clone();
    let d_assign_pt = deps.clone();
    let d_consume = deps.clone();
    let d_overage = deps;
    Router::new()
        .route(
            "/me/subscriptions",
            get(move |state, auth| list_my_subscriptions(state, auth, d_my_subs.clone())),
        )
        .route(
            "/service-packages",
            get(list_service_packages).post(create_service_package),
        )
        .route(
            "/service-packages/{package_id}",
            post(update_service_package).delete(delete_service_package),
        )
        .route(
            "/service-packages/{package_id}/price-versions",
            post(create_service_package_price_version),
        )
        .route(
            "/service-packages/{package_id}/price-versions/{price_version_id}",
            post(update_service_package_price_version).delete(delete_service_package_price_version),
        )
        .route(
            "/orders/{order_id}/subscription",
            get(move |state, auth, path| {
                get_order_subscription(state, auth, path, d_get_ord_sub.clone())
            })
            .post(move |state, auth, path, body| {
                set_order_subscription(state, auth, path, body, d_set_ord_sub.clone())
            }),
        )
        .route(
            "/patients/{patient_id}/service-packages",
            get(move |state, auth, path| {
                list_patient_service_packages(state, auth, path, d_list_pt.clone())
            })
            .post(move |state, auth, path, body| {
                assign_patient_service_package(state, auth, path, body, d_assign_pt.clone())
            }),
        )
        .route(
            "/patients/{patient_id}/service-packages/{patient_service_package_id}/consume",
            post(move |state, auth, path, body| {
                create_package_consumption(state, auth, path, body, d_consume.clone())
            }),
        )
        .route(
            "/patients/{patient_id}/service-packages/{patient_service_package_id}/overage-approval",
            post(move |state, auth, path, body| {
                update_overage_approval(state, auth, path, body, d_overage.clone())
            }),
        )
}
