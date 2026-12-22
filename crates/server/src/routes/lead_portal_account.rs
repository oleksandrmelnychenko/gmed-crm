use axum::{
    Json, Router,
    extract::{Extension, Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::get,
};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::auth::{password, password_policy};
use crate::routes::lead_portal_intake::OWN_LOGIN_CLOSED_SQL;
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

pub fn router() -> Router<AppState> {
    Router::new().route(
        "/leads/{lead_id}/portal-account",
        get(get_lead_portal_account).post(issue_lead_portal_access),
    )
}

pub(crate) fn may_issue_portal_password(role: Role) -> bool {
    matches!(role, Role::Ceo | Role::PatientManager)
}

pub(crate) fn normalize_portal_email(raw: Option<&str>) -> Option<String> {
    crate::email_address::normalize_stored_email(raw?)
}

pub(crate) async fn email_owner<'e, E>(
    executor: E,
    email: &str,
    except_user: Option<Uuid>,
) -> Result<Option<Value>, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    let row = sqlx::query(
        r#"SELECT u.id, u.name, u.role, u.is_active,
                  lead.id AS lead_id,
                  NULLIF(btrim(concat_ws(' ', lead.first_name, lead.last_name)), '') AS lead_name,
                  patient.id AS patient_uuid,
                  patient.patient_id AS patient_code,
                  NULLIF(btrim(concat_ws(' ', patient.first_name, patient.last_name)), '') AS patient_name
           FROM users u
           LEFT JOIN leads lead ON lead.portal_user_id = u.id
           LEFT JOIN LATERAL (
               SELECT p.id, p.patient_id, p.first_name, p.last_name
               FROM patient_assignments pa
               JOIN patients p ON p.id = pa.patient_id
               WHERE pa.user_id = u.id
                 AND pa.revoked_at IS NULL
                 AND pa.source <> 'lead_guardian'
                 AND u.role = 'patient'
               ORDER BY pa.assigned_at DESC
               LIMIT 1
           ) patient ON true
           WHERE lower(btrim(u.email)) = $1
             AND ($2::uuid IS NULL OR u.id <> $2)
           LIMIT 1"#,
    )
    .bind(email)
    .bind(except_user)
    .fetch_optional(executor)
    .await?;
    Ok(row.map(|row| {
        json!({
            "user_id": row.try_get::<Uuid, _>("id").ok(),
            "name": row.try_get::<String, _>("name").ok(),
            "role": row.try_get::<String, _>("role").ok(),
            "is_active": row.try_get::<bool, _>("is_active").ok(),
            "lead_id": row.try_get::<Option<Uuid>, _>("lead_id").ok().flatten(),
            "lead_name": row.try_get::<Option<String>, _>("lead_name").ok().flatten(),
            "patient_id": row.try_get::<Option<Uuid>, _>("patient_uuid").ok().flatten(),
            "patient_code": row.try_get::<Option<String>, _>("patient_code").ok().flatten(),
            "patient_name": row.try_get::<Option<String>, _>("patient_name").ok().flatten(),
        })
    }))
}

pub(crate) fn email_taken_response(owner: Value) -> axum::response::Response {
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": "Conflict",
            "code": "portal_email_taken",
            "message": "Email already belongs to an account",
            "owner": owner,
        })),
    )
        .into_response()
}

pub(crate) async fn email_taken_response_for_caller(
    state: &AppState,
    auth: &AuthUser,
    mut owner: Value,
) -> axum::response::Response {
    if !auth.role.has_full_access()
        && let Some(map) = owner.as_object_mut()
    {
        let mut hide_patient = false;
        if let Some(pid) = map
            .get("patient_id")
            .and_then(Value::as_str)
            .and_then(|s| Uuid::parse_str(s).ok())
        {
            let allowed = auth.role.can(Capability::PatientsView)
                && matches!(
                    crate::routes::patients::has_patient_access(state, auth, pid).await,
                    Ok(true)
                );
            if !allowed {
                hide_patient = true;
                map.insert("patient_id".to_string(), Value::Null);
                map.insert("patient_code".to_string(), Value::Null);
                map.insert("patient_name".to_string(), Value::Null);
            }
        }
        if !auth.role.can(Capability::LeadsView) {
            map.insert("lead_id".to_string(), Value::Null);
            map.insert("lead_name".to_string(), Value::Null);
        }
        let owner_role = map.get("role").and_then(Value::as_str).unwrap_or("");
        let is_internal_staff = auth.role != Role::Patient;
        if hide_patient
            || (owner_role == "patient"
                && !auth.role.can(Capability::LeadsView)
                && !auth.role.can(Capability::PatientsView))
            || (owner_role != "patient" && !is_internal_staff)
        {
            map.insert("user_id".to_string(), Value::Null);
            map.insert("name".to_string(), Value::Null);
        }
    }
    email_taken_response(owner)
}

#[allow(clippy::result_large_err)]
pub(crate) async fn require_credential_management_scope(
    state: &AppState,
    auth: &AuthUser,
    target_user_id: Uuid,
    current_patient_id: Option<Uuid>,
) -> Result<(), axum::response::Response> {
    let target_role: Option<String> = sqlx::query_scalar("SELECT role FROM users WHERE id = $1")
        .bind(target_user_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|error| {
            tracing::error!(%error, %target_user_id, "verify portal account role");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        })?;
    if target_role.as_deref() != Some("patient") {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }
    if auth.role.has_full_access() {
        return Ok(());
    }
    let linked_patients: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT DISTINCT patient_id FROM (
               SELECT pa.patient_id
               FROM patient_assignments pa
               WHERE pa.user_id = $1 AND pa.revoked_at IS NULL
               UNION
               SELECT l.converted_patient_id AS patient_id
               FROM leads l
               WHERE l.portal_user_id = $1 AND l.converted_patient_id IS NOT NULL
               UNION
               SELECT l.converted_patient_id AS patient_id
               FROM lead_portal_access a
               JOIN leads l ON l.id = a.lead_id
               WHERE a.user_id = $1 AND a.revoked_at IS NULL AND l.converted_patient_id IS NOT NULL
           ) scope
           WHERE patient_id IS NOT NULL"#,
    )
    .bind(target_user_id)
    .fetch_all(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, %target_user_id, "load portal account patient scope");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    let mut to_check = linked_patients;
    if let Some(pid) = current_patient_id
        && !to_check.contains(&pid)
    {
        to_check.push(pid);
    }
    for patient_id in to_check {
        match crate::routes::patients::has_patient_edit_access(state, auth, patient_id).await {
            Ok(true) => {}
            Ok(false) => {
                return Err(err(
                    StatusCode::FORBIDDEN,
                    "This portal account is linked to a patient outside your access scope",
                ));
            }
            Err(response) => return Err(response),
        }
    }
    Ok(())
}

pub(crate) fn with_no_store(mut response: axum::response::Response) -> axum::response::Response {
    response.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    response.headers_mut().insert(
        axum::http::header::PRAGMA,
        axum::http::HeaderValue::from_static("no-cache"),
    );
    response
}

pub(crate) struct NewPortalAccount {
    pub user_id: Uuid,
    pub email: String,
    pub one_time_password: Option<String>,
    pub reused: bool,
}

pub(crate) async fn reusable_guardian_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    email: &str,
    name: &str,
    birth_date: Option<chrono::NaiveDate>,
    except_lead: Option<Uuid>,
    except_patient: Option<Uuid>,
) -> Result<Option<Uuid>, sqlx::Error> {
    Ok(reusable_guardian_scoped_in_tx(
        tx,
        email,
        name,
        birth_date,
        except_lead,
        except_patient,
        false,
    )
    .await?
    .map(|guardian| guardian.user_id))
}

pub(crate) struct ReusableGuardian {
    pub user_id: Uuid,
    pub deactivated_by_coming_of_age: bool,
}

pub(crate) async fn reusable_guardian_scoped_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    email: &str,
    name: &str,
    birth_date: Option<chrono::NaiveDate>,
    except_lead: Option<Uuid>,
    except_patient: Option<Uuid>,
    accept_came_of_age: bool,
) -> Result<Option<ReusableGuardian>, sqlx::Error> {
    let Some(user) = sqlx::query(
        "SELECT id, name, role, is_active,
                EXISTS (SELECT 1 FROM lead_archive_closed_logins c WHERE c.user_id = users.id)
                    AS closed_by_archive
         FROM users WHERE lower(btrim(email)) = $1 FOR UPDATE",
    )
    .bind(email)
    .fetch_optional(&mut **tx)
    .await?
    else {
        return Ok(None);
    };
    let active: bool = user.try_get("is_active")?;
    // Closed with an archived request only: a new one opens the login again.
    let usable = active || user.try_get::<bool, _>("closed_by_archive")?;
    if user.try_get::<String, _>("role")? != "patient"
        || (!active && !accept_came_of_age)
        || !super::lead_portal_guardians::compatible_person_name(
            &user.try_get::<String, _>("name")?,
            name,
        )
        || super::leads::is_minor_on(birth_date, crate::app_time::today())
    {
        return Ok(None);
    }
    let user_id: Uuid = user.try_get("id")?;
    let (guardian, own_record): (bool, bool) = sqlx::query_as(
        r#"SELECT
           EXISTS(SELECT 1 FROM lead_portal_access a JOIN leads l ON l.id=a.lead_id
                  WHERE a.user_id=$1 AND a.kind='guardian' AND a.revoked_at IS NULL
                    AND l.qualification_status <> 'deleted')
           OR EXISTS(SELECT 1 FROM patient_assignments pa
                     WHERE pa.user_id=$1 AND pa.source='lead_guardian' AND pa.revoked_at IS NULL),
           EXISTS(SELECT 1 FROM leads l WHERE l.portal_user_id=$1 AND l.qualification_status <> 'deleted'
                  AND ($2::uuid IS NULL OR l.id<>$2)
                  AND ($3::uuid IS NULL OR l.converted_patient_id IS DISTINCT FROM $3))
           OR EXISTS(SELECT 1 FROM patient_assignments pa JOIN patients p ON p.id=pa.patient_id
                     WHERE pa.user_id=$1 AND pa.source <> 'lead_guardian'
                       AND p.lifecycle_status <> 'deleted' AND ($3::uuid IS NULL OR p.id<>$3))"#,
    ).bind(user_id).bind(except_lead).bind(except_patient).fetch_one(&mut **tx).await?;
    if own_record {
        return Ok(None);
    }
    let deactivated_by_coming_of_age = if usable {
        if !guardian {
            return Ok(None);
        }
        false
    } else {
        if guardian || !ended_by_coming_of_age_in_tx(tx, user_id).await? {
            return Ok(None);
        }
        true
    };
    let profiles = guardian_profiles_in_tx(tx, user_id, deactivated_by_coming_of_age).await?;
    let mut previous_birth_date = None;
    for profile in profiles {
        if !super::lead_portal_guardians::compatible_person_name(&profile.name, name) {
            return Ok(None);
        }
        if let Some(known) = profile
            .contact
            .get("birth_date")
            .and_then(Value::as_str)
            .and_then(|date| chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").ok())
        {
            if super::leads::is_minor_on(Some(known), crate::app_time::today())
                || birth_date.is_some_and(|date| date != known)
                || previous_birth_date.is_some_and(|date| date != known)
            {
                return Ok(None);
            }
            previous_birth_date = Some(known);
        }
    }
    Ok(Some(ReusableGuardian {
        user_id,
        deactivated_by_coming_of_age,
    }))
}

async fn ended_by_coming_of_age_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        r#"WITH links AS (
               SELECT a.revoked_at, a.revoked_reason
               FROM lead_portal_access a
               WHERE a.user_id = $1 AND a.kind = 'guardian'
               UNION ALL
               SELECT pa.revoked_at, pa.revoked_reason
               FROM patient_assignments pa
               WHERE pa.user_id = $1 AND pa.source = 'lead_guardian'
           )
           SELECT COALESCE(
               EXISTS (SELECT 1 FROM links)
               AND NOT EXISTS (SELECT 1 FROM links WHERE revoked_at IS NULL)
               AND (SELECT revoked_reason FROM links
                    ORDER BY revoked_at DESC LIMIT 1) = $2,
               false)"#,
    )
    .bind(user_id)
    .bind(crate::services::coming_of_age::REVOKE_REASON)
    .fetch_one(&mut **tx)
    .await
}

async fn guardian_profiles_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
    ended_by_coming_of_age: bool,
) -> Result<Vec<crate::services::lead_guardian_identity::CanonicalGuardianIdentity>, sqlx::Error> {
    let grants: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT a.lead_id,a.trusted_contact_id FROM lead_portal_access a
         JOIN leads child ON child.id=a.lead_id
         LEFT JOIN lead_representatives r ON r.lead_id=a.lead_id AND r.contact_id=a.trusted_contact_id
         WHERE a.user_id=$1 AND a.kind='guardian'
           AND (a.revoked_at IS NULL OR ($2 AND a.revoked_reason = $3))
           AND a.trusted_contact_id IS NOT NULL AND child.qualification_status <> 'deleted'
         ORDER BY r.updated_at DESC NULLS LAST,a.created_at DESC,a.id",
    )
    .bind(user_id)
    .bind(ended_by_coming_of_age)
    .bind(crate::services::coming_of_age::REVOKE_REASON)
    .fetch_all(&mut **tx)
    .await?;
    let leads = grants.iter().map(|(lead, _)| *lead).collect::<Vec<_>>();
    let profiles = crate::services::lead_guardian_identity::load_many(tx, &leads).await?;
    Ok(grants
        .into_iter()
        .filter_map(|(lead, contact)| {
            profiles
                .get(&lead)
                .and_then(|people| {
                    people
                        .iter()
                        .find(|person| person.contact_id == Some(contact))
                })
                .cloned()
        })
        .collect())
}

pub(crate) async fn existing_parent_patients_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    email: &str,
    name: &str,
    birth_date: Option<chrono::NaiveDate>,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let Some(user_id) = reusable_guardian_in_tx(tx, email, name, birth_date, None, None).await?
    else {
        return Ok(Vec::new());
    };
    let ids = guardian_profiles_in_tx(tx, user_id, false)
        .await?
        .into_iter()
        .filter_map(|person| person.related_patient_id)
        .collect::<Vec<_>>();
    sqlx::query_scalar("SELECT id FROM patients WHERE id=ANY($1) AND lifecycle_status <> 'deleted' AND legal_status->>'anonymized_at' IS NULL ORDER BY id")
        .bind(ids).fetch_all(&mut **tx).await
}

async fn fill_guardian_profile_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    user_id: Uuid,
    ended_by_coming_of_age: bool,
) -> Result<(), sqlx::Error> {
    if let Some(profile) = guardian_profiles_in_tx(tx, user_id, ended_by_coming_of_age)
        .await?
        .first()
    {
        let contact = &profile.contact;
        let extras = &profile.extras;
        let text = |key: &str| extras.get(key).and_then(Value::as_str);
        let birth_date = contact
            .get("birth_date")
            .and_then(Value::as_str)
            .and_then(|date| chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").ok());
        sqlx::query(
            r#"UPDATE leads SET date_of_birth=COALESCE(date_of_birth,$2),
               phone=COALESCE(NULLIF(btrim(phone),''),$3),
               address_supplement=COALESCE(NULLIF(btrim(address_supplement),''),$9),
               street_address=COALESCE(NULLIF(btrim(street_address),''),$4),
               zip_code=COALESCE(NULLIF(btrim(zip_code),''),$5),
               city=COALESCE(NULLIF(btrim(city),''),$6), country=COALESCE(NULLIF(btrim(country),''),$7),
               citizenships=CASE WHEN cardinality(citizenships)=0 THEN $8 ELSE citizenships END
               WHERE id=$1"#,
        ).bind(lead_id).bind(birth_date).bind(contact.get("phone").and_then(Value::as_str))
            .bind(text("street")).bind(text("zip")).bind(text("city"))
            .bind(text("country")).bind(&profile.citizenships).bind(text("address_supplement")).execute(&mut **tx).await?;
    }
    Ok(())
}

pub(crate) async fn create_for_lead_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    email: &str,
    name: &str,
    created_by: Uuid,
) -> Result<NewPortalAccount, sqlx::Error> {
    let (birth_date, converted_patient, repeat_patient): (
        Option<chrono::NaiveDate>,
        Option<Uuid>,
        Option<Uuid>,
    ) = sqlx::query_as(
        "SELECT date_of_birth, converted_patient_id, repeat_patient_id FROM leads WHERE id=$1",
    )
    .bind(lead_id)
    .fetch_one(&mut **tx)
    .await?;
    if let Some(repeat_patient_id) = repeat_patient
        && let Some(existing_user_id) = sqlx::query_scalar::<_, Uuid>(
            r#"SELECT pa.user_id
               FROM patient_assignments pa
               JOIN users u ON u.id = pa.user_id
               WHERE pa.patient_id = $1
                 AND pa.revoked_at IS NULL
                 AND pa.source <> 'lead_guardian'
                 AND u.role = 'patient'
                 AND u.is_active
                 AND lower(btrim(u.email)) = lower(btrim($2))
               ORDER BY pa.assigned_at DESC, pa.user_id DESC
               LIMIT 1"#,
        )
        .bind(repeat_patient_id)
        .bind(email)
        .fetch_optional(&mut **tx)
        .await?
        && crate::routes::leads::take_over_patient_login_in_tx(
            tx,
            lead_id,
            repeat_patient_id,
            existing_user_id,
            created_by,
        )
        .await?
    {
        audit::write_in_transaction(
            tx,
            &audit::domain_event(
                "reuse_repeat_patient_portal_account",
                Some(created_by),
                "lead",
                Some(lead_id),
                json!({
                    "portal_user_id": existing_user_id,
                    "repeat_patient_id": repeat_patient_id,
                    "password_changed": false,
                }),
            ),
        )
        .await?;
        return Ok(NewPortalAccount {
            user_id: existing_user_id,
            email: email.to_string(),
            one_time_password: None,
            reused: true,
        });
    }
    if let Some(guardian) = reusable_guardian_scoped_in_tx(
        tx,
        email,
        name,
        birth_date,
        Some(lead_id),
        converted_patient.or(repeat_patient),
        true,
    )
    .await?
    {
        let user_id = guardian.user_id;
        reopen_archive_closed_login_in_tx(tx, user_id, lead_id, created_by).await?;
        if guardian.deactivated_by_coming_of_age {
            sqlx::query(
                "UPDATE users SET is_active = true, updated_at = now()
                 WHERE id = $1 AND role = 'patient' AND NOT is_active",
            )
            .bind(user_id)
            .execute(&mut **tx)
            .await?;
            audit::write_in_transaction(
                tx,
                &audit::domain_event(
                    "reactivate_guardian_for_own_lead",
                    Some(created_by),
                    "lead",
                    Some(lead_id),
                    json!({
                        "portal_user_id": user_id,
                        "deactivated_reason": crate::services::coming_of_age::REVOKE_REASON,
                        "password_changed": false,
                    }),
                ),
            )
            .await?;
        }
        sqlx::query("UPDATE leads SET portal_user_id=$2 WHERE id=$1")
            .bind(lead_id)
            .bind(user_id)
            .execute(&mut **tx)
            .await?;
        fill_guardian_profile_in_tx(tx, lead_id, user_id, guardian.deactivated_by_coming_of_age)
            .await?;
        audit::write_in_transaction(tx, &audit::domain_event("reuse_guardian_for_own_lead",
            Some(created_by), "lead", Some(lead_id),
            json!({"portal_user_id":user_id,"password_changed":false,"child_access_preserved":true}))).await?;
        return Ok(NewPortalAccount {
            user_id,
            email: email.to_string(),
            one_time_password: None,
            reused: true,
        });
    }
    let one_time_password = password_policy::generate_one_time_password();
    let hash = password::hash_password_async(one_time_password.clone())
        .await
        .map_err(|error| sqlx::Error::Protocol(format!("hash portal password: {error}")))?;
    let user_id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO users (email, password_hash, name, role, is_active, password_reset_required)
           VALUES ($1, $2, $3, 'patient', true, false)
           RETURNING id"#,
    )
    .bind(email)
    .bind(&hash)
    .bind(name)
    .fetch_one(&mut **tx)
    .await?;
    sqlx::query("UPDATE leads SET portal_user_id = $2 WHERE id = $1")
        .bind(lead_id)
        .bind(user_id)
        .execute(&mut **tx)
        .await?;
    audit::write_in_transaction(
        tx,
        &audit::domain_event(
            "create_lead_portal_account",
            Some(created_by),
            "lead",
            Some(lead_id),
            json!({ "portal_user_id": user_id, "email": email }),
        ),
    )
    .await?;
    Ok(NewPortalAccount {
        user_id,
        email: email.to_string(),
        one_time_password: Some(one_time_password),
        reused: false,
    })
}

pub(crate) fn new_account_payload(account: &NewPortalAccount, viewer: Role) -> Value {
    json!({
        "user_id": account.user_id,
        "email": account.email,
        "created": !account.reused,
        "reused": account.reused,
        "password_changed": !account.reused,
        "one_time_password": may_issue_portal_password(viewer)
            .then(|| account.one_time_password.clone()),
    })
}

pub(crate) async fn sync_email_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    email: &str,
) -> Result<Option<Uuid>, sqlx::Error> {
    let Some(user_id) = portal_user_of_lead(&mut **tx, lead_id).await? else {
        return Ok(None);
    };
    if crate::routes::lead_portal_guardians::has_other_active_links(tx, user_id, lead_id).await? {
        return Ok(None);
    }
    sqlx::query_scalar(
        r#"UPDATE users u
           SET email = $2, updated_at = now()
           FROM leads l
           WHERE l.id = $1
             AND u.id = l.portal_user_id
             AND u.role = 'patient'
             AND lower(btrim(u.email)) <> $2
           RETURNING u.id"#,
    )
    .bind(lead_id)
    .bind(email)
    .fetch_optional(&mut **tx)
    .await
}

pub(crate) async fn sync_name_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    let Some(user_id) = portal_user_of_lead(&mut **tx, lead_id).await? else {
        return Ok(None);
    };
    if crate::routes::lead_portal_guardians::has_other_active_links(tx, user_id, lead_id).await? {
        return Ok(None);
    }
    sqlx::query_scalar(
        r#"WITH lead_name AS (
               SELECT portal_user_id AS user_id,
                      NULLIF(btrim(concat_ws(' ', btrim(first_name), btrim(last_name))), '')
                          AS name
               FROM leads
               WHERE id = $1
                 AND converted_patient_id IS NULL
                 AND qualification_status <> 'deleted'
           )
           UPDATE users u
           SET name = lead_name.name, updated_at = now()
           FROM lead_name
           WHERE u.id = lead_name.user_id
             AND u.role = 'patient'
             AND lead_name.name IS NOT NULL
             AND u.name IS DISTINCT FROM lead_name.name
           RETURNING u.id"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut **tx)
    .await
}

pub(crate) async fn portal_user_of_lead<'e, E>(
    executor: E,
    lead_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    sqlx::query_scalar::<_, Option<Uuid>>("SELECT portal_user_id FROM leads WHERE id = $1")
        .bind(lead_id)
        .fetch_optional(executor)
        .await
        .map(Option::flatten)
}

/// Closes the logins an archived lead was given, its own and those of the
/// parents. Whoever has a patient record or another open request keeps his.
pub(crate) async fn close_for_archive_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    let logins: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT u.id FROM users u
           WHERE u.role = 'patient' AND u.is_active
             AND u.id IN (
                 SELECT portal_user_id FROM leads WHERE id = $1
                 UNION
                 SELECT user_id FROM lead_portal_access
                 WHERE lead_id = $1 AND revoked_at IS NULL
             )
           ORDER BY u.id
           FOR UPDATE"#,
    )
    .bind(lead_id)
    .fetch_all(&mut **tx)
    .await?;
    for user_id in logins {
        if crate::routes::lead_portal_guardians::has_other_active_links(tx, user_id, lead_id)
            .await?
        {
            continue;
        }
        sqlx::query("UPDATE users SET is_active = false, updated_at = now() WHERE id = $1")
            .bind(user_id)
            .execute(&mut **tx)
            .await?;
        sqlx::query(
            r#"INSERT INTO lead_archive_closed_logins (user_id, lead_id) VALUES ($1, $2)
               ON CONFLICT (user_id) DO UPDATE SET lead_id = EXCLUDED.lead_id, closed_at = now()"#,
        )
        .bind(user_id)
        .bind(lead_id)
        .execute(&mut **tx)
        .await?;
        crate::auth::tokens::revoke_all_families_in_tx(tx, user_id, "lead_archived").await?;
        sqlx::query(
            "UPDATE pending_logins SET status = 'rejected', resolved_at = now()
             WHERE user_id = $1 AND status IN ('pending', 'approved')",
        )
        .bind(user_id)
        .execute(&mut **tx)
        .await?;
        audit::write_in_transaction(
            tx,
            &audit::domain_event(
                "close_lead_login_on_archive",
                Some(actor),
                "lead",
                Some(lead_id),
                json!({ "portal_user_id": user_id }),
            ),
        )
        .await?;
    }
    Ok(())
}

/// A lead back in work: its logins open again with their old password, unless
/// somebody else had switched them off.
pub(crate) async fn reopen_after_archive_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    let logins: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT closed.user_id FROM lead_archive_closed_logins closed
           WHERE closed.user_id IN (
                 SELECT portal_user_id FROM leads WHERE id = $1
                 UNION
                 SELECT user_id FROM lead_portal_access
                 WHERE lead_id = $1 AND revoked_at IS NULL
             )"#,
    )
    .bind(lead_id)
    .fetch_all(&mut **tx)
    .await?;
    for user_id in logins {
        reopen_archive_closed_login_in_tx(tx, user_id, lead_id, actor).await?;
    }
    Ok(())
}

async fn reopen_archive_closed_login_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
    lead_id: Uuid,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    let reopened = sqlx::query(
        r#"UPDATE users u SET is_active = true, updated_at = now()
           WHERE u.id = $1 AND u.role = 'patient' AND NOT u.is_active
             AND EXISTS (SELECT 1 FROM lead_archive_closed_logins c WHERE c.user_id = u.id)"#,
    )
    .bind(user_id)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    if reopened == 0 {
        return Ok(());
    }
    audit::write_in_transaction(
        tx,
        &audit::domain_event(
            "reopen_lead_login_after_archive",
            Some(actor),
            "lead",
            Some(lead_id),
            json!({ "portal_user_id": user_id, "password_changed": false }),
        ),
    )
    .await
}

pub(crate) async fn disable_for_lead_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    processed_by: Option<Uuid>,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query("DELETE FROM portal_login_emails WHERE lead_id = $1")
        .bind(lead_id)
        .execute(&mut **tx)
        .await?;
    sqlx::query("DELETE FROM lead_retention_reminder_emails WHERE lead_id = $1")
        .bind(lead_id)
        .execute(&mut **tx)
        .await?;
    crate::routes::lead_portal_intake::purge_portal_intake_in_tx(tx, lead_id).await?;
    crate::routes::lead_portal_guardians::revoke_for_purged_lead_in_tx(tx, lead_id, processed_by)
        .await?;
    let Some(user_id) = portal_user_of_lead(&mut **tx, lead_id).await? else {
        return Ok(None);
    };
    let keeps_access =
        crate::routes::lead_portal_guardians::has_other_active_links(tx, user_id, lead_id).await?;
    sqlx::query("UPDATE leads SET portal_user_id = NULL WHERE id = $1")
        .bind(lead_id)
        .execute(&mut **tx)
        .await?;
    if keeps_access {
        return Ok(None);
    }
    anonymize_and_disable_in_tx(tx, user_id, lead_id, processed_by).await?;
    Ok(Some(user_id))
}

pub(crate) async fn anonymize_and_disable_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
    lead_id: Uuid,
    processed_by: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let unusable_hash =
        password::hash_password_async(password_policy::generate_one_time_password())
            .await
            .map_err(|error| sqlx::Error::Protocol(format!("hash portal password: {error}")))?;
    sqlx::query(
        r#"UPDATE users
           SET email = 'deleted-lead-' || id::text || '@invalid',
               name = 'Deleted lead',
               phone = NULL,
               password_hash = $2,
               password_history = '[]'::jsonb,
               mfa_backup_codes = NULL,
               is_active = false,
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(user_id)
    .bind(&unusable_hash)
    .execute(&mut **tx)
    .await?;
    crate::auth::tokens::revoke_all_families_in_tx(tx, user_id, "lead_purged").await?;
    sqlx::query(
        "UPDATE pending_logins SET status = 'rejected', resolved_at = now()
         WHERE user_id = $1 AND status IN ('pending', 'approved')",
    )
    .bind(user_id)
    .execute(&mut **tx)
    .await?;
    audit::write_in_transaction(
        tx,
        &audit::domain_event(
            "disable_lead_portal_account",
            processed_by,
            "user",
            Some(user_id),
            json!({
                "source_lead_id": lead_id,
                "reason": "lead_purged",
                "gdpr_article": "5(1)(e)",
            }),
        ),
    )
    .await?;
    Ok(())
}

pub async fn link_to_patient_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    patient_id: Uuid,
    assigned_by: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"INSERT INTO patient_assignments (patient_id, user_id, assigned_by)
           SELECT $2, l.portal_user_id, $3
           FROM leads l
           JOIN users u ON u.id = l.portal_user_id AND u.role = 'patient' AND u.is_active
           WHERE l.id = $1 AND NOT {OWN_LOGIN_CLOSED_SQL}
           ON CONFLICT (patient_id, user_id)
           DO UPDATE SET revoked_at = NULL, source = 'manual'
           WHERE patient_assignments.manually_revoked_at IS NULL"#,
    )))
    .bind(lead_id)
    .bind(patient_id)
    .bind(assigned_by)
    .execute(&mut **tx)
    .await?;
    let guardian_ids: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"INSERT INTO patient_assignments (patient_id, user_id, assigned_by, source)
           SELECT DISTINCT $2, a.user_id, $3, 'lead_guardian'
           FROM leads l
           JOIN lead_portal_access a ON a.lead_id = l.id
           JOIN users u ON u.id = a.user_id AND u.role = 'patient' AND u.is_active
           WHERE l.id = $1 AND {OWN_LOGIN_CLOSED_SQL}
             AND a.kind = 'guardian' AND a.revoked_at IS NULL
           ON CONFLICT (patient_id, user_id)
           DO UPDATE SET revoked_at = NULL, source = 'lead_guardian'
           WHERE patient_assignments.manually_revoked_at IS NULL
           RETURNING user_id"#,
    )))
    .bind(lead_id)
    .bind(patient_id)
    .bind(assigned_by)
    .fetch_all(&mut **tx)
    .await?;
    for guardian_id in guardian_ids {
        let own_patients: Vec<Uuid> = sqlx::query_scalar(
            "SELECT patient_id FROM patient_assignments WHERE user_id=$1 AND revoked_at IS NULL AND source <> 'lead_guardian'",
        ).bind(guardian_id).fetch_all(&mut **tx).await?;
        if let [own_patient] = own_patients.as_slice() {
            link_guardian_relationships_in_tx(tx, guardian_id, *own_patient, assigned_by).await?;
        }
        audit::write_in_transaction(
            tx,
            &audit::domain_event(
                "link_lead_guardian_to_patient",
                Some(assigned_by),
                "patient",
                Some(patient_id),
                json!({ "reason": "guardian_of_converted_minor", "lead_id": lead_id, "user_id": guardian_id }),
            ),
        )
        .await?;
    }
    link_source_person_in_tx(tx, lead_id, patient_id, assigned_by).await?;
    if let Some(user_id) =
        sqlx::query_scalar::<_, Option<Uuid>>("SELECT portal_user_id FROM leads WHERE id=$1")
            .bind(lead_id)
            .fetch_one(&mut **tx)
            .await?
    {
        link_guardian_relationships_in_tx(tx, user_id, patient_id, assigned_by).await?;
    }
    link_parent_relations_by_email_in_tx(tx, patient_id, assigned_by).await?;
    sqlx::query(
        "UPDATE consent_records SET patient_id = $2 WHERE lead_id = $1 AND patient_id IS NULL",
    )
    .bind(lead_id)
    .bind(patient_id)
    .execute(&mut **tx)
    .await?;
    share_released_documents_in_tx(tx, patient_id, assigned_by).await?;
    Ok(())
}

pub async fn link_source_person_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    patient_id: Uuid,
    actor: Uuid,
) -> Result<bool, sqlx::Error> {
    let Some(source) = sqlx::query(
        "SELECT source_relation_id, source_contact_lead_id, source_contact_id FROM leads WHERE id = $1",
    )
    .bind(lead_id)
    .fetch_optional(&mut **tx)
    .await?
    else {
        return Ok(false);
    };
    let relation_id: Option<Uuid> = source.try_get("source_relation_id")?;
    let contact_lead_id: Option<Uuid> = source.try_get("source_contact_lead_id")?;
    let contact_id: Option<Uuid> = source.try_get("source_contact_id")?;
    let mut linked = false;

    if let Some(relation_id) = relation_id {
        let relation: Option<(Uuid, Option<Uuid>)> = sqlx::query_as(
            r#"UPDATE patient_relations
               SET related_patient_id = $2
               WHERE id = $1 AND patient_id <> $2 AND related_patient_id IS NULL
               RETURNING patient_id, source_contact_id"#,
        )
        .bind(relation_id)
        .bind(patient_id)
        .fetch_optional(&mut **tx)
        .await?;
        if let Some((child, source_contact_id)) = relation {
            if let Some(source_contact_id) = source_contact_id {
                mark_contact_linked_in_tx(tx, None, Some(child), source_contact_id, patient_id)
                    .await?;
            }
            audit::write_in_transaction(
                tx,
                &audit::domain_event(
                    "link_source_relation_to_patient",
                    Some(actor),
                    "patient",
                    Some(child),
                    json!({
                        "relation_id": relation_id,
                        "related_patient_id": patient_id,
                        "lead_id": lead_id,
                    }),
                ),
            )
            .await?;
            add_reverse_relation_in_tx(tx, relation_id, Some(lead_id), actor).await?;
            linked = true;
        }
    }

    if let (Some(contact_lead_id), Some(contact_id)) = (contact_lead_id, contact_id) {
        let marked =
            mark_contact_linked_in_tx(tx, Some(contact_lead_id), None, contact_id, patient_id)
                .await?;
        let relations: Vec<Uuid> = sqlx::query_scalar(
            r#"UPDATE patient_relations r
               SET related_patient_id = $3
               FROM leads l
               WHERE l.id = $1 AND r.patient_id = l.converted_patient_id
                 AND r.source_contact_id = $2 AND r.patient_id <> $3
                 AND (r.related_patient_id IS NULL OR r.related_patient_id = $3)
               RETURNING r.id"#,
        )
        .bind(contact_lead_id)
        .bind(contact_id)
        .bind(patient_id)
        .fetch_all(&mut **tx)
        .await?;
        if marked || !relations.is_empty() {
            audit::write_in_transaction(
                tx,
                &audit::domain_event(
                    "link_source_contact_to_patient",
                    Some(actor),
                    "lead",
                    Some(contact_lead_id),
                    json!({
                        "contact_id": contact_id,
                        "related_patient_id": patient_id,
                        "relation_ids": relations,
                        "lead_id": lead_id,
                    }),
                ),
            )
            .await?;
            for relation_id in &relations {
                add_reverse_relation_in_tx(tx, *relation_id, Some(lead_id), actor).await?;
            }
            linked = true;
        }
    }
    Ok(linked)
}

pub(crate) async fn add_reverse_relation_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    relation_id: Uuid,
    lead_id: Option<Uuid>,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    let reverse: Option<(Uuid, Uuid, Uuid, String)> = sqlx::query_as(
        r#"INSERT INTO patient_relations (patient_id, related_patient_id, related_name, relation_type)
           SELECT r.related_patient_id, r.patient_id,
                  COALESCE(NULLIF(btrim(concat_ws(' ', NULLIF(btrim(other.first_name), ''),
                                                   NULLIF(btrim(other.last_name), ''))), ''),
                           other.patient_id),
                  reverse.relation_type
           FROM patient_relations r
           JOIN patients other ON other.id = r.patient_id
           CROSS JOIN LATERAL (
               SELECT CASE
                   WHEN r.relation_type IN ('parent', 'mother', 'father') THEN 'child'
                   WHEN r.relation_type = 'guardian' THEN 'ward'
                   WHEN r.relation_type IN ('spouse', 'sibling') THEN r.relation_type
               END AS relation_type
           ) reverse
           WHERE r.id = $1
             AND r.related_patient_id IS NOT NULL
             AND r.related_patient_id <> r.patient_id
             AND reverse.relation_type IS NOT NULL
             AND NOT EXISTS (
                 SELECT 1 FROM patient_relations existing
                 WHERE existing.patient_id = r.related_patient_id
                   AND existing.related_patient_id = r.patient_id
             )
           RETURNING id, patient_id, related_patient_id, relation_type"#,
    )
    .bind(relation_id)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some((reverse_id, parent, child, relation_type)) = reverse {
        audit::write_in_transaction(
            tx,
            &audit::domain_event(
                "add_reverse_relation_from_source_person",
                Some(actor),
                "patient",
                Some(parent),
                json!({
                    "relation_id": reverse_id,
                    "reverse_of_relation_id": relation_id,
                    "related_patient_id": child,
                    "relation_type": relation_type,
                    "lead_id": lead_id,
                }),
            ),
        )
        .await?;
    }
    Ok(())
}

async fn mark_contact_linked_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Option<Uuid>,
    child: Option<Uuid>,
    contact_id: Uuid,
    patient_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let changed = sqlx::query(
        r#"UPDATE leads l
           SET trusted_contacts = (
               SELECT jsonb_agg(
                   CASE WHEN c ->> 'id' = $3::text
                             AND NULLIF(btrim(COALESCE(c ->> 'related_patient_id', '')), '') IS NULL
                        THEN c || jsonb_build_object('related_patient_id', $4::uuid)
                        ELSE c END
                   ORDER BY n)
               FROM jsonb_array_elements(l.trusted_contacts) WITH ORDINALITY AS entries(c, n)
           )
           WHERE ($1::uuid IS NULL OR l.id = $1)
             AND ($2::uuid IS NULL OR l.converted_patient_id = $2)
             AND ($1::uuid IS NOT NULL OR $2::uuid IS NOT NULL)
             AND l.converted_patient_id IS DISTINCT FROM $4
             AND jsonb_typeof(l.trusted_contacts) = 'array'
             AND EXISTS (
                 SELECT 1 FROM jsonb_array_elements(l.trusted_contacts) c
                 WHERE c ->> 'id' = $3::text
                   AND NULLIF(btrim(COALESCE(c ->> 'related_patient_id', '')), '') IS NULL
             )"#,
    )
    .bind(lead_id)
    .bind(child)
    .bind(contact_id)
    .bind(patient_id)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    Ok(changed > 0)
}

const SHARED_WITHOUT_RELEASE: [&str; 5] = [
    "framework_contract",
    "single_order",
    "order_cost_estimate",
    "cost_estimate",
    "privacy_information",
];

pub(crate) async fn share_released_documents_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
    shared_by: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let shares: Vec<Uuid> = sqlx::query_scalar(
        r#"INSERT INTO document_shares (
               document_id, shared_with_user_id, shared_by, channel, requires_confirmation
           )
           SELECT d.id, u.id, $2, 'patient_portal', false
           FROM documents d
           JOIN patients p ON p.id = d.patient_id
           JOIN patient_assignments pa ON pa.patient_id = d.patient_id AND pa.revoked_at IS NULL
           JOIN users u ON u.id = pa.user_id AND u.role = 'patient' AND u.is_active
           WHERE d.patient_id = $1
             AND d.visibility = 'patient_visible'
             AND d.status = 'active'
             AND d.file_deleted_at IS NULL
             AND NOT (
                 pa.source = 'lead_guardian'
                 AND p.birth_date IS NOT NULL
                 AND p.birth_date <= ($4::date - INTERVAL '18 years')::date
             )
             AND NOT EXISTS (SELECT 1 FROM documents n WHERE n.replaces_document_id = d.id)
             AND NOT EXISTS (
                 SELECT 1 FROM document_shares existing
                 WHERE existing.document_id = d.id
                   AND existing.shared_with_user_id = u.id
             )
             AND (
                 EXISTS (
                     SELECT 1 FROM document_shares released
                     WHERE released.document_id = d.id
                       AND released.channel = 'patient_portal'
                       AND (
                           released.revoked_at IS NULL
                           OR EXISTS (
                               SELECT 1 FROM patient_assignments ended
                               WHERE ended.patient_id = d.patient_id
                                 AND ended.user_id = released.shared_with_user_id
                                 AND ended.source = 'lead_guardian'
                                 AND ended.revoked_reason = 'patient_came_of_age'
                                 AND released.revoked_at = ended.revoked_at
                           )
                       )
                 )
                 OR (
                     (d.signed_at IS NOT NULL
                      OR COALESCE(NULLIF(btrim(d.generated_template_id), ''), d.art) = ANY($3))
                     AND NOT EXISTS (
                         SELECT 1 FROM document_shares withdrawn
                         WHERE withdrawn.document_id = d.id
                           AND withdrawn.channel = 'patient_portal'
                     )
                 )
             )
           RETURNING id"#,
    )
    .bind(patient_id)
    .bind(shared_by)
    .bind(&SHARED_WITHOUT_RELEASE[..])
    .bind(crate::app_time::today())
    .fetch_all(&mut **tx)
    .await?;
    if !shares.is_empty() {
        audit::write_in_transaction(
            tx,
            &audit::domain_event(
                "share_released_documents_with_portal_logins",
                Some(shared_by),
                "patient",
                Some(patient_id),
                json!({ "share_ids": shares }),
            ),
        )
        .await?;
    }
    Ok(shares)
}

pub(crate) async fn sync_guardian_names_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    renames: &[(Uuid, String, String)],
) -> Result<Vec<Uuid>, sqlx::Error> {
    let mut renamed = Vec::new();
    for (contact_id, before, after) in renames {
        let before = crate::services::person_fields::one_line(before);
        let after = crate::services::person_fields::one_line(after);
        if after.is_empty() || before == after {
            continue;
        }
        let users: Vec<Uuid> = sqlx::query_scalar(
            r#"UPDATE users u
               SET name = $4, updated_at = now()
               FROM lead_portal_access a
               WHERE a.lead_id = $1
                 AND a.trusted_contact_id = $2
                 AND a.kind = 'guardian'
                 AND u.id = a.user_id
                 AND u.role = 'patient'
                 AND lower(regexp_replace(btrim(u.name), '\s+', ' ', 'g')) = lower($3)
               RETURNING u.id"#,
        )
        .bind(lead_id)
        .bind(contact_id)
        .bind(&before)
        .bind(&after)
        .fetch_all(&mut **tx)
        .await?;
        renamed.extend(users);
    }
    renamed.sort_unstable();
    renamed.dedup();
    Ok(renamed)
}

pub(crate) async fn link_own_login_of_age_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    patient_id: Uuid,
    assigned_by: Uuid,
) -> Result<bool, sqlx::Error> {
    let linked: Option<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"INSERT INTO patient_assignments (patient_id, user_id, assigned_by)
           SELECT $2, l.portal_user_id, $3
           FROM leads l
           JOIN users u ON u.id = l.portal_user_id AND u.role = 'patient' AND u.is_active
           WHERE l.id = $1 AND l.converted_patient_id = $2 AND NOT {OWN_LOGIN_CLOSED_SQL}
             AND NOT EXISTS (
                 SELECT 1 FROM lead_portal_access a
                 WHERE a.user_id = u.id AND a.kind = 'guardian'
             )
           ON CONFLICT (patient_id, user_id)
           DO UPDATE SET revoked_at = NULL, revoked_by = NULL, manually_revoked_at = NULL,
                         revoked_reason = NULL, source = 'manual'
           WHERE patient_assignments.revoked_at IS NOT NULL
              OR patient_assignments.source = 'lead_guardian'
           RETURNING user_id"#,
    )))
    .bind(lead_id)
    .bind(patient_id)
    .bind(assigned_by)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(user_id) = linked else {
        return Ok(false);
    };
    sqlx::query(
        "UPDATE consent_records SET patient_id = $2 WHERE lead_id = $1 AND patient_id IS NULL",
    )
    .bind(lead_id)
    .bind(patient_id)
    .execute(&mut **tx)
    .await?;
    audit::write_in_transaction(
        tx,
        &audit::domain_event(
            "link_request_login_to_patient",
            Some(assigned_by),
            "patient",
            Some(patient_id),
            json!({ "portal_user_id": user_id, "lead_id": lead_id, "reason": "patient_of_age" }),
        ),
    )
    .await?;
    share_released_documents_in_tx(tx, patient_id, assigned_by).await?;
    Ok(true)
}

pub(crate) async fn link_parent_relations_by_email_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    parent_patient: Uuid,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    let Some(parent) = sqlx::query(
        r#"SELECT lower(btrim(email)) AS email, birth_date,
                  concat_ws(' ', NULLIF(btrim(first_name), ''), NULLIF(btrim(last_name), '')) AS name
           FROM patients
           WHERE id = $1 AND lifecycle_status <> 'deleted'
             AND legal_status->>'anonymized_at' IS NULL
             AND NULLIF(btrim(email), '') IS NOT NULL"#,
    )
    .bind(parent_patient)
    .fetch_optional(&mut **tx)
    .await?
    else {
        return Ok(());
    };
    let email: String = parent.try_get("email")?;
    let name: String = parent.try_get("name")?;
    let birth_date: Option<chrono::NaiveDate> = parent.try_get("birth_date")?;
    if super::leads::is_minor_on(birth_date, crate::app_time::today()) {
        return Ok(());
    }
    let relations = sqlx::query(
        r#"SELECT r.id, r.patient_id, r.related_name,
                  (SELECT array_agg(DISTINCT btrim(c ->> 'birth_date'))
                   FROM leads l
                   CROSS JOIN LATERAL jsonb_array_elements(
                       CASE WHEN jsonb_typeof(l.trusted_contacts) = 'array'
                            THEN l.trusted_contacts ELSE '[]'::jsonb END) c
                   WHERE l.converted_patient_id = r.patient_id
                     AND lower(btrim(c ->> 'email')) = $2
                     AND NULLIF(btrim(c ->> 'birth_date'), '') IS NOT NULL) AS known_birth_dates
           FROM patient_relations r
           JOIN patients child ON child.id = r.patient_id
           WHERE r.related_patient_id IS NULL
             AND r.patient_id <> $1
             AND r.relation_type IN ('parent', 'mother', 'father', 'guardian')
             AND lower(btrim(r.email)) = $2
             AND child.lifecycle_status <> 'deleted'
           ORDER BY r.created_at, r.id"#,
    )
    .bind(parent_patient)
    .bind(&email)
    .fetch_all(&mut **tx)
    .await?;
    for relation in relations {
        let related_name: String = relation.try_get("related_name")?;
        if !super::lead_portal_guardians::compatible_person_name(&related_name, &name) {
            continue;
        }
        let known: Vec<String> = relation
            .try_get::<Option<Vec<String>>, _>("known_birth_dates")?
            .unwrap_or_default();
        if birth_date.is_some_and(|date| {
            known
                .iter()
                .any(|known| known != &date.format("%Y-%m-%d").to_string())
        }) {
            continue;
        }
        let relation_id: Uuid = relation.try_get("id")?;
        let child: Uuid = relation.try_get("patient_id")?;
        sqlx::query(
            "UPDATE patient_relations SET related_patient_id = $2 WHERE id = $1 AND related_patient_id IS NULL",
        )
        .bind(relation_id)
        .bind(parent_patient)
        .execute(&mut **tx)
        .await?;
        sqlx::query(
            r#"UPDATE leads l
               SET trusted_contacts = (
                   SELECT jsonb_agg(
                       CASE WHEN lower(btrim(c ->> 'email')) = $2
                                 AND NULLIF(btrim(COALESCE(c ->> 'related_patient_id', '')), '') IS NULL
                                 AND btrim(c ->> 'name') = btrim($4)
                            THEN c || jsonb_build_object('related_patient_id', $3::uuid)
                            ELSE c END
                       ORDER BY n)
                   FROM jsonb_array_elements(l.trusted_contacts) WITH ORDINALITY AS entries(c, n)
               )
               WHERE l.converted_patient_id = $1
                 AND jsonb_typeof(l.trusted_contacts) = 'array'
                 AND EXISTS (
                     SELECT 1 FROM jsonb_array_elements(l.trusted_contacts) c
                     WHERE lower(btrim(c ->> 'email')) = $2
                       AND NULLIF(btrim(COALESCE(c ->> 'related_patient_id', '')), '') IS NULL
                       AND btrim(c ->> 'name') = btrim($4)
                 )"#,
        )
        .bind(child)
        .bind(&email)
        .bind(parent_patient)
        .bind(&related_name)
        .execute(&mut **tx)
        .await?;
        audit::write_in_transaction(
            tx,
            &audit::domain_event(
                "link_parent_relation_by_email",
                Some(actor),
                "patient",
                Some(child),
                json!({
                    "relation_id": relation_id,
                    "related_patient_id": parent_patient,
                }),
            ),
        )
        .await?;
    }
    Ok(())
}

pub(crate) async fn link_guardian_relationships_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
    own_patient: Uuid,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT l.id, l.converted_patient_id, a.trusted_contact_id, c AS contact, u.name AS account_name
           FROM lead_portal_access a JOIN leads l ON l.id=a.lead_id
           JOIN users u ON u.id=a.user_id AND u.role='patient' AND u.is_active
           CROSS JOIN LATERAL jsonb_array_elements(l.trusted_contacts) c
           WHERE a.user_id=$1 AND a.kind='guardian' AND a.revoked_at IS NULL
             AND l.qualification_status <> 'deleted' AND c->>'id'=a.trusted_contact_id::text
             AND (c->>'related_patient_id' IS NULL OR c->>'related_patient_id'=$2::text)"#,
    )
    .bind(user_id)
    .bind(own_patient)
    .fetch_all(&mut **tx)
    .await?;
    for row in rows {
        let lead_id: Uuid = row.try_get("id")?;
        let contact_id: Uuid = row.try_get("trusted_contact_id")?;
        let contact: Value = row.try_get("contact")?;
        let name = contact
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !super::lead_portal_guardians::compatible_person_name(
            name,
            &row.try_get::<String, _>("account_name")?,
        ) {
            continue;
        }
        sqlx::query(
            r#"UPDATE leads SET trusted_contacts=(SELECT jsonb_agg(
               CASE WHEN c->>'id'=$2::text THEN c || jsonb_build_object('related_patient_id',$3::uuid) ELSE c END ORDER BY n)
               FROM jsonb_array_elements(trusted_contacts) WITH ORDINALITY AS entries(c,n)) WHERE id=$1"#,
        ).bind(lead_id).bind(contact_id).bind(own_patient).execute(&mut **tx).await?;
        if let Some(child) = row.try_get::<Option<Uuid>, _>("converted_patient_id")?
            && child != own_patient
        {
            let relation = super::leads::normalized_patient_relation_type(
                contact.get("relation").and_then(Value::as_str),
            );
            sqlx::query(
                "UPDATE patient_relations SET related_patient_id=$2, relation_type=$4 WHERE patient_id=$1 AND (related_patient_id IS NULL OR related_patient_id=$2) AND related_name=$3 AND (relation_type=$4 OR (relation_type='parent' AND $4 IN ('mother','father')))",
            ).bind(child).bind(own_patient).bind(name).bind(relation).execute(&mut **tx).await?;
            sqlx::query(
                r#"INSERT INTO patient_relations(patient_id,related_patient_id,related_name,relation_type,phone,email)
                   SELECT $1,$2,$3,$4,$5,$6 WHERE NOT EXISTS(SELECT 1 FROM patient_relations WHERE patient_id=$1 AND related_patient_id=$2 AND relation_type=$4)"#,
            ).bind(child).bind(own_patient).bind(name).bind(relation)
                .bind(contact.get("phone").and_then(Value::as_str))
                .bind(contact.get("email").and_then(Value::as_str)).execute(&mut **tx).await?;
        }
        audit::write_in_transaction(
            tx,
            &audit::domain_event(
                "link_guardian_own_patient",
                Some(actor),
                "lead",
                Some(lead_id),
                json!({"user_id":user_id,"contact_id":contact_id,"related_patient_id":own_patient}),
            ),
        )
        .await?;
    }
    Ok(())
}

fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (
        status,
        Json(json!({
            "error": status.canonical_reason().unwrap_or("error"),
            "message": message,
        })),
    )
        .into_response()
}

pub(crate) fn minor_own_login_closed() -> axum::response::Response {
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": "minor_own_login_closed",
            "code": "minor_own_login_closed",
            "message": "A minor's request must be completed by a parent or legal representative",
        })),
    )
        .into_response()
}

fn internal(error: sqlx::Error, lead_id: Uuid, what: &str) -> axum::response::Response {
    tracing::error!(%error, %lead_id, what, "lead portal account");
    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
}

async fn get_lead_portal_account(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::LeadsView) {
        return response;
    }
    let row = match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT l.id, u.id AS user_id, u.email, u.is_active, u.password_reset_required,
                  u.created_at,
                  (SELECT max(tf.created_at) FROM token_families tf WHERE tf.user_id = u.id)
                      AS last_login_at,
                  {OWN_LOGIN_CLOSED_SQL} AS own_login_closed
           FROM leads l
           LEFT JOIN users u ON u.id = l.portal_user_id
           WHERE l.id = $1"#
    )))
    .bind(lead_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(error) => return internal(error, lead_id, "load"),
    };
    let account = row
        .try_get::<Option<Uuid>, _>("user_id")
        .ok()
        .flatten()
        .map(|user_id| {
            json!({
                "user_id": user_id,
                "email": row.try_get::<String, _>("email").ok(),
                "is_active": row.try_get::<bool, _>("is_active").unwrap_or(false),
                "password_change_pending": row
                    .try_get::<bool, _>("password_reset_required")
                    .unwrap_or(false),
                "created_at": row
                    .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                    .ok(),
                "last_login_at": row
                    .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("last_login_at")
                    .ok()
                    .flatten(),
                "own_login_closed": row.try_get::<bool, _>("own_login_closed").unwrap_or(false),
            })
        });
    Json(json!({
        "account": account,
        "can_issue_password": may_issue_portal_password(auth.role),
    }))
    .into_response()
}

async fn issue_lead_portal_access(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
) -> axum::response::Response {
    if !may_issue_portal_password(auth.role) {
        return err(
            StatusCode::FORBIDDEN,
            "Only the CEO or a patient manager can issue patient access",
        );
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return internal(error, lead_id, "begin"),
    };
    let lead = match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT l.email, l.first_name, l.last_name, l.qualification_status,
                  l.converted_patient_id, l.portal_user_id, l.date_of_birth,
                  u.is_active AS portal_active,
                  {OWN_LOGIN_CLOSED_SQL} AS own_login_closed
           FROM leads l
           LEFT JOIN users u ON u.id = l.portal_user_id
           WHERE l.id = $1
           FOR UPDATE OF l"#
    )))
    .bind(lead_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(error) => return internal(error, lead_id, "load"),
    };
    if lead
        .try_get::<String, _>("qualification_status")
        .is_ok_and(|status| status == "deleted")
    {
        return err(StatusCode::CONFLICT, "A deleted lead has no patient access");
    }
    if lead
        .try_get::<Option<Uuid>, _>("portal_user_id")
        .is_ok_and(|user| user.is_none())
        && lead
            .try_get::<String, _>("qualification_status")
            .is_ok_and(|status| status == "archived")
    {
        return err(
            StatusCode::CONFLICT,
            "An archived lead gets no patient access",
        );
    }

    let portal_user: Option<Uuid> = lead.try_get("portal_user_id").ok().flatten();
    let converted_patient: Option<Uuid> = lead.try_get("converted_patient_id").ok().flatten();
    if let Some(user_id) = portal_user {
        if let Err(response) =
            require_credential_management_scope(&state, &auth, user_id, converted_patient).await
        {
            return response;
        }
    } else if let Some(patient_id) = converted_patient {
        match crate::routes::patients::has_patient_edit_access(&state, &auth, patient_id).await {
            Ok(true) => {}
            Ok(false) => {
                return err(StatusCode::FORBIDDEN, "Insufficient permissions");
            }
            Err(response) => return response,
        }
    }
    if let Some(user_id) = portal_user {
        if lead.try_get::<bool, _>("own_login_closed").unwrap_or(false) {
            return minor_own_login_closed();
        }
        if !lead
            .try_get::<Option<bool>, _>("portal_active")
            .ok()
            .flatten()
            .unwrap_or(false)
        {
            return err(StatusCode::CONFLICT, "The patient account is deactivated");
        }
        if let Some(patient_id) = lead
            .try_get::<Option<Uuid>, _>("converted_patient_id")
            .ok()
            .flatten()
            && let Err(error) =
                link_own_login_of_age_in_tx(&mut tx, lead_id, patient_id, auth.user_id).await
        {
            return internal(error, lead_id, "link own login to patient");
        }
        if let Err(error) = tx.commit().await {
            return internal(error, lead_id, "commit lookup");
        }
        let one_time_password = password_policy::generate_one_time_password();
        let mut reset_tx = match state.db.begin().await {
            Ok(tx) => tx,
            Err(error) => return internal(error, lead_id, "begin password reset"),
        };
        if let Err(error) = sqlx::query(
            "UPDATE pending_logins SET status = 'rejected', resolved_at = now()
             WHERE user_id = $1 AND status IN ('pending', 'approved')",
        )
        .bind(user_id)
        .execute(&mut *reset_tx)
        .await
        {
            return internal(error, lead_id, "reject open sign-ins");
        }
        let audit_event = audit::domain_event(
            "reset_lead_portal_password",
            Some(auth.user_id),
            "lead",
            Some(lead_id),
            json!({ "portal_user_id": user_id, "sessions_revoked": true }),
        );
        if let Err(error) = audit::write_in_transaction(&mut reset_tx, &audit_event).await {
            return internal(error, lead_id, "audit password reset");
        }
        match password_policy::replace_password_in_tx(
            &mut reset_tx,
            user_id,
            &one_time_password,
            false,
        )
        .await
        {
            Ok(()) => {}
            Err(password_policy::PasswordChangeError::Rejected(message)) => {
                return err(StatusCode::UNPROCESSABLE_ENTITY, message);
            }
            Err(password_policy::PasswordChangeError::NotFound) => {
                return err(StatusCode::NOT_FOUND, "Patient account not found");
            }
            Err(password_policy::PasswordChangeError::Internal) => {
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
        if let Err(error) =
            crate::auth::tokens::revoke_all_families_in_tx(&mut reset_tx, user_id, "password_reset")
                .await
        {
            return internal(error, lead_id, "revoke sessions");
        }
        if let Err(error) = reset_tx.commit().await {
            return internal(error, lead_id, "commit password reset");
        }
        let email: Option<String> = sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten();
        return with_no_store(
            Json(json!({
                "user_id": user_id,
                "email": email,
                "created": false,
                "one_time_password": one_time_password,
            }))
            .into_response(),
        );
    }

    if crate::routes::leads::is_minor_on(
        lead.try_get::<Option<chrono::NaiveDate>, _>("date_of_birth")
            .ok()
            .flatten(),
        crate::app_time::today(),
    ) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A minor gets no own login; the parents use their account",
        );
    }
    let Some(email) = normalize_portal_email(
        lead.try_get::<Option<String>, _>("email")
            .ok()
            .flatten()
            .as_deref(),
    ) else {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The lead needs a valid email before patient access can be issued",
        );
    };
    let name = format!(
        "{} {}",
        lead.try_get::<String, _>("first_name").unwrap_or_default(),
        lead.try_get::<String, _>("last_name").unwrap_or_default()
    )
    .trim()
    .to_string();
    let account = match create_for_lead_in_tx(&mut tx, lead_id, &email, &name, auth.user_id).await {
        Ok(account) => account,
        Err(error) if is_unique_violation(&error) => {
            return match email_owner(&state.db, &email, None).await {
                Ok(Some(owner)) => email_taken_response_for_caller(&state, &auth, owner).await,
                _ => err(StatusCode::CONFLICT, "Email already belongs to an account"),
            };
        }
        Err(error) => return internal(error, lead_id, "create"),
    };
    if let Some(patient_id) = lead
        .try_get::<Option<Uuid>, _>("converted_patient_id")
        .ok()
        .flatten()
        && let Err(error) = link_to_patient_in_tx(&mut tx, lead_id, patient_id, auth.user_id).await
    {
        return internal(error, lead_id, "link converted patient");
    }
    if let Err(error) = tx.commit().await {
        return internal(error, lead_id, "commit create");
    }
    with_no_store(
        (
            StatusCode::CREATED,
            Json(new_account_payload(&account, auth.role)),
        )
            .into_response(),
    )
}

pub(crate) fn is_unique_violation(error: &sqlx::Error) -> bool {
    matches!(error, sqlx::Error::Database(db) if db.code().as_deref() == Some("23505"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ceo_and_patient_managers_get_the_password() {
        assert!(may_issue_portal_password(Role::Ceo));
        assert!(may_issue_portal_password(Role::PatientManager));
        for role in [
            Role::CeoAssistant,
            Role::Sales,
            Role::Billing,
            Role::Concierge,
            Role::Interpreter,
            Role::TeamleadInterpreter,
            Role::ItAdmin,
            Role::Patient,
        ] {
            assert!(!may_issue_portal_password(role), "{role:?}");
        }
    }

    #[test]
    fn portal_email_is_normalised_and_validated() {
        assert_eq!(
            normalize_portal_email(Some("  Anna.Muster@Example.DE ")).as_deref(),
            Some("anna.muster@example.de")
        );
        for invalid in [
            "",
            "anna",
            "anna@",
            "@example.de",
            "anna@example",
            "a b@example.de",
            "anna@.de",
        ] {
            assert_eq!(normalize_portal_email(Some(invalid)), None, "{invalid}");
        }
        assert_eq!(normalize_portal_email(None), None);
    }

    #[test]
    fn sales_gets_the_account_without_the_password() {
        let account = NewPortalAccount {
            user_id: Uuid::nil(),
            email: "anna@example.de".into(),
            one_time_password: Some("secret".into()),
            reused: false,
        };
        assert!(new_account_payload(&account, Role::Sales)["one_time_password"].is_null());
        assert_eq!(
            new_account_payload(&account, Role::PatientManager)["one_time_password"],
            "secret"
        );
    }
}
