use axum::{Json, Router, extract::Query, routing::get};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::email_address::has_valid_format;
use crate::email_domain::{DomainStatus, check_email};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new().route("/me/email-check", get(email_check))
}

#[derive(Deserialize)]
struct EmailCheckQuery {
    email: String,
}

async fn email_check(Query(query): Query<EmailCheckQuery>) -> Json<Value> {
    let email = query.email.trim();
    if !has_valid_format(email) {
        return Json(json!({ "format_valid": false, "domain": Value::Null }));
    }
    let status: DomainStatus = check_email(email).await;
    Json(json!({ "format_valid": true, "domain": status.as_str() }))
}
