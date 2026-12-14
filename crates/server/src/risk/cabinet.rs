use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Extension, Multipart, Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};
use chrono::{DateTime, Utc};
use serde_json::{Map, Value, json};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use super::store::{self, Cause, PARTY_CABINET};
use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::routes::documents::MAX_FILE_SIZE;
use crate::routes::lead_payer::Declaration;
use crate::routes::lead_portal_intake::{
    self as intake, FieldError, UploadKind, clean_long_text, clean_text, coded, field_error,
};
use crate::state::AppState;

pub const MIN_REASON_CHARS: usize = 10;
pub const MAX_REASON_CHARS: usize = 2000;

pub const CABINET_BLOCKS: [&str; 11] = ["A", "B", "C", "F", "G", "H", "I", "J", "K", "L", "R"];

pub const REQUEST_REASON_MAX: usize = 4000;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/me/lead-requests/{lead_id}/follow-up/submit",
            post(submit_follow_up),
        )
        .route(
            "/me/lead-requests/{lead_id}/representatives/{representative_id}/country-questions",
            post(crate::routes::lead_representatives::save_my_country_questions),
        )
        .route(
            "/me/lead-requests/{lead_id}/relationship-proof",
            post(upload_relationship_proof)
                .layer(DefaultBodyLimit::max(MAX_FILE_SIZE + 1024 * 1024)),
        )
}

pub const ID_DATA_KEYS: [&str; 6] = [
    "id_document_type",
    "id_document_number",
    "id_issuing_authority",
    "id_issuing_country",
    "id_issued_on",
    "id_valid_until",
];

pub fn is_id_data_key(key: &str) -> bool {
    ID_DATA_KEYS
        .iter()
        .any(|data| key == *data || key.ends_with(&format!("_{data}")))
}

pub fn is_adult_representative_key(key: &str) -> bool {
    key.starts_with("agent_") || key.starts_with("guardian_")
}

const DROPPED_KEYS: [&str; 23] = [
    "payer_own_account",
    "payer_beneficial_owner",
    "pep_self",
    "pep_related",
    "sanctions_links",
    "birth_place",
    "birth_country",
    "pep_self_details",
    "pep_related_details",
    "sanctions_links_details",
    "high_risk_country",
    "high_risk_country_code",
    "payment_background",
    "habitual_residence_country",
    "payment_method_details",
    "account_country",
    "account_holder",
    "bank_name",
    "via_third_party",
    "via_third_party_details",
    "self_funds_sources",
    "self_funds_description",
    "self_funds_proof_upload",
];

fn dropped(key: &str) -> bool {
    DROPPED_KEYS.contains(&key) || is_id_data_key(key) || key.starts_with("enhanced_")
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BaseExtra {
    pub organisation: bool,
    pub organisation_missing: Vec<&'static str>,
}

pub fn reshape_missing(missing: Vec<String>, extra: &BaseExtra) -> Vec<String> {
    let mut reshaped: Vec<String> = missing
        .into_iter()
        .filter(|key| !dropped(key))
        .filter(|key| !(extra.organisation && key == "payer_phone"))
        .collect();
    if !extra.organisation_missing.is_empty() {
        let at = reshaped
            .iter()
            .rposition(|key| {
                key.starts_with("payer_")
                    && !matches!(key.as_str(), "payer_own_account" | "payer_beneficial_owner")
            })
            .map(|index| index + 1)
            .unwrap_or(reshaped.len());
        for (offset, key) in extra.organisation_missing.iter().enumerate() {
            reshaped.insert(at + offset, key.to_string());
        }
    }
    reshaped
}

pub fn step_of(key: &str) -> &'static str {
    match key {
        "address_supplement" | "street_address" | "zip_code" | "city" | "country" | "phone"
        | "primary_language" | "email" | "contact_channels" => "contact",
        "id_document_upload" | "rep1_id_upload" | "rep2_id_upload" => "identity",
        "pep_self" | "pep_related" | "sanctions_links" => "declarations",
        "request_reason" => "documents",
        "payment_method" => "billing",
        key if key.starts_with("payer_")
            || key.starts_with("invoice_")
            || key.starts_with("recipient_")
            || key.starts_with("insurance_")
            || key == "has_insurance" =>
        {
            "billing"
        }
        _ => "person",
    }
}

pub fn missing_by_step(missing: &[String]) -> Value {
    let mut steps = Map::new();
    for step in [
        "person",
        "contact",
        "identity",
        "billing",
        "declarations",
        "documents",
    ] {
        steps.insert(step.to_string(), json!([]));
    }
    for key in missing {
        if let Some(Value::Array(keys)) = steps.get_mut(step_of(key)) {
            keys.push(json!(key));
        }
    }
    Value::Object(steps)
}

pub async fn base_extra(
    conn: &mut PgConnection,
    lead_id: Uuid,
    payer: Option<&Declaration>,
) -> Result<BaseExtra, sqlx::Error> {
    let _ = (conn, lead_id);
    let organisation = payer.is_some_and(Declaration::is_organisation);
    Ok(BaseExtra {
        organisation,
        organisation_missing: Vec::new(),
    })
}

pub async fn follow_up_json(
    conn: &mut PgConnection,
    lead_id: Uuid,
    caller: Uuid,
) -> Result<Value, sqlx::Error> {
    let assessment = store::load(conn, lead_id).await?;
    let answered_at = assessment
        .as_ref()
        .and_then(|assessment| assessment.follow_up_answered_at);
    let requested_at = store::follow_up_requested_at(conn, lead_id).await?;
    let changed_since_answer: bool = if let Some(answered_at) = answered_at {
        sqlx::query_scalar(r#"SELECT EXISTS (
            SELECT 1 FROM leads l, jsonb_each(CASE WHEN jsonb_typeof(l.portal_field_updates) = 'object' THEN l.portal_field_updates ELSE '{}'::jsonb END) f
            WHERE l.id = $1 AND f.key = ANY(ARRAY['enhanced_details','statements','identification','representation','representative_questions','billing','payer'])
              AND NOT COALESCE((f.value->>'sent_with_save')::boolean, false)
              AND (f.value->>'at')::timestamptz > $2
        ) OR EXISTS (
            SELECT 1 FROM lead_portal_uploads u WHERE u.lead_id = $1
              AND u.kind IN ('self_funds_proof','relationship_proof','identity',
                             'representative_identity','representative_authority')
              AND u.access_kind <> 'staff'
              AND (u.created_at > $2 OR u.withdrawn_at > $2)
        )"#).bind(lead_id).bind(answered_at).fetch_one(&mut *conn).await?
    } else {
        false
    };
    let empty = json!({
        "required": false,
        "before_submit": false,
        "blocks": [],
        "missing": {},
        "representatives": [],
        "answered_at": answered_at,
        "requested_at": requested_at,
        "changed_since_answer": changed_since_answer,
    });
    if assessment.as_ref().is_some_and(|assessment| {
        matches!(
            assessment.status.as_str(),
            store::STATUS_RELEASED | store::STATUS_REJECTED
        )
    }) {
        return Ok(empty);
    }
    let Some(inputs) = super::inputs::load(conn, lead_id).await? else {
        return Ok(empty);
    };
    let config = store::load_config(conn).await?;
    let answers = store::load_block_answers(conn, lead_id, &inputs, Some(caller)).await?;
    let submitted: bool =
        sqlx::query_scalar("SELECT portal_submitted_at IS NOT NULL FROM leads WHERE id=$1")
            .bind(lead_id)
            .fetch_optional(&mut *conn)
            .await?
            .unwrap_or(false);
    let (triggers, level, requested, before_submit) = if !submitted {
        let preview = super::country_preview_triggers(&inputs, &config);
        if preview.is_empty() {
            return Ok(empty);
        }
        let level = super::score(&preview, &config).level;
        (preview, level, Vec::new(), true)
    } else {
        let Some(assessment) = assessment.filter(store::Assessment::started) else {
            return Ok(empty);
        };
        let mut triggers = assessment.triggers;
        let pending: Vec<super::Fired> = super::evaluate(&inputs, &config)
            .into_iter()
            .filter(|fired| {
                inputs.pending(fired.key, fired.subject)
                    && !triggers
                        .iter()
                        .any(|trigger| trigger.key == fired.key && trigger.subject == fired.subject)
            })
            .collect();
        let level = if pending.is_empty() {
            assessment.score.level
        } else {
            triggers.extend(super::merge(&[], &pending, chrono::Utc::now(), &[]).triggers);
            super::score(&triggers, &config)
                .level
                .max(assessment.score.level)
        };
        (triggers, level, assessment.requested_blocks, false)
    };
    let states = store::block_states(&triggers, level, &requested, &config, &answers);
    let funds_asked = store::funds_asked(level, &requested);
    let mut blocks = Vec::new();
    let mut missing = Map::new();
    for block in CABINET_BLOCKS {
        if let Some(state) = states.get(block)
            && state.open
            && state.party == PARTY_CABINET
        {
            blocks.push(block);
            missing.insert(
                block.to_string(),
                json!(
                    state
                        .missing
                        .iter()
                        .filter(|key| {
                            key.as_str() != store::FOLLOW_UP_SUBMIT
                                && !store::PAYER_FUNDS_KEYS.contains(&key.as_str())
                        })
                        .collect::<Vec<_>>()
                ),
            );
        }
    }
    let identity_since = blocks
        .contains(&"I")
        .then_some(answers.identity_entered_at)
        .flatten();
    Ok(json!({
        "required": !blocks.is_empty(),
        "before_submit": before_submit,
        "blocks": blocks,
        "missing": missing,
        "funds_asked": blocks.contains(&"A") && funds_asked,
        "answered_at": answered_at,
        "requested_at": requested_at,
        "changed_since_answer": changed_since_answer,
        "identity_since": identity_since,
        "representatives": answers.representatives.iter().filter(|person| person.country_questions).collect::<Vec<_>>(),
    }))
}

pub async fn unsent_client_changes(
    conn: &mut PgConnection,
    lead_id: Uuid,
    updates: &Value,
    current: impl Fn(&str, &str) -> bool,
) -> Result<(Vec<String>, Map<String, Value>), sqlx::Error> {
    let sent_at: Option<DateTime<Utc>> = sqlx::query_scalar::<_, Option<DateTime<Utc>>>(
        r#"SELECT GREATEST(
                      l.portal_submitted_at,
                      ra.follow_up_answered_at,
                      (SELECT max(e.at) FROM lead_risk_events e
                       WHERE e.lead_id = l.id AND e.kind = 'follow_up_answered'))
           FROM leads l
           LEFT JOIN lead_risk_assessments ra ON ra.lead_id = l.id
           WHERE l.id = $1 AND l.portal_submitted_at IS NOT NULL"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    .flatten();
    let (Some(sent_at), Some(markers)) = (sent_at, updates.as_object()) else {
        return Ok((Vec::new(), Map::new()));
    };
    let unsent: Vec<(&String, &Value)> = markers
        .iter()
        .filter(|(key, marker)| {
            key.as_str() != "trusted_persons"
                && marker.get("kind").and_then(Value::as_str) != Some("staff")
                && marker.get("sent_with_save").and_then(Value::as_bool) != Some(true)
                && intake::marker_time(Some(marker)).is_some_and(|at| at > sent_at)
                && marker
                    .get("hash")
                    .and_then(Value::as_str)
                    .is_none_or(|hash| current(key, hash))
        })
        .collect();
    let fields = unsent
        .iter()
        .filter_map(|(key, marker)| {
            let changed: Vec<&String> = marker
                .get("fields")?
                .as_object()?
                .iter()
                .filter(|(_, at)| {
                    intake::marker_time(Some(&json!({ "at": at }))).is_some_and(|at| at > sent_at)
                })
                .map(|(field, _)| field)
                .collect();
            (!changed.is_empty()).then(|| ((*key).clone(), json!(changed)))
        })
        .collect();
    Ok((
        unsent.into_iter().map(|(key, _)| key.clone()).collect(),
        fields,
    ))
}

async fn follow_up_missing(
    conn: &mut PgConnection,
    lead_id: Uuid,
    caller: Uuid,
) -> Result<Map<String, Value>, sqlx::Error> {
    let follow_up = follow_up_json(conn, lead_id, caller).await?;
    Ok(follow_up["missing"]
        .as_object()
        .map(|missing| {
            missing
                .iter()
                .filter(|(_, keys)| keys.as_array().is_some_and(|keys| !keys.is_empty()))
                .map(|(block, keys)| (block.clone(), keys.clone()))
                .collect()
        })
        .unwrap_or_default())
}

pub async fn answer_complete_follow_up(
    conn: &mut PgConnection,
    lead_id: Uuid,
    actor: Uuid,
) -> Result<bool, sqlx::Error> {
    let follow_up = follow_up_json(conn, lead_id, actor).await?;
    if follow_up["required"] != json!(true) || !follow_up["answered_at"].is_null() {
        return Ok(false);
    }
    let complete = follow_up["missing"].as_object().is_some_and(|missing| {
        missing
            .values()
            .all(|keys| keys.as_array().is_some_and(|keys| keys.is_empty()))
    });
    if !complete {
        return Ok(false);
    }
    store::follow_up_answered(conn, lead_id, actor).await?;
    Ok(true)
}

pub async fn reassess_for_cabinet(
    db: &gmed_db::DbPool,
    lead_id: Uuid,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    let mut tx = db.begin().await?;
    store::reassess(&mut tx, lead_id, Cause::Cabinet, Some(actor)).await?;
    tx.commit().await
}

pub const FOLLOW_UP_SUBMIT_ACTION: &str = "lead_portal_follow_up_submit";

#[derive(Default, serde::Deserialize)]
struct FollowUpSubmitRequest {
    #[serde(default)]
    recorded_how: Option<String>,
    #[serde(default)]
    recorded_note: Option<String>,
}

async fn submit_follow_up(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    body: axum::body::Bytes,
) -> Response {
    if let Err(response) = intake::require_cabinet_editor(&auth) {
        return response;
    }
    let submit = serde_json::from_slice::<FollowUpSubmitRequest>(&body).unwrap_or_default();
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return intake::internal(error, "begin"),
    };
    let (kind, lead) = match intake::lock_my_lead(&mut tx, lead_id, auth.user_id).await {
        Ok(Some(found)) => found,
        Ok(None) => return intake::not_found(),
        Err(error) => return intake::internal(error, "lock request"),
    };
    let recorded = if kind == intake::AccessKind::Staff {
        match intake::staff_consent_record(
            submit.recorded_how.as_deref(),
            submit.recorded_note.as_deref(),
            auth.user_id,
        ) {
            Ok(record) => Some(record),
            Err(response) => return response,
        }
    } else {
        None
    };
    if lead
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("portal_submitted_at")
        .ok()
        .flatten()
        .is_none()
    {
        return coded(
            StatusCode::CONFLICT,
            "follow_up_not_requested",
            "Send the request before sending additional information",
            json!({}),
        );
    }
    if let Err(error) = store::reassess(&mut tx, lead_id, Cause::Cabinet, Some(auth.user_id)).await
    {
        return intake::internal(error, "reassess");
    }
    let follow_up = match follow_up_json(&mut tx, lead_id, auth.user_id).await {
        Ok(value) => value,
        Err(error) => return intake::internal(error, "load follow-up state"),
    };
    if follow_up["required"] != json!(true) {
        return coded(
            StatusCode::CONFLICT,
            "follow_up_not_requested",
            "No additional information is currently requested",
            json!({}),
        );
    }
    let missing = match follow_up_missing(&mut tx, lead_id, auth.user_id).await {
        Ok(missing) => missing,
        Err(error) => return intake::internal(error, "load follow-up"),
    };
    if !missing.is_empty() {
        return coded(
            StatusCode::UNPROCESSABLE_ENTITY,
            "follow_up_incomplete",
            "Please complete the additional information first",
            json!({ "missing": missing }),
        );
    }
    match intake::active_consent(
        &mut *tx,
        lead_id,
        auth.user_id,
        intake::ConsentPurpose::InquiryProcessing,
    )
    .await
    {
        Ok(Some(_)) => {}
        Ok(None) => {
            return coded(
                StatusCode::UNPROCESSABLE_ENTITY,
                "inquiry_consent_required",
                "Please agree to the processing of your data for the request first",
                json!({ "purpose": "lead_inquiry_processing" }),
            );
        }
        Err(error) => return intake::internal(error, "load inquiry consent"),
    }
    if !follow_up["answered_at"].is_null() && follow_up["changed_since_answer"] != json!(true) {
        if let Err(error) = tx.commit().await {
            return intake::internal(error, "commit unchanged follow-up");
        }
        return match intake::request_payload(&state, lead_id, auth.user_id, kind).await {
            Ok(payload) => Json(payload).into_response(),
            Err(error) => intake::internal(error, "load request"),
        };
    }
    match store::follow_up_answered(&mut tx, lead_id, auth.user_id).await {
        Ok(_) => {}
        Err(error) => return intake::internal(error, "record follow-up"),
    }
    if let Err(error) = audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            FOLLOW_UP_SUBMIT_ACTION,
            Some(auth.user_id),
            "lead",
            Some(lead_id),
            json!({ "access_kind": kind.as_str(), "recorded_by_staff": recorded }),
        ),
    )
    .await
    {
        return intake::internal(error, "audit follow-up");
    }
    if let Err(error) = tx.commit().await {
        return intake::internal(error, "commit follow-up");
    }
    if kind != intake::AccessKind::Staff {
        intake::notify_lead_staff(
            &state,
            lead_id,
            "lead_portal_follow_up_submitted",
            "Patient sent the additional information",
            "The additional information of the request was sent.",
        )
        .await;
    }
    crate::realtime::publish_lead_event(
        &state,
        Some(auth.user_id),
        "lead.portal_updated",
        lead_id,
        json!({ "change": "follow_up", "access_kind": kind.as_str() }),
    )
    .await;
    match intake::request_payload(&state, lead_id, auth.user_id, kind).await {
        Ok(payload) => Json(payload).into_response(),
        Err(error) => intake::internal(error, "load request"),
    }
}

async fn upload_relationship_proof(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(lead_id): Path<Uuid>,
    multipart: Multipart,
) -> Response {
    intake::store_my_upload(
        state,
        auth,
        lead_id,
        multipart,
        UploadKind::RelationshipProof,
        None,
    )
    .await
}

pub const STATEMENT_KEYS: [&str; 15] = [
    "residence_since",
    "other_residences",
    "former_citizenships",
    "stay_reason",
    "stay_reason_details",
    "relationship_since",
    "pep_office",
    "pep_country",
    "pep_period",
    "pep_relationship",
    "pep_wealth_origin",
    "sanctions_link_name",
    "sanctions_link_kind",
    "sanctions_link_since_extent",
    "request_reason",
];

const STAY_REASONS: [&str; 5] = ["citizenship_or_birth", "work", "study", "family", "other"];
const SANCTIONS_LINK_KINDS: [&str; 4] = ["family", "business", "ownership", "other"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Statements {
    pub residence_since: Option<String>,
    pub other_residences: Option<String>,
    pub former_citizenships: Vec<String>,
    pub stay_reason: Option<String>,
    pub stay_reason_details: Option<String>,
    pub relationship_since: Option<String>,
    pub pep_office: Option<String>,
    pub pep_country: Option<String>,
    pub pep_period: Option<String>,
    pub pep_relationship: Option<String>,
    pub pep_wealth_origin: Option<String>,
    pub sanctions_link_name: Option<String>,
    pub sanctions_link_kind: Option<String>,
    pub sanctions_link_since_extent: Option<String>,
    pub request_reason: Option<String>,
    pub request_reason_updated_at: Option<DateTime<Utc>>,
}

impl Statements {
    fn from_row(row: &sqlx::postgres::PgRow) -> Self {
        let text = |column: &str| row.try_get::<Option<String>, _>(column).ok().flatten();
        Statements {
            residence_since: text("residence_since"),
            other_residences: text("other_residences"),
            former_citizenships: row
                .try_get::<Option<Vec<String>>, _>("former_citizenships")
                .ok()
                .flatten()
                .unwrap_or_default(),
            stay_reason: text("stay_reason"),
            stay_reason_details: text("stay_reason_details"),
            relationship_since: text("relationship_since"),
            pep_office: text("pep_office"),
            pep_country: text("pep_country"),
            pep_period: text("pep_period"),
            pep_relationship: text("pep_relationship"),
            pep_wealth_origin: text("pep_wealth_origin"),
            sanctions_link_name: text("sanctions_link_name"),
            sanctions_link_kind: text("sanctions_link_kind"),
            sanctions_link_since_extent: text("sanctions_link_since_extent"),
            request_reason: text("request_reason"),
            request_reason_updated_at: row.try_get("request_reason_updated_at").ok().flatten(),
        }
    }

    pub fn gwg_json(&self) -> Map<String, Value> {
        let value = json!({
            "residence_since": self.residence_since,
            "other_residences": self.other_residences,
            "former_citizenships": self.former_citizenships,
            "stay_reason": self.stay_reason,
            "stay_reason_details": self.stay_reason_details,
            "relationship_since": self.relationship_since,
            "pep_office": self.pep_office,
            "pep_country": self.pep_country,
            "pep_period": self.pep_period,
            "pep_relationship": self.pep_relationship,
            "pep_wealth_origin": self.pep_wealth_origin,
            "sanctions_link_name": self.sanctions_link_name,
            "sanctions_link_kind": self.sanctions_link_kind,
            "sanctions_link_since_extent": self.sanctions_link_since_extent,
        });
        match value {
            Value::Object(map) => map,
            _ => Map::new(),
        }
    }
}

pub async fn load_statements(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Statements, sqlx::Error> {
    Ok(
        sqlx::query("SELECT * FROM lead_gwg_declarations WHERE lead_id = $1")
            .bind(lead_id)
            .fetch_optional(&mut *conn)
            .await?
            .as_ref()
            .map(Statements::from_row)
            .unwrap_or_default(),
    )
}

fn one_of_text(
    value: &Value,
    field: &'static str,
    allowed: &[&str],
) -> Result<Option<String>, FieldError> {
    match value {
        Value::Null => Ok(None),
        Value::String(text) if text.trim().is_empty() => Ok(None),
        Value::String(text) if allowed.contains(&text.trim()) => Ok(Some(text.trim().to_string())),
        _ => Err(field_error(field, "Not one of the allowed values")),
    }
}

fn text_of(value: &Value, field: &'static str) -> Result<String, FieldError> {
    match value {
        Value::Null => Ok(String::new()),
        Value::String(text) => Ok(text.clone()),
        _ => Err(field_error(field, "A text is expected")),
    }
}

fn iso_code(value: &str, field: &'static str) -> Result<Option<String>, FieldError> {
    let code = value.trim().to_ascii_uppercase();
    if code.is_empty() {
        return Ok(None);
    }
    if code.len() != 2 || !code.chars().all(|ch| ch.is_ascii_uppercase()) {
        return Err(field_error(field, "Use an ISO country code"));
    }
    Ok(Some(code))
}

pub fn apply_statements(
    current: &Statements,
    body: &Map<String, Value>,
) -> Result<Statements, FieldError> {
    let mut next = current.clone();
    for (key, value) in body {
        match key.as_str() {
            "residence_since" => {
                next.residence_since =
                    clean_text(&text_of(value, "residence_since")?, "residence_since", 60)?;
            }
            "other_residences" => {
                next.other_residences = clean_long_text(
                    &text_of(value, "other_residences")?,
                    "other_residences",
                    2000,
                )?;
            }
            "former_citizenships" => {
                let mut codes = Vec::new();
                match value {
                    Value::Null => {}
                    Value::Array(items) => {
                        for item in items {
                            let Some(text) = item.as_str() else {
                                return Err(field_error(
                                    "former_citizenships",
                                    "Use ISO country codes",
                                ));
                            };
                            if let Some(code) = iso_code(text, "former_citizenships")?
                                && !codes.contains(&code)
                            {
                                codes.push(code);
                            }
                        }
                    }
                    _ => return Err(field_error("former_citizenships", "A list is expected")),
                }
                if codes.len() > 10 {
                    return Err(field_error("former_citizenships", "Too many"));
                }
                next.former_citizenships = codes;
            }
            "stay_reason" => next.stay_reason = one_of_text(value, "stay_reason", &STAY_REASONS)?,
            "stay_reason_details" => {
                next.stay_reason_details = clean_long_text(
                    &text_of(value, "stay_reason_details")?,
                    "stay_reason_details",
                    2000,
                )?;
            }
            "relationship_since" => {
                next.relationship_since = clean_text(
                    &text_of(value, "relationship_since")?,
                    "relationship_since",
                    100,
                )?;
            }
            "pep_office" => {
                next.pep_office =
                    clean_long_text(&text_of(value, "pep_office")?, "pep_office", 2000)?;
            }
            "pep_country" => {
                next.pep_country = iso_code(&text_of(value, "pep_country")?, "pep_country")?
            }
            "pep_period" => {
                next.pep_period =
                    clean_long_text(&text_of(value, "pep_period")?, "pep_period", 2000)?;
            }
            "pep_relationship" => {
                next.pep_relationship = clean_long_text(
                    &text_of(value, "pep_relationship")?,
                    "pep_relationship",
                    2000,
                )?;
            }
            "pep_wealth_origin" => {
                next.pep_wealth_origin = clean_long_text(
                    &text_of(value, "pep_wealth_origin")?,
                    "pep_wealth_origin",
                    2000,
                )?;
            }
            "sanctions_link_name" => {
                next.sanctions_link_name = clean_long_text(
                    &text_of(value, "sanctions_link_name")?,
                    "sanctions_link_name",
                    2000,
                )?;
            }
            "sanctions_link_kind" => {
                next.sanctions_link_kind =
                    one_of_text(value, "sanctions_link_kind", &SANCTIONS_LINK_KINDS)?;
            }
            "sanctions_link_since_extent" => {
                next.sanctions_link_since_extent = clean_long_text(
                    &text_of(value, "sanctions_link_since_extent")?,
                    "sanctions_link_since_extent",
                    2000,
                )?;
            }
            "request_reason" => {
                next.request_reason = clean_long_text(
                    &text_of(value, "request_reason")?,
                    "request_reason",
                    REQUEST_REASON_MAX,
                )?;
            }
            _ => {}
        }
    }
    Ok(next)
}

pub fn without_stale_details(mut statements: Statements) -> Statements {
    if statements.stay_reason.as_deref() != Some("other") {
        statements.stay_reason_details = None;
    }
    statements
}

pub fn declared_details(
    mut statements: Statements,
    pep_self: Option<bool>,
    pep_related: Option<bool>,
    sanctions_links: Option<bool>,
) -> Statements {
    if pep_self != Some(true) && pep_related != Some(true) {
        statements.pep_office = None;
        statements.pep_country = None;
        statements.pep_period = None;
        statements.pep_wealth_origin = None;
    }
    if pep_related != Some(true) {
        statements.pep_relationship = None;
    }
    if sanctions_links != Some(true) {
        statements.sanctions_link_name = None;
        statements.sanctions_link_kind = None;
        statements.sanctions_link_since_extent = None;
    }
    statements
}

pub fn changed_statements(before: &Statements, after: &Statements) -> Vec<&'static str> {
    let (mut left, mut right) = (before.gwg_json(), after.gwg_json());
    left.insert("request_reason".into(), json!(before.request_reason));
    right.insert("request_reason".into(), json!(after.request_reason));
    STATEMENT_KEYS
        .iter()
        .copied()
        .filter(|key| left.get(*key) != right.get(*key))
        .collect()
}

pub fn split_identification_body(body: Value) -> Result<(Value, Map<String, Value>), Response> {
    let Value::Object(mut object) = body else {
        return Ok((body, Map::new()));
    };
    if let Some(field) = object
        .keys()
        .find(|key| is_id_data_key(key) && !ID_DATA_KEYS.contains(&key.as_str()))
    {
        return Err(staff_only(field));
    }
    let mut statements = Map::new();
    for key in STATEMENT_KEYS {
        if let Some(value) = object.remove(key) {
            statements.insert(key.to_string(), value);
        }
    }
    Ok((Value::Object(object), statements))
}

pub fn staff_only(field: &str) -> Response {
    coded(
        StatusCode::UNPROCESSABLE_ENTITY,
        "staff_only",
        "GMED enters this information",
        json!({ "field": field }),
    )
}

pub async fn store_statements(
    conn: &mut PgConnection,
    lead_id: Uuid,
    statements: &Statements,
    reason_changed: bool,
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"INSERT INTO lead_gwg_declarations (
               lead_id, residence_since, other_residences, former_citizenships, stay_reason,
               stay_reason_details, relationship_since, pep_office, pep_country, pep_period,
               pep_relationship, pep_wealth_origin, sanctions_link_name, sanctions_link_kind,
               sanctions_link_since_extent, request_reason, request_reason_updated_at, updated_by)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16,
                   CASE WHEN $17 THEN now() END, $18)
           ON CONFLICT (lead_id) DO UPDATE SET
               residence_since = EXCLUDED.residence_since,
               other_residences = EXCLUDED.other_residences,
               former_citizenships = EXCLUDED.former_citizenships,
               stay_reason = EXCLUDED.stay_reason,
               stay_reason_details = EXCLUDED.stay_reason_details,
               relationship_since = EXCLUDED.relationship_since,
               pep_office = EXCLUDED.pep_office,
               pep_country = EXCLUDED.pep_country,
               pep_period = EXCLUDED.pep_period,
               pep_relationship = EXCLUDED.pep_relationship,
               pep_wealth_origin = EXCLUDED.pep_wealth_origin,
               sanctions_link_name = EXCLUDED.sanctions_link_name,
               sanctions_link_kind = EXCLUDED.sanctions_link_kind,
               sanctions_link_since_extent = EXCLUDED.sanctions_link_since_extent,
               request_reason = EXCLUDED.request_reason,
               request_reason_updated_at = CASE WHEN $17 THEN now()
                   ELSE lead_gwg_declarations.request_reason_updated_at END,
               updated_by = EXCLUDED.updated_by,
               updated_at = now()"#,
    )
    .bind(lead_id)
    .bind(&statements.residence_since)
    .bind(&statements.other_residences)
    .bind(&statements.former_citizenships)
    .bind(&statements.stay_reason)
    .bind(&statements.stay_reason_details)
    .bind(&statements.relationship_since)
    .bind(&statements.pep_office)
    .bind(&statements.pep_country)
    .bind(&statements.pep_period)
    .bind(&statements.pep_relationship)
    .bind(&statements.pep_wealth_origin)
    .bind(&statements.sanctions_link_name)
    .bind(&statements.sanctions_link_kind)
    .bind(&statements.sanctions_link_since_extent)
    .bind(&statements.request_reason)
    .bind(reason_changed)
    .bind(actor)
    .execute(&mut *conn)
    .await
    .map(|_| ())
}

pub async fn save_statements(
    conn: &mut PgConnection,
    lead_id: Uuid,
    body: &Map<String, Value>,
    actor: Uuid,
) -> Result<Result<Vec<&'static str>, FieldError>, sqlx::Error> {
    if body.is_empty() {
        return Ok(Ok(Vec::new()));
    }
    let current = load_statements(conn, lead_id).await?;
    let next = match apply_statements(&current, body) {
        Ok(next) => without_stale_details(next),
        Err(error) => return Ok(Err(error)),
    };
    let changed = changed_statements(&current, &next);
    if !changed.is_empty() {
        store_statements(
            conn,
            lead_id,
            &next,
            changed.contains(&"request_reason"),
            actor,
        )
        .await?;
    }
    Ok(Ok(changed))
}

pub fn cabinet_identification(mut base: Value, statements: &Statements) -> Value {
    if let Some(object) = base.as_object_mut() {
        for (key, value) in statements.gwg_json() {
            object.insert(key, value);
        }
        object.insert("request_reason".into(), json!(statements.request_reason));
        object.insert(
            "request_reason_updated_at".into(),
            json!(statements.request_reason_updated_at),
        );
    }
    base
}

pub async fn staff_statements(
    db: &gmed_db::DbPool,
    lead_id: Uuid,
    mut base: Value,
    statements_visible: bool,
    medical: bool,
) -> Result<(Value, Value), sqlx::Error> {
    let mut conn = db.acquire().await?;
    let statements = load_statements(&mut conn, lead_id).await?;
    if statements_visible && let Some(object) = base.as_object_mut() {
        for (key, value) in statements.gwg_json() {
            object.insert(key, value);
        }
        let row = sqlx::query(
            r#"SELECT g.id_document_unreadable, g.id_data_entered_by, g.id_data_entered_at,
                      u.name AS id_data_entered_by_name
               FROM lead_gwg_declarations g
               LEFT JOIN users u ON u.id = g.id_data_entered_by
               WHERE g.lead_id = $1"#,
        )
        .bind(lead_id)
        .fetch_optional(&mut *conn)
        .await?;
        object.insert(
            "id_document_unreadable".into(),
            json!(
                row.as_ref()
                    .and_then(|row| row.try_get::<bool, _>("id_document_unreadable").ok())
                    .unwrap_or(false)
            ),
        );
        object.insert(
            "id_data_entered_by".into(),
            json!(row.as_ref().and_then(|row| {
                row.try_get::<Option<Uuid>, _>("id_data_entered_by")
                    .ok()
                    .flatten()
            })),
        );
        object.insert(
            "id_data_entered_by_name".into(),
            json!(row.as_ref().and_then(|row| {
                row.try_get::<Option<String>, _>("id_data_entered_by_name")
                    .ok()
                    .flatten()
            })),
        );
        object.insert(
            "id_data_entered_at".into(),
            json!(row.as_ref().and_then(|row| {
                row.try_get::<Option<DateTime<Utc>>, _>("id_data_entered_at")
                    .ok()
                    .flatten()
            })),
        );
    }
    let reason = if medical && statements.request_reason.is_some() {
        json!({
            "text": statements.request_reason,
            "updated_at": statements.request_reason_updated_at,
        })
    } else {
        Value::Null
    };
    Ok((base, reason))
}

pub const ORGANISATION_KEYS: [&str; 3] = [
    "organisation_legal_form",
    "organisation_register_number",
    "organisation_contact_name",
];

pub const BLOCK_C_KEYS: [&str; 2] = ["expected_total_eur", "via_third_party_kind"];

pub fn take_keys(body: &mut Value, keys: &[&str]) -> Map<String, Value> {
    let mut taken = Map::new();
    if let Some(object) = body.as_object_mut() {
        for key in keys {
            if let Some(value) = object.remove(*key) {
                taken.insert(key.to_string(), value);
            }
        }
    }
    taken
}

pub async fn save_organisation_mask(
    conn: &mut PgConnection,
    lead_id: Uuid,
    mask: &Map<String, Value>,
) -> Result<Result<Vec<&'static str>, FieldError>, sqlx::Error> {
    let Some(row) = sqlx::query(
        r#"SELECT payer_kind, payer_type, organisation_legal_form, organisation_register_number,
                  organisation_contact_name
           FROM lead_payer_declarations WHERE lead_id = $1 FOR UPDATE"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(Ok(Vec::new()));
    };
    let text = |column: &str| row.try_get::<Option<String>, _>(column).ok().flatten();
    let organisation = text("payer_kind").as_deref() == Some("third_party")
        && text("payer_type")
            .is_some_and(|kind| kind != crate::routes::lead_payer::PAYER_TYPE_PERSON);
    let current = [
        text("organisation_legal_form"),
        text("organisation_register_number"),
        text("organisation_contact_name"),
    ];
    let mut next = current.clone();
    if organisation {
        for (index, (key, limit)) in [
            ("organisation_legal_form", 100),
            ("organisation_register_number", 60),
            ("organisation_contact_name", 200),
        ]
        .into_iter()
        .enumerate()
        {
            if let Some(value) = mask.get(key) {
                next[index] =
                    match text_of(value, key).and_then(|value| clean_text(&value, key, limit)) {
                        Ok(value) => value,
                        Err(error) => return Ok(Err(error)),
                    };
            }
        }
    } else {
        next = [None, None, None];
    }
    let changed: Vec<&'static str> = ORGANISATION_KEYS
        .iter()
        .enumerate()
        .filter(|(index, _)| current[*index] != next[*index])
        .map(|(_, key)| *key)
        .collect();
    if !changed.is_empty() {
        sqlx::query(
            r#"UPDATE lead_payer_declarations
               SET organisation_legal_form = $2, organisation_register_number = $3,
                   organisation_contact_name = $4, updated_at = now()
               WHERE lead_id = $1"#,
        )
        .bind(lead_id)
        .bind(&next[0])
        .bind(&next[1])
        .bind(&next[2])
        .execute(&mut *conn)
        .await?;
    }
    Ok(Ok(changed))
}

pub async fn save_block_c(
    conn: &mut PgConnection,
    lead_id: Uuid,
    keys: &Map<String, Value>,
) -> Result<Result<Vec<&'static str>, FieldError>, sqlx::Error> {
    let Some(row) = sqlx::query(
        r#"SELECT via_third_party, via_third_party_kind
           FROM lead_payer_declarations WHERE lead_id = $1 FOR UPDATE"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(Ok(Vec::new()));
    };
    let via: bool = row
        .try_get::<Option<bool>, _>("via_third_party")
        .ok()
        .flatten()
        .unwrap_or(false);
    let current_kind: Option<String> = row.try_get("via_third_party_kind").ok().flatten();
    let mut kind = current_kind.clone();
    if let Some(value) = keys.get("via_third_party_kind") {
        kind = match one_of_text(value, "via_third_party_kind", &["person", "psp"]) {
            Ok(kind) => kind,
            Err(error) => return Ok(Err(error)),
        };
    }
    if !via {
        kind = None;
    }
    let mut changed = Vec::new();
    if kind != current_kind {
        changed.push("via_third_party_kind");
    }
    if !changed.is_empty() {
        sqlx::query(
            r#"UPDATE lead_payer_declarations
               SET via_third_party_kind = $2, updated_at = now()
               WHERE lead_id = $1"#,
        )
        .bind(lead_id)
        .bind(&kind)
        .execute(&mut *conn)
        .await?;
    }
    Ok(Ok(changed))
}

pub async fn payer_extras(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<(Value, Value), sqlx::Error> {
    let row = sqlx::query(
        r#"SELECT organisation_legal_form, organisation_register_number,
                  organisation_contact_name, expected_total_eur::float8 AS expected_total_eur,
                  via_third_party_kind
           FROM lead_payer_declarations WHERE lead_id = $1"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?;
    let text = |column: &str| {
        row.as_ref()
            .and_then(|row| row.try_get::<Option<String>, _>(column).ok().flatten())
    };
    let total: Option<f64> = row
        .as_ref()
        .and_then(|row| row.try_get("expected_total_eur").ok().flatten());
    Ok((
        json!({
            "organisation_legal_form": text("organisation_legal_form"),
            "organisation_register_number": text("organisation_register_number"),
            "organisation_contact_name": text("organisation_contact_name"),
        }),
        json!({
            "expected_total_eur": total.map(|amount| format!("{amount:.2}")),
            "via_third_party_kind": text("via_third_party_kind"),
        }),
    ))
}

pub fn merge_into(target: &mut Value, extra: Value) {
    if let (Some(target), Value::Object(extra)) = (target.as_object_mut(), extra) {
        for (key, value) in extra {
            target.insert(key, value);
        }
    }
}

pub async fn audit_keys(
    conn: &mut PgConnection,
    action: &str,
    actor: Uuid,
    lead_id: Uuid,
    fields: &[&str],
    access_kind: &str,
) -> Result<(), sqlx::Error> {
    audit::write_in_transaction(
        conn,
        &audit::domain_event(
            action,
            Some(actor),
            "lead",
            Some(lead_id),
            json!({ "fields": fields, "access_kind": access_kind }),
        ),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn the_base_form_drops_staff_and_follow_up_keys() {
        let missing = keys(&[
            "first_name",
            "payer_kind",
            "payer_email",
            "birth_place",
            "id_document_type",
            "id_valid_until",
            "id_document_upload",
            "rep1_first_name",
            "rep1_id_document_number",
            "agent_first_name",
            "guardian_id_upload",
            "has_representative",
            "under_guardianship",
            "payer_own_account",
            "invoice_to",
            "payment_method",
            "via_third_party",
            "pep_self",
            "pep_self_details",
            "high_risk_country",
            "sanctions_links",
            "payment_background",
            "enhanced_funds_source",
        ]);
        assert_eq!(
            reshape_missing(missing, &BaseExtra::default()),
            keys(&[
                "first_name",
                "payer_kind",
                "payer_email",
                "id_document_upload",
                "rep1_first_name",
                "agent_first_name",
                "guardian_id_upload",
                "has_representative",
                "under_guardianship",
                "invoice_to",
                "payment_method",
            ])
        );
    }

    #[test]
    fn an_organisation_has_its_own_mask() {
        let missing = keys(&[
            "payer_organisation_name",
            "payer_country",
            "payer_email",
            "payer_phone",
            "payer_contact_consent",
            "birth_place",
        ]);
        assert_eq!(
            reshape_missing(
                missing,
                &BaseExtra {
                    organisation: true,
                    organisation_missing: vec!["payer_legal_form", "payer_contact_name"],
                }
            ),
            keys(&[
                "payer_organisation_name",
                "payer_country",
                "payer_email",
                "payer_contact_consent",
                "payer_legal_form",
                "payer_contact_name",
            ])
        );
    }

    #[test]
    fn every_key_has_a_step() {
        let by_step = missing_by_step(&keys(&[
            "first_name",
            "birth_place",
            "has_representative",
            "under_guardianship",
            "rep1_phone",
            "rep1_id_upload",
            "agent_id_upload",
            "street_address",
            "id_document_upload",
            "has_insurance",
            "invoice_recipient",
            "recipient_type",
            "payer_kind",
            "payer_own_account",
            "invoice_to",
            "pep_related",
            "request_reason",
        ]));
        assert_eq!(
            by_step,
            json!({
                "person": ["first_name", "birth_place", "has_representative", "under_guardianship", "rep1_phone", "agent_id_upload"],
                "contact": ["street_address"],
                "identity": ["rep1_id_upload", "id_document_upload"],
                "billing": [
                    "has_insurance",
                    "invoice_recipient",
                    "recipient_type",
                    "payer_kind",
                    "payer_own_account",
                    "invoice_to",
                ],
                "declarations": ["pep_related"],
                "documents": ["request_reason"],
            })
        );
    }

    #[test]
    fn identification_bodies_are_split_and_staff_data_refused() {
        let (base, statements) = split_identification_body(json!({
            "birth_place": "Kyiv",
            "residence_since": "2019",
            "request_reason": "Zweitmeinung",
        }))
        .unwrap();
        assert_eq!(base, json!({ "birth_place": "Kyiv" }));
        assert_eq!(statements.len(), 2);
        for key in ["id_document_number", "id_valid_until", "id_issued_on"] {
            assert!(
                split_identification_body(json!({ key: "x" })).is_ok(),
                "{key}"
            );
        }
        for key in ["rep1_id_document_number", "rep2_id_valid_until"] {
            assert!(
                split_identification_body(json!({ key: "x" })).is_err(),
                "{key}"
            );
        }
        assert!(is_id_data_key("rep2_id_issuing_country"));
        assert!(!is_id_data_key("id_document_upload"));
    }

    #[test]
    fn statements_are_validated() {
        let body = |value: Value| value.as_object().cloned().unwrap();
        let next = apply_statements(
            &Statements::default(),
            &body(json!({
                "former_citizenships": ["sy", "SY", "ua"],
                "stay_reason": "work",
                "pep_country": "ru",
                "request_reason": "  Zweitmeinung zur Knie-OP\n",
            })),
        )
        .unwrap();
        assert_eq!(next.former_citizenships, keys(&["SY", "UA"]));
        assert_eq!(next.pep_country.as_deref(), Some("RU"));
        assert_eq!(
            next.request_reason.as_deref(),
            Some("Zweitmeinung zur Knie-OP")
        );
        assert_eq!(
            changed_statements(&Statements::default(), &next),
            [
                "former_citizenships",
                "stay_reason",
                "pep_country",
                "request_reason"
            ]
        );
        assert!(apply_statements(&next, &body(json!({ "stay_reason": "tourism" }))).is_err());
        assert!(apply_statements(&next, &body(json!({ "sanctions_link_kind": "x" }))).is_err());
        assert!(
            apply_statements(
                &next,
                &body(json!({ "request_reason": "x".repeat(REQUEST_REASON_MAX + 1) }))
            )
            .is_err()
        );
        assert!(
            apply_statements(&next, &body(json!({ "residence_since": "x".repeat(61) }))).is_err()
        );
        let cleared = apply_statements(&next, &body(json!({ "stay_reason": null }))).unwrap();
        assert_eq!(cleared.stay_reason, None);
        let citizen = apply_statements(
            &next,
            &body(json!({ "stay_reason": "citizenship_or_birth" })),
        )
        .unwrap();
        assert_eq!(citizen.stay_reason.as_deref(), Some("citizenship_or_birth"));
        let other = without_stale_details(
            apply_statements(
                &next,
                &body(json!({ "stay_reason": "other", "stay_reason_details": "Lehrerin" })),
            )
            .unwrap(),
        );
        assert_eq!(other.stay_reason_details.as_deref(), Some("Lehrerin"));
        let work = without_stale_details(
            apply_statements(&other, &body(json!({ "stay_reason": "work" }))).unwrap(),
        );
        assert_eq!(work.stay_reason_details, None);
        let words = apply_statements(
            &Statements::default(),
            &body(json!({ "stay_reason_details": "Lehrerin" })),
        )
        .unwrap();
        assert_eq!(words.stay_reason_details.as_deref(), Some("Lehrerin"));
        assert_eq!(
            changed_statements(&other, &work),
            ["stay_reason", "stay_reason_details"]
        );
    }

    #[test]
    fn only_a_yes_shows_the_details_of_blocks_h_and_j() {
        let stated = Statements {
            pep_office: Some("Bürgermeister".into()),
            pep_country: Some("UA".into()),
            pep_period: Some("2010–2014".into()),
            pep_relationship: Some("Vater".into()),
            pep_wealth_origin: Some("Gehalt".into()),
            sanctions_link_name: Some("ACME".into()),
            sanctions_link_kind: Some("business".into()),
            sanctions_link_since_extent: Some("seit 2019".into()),
            stay_reason: Some("work".into()),
            ..Statements::default()
        };
        let all = declared_details(stated.clone(), Some(false), Some(true), Some(true));
        assert_eq!(all, stated);
        let own = declared_details(stated.clone(), Some(true), Some(false), Some(false));
        assert_eq!(own.pep_office.as_deref(), Some("Bürgermeister"));
        assert_eq!(own.pep_relationship, None);
        assert_eq!(own.sanctions_link_name, None);
        assert_eq!(own.sanctions_link_kind, None);
        let none = declared_details(stated.clone(), Some(false), None, None);
        assert_eq!(none.pep_office, None);
        assert_eq!(none.pep_country, None);
        assert_eq!(none.pep_period, None);
        assert_eq!(none.pep_wealth_origin, None);
        assert_eq!(none.sanctions_link_since_extent, None);
        assert_eq!(none.stay_reason.as_deref(), Some("work"));
    }

    #[test]
    fn the_cabinet_identification_keeps_the_own_document_data() {
        let base =
            json!({ "birth_place": "Kyiv", "id_document_number": "AB1", "id_valid_until": null });
        let statements = Statements {
            request_reason: Some("Zweitmeinung".into()),
            ..Statements::default()
        };
        let value = cabinet_identification(base, &statements);
        assert_eq!(value["id_document_number"], "AB1");
        assert!(value["id_valid_until"].is_null());
        assert_eq!(value["request_reason"], "Zweitmeinung");
        assert!(value.get("residence_since").is_some());
    }
}
