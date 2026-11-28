//! The patient's own medical record in the portal (owner decision 2026-11-28:
//! the patient reads it at once, without a release by staff).
//!
//! `GET /me/clinical` answers with a fixed list of fields per section. What
//! staff keep for themselves never leaves the server here: CAVE warnings,
//! notes and red flags of an entry, the course of treatment, risk scores, the
//! doctor's assessment, sources of an import and who recorded an entry.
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

use crate::auth::middleware::AuthUser;
use crate::state::AppState;
use gmed_domain::role::Role;

pub fn router() -> Router<AppState> {
    Router::new().route("/me/clinical", get(get_my_clinical))
}

async fn get_my_clinical(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> Response {
    if let Err(resp) = auth.require_any_role(&[Role::Patient]) {
        return resp;
    }
    let patient_id = match super::me::resolve_self_patient_id(&state, &auth).await {
        Ok(value) => value,
        Err(resp) => return resp,
    };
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
             'oxygen_saturation', v.oxygen_saturation)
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
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load the medical record",
            );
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
        // Only doctors the patient has already been with (owner 2026-11-28):
        // a visit that took place, or a record dated today or earlier. A
        // doctor of a visit or an examination still ahead is not named.
        let doctors = sqlx::query_scalar::<_, Value>(
            "SELECT jsonb_build_object('id', dr.id, 'name', dr.name, 'title', dr.title,
                 'fachbereich', dr.fachbereich, 'fachbereich_ru', max(ms.name_ru),
                 'fachbereich_de', max(ms.name_de), 'treating', bool_or(s.treating))
             FROM (
                 SELECT doctor_id, false AS treating FROM appointments
                  WHERE patient_id = $1 AND doctor_id IS NOT NULL
                    AND status = 'completed' AND date <= $2::date
                 UNION ALL
                 SELECT doctor_id, false FROM patient_diagnoses
                  WHERE patient_id = $1 AND doctor_id IS NOT NULL
                    AND (NULLIF(BTRIM(diagnosed_on), '') IS NULL OR LEFT(BTRIM(diagnosed_on), 10) <= $2)
                 UNION ALL
                 SELECT doctor_id, false FROM patient_procedures
                  WHERE patient_id = $1 AND doctor_id IS NOT NULL
                    AND NULLIF(BTRIM(performed_on), '') IS NOT NULL AND LEFT(BTRIM(performed_on), 10) <= $2
                 UNION ALL
                 SELECT doctor_id, false FROM patient_examinations
                  WHERE patient_id = $1 AND doctor_id IS NOT NULL
                    AND NULLIF(BTRIM(performed_on), '') IS NOT NULL AND LEFT(BTRIM(performed_on), 10) <= $2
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
                 'hold_from', m.hold_from, 'hold_until', m.hold_until)
             FROM patient_medications m
             WHERE m.patient_id = $1 AND m.superseded_at IS NULL
             ORDER BY m.sort_order, m.created_at, m.id",
        )
        .bind(patient_id)
        .fetch_all(&state.db)
        .await?;
        let lab_results = sqlx::query_scalar::<_, Value>(
            "SELECT jsonb_build_object('id', lr.id, 'measured_at', lr.measured_at,
                 'panel', lr.panel, 'laboratory_name', lr.laboratory_name,
                 'analyte_name', lr.analyte_name, 'result_text', lr.result_text,
                 'unit', lr.unit, 'reference_text', lr.reference_text,
                 'abnormal_flag', lr.abnormal_flag)
             FROM patient_lab_results lr
             WHERE lr.patient_id = $1 AND lr.deleted_at IS NULL
             ORDER BY lr.measured_at DESC, lr.panel NULLS LAST, lr.created_at, lr.analyte_name
             LIMIT 500",
        )
        .bind(patient_id)
        .fetch_all(&state.db)
        .await?;
        let symptoms = sqlx::query_scalar::<_, Value>(
            "SELECT jsonb_build_object('id', e.id, 'beschreibung', e.beschreibung,
                 'fachrichtung', e.fachrichtung)
             FROM symptome e WHERE e.patient_id = $1
             ORDER BY e.sort_order, e.created_at, e.id",
        )
        .bind(patient_id)
        .fetch_all(&state.db)
        .await?;
        let pain = sqlx::query_scalar::<_, Value>(
            "SELECT jsonb_build_object('id', e.id, 'lokalisierung', e.lokalisierung,
                 'seit_wann', e.seit_wann, 'qualitaet', e.qualitaet,
                 'ausstrahlung', e.ausstrahlung, 'auftreten', e.auftreten,
                 'nrs_aktuell', e.nrs_aktuell)
             FROM pain_records e WHERE e.patient_id = $1
             ORDER BY e.sort_order, e.created_at, e.id",
        )
        .bind(patient_id)
        .fetch_all(&state.db)
        .await?;
        Ok::<_, sqlx::Error>((
            patient.unwrap_or(Value::Null),
            doctors,
            medication_list,
            lab_results,
            symptoms,
            pain,
        ))
    }
    .await;
    let (patient, doctors, medication_list, lab_results, symptoms, pain) = match extras {
        Ok(value) => value,
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_id, "load my record head");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load the medical record",
            );
        }
    };
    match super::patients::load_clinical_report_data(&state, patient_id, &today).await {
        Ok(Some(data)) => {
            let mut view = patient_clinical_view(&data, &today);
            view["vitals_history"] = json!(vitals);
            view["patient"] = patient;
            view["doctors"] = json!(doctors);
            view["medication_list"] = json!(medication_list);
            view["lab_results"] = json!(lab_results);
            view["symptoms"] = json!(symptoms);
            view["pain"] = json!(pain);
            Json(view).into_response()
        }
        Ok(None) => err(StatusCode::NOT_FOUND, "Linked patient record not found"),
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_id, "load my clinical record");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load the medical record",
            )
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
const ALLERGY_FIELDS: &[&str] = &["id", "label", "reaction", "severity"];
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
    "title",
    "performed_on",
    "status",
    "result",
    "provider_name",
    "doctor_name",
    "doctor_title",
];
const ANAMNESIS_FIELDS: &[&str] = &[
    "anamnese_aktuelle",
    "anamnese_vorgeschichte",
    "anamnese_vegetative",
    "anamnese_sozial",
    "anamnese_familie",
];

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
            .map(str::trim)
            .is_some_and(|day| !day.is_empty() && day.get(..10).unwrap_or(day) <= today);
        if !took_place {
            row["doctor_name"] = Value::Null;
            row["doctor_title"] = Value::Null;
        }
    }
    rows
}

fn patient_clinical_view(data: &Value, today: &str) -> Value {
    let allergies = data
        .get("warnings")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter(|row| row.get("kind").and_then(Value::as_str) == Some("allergie"))
                .map(|row| pick(row, ALLERGY_FIELDS))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let anamnesis = data
        .get("narrative")
        .filter(|narrative| narrative.is_object())
        .map(|narrative| {
            let mut out = pick(narrative, ANAMNESIS_FIELDS);
            let specializations = narrative
                .get("specializations")
                .and_then(Value::as_array)
                .map(|rows| {
                    rows.iter()
                        .map(|row| pick(row, &["code", "name_ru", "name_de", "narrative_text"]))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            out["specializations"] = json!(specializations);
            out
        })
        .unwrap_or(Value::Null);
    let vaccination = data
        .get("impfstatus")
        .and_then(|value| value.get("status_text"))
        .cloned()
        .unwrap_or(Value::Null);
    json!({
        "diagnoses": pick_list(data, "diagnoses", DIAGNOSIS_FIELDS),
        "allergies": allergies,
        "medications": pick_list(data, "medications", MEDICATION_FIELDS),
        "procedures": dated_list(data, "procedures", PROCEDURE_FIELDS, today),
        "examinations": dated_list(data, "examinations", EXAMINATION_FIELDS, today),
        "anamnesis": anamnesis,
        "vaccination": vaccination,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(view["anamnesis"]["anamnese_aktuelle"], "Schmerzen");
        assert_eq!(
            view["anamnesis"]["specializations"][0]["narrative_text"],
            "seit 2 Jahren"
        );
        assert_eq!(view["vaccination"], "vollständig");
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
    fn an_empty_record_has_empty_sections() {
        let view = patient_clinical_view(
            &json!({"narrative": null, "impfstatus": null}),
            "2026-11-28",
        );
        assert_eq!(view["diagnoses"], json!([]));
        assert_eq!(view["allergies"], json!([]));
        assert_eq!(view["anamnesis"], Value::Null);
        assert_eq!(view["vaccination"], Value::Null);
    }
}
