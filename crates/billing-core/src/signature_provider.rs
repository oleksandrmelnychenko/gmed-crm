use std::collections::HashSet;
use std::time::Duration;

use chrono::{DateTime, Utc};
use gmed_doc_engine::email_address;
pub use gmed_shared::signature_legal::Level;
use reqwest::{Client, Method};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use uuid::Uuid;

pub const MAX_PDF: usize = 25 * 1024 * 1024;
pub const MAX_SIGNING_BUNDLE: usize = 18 * 1024 * 1024;
pub const MAX_SIGNED_PDF: usize = 40 * 1024 * 1024;
pub const MAX_JSON: usize = 2 * 1024 * 1024;
pub const SKRIBBLE_DEFAULT_BASE_URL: &str = "https://api.skribble.de/v2";

pub const LANGUAGES: [&str; 4] = ["de", "en", "fr", "it"];

#[derive(Clone, Debug, Default)]
pub struct InvitationOptions {
    pub level: Level,
    pub message: Option<String>,
    pub language: Option<String>,
}

impl InvitationOptions {
    pub fn language(&self) -> &str {
        self.language
            .as_deref()
            .filter(|language| LANGUAGES.contains(language))
            .unwrap_or("de")
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Signer {
    pub first_name: String,
    pub last_name: String,
    pub email: String,
    pub role: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub positions: Vec<Value>,
}

pub fn signature_entries(signers: &[Signer]) -> Vec<Value> {
    signature_entries_in(signers, "de")
}

pub fn is_patient_side(role: &str) -> bool {
    matches!(role, "client" | "minor")
}

pub fn signs_first(role: &str) -> bool {
    is_patient_side(role) || role == "payer"
}

pub fn signature_entries_in(signers: &[Signer], language: &str) -> Vec<Value> {
    let language = if LANGUAGES.contains(&language) {
        language
    } else {
        "de"
    };
    let ordered = signers.iter().any(|signer| signs_first(&signer.role))
        && signers.iter().any(|signer| !signs_first(&signer.role));
    signers
        .iter()
        .map(|signer| {
            let mut entry = json!({
                "notify": true,
                "language": language,
                "signer_identity_data": {
                    "email_address": signer.email,
                    "first_name": signer.first_name,
                    "last_name": signer.last_name,
                    "language": language
                }
            });
            if ordered {
                entry["sequence"] = json!(if signs_first(&signer.role) { 1 } else { 2 });
            }
            if !signer.positions.is_empty() {
                entry["visual_signature"] = json!({"positions": signer.positions});
            }
            entry
        })
        .collect()
}

pub fn normalize_signers(mut signers: Vec<Signer>) -> Result<Vec<Signer>, &'static str> {
    if !(1..=6).contains(&signers.len()) {
        return Err("signers_count");
    }
    let mut emails = HashSet::new();
    for signer in &mut signers {
        signer.positions.clear();
        signer.first_name = signer.first_name.trim().to_string();
        signer.last_name = signer.last_name.trim().to_string();
        signer.email = signer.email.trim().to_ascii_lowercase();
        if [&signer.first_name, &signer.last_name]
            .iter()
            .any(|s| s.is_empty() || s.len() > 120 || s.chars().any(char::is_control))
        {
            return Err("signer_name");
        }
        if signer.email.trim() != signer.email || !email_address::is_valid_email(&signer.email) {
            return Err("signer_email");
        }
        if !emails.insert(signer.email.clone()) {
            return Err("duplicate_signer");
        }
        if !matches!(
            signer.role.as_str(),
            "client" | "minor" | "payer" | "agency" | "other"
        ) {
            return Err("signer_role");
        }
    }
    Ok(signers)
}

pub fn custom(id: Uuid, hash: &str) -> String {
    format!("gmed:{id}:{hash}")
}

pub fn parse_account_mode(username: &str, key: &str, mode: &str) -> Result<bool, &'static str> {
    let test_mode = match mode {
        "demo" if username.starts_with("api_demo") => true,
        "live" if username.starts_with("api_prod") => false,
        _ => return Err("Signature mode and API account do not match"),
    };
    if key.trim().is_empty() {
        return Err("Empty signature API key");
    }
    Ok(test_mode)
}

pub fn quality_for(test_mode: bool, level: Level) -> &'static str {
    if test_mode { "DEMO" } else { level.as_str() }
}

pub fn create_request_body(
    id: Uuid,
    title: &str,
    hash: &str,
    content_base64: String,
    quality: &str,
    signers: &[Signer],
    options: &InvitationOptions,
) -> Value {
    let mut body = json!({
        "title": title,
        "content": content_base64,
        "content_type": "application/pdf",
        "legislation": "EIDAS",
        "quality": quality,
        "custom": custom(id, hash),
        "attach_on_success": [],
        "signatures": signature_entries_in(signers, options.language()),
    });
    if let Some(message) = options
        .message
        .as_deref()
        .filter(|message| !message.trim().is_empty())
    {
        body["message"] = json!(message);
    }
    body
}

pub fn attachment_request_body(filename: &str, content_base64: String) -> Value {
    json!({
        "filename": filename,
        "content_type": "application/pdf",
        "content": content_base64,
    })
}

pub fn invite_request_body(id: Uuid, signers: &[Signer], language: &str) -> Value {
    json!({
        "id": id,
        "signatures": signature_entries_in(signers, language),
    })
}

pub fn parse_json_response<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, &'static str> {
    serde_json::from_slice(bytes).map_err(|_| "provider_invalid_json")
}

pub fn parse_pdf_response(bytes: Vec<u8>) -> Result<Vec<u8>, &'static str> {
    if !bytes.starts_with(b"%PDF-") {
        return Err("provider_invalid_pdf");
    }
    Ok(bytes)
}

pub enum RequestOutcome {
    Ok(Vec<u8>),
    AuthRejected,
    Err(&'static str),
}

pub struct SkribbleHttpClient {
    client: Client,
    base: String,
}

impl SkribbleHttpClient {
    pub fn new() -> Result<Self, &'static str> {
        Ok(Self {
            client: Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(45))
                .build()
                .map_err(|_| "Signature HTTP client")?,
            base: SKRIBBLE_DEFAULT_BASE_URL.into(),
        })
    }

    pub fn with_base(mut self, base: String) -> Self {
        self.base = base;
        self
    }

    async fn bounded(mut response: reqwest::Response, max: usize) -> Result<Vec<u8>, &'static str> {
        if !response.status().is_success() {
            return Err("provider_http_error");
        }
        if response.content_length().is_some_and(|n| n > max as u64) {
            return Err("provider_response_too_large");
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| "provider_read_error")? {
            if bytes.len() + chunk.len() > max {
                return Err("provider_response_too_large");
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }

    pub async fn login(&self, username: &str, api_key: &str) -> Result<String, &'static str> {
        let body = json!({"username": username, "api-key": api_key});
        let response = self
            .client
            .post(format!("{}/access/login", self.base))
            .header("Content-Type", "application/json")
            .body(body.to_string())
            .send()
            .await
            .map_err(|_| "provider_login_unavailable")?;
        let bytes = Self::bounded(response, 16 * 1024).await?;
        let token = String::from_utf8(bytes)
            .map_err(|_| "provider_login_invalid")?
            .trim()
            .to_string();
        if token.is_empty() {
            return Err("provider_login_invalid");
        }
        Ok(token)
    }

    pub async fn request(
        &self,
        token: &str,
        method: Method,
        path: &str,
        body: Option<Value>,
        max: usize,
    ) -> RequestOutcome {
        let mut request = self
            .client
            .request(method, format!("{}{path}", self.base))
            .bearer_auth(token);
        if let Some(body) = body {
            request = request
                .header("Content-Type", "application/json")
                .body(body.to_string());
        }
        let response = match request.send().await {
            Ok(response) => response,
            Err(_) => return RequestOutcome::Err("provider_unavailable"),
        };
        let status = response.status().as_u16();
        if matches!(status, 401 | 403) {
            return RequestOutcome::AuthRejected;
        }
        if status == 429 {
            return RequestOutcome::Err("provider_rate_limited");
        }
        if status == 404 {
            return RequestOutcome::Err("provider_not_found");
        }
        if matches!(status, 400 | 406 | 413 | 415 | 422) {
            return RequestOutcome::Err("provider_request_rejected");
        }
        match Self::bounded(response, max).await {
            Ok(bytes) => RequestOutcome::Ok(bytes),
            Err(error) => RequestOutcome::Err(error),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct AccountIdentity<'a> {
    pub username: &'a str,
    pub test_mode: bool,
}

impl AccountIdentity<'_> {
    pub fn quality_for(self, level: Level) -> &'static str {
        quality_for(self.test_mode, level)
    }
}

pub struct VerifiedRequest {
    pub id: Uuid,
    pub document_id: Uuid,
    pub status: String,
    pub signed_at: Option<DateTime<Utc>>,
    pub evidence: Value,
}

pub fn validate_request_level(
    account: AccountIdentity<'_>,
    value: &Value,
    id: Uuid,
    hash: &str,
    remote_id: Option<Uuid>,
    signers: &[Signer],
    level: Level,
) -> Result<VerifiedRequest, &'static str> {
    let quality = account.quality_for(level);
    let provider_id = value["id"]
        .as_str()
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or("provider_invalid_id")?;
    let document_id = value["document_id"]
        .as_str()
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or("provider_invalid_document")?;
    if remote_id.is_some_and(|id| id != provider_id)
        || value["custom"] != custom(id, hash)
        || value["owner"] != account.username
        || value["quality"] != quality
        || (!account.test_mode && value["legislation"] != "EIDAS")
    {
        return Err("provider_request_mismatch");
    }
    let status = value["status_overall"]
        .as_str()
        .ok_or("provider_invalid_status")?;
    if !matches!(
        status,
        "OPEN" | "SIGNED" | "DECLINED" | "WITHDRAWN" | "EXPIRED" | "ERROR"
    ) {
        return Err("provider_invalid_status");
    }
    let recipients = value["signatures"]
        .as_array()
        .ok_or("provider_invalid_signers")?;
    if recipients.len() != signers.len() {
        return Err("provider_signers_mismatch");
    }
    let mut evidence = Vec::new();
    let mut seen = HashSet::new();
    let mut signed_at = None;
    for recipient in recipients {
        let email = recipient["account_email"]
            .as_str()
            .filter(|s| s.contains('@'))
            .or_else(|| recipient["signer_identity_data"]["email_address"].as_str())
            .ok_or("provider_invalid_signer")?
            .to_ascii_lowercase();
        let expected = signers
            .iter()
            .find(|s| s.email == email)
            .ok_or("provider_signers_mismatch")?;
        if !seen.insert(email.clone()) {
            return Err("provider_signers_mismatch");
        }
        if status == "SIGNED" {
            if recipient["status_code"] != "SIGNED"
                || recipient["signed_quality"] != quality
                || (!account.test_mode && recipient["signed_legislation"] != "EIDAS")
            {
                return Err("provider_signature_incomplete");
            }
            let time = recipient["signed_at"]
                .as_str()
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .map(|t| t.with_timezone(&Utc))
                .ok_or("provider_signature_time")?;
            if time > Utc::now() + chrono::Duration::minutes(5) {
                return Err("provider_signature_time");
            }
            signed_at = Some(signed_at.map_or(time, |previous: DateTime<Utc>| previous.max(time)));
        }
        evidence.push(json!({
            "email": email,
            "role": expected.role,
            "signature_id": recipient["sid"],
            "status": recipient["status_code"],
            "signed_at": recipient["signed_at"],
            "quality": recipient["signed_quality"],
            "legislation": recipient["signed_legislation"]
        }));
    }
    Ok(VerifiedRequest {
        id: provider_id,
        document_id,
        status: status.to_string(),
        signed_at,
        evidence: json!({
            "provider": "skribble",
            "region": "DE",
            "request_id": provider_id,
            "document_id": document_id,
            "quality": quality,
            "signatures": evidence
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signer(email: &str, role: &str) -> Signer {
        Signer {
            first_name: "Max".to_string(),
            last_name: "Muster".to_string(),
            email: email.to_string(),
            role: role.to_string(),
            positions: Vec::new(),
        }
    }

    #[test]
    fn account_mode_matches_username_prefix_and_requires_key() {
        assert_eq!(parse_account_mode("api_demo_1", "secret", "demo"), Ok(true));
        assert_eq!(
            parse_account_mode("api_prod_1", "secret", "live"),
            Ok(false)
        );
        assert!(parse_account_mode("api_demo_1", "secret", "live").is_err());
        assert!(parse_account_mode("api_prod_1", "secret", "demo").is_err());
        assert!(parse_account_mode("api_demo_1", "   ", "demo").is_err());
    }

    #[test]
    fn normalize_signers_cleans_fields_and_rejects_invalid_entries() {
        let mut s = signer("  Max@Example.DE ", "client");
        s.first_name = " Max ".to_string();
        s.positions = vec![json!({"x": 1})];
        let normalized = normalize_signers(vec![s]).unwrap();
        assert_eq!(normalized[0].first_name, "Max");
        assert_eq!(normalized[0].email, "max@example.de");
        assert!(normalized[0].positions.is_empty());
        assert_eq!(normalize_signers(vec![]).err(), Some("signers_count"));
        assert_eq!(
            normalize_signers(vec![
                signer("dup@example.de", "client"),
                signer("DUP@example.de", "agency")
            ])
            .err(),
            Some("duplicate_signer")
        );
        assert_eq!(
            normalize_signers(vec![signer("max@example.de", "invalid")]).err(),
            Some("signer_role")
        );
    }

    #[test]
    fn signature_entries_order_patient_side_before_agency() {
        let entries = signature_entries(&[
            signer("agency@example.de", "agency"),
            signer("payer@example.de", "payer"),
        ]);
        assert_eq!(entries[0]["sequence"], json!(2));
        assert_eq!(entries[1]["sequence"], json!(1));
        let single_side = signature_entries(&[signer("client@example.de", "client")]);
        assert!(single_side[0].get("sequence").is_none());
    }

    #[test]
    fn validates_signed_request_and_rejects_mismatches() {
        let req_id = Uuid::new_v4();
        let remote_id = Uuid::new_v4();
        let doc_id = Uuid::new_v4();
        let signers = vec![signer("client@example.de", "client")];
        let payload = json!({
            "id": remote_id,
            "document_id": doc_id,
            "owner": "api_prod_test",
            "custom": custom(req_id, "abc"),
            "quality": "QES",
            "legislation": "EIDAS",
            "status_overall": "SIGNED",
            "signatures": [{
                "sid": Uuid::new_v4(),
                "account_email": "client@example.de",
                "status_code": "SIGNED",
                "signed_quality": "QES",
                "signed_legislation": "EIDAS",
                "signed_at": "2026-01-23T10:00:00Z"
            }]
        });
        let account = AccountIdentity {
            username: "api_prod_test",
            test_mode: false,
        };
        let verified = validate_request_level(
            account,
            &payload,
            req_id,
            "abc",
            Some(remote_id),
            &signers,
            Level::Qes,
        )
        .unwrap();
        assert_eq!(verified.id, remote_id);
        assert_eq!(verified.document_id, doc_id);
        assert_eq!(verified.status, "SIGNED");
        assert!(verified.signed_at.is_some());
        assert_eq!(
            validate_request_level(
                account,
                &payload,
                req_id,
                "wrong-hash",
                Some(remote_id),
                &signers,
                Level::Qes,
            )
            .err(),
            Some("provider_request_mismatch")
        );
    }
}
