//! Who may talk to whom on video: exactly the people who may already chat
//! with each other (spec decisions 11 and 12). The rule is the chat's own
//! code ([`crate::routes::messages::ensure_message_peer_write_access`]), run
//! again before every token, so a call never outlives the right to it.

use axum::http::StatusCode;
use axum::response::Response;
use chrono::Utc;
use uuid::Uuid;

use super::lifecycle::CallRow;
use crate::auth::middleware::AuthUser;
use crate::mail::coded;
use crate::routes::{messages, patient_portal_closure};
use crate::state::AppState;
use gmed_domain::role::Role;

/// People in one call, the caller included.
pub const MAX_PEOPLE_PER_CALL: usize = 6;

/// Every login that is not a portal login counts as staff (decision 12).
pub fn counts_as_staff(role: Role) -> bool {
    role != Role::Patient
}

/// Whether one more person fits next to `present_others` people already in
/// the room.
pub fn room_has_space(present_others: usize) -> bool {
    present_others < MAX_PEOPLE_PER_CALL
}

/// Whether the patient's cabinet lets `staff_user_id` talk with the portal
/// logins of `patient_id`: an open cabinet always does, a closed one only
/// when staff kept the chat with this person (decision 11).
pub async fn cabinet_allows_direct_call(
    state: &AppState,
    patient_id: Uuid,
    staff_user_id: Uuid,
) -> Result<bool, Response> {
    let gate = patient_portal_closure::gate_for(state, patient_id).await?;
    Ok(gate.allows_id("chat", staff_user_id))
}

/// Whether `user_id` may (still) take part in `call`: an active account with
/// a live session (an unrevoked token family holding an unused, unexpired
/// refresh token, as the `active_sessions` view of migration
/// `20260407000002_auth_tokens` defines it; a family has no expiry of its
/// own), the chat rule towards the other party for
/// the call's own patient, and the cabinet of that patient for the staff
/// side. Runs without a request (the reconciler calls it), so the chat rule
/// sees a synthetic login whose selected patient is the call's patient —
/// never the patient the person happens to have selected in the portal.
/// A refusal of the chat rule is `false`; only a failure is an error.
pub async fn participant_may_stay(
    state: &AppState,
    call: &CallRow,
    user_id: Uuid,
    role: Role,
) -> Result<bool, Response> {
    let signed_in: Option<bool> = sqlx::query_scalar(
        r#"SELECT u.is_active
                  AND EXISTS (
                      SELECT 1 FROM token_families tf
                      WHERE tf.user_id = u.id
                        AND NOT tf.is_revoked
                        AND EXISTS (
                            SELECT 1 FROM refresh_tokens rt
                            WHERE rt.family_id = tf.id
                              AND NOT rt.is_used
                              AND rt.expires_at > now()
                        )
                  )
           FROM users u
           WHERE u.id = $1"#,
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| failed(error, "check video call participant account"))?;
    if signed_in != Some(true) {
        return Ok(false);
    }

    let others: Vec<Uuid> = sqlx::query_scalar(
        "SELECT user_id FROM video_call_participants WHERE call_id = $1 AND user_id <> $2",
    )
    .bind(call.id)
    .bind(user_id)
    .fetch_all(&state.db)
    .await
    .map_err(|error| failed(error, "load video call participants"))?;
    // A direct call is between two people; anything else is not a call this
    // rule can vouch for.
    let [other] = others.as_slice() else {
        return Ok(false);
    };
    let other = *other;

    let auth = AuthUser {
        user_id,
        role,
        selected_patient_id: call.patient_id,
        family_id: Uuid::nil(),
        access_token_jti: Uuid::nil(),
        access_token_expires_at: Utc::now(),
    };
    match messages::ensure_message_peer_write_access(state, &auth, other, call.patient_id).await {
        Ok(resolved) if resolved == call.patient_id => {}
        Ok(_) => return Ok(false),
        Err(response) if response.status().is_client_error() => return Ok(false),
        Err(response) => return Err(response),
    }

    let Some(patient_id) = call.patient_id else {
        return Ok(true);
    };
    let staff_user_id = if counts_as_staff(role) {
        user_id
    } else {
        match messages::load_active_peer(state, other).await? {
            Some((_, other_role)) if counts_as_staff(other_role) => other,
            _ => return Ok(false),
        }
    };
    cabinet_allows_direct_call(state, patient_id, staff_user_id).await
}

fn failed(error: sqlx::Error, step: &'static str) -> Response {
    tracing::error!(%error, step, "video call access");
    coded(StatusCode::INTERNAL_SERVER_ERROR, "internal", "Failed")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_seventh_person_finds_the_room_full() {
        for present_others in 0..MAX_PEOPLE_PER_CALL {
            assert!(room_has_space(present_others), "{present_others}");
        }
        assert!(!room_has_space(6));
        assert!(!room_has_space(7));
    }

    #[test]
    fn only_portal_logins_are_not_staff() {
        assert!(!counts_as_staff(Role::Patient));
        for role in gmed_domain::access::capabilities::STAFF_ROLES {
            assert!(counts_as_staff(*role), "{role:?}");
        }
    }
}
