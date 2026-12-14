use super::*;

pub const STATUS_CLEAR: &str = "clear";
pub const STATUS_AWAITING: &str = "awaiting_answers";
pub const STATUS_REVIEW: &str = "review_required";
pub const STATUS_PROPOSED: &str = "proposed";
pub const STATUS_RELEASED: &str = "released";
pub const STATUS_REJECTED: &str = "rejected";
pub const STATUS_GRANDFATHERED: &str = "grandfathered";

pub const NOTIFY_REVIEW_REQUIRED: &str = "risk_review_required";

pub const PARTY_CABINET: &str = "cabinet";
pub const PARTY_PAYER_LINK: &str = "payer_link";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    Cabinet,
    Staff,
    PayerLink,
    Screening,
    HitDecision,
    Gate,
    Read,
}

impl Cause {
    pub fn as_str(self) -> &'static str {
        match self {
            Cause::Cabinet => "cabinet",
            Cause::Staff => "staff",
            Cause::PayerLink => "payer_link",
            Cause::Screening => "screening",
            Cause::HitDecision => "hit_decision",
            Cause::Gate => "gate",
            Cause::Read => "read",
        }
    }
}

pub async fn load_config(conn: &mut PgConnection) -> Result<RiskConfig, sqlx::Error> {
    let value: Option<Value> =
        sqlx::query_scalar("SELECT value FROM system_settings WHERE key = $1")
            .bind(crate::risk::CONFIG_SETTING)
            .fetch_optional(&mut *conn)
            .await?;
    Ok(RiskConfig::from_setting(value))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Assessment {
    pub lead_id: Uuid,
    pub started_at: Option<DateTime<Utc>>,
    pub config_version: i32,
    pub score: Score,
    pub triggers: Vec<Sticky>,
    pub fingerprint: String,
    pub requested_blocks: Vec<String>,
    pub follow_up_answered_at: Option<DateTime<Utc>>,
    pub status: String,
    pub released_fingerprint: Option<String>,
    pub representative_country_ids: Vec<Uuid>,
    pub country_answers_pending: bool,
}

impl Assessment {
    pub fn started(&self) -> bool {
        self.started_at.is_some() && self.status != STATUS_GRANDFATHERED
    }

    pub fn level(&self) -> i16 {
        self.score.level
    }

    pub fn holds(&self) -> bool {
        if !self.started() {
            return false;
        }
        self.status == STATUS_REJECTED
            || (self.level() >= 2 && self.status != STATUS_RELEASED)
            || (self.status == STATUS_AWAITING
                && self.country_answers_pending
                && self
                    .triggers
                    .iter()
                    .any(|trigger| crate::risk::country_follow_up(&trigger.key, &trigger.subject)))
    }

    pub fn sanctions_confirmed(&self) -> bool {
        self.triggers.iter().any(|trigger| trigger.key == "T16")
    }

    pub fn holds_payer_link(&self) -> bool {
        self.started()
            && (self.status == STATUS_REJECTED
                || (self.level() >= 3
                    && self.status != STATUS_RELEASED
                    && !self.requested_blocks.iter().any(|block| block == "D")))
    }

    pub(super) fn from_row(row: &sqlx::postgres::PgRow) -> Self {
        let triggers: Vec<Sticky> = row
            .try_get::<Value, _>("triggers")
            .ok()
            .and_then(|value| serde_json::from_value(value).ok())
            .unwrap_or_default();
        Assessment {
            lead_id: row.try_get("lead_id").unwrap_or_default(),
            started_at: row.try_get("started_at").ok().flatten(),
            config_version: row.try_get("config_version").unwrap_or(1),
            score: Score {
                patient_points: row.try_get("patient_points").unwrap_or(0),
                payer_points: row.try_get("payer_points").unwrap_or(0),
                points: row.try_get("points").unwrap_or(0),
                knockout: row.try_get("knockout").unwrap_or(false),
                level: row.try_get("level").unwrap_or(1),
            },
            triggers,
            fingerprint: row.try_get("fingerprint").unwrap_or_default(),
            requested_blocks: row.try_get("requested_blocks").unwrap_or_default(),
            follow_up_answered_at: row.try_get("follow_up_answered_at").ok().flatten(),
            status: row.try_get("status").unwrap_or_default(),
            released_fingerprint: row.try_get("released_fingerprint").ok().flatten(),
            country_answers_pending: row.try_get("country_answers_pending").unwrap_or(true),
            representative_country_ids: row
                .try_get("representative_country_ids")
                .unwrap_or_default(),
        }
    }
}

pub(super) const ASSESSMENT_COLUMNS: &str = "lead_id, started_at, config_version, patient_points, \
     payer_points, points, knockout, level, triggers, fingerprint, requested_blocks, \
     follow_up_answered_at, status, released_fingerprint, representative_country_ids, \
     country_answers_pending, updated_at";

pub async fn load(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<Assessment>, sqlx::Error> {
    Ok(sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {ASSESSMENT_COLUMNS} FROM lead_risk_assessments WHERE lead_id = $1"
    )))
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    .as_ref()
    .map(Assessment::from_row))
}

pub async fn load_many(
    db: &gmed_db::DbPool,
    lead_ids: &[Uuid],
) -> Result<std::collections::HashMap<Uuid, Assessment>, sqlx::Error> {
    if lead_ids.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {ASSESSMENT_COLUMNS} FROM lead_risk_assessments WHERE lead_id = ANY($1)"
    )))
    .bind(lead_ids)
    .fetch_all(db)
    .await?;
    Ok(rows
        .iter()
        .map(Assessment::from_row)
        .map(|assessment| (assessment.lead_id, assessment))
        .collect())
}

pub(super) async fn load_for_update(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<Assessment>, sqlx::Error> {
    Ok(sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {ASSESSMENT_COLUMNS} FROM lead_risk_assessments WHERE lead_id = $1 FOR UPDATE"
    )))
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?
    .as_ref()
    .map(Assessment::from_row))
}
