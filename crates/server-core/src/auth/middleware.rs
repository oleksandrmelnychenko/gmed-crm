use std::net::{IpAddr, SocketAddr};

use axum::{
    Json,
    extract::{
        ConnectInfo, Request, State,
        ws::{Message as WsMessage, WebSocket},
    },
    http::StatusCode,
    middleware::Next,
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use super::{blacklist, jwt};
use crate::state::AppState;

#[derive(Debug, Clone)]
pub struct AuthUser {
    pub selected_patient_id: Option<Uuid>,
    pub user_id: Uuid,
    pub role: Role,
    pub family_id: Uuid,
    pub access_token_jti: Uuid,
    pub access_token_expires_at: DateTime<Utc>,
}

impl AuthUser {
    #[allow(clippy::result_large_err)]
    pub fn require_any_role(&self, allowed: &[Role]) -> Result<(), Response> {
        if self.role.has_full_access() {
            return Ok(());
        }
        let mut found = false;
        for role in allowed {
            if *role == self.role {
                found = true;
                break;
            }
        }
        if found { Ok(()) } else { Err(forbidden()) }
    }

    #[allow(clippy::result_large_err)]
    pub fn require_exact_role(&self, allowed: &[Role]) -> Result<(), Response> {
        let mut found = false;
        for role in allowed {
            if *role == self.role {
                found = true;
                break;
            }
        }
        if found { Ok(()) } else { Err(forbidden()) }
    }

    pub fn can(&self, capability: Capability) -> bool {
        self.role.can(capability)
    }

    pub fn can_any(&self, capabilities: &[Capability]) -> bool {
        self.role.can_any(capabilities)
    }

    #[allow(clippy::result_large_err)]
    pub fn require_capability(&self, capability: Capability) -> Result<(), Response> {
        if self.can(capability) {
            Ok(())
        } else {
            Err(forbidden())
        }
    }

    #[allow(clippy::result_large_err)]
    pub fn require_any_capability(&self, capabilities: &[Capability]) -> Result<(), Response> {
        if self.can_any(capabilities) {
            Ok(())
        } else {
            Err(forbidden())
        }
    }
}

pub fn parse_role(role_str: &str) -> Option<Role> {
    match role_str {
        "ceo" => Some(Role::Ceo),
        "ceo_assistant" => Some(Role::CeoAssistant),
        "patient_manager" => Some(Role::PatientManager),
        "teamlead_interpreter" => Some(Role::TeamleadInterpreter),
        "interpreter" => Some(Role::Interpreter),
        "concierge" => Some(Role::Concierge),
        "billing" => Some(Role::Billing),
        "sales" => Some(Role::Sales),
        "it_admin" => Some(Role::ItAdmin),
        "patient" => Some(Role::Patient),
        _ => None,
    }
}

pub fn parse_ip_network(raw: &str) -> Option<(IpAddr, u8)> {
    let raw = raw.trim();
    let (address, prefix) = match raw.split_once('/') {
        Some((address, prefix)) => (address, Some(prefix)),
        None => (raw, None),
    };
    let address: IpAddr = address.parse().ok()?;
    let max_prefix: u8 = if address.is_ipv4() { 32 } else { 128 };
    let prefix = match prefix {
        None => max_prefix,
        Some(text) => {
            if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let value: u8 = text.parse().ok()?;
            if value > max_prefix {
                return None;
            }
            value
        }
    };
    Some((address, prefix))
}

pub fn ip_in_network(ip: IpAddr, network: (IpAddr, u8)) -> bool {
    let (net, prefix) = network;
    match (ip, net) {
        (IpAddr::V4(ip), IpAddr::V4(net)) => {
            let mask: u32 = if prefix == 0 {
                0
            } else {
                u32::MAX << (32 - u32::from(prefix))
            };
            (u32::from(ip) & mask) == (u32::from(net) & mask)
        }
        (IpAddr::V6(ip), IpAddr::V6(net)) => {
            let mask: u128 = if prefix == 0 {
                0
            } else {
                u128::MAX << (128 - u32::from(prefix))
            };
            (u128::from(ip) & mask) == (u128::from(net) & mask)
        }
        _ => false,
    }
}

pub fn ip_whitelist_allows(client_ip: &str, entries: &[String]) -> bool {
    let Ok(client) = client_ip.trim().parse::<IpAddr>() else {
        return false;
    };
    entries.iter().any(|entry| match parse_ip_network(entry) {
        Some(network) => ip_in_network(client, network),
        None => {
            tracing::warn!(entry = %entry, "Ignoring an invalid IP whitelist entry");
            false
        }
    })
}

pub async fn blocked_by_ip_whitelist(state: &AppState, ip: Option<&str>) -> bool {
    let ip_whitelist_enabled = sqlx::query_scalar::<_, String>(
        "SELECT value::TEXT FROM system_settings WHERE key = 'ip_whitelist_enabled'",
    )
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten()
    .unwrap_or_default()
        == "true";
    if !ip_whitelist_enabled {
        return false;
    }

    let client_ip = ip.unwrap_or("0.0.0.0");
    let entries =
        sqlx::query_scalar::<_, String>("SELECT cidr FROM ip_whitelist WHERE is_active = true")
            .fetch_all(&state.db)
            .await
            .unwrap_or_else(|e| {
                tracing::error!(error = %e, "Read the IP whitelist");
                Vec::new()
            });
    let allowed = ip_whitelist_allows(client_ip, &entries);
    if !allowed {
        let ip_hash = state.audit_sender.hash_ip_from_str(client_ip);
        tracing::warn!(ip_hash = ?ip_hash, "Blocked by IP whitelist");
    }
    !allowed
}

pub async fn email_is_blocked_external_staff<'e, E>(executor: E, email: &str) -> bool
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

fn extract_bearer_token(req: &Request) -> Option<&str> {
    req.headers()
        .get("Authorization")?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
}

pub async fn require_auth(State(state): State<AppState>, mut req: Request, next: Next) -> Response {
    let Some(token) = extract_bearer_token(&req) else {
        return unauthorized();
    };

    let (mut auth_user, gates) = match auth_user_status_from_access_token(&state, token).await {
        Ok(value) => value,
        Err(response) => return response,
    };

    let settings = state.settings.get().await;
    if settings.ip_whitelist_enabled {
        let peer = req
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ci| ci.0);
        let ip = gmed_ops_core::rate_limit::client_ip(req.headers(), peer);
        if blocked_by_ip_whitelist(&state, ip.as_deref()).await {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({
                    "error": "ip_blocked",
                    "message": "Access denied from this IP address"
                })),
            )
                .into_response();
        }
    }

    if settings.maintenance_mode
        && !matches!(auth_user.role, Role::Ceo | Role::ItAdmin)
        && !is_maintenance_allowed_path(req.uri().path())
    {
        let message = if settings.maintenance_message.trim().is_empty() {
            "System is currently under maintenance. Please try again later.".to_string()
        } else {
            settings.maintenance_message.clone()
        };
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({
                "error": "maintenance_mode",
                "message": message
            })),
        )
            .into_response();
    }

    if auth_user.role == Role::Patient
        && let Some(value) = req.headers().get("x-patient-id")
    {
        auth_user.selected_patient_id =
            match value.to_str().ok().and_then(|id| id.parse().ok()) {
                Some(id) => Some(id),
                None => return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({
                        "error": "invalid_patient_context", "message": "Invalid patient selection"
                    })),
                )
                    .into_response(),
            };
    }

    if gates.password_change_required && !is_password_change_allowed_path(req.uri().path()) {
        return password_change_required_response();
    }

    if gates.totp_enrolment_required
        && !super::mfa_policy::is_totp_enrolment_allowed_path(req.uri().path())
    {
        return totp_enrolment_required_response();
    }

    touch_session_activity(&state, auth_user.family_id);
    req.extensions_mut().insert(SessionScope {
        totp_enrolment_required: gates.totp_enrolment_required,
    });
    req.extensions_mut().insert(auth_user);

    next.run(req).await
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SessionScope {
    pub totp_enrolment_required: bool,
}

#[derive(Debug, Clone, Copy, Default)]
struct SessionGates {
    password_change_required: bool,
    totp_enrolment_required: bool,
}

fn touch_session_activity(state: &AppState, family_id: Uuid) {
    let db = state.db.clone();
    tokio::spawn(async move {
        if let Err(error) = sqlx::query(
            "UPDATE token_families SET last_activity_at = now()
             WHERE id = $1 AND NOT is_revoked
               AND last_activity_at < now() - interval '1 minute'",
        )
        .bind(family_id)
        .execute(&db)
        .await
        {
            tracing::debug!(%error, %family_id, "touch session activity");
        }
    });
}

#[allow(clippy::result_large_err)]
pub async fn auth_user_from_access_token(
    state: &AppState,
    token: &str,
) -> Result<AuthUser, Response> {
    let (auth, gates) = auth_user_status_from_access_token(state, token).await?;
    if gates.password_change_required || gates.totp_enrolment_required {
        return Err(unauthorized());
    }
    Ok(auth)
}

#[allow(clippy::result_large_err)]
async fn auth_user_status_from_access_token(
    state: &AppState,
    token: &str,
) -> Result<(AuthUser, SessionGates), Response> {
    let Ok(data) = jwt::verify_access_token(state.jwt_secret(), token) else {
        return Err(unauthorized());
    };
    let totp_enrolment_required = data.claims.mfa_enrol;

    let Some(role) = parse_role(&data.claims.role) else {
        tracing::warn!(role = %data.claims.role, user_id = %data.claims.sub, "Unknown role in JWT");
        return Err(unauthorized());
    };

    let Some(access_token_expires_at) = DateTime::<Utc>::from_timestamp(data.claims.exp, 0) else {
        tracing::warn!(
            user_id = %data.claims.sub,
            jti = %data.claims.jti,
            exp = data.claims.exp,
            "Rejected token with unrepresentable exp claim"
        );
        return Err(unauthorized());
    };

    let (auth, password_change_required) = revalidate_auth_user_status(
        state,
        &AuthUser {
            selected_patient_id: None,
            user_id: data.claims.sub,
            role,
            family_id: data.claims.fam,
            access_token_jti: data.claims.jti,
            access_token_expires_at,
        },
    )
    .await?;
    Ok((
        auth,
        SessionGates {
            password_change_required,
            totp_enrolment_required,
        },
    ))
}

pub fn password_change_required(
    password_reset_required: bool,
    password_changed_at: Option<DateTime<Utc>>,
    password_expire_days: i64,
) -> bool {
    let password_expired = password_expire_days > 0
        && password_changed_at.is_some_and(|changed_at| {
            changed_at + chrono::Duration::days(password_expire_days) <= Utc::now()
        });
    password_reset_required || password_expired
}

fn is_maintenance_allowed_path(path: &str) -> bool {
    let path = path.strip_prefix("/api/v1").unwrap_or(path);
    matches!(path, "/me" | "/auth/logout" | "/auth/logout-all")
}

pub fn is_password_change_allowed_path(path: &str) -> bool {
    let path = path.strip_prefix("/api/v1").unwrap_or(path);
    matches!(
        path,
        "/me" | "/me/password" | "/auth/logout" | "/auth/logout-all" | "/auth/sessions"
    ) || path.starts_with("/auth/sessions/")
}

fn password_change_required_response() -> Response {
    (
        StatusCode::FORBIDDEN,
        Json(json!({
            "error": "password_change_required",
            "message": "Password must be changed before continuing"
        })),
    )
        .into_response()
}

fn totp_enrolment_required_response() -> Response {
    (
        StatusCode::FORBIDDEN,
        Json(json!({
            "error": "totp_enrolment_required",
            "message": "Set up two-factor authentication before continuing"
        })),
    )
        .into_response()
}

#[allow(clippy::result_large_err)]
pub async fn revalidate_auth_user(state: &AppState, auth: &AuthUser) -> Result<AuthUser, Response> {
    let (auth, password_change_required) = revalidate_auth_user_status(state, auth).await?;
    if password_change_required {
        return Err(unauthorized());
    }
    Ok(auth)
}

#[allow(clippy::result_large_err)]
async fn revalidate_auth_user_status(
    state: &AppState,
    auth: &AuthUser,
) -> Result<(AuthUser, bool), Response> {
    if auth.access_token_expires_at <= Utc::now() {
        return Err(unauthorized());
    }
    match blacklist::is_revoked(&state.db, auth.access_token_jti).await {
        Ok(false) => {}
        Ok(true) | Err(_) => return Err(unauthorized()),
    }
    match blacklist::is_family_revoked(&state.db, auth.family_id).await {
        Ok(false) => {}
        Ok(true) | Err(_) => return Err(unauthorized()),
    }

    let row = sqlx::query(
        "SELECT email, role, is_active, locked_until, password_reset_required, password_changed_at
         FROM users WHERE id = $1",
    )
    .bind(auth.user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, user_id = %auth.user_id, "revalidate authenticated user");
        unauthorized()
    })?;
    let Some(row) = row else {
        return Err(unauthorized());
    };
    use sqlx::Row as _;
    if !row.try_get::<bool, _>("is_active").unwrap_or(false) {
        return Err(unauthorized());
    }
    let locked_until: Option<DateTime<Utc>> = row.try_get("locked_until").unwrap_or_default();
    if locked_until.is_some_and(|until| until > Utc::now()) {
        return Err(unauthorized());
    }
    let email: String = row.try_get("email").unwrap_or_default();
    if email_is_blocked_external_staff(&state.db, &email).await {
        return Err(unauthorized());
    }
    let settings = state.settings.get().await;
    let password_changed_at: Option<DateTime<Utc>> =
        row.try_get("password_changed_at").unwrap_or_default();
    let change_required = password_change_required(
        row.try_get::<bool, _>("password_reset_required")
            .unwrap_or(true),
        password_changed_at,
        settings.password_expire_days,
    );
    let role_name: String = row.try_get("role").unwrap_or_default();
    let Some(role) = parse_role(&role_name) else {
        return Err(unauthorized());
    };
    if role != auth.role {
        return Err(unauthorized());
    }

    Ok((auth.clone(), change_required))
}

#[derive(Deserialize)]
struct WebSocketAuthMessage {
    #[serde(rename = "type")]
    kind: String,
    token: String,
    patient_id: Option<Uuid>,
}

#[derive(Debug)]
pub struct WebSocketAuthError;

pub async fn authenticate_websocket(
    socket: &mut WebSocket,
    state: &AppState,
) -> Result<AuthUser, WebSocketAuthError> {
    let message = tokio::time::timeout(std::time::Duration::from_secs(5), socket.recv())
        .await
        .map_err(|_| WebSocketAuthError)?
        .ok_or(WebSocketAuthError)?
        .map_err(|_| WebSocketAuthError)?;
    let WsMessage::Text(text) = message else {
        return Err(WebSocketAuthError);
    };
    if text.len() > 8192 {
        return Err(WebSocketAuthError);
    }
    let payload: WebSocketAuthMessage =
        serde_json::from_str(&text).map_err(|_| WebSocketAuthError)?;
    let token = payload.token.trim();
    if payload.kind != "auth" || token.is_empty() || token.len() > 4096 {
        return Err(WebSocketAuthError);
    }
    let mut auth = auth_user_from_access_token(state, token)
        .await
        .map_err(|_| WebSocketAuthError)?;
    if auth.role == Role::Patient {
        auth.selected_patient_id = payload.patient_id;
    }
    Ok(auth)
}

pub async fn websocket_policy_allows(
    state: &AppState,
    role: Role,
    client_ip: Option<&str>,
) -> bool {
    let settings = state.settings.get().await;
    if settings.ip_whitelist_enabled && blocked_by_ip_whitelist(state, client_ip).await {
        return false;
    }
    !(settings.maintenance_mode && !matches!(role, Role::Ceo | Role::ItAdmin))
}

pub fn release_workspace_allows_path(role: Role, path: &str) -> bool {
    let path = path.strip_prefix("/api/v1").unwrap_or(path);
    match path {
        "/messages/ws" => role == Role::Patient || role.can(Capability::ChatUse),
        _ => true,
    }
}

pub fn release_workspace_allows_realtime_event(role: Role, event_type: &str) -> bool {
    if role == Role::Patient {
        return true;
    }
    let module = event_type.split('.').next().unwrap_or_default();
    if matches!(
        module,
        "notification" | "notifications" | "announcement" | "realtime"
    ) {
        return true;
    }
    match realtime_event_capabilities(event_type) {
        Some(required) => role.can_any(required),
        None => false,
    }
}

fn realtime_event_capabilities(event_type: &str) -> Option<&'static [Capability]> {
    use Capability as C;
    if matches!(
        event_type,
        "patient.clinical_updated" | "patient.bmp_import_confirmed"
    ) || event_type.starts_with("patient.medication_")
    {
        return Some(&[C::PatientsMedicalView]);
    }
    let module = event_type.split('.').next().unwrap_or_default();
    let required: &'static [Capability] = match module {
        "concierge_operational_item" | "task" | "crm_project" => &[C::TasksUse],
        "concierge_expense" => &[C::ServicesView, C::InvoicesView, C::CompanyFinanceView],
        "case" | "recommendation" => &[C::PatientsMedicalView],
        "patient"
        | "reminder"
        | "workflow_checklist_item"
        | "consent"
        | "appointment_checklist"
        | "scan"
        | "report" => &[C::PatientsView],
        "lead" => &[C::LeadsView],
        "portal_request" => &[C::PatientsEdit],
        "order" | "order_intake_documents" | "order_intake_catalog" => &[C::OrdersView],
        "invoice"
        | "provider_invoice"
        | "provider_payment"
        | "accounting_entry"
        | "company_financial_account"
        | "framework_contract" => &[C::InvoicesView, C::AccountingView, C::CompanyFinanceView],
        "quote" => &[C::ContractsView],
        "document" | "translation_request" => &[C::DocumentsView],
        "appointment" | "appointment_request" => &[C::AppointmentsView],
        "provider" => &[C::ProvidersView],
        "concierge_service" | "service_package" => &[C::ServicesView],
        "feedback" => &[C::FeedbackView],
        "messages" => &[C::ChatUse],
        "video_call" => &[C::VideoCallsUse],
        "privacy_request" => &[C::AdminCompliance, C::ComplianceView],
        "user" => &[C::UsersView],
        "session" | "pending_login" => &[C::AdminSecurity, C::AdminSessions, C::UsersManage],
        "security"
        | "access_policy"
        | "system_setting"
        | "notification_channel"
        | "custom_field" => &[C::AdminSettings, C::AdminSecurity],
        _ => return None,
    };
    Some(required)
}

fn unauthorized() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        Json(json!({ "error": "unauthorized", "message": "Invalid or expired token" })),
    )
        .into_response()
}

fn forbidden() -> Response {
    (
        StatusCode::FORBIDDEN,
        Json(json!({ "error": "forbidden", "message": "Insufficient permissions" })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(role: Role) -> AuthUser {
        AuthUser {
            selected_patient_id: None,
            user_id: Uuid::new_v4(),
            role,
            family_id: Uuid::new_v4(),
            access_token_jti: Uuid::new_v4(),
            access_token_expires_at: Utc::now(),
        }
    }

    #[test]
    fn only_ceo_auto_passes_any_role_check() {
        let u = user(Role::Ceo);
        assert!(u.require_any_role(&[Role::Sales]).is_ok());
        assert!(u.require_any_role(&[Role::PatientManager]).is_ok());
        assert!(u.require_any_role(&[Role::Billing]).is_ok());
        assert!(u.require_any_role(&[]).is_ok());

        let u = user(Role::ItAdmin);
        assert!(u.require_any_role(&[Role::Sales]).is_err());
        assert!(u.require_any_role(&[Role::PatientManager]).is_err());
        assert!(u.require_any_role(&[Role::Billing]).is_err());
        assert!(u.require_any_role(&[]).is_err());
    }

    #[test]
    fn full_access_roles_do_not_auto_pass_exact_role() {
        let u = user(Role::Ceo);
        assert!(u.require_exact_role(&[Role::Sales]).is_err());
        assert!(u.require_exact_role(&[Role::Ceo]).is_ok());

        let u = user(Role::ItAdmin);
        assert!(u.require_exact_role(&[Role::Sales]).is_err());
        assert!(u.require_exact_role(&[Role::ItAdmin]).is_ok());
    }

    #[test]
    fn sales_can_access_leads() {
        let u = user(Role::Sales);
        assert!(
            u.require_any_role(&[Role::PatientManager, Role::Sales])
                .is_ok()
        );
    }

    #[test]
    fn patient_manager_can_access_leads() {
        let u = user(Role::PatientManager);
        assert!(
            u.require_any_role(&[Role::PatientManager, Role::Sales])
                .is_ok()
        );
    }

    #[test]
    fn interpreter_cannot_access_leads() {
        let u = user(Role::Interpreter);
        assert!(
            u.require_any_role(&[Role::PatientManager, Role::Sales])
                .is_err()
        );
    }

    #[test]
    fn billing_cannot_access_leads() {
        let u = user(Role::Billing);
        assert!(
            u.require_any_role(&[Role::PatientManager, Role::Sales])
                .is_err()
        );
    }

    #[test]
    fn concierge_cannot_access_leads() {
        let u = user(Role::Concierge);
        assert!(
            u.require_any_role(&[Role::PatientManager, Role::Sales])
                .is_err()
        );
    }

    #[test]
    fn patient_cannot_access_leads() {
        let u = user(Role::Patient);
        assert!(
            u.require_any_role(&[Role::PatientManager, Role::Sales])
                .is_err()
        );
    }

    #[test]
    fn only_patient_manager_can_convert_leads() {
        assert!(
            user(Role::PatientManager)
                .require_any_role(&[Role::PatientManager])
                .is_ok()
        );
        assert!(
            user(Role::Sales)
                .require_any_role(&[Role::PatientManager])
                .is_err()
        );
        assert!(
            user(Role::Interpreter)
                .require_any_role(&[Role::PatientManager])
                .is_err()
        );
        assert!(
            user(Role::Ceo)
                .require_any_role(&[Role::PatientManager])
                .is_ok()
        );
    }

    #[test]
    fn parse_role_covers_all_variants() {
        assert_eq!(parse_role("ceo"), Some(Role::Ceo));
        assert_eq!(parse_role("ceo_assistant"), Some(Role::CeoAssistant));
        assert_eq!(parse_role("patient_manager"), Some(Role::PatientManager));
        assert_eq!(
            parse_role("teamlead_interpreter"),
            Some(Role::TeamleadInterpreter)
        );
        assert_eq!(parse_role("interpreter"), Some(Role::Interpreter));
        assert_eq!(parse_role("concierge"), Some(Role::Concierge));
        assert_eq!(parse_role("billing"), Some(Role::Billing));
        assert_eq!(parse_role("sales"), Some(Role::Sales));
        assert_eq!(parse_role("it_admin"), Some(Role::ItAdmin));
        assert_eq!(parse_role("patient"), Some(Role::Patient));
        assert_eq!(parse_role("unknown"), None);
        assert_eq!(parse_role(""), None);
    }

    #[test]
    fn capability_checks_follow_the_registry() {
        let u = user(Role::ItAdmin);
        assert!(u.can(Capability::UsersManage));
        assert!(!u.can(Capability::UsersManageCeo));
        assert!(!u.can(Capability::PatientsView));
        assert!(u.require_capability(Capability::AdminSecurity).is_ok());
        assert!(u.require_capability(Capability::TasksUse).is_err());
        assert!(
            u.require_any_capability(&[Capability::PatientsView, Capability::AdminSettings])
                .is_ok()
        );
        assert!(
            u.require_any_capability(&[Capability::PatientsView, Capability::TasksUse])
                .is_err()
        );

        let ceo = user(Role::Ceo);
        assert!(ceo.can(Capability::UsersManageCeo));
        assert!(ceo.require_capability(Capability::IncidentsManage).is_ok());

        let assistant = user(Role::CeoAssistant);
        assert!(assistant.can(Capability::PatientsView));
        assert!(!assistant.can(Capability::PatientsEdit));
        assert!(
            assistant
                .require_capability(Capability::InvoicesCreate)
                .is_err()
        );
    }

    #[test]
    fn forced_password_change_only_reaches_identity_password_and_logout() {
        for path in [
            "/me",
            "/api/v1/me",
            "/api/v1/me/password",
            "/auth/logout",
            "/api/v1/auth/logout-all",
            "/api/v1/auth/sessions",
            "/api/v1/auth/sessions/family-id/revoke",
        ] {
            assert!(is_password_change_allowed_path(path), "{path}");
        }
        for path in [
            "/",
            "/api/v1/me/profile",
            "/api/v1/me/totp",
            "/api/v1/patients",
            "/api/v1/stats/my-kpis",
            "/api/v1/messages/ws",
        ] {
            assert!(!is_password_change_allowed_path(path), "{path}");
        }
    }

    #[test]
    fn password_change_required_combines_forced_reset_and_expiry() {
        let fresh = Some(Utc::now() - chrono::Duration::days(10));
        let stale = Some(Utc::now() - chrono::Duration::days(91));
        assert!(password_change_required(true, fresh, 90));
        assert!(!password_change_required(false, fresh, 90));
        assert!(password_change_required(false, stale, 90));
        assert!(!password_change_required(false, stale, 0));
        assert!(!password_change_required(false, None, 90));
    }

    #[test]
    fn websocket_transport_policy_follows_capabilities() {
        for role in [
            Role::Ceo,
            Role::CeoAssistant,
            Role::Concierge,
            Role::Billing,
            Role::PatientManager,
            Role::TeamleadInterpreter,
            Role::Interpreter,
            Role::Sales,
            Role::ItAdmin,
            Role::Patient,
        ] {
            assert!(
                release_workspace_allows_path(role, "/messages/ws"),
                "{role:?}"
            );
            assert!(release_workspace_allows_path(role, "/api/v1/messages/ws"));
            assert!(release_workspace_allows_path(role, "/events/ws"));
        }
    }

    #[test]
    fn video_call_events_reach_only_roles_with_video_calls_use() {
        let events = [
            "video_call.ringing",
            "video_call.updated",
            "video_call.ended",
        ];
        for role in gmed_domain::access::capabilities::STAFF_ROLES {
            for event in events {
                assert_eq!(
                    release_workspace_allows_realtime_event(*role, event),
                    role.can(Capability::VideoCallsUse),
                    "{role:?} {event}"
                );
            }
        }
        for event in events {
            assert!(release_workspace_allows_realtime_event(
                Role::Patient,
                event
            ));
        }
    }

    #[test]
    fn realtime_event_classes_follow_capabilities() {
        for role in [
            Role::Ceo,
            Role::Concierge,
            Role::Billing,
            Role::PatientManager,
            Role::TeamleadInterpreter,
            Role::Interpreter,
            Role::CeoAssistant,
            Role::Patient,
        ] {
            assert!(
                release_workspace_allows_realtime_event(role, "patient.updated"),
                "{role:?}"
            );
            assert!(release_workspace_allows_realtime_event(
                role,
                "notification.created"
            ));
            assert!(release_workspace_allows_realtime_event(
                role,
                "concierge_operational_item.updated"
            ));
        }

        assert!(!release_workspace_allows_realtime_event(
            Role::Sales,
            "patient.updated"
        ));
        assert!(release_workspace_allows_realtime_event(
            Role::Sales,
            "lead.created"
        ));
        assert!(release_workspace_allows_realtime_event(
            Role::Sales,
            "notification.created"
        ));
        assert!(release_workspace_allows_realtime_event(
            Role::Sales,
            "concierge_operational_item.updated"
        ));
        assert!(!release_workspace_allows_realtime_event(
            Role::Sales,
            "invoice.created"
        ));

        for role in [Role::Ceo, Role::PatientManager] {
            assert!(
                release_workspace_allows_realtime_event(role, "portal_request.changed"),
                "{role:?}"
            );
        }
        assert!(!release_workspace_allows_realtime_event(
            Role::Billing,
            "portal_request.changed"
        ));

        assert!(!release_workspace_allows_realtime_event(
            Role::Interpreter,
            "invoice.created"
        ));
        assert!(!release_workspace_allows_realtime_event(
            Role::Interpreter,
            "user.created"
        ));

        for event in [
            "patient.updated",
            "concierge_operational_item.updated",
            "task.created",
            "invoice.created",
            "lead.created",
            "document.updated",
            "appointment.created",
        ] {
            assert!(
                !release_workspace_allows_realtime_event(Role::ItAdmin, event),
                "{event}"
            );
        }
        assert!(release_workspace_allows_realtime_event(
            Role::ItAdmin,
            "messages.new"
        ));
        assert!(release_workspace_allows_realtime_event(
            Role::ItAdmin,
            "user.created"
        ));
        assert!(release_workspace_allows_realtime_event(
            Role::ItAdmin,
            "system_setting.updated"
        ));
        assert!(release_workspace_allows_realtime_event(
            Role::ItAdmin,
            "notification.created"
        ));
        assert!(release_workspace_allows_realtime_event(
            Role::ItAdmin,
            "announcement.created"
        ));

        assert!(release_workspace_allows_realtime_event(
            Role::PatientManager,
            "patient.medication_expiry_flagged"
        ));
        assert!(!release_workspace_allows_realtime_event(
            Role::Billing,
            "patient.medication_expiry_flagged"
        ));
        assert!(!release_workspace_allows_realtime_event(
            Role::Concierge,
            "patient.clinical_updated"
        ));
        assert!(!release_workspace_allows_realtime_event(
            Role::Billing,
            "case.updated"
        ));
        assert!(!release_workspace_allows_realtime_event(
            Role::Concierge,
            "case.updated"
        ));

        assert!(release_workspace_allows_realtime_event(
            Role::Ceo,
            "privacy_request.created"
        ));
        assert!(release_workspace_allows_realtime_event(
            Role::ItAdmin,
            "privacy_request.created"
        ));
        assert!(!release_workspace_allows_realtime_event(
            Role::Billing,
            "privacy_request.created"
        ));
        assert!(!release_workspace_allows_realtime_event(
            Role::Concierge,
            "privacy_request.created"
        ));

        assert!(!release_workspace_allows_realtime_event(
            Role::PatientManager,
            "unknown_future_module.created"
        ));
    }

    #[test]
    fn ip_network_matching_accepts_ipv4_and_ipv6_cidrs() {
        let ip = |text: &str| -> IpAddr { text.parse().unwrap() };
        let net = |text: &str| parse_ip_network(text).unwrap();
        assert!(ip_in_network(ip("203.0.113.7"), net("203.0.113.0/24")));
        assert!(!ip_in_network(ip("203.0.114.7"), net("203.0.113.0/24")));
        assert!(ip_in_network(ip("203.0.113.7"), net("203.0.113.7")));
        assert!(!ip_in_network(ip("203.0.113.8"), net("203.0.113.7")));
        assert!(ip_in_network(ip("8.8.8.8"), net("0.0.0.0/0")));
        assert!(ip_in_network(ip("2001:db8::1"), net("2001:db8::/32")));
        assert!(!ip_in_network(ip("2001:db9::1"), net("2001:db8::/32")));
        assert!(!ip_in_network(ip("203.0.113.7"), net("::/0")));
        assert!(parse_ip_network("203.0.113.0/33").is_none());
        assert!(parse_ip_network("2001:db8::/129").is_none());
    }
}
