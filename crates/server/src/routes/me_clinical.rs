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
        let doctors = sqlx::query_scalar::<_, Value>(
            "SELECT jsonb_build_object('id', dr.id, 'name', dr.name, 'title', dr.title,
                 'fachbereich', dr.fachbereich, 'treating', bool_or(s.treating))
             FROM (
                 SELECT treating_doctor_id AS doctor_id, true AS treating
                   FROM patient_diagnoses WHERE patient_id = $1 AND treating_doctor_id IS NOT NULL
                 UNION ALL
                 SELECT doctor_id, false FROM patient_diagnoses WHERE patient_id = $1 AND doctor_id IS NOT NULL
                 UNION ALL
                 SELECT doctor_id, false FROM patient_procedures WHERE patient_id = $1 AND doctor_id IS NOT NULL
                 UNION ALL
                 SELECT doctor_id, false FROM patient_examinations WHERE patient_id = $1 AND doctor_id IS NOT NULL
             ) s
             JOIN provider_doctors dr ON dr.id = s.doctor_id
             GROUP BY dr.id, dr.name, dr.title, dr.fachbereich
             ORDER BY bool_or(s.treating) DESC, dr.name",
        )
        .bind(patient_id)
        .fetch_all(&state.db)
        .await?;
        Ok::<_, sqlx::Error>((patient.unwrap_or(Value::Null), doctors))
    }
    .await;
    let (patient, doctors) = match extras {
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
            let mut view = patient_clinical_view(&data);
            view["vitals_history"] = json!(vitals);
            view["patient"] = patient;
            view["doctors"] = json!(doctors);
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
fn patient_clinical_view(data: &Value) -> Value {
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
        "procedures": pick_list(data, "procedures", PROCEDURE_FIELDS),
        "examinations": pick_list(data, "examinations", EXAMINATION_FIELDS),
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
        let view = patient_clinical_view(&staff_record());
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
        let view = patient_clinical_view(&staff_record());
        let allergies = view["allergies"].as_array().unwrap();
        assert_eq!(allergies.len(), 1);
        assert_eq!(allergies[0]["label"], "Penicillin");
        assert!(!view.to_string().contains("Sturzgefahr"));
    }

    #[test]
    fn nothing_staff_keep_for_themselves_leaves_the_server() {
        let text = patient_clinical_view(&staff_record()).to_string();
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
        let view = patient_clinical_view(&staff_record());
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
    fn an_empty_record_has_empty_sections() {
        let view = patient_clinical_view(&json!({"narrative": null, "impfstatus": null}));
        assert_eq!(view["diagnoses"], json!([]));
        assert_eq!(view["allergies"], json!([]));
        assert_eq!(view["anamnesis"], Value::Null);
        assert_eq!(view["vaccination"], Value::Null);
    }
}
