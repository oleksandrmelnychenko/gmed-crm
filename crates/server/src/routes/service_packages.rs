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

use crate::auth::middleware::AuthUser;
use crate::money::{self, CommercialRounding};
use crate::routes::me::resolve_self_patient_id;
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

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
pub(crate) use models_helpers::{COUNTED_QUANTITY_SQL, subscription_kind};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/me/subscriptions", get(list_my_subscriptions))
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
            get(get_order_subscription).post(set_order_subscription),
        )
        .route(
            "/patients/{patient_id}/service-packages",
            get(list_patient_service_packages).post(assign_patient_service_package),
        )
        .route(
            "/patients/{patient_id}/service-packages/{patient_service_package_id}/consume",
            post(create_package_consumption),
        )
        .route(
            "/patients/{patient_id}/service-packages/{patient_service_package_id}/overage-approval",
            post(update_overage_approval),
        )
}
