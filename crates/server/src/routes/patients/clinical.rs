use super::*;

#[derive(Deserialize, serde::Serialize)]
pub(super) struct PatientClinicalItems<T> {
    pub(super) items: Vec<T>,
}

#[derive(Deserialize, serde::Serialize)]
pub(super) struct PatientDiagnosisInput {
    #[serde(default)]
    pub(super) id: Option<String>,
    #[serde(default)]
    pub(super) cid: Option<String>,
    #[serde(default)]
    pub(super) case_id: Option<String>,
    #[serde(default)]
    pub(super) parent_cid: Option<String>,
    #[serde(default)]
    pub(super) provider_id: Option<String>,
    #[serde(default)]
    pub(super) doctor_id: Option<String>,
    #[serde(default)]
    pub(super) kind: Option<String>,
    #[serde(default)]
    pub(super) label: Option<String>,
    #[serde(default)]
    pub(super) specialization_ids: Vec<String>,
    #[serde(default)]
    pub(super) icd_code: Option<String>,
    #[serde(default)]
    pub(super) ops_code: Option<String>,
    #[serde(default)]
    pub(super) certainty: Option<String>,
    #[serde(default)]
    pub(super) chronifizierung: Option<String>,
    #[serde(default)]
    pub(super) grade: Option<String>,
    #[serde(default)]
    pub(super) laterality: Option<String>,
    #[serde(default)]
    pub(super) status: Option<String>,
    #[serde(default)]
    pub(super) diagnosed_on: Option<String>,
    #[serde(default)]
    pub(super) note: Option<String>,
    #[serde(default)]
    pub(super) note_visible_to_patient: Option<bool>,
    #[serde(default)]
    pub(super) hidden_from_patient: Option<bool>,
    #[serde(default)]
    pub(super) red_flags: Option<String>,
    #[serde(default)]
    pub(super) source_mode: Option<String>,
    #[serde(default)]
    pub(super) external_clinic: Option<String>,
    #[serde(default)]
    pub(super) external_doctor: Option<String>,
    #[serde(default)]
    pub(super) external_country: Option<String>,
    #[serde(default)]
    pub(super) treating_doctor_id: Option<String>,
    #[serde(default)]
    pub(super) treating_none: Option<bool>,
}

#[derive(Deserialize, serde::Serialize)]
pub(super) struct PatientMedicationInput {
    #[serde(default)]
    pub(super) name_pair_confirmation: Option<crate::routes::medication_names::PairInput>,
    #[serde(default)]
    pub(super) id: Option<String>,
    #[serde(default)]
    pub(super) provider_id: Option<String>,
    #[serde(default)]
    pub(super) doctor_id: Option<String>,
    #[serde(default)]
    pub(super) category: Option<String>,
    #[serde(default)]
    pub(super) wirkstoff: Option<String>,
    #[serde(default)]
    pub(super) handelsname: Option<String>,
    #[serde(default)]
    pub(super) staerke: Option<String>,
    #[serde(default)]
    pub(super) form: Option<String>,
    #[serde(default)]
    pub(super) dose_morgens: Option<String>,
    #[serde(default)]
    pub(super) dose_mittags: Option<String>,
    #[serde(default)]
    pub(super) dose_abends: Option<String>,
    #[serde(default)]
    pub(super) dose_nachts: Option<String>,
    #[serde(default)]
    pub(super) einheit: Option<String>,
    #[serde(default)]
    pub(super) hinweis: Option<String>,
    #[serde(default)]
    pub(super) grund: Option<String>,
    #[serde(default)]
    pub(super) einnahmeform: Option<String>,
    #[serde(default)]
    pub(super) verordnet_am: Option<String>,
    #[serde(default)]
    pub(super) einnahme_von: Option<String>,
    #[serde(default)]
    pub(super) einnahme_bis: Option<String>,
    #[serde(default)]
    pub(super) status: Option<String>,
    #[serde(default)]
    pub(super) apothekenpflichtig: Option<bool>,
    #[serde(default)]
    pub(super) rezeptpflichtig: Option<bool>,
    #[serde(default)]
    pub(super) btm: Option<bool>,
    #[serde(default)]
    pub(super) aut_idem_sperre: Option<bool>,
    #[serde(default)]
    pub(super) abgabebeschraenkung: Option<bool>,
    #[serde(default)]
    pub(super) sonstige_vermerke: Option<String>,
    #[serde(default)]
    pub(super) on_hold: Option<bool>,
    #[serde(default)]
    pub(super) hold_from: Option<String>,
    #[serde(default)]
    pub(super) hold_until: Option<String>,
    #[serde(default)]
    pub(super) hold_note: Option<String>,
    #[serde(default, deserialize_with = "deserialize_present_text")]
    pub(super) note: Option<Option<String>>,
    #[serde(default)]
    pub(super) note_visible_to_patient: Option<bool>,
}

pub(super) fn deserialize_present_text<'de, D>(
    deserializer: D,
) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
pub(super) struct PatientExaminationInput {
    #[serde(default)]
    pub(super) id: Option<String>,
    #[serde(default)]
    pub(super) case_id: Option<String>,
    #[serde(default)]
    pub(super) provider_id: Option<String>,
    #[serde(default)]
    pub(super) doctor_id: Option<String>,
    #[serde(default)]
    pub(super) kind: Option<String>,
    #[serde(default)]
    pub(super) title: Option<String>,
    #[serde(default)]
    pub(super) performed_on: Option<String>,
    #[serde(default)]
    pub(super) status: Option<String>,
    #[serde(default)]
    pub(super) result: Option<String>,
    #[serde(default)]
    pub(super) note: Option<String>,
    #[serde(default)]
    pub(super) red_flags: Option<String>,
    #[serde(default)]
    pub(super) specialization_ids: Vec<String>,
}

pub(super) const CLINICAL_TEXT_MAX_CHARS: usize = 16_000;

pub(super) fn clinical_opt_text(value: Option<String>) -> Option<String> {
    value
        .map(|v| {
            v.trim()
                .chars()
                .take(CLINICAL_TEXT_MAX_CHARS)
                .collect::<String>()
        })
        .filter(|v| !v.is_empty())
}

pub(super) fn clinical_one_of(value: Option<String>, allowed: &[&str]) -> Option<String> {
    value
        .map(|v| v.trim().to_lowercase())
        .filter(|v| allowed.contains(&v.as_str()))
}

#[allow(clippy::result_large_err)]
pub(super) fn clinical_parse_uuid(
    value: Option<String>,
) -> Result<Option<Uuid>, axum::response::Response> {
    match value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
    {
        None => Ok(None),
        Some(v) => Uuid::parse_str(&v)
            .map(Some)
            .map_err(|_| err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid attribution id")),
    }
}

#[allow(clippy::result_large_err)]
pub(super) fn clinical_parse_date(
    value: Option<String>,
    field_name: &str,
) -> Result<Option<chrono::NaiveDate>, axum::response::Response> {
    match clinical_opt_text(value) {
        None => Ok(None),
        Some(raw) => match chrono::NaiveDate::parse_from_str(&raw, "%Y-%m-%d") {
            Ok(parsed) if parsed.format("%Y-%m-%d").to_string() == raw => Ok(Some(parsed)),
            _ => Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                &format!("{field_name} must be YYYY-MM-DD"),
            )),
        },
    }
}

#[allow(clippy::result_large_err)]
pub(super) async fn clinical_specialization_ids(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    raw_ids: &[String],
) -> Result<Vec<Uuid>, axum::response::Response> {
    let mut ids = Vec::new();
    let mut seen = HashSet::new();
    for raw_id in raw_ids {
        let id = Uuid::parse_str(raw_id.trim()).map_err(|_| {
            err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid medical specialization id",
            )
        })?;
        if seen.insert(id) {
            ids.push(id);
        }
    }
    if ids.is_empty() {
        return Ok(ids);
    }
    let count = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM medical_specializations
         WHERE id = ANY($1) AND deleted_at IS NULL",
    )
    .bind(&ids)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "validate clinical specializations");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    if count != ids.len() as i64 {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Medical specialization not found",
        ));
    }
    Ok(ids)
}

pub(super) fn narrative_version_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    json!({
        "id": row.get::<Uuid, _>("id").to_string(),
        "case_id": row.try_get::<Option<Uuid>, _>("case_id").unwrap_or_default(),
        "anamnese_aktuelle": row.get::<Option<String>, _>("anamnese_aktuelle"),
        "anamnese_vorgeschichte": row.get::<Option<String>, _>("anamnese_vorgeschichte"),
        "anamnese_vegetative": row.get::<Option<String>, _>("anamnese_vegetative"),
        "anamnese_sozial": row.get::<Option<String>, _>("anamnese_sozial"),
        "anamnese_familie": row.get::<Option<String>, _>("anamnese_familie"),
        "beurteilung": row.get::<Option<String>, _>("beurteilung"),
        "red_flags": row.get::<Option<String>, _>("red_flags"),
        "source_document_id": row.try_get::<Option<Uuid>, _>("source_document_id").unwrap_or_default(),
        "source_document_name": row.try_get::<Option<String>, _>("source_document_name").unwrap_or_default(),
        "source_import_id": row.try_get::<Option<Uuid>, _>("source_import_id").unwrap_or_default(),
        "specialization_ids": row.get::<Vec<Uuid>, _>("specialization_ids"),
        "specializations": row.get::<serde_json::Value, _>("specializations"),
        "anamnese_at": row.get::<chrono::DateTime<chrono::Utc>, _>("anamnese_at").to_rfc3339(),
        "is_active": row.get::<bool, _>("is_active"),
        "created_at": row.get::<chrono::DateTime<chrono::Utc>, _>("created_at").to_rfc3339(),
        "updated_at": row.get::<chrono::DateTime<chrono::Utc>, _>("updated_at").to_rfc3339(),
    })
}

pub(super) fn verlauf_row_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    json!({
        "id": row.get::<Uuid, _>("id"),
        "case_id": row.try_get::<Option<Uuid>, _>("case_id").unwrap_or_default(),
        "provider_id": row.get::<Option<Uuid>, _>("provider_id"),
        "provider_name": row.get::<Option<String>, _>("provider_name"),
        "doctor_id": row.get::<Option<Uuid>, _>("doctor_id"),
        "doctor_name": row.get::<Option<String>, _>("doctor_name"),
        "doctor_title": row.get::<Option<String>, _>("doctor_title"),
        "doctor_fachbereich": row.get::<Option<String>, _>("doctor_fachbereich"),
        "source_document_id": row.get::<Option<Uuid>, _>("source_document_id"),
        "source_document_name": row.get::<Option<String>, _>("source_document_name"),
        "source_import_id": row.get::<Option<Uuid>, _>("source_import_id"),
        "source_candidate_id": row.get::<Option<String>, _>("source_candidate_id"),
        "source_page": row.get::<Option<i32>, _>("source_page"),
        "occurred_on": row.get::<Option<chrono::NaiveDate>, _>("occurred_on").map(|value| value.to_string()),
        "note": row.get::<String, _>("note"),
    })
}

pub(super) async fn clinical_resolve_attribution(
    state: &AppState,
    provider_raw: Option<String>,
    doctor_raw: Option<String>,
) -> Result<(Option<Uuid>, Option<Uuid>), axum::response::Response> {
    let provider_id = clinical_parse_uuid(provider_raw)?;
    let doctor_id = clinical_parse_uuid(doctor_raw)?;

    let attribution_fail = || {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate attribution",
        )
    };

    if let Some(pid) = provider_id {
        let row = sqlx::query("SELECT provider_type, name FROM providers WHERE id = $1")
            .bind(pid)
            .fetch_optional(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, provider_id = %pid, "validate clinical provider");
                attribution_fail()
            })?;
        let Some(row) = row else {
            return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Unknown provider"));
        };
        let provider_type: String = row.try_get("provider_type").map_err(|e| {
            tracing::error!(error = %e, provider_id = %pid, "read clinical provider type");
            attribution_fail()
        })?;
        if provider_type != "medical" {
            let name: String = row.try_get("name").unwrap_or_default();
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                &format!(
                    "Clinical attribution requires a medical provider — \"{name}\" is {provider_type}"
                ),
            ));
        }
    }

    if let Some(did) = doctor_id {
        let doc_row = sqlx::query(
            r#"SELECT p.provider_type, d.name AS doctor_name, p.name AS provider_name
                   FROM provider_doctors d
                   JOIN providers p ON p.id = d.provider_id
                   WHERE d.id = $1"#,
        )
        .bind(did)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, doctor_id = %did, "validate clinical doctor");
            attribution_fail()
        })?;
        let Some(doc_row) = doc_row else {
            return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Unknown doctor"));
        };
        let doc_provider_type: String = doc_row.try_get("provider_type").map_err(|e| {
            tracing::error!(error = %e, doctor_id = %did, "read clinical doctor provider type");
            attribution_fail()
        })?;
        if doc_provider_type != "medical" {
            let doctor_name: String = doc_row.try_get("doctor_name").unwrap_or_default();
            let provider_name: String = doc_row.try_get("provider_name").unwrap_or_default();
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                &format!(
                    "Clinical attribution requires a medical provider — Dr. \"{doctor_name}\" belongs to {doc_provider_type} provider \"{provider_name}\""
                ),
            ));
        }
        if let Some(pid) = provider_id {
            let linked = sqlx::query_scalar::<_, bool>(
                r#"WITH RECURSIVE branch AS (
                    SELECT id FROM providers WHERE id = $1
                    UNION
                    SELECT child.id
                    FROM providers child
                    JOIN branch ON child.parent_provider_id = branch.id
                )
                SELECT EXISTS(
                    SELECT 1
                    FROM provider_doctor_links
                    WHERE provider_id IN (SELECT id FROM branch)
                      AND doctor_id = $2
                )"#,
            )
            .bind(pid)
            .bind(did)
            .fetch_one(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, provider_id = %pid, doctor_id = %did, "validate clinical doctor link");
                attribution_fail()
            })?;
            if !linked {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Doctor does not belong to the selected provider",
                ));
            }
        }
    }

    Ok((provider_id, doctor_id))
}

pub(super) async fn clinical_resolve_treating_doctor(
    state: &AppState,
    doctor_raw: Option<String>,
) -> Result<Option<Uuid>, axum::response::Response> {
    let doctor_id = clinical_parse_uuid(doctor_raw)?;
    let Some(did) = doctor_id else {
        return Ok(None);
    };

    let row = sqlx::query(
        r#"SELECT p.provider_type, d.name AS doctor_name, p.name AS provider_name
           FROM provider_doctors d
           JOIN providers p ON p.id = d.provider_id
           WHERE d.id = $1"#,
    )
    .bind(did)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, doctor_id = %did, "validate treating doctor");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate treating doctor",
        )
    })?;

    let Some(row) = row else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Unknown treating doctor",
        ));
    };
    let provider_type: String = row.try_get("provider_type").map_err(|e| {
        tracing::error!(error = %e, doctor_id = %did, "read treating doctor provider type");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate treating doctor",
        )
    })?;
    if provider_type != "medical" {
        let doctor_name: String = row.try_get("doctor_name").unwrap_or_default();
        let provider_name: String = row.try_get("provider_name").unwrap_or_default();
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!(
                "Treating doctor must belong to a medical provider — Dr. \"{doctor_name}\" belongs to {provider_type} provider \"{provider_name}\""
            ),
        ));
    }

    Ok(Some(did))
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ClinicalFieldVisibility {
    pub(super) diagnosis: bool,
    pub(super) medications: bool,
    pub(super) allergies: bool,
    pub(super) vitals: bool,
}

impl ClinicalFieldVisibility {
    pub(super) fn from_policies(
        policies: &HashMap<String, FieldPolicy>,
        full_access: bool,
    ) -> Self {
        let visible = |field: &str| {
            matches!(
                field_access(policies, field, full_access),
                Some(FieldAccess::Visible)
            )
        };
        Self {
            diagnosis: visible("diagnosis"),
            medications: visible("medications"),
            allergies: visible("allergies"),
            vitals: visible("vitals"),
        }
    }

    pub(crate) fn all_visible(self) -> bool {
        self.diagnosis && self.medications && self.allergies && self.vitals
    }

    pub(super) fn pdf_section_visible(self, section: &str) -> bool {
        match section {
            "warnings" => self.allergies,
            "diagnoses" | "procedures" | "anamnesis" | "examinations" | "follow_up"
            | "assessment" => self.diagnosis,
            "medications" => self.medications,
            "vitals" | "vaccination" => self.vitals,
            _ => true,
        }
    }

    pub(super) fn redact(self, data: &mut Map<String, Value>) -> Vec<&'static str> {
        let mut hidden = Vec::new();
        let mut blank = |data: &mut Map<String, Value>, key: &'static str, empty: Value| {
            if let Some(slot) = data.get_mut(key) {
                *slot = empty;
                hidden.push(key);
            }
        };
        if !self.diagnosis {
            for key in ["diagnoses", "examinations", "procedures", "verlauf"] {
                blank(data, key, json!([]));
            }
            blank(data, "narrative", Value::Null);
        }
        if !self.medications {
            blank(data, "medications", json!([]));
        }
        if !self.allergies {
            for key in ["allergien", "cave", "warnings"] {
                blank(data, key, json!([]));
            }
        }
        if !self.vitals {
            blank(data, "vitals", json!([]));
            blank(data, "impfstatus", Value::Null);
            blank(data, "cave_note", Value::Null);
            if let Some(patient) = data.get_mut("patient").and_then(Value::as_object_mut) {
                patient.remove("clinical_warnings");
            }
        }
        hidden
    }
}

pub(crate) async fn load_clinical_field_visibility(
    state: &AppState,
    auth: &AuthUser,
) -> Result<ClinicalFieldVisibility, axum::response::Response> {
    let policies = load_patient_field_policies(state, auth).await?;
    Ok(ClinicalFieldVisibility::from_policies(
        &policies,
        auth.role.has_full_access(),
    ))
}

pub(super) async fn get_patient_clinical(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> impl IntoResponse {
    require_clinical_record_access(&auth)?;

    if !has_patient_access(&state, &auth, patient_uuid).await? {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }
    let policies = load_patient_field_policies(&state, &auth).await?;
    let field_visibility =
        ClinicalFieldVisibility::from_policies(&policies, auth.role.has_full_access());

    let load_fail = || {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load clinical profile",
        )
    };

    let mut snapshot = state.db.begin().await.map_err(|_| load_fail())?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *snapshot)
        .await
        .map_err(|_| load_fail())?;
    let (revision, cave_note_text): (i64, Option<String>) =
        sqlx::query_as("SELECT clinical_revision, clinical_warnings FROM patients WHERE id = $1")
            .bind(patient_uuid)
            .fetch_one(&mut *snapshot)
            .await
            .map_err(|_| load_fail())?;
    let cave_note = {
        let mut fields = Map::new();
        insert_clinical_warnings_field(
            &mut fields,
            &auth,
            &policies,
            cave_note_text.filter(|text| !text.trim().is_empty()),
        );
        fields.remove("clinical_warnings").unwrap_or(Value::Null)
    };

    let diag_rows = sqlx::query(
        r#"SELECT d.id, d.case_id, d.parent_id, d.kind, d.label, d.icd_code, d.ops_code, d.grade, d.laterality,
                  d.status, d.certainty, d.chronifizierung, d.diagnosed_on, d.note, d.note_visible_to_patient, d.hidden_from_patient, d.red_flags,
                  d.source_mode, d.external_clinic, d.external_doctor, d.external_country,
                  d.source_document_id, d.source_import_id, d.source_candidate_id,
                  COALESCE(dd.original_filename, dd.auto_name) AS source_document_name,
                  d.provider_id, p.name AS provider_name,
                  d.doctor_id, dr.name AS doctor_name, dr.title AS doctor_title, dr.fachbereich AS doctor_fachbereich,
                  d.treating_doctor_id, d.treating_none, td.name AS treating_doctor_name,
                  td.title AS treating_doctor_title, td.fachbereich AS treating_doctor_fachbereich,
                  COALESCE(ds.specialization_ids, ARRAY[]::uuid[]) AS specialization_ids,
                  COALESCE(ds.specializations, '[]'::jsonb) AS specializations
           FROM patient_diagnoses d
           LEFT JOIN providers p ON p.id = d.provider_id
           LEFT JOIN provider_doctors dr ON dr.id = d.doctor_id
           LEFT JOIN provider_doctors td ON td.id = d.treating_doctor_id
           LEFT JOIN documents dd ON dd.id = d.source_document_id
           LEFT JOIN LATERAL (
               SELECT array_agg(ms.id ORDER BY pds.sort_order) AS specialization_ids,
                      jsonb_agg(
                          jsonb_build_object(
                              'id', ms.id,
                              'code', ms.code,
                              'name_en', ms.name_en,
                              'name_de', ms.name_de,
                              'name_ru', ms.name_ru,
                              'is_active', ms.is_active,
                              'sort_order', ms.sort_order
                          ) ORDER BY pds.sort_order
                      ) AS specializations
               FROM patient_diagnosis_specializations pds
               JOIN medical_specializations ms ON ms.id = pds.specialization_id
               WHERE pds.diagnosis_id = d.id
           ) ds ON TRUE
           WHERE d.patient_id = $1
           ORDER BY d.sort_order, d.created_at"#,
    )
    .bind(patient_uuid)
    .fetch_all(&mut *snapshot)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "load patient diagnoses");
        load_fail()
    })?;

    let med_rows = sqlx::query(
        r#"SELECT m.id, m.category, m.wirkstoff, m.handelsname, m.staerke, m.form,
                  m.dose_morgens, m.dose_mittags, m.dose_abends, m.dose_nachts,
                  m.einheit, m.hinweis, m.grund,
                  m.einnahmeform, m.verordnet_am, m.einnahme_von, m.einnahme_bis, m.status,
                  m.apothekenpflichtig, m.rezeptpflichtig, m.btm, m.aut_idem_sperre,
                  m.abgabebeschraenkung, m.sonstige_vermerke,
                  m.on_hold, m.hold_from, m.hold_until, m.hold_note,
                  m.note, m.note_visible_to_patient,
                  m.medication_series_id, m.supersedes_medication_id,
                  m.regimen_fingerprint, m.source_country, m.source_date, m.source_page,
                  m.source_document_id, m.source_import_id, m.source_candidate_id,
                  COALESCE(md.original_filename, md.auto_name) AS source_document_name,
                  m.provider_id, p.name AS provider_name,
                  m.doctor_id, dr.name AS doctor_name, dr.title AS doctor_title, dr.fachbereich AS doctor_fachbereich
           FROM patient_medications m
           LEFT JOIN providers p ON p.id = m.provider_id
           LEFT JOIN provider_doctors dr ON dr.id = m.doctor_id
           LEFT JOIN documents md ON md.id = m.source_document_id
           WHERE m.patient_id = $1 AND m.superseded_at IS NULL
           ORDER BY (COALESCE(m.apothekenpflichtig, false)::int + COALESCE(m.rezeptpflichtig, false)::int + COALESCE(m.btm, false)::int) DESC, m.sort_order, m.created_at"#,
    )
    .bind(patient_uuid)
    .fetch_all(&mut *snapshot)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "load patient medications");
        load_fail()
    })?;

    let exam_rows = sqlx::query(
        r#"SELECT e.id, e.case_id, e.kind, kind.name_de AS kind_name_de, kind.name_ru AS kind_name_ru, e.title, e.performed_on, e.status, e.result, e.note, e.red_flags,
                  e.source_document_id, e.source_import_id, e.source_candidate_id,
                  COALESCE(ed.original_filename, ed.auto_name) AS source_document_name,
                  e.provider_id, p.name AS provider_name,
                  e.doctor_id, dr.name AS doctor_name, dr.title AS doctor_title, dr.fachbereich AS doctor_fachbereich,
                  COALESCE(es.specialization_ids, ARRAY[]::uuid[]) AS specialization_ids,
                  COALESCE(es.specializations, '[]'::jsonb) AS specializations
           FROM patient_examinations e
           LEFT JOIN ref_examination_types kind ON kind.id = e.kind
           LEFT JOIN providers p ON p.id = e.provider_id
           LEFT JOIN provider_doctors dr ON dr.id = e.doctor_id
           LEFT JOIN documents ed ON ed.id = e.source_document_id
           LEFT JOIN LATERAL (
               SELECT array_agg(ms.id ORDER BY pes.sort_order) AS specialization_ids,
                      jsonb_agg(
                          jsonb_build_object(
                              'id', ms.id,
                              'code', ms.code,
                              'name_en', ms.name_en,
                              'name_de', ms.name_de,
                              'name_ru', ms.name_ru,
                              'is_active', ms.is_active,
                              'sort_order', ms.sort_order
                          ) ORDER BY pes.sort_order
                      ) AS specializations
               FROM patient_examination_specializations pes
               JOIN medical_specializations ms ON ms.id = pes.specialization_id
               WHERE pes.examination_id = e.id
           ) es ON TRUE
           WHERE e.patient_id = $1
           ORDER BY e.sort_order, e.created_at"#,
    )
    .bind(patient_uuid)
    .fetch_all(&mut *snapshot)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "load patient examinations");
        load_fail()
    })?;

    let diagnoses = diag_rows
        .into_iter()
        .map(|row| {
            let id = row.get::<Uuid, _>("id");
            json!({
                "id": id,
                "cid": id,
                "case_id": row.get::<Option<Uuid>, _>("case_id"),
                "parent_id": row.get::<Option<Uuid>, _>("parent_id"),
                "kind": row.get::<String, _>("kind"),
                "label": row.get::<String, _>("label"),
                "specialization_ids": row.get::<Vec<Uuid>, _>("specialization_ids"),
                "specializations": row.get::<serde_json::Value, _>("specializations"),
                "icd_code": row.get::<Option<String>, _>("icd_code"),
                "ops_code": row.get::<Option<String>, _>("ops_code"),
                "certainty": row.get::<Option<String>, _>("certainty"),
                "chronifizierung": row.get::<Option<String>, _>("chronifizierung"),
                "grade": row.get::<Option<String>, _>("grade"),
                "laterality": row.get::<Option<String>, _>("laterality"),
                "status": row.get::<String, _>("status"),
                "diagnosed_on": row.get::<Option<String>, _>("diagnosed_on"),
                "note": row.get::<Option<String>, _>("note"),
                "note_visible_to_patient": row.get::<bool, _>("note_visible_to_patient"),
                "hidden_from_patient": row.get::<bool, _>("hidden_from_patient"),
                "red_flags": row.get::<Option<String>, _>("red_flags"),
                "source_mode": row.get::<String, _>("source_mode"),
                "external_clinic": row.get::<Option<String>, _>("external_clinic"),
                "external_doctor": row.get::<Option<String>, _>("external_doctor"),
                "external_country": row.get::<Option<String>, _>("external_country"),
                "source_document_id": row.get::<Option<Uuid>, _>("source_document_id"),
                "source_document_name": row.get::<Option<String>, _>("source_document_name"),
                "source_import_id": row.get::<Option<Uuid>, _>("source_import_id"),
                "source_candidate_id": row.get::<Option<String>, _>("source_candidate_id"),
                "provider_id": row.get::<Option<Uuid>, _>("provider_id"),
                "provider_name": row.get::<Option<String>, _>("provider_name"),
                "doctor_id": row.get::<Option<Uuid>, _>("doctor_id"),
                "doctor_name": row.get::<Option<String>, _>("doctor_name"),
                "doctor_title": row.get::<Option<String>, _>("doctor_title"),
                "doctor_fachbereich": row.get::<Option<String>, _>("doctor_fachbereich"),
                "treating_doctor_id": row.get::<Option<Uuid>, _>("treating_doctor_id"),
                "treating_doctor_name": row.get::<Option<String>, _>("treating_doctor_name"),
                "treating_doctor_title": row.get::<Option<String>, _>("treating_doctor_title"),
                "treating_doctor_fachbereich": row.get::<Option<String>, _>("treating_doctor_fachbereich"),
                "treating_none": row.get::<bool, _>("treating_none"),
            })
        })
        .collect::<Vec<_>>();

    let medications = med_rows
        .into_iter()
        .map(|row| {
            json!({
                "id": row.get::<Uuid, _>("id"),
                "category": row.get::<String, _>("category"),
                "wirkstoff": row.get::<Option<String>, _>("wirkstoff"),
                "handelsname": row.get::<String, _>("handelsname"),
                "staerke": row.get::<Option<String>, _>("staerke"),
                "form": row.get::<Option<String>, _>("form"),
                "dose_morgens": row.get::<Option<String>, _>("dose_morgens"),
                "dose_mittags": row.get::<Option<String>, _>("dose_mittags"),
                "dose_abends": row.get::<Option<String>, _>("dose_abends"),
                "dose_nachts": row.get::<Option<String>, _>("dose_nachts"),
                "einheit": row.get::<Option<String>, _>("einheit"),
                "hinweis": row.get::<Option<String>, _>("hinweis"),
                "grund": row.get::<Option<String>, _>("grund"),
                "einnahmeform": row.get::<Option<String>, _>("einnahmeform"),
                "verordnet_am": row.get::<Option<String>, _>("verordnet_am"),
                "einnahme_von": row.get::<Option<String>, _>("einnahme_von"),
                "einnahme_bis": row.get::<Option<String>, _>("einnahme_bis"),
                "status": row.get::<String, _>("status"),
                "apothekenpflichtig": row.get::<bool, _>("apothekenpflichtig"),
                "rezeptpflichtig": row.get::<bool, _>("rezeptpflichtig"),
                "btm": row.get::<bool, _>("btm"),
                "aut_idem_sperre": row.get::<bool, _>("aut_idem_sperre"),
                "abgabebeschraenkung": row.get::<bool, _>("abgabebeschraenkung"),
                "sonstige_vermerke": row.get::<Option<String>, _>("sonstige_vermerke"),
                "on_hold": row.get::<bool, _>("on_hold"),
                "hold_from": row.get::<Option<String>, _>("hold_from"),
                "hold_until": row.get::<Option<String>, _>("hold_until"),
                "hold_note": row.get::<Option<String>, _>("hold_note"),
                "note": row.get::<Option<String>, _>("note"),
                "note_visible_to_patient": row.get::<bool, _>("note_visible_to_patient"),
                "medication_series_id": row.get::<Uuid, _>("medication_series_id"),
                "supersedes_medication_id": row.get::<Option<Uuid>, _>("supersedes_medication_id"),
                "regimen_fingerprint": row.get::<Option<String>, _>("regimen_fingerprint"),
                "source_country": row.get::<Option<String>, _>("source_country"),
                "source_date": row.get::<Option<chrono::NaiveDate>, _>("source_date"),
                "source_page": row.get::<Option<i32>, _>("source_page"),
                "source_document_id": row.get::<Option<Uuid>, _>("source_document_id"),
                "source_document_name": row.get::<Option<String>, _>("source_document_name"),
                "source_import_id": row.get::<Option<Uuid>, _>("source_import_id"),
                "source_candidate_id": row.get::<Option<String>, _>("source_candidate_id"),
                "provider_id": row.get::<Option<Uuid>, _>("provider_id"),
                "provider_name": row.get::<Option<String>, _>("provider_name"),
                "doctor_id": row.get::<Option<Uuid>, _>("doctor_id"),
                "doctor_name": row.get::<Option<String>, _>("doctor_name"),
                "doctor_title": row.get::<Option<String>, _>("doctor_title"),
                "doctor_fachbereich": row.get::<Option<String>, _>("doctor_fachbereich"),
            })
        })
        .collect::<Vec<_>>();

    let examinations = exam_rows
        .into_iter()
        .map(|row| {
            json!({
                "id": row.get::<Uuid, _>("id"),
                "case_id": row.get::<Option<Uuid>, _>("case_id"),
                "kind": row.get::<Option<String>, _>("kind"),
                "kind_name_de": row.get::<Option<String>, _>("kind_name_de"),
                "kind_name_ru": row.get::<Option<String>, _>("kind_name_ru"),
                "title": row.get::<String, _>("title"),
                "performed_on": row.get::<Option<String>, _>("performed_on"),
                "status": row.get::<String, _>("status"),
                "result": row.get::<Option<String>, _>("result"),
                "note": row.get::<Option<String>, _>("note"),
                "red_flags": row.get::<Option<String>, _>("red_flags"),
                "source_document_id": row.get::<Option<Uuid>, _>("source_document_id"),
                "source_document_name": row.get::<Option<String>, _>("source_document_name"),
                "source_import_id": row.get::<Option<Uuid>, _>("source_import_id"),
                "source_candidate_id": row.get::<Option<String>, _>("source_candidate_id"),
                "specialization_ids": row.get::<Vec<Uuid>, _>("specialization_ids"),
                "specializations": row.get::<serde_json::Value, _>("specializations"),
                "provider_id": row.get::<Option<Uuid>, _>("provider_id"),
                "provider_name": row.get::<Option<String>, _>("provider_name"),
                "doctor_id": row.get::<Option<Uuid>, _>("doctor_id"),
                "doctor_name": row.get::<Option<String>, _>("doctor_name"),
                "doctor_title": row.get::<Option<String>, _>("doctor_title"),
                "doctor_fachbereich": row.get::<Option<String>, _>("doctor_fachbereich"),
            })
        })
        .collect::<Vec<_>>();

    let proc_rows = sqlx::query(
        r#"SELECT p2.id, p2.case_id, p2.label, p2.ops_code, p2.performed_on, p2.note,
                  p2.provider_id, pv.name AS provider_name,
                  p2.doctor_id, dr.name AS doctor_name, dr.title AS doctor_title, dr.fachbereich AS doctor_fachbereich
           FROM patient_procedures p2
           LEFT JOIN providers pv ON pv.id = p2.provider_id
           LEFT JOIN provider_doctors dr ON dr.id = p2.doctor_id
           WHERE p2.patient_id = $1
           ORDER BY p2.sort_order, p2.created_at"#,
    )
    .bind(patient_uuid)
    .fetch_all(&mut *snapshot)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "load patient procedures");
        load_fail()
    })?;

    let procedures = proc_rows
        .into_iter()
        .map(|row| {
            json!({
                "id": row.get::<Uuid, _>("id"),
                "case_id": row.get::<Option<Uuid>, _>("case_id"),
                "label": row.get::<String, _>("label"),
                "ops_code": row.get::<Option<String>, _>("ops_code"),
                "performed_on": row.get::<Option<String>, _>("performed_on"),
                "note": row.get::<Option<String>, _>("note"),
                "provider_id": row.get::<Option<Uuid>, _>("provider_id"),
                "provider_name": row.get::<Option<String>, _>("provider_name"),
                "doctor_id": row.get::<Option<Uuid>, _>("doctor_id"),
                "doctor_name": row.get::<Option<String>, _>("doctor_name"),
                "doctor_title": row.get::<Option<String>, _>("doctor_title"),
                "doctor_fachbereich": row.get::<Option<String>, _>("doctor_fachbereich"),
            })
        })
        .collect::<Vec<_>>();

    let warning_rows = sqlx::query(
        r#"SELECT w.id, w.kind, w.label, w.allergy_category, w.reaction, w.severity, w.note,
                  w.created_at, w.updated_at, w.proof_document_id,
                  COALESCE(pd.original_filename, pd.auto_name) AS proof_document_name
           FROM patient_clinical_warnings w
           LEFT JOIN documents pd ON pd.id = w.proof_document_id
           WHERE w.patient_id = $1
           ORDER BY w.kind,
                    CASE w.allergy_category
                        WHEN 'medication' THEN 0
                        WHEN 'plaster' THEN 1
                        WHEN 'contrast_media' THEN 2
                        WHEN 'iodine' THEN 3
                        WHEN 'latex' THEN 4
                        WHEN 'other' THEN 5
                        WHEN 'none' THEN 7
                        ELSE 6
                    END,
                    w.sort_order,
                    w.created_at,
                    w.id"#,
    )
    .bind(patient_uuid)
    .fetch_all(&mut *snapshot)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "load patient clinical warnings");
        load_fail()
    })?;

    let warning_json = |row: &sqlx::postgres::PgRow| {
        json!({
            "id": row.get::<Uuid, _>("id"),
            "kind": row.get::<String, _>("kind"),
            "label": row.get::<String, _>("label"),
            "allergy_category": row.get::<Option<String>, _>("allergy_category"),
            "reaction": row.get::<Option<String>, _>("reaction"),
            "severity": row.get::<Option<String>, _>("severity"),
            "note": row.get::<Option<String>, _>("note"),
            "created_at": row.get::<chrono::DateTime<chrono::Utc>, _>("created_at"),
            "updated_at": row.get::<chrono::DateTime<chrono::Utc>, _>("updated_at"),
            "proof_document_id": row.get::<Option<Uuid>, _>("proof_document_id"),
            "proof_document_name": row.get::<Option<String>, _>("proof_document_name"),
        })
    };
    let allergien = warning_rows
        .iter()
        .filter(|row| row.get::<String, _>("kind") == "allergie")
        .map(&warning_json)
        .collect::<Vec<_>>();
    let cave = warning_rows
        .iter()
        .filter(|row| row.get::<String, _>("kind") == "cave")
        .map(&warning_json)
        .collect::<Vec<_>>();

    let verlauf_rows = sqlx::query(
        r#"SELECT v.id, v.case_id, v.provider_id, p.name AS provider_name,
                  v.doctor_id, dr.name AS doctor_name, dr.title AS doctor_title, dr.fachbereich AS doctor_fachbereich,
                  v.source_document_id, v.source_import_id, v.source_candidate_id, v.source_page,
                  COALESCE(vd.original_filename, vd.auto_name) AS source_document_name,
                  v.occurred_on, v.note
           FROM patient_clinical_verlauf v
           LEFT JOIN providers p ON p.id = v.provider_id
           LEFT JOIN provider_doctors dr ON dr.id = v.doctor_id
           LEFT JOIN documents vd ON vd.id = v.source_document_id
           WHERE v.patient_id = $1
           ORDER BY v.occurred_on ASC NULLS LAST, v.created_at, v.sort_order"#,
    )
    .bind(patient_uuid)
    .fetch_all(&mut *snapshot)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "load patient verlauf");
        load_fail()
    })?;
    let verlauf = verlauf_rows
        .iter()
        .map(verlauf_row_json)
        .collect::<Vec<_>>();

    let narrative_row = sqlx::query(
        r#"SELECT n.id, n.case_id, n.anamnese_aktuelle, n.anamnese_vorgeschichte, n.anamnese_vegetative, n.anamnese_sozial, n.anamnese_familie,
                  n.beurteilung, n.red_flags, n.source_document_id, n.source_import_id,
                  COALESCE(d.original_filename, d.auto_name) AS source_document_name,
                  n.anamnese_at, n.is_active, n.created_at, n.updated_at,
                  COALESCE(ns.specialization_ids, ARRAY[]::uuid[]) AS specialization_ids,
                  COALESCE(ns.specializations, '[]'::jsonb) AS specializations
           FROM patient_clinical_narrative n
           LEFT JOIN documents d ON d.id = n.source_document_id
           LEFT JOIN LATERAL (
               SELECT array_agg(ms.id ORDER BY pns.sort_order) AS specialization_ids,
                      jsonb_agg(
                          jsonb_build_object(
                              'id', ms.id,
                              'code', ms.code,
                              'name_en', ms.name_en,
                              'name_de', ms.name_de,
                              'name_ru', ms.name_ru,
                              'is_active', ms.is_active,
                              'sort_order', ms.sort_order,
                              'narrative_text', pns.narrative_text,
                              'assessment_text', pns.assessment_text,
                              'checklist', pns.checklist
                          ) ORDER BY pns.sort_order
                      ) AS specializations
               FROM patient_narrative_specializations pns
               JOIN medical_specializations ms ON ms.id = pns.specialization_id
               WHERE pns.narrative_id = n.id
           ) ns ON TRUE
           WHERE n.patient_id = $1 AND n.is_active
           ORDER BY updated_at DESC
           LIMIT 1"#,
    )
    .bind(patient_uuid)
    .fetch_optional(&mut *snapshot)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "load patient narrative");
        load_fail()
    })?;

    let narrative = narrative_row.map(|row| narrative_version_json(&row));

    let impfstatus_row =
        sqlx::query("SELECT status_text, updated_at FROM patient_impfstatus WHERE patient_id = $1")
            .bind(patient_uuid)
            .fetch_optional(&mut *snapshot)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, patient_id = %patient_uuid, "load patient impfstatus");
                load_fail()
            })?;
    let impfstatus = impfstatus_row.map(|row| {
        json!({
            "status_text": row.get::<Option<String>, _>("status_text"),
            "updated_at": row.get::<chrono::DateTime<chrono::Utc>, _>("updated_at").to_rfc3339(),
        })
    });

    let Value::Object(mut record) = json!({
        "revision": revision,
        "diagnoses": diagnoses,
        "medications": medications,
        "examinations": examinations,
        "procedures": procedures,
        "allergien": allergien,
        "cave": cave,
        "cave_note": cave_note,
        "verlauf": verlauf,
        "narrative": narrative,
        "impfstatus": impfstatus,
    }) else {
        return Err(load_fail());
    };
    let hidden_sections = field_visibility.redact(&mut record);
    record.insert("hidden_sections".to_string(), json!(hidden_sections));
    Ok(Json(Value::Object(record)))
}

#[derive(Clone, Copy)]
pub(crate) enum PatientClinicalSection {
    Diagnoses,
    Medications,
    Examinations,
    Narrative,
    Verlauf,
    Procedures,
    ClinicalWarnings,
    Impfstatus,
    Vaccinations,
}

impl PatientClinicalSection {
    pub(super) fn key(self) -> &'static str {
        match self {
            PatientClinicalSection::Diagnoses => "diagnoses",
            PatientClinicalSection::Medications => "medications",
            PatientClinicalSection::Examinations => "examinations",
            PatientClinicalSection::Narrative => "narrative",
            PatientClinicalSection::Verlauf => "verlauf",
            PatientClinicalSection::Procedures => "procedures",
            PatientClinicalSection::ClinicalWarnings => "clinical_warnings",
            PatientClinicalSection::Impfstatus => "impfstatus",
            PatientClinicalSection::Vaccinations => "vaccinations",
        }
    }

    pub(super) fn snapshot_sql(self) -> &'static str {
        match self {
            PatientClinicalSection::Diagnoses => {
                r#"SELECT COALESCE(
                       jsonb_agg(
                           (to_jsonb(t) - 'patient_id') || jsonb_build_object(
                               'specialization_ids', COALESCE(
                                   (SELECT jsonb_agg(s.specialization_id ORDER BY s.sort_order)
                                    FROM patient_diagnosis_specializations s
                                    WHERE s.diagnosis_id = t.id),
                                   '[]'::jsonb
                               )
                           )
                           ORDER BY t.sort_order, t.created_at
                       ),
                       '[]'::jsonb
                   ) AS value
                   FROM patient_diagnoses t WHERE t.patient_id = $1"#
            }
            PatientClinicalSection::Medications => {
                r#"SELECT COALESCE(jsonb_agg(
                       (to_jsonb(t) - 'patient_id' - 'source_raw_text'
                                    - 'source_identifiers' - 'source_field_confidence')
                       ORDER BY t.sort_order, t.created_at
                   ), '[]'::jsonb) AS value
                   FROM patient_medications t WHERE t.patient_id = $1"#
            }
            PatientClinicalSection::Examinations => {
                r#"SELECT COALESCE(
                       jsonb_agg(
                           (to_jsonb(t) - 'patient_id') || jsonb_build_object(
                               'specialization_ids', COALESCE(
                                   (SELECT jsonb_agg(s.specialization_id ORDER BY s.sort_order)
                                    FROM patient_examination_specializations s
                                    WHERE s.examination_id = t.id),
                                   '[]'::jsonb
                               )
                           )
                           ORDER BY t.sort_order, t.created_at
                       ),
                       '[]'::jsonb
                   ) AS value
                   FROM patient_examinations t WHERE t.patient_id = $1"#
            }
            PatientClinicalSection::Narrative => {
                r#"SELECT COALESCE(
                       jsonb_agg(
                           (to_jsonb(t) - 'patient_id') || jsonb_build_object(
                               'specialization_ids', COALESCE(
                                   (SELECT jsonb_agg(s.specialization_id ORDER BY s.sort_order)
                                    FROM patient_narrative_specializations s
                                    WHERE s.narrative_id = t.id),
                                   '[]'::jsonb
                               ),
                               'specializations', COALESCE(
                                   (SELECT jsonb_agg(jsonb_build_object(
                                       'specialization_id', s.specialization_id,
                                       'narrative_text', s.narrative_text,
                                       'assessment_text', s.assessment_text,
                                       'checklist', s.checklist
                                   ) ORDER BY s.sort_order)
                                    FROM patient_narrative_specializations s
                                    WHERE s.narrative_id = t.id),
                                   '[]'::jsonb
                               )
                           )
                           ORDER BY t.anamnese_at DESC, t.updated_at DESC
                       ),
                       '[]'::jsonb
                   ) AS value
                   FROM patient_clinical_narrative t WHERE t.patient_id = $1"#
            }
            PatientClinicalSection::Verlauf => {
                r#"SELECT COALESCE(jsonb_agg((to_jsonb(t) - 'patient_id') ORDER BY t.occurred_on ASC NULLS LAST, t.created_at, t.sort_order), '[]'::jsonb) AS value
                   FROM patient_clinical_verlauf t WHERE t.patient_id = $1"#
            }
            PatientClinicalSection::Procedures => {
                r#"SELECT COALESCE(jsonb_agg((to_jsonb(t) - 'patient_id') ORDER BY t.sort_order, t.created_at), '[]'::jsonb) AS value
                   FROM patient_procedures t WHERE t.patient_id = $1"#
            }
            PatientClinicalSection::ClinicalWarnings => {
                r#"SELECT COALESCE(jsonb_agg((to_jsonb(t) - 'patient_id') ORDER BY t.kind, t.sort_order, t.created_at), '[]'::jsonb) AS value
                   FROM patient_clinical_warnings t WHERE t.patient_id = $1"#
            }
            PatientClinicalSection::Impfstatus => {
                r#"SELECT COALESCE(jsonb_agg(to_jsonb(t) - 'patient_id'), '[]'::jsonb) AS value
                   FROM patient_impfstatus t WHERE t.patient_id = $1"#
            }
            PatientClinicalSection::Vaccinations => {
                r#"SELECT jsonb_build_object(
                       'entries', COALESCE(
                           (SELECT jsonb_agg((to_jsonb(t) - 'patient_id')
                                             ORDER BY t.vaccinated_on, t.created_at, t.id)
                            FROM patient_vaccinations t WHERE t.patient_id = $1),
                           '[]'::jsonb
                       ),
                       'status_overrides', COALESCE(
                           (SELECT jsonb_agg((to_jsonb(o) - 'patient_id')
                                             ORDER BY o.disease, o.disease_other)
                            FROM patient_vaccination_status_overrides o WHERE o.patient_id = $1),
                           '[]'::jsonb
                       )
                   ) AS value"#
            }
        }
    }
}

pub(super) async fn resolve_patient_case_attribution(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_uuid: Uuid,
    value: Option<String>,
) -> Result<Option<Uuid>, axum::response::Response> {
    let Some(case_id) = clinical_parse_uuid(value)? else {
        return Ok(None);
    };
    let belongs = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM cases WHERE id = $1 AND patient_id = $2)",
    )
    .bind(case_id)
    .bind(patient_uuid)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, case_id = %case_id, "validate case attribution");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
    })?;
    if !belongs {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Case does not belong to this patient",
        ));
    }
    Ok(Some(case_id))
}

pub(super) fn version_log_case_id(used: &std::collections::HashSet<Uuid>) -> Option<Uuid> {
    if used.len() != 1 {
        return None;
    }
    used.iter().next().copied()
}

pub(crate) async fn load_patient_clinical_record_export(
    state: &AppState,
    patient_uuid: Uuid,
) -> Result<serde_json::Value, sqlx::Error> {
    async fn fetch_section(
        db: &sqlx::PgPool,
        patient_uuid: Uuid,
        section: PatientClinicalSection,
    ) -> Result<serde_json::Value, sqlx::Error> {
        sqlx::query_scalar::<_, serde_json::Value>(section.snapshot_sql())
            .bind(patient_uuid)
            .fetch_one(db)
            .await
    }

    let (
        diagnoses,
        medications,
        examinations,
        narrative,
        verlauf,
        procedures,
        clinical_warnings,
        impfstatus,
        vaccinations,
        vitals,
    ) = tokio::try_join!(
        fetch_section(&state.db, patient_uuid, PatientClinicalSection::Diagnoses),
        fetch_section(&state.db, patient_uuid, PatientClinicalSection::Medications),
        fetch_section(&state.db, patient_uuid, PatientClinicalSection::Examinations),
        fetch_section(&state.db, patient_uuid, PatientClinicalSection::Narrative),
        fetch_section(&state.db, patient_uuid, PatientClinicalSection::Verlauf),
        fetch_section(&state.db, patient_uuid, PatientClinicalSection::Procedures),
        fetch_section(
            &state.db,
            patient_uuid,
            PatientClinicalSection::ClinicalWarnings,
        ),
        fetch_section(&state.db, patient_uuid, PatientClinicalSection::Impfstatus),
        fetch_section(&state.db, patient_uuid, PatientClinicalSection::Vaccinations),
        sqlx::query_scalar::<_, serde_json::Value>(
            r#"SELECT COALESCE(jsonb_agg((to_jsonb(t) - 'patient_id') ORDER BY t.measured_at DESC), '[]'::jsonb)
               FROM patient_vital_measurements t WHERE t.patient_id = $1"#,
        )
        .bind(patient_uuid)
        .fetch_one(&state.db),
    )?;

    let mut record = serde_json::Map::new();
    for (section, value) in [
        (PatientClinicalSection::Diagnoses, diagnoses),
        (PatientClinicalSection::Medications, medications),
        (PatientClinicalSection::Examinations, examinations),
        (PatientClinicalSection::Narrative, narrative),
        (PatientClinicalSection::Verlauf, verlauf),
        (PatientClinicalSection::Procedures, procedures),
        (PatientClinicalSection::ClinicalWarnings, clinical_warnings),
        (PatientClinicalSection::Impfstatus, impfstatus),
        (PatientClinicalSection::Vaccinations, vaccinations),
    ] {
        record.insert(section.key().to_string(), value);
    }
    record.insert("vitals".to_string(), vitals);
    Ok(serde_json::Value::Object(record))
}

pub(crate) async fn load_patient_section_snapshot(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_uuid: Uuid,
    section: PatientClinicalSection,
) -> Result<serde_json::Value, sqlx::Error> {
    let row = sqlx::query(section.snapshot_sql())
        .bind(patient_uuid)
        .fetch_one(&mut **tx)
        .await?;
    Ok(row.get::<serde_json::Value, _>("value"))
}

pub(crate) async fn load_patient_clinical_retention_years(state: &AppState, default: i64) -> i64 {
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

#[allow(clippy::too_many_arguments)]
pub(crate) async fn patient_version_log(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    patient_uuid: Uuid,
    user_id: Uuid,
    section: PatientClinicalSection,
    case_id: Option<Uuid>,
    retention_years: i64,
    old_value: serde_json::Value,
    new_value: serde_json::Value,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO patient_clinical_versions (patient_id, changed_by, section, case_id, old_value, new_value)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(patient_uuid)
    .bind(user_id)
    .bind(section.key())
    .bind(case_id)
    .bind(old_value)
    .bind(new_value)
    .execute(&mut **tx)
    .await?;
    sqlx::query(
        "UPDATE patients
         SET last_clinical_update_at = now(),
             clinical_retention_until = GREATEST(
                 COALESCE(clinical_retention_until, now()),
                 now() + ($2 * interval '1 year')
             )
         WHERE id = $1",
    )
    .bind(patient_uuid)
    .bind(retention_years.max(1))
    .execute(&mut **tx)
    .await?;
    Ok(())
}
