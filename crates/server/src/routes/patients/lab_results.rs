use super::*;

pub(super) async fn list_patient_lab_results(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> impl IntoResponse {
    require_clinical_record_access(&auth)?;
    if !has_patient_access(&state, &auth, patient_uuid).await? {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }
    if !load_clinical_field_visibility(&state, &auth).await?.vitals {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }

    let rows = sqlx::query(
        r#"SELECT lr.id, lr.measured_at, lr.measured_at_precision,
                  lr.panel, lr.laboratory_name, lr.analyte_name, lr.result_text,
                  lr.numeric_result, lr.comparator, lr.unit, lr.reference_text,
                  lr.reference_low, lr.reference_high, lr.interpretation_note,
                  lr.abnormal_flag, lr.source_country,
                  lr.source_document_id, lr.source_import_id, lr.source_candidate_id,
                  lr.source_page, lr.recorded_by, lr.created_at,
                  lr.corrected_at, lr.corrected_by, lr.correction_note,
                  u.name AS recorded_by_name, cu.name AS corrected_by_name,
                  COALESCE(d.original_filename, d.auto_name) AS source_document_name
           FROM patient_lab_results lr
           LEFT JOIN users u ON u.id = lr.recorded_by
           LEFT JOIN users cu ON cu.id = lr.corrected_by
           LEFT JOIN documents d ON d.id = lr.source_document_id
           WHERE lr.patient_id = $1 AND lr.deleted_at IS NULL
           ORDER BY lr.measured_at DESC, lr.panel NULLS LAST, lr.created_at, lr.analyte_name"#,
    )
    .bind(patient_uuid)
    .fetch_all(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, patient_id = %patient_uuid, "Failed to load patient lab results");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient lab results",
        )
    })?;

    let items = rows.iter().map(patient_lab_result_json).collect::<Vec<_>>();
    let count = items.len();
    let categories = lab_category_decisions(&state.db).await.map_err(|error| {
        tracing::error!(error = %error, "Failed to load laboratory categories");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient lab results",
        )
    })?;
    Ok(Json(
        json!({ "items": items, "count": count, "categories": categories }),
    ))
}

pub(super) fn patient_lab_result_json(row: &PgRow) -> Value {
    json!({
        "id": row.get::<Uuid, _>("id"),
        "measured_at": row.get::<chrono::DateTime<chrono::Utc>, _>("measured_at").to_rfc3339(),
        "measured_at_precision": row.get::<String, _>("measured_at_precision"),
        "panel": row.get::<Option<String>, _>("panel"),
        "laboratory_name": row.get::<Option<String>, _>("laboratory_name"),
        "analyte_name": row.get::<String, _>("analyte_name"),
        "result_text": row.get::<String, _>("result_text"),
        "numeric_result": row.get::<Option<f64>, _>("numeric_result"),
        "comparator": row.get::<Option<String>, _>("comparator"),
        "unit": row.get::<Option<String>, _>("unit"),
        "reference_text": row.get::<Option<String>, _>("reference_text"),
        "reference_low": row.get::<Option<f64>, _>("reference_low"),
        "reference_high": row.get::<Option<f64>, _>("reference_high"),
        "interpretation_note": row.get::<Option<String>, _>("interpretation_note"),
        "abnormal_flag": row.get::<String, _>("abnormal_flag"),
        "source_country": row.get::<Option<String>, _>("source_country"),
        "source_document_id": row.get::<Option<Uuid>, _>("source_document_id"),
        "source_document_name": row.get::<Option<String>, _>("source_document_name"),
        "source_import_id": row.get::<Option<Uuid>, _>("source_import_id"),
        "source_candidate_id": row.get::<Option<String>, _>("source_candidate_id"),
        "source_page": row.get::<Option<i32>, _>("source_page"),
        "recorded_by": row.get::<Option<Uuid>, _>("recorded_by"),
        "recorded_by_name": row.get::<Option<String>, _>("recorded_by_name"),
        "corrected_at": row
            .get::<Option<chrono::DateTime<chrono::Utc>>, _>("corrected_at")
            .map(|value| value.to_rfc3339()),
        "corrected_by": row.get::<Option<Uuid>, _>("corrected_by"),
        "corrected_by_name": row.get::<Option<String>, _>("corrected_by_name"),
        "correction_note": row.get::<Option<String>, _>("correction_note"),
        "created_at": row.get::<chrono::DateTime<chrono::Utc>, _>("created_at").to_rfc3339(),
    })
}

pub(super) async fn update_patient_lab_result(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Extension(audit_context): Extension<audit::AuditContext>,
    Path((patient_uuid, lab_result_id)): Path<(Uuid, Uuid)>,
    Json(raw_body): Json<Value>,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return response;
    }
    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let (lab, correction_note) = match normalize_patient_lab_result_correction_payload(&raw_body) {
        Ok(normalized) => normalized,
        Err(response) => return response,
    };

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_uuid, lab_result_id = %lab_result_id, "Failed to begin lab correction transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update lab result",
            );
        }
    };
    let previous = match sqlx::query(
        r#"SELECT measured_at, measured_at_precision, panel, laboratory_name, analyte_name, result_text,
                  numeric_result, comparator, unit, reference_text, reference_low,
                  reference_high, interpretation_note, abnormal_flag, source_country, source_document_id,
                  source_import_id, source_candidate_id, source_page,
                  corrected_at, corrected_by, correction_note
           FROM patient_lab_results
           WHERE id = $1 AND patient_id = $2 AND deleted_at IS NULL
           FOR UPDATE"#,
    )
    .bind(lab_result_id)
    .bind(patient_uuid)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Lab result not found"),
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_uuid, lab_result_id = %lab_result_id, "Failed to lock lab result for correction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update lab result",
            );
        }
    };

    let old_value = json!({
        "measured_at": previous.get::<chrono::DateTime<chrono::Utc>, _>("measured_at").to_rfc3339(),
        "measured_at_precision": previous.get::<String, _>("measured_at_precision"),
        "panel": previous.get::<Option<String>, _>("panel"),
        "laboratory_name": previous.get::<Option<String>, _>("laboratory_name"),
        "analyte_name": previous.get::<String, _>("analyte_name"),
        "result_text": previous.get::<String, _>("result_text"),
        "numeric_result": previous.get::<Option<f64>, _>("numeric_result"),
        "comparator": previous.get::<Option<String>, _>("comparator"),
        "unit": previous.get::<Option<String>, _>("unit"),
        "reference_text": previous.get::<Option<String>, _>("reference_text"),
        "reference_low": previous.get::<Option<f64>, _>("reference_low"),
        "reference_high": previous.get::<Option<f64>, _>("reference_high"),
        "interpretation_note": previous.get::<Option<String>, _>("interpretation_note"),
        "abnormal_flag": previous.get::<String, _>("abnormal_flag"),
        "correction_note": previous.get::<Option<String>, _>("correction_note"),
        "corrected_at": previous
            .get::<Option<chrono::DateTime<chrono::Utc>>, _>("corrected_at")
            .map(|value| value.to_rfc3339()),
        "corrected_by": previous.get::<Option<Uuid>, _>("corrected_by"),
    });
    let provenance = json!({
        "source_country": previous.get::<Option<String>, _>("source_country"),
        "source_document_id": previous.get::<Option<Uuid>, _>("source_document_id"),
        "source_import_id": previous.get::<Option<Uuid>, _>("source_import_id"),
        "source_candidate_id": previous.get::<Option<String>, _>("source_candidate_id"),
        "source_page": previous.get::<Option<i32>, _>("source_page"),
    });
    let source_import_id = previous.get::<Option<Uuid>, _>("source_import_id");
    if let Some(source_import_id) = source_import_id {
        let import_status = match sqlx::query_scalar::<_, String>(
            r#"SELECT status
               FROM clinical_document_imports
               WHERE id = $1 AND patient_id = $2
               FOR SHARE"#,
        )
        .bind(source_import_id)
        .bind(patient_uuid)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(status) => status,
            Err(error) => {
                tracing::error!(error = %error, patient_id = %patient_uuid, lab_result_id = %lab_result_id, import_id = %source_import_id, "Failed to validate lab correction import state");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update lab result",
                );
            }
        };
        if !matches!(import_status.as_deref(), Some("applied" | "abandoned")) {
            return err(
                StatusCode::CONFLICT,
                "Imported lab result can only be corrected after the clinical import is applied",
            );
        }
    }
    if source_import_id.is_some()
        && lab.measured_at_precision == "datetime"
        && raw_body
            .get("measured_at")
            .and_then(Value::as_str)
            .is_none_or(|value| chrono::DateTime::parse_from_rfc3339(value.trim()).is_err())
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Imported lab measured_at must be a date or include an explicit timezone offset",
        );
    }

    if let Err(error) = sqlx::query(
        r#"UPDATE patient_lab_results
           SET measured_at = $3,
               measured_at_precision = $4,
               panel = $5,
               laboratory_name = $6,
               analyte_name = $7,
               result_text = $8,
               numeric_result = $9,
               comparator = $10,
               unit = $11,
               reference_text = $12,
               reference_low = $13,
               reference_high = $14,
               interpretation_note = $15,
               abnormal_flag = $16,
               corrected_at = now(),
               corrected_by = $17,
               correction_note = $18,
               updated_at = now()
           WHERE id = $1 AND patient_id = $2"#,
    )
    .bind(lab_result_id)
    .bind(patient_uuid)
    .bind(lab.measured_at)
    .bind(lab.measured_at_precision)
    .bind(&lab.panel)
    .bind(&lab.laboratory_name)
    .bind(&lab.analyte_name)
    .bind(&lab.result_text)
    .bind(lab.numeric_result)
    .bind(&lab.comparator)
    .bind(&lab.unit)
    .bind(&lab.reference_text)
    .bind(lab.reference_low)
    .bind(lab.reference_high)
    .bind(&lab.interpretation_note)
    .bind(&lab.abnormal_flag)
    .bind(auth.user_id)
    .bind(&correction_note)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, patient_id = %patient_uuid, lab_result_id = %lab_result_id, "Failed to update patient lab result");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update lab result",
        );
    }

    let updated = match sqlx::query(
        r#"SELECT lr.id, lr.measured_at, lr.measured_at_precision,
                  lr.panel, lr.laboratory_name, lr.analyte_name, lr.result_text,
                  lr.numeric_result, lr.comparator, lr.unit, lr.reference_text,
                  lr.reference_low, lr.reference_high, lr.interpretation_note,
                  lr.abnormal_flag, lr.source_country,
                  lr.source_document_id, lr.source_import_id, lr.source_candidate_id,
                  lr.source_page, lr.recorded_by, lr.created_at,
                  lr.corrected_at, lr.corrected_by, lr.correction_note,
                  u.name AS recorded_by_name, cu.name AS corrected_by_name,
                  COALESCE(d.original_filename, d.auto_name) AS source_document_name
           FROM patient_lab_results lr
           LEFT JOIN users u ON u.id = lr.recorded_by
           LEFT JOIN users cu ON cu.id = lr.corrected_by
           LEFT JOIN documents d ON d.id = lr.source_document_id
           WHERE lr.id = $1 AND lr.patient_id = $2"#,
    )
    .bind(lab_result_id)
    .bind(patient_uuid)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_uuid, lab_result_id = %lab_result_id, "Failed to reload corrected lab result");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update lab result",
            );
        }
    };
    let item = patient_lab_result_json(&updated);
    let new_value = json!({
        "measured_at": item["measured_at"],
        "measured_at_precision": item["measured_at_precision"],
        "panel": item["panel"],
        "laboratory_name": item["laboratory_name"],
        "analyte_name": item["analyte_name"],
        "result_text": item["result_text"],
        "numeric_result": item["numeric_result"],
        "comparator": item["comparator"],
        "unit": item["unit"],
        "reference_text": item["reference_text"],
        "reference_low": item["reference_low"],
        "reference_high": item["reference_high"],
        "interpretation_note": item["interpretation_note"],
        "abnormal_flag": item["abnormal_flag"],
        "correction_note": item["correction_note"],
        "corrected_at": item["corrected_at"],
        "corrected_by": item["corrected_by"],
    });
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, patient_id = %patient_uuid, lab_result_id = %lab_result_id, "Failed to commit lab result correction");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update lab result",
        );
    }

    audit_context.set_entity("patient_lab_result", lab_result_id);
    audit_context.set_action("correct_patient_lab_result");
    audit_context.set_old_value(old_value);
    audit_context.set_new_value(new_value);
    audit_context.set_context(json!({
        "patient_id": patient_uuid,
        "reason": correction_note,
        "provenance": provenance,
    }));

    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.clinical_updated",
        patient_uuid,
        json!({ "section": "lab_results", "action": "correct", "lab_result_id": lab_result_id }),
    )
    .await;

    Json(json!({ "ok": true, "item": item })).into_response()
}

pub(super) async fn delete_patient_lab_result(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Extension(audit_context): Extension<audit::AuditContext>,
    Path((patient_uuid, lab_result_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<DeletePatientLabResultRequest>,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return response;
    }
    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let deletion_note = body.deletion_note.trim();
    if deletion_note.is_empty() || deletion_note.chars().count() > 500 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "deletion_note is required and must not exceed 500 characters",
        );
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_uuid, lab_result_id = %lab_result_id, "Failed to begin lab deletion transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete lab result",
            );
        }
    };
    let previous = match sqlx::query(
        r#"SELECT measured_at, measured_at_precision, panel, laboratory_name, analyte_name, result_text,
                  numeric_result, comparator, unit, reference_text, reference_low,
                  reference_high, interpretation_note, abnormal_flag, source_country, source_document_id,
                  source_import_id, source_candidate_id, source_page,
                  corrected_at, corrected_by, correction_note
           FROM patient_lab_results
           WHERE id = $1 AND patient_id = $2 AND deleted_at IS NULL
           FOR UPDATE"#,
    )
    .bind(lab_result_id)
    .bind(patient_uuid)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Lab result not found"),
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_uuid, lab_result_id = %lab_result_id, "Failed to lock lab result for deletion");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete lab result",
            );
        }
    };

    let source_import_id = previous.get::<Option<Uuid>, _>("source_import_id");
    if let Some(source_import_id) = source_import_id {
        let import_status = match sqlx::query_scalar::<_, String>(
            r#"SELECT status
               FROM clinical_document_imports
               WHERE id = $1 AND patient_id = $2
               FOR SHARE"#,
        )
        .bind(source_import_id)
        .bind(patient_uuid)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(status) => status,
            Err(error) => {
                tracing::error!(error = %error, patient_id = %patient_uuid, lab_result_id = %lab_result_id, import_id = %source_import_id, "Failed to validate lab deletion import state");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to delete lab result",
                );
            }
        };
        if !matches!(import_status.as_deref(), Some("applied" | "abandoned")) {
            return err(
                StatusCode::CONFLICT,
                "Imported lab result can only be deleted after the clinical import is applied",
            );
        }
    }

    let old_value = json!({
        "measured_at": previous.get::<chrono::DateTime<chrono::Utc>, _>("measured_at").to_rfc3339(),
        "measured_at_precision": previous.get::<String, _>("measured_at_precision"),
        "panel": previous.get::<Option<String>, _>("panel"),
        "laboratory_name": previous.get::<Option<String>, _>("laboratory_name"),
        "analyte_name": previous.get::<String, _>("analyte_name"),
        "result_text": previous.get::<String, _>("result_text"),
        "numeric_result": previous.get::<Option<f64>, _>("numeric_result"),
        "comparator": previous.get::<Option<String>, _>("comparator"),
        "unit": previous.get::<Option<String>, _>("unit"),
        "reference_text": previous.get::<Option<String>, _>("reference_text"),
        "reference_low": previous.get::<Option<f64>, _>("reference_low"),
        "reference_high": previous.get::<Option<f64>, _>("reference_high"),
        "interpretation_note": previous.get::<Option<String>, _>("interpretation_note"),
        "abnormal_flag": previous.get::<String, _>("abnormal_flag"),
        "corrected_at": previous
            .get::<Option<chrono::DateTime<chrono::Utc>>, _>("corrected_at")
            .map(|value| value.to_rfc3339()),
        "corrected_by": previous.get::<Option<Uuid>, _>("corrected_by"),
        "correction_note": previous.get::<Option<String>, _>("correction_note"),
    });
    let provenance = json!({
        "source_country": previous.get::<Option<String>, _>("source_country"),
        "source_document_id": previous.get::<Option<Uuid>, _>("source_document_id"),
        "source_import_id": source_import_id,
        "source_candidate_id": previous.get::<Option<String>, _>("source_candidate_id"),
        "source_page": previous.get::<Option<i32>, _>("source_page"),
    });
    let deleted_at = match sqlx::query_scalar::<_, chrono::DateTime<chrono::Utc>>(
        r#"UPDATE patient_lab_results
           SET deleted_at = now(), deleted_by = $3, deletion_note = $4, updated_at = now()
           WHERE id = $1 AND patient_id = $2 AND deleted_at IS NULL
           RETURNING deleted_at"#,
    )
    .bind(lab_result_id)
    .bind(patient_uuid)
    .bind(auth.user_id)
    .bind(deletion_note)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(deleted_at) => deleted_at,
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_uuid, lab_result_id = %lab_result_id, "Failed to soft-delete lab result");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete lab result",
            );
        }
    };
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, patient_id = %patient_uuid, lab_result_id = %lab_result_id, "Failed to commit lab deletion");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to delete lab result",
        );
    }

    audit_context.set_entity("patient_lab_result", lab_result_id);
    audit_context.set_action("delete_patient_lab_result");
    audit_context.set_old_value(old_value);
    audit_context.set_new_value(json!({
        "deleted_at": deleted_at.to_rfc3339(),
        "deleted_by": auth.user_id,
        "deletion_note": deletion_note,
    }));
    audit_context.set_context(json!({
        "patient_id": patient_uuid,
        "reason": deletion_note,
        "provenance": provenance,
    }));

    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.clinical_updated",
        patient_uuid,
        json!({ "section": "lab_results", "action": "delete", "lab_result_id": lab_result_id }),
    )
    .await;

    Json(json!({ "ok": true, "id": lab_result_id })).into_response()
}

#[derive(Debug, Deserialize)]
pub(super) struct MergePatientLabResultsRequest {
    pub(super) analyte_names: Vec<String>,
    pub(super) target_name: String,
}

pub(super) async fn merge_patient_lab_results(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Extension(audit_context): Extension<audit::AuditContext>,
    Path(patient_uuid): Path<Uuid>,
    Json(body): Json<MergePatientLabResultsRequest>,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return response;
    }
    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let target_name = body.target_name.trim().to_string();
    if target_name.is_empty() || target_name.len() > 160 {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid target_name");
    }
    let mut names: Vec<String> = body
        .analyte_names
        .iter()
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty() && name.len() <= 160)
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup_by_key(|name| name.to_lowercase());
    if names.len() < 2 || names.len() > 50 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Choose between 2 and 50 lab tests to merge",
        );
    }
    let target_key = target_name.to_lowercase();
    if !names.iter().any(|name| name.to_lowercase() == target_key) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "target_name must be one of the merged lab tests",
        );
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_uuid, "Failed to begin lab merge transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to merge lab results",
            );
        }
    };
    let rows = match sqlx::query(
        r#"SELECT id, analyte_name, source_import_id, corrected_at, corrected_by, correction_note
           FROM patient_lab_results
           WHERE patient_id = $1
             AND deleted_at IS NULL
             AND lower(btrim(analyte_name)) = ANY(
                 SELECT lower(btrim(name)) FROM unnest($2::text[]) AS name
             )
           ORDER BY measured_at, id
           FOR UPDATE"#,
    )
    .bind(patient_uuid)
    .bind(&names)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_uuid, "Failed to lock lab results for merge");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to merge lab results",
            );
        }
    };
    if rows.is_empty() {
        return err(StatusCode::NOT_FOUND, "Lab results not found");
    }
    let changed: Vec<&PgRow> = rows
        .iter()
        .filter(|row| row.get::<String, _>("analyte_name") != target_name)
        .collect();
    let mut import_ids: Vec<Uuid> = changed
        .iter()
        .filter_map(|row| row.get::<Option<Uuid>, _>("source_import_id"))
        .collect();
    import_ids.sort();
    import_ids.dedup();
    if !import_ids.is_empty() {
        let open_imports = match sqlx::query_scalar::<_, i64>(
            r#"SELECT count(*)
               FROM clinical_document_imports
               WHERE patient_id = $1
                 AND id = ANY($2)
                 AND status NOT IN ('applied', 'abandoned')"#,
        )
        .bind(patient_uuid)
        .bind(&import_ids)
        .fetch_one(&mut *tx)
        .await
        {
            Ok(count) => count,
            Err(error) => {
                tracing::error!(error = %error, patient_id = %patient_uuid, "Failed to validate lab merge import state");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to merge lab results",
                );
            }
        };
        if open_imports > 0 {
            return err(
                StatusCode::CONFLICT,
                "Imported lab result can only be corrected after the clinical import is applied",
            );
        }
    }

    let updates: Vec<(Uuid, String, String)> = changed
        .iter()
        .map(|row| {
            let lab_result_id = row.get::<Uuid, _>("id");
            let previous_name = row.get::<String, _>("analyte_name");
            let note = format!("{} → {}", previous_name.trim(), target_name);
            (lab_result_id, previous_name, note)
        })
        .collect();

    if !updates.is_empty() {
        let ids: Vec<Uuid> = updates.iter().map(|(id, _, _)| *id).collect();
        let notes: Vec<String> = updates.iter().map(|(_, _, note)| note.clone()).collect();
        if let Err(error) = sqlx::query(
            r#"UPDATE patient_lab_results AS lr
               SET analyte_name = $3,
                   corrected_at = now(),
                   corrected_by = $4,
                   correction_note = u.note,
                   updated_at = now()
               FROM UNNEST($2::uuid[], $5::text[]) AS u(id, note)
               WHERE lr.id = u.id AND lr.patient_id = $1"#,
        )
        .bind(patient_uuid)
        .bind(&ids)
        .bind(&target_name)
        .bind(auth.user_id)
        .bind(&notes)
        .execute(&mut *tx)
        .await
        {
            tracing::error!(error = %error, patient_id = %patient_uuid, "Failed to rename lab results for merge");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to merge lab results",
            );
        }
    }

    for (row, (lab_result_id, previous_name, note)) in changed.iter().zip(updates) {
        let mut event = audit::domain_diff_event(
            "merge_patient_lab_result",
            Some(auth.user_id),
            "patient_lab_result",
            Some(lab_result_id),
            json!({
                "analyte_name": previous_name,
                "correction_note": row.get::<Option<String>, _>("correction_note"),
                "corrected_at": row
                    .get::<Option<chrono::DateTime<chrono::Utc>>, _>("corrected_at")
                    .map(|value| value.to_rfc3339()),
                "corrected_by": row.get::<Option<Uuid>, _>("corrected_by"),
            }),
            json!({
                "analyte_name": target_name,
                "correction_note": note,
                "corrected_by": auth.user_id,
            }),
        );
        event.context = json!({ "patient_id": patient_uuid, "merged_names": names });
        if let Err(error) = audit::write_in_transaction(&mut tx, &event).await {
            tracing::error!(error = %error, patient_id = %patient_uuid, lab_result_id = %lab_result_id, "Failed to audit lab merge");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to merge lab results",
            );
        }
    }

    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, patient_id = %patient_uuid, "Failed to commit lab merge");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to merge lab results",
        );
    }

    audit_context.set_entity("patient", patient_uuid);
    audit_context.set_action("merge_patient_lab_results");
    audit_context.set_context(json!({
        "patient_id": patient_uuid,
        "merged_names": names,
        "target_name": target_name,
        "renamed": changed.len(),
    }));

    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.clinical_updated",
        patient_uuid,
        json!({ "section": "lab_results", "action": "merge" }),
    )
    .await;

    Json(json!({ "ok": true, "renamed": changed.len(), "target_name": target_name }))
        .into_response()
}

pub(super) async fn create_patient_lab_result(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Json(raw_body): Json<Value>,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return response;
    }
    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let lab = match normalize_patient_lab_result_payload(&raw_body) {
        Ok(lab) => lab,
        Err(response) => return response,
    };

    let source_document_id = if let Some(import_id) = lab.source_import_id {
        match sqlx::query(
            r#"SELECT document_id, prepared_source_country, reviewed_draft,
                      prepared_candidate_payloads, prepared_identity_gate_version
               FROM clinical_document_imports
               WHERE id = $1 AND patient_id = $2 AND status = 'applying'
                 AND deleted_at IS NULL"#,
        )
        .bind(import_id)
        .bind(patient_uuid)
        .fetch_optional(&state.db)
        .await
        {
            Ok(Some(import)) => {
                if import.get::<i16, _>("prepared_identity_gate_version") < 1 {
                    return err(
                        StatusCode::CONFLICT,
                        "Clinical import identity gate must be completed before lab persistence",
                    );
                }
                let selected = import
                    .get::<Option<Value>, _>("reviewed_draft")
                    .and_then(|draft| draft.get("candidates").and_then(Value::as_array).cloned())
                    .is_some_and(|candidates| {
                        candidates.iter().any(|candidate| {
                            candidate.get("id").and_then(Value::as_str)
                                == lab.source_candidate_id.as_deref()
                                && candidate.get("target").and_then(Value::as_str)
                                    == Some("lab_result")
                                && candidate.get("selected").and_then(Value::as_bool) == Some(true)
                        })
                    });
                if !selected {
                    return err(
                        StatusCode::CONFLICT,
                        "Lab candidate is not selected in the prepared review",
                    );
                }
                if import
                    .get::<Option<String>, _>("prepared_source_country")
                    .as_deref()
                    != lab.source_country.as_deref()
                {
                    return err(
                        StatusCode::CONFLICT,
                        "Lab source_country differs from the prepared import country",
                    );
                }
                if import
                    .get::<Value, _>("prepared_candidate_payloads")
                    .get(lab.source_candidate_id.as_deref().unwrap_or_default())
                    != Some(&raw_body)
                {
                    return err(
                        StatusCode::CONFLICT,
                        "Lab payload differs from the immutable prepared candidate payload",
                    );
                }
                Some(import.get::<Uuid, _>("document_id"))
            }
            Ok(None) => {
                return err(
                    StatusCode::CONFLICT,
                    "Clinical import must be prepared before lab persistence",
                );
            }
            Err(error) => {
                tracing::error!(error = %error, import_id = %import_id, "Failed to validate lab import provenance");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to record lab result",
                );
            }
        }
    } else {
        None
    };

    let row = match sqlx::query(
        r#"INSERT INTO patient_lab_results (
                patient_id, measured_at, panel, laboratory_name, analyte_name, result_text,
                numeric_result, comparator, unit, reference_text, reference_low,
                reference_high, interpretation_note, abnormal_flag, source_country, source_document_id,
                source_import_id, source_candidate_id, source_page, recorded_by,
                measured_at_precision
           ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21)
           ON CONFLICT (source_import_id, source_candidate_id)
             WHERE source_import_id IS NOT NULL AND source_candidate_id IS NOT NULL
           DO UPDATE SET updated_at = patient_lab_results.updated_at
             WHERE (
                 patient_lab_results.patient_id,
                 patient_lab_results.measured_at,
                 patient_lab_results.panel,
                 patient_lab_results.laboratory_name,
                 patient_lab_results.analyte_name,
                 patient_lab_results.result_text,
                 patient_lab_results.numeric_result,
                 patient_lab_results.comparator,
                 patient_lab_results.unit,
                 patient_lab_results.reference_text,
                 patient_lab_results.reference_low,
                 patient_lab_results.reference_high,
                 patient_lab_results.interpretation_note,
                 patient_lab_results.abnormal_flag,
                 patient_lab_results.source_country,
                 patient_lab_results.source_document_id,
                 patient_lab_results.source_page,
                 patient_lab_results.measured_at_precision
             ) IS NOT DISTINCT FROM (
                 EXCLUDED.patient_id,
                 EXCLUDED.measured_at,
                 EXCLUDED.panel,
                 EXCLUDED.laboratory_name,
                 EXCLUDED.analyte_name,
                 EXCLUDED.result_text,
                 EXCLUDED.numeric_result,
                 EXCLUDED.comparator,
                 EXCLUDED.unit,
                 EXCLUDED.reference_text,
                 EXCLUDED.reference_low,
                 EXCLUDED.reference_high,
                 EXCLUDED.interpretation_note,
                 EXCLUDED.abnormal_flag,
                 EXCLUDED.source_country,
                 EXCLUDED.source_document_id,
                 EXCLUDED.source_page,
                 EXCLUDED.measured_at_precision
             )
           RETURNING id, created_at"#,
    )
    .bind(patient_uuid)
    .bind(lab.measured_at)
    .bind(&lab.panel)
    .bind(&lab.laboratory_name)
    .bind(&lab.analyte_name)
    .bind(&lab.result_text)
    .bind(lab.numeric_result)
    .bind(&lab.comparator)
    .bind(&lab.unit)
    .bind(&lab.reference_text)
    .bind(lab.reference_low)
    .bind(lab.reference_high)
    .bind(&lab.interpretation_note)
    .bind(&lab.abnormal_flag)
    .bind(&lab.source_country)
    .bind(source_document_id)
    .bind(lab.source_import_id)
    .bind(&lab.source_candidate_id)
    .bind(lab.source_page)
    .bind(auth.user_id)
    .bind(lab.measured_at_precision)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return err(
                StatusCode::CONFLICT,
                "This prepared lab candidate was already persisted with different reviewed fields",
            );
        }
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_uuid, "Failed to record patient lab result");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to record lab result");
        }
    };
    let lab_result_id = row.get::<Uuid, _>("id");
    state.audit_sender.try_send(audit::domain_event(
        "record_patient_lab_result",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "lab_result_id": lab_result_id,
            "source_import_id": lab.source_import_id,
            "has_reference_range": lab.reference_low.is_some() || lab.reference_high.is_some(),
            "abnormal_flag": lab.abnormal_flag,
        }),
    ));
    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.clinical_updated",
        patient_uuid,
        json!({ "section": "lab_results", "action": "upsert", "lab_result_id": lab_result_id }),
    )
    .await;

    Json(json!({
        "id": lab_result_id,
        "created_at": row.get::<chrono::DateTime<chrono::Utc>, _>("created_at").to_rfc3339(),
        "ok": true,
    }))
    .into_response()
}
