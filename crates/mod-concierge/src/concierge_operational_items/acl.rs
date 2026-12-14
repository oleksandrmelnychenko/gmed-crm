use super::*;

pub(super) fn can_access_recommendation_tasks(role: Role) -> bool {
    matches!(role, Role::Ceo | Role::CeoAssistant | Role::PatientManager)
}

pub(super) async fn lock_item_access(
    tx: &mut Transaction<'_, Postgres>,
    auth: &AuthUser,
    item_id: Uuid,
    for_update: bool,
) -> Result<Uuid, axum::response::Response> {
    let query = if for_update {
        r#"SELECT task.assigned_to, task.assigned_by, creator.role AS assigned_by_role,
                  task.patient_id,
                  task.patient_id IS NOT NULL AS has_patient,
                  task.archived_at IS NOT NULL AS archived,
                  EXISTS (
                      SELECT 1
                      FROM crm_projects visible_project
                      WHERE visible_project.id = task.project_id
                        AND visible_project.archived_at IS NULL
                        AND (
                            CASE WHEN (SELECT role FROM users WHERE id = $2) = 'concierge' THEN (visible_project.created_by = $2 OR EXISTS (SELECT 1 FROM crm_project_members concierge_member WHERE concierge_member.project_id = visible_project.id AND concierge_member.user_id = $2)) ELSE (visible_project.owner_id = $2
                            OR EXISTS (
                                SELECT 1 FROM crm_project_members visible_member
                                WHERE visible_member.project_id = visible_project.id
                                  AND visible_member.user_id = $2
                            )) END
                        )
                  ) AS project_access,
                  EXISTS (
                      SELECT 1
                      FROM patient_assignments visible_assignment
                      WHERE visible_assignment.patient_id = task.patient_id
                        AND visible_assignment.user_id = $2
                        AND visible_assignment.revoked_at IS NULL
                  ) AS patient_access
           FROM tasks task
           JOIN users creator ON creator.id = task.assigned_by
           WHERE task.id = $1
             AND task.task_scope IN ('general', 'concierge_operational')
             AND task.deleted_at IS NULL
             AND (task.source_recommendation_id IS NULL OR $3::bool)
           FOR UPDATE OF task"#
    } else {
        r#"SELECT task.assigned_to, task.assigned_by, creator.role AS assigned_by_role,
                  task.patient_id,
                  task.patient_id IS NOT NULL AS has_patient,
                  EXISTS (
                      SELECT 1
                      FROM crm_projects visible_project
                      WHERE visible_project.id = task.project_id
                        AND visible_project.archived_at IS NULL
                        AND (
                            CASE WHEN (SELECT role FROM users WHERE id = $2) = 'concierge' THEN (visible_project.created_by = $2 OR EXISTS (SELECT 1 FROM crm_project_members concierge_member WHERE concierge_member.project_id = visible_project.id AND concierge_member.user_id = $2)) ELSE (visible_project.owner_id = $2
                            OR EXISTS (
                                SELECT 1 FROM crm_project_members visible_member
                                WHERE visible_member.project_id = visible_project.id
                                  AND visible_member.user_id = $2
                            )) END
                        )
                  ) AS project_access,
                  EXISTS (
                      SELECT 1
                      FROM patient_assignments visible_assignment
                      WHERE visible_assignment.patient_id = task.patient_id
                        AND visible_assignment.user_id = $2
                        AND visible_assignment.revoked_at IS NULL
                  ) AS patient_access
           FROM tasks task
           JOIN users creator ON creator.id = task.assigned_by
           WHERE task.id = $1
             AND task.task_scope IN ('general', 'concierge_operational')
             AND task.deleted_at IS NULL
             AND (task.source_recommendation_id IS NULL OR $3::bool)
           FOR SHARE OF task"#
    };
    let row = sqlx::query(query)
        .bind(item_id)
        .bind(auth.user_id)
        .bind(can_access_recommendation_tasks(auth.role))
        .fetch_optional(&mut **tx)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, item_id = %item_id, "authorize concierge task access");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        })?
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "Operational item not found"))?;
    let assigned_to = row
        .try_get::<Uuid, _>("assigned_to")
        .unwrap_or_else(|_| Uuid::nil());
    let assigned_by = row
        .try_get::<Uuid, _>("assigned_by")
        .unwrap_or_else(|_| Uuid::nil());
    let assigned_by_role = row
        .try_get::<String, _>("assigned_by_role")
        .unwrap_or_default();
    let patient_id = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    let patient_denied = is_patient_explicitly_denied(&mut **tx, auth, patient_id).await?;
    let scope = TaskScope::from_row(&row).with_patient_denied(patient_denied);
    let allowed = if for_update {
        can_collaborate_on_operational_item(
            auth,
            assigned_to,
            assigned_by,
            &assigned_by_role,
            scope,
        )
    } else {
        can_view_operational_item(auth, assigned_to, assigned_by, &assigned_by_role, scope)
    };
    if !allowed {
        return Err(err(
            StatusCode::FORBIDDEN,
            "Only the task assignee, creator, project member, or a higher role can access this task",
        ));
    }
    if for_update && row.try_get::<bool, _>("archived").unwrap_or(false) {
        return Err((
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "error": "Conflict",
                "code": "task_archived",
                "message": "The task is archived; restore it before changing it",
            })),
        )
            .into_response());
    }
    Ok(assigned_to)
}

pub(super) async fn ensure_operational_view_access(
    state: &AppState,
    auth: &AuthUser,
    item_id: Uuid,
) -> Result<(), axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT task.assigned_to, task.assigned_by, creator.role AS assigned_by_role,
                  task.patient_id,
                  task.patient_id IS NOT NULL AS has_patient,
                  EXISTS (
                      SELECT 1
                      FROM crm_projects visible_project
                      WHERE visible_project.id = task.project_id
                        AND visible_project.archived_at IS NULL
                        AND (
                            CASE WHEN (SELECT role FROM users WHERE id = $2) = 'concierge' THEN (visible_project.created_by = $2 OR EXISTS (SELECT 1 FROM crm_project_members concierge_member WHERE concierge_member.project_id = visible_project.id AND concierge_member.user_id = $2)) ELSE (visible_project.owner_id = $2
                            OR EXISTS (
                                SELECT 1 FROM crm_project_members visible_member
                                WHERE visible_member.project_id = visible_project.id
                                  AND visible_member.user_id = $2
                            )) END
                        )
                  ) AS project_access,
                  EXISTS (
                      SELECT 1
                      FROM patient_assignments visible_assignment
                      WHERE visible_assignment.patient_id = task.patient_id
                        AND visible_assignment.user_id = $2
                        AND visible_assignment.revoked_at IS NULL
                  ) AS patient_access
           FROM tasks task
           JOIN users creator ON creator.id = task.assigned_by
           WHERE task.id = $1
             AND task.task_scope IN ('general', 'concierge_operational')
             AND task.deleted_at IS NULL
             AND (task.source_recommendation_id IS NULL OR $3::bool)"#,
    )
    .bind(item_id)
    .bind(auth.user_id)
    .bind(can_access_recommendation_tasks(auth.role))
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, item_id = %item_id, "validate operational task for attachment access");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Operational item not found"))?;
    let assigned_to = row
        .try_get::<Uuid, _>("assigned_to")
        .unwrap_or_else(|_| Uuid::nil());
    let assigned_by = row
        .try_get::<Uuid, _>("assigned_by")
        .unwrap_or_else(|_| Uuid::nil());
    let assigned_by_role = row
        .try_get::<String, _>("assigned_by_role")
        .unwrap_or_default();
    let patient_id = row
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    let patient_denied = is_patient_explicitly_denied(&state.db, auth, patient_id).await?;
    let scope = TaskScope::from_row(&row).with_patient_denied(patient_denied);
    if !can_view_operational_item(auth, assigned_to, assigned_by, &assigned_by_role, scope) {
        return Err(err(StatusCode::FORBIDDEN, "Forbidden"));
    }
    Ok(())
}

pub(super) async fn resolve_assignee(
    state: &AppState,
    auth: &AuthUser,
    requested: Option<Uuid>,
) -> Result<Uuid, axum::response::Response> {
    let assigned_to = requested_assignee(auth, requested)?;

    let assignee_role = sqlx::query_scalar::<_, String>(
        "SELECT role FROM users WHERE id = $1 AND is_active = true AND role IN ('ceo', 'ceo_assistant', 'billing', 'patient_manager', 'sales', 'concierge', 'teamlead_interpreter', 'interpreter')",
    )
    .bind(assigned_to)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, assigned_to = %assigned_to, "validate operational item assignee");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    let Some(assignee_role) = assignee_role else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "assigned_to must reference an active task-manager user",
        ));
    };
    if !can_assign_operational_role(auth.role, &assignee_role) {
        return Err(err(
            StatusCode::FORBIDDEN,
            "Tasks can only be assigned to the same or a lower role",
        ));
    }
    Ok(assigned_to)
}

#[allow(clippy::result_large_err)]
pub(super) fn requested_assignee(
    auth: &AuthUser,
    requested: Option<Uuid>,
) -> Result<Uuid, axum::response::Response> {
    Ok(requested.unwrap_or(auth.user_id))
}

pub(super) async fn validate_active_operational_assignee_in_transaction(
    tx: &mut Transaction<'_, Postgres>,
    actor_role: Role,
    assigned_to: Uuid,
) -> Result<(), axum::response::Response> {
    let assignee_role = sqlx::query_scalar::<_, String>(
        "SELECT role FROM users WHERE id = $1 AND is_active = true AND role IN ('ceo', 'ceo_assistant', 'billing', 'patient_manager', 'sales', 'concierge', 'teamlead_interpreter', 'interpreter')",
    )
    .bind(assigned_to)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, assigned_to = %assigned_to, "validate operational item assignee");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    let Some(assignee_role) = assignee_role else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "assigned_to must reference an active task-manager user",
        ));
    };
    if !can_assign_operational_role(actor_role, &assignee_role) {
        return Err(err(
            StatusCode::FORBIDDEN,
            "Tasks can only be assigned to the same or a lower role",
        ));
    }
    Ok(())
}

pub(super) fn can_link_concierge_service(role: Role) -> bool {
    matches!(role, Role::Ceo | Role::PatientManager | Role::Concierge)
}

pub(super) async fn ensure_project_access_in_transaction(
    tx: &mut Transaction<'_, Postgres>,
    project_id: Uuid,
    actor_id: Uuid,
    is_ceo: bool,
    is_concierge: bool,
) -> Result<(), axum::response::Response> {
    let accessible = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
             SELECT 1
             FROM crm_projects project
             WHERE project.id = $1
               AND project.archived_at IS NULL
               AND (CASE WHEN $4::boolean THEN project.created_by = $3 ELSE ($2::boolean OR project.owner_id = $3 OR EXISTS (
                 SELECT 1 FROM crm_project_members member
                 WHERE member.project_id = project.id AND member.user_id = $3
               )) END)
           )"#,
    )
    .bind(project_id)
    .bind(is_ceo)
    .bind(actor_id)
    .bind(is_concierge)
    .fetch_one(&mut **tx)
    .await
    .unwrap_or(false);
    if accessible {
        Ok(())
    } else {
        Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "project_id must reference an accessible project",
        ))
    }
}

pub(super) fn can_edit_checklist_step(
    actor_id: Uuid,
    step_author: Uuid,
    manages_task: bool,
) -> bool {
    actor_id == step_author || manages_task
}

pub(super) async fn actor_manages_task(
    conn: &mut sqlx::PgConnection,
    auth: &AuthUser,
    item_id: Uuid,
) -> Result<bool, axum::response::Response> {
    let row = sqlx::query_as::<_, (Uuid, String)>(
        r#"SELECT task.assigned_by, creator.role::text
           FROM tasks task
           JOIN users creator ON creator.id = task.assigned_by
           WHERE task.id = $1"#,
    )
    .bind(item_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, item_id = %item_id, "load task creator for a checklist change");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    let Some((assigned_by, assigned_by_role)) = row else {
        return Ok(false);
    };
    let scope = load_task_scope(&mut *conn, auth, item_id).await?;
    Ok(can_mutate_operational_item(
        auth,
        assigned_by,
        &assigned_by_role,
        scope,
    ))
}

pub(super) const CHECKLIST_STEP_AUTHOR_ONLY: &str = "Only the step's author, the task creator or a higher role can edit or delete this checklist step";

#[allow(clippy::result_large_err)]
pub(super) fn require_operational_role(auth: &AuthUser) -> Result<(), axum::response::Response> {
    auth.require_capability(Capability::TasksUse)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskScope {
    pub(super) project_access: bool,
    pub(super) patient_access: bool,
    pub(super) has_patient: bool,
    pub(super) patient_denied: bool,
}

impl TaskScope {
    pub(super) const NONE: Self = Self {
        project_access: false,
        patient_access: false,
        has_patient: true,
        patient_denied: false,
    };

    pub const PATIENT_OPENED: Self = Self {
        project_access: false,
        patient_access: true,
        has_patient: true,
        patient_denied: false,
    };

    pub(super) fn from_row(row: &sqlx::postgres::PgRow) -> Self {
        let patient_denied = row.try_get::<bool, _>("patient_denied").unwrap_or(false);
        Self {
            project_access: row.try_get::<bool, _>("project_access").unwrap_or(false),
            patient_access: !patient_denied
                && row.try_get::<bool, _>("patient_access").unwrap_or(false),
            has_patient: row.try_get::<bool, _>("has_patient").unwrap_or(true),
            patient_denied,
        }
    }

    pub(super) fn with_patient_denied(mut self, denied: bool) -> Self {
        if denied {
            self.patient_access = false;
            self.patient_denied = true;
        }
        self
    }
}

pub(super) struct TaskPatientVisibility<R> {
    pub(super) every: bool,
    pub(super) none: bool,
    pub(super) rules: Option<R>,
    pub(super) baseline_every: bool,
    pub(super) baseline: HashSet<Uuid>,
}

impl<R: crate::PatientViewRuleLookup> TaskPatientVisibility<R> {
    pub(super) async fn load<D>(
        state: &AppState,
        auth: &AuthUser,
        deps: &D,
    ) -> Result<Self, axum::response::Response>
    where
        D: ConciergeOperationalItemsDeps<PatientViewRules = R>,
    {
        let mut visibility = Self {
            every: auth.role == Role::Ceo,
            none: !auth.can(Capability::PatientsView),
            rules: None,
            baseline_every: !access::requires_patient_assignment(auth.role),
            baseline: HashSet::new(),
        };
        if visibility.every || visibility.none {
            return Ok(visibility);
        }
        visibility.rules = Some(deps.load_patient_view_rule_scope(state, auth).await?);
        if !visibility.baseline_every {
            let failed = |error: sqlx::Error| {
                tracing::error!(error = %error, user_id = %auth.user_id, "load task patient visibility");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
            };
            visibility.baseline =
                access::load_active_patient_assignment_set(&state.db, auth.user_id)
                    .await
                    .map_err(failed)?;
            if auth.role == Role::Concierge {
                visibility.baseline.extend(
                    access::load_active_concierge_task_patient_access_set(&state.db, auth.user_id)
                        .await
                        .map_err(failed)?,
                );
            }
        }
        Ok(visibility)
    }

    pub(super) fn allows(&self, patient_id: Uuid) -> bool {
        if self.every {
            return true;
        }
        if self.none {
            return false;
        }
        self.rules
            .as_ref()
            .and_then(|rules| rules.decision(patient_id))
            .unwrap_or_else(|| self.baseline_every || self.baseline.contains(&patient_id))
    }

    pub(super) fn is_explicitly_denied(&self, patient_id: Uuid) -> bool {
        !self.every
            && self
                .rules
                .as_ref()
                .is_some_and(|rules| rules.decision(patient_id) == Some(false))
    }
}

pub(super) async fn is_patient_explicitly_denied<'e, E>(
    executor: E,
    auth: &AuthUser,
    patient_id: Option<Uuid>,
) -> Result<bool, axum::response::Response>
where
    E: sqlx::Executor<'e, Database = Postgres>,
{
    let Some(patient_id) = patient_id else {
        return Ok(false);
    };
    if auth.role == Role::Ceo {
        return Ok(false);
    }
    let effect: Option<String> = sqlx::query_scalar(
        r#"WITH candidates AS (
               SELECT direct.effect,
                      2::int AS source_priority,
                      CASE direct.scope_type WHEN 'record' THEN 2 ELSE 1 END AS specificity
               FROM staff_user_access_rules direct
               WHERE direct.user_id = $1
                 AND direct.granted_for_role = $2
                 AND direct.resource_type = 'patient'
                 AND direct.capability = 'view'
                 AND direct.revoked_at IS NULL
                 AND direct.valid_from <= now()
                 AND (direct.valid_until IS NULL OR direct.valid_until > now())
                 AND (
                      direct.scope_type = 'all'
                      OR (direct.scope_type = 'record' AND direct.resource_id = $3)
                 )

               UNION ALL

               SELECT rule.effect,
                      1::int AS source_priority,
                      CASE rule.scope_type WHEN 'record' THEN 2 ELSE 1 END AS specificity
               FROM staff_access_profile_assignments assignment
               JOIN staff_access_profiles profile
                 ON profile.id = assignment.profile_id
                AND profile.is_active = true
               JOIN staff_access_profile_roles profile_role
                 ON profile_role.profile_id = profile.id
                AND profile_role.role = $2
               JOIN staff_access_profile_rules rule
                 ON rule.profile_id = profile.id
               WHERE assignment.user_id = $1
                 AND assignment.assigned_for_role = $2
                 AND assignment.revoked_at IS NULL
                 AND assignment.valid_from <= now()
                 AND (assignment.valid_until IS NULL OR assignment.valid_until > now())
                 AND rule.resource_type = 'patient'
                 AND rule.capability = 'view'
                 AND (
                      rule.scope_type = 'all'
                      OR (rule.scope_type = 'record' AND rule.resource_id = $3)
                 )
           )
           SELECT effect
           FROM candidates
           ORDER BY source_priority DESC,
                    specificity DESC,
                    CASE effect WHEN 'deny' THEN 1 ELSE 0 END DESC
           LIMIT 1"#,
    )
    .bind(auth.user_id)
    .bind(auth.role.as_str())
    .bind(patient_id)
    .fetch_optional(executor)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, user_id = %auth.user_id, patient_id = %patient_id, "evaluate patient deny rule for operational task");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    Ok(effect.as_deref() == Some("deny"))
}

pub(super) async fn ensure_task_patient_access<D: ConciergeOperationalItemsDeps>(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    deps: &D,
) -> Result<(), axum::response::Response> {
    let exists =
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM patients WHERE id = $1)")
            .bind(patient_id)
            .fetch_one(&state.db)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, patient_id = %patient_id, "validate task patient");
                err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
            })?;
    if !exists {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "patient_id must reference a patient",
        ));
    }
    if auth.can(Capability::PatientsView)
        && deps.has_patient_access(state, auth, patient_id).await?
    {
        Ok(())
    } else {
        Err(err(
            StatusCode::FORBIDDEN,
            "A task can only name a patient you have access to",
        ))
    }
}

pub(super) const TASK_SCOPE_QUERY: &str = r#"SELECT task.patient_id,
          task.patient_id IS NOT NULL AS has_patient,
          EXISTS (
              SELECT 1
              FROM crm_projects visible_project
              WHERE visible_project.id = task.project_id
                AND visible_project.archived_at IS NULL
                AND (
                    CASE WHEN (SELECT role FROM users WHERE id = $2) = 'concierge' THEN (visible_project.created_by = $2 OR EXISTS (SELECT 1 FROM crm_project_members concierge_member WHERE concierge_member.project_id = visible_project.id AND concierge_member.user_id = $2)) ELSE (visible_project.owner_id = $2
                    OR EXISTS (
                        SELECT 1 FROM crm_project_members visible_member
                        WHERE visible_member.project_id = visible_project.id
                          AND visible_member.user_id = $2
                    )) END
                )
          ) AS project_access,
          EXISTS (
              SELECT 1
              FROM patient_assignments visible_assignment
              WHERE visible_assignment.patient_id = task.patient_id
                AND visible_assignment.user_id = $2
                AND visible_assignment.revoked_at IS NULL
          ) AS patient_access,
          (task.patient_id IS NOT NULL
           AND $3::text <> 'ceo'
           AND COALESCE((
               SELECT candidate.effect = 'deny'
               FROM (
                   SELECT direct.effect,
                          2::int AS source_priority,
                          CASE direct.scope_type WHEN 'record' THEN 2 ELSE 1 END AS specificity
                   FROM staff_user_access_rules direct
                   WHERE direct.user_id = $2
                     AND direct.granted_for_role = $3
                     AND direct.resource_type = 'patient'
                     AND direct.capability = 'view'
                     AND direct.revoked_at IS NULL
                     AND direct.valid_from <= now()
                     AND (direct.valid_until IS NULL OR direct.valid_until > now())
                     AND (
                          direct.scope_type = 'all'
                          OR (direct.scope_type = 'record' AND direct.resource_id = task.patient_id)
                     )
                   UNION ALL
                   SELECT rule.effect,
                          1::int AS source_priority,
                          CASE rule.scope_type WHEN 'record' THEN 2 ELSE 1 END AS specificity
                   FROM staff_access_profile_assignments assignment
                   JOIN staff_access_profiles profile
                     ON profile.id = assignment.profile_id
                    AND profile.is_active = true
                   JOIN staff_access_profile_roles profile_role
                     ON profile_role.profile_id = profile.id
                    AND profile_role.role = $3
                   JOIN staff_access_profile_rules rule
                     ON rule.profile_id = profile.id
                   WHERE assignment.user_id = $2
                     AND assignment.assigned_for_role = $3
                     AND assignment.revoked_at IS NULL
                     AND assignment.valid_from <= now()
                     AND (assignment.valid_until IS NULL OR assignment.valid_until > now())
                     AND rule.resource_type = 'patient'
                     AND rule.capability = 'view'
                     AND (
                          rule.scope_type = 'all'
                          OR (rule.scope_type = 'record' AND rule.resource_id = task.patient_id)
                     )
               ) candidate
               ORDER BY candidate.source_priority DESC,
                        candidate.specificity DESC,
                        CASE candidate.effect WHEN 'deny' THEN 1 ELSE 0 END DESC
               LIMIT 1
           ), false)) AS patient_denied
   FROM tasks task
   WHERE task.id = $1"#;

pub(super) async fn load_task_scope<'e, E>(
    executor: E,
    auth: &AuthUser,
    item_id: Uuid,
) -> Result<TaskScope, axum::response::Response>
where
    E: sqlx::Executor<'e, Database = Postgres>,
{
    let row = sqlx::query(TASK_SCOPE_QUERY)
        .bind(item_id)
        .bind(auth.user_id)
        .bind(auth.role.as_str())
        .fetch_optional(executor)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, item_id = %item_id, "load operational task scope");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        })?;
    Ok(row.as_ref().map_or(TaskScope::NONE, TaskScope::from_row))
}

pub fn can_mutate_operational_item(
    auth: &AuthUser,
    assigned_by: Uuid,
    assigned_by_role: &str,
    scope: TaskScope,
) -> bool {
    if scope.patient_denied {
        return false;
    }
    if auth.user_id == assigned_by {
        return true;
    }
    can_manage_operational_role(auth.role, assigned_by_role) && rank_reaches_task(auth.role, scope)
}

pub(super) struct OperationalItemDeletion<'a> {
    pub(super) assigned_by: Uuid,
    pub(super) assigned_by_role: &'a str,
    pub(super) scope: TaskScope,
    pub(super) status: &'a str,
    pub(super) archived: bool,
    pub(super) has_work: bool,
    pub(super) has_children: bool,
    pub(super) workflow_checklist_task: bool,
}

pub(super) const WORKFLOW_CHECKLIST_TASK_DELETE_MESSAGE: &str = "This task belongs to an order or patient checklist item and cannot be deleted; mark the checklist item as not required instead";

pub(super) const WORKFLOW_CHECKLIST_TASK_DELETE_CODE: &str = "workflow_checklist_task_delete";

pub(super) fn validate_operational_item_deletion(
    auth: &AuthUser,
    task: &OperationalItemDeletion<'_>,
) -> Result<(), (StatusCode, &'static str)> {
    if !can_mutate_operational_item(auth, task.assigned_by, task.assigned_by_role, task.scope) {
        return Err((
            StatusCode::FORBIDDEN,
            "Only the task creator or a higher role can delete this task",
        ));
    }
    if task.workflow_checklist_task {
        return Err((StatusCode::CONFLICT, WORKFLOW_CHECKLIST_TASK_DELETE_MESSAGE));
    }
    if task.archived {
        return Err((
            StatusCode::CONFLICT,
            "Restore the archived task before deleting it",
        ));
    }
    if task.has_children {
        return Err((
            StatusCode::CONFLICT,
            "Delete subtasks and events before deleting this task",
        ));
    }
    let concierge_creator = auth.role == Role::Concierge && auth.user_id == task.assigned_by;
    if !concierge_creator && (task.status != "open" || task.has_work) {
        return Err((
            StatusCode::CONFLICT,
            "Only an untouched open task can be deleted; cancel or archive it instead",
        ));
    }
    Ok(())
}

pub(super) fn operational_role_name(role: Role) -> Option<&'static str> {
    match role {
        Role::Ceo => Some("ceo"),
        Role::CeoAssistant => Some("ceo_assistant"),
        Role::Billing => Some("billing"),
        Role::PatientManager => Some("patient_manager"),
        Role::Sales => Some("sales"),
        Role::Concierge => Some("concierge"),
        Role::TeamleadInterpreter => Some("teamlead_interpreter"),
        Role::Interpreter => Some("interpreter"),
        _ => None,
    }
}

pub fn can_manage_operational_role(actor_role: Role, creator_role: &str) -> bool {
    match actor_role {
        Role::Ceo => true,
        Role::Billing | Role::PatientManager | Role::Sales => creator_role == "concierge",
        Role::TeamleadInterpreter => creator_role == "interpreter",
        _ => false,
    }
}

pub(super) fn rank_reaches_task(actor_role: Role, scope: TaskScope) -> bool {
    let shared_without_patient = scope.project_access && !scope.has_patient;
    match actor_role {
        Role::Ceo | Role::TeamleadInterpreter => true,
        Role::PatientManager => scope.patient_access || shared_without_patient,
        Role::Billing | Role::Sales => shared_without_patient,
        _ => false,
    }
}

pub(super) fn can_assign_operational_role(actor_role: Role, target_role: &str) -> bool {
    let Some(actor_role_name) = operational_role_name(actor_role) else {
        return false;
    };
    if actor_role_name == target_role {
        return true;
    }
    match actor_role {
        Role::Ceo => matches!(
            target_role,
            "ceo_assistant"
                | "billing"
                | "patient_manager"
                | "sales"
                | "concierge"
                | "teamlead_interpreter"
                | "interpreter"
        ),
        Role::CeoAssistant | Role::Billing | Role::PatientManager | Role::Sales => {
            target_role == "concierge"
        }
        Role::TeamleadInterpreter => target_role == "interpreter",
        _ => false,
    }
}

pub(super) fn patient_scope_opens_tasks(role: Role) -> bool {
    matches!(role, Role::PatientManager | Role::TeamleadInterpreter)
}

pub(super) fn sees_every_operational_item(role: Role) -> bool {
    matches!(role, Role::Ceo | Role::CeoAssistant)
}

pub(super) fn can_collaborate_on_operational_item(
    auth: &AuthUser,
    assigned_to: Uuid,
    assigned_by: Uuid,
    assigned_by_role: &str,
    scope: TaskScope,
) -> bool {
    if scope.patient_denied {
        return false;
    }
    auth.user_id == assigned_to
        || can_mutate_operational_item(auth, assigned_by, assigned_by_role, scope)
}

pub(super) fn can_view_operational_item(
    auth: &AuthUser,
    assigned_to: Uuid,
    assigned_by: Uuid,
    assigned_by_role: &str,
    scope: TaskScope,
) -> bool {
    if scope.patient_denied {
        return false;
    }
    sees_every_operational_item(auth.role)
        || can_collaborate_on_operational_item(
            auth,
            assigned_to,
            assigned_by,
            assigned_by_role,
            scope,
        )
        || scope.project_access
        || (scope.patient_access && patient_scope_opens_tasks(auth.role))
}

pub fn is_allowed_status_transition(from: &str, to: &str, can_review: bool) -> bool {
    if from == to {
        return true;
    }
    if matches!(
        (from, to),
        ("open" | "in_progress", "on_hold") | ("on_hold", "in_progress")
    ) {
        return true;
    }
    if can_review {
        return matches!(
            (from, to),
            ("open", "in_progress")
                | ("on_hold", "open" | "cancelled")
                | ("open", "cancelled")
                | ("in_progress", "open")
                | ("in_progress", "review")
                | ("in_progress", "completed")
                | ("in_progress", "cancelled")
                | ("review", "in_progress")
                | ("review", "completed")
                | ("review", "cancelled")
                | ("completed", "in_progress")
                | ("cancelled", "open")
        );
    }
    matches!(
        (from, to),
        ("open", "in_progress") | ("in_progress", "review") | ("review", "in_progress")
    )
}
