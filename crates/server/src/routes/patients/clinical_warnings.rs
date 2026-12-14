use super::*;

#[derive(Deserialize)]
pub(super) struct PatientProcedureInput {
    #[serde(default)]
    pub(super) case_id: Option<String>,
    #[serde(default)]
    pub(super) provider_id: Option<String>,
    #[serde(default)]
    pub(super) doctor_id: Option<String>,
    #[serde(default)]
    pub(super) label: Option<String>,
    #[serde(default)]
    pub(super) ops_code: Option<String>,
    #[serde(default)]
    pub(super) performed_on: Option<String>,
    #[serde(default)]
    pub(super) note: Option<String>,
}

pub(crate) const CRITICAL_ALLERGY_CATEGORIES: &[&str] =
    &["medication", "plaster", "contrast_media", "iodine", "latex"];

pub(crate) const ALLERGY_CATEGORIES: &[&str] = &[
    "medication",
    "plaster",
    "contrast_media",
    "iodine",
    "latex",
    "other",
    NO_KNOWN_ALLERGIES,
];

pub(crate) const NO_KNOWN_ALLERGIES: &str = "none";

pub(super) const NO_KNOWN_ALLERGIES_LABEL: &str = "Keine bekannten Allergien";

pub(crate) fn is_critical_allergy_category(category: Option<&str>) -> bool {
    category.is_some_and(|value| CRITICAL_ALLERGY_CATEGORIES.contains(&value))
}

pub(crate) fn allergy_category_sort_rank(category: Option<&str>) -> u8 {
    match category {
        Some("medication") => 0,
        Some("plaster") => 1,
        Some("contrast_media") => 2,
        Some("iodine") => 3,
        Some("latex") => 4,
        Some("other") => 5,
        Some(NO_KNOWN_ALLERGIES) => 7,
        _ => 6,
    }
}

pub(crate) fn parse_allergy_category_input(
    is_allergie: bool,
    raw: Option<&str>,
) -> Result<Option<&'static str>, &'static str> {
    if !is_allergie {
        return Ok(None);
    }
    let Some(trimmed) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let lower = trimmed.to_ascii_lowercase();
    ALLERGY_CATEGORIES
        .iter()
        .copied()
        .find(|candidate| *candidate == lower)
        .map(Some)
        .ok_or("Invalid allergy_category")
}

#[derive(Deserialize, serde::Serialize)]
pub(super) struct PatientClinicalWarningInput {
    #[serde(default)]
    pub(super) id: Option<String>,
    #[serde(default)]
    pub(super) label: Option<String>,
    #[serde(default)]
    pub(super) allergy_category: Option<String>,
    #[serde(default)]
    pub(super) reaction: Option<String>,
    #[serde(default)]
    pub(super) severity: Option<String>,
    #[serde(default)]
    pub(super) note: Option<String>,
    #[serde(default, deserialize_with = "deserialize_present_text")]
    pub(super) proof_document_id: Option<Option<String>>,
}

pub(super) type ClinicalWarningContent = (
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<Uuid>,
);

pub(super) struct StoredClinicalWarning {
    pub(super) content: ClinicalWarningContent,
    pub(super) created_at: chrono::DateTime<chrono::Utc>,
    pub(super) updated_at: chrono::DateTime<chrono::Utc>,
}

pub(super) async fn clinical_warning_proof_belongs_to(
    tx: &mut Transaction<'_, Postgres>,
    document_id: Uuid,
    patient_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM documents
                        WHERE id = $1 AND patient_id = $2 AND file_deleted_at IS NULL)",
    )
    .bind(document_id)
    .bind(patient_id)
    .fetch_one(&mut **tx)
    .await
}

#[derive(Deserialize, serde::Serialize)]
pub(super) struct PatientClinicalWarningsBody {
    #[serde(default)]
    pub(super) kind: Option<String>,
    #[serde(default)]
    pub(super) items: Vec<PatientClinicalWarningInput>,
}

pub(super) async fn save_patient_procedures(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Json(body): Json<PatientClinicalItems<PatientProcedureInput>>,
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
            tracing::error!(error = %e, "begin patient procedures tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let old_value = match load_patient_section_snapshot(
        &mut tx,
        patient_uuid,
        PatientClinicalSection::Procedures,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "snapshot patient procedures");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = sqlx::query("DELETE FROM patient_procedures WHERE patient_id = $1")
        .bind(patient_uuid)
        .execute(&mut *tx)
        .await
    {
        tracing::error!(error = %e, patient_id = %patient_uuid, "delete patient procedures");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let mut used_cases: std::collections::HashSet<Uuid> = std::collections::HashSet::new();
    let mut saved = 0i32;
    for item in body.items {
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
        let (provider_id, doctor_id) =
            match clinical_resolve_attribution(&state, item.provider_id, item.doctor_id).await {
                Ok(pair) => pair,
                Err(resp) => return resp,
            };
        if let Err(e) = sqlx::query(
            "INSERT INTO patient_procedures (patient_id, case_id, provider_id, doctor_id, label, ops_code, performed_on, note, sort_order)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(patient_uuid)
        .bind(item_case_id)
        .bind(provider_id)
        .bind(doctor_id)
        .bind(&label)
        .bind(clinical_opt_text(item.ops_code))
        .bind(clinical_opt_text(item.performed_on))
        .bind(clinical_opt_text(item.note))
        .bind(saved)
        .execute(&mut *tx)
        .await
        {
            tracing::error!(error = %e, patient_id = %patient_uuid, "insert patient procedure");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        saved += 1;
    }
    let new_value = match load_patient_section_snapshot(
        &mut tx,
        patient_uuid,
        PatientClinicalSection::Procedures,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "resnapshot patient procedures");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = patient_version_log(
        &mut tx,
        patient_uuid,
        auth.user_id,
        PatientClinicalSection::Procedures,
        version_log_case_id(&used_cases),
        retention_years,
        old_value,
        new_value,
    )
    .await
    {
        tracing::error!(error = %e, patient_id = %patient_uuid, "log patient procedures version");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, patient_id = %patient_uuid, "commit patient procedures");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    state.audit_sender.try_send(audit::domain_event(
        "save_patient_procedures",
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
        json!({ "section": "procedures" }),
    )
    .await;
    Json(json!({ "ok": true, "count": saved })).into_response()
}

pub(super) async fn save_patient_clinical_warnings(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Query(query): Query<PatientClinicalSaveQuery>,
    Json(body): Json<PatientClinicalWarningsBody>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }
    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let Some(kind) = clinical_one_of(body.kind.clone(), &["allergie", "cave"]) else {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid kind");
    };
    let is_allergie = kind == "allergie";
    let mut parsed_categories = Vec::with_capacity(body.items.len());
    for item in &body.items {
        match parse_allergy_category_input(is_allergie, item.allergy_category.as_deref()) {
            Ok(category) => parsed_categories.push(category),
            Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        }
    }

    let retention_years = load_patient_clinical_retention_years(&state, 30).await;
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "begin patient clinical warnings tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    match guard_clinical_edit(
        &mut tx,
        &query,
        patient_uuid,
        auth.user_id,
        kind.as_str(),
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
        PatientClinicalSection::ClinicalWarnings,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "snapshot patient clinical warnings");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(response) =
        remove_clinical_entries(&mut tx, &query, patient_uuid, kind.as_str()).await
    {
        return response;
    }
    let merge_only = query.merge_only();
    let existing_rows: HashMap<Uuid, StoredClinicalWarning> = match sqlx::query(
        "SELECT id, label, allergy_category, reaction, severity, note, created_at, updated_at,
                proof_document_id
         FROM patient_clinical_warnings WHERE patient_id = $1 AND kind = $2",
    )
    .bind(patient_uuid)
    .bind(&kind)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows
            .into_iter()
            .map(|row| {
                (
                    row.get::<Uuid, _>("id"),
                    StoredClinicalWarning {
                        content: (
                            row.get("label"),
                            row.get("allergy_category"),
                            row.get("reaction"),
                            row.get("severity"),
                            row.get("note"),
                            row.get("proof_document_id"),
                        ),
                        created_at: row.get("created_at"),
                        updated_at: row.get("updated_at"),
                    },
                )
            })
            .collect(),
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "load patient clinical warning ids");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if !merge_only
        && let Err(e) =
            sqlx::query("DELETE FROM patient_clinical_warnings WHERE patient_id = $1 AND kind = $2")
                .bind(patient_uuid)
                .bind(&kind)
                .execute(&mut *tx)
                .await
    {
        tracing::error!(error = %e, patient_id = %patient_uuid, "delete patient clinical warnings");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let mut saved = 0i32;
    let mut kept_ids = HashSet::new();
    for (item, allergy_category) in body.items.into_iter().zip(parsed_categories) {
        let row_id = item
            .id
            .as_deref()
            .and_then(|value| Uuid::parse_str(value.trim()).ok())
            .filter(|value| existing_rows.contains_key(value) && kept_ids.insert(*value));
        let no_known_allergies = allergy_category == Some(NO_KNOWN_ALLERGIES);
        let Some(label) = clinical_opt_text(item.label)
            .or_else(|| no_known_allergies.then(|| NO_KNOWN_ALLERGIES_LABEL.to_string()))
        else {
            continue;
        };
        let reaction = if is_allergie && !no_known_allergies {
            clinical_opt_text(item.reaction)
        } else {
            None
        };
        let severity = if is_allergie && !no_known_allergies {
            clinical_opt_text(item.severity)
        } else {
            None
        };
        let note = clinical_opt_text(item.note);
        let previous = row_id.and_then(|id| existing_rows.get(&id));
        let proof_document_id = match item.proof_document_id {
            _ if !is_allergie => None,
            None => previous.and_then(|row| row.content.5),
            Some(raw) => match clinical_opt_text(raw) {
                None => None,
                Some(raw) => match Uuid::parse_str(raw.trim()) {
                    Ok(document_id) => {
                        match clinical_warning_proof_belongs_to(&mut tx, document_id, patient_uuid)
                            .await
                        {
                            Ok(true) => Some(document_id),
                            Ok(false) => {
                                return err(
                                    StatusCode::UNPROCESSABLE_ENTITY,
                                    "The proof document is not a document of this patient",
                                );
                            }
                            Err(e) => {
                                tracing::error!(error = %e, patient_id = %patient_uuid, "check allergy proof document");
                                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                            }
                        }
                    }
                    Err(_) => {
                        return err(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            "Invalid proof_document_id",
                        );
                    }
                },
            },
        };
        let content = (
            label.clone(),
            allergy_category.map(str::to_string),
            reaction.clone(),
            severity.clone(),
            note.clone(),
            proof_document_id,
        );
        let now = chrono::Utc::now();
        let (created_at, updated_at) = match previous {
            Some(row) if row.content == content => (row.created_at, row.updated_at),
            Some(row) => (row.created_at, now),
            None => (now, now),
        };
        let new_id = row_id.unwrap_or_else(Uuid::new_v4);
        if let Err(e) = sqlx::query(
            "INSERT INTO patient_clinical_warnings AS warning
                 (id, patient_id, kind, label, allergy_category, reaction, severity, note, sort_order,
                  created_at, updated_at, proof_document_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
             ON CONFLICT (id) DO UPDATE SET
                 label = EXCLUDED.label,
                 allergy_category = EXCLUDED.allergy_category,
                 reaction = EXCLUDED.reaction,
                 severity = EXCLUDED.severity,
                 note = EXCLUDED.note,
                 sort_order = EXCLUDED.sort_order,
                 updated_at = EXCLUDED.updated_at,
                 proof_document_id = EXCLUDED.proof_document_id
             WHERE warning.patient_id = EXCLUDED.patient_id
               AND warning.kind = EXCLUDED.kind",
        )
        .bind(new_id)
        .bind(patient_uuid)
        .bind(&kind)
        .bind(&label)
        .bind(allergy_category)
        .bind(reaction)
        .bind(severity)
        .bind(note)
        .bind(saved)
        .bind(created_at)
        .bind(updated_at)
        .bind(proof_document_id)
        .execute(&mut *tx)
        .await
        {
            tracing::error!(error = %e, patient_id = %patient_uuid, "insert patient clinical warning");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        saved += 1;
    }
    if is_allergie {
        match sqlx::query_scalar::<_, Option<bool>>(
            "SELECT bool_or(allergy_category = 'none') AND bool_or(allergy_category IS DISTINCT FROM 'none')
             FROM patient_clinical_warnings WHERE patient_id = $1 AND kind = 'allergie'",
        )
        .bind(patient_uuid)
        .fetch_one(&mut *tx)
        .await
        {
            Ok(Some(true)) => {
                return (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    Json(json!({
                        "error": "allergy_none_with_allergies",
                        "message": "«No known allergies» cannot stand beside an allergy",
                    })),
                )
                    .into_response();
            }
            Ok(_) => {}
            Err(e) => {
                tracing::error!(error = %e, patient_id = %patient_uuid, "check no known allergies");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    }
    let new_value = match load_patient_section_snapshot(
        &mut tx,
        patient_uuid,
        PatientClinicalSection::ClinicalWarnings,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "resnapshot patient clinical warnings");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = patient_version_log(
        &mut tx,
        patient_uuid,
        auth.user_id,
        PatientClinicalSection::ClinicalWarnings,
        None,
        retention_years,
        old_value,
        new_value,
    )
    .await
    {
        tracing::error!(error = %e, patient_id = %patient_uuid, "log patient clinical warnings version");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, patient_id = %patient_uuid, "commit patient clinical warnings");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    state.audit_sender.try_send(audit::domain_event(
        "save_patient_clinical_warnings",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({ "kind": kind, "count": saved }),
    ));
    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.clinical_updated",
        patient_uuid,
        json!({ "section": "clinical_warnings", "kind": kind }),
    )
    .await;
    Json(json!({ "ok": true, "count": saved })).into_response()
}

#[derive(Deserialize)]
pub(super) struct PatientImpfstatusInput {
    #[serde(default)]
    pub(super) status_text: Option<String>,
}

pub(super) async fn get_patient_impfstatus(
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
    let row = match sqlx::query(
        "SELECT status_text, updated_at FROM patient_impfstatus WHERE patient_id = $1",
    )
    .bind(patient_uuid)
    .fetch_optional(&state.db)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "load patient impfstatus");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let payload = row.map(|row| {
        json!({
            "status_text": row.get::<Option<String>, _>("status_text"),
            "updated_at": row.get::<chrono::DateTime<chrono::Utc>, _>("updated_at").to_rfc3339(),
        })
    });
    Json(json!({ "impfstatus": payload })).into_response()
}

pub(super) async fn save_patient_impfstatus(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Json(body): Json<PatientImpfstatusInput>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }
    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    let status_text = clinical_opt_text(body.status_text);
    let retention_years = load_patient_clinical_retention_years(&state, 30).await;
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "begin patient impfstatus tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let old_value = match load_patient_section_snapshot(
        &mut tx,
        patient_uuid,
        PatientClinicalSection::Impfstatus,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "snapshot patient impfstatus");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = sqlx::query(
        "INSERT INTO patient_impfstatus (patient_id, status_text, updated_at)
         VALUES ($1, $2, now())
         ON CONFLICT (patient_id) DO UPDATE SET status_text = $2, updated_at = now()",
    )
    .bind(patient_uuid)
    .bind(&status_text)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %e, patient_id = %patient_uuid, "save patient impfstatus");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let new_value = match load_patient_section_snapshot(
        &mut tx,
        patient_uuid,
        PatientClinicalSection::Impfstatus,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "resnapshot patient impfstatus");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = patient_version_log(
        &mut tx,
        patient_uuid,
        auth.user_id,
        PatientClinicalSection::Impfstatus,
        None,
        retention_years,
        old_value,
        new_value,
    )
    .await
    {
        tracing::error!(error = %e, patient_id = %patient_uuid, "log patient impfstatus version");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, patient_id = %patient_uuid, "commit patient impfstatus");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    state.audit_sender.try_send(audit::domain_event(
        "save_patient_impfstatus",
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
        json!({ "section": "impfstatus" }),
    )
    .await;
    Json(json!({ "ok": true })).into_response()
}
