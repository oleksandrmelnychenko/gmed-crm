use std::net::SocketAddr;

use tower_http::cors::{AllowOrigin, CorsLayer};

use gmed_server::{audit, build_app, config, settings, state, telemetry};

#[tokio::main]
async fn main() {
    telemetry::init_subscriber();

    dotenvy::dotenv().ok();

    let cfg = config::Config::from_env();
    gmed_server::auth::mfa_policy::set_dev_skip_totp(cfg.dev_skip_totp);
    if cfg.dev_skip_totp {
        tracing::warn!("DEV: sign-in asks for no second factor (GMED_DEV_SKIP_TOTP)");
    }
    let signature_provider = gmed_server::document_signatures::provider::Provider::from_env()
        .unwrap_or_else(|error| {
            tracing::error!(error, "Invalid document signing configuration");
            std::process::exit(1);
        });

    if let Err(error) = gmed_server::file_scan::ensure_upload_scanner_ready() {
        tracing::error!(%error, "Required upload malware scanner is unavailable");
        std::process::exit(1);
    }

    let pool = match gmed_db::create_pool(&cfg.database_url).await {
        Ok(p) => p,
        Err(e) => {
            tracing::error!("Failed to connect to database: {e}");
            std::process::exit(1);
        }
    };

    if let Err(e) = gmed_db::run_migrations(&pool).await {
        tracing::error!("Failed to run migrations: {e}");
        std::process::exit(1);
    }
    tracing::info!("Migrations applied");

    let token_settings = match settings::load_from_db(&pool).await {
        Ok(s) => s,
        Err(e) => {
            tracing::error!(
                error = %e,
                "Failed to load token settings from system_settings — falling back to defaults"
            );
            settings::TokenSettings::default()
        }
    };
    tracing::info!(
        access_token_min = token_settings.access_token_minutes,
        refresh_token_days = token_settings.refresh_token_days,
        max_sessions = token_settings.max_sessions_per_user,
        "Token settings loaded"
    );
    let settings_cache = settings::SettingsCache::new(token_settings);

    use secrecy::ExposeSecret;
    let (audit_sender, audit_writer_handle) = audit::spawn_writer_with_handle(
        pool.clone(),
        cfg.audit_ip_salt.expose_secret().to_string(),
    );
    let app_state = state::AppState::new_with_keys(
        pool,
        cfg.jwt_secret.expose_secret().to_string(),
        settings_cache,
        cfg.message_key_registry,
    )
    .with_audit_sender(audit_sender)
    .with_medication_ai(cfg.medication_ai)
    .with_machine_translation(cfg.machine_translation)
    .with_mailer(cfg.mail)
    .with_cors_origin(cfg.cors_origin.clone())
    .with_dev_demo_onboarding(cfg.dev_demo_onboarding)
    .with_mollie_api_url(std::env::var("GMED_MOLLIE_API_URL").ok())
    .with_document_signatures(signature_provider)
    .with_video(cfg.video);
    gmed_server::document_signatures::spawn_worker(app_state.clone());
    gmed_server::mail::delivery::spawn_scheduler(app_state.clone());
    gmed_server::routes::invoices::spawn_auto_dunning_scheduler(app_state.clone());
    gmed_server::services::order_payment_tracking::spawn_scheduler(app_state.clone());
    gmed_server::payments::mollie_payments::spawn_reconciler(app_state.clone());
    gmed_server::video::reconcile::spawn(app_state.clone());
    gmed_server::routes::cases::spawn_medication_expiry_scheduler(app_state.clone());
    gmed_server::routes::orders::spawn_external_invoice_deadline_scheduler(app_state.clone());
    gmed_server::routes::contracts::spawn_quote_expiry_scheduler(app_state.clone());
    gmed_server::routes::appointments::spawn_interpreter_report_billing_sync_scheduler(
        app_state.clone(),
    );
    gmed_server::routes::appointments::spawn_appointment_reminder_delivery_scheduler(
        app_state.clone(),
    );
    gmed_server::routes::patient_recommendations::spawn_recommendation_reminder_scheduler(
        app_state.clone(),
    );
    gmed_server::routes::concierge_operational_items::spawn_concierge_task_reminder_scheduler(
        app_state.clone(),
    );
    gmed_server::services::interpreter_booking_links::spawn_expiry_sweeper(app_state.clone());
    gmed_server::services::compliance_digest::spawn_compliance_digest_scheduler(app_state.clone());
    gmed_server::services::bfarm_rote_hand::spawn_bfarm_rote_hand_scheduler(app_state.clone());
    gmed_server::services::gba_ais::initialize_gba_ais_connector(
        &app_state,
        cfg.gba_ais_download_url,
    )
    .await;
    gmed_server::services::medication_ai_jobs::spawn_medication_ai_worker(app_state.clone());
    spawn_blacklist_purger(app_state.db.clone());
    gmed_server::auth::tokens::spawn_session_sweeper(app_state.clone());
    spawn_message_rewrap_sweeper(app_state.clone());
    spawn_document_blob_sweeper(app_state.clone());
    spawn_document_hash_backfill(app_state.clone());
    spawn_expired_message_sweeper(app_state.clone());
    gmed_server::realtime::spawn_realtime_events_purger(app_state.clone());
    spawn_lead_purger(app_state.clone());
    spawn_patient_retention_sweeper(app_state.clone());
    gmed_server::routes::personnel::integrity::spawn_scheduler(app_state.clone());
    // A minor patient turns 18: the parents' access ends (owner decision 2026-10-20).
    gmed_server::services::coming_of_age::spawn_scheduler(app_state.clone());
    gmed_server::services::document_validity::spawn_scheduler(app_state.clone());
    gmed_server::services::patient_birthdays::spawn_scheduler(app_state.clone());
    // EU sanctions list: daily download, screening queue worker.
    gmed_server::sanctions::download::spawn_list_scheduler(app_state.clone());
    gmed_server::sanctions::screening::spawn_screening_worker(app_state.clone());
    spawn_audit_retention_purger(app_state.db.clone());
    // Contracting party of minors converted before 2026-10-19 (idempotent).
    gmed_server::services::contracting_party_backfill::spawn_once(app_state.db.clone());

    let cors_origins = cfg
        .cors_origin
        .split(',')
        .map(str::trim)
        .filter(|origin| !origin.is_empty())
        .map(str::parse::<http::HeaderValue>)
        .collect::<Result<Vec<_>, _>>()
        .unwrap_or_else(|error| {
            tracing::error!(
                %error,
                value = %cfg.cors_origin,
                "CORS_ORIGIN contains an invalid HTTP origin"
            );
            std::process::exit(1);
        });
    if cors_origins.is_empty() {
        tracing::error!("CORS_ORIGIN must contain at least one allowed origin");
        std::process::exit(1);
    }
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list(cors_origins))
        .allow_methods([
            http::Method::GET,
            http::Method::POST,
            http::Method::PUT,
            http::Method::PATCH,
            http::Method::DELETE,
        ])
        .allow_headers([
            http::header::AUTHORIZATION,
            http::header::CONTENT_TYPE,
            http::header::ACCEPT,
            http::HeaderName::from_static("x-patient-id"),
            http::HeaderName::from_static("x-auth-transport"),
            // The payer's own link: token and session travel only in headers.
            http::HeaderName::from_static("x-payer-link"),
            http::HeaderName::from_static("x-payer-session"),
        ])
        .allow_credentials(true);

    // Prometheus instrumentation. The pair is built BEFORE the app so
    // the layer can wrap every request and the handle can be moved into
    // the dedicated metrics-only HTTP listener (spawned below). The
    // layer goes outside rate_limit so 429s are still counted as
    // requests — otherwise rate-limit storms become invisible in
    // metrics, which defeats the whole alerting setup.
    let (prometheus_layer, metric_handle) = axum_prometheus::PrometheusMetricLayerBuilder::new()
        .with_default_metrics()
        .build_pair();

    // Register `# HELP` text for every business counter declared in
    // `business_metrics`. Must run AFTER the recorder is installed by
    // the builder above; a describe before recorder install is a
    // silent no-op.
    gmed_server::business_metrics::describe_all();

    // DNS check of e-mail domains (`email_domain`); `GMED_EMAIL_DOMAIN_CHECK=off`
    // turns it off where the server has no outside DNS.
    if !std::env::var("GMED_EMAIL_DOMAIN_CHECK")
        .is_ok_and(|value| value.eq_ignore_ascii_case("off"))
    {
        gmed_server::email_domain::enable();
    }

    if let Some(metrics_addr) = cfg.metrics_listen {
        let handle_for_route = metric_handle.clone();
        tokio::spawn(async move {
            let metrics_app: axum::Router = axum::Router::new().route(
                "/metrics",
                axum::routing::get(move || {
                    let handle = handle_for_route.clone();
                    async move { handle.render() }
                }),
            );
            match tokio::net::TcpListener::bind(metrics_addr).await {
                Ok(listener) => {
                    tracing::info!(addr = %metrics_addr, "Metrics endpoint listening");
                    if let Err(e) = axum::serve(listener, metrics_app).await {
                        tracing::error!(error = %e, "Metrics server exited");
                    }
                }
                Err(e) => {
                    // A failed bind on the metrics port is not fatal to
                    // the application — log and carry on. Observability
                    // should never take down the service it observes.
                    tracing::error!(
                        addr = %metrics_addr,
                        error = %e,
                        "Failed to bind metrics endpoint — continuing without /metrics"
                    );
                }
            }
        });
    }

    // Security-header baseline is applied inside `build_app` so integration
    // tests exercise it too; here we only add the CORS layer (which needs
    // config-time origin values), the PII-safe HTTP tracing layer, and
    // the Prometheus instrumentation.
    let app = build_app(app_state)
        .layer(cors)
        .layer(telemetry::http_trace_layer())
        .layer(prometheus_layer);

    tracing::info!("Server starting on {}", cfg.listen_addr);

    let listener = match tokio::net::TcpListener::bind(cfg.listen_addr).await {
        Ok(l) => l,
        Err(e) => {
            tracing::error!("Failed to bind {}: {e}", cfg.listen_addr);
            std::process::exit(1);
        }
    };

    // `into_make_service_with_connect_info` injects ConnectInfo<SocketAddr>
    // into every request's extensions. The audit middleware reads this to
    // hash the peer IP, and `tower_governor::PeerIpKeyExtractor` reads it
    // for per-IP rate limiting. Without this the rate limiter silently
    // collapses into a single global bucket.
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await
    .unwrap_or_else(|e| {
        tracing::error!("Server error: {e}");
        std::process::exit(1);
    });

    audit_writer_handle.shutdown().await;
    tracing::info!("Server shut down gracefully");
}

fn spawn_document_hash_backfill(state: state::AppState) {
    // Hashes the files stored before `documents.content_sha256` existed
    // (duplicate warning, owner 2026-12-13), 200 per pass until none is left.
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(90)).await;
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(120));
        loop {
            ticker.tick().await;
            match gmed_server::routes::documents::backfill_document_content_hashes(&state.db, 200)
                .await
            {
                Ok((0, _)) => break,
                Ok((scanned, filled)) => {
                    tracing::info!(scanned, filled, "Document content hash backfill")
                }
                Err(e) => tracing::warn!(error = %e, "Document content hash backfill failed"),
            }
        }
    });
}

fn spawn_document_blob_sweeper(state: state::AppState) {
    // Seals legacy plaintext document files and re-seals files on retired keys,
    // 200 per pass; the first pass starts a minute after boot.
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(600));
        loop {
            ticker.tick().await;
            if std::env::var("GMED_DOCUMENT_ENCRYPTION_DISABLED")
                .ok()
                .is_some_and(|value| matches!(value.trim(), "1" | "true" | "yes" | "on"))
            {
                continue;
            }
            match gmed_server::routes::key_rotation::rewrap_document_files(
                &state.message_keys,
                std::path::Path::new("uploads/documents"),
                200,
            )
            .await
            {
                Ok(report) if report.sealed_plaintext + report.rewrapped + report.failed > 0 => {
                    tracing::info!(
                        sealed_plaintext = report.sealed_plaintext,
                        rewrapped = report.rewrapped,
                        failed = report.failed,
                        scanned = report.scanned,
                        "Document blob encryption sweep"
                    );
                }
                Ok(_) => {}
                Err(e) => tracing::warn!(error = %e, "Document blob sweep failed"),
            }
        }
    });
}

fn spawn_message_rewrap_sweeper(state: state::AppState) {
    // Re-encrypts up to 200 rows every 10 minutes onto the active key.
    // Designed to be fail-safe — errors are logged but never crash the loop.
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(600));
        ticker.tick().await; // skip initial fire
        loop {
            ticker.tick().await;
            match gmed_server::routes::key_rotation::rewrap_messages(
                &state.db,
                &state.message_keys,
                200,
            )
            .await
            {
                Ok(report) if report.messages_rewrapped > 0 => {
                    tracing::info!(
                        rewrapped = report.messages_rewrapped,
                        attachments = report.attachments_rewrapped,
                        remaining = report.remaining_old_rows,
                        active_key = %report.active_key_id,
                        "Periodic message key rewrap"
                    );
                }
                Ok(_) => {}
                Err(e) => tracing::warn!(error = ?e, "Periodic rewrap failed"),
            }
        }
    });
}

fn spawn_expired_message_sweeper(state: state::AppState) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(60));
        let mut orphan_sweep_ticks = 0_u8;
        ticker.tick().await;
        loop {
            ticker.tick().await;
            let purged =
                gmed_server::routes::messages::purge_expired_messages_batch(&state, None).await;
            if purged > 0 {
                tracing::info!(purged, "Expired chat message sweep complete");
            }
            let (migrated, errors) =
                gmed_server::routes::messages::migrate_legacy_chat_attachments_batch(&state).await;
            if migrated > 0 || errors > 0 {
                tracing::info!(
                    migrated,
                    errors,
                    "Legacy chat attachment migration sweep complete"
                );
            }
            orphan_sweep_ticks = orphan_sweep_ticks.wrapping_add(1);
            if orphan_sweep_ticks >= 15 {
                orphan_sweep_ticks = 0;
                let (deleted, errors) =
                    gmed_server::routes::messages::reconcile_orphan_chat_attachments_batch(&state)
                        .await;
                if deleted > 0 || errors > 0 {
                    tracing::info!(deleted, errors, "Chat attachment reconciliation complete");
                }
            }
        }
    });
}

/// Enforces GDPR Art. 5(1)(e) Storage Limitation on the lead table.
/// Once per day the sweeper calls `leads::auto_purge_stale_archived`,
/// which anonymises every lead that has been sitting in an archived or
/// failed state past the retention window configured in
/// `system_settings.cleanup_archived_leads_days` (default 180 days).
///
/// The sweeper is fail-safe: a DB error logs a warning and the loop
/// continues, so one bad day never leaves the next day unattended.
fn spawn_patient_retention_sweeper(state: state::AppState) {
    // The full sweep once a day, an hour after boot so the migration backfill
    // has settled. In between, every hour, privacy requests whose hold ended
    // return to the queue, so that happens on the hold date.
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(3_600)).await;
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(3_600));
        let mut hour: u32 = 0;
        loop {
            ticker.tick().await;
            if hour.is_multiple_of(24) {
                match gmed_server::routes::retention::flag_expired_patient_files(&state).await {
                    Ok(report)
                        if report.flagged > 0
                            || report.requeued > 0
                            || report.business_requeued > 0 =>
                    {
                        tracing::info!(
                            retention_days = report.retention_days,
                            flagged = report.flagged,
                            requeued = report.requeued,
                            business_requeued = report.business_requeued,
                            "Patient file retention sweep raised or requeued privacy requests"
                        )
                    }
                    Ok(_) => {}
                    Err(e) => tracing::warn!(error = %e, "Patient file retention sweep failed"),
                }
            } else {
                match gmed_server::routes::retention::requeue_expired_retention_holds(&state).await
                {
                    Ok(requeued) if requeued > 0 => tracing::info!(
                        requeued,
                        "Privacy requests returned to the queue after their hold"
                    ),
                    Ok(_) => {}
                    Err(e) => tracing::warn!(error = %e, "Retention hold requeue failed"),
                }
                // An erasure that waited for open orders and invoices comes
                // back once they are closed (QA 2026-10-12 B2-10).
                match gmed_server::routes::retention::requeue_closed_business_holds(&state).await {
                    Ok(requeued) if requeued > 0 => tracing::info!(
                        requeued,
                        "Erasure requests returned to the queue after their open business closed"
                    ),
                    Ok(_) => {}
                    Err(e) => tracing::warn!(error = %e, "Open-business hold requeue failed"),
                }
            }
            hour = hour.wrapping_add(1);
        }
    });
}

fn spawn_lead_purger(state: state::AppState) {
    tokio::spawn(async move {
        // Every hour, the first pass five minutes after boot. A daily
        // interval that skipped its first tick never ran: every deploy
        // restarted the 24 hours (DEV audit 2026-10-23), so no lead was
        // ever warned or purged. Both sweeps are idempotent (a purged lead
        // leaves the subject set, the warning is stamped once per lead, a
        // blocked purge is told at most once a week), so the hourly pass
        // only makes the 14-day deadline hold to the hour.
        tokio::time::sleep(std::time::Duration::from_secs(300)).await;
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(3_600));
        loop {
            ticker.tick().await;
            match gmed_server::routes::leads::auto_purge_stale_archived(&state).await {
                Ok(report) if report.scanned > 0 => {
                    tracing::info!(
                        retention_days = report.retention_days,
                        scanned = report.scanned,
                        anonymized = report.anonymized,
                        errors = report.errors,
                        "Lead auto-purge sweep complete"
                    );
                }
                Ok(_) => {}
                Err(e) => {
                    tracing::error!(error = %e, "Lead auto-purge sweep failed");
                }
            }
            // Leads that did not qualify within their window and have no
            // signed consent (docs/engineering/03_lead-retention-policy_ua.md).
            match gmed_server::routes::leads::auto_purge_unqualified_leads(&state).await {
                Ok(report)
                    if report.scanned > 0
                        || report.warned > 0
                        || report.reminded > 0
                        || report.purged > 0 =>
                {
                    tracing::info!(
                        scanned = report.scanned,
                        purged = report.purged,
                        blocked = report.blocked,
                        warned = report.warned,
                        reminded = report.reminded,
                        errors = report.errors,
                        "Unqualified lead sweep complete"
                    );
                }
                Ok(_) => {}
                Err(e) => {
                    tracing::error!(error = %e, "Unqualified lead sweep failed");
                }
            }
        }
    });
}

fn spawn_blacklist_purger(pool: gmed_db::DbPool) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(3600));
        ticker.tick().await;
        loop {
            ticker.tick().await;
            match gmed_server::auth::blacklist::purge_expired(&pool).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(rows = n, "Purged expired access-token blacklist rows"),
                Err(e) => tracing::warn!(error = %e, "Blacklist purge failed"),
            }
        }
    });
}

/// Applies the two-tier audit retention policy immediately on startup and
/// then once per day. Raw `http_request` rows use the short technical window;
/// meaningful domain and security events keep the longer compliance window.
fn spawn_audit_retention_purger(pool: gmed_db::DbPool) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(86_400));
        loop {
            ticker.tick().await;
            match audit::purge_expired(&pool).await {
                Ok(report) if report.deleted > 0 => tracing::info!(
                    deleted = report.deleted,
                    technical_days = report.technical_days,
                    meaningful_days = report.meaningful_days,
                    "Audit retention sweep complete"
                ),
                Ok(_) => {}
                Err(error) => tracing::warn!(error = %error, "Audit retention sweep failed"),
            }
        }
    });
}

async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(e) = tokio::signal::ctrl_c().await {
            tracing::warn!(error = %e, "Ctrl+C handler failed; graceful shutdown via SIGINT disabled");
            std::future::pending::<()>().await;
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(e) => {
                tracing::warn!(error = %e, "SIGTERM handler install failed; graceful shutdown via SIGTERM disabled");
                std::future::pending::<()>().await;
            }
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => tracing::info!("Received Ctrl+C"),
        () = terminate => tracing::info!("Received SIGTERM"),
    }
}
