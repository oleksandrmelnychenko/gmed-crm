use super::*;

fn patient_notice_texts(
    kind: &str,
    title: &str,
    body: &str,
) -> (
    crate::patient_notice_language::Texts,
    crate::patient_notice_language::Texts,
) {
    use crate::patient_notice_language::Texts;
    match kind {
        "recommendation_updated" => (
            Texts::new(
                "Empfehlung geändert",
                "Рекомендация изменена",
                "Рекомендацію змінено",
                title,
            ),
            Texts::new(
                "Ihr Betreuungsteam hat eine Empfehlung geändert.",
                "Команда сопровождения изменила рекомендацию.",
                "Команда супроводу змінила рекомендацію.",
                body,
            ),
        ),
        "recommendation_withdrawn" => (
            Texts::new(
                "Empfehlung zurückgezogen",
                "Рекомендация отозвана",
                "Рекомендацію відкликано",
                title,
            ),
            Texts::new(
                "Ihr Betreuungsteam hat eine Empfehlung zurückgezogen.",
                "Команда сопровождения отозвала рекомендацию.",
                "Команда супроводу відкликала рекомендацію.",
                body,
            ),
        ),
        "recommendation_due_soon" => (
            Texts::new(
                "Empfehlung bald fällig",
                "Скоро срок рекомендации",
                "Незабаром термін рекомендації",
                "Recommendation due soon",
            ),
            Texts::same(body),
        ),
        "recommendation_due_today" => (
            Texts::new(
                "Empfehlung heute fällig",
                "Срок рекомендации сегодня",
                "Термін рекомендації сьогодні",
                "Recommendation due today",
            ),
            Texts::same(body),
        ),
        _ => (Texts::same(title), Texts::same(body)),
    }
}

pub(super) async fn notify_patient_users(
    state: &AppState,
    patient_id: Uuid,
    recommendation_id: Uuid,
    kind: &str,
    title: &str,
    body: &str,
    params: &Value,
) {
    let (title_texts, body_texts) = patient_notice_texts(kind, title, body);
    let insert_sql = format!(
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, patient_id, params)
           SELECT pa.user_id, $2,
                  {title_sql},
                  {body_sql},
                  'recommendation', $5, $1, $6
           FROM patient_assignments pa
           JOIN users u ON u.id = pa.user_id
           WHERE pa.patient_id = $1
             AND pa.revoked_at IS NULL
             AND u.is_active = true
             AND u.role = 'patient'
           RETURNING id, user_id"#,
        title_sql = crate::patient_notice_language::text_sql("$3", "u", "pa.patient_id"),
        body_sql = crate::patient_notice_language::text_sql("$4", "u", "pa.patient_id"),
    );
    if let Ok(rows) = sqlx::query(sqlx::AssertSqlSafe::<&str>(&insert_sql))
        .bind(patient_id)
        .bind(kind)
        .bind(title_texts.to_json())
        .bind(body_texts.to_json())
        .bind(recommendation_id)
        .bind(params.clone())
        .fetch_all(&state.db)
        .await
    {
        publish_notification_rows(state, rows).await;
    }
}

pub(super) async fn notify_assigned_staff(
    state: &AppState,
    patient_id: Uuid,
    recommendation_id: Uuid,
    kind: &str,
    title: &str,
    body: &str,
    params: &Value,
) {
    notify_assigned_staff_excluding(
        state,
        patient_id,
        recommendation_id,
        kind,
        title,
        body,
        params,
        None,
        true,
    )
    .await;
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn notify_assigned_staff_excluding(
    state: &AppState,
    patient_id: Uuid,
    recommendation_id: Uuid,
    kind: &str,
    title: &str,
    body: &str,
    params: &Value,
    exclude_user_id: Option<Uuid>,
    patient_request: bool,
) {
    let mut enriched_params = params.clone();
    if let Some(obj) = enriched_params.as_object_mut() {
        obj.entry("patient_id")
            .or_insert_with(|| json!(patient_id.to_string()));
    }
    let allowed_user_ids = if patient_request {
        match crate::routes::portal_requests::patient_request_recipients(
            &state.db,
            patient_id,
            exclude_user_id,
        )
        .await
        {
            Ok(ids) => ids,
            Err(_) => return,
        }
    } else {
        match assigned_staff_recipients(state, patient_id, exclude_user_id).await {
            Some(ids) => ids,
            None => return,
        }
    };
    if allowed_user_ids.is_empty() {
        return;
    }
    insert_staff_notifications(
        state,
        patient_id,
        recommendation_id,
        kind,
        title,
        body,
        &enriched_params,
        &allowed_user_ids,
    )
    .await;
}

async fn assigned_staff_recipients(
    state: &AppState,
    patient_id: Uuid,
    exclude_user_id: Option<Uuid>,
) -> Option<Vec<Uuid>> {
    let candidates = match sqlx::query(
        r#"SELECT DISTINCT pa.user_id, u.role
           FROM patient_assignments pa
           JOIN users u ON u.id = pa.user_id
           WHERE pa.patient_id = $1
             AND pa.revoked_at IS NULL
             AND u.is_active = true
             AND u.role IN ('patient_manager', 'ceo')
             AND ($2::uuid IS NULL OR pa.user_id <> $2)"#,
    )
    .bind(patient_id)
    .bind(exclude_user_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(_) => return None,
    };
    let mut allowed_user_ids = Vec::with_capacity(candidates.len());
    for row in candidates {
        let Ok(user_id) = row.try_get::<Uuid, _>("user_id") else {
            continue;
        };
        let role_name = row.try_get::<String, _>("role").unwrap_or_default();
        let Some(role) = Role::parse(&role_name) else {
            continue;
        };
        if role != Role::Ceo
            && crate::access::staff_user_denied_patient_view(&state.db, user_id, role, patient_id)
                .await
                .unwrap_or(true)
        {
            continue;
        }
        allowed_user_ids.push(user_id);
    }
    Some(allowed_user_ids)
}

#[allow(clippy::too_many_arguments)]
async fn insert_staff_notifications(
    state: &AppState,
    patient_id: Uuid,
    recommendation_id: Uuid,
    kind: &str,
    title: &str,
    body: &str,
    enriched_params: &Value,
    allowed_user_ids: &[Uuid],
) {
    if let Ok(rows) = sqlx::query(
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, patient_id, params)
           SELECT recipient_id, $2, $3, $4, 'recommendation', $5, $6, $7
           FROM unnest($1::uuid[]) AS recipient_id
           RETURNING id, user_id"#,
    )
    .bind(allowed_user_ids)
    .bind(kind)
    .bind(title)
    .bind(body)
    .bind(recommendation_id)
    .bind(patient_id)
    .bind(enriched_params)
    .fetch_all(&state.db)
    .await
    {
        publish_notification_rows(state, rows).await;
    }
}

pub(super) async fn publish_notification_rows(state: &AppState, rows: Vec<sqlx::postgres::PgRow>) {
    for row in rows {
        let notification_id = row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil());
        let user_id = row
            .try_get::<Uuid, _>("user_id")
            .unwrap_or_else(|_| Uuid::nil());
        if notification_id != Uuid::nil() && user_id != Uuid::nil() {
            crate::realtime::publish_notification_event(
                state,
                user_id,
                "notification.created",
                Some(notification_id),
                json!({
                    "entity_type": "recommendation",
                }),
            )
            .await;
        }
    }
}
