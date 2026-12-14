use super::*;

#[derive(Deserialize)]
pub(super) struct AllowedPeersQuery {
    pub(super) search: Option<String>,
    pub(super) id: Option<String>,
}

pub(super) async fn list_allowed_peers<D: MessagesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<AllowedPeersQuery>,
    deps: D,
) -> axum::response::Response {
    if let Err(resp) = ensure_chat_workspace_role(&auth) {
        return resp;
    }
    let peer_id = match query.id.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() => match Uuid::parse_str(raw) {
            Ok(id) => Some(id),
            Err(_) => return Json(Vec::<serde_json::Value>::new()).into_response(),
        },
        _ => None,
    };
    let search_pattern = if peer_id.is_some() {
        "%%".to_string()
    } else {
        format!("%{}%", query.search.unwrap_or_default().trim())
    };
    let mut rows = match load_allowed_peer_rows(&deps, &state, &auth, &search_pattern).await {
        Ok(rows) => rows,
        Err(resp) => return resp,
    };
    if let Some(peer_id) = peer_id {
        rows.retain(|row| row.try_get::<Uuid, _>("id").ok() == Some(peer_id));
    }

    let mut peers = rows_to_peer_json(rows);
    if auth.role != Role::Patient {
        for peer in &mut peers {
            if peer.get("role").and_then(Value::as_str) == Some("patient")
                && let Some(pid) = peer
                    .get("id")
                    .and_then(Value::as_str)
                    .and_then(|raw| Uuid::parse_str(raw).ok())
            {
                let shared = match load_shared_active_patients_for_staff_and_portal(
                    &deps, &state, &auth, pid,
                )
                .await
                {
                    Ok(items) => items,
                    Err(resp) => return resp,
                };
                if let Some(obj) = peer.as_object_mut() {
                    obj.insert("shared_patients".to_string(), shared_patients_json(&shared));
                }
            }
        }
    }

    Json(peers).into_response()
}

pub(super) fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(serde_json::json!({"error": status.canonical_reason().unwrap_or("error"), "message": message})),
    )
        .into_response()
}

pub(super) fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '.' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub(super) fn e2e_attachment_mime_type(name: &str) -> Option<&'static str> {
    let extension = std::path::Path::new(name)
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase);
    match extension.as_deref() {
        Some("pdf") => Some("application/pdf"),
        Some("png") => Some("image/png"),
        Some("jpg" | "jpeg") => Some("image/jpeg"),
        Some("gif") => Some("image/gif"),
        Some("webp") => Some("image/webp"),
        Some("heic") => Some("image/heic"),
        Some("heif") => Some("image/heif"),
        Some("txt") => Some("text/plain"),
        Some("csv") => Some("text/csv"),
        Some("doc") => Some("application/msword"),
        Some("docx") => {
            Some("application/vnd.openxmlformats-officedocument.wordprocessingml.document")
        }
        Some("xls") => Some("application/vnd.ms-excel"),
        Some("xlsx") => Some("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
        Some("dcm") => Some("application/dicom"),
        _ => None,
    }
}

pub(super) fn parse_role_name(value: &str) -> Option<Role> {
    match value {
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

pub(super) fn can_have_patient_chat(role: Role) -> bool {
    matches!(
        role,
        Role::Ceo
            | Role::PatientManager
            | Role::TeamleadInterpreter
            | Role::Interpreter
            | Role::Concierge
    )
}

pub(super) fn can_access_chat_workspace(role: Role) -> bool {
    role == Role::Patient || role.can(Capability::ChatUse)
}

pub(super) fn can_message_internal_staff(role: Role) -> bool {
    role.can(Capability::ChatUse)
}

pub fn staff_roles_may_chat(a: Role, b: Role) -> bool {
    const IT_ADMIN_PEERS: [Role; 3] = [Role::Ceo, Role::PatientManager, Role::Billing];
    if !can_message_internal_staff(a) || !can_message_internal_staff(b) {
        return false;
    }
    match (a, b) {
        (Role::ItAdmin, other) | (other, Role::ItAdmin) => IT_ADMIN_PEERS.contains(&other),
        _ => true,
    }
}

#[allow(clippy::result_large_err)]
pub(super) fn ensure_chat_workspace_role(auth: &AuthUser) -> Result<(), axum::response::Response> {
    if can_access_chat_workspace(auth.role) {
        return Ok(());
    }
    Err(err(
        StatusCode::FORBIDDEN,
        "Your role cannot access the chat workspace",
    ))
}

pub async fn load_active_peer(
    state: &AppState,
    user_id: Uuid,
) -> Result<Option<(String, Role)>, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT role
           FROM users
           WHERE id = $1
             AND is_active = true"#,
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, peer_id = %user_id, "load message peer");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate chat peer",
        )
    })?;

    let Some(row) = row else {
        return Ok(None);
    };
    let role_name = row.try_get::<String, _>("role").unwrap_or_default();
    let Some(role) = parse_role_name(&role_name) else {
        return Ok(None);
    };

    Ok(Some((role_name, role)))
}

pub(super) async fn has_explicit_patient_deny(
    db: &sqlx::PgPool,
    staff_user_id: Uuid,
    staff_role: Role,
    patient_id: Uuid,
) -> Result<bool, axum::response::Response> {
    access::staff_user_denied_patient_view(db, staff_user_id, staff_role, patient_id)
        .await
        .map_err(|error| {
            tracing::error!(%error, staff_user_id = %staff_user_id, patient_id = %patient_id, "check patient chat deny rule");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate chat permissions",
            )
        })
}

pub(super) fn message_in_patient_scope(
    scope: Option<&[Uuid]>,
    message_patient: Option<Uuid>,
) -> bool {
    match scope {
        None => true,
        Some(allowed) => message_patient.is_some_and(|pid| allowed.contains(&pid)),
    }
}

#[allow(clippy::result_large_err)]
pub(super) fn parse_header_patient_id(
    headers: &HeaderMap,
) -> Result<Option<Uuid>, axum::response::Response> {
    let Some(value) = headers.get("x-patient-id") else {
        return Ok(None);
    };
    let raw = value
        .to_str()
        .map(str::trim)
        .map_err(|_| err(StatusCode::BAD_REQUEST, "Invalid patient selection"))?;
    if raw.is_empty() {
        return Ok(None);
    }
    Uuid::parse_str(raw)
        .map(Some)
        .map_err(|_| err(StatusCode::BAD_REQUEST, "Invalid patient selection"))
}

pub(super) struct SharedChatPatient {
    pub(super) id: Uuid,
    pub(super) name: String,
    pub(super) patient_id: Option<String>,
}

pub(super) fn shared_patients_json(patients: &[SharedChatPatient]) -> Value {
    Value::Array(
        patients
            .iter()
            .map(|p| {
                json!({
                    "id": p.id,
                    "name": p.name,
                    "patient_id": p.patient_id,
                })
            })
            .collect(),
    )
}

pub(super) async fn load_shared_active_patients_for_staff_and_portal<D: MessagesDeps>(
    deps: &D,
    state: &AppState,
    staff_auth: &AuthUser,
    patient_user_id: Uuid,
) -> Result<Vec<SharedChatPatient>, axum::response::Response> {
    let today = app_time::today();
    let rows = sqlx::query(
        r#"SELECT DISTINCT
                  p.id,
                  BTRIM(concat_ws(' ', p.first_name, p.last_name)) AS name,
                  p.patient_id AS patient_code
           FROM patient_assignments guardian
           JOIN patient_assignments staff
             ON staff.patient_id = guardian.patient_id
           JOIN patients p
             ON p.id = guardian.patient_id
           WHERE guardian.user_id = $1
             AND guardian.revoked_at IS NULL
             AND staff.user_id = $2
             AND staff.revoked_at IS NULL
             AND p.is_active = true
             AND p.lifecycle_status = 'active'
             AND NOT (
                 guardian.source = 'lead_guardian'
                 AND p.birth_date IS NOT NULL
                 AND (p.birth_date + INTERVAL '18 years')::date <= $3
             )
           ORDER BY p.id"#,
    )
    .bind(patient_user_id)
    .bind(staff_auth.user_id)
    .bind(today)
    .fetch_all(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, "check guardian chat assignment");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate chat permissions",
        )
    })?;

    let mut accessible = Vec::with_capacity(rows.len());
    for row in rows {
        let id = row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil());
        if id.is_nil() {
            continue;
        }
        if deps.has_patient_access(state, staff_auth, id).await? {
            accessible.push(SharedChatPatient {
                id,
                name: row.try_get::<String, _>("name").unwrap_or_default(),
                patient_id: row
                    .try_get::<Option<String>, _>("patient_code")
                    .ok()
                    .flatten(),
            });
        }
    }
    Ok(accessible)
}

pub(super) async fn resolve_shared_active_patient_for_staff_and_portal<D: MessagesDeps>(
    deps: &D,
    state: &AppState,
    staff_auth: &AuthUser,
    patient_user_id: Uuid,
    explicit_patient_id: Option<Uuid>,
) -> Result<Option<Uuid>, axum::response::Response> {
    let shared =
        load_shared_active_patients_for_staff_and_portal(deps, state, staff_auth, patient_user_id)
            .await?;
    if shared.is_empty() {
        return Ok(None);
    }

    if let Some(requested) = explicit_patient_id.or(staff_auth.selected_patient_id) {
        if shared.iter().any(|patient| patient.id == requested) {
            return Ok(Some(requested));
        }
        return Err(err(
            StatusCode::FORBIDDEN,
            "You cannot exchange messages for this patient",
        ));
    }

    if shared.len() == 1 {
        return Ok(Some(shared[0].id));
    }

    Err((
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({
            "error": "patient_context_required",
            "message": "Select which patient this message belongs to"
        })),
    )
        .into_response())
}

pub(super) async fn can_message_known_peer<D: MessagesDeps>(
    deps: &D,
    state: &AppState,
    auth: &AuthUser,
    peer_id: Uuid,
    peer_role: Role,
) -> Result<bool, axum::response::Response> {
    if peer_id == auth.user_id {
        return Ok(false);
    }

    if auth.role == Role::Patient && peer_role == Role::Patient {
        return Ok(false);
    }

    if auth.role == Role::Patient {
        if !can_have_patient_chat(peer_role) {
            return Ok(false);
        }
        let patient_id = deps.resolve_self_patient_id(state, auth).await?;
        let assigned = has_active_patient_assignment(&state.db, patient_id, peer_id)
            .await
            .map_err(|error| {
                tracing::error!(%error, "check patient chat assignment");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate chat permissions",
                )
            })?;
        if !assigned {
            return Ok(false);
        }
        if peer_role != Role::Ceo
            && has_explicit_patient_deny(&state.db, peer_id, peer_role, patient_id).await?
        {
            return Ok(false);
        }
        let gate = patient_portal_closure::gate_for(state, patient_id).await?;
        return Ok(gate.allows_id("chat", peer_id));
    }
    if peer_role == Role::Patient {
        if !can_have_patient_chat(auth.role) {
            return Ok(false);
        }
        return Ok(
            !load_shared_active_patients_for_staff_and_portal(deps, state, auth, peer_id)
                .await?
                .is_empty(),
        );
    }

    Ok(staff_roles_may_chat(auth.role, peer_role))
}

pub(super) async fn ensure_message_peer_access<D: MessagesDeps>(
    deps: &D,
    state: &AppState,
    auth: &AuthUser,
    peer_id: Uuid,
) -> Result<(), axum::response::Response> {
    let _ = ensure_message_peer_access_with_patient_scope(deps, state, auth, peer_id).await?;
    Ok(())
}

pub(super) async fn ensure_message_peer_access_with_patient_scope<D: MessagesDeps>(
    deps: &D,
    state: &AppState,
    auth: &AuthUser,
    peer_id: Uuid,
) -> Result<Option<Vec<Uuid>>, axum::response::Response> {
    let Some((_, peer_role)) = load_active_peer(state, peer_id).await? else {
        return Err(err(StatusCode::NOT_FOUND, "Chat peer not found"));
    };

    if auth.role == Role::Patient {
        if !can_message_known_peer(deps, state, auth, peer_id, peer_role).await? {
            return Err(err(
                StatusCode::FORBIDDEN,
                "You cannot exchange messages with this user",
            ));
        }
        let self_patient_id = deps.resolve_self_patient_id(state, auth).await?;
        return Ok(Some(vec![self_patient_id]));
    }

    if peer_role == Role::Patient {
        if !can_have_patient_chat(auth.role) {
            return Err(err(
                StatusCode::FORBIDDEN,
                "You cannot exchange messages with this user",
            ));
        }
        let shared =
            load_shared_active_patients_for_staff_and_portal(deps, state, auth, peer_id).await?;
        if shared.is_empty() {
            return Err(err(
                StatusCode::FORBIDDEN,
                "You cannot exchange messages with this user",
            ));
        }
        return Ok(Some(shared.into_iter().map(|patient| patient.id).collect()));
    }

    if !staff_roles_may_chat(auth.role, peer_role) {
        return Err(err(
            StatusCode::FORBIDDEN,
            "You cannot exchange messages with this user",
        ));
    }

    Ok(None)
}

pub async fn ensure_message_peer_write_access_with_deps<D: MessagesDeps>(
    deps: &D,
    state: &AppState,
    auth: &AuthUser,
    peer_id: Uuid,
    explicit_patient_id: Option<Uuid>,
) -> Result<Option<Uuid>, axum::response::Response> {
    let Some((_, peer_role)) = load_active_peer(state, peer_id).await? else {
        return Err(err(StatusCode::NOT_FOUND, "Chat peer not found"));
    };
    if !can_message_known_peer(deps, state, auth, peer_id, peer_role).await? {
        return Err(err(
            StatusCode::FORBIDDEN,
            "You cannot exchange messages with this user",
        ));
    }
    let patient_id = if auth.role == Role::Patient {
        Some(deps.resolve_self_patient_id(state, auth).await?)
    } else if peer_role == Role::Patient {
        resolve_shared_active_patient_for_staff_and_portal(
            deps,
            state,
            auth,
            peer_id,
            explicit_patient_id,
        )
        .await?
    } else {
        None
    };
    if let Some(pid) = patient_id {
        deps.ensure_patient_processing_not_restricted(state, pid)
            .await?;
    }
    Ok(patient_id)
}

pub(super) async fn load_allowed_peer_rows<D: MessagesDeps>(
    deps: &D,
    state: &AppState,
    auth: &AuthUser,
    search_pattern: &str,
) -> Result<Vec<sqlx::postgres::PgRow>, axum::response::Response> {
    if auth.role == Role::Patient {
        let patient_id = deps.resolve_self_patient_id(state, auth).await?;
        let candidates = sqlx::query(
            r#"SELECT DISTINCT
                    u.id, u.name, ''::text AS email, u.role,
                    CASE WHEN u.role = 'ceo' THEN 0 ELSE 1 END AS role_sort
               FROM users u
               JOIN patient_assignments pa
                 ON pa.user_id = u.id
                AND pa.patient_id = $1
                AND pa.revoked_at IS NULL
               WHERE u.is_active = true
                 AND u.id <> $2
                 AND u.role <> 'patient'
                 AND u.role IN (
                    'ceo',
                    'patient_manager',
                    'teamlead_interpreter',
                    'interpreter',
                    'concierge'
                 )
                 AND ($3::text = '%%' OR u.name ILIKE $3)
                 -- A closed cabinet offers only the kept conversations.
                 AND portal_item_visible($1, 'chat', u.id::text)
               ORDER BY role_sort, u.name"#,
        )
        .bind(patient_id)
        .bind(auth.user_id)
        .bind(search_pattern)
        .fetch_all(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, user_id = %auth.user_id, "load patient chat peers");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load allowed chat peers",
            )
        })?;
        let mut allowed = Vec::with_capacity(candidates.len());
        for row in candidates {
            let Ok(staff_id) = row.try_get::<Uuid, _>("id") else {
                continue;
            };
            let role_name = row.try_get::<String, _>("role").unwrap_or_default();
            let Some(staff_role) = parse_role_name(&role_name) else {
                continue;
            };
            if staff_role != Role::Ceo
                && has_explicit_patient_deny(&state.db, staff_id, staff_role, patient_id).await?
            {
                continue;
            }
            allowed.push(row);
        }
        return Ok(allowed);
    }

    let chat_roles: Vec<String> = gmed_domain::access::capabilities::STAFF_ROLES
        .iter()
        .copied()
        .filter(|role| staff_roles_may_chat(auth.role, *role))
        .filter_map(access::role_db_name)
        .map(str::to_string)
        .collect();
    let mut rows = sqlx::query(
        r#"SELECT id, name, email, role
           FROM users
           WHERE is_active = true
             AND id <> $1
             AND role = ANY($3)
             AND ($2::text = '%%' OR name ILIKE $2 OR email ILIKE $2)
            ORDER BY role, name"#,
    )
    .bind(auth.user_id)
    .bind(search_pattern)
    .bind(&chat_roles)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, user_id = %auth.user_id, "load internal chat peers");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load allowed chat peers",
        )
    })?;

    rows.extend(load_chat_portal_rows_with_deps(deps, state, auth, search_pattern).await?);
    Ok(rows)
}

async fn load_chat_portal_rows_with_deps<D: MessagesDeps>(
    deps: &D,
    state: &AppState,
    auth: &AuthUser,
    search_pattern: &str,
) -> Result<Vec<sqlx::postgres::PgRow>, axum::response::Response> {
    let mut rows = Vec::new();
    if can_have_patient_chat(auth.role) {
        let today = app_time::today();
        let view_scope = deps.load_patient_view_rule_scope(state, auth).await?;
        let patient_rows = sqlx::query(
            r#"SELECT p.id AS patient_id, u.id, u.name, u.email, u.role
               FROM patient_assignments pa_staff
               JOIN patient_assignments pa_patient
                 ON pa_patient.patient_id = pa_staff.patient_id
                AND pa_patient.revoked_at IS NULL
               JOIN patients p
                 ON p.id = pa_patient.patient_id
               JOIN users u
                 ON u.id = pa_patient.user_id
               WHERE pa_staff.user_id = $1
                 AND pa_staff.revoked_at IS NULL
                 AND p.is_active = true
                 AND p.lifecycle_status = 'active'
                 AND NOT (
                     pa_patient.source = 'lead_guardian'
                     AND p.birth_date IS NOT NULL
                     AND (p.birth_date + INTERVAL '18 years')::date <= $3
                 )
                 AND u.is_active = true
                 AND u.role = 'patient'
                 AND u.id <> $1
                 AND ($2::text = '%%' OR u.name ILIKE $2 OR u.email ILIKE $2)
               ORDER BY u.name, p.id"#,
        )
        .bind(auth.user_id)
        .bind(search_pattern)
        .bind(today)
        .fetch_all(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, user_id = %auth.user_id, "load patient chat peers");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load allowed chat peers",
            )
        })?;

        let mut seen_portal_users = std::collections::HashSet::new();
        for row in patient_rows {
            let Ok(pid) = row.try_get::<Uuid, _>("patient_id") else {
                continue;
            };
            if auth.role != Role::Ceo
                && deps.patient_view_rule_decision(&view_scope, pid) == Some(false)
            {
                continue;
            }
            let Ok(uid) = row.try_get::<Uuid, _>("id") else {
                continue;
            };
            if seen_portal_users.insert(uid) {
                rows.push(row);
            }
        }
    }
    Ok(rows)
}

/// Loads callable portal peers and their accessible shared patients in O(1) SQL
/// queries for `/video-calls/callable`: matches `u.name` only (with literal
/// backslash escaping via `ESCAPE '\'`), orders by `lower(u.name), u.id, p.id`,
/// and applies `patient_view_rules` once using the caller's preloaded scope.
pub async fn load_callable_portal_rows_with_deps<D: MessagesDeps>(
    deps: &D,
    state: &AppState,
    auth: &AuthUser,
    search_pattern: &str,
) -> Result<Vec<sqlx::postgres::PgRow>, axum::response::Response> {
    if !can_have_patient_chat(auth.role) {
        return Ok(Vec::new());
    }
    let today = app_time::today();
    let view_scope = deps.load_patient_view_rule_scope(state, auth).await?;
    let baseline_view = auth.role == Role::Ceo || auth.can(Capability::PatientsView);
    let patient_rows = sqlx::query(
        r#"SELECT DISTINCT
                  p.id AS patient_id,
                  BTRIM(concat_ws(' ', p.first_name, p.last_name)) AS patient_name,
                  p.patient_id AS patient_code,
                  u.id,
                  u.name,
                  u.email,
                  u.role,
                  lower(u.name) AS name_sort
           FROM patient_assignments pa_staff
           JOIN patient_assignments pa_patient
             ON pa_patient.patient_id = pa_staff.patient_id
            AND pa_patient.revoked_at IS NULL
           JOIN patients p
             ON p.id = pa_patient.patient_id
           JOIN users u
             ON u.id = pa_patient.user_id
           WHERE pa_staff.user_id = $1
             AND pa_staff.revoked_at IS NULL
             AND p.is_active = true
             AND p.lifecycle_status = 'active'
             AND NOT (
                 pa_patient.source = 'lead_guardian'
                 AND p.birth_date IS NOT NULL
                 AND (p.birth_date + INTERVAL '18 years')::date <= $3
             )
             AND u.is_active = true
             AND u.role = 'patient'
             AND u.id <> $1
             AND ($2::text = '%%' OR u.name ILIKE $2 ESCAPE '\')
           ORDER BY name_sort, u.id, p.id"#,
    )
    .bind(auth.user_id)
    .bind(search_pattern)
    .bind(today)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, user_id = %auth.user_id, "load callable portal peers");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load allowed chat peers",
        )
    })?;

    let mut rows = Vec::with_capacity(patient_rows.len());
    for row in patient_rows {
        let Ok(pid) = row.try_get::<Uuid, _>("patient_id") else {
            continue;
        };
        let allowed = auth.role == Role::Ceo
            || deps
                .patient_view_rule_decision(&view_scope, pid)
                .unwrap_or(baseline_view);
        if !allowed {
            continue;
        }
        rows.push(row);
    }
    Ok(rows)
}

pub async fn shared_patients_of_portal_with_deps<D: MessagesDeps>(
    deps: &D,
    state: &AppState,
    staff_auth: &AuthUser,
    portal_user_id: Uuid,
) -> Result<Vec<Value>, axum::response::Response> {
    let shared =
        load_shared_active_patients_for_staff_and_portal(deps, state, staff_auth, portal_user_id)
            .await?;
    Ok(match shared_patients_json(&shared) {
        Value::Array(items) => items,
        _ => Vec::new(),
    })
}

pub(super) fn rows_to_peer_json(rows: Vec<sqlx::postgres::PgRow>) -> Vec<serde_json::Value> {
    let mut seen = std::collections::HashSet::new();
    let mut peers = Vec::new();

    for row in rows {
        let id = row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil());
        if id.is_nil() || !seen.insert(id) {
            continue;
        }
        peers.push(serde_json::json!({
            "id": id,
            "name": row.try_get::<String, _>("name").unwrap_or_default(),
            "email": row.try_get::<String, _>("email").unwrap_or_default(),
            "role": row.try_get::<String, _>("role").unwrap_or_default(),
            "is_active": true,
        }));
    }

    peers
}
