use super::*;

pub(super) fn patient_service_status_labels(status: &str) -> [&'static str; 4] {
    match status {
        "planned" => ["geplant", "запланирован", "заплановано", "planned"],
        "booked" => [
            "beim Partner angefragt",
            "бронь запрошена",
            "бронювання запитано",
            "booking requested",
        ],
        "confirmed" => ["bestätigt", "подтверждён", "підтверджено", "confirmed"],
        "in_service" => ["in Bearbeitung", "в работе", "в роботі", "in progress"],
        "completed" => ["abgeschlossen", "выполнен", "виконано", "completed"],
        "cancelled" => ["storniert", "отменён", "скасовано", "cancelled"],
        _ => ["aktualisiert", "обновлён", "оновлено", "updated"],
    }
}

pub(super) fn patient_service_time(value: Option<chrono::DateTime<chrono::Utc>>) -> Option<String> {
    value.map(|instant| {
        crate::app_time::local(instant)
            .format("%d.%m.%Y %H:%M")
            .to_string()
    })
}

pub(super) fn patient_service_notice_texts(
    title: &str,
    status_changed: bool,
    status: &str,
    starts_at: Option<&str>,
    previous_starts_at: Option<&str>,
) -> (PatientNoticeTexts, PatientNoticeTexts) {
    if status_changed {
        let [status_de, status_ru, status_uk, status_en] = patient_service_status_labels(status);
        let when = starts_at
            .map(|value| format!(" · {value}"))
            .unwrap_or_default();
        return (
            PatientNoticeTexts::new(
                "Status des Services geändert",
                "Статус сервиса изменён",
                "Статус сервісу змінено",
                "Service status changed",
            ),
            PatientNoticeTexts::new(
                format!("{title}: {status_de}{when}"),
                format!("{title}: {status_ru}{when}"),
                format!("{title}: {status_uk}{when}"),
                format!("{title}: {status_en}{when}"),
            ),
        );
    }
    let when = match (previous_starts_at, starts_at) {
        (Some(previous), Some(current)) if previous != current => {
            let moved = format!("{previous} → {current}");
            [moved.clone(), moved.clone(), moved.clone(), moved]
        }
        (_, Some(current)) => [
            current.to_string(),
            current.to_string(),
            current.to_string(),
            current.to_string(),
        ],
        (_, None) => [
            "Zeit wird noch abgestimmt".to_string(),
            "время уточняется".to_string(),
            "час уточнюється".to_string(),
            "time to be confirmed".to_string(),
        ],
    };
    let [when_de, when_ru, when_uk, when_en] = when;
    (
        PatientNoticeTexts::new(
            "Zeit des Services geändert",
            "Время сервиса изменено",
            "Час сервісу змінено",
            "Service time changed",
        ),
        PatientNoticeTexts::new(
            format!("{title}: {when_de}"),
            format!("{title}: {when_ru}"),
            format!("{title}: {when_uk}"),
            format!("{title}: {when_en}"),
        ),
    )
}

pub(crate) async fn notify_patient_of_service_change(
    state: &AppState,
    before: &sqlx::postgres::PgRow,
    after: &sqlx::postgres::PgRow,
    actor_id: Uuid,
) {
    type Instant = Option<chrono::DateTime<chrono::Utc>>;
    let status_before = before.try_get::<String, _>("status").unwrap_or_default();
    let status_after = after.try_get::<String, _>("status").unwrap_or_default();
    let starts_before = before
        .try_get::<Instant, _>("starts_at")
        .unwrap_or_default();
    let starts_after = after.try_get::<Instant, _>("starts_at").unwrap_or_default();
    let ends_before = before.try_get::<Instant, _>("ends_at").unwrap_or_default();
    let ends_after = after.try_get::<Instant, _>("ends_at").unwrap_or_default();
    let status_changed = status_before != status_after;
    let time_changed = starts_before != starts_after || ends_before != ends_after;
    if !status_changed && !time_changed {
        return;
    }
    let (Ok(service_id), Ok(patient_id)) = (
        after.try_get::<Uuid, _>("id"),
        after.try_get::<Uuid, _>("patient_id"),
    ) else {
        return;
    };
    let title = after.try_get::<String, _>("title").unwrap_or_default();
    let starts_text = patient_service_time(starts_after);
    let previous_starts_text = patient_service_time(starts_before);
    let (notice_title, notice_body) = patient_service_notice_texts(
        &title,
        status_changed,
        &status_after,
        starts_text.as_deref(),
        previous_starts_text.as_deref(),
    );
    let kind = if status_changed {
        "patient_service_status_changed"
    } else {
        "patient_service_rescheduled"
    };
    let params = serde_json::json!({
        "service_title": title,
        "status": status_after,
        "previous_status": status_before,
        "starts_at": starts_after.map(|value| value.to_rfc3339()),
        "ends_at": ends_after.map(|value| value.to_rfc3339()),
        "previous_starts_at": starts_before.map(|value| value.to_rfc3339()),
        "previous_ends_at": ends_before.map(|value| value.to_rfc3339()),
    });
    deliver_patient_service_notice(
        state,
        service_id,
        patient_id,
        kind,
        &notice_title,
        &notice_body,
        params,
        actor_id,
    )
    .await;
}

pub(super) fn patient_service_added_texts(
    title: &str,
    starts_at: Option<&str>,
) -> (PatientNoticeTexts, PatientNoticeTexts) {
    let [when_de, when_ru, when_uk, when_en] = match starts_at {
        Some(value) => [
            value.to_string(),
            value.to_string(),
            value.to_string(),
            value.to_string(),
        ],
        None => [
            "Zeit wird noch abgestimmt".to_string(),
            "время уточняется".to_string(),
            "час уточнюється".to_string(),
            "time to be confirmed".to_string(),
        ],
    };
    (
        PatientNoticeTexts::new(
            "Neuer Service geplant",
            "Добавлен новый сервис",
            "Додано новий сервіс",
            "New service added",
        ),
        PatientNoticeTexts::new(
            format!("{title}: {when_de}"),
            format!("{title}: {when_ru}"),
            format!("{title}: {when_uk}"),
            format!("{title}: {when_en}"),
        ),
    )
}

pub(super) async fn notify_patient_of_new_service(
    state: &AppState,
    service: &sqlx::postgres::PgRow,
    actor_id: Uuid,
) {
    type Instant = Option<chrono::DateTime<chrono::Utc>>;
    let source = service
        .try_get::<String, _>("request_source")
        .unwrap_or_default();
    if source == "patient_portal" {
        return;
    }
    let (Ok(service_id), Ok(patient_id)) = (
        service.try_get::<Uuid, _>("id"),
        service.try_get::<Uuid, _>("patient_id"),
    ) else {
        return;
    };
    let title = service.try_get::<String, _>("title").unwrap_or_default();
    let starts_at = service
        .try_get::<Instant, _>("starts_at")
        .unwrap_or_default();
    let ends_at = service.try_get::<Instant, _>("ends_at").unwrap_or_default();
    let status = service.try_get::<String, _>("status").unwrap_or_default();
    let starts_text = patient_service_time(starts_at);
    let (notice_title, notice_body) = patient_service_added_texts(&title, starts_text.as_deref());
    let params = serde_json::json!({
        "service_title": title,
        "status": status,
        "starts_at": starts_at.map(|value| value.to_rfc3339()),
        "ends_at": ends_at.map(|value| value.to_rfc3339()),
    });
    deliver_patient_service_notice(
        state,
        service_id,
        patient_id,
        "patient_service_added",
        &notice_title,
        &notice_body,
        params,
        actor_id,
    )
    .await;
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn deliver_patient_service_notice(
    state: &AppState,
    service_id: Uuid,
    patient_id: Uuid,
    kind: &str,
    notice_title: &PatientNoticeTexts,
    notice_body: &PatientNoticeTexts,
    params: serde_json::Value,
    actor_id: Uuid,
) {
    let insert_sql = format!(
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, patient_id, params)
           SELECT DISTINCT u.id, $2::text,
                  {title_sql},
                  {body_sql},
                  'concierge_service'::text, cs.id, cs.patient_id, $5::jsonb
           FROM concierge_services cs
           LEFT JOIN appointments a ON a.id = cs.appointment_id
           JOIN patient_assignments pa ON pa.patient_id = cs.patient_id
           JOIN users u ON u.id = pa.user_id
           WHERE cs.id = $1
             AND (a.id IS NULL OR a.portal_released_at IS NOT NULL)
             AND pa.revoked_at IS NULL
             AND u.is_active = true
             AND u.role = 'patient'
             AND u.id <> $6
           RETURNING id, user_id"#,
        title_sql = crate::patient_notice_language::text_sql("$3", "u", "cs.patient_id"),
        body_sql = crate::patient_notice_language::text_sql("$4", "u", "cs.patient_id"),
    );
    let inserted = sqlx::query(sqlx::AssertSqlSafe::<&str>(&insert_sql))
        .bind(service_id)
        .bind(kind)
        .bind(notice_title.to_json())
        .bind(notice_body.to_json())
        .bind(params)
        .bind(actor_id)
        .fetch_all(&state.db)
        .await;
    let rows = match inserted {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, service_id = %service_id, patient_id = %patient_id, "notify patient about a changed concierge service");
            return;
        }
    };
    for row in &rows {
        let (Ok(notification_id), Ok(user_id)) = (
            row.try_get::<Uuid, _>("id"),
            row.try_get::<Uuid, _>("user_id"),
        ) else {
            continue;
        };
        crate::realtime::publish_notification_event(
            state,
            user_id,
            "notification.created",
            Some(notification_id),
            serde_json::json!({
                "entity_type": "concierge_service",
                "entity_id": service_id,
            }),
        )
        .await;
    }
}
