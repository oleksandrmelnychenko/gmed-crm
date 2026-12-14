use super::*;

pub(super) async fn save_cardiology<D: CasesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(case_uuid): Path<Uuid>,
    Json(body): Json<CardiologyAssessmentRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }
    match can_write_case(&deps, &state, &auth, case_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let old_value = match load_case_section_snapshot(&state.db, case_uuid, "cardiology").await {
        Ok(value) => value.unwrap_or(serde_json::Value::Null),
        Err(e) => {
            tracing::error!(error = %e, case_id = %case_uuid, "load cardiology snapshot");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    if let Err(e) = sqlx::query(
        r#"INSERT INTO case_cardiology_assessments (
                case_id, is_relevant, chest_pain, dyspnea, palpitations, syncope, edema,
                known_diagnosis, prior_cardiac_workup, cardiovascular_risk_factors,
                anticoagulation, family_history, red_flags, notes
           ) VALUES (
                $1, $2, $3, $4, $5, $6, $7,
                $8, $9, $10, $11, $12, $13, $14
           )
           ON CONFLICT (case_id) DO UPDATE SET
                is_relevant = EXCLUDED.is_relevant,
                chest_pain = EXCLUDED.chest_pain,
                dyspnea = EXCLUDED.dyspnea,
                palpitations = EXCLUDED.palpitations,
                syncope = EXCLUDED.syncope,
                edema = EXCLUDED.edema,
                known_diagnosis = EXCLUDED.known_diagnosis,
                prior_cardiac_workup = EXCLUDED.prior_cardiac_workup,
                cardiovascular_risk_factors = EXCLUDED.cardiovascular_risk_factors,
                anticoagulation = EXCLUDED.anticoagulation,
                family_history = EXCLUDED.family_history,
                red_flags = EXCLUDED.red_flags,
                notes = EXCLUDED.notes"#,
    )
    .bind(case_uuid)
    .bind(body.is_relevant.unwrap_or(false))
    .bind(body.chest_pain.unwrap_or(false))
    .bind(body.dyspnea.unwrap_or(false))
    .bind(body.palpitations.unwrap_or(false))
    .bind(body.syncope.unwrap_or(false))
    .bind(body.edema.unwrap_or(false))
    .bind(body.known_diagnosis.clone())
    .bind(body.prior_cardiac_workup.clone())
    .bind(body.cardiovascular_risk_factors.clone())
    .bind(body.anticoagulation.clone())
    .bind(body.family_history.clone())
    .bind(body.red_flags.clone())
    .bind(body.notes.clone())
    .execute(&state.db)
    .await
    {
        tracing::error!(error = %e, case_id = %case_uuid, "save cardiology assessment");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    let new_value = match load_case_section_snapshot(&state.db, case_uuid, "cardiology").await {
        Ok(value) => value.unwrap_or(serde_json::Value::Null),
        Err(e) => {
            tracing::error!(error = %e, case_id = %case_uuid, "reload cardiology snapshot");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    version_log(
        &state,
        case_uuid,
        auth.user_id,
        "cardiology",
        old_value,
        new_value,
    )
    .await;
    Json(serde_json::json!({"ok": true})).into_response()
}

pub(super) async fn save_gastroenterology<D: CasesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(case_uuid): Path<Uuid>,
    Json(body): Json<GastroenterologyAssessmentRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }
    match can_write_case(&deps, &state, &auth, case_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let old_value = match load_case_section_snapshot(&state.db, case_uuid, "gastroenterology").await
    {
        Ok(value) => value.unwrap_or(serde_json::Value::Null),
        Err(e) => {
            tracing::error!(
                error = %e,
                case_id = %case_uuid,
                "load gastroenterology snapshot"
            );
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    if let Err(e) = sqlx::query(
        r#"INSERT INTO case_gastroenterology_assessments (
                case_id, is_relevant, abdominal_pain, reflux, nausea, diarrhea,
                constipation, gi_bleeding, prior_endoscopy, bowel_habits,
                liver_history, food_intolerance, red_flags, notes
           ) VALUES (
                $1, $2, $3, $4, $5, $6,
                $7, $8, $9, $10, $11, $12, $13, $14
           )
           ON CONFLICT (case_id) DO UPDATE SET
                is_relevant = EXCLUDED.is_relevant,
                abdominal_pain = EXCLUDED.abdominal_pain,
                reflux = EXCLUDED.reflux,
                nausea = EXCLUDED.nausea,
                diarrhea = EXCLUDED.diarrhea,
                constipation = EXCLUDED.constipation,
                gi_bleeding = EXCLUDED.gi_bleeding,
                prior_endoscopy = EXCLUDED.prior_endoscopy,
                bowel_habits = EXCLUDED.bowel_habits,
                liver_history = EXCLUDED.liver_history,
                food_intolerance = EXCLUDED.food_intolerance,
                red_flags = EXCLUDED.red_flags,
                notes = EXCLUDED.notes"#,
    )
    .bind(case_uuid)
    .bind(body.is_relevant.unwrap_or(false))
    .bind(body.abdominal_pain.unwrap_or(false))
    .bind(body.reflux.unwrap_or(false))
    .bind(body.nausea.unwrap_or(false))
    .bind(body.diarrhea.unwrap_or(false))
    .bind(body.constipation.unwrap_or(false))
    .bind(body.gi_bleeding.unwrap_or(false))
    .bind(body.prior_endoscopy.clone())
    .bind(body.bowel_habits.clone())
    .bind(body.liver_history.clone())
    .bind(body.food_intolerance.clone())
    .bind(body.red_flags.clone())
    .bind(body.notes.clone())
    .execute(&state.db)
    .await
    {
        tracing::error!(
            error = %e,
            case_id = %case_uuid,
            "save gastroenterology assessment"
        );
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    let new_value = match load_case_section_snapshot(&state.db, case_uuid, "gastroenterology").await
    {
        Ok(value) => value.unwrap_or(serde_json::Value::Null),
        Err(e) => {
            tracing::error!(
                error = %e,
                case_id = %case_uuid,
                "reload gastroenterology snapshot"
            );
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    version_log(
        &state,
        case_uuid,
        auth.user_id,
        "gastroenterology",
        old_value,
        new_value,
    )
    .await;
    Json(serde_json::json!({"ok": true})).into_response()
}

pub(super) async fn save_orthopedics<D: CasesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(case_uuid): Path<Uuid>,
    Json(body): Json<OrthopedicsAssessmentRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }
    match can_write_case(&deps, &state, &auth, case_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let old_value = match load_case_section_snapshot(&state.db, case_uuid, "orthopedics").await {
        Ok(value) => value.unwrap_or(serde_json::Value::Null),
        Err(e) => {
            tracing::error!(error = %e, case_id = %case_uuid, "load orthopedics snapshot");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    if let Err(e) = sqlx::query(
        r#"INSERT INTO case_orthopedics_assessments (
                case_id, is_relevant, joint_pain, back_pain, mobility_limitation,
                trauma_history, prior_imaging, assistive_devices, physiotherapy_history,
                pain_triggers, red_flags, notes
           ) VALUES (
                $1, $2, $3, $4, $5,
                $6, $7, $8, $9, $10, $11, $12
           )
           ON CONFLICT (case_id) DO UPDATE SET
                is_relevant = EXCLUDED.is_relevant,
                joint_pain = EXCLUDED.joint_pain,
                back_pain = EXCLUDED.back_pain,
                mobility_limitation = EXCLUDED.mobility_limitation,
                trauma_history = EXCLUDED.trauma_history,
                prior_imaging = EXCLUDED.prior_imaging,
                assistive_devices = EXCLUDED.assistive_devices,
                physiotherapy_history = EXCLUDED.physiotherapy_history,
                pain_triggers = EXCLUDED.pain_triggers,
                red_flags = EXCLUDED.red_flags,
                notes = EXCLUDED.notes"#,
    )
    .bind(case_uuid)
    .bind(body.is_relevant.unwrap_or(false))
    .bind(body.joint_pain.unwrap_or(false))
    .bind(body.back_pain.unwrap_or(false))
    .bind(body.mobility_limitation.unwrap_or(false))
    .bind(body.trauma_history.unwrap_or(false))
    .bind(body.prior_imaging.clone())
    .bind(body.assistive_devices.clone())
    .bind(body.physiotherapy_history.clone())
    .bind(body.pain_triggers.clone())
    .bind(body.red_flags.clone())
    .bind(body.notes.clone())
    .execute(&state.db)
    .await
    {
        tracing::error!(error = %e, case_id = %case_uuid, "save orthopedics assessment");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    let new_value = match load_case_section_snapshot(&state.db, case_uuid, "orthopedics").await {
        Ok(value) => value.unwrap_or(serde_json::Value::Null),
        Err(e) => {
            tracing::error!(error = %e, case_id = %case_uuid, "reload orthopedics snapshot");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    version_log(
        &state,
        case_uuid,
        auth.user_id,
        "orthopedics",
        old_value,
        new_value,
    )
    .await;
    Json(serde_json::json!({"ok": true})).into_response()
}

pub(super) async fn save_neurology<D: CasesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(case_uuid): Path<Uuid>,
    Json(body): Json<NeurologyAssessmentRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }
    match can_write_case(&deps, &state, &auth, case_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let old_value = match load_case_section_snapshot(&state.db, case_uuid, "neurology").await {
        Ok(value) => value.unwrap_or(serde_json::Value::Null),
        Err(e) => {
            tracing::error!(error = %e, case_id = %case_uuid, "load neurology snapshot");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    if let Err(e) = sqlx::query(
        r#"INSERT INTO case_neurology_assessments (
                case_id, is_relevant, headache, dizziness, sensory_changes,
                weakness, seizure_history, gait_balance_issues, prior_neuro_imaging,
                prior_neurology_workup, cognitive_changes, red_flags, notes
           ) VALUES (
                $1, $2, $3, $4, $5,
                $6, $7, $8, $9, $10, $11, $12, $13
           )
           ON CONFLICT (case_id) DO UPDATE SET
                is_relevant = EXCLUDED.is_relevant,
                headache = EXCLUDED.headache,
                dizziness = EXCLUDED.dizziness,
                sensory_changes = EXCLUDED.sensory_changes,
                weakness = EXCLUDED.weakness,
                seizure_history = EXCLUDED.seizure_history,
                gait_balance_issues = EXCLUDED.gait_balance_issues,
                prior_neuro_imaging = EXCLUDED.prior_neuro_imaging,
                prior_neurology_workup = EXCLUDED.prior_neurology_workup,
                cognitive_changes = EXCLUDED.cognitive_changes,
                red_flags = EXCLUDED.red_flags,
                notes = EXCLUDED.notes"#,
    )
    .bind(case_uuid)
    .bind(body.is_relevant.unwrap_or(false))
    .bind(body.headache.unwrap_or(false))
    .bind(body.dizziness.unwrap_or(false))
    .bind(body.sensory_changes.unwrap_or(false))
    .bind(body.weakness.unwrap_or(false))
    .bind(body.seizure_history.unwrap_or(false))
    .bind(body.gait_balance_issues.unwrap_or(false))
    .bind(body.prior_neuro_imaging.clone())
    .bind(body.prior_neurology_workup.clone())
    .bind(body.cognitive_changes.clone())
    .bind(body.red_flags.clone())
    .bind(body.notes.clone())
    .execute(&state.db)
    .await
    {
        tracing::error!(error = %e, case_id = %case_uuid, "save neurology assessment");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    let new_value = match load_case_section_snapshot(&state.db, case_uuid, "neurology").await {
        Ok(value) => value.unwrap_or(serde_json::Value::Null),
        Err(e) => {
            tracing::error!(error = %e, case_id = %case_uuid, "reload neurology snapshot");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    version_log(
        &state,
        case_uuid,
        auth.user_id,
        "neurology",
        old_value,
        new_value,
    )
    .await;
    Json(serde_json::json!({"ok": true})).into_response()
}

pub(super) async fn save_pulmonology<D: CasesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(case_uuid): Path<Uuid>,
    Json(body): Json<PulmonologyAssessmentRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }
    match can_write_case(&deps, &state, &auth, case_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let old_value = match load_case_section_snapshot(&state.db, case_uuid, "pulmonology").await {
        Ok(value) => value.unwrap_or(serde_json::Value::Null),
        Err(e) => {
            tracing::error!(error = %e, case_id = %case_uuid, "load pulmonology snapshot");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    if let Err(e) = sqlx::query(
        r#"INSERT INTO case_pulmonology_assessments (
                case_id, is_relevant, chronic_cough, dyspnea, wheezing,
                chest_tightness, hemoptysis, smoking_history, prior_chest_imaging,
                inhaler_therapy, sleep_apnea_history, red_flags, notes
           ) VALUES (
                $1, $2, $3, $4, $5,
                $6, $7, $8, $9, $10, $11, $12, $13
           )
           ON CONFLICT (case_id) DO UPDATE SET
                is_relevant = EXCLUDED.is_relevant,
                chronic_cough = EXCLUDED.chronic_cough,
                dyspnea = EXCLUDED.dyspnea,
                wheezing = EXCLUDED.wheezing,
                chest_tightness = EXCLUDED.chest_tightness,
                hemoptysis = EXCLUDED.hemoptysis,
                smoking_history = EXCLUDED.smoking_history,
                prior_chest_imaging = EXCLUDED.prior_chest_imaging,
                inhaler_therapy = EXCLUDED.inhaler_therapy,
                sleep_apnea_history = EXCLUDED.sleep_apnea_history,
                red_flags = EXCLUDED.red_flags,
                notes = EXCLUDED.notes"#,
    )
    .bind(case_uuid)
    .bind(body.is_relevant.unwrap_or(false))
    .bind(body.chronic_cough.unwrap_or(false))
    .bind(body.dyspnea.unwrap_or(false))
    .bind(body.wheezing.unwrap_or(false))
    .bind(body.chest_tightness.unwrap_or(false))
    .bind(body.hemoptysis.unwrap_or(false))
    .bind(body.smoking_history.clone())
    .bind(body.prior_chest_imaging.clone())
    .bind(body.inhaler_therapy.clone())
    .bind(body.sleep_apnea_history.clone())
    .bind(body.red_flags.clone())
    .bind(body.notes.clone())
    .execute(&state.db)
    .await
    {
        tracing::error!(error = %e, case_id = %case_uuid, "save pulmonology assessment");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    let new_value = match load_case_section_snapshot(&state.db, case_uuid, "pulmonology").await {
        Ok(value) => value.unwrap_or(serde_json::Value::Null),
        Err(e) => {
            tracing::error!(error = %e, case_id = %case_uuid, "reload pulmonology snapshot");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    version_log(
        &state,
        case_uuid,
        auth.user_id,
        "pulmonology",
        old_value,
        new_value,
    )
    .await;
    Json(serde_json::json!({"ok": true})).into_response()
}

pub(super) async fn save_urology<D: CasesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(case_uuid): Path<Uuid>,
    Json(body): Json<UrologyAssessmentRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }
    match can_write_case(&deps, &state, &auth, case_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let old_value = match load_case_section_snapshot(&state.db, case_uuid, "urology").await {
        Ok(value) => value.unwrap_or(serde_json::Value::Null),
        Err(e) => {
            tracing::error!(error = %e, case_id = %case_uuid, "load urology snapshot");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    if let Err(e) = sqlx::query(
        r#"INSERT INTO case_urology_assessments (
                case_id, is_relevant, dysuria, hematuria, flank_pain,
                urinary_frequency, urinary_retention, incontinence,
                prior_urology_workup, catheter_history, stone_history, red_flags, notes
           ) VALUES (
                $1, $2, $3, $4, $5,
                $6, $7, $8, $9, $10, $11, $12, $13
           )
           ON CONFLICT (case_id) DO UPDATE SET
                is_relevant = EXCLUDED.is_relevant,
                dysuria = EXCLUDED.dysuria,
                hematuria = EXCLUDED.hematuria,
                flank_pain = EXCLUDED.flank_pain,
                urinary_frequency = EXCLUDED.urinary_frequency,
                urinary_retention = EXCLUDED.urinary_retention,
                incontinence = EXCLUDED.incontinence,
                prior_urology_workup = EXCLUDED.prior_urology_workup,
                catheter_history = EXCLUDED.catheter_history,
                stone_history = EXCLUDED.stone_history,
                red_flags = EXCLUDED.red_flags,
                notes = EXCLUDED.notes"#,
    )
    .bind(case_uuid)
    .bind(body.is_relevant.unwrap_or(false))
    .bind(body.dysuria.unwrap_or(false))
    .bind(body.hematuria.unwrap_or(false))
    .bind(body.flank_pain.unwrap_or(false))
    .bind(body.urinary_frequency.unwrap_or(false))
    .bind(body.urinary_retention.unwrap_or(false))
    .bind(body.incontinence.unwrap_or(false))
    .bind(body.prior_urology_workup.clone())
    .bind(body.catheter_history.clone())
    .bind(body.stone_history.clone())
    .bind(body.red_flags.clone())
    .bind(body.notes.clone())
    .execute(&state.db)
    .await
    {
        tracing::error!(error = %e, case_id = %case_uuid, "save urology assessment");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    let new_value = match load_case_section_snapshot(&state.db, case_uuid, "urology").await {
        Ok(value) => value.unwrap_or(serde_json::Value::Null),
        Err(e) => {
            tracing::error!(error = %e, case_id = %case_uuid, "reload urology snapshot");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    version_log(
        &state,
        case_uuid,
        auth.user_id,
        "urology",
        old_value,
        new_value,
    )
    .await;
    Json(serde_json::json!({"ok": true})).into_response()
}
