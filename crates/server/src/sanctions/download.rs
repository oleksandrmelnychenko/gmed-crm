//! Daily download of the EU consolidated financial sanctions list.
//!
//! Source: Financial Sanctions Files (FSF) of the European Commission. The
//! public download link of the "full sanctions list", XML format 1.1, carries
//! a fixed token that the Commission publishes in its RSS feed
//! (`webgate.ec.europa.eu/fsd/fsf/public/rss`); no EU Login is needed for it.
//! The list includes the EU transposition of the UN sanctions.
//!
//! Environment:
//! * `SANCTIONS_LIST_URL` overrides the download link (HTTPS only);
//! * `SANCTIONS_LIST_DOWNLOAD=false` switches the download off (environments
//!   without internet); the CEO then uploads the file in the admin settings.

use std::net::IpAddr;
use std::time::Duration;

use reqwest::header::{ACCEPT, CONTENT_LENGTH, CONTENT_TYPE};
use reqwest::{Client, StatusCode, Url, redirect};
use sqlx::Connection;

use super::fsf::MAX_XML_BYTES;
use super::store::{self, ImportOutcome, ImportSource};
use crate::state::AppState;

pub const DEFAULT_SOURCE_URL: &str = "https://webgate.ec.europa.eu/fsd/fsf/public/files/xmlFullSanctionsList_1_1/content?token=dG9rZW4tMjAxNw";
/// A download is attempted when the last success is older than this.
const DOWNLOAD_INTERVAL_HOURS: i64 = 20;
const CHECK_EVERY: Duration = Duration::from_secs(60 * 60);
const FIRST_CHECK_AFTER: Duration = Duration::from_secs(120);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);
const MAX_REDIRECTS: usize = 3;
/// Advisory lock so that only one server instance downloads at a time.
const DOWNLOAD_LOCK_KEY: i64 = 0x5341_4e43_5449_4f4e;

fn is_disallowed_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_multicast()
                || v4.is_broadcast()
                || v4.is_unspecified()
                || (v4.octets()[0] == 100 && (v4.octets()[1] & 0b1100_0000) == 64)
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || v6.is_unique_local()
                || v6.is_unicast_link_local()
                || v6
                    .to_ipv4_mapped()
                    .is_some_and(|v4| is_disallowed_ip(IpAddr::V4(v4)))
        }
    }
}

pub(crate) fn is_allowed_sanctions_url(url: &Url, allowed_override_host: Option<&str>) -> bool {
    if url.scheme() != "https" {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let host_lower = host.trim_end_matches('.').to_ascii_lowercase();
    if host_lower.is_empty()
        || host_lower == "localhost"
        || host_lower.ends_with(".localhost")
        || host_lower.ends_with(".local")
        || host_lower.ends_with(".internal")
    {
        return false;
    }
    if let Ok(ip) = host_lower.trim_matches(['[', ']']).parse::<IpAddr>() {
        let _ = is_disallowed_ip(ip);
        return false;
    }
    if host_lower == "ec.europa.eu" || host_lower.ends_with(".ec.europa.eu") {
        return true;
    }
    allowed_override_host.is_some_and(|override_host| host_lower == override_host)
}

pub fn source_url() -> String {
    std::env::var("SANCTIONS_LIST_URL")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| {
            Url::parse(value).ok().is_some_and(|parsed| {
                let host = parsed
                    .host_str()
                    .map(|h| h.trim_end_matches('.').to_ascii_lowercase());
                is_allowed_sanctions_url(&parsed, host.as_deref())
            })
        })
        .unwrap_or_else(|| DEFAULT_SOURCE_URL.to_string())
}

pub fn automatic_download_enabled() -> bool {
    !matches!(
        std::env::var("SANCTIONS_LIST_DOWNLOAD")
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
            .as_str(),
        "false" | "0" | "off" | "no"
    )
}

#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error("disallowed sanctions source URL")]
    DisallowedUrl,
    #[error("client configuration failed: {0}")]
    Client(reqwest::Error),
    #[error("request failed: {0}")]
    Http(reqwest::Error),
    #[error("source answered HTTP {0}")]
    Status(u16),
    #[error("unexpected content type {0}")]
    ContentType(String),
    #[error("file larger than the allowed size")]
    TooLarge,
}

impl DownloadError {
    pub fn public_code(&self) -> &'static str {
        match self {
            Self::DisallowedUrl => "download_disallowed_url",
            Self::Client(_) => "download_client",
            Self::Http(error) if error.is_timeout() => "download_timeout",
            Self::Http(_) => "download_failed",
            Self::Status(_) => "download_http_status",
            Self::ContentType(_) => "download_content_type",
            Self::TooLarge => "download_too_large",
        }
    }
}

/// Fetches the list file with size, host-allowlist redirect and type checks.
pub async fn fetch_list(url: &str) -> Result<Vec<u8>, DownloadError> {
    let parsed_initial = Url::parse(url).map_err(|_| DownloadError::DisallowedUrl)?;
    let configured_override_host = parsed_initial
        .host_str()
        .map(|h| h.trim_end_matches('.').to_ascii_lowercase());
    if !is_allowed_sanctions_url(&parsed_initial, configured_override_host.as_deref()) {
        return Err(DownloadError::DisallowedUrl);
    }
    let allowed_host_for_redirects = configured_override_host.clone();
    let redirect_policy = redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= MAX_REDIRECTS {
            attempt.error("too many redirects")
        } else if !is_allowed_sanctions_url(attempt.url(), allowed_host_for_redirects.as_deref()) {
            attempt.error("redirect target not allowed")
        } else {
            attempt.follow()
        }
    });

    let client = Client::builder()
        .https_only(true)
        .redirect(redirect_policy)
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(DOWNLOAD_TIMEOUT)
        .user_agent("GMED-Sanctions-Screening/1.0")
        .build()
        .map_err(DownloadError::Client)?;
    let mut response = client
        .get(parsed_initial)
        .header(ACCEPT, "application/xml, text/xml;q=0.9")
        .send()
        .await
        .map_err(DownloadError::Http)?;
    if response.status() != StatusCode::OK {
        return Err(DownloadError::Status(response.status().as_u16()));
    }
    if response
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<usize>().ok())
        .is_some_and(|length| length > MAX_XML_BYTES)
    {
        return Err(DownloadError::TooLarge);
    }
    let content_type = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !(content_type.is_empty()
        || content_type.contains("xml")
        || content_type.starts_with("application/octet-stream"))
    {
        return Err(DownloadError::ContentType(content_type));
    }
    let mut bytes = Vec::with_capacity(32 * 1024 * 1024);
    while let Some(chunk) = response.chunk().await.map_err(DownloadError::Http)? {
        if bytes.len().saturating_add(chunk.len()) > MAX_XML_BYTES {
            return Err(DownloadError::TooLarge);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// Result of one scheduled or manual run.
#[derive(Debug)]
pub enum RunOutcome {
    Skipped,
    Imported(ImportOutcome),
    Failed(&'static str),
}

/// Cancel-safe guard around a PostgreSQL session-level advisory lock.
///
/// On normal exit [`release`] unlocks and returns the clean connection to the
/// pool. If the surrounding future is cancelled or panics before [`release`],
/// [`Drop`] detaches the connection from the pool and closes it in the
/// background so a locked session is never recycled into the SQLx pool and
/// PostgreSQL releases the advisory lock immediately.
struct SessionAdvisoryLockGuard {
    conn: Option<sqlx::pool::PoolConnection<sqlx::Postgres>>,
    key: i64,
}

impl SessionAdvisoryLockGuard {
    async fn try_acquire(db: &sqlx::PgPool, key: i64) -> Result<Option<Self>, sqlx::Error> {
        let mut conn = db.acquire().await?;
        let locked: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
            .bind(key)
            .fetch_one(&mut *conn)
            .await?;
        if locked {
            Ok(Some(Self {
                conn: Some(conn),
                key,
            }))
        } else {
            Ok(None)
        }
    }

    async fn release(mut self) {
        if let Some(mut conn) = self.conn.take()
            && sqlx::query("SELECT pg_advisory_unlock($1)")
                .bind(self.key)
                .execute(&mut *conn)
                .await
                .is_err()
        {
            // Unlock failed; close the detached session so the pool never
            // inherits an ambiguous advisory-lock state.
            let raw = conn.detach();
            let _ = raw.close().await;
        }
    }
}

impl Drop for SessionAdvisoryLockGuard {
    fn drop(&mut self) {
        if let Some(conn) = self.conn.take() {
            let raw = conn.detach();
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                handle.spawn(async move {
                    let _ = raw.close().await;
                });
            }
        }
    }
}

/// Downloads, imports and re-screens when the last success is old enough
/// (or always with `force`). A failure keeps the active version.
pub async fn run_once(state: &AppState, force: bool) -> Result<RunOutcome, sqlx::Error> {
    let Some(lock_guard) =
        SessionAdvisoryLockGuard::try_acquire(&state.db, DOWNLOAD_LOCK_KEY).await?
    else {
        return Ok(RunOutcome::Skipped);
    };
    let outcome = run_locked(state, force).await;
    lock_guard.release().await;
    outcome
}

async fn run_locked(state: &AppState, force: bool) -> Result<RunOutcome, sqlx::Error> {
    if !force {
        let due: bool = sqlx::query_scalar(
            r#"SELECT last_success_at IS NULL
                      OR last_success_at < now() - make_interval(hours => $1)
               FROM sanctions_list_sync_state WHERE id"#,
        )
        .bind(DOWNLOAD_INTERVAL_HOURS as i32)
        .fetch_optional(&state.db)
        .await?
        .unwrap_or(true);
        if !due {
            return Ok(RunOutcome::Skipped);
        }
    }
    store::record_attempt(&state.db).await?;
    let bytes = match fetch_list(&source_url()).await {
        Ok(bytes) => bytes,
        Err(error) => {
            tracing::warn!(error = %error, "EU sanctions list download failed; the active version stays");
            store::record_failure(&state.db, error.public_code()).await?;
            return Ok(RunOutcome::Failed(error.public_code()));
        }
    };
    match store::import_list(state, bytes, ImportSource::Download, None).await {
        Ok(outcome @ ImportOutcome::Unchanged { .. }) => {
            store::record_unchanged(&state.db).await?;
            Ok(RunOutcome::Imported(outcome))
        }
        Ok(outcome @ ImportOutcome::Imported { .. }) => {
            match super::screening::rescreen_all(state).await {
                Ok(report) => tracing::info!(
                    leads = report.leads,
                    patients = report.patients,
                    new_hits = report.new_hits,
                    errors = report.errors,
                    "Re-screened open subjects against the new EU sanctions list"
                ),
                Err(error) => {
                    tracing::error!(error = %error, "Re-screening after a new EU sanctions list failed")
                }
            }
            Ok(RunOutcome::Imported(outcome))
        }
        Err(error) => {
            tracing::warn!(error = %error, "EU sanctions list import failed; the active version stays");
            store::record_failure(&state.db, error.public_code()).await?;
            Ok(RunOutcome::Failed(error.public_code()))
        }
    }
}

/// Hourly check, a download at most every [`DOWNLOAD_INTERVAL_HOURS`].
pub fn spawn_list_scheduler(state: AppState) {
    if !automatic_download_enabled() {
        tracing::info!("EU sanctions list download is switched off (SANCTIONS_LIST_DOWNLOAD)");
        return;
    }
    tokio::spawn(async move {
        tokio::time::sleep(FIRST_CHECK_AFTER).await;
        let mut ticker = tokio::time::interval(CHECK_EVERY);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            ticker.tick().await;
            match run_once(&state, false).await {
                Ok(RunOutcome::Imported(ImportOutcome::Imported {
                    list_date, entries, ..
                })) => tracing::info!(%list_date, entries, "EU sanctions list updated"),
                Ok(_) => {}
                Err(error) => {
                    tracing::error!(error = %error, "EU sanctions list scheduler failed")
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_source_is_the_public_fsf_xml_1_1_link() {
        assert!(
            DEFAULT_SOURCE_URL.starts_with("https://webgate.ec.europa.eu/fsd/fsf/public/files/")
        );
        assert!(DEFAULT_SOURCE_URL.contains("xmlFullSanctionsList_1_1"));
    }

    #[test]
    fn redirect_and_source_url_policy_rejects_private_and_foreign_hosts() {
        let eu = Url::parse(DEFAULT_SOURCE_URL).unwrap();
        assert!(is_allowed_sanctions_url(&eu, None));
        let eu_sub = Url::parse("https://cdn.ec.europa.eu/list.xml").unwrap();
        assert!(is_allowed_sanctions_url(&eu_sub, None));

        for blocked in [
            "http://webgate.ec.europa.eu/list.xml",
            "https://169.254.169.254/latest/meta-data",
            "https://127.0.0.1/list.xml",
            "https://localhost/list.xml",
            "https://ec.europa.eu.evil.example/list.xml",
            "https://evil.example/list.xml",
        ] {
            let parsed = Url::parse(blocked).unwrap();
            assert!(!is_allowed_sanctions_url(&parsed, None), "{blocked}");
        }
    }
}
