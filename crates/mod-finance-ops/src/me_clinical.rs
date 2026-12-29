//! The patient's own medical record in the portal (owner decision 2026-11-28:
//! the patient reads it at once, without a release by staff).
//!
//! `GET /me/clinical` answers with a fixed list of fields per section. What
//! staff keep for themselves never leaves the server here: CAVE warnings,
//! notes and red flags of an entry, the course of treatment, risk scores, the
//! doctor's assessment, sources of an import and who recorded an entry.
//! The anamnesis, the symptoms and the pain records stay with staff too
//! (owner 2026-11-28: both blocks left the patient cabinet).
//! Recommendations have their own release rule (`/me/recommendations`).
//! `vitals_history` carries the measured values over time for the charts of
//! the overview.

use axum::{
    Extension, Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Map, Value, json};

use gmed_domain::role::Role;
use gmed_server_core::auth::middleware::AuthUser;
use gmed_server_core::state::AppState;

pub trait MeClinicalDeps: Clone + Send + Sync + 'static {
    fn resolve_self_patient_id(
        &self,
        state: &AppState,
        auth: &AuthUser,
    ) -> impl std::future::Future<Output = Result<uuid::Uuid, Response>> + Send;

    fn load_vaccination_overview(
        &self,
        db: &sqlx::PgPool,
        patient_id: uuid::Uuid,
    ) -> impl std::future::Future<
        Output = Result<(Vec<Value>, Option<chrono::DateTime<chrono::Utc>>), sqlx::Error>,
    > + Send;

    fn load_clinical_report_data(
        &self,
        state: &AppState,
        patient_id: uuid::Uuid,
        today: &str,
    ) -> impl std::future::Future<Output = Result<Option<Value>, sqlx::Error>> + Send;
}

pub fn router_with_deps<D: MeClinicalDeps>(deps: D) -> Router<AppState> {
    Router::new().route(
        "/me/clinical",
        get(move |state, auth| get_my_clinical(state, auth, deps.clone())),
    )
}

async fn get_my_clinical<D: MeClinicalDeps>(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    deps: D,
) -> Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }
    let patient_id = match deps.resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
    let gate = match crate::patient_portal_closure::gate_for(&state, patient_id).await {
        Ok(gate) => gate,
        Err(resp) => return resp,
    };
    match portal_clinical_view_with_deps(&deps, &state, patient_id).await {
        Ok(mut view) => {
            crate::patient_portal_closure::apply_clinical_gate(&mut view, &gate);
            Json(view).into_response()
        }
        Err(resp) => resp,
    }
}

/// The medical record as the portal shows it (`GET /me/clinical`); the
/// closing dialog of the patient card lists its non-empty sections.
pub async fn portal_clinical_view_with_deps<D: MeClinicalDeps>(
    deps: &D,
    state: &AppState,
    patient_id: uuid::Uuid,
) -> Result<Value, Response> {
    let today = chrono::Utc::now()
        .with_timezone(&chrono_tz::Europe::Berlin)
        .format("%Y-%m-%d")
        .to_string();
    // The measurements over time for the overview's charts: the values and
    // their day only, never the note, the source or who recorded them.
    let vitals = match sqlx::query_scalar::<_, Value>(
        "SELECT jsonb_build_object(
             'measured_at', v.measured_at, 'weight_kg', v.weight_kg, 'bmi', v.bmi,
             'bp_systolic', v.bp_systolic, 'bp_diastolic', v.bp_diastolic,
             'heart_rate', v.heart_rate, 'temperature_c', v.temperature_c,
             'oxygen_saturation', v.oxygen_saturation,
             'glucose_mmol', v.glucose_mmol, 'steps', v.steps,
             'sleep_hours', v.sleep_hours, 'waist_cm', v.waist_cm)
         FROM patient_vital_measurements v
         WHERE v.patient_id = $1
         ORDER BY v.measured_at DESC, v.created_at DESC, v.id
         LIMIT 200",
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    {
        Ok(mut rows) => {
            rows.reverse();
            rows
        }
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_id, "load my vital measurements");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load the medical record",
            ));
        }
    };
    // The head of the record: the patient's own master data and the doctors
    // named in the record (the treating ones first).
    let extras = async {
        let patient = sqlx::query_scalar::<_, Value>(
            "SELECT jsonb_build_object('birth_date', birth_date, 'gender', gender,
                 'phone', phone_primary, 'email', email)
             FROM patients WHERE id = $1",
        )
        .bind(patient_id)
        .fetch_optional(&state.db)
        .await?;
        // Only doctors the patient has already been with or who prescribed
        // something (owner 2026-11-28, 2026-12-13): a visit that took place
        // (completed, or its day is over), a medication already started, a
        // recommendation shown to the patient, or a record dated today or
        // earlier. A doctor of a visit still ahead («from the plan») is not
        // named.
        let doctors = sqlx::query_scalar::<_, Value>(
            "SELECT jsonb_build_object('id', dr.id, 'name', dr.name, 'title', dr.title,
                 'fachbereich', dr.fachbereich, 'fachbereich_ru', max(ms.name_ru),
                 'fachbereich_de', max(ms.name_de), 'treating', bool_or(s.treating))
             FROM (
                 SELECT doctor_id, true AS treating FROM appointments
                  WHERE patient_id = $1 AND doctor_id IS NOT NULL
                    AND status <> 'cancelled'
                    AND ((status = 'completed' AND date <= $2::date) OR date < $2::date)
                 UNION ALL
                 SELECT adp.doctor_id, true AS treating
                   FROM appointment_doctor_participants adp
                   JOIN appointments a ON a.id = adp.appointment_id
                  WHERE a.patient_id = $1
                    AND a.status <> 'cancelled'
                    AND ((a.status = 'completed' AND a.date <= $2::date) OR a.date < $2::date)
                 UNION ALL
                 SELECT doctor_id, true FROM patient_medications
                  WHERE patient_id = $1 AND doctor_id IS NOT NULL AND superseded_at IS NULL
                    AND (NULLIF(BTRIM(einnahme_von), '') IS NULL
                         OR BTRIM(einnahme_von) !~ '^\\d{4}-\\d{2}-\\d{2}'
                         OR LEFT(BTRIM(einnahme_von), 10) <= $2)
                 UNION ALL
                 SELECT source_doctor_id, true FROM patient_recommendations
                  WHERE patient_id = $1 AND source_doctor_id IS NOT NULL
                    AND portal_visible = true
                    AND status NOT IN ('cancelled', 'superseded')
                 UNION ALL
                 SELECT doctor_id, false FROM patient_diagnoses
                  WHERE patient_id = $1 AND doctor_id IS NOT NULL
                    AND NOT hidden_from_patient
                    AND (
                        NULLIF(BTRIM(diagnosed_on), '') IS NULL
                        OR (CASE
                                WHEN BTRIM(diagnosed_on) ~ '^\\d{4}-\\d{2}-\\d{2}' THEN LEFT(BTRIM(diagnosed_on), 10)
                                WHEN BTRIM(diagnosed_on) ~ '^\\d{2}\\.\\d{2}\\.\\d{4}' THEN
                                    SUBSTRING(BTRIM(diagnosed_on) FROM 7 FOR 4) || '-' ||
                                    SUBSTRING(BTRIM(diagnosed_on) FROM 4 FOR 2) || '-' ||
                                    SUBSTRING(BTRIM(diagnosed_on) FROM 1 FOR 2)
                                ELSE NULL
                            END) <= $2
                    )
                 UNION ALL
                 SELECT doctor_id, false FROM patient_procedures
                  WHERE patient_id = $1 AND doctor_id IS NOT NULL
                    AND (CASE
                            WHEN BTRIM(performed_on) ~ '^\\d{4}-\\d{2}-\\d{2}' THEN LEFT(BTRIM(performed_on), 10)
                            WHEN BTRIM(performed_on) ~ '^\\d{2}\\.\\d{2}\\.\\d{4}' THEN
                                SUBSTRING(BTRIM(performed_on) FROM 7 FOR 4) || '-' ||
                                SUBSTRING(BTRIM(performed_on) FROM 4 FOR 2) || '-' ||
                                SUBSTRING(BTRIM(performed_on) FROM 1 FOR 2)
                            ELSE NULL
                        END) <= $2
                 UNION ALL
                 SELECT doctor_id, false FROM patient_examinations
                  WHERE patient_id = $1 AND doctor_id IS NOT NULL
                    AND (CASE
                            WHEN BTRIM(performed_on) ~ '^\\d{4}-\\d{2}-\\d{2}' THEN LEFT(BTRIM(performed_on), 10)
                            WHEN BTRIM(performed_on) ~ '^\\d{2}\\.\\d{2}\\.\\d{4}' THEN
                                SUBSTRING(BTRIM(performed_on) FROM 7 FOR 4) || '-' ||
                                SUBSTRING(BTRIM(performed_on) FROM 4 FOR 2) || '-' ||
                                SUBSTRING(BTRIM(performed_on) FROM 1 FOR 2)
                            ELSE NULL
                        END) <= $2
             ) s
             JOIN provider_doctors dr ON dr.id = s.doctor_id
             LEFT JOIN medical_specializations ms ON ms.code = dr.fachbereich
             GROUP BY dr.id, dr.name, dr.title, dr.fachbereich
             ORDER BY dr.name",
        )
        .bind(patient_id)
        .bind(&today)
        .fetch_all(&state.db)
        .await?;
        // The whole medication list with its state (active, paused, ended),
        // without the staff's hold note and remarks.
        let medication_list = sqlx::query_scalar::<_, Value>(
            "SELECT jsonb_build_object('id', m.id, 'category', m.category,
                 'handelsname', m.handelsname, 'wirkstoff', m.wirkstoff, 'staerke', m.staerke,
                 'form', m.form, 'dose_morgens', m.dose_morgens, 'dose_mittags', m.dose_mittags,
                 'dose_abends', m.dose_abends, 'dose_nachts', m.dose_nachts, 'einheit', m.einheit,
                 'einnahmeform', m.einnahmeform, 'hinweis', m.hinweis, 'grund', m.grund,
                 'einnahme_von', m.einnahme_von, 'einnahme_bis', m.einnahme_bis,
                 'status', m.status, 'on_hold', COALESCE(m.on_hold, false),
                 'hold_from', m.hold_from, 'hold_until', m.hold_until,
                 'note', CASE WHEN m.note_visible_to_patient THEN m.note END)
             FROM patient_medications m
             WHERE m.patient_id = $1 AND m.superseded_at IS NULL
             ORDER BY (COALESCE(m.apothekenpflichtig, false)::int + COALESCE(m.rezeptpflichtig, false)::int + COALESCE(m.btm, false)::int) DESC, m.sort_order, m.created_at, m.id",
        )
        .bind(patient_id)
        .fetch_all(&state.db)
        .await?;
        let lab_results = sqlx::query_scalar::<_, Value>(
            "SELECT jsonb_build_object('id', lr.id, 'measured_at', lr.measured_at,
                 'panel', lr.panel, 'laboratory_name', lr.laboratory_name,
                 'analyte_name', lab_analyte_name(lr.analyte_name), 'result_text', lr.result_text,
                 'numeric_result', lr.numeric_result, 'comparator', lr.comparator,
                 'unit', lr.unit, 'reference_text', lr.reference_text,
                 'reference_low', lr.reference_low, 'reference_high', lr.reference_high,
                 'abnormal_flag', lr.abnormal_flag)
             FROM patient_lab_results lr
             WHERE lr.patient_id = $1 AND lr.deleted_at IS NULL
             ORDER BY lr.measured_at DESC, lr.panel NULLS LAST, lr.created_at, lr.analyte_name
             LIMIT 500",
        )
        .bind(patient_id)
        .fetch_all(&state.db)
        .await?;
        // One category per analyte for everybody, as the office set it.
        let lab_categories = sqlx::query_scalar::<_, Value>(
            "SELECT jsonb_build_object('analyte_key', analyte_key, 'kind', kind, 'category', category)
               FROM ref_lab_analyte_categories ORDER BY analyte_key, kind",
        )
        .fetch_all(&state.db)
        .await?;
        let lab_units = sqlx::query_scalar::<_, Value>(
            "SELECT jsonb_build_object('analyte_key', analyte_key, 'unit', unit)
               FROM ref_lab_analyte_units ORDER BY analyte_key",
        )
        .fetch_all(&state.db)
        .await?;
        // The vaccination status per disease and the section's last change
        // («Für den Patienten»): statuses and dates only, never the lot,
        // the vaccinating site, the note or the proof document.
        let (overview, vaccinations_updated_at) =
            deps.load_vaccination_overview(&state.db, patient_id).await?;
        let vaccination_overview = overview
            .iter()
            .map(|row| pick(row, VACCINATION_OVERVIEW_FIELDS))
            .collect::<Vec<_>>();
        // The date only with something to show (a cleared section keeps its
        // version trail).
        let vaccinations_updated_at = vaccinations_updated_at
            .filter(|_| !vaccination_overview.is_empty())
            .map(|at| at.to_rfc3339());
        Ok::<_, sqlx::Error>((
            patient.unwrap_or(Value::Null),
            doctors,
            medication_list,
            lab_results,
            lab_categories,
            lab_units,
            vaccination_overview,
            vaccinations_updated_at,
        ))
    }
    .await;
    let (
        patient,
        doctors,
        medication_list,
        lab_results,
        lab_categories,
        lab_units,
        vaccination_overview,
        vaccinations_updated_at,
    ) = match extras {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_id, "load my record head");
            return Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load the medical record",
            ));
        }
    };
    match deps
        .load_clinical_report_data(state, patient_id, &today)
        .await
    {
        Ok(Some(data)) => {
            let mut view = patient_clinical_view(&data, &today);
            view["vitals_history"] = json!(vitals);
            view["patient"] = patient;
            view["doctors"] = json!(doctors);
            view["medication_list"] = json!(medication_list);
            view["lab_results"] = json!(lab_results);
            view["lab_categories"] = json!(lab_categories);
            view["lab_units"] = json!(lab_units);
            view["vaccination_overview"] = json!(vaccination_overview);
            view["vaccination_updated_at"] = json!(vaccinations_updated_at);
            Ok(view)
        }
        Ok(None) => Err(err(
            StatusCode::NOT_FOUND,
            "Linked patient record not found",
        )),
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_id, "load my clinical record");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load the medical record",
            ))
        }
    }
}

fn err(status: StatusCode, message: &str) -> Response {
    (
        status,
        Json(json!({
            "error": status.canonical_reason().unwrap_or("error").to_lowercase(),
            "message": message,
        })),
    )
        .into_response()
}

const VACCINATION_OVERVIEW_FIELDS: &[&str] = &[
    "disease",
    "disease_other",
    "status",
    "primary_done",
    "required_doses",
    "seasonal",
    "last_vaccinated_on",
    "next_booster_due",
];

const DIAGNOSIS_FIELDS: &[&str] = &[
    "id",
    "parent_id",
    "kind",
    "label",
    "icd_code",
    "grade",
    "laterality",
    "status",
    "certainty",
    "diagnosed_on",
    "provider_name",
    "doctor_name",
    "doctor_title",
];
const ALLERGY_FIELDS: &[&str] = &["id", "label", "allergy_category", "reaction", "severity"];
const MEDICATION_FIELDS: &[&str] = &[
    "id",
    "handelsname",
    "wirkstoff",
    "staerke",
    "form",
    "dose_morgens",
    "dose_mittags",
    "dose_abends",
    "dose_nachts",
    "einheit",
    "einnahmeform",
    "hinweis",
    "grund",
    "einnahme_von",
    "einnahme_bis",
];
const PROCEDURE_FIELDS: &[&str] = &[
    "id",
    "label",
    "performed_on",
    "provider_name",
    "doctor_name",
    "doctor_title",
];
const EXAMINATION_FIELDS: &[&str] = &[
    "id",
    "kind",
    "kind_name_de",
    "kind_name_ru",
    "title",
    "performed_on",
    "status",
    "result",
    "provider_name",
    "doctor_name",
    "doctor_title",
];
/// The staff note of a diagnosis or a medication, only when staff marked it
/// for the patient (client list 2026-12-10); otherwise `null`.
fn with_visible_note(record: &Value, mut picked: Value) -> Value {
    let visible = record
        .get("note_visible_to_patient")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    picked["note"] = if visible {
        record.get("note").cloned().unwrap_or(Value::Null)
    } else {
        Value::Null
    };
    picked
}

fn pick_list_with_note(data: &Value, key: &str, fields: &[&str]) -> Vec<Value> {
    data.get(key)
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .map(|row| with_visible_note(row, pick(row, fields)))
                .collect()
        })
        .unwrap_or_default()
}

/// Only the named fields of a record; a missing one is `null`.
fn pick(record: &Value, fields: &[&str]) -> Value {
    let mut out = Map::new();
    for field in fields {
        out.insert(
            (*field).to_owned(),
            record.get(*field).cloned().unwrap_or(Value::Null),
        );
    }
    Value::Object(out)
}

fn pick_list(data: &Value, key: &str, fields: &[&str]) -> Vec<Value> {
    data.get(key)
        .and_then(Value::as_array)
        .map(|rows| rows.iter().map(|row| pick(row, fields)).collect())
        .unwrap_or_default()
}

/// Normalizes ISO (`YYYY-MM-DD...`) and German (`DD.MM.YYYY...`) date strings
/// to `YYYY-MM-DD` for reliable chronological comparisons.
fn normalize_clinical_day_iso(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.len() >= 10 {
        let head = &trimmed[..10];
        if chrono::NaiveDate::parse_from_str(head, "%Y-%m-%d").is_ok() {
            return Some(head.to_string());
        }
        if let Ok(parsed) = chrono::NaiveDate::parse_from_str(head, "%d.%m.%Y") {
            return Some(parsed.format("%Y-%m-%d").to_string());
        }
    }
    None
}

/// What the patient reads of the clinical record loaded for the report.
/// A doctor is named only for what has taken place (owner 2026-11-28): a
/// procedure or an examination dated after today, or without a day, keeps
/// its entry but not who will do it.
fn dated_list(data: &Value, key: &str, fields: &[&str], today: &str) -> Vec<Value> {
    let mut rows = pick_list(data, key, fields);
    for row in &mut rows {
        let took_place = row
            .get("performed_on")
            .and_then(Value::as_str)
            .and_then(normalize_clinical_day_iso)
            .is_some_and(|day| day.as_str() <= today);
        if !took_place {
            row["doctor_name"] = Value::Null;
            row["doctor_title"] = Value::Null;
        }
    }
    rows
}

fn patient_clinical_view(data: &Value, today: &str) -> Value {
    let mut allergies = data
        .get("warnings")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter(|row| row.get("kind").and_then(Value::as_str) == Some("allergie"))
                .map(|row| pick(row, ALLERGY_FIELDS))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    allergies.sort_by_key(|row| {
        gmed_pdf_core::allergy_categories::allergy_category_sort_rank(
            row.get("allergy_category").and_then(Value::as_str),
        )
    });
    let vaccination = data
        .get("impfstatus")
        .and_then(|value| value.get("status_text"))
        .cloned()
        .unwrap_or(Value::Null);
    // A diagnosis staff have not released to the patient (one from a video
    // call, owner 2026-12-16) is left out; an entry below it stands alone.
    let released = data
        .get("diagnoses")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter(|row| row.get("hidden_from_patient").and_then(Value::as_bool) != Some(true))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let mut diagnoses = released
        .iter()
        .map(|row| with_visible_note(row, pick(row, DIAGNOSIS_FIELDS)))
        .collect::<Vec<_>>();
    for row in &mut diagnoses {
        if !released
            .iter()
            .any(|parent| parent["id"] == row["parent_id"])
        {
            row["parent_id"] = Value::Null;
        }
        let is_future = row
            .get("diagnosed_on")
            .and_then(Value::as_str)
            .and_then(normalize_clinical_day_iso)
            .is_some_and(|day| day.as_str() > today);
        if is_future {
            row["doctor_name"] = Value::Null;
            row["doctor_title"] = Value::Null;
        }
    }
    json!({
        "diagnoses": diagnoses,
        "allergies": allergies,
        "medications": pick_list_with_note(data, "medications", MEDICATION_FIELDS),
        "procedures": dated_list(data, "procedures", PROCEDURE_FIELDS, today),
        "examinations": dated_list(data, "examinations", EXAMINATION_FIELDS, today),
        "vaccination": vaccination,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hidden_diagnosis_is_left_out_and_its_child_stands_alone() {
        let record = json!({"diagnoses": [
            {"id": "d1", "label": "Verborgen", "hidden_from_patient": true},
            {"id": "d2", "parent_id": "d1", "label": "Kind"},
            {"id": "d3", "parent_id": "d2", "label": "Enkel", "hidden_from_patient": false}
        ]});
        let view = patient_clinical_view(&record, "2026-12-16");
        let shown = view["diagnoses"].as_array().unwrap();
        assert_eq!(shown.len(), 2);
        assert_eq!(shown[0]["label"], "Kind");
        assert_eq!(shown[0]["parent_id"], Value::Null);
        assert_eq!(shown[1]["parent_id"], "d2");
        assert!(!view.to_string().contains("hidden_from_patient"));
    }

    fn staff_record() -> Value {
        json!({
            "patient": {"first_name": "Ivan", "clinical_warnings": "internal"},
            "diagnoses": [{
                "id": "d1", "parent_id": null, "kind": "haupt", "label": "Gonarthrose",
                "icd_code": "M17.1", "status": "aktiv", "note": "staff note",
                "red_flags": "staff flag", "source_import_id": "i1", "created_by": "u1",
                "doctor_name": "Weber", "source_document_name": "scan.pdf"
            }],
            "procedures": [{"id": "p1", "label": "Arthroskopie", "note": "staff note"}],
            "examinations": [{
                "id": "e1", "title": "MRT", "result": "ohne Befund",
                "note": "staff note", "red_flags": "staff flag"
            }],
            "verlauf": [{"id": "v1", "text": "course of treatment"}],
            "medications": [{
                "id": "m1", "handelsname": "Ibuprofen", "dose_morgens": "1",
                "hold_note": "staff hold", "sonstige_vermerke": "staff remark",
                "source_candidate_id": "c1"
            }],
            "warnings": [
                {"id": "w1", "kind": "allergie", "label": "Penicillin", "reaction": "Exanthem",
                 "severity": "hoch", "note": "staff note"},
                {"id": "w2", "kind": "cave", "label": "Sturzgefahr", "note": "staff note"}
            ],
            "recommendations": [{"id": "r1", "title": "not released"}],
            "vitals": [{"id": "x1", "recorded_by_name": "Staff"}],
            "narrative": {
                "anamnese_aktuelle": "Schmerzen", "assessment_text": "doctor's assessment",
                "source_document_name": "scan.pdf",
                "specializations": [{
                    "code": "ortho", "name_ru": "Ортопедия", "name_de": "Orthopädie",
                    "narrative_text": "seit 2 Jahren", "assessment_text": "doctor's assessment"
                }]
            },
            "impfstatus": {"status_text": "vollständig"}
        })
    }

    #[test]
    fn the_patient_reads_the_named_sections() {
        let view = patient_clinical_view(&staff_record(), "2026-11-28");
        assert_eq!(view["diagnoses"][0]["label"], "Gonarthrose");
        assert_eq!(view["diagnoses"][0]["doctor_name"], "Weber");
        assert_eq!(view["medications"][0]["handelsname"], "Ibuprofen");
        assert_eq!(view["procedures"][0]["label"], "Arthroskopie");
        assert_eq!(view["examinations"][0]["result"], "ohne Befund");
        assert_eq!(view["vaccination"], "vollständig");
        // The anamnesis, the symptoms and the pain stay with staff (owner 2026-11-28).
        for key in ["anamnesis", "symptoms", "pain"] {
            assert!(view.get(key).is_none(), "{key} must not reach the patient");
        }
        assert!(!view.to_string().contains("seit 2 Jahren"));
        assert!(!view.to_string().contains("Schmerzen"));
    }

    #[test]
    fn only_allergies_of_the_warnings_and_never_cave() {
        let view = patient_clinical_view(&staff_record(), "2026-11-28");
        let allergies = view["allergies"].as_array().unwrap();
        assert_eq!(allergies.len(), 1);
        assert_eq!(allergies[0]["label"], "Penicillin");
        assert!(!view.to_string().contains("Sturzgefahr"));
    }

    #[test]
    fn a_note_marked_for_the_patient_reaches_the_portal_and_no_other() {
        let mut record = staff_record();
        record["diagnoses"][0]["note"] = json!("Kontrolle in 6 Wochen");
        record["diagnoses"][0]["note_visible_to_patient"] = json!(true);
        record["medications"][0]["note"] = json!("Mit Essen einnehmen");
        record["medications"][0]["note_visible_to_patient"] = json!(true);
        let view = patient_clinical_view(&record, "2026-11-28");
        assert_eq!(view["diagnoses"][0]["note"], "Kontrolle in 6 Wochen");
        assert_eq!(view["medications"][0]["note"], "Mit Essen einnehmen");
        assert!(!view.to_string().contains("note_visible_to_patient"));

        record["medications"][0]["note_visible_to_patient"] = json!(false);
        let view = patient_clinical_view(&record, "2026-11-28");
        assert_eq!(view["medications"][0]["note"], Value::Null);
        assert_eq!(view["diagnoses"][0]["note"], "Kontrolle in 6 Wochen");
    }

    #[test]
    fn nothing_staff_keep_for_themselves_leaves_the_server() {
        let text = patient_clinical_view(&staff_record(), "2026-11-28").to_string();
        for hidden in [
            "staff note",
            "staff flag",
            "staff hold",
            "staff remark",
            "doctor's assessment",
            "course of treatment",
            "not released",
            "recorded_by",
            "scan.pdf",
            "source_",
            "created_by",
            "internal",
        ] {
            assert!(!text.contains(hidden), "{hidden} reached the patient");
        }
        let view = patient_clinical_view(&staff_record(), "2026-11-28");
        for absent in [
            "verlauf",
            "recommendations",
            "vitals",
            "warnings",
            "patient",
        ] {
            assert!(view.get(absent).is_none(), "{absent}");
        }
    }

    #[test]
    fn a_doctor_is_named_only_for_what_took_place() {
        let data = json!({
            "examinations": [
                {"id": "past", "title": "MRT", "performed_on": "2026-11-20", "doctor_name": "Weber"},
                {"id": "today", "title": "EKG", "performed_on": "2026-11-28", "doctor_name": "Braun"},
                {"id": "ahead", "title": "Sono", "performed_on": "2026-11-29", "doctor_name": "Klein"},
                {"id": "undated", "title": "Labor", "performed_on": null, "doctor_name": "Lang"}
            ],
            "procedures": [
                {"id": "ahead", "label": "OP", "performed_on": "2027-01", "doctor_name": "Klein", "doctor_title": "Dr."}
            ]
        });
        let view = patient_clinical_view(&data, "2026-11-28");
        assert_eq!(view["examinations"][0]["doctor_name"], "Weber");
        assert_eq!(view["examinations"][1]["doctor_name"], "Braun");
        assert_eq!(view["examinations"][2]["doctor_name"], Value::Null);
        assert_eq!(view["examinations"][2]["title"], "Sono");
        assert_eq!(view["examinations"][3]["doctor_name"], Value::Null);
        assert_eq!(view["procedures"][0]["doctor_name"], Value::Null);
        assert_eq!(view["procedures"][0]["doctor_title"], Value::Null);
    }

    #[test]
    fn allergies_include_category_and_sort_critical_before_other() {
        let data = json!({
            "warnings": [
                {"id": "a1", "kind": "allergie", "label": "Birkenpollen", "allergy_category": "other", "reaction": "Rhinitis", "severity": "mild"},
                {"id": "a2", "kind": "allergie", "label": "Altbestand", "allergy_category": null, "reaction": null, "severity": null},
                {"id": "a3", "kind": "allergie", "label": "Latex", "allergy_category": "latex", "reaction": "Urtikaria", "severity": "severe"},
                {"id": "a4", "kind": "allergie", "label": "Penicillin", "allergy_category": "medication", "reaction": "Anaphylaxie", "severity": "life_threatening"},
                {"id": "c1", "kind": "cave", "label": "Sturzgefahr", "allergy_category": null}
            ]
        });
        let view = patient_clinical_view(&data, "2026-12-09");
        let allergies = view["allergies"].as_array().unwrap();
        let ids: Vec<_> = allergies
            .iter()
            .map(|row| row["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, vec!["a4", "a3", "a1", "a2"]);
        assert_eq!(allergies[0]["allergy_category"], "medication");
        assert_eq!(allergies[1]["allergy_category"], "latex");
        assert_eq!(allergies[2]["allergy_category"], "other");
        assert_eq!(allergies[3]["allergy_category"], Value::Null);
    }

    #[test]
    fn an_empty_record_has_empty_sections() {
        let view = patient_clinical_view(
            &json!({"narrative": null, "impfstatus": null}),
            "2026-11-28",
        );
        assert_eq!(view["diagnoses"], json!([]));
        assert_eq!(view["allergies"], json!([]));
        assert!(view.get("anamnesis").is_none());
        assert_eq!(view["vaccination"], Value::Null);
    }
}
