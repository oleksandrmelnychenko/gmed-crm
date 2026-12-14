use super::*;

#[derive(Deserialize)]
pub(super) struct CreateCaseRequest {
    pub(super) patient_id: Option<Uuid>,
    pub(super) lead_id: Option<Uuid>,
    pub(super) hauptanfragegrund: Option<String>,
    pub(super) aktuelle_anamnese: Option<String>,
    pub(super) zuweiser_doctor_id: Option<Uuid>,
    pub(super) zuweiser: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct UpdateAnamnesisRequest {
    pub(super) hauptanfragegrund: Option<String>,
    pub(super) zuweiser_doctor_id: Option<Uuid>,
    pub(super) zuweiser: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct UpdateIntakeCompletionRequest {
    pub(super) completed: bool,
    pub(super) hauptanfragegrund: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct UpdateCaseStatusRequest {
    pub(super) status: String,
    pub(super) reason: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct CaseTextSnippetRequest {
    pub(super) label: String,
    pub(super) category: Option<String>,
    pub(super) body: String,
    pub(super) is_active: Option<bool>,
}

#[derive(Deserialize, Serialize, Clone)]
pub(super) struct PainItem {
    pub(super) case_id: Option<Uuid>,
    pub(super) lokalisierung: String,
    pub(super) seit_wann: Option<String>,
    pub(super) ursache: Option<String>,
    pub(super) qualitaet: Option<String>,
    pub(super) kontinuitaet: Option<String>,
    pub(super) entwicklung: Option<String>,
    pub(super) nrs_aktuell: Option<i32>,
    pub(super) nrs_anfang: Option<i32>,
    pub(super) dauer_anfang: Option<String>,
    pub(super) dauer_aktuell: Option<String>,
    pub(super) ausstrahlung: Option<String>,
    pub(super) auftreten: Option<String>,
}

#[derive(Deserialize, Serialize, Clone)]
pub(super) struct SymptomItem {
    pub(super) case_id: Option<Uuid>,
    pub(super) beschreibung: String,
    pub(super) fachrichtung: Option<String>,
}

#[derive(Deserialize, Serialize, Clone)]
pub(super) struct CardiologyAssessmentRequest {
    pub(super) is_relevant: Option<bool>,
    pub(super) chest_pain: Option<bool>,
    pub(super) dyspnea: Option<bool>,
    pub(super) palpitations: Option<bool>,
    pub(super) syncope: Option<bool>,
    pub(super) edema: Option<bool>,
    pub(super) known_diagnosis: Option<String>,
    pub(super) prior_cardiac_workup: Option<String>,
    pub(super) cardiovascular_risk_factors: Option<String>,
    pub(super) anticoagulation: Option<String>,
    pub(super) family_history: Option<String>,
    pub(super) red_flags: Option<String>,
    pub(super) notes: Option<String>,
}

#[derive(Deserialize, Serialize, Clone)]
pub(super) struct GastroenterologyAssessmentRequest {
    pub(super) is_relevant: Option<bool>,
    pub(super) abdominal_pain: Option<bool>,
    pub(super) reflux: Option<bool>,
    pub(super) nausea: Option<bool>,
    pub(super) diarrhea: Option<bool>,
    pub(super) constipation: Option<bool>,
    pub(super) gi_bleeding: Option<bool>,
    pub(super) prior_endoscopy: Option<String>,
    pub(super) bowel_habits: Option<String>,
    pub(super) liver_history: Option<String>,
    pub(super) food_intolerance: Option<String>,
    pub(super) red_flags: Option<String>,
    pub(super) notes: Option<String>,
}

#[derive(Deserialize, Serialize, Clone)]
pub(super) struct OrthopedicsAssessmentRequest {
    pub(super) is_relevant: Option<bool>,
    pub(super) joint_pain: Option<bool>,
    pub(super) back_pain: Option<bool>,
    pub(super) mobility_limitation: Option<bool>,
    pub(super) trauma_history: Option<bool>,
    pub(super) prior_imaging: Option<String>,
    pub(super) assistive_devices: Option<String>,
    pub(super) physiotherapy_history: Option<String>,
    pub(super) pain_triggers: Option<String>,
    pub(super) red_flags: Option<String>,
    pub(super) notes: Option<String>,
}

#[derive(Deserialize, Serialize, Clone)]
pub(super) struct NeurologyAssessmentRequest {
    pub(super) is_relevant: Option<bool>,
    pub(super) headache: Option<bool>,
    pub(super) dizziness: Option<bool>,
    pub(super) sensory_changes: Option<bool>,
    pub(super) weakness: Option<bool>,
    pub(super) seizure_history: Option<bool>,
    pub(super) gait_balance_issues: Option<bool>,
    pub(super) prior_neuro_imaging: Option<String>,
    pub(super) prior_neurology_workup: Option<String>,
    pub(super) cognitive_changes: Option<String>,
    pub(super) red_flags: Option<String>,
    pub(super) notes: Option<String>,
}

#[derive(Deserialize, Serialize, Clone)]
pub(super) struct PulmonologyAssessmentRequest {
    pub(super) is_relevant: Option<bool>,
    pub(super) chronic_cough: Option<bool>,
    pub(super) dyspnea: Option<bool>,
    pub(super) wheezing: Option<bool>,
    pub(super) chest_tightness: Option<bool>,
    pub(super) hemoptysis: Option<bool>,
    pub(super) smoking_history: Option<String>,
    pub(super) prior_chest_imaging: Option<String>,
    pub(super) inhaler_therapy: Option<String>,
    pub(super) sleep_apnea_history: Option<String>,
    pub(super) red_flags: Option<String>,
    pub(super) notes: Option<String>,
}

#[derive(Deserialize, Serialize, Clone)]
pub(super) struct UrologyAssessmentRequest {
    pub(super) is_relevant: Option<bool>,
    pub(super) dysuria: Option<bool>,
    pub(super) hematuria: Option<bool>,
    pub(super) flank_pain: Option<bool>,
    pub(super) urinary_frequency: Option<bool>,
    pub(super) urinary_retention: Option<bool>,
    pub(super) incontinence: Option<bool>,
    pub(super) prior_urology_workup: Option<String>,
    pub(super) catheter_history: Option<String>,
    pub(super) stone_history: Option<String>,
    pub(super) red_flags: Option<String>,
    pub(super) notes: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct ItemsWrapper<T> {
    pub(super) items: Vec<T>,
}

#[derive(Deserialize)]
pub(super) struct ListCasesQuery {
    pub(super) search: Option<String>,
    pub(super) status: Option<String>,
    pub(super) patient_id: Option<Uuid>,
    pub(super) lead_id: Option<Uuid>,
}

#[derive(Deserialize)]
pub(super) struct CaseHistoryQuery {
    pub(super) limit: Option<i64>,
}

pub(crate) fn gen_case_id(seq: i64) -> String {
    let now = crate::app_time::local(chrono::Utc::now());
    format!("C-{}-{:04}", now.format("%Y%m%d"), seq)
}

pub(super) fn is_valid_case_status(value: &str) -> bool {
    matches!(value, "open" | "in_progress" | "closed")
}

pub(super) fn is_valid_case_close_reason(value: &str) -> bool {
    matches!(value, "abgeschlossen" | "abgebrochen" | "dublette")
}

pub(super) fn case_status_transition_allowed(from: &str, to: &str) -> bool {
    if from == to {
        return true;
    }
    matches!(
        (from, to),
        ("open", "in_progress")
            | ("open", "closed")
            | ("in_progress", "closed")
            | ("closed", "in_progress")
    )
}

pub(super) fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (status, Json(serde_json::json!({ "error": status.canonical_reason().unwrap_or("error"), "message": message }))).into_response()
}
