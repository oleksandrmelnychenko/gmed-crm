use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

use super::lead_payer::{self, Declaration};

pub(crate) const ENTERED_BY_LEAD: &str = "lead";
pub(crate) const ENTERED_BY_STAFF: &str = "staff";
pub(crate) const ENTERED_BY_PAYER: &str = "payer";

pub(crate) const PERSON_PATIENT: &str = "patient";
pub(crate) const PERSON_PAYER: &str = "payer";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct StatementFunds {
    pub sources: Vec<String>,
    pub description: Option<String>,
}

impl StatementFunds {
    fn answered(&self) -> bool {
        !self.sources.is_empty() || present(self.description.as_deref()).is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FundsProof {
    pub document_id: Uuid,
    pub file_name: Option<String>,
    pub uploaded_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PersonFunds {
    pub person: &'static str,
    pub sources: Vec<String>,
    pub description: Option<String>,
    pub entered_by: Option<&'static str>,
    pub proofs: Vec<FundsProof>,
}

impl PersonFunds {
    fn empty(person: &'static str) -> Self {
        Self {
            person,
            sources: Vec::new(),
            description: None,
            entered_by: None,
            proofs: Vec::new(),
        }
    }

    pub(crate) fn stated(&self) -> bool {
        let (source_missing, description_missing) = self.missing_parts();
        !source_missing && !description_missing
    }

    pub(crate) fn missing_parts(&self) -> (bool, bool) {
        let source_missing = self.sources.is_empty();
        let description_missing = self.sources.iter().any(|source| source == "other")
            && present(self.description.as_deref()).is_none();
        (source_missing, description_missing)
    }

    pub(crate) fn source_labels(&self) -> Vec<String> {
        self.sources
            .iter()
            .map(|source| {
                if self.person == PERSON_PATIENT {
                    lead_payer::stated_funds_source_label(source).to_string()
                } else {
                    super::lead_payer_link::funds_source_label(source).to_string()
                }
            })
            .collect()
    }

    pub(crate) fn text(&self) -> Option<String> {
        let labels = self.source_labels().join(", ");
        let words = present(self.description.as_deref());
        match (labels.is_empty(), words) {
            (false, Some(words)) => Some(format!("{labels}: {words}")),
            (false, None) => Some(labels),
            (true, Some(words)) => Some(words.to_string()),
            (true, None) => None,
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "person": self.person,
            "sources": self.sources,
            "description": self.description,
            "entered_by": self.entered_by,
            "stated": self.stated(),
            "text": self.text(),
            "proof_documents": self.proofs.iter().map(|proof| json!({
                "id": proof.document_id,
                "file_name": proof.file_name,
                "uploaded_at": proof.uploaded_at.map(|at| at.to_rfc3339()),
            })).collect::<Vec<_>>(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LeadFunds {
    pub payer_pays: bool,
    pub patient: PersonFunds,
    pub payer: Option<PersonFunds>,
    pub payer_stated_by_patient: Option<PersonFunds>,
    pub staff_note_before_payer: Option<String>,
}

pub(crate) const STAFF_NOTE_BEFORE_PAYER_LABEL: &str =
    "Angabe von GMED (vor Antwort der zahlenden Person)";

impl LeadFunds {
    fn payer_answered(&self) -> bool {
        self.payer
            .as_ref()
            .is_some_and(|payer| payer.entered_by == Some(ENTERED_BY_PAYER))
    }

    pub(crate) fn add_legacy_asset_origin(&mut self, asset_origin: Option<&str>) {
        if !self.payer_pays || self.payer_answered() {
            return;
        }
        let Some(words) = present(asset_origin) else {
            return;
        };
        self.staff_note_before_payer = match self.staff_note_before_payer.take() {
            Some(note) if note.contains(words) => Some(note),
            Some(note) => Some(format!("{note}; {words}")),
            None => Some(words.to_string()),
        };
    }

    pub(crate) fn asset_origin_line(&self) -> Option<String> {
        if self.payer_pays
            && !self.payer_answered()
            && let Some(note) = self.staff_note_before_payer.as_deref()
        {
            return Some(format!("{STAFF_NOTE_BEFORE_PAYER_LABEL}: {note}"));
        }
        self.relevant().text()
    }

    pub(crate) fn relevant(&self) -> &PersonFunds {
        self.payer
            .as_ref()
            .filter(|_| self.payer_pays)
            .unwrap_or(&self.patient)
    }

    pub(crate) fn to_json(&self) -> Value {
        json!({
            "payer_pays": self.payer_pays,
            "relevant": self.relevant().person,
            "patient": self.patient.to_json(),
            "payer": self.payer.as_ref().map(PersonFunds::to_json),
            "payer_stated_by_patient": self.payer_stated_by_patient.as_ref().map(PersonFunds::to_json),
            "staff_note_before_payer": self.staff_note_before_payer,
        })
    }
}

fn present(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

pub(crate) fn lead_funds(
    declaration: Option<&Declaration>,
    statement: Option<&StatementFunds>,
) -> LeadFunds {
    let Some(declaration) = declaration else {
        return LeadFunds {
            payer_pays: false,
            patient: PersonFunds::empty(PERSON_PATIENT),
            payer: None,
            payer_stated_by_patient: None,
            staff_note_before_payer: None,
        };
    };
    let payer_pays = declaration.payer_kind != lead_payer::PAYER_KIND_SELF;
    let mut patient = PersonFunds::empty(PERSON_PATIENT);
    if !payer_pays {
        patient.sources = declaration.self_funds_source.iter().cloned().collect();
        patient.description =
            present(declaration.self_funds_description.as_deref()).map(str::to_string);
        if !patient.sources.is_empty() || patient.description.is_some() {
            patient.entered_by = Some(
                if declaration.self_funds_entered_by.as_deref() == Some(ENTERED_BY_STAFF) {
                    ENTERED_BY_STAFF
                } else {
                    ENTERED_BY_LEAD
                },
            );
        }
    }
    let payer = payer_pays.then(|| {
        let mut payer = PersonFunds::empty(PERSON_PAYER);
        match statement.filter(|statement| statement.answered()) {
            Some(statement) => {
                payer.sources.clone_from(&statement.sources);
                payer.description = present(statement.description.as_deref()).map(str::to_string);
                payer.entered_by = Some(ENTERED_BY_PAYER);
            }
            None => {
                payer.sources = declaration.source_of_funds.iter().cloned().collect();
                payer.description =
                    present(declaration.source_of_funds_description.as_deref()).map(str::to_string);
                if !payer.sources.is_empty() || payer.description.is_some() {
                    payer.entered_by = Some(ENTERED_BY_STAFF);
                }
            }
        }
        payer
    });
    let payer_stated_by_patient = (declaration.is_third_party()
        && (declaration.payer_funds_source_stated.is_some()
            || present(declaration.payer_funds_description_stated.as_deref()).is_some()))
    .then(|| PersonFunds {
        person: PERSON_PATIENT,
        sources: declaration
            .payer_funds_source_stated
            .iter()
            .cloned()
            .collect(),
        description: present(declaration.payer_funds_description_stated.as_deref())
            .map(str::to_string),
        entered_by: Some(ENTERED_BY_LEAD),
        proofs: Vec::new(),
    });
    let staff_note_before_payer = payer
        .as_ref()
        .filter(|payer| payer.entered_by == Some(ENTERED_BY_STAFF))
        .and_then(PersonFunds::text);
    LeadFunds {
        payer_pays,
        patient,
        payer,
        payer_stated_by_patient,
        staff_note_before_payer,
    }
}

pub(crate) async fn load_statement_funds(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<StatementFunds>, sqlx::Error> {
    let row = sqlx::query(
        r#"SELECT funds_sources, funds_description
           FROM lead_payer_statements
           WHERE lead_id = $1 AND submitted_at IS NOT NULL"#,
    )
    .bind(lead_id)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.map(|row| StatementFunds {
        sources: row
            .try_get::<Option<Vec<String>>, _>("funds_sources")
            .ok()
            .flatten()
            .unwrap_or_default(),
        description: row.try_get("funds_description").unwrap_or_default(),
    }))
}

pub(crate) async fn load_lead_funds(
    conn: &mut PgConnection,
    lead_id: Uuid,
) -> Result<Option<LeadFunds>, sqlx::Error> {
    let declaration = lead_payer::load_declaration(&mut *conn, lead_id).await?;
    match declaration {
        Some(declaration) => Ok(Some(
            load_for_declaration(conn, lead_id, &declaration).await?,
        )),
        None => Ok(None),
    }
}

pub(crate) async fn load_patient_funds(
    conn: &mut PgConnection,
    patient_id: Uuid,
) -> Result<Option<LeadFunds>, sqlx::Error> {
    match lead_payer::patient_declaration(&mut *conn, patient_id).await? {
        Some(found) => Ok(Some(
            load_for_declaration(conn, found.lead_id, &found.declaration).await?,
        )),
        None => Ok(None),
    }
}

async fn load_for_declaration(
    conn: &mut PgConnection,
    lead_id: Uuid,
    declaration: &Declaration,
) -> Result<LeadFunds, sqlx::Error> {
    let statement = load_statement_funds(&mut *conn, lead_id).await?;
    let mut funds = lead_funds(Some(declaration), statement.as_ref());
    if funds.payer_pays && !funds.payer_answered() {
        let asset_origin: Option<String> = sqlx::query_scalar(
            r#"SELECT CASE
                   WHEN jsonb_typeof(wizard_state -> 'aml_enhanced_due_diligence') = 'object'
                   THEN wizard_state -> 'aml_enhanced_due_diligence' ->> 'assetOrigin'
               END
               FROM leads WHERE id = $1"#,
        )
        .bind(lead_id)
        .fetch_optional(&mut *conn)
        .await?
        .flatten();
        funds.add_legacy_asset_origin(asset_origin.as_deref());
    }
    let rows = sqlx::query(
        r#"SELECT u.document_id, u.kind, u.created_at,
                  COALESCE(NULLIF(BTRIM(d.original_filename), ''), d.auto_name) AS file_name
           FROM lead_portal_uploads u
           JOIN documents d ON d.id = u.document_id
           WHERE u.lead_id = $1
             AND u.kind IN ('self_funds_proof', 'payer_funds_proof')
             AND u.withdrawn_at IS NULL
             AND d.file_deleted_at IS NULL
           ORDER BY u.created_at, u.document_id"#,
    )
    .bind(lead_id)
    .fetch_all(&mut *conn)
    .await?;
    for row in &rows {
        let kind: String = row.try_get("kind")?;
        let proof = FundsProof {
            document_id: row.try_get("document_id")?,
            file_name: row.try_get("file_name").unwrap_or_default(),
            uploaded_at: row.try_get("created_at").ok(),
        };
        if kind == super::lead_portal_intake::SELF_FUNDS_PROOF_KIND {
            if !funds.payer_pays {
                funds.patient.proofs.push(proof);
            }
        } else if let Some(payer) = funds.payer.as_mut() {
            payer.proofs.push(proof);
        }
    }
    if let Some(document_id) = declaration.source_of_funds_document_id {
        let row = sqlx::query(
            r#"SELECT id, created_at,
                      COALESCE(NULLIF(BTRIM(original_filename), ''), auto_name) AS file_name
               FROM documents
               WHERE id = $1 AND file_deleted_at IS NULL"#,
        )
        .bind(document_id)
        .fetch_optional(&mut *conn)
        .await?;
        if let Some(row) = row {
            let proof = FundsProof {
                document_id,
                file_name: row.try_get("file_name").unwrap_or_default(),
                uploaded_at: row.try_get("created_at").ok(),
            };
            let person = match funds.payer.as_mut() {
                Some(payer) => payer,
                None => &mut funds.patient,
            };
            if !person
                .proofs
                .iter()
                .any(|known| known.document_id == document_id)
            {
                person.proofs.push(proof);
            }
        }
    }
    Ok(funds)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own(source: Option<&str>, words: Option<&str>, by: Option<&str>) -> Declaration {
        Declaration {
            payer_kind: lead_payer::PAYER_KIND_SELF.to_string(),
            self_funds_source: source.map(str::to_string),
            self_funds_description: words.map(str::to_string),
            self_funds_entered_by: by.map(str::to_string),
            ..Declaration::default()
        }
    }

    fn third_party() -> Declaration {
        Declaration {
            payer_kind: lead_payer::PAYER_KIND_THIRD_PARTY.to_string(),
            payer_type: Some(lead_payer::PAYER_TYPE_PERSON.to_string()),
            first_name: Some("Viktor".into()),
            last_name: Some("Zahler".into()),
            ..Declaration::default()
        }
    }

    #[test]
    fn the_patient_who_pays_has_one_record_whoever_entered_it() {
        let lead = lead_funds(
            Some(&own(Some("income"), Some(" Gehalt als Lehrerin "), None)),
            None,
        );
        assert!(!lead.payer_pays);
        assert_eq!(lead.payer, None);
        assert_eq!(lead.relevant().person, PERSON_PATIENT);
        assert_eq!(lead.patient.entered_by, Some(ENTERED_BY_LEAD));
        assert!(lead.patient.stated());
        assert_eq!(
            lead.patient.text().as_deref(),
            Some("Einkommen: Gehalt als Lehrerin")
        );

        let staff = lead_funds(
            Some(&own(Some("savings"), None, Some(ENTERED_BY_STAFF))),
            None,
        );
        assert_eq!(staff.patient.entered_by, Some(ENTERED_BY_STAFF));
        assert_eq!(staff.patient.text().as_deref(), Some("Ersparnisse"));

        let other = lead_funds(Some(&own(Some("other"), Some("  "), None)), None);
        assert!(!other.patient.stated());
        assert_eq!(other.patient.text().as_deref(), Some("Sonstiges"));

        let legacy = Declaration {
            source_of_funds: Some("employment".into()),
            ..own(None, None, None)
        };
        let legacy = lead_funds(Some(&legacy), None);
        assert!(!legacy.patient.stated());
        assert_eq!(legacy.patient.entered_by, None);
        assert_eq!(legacy.patient.text(), None);
    }

    #[test]
    fn the_payers_funds_are_the_payers_statement_never_the_patients_words() {
        let declaration = Declaration {
            payer_funds_source_stated: Some("inheritance_gift".into()),
            payer_funds_description_stated: Some("Erbe der Großmutter".into()),
            ..third_party()
        };
        let unanswered = lead_funds(Some(&declaration), None);
        assert!(unanswered.payer_pays);
        let payer = unanswered.relevant();
        assert_eq!(payer.person, PERSON_PAYER);
        assert!(!payer.stated(), "the patient's words are no answer");
        assert_eq!(payer.entered_by, None);
        let context = unanswered.payer_stated_by_patient.as_ref().unwrap();
        assert_eq!(
            context.text().as_deref(),
            Some("Erbschaft: Erbe der Großmutter")
        );

        let statement = StatementFunds {
            sources: vec!["employment".into(), "savings".into()],
            description: Some("Gehalt und Sparbuch".into()),
        };
        let answered = lead_funds(Some(&declaration), Some(&statement));
        let payer = answered.relevant();
        assert!(payer.stated());
        assert_eq!(payer.entered_by, Some(ENTERED_BY_PAYER));
        assert_eq!(
            payer.text().as_deref(),
            Some("Gehalt / nichtselbständige Arbeit, Ersparnisse: Gehalt und Sparbuch")
        );
        assert!(!answered.patient.stated(), "the patient does not pay");
    }

    #[test]
    fn staff_stand_in_for_the_payer_only_until_the_payer_answers() {
        let declaration = Declaration {
            source_of_funds: Some("savings".into()),
            ..third_party()
        };
        let staff = lead_funds(Some(&declaration), None);
        assert_eq!(staff.relevant().entered_by, Some(ENTERED_BY_STAFF));
        assert!(staff.relevant().stated());
        let empty = lead_funds(Some(&declaration), Some(&StatementFunds::default()));
        assert_eq!(empty.relevant().entered_by, Some(ENTERED_BY_STAFF));
        let payer = lead_funds(
            Some(&declaration),
            Some(&StatementFunds {
                sources: vec!["business_revenue".into()],
                description: None,
            }),
        );
        assert_eq!(payer.relevant().entered_by, Some(ENTERED_BY_PAYER));
        assert_eq!(payer.relevant().sources, ["business_revenue"]);
        let parent = Declaration {
            payer_kind: lead_payer::PAYER_KIND_REPRESENTATIVE.to_string(),
            ..Declaration::default()
        };
        let parent = lead_funds(Some(&parent), None);
        assert!(parent.payer_pays);
        assert_eq!(parent.relevant().person, PERSON_PAYER);
        assert_eq!(parent.payer_stated_by_patient, None);
    }

    #[test]
    fn staffs_legacy_words_stand_marked_on_the_pdf_until_the_payer_answers() {
        let mut legacy = lead_funds(Some(&third_party()), None);
        legacy.add_legacy_asset_origin(Some("  Verkauf einer Wohnung in Kyjiw "));
        assert_eq!(
            legacy.staff_note_before_payer.as_deref(),
            Some("Verkauf einer Wohnung in Kyjiw")
        );
        assert!(!legacy.relevant().stated(), "not copied into the payer");
        assert_eq!(legacy.relevant().sources, Vec::<String>::new());
        assert_eq!(legacy.relevant().description, None);
        assert_eq!(
            legacy.asset_origin_line().as_deref(),
            Some(
                "Angabe von GMED (vor Antwort der zahlenden Person): Verkauf einer Wohnung in Kyjiw"
            )
        );
        assert_eq!(
            legacy.to_json()["staff_note_before_payer"],
            "Verkauf einer Wohnung in Kyjiw"
        );

        let declaration = Declaration {
            source_of_funds: Some("savings".into()),
            ..third_party()
        };
        let mut both = lead_funds(Some(&declaration), None);
        let staff_text = both.relevant().text().unwrap();
        assert_eq!(
            both.staff_note_before_payer.as_deref(),
            Some(staff_text.as_str())
        );
        both.add_legacy_asset_origin(Some("Sparbuch"));
        assert_eq!(
            both.asset_origin_line(),
            Some(format!(
                "{STAFF_NOTE_BEFORE_PAYER_LABEL}: {staff_text}; Sparbuch"
            ))
        );

        let statement = StatementFunds {
            sources: vec!["employment".into()],
            description: Some("Gehalt".into()),
        };
        let mut answered = lead_funds(Some(&declaration), Some(&statement));
        answered.add_legacy_asset_origin(Some("Sparbuch"));
        assert_eq!(answered.staff_note_before_payer, None);
        assert_eq!(
            answered.asset_origin_line().as_deref(),
            Some("Gehalt / nichtselbständige Arbeit: Gehalt")
        );

        let mut own_funds = lead_funds(Some(&own(Some("income"), Some("Lohn"), None)), None);
        own_funds.add_legacy_asset_origin(Some("alt"));
        assert_eq!(own_funds.staff_note_before_payer, None);
        assert_eq!(
            own_funds.asset_origin_line().as_deref(),
            Some("Einkommen: Lohn")
        );

        let mut empty = lead_funds(Some(&third_party()), None);
        empty.add_legacy_asset_origin(Some("   "));
        assert_eq!(empty.asset_origin_line(), None);
    }

    #[test]
    fn without_a_declaration_nobody_stated_anything() {
        let none = lead_funds(None, None);
        assert!(!none.relevant().stated());
        assert_eq!(none.to_json()["relevant"], "patient");
        assert_eq!(none.to_json()["payer"], Value::Null);
    }
}
