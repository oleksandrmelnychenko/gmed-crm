use chrono::{Datelike, NaiveDate};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

pub const PARTY_PATIENT: &str = "patient";
pub const PARTY_PATIENT_REPRESENTED: &str = "patient_represented";
pub const PARTY_LEGAL_REPRESENTATIVES: &str = "legal_representatives";

pub fn is_valid_party_kind(value: &str) -> bool {
    matches!(
        value,
        PARTY_PATIENT | PARTY_PATIENT_REPRESENTED | PARTY_LEGAL_REPRESENTATIVES
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartyKind {
    Patient,
    PatientRepresented,
    LegalRepresentatives,
}

impl PartyKind {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            PARTY_PATIENT => Some(Self::Patient),
            PARTY_PATIENT_REPRESENTED => Some(Self::PatientRepresented),
            PARTY_LEGAL_REPRESENTATIVES => Some(Self::LegalRepresentatives),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Patient => PARTY_PATIENT,
            Self::PatientRepresented => PARTY_PATIENT_REPRESENTED,
            Self::LegalRepresentatives => PARTY_LEGAL_REPRESENTATIVES,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CourtGuardian {
    Vormund,
    Betreuer,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Representative {
    pub relation_id: Uuid,
    pub related_patient_id: Option<Uuid>,
    pub source_contact_id: Option<Uuid>,
    pub relation_type: String,
    pub name: String,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub birth_date: Option<NaiveDate>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub address_supplement: Option<String>,
    pub street: Option<String>,
    pub zip: Option<String>,
    pub city: Option<String>,
    pub country: Option<String>,
    pub is_default_payer: bool,
}

impl Representative {
    pub fn address_line(&self) -> Option<String> {
        let locality = [self.zip.as_deref(), self.city.as_deref()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        let parts = [
            self.address_supplement.clone(),
            self.street.clone(),
            (!locality.is_empty()).then_some(locality),
            self.country.clone(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
        (!parts.is_empty()).then(|| parts.join(", "))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContractingParty {
    pub kind: PartyKind,
    pub explicit: bool,
    pub patient_id: Uuid,
    pub patient_name: String,
    pub patient_is_minor: bool,
    pub representatives: Vec<Representative>,
}

fn clean(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

pub fn is_minor_on(birth_date: Option<NaiveDate>, on: NaiveDate) -> bool {
    let Some(birth_date) = birth_date else {
        return false;
    };
    let mut age = on.year() - birth_date.year();
    if (on.month(), on.day()) < (birth_date.month(), birth_date.day()) {
        age -= 1;
    }
    age < 18
}

pub fn join_names(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [single] => single.clone(),
        [init @ .., last] => format!("{} und {last}", init.join(", ")),
    }
}

impl ContractingParty {
    pub fn representative_names(&self) -> String {
        join_names(
            &self
                .representatives
                .iter()
                .map(|representative| representative.name.clone())
                .collect::<Vec<_>>(),
        )
    }

    pub fn court_guardian(&self) -> Option<CourtGuardian> {
        (self.kind != PartyKind::Patient
            && !self.representatives.is_empty()
            && self
                .representatives
                .iter()
                .all(|representative| representative.relation_type == "guardian"))
        .then_some(if self.patient_is_minor {
            CourtGuardian::Vormund
        } else {
            CourtGuardian::Betreuer
        })
    }

    pub fn debtor_name(&self) -> String {
        match self.kind {
            PartyKind::LegalRepresentatives if !self.representatives.is_empty() => {
                self.representative_names()
            }
            _ => self.patient_name.clone(),
        }
    }

    pub fn is_recipient(&self, recipient: &Value) -> bool {
        let kind = recipient.get("kind").and_then(Value::as_str).unwrap_or("");
        match self.kind {
            PartyKind::Patient | PartyKind::PatientRepresented => kind == "patient",
            PartyKind::LegalRepresentatives => {
                let name = recipient_name(recipient);
                self.representative_record_of(recipient)
                    .is_some_and(|representative| {
                        name.as_deref()
                            .is_none_or(|name| names_same_person(name, &representative.name))
                    })
            }
        }
    }

    fn representative_record_of(&self, recipient: &Value) -> Option<&Representative> {
        let uuid = |key: &str| {
            recipient
                .get(key)
                .and_then(Value::as_str)
                .and_then(|value| Uuid::parse_str(value).ok())
        };
        let relation = uuid("payer_patient_relation_id");
        let person = uuid("person_patient_id").or_else(|| uuid("payer_patient_id"));
        self.representatives.iter().find(|representative| {
            relation == Some(representative.relation_id)
                || (person.is_some() && person == representative.related_patient_id)
        })
    }

    pub fn recipient_renames_representative(&self, recipient: &Value) -> bool {
        self.kind == PartyKind::LegalRepresentatives
            && self.representative_record_of(recipient).is_some()
            && !self.is_recipient(recipient)
    }

    pub fn billing_representative(&self) -> Option<&Representative> {
        self.representatives
            .iter()
            .find(|representative| representative.is_default_payer)
            .or_else(|| self.representatives.first())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "kind": self.kind.as_str(),
            "explicit": self.explicit,
            "patient_id": self.patient_id,
            "patient_name": self.patient_name,
            "patient_is_minor": self.patient_is_minor,
            "debtor_name": self.debtor_name(),
            "representatives": self.representatives.iter().map(|representative| json!({
                "relation_id": representative.relation_id,
                "related_patient_id": representative.related_patient_id,
                "relation_type": representative.relation_type,
                "name": representative.name,
                "email": representative.email,
                "address": representative.address_line(),
                "is_default_payer": representative.is_default_payer,
            })).collect::<Vec<_>>(),
        })
    }
}

struct StoredChoice {
    kind: Option<PartyKind>,
    relation_ids: Vec<Uuid>,
    order_created_on: Option<NaiveDate>,
    inherited_contract_on: Option<NaiveDate>,
}

async fn stored_choice(
    conn: &mut PgConnection,
    order_id: Option<Uuid>,
    contract_id: Option<Uuid>,
) -> Result<StoredChoice, sqlx::Error> {
    let mut contract_id = contract_id;
    let mut order_created_on = None;
    if let Some(order_id) = order_id
        && let Some(row) = sqlx::query(
            "SELECT contracting_party, contracting_relation_ids, contract_id,
                    (created_at AT TIME ZONE 'Europe/Berlin')::date AS created_on
             FROM orders WHERE id = $1",
        )
        .bind(order_id)
        .fetch_optional(&mut *conn)
        .await?
    {
        let kind = row
            .try_get::<Option<String>, _>("contracting_party")
            .unwrap_or_default()
            .and_then(|value| PartyKind::parse(&value));
        order_created_on = row
            .try_get::<Option<NaiveDate>, _>("created_on")
            .unwrap_or_default();
        if kind.is_some() {
            return Ok(StoredChoice {
                kind,
                relation_ids: row
                    .try_get::<Vec<Uuid>, _>("contracting_relation_ids")
                    .unwrap_or_default(),
                order_created_on,
                inherited_contract_on: None,
            });
        }
        contract_id = contract_id.or(row
            .try_get::<Option<Uuid>, _>("contract_id")
            .unwrap_or_default());
    }
    if let Some(contract_id) = contract_id
        && let Some(row) = sqlx::query(
            "SELECT contracting_party, contracting_relation_ids,
                    (COALESCE(signed_at, created_at) AT TIME ZONE 'Europe/Berlin')::date
                        AS concluded_on
             FROM framework_contracts WHERE id = $1",
        )
        .bind(contract_id)
        .fetch_optional(&mut *conn)
        .await?
    {
        return Ok(StoredChoice {
            order_created_on,
            inherited_contract_on: order_created_on.and(
                row.try_get::<Option<NaiveDate>, _>("concluded_on")
                    .unwrap_or_default(),
            ),
            kind: row
                .try_get::<Option<String>, _>("contracting_party")
                .unwrap_or_default()
                .and_then(|value| PartyKind::parse(&value)),
            relation_ids: row
                .try_get::<Vec<Uuid>, _>("contracting_relation_ids")
                .unwrap_or_default(),
        });
    }
    Ok(StoredChoice {
        kind: None,
        relation_ids: Vec::new(),
        order_created_on,
        inherited_contract_on: None,
    })
}

pub fn inherited_minor_choice_lapsed(
    kind: Option<PartyKind>,
    birth_date: Option<NaiveDate>,
    contract_on: Option<NaiveDate>,
    order_created_on: Option<NaiveDate>,
) -> bool {
    let (Some(contract_on), Some(order_created_on)) = (contract_on, order_created_on) else {
        return false;
    };
    matches!(
        kind,
        Some(PartyKind::LegalRepresentatives | PartyKind::PatientRepresented)
    ) && is_minor_on(birth_date, contract_on)
        && !is_minor_on(birth_date, order_created_on)
}

pub async fn selected_kind(
    conn: &mut PgConnection,
    order_id: Option<Uuid>,
    contract_id: Option<Uuid>,
) -> Result<Option<PartyKind>, sqlx::Error> {
    Ok(stored_choice(conn, order_id, contract_id).await?.kind)
}

pub async fn load_representatives(
    conn: &mut PgConnection,
    patient_id: Uuid,
    relation_ids: &[Uuid],
    on: NaiveDate,
) -> Result<Vec<Representative>, sqlx::Error> {
    let mut adult = false;
    if relation_ids.is_empty() {
        let stored: Vec<Uuid> =
            sqlx::query("SELECT contracting_relation_ids, birth_date FROM patients WHERE id = $1")
                .bind(patient_id)
                .fetch_optional(&mut *conn)
                .await?
                .inspect(|row| {
                    let birth_date = row
                        .try_get::<Option<NaiveDate>, _>("birth_date")
                        .unwrap_or_default();
                    adult = birth_date.is_some() && !is_minor_on(birth_date, on);
                })
                .filter(|row| {
                    let birth_date = row
                        .try_get::<Option<NaiveDate>, _>("birth_date")
                        .unwrap_or_default();
                    birth_date.is_none() || is_minor_on(birth_date, on)
                })
                .map(|row| {
                    row.try_get::<Vec<Uuid>, _>("contracting_relation_ids")
                        .unwrap_or_default()
                })
                .unwrap_or_default();
        if !stored.is_empty() {
            let named = load_relations(&mut *conn, patient_id, &stored, false).await?;
            if !named.is_empty() {
                return Ok(named);
            }
        }
    }
    load_relations(conn, patient_id, relation_ids, adult).await
}

pub async fn adult_betreuer(
    conn: &mut PgConnection,
    patient_id: Uuid,
    on: NaiveDate,
) -> Result<Vec<Representative>, sqlx::Error> {
    let Some(row) = sqlx::query("SELECT birth_date, custody FROM patients WHERE id = $1")
        .bind(patient_id)
        .fetch_optional(&mut *conn)
        .await?
    else {
        return Ok(Vec::new());
    };
    let birth_date = row
        .try_get::<Option<NaiveDate>, _>("birth_date")
        .unwrap_or_default();
    let custody = row
        .try_get::<Option<String>, _>("custody")
        .unwrap_or_default();
    if is_minor_on(birth_date, on) || custody.as_deref() == Some("guardian") {
        return Ok(Vec::new());
    }
    load_relations(conn, patient_id, &[], true).await
}

async fn load_relations(
    conn: &mut PgConnection,
    patient_id: Uuid,
    relation_ids: &[Uuid],
    guardians_only: bool,
) -> Result<Vec<Representative>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT relation.id, relation.related_patient_id, relation.source_contact_id,
                  relation.relation_type, relation.is_default_payer,
                  COALESCE(gmed_person_display_name(NULL, person.first_name, person.last_name),
                           NULLIF(btrim(relation.related_name), '')) AS name,
                  person.first_name, person.last_name,
                  -- A relation without a patient record keeps the date the
                  -- lead conversion wrote (owner decision 2026-10-19).
                  COALESCE(person.birth_date, relation.birth_date) AS birth_date,
                  COALESCE(NULLIF(btrim(relation.email), ''), NULLIF(btrim(person.email), '')) AS email,
                  COALESCE(NULLIF(btrim(relation.phone), ''), NULLIF(btrim(person.phone_primary), '')) AS phone,
                  CASE WHEN has_own THEN relation.address_supplement ELSE person.address_supplement END AS address_supplement,
                  CASE WHEN has_own THEN relation.address_street ELSE person.address_street END AS street,
                  CASE WHEN has_own THEN relation.address_zip ELSE person.address_zip END AS zip,
                  CASE WHEN has_own THEN relation.address_city ELSE person.address_city END AS city,
                  CASE WHEN has_own THEN relation.address_country ELSE person.address_country END AS country
           FROM patient_relations relation
           LEFT JOIN patients person ON person.id = relation.related_patient_id
           CROSS JOIN LATERAL (
               SELECT COALESCE(NULLIF(btrim(relation.address_supplement), ''),
                               NULLIF(btrim(relation.address_street), ''),
                               NULLIF(btrim(relation.address_zip), ''),
                               NULLIF(btrim(relation.address_city), ''),
                               NULLIF(btrim(relation.address_country), '')) IS NOT NULL AS has_own
           ) own
           WHERE relation.patient_id = $1
             AND (
                 (cardinality($2::uuid[]) = 0 AND relation.relation_type IN ('parent', 'mother', 'father', 'guardian')
                  AND (NOT $3 OR relation.relation_type = 'guardian'))
                 OR relation.id = ANY($2::uuid[])
             )
           ORDER BY CASE WHEN cardinality($2::uuid[]) > 0
                         THEN array_position($2::uuid[], relation.id) END,
                    relation.is_default_payer DESC, relation.created_at, relation.id"#,
    )
    .bind(patient_id)
    .bind(relation_ids)
    .bind(guardians_only)
    .fetch_all(conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| Representative {
            relation_id: row.try_get("id").unwrap_or_default(),
            related_patient_id: row.try_get("related_patient_id").unwrap_or_default(),
            source_contact_id: row.try_get("source_contact_id").unwrap_or_default(),
            relation_type: row.try_get("relation_type").unwrap_or_default(),
            name: clean(row.try_get("name").unwrap_or_default()).unwrap_or_default(),
            first_name: clean(row.try_get("first_name").unwrap_or_default()),
            last_name: clean(row.try_get("last_name").unwrap_or_default()),
            birth_date: row.try_get("birth_date").unwrap_or_default(),
            email: clean(row.try_get("email").unwrap_or_default()),
            phone: clean(row.try_get("phone").unwrap_or_default()),
            address_supplement: clean(row.try_get("address_supplement").unwrap_or_default()),
            street: clean(row.try_get("street").unwrap_or_default()),
            zip: clean(row.try_get("zip").unwrap_or_default()),
            city: clean(row.try_get("city").unwrap_or_default()),
            country: clean(row.try_get("country").unwrap_or_default()),
            is_default_payer: row.try_get("is_default_payer").unwrap_or(false),
        })
        .collect())
}

pub async fn resolve(
    conn: &mut PgConnection,
    patient_id: Uuid,
    order_id: Option<Uuid>,
    contract_id: Option<Uuid>,
    on: NaiveDate,
) -> Result<ContractingParty, sqlx::Error> {
    let patient = sqlx::query(
        "SELECT gmed_person_display_name(title, first_name, last_name) AS name, birth_date FROM patients WHERE id = $1",
    )
    .bind(patient_id)
    .fetch_optional(&mut *conn)
    .await?;
    let patient_name = patient
        .as_ref()
        .and_then(|row| row.try_get::<Option<String>, _>("name").ok().flatten())
        .unwrap_or_default();
    let birth_date = patient.as_ref().and_then(|row| {
        row.try_get::<Option<NaiveDate>, _>("birth_date")
            .ok()
            .flatten()
    });
    let patient_is_minor = is_minor_on(birth_date, on);
    let mut choice = stored_choice(conn, order_id, contract_id).await?;
    if inherited_minor_choice_lapsed(
        choice.kind,
        birth_date,
        choice.inherited_contract_on,
        choice.order_created_on,
    ) {
        choice.kind = None;
        choice.relation_ids.clear();
    }
    let explicit = choice.kind.is_some();
    let kind = choice.kind.unwrap_or(if patient_is_minor {
        PartyKind::LegalRepresentatives
    } else {
        PartyKind::Patient
    });
    let representatives = match kind {
        PartyKind::Patient => Vec::new(),
        _ => load_representatives(conn, patient_id, &choice.relation_ids, on).await?,
    };
    Ok(ContractingParty {
        kind,
        explicit,
        patient_id,
        patient_name,
        patient_is_minor,
        representatives,
    })
}

fn recipient_name(recipient: &Value) -> Option<String> {
    recipient
        .get("name")
        .and_then(Value::as_str)
        .map(comparable_name)
        .filter(|name| !name.is_empty())
}

fn names_same_person(recipient: &str, representative: &str) -> bool {
    let representative = comparable_name(representative);
    representative.is_empty()
        || recipient == representative
        || recipient.ends_with(&format!(" {representative}"))
}

fn comparable_name(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(value: &str) -> NaiveDate {
        NaiveDate::parse_from_str(value, "%Y-%m-%d").unwrap()
    }

    fn representative(name: &str, default_payer: bool) -> Representative {
        Representative {
            relation_id: Uuid::new_v4(),
            related_patient_id: Some(Uuid::new_v4()),
            relation_type: "parent".into(),
            name: name.into(),
            is_default_payer: default_payer,
            ..Representative::default()
        }
    }

    fn party(kind: PartyKind, representatives: Vec<Representative>) -> ContractingParty {
        ContractingParty {
            kind,
            explicit: false,
            patient_id: Uuid::new_v4(),
            patient_name: "Mia Muster".into(),
            patient_is_minor: true,
            representatives,
        }
    }

    #[test]
    fn a_framework_contract_of_the_minor_does_not_name_the_parents_on_an_adults_new_order() {
        let birth = Some(day("2008-10-20"));
        let parents = Some(PartyKind::LegalRepresentatives);
        let contract_on = Some(day("2026-05-01"));
        assert!(inherited_minor_choice_lapsed(
            parents,
            birth,
            contract_on,
            Some(day("2026-10-20"))
        ));
        assert!(inherited_minor_choice_lapsed(
            Some(PartyKind::PatientRepresented),
            birth,
            contract_on,
            Some(day("2027-01-10"))
        ));
        assert!(!inherited_minor_choice_lapsed(
            parents,
            birth,
            contract_on,
            Some(day("2026-10-19"))
        ));
        assert!(!inherited_minor_choice_lapsed(
            Some(PartyKind::PatientRepresented),
            birth,
            Some(day("2026-11-01")),
            Some(day("2026-12-01"))
        ));
        assert!(!inherited_minor_choice_lapsed(
            Some(PartyKind::Patient),
            birth,
            contract_on,
            Some(day("2026-12-01"))
        ));
        assert!(!inherited_minor_choice_lapsed(
            parents,
            birth,
            None,
            Some(day("2026-12-01"))
        ));
        assert!(!inherited_minor_choice_lapsed(
            parents,
            birth,
            contract_on,
            None
        ));
    }

    #[test]
    fn minority_ends_on_the_eighteenth_birthday() {
        assert!(is_minor_on(Some(day("2008-10-02")), day("2026-10-01")));
        assert!(!is_minor_on(Some(day("2008-10-01")), day("2026-10-01")));
        assert!(!is_minor_on(None, day("2026-10-01")));
    }

    #[test]
    fn parents_as_party_are_the_debtors_jointly() {
        let party = party(
            PartyKind::LegalRepresentatives,
            vec![
                representative("Erika Muster", false),
                representative("Max Muster", false),
            ],
        );
        assert_eq!(party.debtor_name(), "Erika Muster und Max Muster");
        assert_eq!(party.billing_representative().unwrap().name, "Erika Muster");
        let represented = ContractingParty {
            kind: PartyKind::PatientRepresented,
            ..party.clone()
        };
        assert_eq!(represented.debtor_name(), "Mia Muster");
        assert_eq!(
            join_names(&["A".into(), "B".into(), "C".into()]),
            "A, B und C"
        );
    }

    #[test]
    fn a_court_appointed_guardian_represents_the_ward_and_parents_stay_the_party() {
        let guardian = Representative {
            relation_type: "guardian".into(),
            ..representative("Greta Vormund", false)
        };
        let ward = party(PartyKind::LegalRepresentatives, vec![guardian.clone()]);
        assert_eq!(ward.court_guardian(), Some(CourtGuardian::Vormund));
        let adult = ContractingParty {
            kind: PartyKind::PatientRepresented,
            patient_is_minor: false,
            ..ward.clone()
        };
        assert_eq!(adult.court_guardian(), Some(CourtGuardian::Betreuer));
        let parents = party(
            PartyKind::LegalRepresentatives,
            vec![representative("Erika Muster", false)],
        );
        assert_eq!(parents.court_guardian(), None);
        let mixed = party(
            PartyKind::LegalRepresentatives,
            vec![guardian, representative("Erika Muster", false)],
        );
        assert_eq!(mixed.court_guardian(), None);
        let alone = ContractingParty {
            kind: PartyKind::Patient,
            ..ward
        };
        assert_eq!(alone.court_guardian(), None);
    }

    #[test]
    fn the_default_payer_representative_receives_the_invoices() {
        let party = party(
            PartyKind::LegalRepresentatives,
            vec![
                representative("Erika Muster", false),
                representative("Max Muster", true),
            ],
        );
        assert_eq!(party.billing_representative().unwrap().name, "Max Muster");
    }

    #[test]
    fn recipient_matches_the_party_by_relation_or_person() {
        let father = representative("Max Muster", false);
        let party = party(PartyKind::LegalRepresentatives, vec![father.clone()]);
        assert!(party.is_recipient(&json!({
            "kind": "relation",
            "payer_patient_relation_id": father.relation_id,
        })));
        assert!(party.is_recipient(&json!({
            "kind": "payer_patient",
            "payer_patient_id": father.related_patient_id,
        })));
        assert!(!party.is_recipient(&json!({ "kind": "patient" })));
        assert!(!party.is_recipient(&json!({ "kind": "contact", "name": "Oma" })));
        assert!(
            !party.recipient_renames_representative(&json!({ "kind": "contact", "name": "Oma" }))
        );

        let renamed = json!({
            "kind": "relation",
            "name": "Anna  Korneeva",
            "payer_patient_relation_id": father.relation_id,
        });
        assert!(!party.is_recipient(&renamed));
        assert!(party.recipient_renames_representative(&renamed));
        let same = json!({
            "kind": "relation",
            "name": " max  MUSTER ",
            "payer_patient_relation_id": father.relation_id,
        });
        assert!(party.is_recipient(&same));
        assert!(!party.recipient_renames_representative(&same));

        let adult = ContractingParty {
            kind: PartyKind::Patient,
            representatives: Vec::new(),
            ..party
        };
        assert!(adult.is_recipient(&json!({ "kind": "patient" })));
        assert!(!adult.is_recipient(&json!({ "kind": "contact" })));
    }
}
