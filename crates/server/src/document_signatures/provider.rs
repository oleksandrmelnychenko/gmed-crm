use std::time::{Duration, Instant};

use base64::{Engine, engine::general_purpose::STANDARD};
use gmed_billing_core::signature_provider::{
    self as core, AccountIdentity, MAX_JSON, RequestOutcome, SkribbleHttpClient,
};
use reqwest::Method;
use secrecy::{ExposeSecret, SecretString};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::Mutex;
use uuid::Uuid;

#[cfg(test)]
pub(super) use gmed_billing_core::signature_provider::signature_entries;
#[allow(unused_imports)]
pub(super) use gmed_billing_core::signature_provider::signature_entries_in;
pub use gmed_billing_core::signature_provider::{
    InvitationOptions, LANGUAGES, Level, MAX_PDF, MAX_SIGNED_PDF, MAX_SIGNING_BUNDLE, Signer,
    VerifiedRequest, custom, is_patient_side, normalize_signers, signs_first,
};

pub fn sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

pub struct Provider {
    http: SkribbleHttpClient,
    username: String,
    key: SecretString,
    pub account: String,
    pub test_mode: bool,
    token: Mutex<Option<(Instant, SecretString)>>,
}

impl Provider {
    #[doc(hidden)]
    pub fn with_test_endpoint(mut self, base: String) -> Self {
        assert!(base.starts_with("http://127.0.0.1:"));
        self.http = self.http.with_base(base);
        self
    }

    pub fn from_env() -> Result<Option<Self>, &'static str> {
        if std::env::var("DOCUMENT_SIGNATURES_ENABLED").unwrap_or_default() != "true" {
            return Ok(None);
        }
        let username =
            std::env::var("SKRIBBLE_USERNAME").map_err(|_| "SKRIBBLE_USERNAME missing")?;
        let key = std::env::var("SKRIBBLE_API_KEY").map_err(|_| "SKRIBBLE_API_KEY missing")?;
        let mode = std::env::var("DOCUMENT_SIGNATURES_MODE").unwrap_or_else(|_| "demo".into());
        Self::new(username, key, &mode).map(Some)
    }

    pub fn new(username: String, key: String, mode: &str) -> Result<Self, &'static str> {
        let test_mode = core::parse_account_mode(&username, &key, mode)?;
        Ok(Self {
            http: SkribbleHttpClient::new()?,
            account: sha256(format!("DE:{username}").as_bytes()),
            username,
            key: key.into(),
            test_mode,
            token: Mutex::new(None),
        })
    }

    pub fn quality(&self) -> &'static str {
        self.quality_for(Level::Qes)
    }

    pub fn quality_for(&self, level: Level) -> &'static str {
        core::quality_for(self.test_mode, level)
    }

    pub fn username(&self) -> &str {
        &self.username
    }

    pub async fn check_connection(&self) -> Result<(), &'static str> {
        *self.token.lock().await = None;
        self.token().await.map(|_| ())
    }

    async fn token(&self) -> Result<SecretString, &'static str> {
        let mut cached = self.token.lock().await;
        if let Some((time, token)) = cached.as_ref()
            && time.elapsed() < Duration::from_secs(900)
        {
            return Ok(token.clone());
        }
        let token: SecretString = self
            .http
            .login(&self.username, self.key.expose_secret())
            .await?
            .into();
        *cached = Some((Instant::now(), token.clone()));
        Ok(token)
    }

    async fn request(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
        max: usize,
    ) -> Result<Vec<u8>, &'static str> {
        let token = self.token().await?;
        match self
            .http
            .request(token.expose_secret(), method, path, body, max)
            .await
        {
            RequestOutcome::Ok(bytes) => Ok(bytes),
            RequestOutcome::AuthRejected => {
                *self.token.lock().await = None;
                Err("provider_request_rejected")
            }
            RequestOutcome::Err(error) => Err(error),
        }
    }

    pub async fn create(
        &self,
        id: Uuid,
        title: &str,
        hash: &str,
        bytes: &[u8],
        signers: &[Signer],
    ) -> Result<Value, &'static str> {
        self.create_with(
            id,
            title,
            hash,
            bytes,
            signers,
            &InvitationOptions::default(),
        )
        .await
    }

    pub async fn create_with(
        &self,
        id: Uuid,
        title: &str,
        hash: &str,
        bytes: &[u8],
        signers: &[Signer],
        options: &InvitationOptions,
    ) -> Result<Value, &'static str> {
        self.token().await.map_err(|_| "provider_login_failed")?;
        let body = core::create_request_body(
            id,
            title,
            hash,
            STANDARD.encode(bytes),
            self.quality_for(options.level),
            signers,
            options,
        );
        let bytes = self
            .request(Method::POST, "/signature-requests", Some(body), MAX_JSON)
            .await?;
        core::parse_json_response(&bytes)
    }

    pub async fn get(&self, id: Uuid) -> Result<Value, &'static str> {
        let bytes = self
            .request(
                Method::GET,
                &format!("/signature-requests/{id}"),
                None,
                MAX_JSON,
            )
            .await?;
        core::parse_json_response(&bytes)
    }

    pub async fn add_attachment(
        &self,
        id: Uuid,
        filename: &str,
        bytes: &[u8],
    ) -> Result<Value, &'static str> {
        let body = core::attachment_request_body(filename, STANDARD.encode(bytes));
        let bytes = self
            .request(
                Method::POST,
                &format!("/signature-requests/{id}/attachments"),
                Some(body),
                MAX_JSON,
            )
            .await?;
        core::parse_json_response(&bytes)
    }

    pub async fn attachment_content(
        &self,
        id: Uuid,
        attachment: Uuid,
    ) -> Result<Vec<u8>, &'static str> {
        self.request(
            Method::GET,
            &format!("/signature-requests/{id}/attachments/{attachment}/content"),
            None,
            MAX_PDF,
        )
        .await
    }

    pub async fn invite(&self, id: Uuid, signers: &[Signer]) -> Result<Value, &'static str> {
        self.invite_in(id, signers, "de").await
    }

    pub async fn invite_in(
        &self,
        id: Uuid,
        signers: &[Signer],
        language: &str,
    ) -> Result<Value, &'static str> {
        let body = core::invite_request_body(id, signers, language);
        let bytes = self
            .request(Method::PUT, "/signature-requests", Some(body), MAX_JSON)
            .await?;
        core::parse_json_response(&bytes)
    }

    pub async fn find(&self, id: Uuid) -> Result<Vec<Value>, &'static str> {
        let bytes = self
            .request(
                Method::GET,
                &format!("/signature-requests?search={id}&page_size=100"),
                None,
                MAX_JSON,
            )
            .await?;
        core::parse_json_response(&bytes)
    }

    pub async fn withdraw(&self, id: Uuid) -> Result<(), &'static str> {
        self.request(
            Method::POST,
            &format!("/signature-requests/{id}/withdraw"),
            Some(json!({})),
            MAX_JSON,
        )
        .await
        .map(|_| ())
    }

    pub async fn delete(&self, id: Uuid) -> Result<(), &'static str> {
        self.request(
            Method::DELETE,
            &format!("/signature-requests/{id}"),
            None,
            MAX_JSON,
        )
        .await
        .map(|_| ())
    }

    pub async fn pdf(&self, id: Uuid, report: bool) -> Result<Vec<u8>, &'static str> {
        let path = if report {
            format!("/signature-requests/{id}/report")
        } else {
            format!("/documents/{id}/content")
        };
        let bytes = self
            .request(Method::GET, &path, None, MAX_SIGNED_PDF)
            .await?;
        core::parse_pdf_response(bytes)
    }

    pub fn validate(
        &self,
        value: &Value,
        id: Uuid,
        hash: &str,
        remote_id: Option<Uuid>,
        signers: &[Signer],
    ) -> Result<VerifiedRequest, &'static str> {
        self.validate_level(value, id, hash, remote_id, signers, Level::Qes)
    }

    pub fn validate_level(
        &self,
        value: &Value,
        id: Uuid,
        hash: &str,
        remote_id: Option<Uuid>,
        signers: &[Signer],
        level: Level,
    ) -> Result<VerifiedRequest, &'static str> {
        core::validate_request_level(
            AccountIdentity {
                username: &self.username,
                test_mode: self.test_mode,
            },
            value,
            id,
            hash,
            remote_id,
            signers,
            level,
        )
    }
}
