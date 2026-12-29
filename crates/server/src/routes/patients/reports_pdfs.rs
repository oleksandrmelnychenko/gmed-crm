use super::*;

#[derive(Deserialize)]
pub(super) struct PatientLabelQuery {
    pub(super) format: Option<String>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct PatientLabelFormat {
    pub(crate) id: &'static str,
    pub(crate) label: &'static str,
    pub(crate) width_mm: i32,
    pub(crate) height_mm: i32,
}

#[derive(Debug, Clone)]
pub(crate) struct PatientLabelAgencySettings {
    pub(crate) name: String,
    pub(crate) care_of: String,
    pub(crate) address: Option<String>,
    pub(crate) phone: Option<String>,
    pub(crate) email: Option<String>,
    pub(crate) website: Option<String>,
}

pub(crate) const PATIENT_LABEL_FORMATS: [PatientLabelFormat; 3] = [
    PatientLabelFormat {
        id: "compact-90x48",
        label: "Compact 90 x 48 mm",
        width_mm: 90,
        height_mm: 48,
    },
    PatientLabelFormat {
        id: "standard-105x74",
        label: "Standard 105 x 74 mm",
        width_mm: 105,
        height_mm: 74,
    },
    PatientLabelFormat {
        id: "sheet-70x37",
        label: "Sheet 70 x 36 mm",
        width_mm: 70,
        height_mm: 36,
    },
];

pub(super) fn patient_label_format_json(format: PatientLabelFormat) -> Value {
    json!({
        "id": format.id,
        "label": format.label,
        "width_mm": format.width_mm,
        "height_mm": format.height_mm,
    })
}

#[allow(clippy::result_large_err)]
pub(super) fn resolve_patient_label_format(
    requested: Option<&str>,
) -> Result<PatientLabelFormat, axum::response::Response> {
    let requested = requested.unwrap_or(PATIENT_LABEL_FORMATS[0].id);

    PATIENT_LABEL_FORMATS
        .iter()
        .copied()
        .find(|format| format.id == requested)
        .ok_or_else(|| {
            err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid patient label format",
            )
        })
}

pub(super) fn normalize_setting_text_value(value: Option<&str>) -> Option<String> {
    let normalized = value?.trim();
    (!normalized.is_empty()).then(|| normalized.to_string())
}

pub(crate) fn patient_label_salutation(gender: &str) -> &'static str {
    match gender {
        "male" => "Herr",
        "female" => "Frau",
        "diverse" => "Div",
        _ => "",
    }
}

pub(super) fn resolve_country_abbreviation(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let normalized = trimmed.to_lowercase();
    if let Some(code) = match normalized.as_str() {
        "de" | "deu" | "germany" | "deutschland" => Some("DE"),
        "at" | "aut" | "austria" | "oesterreich" | "osterreich" | "österreich" => Some("AT"),
        "ch" | "che" | "switzerland" | "schweiz" | "suisse" => Some("CH"),
        "ua" | "ukr" | "ukraine" | "ukraina" => Some("UA"),
        "pl" | "pol" | "poland" | "polska" => Some("PL"),
        "tr" | "tur" | "turkey" | "turkiye" | "tuerkei" | "türkei" => Some("TR"),
        "fr" | "fra" | "france" => Some("FR"),
        "it" | "ita" | "italy" | "italia" => Some("IT"),
        "es" | "esp" | "spain" | "espana" | "españa" => Some("ES"),
        "nl" | "nld" | "netherlands" | "niederlande" => Some("NL"),
        "be" | "bel" | "belgium" | "belgien" => Some("BE"),
        "cz" | "cze" | "czechia" | "czech republic" | "tschechien" => Some("CZ"),
        "gb" | "gbr" | "uk" | "united kingdom" | "great britain" => Some("GB"),
        "us" | "usa" | "united states" | "united states of america" => Some("US"),
        _ => None,
    } {
        return Some(code.to_string());
    }

    let words = trimmed
        .split(|ch: char| !ch.is_alphabetic())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>();
    if words.len() > 1 {
        let initials = words
            .iter()
            .filter_map(|word| word.chars().next())
            .take(3)
            .collect::<String>()
            .to_uppercase();
        if !initials.is_empty() {
            return Some(initials);
        }
    }

    let compact = trimmed
        .chars()
        .filter(|ch| ch.is_alphabetic())
        .take(3)
        .collect::<String>()
        .to_uppercase();
    if compact.is_empty() {
        None
    } else {
        Some(compact)
    }
}

pub(crate) fn patient_label_country_code(
    nationality: Option<&str>,
    residence_country: Option<&str>,
) -> Option<String> {
    nationality
        .and_then(resolve_country_abbreviation)
        .or_else(|| residence_country.and_then(resolve_country_abbreviation))
}

pub(crate) async fn load_patient_label_agency_settings(
    state: &AppState,
) -> Result<PatientLabelAgencySettings, axum::response::Response> {
    let rows = sqlx::query(
        r#"SELECT key, value #>> '{}' AS value_text
           FROM system_settings
           WHERE key IN (
               'agency_name',
               'agency_care_of',
               'agency_address',
               'agency_phone',
               'agency_email',
               'agency_website'
           )"#,
    )
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "Failed to load patient label agency settings");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient label settings",
        )
    })?;

    let mut values = HashMap::new();
    for row in rows {
        let key = row.try_get::<String, _>("key").map_err(|e| {
            tracing::error!(error = %e, "Failed to read patient label settings key");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load patient label settings",
            )
        })?;
        let value = row
            .try_get::<Option<String>, _>("value_text")
            .map_err(|e| {
                tracing::error!(error = %e, "Failed to read patient label settings value");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load patient label settings",
                )
            })?;

        if let Some(value) = normalize_setting_text_value(value.as_deref()) {
            values.insert(key, value);
        }
    }

    let name = values.get("agency_name").cloned().ok_or_else(|| {
        tracing::error!("Required patient label setting agency_name is missing");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Patient label agency profile is incomplete",
        )
    })?;
    let care_of = values.get("agency_care_of").cloned().ok_or_else(|| {
        tracing::error!("Required patient label setting agency_care_of is missing");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Patient label agency profile is incomplete",
        )
    })?;

    Ok(PatientLabelAgencySettings {
        name,
        care_of,
        address: values.get("agency_address").cloned(),
        phone: values.get("agency_phone").cloned(),
        email: values.get("agency_email").cloned(),
        website: values.get("agency_website").cloned(),
    })
}

pub(super) fn patient_pdf_brand(
    agency: PatientLabelAgencySettings,
) -> crate::services::patient_pdf_brand::PatientPdfBrand {
    crate::services::patient_pdf_brand::PatientPdfBrand {
        name: agency.name,
        responsible_person: agency.care_of,
        address: agency.address,
        phone: agency.phone,
        email: agency.email,
        website: agency.website,
    }
}

pub(super) async fn get_patient_label(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Query(query): Query<PatientLabelQuery>,
) -> Result<Json<Value>, axum::response::Response> {
    auth.require_any_role(&[Role::Ceo, Role::PatientManager, Role::CeoAssistant])?;
    ensure_patient_visible(&state, &auth, patient_uuid).await?;

    let format = resolve_patient_label_format(query.format.as_deref())?;
    let agency = load_patient_label_agency_settings(&state).await?;

    let patient = sqlx::query(
        r#"SELECT patient_id, title, first_name, last_name, birth_date, gender,
                  nationality, residence_country, insurance_provider
           FROM patients
           WHERE id = $1"#,
    )
    .bind(patient_uuid)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to load patient label");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient label",
        )
    })?;

    let Some(patient) = patient else {
        return Err(err(StatusCode::NOT_FOUND, "Patient not found"));
    };

    let patient_id = patient.try_get::<String, _>("patient_id").map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to parse patient label patient_id");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient label",
        )
    })?;
    let title = patient
        .try_get::<Option<String>, _>("title")
        .unwrap_or_default();
    let first_name = patient.try_get::<String, _>("first_name").map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to parse patient label first_name");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient label",
        )
    })?;
    let last_name = patient.try_get::<String, _>("last_name").map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to parse patient label last_name");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient label",
        )
    })?;
    let birth_date = patient
        .try_get::<chrono::NaiveDate, _>("birth_date")
        .map(|value| value.to_string())
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to parse patient label birth_date");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load patient label",
            )
        })?;
    let gender = patient.try_get::<String, _>("gender").map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to parse patient label gender");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient label",
        )
    })?;
    let nationality = patient
        .try_get::<Option<String>, _>("nationality")
        .unwrap_or_default();
    let residence_country = patient
        .try_get::<Option<String>, _>("residence_country")
        .unwrap_or_default();
    let insurance_provider = patient
        .try_get::<Option<String>, _>("insurance_provider")
        .unwrap_or_default();
    let country_code =
        patient_label_country_code(nationality.as_deref(), residence_country.as_deref());

    let payload = json!({
        "patient_id": patient_id,
        "title": title,
        "salutation": patient_label_salutation(&gender),
        "first_name": first_name,
        "last_name": last_name,
        "birth_date": birth_date,
        "country_code": country_code.clone(),
        "insurance_provider": insurance_provider,
        "agency": {
            "name": agency.name,
            "care_of": agency.care_of,
            "address": agency.address,
            "phone": agency.phone,
            "email": agency.email,
        },
        "format": patient_label_format_json(format),
        "available_formats": PATIENT_LABEL_FORMATS
            .iter()
            .copied()
            .map(patient_label_format_json)
            .collect::<Vec<_>>(),
        "generated_at": chrono::Utc::now().to_rfc3339(),
    });

    state.audit_sender.try_send(audit::domain_event(
        "generate_patient_label",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "format": format.id,
            "country_code": country_code,
        }),
    ));

    Ok(Json(payload))
}

pub(super) async fn get_patient_label_pdf(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Query(query): Query<PatientLabelQuery>,
) -> Result<axum::response::Response, axum::response::Response> {
    use crate::services::patient_label_pdf as label_pdf;

    auth.require_any_role(&[Role::Ceo, Role::PatientManager, Role::CeoAssistant])?;
    ensure_patient_visible(&state, &auth, patient_uuid).await?;

    let format = resolve_patient_label_format(query.format.as_deref())?;
    let failed = |e: &dyn std::fmt::Display| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to load patient label");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient label",
        )
    };
    let (agency, patient) = tokio::try_join!(load_patient_label_agency_settings(&state), async {
        sqlx::query(
            r#"SELECT patient_id, first_name, last_name, birth_date, gender,
                          insurance_type, insurance_provider, nationality,
                          COALESCE(citizenships, ARRAY[]::text[]) AS citizenships
                   FROM patients
                   WHERE id = $1"#,
        )
        .bind(patient_uuid)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| failed(&e))
    },)?;
    let patient = patient.ok_or_else(|| err(StatusCode::NOT_FOUND, "Patient not found"))?;

    let patient_number: String = patient.try_get("patient_id").map_err(|e| failed(&e))?;
    let gender: Option<String> = patient.try_get("gender").map_err(|e| failed(&e))?;
    let insurance_type: Option<String> =
        patient.try_get("insurance_type").map_err(|e| failed(&e))?;
    let insurance_provider: Option<String> = patient
        .try_get("insurance_provider")
        .map_err(|e| failed(&e))?;
    let citizenships: Vec<String> = patient.try_get("citizenships").map_err(|e| failed(&e))?;
    let nationality: Option<String> = patient.try_get("nationality").map_err(|e| failed(&e))?;
    let (kt1, kt2) =
        label_pdf::cost_bearer_codes(insurance_type.as_deref(), insurance_provider.as_deref());
    let nationality_code = label_pdf::label_nationality_code(&citizenships, nationality.as_deref());
    let data = label_pdf::PatientLabelData {
        patient_number: patient_number.clone(),
        salutation: patient_label_salutation(gender.as_deref().unwrap_or_default()).to_string(),
        last_name: patient
            .try_get::<Option<String>, _>("last_name")
            .map_err(|e| failed(&e))?
            .unwrap_or_default(),
        first_name: patient
            .try_get::<Option<String>, _>("first_name")
            .map_err(|e| failed(&e))?
            .unwrap_or_default(),
        birth_date: patient
            .try_get::<Option<chrono::NaiveDate>, _>("birth_date")
            .map_err(|e| failed(&e))?
            .map(|date| date.format("%d.%m.%Y").to_string()),
        kt1,
        kt2,
        nationality_code: nationality_code.clone(),
    };
    let label_agency = label_pdf::PatientLabelAgency {
        care_of: agency.care_of.clone(),
        address_lines: label_pdf::agency_address_lines(agency.address.as_deref()),
        phone: agency.phone.clone(),
        email: agency.email.clone(),
    };

    let is_sheet = format.id == "sheet-70x37";
    let width_mm = format.width_mm as f32;
    let height_mm = format.height_mm as f32;
    let rendered = tokio::task::spawn_blocking(move || {
        if is_sheet {
            label_pdf::build_label_sheet_pdf(&data, &label_agency)
        } else {
            label_pdf::build_single_label_pdf(&data, width_mm, height_mm)
        }
    })
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to join patient label PDF task");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to render patient label",
        )
    })?;
    let bytes = match rendered {
        Ok(bytes) => bytes,
        Err(label_pdf::LABEL_DOES_NOT_FIT) => {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                label_pdf::LABEL_DOES_NOT_FIT,
            ));
        }
        Err(message) => {
            tracing::error!(error = message, patient_id = %patient_uuid, "Failed to render patient label PDF");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to render patient label",
            ));
        }
    };

    state.audit_sender.try_send(audit::domain_event(
        "generate_patient_label",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "format": format.id,
            "output": "pdf",
            "bytes": bytes.len(),
            "nationality_code": nationality_code,
        }),
    ));

    let slug: String = patient_number
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let slug = slug.trim_matches('-');
    let size = format!(
        "{}-{}x{}",
        format.id.split('-').next().unwrap_or(format.id),
        format.width_mm,
        format.height_mm
    );
    let filename = if slug.is_empty() {
        format!("etikett-{size}.pdf")
    } else {
        format!("etikett-{slug}-{size}.pdf")
    };

    Ok((
        [
            (
                axum::http::header::CACHE_CONTROL,
                "private, no-store".to_string(),
            ),
            (
                axum::http::header::CONTENT_TYPE,
                "application/pdf".to_string(),
            ),
            (
                axum::http::header::CONTENT_DISPOSITION,
                crate::content_disposition::inline(&filename),
            ),
        ],
        bytes,
    )
        .into_response())
}

pub(crate) async fn load_clinical_report_data(
    state: &AppState,
    patient_uuid: Uuid,
    today: &str,
) -> Result<Option<Value>, sqlx::Error> {
    sqlx::query_scalar::<_, Value>(
        r#"SELECT jsonb_build_object(
               'patient', jsonb_build_object(
                   'first_name', p.first_name,
                   'last_name', p.last_name,
                   'birth_date', p.birth_date,
                   'patient_id', p.patient_id,
                   'clinical_warnings', p.clinical_warnings
               ),
               'diagnoses', COALESCE((
                   SELECT jsonb_agg(
                       to_jsonb(r) || jsonb_build_object(
                           'provider_name', pr.name, 'doctor_name', d.name, 'doctor_title', d.title,
                           'doctor_fachbereich', d.fachbereich,
                           'source_document_name', COALESCE(doc.original_filename, doc.auto_name)
                       )
                       ORDER BY r.sort_order, r.created_at, r.id
                   )
                   FROM patient_diagnoses r
                   LEFT JOIN providers pr ON pr.id = r.provider_id
                   LEFT JOIN provider_doctors d ON d.id = r.doctor_id
                   LEFT JOIN documents doc ON doc.id = (to_jsonb(r)->>'source_document_id')::uuid
                   WHERE r.patient_id = $1
               ), '[]'::jsonb),
               'procedures', COALESCE((
                   SELECT jsonb_agg(
                       to_jsonb(r) || jsonb_build_object(
                           'provider_name', pr.name, 'doctor_name', d.name, 'doctor_title', d.title,
                           'doctor_fachbereich', d.fachbereich,
                           'source_document_name', COALESCE(doc.original_filename, doc.auto_name)
                       )
                       ORDER BY r.sort_order, r.created_at, r.id
                   )
                   FROM patient_procedures r
                   LEFT JOIN providers pr ON pr.id = r.provider_id
                   LEFT JOIN provider_doctors d ON d.id = r.doctor_id
                   LEFT JOIN documents doc ON doc.id = (to_jsonb(r)->>'source_document_id')::uuid
                   WHERE r.patient_id = $1
               ), '[]'::jsonb),
               'examinations', COALESCE((
                   SELECT jsonb_agg(
                       to_jsonb(r) || jsonb_build_object(
                           'provider_name', pr.name, 'doctor_name', d.name, 'doctor_title', d.title,
                           'doctor_fachbereich', d.fachbereich,
                           'source_document_name', COALESCE(doc.original_filename, doc.auto_name)
                       )
                       ORDER BY r.sort_order, r.created_at, r.id
                   )
                   FROM patient_examinations r
                   LEFT JOIN providers pr ON pr.id = r.provider_id
                   LEFT JOIN provider_doctors d ON d.id = r.doctor_id
                   LEFT JOIN documents doc ON doc.id = (to_jsonb(r)->>'source_document_id')::uuid
                   WHERE r.patient_id = $1
               ), '[]'::jsonb),
               'verlauf', COALESCE((
                   SELECT jsonb_agg(
                       to_jsonb(r) || jsonb_build_object(
                           'provider_name', pr.name, 'doctor_name', d.name, 'doctor_title', d.title,
                           'doctor_fachbereich', d.fachbereich,
                           'source_document_name', COALESCE(doc.original_filename, doc.auto_name)
                       )
                       ORDER BY r.occurred_on NULLS LAST, r.sort_order, r.created_at, r.id
                   )
                   FROM patient_clinical_verlauf r
                   LEFT JOIN providers pr ON pr.id = r.provider_id
                   LEFT JOIN provider_doctors d ON d.id = r.doctor_id
                   LEFT JOIN documents doc ON doc.id = (to_jsonb(r)->>'source_document_id')::uuid
                   WHERE r.patient_id = $1
               ), '[]'::jsonb),
               'medications', COALESCE((
                   SELECT jsonb_agg(
                       to_jsonb(r) || jsonb_build_object(
                           'provider_name', pr.name, 'doctor_name', d.name, 'doctor_title', d.title,
                           'doctor_fachbereich', d.fachbereich,
                           'source_document_name', COALESCE(doc.original_filename, doc.auto_name)
                       )
                       ORDER BY r.sort_order, r.created_at, r.id
                   )
                   FROM patient_medications r
                   LEFT JOIN providers pr ON pr.id = r.provider_id
                   LEFT JOIN provider_doctors d ON d.id = r.doctor_id
                   LEFT JOIN documents doc ON doc.id = (to_jsonb(r)->>'source_document_id')::uuid
                   WHERE r.patient_id = $1
                     AND r.superseded_at IS NULL
                     AND r.status = 'aktiv'
                     AND NOT COALESCE(r.on_hold, false)
                     AND (NULLIF(BTRIM(r.einnahme_von), '') IS NULL OR BTRIM(r.einnahme_von) <= $2)
                     AND (NULLIF(BTRIM(r.einnahme_bis), '') IS NULL OR BTRIM(r.einnahme_bis) >= $2)
               ), '[]'::jsonb),
               'warnings', COALESCE((
                   SELECT jsonb_agg(
                       to_jsonb(w)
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
                           w.sort_order, w.created_at, w.id
                   )
                   FROM patient_clinical_warnings w
                   WHERE w.patient_id = $1
               ), '[]'::jsonb),
               'recommendations', COALESCE((
                   SELECT jsonb_agg(
                       to_jsonb(r) || jsonb_build_object(
                           'doctor_name', dr.name, 'doctor_title', dr.title, 'doctor_fachbereich', dr.fachbereich,
                           'provider_name', pr.name, 'source_document_name', COALESCE(d.original_filename, d.auto_name)
                       )
                       ORDER BY r.created_at, r.id
                   )
                   FROM patient_recommendations r
                   LEFT JOIN provider_doctors dr ON dr.id = r.source_doctor_id
                   LEFT JOIN providers pr ON pr.id = dr.provider_id
                   LEFT JOIN documents d ON d.id = r.source_document_id
                   WHERE r.patient_id = $1
               ), '[]'::jsonb),
               'vitals', COALESCE((
                   SELECT jsonb_agg(latest_vital.item)
                   FROM (
                       SELECT to_jsonb(v) || jsonb_build_object(
                           'source_document_name', COALESCE(d.original_filename, d.auto_name),
                           'glucose_mmol', round(v.glucose_mmol::numeric, 1)
                       ) AS item
                       FROM patient_vital_measurements v
                       LEFT JOIN documents d ON d.id = v.source_document_id
                       WHERE v.patient_id = $1
                       ORDER BY v.measured_at DESC, v.created_at DESC, v.id
                       LIMIT 1
                   ) latest_vital
               ), '[]'::jsonb),
               'narrative', (
                   SELECT to_jsonb(n) || jsonb_build_object(
                       'source_document_name', COALESCE(d.original_filename, d.auto_name),
                       'specializations', COALESCE((
                           SELECT jsonb_agg(jsonb_build_object('name_ru', ms.name_ru, 'name_de', ms.name_de,
                               'code', ms.code, 'narrative_text', ns.narrative_text, 'assessment_text', ns.assessment_text)
                               ORDER BY ns.sort_order, ms.id)
                           FROM patient_narrative_specializations ns
                           JOIN medical_specializations ms ON ms.id = ns.specialization_id
                           WHERE ns.narrative_id = n.id), '[]'::jsonb))
                   FROM patient_clinical_narrative n
                   LEFT JOIN documents d ON d.id = n.source_document_id
                   WHERE n.patient_id = $1 AND n.is_active
                   ORDER BY n.updated_at DESC, n.id
                   LIMIT 1
               ),
               'impfstatus', (
                   SELECT jsonb_build_object('status_text', status_text)
                   FROM patient_impfstatus
                   WHERE patient_id = $1
                   LIMIT 1
               )
           )
           FROM patients p
           WHERE p.id = $1"#,
    )
    .bind(patient_uuid)
    .bind(today)
    .fetch_optional(&state.db)
    .await
}

pub(super) async fn get_patient_clinical_pdf(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Query(query): Query<PatientPdfQuery>,
) -> axum::response::Response {
    if let Err(e) = require_clinical_record_access(&auth) {
        return e;
    }
    match has_patient_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let russian = match query.lang.as_deref().unwrap_or("de") {
        "ru" => true,
        "de" => false,
        _ => return err(StatusCode::BAD_REQUEST, "Unsupported PDF language"),
    };
    const CLINICAL_PDF_SECTIONS: [&str; 11] = [
        "warnings",
        "diagnoses",
        "procedures",
        "anamnesis",
        "examinations",
        "follow_up",
        "assessment",
        "recommendations",
        "medications",
        "vitals",
        "vaccination",
    ];
    let included_sections = match query.sections.as_deref() {
        None => None,
        Some(raw) => {
            let sections = raw
                .split(',')
                .map(str::trim)
                .filter(|section| !section.is_empty())
                .map(str::to_owned)
                .collect::<Vec<_>>();
            let unique = sections.iter().collect::<HashSet<_>>();
            if sections.is_empty()
                || unique.len() != sections.len()
                || sections
                    .iter()
                    .any(|section| !CLINICAL_PDF_SECTIONS.contains(&section.as_str()))
            {
                return err(StatusCode::BAD_REQUEST, "Unsupported clinical PDF section");
            }
            Some(sections)
        }
    };
    let field_visibility = match load_clinical_field_visibility(&state, &auth).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    let included_sections = match included_sections {
        Some(sections) => sections,
        None => CLINICAL_PDF_SECTIONS
            .iter()
            .map(|section| (*section).to_owned())
            .collect(),
    }
    .into_iter()
    .filter(|section| field_visibility.pdf_section_visible(section))
    .collect::<Vec<_>>();
    if included_sections.is_empty() {
        return err(StatusCode::FORBIDDEN, "Insufficient permissions");
    }
    let included_sections = Some(included_sections);
    let now = chrono::Utc::now().with_timezone(&chrono_tz::Europe::Berlin);
    let data = match load_clinical_report_data(
        &state,
        patient_uuid,
        &now.format("%Y-%m-%d").to_string(),
    )
    .await
    {
        Ok(Some(data)) => data,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Patient not found"),
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_uuid, "load clinical report snapshot");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build clinical PDF",
            );
        }
    };
    let data = match data {
        Value::Object(mut map) => {
            field_visibility.redact(&mut map);
            Value::Object(map)
        }
        other => other,
    };
    let (printed_by, brand, specialization_labels) = match tokio::try_join!(
        async {
            sqlx::query_scalar::<_, Option<String>>("SELECT name FROM users WHERE id = $1")
                .bind(auth.user_id)
                .fetch_optional(&state.db)
                .await
                .map(|name| {
                    name.flatten()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| "GMED".into())
                })
                .map_err(|error| {
                    tracing::error!(error = %error, "load clinical PDF issuer");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to build clinical PDF",
                    )
                })
        },
        async {
            load_patient_label_agency_settings(&state)
                .await
                .map(patient_pdf_brand)
        },
        async {
            crate::services::specialization_labels::load(&state.db)
                .await
                .map_err(|error| {
                    tracing::error!(error = %error, "load specialization labels for clinical PDF");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to build clinical PDF",
                    )
                })
        },
    ) {
        Ok(values) => values,
        Err(response) => return response,
    };
    let identifier = data["patient"]["patient_id"].as_str().unwrap_or_default();
    let slug: String = identifier
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let slug = slug.trim_matches('-');
    let filename = if slug.is_empty() {
        "medizinische-zusammenfassung.pdf".into()
    } else {
        format!("medizinische-zusammenfassung-{slug}.pdf")
    };
    let context = crate::services::patient_clinical_pdf::ClinicalReportContext {
        russian,
        data,
        printed_by,
        printed_on: now.format("%d.%m.%Y %H:%M").to_string(),
        brand,
        included_sections,
        specialization_labels,
    };
    let bytes = match tokio::task::spawn_blocking(move || {
        crate::services::patient_clinical_pdf::build_clinical_report_pdf(&context)
    })
    .await
    {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(error)) => {
            tracing::error!(error, patient_id = %patient_uuid, "render clinical PDF");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build clinical PDF",
            );
        }
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_uuid, "join clinical PDF render task");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to build clinical PDF",
            );
        }
    };
    state.audit_sender.try_send(audit::domain_event(
        "export_patient_clinical_pdf",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({"bytes": bytes.len(), "language": if russian { "ru" } else { "de" }}),
    ));
    (
        [
            (
                axum::http::header::CONTENT_TYPE,
                "application/pdf".to_owned(),
            ),
            (
                axum::http::header::CACHE_CONTROL,
                "private, no-store".to_owned(),
            ),
            (
                axum::http::header::CONTENT_DISPOSITION,
                crate::content_disposition::attachment(&filename),
            ),
        ],
        bytes,
    )
        .into_response()
}

#[derive(Deserialize, Default)]
pub(super) struct PatientPdfQuery {
    pub(super) lang: Option<String>,
    pub(super) sections: Option<String>,
}

pub(super) async fn get_patient_lab_results_pdf(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Query(query): Query<PatientPdfQuery>,
) -> axum::response::Response {
    if let Err(response) = require_clinical_record_access(&auth) {
        return response;
    }
    match has_patient_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    match load_clinical_field_visibility(&state, &auth).await {
        Ok(visibility) if visibility.vitals => {}
        Ok(_) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let russian = match query.lang.as_deref().unwrap_or("de") {
        "ru" => true,
        "de" => false,
        _ => return err(StatusCode::BAD_REQUEST, "Unsupported document language"),
    };
    let tx = |ru, de| if russian { ru } else { de };
    let fail = || {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to build laboratory results PDF",
        )
    };

    let (patient, rows) = match tokio::try_join!(
        async {
            sqlx::query(
                "SELECT first_name, last_name, birth_date, patient_id FROM patients WHERE id = $1",
            )
            .bind(patient_uuid)
            .fetch_optional(&state.db)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, patient_id = %patient_uuid, "load patient for laboratory results PDF");
                fail()
            })
        },
        async {
            sqlx::query(
                r#"SELECT lr.measured_at, lr.measured_at_precision, lr.panel, lr.laboratory_name,
                          lab_analyte_name(lr.analyte_name) AS analyte_name, lr.result_text, lr.numeric_result, lr.comparator, lr.unit,
                          lr.reference_text, lr.reference_low, lr.reference_high,
                          lr.interpretation_note, lr.abnormal_flag, lr.source_document_id,
                          COALESCE(d.original_filename, d.auto_name) AS source_document_name
                   FROM patient_lab_results lr
                   LEFT JOIN documents d ON d.id = lr.source_document_id
                   WHERE lr.patient_id = $1 AND lr.deleted_at IS NULL
                   ORDER BY lr.measured_at DESC, lr.panel NULLS LAST, lr.created_at, lr.analyte_name"#,
            )
            .bind(patient_uuid)
            .fetch_all(&state.db)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, patient_id = %patient_uuid, "load laboratory results PDF rows");
                fail()
            })
        },
    ) {
        Ok(values) => values,
        Err(response) => return response,
    };
    let Some(patient) = patient else {
        return err(StatusCode::NOT_FOUND, "Patient not found");
    };
    if rows.is_empty() {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "lab_results_empty");
    }

    let (issuer, brand_result) = tokio::join!(
        async {
            sqlx::query_scalar::<_, Option<String>>("SELECT name FROM users WHERE id = $1")
                .bind(auth.user_id)
                .fetch_optional(&state.db)
                .await
                .ok()
                .flatten()
                .flatten()
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| "GMED".into())
        },
        load_patient_label_agency_settings(&state),
    );
    let brand = match brand_result {
        Ok(agency) => patient_pdf_brand(agency),
        Err(response) => return response,
    };
    let first_name = patient
        .try_get::<Option<String>, _>("first_name")
        .ok()
        .flatten()
        .unwrap_or_default();
    let last_name = patient
        .try_get::<Option<String>, _>("last_name")
        .ok()
        .flatten()
        .unwrap_or_default();
    let patient_identifier = patient
        .try_get::<Option<String>, _>("patient_id")
        .ok()
        .flatten()
        .unwrap_or_default();
    let birth_date = patient
        .try_get::<Option<chrono::NaiveDate>, _>("birth_date")
        .ok()
        .flatten()
        .map(|date| date.format("%d.%m.%Y").to_string())
        .unwrap_or_else(|| "-".into());

    let text = |row: &PgRow, key: &str| {
        row.try_get::<Option<String>, _>(key)
            .ok()
            .flatten()
            .unwrap_or_default()
    };
    let number = |row: &PgRow, key: &str| {
        row.try_get::<Option<f64>, _>(key)
            .ok()
            .flatten()
            .map(|value| value.to_string())
            .unwrap_or_default()
    };
    // The paper follows what the office decided for the screens.
    let decisions = async {
        let categories = sqlx::query_as::<_, (String, String, String)>(
            "SELECT analyte_key, kind, category FROM ref_lab_analyte_categories",
        )
        .fetch_all(&state.db)
        .await?;
        let units = sqlx::query_as::<_, (String, String)>(
            "SELECT analyte_key, unit FROM ref_lab_analyte_units",
        )
        .fetch_all(&state.db)
        .await?;
        Ok::<_, sqlx::Error>((
            categories
                .into_iter()
                .map(|(key, kind, category)| ((key, kind), category))
                .collect::<std::collections::HashMap<_, _>>(),
            units
                .into_iter()
                .collect::<std::collections::HashMap<_, _>>(),
        ))
    }
    .await;
    let (categories, chosen_units) = match decisions {
        Ok(decisions) => decisions,
        Err(error) => {
            tracing::error!(error = %error, "load laboratory directory for PDF");
            return fail();
        }
    };
    let measure = |row: &PgRow, key: &str| row.try_get::<Option<f64>, _>(key).ok().flatten();
    let mut units_in_use = lab_presentation::UnitsInUse::default();
    for row in &rows {
        units_in_use.note(
            &text(row, "analyte_name"),
            &text(row, "unit"),
            measure(row, "numeric_result"),
        );
    }
    let entries = rows
        .iter()
        .map(|row| {
            let measured_at = row.get::<chrono::DateTime<chrono::Utc>, _>("measured_at");
            let measured_at = measured_at.with_timezone(&chrono_tz::Europe::Berlin);
            let measured_at_precision = text(row, "measured_at_precision");
            // Midnight stands for a sheet that names no time.
            let measured = if measured_at_precision == "date"
                || measured_at.time() == chrono::NaiveTime::MIN
            {
                measured_at.format("%d.%m.%Y").to_string()
            } else {
                measured_at.format("%d.%m.%Y %H:%M").to_string()
            };
            let result_text = text(row, "result_text");
            let result = if result_text.trim().is_empty() {
                format!(
                    "{} {}",
                    text(row, "comparator"),
                    number(row, "numeric_result")
                )
                .trim()
                .to_owned()
            } else {
                result_text
            };
            let reference_text = text(row, "reference_text");
            let reference = if reference_text.trim().is_empty() {
                crate::services::patient_lab_results_pdf::format_reference_bounds(
                    &number(row, "reference_low"),
                    &number(row, "reference_high"),
                )
            } else {
                reference_text
            };
            let analyte = text(row, "analyte_name");
            let analyte_key = analyte
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase();
            let printed_unit = text(row, "unit");
            let panel = text(row, "panel");
            let numeric = measure(row, "numeric_result");
            let converted = chosen_units.get(&analyte_key).and_then(|unit| {
                let shown = |value: f64| {
                    lab_presentation::converted(&analyte, value, &printed_unit, unit)
                        .map(lab_presentation::rounded)
                };
                // The same unit in another spelling keeps its printed value.
                if lab_presentation::unit_key(unit) == lab_presentation::unit_key(&printed_unit) {
                    return Some((result.clone(), unit.clone(), reference.clone()));
                }
                let value = shown(numeric?)?;
                let bound = |key: &str| {
                    measure(row, key)
                        .and_then(shown)
                        .map(|value| value.to_string())
                        .unwrap_or_default()
                };
                let comparator = text(row, "comparator");
                let comparator = comparator.trim().trim_start_matches('=');
                // "< 5,7" and "<= 5,7" are two norms: the limit stays what was printed.
                let equal = if reference.contains(['=', '≤', '≥']) {
                    "="
                } else {
                    ""
                };
                let shown_reference = match (bound("reference_low"), bound("reference_high")) {
                    (low, high) if low.is_empty() && high.is_empty() => String::new(),
                    (low, high) if low.is_empty() => format!("<{equal}{high}"),
                    (low, high) if high.is_empty() => format!(">{equal}{low}"),
                    (low, high) => format!("{low}-{high}"),
                };
                Some((
                    format!("{comparator}{value}"),
                    unit.clone(),
                    shown_reference,
                ))
            });
            let was_converted = converted.is_some();
            let (result, unit, reference) =
                converted.unwrap_or_else(|| (result, printed_unit.clone(), reference));
            // A value without a unit stands with the others, where it can only be theirs.
            let unit = if unit.trim().is_empty() {
                units_in_use.unit_of(&analyte, numeric).unwrap_or(unit)
            } else {
                unit
            };
            let printed_unit = if printed_unit.trim().is_empty() {
                unit.clone()
            } else {
                printed_unit
            };
            let result = lab_presentation::result_text(&result, numeric.filter(|_| !was_converted));
            let kind = lab_presentation::analyte_kind(&analyte, &printed_unit, &panel);
            let category = lab_presentation::category(
                &analyte,
                &printed_unit,
                &panel,
                categories
                    .get(&(analyte_key.clone(), kind.to_string()))
                    .map(String::as_str),
                russian,
            );
            let flag = text(row, "abnormal_flag");
            let localized_flag = match flag.as_str() {
                "normal" => tx("Норма", "Normal"),
                "low" => tx("Ниже нормы", "Erniedrigt"),
                "high" => tx("Выше нормы", "Erhöht"),
                "abnormal" => tx("Отклонение", "Auffällig"),
                _ => tx("Не определено", "Nicht bestimmt"),
            };
            crate::services::patient_lab_results_pdf::LabResultEntry {
                measured_date: measured_at.date_naive(),
                source_document_id: row
                    .try_get::<Option<Uuid>, _>("source_document_id")
                    .ok()
                    .flatten(),
                source_document_name: text(row, "source_document_name"),
                row_key: format!(
                    "{:03}\u{1}{}\u{1}{}\u{1}{}",
                    category.order,
                    category.label,
                    lab_presentation::loose_key(&analyte),
                    lab_presentation::unit_key(&unit)
                ),
                reference_key: lab_presentation::reference_key(&reference),
                cells: [
                    measured,
                    category.label,
                    text(row, "laboratory_name"),
                    analyte,
                    result,
                    unit,
                    lab_presentation::reference_text(&reference),
                    localized_flag.into(),
                    text(row, "interpretation_note"),
                ],
                flag: match flag.as_str() {
                    "normal" => crate::services::patient_lab_results_pdf::LabResultFlag::Normal,
                    "low" | "high" | "abnormal" => {
                        crate::services::patient_lab_results_pdf::LabResultFlag::Abnormal
                    }
                    _ => crate::services::patient_lab_results_pdf::LabResultFlag::Unknown,
                },
            }
        })
        .collect();

    let now = chrono::Utc::now().with_timezone(&chrono_tz::Europe::Berlin);
    let context = crate::services::patient_lab_results_pdf::LabResultsContext {
        russian,
        patient_name: format!("{first_name} {last_name}").trim().into(),
        patient_identifier: patient_identifier.clone(),
        birth_date,
        printed_by: issuer,
        printed_on: now.format("%d.%m.%Y %H:%M").to_string(),
        entries,
        brand,
    };
    let bytes = match tokio::task::spawn_blocking(move || {
        crate::services::patient_lab_results_pdf::build_lab_results_pdf(&context)
    })
    .await
    {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(error)) => {
            tracing::error!(error, patient_id = %patient_uuid, "render laboratory results PDF");
            return fail();
        }
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_uuid, "join laboratory results PDF render task");
            return fail();
        }
    };
    state.audit_sender.try_send(audit::domain_event(
        "export_patient_lab_results_pdf",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({ "bytes": bytes.len(), "result_count": rows.len(), "language": if russian { "ru" } else { "de" } }),
    ));
    let slug = patient_identifier
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' {
                character
            } else {
                '-'
            }
        })
        .collect::<String>();
    let slug = slug.trim_matches('-');
    let filename = if slug.is_empty() {
        "laborergebnisse.pdf".to_string()
    } else {
        format!("laborergebnisse-{slug}.pdf")
    };
    (
        [
            (
                axum::http::header::CACHE_CONTROL,
                "private, no-store".into(),
            ),
            (axum::http::header::CONTENT_TYPE, "application/pdf".into()),
            (
                axum::http::header::CONTENT_DISPOSITION,
                crate::content_disposition::attachment(&filename),
            ),
        ],
        bytes,
    )
        .into_response()
}

pub(super) async fn get_patient_medikationsplan_pdf(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Query(query): Query<PatientPdfQuery>,
) -> axum::response::Response {
    if let Err(e) = require_clinical_record_access(&auth) {
        return e;
    }
    match has_patient_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }
    match load_clinical_field_visibility(&state, &auth).await {
        Ok(visibility) if visibility.medications => {}
        Ok(_) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }

    if query
        .lang
        .as_deref()
        .is_some_and(|lang| !matches!(lang, "ru" | "de"))
    {
        return err(StatusCode::BAD_REQUEST, "Unsupported document language");
    }
    let russian = query.lang.as_deref() == Some("ru");
    let tx = |ru, de| if russian { ru } else { de };
    let today = crate::app_time::today();
    let fail = || {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to build Medikationsplan PDF",
        )
    };

    let today_str = today.format("%Y-%m-%d").to_string();
    let (patient, med_rows) = match tokio::try_join!(
        async {
            sqlx::query(
                "SELECT first_name, last_name, birth_date, gender, patient_id FROM patients WHERE id = $1",
            )
            .bind(patient_uuid)
            .fetch_optional(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, patient_id = %patient_uuid, "load patient for Medikationsplan");
                fail()
            })
        },
        async {
            sqlx::query(
                r#"SELECT m.category, m.wirkstoff, m.handelsname, m.staerke, m.form,
                          m.dose_morgens, m.dose_mittags, m.dose_abends, m.dose_nachts,
                          m.einheit, m.hinweis, m.grund, m.einnahmeform, m.einnahme_von,
                          m.einnahme_bis, m.sonstige_vermerke,
                          d.name AS prescribed_by_name, d.title AS prescribed_by_title
                   FROM patient_medications m
                   LEFT JOIN provider_doctors d ON d.id = m.doctor_id
                   WHERE m.patient_id = $1 AND m.superseded_at IS NULL
                     AND m.status = 'aktiv' AND NOT COALESCE(m.on_hold, false)
                     AND (NULLIF(BTRIM(m.einnahme_von), '') IS NULL OR BTRIM(m.einnahme_von) <= $2)
                     AND (NULLIF(BTRIM(m.einnahme_bis), '') IS NULL OR BTRIM(m.einnahme_bis) >= $2)
                   ORDER BY (COALESCE(m.apothekenpflichtig, false)::int + COALESCE(m.rezeptpflichtig, false)::int + COALESCE(m.btm, false)::int) DESC, m.sort_order, m.created_at"#,
            )
            .bind(patient_uuid)
            .bind(&today_str)
            .fetch_all(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, patient_id = %patient_uuid, "load medications for Medikationsplan");
                fail()
            })
        },
    ) {
        Ok(values) => values,
        Err(response) => return response,
    };
    let Some(patient) = patient else {
        return err(StatusCode::NOT_FOUND, "Patient not found");
    };

    if med_rows.is_empty() {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "medication_plan_empty");
    }

    let (issuer_row, brand_result) = tokio::join!(
        async {
            sqlx::query(
                r#"SELECT name,
                          (SELECT value #>> '{}' FROM system_settings WHERE key = 'agency_name') AS agency_name
                   FROM users
                   WHERE id = $1"#,
            )
            .bind(auth.user_id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten()
        },
        load_patient_label_agency_settings(&state),
    );
    let brand = match brand_result {
        Ok(agency) => patient_pdf_brand(agency),
        Err(response) => return response,
    };
    let issuer_name = issuer_row
        .as_ref()
        .and_then(|r| r.try_get::<Option<String>, _>("name").ok().flatten())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            issuer_row
                .as_ref()
                .and_then(|r| r.try_get::<Option<String>, _>("agency_name").ok().flatten())
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or_else(|| "System".to_string());
    let first_name: String = patient.try_get("first_name").unwrap_or_default();
    let last_name: String = patient.try_get("last_name").unwrap_or_default();
    let mrn: String = patient.try_get("patient_id").unwrap_or_default();
    let dob = patient
        .try_get::<Option<chrono::NaiveDate>, _>("birth_date")
        .ok()
        .flatten()
        .map(|date| date.format("%d.%m.%Y").to_string())
        .unwrap_or_else(|| "-".into());
    let entries = med_rows
        .iter()
        .map(|row| {
            let value = |key: &str| {
                row.try_get::<Option<String>, _>(key)
                    .ok()
                    .flatten()
                    .unwrap_or_default()
            };
            let mut notes = Vec::new();
            for key in ["hinweis", "sonstige_vermerke"] {
                let text = value(key);
                if !text.trim().is_empty() {
                    notes.push(text);
                }
            }
            let prescribed_by = [value("prescribed_by_title"), value("prescribed_by_name")]
                .into_iter()
                .filter(|text| !text.trim().is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            if !prescribed_by.is_empty() {
                notes.push(prescribed_by);
            }
            for (key, label) in [
                ("einnahme_von", tx("Приём с", "Einnahme ab")),
                ("einnahme_bis", tx("Приём до", "Einnahme bis")),
            ] {
                let raw = value(key);
                if !raw.trim().is_empty() {
                    let date = chrono::NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d")
                        .map(|date| date.format("%d.%m.%Y").to_string())
                        .unwrap_or(raw);
                    notes.push(format!("{label}: {date}"));
                }
            }
            let form = [
                crate::services::medication_labels::dosage_form_label(&value("form"), russian),
                crate::services::medication_labels::route_label(&value("einnahmeform"), russian),
            ]
            .into_iter()
            .filter(|text| !text.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n");
            crate::services::patient_medication_pdf::MedicationPlanEntry {
                category: value("category"),
                cells: [
                    value("wirkstoff"),
                    value("handelsname"),
                    value("staerke"),
                    form,
                    value("dose_morgens"),
                    value("dose_mittags"),
                    value("dose_abends"),
                    value("dose_nachts"),
                    notes.join("\n"),
                    value("grund"),
                ],
            }
        })
        .collect();
    let context = crate::services::patient_medication_pdf::MedicationPlanContext {
        russian,
        patient_name: format!("{first_name} {last_name}").trim().into(),
        patient_identifier: mrn.clone(),
        birth_date: dob,
        printed_by: issuer_name,
        printed_on: today.format("%d.%m.%Y").to_string(),
        entries,
        brand,
    };
    let bytes = match tokio::task::spawn_blocking(move || {
        crate::services::patient_medication_pdf::build_medication_plan_pdf(&context)
    })
    .await
    {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(error)) => {
            tracing::error!(error, patient_id = %patient_uuid, "render patient medication plan");
            return fail();
        }
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_uuid, "join patient medication plan PDF render task");
            return fail();
        }
    };

    state.audit_sender.try_send(audit::domain_event(
        "export_patient_medikationsplan_pdf",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({ "bytes": bytes.len(), "medication_count": med_rows.len(), "language": if russian { "ru" } else { "de" } }),
    ));

    let slug: String = mrn
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let slug = slug.trim_matches('-');
    let filename = if slug.is_empty() {
        "medikationsplan.pdf".to_string()
    } else {
        format!("medikationsplan-{slug}.pdf")
    };

    (
        [
            (
                axum::http::header::CACHE_CONTROL,
                "private, no-store".to_string(),
            ),
            (
                axum::http::header::CONTENT_TYPE,
                "application/pdf".to_string(),
            ),
            (
                axum::http::header::CONTENT_DISPOSITION,
                crate::content_disposition::attachment(&filename),
            ),
        ],
        bytes,
    )
        .into_response()
}
