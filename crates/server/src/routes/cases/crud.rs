use super::*;

fn symptom_matches_specialty(item: &serde_json::Value, aliases: &[&str]) -> bool {
    item["fachrichtung"]
        .as_str()
        .map(|value| {
            let normalized = value.trim().to_lowercase();
            aliases
                .iter()
                .any(|alias| normalized.contains(&alias.to_lowercase()))
        })
        .unwrap_or(false)
}

pub(super) async fn list_cases(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListCasesQuery>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[Role::PatientManager, Role::Ceo, Role::CeoAssistant]) {
        return e;
    }

    if let Some(ref status) = query.status
        && !is_valid_case_status(status)
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid status");
    }

    let search_pattern = format!("%{}%", query.search.unwrap_or_default());
    let view_rule_scope =
        match crate::routes::patients::load_patient_view_rule_scope(&state, &auth).await {
            Ok(scope) => scope,
            Err(resp) => return resp,
        };
    let denied_patient_ids: Vec<Uuid> = view_rule_scope
        .record_rule_ids()
        .filter(|id| view_rule_scope.decision(*id) == Some(false))
        .collect();
    let deny_all_patients = view_rule_scope.all_decision() == Some(false);
    let allow_all_patients = view_rule_scope.all_decision() == Some(true);
    let allowed_patient_ids: Vec<Uuid> = view_rule_scope.allowed_record_ids().collect();
    let full_access = auth.role.has_full_access();
    let ceo_assistant = auth.role == Role::CeoAssistant;

    match sqlx::query(
        r#"SELECT c.id, c.case_id, c.patient_id, c.lead_id, c.source_lead_id, c.manager_id,
                  c.status, c.closed_reason, c.closed_at, c.status_changed_at,
                  c.hauptanfragegrund, c.created_at,
                  COALESCE(p.first_name, l.first_name) AS first_name,
                  COALESCE(p.last_name, l.last_name) AS last_name,
                  p.patient_id AS p_pid,
                  ord.id AS linked_order_id
           FROM cases c
           LEFT JOIN patients p ON p.id = c.patient_id
           LEFT JOIN leads l ON l.id = COALESCE(c.source_lead_id, c.lead_id)
           LEFT JOIN LATERAL (
               SELECT o.id FROM orders o
               WHERE o.case_id = c.id
               ORDER BY o.created_at ASC
               LIMIT 1
           ) ord ON true
           WHERE ($1::text = '%%'
                  OR de_normalize(concat_ws(' ',
                       c.case_id, c.hauptanfragegrund, c.zuweiser,
                       p.first_name, p.last_name, p.patient_id, l.first_name, l.last_name,
                       p.email, p.phone_primary, p.phone_secondary, l.email, l.phone,
                       p.insurance_number
                     )) LIKE de_normalize($1)
                  OR (length(regexp_replace($1, '\D', '', 'g')) >= 3 AND
                      phone_digits(concat_ws(' ', p.phone_primary, p.phone_secondary, l.phone))
                      LIKE '%' || regexp_replace($1, '\D', '', 'g') || '%')
           )
             AND ($2::text IS NULL OR c.status = $2)
             AND ($3::uuid IS NULL OR c.patient_id = $3)
             AND ($4::uuid IS NULL OR c.lead_id = $4 OR c.source_lead_id = $4)
             AND (
                 $5::boolean
                 OR (
                     c.patient_id IS NOT NULL
                     AND NOT (c.patient_id = ANY($8::uuid[]))
                     AND (NOT $9::boolean OR c.patient_id = ANY($11::uuid[]))
                     AND (
                         $6::boolean
                         OR $10::boolean
                         OR c.patient_id = ANY($11::uuid[])
                         OR EXISTS (
                             SELECT 1
                             FROM patient_assignments pa
                             WHERE pa.patient_id = c.patient_id
                               AND pa.user_id = $7
                               AND pa.revoked_at IS NULL
                         )
                     )
                 )
                 OR (
                     c.patient_id IS NULL
                     AND c.lead_id IS NOT NULL
                     AND ($6::boolean OR c.manager_id = $7)
                 )
             )
           ORDER BY c.created_at DESC
           LIMIT 200"#,
    )
    .bind(search_pattern)
    .bind(query.status)
    .bind(query.patient_id)
    .bind(query.lead_id)
    .bind(full_access)
    .bind(ceo_assistant)
    .bind(auth.user_id)
    .bind(&denied_patient_ids)
    .bind(deny_all_patients)
    .bind(allow_all_patients)
    .bind(&allowed_patient_ids)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => {
            let mut cases = Vec::with_capacity(rows.len());
            for r in rows {
                let case_id = r.try_get::<Uuid, _>("id").unwrap_or_default();
                let patient_id = r
                    .try_get::<Option<Uuid>, _>("patient_id")
                    .unwrap_or_default();
                let lead_id = r.try_get::<Option<Uuid>, _>("lead_id").unwrap_or_default();
                let source_lead_id = r
                    .try_get::<Option<Uuid>, _>("source_lead_id")
                    .unwrap_or_default();

                match can_access_case_subject(&state, &auth, case_id, patient_id, lead_id).await {
                    Ok(true) => {}
                    Ok(false) => continue,
                    Err(resp) => return resp,
                }

                cases.push(serde_json::json!({
                    "id": case_id,
                    "case_uuid": case_id,
                    "case_id": r.try_get::<String, _>("case_id").unwrap_or_default(),
                    "patient_id": patient_id,
                    "lead_id": lead_id,
                    "source_lead_id": source_lead_id,
                    "linked_order_id": r.try_get::<Option<Uuid>, _>("linked_order_id").unwrap_or_default(),
                    "patient_name": format!(
                        "{} {}",
                        r.try_get::<String, _>("first_name").unwrap_or_default(),
                        r.try_get::<String, _>("last_name").unwrap_or_default()
                    ),
                    "patient_pid": r.try_get::<String, _>("p_pid").unwrap_or_default(),
                    "status": r.try_get::<String, _>("status").unwrap_or_default(),
                    "closed_reason": r.try_get::<Option<String>, _>("closed_reason").unwrap_or_default(),
                    "closed_at": r.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("closed_at").unwrap_or_default().map(|v| v.to_rfc3339()),
                    "status_changed_at": r.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("status_changed_at").unwrap_or_default().map(|v| v.to_rfc3339()),
                    "hauptanfragegrund": r.try_get::<Option<String>, _>("hauptanfragegrund").unwrap_or_default(),
                    "created_at": r.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|v| v.to_rfc3339()).unwrap_or_default(),
                }));
            }
            Json(cases).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to list cases");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to list cases")
        }
    }
}

pub(super) async fn create_case(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CreateCaseRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }

    let subject = match access::RecordSubject::from_ids(body.patient_id, body.lead_id) {
        Ok(subject) => subject,
        Err(access::RecordSubjectError::Missing) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Case requires patient_id or lead_id",
            );
        }
        Err(access::RecordSubjectError::Ambiguous) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Case cannot belong to patient and lead at the same time",
            );
        }
    };

    match subject {
        access::RecordSubject::Patient(patient_id) => {
            if let Err(resp) = ensure_patient_write_access(&state, &auth, patient_id).await {
                return resp;
            }
        }
        access::RecordSubject::Lead(lead_id) => {
            let lead = match sqlx::query("SELECT converted_patient_id FROM leads WHERE id = $1")
                .bind(lead_id)
                .fetch_optional(&state.db)
                .await
            {
                Ok(Some(row)) => row,
                Ok(None) => return err(StatusCode::NOT_FOUND, "Lead not found"),
                Err(error) => {
                    tracing::error!(error = %error, lead_id = %lead_id, "load lead case subject");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            };
            if lead
                .try_get::<Option<Uuid>, _>("converted_patient_id")
                .unwrap_or_default()
                .is_some()
            {
                return err(
                    StatusCode::CONFLICT,
                    "Converted lead must use its patient context",
                );
            }

            let existing = match sqlx::query(
                r#"SELECT id, case_id, manager_id, created_at, retention_until
                   FROM cases
                   WHERE lead_id = $1 OR source_lead_id = $1
                   ORDER BY created_at DESC, id DESC
                   LIMIT 1"#,
            )
            .bind(lead_id)
            .fetch_optional(&state.db)
            .await
            {
                Ok(value) => value,
                Err(error) => {
                    tracing::error!(error = %error, lead_id = %lead_id, "load existing lead case");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            };
            if let Some(row) = existing {
                let manager_id = row.try_get::<Uuid, _>("manager_id").unwrap_or_default();
                if !auth.role.has_full_access() && manager_id != auth.user_id {
                    return err(StatusCode::FORBIDDEN, "Insufficient permissions");
                }
                return (
                    StatusCode::OK,
                    Json(serde_json::json!({
                        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                        "case_uuid": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                        "case_id": row.try_get::<String, _>("case_id").unwrap_or_default(),
                        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                        "retention_until": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("retention_until").unwrap_or_default().map(|value| value.to_rfc3339()),
                        "already_exists": true,
                    })),
                )
                    .into_response();
            }
        }
    }

    let seq: i64 = match sqlx::query_scalar!("SELECT nextval('case_id_seq') AS \"v!\"")
        .fetch_one(&state.db)
        .await
    {
        Ok(v) => v,
        Err(e) => {
            tracing::error!(error = %e, "seq error");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let cid = gen_case_id(seq);

    let zuweiser_label =
        match resolve_case_doctor_label(&state, body.zuweiser_doctor_id, body.zuweiser.as_deref())
            .await
        {
            Ok(value) => value,
            Err(resp) => return resp,
        };

    let retention_years = load_case_retention_years(&state, 30).await;

    let row = match sqlx::query(
        "INSERT INTO cases (
            case_id, patient_id, lead_id, source_lead_id, manager_id, hauptanfragegrund,
            zuweiser_doctor_id, zuweiser, retention_until, last_clinical_update_at
         )
         VALUES ($1, $2, $3, $3, $4, $5, $6, $7, now() + ($8 * interval '1 year'), now())
         RETURNING id, case_id, created_at, retention_until",
    )
    .bind(&cid)
    .bind(subject.patient_id())
    .bind(subject.lead_id())
    .bind(auth.user_id)
    .bind(body.hauptanfragegrund.clone())
    .bind(body.zuweiser_doctor_id)
    .bind(zuweiser_label.clone())
    .bind(retention_years)
    .fetch_one(&state.db)
    .await
    {
        Ok(r) => r,
        Err(e) => {
            tracing::error!(error = %e, "create case");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let created_case_id = row.try_get::<Uuid, _>("id").unwrap_or_default();
    let created_case_code = row.try_get::<String, _>("case_id").unwrap_or(cid.clone());
    let created_at = row
        .try_get::<chrono::DateTime<chrono::Utc>, _>("created_at")
        .unwrap_or_else(|_| chrono::Utc::now());
    let retention_until = row
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("retention_until")
        .unwrap_or_default();

    if let (Some(patient_uuid), Some(initial_anamnesis)) = (
        subject.patient_id(),
        body.aktuelle_anamnese
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty()),
    ) && let Ok(mut narrative_tx) = state.db.begin().await
    {
        let _ = sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
            .bind(patient_uuid.to_string())
            .execute(&mut *narrative_tx)
            .await;
        let previous = sqlx::query(
            r#"UPDATE patient_clinical_narrative
               SET is_active = false
               WHERE patient_id = $1 AND is_active = true
               RETURNING id, anamnese_vorgeschichte, anamnese_vegetative, anamnese_sozial,
                         anamnese_familie, untersuchungsbefund, beurteilung, verlauf, red_flags"#,
        )
        .bind(patient_uuid)
        .fetch_optional(&mut *narrative_tx)
        .await;
        match previous {
            Ok(prev_row) => {
                let new_narrative_id = Uuid::new_v4();
                let prev_id = prev_row
                    .as_ref()
                    .and_then(|r| r.try_get::<Uuid, _>("id").ok());
                let prev_vorgeschichte = prev_row
                    .as_ref()
                    .and_then(|r| {
                        r.try_get::<Option<String>, _>("anamnese_vorgeschichte")
                            .ok()
                    })
                    .flatten();
                let prev_vegetative = prev_row
                    .as_ref()
                    .and_then(|r| r.try_get::<Option<String>, _>("anamnese_vegetative").ok())
                    .flatten();
                let prev_sozial = prev_row
                    .as_ref()
                    .and_then(|r| r.try_get::<Option<String>, _>("anamnese_sozial").ok())
                    .flatten();
                let prev_familie = prev_row
                    .as_ref()
                    .and_then(|r| r.try_get::<Option<String>, _>("anamnese_familie").ok())
                    .flatten();
                let prev_befund = prev_row
                    .as_ref()
                    .and_then(|r| r.try_get::<Option<String>, _>("untersuchungsbefund").ok())
                    .flatten();
                let prev_beurteilung = prev_row
                    .as_ref()
                    .and_then(|r| r.try_get::<Option<String>, _>("beurteilung").ok())
                    .flatten();
                let prev_verlauf = prev_row
                    .as_ref()
                    .and_then(|r| r.try_get::<Option<String>, _>("verlauf").ok())
                    .flatten();
                let prev_red_flags = prev_row
                    .as_ref()
                    .and_then(|r| r.try_get::<Option<String>, _>("red_flags").ok())
                    .flatten();

                let inserted = sqlx::query(
                    r#"INSERT INTO patient_clinical_narrative
                           (id, patient_id, case_id, anamnese_aktuelle,
                            anamnese_vorgeschichte, anamnese_vegetative, anamnese_sozial,
                            anamnese_familie, untersuchungsbefund, beurteilung, verlauf,
                            red_flags, anamnese_at, is_active)
                       VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, now(), true)"#,
                )
                .bind(new_narrative_id)
                .bind(patient_uuid)
                .bind(created_case_id)
                .bind(initial_anamnesis)
                .bind(prev_vorgeschichte)
                .bind(prev_vegetative)
                .bind(prev_sozial)
                .bind(prev_familie)
                .bind(prev_befund)
                .bind(prev_beurteilung)
                .bind(prev_verlauf)
                .bind(prev_red_flags)
                .execute(&mut *narrative_tx)
                .await;
                let specs_ok = if inserted.is_ok() {
                    if let Some(source_narrative_id) = prev_id {
                        sqlx::query(
                            r#"INSERT INTO patient_narrative_specializations
                                   (narrative_id, specialization_id, narrative_text, assessment_text, sort_order)
                               SELECT $1, specialization_id, narrative_text, assessment_text, sort_order
                               FROM patient_narrative_specializations
                               WHERE narrative_id = $2
                               ON CONFLICT (narrative_id, specialization_id) DO NOTHING"#,
                        )
                        .bind(new_narrative_id)
                        .bind(source_narrative_id)
                        .execute(&mut *narrative_tx)
                        .await
                    } else {
                        Ok(sqlx::postgres::PgQueryResult::default())
                    }
                } else {
                    Ok(sqlx::postgres::PgQueryResult::default())
                };
                if let Err(error) = inserted {
                    tracing::error!(error = %error, case_id = %created_case_id, patient_id = %patient_uuid, "save initial case anamnesis narrative");
                } else if let Err(error) = specs_ok {
                    tracing::error!(error = %error, case_id = %created_case_id, patient_id = %patient_uuid, "copy narrative specializations on create_case");
                } else if let Err(error) = narrative_tx.commit().await {
                    tracing::error!(error = %error, case_id = %created_case_id, patient_id = %patient_uuid, "commit initial case anamnesis narrative");
                }
            }
            Err(error) => {
                tracing::error!(error = %error, case_id = %created_case_id, patient_id = %patient_uuid, "deactivate prior narrative on create_case");
            }
        }
    }

    let overview_snapshot = serde_json::json!({
        "hauptanfragegrund": body.hauptanfragegrund,
        "zuweiser_doctor_id": body.zuweiser_doctor_id,
        "zuweiser": zuweiser_label,
    });

    version_log(
        &state,
        created_case_id,
        auth.user_id,
        "overview",
        serde_json::Value::Null,
        overview_snapshot,
    )
    .await;

    state.audit_sender.try_send(audit::domain_event(
        "create_case",
        Some(auth.user_id),
        "case",
        Some(created_case_id),
        serde_json::json!({
            "case_id": created_case_code.clone(),
            "patient_id": subject.patient_id(),
            "lead_id": subject.lead_id(),
        }),
    ));
    crate::realtime::publish_case_event(
        &state,
        Some(auth.user_id),
        "case.created",
        created_case_id,
        serde_json::json!({
            "case_id": created_case_code.clone(),
            "patient_id": subject.patient_id(),
            "lead_id": subject.lead_id(),
        }),
    )
    .await;

    tracing::info!(by = %auth.user_id, case = %created_case_code, "Case created");

    (
        StatusCode::CREATED,
        Json(serde_json::json!({
            "id": created_case_id,
            "case_uuid": created_case_id,
            "case_id": created_case_code,
            "patient_id": subject.patient_id(),
            "lead_id": subject.lead_id(),
            "created_at": created_at,
            "retention_until": retention_until.map(|value| value.to_rfc3339()),
        })),
    )
        .into_response()
}

pub(super) async fn get_case_full(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(case_uuid): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[Role::PatientManager, Role::Ceo, Role::CeoAssistant]) {
        return e;
    }

    let case = match sqlx::query(
        r#"SELECT c.id, c.case_id, c.patient_id, c.lead_id, c.source_lead_id,
                  c.manager_id, c.status,
                  c.closed_reason, c.closed_at, c.status_changed_at,
                  c.hauptanfragegrund, c.zuweiser_doctor_id, c.zuweiser, c.intake_snapshot,
                  c.notes, c.created_at, c.updated_at, c.retention_until,
                  c.last_clinical_update_at, c.version_count,
                  c.intake_completed_at, c.intake_completed_by,
                  d.name AS zuweiser_doctor_name,
                  p.name AS zuweiser_provider_name,
                  pat.patient_id AS patient_pid,
                  pat.first_name AS patient_first_name,
                  pat.last_name AS patient_last_name,
                  mgr.name AS manager_name,
                  ord.id AS linked_order_id,
                  ord.order_number AS linked_order_number
           FROM cases c
           LEFT JOIN provider_doctors d ON d.id = c.zuweiser_doctor_id
           LEFT JOIN providers p ON p.id = d.provider_id
           LEFT JOIN patients pat ON pat.id = c.patient_id
           LEFT JOIN users mgr ON mgr.id = c.manager_id
           LEFT JOIN LATERAL (
               SELECT o.id, o.order_number FROM orders o
               WHERE o.case_id = c.id
               ORDER BY o.created_at ASC
               LIMIT 1
           ) ord ON true
           WHERE c.id = $1"#,
    )
    .bind(case_uuid)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(c)) => c,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Case not found"),
        Err(e) => {
            tracing::error!(error = %e, "get case");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let case_id = case.try_get::<Uuid, _>("id").unwrap_or(case_uuid);
    let patient_id = case
        .try_get::<Option<Uuid>, _>("patient_id")
        .unwrap_or_default();
    let lead_id = case
        .try_get::<Option<Uuid>, _>("lead_id")
        .unwrap_or_default();
    let source_lead_id = case
        .try_get::<Option<Uuid>, _>("source_lead_id")
        .unwrap_or_default();
    match can_access_case_subject(&state, &auth, case_id, patient_id, lead_id).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let (
        pains_res,
        symptoms_res,
        cardiology_res,
        gastroenterology_res,
        orthopedics_res,
        neurology_res,
        pulmonology_res,
        urology_res,
        recent_history_res,
    ) = tokio::join!(
        sqlx::query!("SELECT lokalisierung, seit_wann, ursache, qualitaet, kontinuitaet, entwicklung, nrs_aktuell, nrs_anfang, dauer_anfang, dauer_aktuell, ausstrahlung, auftreten FROM pain_records WHERE case_id = $1 ORDER BY sort_order", case_uuid)
            .fetch_all(&state.db),
        sqlx::query!(
            "SELECT beschreibung, fachrichtung FROM symptome WHERE case_id = $1 ORDER BY sort_order",
            case_uuid
        )
        .fetch_all(&state.db),
        sqlx::query(
            r#"SELECT is_relevant, chest_pain, dyspnea, palpitations, syncope, edema,
                      known_diagnosis, prior_cardiac_workup, cardiovascular_risk_factors,
                      anticoagulation, family_history, red_flags, notes
               FROM case_cardiology_assessments
               WHERE case_id = $1"#,
        )
        .bind(case_uuid)
        .fetch_optional(&state.db),
        sqlx::query(
            r#"SELECT is_relevant, abdominal_pain, reflux, nausea, diarrhea, constipation,
                      gi_bleeding, prior_endoscopy, bowel_habits, liver_history,
                      food_intolerance, red_flags, notes
               FROM case_gastroenterology_assessments
               WHERE case_id = $1"#,
        )
        .bind(case_uuid)
        .fetch_optional(&state.db),
        sqlx::query(
            r#"SELECT is_relevant, joint_pain, back_pain, mobility_limitation, trauma_history,
                      prior_imaging, assistive_devices, physiotherapy_history, pain_triggers,
                      red_flags, notes
               FROM case_orthopedics_assessments
               WHERE case_id = $1"#,
        )
        .bind(case_uuid)
        .fetch_optional(&state.db),
        sqlx::query(
            r#"SELECT is_relevant, headache, dizziness, sensory_changes, weakness,
                      seizure_history, gait_balance_issues, prior_neuro_imaging,
                      prior_neurology_workup, cognitive_changes, red_flags, notes
               FROM case_neurology_assessments
               WHERE case_id = $1"#,
        )
        .bind(case_uuid)
        .fetch_optional(&state.db),
        sqlx::query(
            r#"SELECT is_relevant, chronic_cough, dyspnea, wheezing, chest_tightness,
                      hemoptysis, smoking_history, prior_chest_imaging, inhaler_therapy,
                      sleep_apnea_history, red_flags, notes
               FROM case_pulmonology_assessments
               WHERE case_id = $1"#,
        )
        .bind(case_uuid)
        .fetch_optional(&state.db),
        sqlx::query(
            r#"SELECT is_relevant, dysuria, hematuria, flank_pain, urinary_frequency,
                      urinary_retention, incontinence, prior_urology_workup,
                      catheter_history, stone_history, red_flags, notes
               FROM case_urology_assessments
               WHERE case_id = $1"#,
        )
        .bind(case_uuid)
        .fetch_optional(&state.db),
        load_case_history(&state.db, case_uuid, 12),
    );
    let pains = pains_res.unwrap_or_default();
    let symptoms = symptoms_res.unwrap_or_default();
    let cardiology = cardiology_res.ok().flatten();
    let gastroenterology = gastroenterology_res.ok().flatten();
    let orthopedics = orthopedics_res.ok().flatten();
    let neurology = neurology_res.ok().flatten();
    let pulmonology = pulmonology_res.ok().flatten();
    let urology = urology_res.ok().flatten();
    let mut pains_json = Vec::new();
    for p in pains {
        pains_json.push(serde_json::json!({"lokalisierung": p.lokalisierung, "seit_wann": p.seit_wann, "ursache": p.ursache, "qualitaet": p.qualitaet, "kontinuitaet": p.kontinuitaet, "entwicklung": p.entwicklung, "nrs_aktuell": p.nrs_aktuell, "nrs_anfang": p.nrs_anfang, "dauer_anfang": p.dauer_anfang, "dauer_aktuell": p.dauer_aktuell, "ausstrahlung": p.ausstrahlung, "auftreten": p.auftreten}));
    }
    let mut symptoms_json = Vec::new();
    for s in symptoms {
        symptoms_json.push(
            serde_json::json!({"beschreibung": s.beschreibung, "fachrichtung": s.fachrichtung}),
        );
    }
    let cardiology_recommended = symptoms_json
        .iter()
        .any(|item| symptom_matches_specialty(item, &["cardio", "kardio"]));
    let gastroenterology_recommended = symptoms_json
        .iter()
        .any(|item| symptom_matches_specialty(item, &["gastro", "kolo", "colo"]));
    let orthopedics_recommended = symptoms_json
        .iter()
        .any(|item| symptom_matches_specialty(item, &["ortho", "orthop", "trauma", "bewegung"]));
    let neurology_recommended = symptoms_json
        .iter()
        .any(|item| symptom_matches_specialty(item, &["neuro", "neurol"]));
    let pulmonology_recommended = symptoms_json.iter().any(|item| {
        symptom_matches_specialty(item, &["pulmo", "pneumo", "respir", "asthma", "lung"])
    });
    let urology_recommended = symptoms_json.iter().any(|item| {
        symptom_matches_specialty(
            item,
            &["uro", "urolog", "renal", "kidney", "bladder", "prostat"],
        )
    });
    let recent_history = match recent_history_res {
        Ok(items) => items,
        Err(e) => {
            tracing::error!(error = %e, case_id = %case_uuid, "load case history");
            Vec::new()
        }
    };

    Json(serde_json::json!({
        "id": case_id,
        "case_uuid": case_id,
        "case_id": case.try_get::<String, _>("case_id").unwrap_or_default(),
        "patient_id": patient_id,
        "lead_id": lead_id,
        "source_lead_id": source_lead_id,
        "patient_pid": case.try_get::<Option<String>, _>("patient_pid").unwrap_or_default(),
        "patient_first_name": case.try_get::<Option<String>, _>("patient_first_name").unwrap_or_default(),
        "patient_last_name": case.try_get::<Option<String>, _>("patient_last_name").unwrap_or_default(),
        "manager_name": case.try_get::<Option<String>, _>("manager_name").unwrap_or_default(),
        "linked_order_id": case.try_get::<Option<Uuid>, _>("linked_order_id").unwrap_or_default(),
        "linked_order_number": case.try_get::<Option<String>, _>("linked_order_number").unwrap_or_default(),
        "manager_id": case.try_get::<Uuid, _>("manager_id").unwrap_or_default(),
        "status": case.try_get::<String, _>("status").unwrap_or_default(),
        "closed_reason": case.try_get::<Option<String>, _>("closed_reason").unwrap_or_default(),
        "closed_at": case.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("closed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "status_changed_at": case.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("status_changed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "hauptanfragegrund": case.try_get::<Option<String>, _>("hauptanfragegrund").unwrap_or_default(),
        "intake_snapshot": case.try_get::<Option<serde_json::Value>, _>("intake_snapshot").unwrap_or_default(),
        "zuweiser_doctor_id": case.try_get::<Option<Uuid>, _>("zuweiser_doctor_id").unwrap_or_default(),
        "zuweiser": case.try_get::<Option<String>, _>("zuweiser").unwrap_or_default(),
        "zuweiser_registry_name": case.try_get::<Option<String>, _>("zuweiser_doctor_name").unwrap_or_default(),
        "zuweiser_provider_name": case.try_get::<Option<String>, _>("zuweiser_provider_name").unwrap_or_default(),
        "notes": case.try_get::<Option<String>, _>("notes").unwrap_or_default(),
        "created_at": case.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        "updated_at": case.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
        "retention_until": case.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("retention_until").unwrap_or_default().map(|value| value.to_rfc3339()),
        "last_clinical_update_at": case.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("last_clinical_update_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "version_count": case.try_get::<i32, _>("version_count").unwrap_or_default(),
        "intake_completed_at": case.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("intake_completed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
        "intake_completed_by": case.try_get::<Option<Uuid>, _>("intake_completed_by").unwrap_or_default(),
        "pain_records": pains_json,
        "symptome": symptoms_json,
        "cardiology_recommended": cardiology_recommended,
        "cardiology": cardiology.map(|item| serde_json::json!({
            "is_relevant": item.try_get::<bool, _>("is_relevant").unwrap_or(false),
            "chest_pain": item.try_get::<bool, _>("chest_pain").unwrap_or(false),
            "dyspnea": item.try_get::<bool, _>("dyspnea").unwrap_or(false),
            "palpitations": item.try_get::<bool, _>("palpitations").unwrap_or(false),
            "syncope": item.try_get::<bool, _>("syncope").unwrap_or(false),
            "edema": item.try_get::<bool, _>("edema").unwrap_or(false),
            "known_diagnosis": item.try_get::<Option<String>, _>("known_diagnosis").unwrap_or_default(),
            "prior_cardiac_workup": item.try_get::<Option<String>, _>("prior_cardiac_workup").unwrap_or_default(),
            "cardiovascular_risk_factors": item.try_get::<Option<String>, _>("cardiovascular_risk_factors").unwrap_or_default(),
            "anticoagulation": item.try_get::<Option<String>, _>("anticoagulation").unwrap_or_default(),
            "family_history": item.try_get::<Option<String>, _>("family_history").unwrap_or_default(),
            "red_flags": item.try_get::<Option<String>, _>("red_flags").unwrap_or_default(),
            "notes": item.try_get::<Option<String>, _>("notes").unwrap_or_default(),
        })),
        "gastroenterology_recommended": gastroenterology_recommended,
        "gastroenterology": gastroenterology.map(|item| serde_json::json!({
            "is_relevant": item.try_get::<bool, _>("is_relevant").unwrap_or(false),
            "abdominal_pain": item.try_get::<bool, _>("abdominal_pain").unwrap_or(false),
            "reflux": item.try_get::<bool, _>("reflux").unwrap_or(false),
            "nausea": item.try_get::<bool, _>("nausea").unwrap_or(false),
            "diarrhea": item.try_get::<bool, _>("diarrhea").unwrap_or(false),
            "constipation": item.try_get::<bool, _>("constipation").unwrap_or(false),
            "gi_bleeding": item.try_get::<bool, _>("gi_bleeding").unwrap_or(false),
            "prior_endoscopy": item.try_get::<Option<String>, _>("prior_endoscopy").unwrap_or_default(),
            "bowel_habits": item.try_get::<Option<String>, _>("bowel_habits").unwrap_or_default(),
            "liver_history": item.try_get::<Option<String>, _>("liver_history").unwrap_or_default(),
            "food_intolerance": item.try_get::<Option<String>, _>("food_intolerance").unwrap_or_default(),
            "red_flags": item.try_get::<Option<String>, _>("red_flags").unwrap_or_default(),
            "notes": item.try_get::<Option<String>, _>("notes").unwrap_or_default(),
        })),
        "orthopedics_recommended": orthopedics_recommended,
        "orthopedics": orthopedics.map(|item| serde_json::json!({
            "is_relevant": item.try_get::<bool, _>("is_relevant").unwrap_or(false),
            "joint_pain": item.try_get::<bool, _>("joint_pain").unwrap_or(false),
            "back_pain": item.try_get::<bool, _>("back_pain").unwrap_or(false),
            "mobility_limitation": item.try_get::<bool, _>("mobility_limitation").unwrap_or(false),
            "trauma_history": item.try_get::<bool, _>("trauma_history").unwrap_or(false),
            "prior_imaging": item.try_get::<Option<String>, _>("prior_imaging").unwrap_or_default(),
            "assistive_devices": item.try_get::<Option<String>, _>("assistive_devices").unwrap_or_default(),
            "physiotherapy_history": item.try_get::<Option<String>, _>("physiotherapy_history").unwrap_or_default(),
            "pain_triggers": item.try_get::<Option<String>, _>("pain_triggers").unwrap_or_default(),
            "red_flags": item.try_get::<Option<String>, _>("red_flags").unwrap_or_default(),
            "notes": item.try_get::<Option<String>, _>("notes").unwrap_or_default(),
        })),
        "neurology_recommended": neurology_recommended,
        "neurology": neurology.map(|item| serde_json::json!({
            "is_relevant": item.try_get::<bool, _>("is_relevant").unwrap_or(false),
            "headache": item.try_get::<bool, _>("headache").unwrap_or(false),
            "dizziness": item.try_get::<bool, _>("dizziness").unwrap_or(false),
            "sensory_changes": item.try_get::<bool, _>("sensory_changes").unwrap_or(false),
            "weakness": item.try_get::<bool, _>("weakness").unwrap_or(false),
            "seizure_history": item.try_get::<bool, _>("seizure_history").unwrap_or(false),
            "gait_balance_issues": item.try_get::<bool, _>("gait_balance_issues").unwrap_or(false),
            "prior_neuro_imaging": item.try_get::<Option<String>, _>("prior_neuro_imaging").unwrap_or_default(),
            "prior_neurology_workup": item.try_get::<Option<String>, _>("prior_neurology_workup").unwrap_or_default(),
            "cognitive_changes": item.try_get::<Option<String>, _>("cognitive_changes").unwrap_or_default(),
            "red_flags": item.try_get::<Option<String>, _>("red_flags").unwrap_or_default(),
            "notes": item.try_get::<Option<String>, _>("notes").unwrap_or_default(),
        })),
        "pulmonology_recommended": pulmonology_recommended,
        "pulmonology": pulmonology.map(|item| serde_json::json!({
            "is_relevant": item.try_get::<bool, _>("is_relevant").unwrap_or(false),
            "chronic_cough": item.try_get::<bool, _>("chronic_cough").unwrap_or(false),
            "dyspnea": item.try_get::<bool, _>("dyspnea").unwrap_or(false),
            "wheezing": item.try_get::<bool, _>("wheezing").unwrap_or(false),
            "chest_tightness": item.try_get::<bool, _>("chest_tightness").unwrap_or(false),
            "hemoptysis": item.try_get::<bool, _>("hemoptysis").unwrap_or(false),
            "smoking_history": item.try_get::<Option<String>, _>("smoking_history").unwrap_or_default(),
            "prior_chest_imaging": item.try_get::<Option<String>, _>("prior_chest_imaging").unwrap_or_default(),
            "inhaler_therapy": item.try_get::<Option<String>, _>("inhaler_therapy").unwrap_or_default(),
            "sleep_apnea_history": item.try_get::<Option<String>, _>("sleep_apnea_history").unwrap_or_default(),
            "red_flags": item.try_get::<Option<String>, _>("red_flags").unwrap_or_default(),
            "notes": item.try_get::<Option<String>, _>("notes").unwrap_or_default(),
        })),
        "urology_recommended": urology_recommended,
        "urology": urology.map(|item| serde_json::json!({
            "is_relevant": item.try_get::<bool, _>("is_relevant").unwrap_or(false),
            "dysuria": item.try_get::<bool, _>("dysuria").unwrap_or(false),
            "hematuria": item.try_get::<bool, _>("hematuria").unwrap_or(false),
            "flank_pain": item.try_get::<bool, _>("flank_pain").unwrap_or(false),
            "urinary_frequency": item.try_get::<bool, _>("urinary_frequency").unwrap_or(false),
            "urinary_retention": item.try_get::<bool, _>("urinary_retention").unwrap_or(false),
            "incontinence": item.try_get::<bool, _>("incontinence").unwrap_or(false),
            "prior_urology_workup": item.try_get::<Option<String>, _>("prior_urology_workup").unwrap_or_default(),
            "catheter_history": item.try_get::<Option<String>, _>("catheter_history").unwrap_or_default(),
            "stone_history": item.try_get::<Option<String>, _>("stone_history").unwrap_or_default(),
            "red_flags": item.try_get::<Option<String>, _>("red_flags").unwrap_or_default(),
            "notes": item.try_get::<Option<String>, _>("notes").unwrap_or_default(),
        })),
        "history": recent_history,
    })).into_response()
}

pub(super) async fn list_case_doctors(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[Role::PatientManager, Role::Ceo, Role::CeoAssistant]) {
        return e;
    }

    match sqlx::query(
        r#"SELECT d.id, d.provider_id, d.name, d.title, d.role_code, d.role_label, d.subrole, d.fachbereich,
                  COALESCE((
                    SELECT jsonb_agg(
                        jsonb_build_object(
                            'id', ms.id,
                            'code', ms.code,
                            'name_en', ms.name_en,
                            'name_de', ms.name_de,
                            'name_ru', ms.name_ru,
                            'is_active', ms.is_active,
                            'sort_order', ms.sort_order,
                            'is_primary', ds.is_primary
                        )
                        ORDER BY ds.is_primary DESC, ms.sort_order, ms.name_de, ms.name_en
                    )
                    FROM provider_doctor_specializations ds
                    JOIN medical_specializations ms ON ms.id = ds.specialization_id
                    WHERE ds.doctor_id = d.id
                      AND ms.deleted_at IS NULL
                  ), '[]'::jsonb) AS specializations,
                  p.name AS provider_name
           FROM provider_doctor_links l
           JOIN provider_doctors d ON d.id = l.doctor_id
           JOIN providers p ON p.id = l.provider_id
           WHERE p.is_active = true
             AND p.provider_type = 'medical'
           ORDER BY p.name,
                    CASE d.role_code
                      WHEN 'clinical_director' THEN 1
                      WHEN 'chefarzt' THEN 2
                      WHEN 'oberarzt' THEN 3
                      WHEN 'facharzt' THEN 4
                      WHEN 'assistenzarzt' THEN 5
                      ELSE 6
                    END,
                    d.name"#,
    )
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(
            rows.into_iter()
                .map(|row| {
                    serde_json::json!({
                        "id": row.try_get::<Uuid, _>("id").unwrap_or_default(),
                        "provider_id": row.try_get::<Uuid, _>("provider_id").unwrap_or_default(),
                        "provider_name": row.try_get::<String, _>("provider_name").unwrap_or_default(),
                        "name": row.try_get::<String, _>("name").unwrap_or_default(),
                        "title": row.try_get::<Option<String>, _>("title").unwrap_or_default(),
                        "role_code": row.try_get::<Option<String>, _>("role_code").unwrap_or_default(),
                        "role_label": row.try_get::<Option<String>, _>("role_label").unwrap_or_default(),
                        "subrole": row.try_get::<Option<String>, _>("subrole").unwrap_or_default(),
                        "fachbereich": row.try_get::<Option<String>, _>("fachbereich").unwrap_or_default(),
                        "specializations": row.try_get::<serde_json::Value, _>("specializations").unwrap_or_else(|_| serde_json::json!([])),
                    })
                })
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, "Failed to list case doctors");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load case doctors")
        }
    }
}
