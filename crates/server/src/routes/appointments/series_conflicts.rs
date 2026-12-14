use super::*;

pub(super) fn conflict_slot_label(item: &serde_json::Value) -> String {
    let date = item["date"].as_str().unwrap_or_default();
    let end_date = item["end_date"].as_str().unwrap_or_default();
    let start = item["time_start"].as_str().unwrap_or_default();
    let end = item["time_end"].as_str().unwrap_or_default();
    if !end_date.is_empty() {
        return match (start.is_empty(), end.is_empty()) {
            (false, false) => format!("{date} {start} – {end_date} {end}"),
            _ => format!("{date} – {end_date}"),
        };
    }
    match (start.is_empty(), end.is_empty()) {
        (false, false) => format!("{date} {start}-{end}"),
        (false, true) => format!("{date} {start}"),
        _ => date.to_string(),
    }
}

pub(super) fn appointment_lock_key(
    namespace: u8,
    resource_id: Uuid,
    date: chrono::NaiveDate,
) -> i64 {
    let mut hasher = Sha256::new();
    hasher.update([namespace]);
    hasher.update(resource_id.as_bytes());
    hasher.update(date.to_string().as_bytes());

    let digest = hasher.finalize();
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&digest[..8]);
    i64::from_be_bytes(bytes)
}

pub(super) fn appointment_artifact_lock_key(appointment_id: Uuid) -> i64 {
    let mut hasher = Sha256::new();
    hasher.update([9]);
    hasher.update(appointment_id.as_bytes());
    let digest = hasher.finalize();
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&digest[..8]);
    i64::from_be_bytes(bytes)
}

pub(super) fn appointment_series_lock_key(series_id: Uuid) -> i64 {
    let mut hasher = Sha256::new();
    hasher.update([8]);
    hasher.update(series_id.as_bytes());
    let digest = hasher.finalize();
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&digest[..8]);
    i64::from_be_bytes(bytes)
}

pub(super) async fn acquire_appointment_series_lock(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    series_id: Uuid,
) -> Result<(), axum::response::Response> {
    let acquired = sqlx::query_scalar::<_, bool>("SELECT pg_try_advisory_xact_lock($1)")
        .bind(appointment_series_lock_key(series_id))
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, series_id = %series_id, "acquire appointment series advisory lock");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to lock appointment series",
            )
        })?;

    if !acquired {
        return Err(err_with_details(
            StatusCode::CONFLICT,
            "Appointment series is being modified; reload and retry",
            serde_json::json!({ "retryable": true }),
        ));
    }

    Ok(())
}

pub(crate) fn normalize_additional_doctors(
    appointment_type: &str,
    primary_doctor_id: Option<Uuid>,
    raw: Option<&[AdditionalAppointmentDoctorInput]>,
) -> Result<Option<Vec<AdditionalAppointmentDoctorInput>>, &'static str> {
    let Some(items) = raw else {
        return Ok(None);
    };
    if items.is_empty() {
        return Ok(Some(Vec::new()));
    }
    if appointment_type != "medical" {
        return Err("Additional doctors are only allowed for medical appointments");
    }
    if items.len() > MAX_ADDITIONAL_DOCTORS {
        return Err("Too many additional doctors");
    }
    let mut seen = HashSet::with_capacity(items.len() + 1);
    if let Some(primary) = primary_doctor_id {
        seen.insert(primary);
    }
    let mut normalized = Vec::with_capacity(items.len());
    for item in items {
        if seen.insert(item.doctor_id) {
            normalized.push(item.clone());
        }
    }
    Ok(Some(normalized))
}

pub(in crate::routes) fn collect_appointment_doctor_ids(
    primary_doctor_id: Option<Uuid>,
    additional: &[AdditionalAppointmentDoctorInput],
) -> Vec<Uuid> {
    let mut ids = Vec::with_capacity(additional.len() + usize::from(primary_doctor_id.is_some()));
    if let Some(primary) = primary_doctor_id {
        ids.push(primary);
    }
    for item in additional {
        if !ids.contains(&item.doctor_id) {
            ids.push(item.doctor_id);
        }
    }
    ids
}

pub(in crate::routes) async fn validate_additional_doctors(
    state: &AppState,
    additional: &[AdditionalAppointmentDoctorInput],
    existing_provider_ids: &HashSet<Uuid>,
) -> Result<(), axum::response::Response> {
    if additional.is_empty() {
        return Ok(());
    }
    let mut provider_ids = Vec::with_capacity(additional.len());
    let mut doctor_ids = Vec::with_capacity(additional.len());
    for item in additional {
        if !provider_ids.contains(&item.provider_id) {
            provider_ids.push(item.provider_id);
        }
        if !doctor_ids.contains(&item.doctor_id) {
            doctor_ids.push(item.doctor_id);
        }
    }
    let providers_sql = format!(
        "SELECT p.id, p.provider_type, {accepts} AS accepts_new_work
         FROM providers p
         WHERE p.id = ANY($1::uuid[])",
        accepts = crate::services::assignment_eligibility::PROVIDER_ACCEPTS_NEW_WORK_SQL,
    );
    let (provider_rows, link_rows) = tokio::try_join!(
        async {
            sqlx::query(sqlx::AssertSqlSafe(providers_sql))
                .bind(&provider_ids)
                .fetch_all(&state.db)
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, "Failed to validate additional providers");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to validate provider",
                    )
                })
        },
        async {
            sqlx::query_as::<_, (Uuid, Uuid)>(
                r#"SELECT provider_id, doctor_id
                   FROM provider_doctor_links
                   WHERE provider_id = ANY($1::uuid[])
                     AND doctor_id = ANY($2::uuid[])"#,
            )
            .bind(&provider_ids)
            .bind(&doctor_ids)
            .fetch_all(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, "Failed to validate additional provider doctors");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate provider doctor",
                )
            })
        },
    )?;
    let mut providers: HashMap<Uuid, (String, bool)> = HashMap::with_capacity(provider_rows.len());
    for row in provider_rows {
        let id: Uuid = row.try_get("id").unwrap_or_default();
        let provider_type: String = row.try_get("provider_type").unwrap_or_default();
        let accepts_new_work: bool = row.try_get("accepts_new_work").unwrap_or(false);
        providers.insert(id, (provider_type, accepts_new_work));
    }
    let linked_doctors: HashSet<(Uuid, Uuid)> = link_rows.into_iter().collect();
    for item in additional {
        let Some((provider_type, accepts_new_work)) = providers.get(&item.provider_id) else {
            return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Provider not found"));
        };
        if provider_type != "medical" {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Providertyp passt nicht zum Termintyp",
            ));
        }
        if !linked_doctors.contains(&(item.provider_id, item.doctor_id)) {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Doctor does not belong to provider",
            ));
        }
        if !existing_provider_ids.contains(&item.provider_id) && !*accepts_new_work {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                crate::services::assignment_eligibility::INACTIVE_PROVIDER_MESSAGE,
            ));
        }
    }
    Ok(())
}

pub(in crate::routes) async fn load_appointments_additional_doctors_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<AdditionalAppointmentDoctorInput>>, axum::response::Response> {
    if appointment_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query(
        r#"SELECT adp.appointment_id, adp.provider_id, adp.doctor_id
           FROM appointment_doctor_participants adp
           JOIN appointments a ON a.id = adp.appointment_id
           WHERE adp.appointment_id = ANY($1)
             AND adp.doctor_id IS DISTINCT FROM a.doctor_id
           ORDER BY adp.sort_order ASC, adp.created_at ASC, adp.id ASC"#,
    )
    .bind(appointment_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "load appointment additional doctors in tx");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    let mut map: HashMap<Uuid, Vec<AdditionalAppointmentDoctorInput>> = HashMap::new();
    for row in rows {
        let appointment_id: Uuid = row.try_get("appointment_id").unwrap_or_default();
        let provider_id: Uuid = row.try_get("provider_id").unwrap_or_default();
        let doctor_id: Uuid = row.try_get("doctor_id").unwrap_or_default();
        map.entry(appointment_id)
            .or_default()
            .push(AdditionalAppointmentDoctorInput {
                provider_id,
                doctor_id,
            });
    }
    Ok(map)
}

pub(in crate::routes) async fn replace_appointment_additional_doctors_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    appointment_id: Uuid,
    additional: &[AdditionalAppointmentDoctorInput],
    created_by: Uuid,
) -> Result<(), axum::response::Response> {
    sqlx::query("DELETE FROM appointment_doctor_participants WHERE appointment_id = $1")
        .bind(appointment_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, %appointment_id, "clear appointment additional doctors");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        })?;
    if !additional.is_empty() {
        let provider_ids: Vec<Uuid> = additional.iter().map(|item| item.provider_id).collect();
        let doctor_ids: Vec<Uuid> = additional.iter().map(|item| item.doctor_id).collect();
        sqlx::query(
            r#"INSERT INTO appointment_doctor_participants (
                    appointment_id, provider_id, doctor_id, sort_order, created_by
               )
               SELECT $1, u.provider_id, u.doctor_id, (u.ord - 1)::int4, $4
               FROM UNNEST($2::uuid[], $3::uuid[]) WITH ORDINALITY
                    AS u(provider_id, doctor_id, ord)"#,
        )
        .bind(appointment_id)
        .bind(&provider_ids)
        .bind(&doctor_ids)
        .bind(created_by)
        .execute(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, %appointment_id, "insert appointment additional doctors");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
        })?;
    }
    Ok(())
}

pub(super) async fn acquire_appointment_schedule_locks(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
    interpreter_id: Option<Uuid>,
    doctor_ids: &[Uuid],
    date: chrono::NaiveDate,
    end_date: Option<chrono::NaiveDate>,
) -> Result<(), axum::response::Response> {
    let mut keys = Vec::new();
    for day in appointment_span_days(date, end_date) {
        keys.push(appointment_lock_key(1, patient_id, day));
        if let Some(interpreter_id) = interpreter_id {
            keys.push(appointment_lock_key(2, interpreter_id, day));
        }
        for &doctor_id in doctor_ids {
            keys.push(appointment_lock_key(3, doctor_id, day));
        }
    }
    keys.sort_unstable();
    keys.dedup();

    for key in keys {
        let acquired = sqlx::query_scalar::<_, bool>("SELECT pg_try_advisory_xact_lock($1)")
            .bind(key)
            .fetch_one(&mut **tx)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, advisory_key = key, date = %date, "acquire appointment advisory lock");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate appointment schedule",
                )
            })?;
        if !acquired {
            return Err(err_with_details(
                StatusCode::CONFLICT,
                "Appointment schedule is being modified; retry",
                serde_json::json!({ "retryable": true }),
            ));
        }
    }

    Ok(())
}

pub(super) async fn patient_denied_by_explicit_rule_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<bool, axum::response::Response> {
    if matches!(auth.role, Role::Ceo | Role::Patient) {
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
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, user_id = %auth.user_id, patient_id = %patient_id, "evaluate explicit patient deny rule in tx");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate patient access",
        )
    })?;
    Ok(effect.as_deref() == Some("deny"))
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn ensure_no_overlapping_appointments_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    auth: &AuthUser,
    patient_id: Uuid,
    interpreter_id: Option<Uuid>,
    doctor_ids: &[Uuid],
    date: chrono::NaiveDate,
    end_date: Option<chrono::NaiveDate>,
    time_start: Option<chrono::NaiveTime>,
    time_end: Option<chrono::NaiveTime>,
    exclude_appointment_ids: &[Uuid],
    all_day: bool,
) -> Result<(), axum::response::Response> {
    let span = AppointmentSpan::new(date, end_date, time_start, time_end);
    let rows = sqlx::query(
        r#"SELECT a.id, a.title, a.date, a.end_date, a.time_start, a.time_end, a.all_day, a.appointment_type,
                  a.care_path_kind, a.followup_milestone, a.status, a.location, a.interpreter_response,
                  a.checklist_phase, a.patient_id, a.interpreter_id, a.provider_id,
                  a.doctor_id, a.owner_user_id, a.recurrence_series_id,
                  a.recurrence_frequency, a.recurrence_interval, a.recurrence_count,
                  a.recurrence_until, a.recurrence_end_mode, a.recurrence_index,
                  p.first_name, p.last_name, p.patient_id AS patient_code,
                  pr.name AS provider_name,
                  NULLIF(concat_ws(', ', NULLIF(btrim(d.name), ''), extra_doctors.additional_doctor_names), '') AS doctor_name,
                  COALESCE(extra_doctors.participant_doctor_ids, ARRAY[]::uuid[]) AS participant_doctor_ids,
                  u.name AS interpreter_name,
                  owner.name AS owner_name,
                  owner.role AS owner_role,
                  EXISTS (
                      SELECT 1
                      FROM patient_assignments caller_assignment
                      WHERE caller_assignment.patient_id = a.patient_id
                        AND caller_assignment.user_id = $6
                        AND caller_assignment.revoked_at IS NULL
                  ) AS caller_has_assignment
           FROM appointments a
           JOIN patients p ON p.id = a.patient_id
           LEFT JOIN providers pr ON pr.id = a.provider_id
           LEFT JOIN provider_doctors d ON d.id = a.doctor_id
           LEFT JOIN LATERAL (
               SELECT
                   array_agg(adp.doctor_id) AS participant_doctor_ids,
                   string_agg(
                       adp_doctor.name,
                       ', '
                       ORDER BY adp.sort_order ASC, adp.created_at ASC, adp_doctor.name ASC
                   ) FILTER (WHERE adp.doctor_id IS DISTINCT FROM a.doctor_id) AS additional_doctor_names
               FROM appointment_doctor_participants adp
               JOIN provider_doctors adp_doctor ON adp_doctor.id = adp.doctor_id
               WHERE adp.appointment_id = a.id
           ) extra_doctors ON TRUE
           LEFT JOIN users u ON u.id = a.interpreter_id
           LEFT JOIN users owner ON owner.id = a.owner_user_id
           WHERE a.date <= $7
             AND COALESCE(a.end_date, a.date) >= $1
             AND a.status <> 'cancelled'
             AND (
                 a.patient_id = $2
                 -- A declined booking no longer holds the interpreter's slot.
                 OR ($3::uuid IS NOT NULL
                     AND a.interpreter_id = $3
                     AND a.interpreter_response IS DISTINCT FROM 'declined')
                 OR (cardinality($4::uuid[]) > 0 AND (
                     a.doctor_id = ANY($4)
                     OR EXISTS (
                         SELECT 1
                         FROM appointment_doctor_participants adp_overlap
                         WHERE adp_overlap.appointment_id = a.id
                           AND adp_overlap.doctor_id = ANY($4)
                     )
                 ))
             )
             AND NOT (a.id = ANY($5))
           ORDER BY a.time_start NULLS FIRST, a.created_at"#,
    )
    .bind(date)
    .bind(patient_id)
    .bind(interpreter_id)
    .bind(doctor_ids)
    .bind(exclude_appointment_ids)
    .bind(auth.user_id)
    .bind(span.last_day())
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(
            error = %e,
            patient_id = %patient_id,
            interpreter_id = ?interpreter_id,
            doctor_ids = ?doctor_ids,
            date = %date,
            "load blocking appointment conflicts"
        );
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate appointment schedule",
        )
    })?;

    for row in rows {
        if !appointment_span_from_row(&row).is_some_and(|other| span.overlaps(&other)) {
            continue;
        }

        let mut scopes = Vec::new();
        let patient_exempt = all_day || row.try_get::<bool, _>("all_day").unwrap_or(false);
        if row
            .try_get::<Uuid, _>("patient_id")
            .unwrap_or_else(|_| Uuid::nil())
            == patient_id
            && !patient_exempt
        {
            scopes.push("patient");
        }
        if interpreter_id.is_some()
            && row
                .try_get::<Option<Uuid>, _>("interpreter_id")
                .unwrap_or_default()
                == interpreter_id
            && row
                .try_get::<Option<String>, _>("interpreter_response")
                .unwrap_or_default()
                .as_deref()
                != Some("declined")
        {
            scopes.push("interpreter");
        }
        let row_doctor_id = row
            .try_get::<Option<Uuid>, _>("doctor_id")
            .unwrap_or_default();
        let row_participant_doctor_ids = row
            .try_get::<Vec<Uuid>, _>("participant_doctor_ids")
            .unwrap_or_default();
        if !doctor_ids.is_empty()
            && (row_doctor_id.is_some_and(|id| doctor_ids.contains(&id))
                || row_participant_doctor_ids
                    .iter()
                    .any(|id| doctor_ids.contains(id)))
        {
            scopes.push("doctor");
        }
        if scopes.is_empty() && patient_exempt {
            continue;
        }
        let appointment_id = row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil());
        let existing_patient_id = row
            .try_get::<Uuid, _>("patient_id")
            .unwrap_or_else(|_| Uuid::nil());
        let patient_denied =
            patient_denied_by_explicit_rule_in_tx(tx, auth, existing_patient_id).await?;
        let conflict_item = build_conflict_item_json(
            auth,
            &row,
            appointment_id,
            existing_patient_id,
            patient_denied,
        );
        let conflict_title = conflict_item["title"]
            .as_str()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("existing booking");
        let conflict_slot = conflict_slot_label(&conflict_item);

        let mut patient_conflicts = Vec::new();
        let mut interpreter_conflicts = Vec::new();
        let mut doctor_conflicts = Vec::new();
        if scopes.contains(&"patient") {
            patient_conflicts.push(conflict_item.clone());
        }
        if scopes.contains(&"interpreter") {
            interpreter_conflicts.push(conflict_item.clone());
        }
        if scopes.contains(&"doctor") {
            doctor_conflicts.push(conflict_item.clone());
        }
        let message = if scopes.is_empty() {
            format!(
                "Appointment conflict: selected slot overlaps with {conflict_title} at {conflict_slot}"
            )
        } else {
            format!(
                "Appointment conflict: selected slot overlaps with existing {} booking {conflict_title} at {conflict_slot}",
                scopes.join("/")
            )
        };
        return Err(err_with_details(
            StatusCode::CONFLICT,
            &message,
            serde_json::json!({
                "conflicts": {
                    "patient_conflict_count": patient_conflicts.len(),
                    "interpreter_conflict_count": interpreter_conflicts.len(),
                    "doctor_conflict_count": doctor_conflicts.len(),
                    "has_conflicts": !patient_conflicts.is_empty()
                        || !interpreter_conflicts.is_empty()
                        || !doctor_conflicts.is_empty(),
                    "patient_conflicts": patient_conflicts,
                    "interpreter_conflicts": interpreter_conflicts,
                    "doctor_conflicts": doctor_conflicts,
                }
            }),
        ));
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn fetch_conflict_rows_for_scope(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Option<Uuid>,
    interpreter_id: Option<Uuid>,
    doctor_ids: &[Uuid],
    date: chrono::NaiveDate,
    last_day: chrono::NaiveDate,
    exclude_appointment_id: Option<Uuid>,
) -> Result<Vec<sqlx::postgres::PgRow>, axum::response::Response> {
    if patient_id.is_none() && interpreter_id.is_none() && doctor_ids.is_empty() {
        return Ok(Vec::new());
    }

    sqlx::query(
        r#"SELECT a.id, a.title, a.date, a.end_date, a.time_start, a.time_end, a.all_day, a.appointment_type, a.care_path_kind, a.followup_milestone, a.status,
                  a.location, a.interpreter_response, a.checklist_phase, a.patient_id, a.interpreter_id,
                  a.provider_id, a.doctor_id, a.owner_user_id,
                  p.first_name, p.last_name, p.patient_id AS patient_code,
                  pr.name AS provider_name,
                  d.name AS primary_doctor_name,
                  NULLIF(concat_ws(', ', NULLIF(btrim(d.name), ''), extra_doctors.additional_doctor_names), '') AS doctor_name,
                  COALESCE(extra_doctors.additional_doctors, '[]'::jsonb) AS additional_doctors,
                  u.name AS interpreter_name,
                  owner.name AS owner_name,
                  owner.role AS owner_role,
                  EXISTS (
                      SELECT 1
                      FROM patient_assignments caller_assignment
                      WHERE caller_assignment.patient_id = a.patient_id
                        AND caller_assignment.user_id = $6
                        AND caller_assignment.revoked_at IS NULL
                  ) AS caller_has_assignment
           FROM appointments a
           JOIN patients p ON p.id = a.patient_id
           LEFT JOIN providers pr ON pr.id = a.provider_id
           LEFT JOIN provider_doctors d ON d.id = a.doctor_id
           LEFT JOIN LATERAL (
               SELECT jsonb_agg(
                          jsonb_build_object(
                              'provider_id', adp.provider_id,
                              'provider_name', adp_provider.name,
                              'doctor_id', adp.doctor_id,
                              'doctor_name', adp_doctor.name
                          )
                          ORDER BY adp.sort_order ASC, adp.created_at ASC, adp_doctor.name ASC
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
           WHERE a.date <= $7
             AND COALESCE(a.end_date, a.date) >= $1
             AND a.status <> 'cancelled'
             AND ($2::uuid IS NULL OR a.patient_id = $2)
             AND ($3::uuid IS NULL
                  OR (a.interpreter_id = $3
                      AND a.interpreter_response IS DISTINCT FROM 'declined'))
             AND (cardinality($4::uuid[]) = 0
                  OR a.doctor_id = ANY($4)
                  OR EXISTS (
                      SELECT 1
                      FROM appointment_doctor_participants adp_conflict
                      WHERE adp_conflict.appointment_id = a.id
                        AND adp_conflict.doctor_id = ANY($4)
                  ))
             AND ($5::uuid IS NULL OR a.id <> $5)
           ORDER BY a.time_start NULLS FIRST, a.created_at"#,
    )
    .bind(date)
    .bind(patient_id)
    .bind(interpreter_id)
    .bind(doctor_ids)
    .bind(exclude_appointment_id)
    .bind(auth.user_id)
    .bind(last_day)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(
            error = %e,
            patient_id = ?patient_id,
            interpreter_id = ?interpreter_id,
            doctor_ids = ?doctor_ids,
            date = %date,
            "Failed to load appointment conflicts"
        );
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load appointment conflicts",
        )
    })
}

#[allow(clippy::result_large_err)]
fn decode_conflicts_for_scope(
    auth: &AuthUser,
    span: AppointmentSpan,
    view_rule_scope: &crate::routes::patients::PatientViewRuleScope,
    rows: Vec<sqlx::postgres::PgRow>,
) -> Result<Vec<serde_json::Value>, axum::response::Response> {
    let mut conflicts = Vec::with_capacity(rows.len());
    for row in rows {
        if !appointment_span_from_row(&row).is_some_and(|other| span.overlaps(&other)) {
            continue;
        }

        let appointment_id = row.try_get::<Uuid, _>("id").map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode conflict",
            )
        })?;
        let patient_id = row.try_get::<Uuid, _>("patient_id").map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode conflict patient",
            )
        })?;
        let patient_denied =
            auth.role != Role::Ceo && view_rule_scope.decision(patient_id) == Some(false);

        conflicts.push(build_conflict_item_json(
            auth,
            &row,
            appointment_id,
            patient_id,
            patient_denied,
        ));
    }

    Ok(conflicts)
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn build_conflicts_payload(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    interpreter_id: Option<Uuid>,
    doctor_ids: &[Uuid],
    date: chrono::NaiveDate,
    end_date: Option<chrono::NaiveDate>,
    time_start: Option<chrono::NaiveTime>,
    time_end: Option<chrono::NaiveTime>,
    exclude_appointment_id: Option<Uuid>,
) -> Result<serde_json::Value, axum::response::Response> {
    let span = AppointmentSpan::new(date, end_date, time_start, time_end);
    let last_day = span.last_day();
    let (view_rule_scope, patient_rows, interpreter_rows, doctor_rows) = tokio::try_join!(
        crate::routes::patients::load_patient_view_rule_scope(state, auth),
        fetch_conflict_rows_for_scope(
            state,
            auth,
            Some(patient_id),
            None,
            &[],
            date,
            last_day,
            exclude_appointment_id,
        ),
        async {
            match interpreter_id {
                Some(interpreter_id) => {
                    fetch_conflict_rows_for_scope(
                        state,
                        auth,
                        None,
                        Some(interpreter_id),
                        &[],
                        date,
                        last_day,
                        exclude_appointment_id,
                    )
                    .await
                }
                None => Ok(Vec::new()),
            }
        },
        async {
            if !doctor_ids.is_empty() {
                fetch_conflict_rows_for_scope(
                    state,
                    auth,
                    None,
                    None,
                    doctor_ids,
                    date,
                    last_day,
                    exclude_appointment_id,
                )
                .await
            } else {
                Ok(Vec::new())
            }
        },
    )?;

    let patient_conflicts = decode_conflicts_for_scope(auth, span, &view_rule_scope, patient_rows)?;
    let interpreter_conflicts =
        decode_conflicts_for_scope(auth, span, &view_rule_scope, interpreter_rows)?;
    let doctor_conflicts = decode_conflicts_for_scope(auth, span, &view_rule_scope, doctor_rows)?;

    let patient_conflict_count = patient_conflicts.len();
    let interpreter_conflict_count = interpreter_conflicts.len();
    let doctor_conflict_count = doctor_conflicts.len();

    Ok(serde_json::json!({
        "patient_conflict_count": patient_conflict_count,
        "interpreter_conflict_count": interpreter_conflict_count,
        "doctor_conflict_count": doctor_conflict_count,
        "has_conflicts": patient_conflict_count > 0
            || interpreter_conflict_count > 0
            || doctor_conflict_count > 0,
        "patient_conflicts": patient_conflicts,
        "interpreter_conflicts": interpreter_conflicts,
        "doctor_conflicts": doctor_conflicts,
    }))
}
