use axum::{Json, Router, extract::Query, routing::get};
use serde::Deserialize;
use serde_json::{Value, json};

use gmed_doc_engine::email_address::has_valid_format;
use gmed_server_core::state::AppState;
use gmed_shared::email_domain::{DomainStatus, check_email};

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
