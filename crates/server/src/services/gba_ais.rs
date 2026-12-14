use std::time::Duration;

use secrecy::{ExposeSecret, SecretString};
use uuid::Uuid;

use crate::state::AppState;

pub use gmed_medication_intel::gba_ais::{
    FetchedGbaAisDelivery, GBA_AIS_PUBLIC_URL, GBA_AIS_SCHEDULER_POLL_SECONDS, GBA_AIS_SOURCE_ID,
    GbaAisConnectorError, GbaAisRunOutcome, ParsedGbaAisDelivery,
    complete_gba_ais_job_from_payload, parse_gba_ais_xml, run_gba_ais_once_with_pool,
    set_gba_ais_connector_configured, validate_gba_ais_download_url,
};

pub async fn initialize_gba_ais_connector(state: &AppState, download_url: Option<SecretString>) {
    let validated = download_url
        .as_ref()
        .map(|secret| validate_gba_ais_download_url(secret.expose_secret()))
        .transpose();
    let configured = matches!(&validated, Ok(Some(_)));
    if let Err(error) = set_gba_ais_connector_configured(&state.db, configured).await {
        tracing::error!(error = %error, "failed to update G-BA AIS connector state");
        return;
    }
    let Some(download_url) = download_url else {
        tracing::info!(
            "G-BA AIS connector remains disabled: permanent download URL is not configured"
        );
        return;
    };
    if validated.is_err() {
        tracing::error!("G-BA AIS connector remains disabled: download URL failed the allowlist");
        return;
    }
    spawn_gba_ais_scheduler(state.clone(), download_url);
}

fn spawn_gba_ais_scheduler(state: AppState, download_url: SecretString) {
    let worker_id = format!("gba-ais-{}", Uuid::new_v4().simple());
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(GBA_AIS_SCHEDULER_POLL_SECONDS));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            ticker.tick().await;
            match run_gba_ais_once(&state, &worker_id, &download_url).await {
                Ok(GbaAisRunOutcome::NotClaimed) => {}
                Ok(GbaAisRunOutcome::Completed(result)) => tracing::info!(
                    snapshot_id = %result.snapshot_id,
                    job_status = %result.job_status,
                    duplicate_snapshot = result.duplicate_snapshot,
                    "G-BA AIS ingestion completed"
                ),
                Ok(GbaAisRunOutcome::FailureRecorded { job_id, error_code }) => tracing::warn!(
                    job_id = %job_id,
                    error_code,
                    "G-BA AIS ingestion failed; public error code recorded"
                ),
                Err(error) => tracing::error!(
                    error = %error,
                    "G-BA AIS scheduler could not record its attempt"
                ),
            }
        }
    });
}

pub async fn run_gba_ais_once(
    state: &AppState,
    worker_id: &str,
    download_url: &SecretString,
) -> Result<GbaAisRunOutcome, GbaAisConnectorError> {
    run_gba_ais_once_with_pool(&state.db, worker_id, download_url.expose_secret()).await
}
