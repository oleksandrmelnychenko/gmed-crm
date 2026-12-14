use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RecommendationTaskPlan {
    Keep,
    Open,
    Refresh,
    Close(&'static str),
}

fn recommendation_is_tracked(status: &str, due_day: Option<NaiveDate>) -> bool {
    status == "active" && due_day.is_some()
}

pub(super) fn recommendation_task_plan(
    before: Option<(&str, Option<NaiveDate>)>,
    after: (&str, Option<NaiveDate>),
) -> RecommendationTaskPlan {
    let was_tracked =
        before.is_some_and(|(status, due_day)| recommendation_is_tracked(status, due_day));
    match (was_tracked, recommendation_is_tracked(after.0, after.1)) {
        (false, false) => RecommendationTaskPlan::Keep,
        (true, false) => RecommendationTaskPlan::Close(if after.0 == "completed" {
            "completed"
        } else {
            "cancelled"
        }),
        (false, true) => RecommendationTaskPlan::Open,
        (true, true) if before.and_then(|(_, due_day)| due_day) != after.1 => {
            RecommendationTaskPlan::Open
        }
        (true, true) => RecommendationTaskPlan::Refresh,
    }
}

pub(super) struct RecommendationTaskChange {
    task_id: Uuid,
    created: bool,
    assigned_to: Uuid,
    title: String,
    status: String,
}

const TASK_TITLE_MAX_CHARS: usize = 255;

pub(super) async fn apply_recommendation_task_plan(
    conn: &mut sqlx::PgConnection,
    recommendation_id: Uuid,
    plan: RecommendationTaskPlan,
    actor: Uuid,
    actor_is_staff: bool,
) -> Result<Option<RecommendationTaskChange>, sqlx::Error> {
    if plan == RecommendationTaskPlan::Keep {
        return Ok(None);
    }
    let Some(recommendation) = sqlx::query(
        r#"SELECT patient_id, title, due_at, priority, created_by
           FROM patient_recommendations
           WHERE id = $1
           FOR UPDATE"#,
    )
    .bind(recommendation_id)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(None);
    };
    let patient_id: Uuid = recommendation.try_get("patient_id")?;
    let title: String = recommendation
        .try_get::<String, _>("title")?
        .chars()
        .take(TASK_TITLE_MAX_CHARS)
        .collect();
    let due_at: Option<DateTime<Utc>> = recommendation.try_get("due_at")?;
    let priority: String = recommendation.try_get("priority")?;
    let created_by: Option<Uuid> = recommendation.try_get("created_by")?;
    let event_actor = actor_is_staff.then_some(actor);

    let live = sqlx::query(
        r#"SELECT id, title, due_date, priority, status, assigned_to, task_kind
           FROM tasks
           WHERE source_recommendation_id = $1
             AND deleted_at IS NULL
             AND status NOT IN ('completed', 'cancelled')
           FOR UPDATE"#,
    )
    .bind(recommendation_id)
    .fetch_optional(&mut *conn)
    .await?;

    if let RecommendationTaskPlan::Close(status) = plan {
        let Some(task) = live else {
            return Ok(None);
        };
        let task_id: Uuid = task.try_get("id")?;
        let assigned_to: Uuid = task.try_get("assigned_to")?;
        let previous_status: String = task.try_get("status")?;
        sqlx::query(
            r#"UPDATE tasks
               SET status = $2,
                   completed_at = CASE
                       WHEN $2 = 'completed' THEN COALESCE(completed_at, now())
                       ELSE NULL
                   END,
                   updated_at = now()
               WHERE id = $1"#,
        )
        .bind(task_id)
        .bind(status)
        .execute(&mut *conn)
        .await?;
        sqlx::query(
            r#"INSERT INTO concierge_operational_task_events (
                   task_id, event_type, actor_id, payload
               ) VALUES ($1, 'status_changed', $2, $3)"#,
        )
        .bind(task_id)
        .bind(event_actor)
        .bind(json!({
            "assigned_to": assigned_to,
            "status": status,
            "previous_status": previous_status,
            "system": true,
            "source_recommendation_id": recommendation_id,
        }))
        .execute(&mut *conn)
        .await?;
        audit::write_in_transaction(
            &mut *conn,
            &audit::domain_event(
                "recommendation_task_closed",
                Some(actor),
                "task",
                Some(task_id),
                json!({
                    "recommendation_id": recommendation_id,
                    "patient_id": patient_id,
                    "status": status,
                    "previous_status": previous_status,
                }),
            ),
        )
        .await?;
        return Ok(Some(RecommendationTaskChange {
            task_id,
            created: false,
            assigned_to,
            title,
            status: status.to_string(),
        }));
    }

    let Some(due_at) = due_at else {
        return Ok(None);
    };

    if let Some(task) = live {
        let task_id: Uuid = task.try_get("id")?;
        let assigned_to: Uuid = task.try_get("assigned_to")?;
        let task_status: String = task.try_get("status")?;
        let task_title: String = task.try_get("title")?;
        let task_priority: String = task.try_get("priority")?;
        let task_due: Option<DateTime<Utc>> = task.try_get("due_date")?;
        let task_kind: String = task.try_get("task_kind")?;
        let is_task = task_kind == "task";
        let next_task_due = if is_task { Some(due_at) } else { task_due };
        let due_differs = next_task_due != task_due;
        if task_title == title && task_priority == priority && !due_differs {
            return Ok(None);
        }
        sqlx::query(
            r#"UPDATE tasks
               SET title = $2,
                   priority = $3,
                   due_date = CASE
                       WHEN task_kind = 'task' THEN $4::timestamptz
                       ELSE due_date
                   END,
                   starts_at = CASE
                       WHEN task_kind = 'task' AND starts_at >= $4::timestamptz THEN NULL
                       ELSE starts_at
                   END,
                   updated_at = now()
               WHERE id = $1"#,
        )
        .bind(task_id)
        .bind(&title)
        .bind(&priority)
        .bind(due_at)
        .execute(&mut *conn)
        .await?;
        sqlx::query(
            r#"INSERT INTO concierge_operational_task_events (
                   task_id, event_type, actor_id, payload
               ) VALUES ($1, 'updated', $2, $3)"#,
        )
        .bind(task_id)
        .bind(event_actor)
        .bind(json!({
            "assigned_to": assigned_to,
            "previous_assigned_to": assigned_to,
            "kind": task_kind,
            "status": task_status,
            "previous_status": task_status,
            "title": title,
            "previous_title": task_title,
            "due_at": next_task_due.map(|value| value.to_rfc3339()),
            "previous_due_at": task_due.map(|value| value.to_rfc3339()),
            "priority": priority,
            "previous_priority": task_priority,
            "system": true,
            "source_recommendation_id": recommendation_id,
        }))
        .execute(&mut *conn)
        .await?;
        audit::write_in_transaction(
            &mut *conn,
            &audit::domain_event(
                "recommendation_task_updated",
                Some(actor),
                "task",
                Some(task_id),
                json!({
                    "recommendation_id": recommendation_id,
                    "patient_id": patient_id,
                    "due_date": due_at.to_rfc3339(),
                }),
            ),
        )
        .await?;
        return Ok(Some(RecommendationTaskChange {
            task_id,
            created: false,
            assigned_to,
            title,
            status: task_status,
        }));
    }

    if plan != RecommendationTaskPlan::Open {
        return Ok(None);
    }

    let assigned_to = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT candidate.user_id
           FROM (
               SELECT assignment.user_id, 0 AS pick_order, assignment.assigned_at
               FROM patient_assignments assignment
               JOIN users manager ON manager.id = assignment.user_id
               WHERE assignment.patient_id = $1
                 AND assignment.revoked_at IS NULL
                 AND manager.is_active = true
                 AND manager.role = 'patient_manager'
               UNION ALL
               SELECT author.id, 1, now()
               FROM users author
               WHERE author.id = $2
                 AND author.is_active = true
                 AND author.role <> 'patient'
               UNION ALL
               SELECT acting.id, 2, now()
               FROM users acting
               WHERE acting.id = $3
                 AND acting.is_active = true
                 AND acting.role <> 'patient'
           ) candidate
           ORDER BY candidate.pick_order, candidate.assigned_at, candidate.user_id
           LIMIT 1"#,
    )
    .bind(patient_id)
    .bind(created_by)
    .bind(event_actor)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(assigned_to) = assigned_to else {
        tracing::warn!(
            %recommendation_id,
            %patient_id,
            "no staff member to assign the task of a dated recommendation to"
        );
        return Ok(None);
    };
    let assigned_by = event_actor.or(created_by).unwrap_or(assigned_to);

    let task_id = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO tasks (
                title, assigned_to, assigned_by, patient_id, due_date, priority,
                source_recommendation_id
           ) VALUES (
                $1, $2, $3, $4, $5, $6, $7
           )
           RETURNING id"#,
    )
    .bind(&title)
    .bind(assigned_to)
    .bind(assigned_by)
    .bind(patient_id)
    .bind(due_at)
    .bind(&priority)
    .bind(recommendation_id)
    .fetch_one(&mut *conn)
    .await?;
    sqlx::query(
        r#"INSERT INTO concierge_operational_task_events (
               task_id, event_type, actor_id, payload
           ) VALUES ($1, 'created', $2, $3)"#,
    )
    .bind(task_id)
    .bind(event_actor)
    .bind(json!({
        "assigned_to": assigned_to,
        "kind": "task",
        "status": "open",
        "task_audience": "internal",
        "patient_id": patient_id,
        "system": true,
        "source_recommendation_id": recommendation_id,
    }))
    .execute(&mut *conn)
    .await?;
    audit::write_in_transaction(
        &mut *conn,
        &audit::domain_event(
            "create_task",
            Some(actor),
            "task",
            Some(task_id),
            json!({
                "assigned_to": assigned_to,
                "patient_id": patient_id,
                "source_recommendation_id": recommendation_id,
            }),
        ),
    )
    .await?;

    Ok(Some(RecommendationTaskChange {
        task_id,
        created: true,
        assigned_to,
        title,
        status: "open".to_string(),
    }))
}

pub(super) async fn publish_recommendation_task_change(
    state: &AppState,
    actor: Uuid,
    actor_is_staff: bool,
    change: Option<RecommendationTaskChange>,
) {
    let Some(change) = change else {
        return;
    };
    crate::realtime::publish_task_event(
        state,
        actor_is_staff.then_some(actor),
        if change.created {
            "task.created"
        } else {
            "task.status_changed"
        },
        change.task_id,
        json!({
            "assigned_to": change.assigned_to,
            "status": change.status,
        }),
    )
    .await;
    if change.created && (!actor_is_staff || change.assigned_to != actor) {
        crate::routes::tasks::notify_new_task_assignee(
            state,
            change.assigned_to,
            &change.title,
            change.task_id,
        )
        .await;
    }
}
