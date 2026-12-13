use axum::{
    Json, Router,
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, patch, post},
};
use chrono::Datelike;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

use crate::access::{self, resolve_explicit_resource_access};
use crate::audit;
use crate::auth::{middleware::AuthUser, password};
use crate::money::CommercialRounding;
use crate::routes::documents::{
    can_view_document_row, document_access_allowed, is_iso_country_code, load_assignment_set,
    load_document_acl_candidates,
};
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;
use gmed_domain::access::resource_access::{
    AccessCapability, ResourceAccessDecision, ResourceAccessRequest, ResourceType,
};
use gmed_domain::role::Role;
use sqlx::postgres::PgRow;
use sqlx::types::Json as SqlxJson;
use sqlx::{Postgres, Row, Transaction};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/patients", get(list_patients).post(create_patient))
        .route("/patients/{patient_id}", get(get_patient))
        .route(
            "/patients/{patient_id}/vitals",
            get(list_patient_vitals).post(create_patient_vital_measurement),
        )
        .route(
            "/patients/{patient_id}/vitals/{measurement_id}/update",
            post(update_patient_vital_measurement),
        )
        .route(
            "/patients/{patient_id}/vitals/{measurement_id}/delete",
            post(delete_patient_vital_measurement),
        )
        .route(
            "/patients/{patient_id}/lab-results",
            get(list_patient_lab_results).post(create_patient_lab_result),
        )
        .route(
            "/patients/{patient_id}/lab-results/merge",
            post(merge_patient_lab_results),
        )
        .route(
            "/patients/{patient_id}/lab-results.pdf",
            get(get_patient_lab_results_pdf),
        )
        .route(
            "/patients/{patient_id}/lab-results/{lab_result_id}",
            patch(update_patient_lab_result).delete(delete_patient_lab_result),
        )
        .route("/patients/{patient_id}/clinical", get(get_patient_clinical))
        .route("/doctors", get(list_all_doctors))
        .route(
            "/patients/{patient_id}/diagnoses",
            post(save_patient_diagnoses),
        )
        .route(
            "/patients/{patient_id}/medications",
            post(save_patient_medications),
        )
        .route(
            "/patients/{patient_id}/examinations",
            post(save_patient_examinations),
        )
        .route(
            "/patients/{patient_id}/narrative",
            post(save_patient_narrative),
        )
        .route(
            "/patients/{patient_id}/narrative/history",
            get(list_patient_narrative_history),
        )
        .route(
            "/patients/{patient_id}/narrative/{narrative_id}/delete",
            post(delete_patient_narrative),
        )
        .route("/patients/{patient_id}/verlauf", post(save_patient_verlauf))
        .route(
            "/patients/{patient_id}/procedures",
            post(save_patient_procedures),
        )
        .route(
            "/patients/{patient_id}/clinical-warnings",
            post(save_patient_clinical_warnings),
        )
        .route(
            "/patients/{patient_id}/impfstatus",
            get(get_patient_impfstatus).post(save_patient_impfstatus),
        )
        .route(
            "/patients/{patient_id}/clinical.pdf",
            get(get_patient_clinical_pdf),
        )
        .route(
            "/patients/{patient_id}/medikationsplan.pdf",
            get(get_patient_medikationsplan_pdf),
        )
        .route(
            "/patients/{patient_id}/card-entries",
            get(list_patient_card_entries).post(create_patient_card_entry),
        )
        .route(
            "/patients/{patient_id}/medical-orders",
            get(list_patient_medical_orders).post(create_patient_medical_order),
        )
        .route(
            "/patients/{patient_id}/risk-scores",
            get(list_patient_risk_scores).post(create_patient_risk_score),
        )
        .route(
            "/patients/{patient_id}/risk-scores/{risk_score_id}/update",
            post(update_patient_risk_score),
        )
        .route(
            "/patients/{patient_id}/risk-scores/{risk_score_id}/delete",
            post(delete_patient_risk_score),
        )
        .route("/patients/{patient_id}/recheck", get(get_patient_recheck))
        .route("/patients/{patient_id}/assignments", get(list_assignments))
        .route(
            "/patients/{patient_id}/portal-account/activate",
            post(activate_patient_portal_account),
        )
        .route("/patients/{patient_id}/cases", get(list_patient_cases))
        .route("/patients/{patient_id}/orders", get(list_patient_orders))
        .route(
            "/patients/{patient_id}/appointments",
            get(list_patient_appointments),
        )
        .route(
            "/patients/{patient_id}/documents",
            get(list_patient_documents),
        )
        .route(
            "/patients/{patient_id}/document-alerts",
            get(get_patient_document_alerts),
        )
        .route(
            "/patients/{patient_id}/framework-contracts",
            get(list_patient_framework_contracts),
        )
        .route(
            "/patients/{patient_id}/invoices",
            get(list_patient_invoices),
        )
        .route(
            "/patients/{patient_id}/service-report",
            get(get_patient_service_report),
        )
        .route(
            "/patients/{patient_id}/relations",
            get(list_relations).post(create_relation),
        )
        .route("/patients/{patient_id}/label", get(get_patient_label))
        .route(
            "/patients/{patient_id}/label.pdf",
            get(get_patient_label_pdf),
        )
        .route("/patients/{patient_id}/timeline", get(get_patient_timeline))
        .route("/patients/{patient_id}/update", post(update_patient))
        .route("/patients/{patient_id}/assign", post(assign_patient))
        .route("/patients/{patient_id}/revoke", post(revoke_assignment))
        .route(
            "/patients/{patient_id}/medical-orders/{medical_order_id}/update",
            post(update_patient_medical_order),
        )
        .route(
            "/patients/{patient_id}/relations/{relation_id}/update",
            post(update_relation),
        )
        .route(
            "/patients/{patient_id}/relations/{relation_id}/link",
            post(link_relation),
        )
        .route(
            "/patients/{patient_id}/relations/{relation_id}/delete",
            post(delete_relation),
        )
        .route("/patients/{patient_id}/activate", post(activate_patient))
        .route(
            "/patients/{patient_id}/deactivate",
            post(deactivate_patient),
        )
        .route("/patients/{patient_id}/delete", post(delete_patient))
}

#[derive(Debug, Clone)]
struct FieldPolicy {
    access_level: String,
    condition_type: Option<String>,
}

#[derive(Clone, Copy)]
struct PatientRuleCandidate {
    allow: bool,
    source_priority: i32,
    specificity: i32,
}

#[derive(Default)]
pub(crate) struct PatientViewRuleScope {
    all: Vec<PatientRuleCandidate>,
    records: HashMap<Uuid, Vec<PatientRuleCandidate>>,
}

impl PatientViewRuleScope {
    /// The explicit rule deciding the view of one patient, if any (`None`
    /// leaves the role baseline in control, as in `has_patient_access`).
    pub(crate) fn decision(&self, patient_id: Uuid) -> Option<bool> {
        self.all
            .iter()
            .chain(
                self.records
                    .get(&patient_id)
                    .into_iter()
                    .flat_map(|rules| rules.iter()),
            )
            .max_by_key(|rule| {
                (
                    rule.source_priority,
                    rule.specificity,
                    if rule.allow { 0 } else { 1 },
                )
            })
            .map(|rule| rule.allow)
    }

    pub(crate) fn all_decision(&self) -> Option<bool> {
        self.all
            .iter()
            .max_by_key(|rule| {
                (
                    rule.source_priority,
                    rule.specificity,
                    if rule.allow { 0 } else { 1 },
                )
            })
            .map(|rule| rule.allow)
    }

    pub(crate) fn allowed_record_ids(&self) -> impl Iterator<Item = Uuid> + '_ {
        self.records
            .keys()
            .copied()
            .filter(|patient_id| self.decision(*patient_id) == Some(true))
    }

    pub(crate) fn record_rule_ids(&self) -> impl Iterator<Item = Uuid> + '_ {
        self.records.keys().copied()
    }

    /// SQL condition over the patient column `patient_col`: the caller's
    /// explicit rules do not deny the patient (a row without a patient
    /// passes). Aggregates, dashboards and finance lists add it to their own
    /// role scope BEFORE counting, sorting and LIMIT, so an explicit deny
    /// hides the patient there as on the card. Explicit allows do not widen
    /// such a scope. The ids are inlined as typed `Uuid`s (no user text).
    pub(crate) fn not_denied_sql(&self, patient_col: &str) -> String {
        let uuid_array = |ids: Vec<Uuid>| {
            if ids.is_empty() {
                "ARRAY[]::uuid[]".to_string()
            } else {
                format!(
                    "ARRAY[{}]::uuid[]",
                    ids.iter()
                        .map(|id| format!("'{id}'"))
                        .collect::<Vec<_>>()
                        .join(",")
                )
            }
        };
        let denied: Vec<Uuid> = self
            .record_rule_ids()
            .filter(|id| self.decision(*id) == Some(false))
            .collect();
        if self.all_decision() == Some(false) {
            // Everyone is denied except the patients a record rule decides.
            let ruled_allowed: Vec<Uuid> = self.allowed_record_ids().collect();
            return format!(
                "({patient_col} IS NULL OR {patient_col} = ANY({}))",
                uuid_array(ruled_allowed)
            );
        }
        if denied.is_empty() {
            return "TRUE".to_string();
        }
        format!(
            "({patient_col} IS NULL OR NOT ({patient_col} = ANY({})))",
            uuid_array(denied)
        )
    }
}

/// [`PatientViewRuleScope::not_denied_sql`] for the caller (`TRUE` for the
/// CEO and for roles without staff access rules).
pub(crate) async fn patient_not_denied_sql(
    state: &AppState,
    auth: &AuthUser,
    patient_col: &str,
) -> Result<String, axum::response::Response> {
    Ok(load_patient_view_rule_scope(state, auth)
        .await?
        .not_denied_sql(patient_col))
}

/// Whether the caller sees patients' birth dates: the birthday count and
/// filter answer nothing otherwise (no oracle on a hidden field).
pub(crate) async fn birth_date_visible(
    state: &AppState,
    auth: &AuthUser,
) -> Result<bool, axum::response::Response> {
    let policies = load_patient_field_policies(state, auth).await?;
    Ok(matches!(
        field_access(&policies, "birth_date", auth.role.has_full_access()),
        Some(FieldAccess::Visible)
    ))
}

/// The patients of `patient_ids` the caller's list would show: the same
/// assignment baseline (with the concierge's task patients) and view rules
/// as `GET /patients`.
pub(crate) async fn filter_list_visible_patients(
    state: &AppState,
    auth: &AuthUser,
    patient_ids: Vec<Uuid>,
) -> Result<Vec<Uuid>, axum::response::Response> {
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, user_id = %auth.user_id, "Failed to load patient access scope");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate patient access",
        )
    };
    let view_rule_scope = load_patient_view_rule_scope(state, auth).await?;
    let requires_patient_assignment = access::requires_patient_assignment(auth.role);
    let mut baseline = HashSet::new();
    if requires_patient_assignment {
        baseline = access::load_active_patient_assignment_set(&state.db, auth.user_id)
            .await
            .map_err(failed)?;
        if auth.role == Role::Concierge {
            baseline.extend(
                access::load_active_concierge_task_patient_access_set(&state.db, auth.user_id)
                    .await
                    .map_err(failed)?,
            );
        }
    }
    Ok(patient_ids
        .into_iter()
        .filter(|patient_id| {
            let baseline_allows = !requires_patient_assignment || baseline.contains(patient_id);
            view_rule_scope
                .decision(*patient_id)
                .unwrap_or(baseline_allows)
        })
        .collect())
}

pub(crate) async fn load_patient_view_rule_scope(
    state: &AppState,
    auth: &AuthUser,
) -> Result<PatientViewRuleScope, axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(PatientViewRuleScope::default());
    }
    let Some(role_name) = access::role_db_name(auth.role) else {
        return Ok(PatientViewRuleScope::default());
    };

    let rows = sqlx::query(
        r#"SELECT scope_type, resource_id, effect, source_priority, specificity
           FROM (
               SELECT direct.scope_type,
                      direct.resource_id,
                      direct.effect,
                      2::int AS source_priority,
                      CASE direct.scope_type WHEN 'record' THEN 2 ELSE 1 END AS specificity
               FROM staff_user_access_rules direct
               WHERE direct.user_id = $1
                 AND direct.granted_for_role = $2
                 AND direct.resource_type = 'patient'
                 AND direct.capability = 'view'
                 AND direct.revoked_at IS NULL
                 AND direct.valid_from <= now()
                 AND (direct.valid_until IS NULL OR direct.valid_until > now())

               UNION ALL

               SELECT rule.scope_type,
                      rule.resource_id,
                      rule.effect,
                      1::int AS source_priority,
                      CASE rule.scope_type WHEN 'record' THEN 2 ELSE 1 END AS specificity
               FROM staff_access_profile_assignments assignment
               JOIN staff_access_profiles profile
                 ON profile.id = assignment.profile_id
                AND profile.is_active = true
               JOIN staff_access_profile_roles profile_role
                 ON profile_role.profile_id = profile.id
                AND profile_role.role = $2
               JOIN staff_access_profile_rules rule
                 ON rule.profile_id = profile.id
               WHERE assignment.user_id = $1
                 AND assignment.assigned_for_role = $2
                 AND assignment.revoked_at IS NULL
                 AND assignment.valid_from <= now()
                 AND (assignment.valid_until IS NULL OR assignment.valid_until > now())
                 AND rule.resource_type = 'patient'
                 AND rule.capability = 'view'
           ) candidates"#,
    )
    .bind(auth.user_id)
    .bind(role_name)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(
            error = %e,
            user_id = %auth.user_id,
            "Failed to load patient view access candidates"
        );
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate patient access",
        )
    })?;

    let mut scope = PatientViewRuleScope::default();
    for row in rows {
        let effect = row.try_get::<String, _>("effect").unwrap_or_default();
        let candidate = PatientRuleCandidate {
            allow: effect == "allow",
            source_priority: row.try_get("source_priority").unwrap_or_default(),
            specificity: row.try_get("specificity").unwrap_or_default(),
        };
        match row.try_get::<String, _>("scope_type").as_deref() {
            Ok("all") => scope.all.push(candidate),
            Ok("record") => {
                if let Ok(patient_id) = row.try_get::<Uuid, _>("resource_id") {
                    scope.records.entry(patient_id).or_default().push(candidate);
                }
            }
            _ => {}
        }
    }

    Ok(scope)
}

#[derive(Deserialize)]
struct ActivatePatientPortalAccountRequest {
    email: String,
    password: Option<String>,
}

#[derive(Deserialize)]
struct CreatePatientRequest {
    title: Option<String>,
    first_name: String,
    last_name: String,
    birth_date: String,
    gender: String,
    nationality: Option<String>,
    residence_country: Option<String>,
    languages: Option<Vec<String>>,
    functional_labels: Option<Vec<String>>,
    phone_primary: Option<String>,
    phone_secondary: Option<String>,
    email: Option<String>,
    contacts: Option<Vec<PatientContactRequest>>,
    address_supplement: Option<String>,
    address_street: Option<String>,
    address_city: Option<String>,
    address_zip: Option<String>,
    address_country: Option<String>,
    insurance_provider: Option<String>,
    insurance_number: Option<String>,
    insurance_type: Option<String>,
    emergency_contact_name: Option<String>,
    emergency_contact_phone: Option<String>,
    emergency_contact_relation: Option<String>,
    patient_relations: Option<Vec<UpsertRelationRequest>>,
    notes: Option<String>,
    /// ISO 3166-1 alpha-2 codes (client decision 2026-11-02: several may be
    /// entered); the first one is written into `nationality` as well.
    citizenships: Option<Vec<String>>,
    /// The create sheet asks first whether the person is already on file
    /// (QA T6-03); sent `false` (or left out) once staff confirmed.
    check_duplicates: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
struct PatientContactRequest {
    contact_kind: String,
    contact_type: Option<String>,
    value: String,
    is_primary: Option<bool>,
    notes: Option<String>,
}

#[derive(Debug, Clone)]
struct NormalizedPatientContact {
    contact_kind: String,
    contact_type: String,
    value: String,
    is_primary: bool,
    notes: Option<String>,
}

#[derive(Debug, Clone)]
struct PatientContactInput {
    id: Uuid,
    contact_kind: String,
    contact_type: String,
    value: String,
    is_primary: bool,
    notes: Option<String>,
}

#[derive(Deserialize)]
struct UpdatePatientRequest {
    title: Option<Value>,
    first_name: Option<String>,
    last_name: Option<String>,
    birth_date: Option<String>,
    gender: Option<String>,
    phone_primary: Option<Value>,
    phone_secondary: Option<Value>,
    email: Option<Value>,
    contacts: Option<Vec<PatientContactRequest>>,
    nationality: Option<Value>,
    residence_country: Option<Value>,
    languages: Option<Vec<String>>,
    functional_labels: Option<Vec<String>>,
    address_supplement: Option<Value>,
    address_street: Option<Value>,
    address_city: Option<Value>,
    address_zip: Option<Value>,
    address_country: Option<Value>,
    insurance_provider: Option<Value>,
    insurance_number: Option<Value>,
    insurance_type: Option<Value>,
    emergency_contact_name: Option<Value>,
    emergency_contact_phone: Option<Value>,
    emergency_contact_relation: Option<Value>,
    passport_number: Option<Value>,
    passport_expiry: Option<String>,
    id_document_type: Option<Value>,
    id_issuing_authority: Option<Value>,
    id_issuing_country: Option<Value>,
    id_issued_on: Option<String>,
    legal_status: Option<Value>,
    clinical_warnings: Option<String>,
    notes: Option<Value>,
    /// ISO 3166-1 alpha-2 codes; replaces the list (first = nationality).
    citizenships: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreatePatientVitalMeasurementRequest {
    measured_at: String,
    bp_systolic: Option<f64>,
    bp_diastolic: Option<f64>,
    heart_rate: Option<i32>,
    temperature_c: Option<f64>,
    oxygen_saturation: Option<f64>,
    respiratory_rate: Option<i32>,
    weight_kg: Option<f64>,
    height_cm: Option<f64>,
    bmi: Option<f64>,
    notes: Option<String>,
    source_country: Option<String>,
    source_import_id: Option<Uuid>,
    source_candidate_id: Option<String>,
    source_page: Option<i32>,
}

pub(crate) struct NormalizedPatientVitalMeasurement {
    measured_at: chrono::DateTime<chrono::Utc>,
    measured_at_precision: &'static str,
    bp_systolic: Option<f64>,
    bp_diastolic: Option<f64>,
    heart_rate: Option<i32>,
    temperature_c: Option<f64>,
    oxygen_saturation: Option<f64>,
    respiratory_rate: Option<i32>,
    weight_kg: Option<f64>,
    height_cm: Option<f64>,
    bmi: Option<f64>,
    notes: Option<String>,
    pub(crate) source_country: Option<String>,
    pub(crate) source_import_id: Option<Uuid>,
    pub(crate) source_candidate_id: Option<String>,
    source_page: Option<i32>,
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
        notes,
        source_country,
        source_import_id: body.source_import_id,
        source_candidate_id,
        source_page: body.source_page,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreatePatientLabResultRequest {
    measured_at: String,
    panel: Option<String>,
    laboratory_name: Option<String>,
    analyte_name: String,
    result_text: String,
    numeric_result: Option<f64>,
    comparator: Option<String>,
    unit: Option<String>,
    reference_text: Option<String>,
    reference_low: Option<f64>,
    reference_high: Option<f64>,
    interpretation_note: Option<String>,
    abnormal_flag: Option<String>,
    source_country: Option<String>,
    source_import_id: Option<Uuid>,
    source_candidate_id: Option<String>,
    source_page: Option<i32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeletePatientLabResultRequest {
    deletion_note: String,
}

pub(crate) struct NormalizedPatientLabResult {
    measured_at: chrono::DateTime<chrono::Utc>,
    measured_at_precision: &'static str,
    panel: Option<String>,
    laboratory_name: Option<String>,
    analyte_name: String,
    result_text: String,
    numeric_result: Option<f64>,
    comparator: Option<String>,
    unit: Option<String>,
    reference_text: Option<String>,
    reference_low: Option<f64>,
    reference_high: Option<f64>,
    interpretation_note: Option<String>,
    abnormal_flag: String,
    pub(crate) source_country: Option<String>,
    pub(crate) source_import_id: Option<Uuid>,
    pub(crate) source_candidate_id: Option<String>,
    source_page: Option<i32>,
}

#[allow(clippy::result_large_err)]
pub(crate) fn normalize_patient_lab_result_payload(
    raw_body: &Value,
) -> Result<NormalizedPatientLabResult, axum::response::Response> {
    let body = serde_json::from_value::<CreatePatientLabResultRequest>(raw_body.clone()).map_err(
        |_| {
            err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid lab result payload",
            )
        },
    )?;
    let measured_at = parse_clinical_timestamp(&body.measured_at, "measured_at")?;
    let measured_at_precision =
        if chrono::NaiveDate::parse_from_str(body.measured_at.trim(), "%Y-%m-%d").is_ok() {
            "date"
        } else {
            "datetime"
        };
    let analyte_name = body.analyte_name.trim().to_string();
    let result_text = body.result_text.trim().to_string();
    if analyte_name.is_empty() || analyte_name.len() > 160 {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid analyte_name",
        ));
    }
    if result_text.is_empty() || result_text.len() > 160 {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid result_text"));
    }
    let panel = normalize_optional_text(body.panel, "panel", 160)?;
    let laboratory_name = normalize_optional_text(body.laboratory_name, "laboratory_name", 160)?;
    let unit = normalize_optional_text(body.unit, "unit", 80)?;
    let reference_text = normalize_optional_text(body.reference_text, "reference_text", 240)?;
    let interpretation_note =
        normalize_optional_text(body.interpretation_note, "interpretation_note", 4000)?;
    let source_candidate_id =
        normalize_optional_text(body.source_candidate_id, "source_candidate_id", 128)?;
    if body.numeric_result.is_some_and(|value| !value.is_finite())
        || body.reference_low.is_some_and(|value| !value.is_finite())
        || body.reference_high.is_some_and(|value| !value.is_finite())
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Laboratory numbers must be finite",
        ));
    }
    if matches!((body.reference_low, body.reference_high), (Some(low), Some(high)) if low > high) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid reference range",
        ));
    }
    let comparator = match body.comparator.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(value @ ("<" | "<=" | "=" | ">=" | ">")) => Some(value.to_string()),
        Some(_) => {
            return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid comparator"));
        }
    };
    let abnormal_flag = body.abnormal_flag.as_deref().unwrap_or("unknown").trim();
    if !matches!(
        abnormal_flag,
        "normal" | "low" | "high" | "abnormal" | "unknown"
    ) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid abnormal_flag",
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
            "Imported lab measured_at must be a date or include an explicit timezone offset",
        ));
    }

    Ok(NormalizedPatientLabResult {
        measured_at,
        measured_at_precision,
        panel,
        laboratory_name,
        analyte_name,
        result_text,
        numeric_result: body.numeric_result,
        comparator,
        unit,
        reference_text,
        reference_low: body.reference_low,
        reference_high: body.reference_high,
        interpretation_note,
        abnormal_flag: abnormal_flag.to_string(),
        source_country,
        source_import_id: body.source_import_id,
        source_candidate_id,
        source_page: body.source_page,
    })
}

#[allow(clippy::result_large_err)]
fn normalize_patient_lab_result_correction_payload(
    raw_body: &Value,
) -> Result<(NormalizedPatientLabResult, String), axum::response::Response> {
    const EDITABLE_FIELDS: &[&str] = &[
        "measured_at",
        "panel",
        "laboratory_name",
        "analyte_name",
        "result_text",
        "numeric_result",
        "comparator",
        "unit",
        "reference_text",
        "reference_low",
        "reference_high",
        "interpretation_note",
        "abnormal_flag",
        "correction_note",
    ];

    let Some(object) = raw_body.as_object() else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid lab result correction payload",
        ));
    };
    if object
        .keys()
        .any(|key| !EDITABLE_FIELDS.contains(&key.as_str()))
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid lab result correction payload",
        ));
    }
    let correction_note = object
        .get("correction_note")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty() && value.chars().count() <= 500)
        .ok_or_else(|| {
            err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "correction_note is required and must not exceed 500 characters",
            )
        })?
        .to_string();

    let mut measurement = raw_body.clone();
    measurement
        .as_object_mut()
        .expect("validated lab correction object")
        .remove("correction_note");
    let normalized = normalize_patient_lab_result_payload(&measurement)?;
    validate_patient_lab_result_correction_consistency(&normalized)?;
    Ok((normalized, correction_note))
}

enum ParsedLabResultText {
    Textual,
    ComplexTextual,
    InvalidNumeric,
    Numeric {
        candidates: Vec<f64>,
        comparator: Option<&'static str>,
        unit_suffix: Option<String>,
        annotated_flag: Option<&'static str>,
    },
}

fn split_lab_flag_annotation(value: &str) -> (&str, Option<&'static str>) {
    for (annotation, flag) in [
        ("(H)", "high"),
        ("(h)", "high"),
        ("[H]", "high"),
        ("[h]", "high"),
        ("(L)", "low"),
        ("(l)", "low"),
        ("[L]", "low"),
        ("[l]", "low"),
        ("(A)", "abnormal"),
        ("(a)", "abnormal"),
        ("[A]", "abnormal"),
        ("[a]", "abnormal"),
        ("(N)", "normal"),
        ("(n)", "normal"),
        ("[N]", "normal"),
        ("[n]", "normal"),
    ] {
        if let Some(unit) = value.strip_suffix(annotation) {
            return (unit.trim_end(), Some(flag));
        }
    }
    (value, None)
}

fn plausible_lab_unit_suffix(value: &str) -> bool {
    let Some(first) = value.chars().next() else {
        return false;
    };
    (first.is_alphabetic()
        || first.is_ascii_digit()
        || matches!(first, '/' | '%' | '‰' | 'µ' | 'μ' | '°'))
        && !value
            .chars()
            .any(|character| matches!(character, ':' | ';' | '+' | '(' | ')' | '[' | ']'))
        && (value.chars().any(char::is_alphanumeric) || matches!(value, "%" | "‰"))
}

fn grouped_lab_integer(value: &str, separator: char) -> bool {
    let groups = value.split(separator).collect::<Vec<_>>();
    groups.len() > 1
        && (1..=3).contains(&groups[0].len())
        && groups[0].bytes().all(|byte| byte.is_ascii_digit())
        && groups[1..]
            .iter()
            .all(|group| group.len() == 3 && group.bytes().all(|byte| byte.is_ascii_digit()))
}

fn parse_localized_lab_number_candidates(token: &str) -> Vec<f64> {
    let (sign, unsigned) = if let Some(rest) = token.strip_prefix('-') {
        ("-", rest)
    } else {
        ("", token.strip_prefix('+').unwrap_or(token))
    };
    let (mantissa, exponent) = unsigned.find(['e', 'E']).map_or((unsigned, ""), |index| {
        (&unsigned[..index], &unsigned[index..])
    });
    let dots = mantissa.matches('.').count();
    let commas = mantissa.matches(',').count();
    let mut normalized = Vec::new();

    if dots == 0 && commas == 0 {
        if !mantissa.is_empty() && mantissa.bytes().all(|byte| byte.is_ascii_digit()) {
            normalized.push(mantissa.to_string());
        }
    } else if dots == 0 || commas == 0 {
        let separator = if dots > 0 { '.' } else { ',' };
        let separator_count = dots + commas;
        if separator_count == 1 {
            let (integer, fraction) = mantissa
                .split_once(separator)
                .expect("single localized numeric separator");
            if (integer.is_empty() || integer.bytes().all(|byte| byte.is_ascii_digit()))
                && !fraction.is_empty()
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
            {
                normalized.push(format!(
                    "{}.{}",
                    if integer.is_empty() { "0" } else { integer },
                    fraction
                ));
            }
        }
        if grouped_lab_integer(mantissa, separator) {
            normalized.push(mantissa.replace(separator, ""));
        }
    } else {
        let last_dot = mantissa.rfind('.').expect("dot count checked");
        let last_comma = mantissa.rfind(',').expect("comma count checked");
        let (decimal_separator, grouping_separator, decimal_index) = if last_comma > last_dot {
            (',', '.', last_comma)
        } else {
            ('.', ',', last_dot)
        };
        let integer = &mantissa[..decimal_index];
        let fraction = &mantissa[decimal_index + decimal_separator.len_utf8()..];
        let valid_integer = if integer.contains(grouping_separator) {
            grouped_lab_integer(integer, grouping_separator)
        } else {
            !integer.is_empty() && integer.bytes().all(|byte| byte.is_ascii_digit())
        };
        if valid_integer
            && !fraction.is_empty()
            && fraction.bytes().all(|byte| byte.is_ascii_digit())
        {
            normalized.push(format!(
                "{}.{}",
                integer.replace(grouping_separator, ""),
                fraction
            ));
        }
    }

    let mut candidates = Vec::new();
    for mantissa in normalized {
        if let Ok(value) = format!("{sign}{mantissa}{exponent}").parse::<f64>()
            && value.is_finite()
            && !candidates
                .iter()
                .any(|candidate| lab_numbers_match(*candidate, value))
        {
            candidates.push(value);
        }
    }
    candidates
}

fn parse_lab_result_text_projection(result_text: &str) -> ParsedLabResultText {
    let trimmed = result_text.trim();
    let (comparator, numeric_text) = if let Some(rest) = trimmed.strip_prefix("<=") {
        (Some("<="), rest.trim_start())
    } else if let Some(rest) = trimmed.strip_prefix(">=") {
        (Some(">="), rest.trim_start())
    } else if let Some(rest) = trimmed.strip_prefix('≤') {
        (Some("<="), rest.trim_start())
    } else if let Some(rest) = trimmed.strip_prefix('≥') {
        (Some(">="), rest.trim_start())
    } else if let Some(rest) = trimmed.strip_prefix('<') {
        (Some("<"), rest.trim_start())
    } else if let Some(rest) = trimmed.strip_prefix('>') {
        (Some(">"), rest.trim_start())
    } else if let Some(rest) = trimmed.strip_prefix('=') {
        (Some("="), rest.trim_start())
    } else {
        (None, trimmed)
    };
    let Some(first_character) = numeric_text.chars().next() else {
        return if comparator.is_some() {
            ParsedLabResultText::InvalidNumeric
        } else {
            ParsedLabResultText::Textual
        };
    };
    if !first_character.is_ascii_digit() && !matches!(first_character, '+' | '-' | '.' | ',') {
        return if comparator.is_some() {
            ParsedLabResultText::InvalidNumeric
        } else {
            ParsedLabResultText::Textual
        };
    }

    let mut index = 0usize;
    let mut token = String::new();
    if matches!(first_character, '+' | '-') {
        token.push(first_character);
        index += first_character.len_utf8();
    }
    let mut digit_count = 0usize;
    while index < numeric_text.len() {
        let character = numeric_text[index..]
            .chars()
            .next()
            .expect("index remains on a character boundary");
        if character.is_ascii_digit() || matches!(character, '.' | ',') {
            digit_count += usize::from(character.is_ascii_digit());
            token.push(character);
            index += character.len_utf8();
            continue;
        }
        if character.is_whitespace() {
            let mut after_spaces = index;
            while after_spaces < numeric_text.len() {
                let next = numeric_text[after_spaces..]
                    .chars()
                    .next()
                    .expect("index remains on a character boundary");
                if !next.is_whitespace() {
                    break;
                }
                after_spaces += next.len_utf8();
            }
            if after_spaces < numeric_text.len()
                && numeric_text[after_spaces..]
                    .chars()
                    .next()
                    .is_some_and(|next| next.is_ascii_digit())
            {
                index = after_spaces;
                continue;
            }
        }
        break;
    }
    if digit_count == 0 {
        return ParsedLabResultText::InvalidNumeric;
    }
    if index < numeric_text.len()
        && numeric_text[index..]
            .chars()
            .next()
            .is_some_and(|character| matches!(character, 'e' | 'E'))
    {
        token.push('e');
        index += 1;
        if index < numeric_text.len()
            && numeric_text[index..]
                .chars()
                .next()
                .is_some_and(|character| matches!(character, '+' | '-'))
        {
            token.push(numeric_text.as_bytes()[index] as char);
            index += 1;
        }
        let exponent_digits_start = index;
        while index < numeric_text.len() && numeric_text.as_bytes()[index].is_ascii_digit() {
            token.push(numeric_text.as_bytes()[index] as char);
            index += 1;
        }
        if index == exponent_digits_start {
            return ParsedLabResultText::InvalidNumeric;
        }
    }

    let candidates = parse_localized_lab_number_candidates(&token);
    if candidates.is_empty() {
        return ParsedLabResultText::InvalidNumeric;
    }
    let raw_suffix = numeric_text[index..].trim();
    let (unit_suffix, annotated_flag) = split_lab_flag_annotation(raw_suffix);
    if !unit_suffix.is_empty() && !plausible_lab_unit_suffix(unit_suffix) {
        return if comparator.is_some() {
            ParsedLabResultText::InvalidNumeric
        } else {
            ParsedLabResultText::ComplexTextual
        };
    }
    ParsedLabResultText::Numeric {
        candidates,
        comparator,
        unit_suffix: (!unit_suffix.is_empty()).then(|| unit_suffix.to_string()),
        annotated_flag,
    }
}

fn normalized_lab_unit(value: &str) -> String {
    value
        .chars()
        .filter(|character| !character.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

fn lab_numbers_match(left: f64, right: f64) -> bool {
    let tolerance = left.abs().max(right.abs()).max(1.0) * 1e-9;
    (left - right).abs() <= tolerance
}

fn canonical_lab_comparator(value: Option<&str>) -> &str {
    match value {
        None | Some("") | Some("=") => "=",
        Some(value) => value,
    }
}

fn unambiguous_lab_flag(
    numeric_result: f64,
    comparator: Option<&str>,
    reference_low: f64,
    reference_high: f64,
) -> Option<&'static str> {
    match comparator {
        None | Some("") | Some("=") => Some(if numeric_result < reference_low {
            "low"
        } else if numeric_result > reference_high {
            "high"
        } else {
            "normal"
        }),
        Some("<") if numeric_result <= reference_low => Some("low"),
        Some("<=") if numeric_result < reference_low => Some("low"),
        Some(">") if numeric_result >= reference_high => Some("high"),
        Some(">=") if numeric_result > reference_high => Some("high"),
        _ => None,
    }
}

#[allow(clippy::result_large_err)]
fn validate_patient_lab_result_correction_consistency(
    lab: &NormalizedPatientLabResult,
) -> Result<(), axum::response::Response> {
    // Correction contract: numeric-looking display text must carry the same
    // numeric projection (with an omitted comparator equivalent to `=`).
    // Direct numeric observations with complete bounds use a canonical
    // normal/low/high flag; inequalities are checked only when classification
    // is mathematically unambiguous.
    match parse_lab_result_text_projection(&lab.result_text) {
        ParsedLabResultText::Textual | ParsedLabResultText::ComplexTextual => {
            if lab.numeric_result.is_some() || lab.comparator.is_some() {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Textual or complex result_text cannot retain numeric_result or comparator",
                ));
            }
        }
        ParsedLabResultText::InvalidNumeric => {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid numeric result_text",
            ));
        }
        ParsedLabResultText::Numeric {
            candidates,
            comparator,
            unit_suffix,
            annotated_flag,
        } => {
            let Some(numeric_result) = lab.numeric_result else {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Numeric result_text requires numeric_result",
                ));
            };
            if !candidates
                .iter()
                .any(|candidate| lab_numbers_match(*candidate, numeric_result))
            {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "result_text does not match numeric_result",
                ));
            }
            if canonical_lab_comparator(comparator)
                != canonical_lab_comparator(lab.comparator.as_deref())
            {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "result_text comparator does not match comparator",
                ));
            }
            if let Some(unit_suffix) = unit_suffix
                && lab.unit.as_deref().is_none_or(|unit| {
                    normalized_lab_unit(unit) != normalized_lab_unit(&unit_suffix)
                })
            {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "result_text unit does not match unit",
                ));
            }
            if annotated_flag.is_some_and(|expected| lab.abnormal_flag != expected) {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "result_text abnormal annotation contradicts abnormal_flag",
                ));
            }
        }
    }

    if let (Some(numeric_result), Some(reference_low), Some(reference_high)) =
        (lab.numeric_result, lab.reference_low, lab.reference_high)
        && let Some(expected) = unambiguous_lab_flag(
            numeric_result,
            lab.comparator.as_deref(),
            reference_low,
            reference_high,
        )
        && lab.abnormal_flag != expected
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "abnormal_flag contradicts numeric_result and reference range",
        ));
    }
    Ok(())
}

#[derive(Deserialize)]
struct CreatePatientCardEntryRequest {
    entry_date: String,
    category: String,
    source: Option<String>,
    content: String,
}

#[derive(Deserialize)]
struct CreatePatientMedicalOrderRequest {
    order_date: String,
    order_type: String,
    title: String,
    instructions: String,
    due_date: Option<String>,
    source: Option<String>,
}

#[derive(Deserialize)]
struct UpdatePatientMedicalOrderRequest {
    order_date: Option<String>,
    order_type: Option<String>,
    title: Option<String>,
    instructions: Option<String>,
    status: Option<String>,
    due_date: Option<String>,
    source: Option<String>,
}

#[derive(Deserialize)]
struct CreatePatientRiskScoreRequest {
    computed_at: String,
    score_type: String,
    score_value: f64,
    scale_max: Option<f64>,
    interpretation: Option<String>,
    source: Option<String>,
    inputs: Option<Value>,
}

#[derive(Deserialize)]
struct AssignRequest {
    user_id: Uuid,
}

#[derive(Deserialize)]
struct ListQuery {
    search: Option<String>,
    active_only: Option<bool>,
    provider_id: Option<Uuid>,
    doctor_id: Option<Uuid>,
    lifecycle: Option<String>,
    /// `today`: only active patients with a birthday today (the header «День рождения»).
    birthday: Option<String>,
    /// Only patients with an open portal request (the header «Запросы пациентов»).
    open_requests: Option<bool>,
}

#[derive(Deserialize)]
struct UpsertRelationRequest {
    related_patient_id: Option<Uuid>,
    related_name: String,
    relation_type: String,
    is_emergency_contact: Option<bool>,
    phone: Option<String>,
    notes: Option<String>,
    /// Where invoices to this relative go (Rechnungsempfänger).
    email: Option<String>,
    address_supplement: Option<String>,
    address_street: Option<String>,
    address_zip: Option<String>,
    address_city: Option<String>,
    address_country: Option<String>,
    /// Receives the patient's invoices unless an order names another payer.
    is_default_payer: Option<bool>,
    /// A separate contact is an organisation (box "Организация"): screened
    /// against the listed entities by its whole name. `None` keeps the stored
    /// answer on an update (older clients); a relation linked to a patient
    /// record is a person and stores none.
    is_organisation: Option<bool>,
    /// The related person's date of birth (`YYYY-MM-DD`): `None` keeps the
    /// stored value on an update (older clients), an empty string clears it.
    birth_date: Option<String>,
    /// The related person's citizenships as ISO 3166-1 alpha-2 codes (client
    /// decision 2026-11-02: several may be entered): `None` keeps the stored
    /// list on an update, an empty list clears it.
    citizenships: Option<Vec<String>>,
}

/// The relation's identity fields as sent: `None` keeps the stored value on
/// an update, `Some` replaces it (an empty date or list clears it).
struct RelationIdentityFields {
    birth_date: Option<Option<chrono::NaiveDate>>,
    citizenships: Option<Vec<String>>,
}

impl RelationIdentityFields {
    fn from_request(body: &UpsertRelationRequest) -> Result<Self, &'static str> {
        let birth_date = match body.birth_date.as_deref().map(str::trim) {
            None => None,
            Some("") => Some(None),
            Some(value) => {
                let date = chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d")
                    .map_err(|_| "Invalid relation birth_date format (YYYY-MM-DD)")?;
                if date > crate::app_time::today() {
                    return Err("Relation birth date lies in the future");
                }
                Some(Some(date))
            }
        };
        let citizenships = body
            .citizenships
            .as_deref()
            .map(crate::services::citizenships::normalize_citizenships)
            .transpose()?;
        Ok(Self {
            birth_date,
            citizenships,
        })
    }
}

#[derive(Deserialize)]
struct PatientLabelQuery {
    format: Option<String>,
}

#[derive(Clone)]
struct RequiredPatientDocumentRule {
    key: String,
    label: String,
    /// Document types (`art`) or generated templates that fulfil the rule,
    /// normalised by [`normalized_document_code`].
    art: Vec<String>,
    /// Categories that fulfil the rule, normalised likewise.
    category: Vec<String>,
    /// Only a signed document fulfils the rule (the consent form): a signed
    /// version from a paper scan or an electronic signature, or a document
    /// marked as signed (QA 2026-10-11 B-06).
    signed: bool,
}

/// One active document of the patient as the required-document rules see it.
struct RequiredDocumentCandidate<'a> {
    art: &'a str,
    generated_template_id: &'a str,
    category: &'a str,
    /// The compliance requirement its signature satisfied (`dsgvo`,
    /// `confidentiality_release`, …), normalised; empty when unsigned.
    compliance_kind: &'a str,
    signed: bool,
}

/// The DSGVO consent family: the Einverständniserklärung zur
/// Datenübermittlung in all its templates (adult, child, single custody), the
/// codes a consent scan is typed with, and `dsgvo`, the compliance kind of a
/// signed DSGVO consent and the type a converted lead's consent carries. A
/// signed document of the family fulfils every rule that names one of these
/// codes — the same documents set "DSGVO" in the legal status (QA 2026-10-12
/// B2-07).
const DSGVO_CONSENT_DOCUMENT_CODES: &[&str] = &[
    "dsgvo",
    "privacy_consents",
    "consent_data_release",
    "consent_data_release_child",
    "consent_data_release_single",
    "consent_form",
    "einverstaendniserklaerung",
    "gdpr_consent",
    "consent",
];

/// Whether a document is a DSGVO consent: signed as one (compliance kind
/// `dsgvo`), or typed or generated as one of the family. A
/// Schweigepflichtsentbindung (`confidentiality_release`) is not.
fn is_dsgvo_consent_candidate(document: &RequiredDocumentCandidate<'_>) -> bool {
    document.compliance_kind == "dsgvo"
        || [document.art, document.generated_template_id]
            .into_iter()
            .any(|code| !code.is_empty() && DSGVO_CONSENT_DOCUMENT_CODES.contains(&code))
}

/// A document code (type, template, category or a rule's matcher) in the one
/// form the rules compare: lower case, `_` for spaces and hyphens, German
/// umlauts and ß spelled out ("Einverständniserklärung" →
/// "einverstaendniserklaerung").
fn normalized_document_code(value: &str) -> String {
    let mut normalized = String::with_capacity(value.len());
    for character in value.trim().to_lowercase().chars() {
        match character {
            'ä' => normalized.push_str("ae"),
            'ö' => normalized.push_str("oe"),
            'ü' => normalized.push_str("ue"),
            'ß' => normalized.push_str("ss"),
            ' ' | '-' => normalized.push('_'),
            other => normalized.push(other),
        }
    }
    normalized
}

#[derive(Clone)]
pub(crate) struct PatientDocumentAlertsSummary {
    configured_rule_count: usize,
    document_pack_complete: bool,
    stored_document_pack_complete: bool,
    out_of_sync: bool,
    required_documents: Vec<Value>,
    missing_documents: Vec<Value>,
    missing_count: usize,
}

#[derive(Clone)]
pub(crate) struct PatientRecheckReadiness {
    pub(crate) can_create_order: bool,
    pub(crate) blocking_reasons: Vec<String>,
    pub(crate) payload: Value,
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

const PATIENT_CARD_ENTRY_CATEGORIES: &[&str] = &[
    "medical_update",
    "patient_report",
    "provider_report",
    "treatment_note",
    "followup_note",
    "warning",
    "other",
];

const PATIENT_MEDICAL_ORDER_TYPES: &[&str] = &[
    "physiotherapy",
    "diet",
    "lab_recheck",
    "imaging",
    "medication_followup",
    "procedure",
    "other",
];

const PATIENT_MEDICAL_ORDER_STATUSES: &[&str] = &["active", "completed", "cancelled"];

const PATIENT_RISK_SCORE_TYPES: &[&str] = &[
    "cha2ds2_vasc",
    "has_bled",
    "framingham",
    "fall_risk",
    "frailty",
    "nutrition_risk",
    "other",
];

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

const ALLOWED_PATIENT_FUNCTIONAL_LABELS: [&str; 5] = [
    "vip",
    "high_risk",
    "mobility_support",
    "fall_risk",
    "complex_coordination",
];
const ALLOWED_PATIENT_COUNTRIES: [&str; 21] = [
    "Germany",
    "Ukraine",
    "Austria",
    "Switzerland",
    "Poland",
    "Czech Republic",
    "Denmark",
    "Latvia",
    "Greece",
    "Turkey",
    "United Arab Emirates",
    "Saudi Arabia",
    "Egypt",
    "Nigeria",
    "Ghana",
    "Brazil",
    "China",
    "Russia",
    "Pakistan",
    "United Kingdom",
    "United States",
];
pub(crate) const ISO_3166_ALPHA_2_COUNTRY_CODES: &[&str] = &[
    "AD", "AE", "AF", "AG", "AI", "AL", "AM", "AO", "AQ", "AR", "AS", "AT", "AU", "AW", "AX", "AZ",
    "BA", "BB", "BD", "BE", "BF", "BG", "BH", "BI", "BJ", "BL", "BM", "BN", "BO", "BQ", "BR", "BS",
    "BT", "BV", "BW", "BY", "BZ", "CA", "CC", "CD", "CF", "CG", "CH", "CI", "CK", "CL", "CM", "CN",
    "CO", "CR", "CU", "CV", "CW", "CX", "CY", "CZ", "DE", "DJ", "DK", "DM", "DO", "DZ", "EC", "EE",
    "EG", "EH", "ER", "ES", "ET", "FI", "FJ", "FK", "FM", "FO", "FR", "GA", "GB", "GD", "GE", "GF",
    "GG", "GH", "GI", "GL", "GM", "GN", "GP", "GQ", "GR", "GS", "GT", "GU", "GW", "GY", "HK", "HM",
    "HN", "HR", "HT", "HU", "ID", "IE", "IL", "IM", "IN", "IO", "IQ", "IR", "IS", "IT", "JE", "JM",
    "JO", "JP", "KE", "KG", "KH", "KI", "KM", "KN", "KP", "KR", "KW", "KY", "KZ", "LA", "LB", "LC",
    "LI", "LK", "LR", "LS", "LT", "LU", "LV", "LY", "MA", "MC", "MD", "ME", "MF", "MG", "MH", "MK",
    "ML", "MM", "MN", "MO", "MP", "MQ", "MR", "MS", "MT", "MU", "MV", "MW", "MX", "MY", "MZ", "NA",
    "NC", "NE", "NF", "NG", "NI", "NL", "NO", "NP", "NR", "NU", "NZ", "OM", "PA", "PE", "PF", "PG",
    "PH", "PK", "PL", "PM", "PN", "PR", "PS", "PT", "PW", "PY", "QA", "RE", "RO", "RS", "RU", "RW",
    "SA", "SB", "SC", "SD", "SE", "SG", "SH", "SI", "SJ", "SK", "SL", "SM", "SN", "SO", "SR", "SS",
    "ST", "SV", "SX", "SY", "SZ", "TC", "TD", "TF", "TG", "TH", "TJ", "TK", "TL", "TM", "TN", "TO",
    "TR", "TT", "TV", "TW", "TZ", "UA", "UG", "UM", "US", "UY", "UZ", "VA", "VC", "VE", "VG", "VI",
    "VN", "VU", "WF", "WS", "YE", "YT", "ZA", "ZM", "ZW",
];
const ALLOWED_PATIENT_NATIONALITIES: [&str; 21] = [
    "German",
    "Ukrainian",
    "Austrian",
    "Swiss",
    "Polish",
    "Czech",
    "Danish",
    "Latvian",
    "Greek",
    "Turkish",
    "Emirati",
    "Saudi",
    "Egyptian",
    "Nigerian",
    "Ghanaian",
    "Brazilian",
    "Chinese",
    "Russian",
    "Pakistani",
    "British",
    "American",
];
pub(crate) const ALLOWED_PATIENT_LANGUAGES: &[&str] = &[
    "aa", "ab", "ae", "af", "ak", "am", "an", "ar", "as", "av", "ay", "az", "ba", "be", "bg", "bh",
    "bi", "bm", "bn", "bo", "br", "bs", "ca", "ce", "ch", "co", "cr", "cs", "cu", "cv", "cy", "da",
    "de", "dv", "dz", "ee", "el", "en", "eo", "es", "et", "eu", "fa", "ff", "fi", "fj", "fo", "fr",
    "fy", "ga", "gd", "gl", "gn", "gu", "gv", "ha", "he", "hi", "ho", "hr", "ht", "hu", "hy", "hz",
    "ia", "id", "ie", "ig", "ii", "ik", "io", "is", "it", "iu", "ja", "jv", "ka", "kg", "ki", "kj",
    "kk", "kl", "km", "kn", "ko", "kr", "ks", "ku", "kv", "kw", "ky", "la", "lb", "lg", "li", "ln",
    "lo", "lt", "lu", "lv", "mg", "mh", "mi", "mk", "ml", "mn", "mr", "ms", "mt", "my", "na", "nb",
    "nd", "ne", "ng", "nl", "nn", "no", "nr", "nv", "ny", "oc", "oj", "om", "or", "os", "pa", "pi",
    "pl", "ps", "pt", "qu", "rm", "rn", "ro", "ru", "rw", "sa", "sc", "sd", "se", "sg", "si", "sk",
    "sl", "sm", "sn", "so", "sq", "sr", "ss", "st", "su", "sv", "sw", "ta", "te", "tg", "th", "ti",
    "tk", "tl", "tn", "to", "tr", "ts", "tt", "tw", "ty", "ug", "uk", "ur", "uz", "ve", "vi", "vo",
    "wa", "wo", "xh", "yi", "yo", "za", "zh", "zu",
];

/// A birth date before 1900 is a typing error, not a patient (QA 2026-12-08,
/// T6-16: 01.01.1800 was stored).
const BIRTH_DATE_TOO_EARLY: &str = "birth_date cannot be before 1900-01-01";

fn earliest_birth_date() -> chrono::NaiveDate {
    chrono::NaiveDate::from_ymd_opt(1900, 1, 1).expect("valid date")
}

/// Refused with the code `minor_requires_guardian` (QA T6-09).
const MINOR_GUARDIAN_REQUIRED: &str =
    "Minor patients require a guardian/parent relation or guardian emergency contact";

fn validate_create(req: &CreatePatientRequest) -> Result<(), &'static str> {
    let first_name = req.first_name.trim();
    let last_name = req.last_name.trim();
    let birth_date = req.birth_date.trim();

    if first_name.is_empty() || first_name.len() > 200 {
        return Err("First name required (max 200)");
    }
    if last_name.is_empty() || last_name.len() > 200 {
        return Err("Last name required (max 200)");
    }
    if birth_date.is_empty() {
        return Err("Birth date required");
    }
    let parsed_birth_date = chrono::NaiveDate::parse_from_str(birth_date, "%Y-%m-%d")
        .map_err(|_| "Invalid birth_date format (YYYY-MM-DD)")?;
    // A future birth date made a "minor" nobody can be (QA 2026-11-11 V-15).
    if parsed_birth_date > crate::app_time::today() {
        return Err("birth_date cannot be in the future");
    }
    if parsed_birth_date < earliest_birth_date() {
        return Err(BIRTH_DATE_TOO_EARLY);
    }
    match req.gender.as_str() {
        "male" => {}
        "female" => {}
        "diverse" => {}
        _ => return Err("Gender must be male, female, or diverse"),
    }
    if let Some(ref it) = req.insurance_type {
        match it.as_str() {
            "private" => {}
            "public" => {}
            "self_pay" => {}
            "foreign" => {}
            _ => return Err("Invalid insurance type"),
        }
    }
    validate_optional_patient_select(
        req.nationality.as_deref(),
        &ALLOWED_PATIENT_NATIONALITIES,
        "nationality",
    )?;
    validate_optional_patient_select(
        req.residence_country.as_deref(),
        &ALLOWED_PATIENT_COUNTRIES,
        "residence_country",
    )?;
    validate_optional_patient_select(
        req.address_country.as_deref(),
        &ALLOWED_PATIENT_COUNTRIES,
        "address_country",
    )?;
    validate_patient_languages(req.languages.as_deref())?;
    if let Some(contacts) = req.contacts.as_ref() {
        for contact in contacts {
            validate_patient_contact_payload(contact)?;
        }
    } else {
        // Without a contact list the legacy fields become the contacts.
        validate_optional_patient_phone(req.phone_primary.as_deref())?;
        validate_optional_patient_phone(req.phone_secondary.as_deref())?;
        validate_optional_patient_email(req.email.as_deref())?;
    }
    if let Some(relations) = req.patient_relations.as_ref() {
        for relation in relations {
            validate_relation_payload_fields(relation)?;
        }
    }
    if let Some(codes) = req.citizenships.as_deref() {
        crate::services::citizenships::normalize_citizenships(codes)?;
    }
    if is_minor_birth_date(parsed_birth_date, crate::app_time::today()) && !has_minor_guardian(req)
    {
        return Err(MINOR_GUARDIAN_REQUIRED);
    }
    Ok(())
}

fn validate_patient_contact_payload(contact: &PatientContactRequest) -> Result<(), &'static str> {
    let kind = contact.contact_kind.trim();
    match kind {
        "phone" | "email" => {}
        _ => return Err("Invalid contact kind"),
    }
    match contact.contact_type.as_deref().unwrap_or("private").trim() {
        "work" | "private" | "other" => {}
        _ => return Err("Invalid contact type"),
    }
    if contact.value.trim().len() > 255 {
        return Err("Contact value max 255");
    }
    if contact.notes.as_deref().unwrap_or("").trim().len() > 1000 {
        return Err("Contact notes max 1000");
    }
    // An empty value is dropped by normalize_patient_contacts.
    if kind == "email" {
        validate_optional_patient_email(Some(&contact.value))
    } else {
        validate_optional_patient_phone(Some(&contact.value))
    }
}

/// An e-mail address as every GMED form accepts it (`crate::email_address`).
pub(crate) fn is_valid_contact_email(value: &str) -> bool {
    crate::email_address::is_valid_email(value)
}

/// A phone number as the lead wizard accepts it: at least six digits, the
/// same bar the lead identity check uses to compare phone numbers.
pub(crate) fn is_valid_contact_phone(value: &str) -> bool {
    value.chars().filter(char::is_ascii_digit).count() >= 6
}

fn validate_optional_patient_email(value: Option<&str>) -> Result<(), &'static str> {
    match value.map(str::trim) {
        Some(email) if !email.is_empty() && !is_valid_contact_email(email) => {
            Err("Enter a valid email address")
        }
        _ => Ok(()),
    }
}

fn validate_optional_patient_phone(value: Option<&str>) -> Result<(), &'static str> {
    match value.map(str::trim) {
        Some(phone) if !phone.is_empty() && !is_valid_contact_phone(phone) => {
            Err("Enter a valid phone number")
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod patient_contact_validation_tests {
    use super::{
        PatientContactRequest, is_valid_contact_email, is_valid_contact_phone,
        validate_patient_contact_payload,
    };

    fn contact(kind: &str, value: &str) -> PatientContactRequest {
        PatientContactRequest {
            contact_kind: kind.to_string(),
            contact_type: None,
            value: value.to_string(),
            is_primary: None,
            notes: None,
        }
    }

    #[test]
    fn email_follows_the_lead_wizard_rule() {
        for valid in ["anna@example.com", " anna.muster@klinik.co.uk "] {
            assert!(is_valid_contact_email(valid), "{valid}");
        }
        for invalid in [
            "a@b.c",
            "a@b.c.",
            "bad@x",
            "bad@",
            "@example.com",
            "a b@example.com",
            "a@@b.de",
            "a@b.",
            "plain",
        ] {
            assert!(!is_valid_contact_email(invalid), "{invalid}");
        }
    }

    #[test]
    fn phone_needs_at_least_six_digits() {
        assert!(is_valid_contact_phone("+49 (151) 123-456"));
        assert!(is_valid_contact_phone("0151123456"));
        assert!(!is_valid_contact_phone("abc"));
        assert!(!is_valid_contact_phone("+49 12"));
    }

    #[test]
    fn contact_values_are_checked_by_kind_and_may_stay_empty() {
        assert_eq!(
            validate_patient_contact_payload(&contact("email", "bad@x")),
            Err("Enter a valid email address")
        );
        assert_eq!(
            validate_patient_contact_payload(&contact("phone", "abc")),
            Err("Enter a valid phone number")
        );
        assert!(validate_patient_contact_payload(&contact("email", "anna@example.com")).is_ok());
        assert!(validate_patient_contact_payload(&contact("phone", "+49 151 1234567")).is_ok());
        assert!(validate_patient_contact_payload(&contact("email", "  ")).is_ok());
        assert!(validate_patient_contact_payload(&contact("phone", "")).is_ok());
    }
}

fn normalize_patient_text(value: impl AsRef<str>, max_len: usize) -> Option<String> {
    let normalized = value.as_ref().trim();
    if normalized.is_empty() {
        return None;
    }
    Some(normalized.chars().take(max_len).collect())
}

fn normalize_patient_contacts(
    contacts: Option<Vec<PatientContactRequest>>,
    phone_primary: Option<&str>,
    phone_secondary: Option<&str>,
    email: Option<&str>,
) -> Vec<NormalizedPatientContact> {
    let mut normalized = match contacts {
        Some(contacts) => contacts
            .into_iter()
            .flat_map(|contact| {
                let value = contact.value.trim().to_string();
                if value.is_empty() {
                    return None;
                }
                Some(NormalizedPatientContact {
                    contact_kind: match contact.contact_kind.trim() {
                        "email" => "email".to_string(),
                        _ => "phone".to_string(),
                    },
                    contact_type: match contact.contact_type.as_deref().unwrap_or("private").trim()
                    {
                        "work" => "work".to_string(),
                        "other" => "other".to_string(),
                        _ => "private".to_string(),
                    },
                    value,
                    is_primary: contact.is_primary.unwrap_or(false),
                    notes: contact
                        .notes
                        .and_then(|value| normalize_patient_text(value, 1000)),
                })
            })
            .collect::<Vec<_>>(),
        None => {
            let mut contacts = Vec::new();
            if let Some(value) = normalize_patient_text(phone_primary.unwrap_or_default(), 255) {
                contacts.push(NormalizedPatientContact {
                    contact_kind: "phone".to_string(),
                    contact_type: "private".to_string(),
                    value,
                    is_primary: true,
                    notes: None,
                });
            }
            if let Some(value) = normalize_patient_text(phone_secondary.unwrap_or_default(), 255) {
                contacts.push(NormalizedPatientContact {
                    contact_kind: "phone".to_string(),
                    contact_type: "private".to_string(),
                    value,
                    is_primary: false,
                    notes: None,
                });
            }
            if let Some(value) = normalize_patient_text(email.unwrap_or_default(), 255) {
                contacts.push(NormalizedPatientContact {
                    contact_kind: "email".to_string(),
                    contact_type: "private".to_string(),
                    value,
                    is_primary: true,
                    notes: None,
                });
            }
            contacts
        }
    };

    for kind in ["phone", "email"] {
        let mut first_index = None;
        let mut primary_seen = false;
        for (index, contact) in normalized.iter_mut().enumerate() {
            if contact.contact_kind != kind {
                continue;
            }
            if first_index.is_none() {
                first_index = Some(index);
            }
            if contact.is_primary && !primary_seen {
                primary_seen = true;
            } else if contact.is_primary {
                contact.is_primary = false;
            }
        }
        if !primary_seen && let Some(index) = first_index {
            normalized[index].is_primary = true;
        }
    }

    normalized
}

fn patient_contact_legacy_values(
    contacts: &[NormalizedPatientContact],
) -> (Option<String>, Option<String>, Option<String>) {
    let phone_primary = contacts
        .iter()
        .find(|contact| contact.contact_kind == "phone" && contact.is_primary)
        .or_else(|| {
            contacts
                .iter()
                .find(|contact| contact.contact_kind == "phone")
        })
        .map(|contact| contact.value.clone());
    let phone_secondary = contacts
        .iter()
        .find(|contact| {
            contact.contact_kind == "phone"
                && Some(contact.value.as_str()) != phone_primary.as_deref()
        })
        .map(|contact| contact.value.clone());
    let email = contacts
        .iter()
        .find(|contact| contact.contact_kind == "email" && contact.is_primary)
        .or_else(|| {
            contacts
                .iter()
                .find(|contact| contact.contact_kind == "email")
        })
        .map(|contact| contact.value.clone());

    (phone_primary, phone_secondary, email)
}

fn validate_optional_patient_select(
    value: Option<&str>,
    allowed_values: &[&str],
    field_name: &'static str,
) -> Result<(), &'static str> {
    let Some(value) = value else {
        return Ok(());
    };
    let value = value.trim();
    if value.is_empty()
        || allowed_values.contains(&value)
        || is_iso_3166_alpha_2_country_code(value)
    {
        return Ok(());
    }
    match field_name {
        "nationality" => Err("Invalid nationality"),
        "residence_country" => Err("Invalid residence_country"),
        "address_country" => Err("Invalid address_country"),
        _ => Err("Invalid select value"),
    }
}

fn validate_optional_patient_select_update(
    value: Option<&str>,
    current: Option<&str>,
    allowed_values: &[&str],
    field_name: &'static str,
) -> Result<(), &'static str> {
    let Some(value) = value else {
        return Ok(());
    };
    let value = value.trim();
    if value.is_empty()
        || allowed_values.contains(&value)
        || is_iso_3166_alpha_2_country_code(value)
    {
        return Ok(());
    }
    if current.is_some_and(|current| current.trim() == value) {
        return Ok(());
    }
    match field_name {
        "nationality" => Err("Invalid nationality"),
        "residence_country" => Err("Invalid residence_country"),
        "address_country" => Err("Invalid address_country"),
        _ => Err("Invalid select value"),
    }
}

fn is_iso_3166_alpha_2_country_code(value: &str) -> bool {
    let normalized = value.trim().to_ascii_uppercase();
    ISO_3166_ALPHA_2_COUNTRY_CODES.contains(&normalized.as_str())
}

#[cfg(test)]
mod nationality_validation_tests {
    use super::{ALLOWED_PATIENT_NATIONALITIES, validate_optional_patient_select};

    #[test]
    fn accepts_comprehensive_iso_citizenship_codes_and_legacy_values() {
        assert!(
            validate_optional_patient_select(
                Some("FR"),
                &ALLOWED_PATIENT_NATIONALITIES,
                "nationality",
            )
            .is_ok()
        );
        assert!(
            validate_optional_patient_select(
                Some("JP"),
                &ALLOWED_PATIENT_NATIONALITIES,
                "nationality",
            )
            .is_ok()
        );
        assert!(
            validate_optional_patient_select(
                Some("German"),
                &ALLOWED_PATIENT_NATIONALITIES,
                "nationality",
            )
            .is_ok()
        );
        assert!(
            validate_optional_patient_select(
                Some("ZZ"),
                &ALLOWED_PATIENT_NATIONALITIES,
                "nationality",
            )
            .is_err()
        );
    }
}

fn validate_patient_languages(languages: Option<&[String]>) -> Result<(), &'static str> {
    let Some(languages) = languages else {
        return Ok(());
    };
    for language in languages {
        let language = language.trim().to_ascii_lowercase();
        if !language.is_empty() && !ALLOWED_PATIENT_LANGUAGES.contains(&language.as_str()) {
            return Err("Invalid patient language");
        }
    }
    Ok(())
}

fn normalize_patient_select_value(value: Option<String>) -> Option<String> {
    value.and_then(|value| {
        let trimmed = value.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    })
}

fn normalize_patient_language_values(
    languages: Option<Vec<String>>,
) -> Result<Vec<String>, &'static str> {
    let mut normalized = Vec::new();
    for language in languages.unwrap_or_default() {
        let language = language.trim().to_ascii_lowercase();
        if language.is_empty() {
            continue;
        }
        if !ALLOWED_PATIENT_LANGUAGES.contains(&language.as_str()) {
            return Err("Invalid patient language");
        }
        if !normalized.iter().any(|item| item == &language) {
            normalized.push(language);
        }
    }
    Ok(normalized)
}

fn normalize_patient_language_values_for_update(
    languages: Vec<String>,
    current: &[String],
) -> Result<Vec<String>, &'static str> {
    let mut normalized = Vec::new();
    for language in languages {
        let language = language.trim().to_ascii_lowercase();
        if language.is_empty() {
            continue;
        }
        let language = if ALLOWED_PATIENT_LANGUAGES.contains(&language.as_str()) {
            language
        } else if let Some(current) = current
            .iter()
            .find(|current| current.trim().eq_ignore_ascii_case(&language))
        {
            current.trim().to_string()
        } else {
            return Err("Invalid patient language");
        };
        if !normalized.iter().any(|item| item == &language) {
            normalized.push(language);
        }
    }
    Ok(normalized)
}

#[cfg(test)]
mod patient_language_validation_tests {
    use super::{
        normalize_patient_language_values, normalize_patient_language_values_for_update,
        validate_patient_languages,
    };

    #[test]
    fn accepts_and_normalizes_iso_639_1_languages() {
        let input = vec!["uz".to_string(), " UZ ".to_string(), "de".to_string()];

        assert!(validate_patient_languages(Some(&input)).is_ok());
        assert_eq!(
            normalize_patient_language_values(Some(input)).unwrap(),
            vec!["uz".to_string(), "de".to_string()]
        );
    }

    #[test]
    fn rejects_unknown_language_codes() {
        let input = vec!["xx".to_string()];

        assert_eq!(
            validate_patient_languages(Some(&input)),
            Err("Invalid patient language")
        );
    }

    #[test]
    fn preserves_legacy_values_during_update() {
        let current = vec!["Legacy language".to_string()];

        assert_eq!(
            normalize_patient_language_values_for_update(
                vec![" legacy LANGUAGE ".to_string()],
                &current,
            )
            .unwrap(),
            current
        );
    }
}

fn is_minor_birth_date(birth_date: chrono::NaiveDate, today: chrono::NaiveDate) -> bool {
    let mut age = today.year() - birth_date.year();
    if (today.month(), today.day()) < (birth_date.month(), birth_date.day()) {
        age -= 1;
    }
    age < 18
}

fn has_minor_guardian(req: &CreatePatientRequest) -> bool {
    if let Some(relations) = req.patient_relations.as_ref()
        && relations.iter().any(|relation| {
            is_guardian_or_parent_relation_type(&relation.relation_type)
                && !relation.related_name.trim().is_empty()
        })
    {
        return true;
    }

    has_guardian_or_parent_contact(
        req.emergency_contact_relation.as_deref(),
        req.emergency_contact_name.as_deref(),
        req.emergency_contact_phone.as_deref(),
    )
}

fn has_guardian_or_parent_contact(
    relation: Option<&str>,
    name: Option<&str>,
    phone: Option<&str>,
) -> bool {
    is_guardian_or_parent_relation_type(relation.unwrap_or(""))
        && name.is_some_and(|value| !value.trim().is_empty())
        && phone.is_some_and(|value| !value.trim().is_empty())
}

fn is_guardian_or_parent_relation_type(value: &str) -> bool {
    matches!(value.trim(), "guardian" | "parent" | "mother" | "father")
}

fn validate_relation_payload_fields(body: &UpsertRelationRequest) -> Result<(), &'static str> {
    if body.related_name.trim().is_empty() || body.related_name.trim().len() > 200 {
        return Err("Related name required (max 200)");
    }

    match body.relation_type.trim() {
        "spouse" | "wife" | "husband" | "parent" | "mother" | "father" | "child" | "sibling"
        | "relative" | "guardian" | "ward" | "caregiver" | "friend" | "other" => {}
        _ => return Err("Invalid relation type"),
    }

    if body
        .email
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .is_some_and(|email| !crate::routes::invoices::payer::is_plausible_email(email))
    {
        return Err("Invalid relation e-mail address");
    }
    if [
        &body.address_supplement,
        &body.address_street,
        &body.address_zip,
        &body.address_city,
        &body.address_country,
    ]
    .into_iter()
    .flatten()
    .any(|value| value.trim().chars().count() > 200)
    {
        return Err("Relation address field is too long (max 200)");
    }
    RelationIdentityFields::from_request(body)?;

    Ok(())
}

fn generate_patient_id(seq: i64) -> String {
    let now = crate::app_time::local(chrono::Utc::now());
    format!("P-{}-{:04}", now.format("%Y%m%d"), seq)
}

fn patient_label_format_json(format: PatientLabelFormat) -> Value {
    json!({
        "id": format.id,
        "label": format.label,
        "width_mm": format.width_mm,
        "height_mm": format.height_mm,
    })
}

#[allow(clippy::result_large_err)]
fn resolve_patient_label_format(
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

/// Settings are JSONB strings; the loader decodes them with `#>> '{}'`, so a
/// stored line break arrives as a real newline instead of the escape `\n`.
fn normalize_setting_text_value(value: Option<&str>) -> Option<String> {
    let normalized = value?.trim();
    (!normalized.is_empty()).then(|| normalized.to_string())
}

fn money_json(value: rust_decimal::Decimal) -> String {
    crate::money::money_string(value)
}

pub(crate) fn patient_label_salutation(gender: &str) -> &'static str {
    match gender {
        "male" => "Herr",
        "female" => "Frau",
        "diverse" => "Div",
        _ => "",
    }
}

fn resolve_country_abbreviation(raw: &str) -> Option<String> {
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

fn patient_pdf_brand(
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

/// The list row's balance from the card header's statement summary: the
/// patient's own signed balance (third parties' invoices, advances and
/// overpayments left out, as the header does), its side, and the summary for
/// the same presentation.
fn apply_staff_balance_summary(map: &mut Map<String, Value>, summary: Value) {
    use rust_decimal::Decimal;
    let amount = |key: &str| {
        summary[key]
            .as_str()
            .and_then(|value| value.trim().parse::<Decimal>().ok())
    };
    let third_party_net = amount("third_party_net_balance").unwrap_or_else(|| {
        amount("third_party_open_due")
            .unwrap_or(Decimal::ZERO)
            .max(Decimal::ZERO)
    });
    let (balance, side) = if summary["balance_side"] == "reconciliation_required" {
        let own_provisional = amount("patient_own_provisional_balance").unwrap_or_else(|| {
            amount("provisional_balance").unwrap_or(Decimal::ZERO) - third_party_net
        });
        (own_provisional, "reconciliation_required")
    } else if let Some(own) = amount("patient_own_balance").or_else(|| {
        let third_party_open = amount("third_party_open_due")
            .unwrap_or(Decimal::ZERO)
            .max(Decimal::ZERO);
        amount("closing_balance").map(|closing| closing - third_party_open)
    }) {
        let side = if own > Decimal::ZERO {
            "debit"
        } else if own < Decimal::ZERO {
            "credit"
        } else {
            "settled"
        };
        (own, side)
    } else {
        let own_provisional = amount("patient_own_provisional_balance").unwrap_or_else(|| {
            amount("provisional_balance").unwrap_or(Decimal::ZERO) - third_party_net
        });
        (own_provisional, "reconciliation_required")
    };
    if let Some(currency) = summary["currency"].as_str() {
        map.insert("account_balance_currency".to_string(), json!(currency));
    }
    map.insert(
        "account_balance".to_string(),
        json!(crate::money::round_cents(balance).normalize().to_string()),
    );
    map.insert("account_balance_side".to_string(), json!(side));
    map.insert("account_balance_summary".to_string(), summary);
}

async fn list_patients(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Query(query): Query<ListQuery>,
) -> impl IntoResponse {
    auth.require_capability(Capability::PatientsView)?;

    let active_only = query.active_only.unwrap_or(true);
    let search = query.search.unwrap_or_default();
    let search_pattern = format!("%{search}%");
    let provider_id = query.provider_id;
    let doctor_id = query.doctor_id;
    let include_financial_balance = matches!(
        auth.role,
        Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Billing
    );
    let policies = load_patient_field_policies(&state, &auth).await?;
    let (search_fields_sql, search_phone_allowed) =
        patient_list_search_fields_sql(&policies, auth.role.has_full_access());
    let view_rule_scope = load_patient_view_rule_scope(&state, &auth).await?;
    let requires_patient_assignment = access::requires_patient_assignment(auth.role);
    let baseline_patient_ids = if requires_patient_assignment {
        let mut patient_ids = access::load_active_patient_assignment_set(&state.db, auth.user_id)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, user_id = %auth.user_id, "Failed to load patient access scope");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate patient access",
                )
            })?;
        if auth.role == Role::Concierge {
            patient_ids.extend(
                access::load_active_concierge_task_patient_access_set(&state.db, auth.user_id)
                    .await
                    .map_err(|e| {
                        tracing::error!(error = %e, user_id = %auth.user_id, "Failed to load Concierge task patient scope");
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to validate patient access",
                        )
                    })?,
            );
        }
        patient_ids
    } else {
        HashSet::new()
    };
    let baseline_patient_ids = baseline_patient_ids.iter().copied().collect::<Vec<_>>();
    let allowed_record_ids = view_rule_scope.allowed_record_ids().collect::<Vec<_>>();
    let record_rule_ids = view_rule_scope.record_rule_ids().collect::<Vec<_>>();
    let all_view_decision = view_rule_scope.all_decision();
    let lifecycle = query
        .lifecycle
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if let Some(value) = lifecycle {
        match value {
            "prospective" | "active" | "inactive" | "deleted" => {}
            _ => {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Invalid lifecycle filter",
                ));
            }
        }
        match auth.role {
            Role::PatientManager | Role::Ceo => {}
            _ => {
                return Err(err(
                    StatusCode::FORBIDDEN,
                    "Insufficient permissions for lifecycle filter",
                ));
            }
        }
    }

    // The login row and the subscription are shown to the roles that manage
    // patient access (owner request 2026-10-05).
    let include_portal_access = matches!(
        auth.role,
        Role::Ceo | Role::CeoAssistant | Role::PatientManager
    );
    // «День рождения» in the header (owner 2026-12-10): today's birthdays of
    // active patients; nothing for a caller who does not see birth dates.
    let birthday_sql = match query.birthday.as_deref().map(str::trim) {
        None | Some("") => String::new(),
        Some("today") if birth_date_visible(&state, &auth).await? => format!(
            "AND {}",
            crate::services::patient_birthdays::active_birthday_condition("CURRENT_DATE")
        ),
        Some("today") => "AND false".to_string(),
        Some(_) => {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid birthday filter",
            ));
        }
    };
    let list_sql = format!(
        r#"WITH patient_currencies AS (
               SELECT invoice.patient_id, UPPER(TRIM(invoice.currency)) AS currency
               FROM invoices invoice
               WHERE $6::boolean = true
                 AND invoice.status <> 'cancelled'
                 AND TRIM(COALESCE(invoice.currency, '')) <> ''
               UNION
               SELECT external.patient_id, UPPER(TRIM(external.currency)) AS currency
               FROM external_invoices external
               WHERE $6::boolean = true
                 AND external.patient_id IS NOT NULL
                 AND external.status <> 'cancelled'
                 AND TRIM(COALESCE(external.currency, '')) <> ''
               UNION
               SELECT adjustment.patient_id, UPPER(TRIM(adjustment.currency)) AS currency
               FROM patient_balance_adjustments adjustment
               WHERE $6::boolean = true
                 AND TRIM(COALESCE(adjustment.currency, '')) <> ''
               UNION
               SELECT settlement.patient_id, UPPER(TRIM(settlement.currency)) AS currency
               FROM order_termination_settlements settlement
               WHERE $6::boolean = true
                 AND settlement.status = 'open'
                 AND TRIM(COALESCE(settlement.currency, '')) <> ''
           ), primary_currency AS (
               SELECT DISTINCT ON (patient_id)
                      patient_id,
                      currency
               FROM patient_currencies
               ORDER BY patient_id, (currency <> 'EUR'), currency
           ), source_allocations AS (
               SELECT allocation.advance_invoice_id,
                      COALESCE(SUM(allocation.amount_gross), 0) AS allocated
               FROM invoice_prepayment_allocations allocation
               GROUP BY allocation.advance_invoice_id
           ), invoice_positions AS (
               SELECT invoice.patient_id,
                      COALESCE(SUM(
                          CASE
                              WHEN invoice.invoice_type <> 'advance'
                               AND invoice.status NOT IN ('draft', 'cancelled')
                                  THEN GREATEST(
                                      invoice.total_gross
                                          - invoice.credited_amount
                                          - invoice.paid_amount
                                          - invoice.prepayment_applied_amount,
                                      0
                                  )
                              ELSE 0
                          END
                      ), 0) AS invoice_due,
                      COALESCE(SUM(
                          CASE
                              WHEN invoice.invoice_type = 'advance'
                               AND invoice.status NOT IN ('draft', 'cancelled')
                                  THEN GREATEST(
                                      LEAST(
                                          invoice.paid_amount,
                                          GREATEST(invoice.total_gross - invoice.credited_amount, 0)
                                      ) - COALESCE(source.allocated, 0),
                                      0
                                  )
                              ELSE 0
                          END
                      ), 0) AS available_prepayment,
                      COUNT(*) FILTER (
                          WHERE invoice.invoice_type <> 'advance'
                            AND invoice.status NOT IN ('draft', 'cancelled')
                      )::bigint AS released_invoice_count
               FROM invoices invoice
               JOIN primary_currency pc
                 ON pc.patient_id = invoice.patient_id
                AND UPPER(TRIM(invoice.currency)) = pc.currency
               LEFT JOIN source_allocations source
                 ON source.advance_invoice_id = invoice.id
               WHERE $6::boolean = true
               GROUP BY invoice.patient_id
           ), external_allocations AS (
               SELECT allocation.external_invoice_id,
                      COALESCE(SUM(allocation.amount_gross), 0) AS allocated
               FROM external_invoice_patient_invoice_allocations allocation
               JOIN invoices target ON target.id = allocation.patient_invoice_id
               WHERE allocation.reversed_at IS NULL
                 AND target.status NOT IN ('draft', 'cancelled')
               GROUP BY allocation.external_invoice_id
           ), external_positions AS (
               -- Patient receivable per the view: a supplier invoice that a
               -- billed order service covers is GMED's cost, not a claim.
               SELECT external.patient_id,
                      COALESCE(SUM(GREATEST(
                          receivable.patient_receivable_gross - COALESCE(allocation.allocated, 0),
                          0
                      )), 0) AS external_receivable
               FROM external_invoices external
               JOIN primary_currency pc
                 ON pc.patient_id = external.patient_id
                AND UPPER(TRIM(external.currency)) = pc.currency
               JOIN external_invoice_receivable_balances receivable
                 ON receivable.external_invoice_id = external.id
               LEFT JOIN external_allocations allocation
                 ON allocation.external_invoice_id = external.id
               WHERE $6::boolean = true
                 AND external.status <> 'cancelled'
                 AND receivable.patient_receivable_gross > 0
               GROUP BY external.patient_id
           ), manual_positions AS (
               SELECT adjustment.patient_id,
                      COALESCE(SUM(
                          CASE
                              WHEN adjustment.direction = 'debit' THEN adjustment.amount
                              ELSE -adjustment.amount
                          END
                      ), 0) AS manual_balance
               FROM patient_balance_adjustments adjustment
               JOIN primary_currency pc
                 ON pc.patient_id = adjustment.patient_id
                AND UPPER(TRIM(adjustment.currency)) = pc.currency
               WHERE $6::boolean = true
               GROUP BY adjustment.patient_id
           ), financial_positions AS (
               SELECT scoped.patient_id,
                      scoped.currency AS account_balance_currency,
                      COALESCE(invoice.invoice_due, 0)
                          + COALESCE(external.external_receivable, 0)
                          + COALESCE(manual.manual_balance, 0)
                          - COALESCE(invoice.available_prepayment, 0) AS account_balance,
                      COALESCE(external.external_receivable, 0) > 0
                          AND COALESCE(invoice.released_invoice_count, 0) > 0
                          AS reconciliation_required
               FROM primary_currency scoped
               LEFT JOIN invoice_positions invoice ON invoice.patient_id = scoped.patient_id
               LEFT JOIN external_positions external ON external.patient_id = scoped.patient_id
               LEFT JOIN manual_positions manual ON manual.patient_id = scoped.patient_id
           )
           SELECT p.id, p.patient_id, p.title, p.first_name, p.last_name,
                   p.birth_date, p.gender, p.nationality, p.residence_country,
                   p.languages, p.functional_labels, p.phone_primary, p.email,
                   p.insurance_provider, p.insurance_type,
                   p.is_active, p.lifecycle_status, p.created_at,
                   COALESCE(financial.account_balance, 0)::text AS account_balance,
                   COALESCE(financial.account_balance_currency, 'EUR') AS account_balance_currency,
                   CASE
                       WHEN COALESCE(financial.reconciliation_required, false)
                           THEN 'reconciliation_required'
                       WHEN COALESCE(financial.account_balance, 0) > 0 THEN 'debit'
                       WHEN COALESCE(financial.account_balance, 0) < 0 THEN 'credit'
                       ELSE 'settled'
                   END AS account_balance_side,
                   financial.patient_id IS NOT NULL AS has_financial_position,
                   portal.id AS portal_user_id,
                   portal.email AS portal_email,
                   portal.is_active AS portal_active,
                   portal.password_reset_required AS portal_password_change_pending,
                   portal.last_login_at AS portal_last_login_at,
                   portal.login_emailed_at AS portal_login_emailed_at,
                   portal.access_requested_at AS portal_access_requested_at,
                   portal.login_email_delivery AS portal_login_email_delivery,
                   subscription.package_key AS subscription_package_key,
                   subscription.name AS subscription_name,
                   subscription.status AS subscription_status,
                   subscription.starts_on AS subscription_starts_on,
                   subscription.ends_on AS subscription_ends_on
           FROM patients p
           LEFT JOIN financial_positions financial ON financial.patient_id = p.id
           LEFT JOIN LATERAL ({login_sql}) portal ON true
           LEFT JOIN LATERAL (
               SELECT sp.package_key, sp.name, psp.status, psp.starts_on, psp.ends_on
               FROM patient_service_packages psp
               JOIN service_packages sp ON sp.id = psp.package_id
               WHERE psp.patient_id = p.id AND psp.status IN ('active', 'paused', 'draft')
               ORDER BY (psp.status = 'active') DESC, psp.assigned_at DESC
               LIMIT 1
           ) subscription ON true
           WHERE (
                ($5::text IS NOT NULL AND p.lifecycle_status = $5)
                OR (
                    $5::text IS NULL
                    AND p.lifecycle_status NOT IN ('prospective', 'deleted')
                    AND ($1::bool = false OR p.is_active = true)
                )
             )
             {birthday_sql}
             AND ($2::text = '%%'
                  -- Every word of the query, in any order ("Anna Muster",
                  -- "Muster Anna"; QA 2026-10-12, A2-05). Only columns
                  -- visible under `field_access_policies` are searched so
                  -- hidden/masked fields cannot be probed as an oracle.
                  OR search_tokens_match(concat_ws(' ', {search_fields_sql}), $12)
                  OR ($17::bool
                      AND length(regexp_replace($2, '\D', '', 'g')) >= 3
                      -- A phone-like query only (QA 2026-11-12, B S3-6).
                      AND $2 !~ '[[:alpha:]]'
                      AND phone_digits(concat_ws(' ', p.phone_primary, p.phone_secondary)) LIKE '%' || regexp_replace($2, '\D', '', 'g') || '%'))
             AND (
                $3::uuid IS NULL
                OR (
                    NOT $13::bool
                    AND EXISTS (
                        SELECT 1
                        FROM appointments a
                        WHERE a.patient_id = p.id
                          AND a.provider_id = $3
                          AND (NOT $14::bool OR a.appointment_type <> 'medical')
                          AND (NOT $15::bool OR a.interpreter_id = $16 OR a.owner_user_id = $16)
                    )
                )
                OR (
                    NOT $15::bool
                    AND EXISTS (
                        SELECT 1
                        FROM order_leistungen ol
                        JOIN orders o ON o.id = ol.order_id
                        WHERE o.patient_id = p.id
                          AND ol.provider_id = $3
                          AND (
                              NOT $14::bool
                              OR EXISTS (
                                  SELECT 1
                                  FROM providers pr
                                  WHERE pr.id = ol.provider_id
                                    AND pr.provider_type = 'non_medical'
                              )
                          )
                    )
                )
             )
             AND (
                $4::uuid IS NULL
                OR (
                    NOT $13::bool
                    AND EXISTS (
                        SELECT 1
                        FROM appointments a
                        WHERE a.patient_id = p.id
                          AND a.doctor_id = $4
                          AND (NOT $14::bool OR a.appointment_type <> 'medical')
                          AND (NOT $15::bool OR a.interpreter_id = $16 OR a.owner_user_id = $16)
                    )
                )
                OR (
                    NOT $15::bool
                    AND EXISTS (
                        SELECT 1
                        FROM order_leistungen ol
                        JOIN orders o ON o.id = ol.order_id
                        WHERE o.patient_id = p.id
                          AND ol.doctor_id = $4
                          AND (
                              NOT $14::bool
                              OR EXISTS (
                                  SELECT 1
                                  FROM providers pr
                                  WHERE pr.id = ol.provider_id
                                    AND pr.provider_type = 'non_medical'
                              )
                          )
                    )
                )
             )
             AND (
                p.id = ANY($9::uuid[])
                OR (
                    NOT (p.id = ANY($10::uuid[]))
                    AND (
                        $11::boolean = true
                        OR (
                            $11::boolean IS NULL
                            AND ($7::boolean = false OR p.id = ANY($8::uuid[]))
                        )
                    )
                )
             )
             -- «Запросы пациентов» in the header: only patients with an open
             -- portal request (owner 2026-12-10).
             AND (NOT $18::bool OR EXISTS (
                SELECT 1 FROM ({open_requests_sql}) open_request
                WHERE open_request.patient_id = p.id))
           ORDER BY p.created_at DESC
           LIMIT 100"#,
        open_requests_sql = crate::routes::portal_requests::OPEN_PATIENT_PORTAL_REQUESTS_SQL,
        login_sql = crate::routes::patient_portal_access::PATIENT_PORTAL_LOGIN_SQL,
        search_fields_sql = search_fields_sql,
        birthday_sql = birthday_sql,
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe::<&str>(&list_sql))
        .bind(active_only)
        .bind(search_pattern)
        .bind(provider_id)
        .bind(doctor_id)
        .bind(lifecycle)
        .bind(include_financial_balance)
        .bind(requires_patient_assignment)
        .bind(&baseline_patient_ids)
        .bind(&allowed_record_ids)
        .bind(&record_rule_ids)
        .bind(all_view_decision)
        .bind(search.trim())
        .bind(auth.role == Role::Billing)
        .bind(auth.role == Role::Concierge)
        .bind(auth.role == Role::Interpreter)
        .bind(auth.user_id)
        .bind(search_phone_allowed)
        .bind(query.open_requests.unwrap_or(false))
        .fetch_all(&state.db)
        .await;

    match rows {
        Ok(rows) => {
            let mut patients = Vec::with_capacity(rows.len());
            let mut with_ledger: Vec<(usize, Uuid, Option<String>)> = Vec::new();
            for r in rows {
                let patient_id: Uuid = r.try_get("id").map_err(|_| {
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to decode patient",
                    )
                })?;

                let baseline_allows =
                    !requires_patient_assignment || baseline_patient_ids.contains(&patient_id);
                if !view_rule_scope
                    .decision(patient_id)
                    .unwrap_or(baseline_allows)
                {
                    continue;
                }

                let row_currency = r
                    .try_get::<Option<String>, _>("account_balance_currency")
                    .ok()
                    .flatten()
                    .filter(|value| !value.trim().is_empty());

                let mut summary = build_patient_summary_json(
                    &auth,
                    &policies,
                    PatientSummaryInput {
                        id: patient_id,
                        patient_id: r.try_get("patient_id").unwrap_or_default(),
                        title: r.try_get("title").unwrap_or_default(),
                        first_name: r.try_get("first_name").unwrap_or_default(),
                        last_name: r.try_get("last_name").unwrap_or_default(),
                        birth_date: r.try_get("birth_date").map_err(|_| {
                            err(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                "Failed to decode patient",
                            )
                        })?,
                        gender: r.try_get("gender").unwrap_or_default(),
                        nationality: r.try_get("nationality").unwrap_or_default(),
                        residence_country: r.try_get("residence_country").unwrap_or_default(),
                        languages: r.try_get("languages").unwrap_or_default(),
                        functional_labels: r.try_get("functional_labels").unwrap_or_default(),
                        phone_primary: r.try_get("phone_primary").unwrap_or_default(),
                        email: r.try_get("email").unwrap_or_default(),
                        insurance_provider: r.try_get("insurance_provider").unwrap_or_default(),
                        insurance_type: r.try_get("insurance_type").unwrap_or_default(),
                        is_active: r.try_get("is_active").unwrap_or(true),
                        lifecycle_status: r
                            .try_get("lifecycle_status")
                            .unwrap_or_else(|_| "active".to_string()),
                        account_balance: include_financial_balance.then(|| {
                            r.try_get("account_balance")
                                .unwrap_or_else(|_| "0".to_string())
                        }),
                        account_balance_currency: include_financial_balance
                            .then(|| row_currency.clone().unwrap_or_else(|| "EUR".to_string())),
                        account_balance_side: include_financial_balance.then(|| {
                            r.try_get("account_balance_side")
                                .unwrap_or_else(|_| "settled".to_string())
                        }),
                        created_at: r.try_get("created_at").map_err(|_| {
                            err(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                "Failed to decode patient",
                            )
                        })?,
                    },
                );
                if include_portal_access && let Value::Object(map) = &mut summary {
                    map.insert(
                        "portal_account".to_string(),
                        patient_portal_account_summary(&r),
                    );
                    map.insert("subscription".to_string(), patient_subscription_summary(&r));
                }
                if include_financial_balance
                    && r.try_get::<bool, _>("has_financial_position")
                        .unwrap_or(false)
                {
                    with_ledger.push((patients.len(), patient_id, row_currency));
                }
                patients.push(summary);
            }
            // The balance of the card header (QA verify2 B-3): the same
            // account statement, so the list nets overpayment credit the
            // same way.
            let mut summaries = Vec::with_capacity(with_ledger.len());
            for chunk in with_ledger.chunks(8) {
                let mut tasks = tokio::task::JoinSet::new();
                for (index, patient_id, currency) in chunk {
                    let state = state.clone();
                    let index = *index;
                    let patient_id = *patient_id;
                    let currency = currency.clone();
                    tasks.spawn(async move {
                        (
                            index,
                            crate::routes::patient_financials::staff_balance_summary(
                                &state, patient_id, currency,
                            )
                            .await,
                        )
                    });
                }
                while let Some(joined) = tasks.join_next().await {
                    match joined {
                        Ok(value) => summaries.push(value),
                        Err(error) => {
                            tracing::error!(%error, "patient balance task");
                            return Err(err(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                "Failed to list patients",
                            ));
                        }
                    }
                }
            }
            for (index, summary) in summaries {
                let summary = match summary {
                    Ok(value) => value,
                    Err(error) => {
                        tracing::error!(%error, "load the patient balance for the list");
                        return Err(err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to list patients",
                        ));
                    }
                };
                if let Some(Value::Object(map)) = patients.get_mut(index) {
                    apply_staff_balance_summary(map, summary);
                }
            }
            // Open portal requests of the row's patient (owner 2026-12-10):
            // the «Новый запрос» chip, for the staff who see the login row.
            if include_portal_access {
                let ids: Vec<Uuid> = patients
                    .iter()
                    .filter_map(|patient| patient.get("id")?.as_str()?.parse().ok())
                    .collect();
                let mut open_requests =
                    crate::routes::portal_requests::load_open_patient_requests(&state.db, &ids)
                        .await
                        .map_err(|error| {
                            tracing::error!(%error, "load open portal requests for the list");
                            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to list patients")
                        })?;
                for patient in &mut patients {
                    let id = patient
                        .get("id")
                        .and_then(Value::as_str)
                        .and_then(|value| value.parse::<Uuid>().ok());
                    if let (Some(id), Value::Object(map)) = (id, patient) {
                        map.insert(
                            "open_portal_requests".to_string(),
                            Value::Array(open_requests.remove(&id).unwrap_or_default()),
                        );
                    }
                }
            }
            Ok(Json(patients))
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to list patients");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to list patients",
            ))
        }
    }
}

async fn get_patient(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> impl IntoResponse {
    auth.require_capability(Capability::PatientsView)?;

    match sqlx::query(
        r#"SELECT id, patient_id, title, first_name, last_name,
                  birth_date, gender, nationality, citizenships, residence_country,
                  languages, functional_labels, phone_primary, phone_secondary, email,
                  address_supplement, address_street, address_city, address_zip, address_country,
                  insurance_provider, insurance_number, insurance_type,
                  emergency_contact_name, emergency_contact_phone, emergency_contact_relation,
                  passport_number, passport_expiry,
                  id_document_type, id_issuing_authority, id_issuing_country, id_issued_on,
                  intake_profile, source_lead_id, lead_snapshot,
                  legal_status, clinical_warnings, notes, is_active, lifecycle_status,
                  created_at, updated_at
           FROM patients WHERE id = $1"#,
    )
    .bind(patient_uuid)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(r)) => {
            let patient_id = r.try_get::<Uuid, _>("id").map_err(|_| {
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to decode patient",
                )
            })?;
            if !has_patient_access(&state, &auth, patient_id).await? {
                return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
            }

            let policies = load_patient_field_policies(&state, &auth).await?;
            let contacts = load_patient_contacts(&state, patient_id).await?;
            let stored_legal_status = r.try_get::<Value, _>("legal_status").unwrap_or(Value::Null);
            let mut patient_json = build_patient_detail_json(
                &auth,
                &policies,
                PatientDetailInput {
                    id: patient_id,
                    patient_id: r.try_get("patient_id").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    title: r.try_get("title").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    first_name: r.try_get("first_name").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    last_name: r.try_get("last_name").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    birth_date: r.try_get("birth_date").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    gender: r.try_get("gender").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    nationality: r.try_get("nationality").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    residence_country: r.try_get("residence_country").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    languages: r.try_get("languages").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    functional_labels: r.try_get("functional_labels").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    phone_primary: r.try_get("phone_primary").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    phone_secondary: r.try_get("phone_secondary").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    email: r.try_get("email").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    contacts,
                    address_supplement: r.try_get("address_supplement").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    address_street: r.try_get("address_street").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    address_city: r.try_get("address_city").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    address_zip: r.try_get("address_zip").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    address_country: r.try_get("address_country").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    insurance_provider: r.try_get("insurance_provider").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    insurance_number: r.try_get("insurance_number").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    insurance_type: r.try_get("insurance_type").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    emergency_contact_name: r.try_get("emergency_contact_name").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    emergency_contact_phone: r.try_get("emergency_contact_phone").map_err(
                        |_| {
                            err(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                "Failed to decode patient",
                            )
                        },
                    )?,
                    emergency_contact_relation: r.try_get("emergency_contact_relation").map_err(
                        |_| {
                            err(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                "Failed to decode patient",
                            )
                        },
                    )?,
                    passport_number: r.try_get("passport_number").unwrap_or_default(),
                    passport_expiry: r.try_get("passport_expiry").unwrap_or_default(),
                    id_document_type: r.try_get("id_document_type").unwrap_or_default(),
                    id_issuing_authority: r.try_get("id_issuing_authority").unwrap_or_default(),
                    id_issuing_country: r.try_get("id_issuing_country").unwrap_or_default(),
                    id_issued_on: r.try_get("id_issued_on").unwrap_or_default(),
                    intake_profile: r.try_get("intake_profile").unwrap_or_else(|_| json!({})),
                    source_lead_id: r.try_get("source_lead_id").unwrap_or_default(),
                    lead_snapshot: r.try_get("lead_snapshot").unwrap_or_else(|_| json!({})),
                    legal_status: r.try_get("legal_status").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    clinical_warnings: r.try_get("clinical_warnings").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    notes: r.try_get("notes").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    is_active: r.try_get("is_active").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    lifecycle_status: r
                        .try_get("lifecycle_status")
                        .unwrap_or_else(|_| "active".to_string()),
                    created_at: r.try_get("created_at").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                    updated_at: r.try_get("updated_at").map_err(|_| {
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to decode patient",
                        )
                    })?,
                },
            );
            // Citizenships (ISO codes, several) follow the nationality policy.
            if matches!(
                field_access(&policies, "nationality", auth.role.has_full_access()),
                Some(FieldAccess::Visible | FieldAccess::Masked)
            ) && let Some(map) = patient_json.as_object_mut()
            {
                map.insert(
                    "citizenships".to_string(),
                    json!(
                        r.try_get::<Vec<String>, _>("citizenships")
                            .unwrap_or_default()
                    ),
                );
            }
            // Once the patient has a framework contract, the contract gives the
            // shown contract status; the stored copy goes stale when a contract
            // is signed elsewhere or a profile save resends an old value (QA T6-23).
            if patient_json.get("legal_status").is_some() {
                let derived = crate::routes::contracts::effective_patient_contract_status(
                    &state.db, patient_id,
                )
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, "Failed to load patient contract status");
                    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to get patient")
                })?;
                if let Some(status) = derived
                    && let Some(legal_status) = patient_json.get_mut("legal_status")
                {
                    if !legal_status.is_object() {
                        *legal_status = json!({});
                    }
                    if let Some(fields) = legal_status.as_object_mut() {
                        fields.insert("contract_status".to_string(), json!(status));
                        fields.insert("contract_status_from_contracts".to_string(), json!(true));
                    }
                }
            }
            // Whoever sees the legal status sees which signed documents carry
            // DSGVO consent and the confidentiality release (owner decision
            // 2026-10-12).
            if patient_json.get("legal_status").is_some() {
                let evidence =
                    load_legal_status_evidence(&state, patient_id, &stored_legal_status).await?;
                if let Some(map) = patient_json.as_object_mut() {
                    map.insert("legal_status_evidence".to_string(), evidence);
                }
            }
            state.audit_sender.try_send(audit::domain_event(
                "view_patient",
                Some(auth.user_id),
                "patient",
                Some(patient_uuid),
                json!({
                    "role": auth.role,
                    "visible_fields": collect_visible_fields(&patient_json),
                }),
            ));

            Ok(Json(patient_json))
        }
        Ok(None) => Err(err(StatusCode::NOT_FOUND, "Patient not found")),
        Err(e) => {
            tracing::error!(error = %e, "Failed to get patient");
            Err(err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to get patient",
            ))
        }
    }
}

async fn load_patient_contacts(
    state: &AppState,
    patient_id: Uuid,
) -> Result<Vec<PatientContactInput>, axum::response::Response> {
    let rows = sqlx::query(
        r#"SELECT id, contact_kind, contact_type, value, is_primary, notes
           FROM patient_contacts
           WHERE patient_id = $1
           ORDER BY contact_kind DESC, is_primary DESC, created_at ASC, id ASC"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "Failed to load patient contacts");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient contacts",
        )
    })?;

    Ok(rows
        .into_iter()
        .map(|row| PatientContactInput {
            id: row.try_get("id").unwrap_or_default(),
            contact_kind: row.try_get("contact_kind").unwrap_or_default(),
            contact_type: row
                .try_get("contact_type")
                .unwrap_or_else(|_| "private".to_string()),
            value: row.try_get("value").unwrap_or_default(),
            is_primary: row.try_get("is_primary").unwrap_or(false),
            notes: row.try_get("notes").unwrap_or_default(),
        })
        .collect())
}

async fn replace_patient_contacts_tx(
    tx: &mut Transaction<'_, Postgres>,
    patient_id: Uuid,
    contacts: &[NormalizedPatientContact],
) -> Result<(), axum::response::Response> {
    sqlx::query("DELETE FROM patient_contacts WHERE patient_id = $1")
        .bind(patient_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = %patient_id, "Failed to clear patient contacts");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update patient contacts",
            )
        })?;

    for contact in contacts {
        sqlx::query(
            r#"INSERT INTO patient_contacts (
                    patient_id, contact_kind, contact_type, value, is_primary, notes
               ) VALUES ($1, $2, $3, $4, $5, $6)"#,
        )
        .bind(patient_id)
        .bind(&contact.contact_kind)
        .bind(&contact.contact_type)
        .bind(&contact.value)
        .bind(contact.is_primary)
        .bind(contact.notes.as_deref())
        .execute(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = %patient_id, "Failed to insert patient contact");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update patient contacts",
            )
        })?;
    }

    Ok(())
}

/// Patients on file with the same first and last name (trimmed, case ignored)
/// and the same birth date (QA T6-03). Of a patient the caller cannot open
/// only the number and the name are named; its id is left out.
async fn possible_duplicate_patients(
    state: &AppState,
    auth: &AuthUser,
    first_name: &str,
    last_name: &str,
    birth_date: chrono::NaiveDate,
) -> Result<Vec<Value>, axum::response::Response> {
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, "Failed to check patient duplicates");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create patient",
        )
    };
    let rows = sqlx::query(
        r#"SELECT id, patient_id, first_name, last_name
           FROM patients
           WHERE lower(btrim(first_name)) = lower($1)
             AND lower(btrim(last_name)) = lower($2)
             AND birth_date = $3
             AND lifecycle_status <> 'deleted'
           ORDER BY created_at, id
           LIMIT 5"#,
    )
    .bind(first_name)
    .bind(last_name)
    .bind(birth_date)
    .fetch_all(&state.db)
    .await
    .map_err(failed)?;
    let mut duplicates = Vec::with_capacity(rows.len());
    for row in rows {
        let id: Uuid = row.try_get("id").map_err(failed)?;
        let name = format!(
            "{} {}",
            row.try_get::<String, _>("first_name").unwrap_or_default(),
            row.try_get::<String, _>("last_name").unwrap_or_default()
        );
        let mut duplicate = json!({
            "patient_id": row.try_get::<String, _>("patient_id").unwrap_or_default(),
            "name": name.trim(),
        });
        if has_patient_access(state, auth, id).await? {
            duplicate["id"] = json!(id);
        }
        duplicates.push(duplicate);
    }
    Ok(duplicates)
}

async fn create_patient(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Json(body): Json<CreatePatientRequest>,
) -> impl IntoResponse {
    auth.require_capability(Capability::PatientsEdit)?;

    if let Err(msg) = validate_create(&body) {
        if msg == MINOR_GUARDIAN_REQUIRED {
            return Err(super::contracts::coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "minor_requires_guardian",
                msg,
            ));
        }
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, msg));
    }

    let CreatePatientRequest {
        title,
        first_name,
        last_name,
        birth_date,
        gender,
        nationality,
        residence_country,
        languages,
        functional_labels,
        phone_primary,
        phone_secondary,
        email,
        contacts,
        address_supplement,
        address_street,
        address_city,
        address_zip,
        address_country,
        insurance_provider,
        insurance_number,
        insurance_type,
        emergency_contact_name,
        emergency_contact_phone,
        emergency_contact_relation,
        patient_relations,
        notes,
        citizenships,
        check_duplicates,
    } = body;

    let first_name = first_name.trim().to_string();
    let last_name = last_name.trim().to_string();
    let birth_date =
        chrono::NaiveDate::parse_from_str(birth_date.trim(), "%Y-%m-%d").map_err(|_| {
            err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid birth_date format (YYYY-MM-DD)",
            )
        })?;
    // The same name and birth date as a patient on file: staff are warned and
    // may create the patient anyway (QA T6-03).
    if check_duplicates.unwrap_or(false) {
        let duplicates =
            possible_duplicate_patients(&state, &auth, &first_name, &last_name, birth_date).await?;
        if !duplicates.is_empty() {
            return Err((
                StatusCode::CONFLICT,
                Json(json!({
                    "error": "patient_possible_duplicate",
                    "message": "A patient with the same name and birth date already exists",
                    "duplicates": duplicates,
                })),
            )
                .into_response());
        }
    }

    let seq: i64 = sqlx::query_scalar!("SELECT nextval('patient_id_seq') AS \"val!\"")
        .fetch_one(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "Failed to get patient sequence");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create patient",
            )
        })?;

    let pid = generate_patient_id(seq);
    let citizenships = match citizenships
        .as_deref()
        .map(crate::services::citizenships::normalize_citizenships)
        .transpose()
    {
        Ok(codes) => codes.unwrap_or_default(),
        Err(message) => return Err(err(StatusCode::UNPROCESSABLE_ENTITY, message)),
    };
    // Several citizenships; `nationality` keeps the first one for readers
    // that expect a single country (list column, filter, documents).
    let nationality = citizenships
        .first()
        .cloned()
        .or_else(|| normalize_patient_select_value(nationality));
    let residence_country = normalize_patient_select_value(residence_country);
    let address_country = normalize_patient_select_value(address_country);
    let langs = match normalize_patient_language_values(languages) {
        Ok(values) => values,
        Err(message) => return Err(err(StatusCode::UNPROCESSABLE_ENTITY, message)),
    };
    let functional_labels = match normalize_functional_labels(functional_labels) {
        Ok(Some(labels)) => labels,
        Ok(None) => Vec::new(),
        Err(response) => return Err(response),
    };
    let normalized_contacts = normalize_patient_contacts(
        contacts,
        phone_primary.as_deref(),
        phone_secondary.as_deref(),
        email.as_deref(),
    );
    let derived_phone_primary = normalized_contacts
        .iter()
        .find(|contact| contact.contact_kind == "phone" && contact.is_primary)
        .or_else(|| {
            normalized_contacts
                .iter()
                .find(|contact| contact.contact_kind == "phone")
        })
        .map(|contact| contact.value.clone());
    let derived_phone_secondary = normalized_contacts
        .iter()
        .find(|contact| {
            contact.contact_kind == "phone"
                && Some(contact.value.as_str()) != derived_phone_primary.as_deref()
        })
        .map(|contact| contact.value.clone());
    let derived_email = normalized_contacts
        .iter()
        .find(|contact| contact.contact_kind == "email" && contact.is_primary)
        .or_else(|| {
            normalized_contacts
                .iter()
                .find(|contact| contact.contact_kind == "email")
        })
        .map(|contact| contact.value.clone());

    if let Some(relations) = patient_relations.as_ref() {
        for relation in relations {
            if let Some(related_patient_id) = relation.related_patient_id {
                ensure_related_patient_usable(&state, &auth, related_patient_id).await?;
            }
        }
    }

    let address_supplement = address_supplement
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let inserted = sqlx::query(
        r#"INSERT INTO patients (
            patient_id, title, first_name, last_name, birth_date, gender,
            nationality, residence_country, languages, functional_labels,
            phone_primary, phone_secondary, email,
            address_supplement, address_street, address_city, address_zip, address_country,
            insurance_provider, insurance_number, insurance_type,
            emergency_contact_name, emergency_contact_phone, emergency_contact_relation,
            notes, created_by
        ) VALUES (
            $1, $2, $3, $4, $5, $6, $7, $8, $9,
            $10, $11, $12, $13, $14, $15, $16, $17,
            $18, $19, $20, $21, $22, $23, $24, $25, $26
        ) RETURNING id, patient_id, created_at"#,
    )
    .bind(pid)
    .bind(title)
    .bind(first_name)
    .bind(last_name)
    .bind(birth_date)
    .bind(gender)
    .bind(nationality)
    .bind(residence_country)
    .bind(&langs)
    .bind(&functional_labels)
    .bind(derived_phone_primary)
    .bind(derived_phone_secondary)
    .bind(derived_email)
    .bind(address_supplement)
    .bind(address_street)
    .bind(address_city)
    .bind(address_zip)
    .bind(address_country)
    .bind(insurance_provider)
    .bind(insurance_number)
    .bind(insurance_type)
    .bind(emergency_contact_name)
    .bind(emergency_contact_phone)
    .bind(emergency_contact_relation)
    .bind(notes)
    .bind(auth.user_id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "Failed to create patient");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create patient",
        )
    })?;
    let row_id: Uuid = inserted.try_get("id").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create patient",
        )
    })?;
    let row_patient_id: String = inserted.try_get("patient_id").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to create patient",
        )
    })?;
    let row_created_at: chrono::DateTime<chrono::Utc> =
        inserted.try_get("created_at").map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create patient",
            )
        })?;
    struct CreatedPatientRow {
        id: Uuid,
        patient_id: String,
        created_at: chrono::DateTime<chrono::Utc>,
    }
    let row = CreatedPatientRow {
        id: row_id,
        patient_id: row_patient_id,
        created_at: row_created_at,
    };

    if !citizenships.is_empty() {
        sqlx::query("UPDATE patients SET citizenships = $2 WHERE id = $1")
            .bind(row.id)
            .bind(&citizenships)
            .execute(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, patient_id = %row.id, "Failed to store patient citizenships");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create patient",
                )
            })?;
    }

    for contact in &normalized_contacts {
        sqlx::query(
            r#"INSERT INTO patient_contacts (
                    patient_id, contact_kind, contact_type, value, is_primary, notes
               ) VALUES ($1, $2, $3, $4, $5, $6)"#,
        )
        .bind(row.id)
        .bind(&contact.contact_kind)
        .bind(&contact.contact_type)
        .bind(&contact.value)
        .bind(contact.is_primary)
        .bind(contact.notes.as_deref())
        .execute(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = %row.id, "Failed to create patient contact");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create patient contact",
            )
        })?;
    }

    if let Some(relations) = patient_relations {
        for relation in relations {
            // Validated with the request (`validate_relation_payload_fields`).
            let identity = RelationIdentityFields::from_request(&relation)
                .map_err(|message| err(StatusCode::UNPROCESSABLE_ENTITY, message))?;
            let billing = RelationBillingFields::from_request(&relation);
            sqlx::query(
                r#"INSERT INTO patient_relations (
                        patient_id, related_patient_id, related_name, relation_type,
                        is_emergency_contact, phone, notes, email, address_supplement,
                        address_street, address_zip, address_city, address_country,
                        birth_date, citizenships
                   ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)"#,
            )
            .bind(row.id)
            .bind(relation.related_patient_id)
            .bind(relation.related_name.trim())
            .bind(relation.relation_type.trim())
            .bind(relation.is_emergency_contact.unwrap_or(false))
            .bind(relation.phone.as_deref())
            .bind(relation.notes.as_deref())
            .bind(relation.email.as_deref())
            .bind(billing.address_supplement.1)
            .bind(billing.street.1)
            .bind(billing.zip.1)
            .bind(billing.city.1)
            .bind(billing.country.1)
            .bind(identity.birth_date.flatten())
            .bind(identity.citizenships.unwrap_or_default())
            .execute(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, patient_id = %row.id, "Failed to create initial patient relation");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to create patient relation",
                )
            })?;
        }
    }

    sqlx::query!(
        "INSERT INTO patient_assignments (patient_id, user_id, assigned_by) VALUES ($1, $2, $2)",
        row.id,
        auth.user_id
    )
    .execute(&state.db)
    .await
    .ok();

    state.audit_sender.try_send(audit::domain_event(
        "create_patient",
        Some(auth.user_id),
        "patient",
        Some(row.id),
        serde_json::json!({ "patient_id": row.patient_id }),
    ));

    tracing::info!(by = %auth.user_id, patient = %row.patient_id, "Patient created");

    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.created",
        row.id,
        serde_json::json!({}),
    )
    .await;

    Ok((
        StatusCode::CREATED,
        Json(serde_json::json!({
            "id": row.id,
            "patient_id": row.patient_id,
            "created_at": row.created_at,
        })),
    ))
}

/// Effective contracting identities only: explicit contact and patient UUIDs,
/// active custody slots, and no medical, consent or file data in the snapshot.
async fn linked_representative_identity(
    conn: &mut sqlx::PgConnection,
    lead_id: Uuid,
    patient_id: Uuid,
) -> Result<Value, sqlx::Error> {
    let Some(loaded) = super::lead_representatives::load(conn, lead_id).await? else {
        return Ok(json!({}));
    };
    let active: HashSet<Uuid> = loaded
        .representation
        .representatives
        .iter()
        .filter(|person| person.slot.is_some())
        .map(|person| person.id)
        .collect();
    let identities = crate::services::lead_guardian_identity::load(conn, lead_id).await?;
    let mut result = Map::new();
    for identity in identities {
        if let Some(contact_id) = identity.contact_id
            && identity.related_patient_id == Some(patient_id)
            && active.contains(&contact_id)
        {
            result.insert(contact_id.to_string(), json!({
                "contact":identity.contact,"extras":identity.extras,
                "citizenships":identity.citizenships,"residences":identity.residences,"role":identity.role,
            }));
        }
    }
    Ok(Value::Object(result))
}

async fn lock_linked_representative_identities(
    conn: &mut sqlx::PgConnection,
    patient_id: Uuid,
) -> Result<Vec<(Uuid, Value)>, sqlx::Error> {
    // Lead-before-patient lock order matches representative edits and keeps
    // the active link/custody stable across the canonical profile update.
    let leads: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT l.id FROM leads l
        WHERE l.qualification_status <> 'deleted' AND EXISTS (
            SELECT 1 FROM jsonb_array_elements(CASE WHEN jsonb_typeof(l.trusted_contacts)='array'
                THEN l.trusted_contacts ELSE '[]'::jsonb END) contact
            WHERE lower(btrim(contact->>'related_patient_id'))=$1::text
        ) ORDER BY l.id FOR UPDATE OF l"#,
    )
    .bind(patient_id)
    .fetch_all(&mut *conn)
    .await?;
    sqlx::query("SELECT id FROM patients WHERE id=$1 FOR UPDATE")
        .bind(patient_id)
        .fetch_optional(&mut *conn)
        .await?;
    let mut snapshots = Vec::new();
    for lead_id in leads {
        let snapshot = linked_representative_identity(conn, lead_id, patient_id).await?;
        if snapshot
            .as_object()
            .is_some_and(|object| !object.is_empty())
        {
            snapshots.push((lead_id, snapshot));
        }
    }
    Ok(snapshots)
}

async fn update_patient(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Json(body): Json<UpdatePatientRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsEdit) {
        return e;
    }
    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }

    let current = match sqlx::query(
        r#"SELECT title, first_name, last_name, phone_primary, phone_secondary, email,
                  birth_date, gender,
                  nationality, residence_country, languages, functional_labels,
                  address_supplement, address_street, address_city, address_zip, address_country,
                  insurance_provider, insurance_number, insurance_type,
                  emergency_contact_name, emergency_contact_phone, emergency_contact_relation,
                  passport_number, passport_expiry,
                  id_document_type, id_issuing_authority, id_issuing_country, id_issued_on,
                  notes, clinical_warnings, citizenships, legal_status
           FROM patients
           WHERE id = $1"#,
    )
    .bind(patient_uuid)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(r)) => r,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Patient not found"),
        Err(e) => {
            tracing::error!(error = %e, "DB error");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update patient",
            );
        }
    };
    // What the card showed before the save, to name the fields it changes.
    let stored_text = |key: &str| current.try_get::<Option<String>, _>(key).ok().flatten();
    let profile_before = json!({
        "title": stored_text("title"),
        "first_name": stored_text("first_name"),
        "last_name": stored_text("last_name"),
        "birth_date": current
            .try_get::<Option<chrono::NaiveDate>, _>("birth_date")
            .ok()
            .flatten()
            .map(|date| date.to_string()),
        "gender": stored_text("gender"),
        "phone_primary": stored_text("phone_primary"),
        "phone_secondary": stored_text("phone_secondary"),
        "email": stored_text("email"),
        "nationality": stored_text("nationality"),
        "residence_country": stored_text("residence_country"),
        "languages": current.try_get::<Vec<String>, _>("languages").unwrap_or_default(),
        "functional_labels": current
            .try_get::<Vec<String>, _>("functional_labels")
            .unwrap_or_default(),
        "address_supplement": stored_text("address_supplement"),
        "address_street": stored_text("address_street"),
        "address_city": stored_text("address_city"),
        "address_zip": stored_text("address_zip"),
        "address_country": stored_text("address_country"),
        "insurance_provider": stored_text("insurance_provider"),
        "insurance_number": stored_text("insurance_number"),
        "insurance_type": stored_text("insurance_type"),
        "emergency_contact_name": stored_text("emergency_contact_name"),
        "emergency_contact_phone": stored_text("emergency_contact_phone"),
        "emergency_contact_relation": stored_text("emergency_contact_relation"),
        "passport_number": stored_text("passport_number"),
        "passport_expiry": current
            .try_get::<Option<chrono::NaiveDate>, _>("passport_expiry")
            .ok()
            .flatten()
            .map(|date| date.to_string()),
        "id_document_type": stored_text("id_document_type"),
        "id_issuing_authority": stored_text("id_issuing_authority"),
        "id_issuing_country": stored_text("id_issuing_country"),
        "id_issued_on": current
            .try_get::<Option<chrono::NaiveDate>, _>("id_issued_on")
            .ok()
            .flatten()
            .map(|date| date.to_string()),
        "notes": stored_text("notes"),
        "clinical_warnings": stored_text("clinical_warnings"),
        "citizenships": shown_citizenships(
            current
                .try_get::<Option<Vec<String>>, _>("citizenships")
                .ok()
                .flatten()
                .unwrap_or_default(),
            stored_text("nationality").as_deref(),
        ),
    });
    let stored_legal_status: Value = current
        .try_get::<Option<Value>, _>("legal_status")
        .ok()
        .flatten()
        .unwrap_or(Value::Null);

    let contacts_patch = body.contacts;
    let contacts_patch_supplied = contacts_patch.is_some();
    if let Some(contacts) = contacts_patch.as_ref() {
        for contact in contacts {
            if let Err(message) = validate_patient_contact_payload(contact) {
                return err(StatusCode::UNPROCESSABLE_ENTITY, message);
            }
        }
    }
    let emergency_contact_supplied = body.emergency_contact_name.is_some()
        || body.emergency_contact_phone.is_some()
        || body.emergency_contact_relation.is_some();

    let first = match body.first_name.as_deref() {
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                return err(StatusCode::UNPROCESSABLE_ENTITY, "first name required");
            }
            trimmed.to_string()
        }
        None => current.try_get("first_name").unwrap_or_default(),
    };
    let last = match body.last_name.as_deref() {
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                return err(StatusCode::UNPROCESSABLE_ENTITY, "last name required");
            }
            trimmed.to_string()
        }
        None => current.try_get("last_name").unwrap_or_default(),
    };
    let birth_date_supplied = body.birth_date.is_some();
    let birth_date: chrono::NaiveDate = match body.birth_date.as_deref() {
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                return err(StatusCode::UNPROCESSABLE_ENTITY, "Birth date required");
            }
            match chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
                Ok(value) if value > crate::app_time::today() => {
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "birth_date cannot be in the future",
                    );
                }
                Ok(value) if value < earliest_birth_date() => {
                    return err(StatusCode::UNPROCESSABLE_ENTITY, BIRTH_DATE_TOO_EARLY);
                }
                Ok(value) => value,
                Err(_) => {
                    return err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "Invalid birth_date format (YYYY-MM-DD)",
                    );
                }
            }
        }
        None => current.try_get("birth_date").unwrap_or_default(),
    };
    let gender_supplied = body.gender.is_some();
    let gender = match body.gender.as_deref() {
        Some(value) => match value.trim() {
            "male" => "male".to_string(),
            "female" => "female".to_string(),
            "diverse" => "diverse".to_string(),
            _ => {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Gender must be male, female, or diverse",
                );
            }
        },
        None => current.try_get("gender").unwrap_or_default(),
    };
    let nationality_supplied = body.nationality.is_some();
    let residence_country_supplied = body.residence_country.is_some();
    let address_country_supplied = body.address_country.is_some();
    let title = match normalize_patient_text_patch(
        body.title,
        current.try_get("title").unwrap_or_default(),
        "title",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let phone_primary_supplied = body.phone_primary.is_some();
    let phone_secondary_supplied = body.phone_secondary.is_some();
    let email_supplied = body.email.is_some();
    let mut phone_primary = match normalize_patient_text_patch(
        body.phone_primary,
        current.try_get("phone_primary").unwrap_or_default(),
        "phone_primary",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut phone_secondary = match normalize_patient_text_patch(
        body.phone_secondary,
        current.try_get("phone_secondary").unwrap_or_default(),
        "phone_secondary",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let mut email = match normalize_patient_text_patch(
        body.email,
        current.try_get("email").unwrap_or_default(),
        "email",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    // A contact list replaces the legacy fields and was validated above; a
    // legacy field sent on its own is checked like a contact. Values that are
    // not sent keep what is stored.
    if !contacts_patch_supplied {
        let legacy_checks = [
            phone_primary_supplied
                .then(|| validate_optional_patient_phone(phone_primary.as_deref())),
            phone_secondary_supplied
                .then(|| validate_optional_patient_phone(phone_secondary.as_deref())),
            email_supplied.then(|| validate_optional_patient_email(email.as_deref())),
        ];
        if let Some(Err(message)) = legacy_checks.into_iter().flatten().find(Result::is_err) {
            return err(StatusCode::UNPROCESSABLE_ENTITY, message);
        }
    }
    let normalized_contacts = contacts_patch.map(|contacts| {
        let contacts = normalize_patient_contacts(
            Some(contacts),
            phone_primary.as_deref(),
            phone_secondary.as_deref(),
            email.as_deref(),
        );
        let (derived_phone_primary, derived_phone_secondary, derived_email) =
            patient_contact_legacy_values(&contacts);
        phone_primary = derived_phone_primary;
        phone_secondary = derived_phone_secondary;
        email = derived_email;
        contacts
    });
    let current_nationality: Option<String> = current.try_get("nationality").unwrap_or_default();
    let nationality = match normalize_patient_text_patch(
        body.nationality,
        current_nationality.clone(),
        "nationality",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    if nationality_supplied
        && let Err(message) = validate_optional_patient_select_update(
            nationality.as_deref(),
            current_nationality.as_deref(),
            &ALLOWED_PATIENT_NATIONALITIES,
            "nationality",
        )
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, message);
    }
    let current_residence_country: Option<String> =
        current.try_get("residence_country").unwrap_or_default();
    let residence_country = match normalize_patient_text_patch(
        body.residence_country,
        current_residence_country.clone(),
        "residence_country",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    if residence_country_supplied
        && let Err(message) = validate_optional_patient_select_update(
            residence_country.as_deref(),
            current_residence_country.as_deref(),
            &ALLOWED_PATIENT_COUNTRIES,
            "residence_country",
        )
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, message);
    }
    let address_supplement = match normalize_patient_text_patch(
        body.address_supplement,
        current.try_get("address_supplement").unwrap_or_default(),
        "address_supplement",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let address_street = match normalize_patient_text_patch(
        body.address_street,
        current.try_get("address_street").unwrap_or_default(),
        "address_street",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let address_city = match normalize_patient_text_patch(
        body.address_city,
        current.try_get("address_city").unwrap_or_default(),
        "address_city",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let address_zip = match normalize_patient_text_patch(
        body.address_zip,
        current.try_get("address_zip").unwrap_or_default(),
        "address_zip",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let current_address_country: Option<String> =
        current.try_get("address_country").unwrap_or_default();
    let address_country = match normalize_patient_text_patch(
        body.address_country,
        current_address_country.clone(),
        "address_country",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    if address_country_supplied
        && let Err(message) = validate_optional_patient_select_update(
            address_country.as_deref(),
            current_address_country.as_deref(),
            &ALLOWED_PATIENT_COUNTRIES,
            "address_country",
        )
    {
        return err(StatusCode::UNPROCESSABLE_ENTITY, message);
    }
    let insurance_provider = match normalize_patient_text_patch(
        body.insurance_provider,
        current.try_get("insurance_provider").unwrap_or_default(),
        "insurance_provider",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let insurance_number = match normalize_patient_text_patch(
        body.insurance_number,
        current.try_get("insurance_number").unwrap_or_default(),
        "insurance_number",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let insurance_type = match normalize_patient_insurance_type_patch(
        body.insurance_type,
        current.try_get("insurance_type").unwrap_or_default(),
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let emergency_contact_name = match normalize_patient_text_patch(
        body.emergency_contact_name,
        current
            .try_get("emergency_contact_name")
            .unwrap_or_default(),
        "emergency_contact_name",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let emergency_contact_phone = match normalize_patient_text_patch(
        body.emergency_contact_phone,
        current
            .try_get("emergency_contact_phone")
            .unwrap_or_default(),
        "emergency_contact_phone",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let emergency_contact_relation = match normalize_patient_text_patch(
        body.emergency_contact_relation,
        current
            .try_get("emergency_contact_relation")
            .unwrap_or_default(),
        "emergency_contact_relation",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    if (birth_date_supplied || emergency_contact_supplied || contacts_patch_supplied)
        && is_minor_birth_date(birth_date, crate::app_time::today())
        && !has_guardian_or_parent_contact(
            emergency_contact_relation.as_deref(),
            emergency_contact_name.as_deref(),
            emergency_contact_phone.as_deref(),
        )
    {
        let has_existing_guardian_relation = match sqlx::query_scalar::<_, bool>(
            r#"SELECT EXISTS (
                   SELECT 1
                   FROM patient_relations
                   WHERE patient_id = $1
                     AND relation_type IN ('guardian', 'parent', 'mother', 'father')
                     AND btrim(related_name) <> ''
               )"#,
        )
        .bind(patient_uuid)
        .fetch_one(&state.db)
        .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(
                    error = %e,
                    patient_id = %patient_uuid,
                    "Failed to validate minor guardian relation"
                );
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate minor guardian relation",
                );
            }
        };

        if !has_existing_guardian_relation {
            return super::contracts::coded_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "minor_requires_guardian",
                MINOR_GUARDIAN_REQUIRED,
            );
        }
    }
    let notes = match normalize_patient_text_patch(
        body.notes,
        current.try_get("notes").unwrap_or_default(),
        "notes",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let current_languages: Vec<String> = current.try_get("languages").unwrap_or_default();
    let languages = if let Some(languages) = body.languages {
        match normalize_patient_language_values_for_update(languages, &current_languages) {
            Ok(values) => values,
            Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
        }
    } else {
        current_languages
    };
    let functional_labels_supplied = body.functional_labels.is_some();
    let functional_labels = match normalize_functional_labels(body.functional_labels) {
        Ok(Some(labels)) => labels,
        Ok(None) => current.try_get("functional_labels").unwrap_or_default(),
        Err(response) => return response,
    };
    let passport_number = match normalize_patient_text_patch(
        body.passport_number,
        current.try_get("passport_number").unwrap_or_default(),
        "passport_number",
    ) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let passport_expiry: Option<chrono::NaiveDate> = match body.passport_expiry.as_deref() {
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                None
            } else {
                match chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
                    Ok(parsed) => Some(parsed),
                    Err(_) => {
                        return err(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            "Invalid passport_expiry format (YYYY-MM-DD)",
                        );
                    }
                }
            }
        }
        None => current.try_get("passport_expiry").unwrap_or_default(),
    };
    let id_document_type = match normalize_patient_text_patch(
        body.id_document_type,
        current.try_get("id_document_type").unwrap_or_default(),
        "id_document_type",
    ) {
        Ok(Some(value)) => {
            let normalized = value.to_ascii_lowercase();
            if !matches!(
                normalized.as_str(),
                "passport" | "id_card" | "residence_permit"
            ) {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "id_document_type must be passport, id_card, or residence_permit",
                );
            }
            Some(normalized)
        }
        Ok(None) => None,
        Err(response) => return response,
    };
    let id_issuing_authority = match normalize_patient_text_patch(
        body.id_issuing_authority,
        current.try_get("id_issuing_authority").unwrap_or_default(),
        "id_issuing_authority",
    ) {
        Ok(Some(value)) => {
            if value.chars().count() > 200 {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "id_issuing_authority is too long",
                );
            }
            Some(value)
        }
        Ok(None) => None,
        Err(response) => return response,
    };
    let id_issuing_country_supplied = body.id_issuing_country.is_some();
    let id_issuing_country = match normalize_patient_text_patch(
        body.id_issuing_country,
        current.try_get("id_issuing_country").unwrap_or_default(),
        "id_issuing_country",
    ) {
        Ok(Some(value)) if id_issuing_country_supplied => {
            match crate::services::identity_document::issuing_country(&value, "id_issuing_country")
            {
                Ok(normalized) => normalized,
                Err(field_error) => {
                    return super::contracts::coded_err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        field_error.code,
                        field_error.message,
                    );
                }
            }
        }
        Ok(value) => value,
        Err(response) => return response,
    };
    let id_issued_on: Option<chrono::NaiveDate> = match body.id_issued_on.as_deref() {
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                None
            } else {
                match chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
                    Ok(parsed) => Some(parsed),
                    Err(_) => {
                        return err(
                            StatusCode::UNPROCESSABLE_ENTITY,
                            "Invalid id_issued_on format (YYYY-MM-DD)",
                        );
                    }
                }
            }
        }
        None => current.try_get("id_issued_on").unwrap_or_default(),
    };
    // The three dates are checked together whenever one of them changes: a new
    // expiry or birth date has to fit the stored date of issue too. Stored
    // dates nobody touched are not judged again, so an older record stays
    // editable.
    let identity_dates_changed = id_issued_on
        != current
            .try_get::<Option<chrono::NaiveDate>, _>("id_issued_on")
            .unwrap_or_default()
        || passport_expiry
            != current
                .try_get::<Option<chrono::NaiveDate>, _>("passport_expiry")
                .unwrap_or_default()
        || Some(birth_date)
            != current
                .try_get::<Option<chrono::NaiveDate>, _>("birth_date")
                .unwrap_or_default();
    if identity_dates_changed
        && let Err(field_error) = crate::services::identity_document::check_dates(
            id_issued_on,
            passport_expiry,
            Some(birth_date),
            crate::app_time::today(),
        )
    {
        // The rule's code, so the profile says it in the user's language (QA T6-09).
        return super::contracts::coded_err(
            StatusCode::UNPROCESSABLE_ENTITY,
            field_error.code,
            field_error.message,
        );
    }
    // DSGVO consent and the confidentiality release follow signed documents
    // only (owner decision 2026-10-12): a changed value is refused for every
    // role, and the stored one is kept.
    let mut legal_status = match body.legal_status {
        Some(value) => {
            let refused = manual_document_bound_changes(&stored_legal_status, &value);
            match normalize_legal_status(value) {
                Ok(_) if !refused.is_empty() => {
                    return legal_status_requires_signed_document(&refused);
                }
                Ok(value) => Some(SqlxJson(without_document_bound_items(value))),
                Err(response) => return response,
            }
        }
        None => None,
    };
    // Once the patient has a framework contract, the contracts give the
    // contract status: the value the form resends is replaced (QA T6-23).
    if let Some(next) = legal_status.as_mut() {
        match crate::routes::contracts::effective_patient_contract_status(&state.db, patient_uuid)
            .await
        {
            Ok(Some(status)) => {
                if let Some(fields) = next.0.as_object_mut() {
                    fields.insert("contract_status".to_string(), json!(status));
                }
            }
            Ok(None) => {}
            Err(e) => {
                tracing::error!(error = %e, "Failed to load patient contract status");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update patient",
                );
            }
        }
    }
    // "Compliance completed" rests on DSGVO consent and the confidentiality
    // release: while one of them is revoked and not signed again it cannot be
    // ticked (QA 2026-10-12 B2-13). Re-sending it unticked is accepted.
    if let Some(next) = legal_status.as_ref()
        && next.0.get("compliance_completed").and_then(Value::as_bool) == Some(true)
        && stored_legal_status
            .get("compliance_completed")
            .and_then(Value::as_bool)
            != Some(true)
    {
        let revoked: Vec<&str> = active_consent_revocations(&stored_legal_status)
            .into_iter()
            .map(|(item, _)| item.key)
            .collect();
        if !revoked.is_empty() {
            return compliance_requires_active_consents(&revoked);
        }
    }
    let clinical_warnings_supplied = body.clinical_warnings.is_some();
    let clinical_warnings = match body.clinical_warnings {
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.len() > 4000 {
                return err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "clinical_warnings too long",
                );
            }
            Some((!trimmed.is_empty()).then(|| trimmed.to_string()))
        }
        None => None,
    };
    // The profile editor sends the whole legal status with every save: only a
    // value that really differs counts as a legal-status change (QA B-26, a
    // phone change showed as "legal status changed" in the timeline).
    let legal_status_changed_keys = legal_status
        .as_ref()
        .map(|next| legal_status_changed_keys(&stored_legal_status, &next.0))
        .unwrap_or_default();
    let legal_status_updated = !legal_status_changed_keys.is_empty();
    let clinical_warnings_updated = clinical_warnings_supplied;
    let functional_labels_updated = functional_labels_supplied;
    let birth_date_updated = birth_date_supplied;
    let gender_updated = gender_supplied;
    let contract_status = legal_status
        .as_ref()
        .and_then(|value| value.0.get("contract_status"))
        .cloned()
        .unwrap_or(Value::Null);
    let compliance_completed = legal_status
        .as_ref()
        .and_then(|value| value.0.get("compliance_completed").and_then(Value::as_bool))
        .unwrap_or(false);
    let citizenships = match body
        .citizenships
        .as_deref()
        .map(crate::services::citizenships::normalize_citizenships)
        .transpose()
    {
        Ok(value) => value,
        Err(message) => return err(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let mut profile_after = json!({
        "title": &title,
        "first_name": &first,
        "last_name": &last,
        "birth_date": birth_date.to_string(),
        "gender": &gender,
        "phone_primary": &phone_primary,
        "phone_secondary": &phone_secondary,
        "email": &email,
        "nationality": &nationality,
        "residence_country": &residence_country,
        "languages": &languages,
        "functional_labels": &functional_labels,
        "address_supplement": &address_supplement,
        "address_street": &address_street,
        "address_city": &address_city,
        "address_zip": &address_zip,
        "address_country": &address_country,
        "insurance_provider": &insurance_provider,
        "insurance_number": &insurance_number,
        "insurance_type": &insurance_type,
        "emergency_contact_name": &emergency_contact_name,
        "emergency_contact_phone": &emergency_contact_phone,
        "emergency_contact_relation": &emergency_contact_relation,
        "passport_number": &passport_number,
        "passport_expiry": passport_expiry.map(|date| date.to_string()),
        "id_document_type": &id_document_type,
        "id_issuing_authority": &id_issuing_authority,
        "id_issuing_country": &id_issuing_country,
        "id_issued_on": id_issued_on.map(|date| date.to_string()),
        "notes": &notes,
    });
    if let Some(warnings) = clinical_warnings.as_ref() {
        profile_after["clinical_warnings"] = json!(warnings);
    }
    if let Some(codes) = citizenships.as_ref() {
        profile_after["citizenships"] = json!(codes);
    }
    // Field names only: the audit log is append-only and outlives an erasure
    // under Art. 17 DSGVO, so it keeps no copy of the patient's data.
    let mut changed_fields = changed_profile_fields(&profile_before, &profile_after);
    if let Some(contacts) = normalized_contacts.as_ref() {
        match sqlx::query_as::<_, ProfileContact>(
            "SELECT contact_kind, contact_type, value, is_primary, notes
             FROM patient_contacts WHERE patient_id = $1",
        )
        .bind(patient_uuid)
        .fetch_all(&state.db)
        .await
        {
            Ok(stored) => {
                // A record without contact rows shows its phone and e-mail
                // fields as contacts, and the editor sends them back so.
                let stored: Vec<ProfileContact> = if stored.is_empty() {
                    let legacy = |key: &str| {
                        profile_before
                            .get(key)
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    };
                    normalize_patient_contacts(
                        None,
                        legacy("phone_primary").as_deref(),
                        legacy("phone_secondary").as_deref(),
                        legacy("email").as_deref(),
                    )
                    .into_iter()
                    .map(|contact| {
                        (
                            contact.contact_kind,
                            contact.contact_type,
                            contact.value,
                            contact.is_primary,
                            contact.notes,
                        )
                    })
                    .collect()
                } else {
                    stored
                };
                let next = contacts
                    .iter()
                    .map(|contact| {
                        (
                            contact.contact_kind.clone(),
                            contact.contact_type.clone(),
                            contact.value.clone(),
                            contact.is_primary,
                            contact.notes.clone(),
                        )
                    })
                    .collect::<Vec<_>>();
                if contact_list_changed_beyond_legacy_fields(
                    &stored,
                    &next,
                    &profile_before,
                    &profile_after,
                ) {
                    changed_fields.push("contacts".to_string());
                    changed_fields.sort();
                }
            }
            Err(e) => {
                tracing::warn!(error = %e, patient_id = %patient_uuid, "Failed to compare patient contacts for the audit");
            }
        }
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to begin patient update transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update patient",
            );
        }
    };

    let inherited_identity_may_change = changed_fields.iter().any(|field| {
        matches!(
            field.as_str(),
            "first_name"
                | "last_name"
                | "birth_date"
                | "email"
                | "phone_primary"
                | "nationality"
                | "citizenships"
                | "residence_country"
                | "address_country"
                | "address_supplement"
                | "address_street"
                | "address_city"
                | "address_zip"
                | "passport_number"
                | "passport_expiry"
                | "id_document_type"
                | "id_issuing_authority"
                | "id_issuing_country"
                | "id_issued_on"
        )
    }) || legal_status_changed_keys
        .iter()
        .any(|key| key == "anonymized_at");
    let representative_before = if inherited_identity_may_change {
        match lock_linked_representative_identities(&mut tx, patient_uuid).await {
            Ok(snapshots) => snapshots,
            Err(error) => {
                tracing::error!(%error, %patient_uuid, "load linked contracting identities before profile update");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update patient",
                );
            }
        }
    } else {
        Vec::new()
    };
    let result = sqlx::query(
        r#"UPDATE patients SET
            title = $2,
            first_name = $3, last_name = $4,
            birth_date = $5,
            gender = $6,
            phone_primary = $7,
            phone_secondary = $8,
            email = $9,
            nationality = $10,
            residence_country = $11,
            languages = $12,
            functional_labels = $13,
            address_supplement = $34,
            address_street = $14,
            address_city = $15,
            address_zip = $16,
            address_country = $17,
            insurance_provider = $18,
            insurance_number = $19,
            insurance_type = $20,
            emergency_contact_name = $21,
            emergency_contact_phone = $22,
            emergency_contact_relation = $23,
            legal_status = CASE WHEN $24::jsonb IS NULL THEN legal_status
                                -- Ticking "compliance completed" again drops the
                                -- note of the revocation that switched it off.
                                WHEN ($24::jsonb->'compliance_completed') = 'true'::jsonb
                                THEN (COALESCE(legal_status, '{}'::jsonb)
                                      - ARRAY['compliance_reopened_at',
                                              'compliance_reopened_reason',
                                              'compliance_reopened_items']::text[])
                                     || $24::jsonb
                                ELSE COALESCE(legal_status, '{}'::jsonb) || $24::jsonb END,
            notes = $25,
            clinical_warnings = CASE WHEN $26 THEN $27 ELSE clinical_warnings END,
            passport_number = $28,
            passport_expiry = $29,
            id_document_type = $30,
            id_issuing_authority = $31,
            id_issuing_country = $32,
            id_issued_on = $33,
            updated_at = now()
        WHERE id = $1"#,
    )
    .bind(patient_uuid)
    .bind(title)
    .bind(&first)
    .bind(&last)
    .bind(birth_date)
    .bind(gender)
    .bind(phone_primary)
    .bind(phone_secondary)
    .bind(email)
    .bind(nationality)
    .bind(residence_country)
    .bind(languages)
    .bind(functional_labels)
    .bind(address_street)
    .bind(address_city)
    .bind(address_zip)
    .bind(address_country)
    .bind(insurance_provider)
    .bind(insurance_number)
    .bind(insurance_type)
    .bind(emergency_contact_name)
    .bind(emergency_contact_phone)
    .bind(emergency_contact_relation)
    .bind(legal_status)
    .bind(notes)
    .bind(clinical_warnings_supplied)
    .bind(clinical_warnings.flatten())
    .bind(passport_number)
    .bind(passport_expiry)
    .bind(id_document_type)
    .bind(id_issuing_authority)
    .bind(id_issuing_country)
    .bind(id_issued_on)
    .bind(address_supplement)
    .execute(&mut *tx)
    .await;

    let audit_context = serde_json::json!({
        "changed_fields": changed_fields,
        "legal_status_changed_keys": legal_status_changed_keys,
        "legal_status_updated": legal_status_updated,
        "clinical_warnings_updated": clinical_warnings_updated,
        "functional_labels_updated": functional_labels_updated,
        "birth_date_updated": birth_date_updated,
        "gender_updated": gender_updated,
        "contract_status": contract_status,
        "compliance_completed": compliance_completed,
        "citizenships": citizenships,
    });

    match result {
        Ok(_) => {
            if let Some(contacts) = normalized_contacts.as_ref()
                && let Err(response) =
                    replace_patient_contacts_tx(&mut tx, patient_uuid, contacts).await
            {
                return response;
            }
            // Several citizenships (ISO codes); `nationality` keeps the first
            // one for readers that expect a single country.
            if let Some(codes) = citizenships.as_ref()
                && let Err(e) = sqlx::query(
                    "UPDATE patients
                     SET citizenships = $2, nationality = COALESCE($2[1], nationality),
                         updated_at = now()
                     WHERE id = $1",
                )
                .bind(patient_uuid)
                .bind(codes)
                .execute(&mut *tx)
                .await
            {
                tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to update patient citizenships");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update patient",
                );
            }
            if birth_date_supplied
                && let Err(e) = sqlx::query(
                    "UPDATE leads
                     SET date_of_birth = $2, updated_at = now()
                     WHERE converted_patient_id = $1
                       AND date_of_birth IS DISTINCT FROM $2",
                )
                .bind(patient_uuid)
                .bind(birth_date)
                .execute(&mut *tx)
                .await
            {
                tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to sync converted lead date_of_birth");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update patient",
                );
            }
            let mut representative_invites = Vec::new();
            for (lead_id, before) in representative_before {
                let result = async {
                    let after =
                        linked_representative_identity(&mut tx, lead_id, patient_uuid).await?;
                    if before != after {
                        crate::risk::store::reassess(
                            &mut tx,
                            lead_id,
                            crate::risk::store::Cause::Staff,
                            Some(auth.user_id),
                        )
                        .await?;
                        representative_invites.extend(
                            crate::document_signatures::invalidate_representative_identity(
                                &mut tx,
                                lead_id,
                                auth.user_id,
                            )
                            .await?
                            .1,
                        );
                    }
                    Ok::<_, sqlx::Error>(())
                }
                .await;
                if let Err(error) = result {
                    tracing::error!(%error, %patient_uuid, %lead_id, "invalidate changed linked contracting identity");
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to update patient",
                    );
                }
            }
            if let Err(e) = tx.commit().await {
                tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to commit patient update transaction");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update patient",
                );
            }
            // If `birth_date` was updated such that the patient is now 18+,
            // immediately revoke guardian access synchronously instead of
            // waiting for the hourly coming-of-age scheduler (CAB-07).
            let today = crate::app_time::today();
            if birth_date_supplied
                && !is_minor_birth_date(birth_date, today)
                && let Err(error) = crate::services::coming_of_age::process_patient_and_notify(
                    &state,
                    patient_uuid,
                    today,
                )
                .await
            {
                tracing::warn!(%error, patient_id = %patient_uuid, "coming-of-age revocation after birth_date update failed");
            }
            crate::document_signatures::withdraw_invalidated_consents(
                &state,
                &representative_invites,
            )
            .await;
            state.audit_sender.try_send(audit::domain_event(
                "update_patient",
                Some(auth.user_id),
                "patient",
                Some(patient_uuid),
                audit_context,
            ));
            crate::realtime::publish_patient_event(
                &state,
                Some(auth.user_id),
                "patient.updated",
                patient_uuid,
                serde_json::json!({}),
            )
            .await;
            Json(serde_json::json!({"ok": true})).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to update patient");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update patient",
            )
        }
    }
}

async fn list_patient_lab_results(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> impl IntoResponse {
    require_clinical_record_access(&auth)?;
    if !has_patient_access(&state, &auth, patient_uuid).await? {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }
    // Laboratory values and vital signs follow the reader's `vitals` field
    // policy, as the laboratory PDF does (security review F-099/F-218).
    if !load_clinical_field_visibility(&state, &auth).await?.vitals {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }

    let rows = sqlx::query(
        r#"SELECT lr.id, lr.measured_at, lr.measured_at_precision,
                  lr.panel, lr.laboratory_name, lr.analyte_name, lr.result_text,
                  lr.numeric_result, lr.comparator, lr.unit, lr.reference_text,
                  lr.reference_low, lr.reference_high, lr.interpretation_note,
                  lr.abnormal_flag, lr.source_country,
                  lr.source_document_id, lr.source_import_id, lr.source_candidate_id,
                  lr.source_page, lr.recorded_by, lr.created_at,
                  lr.corrected_at, lr.corrected_by, lr.correction_note,
                  u.name AS recorded_by_name, cu.name AS corrected_by_name,
                  COALESCE(d.original_filename, d.auto_name) AS source_document_name
           FROM patient_lab_results lr
           LEFT JOIN users u ON u.id = lr.recorded_by
           LEFT JOIN users cu ON cu.id = lr.corrected_by
           LEFT JOIN documents d ON d.id = lr.source_document_id
           WHERE lr.patient_id = $1 AND lr.deleted_at IS NULL
           ORDER BY lr.measured_at DESC, lr.panel NULLS LAST, lr.created_at, lr.analyte_name"#,
    )
    .bind(patient_uuid)
    .fetch_all(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, patient_id = %patient_uuid, "Failed to load patient lab results");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient lab results",
        )
    })?;

    let items = rows.iter().map(patient_lab_result_json).collect::<Vec<_>>();
    let count = items.len();
    Ok(Json(json!({ "items": items, "count": count })))
}

fn patient_lab_result_json(row: &PgRow) -> Value {
    json!({
        "id": row.get::<Uuid, _>("id"),
        "measured_at": row.get::<chrono::DateTime<chrono::Utc>, _>("measured_at").to_rfc3339(),
        "measured_at_precision": row.get::<String, _>("measured_at_precision"),
        "panel": row.get::<Option<String>, _>("panel"),
        "laboratory_name": row.get::<Option<String>, _>("laboratory_name"),
        "analyte_name": row.get::<String, _>("analyte_name"),
        "result_text": row.get::<String, _>("result_text"),
        "numeric_result": row.get::<Option<f64>, _>("numeric_result"),
        "comparator": row.get::<Option<String>, _>("comparator"),
        "unit": row.get::<Option<String>, _>("unit"),
        "reference_text": row.get::<Option<String>, _>("reference_text"),
        "reference_low": row.get::<Option<f64>, _>("reference_low"),
        "reference_high": row.get::<Option<f64>, _>("reference_high"),
        "interpretation_note": row.get::<Option<String>, _>("interpretation_note"),
        "abnormal_flag": row.get::<String, _>("abnormal_flag"),
        "source_country": row.get::<Option<String>, _>("source_country"),
        "source_document_id": row.get::<Option<Uuid>, _>("source_document_id"),
        "source_document_name": row.get::<Option<String>, _>("source_document_name"),
        "source_import_id": row.get::<Option<Uuid>, _>("source_import_id"),
        "source_candidate_id": row.get::<Option<String>, _>("source_candidate_id"),
        "source_page": row.get::<Option<i32>, _>("source_page"),
        "recorded_by": row.get::<Option<Uuid>, _>("recorded_by"),
        "recorded_by_name": row.get::<Option<String>, _>("recorded_by_name"),
        "corrected_at": row
            .get::<Option<chrono::DateTime<chrono::Utc>>, _>("corrected_at")
            .map(|value| value.to_rfc3339()),
        "corrected_by": row.get::<Option<Uuid>, _>("corrected_by"),
        "corrected_by_name": row.get::<Option<String>, _>("corrected_by_name"),
        "correction_note": row.get::<Option<String>, _>("correction_note"),
        "created_at": row.get::<chrono::DateTime<chrono::Utc>, _>("created_at").to_rfc3339(),
    })
}

async fn update_patient_lab_result(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Extension(audit_context): Extension<audit::AuditContext>,
    Path((patient_uuid, lab_result_id)): Path<(Uuid, Uuid)>,
    Json(raw_body): Json<Value>,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return response;
    }
    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let (lab, correction_note) = match normalize_patient_lab_result_correction_payload(&raw_body) {
        Ok(normalized) => normalized,
        Err(response) => return response,
    };

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_uuid, lab_result_id = %lab_result_id, "Failed to begin lab correction transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update lab result",
            );
        }
    };
    let previous = match sqlx::query(
        r#"SELECT measured_at, measured_at_precision, panel, laboratory_name, analyte_name, result_text,
                  numeric_result, comparator, unit, reference_text, reference_low,
                  reference_high, interpretation_note, abnormal_flag, source_country, source_document_id,
                  source_import_id, source_candidate_id, source_page,
                  corrected_at, corrected_by, correction_note
           FROM patient_lab_results
           WHERE id = $1 AND patient_id = $2 AND deleted_at IS NULL
           FOR UPDATE"#,
    )
    .bind(lab_result_id)
    .bind(patient_uuid)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Lab result not found"),
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_uuid, lab_result_id = %lab_result_id, "Failed to lock lab result for correction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update lab result",
            );
        }
    };

    let old_value = json!({
        "measured_at": previous.get::<chrono::DateTime<chrono::Utc>, _>("measured_at").to_rfc3339(),
        "measured_at_precision": previous.get::<String, _>("measured_at_precision"),
        "panel": previous.get::<Option<String>, _>("panel"),
        "laboratory_name": previous.get::<Option<String>, _>("laboratory_name"),
        "analyte_name": previous.get::<String, _>("analyte_name"),
        "result_text": previous.get::<String, _>("result_text"),
        "numeric_result": previous.get::<Option<f64>, _>("numeric_result"),
        "comparator": previous.get::<Option<String>, _>("comparator"),
        "unit": previous.get::<Option<String>, _>("unit"),
        "reference_text": previous.get::<Option<String>, _>("reference_text"),
        "reference_low": previous.get::<Option<f64>, _>("reference_low"),
        "reference_high": previous.get::<Option<f64>, _>("reference_high"),
        "interpretation_note": previous.get::<Option<String>, _>("interpretation_note"),
        "abnormal_flag": previous.get::<String, _>("abnormal_flag"),
        "correction_note": previous.get::<Option<String>, _>("correction_note"),
        "corrected_at": previous
            .get::<Option<chrono::DateTime<chrono::Utc>>, _>("corrected_at")
            .map(|value| value.to_rfc3339()),
        "corrected_by": previous.get::<Option<Uuid>, _>("corrected_by"),
    });
    let provenance = json!({
        "source_country": previous.get::<Option<String>, _>("source_country"),
        "source_document_id": previous.get::<Option<Uuid>, _>("source_document_id"),
        "source_import_id": previous.get::<Option<Uuid>, _>("source_import_id"),
        "source_candidate_id": previous.get::<Option<String>, _>("source_candidate_id"),
        "source_page": previous.get::<Option<i32>, _>("source_page"),
    });
    let source_import_id = previous.get::<Option<Uuid>, _>("source_import_id");
    if let Some(source_import_id) = source_import_id {
        let import_status = match sqlx::query_scalar::<_, String>(
            r#"SELECT status
               FROM clinical_document_imports
               WHERE id = $1 AND patient_id = $2
               FOR SHARE"#,
        )
        .bind(source_import_id)
        .bind(patient_uuid)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(status) => status,
            Err(error) => {
                tracing::error!(error = %error, patient_id = %patient_uuid, lab_result_id = %lab_result_id, import_id = %source_import_id, "Failed to validate lab correction import state");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to update lab result",
                );
            }
        };
        if !matches!(import_status.as_deref(), Some("applied" | "abandoned")) {
            return err(
                StatusCode::CONFLICT,
                "Imported lab result can only be corrected after the clinical import is applied",
            );
        }
    }
    if source_import_id.is_some()
        && lab.measured_at_precision == "datetime"
        && raw_body
            .get("measured_at")
            .and_then(Value::as_str)
            .is_none_or(|value| chrono::DateTime::parse_from_rfc3339(value.trim()).is_err())
    {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Imported lab measured_at must be a date or include an explicit timezone offset",
        );
    }

    if let Err(error) = sqlx::query(
        r#"UPDATE patient_lab_results
           SET measured_at = $3,
               measured_at_precision = $4,
               panel = $5,
               laboratory_name = $6,
               analyte_name = $7,
               result_text = $8,
               numeric_result = $9,
               comparator = $10,
               unit = $11,
               reference_text = $12,
               reference_low = $13,
               reference_high = $14,
               interpretation_note = $15,
               abnormal_flag = $16,
               corrected_at = now(),
               corrected_by = $17,
               correction_note = $18,
               updated_at = now()
           WHERE id = $1 AND patient_id = $2"#,
    )
    .bind(lab_result_id)
    .bind(patient_uuid)
    .bind(lab.measured_at)
    .bind(lab.measured_at_precision)
    .bind(&lab.panel)
    .bind(&lab.laboratory_name)
    .bind(&lab.analyte_name)
    .bind(&lab.result_text)
    .bind(lab.numeric_result)
    .bind(&lab.comparator)
    .bind(&lab.unit)
    .bind(&lab.reference_text)
    .bind(lab.reference_low)
    .bind(lab.reference_high)
    .bind(&lab.interpretation_note)
    .bind(&lab.abnormal_flag)
    .bind(auth.user_id)
    .bind(&correction_note)
    .execute(&mut *tx)
    .await
    {
        tracing::error!(error = %error, patient_id = %patient_uuid, lab_result_id = %lab_result_id, "Failed to update patient lab result");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update lab result",
        );
    }

    let updated = match sqlx::query(
        r#"SELECT lr.id, lr.measured_at, lr.measured_at_precision,
                  lr.panel, lr.laboratory_name, lr.analyte_name, lr.result_text,
                  lr.numeric_result, lr.comparator, lr.unit, lr.reference_text,
                  lr.reference_low, lr.reference_high, lr.interpretation_note,
                  lr.abnormal_flag, lr.source_country,
                  lr.source_document_id, lr.source_import_id, lr.source_candidate_id,
                  lr.source_page, lr.recorded_by, lr.created_at,
                  lr.corrected_at, lr.corrected_by, lr.correction_note,
                  u.name AS recorded_by_name, cu.name AS corrected_by_name,
                  COALESCE(d.original_filename, d.auto_name) AS source_document_name
           FROM patient_lab_results lr
           LEFT JOIN users u ON u.id = lr.recorded_by
           LEFT JOIN users cu ON cu.id = lr.corrected_by
           LEFT JOIN documents d ON d.id = lr.source_document_id
           WHERE lr.id = $1 AND lr.patient_id = $2"#,
    )
    .bind(lab_result_id)
    .bind(patient_uuid)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_uuid, lab_result_id = %lab_result_id, "Failed to reload corrected lab result");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update lab result",
            );
        }
    };
    let item = patient_lab_result_json(&updated);
    let new_value = json!({
        "measured_at": item["measured_at"],
        "measured_at_precision": item["measured_at_precision"],
        "panel": item["panel"],
        "laboratory_name": item["laboratory_name"],
        "analyte_name": item["analyte_name"],
        "result_text": item["result_text"],
        "numeric_result": item["numeric_result"],
        "comparator": item["comparator"],
        "unit": item["unit"],
        "reference_text": item["reference_text"],
        "reference_low": item["reference_low"],
        "reference_high": item["reference_high"],
        "interpretation_note": item["interpretation_note"],
        "abnormal_flag": item["abnormal_flag"],
        "correction_note": item["correction_note"],
        "corrected_at": item["corrected_at"],
        "corrected_by": item["corrected_by"],
    });
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, patient_id = %patient_uuid, lab_result_id = %lab_result_id, "Failed to commit lab result correction");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to update lab result",
        );
    }

    audit_context.set_entity("patient_lab_result", lab_result_id);
    audit_context.set_action("correct_patient_lab_result");
    audit_context.set_old_value(old_value);
    audit_context.set_new_value(new_value);
    audit_context.set_context(json!({
        "patient_id": patient_uuid,
        "reason": correction_note,
        "provenance": provenance,
    }));

    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.clinical_updated",
        patient_uuid,
        json!({ "section": "lab_results", "action": "correct", "lab_result_id": lab_result_id }),
    )
    .await;

    Json(json!({ "ok": true, "item": item })).into_response()
}

async fn delete_patient_lab_result(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Extension(audit_context): Extension<audit::AuditContext>,
    Path((patient_uuid, lab_result_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<DeletePatientLabResultRequest>,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return response;
    }
    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let deletion_note = body.deletion_note.trim();
    if deletion_note.is_empty() || deletion_note.chars().count() > 500 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "deletion_note is required and must not exceed 500 characters",
        );
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_uuid, lab_result_id = %lab_result_id, "Failed to begin lab deletion transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete lab result",
            );
        }
    };
    let previous = match sqlx::query(
        r#"SELECT measured_at, measured_at_precision, panel, laboratory_name, analyte_name, result_text,
                  numeric_result, comparator, unit, reference_text, reference_low,
                  reference_high, interpretation_note, abnormal_flag, source_country, source_document_id,
                  source_import_id, source_candidate_id, source_page,
                  corrected_at, corrected_by, correction_note
           FROM patient_lab_results
           WHERE id = $1 AND patient_id = $2 AND deleted_at IS NULL
           FOR UPDATE"#,
    )
    .bind(lab_result_id)
    .bind(patient_uuid)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Lab result not found"),
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_uuid, lab_result_id = %lab_result_id, "Failed to lock lab result for deletion");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete lab result",
            );
        }
    };

    let source_import_id = previous.get::<Option<Uuid>, _>("source_import_id");
    if let Some(source_import_id) = source_import_id {
        let import_status = match sqlx::query_scalar::<_, String>(
            r#"SELECT status
               FROM clinical_document_imports
               WHERE id = $1 AND patient_id = $2
               FOR SHARE"#,
        )
        .bind(source_import_id)
        .bind(patient_uuid)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(status) => status,
            Err(error) => {
                tracing::error!(error = %error, patient_id = %patient_uuid, lab_result_id = %lab_result_id, import_id = %source_import_id, "Failed to validate lab deletion import state");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to delete lab result",
                );
            }
        };
        if !matches!(import_status.as_deref(), Some("applied" | "abandoned")) {
            return err(
                StatusCode::CONFLICT,
                "Imported lab result can only be deleted after the clinical import is applied",
            );
        }
    }

    let old_value = json!({
        "measured_at": previous.get::<chrono::DateTime<chrono::Utc>, _>("measured_at").to_rfc3339(),
        "measured_at_precision": previous.get::<String, _>("measured_at_precision"),
        "panel": previous.get::<Option<String>, _>("panel"),
        "laboratory_name": previous.get::<Option<String>, _>("laboratory_name"),
        "analyte_name": previous.get::<String, _>("analyte_name"),
        "result_text": previous.get::<String, _>("result_text"),
        "numeric_result": previous.get::<Option<f64>, _>("numeric_result"),
        "comparator": previous.get::<Option<String>, _>("comparator"),
        "unit": previous.get::<Option<String>, _>("unit"),
        "reference_text": previous.get::<Option<String>, _>("reference_text"),
        "reference_low": previous.get::<Option<f64>, _>("reference_low"),
        "reference_high": previous.get::<Option<f64>, _>("reference_high"),
        "interpretation_note": previous.get::<Option<String>, _>("interpretation_note"),
        "abnormal_flag": previous.get::<String, _>("abnormal_flag"),
        "corrected_at": previous
            .get::<Option<chrono::DateTime<chrono::Utc>>, _>("corrected_at")
            .map(|value| value.to_rfc3339()),
        "corrected_by": previous.get::<Option<Uuid>, _>("corrected_by"),
        "correction_note": previous.get::<Option<String>, _>("correction_note"),
    });
    let provenance = json!({
        "source_country": previous.get::<Option<String>, _>("source_country"),
        "source_document_id": previous.get::<Option<Uuid>, _>("source_document_id"),
        "source_import_id": source_import_id,
        "source_candidate_id": previous.get::<Option<String>, _>("source_candidate_id"),
        "source_page": previous.get::<Option<i32>, _>("source_page"),
    });
    let deleted_at = match sqlx::query_scalar::<_, chrono::DateTime<chrono::Utc>>(
        r#"UPDATE patient_lab_results
           SET deleted_at = now(), deleted_by = $3, deletion_note = $4, updated_at = now()
           WHERE id = $1 AND patient_id = $2 AND deleted_at IS NULL
           RETURNING deleted_at"#,
    )
    .bind(lab_result_id)
    .bind(patient_uuid)
    .bind(auth.user_id)
    .bind(deletion_note)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(deleted_at) => deleted_at,
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_uuid, lab_result_id = %lab_result_id, "Failed to soft-delete lab result");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete lab result",
            );
        }
    };
    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, patient_id = %patient_uuid, lab_result_id = %lab_result_id, "Failed to commit lab deletion");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to delete lab result",
        );
    }

    audit_context.set_entity("patient_lab_result", lab_result_id);
    audit_context.set_action("delete_patient_lab_result");
    audit_context.set_old_value(old_value);
    audit_context.set_new_value(json!({
        "deleted_at": deleted_at.to_rfc3339(),
        "deleted_by": auth.user_id,
        "deletion_note": deletion_note,
    }));
    audit_context.set_context(json!({
        "patient_id": patient_uuid,
        "reason": deletion_note,
        "provenance": provenance,
    }));

    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.clinical_updated",
        patient_uuid,
        json!({ "section": "lab_results", "action": "delete", "lab_result_id": lab_result_id }),
    )
    .await;

    Json(json!({ "ok": true, "id": lab_result_id })).into_response()
}

#[derive(Debug, Deserialize)]
struct MergePatientLabResultsRequest {
    analyte_names: Vec<String>,
    target_name: String,
}

/// Puts the values of several names of one lab test under one name (owner
/// 2026-12-13: «GOT» and «GOT (ASAT)», «PSA» twice). Every value keeps its
/// date, result and source file and gets the chosen name; one transaction,
/// one audit row per renamed value.
async fn merge_patient_lab_results(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Extension(audit_context): Extension<audit::AuditContext>,
    Path(patient_uuid): Path<Uuid>,
    Json(body): Json<MergePatientLabResultsRequest>,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return response;
    }
    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let target_name = body.target_name.trim().to_string();
    if target_name.is_empty() || target_name.len() > 160 {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid target_name");
    }
    let mut names: Vec<String> = body
        .analyte_names
        .iter()
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty() && name.len() <= 160)
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup_by_key(|name| name.to_lowercase());
    if names.len() < 2 || names.len() > 50 {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Choose between 2 and 50 lab tests to merge",
        );
    }
    let target_key = target_name.to_lowercase();
    if !names.iter().any(|name| name.to_lowercase() == target_key) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "target_name must be one of the merged lab tests",
        );
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_uuid, "Failed to begin lab merge transaction");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to merge lab results",
            );
        }
    };
    let rows = match sqlx::query(
        r#"SELECT id, analyte_name, source_import_id, corrected_at, corrected_by, correction_note
           FROM patient_lab_results
           WHERE patient_id = $1
             AND deleted_at IS NULL
             AND lower(btrim(analyte_name)) = ANY(
                 SELECT lower(btrim(name)) FROM unnest($2::text[]) AS name
             )
           ORDER BY measured_at, id
           FOR UPDATE"#,
    )
    .bind(patient_uuid)
    .bind(&names)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_uuid, "Failed to lock lab results for merge");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to merge lab results",
            );
        }
    };
    if rows.is_empty() {
        return err(StatusCode::NOT_FOUND, "Lab results not found");
    }
    let changed: Vec<&PgRow> = rows
        .iter()
        .filter(|row| row.get::<String, _>("analyte_name") != target_name)
        .collect();
    let mut import_ids: Vec<Uuid> = changed
        .iter()
        .filter_map(|row| row.get::<Option<Uuid>, _>("source_import_id"))
        .collect();
    import_ids.sort();
    import_ids.dedup();
    if !import_ids.is_empty() {
        let open_imports = match sqlx::query_scalar::<_, i64>(
            r#"SELECT count(*)
               FROM clinical_document_imports
               WHERE patient_id = $1
                 AND id = ANY($2)
                 AND status NOT IN ('applied', 'abandoned')"#,
        )
        .bind(patient_uuid)
        .bind(&import_ids)
        .fetch_one(&mut *tx)
        .await
        {
            Ok(count) => count,
            Err(error) => {
                tracing::error!(error = %error, patient_id = %patient_uuid, "Failed to validate lab merge import state");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to merge lab results",
                );
            }
        };
        if open_imports > 0 {
            return err(
                StatusCode::CONFLICT,
                "Imported lab result can only be corrected after the clinical import is applied",
            );
        }
    }

    for row in &changed {
        let lab_result_id = row.get::<Uuid, _>("id");
        let previous_name = row.get::<String, _>("analyte_name");
        let note = format!("{} → {}", previous_name.trim(), target_name);
        if let Err(error) = sqlx::query(
            r#"UPDATE patient_lab_results
               SET analyte_name = $3,
                   corrected_at = now(),
                   corrected_by = $4,
                   correction_note = $5,
                   updated_at = now()
               WHERE id = $1 AND patient_id = $2"#,
        )
        .bind(lab_result_id)
        .bind(patient_uuid)
        .bind(&target_name)
        .bind(auth.user_id)
        .bind(&note)
        .execute(&mut *tx)
        .await
        {
            tracing::error!(error = %error, patient_id = %patient_uuid, lab_result_id = %lab_result_id, "Failed to rename lab result for merge");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to merge lab results",
            );
        }
        let mut event = audit::domain_diff_event(
            "merge_patient_lab_result",
            Some(auth.user_id),
            "patient_lab_result",
            Some(lab_result_id),
            json!({
                "analyte_name": previous_name,
                "correction_note": row.get::<Option<String>, _>("correction_note"),
                "corrected_at": row
                    .get::<Option<chrono::DateTime<chrono::Utc>>, _>("corrected_at")
                    .map(|value| value.to_rfc3339()),
                "corrected_by": row.get::<Option<Uuid>, _>("corrected_by"),
            }),
            json!({
                "analyte_name": target_name,
                "correction_note": note,
                "corrected_by": auth.user_id,
            }),
        );
        event.context = json!({ "patient_id": patient_uuid, "merged_names": names });
        if let Err(error) = audit::write_in_transaction(&mut tx, &event).await {
            tracing::error!(error = %error, patient_id = %patient_uuid, lab_result_id = %lab_result_id, "Failed to audit lab merge");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to merge lab results",
            );
        }
    }

    if let Err(error) = tx.commit().await {
        tracing::error!(error = %error, patient_id = %patient_uuid, "Failed to commit lab merge");
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to merge lab results",
        );
    }

    audit_context.set_entity("patient", patient_uuid);
    audit_context.set_action("merge_patient_lab_results");
    audit_context.set_context(json!({
        "patient_id": patient_uuid,
        "merged_names": names,
        "target_name": target_name,
        "renamed": changed.len(),
    }));

    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.clinical_updated",
        patient_uuid,
        json!({ "section": "lab_results", "action": "merge" }),
    )
    .await;

    Json(json!({ "ok": true, "renamed": changed.len(), "target_name": target_name }))
        .into_response()
}

async fn create_patient_lab_result(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Json(raw_body): Json<Value>,
) -> axum::response::Response {
    if let Err(response) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return response;
    }
    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let lab = match normalize_patient_lab_result_payload(&raw_body) {
        Ok(lab) => lab,
        Err(response) => return response,
    };

    let source_document_id = if let Some(import_id) = lab.source_import_id {
        match sqlx::query(
            r#"SELECT document_id, prepared_source_country, reviewed_draft,
                      prepared_candidate_payloads, prepared_identity_gate_version
               FROM clinical_document_imports
               WHERE id = $1 AND patient_id = $2 AND status = 'applying'
                 AND deleted_at IS NULL"#,
        )
        .bind(import_id)
        .bind(patient_uuid)
        .fetch_optional(&state.db)
        .await
        {
            Ok(Some(import)) => {
                if import.get::<i16, _>("prepared_identity_gate_version") < 1 {
                    return err(
                        StatusCode::CONFLICT,
                        "Clinical import identity gate must be completed before lab persistence",
                    );
                }
                let selected = import
                    .get::<Option<Value>, _>("reviewed_draft")
                    .and_then(|draft| draft.get("candidates").and_then(Value::as_array).cloned())
                    .is_some_and(|candidates| {
                        candidates.iter().any(|candidate| {
                            candidate.get("id").and_then(Value::as_str)
                                == lab.source_candidate_id.as_deref()
                                && candidate.get("target").and_then(Value::as_str)
                                    == Some("lab_result")
                                && candidate.get("selected").and_then(Value::as_bool) == Some(true)
                        })
                    });
                if !selected {
                    return err(
                        StatusCode::CONFLICT,
                        "Lab candidate is not selected in the prepared review",
                    );
                }
                if import
                    .get::<Option<String>, _>("prepared_source_country")
                    .as_deref()
                    != lab.source_country.as_deref()
                {
                    return err(
                        StatusCode::CONFLICT,
                        "Lab source_country differs from the prepared import country",
                    );
                }
                if import
                    .get::<Value, _>("prepared_candidate_payloads")
                    .get(lab.source_candidate_id.as_deref().unwrap_or_default())
                    != Some(&raw_body)
                {
                    return err(
                        StatusCode::CONFLICT,
                        "Lab payload differs from the immutable prepared candidate payload",
                    );
                }
                Some(import.get::<Uuid, _>("document_id"))
            }
            Ok(None) => {
                return err(
                    StatusCode::CONFLICT,
                    "Clinical import must be prepared before lab persistence",
                );
            }
            Err(error) => {
                tracing::error!(error = %error, import_id = %import_id, "Failed to validate lab import provenance");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to record lab result",
                );
            }
        }
    } else {
        None
    };

    let row = match sqlx::query(
        r#"INSERT INTO patient_lab_results (
                patient_id, measured_at, panel, laboratory_name, analyte_name, result_text,
                numeric_result, comparator, unit, reference_text, reference_low,
                reference_high, interpretation_note, abnormal_flag, source_country, source_document_id,
                source_import_id, source_candidate_id, source_page, recorded_by,
                measured_at_precision
           ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21)
           ON CONFLICT (source_import_id, source_candidate_id)
             WHERE source_import_id IS NOT NULL AND source_candidate_id IS NOT NULL
           DO UPDATE SET updated_at = patient_lab_results.updated_at
             WHERE (
                 patient_lab_results.patient_id,
                 patient_lab_results.measured_at,
                 patient_lab_results.panel,
                 patient_lab_results.laboratory_name,
                 patient_lab_results.analyte_name,
                 patient_lab_results.result_text,
                 patient_lab_results.numeric_result,
                 patient_lab_results.comparator,
                 patient_lab_results.unit,
                 patient_lab_results.reference_text,
                 patient_lab_results.reference_low,
                 patient_lab_results.reference_high,
                 patient_lab_results.interpretation_note,
                 patient_lab_results.abnormal_flag,
                 patient_lab_results.source_country,
                 patient_lab_results.source_document_id,
                 patient_lab_results.source_page,
                 patient_lab_results.measured_at_precision
             ) IS NOT DISTINCT FROM (
                 EXCLUDED.patient_id,
                 EXCLUDED.measured_at,
                 EXCLUDED.panel,
                 EXCLUDED.laboratory_name,
                 EXCLUDED.analyte_name,
                 EXCLUDED.result_text,
                 EXCLUDED.numeric_result,
                 EXCLUDED.comparator,
                 EXCLUDED.unit,
                 EXCLUDED.reference_text,
                 EXCLUDED.reference_low,
                 EXCLUDED.reference_high,
                 EXCLUDED.interpretation_note,
                 EXCLUDED.abnormal_flag,
                 EXCLUDED.source_country,
                 EXCLUDED.source_document_id,
                 EXCLUDED.source_page,
                 EXCLUDED.measured_at_precision
             )
           RETURNING id, created_at"#,
    )
    .bind(patient_uuid)
    .bind(lab.measured_at)
    .bind(&lab.panel)
    .bind(&lab.laboratory_name)
    .bind(&lab.analyte_name)
    .bind(&lab.result_text)
    .bind(lab.numeric_result)
    .bind(&lab.comparator)
    .bind(&lab.unit)
    .bind(&lab.reference_text)
    .bind(lab.reference_low)
    .bind(lab.reference_high)
    .bind(&lab.interpretation_note)
    .bind(&lab.abnormal_flag)
    .bind(&lab.source_country)
    .bind(source_document_id)
    .bind(lab.source_import_id)
    .bind(&lab.source_candidate_id)
    .bind(lab.source_page)
    .bind(auth.user_id)
    .bind(lab.measured_at_precision)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return err(
                StatusCode::CONFLICT,
                "This prepared lab candidate was already persisted with different reviewed fields",
            );
        }
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_uuid, "Failed to record patient lab result");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to record lab result");
        }
    };
    let lab_result_id = row.get::<Uuid, _>("id");
    state.audit_sender.try_send(audit::domain_event(
        "record_patient_lab_result",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "lab_result_id": lab_result_id,
            "source_import_id": lab.source_import_id,
            "has_reference_range": lab.reference_low.is_some() || lab.reference_high.is_some(),
            "abnormal_flag": lab.abnormal_flag,
        }),
    ));
    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.clinical_updated",
        patient_uuid,
        json!({ "section": "lab_results", "action": "upsert", "lab_result_id": lab_result_id }),
    )
    .await;

    Json(json!({
        "id": lab_result_id,
        "created_at": row.get::<chrono::DateTime<chrono::Utc>, _>("created_at").to_rfc3339(),
        "ok": true,
    }))
    .into_response()
}

async fn list_patient_vitals(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> impl IntoResponse {
    require_clinical_record_access(&auth)?;

    if !has_patient_access(&state, &auth, patient_uuid).await? {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }
    // Laboratory values and vital signs follow the reader's `vitals` field
    // policy, as the laboratory PDF does (security review F-099/F-218).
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

    Ok(Json(json!({
        "items": items,
        "count": count,
    })))
}

async fn create_patient_vital_measurement(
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
            let persisted = match sqlx::query_scalar::<_, bool>(
                r#"SELECT EXISTS(
                       SELECT 1 FROM patient_vital_measurements
                       WHERE patient_id = $1 AND source_import_id = $2
                         AND source_candidate_id = $3
                   )"#,
            )
            .bind(patient_uuid)
            .bind(import_id)
            .bind(candidate_id)
            .fetch_one(&mut *tx)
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
            if !persisted {
                return err(
                    StatusCode::CONFLICT,
                    "Applied vital candidate has no persisted measurement",
                );
            }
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
                measured_at_precision
           ) VALUES (
                $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13,
                $14, $15, $16, $17, $18, $19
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

async fn update_patient_vital_measurement(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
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
                "Failed to update patient vitals",
            );
        }
    };
    if imported {
        return err(
            StatusCode::CONFLICT,
            "Imported vital measurements are immutable",
        );
    }

    let updated = match sqlx::query(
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
               updated_at = now()
           WHERE id = $13 AND patient_id = $14 AND source_candidate_id IS NULL"#,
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
    .bind(measurement_uuid)
    .bind(patient_uuid)
    .execute(&state.db)
    .await
    {
        Ok(done) => done,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, measurement_id = %measurement_uuid, "Failed to update patient vitals");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update patient vitals",
            );
        }
    };

    if updated.rows_affected() == 0 {
        return err(StatusCode::NOT_FOUND, "Vital measurement not found");
    }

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
            "has_notes": vital.notes.is_some(),
        }),
    ));

    Json(json!({
        "id": measurement_uuid,
        "ok": true,
    }))
    .into_response()
}

async fn delete_patient_vital_measurement(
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

async fn list_patient_card_entries(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> impl IntoResponse {
    auth.require_any_role(CLINICAL_SECTION_READ_ROLES)?;

    if !has_patient_access(&state, &auth, patient_uuid).await? {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }

    let rows = sqlx::query(
        r#"SELECT e.id,
                  e.entry_date,
                  e.category,
                  e.source,
                  e.content,
                  e.author_id,
                  e.created_at,
                  e.updated_at,
                  u.name AS author_name
           FROM patient_card_entries e
           LEFT JOIN users u ON u.id = e.author_id
           WHERE e.patient_id = $1
           ORDER BY e.entry_date DESC, e.created_at DESC"#,
    )
    .bind(patient_uuid)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to load patient card entries");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient card entries",
        )
    })?;

    let items = rows
        .into_iter()
        .map(|row| {
            json!({
                "id": row.get::<Uuid, _>("id"),
                "entry_date": row.get::<chrono::DateTime<chrono::Utc>, _>("entry_date").to_rfc3339(),
                "category": row.get::<String, _>("category"),
                "source": row.get::<Option<String>, _>("source"),
                "content": row.get::<String, _>("content"),
                "author_id": row.get::<Uuid, _>("author_id"),
                "author_name": row.get::<Option<String>, _>("author_name"),
                "created_at": row.get::<chrono::DateTime<chrono::Utc>, _>("created_at").to_rfc3339(),
                "updated_at": row.get::<chrono::DateTime<chrono::Utc>, _>("updated_at").to_rfc3339(),
            })
        })
        .collect::<Vec<_>>();

    let count = items.len();

    Ok(Json(json!({
        "items": items,
        "count": count,
    })))
}

async fn create_patient_card_entry(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Json(body): Json<CreatePatientCardEntryRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }

    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }

    let entry_date = match parse_vital_measurement_timestamp(&body.entry_date) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let category = body.category.trim().to_lowercase();
    if !PATIENT_CARD_ENTRY_CATEGORIES.contains(&category.as_str()) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid patient card entry category",
        );
    }
    let source = match normalize_optional_text(body.source, "source", 120) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let content = body.content.trim();
    if content.is_empty() {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "content required");
    }
    if content.len() > 4000 {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "content too long");
    }

    let row = match sqlx::query(
        r#"INSERT INTO patient_card_entries (
                patient_id, entry_date, category, source, content, author_id
           ) VALUES ($1, $2, $3, $4, $5, $6)
           RETURNING id, created_at"#,
    )
    .bind(patient_uuid)
    .bind(entry_date)
    .bind(category.as_str())
    .bind(source.clone())
    .bind(content)
    .bind(auth.user_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to create patient card entry");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create patient card entry",
            );
        }
    };

    state.audit_sender.try_send(audit::domain_event(
        "create_patient_card_entry",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "entry_id": row.get::<Uuid, _>("id"),
            "entry_date": entry_date.to_rfc3339(),
            "category": category,
            "source": source,
        }),
    ));

    Json(json!({
        "id": row.get::<Uuid, _>("id"),
        "created_at": row.get::<chrono::DateTime<chrono::Utc>, _>("created_at").to_rfc3339(),
        "ok": true,
    }))
    .into_response()
}

async fn list_patient_medical_orders(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> impl IntoResponse {
    auth.require_any_role(CLINICAL_SECTION_READ_ROLES)?;

    if !has_patient_access(&state, &auth, patient_uuid).await? {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }

    let rows = sqlx::query(
        r#"SELECT mo.id,
                  mo.order_date,
                  mo.order_type,
                  mo.title,
                  mo.instructions,
                  mo.status,
                  mo.due_date,
                  mo.source,
                  mo.ordered_by,
                  mo.created_at,
                  mo.updated_at,
                  u.name AS ordered_by_name
           FROM patient_medical_orders mo
           LEFT JOIN users u ON u.id = mo.ordered_by
           WHERE mo.patient_id = $1
           ORDER BY mo.order_date DESC, mo.created_at DESC"#,
    )
    .bind(patient_uuid)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to load patient medical orders");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient medical orders",
        )
    })?;

    let items = rows
        .into_iter()
        .map(|row| {
            json!({
                "id": row.get::<Uuid, _>("id"),
                "order_date": row.get::<chrono::DateTime<chrono::Utc>, _>("order_date").to_rfc3339(),
                "order_type": row.get::<String, _>("order_type"),
                "title": row.get::<String, _>("title"),
                "instructions": row.get::<String, _>("instructions"),
                "status": row.get::<String, _>("status"),
                "due_date": row.get::<Option<chrono::NaiveDate>, _>("due_date").map(|value| value.to_string()),
                "source": row.get::<Option<String>, _>("source"),
                "ordered_by": row.get::<Uuid, _>("ordered_by"),
                "ordered_by_name": row.get::<Option<String>, _>("ordered_by_name"),
                "created_at": row.get::<chrono::DateTime<chrono::Utc>, _>("created_at").to_rfc3339(),
                "updated_at": row.get::<chrono::DateTime<chrono::Utc>, _>("updated_at").to_rfc3339(),
            })
        })
        .collect::<Vec<_>>();

    let count = items.len();

    Ok(Json(json!({
        "items": items,
        "count": count,
    })))
}

async fn create_patient_medical_order(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Json(body): Json<CreatePatientMedicalOrderRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }

    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }

    let order_date = match parse_vital_measurement_timestamp(&body.order_date) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let order_type = match validate_patient_medical_order_type(&body.order_type) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let title = match normalize_required_text(&body.title, "title", 160) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let instructions = match normalize_required_text(&body.instructions, "instructions", 4000) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let due_date = match parse_optional_naive_date(body.due_date, "due_date") {
        Ok(value) => value,
        Err(response) => return response,
    };
    let source = match normalize_optional_text(body.source, "source", 120) {
        Ok(value) => value,
        Err(response) => return response,
    };

    let row = match sqlx::query(
        r#"INSERT INTO patient_medical_orders (
                patient_id, order_date, order_type, title, instructions,
                status, due_date, source, ordered_by
           ) VALUES ($1, $2, $3, $4, $5, 'active', $6, $7, $8)
           RETURNING id, created_at"#,
    )
    .bind(patient_uuid)
    .bind(order_date)
    .bind(order_type.as_str())
    .bind(title.as_str())
    .bind(instructions.as_str())
    .bind(due_date)
    .bind(source.clone())
    .bind(auth.user_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to create patient medical order");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create patient medical order",
            );
        }
    };

    state.audit_sender.try_send(audit::domain_event(
        "create_patient_medical_order",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "order_id": row.get::<Uuid, _>("id"),
            "order_date": order_date.to_rfc3339(),
            "order_type": order_type,
            "status": "active",
            "due_date": due_date.map(|value| value.to_string()),
            "source": source,
        }),
    ));

    Json(json!({
        "id": row.get::<Uuid, _>("id"),
        "created_at": row.get::<chrono::DateTime<chrono::Utc>, _>("created_at").to_rfc3339(),
        "ok": true,
    }))
    .into_response()
}

async fn update_patient_medical_order(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_uuid, medical_order_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpdatePatientMedicalOrderRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }

    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }

    let current = match sqlx::query(
        r#"SELECT order_date, order_type, title, instructions, status, due_date, source
           FROM patient_medical_orders
           WHERE id = $1 AND patient_id = $2"#,
    )
    .bind(medical_order_id)
    .bind(patient_uuid)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Medical order not found"),
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, order_id = %medical_order_id, "Failed to load patient medical order");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update patient medical order",
            );
        }
    };

    let order_date = match body.order_date {
        Some(value) => match parse_vital_measurement_timestamp(&value) {
            Ok(parsed) => parsed,
            Err(response) => return response,
        },
        None => current.get::<chrono::DateTime<chrono::Utc>, _>("order_date"),
    };

    let order_type = match body.order_type {
        Some(value) => match validate_patient_medical_order_type(&value) {
            Ok(parsed) => parsed,
            Err(response) => return response,
        },
        None => current.get::<String, _>("order_type"),
    };

    let title = match body.title {
        Some(value) => match normalize_required_text(&value, "title", 160) {
            Ok(parsed) => parsed,
            Err(response) => return response,
        },
        None => current.get::<String, _>("title"),
    };

    let instructions = match body.instructions {
        Some(value) => match normalize_required_text(&value, "instructions", 4000) {
            Ok(parsed) => parsed,
            Err(response) => return response,
        },
        None => current.get::<String, _>("instructions"),
    };

    let status = match body.status {
        Some(value) => match validate_patient_medical_order_status(&value) {
            Ok(parsed) => parsed,
            Err(response) => return response,
        },
        None => current.get::<String, _>("status"),
    };

    let due_date = match parse_optional_patch_naive_date(body.due_date, "due_date") {
        Ok(Some(value)) => value,
        Ok(None) => current.get::<Option<chrono::NaiveDate>, _>("due_date"),
        Err(response) => return response,
    };

    let source = if body.source.is_some() {
        match normalize_optional_text(body.source, "source", 120) {
            Ok(value) => value,
            Err(response) => return response,
        }
    } else {
        current.get::<Option<String>, _>("source")
    };

    match sqlx::query(
        r#"UPDATE patient_medical_orders
           SET order_date = $3,
               order_type = $4,
               title = $5,
               instructions = $6,
               status = $7,
               due_date = $8,
               source = $9
           WHERE id = $1 AND patient_id = $2"#,
    )
    .bind(medical_order_id)
    .bind(patient_uuid)
    .bind(order_date)
    .bind(order_type.as_str())
    .bind(title.as_str())
    .bind(instructions.as_str())
    .bind(status.as_str())
    .bind(due_date)
    .bind(source.clone())
    .execute(&state.db)
    .await
    {
        Ok(_) => {}
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, order_id = %medical_order_id, "Failed to update patient medical order");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update patient medical order",
            );
        }
    }

    state.audit_sender.try_send(audit::domain_event(
        "update_patient_medical_order",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "order_id": medical_order_id,
            "order_date": order_date.to_rfc3339(),
            "order_type": order_type,
            "status": status,
            "due_date": due_date.map(|value| value.to_string()),
            "source": source,
        }),
    ));

    Json(json!({ "ok": true })).into_response()
}

async fn list_patient_risk_scores(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> impl IntoResponse {
    auth.require_any_role(CLINICAL_SECTION_READ_ROLES)?;

    if !has_patient_access(&state, &auth, patient_uuid).await? {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }

    let rows = sqlx::query(
        r#"SELECT rs.id,
                  rs.computed_at,
                  rs.score_type,
                  rs.score_value,
                  rs.scale_max,
                  rs.interpretation,
                  rs.source,
                  rs.inputs,
                  rs.recorded_by,
                  rs.created_at,
                  u.name AS recorded_by_name
           FROM patient_risk_scores rs
           LEFT JOIN users u ON u.id = rs.recorded_by
           WHERE rs.patient_id = $1
           ORDER BY rs.computed_at DESC, rs.created_at DESC"#,
    )
    .bind(patient_uuid)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to load patient risk scores");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient risk scores",
        )
    })?;

    let items = rows
        .into_iter()
        .map(|row| {
            json!({
                "id": row.get::<Uuid, _>("id"),
                "computed_at": row.get::<chrono::DateTime<chrono::Utc>, _>("computed_at").to_rfc3339(),
                "score_type": row.get::<String, _>("score_type"),
                "score_value": row.get::<f64, _>("score_value"),
                "scale_max": row.get::<Option<f64>, _>("scale_max"),
                "interpretation": row.get::<Option<String>, _>("interpretation"),
                "source": row.get::<Option<String>, _>("source"),
                "inputs": row.get::<Option<SqlxJson<Value>>, _>("inputs").map(|value| value.0),
                "recorded_by": row.get::<Uuid, _>("recorded_by"),
                "recorded_by_name": row.get::<Option<String>, _>("recorded_by_name"),
                "created_at": row.get::<chrono::DateTime<chrono::Utc>, _>("created_at").to_rfc3339(),
            })
        })
        .collect::<Vec<_>>();

    let count = items.len();

    Ok(Json(json!({
        "items": items,
        "count": count,
    })))
}

struct ValidatedPatientRiskScore {
    computed_at: chrono::DateTime<chrono::Utc>,
    score_type: String,
    score_value: f64,
    scale_max: Option<f64>,
    interpretation: Option<String>,
    source: Option<String>,
    inputs: Option<Value>,
}

#[allow(clippy::result_large_err)]
fn validate_patient_risk_score_request(
    body: CreatePatientRiskScoreRequest,
) -> Result<ValidatedPatientRiskScore, axum::response::Response> {
    let computed_at = parse_vital_measurement_timestamp(&body.computed_at)?;
    let score_type = validate_patient_risk_score_type(&body.score_type)?;
    let score_value = validate_nonnegative_float("score_value", body.score_value)?;
    let scale_max = validate_optional_positive_float("scale_max", body.scale_max)?;
    if let Some(max) = scale_max
        && score_value > max
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "score_value cannot exceed scale_max",
        ));
    }

    Ok(ValidatedPatientRiskScore {
        computed_at,
        score_type,
        score_value,
        scale_max,
        interpretation: normalize_optional_text(body.interpretation, "interpretation", 500)?,
        source: normalize_optional_text(body.source, "source", 120)?,
        inputs: normalize_optional_json_object(body.inputs, "inputs")?,
    })
}

async fn create_patient_risk_score(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Json(body): Json<CreatePatientRiskScoreRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }

    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }

    let ValidatedPatientRiskScore {
        computed_at,
        score_type,
        score_value,
        scale_max,
        interpretation,
        source,
        inputs,
    } = match validate_patient_risk_score_request(body) {
        Ok(value) => value,
        Err(response) => return response,
    };

    let row = match sqlx::query(
        r#"INSERT INTO patient_risk_scores (
                patient_id, computed_at, score_type, score_value, scale_max,
                interpretation, source, inputs, recorded_by
           ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
           RETURNING id, created_at"#,
    )
    .bind(patient_uuid)
    .bind(computed_at)
    .bind(score_type.as_str())
    .bind(score_value)
    .bind(scale_max)
    .bind(interpretation.clone())
    .bind(source.clone())
    .bind(inputs.as_ref().map(|value| SqlxJson(value.clone())))
    .bind(auth.user_id)
    .fetch_one(&state.db)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to create patient risk score");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to create patient risk score",
            );
        }
    };

    state.audit_sender.try_send(audit::domain_event(
        "record_patient_risk_score",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "risk_score_id": row.get::<Uuid, _>("id"),
            "computed_at": computed_at.to_rfc3339(),
            "score_type": score_type,
            "score_value": score_value,
            "scale_max": scale_max,
            "source": source,
            "has_inputs": inputs.is_some(),
        }),
    ));

    Json(json!({
        "id": row.get::<Uuid, _>("id"),
        "created_at": row.get::<chrono::DateTime<chrono::Utc>, _>("created_at").to_rfc3339(),
        "ok": true,
    }))
    .into_response()
}

async fn update_patient_risk_score(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_uuid, risk_score_uuid)): Path<(Uuid, Uuid)>,
    Json(body): Json<CreatePatientRiskScoreRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }

    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }

    let ValidatedPatientRiskScore {
        computed_at,
        score_type,
        score_value,
        scale_max,
        interpretation,
        source,
        inputs,
    } = match validate_patient_risk_score_request(body) {
        Ok(value) => value,
        Err(response) => return response,
    };

    let updated = match sqlx::query(
        r#"UPDATE patient_risk_scores
           SET computed_at = $1,
               score_type = $2,
               score_value = $3,
               scale_max = $4,
               interpretation = $5,
               source = $6,
               inputs = $7
           WHERE id = $8 AND patient_id = $9"#,
    )
    .bind(computed_at)
    .bind(score_type.as_str())
    .bind(score_value)
    .bind(scale_max)
    .bind(interpretation.clone())
    .bind(source.clone())
    .bind(inputs.as_ref().map(|value| SqlxJson(value.clone())))
    .bind(risk_score_uuid)
    .bind(patient_uuid)
    .execute(&state.db)
    .await
    {
        Ok(result) => result,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, risk_score_id = %risk_score_uuid, "Failed to update patient risk score");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to update patient risk score",
            );
        }
    };

    if updated.rows_affected() == 0 {
        return err(StatusCode::NOT_FOUND, "Risk score not found");
    }

    state.audit_sender.try_send(audit::domain_event(
        "update_patient_risk_score",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "risk_score_id": risk_score_uuid,
            "computed_at": computed_at.to_rfc3339(),
            "score_type": score_type,
            "score_value": score_value,
            "scale_max": scale_max,
            "source": source,
            "has_inputs": inputs.is_some(),
        }),
    ));
    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.clinical_updated",
        patient_uuid,
        json!({
            "section": "risk_scores",
            "action": "update",
            "risk_score_id": risk_score_uuid,
        }),
    )
    .await;

    Json(json!({
        "id": risk_score_uuid,
        "ok": true,
    }))
    .into_response()
}

async fn delete_patient_risk_score(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_uuid, risk_score_uuid)): Path<(Uuid, Uuid)>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }

    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }

    let deleted = match sqlx::query(
        r#"DELETE FROM patient_risk_scores
           WHERE id = $1 AND patient_id = $2
           RETURNING computed_at, score_type, score_value"#,
    )
    .bind(risk_score_uuid)
    .bind(patient_uuid)
    .fetch_optional(&state.db)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, risk_score_id = %risk_score_uuid, "Failed to delete patient risk score");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to delete patient risk score",
            );
        }
    };

    let Some(deleted) = deleted else {
        return err(StatusCode::NOT_FOUND, "Risk score not found");
    };

    state.audit_sender.try_send(audit::domain_event(
        "delete_patient_risk_score",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "risk_score_id": risk_score_uuid,
            "computed_at": deleted
                .get::<chrono::DateTime<chrono::Utc>, _>("computed_at")
                .to_rfc3339(),
            "score_type": deleted.get::<String, _>("score_type"),
            "score_value": deleted.get::<f64, _>("score_value"),
        }),
    ));
    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.clinical_updated",
        patient_uuid,
        json!({
            "section": "risk_scores",
            "action": "delete",
            "risk_score_id": risk_score_uuid,
        }),
    )
    .await;

    Json(json!({
        "id": risk_score_uuid,
        "ok": true,
    }))
    .into_response()
}

#[allow(clippy::result_large_err)]
fn parse_vital_measurement_timestamp(
    value: &str,
) -> Result<chrono::DateTime<chrono::Utc>, axum::response::Response> {
    parse_clinical_timestamp(value, "measured_at")
}

#[allow(clippy::result_large_err)]
fn parse_clinical_timestamp(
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
            // Date-only values carry `measured_at_precision = date` and are
            // stored as UTC midnight, which clients print as a UTC date.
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
fn validate_optional_positive_float(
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
fn validate_optional_float_range(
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
fn validate_optional_int_range(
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
fn validate_nonnegative_float(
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

#[allow(clippy::result_large_err)]
fn normalize_optional_text(
    value: Option<String>,
    field_name: &str,
    max_len: usize,
) -> Result<Option<String>, axum::response::Response> {
    match value {
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.len() > max_len {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    &format!("{field_name} too long"),
                ));
            }
            Ok((!trimmed.is_empty()).then(|| trimmed.to_string()))
        }
        None => Ok(None),
    }
}

#[allow(clippy::result_large_err)]
fn normalize_patient_text_patch(
    value: Option<Value>,
    current: Option<String>,
    field_name: &str,
) -> Result<Option<String>, axum::response::Response> {
    match value {
        None => Ok(current),
        Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => {
            let trimmed = value.trim();
            Ok((!trimmed.is_empty()).then(|| trimmed.to_string()))
        }
        Some(_) => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{field_name} must be a string or null"),
        )),
    }
}

#[allow(clippy::result_large_err)]
fn normalize_patient_insurance_type_patch(
    value: Option<Value>,
    current: Option<String>,
) -> Result<Option<String>, axum::response::Response> {
    let normalized = normalize_patient_text_patch(value, current, "insurance_type")?;
    if let Some(ref insurance_type) = normalized {
        match insurance_type.as_str() {
            "private" | "public" | "self_pay" | "foreign" => {}
            _ => {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Invalid insurance type",
                ));
            }
        }
    }
    Ok(normalized)
}

#[allow(clippy::result_large_err)]
fn normalize_optional_json_object(
    value: Option<Value>,
    field_name: &str,
) -> Result<Option<Value>, axum::response::Response> {
    match value {
        Some(Value::Object(map)) => Ok(Some(Value::Object(map))),
        Some(Value::Null) => Ok(None),
        Some(_) => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{field_name} must be a JSON object"),
        )),
        None => Ok(None),
    }
}

#[allow(clippy::result_large_err)]
fn normalize_required_text(
    value: &str,
    field_name: &str,
    max_len: usize,
) -> Result<String, axum::response::Response> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{field_name} required"),
        ));
    }
    if trimmed.len() > max_len {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{field_name} too long"),
        ));
    }
    Ok(trimmed.to_string())
}

#[allow(clippy::result_large_err)]
fn parse_optional_naive_date(
    value: Option<String>,
    field_name: &str,
) -> Result<Option<chrono::NaiveDate>, axum::response::Response> {
    match value {
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                return Ok(None);
            }
            chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
                .map(Some)
                .map_err(|_| {
                    err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        &format!("Invalid {field_name} format"),
                    )
                })
        }
        None => Ok(None),
    }
}

#[allow(clippy::result_large_err)]
fn parse_optional_patch_naive_date(
    value: Option<String>,
    field_name: &str,
) -> Result<Option<Option<chrono::NaiveDate>>, axum::response::Response> {
    match value {
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                return Ok(Some(None));
            }
            chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
                .map(|parsed| Some(Some(parsed)))
                .map_err(|_| {
                    err(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        &format!("Invalid {field_name} format"),
                    )
                })
        }
        None => Ok(None),
    }
}

#[allow(clippy::result_large_err)]
fn validate_patient_medical_order_type(value: &str) -> Result<String, axum::response::Response> {
    let normalized = value.trim().to_lowercase();
    if !PATIENT_MEDICAL_ORDER_TYPES.contains(&normalized.as_str()) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid patient medical order type",
        ));
    }
    Ok(normalized)
}

#[allow(clippy::result_large_err)]
fn validate_patient_medical_order_status(value: &str) -> Result<String, axum::response::Response> {
    let normalized = value.trim().to_lowercase();
    if !PATIENT_MEDICAL_ORDER_STATUSES.contains(&normalized.as_str()) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid patient medical order status",
        ));
    }
    Ok(normalized)
}

#[allow(clippy::result_large_err)]
fn validate_patient_risk_score_type(value: &str) -> Result<String, axum::response::Response> {
    let normalized = value.trim().to_lowercase();
    if !PATIENT_RISK_SCORE_TYPES.contains(&normalized.as_str()) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid patient risk score type",
        ));
    }
    Ok(normalized)
}

#[allow(clippy::result_large_err)]
/// Whether a profile value is empty: no value, blank text or an empty list.
fn profile_value_blank(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => true,
        Some(Value::String(text)) => text.trim().is_empty(),
        Some(Value::Array(items)) => items.is_empty(),
        _ => false,
    }
}

/// Profile fields holding a country: an older record keeps a name
/// ("Deutschland"), the form sends the ISO code ("DE") for the same country.
const PROFILE_COUNTRY_FIELDS: &[&str] = &["nationality", "residence_country", "address_country"];

/// The keys of `after` whose value differs from `before`, sorted. Blank and
/// missing values are the same ("" = null = []), and a country name and its
/// ISO code are the same country. Used for the audit of a profile save, which
/// records field names only.
pub(crate) fn changed_profile_fields(before: &Value, after: &Value) -> Vec<String> {
    let Value::Object(after) = after else {
        return Vec::new();
    };
    let mut changed = after
        .iter()
        .filter(|(key, value)| {
            let previous = before.get(key.as_str());
            if profile_value_blank(previous) && profile_value_blank(Some(*value)) {
                return false;
            }
            match (previous, value) {
                (Some(Value::String(old)), Value::String(new))
                    if PROFILE_COUNTRY_FIELDS.contains(&key.as_str()) =>
                {
                    match (
                        crate::sanctions::normalize::country_code(old),
                        crate::sanctions::normalize::country_code(new),
                    ) {
                        (Some(old_code), Some(new_code)) => old_code != new_code,
                        _ => old.trim() != new.trim(),
                    }
                }
                (Some(Value::String(old)), Value::String(new)) => old.trim() != new.trim(),
                (previous, value) => previous != Some(*value),
            }
        })
        .map(|(key, _)| key.clone())
        .collect::<Vec<_>>();
    changed.sort();
    changed
}

/// The citizenships the card shows before a save: the stored list, or for a
/// record without one (created before several citizenships existed, or by
/// the create form, which asks for the nationality) the nationality as its
/// ISO code — the profile editor fills the list the same way, so saving it
/// unchanged is no citizenship change (QA 2026-10-12 B2-13).
fn shown_citizenships(stored: Vec<String>, nationality: Option<&str>) -> Vec<String> {
    if !stored.is_empty() {
        return stored;
    }
    nationality
        .and_then(crate::sanctions::normalize::country_code)
        .map(|code| vec![code])
        .unwrap_or_default()
}

/// A stored or sent patient contact: kind, type, value, primary, notes.
type ProfileContact = (String, String, String, bool, Option<String>);

/// Whether a contact list save changed more than the phone and e-mail fields
/// already name (QA 2026-10-12 B2-13: a phone change was listed as
/// "Contacts, Phone"). The primary phone, second phone and e-mail mirror
/// contacts: a changed one explains the contact it removed and the one it
/// added. Anything else — another contact, a changed type or note — is a
/// change of the contacts.
fn contact_list_changed_beyond_legacy_fields(
    stored: &[ProfileContact],
    next: &[ProfileContact],
    before: &Value,
    after: &Value,
) -> bool {
    let mut removed: Vec<&ProfileContact> =
        stored.iter().filter(|row| !next.contains(row)).collect();
    let mut added: Vec<&ProfileContact> = next.iter().filter(|row| !stored.contains(row)).collect();
    let text = |profile: &Value, key: &str| {
        profile
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    for (field, kind) in [
        ("phone_primary", "phone"),
        ("phone_secondary", "phone"),
        ("email", "email"),
    ] {
        let old = text(before, field);
        let new = text(after, field);
        if old == new {
            continue;
        }
        if let Some(old) = old
            && let Some(index) = removed
                .iter()
                .position(|row| row.0 == kind && row.2.trim() == old)
        {
            removed.remove(index);
        }
        if let Some(new) = new
            && let Some(index) = added
                .iter()
                .position(|row| row.0 == kind && row.2.trim() == new)
        {
            added.remove(index);
        }
    }
    !removed.is_empty() || !added.is_empty()
}

/// The keys of a normalized legal status (`normalize_legal_status`) whose
/// value differs from the stored one. A flag missing in the stored status is
/// `false`, a missing text is empty and a missing contract status is
/// `not_started` (what the card shows), so re-sending the unchanged status
/// changes nothing.
pub(crate) fn legal_status_changed_keys(stored: &Value, next: &Value) -> Vec<String> {
    let Value::Object(next) = next else {
        return Vec::new();
    };
    let mut changed = next
        .iter()
        .filter(|(key, value)| {
            let previous = stored.get(key.as_str());
            match value {
                Value::Bool(flag) => previous.and_then(Value::as_bool).unwrap_or(false) != *flag,
                Value::Null => !profile_value_blank(previous),
                Value::String(text) => {
                    let default = if key.as_str() == "contract_status" {
                        "not_started"
                    } else {
                        ""
                    };
                    let stored_text = previous
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|stored| !stored.is_empty())
                        .unwrap_or(default);
                    stored_text != text.trim()
                }
                other => previous != Some(*other),
            }
        })
        .map(|(key, _)| key.clone())
        .collect::<Vec<_>>();
    changed.sort();
    changed
}

#[cfg(test)]
mod profile_change_tests {
    use super::{changed_profile_fields, legal_status_changed_keys};
    use serde_json::json;

    #[test]
    fn a_phone_change_names_only_the_phone() {
        let before = json!({
            "first_name": "Mia", "phone_primary": "+49 30 1234567", "email": null,
            "languages": [], "notes": "", "address_city": "Berlin"
        });
        let after = json!({
            "first_name": "Mia", "phone_primary": "+49 30 7654321", "email": "",
            "languages": [], "notes": null, "address_city": " Berlin "
        });
        assert_eq!(
            changed_profile_fields(&before, &after),
            vec!["phone_primary"]
        );
        assert!(changed_profile_fields(&before, &before).is_empty());
        let added = json!({ "languages": ["de", "uk"], "email": "mia.muster@example.com" });
        assert_eq!(
            changed_profile_fields(&before, &added),
            vec!["email", "languages"]
        );
    }

    /// QA 2026-10-12 B2-13: a phone change of a record created with a
    /// nationality only was listed as "Citizenships, Contacts, Phone".
    #[test]
    fn a_phone_change_of_an_older_record_names_only_the_phone() {
        use super::{contact_list_changed_beyond_legacy_fields, shown_citizenships};
        let before = json!({
            "phone_primary": "+49 30 1234567", "email": "anna.muster@example.com",
            "nationality": "Deutschland",
            "citizenships": shown_citizenships(Vec::new(), Some("Deutschland")),
        });
        let after = json!({
            "phone_primary": "+49 30 7654321", "email": "anna.muster@example.com",
            "nationality": "DE", "citizenships": ["DE"],
        });
        assert_eq!(
            changed_profile_fields(&before, &after),
            vec!["phone_primary"]
        );
        assert_eq!(
            shown_citizenships(vec!["UA".into(), "DE".into()], Some("DE")),
            vec!["UA", "DE"]
        );
        assert!(shown_citizenships(Vec::new(), None).is_empty());
        // A real change of the nationality still counts.
        let moved = json!({ "nationality": "AT", "citizenships": ["AT"] });
        assert_eq!(
            changed_profile_fields(&before, &moved),
            vec!["citizenships", "nationality"]
        );

        let contact = |kind: &str, value: &str, primary: bool| {
            (
                kind.to_string(),
                "private".to_string(),
                value.to_string(),
                primary,
                None::<String>,
            )
        };
        let stored = vec![
            contact("phone", "+49 30 1234567", true),
            contact("email", "anna.muster@example.com", true),
        ];
        let next = vec![
            contact("phone", "+49 30 7654321", true),
            contact("email", "anna.muster@example.com", true),
        ];
        // The new phone is the phone field's change, not a contact change.
        assert!(!contact_list_changed_beyond_legacy_fields(
            &stored, &next, &before, &after
        ));
        // A work number added next to it is.
        let mut with_work = next.clone();
        with_work.push((
            "phone".to_string(),
            "work".to_string(),
            "+49 30 5550401".to_string(),
            false,
            None,
        ));
        assert!(contact_list_changed_beyond_legacy_fields(
            &stored, &with_work, &before, &after
        ));
        // A changed note on an unchanged number too.
        let mut noted = stored.clone();
        noted[0].4 = Some("nur abends".to_string());
        assert!(contact_list_changed_beyond_legacy_fields(
            &stored, &noted, &before, &before
        ));
        assert!(!contact_list_changed_beyond_legacy_fields(
            &stored, &stored, &before, &before
        ));
    }

    #[test]
    fn re_sending_the_unchanged_legal_status_changes_nothing() {
        // What the profile editor sends with every save for a fresh patient.
        let sent = json!({
            "dsgvo_signed": false, "confidentiality_release_signed": false,
            "identity_verified": false, "document_pack_complete": false,
            "compliance_completed": false, "contract_status": "not_started", "notes": null
        });
        assert!(legal_status_changed_keys(&json!(null), &sent).is_empty());
        assert!(legal_status_changed_keys(&json!({}), &sent).is_empty());
        let stored = json!({
            "dsgvo_signed": true, "confidentiality_release_signed": false,
            "contract_status": "signed", "notes": "Geprüft", "payer_declaration": {"lead_id": "x"}
        });
        let same = json!({
            "dsgvo_signed": true, "confidentiality_release_signed": false,
            "identity_verified": false, "document_pack_complete": false,
            "compliance_completed": false, "contract_status": "signed", "notes": "Geprüft"
        });
        assert!(legal_status_changed_keys(&stored, &same).is_empty());
        let mut changed = same.clone();
        changed["dsgvo_signed"] = json!(false);
        changed["notes"] = json!(null);
        assert_eq!(
            legal_status_changed_keys(&stored, &changed),
            vec!["dsgvo_signed", "notes"]
        );
    }

    #[test]
    fn document_bound_items_change_only_through_signed_documents() {
        use super::{manual_document_bound_changes, without_document_bound_items};
        // Owner decision 2026-10-12: ticking or unticking DSGVO consent or
        // the confidentiality release is a manual change.
        let fresh = json!({});
        assert_eq!(
            manual_document_bound_changes(&fresh, &json!({ "dsgvo_signed": true })),
            vec!["dsgvo_signed"]
        );
        assert_eq!(
            manual_document_bound_changes(
                &fresh,
                &json!({ "dsgvo_signed": true, "confidentiality_release_signed": true })
            ),
            vec!["dsgvo_signed", "confidentiality_release_signed"]
        );
        let legacy = json!({ "dsgvo_signed": true, "confidentiality_release_signed": true });
        assert_eq!(
            manual_document_bound_changes(
                &legacy,
                &json!({ "confidentiality_release_signed": false })
            ),
            vec!["confidentiality_release_signed"]
        );
        // The stored value re-sent, a key left out, the other items: no change.
        assert!(manual_document_bound_changes(&legacy, &legacy).is_empty());
        assert!(
            manual_document_bound_changes(
                &fresh,
                &json!({ "dsgvo_signed": false, "confidentiality_release_signed": false })
            )
            .is_empty()
        );
        assert!(
            manual_document_bound_changes(
                &fresh,
                &json!({ "identity_verified": true, "compliance_completed": true })
            )
            .is_empty()
        );
        // The merge never carries them.
        let patch = without_document_bound_items(json!({
            "dsgvo_signed": false, "confidentiality_release_signed": false,
            "identity_verified": true, "contract_status": "sent", "notes": null
        }));
        assert_eq!(
            patch,
            json!({ "identity_verified": true, "contract_status": "sent", "notes": null })
        );
    }

    #[test]
    fn a_revoked_consent_stays_active_until_a_new_signature_sets_the_item() {
        use super::{active_consent_revocations, consent_revocation_reason};
        // Revoked in the evening of 11.10.2026 UTC: the Berlin day is the 12th.
        let revoked = json!({
            "dsgvo_signed": false,
            "dsgvo_revoked_at": "2026-10-11T22:30:00+00:00",
            "confidentiality_release_signed": true,
        });
        let active = active_consent_revocations(&revoked);
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].0.key, "dsgvo_signed");
        assert_eq!(
            consent_revocation_reason(active[0].0, active[0].1),
            "DSGVO consent was revoked on 12.10.2026"
        );
        // Set again (a consent signed later, or a conversion): over.
        let signed_again = json!({
            "dsgvo_signed": true,
            "dsgvo_revoked_at": "2026-10-11T22:30:00+00:00",
        });
        assert!(active_consent_revocations(&signed_again).is_empty());
        assert!(active_consent_revocations(&json!({})).is_empty());
        let both = json!({
            "dsgvo_revoked_at": "2026-10-12T08:00:00Z",
            "confidentiality_release_revoked_at": "2026-10-12T08:00:00Z",
        });
        let active = active_consent_revocations(&both);
        assert_eq!(active.len(), 2);
        assert_eq!(
            consent_revocation_reason(active[1].0, active[1].1),
            "Medical confidentiality release was revoked on 12.10.2026"
        );
    }
}

/// A legal-status item that follows signed documents only (owner decisions
/// 2026-10-11 "signed only with proof" and 2026-10-12): the key in
/// `legal_status`, the compliance kind of the document that sets it and the
/// template the card offers when the patient has no such document yet.
/// `record_document_signature_tx` sets the key when a paper-signature scan, a
/// QES or a signed upload of the kind is recorded; staff cannot change it on
/// the card, whatever their role. Revoking the matching consent in the
/// register (`consent_type`, Widerruf) unticks it and records when
/// (`revoked_key`); only a consent signed after that sets it again (owner
/// decision 2026-10-12).
pub(crate) struct DocumentBoundLegalItem {
    pub(crate) key: &'static str,
    pub(crate) compliance_kind: &'static str,
    pub(crate) template_id: &'static str,
    pub(crate) consent_type: &'static str,
    pub(crate) revoked_key: &'static str,
    /// The re-check's blocking reason while the consent stays revoked.
    revoked_reason: &'static str,
}

pub(crate) static DOCUMENT_BOUND_LEGAL_ITEMS: [DocumentBoundLegalItem; 2] = [
    DocumentBoundLegalItem {
        key: "dsgvo_signed",
        compliance_kind: "dsgvo",
        template_id: "privacy_consents",
        consent_type: "dsgvo_data_transfer",
        revoked_key: "dsgvo_revoked_at",
        revoked_reason: "DSGVO consent was revoked on",
    },
    DocumentBoundLegalItem {
        key: "confidentiality_release_signed",
        compliance_kind: "confidentiality_release",
        template_id: "confidentiality_release",
        consent_type: "schweigepflicht_release",
        revoked_key: "confidentiality_release_revoked_at",
        revoked_reason: "Medical confidentiality release was revoked on",
    },
];

/// Revoking DSGVO consent (`dsgvo_data_transfer`) or the confidentiality
/// release (`schweigepflicht_release`) in the consent register unticks the
/// matching legal-status item and records when (owner decision 2026-10-12):
/// new orders stay blocked until a consent signed after that exists. Nothing
/// is sent to anyone. Returns the unticked keys.
pub(crate) async fn withdraw_document_bound_items<'e, E>(
    executor: E,
    patient_id: Uuid,
    consent_types: &[&str],
    revoked_at: chrono::DateTime<chrono::Utc>,
) -> Result<Vec<&'static str>, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let mut patch = Map::new();
    let mut withdrawn = Vec::new();
    for item in DOCUMENT_BOUND_LEGAL_ITEMS
        .iter()
        .filter(|item| consent_types.contains(&item.consent_type))
    {
        patch.insert(item.key.to_string(), Value::Bool(false));
        patch.insert(
            item.revoked_key.to_string(),
            Value::String(revoked_at.to_rfc3339()),
        );
        withdrawn.push(item.key);
    }
    if withdrawn.is_empty() {
        return Ok(withdrawn);
    }
    // "Compliance completed" rests on these consents: a revocation switches
    // it off and records why, for the card (QA 2026-10-12 B2-13). Staff tick
    // it again once a consent signed after the revocation exists.
    sqlx::query(
        r#"UPDATE patients
           SET legal_status = COALESCE(legal_status, '{}'::jsonb) || $2
                   || CASE WHEN COALESCE(legal_status, '{}'::jsonb)->'compliance_completed'
                                = 'true'::jsonb
                           THEN jsonb_build_object(
                                    'compliance_completed', false,
                                    'compliance_reopened_at', $3::text,
                                    'compliance_reopened_reason', 'consent_revoked',
                                    'compliance_reopened_items', $4::jsonb)
                           ELSE '{}'::jsonb END,
               updated_at = now()
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .bind(Value::Object(patch))
    .bind(revoked_at.to_rfc3339())
    .bind(json!(withdrawn))
    .execute(executor)
    .await?;
    Ok(withdrawn)
}

/// 409 for ticking "compliance completed" while a consent it rests on is
/// revoked and not signed again (QA 2026-10-12 B2-13).
fn compliance_requires_active_consents(items: &[&str]) -> axum::response::Response {
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": "compliance_requires_active_consents",
            "message": "Compliance can be completed only once the revoked consent is signed again",
            "items": items,
        })),
    )
        .into_response()
}

/// The document-bound consents the patient revoked and has not signed again:
/// the item and when it was revoked. A revocation stays active until a consent
/// signed after it sets the item again (and clears `revoked_key`).
fn active_consent_revocations(
    legal_status: &Value,
) -> Vec<(
    &'static DocumentBoundLegalItem,
    chrono::DateTime<chrono::Utc>,
)> {
    DOCUMENT_BOUND_LEGAL_ITEMS
        .iter()
        .filter(|item| legal_status.get(item.key).and_then(Value::as_bool) != Some(true))
        .filter_map(|item| {
            legal_status
                .get(item.revoked_key)
                .and_then(Value::as_str)
                .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok())
                .map(|value| (item, value.with_timezone(&chrono::Utc)))
        })
        .collect()
}

/// "DSGVO consent was revoked on 12.10.2026" (the Berlin day); the UI
/// translates it (`orders/model/blocking-reasons.ts`).
fn consent_revocation_reason(
    item: &DocumentBoundLegalItem,
    revoked_at: chrono::DateTime<chrono::Utc>,
) -> String {
    format!(
        "{} {}",
        item.revoked_reason,
        crate::app_time::date_of(revoked_at).format("%d.%m.%Y")
    )
}

/// The document-bound items a legal-status patch would change by hand: a key
/// sent with a value other than the stored one (a missing stored flag is
/// `false`). Re-sending the stored value, as an older profile editor does with
/// every save, changes nothing and is accepted; a key left out keeps the
/// stored value.
pub(crate) fn manual_document_bound_changes(stored: &Value, sent: &Value) -> Vec<&'static str> {
    DOCUMENT_BOUND_LEGAL_ITEMS
        .iter()
        .filter(|item| {
            sent.get(item.key)
                .and_then(Value::as_bool)
                .is_some_and(|flag| {
                    stored
                        .get(item.key)
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                        != flag
                })
        })
        .map(|item| item.key)
        .collect()
}

/// The refusal of [`manual_document_bound_changes`], for every role.
fn legal_status_requires_signed_document(items: &[&str]) -> axum::response::Response {
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": "legal_status_requires_signed_document",
            "message": "DSGVO consent and the confidentiality release are set only by a signed document (paper-signature scan or electronic signature), not by hand",
            "items": items,
        })),
    )
        .into_response()
}

/// A normalized legal-status patch without the document-bound items: the
/// merge keeps what the signed documents set.
fn without_document_bound_items(mut value: Value) -> Value {
    if let Value::Object(map) = &mut value {
        for item in &DOCUMENT_BOUND_LEGAL_ITEMS {
            map.remove(item.key);
        }
    }
    value
}

/// What the card shows for the document-bound legal-status items, keyed by
/// compliance kind: the stored flag (`set`), the signed document that carries
/// it, the newest document of the kind still to be signed (the target of
/// "Подписано на бумаге") and the template to generate when there is none.
/// `state`: `signed` — the flag and a current signed document; `manual` —
/// the flag without a current signed document (ticked by hand before
/// 2026-10-12, or its signed document archived since): it keeps counting for
/// the gates, the card flags it; `revoked` — unticked by a revoked consent
/// (`revoked_at`), new orders wait for a consent signed after it; `missing` —
/// not set.
async fn load_legal_status_evidence(
    state: &AppState,
    patient_id: Uuid,
    legal_status: &Value,
) -> Result<Value, axum::response::Response> {
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, %patient_id, "load legal status evidence");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient legal status",
        )
    };
    let kinds = DOCUMENT_BOUND_LEGAL_ITEMS
        .iter()
        .map(|item| item.compliance_kind.to_string())
        .collect::<Vec<_>>();
    // Newest first; a signed Einverständniserklärung for a minor carries both
    // items (`legal_status_kinds_of_signed_document`).
    let signed_rows = sqlx::query(
        r#"SELECT d.compliance_kind, d.generated_template_id, d.art,
                  d.id, d.document_number, d.signed_at,
                  COALESCE(NULLIF(btrim(d.auto_name), ''), d.original_filename, 'Document') AS name,
                  CASE WHEN d.ursprung = 'paper_signature' THEN 'paper_signature'
                       WHEN d.signed_by IS NULL THEN 'electronic_signature'
                       ELSE 'signed_document' END AS source
           FROM documents d
           WHERE d.patient_id = $1
             AND d.compliance_kind = ANY($2)
             AND d.signed_at IS NOT NULL
             -- The signed version stays in force while its new version waits
             -- for the signature (fix-98).
             AND (d.status = 'active' OR document_signed_predecessor_in_force(d.id))
             AND d.file_deleted_at IS NULL
           ORDER BY d.signed_at DESC, d.created_at DESC
           LIMIT 200"#,
    )
    .bind(patient_id)
    .bind(&kinds)
    .fetch_all(&state.db)
    .await
    .map_err(failed)?;
    // The current version of an unsigned, non-archived document; its kind
    // follows its template or type as when it is signed.
    let unsigned_rows = sqlx::query(
        r#"SELECT d.id, d.document_number, d.generated_template_id, d.art,
                  COALESCE(NULLIF(btrim(d.auto_name), ''), d.original_filename, 'Document') AS name,
                  EXISTS(
                      SELECT 1 FROM document_signature_requests request
                      WHERE request.status IN ('submitting', 'submission_unknown', 'pending')
                        AND (request.source_document_id = d.id
                             OR EXISTS(SELECT 1 FROM document_signature_members member
                                       WHERE member.request_id = request.id
                                         AND member.document_id = d.id))
                  ) AS signature_pending
           FROM documents d
           WHERE d.patient_id = $1
             AND d.signed_at IS NULL
             AND d.status <> 'archived'
             AND d.file_deleted_at IS NULL
             AND COALESCE(d.is_medical, false) = false
             AND NOT EXISTS (
                 SELECT 1 FROM documents newer WHERE newer.replaces_document_id = d.id
             )
           ORDER BY d.created_at DESC, d.id DESC
           LIMIT 500"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await
    .map_err(failed)?;

    let covers = |row: &PgRow, compliance_kind: Option<&str>, item: &DocumentBoundLegalItem| {
        let template = row
            .try_get::<Option<String>, _>("generated_template_id")
            .ok()
            .flatten();
        let art = row.try_get::<String, _>("art").unwrap_or_default();
        compliance_kind.is_some_and(|kind| {
            super::documents::legal_status_kinds_of_signed_document(kind, template.as_deref(), &art)
                .contains(&item.compliance_kind)
        })
    };
    let revocations = active_consent_revocations(legal_status);

    let mut evidence = serde_json::Map::new();
    for item in &DOCUMENT_BOUND_LEGAL_ITEMS {
        let set = legal_status
            .get(item.key)
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let revoked_at = revocations
            .iter()
            .find(|(revoked, _)| revoked.key == item.key)
            .map(|(_, at)| *at);
        let signed_document = signed_rows
            .iter()
            .find(|row| {
                let kind = row
                    .try_get::<Option<String>, _>("compliance_kind")
                    .ok()
                    .flatten();
                covers(row, kind.as_deref(), item)
            })
            .map(|row| {
                json!({
                    "id": row.try_get::<Uuid, _>("id").ok(),
                    "document_number": row.try_get::<Option<String>, _>("document_number").ok().flatten(),
                    "name": row.try_get::<String, _>("name").unwrap_or_default(),
                    "signed_at": row
                        .try_get::<chrono::DateTime<chrono::Utc>, _>("signed_at")
                        .ok()
                        .map(|value| value.to_rfc3339()),
                    "source": row.try_get::<String, _>("source").unwrap_or_default(),
                })
            });
        let pending_document = unsigned_rows
            .iter()
            .find(|row| {
                let template = row
                    .try_get::<Option<String>, _>("generated_template_id")
                    .ok()
                    .flatten();
                let art = row.try_get::<String, _>("art").unwrap_or_default();
                let kind = super::documents::compliance_kind_for_signed_document(
                    template.as_deref(),
                    &art,
                );
                covers(row, kind, item)
            })
            .map(|row| {
                json!({
                    "id": row.try_get::<Uuid, _>("id").ok(),
                    "document_number": row.try_get::<Option<String>, _>("document_number").ok().flatten(),
                    "name": row.try_get::<String, _>("name").unwrap_or_default(),
                    "generated_template_id": row.try_get::<Option<String>, _>("generated_template_id").ok().flatten(),
                    "signature_pending": row.try_get::<bool, _>("signature_pending").unwrap_or(false),
                })
            });
        // A revoked consent shows the document it revoked only as history.
        let state_label = match (set, signed_document.is_some(), revoked_at.is_some()) {
            (true, true, _) => "signed",
            (true, false, _) => "manual",
            (false, _, true) => "revoked",
            (false, _, false) => "missing",
        };
        evidence.insert(
            item.compliance_kind.to_string(),
            json!({
                "key": item.key,
                "set": set,
                "state": state_label,
                "revoked_at": revoked_at.map(|value| value.to_rfc3339()),
                "signed_document": signed_document,
                "pending_document": pending_document,
                "template_id": item.template_id,
            }),
        );
    }
    Ok(Value::Object(evidence))
}

fn normalize_legal_status(value: Value) -> Result<Value, axum::response::Response> {
    let Value::Object(map) = value else {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "legal_status must be an object",
        ));
    };

    let dsgvo_signed = extract_bool_field(&map, "dsgvo_signed")?;
    let confidentiality_release_signed =
        extract_bool_field(&map, "confidentiality_release_signed")?;
    let identity_verified = extract_bool_field(&map, "identity_verified")?;
    let document_pack_complete = extract_bool_field(&map, "document_pack_complete")?;
    let compliance_completed = extract_bool_field(&map, "compliance_completed")?;
    let contract_status = extract_optional_string_field(&map, "contract_status", 100)?;
    let notes = extract_optional_string_field(&map, "notes", 2000)?;

    if let Some(ref status) = contract_status {
        match status.as_str() {
            "not_started" | "pending" | "sent" | "signed" | "expired" | "terminated" => {}
            _ => {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Invalid contract_status",
                ));
            }
        }
    }

    Ok(json!({
        "dsgvo_signed": dsgvo_signed,
        "confidentiality_release_signed": confidentiality_release_signed,
        "identity_verified": identity_verified,
        "document_pack_complete": document_pack_complete,
        "compliance_completed": compliance_completed,
        "contract_status": contract_status,
        "notes": notes,
    }))
}

#[allow(clippy::result_large_err)]
fn extract_bool_field(
    map: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<bool, axum::response::Response> {
    match map.get(key) {
        Some(Value::Bool(value)) => Ok(*value),
        Some(_) => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{key} must be a boolean"),
        )),
        None => Ok(false),
    }
}

#[allow(clippy::result_large_err)]
fn extract_optional_string_field(
    map: &serde_json::Map<String, Value>,
    key: &str,
    max_len: usize,
) -> Result<Option<String>, axum::response::Response> {
    match map.get(key) {
        Some(Value::String(value)) => {
            let trimmed = value.trim();
            if trimmed.len() > max_len {
                return Err(err(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    &format!("{key} too long"),
                ));
            }
            if trimmed.is_empty() {
                Ok(None)
            } else {
                Ok(Some(trimmed.to_string()))
            }
        }
        Some(Value::Null) | None => Ok(None),
        Some(_) => Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{key} must be a string"),
        )),
    }
}

async fn activate_patient_portal_account(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Json(body): Json<ActivatePatientPortalAccountRequest>,
) -> Result<(StatusCode, Json<Value>), axum::response::Response> {
    auth.require_capability(Capability::PatientsEdit)?;

    if !has_patient_edit_access(&state, &auth, patient_uuid).await? {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }

    let email = body.email.trim().to_lowercase();
    if !crate::email_address::is_valid_email(&email) {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid email"));
    }

    let patient = sqlx::query(
        r#"SELECT first_name, last_name, is_active, birth_date
           FROM patients
           WHERE id = $1"#,
    )
    .bind(patient_uuid)
    .fetch_optional(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(%error, patient_id = %patient_uuid, "load patient for portal activation");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to activate patient account",
        )
    })?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Patient not found"))?;

    if !patient.try_get::<bool, _>("is_active").unwrap_or(false) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Patient must be active before portal activation",
        ));
    }

    if super::leads::is_minor_on(
        patient
            .try_get::<Option<chrono::NaiveDate>, _>("birth_date")
            .ok()
            .flatten(),
        crate::app_time::today(),
    ) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "A minor gets no own login; the parents use their account",
        ));
    }

    // A patient account needs no service package (owner 2026-12-13).
    let first_name = patient
        .try_get::<String, _>("first_name")
        .unwrap_or_default();
    let last_name = patient
        .try_get::<String, _>("last_name")
        .unwrap_or_default();
    let patient_name = format!("{first_name} {last_name}").trim().to_string();
    let mut tx = state.db.begin().await.map_err(|error| {
        tracing::error!(%error, patient_id = %patient_uuid, "begin patient portal activation");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to activate patient account",
        )
    })?;

    let linked_accounts = sqlx::query(
        r#"SELECT u.id
           FROM patient_assignments assignment
           JOIN users u ON u.id = assignment.user_id
           WHERE assignment.patient_id = $1
             AND assignment.revoked_at IS NULL
             AND assignment.source <> 'lead_guardian'
             AND u.role = 'patient'
           ORDER BY assignment.assigned_at DESC
           LIMIT 2"#,
    )
    .bind(patient_uuid)
    .fetch_all(&mut *tx)
    .await
    .map_err(|error| {
        tracing::error!(%error, patient_id = %patient_uuid, "inspect linked patient portal account");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to activate patient account",
        )
    })?;

    if linked_accounts.len() > 1 {
        return Err(err(
            StatusCode::CONFLICT,
            "Patient is linked to multiple portal accounts",
        ));
    }

    let reusable_guardian = if linked_accounts.is_empty() {
        super::lead_portal_account::reusable_guardian_scoped_in_tx(
            &mut tx,
            &email,
            &patient_name,
            patient
                .try_get::<Option<chrono::NaiveDate>, _>("birth_date")
                .ok()
                .flatten(),
            None,
            Some(patient_uuid),
            true,
        )
        .await
        .map_err(|error| {
            tracing::error!(%error,"check guardian account identity");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to activate patient account",
            )
        })?
    } else {
        None
    };
    let converted_request_login: Option<(Uuid, Uuid)> = if linked_accounts.is_empty()
        && reusable_guardian.is_none()
    {
        sqlx::query_as(
            r#"SELECT l.id AS lead_id, u.id AS user_id
               FROM leads l
               JOIN users u ON u.id = l.portal_user_id AND u.role = 'patient'
               WHERE l.converted_patient_id = $1
                 AND lower(btrim(u.email)) = $2
                 AND NOT EXISTS (
                     SELECT 1 FROM lead_portal_access a
                     WHERE a.user_id = u.id AND a.kind = 'guardian'
                 )
                 AND NOT EXISTS (
                     SELECT 1 FROM patient_assignments pa
                     WHERE pa.user_id = u.id AND pa.patient_id <> $1 AND pa.revoked_at IS NULL
                 )
               ORDER BY l.created_at DESC, l.id DESC
               LIMIT 1
               FOR UPDATE OF u"#,
        )
        .bind(patient_uuid)
        .bind(&email)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| {
            tracing::error!(%error, patient_id = %patient_uuid, "find converted lead login during portal activation");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to activate patient account",
            )
        })?
    } else {
        None
    };
    let reused = reusable_guardian.is_some();
    let password_hash = if reused {
        None
    } else {
        let supplied = body.password.as_deref().ok_or_else(|| {
            err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Password is required for a new account or a password reset",
            )
        })?;
        crate::auth::password_policy::validate_password_policy(supplied)
            .map_err(|message| err(StatusCode::UNPROCESSABLE_ENTITY, message))?;
        Some(
            password::hash_password_async(supplied.to_string())
                .await
                .map_err(|error| {
                    tracing::error!(%error,"hash patient portal password");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to activate patient account",
                    )
                })?,
        )
    };
    let mut created = false;
    let user_id = if let Some(linked) = linked_accounts.first() {
        let linked_user_id = linked.try_get::<Uuid, _>("id").map_err(|error| {
            tracing::error!(%error, patient_id = %patient_uuid, "decode linked portal account");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to activate patient account",
            )
        })?;
        // Enforce centralized credential-management scope across ALL active
        // patients reachable by this login (CAB-02).
        super::lead_portal_account::require_credential_management_scope(
            &state,
            &auth,
            linked_user_id,
            Some(patient_uuid),
        )
        .await?;
        let conflicting_owner = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM users WHERE lower(trim(email)) = $1 AND id <> $2 LIMIT 1",
        )
        .bind(&email)
        .bind(linked_user_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| {
            tracing::error!(%error, patient_id = %patient_uuid, "check portal email ownership");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to activate patient account",
            )
        })?;
        if conflicting_owner.is_some() {
            return Err(err(StatusCode::CONFLICT, "Email already exists"));
        }
        linked_user_id
    } else if let Some(ref guardian) = reusable_guardian {
        guardian.user_id
    } else if let Some((_, converted_user_id)) = converted_request_login {
        converted_user_id
    } else if let Some(owner) = super::lead_portal_account::email_owner(&mut *tx, &email, None)
        .await
        .map_err(|error| {
            tracing::error!(%error,"inspect patient account owner");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to activate patient account",
            )
        })?
    {
        drop(tx);
        return Err(super::lead_portal_account::email_taken_response_for_caller(
            &state, &auth, owner,
        )
        .await);
    } else {
        created = true;
        sqlx::query_scalar::<_, Uuid>(
            r#"INSERT INTO users (email, password_hash, name, role, is_active)
               VALUES ($1, $2, $3, 'patient', true)
               RETURNING id"#,
        )
        .bind(&email)
        .bind(&password_hash)
        .bind(&patient_name)
        .fetch_one(&mut *tx)
        .await
        .map_err(|error| {
            tracing::error!(%error, patient_id = %patient_uuid, "create patient portal account");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to activate patient account",
            )
        })?
    };

    if !created && !reused {
        sqlx::query(
            r#"UPDATE users
               SET email = $2,
                   name = $3,
                   password_history = COALESCE(password_history, '[]'::jsonb)
                                      || jsonb_build_array(password_hash),
                   password_hash = $4,
                   password_changed_at = now(),
                   password_reset_required = false,
                   failed_login_attempts = 0,
                   locked_until = NULL,
                   is_active = true,
                   updated_at = now()
               WHERE id = $1"#,
        )
        .bind(user_id)
        .bind(&email)
        .bind(&patient_name)
        .bind(&password_hash)
        .execute(&mut *tx)
        .await
        .map_err(|error| {
            tracing::error!(%error, patient_id = %patient_uuid, user_id = %user_id, "reactivate patient portal account");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to activate patient account",
            )
        })?;
    }

    sqlx::query(
        r#"INSERT INTO patient_assignments (patient_id, user_id, assigned_by)
           VALUES ($1, $2, $3)
           ON CONFLICT (patient_id, user_id)
           DO UPDATE SET revoked_at = NULL, assigned_by = $3, assigned_at = now(), source = 'manual'"#,
    )
    .bind(patient_uuid)
    .bind(user_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| {
        tracing::error!(%error, patient_id = %patient_uuid, user_id = %user_id, "link patient portal account");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to activate patient account",
        )
    })?;

    sqlx::query("UPDATE patients SET email = $2, updated_at = now() WHERE id = $1")
        .bind(patient_uuid)
        .bind(&email)
        .execute(&mut *tx)
        .await
        .map_err(|error| {
            tracing::error!(%error, patient_id = %patient_uuid, "sync patient portal email");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to activate patient account",
            )
        })?;

    if !reused {
        sqlx::query(
        "UPDATE pending_logins SET status = 'rejected', resolved_at = now()
         WHERE user_id = $1 AND status IN ('pending', 'approved')",
    )
    .bind(user_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| {
        tracing::error!(%error, patient_id = %patient_uuid, user_id = %user_id, "reject pending logins during portal activation");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to activate patient account",
        )
    })?;
    }
    if let Some((lead_id, _)) = converted_request_login {
        sqlx::query(
            "UPDATE consent_records SET patient_id = $2 WHERE lead_id = $1 AND patient_id IS NULL",
        )
        .bind(lead_id)
        .bind(patient_uuid)
        .execute(&mut *tx)
        .await
        .map_err(|error| {
            tracing::error!(%error, patient_id = %patient_uuid, %lead_id, "link converted lead consents");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to activate patient account",
            )
        })?;
        // The sign-in e-mails stay on the lead: a row names one subject
        // (`portal_login_emails_one_subject`), and the patient's readers and the
        // erasure reach them through the converted lead.
        audit::write_in_transaction(
            &mut tx,
            &audit::domain_event(
                "link_request_login_to_patient",
                Some(auth.user_id),
                "patient",
                Some(patient_uuid),
                json!({
                    "portal_user_id": user_id,
                    "lead_id": lead_id,
                    "reason": "patient_of_age",
                }),
            ),
        )
        .await
        .map_err(|error| {
            tracing::error!(%error, patient_id = %patient_uuid, "audit converted request login");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to activate patient account",
            )
        })?;
    }
    if let Some(guardian) = reusable_guardian {
        if guardian.deactivated_by_coming_of_age {
            sqlx::query(
                "UPDATE users SET is_active = true, updated_at = now()
                 WHERE id = $1 AND role = 'patient' AND NOT is_active",
            )
            .bind(user_id)
            .execute(&mut *tx)
            .await
            .map_err(|error| {
                tracing::error!(%error, patient_id = %patient_uuid, user_id = %user_id, "reactivate coming-of-age guardian login");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to activate patient account",
                )
            })?;
            audit::write_in_transaction(
                &mut tx,
                &audit::domain_event(
                    "reactivate_guardian_for_own_patient",
                    Some(auth.user_id),
                    "patient",
                    Some(patient_uuid),
                    json!({
                        "portal_user_id": user_id,
                        "deactivated_reason": crate::services::coming_of_age::REVOKE_REASON,
                        "password_changed": false,
                    }),
                ),
            )
            .await
            .map_err(|error| {
                tracing::error!(%error, "audit guardian reactivation");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to activate patient account",
                )
            })?;
        }
        super::lead_portal_account::link_guardian_relationships_in_tx(
            &mut tx,
            user_id,
            patient_uuid,
            auth.user_id,
        )
        .await
        .map_err(|error| {
            tracing::error!(%error,"link guardian relationships");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to activate patient account",
            )
        })?;
        audit::write_in_transaction(&mut tx,&audit::domain_event("reuse_guardian_for_own_patient",Some(auth.user_id),"patient",Some(patient_uuid),json!({"portal_user_id":user_id,"password_changed":false,"child_access_preserved":true}))).await.map_err(|error| { tracing::error!(%error,"audit guardian reuse"); err(StatusCode::INTERNAL_SERVER_ERROR,"Failed to activate patient account") })?;
    }
    super::lead_portal_account::share_released_documents_in_tx(
        &mut tx,
        patient_uuid,
        auth.user_id,
    )
    .await
    .map_err(|error| {
        tracing::error!(%error, patient_id = %patient_uuid, "share released documents with the portal login");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to activate patient account",
        )
    })?;
    if !created && !reused {
        crate::auth::tokens::revoke_all_families_in_tx(
            &mut tx,
            user_id,
            "patient_account_activated",
        )
        .await
        .map_err(|error| {
            tracing::error!(%error, patient_id = %patient_uuid, user_id = %user_id, "revoke sessions during portal activation");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to activate patient account",
            )
        })?;
    }
    tx.commit().await.map_err(|error| {
        tracing::error!(%error, patient_id = %patient_uuid, user_id = %user_id, "commit patient portal activation");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to activate patient account",
        )
    })?;

    state.audit_sender.try_send(audit::domain_event(
        "activate_patient_portal_account",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "portal_user_id": user_id,
            "email": email,
            "created": created,
            "reused": reused,
            "password_changed": !reused,
        }),
    ));
    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.portal_account_activated",
        patient_uuid,
        json!({ "portal_user_id": user_id, "created": created }),
    )
    .await;

    Ok((
        if created {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
        Json(json!({
            "user_id": user_id,
            "email": email,
            "name": patient_name,
            "role": "patient",
            "is_active": true,
            "created": created,
            "reused": reused,
            "password_changed": !reused,
        })),
    ))
}

async fn list_assignments(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> impl IntoResponse {
    // The CEO assistant reads the curators read-only (owner decision
    // 2026-10-11); assigning and revoking stay with CEO and patient manager.
    auth.require_any_role(&[
        Role::Ceo,
        Role::CeoAssistant,
        Role::PatientManager,
        Role::TeamleadInterpreter,
        Role::Interpreter,
        Role::Concierge,
    ])?;

    if !has_patient_access(&state, &auth, patient_uuid).await? && auth.role != Role::Ceo {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }

    let can_view_staff_emails = auth.can(Capability::UsersView);
    // Portal accounts stay in the list (the card reads the patient's own
    // login from it), but their e-mail follows the patient `email` field
    // policy so it cannot leak around `field_access_policies`.
    let policies = load_patient_field_policies(&state, &auth).await?;
    let can_view_portal_emails = matches!(
        field_access(&policies, "email", auth.role.has_full_access()),
        Some(FieldAccess::Visible)
    );
    let rows = sqlx::query(
        r#"SELECT pa.user_id, pa.assigned_at, pa.revoked_at, pa.source,
                  u.name AS user_name, u.email AS user_email, u.role AS user_role, u.is_active,
                  pa.assigned_by, assigned_by_user.name AS assigned_by_name
           FROM patient_assignments pa
           JOIN users u ON u.id = pa.user_id
           LEFT JOIN users assigned_by_user ON assigned_by_user.id = pa.assigned_by
           WHERE pa.patient_id = $1
           ORDER BY pa.revoked_at NULLS FIRST, pa.assigned_at DESC"#,
    )
    .bind(patient_uuid)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to list assignments");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to list patient assignments",
        )
    })?;

    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let row_user_id = row
            .try_get::<Uuid, _>("user_id")
            .unwrap_or_else(|_| Uuid::nil());
        let portal_row = row
            .try_get::<String, _>("user_role")
            .is_ok_and(|role| role == "patient");
        let email_visible = if portal_row {
            can_view_portal_emails
        } else {
            can_view_staff_emails
        };
        let user_email = if email_visible || row_user_id == auth.user_id {
            row.try_get::<String, _>("user_email").unwrap_or_default()
        } else {
            String::new()
        };
        items.push(serde_json::json!({
            "user_id": row_user_id,
            "user_name": row.try_get::<String, _>("user_name").unwrap_or_default(),
            "user_email": user_email,
            "user_role": row.try_get::<String, _>("user_role").unwrap_or_default(),
            "user_active": row.try_get::<bool, _>("is_active").unwrap_or(false),
            "source": row.try_get::<String, _>("source").unwrap_or_else(|_| "manual".to_string()),
            "assigned_by": row.try_get::<Uuid, _>("assigned_by").unwrap_or_else(|_| Uuid::nil()),
            "assigned_by_name": row.try_get::<Option<String>, _>("assigned_by_name").unwrap_or_default(),
            "assigned_at": row
                .try_get::<chrono::DateTime<chrono::Utc>, _>("assigned_at")
                .map(|value| value.to_rfc3339())
                .unwrap_or_default(),
            "revoked_at": row
                .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("revoked_at")
                .unwrap_or_default()
                .map(|value| value.to_rfc3339()),
        }));
    }

    Ok(Json(items))
}

async fn list_patient_cases(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> Result<Json<Vec<Value>>, axum::response::Response> {
    auth.require_any_role(&[
        Role::Ceo,
        Role::CeoAssistant,
        Role::PatientManager,
        Role::Billing,
        Role::TeamleadInterpreter,
        Role::Interpreter,
    ])?;
    ensure_patient_visible(&state, &auth, patient_uuid).await?;
    // The main request reason is the case's anamnesis, part of the clinical
    // record: billing (no `patients.medical.view`) and the interpreter do not
    // read it. The case number, status and manager stay, orders and invoices
    // refer to them.
    let can_view_medical = can_read_clinical_record(&auth);

    let rows = sqlx::query(
        r#"SELECT c.id, c.case_id, c.status, c.hauptanfragegrund, c.created_at,
                  c.updated_at, c.zuweiser, m.name AS manager_name
           FROM cases c
           LEFT JOIN users m ON m.id = c.manager_id
           WHERE c.patient_id = $1
           ORDER BY c.created_at DESC"#,
    )
    .bind(patient_uuid)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to list patient cases");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to list patient cases",
        )
    })?;

    let items = rows
        .into_iter()
        .map(|row| {
            serde_json::json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                "case_id": row.try_get::<String, _>("case_id").unwrap_or_default(),
                "status": row.try_get::<String, _>("status").unwrap_or_default(),
                "hauptanfragegrund": if can_view_medical { row.try_get::<Option<String>, _>("hauptanfragegrund").unwrap_or_default() } else { None },
                "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                "updated_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("updated_at").map(|value| value.to_rfc3339()).ok(),
                "zuweiser": row.try_get::<Option<String>, _>("zuweiser").unwrap_or_default(),
                "manager_name": row.try_get::<Option<String>, _>("manager_name").unwrap_or_default(),
            })
        })
        .collect::<Vec<_>>();

    Ok(Json(items))
}

async fn list_patient_orders(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> Result<Json<Vec<Value>>, axum::response::Response> {
    // The interpreter works on its own appointments only; the patient's
    // orders (and their totals) are not part of that scope. The CEO
    // assistant reads them read-only, as `/orders?patient_id=` (owner
    // decision 2026-10-11).
    auth.require_any_role(&[
        Role::Ceo,
        Role::CeoAssistant,
        Role::PatientManager,
        Role::Billing,
        Role::TeamleadInterpreter,
    ])?;
    ensure_patient_visible(&state, &auth, patient_uuid).await?;
    // The team lead reads an order as `/orders/{id}` answers it: no needs
    // description, amounts or signature state (QA 2026-11-01 E3).
    let scoped = crate::routes::orders::OrderReadScope::for_role(auth.role).is_scoped();

    let rows = sqlx::query(
        r#"SELECT id, order_number, phase, status, intake_state,
                  CASE WHEN EXISTS(SELECT 1 FROM leads l WHERE l.id=orders.source_lead_id AND l.repeat_patient_id=$1) THEN source_lead_id END AS repeat_lead_id, needs_description, created_at,
                  COALESCE(order_service_total_gross(id), total_estimated) AS total_estimated,
                  total_actual, currency, date_from, date_to,
                  signed_patient, signed_agency, signed_at
           FROM orders
           WHERE patient_id = $1
             AND NOT (intake_state = 'draft' AND status = 'cancelled')
           ORDER BY created_at DESC"#,
    )
    .bind(patient_uuid)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to list patient orders");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to list patient orders",
        )
    })?;

    let items = rows
        .into_iter()
        .map(|row| {
            let mut item = serde_json::json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                "order_number": row.try_get::<String, _>("order_number").unwrap_or_default(),
                "repeat_lead_id": row.try_get::<Option<Uuid>,_>("repeat_lead_id").unwrap_or_default(),
                "intake_state": row.try_get::<String, _>("intake_state").unwrap_or_else(|_| "legacy".into()),
                "phase": row.try_get::<String, _>("phase").unwrap_or_default(),
                "status": row.try_get::<String, _>("status").unwrap_or_default(),
                "needs_description": row.try_get::<Option<String>, _>("needs_description").unwrap_or_default(),
                "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                "total_estimated": row.try_get::<Option<rust_decimal::Decimal>, _>("total_estimated").unwrap_or_default(),
                "total_actual": row.try_get::<Option<rust_decimal::Decimal>, _>("total_actual").unwrap_or_default(),
                "currency": row.try_get::<Option<String>, _>("currency").unwrap_or_default(),
                "date_from": row.try_get::<Option<chrono::NaiveDate>, _>("date_from").unwrap_or_default(),
                "date_to": row.try_get::<Option<chrono::NaiveDate>, _>("date_to").unwrap_or_default(),
                "signed_patient": row.try_get::<bool, _>("signed_patient").unwrap_or(false),
                "signed_agency": row.try_get::<bool, _>("signed_agency").unwrap_or(false),
                "signed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("signed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            });
            if scoped {
                item["read_scope"] = json!("interpreter_team");
                for field in [
                    "repeat_lead_id",
                    "needs_description",
                    "total_estimated",
                    "total_actual",
                    "signed_at",
                ] {
                    item[field] = Value::Null;
                }
                item["signed_patient"] = json!(false);
                item["signed_agency"] = json!(false);
            }
            item
        })
        .collect::<Vec<_>>();

    Ok(Json(items))
}

async fn list_patient_appointments(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> Result<Json<Vec<Value>>, axum::response::Response> {
    // The concierge reads the appointments of a visible patient in the patient
    // card (read-only here; its orders and timeline stay closed to the role).
    // Billing holds no `appointments.view`: it learns about medical visits
    // from the billing handoff (task), not from the patient's calendar, the
    // same as `/appointments` answers it 403. The CEO assistant reads them
    // read-only, as `/appointments?patient_id=` (owner decision 2026-10-11).
    auth.require_capability(Capability::AppointmentsView)?;
    auth.require_capability(Capability::AppointmentsView)?;
    ensure_patient_visible(&state, &auth, patient_uuid).await?;

    // A visible patient opens its calendar only for roles whose appointment
    // scope follows the patient; an interpreter linked to the patient through
    // one booking still sees only the visits it runs or owns.
    let scope = crate::access::AppointmentScope::for_role(auth.role);
    let rows = sqlx::query(
        r#"SELECT a.id, a.title, a.date, a.end_date, a.time_start, a.time_end, a.appointment_type, a.care_path_kind, a.status,
                  a.interpreter_id, a.interpreter_response,
                  a.order_id, o.order_number,
                  p.name AS provider_name,
                  d.name AS primary_doctor_name,
                  NULLIF(concat_ws(', ', NULLIF(btrim(d.name), ''), extra_doctors.additional_doctor_names), '') AS doctor_name,
                  COALESCE(extra_doctors.additional_doctors, '[]'::jsonb) AS additional_doctors
           FROM appointments a
           LEFT JOIN orders o ON o.id = a.order_id
           LEFT JOIN providers p ON p.id = a.provider_id
           LEFT JOIN provider_doctors d ON d.id = a.doctor_id
           LEFT JOIN LATERAL (
               SELECT jsonb_agg(
                          jsonb_build_object(
                              'provider_id', adp.provider_id,
                              'provider_name', adp_provider.name,
                              'doctor_id', adp.doctor_id,
                              'doctor_name', adp_doctor.name
                          )
                          ORDER BY adp.sort_order ASC, adp.created_at ASC, adp_doctor.name ASC
                      ) AS additional_doctors,
                      string_agg(
                          adp_doctor.name,
                          ', '
                          ORDER BY adp.sort_order ASC, adp.created_at ASC, adp_doctor.name ASC
                      ) AS additional_doctor_names
               FROM appointment_doctor_participants adp
               JOIN providers adp_provider ON adp_provider.id = adp.provider_id
               JOIN provider_doctors adp_doctor ON adp_doctor.id = adp.doctor_id
               WHERE adp.appointment_id = a.id
                 AND adp.doctor_id IS DISTINCT FROM a.doctor_id
           ) extra_doctors ON TRUE
           WHERE a.patient_id = $1
             AND (
                 $2::boolean
                 OR ($3::boolean AND a.interpreter_id = $5)
                 OR ($4::boolean AND a.owner_user_id = $5)
             )
           ORDER BY a.date DESC, a.time_start DESC NULLS LAST, a.created_at DESC"#,
    )
    .bind(patient_uuid)
    .bind(scope.all || scope.via_patient_assignment)
    .bind(scope.as_interpreter)
    .bind(scope.as_owner)
    .bind(auth.user_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to list patient appointments");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to list patient appointments",
        )
    })?;

    let items = rows
        .into_iter()
        .map(|row| {
            let appointment_type = row
                .try_get::<String, _>("appointment_type")
                .unwrap_or_default();
            // Same redaction as `/appointments`: medical slots stay blocked for the concierge.
            let blocked = super::appointments::is_blocked_slot(&auth, &appointment_type);
            serde_json::json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                "title": if blocked { "Blocked medical slot".to_string() } else { row.try_get::<String, _>("title").unwrap_or_default() },
                "date": row.try_get::<chrono::NaiveDate, _>("date").map(|value| value.to_string()).unwrap_or_default(),
                "time_start": row.try_get::<Option<chrono::NaiveTime>, _>("time_start").unwrap_or_default().map(|value| value.format("%H:%M").to_string()),
                "time_end": row.try_get::<Option<chrono::NaiveTime>, _>("time_end").unwrap_or_default().map(|value| value.format("%H:%M").to_string()),
                "end_date": row.try_get::<Option<chrono::NaiveDate>, _>("end_date").unwrap_or_default().map(|value| value.to_string()),
                "apt_type": appointment_type,
                "care_path_kind": if blocked { None } else { Some(row.try_get::<String, _>("care_path_kind").unwrap_or_else(|_| "regular".to_string())) },
                "status": row.try_get::<String, _>("status").unwrap_or_default(),
                "provider_name": if blocked { None } else { row.try_get::<Option<String>, _>("provider_name").unwrap_or_default() },
                "primary_doctor_name": if blocked { None } else { row.try_get::<Option<String>, _>("primary_doctor_name").unwrap_or_default() },
                "doctor_name": if blocked { None } else { row.try_get::<Option<String>, _>("doctor_name").unwrap_or_default() },
                "additional_doctors": if blocked { serde_json::json!([]) } else { row.try_get::<serde_json::Value, _>("additional_doctors").unwrap_or_else(|_| serde_json::json!([])) },
                "order_id": if blocked { None } else { row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default() },
                "order_number": if blocked { None } else { row.try_get::<Option<String>, _>("order_number").unwrap_or_default() },
                // The booked interpreter and their answer (the interpreter
                // reads its own answer per visit, owner 2026-11-28).
                "interpreter_id": if blocked { None } else { row.try_get::<Option<Uuid>, _>("interpreter_id").unwrap_or_default() },
                "interpreter_response": if blocked { None } else { row.try_get::<Option<String>, _>("interpreter_response").unwrap_or_default() },
                "is_blocked": blocked,
            })
        })
        .collect::<Vec<_>>();

    Ok(Json(items))
}

async fn list_patient_documents(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> Result<Json<Vec<Value>>, axum::response::Response> {
    // The CEO assistant reads the patient's documents here exactly as in
    // `GET /documents?patient_id=` (RBAC matrix row "CEO Assistant":
    // documents and scans "read only what is allowed"; owner decision
    // 2026-10-11): the same per-document rule below admits only what the
    // assistant may open — e.g. a medical document once it is released. This
    // endpoint only reads.
    auth.require_capability(Capability::DocumentsView)?;
    ensure_patient_visible(&state, &auth, patient_uuid).await?;
    let hide_medical_documents = auth.role == Role::Concierge;
    let document_view_acl =
        load_document_acl_candidates(&state, &auth, AccessCapability::View).await?;
    let document_assignment_set = load_assignment_set(&state, &auth).await?;

    let rows = sqlx::query(
        r#"SELECT d.id,
                  d.patient_id,
                  d.lead_id,
                  d.document_number,
                  d.generated_template_id,
                  d.order_id,
                  d.appointment_id,
                  (SELECT linked_appointment.interpreter_id
                     FROM appointments linked_appointment
                    WHERE linked_appointment.id = d.appointment_id) AS appointment_interpreter_id,
                  (SELECT linked_appointment.owner_user_id
                     FROM appointments linked_appointment
                    WHERE linked_appointment.id = d.appointment_id) AS appointment_owner_id,
                  d.version_root_document_id,
                  d.replaces_document_id,
                  d.version_number,
                  -- An order document made before the order's terms changed
                  -- needs a new version before it is signed (owner 2026-11-15).
                  document_terms_current(d.id) AS terms_current,
                  document_manual_version_locked(d.id) AS manual_version_locked,
                  d.file_size,
                  d.is_medical,
                  d.art,
                  d.compliance_kind,
                  d.visibility,
                  d.ursprung,
                  d.uploaded_by,
                  d.mime_type,
                  COALESCE(d.original_filename, d.auto_name, 'Document') AS filename,
                  d.auto_name,
                  COALESCE(d.category, d.art) AS category,
                  d.status,
                  d.document_direction,
                  d.document_variant,
                  d.document_language,
                  (SELECT COALESCE(
                       (SELECT latest.id FROM documents latest
                         WHERE COALESCE(latest.version_root_document_id, latest.id)
                               = COALESCE(src.version_root_document_id, src.id)
                         ORDER BY latest.version_number DESC LIMIT 1),
                       dt.document_id)
                    FROM document_translations dt
                    JOIN documents src ON src.id = dt.document_id
                    WHERE dt.translated_document_id = d.id
                    ORDER BY dt.created_at DESC LIMIT 1) AS translation_source_document_id,
                  d.access_category,
                  d.medical_specialty,
                  d.document_date,
                  d.source_person,
                  d.source_institution,
                  d.addressee_person,
                  d.addressee_institution,
                  d.financial_status,
                  d.payment_due_date,
                  d.payment_date,
                  d.payment_method,
                  d.valid_until,
                  u.name AS uploaded_by_name,
                  d.created_at,
                  EXISTS(
                    SELECT 1
                    FROM document_shares ds
                    WHERE ds.document_id = d.id
                      AND ds.shared_with_user_id = $3
                      AND ds.revoked_at IS NULL
                  ) AS shared_to_current,
                  EXISTS(
                    SELECT 1 FROM document_translation_requests assigned_request
                    WHERE assigned_request.document_id = d.id
                      AND assigned_request.assigned_to = $3
                      AND assigned_request.status IN ('pending', 'in_progress')
                  ) AS translation_assigned_to_current,
                  EXISTS(
                    SELECT 1 FROM document_translation_requests own_request
                    WHERE (own_request.document_id = d.id
                           OR own_request.translated_document_id = d.id)
                      AND own_request.assigned_to = $3
                      AND own_request.status IN ('pending', 'in_progress', 'completed')
                  ) AS own_translation_document,
                  EXISTS(
                    SELECT 1 FROM document_translation_requests team_request
                    WHERE team_request.document_id = d.id
                       OR team_request.translated_document_id = d.id
                  ) AS translation_request_document,
                  EXISTS(
                    SELECT 1
                    FROM document_signature_members consent_member
                    JOIN documents member_document ON member_document.id = consent_member.document_id
                    WHERE consent_member.result_document_id = d.id
                      AND (member_document.category = 'consent'
                           OR member_document.art IN ('confidentiality_release', 'privacy_consents',
                               'privacy_information', 'consent_data_release', 'consent', 'consent_form',
                               'gdpr_consent', 'einverstaendniserklaerung')
                           OR member_document.generated_template_id IN ('confidentiality_release',
                               'privacy_consents', 'privacy_information', 'consent_data_release_child',
                               'consent_data_release_single')
                           OR member_document.compliance_kind IN ('dsgvo', 'confidentiality_release'))
                  ) AS bundles_consent_document,
                  document_translates_consent(d.id) AS translates_consent_document,
                  document_translates_closed_paper(d.id) AS translates_closed_paper,
                  NOT EXISTS (
                    SELECT 1 FROM documents newer WHERE newer.replaces_document_id = d.id
                  ) AS is_latest_version,
                  d.signed_at,
                  document_signature_state(d.id) AS signature_state,
                  document_signature_sent_at(d.id) AS signature_sent_at
           FROM documents d
           LEFT JOIN users u ON u.id = d.uploaded_by
           WHERE d.patient_id = $1
             AND ($2::boolean = false OR COALESCE(d.is_medical, false) = false)
           -- Every version: the current one is the row, the earlier ones
           -- travel with it as `previous_versions` (fix-98).
           ORDER BY d.created_at DESC, d.version_number DESC"#,
    )
    .bind(patient_uuid)
    .bind(hide_medical_documents)
    .bind(auth.user_id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to list patient documents");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to list patient documents",
        )
    })?;

    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let document_id = row.try_get::<Uuid, _>("id").map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode patient document",
            )
        })?;
        let is_medical = row.try_get::<bool, _>("is_medical").unwrap_or(false);
        let decision =
            document_view_acl.decision(auth.role, document_id, AccessCapability::View, is_medical);
        let baseline_allowed = can_view_document_row(&auth, &row, &document_assignment_set);
        if !document_access_allowed(&auth, &row, baseline_allowed, decision) {
            continue;
        }

        // Optional «Gültig bis» (owner 2026-11-15), staff only.
        let valid_until = row
            .try_get::<Option<chrono::NaiveDate>, _>("valid_until")
            .unwrap_or_default();
        let (validity_status, validity_days_left) =
            crate::services::document_validity::validity_fields(valid_until);
        items.push(serde_json::json!({
                "id": document_id,
                "document_number": row.try_get::<String, _>("document_number").unwrap_or_default(),
                "generated_template_id": row.try_get::<Option<String>, _>("generated_template_id").unwrap_or_default(),
                "order_id": row.try_get::<Option<Uuid>, _>("order_id").unwrap_or_default(),
                "version_root_document_id": row.try_get::<Uuid, _>("version_root_document_id").unwrap_or_else(|_| Uuid::nil()),
                "replaces_document_id": row.try_get::<Option<Uuid>, _>("replaces_document_id").unwrap_or_default(),
                "version_number": row.try_get::<i32, _>("version_number").unwrap_or(1),
                "terms_current": row.try_get::<Option<bool>, _>("terms_current").ok().flatten(),
                "manual_version_locked": row.try_get::<Option<bool>, _>("manual_version_locked").ok().flatten().unwrap_or(false),
                "file_size": row.try_get::<i64, _>("file_size").unwrap_or_default(),
                "is_medical": row.try_get::<bool, _>("is_medical").unwrap_or(false),
                "art": row.try_get::<String, _>("art").unwrap_or_default(),
                "compliance_kind": row.try_get::<Option<String>, _>("compliance_kind").unwrap_or_default(),
                "mime_type": row.try_get::<Option<String>, _>("mime_type").unwrap_or_default(),
                "filename": row.try_get::<String, _>("filename").unwrap_or_default(),
                // The unified name the document list shows too (QA 2026-10-11 B-13).
                "auto_name": row.try_get::<Option<String>, _>("auto_name").unwrap_or_default(),
                "category": row.try_get::<Option<String>, _>("category").unwrap_or_default(),
                "status": row.try_get::<String, _>("status").unwrap_or_default(),
                "document_direction": row.try_get::<Option<String>, _>("document_direction").unwrap_or_default(),
                "document_variant": row.try_get::<Option<String>, _>("document_variant").unwrap_or_default(),
                "document_language": row.try_get::<Option<String>, _>("document_language").unwrap_or_default(),
                "translation_source_document_id": row.try_get::<Option<Uuid>, _>("translation_source_document_id").unwrap_or_default(),
                "access_category": row.try_get::<Option<String>, _>("access_category").unwrap_or_default(),
                "medical_specialty": row.try_get::<Option<String>, _>("medical_specialty").unwrap_or_default(),
                "document_date": row.try_get::<Option<chrono::NaiveDate>, _>("document_date").unwrap_or_default(),
                "source_person": row.try_get::<Option<String>, _>("source_person").unwrap_or_default(),
                "source_institution": row.try_get::<Option<String>, _>("source_institution").unwrap_or_default(),
                "addressee_person": row.try_get::<Option<String>, _>("addressee_person").unwrap_or_default(),
                "addressee_institution": row.try_get::<Option<String>, _>("addressee_institution").unwrap_or_default(),
                "financial_status": row.try_get::<Option<String>, _>("financial_status").unwrap_or_default(),
                "payment_due_date": row.try_get::<Option<chrono::NaiveDate>, _>("payment_due_date").unwrap_or_default(),
                "payment_date": row.try_get::<Option<chrono::NaiveDate>, _>("payment_date").unwrap_or_default(),
                "payment_method": row.try_get::<Option<String>, _>("payment_method").unwrap_or_default(),
                "valid_until": valid_until,
                "validity_status": validity_status,
                "validity_days_left": validity_days_left,
                "uploaded_by_name": row.try_get::<Option<String>, _>("uploaded_by_name").unwrap_or_default(),
                "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                "is_latest_version": row.try_get::<bool, _>("is_latest_version").unwrap_or(true),
                "signed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("signed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                "signature_state": row.try_get::<Option<String>, _>("signature_state").unwrap_or_default(),
                "signature_sent_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("signature_sent_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            }));
    }

    Ok(Json(nest_previous_document_versions(items)))
}

/// The document lists show one row per document (version chain): the
/// current version, with the earlier versions the caller may open as
/// `previous_versions`, newest first (fix-98, owner 2026-11-16). An earlier
/// version whose current version the caller cannot see is not listed.
pub(crate) fn nest_previous_document_versions(items: Vec<Value>) -> Vec<Value> {
    let chain_of = |item: &Value| {
        item.get("version_root_document_id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .filter(|root| root != &Uuid::nil().to_string())
            .or_else(|| item.get("id").and_then(Value::as_str).map(str::to_string))
            .unwrap_or_default()
    };
    let is_latest = |item: &Value| {
        item.get("is_latest_version")
            .and_then(Value::as_bool)
            .unwrap_or(true)
    };
    let mut previous: HashMap<String, Vec<Value>> = HashMap::new();
    let mut heads = Vec::new();
    for item in items {
        if is_latest(&item) {
            heads.push(item);
        } else {
            previous.entry(chain_of(&item)).or_default().push(item);
        }
    }
    for head in &mut heads {
        let mut versions = previous.remove(&chain_of(head)).unwrap_or_default();
        versions.sort_by_key(|version| {
            std::cmp::Reverse(
                version
                    .get("version_number")
                    .and_then(Value::as_i64)
                    .unwrap_or(1),
            )
        });
        if let Some(object) = head.as_object_mut() {
            object.insert("previous_versions".to_string(), Value::Array(versions));
        }
    }
    heads
}

#[allow(clippy::result_large_err)]
fn parse_required_patient_document_rules(
    value: &Value,
) -> Result<Vec<RequiredPatientDocumentRule>, axum::response::Response> {
    let items = value.as_array().ok_or_else(|| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Required patient document settings are invalid",
        )
    })?;

    let mut rules = Vec::with_capacity(items.len());
    for item in items {
        let object = item.as_object().ok_or_else(|| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Required patient document settings are invalid",
            )
        })?;

        let key = object
            .get("key")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Required patient document settings are invalid",
                )
            })?
            .to_string();
        let label = object
            .get("label")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Required patient document settings are invalid",
                )
            })?
            .to_string();

        let collect_values = |field: &str| -> Result<Vec<String>, axum::response::Response> {
            object
                .get(field)
                .map(|value| {
                    value
                        .as_array()
                        .ok_or_else(|| {
                            err(
                                StatusCode::INTERNAL_SERVER_ERROR,
                                "Required patient document settings are invalid",
                            )
                        })?
                        .iter()
                        .map(|item| {
                            item.as_str()
                                .map(str::trim)
                                .filter(|value| !value.is_empty())
                                .map(normalized_document_code)
                                .ok_or_else(|| {
                                    err(
                                        StatusCode::INTERNAL_SERVER_ERROR,
                                        "Required patient document settings are invalid",
                                    )
                                })
                        })
                        .collect::<Result<Vec<_>, _>>()
                })
                .transpose()
                .map(|value| value.unwrap_or_default())
        };
        let signed = match object.get("signed") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(value)) => *value,
            Some(_) => {
                return Err(err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Required patient document settings are invalid",
                ));
            }
        };

        rules.push(RequiredPatientDocumentRule {
            key,
            label,
            art: collect_values("art")?,
            category: collect_values("category")?,
            signed,
        });
    }

    Ok(rules)
}

async fn load_required_patient_document_rules(
    state: &AppState,
) -> Result<Vec<RequiredPatientDocumentRule>, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT value
           FROM system_settings
           WHERE key = 'required_patient_documents'"#,
    )
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "Failed to load required patient documents setting");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load required patient document settings",
        )
    })?;

    let Some(row) = row else {
        return Ok(Vec::new());
    };

    let value = row.try_get::<Value, _>("value").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Required patient document settings are invalid",
        )
    })?;

    parse_required_patient_document_rules(&value)
}

pub(crate) async fn load_patient_document_alerts_summary(
    state: &AppState,
    patient_uuid: Uuid,
) -> Result<PatientDocumentAlertsSummary, axum::response::Response> {
    evaluate_patient_document_alerts(state, patient_uuid, None).await
}

/// Required-document alerts of a patient. `visible_document_ids` limits the
/// evaluation to the documents a caller may see: then the summary is that
/// caller's view — which rules the visible documents fulfil — and the
/// manager's stored completeness flag is not disclosed, because it would
/// betray documents the caller cannot see.
async fn evaluate_patient_document_alerts(
    state: &AppState,
    patient_uuid: Uuid,
    visible_document_ids: Option<&HashSet<Uuid>>,
) -> Result<PatientDocumentAlertsSummary, axum::response::Response> {
    let rules = load_required_patient_document_rules(state).await?;

    let patient_row = sqlx::query(
        r#"SELECT legal_status
           FROM patients
           WHERE id = $1"#,
    )
    .bind(patient_uuid)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to load patient legal status for document alerts");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient document alerts",
        )
    })?;

    let Some(patient_row) = patient_row else {
        return Err(err(StatusCode::NOT_FOUND, "Patient not found"));
    };

    let legal_status = patient_row
        .try_get::<Value, _>("legal_status")
        .unwrap_or(Value::Null);
    let stored_document_pack_complete = legal_status
        .get("document_pack_complete")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    // A DSGVO consent revoked in the consent register (Widerruf) and not
    // signed again: the consents signed before the revocation no longer count,
    // as in the legal status and the order re-check.
    let dsgvo_revoked_at = active_consent_revocations(&legal_status)
        .into_iter()
        .find(|(item, _)| item.compliance_kind == "dsgvo")
        .map(|(_, revoked_at)| revoked_at);

    // Only the current version of an active document counts: a draft (a
    // generated form before it is signed, a scan before its review) is not a
    // document of the pack yet (QA 2026-10-11 B-06); a signed version
    // replaces the draft it was made of. While a new version of a consent
    // document waits for its signature, the previous signed version of the
    // chain stays in force and counts (fix-98, owner 2026-11-16); `chain_head_id`
    // is the current version, which decides what a caller may see.
    let mut document_rows = sqlx::query(
        r#"SELECT d.id,
                  COALESCE(NULLIF(btrim(d.auto_name), ''), d.original_filename, 'Document') AS filename,
                  d.art,
                  d.category,
                  d.medical_specialty,
                  d.generated_template_id,
                  d.compliance_kind,
                  d.signed_at,
                  d.signed_at IS NOT NULL AS signed,
                  d.status,
                  COALESCE((
                      SELECT head.id FROM documents head
                      WHERE head.version_root_document_id = d.version_root_document_id
                        AND NOT EXISTS (
                            SELECT 1 FROM documents newer WHERE newer.replaces_document_id = head.id)
                      ORDER BY head.version_number DESC LIMIT 1
                  ), d.id) AS chain_head_id
           FROM documents d
           WHERE d.patient_id = $1
             -- A deleted upload proves nothing (QA 2026-10-31: it stood as «Скан паспорта»).
             AND d.file_deleted_at IS NULL
             AND ((d.status = 'active'
                   AND NOT EXISTS (
                       SELECT 1 FROM documents newer WHERE newer.replaces_document_id = d.id
                   ))
                  OR document_signed_predecessor_in_force(d.id))
           ORDER BY d.created_at DESC"#,
    )
    .bind(patient_uuid)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to load patient documents for alerts");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient document alerts",
        )
    })?;
    if let Some(visible_document_ids) = visible_document_ids {
        // A signed earlier version counts for a caller who sees its current version.
        document_rows.retain(|row| {
            row.try_get::<Uuid, _>("id")
                .is_ok_and(|document_id| visible_document_ids.contains(&document_id))
                || row
                    .try_get::<Uuid, _>("chain_head_id")
                    .is_ok_and(|head_id| visible_document_ids.contains(&head_id))
        });
    }

    let mut evaluated_rules = Vec::with_capacity(rules.len());
    let mut missing_documents = Vec::new();
    for rule in &rules {
        let mut matching_documents = Vec::new();

        for row in &document_rows {
            let art =
                normalized_document_code(&row.try_get::<String, _>("art").unwrap_or_default());
            let generated_template_id = normalized_document_code(
                &row.try_get::<Option<String>, _>("generated_template_id")
                    .unwrap_or_default()
                    .unwrap_or_default(),
            );
            let category = normalized_document_code(
                &row.try_get::<Option<String>, _>("category")
                    .unwrap_or_default()
                    .unwrap_or_default(),
            );
            let compliance_kind = normalized_document_code(
                &row.try_get::<Option<String>, _>("compliance_kind")
                    .unwrap_or_default()
                    .unwrap_or_default(),
            );
            // A rule asking for a specialty (LAB, KARDIO, …) is met by its
            // separate specialty field too (owner 2026-12-13).
            let medical_specialty = normalized_document_code(
                &row.try_get::<Option<String>, _>("medical_specialty")
                    .unwrap_or_default()
                    .unwrap_or_default(),
            );
            let mut candidate = RequiredDocumentCandidate {
                art: &art,
                generated_template_id: &generated_template_id,
                category: &category,
                compliance_kind: &compliance_kind,
                signed: row.try_get::<bool, _>("signed").unwrap_or(false),
            };
            if let Some(revoked_at) = dsgvo_revoked_at
                && candidate.signed
                && is_dsgvo_consent_candidate(&candidate)
            {
                let signed_at = row
                    .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("signed_at")
                    .unwrap_or_default();
                candidate.signed = signed_at.is_some_and(|signed_at| signed_at > revoked_at);
            }

            let matches_rule = required_document_rule_matches(rule, &candidate)
                || (!medical_specialty.is_empty()
                    && required_document_rule_matches(
                        rule,
                        &RequiredDocumentCandidate {
                            category: &medical_specialty,
                            ..candidate
                        },
                    ));
            if matches_rule {
                matching_documents.push(json!({
                    "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                    "filename": row.try_get::<String, _>("filename").unwrap_or_default(),
                    "art": row.try_get::<String, _>("art").unwrap_or_default(),
                    "category": row.try_get::<Option<String>, _>("category").unwrap_or_default(),
                    "status": row.try_get::<String, _>("status").unwrap_or_default(),
                    // The current version of its chain: a signed earlier
                    // version is shown to whoever sees the current one.
                    "current_version_id": row.try_get::<Uuid, _>("chain_head_id").ok(),
                }));
            }
        }

        let fulfilled = !matching_documents.is_empty();
        if !fulfilled {
            missing_documents.push(json!({
                "key": rule.key,
                "label": rule.label,
            }));
        }

        evaluated_rules.push(json!({
            "key": rule.key,
            "label": rule.label,
            "fulfilled": fulfilled,
            "matching_documents": matching_documents,
        }));
    }

    let missing_count = missing_documents.len();
    let document_pack_complete = missing_count == 0;
    let stored_document_pack_complete = if visible_document_ids.is_some() {
        document_pack_complete
    } else {
        stored_document_pack_complete
    };

    Ok(PatientDocumentAlertsSummary {
        configured_rule_count: rules.len(),
        document_pack_complete,
        stored_document_pack_complete,
        out_of_sync: stored_document_pack_complete != document_pack_complete,
        required_documents: evaluated_rules,
        missing_documents,
        missing_count,
    })
}

/// Whether an active patient document (type, generated template and category,
/// normalised) fulfils a required-document rule: its type or template is one
/// of the rule's types, or its category one of the rule's categories, and a
/// rule that asks for a signature has it. A file of another person — a
/// representative's or a payer's identity document, a proof of authority or
/// of funds — never fulfils the patient's rule, although its category
/// (`identity`, `administrative`) is one the default rules name
/// (QA 2026-10-06).
fn required_document_rule_matches(
    rule: &RequiredPatientDocumentRule,
    document: &RequiredDocumentCandidate<'_>,
) -> bool {
    if crate::routes::documents::is_other_person_document(document.art) {
        return false;
    }
    if rule.signed && !document.signed {
        return false;
    }
    let matches_code = |code: &str| !code.is_empty() && rule.art.iter().any(|value| value == code);
    let matches_art = matches_code(document.art) || matches_code(document.generated_template_id);
    let matches_category = !document.category.is_empty()
        && rule.category.iter().any(|value| value == document.category);
    // A signed DSGVO consent of any template or type (a converted lead's
    // consent is typed `dsgvo`) fulfils a rule that asks for one of the family.
    let matches_dsgvo_consent = document.signed
        && is_dsgvo_consent_candidate(document)
        && rule
            .art
            .iter()
            .any(|value| DSGVO_CONSENT_DOCUMENT_CODES.contains(&value.as_str()));
    matches_art || matches_category || matches_dsgvo_consent
}

pub(crate) fn patient_document_alerts_payload(summary: &PatientDocumentAlertsSummary) -> Value {
    json!({
        "configured_rule_count": summary.configured_rule_count,
        "document_pack_complete": summary.document_pack_complete,
        "stored_document_pack_complete": summary.stored_document_pack_complete,
        "out_of_sync": summary.out_of_sync,
        "required_documents": summary.required_documents,
        "missing_documents": summary.missing_documents,
        "missing_count": summary.missing_count,
    })
}

pub(crate) fn retain_visible_document_alert_matches(
    payload: &mut Value,
    visible_document_ids: &HashSet<Uuid>,
) {
    let Some(required_documents) = payload
        .get_mut("required_documents")
        .and_then(Value::as_array_mut)
    else {
        return;
    };

    for rule in required_documents {
        let Some(matching_documents) = rule
            .get_mut("matching_documents")
            .and_then(Value::as_array_mut)
        else {
            continue;
        };
        matching_documents.retain(|document| {
            ["id", "current_version_id"].iter().any(|key| {
                document
                    .get(*key)
                    .and_then(Value::as_str)
                    .and_then(|value| Uuid::parse_str(value).ok())
                    .is_some_and(|document_id| visible_document_ids.contains(&document_id))
            })
        });
    }
}

fn clear_document_alert_matches(payload: &mut Value) {
    let Some(required_documents) = payload
        .get_mut("required_documents")
        .and_then(Value::as_array_mut)
    else {
        return;
    };

    for rule in required_documents {
        if let Some(matching_documents) = rule
            .get_mut("matching_documents")
            .and_then(Value::as_array_mut)
        {
            matching_documents.clear();
        }
    }
}

async fn load_staff_visible_patient_document_ids(
    state: &AppState,
    auth: &AuthUser,
    patient_uuid: Uuid,
    include_closed: bool,
) -> Result<HashSet<Uuid>, axum::response::Response> {
    let document_view_acl =
        load_document_acl_candidates(state, auth, AccessCapability::View).await?;
    let assignment_set = load_assignment_set(state, auth).await?;
    let rows = sqlx::query(
        r#"SELECT d.id,
                  d.patient_id,
                  d.lead_id,
                  d.appointment_id,
                  (SELECT linked_appointment.interpreter_id
                     FROM appointments linked_appointment
                    WHERE linked_appointment.id = d.appointment_id) AS appointment_interpreter_id,
                  (SELECT linked_appointment.owner_user_id
                     FROM appointments linked_appointment
                    WHERE linked_appointment.id = d.appointment_id) AS appointment_owner_id,
                  d.is_medical,
                  d.access_category,
                  d.art,
                  d.category,
                  d.generated_template_id,
                  d.compliance_kind,
                  d.visibility,
                  d.ursprung,
                  d.uploaded_by,
                  EXISTS(
                    SELECT 1
                    FROM document_shares ds
                    WHERE ds.document_id = d.id
                      AND ds.shared_with_user_id = $2
                      AND ds.revoked_at IS NULL
                  ) AS shared_to_current,
                  EXISTS(
                    SELECT 1 FROM document_translation_requests assigned_request
                    WHERE assigned_request.document_id = d.id
                      AND assigned_request.assigned_to = $2
                      AND assigned_request.status IN ('pending', 'in_progress')
                  ) AS translation_assigned_to_current,
                  EXISTS(
                    SELECT 1 FROM document_translation_requests own_request
                    WHERE (own_request.document_id = d.id
                           OR own_request.translated_document_id = d.id)
                      AND own_request.assigned_to = $2
                      AND own_request.status IN ('pending', 'in_progress', 'completed')
                  ) AS own_translation_document,
                  EXISTS(
                    SELECT 1 FROM document_translation_requests team_request
                    WHERE team_request.document_id = d.id
                       OR team_request.translated_document_id = d.id
                  ) AS translation_request_document,
                  EXISTS(
                    SELECT 1
                    FROM document_signature_members consent_member
                    JOIN documents member_document ON member_document.id = consent_member.document_id
                    WHERE consent_member.result_document_id = d.id
                      AND (member_document.category = 'consent'
                           OR member_document.art IN ('confidentiality_release', 'privacy_consents',
                               'privacy_information', 'consent_data_release', 'consent', 'consent_form',
                               'gdpr_consent', 'einverstaendniserklaerung')
                           OR member_document.generated_template_id IN ('confidentiality_release',
                               'privacy_consents', 'privacy_information', 'consent_data_release_child',
                               'consent_data_release_single')
                           OR member_document.compliance_kind IN ('dsgvo', 'confidentiality_release'))
                  ) AS bundles_consent_document,
                  document_translates_consent(d.id) AS translates_consent_document,
                  document_translates_closed_paper(d.id) AS translates_closed_paper
           FROM documents d
           WHERE d.patient_id = $1
             AND ($3::boolean OR d.status IN ('draft', 'active'))"#,
    )
    .bind(patient_uuid)
    .bind(auth.user_id)
    .bind(include_closed)
    .fetch_all(&state.db)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, patient_id = %patient_uuid, "Failed to load document alert access scope");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate patient document alerts",
        )
    })?;

    let mut visible_document_ids = HashSet::with_capacity(rows.len());
    for row in rows {
        let document_id = row.try_get::<Uuid, _>("id").map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate patient document alerts",
            )
        })?;
        let is_medical = row.try_get::<bool, _>("is_medical").unwrap_or(false);
        let baseline_allowed = can_view_document_row(auth, &row, &assignment_set);
        let decision =
            document_view_acl.decision(auth.role, document_id, AccessCapability::View, is_medical);
        if document_access_allowed(auth, &row, baseline_allowed, decision) {
            visible_document_ids.insert(document_id);
        }
    }

    Ok(visible_document_ids)
}

/// Days before expiry at which a passport starts to count as a compliance
/// warning (#6). A product-tunable window; expiry itself is the hard boundary.
const PASSPORT_EXPIRY_WARNING_DAYS: i64 = 90;

/// Compliance status of a patient passport relative to `today` (#6):
/// `expired` (past expiry), `expiring` (within the warning window), `valid`, or
/// `unknown` (no date on file). Returns the status plus days until expiry
/// (negative once expired), or `None` when unknown.
fn passport_compliance_status(
    passport_expiry: Option<chrono::NaiveDate>,
    today: chrono::NaiveDate,
) -> (&'static str, Option<i64>) {
    match passport_expiry {
        None => ("unknown", None),
        Some(expiry) => {
            let days = (expiry - today).num_days();
            let status = if days < 0 {
                "expired"
            } else if days <= PASSPORT_EXPIRY_WARNING_DAYS {
                "expiring"
            } else {
                "valid"
            };
            (status, Some(days))
        }
    }
}

pub(crate) async fn load_patient_recheck_readiness(
    state: &AppState,
    patient_uuid: Uuid,
) -> Result<Option<PatientRecheckReadiness>, axum::response::Response> {
    let patient_row = sqlx::query(
        r#"SELECT id,
                  patient_id,
                  first_name,
                  last_name,
                  birth_date,
                  gender,
                  residence_country,
                  address_country,
                  languages,
                  phone_primary,
                  email,
                  passport_expiry,
                  legal_status
           FROM patients
           WHERE id = $1"#,
    )
    .bind(patient_uuid)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to load patient re-check context");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient re-check",
        )
    })?;

    let Some(patient_row) = patient_row else {
        return Ok(None);
    };

    let patient_pid = patient_row
        .try_get::<String, _>("patient_id")
        .unwrap_or_default();
    let first_name = patient_row
        .try_get::<String, _>("first_name")
        .unwrap_or_default();
    let last_name = patient_row
        .try_get::<String, _>("last_name")
        .unwrap_or_default();
    let birth_date = patient_row
        .try_get::<chrono::NaiveDate, _>("birth_date")
        .ok()
        .map(|value| value.to_string());
    let gender = patient_row
        .try_get::<String, _>("gender")
        .unwrap_or_default();
    let residence_country = patient_row
        .try_get::<Option<String>, _>("residence_country")
        .unwrap_or_default();
    let address_country = patient_row
        .try_get::<Option<String>, _>("address_country")
        .unwrap_or_default();
    let passport_expiry = patient_row
        .try_get::<Option<chrono::NaiveDate>, _>("passport_expiry")
        .unwrap_or_default();
    let languages = patient_row
        .try_get::<Vec<String>, _>("languages")
        .unwrap_or_default();
    let phone_primary = patient_row
        .try_get::<Option<String>, _>("phone_primary")
        .unwrap_or_default();
    let email = patient_row
        .try_get::<Option<String>, _>("email")
        .unwrap_or_default();
    let legal_status = patient_row
        .try_get::<Value, _>("legal_status")
        .unwrap_or_else(|_| json!({}));
    let patient_name = format!("{first_name} {last_name}").trim().to_string();

    let existing_context = sqlx::query(
        r#"SELECT EXISTS(SELECT 1 FROM orders WHERE patient_id = $1) AS has_orders,
                  EXISTS(SELECT 1 FROM cases WHERE patient_id = $1) AS has_cases,
                  EXISTS(SELECT 1 FROM appointments WHERE patient_id = $1) AS has_appointments,
                  EXISTS(SELECT 1 FROM framework_contracts WHERE patient_id = $1) AS has_contracts,
                  EXISTS(SELECT 1 FROM invoices WHERE patient_id = $1) AS has_invoices"#,
    )
    .bind(patient_uuid)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to load existing customer context for re-check");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient re-check",
        )
    })?;
    let requires_recheck = existing_context
        .try_get::<bool, _>("has_orders")
        .unwrap_or(false)
        || existing_context
            .try_get::<bool, _>("has_cases")
            .unwrap_or(false)
        || existing_context
            .try_get::<bool, _>("has_appointments")
            .unwrap_or(false)
        || existing_context
            .try_get::<bool, _>("has_contracts")
            .unwrap_or(false)
        || existing_context
            .try_get::<bool, _>("has_invoices")
            .unwrap_or(false);

    // A revoked DSGVO consent or confidentiality release blocks new orders
    // until a consent signed after it exists (owner decision 2026-10-12),
    // also for a patient the existing-customer re-check does not apply to.
    let revocations = active_consent_revocations(&legal_status);
    let revocation_reasons = revocations
        .iter()
        .map(|(item, revoked_at)| consent_revocation_reason(item, *revoked_at))
        .collect::<Vec<_>>();
    let revoked = |key: &str| revocations.iter().any(|(item, _)| item.key == key);
    let consent_revocations = json!({
        "dsgvo": revocations
            .iter()
            .find(|(item, _)| item.compliance_kind == "dsgvo")
            .map(|(_, at)| at.to_rfc3339()),
        "confidentiality_release": revocations
            .iter()
            .find(|(item, _)| item.compliance_kind == "confidentiality_release")
            .map(|(_, at)| at.to_rfc3339()),
    });

    if !requires_recheck {
        // Passport validity is independent of whether an existing-customer
        // re-check is due, so report it even on the minimal payload (#6).
        let (passport_status, passport_days_until_expiry) =
            passport_compliance_status(passport_expiry, crate::app_time::today());
        let can_create_order = revocation_reasons.is_empty();
        let checks = revocations
            .iter()
            .map(|(item, revoked_at)| {
                // The same check keys as the full re-check below.
                let check_key = if item.compliance_kind == "dsgvo" {
                    "compliance"
                } else {
                    "confidentiality_release"
                };
                json!({
                    "key": check_key,
                    "label": consent_revocation_reason(item, *revoked_at),
                    "passed": false,
                    "blocking_for": "create_order",
                    "revoked_at": revoked_at.to_rfc3339(),
                })
            })
            .collect::<Vec<_>>();
        return Ok(Some(PatientRecheckReadiness {
            can_create_order,
            blocking_reasons: revocation_reasons.clone(),
            payload: json!({
                "requires_recheck": false,
                "can_create_order": can_create_order,
                "base_data_ready": true,
                "compliance_ready": !revoked("dsgvo_signed"),
                "confidentiality_release_ready": !revoked("confidentiality_release_signed"),
                "identity_ready": true,
                "document_pack_ready": true,
                "contract_ready": true,
                "debt_hold": false,
                "passport_expired": passport_status == "expired",
                "passport_expiring": passport_status == "expiring",
                "passport_status": passport_status,
                "passport_expiry": passport_expiry.map(|value| value.to_string()),
                "passport_days_until_expiry": passport_days_until_expiry,
                "overdue_invoice_count": 0,
                "base_data_missing_fields": [],
                "blocking_reasons": revocation_reasons,
                "checks": checks,
                "consent_revocations": consent_revocations,
                "reason": "Existing-customer re-check is not required before the first operational order",
                "patient": {
                    "id": patient_uuid,
                    "patient_id": patient_pid,
                    "name": patient_name,
                    "birth_date": birth_date,
                    "gender": gender,
                    "phone_primary": phone_primary,
                    "email": email,
                    "residence_country": residence_country,
                    "address_country": address_country,
                    "languages": languages,
                },
                "legal_status": legal_status,
                "document_alerts": {
                    "configured_rule_count": 0,
                    "document_pack_complete": true,
                    "stored_document_pack_complete": true,
                    "out_of_sync": false,
                    "required_documents": [],
                    "missing_documents": [],
                    "missing_count": 0,
                },
                "latest_framework_contract": Value::Null,
            }),
        }));
    }

    let primary_contact_present = phone_primary
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty())
        || email
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty());
    let country_present = residence_country
        .as_deref()
        .is_some_and(|value| !value.trim().is_empty())
        || address_country
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty());
    let language_present = !languages.is_empty();
    let base_data_ready = primary_contact_present && country_present && language_present;

    let dsgvo_signed = legal_status
        .get("dsgvo_signed")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let confidentiality_release_signed = legal_status
        .get("confidentiality_release_signed")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let identity_verified = legal_status
        .get("identity_verified")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let compliance_completed = legal_status
        .get("compliance_completed")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let stored_contract_status = legal_status
        .get("contract_status")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let compliance_ready = compliance_completed && dsgvo_signed;

    let document_alerts = load_patient_document_alerts_summary(state, patient_uuid).await?;
    let mut document_alerts_payload = patient_document_alerts_payload(&document_alerts);
    // Process gates need the completeness result, not document metadata. The
    // dedicated alerts endpoint applies record-level Document View access.
    clear_document_alert_matches(&mut document_alerts_payload);
    let document_pack_ready =
        document_alerts.document_pack_complete || document_alerts.stored_document_pack_complete;

    let contract_rows = sqlx::query(
        r#"SELECT id,
                  contract_number,
                  status,
                  signed_at,
                  valid_from,
                  valid_to,
                  created_at
           FROM framework_contracts
           WHERE patient_id = $1
           ORDER BY (status = 'signed') DESC,
                    COALESCE(signed_at, created_at) DESC"#,
    )
    .bind(patient_uuid)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to load framework contracts for re-check");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient re-check",
        )
    })?;

    let today = crate::app_time::today();
    // #6: surface passport expiry in compliance (a warning, never a hard gate on
    // order creation). No passport date on file is treated as "unknown".
    let (passport_status, passport_days_until_expiry) =
        passport_compliance_status(passport_expiry, today);
    let passport_expired = passport_status == "expired";
    let passport_expiring = passport_status == "expiring";
    let latest_framework_contract = contract_rows.first().map(|row| {
        json!({
            "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
            "contract_number": row.try_get::<String, _>("contract_number").unwrap_or_default(),
            "status": row.try_get::<String, _>("status").unwrap_or_default(),
            "signed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("signed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
            "valid_from": row.try_get::<Option<chrono::NaiveDate>, _>("valid_from").unwrap_or_default().map(|value| value.to_string()),
            "valid_to": row.try_get::<Option<chrono::NaiveDate>, _>("valid_to").unwrap_or_default().map(|value| value.to_string()),
        })
    });
    // A signed framework contract has no validity period; it counts until it
    // is terminated.
    let valid_framework_contract = contract_rows.iter().any(|row| {
        super::order_intakes::contract_usable(
            &row.try_get::<String, _>("status").unwrap_or_default(),
        )
    });

    let contract_ready = stored_contract_status == "signed" || valid_framework_contract;

    let debt_management =
        crate::routes::debt_management::load_patient_debt_management_state(state, patient_uuid)
            .await?;
    let overdue_invoice_count = debt_management.overdue_invoice_count;
    let debt_hold = debt_management.blocking;

    let mut base_data_missing_fields = Vec::new();
    if !primary_contact_present {
        base_data_missing_fields.push("primary_contact".to_string());
    }
    if !country_present {
        base_data_missing_fields.push("country".to_string());
    }
    if !language_present {
        base_data_missing_fields.push("language".to_string());
    }

    let checks = vec![
        json!({
            "key": "base_data",
            "label": "Base data valid",
            "passed": base_data_ready,
            "blocking_for": "create_order",
        }),
        json!({
            "key": "compliance",
            "label": "Compliance documents valid",
            "passed": compliance_ready,
            "blocking_for": "create_order",
        }),
        json!({
            "key": "confidentiality_release",
            "label": "Medical confidentiality release signed",
            "passed": confidentiality_release_signed,
            "blocking_for": "create_order",
        }),
        json!({
            "key": "identity",
            "label": "Identity verified",
            "passed": identity_verified,
            "blocking_for": "create_order",
        }),
        json!({
            "key": "document_pack",
            "label": "Required patient documents complete",
            "passed": document_pack_ready,
            "blocking_for": "create_order",
        }),
        json!({
            "key": "contract",
            "label": "Contract documents valid",
            "passed": contract_ready,
            "blocking_for": "create_order",
        }),
        json!({
            "key": "debt_clear",
            "label": "Debt-management hold cleared",
            "passed": !debt_hold,
            "blocking_for": "create_order",
        }),
        json!({
            "key": "passport_valid",
            "label": "Passport not expired",
            "passed": !passport_expired,
            "blocking_for": "none",
            "status": passport_status,
            "expiry": passport_expiry.map(|value| value.to_string()),
            "days_until_expiry": passport_days_until_expiry,
        }),
    ];

    let mut blocking_reasons = Vec::new();
    if !base_data_ready {
        if !primary_contact_present {
            blocking_reasons.push("Primary contact is missing".to_string());
        }
        if !country_present {
            blocking_reasons.push("Residence or address country is missing".to_string());
        }
        if !language_present {
            blocking_reasons.push("Preferred language is missing".to_string());
        }
    }
    if !compliance_ready {
        if !compliance_completed {
            blocking_reasons.push("Compliance status is not completed".to_string());
        }
        if !dsgvo_signed {
            blocking_reasons.push("DSGVO/compliance documents are not signed".to_string());
        }
    }
    if !confidentiality_release_signed {
        blocking_reasons.push("Medical confidentiality release is not signed".to_string());
    }
    // Why the item is unticked: the consent was revoked on that day.
    blocking_reasons.extend(revocation_reasons);
    if !identity_verified {
        blocking_reasons.push("Identity is not verified".to_string());
    }
    if !document_pack_ready {
        blocking_reasons.push(format!(
            "{} required patient document(s) are missing",
            document_alerts.missing_count
        ));
    }
    if !contract_ready {
        blocking_reasons.push("Valid contract documentation is missing".to_string());
    }
    if debt_hold {
        blocking_reasons.push(
            debt_management
                .blocking_reason
                .clone()
                .unwrap_or_else(|| "Patient is still in debt-management hold".to_string()),
        );
    }

    let can_create_order = blocking_reasons.is_empty();

    Ok(Some(PatientRecheckReadiness {
        can_create_order,
        blocking_reasons: blocking_reasons.clone(),
        payload: json!({
            "requires_recheck": true,
            "can_create_order": can_create_order,
            "base_data_ready": base_data_ready,
            "compliance_ready": compliance_ready,
            "confidentiality_release_ready": confidentiality_release_signed,
            "identity_ready": identity_verified,
            "document_pack_ready": document_pack_ready,
            "contract_ready": contract_ready,
            "debt_hold": debt_hold,
            "passport_expired": passport_expired,
            "passport_expiring": passport_expiring,
            "passport_status": passport_status,
            "passport_expiry": passport_expiry.map(|value| value.to_string()),
            "passport_days_until_expiry": passport_days_until_expiry,
            "overdue_invoice_count": overdue_invoice_count,
            "debt_management": debt_management.payload,
            "outstanding_balance": debt_management.outstanding_balance.round_cents().normalize().to_string(),
            "base_data_missing_fields": base_data_missing_fields,
            "blocking_reasons": blocking_reasons,
            "checks": checks,
            "consent_revocations": consent_revocations,
            "patient": {
                "id": patient_uuid,
                "patient_id": patient_pid,
                "name": patient_name,
                "birth_date": birth_date,
                "gender": gender,
                "phone_primary": phone_primary,
                "email": email,
                "residence_country": residence_country,
                "address_country": address_country,
                "languages": languages,
            },
            "legal_status": {
                "dsgvo_signed": dsgvo_signed,
                "confidentiality_release_signed": confidentiality_release_signed,
                "identity_verified": identity_verified,
                "compliance_completed": compliance_completed,
                "contract_status": stored_contract_status,
            },
            "document_alerts": document_alerts_payload,
            "latest_framework_contract": latest_framework_contract,
        }),
    }))
}

async fn get_patient_document_alerts(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> Result<Json<Value>, axum::response::Response> {
    auth.require_any_role(&[
        Role::Ceo,
        Role::CeoAssistant,
        Role::PatientManager,
        Role::Billing,
        Role::TeamleadInterpreter,
        Role::Interpreter,
    ])?;
    ensure_patient_visible(&state, &auth, patient_uuid).await?;
    let visible_document_ids =
        load_staff_visible_patient_document_ids(&state, &auth, patient_uuid, false).await?;
    // Roles with restricted document visibility (Interpreter, TeamleadInterpreter,
    // Billing) must evaluate alerts strictly over the documents visible to them
    // so fulfilled/missing counts never reveal closed medical, AML, or ID files.
    let summary = evaluate_patient_document_alerts(
        &state,
        patient_uuid,
        matches!(
            auth.role,
            Role::Interpreter | Role::TeamleadInterpreter | Role::Billing
        )
        .then_some(&visible_document_ids),
    )
    .await?;
    let mut payload = patient_document_alerts_payload(&summary);
    retain_visible_document_alert_matches(&mut payload, &visible_document_ids);
    Ok(Json(payload))
}

async fn get_patient_recheck(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> Result<Json<Value>, axum::response::Response> {
    auth.require_capability(Capability::InvoicesView)?;
    ensure_patient_visible(&state, &auth, patient_uuid).await?;

    let Some(readiness) = load_patient_recheck_readiness(&state, patient_uuid).await? else {
        return Err(err(StatusCode::NOT_FOUND, "Patient not found"));
    };

    state.audit_sender.try_send(audit::domain_event(
        "view_patient_recheck",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "can_create_order": readiness.can_create_order,
            "blocking_reasons": readiness.blocking_reasons.clone(),
        }),
    ));

    Ok(Json(readiness.payload))
}

async fn list_patient_framework_contracts(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> Result<Json<Vec<Value>>, axum::response::Response> {
    auth.require_capability(Capability::ContractsView)?;
    ensure_patient_visible(&state, &auth, patient_uuid).await?;

    let rows = sqlx::query(
        r#"SELECT fc.id, fc.contract_number, fc.status, fc.signed_at, fc.valid_from, fc.valid_to,
                  fc.created_at, fc.terminated_at, fc.termination_reason,
                  terminator.name AS terminated_by_name
           FROM framework_contracts fc
           LEFT JOIN users terminator ON terminator.id = fc.terminated_by
           WHERE fc.patient_id = $1
           ORDER BY COALESCE(fc.signed_at, fc.created_at) DESC, fc.created_at DESC"#,
    )
    .bind(patient_uuid)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to list patient framework contracts");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to list patient framework contracts",
        )
    })?;

    let items = rows
        .into_iter()
        .map(|row| {
            serde_json::json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                "contract_number": row.try_get::<String, _>("contract_number").unwrap_or_default(),
                "status": row.try_get::<String, _>("status").unwrap_or_default(),
                "signed_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("signed_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                "valid_from": row.try_get::<Option<chrono::NaiveDate>, _>("valid_from").unwrap_or_default().map(|value| value.to_string()),
                "valid_to": row.try_get::<Option<chrono::NaiveDate>, _>("valid_to").unwrap_or_default().map(|value| value.to_string()),
                "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                "terminated_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("terminated_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                "termination_reason": row.try_get::<Option<String>, _>("termination_reason").unwrap_or_default(),
                "terminated_by_name": row.try_get::<Option<String>, _>("terminated_by_name").unwrap_or_default(),
            })
        })
        .collect::<Vec<_>>();

    Ok(Json(items))
}

async fn get_patient_label(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Query(query): Query<PatientLabelQuery>,
) -> Result<Json<Value>, axum::response::Response> {
    // Printing the patient label reads the card: the CEO assistant may print
    // it too (read-only role, owner decision 2026-10-11).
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

/// «Печать наклейки» on the card: the label as a print-ready PDF in the
/// layout of the agency's Word sheet (see [`crate::services::patient_label_pdf`]).
/// Same roles and patient scope as [`get_patient_label`]; audited as
/// `generate_patient_label` with `output: pdf`.
async fn get_patient_label_pdf(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Query(query): Query<PatientLabelQuery>,
) -> Result<axum::response::Response, axum::response::Response> {
    use crate::services::patient_label_pdf as label_pdf;

    auth.require_any_role(&[Role::Ceo, Role::PatientManager, Role::CeoAssistant])?;
    ensure_patient_visible(&state, &auth, patient_uuid).await?;

    let format = resolve_patient_label_format(query.format.as_deref())?;
    let agency = load_patient_label_agency_settings(&state).await?;

    let failed = |e: &dyn std::fmt::Display| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to load patient label");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient label",
        )
    };
    let patient = sqlx::query(
        r#"SELECT patient_id, first_name, last_name, birth_date, gender,
                  insurance_type, insurance_provider, nationality,
                  COALESCE(citizenships, ARRAY[]::text[]) AS citizenships
           FROM patients
           WHERE id = $1"#,
    )
    .bind(patient_uuid)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| failed(&e))?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Patient not found"))?;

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

    let rendered = if format.id == "sheet-70x37" {
        label_pdf::build_label_sheet_pdf(&data, &label_agency)
    } else {
        label_pdf::build_single_label_pdf(&data, format.width_mm as f32, format.height_mm as f32)
    };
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
    // The file names the printed size; the sheet's format id keeps its old
    // "70x37" for stored choices (QA T6-11).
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

async fn list_patient_invoices(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> Result<Json<Vec<Value>>, axum::response::Response> {
    auth.require_capability(Capability::InvoicesView)?;
    ensure_patient_visible(&state, &auth, patient_uuid).await?;

    let rows = sqlx::query(
        r#"SELECT i.id, i.invoice_number, i.invoice_type, i.status, i.issued_at, i.due_date,
                  i.total_gross, i.credited_amount, i.paid_amount, i.prepayment_applied_amount,
                  i.line_items, o.order_number, q.quote_number
           FROM invoices i
           LEFT JOIN orders o ON o.id = i.order_id
           LEFT JOIN quotes q ON q.id = i.quote_id
           WHERE i.patient_id = $1
           ORDER BY i.issued_at DESC, i.created_at DESC"#,
    )
    .bind(patient_uuid)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to list patient invoices");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to list patient invoices",
        )
    })?;

    let items = rows
        .into_iter()
        .map(|row| {
            let invoice_type = row.try_get::<String, _>("invoice_type").unwrap_or_default();
            let line_items = row
                .try_get::<Value, _>("line_items")
                .unwrap_or_else(|_| Value::Array(Vec::new()));
            let total_gross = row
                .try_get::<rust_decimal::Decimal, _>("total_gross")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let paid_amount = row
                .try_get::<rust_decimal::Decimal, _>("paid_amount")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let credited_amount = row
                .try_get::<rust_decimal::Decimal, _>("credited_amount")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let prepayment_applied_amount = row
                .try_get::<rust_decimal::Decimal, _>("prepayment_applied_amount")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            serde_json::json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                "invoice_number": row.try_get::<String, _>("invoice_number").unwrap_or_default(),
                "invoice_type": invoice_type,
                "status": row.try_get::<String, _>("status").unwrap_or_default(),
                "display_status": crate::routes::invoices::invoice_display_status(
                    &row.try_get::<String, _>("status").unwrap_or_default(),
                    total_gross,
                    credited_amount,
                ),
                "issued_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("issued_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
                "due_date": row.try_get::<Option<chrono::NaiveDate>, _>("due_date").unwrap_or_default().map(|value| value.to_string()),
                "total_gross": total_gross.round_cents().normalize().to_string(),
                "credited_amount": credited_amount.round_cents().normalize().to_string(),
                "adjusted_total_gross": (total_gross - credited_amount).max(rust_decimal::Decimal::ZERO).round_cents().normalize().to_string(),
                "paid_amount": paid_amount.round_cents().normalize().to_string(),
                "prepayment_applied_amount": prepayment_applied_amount.round_cents().normalize().to_string(),
                "balance_due": (total_gross - credited_amount - paid_amount - prepayment_applied_amount).max(rust_decimal::Decimal::ZERO).round_cents().normalize().to_string(),
                "order_number": row.try_get::<Option<String>, _>("order_number").unwrap_or_default(),
                "quote_number": row
                    .try_get::<Option<String>, _>("quote_number")
                    .unwrap_or_default()
                    .filter(|_| crate::routes::invoices::invoice_bills_quote(&invoice_type, &line_items)),
            })
        })
        .collect::<Vec<_>>();

    Ok(Json(items))
}

async fn get_patient_service_report(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> Result<Json<Value>, axum::response::Response> {
    auth.require_capability(Capability::InvoicesView)?;
    ensure_patient_visible(&state, &auth, patient_uuid).await?;

    let summary_row = sqlx::query(
        r#"SELECT COUNT(*) AS service_count,
                  COUNT(*) FILTER (
                      WHERE ol.delivered_at IS NOT NULL
                         OR ol.status IN ('delivered', 'approved', 'invoiced')
                  ) AS delivered_count,
                  COUNT(*) FILTER (
                      WHERE ol.approved_at IS NOT NULL
                         OR ol.status IN ('approved', 'invoiced')
                  ) AS approved_count,
                  -- Pass-through lines are re-billed at 0 %.
                  COALESCE(
                      SUM(order_line_net(ol.quantity, ol.unit_price, ol.discount_percent) * (1 + (
                          CASE WHEN ol.is_cost_passthrough THEN 0 ELSE ol.vat_rate END / 100
                      ))),
                      0
                  ) AS total_gross,
                  MIN(COALESCE(ol.approved_at, ol.delivered_at, ol.created_at)) AS first_service_at,
                  MAX(COALESCE(ol.approved_at, ol.delivered_at, ol.created_at)) AS last_service_at
           FROM order_leistungen ol
           JOIN orders o ON o.id = ol.order_id
           WHERE o.patient_id = $1"#,
    )
    .bind(patient_uuid)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to load patient service report summary");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient service report",
        )
    })?;

    let item_rows = sqlx::query(
        r#"SELECT ol.id,
                  o.id AS order_id,
                  o.order_number,
                  ol.description,
                  ol.status,
                  ol.quantity,
                  ol.unit_price,
                  ol.currency,
                  -- The billed rate: pass-through lines are re-billed at 0 %.
                  CASE WHEN ol.is_cost_passthrough THEN 0 ELSE ol.vat_rate END AS vat_rate,
                  ol.discount_percent,
                  order_line_net(ol.quantity, ol.unit_price, ol.discount_percent) AS line_net,
                  (order_line_net(ol.quantity, ol.unit_price, ol.discount_percent)
                      * (CASE WHEN ol.is_cost_passthrough THEN 0 ELSE ol.vat_rate END / 100))
                      AS line_vat,
                  (order_line_net(ol.quantity, ol.unit_price, ol.discount_percent) * (1 + (
                      CASE WHEN ol.is_cost_passthrough THEN 0 ELSE ol.vat_rate END / 100
                  ))) AS line_gross,
                  ol.provider_id,
                  p.name AS provider_name,
                  ol.doctor_id,
                  d.name AS doctor_name,
                  ol.is_cost_passthrough,
                  ol.notes,
                  ol.source_interpreter_report_id,
                  source_report.report_text AS source_report_text,
                  ol.delivered_at,
                  ol.approved_at,
                  COALESCE(ol.approved_at, ol.delivered_at, ol.created_at) AS effective_at
           FROM order_leistungen ol
           JOIN orders o ON o.id = ol.order_id
           LEFT JOIN interpreter_reports source_report
             ON source_report.id = ol.source_interpreter_report_id
           LEFT JOIN providers p ON p.id = ol.provider_id
           LEFT JOIN provider_doctors d ON d.id = ol.doctor_id
           WHERE o.patient_id = $1
           ORDER BY effective_at DESC, ol.created_at DESC"#,
    )
    .bind(patient_uuid)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to load patient service report items");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load patient service report",
        )
    })?;

    let service_count = summary_row
        .try_get::<i64, _>("service_count")
        .unwrap_or_default();
    let delivered_count = summary_row
        .try_get::<i64, _>("delivered_count")
        .unwrap_or_default();
    let approved_count = summary_row
        .try_get::<i64, _>("approved_count")
        .unwrap_or_default();
    let total_gross = summary_row
        .try_get::<rust_decimal::Decimal, _>("total_gross")
        .unwrap_or(rust_decimal::Decimal::ZERO);
    let first_service_at = summary_row
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("first_service_at")
        .unwrap_or_default();
    let last_service_at = summary_row
        .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("last_service_at")
        .unwrap_or_default();

    let items = item_rows
        .into_iter()
        .map(|row| {
            let quantity = row
                .try_get::<rust_decimal::Decimal, _>("quantity")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let unit_price = row
                .try_get::<rust_decimal::Decimal, _>("unit_price")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let vat_rate = row
                .try_get::<rust_decimal::Decimal, _>("vat_rate")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let line_net = row
                .try_get::<rust_decimal::Decimal, _>("line_net")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let line_vat = row
                .try_get::<rust_decimal::Decimal, _>("line_vat")
                .unwrap_or(rust_decimal::Decimal::ZERO);
            let line_gross = row
                .try_get::<rust_decimal::Decimal, _>("line_gross")
                .unwrap_or(rust_decimal::Decimal::ZERO);

            json!({
                "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
                "order_id": row.try_get::<Uuid, _>("order_id").unwrap_or_else(|_| Uuid::nil()),
                "order_number": row.try_get::<String, _>("order_number").unwrap_or_default(),
                "description": row.try_get::<String, _>("description").unwrap_or_default(),
                "status": row.try_get::<String, _>("status").unwrap_or_default(),
                "quantity": quantity.normalize().to_string(),
                "unit_price": money_json(unit_price),
                "vat_rate": vat_rate.normalize().to_string(),
                "line_net": money_json(line_net),
                "line_vat": money_json(line_vat),
                "line_gross": money_json(line_gross),
                "currency": row.try_get::<String, _>("currency").unwrap_or_else(|_| "EUR".to_string()),
                "provider_id": row.try_get::<Option<Uuid>, _>("provider_id").unwrap_or_default(),
                "provider_name": row.try_get::<Option<String>, _>("provider_name").unwrap_or_default(),
                "doctor_id": row.try_get::<Option<Uuid>, _>("doctor_id").unwrap_or_default(),
                "doctor_name": row.try_get::<Option<String>, _>("doctor_name").unwrap_or_default(),
                "is_cost_passthrough": row.try_get::<bool, _>("is_cost_passthrough").unwrap_or(false),
                "notes": super::orders::order_line_notes_for_reader(
                    &auth,
                    row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
                    row.try_get::<Option<Uuid>, _>("source_interpreter_report_id").unwrap_or_default(),
                    row.try_get::<Option<String>, _>("source_report_text").unwrap_or_default().as_deref(),
                ),
                "delivered_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("delivered_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                "approved_at": row.try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("approved_at").unwrap_or_default().map(|value| value.to_rfc3339()),
                "effective_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("effective_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
            })
        })
        .collect::<Vec<_>>();

    state.audit_sender.try_send(audit::domain_event(
        "view_patient_service_report",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "service_count": service_count,
            "approved_count": approved_count,
            "total_gross": money_json(total_gross),
        }),
    ));

    Ok(Json(json!({
        "patient_id": patient_uuid,
        "summary": {
            "service_count": service_count,
            "delivered_count": delivered_count,
            "approved_count": approved_count,
            "total_gross": money_json(total_gross),
            "first_service_at": first_service_at.map(|value| value.to_rfc3339()),
            "last_service_at": last_service_at.map(|value| value.to_rfc3339()),
        },
        "items": items,
    })))
}

async fn list_relations(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> Result<Json<Vec<Value>>, axum::response::Response> {
    auth.require_capability(Capability::PatientsView)?;
    ensure_patient_visible(&state, &auth, patient_uuid).await?;
    let linked_patient_view_rules = load_patient_view_rule_scope(&state, &auth).await?;
    let linked_patient_requires_assignment = access::requires_patient_assignment(auth.role);
    let linked_patient_baseline_ids = if linked_patient_requires_assignment {
        let mut patient_ids =
            access::load_active_patient_assignment_set(&state.db, auth.user_id)
                .await
                .map_err(|error| {
                    tracing::error!(error = %error, user_id = %auth.user_id, "Failed to load linked patient access scope");
                    err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Failed to validate patient access",
                    )
                })?;
        if auth.role == Role::Concierge {
            patient_ids.extend(
                access::load_active_concierge_task_patient_access_set(&state.db, auth.user_id)
                    .await
                    .map_err(|error| {
                        tracing::error!(error = %error, user_id = %auth.user_id, "Failed to load linked Concierge patient scope");
                        err(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "Failed to validate patient access",
                        )
                    })?,
            );
        }
        patient_ids
    } else {
        HashSet::new()
    };

    let rows = sqlx::query(
        r#"SELECT pr.id, pr.patient_id, pr.related_patient_id, pr.related_name, pr.relation_type,
                  pr.is_emergency_contact, pr.phone, pr.notes, pr.created_at,
                  pr.email, pr.address_supplement, pr.address_street, pr.address_zip, pr.address_city,
                  pr.address_country, pr.is_default_payer, pr.is_organisation,
                  pr.birth_date, pr.citizenships,
                  rp.patient_id AS related_patient_pid,
                  rp.first_name AS related_first_name,
                  rp.last_name AS related_last_name
           FROM patient_relations pr
           LEFT JOIN patients rp ON rp.id = pr.related_patient_id
           WHERE pr.patient_id = $1
           ORDER BY pr.is_emergency_contact DESC, pr.created_at DESC"#,
    )
    .bind(patient_uuid)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to list patient relations");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to list patient relations",
        )
    })?;

    let candidates = relation_link_candidates(&state.db, patient_uuid)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to find relation link candidates");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to list patient relations",
            )
        })?;
    let patient_visible = |patient_id: Uuid| {
        let baseline_allows = !linked_patient_requires_assignment
            || linked_patient_baseline_ids.contains(&patient_id);
        linked_patient_view_rules
            .decision(patient_id)
            .unwrap_or(baseline_allows)
    };

    // An interpreter needs whom to call, not the relation's file (QA
    // 2026-12-08, T6-08).
    let contact_only = relation_reader_gets_contact_only(auth.role);
    let items = rows
        .into_iter()
        .map(|row| {
            let relation_id = row.try_get::<Uuid, _>("id").ok();
            let linked_patient_visible = row
                .try_get::<Option<Uuid>, _>("related_patient_id")
                .unwrap_or_default()
                .map(patient_visible)
                .unwrap_or(true);
            let mut item = build_relation_json(row, linked_patient_visible);
            if contact_only {
                return relation_contact_only_json(&item);
            }
            // Only a patient the user may see is named.
            if let Some(candidate) = relation_id
                .and_then(|id| candidates.get(&id))
                .filter(|candidate| patient_visible(candidate.patient_id))
            {
                item["link_suggestion"] = json!({
                    "patient_id": candidate.patient_id,
                    "patient_pid": candidate.pid,
                    "name": candidate.name,
                });
            }
            item
        })
        .collect::<Vec<_>>();

    Ok(Json(items))
}

/// The interpreter roles read of a patient's relations only whom to call:
/// name, relation type and phone (QA 2026-12-08, T6-08). The other readers of
/// `GET /patients/{id}/relations` get the whole row.
fn relation_reader_gets_contact_only(role: Role) -> bool {
    matches!(role, Role::Interpreter | Role::TeamleadInterpreter)
}

/// What [`relation_reader_gets_contact_only`] readers get of a relation row
/// built by [`build_relation_json`]. An allow-list on purpose: a field added
/// to the row stays closed until somebody lists it here. No e-mail, address,
/// notes, payer flag, date of birth, citizenships or linked patient record.
const RELATION_CONTACT_ONLY_FIELDS: [&str; 8] = [
    "id",
    "patient_id",
    "related_name",
    "related_display_name",
    "relation_type",
    "is_emergency_contact",
    "phone",
    "created_at",
];

fn relation_contact_only_json(item: &Value) -> Value {
    Value::Object(
        RELATION_CONTACT_ONLY_FIELDS
            .iter()
            .filter_map(|field| Some(((*field).to_string(), item.get(*field)?.clone())))
            .collect(),
    )
}

/// Trim free-text relation fields and treat an empty result as NULL.
fn relation_opt_text(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

/// Billing fields of a relation as sent: `None` keeps the stored value on an
/// update (older clients do not send them), an empty string clears it.
struct RelationBillingFields {
    email: (bool, Option<String>),
    address_supplement: (bool, Option<String>),
    street: (bool, Option<String>),
    zip: (bool, Option<String>),
    city: (bool, Option<String>),
    country: (bool, Option<String>),
}

impl RelationBillingFields {
    fn from_request(body: &UpsertRelationRequest) -> Self {
        let field = |value: &Option<String>| (value.is_some(), relation_opt_text(value.as_deref()));
        Self {
            email: (
                body.email.is_some(),
                relation_opt_text(body.email.as_deref()).map(|email| email.to_lowercase()),
            ),
            address_supplement: field(&body.address_supplement),
            street: field(&body.address_street),
            zip: field(&body.address_zip),
            city: field(&body.address_city),
            country: field(&body.address_country),
        }
    }
}

const RELATION_RETURNING: &str = r#"id, patient_id, related_patient_id, related_name, relation_type,
                          is_emergency_contact, phone, notes, created_at, email,
                          address_supplement, address_street, address_zip, address_city,
                          address_country, is_default_payer, is_organisation, birth_date, citizenships"#;

const RELATION_SELECT_FROM_UPSERTED: &str = r#"SELECT u.id, u.patient_id, u.related_patient_id, u.related_name, u.relation_type,
                  u.is_emergency_contact, u.phone, u.notes, u.created_at,
                  u.email, u.address_supplement, u.address_street, u.address_zip, u.address_city,
                  u.address_country, u.is_default_payer, u.is_organisation,
                  u.birth_date, u.citizenships,
                  rp.patient_id AS related_patient_pid,
                  rp.first_name AS related_first_name,
                  rp.last_name AS related_last_name
           FROM upserted u
           LEFT JOIN patients rp ON rp.id = u.related_patient_id"#;

fn relation_write_failed(error: sqlx::Error, context: &str) -> axum::response::Response {
    tracing::error!(%error, "{context}");
    err(StatusCode::INTERNAL_SERVER_ERROR, context)
}

/// Only one relation of a patient receives the invoices by default.
async fn clear_other_default_payers(
    conn: &mut sqlx::PgConnection,
    patient_id: Uuid,
    keep_relation_id: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"UPDATE patient_relations SET is_default_payer = false
           WHERE patient_id = $1 AND is_default_payer
             AND ($2::uuid IS NULL OR id <> $2)"#,
    )
    .bind(patient_id)
    .bind(keep_relation_id)
    .execute(conn)
    .await
    .map(|_| ())
}

/// Released invoices addressed to this relation: their recipient is frozen
/// (§ 14 UStG, GoBD), so the relation cannot be deleted or point to another
/// person.
async fn relation_released_invoice_count(
    conn: &mut sqlx::PgConnection,
    relation_id: Uuid,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar::<_, i64>(
        r#"SELECT COUNT(*) FROM invoices
           WHERE payer_patient_relation_id = $1 AND released_at IS NOT NULL"#,
    )
    .bind(relation_id)
    .fetch_one(conn)
    .await
}

fn relation_in_use_response(count: i64) -> axum::response::Response {
    (
        StatusCode::CONFLICT,
        Json(serde_json::json!({
            "error": "relation_used_by_released_invoice",
            "message": "Released invoices are addressed to this relative; it cannot be deleted or linked to another person",
            "released_invoice_count": count,
        })),
    )
        .into_response()
}

/// The type the other record's row names this patient with (client list
/// 2026-12-10, «Beziehung für beide Kontakte synchronisieren»): `forward` is
/// what the patient's row calls the other person, `gender` the patient's own.
/// A wife or husband is named back by the patient's gender, `spouse` stays
/// `spouse`; a child names a generic `parent` (no role from the sex, as the
/// parent-roles migration of 2026-10-17). Caregiver and other name nobody back.
fn reverse_relation_type(forward: &str, gender: Option<&str>) -> Option<&'static str> {
    match forward {
        "parent" | "mother" | "father" => Some("child"),
        "child" => Some("parent"),
        "guardian" => Some("ward"),
        "ward" => Some("guardian"),
        "spouse" => Some("spouse"),
        "wife" | "husband" => Some(match gender {
            Some("male") => "husband",
            Some("female") => "wife",
            _ => "spouse",
        }),
        "sibling" => Some("sibling"),
        "relative" => Some("relative"),
        "friend" => Some("friend"),
        _ => None,
    }
}

/// The types a row on the other record may hold as the reverse of `forward`:
/// only those rows follow the patient's row; any other row there is the
/// other record's own and stays as it is.
fn reverse_relation_family(forward: &str) -> &'static [&'static str] {
    match forward {
        "parent" | "mother" | "father" => &["child"],
        "child" => &["parent", "mother", "father"],
        "guardian" => &["ward"],
        "ward" => &["guardian"],
        "spouse" | "wife" | "husband" => &["spouse", "wife", "husband"],
        "sibling" => &["sibling"],
        "relative" => &["relative"],
        "friend" => &["friend"],
        _ => &[],
    }
}

/// Reverse rows the far side keeps whatever the patient's row does: a parent
/// or guardian of the other record carries its representation (signers,
/// contracting party, payer), so only staff on that record change it.
const PROTECTED_REVERSE_RELATION_TYPES: [&str; 4] = ["parent", "mother", "father", "guardian"];

/// Keeps the other record's row naming `patient_id` back in step with the
/// patient's relation `relation_id` (client list 2026-12-10): `before` is the
/// linked record and type the relation had, `after` what it has now. Only the
/// type and the link follow; phone, address, payer and emergency fields of
/// the other row stay its own. A reverse row goes only while it holds no data
/// of its own; a parent or guardian row is never retyped or deleted from here
/// ([`PROTECTED_REVERSE_RELATION_TYPES`]); a record the actor cannot use is
/// left alone. A reverse row that released invoices address refuses the
/// whole change. Every change is audited on the other record in the same
/// transaction.
#[allow(clippy::too_many_arguments)]
async fn sync_reverse_relation_in_tx(
    state: &AppState,
    auth: &AuthUser,
    tx: &mut Transaction<'_, Postgres>,
    actor: Uuid,
    patient_id: Uuid,
    relation_id: Uuid,
    before: Option<(Uuid, &str)>,
    after: Option<(Uuid, &str)>,
    failed: &'static str,
) -> Result<(), axum::response::Response> {
    let failure = |error: sqlx::Error| relation_write_failed(error, failed);
    let same_record = matches!((before, after), (Some((b0, _)), Some((b1, _))) if b0 == b1);
    if same_record && before.map(|(_, t)| t) == after.map(|(_, t)| t) {
        return Ok(());
    }
    // The old reverse goes when the link moves to another record or the new
    // type names nobody back (a caregiver is no one's caregiver in return).
    let new_type_has_reverse = after.is_some_and(|(_, t)| reverse_relation_type(t, None).is_some());
    let protected: Vec<String> = PROTECTED_REVERSE_RELATION_TYPES
        .iter()
        .map(|value| (*value).to_string())
        .collect();
    if let Some((old_related, old_type)) = before
        && (!same_record || !new_type_has_reverse)
        && old_related != patient_id
        && has_patient_use_access(state, auth, old_related).await?
    {
        let family: Vec<String> = reverse_relation_family(old_type)
            .iter()
            .map(|value| (*value).to_string())
            .collect();
        let rows: Vec<(Uuid, String)> = sqlx::query_as(
            r#"SELECT id, relation_type FROM patient_relations
               WHERE patient_id = $1 AND related_patient_id = $2 AND relation_type = ANY($3)
                 AND relation_type <> ALL($4)
                 AND NULLIF(btrim(COALESCE(phone, '')), '') IS NULL
                 AND NULLIF(btrim(COALESCE(email, '')), '') IS NULL
                 AND NULLIF(btrim(COALESCE(notes, '')), '') IS NULL
                 AND NULLIF(btrim(COALESCE(address_street, '')), '') IS NULL
                 AND NULLIF(btrim(COALESCE(address_supplement, '')), '') IS NULL
                 AND NULLIF(btrim(COALESCE(address_zip, '')), '') IS NULL
                 AND NULLIF(btrim(COALESCE(address_city, '')), '') IS NULL
                 AND NULLIF(btrim(COALESCE(address_country, '')), '') IS NULL
                 AND NOT is_emergency_contact
                 AND NOT is_default_payer
                 AND birth_date IS NULL
                 AND COALESCE(cardinality(citizenships), 0) = 0
               FOR UPDATE"#,
        )
        .bind(old_related)
        .bind(patient_id)
        .bind(&family)
        .bind(&protected)
        .fetch_all(&mut **tx)
        .await
        .map_err(failure)?;
        for (reverse_id, reverse_type) in rows {
            let count = relation_released_invoice_count(tx, reverse_id)
                .await
                .map_err(failure)?;
            if count > 0 {
                return Err(relation_in_use_response(count));
            }
            sqlx::query("DELETE FROM patient_relations WHERE id = $1")
                .bind(reverse_id)
                .execute(&mut **tx)
                .await
                .map_err(failure)?;
            audit::write_in_transaction(
                tx,
                &audit::domain_event(
                    "delete_reverse_patient_relation",
                    Some(actor),
                    "patient",
                    Some(old_related),
                    json!({
                        "relation_id": reverse_id,
                        "reverse_of_relation_id": relation_id,
                        "related_patient_id": patient_id,
                        "relation_type": reverse_type,
                    }),
                ),
            )
            .await
            .map_err(failure)?;
        }
    }
    let Some((related, new_type)) = after else {
        return Ok(());
    };
    if related == patient_id || !has_patient_use_access(state, auth, related).await? {
        return Ok(());
    }
    let own: Option<(Option<String>, String)> = sqlx::query_as(
        r#"SELECT gender,
                  COALESCE(NULLIF(btrim(concat_ws(' ', NULLIF(btrim(first_name), ''),
                                                  NULLIF(btrim(last_name), ''))), ''),
                           patient_id, '')
           FROM patients WHERE id = $1"#,
    )
    .bind(patient_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(failure)?;
    let Some((gender, own_name)) = own else {
        return Ok(());
    };
    let Some(reverse_type) = reverse_relation_type(new_type, gender.as_deref()) else {
        return Ok(());
    };
    let family_of = if same_record {
        before.map(|(_, t)| t).unwrap_or(new_type)
    } else {
        new_type
    };
    let family: Vec<String> = reverse_relation_family(family_of)
        .iter()
        .map(|value| (*value).to_string())
        .collect();
    let updated: Vec<(Uuid, String)> = sqlx::query_as(
        r#"WITH target AS (
               SELECT id, relation_type FROM patient_relations
               WHERE patient_id = $1 AND related_patient_id = $2
                 AND relation_type = ANY($3) AND relation_type <> $4
                 AND relation_type <> ALL($5)
               FOR UPDATE
           )
           UPDATE patient_relations pr SET relation_type = $4
           FROM target
           WHERE pr.id = target.id
           RETURNING pr.id, target.relation_type"#,
    )
    .bind(related)
    .bind(patient_id)
    .bind(&family)
    .bind(reverse_type)
    .bind(&protected)
    .fetch_all(&mut **tx)
    .await
    .map_err(failure)?;
    for (reverse_id, previous_type) in &updated {
        audit::write_in_transaction(
            tx,
            &audit::domain_event(
                "update_reverse_patient_relation",
                Some(actor),
                "patient",
                Some(related),
                json!({
                    "relation_id": reverse_id,
                    "reverse_of_relation_id": relation_id,
                    "related_patient_id": patient_id,
                    "previous_relation_type": previous_type,
                    "relation_type": reverse_type,
                }),
            ),
        )
        .await
        .map_err(failure)?;
    }
    let inserted: Option<Uuid> = sqlx::query_scalar(
        r#"INSERT INTO patient_relations (patient_id, related_patient_id, related_name, relation_type)
           SELECT $1, $2, $3, $4
           WHERE NOT EXISTS (
               SELECT 1 FROM patient_relations existing
               WHERE existing.patient_id = $1 AND existing.related_patient_id = $2
           )
           RETURNING id"#,
    )
    .bind(related)
    .bind(patient_id)
    .bind(&own_name)
    .bind(reverse_type)
    .fetch_optional(&mut **tx)
    .await
    .map_err(failure)?;
    if let Some(reverse_id) = inserted {
        audit::write_in_transaction(
            tx,
            &audit::domain_event(
                "add_reverse_patient_relation",
                Some(actor),
                "patient",
                Some(related),
                json!({
                    "relation_id": reverse_id,
                    "reverse_of_relation_id": relation_id,
                    "related_patient_id": patient_id,
                    "relation_type": reverse_type,
                }),
            ),
        )
        .await
        .map_err(failure)?;
    }
    Ok(())
}

async fn create_relation(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Json(body): Json<UpsertRelationRequest>,
) -> Result<(StatusCode, Json<Value>), axum::response::Response> {
    const FAILED: &str = "Failed to create patient relation";
    auth.require_capability(Capability::PatientsEdit)?;
    ensure_patient_editable(&state, &auth, patient_uuid).await?;
    validate_relation_request(&body, patient_uuid)?;

    if let Some(related_patient_id) = body.related_patient_id {
        ensure_related_patient_usable(&state, &auth, related_patient_id).await?;
    }

    let phone = relation_opt_text(body.phone.as_deref());
    let notes = relation_opt_text(body.notes.as_deref());
    let billing = RelationBillingFields::from_request(&body);
    let is_default_payer = body.is_default_payer.unwrap_or(false);
    // A patient record is a person; a separate contact keeps the answer.
    let is_organisation = body
        .is_organisation
        .filter(|_| body.related_patient_id.is_none());
    let identity = RelationIdentityFields::from_request(&body)
        .map_err(|message| err(StatusCode::UNPROCESSABLE_ENTITY, message))?;
    let birth_date = identity.birth_date.flatten();
    let citizenships = identity.citizenships.unwrap_or_default();

    let mut transaction = state
        .db
        .begin()
        .await
        .map_err(|error| relation_write_failed(error, FAILED))?;
    if is_default_payer {
        clear_other_default_payers(&mut transaction, patient_uuid, None)
            .await
            .map_err(|error| relation_write_failed(error, FAILED))?;
    }
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"WITH upserted AS (
                INSERT INTO patient_relations (
                    patient_id, related_patient_id, related_name, relation_type,
                    is_emergency_contact, phone, notes, email, address_supplement,
                    address_street, address_zip, address_city, address_country, is_default_payer,
                    is_organisation, birth_date, citizenships
                ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17)
                RETURNING {RELATION_RETURNING}
           )
           {RELATION_SELECT_FROM_UPSERTED}"#
    )))
    .bind(patient_uuid)
    .bind(body.related_patient_id)
    .bind(body.related_name.trim())
    .bind(body.relation_type.trim())
    .bind(body.is_emergency_contact.unwrap_or(false))
    .bind(phone)
    .bind(notes)
    .bind(billing.email.1)
    .bind(billing.address_supplement.1)
    .bind(billing.street.1)
    .bind(billing.zip.1)
    .bind(billing.city.1)
    .bind(billing.country.1)
    .bind(is_default_payer)
    .bind(is_organisation)
    .bind(birth_date)
    .bind(&citizenships)
    .fetch_one(&mut *transaction)
    .await
    .map_err(|error| relation_write_failed(error, FAILED))?;
    let created_id = row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil());
    sync_reverse_relation_in_tx(
        &state,
        &auth,
        &mut transaction,
        auth.user_id,
        patient_uuid,
        created_id,
        None,
        body.related_patient_id
            .map(|related| (related, body.relation_type.trim())),
        FAILED,
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(|error| relation_write_failed(error, FAILED))?;

    // Field names only for the identity data: the audit log is append-only
    // and outlives an erasure under Art. 17 DSGVO.
    state.audit_sender.try_send(audit::domain_event(
        "create_patient_relation",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        serde_json::json!({
            "relation_id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
            "relation_type": body.relation_type,
            "related_patient_id": body.related_patient_id,
            "is_default_payer": is_default_payer,
            "is_organisation": is_organisation,
            "birth_date_set": birth_date.is_some(),
            "citizenships_count": citizenships.len(),
        }),
    ));

    Ok((StatusCode::CREATED, Json(build_relation_json(row, true))))
}

async fn update_relation(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_uuid, relation_id)): Path<(Uuid, Uuid)>,
    Json(payload): Json<Value>,
) -> Result<Json<Value>, axum::response::Response> {
    const FAILED: &str = "Failed to update patient relation";
    auth.require_capability(Capability::PatientsEdit)?;
    ensure_patient_editable(&state, &auth, patient_uuid).await?;
    // Profile edits do not reassign a relationship. Only an explicit link field
    // can change it; this also protects links hidden by patient access rules.
    let link_was_supplied = payload.get("related_patient_id").is_some();
    let mut body: UpsertRelationRequest = serde_json::from_value(payload)
        .map_err(|_| err(StatusCode::UNPROCESSABLE_ENTITY, "Invalid patient relation"))?;
    validate_relation_request(&body, patient_uuid)?;

    if let Some(related_patient_id) = body.related_patient_id {
        ensure_related_patient_usable(&state, &auth, related_patient_id).await?;
    }

    let phone = relation_opt_text(body.phone.as_deref());
    let notes = relation_opt_text(body.notes.as_deref());
    let billing = RelationBillingFields::from_request(&body);
    let identity = RelationIdentityFields::from_request(&body)
        .map_err(|message| err(StatusCode::UNPROCESSABLE_ENTITY, message))?;

    let mut transaction = state
        .db
        .begin()
        .await
        .map_err(|error| relation_write_failed(error, FAILED))?;
    let current = sqlx::query(
        r#"SELECT related_patient_id, relation_type, email, address_supplement, address_street,
                  address_zip, address_city, address_country, is_default_payer, is_organisation,
                  birth_date, citizenships
           FROM patient_relations WHERE patient_id = $1 AND id = $2 FOR UPDATE"#,
    )
    .bind(patient_uuid)
    .bind(relation_id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|error| relation_write_failed(error, FAILED))?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Patient relation not found"))?;
    let current_related = current
        .try_get::<Option<Uuid>, _>("related_patient_id")
        .unwrap_or_default();
    let current_type = current
        .try_get::<String, _>("relation_type")
        .unwrap_or_default();
    if !link_was_supplied {
        body.related_patient_id = current_related;
    }
    let linked_patient_visible = match body.related_patient_id {
        Some(id) if !link_was_supplied => has_patient_use_access(&state, &auth, id).await?,
        _ => true,
    };
    if current_related != body.related_patient_id {
        let count = relation_released_invoice_count(&mut transaction, relation_id)
            .await
            .map_err(|error| relation_write_failed(error, FAILED))?;
        if count > 0 {
            return Err(relation_in_use_response(count));
        }
    }
    let is_default_payer = body.is_default_payer.unwrap_or_else(|| {
        current
            .try_get::<bool, _>("is_default_payer")
            .unwrap_or(false)
    });
    if is_default_payer {
        clear_other_default_payers(&mut transaction, patient_uuid, Some(relation_id))
            .await
            .map_err(|error| relation_write_failed(error, FAILED))?;
    }
    let keep = |(given, value): (bool, Option<String>), column: &str| {
        if given {
            value
        } else {
            current
                .try_get::<Option<String>, _>(column)
                .unwrap_or_default()
        }
    };
    let email = keep(billing.email, "email");
    let address_supplement = keep(billing.address_supplement, "address_supplement");
    let street = keep(billing.street, "address_street");
    let zip = keep(billing.zip, "address_zip");
    let city = keep(billing.city, "address_city");
    let country = keep(billing.country, "address_country");
    // A patient record is a person; an older client keeps the stored answer.
    let is_organisation = if body.related_patient_id.is_some() {
        None
    } else {
        body.is_organisation.or_else(|| {
            current
                .try_get::<Option<bool>, _>("is_organisation")
                .unwrap_or_default()
        })
    };
    let birth_before = current
        .try_get::<Option<chrono::NaiveDate>, _>("birth_date")
        .unwrap_or_default();
    let citizenships_before = current
        .try_get::<Vec<String>, _>("citizenships")
        .unwrap_or_default();
    let birth_date = identity.birth_date.unwrap_or(birth_before);
    let citizenships = identity
        .citizenships
        .unwrap_or_else(|| citizenships_before.clone());
    let mut identity_changed = Vec::new();
    if birth_date != birth_before {
        identity_changed.push("birth_date");
    }
    // The parents' logins this relation names before the change: a change of
    // the type or the link may end their representation of the child (F-129).
    let named_logins = logins_named_by_relation_in_tx(&mut transaction, patient_uuid, relation_id)
        .await
        .map_err(|error| relation_write_failed(error, FAILED))?;
    if citizenships != citizenships_before {
        identity_changed.push("citizenships");
    }

    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"WITH upserted AS (
                UPDATE patient_relations
                SET related_patient_id = $3,
                    related_name = $4,
                    relation_type = $5,
                    is_emergency_contact = $6,
                    phone = $7,
                    notes = $8,
                    email = $9,
                    address_supplement = $18,
                    address_street = $10,
                    address_zip = $11,
                    address_city = $12,
                    address_country = $13,
                    is_default_payer = $14,
                    is_organisation = $15,
                    birth_date = $16,
                    citizenships = $17
                WHERE patient_id = $1
                  AND id = $2
                RETURNING {RELATION_RETURNING}
           )
           {RELATION_SELECT_FROM_UPSERTED}"#
    )))
    .bind(patient_uuid)
    .bind(relation_id)
    .bind(body.related_patient_id)
    .bind(body.related_name.trim())
    .bind(body.relation_type.trim())
    .bind(body.is_emergency_contact.unwrap_or(false))
    .bind(phone)
    .bind(notes)
    .bind(email)
    .bind(street)
    .bind(zip)
    .bind(city)
    .bind(country)
    .bind(is_default_payer)
    .bind(is_organisation)
    .bind(birth_date)
    .bind(&citizenships)
    .bind(address_supplement)
    .fetch_one(&mut *transaction)
    .await
    .map_err(|error| relation_write_failed(error, FAILED))?;
    sync_reverse_relation_in_tx(
        &state,
        &auth,
        &mut transaction,
        auth.user_id,
        patient_uuid,
        relation_id,
        current_related.map(|related| (related, current_type.as_str())),
        body.related_patient_id
            .map(|related| (related, body.relation_type.trim())),
        FAILED,
    )
    .await?;
    let access_ended = end_access_of_former_representatives_in_tx(
        &mut transaction,
        patient_uuid,
        &named_logins,
        auth.user_id,
        json!({ "relation_id": relation_id, "change": "relation_updated" }),
    )
    .await
    .map_err(|error| relation_write_failed(error, FAILED))?;
    transaction
        .commit()
        .await
        .map_err(|error| relation_write_failed(error, FAILED))?;
    publish_guardian_access_ended(&state, auth.user_id, patient_uuid, &access_ended).await;

    // Field names only for the identity data (append-only audit log).
    state.audit_sender.try_send(audit::domain_event(
        "update_patient_relation",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        serde_json::json!({
            "relation_id": relation_id,
            "relation_type": body.relation_type,
            "related_patient_id": body.related_patient_id,
            "is_default_payer": is_default_payer,
            "is_organisation": is_organisation,
            "identity_changed_fields": identity_changed,
        }),
    ));

    Ok(Json(build_relation_json(row, linked_patient_visible)))
}

/// A patient record an unlinked relation names (owner decision 2026-10-28).
struct RelationLinkCandidate {
    patient_id: Uuid,
    pid: Option<String>,
    name: String,
}

/// The unlinked relations of `patient_id` that name exactly one patient
/// record by full name and date of birth (owner decision 2026-10-28): the same
/// person recorded again, e.g. the mother on a sibling's card. Staff are
/// offered the link; nothing links by itself. A record the patient is linked
/// to already, the patient itself, prospects and deleted records are left out.
async fn relation_link_candidates(
    db: &sqlx::PgPool,
    patient_id: Uuid,
) -> Result<HashMap<Uuid, RelationLinkCandidate>, sqlx::Error> {
    let rows: Vec<(Uuid, Uuid, Option<String>, String)> = sqlx::query_as(
        r#"SELECT pr.id, p.id, p.patient_id, btrim(concat_ws(' ', p.first_name, p.last_name))
           FROM patient_relations pr
           JOIN patients p
             ON p.birth_date = pr.birth_date
            AND p.id <> pr.patient_id
            AND p.lifecycle_status NOT IN ('deleted', 'prospective')
            AND lower(regexp_replace(btrim(concat_ws(' ', p.first_name, p.last_name)), '\s+', ' ', 'g'))
              = lower(regexp_replace(btrim(pr.related_name), '\s+', ' ', 'g'))
           WHERE pr.patient_id = $1
             AND pr.related_patient_id IS NULL
             AND pr.birth_date IS NOT NULL
             AND NOT EXISTS (
                 SELECT 1 FROM patient_relations other
                 WHERE other.patient_id = pr.patient_id AND other.related_patient_id = p.id
             )"#,
    )
    .bind(patient_id)
    .fetch_all(db)
    .await?;
    let mut found: HashMap<Uuid, Vec<RelationLinkCandidate>> = HashMap::new();
    for (relation_id, patient_id, pid, name) in rows {
        found
            .entry(relation_id)
            .or_default()
            .push(RelationLinkCandidate {
                patient_id,
                pid,
                name,
            });
    }
    Ok(found
        .into_iter()
        .filter_map(|(relation_id, mut candidates)| {
            (candidates.len() == 1).then(|| (relation_id, candidates.remove(0)))
        })
        .collect())
}

#[derive(Deserialize)]
struct LinkRelationRequest {
    related_patient_id: Uuid,
}

/// `POST /patients/{id}/relations/{relation_id}/link`: staff confirm that an
/// unlinked relation is the patient record the relations list suggested
/// ([`relation_link_candidates`], owner decision 2026-10-28). The other
/// record names this patient back, as after a conversion. Audited.
async fn link_relation(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_uuid, relation_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<LinkRelationRequest>,
) -> Result<Json<Value>, axum::response::Response> {
    const FAILED: &str = "Failed to link patient relation";
    auth.require_capability(Capability::PatientsEdit)?;
    ensure_patient_editable(&state, &auth, patient_uuid).await?;
    ensure_related_patient_usable(&state, &auth, body.related_patient_id).await?;
    let candidates = relation_link_candidates(&state.db, patient_uuid)
        .await
        .map_err(|error| relation_write_failed(error, FAILED))?;
    if candidates
        .get(&relation_id)
        .map(|candidate| candidate.patient_id)
        != Some(body.related_patient_id)
    {
        return Err(err(
            StatusCode::CONFLICT,
            "This relation does not name that patient (full name and date of birth)",
        ));
    }

    let mut transaction = state
        .db
        .begin()
        .await
        .map_err(|error| relation_write_failed(error, FAILED))?;
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        r#"WITH upserted AS (
                UPDATE patient_relations
                SET related_patient_id = $3, is_organisation = NULL
                WHERE patient_id = $1 AND id = $2 AND related_patient_id IS NULL
                RETURNING {RELATION_RETURNING}
           )
           {RELATION_SELECT_FROM_UPSERTED}"#
    )))
    .bind(patient_uuid)
    .bind(relation_id)
    .bind(body.related_patient_id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|error| relation_write_failed(error, FAILED))?
    .ok_or_else(|| err(StatusCode::CONFLICT, "The relation is linked already"))?;
    audit::write_in_transaction(
        &mut transaction,
        &audit::domain_event(
            "link_patient_relation",
            Some(auth.user_id),
            "patient",
            Some(patient_uuid),
            json!({
                "relation_id": relation_id,
                "related_patient_id": body.related_patient_id,
            }),
        ),
    )
    .await
    .map_err(|error| relation_write_failed(error, FAILED))?;
    let linked_type = row
        .try_get::<String, _>("relation_type")
        .unwrap_or_default();
    sync_reverse_relation_in_tx(
        &state,
        &auth,
        &mut transaction,
        auth.user_id,
        patient_uuid,
        relation_id,
        None,
        Some((body.related_patient_id, linked_type.as_str())),
        FAILED,
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(|error| relation_write_failed(error, FAILED))?;
    Ok(Json(build_relation_json(row, true)))
}

async fn delete_relation(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_uuid, relation_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Value>, axum::response::Response> {
    const FAILED: &str = "Failed to delete patient relation";
    auth.require_capability(Capability::PatientsEdit)?;
    ensure_patient_editable(&state, &auth, patient_uuid).await?;

    let mut transaction = state
        .db
        .begin()
        .await
        .map_err(|error| relation_write_failed(error, FAILED))?;
    let existing: Option<(Option<Uuid>, String)> = sqlx::query_as(
        "SELECT related_patient_id, relation_type FROM patient_relations
         WHERE patient_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(patient_uuid)
    .bind(relation_id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|error| relation_write_failed(error, FAILED))?;
    let Some((deleted_related, deleted_type)) = existing else {
        return Err(err(StatusCode::NOT_FOUND, "Patient relation not found"));
    };
    let count = relation_released_invoice_count(&mut transaction, relation_id)
        .await
        .map_err(|error| relation_write_failed(error, FAILED))?;
    if count > 0 {
        return Err(relation_in_use_response(count));
    }
    let named_logins = logins_named_by_relation_in_tx(&mut transaction, patient_uuid, relation_id)
        .await
        .map_err(|error| relation_write_failed(error, FAILED))?;
    sqlx::query("DELETE FROM patient_relations WHERE patient_id = $1 AND id = $2")
        .bind(patient_uuid)
        .bind(relation_id)
        .execute(&mut *transaction)
        .await
        .map_err(|error| relation_write_failed(error, FAILED))?;
    sync_reverse_relation_in_tx(
        &state,
        &auth,
        &mut transaction,
        auth.user_id,
        patient_uuid,
        relation_id,
        deleted_related.map(|related| (related, deleted_type.as_str())),
        None,
        FAILED,
    )
    .await?;
    // A parent or guardian removed from the child's record keeps no portal
    // access to the child (security review F-129).
    let access_ended = end_access_of_former_representatives_in_tx(
        &mut transaction,
        patient_uuid,
        &named_logins,
        auth.user_id,
        json!({ "relation_id": relation_id, "change": "relation_deleted" }),
    )
    .await
    .map_err(|error| relation_write_failed(error, FAILED))?;
    transaction
        .commit()
        .await
        .map_err(|error| relation_write_failed(error, FAILED))?;
    publish_guardian_access_ended(&state, auth.user_id, patient_uuid, &access_ended).await;

    state.audit_sender.try_send(audit::domain_event(
        "delete_patient_relation",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        serde_json::json!({ "relation_id": relation_id }),
    ));

    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
struct PatientTimelineQuery {
    entity_type: Option<String>,
    category: Option<String>,
    source: Option<String>,
    search: Option<String>,
    range: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
}

async fn get_patient_timeline(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Query(query): Query<PatientTimelineQuery>,
) -> Result<Json<Value>, axum::response::Response> {
    // The timeline replays the patient's whole history (every appointment,
    // order and document); the interpreter's scope is its own appointments.
    // The CEO assistant reads it read-only (owner decision 2026-10-11).
    auth.require_any_role(&[
        Role::Ceo,
        Role::CeoAssistant,
        Role::PatientManager,
        Role::Billing,
        Role::TeamleadInterpreter,
    ])?;
    ensure_patient_visible(&state, &auth, patient_uuid).await?;
    // Billing reads the patient's orders, services and invoices here, but no
    // medical data and no appointments (docs/backlog/02_rbac-matrix_ua.md).
    // The events a role may not open are left out of the event set itself, so
    // the items, totals, facets, filters and search never reveal them.
    // Without `appointments.view` no appointment (nor its communication or
    // reminder) is listed; without the clinical record a medical appointment
    // is a blocked slot (as for the concierge in `/appointments`), and cases
    // (anamnesis), medical documents, recommendations and the clinical records
    // are left out.
    let can_view_appointments = auth.can(Capability::AppointmentsView);
    let can_view_medical = can_read_clinical_record(&auth);
    // One projection for every role that reaches this route (QA 2026-11-01
    // E4, E5): a role with closed documents gets exactly the documents it may
    // open, by the rule of the document list, so consent and GwG papers do
    // not appear by name. Consent and compliance events follow them.
    let reads_every_patient_document = matches!(
        auth.role,
        Role::Ceo | Role::CeoAssistant | Role::PatientManager
    );
    let can_view_compliance = reads_every_patient_document;
    // Every role gets the documents the document list opens to it, record
    // rules on single documents included (security review F-197).
    let visible_document_ids: Option<Vec<Uuid>> = Some(
        load_staff_visible_patient_document_ids(&state, &auth, patient_uuid, true)
            .await?
            .into_iter()
            .collect(),
    );
    // The team lead reads the interpreters' part of the patient, as in
    // `/orders/{id}`: no tasks, relations or service groups, the orders by
    // number and of the services only the interpreter hours.
    let interpreter_team_scope = auth.role == Role::TeamleadInterpreter;
    let linked_patient_view_rules = load_patient_view_rule_scope(&state, &auth).await?;
    let linked_patient_requires_assignment = access::requires_patient_assignment(auth.role);
    let linked_patient_baseline_ids = if linked_patient_requires_assignment {
        access::load_active_patient_assignment_set(&state.db, auth.user_id)
            .await
            .map_err(|error| {
                tracing::error!(error = %error, user_id = %auth.user_id, "Failed to load timeline linked patient scope");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate patient access",
                )
            })?
            .into_iter()
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let linked_allowed_record_ids = linked_patient_view_rules
        .allowed_record_ids()
        .collect::<Vec<_>>();
    let linked_record_rule_ids = linked_patient_view_rules
        .record_rule_ids()
        .collect::<Vec<_>>();
    let linked_all_view_decision = linked_patient_view_rules.all_decision();

    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let offset = query.offset.unwrap_or(0).max(0);
    let entity_type = query
        .entity_type
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let category = query
        .category
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let source = query
        .source
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let search_pattern = format!("%{}%", query.search.as_deref().unwrap_or("").trim());
    let range_cutoff = match query.range.as_deref().unwrap_or("all") {
        "all" => None,
        "30d" => Some(chrono::Utc::now() - chrono::Duration::days(30)),
        "90d" => Some(chrono::Utc::now() - chrono::Duration::days(90)),
        "180d" => Some(chrono::Utc::now() - chrono::Duration::days(180)),
        "365d" => Some(chrono::Utc::now() - chrono::Duration::days(365)),
        _ => {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid timeline range filter",
            ));
        }
    };

    let events_cte_static = r#"WITH events AS (
            SELECT 'patient'::text AS entity_type,
                   p.id AS entity_id,
                   concat_ws(' ', p.patient_id, p.first_name, p.last_name) AS title,
                   'intake'::text AS category,
                   CASE WHEN p.is_active THEN 'active' ELSE 'inactive' END AS status,
                   p.created_at AS happened_at,
                   creator.name AS source_label
            FROM patients p
            LEFT JOIN users creator ON creator.id = p.created_by
            WHERE p.id = $1

            UNION ALL

            SELECT 'appointment'::text AS entity_type,
                   a.id AS entity_id,
                   CASE
                       WHEN NOT $11::boolean AND COALESCE(a.appointment_type, 'medical') = 'medical'
                       THEN 'Blocked medical slot'
                       ELSE a.title
                   END AS title,
                   COALESCE(a.appointment_type, 'medical') AS category,
                   a.status AS status,
                   ((a.date::timestamp + COALESCE(a.time_start, time '00:00')) AT TIME ZONE 'Europe/Berlin') AS happened_at,
                   CASE
                       WHEN NOT $11::boolean AND COALESCE(a.appointment_type, 'medical') = 'medical'
                       THEN NULL::text
                       ELSE concat_ws(' · ', p.name, d.name)
                   END AS source_label
            FROM appointments a
            LEFT JOIN providers p ON p.id = a.provider_id
            LEFT JOIN provider_doctors d ON d.id = a.doctor_id
            WHERE a.patient_id = $1
              AND $10::boolean

            UNION ALL

            SELECT 'case'::text AS entity_type,
                   c.id AS entity_id,
                   COALESCE(c.hauptanfragegrund, c.case_id) AS title,
                   'anamnesis'::text AS category,
                   c.status AS status,
                   c.created_at AS happened_at,
                   c.case_id AS source_label
            FROM cases c
            LEFT JOIN leads source_lead
                   ON source_lead.id = COALESCE(c.source_lead_id, c.lead_id)
            WHERE COALESCE(c.patient_id, source_lead.converted_patient_id) = $1
              AND $11::boolean

            UNION ALL

            SELECT 'task'::text AS entity_type,
                   t.id AS entity_id,
                   t.title AS title,
                   'workflow'::text AS category,
                   t.status AS status,
                   COALESCE(t.completed_at, t.due_date, t.created_at) AS happened_at,
                   assignee.name AS source_label
            FROM tasks t
            LEFT JOIN users assignee ON assignee.id = t.assigned_to
            LEFT JOIN orders task_order ON task_order.id = t.order_id
            LEFT JOIN leads task_lead ON task_lead.id = task_order.source_lead_id
            LEFT JOIN appointments task_appointment ON task_appointment.id = t.appointment_id
            WHERE COALESCE(
                      t.patient_id,
                      task_order.patient_id,
                      task_lead.converted_patient_id,
                      task_appointment.patient_id
                  ) = $1
              AND t.deleted_at IS NULL
              AND (t.source_recommendation_id IS NULL OR $11::boolean)
              AND (
                    $11::boolean
                    OR COALESCE(task_appointment.appointment_type, 'non_medical') <> 'medical'
              )
              AND (
                    NOT $16::boolean
                    OR t.assigned_to = $15::uuid
                    OR t.assigned_by = $15::uuid
              )
              AND NOT $12::boolean
              AND NOT EXISTS (
                  SELECT 1
                  FROM workflow_checklist_items checklist
                  WHERE checklist.linked_task_id = t.id
              )
              AND NOT (
                  t.status = 'cancelled'
                  AND t.order_id IS NULL
                  AND t.appointment_id IS NULL
                  AND t.title LIKE 'Patient checklist:%'
              )

            UNION ALL

            SELECT 'workflow_task'::text AS entity_type,
                   checklist.id AS entity_id,
                   checklist.item_text AS title,
                   checklist.checklist_key AS category,
                   CASE WHEN checklist.is_completed THEN 'completed' ELSE 'open' END AS status,
                   COALESCE(checklist.completed_at, checklist.due_date, checklist.created_at) AS happened_at,
                   concat_ws(' · ', owner.name, checklist.owner_role) AS source_label
            FROM workflow_checklist_items checklist
            LEFT JOIN users owner ON owner.id = checklist.owner_user_id
            WHERE checklist.patient_id = $1
              AND NOT $12::boolean

            UNION ALL

            SELECT 'communication'::text AS entity_type,
                   communication.id AS entity_id,
                   COALESCE(
                       NULLIF(communication.subject, ''),
                       NULLIF(left(communication.message, 120), ''),
                       'Communication'
                   ) AS title,
                   'communication'::text AS category,
                   communication.status AS status,
                   COALESCE(
                       communication.closed_at,
                       communication.responded_at,
                       communication.due_at,
                       communication.created_at
                   ) AS happened_at,
                   concat_ws(' · ', communication.contact_name, provider.name, doctor.name) AS source_label
            FROM appointment_communications communication
            LEFT JOIN appointments communication_appointment
                   ON communication_appointment.id = communication.appointment_id
            LEFT JOIN providers provider ON provider.id = communication.provider_id
            LEFT JOIN provider_doctors doctor ON doctor.id = communication.doctor_id
            WHERE COALESCE(communication.patient_id, communication_appointment.patient_id) = $1
              AND $10::boolean
              AND (
                    $11::boolean
                    OR COALESCE(communication_appointment.appointment_type, 'medical') <> 'medical'
              )

            UNION ALL

            SELECT 'reminder'::text AS entity_type,
                   reminder.id AS entity_id,
                   reminder.title AS title,
                   'scheduling'::text AS category,
                   CASE WHEN reminder.closed_reason IS NOT NULL THEN 'closed'
                        WHEN reminder.is_completed THEN 'completed' ELSE 'open' END AS status,
                   COALESCE(reminder.completed_at, reminder.remind_at, reminder.created_at) AS happened_at,
                   reminder_user.name AS source_label
            FROM reminders reminder
            JOIN appointments reminder_appointment ON reminder_appointment.id = reminder.appointment_id
            LEFT JOIN users reminder_user ON reminder_user.id = reminder.user_id
            WHERE reminder_appointment.patient_id = $1
              AND $10::boolean
              AND (
                    $11::boolean
                    OR COALESCE(reminder_appointment.appointment_type, 'medical') <> 'medical'
              )

            UNION ALL

            SELECT 'relation'::text AS entity_type,
                   relation.id AS entity_id,
                   COALESCE(
                       CASE
                           WHEN relation.related_patient_id IS NOT NULL
                            AND (
                                relation.related_patient_id = ANY($19::uuid[])
                                OR (
                                    NOT (relation.related_patient_id = ANY($20::uuid[]))
                                    AND (
                                        $21::boolean = true
                                        OR (
                                            $21::boolean IS NULL
                                            AND ($17::boolean = false OR relation.related_patient_id = ANY($18::uuid[]))
                                        )
                                    )
                                )
                            )
                           THEN NULLIF(concat_ws(' ', related_patient.first_name, related_patient.last_name), '')
                           ELSE NULL
                       END,
                       relation.related_name,
                       'Related person'
                   ) AS title,
                   -- A relation (relative, payer, organisation) is not care
                   -- (QA 2026-10-12 B-26b).
                   'relation'::text AS category,
                   'active'::text AS status,
                   relation.created_at AS happened_at,
                   relation.relation_type AS source_label
            FROM patient_relations relation
            LEFT JOIN patients related_patient ON related_patient.id = relation.related_patient_id
            WHERE relation.patient_id = $1
              AND NOT $12::boolean

            UNION ALL

            SELECT 'order'::text AS entity_type,
                   o.id AS entity_id,
                   o.order_number AS title,
                   o.phase AS category,
                   o.status AS status,
                   o.created_at AS happened_at,
                   CASE
                       WHEN $12::boolean THEN o.order_number
                       ELSE COALESCE(o.needs_description, o.order_number)
                   END AS source_label
            FROM orders o
            LEFT JOIN leads source_lead ON source_lead.id = o.source_lead_id
            WHERE COALESCE(o.patient_id, source_lead.converted_patient_id) = $1

            UNION ALL

            SELECT 'service'::text AS entity_type,
                   ol.id AS entity_id,
                   ol.description AS title,
                   'leistung'::text AS category,
                   ol.status AS status,
                   COALESCE(ol.delivered_at, ol.approved_at, ol.created_at) AS happened_at,
                   CASE
                       WHEN $12::boolean THEN o.order_number
                       ELSE concat_ws(' · ', o.order_number, p.name, d.name)
                   END AS source_label
            FROM order_leistungen ol
            JOIN orders o ON o.id = ol.order_id
            LEFT JOIN leads source_lead ON source_lead.id = o.source_lead_id
            LEFT JOIN providers p ON p.id = ol.provider_id
            LEFT JOIN provider_doctors d ON d.id = ol.doctor_id
            LEFT JOIN agency_service_catalog catalog ON catalog.id = ol.agency_service_id
            WHERE COALESCE(o.patient_id, source_lead.converted_patient_id) = $1
              AND (
                    NOT $12::boolean
                    OR ol.source_interpreter_report_id IS NOT NULL
                    OR COALESCE(ol.agency_service_key_snapshot, catalog.service_key)
                       = 'interpreter_hours'
                    OR catalog.service_key = 'interpreter_hours'
              )

            UNION ALL

            SELECT 'document'::text AS entity_type,
                   d.id AS entity_id,
                   COALESCE(d.auto_name, d.original_filename, 'Document') AS title,
                   COALESCE(d.category, d.art, 'document') AS category,
                   d.status AS status,
                   d.created_at AS happened_at,
                   d.visibility AS source_label
            FROM documents d
            LEFT JOIN leads source_lead ON source_lead.id = d.lead_id
            WHERE COALESCE(d.patient_id, source_lead.converted_patient_id) = $1
              AND ($14::uuid[] IS NULL OR d.id = ANY($14))
              AND (
                    $11::boolean
                    OR NOT (
                        COALESCE(d.is_medical, false)
                        OR d.access_category IS NOT DISTINCT FROM 'medical'
                        OR EXISTS (
                            SELECT 1
                            FROM ref_document_categories medical_category
                            WHERE medical_category.is_medical
                              AND lower(medical_category.id) IN (lower(d.category), lower(d.art))
                        )
                    )
              )

            UNION ALL

            SELECT 'contract'::text AS entity_type,
                   fc.id AS entity_id,
                   fc.contract_number AS title,
                   'framework_contract'::text AS category,
                   fc.status AS status,
                   COALESCE(fc.signed_at, fc.created_at) AS happened_at,
                   NULL::text AS source_label
            FROM framework_contracts fc
            LEFT JOIN leads source_lead ON source_lead.id = fc.lead_id
            WHERE COALESCE(fc.patient_id, source_lead.converted_patient_id) = $1
              AND $7::boolean

            UNION ALL

            SELECT 'quote'::text AS entity_type,
                   q.id AS entity_id,
                   q.quote_number AS title,
                   'financial'::text AS category,
                   q.status AS status,
                   COALESCE(q.paid_at, q.created_at) AS happened_at,
                   o.order_number AS source_label
            FROM quotes q
            JOIN orders o ON o.id = q.order_id
            LEFT JOIN leads source_lead ON source_lead.id = o.source_lead_id
            WHERE COALESCE(o.patient_id, source_lead.converted_patient_id) = $1
              AND $7::boolean

            UNION ALL

            SELECT 'invoice'::text AS entity_type,
                   i.id AS entity_id,
                   i.invoice_number AS title,
                   i.invoice_type AS category,
                   i.status AS status,
                   i.issued_at AS happened_at,
                   NULL::text AS source_label
            FROM invoices i
            WHERE i.patient_id = $1
              AND $7::boolean

            UNION ALL

            SELECT 'dunning'::text AS entity_type,
                   dunning.id AS entity_id,
                   concat('Dunning ', dunning.level, ': ', invoice.invoice_number) AS title,
                   'billing'::text AS category,
                   'sent'::text AS status,
                   COALESCE(dunning.sent_at, dunning.created_at) AS happened_at,
                   dunning_user.name AS source_label
            FROM invoice_dunning_events dunning
            JOIN invoices invoice ON invoice.id = dunning.invoice_id
            LEFT JOIN users dunning_user ON dunning_user.id = dunning.created_by
            WHERE invoice.patient_id = $1
              AND $7::boolean

            UNION ALL

            SELECT 'invoice_visibility'::text AS entity_type,
                   i.id AS entity_id,
                   concat('Invoice visibility: ', i.invoice_number) AS title,
                   'invoice_visibility'::text AS category,
                   CASE
                       WHEN COALESCE((al.context->>'portal_visible')::boolean, i.portal_visible) = false THEN 'hidden'
                       WHEN COALESCE((al.context->>'hide_amounts_from_patient')::boolean, i.hide_amounts_from_patient) = true THEN 'amounts_hidden'
                       ELSE 'visible'
                   END AS status,
                   al.created_at AS happened_at,
                   concat_ws(' · ', u.name, al.context->>'visibility_note') AS source_label
            FROM audit_log al
            JOIN invoices i ON i.id = al.entity_id
            LEFT JOIN users u ON u.id = al.user_id
            WHERE al.entity_type = 'invoice'
              AND al.action = 'invoice_visibility_changed'
              AND i.patient_id = $1
              AND $7::boolean

            UNION ALL

            SELECT 'recommendation'::text AS entity_type,
                   pr.id AS entity_id,
                   pr.title AS title,
                   pr.recommendation_type AS category,
                   pr.status AS status,
                   COALESCE(pr.due_at, pr.created_at) AS happened_at,
                   concat_ws(' / ', doctor.name, pr.priority) AS source_label
            FROM patient_recommendations pr
            LEFT JOIN provider_doctors doctor ON doctor.id = pr.source_doctor_id
            WHERE pr.patient_id = $1
              AND $11::boolean

            UNION ALL

            SELECT 'translation_request'::text AS entity_type,
                   dtr.id AS entity_id,
                   concat('Translation request: ', dtr.requested_language, ' - ', COALESCE(d.auto_name, d.original_filename, 'Document')) AS title,
                   dtr.request_source AS category,
                   dtr.status AS status,
                   COALESCE(dtr.completed_at, dtr.requested_at) AS happened_at,
                   concat_ws(' / ', dtr.requested_language, u.name) AS source_label
            FROM document_translation_requests dtr
            LEFT JOIN documents d ON d.id = dtr.document_id
            LEFT JOIN users u ON u.id = dtr.requested_by
            WHERE dtr.patient_id = $1
              AND ($14::uuid[] IS NULL OR d.id = ANY($14))
              AND (
                    $11::boolean
                    OR NOT (
                        COALESCE(d.is_medical, false)
                        OR d.access_category IS NOT DISTINCT FROM 'medical'
                        OR EXISTS (
                            SELECT 1
                            FROM ref_document_categories medical_category
                            WHERE medical_category.is_medical
                              AND lower(medical_category.id) IN (lower(d.category), lower(d.art))
                        )
                    )
              )

            UNION ALL

            SELECT 'service_package'::text AS entity_type,
                   psp.id AS entity_id,
                   sp.name AS title,
                   'service_package'::text AS category,
                   psp.status AS status,
                   psp.assigned_at AS happened_at,
                   concat_ws(' / ', o.order_number, psp.payer_contact_relationship) AS source_label
            FROM patient_service_packages psp
            JOIN service_packages sp ON sp.id = psp.package_id
            LEFT JOIN orders o ON o.id = psp.order_id
            WHERE psp.patient_id = $1
              AND $7::boolean

            UNION ALL

            SELECT 'service_package_consumption'::text AS entity_type,
                   spc.id AS entity_id,
                   COALESCE(spi.description, sp.name, 'Package consumption') AS title,
                   'package_consumption'::text AS category,
                   spc.approval_status AS status,
                   spc.consumed_at AS happened_at,
                   concat_ws(' / ', sp.name, o.order_number) AS source_label
            FROM service_package_consumptions spc
            JOIN patient_service_packages psp ON psp.id = spc.patient_service_package_id
            JOIN service_packages sp ON sp.id = psp.package_id
            LEFT JOIN service_package_items spi ON spi.id = spc.package_item_id
            LEFT JOIN orders o ON o.id = spc.order_id
            WHERE psp.patient_id = $1
              AND $7::boolean

            UNION ALL

            SELECT 'service_package_change'::text AS entity_type,
                   COALESCE(psp.id, $1) AS entity_id,
                   concat('Package change: ', COALESCE(sp.name, al.action)) AS title,
                   'service_package'::text AS category,
                   COALESCE(psp.status, al.context->>'status', 'changed') AS status,
                   al.created_at AS happened_at,
                   u.name AS source_label
            FROM audit_log al
            LEFT JOIN patient_service_packages psp ON psp.id = al.entity_id
            LEFT JOIN service_packages sp ON sp.id = psp.package_id
            LEFT JOIN users u ON u.id = al.user_id
            WHERE $7::boolean
              AND (
                    (
                        al.entity_type = 'patient_service_package'
                        AND psp.patient_id = $1
                    )
                    OR (
                        al.entity_type = 'patient'
                        AND al.entity_id = $1
                        AND al.action LIKE 'patient_service_package_%'
                    )
                    OR (
                        al.context->>'patient_id' = $1::text
                        AND al.action LIKE 'patient_service_package_%'
                    )
              )

            UNION ALL

            SELECT 'service_group'::text AS entity_type,
                   osg.id AS entity_id,
                   osg.group_title AS title,
                   'service_group'::text AS category,
                   osg.status AS status,
                   COALESCE((osg.service_date::timestamp AT TIME ZONE 'Europe/Berlin'), osg.created_at) AS happened_at,
                   o.order_number AS source_label
            FROM order_service_groups osg
            JOIN orders o ON o.id = osg.order_id
            LEFT JOIN leads source_lead ON source_lead.id = o.source_lead_id
            WHERE COALESCE(o.patient_id, source_lead.converted_patient_id) = $1
              AND NOT $12::boolean

            UNION ALL

            SELECT 'interpreter_preference'::text AS entity_type,
                   COALESCE(interpreter.id, al.entity_id) AS entity_id,
                   concat(
                       'Interpreter preference: ',
                       COALESCE(interpreter.name, 'Interpreter'),
                       ' -> ',
                       COALESCE(al.context->>'preference', 'neutral')
                   ) AS title,
                   'interpreter_preference'::text AS category,
                   COALESCE(al.context->>'preference', 'changed') AS status,
                   al.created_at AS happened_at,
                   actor.name AS source_label
            FROM audit_log al
            LEFT JOIN users actor ON actor.id = al.user_id
            LEFT JOIN users interpreter
                   ON interpreter.id = CASE
                       WHEN COALESCE(al.context->>'interpreter_id', '') ~* '^[0-9a-f-]{36}$'
                       THEN (al.context->>'interpreter_id')::uuid
                       ELSE NULL::uuid
                   END
            WHERE al.entity_type = 'patient'
              AND al.entity_id = $1
              AND al.action = 'interpreter_preference_changed'

            UNION ALL

            SELECT 'drug_verification'::text AS entity_type,
                   COALESCE(
                       CASE
                           WHEN COALESCE(al.context->>'match_id', '') ~* '^[0-9a-f-]{36}$'
                           THEN (al.context->>'match_id')::uuid
                           ELSE NULL::uuid
                       END,
                       al.entity_id
                   ) AS entity_id,
                   concat(
                       'Drug match ',
                       COALESCE(al.context->>'verification_status', 'verified'),
                       ': ',
                       COALESCE(m.handelsname, 'medication')
                   ) AS title,
                   'drug_verification'::text AS category,
                   COALESCE(al.context->>'verification_status', 'verified') AS status,
                   al.created_at AS happened_at,
                   concat_ws(' · ', actor.name, dp.brand_name) AS source_label
            FROM audit_log al
            JOIN cases c ON c.id = al.entity_id
            LEFT JOIN users actor ON actor.id = al.user_id
            LEFT JOIN medication_drug_matches mdm
                   ON mdm.id = CASE
                       WHEN COALESCE(al.context->>'match_id', '') ~* '^[0-9a-f-]{36}$'
                       THEN (al.context->>'match_id')::uuid
                       ELSE NULL::uuid
                   END
            LEFT JOIN patient_medications m ON m.id = mdm.patient_medication_id
            LEFT JOIN drug_products dp ON dp.id = mdm.drug_product_id
            WHERE al.entity_type = 'case'
              AND al.action = 'drug_match_verified'
              AND c.patient_id = $1
              AND $11::boolean

            UNION ALL

            SELECT 'card_entry'::text AS entity_type,
                   e.id AS entity_id,
                   CASE
                       WHEN length(e.content) > 120 THEN left(e.content, 117) || '...'
                       ELSE e.content
                   END AS title,
                   e.category AS category,
                   'logged'::text AS status,
                   e.entry_date AS happened_at,
                   concat_ws(' · ', e.source, u.name) AS source_label
            FROM patient_card_entries e
            LEFT JOIN users u ON u.id = e.author_id
            WHERE e.patient_id = $1
              AND $11::boolean

            UNION ALL

            SELECT 'assignment'::text AS entity_type,
                   assignment.user_id AS entity_id,
                   assigned_user.name AS title,
                   'care'::text AS category,
                   CASE WHEN assignment.revoked_at IS NULL THEN 'active' ELSE 'revoked' END AS status,
                   COALESCE(assignment.revoked_at, assignment.assigned_at) AS happened_at,
                   concat_ws(' · ', assigned_by_user.name, assigned_user.role) AS source_label
            FROM patient_assignments assignment
            JOIN users assigned_user ON assigned_user.id = assignment.user_id
            LEFT JOIN users assigned_by_user ON assigned_by_user.id = assignment.assigned_by
            WHERE assignment.patient_id = $1

            UNION ALL

            SELECT 'medical_order'::text AS entity_type,
                   mo.id AS entity_id,
                   mo.title AS title,
                   mo.order_type AS category,
                   mo.status AS status,
                   mo.order_date AS happened_at,
                   concat_ws(' · ', mo.source, u.name) AS source_label
            FROM patient_medical_orders mo
            LEFT JOIN users u ON u.id = mo.ordered_by
            WHERE mo.patient_id = $1
              AND $11::boolean

            UNION ALL

            SELECT 'risk_score'::text AS entity_type,
                   rs.id AS entity_id,
                   CASE
                       WHEN rs.scale_max IS NULL THEN concat(rs.score_type, ' ', trim(to_char(rs.score_value, 'FM999999990.##')))
                       ELSE concat(rs.score_type, ' ', trim(to_char(rs.score_value, 'FM999999990.##')), '/', trim(to_char(rs.scale_max, 'FM999999990.##')))
                   END AS title,
                   rs.score_type AS category,
                   'recorded'::text AS status,
                   rs.computed_at AS happened_at,
                   concat_ws(' · ', rs.source, u.name) AS source_label
            FROM patient_risk_scores rs
            LEFT JOIN users u ON u.id = rs.recorded_by
            WHERE rs.patient_id = $1
              AND $11::boolean

            UNION ALL

            SELECT 'compliance'::text AS entity_type,
                   consent.id AS entity_id,
                   concat('Consent: ', consent.consent_type) AS title,
                   'consent'::text AS category,
                   -- A grant and a revoke are separate rows; a renewed grant
                   -- also closes the previous grant, so revoked_at on a grant
                   -- row does not mean it was withdrawn.
                   CASE WHEN consent.granted THEN 'granted' ELSE 'revoked' END AS status,
                   CASE
                       WHEN consent.granted THEN COALESCE(consent.granted_at, consent.created_at)
                       ELSE COALESCE(consent.revoked_at, consent.created_at)
                   END AS happened_at,
                   consent_user.name AS source_label
            FROM consent_records consent
            LEFT JOIN users consent_user ON consent_user.id = consent.user_id
            WHERE consent.patient_id = $1
              AND $13::boolean

            UNION ALL

            SELECT CASE WHEN legacy_update.profile_only THEN 'patient' ELSE 'compliance' END::text AS entity_type,
                   COALESCE(al.entity_id, $1) AS entity_id,
                   CASE
                       WHEN legacy_update.profile_only THEN 'Profile updated:'
                       WHEN al.action = 'dsgvo_data_export' THEN 'DSGVO data export'
                       WHEN al.action = 'dsgvo_anonymize' THEN 'Patient anonymized'
                       WHEN al.action = 'privacy_request_created' AND COALESCE(al.context->>'request_type', 'erasure') = 'restriction' THEN 'Processing restriction requested'
                       WHEN al.action = 'privacy_request_created' AND COALESCE(al.context->>'request_type', 'erasure') = 'third_party_revoke' THEN 'Third-party sharing revocation requested'
                       WHEN al.action = 'privacy_request_created' AND COALESCE(al.context->>'request_type', 'erasure') = 'erasure' THEN 'Privacy erasure requested'
                       WHEN al.action = 'privacy_request_created' THEN 'Privacy request created'
                       WHEN al.action = 'privacy_request_reviewed' AND al.context->>'review_action' = 'reject' THEN 'Privacy request rejected'
                       WHEN al.action = 'privacy_request_reviewed' AND al.context->>'review_action' = 'hold' AND al.context->>'hold_reason' = 'open_business' THEN 'Privacy request held until open business is closed'
                       WHEN al.action = 'privacy_request_reviewed' AND al.context->>'review_action' = 'hold' THEN 'Privacy request put on retention hold'
                       WHEN al.action = 'privacy_request_reviewed' AND al.context->>'review_action' = 'approve' THEN 'Privacy request approved'
                       WHEN al.action = 'privacy_request_reviewed' THEN 'Privacy request reviewed'
                       WHEN al.action = 'processing_restriction_lifted' THEN 'Processing restriction lifted'
                       WHEN al.action = 'activate_patient' THEN 'Patient file activated'
                       WHEN al.action = 'deactivate_patient' THEN 'Patient file deactivated'
                       WHEN al.action = 'privacy_request_executed' AND COALESCE(al.context->>'request_type', 'erasure') = 'restriction' THEN 'Processing restriction applied'
                       WHEN al.action = 'privacy_request_executed' AND COALESCE(al.context->>'request_type', 'erasure') = 'third_party_revoke' THEN 'Third-party sharing revoked'
                       WHEN al.action = 'privacy_request_executed' THEN 'Privacy request executed'
                       WHEN al.action = 'consent_granted' THEN 'Consent granted'
                       WHEN al.action = 'consent_revoked' THEN 'Consent revoked'
                       WHEN al.action = 'feedback_submitted' THEN 'Patient feedback submitted'
                       WHEN al.action = 'feedback_reviewed' THEN 'Patient feedback reviewed'
                       WHEN al.action = 'workflow_checklist_item_created' THEN 'Workflow checklist item created'
                       WHEN al.action = 'workflow_checklist_item_completed' THEN 'Workflow checklist item completed'
                       WHEN al.action = 'workflow_checklist_item_not_required' THEN 'Workflow checklist item marked not required'
                       WHEN al.action = 'workflow_checklist_item_reopened' THEN 'Workflow checklist item reopened'
                       ELSE 'Legal/compliance status updated'
                   END AS title,
                   CASE
                       WHEN legacy_update.profile_only THEN 'profile'
                       WHEN al.action = 'dsgvo_data_export' THEN 'dsgvo_export'
                       WHEN al.action = 'dsgvo_anonymize' THEN 'dsgvo_anonymize'
                       WHEN al.action LIKE 'privacy_request_%' THEN 'privacy_request'
                       WHEN al.action = 'processing_restriction_lifted' THEN 'privacy_request'
                       WHEN al.action IN ('activate_patient', 'deactivate_patient') THEN 'lifecycle'
                       WHEN al.action IN ('consent_granted', 'consent_revoked') THEN 'consent'
                       WHEN al.action LIKE 'feedback_%' THEN 'feedback'
                       WHEN al.action LIKE 'workflow_checklist_item_%' THEN 'workflow'
                       ELSE 'legal_status'
                   END AS category,
                   CASE
                       WHEN al.action IN (
                           'privacy_request_created',
                           'feedback_submitted',
                           'workflow_checklist_item_created',
                           'workflow_checklist_item_reopened'
                       ) THEN 'open'
                       WHEN al.action = 'privacy_request_reviewed' AND al.context->>'review_action' = 'reject' THEN 'rejected'
                       WHEN al.action IN ('privacy_request_reviewed') THEN 'in_progress'
                       ELSE 'completed'
                   END AS status,
                   al.created_at AS happened_at,
                   concat_ws(' · ', u.name, COALESCE(al.context->>'consent_type', al.context->>'request_type', al.context->>'review_action', al.context->>'article')) AS source_label
            FROM audit_log al
            LEFT JOIN users u ON u.id = al.user_id
            -- A profile save audited before the timeline named the changed
            -- fields (no `changed_fields` in its context) set
            -- `legal_status_updated` whenever the editor re-sent the legal
            -- status. Such a row reads as a plain profile edit unless its
            -- contract status or compliance flag differs from the save before
            -- it (QA B-26 follow-up, 2026-10-12). The append-only rows stay
            -- as they are; only their timeline label changes.
            LEFT JOIN LATERAL (
                SELECT previous.context
                FROM audit_log previous
                WHERE al.action = 'update_patient'
                  AND NOT (COALESCE(al.context, '{}'::jsonb) ? 'changed_fields')
                  AND previous.entity_type = 'patient'
                  AND previous.entity_id = al.entity_id
                  AND previous.action = 'update_patient'
                  AND previous.created_at < al.created_at
                  -- The save before that carried a legal status.
                  AND jsonb_typeof(previous.context->'contract_status') = 'string'
                ORDER BY previous.created_at DESC
                LIMIT 1
            ) previous_update ON true
            CROSS JOIN LATERAL (
                SELECT COALESCE(
                    al.action = 'update_patient'
                    AND NOT (COALESCE(al.context, '{}'::jsonb) ? 'changed_fields')
                    AND NULLIF(NULLIF(al.context->>'contract_status', ''), 'not_started')
                        IS NOT DISTINCT FROM
                        NULLIF(NULLIF(previous_update.context->>'contract_status', ''), 'not_started')
                    AND COALESCE((al.context->>'compliance_completed')::boolean, false)
                        = COALESCE((previous_update.context->>'compliance_completed')::boolean, false),
                    false
                ) AS profile_only
            ) legacy_update
            WHERE al.entity_type = 'patient'
              AND al.entity_id = $1
              AND $13::boolean
              AND (
                    al.action IN (
                        'dsgvo_data_export',
                        'dsgvo_anonymize',
                        'consent_granted',
                        'consent_revoked',
                        'feedback_submitted',
                        'feedback_reviewed',
                        'workflow_checklist_item_created',
                        'workflow_checklist_item_completed',
                        'workflow_checklist_item_not_required',
                        'workflow_checklist_item_reopened',
                        'privacy_request_created',
                        'privacy_request_reviewed',
                        'privacy_request_executed',
                        'processing_restriction_lifted',
                        'activate_patient',
                        'deactivate_patient'
                    )
                    OR (
                        al.action = 'update_patient'
                        AND COALESCE((al.context->>'legal_status_updated')::boolean, false)
                    )
              )

            UNION ALL

            -- A profile save names the fields it changed (`changed_fields`,
            -- names only, never values). The allergies field is medical and
            -- left out for roles without medical access.
            SELECT 'patient'::text AS entity_type,
                   COALESCE(al.entity_id, $1) AS entity_id,
                   'Profile updated: ' || profile_change.fields AS title,
                   'profile'::text AS category,
                   'completed'::text AS status,
                   al.created_at AS happened_at,
                   u.name AS source_label
            FROM audit_log al
            LEFT JOIN users u ON u.id = al.user_id
            CROSS JOIN LATERAL (
                SELECT string_agg(changed.field, ', ' ORDER BY changed.field) AS fields
                FROM jsonb_array_elements_text(
                         CASE WHEN jsonb_typeof(al.context->'changed_fields') = 'array'
                              THEN al.context->'changed_fields'
                              ELSE '[]'::jsonb END
                     ) AS changed(field)
                WHERE $11::boolean OR changed.field <> 'clinical_warnings'
            ) profile_change
            WHERE al.entity_type = 'patient'
              AND al.entity_id = $1
              AND al.action = 'update_patient'
              AND profile_change.fields IS NOT NULL
        )"#;

    let filter_clause = r#"
        WHERE ($2::text IS NULL OR entity_type = $2)
          AND ($3::text IS NULL OR category = $3)
          AND ($4::text IS NULL OR LOWER(COALESCE(source_label, '')) = LOWER($4))
          AND ($5::text = '%%'
                OR title ILIKE $5
                OR category ILIKE $5
                OR status ILIKE $5
                OR entity_type ILIKE $5
                OR COALESCE(source_label, '') ILIKE $5)
          AND ($6::timestamptz IS NULL OR happened_at >= $6)
    "#;

    // Clinical-record activity (from the audit log) is only woven into the timeline
    // for the roles that can actually open the clinical profile, so it is never
    // surfaced to billing / interpreter / concierge who cannot see clinical data.
    // The CEO assistant reads both read-only (owner decision 2026-10-11).
    let can_view_clinical = matches!(
        auth.role,
        Role::Ceo | Role::CeoAssistant | Role::PatientManager
    );
    let can_view_financial = matches!(
        auth.role,
        Role::Ceo | Role::CeoAssistant | Role::PatientManager | Role::Billing
    );
    const CLINICAL_TIMELINE_BRANCH: &str = r#"
            UNION ALL

            SELECT 'clinical'::text AS entity_type,
                   al.entity_id AS entity_id,
                   CASE al.action
                       WHEN 'save_patient_diagnoses' THEN 'Diagnosen aktualisiert'
                       WHEN 'save_patient_medications' THEN 'Medikation aktualisiert'
                       WHEN 'save_patient_examinations' THEN 'Befunde aktualisiert'
                       WHEN 'save_patient_procedures' THEN 'Therapie aktualisiert'
                       WHEN 'save_patient_clinical_warnings' THEN 'Allergien/CAVE aktualisiert'
                       WHEN 'save_patient_narrative' THEN 'Anamnese aktualisiert'
                       WHEN 'delete_patient_narrative' THEN 'Anamnese gelöscht'
                       WHEN 'save_patient_verlauf' THEN 'Verlauf aktualisiert'
                       ELSE 'Klinisches Profil aktualisiert'
                   END AS title,
                   'clinical'::text AS category,
                   'recorded'::text AS status,
                   al.created_at AS happened_at,
                   u.name AS source_label
            FROM audit_log al
            LEFT JOIN users u ON u.id = al.user_id
            WHERE al.entity_type = 'patient'
              AND al.entity_id = $1
              AND al.action IN (
                  'save_patient_diagnoses', 'save_patient_medications',
                  'save_patient_examinations', 'save_patient_procedures',
                  'save_patient_clinical_warnings', 'save_patient_narrative',
                  'delete_patient_narrative', 'save_patient_verlauf'
              )

            UNION ALL

            SELECT 'clinical'::text AS entity_type,
                   diagnosis.id AS entity_id,
                   concat_ws(' · ', diagnosis.label, diagnosis.icd_code) AS title,
                   'diagnosis'::text AS category,
                   COALESCE(NULLIF(diagnosis.status, ''), 'recorded') AS status,
                   diagnosis.created_at AS happened_at,
                   concat_ws(' · ', provider.name, doctor.name) AS source_label
            FROM patient_diagnoses diagnosis
            LEFT JOIN providers provider ON provider.id = diagnosis.provider_id
            LEFT JOIN provider_doctors doctor ON doctor.id = diagnosis.doctor_id
            WHERE diagnosis.patient_id = $1

            UNION ALL

            SELECT 'clinical'::text AS entity_type,
                   medication.id AS entity_id,
                   concat_ws(
                       ' · ',
                       COALESCE(medication.handelsname, medication.wirkstoff, 'Medication'),
                       medication.staerke,
                       medication.form
                   ) AS title,
                   'medication'::text AS category,
                   CASE
                       WHEN medication.superseded_at IS NOT NULL THEN 'superseded'
                       WHEN medication.on_hold THEN 'on_hold'
                       WHEN LOWER(COALESCE(medication.status, '')) IN ('aktiv', 'active') THEN 'active'
                       WHEN LOWER(COALESCE(medication.status, '')) IN ('abgesetzt', 'discontinued', 'stopped') THEN 'discontinued'
                       ELSE COALESCE(NULLIF(medication.status, ''), 'recorded')
                   END AS status,
                   medication.created_at AS happened_at,
                   concat_ws(' · ', provider.name, doctor.name) AS source_label
            FROM patient_medications medication
            LEFT JOIN providers provider ON provider.id = medication.provider_id
            LEFT JOIN provider_doctors doctor ON doctor.id = medication.doctor_id
            WHERE medication.patient_id = $1

            UNION ALL

            SELECT 'clinical'::text AS entity_type,
                   examination.id AS entity_id,
                   examination.title AS title,
                   'examination'::text AS category,
                   COALESCE(NULLIF(examination.status, ''), 'recorded') AS status,
                   examination.created_at AS happened_at,
                   concat_ws(' · ', provider.name, doctor.name) AS source_label
            FROM patient_examinations examination
            LEFT JOIN providers provider ON provider.id = examination.provider_id
            LEFT JOIN provider_doctors doctor ON doctor.id = examination.doctor_id
            WHERE examination.patient_id = $1

            UNION ALL

            SELECT 'clinical'::text AS entity_type,
                   procedure.id AS entity_id,
                   concat_ws(' · ', procedure.label, procedure.ops_code) AS title,
                   'procedure'::text AS category,
                   'recorded'::text AS status,
                   procedure.created_at AS happened_at,
                   concat_ws(' · ', provider.name, doctor.name) AS source_label
            FROM patient_procedures procedure
            LEFT JOIN providers provider ON provider.id = procedure.provider_id
            LEFT JOIN provider_doctors doctor ON doctor.id = procedure.doctor_id
            WHERE procedure.patient_id = $1

            UNION ALL

            SELECT 'clinical'::text AS entity_type,
                   warning.id AS entity_id,
                   concat_ws(' · ', warning.label, warning.reaction) AS title,
                   'allergy'::text AS category,
                   COALESCE(NULLIF(warning.severity, ''), 'active') AS status,
                   warning.created_at AS happened_at,
                   warning.kind AS source_label
            FROM patient_clinical_warnings warning
            WHERE warning.patient_id = $1

            UNION ALL

            SELECT 'clinical'::text AS entity_type,
                   narrative.id AS entity_id,
                   CASE
                       WHEN NULLIF(
                           COALESCE(
                               narrative.anamnese_aktuelle,
                               narrative.anamnese_vorgeschichte,
                               narrative.anamnese_vegetative,
                               narrative.anamnese_sozial,
                               narrative.anamnese_familie
                           ),
                           ''
                       ) IS NULL THEN 'Anamnese'
                       ELSE concat(
                           'Anamnese: ',
                           left(
                               COALESCE(
                                   narrative.anamnese_aktuelle,
                                   narrative.anamnese_vorgeschichte,
                                   narrative.anamnese_vegetative,
                                   narrative.anamnese_sozial,
                                   narrative.anamnese_familie
                               ),
                               120
                           )
                       )
                   END AS title,
                   'anamnesis'::text AS category,
                   CASE WHEN narrative.is_active THEN 'active' ELSE 'inactive' END AS status,
                   COALESCE(narrative.anamnese_at, narrative.updated_at, narrative.created_at) AS happened_at,
                   NULL::text AS source_label
            FROM patient_clinical_narrative narrative
            WHERE narrative.patient_id = $1

            UNION ALL

            SELECT 'clinical'::text AS entity_type,
                   course.id AS entity_id,
                   CASE
                       WHEN length(course.note) > 120 THEN left(course.note, 117) || '...'
                       ELSE course.note
                   END AS title,
                   'course'::text AS category,
                   'recorded'::text AS status,
                   COALESCE(
                       course.occurred_on::timestamp AT TIME ZONE 'Europe/Berlin',
                       course.created_at
                   ) AS happened_at,
                   concat_ws(' · ', provider.name, doctor.name) AS source_label
            FROM patient_clinical_verlauf course
            LEFT JOIN providers provider ON provider.id = course.provider_id
            LEFT JOIN provider_doctors doctor ON doctor.id = course.doctor_id
            WHERE course.patient_id = $1

            UNION ALL

            SELECT 'clinical'::text AS entity_type,
                   symptom.id AS entity_id,
                   symptom.beschreibung AS title,
                   'symptom'::text AS category,
                   'recorded'::text AS status,
                   symptom.created_at AS happened_at,
                   concat_ws(' · ', legacy_case.case_id, symptom.fachrichtung) AS source_label
            FROM symptome symptom
            JOIN cases legacy_case ON legacy_case.id = symptom.case_id
            LEFT JOIN leads legacy_lead
                   ON legacy_lead.id = COALESCE(legacy_case.source_lead_id, legacy_case.lead_id)
            WHERE COALESCE(legacy_case.patient_id, legacy_lead.converted_patient_id) = $1

            UNION ALL

            SELECT 'vital'::text AS entity_type,
                   vital.id AS entity_id,
                   concat_ws(
                       ' · ',
                       CASE
                           WHEN vital.bp_systolic IS NOT NULL OR vital.bp_diastolic IS NOT NULL
                           THEN concat(
                               'BP ',
                               COALESCE(trim(to_char(vital.bp_systolic, 'FM999990.##')), '—'),
                               '/',
                               COALESCE(trim(to_char(vital.bp_diastolic, 'FM999990.##')), '—')
                           )
                       END,
                       CASE WHEN vital.heart_rate IS NOT NULL THEN concat('HR ', vital.heart_rate) END,
                       CASE WHEN vital.temperature_c IS NOT NULL THEN concat('Temp ', trim(to_char(vital.temperature_c, 'FM999990.##')), ' C') END,
                       CASE WHEN vital.oxygen_saturation IS NOT NULL THEN concat('SpO2 ', trim(to_char(vital.oxygen_saturation, 'FM999990.##')), '%') END,
                       CASE WHEN vital.respiratory_rate IS NOT NULL THEN concat('RR ', vital.respiratory_rate, '/min') END,
                       CASE WHEN vital.weight_kg IS NOT NULL THEN concat(trim(to_char(vital.weight_kg, 'FM999990.##')), ' kg') END,
                       CASE WHEN vital.height_cm IS NOT NULL THEN concat(trim(to_char(vital.height_cm, 'FM999990.##')), ' cm') END,
                       CASE WHEN vital.bmi IS NOT NULL THEN concat('BMI ', trim(to_char(vital.bmi, 'FM999990.##'))) END
                   ) AS title,
                   'clinical'::text AS category,
                   'recorded'::text AS status,
                   vital.measured_at AS happened_at,
                   recorder.name AS source_label
            FROM patient_vital_measurements vital
            LEFT JOIN users recorder ON recorder.id = vital.recorded_by
            WHERE vital.patient_id = $1
        "#;
    let events_cte = if can_view_clinical {
        let mut cte = events_cte_static.to_string();
        if let Some(pos) = cte.rfind(')') {
            cte.insert_str(pos, CLINICAL_TIMELINE_BRANCH);
        }
        cte
    } else {
        events_cte_static.to_string()
    };

    let payload_sql = format!(
        r#"{events_cte},
        filtered_events AS (
            SELECT entity_type, entity_id, title, category, status, happened_at, source_label
            FROM events
            {filter_clause}
        ),
        paged_events AS (
            SELECT entity_type, entity_id, title, category, status, happened_at, source_label
            FROM filtered_events
            ORDER BY happened_at DESC, entity_type, entity_id
            LIMIT $8 OFFSET $9
        ),
        entity_facets AS (
            SELECT entity_type AS value, COUNT(*) AS count
            FROM events
            WHERE ($3::text IS NULL OR category = $3)
              AND ($4::text IS NULL OR LOWER(COALESCE(source_label, '')) = LOWER($4))
              AND ($5::text = '%%'
                    OR title ILIKE $5
                    OR category ILIKE $5
                    OR status ILIKE $5
                    OR entity_type ILIKE $5
                    OR COALESCE(source_label, '') ILIKE $5)
              AND ($6::timestamptz IS NULL OR happened_at >= $6)
            GROUP BY entity_type
        ),
        category_facets AS (
            SELECT category AS value, COUNT(*) AS count
            FROM events
            WHERE ($2::text IS NULL OR entity_type = $2)
              AND ($4::text IS NULL OR LOWER(COALESCE(source_label, '')) = LOWER($4))
              AND ($5::text = '%%'
                    OR title ILIKE $5
                    OR category ILIKE $5
                    OR status ILIKE $5
                    OR entity_type ILIKE $5
                    OR COALESCE(source_label, '') ILIKE $5)
              AND ($6::timestamptz IS NULL OR happened_at >= $6)
            GROUP BY category
        ),
        source_facets AS (
            SELECT source_label AS value, COUNT(*) AS count
            FROM events
            WHERE source_label IS NOT NULL
              AND BTRIM(source_label) <> ''
              AND ($2::text IS NULL OR entity_type = $2)
              AND ($3::text IS NULL OR category = $3)
              AND ($5::text = '%%'
                    OR title ILIKE $5
                    OR category ILIKE $5
                    OR status ILIKE $5
                    OR entity_type ILIKE $5
                    OR COALESCE(source_label, '') ILIKE $5)
              AND ($6::timestamptz IS NULL OR happened_at >= $6)
            GROUP BY source_label
        )
        SELECT
            COALESCE(
                (
                    SELECT jsonb_agg(
                        jsonb_build_object(
                            'entity_type', entity_type,
                            'entity_id', entity_id,
                            'title', title,
                            'category', category,
                            'status', status,
                            'happened_at', happened_at,
                            'source_label', source_label
                        )
                        ORDER BY happened_at DESC, entity_type, entity_id
                    )
                    FROM paged_events
                ),
                '[]'::jsonb
            ) AS items,
            (SELECT COUNT(*) FROM filtered_events) AS total,
            (
                SELECT COUNT(*)
                FROM filtered_events
                WHERE CASE
                    WHEN entity_type IN (
                        'appointment', 'case', 'order', 'service', 'service_group',
                        'task', 'workflow_task', 'communication', 'reminder',
                        'recommendation', 'translation_request', 'medical_order'
                    ) THEN LOWER(COALESCE(status, '')) NOT IN (
                        'archived', 'cancelled', 'closed', 'completed', 'expired',
                        'invoiced', 'paid', 'rejected', 'revoked', 'signed', 'terminated'
                    )
                    WHEN entity_type = 'document' THEN LOWER(COALESCE(status, '')) = 'draft'
                    WHEN entity_type = 'contract' THEN LOWER(COALESCE(status, '')) IN ('draft', 'sent', 'pending')
                    WHEN entity_type = 'invoice' THEN LOWER(COALESCE(status, '')) IN ('draft', 'sent', 'overdue', 'partially_paid')
                    WHEN entity_type = 'quote' THEN LOWER(COALESCE(status, '')) IN ('draft', 'sent')
                    WHEN entity_type = 'service_package_consumption' THEN LOWER(COALESCE(status, '')) = 'pending'
                    WHEN entity_type = 'compliance' THEN LOWER(COALESCE(status, '')) IN ('open', 'in_progress')
                    ELSE false
                END
            ) AS open,
            (
                SELECT COUNT(*)
                FROM filtered_events
                WHERE happened_at >= now() - interval '30 days'
                  AND happened_at <= now()
            ) AS recent,
            COALESCE(
                (
                    SELECT jsonb_agg(
                        jsonb_build_object('entity_type', value, 'count', count)
                        ORDER BY count DESC, value
                    )
                    FROM entity_facets
                ),
                '[]'::jsonb
            ) AS entity_counts,
            COALESCE(
                (
                    SELECT jsonb_agg(
                        jsonb_build_object('value', value, 'count', count)
                        ORDER BY value
                    )
                    FROM category_facets
                ),
                '[]'::jsonb
            ) AS category_facets,
            COALESCE(
                (
                    SELECT jsonb_agg(
                        jsonb_build_object('value', value, 'count', count)
                        ORDER BY value
                    )
                    FROM source_facets
                ),
                '[]'::jsonb
            ) AS source_facets"#
    );
    let payload = sqlx::query(sqlx::AssertSqlSafe::<&str>(&payload_sql))
        .bind(patient_uuid)
        .bind(entity_type)
        .bind(category)
        .bind(source)
        .bind(&search_pattern)
        .bind(range_cutoff)
        .bind(can_view_financial)
        .bind(limit)
        .bind(offset)
        .bind(can_view_appointments)
        .bind(can_view_medical)
        .bind(interpreter_team_scope)
        .bind(can_view_compliance)
        .bind(visible_document_ids.as_deref())
        .bind(auth.user_id)
        .bind(auth.role == Role::Billing)
        .bind(linked_patient_requires_assignment)
        .bind(&linked_patient_baseline_ids)
        .bind(&linked_allowed_record_ids)
        .bind(&linked_record_rule_ids)
        .bind(linked_all_view_decision)
        .fetch_one(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = %patient_uuid, "Failed to load patient timeline");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load patient timeline",
            )
        })?;

    let items = payload
        .try_get::<Value, _>("items")
        .unwrap_or_else(|_| serde_json::json!([]));
    let total = payload.try_get::<i64, _>("total").unwrap_or(0);
    let open = payload.try_get::<i64, _>("open").unwrap_or(0);
    let recent = payload.try_get::<i64, _>("recent").unwrap_or(0);
    let entity_counts = payload
        .try_get::<Value, _>("entity_counts")
        .unwrap_or_else(|_| serde_json::json!([]));
    let category_facets = payload
        .try_get::<Value, _>("category_facets")
        .unwrap_or_else(|_| serde_json::json!([]));
    let source_facets = payload
        .try_get::<Value, _>("source_facets")
        .unwrap_or_else(|_| serde_json::json!([]));
    let item_count = items.as_array().map_or(0, Vec::len) as i64;

    Ok(Json(serde_json::json!({
        "items": items,
        "total": total,
        "limit": limit,
        "offset": offset,
        "has_more": offset + item_count < total,
        "summary": {
            "total": total,
            "open": open,
            "recent": recent,
            "entity_counts": entity_counts,
        },
        "facets": {
            "categories": category_facets,
            "sources": source_facets,
        },
    })))
}

async fn assign_patient(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Json(body): Json<AssignRequest>,
) -> impl IntoResponse {
    if !can_manage_assignment(auth.role) {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }

    let exists = sqlx::query_scalar!(
        r#"SELECT EXISTS(SELECT 1 FROM patients WHERE id = $1) AS "e!""#,
        patient_uuid
    )
    .fetch_one(&state.db)
    .await
    .unwrap_or(false);

    if !exists {
        return Err(err(StatusCode::NOT_FOUND, "Patient not found"));
    }

    if !has_patient_edit_access(&state, &auth, patient_uuid).await? {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }

    let target_user = sqlx::query("SELECT id, name, role, is_active FROM users WHERE id = $1")
        .bind(body.user_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, user_id = %body.user_id, "Failed to load target user");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate assignment target",
            )
        })?
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "User not found"))?;

    let target_role = target_user.try_get::<String, _>("role").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate assignment target",
        )
    })?;
    let target_active = target_user.try_get::<bool, _>("is_active").unwrap_or(false);

    if !target_active {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Cannot assign inactive user",
        ));
    }

    if !assignment_allowed(auth.role, &target_role) {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "This role cannot assign the selected user role",
        ));
    }

    // Blocked, terminated or AVV-less interpreters take no new patients
    // (owner decision 2026-09-28, Q11).
    if matches!(target_role.as_str(), "interpreter" | "teamlead_interpreter") {
        match crate::services::assignment_eligibility::interpreter_block_reason(
            &state.db,
            body.user_id,
        )
        .await
        {
            Ok(None) => {}
            Ok(Some(reason)) => return Err(err(StatusCode::UNPROCESSABLE_ENTITY, reason)),
            Err(e) => {
                tracing::error!(error = %e, user_id = %body.user_id, "Failed to check interpreter status");
                return Err(err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate assignment target",
                ));
            }
        }
    }

    let assignment_already_active = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1
               FROM patient_assignments
               WHERE patient_id = $1
                 AND user_id = $2
                 AND revoked_at IS NULL
           )"#,
    )
    .bind(patient_uuid)
    .bind(body.user_id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, user_id = %body.user_id, "Failed to inspect existing patient assignment");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate assignment target",
        )
    })?;

    let patient_context =
        load_patient_assignment_notification_context(&state, patient_uuid).await?;

    // A manual assignment never expires; it also takes over an interpreter's
    // booking link, which would otherwise end with the booking, and lifts an
    // earlier manual revocation.
    sqlx::query(
        "INSERT INTO patient_assignments (patient_id, user_id, assigned_by, source)
         VALUES ($1, $2, $3, 'manual')
         ON CONFLICT (patient_id, user_id) DO UPDATE
         SET revoked_at = NULL, assigned_by = $3, assigned_at = now(), source = 'manual',
             manually_revoked_at = NULL, revoked_by = NULL",
    )
    .bind(patient_uuid)
    .bind(body.user_id)
    .bind(auth.user_id)
    .execute(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "Failed to assign patient");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to assign patient",
        )
    })?;

    if !assignment_already_active {
        insert_patient_assignment_notification(
            &state,
            body.user_id,
            "patient_assignment",
            format!("New patient assignment: {}", patient_context.patient_name),
            format!(
                "You were assigned to patient {} ({}).",
                patient_context.patient_name, patient_context.patient_code
            ),
            json!({
                "patient_name": patient_context.patient_name,
                "patient_code": patient_context.patient_code,
            }),
            patient_uuid,
        )
        .await?;
    }

    state.audit_sender.try_send(audit::domain_event(
        "assign_patient",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        serde_json::json!({
            "assigned_to": body.user_id,
            "assigned_role": target_role,
        }),
    ));

    tracing::info!(by = %auth.user_id, patient = %patient_uuid, to = %body.user_id, "Patient assigned");

    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.assigned",
        patient_uuid,
        serde_json::json!({ "assigned_user_id": body.user_id }),
    )
    .await;

    Ok(Json(serde_json::json!({"ok": true})))
}

#[allow(clippy::result_large_err)]
fn validate_relation_request(
    body: &UpsertRelationRequest,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    if let Err(message) = validate_relation_payload_fields(body) {
        return Err(err(StatusCode::UNPROCESSABLE_ENTITY, message));
    }

    if let Some(related_patient_id) = body.related_patient_id
        && related_patient_id == patient_id
    {
        return Err(err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Patient relation cannot point to the same patient",
        ));
    }

    Ok(())
}

async fn ensure_related_patient_usable(
    state: &AppState,
    auth: &AuthUser,
    related_patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    let exists = sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM patients WHERE id = $1)")
    .bind(related_patient_id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, related_patient_id = %related_patient_id, "Failed to validate related patient");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate related patient",
        )
    })?;

    if !exists {
        return Err(err(StatusCode::NOT_FOUND, "Related patient not found"));
    }

    if has_patient_use_access(state, auth, related_patient_id).await? {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
    }
}

/// Whether the caller reads the patient's clinical record: diagnoses,
/// medication, findings, procedures, allergies/CAVE, anamnesis and course,
/// vital signs, lab results, vaccinations, the case anamnesis and the PDFs
/// built from them. It needs `patients.medical.view`, and the interpreter
/// never reads it, whatever its patient assignment (manual or from a
/// booking): its medical scope is the briefing of its own appointment and the
/// documents released to it (owner decision 2026-09-28,
/// docs/backlog/02_rbac-matrix_ua.md). The team lead's medical fields are
/// system-locked the same way (QA E-42): the capability serves his team's
/// appointments, not the clinical record (QA 2026-11-01 E2).
fn can_read_clinical_record(auth: &AuthUser) -> bool {
    auth.can(Capability::PatientsMedicalView)
        && !matches!(auth.role, Role::Interpreter | Role::TeamleadInterpreter)
}

/// Who reads the clinical card sections (card entries, medical orders, risk
/// scores): the roles that write them plus the CEO assistant, who reads the
/// whole patient card read-only (owner decision 2026-10-11). The write routes
/// keep `Ceo` and `PatientManager` only.
pub(crate) const CLINICAL_SECTION_READ_ROLES: &[Role] =
    &[Role::Ceo, Role::PatientManager, Role::CeoAssistant];

/// 403 unless [`can_read_clinical_record`].
#[allow(clippy::result_large_err)]
pub(crate) fn require_clinical_record_access(
    auth: &AuthUser,
) -> Result<(), axum::response::Response> {
    if can_read_clinical_record(auth) {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
    }
}

async fn ensure_patient_visible(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    let exists =
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM patients WHERE id = $1)")
            .bind(patient_id)
            .fetch_one(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, patient_id = %patient_id, "Failed to validate patient");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate patient",
                )
            })?;

    if !exists {
        return Err(err(StatusCode::NOT_FOUND, "Patient not found"));
    }

    if has_patient_access(state, auth, patient_id).await? {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
    }
}

async fn ensure_patient_editable(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    let exists =
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM patients WHERE id = $1)")
            .bind(patient_id)
            .fetch_one(&state.db)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, patient_id = %patient_id, "Failed to validate patient");
                err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to validate patient access",
                )
            })?;

    if !exists {
        return Err(err(StatusCode::NOT_FOUND, "Patient not found"));
    }

    if has_patient_edit_access(state, auth, patient_id).await? {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
    }
}

fn build_relation_json(row: sqlx::postgres::PgRow, linked_patient_visible: bool) -> Value {
    let related_first = linked_patient_visible
        .then(|| {
            row.try_get::<Option<String>, _>("related_first_name")
                .unwrap_or_default()
        })
        .flatten();
    let related_last = linked_patient_visible
        .then(|| {
            row.try_get::<Option<String>, _>("related_last_name")
                .unwrap_or_default()
        })
        .flatten();
    let related_name = row.try_get::<String, _>("related_name").unwrap_or_default();
    let related_display_name = match (related_first, related_last) {
        (Some(first), Some(last)) if !first.is_empty() || !last.is_empty() => {
            format!("{first} {last}").trim().to_string()
        }
        (Some(first), None) if !first.is_empty() => first,
        (None, Some(last)) if !last.is_empty() => last,
        _ => related_name.clone(),
    };
    // The organisation box: a patient record is a person; a separate contact
    // without an answer (a row from before the box, a relation of the
    // patient creation or the lead conversion) shows how it is screened —
    // by the legal form in its name — until staff save it.
    let linked = row
        .try_get::<Option<Uuid>, _>("related_patient_id")
        .unwrap_or_default()
        .is_some();
    let is_organisation = !linked
        && row
            .try_get::<Option<bool>, _>("is_organisation")
            .unwrap_or_default()
            .unwrap_or_else(|| {
                crate::sanctions::screening::contact_name_is_organisation(&related_name)
            });

    serde_json::json!({
        "id": row.try_get::<Uuid, _>("id").unwrap_or_else(|_| Uuid::nil()),
        "patient_id": row.try_get::<Uuid, _>("patient_id").unwrap_or_else(|_| Uuid::nil()),
        "related_patient_id": linked_patient_visible.then(|| row.try_get::<Option<Uuid>, _>("related_patient_id").unwrap_or_default()).flatten(),
        "related_patient_pid": linked_patient_visible.then(|| row.try_get::<Option<String>, _>("related_patient_pid").unwrap_or_default()).flatten(),
        "related_name": related_name,
        "related_display_name": related_display_name,
        "relation_type": row.try_get::<String, _>("relation_type").unwrap_or_default(),
        "is_emergency_contact": row.try_get::<bool, _>("is_emergency_contact").unwrap_or(false),
        "phone": row.try_get::<Option<String>, _>("phone").unwrap_or_default(),
        "notes": row.try_get::<Option<String>, _>("notes").unwrap_or_default(),
        "email": row.try_get::<Option<String>, _>("email").unwrap_or_default(),
        "address_supplement": row.try_get::<Option<String>, _>("address_supplement").unwrap_or_default(),
        "address_street": row.try_get::<Option<String>, _>("address_street").unwrap_or_default(),
        "address_zip": row.try_get::<Option<String>, _>("address_zip").unwrap_or_default(),
        "address_city": row.try_get::<Option<String>, _>("address_city").unwrap_or_default(),
        "address_country": row.try_get::<Option<String>, _>("address_country").unwrap_or_default(),
        "is_default_payer": row.try_get::<bool, _>("is_default_payer").unwrap_or(false),
        "is_organisation": is_organisation,
        // The relation's own date of birth and ISO citizenships (written by
        // the lead conversion); same visibility as its other contact fields.
        "birth_date": row.try_get::<Option<chrono::NaiveDate>, _>("birth_date").unwrap_or_default().map(|date| date.format("%Y-%m-%d").to_string()),
        "citizenships": row.try_get::<Vec<String>, _>("citizenships").unwrap_or_default(),
        "created_at": row.try_get::<chrono::DateTime<chrono::Utc>, _>("created_at").map(|value| value.to_rfc3339()).unwrap_or_default(),
    })
}

fn err(status: StatusCode, message: &str) -> axum::response::Response {
    (status, Json(serde_json::json!({ "error": status.canonical_reason().unwrap_or("error"), "message": message }))).into_response()
}

struct PatientAssignmentNotificationContext {
    patient_code: String,
    patient_name: String,
}

async fn load_patient_assignment_notification_context(
    state: &AppState,
    patient_id: Uuid,
) -> Result<PatientAssignmentNotificationContext, axum::response::Response> {
    let row = sqlx::query(
        r#"SELECT patient_id, first_name, last_name
           FROM patients
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "Failed to load patient assignment notification context");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to build patient assignment notification",
        )
    })?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "Patient not found"))?;

    let patient_code = row.try_get::<String, _>("patient_id").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to build patient assignment notification",
        )
    })?;
    let first_name = row.try_get::<String, _>("first_name").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to build patient assignment notification",
        )
    })?;
    let last_name = row.try_get::<String, _>("last_name").map_err(|_| {
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to build patient assignment notification",
        )
    })?;
    let patient_name = format!("{first_name} {last_name}").trim().to_string();

    Ok(PatientAssignmentNotificationContext {
        patient_code,
        patient_name,
    })
}

/// `params` carries the facts the UI words the notice from in its language;
/// `title`/`body` are the English fallback.
async fn insert_patient_assignment_notification(
    state: &AppState,
    user_id: Uuid,
    kind: &str,
    title: String,
    body: String,
    params: Value,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    let notification_id = sqlx::query_scalar::<_, Uuid>(
        r#"INSERT INTO user_notifications (user_id, kind, title, body, entity_type, entity_id, params)
           VALUES ($1, $2, $3, $4, 'patient', $5, $6)
           RETURNING id"#,
    )
    .bind(user_id)
    .bind(kind)
    .bind(title)
    .bind(body)
    .bind(patient_id)
    .bind(params)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, user_id = %user_id, patient_id = %patient_id, "Failed to insert patient assignment notification");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to notify assigned user",
        )
    })?;

    crate::realtime::publish_notification_event(
        state,
        user_id,
        "notification.created",
        Some(notification_id),
        serde_json::json!({ "entity_type": "patient", "entity_id": patient_id }),
    )
    .await;

    Ok(())
}

fn can_manage_assignment(role: Role) -> bool {
    if role.has_full_access() {
        return true;
    }

    matches!(role, Role::PatientManager | Role::TeamleadInterpreter)
}

fn assignment_allowed(assigner_role: Role, target_role: &str) -> bool {
    if assigner_role.has_full_access() {
        return matches!(
            target_role,
            "patient_manager" | "teamlead_interpreter" | "interpreter" | "concierge"
        );
    }

    match assigner_role {
        Role::PatientManager => {
            matches!(
                target_role,
                "teamlead_interpreter" | "interpreter" | "concierge"
            )
        }
        Role::TeamleadInterpreter => matches!(target_role, "interpreter"),
        _ => false,
    }
}

pub(crate) async fn has_patient_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<bool, axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(true);
    }

    let decision =
        resolve_explicit_patient_access(state, auth, patient_id, AccessCapability::View).await?;
    match decision {
        ResourceAccessDecision::Allow(_) => return Ok(true),
        ResourceAccessDecision::DenySystemBoundary | ResourceAccessDecision::Deny(_) => {
            return Ok(false);
        }
        ResourceAccessDecision::NoExplicitRule => {}
    }

    has_baseline_patient_access(state, auth, patient_id).await
}

/// Assignment-scoped patient access that also honors explicit per-user/profile
/// `DENY` rules without allowing a `View` allow-rule to widen assignment scope.
/// Runs a single assignment lookup instead of querying twice.
pub(crate) async fn has_assigned_patient_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<bool, axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(true);
    }

    match resolve_explicit_patient_access(state, auth, patient_id, AccessCapability::View).await? {
        ResourceAccessDecision::DenySystemBoundary | ResourceAccessDecision::Deny(_) => {
            return Ok(false);
        }
        ResourceAccessDecision::NoExplicitRule if !auth.can(Capability::PatientsView) => {
            return Ok(false);
        }
        ResourceAccessDecision::Allow(_) | ResourceAccessDecision::NoExplicitRule => {}
    }

    access::has_active_patient_assignment(&state.db, patient_id, auth.user_id)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = %patient_id, "Failed to validate patient assignment");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate patient access",
            )
        })
}

pub(crate) async fn ensure_assigned_patient_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    if has_assigned_patient_access(state, auth, patient_id).await? {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
    }
}

/// Billing/package patient access: CEO always has access; CEO Assistant and
/// Billing follow canonical [`has_patient_access`] (so explicit `DENY` rules on
/// sensitive/VIP patients are enforced); other staff roles require both an
/// active assignment and absence of an explicit `DENY`.
pub(crate) async fn has_billing_patient_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<bool, axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(true);
    }
    if matches!(auth.role, Role::CeoAssistant | Role::Billing) {
        return has_patient_access(state, auth, patient_id).await;
    }
    has_assigned_patient_access(state, auth, patient_id).await
}

pub(crate) async fn ensure_billing_patient_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    if has_billing_patient_access(state, auth, patient_id).await? {
        Ok(())
    } else {
        Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"))
    }
}

/// Art. 18 DSGVO: once a restriction request is executed the record may still
/// be stored and read, but no longer changed. Every patient mutation goes
/// through `has_patient_edit_access`, so the block lives here; only compliance
/// (lifting the restriction, erasure) writes around it.
///
/// Art. 17 DSGVO: an anonymised record is what is left after erasure (kept
/// for commercial records only). It is not reactivated or filled with new
/// personal data, so it is locked the same way.
pub(crate) async fn ensure_patient_processing_not_restricted(
    state: &AppState,
    patient_id: Uuid,
) -> Result<(), axum::response::Response> {
    let flags = sqlx::query_as::<_, (bool, bool)>(
        r#"SELECT COALESCE((legal_status->>'processing_restricted')::boolean, false),
                  (legal_status->>'anonymized_at') IS NOT NULL
           FROM patients
           WHERE id = $1"#,
    )
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_id, "Failed to read processing restriction");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate patient access",
        )
    })?;

    match flags {
        Some((_, true)) => Err(err(StatusCode::LOCKED, "patient record is anonymized")),
        Some((true, false)) => Err(err(StatusCode::LOCKED, "patient processing is restricted")),
        _ => Ok(()),
    }
}

/// Art. 18 DSGVO scope beyond editing the record (owner decision 2026-09-28):
/// a restricted patient gets no new appointments or orders, no document shares
/// to staff, interpreters or third parties, no translation assignment and no
/// translated documents (so nothing is released to the portal automatically).
/// Handing an existing document to the patient themselves stays possible, and
/// so does deactivating the file. `blocked` names the refused action in the
/// 423 message; an anonymised record is refused the same way.
pub(crate) async fn ensure_patient_processing_allows(
    state: &AppState,
    patient_id: Uuid,
    blocked: &str,
) -> Result<(), axum::response::Response> {
    match ensure_patient_processing_not_restricted(state, patient_id).await {
        Err(response) if response.status() == StatusCode::LOCKED => {
            let anonymized = sqlx::query_scalar::<_, bool>(
                "SELECT (legal_status->>'anonymized_at') IS NOT NULL FROM patients WHERE id = $1",
            )
            .bind(patient_id)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten()
            .unwrap_or(false);
            Err(err(
                StatusCode::LOCKED,
                &if anonymized {
                    format!(
                        "The patient record is anonymized (Art. 17 DSGVO): {blocked} is not possible"
                    )
                } else {
                    format!(
                        "Processing of this patient's data is restricted (Art. 18 DSGVO): {blocked} is not possible until the restriction is lifted"
                    )
                },
            ))
        }
        other => other,
    }
}

pub(crate) async fn has_patient_edit_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<bool, axum::response::Response> {
    ensure_patient_processing_not_restricted(state, patient_id).await?;
    has_patient_secondary_capability_access(state, auth, patient_id, AccessCapability::Edit).await
}

async fn has_patient_use_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<bool, axum::response::Response> {
    has_patient_secondary_capability_access(state, auth, patient_id, AccessCapability::Use).await
}

async fn has_patient_secondary_capability_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    capability: AccessCapability,
) -> Result<bool, axum::response::Response> {
    if !has_patient_access(state, auth, patient_id).await? {
        return Ok(false);
    }
    if auth.role == Role::Ceo {
        return Ok(true);
    }

    let decision = resolve_explicit_patient_access(state, auth, patient_id, capability).await?;
    match decision {
        ResourceAccessDecision::Allow(_) => Ok(true),
        ResourceAccessDecision::DenySystemBoundary | ResourceAccessDecision::Deny(_) => Ok(false),
        ResourceAccessDecision::NoExplicitRule => {
            has_baseline_patient_access(state, auth, patient_id).await
        }
    }
}

async fn resolve_explicit_patient_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    capability: AccessCapability,
) -> Result<ResourceAccessDecision, axum::response::Response> {
    resolve_explicit_resource_access(
        &state.db,
        auth.user_id,
        auth.role,
        ResourceAccessRequest {
            resource_type: ResourceType::Patient,
            resource_id: patient_id,
            capability,
            // Patient field sensitivity remains governed by field_access_policies.
            is_medical: false,
        },
    )
    .await
    .map_err(|e| {
        tracing::error!(
            error = %e,
            user_id = %auth.user_id,
            patient_id = %patient_id,
            ?capability,
            "Failed to resolve explicit patient access"
        );
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to validate patient access",
        )
    })
}

async fn has_baseline_patient_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<bool, axum::response::Response> {
    if auth.role == Role::Ceo {
        return Ok(true);
    }

    // Roles without the PatientsView capability (e.g. Sales, ItAdmin) never
    // receive baseline patient access even though they are not in the
    // assignment-scoped role list (RBAC-01).
    if !auth.can(Capability::PatientsView) {
        return Ok(false);
    }

    if !access::requires_patient_assignment(auth.role) {
        return Ok(true);
    }

    let has_assignment = access::has_active_patient_assignment(&state.db, patient_id, auth.user_id)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = %patient_id, "Failed to validate patient assignment");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate patient access")
        })?;
    if has_assignment || auth.role != Role::Concierge {
        return Ok(has_assignment);
    }

    access::has_active_concierge_task_patient_access(&state.db, patient_id, auth.user_id)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, patient_id = %patient_id, "Failed to validate Concierge task patient access");
            err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to validate patient access")
        })
}

async fn load_patient_field_policies(
    state: &AppState,
    auth: &AuthUser,
) -> Result<HashMap<String, FieldPolicy>, axum::response::Response> {
    // Only full-access roles (CEO) bypass field_access_policies; PatientManager
    // respects CEO-configured field policies just like every other staff role (RBAC-04).
    if auth.role.has_full_access() {
        return Ok(HashMap::new());
    }

    let Some(role_name) = access::role_db_name(auth.role) else {
        return Ok(HashMap::new());
    };

    let rows = sqlx::query(
        r#"SELECT field_name, access_level, condition_type
           FROM field_access_policies
           WHERE role = $1
             AND entity_type = 'patient'"#,
    )
    .bind(role_name)
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, role = role_name, "Failed to load patient field policies");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to load access policies",
        )
    })?;

    let mut policies = HashMap::with_capacity(rows.len());
    for row in rows {
        let field_name: String = row.try_get("field_name").map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode access policy",
            )
        })?;
        let access_level: String = row.try_get("access_level").map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode access policy",
            )
        })?;
        let condition_type = row.try_get("condition_type").map_err(|_| {
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to decode access policy",
            )
        })?;

        policies.insert(
            field_name,
            FieldPolicy {
                access_level,
                condition_type,
            },
        );
    }

    Ok(policies)
}

#[derive(Debug)]
struct PatientSummaryInput {
    id: Uuid,
    patient_id: String,
    title: Option<String>,
    first_name: String,
    last_name: String,
    birth_date: chrono::NaiveDate,
    gender: String,
    nationality: Option<String>,
    residence_country: Option<String>,
    languages: Vec<String>,
    functional_labels: Vec<String>,
    phone_primary: Option<String>,
    email: Option<String>,
    insurance_provider: Option<String>,
    insurance_type: Option<String>,
    is_active: bool,
    lifecycle_status: String,
    account_balance: Option<String>,
    account_balance_currency: Option<String>,
    account_balance_side: Option<String>,
    created_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug)]
struct PatientDetailInput {
    id: Uuid,
    patient_id: String,
    title: Option<String>,
    first_name: String,
    last_name: String,
    birth_date: chrono::NaiveDate,
    gender: String,
    nationality: Option<String>,
    residence_country: Option<String>,
    languages: Vec<String>,
    functional_labels: Vec<String>,
    phone_primary: Option<String>,
    phone_secondary: Option<String>,
    email: Option<String>,
    contacts: Vec<PatientContactInput>,
    address_supplement: Option<String>,
    address_street: Option<String>,
    address_city: Option<String>,
    address_zip: Option<String>,
    address_country: Option<String>,
    insurance_provider: Option<String>,
    insurance_number: Option<String>,
    insurance_type: Option<String>,
    emergency_contact_name: Option<String>,
    emergency_contact_phone: Option<String>,
    emergency_contact_relation: Option<String>,
    passport_number: Option<String>,
    passport_expiry: Option<chrono::NaiveDate>,
    // The identity document the conversion copied from the lead's GwG
    // statement (QA 2026-10-25); shown with the passport number.
    id_document_type: Option<String>,
    id_issuing_authority: Option<String>,
    id_issuing_country: Option<String>,
    id_issued_on: Option<chrono::NaiveDate>,
    intake_profile: serde_json::Value,
    source_lead_id: Option<Uuid>,
    lead_snapshot: serde_json::Value,
    legal_status: serde_json::Value,
    clinical_warnings: Option<String>,
    notes: Option<String>,
    is_active: bool,
    lifecycle_status: String,
    created_at: chrono::DateTime<chrono::Utc>,
    updated_at: chrono::DateTime<chrono::Utc>,
}

/// The patient's portal login in the list (`null` without one), like the
/// login row of the leads table.
fn patient_portal_account_summary(row: &PgRow) -> Value {
    match row
        .try_get::<Option<Uuid>, _>("portal_user_id")
        .ok()
        .flatten()
    {
        Some(user_id) => json!({
            "user_id": user_id,
            "email": row.try_get::<Option<String>, _>("portal_email").ok().flatten(),
            "is_active": row
                .try_get::<Option<bool>, _>("portal_active")
                .ok()
                .flatten()
                .unwrap_or(false),
            "password_change_pending": row
                .try_get::<Option<bool>, _>("portal_password_change_pending")
                .ok()
                .flatten()
                .unwrap_or(false),
            "last_login_at": row
                .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("portal_last_login_at")
                .ok()
                .flatten(),
            "login_emailed_at": row
                .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("portal_login_emailed_at")
                .ok()
                .flatten(),
            // An open «Passwort vergessen?» request of the login.
            "access_requested_at": row
                .try_get::<Option<chrono::DateTime<chrono::Utc>>, _>("portal_access_requested_at")
                .ok()
                .flatten(),
            "login_email_delivery": row
                .try_get::<Option<String>, _>("portal_login_email_delivery")
                .ok()
                .flatten(),
        }),
        None => Value::Null,
    }
}

/// The patient's current subscription — the account type (owner request
/// 2026-10-05): GMED One, GMED Reserve or the organisation of a treatment.
fn patient_subscription_summary(row: &PgRow) -> Value {
    match row
        .try_get::<Option<String>, _>("subscription_package_key")
        .ok()
        .flatten()
    {
        Some(package_key) => json!({
            "kind": crate::routes::service_packages::subscription_kind(&package_key),
            "package_key": package_key,
            "name": row.try_get::<Option<String>, _>("subscription_name").ok().flatten(),
            "status": row.try_get::<Option<String>, _>("subscription_status").ok().flatten(),
            "starts_on": row
                .try_get::<Option<chrono::NaiveDate>, _>("subscription_starts_on")
                .ok()
                .flatten(),
            "ends_on": row
                .try_get::<Option<chrono::NaiveDate>, _>("subscription_ends_on")
                .ok()
                .flatten(),
        }),
        None => Value::Null,
    }
}

fn build_patient_summary_json(
    auth: &AuthUser,
    policies: &HashMap<String, FieldPolicy>,
    patient: PatientSummaryInput,
) -> Value {
    let mut data = Map::new();
    data.insert("id".to_string(), Value::String(patient.id.to_string()));
    data.insert("patient_id".to_string(), Value::String(patient.patient_id));
    data.insert("gender".to_string(), Value::String(patient.gender));
    data.insert("is_active".to_string(), Value::Bool(patient.is_active));
    data.insert(
        "lifecycle_status".to_string(),
        Value::String(patient.lifecycle_status),
    );
    data.insert(
        "created_at".to_string(),
        Value::String(patient.created_at.to_rfc3339()),
    );
    if let Some(account_balance) = patient.account_balance {
        data.insert(
            "account_balance".to_string(),
            Value::String(account_balance),
        );
    }
    if let Some(account_balance_currency) = patient.account_balance_currency {
        data.insert(
            "account_balance_currency".to_string(),
            Value::String(account_balance_currency),
        );
    }
    if let Some(account_balance_side) = patient.account_balance_side {
        data.insert(
            "account_balance_side".to_string(),
            Value::String(account_balance_side),
        );
    }

    insert_name_fields(
        &mut data,
        auth,
        policies,
        patient.title,
        patient.first_name,
        patient.last_name,
    );
    insert_birth_date(&mut data, auth, policies, patient.birth_date);
    insert_phone_fields(&mut data, auth, policies, patient.phone_primary, None);
    insert_email_field(&mut data, auth, policies, patient.email);
    insert_nationality_fields(
        &mut data,
        auth,
        policies,
        patient.nationality,
        patient.residence_country,
    );
    insert_languages_field(&mut data, auth, policies, patient.languages);
    insert_functional_labels_field(&mut data, auth, policies, patient.functional_labels);
    insert_insurance_fields(
        &mut data,
        auth,
        policies,
        patient.insurance_provider,
        None,
        patient.insurance_type,
    );

    Value::Object(data)
}

fn build_patient_detail_json(
    auth: &AuthUser,
    policies: &HashMap<String, FieldPolicy>,
    patient: PatientDetailInput,
) -> Value {
    let mut data = build_patient_summary_json(
        auth,
        policies,
        PatientSummaryInput {
            id: patient.id,
            patient_id: patient.patient_id,
            title: patient.title.clone(),
            first_name: patient.first_name.clone(),
            last_name: patient.last_name.clone(),
            birth_date: patient.birth_date,
            gender: patient.gender.clone(),
            nationality: patient.nationality.clone(),
            residence_country: patient.residence_country.clone(),
            languages: patient.languages.clone(),
            functional_labels: patient.functional_labels.clone(),
            phone_primary: patient.phone_primary.clone(),
            email: patient.email.clone(),
            insurance_provider: patient.insurance_provider.clone(),
            insurance_type: patient.insurance_type.clone(),
            is_active: patient.is_active,
            lifecycle_status: patient.lifecycle_status.clone(),
            account_balance: None,
            account_balance_currency: None,
            account_balance_side: None,
            created_at: patient.created_at,
        },
    );

    if let Value::Object(ref mut map) = data {
        map.insert(
            "updated_at".to_string(),
            Value::String(patient.updated_at.to_rfc3339()),
        );

        // The CEO Assistant reads the whole card, read-only (owner decision
        // 2026-10-11); changes stay refused by `patients.edit`.
        if auth.role.has_full_access()
            || matches!(
                auth.role,
                Role::PatientManager | Role::Concierge | Role::CeoAssistant
            )
        {
            insert_optional_string(map, "address_supplement", patient.address_supplement);
            insert_optional_string(map, "address_street", patient.address_street);
            insert_optional_string(map, "address_city", patient.address_city);
            insert_optional_string(map, "address_zip", patient.address_zip);
            insert_optional_string(map, "address_country", patient.address_country);
            insert_optional_string(map, "passport_number", patient.passport_number);
            insert_optional_string(map, "id_document_type", patient.id_document_type);
            insert_optional_string(map, "id_issuing_authority", patient.id_issuing_authority);
            insert_optional_string(map, "id_issuing_country", patient.id_issuing_country);
            map.insert(
                "id_issued_on".to_string(),
                patient
                    .id_issued_on
                    .map(|date| Value::String(date.to_string()))
                    .unwrap_or(Value::Null),
            );
            {
                let (status, days) =
                    passport_compliance_status(patient.passport_expiry, crate::app_time::today());
                map.insert(
                    "passport_expiry".to_string(),
                    patient
                        .passport_expiry
                        .map(|expiry| Value::String(expiry.to_string()))
                        .unwrap_or(Value::Null),
                );
                map.insert(
                    "passport_status".to_string(),
                    Value::String(status.to_string()),
                );
                map.insert(
                    "passport_expired".to_string(),
                    Value::Bool(status == "expired"),
                );
                map.insert(
                    "passport_expiring".to_string(),
                    Value::Bool(status == "expiring"),
                );
                map.insert(
                    "passport_days_until_expiry".to_string(),
                    days.map(Value::from).unwrap_or(Value::Null),
                );
            }
            insert_optional_string(
                map,
                "emergency_contact_name",
                patient.emergency_contact_name,
            );
            insert_optional_string(
                map,
                "emergency_contact_phone",
                patient.emergency_contact_phone,
            );
            insert_optional_string(
                map,
                "emergency_contact_relation",
                patient.emergency_contact_relation,
            );
            // The concierge reads the signed/verified flags, never AML data, PEP
            // facts, the payer declaration or legal notes (RBAC matrix, QA 2026-10-31).
            let mut legal_status = patient.legal_status;
            if auth.role == Role::Concierge
                && let Value::Object(fields) = &mut legal_status
            {
                fields.retain(|key, _| {
                    !["aml", "pep", "payer", "sanction", "notes"]
                        .iter()
                        .any(|closed| key.contains(closed))
                });
            }
            map.insert("legal_status".to_string(), legal_status);
            if auth.role != Role::Concierge {
                map.insert("intake_profile".to_string(), patient.intake_profile);
                map.insert(
                    "source_lead_id".to_string(),
                    patient
                        .source_lead_id
                        .map(|value| Value::String(value.to_string()))
                        .unwrap_or(Value::Null),
                );
                map.insert("lead_snapshot".to_string(), patient.lead_snapshot);
                insert_internal_notes_field(map, auth, policies, patient.notes);
            }
            insert_insurance_fields(
                map,
                auth,
                policies,
                patient.insurance_provider,
                patient.insurance_number,
                patient.insurance_type,
            );
            insert_phone_fields(
                map,
                auth,
                policies,
                patient.phone_primary,
                patient.phone_secondary,
            );
            insert_patient_contacts_field(map, auth, policies, patient.contacts);
        }

        insert_clinical_warnings_field(map, auth, policies, patient.clinical_warnings);
        map.insert(
            "hidden_fields".to_string(),
            json!(patient_detail_hidden_fields(auth, policies)),
        );
    }

    data
}

/// The field groups of the patient card the caller's role does not receive.
/// A hidden field is left out of the payload, which reads like "not set"; the
/// card shows "hidden" for these groups instead of empty or negative values
/// (an interpreter saw "not set" for the insurance and a legal status "not
/// started 0/5", QA B-14, 2026-10-11). Mirrors the inserts above.
fn patient_detail_hidden_fields(
    auth: &AuthUser,
    policies: &HashMap<String, FieldPolicy>,
) -> Vec<&'static str> {
    let full_access = auth.role.has_full_access();
    let mut hidden = Vec::new();
    for (policy, group) in [
        ("name", "name"),
        ("birth_date", "birth_date"),
        ("phone", "phone"),
        ("email", "email"),
        ("nationality", "nationality"),
        ("languages", "languages"),
        ("functional_labels", "functional_labels"),
        ("insurance", "insurance"),
    ] {
        if matches!(
            field_access(policies, policy, full_access),
            Some(FieldAccess::Hidden) | None
        ) {
            hidden.push(group);
        }
    }
    if !(full_access
        || matches!(
            auth.role,
            Role::PatientManager | Role::Concierge | Role::CeoAssistant
        ))
    {
        hidden.extend([
            "address",
            "passport",
            "emergency_contact",
            "legal_status",
            "contacts",
            "insurance_number",
            "notes",
        ]);
    } else if auth.role == Role::Concierge {
        hidden.extend(["intake_profile", "notes"]);
    } else if matches!(
        field_access(policies, "internal_notes", full_access),
        Some(FieldAccess::Hidden) | None
    ) {
        hidden.push("notes");
    }
    hidden
}

fn collect_visible_fields(value: &Value) -> Vec<String> {
    let Value::Object(map) = value else {
        return Vec::new();
    };

    let mut fields = map
        .keys()
        .filter(|key| key.as_str() != "hidden_fields")
        .cloned()
        .collect::<Vec<_>>();
    fields.sort();
    fields
}

fn insert_name_fields(
    data: &mut Map<String, Value>,
    auth: &AuthUser,
    policies: &HashMap<String, FieldPolicy>,
    title: Option<String>,
    first_name: String,
    last_name: String,
) {
    match field_access(policies, "name", auth.role.has_full_access()) {
        Some(FieldAccess::Visible) => {
            insert_optional_string(data, "title", title);
            data.insert("first_name".to_string(), Value::String(first_name));
            data.insert("last_name".to_string(), Value::String(last_name));
        }
        Some(FieldAccess::Masked) => {
            insert_optional_string(data, "title", title);
            data.insert(
                "first_name".to_string(),
                Value::String(mask_text(&first_name)),
            );
            data.insert(
                "last_name".to_string(),
                Value::String(mask_text(&last_name)),
            );
        }
        Some(FieldAccess::Hidden) | None => {}
    }
}

fn insert_birth_date(
    data: &mut Map<String, Value>,
    auth: &AuthUser,
    policies: &HashMap<String, FieldPolicy>,
    birth_date: chrono::NaiveDate,
) {
    match field_access(policies, "birth_date", auth.role.has_full_access()) {
        Some(FieldAccess::Visible) => {
            data.insert(
                "birth_date".to_string(),
                Value::String(birth_date.to_string()),
            );
        }
        Some(FieldAccess::Masked) => {
            let masked = format!("{}-**-**", birth_date.format("%Y"));
            data.insert("birth_date".to_string(), Value::String(masked));
        }
        Some(FieldAccess::Hidden) | None => {}
    }
}

fn insert_phone_fields(
    data: &mut Map<String, Value>,
    auth: &AuthUser,
    policies: &HashMap<String, FieldPolicy>,
    phone_primary: Option<String>,
    phone_secondary: Option<String>,
) {
    match field_access(policies, "phone", auth.role.has_full_access()) {
        Some(FieldAccess::Visible) => {
            insert_optional_string(data, "phone_primary", phone_primary);
            insert_optional_string(data, "phone_secondary", phone_secondary);
        }
        Some(FieldAccess::Masked) => {
            if let Some(phone) = phone_primary {
                data.insert(
                    "phone_primary".to_string(),
                    Value::String(access::mask_phone(&phone)),
                );
            }
            if let Some(phone) = phone_secondary {
                data.insert(
                    "phone_secondary".to_string(),
                    Value::String(access::mask_phone(&phone)),
                );
            }
        }
        Some(FieldAccess::Hidden) | None => {}
    }
}

fn insert_email_field(
    data: &mut Map<String, Value>,
    auth: &AuthUser,
    policies: &HashMap<String, FieldPolicy>,
    email: Option<String>,
) {
    match field_access(policies, "email", auth.role.has_full_access()) {
        Some(FieldAccess::Visible) => insert_optional_string(data, "email", email),
        Some(FieldAccess::Masked) => {
            if let Some(value) = email {
                data.insert(
                    "email".to_string(),
                    Value::String(access::mask_email(&value)),
                );
            }
        }
        Some(FieldAccess::Hidden) | None => {}
    }
}

fn insert_patient_contacts_field(
    data: &mut Map<String, Value>,
    auth: &AuthUser,
    policies: &HashMap<String, FieldPolicy>,
    contacts: Vec<PatientContactInput>,
) {
    let mut values = Vec::new();
    for contact in contacts {
        let field_name = if contact.contact_kind == "email" {
            "email"
        } else {
            "phone"
        };
        let Some(access) = field_access(policies, field_name, auth.role.has_full_access()) else {
            continue;
        };
        let value = match access {
            FieldAccess::Visible => contact.value,
            FieldAccess::Masked => {
                if contact.contact_kind == "email" {
                    access::mask_email(&contact.value)
                } else {
                    access::mask_phone(&contact.value)
                }
            }
            FieldAccess::Hidden => continue,
        };
        values.push(json!({
            "id": contact.id,
            "contact_kind": contact.contact_kind,
            "contact_type": contact.contact_type,
            "value": value,
            "is_primary": contact.is_primary,
            "notes": contact.notes,
        }));
    }
    data.insert("contacts".to_string(), Value::Array(values));
}

fn insert_nationality_fields(
    data: &mut Map<String, Value>,
    auth: &AuthUser,
    policies: &HashMap<String, FieldPolicy>,
    nationality: Option<String>,
    residence_country: Option<String>,
) {
    match field_access(policies, "nationality", auth.role.has_full_access()) {
        Some(FieldAccess::Visible) | Some(FieldAccess::Masked) => {
            insert_optional_string(data, "nationality", nationality);
            insert_optional_string(data, "residence_country", residence_country);
        }
        Some(FieldAccess::Hidden) | None => {}
    }
}

fn insert_languages_field(
    data: &mut Map<String, Value>,
    auth: &AuthUser,
    policies: &HashMap<String, FieldPolicy>,
    languages: Vec<String>,
) {
    match field_access(policies, "languages", auth.role.has_full_access()) {
        Some(FieldAccess::Visible) | Some(FieldAccess::Masked) => {
            data.insert(
                "languages".to_string(),
                Value::Array(languages.into_iter().map(Value::String).collect()),
            );
        }
        Some(FieldAccess::Hidden) | None => {}
    }
}

fn insert_functional_labels_field(
    data: &mut Map<String, Value>,
    auth: &AuthUser,
    policies: &HashMap<String, FieldPolicy>,
    functional_labels: Vec<String>,
) {
    match field_access(policies, "functional_labels", auth.role.has_full_access()) {
        Some(FieldAccess::Visible) | Some(FieldAccess::Masked) => {
            data.insert(
                "functional_labels".to_string(),
                Value::Array(functional_labels.into_iter().map(Value::String).collect()),
            );
        }
        Some(FieldAccess::Hidden) | None => {}
    }
}

fn insert_insurance_fields(
    data: &mut Map<String, Value>,
    auth: &AuthUser,
    policies: &HashMap<String, FieldPolicy>,
    insurance_provider: Option<String>,
    insurance_number: Option<String>,
    insurance_type: Option<String>,
) {
    match field_access(policies, "insurance", auth.role.has_full_access()) {
        Some(FieldAccess::Visible) => {
            insert_optional_string(data, "insurance_provider", insurance_provider);
            insert_optional_string(data, "insurance_number", insurance_number);
            insert_optional_string(data, "insurance_type", insurance_type);
        }
        Some(FieldAccess::Masked) => {
            if let Some(provider) = insurance_provider {
                data.insert(
                    "insurance_provider".to_string(),
                    Value::String(mask_text(&provider)),
                );
            }
            if let Some(number) = insurance_number {
                data.insert(
                    "insurance_number".to_string(),
                    Value::String(mask_text(&number)),
                );
            }
            insert_optional_string(data, "insurance_type", insurance_type);
        }
        Some(FieldAccess::Hidden) | None => {}
    }
}

fn insert_optional_string(data: &mut Map<String, Value>, key: &str, value: Option<String>) {
    if let Some(value) = value {
        data.insert(key.to_string(), Value::String(value));
    }
}

fn insert_internal_notes_field(
    data: &mut Map<String, Value>,
    auth: &AuthUser,
    policies: &HashMap<String, FieldPolicy>,
    notes: Option<String>,
) {
    match field_access(policies, "internal_notes", auth.role.has_full_access()) {
        Some(FieldAccess::Visible) => insert_optional_string(data, "notes", notes),
        Some(FieldAccess::Masked) => {
            if let Some(value) = notes {
                data.insert("notes".to_string(), Value::String(mask_text(&value)));
            }
        }
        Some(FieldAccess::Hidden) | None => {}
    }
}

/// Builds the comma-separated SQL column list for `list_patients` token search
/// and reports whether digit-only phone search is permitted under the caller's
/// `field_access_policies`. Only `FieldAccess::Visible` fields are searchable so
/// hidden/masked fields cannot be probed via `?search=`.
fn patient_list_search_fields_sql(
    policies: &HashMap<String, FieldPolicy>,
    is_full_access: bool,
) -> (String, bool) {
    let is_visible = |field: &str| {
        matches!(
            field_access(policies, field, is_full_access),
            Some(FieldAccess::Visible)
        )
    };
    let mut columns: Vec<&'static str> = vec!["p.patient_id"];
    if is_visible("name") {
        columns.push("p.first_name");
        columns.push("p.last_name");
    }
    if is_visible("email") {
        columns.push("p.email");
    }
    let phone_visible = is_visible("phone");
    if phone_visible {
        columns.push("p.phone_primary");
        columns.push("p.phone_secondary");
    }
    if is_visible("insurance") {
        columns.push("p.insurance_provider");
        columns.push("p.insurance_number");
    }
    if is_visible("nationality") {
        columns.push("p.nationality");
        columns.push("p.residence_country");
    }
    if is_visible("languages") {
        columns.push("array_to_string(p.languages, ' ')");
    }
    (columns.join(", "), phone_visible)
}

fn insert_clinical_warnings_field(
    data: &mut Map<String, Value>,
    auth: &AuthUser,
    policies: &HashMap<String, FieldPolicy>,
    clinical_warnings: Option<String>,
) {
    // The CEO Assistant reads the clinical record too (read-only).
    if !matches!(
        auth.role,
        Role::Ceo | Role::PatientManager | Role::CeoAssistant
    ) {
        return;
    }

    match field_access(policies, "vitals", auth.role.has_full_access()) {
        Some(FieldAccess::Visible) => {
            insert_optional_string(data, "clinical_warnings", clinical_warnings)
        }
        Some(FieldAccess::Masked) => {
            if let Some(value) = clinical_warnings {
                data.insert(
                    "clinical_warnings".to_string(),
                    Value::String(mask_text(&value)),
                );
            }
        }
        Some(FieldAccess::Hidden) | None => {}
    }
}

#[derive(Debug, Clone, Copy)]
enum FieldAccess {
    Visible,
    Masked,
    Hidden,
}

fn field_access(
    policies: &HashMap<String, FieldPolicy>,
    field_name: &str,
    is_full_access: bool,
) -> Option<FieldAccess> {
    if is_full_access {
        return Some(FieldAccess::Visible);
    }
    // Fail closed when a non-CEO role has no configured policies (RBAC-05).
    if policies.is_empty() {
        return Some(FieldAccess::Hidden);
    }

    let policy = policies.get(field_name)?;

    match policy.access_level.as_str() {
        "full" => Some(FieldAccess::Visible),
        "masked" => Some(FieldAccess::Masked),
        "hidden" => Some(FieldAccess::Hidden),
        "conditional" => match policy.condition_type.as_deref() {
            Some("assigned_appointment") => Some(FieldAccess::Hidden),
            Some("freigegeben") => Some(FieldAccess::Hidden),
            Some("own_data") => Some(FieldAccess::Hidden),
            _ => Some(FieldAccess::Hidden),
        },
        _ => None,
    }
}

fn mask_text(value: &str) -> String {
    match value.chars().next() {
        Some(first) => format!("{first}***"),
        None => String::new(),
    }
}

#[allow(clippy::result_large_err)]
fn normalize_functional_labels(
    value: Option<Vec<String>>,
) -> Result<Option<Vec<String>>, axum::response::Response> {
    let Some(values) = value else {
        return Ok(None);
    };

    let mut normalized = Vec::new();
    for raw in values {
        let label = raw.trim().to_lowercase().replace([' ', '-'], "_");
        if label.is_empty() {
            continue;
        }
        if !ALLOWED_PATIENT_FUNCTIONAL_LABELS.contains(&label.as_str()) {
            return Err(err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Invalid functional label",
            ));
        }
        if !normalized.iter().any(|existing| existing == &label) {
            normalized.push(label);
        }
    }

    Ok(Some(normalized))
}

#[derive(Deserialize)]
struct RevokeRequest {
    user_id: Uuid,
}

/// `patient_assignments.revoked_reason` / `lead_portal_access.revoked_reason`
/// of a parent's access to one child that staff ended by hand.
pub(crate) const GUARDIAN_ACCESS_REVOKED_BY_STAFF: &str = "revoked_by_staff";

/// Ends a parent's or guardian's portal access to one converted child inside
/// the caller's transaction: the child's `lead_guardian` assignment and the
/// guardian access on the child's converted and repeat requests, with the
/// audit row. The login and its access to other children stay. A staff
/// revocation and a custody / representation change (security review F-129)
/// both end it here, so the access never outlives the change. The
/// assignment is marked as revoked by a person, so a later conversion does
/// not bring it back by itself; staff issue it again explicitly.
/// Returns `None` when the login held no active access to the child.
pub(crate) async fn end_guardian_child_access_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    patient_id: Uuid,
    user_id: Uuid,
    actor: Uuid,
    reason: &str,
    cause: Value,
) -> Result<Option<Vec<Uuid>>, sqlx::Error> {
    let revoked = sqlx::query(
        r#"UPDATE patient_assignments
           SET revoked_at = now(), manually_revoked_at = now(), revoked_by = $3,
               revoked_reason = $4
           WHERE patient_id = $1 AND user_id = $2 AND source = 'lead_guardian'
             AND revoked_at IS NULL"#,
    )
    .bind(patient_id)
    .bind(user_id)
    .bind(actor)
    .bind(reason)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    if revoked == 0 {
        return Ok(None);
    }
    let accesses: Vec<Uuid> = sqlx::query_scalar(
        r#"UPDATE lead_portal_access a
           SET revoked_at = now(), revoked_by = $3, revoked_reason = $4
           FROM leads l
           WHERE l.id = a.lead_id
             AND (l.converted_patient_id = $1 OR l.repeat_patient_id = $1)
             AND a.user_id = $2 AND a.kind = 'guardian' AND a.revoked_at IS NULL
           RETURNING a.id"#,
    )
    .bind(patient_id)
    .bind(user_id)
    .bind(actor)
    .bind(reason)
    .fetch_all(&mut **tx)
    .await?;
    audit::write_in_transaction(
        tx,
        &audit::domain_event(
            "revoke_guardian_child_access",
            Some(actor),
            "patient",
            Some(patient_id),
            json!({
                "revoked_user_id": user_id,
                "source": "lead_guardian",
                "reason": reason,
                "cause": cause,
                "lead_portal_access_ids": accesses,
            }),
        ),
    )
    .await?;
    Ok(Some(accesses))
}

/// After a change of the patient's relations: the parents' and guardians'
/// logins in `candidates` that no relation of type parent / mother / father /
/// guardian of the patient names any more lose their access to this child
/// ([`end_guardian_child_access_in_tx`], reason `custody_changed`). A
/// relation names a login through the request contact it was converted
/// from (`source_contact_id` = the access's `trusted_contact_id`) or through
/// the person's own patient record the login holds (`related_patient_id`).
/// Returns the logins whose access ended.
pub(crate) async fn end_access_of_former_representatives_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    patient_id: Uuid,
    candidates: &[Uuid],
    actor: Uuid,
    cause: Value,
) -> Result<Vec<Uuid>, sqlx::Error> {
    if candidates.is_empty() {
        return Ok(Vec::new());
    }
    let unrepresented: Vec<Uuid> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT DISTINCT pa.user_id
           FROM patient_assignments pa
           WHERE pa.patient_id = $1 AND pa.user_id = ANY($2)
             AND pa.source = 'lead_guardian' AND pa.revoked_at IS NULL
             AND NOT EXISTS (
                 SELECT 1 FROM patient_relations pr
                 WHERE pr.patient_id = $1
                   AND pr.relation_type IN ('parent', 'mother', 'father', 'guardian')
                   AND {RELATION_NAMES_LOGIN_SQL}
             )"#
    )))
    .bind(patient_id)
    .bind(candidates)
    .fetch_all(&mut **tx)
    .await?;
    let mut ended = Vec::new();
    for user_id in unrepresented {
        if end_guardian_child_access_in_tx(
            tx,
            patient_id,
            user_id,
            actor,
            crate::routes::lead_representatives::ACCESS_REVOKED_CUSTODY_CHANGED,
            cause.clone(),
        )
        .await?
        .is_some()
        {
            ended.push(user_id);
        }
    }
    Ok(ended)
}

/// SQL condition: the relation `pr` of the patient `pr.patient_id` names the
/// login `pa.user_id` (see [`end_access_of_former_representatives_in_tx`]).
const RELATION_NAMES_LOGIN_SQL: &str = r#"(
    (pr.source_contact_id IS NOT NULL AND EXISTS (
        SELECT 1 FROM lead_portal_access named
        JOIN leads named_lead ON named_lead.id = named.lead_id
        WHERE named.user_id = pa.user_id AND named.kind = 'guardian'
          AND named.trusted_contact_id = pr.source_contact_id
          AND (named_lead.converted_patient_id = pr.patient_id
               OR named_lead.repeat_patient_id = pr.patient_id)
    ))
    OR (pr.related_patient_id IS NOT NULL AND EXISTS (
        SELECT 1 FROM patient_assignments own
        WHERE own.user_id = pa.user_id AND own.patient_id = pr.related_patient_id
          AND own.source <> 'lead_guardian' AND own.revoked_at IS NULL
    ))
)"#;

/// The parents' and guardians' logins with access to the patient whom the
/// relation `relation_id` names (before a change of it).
pub(crate) async fn logins_named_by_relation_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    patient_id: Uuid,
    relation_id: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        r#"SELECT DISTINCT pa.user_id
           FROM patient_assignments pa
           JOIN patient_relations pr ON pr.patient_id = pa.patient_id AND pr.id = $2
           WHERE pa.patient_id = $1 AND pa.source = 'lead_guardian' AND pa.revoked_at IS NULL
             AND pr.relation_type IN ('parent', 'mother', 'father', 'guardian')
             AND {RELATION_NAMES_LOGIN_SQL}"#
    )))
    .bind(patient_id)
    .bind(relation_id)
    .fetch_all(&mut **tx)
    .await
}

/// Ends a parent's or guardian's portal access to one converted child
/// ([`end_guardian_child_access_in_tx`]). Only the roles that issue portal
/// access (CEO, patient manager).
async fn revoke_guardian_child_access(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    user_id: Uuid,
) -> axum::response::Response {
    if !super::lead_portal_account::may_issue_portal_password(auth.role) {
        return err(
            StatusCode::FORBIDDEN,
            "Only the CEO or a patient manager can manage portal access",
        );
    }
    let failed = |error: sqlx::Error| {
        tracing::error!(%error, %patient_id, %user_id, "revoke a guardian's access to one child");
        err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to revoke assignment",
        )
    };
    let result = async {
        let mut tx = state.db.begin().await?;
        let ended = end_guardian_child_access_in_tx(
            &mut tx,
            patient_id,
            user_id,
            auth.user_id,
            GUARDIAN_ACCESS_REVOKED_BY_STAFF,
            Value::Null,
        )
        .await?;
        if ended.is_none() {
            return Ok::<_, sqlx::Error>(false);
        }
        tx.commit().await?;
        Ok(true)
    }
    .await;
    match result {
        Ok(true) => {
            publish_guardian_access_ended(state, auth.user_id, patient_id, &[user_id]).await;
            Json(json!({"ok": true})).into_response()
        }
        Ok(false) => err(
            StatusCode::NOT_FOUND,
            "Assignment not found or already revoked",
        ),
        Err(error) => failed(error),
    }
}

/// Tells the logins whose access to the patient ended (after the commit).
pub(crate) async fn publish_guardian_access_ended(
    state: &AppState,
    actor: Uuid,
    patient_id: Uuid,
    user_ids: &[Uuid],
) {
    for user_id in user_ids {
        crate::realtime::publish_patient_event_with_targets(
            state,
            Some(actor),
            "patient.assignment_revoked",
            patient_id,
            vec![*user_id],
            json!({ "revoked_user_id": user_id }),
        )
        .await;
    }
}

async fn revoke_assignment(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    Json(body): Json<RevokeRequest>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsAssign) {
        return e;
    }
    // Taking access away only narrows processing, so it stays possible on a
    // restricted (Art. 18) record; the restriction check is skipped here.
    match has_patient_secondary_capability_access(&state, &auth, patient_id, AccessCapability::Edit)
        .await
    {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let patient_context =
        match load_patient_assignment_notification_context(&state, patient_id).await {
            Ok(context) => context,
            Err(response) => return response,
        };
    let target = match sqlx::query(
        r#"SELECT u.role, pa.source
           FROM patient_assignments pa
           JOIN users u ON u.id = pa.user_id
           WHERE pa.patient_id = $1 AND pa.user_id = $2 AND pa.revoked_at IS NULL"#,
    )
    .bind(patient_id)
    .bind(body.user_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => {
            return err(
                StatusCode::NOT_FOUND,
                "Assignment not found or already revoked",
            );
        }
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, target_user = %body.user_id, "Failed to load target assignment for revoke");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to revoke assignment",
            );
        }
    };
    let target_role = target.try_get::<String, _>("role").unwrap_or_default();
    let target_source = target.try_get::<String, _>("source").unwrap_or_default();
    if target_role == "patient" && target_source == "lead_guardian" {
        // A parent's access to ONE child (security review F-129): the other
        // children of the same login keep theirs.
        return revoke_guardian_child_access(&state, &auth, patient_id, body.user_id).await;
    }
    if target_role == "patient" || target_source == "lead_guardian" {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Portal accounts cannot be revoked through staff assignments",
        );
    }
    if !assignment_allowed(auth.role, &target_role) {
        return err(
            StatusCode::FORBIDDEN,
            "This role cannot revoke the selected user role",
        );
    }
    // The manual revocation is remembered (manually_revoked_at = revoked_at):
    // an interpreter booking does not grant the link back; only a new
    // assignment does.
    match sqlx::query(
        r#"UPDATE patient_assignments
           SET revoked_at = now(), manually_revoked_at = now(), revoked_by = $3
           WHERE patient_id = $1 AND user_id = $2 AND revoked_at IS NULL"#,
    )
    .bind(patient_id)
    .bind(body.user_id)
    .bind(auth.user_id)
    .execute(&state.db)
    .await
    {
        Ok(r) if r.rows_affected() > 0 => {
            if let Err(response) = insert_patient_assignment_notification(
                &state,
                body.user_id,
                "patient_assignment_revoked",
                format!(
                    "Patient assignment revoked: {}",
                    patient_context.patient_name
                ),
                format!(
                    "Your access to patient {} ({}) was revoked.",
                    patient_context.patient_name, patient_context.patient_code
                ),
                json!({
                    "patient_name": patient_context.patient_name,
                    "patient_code": patient_context.patient_code,
                }),
                patient_id,
            )
            .await
            {
                return response;
            }
            let source: Option<String> = sqlx::query_scalar(
                "SELECT source FROM patient_assignments WHERE patient_id = $1 AND user_id = $2",
            )
            .bind(patient_id)
            .bind(body.user_id)
            .fetch_optional(&state.db)
            .await
            .unwrap_or_default();
            state.audit_sender.try_send(audit::domain_event(
                "revoke_assignment",
                Some(auth.user_id),
                "patient",
                Some(patient_id),
                serde_json::json!({
                    "revoked_user_id": body.user_id,
                    "source": source,
                    "reason": "manual",
                    "blocks_booking_regrant": true,
                }),
            ));
            tracing::info!(by = %auth.user_id, patient = %patient_id, revoked = %body.user_id, "Assignment revoked");
            crate::realtime::publish_patient_event_with_targets(
                &state,
                Some(auth.user_id),
                "patient.assignment_revoked",
                patient_id,
                vec![body.user_id],
                serde_json::json!({ "revoked_user_id": body.user_id }),
            )
            .await;
            Json(serde_json::json!({"ok": true})).into_response()
        }
        Ok(_) => err(
            StatusCode::NOT_FOUND,
            "Assignment not found or already revoked",
        ),
        Err(e) => {
            tracing::error!(error = %e, "Failed to revoke assignment");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to revoke assignment",
            )
        }
    }
}

async fn activate_patient(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsEdit) {
        return e;
    }
    match has_patient_edit_access(&state, &auth, patient_id).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    match sqlx::query(
        r#"UPDATE patients
           SET lifecycle_status = 'active', is_active = true, inactive_since = NULL, updated_at = now()
           WHERE id = $1 AND lifecycle_status = 'inactive'"#,
    )
    .bind(patient_id)
    .execute(&state.db)
    .await
    {
        Ok(r) if r.rows_affected() > 0 => {
            state.audit_sender.try_send(audit::domain_event(
                "activate_patient",
                Some(auth.user_id),
                "patient",
                Some(patient_id),
                serde_json::json!({}),
            ));
            tracing::info!(by = %auth.user_id, patient = %patient_id, "Patient activated");
            crate::realtime::publish_patient_event(
                &state,
                Some(auth.user_id),
                "patient.activated",
                patient_id,
                serde_json::json!({}),
            )
            .await;
            Json(serde_json::json!({"ok": true})).into_response()
        }
        Ok(_) => {
            let lifecycle: Option<String> =
                sqlx::query_scalar("SELECT lifecycle_status FROM patients WHERE id = $1")
                    .bind(patient_id)
                    .fetch_optional(&state.db)
                    .await
                    .unwrap_or_default();
            match lifecycle.as_deref() {
                Some("prospective") => err(
                    StatusCode::CONFLICT,
                    "Prospective patients are activated through lead conversion",
                ),
                Some(_) => err(StatusCode::NOT_FOUND, "Patient not found or already active"),
                None => err(StatusCode::NOT_FOUND, "Patient not found or already active"),
            }
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to activate patient");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to activate patient",
            )
        }
    }
}

async fn deactivate_patient(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsEdit) {
        return e;
    }
    // Closing a restricted (Art. 18) file only narrows processing and starts
    // the retention clock, so the restriction does not block it (owner
    // decision 2026-09-28); an anonymised record stays untouched.
    match has_patient_secondary_capability_access(&state, &auth, patient_id, AccessCapability::Edit)
        .await
    {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(response) => return response,
    }
    let anonymized = match sqlx::query_scalar::<_, bool>(
        "SELECT (legal_status->>'anonymized_at') IS NOT NULL FROM patients WHERE id = $1",
    )
    .bind(patient_id)
    .fetch_optional(&state.db)
    .await
    {
        Ok(value) => value.unwrap_or(false),
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_id, "Failed to read patient erasure state");
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to deactivate patient",
            );
        }
    };
    if anonymized {
        return err(StatusCode::LOCKED, "patient record is anonymized");
    }
    match sqlx::query(
        r#"UPDATE patients
           SET lifecycle_status = 'inactive', is_active = false, inactive_since = now(), updated_at = now()
           WHERE id = $1 AND lifecycle_status = 'active'"#,
    )
    .bind(patient_id)
    .execute(&state.db)
    .await
    {
        Ok(r) if r.rows_affected() > 0 => {
            state.audit_sender.try_send(audit::domain_event(
                "deactivate_patient",
                Some(auth.user_id),
                "patient",
                Some(patient_id),
                serde_json::json!({}),
            ));
            tracing::info!(by = %auth.user_id, patient = %patient_id, "Patient deactivated");
            crate::realtime::publish_patient_event(
                &state,
                Some(auth.user_id),
                "patient.deactivated",
                patient_id,
                serde_json::json!({}),
            )
            .await;
            Json(serde_json::json!({"ok": true})).into_response()
        }
        Ok(_) => {
            let lifecycle: Option<String> =
                sqlx::query_scalar("SELECT lifecycle_status FROM patients WHERE id = $1")
                    .bind(patient_id)
                    .fetch_optional(&state.db)
                    .await
                    .unwrap_or_default();
            match lifecycle.as_deref() {
                Some("prospective") => err(
                    StatusCode::CONFLICT,
                    "Prospective patients follow the lead lifecycle",
                ),
                Some(_) => err(
                    StatusCode::NOT_FOUND,
                    "Patient not found or already inactive",
                ),
                None => err(
                    StatusCode::NOT_FOUND,
                    "Patient not found or already inactive",
                ),
            }
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to deactivate patient");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to deactivate patient",
            )
        }
    }
}

async fn delete_patient(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
) -> axum::response::Response {
    if let Err(e) = auth.require_any_role(&[Role::Ceo]) {
        return e;
    }

    let exists =
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM patients WHERE id = $1)")
            .bind(patient_id)
            .fetch_one(&state.db)
            .await;

    match exists {
        Ok(true) => err(
            StatusCode::CONFLICT,
            "Direct patient deletion is disabled. Use the DSGVO compliance workflow.",
        ),
        Ok(false) => err(StatusCode::NOT_FOUND, "Patient not found"),
        Err(e) => {
            tracing::error!(error = %e, "Failed to validate patient deletion");
            err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to validate patient deletion",
            )
        }
    }
}

// ---------------------------------------------------------------------------
// Patient-level clinical master record (diagnoses / medications / examinations).
// Independent of case episodes; replace-all save per section, like the case
// clinical sections. Each entry is attributed to the issuing provider + doctor.
// See migration 20260604100000_patient_clinical_master.sql.
// ---------------------------------------------------------------------------

#[derive(Deserialize, serde::Serialize)]
struct PatientClinicalItems<T> {
    items: Vec<T>,
}

use super::clinical_edits::{
    PatientClinicalSaveQuery, guard_clinical_edit, remove_clinical_entries,
};

#[derive(Deserialize, serde::Serialize)]
struct PatientDiagnosisInput {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    cid: Option<String>,
    #[serde(default)]
    case_id: Option<String>,
    #[serde(default)]
    parent_cid: Option<String>,
    #[serde(default)]
    provider_id: Option<String>,
    #[serde(default)]
    doctor_id: Option<String>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    specialization_ids: Vec<String>,
    #[serde(default)]
    icd_code: Option<String>,
    #[serde(default)]
    ops_code: Option<String>,
    #[serde(default)]
    certainty: Option<String>,
    #[serde(default)]
    chronifizierung: Option<String>,
    #[serde(default)]
    grade: Option<String>,
    #[serde(default)]
    laterality: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    diagnosed_on: Option<String>,
    #[serde(default)]
    note: Option<String>,
    /// Absent keeps what is stored; a new diagnosis starts internal.
    #[serde(default)]
    note_visible_to_patient: Option<bool>,
    #[serde(default)]
    red_flags: Option<String>,
    #[serde(default)]
    source_mode: Option<String>,
    #[serde(default)]
    external_clinic: Option<String>,
    #[serde(default)]
    external_doctor: Option<String>,
    #[serde(default)]
    external_country: Option<String>,
    #[serde(default)]
    treating_doctor_id: Option<String>,
    #[serde(default)]
    treating_none: Option<bool>,
}

#[derive(Deserialize, serde::Serialize)]
struct PatientMedicationInput {
    /// Explicit review of this exact pair; absent for imported or unreviewed names.
    #[serde(default)]
    name_pair_confirmation: Option<super::medication_names::PairInput>,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    provider_id: Option<String>,
    #[serde(default)]
    doctor_id: Option<String>,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    wirkstoff: Option<String>,
    #[serde(default)]
    handelsname: Option<String>,
    #[serde(default)]
    staerke: Option<String>,
    #[serde(default)]
    form: Option<String>,
    #[serde(default)]
    dose_morgens: Option<String>,
    #[serde(default)]
    dose_mittags: Option<String>,
    #[serde(default)]
    dose_abends: Option<String>,
    #[serde(default)]
    dose_nachts: Option<String>,
    #[serde(default)]
    einheit: Option<String>,
    #[serde(default)]
    hinweis: Option<String>,
    #[serde(default)]
    grund: Option<String>,
    #[serde(default)]
    einnahmeform: Option<String>,
    #[serde(default)]
    verordnet_am: Option<String>,
    #[serde(default)]
    einnahme_von: Option<String>,
    #[serde(default)]
    einnahme_bis: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    apothekenpflichtig: Option<bool>,
    #[serde(default)]
    rezeptpflichtig: Option<bool>,
    #[serde(default)]
    btm: Option<bool>,
    #[serde(default)]
    aut_idem_sperre: Option<bool>,
    #[serde(default)]
    abgabebeschraenkung: Option<bool>,
    #[serde(default)]
    sonstige_vermerke: Option<String>,
    #[serde(default)]
    on_hold: Option<bool>,
    #[serde(default)]
    hold_from: Option<String>,
    #[serde(default)]
    hold_until: Option<String>,
    #[serde(default)]
    hold_note: Option<String>,
    /// Absent keeps the stored note; null or an empty one clears it.
    #[serde(default, deserialize_with = "deserialize_present_text")]
    note: Option<Option<String>>,
    /// Absent keeps what is stored; a new medication starts internal.
    #[serde(default)]
    note_visible_to_patient: Option<bool>,
}

/// A field that is present (`Some`, its value possibly null) or absent (`None`).
fn deserialize_present_text<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
struct PatientExaminationInput {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    case_id: Option<String>,
    #[serde(default)]
    provider_id: Option<String>,
    #[serde(default)]
    doctor_id: Option<String>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    performed_on: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    result: Option<String>,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    red_flags: Option<String>,
    #[serde(default)]
    specialization_ids: Vec<String>,
}

/// Max characters stored per clinical text field. Generous enough that realistic
/// clinical text is never truncated, but bounds accidental or abusive payloads.
const CLINICAL_TEXT_MAX_CHARS: usize = 16_000;

/// Trim a value, drop empties to NULL, and cap length to guard against bloat.
fn clinical_opt_text(value: Option<String>) -> Option<String> {
    value
        .map(|v| {
            v.trim()
                .chars()
                .take(CLINICAL_TEXT_MAX_CHARS)
                .collect::<String>()
        })
        .filter(|v| !v.is_empty())
}

/// Normalize a constrained value to one of `allowed` (lower-cased), else None.
fn clinical_one_of(value: Option<String>, allowed: &[&str]) -> Option<String> {
    value
        .map(|v| v.trim().to_lowercase())
        .filter(|v| allowed.contains(&v.as_str()))
}

/// Parse an optional UUID string. Empty → `None`, but a non-empty malformed
/// value is a client error (422) rather than a silent drop.
#[allow(clippy::result_large_err)]
fn clinical_parse_uuid(value: Option<String>) -> Result<Option<Uuid>, axum::response::Response> {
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
fn clinical_parse_date(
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
async fn clinical_specialization_ids(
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

/// Serialize one `patient_clinical_narrative` version row to API JSON. The row
/// must have been selected with: id, the 5 anamnese/beurteilung text fields,
/// anamnese_at, is_active, created_at and updated_at. `untersuchungsbefund` and legacy
/// `verlauf` are no longer part of the contract (columns are kept in the DB but
/// unused).
fn narrative_version_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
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

fn verlauf_row_json(row: &sqlx::postgres::PgRow) -> serde_json::Value {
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

/// Resolve and validate a provider/doctor attribution pair against the DB.
/// Returns 422 when a non-empty id is malformed, references a missing provider
/// or doctor, or when the doctor does not belong to the selected provider or
/// one of its sub-providers (departments) — so a record can never be persisted
/// with dangling or mismatched attribution (which previously surfaced as an
/// opaque 500 from the FK, or a silent NULL). The chosen provider is stored as
/// chosen: a clinic stays the clinic even when the doctor is linked to one of
/// its departments, matching the branch filter of the attribution picker.
async fn clinical_resolve_attribution(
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

async fn clinical_resolve_treating_doctor(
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

/// The clinical fields of the patient field policy (`field_access_policies`)
/// the reader may see in full (security review F-099/F-218). A structured
/// section cannot be masked, so a masked or hidden field hides its sections
/// in the clinical record and in the clinical, laboratory and medication
/// PDFs. `vitals` also governs the free-text CAVE warning, as on the card.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ClinicalFieldVisibility {
    diagnosis: bool,
    medications: bool,
    allergies: bool,
    vitals: bool,
}

impl ClinicalFieldVisibility {
    /// Whether every clinical field is open to the reader.
    pub(crate) fn all_visible(self) -> bool {
        self.diagnosis && self.medications && self.allergies && self.vitals
    }

    /// Whether a section of the clinical PDF (`CLINICAL_PDF_SECTIONS`) is open.
    fn pdf_section_visible(self, section: &str) -> bool {
        match section {
            "warnings" => self.allergies,
            "diagnoses" | "procedures" | "anamnesis" | "examinations" | "follow_up"
            | "assessment" => self.diagnosis,
            "medications" => self.medications,
            "vitals" | "vaccination" => self.vitals,
            _ => true,
        }
    }

    /// Blanks the record sections the reader may not see, in the record
    /// (`GET /clinical`) and in the clinical PDF snapshot alike.
    fn redact(self, data: &mut Map<String, Value>) -> Vec<&'static str> {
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
    let full_access = auth.role.has_full_access();
    let visible = |field: &str| {
        matches!(
            field_access(&policies, field, full_access),
            Some(FieldAccess::Visible)
        )
    };
    Ok(ClinicalFieldVisibility {
        diagnosis: visible("diagnosis"),
        medications: visible("medications"),
        allergies: visible("allergies"),
        vitals: visible("vitals"),
    })
}

async fn get_patient_clinical(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
) -> impl IntoResponse {
    require_clinical_record_access(&auth)?;

    if !has_patient_access(&state, &auth, patient_uuid).await? {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }
    let field_visibility = load_clinical_field_visibility(&state, &auth).await?;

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
    let revision: i64 = sqlx::query_scalar("SELECT clinical_revision FROM patients WHERE id=$1")
        .bind(patient_uuid)
        .fetch_one(&mut *snapshot)
        .await
        .map_err(|_| load_fail())?;
    // The free-text CAVE warning of the profile («Предупреждения CAVE»),
    // shown in the CAVE section of the clinical record (QA F-2 2026-11-30),
    // under the same role and field rule as in the patient profile.
    let cave_note_text: Option<String> =
        sqlx::query_scalar("SELECT clinical_warnings FROM patients WHERE id=$1")
            .bind(patient_uuid)
            .fetch_one(&mut *snapshot)
            .await
            .map_err(|_| load_fail())?;
    let cave_note = {
        let policies = load_patient_field_policies(&state, &auth).await?;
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
                  d.status, d.certainty, d.chronifizierung, d.diagnosed_on, d.note, d.note_visible_to_patient, d.red_flags,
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
           ORDER BY m.sort_order, m.created_at"#,
    )
    .bind(patient_uuid)
    .fetch_all(&mut *snapshot)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, patient_id = %patient_uuid, "load patient medications");
        load_fail()
    })?;

    let exam_rows = sqlx::query(
        r#"SELECT e.id, e.case_id, e.kind, e.title, e.performed_on, e.status, e.result, e.note, e.red_flags,
                  e.source_document_id, e.source_import_id, e.source_candidate_id,
                  COALESCE(ed.original_filename, ed.auto_name) AS source_document_name,
                  e.provider_id, p.name AS provider_name,
                  e.doctor_id, dr.name AS doctor_name, dr.title AS doctor_title, dr.fachbereich AS doctor_fachbereich,
                  COALESCE(es.specialization_ids, ARRAY[]::uuid[]) AS specialization_ids,
                  COALESCE(es.specializations, '[]'::jsonb) AS specializations
           FROM patient_examinations e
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

    // Allergien & CAVE: two CRUD lists backed by one table, split by `kind`.
    // Medically critical allergy categories always sort before general (`other`)
    // and legacy uncategorized entries.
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

    // The active version of the patient's Anamnese (one row per patient is active).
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

/// All doctors at active medical providers. Powers the diagnosis-tree attribution
/// picker, which needs the full cross-provider doctor list (not scoped to one
/// provider), but must not include non-medical contact persons stored in the same
/// table.
async fn list_all_doctors(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
) -> impl IntoResponse {
    auth.require_capability(Capability::PatientsMedicalView)?;

    let rows = sqlx::query(
        r#"SELECT d.id, d.name, d.title, d.fachbereich,
                  (array_agg(l.provider_id ORDER BY p.name, l.provider_id))[1] AS provider_id,
                  string_agg(DISTINCT p.name, ', ' ORDER BY p.name) AS provider_name,
                  jsonb_agg(
                      jsonb_build_object('id', l.provider_id, 'name', p.name)
                      ORDER BY p.name, l.provider_id
                  ) AS provider_links
           FROM provider_doctor_links l
           JOIN provider_doctors d ON d.id = l.doctor_id
           JOIN providers p ON p.id = l.provider_id
           WHERE p.is_active = true
             AND p.provider_type = 'medical'
           GROUP BY d.id, d.name, d.title, d.fachbereich
           ORDER BY d.name"#,
    )
    .fetch_all(&state.db)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "load all doctors");
        err(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load doctors")
    })?;

    let doctors = rows
        .into_iter()
        .map(|row| {
            json!({
                "id": row.get::<Uuid, _>("id"),
                "name": row.get::<String, _>("name"),
                "title": row.get::<Option<String>, _>("title"),
                "fachbereich": row.get::<Option<String>, _>("fachbereich"),
                "provider_id": row.get::<Uuid, _>("provider_id"),
                "provider_name": row.get::<Option<String>, _>("provider_name"),
                "provider_links": row.get::<serde_json::Value, _>("provider_links"),
            })
        })
        .collect::<Vec<_>>();

    Ok::<_, axum::response::Response>(Json(json!(doctors)))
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
    fn key(self) -> &'static str {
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

    /// Full stored row state of the section as ordered JSONB (row shape as
    /// persisted, minus the redundant patient_id), for the version trail.
    fn snapshot_sql(self) -> &'static str {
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

/// Parse and validate an episode attribution: the case must exist and belong to
/// this patient (422 otherwise). NULL/empty attribution is always valid.
async fn resolve_patient_case_attribution(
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

/// The episode to stamp on a section's version-log entry: the single distinct
/// attribution used by the save, or NULL when mixed or absent.
fn version_log_case_id(used: &std::collections::HashSet<Uuid>) -> Option<Uuid> {
    if used.len() != 1 {
        return None;
    }
    used.iter().next().copied()
}

/// The clinical record for the staff handler of an Art. 15 request
/// (QA 2026-11-01): every section as the version trail stores it, and the
/// vital signs.
pub(crate) async fn load_patient_clinical_record_export(
    state: &AppState,
    patient_uuid: Uuid,
) -> Result<serde_json::Value, sqlx::Error> {
    let mut record = serde_json::Map::new();
    for section in [
        PatientClinicalSection::Diagnoses,
        PatientClinicalSection::Medications,
        PatientClinicalSection::Examinations,
        PatientClinicalSection::Narrative,
        PatientClinicalSection::Verlauf,
        PatientClinicalSection::Procedures,
        PatientClinicalSection::ClinicalWarnings,
        PatientClinicalSection::Impfstatus,
        PatientClinicalSection::Vaccinations,
    ] {
        let value = sqlx::query_scalar::<_, serde_json::Value>(section.snapshot_sql())
            .bind(patient_uuid)
            .fetch_one(&state.db)
            .await?;
        record.insert(section.key().to_string(), value);
    }
    let vitals = sqlx::query_scalar::<_, serde_json::Value>(
        r#"SELECT COALESCE(jsonb_agg((to_jsonb(t) - 'patient_id') ORDER BY t.measured_at DESC), '[]'::jsonb)
           FROM patient_vital_measurements t WHERE t.patient_id = $1"#,
    )
    .bind(patient_uuid)
    .fetch_one(&state.db)
    .await?;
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

/// Transactional twin of cases.rs::version_log for the patient clinical record:
/// the version row commits (or rolls back) together with the section save, so
/// the trail can never claim a change that was not persisted.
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

async fn save_patient_diagnoses(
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
        "SELECT id, source_document_id, source_import_id, source_candidate_id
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
    // Items arrive ordered parent-before-child. We map each item's client id
    // (cid) onto the freshly generated server uuid so a child can resolve its
    // parent_id from parent_cid, and track each node's kind to enforce nesting.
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

        // Resolve parent. A parent_cid that we have not already inserted means
        // the parent was skipped (e.g. empty label) or arrived out of order;
        // drop the orphan rather than persist a dangling reference.
        let parent_id = match parent_cid {
            None => None,
            Some(parent_cid) => {
                let Some(pid) = cid_to_id.get(parent_cid).copied() else {
                    continue;
                };
                // Nesting: a prozedur node may only parent further prozedur nodes.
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
        let (source_document_id, source_import_id, source_candidate_id) = row_id
            .and_then(|id| existing_provenance.get(&id).cloned())
            .unwrap_or((None, None, None));
        if let Err(e) = sqlx::query(
            r#"INSERT INTO patient_diagnoses AS diagnosis
                    (id, patient_id, case_id, parent_id, provider_id, doctor_id, kind, label,
                     icd_code, ops_code, certainty, chronifizierung, grade, laterality, status,
                     diagnosed_on, note, red_flags, sort_order, source_mode, external_clinic, external_doctor,
                     external_country, treating_doctor_id, treating_none,
                     source_document_id, source_import_id, source_candidate_id,
                     note_visible_to_patient)
               VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14,
                       $15, $16, $17, $18, $19, $20, $21, $22, $23, $24, $25,
                       $26, $27, $28, COALESCE($29, false))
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
                   note_visible_to_patient = COALESCE($29, diagnosis.note_visible_to_patient)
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

async fn save_patient_medications(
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
                       source_identifiers = CASE WHEN $33::bool THEN NULL ELSE source_identifiers END,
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
                super::medication_names::remember_pair(&mut tx, &handelsname, &wirkstoff).await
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

async fn save_patient_examinations(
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
        let kind = clinical_one_of(
            item.kind,
            &[
                "sonography",
                "lab",
                "histology",
                "ecg",
                "microbiology",
                "radiology",
                "exam",
                "other",
            ],
        );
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

#[derive(Deserialize, serde::Serialize)]
struct PatientNarrativeInput {
    /// Target version. `None`/empty → insert a new version; otherwise update the
    /// matching row (scoped to this patient).
    #[serde(default)]
    id: Option<String>,
    /// Episode this anamnesis version was taken in, if any.
    #[serde(default)]
    case_id: Option<String>,
    #[serde(default)]
    anamnese_aktuelle: Option<String>,
    #[serde(default)]
    anamnese_vorgeschichte: Option<String>,
    #[serde(default)]
    anamnese_vegetative: Option<String>,
    #[serde(default)]
    anamnese_sozial: Option<String>,
    #[serde(default)]
    anamnese_familie: Option<String>,
    #[serde(default)]
    beurteilung: Option<String>,
    #[serde(default)]
    red_flags: Option<String>,
    #[serde(default)]
    specialization_ids: Vec<String>,
    #[serde(default)]
    specializations: Vec<PatientNarrativeSpecializationInput>,
    #[serde(default)]
    anamnese_at: Option<String>,
    /// Whether this version becomes the patient's active version. Defaults true.
    #[serde(default)]
    is_active: Option<bool>,
}

#[derive(Deserialize, serde::Serialize)]
struct PatientNarrativeSpecializationInput {
    #[serde(default, alias = "id")]
    specialization_id: Option<String>,
    #[serde(default)]
    narrative_text: Option<String>,
    #[serde(default)]
    assessment_text: Option<String>,
    /// Answers of the specialization's checklist; `narrative_text` is the
    /// readable text the client composed from them.
    #[serde(default)]
    checklist: Option<Value>,
}

/// Upper bound of one stored checklist (template snapshot plus answers).
const NARRATIVE_SPECIALIZATION_CHECKLIST_MAX_BYTES: usize = 64 * 1024;

async fn save_patient_narrative(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Query(query): Query<PatientClinicalSaveQuery>,
    Json(body): Json<PatientNarrativeInput>,
) -> axum::response::Response {
    if let Err(e) = auth.require_capability(Capability::PatientsMedicalEdit) {
        return e;
    }
    match has_patient_edit_access(&state, &auth, patient_uuid).await {
        Ok(true) => {}
        Ok(false) => return err(StatusCode::FORBIDDEN, "Insufficient permissions"),
        Err(resp) => return resp,
    }

    let target_id = match clinical_parse_uuid(body.id.clone()) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let is_update = target_id.is_some();
    let want_active = body.is_active.unwrap_or(true);
    let anamnese_at = match body
        .anamnese_at
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(value) => match parse_clinical_timestamp(value, "anamnese_at") {
            Ok(value) => value,
            Err(response) => return response,
        },
        None => chrono::Utc::now(),
    };
    let aktuelle = clinical_opt_text(body.anamnese_aktuelle.clone());
    let vorgeschichte = clinical_opt_text(body.anamnese_vorgeschichte.clone());
    let vegetative = clinical_opt_text(body.anamnese_vegetative.clone());
    let sozial = clinical_opt_text(body.anamnese_sozial.clone());
    let familie = clinical_opt_text(body.anamnese_familie.clone());
    let beurteilung = clinical_opt_text(body.beurteilung.clone());
    let red_flags = clinical_opt_text(body.red_flags.clone());

    let retention_years = load_patient_clinical_retention_years(&state, 30).await;
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "begin patient narrative tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    match guard_clinical_edit(
        &mut tx,
        &query,
        patient_uuid,
        auth.user_id,
        "narrative",
        &body,
    )
    .await
    {
        Ok(true) => {}
        Ok(false) => return Json(json!({ "ok": true, "idempotent_replay": true })).into_response(),
        Err(response) => return response,
    }

    // Serialize concurrent narrative saves for this patient: without this, two
    // simultaneous "set active" saves could each deactivate-then-insert and both
    // commit an active row, violating the partial unique index (500). The
    // transaction-scoped advisory lock releases on commit/rollback.
    if let Err(e) = sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(patient_uuid.to_string())
        .execute(&mut *tx)
        .await
    {
        tracing::error!(error = %e, patient_id = %patient_uuid, "lock patient narrative");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    let old_value = match load_patient_section_snapshot(
        &mut tx,
        patient_uuid,
        PatientClinicalSection::Narrative,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "snapshot patient narrative");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let narrative_case_id =
        match resolve_patient_case_attribution(&mut tx, patient_uuid, body.case_id).await {
            Ok(value) => value,
            Err(resp) => return resp,
        };
    let specialization_payload = body.specializations;
    let raw_specialization_ids = if specialization_payload.is_empty() {
        body.specialization_ids
    } else {
        specialization_payload
            .iter()
            .filter_map(|item| item.specialization_id.clone())
            .collect()
    };
    let specialization_ids =
        match clinical_specialization_ids(&mut tx, &raw_specialization_ids).await {
            Ok(ids) => ids,
            Err(resp) => return resp,
        };
    if specialization_payload.iter().any(|item| {
        item.checklist.as_ref().is_some_and(|checklist| {
            !checklist.is_null()
                && (!checklist.is_object()
                    || checklist.to_string().len() > NARRATIVE_SPECIALIZATION_CHECKLIST_MAX_BYTES)
        })
    }) {
        return err(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Specialization checklist must be a JSON object of at most 64 KB",
        );
    }
    let specialization_text = specialization_payload
        .into_iter()
        .filter_map(|item| {
            let id = item
                .specialization_id
                .as_deref()
                .and_then(|value| Uuid::parse_str(value.trim()).ok())?;
            Some((
                id,
                (
                    clinical_opt_text(item.narrative_text),
                    clinical_opt_text(item.assessment_text),
                    item.checklist
                        .filter(Value::is_object)
                        .map(|checklist| checklist.to_string()),
                ),
            ))
        })
        .collect::<HashMap<_, _>>();

    // At most one active version per patient: deactivate the rest first.
    if want_active
        && let Err(e) = sqlx::query(
            "UPDATE patient_clinical_narrative SET is_active = false WHERE patient_id = $1",
        )
        .bind(patient_uuid)
        .execute(&mut *tx)
        .await
    {
        tracing::error!(error = %e, patient_id = %patient_uuid, "deactivate patient narratives");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    let saved_id = match target_id {
        Some(id) => {
            let updated = match sqlx::query(
                r#"UPDATE patient_clinical_narrative SET
                       anamnese_aktuelle = $1,
                       anamnese_vorgeschichte = $2,
                       anamnese_vegetative = $3,
                       anamnese_sozial = $4,
                       beurteilung = $5,
                       red_flags = $6,
                       anamnese_at = $7,
                       is_active = $8,
                       case_id = COALESCE($9, case_id),
                       anamnese_familie = $12,
                       updated_at = now()
                   WHERE id = $10 AND patient_id = $11"#,
            )
            .bind(&aktuelle)
            .bind(&vorgeschichte)
            .bind(&vegetative)
            .bind(&sozial)
            .bind(&beurteilung)
            .bind(&red_flags)
            .bind(anamnese_at)
            .bind(want_active)
            .bind(narrative_case_id)
            .bind(id)
            .bind(patient_uuid)
            .bind(&familie)
            .execute(&mut *tx)
            .await
            {
                Ok(res) => res,
                Err(e) => {
                    tracing::error!(error = %e, patient_id = %patient_uuid, "update patient narrative");
                    return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
                }
            };
            if updated.rows_affected() == 0 {
                return err(StatusCode::NOT_FOUND, "Version not found");
            }
            id
        }
        None => {
            let new_id = Uuid::new_v4();
            if let Err(e) = sqlx::query(
                r#"INSERT INTO patient_clinical_narrative
                       (id, patient_id, case_id, anamnese_aktuelle, anamnese_vorgeschichte, anamnese_vegetative,
                        anamnese_sozial, beurteilung, red_flags, anamnese_at, is_active,
                        anamnese_familie)
                   VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)"#,
            )
            .bind(new_id)
            .bind(patient_uuid)
            .bind(narrative_case_id)
            .bind(&aktuelle)
            .bind(&vorgeschichte)
            .bind(&vegetative)
            .bind(&sozial)
            .bind(&beurteilung)
            .bind(&red_flags)
            .bind(anamnese_at)
            .bind(want_active)
            .bind(&familie)
            .execute(&mut *tx)
            .await
            {
                tracing::error!(error = %e, patient_id = %patient_uuid, "insert patient narrative");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
            new_id
        }
    };

    if let Err(e) =
        sqlx::query("DELETE FROM patient_narrative_specializations WHERE narrative_id = $1")
            .bind(saved_id)
            .execute(&mut *tx)
            .await
    {
        tracing::error!(error = %e, narrative_id = %saved_id, "clear narrative specializations");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }
    let specialization_narratives = specialization_ids
        .iter()
        .map(|id| {
            specialization_text
                .get(id)
                .and_then(|values| values.0.clone())
        })
        .collect::<Vec<Option<String>>>();
    let specialization_assessments = specialization_ids
        .iter()
        .map(|id| {
            specialization_text
                .get(id)
                .and_then(|values| values.1.clone())
        })
        .collect::<Vec<Option<String>>>();
    let specialization_checklists = specialization_ids
        .iter()
        .map(|id| {
            specialization_text
                .get(id)
                .and_then(|values| values.2.clone())
        })
        .collect::<Vec<Option<String>>>();
    if !specialization_ids.is_empty()
        && let Err(e) = sqlx::query(
            r#"INSERT INTO patient_narrative_specializations
                   (narrative_id, specialization_id, narrative_text, assessment_text, checklist, sort_order)
               SELECT $1, specialization_id, narrative_text, assessment_text, checklist::jsonb,
                      ordinality::integer - 1
               FROM UNNEST($2::uuid[], $3::text[], $4::text[], $5::text[]) WITH ORDINALITY
                    AS selected(specialization_id, narrative_text, assessment_text, checklist, ordinality)"#,
        )
        .bind(saved_id)
        .bind(&specialization_ids)
        .bind(&specialization_narratives)
        .bind(&specialization_assessments)
        .bind(&specialization_checklists)
        .execute(&mut *tx)
        .await
    {
        tracing::error!(error = %e, narrative_id = %saved_id, "save narrative specializations");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    // Re-select the saved version inside the same transaction so the response is
    // consistent with what was committed.
    let saved_row = match sqlx::query(
        r#"SELECT n.id, n.case_id, n.anamnese_aktuelle, n.anamnese_vorgeschichte, n.anamnese_vegetative, n.anamnese_sozial, n.anamnese_familie,
                  n.beurteilung, n.red_flags, n.source_document_id, n.source_import_id,
                  MAX(COALESCE(d.original_filename, d.auto_name)) AS source_document_name,
                  n.anamnese_at, n.is_active, n.created_at, n.updated_at,
                  COALESCE(array_agg(ms.id ORDER BY pns.sort_order) FILTER (WHERE ms.id IS NOT NULL), ARRAY[]::uuid[]) AS specialization_ids,
                  COALESCE(jsonb_agg(jsonb_build_object(
                      'id', ms.id, 'code', ms.code, 'name_en', ms.name_en, 'name_de', ms.name_de,
                      'name_ru', ms.name_ru, 'is_active', ms.is_active, 'sort_order', ms.sort_order,
                      'narrative_text', pns.narrative_text, 'assessment_text', pns.assessment_text,
                      'checklist', pns.checklist
                  ) ORDER BY pns.sort_order) FILTER (WHERE ms.id IS NOT NULL), '[]'::jsonb) AS specializations
           FROM patient_clinical_narrative n
           LEFT JOIN documents d ON d.id = n.source_document_id
           LEFT JOIN patient_narrative_specializations pns ON pns.narrative_id = n.id
           LEFT JOIN medical_specializations ms ON ms.id = pns.specialization_id
           WHERE n.id = $1
           GROUP BY n.id"#,
    )
    .bind(saved_id)
    .fetch_one(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "reload saved patient narrative");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let saved = narrative_version_json(&saved_row);

    let new_value = match load_patient_section_snapshot(
        &mut tx,
        patient_uuid,
        PatientClinicalSection::Narrative,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "resnapshot patient narrative");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = patient_version_log(
        &mut tx,
        patient_uuid,
        auth.user_id,
        PatientClinicalSection::Narrative,
        narrative_case_id,
        retention_years,
        old_value,
        new_value,
    )
    .await
    {
        tracing::error!(error = %e, patient_id = %patient_uuid, "log patient narrative version");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, patient_id = %patient_uuid, "commit patient narrative");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    state.audit_sender.try_send(audit::domain_event(
        "save_patient_narrative",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "narrative_id": saved_id,
            "anamnese_at": anamnese_at.to_rfc3339(),
            "is_active": want_active,
            "operation": if is_update { "update" } else { "create" },
        }),
    ));
    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.clinical_updated",
        patient_uuid,
        json!({ "section": "narrative" }),
    )
    .await;
    Json(saved).into_response()
}

async fn list_patient_narrative_history(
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

    let rows = match sqlx::query(
        r#"SELECT n.id, n.case_id, n.anamnese_aktuelle, n.anamnese_vorgeschichte, n.anamnese_vegetative, n.anamnese_sozial, n.anamnese_familie,
                  n.beurteilung, n.red_flags, n.source_document_id, n.source_import_id,
                  MAX(COALESCE(d.original_filename, d.auto_name)) AS source_document_name,
                  n.anamnese_at, n.is_active, n.created_at, n.updated_at,
                  COALESCE(array_agg(ms.id ORDER BY pns.sort_order) FILTER (WHERE ms.id IS NOT NULL), ARRAY[]::uuid[]) AS specialization_ids,
                  COALESCE(jsonb_agg(jsonb_build_object(
                      'id', ms.id, 'code', ms.code, 'name_en', ms.name_en, 'name_de', ms.name_de,
                      'name_ru', ms.name_ru, 'is_active', ms.is_active, 'sort_order', ms.sort_order,
                      'narrative_text', pns.narrative_text, 'assessment_text', pns.assessment_text,
                      'checklist', pns.checklist
                  ) ORDER BY pns.sort_order) FILTER (WHERE ms.id IS NOT NULL), '[]'::jsonb) AS specializations
           FROM patient_clinical_narrative n
           LEFT JOIN documents d ON d.id = n.source_document_id
           LEFT JOIN patient_narrative_specializations pns ON pns.narrative_id = n.id
           LEFT JOIN medical_specializations ms ON ms.id = pns.specialization_id
           WHERE n.patient_id = $1
           GROUP BY n.id
           ORDER BY n.anamnese_at DESC, n.updated_at DESC"#,
    )
    .bind(patient_uuid)
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "list patient narrative history");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let versions: Vec<serde_json::Value> = rows.iter().map(narrative_version_json).collect();
    Json(versions).into_response()
}

async fn delete_patient_narrative(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_uuid, narrative_uuid)): Path<(Uuid, Uuid)>,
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
            tracing::error!(error = %e, "begin patient narrative delete tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    if let Err(e) = sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(patient_uuid.to_string())
        .execute(&mut *tx)
        .await
    {
        tracing::error!(error = %e, patient_id = %patient_uuid, "lock patient narrative delete");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    let old_value = match load_patient_section_snapshot(
        &mut tx,
        patient_uuid,
        PatientClinicalSection::Narrative,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "snapshot patient narrative before delete");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let deleted = match sqlx::query(
        "DELETE FROM patient_clinical_narrative WHERE id = $1 AND patient_id = $2 RETURNING id, anamnese_at",
    )
    .bind(narrative_uuid)
    .bind(patient_uuid)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, narrative_id = %narrative_uuid, "delete patient narrative");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    let Some(deleted) = deleted else {
        return err(StatusCode::NOT_FOUND, "Version not found");
    };
    let deleted_anamnese_at = deleted
        .get::<chrono::DateTime<chrono::Utc>, _>("anamnese_at")
        .to_rfc3339();

    let active_row = match sqlx::query(
        r#"SELECT n.id, n.case_id, n.anamnese_aktuelle, n.anamnese_vorgeschichte, n.anamnese_vegetative, n.anamnese_sozial, n.anamnese_familie,
                  n.beurteilung, n.red_flags, n.source_document_id, n.source_import_id,
                  MAX(COALESCE(d.original_filename, d.auto_name)) AS source_document_name,
                  n.anamnese_at, n.is_active, n.created_at, n.updated_at,
                  COALESCE(array_agg(ms.id ORDER BY pns.sort_order) FILTER (WHERE ms.id IS NOT NULL), ARRAY[]::uuid[]) AS specialization_ids,
                  COALESCE(jsonb_agg(jsonb_build_object(
                      'id', ms.id, 'code', ms.code, 'name_en', ms.name_en, 'name_de', ms.name_de,
                      'name_ru', ms.name_ru, 'is_active', ms.is_active, 'sort_order', ms.sort_order,
                      'narrative_text', pns.narrative_text, 'assessment_text', pns.assessment_text,
                      'checklist', pns.checklist
                  ) ORDER BY pns.sort_order) FILTER (WHERE ms.id IS NOT NULL), '[]'::jsonb) AS specializations
           FROM patient_clinical_narrative n
           LEFT JOIN documents d ON d.id = n.source_document_id
           LEFT JOIN patient_narrative_specializations pns ON pns.narrative_id = n.id
           LEFT JOIN medical_specializations ms ON ms.id = pns.specialization_id
           WHERE n.patient_id = $1 AND n.is_active = true
           GROUP BY n.id
           ORDER BY n.updated_at DESC
           LIMIT 1"#,
    )
    .bind(patient_uuid)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "reload active patient narrative after delete");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let active_row = if active_row.is_some() {
        active_row
    } else {
        match sqlx::query(
            r#"UPDATE patient_clinical_narrative
               SET is_active = true
               WHERE id = (
                   SELECT id
                   FROM patient_clinical_narrative
                   WHERE patient_id = $1
                   ORDER BY anamnese_at DESC, updated_at DESC, created_at DESC
                   LIMIT 1
               )
               RETURNING id, case_id, anamnese_aktuelle, anamnese_vorgeschichte, anamnese_vegetative, anamnese_sozial, anamnese_familie,
                         beurteilung, red_flags, source_document_id, source_import_id,
                         anamnese_at, is_active, created_at, updated_at,
                         COALESCE((SELECT array_agg(ms.id ORDER BY pns.sort_order)
                                   FROM patient_narrative_specializations pns
                                   JOIN medical_specializations ms ON ms.id = pns.specialization_id
                                   WHERE pns.narrative_id = patient_clinical_narrative.id), ARRAY[]::uuid[]) AS specialization_ids,
                         COALESCE((SELECT jsonb_agg(jsonb_build_object(
                                      'id', ms.id, 'code', ms.code, 'name_en', ms.name_en,
                                      'name_de', ms.name_de, 'name_ru', ms.name_ru,
                                      'is_active', ms.is_active, 'sort_order', ms.sort_order,
                                      'narrative_text', pns.narrative_text,
                                      'assessment_text', pns.assessment_text,
                                      'checklist', pns.checklist
                                  ) ORDER BY pns.sort_order)
                                   FROM patient_narrative_specializations pns
                                   JOIN medical_specializations ms ON ms.id = pns.specialization_id
                                   WHERE pns.narrative_id = patient_clinical_narrative.id), '[]'::jsonb) AS specializations"#,
        )
        .bind(patient_uuid)
        .fetch_optional(&mut *tx)
        .await
        {
            Ok(row) => row,
            Err(e) => {
                tracing::error!(error = %e, patient_id = %patient_uuid, "activate fallback patient narrative after delete");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        }
    };

    let active = active_row.as_ref().map(narrative_version_json);

    let new_value = match load_patient_section_snapshot(
        &mut tx,
        patient_uuid,
        PatientClinicalSection::Narrative,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "resnapshot patient narrative after delete");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = patient_version_log(
        &mut tx,
        patient_uuid,
        auth.user_id,
        PatientClinicalSection::Narrative,
        None,
        retention_years,
        old_value,
        new_value,
    )
    .await
    {
        tracing::error!(error = %e, patient_id = %patient_uuid, "log patient narrative delete version");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, patient_id = %patient_uuid, "commit patient narrative delete");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    state.audit_sender.try_send(audit::domain_event(
        "delete_patient_narrative",
        Some(auth.user_id),
        "patient",
        Some(patient_uuid),
        json!({
            "narrative_id": narrative_uuid,
            "anamnese_at": deleted_anamnese_at,
        }),
    ));
    crate::realtime::publish_patient_event(
        &state,
        Some(auth.user_id),
        "patient.clinical_updated",
        patient_uuid,
        json!({ "section": "narrative" }),
    )
    .await;
    Json(active).into_response()
}

#[derive(Deserialize)]
struct PatientVerlaufSave {
    items: Vec<PatientVerlaufItem>,
}

#[derive(Deserialize)]
struct PatientVerlaufItem {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    case_id: Option<String>,
    #[serde(default)]
    provider_id: Option<String>,
    #[serde(default)]
    doctor_id: Option<String>,
    #[serde(default)]
    occurred_on: Option<String>,
    #[serde(default)]
    note: Option<String>,
}

async fn save_patient_verlauf(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_uuid): Path<Uuid>,
    Json(body): Json<PatientVerlaufSave>,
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
            tracing::error!(error = %e, "begin patient verlauf tx");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };

    let old_value =
        match load_patient_section_snapshot(&mut tx, patient_uuid, PatientClinicalSection::Verlauf)
            .await
        {
            Ok(value) => value,
            Err(e) => {
                tracing::error!(error = %e, patient_id = %patient_uuid, "snapshot patient verlauf");
                return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
            }
        };
    let existing_provenance = match sqlx::query(
        "SELECT id, source_document_id, source_import_id, source_candidate_id, source_page
         FROM patient_clinical_verlauf WHERE patient_id = $1",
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
                        row.get::<Option<i32>, _>("source_page"),
                    ),
                )
            })
            .collect::<HashMap<_, _>>(),
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "load patient verlauf provenance");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = sqlx::query("DELETE FROM patient_clinical_verlauf WHERE patient_id = $1")
        .bind(patient_uuid)
        .execute(&mut *tx)
        .await
    {
        tracing::error!(error = %e, patient_id = %patient_uuid, "delete patient verlauf");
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
        let Some(note) = clinical_opt_text(item.note) else {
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
        let occurred_on = match clinical_parse_date(item.occurred_on, "occurred_on") {
            Ok(value) => value,
            Err(resp) => return resp,
        };
        let (provider_id, doctor_id) =
            match clinical_resolve_attribution(&state, item.provider_id, item.doctor_id).await {
                Ok(pair) => pair,
                Err(resp) => return resp,
            };

        let saved_id = row_id.unwrap_or_else(Uuid::new_v4);
        let (source_document_id, source_import_id, source_candidate_id, source_page) = row_id
            .and_then(|id| existing_provenance.get(&id).cloned())
            .unwrap_or((None, None, None, None));
        if let Err(e) = sqlx::query(
            r#"INSERT INTO patient_clinical_verlauf
                   (id, patient_id, case_id, provider_id, doctor_id, occurred_on, note, sort_order,
                    source_document_id, source_import_id, source_candidate_id, source_page)
               VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)"#,
        )
        .bind(saved_id)
        .bind(patient_uuid)
        .bind(item_case_id)
        .bind(provider_id)
        .bind(doctor_id)
        .bind(occurred_on)
        .bind(&note)
        .bind(saved)
        .bind(source_document_id)
        .bind(source_import_id)
        .bind(source_candidate_id)
        .bind(source_page)
        .execute(&mut *tx)
        .await
        {
            tracing::error!(error = %e, patient_id = %patient_uuid, "insert patient verlauf");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
        saved += 1;
    }

    let new_value = match load_patient_section_snapshot(
        &mut tx,
        patient_uuid,
        PatientClinicalSection::Verlauf,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "resnapshot patient verlauf");
            return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
        }
    };
    if let Err(e) = patient_version_log(
        &mut tx,
        patient_uuid,
        auth.user_id,
        PatientClinicalSection::Verlauf,
        version_log_case_id(&used_cases),
        retention_years,
        old_value,
        new_value,
    )
    .await
    {
        tracing::error!(error = %e, patient_id = %patient_uuid, "log patient verlauf version");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, patient_id = %patient_uuid, "commit patient verlauf");
        return err(StatusCode::INTERNAL_SERVER_ERROR, "Failed");
    }

    state.audit_sender.try_send(audit::domain_event(
        "save_patient_verlauf",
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
        json!({ "section": "verlauf" }),
    )
    .await;
    Json(json!({ "ok": true, "count": saved })).into_response()
}

#[derive(Deserialize)]
struct PatientProcedureInput {
    #[serde(default)]
    case_id: Option<String>,
    #[serde(default)]
    provider_id: Option<String>,
    #[serde(default)]
    doctor_id: Option<String>,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    ops_code: Option<String>,
    #[serde(default)]
    performed_on: Option<String>,
    #[serde(default)]
    note: Option<String>,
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

/// The documented answer «no known allergies» (client list 2026-12-10): an
/// allergy entry of its own, with a note and a proof, never beside another
/// allergy.
pub(crate) const NO_KNOWN_ALLERGIES: &str = "none";
const NO_KNOWN_ALLERGIES_LABEL: &str = "Keine bekannten Allergien";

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

/// Validates an optional `allergy_category` input for a clinical warning.
/// For `cave` rows this always clears to `None`; for `allergie` rows empty/missing
/// input is allowed (`None`) while any unknown category is rejected with HTTP 422.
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

/// One Allergie/CAVE entry from the replace-all clinical-warnings save. `kind`
/// is taken from the request body (not per item); `allergy_category`/`reaction`/`severity`
/// are allergy-only and ignored for CAVE rows.
#[derive(Deserialize, serde::Serialize)]
struct PatientClinicalWarningInput {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    allergy_category: Option<String>,
    #[serde(default)]
    reaction: Option<String>,
    #[serde(default)]
    severity: Option<String>,
    #[serde(default)]
    note: Option<String>,
    /// Allergies only. Absent keeps the stored proof; null removes it.
    #[serde(default, deserialize_with = "deserialize_present_text")]
    proof_document_id: Option<Option<String>>,
}

/// What an allergy or CAVE entry held before a save: (label, category,
/// reaction, severity, note, proof) and its two days.
type ClinicalWarningContent = (
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<Uuid>,
);

struct StoredClinicalWarning {
    content: ClinicalWarningContent,
    created_at: chrono::DateTime<chrono::Utc>,
    updated_at: chrono::DateTime<chrono::Utc>,
}

/// A proof for an allergy entry is a kept document of the same patient.
async fn clinical_warning_proof_belongs_to(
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

/// Body for POST /patients/:id/clinical-warnings: replace-all for a single
/// `kind` ("allergie" | "cave").
#[derive(Deserialize, serde::Serialize)]
struct PatientClinicalWarningsBody {
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    items: Vec<PatientClinicalWarningInput>,
}

async fn save_patient_procedures(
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

/// Replace-all save for ONE clinical-warnings list (Allergien or CAVE). The
/// request `kind` decides which list is replaced; the other kind's rows are
/// left untouched. Mirrors save_patient_diagnoses (tx DELETE-all + per-item
/// INSERT) but scoped to the single kind.
async fn save_patient_clinical_warnings(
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
    // What each kept entry held before the save: its day of entry, its last
    // change and its proof stay unless its content changes (client list
    // 2026-12-10). A replace-all save rewrites the rows under their old ids.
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
        // allergy_category/reaction/severity are allergy-only; never persist them for CAVE rows.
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
        // «No known allergies» and an allergy never stand side by side; the
        // rule holds for what the record keeps after a merge save too.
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
struct PatientImpfstatusInput {
    #[serde(default)]
    status_text: Option<String>,
}

async fn get_patient_impfstatus(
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

/// Upsert the patient's Impfstatus (free-text 1:1 state, moved from the case
/// per RFC D4). Empty text clears the record but keeps the row for the trail.
async fn save_patient_impfstatus(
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

// ---------------------------------------------------------------------------
// Medical summary: a consistent, read-only snapshot of saved clinical records.
// ---------------------------------------------------------------------------

pub(crate) async fn load_clinical_report_data(
    state: &AppState,
    patient_uuid: Uuid,
    today: &str,
) -> Result<Option<Value>, sqlx::Error> {
    let mut transaction = state.db.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *transaction)
        .await?;
    let patient = sqlx::query_scalar::<_, Value>(
        "SELECT jsonb_build_object('first_name', first_name, 'last_name', last_name,
         'birth_date', birth_date, 'patient_id', patient_id, 'clinical_warnings', clinical_warnings)
         FROM patients WHERE id = $1",
    )
    .bind(patient_uuid)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some(patient) = patient else {
        return Ok(None);
    };
    let mut data = Map::new();
    data.insert("patient".into(), patient);

    // Table/filter/order identifiers below are constants, never request values.
    // JSON preserves partially specified clinical dates and all clinical fields;
    // the PDF formatter explicitly selects fields suitable for the report.
    for (key, table, filter, order) in [
        (
            "diagnoses",
            "patient_diagnoses",
            "",
            "r.sort_order, r.created_at, r.id",
        ),
        (
            "procedures",
            "patient_procedures",
            "",
            "r.sort_order, r.created_at, r.id",
        ),
        (
            "examinations",
            "patient_examinations",
            "",
            "r.sort_order, r.created_at, r.id",
        ),
        (
            "verlauf",
            "patient_clinical_verlauf",
            "",
            "r.occurred_on NULLS LAST, r.sort_order, r.created_at, r.id",
        ),
        (
            "medications",
            "patient_medications",
            " AND r.superseded_at IS NULL AND r.status = 'aktiv' AND NOT COALESCE(r.on_hold, false)
           AND (NULLIF(BTRIM(r.einnahme_von), '') IS NULL OR BTRIM(r.einnahme_von) <= $2)
           AND (NULLIF(BTRIM(r.einnahme_bis), '') IS NULL OR BTRIM(r.einnahme_bis) >= $2)",
            "r.sort_order, r.created_at, r.id",
        ),
    ] {
        let query = format!(
            "SELECT to_jsonb(r) || jsonb_build_object(
                'provider_name', p.name, 'doctor_name', d.name, 'doctor_title', d.title,
                'doctor_fachbereich', d.fachbereich,
                'source_document_name', COALESCE(doc.original_filename, doc.auto_name))
             FROM {table} r
             LEFT JOIN providers p ON p.id = r.provider_id
             LEFT JOIN provider_doctors d ON d.id = r.doctor_id
             LEFT JOIN documents doc ON doc.id = (to_jsonb(r)->>'source_document_id')::uuid
             WHERE r.patient_id = $1 {filter} ORDER BY {order}"
        );
        let mut query =
            sqlx::query_scalar::<_, Value>(sqlx::AssertSqlSafe::<&str>(&query)).bind(patient_uuid);
        if key == "medications" {
            query = query.bind(today);
        }
        data.insert(key.into(), json!(query.fetch_all(&mut *transaction).await?));
    }
    for (key, query) in [
        ("warnings", "SELECT to_jsonb(w) FROM patient_clinical_warnings w WHERE patient_id = $1 ORDER BY kind, CASE allergy_category WHEN 'medication' THEN 0 WHEN 'plaster' THEN 1 WHEN 'contrast_media' THEN 2 WHEN 'iodine' THEN 3 WHEN 'latex' THEN 4 WHEN 'other' THEN 5 WHEN 'none' THEN 7 ELSE 6 END, sort_order, created_at, id"),
        ("recommendations", "SELECT to_jsonb(r) || jsonb_build_object(
                'doctor_name', dr.name, 'doctor_title', dr.title, 'doctor_fachbereich', dr.fachbereich,
                'provider_name', p.name, 'source_document_name', COALESCE(d.original_filename, d.auto_name))
             FROM patient_recommendations r
             LEFT JOIN provider_doctors dr ON dr.id = r.source_doctor_id
             LEFT JOIN providers p ON p.id = dr.provider_id
             LEFT JOIN documents d ON d.id = r.source_document_id
             WHERE r.patient_id = $1 ORDER BY r.created_at, r.id"),
        ("vitals", "SELECT to_jsonb(v) || jsonb_build_object('source_document_name', COALESCE(d.original_filename, d.auto_name))
             FROM patient_vital_measurements v
             LEFT JOIN documents d ON d.id = v.source_document_id
             WHERE v.patient_id = $1 ORDER BY v.measured_at DESC, v.created_at DESC, v.id LIMIT 1"),
    ] {
        let rows = sqlx::query_scalar::<_, Value>(query).bind(patient_uuid).fetch_all(&mut *transaction).await?;
        data.insert(key.into(), json!(rows));
    }
    let narrative = sqlx::query_scalar::<_, Value>(
        "SELECT to_jsonb(n) || jsonb_build_object(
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
         WHERE n.patient_id = $1 AND n.is_active ORDER BY n.updated_at DESC, n.id LIMIT 1"
    ).bind(patient_uuid).fetch_optional(&mut *transaction).await?;
    data.insert("narrative".into(), narrative.unwrap_or(Value::Null));
    let vaccination = sqlx::query_scalar::<_, Value>(
        "SELECT jsonb_build_object('status_text', status_text) FROM patient_impfstatus WHERE patient_id = $1"
    ).bind(patient_uuid).fetch_optional(&mut *transaction).await?;
    data.insert("impfstatus".into(), vaccination.unwrap_or(Value::Null));
    transaction.commit().await?;
    Ok(Some(Value::Object(data)))
}

async fn get_patient_clinical_pdf(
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
    // The reader's field policy closes whole sections (F-099): they are left
    // out of the PDF and blanked in its data.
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
    let printed_by =
        match sqlx::query_scalar::<_, Option<String>>("SELECT name FROM users WHERE id = $1")
            .bind(auth.user_id)
            .fetch_optional(&state.db)
            .await
        {
            Ok(name) => name
                .flatten()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "GMED".into()),
            Err(error) => {
                tracing::error!(error = %error, "load clinical PDF issuer");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to build clinical PDF",
                );
            }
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
    let brand = match load_patient_label_agency_settings(&state).await {
        Ok(agency) => patient_pdf_brand(agency),
        Err(response) => return response,
    };
    let specialization_labels =
        match crate::services::specialization_labels::SpecializationLabels::load(&state.db).await {
            Ok(labels) => labels,
            Err(error) => {
                tracing::error!(error = %error, "load specialization labels for clinical PDF");
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to build clinical PDF",
                );
            }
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
    let bytes = match crate::services::patient_clinical_pdf::build_clinical_report_pdf(&context) {
        Ok(bytes) => bytes,
        Err(error) => {
            tracing::error!(error, patient_id = %patient_uuid, "render clinical PDF");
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

// ---------------------------------------------------------------------------
// Current patient medication plan, generated from saved prescriptions.
// ---------------------------------------------------------------------------

#[derive(Deserialize, Default)]
struct PatientPdfQuery {
    lang: Option<String>,
    sections: Option<String>,
}

// ---------------------------------------------------------------------------
// Laboratory results: a branded table kept separate from the medical summary.
// ---------------------------------------------------------------------------

async fn get_patient_lab_results_pdf(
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
    // Laboratory values are health indicators: the reader's `vitals` field
    // policy closes the whole PDF (F-099).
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

    let patient = match sqlx::query(
        "SELECT first_name, last_name, birth_date, patient_id FROM patients WHERE id = $1",
    )
    .bind(patient_uuid)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Patient not found"),
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_uuid, "load patient for laboratory results PDF");
            return fail();
        }
    };
    let rows = match sqlx::query(
        r#"SELECT lr.measured_at, lr.measured_at_precision, lr.panel, lr.laboratory_name,
                  lr.analyte_name, lr.result_text, lr.numeric_result, lr.comparator, lr.unit,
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
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, patient_id = %patient_uuid, "load laboratory results PDF rows");
            return fail();
        }
    };
    if rows.is_empty() {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "lab_results_empty");
    }

    let issuer = sqlx::query_scalar::<_, Option<String>>("SELECT name FROM users WHERE id = $1")
        .bind(auth.user_id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
        .flatten()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "GMED".into());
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
    let entries = rows
        .iter()
        .map(|row| {
            let measured_at = row.get::<chrono::DateTime<chrono::Utc>, _>("measured_at");
            let measured_at = measured_at.with_timezone(&chrono_tz::Europe::Berlin);
            let measured_at_precision = text(row, "measured_at_precision");
            let measured = if measured_at_precision == "date" {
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
                cells: [
                    measured,
                    text(row, "panel"),
                    text(row, "laboratory_name"),
                    text(row, "analyte_name"),
                    result,
                    text(row, "unit"),
                    reference,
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

    let brand = match load_patient_label_agency_settings(&state).await {
        Ok(agency) => patient_pdf_brand(agency),
        Err(response) => return response,
    };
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
    let bytes = match crate::services::patient_lab_results_pdf::build_lab_results_pdf(&context) {
        Ok(bytes) => bytes,
        Err(error) => {
            tracing::error!(error, patient_id = %patient_uuid, "render laboratory results PDF");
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

async fn get_patient_medikationsplan_pdf(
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
    // The reader's `medications` field policy closes the plan (F-099).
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

    let patient = match sqlx::query(
        "SELECT first_name, last_name, birth_date, gender, patient_id FROM patients WHERE id = $1",
    )
    .bind(patient_uuid)
    .fetch_optional(&state.db)
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return err(StatusCode::NOT_FOUND, "Patient not found"),
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "load patient for Medikationsplan");
            return fail();
        }
    };

    let med_rows = match sqlx::query(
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
           ORDER BY m.sort_order, m.created_at"#,
    )
    .bind(patient_uuid)
    .bind(today.format("%Y-%m-%d").to_string())
    .fetch_all(&state.db)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, patient_id = %patient_uuid, "load medications for Medikationsplan");
            return fail();
        }
    };

    if med_rows.is_empty() {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "medication_plan_empty");
    }

    let issuer_row = sqlx::query(
        r#"SELECT name,
                  (SELECT value #>> '{}' FROM system_settings WHERE key = 'agency_name') AS agency_name
           FROM users
           WHERE id = $1"#,
    )
        .bind(auth.user_id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten();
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
            // Readable names instead of the stored codes ("TABL" / "Oral").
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
    let brand = match load_patient_label_agency_settings(&state).await {
        Ok(agency) => patient_pdf_brand(agency),
        Err(response) => return response,
    };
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
    let bytes = match crate::services::patient_medication_pdf::build_medication_plan_pdf(&context) {
        Ok(bytes) => bytes,
        Err(error) => {
            tracing::error!(error, patient_id = %patient_uuid, "render patient medication plan");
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

#[cfg(test)]
mod unicode_pdf_tests {
    use super::{
        normalize_patient_lab_result_correction_payload, normalize_patient_lab_result_payload,
        normalize_patient_vital_measurement_payload,
    };
    use serde_json::json;

    #[test]
    fn vital_measurement_preserves_date_precision() {
        let date_only = normalize_patient_vital_measurement_payload(&json!({
            "measured_at": "2026-08-11",
            "heart_rate": 68,
        }))
        .expect("date-only vital should normalize");
        assert_eq!(date_only.measured_at_precision, "date");

        let timestamp = normalize_patient_vital_measurement_payload(&json!({
            "measured_at": "2026-08-11T09:00:00Z",
            "heart_rate": 68,
        }))
        .expect("timestamped vital should normalize");
        assert_eq!(timestamp.measured_at_precision, "datetime");

        assert!(
            normalize_patient_vital_measurement_payload(&json!({
                "measured_at": "2026-08-11T09:00:00",
                "heart_rate": 68,
                "source_country": "DE",
                "source_import_id": uuid::Uuid::nil(),
                "source_candidate_id": "vital-1",
            }))
            .is_err(),
            "imported naive datetimes must not be interpreted as UTC",
        );
    }

    #[test]
    fn lab_result_preserves_date_precision_and_rejects_imported_naive_time() {
        let date_only = normalize_patient_lab_result_payload(&json!({
            "measured_at": "2026-08-11",
            "analyte_name": "Leukocytes",
            "result_text": "6.1",
        }))
        .expect("date-only lab result should normalize");
        assert_eq!(date_only.measured_at_precision, "date");

        assert!(
            normalize_patient_lab_result_payload(&json!({
                "measured_at": "2026-08-11T09:00:00",
                "analyte_name": "Leukocytes",
                "result_text": "6.1",
                "source_country": "DE",
                "source_import_id": uuid::Uuid::nil(),
                "source_candidate_id": "lab-1",
            }))
            .is_err(),
            "imported naive lab datetimes must not be interpreted as UTC",
        );
    }

    #[test]
    fn lab_correction_note_limit_counts_unicode_characters() {
        let payload = |correction_note: String| {
            json!({
                "measured_at": "2026-08-11",
                "analyte_name": "Hemoglobin",
                "result_text": "12.8",
                "numeric_result": 12.8,
                "abnormal_flag": "normal",
                "correction_note": correction_note,
            })
        };

        assert!(
            normalize_patient_lab_result_correction_payload(&payload("я".repeat(500))).is_ok(),
            "500 Unicode characters must be accepted",
        );
        assert!(
            normalize_patient_lab_result_correction_payload(&payload("я".repeat(501))).is_err(),
            "501 Unicode characters must be rejected",
        );
    }

    #[test]
    fn lab_correction_requires_consistent_text_and_numeric_projection() {
        assert!(
            normalize_patient_lab_result_correction_payload(&json!({
                "measured_at": "2026-08-11",
                "analyte_name": "Leukozyten",
                "result_text": "14.000",
                "numeric_result": 14000.0,
                "unit": "/μL",
                "abnormal_flag": "unknown",
                "correction_note": "Checked against source",
            }))
            .is_ok(),
            "German thousands grouping must match the explicit numeric projection",
        );
        assert!(
            normalize_patient_lab_result_correction_payload(&json!({
                "measured_at": "2026-08-11",
                "analyte_name": "CRP",
                "result_text": "≤ 0,5 mg/L",
                "numeric_result": 0.5,
                "comparator": "<=",
                "unit": "mg/L",
                "abnormal_flag": "unknown",
                "correction_note": "Checked against source",
            }))
            .is_ok(),
            "comma decimals with a canonicalized Unicode comparator must be accepted",
        );
        for grouped in ["14 000", "14\u{00a0}000", "14\u{202f}000"] {
            assert!(
                normalize_patient_lab_result_correction_payload(&json!({
                    "measured_at": "2026-08-11",
                    "analyte_name": "Leukozyten",
                    "result_text": grouped,
                    "numeric_result": 14000.0,
                    "unit": "/μL",
                    "abnormal_flag": "unknown",
                    "correction_note": "Checked against source",
                }))
                .is_ok(),
                "grouping whitespace in {grouped:?} must be accepted",
            );
        }
        assert!(
            normalize_patient_lab_result_correction_payload(&json!({
                "measured_at": "2026-08-11",
                "analyte_name": "Qualitative result",
                "result_text": "negative",
                "numeric_result": 0.0,
                "abnormal_flag": "normal",
                "correction_note": "Checked against source",
            }))
            .is_err(),
            "textual results must not retain a stale numeric projection",
        );
        for complex_result in ["2+", "1:80", "0-1"] {
            assert!(
                normalize_patient_lab_result_correction_payload(&json!({
                    "measured_at": "2026-08-11",
                    "analyte_name": "Complex qualitative result",
                    "result_text": complex_result,
                    "abnormal_flag": "unknown",
                    "correction_note": "Checked against source",
                }))
                .is_ok(),
                "{complex_result:?} must remain a correctable complex textual value",
            );
        }
        assert!(
            normalize_patient_lab_result_correction_payload(&json!({
                "measured_at": "2026-08-11",
                "analyte_name": "Semi-quantitative result",
                "result_text": "2+",
                "numeric_result": 2.0,
                "abnormal_flag": "unknown",
                "correction_note": "Checked against source",
            }))
            .is_err(),
            "complex textual values must reject a stale numeric projection",
        );
        assert!(
            normalize_patient_lab_result_correction_payload(&json!({
                "measured_at": "2026-08-11",
                "analyte_name": "Hemoglobin",
                "result_text": "13.2 (H)",
                "numeric_result": 13.2,
                "abnormal_flag": "high",
                "correction_note": "Checked against source",
            }))
            .is_ok(),
            "a known high annotation must not be interpreted as a unit",
        );
        assert!(
            normalize_patient_lab_result_correction_payload(&json!({
                "measured_at": "2026-08-11",
                "analyte_name": "Hemoglobin",
                "result_text": "13.2 (H)",
                "numeric_result": 13.2,
                "abnormal_flag": "normal",
                "correction_note": "Checked against source",
            }))
            .is_err(),
            "a high annotation must reject a contradictory abnormal_flag",
        );
        assert!(
            normalize_patient_lab_result_correction_payload(&json!({
                "measured_at": "2026-08-11",
                "analyte_name": "Localized value",
                "result_text": "1.234,5",
                "numeric_result": 1234.5,
                "abnormal_flag": "unknown",
                "correction_note": "Checked against source",
            }))
            .is_ok(),
            "mixed German grouping/decimal separators must be supported",
        );
        assert!(
            normalize_patient_lab_result_correction_payload(&json!({
                "measured_at": "2026-08-11",
                "analyte_name": "Localized value",
                "result_text": "1,234.5",
                "numeric_result": 1234.5,
                "abnormal_flag": "unknown",
                "correction_note": "Checked against source",
            }))
            .is_ok(),
            "mixed English grouping/decimal separators must be supported",
        );
    }
}

#[cfg(test)]
mod required_document_rule_tests {
    use super::{
        RequiredDocumentCandidate, RequiredPatientDocumentRule, normalized_document_code,
        parse_required_patient_document_rules, required_document_rule_matches,
    };
    use serde_json::json;

    /// The default rules after the migration
    /// `required_documents_category_tree_document_numbers` (QA 2026-10-11).
    fn default_rules() -> (RequiredPatientDocumentRule, RequiredPatientDocumentRule) {
        let mut rules = parse_required_patient_document_rules(&json!([
            {
                "key": "passport",
                "label": "Reisepass",
                "art": ["identity", "passport", "passport_scan", "personal_passport", "reisepass"],
                "category": ["identity", "passport", "personal_passport"]
            },
            {
                "key": "consent_form",
                "label": "Einverständniserklärung",
                "art": [
                    "consent", "consent_data_release", "consent_data_release_child",
                    "consent_data_release_single", "consent_form",
                    "einverstaendniserklaerung", "gdpr_consent", "privacy_consents"
                ],
                "category": [],
                "signed": true
            }
        ]))
        .unwrap_or_else(|_| panic!("default rules parse"));
        let consent = rules.pop().unwrap();
        let passport = rules.pop().unwrap();
        (passport, consent)
    }

    fn document<'a>(
        art: &'a str,
        generated_template_id: &'a str,
        category: &'a str,
        signed: bool,
    ) -> RequiredDocumentCandidate<'a> {
        RequiredDocumentCandidate {
            art,
            generated_template_id,
            category,
            compliance_kind: "",
            signed,
        }
    }

    /// QA 2026-10-12 B2-07: a converted lead's signed consent (type and
    /// compliance kind `dsgvo`) and any signed document of the DSGVO family
    /// fulfil the consent form, as they set "DSGVO" in the legal status; a
    /// signed Schweigepflichtsentbindung does not.
    #[test]
    fn every_signed_dsgvo_consent_fulfils_the_consent_form() {
        let (passport, consent) = default_rules();
        let converted = RequiredDocumentCandidate {
            art: "dsgvo",
            generated_template_id: "",
            category: "",
            compliance_kind: "dsgvo",
            signed: true,
        };
        assert!(required_document_rule_matches(&consent, &converted));
        assert!(!required_document_rule_matches(&passport, &converted));
        // Signed as a DSGVO consent, typed by hand as something else.
        let scan = RequiredDocumentCandidate {
            art: "uploaded_document",
            generated_template_id: "",
            category: "administrative",
            compliance_kind: "dsgvo",
            signed: true,
        };
        assert!(required_document_rule_matches(&consent, &scan));
        // Unsigned it fulfils nothing.
        let draft = RequiredDocumentCandidate {
            signed: false,
            ..converted
        };
        assert!(!required_document_rule_matches(&consent, &draft));
        let release = RequiredDocumentCandidate {
            art: "confidentiality_release",
            generated_template_id: "confidentiality_release",
            category: "consent",
            compliance_kind: "confidentiality_release",
            signed: true,
        };
        assert!(!required_document_rule_matches(&consent, &release));
        // A rule configured with only one code of the family still accepts
        // the whole family.
        let narrow = parse_required_patient_document_rules(&json!([
            { "key": "consent_form", "label": "EW", "art": ["einverstaendniserklaerung"], "signed": true }
        ]))
        .unwrap_or_else(|_| panic!("narrow rule parses"))
        .pop()
        .unwrap();
        assert!(required_document_rule_matches(&narrow, &converted));
        assert!(required_document_rule_matches(
            &narrow,
            &document("privacy_consents", "privacy_consents", "consent", true)
        ));
    }

    #[test]
    fn another_persons_file_never_fulfils_the_patients_rule() {
        let (passport, consent) = default_rules();
        assert!(required_document_rule_matches(
            &passport,
            &document("passport_scan", "", "", false)
        ));
        assert!(required_document_rule_matches(
            &passport,
            &document("identity", "", "identity", false)
        ));
        for art in ["payer_identity", "representative_identity"] {
            assert!(
                !required_document_rule_matches(&passport, &document(art, "", "identity", false)),
                "{art}"
            );
        }
        for art in ["payer_funds_proof", "representative_authority"] {
            assert!(
                !required_document_rule_matches(
                    &consent,
                    &document(art, "", "administrative", true)
                ),
                "{art}"
            );
        }
    }

    /// QA 2026-10-11 B-11, B-18: the passport category of the category tree
    /// and a converted lead's identity document fulfil the passport rule.
    #[test]
    fn passport_rule_accepts_the_category_tree_and_the_identity_document() {
        let (passport, _) = default_rules();
        for (art, category) in [
            ("patient_upload", "personal_passport"),
            ("personal_passport", "personal_passport"),
            ("identity", "administrative"),
            ("document", "identity"),
        ] {
            assert!(
                required_document_rule_matches(&passport, &document(art, "", category, false)),
                "{art} / {category}"
            );
        }
        assert!(!required_document_rule_matches(
            &passport,
            &document("patient_upload", "", "personal_residence_permit", false)
        ));
    }

    /// QA 2026-10-11 B-06: only a signed consent of the DSGVO family fulfils
    /// the consent form; a draft, a sticker or another administrative
    /// document never does.
    #[test]
    fn consent_rule_needs_a_signed_consent_document() {
        let (_, consent) = default_rules();
        assert!(!required_document_rule_matches(
            &consent,
            &document("privacy_consents", "privacy_consents", "consent", false)
        ));
        assert!(required_document_rule_matches(
            &consent,
            &document("privacy_consents", "privacy_consents", "consent", true)
        ));
        assert!(required_document_rule_matches(
            &consent,
            &document(
                "consent_data_release",
                "consent_data_release_child",
                "consent",
                true
            )
        ));
        for (art, template, category) in [
            (
                "patient_sticker",
                "patient_sticker_compact",
                "administrative",
            ),
            (
                "confidentiality_release",
                "confidentiality_release",
                "consent",
            ),
            ("privacy_information", "privacy_information", "consent"),
            (
                "appointment_confirmation",
                "appointment_confirmation",
                "administrative_appointment_confirmation",
            ),
        ] {
            assert!(
                !required_document_rule_matches(&consent, &document(art, template, category, true)),
                "{template}"
            );
        }
        // A scan typed by hand as "Einverständniserklärung" counts once signed.
        let typed = normalized_document_code("Einverständniserklärung");
        assert_eq!(typed, "einverstaendniserklaerung");
        assert!(required_document_rule_matches(
            &consent,
            &document(&typed, "", "", true)
        ));
    }

    #[test]
    fn a_rule_without_a_boolean_signed_flag_is_invalid() {
        assert!(
            parse_required_patient_document_rules(&json!([
                { "key": "consent_form", "label": "Consent", "art": ["consent"], "signed": "yes" }
            ]))
            .is_err()
        );
        let rules = parse_required_patient_document_rules(&json!([
            { "key": "passport", "label": "Passport", "art": ["Reise-Pass"] }
        ]))
        .unwrap_or_else(|_| panic!("rule parses"));
        assert!(!rules[0].signed);
        assert_eq!(rules[0].art, vec!["reise_pass".to_string()]);
    }

    #[test]
    fn patient_list_search_fields_exclude_hidden_and_masked_policies() {
        use super::{FieldPolicy, patient_list_search_fields_sql};
        use std::collections::HashMap;

        let mut policies = HashMap::new();
        policies.insert(
            "name".to_string(),
            FieldPolicy {
                access_level: "full".to_string(),
                condition_type: None,
            },
        );
        policies.insert(
            "email".to_string(),
            FieldPolicy {
                access_level: "masked".to_string(),
                condition_type: None,
            },
        );
        policies.insert(
            "phone".to_string(),
            FieldPolicy {
                access_level: "hidden".to_string(),
                condition_type: None,
            },
        );
        policies.insert(
            "insurance".to_string(),
            FieldPolicy {
                access_level: "hidden".to_string(),
                condition_type: None,
            },
        );
        policies.insert(
            "languages".to_string(),
            FieldPolicy {
                access_level: "full".to_string(),
                condition_type: None,
            },
        );

        let (sql, phone_allowed) = patient_list_search_fields_sql(&policies, false);
        assert!(sql.contains("p.patient_id"));
        assert!(sql.contains("p.first_name"));
        assert!(sql.contains("array_to_string(p.languages, ' ')"));
        assert!(!sql.contains("p.email"));
        assert!(!sql.contains("p.phone_primary"));
        assert!(!sql.contains("p.insurance_provider"));
        assert!(!sql.contains("p.insurance_number"));
        assert!(!phone_allowed);

        let (ceo_sql, ceo_phone) = patient_list_search_fields_sql(&HashMap::new(), true);
        assert!(ceo_sql.contains("p.email"));
        assert!(ceo_sql.contains("p.insurance_number"));
        assert!(ceo_phone);
    }

    #[test]
    fn internal_notes_policy_gates_patient_notes_and_hidden_fields() {
        use super::{
            AuthUser, FieldPolicy, Map, Role, Uuid, insert_internal_notes_field,
            patient_detail_hidden_fields,
        };
        use std::collections::HashMap;

        let pm = AuthUser {
            user_id: Uuid::new_v4(),
            role: Role::PatientManager,
            family_id: Uuid::new_v4(),
            access_token_jti: Uuid::new_v4(),
            access_token_expires_at: chrono::Utc::now() + chrono::Duration::hours(1),
            selected_patient_id: None,
        };
        let mut hidden_policies = HashMap::new();
        hidden_policies.insert(
            "internal_notes".to_string(),
            FieldPolicy {
                access_level: "hidden".to_string(),
                condition_type: None,
            },
        );
        let mut map = Map::new();
        insert_internal_notes_field(&mut map, &pm, &hidden_policies, Some("Secret note".into()));
        assert!(map.get("notes").is_none());
        assert!(patient_detail_hidden_fields(&pm, &hidden_policies).contains(&"notes"));

        let mut masked_policies = HashMap::new();
        masked_policies.insert(
            "internal_notes".to_string(),
            FieldPolicy {
                access_level: "masked".to_string(),
                condition_type: None,
            },
        );
        let mut masked_map = Map::new();
        insert_internal_notes_field(
            &mut masked_map,
            &pm,
            &masked_policies,
            Some("Secret note".into()),
        );
        assert_eq!(masked_map.get("notes"), Some(&json!("S***")));
        assert!(!patient_detail_hidden_fields(&pm, &masked_policies).contains(&"notes"));
    }

    #[test]
    fn allergy_category_validation_and_sorting_prioritizes_critical_categories() {
        use super::{
            allergy_category_sort_rank, is_critical_allergy_category, parse_allergy_category_input,
        };

        assert_eq!(
            parse_allergy_category_input(true, Some("  MEDICATION ")),
            Ok(Some("medication"))
        );
        assert_eq!(
            parse_allergy_category_input(true, Some("contrast_media")),
            Ok(Some("contrast_media"))
        );
        assert_eq!(parse_allergy_category_input(true, Some("   ")), Ok(None));
        assert_eq!(parse_allergy_category_input(true, None), Ok(None));
        assert!(parse_allergy_category_input(true, Some("pollen")).is_err());

        // CAVE warnings always clear allergy_category to None.
        assert_eq!(
            parse_allergy_category_input(false, Some("medication")),
            Ok(None)
        );
        assert_eq!(
            parse_allergy_category_input(false, Some("anything")),
            Ok(None)
        );

        for critical in ["medication", "plaster", "contrast_media", "iodine", "latex"] {
            assert!(is_critical_allergy_category(Some(critical)), "{critical}");
            assert!(
                allergy_category_sort_rank(Some(critical))
                    < allergy_category_sort_rank(Some("other"))
            );
            assert!(allergy_category_sort_rank(Some(critical)) < allergy_category_sort_rank(None));
        }
        assert!(!is_critical_allergy_category(Some("other")));
        assert!(!is_critical_allergy_category(None));
        assert!(allergy_category_sort_rank(Some("other")) < allergy_category_sort_rank(None));
    }
}
