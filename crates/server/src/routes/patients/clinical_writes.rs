use super::*;

pub(super) async fn save_patient_diagnoses(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Query(query): Query<PatientClinicalSaveQuery>,
    Json(body): Json<PatientClinicalItems<PatientDiagnosisInput>>,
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
            tracing::error!(error = %e, "begin patient diagnoses tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    match guard_clinical_edit(
        &mut tx,
        &query,
        patient_uuid,
        auth.user_id,
        "diagnoses",
        &body,
    )
    .await
    {
        Ok(true) => {}
        Ok(false) => return Json(json!({ "ok": true, "idempotent_replay": true })).into_response(),
        Err(response) => return response,
    }

    let old_value = match load_patient_section_snapshot(
        &mut tx,
        patient_uuid,
        PatientClinicalSection::Diagnoses,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "snapshot patient diagnoses");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(response) = remove_clinical_entries(&mut tx, &query, patient_uuid, "diagnoses").await
    {
        return response;
    }
    let merge_only = query.merge_only();
    let existing_provenance = match sqlx::query(
        "SELECT id, source_document_id, source_import_id, source_candidate_id, hidden_from_patient
         FROM patient_diagnoses WHERE patient_id = $1",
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
                        row.get::<bool, _>("hidden_from_patient"),
                    ),
                )
            })
            .collect::<HashMap<_, _>>(),
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "load patient diagnosis provenance");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if !merge_only
        && let Err(e) = sqlx::query("DELETE FROM patient_diagnoses WHERE patient_id = $1")
            .bind(patient_uuid)
            .execute(&mut *tx)
            .await
    {
        tracing::error!(error = %e, patient_id = %patient_uuid, "delete patient diagnoses");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let mut cid_to_id: HashMap<String, Uuid> = HashMap::new();
    let mut cid_to_kind: HashMap<String, String> = HashMap::new();
    let mut used_cases: std::collections::HashSet<Uuid> = std::collections::HashSet::new();
    let mut saved = 0i32;
    for item in body.items {
        let row_id = item
            .id
            .as_deref()
            .and_then(|value| Uuid::parse_str(value.trim()).ok())
            .filter(|value| existing_provenance.contains_key(value));
        let Some(label) = clinical_opt_text(item.label) else {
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
        let kind = clinical_one_of(item.kind, &["main", "secondary", "prozedur"])
            .unwrap_or_else(|| "secondary".to_string());

        let mut specialization_ids = Vec::new();
        let mut seen_specialization_ids = HashSet::new();
        for raw_id in &item.specialization_ids {
            let specialization_id = match Uuid::parse_str(raw_id.trim()) {
                Ok(value) => value,
                Err(_) => {
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "Invalid medical specialization id",
                    );
                }
            };
            if seen_specialization_ids.insert(specialization_id) {
                specialization_ids.push(specialization_id);
            }
        }
        if kind == "prozedur" && !specialization_ids.is_empty() {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Procedure entries cannot have medical specializations",
            );
        }
        if !specialization_ids.is_empty() {
            let existing_specialization_count = match sqlx::query_scalar::<_, i64>(
                "SELECT COUNT(*) FROM medical_specializations
                 WHERE id = ANY($1) AND deleted_at IS NULL",
            )
            .bind(&specialization_ids)
            .fetch_one(&mut *tx)
            .await
            {
                Ok(value) => value,
                Err(e) => {
                    tracing::error!(error = %e, patient_id = %patient_uuid, "validate diagnosis specializations");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            };
            if existing_specialization_count != specialization_ids.len() as i64 {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Medical specialization not found",
                );
            }
        }

        let parent_cid = item
            .parent_cid
            .as_ref()
            .map(|c| c.trim())
            .filter(|c| !c.is_empty());
        if kind == "main" && parent_cid.is_some() {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Main diagnosis cannot be nested under another diagnosis",
            );
        }
        if kind == "prozedur" && parent_cid.is_none() {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Procedure diagnosis requires a parent diagnosis",
            );
        }

        let parent_id = match parent_cid {
            None => None,
            Some(parent_cid) => {
                let Some(pid) = cid_to_id.get(parent_cid).copied() else {
                    continue;
                };
                if (kind == "main" || kind == "secondary")
                    && cid_to_kind.get(parent_cid).map(String::as_str) == Some("prozedur")
                {
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "A procedure node cannot parent a diagnosis",
                    );
                }
                Some(pid)
            }
        };

        let certainty =
            clinical_one_of(item.certainty, &["verdacht", "bestaetigt", "zustand_nach"]);
        let chronifizierung = clinical_one_of(
            item.chronifizierung,
            &["akut", "chronisch", "rezidivierend"],
        );
        let source_mode = clinical_one_of(item.source_mode, &["intern", "extern"])
            .unwrap_or_else(|| "intern".to_string());
        let external_clinic = clinical_opt_text(item.external_clinic);
        let external_doctor = clinical_opt_text(item.external_doctor);
        let external_country = clinical_opt_text(item.external_country);
        if source_mode == "extern" && external_country.is_none() {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "External diagnoses require a country",
            );
        }
        let status = clinical_one_of(item.status, &["active", "chronic", "resolved"])
            .unwrap_or_else(|| "active".to_string());
        let laterality = clinical_one_of(item.laterality, &["left", "right", "bilateral"]);
        let (provider_id, doctor_id) = if source_mode == "extern" {
            (None, None)
        } else {
            match clinical_resolve_attribution(&state, item.provider_id, item.doctor_id).await {
                Ok(pair) => pair,
                Err(resp) => return resp,
            }
        };
        let treating_none = item.treating_none.unwrap_or(false);
        let treating_doctor_id = if treating_none {
            None
        } else {
            match clinical_resolve_treating_doctor(&state, item.treating_doctor_id).await {
                Ok(v) => v,
                Err(resp) => return resp,
            }
        };
        let new_id = row_id.unwrap_or_else(Uuid::new_v4);
        let (source_document_id, source_import_id, source_candidate_id, was_hidden) = row_id
            .and_then(|id| existing_provenance.get(&id).cloned())
            .unwrap_or((None, None, None, false));
        if let Err(e) = sqlx::query(
            r#"INSERT INTO patient_diagnoses AS diagnosis
                    (id, patient_id, case_id, parent_id, provider_id, doctor_id, kind, label,
                     icd_code, ops_code, certainty, chronifizierung, grade, laterality, status,
                     diagnosed_on, note, red_flags, sort_order, source_mode, external_clinic, external_doctor,
                     external_country, treating_doctor_id, treating_none,
                     source_document_id, source_import_id, source_candidate_id,
                     note_visible_to_patient, hidden_from_patient)
               VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14,
                       $15, $16, $17, $18, $19, $20, $21, $22, $23, $24, $25,
                       $26, $27, $28, COALESCE($29, false), $30)
               ON CONFLICT (id) DO UPDATE SET
                   case_id = EXCLUDED.case_id,
                   parent_id = EXCLUDED.parent_id,
                   provider_id = EXCLUDED.provider_id,
                   doctor_id = EXCLUDED.doctor_id,
                   kind = EXCLUDED.kind,
                   label = EXCLUDED.label,
                   icd_code = EXCLUDED.icd_code,
                   ops_code = EXCLUDED.ops_code,
                   certainty = EXCLUDED.certainty,
                   chronifizierung = EXCLUDED.chronifizierung,
                   grade = EXCLUDED.grade,
                   laterality = EXCLUDED.laterality,
                   status = EXCLUDED.status,
                   diagnosed_on = EXCLUDED.diagnosed_on,
                   note = EXCLUDED.note,
                   red_flags = EXCLUDED.red_flags,
                   sort_order = EXCLUDED.sort_order,
                   source_mode = EXCLUDED.source_mode,
                   external_clinic = EXCLUDED.external_clinic,
                   external_doctor = EXCLUDED.external_doctor,
                   external_country = EXCLUDED.external_country,
                   treating_doctor_id = EXCLUDED.treating_doctor_id,
                   treating_none = EXCLUDED.treating_none,
                   note_visible_to_patient = COALESCE($29, diagnosis.note_visible_to_patient),
                   hidden_from_patient = EXCLUDED.hidden_from_patient
               WHERE diagnosis.patient_id = EXCLUDED.patient_id"#,
        )
        .bind(new_id)
        .bind(patient_uuid)
        .bind(item_case_id)
        .bind(parent_id)
        .bind(provider_id)
        .bind(doctor_id)
        .bind(&kind)
        .bind(&label)
        .bind(clinical_opt_text(item.icd_code))
        .bind(clinical_opt_text(item.ops_code))
        .bind(certainty)
        .bind(chronifizierung)
        .bind(clinical_opt_text(item.grade))
        .bind(laterality)
        .bind(&status)
        .bind(clinical_opt_text(item.diagnosed_on))
        .bind(clinical_opt_text(item.note))
        .bind(clinical_opt_text(item.red_flags))
        .bind(saved)
        .bind(&source_mode)
        .bind(if source_mode == "extern" {
            external_clinic
        } else {
            None
        })
        .bind(if source_mode == "extern" {
            external_doctor
        } else {
            None
        })
        .bind(if source_mode == "extern" {
            external_country
        } else {
            None
        })
        .bind(treating_doctor_id)
        .bind(treating_none)
        .bind(source_document_id)
        .bind(source_import_id)
        .bind(source_candidate_id)
        .bind(item.note_visible_to_patient)
        // A full save deletes the rows first, so the mark is carried over here.
        .bind(item.hidden_from_patient.unwrap_or(was_hidden))
        .execute(&mut *tx)
        .await
        {
            tracing::error!(error = %e, patient_id = %patient_uuid, "insert patient diagnosis");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        if let Err(e) =
            sqlx::query("DELETE FROM patient_diagnosis_specializations WHERE diagnosis_id = $1")
                .bind(new_id)
                .execute(&mut *tx)
                .await
        {
            tracing::error!(error = %e, diagnosis_id = %new_id, "clear diagnosis specializations");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        if !specialization_ids.is_empty()
            && let Err(e) = sqlx::query(
                r#"INSERT INTO patient_diagnosis_specializations
                       (diagnosis_id, specialization_id, sort_order)
                   SELECT $1, specialization_id, ordinality::integer - 1
                   FROM UNNEST($2::uuid[]) WITH ORDINALITY AS selected(specialization_id, ordinality)"#,
            )
            .bind(new_id)
            .bind(&specialization_ids)
            .execute(&mut *tx)
            .await
            {
                tracing::error!(error = %e, diagnosis_id = %new_id, "save diagnosis specializations");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        if let Some(cid) = item
            .cid
            .as_ref()
            .map(|c| c.trim())
            .filter(|c| !c.is_empty())
        {
            cid_to_id.insert(cid.to_string(), new_id);
            cid_to_kind.insert(cid.to_string(), kind);
        }
        saved += 1;
    }
    let new_value = match load_patient_section_snapshot(
        &mut tx,
        patient_uuid,
        PatientClinicalSection::Diagnoses,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "resnapshot patient diagnoses");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = patient_version_log(
        &mut tx,
        patient_uuid,
        auth.user_id,
        PatientClinicalSection::Diagnoses,
        version_log_case_id(&used_cases),
        retention_years,
        old_value,
        new_value,
    )
    .await
    {
        tracing::error!(error = %e, patient_id = %patient_uuid, "log patient diagnoses version");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, patient_id = %patient_uuid, "commit patient diagnoses");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    state.audit_sender.try_send(audit::domain_event(
        "save_patient_diagnoses",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({ "count": saved }),
    ));
    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.clinical_updated",
        patient_uuid,
        json!({ "section": "diagnoses" }),
    )
    .await;
    Json(json!({ "ok": true, "count": saved })).into_response()
}

pub(super) async fn save_patient_medications(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Query(query): Query<PatientClinicalSaveQuery>,
    Json(body): Json<PatientClinicalItems<PatientMedicationInput>>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }
    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    if body.items.iter().any(|item| {
        item.wirkstoff
            .as_deref()
            .map(str::trim)
            .is_none_or(str::is_empty)
    }) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "wirkstoff is required for every medication",
        );
    }

    let retention_years = load_patient_clinical_retention_years(&state, 30).await;
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "begin patient medications tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    match guard_clinical_edit(
        &mut tx,
        &query,
        patient_uuid,
        auth.user_id,
        "medications",
        &body,
    )
    .await
    {
        Ok(true) => {}
        Ok(false) => return Json(json!({ "ok": true, "idempotent_replay": true })).into_response(),
        Err(response) => return response,
    }

    let old_value = match load_patient_section_snapshot(
        &mut tx,
        patient_uuid,
        PatientClinicalSection::Medications,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "snapshot patient medications");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(response) =
        remove_clinical_entries(&mut tx, &query, patient_uuid, "medications").await
    {
        return response;
    }
    let existing_ids = match sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM patient_medications WHERE patient_id = $1 AND superseded_at IS NULL",
    )
    .bind(patient_uuid)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(ids) => ids,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "load patient medication ids");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let mut existing: HashSet<Uuid> = HashSet::new();
    for id in existing_ids {
        existing.insert(id);
    }
    let mut written_ids: Vec<Uuid> = Vec::new();
    let mut saved = 0i32;
    let mut on_hold_count = 0i32;
    let mut scheduled_end_count = 0i32;
    for item in body.items {
        let row_id = item
            .id
            .as_deref()
            .and_then(|value| Uuid::parse_str(value.trim()).ok())
            .filter(|value| existing.contains(value));
        let wirkstoff = clinical_opt_text(item.wirkstoff)
            .expect("medication active ingredient validated before transaction");
        let handelsname = clinical_opt_text(item.handelsname).unwrap_or_default();
        let category = clinical_one_of(item.category, &["dauer", "besondere", "selbst"])
            .unwrap_or_else(|| "dauer".to_string());
        let requested_status =
            clinical_one_of(item.status, &["aktiv", "pausiert", "abgesetzt", "geplant"])
                .unwrap_or_else(|| "aktiv".to_string());
        let on_hold = item.on_hold.unwrap_or(false) || requested_status == "pausiert";
        let status = if on_hold {
            "pausiert".to_string()
        } else {
            requested_status
        };
        let verordnet_am = match clinical_parse_date(item.verordnet_am, "verordnet_am") {
            Ok(value) => value,
            Err(response) => return response,
        };
        let einnahme_von = match clinical_parse_date(item.einnahme_von, "einnahme_von") {
            Ok(value) => value,
            Err(response) => return response,
        };
        let einnahme_bis = match clinical_parse_date(item.einnahme_bis, "einnahme_bis") {
            Ok(value) => value,
            Err(response) => return response,
        };
        let hold_from = match clinical_parse_date(item.hold_from, "hold_from") {
            Ok(value) => value,
            Err(response) => return response,
        };
        let hold_until = match clinical_parse_date(item.hold_until, "hold_until") {
            Ok(value) => value,
            Err(response) => return response,
        };
        if let (Some(from), Some(until)) = (einnahme_von.as_ref(), einnahme_bis.as_ref())
            && until < from
        {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "einnahme_bis must be on or after einnahme_von",
            );
        }
        if let (Some(from), Some(until)) = (hold_from.as_ref(), hold_until.as_ref())
            && until < from
        {
            return err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "hold_until must be on or after hold_from",
            );
        }
        let verordnet_am = verordnet_am.map(|value| value.to_string());
        let einnahme_von = einnahme_von.map(|value| value.to_string());
        let einnahme_bis = einnahme_bis.map(|value| value.to_string());
        let (hold_from, hold_until, hold_note) = if on_hold {
            (
                hold_from.map(|value| value.to_string()),
                hold_until.map(|value| value.to_string()),
                clinical_opt_text(item.hold_note),
            )
        } else {
            (None, None, None)
        };
        let (provider_id, doctor_id) =
            match clinical_resolve_attribution(&state, item.provider_id, item.doctor_id).await {
                Ok(pair) => pair,
                Err(resp) => return resp,
            };
        let staerke = clinical_opt_text(item.staerke);
        let form = clinical_opt_text(item.form);
        let identity_changed = if let Some(id) = row_id {
            match sqlx::query(
                "SELECT wirkstoff, handelsname, staerke, form FROM patient_medications WHERE id = $1 AND patient_id = $2",
            )
            .bind(id)
            .bind(patient_uuid)
            .fetch_optional(&mut *tx)
            .await
            {
                Ok(Some(prev)) => {
                    let norm = |value: Option<String>| {
                        value
                            .unwrap_or_default()
                            .trim()
                            .to_lowercase()
                    };
                    let prev_wirkstoff = norm(prev.try_get("wirkstoff").unwrap_or_default());
                    let prev_handelsname = norm(prev.try_get("handelsname").unwrap_or_default());
                    let prev_staerke = norm(prev.try_get("staerke").unwrap_or_default());
                    let prev_form = norm(prev.try_get("form").unwrap_or_default());
                    prev_wirkstoff != norm(Some(wirkstoff.clone()))
                        || prev_handelsname != norm(Some(handelsname.clone()))
                        || prev_staerke != norm(staerke.clone())
                        || prev_form != norm(form.clone())
                }
                Ok(None) => false,
                Err(e) => {
                    tracing::error!(error = %e, patient_id = %patient_uuid, "load previous patient medication identity");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            }
        } else {
            false
        };
        let item_note = item.note;
        let item_note_visible = item.note_visible_to_patient;
        let statement = match row_id {
            Some(_) => {
                r#"UPDATE patient_medications
                   SET provider_id = $2, doctor_id = $3, category = $4, wirkstoff = $5,
                       handelsname = $6, staerke = $7, form = $8, dose_morgens = $9,
                       dose_mittags = $10, dose_abends = $11, dose_nachts = $12, einheit = $13,
                       hinweis = $14, grund = $15, einnahmeform = $16, verordnet_am = $17,
                       einnahme_von = $18, einnahme_bis = $19, status = $20,
                       apothekenpflichtig = $21, rezeptpflichtig = $22, btm = $23,
                       aut_idem_sperre = $24, abgabebeschraenkung = $25, sonstige_vermerke = $26,
                       on_hold = $27, hold_from = $28, hold_until = $29, hold_note = $30,
                       sort_order = $31, regimen_fingerprint = NULL,
                       source_identifiers = CASE WHEN $33::bool THEN '{}'::jsonb ELSE source_identifiers END,
                       source_country = CASE WHEN $33::bool THEN NULL ELSE source_country END
                   WHERE id = $32 AND patient_id = $1
                   RETURNING id"#
            }
            None => {
                r#"INSERT INTO patient_medications (patient_id, provider_id, doctor_id, category, wirkstoff, handelsname, staerke, form, dose_morgens, dose_mittags, dose_abends, dose_nachts, einheit, hinweis, grund, einnahmeform, verordnet_am, einnahme_von, einnahme_bis, status, apothekenpflichtig, rezeptpflichtig, btm, aut_idem_sperre, abgabebeschraenkung, sonstige_vermerke, on_hold, hold_from, hold_until, hold_note, sort_order)
                   VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, $22, $23, $24, $25, $26, $27, $28, $29, $30, $31)
                   RETURNING id"#
            }
        };
        let mut query = sqlx::query_scalar::<_, Uuid>(statement)
            .bind(patient_uuid)
            .bind(provider_id)
            .bind(doctor_id)
            .bind(&category)
            .bind(&wirkstoff)
            .bind(&handelsname)
            .bind(&staerke)
            .bind(&form)
            .bind(clinical_opt_text(item.dose_morgens))
            .bind(clinical_opt_text(item.dose_mittags))
            .bind(clinical_opt_text(item.dose_abends))
            .bind(clinical_opt_text(item.dose_nachts))
            .bind(clinical_opt_text(item.einheit))
            .bind(clinical_opt_text(item.hinweis))
            .bind(clinical_opt_text(item.grund))
            .bind(clinical_opt_text(item.einnahmeform))
            .bind(verordnet_am)
            .bind(einnahme_von)
            .bind(einnahme_bis.as_deref())
            .bind(&status)
            .bind(item.apothekenpflichtig.unwrap_or(false))
            .bind(item.rezeptpflichtig.unwrap_or(false))
            .bind(item.btm.unwrap_or(false))
            .bind(item.aut_idem_sperre.unwrap_or(false))
            .bind(item.abgabebeschraenkung.unwrap_or(false))
            .bind(clinical_opt_text(item.sonstige_vermerke))
            .bind(on_hold)
            .bind(hold_from)
            .bind(hold_until)
            .bind(hold_note)
            .bind(saved);
        if let Some(id) = row_id {
            query = query.bind(id).bind(identity_changed);
        }
        match query.fetch_one(&mut *tx).await {
            Ok(id) => {
                if identity_changed
                    && let Err(e) = sqlx::query(
                        "DELETE FROM medication_drug_matches WHERE patient_medication_id = $1",
                    )
                    .bind(id)
                    .execute(&mut *tx)
                    .await
                {
                    tracing::error!(error = %e, patient_id = %patient_uuid, medication_id = %id, "invalidate stale medication drug matches");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
                if (item_note.is_some() || item_note_visible.is_some())
                    && let Err(e) = sqlx::query(
                        "UPDATE patient_medications
                         SET note = CASE WHEN $2::bool THEN $3 ELSE note END,
                             note_visible_to_patient = COALESCE($4, note_visible_to_patient)
                         WHERE id = $1",
                    )
                    .bind(id)
                    .bind(item_note.is_some())
                    .bind(clinical_opt_text(item_note.clone().flatten()))
                    .bind(item_note_visible)
                    .execute(&mut *tx)
                    .await
                {
                    tracing::error!(error = %e, patient_id = %patient_uuid, medication_id = %id, "save medication note");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
                written_ids.push(id);
            }
            Err(e) => {
                tracing::error!(error = %e, patient_id = %patient_uuid, "save patient medication");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
        if item
            .name_pair_confirmation
            .as_ref()
            .is_some_and(|confirmation| confirmation.confirms(&handelsname, &wirkstoff))
            && let Err(error) =
                crate::routes::medication_names::remember_pair(&mut tx, &handelsname, &wirkstoff)
                    .await
        {
            tracing::error!(%error, "remember medication name pair");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        if on_hold {
            on_hold_count += 1;
        }
        if einnahme_bis.is_some() {
            scheduled_end_count += 1;
        }
        saved += 1;
    }
    if !query.merge_only()
        && let Err(e) = sqlx::query(
            "UPDATE patient_medications
             SET superseded_at = now()
             WHERE patient_id = $1 AND superseded_at IS NULL AND id <> ALL($2)",
        )
        .bind(patient_uuid)
        .bind(&written_ids)
        .execute(&mut *tx)
        .await
    {
        tracing::error!(error = %e, patient_id = %patient_uuid, "prune patient medications");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let new_value = match load_patient_section_snapshot(
        &mut tx,
        patient_uuid,
        PatientClinicalSection::Medications,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "resnapshot patient medications");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = patient_version_log(
        &mut tx,
        patient_uuid,
        auth.user_id,
        PatientClinicalSection::Medications,
        None,
        retention_years,
        old_value,
        new_value,
    )
    .await
    {
        tracing::error!(error = %e, patient_id = %patient_uuid, "log patient medications version");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, patient_id = %patient_uuid, "commit patient medications");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    state.audit_sender.try_send(audit::domain_event(
        "save_patient_medications",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "count": saved,
            "on_hold_count": on_hold_count,
            "scheduled_end_count": scheduled_end_count,
        }),
    ));
    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.clinical_updated",
        patient_uuid,
        json!({ "section": "medications" }),
    )
    .await;
    Json(json!({ "ok": true, "count": saved })).into_response()
}

pub(super) async fn save_patient_examinations(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Json(body): Json<PatientClinicalItems<PatientExaminationInput>>,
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
            tracing::error!(error = %e, "begin patient examinations tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let old_value = match load_patient_section_snapshot(
        &mut tx,
        patient_uuid,
        PatientClinicalSection::Examinations,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "snapshot patient examinations");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let existing_provenance = match sqlx::query(
        "SELECT id, source_document_id, source_import_id, source_candidate_id
         FROM patient_examinations WHERE patient_id = $1",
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
                    ),
                )
            })
            .collect::<HashMap<_, _>>(),
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "load patient examination provenance");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = sqlx::query("DELETE FROM patient_examinations WHERE patient_id = $1")
        .bind(patient_uuid)
        .execute(&mut *tx)
        .await
    {
        tracing::error!(error = %e, patient_id = %patient_uuid, "delete patient examinations");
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
        let Some(title) = clinical_opt_text(item.title) else {
            continue;
        };
        let specialization_ids =
            match clinical_specialization_ids(&mut tx, &item.specialization_ids).await {
                Ok(ids) => ids,
                Err(resp) => return resp,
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
        let kind = clinical_opt_text(item.kind).map(|kind| kind.to_lowercase());
        // The office maintains the types; an unknown one must not vanish without a word.
        if let Some(kind) = kind.as_deref() {
            match sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM ref_examination_types WHERE id = $1)",
            )
            .bind(kind)
            .fetch_one(&mut *tx)
            .await
            {
                Ok(true) => {}
                Ok(false) => {
                    return err(StatusCode::UNPROCESSABLE_ENTITY, "Unknown examination type");
                }
                Err(e) => {
                    tracing::error!(error = %e, "load examination type");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            }
        }
        let status = clinical_one_of(item.status, &["final", "pending"])
            .unwrap_or_else(|| "final".to_string());
        let (provider_id, doctor_id) =
            match clinical_resolve_attribution(&state, item.provider_id, item.doctor_id).await {
                Ok(pair) => pair,
                Err(resp) => return resp,
            };
        let examination_id = row_id.unwrap_or_else(Uuid::new_v4);
        let (source_document_id, source_import_id, source_candidate_id) = row_id
            .and_then(|id| existing_provenance.get(&id).cloned())
            .unwrap_or((None, None, None));
        let examination_id = match sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO patient_examinations (id, patient_id, case_id, provider_id, doctor_id, kind, title, performed_on, status, result, note, red_flags, sort_order, source_document_id, source_import_id, source_candidate_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)
             RETURNING id",
        )
        .bind(examination_id)
        .bind(patient_uuid)
        .bind(item_case_id)
        .bind(provider_id)
        .bind(doctor_id)
        .bind(kind)
        .bind(&title)
        .bind(clinical_opt_text(item.performed_on))
        .bind(&status)
        .bind(clinical_opt_text(item.result))
        .bind(clinical_opt_text(item.note))
        .bind(clinical_opt_text(item.red_flags))
        .bind(saved)
        .bind(source_document_id)
        .bind(source_import_id)
        .bind(source_candidate_id)
        .fetch_one(&mut *tx)
        .await
        {
            Ok(id) => id,
            Err(e) => {
                tracing::error!(error = %e, patient_id = %patient_uuid, "insert patient examination");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
        if !specialization_ids.is_empty()
            && let Err(e) = sqlx::query(
                r#"INSERT INTO patient_examination_specializations
                       (examination_id, specialization_id, sort_order)
                   SELECT $1, specialization_id, ordinality::integer - 1
                   FROM UNNEST($2::uuid[]) WITH ORDINALITY AS selected(specialization_id, ordinality)"#,
            )
            .bind(examination_id)
            .bind(&specialization_ids)
            .execute(&mut *tx)
            .await
        {
            tracing::error!(error = %e, examination_id = %examination_id, "save examination specializations");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        saved += 1;
    }
    let new_value = match load_patient_section_snapshot(
        &mut tx,
        patient_uuid,
        PatientClinicalSection::Examinations,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "resnapshot patient examinations");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = patient_version_log(
        &mut tx,
        patient_uuid,
        auth.user_id,
        PatientClinicalSection::Examinations,
        version_log_case_id(&used_cases),
        retention_years,
        old_value,
        new_value,
    )
    .await
    {
        tracing::error!(error = %e, patient_id = %patient_uuid, "log patient examinations version");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, patient_id = %patient_uuid, "commit patient examinations");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    state.audit_sender.try_send(audit::domain_event(
        "save_patient_examinations",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({ "count": saved }),
    ));
    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.clinical_updated",
        patient_uuid,
        json!({ "section": "examinations" }),
    )
    .await;
    Json(json!({ "ok": true, "count": saved })).into_response()
}
