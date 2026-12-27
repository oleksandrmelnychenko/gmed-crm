use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CreatePatientVitalMeasurementRequest {
    pub(super) measured_at: String,
    pub(super) bp_systolic: Option<f64>,
    pub(super) bp_diastolic: Option<f64>,
    pub(super) heart_rate: Option<i32>,
    pub(super) temperature_c: Option<f64>,
    pub(super) oxygen_saturation: Option<f64>,
    pub(super) respiratory_rate: Option<i32>,
    pub(super) weight_kg: Option<f64>,
    pub(super) height_cm: Option<f64>,
    pub(super) bmi: Option<f64>,
    pub(super) glucose_mmol: Option<f64>,
    pub(super) steps: Option<i32>,
    pub(super) sleep_hours: Option<f64>,
    pub(super) waist_cm: Option<f64>,
    pub(super) notes: Option<String>,
    pub(super) source_country: Option<String>,
    pub(super) source_import_id: Option<Uuid>,
    pub(super) source_candidate_id: Option<String>,
    pub(super) source_page: Option<i32>,
}

pub(crate) struct NormalizedPatientVitalMeasurement {
    pub(super) measured_at: chrono::DateTime<chrono::Utc>,
    pub(super) measured_at_precision: &'static str,
    pub(super) bp_systolic: Option<f64>,
    pub(super) bp_diastolic: Option<f64>,
    pub(super) heart_rate: Option<i32>,
    pub(super) temperature_c: Option<f64>,
    pub(super) oxygen_saturation: Option<f64>,
    pub(super) respiratory_rate: Option<i32>,
    pub(super) weight_kg: Option<f64>,
    pub(super) height_cm: Option<f64>,
    pub(super) bmi: Option<f64>,
    pub(super) glucose_mmol: Option<f64>,
    pub(super) steps: Option<i32>,
    pub(super) sleep_hours: Option<f64>,
    pub(super) waist_cm: Option<f64>,
    pub(super) notes: Option<String>,
    pub(crate) source_country: Option<String>,
    pub(crate) source_import_id: Option<Uuid>,
    pub(crate) source_candidate_id: Option<String>,
    pub(super) source_page: Option<i32>,
}

#[allow(clippy::result_large_err)]
pub(crate) fn normalize_patient_vital_measurement_payload(
    raw_body: &Value,
) -> Result<NormalizedPatientVitalMeasurement, axum::response::Response> {
    let body = serde_json::from_value::<CreatePatientVitalMeasurementRequest>(raw_body.clone())
        .map_err(|_| {
            err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid vital measurement payload",
            )
        })?;
    let measured_at = parse_vital_measurement_timestamp(&body.measured_at)?;
    let measured_at_precision =
        if chrono::NaiveDate::parse_from_str(body.measured_at.trim(), "%Y-%m-%d").is_ok() {
            "date"
        } else {
            "datetime"
        };
    let bp_systolic = validate_optional_float_range("bp_systolic", body.bp_systolic, 40.0, 300.0)?;
    let bp_diastolic =
        validate_optional_float_range("bp_diastolic", body.bp_diastolic, 20.0, 200.0)?;
    let heart_rate = validate_optional_int_range("heart_rate", body.heart_rate, 20, 300)?;
    let temperature_c =
        validate_optional_float_range("temperature_c", body.temperature_c, 25.0, 45.0)?;
    let oxygen_saturation =
        validate_optional_float_range("oxygen_saturation", body.oxygen_saturation, 20.0, 100.0)?;
    let respiratory_rate =
        validate_optional_int_range("respiratory_rate", body.respiratory_rate, 3, 80)?;
    let weight_kg = validate_optional_float_range("weight_kg", body.weight_kg, 1.0, 500.0)?;
    let height_cm = validate_optional_float_range("height_cm", body.height_cm, 20.0, 250.0)?;
    // The limits of the patient's own entry (`me_measurements`).
    let glucose_mmol = validate_optional_float_range("glucose_mmol", body.glucose_mmol, 1.0, 60.0)?;
    let steps = validate_optional_int_range("steps", body.steps, 0, 200_000)?;
    let sleep_hours = validate_optional_float_range("sleep_hours", body.sleep_hours, 0.0, 24.0)?;
    let waist_cm = validate_optional_float_range("waist_cm", body.waist_cm, 20.0, 300.0)?;
    let provided_bmi = validate_optional_float_range("bmi", body.bmi, 5.0, 100.0)?;
    let notes = normalize_optional_text(body.notes, "notes", 2000)?;
    let source_candidate_id =
        normalize_optional_text(body.source_candidate_id, "source_candidate_id", 128)?;

    if bp_systolic.is_some() ^ bp_diastolic.is_some() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Both bp_systolic and bp_diastolic are required together",
        ));
    }
    if matches!(
        (bp_systolic, bp_diastolic),
        (Some(systolic), Some(diastolic)) if systolic <= diastolic
    ) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "bp_systolic must be greater than bp_diastolic",
        ));
    }

    let calculated_bmi = match (weight_kg, height_cm) {
        (Some(weight), Some(height_cm)) => {
            let height_m = height_cm / 100.0;
            (height_m > 0.0).then(|| ((weight / (height_m * height_m)) * 10.0).round() / 10.0)
        }
        _ => None,
    };
    if matches!(
        (provided_bmi, calculated_bmi),
        (Some(provided), Some(calculated)) if (provided - calculated).abs() > 0.5
    ) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "bmi conflicts with weight_kg and height_cm",
        ));
    }
    let bmi = provided_bmi.or(calculated_bmi);

    if bp_systolic.is_none()
        && bp_diastolic.is_none()
        && heart_rate.is_none()
        && temperature_c.is_none()
        && oxygen_saturation.is_none()
        && respiratory_rate.is_none()
        && weight_kg.is_none()
        && height_cm.is_none()
        && bmi.is_none()
        && glucose_mmol.is_none()
        && steps.is_none()
        && sleep_hours.is_none()
        && waist_cm.is_none()
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "At least one vital measurement is required",
        ));
    }

    if body.source_page.is_some_and(|page| page <= 0) {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid source_page"));
    }
    let source_country = match body.source_country {
        Some(value) => {
            let normalized = value.trim();
            if normalized != value
                || normalized.len() != 2
                || !normalized.bytes().all(|byte| byte.is_ascii_uppercase())
                || !is_iso_country_code(normalized)
            {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Invalid source_country",
                ));
            }
            Some(normalized.to_string())
        }
        None => None,
    };
    if body.source_import_id.is_some() != source_candidate_id.is_some() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "source_import_id and source_candidate_id are required together",
        ));
    }
    if body.source_import_id.is_some()
        && measured_at_precision == "datetime"
        && chrono::DateTime::parse_from_rfc3339(body.measured_at.trim()).is_err()
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Imported vital measured_at must be a date or include an explicit timezone offset",
        ));
    }

    Ok(NormalizedPatientVitalMeasurement {
        measured_at,
        measured_at_precision,
        bp_systolic,
        bp_diastolic,
        heart_rate,
        temperature_c,
        oxygen_saturation,
        respiratory_rate,
        weight_kg,
        height_cm,
        bmi,
        glucose_mmol,
        steps,
        sleep_hours,
        waist_cm,
        notes,
        source_country,
        source_import_id: body.source_import_id,
        source_candidate_id,
        source_page: body.source_page,
    })
}

pub(super) async fn list_patient_vitals(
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
        r#"SELECT vm.id,
                  vm.measured_at,
                  vm.measured_at_precision,
                  vm.bp_systolic,
                  vm.bp_diastolic,
                  vm.heart_rate,
                  vm.temperature_c,
                  vm.oxygen_saturation,
                  vm.respiratory_rate,
                  vm.weight_kg,
                  vm.height_cm,
                  vm.bmi,
                  vm.glucose_mmol,
                  vm.steps,
                  vm.sleep_hours,
                  vm.waist_cm,
                  vm.notes,
                  vm.source_country,
                  vm.source_document_id,
                  vm.source_import_id,
                  vm.source_candidate_id,
                  vm.source_page,
                  vm.recorded_by,
                  vm.created_at,
                  u.name AS recorded_by_name,
                  COALESCE(d.original_filename, d.auto_name) AS source_document_name
           FROM patient_vital_measurements vm
           LEFT JOIN users u ON u.id = vm.recorded_by
           LEFT JOIN documents d ON d.id = vm.source_document_id
           WHERE vm.patient_id = $1
           ORDER BY vm.measured_at DESC, vm.created_at DESC"#,
    )
    .bind(patient_uuid)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to load patient vitals");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient vitals",
        )
    })?;

    let items = rows
        .into_iter()
        .map(|row| {
            json!({
                "id": row.get::<Uuid, _>("id"),
                "measured_at": row.get::<chrono::DateTime<chrono::Utc>, _>("measured_at").to_rfc3339(),
                "measured_at_precision": row.get::<String, _>("measured_at_precision"),
                "bp_systolic": row.get::<Option<f64>, _>("bp_systolic"),
                "bp_diastolic": row.get::<Option<f64>, _>("bp_diastolic"),
                "heart_rate": row.get::<Option<i32>, _>("heart_rate"),
                "temperature_c": row.get::<Option<f64>, _>("temperature_c"),
                "oxygen_saturation": row.get::<Option<f64>, _>("oxygen_saturation"),
                "respiratory_rate": row.get::<Option<i32>, _>("respiratory_rate"),
                "weight_kg": row.get::<Option<f64>, _>("weight_kg"),
                "height_cm": row.get::<Option<f64>, _>("height_cm"),
                "bmi": row.get::<Option<f64>, _>("bmi"),
                "glucose_mmol": row.get::<Option<f64>, _>("glucose_mmol"),
                "steps": row.get::<Option<i32>, _>("steps"),
                "sleep_hours": row.get::<Option<f64>, _>("sleep_hours"),
                "waist_cm": row.get::<Option<f64>, _>("waist_cm"),
                "notes": row.get::<Option<String>, _>("notes"),
                "source_country": row.get::<Option<String>, _>("source_country"),
                "source_document_id": row.get::<Option<Uuid>, _>("source_document_id"),
                "source_document_name": row.get::<Option<String>, _>("source_document_name"),
                "source_import_id": row.get::<Option<Uuid>, _>("source_import_id"),
                "source_candidate_id": row.get::<Option<String>, _>("source_candidate_id"),
                "source_page": row.get::<Option<i32>, _>("source_page"),
                "recorded_by": row.get::<Option<Uuid>, _>("recorded_by"),
                "recorded_by_name": row.get::<Option<String>, _>("recorded_by_name"),
                "created_at": row.get::<chrono::DateTime<chrono::Utc>, _>("created_at").to_rfc3339(),
            })
        })
        .collect::<Vec<_>>();
    let count = items.len();
    // What the patient measured at home: apart from the record, read only.
    let patient_entries =
        crate::routes::me_measurements::export_self_measurements(&state.db, patient_uuid)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to load own measurements of the patient");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load patient vitals",
                )
            })?;

    Ok(Json(json!({
        "items": items,
        "count": count,
        "patient_entries": patient_entries,
    })))
}

pub(super) async fn create_patient_vital_measurement(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Json(raw_body): Json<Value>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }

    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }

    let vital = match normalize_patient_vital_measurement_payload(&raw_body) {
        Ok(vital) => vital,
        Err(response) => return response,
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_uuid, "Failed to begin vital measurement transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to record patient vitals",
            );
        }
    };
    let source_document_id = if let Some(import_id) = vital.source_import_id {
        let import = match sqlx::query(
            r#"SELECT document_id, status, prepared_source_country, reviewed_draft,
                      prepared_candidate_payloads, prepared_identity_gate_version
               FROM clinical_document_imports
               WHERE id = $1 AND patient_id = $2 AND status IN ('applying', 'applied')
                 AND deleted_at IS NULL
               FOR UPDATE"#,
        )
        .bind(import_id)
        .bind(patient_uuid)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(Some(import)) => import,
            Ok(None) => {
                return err(
                    StatusCode::CONFLICT,
                    "Clinical import must be prepared before vital persistence",
                );
            }
            Err(error) => {
                tracing::error!(error = %error, import_id = %import_id, "Failed to validate vital import provenance");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to record patient vitals",
                );
            }
        };
        if import.get::<i16, _>("prepared_identity_gate_version") < 1 {
            return err(
                StatusCode::CONFLICT,
                "Clinical import identity gate must be completed before vital persistence",
            );
        }
        let candidate_id = vital.source_candidate_id.as_deref().unwrap_or_default();
        let selected = import
            .get::<Option<Value>, _>("reviewed_draft")
            .and_then(|draft| draft.get("candidates").and_then(Value::as_array).cloned())
            .is_some_and(|candidates| {
                candidates.iter().any(|candidate| {
                    candidate.get("id").and_then(Value::as_str) == Some(candidate_id)
                        && candidate.get("target").and_then(Value::as_str) == Some("vital")
                        && candidate.get("selected").and_then(Value::as_bool) == Some(true)
                })
            });
        if !selected {
            return err(
                StatusCode::CONFLICT,
                "Vital candidate is not selected in the prepared review",
            );
        }
        if import
            .get::<Option<String>, _>("prepared_source_country")
            .as_deref()
            != vital.source_country.as_deref()
        {
            return err(
                StatusCode::CONFLICT,
                "Vital source_country differs from the prepared import country",
            );
        }
        if import
            .get::<Value, _>("prepared_candidate_payloads")
            .get(candidate_id)
            != Some(&raw_body)
        {
            return err(
                StatusCode::CONFLICT,
                "Vital payload differs from the immutable prepared candidate payload",
            );
        }
        if import.get::<String, _>("status") == "applied" {
            let persisted = match sqlx::query(
                r#"SELECT id, created_at FROM patient_vital_measurements
                   WHERE patient_id = $1 AND source_import_id = $2
                     AND source_candidate_id = $3"#,
            )
            .bind(patient_uuid)
            .bind(import_id)
            .bind(candidate_id)
            .fetch_optional(&mut *tx)
            .await
            {
                Ok(persisted) => persisted,
                Err(error) => {
                    tracing::error!(error = %error, import_id = %import_id, candidate_id = %candidate_id, "Failed to validate idempotent vital retry");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to record patient vitals",
                    );
                }
            };
            let Some(persisted) = persisted else {
                return err(
                    StatusCode::CONFLICT,
                    "Applied vital candidate has no persisted measurement",
                );
            };
            // The row may have been corrected since: a retry does not compare it.
            return Json(json!({
                "id": persisted.get::<Uuid, _>("id"),
                "created_at": persisted.get::<chrono::DateTime<chrono::Utc>, _>("created_at").to_rfc3339(),
                "ok": true,
                "idempotent": true,
            }))
            .into_response();
        }
        Some(import.get::<Uuid, _>("document_id"))
    } else {
        None
    };

    let row = match sqlx::query(
        r#"INSERT INTO patient_vital_measurements (
                patient_id, measured_at, bp_systolic, bp_diastolic, heart_rate,
                temperature_c, oxygen_saturation, respiratory_rate,
                weight_kg, height_cm, bmi, notes, source_country, source_document_id,
                source_import_id, source_candidate_id, source_page, recorded_by,
                measured_at_precision, glucose_mmol, steps, sleep_hours, waist_cm
           ) VALUES (
                $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13,
                $14, $15, $16, $17, $18, $19, $20, $21, $22, $23
           )
           ON CONFLICT (source_import_id, source_candidate_id)
             WHERE source_import_id IS NOT NULL AND source_candidate_id IS NOT NULL
           DO UPDATE SET updated_at = patient_vital_measurements.updated_at
             WHERE (
                 patient_vital_measurements.patient_id,
                 patient_vital_measurements.measured_at,
                 patient_vital_measurements.bp_systolic,
                 patient_vital_measurements.bp_diastolic,
                 patient_vital_measurements.heart_rate,
                 patient_vital_measurements.temperature_c,
                 patient_vital_measurements.oxygen_saturation,
                 patient_vital_measurements.respiratory_rate,
                 patient_vital_measurements.weight_kg,
                 patient_vital_measurements.height_cm,
                 patient_vital_measurements.bmi,
                 patient_vital_measurements.glucose_mmol,
                 patient_vital_measurements.steps,
                 patient_vital_measurements.sleep_hours,
                 patient_vital_measurements.waist_cm,
                 patient_vital_measurements.notes,
                 patient_vital_measurements.source_country,
                 patient_vital_measurements.source_document_id,
                 patient_vital_measurements.source_page,
                 patient_vital_measurements.measured_at_precision
             ) IS NOT DISTINCT FROM (
                 EXCLUDED.patient_id,
                 EXCLUDED.measured_at,
                 EXCLUDED.bp_systolic,
                 EXCLUDED.bp_diastolic,
                 EXCLUDED.heart_rate,
                 EXCLUDED.temperature_c,
                 EXCLUDED.oxygen_saturation,
                 EXCLUDED.respiratory_rate,
                 EXCLUDED.weight_kg,
                 EXCLUDED.height_cm,
                 EXCLUDED.bmi,
                 EXCLUDED.glucose_mmol,
                 EXCLUDED.steps,
                 EXCLUDED.sleep_hours,
                 EXCLUDED.waist_cm,
                 EXCLUDED.notes,
                 EXCLUDED.source_country,
                 EXCLUDED.source_document_id,
                 EXCLUDED.source_page,
                 EXCLUDED.measured_at_precision
             )
           RETURNING id, created_at, (xmax = 0) AS inserted"#,
    )
    .bind(patient_uuid)
    .bind(vital.measured_at)
    .bind(vital.bp_systolic)
    .bind(vital.bp_diastolic)
    .bind(vital.heart_rate)
    .bind(vital.temperature_c)
    .bind(vital.oxygen_saturation)
    .bind(vital.respiratory_rate)
    .bind(vital.weight_kg)
    .bind(vital.height_cm)
    .bind(vital.bmi)
    .bind(&vital.notes)
    .bind(&vital.source_country)
    .bind(source_document_id)
    .bind(vital.source_import_id)
    .bind(&vital.source_candidate_id)
    .bind(vital.source_page)
    .bind(auth.user_id)
    .bind(vital.measured_at_precision)
    .bind(vital.glucose_mmol)
    .bind(vital.steps)
    .bind(vital.sleep_hours)
    .bind(vital.waist_cm)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return err(
                StatusCode::CONFLICT,
                "This prepared vital candidate was already persisted with different reviewed fields",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to record patient vitals");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to record patient vitals",
            );
        }
    };
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, patient_id = %patient_uuid, "Failed to commit vital measurement transaction");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to record patient vitals",
        );
    }

    let measurement_id = row.get::<Uuid, _>("id");
    let idempotent = !row.get::<bool, _>("inserted");

    if !idempotent {
        state.audit_sender.try_send(audit::domain_event(
            "record_patient_vitals",
            Some(auth.user_id),
            "patient",
            Some(patient_uuid),
            json!({
                "measurement_id": measurement_id,
                "measured_at": vital.measured_at.to_rfc3339(),
                "measured_at_precision": vital.measured_at_precision,
                "source_import_id": vital.source_import_id,
                "source_candidate_id": vital.source_candidate_id,
                "has_blood_pressure": vital.bp_systolic.is_some(),
                "has_heart_rate": vital.heart_rate.is_some(),
                "has_temperature": vital.temperature_c.is_some(),
                "has_oxygen_saturation": vital.oxygen_saturation.is_some(),
                "has_respiratory_rate": vital.respiratory_rate.is_some(),
                "has_weight": vital.weight_kg.is_some(),
                "has_height": vital.height_cm.is_some(),
                "has_glucose": vital.glucose_mmol.is_some(),
                "has_steps": vital.steps.is_some(),
                "has_sleep": vital.sleep_hours.is_some(),
                "has_waist": vital.waist_cm.is_some(),
                "has_notes": vital.notes.is_some(),
            }),
        ));
        crate::realtime::publish_patient_event(
            &state,
            Some(auth.user_id),
            "patient.clinical_updated",
            patient_uuid,
            json!({ "section": "vitals", "action": "upsert", "vital_measurement_id": measurement_id }),
        )
        .await;
    }

    Json(json!({
        "id": measurement_id,
        "created_at": row.get::<chrono::DateTime<chrono::Utc>, _>("created_at").to_rfc3339(),
        "ok": true,
        "idempotent": idempotent,
    }))
    .into_response()
}

pub(super) async fn update_patient_vital_measurement(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Extension(audit_context): Extension<audit::AuditContext>,
    Path((patient_uuid, measurement_uuid)): Path<(Uuid, Uuid)>,
    Json(raw_body): Json<Value>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }

    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }

    let vital = match normalize_patient_vital_measurement_payload(&raw_body) {
        Ok(vital) => vital,
        Err(response) => return response,
    };
    if vital.source_country.is_some()
        || vital.source_import_id.is_some()
        || vital.source_candidate_id.is_some()
        || vital.source_page.is_some()
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Vital measurement provenance cannot be changed",
        );
    }
    let update_failed = |error: sqlx::Error, step: &str| {
        tracing::error!(error = %error, patient_id = %patient_uuid, measurement_id = %measurement_uuid, step, "Failed to update patient vitals");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update patient vitals",
        )
    };
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => return update_failed(error, "begin"),
    };
    let previous = match sqlx::query(
        r#"SELECT to_jsonb(vm) AS measurement, vm.source_import_id
           FROM patient_vital_measurements vm
           WHERE vm.id = $1 AND vm.patient_id = $2
           FOR UPDATE"#,
    )
    .bind(measurement_uuid)
    .bind(patient_uuid)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Vital measurement not found"),
        Err(error) => return update_failed(error, "lock"),
    };
    // What came from a document can be corrected, as a lab result can: where it
    // came from stays, and the import must be through with its own checks.
    if let Some(import_id) = previous.get::<Option<Uuid>, _>("source_import_id") {
        let import_status = match sqlx::query_scalar::<_, String>(
            r#"SELECT status FROM clinical_document_imports
               WHERE id = $1 AND patient_id = $2
               FOR SHARE"#,
        )
        .bind(import_id)
        .bind(patient_uuid)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(status) => status,
            Err(error) => return update_failed(error, "import status"),
        };
        if !matches!(import_status.as_deref(), Some("applied" | "abandoned")) {
            return err(
                StatusCode::CONFLICT,
                "Imported vital measurements can only be corrected after the clinical import is applied",
            );
        }
    }

    let updated = match sqlx::query_scalar::<_, Value>(
        r#"UPDATE patient_vital_measurements
           SET measured_at = $1,
               bp_systolic = $2,
               bp_diastolic = $3,
               heart_rate = $4,
               temperature_c = $5,
               oxygen_saturation = $6,
               respiratory_rate = $7,
               weight_kg = $8,
               height_cm = $9,
               bmi = $10,
               notes = $11,
               measured_at_precision = $12,
               glucose_mmol = $13,
               steps = $14,
               sleep_hours = $15,
               waist_cm = $16,
               updated_at = now()
           WHERE id = $17 AND patient_id = $18
           RETURNING to_jsonb(patient_vital_measurements)"#,
    )
    .bind(vital.measured_at)
    .bind(vital.bp_systolic)
    .bind(vital.bp_diastolic)
    .bind(vital.heart_rate)
    .bind(vital.temperature_c)
    .bind(vital.oxygen_saturation)
    .bind(vital.respiratory_rate)
    .bind(vital.weight_kg)
    .bind(vital.height_cm)
    .bind(vital.bmi)
    .bind(&vital.notes)
    .bind(vital.measured_at_precision)
    .bind(vital.glucose_mmol)
    .bind(vital.steps)
    .bind(vital.sleep_hours)
    .bind(vital.waist_cm)
    .bind(measurement_uuid)
    .bind(patient_uuid)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(updated) => updated,
        Err(error) => return update_failed(error, "update"),
    };
    if let Err(error) = tx.commit().await {
        return update_failed(error, "commit");
    }

    audit_context.set_entity("patient_vital_measurement", measurement_uuid);
    audit_context.set_action("correct_patient_vital_measurement");
    audit_context.set_old_value(previous.get::<Value, _>("measurement"));
    audit_context.set_new_value(updated);
    audit_context.set_context(json!({ "patient_id": patient_uuid }));

    state.audit_sender.try_send(audit::domain_event(
        "update_patient_vitals",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "measurement_id": measurement_uuid,
            "measured_at": vital.measured_at.to_rfc3339(),
            "has_blood_pressure": vital.bp_systolic.is_some(),
            "has_heart_rate": vital.heart_rate.is_some(),
            "has_temperature": vital.temperature_c.is_some(),
            "has_oxygen_saturation": vital.oxygen_saturation.is_some(),
            "has_respiratory_rate": vital.respiratory_rate.is_some(),
            "has_weight": vital.weight_kg.is_some(),
            "has_height": vital.height_cm.is_some(),
            "has_glucose": vital.glucose_mmol.is_some(),
            "has_steps": vital.steps.is_some(),
            "has_sleep": vital.sleep_hours.is_some(),
            "has_waist": vital.waist_cm.is_some(),
            "has_notes": vital.notes.is_some(),
        }),
    ));

    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.clinical_updated",
        patient_uuid,
        json!({ "section": "vitals", "action": "upsert", "vital_measurement_id": measurement_uuid }),
    )
    .await;

    Json(json!({
        "id": measurement_uuid,
        "ok": true,
    }))
    .into_response()
}

pub(super) async fn delete_patient_vital_measurement(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_uuid, measurement_uuid)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }

    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }

    let imported = match sqlx::query_scalar::<_, bool>(
        r#"SELECT source_candidate_id IS NOT NULL
           FROM patient_vital_measurements
           WHERE id = $1 AND patient_id = $2"#,
    )
    .bind(measurement_uuid)
    .bind(patient_uuid)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(imported)) => imported,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Vital measurement not found"),
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_uuid, measurement_id = %measurement_uuid, "Failed to inspect patient vitals provenance");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete patient vitals",
            );
        }
    };
    if imported {
        return err(
            StatusCode::CONFLICT,
            "Imported vital measurements are immutable",
        );
    }

    let deleted = match sqlx::query(
        r#"DELETE FROM patient_vital_measurements
           WHERE id = $1 AND patient_id = $2 AND source_candidate_id IS NULL
           RETURNING measured_at"#,
    )
    .bind(measurement_uuid)
    .bind(patient_uuid)
    .fetch_optional(&state.db)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, measurement_id = %measurement_uuid, "Failed to delete patient vitals");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete patient vitals",
            );
        }
    };

    let Some(deleted) = deleted else {
        return err(StatusCode::NOT_FOUND, "Vital measurement not found");
    };
    let measured_at = deleted
        .get::<chrono::DateTime<chrono::Utc>, _>("measured_at")
        .to_rfc3339();

    state.audit_sender.try_send(audit::domain_event(
        "delete_patient_vitals",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "measurement_id": measurement_uuid,
            "measured_at": measured_at,
        }),
    ));
    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.clinical_updated",
        patient_uuid,
        json!({
            "section": "vitals",
            "action": "delete",
            "measurement_id": measurement_uuid,
        }),
    )
    .await;

    Json(json!({
        "id": measurement_uuid,
        "ok": true,
    }))
    .into_response()
}

#[allow(clippy::result_large_err)]
pub(super) fn parse_vital_measurement_timestamp(
    value: &str,
) -> Result<chrono::DateTime<chrono::Utc>, axum::response::Response> {
    parse_clinical_timestamp(value, "measured_at")
}

#[allow(clippy::result_large_err)]
pub(super) fn parse_clinical_timestamp(
    value: &str,
    field_name: &str,
) -> Result<chrono::DateTime<chrono::Utc>, axum::response::Response> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{field_name} required"),
        ));
    }

    chrono::DateTime::parse_from_rfc3339(trimmed)
        .map(|value| value.with_timezone(&chrono::Utc))
        .or_else(|_| {
            chrono::NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M")
                .map(crate::app_time::from_local)
        })
        .or_else(|_| {
            chrono::NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S")
                .map(crate::app_time::from_local)
        })
        .or_else(|_| {
            chrono::NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S%.f")
                .map(crate::app_time::from_local)
        })
        .or_else(|_| {
            chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
                .map(|value| {
                    value
                        .and_hms_opt(0, 0, 0)
                        .expect("midnight is a valid time")
                })
                .map(|value| value.and_utc())
        })
        .map_err(|_| {
            err(
                StatusCode::UNPROCESSABLE_ENTITY,
                &format!("Invalid {field_name} format"),
            )
        })
}

#[allow(clippy::result_large_err)]
pub(super) fn validate_optional_positive_float(
    field_name: &str,
    value: Option<f64>,
) -> Result<Option<f64>, axum::response::Response> {
    match value {
        Some(value) if !value.is_finite() || value <= 0.0 => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{field_name} must be a positive number"),
        )),
        other => Ok(other),
    }
}

#[allow(clippy::result_large_err)]
pub(super) fn validate_optional_float_range(
    field_name: &str,
    value: Option<f64>,
    minimum: f64,
    maximum: f64,
) -> Result<Option<f64>, axum::response::Response> {
    match value {
        Some(value) if !value.is_finite() || value < minimum || value > maximum => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{field_name} must be between {minimum} and {maximum}"),
        )),
        other => Ok(other),
    }
}

#[allow(clippy::result_large_err)]
pub(super) fn validate_optional_int_range(
    field_name: &str,
    value: Option<i32>,
    minimum: i32,
    maximum: i32,
) -> Result<Option<i32>, axum::response::Response> {
    match value {
        Some(value) if value < minimum || value > maximum => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{field_name} must be between {minimum} and {maximum}"),
        )),
        other => Ok(other),
    }
}

#[allow(clippy::result_large_err)]
pub(super) fn validate_nonnegative_float(
    field_name: &str,
    value: f64,
) -> Result<f64, axum::response::Response> {
    if !value.is_finite() || value < 0.0 {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{field_name} must be a non-negative number"),
        ));
    }
    Ok(value)
}
