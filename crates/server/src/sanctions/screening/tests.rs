use super::*;

#[test]
fn only_an_open_hit_of_an_unchanged_subject_closes_by_itself() {
    let close = closes_as_no_longer_matching;
    assert!(close("open", "fp", Some("fp"), false));
    assert!(!close("open", "fp", Some("fp"), true));
    assert!(!close("open", "fp", Some("other"), false));
    assert!(!close("open", "fp", None, false));
    for status in ["false_positive", "confirmed", HIT_STATUS_NO_LONGER_MATCHES] {
        assert!(!close(status, "fp", Some("fp"), false), "{status}");
    }
    assert!(NO_LONGER_MATCHES_REASON.trim().chars().count() >= 10);
}

#[test]
fn guardian_relations_are_recognised_in_all_staff_languages() {
    for relation in [
        "Mother",
        "father",
        "Parent",
        "Legal guardian",
        "Mutter",
        "Vormund",
        "мама",
        "Отец",
        "опекун",
        "батько",
    ] {
        assert!(is_guardian_relation(relation), "{relation}");
    }
    for relation in ["Spouse", "Brother", "Freund", "друг", ""] {
        assert!(!is_guardian_relation(relation), "{relation}");
    }
}

#[test]
fn full_names_split_into_given_names_and_surname() {
    assert_eq!(
        split_full_name("Anna Maria Beispiel"),
        ("Anna Maria".into(), "Beispiel".into())
    );
    assert_eq!(split_full_name(" Solo "), (String::new(), "Solo".into()));
    assert_eq!(split_full_name(""), (String::new(), String::new()));
}

#[test]
fn a_guardian_subject_takes_what_the_cabinet_entered_for_the_contact() {
    let lead_id = Uuid::new_v4();
    let contact = json!({
        "id": "5D0C1F0E-0000-4000-8000-000000000001",
        "name": "Anna von Muster",
        "relation": "mother",
        "birth_date": "1985-03-02",
    });
    let plain = guardian_subject(lead_id, 0, &contact, None, "mother".into());
    assert_eq!(plain.kind, SubjectKind::LeadGuardian);
    assert_eq!(plain.subject_ref, "5D0C1F0E-0000-4000-8000-000000000001");
    assert_eq!(
        (
            plain.subject.first_name.as_str(),
            plain.subject.last_name.as_str()
        ),
        ("Anna von", "Muster")
    );
    assert!(plain.subject.citizenships.is_empty() && plain.residence.is_empty());

    let rows = vec![json!({
        "contact_id": "5d0c1f0e-0000-4000-8000-000000000001",
        "role": "legal_representative",
        "first_name": "Anna",
        "last_name": "von Muster",
        "citizenships": ["DE", "UA"],
        "country": "AT",
    })];
    let extras = representative_row(&rows, &contact);
    assert!(extras.is_some());
    let entered = guardian_subject(lead_id, 0, &contact, extras, "mother".into());
    assert_eq!(entered.subject_ref, plain.subject_ref);
    assert_eq!(
        (
            entered.subject.first_name.as_str(),
            entered.subject.last_name.as_str()
        ),
        ("Anna", "von Muster")
    );
    assert_eq!(entered.subject.citizenships, vec!["DE", "UA"]);
    assert_eq!(entered.residence, vec!["AT"]);
    assert_eq!(entered.countries(), vec!["DE", "UA", "AT"]);
    assert_eq!(
        entered.subject.date_of_birth,
        NaiveDate::from_ymd_opt(1985, 3, 2)
    );
    assert_ne!(
        subject_fingerprint(&plain.subject),
        subject_fingerprint(&entered.subject)
    );
    let unnamed = json!({ "name": "Ben Muster", "relation": "father" });
    assert!(representative_row(&rows, &unnamed).is_none());
    assert_eq!(
        guardian_subject(lead_id, 3, &unnamed, None, "father".into()).subject_ref,
        "contact-3"
    );
}

#[test]
fn a_paying_parent_is_screened_once_as_the_guardian() {
    let lead_id = Uuid::new_v4();
    let mother_id = "5d0c1f0e-0000-4000-8000-000000000001";
    let identity = |position: usize, contact: Value| {
        crate::services::lead_guardian_identity::CanonicalGuardianIdentity {
            contact_id: None,
            related_patient_id: None,
            position,
            name: json_text(&contact, "name"),
            citizenships: Vec::new(),
            residences: Vec::new(),
            role: "legal_representative".into(),
            contact,
            extras: json!({}),
        }
    };
    let parents = vec![
        identity(
            0,
            json!({"id": mother_id, "name": "Anna Muster", "relation": "mother",
                   "email": "Anna@example.org", "birth_date": "1985-03-02"}),
        ),
        identity(
            1,
            json!({"name": "Ben Muster", "relation": "father", "birth_date": "1984-01-01"}),
        ),
    ];
    let third_party = |extra: Value| {
        let mut row = json!({"id": "payer-row", "payer_kind": "third_party",
                             "payer_type": "person", "first_name": "Anna",
                             "last_name": "Muster"});
        row.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        row
    };

    let (guardians, payers) = minor_guardian_subjects(
        lead_id,
        &parents,
        &[third_party(json!({"email": "anna@example.org"}))],
        None,
    );
    assert!(payers.is_empty());
    assert!(payer_subjects(lead_id, &payers).is_empty());
    assert_eq!(guardians.len(), 2);
    assert_eq!(guardians[0].relation.as_deref(), Some("mother; payer"));
    assert_eq!(guardians[1].relation.as_deref(), Some("father"));

    let (_, payers) = minor_guardian_subjects(
        lead_id,
        &parents,
        &[third_party(json!({"date_of_birth": "1985-03-02"}))],
        None,
    );
    assert!(payers.is_empty());
    let (guardians, payers) = minor_guardian_subjects(
        lead_id,
        &parents,
        &[third_party(json!({"date_of_birth": "1990-01-01"}))],
        None,
    );
    assert_eq!(payers.len(), 1, "another person stays the payer");
    assert_eq!(guardians.len(), 2);
    assert_eq!(guardians[0].relation.as_deref(), Some("mother"));

    let named = json!({"payer_kind": "representative", "payer_representative_id": mother_id});
    let (guardians, payers) =
        minor_guardian_subjects(lead_id, &parents, std::slice::from_ref(&named), None);
    assert_eq!(payers, vec![named]);
    assert_eq!(guardians.len(), 2);
    assert_eq!(guardians[0].relation.as_deref(), Some("mother; payer"));
    let company = json!({"payer_kind": "third_party", "payer_type": "company",
                         "email": "anna@example.org"});
    let (_, payers) = minor_guardian_subjects(lead_id, &parents, &[company], None);
    assert_eq!(payers.len(), 1);
}

#[test]
fn every_parent_is_screened_and_the_roles_are_noted() {
    let lead_id = Uuid::new_v4();
    let mother_id = "5d0c1f0e-0000-4000-8000-000000000001";
    let father_id = "5d0c1f0e-0000-4000-8000-000000000002";
    let identity = |position: usize, contact: Value| {
        crate::services::lead_guardian_identity::CanonicalGuardianIdentity {
            contact_id: None,
            related_patient_id: None,
            position,
            name: json_text(&contact, "name"),
            citizenships: Vec::new(),
            residences: Vec::new(),
            role: "legal_representative".into(),
            contact,
            extras: json!({}),
        }
    };
    let mother = identity(
        0,
        json!({"id": mother_id, "name": "Anna Muster", "relation": "mother"}),
    );
    let father = identity(
        1,
        json!({"id": father_id, "name": "Ben Muster", "relation": "father"}),
    );
    let parents = vec![mother.clone(), father];
    let relations = |subjects: &[SubjectRecord]| -> Vec<String> {
        subjects
            .iter()
            .map(|subject| subject.relation.clone().unwrap_or_default())
            .collect()
    };
    let mother_pays = json!({"payer_kind": "representative", "payer_representative_id": mother_id});
    let recipient = |id: Option<&str>| {
        json!({"recipient": "self", "representative_contact_id": id,
               "from_section_seven": false})
    };

    let (open, _) = minor_guardian_subjects(lead_id, &parents, &[], None);
    assert_eq!(relations(&open), ["mother", "father"]);
    let (both, _) = minor_guardian_subjects(
        lead_id,
        &parents,
        std::slice::from_ref(&mother_pays),
        Some(&recipient(Some(mother_id))),
    );
    assert_eq!(
        relations(&both),
        ["mother; invoice_recipient; payer", "father"]
    );
    let (split, _) = minor_guardian_subjects(
        lead_id,
        &parents,
        std::slice::from_ref(&mother_pays),
        Some(&recipient(Some(father_id))),
    );
    assert_eq!(
        relations(&split),
        ["mother; payer", "father; invoice_recipient"]
    );
    let third = json!({"recipient": "third_party", "recipient_type": "person"});
    let (outside, _) = minor_guardian_subjects(lead_id, &parents, &[], Some(&third));
    assert_eq!(relations(&outside), ["mother", "father"]);
    let (only, _) = minor_guardian_subjects(
        lead_id,
        std::slice::from_ref(&mother),
        &[],
        Some(&recipient(None)),
    );
    assert_eq!(relations(&only), ["mother; invoice_recipient"]);
    let (unnamed, _) = minor_guardian_subjects(lead_id, &parents, &[], Some(&recipient(None)));
    assert_eq!(relations(&unnamed), ["mother", "father"]);
}

#[test]
fn fingerprints_ignore_spelling_noise_but_not_identity_changes() {
    let base = Subject {
        first_name: "Testomir".into(),
        last_name: "Korneev".into(),
        citizenships: vec!["RU".into(), "DE".into()],
        ..Subject::default()
    };
    let noisy = Subject {
        first_name: " TESTOMIR ".into(),
        last_name: "Korneev".into(),
        citizenships: vec!["DE".into(), "RU".into()],
        ..Subject::default()
    };
    assert_eq!(subject_fingerprint(&base), subject_fingerprint(&noisy));
    let born = Subject {
        date_of_birth: NaiveDate::from_ymd_opt(1990, 1, 1),
        ..base.clone()
    };
    assert_ne!(subject_fingerprint(&base), subject_fingerprint(&born));
}

#[test]
fn an_organisation_payer_is_an_organisation_subject_with_its_seat() {
    let lead_id = Uuid::new_v4();
    let subjects = payer_subjects(
        lead_id,
        &[
            json!({ "payer_kind": "self" }),
            json!({
                "payer_kind": "third_party",
                "payer_type": "company",
                "organisation_name": " Beispiel Shipping GmbH ",
                "first_name": "Viktor",
                "last_name": "Zahler",
                "date_of_birth": "1970-05-06",
                "citizenships": ["AT"],
                "country": "CY"
            }),
            json!({
                "payer_kind": "third_party",
                "payer_type": "person",
                "first_name": "Viktor",
                "last_name": "Zahler",
                "date_of_birth": "1970-05-06",
                "citizenships": ["AT"],
                "country": "DE"
            }),
            json!({
                "payer_kind": "third_party",
                "first_name": "Erika",
                "last_name": "Zahler"
            }),
        ],
    );
    assert_eq!(subjects.len(), 3, "a self-payer is no subject");
    assert!(
        subjects
            .iter()
            .all(|record| record.kind == SubjectKind::LeadPayer && record.lead_id == Some(lead_id))
    );

    let company = &subjects[0];
    assert!(company.subject.organisation);
    assert_eq!(company.subject.first_name, "");
    assert_eq!(company.subject.last_name, "Beispiel Shipping GmbH");
    assert_eq!(company.subject.date_of_birth, None);
    assert!(company.subject.citizenships.is_empty());
    assert_eq!(company.residence, ["CY"]);
    assert_eq!(company.countries(), ["CY"]);
    assert!(company.subject.is_screenable());
    assert_eq!(company.snapshot()["organisation"], true);

    let person = &subjects[1];
    assert!(!person.subject.organisation);
    assert_eq!(person.subject.first_name, "Viktor");
    assert_eq!(person.subject.last_name, "Zahler");
    assert_eq!(
        person.subject.date_of_birth,
        NaiveDate::from_ymd_opt(1970, 5, 6)
    );
    assert_eq!(person.countries(), ["AT", "DE"]);
    assert!(!subjects[2].subject.organisation);
    assert_ne!(
        subject_fingerprint(&company.subject),
        subject_fingerprint(&person.subject)
    );
}

#[test]
fn the_payers_own_statement_adds_residence_representative_and_owners_once_sent() {
    let lead_id = Uuid::new_v4();
    let statement = |submitted: bool| {
        json!({
            "habitual_residence_country": "AE",
            "representative_first_name": "Viktor",
            "representative_last_name": "Zahler",
            "representative_citizenships": ["AT", "UA"],
            "beneficial_owners": [
                { "first_name": "Anna", "last_name": "Muster", "date_of_birth": "1980-02-03",
                  "citizenships": ["DE", "PL"], "country": "de", "share_percent": 60 },
                { "first_name": "Ben", "last_name": "Muster", "share_percent": 40 }
            ],
            "submitted_at": if submitted { json!("2026-10-06T10:00:00+00:00") } else { Value::Null },
        })
    };
    let company = |statement: Value| {
        json!({
            "payer_kind": "third_party",
            "payer_type": "company",
            "organisation_name": "Beispiel GmbH",
            "country": "CY",
            "payer_statement": statement,
        })
    };
    let drafting = payer_subjects(lead_id, &[company(statement(false))]);
    assert_eq!(drafting.len(), 1);
    assert_eq!(drafting[0].residence, ["CY", "AE"]);

    let sent = payer_subjects(lead_id, &[company(statement(true))]);
    assert_eq!(
        sent.len(),
        4,
        "the company, its representative and two owners"
    );
    assert!(
        sent.iter()
            .all(|record| record.kind == SubjectKind::LeadPayer)
    );
    let representative = &sent[1];
    assert_eq!(representative.subject_ref, "payer-representative");
    assert_eq!(
        representative.relation.as_deref(),
        Some("payer_representative")
    );
    assert!(!representative.subject.organisation);
    assert_eq!(representative.subject.last_name, "Zahler");
    assert_eq!(representative.subject.citizenships, ["AT", "UA"]);
    assert_eq!(sent[2].subject.citizenships, ["DE", "PL"]);
    assert!(sent[3].subject.citizenships.is_empty());
    let owner = &sent[2];
    assert_eq!(owner.subject_ref, "payer-owner-1");
    assert_eq!(owner.relation.as_deref(), Some("payer_beneficial_owner"));
    assert_eq!(owner.subject.first_name, "Anna");
    assert_eq!(
        owner.subject.date_of_birth,
        NaiveDate::from_ymd_opt(1980, 2, 3)
    );
    assert_eq!(owner.residence, ["DE"]);
    assert_eq!(sent[3].subject_ref, "payer-owner-2");

    let person = payer_subjects(
        lead_id,
        &[json!({
            "payer_kind": "third_party",
            "payer_type": "person",
            "first_name": "Viktor",
            "last_name": "Zahler",
            "country": "AT",
            "payer_statement": statement(true),
        })],
    );
    assert_eq!(person.len(), 1);
    assert_eq!(person[0].residence, ["AT", "AE"]);
    let plain = payer_subjects(
        lead_id,
        &[json!({
            "payer_kind": "third_party",
            "first_name": "Viktor",
            "last_name": "Zahler",
            "country": "AT",
            "payer_statement": null,
        })],
    );
    assert_eq!(plain[0].residence, ["AT"]);
}

#[test]
fn the_bank_of_the_payment_route_is_an_organisation_subject_of_whoever_pays() {
    let lead_id = Uuid::new_v4();
    let own = bank_subjects(
        lead_id,
        &[json!({
            "payer_kind": "self",
            "payment_method": "bank_transfer",
            "bank_name": " Testgrad Commerce Bank ",
            "account_country": "RU",
        })],
    );
    assert_eq!(own.len(), 1);
    let bank = &own[0];
    assert_eq!(bank.kind, SubjectKind::LeadBank);
    assert_eq!(bank.kind.as_str(), "lead_bank");
    assert_eq!(bank.lead_id, Some(lead_id));
    assert_eq!(bank.subject_ref, PATIENT_BANK_REF);
    assert_eq!(bank.relation.as_deref(), Some("patient_bank"));
    assert!(bank.subject.organisation);
    assert_eq!(bank.subject.first_name, "");
    assert_eq!(bank.subject.last_name, "Testgrad Commerce Bank");
    assert_eq!(bank.residence, ["RU"]);
    assert!(bank.countries().is_empty());
    assert_eq!(bank.snapshot()["organisation"], true);

    let payer = bank_subjects(
        lead_id,
        &[json!({
            "payer_kind": "third_party",
            "payer_type": "person",
            "first_name": "Viktor",
            "last_name": "Zahler",
            "bank_name": "Severoprom Bank",
            "account_country": "BY",
            "payer_statement": null,
        })],
    );
    assert_eq!(payer.len(), 1);
    assert_eq!(payer[0].subject_ref, PAYER_BANK_REF);
    assert_eq!(payer[0].relation.as_deref(), Some("payer_bank"));
    assert_eq!(
        payer_subjects(
            lead_id,
            &[json!({
                "payer_kind": "third_party",
                "first_name": "Viktor",
                "last_name": "Zahler",
                "bank_name": "Severoprom Bank",
            })]
        )
        .len(),
        1
    );
    for row in [
        json!({ "payer_kind": "self", "payment_method": "cash" }),
        json!({ "payer_kind": "self", "bank_name": "   " }),
        json!({ "payer_kind": "third_party", "bank_name": null }),
    ] {
        assert!(
            bank_subjects(lead_id, std::slice::from_ref(&row)).is_empty(),
            "{row}"
        );
    }
    assert_ne!(
        subject_fingerprint(&own[0].subject),
        subject_fingerprint(&payer[0].subject)
    );
}

#[test]
fn a_bank_is_screened_by_the_bank_matcher() {
    let index = crate::sanctions::matching::SanctionsIndex::build(
        crate::sanctions::fsf::parse_fsf_xml(include_bytes!(
            "../testdata/synthetic_fsf_1_1_banks.xml"
        ))
        .unwrap()
        .entries,
    );
    let lead_id = Uuid::new_v4();
    let record = |name: &str| {
        bank_subjects(
            lead_id,
            &[json!({ "payer_kind": "self", "bank_name": name, "account_country": "DE" })],
        )
        .remove(0)
    };
    assert_eq!(
        screen_subject(&index, &record("Testgrad Commerce Bank")).len(),
        1
    );
    assert!(screen_subject(&index, &record("Deutsche Bank")).is_empty());
    let generic = record("Bank Testgrad Commerce");
    assert_eq!(screen_subject(&index, &generic).len(), 1);
    assert!(screen_subject(&index, &record("Bank")).is_empty());
}

#[test]
fn a_third_party_invoice_recipient_who_does_not_pay_is_a_subject_of_its_own() {
    let lead_id = Uuid::new_v4();
    let person = json!({
        "recipient": "third_party",
        "recipient_is_payer": false,
        "recipient_type": "person",
        "first_name": " Mia ",
        "last_name": "Muster",
        "country": "AT",
        "relationship_kind": "employer",
    });
    let subjects = recipient_subjects(lead_id, Some(&person), &[]);
    assert_eq!(subjects.len(), 1);
    let record = &subjects[0];
    assert_eq!(record.kind, SubjectKind::LeadRecipient);
    assert_eq!(record.kind.as_str(), "lead_recipient");
    assert_eq!(record.lead_id, Some(lead_id));
    assert_eq!(record.subject_ref, INVOICE_RECIPIENT_REF);
    assert_eq!(record.relation.as_deref(), Some("invoice_recipient"));
    assert!(!record.subject.organisation);
    assert_eq!(
        (
            record.subject.first_name.as_str(),
            record.subject.last_name.as_str()
        ),
        ("Mia", "Muster")
    );
    assert_eq!(record.residence, ["AT"]);
    assert_eq!(record.countries(), ["AT"]);
    assert!(record.subject.is_screenable());

    let organisation = json!({
        "recipient": "third_party",
        "recipient_is_payer": false,
        "recipient_type": "organisation",
        "organisation_name": "Beispiel GmbH",
        "first_name": "Viktor",
        "last_name": "Zahler",
        "country": "CY",
    });
    let subjects = recipient_subjects(lead_id, Some(&organisation), &[]);
    assert_eq!(subjects.len(), 1);
    assert!(subjects[0].subject.organisation);
    assert_eq!(subjects[0].subject.first_name, "");
    assert_eq!(subjects[0].subject.last_name, "Beispiel GmbH");
    assert_eq!(subjects[0].residence, ["CY"]);
    assert_eq!(subjects[0].snapshot()["organisation"], true);
    assert_ne!(
        subject_fingerprint(&subjects[0].subject),
        subject_fingerprint(&record.subject)
    );

    let unanswered = json!({
        "recipient": "third_party",
        "recipient_type": "person",
        "first_name": "Mia",
        "last_name": "Muster",
    });
    assert_eq!(recipient_subjects(lead_id, Some(&unanswered), &[]).len(), 1);
    let untyped = json!({ "recipient": "third_party", "organisation_name": "Beispiel GmbH" });
    assert!(
        recipient_subjects(lead_id, Some(&untyped), &[])[0]
            .subject
            .organisation
    );
    let older = json!({
        "recipient": "third_party",
        "recipient_is_payer": false,
        "legacy_name": "Beispiel GmbH",
        "from_section_seven": true,
    });
    let subjects = recipient_subjects(lead_id, Some(&older), &[]);
    assert_eq!(subjects.len(), 1);
    assert_eq!(subjects[0].subject.last_name, "Beispiel GmbH");
}

#[test]
fn an_invoice_recipient_who_pays_or_the_patient_side_is_no_recipient_subject() {
    let lead_id = Uuid::new_v4();
    let third_party_payer = json!({
        "payer_kind": "third_party",
        "payer_type": "person",
        "first_name": "Viktor",
        "last_name": "Zahler",
    });
    let pays = json!({
        "recipient": "third_party",
        "recipient_is_payer": true,
        "recipient_type": "person",
        "first_name": "Viktor",
        "last_name": "Zahler",
    });
    assert!(
        recipient_subjects(
            lead_id,
            Some(&pays),
            std::slice::from_ref(&third_party_payer)
        )
        .is_empty()
    );
    assert_eq!(
        payer_subjects(lead_id, std::slice::from_ref(&third_party_payer)).len(),
        1
    );
    assert_eq!(
        recipient_subjects(lead_id, Some(&pays), &[json!({ "payer_kind": "self" })]).len(),
        1
    );
    let mut different = pays.clone();
    different["first_name"] = json!("Another");
    assert_eq!(
        recipient_subjects(
            lead_id,
            Some(&different),
            std::slice::from_ref(&third_party_payer)
        )
        .len(),
        1
    );
    let other = json!({
        "recipient": "third_party",
        "recipient_is_payer": false,
        "recipient_type": "organisation",
        "organisation_name": "Beispiel GmbH",
    });
    assert_eq!(
        recipient_subjects(
            lead_id,
            Some(&other),
            std::slice::from_ref(&third_party_payer)
        )
        .len(),
        1
    );
    for row in [
        json!({ "recipient": "self", "recipient_is_payer": true }),
        json!({ "recipient": null }),
    ] {
        assert!(
            recipient_subjects(lead_id, Some(&row), &[]).is_empty(),
            "{row}"
        );
    }
    assert!(recipient_subjects(lead_id, None, &[]).is_empty());
}

#[test]
fn subject_countries_combine_citizenship_and_residence() {
    let record = SubjectRecord {
        kind: SubjectKind::LeadPatient,
        lead_id: None,
        patient_id: None,
        subject_ref: String::new(),
        subject: Subject {
            citizenships: vec!["UA".into()],
            ..Subject::default()
        },
        residence: vec!["RU".into(), "UA".into()],
        relation: None,
    };
    assert_eq!(record.countries(), vec!["UA", "RU"]);
}

mod relations;
