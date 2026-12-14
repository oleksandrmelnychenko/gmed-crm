use super::super::*;

fn relation_row(id: Uuid, name: &str, relation_type: &str, extra: Value) -> Value {
    let mut row = json!({
        "id": id.to_string().to_uppercase(),
        "related_name": name,
        "relation_type": relation_type,
        "address_country": null,
        "is_default_payer": false,
        "is_organisation": null,
        "names_payer": false,
        "linked": null,
    });
    for (key, value) in extra.as_object().cloned().unwrap_or_default() {
        row[key.as_str()] = value;
    }
    row
}

#[test]
fn relations_that_pay_or_receive_the_invoices_are_subjects_of_the_patient() {
    let patient_id = Uuid::new_v4();
    let today = NaiveDate::from_ymd_opt(2026, 10, 11).unwrap();
    let adult = NaiveDate::from_ymd_opt(1980, 1, 1);
    let default_payer = Uuid::new_v4();
    let order_payer = Uuid::new_v4();
    let rows = vec![
        relation_row(
            default_payer,
            "  Testomir   Korneev ",
            "other",
            json!({ "is_default_payer": true, "address_country": "Deutschland" }),
        ),
        relation_row(
            order_payer,
            "Viktor Zahler",
            "friend",
            json!({ "names_payer": true }),
        ),
        relation_row(Uuid::new_v4(), "Mia Muster", "spouse", json!({})),
        relation_row(Uuid::new_v4(), "Anna Muster", "parent", json!({})),
        relation_row(
            Uuid::new_v4(),
            "Ben Muster",
            "other",
            json!({ "id": "", "is_default_payer": true }),
        ),
    ];
    let subjects = relation_subjects(patient_id, adult, &rows, today);
    assert_eq!(subjects.len(), 2, "{subjects:?}");
    let payer = &subjects[0];
    assert_eq!(payer.kind, SubjectKind::PatientRelation);
    assert_eq!(payer.kind.as_str(), "patient_relation");
    assert_eq!(payer.patient_id, Some(patient_id));
    assert_eq!(payer.lead_id, None);
    assert_eq!(payer.subject_ref, default_payer.to_string());
    assert_eq!(payer.relation.as_deref(), Some("default_payer"));
    assert!(!payer.subject.organisation);
    assert_eq!(
        (
            payer.subject.first_name.as_str(),
            payer.subject.last_name.as_str()
        ),
        ("Testomir", "Korneev")
    );
    assert_eq!(payer.residence, ["DE"]);
    assert_eq!(payer.countries(), ["DE"]);
    assert_eq!(payer.snapshot()["relation"], "default_payer");
    assert_eq!(subjects[1].subject_ref, order_payer.to_string());
    assert_eq!(subjects[1].relation.as_deref(), Some("invoice_payer"));

    let minor = NaiveDate::from_ymd_opt(2015, 6, 1);
    let mother = Uuid::new_v4();
    let rows = vec![
        relation_row(mother, "Anna Muster", "parent", json!({})),
        relation_row(Uuid::new_v4(), "Ben Muster", "guardian", json!({})),
        relation_row(Uuid::new_v4(), "Mia Muster", "sibling", json!({})),
        relation_row(
            Uuid::new_v4(),
            "Viktor Zahler",
            "parent",
            json!({ "is_default_payer": true }),
        ),
    ];
    let subjects = relation_subjects(patient_id, minor, &rows, today);
    let roles: Vec<&str> = subjects
        .iter()
        .filter_map(|record| record.relation.as_deref())
        .collect();
    assert_eq!(
        roles,
        [
            "legal_representative",
            "legal_representative",
            "default_payer"
        ]
    );
    assert_eq!(subjects[0].subject_ref, mother.to_string());
    assert!(relation_subjects(patient_id, None, &rows[..3], today).is_empty());
}

#[test]
fn a_relation_is_screened_as_its_patient_record_or_by_the_contact_name() {
    let patient_id = Uuid::new_v4();
    let today = NaiveDate::from_ymd_opt(2026, 10, 11).unwrap();
    let linked = relation_row(
        Uuid::new_v4(),
        "Old Name",
        "spouse",
        json!({
            "is_default_payer": true,
            "address_country": "AT",
            "linked": {
                "first_name": "Testomir",
                "last_name": "Korneev",
                "birth_date": "1961-03-14",
                "citizenships": ["RU"],
                "nationality": "Ukraine",
                "residence_country": "CY",
                "address_country": "AT",
            },
        }),
    );
    let record = &relation_subjects(patient_id, None, &[linked], today)[0];
    assert!(!record.subject.organisation);
    assert_eq!(record.subject.first_name, "Testomir");
    assert_eq!(record.subject.last_name, "Korneev");
    assert_eq!(
        record.subject.date_of_birth,
        NaiveDate::from_ymd_opt(1961, 3, 14)
    );
    assert_eq!(record.subject.citizenships, ["RU", "UA"]);
    assert_eq!(record.residence, ["AT", "CY"]);
    assert_eq!(record.countries(), ["RU", "UA", "AT", "CY"]);

    let subject = |name: &str| contact_subject(name, None, None);
    let person = subject("Anna Maria Beispiel");
    assert!(!person.organisation);
    assert_eq!(
        (person.first_name.as_str(), person.last_name.as_str()),
        ("Anna Maria", "Beispiel")
    );
    let converted = relation_row(
        Uuid::new_v4(),
        "Anna Muster",
        "parent",
        json!({
            "is_default_payer": true,
            "notes": "Email: anna@example.com\nGeburtsdatum: 1985-03-02\nAdresse: Musterweg 1",
        }),
    );
    assert_eq!(
        relation_subjects(patient_id, None, &[converted], today)[0]
            .subject
            .date_of_birth,
        NaiveDate::from_ymd_opt(1985, 3, 2)
    );
    let edited = relation_row(
        Uuid::new_v4(),
        "Anna Muster",
        "parent",
        json!({
            "is_default_payer": true,
            "birth_date": "1986-04-05",
            "citizenships": ["UA", "DE"],
            "notes": "Geburtsdatum: 1985-03-02",
        }),
    );
    let record = &relation_subjects(patient_id, None, &[edited], today)[0];
    assert_eq!(
        record.subject.date_of_birth,
        NaiveDate::from_ymd_opt(1986, 4, 5)
    );
    assert_eq!(record.subject.citizenships, ["UA", "DE"]);
    assert_eq!(record.countries(), ["UA", "DE"]);
    let company = relation_row(
        Uuid::new_v4(),
        "Beispiel GmbH",
        "other",
        json!({ "is_default_payer": true, "citizenships": ["DE"] }),
    );
    let record = &relation_subjects(patient_id, None, &[company], today)[0];
    assert!(record.subject.organisation);
    assert!(record.subject.citizenships.is_empty());
    assert_eq!(
        notes_birth_date("geburtsdatum: 02.03.1985"),
        NaiveDate::from_ymd_opt(1985, 3, 2)
    );
    for notes in [
        "",
        "Geburtsdatum:",
        "Geburtsdatum: unbekannt",
        "Dr. Geburtsdatum: 1985-03-02",
    ] {
        assert_eq!(notes_birth_date(notes), None, "{notes}");
    }
    assert_eq!(
        contact_subject(
            "Polartek Shipping LLC",
            NaiveDate::from_ymd_opt(1985, 3, 2),
            None
        )
        .date_of_birth,
        None
    );
    for name in [
        "Polartek Shipping LLC",
        "Beispiel GmbH & Co. KG",
        "ООО Полартек",
        "Polartek",
        "Testgrad Commerce Bank",
        "Banque Beispiel Privée",
        "Kreissparkasse Beispielstadt",
        "Beispiel Commerzbank",
        "Сбер Банк Беспримерный",
        "Beispiel Versicherung",
        "Stiftung Beispielhilfe",
    ] {
        let organisation = subject(name);
        assert!(organisation.organisation, "{name}");
        assert_eq!(organisation.first_name, "", "{name}");
        assert_eq!(organisation.last_name, name, "{name}");
    }
    for name in [
        "Anna O. Muster",
        "Sa Ko",
        "Ao Beispiel",
        "Anna Bankowski",
        "Ben Fondel",
    ] {
        assert!(!subject(name).organisation, "{name}");
    }
}

#[test]
fn a_relation_payer_on_the_list_is_found_and_another_name_is_not() {
    let index = crate::sanctions::matching::SanctionsIndex::build(
        crate::sanctions::fsf::parse_fsf_xml(include_bytes!(
            "../../testdata/synthetic_fsf_1_1.xml"
        ))
        .unwrap()
        .entries,
    );
    let today = NaiveDate::from_ymd_opt(2026, 10, 11).unwrap();
    let record = |name: &str| {
        relation_subjects(
            Uuid::new_v4(),
            None,
            &[relation_row(
                Uuid::new_v4(),
                name,
                "other",
                json!({ "is_default_payer": true }),
            )],
            today,
        )
        .remove(0)
    };
    assert_eq!(screen_subject(&index, &record("Testomir Korneev")).len(), 1);
    assert_eq!(
        screen_subject(&index, &record("Polartek Shipping LLC")).len(),
        1
    );
    assert!(screen_subject(&index, &record("Mia Beispiel")).is_empty());
}

#[test]
fn the_organisation_box_decides_how_a_separate_contact_is_screened() {
    let index = crate::sanctions::matching::SanctionsIndex::build(
        crate::sanctions::fsf::parse_fsf_xml(include_bytes!(
            "../../testdata/synthetic_fsf_1_1.xml"
        ))
        .unwrap()
        .entries,
    );
    let today = NaiveDate::from_ymd_opt(2026, 10, 11).unwrap();
    let record = |name: &str, organisation: Value| {
        relation_subjects(
            Uuid::new_v4(),
            None,
            &[relation_row(
                Uuid::new_v4(),
                name,
                "other",
                json!({ "is_default_payer": true, "is_organisation": organisation }),
            )],
            today,
        )
        .remove(0)
    };
    let guessed = record("Polartek Shipping", Value::Null);
    assert!(!guessed.subject.organisation);
    assert!(screen_subject(&index, &guessed).is_empty());
    let ticked = record("Polartek Shipping", json!(true));
    assert!(ticked.subject.organisation);
    assert_eq!(ticked.subject.first_name, "");
    assert_eq!(ticked.subject.last_name, "Polartek Shipping");
    assert_eq!(screen_subject(&index, &ticked).len(), 1);
    let person = record("Anna Ag", json!(false));
    assert!(!person.subject.organisation);
    assert_eq!(person.subject.first_name, "Anna");
    assert!(record("Anna Ag", Value::Null).subject.organisation);
    assert!(record("Polartek", json!(false)).subject.organisation);
    assert_ne!(
        subject_fingerprint(&guessed.subject),
        subject_fingerprint(&ticked.subject)
    );
    assert!(contact_name_is_organisation("Beispiel GmbH"));
    assert!(contact_name_is_organisation("Polartek"));
    assert!(!contact_name_is_organisation("Viktor Zahler"));
}

fn contact(name: &str, country: Option<&str>) -> Value {
    json!({ "name": name, "country": country })
}

#[test]
fn a_payer_contact_is_one_subject_per_name_with_the_countries_of_all_its_records() {
    let patient_id = Uuid::new_v4();
    let patient = SubjectRecord {
        kind: SubjectKind::Patient,
        lead_id: None,
        patient_id: Some(patient_id),
        subject_ref: String::new(),
        subject: Subject {
            first_name: "Anna".into(),
            last_name: "Muster".into(),
            ..Subject::default()
        },
        residence: vec!["DE".into()],
        relation: None,
    };
    let relation = relation_subjects(
        patient_id,
        None,
        &[relation_row(
            Uuid::new_v4(),
            "Ben Muster",
            "spouse",
            json!({ "is_default_payer": true }),
        )],
        NaiveDate::from_ymd_opt(2026, 10, 12).unwrap(),
    );
    let mut known = vec![patient];
    known.extend(relation);
    let subjects = payer_contact_subjects(
        Owner::Patient(patient_id),
        &[
            contact("Viktor Zahler", Some("AT")),
            contact("  ZAHLER   Viktor ", Some("Russland")),
            contact("Viktor Zahler", None),
            contact("Ben Muster", Some("RU")),
            contact("Anna Muster", None),
            contact("Beispiel GmbH", Some("CY")),
            contact("   ", Some("RU")),
        ],
        &known,
        &[],
    );
    assert_eq!(subjects.len(), 2, "{subjects:?}");
    let person = &subjects[0];
    assert_eq!(person.kind, SubjectKind::PayerContact);
    assert_eq!(person.kind.as_str(), "payer_contact");
    assert_eq!(person.patient_id, Some(patient_id));
    assert_eq!(person.lead_id, None);
    assert_eq!(person.relation.as_deref(), Some(PAYER_CONTACT_RELATION));
    assert!(person.subject_ref.starts_with(PAYER_CONTACT_REF_PREFIX));
    assert_eq!(
        person.subject_ref.len(),
        PAYER_CONTACT_REF_PREFIX.len() + 16
    );
    assert!(!person.subject.organisation);
    assert_eq!(person.residence, ["AT", "RU"]);
    assert_eq!(person.countries(), ["AT", "RU"]);
    let company = &subjects[1];
    assert!(company.subject.organisation);
    assert_eq!(company.subject.last_name, "Beispiel GmbH");
    assert_eq!(company.countries(), ["CY"]);
    let again = payer_contact_subjects(
        Owner::Lead(Uuid::new_v4()),
        &[contact("Viktor  Zahler", None)],
        &[],
        &[],
    );
    assert_eq!(again[0].subject_ref, person.subject_ref);
    assert!(again[0].lead_id.is_some());
    assert_eq!(again[0].patient_id, None);
}

#[test]
fn the_payer_dialogs_organisation_box_decides_how_a_payer_contact_is_screened() {
    let index = crate::sanctions::matching::SanctionsIndex::build(
        crate::sanctions::fsf::parse_fsf_xml(include_bytes!(
            "../../testdata/synthetic_fsf_1_1.xml"
        ))
        .unwrap()
        .entries,
    );
    let patient_id = Uuid::new_v4();
    let with = |name: &str, organisation: Value| json!({ "name": name, "country": null, "organisation": organisation });
    let screened = |rows: &[Value]| {
        payer_contact_subjects(Owner::Patient(patient_id), rows, &[], &[]).remove(0)
    };
    let guessed = screened(&[with("Polartek Shipping", Value::Null)]);
    assert!(!guessed.subject.organisation);
    assert!(screen_subject(&index, &guessed).is_empty());
    let ticked = screened(&[with("Polartek Shipping", json!(true))]);
    assert!(ticked.subject.organisation);
    assert_eq!(ticked.subject.last_name, "Polartek Shipping");
    assert_eq!(screen_subject(&index, &ticked).len(), 1);
    let person = screened(&[with("Anna Ag", json!(false))]);
    assert!(!person.subject.organisation);
    assert_eq!(person.subject.first_name, "Anna");
    assert!(
        screened(&[with("Anna Ag", Value::Null)])
            .subject
            .organisation
    );
    let both = payer_contact_subjects(
        Owner::Patient(patient_id),
        &[
            with("Polartek Shipping", Value::Null),
            with("polartek  shipping", json!(true)),
        ],
        &[],
        &[],
    );
    assert_eq!(both.len(), 1);
    assert!(both[0].subject.organisation);
    assert_eq!(both[0].subject_ref, guessed.subject_ref);
    assert_ne!(
        subject_fingerprint(&guessed.subject),
        subject_fingerprint(&ticked.subject)
    );
}

#[test]
fn a_payer_contact_the_lead_declared_is_screened_with_the_leads_data() {
    let lead_id = Uuid::new_v4();
    let declared = payer_subjects(
        lead_id,
        &[json!({
            "payer_kind": "third_party",
            "payer_type": "person",
            "first_name": "Testomir",
            "last_name": "Korneev",
            "date_of_birth": "1961-03-14",
            "citizenships": ["RU"],
            "country": "CY",
        })],
    );
    assert!(
        payer_contact_subjects(
            Owner::Lead(lead_id),
            &[contact("Testomir Korneev", Some("CY"))],
            &declared,
            &[],
        )
        .is_empty()
    );
    let patient_id = Uuid::new_v4();
    let subjects = payer_contact_subjects(
        Owner::Patient(patient_id),
        &[contact("Testomir Korneev", Some("AT"))],
        &[],
        &declared,
    );
    assert_eq!(subjects.len(), 1);
    let record = &subjects[0];
    assert_eq!(
        record.subject.date_of_birth,
        NaiveDate::from_ymd_opt(1961, 3, 14)
    );
    assert_eq!(record.subject.citizenships, ["RU"]);
    assert_eq!(record.residence, ["CY", "AT"]);
    assert_eq!(record.countries(), ["RU", "CY", "AT"]);
    let fingerprint = subject_fingerprint(&record.subject);
    assert_eq!(fingerprint, subject_fingerprint(&declared[0].subject));

    let hit = |kind: &str, status: &str, subject: &str| LeadHit {
        kind: kind.into(),
        logical_id: "900101".into(),
        subject_fingerprint: subject.into(),
        entry_fingerprint: "entry".into(),
        status: status.into(),
    };
    let covered = |hits: &[LeadHit]| {
        covered_by_lead_hit(
            SubjectKind::PayerContact,
            "900101",
            &fingerprint,
            "entry",
            hits,
        )
    };
    assert!(covered(&[hit(
        "lead_payer",
        "false_positive",
        &fingerprint
    )]));
    assert!(covered(&[hit("lead_payer", "open", &fingerprint)]));
    assert!(covered(&[hit("lead_recipient", "confirmed", &fingerprint)]));
    assert!(covered(&[hit("payer_contact", "open", &fingerprint)]));
    assert!(!covered(&[hit("lead_payer", "false_positive", "other")]));
    assert!(!covered(&[hit(
        "lead_patient",
        "false_positive",
        &fingerprint
    )]));
    assert!(!covered_by_lead_hit(
        SubjectKind::PayerContact,
        "900101",
        &fingerprint,
        "amended",
        &[hit("lead_payer", "false_positive", &fingerprint)],
    ));
    assert!(covered_by_lead_hit(
        SubjectKind::Patient,
        "900101",
        "fp",
        "entry",
        &[hit("lead_patient", "false_positive", "fp")],
    ));
    assert!(!covered_by_lead_hit(
        SubjectKind::Patient,
        "900101",
        "fp",
        "entry",
        &[hit("lead_patient", "open", "fp")],
    ));
    assert!(!covered_by_lead_hit(
        SubjectKind::PatientRelation,
        "900101",
        "fp",
        "entry",
        &[hit("lead_patient", "false_positive", "fp")],
    ));
    assert!(covered_by_lead_hit(
        SubjectKind::PatientRelation,
        "900101",
        "fp",
        "entry",
        &[hit("lead_guardian", "false_positive", "fp")],
    ));
    assert!(covered_by_lead_hit(
        SubjectKind::LeadGuardian,
        "900101",
        "fp",
        "entry",
        &[hit("patient_relation", "false_positive", "fp")],
    ));
    assert!(!covered_by_lead_hit(
        SubjectKind::LeadGuardian,
        "900101",
        "fp",
        "entry",
        &[hit("lead_guardian", "confirmed", "fp")],
    ));
    assert!(!covered_by_lead_hit(
        SubjectKind::PatientRelation,
        "900101",
        "other",
        "entry",
        &[hit("lead_guardian", "false_positive", "fp")],
    ));
}
