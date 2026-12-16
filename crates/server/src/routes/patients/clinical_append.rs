//! Adds one piece of text to a section of the medical record inside the
//! caller's transaction. Unlike the section saves it never replaces what is
//! there, so it needs no copy of the section from the browser.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ClinicalAppendTarget {
    Complaints,
    CurrentAnamnesis,
    History,
    Vegetative,
    Social,
    Family,
    Diagnosis,
}

impl ClinicalAppendTarget {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "complaints" => Self::Complaints,
            "anamnese_aktuelle" => Self::CurrentAnamnesis,
            "anamnese_vorgeschichte" => Self::History,
            "anamnese_vegetative" => Self::Vegetative,
            "anamnese_sozial" => Self::Social,
            "anamnese_familie" => Self::Family,
            "diagnosis" => Self::Diagnosis,
            _ => return None,
        })
    }

    /// The section name of `patient.clinical_updated`.
    pub(crate) fn section(self) -> &'static str {
        match self {
            Self::Complaints => "symptoms",
            Self::Diagnosis => "diagnoses",
            _ => "narrative",
        }
    }

    fn narrative_column(self) -> Option<&'static str> {
        match self {
            Self::Complaints | Self::Diagnosis => None,
            Self::CurrentAnamnesis => Some("anamnese_aktuelle"),
            Self::History => Some("anamnese_vorgeschichte"),
            Self::Vegetative => Some("anamnese_vegetative"),
            Self::Social => Some("anamnese_sozial"),
            Self::Family => Some("anamnese_familie"),
        }
    }
}

/// Non-empty lines without the list marker a person may have typed.
fn entry_lines(text: &str) -> Vec<String> {
    text.lines()
        .map(|line| line.trim().trim_start_matches(['-', '•', '*']).trim())
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

async fn symptoms_snapshot(
    tx: &mut Transaction<'_, Postgres>,
    patient_id: Uuid,
) -> Result<Value, sqlx::Error> {
    sqlx::query_scalar(
        r#"SELECT COALESCE(
               jsonb_agg((to_jsonb(entry) - 'patient_id') ORDER BY entry.sort_order, entry.created_at, entry.id),
               '[]'::jsonb
           )
           FROM symptome entry
           WHERE entry.patient_id = $1"#,
    )
    .bind(patient_id)
    .fetch_one(&mut **tx)
    .await
}

/// Appends `text`: complaints and diagnoses get one entry per line, an
/// anamnesis section of the active version gets the text below its own (with
/// the date in front when that version is from another day). A diagnosis is
/// recorded as suspected, with `source_note` as its note, and stays hidden from
/// the patient until staff release it in the record.
pub(crate) async fn append_clinical_text(
    tx: &mut Transaction<'_, Postgres>,
    patient_id: Uuid,
    user_id: Uuid,
    target: ClinicalAppendTarget,
    text: &str,
    source_note: &str,
    retention_years: i64,
) -> Result<(), sqlx::Error> {
    // The same row lock as every guarded clinical save.
    sqlx::query("SELECT 1 FROM patients WHERE id = $1 FOR UPDATE")
        .bind(patient_id)
        .execute(&mut **tx)
        .await?;

    if target == ClinicalAppendTarget::Complaints {
        let old_value = symptoms_snapshot(tx, patient_id).await?;
        sqlx::query(
            r#"INSERT INTO symptome (patient_id, case_id, beschreibung, sort_order)
               SELECT $1,
                      (SELECT id FROM cases WHERE patient_id = $1 ORDER BY created_at DESC LIMIT 1),
                      line,
                      (SELECT COALESCE(max(sort_order), -1) FROM symptome WHERE patient_id = $1)
                          + ordinality::int4
               FROM UNNEST($2::text[]) WITH ORDINALITY AS added(line, ordinality)"#,
        )
        .bind(patient_id)
        .bind(entry_lines(text))
        .execute(&mut **tx)
        .await?;
        let new_value = symptoms_snapshot(tx, patient_id).await?;
        sqlx::query(
            "INSERT INTO patient_clinical_versions
                 (patient_id, changed_by, section, old_value, new_value)
             VALUES ($1, $2, 'symptoms', $3, $4)",
        )
        .bind(patient_id)
        .bind(user_id)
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
        .bind(patient_id)
        .bind(retention_years.max(1))
        .execute(&mut **tx)
        .await?;
        return Ok(());
    }

    let section = if target == ClinicalAppendTarget::Diagnosis {
        PatientClinicalSection::Diagnoses
    } else {
        PatientClinicalSection::Narrative
    };
    let old_value = load_patient_section_snapshot(tx, patient_id, section).await?;
    if let Some(column) = target.narrative_column() {
        append_to_narrative(tx, patient_id, column, text.trim()).await?;
    } else {
        sqlx::query(
            r#"INSERT INTO patient_diagnoses (patient_id, kind, label, certainty, treating_none, note, hidden_from_patient, sort_order)
               SELECT $1, 'secondary', line, 'verdacht', true, $3, true,
                      (SELECT COALESCE(max(sort_order), -1) FROM patient_diagnoses WHERE patient_id = $1)
                          + ordinality::int4
               FROM UNNEST($2::text[]) WITH ORDINALITY AS added(line, ordinality)"#,
        )
        .bind(patient_id)
        .bind(entry_lines(text))
        .bind(source_note)
        .execute(&mut **tx)
        .await?;
    }
    let new_value = load_patient_section_snapshot(tx, patient_id, section).await?;
    patient_version_log(
        tx,
        patient_id,
        user_id,
        section,
        None,
        retention_years,
        old_value,
        new_value,
    )
    .await
}

/// `column` comes from [`ClinicalAppendTarget::narrative_column`] only.
async fn append_to_narrative(
    tx: &mut Transaction<'_, Postgres>,
    patient_id: Uuid,
    column: &'static str,
    text: &str,
) -> Result<(), sqlx::Error> {
    let active = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT id, {column} AS current,
                (anamnese_at AT TIME ZONE 'Europe/Berlin')::date
                    = (now() AT TIME ZONE 'Europe/Berlin')::date AS from_today,
                to_char(now() AT TIME ZONE 'Europe/Berlin', 'DD.MM.YYYY') AS today
         FROM patient_clinical_narrative
         WHERE patient_id = $1 AND is_active
         ORDER BY anamnese_at DESC, created_at DESC
         LIMIT 1"
    )))
    .bind(patient_id)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(active) = active else {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "INSERT INTO patient_clinical_narrative (id, patient_id, {column}, anamnese_at, is_active)
             VALUES ($1, $2, $3, now(), true)"
        )))
        .bind(Uuid::new_v4())
        .bind(patient_id)
        .bind(text)
        .execute(&mut **tx)
        .await?;
        return Ok(());
    };
    let added = if active.get::<bool, _>("from_today") {
        text.to_string()
    } else {
        format!("{}: {text}", active.get::<String, _>("today"))
    };
    let current: Option<String> = active.get("current");
    let next = match current.as_deref().map(str::trim_end) {
        Some(current) if !current.is_empty() => format!("{current}\n{added}"),
        _ => added,
    };
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE patient_clinical_narrative SET {column} = $2, updated_at = now() WHERE id = $1"
    )))
    .bind(active.get::<Uuid, _>("id"))
    .bind(next)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
