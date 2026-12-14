use super::*;

#[derive(Debug)]
pub enum DecisionError {
    NotStarted,
    InvalidDecision,
    BlocksRequired,
    ProposalPending,
    ProposalNotPending,
    AssessmentChanged,
    SanctionsConfirmed,
    Database(sqlx::Error),
}

impl From<sqlx::Error> for DecisionError {
    fn from(error: sqlx::Error) -> Self {
        DecisionError::Database(error)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecisionOutcome {
    pub id: Uuid,
}

#[allow(clippy::too_many_arguments)]
async fn insert_decision(
    conn: &mut PgConnection,
    lead_id: Uuid,
    decision: &str,
    reason: &str,
    blocks: &[String],
    assessment: &Assessment,
    actor: Uuid,
    confirms: Option<Uuid>,
    withdraws: Option<Uuid>,
) -> Result<Uuid, sqlx::Error> {
    let id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO lead_risk_decisions
               (lead_id, decision, reason, blocks, level, fingerprint, decided_by,
                confirms_decision_id, withdraws_decision_id, four_eyes)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, false)
           RETURNING id"#,
    )
    .bind(lead_id)
    .bind(decision)
    .bind(reason)
    .bind(blocks)
    .bind(assessment.score.level)
    .bind(&assessment.fingerprint)
    .bind(actor)
    .bind(confirms)
    .bind(withdraws)
    .fetch_one(&mut *conn)
    .await?;
    audit::write_in_transaction(
        conn,
        &audit::domain_event(
            "lead_risk_decision",
            Some(actor),
            "lead",
            Some(lead_id),
            json!({
                "decision_id": id,
                "decision": decision,
                "blocks": blocks,
                "level": assessment.score.level,
                "fingerprint": assessment.fingerprint,
                "confirms_decision_id": confirms,
                "withdraws_decision_id": withdraws,
                "four_eyes": false,
            }),
        ),
    )
    .await?;
    Ok(id)
}

async fn apply_effect(
    conn: &mut PgConnection,
    assessment: &Assessment,
    decision: &str,
    blocks: &[String],
    actor: Uuid,
) -> Result<(), sqlx::Error> {
    let lead_id = assessment.lead_id;
    match decision {
        "release" => {
            sqlx::query(
                r#"UPDATE lead_risk_assessments
                   SET status = 'released', released_fingerprint = fingerprint, updated_at = now()
                   WHERE lead_id = $1"#,
            )
            .bind(lead_id)
            .execute(&mut *conn)
            .await?;
        }
        "reject" => {
            sqlx::query(
                r#"UPDATE lead_risk_assessments
                   SET status = 'rejected', released_fingerprint = NULL, updated_at = now()
                   WHERE lead_id = $1"#,
            )
            .bind(lead_id)
            .execute(&mut *conn)
            .await?;
        }
        _ => {
            let lead_answers_again = match crate::risk::inputs::load(conn, lead_id).await? {
                Some(inputs) => {
                    let answers = load_block_answers(conn, lead_id, &inputs, None).await?;
                    requests_cabinet_answer(blocks, &answers)
                }
                None => true,
            };
            sqlx::query(
                r#"UPDATE lead_risk_assessments
                   SET requested_blocks = ARRAY(
                           SELECT DISTINCT unnest(requested_blocks || $2::text[]) ORDER BY 1
                       ),
                       follow_up_answered_at = CASE WHEN $3 THEN NULL
                                                    ELSE follow_up_answered_at END,
                       status = CASE WHEN status IN ('released', 'rejected', 'proposed')
                                     THEN 'review_required' ELSE status END,
                       released_fingerprint = NULL,
                       updated_at = now()
                   WHERE lead_id = $1"#,
            )
            .bind(lead_id)
            .bind(blocks)
            .bind(lead_answers_again)
            .execute(&mut *conn)
            .await?;
        }
    }
    if decision != "request_more" {
        let score = assessment.score;
        let status = if decision == "release" {
            STATUS_RELEASED
        } else {
            STATUS_REJECTED
        };
        if assessment.status != status {
            write_event(
                conn,
                lead_id,
                "status",
                &score,
                &assessment.triggers,
                status,
                Cause::Staff,
                Some(actor),
            )
            .await?;
        }
    }
    Ok(())
}

pub async fn decide(
    conn: &mut PgConnection,
    lead_id: Uuid,
    decision: &str,
    reason: &str,
    blocks: &[String],
    actor: Uuid,
) -> Result<DecisionOutcome, DecisionError> {
    if !matches!(decision, "release" | "request_more" | "reject") {
        return Err(DecisionError::InvalidDecision);
    }
    let Some(assessment) = reassess(conn, lead_id, Cause::Staff, Some(actor)).await? else {
        return Err(DecisionError::NotStarted);
    };
    if !assessment.started() {
        return Err(DecisionError::NotStarted);
    }
    if decision == "release" && assessment.sanctions_confirmed() {
        return Err(DecisionError::SanctionsConfirmed);
    }
    let mut blocks: Vec<String> = blocks
        .iter()
        .map(|block| block.trim().to_uppercase())
        .filter(|block| !block.is_empty())
        .collect();
    blocks.sort();
    blocks.dedup();
    if decision == "request_more" {
        if blocks.is_empty() || blocks.iter().any(|block| !BLOCKS.contains(&block.as_str())) {
            return Err(DecisionError::BlocksRequired);
        }
    } else {
        blocks.clear();
    }
    if decision != "request_more" && pending_proposal_id(conn, lead_id).await?.is_some() {
        return Err(DecisionError::ProposalPending);
    }
    let id = insert_decision(
        conn,
        lead_id,
        decision,
        reason,
        &blocks,
        &assessment,
        actor,
        None,
        None,
    )
    .await?;
    apply_effect(conn, &assessment, decision, &blocks, actor).await?;
    if decision == "request_more" {
        reassess(conn, lead_id, Cause::Staff, Some(actor)).await?;
    }
    Ok(DecisionOutcome { id })
}

async fn pending_proposal(
    conn: &mut PgConnection,
    lead_id: Uuid,
    proposal_id: Uuid,
) -> Result<Option<(String, String, String)>, sqlx::Error> {
    if pending_proposal_id(conn, lead_id).await? != Some(proposal_id) {
        return Ok(None);
    }
    let row =
        sqlx::query("SELECT decision, fingerprint, reason FROM lead_risk_decisions WHERE id = $1")
            .bind(proposal_id)
            .fetch_one(&mut *conn)
            .await?;
    Ok(Some((
        row.try_get("decision")?,
        row.try_get("fingerprint")?,
        row.try_get("reason")?,
    )))
}

pub async fn confirm(
    conn: &mut PgConnection,
    lead_id: Uuid,
    proposal_id: Uuid,
    reason: Option<&str>,
    actor: Uuid,
) -> Result<Uuid, DecisionError> {
    let Some(assessment) = reassess(conn, lead_id, Cause::Staff, Some(actor)).await? else {
        return Err(DecisionError::NotStarted);
    };
    let Some((decision, print, proposal_reason)) =
        pending_proposal(conn, lead_id, proposal_id).await?
    else {
        return Err(DecisionError::ProposalNotPending);
    };
    if print != assessment.fingerprint {
        return Err(DecisionError::AssessmentChanged);
    }
    if decision == "release" && assessment.sanctions_confirmed() {
        return Err(DecisionError::SanctionsConfirmed);
    }
    let reason = reason
        .map(str::trim)
        .filter(|reason| reason.chars().count() >= crate::risk::cabinet::MIN_REASON_CHARS)
        .map(str::to_string)
        .unwrap_or(proposal_reason);
    let id = insert_decision(
        conn,
        lead_id,
        &decision,
        &reason,
        &[],
        &assessment,
        actor,
        Some(proposal_id),
        None,
    )
    .await?;
    apply_effect(conn, &assessment, &decision, &[], actor).await?;
    Ok(id)
}

pub async fn withdraw(
    conn: &mut PgConnection,
    lead_id: Uuid,
    proposal_id: Uuid,
    reason: Option<&str>,
    actor: Uuid,
) -> Result<Uuid, DecisionError> {
    let Some(assessment) = load(conn, lead_id).await? else {
        return Err(DecisionError::NotStarted);
    };
    let Some((decision, _, _)) = pending_proposal(conn, lead_id, proposal_id).await? else {
        return Err(DecisionError::ProposalNotPending);
    };
    let reason = reason
        .map(str::trim)
        .filter(|reason| reason.chars().count() >= crate::risk::cabinet::MIN_REASON_CHARS)
        .unwrap_or("Proposal withdrawn by a reviewer")
        .to_string();
    let id = insert_decision(
        conn,
        lead_id,
        &decision,
        &reason,
        &[],
        &assessment,
        actor,
        None,
        Some(proposal_id),
    )
    .await?;
    sqlx::query(
        "UPDATE lead_risk_assessments SET status = 'review_required', updated_at = now() WHERE lead_id = $1",
    )
    .bind(lead_id)
    .execute(&mut *conn)
    .await?;
    reassess(conn, lead_id, Cause::Staff, Some(actor)).await?;
    Ok(id)
}

pub async fn after_hit_decision(
    conn: &mut PgConnection,
    lead_id: Uuid,
    actor: Uuid,
) -> Result<Option<Assessment>, sqlx::Error> {
    reassess(conn, lead_id, Cause::HitDecision, Some(actor)).await
}

pub async fn review_notice(conn: &mut PgConnection, lead_id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT l.portal_submitted_at IS NOT NULL
                  AND NOT EXISTS (
                      SELECT 1 FROM document_signature_requests r
                      JOIN documents d ON d.id = r.source_document_id
                      WHERE d.lead_id = l.id
                        -- The DSGVO consent, also while unsigned (compliance_kind
                        -- is set only on signing): by its template or art, as
                        -- `documents::document_satisfies_compliance_kind` (QA 2026-10-10).
                        AND COALESCE(d.compliance_kind, '') <> 'dsgvo'
                        AND NOT (
                            COALESCE(d.compliance_kind, '') = ''
                            AND COALESCE(NULLIF(trim(d.generated_template_id), ''), trim(d.art))
                                IN ('consent', 'privacy_consents', 'consent_data_release',
                                    'consent_data_release_child', 'consent_data_release_single')
                        )
                  )
           FROM leads l WHERE l.id = $1"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await
    .map(|value| value.unwrap_or(false))
}

pub async fn readiness_held(conn: &mut PgConnection, lead_id: Uuid) -> Result<bool, sqlx::Error> {
    match load(conn, lead_id).await? {
        Some(assessment) if assessment.started() => Ok(assessment.holds()),
        Some(assessment) if assessment.status == STATUS_GRANDFATHERED => Ok(false),
        _ => Ok(preview(conn, lead_id)
            .await?
            .is_some_and(|(_, score, _)| score.level >= 2)),
    }
}
