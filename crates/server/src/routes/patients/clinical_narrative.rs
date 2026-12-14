use super::*;

#[derive(Deserialize, serde::Serialize)]
pub(super) struct PatientNarrativeInput {
    #[serde(default)]
    pub(super) id: Option<String>,
    #[serde(default)]
    pub(super) case_id: Option<String>,
    #[serde(default)]
    pub(super) anamnese_aktuelle: Option<String>,
    #[serde(default)]
    pub(super) anamnese_vorgeschichte: Option<String>,
    #[serde(default)]
    pub(super) anamnese_vegetative: Option<String>,
    #[serde(default)]
    pub(super) anamnese_sozial: Option<String>,
    #[serde(default)]
    pub(super) anamnese_familie: Option<String>,
    #[serde(default)]
    pub(super) beurteilung: Option<String>,
    #[serde(default)]
    pub(super) red_flags: Option<String>,
    #[serde(default)]
    pub(super) specialization_ids: Vec<String>,
    #[serde(default)]
    pub(super) specializations: Vec<PatientNarrativeSpecializationInput>,
    #[serde(default)]
    pub(super) anamnese_at: Option<String>,
    #[serde(default)]
    pub(super) is_active: Option<bool>,
}

#[derive(Deserialize, serde::Serialize)]
pub(super) struct PatientNarrativeSpecializationInput {
    #[serde(default, alias = "id")]
    pub(super) specialization_id: Option<String>,
    #[serde(default)]
    pub(super) narrative_text: Option<String>,
    #[serde(default)]
    pub(super) assessment_text: Option<String>,
    #[serde(default)]
    pub(super) checklist: Option<Value>,
}

pub(super) const NARRATIVE_SPECIALIZATION_CHECKLIST_MAX_BYTES: usize = 64 * 1024;

pub(super) async fn save_patient_narrative(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Query(query): Query<PatientClinicalSaveQuery>,
    Json(body): Json<PatientNarrativeInput>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }
    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let target_id = match clinical_parse_uuid(body.id.clone()) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let is_update = target_id.is_some();
    let want_active = body.is_active.unwrap_or(true);
    let anamnese_at = match body
        .anamnese_at
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(value) => match parse_clinical_timestamp(value, "anamnese_at") {
            Ok(value) => value,
            Err(response) => return response,
        },
        None => chrono::Utc::now(),
    };
    let aktuelle = clinical_opt_text(body.anamnese_aktuelle.clone());
    let vorgeschichte = clinical_opt_text(body.anamnese_vorgeschichte.clone());
    let vegetative = clinical_opt_text(body.anamnese_vegetative.clone());
    let sozial = clinical_opt_text(body.anamnese_sozial.clone());
    let familie = clinical_opt_text(body.anamnese_familie.clone());
    let beurteilung = clinical_opt_text(body.beurteilung.clone());
    let red_flags = clinical_opt_text(body.red_flags.clone());

    let retention_years = load_patient_clinical_retention_years(&state, 30).await;
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "begin patient narrative tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    match guard_clinical_edit(
        &mut tx,
        &query,
        patient_uuid,
        auth.user_id,
        "narrative",
        &body,
    )
    .await
    {
        Ok(true) => {}
        Ok(false) => return Json(json!({ "ok": true, "idempotent_replay": true })).into_response(),
        Err(response) => return response,
    }

    if let Err(e) = sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(patient_uuid.to_string())
        .execute(&mut *tx)
        .await
    {
        tracing::error!(error = %e, patient_id = %patient_uuid, "lock patient narrative");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    let old_value = match load_patient_section_snapshot(
        &mut tx,
        patient_uuid,
        PatientClinicalSection::Narrative,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "snapshot patient narrative");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let narrative_case_id =
        match resolve_patient_case_attribution(&mut tx, patient_uuid, body.case_id).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };
    let specialization_payload = body.specializations;
    let raw_specialization_ids = if specialization_payload.is_empty() {
        body.specialization_ids
    } else {
        specialization_payload
            .iter()
            .filter_map(|item| item.specialization_id.clone())
            .collect()
    };
    let specialization_ids =
        match clinical_specialization_ids(&mut tx, &raw_specialization_ids).await {
            Ok(ids) => ids,
            Err(resp) => return resp,
        };
    if specialization_payload.iter().any(|item| {
        item.checklist.as_ref().is_some_and(|checklist| {
            !checklist.is_null()
                && (!checklist.is_object()
                    || checklist.to_string().len() > NARRATIVE_SPECIALIZATION_CHECKLIST_MAX_BYTES)
        })
    }) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Specialization checklist must be a JSON object of at most 64 KB",
        );
    }
    let specialization_text = specialization_payload
        .into_iter()
        .filter_map(|item| {
            let id = item
                .specialization_id
                .as_deref()
                .and_then(|value| Uuid::parse_str(value.trim()).ok())?;
            Some((
                id,
                (
                    clinical_opt_text(item.narrative_text),
                    clinical_opt_text(item.assessment_text),
                    item.checklist
                        .filter(Value::is_object)
                        .map(|checklist| checklist.to_string()),
                ),
            ))
        })
        .collect::<HashMap<_, _>>();

    if want_active
        && let Err(e) = sqlx::query(
            "UPDATE patient_clinical_narrative SET is_active = false WHERE patient_id = $1",
        )
        .bind(patient_uuid)
        .execute(&mut *tx)
        .await
    {
        tracing::error!(error = %e, patient_id = %patient_uuid, "deactivate patient narratives");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    let saved_id = match target_id {
        Some(id) => {
            let updated = match sqlx::query(
                r#"UPDATE patient_clinical_narrative SET
                       anamnese_aktuelle = $1,
                       anamnese_vorgeschichte = $2,
                       anamnese_vegetative = $3,
                       anamnese_sozial = $4,
                       beurteilung = $5,
                       red_flags = $6,
                       anamnese_at = $7,
                       is_active = $8,
                       case_id = COALESCE($9, case_id),
                       anamnese_familie = $12,
                       updated_at = now()
                   WHERE id = $10 AND patient_id = $11"#,
            )
            .bind(&aktuelle)
            .bind(&vorgeschichte)
            .bind(&vegetative)
            .bind(&sozial)
            .bind(&beurteilung)
            .bind(&red_flags)
            .bind(anamnese_at)
            .bind(want_active)
            .bind(narrative_case_id)
            .bind(id)
            .bind(patient_uuid)
            .bind(&familie)
            .execute(&mut *tx)
            .await
            {
                Ok(res) => res,
                Err(e) => {
                    tracing::error!(error = %e, patient_id = %patient_uuid, "update patient narrative");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            };
            if updated.rows_affected() == 0 {
                return err(StatusCode::NOT_FOUND, "Version not found");
            }
            id
        }
        None => {
            let new_id = Uuid::new_v4();
            if let Err(e) = sqlx::query(
                r#"INSERT INTO patient_clinical_narrative
                       (id, patient_id, case_id, anamnese_aktuelle, anamnese_vorgeschichte, anamnese_vegetative,
                        anamnese_sozial, beurteilung, red_flags, anamnese_at, is_active,
                        anamnese_familie)
                   VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)"#,
            )
            .bind(new_id)
            .bind(patient_uuid)
            .bind(narrative_case_id)
            .bind(&aktuelle)
            .bind(&vorgeschichte)
            .bind(&vegetative)
            .bind(&sozial)
            .bind(&beurteilung)
            .bind(&red_flags)
            .bind(anamnese_at)
            .bind(want_active)
            .bind(&familie)
            .execute(&mut *tx)
            .await
            {
                tracing::error!(error = %e, patient_id = %patient_uuid, "insert patient narrative");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
            new_id
        }
    };

    if let Err(e) =
        sqlx::query("DELETE FROM patient_narrative_specializations WHERE narrative_id = $1")
            .bind(saved_id)
            .execute(&mut *tx)
            .await
    {
        tracing::error!(error = %e, narrative_id = %saved_id, "clear narrative specializations");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let specialization_narratives = specialization_ids
        .iter()
        .map(|id| {
            specialization_text
                .get(id)
                .and_then(|values| values.0.clone())
        })
        .collect::<Vec<Option<String>>>();
    let specialization_assessments = specialization_ids
        .iter()
        .map(|id| {
            specialization_text
                .get(id)
                .and_then(|values| values.1.clone())
        })
        .collect::<Vec<Option<String>>>();
    let specialization_checklists = specialization_ids
        .iter()
        .map(|id| {
            specialization_text
                .get(id)
                .and_then(|values| values.2.clone())
        })
        .collect::<Vec<Option<String>>>();
    if !specialization_ids.is_empty()
        && let Err(e) = sqlx::query(
            r#"INSERT INTO patient_narrative_specializations
                   (narrative_id, specialization_id, narrative_text, assessment_text, checklist, sort_order)
               SELECT $1, specialization_id, narrative_text, assessment_text, checklist::jsonb,
                      ordinality::integer - 1
               FROM UNNEST($2::uuid[], $3::text[], $4::text[], $5::text[]) WITH ORDINALITY
                    AS selected(specialization_id, narrative_text, assessment_text, checklist, ordinality)"#,
        )
        .bind(saved_id)
        .bind(&specialization_ids)
        .bind(&specialization_narratives)
        .bind(&specialization_assessments)
        .bind(&specialization_checklists)
        .execute(&mut *tx)
        .await
    {
        tracing::error!(error = %e, narrative_id = %saved_id, "save narrative specializations");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    let saved_row = match sqlx::query(
        r#"SELECT n.id, n.case_id, n.anamnese_aktuelle, n.anamnese_vorgeschichte, n.anamnese_vegetative, n.anamnese_sozial, n.anamnese_familie,
                  n.beurteilung, n.red_flags, n.source_document_id, n.source_import_id,
                  MAX(COALESCE(d.original_filename, d.auto_name)) AS source_document_name,
                  n.anamnese_at, n.is_active, n.created_at, n.updated_at,
                  COALESCE(array_agg(ms.id ORDER BY pns.sort_order) FILTER (WHERE ms.id IS NOT NULL), ARRAY[]::uuid[]) AS specialization_ids,
                  COALESCE(jsonb_agg(jsonb_build_object(
                      'id', ms.id, 'code', ms.code, 'name_en', ms.name_en, 'name_de', ms.name_de,
                      'name_ru', ms.name_ru, 'is_active', ms.is_active, 'sort_order', ms.sort_order,
                      'narrative_text', pns.narrative_text, 'assessment_text', pns.assessment_text,
                      'checklist', pns.checklist
                  ) ORDER BY pns.sort_order) FILTER (WHERE ms.id IS NOT NULL), '[]'::jsonb) AS specializations
           FROM patient_clinical_narrative n
           LEFT JOIN documents d ON d.id = n.source_document_id
           LEFT JOIN patient_narrative_specializations pns ON pns.narrative_id = n.id
           LEFT JOIN medical_specializations ms ON ms.id = pns.specialization_id
           WHERE n.id = $1
           GROUP BY n.id"#,
    )
    .bind(saved_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "reload saved patient narrative");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let saved = narrative_version_json(&saved_row);

    let new_value = match load_patient_section_snapshot(
        &mut tx,
        patient_uuid,
        PatientClinicalSection::Narrative,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "resnapshot patient narrative");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = patient_version_log(
        &mut tx,
        patient_uuid,
        auth.user_id,
        PatientClinicalSection::Narrative,
        narrative_case_id,
        retention_years,
        old_value,
        new_value,
    )
    .await
    {
        tracing::error!(error = %e, patient_id = %patient_uuid, "log patient narrative version");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, patient_id = %patient_uuid, "commit patient narrative");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    state.audit_sender.try_send(audit::domain_event(
        "save_patient_narrative",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "narrative_id": saved_id,
            "anamnese_at": anamnese_at.to_rfc3339(),
            "is_active": want_active,
            "operation": if is_update { "update" } else { "create" },
        }),
    ));
    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.clinical_updated",
        patient_uuid,
        json!({ "section": "narrative" }),
    )
    .await;
    Json(saved).into_response()
}

pub(super) async fn list_patient_narrative_history(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = require_clinical_record_access(&auth) {
        return e;
    }
    match has_patient_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let rows = match sqlx::query(
        r#"SELECT n.id, n.case_id, n.anamnese_aktuelle, n.anamnese_vorgeschichte, n.anamnese_vegetative, n.anamnese_sozial, n.anamnese_familie,
                  n.beurteilung, n.red_flags, n.source_document_id, n.source_import_id,
                  MAX(COALESCE(d.original_filename, d.auto_name)) AS source_document_name,
                  n.anamnese_at, n.is_active, n.created_at, n.updated_at,
                  COALESCE(array_agg(ms.id ORDER BY pns.sort_order) FILTER (WHERE ms.id IS NOT NULL), ARRAY[]::uuid[]) AS specialization_ids,
                  COALESCE(jsonb_agg(jsonb_build_object(
                      'id', ms.id, 'code', ms.code, 'name_en', ms.name_en, 'name_de', ms.name_de,
                      'name_ru', ms.name_ru, 'is_active', ms.is_active, 'sort_order', ms.sort_order,
                      'narrative_text', pns.narrative_text, 'assessment_text', pns.assessment_text,
                      'checklist', pns.checklist
                  ) ORDER BY pns.sort_order) FILTER (WHERE ms.id IS NOT NULL), '[]'::jsonb) AS specializations
           FROM patient_clinical_narrative n
           LEFT JOIN documents d ON d.id = n.source_document_id
           LEFT JOIN patient_narrative_specializations pns ON pns.narrative_id = n.id
           LEFT JOIN medical_specializations ms ON ms.id = pns.specialization_id
           WHERE n.patient_id = $1
           GROUP BY n.id
           ORDER BY n.anamnese_at DESC, n.updated_at DESC"#,
    )
    .bind(patient_uuid)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "list patient narrative history");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let versions: Vec<serde_json::Value> = rows.iter().map(narrative_version_json).collect();
    Json(versions).into_response()
}

pub(super) async fn delete_patient_narrative(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_uuid, narrative_uuid)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }
    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let retention_years = load_patient_clinical_retention_years(&state, 30).await;
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "begin patient narrative delete tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    if let Err(e) = sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(patient_uuid.to_string())
        .execute(&mut *tx)
        .await
    {
        tracing::error!(error = %e, patient_id = %patient_uuid, "lock patient narrative delete");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    let old_value = match load_patient_section_snapshot(
        &mut tx,
        patient_uuid,
        PatientClinicalSection::Narrative,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "snapshot patient narrative before delete");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let deleted = match sqlx::query(
        "DELETE FROM patient_clinical_narrative WHERE id = $1 AND patient_id = $2 RETURNING id, anamnese_at",
    )
    .bind(narrative_uuid)
    .bind(patient_uuid)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, narrative_id = %narrative_uuid, "delete patient narrative");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let Some(deleted) = deleted else {
        return err(StatusCode::NOT_FOUND, "Version not found");
    };
    let deleted_anamnese_at = deleted
        .get::<chrono::DateTime<chrono::Utc>, _>("anamnese_at")
        .to_rfc3339();

    let active_row = match sqlx::query(
        r#"SELECT n.id, n.case_id, n.anamnese_aktuelle, n.anamnese_vorgeschichte, n.anamnese_vegetative, n.anamnese_sozial, n.anamnese_familie,
                  n.beurteilung, n.red_flags, n.source_document_id, n.source_import_id,
                  MAX(COALESCE(d.original_filename, d.auto_name)) AS source_document_name,
                  n.anamnese_at, n.is_active, n.created_at, n.updated_at,
                  COALESCE(array_agg(ms.id ORDER BY pns.sort_order) FILTER (WHERE ms.id IS NOT NULL), ARRAY[]::uuid[]) AS specialization_ids,
                  COALESCE(jsonb_agg(jsonb_build_object(
                      'id', ms.id, 'code', ms.code, 'name_en', ms.name_en, 'name_de', ms.name_de,
                      'name_ru', ms.name_ru, 'is_active', ms.is_active, 'sort_order', ms.sort_order,
                      'narrative_text', pns.narrative_text, 'assessment_text', pns.assessment_text,
                      'checklist', pns.checklist
                  ) ORDER BY pns.sort_order) FILTER (WHERE ms.id IS NOT NULL), '[]'::jsonb) AS specializations
           FROM patient_clinical_narrative n
           LEFT JOIN documents d ON d.id = n.source_document_id
           LEFT JOIN patient_narrative_specializations pns ON pns.narrative_id = n.id
           LEFT JOIN medical_specializations ms ON ms.id = pns.specialization_id
           WHERE n.patient_id = $1 AND n.is_active = true
           GROUP BY n.id
           ORDER BY n.updated_at DESC
           LIMIT 1"#,
    )
    .bind(patient_uuid)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "reload active patient narrative after delete");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let active_row = if active_row.is_some() {
        active_row
    } else {
        match sqlx::query(
            r#"UPDATE patient_clinical_narrative
               SET is_active = true
               WHERE id = (
                   SELECT id
                   FROM patient_clinical_narrative
                   WHERE patient_id = $1
                   ORDER BY anamnese_at DESC, updated_at DESC, created_at DESC
                   LIMIT 1
               )
               RETURNING id, case_id, anamnese_aktuelle, anamnese_vorgeschichte, anamnese_vegetative, anamnese_sozial, anamnese_familie,
                         beurteilung, red_flags, source_document_id, source_import_id,
                         anamnese_at, is_active, created_at, updated_at,
                         COALESCE((SELECT array_agg(ms.id ORDER BY pns.sort_order)
                                   FROM patient_narrative_specializations pns
                                   JOIN medical_specializations ms ON ms.id = pns.specialization_id
                                   WHERE pns.narrative_id = patient_clinical_narrative.id), ARRAY[]::uuid[]) AS specialization_ids,
                         COALESCE((SELECT jsonb_agg(jsonb_build_object(
                                      'id', ms.id, 'code', ms.code, 'name_en', ms.name_en,
                                      'name_de', ms.name_de, 'name_ru', ms.name_ru,
                                      'is_active', ms.is_active, 'sort_order', ms.sort_order,
                                      'narrative_text', pns.narrative_text,
                                      'assessment_text', pns.assessment_text,
                                      'checklist', pns.checklist
                                  ) ORDER BY pns.sort_order)
                                   FROM patient_narrative_specializations pns
                                   JOIN medical_specializations ms ON ms.id = pns.specialization_id
                                   WHERE pns.narrative_id = patient_clinical_narrative.id), '[]'::jsonb) AS specializations"#,
        )
        .bind(patient_uuid)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(row) => row,
            Err(e) => {
                tracing::error!(error = %e, patient_id = %patient_uuid, "activate fallback patient narrative after delete");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    };

    let active = active_row.as_ref().map(narrative_version_json);

    let new_value = match load_patient_section_snapshot(
        &mut tx,
        patient_uuid,
        PatientClinicalSection::Narrative,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "resnapshot patient narrative after delete");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = patient_version_log(
        &mut tx,
        patient_uuid,
        auth.user_id,
        PatientClinicalSection::Narrative,
        None,
        retention_years,
        old_value,
        new_value,
    )
    .await
    {
        tracing::error!(error = %e, patient_id = %patient_uuid, "log patient narrative delete version");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, patient_id = %patient_uuid, "commit patient narrative delete");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    state.audit_sender.try_send(audit::domain_event(
        "delete_patient_narrative",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "narrative_id": narrative_uuid,
            "anamnese_at": deleted_anamnese_at,
        }),
    ));
    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.clinical_updated",
        patient_uuid,
        json!({ "section": "narrative" }),
    )
    .await;
    Json(active).into_response()
}

#[derive(Deserialize)]
pub(super) struct PatientVerlaufSave {
    pub(super) items: Vec<PatientVerlaufItem>,
}

#[derive(Deserialize)]
pub(super) struct PatientVerlaufItem {
    #[serde(default)]
    pub(super) id: Option<String>,
    #[serde(default)]
    pub(super) case_id: Option<String>,
    #[serde(default)]
    pub(super) provider_id: Option<String>,
    #[serde(default)]
    pub(super) doctor_id: Option<String>,
    #[serde(default)]
    pub(super) occurred_on: Option<String>,
    #[serde(default)]
    pub(super) note: Option<String>,
}

pub(super) async fn save_patient_verlauf(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Json(body): Json<PatientVerlaufSave>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }
    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let retention_years = load_patient_clinical_retention_years(&state, 30).await;
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "begin patient verlauf tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let old_value =
        match load_patient_section_snapshot(&mut tx, patient_uuid, PatientClinicalSection::Verlauf)
            .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, patient_id = %patient_uuid, "snapshot patient verlauf");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
    let existing_provenance = match sqlx::query(
        "SELECT id, source_document_id, source_import_id, source_candidate_id, source_page
         FROM patient_clinical_verlauf WHERE patient_id = $1",
    )
    .bind(patient_uuid)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows
            .into_iter()
            .map(|row| {
                (
                    row.get::<Uuid, _>("id"),
                    (
                        row.get::<Option<Uuid>, _>("source_document_id"),
                        row.get::<Option<Uuid>, _>("source_import_id"),
                        row.get::<Option<String>, _>("source_candidate_id"),
                        row.get::<Option<i32>, _>("source_page"),
                    ),
                )
            })
            .collect::<HashMap<_, _>>(),
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "load patient verlauf provenance");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = sqlx::query("DELETE FROM patient_clinical_verlauf WHERE patient_id = $1")
        .bind(patient_uuid)
        .execute(&mut *tx)
        .await
    {
        tracing::error!(error = %e, patient_id = %patient_uuid, "delete patient verlauf");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    let mut used_cases: std::collections::HashSet<Uuid> = std::collections::HashSet::new();
    let mut saved = 0i32;
    for item in body.items {
        let row_id = item
            .id
            .as_deref()
            .and_then(|value| Uuid::parse_str(value.trim()).ok())
            .filter(|value| existing_provenance.contains_key(value));
        let Some(note) = clinical_opt_text(item.note) else {
            continue;
        };
        let item_case_id =
            match resolve_patient_case_attribution(&mut tx, patient_uuid, item.case_id.clone())
                .await
            {
                Ok(value) => value,
                Err(resp) => return resp,
            };
        if let Some(case_id) = item_case_id {
            used_cases.insert(case_id);
        }
        let occurred_on = match clinical_parse_date(item.occurred_on, "occurred_on") {
            Ok(value) => value,
            Err(resp) => return resp,
        };
        let (provider_id, doctor_id) =
            match clinical_resolve_attribution(&state, item.provider_id, item.doctor_id).await {
                Ok(pair) => pair,
                Err(resp) => return resp,
            };

        let saved_id = row_id.unwrap_or_else(Uuid::new_v4);
        let (source_document_id, source_import_id, source_candidate_id, source_page) = row_id
            .and_then(|id| existing_provenance.get(&id).cloned())
            .unwrap_or((None, None, None, None));
        if let Err(e) = sqlx::query(
            r#"INSERT INTO patient_clinical_verlauf
                   (id, patient_id, case_id, provider_id, doctor_id, occurred_on, note, sort_order,
                    source_document_id, source_import_id, source_candidate_id, source_page)
               VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)"#,
        )
        .bind(saved_id)
        .bind(patient_uuid)
        .bind(item_case_id)
        .bind(provider_id)
        .bind(doctor_id)
        .bind(occurred_on)
        .bind(&note)
        .bind(saved)
        .bind(source_document_id)
        .bind(source_import_id)
        .bind(source_candidate_id)
        .bind(source_page)
        .execute(&mut *tx)
        .await
        {
            tracing::error!(error = %e, patient_id = %patient_uuid, "insert patient verlauf");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        saved += 1;
    }

    let new_value = match load_patient_section_snapshot(
        &mut tx,
        patient_uuid,
        PatientClinicalSection::Verlauf,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "resnapshot patient verlauf");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = patient_version_log(
        &mut tx,
        patient_uuid,
        auth.user_id,
        PatientClinicalSection::Verlauf,
        version_log_case_id(&used_cases),
        retention_years,
        old_value,
        new_value,
    )
    .await
    {
        tracing::error!(error = %e, patient_id = %patient_uuid, "log patient verlauf version");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, patient_id = %patient_uuid, "commit patient verlauf");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    state.audit_sender.try_send(audit::domain_event(
        "save_patient_verlauf",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({}),
    ));
    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.clinical_updated",
        patient_uuid,
        json!({ "section": "verlauf" }),
    )
    .await;
    Json(json!({ "ok": true, "count": saved })).into_response()
}
