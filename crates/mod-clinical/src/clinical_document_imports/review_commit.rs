use super::*;

pub(super) fn validate_reviewed_draft(
    reviewed_draft: &Value,
) -> Result<Vec<ReviewedCandidate>, axum::response::Response> {
    let candidates = match reviewed_draft.get("candidates").and_then(Value::as_array) {
        Some(candidates) if candidates.len() <= 500 => candidates,
        Some(_) => {
            return Err(err(
                StatusCode::PAYLOAD_TOO_LARGE,
                "A maximum of 500 reviewed candidates is allowed",
            ));
        }
        None => {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "reviewed_draft.candidates must be an array",
            ));
        }
    };
    let mut reviewed = Vec::with_capacity(candidates.len());
    let mut reviewed_ids = HashSet::with_capacity(candidates.len());
    for candidate in candidates {
        let candidate =
            serde_json::from_value::<ReviewedCandidate>(candidate.clone()).map_err(|_| {
                err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Each reviewed candidate requires id, target, value and selected",
                )
            })?;
        if candidate.id.len() > 128
            || candidate.value.trim().is_empty()
            || candidate.value.len() > 20_000
            || !matches!(
                candidate.target.as_str(),
                "diagnosis"
                    | "anamnesis"
                    | "medication"
                    | "examination"
                    | "lab_result"
                    | "vital"
                    | "recommendation"
            )
            || !reviewed_ids.insert(candidate.id.clone())
        {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid reviewed candidate",
            ));
        }
        reviewed.push(candidate);
    }
    if !reviewed.iter().any(|candidate| candidate.selected) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Select at least one clinical candidate",
        ));
    }
    Ok(reviewed)
}

pub(super) fn validate_medication_review_decisions(
    reviewed_draft: &Value,
) -> Result<(), axum::response::Response> {
    let Some(candidates) = reviewed_draft.get("candidates").and_then(Value::as_array) else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "reviewed_draft.candidates must be an array",
        ));
    };
    for candidate in candidates
        .iter()
        .filter(|candidate| candidate.get("target").and_then(Value::as_str) == Some("medication"))
    {
        let selected = candidate
            .get("selected")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let decision = candidate
            .get("normalized")
            .and_then(Value::as_object)
            .and_then(|normalized| normalized.get("medication_review_decision"))
            .and_then(Value::as_str);
        match (selected, decision) {
            (false, Some("exclude")) | (true, Some("include") | None) => {}
            (false, _) => {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Every unselected medication candidate must be explicitly reviewed and excluded",
                ));
            }
            (true, _) => {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Selected medication candidate has an inconsistent review decision",
                ));
            }
        }
    }
    Ok(())
}

pub(super) fn reviewed_candidates_match_parser_draft(
    reviewed: &[ReviewedCandidate],
    stored_draft: &Value,
) -> bool {
    let stored_targets = stored_draft
        .get("candidates")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|candidate| {
            Some((
                candidate.get("id")?.as_str()?.to_string(),
                candidate.get("target")?.as_str()?.to_string(),
            ))
        })
        .collect::<HashMap<_, _>>();
    reviewed.iter().all(|candidate| {
        stored_targets.get(&candidate.id) == Some(&candidate.target)
            || is_manual_candidate_id(&candidate.id)
    })
}

pub(super) fn validate_prepared_candidate_payloads<D: ClinicalDocumentImportsDeps>(
    deps: &D,
    reviewed: &[ReviewedCandidate],
    candidate_payloads: &Value,
    source_country: Option<&str>,
    import_id: Uuid,
) -> Result<(), axum::response::Response> {
    let Some(payloads) = candidate_payloads.as_object() else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "candidate_payloads must be a JSON object",
        ));
    };
    if payloads.len() > 500
        || serde_json::to_vec(candidate_payloads).is_ok_and(|bytes| bytes.len() > 1_048_576)
    {
        return Err(err(
            StatusCode::PAYLOAD_TOO_LARGE,
            "candidate_payloads exceeds the import review limit",
        ));
    }
    let expected = reviewed
        .iter()
        .filter(|candidate| {
            candidate.selected
                && matches!(
                    candidate.target.as_str(),
                    "medication" | "lab_result" | "vital"
                )
        })
        .map(|candidate| (candidate.id.clone(), candidate.target.clone()))
        .collect::<HashMap<_, _>>();
    if payloads.len() != expected.len()
        || payloads
            .keys()
            .any(|candidate_id| !expected.contains_key(candidate_id))
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "candidate_payloads keys must exactly match selected medication, lab_result, and vital candidates",
        ));
    }
    let mut medication_identity_reviews = HashMap::<String, Vec<(Option<Uuid>, bool)>>::new();
    for (candidate_id, target) in expected {
        let payload = payloads
            .get(&candidate_id)
            .expect("prepared payload key set was validated");
        match target.as_str() {
            "medication" => {
                let request = serde_json::from_value::<ImportedMedicationRequest>(payload.clone())
                    .map_err(|_| {
                        err(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            "Invalid medication candidate payload",
                        )
                    })?;
                let medication = normalize_imported_medication(request)?;
                if medication.candidate_id != candidate_id
                    || medication.source_country.as_deref() != source_country
                {
                    return Err(err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "Medication candidate payload identity or source_country does not match prepare",
                    ));
                }
                medication_identity_reviews
                    .entry(medication.identity_key.clone())
                    .or_default()
                    .push((medication.requested_series_id, medication.create_new_series));
            }
            "lab_result" => {
                let lab = deps.validate_lab_result_payload(payload)?;
                if lab.source_candidate_id.as_deref() != Some(candidate_id.as_str())
                    || lab.source_import_id != Some(import_id)
                    || lab.source_country.as_deref() != source_country
                {
                    return Err(err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "Lab candidate payload identity or source_country does not match prepare",
                    ));
                }
            }
            "vital" => {
                let vital = deps.validate_vital_measurement_payload(payload)?;
                if vital.source_candidate_id.as_deref() != Some(candidate_id.as_str())
                    || vital.source_import_id != Some(import_id)
                    || vital.source_country.as_deref() != source_country
                {
                    return Err(err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "Vital candidate payload identity or source_country does not match prepare",
                    ));
                }
            }
            _ => unreachable!(),
        }
    }
    if medication_identity_reviews.values().any(|siblings| {
        siblings.len() > 1
            && siblings
                .iter()
                .any(|(series_id, create_new)| series_id.is_none() && !create_new)
    }) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Each same-Wirkstoff medication candidate in one prepared review must select medication_series_id or create_new_series",
        ));
    }
    Ok(())
}

pub(super) async fn prepare_import<D: ClinicalDocumentImportsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_id, import_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<PrepareImportRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = ensure_write_access(&deps, &state, &auth, patient_id).await {
        return response;
    }
    let reviewed = match validate_reviewed_draft(&body.reviewed_draft) {
        Ok(reviewed) => reviewed,
        Err(response) => return response,
    };
    let source_country = match imported_source_country(body.source_country) {
        Ok(country) => country,
        Err(response) => return response,
    };
    if source_country.is_none()
        && reviewed.iter().any(|candidate| {
            candidate.selected
                && matches!(
                    candidate.target.as_str(),
                    "diagnosis" | "lab_result" | "medication" | "vital"
                )
        })
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "source_country is required for selected diagnosis, lab_result, medication, or vital candidates",
        );
    }
    if let Err(response) = validate_prepared_candidate_payloads(
        &deps,
        &reviewed,
        &body.candidate_payloads,
        source_country.as_deref(),
        import_id,
    ) {
        return response;
    }
    let prepared_fingerprint = medication_regimen_fingerprint(&json!({
        "reviewed_draft": body.reviewed_draft,
        "source_country": source_country,
        "patient_identity_confirmed": body.patient_identity_confirmed,
        "candidate_payloads": body.candidate_payloads,
    }));
    let legacy_prepared_fingerprint = medication_regimen_fingerprint(&json!({
        "reviewed_draft": body.reviewed_draft,
        "source_country": source_country,
        "candidate_payloads": body.candidate_payloads,
    }));
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, import_id = %import_id, "begin clinical import prepare");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to prepare import",
            );
        }
    };
    let import = match sqlx::query(
        r#"SELECT i.status, i.draft, i.prepared_payload_fingerprint,
                  i.prepared_patient_identity_confirmed, i.prepared_identity_gate_version,
                  p.first_name, p.last_name, p.birth_date, p.patient_id AS patient_identifier
           FROM clinical_document_imports i
           JOIN patients p ON p.id = i.patient_id
           WHERE i.id = $1 AND i.patient_id = $2 AND i.deleted_at IS NULL
           FOR UPDATE OF i, p"#,
    )
    .bind(import_id)
    .bind(patient_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Import not found"),
        Err(error) => {
            tracing::error!(error = %error, import_id = %import_id, "lock clinical import prepare");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to prepare import",
            );
        }
    };
    let status = import.get::<String, _>("status");
    let stored_draft = import.get::<Value, _>("draft");
    if status == "applying" {
        let stored_fingerprint = import.get::<Option<String>, _>("prepared_payload_fingerprint");
        let prepared_identity_confirmed =
            import.get::<bool, _>("prepared_patient_identity_confirmed");
        let identity_gate_version = import.get::<i16, _>("prepared_identity_gate_version");
        let exact_retry = identity_gate_version >= 1
            && stored_fingerprint.as_deref() == Some(prepared_fingerprint.as_str());
        let legacy_retry = identity_gate_version == 0
            && !prepared_identity_confirmed
            && stored_fingerprint.as_deref() == Some(legacy_prepared_fingerprint.as_str());
        if !exact_retry && !legacy_retry {
            return err(
                StatusCode::CONFLICT,
                "Import was already prepared with a different reviewed selection",
            );
        }
        if legacy_retry {
            match evaluate_document_subject_identity_with_nfkc(
                &stored_draft,
                &import.get::<String, _>("first_name"),
                &import.get::<String, _>("last_name"),
                import.get::<chrono::NaiveDate, _>("birth_date"),
                &import.get::<String, _>("patient_identifier"),
                body.patient_identity_confirmed,
                |value| deps.nfkc(value),
            ) {
                SubjectIdentityDecision::HardMismatch => {
                    return err(
                        StatusCode::CONFLICT,
                        "Document subject conflicts with the target patient",
                    );
                }
                SubjectIdentityDecision::NameConfirmationRequired => {
                    return err(
                        StatusCode::CONFLICT,
                        "Document subject identity differs from the target patient; explicit identity confirmation is required",
                    );
                }
                SubjectIdentityDecision::Missing => {
                    return err(
                        StatusCode::CONFLICT,
                        "Document subject is unavailable; explicit patient identity confirmation is required",
                    );
                }
                SubjectIdentityDecision::ProfileIncomplete => {
                    return err(
                        StatusCode::CONFLICT,
                        "Target patient profile has no reliable name; explicit patient identity confirmation is required",
                    );
                }
                SubjectIdentityDecision::ConfirmationWithoutSubject
                | SubjectIdentityDecision::Matched
                | SubjectIdentityDecision::MatchedGermanVariant
                | SubjectIdentityDecision::ConfirmedProfileIncomplete
                | SubjectIdentityDecision::ConfirmedNameMismatch => {}
            }
            if let Err(error) = sqlx::query(
                r#"UPDATE clinical_document_imports
                   SET prepared_payload_fingerprint = $3,
                       prepared_patient_identity_confirmed = $5,
                       prepared_identity_gate_version = 1,
                       updated_at = now()
                   WHERE id = $1 AND patient_id = $2 AND status = 'applying'
                     AND prepared_payload_fingerprint = $4
                     AND prepared_identity_gate_version = 0"#,
            )
            .bind(import_id)
            .bind(patient_id)
            .bind(&prepared_fingerprint)
            .bind(&legacy_prepared_fingerprint)
            .bind(body.patient_identity_confirmed)
            .execute(&mut *tx)
            .await
            {
                tracing::error!(error = %error, import_id = %import_id, "upgrade legacy clinical import prepare fingerprint");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to prepare import",
                );
            }
        }
        if let Err(error) = tx.commit().await {
            tracing::error!(error = %error, import_id = %import_id, "commit idempotent clinical import prepare");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to prepare import",
            );
        }
        return Json(json!({
            "ok": true,
            "id": import_id,
            "status": "applying",
            "idempotent": true,
            "source_country": source_country,
            "patient_identity_confirmed": if legacy_retry {
                body.patient_identity_confirmed
            } else {
                prepared_identity_confirmed
            },
        }))
        .into_response();
    }
    if status != "review_required" {
        return err(StatusCode::CONFLICT, "Import is not ready to be prepared");
    }
    if let Err(response) = validate_medication_review_decisions(&body.reviewed_draft) {
        return response;
    }
    if !reviewed_candidates_match_parser_draft(&reviewed, &stored_draft) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Reviewed candidates do not match the parser draft",
        );
    }
    if let Err(response) = validate_medication_prescribers(&mut tx, &body.candidate_payloads).await
    {
        return response;
    }
    match evaluate_document_subject_identity_with_nfkc(
        &stored_draft,
        &import.get::<String, _>("first_name"),
        &import.get::<String, _>("last_name"),
        import.get::<chrono::NaiveDate, _>("birth_date"),
        &import.get::<String, _>("patient_identifier"),
        body.patient_identity_confirmed,
        |value| deps.nfkc(value),
    ) {
        SubjectIdentityDecision::HardMismatch => {
            return err(
                StatusCode::CONFLICT,
                "Document subject conflicts with the target patient",
            );
        }
        SubjectIdentityDecision::NameConfirmationRequired => {
            return err(
                StatusCode::CONFLICT,
                "Document subject identity differs from the target patient; explicit identity confirmation is required",
            );
        }
        SubjectIdentityDecision::Missing => {
            return err(
                StatusCode::CONFLICT,
                "Document subject is unavailable; explicit patient identity confirmation is required",
            );
        }
        SubjectIdentityDecision::ProfileIncomplete => {
            return err(
                StatusCode::CONFLICT,
                "Target patient profile has no reliable name; explicit patient identity confirmation is required",
            );
        }
        SubjectIdentityDecision::ConfirmationWithoutSubject
        | SubjectIdentityDecision::Matched
        | SubjectIdentityDecision::MatchedGermanVariant
        | SubjectIdentityDecision::ConfirmedProfileIncomplete
        | SubjectIdentityDecision::ConfirmedNameMismatch => {}
    }
    if let Err(error) = sqlx::query(
        r#"UPDATE clinical_document_imports
           SET status = 'applying', reviewed_draft = $3, reviewed_by = $4,
               prepared_payload_fingerprint = $5, prepared_source_country = $6,
               prepared_candidate_payloads = $7,
               prepared_patient_identity_confirmed = $8,
               prepared_identity_gate_version = 1,
               prepared_at = now(), updated_at = now()
           WHERE id = $1 AND patient_id = $2 AND status = 'review_required'
             AND deleted_at IS NULL"#,
    )
    .bind(import_id)
    .bind(patient_id)
    .bind(&body.reviewed_draft)
    .bind(auth.user_id)
    .bind(&prepared_fingerprint)
    .bind(&source_country)
    .bind(&body.candidate_payloads)
    .bind(body.patient_identity_confirmed)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, import_id = %import_id, "persist clinical import prepare");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to prepare import",
        );
    }
    let prepare_audit = audit::domain_event(
        "clinical_document_import_prepared",
        Some(auth.user_id),
        "clinical_document_import",
        Some(import_id),
        json!({
            "patient_id": patient_id,
            "previous_status": "review_required",
            "status": "applying",
            "source_country": source_country,
            "patient_identity_confirmed": body.patient_identity_confirmed,
        }),
    );
    if let Err(error) = audit::write_in_transaction(&mut tx, &prepare_audit).await {
        tracing::error!(error = %error, import_id = %import_id, "audit clinical import prepare");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to prepare import",
        );
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, import_id = %import_id, "commit clinical import prepare");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to prepare import",
        );
    }
    Json(json!({
        "ok": true,
        "id": import_id,
        "status": "applying",
        "idempotent": false,
        "source_country": source_country,
        "patient_identity_confirmed": body.patient_identity_confirmed,
    }))
    .into_response()
}

pub(super) async fn complete_import<D: ClinicalDocumentImportsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_id, import_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<CompleteImportRequest>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = ensure_write_access(&deps, &state, &auth, patient_id).await {
        return response;
    }
    let reviewed = match validate_reviewed_draft(&body.reviewed_draft) {
        Ok(reviewed) => reviewed,
        Err(response) => return response,
    };
    let selected = reviewed
        .iter()
        .filter(|candidate| candidate.selected)
        .collect::<Vec<_>>();
    let selected_lab_result_count = selected
        .iter()
        .filter(|candidate| candidate.target == "lab_result")
        .count();

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, import_id = %import_id, "begin clinical document import completion");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to complete import",
            );
        }
    };
    let import_row = match sqlx::query(
        r#"SELECT document_id, draft, reviewed_draft, prepared_identity_gate_version,
                  replaces_import_id
           FROM clinical_document_imports
           WHERE id = $1 AND patient_id = $2 AND status = 'applying'
             AND deleted_at IS NULL
           FOR UPDATE"#,
    )
    .bind(import_id)
    .bind(patient_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::CONFLICT, "Import is not in the applying stage"),
        Err(error) => {
            tracing::error!(error = %error, import_id = %import_id, "lock clinical document import");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to complete import",
            );
        }
    };
    if import_row.get::<i16, _>("prepared_identity_gate_version") < 1 {
        return err(
            StatusCode::CONFLICT,
            "Clinical import identity gate must be completed before completion",
        );
    }
    let document_id: Uuid = import_row.get("document_id");
    let stored_draft: Value = import_row.get("draft");
    if import_row
        .get::<Option<Value>, _>("reviewed_draft")
        .as_ref()
        != Some(&body.reviewed_draft)
    {
        return err(
            StatusCode::CONFLICT,
            "Completion payload differs from the prepared reviewed selection",
        );
    }
    if !reviewed_candidates_match_parser_draft(&reviewed, &stored_draft) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Reviewed candidates do not match the parser draft",
        );
    }

    let mut applied_counts = serde_json::Map::new();
    for candidate in selected {
        let marker = format!("[clinical-import:{import_id}:{}]", candidate.id);
        let result = match candidate.target.as_str() {
            "diagnosis" => {
                sqlx::query(
                    r#"UPDATE patient_diagnoses
                       SET source_document_id = $1, source_import_id = $2, source_candidate_id = $3
                       WHERE id = (
                           SELECT id FROM patient_diagnoses
                           WHERE patient_id = $4 AND note LIKE '%' || $5 || '%'
                           ORDER BY created_at DESC LIMIT 1
                       )"#,
                )
                .bind(document_id)
                .bind(import_id)
                .bind(&candidate.id)
                .bind(patient_id)
                .bind(&marker)
                .execute(&mut *tx)
                .await
            }
            "medication" => {
                sqlx::query(
                    r#"UPDATE patient_medications
                       SET source_document_id = COALESCE(source_document_id, $1),
                           source_import_id = COALESCE(source_import_id, $2),
                           source_candidate_id = COALESCE(source_candidate_id, $3)
                       WHERE id = COALESCE(
                           (
                               SELECT id FROM patient_medications
                               WHERE patient_id = $4 AND source_import_id = $2
                                 AND source_candidate_id = $3
                               ORDER BY created_at DESC LIMIT 1
                           ),
                           (
                               SELECT patient_medication_id
                               FROM patient_medication_import_history
                               WHERE patient_id = $4 AND source_import_id = $2
                                 AND source_candidate_id = $3
                               LIMIT 1
                           ),
                           (
                               SELECT id FROM patient_medications
                               WHERE patient_id = $4 AND hinweis LIKE '%' || $5 || '%'
                               ORDER BY created_at DESC LIMIT 1
                           )
                       )"#,
                )
                .bind(document_id)
                .bind(import_id)
                .bind(&candidate.id)
                .bind(patient_id)
                .bind(&marker)
                .execute(&mut *tx)
                .await
            }
            "examination" => {
                sqlx::query(
                    r#"UPDATE patient_examinations
                       SET source_document_id = $1, source_import_id = $2, source_candidate_id = $3
                       WHERE id = (
                           SELECT id FROM patient_examinations
                           WHERE patient_id = $4 AND note LIKE '%' || $5 || '%'
                           ORDER BY created_at DESC LIMIT 1
                       )"#,
                )
                .bind(document_id)
                .bind(import_id)
                .bind(&candidate.id)
                .bind(patient_id)
                .bind(&marker)
                .execute(&mut *tx)
                .await
            }
            "lab_result" => {
                sqlx::query(
                    r#"UPDATE patient_lab_results
                       SET source_document_id = $1
                       WHERE patient_id = $2 AND source_import_id = $3
                         AND source_candidate_id = $4"#,
                )
                .bind(document_id)
                .bind(patient_id)
                .bind(import_id)
                .bind(&candidate.id)
                .execute(&mut *tx)
                .await
            }
            "vital" => {
                sqlx::query(
                    r#"UPDATE patient_vital_measurements
                       SET source_document_id = $1
                       WHERE patient_id = $2 AND source_import_id = $3
                         AND source_candidate_id = $4"#,
                )
                .bind(document_id)
                .bind(patient_id)
                .bind(import_id)
                .bind(&candidate.id)
                .execute(&mut *tx)
                .await
            }
            "anamnesis" => {
                sqlx::query(
                    r#"UPDATE patient_clinical_narrative
                       SET source_document_id = $1, source_import_id = $2
                       WHERE id = (
                           SELECT id FROM patient_clinical_narrative
                           WHERE patient_id = $3 AND is_active
                             AND position($4 in COALESCE(anamnese_aktuelle, '')) > 0
                           ORDER BY created_at DESC LIMIT 1
                       )"#,
                )
                .bind(document_id)
                .bind(import_id)
                .bind(patient_id)
                .bind(candidate.value.trim())
                .execute(&mut *tx)
                .await
            }
            "recommendation" => {
                sqlx::query(
                    r#"UPDATE patient_recommendations
                       SET source_import_id = $1, source_candidate_id = $2
                       WHERE id = (
                           SELECT id FROM patient_recommendations
                           WHERE patient_id = $3 AND source_document_id = $4
                             AND description = $5
                           ORDER BY created_at DESC LIMIT 1
                       )"#,
                )
                .bind(import_id)
                .bind(&candidate.id)
                .bind(patient_id)
                .bind(document_id)
                .bind(candidate.value.trim())
                .execute(&mut *tx)
                .await
            }
            _ => unreachable!(),
        };
        match result {
            Ok(result) if result.rows_affected() == 1 => {
                let key = match candidate.target.as_str() {
                    "diagnosis" => "diagnoses",
                    "anamnesis" => "anamnesis",
                    "medication" => "medications",
                    "examination" => "examinations",
                    "lab_result" => "lab_results",
                    "vital" => "vitals",
                    "recommendation" => "recommendations",
                    _ => unreachable!(),
                };
                let count = applied_counts.get(key).and_then(Value::as_u64).unwrap_or(0) + 1;
                applied_counts.insert(key.to_string(), json!(count));
            }
            Ok(_) => {
                return err(
                    StatusCode::CONFLICT,
                    "Not all reviewed candidates were persisted; retry the apply step",
                );
            }
            Err(error) => {
                tracing::error!(error = %error, import_id = %import_id, candidate_id = %candidate.id, "attach clinical import provenance");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to complete import",
                );
            }
        }
    }
    let applied_counts = Value::Object(applied_counts);
    let replaces_import_id: Option<Uuid> = import_row.get("replaces_import_id");
    let replaced_lab_result_count = if let Some(replaced_import_id) = replaces_import_id {
        let active_replaced_lab_result_count = match sqlx::query_scalar::<_, i64>(
            r#"SELECT count(*)
               FROM patient_lab_results
               WHERE patient_id = $1 AND source_import_id = $2 AND deleted_at IS NULL"#,
        )
        .bind(patient_id)
        .bind(replaced_import_id)
        .fetch_one(&mut *tx)
        .await
        {
            Ok(count) => count,
            Err(error) => {
                tracing::error!(error = %error, import_id = %import_id, replaced_import_id = %replaced_import_id, "count replaced clinical import lab results");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to complete import",
                );
            }
        };
        if active_replaced_lab_result_count > 0 && selected_lab_result_count == 0 {
            return err(
                StatusCode::CONFLICT,
                "A replacement import with existing laboratory results must include reviewed laboratory results",
            );
        }
        if active_replaced_lab_result_count == 0 {
            0
        } else {
            let deletion_note = format!("Superseded by reviewed rescan {import_id}");
            match sqlx::query(
                r#"UPDATE patient_lab_results
                   SET deleted_at = now(), deleted_by = $3, deletion_note = $4
                   WHERE patient_id = $1 AND source_import_id = $2 AND deleted_at IS NULL"#,
            )
            .bind(patient_id)
            .bind(replaced_import_id)
            .bind(auth.user_id)
            .bind(deletion_note)
            .execute(&mut *tx)
            .await
            {
                Ok(result) => result.rows_affected(),
                Err(error) => {
                    tracing::error!(error = %error, import_id = %import_id, replaced_import_id = %replaced_import_id, "soft-delete replaced clinical import lab results");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to complete import",
                    );
                }
            }
        }
    } else {
        0
    };
    let row = match sqlx::query(
        r#"UPDATE clinical_document_imports
           SET status = 'applied', reviewed_draft = $3, reviewed_by = $4,
               applied_by = $4, applied_counts = $5, applied_at = now(), updated_at = now()
           WHERE id = $1 AND patient_id = $2 AND status = 'applying'
             AND deleted_at IS NULL
           RETURNING id, patient_id, document_id, status, document_type, source_language,
                     parser_version, draft, reviewed_draft, prepared_source_country,
                     prepared_patient_identity_confirmed, prepared_identity_gate_version,
                     prepared_at,
                     applied_counts, error_message, worker_id,
                     requested_by, reviewed_by, applied_by, locked_at, completed_at,
                     applied_at, created_at, updated_at, force_reextract,
                     replaces_import_id"#,
    )
    .bind(import_id)
    .bind(patient_id)
    .bind(&body.reviewed_draft)
    .bind(auth.user_id)
    .bind(&applied_counts)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::CONFLICT, "Import is not in the applying stage"),
        Err(error) => {
            tracing::error!(error = %error, import_id = %import_id, "complete clinical document import");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to complete import",
            );
        }
    };
    let applied_audit = audit::domain_event(
        "clinical_document_import_applied",
        Some(auth.user_id),
        "clinical_document_import",
        Some(import_id),
        json!({
            "patient_id": patient_id,
            "document_id": row.get::<Uuid, _>("document_id"),
            "applied_counts": applied_counts,
            "replaces_import_id": replaces_import_id,
            "replaced_lab_result_count": replaced_lab_result_count,
        }),
    );
    if let Err(error) = audit::write_in_transaction(&mut tx, &applied_audit).await {
        tracing::error!(error = %error, import_id = %import_id, "audit clinical document import completion");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to complete import",
        );
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, import_id = %import_id, "commit clinical document import completion");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to complete import",
        );
    }
    Json(import_json(&row)).into_response()
}
