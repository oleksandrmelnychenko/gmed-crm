use super::*;

pub(super) async fn pending_proposal_id(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT p.id FROM lead_risk_decisions p
           WHERE p.lead_id = $1
             AND p.level = 3
             AND p.decision IN ('release', 'reject')
             AND p.four_eyes IS NOT FALSE
             AND p.confirms_decision_id IS NULL
             AND p.withdraws_decision_id IS NULL
             AND NOT EXISTS (
                 SELECT 1 FROM lead_risk_decisions r
                 WHERE r.confirms_decision_id = p.id OR r.withdraws_decision_id = p.id
             )
           ORDER BY p.decided_at DESC
           LIMIT 1"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await
}

pub(super) fn triggers_json(triggers: &[Sticky]) -> Value {
    serde_json::to_value(triggers).unwrap_or_else(|_| json!([]))
}

fn trigger_keys(triggers: &[Sticky]) -> Value {
    json!(
        triggers
            .iter()
            .map(|trigger| json!({
                "key": trigger.key,
                "subject": trigger.subject,
                "variant": trigger.variant,
                "points": trigger.points,
            }))
            .collect::<Vec<_>>()
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn write_event(
    conn: &mut PgConnection,
    lead_id: Uuid,
    kind: &str,
    score: &Score,
    triggers: &[Sticky],
    status: &str,
    cause: Cause,
    actor: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"INSERT INTO lead_risk_events
               (lead_id, kind, level, points, patient_points, payer_points, triggers, status,
                cause, actor)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)"#,
    )
    .bind(lead_id)
    .bind(kind)
    .bind(score.level)
    .bind(score.points)
    .bind(score.patient_points)
    .bind(score.payer_points)
    .bind(trigger_keys(triggers))
    .bind(status)
    .bind(cause.as_str())
    .bind(actor)
    .execute(&mut *conn)
    .await?;
    audit::write_in_transaction(
        conn,
        &audit::domain_event(
            format!("lead_risk_{kind}"),
            actor,
            "lead",
            Some(lead_id),
            json!({
                "kind": kind,
                "cause": cause.as_str(),
                "level": score.level,
                "points": score.points,
                "status": status,
                "triggers": triggers
                    .iter()
                    .map(|trigger| format!("{}:{}", trigger.key, trigger.subject))
                    .collect::<Vec<_>>(),
            }),
        ),
    )
    .await
}

pub async fn reviewer_ids(
    conn: &mut PgConnection,
    config: &RiskConfig,
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT id FROM users
           WHERE is_active AND (role = 'ceo' OR id = ANY($1))
           ORDER BY id"#,
    )
    .bind(&config.reviewers)
    .fetch_all(&mut *conn)
    .await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReviewerCounts {
    pub ceo: usize,
    pub deputies: usize,
}

impl ReviewerCounts {
    pub fn total(self) -> usize {
        self.ceo + self.deputies
    }
}

pub async fn reviewer_counts(
    conn: &mut PgConnection,
    config: &RiskConfig,
) -> Result<ReviewerCounts, sqlx::Error> {
    let roles: Vec<String> = sqlx::query_scalar(
        r#"SELECT role FROM users
           WHERE is_active AND (role = 'ceo' OR id = ANY($1))"#,
    )
    .bind(&config.reviewers)
    .fetch_all(&mut *conn)
    .await?;
    let mut counts = ReviewerCounts {
        ceo: 0,
        deputies: 0,
    };
    for role in roles {
        let Ok(role) = serde_json::from_value::<gmed_domain::role::Role>(serde_json::json!(role))
        else {
            continue;
        };
        if role.can(gmed_domain::access::capabilities::Capability::RiskReview) {
            counts.ceo += 1;
        } else if reviewer_role_eligible(role) {
            counts.deputies += 1;
        }
    }
    Ok(counts)
}

pub fn is_reviewer(auth: &crate::auth::middleware::AuthUser, config: &RiskConfig) -> bool {
    auth.can(gmed_domain::access::capabilities::Capability::RiskReview)
        || (config.reviewers.contains(&auth.user_id)
            && reviewer_role_eligible(auth.role)
            && auth.role != gmed_domain::role::Role::Patient)
}

pub fn reviewer_role_eligible(role: gmed_domain::role::Role) -> bool {
    use gmed_domain::role::Role;
    role.can(gmed_domain::access::capabilities::Capability::LeadsView)
        && !matches!(
            role,
            Role::Sales
                | Role::CeoAssistant
                | Role::Interpreter
                | Role::TeamleadInterpreter
                | Role::Patient
        )
}

pub(super) async fn notify(
    conn: &mut PgConnection,
    recipients: &[Uuid],
    lead_id: Uuid,
    kind: &str,
    title: &str,
) -> Result<(), sqlx::Error> {
    for recipient in recipients {
        sqlx::query(
            r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
               VALUES ($1, $2, $3, NULL, 'lead', $4)"#,
        )
        .bind(recipient)
        .bind(kind)
        .bind(title)
        .bind(lead_id)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}
