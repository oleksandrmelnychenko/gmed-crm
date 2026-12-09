//! Parents' and legal guardians' access to a minor's lead (owner decision
//! 2026-10-03: a minor gets no own login, the parents fill in the request).
//!
//! The CEO or a patient manager issues the access from the lead's access row
//! for a trusted contact with the relation parent / guardian and an e-mail
//! address. The login is a `patient` account linked through
//! `lead_portal_access` (kind `guardian`); the lead's own login stays in
//! `leads.portal_user_id`.
//!
//! E-mail addresses are unique across accounts. The only reuse allowed is an
//! existing `patient` account of the same person (same address and name), so
//! a parent with two children has one login that sees both requests; any
//! other owner of the address gives 409 `portal_email_taken`. A login is
//! never disabled while it still has another active link (another request, a
//! patient record or its own lead).

use axum::{
    Json, Router,
    extract::{Extension, Path, State, rejection::JsonRejection},
    http::StatusCode,
    response::IntoResponse,
    routing::post,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use super::lead_portal_intake::{OWN_LOGIN_CLOSED_SQL, PORTAL_LEAD_SQL};
use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::auth::{password, password_policy};
use crate::routes::lead_portal_account::{
    anonymize_and_disable_in_tx, email_owner, email_taken_response_for_caller, is_unique_violation,
    may_issue_portal_password, normalize_portal_email, require_credential_management_scope,
    with_no_store,
};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/leads/{lead_id}/portal-guardians",
            post(issue_guardian_access),
        )
        .route(
            "/leads/{lead_id}/portal-guardians/{access_id}/password",
            post(reset_guardian_password),
        )
        .route(
            "/leads/{lead_id}/portal-guardians/{access_id}/revoke",
            post(revoke_guardian_access),
        )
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

fn coded(status: StatusCode, code: &str, message: &str) -> axum::response::Response {
    (
        status,
        Json(json!({
            "error": status.canonical_reason().unwrap_or("error"),
            "code": code,
            "message": message,
        })),
    )
        .into_response()
}

fn internal(error: impl std::fmt::Display, what: &str) -> axum::response::Response {
    tracing::error!(%error, what, "lead guardian access");
    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
}

/// Refusal of an access for a parent who does not represent the child.
pub(crate) const GUARDIAN_NOT_REPRESENTING: &str = "guardian_not_representing";

/// Whether the trusted contact `contact_id` represents the minor of
/// `representation` (has a place in the form: both parents under joint
/// custody, the one parent under sole custody, the Vormund under a
/// guardianship). An adult's lead is not judged here.
pub(crate) fn represents_child(
    representation: &crate::routes::lead_representatives::Representation,
    contact_id: Uuid,
) -> bool {
    !representation.minor
        || representation
            .find(contact_id)
            .is_some_and(|person| person.slot.is_some())
}

/// Names compared for "the same person": case and spacing do not matter.
pub(crate) fn same_person_name(left: &str, right: &str) -> bool {
    let normalize = |value: &str| {
        value
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    let left = normalize(left);
    !left.is_empty() && left == normalize(right)
}

/// A parent's login and the request's contact name the same person, a
/// middle name or patronymic on one side only (staff report 2026-10-19: the
/// login "Ioann Testov", the contact "Ioann Mikolajovich Testov"): every word
/// of the shorter name is in the longer one and the shorter has at least a
/// first and a last name. Case and spacing do not matter.
pub(crate) fn compatible_person_name(left: &str, right: &str) -> bool {
    if same_person_name(left, right) {
        return true;
    }
    let words = |value: &str| {
        value
            .split_whitespace()
            .map(str::to_lowercase)
            .collect::<Vec<_>>()
    };
    let (left, right) = (words(left), words(right));
    let (short, long) = if left.len() <= right.len() {
        (left, right)
    } else {
        (right, left)
    };
    short.len() >= 2 && short.len() < long.len() && short.iter().all(|word| long.contains(word))
}

/// Links the active patient logins of a minor's parents and legal guardians
/// to the request (owner decision 2026-10-19): a trusted contact with a
/// parent or guardian relation whose e-mail is the login of a patient account
/// of the same person ([`compatible_person_name`]) gets the guardian access
/// without staff issuing it, with no new password and no e-mail. Nothing
/// happens for an adult, a converted or deleted lead, the lead's own login,
/// another person's account, a contact whose e-mail a cabinet login wrote
/// (also on the person's own sign-in: staff issue that access), or a contact
/// or login that had an access to this request before (staff revoked it: it
/// does not come back by itself).
/// Returns the new accesses as `(access_id, user_id)`.
pub(crate) async fn auto_link_parent_logins_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    actor: Option<Uuid>,
) -> Result<Vec<(Uuid, Uuid)>, sqlx::Error> {
    let Some(lead) = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT l.date_of_birth, l.trusted_contacts, l.portal_user_id
           FROM leads l WHERE l.id = $1 AND {PORTAL_LEAD_SQL}"#
    )))
    .bind(lead_id)
    .fetch_optional(&mut **tx)
    .await?
    else {
        return Ok(Vec::new());
    };
    if !crate::routes::leads::is_minor_on(
        lead.try_get::<Option<chrono::NaiveDate>, _>("date_of_birth")?,
        crate::app_time::today(),
    ) {
        return Ok(Vec::new());
    }
    let lead_login: Option<Uuid> = lead.try_get("portal_user_id")?;
    // The first login decides the Auftraggeber while nobody pays (owner
    // 2026-11-18): documents naming another one are signed again.
    let contracting_before =
        crate::routes::documents::contracting_parents_of_lead(tx, lead_id).await?;
    let contacts: Value = lead
        .try_get::<Option<Value>, _>("trusted_contacts")?
        .unwrap_or_else(|| json!([]));
    // A parent who does not represent the child gets no access (QA 2026-11-30, B-1).
    let representation = crate::routes::lead_representatives::load(tx, lead_id)
        .await?
        .map(|loaded| loaded.representation);
    let mut linked = Vec::new();
    for contact in contacts.as_array().into_iter().flatten() {
        if !crate::routes::leads::is_parent_or_guardian_relation(
            contact.get("relation").and_then(Value::as_str),
        ) {
            continue;
        }
        let Some(contact_id) = contact
            .get("id")
            .and_then(Value::as_str)
            .and_then(|id| Uuid::parse_str(id).ok())
        else {
            continue;
        };
        if representation
            .as_ref()
            .is_some_and(|representation| !represents_child(representation, contact_id))
        {
            continue;
        }
        let Some(email) = normalize_portal_email(contact.get("email").and_then(Value::as_str))
        else {
            continue;
        };
        let name = contact
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default();
        // A person the cabinet itself entered (`contact_origin = portal`) is
        // never linked by itself: otherwise a parent could name any patient's
        // name and e-mail as the second parent, and that patient's login
        // would get the request while the patient's own record filled the
        // person's address and identity document into the parent's cabinet.
        // Staff issue such an access after checking the person.
        // The same holds for a contact staff entered without an address
        // whose address a cabinet login wrote (`cabinet_email` is that
        // address): the link, and with it `related_patient_id`, never rests
        // on an e-mail the cabinet chose. An address staff wrote since
        // differs from `cabinet_email` and links as before.
        let entered_by_cabinet: bool = sqlx::query_scalar(
            r#"SELECT EXISTS (
                   SELECT 1 FROM lead_representatives
                   WHERE lead_id = $1 AND contact_id = $2
                     AND (contact_origin = 'portal'
                          OR lower(btrim(cabinet_email)) = lower(btrim($3)))
               )"#,
        )
        .bind(lead_id)
        .bind(contact_id)
        .bind(&email)
        .fetch_one(&mut **tx)
        .await?;
        if entered_by_cabinet {
            continue;
        }
        let Some(account) = sqlx::query(
            r#"SELECT u.id, u.name FROM users u
               WHERE lower(btrim(u.email)) = $1 AND u.role = 'patient' AND u.is_active
                 AND NOT EXISTS (
                     SELECT 1 FROM lead_portal_access a
                     WHERE a.lead_id = $2 AND (a.trusted_contact_id = $3 OR a.user_id = u.id)
                 )"#,
        )
        .bind(&email)
        .bind(lead_id)
        .bind(contact_id)
        .fetch_optional(&mut **tx)
        .await?
        else {
            continue;
        };
        let user_id: Uuid = account.try_get("id")?;
        if Some(user_id) == lead_login
            || !compatible_person_name(&account.try_get::<String, _>("name")?, name)
            || login_is_someone_else(tx, user_id, contact).await?
        {
            continue;
        }
        let Some(access_id) = sqlx::query_scalar::<_, Uuid>(
            r#"INSERT INTO lead_portal_access (lead_id, user_id, kind, trusted_contact_id, created_by)
               VALUES ($1, $2, 'guardian', $3, $4)
               ON CONFLICT DO NOTHING
               RETURNING id"#,
        )
        .bind(lead_id)
        .bind(user_id)
        .bind(contact_id)
        .bind(actor)
        .fetch_optional(&mut **tx)
        .await?
        else {
            continue;
        };
        audit::write_in_transaction(
            tx,
            &audit::domain_event(
                "issue_lead_guardian_access",
                actor,
                "lead",
                Some(lead_id),
                json!({
                    "access_id": access_id,
                    "portal_user_id": user_id,
                    "trusted_contact_id": contact_id,
                    "email": email,
                    "created": false,
                    "reused_existing_login": true,
                    "reactivated": false,
                    "auto_linked": true,
                }),
            ),
        )
        .await?;
        link_contact_to_own_patient_in_tx(tx, lead_id, contact_id, user_id, actor).await?;
        linked.push((access_id, user_id));
    }
    if let (false, Some(actor)) = (linked.is_empty(), actor) {
        crate::routes::lead_payer_link::revoke_for_cabinet_payer(tx, lead_id, actor).await?;
    }
    if !linked.is_empty() {
        crate::routes::lead_payer::outdate_framework_for_contracting_parents(
            tx,
            lead_id,
            &contracting_before,
            actor,
        )
        .await?;
    }
    Ok(linked)
}

/// A parent whose login was just linked to the child's request and who is a
/// patient: the trusted contact points to the parent's own patient record
/// (owner decision 2026-10-19), so the representative's identity is filled
/// from that record ([`crate::services::lead_guardian_identity`] only fills
/// what the cabinet and staff left empty). Only a login with exactly one own
/// record (not a guardian access to a child), and only while the contact
/// names no record. Audited in the caller's transaction.
async fn link_contact_to_own_patient_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    contact_id: Uuid,
    user_id: Uuid,
    actor: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    let own: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT DISTINCT pa.patient_id
           FROM patient_assignments pa
           JOIN patients p ON p.id = pa.patient_id
           WHERE pa.user_id = $1 AND pa.revoked_at IS NULL AND pa.source <> 'lead_guardian'
             AND p.lifecycle_status <> 'deleted'
             AND p.legal_status->>'anonymized_at' IS NULL"#,
    )
    .bind(user_id)
    .fetch_all(&mut **tx)
    .await?;
    let [own_patient] = own.as_slice() else {
        return Ok(());
    };
    let linked: Option<Uuid> = sqlx::query_scalar(
        r#"UPDATE leads l
           SET trusted_contacts = (
               SELECT jsonb_agg(
                   CASE WHEN c ->> 'id' = $2::text
                        THEN c || jsonb_build_object('related_patient_id', $3::uuid)
                        ELSE c END
                   ORDER BY n)
               FROM jsonb_array_elements(l.trusted_contacts) WITH ORDINALITY AS entries(c, n)
           )
           WHERE l.id = $1
             AND jsonb_typeof(l.trusted_contacts) = 'array'
             AND l.prospect_patient_id IS DISTINCT FROM $3
             AND EXISTS (
                 SELECT 1 FROM jsonb_array_elements(l.trusted_contacts) c
                 WHERE c ->> 'id' = $2::text
                   AND NULLIF(btrim(COALESCE(c ->> 'related_patient_id', '')), '') IS NULL
             )
           RETURNING l.id"#,
    )
    .bind(lead_id)
    .bind(contact_id)
    .bind(own_patient)
    .fetch_optional(&mut **tx)
    .await?;
    if linked.is_some() {
        audit::write_in_transaction(
            tx,
            &audit::domain_event(
                "link_guardian_own_patient",
                actor,
                "lead",
                Some(lead_id),
                json!({
                    "user_id": user_id,
                    "contact_id": contact_id,
                    "related_patient_id": own_patient,
                    "auto_linked": true,
                }),
            ),
        )
        .await?;
    }
    Ok(())
}

/// [`auto_link_parent_logins_in_tx`] for every open request of a minor that
/// names `user_id`'s e-mail as a parent's or guardian's, each in its own
/// transaction: the parent's cabinet shows the child's request at the next
/// load, also for contacts entered before 2026-10-19. Best effort; returns
/// the leads that got an access.
pub(crate) async fn auto_link_for_login(state: &AppState, user_id: Uuid) -> Vec<Uuid> {
    let leads: Vec<Uuid> = match sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT l.id FROM leads l, users u
           WHERE u.id = $1 AND u.role = 'patient' AND u.is_active
             AND {PORTAL_LEAD_SQL}
             AND {OWN_LOGIN_CLOSED_SQL}
             AND jsonb_typeof(l.trusted_contacts) = 'array'
             AND EXISTS (
                 SELECT 1 FROM jsonb_array_elements(l.trusted_contacts) c
                 WHERE lower(btrim(c ->> 'email')) = lower(btrim(u.email))
             )
             AND NOT EXISTS (
                 SELECT 1 FROM lead_portal_access a WHERE a.lead_id = l.id AND a.user_id = u.id
             )"#
    )))
    .bind(user_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(leads) => leads,
        Err(error) => {
            tracing::warn!(%error, %user_id, "find children's requests for a parent's login");
            return Vec::new();
        }
    };
    let mut linked = Vec::new();
    for lead_id in leads {
        let result = async {
            let mut tx = state.db.begin().await?;
            sqlx::query("SELECT 1 FROM leads WHERE id = $1 FOR UPDATE")
                .bind(lead_id)
                .execute(&mut *tx)
                .await?;
            let new = auto_link_parent_logins_in_tx(&mut tx, lead_id, Some(user_id)).await?;
            tx.commit().await?;
            Ok::<_, sqlx::Error>(new)
        }
        .await;
        match result {
            Ok(new) if !new.is_empty() => {
                crate::realtime::publish_lead_event(
                    state,
                    Some(user_id),
                    "lead.portal_updated",
                    lead_id,
                    json!({ "change": "guardian_access", "auto_linked": true }),
                )
                .await;
                linked.push(lead_id);
            }
            Ok(_) => {}
            Err(error) => {
                tracing::warn!(%error, %lead_id, %user_id, "link a parent's login to the request");
            }
        }
    }
    linked
}

/// Whether `user_id` still reaches anything besides `lead_id`: a patient
/// record, an own lead or another request as a parent.
pub(crate) async fn has_other_active_links(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
    lead_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT EXISTS(
                   SELECT 1 FROM patient_assignments
                   WHERE user_id = $1 AND revoked_at IS NULL
               )
               OR EXISTS(
                   SELECT 1 FROM leads l
                   WHERE l.portal_user_id = $1 AND l.id <> $2 AND {PORTAL_LEAD_SQL}
               )
               OR EXISTS(
                   SELECT 1 FROM lead_portal_access a JOIN leads l ON l.id = a.lead_id
                   WHERE a.user_id = $1 AND a.lead_id <> $2 AND a.revoked_at IS NULL
                     AND {PORTAL_LEAD_SQL}
               )"#,
    )))
    .bind(user_id)
    .bind(lead_id)
    .fetch_one(&mut **tx)
    .await
}

/// The contact's date of birth as stored on the trusted contact.
fn contact_birth_date(contact: &Value) -> Option<chrono::NaiveDate> {
    contact
        .get("birth_date")
        .or_else(|| contact.get("date_of_birth"))
        .and_then(Value::as_str)
        .and_then(|day| chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok())
}

/// Whether the login's own record (its patient file, own lead, or any existing
/// active guardian contact) names another date of birth than the contact: a
/// family e-mail and a similar name are two people then, say a mother and her
/// adult daughter. Different people are never merged (owner 2026-10-03, QA
/// 2026-10-30, CAB-06). Unknown dates do not decide.
async fn login_is_someone_else(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
    contact: &Value,
) -> Result<bool, sqlx::Error> {
    let Some(birth_date) = contact_birth_date(contact) else {
        return Ok(false);
    };
    let own: Option<chrono::NaiveDate> = sqlx::query_scalar(
        r#"SELECT COALESCE(
               (SELECT p.birth_date FROM patient_assignments pa
                JOIN patients p ON p.id = pa.patient_id
                WHERE pa.user_id = $1 AND pa.revoked_at IS NULL
                  AND pa.source <> 'lead_guardian' AND p.birth_date IS NOT NULL
                ORDER BY pa.assigned_at LIMIT 1),
               (SELECT l.date_of_birth FROM leads l
                WHERE l.portal_user_id = $1 AND l.date_of_birth IS NOT NULL
                ORDER BY l.created_at LIMIT 1)
           )"#,
    )
    .bind(user_id)
    .fetch_one(&mut **tx)
    .await?;
    if own.is_some_and(|own| own != birth_date) {
        return Ok(true);
    }
    // Also compare against trusted-contact birth dates on active guardian
    // grants of this login so two different people sharing an email cannot be
    // merged across two minors' leads either.
    let guardian_dobs: Vec<String> = sqlx::query_scalar(
        r#"SELECT COALESCE(c ->> 'birth_date', c ->> 'date_of_birth') AS dob
           FROM lead_portal_access a
           JOIN leads l ON l.id = a.lead_id
           CROSS JOIN LATERAL jsonb_array_elements(COALESCE(l.trusted_contacts, '[]'::jsonb)) c
           WHERE a.user_id = $1 AND a.kind = 'guardian' AND a.revoked_at IS NULL
             AND l.qualification_status <> 'deleted'
             AND c ->> 'id' = a.trusted_contact_id::text
             AND COALESCE(c ->> 'birth_date', c ->> 'date_of_birth') IS NOT NULL"#,
    )
    .bind(user_id)
    .fetch_all(&mut **tx)
    .await?;
    for raw in guardian_dobs {
        if let Ok(known) = chrono::NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d")
            && known != birth_date
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Revokes the guardian logins of a purged lead, in the purge transaction.
/// A login without any other link is deactivated and anonymised like the
/// lead's own login.
pub(crate) async fn revoke_for_purged_lead_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    lead_id: Uuid,
    processed_by: Option<Uuid>,
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query(
        r#"UPDATE lead_portal_access
           SET revoked_at = now(), revoked_by = $2, revoked_reason = 'lead_purged'
           WHERE lead_id = $1 AND revoked_at IS NULL"#,
    )
    .bind(lead_id)
    .bind(processed_by)
    .execute(&mut **tx)
    .await?;
    // Also a login whose access ended earlier (revoked, or the child came of
    // age): it holds the parent's name and e-mail and reaches nothing now
    // (QA 2026-10-30). The check below keeps a login with other links.
    let users: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT DISTINCT a.user_id FROM lead_portal_access a
           JOIN users u ON u.id = a.user_id AND u.role = 'patient'
           WHERE a.lead_id = $1 AND a.kind = 'guardian'
             AND u.email NOT LIKE 'deleted-lead-%'"#,
    )
    .bind(lead_id)
    .fetch_all(&mut **tx)
    .await?;
    let mut disabled = Vec::new();
    for user_id in users {
        if has_other_active_links(tx, user_id, lead_id).await? {
            continue;
        }
        anonymize_and_disable_in_tx(tx, user_id, lead_id, processed_by).await?;
        disabled.push(user_id);
    }
    Ok(disabled)
}

/// Guardian logins of a lead and the trusted contacts that could get one,
/// for the staff access row.
pub(crate) async fn guardian_access_summary(
    db: &gmed_db::DbPool,
    lead_id: Uuid,
) -> Result<Value, sqlx::Error> {
    let contacts: Value = sqlx::query_scalar("SELECT trusted_contacts FROM leads WHERE id = $1")
        .bind(lead_id)
        .fetch_optional(db)
        .await?
        .unwrap_or_else(|| json!([]));
    let links = sqlx::query(
        r#"SELECT a.id, a.user_id, a.trusted_contact_id, a.created_at, a.revoked_at,
                  a.revoked_reason, u.email, u.name, u.is_active, u.password_reset_required,
                  (SELECT max(tf.created_at) FROM token_families tf WHERE tf.user_id = a.user_id)
                      AS last_login_at,
                  (SELECT max(r.created_at) FROM portal_access_requests r
                    WHERE r.user_id = a.user_id AND r.resolved_at IS NULL)
                      AS access_requested_at
           FROM lead_portal_access a
           JOIN users u ON u.id = a.user_id
           WHERE a.lead_id = $1 AND a.kind = 'guardian'
           ORDER BY a.created_at"#,
    )
    .bind(lead_id)
    .fetch_all(db)
    .await?;
    let time = |row: &sqlx::postgres::PgRow, column: &str| {
        row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>(column)
            .ok()
            .flatten()
    };
    let link_items: Vec<Value> = links
        .iter()
        .map(|row| {
            json!({
                "access_id": row.try_get::<Uuid, _>("id").ok(),
                "user_id": row.try_get::<Uuid, _>("user_id").ok(),
                "trusted_contact_id": row.try_get::<Option<Uuid>, _>("trusted_contact_id").ok().flatten(),
                "name": row.try_get::<String, _>("name").ok(),
                "email": row.try_get::<String, _>("email").ok(),
                "is_active": row.try_get::<bool, _>("is_active").unwrap_or(false),
                "password_change_pending": row.try_get::<bool, _>("password_reset_required").unwrap_or(false),
                "last_login_at": time(row, "last_login_at"),
                // An open «Passwort vergessen?» request of the parent's login.
                "access_requested_at": time(row, "access_requested_at"),
                "created_at": time(row, "created_at"),
                "revoked_at": time(row, "revoked_at"),
                "revoked_reason": row.try_get::<Option<String>, _>("revoked_reason").ok().flatten(),
            })
        })
        .collect();
    let representation = {
        let mut conn = db.acquire().await?;
        crate::routes::lead_representatives::load(&mut conn, lead_id)
            .await?
            .map(|loaded| loaded.representation)
    };
    let candidates: Vec<Value> = contacts
        .as_array()
        .into_iter()
        .flatten()
        .filter(|contact| {
            crate::routes::leads::is_parent_or_guardian_relation(
                contact.get("relation").and_then(Value::as_str),
            )
        })
        .map(|contact| {
            let id = contact
                .get("id")
                .and_then(Value::as_str)
                .and_then(|id| Uuid::parse_str(id).ok());
            // Staff are offered no access for a parent who does not
            // represent the child (QA 2026-11-30, B-1).
            let represents = match (&representation, id) {
                (Some(representation), Some(id)) => represents_child(representation, id),
                _ => true,
            };
            let active = links.iter().find(|row| {
                row.try_get::<Option<Uuid>, _>("trusted_contact_id")
                    .ok()
                    .flatten()
                    == id
                    && id.is_some()
                    && time(row, "revoked_at").is_none()
            });
            json!({
                "trusted_contact_id": id,
                "name": contact.get("name").and_then(Value::as_str),
                "relation": contact.get("relation").and_then(Value::as_str),
                "email": normalize_portal_email(contact.get("email").and_then(Value::as_str)),
                "access_id": active.and_then(|row| row.try_get::<Uuid, _>("id").ok()),
                "represents": represents,
            })
        })
        .collect();
    Ok(json!({ "links": link_items, "candidates": candidates }))
}

#[derive(Deserialize)]
struct IssueGuardianRequest {
    trusted_contact_id: Uuid,
}

/// `POST /leads/{lead_id}/portal-guardians`: access for a parent or legal
/// guardian of a minor lead. Creates a login (one-time password, shown once)
/// or links the parent's existing patient login.
async fn issue_guardian_access(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    body: Result<Json<IssueGuardianRequest>, JsonRejection>,
) -> axum::response::Response {
    if !may_issue_portal_password(auth.role) {
        return err(
            StatusCode::FORBIDDEN,
            "Only the CEO or a patient manager can issue patient access",
        );
    }
    // The body is read after the role check: a role without the right gets
    // 403 even for a malformed request (QA final-C S3-C6 2026-11-13).
    let body = match crate::routes::company_financial_accounts::read_body(body) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return internal(error, "begin"),
    };
    let lead = match sqlx::query(
        r#"SELECT qualification_status, converted_patient_id, date_of_birth,
                  trusted_contacts, portal_user_id
           FROM leads WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Lead not found"),
        Err(error) => return internal(error, "load lead"),
    };
    if lead
        .try_get::<String, _>("qualification_status")
        .is_ok_and(|status| status == "deleted")
    {
        return err(StatusCode::CONFLICT, "A deleted lead has no patient access");
    }
    // A parent left without a login at the conversion gets the access here
    // (QA 2026-10-31, B-9: no other way existed): the request stays closed,
    // the access leads to the child's record, as the conversion gives it.
    let converted_patient: Option<Uuid> = lead.try_get("converted_patient_id").ok().flatten();
    if let Some(patient_id) = converted_patient {
        match crate::routes::patients::has_patient_edit_access(&state, &auth, patient_id).await {
            Ok(true) => {}
            Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
            Err(response) => return response,
        }
    }
    let today = crate::app_time::today();
    let effective_dob = if let Some(patient_id) = converted_patient {
        let patient_dob: Option<chrono::NaiveDate> =
            match sqlx::query_scalar("SELECT birth_date FROM patients WHERE id = $1")
                .bind(patient_id)
                .fetch_optional(&mut *tx)
                .await
            {
                Ok(dob) => dob.flatten(),
                Err(error) => return internal(error, "load converted patient birth date"),
            };
        patient_dob.or_else(|| {
            lead.try_get::<Option<chrono::NaiveDate>, _>("date_of_birth")
                .ok()
                .flatten()
        })
    } else {
        lead.try_get::<Option<chrono::NaiveDate>, _>("date_of_birth")
            .ok()
            .flatten()
    };
    if !crate::routes::leads::is_minor_on(effective_dob, today) {
        return coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "guardian_access_minors_only",
            "Parents' access is for minors: the date of birth must show an age under 18",
        );
    }
    // The first login decides the Auftraggeber while nobody pays (owner
    // 2026-11-18): documents naming another one are signed again.
    let contracting_before =
        match crate::routes::documents::contracting_parents_of_lead(&mut tx, lead_id).await {
            Ok(parents) => parents,
            Err(error) => return internal(error, "load contracting parents"),
        };
    let contacts: Value = lead
        .try_get("trusted_contacts")
        .unwrap_or_else(|_| json!([]));
    let contact_id = body.trusted_contact_id.to_string();
    let Some(contact) = contacts
        .as_array()
        .into_iter()
        .flatten()
        .find(|contact| contact.get("id").and_then(Value::as_str) == Some(contact_id.as_str()))
        .cloned()
    else {
        return err(StatusCode::NOT_FOUND, "Trusted contact not found");
    };
    if !crate::routes::leads::is_parent_or_guardian_relation(
        contact.get("relation").and_then(Value::as_str),
    ) {
        return coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "not_a_guardian",
            "Only a parent or legal guardian gets access to a minor's request",
        );
    }
    // A parent who does not represent the child under the stated custody (one
    // parent alone, a Vormund) gets no access (QA 2026-11-30, B-1): the
    // custody change ended it, and a new login would make him the
    // representative again.
    match crate::routes::lead_representatives::load(&mut tx, lead_id).await {
        Ok(Some(loaded)) if !represents_child(&loaded.representation, body.trusted_contact_id) => {
            return coded(
                StatusCode::CONFLICT,
                GUARDIAN_NOT_REPRESENTING,
                "This parent does not represent the child under the stated custody",
            );
        }
        Ok(_) => {}
        Err(error) => return internal(error, "load representation"),
    }
    let Some(email) = normalize_portal_email(contact.get("email").and_then(Value::as_str)) else {
        return coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "guardian_email_required",
            "The contact needs a valid e-mail address: it is the login",
        );
    };
    let name = contact
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string();
    match sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1 FROM lead_portal_access
               WHERE lead_id = $1 AND trusted_contact_id = $2 AND revoked_at IS NULL
           )"#,
    )
    .bind(lead_id)
    .bind(body.trusted_contact_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(false) => {}
        Ok(true) => {
            return coded(
                StatusCode::CONFLICT,
                "guardian_access_exists",
                "This contact already has access; issue a new password instead",
            );
        }
        Err(error) => return internal(error, "check existing access"),
    }

    let existing = match sqlx::query(
        r#"SELECT id, role, is_active, name,
                  EXISTS(SELECT 1 FROM patient_assignments pa
                         WHERE pa.user_id = users.id AND pa.revoked_at IS NULL) AS has_patient,
                  EXISTS(SELECT 1 FROM audit_log a
                         WHERE a.action = 'revoke_lead_guardian_access'
                           AND a.context ->> 'portal_user_id' = users.id::text
                           AND a.context ->> 'login_deactivated' = 'true'
                           AND a.created_at >= users.updated_at) AS deactivated_by_guardian_revoke
           FROM users
           WHERE lower(btrim(email)) = $1
           FOR UPDATE"#,
    )
    .bind(&email)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(error) => return internal(error, "load account"),
    };
    let lead_login: Option<Uuid> = lead.try_get("portal_user_id").ok().flatten();

    // (login, one-time password, created, reactivated)
    let (user_id, one_time_password, created, reactivated) = match existing {
        None => {
            let one_time_password = password_policy::generate_one_time_password();
            let hash = match password::hash_password_async(one_time_password.clone()).await {
                Ok(hash) => hash,
                Err(error) => return internal(error, "hash password"),
            };
            let inserted: Result<Uuid, sqlx::Error> = sqlx::query_scalar(
                // Like the lead's own login: no forced change at the first sign-in.
                r#"INSERT INTO users (email, password_hash, name, role, is_active, password_reset_required)
                   VALUES ($1, $2, $3, 'patient', true, false)
                   RETURNING id"#,
            )
            .bind(&email)
            .bind(&hash)
            .bind(if name.is_empty() { email.as_str() } else { name.as_str() })
            .fetch_one(&mut *tx)
            .await;
            match inserted {
                Ok(user_id) => (user_id, Some(one_time_password), true, false),
                Err(error) if is_unique_violation(&error) => {
                    drop(tx);
                    return match email_owner(&state.db, &email, None).await {
                        Ok(Some(owner)) => {
                            email_taken_response_for_caller(&state, &auth, owner).await
                        }
                        _ => err(StatusCode::CONFLICT, "Email already belongs to an account"),
                    };
                }
                Err(error) => return internal(error, "create account"),
            }
        }
        Some(account) => {
            let user_id: Uuid = match account.try_get("id") {
                Ok(id) => id,
                Err(error) => return internal(error, "read account"),
            };
            let same_patient = account
                .try_get::<String, _>("role")
                .is_ok_and(|role| role == "patient")
                && compatible_person_name(
                    &account.try_get::<String, _>("name").unwrap_or_default(),
                    &name,
                )
                && Some(user_id) != lead_login;
            let same_patient = same_patient
                && match login_is_someone_else(&mut tx, user_id, &contact).await {
                    Ok(someone_else) => !someone_else,
                    Err(error) => return internal(error, "compare birth dates"),
                };
            if !same_patient {
                let owner = email_owner(&mut *tx, &email, None).await;
                drop(tx);
                return match owner {
                    Ok(Some(owner)) => email_taken_response_for_caller(&state, &auth, owner).await,
                    Ok(None) => err(StatusCode::CONFLICT, "Email already belongs to an account"),
                    Err(error) => internal(error, "email owner"),
                };
            }
            if account.try_get::<bool, _>("is_active").unwrap_or(false) {
                (user_id, None, false, false)
            } else if account
                .try_get::<bool, _>("deactivated_by_guardian_revoke")
                .unwrap_or(false)
                && !account.try_get::<bool, _>("has_patient").unwrap_or(true)
            {
                if let Err(response) =
                    require_credential_management_scope(&state, &auth, user_id, converted_patient)
                        .await
                {
                    return response;
                }
                // A parent's login switched off when its last access was
                // revoked: it comes back with a new one-time password.
                let one_time_password = password_policy::generate_one_time_password();
                let hash = match password::hash_password_async(one_time_password.clone()).await {
                    Ok(hash) => hash,
                    Err(error) => return internal(error, "hash password"),
                };
                if let Err(error) = sqlx::query(
                    r#"UPDATE users
                       SET is_active = true, password_hash = $2,
                           password_reset_required = false, updated_at = now()
                       WHERE id = $1"#,
                )
                .bind(user_id)
                .bind(&hash)
                .execute(&mut *tx)
                .await
                {
                    return internal(error, "reactivate account");
                }
                (user_id, Some(one_time_password), false, true)
            } else {
                return coded(
                    StatusCode::CONFLICT,
                    "portal_account_inactive",
                    "The account with this e-mail is deactivated; IT administration must reactivate it",
                );
            }
        }
    };

    let access_id: Uuid = match sqlx::query_scalar(
        r#"INSERT INTO lead_portal_access (lead_id, user_id, kind, trusted_contact_id, created_by)
           VALUES ($1, $2, 'guardian', $3, $4)
           RETURNING id"#,
    )
    .bind(lead_id)
    .bind(user_id)
    .bind(body.trusted_contact_id)
    .bind(auth.user_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(id) => id,
        Err(error) if is_unique_violation(&error) => {
            return coded(
                StatusCode::CONFLICT,
                "guardian_access_exists",
                "This login already has access to the request",
            );
        }
        Err(error) => return internal(error, "link guardian"),
    };
    if let Err(error) =
        crate::routes::lead_payer_link::revoke_for_cabinet_payer(&mut tx, lead_id, auth.user_id)
            .await
    {
        return internal(error, "revoke payer link after guardian access");
    }
    if let Some(patient_id) = converted_patient {
        let linked = sqlx::query(
            r#"INSERT INTO patient_assignments (patient_id, user_id, assigned_by, source)
               VALUES ($1, $2, $3, 'lead_guardian')
               ON CONFLICT (patient_id, user_id)
               DO UPDATE SET revoked_at = NULL, source = 'lead_guardian'"#,
        )
        .bind(patient_id)
        .bind(user_id)
        .bind(auth.user_id)
        .execute(&mut *tx)
        .await;
        if let Err(error) = linked {
            return internal(error, "link guardian to patient");
        }
        if let Err(error) = audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "link_lead_guardian_to_patient",
                Some(auth.user_id),
                "patient",
                Some(patient_id),
                json!({ "reason": "guardian_access_after_conversion", "lead_id": lead_id, "user_id": user_id }),
            ),
        )
        .await
        {
            return internal(error, "audit guardian link");
        }
        if let Err(error) = crate::routes::lead_portal_account::share_released_documents_in_tx(
            &mut tx,
            patient_id,
            auth.user_id,
        )
        .await
        {
            return internal(error, "share released documents");
        }
    }
    let reused = !created && !reactivated;
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "issue_lead_guardian_access",
            Some(auth.user_id),
            "lead",
            Some(lead_id),
            json!({
                "access_id": access_id,
                "portal_user_id": user_id,
                "trusted_contact_id": body.trusted_contact_id,
                "email": email,
                "created": created,
                "reused_existing_login": reused,
                "reactivated": reactivated,
            }),
        ),
    )
    .await
    {
        return internal(error, "audit guardian access");
    }
    if converted_patient.is_none()
        && let Err(error) = crate::routes::lead_payer::outdate_framework_for_contracting_parents(
            &mut tx,
            lead_id,
            &contracting_before,
            Some(auth.user_id),
        )
        .await
    {
        return internal(error, "outdate framework contract");
    }
    if let Err(error) = tx.commit().await {
        return internal(error, "commit guardian access");
    }
    crate::realtime::publish_lead_event(
        &state,
        Some(auth.user_id),
        "lead.portal_updated",
        lead_id,
        json!({ "change": "guardian_access", "access_id": access_id }),
    )
    .await;
    with_no_store(
        (
            StatusCode::CREATED,
            Json(json!({
                "access_id": access_id,
                "user_id": user_id,
                "email": email,
                "created": created,
                "reused": reused,
                "one_time_password": one_time_password,
            })),
        )
            .into_response(),
    )
}

/// The active guardian link `access_id` of `lead_id` and its login.
async fn active_guardian_link(
    state: &AppState,
    lead_id: Uuid,
    access_id: Uuid,
) -> Result<Option<sqlx::postgres::PgRow>, sqlx::Error> {
    // `own_lead_id` / `own_patient_id`: where the parent's own access is
    // managed, for the 409 `use_patient_access` — the parent's own open
    // request (newest) and own patient record (not a child's record reached
    // through a guardian grant).
    sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT a.user_id, u.email, u.is_active,
                  COALESCE(cp.birth_date, lead.date_of_birth) AS effective_dob,
                  EXISTS(SELECT 1 FROM patient_assignments pa
                         WHERE pa.user_id = a.user_id AND pa.revoked_at IS NULL
                           AND pa.source <> 'lead_guardian')
                  OR EXISTS(SELECT 1 FROM leads l WHERE l.portal_user_id = a.user_id)
                      AS own_patient_login,
                  (SELECT l.id FROM leads l
                   WHERE l.portal_user_id = a.user_id AND l.id <> a.lead_id
                     AND {PORTAL_LEAD_SQL}
                   ORDER BY l.created_at DESC, l.id DESC
                   LIMIT 1) AS own_lead_id,
                  (SELECT p.id FROM patient_assignments pa
                   JOIN patients p ON p.id = pa.patient_id
                   WHERE pa.user_id = a.user_id AND pa.revoked_at IS NULL
                     AND pa.source <> 'lead_guardian'
                     AND p.lifecycle_status <> 'deleted'
                   ORDER BY pa.assigned_at DESC, p.id DESC
                   LIMIT 1) AS own_patient_id
           FROM lead_portal_access a
           JOIN leads lead ON lead.id = a.lead_id
           LEFT JOIN patients cp ON cp.id = lead.converted_patient_id
           JOIN users u ON u.id = a.user_id
           WHERE a.id = $1 AND a.lead_id = $2 AND a.kind = 'guardian' AND a.revoked_at IS NULL"#,
    )))
    .bind(access_id)
    .bind(lead_id)
    .fetch_optional(&state.db)
    .await
}

/// `POST /leads/{lead_id}/portal-guardians/{access_id}/password`: a new
/// one-time password for a parent's login. A login that is also a patient's
/// own login is reset where that patient's access is managed.
async fn reset_guardian_password(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((lead_id, access_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if !may_issue_portal_password(auth.role) {
        return err(
            StatusCode::FORBIDDEN,
            "Only the CEO or a patient manager can issue patient access",
        );
    }
    let link = match active_guardian_link(&state, lead_id, access_id).await {
        Ok(Some(link)) => link,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Access not found"),
        Err(error) => return internal(error, "load access"),
    };
    let effective_dob: Option<chrono::NaiveDate> = link.try_get("effective_dob").ok().flatten();
    if !crate::routes::leads::is_minor_on(effective_dob, crate::app_time::today()) {
        return coded(
            StatusCode::CONFLICT,
            "guardian_access_minors_only",
            "Parents' access ended because the person is 18 or older",
        );
    }
    let user_id: Uuid = match link.try_get("user_id") {
        Ok(id) => id,
        Err(error) => return internal(error, "read access"),
    };
    // The CEO resets it here as well (owner 2026-11-21: «Новый пароль» of a
    // parent who is also a patient did nothing); a patient manager may not be
    // assigned to the parent's own record, so they reset it there.
    if link.try_get::<bool, _>("own_patient_login").unwrap_or(true)
        && auth.role != gmed_domain::role::Role::Ceo
    {
        // Where staff reset it instead: redact patient_id if the caller does
        // not have access to that patient record (CAB-04).
        let own = |col: &str| link.try_get::<Option<Uuid>, _>(col).ok().flatten();
        let own_patient_id = match own("own_patient_id") {
            Some(pid)
                if matches!(
                    crate::routes::patients::has_patient_access(&state, &auth, pid).await,
                    Ok(true)
                ) =>
            {
                Some(pid)
            }
            _ => None,
        };
        return (
            StatusCode::CONFLICT,
            Json(json!({
                "error": StatusCode::CONFLICT.canonical_reason().unwrap_or("error"),
                "code": "use_patient_access",
                "message": "This login is also the parent's own patient login; reset it there",
                "own_lead_id": own("own_lead_id"),
                "patient_id": own_patient_id,
            })),
        )
            .into_response();
    }
    // Enforce centralized credential-management scope across ALL active
    // patients reachable by this guardian login (CAB-02).
    if let Err(response) = require_credential_management_scope(&state, &auth, user_id, None).await {
        return response;
    }
    if !link.try_get::<bool, _>("is_active").unwrap_or(false) {
        return err(StatusCode::CONFLICT, "The login is deactivated");
    }
    let one_time_password = password_policy::generate_one_time_password();
    // The rejection of open sign-ins, the audit row, the new password and the
    // end of the old sessions are one transaction: a refused or failed reset
    // leaves no audit row, and a failed audit row leaves the old password.
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return internal(error, "begin password reset"),
    };
    if let Err(error) = sqlx::query(
        "UPDATE pending_logins SET status = 'rejected', resolved_at = now()
         WHERE user_id = $1 AND status IN ('pending', 'approved')",
    )
    .bind(user_id)
    .execute(&mut *tx)
    .await
    {
        return internal(error, "reject open sign-ins");
    }
    let audit_event = audit::domain_event(
        "reset_lead_guardian_password",
        Some(auth.user_id),
        "lead",
        Some(lead_id),
        json!({ "access_id": access_id, "portal_user_id": user_id, "sessions_revoked": true }),
    );
    if let Err(error) = audit::write_in_transaction(&mut tx, &audit_event).await {
        return internal(error, "audit password reset");
    }
    match password_policy::replace_password_in_tx(&mut tx, user_id, &one_time_password, false).await
    {
        Ok(()) => {}
        Err(password_policy::PasswordChangeError::Rejected(message)) => {
            return err(StatusCode::UNPROCESSABLE_ENTITY, message);
        }
        Err(password_policy::PasswordChangeError::NotFound) => {
            return err(StatusCode::NOT_FOUND, "Account not found");
        }
        Err(password_policy::PasswordChangeError::Internal) => {
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    }
    if let Err(error) =
        crate::auth::tokens::revoke_all_families_in_tx(&mut tx, user_id, "password_reset").await
    {
        return internal(error, "revoke sessions");
    }
    if let Err(error) = tx.commit().await {
        return internal(error, "commit password reset");
    }
    with_no_store(
        Json(json!({
            "access_id": access_id,
            "user_id": user_id,
            "email": link.try_get::<String, _>("email").ok(),
            "created": false,
            "reused": false,
            "one_time_password": one_time_password,
        }))
        .into_response(),
    )
}

/// `POST /leads/{lead_id}/portal-guardians/{access_id}/revoke`: ends a
/// parent's access to this request. A login without any other link is
/// switched off (not anonymised: it can be issued again).
async fn revoke_guardian_access(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((lead_id, access_id)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if !may_issue_portal_password(auth.role) {
        return err(
            StatusCode::FORBIDDEN,
            "Only the CEO or a patient manager can issue patient access",
        );
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return internal(error, "begin"),
    };
    // A converted lead: the parent reaches the patient record through its own
    // assignment (`lead_guardian`), which revoking the request access would
    // leave in place. The access is managed on the patient record (H6).
    let converted: Option<Option<Uuid>> =
        match sqlx::query_scalar("SELECT converted_patient_id FROM leads WHERE id = $1 FOR UPDATE")
            .bind(lead_id)
            .fetch_optional(&mut *tx)
            .await
        {
            Ok(value) => value,
            Err(error) => return internal(error, "load lead"),
        };
    match converted {
        None => return err(StatusCode::NOT_FOUND, "Lead not found"),
        Some(Some(_)) => {
            return err(
                StatusCode::CONFLICT,
                "The lead is converted; manage the access on the patient record",
            );
        }
        Some(None) => {}
    }
    // The first login decides the Auftraggeber while nobody pays (owner
    // 2026-11-18): documents naming another one are signed again.
    let contracting_before =
        match crate::routes::documents::contracting_parents_of_lead(&mut tx, lead_id).await {
            Ok(parents) => parents,
            Err(error) => return internal(error, "load contracting parents"),
        };
    let user_id: Uuid = match sqlx::query_scalar(
        r#"UPDATE lead_portal_access
           SET revoked_at = now(), revoked_by = $3, revoked_reason = 'revoked_by_staff'
           WHERE id = $1 AND lead_id = $2 AND kind = 'guardian' AND revoked_at IS NULL
           RETURNING user_id"#,
    )
    .bind(access_id)
    .bind(lead_id)
    .bind(auth.user_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(user_id)) => user_id,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Access not found"),
        Err(error) => return internal(error, "revoke access"),
    };
    let keeps_access = match has_other_active_links(&mut tx, user_id, lead_id).await {
        Ok(value) => value,
        Err(error) => return internal(error, "check other links"),
    };
    if !keeps_access {
        if let Err(response) =
            require_credential_management_scope(&state, &auth, user_id, None).await
        {
            return response;
        }
        let switched_off = async {
            sqlx::query("UPDATE users SET is_active = false, updated_at = now() WHERE id = $1")
                .bind(user_id)
                .execute(&mut *tx)
                .await?;
            crate::auth::tokens::revoke_all_families_in_tx(
                &mut tx,
                user_id,
                "guardian_access_revoked",
            )
            .await?;
            sqlx::query(
                "UPDATE pending_logins SET status = 'rejected', resolved_at = now()
                 WHERE user_id = $1 AND status IN ('pending', 'approved')",
            )
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
            Ok::<_, sqlx::Error>(())
        }
        .await;
        if let Err(error) = switched_off {
            return internal(error, "switch off login");
        }
    }
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "revoke_lead_guardian_access",
            Some(auth.user_id),
            "lead",
            Some(lead_id),
            json!({
                "access_id": access_id,
                "portal_user_id": user_id,
                "login_deactivated": !keeps_access,
            }),
        ),
    )
    .await
    {
        return internal(error, "audit revocation");
    }
    if let Err(error) = crate::routes::lead_payer::outdate_framework_for_contracting_parents(
        &mut tx,
        lead_id,
        &contracting_before,
        Some(auth.user_id),
    )
    .await
    {
        return internal(error, "outdate framework contract");
    }
    if let Err(error) = tx.commit().await {
        return internal(error, "commit revocation");
    }
    crate::realtime::publish_lead_event(
        &state,
        Some(auth.user_id),
        "lead.portal_updated",
        lead_id,
        json!({ "change": "guardian_access_revoked", "access_id": access_id }),
    )
    .await;
    Json(json!({ "access_id": access_id, "login_deactivated": !keeps_access })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_person_ignores_case_and_spacing() {
        assert!(same_person_name("Olga  Petrenko", " olga petrenko "));
        assert!(!same_person_name("Olga Petrenko", "Oleg Petrenko"));
        assert!(!same_person_name("", ""));
        assert!(compatible_person_name(
            "Ioann Testov",
            "Ioann Mikolajovich Testov"
        ));
        assert!(compatible_person_name(
            "ioann mikolajovich testov",
            " Ioann  Testov"
        ));
        assert!(compatible_person_name("Olga Petrenko", "olga petrenko"));
        assert!(!compatible_person_name("Ioann", "Ioann Testov"));
        assert!(!compatible_person_name(
            "Petro Testov",
            "Ioann Mikolajovich Testov"
        ));
        assert!(!compatible_person_name("Testov Ioann", "Ioann Testov"));
        assert!(!compatible_person_name("", ""));
    }
}
