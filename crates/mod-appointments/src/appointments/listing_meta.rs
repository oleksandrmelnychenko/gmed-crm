use super::*;

pub(super) fn explicit_patient_view_denials(
    view_rule_scope: &PatientViewRuleSummary,
) -> (Vec<Uuid>, bool, Vec<Uuid>) {
    (
        view_rule_scope.denied_record_ids.clone(),
        view_rule_scope.all_decision() == Some(false),
        view_rule_scope.allowed_record_ids.clone(),
    )
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct AppointmentVideoCallSummary {
    pub(super) id: Uuid,
    pub(super) state: &'static str,
    pub(super) ended_at: Option<String>,
    pub(super) end_reason: Option<String>,
    pub(super) duration_seconds: Option<i64>,
}

pub(super) fn build_video_call_summary(
    id: Uuid,
    ended_at: Option<chrono::DateTime<chrono::Utc>>,
    end_reason: Option<String>,
    people_ever: i64,
    talk_seconds: Option<i64>,
) -> AppointmentVideoCallSummary {
    let state = if ended_at.is_some() {
        "ended"
    } else if people_ever >= 2 {
        "active"
    } else {
        "ringing"
    };
    let duration_seconds = if ended_at.is_some() && people_ever >= 2 {
        talk_seconds.map(|seconds| seconds.max(0))
    } else {
        None
    };
    AppointmentVideoCallSummary {
        id,
        state,
        ended_at: ended_at.map(|value| value.to_rfc3339()),
        end_reason,
        duration_seconds,
    }
}

pub(super) async fn load_latest_appointment_video_calls(
    state: &AppState,
    appointment_ids: &[Uuid],
) -> Result<HashMap<Uuid, AppointmentVideoCallSummary>, axum::response::Response> {
    if appointment_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query(
        r#"SELECT DISTINCT ON (c.appointment_id)
                  c.appointment_id,
                  c.id,
                  c.ended_at,
                  c.end_reason,
                  (SELECT count(DISTINCT pr.user_id)
                   FROM video_call_presence pr
                   WHERE pr.call_id = c.id) AS people_ever,
                  (SELECT floor(EXTRACT(EPOCH FROM (
                      (SELECT max(pr.left_at)
                       FROM video_call_presence pr
                       WHERE pr.call_id = c.id)
                      - (SELECT firsts.first_join FROM (
                             SELECT min(pr.joined_at) AS first_join
                             FROM video_call_presence pr
                             WHERE pr.call_id = c.id
                             GROUP BY pr.user_id
                             ORDER BY first_join
                             OFFSET 1 LIMIT 1) firsts)
                  )))::bigint) AS talk_seconds
           FROM video_calls c
           WHERE c.appointment_id = ANY($1::uuid[])
           ORDER BY c.appointment_id,
                    (c.ended_at IS NOT NULL) ASC,
                    c.created_at DESC,
                    c.id DESC"#,
    )
    .bind(appointment_ids)
    .fetch_all(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, "load latest video calls for appointments");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;

    let mut summaries = HashMap::with_capacity(rows.len());
    for row in rows {
        let Ok(appointment_id) = row.try_get::<Uuid, _>("appointment_id") else {
            continue;
        };
        let Ok(call_id) = row.try_get::<Uuid, _>("id") else {
            continue;
        };
        let ended_at: Option<chrono::DateTime<chrono::Utc>> =
            row.try_get("ended_at").unwrap_or_default();
        let end_reason: Option<String> = row.try_get("end_reason").unwrap_or_default();
        let people_ever: i64 = row.try_get("people_ever").unwrap_or(0);
        let talk_seconds: Option<i64> = row.try_get("talk_seconds").unwrap_or_default();
        summaries.insert(
            appointment_id,
            build_video_call_summary(call_id, ended_at, end_reason, people_ever, talk_seconds),
        );
    }
    Ok(summaries)
}

pub(super) async fn list_appointments<D: AppointmentsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListAppointmentsQuery>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AppointmentsView) {
        return e;
    }

    if let Some(ref appointment_type) = query.appointment_type
        && !is_valid_appointment_type(appointment_type)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid type");
    }
    if let Some(ref care_path_kind) = query.care_path_kind
        && !is_valid_care_path_kind(care_path_kind)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid care_path_kind");
    }
    if let Some(ref status) = query.status
        && !is_valid_appointment_status(status)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }

    let date_from = match parse_query_date(query.date_from, "date_from") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let date_to = match parse_query_date(query.date_to, "date_to") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if let Err(message) = validate_query_date_range(date_from, date_to) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, message);
    }
    let (calendar_window, row_cap) = appointment_list_window(date_from, date_to);
    let search_pattern = format!("%{}%", query.search.unwrap_or_default());
    let scope = access::AppointmentScope::for_role(auth.role);
    let view_rule_scope = match deps.load_patient_view_rule_scope(&state, &auth).await {
        Ok(scope) => scope,
        Err(resp) => return resp,
    };
    let (denied_record_ids, deny_all_patients, allowed_record_ids) =
        explicit_patient_view_denials(&view_rule_scope);
    let mask_medical_slots = auth.role == Role::Concierge;

    match sqlx::query(
        r#"SELECT a.id, a.title, a.date, a.end_date, a.time_start, a.time_end, a.all_day, a.is_online, a.appointment_type, a.care_path_kind, a.followup_milestone, a.status,
                  a.location, a.interpreter_response, a.checklist_phase, a.patient_id, a.interpreter_id,
                  a.provider_id, a.doctor_id, a.owner_user_id,
                  -- The visit's own mark, else its order's planning
                  -- (access::APPOINTMENT_INTERPRETER_NEEDED_SQL).
                  COALESCE(
                      a.interpreter_needed,
                      EXISTS (
                          SELECT 1 FROM order_planning_preparation interpreter_need
                          WHERE interpreter_need.order_id = a.order_id
                            AND interpreter_need.interpreter_required
                      )
                  ) AS interpreter_needed,
                  a.recurrence_series_id, a.recurrence_frequency, a.recurrence_interval,
                  a.recurrence_count, a.recurrence_until, a.recurrence_end_mode, a.recurrence_index,
                  CASE
                      WHEN a.recurrence_series_id IS NULL THEN 1
                      ELSE (
                          SELECT COUNT(*)
                          FROM appointments series
                          WHERE series.recurrence_series_id = a.recurrence_series_id
                      )
                  END AS recurrence_series_size,
                  p.first_name, p.last_name, p.patient_id AS patient_code,
                  pr.name AS provider_name,
                  d.name AS primary_doctor_name,
                  NULLIF(concat_ws(', ', NULLIF(btrim(d.name), ''), extra_doctors.additional_doctor_names), '') AS doctor_name,
                  COALESCE(extra_doctors.additional_doctors, '[]'::jsonb) AS additional_doctors,
                  u.name AS interpreter_name,
                  owner.name AS owner_name,
                  owner.role AS owner_role,
                  ($19::boolean AND EXISTS (
                      SELECT 1
                      FROM patient_assignments caller_assignment
                      WHERE caller_assignment.patient_id = a.patient_id
                        AND caller_assignment.user_id = $16
                        AND caller_assignment.revoked_at IS NULL
                  )) AS caller_has_assignment
           FROM appointments a
           JOIN patients p ON p.id = a.patient_id
           LEFT JOIN providers pr ON pr.id = a.provider_id
           LEFT JOIN provider_doctors d ON d.id = a.doctor_id
           LEFT JOIN LATERAL (
               SELECT
                   COALESCE(
                       jsonb_agg(
                           jsonb_build_object(
                               'provider_id', adp.provider_id,
                               'provider_name', adp_provider.name,
                               'doctor_id', adp.doctor_id,
                               'doctor_name', adp_doctor.name
                           )
                           ORDER BY adp.sort_order ASC, adp.created_at ASC, adp_doctor.name ASC
                       ),
                       '[]'::jsonb
                   ) AS additional_doctors,
                   string_agg(
                       adp_doctor.name,
                       ', '
                       ORDER BY adp.sort_order ASC, adp.created_at ASC, adp_doctor.name ASC
                   ) AS additional_doctor_names
               FROM appointment_doctor_participants adp
               JOIN providers adp_provider ON adp_provider.id = adp.provider_id
               JOIN provider_doctors adp_doctor ON adp_doctor.id = adp.doctor_id
               WHERE adp.appointment_id = a.id
                 AND adp.doctor_id IS DISTINCT FROM a.doctor_id
           ) extra_doctors ON TRUE
           LEFT JOIN users u ON u.id = a.interpreter_id
           LEFT JOIN users owner ON owner.id = a.owner_user_id
           WHERE ($1::text = '%%'
                  OR de_normalize(concat_ws(' ',
                       CASE WHEN NOT ($24::boolean AND a.appointment_type = 'medical') THEN a.title END,
                       CASE WHEN NOT ($24::boolean AND a.appointment_type = 'medical') THEN a.location END,
                       CASE WHEN NOT ($24::boolean AND a.appointment_type = 'medical') THEN a.category END,
                       p.first_name, p.last_name, p.patient_id,
                       p.email, p.phone_primary, p.phone_secondary,
                       p.insurance_number, p.insurance_provider,
                       CASE WHEN NOT ($24::boolean AND a.appointment_type = 'medical') THEN pr.name END,
                       CASE WHEN NOT ($24::boolean AND a.appointment_type = 'medical') THEN d.name END,
                       CASE WHEN NOT ($24::boolean AND a.appointment_type = 'medical') THEN extra_doctors.additional_doctor_names END,
                       CASE WHEN NOT ($24::boolean AND a.appointment_type = 'medical') THEN u.name END,
                       CASE WHEN NOT ($24::boolean AND a.appointment_type = 'medical') THEN owner.name END
                     )) LIKE de_normalize($1)
                  OR (length(regexp_replace($1, '\D', '', 'g')) >= 3
                      AND phone_digits(concat_ws(' ', p.phone_primary, p.phone_secondary)) LIKE '%' || regexp_replace($1, '\D', '', 'g') || '%')
           )
             AND ($2::text IS NULL OR a.appointment_type = $2)
             AND ($3::text IS NULL OR (NOT ($24::boolean AND a.appointment_type = 'medical') AND a.care_path_kind = $3))
             AND ($4::text IS NULL OR a.status = $4)
             AND ($5::uuid IS NULL OR a.patient_id = $5)
             AND ($25::uuid IS NULL OR (NOT ($24::boolean AND a.appointment_type = 'medical') AND a.order_id = $25))
             AND ($6::uuid IS NULL OR (NOT ($24::boolean AND a.appointment_type = 'medical') AND a.provider_id = $6))
             AND ($7::uuid IS NULL OR (NOT ($24::boolean AND a.appointment_type = 'medical') AND (
                 a.doctor_id = $7
                 OR EXISTS (
                     SELECT 1
                     FROM appointment_doctor_participants adp_filter
                     WHERE adp_filter.appointment_id = a.id
                       AND adp_filter.doctor_id = $7
                 )
             )))
             AND ($8::uuid IS NULL OR (NOT ($24::boolean AND a.appointment_type = 'medical') AND a.owner_user_id = $8))
             AND ($9::uuid IS NULL OR (NOT ($24::boolean AND a.appointment_type = 'medical') AND a.interpreter_id = $9))
             AND ($10::date IS NULL OR COALESCE(a.end_date, a.date) >= $10)
             AND ($11::date IS NULL OR a.date <= $11)
             AND (
                $12::uuid IS NULL
                OR (
                    NOT ($24::boolean AND a.appointment_type = 'medical')
                    AND EXISTS (
                        WITH RECURSIVE selected_taxonomy AS (
                            SELECT n.id
                            FROM provider_taxonomy_nodes n
                            WHERE n.id = $12
                            UNION ALL
                            SELECT child.id
                            FROM provider_taxonomy_nodes child
                            JOIN selected_taxonomy parent
                              ON child.parent_id = parent.id
                        )
                        SELECT 1
                        FROM provider_taxonomy_assignments pta_filter
                        JOIN selected_taxonomy st
                          ON st.id = pta_filter.taxonomy_node_id
                        WHERE pta_filter.provider_id = a.provider_id
                    )
                )
             )
             AND NOT (a.patient_id = ANY($21::uuid[]))
             AND (NOT $22::boolean OR a.patient_id = ANY($23::uuid[]))
             AND (
                $13::boolean
                OR ($14::boolean AND a.interpreter_id = $16)
                OR ($15::boolean AND a.owner_user_id = $16)
                OR ($19::boolean AND EXISTS (
                    SELECT 1
                    FROM patient_assignments scoped_assignment
                    WHERE scoped_assignment.patient_id = a.patient_id
                      AND scoped_assignment.user_id = $16
                      AND scoped_assignment.revoked_at IS NULL
                ))
                OR ($20::boolean AND (
                    a.interpreter_id IS NOT NULL
                    OR EXISTS (
                        SELECT 1 FROM interpreter_reports team_report
                        WHERE team_report.appointment_id = a.id
                    )
                    -- A visit that waits for its first interpreter
                    -- (access::APPOINTMENT_AWAITS_FIRST_INTERPRETER_SQL).
                    OR (
                        a.appointment_type = 'medical'
                        AND a.status NOT IN ('cancelled', 'completed')
                        AND COALESCE(
                            a.interpreter_needed,
                            EXISTS (
                                SELECT 1 FROM order_planning_preparation interpreter_need
                                WHERE interpreter_need.order_id = a.order_id
                                  AND interpreter_need.interpreter_required
                            )
                        )
                    )
                ))
             )
           ORDER BY CASE WHEN $17::boolean THEN a.date END ASC,
                    CASE WHEN $17::boolean THEN a.time_start END ASC,
                    a.date DESC,
                    a.time_start
           LIMIT $18"#,
    )
    .bind(search_pattern)
    .bind(query.appointment_type)
    .bind(query.care_path_kind)
    .bind(query.status)
    .bind(query.patient_id)
    .bind(query.provider_id)
    .bind(query.doctor_id)
    .bind(query.owner_user_id)
    .bind(query.interpreter_id)
    .bind(date_from)
    .bind(date_to)
    .bind(query.provider_taxonomy_node_id)
    .bind(scope.all)
    .bind(scope.as_interpreter)
    .bind(scope.as_owner)
    .bind(auth.user_id)
    .bind(calendar_window)
    .bind(row_cap)
    .bind(scope.via_patient_assignment)
    .bind(scope.interpreter_team)
    .bind(&denied_record_ids)
    .bind(deny_all_patients)
    .bind(&allowed_record_ids)
    .bind(mask_medical_slots)
    .bind(query.order_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            if calendar_window && rows.len() as i64 >= row_cap {
                tracing::warn!(?date_from, ?date_to, row_cap, "appointment calendar window reached its row cap");
            }
            let mut parsed_rows = Vec::with_capacity(rows.len());
            let mut visible_ids = Vec::with_capacity(rows.len());
            for r in rows {
                let appointment_id: Uuid = match r.try_get("id") {
                    Ok(value) => value,
                    Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
                };
                let patient_id: Uuid = match r.try_get("patient_id") {
                    Ok(value) => value,
                    Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
                };
                let appointment_type = r
                    .try_get::<String, _>("appointment_type")
                    .unwrap_or_default();
                if !is_blocked_slot(&auth, &appointment_type) {
                    visible_ids.push(appointment_id);
                }
                parsed_rows.push((r, appointment_id, patient_id));
            }
            let video_calls = match load_latest_appointment_video_calls(&state, &visible_ids).await {
                Ok(map) => map,
                Err(resp) => return resp,
            };
            let mut items = Vec::with_capacity(parsed_rows.len());
            for (r, appointment_id, patient_id) in parsed_rows {
                items.push(build_appointment_list_json(
                    &auth,
                    &r,
                    appointment_id,
                    patient_id,
                    video_calls.get(&appointment_id),
                ));
            }
            Json(items).into_response()
        }
        Err(e) => { tracing::error!(error = %e, "list appointments"); err(StatusCode::INTERNAL_SERVER_ERROR, "Failed") }
    }
}

pub(super) async fn list_attention_items<D: AppointmentsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListAppointmentsQuery>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::AppointmentsView) {
        return e;
    }

    if let Some(ref appointment_type) = query.appointment_type
        && !is_valid_appointment_type(appointment_type)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid type");
    }
    if let Some(ref care_path_kind) = query.care_path_kind
        && !is_valid_care_path_kind(care_path_kind)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid care_path_kind");
    }
    if let Some(ref status) = query.status
        && !is_valid_appointment_status(status)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }

    let date_from = match parse_query_date(query.date_from, "date_from") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let date_to = match parse_query_date(query.date_to, "date_to") {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if let Err(message) = validate_query_date_range(date_from, date_to) {
        return err(StatusCode::UNPROCESSABLE_ENTITY, message);
    }
    let (calendar_window, row_cap) = appointment_list_window(date_from, date_to);
    let search_pattern = format!("%{}%", query.search.unwrap_or_default());
    let today = berlin_today();
    let preparation_window_end = today + chrono::Days::new(2);
    let scope = access::AppointmentScope::for_role(auth.role);
    let view_rule_scope = match deps.load_patient_view_rule_scope(&state, &auth).await {
        Ok(scope) => scope,
        Err(resp) => return resp,
    };
    let (denied_record_ids, deny_all_patients, allowed_record_ids) =
        explicit_patient_view_denials(&view_rule_scope);
    let mask_medical_slots = auth.role == Role::Concierge;

    match sqlx::query(
        r#"SELECT a.id, a.title, a.date, a.end_date, a.time_start, a.time_end, a.all_day, a.is_online, a.appointment_type, a.care_path_kind, a.followup_milestone, a.status,
                  a.location, a.interpreter_response, a.checklist_phase, a.patient_id, a.interpreter_id,
                  a.provider_id, a.doctor_id, a.owner_user_id,
                  -- The visit's own mark, else its order's planning
                  -- (access::APPOINTMENT_INTERPRETER_NEEDED_SQL).
                  COALESCE(
                      a.interpreter_needed,
                      EXISTS (
                          SELECT 1 FROM order_planning_preparation interpreter_need
                          WHERE interpreter_need.order_id = a.order_id
                            AND interpreter_need.interpreter_required
                      )
                  ) AS interpreter_needed,
                  a.recurrence_series_id, a.recurrence_frequency, a.recurrence_interval,
                  a.recurrence_count, a.recurrence_until, a.recurrence_end_mode, a.recurrence_index,
                  CASE
                      WHEN a.recurrence_series_id IS NULL THEN 1
                      ELSE (
                          SELECT COUNT(*)
                          FROM appointments series
                          WHERE series.recurrence_series_id = a.recurrence_series_id
                      )
                  END AS recurrence_series_size,
                  p.first_name, p.last_name, p.patient_id AS patient_code,
                  pr.name AS provider_name,
                  d.name AS primary_doctor_name,
                  NULLIF(concat_ws(', ', NULLIF(btrim(d.name), ''), extra_doctors.additional_doctor_names), '') AS doctor_name,
                  COALESCE(extra_doctors.additional_doctors, '[]'::jsonb) AS additional_doctors,
                  u.name AS interpreter_name,
                  owner.name AS owner_name,
                  owner.role AS owner_role,
                  COALESCE(owner.is_active, true) AS owner_is_active,
                  COALESCE(checklists.open_count, 0) AS open_checklist_count,
                  COALESCE(tasks.open_count, 0) AS open_task_count,
                  COALESCE(reminders.overdue_count, 0) AS overdue_reminder_count,
                  reminders.next_due_at AS next_reminder_due_at,
                  COALESCE(comms.open_count, 0) AS open_communication_count,
                  comms.next_due_at AS next_communication_due_at,
                  latest_report.approval_status AS latest_report_status,
                  COALESCE(concierge_decisions.pending_count, 0) AS concierge_booking_decision_count,
                  ($21::boolean AND EXISTS (
                      SELECT 1
                      FROM patient_assignments caller_assignment
                      WHERE caller_assignment.patient_id = a.patient_id
                        AND caller_assignment.user_id = $16
                        AND caller_assignment.revoked_at IS NULL
                  )) AS caller_has_assignment
           FROM appointments a
           JOIN patients p ON p.id = a.patient_id
           LEFT JOIN providers pr ON pr.id = a.provider_id
           LEFT JOIN provider_doctors d ON d.id = a.doctor_id
           LEFT JOIN LATERAL (
               SELECT
                   COALESCE(
                       jsonb_agg(
                           jsonb_build_object(
                               'provider_id', adp.provider_id,
                               'provider_name', adp_provider.name,
                               'doctor_id', adp.doctor_id,
                               'doctor_name', adp_doctor.name
                           )
                           ORDER BY adp.sort_order ASC, adp.created_at ASC, adp_doctor.name ASC
                       ),
                       '[]'::jsonb
                   ) AS additional_doctors,
                   string_agg(
                       adp_doctor.name,
                       ', '
                       ORDER BY adp.sort_order ASC, adp.created_at ASC, adp_doctor.name ASC
                   ) AS additional_doctor_names
               FROM appointment_doctor_participants adp
               JOIN providers adp_provider ON adp_provider.id = adp.provider_id
               JOIN provider_doctors adp_doctor ON adp_doctor.id = adp.doctor_id
               WHERE adp.appointment_id = a.id
                 AND adp.doctor_id IS DISTINCT FROM a.doctor_id
           ) extra_doctors ON TRUE
           LEFT JOIN users u ON u.id = a.interpreter_id
           LEFT JOIN users owner ON owner.id = a.owner_user_id
           LEFT JOIN LATERAL (
             SELECT COUNT(*) FILTER (WHERE NOT c.is_completed) AS open_count
             FROM appointment_checklists c
             WHERE c.appointment_id = a.id
           ) checklists ON true
           LEFT JOIN LATERAL (
             SELECT COUNT(*) FILTER (WHERE t.status NOT IN ('completed', 'cancelled')) AS open_count
             FROM tasks t
             WHERE t.appointment_id = a.id
               AND t.deleted_at IS NULL
           ) tasks ON true
           LEFT JOIN LATERAL (
             SELECT COUNT(*) FILTER (WHERE NOT r.is_completed AND r.remind_at <= now()) AS overdue_count,
                    MIN(r.remind_at) FILTER (WHERE NOT r.is_completed) AS next_due_at
             FROM reminders r
             WHERE r.appointment_id = a.id
           ) reminders ON true
           LEFT JOIN LATERAL (
             SELECT COUNT(*) FILTER (WHERE ac.status NOT IN ('closed', 'cancelled')) AS open_count,
                    MIN(ac.due_at) FILTER (WHERE ac.status NOT IN ('closed', 'cancelled') AND ac.due_at IS NOT NULL) AS next_due_at
             FROM appointment_communications ac
             WHERE ac.appointment_id = a.id
           ) comms ON true
           LEFT JOIN LATERAL (
             SELECT ir.approval_status
             FROM interpreter_reports ir
             WHERE ir.appointment_id = a.id
             ORDER BY ir.created_at DESC
             LIMIT 1
           ) latest_report ON true
           LEFT JOIN LATERAL (
             SELECT COUNT(*) AS pending_count
             FROM concierge_services decision_service
             WHERE decision_service.appointment_id = a.id
               AND decision_service.booking_decision_required_at IS NOT NULL
           ) concierge_decisions ON true
           WHERE (
                    (
                        COALESCE(a.end_date, a.date) < $17
                        AND a.status NOT IN ('completed', 'cancelled')
                    )
                 OR (
                        a.date BETWEEN $17 AND $18
                        AND a.status NOT IN ('completed', 'cancelled')
                        AND COALESCE(checklists.open_count, 0) > 0
                    )
                 OR (
                        a.date BETWEEN $17 AND $18
                        AND a.status NOT IN ('completed', 'cancelled')
                        AND a.interpreter_id IS NOT NULL
                        AND a.interpreter_response IS DISTINCT FROM 'accepted'
                    )
                 OR (
                        a.status <> 'cancelled'
                        AND COALESCE(reminders.overdue_count, 0) > 0
                    )
                 OR (
                        COALESCE(a.end_date, a.date) < $17
                        AND a.status NOT IN ('completed', 'cancelled')
                        AND COALESCE(tasks.open_count, 0) > 0
                    )
                 OR (
                        COALESCE(a.end_date, a.date) < $17
                        AND a.status NOT IN ('completed', 'cancelled')
                        AND COALESCE(checklists.open_count, 0) > 0
                    )
                 OR (
                        COALESCE(a.end_date, a.date) < $17
                        AND a.status <> 'cancelled'
                        AND COALESCE(comms.open_count, 0) > 0
                    )
                 OR (
                        a.interpreter_id IS NOT NULL
                        AND a.status <> 'cancelled'
                        AND (
                               (COALESCE(a.end_date, a.date) < $17 AND latest_report.approval_status IS DISTINCT FROM 'approved')
                            OR (COALESCE(a.end_date, a.date) <= $17 AND latest_report.approval_status = 'pending')
                            OR (a.status = 'completed' AND latest_report.approval_status IS DISTINCT FROM 'approved')
                        )
                    )
                 OR COALESCE(concierge_decisions.pending_count, 0) > 0
                 OR (
                        a.status NOT IN ('completed', 'cancelled')
                        AND owner.is_active = false
                    )
             )
             AND ($1::text = '%%'
                  OR de_normalize(concat_ws(' ',
                       CASE WHEN NOT ($26::boolean AND a.appointment_type = 'medical') THEN a.title END,
                       CASE WHEN NOT ($26::boolean AND a.appointment_type = 'medical') THEN a.location END,
                       CASE WHEN NOT ($26::boolean AND a.appointment_type = 'medical') THEN a.category END,
                       p.first_name, p.last_name, p.patient_id,
                       p.email, p.phone_primary, p.phone_secondary,
                       p.insurance_number, p.insurance_provider,
                       CASE WHEN NOT ($26::boolean AND a.appointment_type = 'medical') THEN pr.name END,
                       CASE WHEN NOT ($26::boolean AND a.appointment_type = 'medical') THEN d.name END,
                       CASE WHEN NOT ($26::boolean AND a.appointment_type = 'medical') THEN extra_doctors.additional_doctor_names END,
                       CASE WHEN NOT ($26::boolean AND a.appointment_type = 'medical') THEN u.name END,
                       CASE WHEN NOT ($26::boolean AND a.appointment_type = 'medical') THEN owner.name END
                     )) LIKE de_normalize($1)
                  OR (length(regexp_replace($1, '\D', '', 'g')) >= 3
                      AND phone_digits(concat_ws(' ', p.phone_primary, p.phone_secondary)) LIKE '%' || regexp_replace($1, '\D', '', 'g') || '%'))
             AND ($2::text IS NULL OR a.appointment_type = $2)
             AND ($3::text IS NULL OR (NOT ($26::boolean AND a.appointment_type = 'medical') AND a.care_path_kind = $3))
             AND ($4::text IS NULL OR a.status = $4)
             AND ($5::uuid IS NULL OR a.patient_id = $5)
             AND ($27::uuid IS NULL OR (NOT ($26::boolean AND a.appointment_type = 'medical') AND a.order_id = $27))
             AND ($6::uuid IS NULL OR (NOT ($26::boolean AND a.appointment_type = 'medical') AND a.provider_id = $6))
             AND ($7::uuid IS NULL OR (NOT ($26::boolean AND a.appointment_type = 'medical') AND (
                 a.doctor_id = $7
                 OR EXISTS (
                     SELECT 1
                     FROM appointment_doctor_participants adp_filter
                     WHERE adp_filter.appointment_id = a.id
                       AND adp_filter.doctor_id = $7
                 )
             )))
             AND ($8::uuid IS NULL OR (NOT ($26::boolean AND a.appointment_type = 'medical') AND a.owner_user_id = $8))
             AND ($9::uuid IS NULL OR (NOT ($26::boolean AND a.appointment_type = 'medical') AND a.interpreter_id = $9))
             AND ($10::date IS NULL OR COALESCE(a.end_date, a.date) >= $10)
             AND ($11::date IS NULL OR a.date <= $11)
             AND (
                $12::uuid IS NULL
                OR (
                    NOT ($26::boolean AND a.appointment_type = 'medical')
                    AND EXISTS (
                        WITH RECURSIVE selected_taxonomy AS (
                            SELECT n.id
                            FROM provider_taxonomy_nodes n
                            WHERE n.id = $12
                            UNION ALL
                            SELECT child.id
                            FROM provider_taxonomy_nodes child
                            JOIN selected_taxonomy parent
                              ON child.parent_id = parent.id
                        )
                        SELECT 1
                        FROM provider_taxonomy_assignments pta_filter
                        JOIN selected_taxonomy st
                          ON st.id = pta_filter.taxonomy_node_id
                        WHERE pta_filter.provider_id = a.provider_id
                    )
                )
             )
             AND NOT (a.patient_id = ANY($23::uuid[]))
             AND (NOT $24::boolean OR a.patient_id = ANY($25::uuid[]))
             AND (
                $13::boolean
                OR ($14::boolean AND a.interpreter_id = $16)
                OR ($15::boolean AND a.owner_user_id = $16)
                OR ($21::boolean AND EXISTS (
                    SELECT 1
                    FROM patient_assignments scoped_assignment
                    WHERE scoped_assignment.patient_id = a.patient_id
                      AND scoped_assignment.user_id = $16
                      AND scoped_assignment.revoked_at IS NULL
                ))
                OR ($22::boolean AND (
                    a.interpreter_id IS NOT NULL
                    OR latest_report.approval_status IS NOT NULL
                    -- A visit that waits for its first interpreter
                    -- (access::APPOINTMENT_AWAITS_FIRST_INTERPRETER_SQL).
                    OR (
                        a.appointment_type = 'medical'
                        AND a.status NOT IN ('cancelled', 'completed')
                        AND COALESCE(
                            a.interpreter_needed,
                            EXISTS (
                                SELECT 1 FROM order_planning_preparation interpreter_need
                                WHERE interpreter_need.order_id = a.order_id
                                  AND interpreter_need.interpreter_required
                            )
                        )
                    )
                ))
             )
           ORDER BY CASE WHEN $19::boolean THEN a.date END ASC,
                    CASE WHEN $19::boolean THEN a.time_start END ASC,
                    a.date DESC,
                    a.time_start
           LIMIT $20"#,
    )
    .bind(search_pattern)
    .bind(query.appointment_type)
    .bind(query.care_path_kind)
    .bind(query.status)
    .bind(query.patient_id)
    .bind(query.provider_id)
    .bind(query.doctor_id)
    .bind(query.owner_user_id)
    .bind(query.interpreter_id)
    .bind(date_from)
    .bind(date_to)
    .bind(query.provider_taxonomy_node_id)
    .bind(scope.all)
    .bind(scope.as_interpreter)
    .bind(scope.as_owner)
    .bind(auth.user_id)
    .bind(today)
    .bind(preparation_window_end)
    .bind(calendar_window)
    .bind(row_cap)
    .bind(scope.via_patient_assignment)
    .bind(scope.interpreter_team)
    .bind(&denied_record_ids)
    .bind(deny_all_patients)
    .bind(&allowed_record_ids)
    .bind(mask_medical_slots)
    .bind(query.order_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let mut matched_rows = Vec::new();
            let mut matched_ids = Vec::new();
            for row in rows {
                let appointment_type: String = row
                    .try_get("appointment_type")
                    .unwrap_or_else(|_| "medical".to_string());
                if is_blocked_slot(&auth, &appointment_type) {
                    continue;
                }
                let appointment_id: Uuid = match row.try_get("id") {
                    Ok(value) => value,
                    Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
                };
                let patient_id: Uuid = match row.try_get("patient_id") {
                    Ok(value) => value,
                    Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
                };
                let interpreter_id: Option<Uuid> = match row.try_get("interpreter_id") {
                    Ok(value) => value,
                    Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
                };
                let appointment_date: chrono::NaiveDate = match row.try_get("date") {
                    Ok(value) => value,
                    Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed"),
                };
                let appointment_last_date = appointment_last_day(
                    appointment_date,
                    row.try_get::<Option<chrono::NaiveDate>, _>("end_date")
                        .unwrap_or_default(),
                );
                let status: String = row.try_get("status").unwrap_or_default();
                let terminal = matches!(status.as_str(), "completed" | "cancelled");
                let interpreter_response: Option<String> =
                    row.try_get("interpreter_response").unwrap_or_default();
                let open_checklist_count: i64 =
                    row.try_get("open_checklist_count").unwrap_or_default();
                let open_task_count: i64 = row.try_get("open_task_count").unwrap_or_default();
                let overdue_reminder_count: i64 =
                    row.try_get("overdue_reminder_count").unwrap_or_default();
                let open_communication_count: i64 =
                    row.try_get("open_communication_count").unwrap_or_default();
                let latest_report_status: Option<String> =
                    row.try_get("latest_report_status").unwrap_or_default();
                let next_reminder_due_at: Option<chrono::DateTime<chrono::Utc>> =
                    row.try_get("next_reminder_due_at").unwrap_or_default();
                let next_communication_due_at: Option<chrono::DateTime<chrono::Utc>> =
                    row.try_get("next_communication_due_at").unwrap_or_default();

                let mut reasons = Vec::new();
                let mut reason_details = Vec::new();
                let mut push_reason = |
                    key: &str,
                    fallback: String,
                    values: serde_json::Value,
                | {
                    reasons.push(fallback.clone());
                    reason_details.push(serde_json::json!({
                        "key": key,
                        "fallback": fallback,
                        "values": values,
                    }));
                };
                if appointment_last_date < today && !matches!(status.as_str(), "completed" | "cancelled")
                {
                    push_reason(
                        "appointments_attention_reason_past_visit_still_not_closed",
                        "Past visit is still not closed".to_string(),
                        serde_json::json!({}),
                    );
                }
                if appointment_date >= today
                    && appointment_date <= preparation_window_end
                    && !terminal
                    && open_checklist_count > 0
                {
                    push_reason(
                        "appointments_attention_reason_preparation_checklist_open_count",
                        format!("{open_checklist_count} preparation or follow-up checklist item(s) remain open"),
                        serde_json::json!({ "count": open_checklist_count }),
                    );
                }
                if appointment_date >= today
                    && appointment_date <= preparation_window_end
                    && !terminal
                    && interpreter_id.is_some()
                    && interpreter_response.as_deref() != Some("accepted")
                {
                    if interpreter_response.as_deref() == Some("declined") {
                        push_reason(
                            "appointments_attention_reason_interpreter_declined",
                            "The interpreter declined the booking; another interpreter is needed"
                                .to_string(),
                            serde_json::json!({}),
                        );
                    } else {
                        push_reason(
                            "appointments_attention_reason_interpreter_confirmation_pending",
                            "Interpreter confirmation is still pending".to_string(),
                            serde_json::json!({}),
                        );
                    }
                }
                if status != "cancelled" && overdue_reminder_count > 0 {
                    push_reason(
                        "appointments_attention_reason_overdue_reminders_count",
                        format!("{overdue_reminder_count} reminder(s) are overdue"),
                        serde_json::json!({ "count": overdue_reminder_count }),
                    );
                }
                if appointment_last_date < today && !terminal && open_task_count > 0 {
                    push_reason(
                        "appointments_attention_reason_open_tasks_count",
                        format!("{open_task_count} operational task(s) remain open"),
                        serde_json::json!({ "count": open_task_count }),
                    );
                }
                if appointment_last_date < today && !terminal && open_checklist_count > 0 {
                    push_reason(
                        "appointments_attention_reason_visit_processing_checklist_open_count",
                        format!("{open_checklist_count} visit-processing checklist item(s) remain open"),
                        serde_json::json!({ "count": open_checklist_count }),
                    );
                }
                if appointment_last_date < today
                    && status != "cancelled"
                    && open_communication_count > 0
                {
                    push_reason(
                        "appointments_attention_reason_open_communication_threads_count",
                        format!("{open_communication_count} external communication thread(s) remain open"),
                        serde_json::json!({ "count": open_communication_count }),
                    );
                }
                if interpreter_id.is_some()
                    && interpreter_response.as_deref() != Some("declined")
                    && status != "cancelled"
                    && ((appointment_last_date < today
                        && latest_report_status.as_deref() != Some("approved"))
                        || (appointment_last_date <= today
                            && latest_report_status.as_deref() == Some("pending"))
                        || (status == "completed"
                            && latest_report_status.as_deref() != Some("approved")))
                {
                    push_reason(
                        "appointments_attention_reason_interpreter_report_pending",
                        "Interpreter report or approval is still pending".to_string(),
                        serde_json::json!({}),
                    );
                }
                let concierge_booking_decision_count: i64 = row
                    .try_get("concierge_booking_decision_count")
                    .unwrap_or_default();
                if concierge_booking_decision_count > 0 {
                    push_reason(
                        "appointments_attention_reason_concierge_booking_decision_count",
                        format!(
                            "{concierge_booking_decision_count} concierge booking(s) need a decision after the appointment was cancelled or changed"
                        ),
                        serde_json::json!({ "count": concierge_booking_decision_count }),
                    );
                }
                if !terminal && !row.try_get::<bool, _>("owner_is_active").unwrap_or(true) {
                    push_reason(
                        "appointments_attention_reason_owner_deactivated",
                        "The owner's account is deactivated; assign a new owner".to_string(),
                        serde_json::json!({}),
                    );
                }
                if reasons.is_empty() {
                    continue;
                }

                let next_due_at = match (next_reminder_due_at, next_communication_due_at) {
                    (Some(left), Some(right)) => Some(std::cmp::min(left, right).to_rfc3339()),
                    (Some(value), None) | (None, Some(value)) => Some(value.to_rfc3339()),
                    (None, None) => None,
                };

                matched_ids.push(appointment_id);
                matched_rows.push((
                    row,
                    appointment_id,
                    patient_id,
                    reasons,
                    reason_details,
                    next_due_at,
                ));
            }
            let video_calls = match load_latest_appointment_video_calls(&state, &matched_ids).await {
                Ok(map) => map,
                Err(resp) => return resp,
            };
            let mut items = Vec::with_capacity(matched_rows.len());
            for (row, appointment_id, patient_id, reasons, reason_details, next_due_at) in
                matched_rows
            {
                let mut item = build_appointment_list_json(
                    &auth,
                    &row,
                    appointment_id,
                    patient_id,
                    video_calls.get(&appointment_id),
                );
                if let Some(object) = item.as_object_mut() {
                    object.insert("attention_score".to_string(), serde_json::json!(reasons.len()));
                    object.insert("reasons".to_string(), serde_json::json!(reasons));
                    object.insert("reason_details".to_string(), serde_json::json!(reason_details));
                    object.insert("next_due_at".to_string(), serde_json::json!(next_due_at));
                }
                items.push(item);
            }
            Json(items).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "list appointment attention items");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to list appointment attention items",
            )
        }
    }
}

pub(super) async fn list_interpreters(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> impl IntoResponse {
    auth.require_capability(Capability::AppointmentsView)?;

    match sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"SELECT u.id, u.name, u.role, ({}) AS assignable
               FROM users u
               WHERE u.is_active = true
                 AND (
                     u.role IN ('interpreter', 'teamlead_interpreter')
                     OR ($1::boolean AND u.id = $2)
                 )
               ORDER BY u.name"#,
        gmed_ops_core::assignment_eligibility::INTERPRETER_ASSIGNABLE_SQL
    )))
    .bind(auth.role == Role::Ceo)
    .bind(auth.user_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
                items.push(InterpreterOptionResponse {
                    id: row.try_get("id").unwrap_or_else(|_| Uuid::nil()),
                    name: row.try_get("name").unwrap_or_default(),
                    role: row.try_get("role").unwrap_or_default(),
                    assignable: row.try_get("assignable").unwrap_or(true),
                });
            }
            Ok(Json(items))
        }
        Err(e) => {
            tracing::error!(error = %e, "list interpreters");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load interpreters",
            ))
        }
    }
}

pub(super) async fn list_staff(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> impl IntoResponse {
    auth.require_capability(Capability::AppointmentsView)?;

    match sqlx::query(
        r#"SELECT id, name, role
           FROM users
           WHERE is_active = true
             AND role IN (
                'ceo',
                'patient_manager',
                'teamlead_interpreter',
                'interpreter',
                'concierge',
                'billing',
                'it_admin'
             )
           ORDER BY role, name"#,
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
                items.push(StaffOptionResponse {
                    id: row.try_get("id").unwrap_or_else(|_| Uuid::nil()),
                    name: row.try_get("name").unwrap_or_default(),
                    role: row.try_get("role").unwrap_or_default(),
                });
            }
            Ok(Json(items))
        }
        Err(e) => {
            tracing::error!(error = %e, "list staff");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load staff",
            ))
        }
    }
}

pub(super) async fn get_conflicts<D: AppointmentsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<AppointmentConflictsQuery>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[
        Role::Ceo,
        Role::PatientManager,
        Role::TeamleadInterpreter,
        Role::Interpreter,
        Role::Concierge,
    ]) {
        return e;
    }

    if auth.role == Role::TeamleadInterpreter {
        match patient_denied_by_explicit_rule(&state, &auth, query.patient_id, false).await {
            Ok(true) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
            Ok(false) => {}
            Err(resp) => return resp,
        }
        let has_patient_scope = match ensure_patient_access(&state, &auth, query.patient_id, &deps)
            .await
        {
            Ok(()) => true,
            Err(_) => {
                let team_sql = format!(
                    r#"SELECT EXISTS(
                           SELECT 1 FROM appointments a
                           WHERE a.patient_id = $1
                             AND (
                                 a.interpreter_id IS NOT NULL
                                 OR a.owner_user_id = $2
                                 OR EXISTS (SELECT 1 FROM interpreter_reports r WHERE r.appointment_id = a.id)
                                 OR {awaits}
                             )
                       )"#,
                    awaits = gmed_ops_core::access::APPOINTMENT_AWAITS_FIRST_INTERPRETER_SQL
                );
                sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe::<&str>(&team_sql))
                    .bind(query.patient_id)
                    .bind(auth.user_id)
                    .fetch_one(&state.db)
                    .await
                    .unwrap_or(false)
            }
        };
        if !has_patient_scope {
            return err(StatusCode::FORBIDDEN, "Insufficient permissions");
        }
    } else if let Err(resp) = ensure_patient_access(&state, &auth, query.patient_id, &deps).await
        && !matches!(auth.role, Role::Ceo)
    {
        return resp;
    }

    let date = match chrono::NaiveDate::parse_from_str(&query.date, "%Y-%m-%d") {
        Ok(value) => value,
        Err(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid date (YYYY-MM-DD)",
            );
        }
    };

    let time_start = match parse_optional_time(query.time_start.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let time_end = match parse_optional_time(query.time_end.as_deref()) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let end_date = match parse_optional_end_date(query.end_date.as_deref(), date) {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    if let Err(message) = validate_appointment_time_range(time_start, time_end, end_date) {
        return appointment_time_range_refusal(message);
    }

    let mut conflict_doctor_ids = Vec::new();
    if let Some(doctor_id) = query.doctor_id {
        conflict_doctor_ids.push(doctor_id);
    }
    if let Some(raw_ids) = query.doctor_ids.as_deref() {
        for part in raw_ids.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let Ok(parsed) = Uuid::parse_str(part) else {
                return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid doctor_ids");
            };
            if !conflict_doctor_ids.contains(&parsed) {
                conflict_doctor_ids.push(parsed);
            }
        }
    }

    match build_conflicts_payload(
        &state,
        &auth,
        query.patient_id,
        query.interpreter_id,
        &conflict_doctor_ids,
        date,
        end_date,
        time_start,
        time_end,
        query.appointment_id,
        &deps,
    )
    .await
    {
        Ok(payload) => Json::<serde_json::Value>(payload).into_response(),
        Err(resp) => resp,
    }
}

pub(super) fn parse_query_date(
    value: Option<String>,
    field: &'static str,
) -> Result<Option<chrono::NaiveDate>, &'static str> {
    match value {
        Some(raw) if !raw.trim().is_empty() => chrono::NaiveDate::parse_from_str(&raw, "%Y-%m-%d")
            .map(Some)
            .map_err(|_| match field {
                "date_from" => "Invalid date_from (YYYY-MM-DD)",
                "date_to" => "Invalid date_to (YYYY-MM-DD)",
                _ => "Invalid date (YYYY-MM-DD)",
            }),
        _ => Ok(None),
    }
}

pub(super) fn validate_query_date_range(
    date_from: Option<chrono::NaiveDate>,
    date_to: Option<chrono::NaiveDate>,
) -> Result<(), &'static str> {
    if let (Some(date_from), Some(date_to)) = (date_from, date_to)
        && date_to < date_from
    {
        return Err("date_to must be on or after date_from");
    }
    Ok(())
}

pub(super) const CALENDAR_WINDOW_MAX_DAYS: i64 = 62;

pub(super) const CALENDAR_WINDOW_ROW_CAP: i64 = 2000;

pub(super) const APPOINTMENT_LIST_ROW_CAP: i64 = 200;

pub(super) fn appointment_list_window(
    date_from: Option<chrono::NaiveDate>,
    date_to: Option<chrono::NaiveDate>,
) -> (bool, i64) {
    match (date_from, date_to) {
        (Some(date_from), Some(date_to))
            if (date_to - date_from).num_days() < CALENDAR_WINDOW_MAX_DAYS =>
        {
            (true, CALENDAR_WINDOW_ROW_CAP)
        }
        _ => (false, APPOINTMENT_LIST_ROW_CAP),
    }
}

pub(super) fn parse_optional_rfc3339(
    value: Option<&str>,
    field: &'static str,
) -> Result<Option<chrono::DateTime<chrono::Utc>>, &'static str> {
    match value {
        Some(raw) if !raw.trim().is_empty() => chrono::DateTime::parse_from_rfc3339(raw)
            .map(|value| Some(value.with_timezone(&chrono::Utc)))
            .map_err(|_| match field {
                "due_at" => "Invalid due_at (RFC3339)",
                _ => "Invalid datetime (RFC3339)",
            }),
        _ => Ok(None),
    }
}

pub fn is_blocked_slot(auth: &AuthUser, appointment_type: &str) -> bool {
    auth.role == Role::Concierge && appointment_type == "medical"
}

pub(super) fn can_view_conflict_row(
    auth: &AuthUser,
    row: &sqlx::postgres::PgRow,
    patient_denied: bool,
) -> bool {
    if patient_denied {
        return false;
    }
    let scope = access::AppointmentScope::for_role(auth.role);
    match scope.admits_directly(
        auth.user_id,
        row.try_get::<Option<Uuid>, _>("interpreter_id")
            .unwrap_or_default(),
        row.try_get::<Option<Uuid>, _>("owner_user_id")
            .unwrap_or_default(),
    ) {
        Some(decision) => decision,
        None => row
            .try_get::<bool, _>("caller_has_assignment")
            .unwrap_or(false),
    }
}

pub(super) fn build_conflict_item_json(
    auth: &AuthUser,
    row: &sqlx::postgres::PgRow,
    appointment_id: Uuid,
    patient_id: Uuid,
    patient_denied: bool,
) -> serde_json::Value {
    if can_view_conflict_row(auth, row, patient_denied) {
        let mut item = build_appointment_list_json(auth, row, appointment_id, patient_id, None);
        if let Some(object) = item.as_object_mut() {
            object.insert("is_redacted".to_string(), serde_json::json!(false));
        }
        return item;
    }

    serde_json::json!({
        "id": null,
        "title": "Resource unavailable",
        "date": row
            .try_get::<chrono::NaiveDate, _>("date")
            .map(|value| value.to_string())
            .unwrap_or_default(),
        "time_start": row
            .try_get::<Option<chrono::NaiveTime>, _>("time_start")
            .unwrap_or_default()
            .map(|value| value.format("%H:%M").to_string()),
        "time_end": row
            .try_get::<Option<chrono::NaiveTime>, _>("time_end")
            .unwrap_or_default()
            .map(|value| value.format("%H:%M").to_string()),
        "end_date": row
            .try_get::<Option<chrono::NaiveDate>, _>("end_date")
            .unwrap_or_default()
            .map(|value| value.to_string()),
        "all_day": row.try_get::<bool, _>("all_day").unwrap_or(false),
        "is_online": false,
        "video_call": None::<AppointmentVideoCallSummary>,
        "type": null,
        "care_path_kind": null,
        "status": null,
        "location": null,
        "interpreter_response": null,
        "checklist_phase": "",
        "patient_id": null,
        "patient_name": null,
        "patient_pid": null,
        "provider_id": null,
        "provider_name": null,
        "doctor_id": null,
        "primary_doctor_name": null,
        "doctor_name": null,
        "additional_doctors": [],
        "owner_user_id": null,
        "owner_name": null,
        "owner_role": null,
        "interpreter_id": null,
        "interpreter_name": null,
        "recurrence_series_id": null,
        "recurrence_frequency": null,
        "recurrence_interval": null,
        "recurrence_count": null,
        "recurrence_until": null,
        "recurrence_end_mode": null,
        "recurrence_index": 0,
        "recurrence_series_size": 1,
        "is_blocked": true,
        "is_redacted": true,
        "visibility_mode": "resource_unavailable",
    })
}

pub(super) fn caller_can_edit_appointment(
    auth: &AuthUser,
    appointment_type: &str,
    interpreter_id: Option<Uuid>,
    owner_user_id: Option<Uuid>,
    assigned_to_patient: bool,
) -> bool {
    if !auth.can(Capability::AppointmentsEdit) || is_blocked_slot(auth, appointment_type) {
        return false;
    }
    let scope = access::AppointmentScope::for_role(auth.role).for_change();
    scope
        .admits_directly(auth.user_id, interpreter_id, owner_user_id)
        .unwrap_or(scope.via_patient_assignment && assigned_to_patient)
}

pub(super) fn caller_can_assign_interpreter(
    auth: &AuthUser,
    appointment_type: &str,
    can_edit: bool,
) -> bool {
    auth.can(Capability::AppointmentsAssignInterpreter)
        && !is_blocked_slot(auth, appointment_type)
        && (can_edit || auth.role == Role::TeamleadInterpreter)
}

pub(super) fn build_appointment_list_json(
    auth: &AuthUser,
    row: &sqlx::postgres::PgRow,
    appointment_id: Uuid,
    patient_id: Uuid,
    video_call: Option<&AppointmentVideoCallSummary>,
) -> serde_json::Value {
    let appointment_type = row
        .try_get::<String, _>("appointment_type")
        .unwrap_or_default();
    let blocked = is_blocked_slot(auth, &appointment_type);
    let can_edit = caller_can_edit_appointment(
        auth,
        &appointment_type,
        row.try_get::<Option<Uuid>, _>("interpreter_id")
            .unwrap_or_default(),
        row.try_get::<Option<Uuid>, _>("owner_user_id")
            .unwrap_or_default(),
        row.try_get::<bool, _>("caller_has_assignment")
            .unwrap_or(false),
    );
    let can_assign_interpreter = caller_can_assign_interpreter(auth, &appointment_type, can_edit);
    let patient_name = format!(
        "{} {}",
        row.try_get::<String, _>("first_name").unwrap_or_default(),
        row.try_get::<String, _>("last_name").unwrap_or_default()
    );

    serde_json::json!({
        "id": appointment_id,
        "title": if blocked {
            "Blocked medical slot".to_string()
        } else {
            row.try_get::<String, _>("title").unwrap_or_default()
        },
        "date": row.try_get::<chrono::NaiveDate, _>("date").map(|v| v.to_string()).unwrap_or_default(),
        "time_start": row.try_get::<Option<chrono::NaiveTime>, _>("time_start").unwrap_or_default().map(|v| v.format("%H:%M").to_string()),
        "time_end": row.try_get::<Option<chrono::NaiveTime>, _>("time_end").unwrap_or_default().map(|v| v.format("%H:%M").to_string()),
        "end_date": row.try_get::<Option<chrono::NaiveDate>, _>("end_date").unwrap_or_default().map(|v| v.to_string()),
        "all_day": row.try_get::<bool, _>("all_day").unwrap_or(false),
        "is_online": if blocked { false } else { row.try_get::<bool, _>("is_online").unwrap_or(false) },
        "video_call": if blocked { None } else { video_call },
        "type": appointment_type,
        "care_path_kind": if blocked { None::<String> } else { Some(row.try_get::<String, _>("care_path_kind").unwrap_or_else(|_| "regular".to_string())) },
        "status": row.try_get::<String, _>("status").unwrap_or_default(),
        "location": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("location").unwrap_or_default() },
        "interpreter_response": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("interpreter_response").unwrap_or_default() },
        "checklist_phase": if blocked { String::new() } else { row.try_get::<String, _>("checklist_phase").unwrap_or_default() },
        "patient_id": patient_id,
        "patient_name": patient_name,
        "patient_pid": row.try_get::<String, _>("patient_code").unwrap_or_default(),
        "provider_id": if blocked { None::<Uuid> } else { row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default() },
        "provider_name": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("provider_name").unwrap_or_default() },
        "doctor_id": if blocked { None::<Uuid> } else { row.try_get::<Option<Uuid>, _>("doctor_id").unwrap_or_default() },
        "primary_doctor_name": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("primary_doctor_name").unwrap_or_default() },
        "doctor_name": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("doctor_name").unwrap_or_default() },
        "additional_doctors": if blocked { serde_json::json!([]) } else { row.try_get::<serde_json::Value, _>("additional_doctors").unwrap_or_else(|_| serde_json::json!([])) },
        "owner_user_id": if blocked { None::<Uuid> } else { row.try_get::<Option<Uuid>, _>("owner_user_id").unwrap_or_default() },
        "owner_name": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("owner_name").unwrap_or_default() },
        "owner_role": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("owner_role").unwrap_or_default() },
        "interpreter_id": if blocked { None::<Uuid> } else { row.try_get::<Option<Uuid>, _>("interpreter_id").unwrap_or_default() },
        "interpreter_name": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("interpreter_name").unwrap_or_default() },
        "interpreter_needed": if blocked { false } else { row.try_get::<bool, _>("interpreter_needed").unwrap_or(false) },
        "recurrence_series_id": if blocked { None::<Uuid> } else { row.try_get::<Option<Uuid>, _>("recurrence_series_id").unwrap_or_default() },
        "recurrence_frequency": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("recurrence_frequency").unwrap_or_default() },
        "recurrence_interval": if blocked { None::<i32> } else { row.try_get::<Option<i32>, _>("recurrence_interval").unwrap_or_default() },
        "recurrence_count": if blocked { None::<i32> } else { row.try_get::<Option<i32>, _>("recurrence_count").unwrap_or_default() },
        "recurrence_until": if blocked { None::<String> } else { row.try_get::<Option<chrono::NaiveDate>, _>("recurrence_until").unwrap_or_default().map(|v| v.to_string()) },
        "recurrence_end_mode": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("recurrence_end_mode").unwrap_or_default() },
        "recurrence_index": if blocked { 0 } else { row.try_get::<i32, _>("recurrence_index").unwrap_or(0) },
        "recurrence_series_size": if blocked { 1 } else { row.try_get::<i64, _>("recurrence_series_size").map(|value| value as i32).unwrap_or(1) },
        "is_blocked": blocked,
        "visibility_mode": if blocked { "blocked" } else { "full" },
        "can_edit": can_edit,
        "can_assign_interpreter": can_assign_interpreter,
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_appointment_detail_json(
    auth: &AuthUser,
    row: &sqlx::postgres::PgRow,
    appointment_id: Uuid,
    patient_id: Uuid,
    interpreter_id: Option<Uuid>,
    recurring_scope_preview: Vec<serde_json::Value>,
    recurring_lineage_history: Vec<serde_json::Value>,
    can_edit: bool,
    video_call: Option<&AppointmentVideoCallSummary>,
) -> serde_json::Value {
    let appointment_type = row
        .try_get::<String, _>("appointment_type")
        .unwrap_or_default();
    let blocked = is_blocked_slot(auth, &appointment_type);
    let hide_series_siblings = blocked
        || auth.role == Role::Interpreter
        || (auth.role == Role::TeamleadInterpreter && !can_edit);
    let can_assign_interpreter = caller_can_assign_interpreter(auth, &appointment_type, can_edit);
    let patient_name = format!(
        "{} {}",
        row.try_get::<String, _>("first_name").unwrap_or_default(),
        row.try_get::<String, _>("last_name").unwrap_or_default()
    );

    serde_json::json!({
        "id": appointment_id,
        "title": if blocked { "Blocked medical slot".to_string() } else { row.try_get::<String, _>("title").unwrap_or_default() },
        "date": row.try_get::<chrono::NaiveDate, _>("date").map(|v| v.to_string()).unwrap_or_default(),
        "time_start": row.try_get::<Option<chrono::NaiveTime>, _>("time_start").unwrap_or_default().map(|v| v.format("%H:%M").to_string()),
        "time_end": row.try_get::<Option<chrono::NaiveTime>, _>("time_end").unwrap_or_default().map(|v| v.format("%H:%M").to_string()),
        "end_date": row.try_get::<Option<chrono::NaiveDate>, _>("end_date").unwrap_or_default().map(|v| v.to_string()),
        "all_day": row.try_get::<bool, _>("all_day").unwrap_or(false),
        "is_online": if blocked { false } else { row.try_get::<bool, _>("is_online").unwrap_or(false) },
        "video_call": if blocked { None } else { video_call },
        "type": appointment_type,
        "care_path_kind": if blocked { None::<String> } else { Some(row.try_get::<String, _>("care_path_kind").unwrap_or_else(|_| "regular".to_string())) },
        "status": row.try_get::<String, _>("status").unwrap_or_default(),
        "location": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("location").unwrap_or_default() },
        "category": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("category").unwrap_or_default() },
        "interpreter_id": if blocked { None::<Uuid> } else { interpreter_id },
        "interpreter_name": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("interpreter_name").unwrap_or_default() },
        "interpreter_needed": if blocked { false } else { row.try_get::<bool, _>("interpreter_needed").unwrap_or(false) },
        "interpreter_response": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("interpreter_response").unwrap_or_default() },
        "interpreter_response_comment": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("interpreter_response_comment").unwrap_or_default() },
        "interpreter_state_at": if blocked { None::<String> } else { row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("interpreter_state_at").unwrap_or_default().map(|v| v.to_rfc3339()) },
        "checklist_phase": if blocked { String::new() } else { row.try_get::<String, _>("checklist_phase").unwrap_or_default() },
        "preparation_notes": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("preparation_notes").unwrap_or_default() },
        "followup_notes": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("followup_notes").unwrap_or_default() },
        "notes": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("notes").unwrap_or_default() },
        "patient_plan_text": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("patient_plan_text").unwrap_or_default() },
        "patient_preparation_note": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("patient_preparation_note").unwrap_or_default() },
        "patient_id": patient_id,
        "patient_name": patient_name,
        "patient_pid": row.try_get::<String, _>("patient_code").unwrap_or_default(),
        "provider_id": if blocked { None::<Uuid> } else { row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default() },
        "provider_name": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("provider_name").unwrap_or_default() },
        "doctor_id": if blocked { None::<Uuid> } else { row.try_get::<Option<Uuid>, _>("doctor_id").unwrap_or_default() },
        "primary_doctor_name": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("primary_doctor_name").unwrap_or_default() },
        "doctor_name": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("doctor_name").unwrap_or_default() },
        "additional_doctors": if blocked { serde_json::json!([]) } else { row.try_get::<serde_json::Value, _>("additional_doctors").unwrap_or_else(|_| serde_json::json!([])) },
        "owner_user_id": if blocked { None::<Uuid> } else { row.try_get::<Option<Uuid>, _>("owner_user_id").unwrap_or_default() },
        "owner_name": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("owner_name").unwrap_or_default() },
        "owner_role": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("owner_role").unwrap_or_default() },
        "order_id": if blocked { None::<Uuid> } else { row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default() },
        "order_number": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("order_number").unwrap_or_default() },
        "recurrence_series_id": if blocked { None::<Uuid> } else { row.try_get::<Option<Uuid>, _>("recurrence_series_id").unwrap_or_default() },
        "recurrence_frequency": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("recurrence_frequency").unwrap_or_default() },
        "recurrence_interval": if blocked { None::<i32> } else { row.try_get::<Option<i32>, _>("recurrence_interval").unwrap_or_default() },
        "recurrence_count": if blocked { None::<i32> } else { row.try_get::<Option<i32>, _>("recurrence_count").unwrap_or_default() },
        "recurrence_until": if blocked { None::<String> } else { row.try_get::<Option<chrono::NaiveDate>, _>("recurrence_until").unwrap_or_default().map(|v| v.to_string()) },
        "recurrence_end_mode": if blocked { None::<String> } else { row.try_get::<Option<String>, _>("recurrence_end_mode").unwrap_or_default() },
        "recurrence_index": if blocked { 0 } else { row.try_get::<i32, _>("recurrence_index").unwrap_or(0) },
        "recurrence_series_size": if blocked { 1 } else { row.try_get::<i64, _>("recurrence_series_size").map(|value| value as i32).unwrap_or(1) },
        "recurrence_parent_series_id": if blocked { None::<Uuid> } else { row.try_get::<Option<Uuid>, _>("recurrence_parent_series_id").unwrap_or_default() },
        "recurrence_split_from_appointment_id": if blocked { None::<Uuid> } else { row.try_get::<Option<Uuid>, _>("recurrence_split_from_appointment_id").unwrap_or_default() },
        "recurrence_split_from_index": if blocked { None::<i32> } else { row.try_get::<Option<i32>, _>("recurrence_split_from_index").unwrap_or_default() },
        "recurring_scope_preview": if hide_series_siblings { Vec::<serde_json::Value>::new() } else { recurring_scope_preview },
        "recurring_lineage_history": if hide_series_siblings { Vec::<serde_json::Value>::new() } else { recurring_lineage_history },
        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
        "is_blocked": blocked,
        "visibility_mode": if blocked { "blocked" } else { "full" },
        "can_edit": can_edit,
        "can_assign_interpreter": can_assign_interpreter,
    })
}
