use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Extension, Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::risk::store::{self, Assessment, Cause, DecisionError};
use crate::risk::{self, RiskConfig, Sticky, cabinet};
use crate::routes::documents::MAX_FILE_SIZE;
use crate::routes::lead_payer;
use crate::routes::lead_portal_intake::FieldError;
use crate::services::identity_document;
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::role::Role;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/leads/{lead_id}/risk-assessment", get(get_assessment))
        .route(
            "/leads/{lead_id}/risk-assessment/decisions",
            post(post_decision),
        )
        .route(
            "/leads/{lead_id}/risk-assessment/decisions/{decision_id}/confirm",
            post(confirm_decision),
        )
        .route(
            "/leads/{lead_id}/risk-assessment/decisions/{decision_id}/withdraw",
            post(withdraw_decision),
        )
        .route(
            "/leads/{lead_id}/risk-assessment/restart",
            post(restart_assessment),
        )
        .route(
            "/leads/{lead_id}/risk-assessment/uncounted-parents/{representative_id}/acknowledge",
            post(acknowledge_uncounted_parent),
        )
        .route(
            "/leads/{lead_id}/identity-document-data",
            get(get_identity_data).put(put_identity_data),
        )
        .route(
            "/leads/{lead_id}/representatives/{representative_id}/identity-document-data",
            axum::routing::put(put_representative_identity_data),
        )
        .route(
            "/leads/{lead_id}/representatives/{representative_id}/identity-document",
            post(super::lead_representatives::upload_lead_representative_identity_document)
                .layer(DefaultBodyLimit::max(MAX_FILE_SIZE + 1024 * 1024)),
        )
        .route(
            "/leads/{lead_id}/representatives/{representative_id}/authority-document",
            post(super::lead_representatives::upload_lead_representative_authority_document)
                .layer(DefaultBodyLimit::max(MAX_FILE_SIZE + 1024 * 1024)),
        )
        .route("/compliance/risk-config", get(get_config).put(put_config))
        .route("/compliance/risk-countries", get(get_country_lists))
        .route("/compliance/risk-reviews", get(review_queue))
        .merge(cabinet::router())
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(json!({ "error": code, "code": code, "message": message })),
    )
        .into_response()
}

fn forbidden() -> Response {
    error(
        StatusCode::FORBIDDEN,
        "forbidden",
        "Insufficient permissions",
    )
}

fn not_found() -> Response {
    error(StatusCode::NOT_FOUND, "not_found", "Lead not found")
}

fn database(error: impl std::fmt::Display, what: &str) -> Response {
    tracing::error!(%error, what, "lead risk assessment");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({ "error": "Internal Server Error", "message": "Failed" })),
    )
        .into_response()
}

async fn lead_exists(conn: &mut PgConnection, lead_id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM leads WHERE id = $1)")
        .bind(lead_id)
        .fetch_one(&mut *conn)
        .await
}

async fn lock_identity_lead(conn: &mut PgConnection, lead_id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar::<_, Uuid>(
        r#"SELECT id FROM leads
           WHERE id = $1
             AND qualification_status <> 'deleted'
             AND failed_outcome_status <> 'delete_anonymized'
           FOR UPDATE"#,
    )
    .bind(lead_id)
    .fetch_optional(conn)
    .await
    .map(|id| id.is_some())
}

fn trigger_json(trigger: &Sticky, representatives: &[(Uuid, String)]) -> Value {
    let representative_name = trigger.representative_id.and_then(|id| {
        representatives
            .iter()
            .find(|(person, _)| *person == id)
            .map(|(_, name)| name.clone())
    });
    let blocks: Vec<&str> = if trigger.subject == risk::SUBJECT_REPRESENTATIVE {
        vec!["R"]
    } else {
        risk::trigger_blocks(&trigger.key)
            .iter()
            .copied()
            .filter(|block| {
                !(matches!(*block, "H" | "J") && trigger.subject != risk::SUBJECT_PATIENT)
            })
            .collect()
    };
    json!({
        "key": trigger.key,
        "subject": trigger.subject,
        "representative_id": trigger.representative_id,
        "representative_name": representative_name,
        "variant": trigger.variant,
        "points": trigger.points,
        "knockout": trigger.knockout,
        "active": trigger.active,
        "first_fired_at": trigger.first_fired_at,
        "last_fired_at": trigger.last_fired_at,
        "inactive_since": trigger.inactive_since,
        "blocks": blocks,
    })
}

async fn decisions_json(conn: &mut PgConnection, lead_id: Uuid) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT d.id, d.decision, d.reason, d.blocks, d.level, d.fingerprint, d.decided_by,
                  u.name AS decided_by_name, d.decided_at, d.confirms_decision_id,
                  d.withdraws_decision_id, d.four_eyes,
                  EXISTS (SELECT 1 FROM lead_risk_decisions c WHERE c.confirms_decision_id = d.id)
                      AS confirmed,
                  EXISTS (SELECT 1 FROM lead_risk_decisions w WHERE w.withdraws_decision_id = d.id)
                      AS withdrawn
           FROM lead_risk_decisions d
           LEFT JOIN users u ON u.id = d.decided_by
           WHERE d.lead_id = $1
           ORDER BY d.decided_at, d.id"#,
    )
    .bind(lead_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .iter()
        .map(|row| {
            let decision: String = row.try_get("decision").unwrap_or_default();
            let level: i16 = row.try_get("level").unwrap_or(1);
            let confirms: Option<Uuid> = row.try_get("confirms_decision_id").ok().flatten();
            let withdraws: Option<Uuid> = row.try_get("withdraws_decision_id").ok().flatten();
            let four_eyes: Option<bool> = row.try_get("four_eyes").ok().flatten();
            let proposal = confirms.is_none()
                && withdraws.is_none()
                && level >= 3
                && decision != "request_more"
                && four_eyes != Some(false);
            let kind = if confirms.is_some() {
                "confirmation"
            } else if withdraws.is_some() {
                "withdrawal"
            } else if proposal {
                "proposal"
            } else {
                "decision"
            };
            let proposal_state = proposal.then(|| {
                if row.try_get::<bool, _>("confirmed").unwrap_or(false) {
                    "confirmed"
                } else if row.try_get::<bool, _>("withdrawn").unwrap_or(false) {
                    "withdrawn"
                } else {
                    "pending"
                }
            });
            json!({
                "id": row.try_get::<Uuid, _>("id").ok(),
                "kind": kind,
                "decision": decision,
                "reason": row.try_get::<String, _>("reason").ok(),
                "blocks": row.try_get::<Vec<String>, _>("blocks").unwrap_or_default(),
                "level": level,
                "fingerprint": row.try_get::<String, _>("fingerprint").ok(),
                "decided_by": row.try_get::<Uuid, _>("decided_by").ok(),
                "decided_by_name": row.try_get::<Option<String>, _>("decided_by_name").ok().flatten(),
                "decided_at": row.try_get::<DateTime<Utc>, _>("decided_at").ok(),
                "confirms_decision_id": confirms,
                "withdraws_decision_id": withdraws,
                "proposal_state": proposal_state,
            })
        })
        .collect())
}

async fn history_json(conn: &mut PgConnection, lead_id: Uuid) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT e.at, e.kind, e.level, e.points, e.patient_points, e.payer_points, e.triggers,
                  e.status, e.cause, e.actor, u.name AS actor_name,
                  u.role <> 'patient' AS actor_staff
           FROM lead_risk_events e
           LEFT JOIN users u ON u.id = e.actor
           WHERE e.lead_id = $1
           ORDER BY e.at, e.id"#,
    )
    .bind(lead_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .iter()
        .map(|row| {
            json!({
                "at": row.try_get::<DateTime<Utc>, _>("at").ok(),
                "kind": row.try_get::<String, _>("kind").ok(),
                "level": row.try_get::<Option<i16>, _>("level").ok().flatten(),
                "points": row.try_get::<Option<i32>, _>("points").ok().flatten(),
                "patient_points": row.try_get::<Option<i32>, _>("patient_points").ok().flatten(),
                "payer_points": row.try_get::<Option<i32>, _>("payer_points").ok().flatten(),
                "triggers": row.try_get::<Value, _>("triggers").unwrap_or_else(|_| json!([])),
                "status": row.try_get::<Option<String>, _>("status").ok().flatten(),
                "cause": row.try_get::<String, _>("cause").ok(),
                "actor": row.try_get::<Option<Uuid>, _>("actor").ok().flatten(),
                "actor_name": row.try_get::<Option<String>, _>("actor_name").ok().flatten(),
                "actor_staff": row.try_get::<Option<bool>, _>("actor_staff").ok().flatten(),
            })
        })
        .collect())
}

async fn assessment_json(
    conn: &mut PgConnection,
    lead_id: Uuid,
    auth: &AuthUser,
) -> Result<Value, sqlx::Error> {
    let config = store::load_config(conn).await?;
    let stored = store::load(conn, lead_id).await?;
    let started = stored.as_ref().is_some_and(Assessment::started);
    let inputs = risk::inputs::load(conn, lead_id).await?.unwrap_or_default();
    let names: Vec<(Uuid, String)> = super::lead_representatives::load(conn, lead_id)
        .await?
        .unwrap_or_default()
        .representation
        .representatives
        .iter()
        .map(|person| (person.id, person.name()))
        .collect();
    let preview = if started {
        Value::Null
    } else {
        let fired = risk::evaluate(&inputs, &config);
        let score = risk::score_fired(&fired, &config);
        let triggers = risk::merge(&[], &fired, Utc::now(), &[]).triggers;
        json!({
            "level": score.level,
            "points": score.points,
            "patient_points": score.patient_points,
            "payer_points": score.payer_points,
            "knockout": score.knockout,
            "triggers": triggers.iter().map(|trigger| trigger_json(trigger, &names)).collect::<Vec<_>>(),
        })
    };
    let answers = store::load_block_answers(conn, lead_id, &inputs, None).await?;
    let (triggers, level, requested) = match &stored {
        Some(assessment) if started => (
            assessment.triggers.clone(),
            assessment.score.level,
            assessment.requested_blocks.clone(),
        ),
        _ => (Vec::new(), 1, Vec::new()),
    };
    let question_preview = if started {
        Vec::new()
    } else {
        risk::country_preview_triggers(&inputs, &config)
    };
    let before_submit = !question_preview.is_empty();
    let question_triggers = if started {
        &triggers
    } else {
        &question_preview
    };
    let question_level = if started {
        level
    } else {
        risk::score(&question_preview, &config).level
    };
    let states = store::block_states(
        question_triggers,
        question_level,
        &requested,
        &config,
        &answers,
    );
    let blocks: Map<String, Value> = states
        .iter()
        .map(|(block, state)| (block.to_string(), json!(state)))
        .collect();
    let decisions = decisions_json(conn, lead_id).await?;
    let pending = decisions
        .iter()
        .find(|decision| decision["proposal_state"] == "pending")
        .map(|decision| {
            json!({
                "id": decision["id"],
                "decision": decision["decision"],
                "reason": decision["reason"],
                "blocks": decision["blocks"],
                "decided_by": decision["decided_by"],
                "decided_by_name": decision["decided_by_name"],
                "decided_at": decision["decided_at"],
            })
        });
    let history = history_json(conn, lead_id).await?;
    let reviewers = store::reviewer_counts(conn, &config).await?;
    let reviewer = store::is_reviewer(auth, &config);
    let review_notice = store::review_notice(conn, lead_id).await?;
    let can_confirm = reviewer && pending.is_some();
    let score = stored
        .as_ref()
        .map(|assessment| assessment.score)
        .unwrap_or_default();
    let uncounted_parents = uncounted_parents_json(conn, lead_id, &config, auth).await?;
    let follow_up_requested_at = store::follow_up_requested_at(conn, lead_id).await?;
    Ok(json!({
        "lead_id": lead_id,
        "uncounted_parents": uncounted_parents,
        "started_at": stored.as_ref().and_then(|assessment| assessment.started_at),
        "status": stored.as_ref().map(|assessment| assessment.status.clone()),
        "level": started.then_some(score.level),
        "points": started.then_some(score.points),
        "patient_points": started.then_some(score.patient_points),
        "payer_points": started.then_some(score.payer_points),
        "knockout": started && score.knockout,
        "triggers": triggers.iter().map(|trigger| trigger_json(trigger, &names)).collect::<Vec<_>>(),
        "blocks": blocks,
        "before_submit": before_submit,
        "representatives": answers.representatives.iter().filter(|person| person.country_questions).collect::<Vec<_>>(),
        "requested_blocks": requested,
        "follow_up_answered_at": stored.as_ref().and_then(|assessment| assessment.follow_up_answered_at),
        "follow_up_answered_by_staff": history
            .iter()
            .rev()
            .find(|event| event["kind"] == "follow_up_answered")
            .is_some_and(|event| event["actor_staff"] == json!(true)),
        "follow_up_requested_at": follow_up_requested_at,
        "review_notice": review_notice,
        "preview": preview,
        "decisions": decisions,
        "history": history,
        "pending_proposal": pending,
        "config_version": stored
            .as_ref()
            .map(|assessment| assessment.config_version)
            .unwrap_or(config.version),
        "can_decide": reviewer && started,
        "can_confirm": can_confirm,
        "can_withdraw": can_confirm,
        "can_restart": reviewer && !started,
        "four_eyes_required": false,
        "sanctions_confirmed": inputs.confirmed_hit_patient || inputs.confirmed_hit_payer,
        "reviewers_available": reviewers.total(),
        "reviewers_ceo": reviewers.ceo,
        "reviewers_deputies": reviewers.deputies,
    }))
}

async fn get_assessment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
) -> Response {
    if !lead_payer::may_view(&auth) {
        return forbidden();
    }
    let result = async {
        let mut tx = state.db.begin().await?;
        if !lead_exists(&mut tx, lead_id).await? {
            return Ok(None);
        }
        store::reassess(&mut tx, lead_id, Cause::Read, Some(auth.user_id)).await?;
        let value = assessment_json(&mut tx, lead_id, &auth).await?;
        tx.commit().await?;
        Ok::<_, sqlx::Error>(Some(value))
    }
    .await;
    match result {
        Ok(Some(value)) => Json(value).into_response(),
        Ok(None) => not_found(),
        Err(error) => database(error, "load assessment"),
    }
}

#[derive(Deserialize)]
struct DecisionRequest {
    decision: String,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    blocks: Vec<String>,
}

#[derive(Deserialize, Default)]
struct ReasonRequest {
    #[serde(default)]
    reason: Option<String>,
}

fn optional_reason(body: &[u8]) -> Option<String> {
    serde_json::from_slice::<ReasonRequest>(body)
        .ok()
        .and_then(|request| request.reason)
}

fn decision_error(refusal: DecisionError) -> Response {
    match refusal {
        DecisionError::NotStarted => error(
            StatusCode::CONFLICT,
            "assessment_not_started",
            "The assessment of this lead has not started",
        ),
        DecisionError::InvalidDecision => error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_decision",
            "Decision must be release, request_more or reject",
        ),
        DecisionError::BlocksRequired => error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "blocks_required",
            "Name the blocks (A–L) to request",
        ),
        DecisionError::ProposalPending => error(
            StatusCode::CONFLICT,
            "proposal_pending",
            "An earlier proposal waits: confirm or withdraw it first",
        ),
        DecisionError::ProposalNotPending => error(
            StatusCode::CONFLICT,
            "proposal_not_pending",
            "This proposal is no longer pending",
        ),
        DecisionError::AssessmentChanged => error(
            StatusCode::CONFLICT,
            "assessment_changed",
            "The assessment changed since the proposal; propose again",
        ),
        DecisionError::SanctionsConfirmed => error(
            StatusCode::CONFLICT,
            "sanctions_confirmed",
            "A confirmed sanctions match cannot be released",
        ),
        DecisionError::Database(failure) => database(failure, "decide"),
    }
}

async fn reviewer_or_forbidden(state: &AppState, auth: &AuthUser) -> Result<RiskConfig, Response> {
    let mut conn = state
        .db
        .acquire()
        .await
        .map_err(|error| database(error, "acquire"))?;
    let config = store::load_config(&mut conn)
        .await
        .map_err(|error| database(error, "load config"))?;
    if store::is_reviewer(auth, &config) {
        Ok(config)
    } else {
        Err(forbidden())
    }
}

async fn respond_with_assessment(
    state: &AppState,
    auth: &AuthUser,
    lead_id: Uuid,
    status: StatusCode,
) -> Response {
    let result = async {
        let mut conn = state.db.acquire().await?;
        assessment_json(&mut conn, lead_id, auth).await
    }
    .await;
    match result {
        Ok(value) => (status, Json(value)).into_response(),
        Err(error) => database(error, "load assessment"),
    }
}

async fn sync_risk_decision_work_center_task(
    db: &sqlx::PgPool,
    lead_id: Uuid,
    decision: &str,
    reason: &str,
    actor_id: Uuid,
) {
    const TITLE_PREFIX: &str = "Дозапрос по AML/риску:";
    if matches!(decision, "release" | "reject") {
        let _ = sqlx::query(
            r#"UPDATE tasks
               SET status = 'completed',
                   completed_at = COALESCE(completed_at, NOW()),
                   updated_at = NOW()
               WHERE lead_id = $1
                 AND deleted_at IS NULL
                 AND status IN ('open', 'in_progress', 'on_hold', 'review')
                 AND title LIKE 'Дозапрос по AML/риску:%'"#,
        )
        .bind(lead_id)
        .execute(db)
        .await;
        return;
    }
    if decision != "request_more" {
        return;
    }
    let Ok(Some(lead_row)) = sqlx::query(
        r#"SELECT NULLIF(BTRIM(CONCAT_WS(' ', first_name, last_name)), '') AS lead_name,
                  COALESCE(assigned_to, created_by) AS owner_id,
                  converted_patient_id
           FROM leads
           WHERE id = $1"#,
    )
    .bind(lead_id)
    .fetch_optional(db)
    .await
    else {
        return;
    };
    let lead_name: String = lead_row
        .try_get::<Option<String>, _>("lead_name")
        .ok()
        .flatten()
        .unwrap_or_else(|| "Лид".to_string());
    let assigned_to: Uuid = lead_row
        .try_get::<Option<Uuid>, _>("owner_id")
        .ok()
        .flatten()
        .unwrap_or(actor_id);
    let patient_id: Option<Uuid> = lead_row
        .try_get::<Option<Uuid>, _>("converted_patient_id")
        .ok()
        .flatten();
    let title = format!("{TITLE_PREFIX} {lead_name}");

    let existing_id = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT id
           FROM tasks
           WHERE lead_id = $1
             AND deleted_at IS NULL
             AND status IN ('open', 'in_progress', 'on_hold', 'review')
             AND title LIKE 'Дозапрос по AML/риску:%'
           ORDER BY created_at DESC
           LIMIT 1"#,
    )
    .bind(lead_id)
    .fetch_optional(db)
    .await
    .ok()
    .flatten();

    if let Some(task_id) = existing_id {
        let _ = sqlx::query(
            r#"UPDATE tasks
               SET title = $2,
                   description = $3,
                   priority = 'high',
                   updated_at = NOW()
               WHERE id = $1"#,
        )
        .bind(task_id)
        .bind(&title)
        .bind(reason)
        .execute(db)
        .await;
    } else {
        let _ = sqlx::query(
            r#"INSERT INTO tasks (
                   title, description, assigned_to, assigned_by, priority,
                   task_scope, task_kind, task_audience, lead_id, patient_id
               ) VALUES ($1, $2, $3, $4, 'high', 'general', 'task', 'internal', $5, $6)"#,
        )
        .bind(&title)
        .bind(reason)
        .bind(assigned_to)
        .bind(actor_id)
        .bind(lead_id)
        .bind(patient_id)
        .execute(db)
        .await;
    }
}

async fn post_decision(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    Json(body): Json<DecisionRequest>,
) -> Response {
    if let Err(response) = reviewer_or_forbidden(&state, &auth).await {
        return response;
    }
    let reason = body.reason.trim().to_string();
    let length = reason.chars().count();
    if !(cabinet::MIN_REASON_CHARS..=cabinet::MAX_REASON_CHARS).contains(&length) {
        return error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "reason_required",
            "A reason of at least 10 characters is required",
        );
    }
    if let Err(response) = super::leads::refuse_if_converted(&state.db, lead_id).await {
        return response;
    }
    let result = async {
        let mut tx = state.db.begin().await?;
        if !lead_exists(&mut tx, lead_id).await? {
            return Ok(Err(not_found()));
        }
        let outcome = match store::decide(
            &mut tx,
            lead_id,
            body.decision.trim(),
            &reason,
            &body.blocks,
            auth.user_id,
        )
        .await
        {
            Ok(outcome) => outcome,
            Err(DecisionError::Database(error)) => return Err(error),
            Err(other) => return Ok(Err(decision_error(other))),
        };
        tx.commit().await?;
        Ok::<_, sqlx::Error>(Ok(outcome))
    }
    .await;
    match result {
        Ok(Ok(outcome)) => {
            sync_risk_decision_work_center_task(
                &state.db,
                lead_id,
                body.decision.trim(),
                &reason,
                auth.user_id,
            )
            .await;
            crate::realtime::publish_lead_event(
                &state,
                Some(auth.user_id),
                "lead.updated",
                lead_id,
                json!({ "risk_assessment": true }),
            )
            .await;
            tracing::info!(decision_id = %outcome.id, %lead_id, "lead risk decision");
            respond_with_assessment(&state, &auth, lead_id, StatusCode::CREATED).await
        }
        Ok(Err(response)) => response,
        Err(error) => database(error, "decide"),
    }
}

async fn proposal_action(
    state: &AppState,
    auth: &AuthUser,
    lead_id: Uuid,
    decision_id: Uuid,
    reason: Option<String>,
    confirm: bool,
) -> Response {
    if let Err(response) = reviewer_or_forbidden(state, auth).await {
        return response;
    }
    let result = async {
        let mut tx = state.db.begin().await?;
        let outcome = if confirm {
            store::confirm(
                &mut tx,
                lead_id,
                decision_id,
                reason.as_deref(),
                auth.user_id,
            )
            .await
        } else {
            store::withdraw(
                &mut tx,
                lead_id,
                decision_id,
                reason.as_deref(),
                auth.user_id,
            )
            .await
        };
        match outcome {
            Ok(_) => {}
            Err(DecisionError::Database(error)) => return Err(error),
            Err(other) => return Ok(Err(decision_error(other))),
        }
        tx.commit().await?;
        Ok::<_, sqlx::Error>(Ok(()))
    }
    .await;
    match result {
        Ok(Ok(())) => {
            crate::realtime::publish_lead_event(
                state,
                Some(auth.user_id),
                "lead.updated",
                lead_id,
                json!({ "risk_assessment": true }),
            )
            .await;
            respond_with_assessment(state, auth, lead_id, StatusCode::OK).await
        }
        Ok(Err(response)) => response,
        Err(error) => database(error, "proposal"),
    }
}

async fn confirm_decision(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((lead_id, decision_id)): Path<(Uuid, Uuid)>,
    body: axum::body::Bytes,
) -> Response {
    proposal_action(
        &state,
        &auth,
        lead_id,
        decision_id,
        optional_reason(&body),
        true,
    )
    .await
}

async fn withdraw_decision(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((lead_id, decision_id)): Path<(Uuid, Uuid)>,
    body: axum::body::Bytes,
) -> Response {
    proposal_action(
        &state,
        &auth,
        lead_id,
        decision_id,
        optional_reason(&body),
        false,
    )
    .await
}

pub(crate) fn listed_countries(
    parent: &risk::inputs::UncountedParent,
    config: &RiskConfig,
) -> Vec<String> {
    let mut codes: Vec<String> = parent
        .citizenships
        .iter()
        .chain(parent.residences.iter())
        .filter(|value| config.list_of(value).is_some())
        .filter_map(|value| risk::country_value_code(value))
        .collect();
    codes.sort();
    codes.dedup();
    codes
}

pub(crate) async fn unacknowledged_uncounted_parents(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Vec<String>, sqlx::Error> {
    let parents = risk::inputs::uncounted_parents(conn, lead_id).await?;
    if parents.is_empty() {
        return Ok(Vec::new());
    }
    let config = store::load_config(conn).await?;
    let mut waiting = Vec::new();
    for parent in &parents {
        let countries = listed_countries(parent, &config);
        if countries.is_empty() {
            continue;
        }
        let acknowledged: bool = sqlx::query_scalar(
            r#"SELECT EXISTS (
                   SELECT 1 FROM lead_uncounted_parent_acknowledgements a
                   WHERE a.lead_id = $1 AND a.representative_id = $2 AND a.countries = $3
               )"#,
        )
        .bind(lead_id)
        .bind(parent.id)
        .bind(&countries)
        .fetch_one(&mut *conn)
        .await?;
        if !acknowledged {
            waiting.push(parent.name.clone());
        }
    }
    Ok(waiting)
}

fn may_acknowledge(auth: &AuthUser, config: &RiskConfig) -> bool {
    matches!(auth.role, Role::Ceo | Role::Sales) || store::is_reviewer(auth, config)
}

async fn uncounted_parents_json(
    conn: &mut PgConnection,
    lead_id: Uuid,
    config: &RiskConfig,
    auth: &AuthUser,
) -> Result<Vec<Value>, sqlx::Error> {
    let parents = risk::inputs::uncounted_parents(conn, lead_id).await?;
    let mut out = Vec::new();
    for parent in &parents {
        let countries = listed_countries(parent, config);
        if countries.is_empty() {
            continue;
        }
        let acknowledged = sqlx::query(
            r#"SELECT a.acknowledged_at,
                      u.name AS name
               FROM lead_uncounted_parent_acknowledgements a
               LEFT JOIN users u ON u.id = a.acknowledged_by
               WHERE a.lead_id = $1 AND a.representative_id = $2 AND a.countries = $3
               ORDER BY a.acknowledged_at DESC
               LIMIT 1"#,
        )
        .bind(lead_id)
        .bind(parent.id)
        .bind(&countries)
        .fetch_optional(&mut *conn)
        .await?;
        out.push(json!({
            "representative_id": parent.id,
            "name": parent.name,
            "countries": countries,
            "acknowledged_at": acknowledged
                .as_ref()
                .and_then(|row| row.try_get::<DateTime<Utc>, _>("acknowledged_at").ok()),
            "acknowledged_by_name": acknowledged
                .as_ref()
                .and_then(|row| row.try_get::<Option<String>, _>("name").ok().flatten()),
            "can_acknowledge": may_acknowledge(auth, config),
        }));
    }
    Ok(out)
}

async fn acknowledge_uncounted_parent(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((lead_id, representative_id)): Path<(Uuid, Uuid)>,
) -> Response {
    if !lead_payer::may_view(&auth) {
        return forbidden();
    }
    if let Err(response) = super::leads::refuse_if_converted(&state.db, lead_id).await {
        return response;
    }
    let result = async {
        let mut tx = state.db.begin().await?;
        let config = store::load_config(&mut tx).await?;
        if !may_acknowledge(&auth, &config) {
            return Ok(Err(forbidden()));
        }
        let parents = risk::inputs::uncounted_parents(&mut tx, lead_id).await?;
        let Some(countries) = parents
            .iter()
            .find(|parent| parent.id == representative_id)
            .map(|parent| listed_countries(parent, &config))
            .filter(|countries| !countries.is_empty())
        else {
            return Ok(Err(not_found()));
        };
        sqlx::query(
            r#"INSERT INTO lead_uncounted_parent_acknowledgements
                   (lead_id, representative_id, countries, acknowledged_by)
               VALUES ($1, $2, $3, $4)"#,
        )
        .bind(lead_id)
        .bind(representative_id)
        .bind(&countries)
        .bind(auth.user_id)
        .execute(&mut *tx)
        .await?;
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "lead_uncounted_parent_acknowledged",
                Some(auth.user_id),
                "lead",
                Some(lead_id),
                json!({ "representative_id": representative_id, "countries": countries }),
            ),
        )
        .await?;
        tx.commit().await?;
        Ok::<_, sqlx::Error>(Ok(()))
    }
    .await;
    match result {
        Ok(Ok(())) => respond_with_assessment(&state, &auth, lead_id, StatusCode::OK).await,
        Ok(Err(response)) => response,
        Err(error) => database(error, "acknowledge parent"),
    }
}

async fn restart_assessment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
) -> Response {
    if let Err(response) = reviewer_or_forbidden(&state, &auth).await {
        return response;
    }
    if let Err(response) = super::leads::refuse_if_converted(&state.db, lead_id).await {
        return response;
    }
    let result = async {
        let mut tx = state.db.begin().await?;
        let started =
            store::start(&mut tx, lead_id, Cause::Staff, Some(auth.user_id), true).await?;
        tx.commit().await?;
        Ok::<_, sqlx::Error>(started.is_some())
    }
    .await;
    match result {
        Ok(true) => respond_with_assessment(&state, &auth, lead_id, StatusCode::OK).await,
        Ok(false) => not_found(),
        Err(error) => database(error, "restart"),
    }
}

#[derive(Debug, Default, Clone, PartialEq)]
struct IdentityData {
    document_type: Option<Option<String>>,
    document_number: Option<Option<String>>,
    issuing_authority: Option<Option<String>>,
    issuing_country: Option<Option<String>>,
    issued_on: Option<Option<NaiveDate>>,
    valid_until: Option<Option<NaiveDate>>,
    unreadable: Option<bool>,
}

const IDENTITY_KEYS: [&str; 7] = [
    "id_document_type",
    "id_document_number",
    "id_issuing_authority",
    "id_issuing_country",
    "id_issued_on",
    "id_valid_until",
    "id_document_unreadable",
];

fn invalid(field: &str, message: &str) -> Response {
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({ "error": "invalid_field", "code": "invalid_field", "field": field, "message": message })),
    )
        .into_response()
}

fn parse_identity_data(body: &Value, today: NaiveDate) -> Result<IdentityData, Response> {
    let Some(object) = body.as_object() else {
        return Err(invalid("body", "A JSON object is expected"));
    };
    if let Some(unknown) = object
        .keys()
        .find(|key| !IDENTITY_KEYS.contains(&key.as_str()))
    {
        return Err(invalid(unknown, "Unknown field"));
    }
    let text = |key: &'static str, max: usize| -> Result<Option<Option<String>>, Response> {
        match object.get(key) {
            None => Ok(None),
            Some(Value::Null) => Ok(Some(None)),
            Some(Value::String(value)) => {
                let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
                if value.chars().count() > max {
                    return Err(invalid(key, "Too long"));
                }
                Ok(Some((!value.is_empty()).then_some(value)))
            }
            Some(_) => Err(invalid(key, "A text is expected")),
        }
    };
    let date = |key: &'static str| -> Result<Option<Option<NaiveDate>>, Response> {
        match text(key, 10)? {
            None => Ok(None),
            Some(None) => Ok(Some(None)),
            Some(Some(value)) => NaiveDate::parse_from_str(&value, "%Y-%m-%d")
                .map(|date| Some(Some(date)))
                .map_err(|_| invalid(key, "Use YYYY-MM-DD")),
        }
    };
    let document_type = text("id_document_type", 40)?;
    if let Some(Some(kind)) = &document_type
        && !crate::routes::lead_portal_intake::ID_DOCUMENT_TYPE_VALUES.contains(&kind.as_str())
    {
        return Err(invalid("id_document_type", "Not one of the document types"));
    }
    let issuing_country = match text("id_issuing_country", 100)? {
        Some(Some(value)) => Some(
            identity_document::issuing_country(&value, "id_issuing_country")
                .map_err(FieldError::into_response)?,
        ),
        other => other,
    };
    let document_number = match text("id_document_number", 60)? {
        Some(Some(value)) => Some(
            identity_document::document_number(&value, "id_document_number")
                .map_err(FieldError::into_response)?,
        ),
        other => other,
    };
    let issued_on = date("id_issued_on")?;
    if let Some(Some(issued)) = issued_on {
        identity_document::check_dates(Some(issued), None, None, today)
            .map_err(FieldError::into_response)?;
    }
    let unreadable = match object.get("id_document_unreadable") {
        None => None,
        Some(Value::Bool(value)) => Some(*value),
        Some(Value::Null) => Some(false),
        Some(_) => {
            return Err(invalid(
                "id_document_unreadable",
                "true or false is expected",
            ));
        }
    };
    Ok(IdentityData {
        document_type,
        document_number,
        issuing_authority: text("id_issuing_authority", 200)?,
        issuing_country,
        issued_on,
        valid_until: date("id_valid_until")?,
        unreadable,
    })
}

const IDENTITY_SELECT: &str = r#"x.id_document_type, x.id_document_number, x.id_issuing_authority,
     x.id_issuing_country, x.id_issued_on, x.id_valid_until, x.id_document_unreadable,
     x.id_data_entered_by, u.name AS id_data_entered_by_name, x.id_data_entered_at"#;

fn identity_json(row: &sqlx::postgres::PgRow) -> Value {
    let text = |column: &str| row.try_get::<Option<String>, _>(column).ok().flatten();
    let date = |column: &str| {
        row.try_get::<Option<NaiveDate>, _>(column)
            .ok()
            .flatten()
            .map(|date| date.format("%Y-%m-%d").to_string())
    };
    json!({
        "id_document_type": text("id_document_type"),
        "id_document_number": text("id_document_number"),
        "id_issuing_authority": text("id_issuing_authority"),
        "id_issuing_country": text("id_issuing_country"),
        "id_issued_on": date("id_issued_on"),
        "id_valid_until": date("id_valid_until"),
        "id_document_unreadable": row.try_get::<bool, _>("id_document_unreadable").unwrap_or(false),
        "id_data_entered_by": row.try_get::<Option<Uuid>, _>("id_data_entered_by").ok().flatten(),
        "id_data_entered_by_name": text("id_data_entered_by_name"),
        "id_data_entered_at": row.try_get::<Option<DateTime<Utc>>, _>("id_data_entered_at").ok().flatten(),
    })
}

async fn get_identity_data(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
) -> Response {
    if !lead_payer::may_view(&auth) {
        return forbidden();
    }
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT {IDENTITY_SELECT}
           FROM leads l
           LEFT JOIN lead_gwg_declarations x ON x.lead_id = l.id
           LEFT JOIN users u ON u.id = x.id_data_entered_by
           WHERE l.id = $1"#
    )))
    .bind(lead_id)
    .fetch_optional(&state.db)
    .await;
    match row {
        Ok(Some(row)) => Json(identity_json(&row)).into_response(),
        Ok(None) => not_found(),
        Err(error) => database(error, "load identity data"),
    }
}

fn changed_identity_keys(data: &IdentityData) -> Vec<&'static str> {
    [
        ("id_document_type", data.document_type.is_some()),
        ("id_document_number", data.document_number.is_some()),
        ("id_issuing_authority", data.issuing_authority.is_some()),
        ("id_issuing_country", data.issuing_country.is_some()),
        ("id_issued_on", data.issued_on.is_some()),
        ("id_valid_until", data.valid_until.is_some()),
        ("id_document_unreadable", data.unreadable.is_some()),
    ]
    .into_iter()
    .filter_map(|(key, sent)| sent.then_some(key))
    .collect()
}

async fn put_identity_data(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(response) = auth.require_capability(Capability::LeadsEdit) {
        return response;
    }
    let today = crate::app_time::today();
    let data = match parse_identity_data(&body, today) {
        Ok(data) => data,
        Err(response) => return response,
    };
    if let Err(response) = super::leads::refuse_if_converted(&state.db, lead_id).await {
        return response;
    }
    let fields = changed_identity_keys(&data);
    let result = async {
        let mut tx = state.db.begin().await?;
        if !lock_identity_lead(&mut tx, lead_id).await? {
            return Ok(Stored::NotFound);
        }
        sqlx::query(
            r#"INSERT INTO lead_gwg_declarations (lead_id) VALUES ($1)
               ON CONFLICT (lead_id) DO NOTHING"#,
        )
        .bind(lead_id)
        .execute(&mut *tx)
        .await?;
        let stored = sqlx::query(
            r#"SELECT g.id_issued_on, g.id_valid_until, l.date_of_birth
               FROM lead_gwg_declarations g JOIN leads l ON l.id = g.lead_id
               WHERE g.lead_id = $1"#,
        )
        .bind(lead_id)
        .fetch_one(&mut *tx)
        .await?;
        if let Err(invalid) = merged_dates_check(
            &data,
            stored.try_get("id_issued_on")?,
            stored.try_get("id_valid_until")?,
            stored.try_get("date_of_birth")?,
            today,
        ) {
            return Ok(Stored::Invalid(invalid));
        }
        sqlx::query(
            r#"UPDATE lead_gwg_declarations SET
                   id_document_type = CASE WHEN $2 THEN $3 ELSE id_document_type END,
                   id_document_number = CASE WHEN $4 THEN $5 ELSE id_document_number END,
                   id_issuing_authority = CASE WHEN $6 THEN $7 ELSE id_issuing_authority END,
                   id_issuing_country = CASE WHEN $8 THEN $9 ELSE id_issuing_country END,
                   id_issued_on = CASE WHEN $10 THEN $11 ELSE id_issued_on END,
                   id_valid_until = CASE WHEN $12 THEN $13 ELSE id_valid_until END,
                   id_document_unreadable = COALESCE($14, id_document_unreadable),
                   id_data_entered_by = $15,
                   -- The data were taken from the copies uploaded so far, so
                   -- the entry is never dated before the latest of them: the
                   -- cabinet keeps a copy that is in use (`created_at <=
                   -- id_data_entered_at`), and the uploads' times run on the
                   -- portal's monotonic clock, which may be a step ahead.
                   id_data_entered_at = GREATEST(
                       clock_timestamp(),
                       (SELECT max(u.created_at) FROM lead_portal_uploads u
                        WHERE u.lead_id = $1 AND u.kind = 'identity'
                          AND u.withdrawn_at IS NULL))
               WHERE lead_id = $1"#,
        )
        .bind(lead_id)
        .bind(data.document_type.is_some())
        .bind(data.document_type.clone().flatten())
        .bind(data.document_number.is_some())
        .bind(data.document_number.clone().flatten())
        .bind(data.issuing_authority.is_some())
        .bind(data.issuing_authority.clone().flatten())
        .bind(data.issuing_country.is_some())
        .bind(data.issuing_country.clone().flatten())
        .bind(data.issued_on.is_some())
        .bind(data.issued_on.flatten())
        .bind(data.valid_until.is_some())
        .bind(data.valid_until.flatten())
        .bind(data.unreadable)
        .bind(auth.user_id)
        .execute(&mut *tx)
        .await?;
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "lead_identity_document_data_updated",
                Some(auth.user_id),
                "lead",
                Some(lead_id),
                json!({ "fields": fields }),
            ),
        )
        .await?;
        store::reassess(&mut tx, lead_id, Cause::Staff, Some(auth.user_id)).await?;
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            r#"SELECT {IDENTITY_SELECT}
               FROM lead_gwg_declarations x
               LEFT JOIN users u ON u.id = x.id_data_entered_by
               WHERE x.lead_id = $1"#
        )))
        .bind(lead_id)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok::<_, sqlx::Error>(Stored::Saved(identity_json(&row)))
    }
    .await;
    match result {
        Ok(Stored::Saved(value)) => {
            crate::realtime::publish_lead_event(
                &state,
                Some(auth.user_id),
                "lead.updated",
                lead_id,
                json!({ "identity_document_data": true }),
            )
            .await;
            Json(value).into_response()
        }
        Ok(Stored::Invalid(invalid)) => invalid.into_response(),
        Ok(Stored::NotFound) => not_found(),
        Err(error) => database(error, "store identity data"),
    }
}

enum Stored {
    Saved(Value),
    NotFound,
    Invalid(FieldError),
}

fn merged_dates_check(
    data: &IdentityData,
    stored_issued_on: Option<NaiveDate>,
    stored_valid_until: Option<NaiveDate>,
    birth: Option<NaiveDate>,
    today: NaiveDate,
) -> Result<(), FieldError> {
    identity_document::check_dates(
        data.issued_on.unwrap_or(stored_issued_on),
        data.valid_until.unwrap_or(stored_valid_until),
        birth,
        today,
    )
}

async fn put_representative_identity_data(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((lead_id, representative_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(response) = auth.require_capability(Capability::LeadsEdit) {
        return response;
    }
    let today = crate::app_time::today();
    let data = match parse_identity_data(&body, today) {
        Ok(data) => data,
        Err(response) => return response,
    };
    if let Err(response) = super::leads::refuse_if_converted(&state.db, lead_id).await {
        return response;
    }
    let fields = changed_identity_keys(&data);
    let result = async {
        let mut tx = state.db.begin().await?;
        if !lock_identity_lead(&mut tx, lead_id).await? {
            return Ok(Stored::NotFound);
        }
        if !crate::routes::lead_representatives::ensure_row_for_upload(
            &mut tx,
            lead_id,
            representative_id,
            auth.user_id,
        )
        .await?
        {
            return Ok(Stored::NotFound);
        }
        let birth = crate::routes::lead_representatives::load(&mut tx, lead_id)
            .await?
            .and_then(|loaded| {
                loaded
                    .representation
                    .find(representative_id)
                    .and_then(|person| person.date_of_birth)
            });
        let stored = sqlx::query(
            r#"SELECT id_issued_on, id_valid_until FROM lead_representatives
               WHERE lead_id = $1 AND contact_id = $2"#,
        )
        .bind(lead_id)
        .bind(representative_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(stored) = stored else {
            return Ok(Stored::NotFound);
        };
        if let Err(invalid) = merged_dates_check(
            &data,
            stored.try_get("id_issued_on")?,
            stored.try_get("id_valid_until")?,
            birth,
            today,
        ) {
            return Ok(Stored::Invalid(invalid));
        }
        let updated = sqlx::query(
            r#"UPDATE lead_representatives SET
                   id_document_type = CASE WHEN $3 THEN $4 ELSE id_document_type END,
                   id_document_number = CASE WHEN $5 THEN $6 ELSE id_document_number END,
                   id_issuing_authority = CASE WHEN $7 THEN $8 ELSE id_issuing_authority END,
                   id_issuing_country = CASE WHEN $9 THEN $10 ELSE id_issuing_country END,
                   id_issued_on = CASE WHEN $11 THEN $12 ELSE id_issued_on END,
                   id_valid_until = CASE WHEN $13 THEN $14 ELSE id_valid_until END,
                   id_document_unreadable = COALESCE($15, id_document_unreadable),
                   id_data_entered_by = $16,
                   -- Never before the latest copy of this representative's
                   -- document (see the patient's variant above).
                   id_data_entered_at = GREATEST(
                       clock_timestamp(),
                       (SELECT max(u.created_at) FROM lead_portal_uploads u
                        WHERE u.lead_id = $1 AND u.kind = 'representative_identity'
                          AND u.representative_id = $2 AND u.withdrawn_at IS NULL)),
                   updated_by = $16,
                   updated_at = now()
               WHERE lead_id = $1 AND contact_id = $2"#,
        )
        .bind(lead_id)
        .bind(representative_id)
        .bind(data.document_type.is_some())
        .bind(data.document_type.clone().flatten())
        .bind(data.document_number.is_some())
        .bind(data.document_number.clone().flatten())
        .bind(data.issuing_authority.is_some())
        .bind(data.issuing_authority.clone().flatten())
        .bind(data.issuing_country.is_some())
        .bind(data.issuing_country.clone().flatten())
        .bind(data.issued_on.is_some())
        .bind(data.issued_on.flatten())
        .bind(data.valid_until.is_some())
        .bind(data.valid_until.flatten())
        .bind(data.unreadable)
        .bind(auth.user_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if updated == 0 {
            return Ok(Stored::NotFound);
        }
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "lead_representative_identity_document_data_updated",
                Some(auth.user_id),
                "lead",
                Some(lead_id),
                json!({ "representative_id": representative_id, "fields": fields }),
            ),
        )
        .await?;
        store::reassess(&mut tx, lead_id, Cause::Staff, Some(auth.user_id)).await?;
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            r#"SELECT {IDENTITY_SELECT}
               FROM lead_representatives x
               LEFT JOIN users u ON u.id = x.id_data_entered_by
               WHERE x.lead_id = $1 AND x.contact_id = $2"#
        )))
        .bind(lead_id)
        .bind(representative_id)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok::<_, sqlx::Error>(Stored::Saved(identity_json(&row)))
    }
    .await;
    match result {
        Ok(Stored::Saved(value)) => Json(value).into_response(),
        Ok(Stored::Invalid(invalid)) => invalid.into_response(),
        Ok(Stored::NotFound) => error(
            StatusCode::NOT_FOUND,
            "not_found",
            "Representative not found",
        ),
        Err(error) => database(error, "store representative identity data"),
    }
}

async fn eligible_reviewers(conn: &mut PgConnection) -> Result<Vec<Value>, sqlx::Error> {
    let rows = sqlx::query("SELECT id, name, role FROM users WHERE is_active ORDER BY name, id")
        .fetch_all(&mut *conn)
        .await?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let role_text: String = row.try_get("role").ok()?;
            let role: gmed_domain::role::Role =
                serde_json::from_value(json!(role_text.clone())).ok()?;
            (store::reviewer_role_eligible(role) && !role.can(Capability::RiskReview)).then(|| {
                json!({
                    "id": row.try_get::<Uuid, _>("id").ok(),
                    "name": row.try_get::<String, _>("name").ok(),
                    "role": role_text,
                })
            })
        })
        .collect())
}

async fn config_json(conn: &mut PgConnection) -> Result<Value, sqlx::Error> {
    let config = store::load_config(conn).await?;
    let mut value = serde_json::to_value(&config).unwrap_or_else(|_| json!({}));
    value["eligible_reviewers"] = json!(eligible_reviewers(conn).await?);
    let reviewers = store::reviewer_counts(conn, &config).await?;
    value["reviewers_available"] = json!(reviewers.total());
    value["reviewers_ceo"] = json!(reviewers.ceo);
    value["reviewers_deputies"] = json!(reviewers.deputies);
    Ok(value)
}

async fn get_config(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> Response {
    if let Err(response) = reviewer_or_forbidden(&state, &auth).await {
        return response;
    }
    let result = async {
        let mut conn = state.db.acquire().await?;
        config_json(&mut conn).await
    }
    .await;
    match result {
        Ok(value) => Json(value).into_response(),
        Err(error) => database(error, "load config"),
    }
}

pub(crate) fn country_lists_json(config: &RiskConfig) -> Value {
    json!({
        "version": config.version,
        "high_risk": config.list_1,
        "blacklist": config.list_2,
    })
}

async fn get_country_lists(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> Response {
    if !lead_payer::may_view(&auth) {
        return forbidden();
    }
    let result = async {
        let mut conn = state.db.acquire().await?;
        store::load_config(&mut conn).await
    }
    .await;
    match result {
        Ok(config) => Json(country_lists_json(&config)).into_response(),
        Err(error) => database(error, "load country lists"),
    }
}

async fn put_config(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(response) = auth.require_capability(Capability::SanctionsReview) {
        return response;
    }
    let mut body = body;
    if let Some(object) = body.as_object_mut() {
        object.remove("eligible_reviewers");
        object.remove("reviewers_available");
        object.remove("reviewers_ceo");
        object.remove("reviewers_deputies");
        object.entry("version").or_insert(json!(1));
    }
    let config: RiskConfig = match serde_json::from_value(body) {
        Ok(config) => config,
        Err(_) => return invalid("body", "The configuration could not be read"),
    };
    let mut config = match config.validated() {
        Ok(config) => config,
        Err(error) => return invalid(error.field, error.message),
    };
    let result = async {
        let mut tx = state.db.begin().await?;
        if !config.reviewers.is_empty() {
            let rows = sqlx::query("SELECT id, role FROM users WHERE id = ANY($1) AND is_active")
                .bind(&config.reviewers)
                .fetch_all(&mut *tx)
                .await?;
            let eligible = rows
                .iter()
                .filter(|row| {
                    row.try_get::<String, _>("role")
                        .ok()
                        .and_then(|role| serde_json::from_value::<gmed_domain::role::Role>(json!(role)).ok())
                        .is_some_and(store::reviewer_role_eligible)
                })
                .count();
            if eligible != config.reviewers.len() {
                return Ok(Err(invalid(
                    "reviewers",
                    "Reviewers must be active staff with lead access (not Sales, CEO Assistant or interpreters)",
                )));
            }
        }
        let previous = store::load_config(&mut tx).await?;
        config.version = previous.version + 1;
        sqlx::query(
            r#"INSERT INTO system_settings (key, value, description, updated_by, updated_at)
               VALUES ($1, $2, $3, $4, now())
               ON CONFLICT (key) DO UPDATE
               SET value = EXCLUDED.value, updated_by = EXCLUDED.updated_by, updated_at = now()"#,
        )
        .bind(risk::CONFIG_SETTING)
        .bind(serde_json::to_value(&config).unwrap_or_else(|_| json!({})))
        .bind("Risk assessment of leads: country lists, points, thresholds, level bounds, reviewers; CEO only")
        .bind(auth.user_id)
        .execute(&mut *tx)
        .await?;
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "risk_config_updated",
                Some(auth.user_id),
                "system_settings",
                None,
                json!({
                    "key": risk::CONFIG_SETTING,
                    "previous_version": previous.version,
                    "version": config.version,
                    "previous": serde_json::to_value(&previous).unwrap_or(Value::Null),
                    "value": serde_json::to_value(&config).unwrap_or(Value::Null),
                }),
            ),
        )
        .await?;
        let value = config_json(&mut tx).await?;
        tx.commit().await?;
        Ok::<_, sqlx::Error>(Ok(value))
    }
    .await;
    match result {
        Ok(Ok(value)) => Json(value).into_response(),
        Ok(Err(response)) => response,
        Err(error) => database(error, "store config"),
    }
}

async fn review_queue(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> Response {
    if let Err(response) = reviewer_or_forbidden(&state, &auth).await {
        return response;
    }
    let rows = sqlx::query(
        r#"SELECT a.lead_id, a.status, a.level, a.points, a.knockout, a.updated_at,
                  l.first_name, l.last_name,
                  COALESCE(
                      (SELECT max(e.at) FROM lead_risk_events e
                       WHERE e.lead_id = a.lead_id AND e.status = a.status
                         AND e.kind IN ('status', 'started')),
                      a.updated_at
                  ) AS since,
                  p.id AS proposal_id, p.decision AS proposal_decision,
                  p.decided_at AS proposal_at, pu.name AS proposal_by_name
           FROM lead_risk_assessments a
           JOIN leads l ON l.id = a.lead_id
           LEFT JOIN LATERAL (
               SELECT d.id, d.decision, d.decided_at, d.decided_by
               FROM lead_risk_decisions d
               WHERE d.lead_id = a.lead_id AND d.level = 3
                 AND d.decision IN ('release', 'reject')
                 AND d.four_eyes IS NOT FALSE
                 AND d.confirms_decision_id IS NULL AND d.withdraws_decision_id IS NULL
                 AND NOT EXISTS (
                     SELECT 1 FROM lead_risk_decisions r
                     WHERE r.confirms_decision_id = d.id OR r.withdraws_decision_id = d.id
                 )
               ORDER BY d.decided_at DESC
               LIMIT 1
           ) p ON true
           LEFT JOIN users pu ON pu.id = p.decided_by
           WHERE a.status IN ('review_required', 'proposed', 'awaiting_answers')
             -- Only open leads (DEV QA 2026-10-25, F-F9: a converted lead
             -- stayed "waiting for answers"): a converted, archived or
             -- deleted lead waits for nobody.
             AND l.qualification_status NOT IN ('converted', 'archived', 'deleted')
             AND l.converted_patient_id IS NULL
           ORDER BY since, a.lead_id"#,
    )
    .fetch_all(&state.db)
    .await;
    match rows {
        Ok(rows) => {
            let items: Vec<Value> = rows
                .iter()
                .map(|row| {
                    let name = [
                        row.try_get::<Option<String>, _>("first_name").ok().flatten(),
                        row.try_get::<Option<String>, _>("last_name").ok().flatten(),
                    ]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" ");
                    let proposal_id: Option<Uuid> = row.try_get("proposal_id").ok().flatten();
                    json!({
                        "lead_id": row.try_get::<Uuid, _>("lead_id").ok(),
                        "name": name,
                        "status": row.try_get::<String, _>("status").ok(),
                        "level": row.try_get::<i16, _>("level").ok(),
                        "points": row.try_get::<i32, _>("points").ok(),
                        "knockout": row.try_get::<bool, _>("knockout").unwrap_or(false),
                        "since": row.try_get::<DateTime<Utc>, _>("since").ok(),
                        "pending_proposal": proposal_id.map(|id| json!({
                            "id": id,
                            "decision": row.try_get::<Option<String>, _>("proposal_decision").ok().flatten(),
                            "decided_at": row.try_get::<Option<DateTime<Utc>>, _>("proposal_at").ok().flatten(),
                            "decided_by_name": row.try_get::<Option<String>, _>("proposal_by_name").ok().flatten(),
                        })),
                    })
                })
                .collect();
            Json(json!({ "items": items })).into_response()
        }
        Err(error) => database(error, "load review queue"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 10, 7).unwrap()
    }

    #[test]
    fn staff_identity_data_accept_past_validity_but_not_future_issue() {
        let data = parse_identity_data(
            &json!({
                "id_document_type": "passport",
                "id_document_number": " AB 123 ",
                "id_issuing_country": "ua",
                "id_valid_until": "2020-01-31",
                "id_document_unreadable": true,
            }),
            today(),
        )
        .unwrap();
        assert_eq!(data.document_number, Some(Some("AB 123".into())));
        assert_eq!(data.issuing_country, Some(Some("UA".into())));
        assert_eq!(data.valid_until, Some(NaiveDate::from_ymd_opt(2020, 1, 31)));
        assert_eq!(data.unreadable, Some(true));
        assert_eq!(data.issued_on, None);
        assert_eq!(
            changed_identity_keys(&data),
            [
                "id_document_type",
                "id_document_number",
                "id_issuing_country",
                "id_valid_until",
                "id_document_unreadable"
            ]
        );
        assert!(parse_identity_data(&json!({ "id_issued_on": "2026-10-08" }), today()).is_err());
        assert!(parse_identity_data(&json!({ "id_document_type": "visa" }), today()).is_err());
        assert!(parse_identity_data(&json!({ "first_name": "Anna" }), today()).is_err());
        assert!(parse_identity_data(&json!({ "id_valid_until": "31.01.2020" }), today()).is_err());
    }

    async fn refused(body: Value) -> (StatusCode, String) {
        let response = parse_identity_data(&body, today()).unwrap_err();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        (
            status,
            format!(
                "{}:{}",
                value["code"].as_str().unwrap_or_default(),
                value["field"].as_str().unwrap_or_default()
            ),
        )
    }

    #[tokio::test]
    async fn staff_identity_data_are_normalised_and_refused_with_field_codes() {
        let data = parse_identity_data(
            &json!({ "id_document_number": "  fa  1234567 ", "id_issuing_country": "Ukraine" }),
            today(),
        )
        .unwrap();
        assert_eq!(data.document_number, Some(Some("FA 1234567".into())));
        assert_eq!(data.issuing_country, Some(Some("UA".into())));
        assert_eq!(
            refused(json!({ "id_document_number": "AB1" })).await,
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                "id_document_number_too_short:id_document_number".into()
            )
        );
        assert_eq!(
            refused(json!({ "id_document_number": "AB/12345" })).await.1,
            "id_document_number_invalid:id_document_number"
        );
        assert_eq!(
            refused(json!({ "id_issuing_country": "Atlantis" })).await.1,
            "id_issuing_country_invalid:id_issuing_country"
        );
        assert_eq!(
            refused(json!({ "id_issued_on": "2026-10-08" })).await.1,
            "id_issued_on_future:id_issued_on"
        );
        assert_eq!(
            parse_identity_data(&json!({ "id_document_number": "   " }), today())
                .unwrap()
                .document_number,
            Some(None)
        );
    }

    #[test]
    fn staff_identity_dates_are_checked_with_the_stored_ones_and_the_birth() {
        let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d);
        let only_valid =
            parse_identity_data(&json!({ "id_valid_until": "2019-12-31" }), today()).unwrap();
        let refused =
            merged_dates_check(&only_valid, day(2020, 1, 1), None, None, today()).unwrap_err();
        assert_eq!(
            (refused.code, refused.field),
            ("id_valid_until_before_issue", "id_valid_until")
        );
        let cleared = parse_identity_data(
            &json!({ "id_issued_on": null, "id_valid_until": "2019-12-31" }),
            today(),
        )
        .unwrap();
        assert!(merged_dates_check(&cleared, day(2020, 1, 1), None, None, today()).is_ok());
        let issued =
            parse_identity_data(&json!({ "id_issued_on": "2001-01-01" }), today()).unwrap();
        assert_eq!(
            merged_dates_check(&issued, None, None, day(2005, 3, 1), today())
                .unwrap_err()
                .code,
            "id_issued_on_before_birth"
        );
        assert!(merged_dates_check(&only_valid, None, None, day(1990, 1, 1), today()).is_ok());
    }
}
