use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::audit;
use crate::auth::{middleware::AuthUser, password, password_policy};
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use sqlx::Row;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/staff-directory", get(list_staff_directory))
        .route("/users", get(list_users).post(create_user))
        .route("/users/{user_id}", get(get_user))
        .route("/users/{user_id}/update", post(update_user))
        .route("/users/{user_id}/deactivate", post(deactivate_user))
        .route("/users/{user_id}/activate", post(activate_user))
        .route("/users/{user_id}/unlock", post(unlock_user))
        .route("/users/{user_id}/reset-password", post(reset_password))
}

#[derive(Serialize)]
struct UserResponse {
    id: Uuid,
    email: String,
    name: String,
    role: String,
    is_active: bool,
    failed_login_attempts: i32,
    locked_until: Option<chrono::DateTime<chrono::Utc>>,
    /// End of the latest running sign-in pause of the account at one client
    /// address (`auth::login_throttle`); such a pause leaves `locked_until`
    /// empty. Filled by the list and detail endpoints ([`fill_login_pauses`]).
    login_paused_until: Option<chrono::DateTime<chrono::Utc>>,
    password_changed_at: Option<chrono::DateTime<chrono::Utc>>,
    /// The person must replace the password at the next login (onboarding
    /// with a one-time password or an administrator reset).
    password_reset_required: bool,
    /// An authenticator app is enrolled and confirmed.
    totp_enrolled: bool,
    /// Sessions (token families) that are not revoked.
    active_sessions: i64,
    /// Start of the most recent session; `None` when the person never signed in.
    last_login_at: Option<chrono::DateTime<chrono::Utc>>,
    created_at: chrono::DateTime<chrono::Utc>,
    updated_at: chrono::DateTime<chrono::Utc>,
    /// Returned exactly once, in the response that generated it. Never
    /// stored, logged or audited.
    #[serde(skip_serializing_if = "Option::is_none")]
    one_time_password: Option<String>,
}

/// Columns shared by every `users` projection: the account row plus the
/// second-factor and session summary the administration screen shows.
const USER_SELECT_COLUMNS: &str = r#"users.id, users.email, users.name, users.role, users.is_active,
    users.failed_login_attempts, users.locked_until, users.password_changed_at,
    users.password_reset_required, users.created_at, users.updated_at,
    EXISTS (
        SELECT 1 FROM user_totp t
        WHERE t.user_id = users.id AND t.confirmed_at IS NOT NULL
    ) AS totp_enrolled,
    (
        SELECT count(*) FROM token_families tf
        WHERE tf.user_id = users.id AND NOT tf.is_revoked
    ) AS active_sessions,
    (
        SELECT max(tf.created_at) FROM token_families tf
        WHERE tf.user_id = users.id
    ) AS last_login_at"#;

fn user_response_from_row(r: &sqlx::postgres::PgRow) -> UserResponse {
    UserResponse {
        id: r.try_get("id").unwrap_or_else(|_| Uuid::nil()),
        email: r.try_get("email").unwrap_or_default(),
        name: r.try_get("name").unwrap_or_default(),
        role: r.try_get("role").unwrap_or_default(),
        is_active: r.try_get("is_active").unwrap_or(false),
        failed_login_attempts: r.try_get("failed_login_attempts").unwrap_or(0),
        locked_until: r.try_get("locked_until").unwrap_or(None),
        login_paused_until: None,
        password_changed_at: r.try_get("password_changed_at").unwrap_or(None),
        password_reset_required: r.try_get("password_reset_required").unwrap_or(false),
        totp_enrolled: r.try_get("totp_enrolled").unwrap_or(false),
        active_sessions: r.try_get("active_sessions").unwrap_or(0),
        last_login_at: r.try_get("last_login_at").unwrap_or(None),
        created_at: r
            .try_get("created_at")
            .unwrap_or_else(|_| chrono::Utc::now()),
        updated_at: r
            .try_get("updated_at")
            .unwrap_or_else(|_| chrono::Utc::now()),
        one_time_password: None,
    }
}

/// Fills `login_paused_until`: after too many wrong passwords the account is
/// paused for the address that typed them (`auth::login_throttle`, QA E-19)
/// while `users.locked_until` stays empty, so the administration showed a
/// person who cannot sign in as simply "active" and offered no unlock
/// (QA 2026-11-10, E F-4). A failed lookup leaves the field empty.
async fn fill_login_pauses(state: &AppState, users: &mut [UserResponse]) {
    if users.is_empty() {
        return;
    }
    let subjects: Vec<String> = users
        .iter()
        .map(|user| state.audit_sender.hash_login_subject(&user.email))
        .collect();
    let rows = match sqlx::query(
        "SELECT subject_hash, max(locked_until) AS paused_until
         FROM login_attempt_throttle
         WHERE subject_hash = ANY($1) AND locked_until > now()
         GROUP BY subject_hash",
    )
    .bind(&subjects)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::warn!(%error, "Failed to load sign-in pauses");
            return;
        }
    };
    let pauses: std::collections::HashMap<String, chrono::DateTime<chrono::Utc>> = rows
        .iter()
        .filter_map(|row| {
            let subject: String = row.try_get("subject_hash").ok()?;
            let until: Option<chrono::DateTime<chrono::Utc>> = row.try_get("paused_until").ok()?;
            Some((subject, until?))
        })
        .collect();
    for (user, subject) in users.iter_mut().zip(&subjects) {
        user.login_paused_until = pauses.get(subject).copied();
    }
}

#[derive(Serialize)]
struct StaffDirectoryEntry {
    id: Uuid,
    email: String,
    name: String,
    role: String,
}

#[derive(Deserialize)]
struct CreateUserRequest {
    email: String,
    name: String,
    /// Omitted: the server generates a one-time password, returns it once and
    /// forces a change at the first login.
    password: Option<String>,
    /// Required, without a default: a forgotten choice must not grant a
    /// role. A missing field reads as empty and is refused with
    /// `422 role_required` (QA 2026-11-12 D-6).
    #[serde(default)]
    role: String,
}

#[derive(Deserialize)]
struct UpdateUserRequest {
    name: Option<String>,
    role: Option<String>,
    email: Option<String>,
}

#[derive(Deserialize, Default)]
struct ResetPasswordRequest {
    /// Omitted (or `generate: true`): the server generates a one-time
    /// password and returns it once. Either way the person must change the
    /// password at the next login.
    new_password: Option<String>,
    generate: Option<bool>,
}

#[derive(Serialize)]
struct ResetPasswordResponse {
    password_reset_required: bool,
    sessions_revoked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    one_time_password: Option<String>,
}

/// Chooses between the administrator-supplied password and a generated one.
/// Returns the password and whether it was generated.
fn resolve_reset_password(req: ResetPasswordRequest) -> (String, bool) {
    let generate = req.generate.unwrap_or(false);
    match req.new_password {
        Some(password) if !generate && !password.is_empty() => (password, false),
        _ => (password_policy::generate_one_time_password(), true),
    }
}

#[derive(Deserialize)]
struct ListUsersQuery {
    search: Option<String>,
    role: Option<String>,
    active_only: Option<bool>,
    assignable_only: Option<bool>,
}

const VALID_ROLES: &[&str] = &[
    "ceo",
    "ceo_assistant",
    "patient_manager",
    "teamlead_interpreter",
    "interpreter",
    "concierge",
    "billing",
    "sales",
    "it_admin",
    "patient",
];

/// Whether changing `target` (deactivating it or moving it off the `ceo`
/// role) would leave the company without any active CEO account.
pub(crate) fn would_remove_last_ceo(
    target_role: &str,
    target_is_active: bool,
    other_active_ceos: i64,
) -> bool {
    target_role == "ceo" && target_is_active && other_active_ceos == 0
}

async fn count_other_active_ceos<'e, E>(executor: E, target: Uuid) -> Result<i64, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    sqlx::query_scalar("SELECT count(*) FROM users WHERE role = 'ceo' AND is_active AND id <> $1")
        .bind(target)
        .fetch_one(executor)
        .await
}

fn last_ceo_protected() -> axum::response::Response {
    (
        StatusCode::CONFLICT,
        Json(serde_json::json!({
            "error": "last_ceo_protected",
            "message": "The last active CEO account cannot be deactivated or demoted",
        })),
    )
        .into_response()
}

/// The role of a portal login: every patient and every lead (a lead gets a
/// `patient` account at creation) signs in with it.
pub(crate) const PORTAL_ROLE: &str = "patient";

/// Patient portal accounts are created and linked only by the CEO/PM portal
/// activation (`POST /patients/{id}/portal-account/activate`), never by the
/// generic user administration (owner decision 2026-09-28, Q14).
#[allow(clippy::result_large_err)]
fn reject_patient_role(role: &str) -> Result<(), axum::response::Response> {
    if role == PORTAL_ROLE {
        Err(err_code(
            StatusCode::UNPROCESSABLE_ENTITY,
            "portal_role_not_assignable",
            "Patient accounts are created through the patient portal activation",
        ))
    } else {
        Ok(())
    }
}

/// A role change never crosses the line between a portal login (patient or
/// lead) and a staff login, for any administrator: an external person must
/// not get a staff workspace, and a staff account must not become a portal
/// login (QA E-30, 2026-10-11).
#[allow(clippy::result_large_err)]
pub(crate) fn ensure_role_change_stays_on_its_side(
    current_role: &str,
    new_role: &str,
) -> Result<(), axum::response::Response> {
    if (current_role == PORTAL_ROLE) != (new_role == PORTAL_ROLE) {
        Err(err_code(
            StatusCode::UNPROCESSABLE_ENTITY,
            "portal_role_change_forbidden",
            "Portal accounts (patients and leads) and staff accounts cannot be converted into each other",
        ))
    } else {
        Ok(())
    }
}

/// Portal accounts belong to the patient or lead record: the generic user
/// administration (`users.manage`, i.e. the IT admin) neither sees nor
/// changes them. They are managed through the lead row and the patient card
/// by the roles that issue them (CEO, Patient Manager); the CEO
/// (`patients.edit` together with `users.manage`) keeps every action here
/// (QA E-05, 2026-10-11).
pub(crate) fn can_manage_portal_accounts(auth: &AuthUser) -> bool {
    auth.can(Capability::UsersManage) && auth.can(Capability::PatientsEdit)
}

/// Whether portal accounts appear in the user administration lists (users,
/// sessions, pending logins) of the signed-in administrator.
pub(crate) fn can_see_portal_accounts(auth: &AuthUser) -> bool {
    auth.can(Capability::PatientsView)
}

fn portal_account_managed_elsewhere() -> axum::response::Response {
    err_code(
        StatusCode::FORBIDDEN,
        "portal_account_managed_elsewhere",
        "Portal accounts of patients and leads are managed in the lead or patient record",
    )
}

/// Whether another account already uses `email`, compared case-insensitively
/// like the login (owner decision 2026-09-28, Q12).
async fn email_taken<'e, E>(
    executor: E,
    email: &str,
    except_user: Option<Uuid>,
) -> Result<bool, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    sqlx::query_scalar(
        "SELECT EXISTS(
             SELECT 1 FROM users
             WHERE lower(btrim(email)) = lower(btrim($1))
               AND ($2::uuid IS NULL OR id <> $2)
         )",
    )
    .bind(email)
    .bind(except_user)
    .fetch_one(executor)
    .await
}

/// The address already belongs to another account. The code lets the UI say
/// so in the viewer's language (QA 2026-11-10, E F-8).
fn email_already_exists() -> axum::response::Response {
    err_code(
        StatusCode::CONFLICT,
        "email_already_exists",
        "Email already exists",
    )
}

/// Assigning or managing the `ceo` role is reserved to the CEO
/// (`users.manage_ceo`); the technical admin manages every other staff role,
/// the CEO Assistant included (owner decision 2026-09-20, QA E-4 2026-11-30).
/// The CEO is told of such an account change
/// ([`account_change_needs_ceo_notice`]).
#[allow(clippy::result_large_err)]
pub(crate) fn ensure_can_assign_role(
    auth: &AuthUser,
    role: &str,
) -> Result<(), axum::response::Response> {
    if role == "ceo" {
        auth.require_capability(Capability::UsersManageCeo)
    } else {
        Ok(())
    }
}

/// Any operation that targets an existing CEO account needs
/// `users.manage_ceo`; other accounts need only `users.manage`.
#[allow(clippy::result_large_err)]
pub(crate) async fn ensure_can_manage_target(
    state: &AppState,
    auth: &AuthUser,
    user_id: Uuid,
) -> Result<(), axum::response::Response> {
    auth.require_capability(Capability::UsersManage)?;
    ensure_can_act_on_account(state, auth, user_id).await
}

/// The CEO guard of [`ensure_can_manage_target`] for security actions on an
/// existing account that another capability admits (`admin.security`,
/// `admin.sessions`: unlock, forced password change, the admin-approval MFA
/// flag, forced logout, pending logins). The technical admin runs them for
/// every staff account but an existing CEO's, which only the CEO
/// (`users.manage_ceo`) changes; portal accounts of patients and leads stay
/// with the lead and patient record ([`can_manage_portal_accounts`]).
/// Answers 404 for an unknown account.
#[allow(clippy::result_large_err)]
pub(crate) async fn ensure_can_act_on_account(
    state: &AppState,
    auth: &AuthUser,
    user_id: Uuid,
) -> Result<(), axum::response::Response> {
    let target_role: Option<String> = sqlx::query_scalar("SELECT role FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, target = %user_id, "Failed to load target user role");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load user")
        })?;
    match target_role {
        None => Err(err(StatusCode::NOT_FOUND, "User not found")),
        Some(role) if role == PORTAL_ROLE => {
            if can_manage_portal_accounts(auth) {
                Ok(())
            } else {
                Err(portal_account_managed_elsewhere())
            }
        }
        Some(role) => ensure_can_assign_role(auth, &role),
    }
}

/// Whether accounts of `role` reach patient or finance data (capability
/// registry). The technical admin's own role and portal logins do not.
pub(crate) fn role_reaches_patient_or_finance_data(role: &str) -> bool {
    serde_json::from_value::<Role>(serde_json::Value::String(role.to_string()))
        .map(|role| {
            role != Role::Patient
                && role.can_any(&[
                    Capability::PatientsView,
                    Capability::LeadsView,
                    Capability::InvoicesView,
                ])
        })
        .unwrap_or(false)
}

/// Whether the CEO is told about this account change: the caller manages
/// users without `users.manage_ceo` (the technical admin, who holds no
/// patient or finance access) and the account's role has such access.
pub(crate) fn account_change_needs_ceo_notice(auth: &AuthUser, role: &str) -> bool {
    !auth.can(Capability::UsersManageCeo) && role_reaches_patient_or_finance_data(role)
}

pub(crate) const ACCOUNT_CHANGE_NOTIFICATION_KIND: &str = "security_account_change";

/// Tells every active CEO that the technical admin opened, moved or took
/// over an account with patient or finance access (`change`: `created`,
/// `role_changed`, `password_reset`, `totp_reset`). The action itself is not
/// blocked (owner decision 2026-09-20: IT Admin manages users except CEO);
/// the CEO sees it at once. A no-op for other callers and roles.
pub(crate) async fn notify_ceos_of_account_change(
    state: &AppState,
    auth: &AuthUser,
    target_user_id: Uuid,
    target_role: &str,
    change: &str,
) {
    if !account_change_needs_ceo_notice(auth, target_role) {
        return;
    }
    let names = sqlx::query(
        r#"SELECT (SELECT name FROM users WHERE id = $1) AS actor_name,
                  (SELECT name FROM users WHERE id = $2) AS target_name"#,
    )
    .bind(auth.user_id)
    .bind(target_user_id)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();
    let actor_name: Option<String> = names
        .as_ref()
        .and_then(|row| row.try_get::<Option<String>, _>("actor_name").ok())
        .flatten();
    let target_name: Option<String> = names
        .as_ref()
        .and_then(|row| row.try_get::<Option<String>, _>("target_name").ok())
        .flatten();
    let params = serde_json::json!({
        "change": change,
        "role": target_role,
        "actor_name": actor_name,
        "target_name": target_name,
    });
    let rows = sqlx::query(
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, params)
           SELECT u.id, $1::text, 'Account with patient or finance access changed by an administrator',
                  $2::text, 'user', $3::uuid, $4::jsonb
           FROM users u
           WHERE u.is_active = true AND u.role = 'ceo'
           RETURNING id, user_id"#,
    )
    .bind(ACCOUNT_CHANGE_NOTIFICATION_KIND)
    .bind(format!(
        "{} ({change}): {} — role {target_role}. Check the change in the activity log.",
        actor_name.as_deref().unwrap_or("An administrator"),
        target_name.as_deref().unwrap_or("an account"),
    ))
    .bind(target_user_id)
    .bind(params)
    .fetch_all(&state.db)
    .await;
    match rows {
        Ok(rows) => {
            for row in rows {
                let (Ok(notification_id), Ok(recipient)) = (
                    row.try_get::<Uuid, _>("id"),
                    row.try_get::<Uuid, _>("user_id"),
                ) else {
                    continue;
                };
                crate::realtime::publish_notification_event(
                    state,
                    recipient,
                    "notification.created",
                    Some(notification_id),
                    serde_json::json!({ "entity_type": "user", "entity_id": target_user_id }),
                )
                .await;
            }
        }
        Err(error) => {
            tracing::error!(%error, target = %target_user_id, change, "Notify CEO about an account change");
        }
    }
}

/// The role of an account, empty when it is unknown.
pub(crate) async fn account_role(state: &AppState, user_id: Uuid) -> String {
    sqlx::query_scalar::<_, String>("SELECT role FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
        .unwrap_or_default()
}

fn validate_create(req: &CreateUserRequest) -> Result<(), &'static str> {
    if !crate::email_address::is_valid_email(&req.email) {
        return Err("Invalid email");
    }
    // A name of only spaces names nobody (QA 2026-11-11 V-16).
    if req.name.trim().is_empty() || req.name.len() > 200 {
        return Err("Name must be 1-200 characters");
    }
    if !VALID_ROLES.contains(&req.role.as_str()) {
        return Err("Invalid role");
    }
    Ok(())
}

async fn list_users(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListUsersQuery>,
) -> impl IntoResponse {
    auth.require_capability(Capability::UsersView)?;

    if let Some(ref role) = query.role
        && !VALID_ROLES.contains(&role.as_str())
    {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid role"));
    }

    let search_pattern = format!("%{}%", query.search.unwrap_or_default());
    let active_only = query.active_only.unwrap_or(false);
    let assignable_only = query.assignable_only.unwrap_or(false);

    let list_sql = format!(
        r#"SELECT {USER_SELECT_COLUMNS}
           FROM users
           WHERE ($1::text = '%%'
                  OR email ILIKE $1
                  OR name ILIKE $1)
             AND ($2::text IS NULL OR role = $2)
             AND ($3::bool = false OR is_active = true)
             AND (
                $4::bool = false
                OR role IN (
                    'patient_manager',
                    'teamlead_interpreter',
                    'interpreter',
                    'concierge'
                )
             )
             -- Portal accounts of patients and leads are patient data: only a
             -- role that sees patients lists them (QA E-05).
             AND ($5::bool OR role <> 'patient')
             -- Hide external/unspecified provider staff (Внешний / не указано):
             -- they must not appear in the Users & Roles table. External
             -- interpreter profiles follow the same rule.
             AND NOT (
                (
                    EXISTS (
                        SELECT 1
                        FROM provider_person_contacts pc
                        JOIN provider_staff s ON s.id = pc.staff_id
                        WHERE pc.contact_kind = 'email'
                          AND lower(btrim(pc.value)) = lower(btrim(users.email))
                          AND s.status IN ('external', 'unknown')
                    )
                    AND NOT EXISTS (
                        SELECT 1
                        FROM provider_person_contacts pc
                        JOIN provider_staff s ON s.id = pc.staff_id
                        WHERE pc.contact_kind = 'email'
                          AND lower(btrim(pc.value)) = lower(btrim(users.email))
                          AND s.status IN ('active', 'inactive')
                    )
                )
                OR EXISTS (
                    SELECT 1
                    FROM interpreter_profile_details d
                    WHERE d.user_id = users.id
                      AND d.employment_kind = 'external'
                )
                OR EXISTS (
                    SELECT 1
                    FROM interpreter_profiles p
                    WHERE p.user_id = users.id
                      AND p.profile->>'employmentKind' = 'external'
                )
                OR EXISTS (
                    SELECT 1
                    FROM interpreter_standalone_profiles sp
                    WHERE sp.email IS NOT NULL
                      AND lower(btrim(sp.email)) = lower(btrim(users.email))
                      AND COALESCE(sp.profile->>'employmentKind', 'external') = 'external'
                )
             )
           ORDER BY is_active DESC, created_at DESC"#
    );
    match sqlx::query(sqlx::AssertSqlSafe::<&str>(&list_sql))
        .bind(search_pattern)
        .bind(query.role)
        .bind(active_only)
        .bind(assignable_only)
        .bind(can_see_portal_accounts(&auth))
        .fetch_all(&state.db)
        .await
    {
        Ok(rows) => {
            let mut users: Vec<UserResponse> = rows.iter().map(user_response_from_row).collect();
            fill_login_pauses(&state, &mut users).await;
            Ok(Json(users))
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to list users");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to list users",
            ))
        }
    }
}

async fn list_staff_directory(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListUsersQuery>,
) -> Result<Json<Vec<StaffDirectoryEntry>>, axum::response::Response> {
    // Work contacts, read-only. The CEO assistant reads what the CEO reads
    // (owner decision 2026-10-11) and changes nothing here: the individual
    // access rules behind the list stay with the CEO (`routes/staff_access`).
    auth.require_any_role(&[Role::Ceo, Role::CeoAssistant, Role::Concierge])?;

    let search_pattern = format!("%{}%", query.search.unwrap_or_default());
    // Every active staff account except external interpreters (owner
    // decision 2026-11-12, screens QA D-5): the `interpreter` role is the
    // external contractor role; the interpreter team lead is internal staff
    // (RBAC matrix: team context, planning, report approval) and is listed,
    // unless an interpreter profile marks the account as external.
    let rows = sqlx::query(
        r#"SELECT id, email, name, role
           FROM users
           WHERE is_active = true
             AND role NOT IN ('patient', 'interpreter')
             AND NOT EXISTS (
                SELECT 1
                FROM interpreter_profile_details d
                WHERE d.user_id = users.id
                  AND d.employment_kind = 'external'
             )
             AND NOT EXISTS (
                SELECT 1
                FROM interpreter_profiles p
                WHERE p.user_id = users.id
                  AND p.profile->>'employmentKind' = 'external'
             )
             AND ($1::text = '%%' OR name ILIKE $1 OR email ILIKE $1)
           ORDER BY name ASC"#,
    )
    .bind(search_pattern)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "Failed to list staff directory");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to list staff directory",
        )
    })?;

    let entries = rows
        .into_iter()
        .map(|row| StaffDirectoryEntry {
            id: row.try_get("id").unwrap_or_else(|_| Uuid::nil()),
            email: row.try_get("email").unwrap_or_default(),
            name: row.try_get("name").unwrap_or_default(),
            role: row.try_get("role").unwrap_or_default(),
        })
        .collect::<Vec<_>>();

    Ok(Json(entries))
}

async fn get_user(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(user_id): Path<Uuid>,
) -> impl IntoResponse {
    auth.require_capability(Capability::UsersView)?;

    let detail_sql = format!(
        "SELECT {USER_SELECT_COLUMNS} FROM users WHERE users.id = $1 AND ($2::bool OR users.role <> 'patient')"
    );
    match sqlx::query(sqlx::AssertSqlSafe::<&str>(&detail_sql))
        .bind(user_id)
        .bind(can_see_portal_accounts(&auth))
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(r)) => {
            let mut user = user_response_from_row(&r);
            fill_login_pauses(&state, std::slice::from_mut(&mut user)).await;
            Ok(Json(user))
        }
        Ok(None) => Err(err(StatusCode::NOT_FOUND, "User not found")),
        Err(e) => {
            tracing::error!(error = %e, "Failed to get user");
            Err(err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to get user"))
        }
    }
}

async fn create_user(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CreateUserRequest>,
) -> impl IntoResponse {
    auth.require_capability(Capability::UsersManage)?;
    if body.role.trim().is_empty() {
        return Err(err_code(
            StatusCode::UNPROCESSABLE_ENTITY,
            "role_required",
            "Choose a role for the new user",
        ));
    }
    ensure_can_assign_role(&auth, &body.role)?;
    reject_patient_role(&body.role)?;

    let mut body = body;
    body.email = body.email.trim().to_string();
    if let Err(msg) = validate_create(&body) {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, msg));
    }
    if let Some(password) = body.password.as_deref() {
        let rules = match state.db.acquire().await {
            Ok(mut conn) => password_policy::load_password_policy_rules(&mut conn).await,
            Err(_) => password_policy::PasswordPolicyRules::default(),
        };
        if let Err(msg) = password_policy::validate_password_policy_with_rules(password, rules) {
            return Err(err(StatusCode::UNPROCESSABLE_ENTITY, msg));
        }
    }

    if email_is_blocked_external_staff(&state.db, &body.email).await {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "External contractors cannot be created as user accounts",
        ));
    }
    match email_taken(&state.db, &body.email, None).await {
        Ok(false) => {}
        Ok(true) => return Err(email_already_exists()),
        Err(e) => {
            tracing::error!(error = %e, "Failed to check e-mail uniqueness");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create user",
            ));
        }
    }

    // Without a password the account is onboarded with a one-time password:
    // it is returned once to the administrator, who hands it over out of
    // band (no SMTP). Either way the administrator knows the first password,
    // so the person always replaces it at the first login.
    let (password, one_time) = match body.password {
        Some(password) => (password, false),
        None => (password_policy::generate_one_time_password(), true),
    };
    let hash = match password::hash_password_async(password.clone()).await {
        Ok(h) => h,
        Err(e) => {
            tracing::error!(error = %e, "Failed to hash password");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create user",
            ));
        }
    };

    let insert_sql = format!(
        r#"WITH inserted AS (
               INSERT INTO users (email, password_hash, name, role, password_reset_required)
               VALUES ($1, $2, $3, $4, $5)
               RETURNING *
           )
           SELECT {USER_SELECT_COLUMNS} FROM inserted AS users"#
    );
    match sqlx::query(sqlx::AssertSqlSafe::<&str>(&insert_sql))
        .bind(&body.email)
        .bind(hash)
        .bind(&body.name)
        .bind(&body.role)
        .bind(true)
        .fetch_one(&state.db)
        .await
    {
        Ok(row) => {
            let mut created = user_response_from_row(&row);
            tracing::info!(
                created_by = %auth.user_id,
                new_user = %created.id,
                role = %body.role,
                one_time_password = one_time,
                "User created"
            );

            state.audit_sender.try_send(audit::domain_event(
                "create_user",
                Some(auth.user_id),
                "user",
                Some(created.id),
                serde_json::json!({
                    "role": body.role,
                    "email": body.email,
                    "one_time_password": one_time,
                    "password_reset_required": created.password_reset_required,
                    "ceo_notified": account_change_needs_ceo_notice(&auth, &body.role),
                }),
            ));
            crate::realtime::publish_admin_event(
                &state,
                Some(auth.user_id),
                "user.created",
                "user",
                created.id,
                serde_json::json!({
                    "role": created.role.clone(),
                    "email": created.email.clone(),
                }),
            )
            .await;
            notify_ceos_of_account_change(&state, &auth, created.id, &body.role, "created").await;

            if one_time {
                created.one_time_password = Some(password);
            }
            let mut resp = (StatusCode::CREATED, Json(created)).into_response();
            resp.headers_mut().insert(
                axum::http::header::CACHE_CONTROL,
                axum::http::HeaderValue::from_static("no-store, no-cache, must-revalidate"),
            );
            Ok(resp)
        }
        Err(e) if e.to_string().contains("unique") => Err(email_already_exists()),
        Err(e) => {
            tracing::error!(error = %e, "Failed to create user");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create user",
            ))
        }
    }
}

async fn update_user(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(user_id): Path<Uuid>,
    Json(body): Json<UpdateUserRequest>,
) -> impl IntoResponse {
    ensure_can_manage_target(&state, &auth, user_id).await?;
    if let Some(ref role) = body.role {
        ensure_can_assign_role(&auth, role)?;
    }

    if let Some(ref role) = body.role
        && !VALID_ROLES.contains(&role.as_str())
    {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid role"));
    }
    let mut body = body;
    body.email = body.email.map(|email| email.trim().to_string());
    if let Some(ref email) = body.email
        && !crate::email_address::is_valid_email(email)
    {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid email"));
    }
    // A name of only spaces names nobody (QA 2026-11-11 V-16).
    if let Some(ref name) = body.name
        && (name.trim().is_empty() || name.len() > 200)
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Name must be 1-200 characters",
        ));
    }

    let mut tx = state.db.begin().await.map_err(|e| {
        tracing::error!(error = %e, user_id = %user_id, "Failed to start user update transaction");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update user")
    })?;

    let current =
        sqlx::query("SELECT name, role, email, is_active FROM users WHERE id = $1 FOR UPDATE")
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, "DB error");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update user")
            })?
            .ok_or_else(|| err(StatusCode::NOT_FOUND, "User not found"))?;

    let current_name: String = current
        .try_get("name")
        .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update user"))?;
    let current_role: String = current
        .try_get("role")
        .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update user"))?;
    let current_email: String = current
        .try_get("email")
        .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update user"))?;
    let new_name = body.name.as_deref().unwrap_or(&current_name);
    let new_role = body.role.as_deref().unwrap_or(&current_role);
    let new_email = body.email.as_deref().unwrap_or(&current_email);
    let role_changed = new_role != current_role.as_str();
    if role_changed {
        ensure_role_change_stays_on_its_side(&current_role, new_role)?;
    }
    if new_email != current_email.as_str() {
        match email_taken(&mut *tx, new_email, Some(user_id)).await {
            Ok(false) => {}
            Ok(true) => return Err(email_already_exists()),
            Err(e) => {
                tracing::error!(error = %e, user_id = %user_id, "Failed to check e-mail uniqueness");
                return Err(err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update user",
                ));
            }
        }
    }

    if role_changed && current_role == "ceo" {
        // Serialize concurrent CEO demotions/deactivations so two active CEOs
        // cannot both be removed in parallel.
        sqlx::query("SELECT pg_advisory_xact_lock(7421001)")
            .execute(&mut *tx)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, user_id = %user_id, "Failed to lock CEO guard");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update user")
            })?;
        let current_is_active: bool = current.try_get("is_active").unwrap_or(false);
        let other_active_ceos = count_other_active_ceos(&mut *tx, user_id)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, user_id = %user_id, "Failed to count active CEO accounts");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update user")
            })?;
        if would_remove_last_ceo(&current_role, current_is_active, other_active_ceos) {
            return Err(last_ceo_protected());
        }
    }

    // Nobody changes their own role, whatever their rights: a second
    // administrator decides it (deactivating oneself is refused as well).
    if role_changed && user_id == auth.user_id {
        return Err(err_code(
            StatusCode::FORBIDDEN,
            "own_role_change_forbidden",
            "You cannot change your own role",
        ));
    }

    let row = sqlx::query(
        r#"UPDATE users
           SET name = $2,
               role = $3,
               email = $4,
               access_revision = access_revision + CASE WHEN $5 THEN 1 ELSE 0 END
           WHERE id = $1
           RETURNING id, email, name, role, is_active, failed_login_attempts, locked_until,
                     password_changed_at, password_reset_required, created_at, updated_at"#,
    )
    .bind(user_id)
    .bind(new_name)
    .bind(new_role)
    .bind(new_email)
    .bind(role_changed)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, user_id = %user_id, "Failed to update user");
        if e.to_string().contains("unique") {
            email_already_exists()
        } else {
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update user")
        }
    })?;

    let email_changed = new_email != current_email.as_str();
    let mut revoked_profile_assignments = 0_u64;
    let mut revoked_direct_rules = 0_u64;
    let mut revoked_patient_assignments = 0_u64;
    if role_changed {
        sqlx::query(
            "UPDATE pending_logins SET status = 'rejected', resolved_at = now()
             WHERE user_id = $1 AND status IN ('pending', 'approved')",
        )
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, user_id = %user_id, "Failed to reject pending logins after role change");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update user")
        })?;

        revoked_profile_assignments = sqlx::query(
            r#"UPDATE staff_access_profile_assignments
               SET revoked_at = now(), revoked_by = $2
               WHERE user_id = $1 AND revoked_at IS NULL"#,
        )
        .bind(user_id)
        .bind(auth.user_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, user_id = %user_id, "Failed to revoke access profile after role change");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update user")
        })?
        .rows_affected();

        revoked_direct_rules = sqlx::query(
            r#"UPDATE staff_user_access_rules
               SET revoked_at = now(), revoked_by = $2
               WHERE user_id = $1 AND revoked_at IS NULL"#,
        )
        .bind(user_id)
        .bind(auth.user_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, user_id = %user_id, "Failed to revoke direct access after role change");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update user")
        })?
        .rows_affected();

        // If the new role does not hold PatientsView (e.g. moved to sales/it_admin),
        // revoke active patient assignments atomically so no stale patient links survive.
        let new_role_can_view_patients =
            Role::parse(new_role).is_some_and(|r| r.can(Capability::PatientsView));
        if !new_role_can_view_patients {
            revoked_patient_assignments = sqlx::query(
                r#"UPDATE patient_assignments
                   SET revoked_at = now(), revoked_by = $2
                   WHERE user_id = $1 AND revoked_at IS NULL"#,
            )
            .bind(user_id)
            .bind(auth.user_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, user_id = %user_id, "Failed to revoke patient assignments after role change");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update user")
            })?
            .rows_affected();
        }

        crate::auth::tokens::revoke_all_families_in_tx(&mut tx, user_id, "user_role_changed")
            .await
            .map_err(|e| {
                tracing::error!(error = %e, user_id = %user_id, "Failed to revoke sessions after role change");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update user")
            })?;
    }

    // The session and second-factor summary is not part of the RETURNING row;
    // the list endpoint refreshes it.
    let response = user_response_from_row(&row);

    let audit_action = if role_changed {
        "revoke_user_resource_access_on_role_change"
    } else {
        "update_user"
    };
    let should_notify_ceo =
        (role_changed || email_changed) && account_change_needs_ceo_notice(&auth, &response.role);
    audit::write_in_transaction(
        &mut tx,
        &audit::domain_diff_event(
            audit_action,
            Some(auth.user_id),
            "user",
            Some(user_id),
            serde_json::json!({
                "name": current_name,
                "role": current_role,
                "email": current_email,
            }),
            serde_json::json!({
                "name": response.name,
                "role": response.role,
                "email": response.email,
                "revoked_profile_assignments": revoked_profile_assignments,
                "revoked_direct_rules": revoked_direct_rules,
                "revoked_patient_assignments": revoked_patient_assignments,
                "ceo_notified": should_notify_ceo,
            }),
        ),
    )
    .await
    .map_err(|e| {
        tracing::error!(error = %e, user_id = %user_id, "Failed to audit user update");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update user")
    })?;

    tx.commit().await.map_err(|e| {
        tracing::error!(error = %e, user_id = %user_id, "Failed to commit user update");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to update user")
    })?;
    crate::realtime::publish_admin_event(
        &state,
        Some(auth.user_id),
        "user.updated",
        "user",
        user_id,
        serde_json::json!({
            "role": response.role.clone(),
            "email": response.email.clone(),
        }),
    )
    .await;

    if role_changed {
        notify_ceos_of_account_change(&state, &auth, user_id, &response.role, "role_changed").await;
    } else if email_changed {
        notify_ceos_of_account_change(&state, &auth, user_id, &response.role, "email_changed")
            .await;
    }

    Ok(Json(response))
}

async fn deactivate_user(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(user_id): Path<Uuid>,
) -> impl IntoResponse {
    ensure_can_manage_target(&state, &auth, user_id).await?;

    if user_id == auth.user_id {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Cannot deactivate yourself",
        ));
    }

    let failed = |e: sqlx::Error| {
        tracing::error!(error = %e, target = %user_id, "Failed to deactivate user");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to deactivate user",
        )
    };
    let mut tx = state.db.begin().await.map_err(failed)?;

    // Serialize last-CEO protection inside the deactivation transaction.
    sqlx::query("SELECT pg_advisory_xact_lock(7421001)")
        .execute(&mut *tx)
        .await
        .map_err(failed)?;

    let target = sqlx::query("SELECT role, is_active FROM users WHERE id = $1 FOR UPDATE")
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(failed)?;
    if let Some(target) = target {
        let target_role: String = target.try_get("role").unwrap_or_default();
        let target_is_active: bool = target.try_get("is_active").unwrap_or(false);
        let other_active_ceos = count_other_active_ceos(&mut *tx, user_id)
            .await
            .map_err(failed)?;
        if would_remove_last_ceo(&target_role, target_is_active, other_active_ceos) {
            return Err(last_ceo_protected());
        }
    }

    let deactivated_role = sqlx::query_scalar::<_, String>(
        "UPDATE users SET is_active = false WHERE id = $1 AND is_active = true RETURNING role",
    )
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(failed)?;
    let Some(deactivated_role) = deactivated_role else {
        return Err(err(
            StatusCode::NOT_FOUND,
            "User not found or already deactivated",
        ));
    };

    // Revoke any pending approvals, staff access profiles, direct resource rules,
    // and active sessions atomically inside the same transaction.
    sqlx::query(
        "UPDATE pending_logins SET status = 'rejected', resolved_at = now()
         WHERE user_id = $1 AND status IN ('pending', 'approved')",
    )
    .bind(user_id)
    .execute(&mut *tx)
    .await
    .map_err(failed)?;

    sqlx::query(
        "UPDATE staff_access_profile_assignments
         SET revoked_at = now(), revoked_by = $2
         WHERE user_id = $1 AND revoked_at IS NULL",
    )
    .bind(user_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    .map_err(failed)?;

    sqlx::query(
        "UPDATE staff_user_access_rules
         SET revoked_at = now(), revoked_by = $2
         WHERE user_id = $1 AND revoked_at IS NULL",
    )
    .bind(user_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    .map_err(failed)?;

    crate::auth::tokens::revoke_all_families_in_tx(&mut tx, user_id, "user_deactivated")
        .await
        .map_err(failed)?;

    // A deactivated staff member keeps no patient access (owner decision
    // 2026-09-28). Every revoked link is audited with the change; a patient's
    // own portal link is not a staff assignment and stays.
    let revoked_patient_ids: Vec<Uuid> = if deactivated_role == "patient" {
        Vec::new()
    } else {
        sqlx::query_scalar(
            r#"UPDATE patient_assignments
               SET revoked_at = now(), revoked_by = $2
               WHERE user_id = $1 AND revoked_at IS NULL
               RETURNING patient_id"#,
        )
        .bind(user_id)
        .bind(auth.user_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(failed)?
    };
    for patient_id in &revoked_patient_ids {
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "revoke_assignment",
                Some(auth.user_id),
                "patient",
                Some(*patient_id),
                serde_json::json!({
                    "revoked_user_id": user_id,
                    "reason": "user_deactivated",
                }),
            ),
        )
        .await
        .map_err(failed)?;
    }

    // Open work stays with the account: the admin is warned and the items are
    // flagged in the work lists, but nothing is reassigned automatically.
    let open_tasks = sqlx::query(
        r#"SELECT id, title, status, due_date
           FROM tasks
           WHERE assigned_to = $1
             AND status NOT IN ('completed', 'cancelled')
             AND deleted_at IS NULL
             AND archived_at IS NULL
           ORDER BY due_date NULLS LAST, created_at
           LIMIT 100"#,
    )
    .bind(user_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(failed)?
    .iter()
    .map(|row| {
        serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "title": row.try_get::<String, _>("title").unwrap_or_default(),
            "status": row.try_get::<String, _>("status").unwrap_or_default(),
            "due_date": row
                .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("due_date")
                .unwrap_or_default()
                .map(|value| value.to_rfc3339()),
        })
    })
    .collect::<Vec<_>>();
    let owned_appointments = sqlx::query(
        r#"SELECT id, title, date, time_start, status, appointment_type
           FROM appointments
           WHERE owner_user_id = $1
             AND status NOT IN ('completed', 'cancelled')
           ORDER BY date, time_start NULLS FIRST
           LIMIT 100"#,
    )
    .bind(user_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(failed)?
    .iter()
    .map(|row| {
        serde_json::json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
            "title": row.try_get::<String, _>("title").unwrap_or_default(),
            "date": row
                .try_get::<chrono::NaiveDate, _>("date")
                .map(|value| value.to_string())
                .unwrap_or_default(),
            "time_start": row
                .try_get::<Option<chrono::NaiveTime>, _>("time_start")
                .unwrap_or_default()
                .map(|value| value.format("%H:%M").to_string()),
            "status": row.try_get::<String, _>("status").unwrap_or_default(),
            "appointment_type": row.try_get::<String, _>("appointment_type").unwrap_or_default(),
        })
    })
    .collect::<Vec<_>>();
    audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "deactivate_user",
            Some(auth.user_id),
            "user",
            Some(user_id),
            serde_json::json!({
                "sessions_revoked": true,
                "revoked_patient_assignments": revoked_patient_ids.len(),
                "open_tasks": open_tasks.len(),
                "owned_open_appointments": owned_appointments.len(),
            }),
        ),
    )
    .await
    .map_err(failed)?;
    tx.commit().await.map_err(failed)?;

    tracing::info!(by = %auth.user_id, target = %user_id, "User deactivated");
    crate::realtime::publish_admin_event(
        &state,
        Some(auth.user_id),
        "user.deactivated",
        "user",
        user_id,
        serde_json::json!({ "user_id": user_id }),
    )
    .await;
    for patient_id in &revoked_patient_ids {
        crate::realtime::publish_patient_event_with_targets(
            &state,
            Some(auth.user_id),
            "patient.assignment_revoked",
            *patient_id,
            vec![user_id],
            serde_json::json!({ "revoked_user_id": user_id, "reason": "user_deactivated" }),
        )
        .await;
    }
    Ok(Json(serde_json::json!({
        "ok": true,
        "revoked_patient_assignments": revoked_patient_ids.len(),
        "open_tasks": open_tasks,
        "owned_appointments": owned_appointments,
    })))
}

async fn activate_user(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(user_id): Path<Uuid>,
) -> impl IntoResponse {
    ensure_can_manage_target(&state, &auth, user_id).await?;

    let result = sqlx::query!(
        "UPDATE users SET is_active = true WHERE id = $1 AND is_active = false",
        user_id
    )
    .execute(&state.db)
    .await;

    match result {
        Ok(r) if r.rows_affected() > 0 => {
            let target_role = account_role(&state, user_id).await;
            tracing::info!(by = %auth.user_id, target = %user_id, "User activated");
            state.audit_sender.try_send(audit::domain_event(
                "activate_user",
                Some(auth.user_id),
                "user",
                Some(user_id),
                serde_json::json!({
                    "ceo_notified": account_change_needs_ceo_notice(&auth, &target_role),
                }),
            ));
            notify_ceos_of_account_change(&state, &auth, user_id, &target_role, "activated").await;
            crate::realtime::publish_admin_event(
                &state,
                Some(auth.user_id),
                "user.activated",
                "user",
                user_id,
                serde_json::json!({ "user_id": user_id }),
            )
            .await;
            Ok(StatusCode::NO_CONTENT)
        }
        Ok(_) => Err(err(
            StatusCode::NOT_FOUND,
            "User not found or already active",
        )),
        Err(e) => {
            tracing::error!(error = %e, "Failed to activate user");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to activate user",
            ))
        }
    }
}

/// Lifts every sign-in hold of the account (per address and account-wide
/// counts in `login_attempt_throttle`, QA E-19) after an administrator's
/// unlock or password reset.
pub(crate) async fn clear_login_holds(state: &AppState, user_id: Uuid) {
    let email: Option<String> = sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten();
    if let Some(email) = email {
        let subject = state.audit_sender.hash_login_subject(&email);
        if let Err(error) =
            crate::auth::login_throttle::clear_account_subject(&state.db, &subject).await
        {
            tracing::warn!(%error, target = %user_id, "Failed to clear sign-in holds");
        }
    }
}

async fn unlock_user(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(user_id): Path<Uuid>,
) -> impl IntoResponse {
    if user_id == auth.user_id {
        return Err(err(
            StatusCode::FORBIDDEN,
            "You cannot unlock your own account",
        ));
    }
    ensure_can_manage_target(&state, &auth, user_id).await?;
    clear_login_holds(&state, user_id).await;

    // Every unlock of an existing account is recorded: a pause at one address
    // (`login_attempt_throttle`) leaves the account row untouched, and lifting
    // it must not go without an audit entry (QA 2026-11-10, E F-4).
    let result = sqlx::query(
        r#"UPDATE users
           SET failed_login_attempts = 0,
               locked_until = NULL,
               totp_failed_attempts = 0,
               totp_lock_level = 0,
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(user_id)
    .execute(&state.db)
    .await;

    match result {
        Ok(row) if row.rows_affected() > 0 => {
            state.audit_sender.try_send(audit::domain_event(
                "unlock_user",
                Some(auth.user_id),
                "user",
                Some(user_id),
                serde_json::json!({ "source": "users_workspace" }),
            ));
            crate::realtime::publish_admin_event(
                &state,
                Some(auth.user_id),
                "user.unlocked",
                "user",
                user_id,
                serde_json::json!({ "user_id": user_id }),
            )
            .await;
            Ok(StatusCode::NO_CONTENT)
        }
        Ok(_) => {
            let exists =
                sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM users WHERE id = $1)")
                    .bind(user_id)
                    .fetch_one(&state.db)
                    .await
                    .unwrap_or(false);
            if exists {
                Ok(StatusCode::NO_CONTENT)
            } else {
                Err(err(StatusCode::NOT_FOUND, "User not found"))
            }
        }
        Err(error) => {
            tracing::error!(%error, target = %user_id, "Failed to unlock user");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to unlock user",
            ))
        }
    }
}

async fn reset_password(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(user_id): Path<Uuid>,
    Json(body): Json<ResetPasswordRequest>,
) -> impl IntoResponse {
    if user_id == auth.user_id {
        return Err(err(
            StatusCode::FORBIDDEN,
            "You cannot reset your own password through the admin endpoint",
        ));
    }
    ensure_can_manage_target(&state, &auth, user_id).await?;

    // An administrator reset always hands over a temporary password: the
    // person must replace it at the next login (Stage 1's forced change).
    let target_role = account_role(&state, user_id).await;
    let (new_password, generated) = resolve_reset_password(body);
    let mut tx = state.db.begin().await.map_err(|e| {
        tracing::error!(error = %e, target = %user_id, "begin reset_password tx");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reset password",
        )
    })?;
    match password_policy::replace_password_in_tx(&mut tx, user_id, &new_password, true).await {
        Ok(()) => {}
        Err(password_policy::PasswordChangeError::Rejected(message)) => {
            return Err(err(StatusCode::UNPROCESSABLE_ENTITY, message));
        }
        Err(password_policy::PasswordChangeError::NotFound) => {
            return Err(err(StatusCode::NOT_FOUND, "User not found"));
        }
        Err(password_policy::PasswordChangeError::Internal) => {
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reset password",
            ));
        }
    }

    sqlx::query(
        "UPDATE pending_logins SET status = 'rejected', resolved_at = now()
         WHERE user_id = $1 AND status IN ('pending', 'approved')",
    )
    .bind(user_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, target = %user_id, "reject pending logins on password reset");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reset password",
        )
    })?;
    crate::auth::tokens::revoke_all_families_in_tx(&mut tx, user_id, "password_reset")
        .await
        .map_err(|e| {
            tracing::error!(error = %e, target = %user_id, "revoke sessions on password reset");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to reset password",
            )
        })?;
    audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "reset_password",
            Some(auth.user_id),
            "user",
            Some(user_id),
            serde_json::json!({
                "sessions_revoked": true,
                "account_unlocked": true,
                "one_time_password": generated,
                "password_reset_required": true,
                "ceo_notified": account_change_needs_ceo_notice(&auth, &target_role),
            }),
        ),
    )
    .await
    .map_err(|e| {
        tracing::error!(error = %e, target = %user_id, "audit reset_password");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reset password",
        )
    })?;
    tx.commit().await.map_err(|e| {
        tracing::error!(error = %e, target = %user_id, "commit reset_password");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to reset password",
        )
    })?;
    clear_login_holds(&state, user_id).await;
    tracing::info!(by = %auth.user_id, target = %user_id, one_time_password = generated, "Password reset");
    notify_ceos_of_account_change(&state, &auth, user_id, &target_role, "password_reset").await;
    crate::realtime::publish_admin_event(
        &state,
        Some(auth.user_id),
        "user.password_reset",
        "user",
        user_id,
        serde_json::json!({ "user_id": user_id }),
    )
    .await;
    let mut resp = Json(ResetPasswordResponse {
        password_reset_required: true,
        sessions_revoked: true,
        one_time_password: generated.then_some(new_password),
    })
    .into_response();
    resp.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store, no-cache, must-revalidate"),
    );
    Ok(resp)
}

/// Returns true when `email` belongs to a provider-directory staff person whose
/// employment status is external (`Внешний`) or unspecified (`unknown` / не указано),
/// and who is not also recorded as internal staff (`active`/`inactive`) anywhere.
///
/// External contractors must never hold a usable login account: they cannot be
/// created ([`create_user`]), are hidden from the Users & Roles list
/// ([`list_users`]), and are refused at login (`auth::login`) — even if a `users`
/// row already exists. People with no entry in the provider staff directory
/// or interpreter external directory (e.g. CEO, IT admin) are never matched and
/// are unaffected.
///
/// Fails open (returns `false`) on a DB error so a transient failure cannot lock
/// out every account; the broader query failure is logged.
pub(crate) async fn email_is_blocked_external_staff<'e, E>(executor: E, email: &str) -> bool
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    match sqlx::query_scalar::<_, bool>(
        r#"
        SELECT (
            (
                EXISTS (
                    SELECT 1
                    FROM provider_person_contacts pc
                    JOIN provider_staff s ON s.id = pc.staff_id
                    WHERE pc.contact_kind = 'email'
                      AND lower(btrim(pc.value)) = lower(btrim($1))
                      AND s.status IN ('external', 'unknown')
                )
                AND NOT EXISTS (
                    SELECT 1
                    FROM provider_person_contacts pc
                    JOIN provider_staff s ON s.id = pc.staff_id
                    WHERE pc.contact_kind = 'email'
                      AND lower(btrim(pc.value)) = lower(btrim($1))
                      AND s.status IN ('active', 'inactive')
                )
            )
            OR EXISTS (
                SELECT 1
                FROM users u
                JOIN interpreter_profile_details d ON d.user_id = u.id
                WHERE lower(btrim(u.email)) = lower(btrim($1))
                  AND u.role IN ('interpreter', 'teamlead_interpreter')
                  AND d.employment_kind = 'external'
            )
            OR EXISTS (
                SELECT 1
                FROM users u
                JOIN interpreter_profiles p ON p.user_id = u.id
                WHERE lower(btrim(u.email)) = lower(btrim($1))
                  AND u.role IN ('interpreter', 'teamlead_interpreter')
                  AND p.profile->>'employmentKind' = 'external'
            )
            OR EXISTS (
                SELECT 1
                FROM interpreter_standalone_profiles sp
                WHERE sp.email IS NOT NULL
                  AND lower(btrim(sp.email)) = lower(btrim($1))
                  AND COALESCE(sp.profile->>'employmentKind', 'external') = 'external'
            )
        )
        "#,
    )
    .bind(email)
    .fetch_one(executor)
    .await
    {
        Ok(blocked) => blocked,
        Err(e) => {
            tracing::error!(error = %e, "external-staff login gate query failed");
            false
        }
    }
}

fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (status, Json(serde_json::json!({ "error": status.canonical_reason().unwrap_or("error"), "message": message }))).into_response()
}

/// An error with a stable machine-readable code the UI translates.
fn err_code(status: StatusCode, code: &str, message: &str) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({ "error": code, "message": message })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::{
        ResetPasswordRequest, ensure_role_change_stays_on_its_side, resolve_reset_password,
        role_reaches_patient_or_finance_data, would_remove_last_ceo,
    };
    use crate::auth::password_policy::validate_password_policy;

    #[test]
    fn role_changes_never_cross_between_portal_and_staff_logins() {
        for staff in ["ceo", "sales", "it_admin", "patient_manager"] {
            assert!(ensure_role_change_stays_on_its_side("patient", staff).is_err());
            assert!(ensure_role_change_stays_on_its_side(staff, "patient").is_err());
        }
        assert!(ensure_role_change_stays_on_its_side("sales", "billing").is_ok());
        assert!(ensure_role_change_stays_on_its_side("patient", "patient").is_ok());
    }

    #[test]
    fn the_ceo_notice_covers_every_role_with_patient_or_finance_access() {
        for role in [
            "ceo_assistant",
            "patient_manager",
            "billing",
            "sales",
            "concierge",
            "teamlead_interpreter",
            "interpreter",
        ] {
            assert!(role_reaches_patient_or_finance_data(role), "{role}");
        }
        // The technical admin holds neither, portal logins are not staff.
        for role in ["it_admin", "patient", "", "unknown_role"] {
            assert!(!role_reaches_patient_or_finance_data(role), "{role}");
        }
    }

    #[test]
    fn last_ceo_guard_only_fires_for_the_only_active_ceo() {
        assert!(would_remove_last_ceo("ceo", true, 0));
        assert!(!would_remove_last_ceo("ceo", true, 1));
        assert!(!would_remove_last_ceo("ceo", false, 0));
        assert!(!would_remove_last_ceo("billing", true, 0));
    }

    #[test]
    fn reset_uses_the_supplied_password_unless_generation_is_requested() {
        let (password, generated) = resolve_reset_password(ResetPasswordRequest {
            new_password: Some("Supplied-1!".into()),
            generate: None,
        });
        assert_eq!(password, "Supplied-1!");
        assert!(!generated);

        for request in [
            ResetPasswordRequest {
                new_password: Some("Supplied-1!".into()),
                generate: Some(true),
            },
            ResetPasswordRequest {
                new_password: Some(String::new()),
                generate: None,
            },
            ResetPasswordRequest::default(),
        ] {
            let (password, generated) = resolve_reset_password(request);
            assert!(generated);
            assert_eq!(validate_password_policy(&password), Ok(()));
        }
    }
}
