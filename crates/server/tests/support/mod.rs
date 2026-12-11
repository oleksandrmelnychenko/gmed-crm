use std::future::Future;
use std::str::FromStr;
use std::sync::{Arc, Mutex, Weak};
use std::{process::Command, thread, time::Duration};

use axum::Extension;
use axum::extract::ConnectInfo;
use sqlx::PgPool;
use sqlx::postgres::PgConnectOptions;
use uuid::Uuid;

use gmed_server::settings::{SettingsCache, TokenSettings};
use gmed_server::state::AppState;

static TEST_BACKEND: Mutex<Weak<TestDatabaseBackend>> = Mutex::new(Weak::new());
/// Serialises creating the shared backend: two tests starting at once used to
/// start two Postgres containers.
static TEST_BACKEND_INIT: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
const TEST_AUDIT_IP_SALT: &str = "test-audit-ip-salt";

/// Explicit entitlement for fixtures testing a paid portal module. Tests of
/// basic access and subscription gating deliberately do not call this helper.
#[allow(dead_code)]
pub async fn seed_active_portal_subscription(pool: &PgPool, patient_id: Uuid, actor: Uuid) {
    let tag = Uuid::new_v4();
    let order: Uuid = sqlx::query_scalar(
        "INSERT INTO orders(order_number,patient_id,phase,status,created_by)
         VALUES($1,$2,'execution','active',$3) RETURNING id",
    )
    .bind(format!("PORTAL-{tag}"))
    .bind(patient_id)
    .bind(actor)
    .fetch_one(pool)
    .await
    .unwrap();
    let package: Uuid = sqlx::query_scalar(
        "INSERT INTO service_packages(package_key,name) VALUES($1,'Synthetic Portal Subscription') RETURNING id",
    ).bind(format!("GMED_ONE_Programm-{tag}")).fetch_one(pool).await.unwrap();
    sqlx::query(
        "INSERT INTO patient_service_packages(patient_id,order_id,package_id,status,portal_visible)
        VALUES($1,$2,$3,'active',true)",
    )
    .bind(patient_id)
    .bind(order)
    .bind(package)
    .execute(pool)
    .await
    .unwrap();
}

#[allow(dead_code)]
pub async fn seed_subscribed_patient_for_user(pool: &PgPool, user_id: Uuid, actor: Uuid) {
    let patient: Uuid = sqlx::query_scalar(
        "INSERT INTO patients(patient_id,first_name,last_name,birth_date,gender,created_by)
        VALUES($1,'Synthetic','Subscriber','1990-01-01','diverse',$2) RETURNING id",
    )
    .bind(format!("P-{}", Uuid::new_v4()))
    .bind(actor)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO patient_assignments(patient_id,user_id,assigned_by) VALUES($1,$2,$3)")
        .bind(patient)
        .bind(user_id)
        .bind(actor)
        .execute(pool)
        .await
        .unwrap();
    seed_active_portal_subscription(pool, patient, actor).await;
}
const TEST_PEER_ADDR: std::net::SocketAddr = std::net::SocketAddr::V4(std::net::SocketAddrV4::new(
    std::net::Ipv4Addr::LOCALHOST,
    40123,
));
#[allow(dead_code)]
const WAIT_UNTIL_ATTEMPTS: usize = 200;
#[allow(dead_code)]
const WAIT_UNTIL_DELAY_MS: u64 = 50;

#[allow(dead_code)]
pub struct TestSuiteContext {
    pub app: axum::Router,
    pub release_app: axum::Router,
    pub state: AppState,
    pub pool: PgPool,
    pub admin_id: Uuid,
    _suite_db: Arc<SuiteDatabase>,
}

struct SuiteDatabase {
    backend: Arc<TestDatabaseBackend>,
    database_name: String,
    pool: PgPool,
    admin_id: Uuid,
}

/// A disposable database for route suites that supply their own minimal schema.
/// Uses the same Docker/env discovery and cleanup as the full migration suites.
#[allow(dead_code)]
pub struct IsolatedSchemaDatabase {
    pub pool: PgPool,
    _suite_db: SuiteDatabase,
}

#[allow(dead_code)]
pub async fn isolated_schema_database() -> Result<IsolatedSchemaDatabase, String> {
    let backend = get_or_create_test_backend().await?;
    let admin_pool = connect_pool(&backend.admin_database_url, "postgres", 1)
        .await
        .map_err(|error| format!("connect test admin database: {error}"))?;
    let database_name = format!("gmed_schema_test_{}", Uuid::new_v4().simple());
    sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"CREATE DATABASE "{database_name}""#
    )))
    .execute(&admin_pool)
    .await
    .map_err(|error| format!("create schema test database: {error}"))?;
    let pool = connect_pool(&backend.admin_database_url, &database_name, 2)
        .await
        .map_err(|error| format!("connect schema test database: {error}"))?;
    Ok(IsolatedSchemaDatabase {
        pool: pool.clone(),
        _suite_db: SuiteDatabase {
            backend,
            database_name,
            pool,
            admin_id: Uuid::nil(),
        },
    })
}

pub async fn suite_context(test_secret: &str) -> Option<TestSuiteContext> {
    let backend = match get_or_create_test_backend().await {
        Ok(backend) => backend,
        Err(error) => {
            if std::env::var_os("TEST_DATABASE_ADMIN_URL").is_some()
                || std::env::var_os("CI").is_some()
            {
                panic!("required integration database backend is unavailable: {error}");
            }
            eprintln!(
                "skipping integration suite: failed to resolve test database backend: {error}"
            );
            return None;
        }
    };
    let suite_db = Arc::new(match create_suite_database(backend).await {
        Ok(suite_db) => suite_db,
        Err(error) => {
            panic!("failed to provision integration database: {error}");
        }
    });
    let app_state = AppState::new(
        suite_db.pool.clone(),
        test_secret,
        SettingsCache::new(TokenSettings::default()),
    )
    .with_audit_sender(gmed_server::audit::spawn_writer(
        suite_db.pool.clone(),
        TEST_AUDIT_IP_SALT.to_string(),
    ));
    let release_app = gmed_server::build_app(app_state.clone())
        .layer(Extension(ConnectInfo(TEST_PEER_ADDR)))
        .layer(Extension(suite_db.clone()));
    let app = gmed_server::build_app_for_role_contract_tests(app_state.clone())
        .layer(Extension(ConnectInfo(TEST_PEER_ADDR)))
        .layer(Extension(suite_db.clone()));

    Some(TestSuiteContext {
        app,
        release_app,
        state: app_state,
        pool: suite_db.pool.clone(),
        admin_id: suite_db.admin_id,
        _suite_db: suite_db,
    })
}

/// The signed document a framework contract needs before staff may set it
/// "signed" (owner decision 2026-10-11): here the scan of the paper copy of
/// the generated contract, signed now. Pass the contract's patient or lead.
#[allow(dead_code)]
pub async fn seed_signed_framework_contract_document(
    pool: &PgPool,
    patient_id: Option<Uuid>,
    lead_id: Option<Uuid>,
    uploaded_by: Uuid,
) -> Uuid {
    let document_id = Uuid::new_v4();
    sqlx::query(
        r#"INSERT INTO documents (
               id, patient_id, lead_id, auto_name, original_filename, art, category,
               status, visibility, is_medical, mime_type, generated_template_id, ursprung,
               version_root_document_id, version_number, uploaded_by,
               signed_at, signed_by, compliance_kind, created_at
           ) VALUES (
               $1, $2, $3, 'Rahmenvertrag (unterschrieben)', 'rahmenvertrag-scan.pdf',
               'framework_contract', 'administrative', 'active', 'internal', false,
               'application/pdf', 'framework_contract', 'paper_signature',
               $1, 1, $4, now(), $4, 'framework_contract',
               -- After the contract even when the WSL clock steps back.
               clock_timestamp() + interval '5 seconds'
           )"#,
    )
    .bind(document_id)
    .bind(patient_id)
    .bind(lead_id)
    .bind(uploaded_by)
    .execute(pool)
    .await
    .expect("seed signed framework contract document");
    document_id
}

/// A patient's consent signed on paper, as "Подписано на бумаге" leaves it
/// (owner decision 2026-10-12: DSGVO consent and the confidentiality release
/// follow signed documents only): the signed scan of the generated document
/// with its compliance kind, and the matching `legal_status` flag set in the
/// same statement like `record_document_signature_tx` does. `kind`: `dsgvo`
/// (Einverständniserklärung) or `confidentiality_release`
/// (Schweigepflichtsentbindung).
#[allow(dead_code)]
pub async fn seed_signed_consent_document(
    pool: &PgPool,
    patient_id: Uuid,
    kind: &str,
    uploaded_by: Uuid,
) -> Uuid {
    let (template, name, flag) = match kind {
        "dsgvo" => (
            "privacy_consents",
            "Einverständniserklärung zur Datenübermittlung",
            "dsgvo_signed",
        ),
        "confidentiality_release" => (
            "confidentiality_release",
            "Schweigepflichtsentbindung",
            "confidentiality_release_signed",
        ),
        other => panic!("not a document-bound legal status kind: {other}"),
    };
    let document_id = Uuid::new_v4();
    sqlx::query(
        r#"WITH signed AS (
               INSERT INTO documents (
                   id, patient_id, auto_name, original_filename, art, category,
                   status, visibility, is_medical, mime_type, generated_template_id, ursprung,
                   version_root_document_id, version_number, uploaded_by,
                   signed_at, signed_by, compliance_kind
               ) VALUES (
                   $1, $2, $3, 'consent-scan.pdf', $4, 'consent', 'active', 'internal', false,
                   'application/pdf', $4, 'paper_signature', $1, 1, $5, now(), $5, $6
               )
               RETURNING patient_id
           )
           UPDATE patients
           SET legal_status = jsonb_set(COALESCE(legal_status, '{}'::jsonb), ARRAY[$7], 'true'::jsonb, true)
           WHERE id = (SELECT patient_id FROM signed)"#,
    )
    .bind(document_id)
    .bind(patient_id)
    .bind(name)
    .bind(template)
    .bind(uploaded_by)
    .bind(kind)
    .bind(flag)
    .execute(pool)
    .await
    .expect("seed signed consent document");
    document_id
}

/// A signed Kostenvoranschlag of the order, stored directly: what the status
/// route needs before a quote may be set to `accepted` (owner decision
/// 2026-11-11 — an estimate is confirmed by its signature, not by a click).
#[allow(dead_code)]
pub async fn seed_signed_order_estimate(pool: &PgPool, order_id: Uuid) -> Uuid {
    let document_id = Uuid::new_v4();
    sqlx::query(
        r#"INSERT INTO documents (
                id, version_root_document_id, patient_id, lead_id, order_id, auto_name,
                art, category, status, visibility, is_medical, uploaded_by,
                generated_template_id, signed_at, generated_bindings, created_at
           )
           SELECT $1, $1, o.patient_id,
                  CASE WHEN o.patient_id IS NULL THEN o.source_lead_id END,
                  o.id, 'Kostenvoranschlag (signed)', 'cost_estimate', 'finance', 'active',
                  'internal', false, (SELECT id FROM users ORDER BY created_at LIMIT 1),
                  'order_cost_estimate', now(),
                  -- Made for the order's current quote, as generation records
                  -- it: an open quote before a rejected or expired one (the
                  -- clock of the test database can step back by seconds, so
                  -- `created_at` alone may name the rejected one).
                  jsonb_build_object('_quote_number',
                      (SELECT q.quote_number FROM quotes q
                       WHERE q.order_id = o.id AND q.status <> 'superseded'
                       ORDER BY q.status IN ('rejected', 'expired'), q.created_at DESC, q.id DESC
                       LIMIT 1)),
                  -- Dated like a generated document: never before the last
                  -- change of the order's terms and never before the order's
                  -- other estimates (it is the newest), also when the clock
                  -- steps back in between.
                  GREATEST(now(), o.client_terms_changed_at, o.prepayment_terms_changed_at,
                           o.payer_terms_changed_at, o.contracting_party_changed_at,
                           (SELECT MAX(d.created_at) + interval '1 millisecond'
                            FROM documents d
                            WHERE d.order_id = o.id
                              AND d.generated_template_id = 'order_cost_estimate'))
           FROM orders o WHERE o.id = $2"#,
    )
    .bind(document_id)
    .bind(order_id)
    .execute(pool)
    .await
    .expect("seed signed order estimate");
    document_id
}

/// Records a paper signature (`POST /documents/{id}/paper-signature`) with a
/// synthetic scan of the signed copy: the proof a generated document needs to
/// count as signed (owner decisions 2026-10-11). Returns the status and body;
/// the body names the signed version (`document_id`).
#[allow(dead_code)]
pub async fn paper_signature(
    app: &axum::Router,
    bearer: &str,
    document_id: &str,
) -> (axum::http::StatusCode, serde_json::Value) {
    use tower::ServiceExt;

    let boundary = format!("----gmed-paper-{}", Uuid::new_v4().simple());
    let mut body = Vec::new();
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"signed-scan.pdf\"\r\nContent-Type: application/pdf\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(b"%PDF-1.4 synthetic signed scan");
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let request = axum::http::Request::builder()
        .method("POST")
        .uri(format!("/api/v1/documents/{document_id}/paper-signature"))
        .header("Authorization", bearer)
        .header(
            "Content-Type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(axum::body::Body::from(body))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
    )
}

#[allow(dead_code)]
pub async fn wait_until<F, Fut>(description: &str, mut predicate: F)
where
    F: FnMut() -> Fut,
    Fut: Future<Output = bool>,
{
    for attempt in 0..WAIT_UNTIL_ATTEMPTS {
        if predicate().await {
            return;
        }

        if attempt + 1 < WAIT_UNTIL_ATTEMPTS {
            tokio::time::sleep(tokio::time::Duration::from_millis(WAIT_UNTIL_DELAY_MS)).await;
        }
    }

    panic!("timed out waiting for condition: {description}");
}

/// Writes an e-invoice (XML or hybrid PDF) a DB test downloaded to
/// `EINVOICE_SAMPLE_DIR`, when set, as `db-<file_name>`, so real invoices of
/// every kind can be checked against the official EN 16931 rules (Mustang,
/// as the CI job `einvoice-validation` does).
#[allow(dead_code)]
pub fn export_einvoice_sample(file_name: &str, bytes: &[u8]) {
    let Ok(dir) = std::env::var("EINVOICE_SAMPLE_DIR") else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        std::path::Path::new(&dir).join(format!("db-{file_name}")),
        bytes,
    )
    .unwrap();
}

async fn get_or_create_test_backend() -> Result<Arc<TestDatabaseBackend>, String> {
    let _init = TEST_BACKEND_INIT.lock().await;
    if let Some(existing) = TEST_BACKEND
        .lock()
        .map_err(|_| "test backend mutex poisoned".to_string())?
        .upgrade()
    {
        return Ok(existing);
    }

    let created = Arc::new(resolve_test_backend().await?);
    *TEST_BACKEND
        .lock()
        .map_err(|_| "test backend mutex poisoned".to_string())? = Arc::downgrade(&created);
    Ok(created)
}

async fn create_suite_database(backend: Arc<TestDatabaseBackend>) -> Result<SuiteDatabase, String> {
    // One-off admin connection used only to CREATE DATABASE; a single
    // connection keeps total connection pressure low when many suites
    // provision their databases in parallel.
    let admin_pool = connect_pool(&backend.admin_database_url, "postgres", 1)
        .await
        .map_err(|error| format!("connect admin database: {error}"))?;
    let database_name = format!(
        "gmed_test_{}_{}",
        std::process::id(),
        Uuid::new_v4().simple()
    );
    let template = migrated_template_database(&backend).await?;
    let create_sql = format!(r#"CREATE DATABASE "{database_name}" TEMPLATE "{template}""#);

    // Copies of one template may collide for a moment ("source database is
    // being accessed by other users"); retry briefly.
    let mut attempt = 0;
    loop {
        match sqlx::query(sqlx::AssertSqlSafe::<&str>(&create_sql))
            .execute(&admin_pool)
            .await
        {
            Ok(_) => break,
            Err(error)
                if attempt < 40 && error.to_string().contains("being accessed by other users") =>
            {
                attempt += 1;
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            Err(error) => return Err(format!("create database {database_name}: {error}")),
        }
    }

    let pool = match connect_pool(
        &backend.admin_database_url,
        &database_name,
        test_database_max_connections(),
    )
    .await
    {
        Ok(pool) => pool,
        Err(error) => {
            let drop_sql = format!(r#"DROP DATABASE IF EXISTS "{database_name}""#);
            let _ = sqlx::query(sqlx::AssertSqlSafe::<&str>(&drop_sql))
                .execute(&admin_pool)
                .await;
            return Err(format!("connect database {database_name}: {error}"));
        }
    };

    // The production hardening migration disables all historical demo
    // credentials. Integration suites explicitly opt the isolated fixture
    // identities back in; production startup never executes this test-only seam.
    sqlx::query(
        "UPDATE users
         SET is_active = true, password_reset_required = false,
             password_changed_at = now(), updated_at = now()
         WHERE email = 'admin@gmed.de'
            OR id::text LIKE 'a0000000-0000-0000-0000-%'",
    )
    .execute(&pool)
    .await
    .map_err(|error| format!("activate test admin in {database_name}: {error}"))?;

    // Invoices are released only once GMED's tax registration is set (§ 14
    // Abs. 4 Nr. 2 UStG); a fresh database has it empty. Suites get a
    // synthetic Steuernummer; the release-block test clears it again.
    sqlx::query(
        "UPDATE system_settings SET value = to_jsonb('143/999/00001'::text)
         WHERE key = 'agency_tax_number'",
    )
    .execute(&pool)
    .await
    .map_err(|error| format!("set test tax number in {database_name}: {error}"))?;

    let admin_id: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
        .bind("admin@gmed.de")
        .fetch_one(&pool)
        .await
        .map_err(|error| format!("load seeded admin from {database_name}: {error}"))?;

    Ok(SuiteDatabase {
        backend,
        database_name,
        pool,
        admin_id,
    })
}

struct TestDatabaseBackend {
    admin_database_url: String,
    docker_container: Option<String>,
    /// A database with every migration applied, made once per backend; each
    /// suite database is a copy of it (`CREATE DATABASE … TEMPLATE`).
    template_database: tokio::sync::OnceCell<String>,
}

async fn resolve_test_backend() -> Result<TestDatabaseBackend, String> {
    if let Ok(url) = std::env::var("TEST_DATABASE_ADMIN_URL") {
        return Ok(TestDatabaseBackend {
            admin_database_url: url,
            docker_container: None,
            template_database: tokio::sync::OnceCell::new(),
        });
    }

    if let Ok(url) = std::env::var("DATABASE_URL") {
        return Ok(TestDatabaseBackend {
            admin_database_url: url,
            docker_container: None,
            template_database: tokio::sync::OnceCell::new(),
        });
    }

    start_docker_postgres().await
}

/// The migrated template of this backend, created on first use: all
/// migrations run once instead of once per test.
async fn migrated_template_database(backend: &TestDatabaseBackend) -> Result<String, String> {
    backend
        .template_database
        .get_or_try_init(|| async {
            if let Some(shared) = shared_template_name()? {
                return shared_migrated_template(&backend.admin_database_url, shared).await;
            }
            let admin_pool = connect_pool(&backend.admin_database_url, "postgres", 1)
                .await
                .map_err(|error| format!("connect admin database: {error}"))?;
            let template = format!(
                "gmed_test_tpl_{}_{}",
                std::process::id(),
                Uuid::new_v4().simple()
            );
            sqlx::query(sqlx::AssertSqlSafe(format!(
                r#"CREATE DATABASE "{template}""#
            )))
            .execute(&admin_pool)
            .await
            .map_err(|error| format!("create template database {template}: {error}"))?;
            let pool = connect_pool(&backend.admin_database_url, &template, 4)
                .await
                .map_err(|error| format!("connect template database {template}: {error}"))?;
            let migrated = gmed_db::run_migrations(&pool).await;
            // A template must have no open connections to be copied.
            pool.close().await;
            if let Err(error) = migrated {
                let _ = sqlx::query(sqlx::AssertSqlSafe(format!(
                    r#"DROP DATABASE IF EXISTS "{template}""#
                )))
                .execute(&admin_pool)
                .await;
                return Err(format!("run migrations for template {template}: {error}"));
            }
            admin_pool.close().await;
            Ok(template)
        })
        .await
        .cloned()
}

/// Advisory lock key held while one process builds the shared template.
const SHARED_TEMPLATE_LOCK: i64 = 0x676d_6564_7470_6c00;

/// `TEST_DATABASE_SHARED_TEMPLATE` names one migrated template for every test
/// process on the server. cargo-nextest runs each test in its own process, so
/// a per-process template would run all migrations once per test. Unset, each
/// process keeps its own template as before. The template is never dropped:
/// set it only for a throwaway server (CI) or to a name that changes with the
/// migrations.
fn shared_template_name() -> Result<Option<String>, String> {
    let Ok(name) = std::env::var("TEST_DATABASE_SHARED_TEMPLATE") else {
        return Ok(None);
    };
    let valid = !name.is_empty()
        && name.len() <= 40
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_');
    if !valid {
        return Err(format!(
            "TEST_DATABASE_SHARED_TEMPLATE must be 1-40 characters of a-z, 0-9 and _: {name:?}"
        ));
    }
    Ok(Some(name))
}

/// The shared migrated template, built by the first process that needs it.
/// The others wait on the advisory lock; the template only gets its name once
/// every migration has run, so a crashed build is never copied.
async fn shared_migrated_template(
    admin_database_url: &str,
    name: String,
) -> Result<String, String> {
    const EXISTS: &str = "SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = $1)";
    let admin_pool = connect_pool(admin_database_url, "postgres", 1)
        .await
        .map_err(|error| format!("connect admin database: {error}"))?;
    let ready: bool = sqlx::query_scalar(EXISTS)
        .bind(&name)
        .fetch_one(&admin_pool)
        .await
        .map_err(|error| format!("look up shared template {name}: {error}"))?;
    if ready {
        admin_pool.close().await;
        return Ok(name);
    }

    let mut lock = admin_pool
        .acquire()
        .await
        .map_err(|error| format!("connect admin database: {error}"))?;
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(SHARED_TEMPLATE_LOCK)
        .execute(&mut *lock)
        .await
        .map_err(|error| format!("lock shared template {name}: {error}"))?;
    let built = async {
        let ready: bool = sqlx::query_scalar(EXISTS)
            .bind(&name)
            .fetch_one(&mut *lock)
            .await
            .map_err(|error| format!("look up shared template {name}: {error}"))?;
        if ready {
            return Ok(());
        }
        let building = format!("{name}_build_{}", std::process::id());
        let drop_building = format!(r#"DROP DATABASE IF EXISTS "{building}""#);
        sqlx::query(sqlx::AssertSqlSafe::<&str>(&drop_building))
            .execute(&mut *lock)
            .await
            .map_err(|error| format!("drop stale template build {building}: {error}"))?;
        sqlx::query(sqlx::AssertSqlSafe(format!(
            r#"CREATE DATABASE "{building}""#
        )))
        .execute(&mut *lock)
        .await
        .map_err(|error| format!("create template database {building}: {error}"))?;
        let pool = connect_pool(admin_database_url, &building, 4)
            .await
            .map_err(|error| format!("connect template database {building}: {error}"))?;
        let migrated = gmed_db::run_migrations(&pool).await;
        // A template must have no open connections to be renamed or copied.
        pool.close().await;
        if let Err(error) = migrated {
            let _ = sqlx::query(sqlx::AssertSqlSafe::<&str>(&drop_building))
                .execute(&mut *lock)
                .await;
            return Err(format!("run migrations for template {building}: {error}"));
        }
        sqlx::query(sqlx::AssertSqlSafe(format!(
            r#"ALTER DATABASE "{building}" RENAME TO "{name}""#
        )))
        .execute(&mut *lock)
        .await
        .map_err(|error| format!("rename template {building} to {name}: {error}"))?;
        Ok(())
    }
    .await;
    let _ = sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(SHARED_TEMPLATE_LOCK)
        .execute(&mut *lock)
        .await;
    drop(lock);
    admin_pool.close().await;
    built.map(|()| name)
}

async fn connect_pool(
    database_url: &str,
    database_name: &str,
    max_connections: u32,
) -> Result<PgPool, sqlx::Error> {
    let connect_options =
        PgConnectOptions::from_str(database_url).map(|options| options.database(database_name));

    gmed_db::pool_options()
        .max_connections(max_connections)
        .min_connections(0)
        .connect_with(connect_options?)
        .await
}

fn test_database_max_connections() -> u32 {
    std::env::var("TEST_DATABASE_MAX_CONNECTIONS")
        .ok()
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(8)
}

async fn start_docker_postgres() -> Result<TestDatabaseBackend, String> {
    let image =
        std::env::var("TEST_DATABASE_IMAGE").unwrap_or_else(|_| "postgres:16-alpine".to_string());
    let container_name = format!(
        "gmed-test-postgres-{}-{}",
        std::process::id(),
        Uuid::new_v4().simple()
    );
    let container_id = docker_stdout(&[
        "run",
        "-d",
        "--rm",
        "--name",
        &container_name,
        "-e",
        "POSTGRES_USER=postgres",
        "-e",
        "POSTGRES_PASSWORD=postgres",
        "-e",
        "POSTGRES_DB=postgres",
        // Trust auth on the loopback-only port: a connection a finished test
        // left half-opened would otherwise sit in the password handshake and
        // DROP DATABASE would wait for it until authentication_timeout
        // (60 s per test); a short timeout kills real handshakes under load
        // instead (requests fail with 500/401). Same as scripts/ci-rust-tests.sh.
        "-e",
        "POSTGRES_HOST_AUTH_METHOD=trust",
        "-p",
        "127.0.0.1::5432",
        &image,
        // A throwaway test server: durability buys nothing here, and every
        // suite creates a database and runs all migrations, so fsync made
        // the CI gate disk-bound (2-5x slower when several runs share it).
        "-c",
        "fsync=off",
        "-c",
        "synchronous_commit=off",
        "-c",
        "full_page_writes=off",
    ])?;

    let port_output = docker_stdout(&["port", &container_id, "5432/tcp"]).inspect_err(|_| {
        let _ = docker_stop(&container_id);
    })?;
    let host_port = parse_docker_port(&port_output)?;
    let admin_database_url = format!("postgres://postgres:postgres@127.0.0.1:{host_port}/postgres");

    for _ in 0..60 {
        if connect_pool(&admin_database_url, "postgres", 1)
            .await
            .is_ok()
        {
            return Ok(TestDatabaseBackend {
                admin_database_url,
                docker_container: Some(container_id),
                template_database: tokio::sync::OnceCell::new(),
            });
        }
        tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;
    }

    let _ = docker_stop(&container_id);
    Err(format!(
        "docker postgres container {container_name} started but never became ready"
    ))
}

fn docker_stdout(args: &[&str]) -> Result<String, String> {
    let output = Command::new("docker")
        .args(args)
        .output()
        .map_err(|error| format!("spawn docker {:?}: {error}", args))?;

    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        Err(format!(
            "docker {:?} failed: {}",
            args,
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

fn parse_docker_port(output: &str) -> Result<u16, String> {
    let trimmed = output.trim();
    let port_str = trimmed
        .rsplit(':')
        .next()
        .ok_or_else(|| format!("unexpected docker port output: {trimmed}"))?;
    port_str
        .parse::<u16>()
        .map_err(|error| format!("parse docker port from '{trimmed}': {error}"))
}

fn docker_stop(container_id: &str) -> Result<(), String> {
    let output = Command::new("docker")
        .args(["stop", container_id])
        .output()
        .map_err(|error| format!("stop docker container {container_id}: {error}"))?;

    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "docker stop {container_id} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

impl Drop for SuiteDatabase {
    fn drop(&mut self) {
        let admin_database_url = self.backend.admin_database_url.clone();
        let database_name = self.database_name.clone();

        let _ = thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();

            let Ok(runtime) = runtime else {
                return;
            };

            runtime.block_on(async move {
                let Ok(admin_pool) = connect_pool(&admin_database_url, "postgres", 1).await else {
                    return;
                };

                let _ = sqlx::query(
                    r#"SELECT pg_terminate_backend(pid)
                       FROM pg_stat_activity
                       WHERE datname = $1
                         AND pid <> pg_backend_pid()"#,
                )
                .bind(&database_name)
                .execute(&admin_pool)
                .await;

                let drop_sql = format!(r#"DROP DATABASE IF EXISTS "{database_name}""#);
                let _ = sqlx::query(sqlx::AssertSqlSafe::<&str>(&drop_sql))
                    .execute(&admin_pool)
                    .await;
                admin_pool.close().await;
            });
        })
        .join();
    }
}

impl Drop for TestDatabaseBackend {
    fn drop(&mut self) {
        if let Some(container_id) = self.docker_container.clone() {
            thread::sleep(Duration::from_millis(200));
            let _ = docker_stop(&container_id);
            return;
        }
        // A shared server outlives the tests: remove this process's template.
        let Some(template) = self.template_database.get().cloned() else {
            return;
        };
        // The shared template serves the other test processes too.
        if shared_template_name().ok().flatten().as_deref() == Some(template.as_str()) {
            return;
        }
        let admin_database_url = self.admin_database_url.clone();
        let _ = thread::spawn(move || {
            let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            runtime.block_on(async move {
                let Ok(admin_pool) = connect_pool(&admin_database_url, "postgres", 1).await else {
                    return;
                };
                let _ = sqlx::query(sqlx::AssertSqlSafe(format!(
                    r#"DROP DATABASE IF EXISTS "{template}""#
                )))
                .execute(&admin_pool)
                .await;
                admin_pool.close().await;
            });
        })
        .join();
    }
}

/// Tags legacy chat messages (inserted without `patient_id`) with their
/// patient where it follows unambiguously: the same backfill the release
/// migration runs (security review F-017/F-020). Idempotent.
#[allow(dead_code)]
pub async fn backfill_legacy_chat_patients(pool: &PgPool) {
    sqlx::raw_sql(include_str!(
        "../../../../migrations/20261211143000_direct_messages_patient_backfill.sql"
    ))
    .execute(pool)
    .await
    .unwrap();
}
