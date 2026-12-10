//! Vaccinations («Impfungen») of the patient's clinical record (staff side).
//!
//! One row per dose in `patient_vaccinations`; the per-disease status
//! overview is computed from those rows and the disease's dose scheme on
//! read ([`dose_scheme`], [`computed_status`]) unless
//! staff set the status of a disease by hand
//! (`patient_vaccination_status_overrides`). Access follows the other clinical
//! sections: reading needs the clinical record (never interpreters) and the
//! patient; writing needs `PatientsMedicalEdit` and edit access to the
//! patient. Every write logs a `vaccinations` version and an audit row inside
//! its own transaction.

use axum::{
    Json, Router,
    extract::{Extension, Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use sqlx::postgres::PgRow;
use std::collections::BTreeMap;
use uuid::Uuid;

use crate::audit;
use crate::auth::middleware::AuthUser;
use crate::routes::documents::is_iso_country_code;
use crate::routes::patients::{
    PatientClinicalSection, has_patient_access, has_patient_edit_access,
    load_patient_clinical_retention_years, load_patient_section_snapshot, patient_version_log,
    require_clinical_record_access,
};
use crate::state::AppState;
use gmed_domain::access::capabilities::Capability;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/patients/{patient_id}/vaccinations",
            get(list_vaccinations).post(create_vaccination),
        )
        .route(
            "/patients/{patient_id}/vaccinations/status",
            post(set_vaccination_status),
        )
        .route(
            "/patients/{patient_id}/vaccinations/{vaccination_id}/update",
            post(update_vaccination),
        )
        .route(
            "/patients/{patient_id}/vaccinations/{vaccination_id}/delete",
            post(delete_vaccination),
        )
}

/// Target diseases of the selection list («Impfung gegen»), plus `other`
/// with a free name.
pub(crate) const DISEASES: &[&str] = &[
    "tetanus",
    "diphtheria",
    "pertussis",
    "polio",
    "hib",
    "hepatitis_a",
    "hepatitis_b",
    "measles",
    "mumps",
    "rubella",
    "varicella",
    "herpes_zoster",
    "hpv",
    "influenza",
    "influenza_h5",
    "covid19",
    "pneumococcus",
    "meningococcus_acwy",
    "meningococcus_b",
    "tbe",
    "rabies",
    "typhoid",
    "yellow_fever",
    "cholera",
    "chikungunya",
    "japanese_encephalitis",
    "rotavirus",
    "rsv",
    "mpox",
    "dengue",
    "tuberculosis",
    "other",
];

/// Diseases the overview always lists, as «unbekannt» while nothing is recorded.
pub(crate) const CORE_DISEASES: &[&str] = &[
    "tetanus",
    "diphtheria",
    "polio",
    "measles",
    "hepatitis_b",
    "covid19",
];

const DOSE_TYPES: &[&str] = &["primary_1", "primary_2", "primary_3", "booster"];
const SOURCES: &[&str] = &[
    "vaccination_card",
    "medical_certificate",
    "patient_statement",
];
const STATUSES: &[&str] = &["vaccinated", "incomplete", "not_vaccinated", "unknown"];

fn err(status: StatusCode, message: &str) -> Response {
    (
        status,
        Json(json!({ "error": status.canonical_reason().unwrap_or("error"), "message": message })),
    )
        .into_response()
}

fn internal() -> Response {
    err(StatusCode::INTERNAL_SERVER_ERROR, "Failed")
}

fn unprocessable(message: &str) -> Response {
    err(StatusCode::UNPROCESSABLE_ENTITY, message)
}

/// One dose as the computation sees it.
#[derive(Debug, Clone)]
pub(crate) struct DoseFact {
    pub dose_type: String,
    pub vaccinated_on: NaiveDate,
    pub next_booster_due: Option<NaiveDate>,
}

/// Dose scheme of one disease: the doses of the basic immunisation
/// («Grundimmunisierung»), the years after which a booster
/// («Auffrischung») is due, or a yearly («saisonal») vaccination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DoseScheme {
    pub primary_doses: u8,
    pub booster_years: Option<u32>,
    pub seasonal: bool,
}

const fn primary(doses: u8, booster_years: Option<u32>) -> DoseScheme {
    DoseScheme {
        primary_doses: doses,
        booster_years,
        seasonal: false,
    }
}

const SEASONAL: DoseScheme = DoseScheme {
    primary_doses: 1,
    booster_years: None,
    seasonal: true,
};

fn years_between(from: NaiveDate, to: NaiveDate) -> Option<u32> {
    to.years_since(from)
}

/// The scheme of a disease after the STIKO calendar (standard vaccinations)
/// and, for travel and indication vaccines, the usual product schemes
/// (GMED defaults, 2026-12-10). `birth_date` and the first recorded dose
/// pick the age-dependent variants: pneumococci and MenB in infancy, HPV
/// started from 15, COVID-19 and influenza yearly from 60, TBE boosters
/// every 3 instead of 5 years from 60.
pub(crate) fn dose_scheme(
    disease: &str,
    birth_date: Option<NaiveDate>,
    first_dose: Option<NaiveDate>,
    today: NaiveDate,
) -> DoseScheme {
    let age_now = birth_date.and_then(|born| years_between(born, today));
    let age_at_start = birth_date
        .zip(first_dose)
        .and_then(|(born, first)| years_between(born, first));
    match disease {
        "tetanus" | "diphtheria" => primary(3, Some(10)),
        // Adults get pertussis once more with a Td booster (Tdap), not every
        // ten years.
        "pertussis" | "polio" | "hib" | "hepatitis_b" => primary(3, None),
        "pneumococcus" => match age_at_start {
            Some(age) if age < 2 => primary(3, None),
            _ => primary(1, None),
        },
        "meningococcus_b" => match age_at_start {
            Some(age) if age < 2 => primary(3, None),
            _ => primary(2, None),
        },
        "hpv" => match age_at_start {
            Some(age) if age >= 15 => primary(3, None),
            _ => primary(2, None),
        },
        "measles"
        | "mumps"
        | "rubella"
        | "varicella"
        | "herpes_zoster"
        | "hepatitis_a"
        | "rotavirus"
        | "japanese_encephalitis"
        | "mpox"
        | "dengue"
        | "influenza_h5" => primary(2, None),
        "influenza" => SEASONAL,
        "covid19" => match age_now {
            Some(age) if age >= 60 => SEASONAL,
            _ => primary(3, None),
        },
        "tbe" => match age_now {
            Some(age) if age >= 60 => primary(3, Some(3)),
            _ => primary(3, Some(5)),
        },
        "rabies" => primary(3, None),
        "cholera" => primary(2, Some(2)),
        "typhoid" => primary(1, Some(3)),
        _ => primary(1, None),
    }
}

/// The basic-immunisation doses a disease counts: the highest primary dose
/// or the number of primary doses, whichever is more; a booster means the
/// basic immunisation was complete. Capped at the scheme's dose count.
pub(crate) fn primary_done(doses: &[DoseFact], scheme: DoseScheme) -> u8 {
    if doses.iter().any(|dose| dose.dose_type == "booster") {
        return scheme.primary_doses;
    }
    let highest = doses
        .iter()
        .filter_map(|dose| match dose.dose_type.as_str() {
            "primary_1" => Some(1u8),
            "primary_2" => Some(2),
            "primary_3" => Some(3),
            _ => None,
        })
        .max()
        .unwrap_or(0);
    let count = u8::try_from(doses.len()).unwrap_or(u8::MAX);
    highest.max(count).min(scheme.primary_doses)
}

/// When the next dose is due: the date staff entered on the latest dose, or,
/// once the basic immunisation is complete, its date plus the scheme's
/// booster interval (a year for seasonal vaccines). `None` without a dose,
/// while the series is incomplete, or without an interval.
pub(crate) fn booster_due(doses: &[DoseFact], scheme: DoseScheme) -> Option<NaiveDate> {
    let latest = doses.iter().max_by_key(|dose| dose.vaccinated_on)?;
    if latest.next_booster_due.is_some() {
        return latest.next_booster_due;
    }
    let years = if scheme.seasonal {
        1
    } else if primary_done(doses, scheme) < scheme.primary_doses {
        return None;
    } else {
        scheme.booster_years?
    };
    latest
        .vaccinated_on
        .checked_add_months(chrono::Months::new(years * 12))
}

/// Status of one disease from its doses and scheme: no dose → `unknown`;
/// fewer basic-immunisation doses than the scheme asks → `incomplete`;
/// complete but the next dose overdue (entered or from the interval) →
/// `incomplete`; otherwise `vaccinated`. «nicht geimpft» is never derived:
/// staff set it as the disease's status.
pub(crate) fn computed_status(
    doses: &[DoseFact],
    scheme: DoseScheme,
    today: NaiveDate,
) -> &'static str {
    if doses.is_empty() {
        return "unknown";
    }
    if !scheme.seasonal && primary_done(doses, scheme) < scheme.primary_doses {
        return "incomplete";
    }
    match booster_due(doses, scheme) {
        Some(due) if due < today => "incomplete",
        _ => "vaccinated",
    }
}

fn opt_text(value: Option<String>, max: usize, field: &str) -> Result<Option<String>, Response> {
    let Some(value) = value else {
        return Ok(None);
    };
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > max {
        return Err(unprocessable(&format!(
            "{field} must not exceed {max} characters"
        )));
    }
    Ok(Some(trimmed.to_string()))
}

fn opt_date(value: Option<String>, field: &str) -> Result<Option<NaiveDate>, Response> {
    let Some(value) = value else {
        return Ok(None);
    };
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
        .map(Some)
        .map_err(|_| unprocessable(&format!("{field} must be a date (YYYY-MM-DD)")))
}

fn one_of(
    value: Option<String>,
    allowed: &[&str],
    field: &str,
) -> Result<Option<String>, Response> {
    let Some(value) = value else {
        return Ok(None);
    };
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if allowed.contains(&trimmed) {
        Ok(Some(trimmed.to_string()))
    } else {
        Err(unprocessable(&format!("Invalid {field}")))
    }
}

#[derive(Deserialize)]
struct VaccinationInput {
    disease: Option<String>,
    disease_other: Option<String>,
    vaccine_name: Option<String>,
    vaccinated_on: Option<String>,
    dose_type: Option<String>,
    lot_number: Option<String>,
    administered_by: Option<String>,
    administered_country: Option<String>,
    source: Option<String>,
    proof_document_id: Option<Uuid>,
    next_booster_due: Option<String>,
    note: Option<String>,
}

#[derive(Debug, Clone)]
struct Vaccination {
    disease: String,
    disease_other: Option<String>,
    vaccine_name: Option<String>,
    vaccinated_on: NaiveDate,
    dose_type: String,
    lot_number: Option<String>,
    administered_by: Option<String>,
    administered_country: Option<String>,
    source: Option<String>,
    proof_document_id: Option<Uuid>,
    next_booster_due: Option<NaiveDate>,
    note: Option<String>,
}

fn normalize(input: VaccinationInput, today: NaiveDate) -> Result<Vaccination, Response> {
    let Some(disease) = one_of(input.disease, DISEASES, "disease")? else {
        return Err(unprocessable("disease is required"));
    };
    let disease_other = opt_text(input.disease_other, 120, "disease_other")?;
    let disease_other = if disease == "other" {
        match disease_other {
            Some(name) => Some(name),
            None => return Err(unprocessable("disease_other is required for other")),
        }
    } else {
        None
    };
    let Some(vaccinated_on) = opt_date(input.vaccinated_on, "vaccinated_on")? else {
        return Err(unprocessable("vaccinated_on is required"));
    };
    if vaccinated_on > today {
        return Err(unprocessable("vaccinated_on must not be in the future"));
    }
    let Some(dose_type) = one_of(input.dose_type, DOSE_TYPES, "dose_type")? else {
        return Err(unprocessable("dose_type is required"));
    };
    let administered_country =
        match opt_text(input.administered_country, 2, "administered_country")? {
            Some(code) => {
                let code = code.to_ascii_uppercase();
                if !is_iso_country_code(&code) {
                    return Err(unprocessable("Invalid administered_country"));
                }
                Some(code)
            }
            None => None,
        };
    let next_booster_due = opt_date(input.next_booster_due, "next_booster_due")?;
    if next_booster_due.is_some_and(|due| due < vaccinated_on) {
        return Err(unprocessable(
            "next_booster_due must not be before vaccinated_on",
        ));
    }
    Ok(Vaccination {
        disease,
        disease_other,
        vaccine_name: opt_text(input.vaccine_name, 200, "vaccine_name")?,
        vaccinated_on,
        dose_type,
        lot_number: opt_text(input.lot_number, 60, "lot_number")?,
        administered_by: opt_text(input.administered_by, 200, "administered_by")?,
        administered_country,
        source: one_of(input.source, SOURCES, "source")?,
        proof_document_id: input.proof_document_id,
        next_booster_due,
        note: opt_text(input.note, 2000, "note")?,
    })
}

async fn require_read(state: &AppState, auth: &AuthUser, patient_id: Uuid) -> Result<(), Response> {
    require_clinical_record_access(auth)?;
    if !has_patient_access(state, auth, patient_id).await? {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }
    Ok(())
}

async fn require_write(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
) -> Result<(), Response> {
    auth.require_capability(Capability::PatientsMedicalEdit)?;
    if !has_patient_edit_access(state, auth, patient_id).await? {
        return Err(err(StatusCode::FORBIDDEN, "Insufficient permissions"));
    }
    Ok(())
}

fn vaccination_json(row: &PgRow) -> Value {
    let date = |column: &str| {
        row.get::<Option<NaiveDate>, _>(column)
            .map(|value| value.format("%Y-%m-%d").to_string())
    };
    json!({
        "id": row.get::<Uuid, _>("id"),
        "disease": row.get::<String, _>("disease"),
        "disease_other": row.get::<Option<String>, _>("disease_other"),
        "vaccine_name": row.get::<Option<String>, _>("vaccine_name"),
        "vaccinated_on": date("vaccinated_on"),
        "dose_type": row.get::<String, _>("dose_type"),
        "lot_number": row.get::<Option<String>, _>("lot_number"),
        "administered_by": row.get::<Option<String>, _>("administered_by"),
        "administered_country": row.get::<Option<String>, _>("administered_country"),
        "source": row.get::<Option<String>, _>("source"),
        "proof_document_id": row.get::<Option<Uuid>, _>("proof_document_id"),
        "proof_document_name": row.get::<Option<String>, _>("proof_document_name"),
        "next_booster_due": date("next_booster_due"),
        "note": row.get::<Option<String>, _>("note"),
        "created_at": row.get::<chrono::DateTime<chrono::Utc>, _>("created_at").to_rfc3339(),
        "created_by_name": row.get::<Option<String>, _>("created_by_name"),
        "updated_at": row.get::<chrono::DateTime<chrono::Utc>, _>("updated_at").to_rfc3339(),
        "updated_by_name": row.get::<Option<String>, _>("updated_by_name"),
    })
}

/// Overview key of a disease: the code, plus the lower-cased name for `other`.
fn disease_key(disease: &str, disease_other: Option<&str>) -> (String, String) {
    let other = if disease == "other" {
        disease_other.unwrap_or("").trim().to_lowercase()
    } else {
        String::new()
    };
    (disease.to_string(), other)
}

struct OverviewGroup {
    label_other: Option<String>,
    doses: Vec<DoseFact>,
}

/// The per-disease overview and the date of the section's last change.
/// `recorded_only` leaves out the diseases without any dose or status (the
/// portal lists only what is on record).
pub(crate) async fn load_overview(
    db: &sqlx::PgPool,
    patient_id: Uuid,
    recorded_only: bool,
) -> Result<(Vec<Value>, Option<chrono::DateTime<chrono::Utc>>), sqlx::Error> {
    let doses = sqlx::query(
        r#"SELECT disease, disease_other, dose_type, vaccinated_on, next_booster_due
           FROM patient_vaccinations
           WHERE patient_id = $1 AND deleted_at IS NULL
           ORDER BY vaccinated_on, created_at, id"#,
    )
    .bind(patient_id)
    .fetch_all(db)
    .await?;
    let overrides = sqlx::query(
        r#"SELECT disease, disease_other, status
           FROM patient_vaccination_status_overrides
           WHERE patient_id = $1"#,
    )
    .bind(patient_id)
    .fetch_all(db)
    .await?;
    let birth_date =
        sqlx::query_scalar::<_, Option<NaiveDate>>("SELECT birth_date FROM patients WHERE id = $1")
            .bind(patient_id)
            .fetch_optional(db)
            .await?
            .flatten();
    // The last change of the section, deletions and status resets included.
    let last_updated = sqlx::query_scalar::<_, Option<chrono::DateTime<chrono::Utc>>>(
        r#"SELECT max(created_at) FROM patient_clinical_versions
           WHERE patient_id = $1 AND section = 'vaccinations'"#,
    )
    .bind(patient_id)
    .fetch_one(db)
    .await?;

    let today = crate::app_time::today();
    let mut groups: BTreeMap<(String, String), OverviewGroup> = BTreeMap::new();
    if !recorded_only {
        for disease in CORE_DISEASES {
            groups.insert(
                ((*disease).to_string(), String::new()),
                OverviewGroup {
                    label_other: None,
                    doses: Vec::new(),
                },
            );
        }
    }
    for row in &doses {
        let disease = row.get::<String, _>("disease");
        let disease_other = row.get::<Option<String>, _>("disease_other");
        let group = groups
            .entry(disease_key(&disease, disease_other.as_deref()))
            .or_insert_with(|| OverviewGroup {
                label_other: disease_other.clone(),
                doses: Vec::new(),
            });
        if group.label_other.is_none() {
            group.label_other = disease_other.clone();
        }
        group.doses.push(DoseFact {
            dose_type: row.get("dose_type"),
            vaccinated_on: row.get("vaccinated_on"),
            next_booster_due: row.get("next_booster_due"),
        });
    }
    let mut manual: BTreeMap<(String, String), String> = BTreeMap::new();
    for row in &overrides {
        let disease = row.get::<String, _>("disease");
        let disease_other = row.get::<String, _>("disease_other");
        let key = (disease, disease_other.clone());
        groups.entry(key.clone()).or_insert_with(|| OverviewGroup {
            label_other: (!disease_other.is_empty()).then_some(disease_other),
            doses: Vec::new(),
        });
        manual.insert(key, row.get("status"));
    }

    let order = |disease: &str| {
        DISEASES
            .iter()
            .position(|item| *item == disease)
            .unwrap_or(usize::MAX)
    };
    let mut overview = groups.into_iter().collect::<Vec<_>>();
    overview.sort_by(|((a, a_other), _), ((b, b_other), _)| {
        order(a).cmp(&order(b)).then_with(|| a_other.cmp(b_other))
    });
    let day = |date: NaiveDate| date.format("%Y-%m-%d").to_string();
    let overview = overview
        .into_iter()
        .map(|((disease, other_key), group)| {
            let first = group.doses.iter().map(|dose| dose.vaccinated_on).min();
            let scheme = dose_scheme(&disease, birth_date, first, today);
            let computed = computed_status(&group.doses, scheme, today);
            let manual_status = manual.get(&(disease.clone(), other_key)).cloned();
            let latest = group.doses.iter().map(|dose| dose.vaccinated_on).max();
            json!({
                "disease": disease,
                "disease_other": group.label_other,
                "status": manual_status.clone().unwrap_or_else(|| computed.to_string()),
                "computed_status": computed,
                "manual_status": manual_status,
                "dose_count": group.doses.len(),
                "primary_done": primary_done(&group.doses, scheme),
                "required_doses": scheme.primary_doses,
                "seasonal": scheme.seasonal,
                "last_vaccinated_on": latest.map(day),
                "next_booster_due": booster_due(&group.doses, scheme).map(day),
            })
        })
        .collect::<Vec<_>>();
    Ok((overview, last_updated))
}

async fn load_payload(state: &AppState, patient_id: Uuid) -> Result<Value, sqlx::Error> {
    let rows = sqlx::query(
        r#"
    SELECT v.id, v.disease, v.disease_other, v.vaccine_name, v.vaccinated_on, v.dose_type,
           v.lot_number, v.administered_by, v.administered_country, v.source,
           v.proof_document_id, v.next_booster_due, v.note,
           v.created_at, v.updated_at, v.created_by, v.updated_by,
           cu.name AS created_by_name, uu.name AS updated_by_name,
           COALESCE(NULLIF(btrim(d.auto_name), ''), d.original_filename) AS proof_document_name
    FROM patient_vaccinations v
    LEFT JOIN users cu ON cu.id = v.created_by
    LEFT JOIN users uu ON uu.id = v.updated_by
    LEFT JOIN documents d ON d.id = v.proof_document_id AND d.file_deleted_at IS NULL
    WHERE v.patient_id = $1 AND v.deleted_at IS NULL
    ORDER BY v.vaccinated_on DESC, v.created_at DESC, v.id"#,
    )
    .bind(patient_id)
    .fetch_all(&state.db)
    .await?;
    let (overview, last_updated) = load_overview(&state.db, patient_id, false).await?;
    let items = rows.iter().map(vaccination_json).collect::<Vec<_>>();
    Ok(json!({
        "items": items,
        "overview": overview,
        "updated_at": last_updated.map(|value| value.to_rfc3339()),
    }))
}

async fn list_vaccinations(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
) -> Response {
    if let Err(response) = require_read(&state, &auth, patient_id).await {
        return response;
    }
    match load_payload(&state, patient_id).await {
        Ok(payload) => Json(payload).into_response(),
        Err(error) => {
            tracing::error!(%error, %patient_id, "load patient vaccinations");
            internal()
        }
    }
}

/// The proof must be a stored document of this patient.
async fn proof_belongs_to_patient(
    tx: &mut Tx,
    patient_id: Uuid,
    document_id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS(
               SELECT 1 FROM documents
               WHERE id = $1 AND patient_id = $2 AND file_deleted_at IS NULL
           )"#,
    )
    .bind(document_id)
    .bind(patient_id)
    .fetch_one(&mut **tx)
    .await
}

/// Audit facts of an entry: codes, dates and flags, never the free texts.
fn audit_facts(vaccination: &Vaccination) -> Value {
    json!({
        "disease": vaccination.disease,
        "dose_type": vaccination.dose_type,
        "vaccinated_on": vaccination.vaccinated_on.format("%Y-%m-%d").to_string(),
        "source": vaccination.source,
        "administered_country": vaccination.administered_country,
        "has_proof_document": vaccination.proof_document_id.is_some(),
        "has_next_booster_due": vaccination.next_booster_due.is_some(),
    })
}

type Tx = sqlx::Transaction<'static, sqlx::Postgres>;

/// Opens the write transaction and snapshots the section before the change.
async fn begin_versioned(state: &AppState, patient_id: Uuid) -> Result<(Tx, Value), Response> {
    let mut tx = state.db.begin().await.map_err(|error| {
        tracing::error!(%error, %patient_id, "begin vaccination transaction");
        internal()
    })?;
    let old_value =
        load_patient_section_snapshot(&mut tx, patient_id, PatientClinicalSection::Vaccinations)
            .await
            .map_err(|error| {
                tracing::error!(%error, %patient_id, "snapshot vaccinations");
                internal()
            })?;
    Ok((tx, old_value))
}

/// Snapshots the section after the change, writes the version row and the
/// audit row in the same transaction, commits and tells open cards.
async fn finish_versioned(
    state: &AppState,
    auth: &AuthUser,
    patient_id: Uuid,
    mut tx: Tx,
    old_value: Value,
    event: audit::AuditEvent,
) -> Result<(), Response> {
    let retention_years = load_patient_clinical_retention_years(state, 30).await;
    let new_value =
        load_patient_section_snapshot(&mut tx, patient_id, PatientClinicalSection::Vaccinations)
            .await
            .map_err(|error| {
                tracing::error!(%error, %patient_id, "resnapshot vaccinations");
                internal()
            })?;
    patient_version_log(
        &mut tx,
        patient_id,
        auth.user_id,
        PatientClinicalSection::Vaccinations,
        None,
        retention_years,
        old_value,
        new_value,
    )
    .await
    .map_err(|error| {
        tracing::error!(%error, %patient_id, "log vaccinations version");
        internal()
    })?;
    audit::write_in_transaction(&mut tx, &event)
        .await
        .map_err(|error| {
            tracing::error!(%error, %patient_id, "audit vaccinations");
            internal()
        })?;
    tx.commit().await.map_err(|error| {
        tracing::error!(%error, %patient_id, "commit vaccinations");
        internal()
    })?;
    crate::realtime::publish_patient_event(
        state,
        Some(auth.user_id),
        "patient.clinical_updated",
        patient_id,
        json!({ "section": "vaccinations" }),
    )
    .await;
    Ok(())
}

async fn check_proof(tx: &mut Tx, patient_id: Uuid, proof: Option<Uuid>) -> Result<(), Response> {
    let Some(document_id) = proof else {
        return Ok(());
    };
    let owned = proof_belongs_to_patient(tx, patient_id, document_id)
        .await
        .map_err(|error| {
            tracing::error!(%error, %patient_id, "validate vaccination proof");
            internal()
        })?;
    if owned {
        Ok(())
    } else {
        Err(unprocessable(
            "Proof document does not belong to this patient",
        ))
    }
}

async fn create_vaccination(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    Json(body): Json<VaccinationInput>,
) -> Response {
    let run = async {
        require_write(&state, &auth, patient_id).await?;
        let vaccination = normalize(body, crate::app_time::today())?;
        let (mut tx, old_value) = begin_versioned(&state, patient_id).await?;
        check_proof(&mut tx, patient_id, vaccination.proof_document_id).await?;
        let id = sqlx::query_scalar::<_, Uuid>(
            r#"INSERT INTO patient_vaccinations (
                   patient_id, disease, disease_other, vaccine_name, vaccinated_on, dose_type,
                   lot_number, administered_by, administered_country, source,
                   proof_document_id, next_booster_due, note, created_by, updated_by
               ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $14)
               RETURNING id"#,
        )
        .bind(patient_id)
        .bind(&vaccination.disease)
        .bind(&vaccination.disease_other)
        .bind(&vaccination.vaccine_name)
        .bind(vaccination.vaccinated_on)
        .bind(&vaccination.dose_type)
        .bind(&vaccination.lot_number)
        .bind(&vaccination.administered_by)
        .bind(&vaccination.administered_country)
        .bind(&vaccination.source)
        .bind(vaccination.proof_document_id)
        .bind(vaccination.next_booster_due)
        .bind(&vaccination.note)
        .bind(auth.user_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|error| {
            tracing::error!(%error, %patient_id, "insert vaccination");
            internal()
        })?;
        let mut event = audit::domain_event(
            "create_patient_vaccination",
            Some(auth.user_id),
            "patient_vaccination",
            Some(id),
            json!({ "patient_id": patient_id }),
        );
        event.new_value = Some(audit_facts(&vaccination));
        finish_versioned(&state, &auth, patient_id, tx, old_value, event).await?;
        Ok::<_, Response>(Json(json!({ "ok": true, "id": id })).into_response())
    };
    run.await.unwrap_or_else(|response| response)
}

/// Locks a live entry of this patient and returns its audit facts.
async fn lock_entry(
    tx: &mut Tx,
    patient_id: Uuid,
    vaccination_id: Uuid,
) -> Result<Value, Response> {
    let row = sqlx::query(
        r#"SELECT disease, dose_type, vaccinated_on, source, administered_country,
                  proof_document_id, next_booster_due
           FROM patient_vaccinations
           WHERE id = $1 AND patient_id = $2 AND deleted_at IS NULL
           FOR UPDATE"#,
    )
    .bind(vaccination_id)
    .bind(patient_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| {
        tracing::error!(%error, %patient_id, %vaccination_id, "lock vaccination");
        internal()
    })?;
    let Some(row) = row else {
        return Err(err(StatusCode::NOT_FOUND, "Vaccination not found"));
    };
    Ok(json!({
        "disease": row.get::<String, _>("disease"),
        "dose_type": row.get::<String, _>("dose_type"),
        "vaccinated_on": row.get::<NaiveDate, _>("vaccinated_on").format("%Y-%m-%d").to_string(),
        "source": row.get::<Option<String>, _>("source"),
        "administered_country": row.get::<Option<String>, _>("administered_country"),
        "has_proof_document": row.get::<Option<Uuid>, _>("proof_document_id").is_some(),
        "has_next_booster_due": row.get::<Option<NaiveDate>, _>("next_booster_due").is_some(),
    }))
}

async fn update_vaccination(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_id, vaccination_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<VaccinationInput>,
) -> Response {
    let run = async {
        require_write(&state, &auth, patient_id).await?;
        let vaccination = normalize(body, crate::app_time::today())?;
        let (mut tx, old_value) = begin_versioned(&state, patient_id).await?;
        let old_facts = lock_entry(&mut tx, patient_id, vaccination_id).await?;
        check_proof(&mut tx, patient_id, vaccination.proof_document_id).await?;
        sqlx::query(
            r#"UPDATE patient_vaccinations
               SET disease = $3, disease_other = $4, vaccine_name = $5, vaccinated_on = $6,
                   dose_type = $7, lot_number = $8, administered_by = $9,
                   administered_country = $10, source = $11, proof_document_id = $12,
                   next_booster_due = $13, note = $14, updated_by = $15, updated_at = now()
               WHERE id = $1 AND patient_id = $2"#,
        )
        .bind(vaccination_id)
        .bind(patient_id)
        .bind(&vaccination.disease)
        .bind(&vaccination.disease_other)
        .bind(&vaccination.vaccine_name)
        .bind(vaccination.vaccinated_on)
        .bind(&vaccination.dose_type)
        .bind(&vaccination.lot_number)
        .bind(&vaccination.administered_by)
        .bind(&vaccination.administered_country)
        .bind(&vaccination.source)
        .bind(vaccination.proof_document_id)
        .bind(vaccination.next_booster_due)
        .bind(&vaccination.note)
        .bind(auth.user_id)
        .execute(&mut *tx)
        .await
        .map_err(|error| {
            tracing::error!(%error, %patient_id, %vaccination_id, "update vaccination");
            internal()
        })?;
        let mut event = audit::domain_event(
            "update_patient_vaccination",
            Some(auth.user_id),
            "patient_vaccination",
            Some(vaccination_id),
            json!({ "patient_id": patient_id }),
        );
        event.old_value = Some(old_facts);
        event.new_value = Some(audit_facts(&vaccination));
        finish_versioned(&state, &auth, patient_id, tx, old_value, event).await?;
        Ok::<_, Response>(Json(json!({ "ok": true, "id": vaccination_id })).into_response())
    };
    run.await.unwrap_or_else(|response| response)
}

#[derive(Deserialize, Default)]
struct DeleteInput {
    #[serde(default)]
    deletion_note: Option<String>,
}

async fn delete_vaccination(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path((patient_id, vaccination_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<DeleteInput>,
) -> Response {
    let run = async {
        require_write(&state, &auth, patient_id).await?;
        let deletion_note = opt_text(body.deletion_note, 500, "deletion_note")?;
        let (mut tx, old_value) = begin_versioned(&state, patient_id).await?;
        let old_facts = lock_entry(&mut tx, patient_id, vaccination_id).await?;
        sqlx::query(
            r#"UPDATE patient_vaccinations
               SET deleted_at = now(), deleted_by = $3, deletion_note = $4, updated_at = now()
               WHERE id = $1 AND patient_id = $2"#,
        )
        .bind(vaccination_id)
        .bind(patient_id)
        .bind(auth.user_id)
        .bind(&deletion_note)
        .execute(&mut *tx)
        .await
        .map_err(|error| {
            tracing::error!(%error, %patient_id, %vaccination_id, "delete vaccination");
            internal()
        })?;
        let mut event = audit::domain_event(
            "delete_patient_vaccination",
            Some(auth.user_id),
            "patient_vaccination",
            Some(vaccination_id),
            json!({ "patient_id": patient_id, "has_deletion_note": deletion_note.is_some() }),
        );
        event.old_value = Some(old_facts);
        finish_versioned(&state, &auth, patient_id, tx, old_value, event).await?;
        Ok::<_, Response>(Json(json!({ "ok": true, "id": vaccination_id })).into_response())
    };
    run.await.unwrap_or_else(|response| response)
}

#[derive(Deserialize)]
struct StatusInput {
    disease: Option<String>,
    disease_other: Option<String>,
    /// `null` returns the disease to the computed status.
    status: Option<String>,
}

async fn set_vaccination_status(
    State(state): State<AppState>,
    Extension(auth): Extension<AuthUser>,
    Path(patient_id): Path<Uuid>,
    Json(body): Json<StatusInput>,
) -> Response {
    let run = async {
        require_write(&state, &auth, patient_id).await?;
        let Some(disease) = one_of(body.disease, DISEASES, "disease")? else {
            return Err(unprocessable("disease is required"));
        };
        let disease_other = opt_text(body.disease_other, 120, "disease_other")?;
        if disease == "other" && disease_other.is_none() {
            return Err(unprocessable("disease_other is required for other"));
        }
        let (_, other_key) = disease_key(&disease, disease_other.as_deref());
        let status = one_of(body.status, STATUSES, "status")?;
        let (mut tx, old_value) = begin_versioned(&state, patient_id).await?;
        let previous = sqlx::query_scalar::<_, String>(
            r#"SELECT status FROM patient_vaccination_status_overrides
               WHERE patient_id = $1 AND disease = $2 AND disease_other = $3
               FOR UPDATE"#,
        )
        .bind(patient_id)
        .bind(&disease)
        .bind(&other_key)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| {
            tracing::error!(%error, %patient_id, "lock vaccination status");
            internal()
        })?;
        let saved = match status.as_deref() {
            Some(status) => {
                sqlx::query(
                    r#"INSERT INTO patient_vaccination_status_overrides
                           (patient_id, disease, disease_other, status, updated_by, updated_at)
                       VALUES ($1, $2, $3, $4, $5, now())
                       ON CONFLICT (patient_id, disease, disease_other)
                       DO UPDATE SET status = EXCLUDED.status, updated_by = EXCLUDED.updated_by,
                                     updated_at = now()"#,
                )
                .bind(patient_id)
                .bind(&disease)
                .bind(&other_key)
                .bind(status)
                .bind(auth.user_id)
                .execute(&mut *tx)
                .await
            }
            None => {
                sqlx::query(
                    r#"DELETE FROM patient_vaccination_status_overrides
                       WHERE patient_id = $1 AND disease = $2 AND disease_other = $3"#,
                )
                .bind(patient_id)
                .bind(&disease)
                .bind(&other_key)
                .execute(&mut *tx)
                .await
            }
        };
        saved.map_err(|error| {
            tracing::error!(%error, %patient_id, "save vaccination status");
            internal()
        })?;
        let mut event = audit::domain_event(
            "set_patient_vaccination_status",
            Some(auth.user_id),
            "patient",
            Some(patient_id),
            json!({ "disease": disease }),
        );
        event.old_value = Some(json!({ "manual_status": previous }));
        event.new_value = Some(json!({ "manual_status": status }));
        finish_versioned(&state, &auth, patient_id, tx, old_value, event).await?;
        Ok::<_, Response>(Json(json!({ "ok": true })).into_response())
    };
    run.await.unwrap_or_else(|response| response)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dose(kind: &str, on: &str, due: Option<&str>) -> DoseFact {
        DoseFact {
            dose_type: kind.to_string(),
            vaccinated_on: NaiveDate::parse_from_str(on, "%Y-%m-%d").unwrap(),
            next_booster_due: due
                .map(|value| NaiveDate::parse_from_str(value, "%Y-%m-%d").unwrap()),
        }
    }

    fn day(value: &str) -> NaiveDate {
        NaiveDate::parse_from_str(value, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn status_follows_the_disease_scheme() {
        let today = day("2026-12-10");
        let adult = Some(day("1985-03-04"));
        let senior = Some(day("1950-06-01"));
        let td = dose_scheme("tetanus", adult, None, today);
        assert_eq!(td, primary(3, Some(10)));
        assert_eq!(computed_status(&[], td, today), "unknown");
        assert_eq!(
            computed_status(&[dose("primary_1", "2026-01-01", None)], td, today),
            "incomplete"
        );
        assert_eq!(
            booster_due(&[dose("primary_1", "2026-01-01", None)], td),
            None,
            "an open series has no booster date from the interval"
        );
        assert_eq!(
            booster_due(&[dose("primary_1", "2026-01-01", Some("2026-02-01"))], td),
            Some(day("2026-02-01"))
        );
        assert_eq!(
            computed_status(
                &[dose("booster", "2015-05-01", None)],
                dose_scheme("pertussis", adult, None, today),
                today
            ),
            "vaccinated",
            "one adult Tdap dose is enough for pertussis"
        );
        let basic = [
            dose("primary_1", "2025-01-01", None),
            dose("primary_2", "2025-02-01", None),
            dose("primary_3", "2025-08-01", None),
        ];
        assert_eq!(computed_status(&basic, td, today), "vaccinated");
        assert_eq!(booster_due(&basic, td), Some(day("2035-08-01")));
        assert_eq!(
            computed_status(&[dose("booster", "2010-05-01", None)], td, today),
            "incomplete",
            "ten years after the last Td dose the booster is overdue"
        );
        assert_eq!(
            computed_status(
                &[dose("booster", "2010-05-01", Some("2027-01-01"))],
                td,
                today
            ),
            "vaccinated",
            "a due date staff entered wins over the interval"
        );

        let mmr = dose_scheme("measles", adult, None, today);
        assert_eq!(
            computed_status(&[dose("primary_1", "1990-01-01", None)], mmr, today),
            "incomplete"
        );
        assert_eq!(
            computed_status(
                &[
                    dose("primary_1", "1990-01-01", None),
                    dose("primary_2", "1992-01-01", None)
                ],
                mmr,
                today
            ),
            "vaccinated",
            "two MMR doses protect for life"
        );

        let flu = dose_scheme("influenza", adult, None, today);
        assert!(flu.seasonal);
        assert_eq!(
            computed_status(&[dose("primary_1", "2026-10-15", None)], flu, today),
            "vaccinated"
        );
        assert_eq!(
            computed_status(&[dose("booster", "2025-10-15", None)], flu, today),
            "incomplete",
            "last season's flu shot is not enough"
        );

        assert_eq!(dose_scheme("covid19", adult, None, today), primary(3, None));
        assert!(dose_scheme("covid19", senior, None, today).seasonal);
        assert_eq!(dose_scheme("tbe", adult, None, today), primary(3, Some(5)));
        assert_eq!(dose_scheme("tbe", senior, None, today), primary(3, Some(3)));
        assert_eq!(
            dose_scheme(
                "hpv",
                Some(day("2000-01-01")),
                Some(day("2012-01-01")),
                today
            ),
            primary(2, None)
        );
        assert_eq!(
            dose_scheme(
                "hpv",
                Some(day("2000-01-01")),
                Some(day("2016-01-01")),
                today
            ),
            primary(3, None),
            "HPV started from 15 takes three doses"
        );
        assert_eq!(
            dose_scheme(
                "pneumococcus",
                Some(day("2026-01-01")),
                Some(day("2026-03-01")),
                today
            ),
            primary(3, None)
        );
        assert_eq!(
            dose_scheme("pneumococcus", senior, None, today),
            primary(1, None)
        );
        assert_eq!(dose_scheme("other", adult, None, today), primary(1, None));

        assert_eq!(
            primary_done(&[dose("primary_3", "2020-01-01", None)], td),
            3,
            "a card that names only the third dose counts the series"
        );
        assert_eq!(primary_done(&[dose("booster", "2020-01-01", None)], mmr), 2);
    }

    #[test]
    fn normalize_validates_the_entry() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        let input = |disease: &str, other: Option<&str>, on: &str| VaccinationInput {
            disease: Some(disease.to_string()),
            disease_other: other.map(str::to_string),
            vaccine_name: Some("  Boostrix  ".to_string()),
            vaccinated_on: Some(on.to_string()),
            dose_type: Some("booster".to_string()),
            lot_number: None,
            administered_by: None,
            administered_country: Some("de".to_string()),
            source: Some("vaccination_card".to_string()),
            proof_document_id: None,
            next_booster_due: Some("".to_string()),
            note: None,
        };
        let ok = normalize(input("tetanus", Some("ignored"), "2026-12-10"), today).unwrap();
        assert_eq!(ok.vaccine_name.as_deref(), Some("Boostrix"));
        assert_eq!(ok.administered_country.as_deref(), Some("DE"));
        assert_eq!(ok.disease_other, None);
        assert!(normalize(input("tetanus", None, "2026-12-11"), today).is_err());
        assert!(normalize(input("other", None, "2026-01-01"), today).is_err());
        assert!(normalize(input("other", Some("Q-Fieber"), "2026-01-01"), today).is_ok());
        assert!(normalize(input("plague", None, "2026-01-01"), today).is_err());
    }
}
