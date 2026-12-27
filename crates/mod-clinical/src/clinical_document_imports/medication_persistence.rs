use super::*;

pub(super) async fn medication_section_snapshot(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_id: Uuid,
) -> Result<Value, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT COALESCE(
               jsonb_agg(
                   (to_jsonb(m) - 'patient_id' - 'source_raw_text'
                                - 'source_identifiers' - 'source_field_confidence')
                   ORDER BY m.sort_order, m.created_at
               ),
               '[]'::jsonb
           )
           FROM patient_medications m
           WHERE m.patient_id = $1 AND m.superseded_at IS NULL"#,
    )
    .bind(patient_id)
    .fetch_one(&mut **tx)
    .await
}

/// The prescriber follows the rule of the patient card: a medical provider,
/// and a doctor who works there. Checked before the review is frozen.
pub(super) async fn validate_medication_prescribers(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    candidate_payloads: &Value,
) -> Result<(), axum::response::Response> {
    let id = |payload: &Value, field: &str| {
        payload
            .get(field)
            .and_then(Value::as_str)
            .and_then(|id| Uuid::parse_str(id).ok())
    };
    let pairs = candidate_payloads
        .as_object()
        .into_iter()
        .flat_map(|payloads| payloads.values())
        .map(|payload| (id(payload, "provider_id"), id(payload, "doctor_id")))
        .filter(|(provider, doctor)| provider.is_some() || doctor.is_some())
        .collect::<HashSet<_>>();
    for (provider_id, doctor_id) in pairs {
        let valid = sqlx::query_scalar::<_, bool>(
            r#"WITH RECURSIVE branch AS (
                   SELECT id FROM providers WHERE id = $1 AND provider_type = 'medical'
                   UNION
                   SELECT child.id FROM providers child
                   JOIN branch ON child.parent_provider_id = branch.id
               )
               SELECT ($1::uuid IS NULL OR EXISTS(SELECT 1 FROM branch))
                  AND ($2::uuid IS NULL OR EXISTS(
                          SELECT 1 FROM provider_doctors d
                          JOIN providers p ON p.id = d.provider_id
                          WHERE d.id = $2 AND p.provider_type = 'medical'))
                  AND ($1::uuid IS NULL OR $2::uuid IS NULL OR EXISTS(
                          SELECT 1 FROM provider_doctor_links
                          WHERE doctor_id = $2 AND provider_id IN (SELECT id FROM branch)))"#,
        )
        .bind(provider_id)
        .bind(doctor_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, "validate prescriber of imported medication");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to prepare import",
            )
        })?;
        if !valid {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "The prescriber must be a medical provider and a doctor of this provider",
            ));
        }
    }
    Ok(())
}

pub(super) async fn attach_country_aware_drug_candidates(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    medication_id: Uuid,
    medication: &NormalizedImportedMedication,
    user_id: Uuid,
) -> Result<i64, sqlx::Error> {
    let Some(country) = medication.source_country.as_deref() else {
        return Ok(0);
    };
    let atc_code = medication
        .source_identifiers
        .get("atc_code")
        .or_else(|| medication.source_identifiers.get("atc"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty());

    if let Some(product_id) = medication.drug_product_id {
        sqlx::query(
            r#"INSERT INTO medication_drug_matches (
                    patient_medication_id, drug_product_id, match_kind, confidence,
                    verification_status, note, created_by
               )
               SELECT $1, p.id, 'staff_candidate', 0.70, 'candidate',
                      'Reviewed OCR product candidate; staff verification is still required.', $4
               FROM drug_products p
               WHERE p.id = $2 AND p.country_code = $3 AND p.is_active = true
               ON CONFLICT (patient_medication_id, drug_product_id)
                   WHERE patient_medication_id IS NOT NULL
               DO NOTHING"#,
        )
        .bind(medication_id)
        .bind(product_id)
        .bind(country)
        .bind(user_id)
        .execute(&mut **tx)
        .await?;
    }

    sqlx::query(
        r#"INSERT INTO medication_drug_matches (
                patient_medication_id, drug_product_id, match_kind, confidence,
                verification_status, note, created_by
           )
           SELECT $1, p.id, 'auto_candidate', 0.65, 'candidate',
                  'Country-scoped OCR candidate; no substitution or verification was performed.', $6
           FROM drug_products p
           WHERE p.country_code = $2
             AND p.is_active = true
             AND (
                    (NULLIF($3, '') IS NOT NULL AND p.normalized_brand_name = $3)
                 OR (NULLIF($4, '') IS NOT NULL AND lower(COALESCE(p.atc_code, '')) = lower($4))
                 OR EXISTS (
                        SELECT 1
                        FROM drug_product_substances dps
                        JOIN drug_substances ds ON ds.id = dps.substance_id
                        WHERE dps.product_id = p.id AND ds.normalized_name = $5
                    )
             )
           ON CONFLICT (patient_medication_id, drug_product_id)
               WHERE patient_medication_id IS NOT NULL
           DO NOTHING"#,
    )
    .bind(medication_id)
    .bind(country)
    .bind(normalize_medication_identity(&medication.handelsname))
    .bind(atc_code.unwrap_or_default())
    .bind(&medication.identity_key)
    .bind(user_id)
    .execute(&mut **tx)
    .await?;

    sqlx::query_scalar(
        r#"SELECT count(*)
           FROM medication_drug_matches
           WHERE patient_medication_id = $1 AND verification_status = 'candidate'"#,
    )
    .bind(medication_id)
    .fetch_one(&mut **tx)
    .await
}

pub(super) async fn persist_imported_medication<D: ClinicalDocumentImportsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_id, import_id)): Path<(Uuid, Uuid)>,
    Json(raw_body): Json<Value>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = ensure_write_access(&deps, &state, &auth, patient_id).await {
        return response;
    }
    let body = match serde_json::from_value::<ImportedMedicationRequest>(raw_body.clone()) {
        Ok(body) => body,
        Err(_) => {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid imported medication payload",
            );
        }
    };
    let mut medication = match normalize_imported_medication(body) {
        Ok(medication) => medication,
        Err(response) => return response,
    };

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, import_id = %import_id, "begin medication import persistence");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to persist imported medication",
            );
        }
    };
    let import_row = match sqlx::query(
        r#"SELECT document_id, reviewed_draft, status, prepared_source_country,
                  prepared_candidate_payloads, prepared_identity_gate_version
           FROM clinical_document_imports
           WHERE id = $1 AND patient_id = $2 AND status IN ('applying', 'applied')
             AND deleted_at IS NULL
           FOR UPDATE"#,
    )
    .bind(import_id)
    .bind(patient_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return err(
                StatusCode::CONFLICT,
                "Clinical import must be prepared before medication persistence",
            );
        }
        Err(error) => {
            tracing::error!(error = %error, import_id = %import_id, "lock medication import");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to persist imported medication",
            );
        }
    };
    if import_row.get::<i16, _>("prepared_identity_gate_version") < 1 {
        return err(
            StatusCode::CONFLICT,
            "Clinical import identity gate must be completed before medication persistence",
        );
    }
    let document_id = import_row.get::<Uuid, _>("document_id");
    let import_status = import_row.get::<String, _>("status");
    let reviewed_draft = import_row
        .get::<Option<Value>, _>("reviewed_draft")
        .unwrap_or_else(|| json!({}));
    let candidate_is_prepared_and_selected = reviewed_draft
        .get("candidates")
        .and_then(Value::as_array)
        .is_some_and(|candidates| {
            candidates.iter().any(|candidate| {
                candidate.get("id").and_then(Value::as_str)
                    == Some(medication.candidate_id.as_str())
                    && candidate.get("target").and_then(Value::as_str) == Some("medication")
                    && candidate.get("selected").and_then(Value::as_bool) == Some(true)
            })
        });
    if !candidate_is_prepared_and_selected {
        return err(
            StatusCode::CONFLICT,
            "Medication candidate is not selected in the prepared review",
        );
    }
    if import_row
        .get::<Option<String>, _>("prepared_source_country")
        .as_deref()
        != medication.source_country.as_deref()
    {
        return err(
            StatusCode::CONFLICT,
            "Medication source_country differs from the prepared import country",
        );
    }
    let frozen_payload = import_row
        .get::<Value, _>("prepared_candidate_payloads")
        .get(&medication.candidate_id)
        .cloned();
    if frozen_payload.as_ref() != Some(&raw_body) {
        return err(
            StatusCode::CONFLICT,
            "Medication payload differs from the immutable prepared candidate payload",
        );
    }
    let frozen_medication = frozen_payload
        .clone()
        .and_then(|payload| serde_json::from_value::<ImportedMedicationRequest>(payload).ok())
        .and_then(|payload| normalize_imported_medication(payload).ok());
    if frozen_medication
        .as_ref()
        .map(|frozen| frozen.review_fingerprint.as_str())
        != Some(medication.review_fingerprint.as_str())
    {
        return err(
            StatusCode::CONFLICT,
            "Medication payload differs from the immutable prepared candidate payload",
        );
    }
    let prior_event = match sqlx::query(
        r#"SELECT patient_medication_id, medication_series_id, event_type,
                  regimen_fingerprint, review_fingerprint
           FROM patient_medication_import_history
           WHERE source_import_id = $1 AND source_candidate_id = $2"#,
    )
    .bind(import_id)
    .bind(&medication.candidate_id)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(error = %error, import_id = %import_id, "load prior medication import event");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to persist imported medication",
            );
        }
    };
    if let Some(row) = prior_event {
        let persisted_regimen_fingerprint = row.get::<String, _>("regimen_fingerprint");
        let persisted_review_fingerprint = row.get::<String, _>("review_fingerprint");
        if persisted_review_fingerprint != medication.review_fingerprint {
            return err(
                StatusCode::CONFLICT,
                "This import candidate was already persisted with different reviewed fields",
            );
        }
        let medication_id = row.get::<Option<Uuid>, _>("patient_medication_id");
        let Some(medication_id) = medication_id else {
            return err(
                StatusCode::CONFLICT,
                "The medication previously linked to this import is no longer available",
            );
        };
        let medication_still_exists = match sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM patient_medications WHERE id = $1 AND patient_id = $2)",
        )
        .bind(medication_id)
        .bind(patient_id)
        .fetch_one(&mut *tx)
        .await
        {
            Ok(exists) => exists,
            Err(error) => {
                tracing::error!(error = %error, medication_id = %medication_id, "validate idempotent medication import retry");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to persist imported medication",
                );
            }
        };
        if !medication_still_exists {
            return err(
                StatusCode::CONFLICT,
                "The medication previously linked to this import is no longer available",
            );
        }
        let match_candidate_count = sqlx::query_scalar::<_, i64>(
            r#"SELECT count(*) FROM medication_drug_matches
               WHERE patient_medication_id = $1 AND verification_status = 'candidate'"#,
        )
        .bind(medication_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap_or(0);
        return Json(json!({
            "ok": true,
            "id": medication_id,
            "medication_series_id": row.get::<Uuid, _>("medication_series_id"),
            "action": row.get::<String, _>("event_type"),
            "idempotent": true,
            "regimen_fingerprint": persisted_regimen_fingerprint,
            "source_date": medication.source_date,
            "match_candidate_count": match_candidate_count,
        }))
        .into_response();
    }
    if import_status == "applied" {
        return err(
            StatusCode::CONFLICT,
            "Applied imports accept only idempotent medication retries",
        );
    }
    if let Some(product_id) = medication.drug_product_id {
        let Some(country) = medication.source_country.as_deref() else {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "source_country is required when linking a drug product candidate",
            );
        };
        match sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS(
                   SELECT 1 FROM drug_products
                   WHERE id = $1 AND country_code = $2 AND is_active = true
               )"#,
        )
        .bind(product_id)
        .bind(country)
        .fetch_one(&mut *tx)
        .await
        {
            Ok(true) => {}
            Ok(false) => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Drug product candidate does not match source_country",
                );
            }
            Err(error) => {
                tracing::error!(error = %error, product_id = %product_id, "validate OCR drug product candidate");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to persist imported medication",
                );
            }
        }
    }

    if let Err(error) = sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("{patient_id}:{}", medication.identity_key))
        .execute(&mut *tx)
        .await
    {
        tracing::error!(error = %error, patient_id = %patient_id, "lock medication identity");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to persist imported medication",
        );
    }

    let old_section = match medication_section_snapshot(&mut tx, patient_id).await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_id, "snapshot medications before OCR import");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to persist imported medication",
            );
        }
    };
    let mut identity_rows = match sqlx::query(
        r#"SELECT id, medication_series_id, source_identifiers,
                  (to_jsonb(pm) - 'source_raw_text' - 'source_identifiers'
                                - 'source_field_confidence') AS snapshot
           FROM patient_medications pm
           WHERE patient_id = $1 AND superseded_at IS NULL
             AND NOT $4
             AND (
                 ($2::uuid IS NOT NULL AND medication_series_id = $2)
                 OR ($2::uuid IS NULL
                     AND lower(regexp_replace(btrim(wirkstoff), '\s+', ' ', 'g')) = $3)
             )
           ORDER BY created_at DESC
           FOR UPDATE"#,
    )
    .bind(patient_id)
    .bind(medication.requested_series_id)
    .bind(&medication.identity_key)
    .bind(medication.create_new_series)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_id, "find medication series identity");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to persist imported medication",
            );
        }
    };
    let identity_match = if medication.requested_series_id.is_some() {
        let Some(row) = identity_rows.pop() else {
            return err(
                StatusCode::CONFLICT,
                "medication_series_id is not a current series for this patient",
            );
        };
        if medication_snapshot_fingerprint(&row.get::<Value, _>("snapshot")).is_none()
            || snapshot_text(&row.get::<Value, _>("snapshot"), "wirkstoff")
                .as_deref()
                .map(normalize_medication_identity)
                .as_deref()
                != Some(medication.identity_key.as_str())
        {
            return err(
                StatusCode::CONFLICT,
                "medication_series_id does not match the reviewed Wirkstoff",
            );
        }
        Some(row)
    } else if identity_rows.is_empty() {
        None
    } else if identity_rows.len() == 1 {
        let row = identity_rows.pop().expect("single identity row checked");
        if medication_has_strong_identity_selector(&medication)
            && !medication_matches_strong_identity(
                &medication,
                &row.get::<Value, _>("snapshot"),
                &row.get::<Value, _>("source_identifiers"),
            )
        {
            return err(
                StatusCode::CONFLICT,
                "Medication identity selectors do not match the current series; medication_series_id or create_new_series review is required",
            );
        }
        Some(row)
    } else {
        let matching_indexes = identity_rows
            .iter()
            .enumerate()
            .filter_map(|(index, row)| {
                medication_matches_strong_identity(
                    &medication,
                    &row.get::<Value, _>("snapshot"),
                    &row.get::<Value, _>("source_identifiers"),
                )
                .then_some(index)
            })
            .collect::<Vec<_>>();
        if matching_indexes.len() != 1 {
            return err(
                StatusCode::CONFLICT,
                "Multiple medication series match Wirkstoff; medication_series_id review is required",
            );
        }
        Some(identity_rows.swap_remove(matching_indexes[0]))
    };
    let non_lifecycle_regimen_changed = identity_match.as_ref().is_some_and(|row| {
        imported_non_lifecycle_regimen_changed(&medication, &row.get::<Value, _>("snapshot"))
    });
    if let Some(row) = identity_match.as_ref() {
        inherit_unspecified_medication_fields(&mut medication, &row.get::<Value, _>("snapshot"));
    }
    let identity_is_duplicate = identity_match.as_ref().is_some_and(|row| {
        medication_snapshot_fingerprint(&row.get::<Value, _>("snapshot")).as_deref()
            == Some(medication.fingerprint.as_str())
    });

    let historical_observation = identity_match.as_ref().is_some_and(|row| {
        let snapshot = row.get::<Value, _>("snapshot");
        let current_source_date = snapshot_text(&snapshot, "source_date")
            .and_then(|date| chrono::NaiveDate::parse_from_str(&date, "%Y-%m-%d").ok());
        !identity_is_duplicate
            && matches!((current_source_date, medication.source_date), (Some(current), Some(incoming)) if incoming < current)
    });
    if identity_match.is_some() && !identity_is_duplicate && !historical_observation {
        let current_source_date = identity_match
            .as_ref()
            .and_then(|row| snapshot_text(&row.get::<Value, _>("snapshot"), "source_date"))
            .and_then(|date| chrono::NaiveDate::parse_from_str(&date, "%Y-%m-%d").ok());
        if current_source_date.is_some() && medication.source_date.is_none() {
            return err(
                StatusCode::CONFLICT,
                "source_date is required to change a dated current medication series",
            );
        }
    }

    let names_prescriber = medication.provider_id.is_some() || medication.doctor_id.is_some();
    let is_status_transition =
        medication.on_hold || matches!(medication.status.as_str(), "pausiert" | "abgesetzt");
    let (
        medication_id,
        prior_medication_id,
        medication_series_id,
        event_type,
        old_value,
        new_value,
    ) = if identity_is_duplicate {
        let prior = identity_match.as_ref().expect("duplicate identity checked");
        let id = prior.get::<Uuid, _>("id");
        let series_id = prior.get::<Uuid, _>("medication_series_id");
        let old_snapshot = prior.get::<Value, _>("snapshot");
        let updated = match sqlx::query(
            r#"UPDATE patient_medications
               SET regimen_fingerprint = $2,
                   source_date = CASE
                       WHEN $3::date IS NULL THEN source_date
                       WHEN source_date IS NULL OR source_date < $3 THEN $3
                       ELSE source_date
                   END,
                   provider_id = CASE WHEN $4::bool THEN $5 ELSE provider_id END,
                   doctor_id = CASE WHEN $4::bool THEN $6 ELSE doctor_id END
               WHERE id = $1
               RETURNING (to_jsonb(patient_medications) - 'source_raw_text'
                                                        - 'source_identifiers'
                                                        - 'source_field_confidence') AS snapshot"#,
        )
        .bind(id)
        .bind(&medication.fingerprint)
        .bind(medication.source_date)
        .bind(names_prescriber)
        .bind(medication.provider_id)
        .bind(medication.doctor_id)
        .fetch_one(&mut *tx)
        .await
        {
            Ok(row) => row,
            Err(error) => {
                tracing::error!(error = %error, medication_id = %id, "backfill medication regimen fingerprint");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to persist imported medication",
                );
            }
        };
        (
            id,
            None,
            series_id,
            "deduplicated",
            Some(old_snapshot),
            updated.get::<Value, _>("snapshot"),
        )
    } else if !historical_observation
        && is_status_transition
        && !non_lifecycle_regimen_changed
        && identity_match.is_some()
    {
        let prior = identity_match.expect("identity match checked");
        let id = prior.get::<Uuid, _>("id");
        let series_id = prior.get::<Uuid, _>("medication_series_id");
        let old_value = prior.get::<Value, _>("snapshot");
        let row = match sqlx::query(
            r#"UPDATE patient_medications
                   SET status = $3, on_hold = $4,
                       hold_from = CASE WHEN $5 THEN $6 ELSE hold_from END,
                       hold_until = CASE WHEN $7 THEN $8 ELSE hold_until END,
                       hold_note = CASE WHEN $9 THEN $10 ELSE hold_note END,
                       einnahme_bis = CASE WHEN $11 THEN $12 ELSE einnahme_bis END,
                       regimen_fingerprint = $13,
                       source_date = COALESCE($14, source_date),
                       provider_id = CASE WHEN $15::bool THEN $16 ELSE provider_id END,
                       doctor_id = CASE WHEN $15::bool THEN $17 ELSE doctor_id END
                   WHERE id = $1 AND patient_id = $2 AND superseded_at IS NULL
                   RETURNING (to_jsonb(patient_medications) - 'source_raw_text'
                                                            - 'source_identifiers'
                                                            - 'source_field_confidence') AS snapshot"#,
        )
        .bind(id)
        .bind(patient_id)
        .bind(&medication.status)
        .bind(medication.on_hold)
        .bind(medication.supplied_fields.contains("hold_from"))
        .bind(&medication.hold_from)
        .bind(medication.supplied_fields.contains("hold_until"))
        .bind(&medication.hold_until)
        .bind(medication.supplied_fields.contains("hold_note"))
        .bind(&medication.hold_note)
        .bind(medication.supplied_fields.contains("einnahme_bis"))
        .bind(&medication.einnahme_bis)
        .bind(&medication.fingerprint)
        .bind(medication.source_date)
        .bind(names_prescriber)
        .bind(medication.provider_id)
        .bind(medication.doctor_id)
        .fetch_one(&mut *tx)
        .await
        {
            Ok(row) => row,
            Err(error) => {
                tracing::error!(error = %error, medication_id = %id, "apply medication status transition");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to persist imported medication",
                );
            }
        };
        (
            id,
            Some(id),
            series_id,
            "status_transition",
            Some(old_value),
            row.get::<Value, _>("snapshot"),
        )
    } else {
        let prior_id = identity_match.as_ref().map(|row| row.get::<Uuid, _>("id"));
        let prior_series = identity_match
            .as_ref()
            .map(|row| row.get::<Uuid, _>("medication_series_id"));
        let old_value = identity_match
            .as_ref()
            .map(|row| row.get::<Value, _>("snapshot"));
        let series_id = prior_series.unwrap_or_else(Uuid::new_v4);
        // A new regimen without a prescriber keeps the one known so far.
        let known = |field: &str| {
            old_value
                .as_ref()
                .filter(|_| !historical_observation)
                .and_then(|snapshot| snapshot_text(snapshot, field))
                .and_then(|id| Uuid::parse_str(&id).ok())
        };
        let (provider_id, doctor_id) = if names_prescriber {
            (medication.provider_id, medication.doctor_id)
        } else {
            (known("provider_id"), known("doctor_id"))
        };
        if !historical_observation
            && let Some(prior_id) = prior_id
                && let Err(error) = sqlx::query(
                    "UPDATE patient_medications SET superseded_at = now() WHERE id = $1 AND superseded_at IS NULL",
                )
                .bind(prior_id)
                .execute(&mut *tx)
                .await
            {
                tracing::error!(error = %error, medication_id = %prior_id, "supersede medication regimen");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to persist imported medication",
                );
            }
        let row = match sqlx::query(
                r#"INSERT INTO patient_medications (
                        patient_id, category, wirkstoff, handelsname, staerke, form,
                        dose_morgens, dose_mittags, dose_abends, dose_nachts, einheit,
                        hinweis, grund, einnahmeform, verordnet_am, einnahme_von,
                        einnahme_bis, status, apothekenpflichtig, rezeptpflichtig, btm,
                        aut_idem_sperre, abgabebeschraenkung, sonstige_vermerke,
                        on_hold, hold_from, hold_until, hold_note, sort_order,
                        source_document_id, source_import_id, source_candidate_id,
                        medication_series_id, supersedes_medication_id,
                        regimen_fingerprint, source_country, source_date, source_page, source_raw_text,
                        source_identifiers, source_field_confidence, superseded_at,
                        provider_id, doctor_id
                   ) VALUES (
                        $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11,
                        $12, $13, $14, $15, $16, $17, $18, $19, $20, $21,
                        $22, $23, $24, $25, $26, $27, $28,
                        COALESCE((SELECT max(sort_order) + 1 FROM patient_medications WHERE patient_id = $1), 0),
                        $29, $30, $31, $32, $33, $34, $35, $36, $37, $38, $39, $40, $41, $42, $43
                   )
                   RETURNING id,
                       (to_jsonb(patient_medications) - 'source_raw_text'
                                                        - 'source_identifiers'
                                                        - 'source_field_confidence') AS snapshot"#,
            )
            .bind(patient_id)
            .bind(&medication.category)
            .bind(&medication.wirkstoff)
            .bind(&medication.handelsname)
            .bind(&medication.staerke)
            .bind(&medication.form)
            .bind(&medication.dose_morgens)
            .bind(&medication.dose_mittags)
            .bind(&medication.dose_abends)
            .bind(&medication.dose_nachts)
            .bind(&medication.einheit)
            .bind(&medication.hinweis)
            .bind(&medication.grund)
            .bind(&medication.einnahmeform)
            .bind(&medication.verordnet_am)
            .bind(&medication.einnahme_von)
            .bind(&medication.einnahme_bis)
            .bind(&medication.status)
            .bind(medication.apothekenpflichtig)
            .bind(medication.rezeptpflichtig)
            .bind(medication.btm)
            .bind(medication.aut_idem_sperre)
            .bind(medication.abgabebeschraenkung)
            .bind(&medication.sonstige_vermerke)
            .bind(medication.on_hold)
            .bind(&medication.hold_from)
            .bind(&medication.hold_until)
            .bind(&medication.hold_note)
            .bind(document_id)
            .bind(import_id)
            .bind(&medication.candidate_id)
            .bind(series_id)
            .bind((!historical_observation).then_some(prior_id).flatten())
            .bind(&medication.fingerprint)
            .bind(&medication.source_country)
            .bind(medication.source_date)
            .bind(medication.source_page)
            .bind(&medication.source_raw_text)
            .bind(&medication.source_identifiers)
            .bind(&medication.source_field_confidence)
            .bind(historical_observation.then(chrono::Utc::now))
            .bind(provider_id)
            .bind(doctor_id)
            .fetch_one(&mut *tx)
            .await
            {
                Ok(row) => row,
                Err(error) => {
                    tracing::error!(error = %error, patient_id = %patient_id, "insert imported medication regimen");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to persist imported medication",
                    );
                }
            };
        if !historical_observation
            && let Some(prior_id) = prior_id
            && let Err(error) = sqlx::query(
                "UPDATE patient_medications successor
                 SET note = prior.note, note_visible_to_patient = prior.note_visible_to_patient
                 FROM patient_medications prior
                 WHERE successor.id = $1 AND prior.id = $2",
            )
            .bind(row.get::<Uuid, _>("id"))
            .bind(prior_id)
            .execute(&mut *tx)
            .await
        {
            tracing::error!(error = %error, medication_id = %prior_id, "carry medication note to the new regimen");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to persist imported medication",
            );
        }
        (
            row.get::<Uuid, _>("id"),
            prior_id,
            series_id,
            if historical_observation {
                "historical_observation"
            } else if prior_id.is_some() {
                "regimen_changed"
            } else {
                "created"
            },
            old_value,
            row.get::<Value, _>("snapshot"),
        )
    };

    if let Err(error) = sqlx::query(
        r#"INSERT INTO patient_medication_import_history (
                patient_id, patient_medication_id, prior_medication_id, event_type,
                medication_series_id, regimen_fingerprint, review_fingerprint, source_document_id, source_import_id,
                source_candidate_id, source_country, source_date, source_page, source_raw_text,
                source_identifiers, source_field_confidence, old_value, new_value, reviewed_by
           ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19)"#,
    )
    .bind(patient_id)
    .bind(medication_id)
    .bind(prior_medication_id)
    .bind(event_type)
    .bind(medication_series_id)
    .bind(&medication.fingerprint)
    .bind(&medication.review_fingerprint)
    .bind(document_id)
    .bind(import_id)
    .bind(&medication.candidate_id)
    .bind(&medication.source_country)
    .bind(medication.source_date)
    .bind(medication.source_page)
    .bind(&medication.source_raw_text)
    .bind(&medication.source_identifiers)
    .bind(&medication.source_field_confidence)
    .bind(old_value)
    .bind(new_value)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, import_id = %import_id, "record medication import history");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to persist imported medication",
        );
    }

    let match_candidate_count = match attach_country_aware_drug_candidates(
        &mut tx,
        medication_id,
        &medication,
        auth.user_id,
    )
    .await
    {
        Ok(count) => count,
        Err(error) => {
            tracing::error!(error = %error, medication_id = %medication_id, "attach OCR drug candidates");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to persist imported medication",
            );
        }
    };

    let new_section = match medication_section_snapshot(&mut tx, patient_id).await {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_id, "snapshot medications after OCR import");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to persist imported medication",
            );
        }
    };
    if old_section != new_section
        && let Err(error) = sqlx::query(
            r#"INSERT INTO patient_clinical_versions
                   (patient_id, changed_by, section, old_value, new_value)
               VALUES ($1, $2, 'medications', $3, $4)"#,
        )
        .bind(patient_id)
        .bind(auth.user_id)
        .bind(old_section)
        .bind(new_section)
        .execute(&mut *tx)
        .await
    {
        tracing::error!(error = %error, patient_id = %patient_id, "version imported medication");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to persist imported medication",
        );
    }
    if let Err(error) = sqlx::query(
        r#"UPDATE patients
           SET last_clinical_update_at = now(),
               clinical_retention_until = GREATEST(
                   COALESCE(clinical_retention_until, now()),
                   now() + interval '30 years'
               )
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, patient_id = %patient_id, "retain imported medication history");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to persist imported medication",
        );
    }
    let med_audit = audit::domain_event(
        "clinical_document_medication_persisted",
        Some(auth.user_id),
        "patient",
        Some(patient_id),
        json!({
            "medication_id": medication_id,
            "import_id": import_id,
            "candidate_id": medication.candidate_id,
            "action": event_type,
            "source_country": medication.source_country,
            "source_date": medication.source_date,
            "match_candidate_count": match_candidate_count,
        }),
    );
    if let Err(error) = audit::write_in_transaction(&mut tx, &med_audit).await {
        tracing::error!(error = %error, import_id = %import_id, "audit imported medication");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to persist imported medication",
        );
    }
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, import_id = %import_id, "commit imported medication");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to persist imported medication",
        );
    }
    realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.clinical_updated",
        patient_id,
        json!({ "section": "medications", "action": event_type, "medication_id": medication_id }),
    )
    .await;

    Json(json!({
        "ok": true,
        "id": medication_id,
        "action": event_type,
        "idempotent": false,
        "supersedes_medication_id": prior_medication_id,
        "medication_series_id": medication_series_id,
        "regimen_fingerprint": medication.fingerprint,
        "source_date": medication.source_date,
        "match_candidate_count": match_candidate_count,
    }))
    .into_response()
}

pub(super) async fn list_medication_import_history<D: ClinicalDocumentImportsDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    Query(query): Query<MedicationHistoryQuery>,
    deps: D,
) -> axum::response::Response {
    if let Err(response) = ensure_access(&deps, &state, &auth, patient_id).await {
        return response;
    }
    let limit = query.limit.unwrap_or(100);
    let offset = query.offset.unwrap_or(0);
    if !(1..=200).contains(&limit) || offset < 0 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Medication history limit must be 1..200 and offset must be non-negative",
        );
    }
    let total = match sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM patient_medication_import_history WHERE patient_id = $1",
    )
    .bind(patient_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(total) => total,
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_id, "count medication import history");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load medication import history",
            );
        }
    };
    match sqlx::query(
        r#"SELECT h.id, h.patient_medication_id, h.prior_medication_id,
                  h.medication_series_id, h.event_type,
                  h.regimen_fingerprint, h.source_document_id, h.source_import_id,
                  h.source_candidate_id, h.source_country, h.source_date, h.source_page,
                  h.source_raw_text, h.source_identifiers, h.source_field_confidence,
                  h.old_value, h.new_value, h.reviewed_by, h.created_at,
                  d.original_filename AS source_document_name,
                  u.name AS reviewed_by_name
           FROM patient_medication_import_history h
           LEFT JOIN documents d ON d.id = h.source_document_id
           LEFT JOIN users u ON u.id = h.reviewed_by
           WHERE h.patient_id = $1
           ORDER BY h.source_date DESC NULLS LAST, h.created_at DESC
           LIMIT $2 OFFSET $3"#,
    )
    .bind(patient_id)
    .bind(limit)
    .bind(offset)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => Json(json!({
            "items": rows.iter().map(|row| json!({
                "id": row.get::<Uuid, _>("id"),
                "patient_medication_id": row.get::<Option<Uuid>, _>("patient_medication_id"),
                "prior_medication_id": row.get::<Option<Uuid>, _>("prior_medication_id"),
                "medication_series_id": row.get::<Uuid, _>("medication_series_id"),
                "event_type": row.get::<String, _>("event_type"),
                "regimen_fingerprint": row.get::<String, _>("regimen_fingerprint"),
                "source_document_id": row.get::<Option<Uuid>, _>("source_document_id"),
                "source_document_name": row.get::<Option<String>, _>("source_document_name"),
                "source_import_id": row.get::<Uuid, _>("source_import_id"),
                "source_candidate_id": row.get::<String, _>("source_candidate_id"),
                "source_country": row.get::<Option<String>, _>("source_country"),
                "source_date": row.get::<Option<chrono::NaiveDate>, _>("source_date"),
                "source_page": row.get::<Option<i32>, _>("source_page"),
                "source_raw_text": row.get::<Option<String>, _>("source_raw_text"),
                "source_identifiers": row.get::<Value, _>("source_identifiers"),
                "source_field_confidence": row.get::<Value, _>("source_field_confidence"),
                "old_value": row.get::<Option<Value>, _>("old_value"),
                "new_value": row.get::<Value, _>("new_value"),
                "reviewed_by": row.get::<Option<Uuid>, _>("reviewed_by"),
                "reviewed_by_name": row.get::<Option<String>, _>("reviewed_by_name"),
                "created_at": row.get::<chrono::DateTime<chrono::Utc>, _>("created_at"),
            })).collect::<Vec<_>>(),
            "total": total,
            "limit": limit,
            "offset": offset,
        }))
        .into_response(),
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_id, "list medication import history");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load medication import history",
            )
        }
    }
}
