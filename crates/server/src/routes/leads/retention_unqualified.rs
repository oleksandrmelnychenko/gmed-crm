use super::*;

pub const DEFAULT_UNQUALIFIED_LEAD_RETENTION_DAYS: i64 = 14;

pub const UNQUALIFIED_LEAD_WARNING_DAYS: i64 = 3;

pub(super) const UNQUALIFIED_LEAD_PURGE_REASON: &str = "auto_purge_unqualified_retention";

pub const LEAD_RETENTION_WARNING_EVENT: &str = "lead.retention_warning";

pub const LEAD_PURGED_EVENT: &str = "lead.purged";

pub const LEAD_PURGED_NOTIFICATION_KIND: &str = "lead_purged_by_retention";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnqualifiedLeadRetention {
    pub days: i64,
    pub effective_at: chrono::DateTime<chrono::Utc>,
}

impl UnqualifiedLeadRetention {
    pub fn deadline(
        &self,
        qualification_status: &str,
        compliance_status: &str,
        created_at: chrono::DateTime<chrono::Utc>,
    ) -> Option<chrono::DateTime<chrono::Utc>> {
        let unqualified = matches!(
            qualification_status,
            "new" | "in_progress" | "not_qualified" | "archived"
        );
        (unqualified && compliance_status != "signed")
            .then(|| berlin_days_later(created_at.max(self.effective_at), self.days))
    }

    pub fn deletion_at(
        &self,
        qualification_status: &str,
        compliance_status: &str,
        created_at: chrono::DateTime<chrono::Utc>,
        warning_sent_at: Option<chrono::DateTime<chrono::Utc>>,
        now: chrono::DateTime<chrono::Utc>,
    ) -> Option<chrono::DateTime<chrono::Utc>> {
        self.deadline(qualification_status, compliance_status, created_at)
            .map(|deadline| effective_deletion_at(deadline, warning_sent_at, now))
    }
}

macro_rules! repeat_patient_consented_sql {
    () => {
        r#"(
    l.repeat_patient_id IS NOT NULL
    AND EXISTS (
        SELECT 1 FROM patients rp
        WHERE rp.id = l.repeat_patient_id
          AND rp.lifecycle_status IN ('active', 'inactive')
          AND (rp.legal_status->>'anonymized_at') IS NULL
          AND rp.legal_status->>'dsgvo_signed' = 'true'
          AND COALESCE((
              SELECT c.granted AND c.revoked_at IS NULL
              FROM consent_records c
              WHERE c.patient_id = rp.id
                AND c.consent_type = 'dsgvo_data_transfer'
              ORDER BY c.created_at DESC, c.id DESC
              LIMIT 1
          ), true)
    ))"#
    };
}

macro_rules! lead_signed_document_sql {
    () => {
        r#"(
        EXISTS (
            SELECT 1 FROM documents sd
            WHERE sd.lead_id = l.id
              AND sd.signed_at IS NOT NULL
              AND COALESCE(sd.compliance_kind, '') NOT IN ('identity', 'enhanced_due_diligence')
        )
        OR (
            l.prospect_patient_id IS NOT NULL
            AND EXISTS (
                SELECT 1 FROM documents sd
                WHERE sd.patient_id = l.prospect_patient_id
                  AND sd.signed_at IS NOT NULL
                  AND COALESCE(sd.compliance_kind, '') NOT IN ('identity', 'enhanced_due_diligence')
            )
        )
    )"#
    };
}

pub(super) const UNQUALIFIED_LEAD_SUBJECT_SQL: &str = concat!(
    r#"
    l.qualification_status IN ('new', 'in_progress', 'not_qualified', 'archived')
    AND l.compliance_status <> 'signed'
    AND l.converted_patient_id IS NULL
    AND COALESCE(l.failed_outcome_status, 'none') <> 'delete_anonymized'
    AND l.first_name <> $4
    AND NOT "#,
    lead_signed_document_sql!(),
    r#"
    AND NOT "#,
    repeat_patient_consented_sql!()
);

pub(super) const UNQUALIFIED_LEAD_INVOICED_SQL: &str = r#"(
    EXISTS (
        SELECT 1 FROM invoices i JOIN orders o ON o.id = i.order_id
        WHERE o.source_lead_id = l.id AND i.status <> 'cancelled'
    ) OR EXISTS (
        SELECT 1 FROM external_invoices e JOIN orders o ON o.id = e.order_id
        WHERE o.source_lead_id = l.id AND e.status <> 'cancelled'
    ) OR EXISTS (
        -- The prospect stays for its accounting records (`prospect_has_accounting_records`):
        -- deleting only the lead would leave its identity and record on a
        -- patient no sweep covers. Staff decide (QA 2026-10-30).
        SELECT 1 FROM patients p
        WHERE p.id = l.prospect_patient_id AND p.lifecycle_status = 'prospective'
          AND (EXISTS (SELECT 1 FROM invoices i WHERE i.patient_id = p.id)
               OR EXISTS (SELECT 1 FROM external_invoices e WHERE e.patient_id = p.id)
               OR EXISTS (SELECT 1 FROM framework_contracts fc
                          WHERE fc.patient_id = p.id AND fc.status = 'signed'))
    ))"#;

pub(super) const LEAD_SIGNATURE_OPEN_SQL: &str = r#"EXISTS (
    SELECT 1 FROM document_signature_requests r
    JOIN documents d ON d.id = r.source_document_id
    WHERE d.lead_id = l.id AND r.status IN ('sending', 'pending', 'needs_review')
)"#;

pub(super) async fn leads_outside_unqualified_purge(
    pool: &gmed_db::DbPool,
    lead_ids: &[Uuid],
) -> Result<std::collections::HashSet<Uuid>, sqlx::Error> {
    if lead_ids.is_empty() {
        return Ok(std::collections::HashSet::new());
    }
    let subject = UNQUALIFIED_LEAD_SUBJECT_SQL.replace("$4", "$2");
    let ids: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT l.id FROM leads l
           WHERE l.id = ANY($1)
             AND (NOT COALESCE(({subject}), false) OR {UNQUALIFIED_LEAD_INVOICED_SQL})"#
    )))
    .bind(lead_ids)
    .bind(ANONYMIZED_FIRST_NAME)
    .fetch_all(pool)
    .await?;
    Ok(ids.into_iter().collect())
}

pub(crate) async fn is_outside_unqualified_purge(pool: &gmed_db::DbPool, lead_id: Uuid) -> bool {
    match leads_outside_unqualified_purge(pool, &[lead_id]).await {
        Ok(ids) => ids.contains(&lead_id),
        Err(error) => {
            tracing::warn!(lead_id = %lead_id, error = %error, "check lead purge exceptions");
            false
        }
    }
}

pub(super) const UNQUALIFIED_LEAD_DEADLINE_SQL: &str =
    "GREATEST(l.created_at, $2) + make_interval(days => $1::int)";

pub(super) const UNQUALIFIED_LEAD_DELETION_SQL: &str = concat!(
    "GREATEST(GREATEST(l.created_at, $2) + make_interval(days => $1::int), ",
    "COALESCE(l.retention_warning_sent_at, $3) + make_interval(days => $6::int))"
);

pub(super) const UNQUALIFIED_LEAD_DUE_SQL: &str = concat!(
    "(l.retention_warning_sent_at IS NOT NULL AND ",
    "GREATEST(GREATEST(l.created_at, $2) + make_interval(days => $1::int), ",
    "COALESCE(l.retention_warning_sent_at, $3) + make_interval(days => $6::int)) <= $3)"
);

pub fn effective_deletion_at(
    deadline: chrono::DateTime<chrono::Utc>,
    warning_sent_at: Option<chrono::DateTime<chrono::Utc>>,
    now: chrono::DateTime<chrono::Utc>,
) -> chrono::DateTime<chrono::Utc> {
    deadline.max(berlin_days_later(
        warning_sent_at.unwrap_or(now),
        UNQUALIFIED_LEAD_WARNING_DAYS,
    ))
}

pub(super) fn berlin_days_later(
    instant: chrono::DateTime<chrono::Utc>,
    days: i64,
) -> chrono::DateTime<chrono::Utc> {
    crate::app_time::from_local(
        crate::app_time::local(instant).naive_local() + chrono::Duration::days(days),
    )
}

pub async fn load_unqualified_lead_retention(
    pool: &gmed_db::DbPool,
) -> Option<UnqualifiedLeadRetention> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        r#"SELECT key, value::TEXT FROM system_settings
           WHERE key IN (
               'unqualified_lead_retention_days',
               'unqualified_lead_retention_effective_at'
           )"#,
    )
    .fetch_all(pool)
    .await
    .ok()?;
    let setting = |key: &str| {
        rows.iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.trim_matches('"').to_string())
    };
    let effective_at =
        chrono::DateTime::parse_from_rfc3339(&setting("unqualified_lead_retention_effective_at")?)
            .ok()?
            .with_timezone(&chrono::Utc);
    let days = setting("unqualified_lead_retention_days")
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or(DEFAULT_UNQUALIFIED_LEAD_RETENTION_DAYS);
    (days > 0).then_some(UnqualifiedLeadRetention { days, effective_at })
}

pub(super) fn lead_retention_deadline_json(
    policy: Option<&UnqualifiedLeadRetention>,
    row: &sqlx::postgres::PgRow,
    outside_purge: bool,
) -> Value {
    if outside_purge {
        return Value::Null;
    }
    let deletion_at = policy.and_then(|policy| {
        policy.deletion_at(
            &row.try_get::<String, _>("qualification_status").ok()?,
            &row.try_get::<String, _>("compliance_status").ok()?,
            row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
                .ok()?,
            row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("retention_warning_sent_at")
                .ok()
                .flatten(),
            chrono::Utc::now(),
        )
    });
    json!(deletion_at.map(|value| value.to_rfc3339()))
}

pub(crate) async fn unqualified_lead_deletion_at(
    pool: &gmed_db::DbPool,
    lead_id: Uuid,
) -> Option<chrono::DateTime<chrono::Utc>> {
    let policy = load_unqualified_lead_retention(pool).await?;
    if is_outside_unqualified_purge(pool, lead_id).await {
        return None;
    }
    let row = sqlx::query(
        "SELECT qualification_status, compliance_status, created_at, retention_warning_sent_at
         FROM leads WHERE id = $1",
    )
    .bind(lead_id)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten()?;
    policy.deletion_at(
        &row.try_get::<String, _>("qualification_status").ok()?,
        &row.try_get::<String, _>("compliance_status").ok()?,
        row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
            .ok()?,
        row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("retention_warning_sent_at")
            .ok()
            .flatten(),
        chrono::Utc::now(),
    )
}

#[derive(Debug, Default, Clone, Copy)]
pub struct UnqualifiedLeadPurgeReport {
    pub scanned: u64,
    pub purged: u64,
    pub blocked: u64,
    pub warned: u64,
    pub reminded: u64,
    pub errors: u64,
}

pub(super) enum UnqualifiedLeadPurge {
    Purged,
    Skipped,
    Blocked,
}

pub async fn auto_purge_unqualified_leads(
    state: &crate::state::AppState,
) -> Result<UnqualifiedLeadPurgeReport, sqlx::Error> {
    let Some(policy) = load_unqualified_lead_retention(&state.db).await else {
        return Ok(UnqualifiedLeadPurgeReport::default());
    };
    purge_unqualified_leads(state, policy, chrono::Utc::now(), None).await
}

#[doc(hidden)]
pub async fn purge_unqualified_leads(
    state: &crate::state::AppState,
    policy: UnqualifiedLeadRetention,
    now: chrono::DateTime<chrono::Utc>,
    only: Option<&[Uuid]>,
) -> Result<UnqualifiedLeadPurgeReport, sqlx::Error> {
    if let Err(error) = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"UPDATE leads AS l
           SET retention_warning_sent_at = NULL, retention_reminder_sent_at = NULL
           WHERE (l.retention_warning_sent_at IS NOT NULL
                  OR l.retention_reminder_sent_at IS NOT NULL)
             AND NOT ({})
             AND ($2::uuid[] IS NULL OR l.id = ANY($2))"#,
        UNQUALIFIED_LEAD_SUBJECT_SQL.replace("$4", "$1"),
    )))
    .bind(ANONYMIZED_FIRST_NAME)
    .bind(only)
    .execute(&state.db)
    .await
    {
        tracing::warn!(%error, "clear retention markers of leads outside the rule");
    }
    let mut report = UnqualifiedLeadPurgeReport {
        warned: warn_about_unqualified_lead_deadlines(state, policy, now, only).await?,
        ..Default::default()
    };
    report.reminded = match remind_leads_before_purge(state, policy, now, only).await {
        Ok(reminded) => reminded,
        Err(error) => {
            tracing::warn!(%error, "deletion reminder e-mails");
            0
        }
    };
    let candidates: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT l.id FROM leads l
           WHERE {UNQUALIFIED_LEAD_SUBJECT_SQL}
             AND {UNQUALIFIED_LEAD_DUE_SQL}
             AND ($5::uuid[] IS NULL OR l.id = ANY($5))
           ORDER BY l.created_at, l.id"#
    )))
    .bind(policy.days as i32)
    .bind(policy.effective_at)
    .bind(now)
    .bind(ANONYMIZED_FIRST_NAME)
    .bind(only)
    .bind(UNQUALIFIED_LEAD_WARNING_DAYS as i32)
    .fetch_all(&state.db)
    .await?;
    report.scanned = candidates.len() as u64;
    let kept_past_deadline: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT l.id FROM leads l
           WHERE {UNQUALIFIED_LEAD_SUBJECT_SQL}
             AND {UNQUALIFIED_LEAD_INVOICED_SQL}
             AND l.retention_warning_sent_at IS NULL
             AND {UNQUALIFIED_LEAD_DEADLINE_SQL} <= $3
             AND ($5::uuid[] IS NULL OR l.id = ANY($5))
           ORDER BY l.id"#
    )))
    .bind(policy.days as i32)
    .bind(policy.effective_at)
    .bind(now)
    .bind(ANONYMIZED_FIRST_NAME)
    .bind(only)
    .fetch_all(&state.db)
    .await?;
    for lead_id in kept_past_deadline {
        report.blocked += 1;
        if let Err(error) = notify_unqualified_lead_purge_blocked(state, lead_id).await {
            tracing::warn!(lead_id = %lead_id, error = %error, "notify blocked lead purge");
        }
    }

    for lead_id in candidates {
        match purge_unqualified_lead(state, policy, now, lead_id).await {
            Ok(UnqualifiedLeadPurge::Purged) => report.purged += 1,
            Ok(UnqualifiedLeadPurge::Skipped) => {}
            Ok(UnqualifiedLeadPurge::Blocked) => {
                report.blocked += 1;
                if let Err(error) = notify_unqualified_lead_purge_blocked(state, lead_id).await {
                    tracing::warn!(lead_id = %lead_id, error = %error, "notify blocked lead purge");
                }
            }
            Err(error) => {
                tracing::error!(lead_id = %lead_id, error = %error, "Unqualified lead purge failed");
                report.errors += 1;
            }
        }
    }
    Ok(report)
}

pub(super) async fn purge_unqualified_lead(
    state: &crate::state::AppState,
    policy: UnqualifiedLeadRetention,
    now: chrono::DateTime<chrono::Utc>,
    lead_id: Uuid,
) -> Result<UnqualifiedLeadPurge, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    let lead = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT l.qualification_status, l.created_by,
                  (SELECT o.created_by FROM orders o
                   WHERE o.source_lead_id = l.id
                   ORDER BY o.created_at, o.id LIMIT 1) AS order_created_by
           FROM leads l
           WHERE l.id = $5
             AND {UNQUALIFIED_LEAD_SUBJECT_SQL}
             AND {UNQUALIFIED_LEAD_DUE_SQL}
           FOR UPDATE OF l"#
    )))
    .bind(policy.days as i32)
    .bind(policy.effective_at)
    .bind(now)
    .bind(ANONYMIZED_FIRST_NAME)
    .bind(lead_id)
    .bind(UNQUALIFIED_LEAD_WARNING_DAYS as i32)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(lead) = lead else {
        return Ok(UnqualifiedLeadPurge::Skipped);
    };
    let from_status: String = lead.try_get("qualification_status")?;
    let portal_users: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT portal_user_id FROM leads WHERE id = $1 AND portal_user_id IS NOT NULL
           UNION
           SELECT user_id FROM lead_portal_access WHERE lead_id = $1 AND revoked_at IS NULL"#,
    )
    .bind(lead_id)
    .fetch_all(&mut *tx)
    .await?;

    let invoiced: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT {UNQUALIFIED_LEAD_INVOICED_SQL} FROM leads l WHERE l.id = $1"
    )))
    .bind(lead_id)
    .fetch_one(&mut *tx)
    .await?;
    if invoiced {
        return Ok(UnqualifiedLeadPurge::Blocked);
    }
    let signature_open: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT {LEAD_SIGNATURE_OPEN_SQL} FROM leads l WHERE l.id = $1"
    )))
    .bind(lead_id)
    .fetch_one(&mut *tx)
    .await?;
    if signature_open {
        return Ok(UnqualifiedLeadPurge::Skipped);
    }

    let actor: Option<Uuid> = lead
        .try_get::<Option<Uuid>, _>("created_by")?
        .or(lead.try_get::<Option<Uuid>, _>("order_created_by")?);
    let has_open_order: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (
               SELECT 1 FROM orders
               WHERE source_lead_id = $1
                 AND status IN ('active', 'paused')
                 AND (patient_id IS NULL OR intake_state = 'draft')
           )"#,
    )
    .bind(lead_id)
    .fetch_one(&mut *tx)
    .await?;
    let withdrawn = if has_open_order {
        let Some(actor) = actor else {
            return Ok(UnqualifiedLeadPurge::Blocked);
        };
        match crate::routes::orders::withdraw_lead_orders_in_tx(
            &mut tx,
            lead_id,
            actor,
            crate::routes::orders::LEAD_DELETED_CANCELLATION_REASON,
            UNQUALIFIED_LEAD_PURGE_REASON,
        )
        .await
        {
            Ok(withdrawn) => withdrawn,
            Err(response) => {
                tracing::warn!(
                    lead_id = %lead_id,
                    status = %response.status(),
                    "Unqualified lead purge: the lead's order could not be withdrawn"
                );
                return Ok(UnqualifiedLeadPurge::Blocked);
            }
        }
    } else {
        Vec::new()
    };

    let purged = purge_lead_and_prospect_in_tx(
        &mut tx,
        LeadPurge {
            lead_id,
            failed_from_status: Some(from_status.clone()),
            reason: UNQUALIFIED_LEAD_PURGE_REASON,
            system_note: Some("Auto-purged: not qualified within unqualified_lead_retention_days"),
            processed_by: None,
            lead_audit: audit::domain_event(
                "auto_purge_lead",
                None,
                "lead",
                Some(lead_id),
                json!({
                    "reason": "unqualified_lead_retention",
                    "retention_days": policy.days,
                    "gdpr_article": "5(1)(e)",
                    "failed_from_status": from_status.clone(),
                }),
            ),
            lifecycle: crate::routes::workflow_lifecycle::RecordEvent {
                entity_type: "lead",
                entity_id: lead_id,
                from_stage: Some(from_status.as_str()),
                to_stage: "deleted",
                transition_kind: "deleted",
                changed_by: None,
                note: Some(UNQUALIFIED_LEAD_PURGE_REASON),
                metadata: json!({
                    "resolution": "delete_anonymized",
                    "trigger": "unqualified_lead_retention",
                    "retention_days": policy.days,
                }),
            },
        },
    )
    .await?;
    if purged.result.rows_affected() == 0 {
        return Ok(UnqualifiedLeadPurge::Skipped);
    }
    let recipients =
        unqualified_lead_recipients(&mut tx, lead.try_get::<Option<Uuid>, _>("created_by")?)
            .await?;
    let mut purged_notices = Vec::with_capacity(recipients.len());
    for recipient in &recipients {
        let notification_id: Uuid = sqlx::query_scalar(
            r#"INSERT INTO user_notifications (user_id, kind, title, body, params)
               VALUES ($1, $2, $3, $4, $5)
               RETURNING id"#,
        )
        .bind(recipient)
        .bind(LEAD_PURGED_NOTIFICATION_KIND)
        .bind("Lead deleted automatically")
        .bind("Not qualified and no signed consent within the retention period.")
        .bind(json!({
            "reason": "unqualified_lead_retention",
            "retention_days": policy.days,
        }))
        .fetch_one(&mut *tx)
        .await?;
        purged_notices.push((*recipient, notification_id));
    }
    tx.commit().await?;

    for storage_key in &purged.removed_blobs {
        crate::routes::documents::remove_document_blob(storage_key).await;
    }
    cleanup_purged_lead_video_artifacts(state, &purged).await;
    if let Some(actor) = actor
        && !withdrawn.is_empty()
    {
        crate::routes::orders::publish_withdrawn_lead_orders(state, actor, &withdrawn).await;
    }
    crate::realtime::publish_lead_event(
        state,
        None,
        "lead.failed_resolved",
        lead_id,
        json!({
            "resolution": "delete_anonymized",
            "reason": UNQUALIFIED_LEAD_PURGE_REASON,
            "failed_from_status": from_status,
        }),
    )
    .await;
    crate::realtime::publish_lead_event(
        state,
        None,
        LEAD_PURGED_EVENT,
        lead_id,
        json!({ "reason": "unqualified_lead_retention" }),
    )
    .await;
    for (recipient, notification_id) in purged_notices {
        crate::realtime::publish_notification_event(
            state,
            recipient,
            "notification.created",
            Some(notification_id),
            json!({ "kind": LEAD_PURGED_NOTIFICATION_KIND }),
        )
        .await;
    }
    crate::realtime::publish_lead_portal_access_ended(state, lead_id, portal_users, "lead_purged")
        .await;
    Ok(UnqualifiedLeadPurge::Purged)
}

pub(super) async fn unqualified_lead_recipients(
    conn: &mut sqlx::PgConnection,
    created_by: Option<Uuid>,
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT id FROM users
           WHERE is_active = true
             AND role <> 'patient'
             AND (
                 id = $1
                 OR (
                     role IN ('patient_manager', 'ceo')
                     AND NOT EXISTS (
                         SELECT 1 FROM users creator
                         WHERE creator.id = $1 AND creator.is_active
                           AND creator.role <> 'patient'
                     )
                 )
             )
           ORDER BY created_at"#,
    )
    .bind(created_by)
    .fetch_all(conn)
    .await
}

pub(super) async fn store_lead_retention_notices(
    conn: &mut sqlx::PgConnection,
    recipients: &[Uuid],
    kind: &str,
    title: &str,
    body: &str,
    lead_id: Uuid,
) -> Result<Vec<(Uuid, Uuid)>, sqlx::Error> {
    let mut stored = Vec::with_capacity(recipients.len());
    for recipient in recipients {
        let notification_id: Uuid = sqlx::query_scalar(
            r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id)
               VALUES ($1, $2, $3, $4, 'lead', $5)
               RETURNING id"#,
        )
        .bind(recipient)
        .bind(kind)
        .bind(title)
        .bind(body)
        .bind(lead_id)
        .fetch_one(&mut *conn)
        .await?;
        stored.push((*recipient, notification_id));
    }
    Ok(stored)
}

pub(super) async fn publish_lead_retention_notices(
    state: &crate::state::AppState,
    lead_id: Uuid,
    stored: &[(Uuid, Uuid)],
) {
    for (recipient, notification_id) in stored {
        crate::realtime::publish_notification_event(
            state,
            *recipient,
            "notification.created",
            Some(*notification_id),
            json!({ "entity_type": "lead", "entity_id": lead_id }),
        )
        .await;
    }
}

pub(super) async fn warn_about_unqualified_lead_deadlines(
    state: &crate::state::AppState,
    policy: UnqualifiedLeadRetention,
    now: chrono::DateTime<chrono::Utc>,
    only: Option<&[Uuid]>,
) -> Result<u64, sqlx::Error> {
    let due_soon_sql = {
        let lead_filter = "l.id = $5";
        format!(
            r#"UPDATE leads AS l
               SET retention_warning_sent_at = $3
               WHERE {UNQUALIFIED_LEAD_SUBJECT_SQL}
                 AND NOT {UNQUALIFIED_LEAD_INVOICED_SQL}
                 AND l.retention_warning_sent_at IS NULL
                 AND {UNQUALIFIED_LEAD_DEADLINE_SQL} <= $3 + make_interval(days => $6::int)
                 AND {lead_filter}
               RETURNING l.id, l.created_by, {UNQUALIFIED_LEAD_DELETION_SQL} AS delete_at"#
        )
    };
    let candidates: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT l.id FROM leads AS l
           WHERE {UNQUALIFIED_LEAD_SUBJECT_SQL}
             AND NOT {UNQUALIFIED_LEAD_INVOICED_SQL}
             AND l.retention_warning_sent_at IS NULL
             AND {UNQUALIFIED_LEAD_DEADLINE_SQL} <= $3 + make_interval(days => $6::int)
             AND ($5::uuid[] IS NULL OR l.id = ANY($5))
           ORDER BY l.id"#
    )))
    .bind(policy.days as i32)
    .bind(policy.effective_at)
    .bind(now)
    .bind(ANONYMIZED_FIRST_NAME)
    .bind(only)
    .bind(UNQUALIFIED_LEAD_WARNING_DAYS as i32)
    .fetch_all(&state.db)
    .await?;

    let mut warned = 0;
    for candidate in candidates {
        match warn_about_unqualified_lead(state, policy, now, candidate, &due_soon_sql).await {
            Ok(true) => warned += 1,
            Ok(false) => {}
            Err(error) => {
                tracing::error!(lead_id = %candidate, %error, "Unqualified lead warning failed");
            }
        }
    }
    Ok(warned)
}

pub(super) async fn warn_about_unqualified_lead(
    state: &crate::state::AppState,
    policy: UnqualifiedLeadRetention,
    now: chrono::DateTime<chrono::Utc>,
    candidate: Uuid,
    due_soon_sql: &str,
) -> Result<bool, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    let Some(row) = sqlx::query(sqlx::AssertSqlSafe(due_soon_sql))
        .bind(policy.days as i32)
        .bind(policy.effective_at)
        .bind(now)
        .bind(ANONYMIZED_FIRST_NAME)
        .bind(candidate)
        .bind(UNQUALIFIED_LEAD_WARNING_DAYS as i32)
        .fetch_optional(&mut *tx)
        .await?
    else {
        return Ok(false);
    };
    let lead_id: Uuid = row.try_get("id")?;
    let delete_at: chrono::DateTime<chrono::Utc> = row.try_get("delete_at")?;
    let recipients = unqualified_lead_recipients(&mut tx, row.try_get("created_by")?).await?;
    let stored = store_lead_retention_notices(
        &mut tx,
        &recipients,
        "lead_retention_warning",
        "Lead will be deleted automatically",
        &format!(
            "Not qualified and no signed consent; deletion on {}.",
            crate::app_time::date_of(delete_at).format("%Y-%m-%d")
        ),
        lead_id,
    )
    .await?;
    tx.commit().await?;
    publish_lead_retention_notices(state, lead_id, &stored).await;
    crate::realtime::publish_lead_event(
        state,
        None,
        LEAD_RETENTION_WARNING_EVENT,
        lead_id,
        json!({ "delete_at": delete_at.to_rfc3339() }),
    )
    .await;
    Ok(true)
}

pub(super) fn retention_reminder_due_sql(lead_filter: &str) -> String {
    format!(
        r#"{UNQUALIFIED_LEAD_SUBJECT_SQL}
           AND NOT {UNQUALIFIED_LEAD_INVOICED_SQL}
           AND l.retention_reminder_sent_at IS NULL
           AND {UNQUALIFIED_LEAD_DELETION_SQL} > $3
           AND {UNQUALIFIED_LEAD_DELETION_SQL} <= $3 + make_interval(days => $6::int)
           AND {lead_filter}"#
    )
}

pub(super) struct ReminderRecipient {
    pub(super) id: Uuid,
    pub(super) user_id: Option<Uuid>,
    pub(super) audience: crate::mail::templates::LoginAudience,
    pub(super) recipient: String,
    pub(super) name: String,
    pub(super) language: crate::mail::templates::MailLanguage,
}

pub(super) async fn remind_leads_before_purge(
    state: &crate::state::AppState,
    policy: UnqualifiedLeadRetention,
    now: chrono::DateTime<chrono::Utc>,
    only: Option<&[Uuid]>,
) -> Result<u64, sqlx::Error> {
    let Ok(mailer) = crate::mail::connection::current_mailer(state).await else {
        return Ok(0);
    };
    if !mailer.capability().available {
        return Ok(0);
    }
    let Some(console_url) = mailer.console_url().map(str::to_string) else {
        return Ok(0);
    };
    let candidates: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT l.id FROM leads l WHERE {} ORDER BY l.id",
        retention_reminder_due_sql("($5::uuid[] IS NULL OR l.id = ANY($5))")
    )))
    .bind(policy.days as i32)
    .bind(policy.effective_at)
    .bind(now)
    .bind(ANONYMIZED_FIRST_NAME)
    .bind(only)
    .bind(UNQUALIFIED_LEAD_WARNING_DAYS as i32)
    .fetch_all(&state.db)
    .await?;
    if candidates.is_empty() {
        return Ok(0);
    }
    let agency = crate::mail::agency_identity(&state.db).await;
    let mut reminded = 0;
    for lead_id in candidates {
        match remind_lead_before_purge(state, &mailer, &console_url, &agency, policy, now, lead_id)
            .await
        {
            Ok(true) => reminded += 1,
            Ok(false) => {}
            Err(error) => {
                tracing::warn!(%lead_id, %error, "deletion reminder e-mail");
            }
        }
    }
    Ok(reminded)
}

pub(super) async fn remind_lead_before_purge(
    state: &crate::state::AppState,
    mailer: &crate::mail::Mailer,
    console_url: &str,
    agency: &crate::mail::templates::AgencyIdentity,
    policy: UnqualifiedLeadRetention,
    now: chrono::DateTime<chrono::Utc>,
    lead_id: Uuid,
) -> Result<bool, sqlx::Error> {
    use crate::mail::templates::{LoginAudience, MailLanguage};
    use crate::routes::lead_portal_account::normalize_portal_email;

    let mut tx = state.db.begin().await?;
    let Some(lead) = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT {UNQUALIFIED_LEAD_DELETION_SQL} AS delete_at, l.primary_language,
                  l.first_name, l.last_name, l.email AS lead_email, l.portal_user_id,
                  u.email AS login_email, u.is_active AS login_active,
                  {closed} AS minor
           FROM leads l
           LEFT JOIN users u ON u.id = l.portal_user_id
           WHERE {due}
           FOR UPDATE OF l"#,
        closed = crate::routes::lead_portal_intake::OWN_LOGIN_CLOSED_SQL,
        due = retention_reminder_due_sql("l.id = $5"),
    )))
    .bind(policy.days as i32)
    .bind(policy.effective_at)
    .bind(now)
    .bind(ANONYMIZED_FIRST_NAME)
    .bind(lead_id)
    .bind(UNQUALIFIED_LEAD_WARNING_DAYS as i32)
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(false);
    };
    let delete_at: chrono::DateTime<chrono::Utc> = lead.try_get("delete_at")?;
    let delete_on = crate::app_time::date_of(delete_at);
    let lead_language: Option<String> = lead.try_get("primary_language")?;
    let mut planned: Vec<(Option<Uuid>, LoginAudience, String, String, MailLanguage)> = Vec::new();
    if lead.try_get::<bool, _>("minor").unwrap_or(false) {
        let parents = sqlx::query(
            r#"SELECT DISTINCT u.id, u.email, u.name
               FROM lead_portal_access a
               JOIN users u ON u.id = a.user_id
               WHERE a.lead_id = $1 AND a.kind = 'guardian' AND a.revoked_at IS NULL
                 AND u.is_active"#,
        )
        .bind(lead_id)
        .fetch_all(&mut *tx)
        .await?;
        for parent in parents {
            let user_id: Uuid = parent.try_get("id")?;
            let Some(email) =
                normalize_portal_email(parent.try_get::<String, _>("email").ok().as_deref())
            else {
                continue;
            };
            let language =
                crate::routes::lead_portal_login_email::guardian_language(&state.db, user_id)
                    .await?
                    .or_else(|| lead_language.clone());
            planned.push((
                Some(user_id),
                LoginAudience::Guardian,
                email,
                crate::routes::lead_portal_login_email::greeting_name(
                    &parent.try_get::<String, _>("name").unwrap_or_default(),
                ),
                MailLanguage::from_code(language.as_deref()),
            ));
        }
    } else {
        let text = |column: &str| lead.try_get::<Option<String>, _>(column).ok().flatten();
        let login = lead
            .try_get::<Option<bool>, _>("login_active")?
            .unwrap_or(false)
            .then(|| normalize_portal_email(text("login_email").as_deref()))
            .flatten();
        let (user_id, email) = match login {
            Some(email) => (
                lead.try_get::<Option<Uuid>, _>("portal_user_id")?,
                Some(email),
            ),
            None => (None, normalize_portal_email(text("lead_email").as_deref())),
        };
        if let Some(email) = email {
            let name = format!(
                "{} {}",
                lead.try_get::<String, _>("first_name").unwrap_or_default(),
                lead.try_get::<String, _>("last_name").unwrap_or_default()
            );
            planned.push((
                user_id,
                LoginAudience::Lead,
                email,
                name.trim().to_string(),
                MailLanguage::from_code(lead_language.as_deref()),
            ));
        }
    }
    let mut seen = HashSet::new();
    planned.retain(|(_, _, recipient, _, _)| seen.insert(recipient.clone()));
    if planned.is_empty() {
        return Ok(false);
    }
    let mut recipients = Vec::with_capacity(planned.len());
    for (user_id, audience, recipient, name, language) in planned {
        let audience_code = match audience {
            LoginAudience::Guardian => "guardian",
            _ => "lead",
        };
        let retried: Option<Uuid> = sqlx::query_scalar(
            r#"UPDATE lead_retention_reminder_emails
               SET user_id = $2, audience = $3, language = $4, deadline_on = $5,
                   status = 'pending', error_code = NULL
               WHERE id = (
                   SELECT id FROM lead_retention_reminder_emails
                   WHERE lead_id = $1 AND recipient = $6 AND status <> 'sent'
                   ORDER BY created_at DESC, id DESC
                   LIMIT 1
               )
               RETURNING id"#,
        )
        .bind(lead_id)
        .bind(user_id)
        .bind(audience_code)
        .bind(language.code())
        .bind(delete_on)
        .bind(&recipient)
        .fetch_optional(&mut *tx)
        .await?;
        let id: Uuid = match retried {
            Some(id) => id,
            None => {
                sqlx::query_scalar(
                    r#"INSERT INTO lead_retention_reminder_emails
                           (lead_id, user_id, audience, recipient, language, deadline_on)
                       VALUES ($1, $2, $3, $4, $5, $6)
                       RETURNING id"#,
                )
                .bind(lead_id)
                .bind(user_id)
                .bind(audience_code)
                .bind(&recipient)
                .bind(language.code())
                .bind(delete_on)
                .fetch_one(&mut *tx)
                .await?
            }
        };
        recipients.push(ReminderRecipient {
            id,
            user_id,
            audience,
            recipient,
            name,
            language,
        });
    }
    audit::write_in_transaction(
        &mut tx,
        &audit::domain_event(
            "lead_retention_reminder_queued",
            None,
            "lead",
            Some(lead_id),
            json!({
                "emails": recipients.len(),
                "deadline_on": delete_on.to_string(),
            }),
        ),
    )
    .await?;
    tx.commit().await?;

    let login_url = format!("{console_url}/login");
    let logo_url = crate::mail::templates::logo_url(console_url);
    let mut accepted = 0usize;
    for target in &recipients {
        let rendered = crate::mail::templates::retention_reminder(
            &crate::mail::templates::RetentionReminderEmail {
                language: target.language,
                audience: target.audience,
                recipient_name: &target.name,
                delete_on,
                login_url: &login_url,
                agency,
                logo_url: Some(&logo_url),
            },
        );
        let result = mailer
            .send(&crate::mail::OutgoingEmail {
                to: target.recipient.clone(),
                subject: rendered.subject,
                text: rendered.text,
                html: rendered.html,
                idempotency_key: format!("gmed-lead-retention-reminder-{}", target.id),
            })
            .await;
        let (status, message_id, error_code) = match &result {
            Ok(sent) => ("sent", Some(sent.message_id.clone()), None),
            Err(error) => ("failed", None, Some(error.code())),
        };
        if result.is_ok() {
            accepted += 1;
        }
        let mut conn = state.db.acquire().await?;
        sqlx::query(
            r#"UPDATE lead_retention_reminder_emails
               SET status = $2, provider_message_id = $3, error_code = $4,
                   sent_at = CASE WHEN $2 = 'sent' THEN now() END
               WHERE id = $1"#,
        )
        .bind(target.id)
        .bind(status)
        .bind(&message_id)
        .bind(error_code)
        .execute(&mut *conn)
        .await?;
        audit::write_in_transaction(
            &mut conn,
            &audit::domain_event(
                if result.is_ok() {
                    "lead_retention_reminder_sent"
                } else {
                    "lead_retention_reminder_failed"
                },
                None,
                "lead",
                Some(lead_id),
                json!({
                    "reminder_id": target.id,
                    "portal_user_id": target.user_id,
                    "audience": match target.audience {
                        LoginAudience::Guardian => "guardian",
                        _ => "lead",
                    },
                    "language": target.language.code(),
                    "provider": crate::mail::PROVIDER_ID,
                    "provider_message_id": message_id,
                    "error_code": error_code,
                }),
            ),
        )
        .await?;
    }
    if accepted == 0 {
        return Ok(false);
    }
    sqlx::query(
        "UPDATE leads SET retention_reminder_sent_at = COALESCE(retention_reminder_sent_at, $2)
         WHERE id = $1",
    )
    .bind(lead_id)
    .bind(now)
    .execute(&state.db)
    .await?;
    Ok(true)
}

pub(super) async fn notify_unqualified_lead_purge_blocked(
    state: &crate::state::AppState,
    lead_id: Uuid,
) -> Result<(), sqlx::Error> {
    let already_told: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (
               SELECT 1 FROM user_notifications
               WHERE kind = 'lead_retention_blocked'
                 AND entity_type = 'lead'
                 AND entity_id = $1
                 AND created_at > now() - interval '7 days'
           )"#,
    )
    .bind(lead_id)
    .fetch_one(&state.db)
    .await?;
    if already_told {
        return Ok(());
    }
    let mut tx = state.db.begin().await?;
    let recipients = unqualified_lead_recipients(&mut tx, None).await?;
    let stored = store_lead_retention_notices(
        &mut tx,
        &recipients,
        "lead_retention_blocked",
        "Lead is due for deletion and needs a decision",
        "It has an order with an invoice or an order that could not be withdrawn.",
        lead_id,
    )
    .await?;
    tx.commit().await?;
    publish_lead_retention_notices(state, lead_id, &stored).await;
    Ok(())
}
