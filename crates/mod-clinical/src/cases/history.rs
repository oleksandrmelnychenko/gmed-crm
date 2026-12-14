use super::*;

pub(super) async fn get_case_history<D: CasesDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(case_uuid): Path<Uuid>,
    Query(query): Query<CaseHistoryQuery>,
    deps: D,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[Role::PatientManager, Role::Ceo, Role::CeoAssistant]) {
        return e;
    }
    match can_access_case(&deps, &state, &auth, case_uuid, None).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    match load_case_history(&state.db, case_uuid, limit).await {
        Ok(items) => Json(items).into_response(),
        Err(e) => {
            tracing::error!(error = %e, case_id = %case_uuid, "get case history");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load case history",
            )
        }
    }
}

pub(super) async fn version_log(
    state: &AppState,
    case_id: Uuid,
    user_id: Uuid,
    section: &str,
    old_value: serde_json::Value,
    new_value: serde_json::Value,
) {
    let retention_years = load_case_retention_years(state, 30).await;
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, case_id = %case_id, "begin case version tx");
            return;
        }
    };
    if let Err(e) = sqlx::query(
        "INSERT INTO case_versions (case_id, changed_by, section, old_value, new_value)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(case_id)
    .bind(user_id)
    .bind(section)
    .bind(old_value)
    .bind(new_value)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, case_id = %case_id, section, "insert case version");
        return;
    }

    if let Err(e) = sqlx::query(
        "UPDATE cases
         SET version_count = version_count + 1,
             last_clinical_update_at = now(),
             retention_until = GREATEST(
                 COALESCE(retention_until, now()),
                 now() + ($2 * interval '1 year')
             )
         WHERE id = $1",
    )
    .bind(case_id)
    .bind(retention_years.max(1))
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, case_id = %case_id, section, "update case retention metadata");
        return;
    }

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, case_id = %case_id, section, "commit case version tx");
        return;
    }
    realtime::publish_case_event(
        state,
        Some(user_id),
        "case.updated",
        case_id,
        serde_json::json!({
            "section": section,
        }),
    )
    .await;
}

pub async fn load_case_retention_years(state: &AppState, default: i64) -> i64 {
    match sqlx::query(r#"SELECT value::TEXT AS value_text FROM system_settings WHERE key = $1"#)
        .bind("clinical_case_retention_years")
        .fetch_optional(&state.db)
        .await
    {
        Ok(Some(row)) => row
            .try_get::<String, _>("value_text")
            .ok()
            .and_then(|value| value.trim_matches('"').parse::<i64>().ok())
            .unwrap_or(default),
        _ => default,
    }
}

pub(super) async fn load_case_history(
    db: &sqlx::PgPool,
    case_id: Uuid,
    limit: i64,
) -> Result<Vec<serde_json::Value>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT cv.id, cv.section, cv.old_value, cv.new_value, cv.created_at,
                  cv.changed_by, u.name AS changed_by_name, u.role AS changed_by_role
           FROM case_versions cv
           JOIN users u ON u.id = cv.changed_by
           WHERE cv.case_id = $1
           ORDER BY cv.created_at DESC, cv.id DESC
           LIMIT $2"#,
    )
    .bind(case_id)
    .bind(limit)
    .fetch_all(db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| {
            serde_json::json!({
                "id": row.try_get::<i64, _>("id").unwrap_or_default(),
                "section": row.try_get::<String, _>("section").unwrap_or_default(),
                "old_value": row.try_get::<Option<serde_json::Value>, _>("old_value").unwrap_or_default(),
                "new_value": row.try_get::<Option<serde_json::Value>, _>("new_value").unwrap_or_default(),
                "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                "changed_by": row.try_get::<Uuid, _>("changed_by").unwrap_or_default(),
                "changed_by_name": row.try_get::<String, _>("changed_by_name").unwrap_or_default(),
                "changed_by_role": row.try_get::<String, _>("changed_by_role").unwrap_or_default(),
            })
        })
        .collect())
}

pub(super) async fn load_case_section_snapshot(
    db: &sqlx::PgPool,
    case_id: Uuid,
    section: &str,
) -> Result<Option<serde_json::Value>, sqlx::Error> {
    let query = match section {
        "overview" => Some(
            sqlx::query(
                r#"SELECT jsonb_build_object(
                        'hauptanfragegrund', hauptanfragegrund,
                        'zuweiser_doctor_id', zuweiser_doctor_id,
                        'zuweiser', zuweiser,
                        'notes', notes
                    ) AS value
                   FROM cases
                   WHERE id = $1"#,
            )
            .bind(case_id)
            .fetch_optional(db)
            .await?,
        ),
        "pain_records" => Some(
            sqlx::query(
                r#"SELECT COALESCE(
                        jsonb_agg(
                            jsonb_build_object(
                                'lokalisierung', lokalisierung,
                                'seit_wann', seit_wann,
                                'ursache', ursache,
                                'qualitaet', qualitaet,
                                'kontinuitaet', kontinuitaet,
                                'entwicklung', entwicklung,
                                'nrs_aktuell', nrs_aktuell,
                                'nrs_anfang', nrs_anfang,
                                'dauer_anfang', dauer_anfang,
                                'dauer_aktuell', dauer_aktuell,
                                'ausstrahlung', ausstrahlung,
                                'auftreten', auftreten
                            )
                            ORDER BY sort_order
                        ),
                        '[]'::jsonb
                    ) AS value
                   FROM pain_records
                   WHERE case_id = $1"#,
            )
            .bind(case_id)
            .fetch_optional(db)
            .await?,
        ),
        "symptome" => Some(
            sqlx::query(
                r#"SELECT COALESCE(
                        jsonb_agg(
                            jsonb_build_object(
                                'beschreibung', beschreibung,
                                'fachrichtung', fachrichtung
                            )
                            ORDER BY sort_order
                        ),
                        '[]'::jsonb
                    ) AS value
                   FROM symptome
                   WHERE case_id = $1"#,
            )
            .bind(case_id)
            .fetch_optional(db)
            .await?,
        ),
        "cardiology" => Some(
            sqlx::query(
                r#"SELECT jsonb_build_object(
                        'is_relevant', is_relevant,
                        'chest_pain', chest_pain,
                        'dyspnea', dyspnea,
                        'palpitations', palpitations,
                        'syncope', syncope,
                        'edema', edema,
                        'known_diagnosis', known_diagnosis,
                        'prior_cardiac_workup', prior_cardiac_workup,
                        'cardiovascular_risk_factors', cardiovascular_risk_factors,
                        'anticoagulation', anticoagulation,
                        'family_history', family_history,
                        'red_flags', red_flags,
                        'notes', notes
                    ) AS value
                   FROM case_cardiology_assessments
                   WHERE case_id = $1"#,
            )
            .bind(case_id)
            .fetch_optional(db)
            .await?,
        ),
        "gastroenterology" => Some(
            sqlx::query(
                r#"SELECT jsonb_build_object(
                        'is_relevant', is_relevant,
                        'abdominal_pain', abdominal_pain,
                        'reflux', reflux,
                        'nausea', nausea,
                        'diarrhea', diarrhea,
                        'constipation', constipation,
                        'gi_bleeding', gi_bleeding,
                        'prior_endoscopy', prior_endoscopy,
                        'bowel_habits', bowel_habits,
                        'liver_history', liver_history,
                        'food_intolerance', food_intolerance,
                        'red_flags', red_flags,
                        'notes', notes
                    ) AS value
                   FROM case_gastroenterology_assessments
                   WHERE case_id = $1"#,
            )
            .bind(case_id)
            .fetch_optional(db)
            .await?,
        ),
        "orthopedics" => Some(
            sqlx::query(
                r#"SELECT jsonb_build_object(
                        'is_relevant', is_relevant,
                        'joint_pain', joint_pain,
                        'back_pain', back_pain,
                        'mobility_limitation', mobility_limitation,
                        'trauma_history', trauma_history,
                        'prior_imaging', prior_imaging,
                        'assistive_devices', assistive_devices,
                        'physiotherapy_history', physiotherapy_history,
                        'pain_triggers', pain_triggers,
                        'red_flags', red_flags,
                        'notes', notes
                    ) AS value
                   FROM case_orthopedics_assessments
                   WHERE case_id = $1"#,
            )
            .bind(case_id)
            .fetch_optional(db)
            .await?,
        ),
        "neurology" => Some(
            sqlx::query(
                r#"SELECT jsonb_build_object(
                        'is_relevant', is_relevant,
                        'headache', headache,
                        'dizziness', dizziness,
                        'sensory_changes', sensory_changes,
                        'weakness', weakness,
                        'seizure_history', seizure_history,
                        'gait_balance_issues', gait_balance_issues,
                        'prior_neuro_imaging', prior_neuro_imaging,
                        'prior_neurology_workup', prior_neurology_workup,
                        'cognitive_changes', cognitive_changes,
                        'red_flags', red_flags,
                        'notes', notes
                    ) AS value
                   FROM case_neurology_assessments
                   WHERE case_id = $1"#,
            )
            .bind(case_id)
            .fetch_optional(db)
            .await?,
        ),
        "pulmonology" => Some(
            sqlx::query(
                r#"SELECT jsonb_build_object(
                        'is_relevant', is_relevant,
                        'chronic_cough', chronic_cough,
                        'dyspnea', dyspnea,
                        'wheezing', wheezing,
                        'chest_tightness', chest_tightness,
                        'hemoptysis', hemoptysis,
                        'smoking_history', smoking_history,
                        'prior_chest_imaging', prior_chest_imaging,
                        'inhaler_therapy', inhaler_therapy,
                        'sleep_apnea_history', sleep_apnea_history,
                        'red_flags', red_flags,
                        'notes', notes
                    ) AS value
                   FROM case_pulmonology_assessments
                   WHERE case_id = $1"#,
            )
            .bind(case_id)
            .fetch_optional(db)
            .await?,
        ),
        "urology" => Some(
            sqlx::query(
                r#"SELECT jsonb_build_object(
                        'is_relevant', is_relevant,
                        'dysuria', dysuria,
                        'hematuria', hematuria,
                        'flank_pain', flank_pain,
                        'urinary_frequency', urinary_frequency,
                        'urinary_retention', urinary_retention,
                        'incontinence', incontinence,
                        'prior_urology_workup', prior_urology_workup,
                        'catheter_history', catheter_history,
                        'stone_history', stone_history,
                        'red_flags', red_flags,
                        'notes', notes
                    ) AS value
                   FROM case_urology_assessments
                   WHERE case_id = $1"#,
            )
            .bind(case_id)
            .fetch_optional(db)
            .await?,
        ),
        _ => None,
    };

    Ok(query.flatten().and_then(|row| {
        row.try_get::<Option<serde_json::Value>, _>("value")
            .ok()
            .flatten()
    }))
}
