use super::*;

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 10, 5).unwrap()
}

fn id(n: u8) -> Uuid {
    Uuid::from_bytes([n; 16])
}

fn contact(n: u8, name: &str, relation: &str) -> Value {
    json!({
        "id": id(n),
        "name": name,
        "relation": relation,
        "email": format!("{}@example.com", name.to_lowercase().replace(' ', ".")),
        "birth_date": "1985-03-02",
    })
}

fn row(role: &str, first: &str, last: &str) -> Extras {
    Extras {
        role: role.into(),
        contact_origin: ORIGIN_PORTAL.into(),
        first_name: Some(first.into()),
        last_name: Some(last.into()),
        ..Default::default()
    }
}

#[test]
fn under_a_guardianship_only_the_guardian_represents_the_child() {
    let contacts = vec![
        contact(1, "Adolf Testov", "father"),
        contact(2, "Vera Vormund", "guardian"),
        contact(3, "Mila Testova", "mother"),
    ];
    let logins = vec![(id(1), id(9))];
    let answers = Answers {
        custody: Some(CUSTODY_GUARDIAN.into()),
        ..Answers::default()
    };
    let people = resolve(true, &contacts, &HashMap::new(), &logins, &answers);
    assert_eq!(
        people
            .iter()
            .map(|person| (person.id, person.slot))
            .collect::<Vec<_>>(),
        vec![(id(2), Some(SLOT_REP1))]
    );
    let without = resolve(true, &contacts[..1], &HashMap::new(), &logins, &answers);
    assert_eq!(without.len(), 1);
    assert_eq!(without[0].slot, Some(SLOT_REP1));
    let joint = Answers {
        custody: Some(CUSTODY_JOINT.into()),
        ..Answers::default()
    };
    let parents = resolve(true, &contacts, &HashMap::new(), &logins, &joint);
    assert_eq!(parents[0].id, id(1));
    assert_eq!(parents[0].slot, Some(SLOT_REP1));
}

#[test]
fn the_named_sole_custodian_represents_the_child() {
    let contacts = vec![
        contact(1, "Jonas Becker", "father"),
        contact(3, "Maria Becker", "mother"),
    ];
    let logins = vec![(id(1), id(9)), (id(3), id(8))];
    let slots = |answers: &Answers| {
        resolve(true, &contacts, &HashMap::new(), &logins, answers)
            .iter()
            .map(|person| (person.id, person.slot))
            .collect::<Vec<_>>()
    };
    let mut sole = Answers {
        custody: Some(CUSTODY_SOLE_PARENT.into()),
        ..Answers::default()
    };
    assert_eq!(slots(&sole), vec![(id(1), Some(SLOT_REP1)), (id(3), None)]);
    sole.sole_custodian = Some(id(3));
    assert_eq!(slots(&sole), vec![(id(3), Some(SLOT_REP1)), (id(1), None)]);
    let joint = Answers {
        custody: Some(CUSTODY_JOINT.into()),
        sole_custodian: Some(id(3)),
        ..Answers::default()
    };
    assert_eq!(
        slots(&joint),
        vec![(id(1), Some(SLOT_REP1)), (id(3), Some(SLOT_REP2))]
    );
}

#[test]
fn a_minor_is_represented_by_others_only_with_a_guardian() {
    let representation = |minor: bool, contacts: &[Value], answers: Answers| {
        let representatives = resolve(minor, contacts, &HashMap::new(), &[], &answers);
        Representation {
            minor,
            answers,
            representatives,
        }
    };
    let parents = vec![
        contact(1, "Adolf Testov", "father"),
        contact(3, "Mila Testova", "mother"),
    ];
    assert!(!representation(true, &parents, Answers::default()).minor_not_by_parents());
    assert!(!representation(true, &[], Answers::default()).minor_not_by_parents());
    let sole = Answers {
        custody: Some(CUSTODY_SOLE_PARENT.into()),
        ..Answers::default()
    };
    assert!(!representation(true, &parents[..1], sole).minor_not_by_parents());
    let guardianship = Answers {
        custody: Some(CUSTODY_GUARDIAN.into()),
        ..Answers::default()
    };
    assert!(representation(true, &parents, guardianship.clone()).minor_not_by_parents());
    let mut with_guardian = parents.clone();
    with_guardian.push(contact(2, "Vera Vormund", "guardian"));
    assert!(representation(true, &with_guardian, guardianship).minor_not_by_parents());
    assert!(representation(true, &with_guardian, Answers::default()).minor_not_by_parents());
    assert!(!representation(false, &with_guardian, Answers::default()).minor_not_by_parents());
}

#[test]
fn the_parents_of_a_minor_are_its_representatives_and_the_login_comes_first() {
    let contacts = vec![
        contact(1, "Tante Muster", "aunt"),
        contact(2, "Ben Muster", "father"),
        contact(3, "Anna Muster", "Mutter"),
        json!({ "name": "Ohne Kennung", "relation": "parent" }),
        contact(4, "Carla Muster", "guardian"),
    ];
    let rows = HashMap::from([(id(3), row(ROLE_LEGAL_REPRESENTATIVE, "Anna", "Muster"))]);
    let logins = vec![(id(3), id(9))];
    let people = resolve(true, &contacts, &rows, &logins, &Answers::default());
    assert_eq!(
        people
            .iter()
            .map(|person| (person.id, person.slot))
            .collect::<Vec<_>>(),
        vec![
            (id(3), Some(SLOT_REP1)),
            (id(2), Some(SLOT_REP2)),
            (id(4), None),
        ]
    );
    assert!(
        people
            .iter()
            .all(|person| person.role == ROLE_LEGAL_REPRESENTATIVE)
    );
    assert_eq!(people[0].login_user_ids, vec![id(9)]);
    assert!(people[0].has_data && !people[1].has_data);
    assert_eq!(people[1].first_name, "Ben");
    assert_eq!(people[1].last_name, "Muster");
    assert_eq!(people[1].date_of_birth, NaiveDate::from_ymd_opt(1985, 3, 2));

    let sole = Answers {
        custody: Some(CUSTODY_SOLE_PARENT.into()),
        ..Default::default()
    };
    let people = resolve(true, &contacts, &rows, &logins, &sole);
    assert_eq!(
        people.iter().map(|person| person.slot).collect::<Vec<_>>(),
        vec![Some(SLOT_REP1), None, None]
    );
    let guardianship = Answers {
        custody: Some(CUSTODY_GUARDIAN.into()),
        ..Default::default()
    };
    let people = resolve(true, &contacts, &rows, &logins, &guardianship);
    assert_eq!(
        people
            .iter()
            .map(|person| (person.id, person.slot))
            .collect::<Vec<_>>(),
        vec![(id(4), Some(SLOT_REP1))]
    );
    assert_eq!(
        Answers {
            custody: Some("shared".into()),
            ..Default::default()
        }
        .custody(),
        CUSTODY_JOINT
    );
}

#[test]
fn an_adult_is_represented_by_the_persons_of_its_rows() {
    let contacts = vec![
        contact(1, "Ben Muster", "representative"),
        contact(2, "Carla Muster", "guardian"),
        contact(3, "Dora Muster", "mother"),
    ];
    let rows = HashMap::from([
        (id(1), row(ROLE_AUTHORISED_REPRESENTATIVE, "Ben", "Muster")),
        (id(2), row(ROLE_LEGAL_GUARDIAN, "Carla", "Muster")),
        (id(3), row(ROLE_LEGAL_REPRESENTATIVE, "Dora", "Muster")),
    ]);
    let answers = Answers {
        has_representative: Some(true),
        under_guardianship: Some(false),
        ..Default::default()
    };
    let people = resolve(false, &contacts, &rows, &[], &answers);
    assert_eq!(
        people
            .iter()
            .map(|person| (person.id, person.role, person.slot))
            .collect::<Vec<_>>(),
        vec![
            (id(1), ROLE_AUTHORISED_REPRESENTATIVE, Some(SLOT_AGENT)),
            (id(2), ROLE_LEGAL_GUARDIAN, None),
        ]
    );
    assert!(resolve(false, &contacts, &HashMap::new(), &[], &answers).is_empty());
    let as_minor = resolve(true, &contacts, &rows, &[], &Answers::default());
    assert_eq!(
        as_minor
            .iter()
            .map(|person| (person.id, person.has_data))
            .collect::<Vec<_>>(),
        vec![(id(2), false), (id(3), true)]
    );
}

#[test]
fn the_name_parts_of_the_row_count_while_they_are_the_name_of_the_contact() {
    assert_eq!(
        name_parts("Anna  von Muster", Some("Anna"), Some("von Muster")),
        ("Anna".to_string(), "von Muster".to_string())
    );
    assert_eq!(
        name_parts("Anna Maria Beispiel", Some("Anna"), Some("von Muster")),
        ("Anna Maria".to_string(), "Beispiel".to_string())
    );
    assert_eq!(
        name_parts("Muster", None, None),
        (String::new(), "Muster".to_string())
    );
    assert_eq!(name_parts("  ", None, None), (String::new(), String::new()));
}

#[test]
fn the_relation_matchers_agree_on_parents_and_guardians() {
    for relation in ["parent", "guardian", "Mutter", "mother", "Vater", "father"] {
        assert!(
            crate::routes::leads::is_parent_or_guardian_relation(Some(relation)),
            "leads: {relation}"
        );
        assert!(
            crate::sanctions::screening::is_guardian_relation(relation),
            "screening: {relation}"
        );
        assert!(
            crate::document_signatures::defaults::is_guardian_relation(Some(relation)),
            "signers: {relation}"
        );
    }
    for relation in ["representative", "aunt", ""] {
        assert!(
            !crate::routes::leads::is_parent_or_guardian_relation(Some(relation)),
            "leads: {relation}"
        );
        assert!(
            !crate::sanctions::screening::is_guardian_relation(relation),
            "screening: {relation}"
        );
        assert!(
            !crate::document_signatures::defaults::is_guardian_relation(Some(relation)),
            "signers: {relation}"
        );
    }
}

fn loaded(minor: bool, answers: Answers, people: Vec<Representative>) -> Loaded {
    Loaded {
        representation: Representation {
            minor,
            answers,
            representatives: people,
        },
        ..Default::default()
    }
}

fn complete_person(n: u8, slot: &'static str, role: &'static str) -> Representative {
    Representative {
        id: id(n),
        slot: Some(slot),
        role,
        relation: Some("parent".into()),
        first_name: "Anna".into(),
        last_name: "Muster".into(),
        date_of_birth: NaiveDate::from_ymd_opt(1985, 3, 2),
        email: Some("anna.muster@example.com".into()),
        phone: Some("+49 30 000000".into()),
        login_user_ids: Vec::new(),
        has_data: true,
        extras: Extras {
            role: role.into(),
            contact_origin: ORIGIN_PORTAL.into(),
            first_name: Some("Anna".into()),
            last_name: Some("Muster".into()),
            birth_place: Some("Berlin".into()),
            citizenships: vec!["DE".into()],
            street: Some("Musterweg 1".into()),
            zip: Some("10115".into()),
            city: Some("Berlin".into()),
            country: Some("DE".into()),
            id_document_type: Some("passport".into()),
            id_document_number: Some("C01X00T47".into()),
            id_issuing_authority: Some("Stadt Berlin".into()),
            id_issuing_country: Some("DE".into()),
            id_valid_until: NaiveDate::from_ymd_opt(2031, 2, 1),
            country_questions: json!({
                "pep_self": false, "pep_related": false, "sanctions_links": false
            }),
            ..Default::default()
        },
    }
}

fn upload(n: u8, kind: &str) -> Upload {
    Upload {
        document_id: Uuid::new_v4(),
        representative_id: id(n),
        kind: kind.into(),
        file_name: Some("ausweis.pdf".into()),
        size_bytes: Some(2048),
        mime_type: Some("application/pdf".into()),
        uploaded_at: None,
        uploaded_by: None,
        by_staff: false,
        reviewed: false,
        locked: false,
        from_patient_record: false,
        from_earlier_request: false,
        from_other_request: false,
    }
}

fn keys(prefix: &str, fields: &[&str]) -> Vec<String> {
    fields
        .iter()
        .map(|field| format!("{prefix}_{field}"))
        .collect()
}

#[test]
fn a_minor_is_identified_through_the_contracting_representatives() {
    let reviewed = |n: u8| Upload {
        reviewed: true,
        ..upload(n, UPLOAD_IDENTITY)
    };
    let parents = || {
        vec![
            complete_person(1, SLOT_REP1, ROLE_LEGAL_REPRESENTATIVE),
            complete_person(2, SLOT_REP2, ROLE_LEGAL_REPRESENTATIVE),
        ]
    };
    let mut joint = loaded(true, Answers::default(), parents());
    assert!(!joint.minor_representatives_identified());
    joint.uploads = vec![reviewed(1), upload(2, UPLOAD_IDENTITY)];
    assert!(
        !joint.minor_representatives_identified(),
        "an unreviewed copy is no identification"
    );
    joint.uploads = vec![reviewed(1), reviewed(2)];
    assert!(joint.minor_representatives_identified());
    let mut sole = loaded(
        true,
        Answers {
            custody: Some(CUSTODY_SOLE_PARENT.into()),
            ..Default::default()
        },
        vec![complete_person(1, SLOT_REP1, ROLE_LEGAL_REPRESENTATIVE)],
    );
    sole.uploads = vec![reviewed(1)];
    assert!(sole.minor_representatives_identified());
    assert!(!loaded(true, Answers::default(), Vec::new()).minor_representatives_identified());
    let mut adult = loaded(false, Answers::default(), parents());
    adult.uploads = vec![reviewed(1), reviewed(2)];
    assert!(!adult.minor_representatives_identified());
}

#[test]
fn an_adult_answers_both_questions_and_names_the_person_of_a_yes() {
    let unanswered = loaded(false, Answers::default(), Vec::new());
    assert_eq!(
        missing_for_submit(&unanswered, today()),
        vec!["has_representative"]
    );
    let nobody = Answers {
        has_representative: Some(false),
        ..Default::default()
    };
    assert!(missing_for_submit(&loaded(false, nobody, Vec::new()), today()).is_empty());
    let acting = Answers {
        has_representative: Some(true),
        ..Default::default()
    };
    assert_eq!(
        missing_for_submit(&loaded(false, acting, Vec::new()), today()),
        vec!["under_guardianship"]
    );

    let both = Answers {
        has_representative: Some(true),
        under_guardianship: Some(true),
        ..Default::default()
    };
    assert!(!both.asks_adult_role(ROLE_AUTHORISED_REPRESENTATIVE));
    assert_eq!(
        missing_for_submit(&loaded(false, both.clone(), Vec::new()), today()),
        keys(SLOT_GUARDIAN, &ADULT_REQUIRED)
    );
    let agent = Answers {
        under_guardianship: Some(false),
        ..both.clone()
    };
    assert_eq!(
        missing_for_submit(&loaded(false, agent, Vec::new()), today()),
        keys(SLOT_AGENT, &ADULT_REQUIRED)
    );
    let older = Answers {
        has_representative: Some(false),
        under_guardianship: Some(true),
        ..Default::default()
    };
    assert_eq!(
        missing_for_submit(&loaded(false, older, Vec::new()), today()),
        keys(SLOT_GUARDIAN, &ADULT_REQUIRED)
    );

    let mut entered = loaded(
        false,
        Answers {
            under_guardianship: Some(false),
            ..both
        },
        vec![complete_person(
            1,
            SLOT_AGENT,
            ROLE_AUTHORISED_REPRESENTATIVE,
        )],
    );
    assert_eq!(
        missing_for_submit(&entered, today()),
        vec!["agent_id_upload", "agent_authority_upload"]
    );
    entered.uploads = vec![upload(1, UPLOAD_IDENTITY), upload(1, UPLOAD_AUTHORITY)];
    assert!(missing_for_submit(&entered, today()).is_empty());
}

#[test]
fn a_minor_contract_needs_both_parents_or_the_one_custodian_or_guardian() {
    let mut expected = vec!["custody".to_string()];
    expected.extend(keys(SLOT_REP1, &MINOR_REQUIRED));
    expected.extend(keys(SLOT_REP2, &MINOR_REQUIRED));
    assert_eq!(
        missing_for_contract(&loaded(true, Answers::default(), Vec::new()), today()),
        expected
    );

    let mut second = complete_person(2, SLOT_REP2, ROLE_LEGAL_REPRESENTATIVE);
    second.extras.id_valid_until = NaiveDate::from_ymd_opt(2026, 10, 4);
    second.extras.citizenships.clear();
    let mut both = loaded(
        true,
        Answers::default(),
        vec![
            complete_person(1, SLOT_REP1, ROLE_LEGAL_REPRESENTATIVE),
            second,
        ],
    );
    both.uploads = vec![upload(2, UPLOAD_IDENTITY)];
    assert_eq!(
        missing_for_contract(&both, today()),
        vec![
            "custody",
            "rep1_id_upload",
            "rep2_citizenships",
            "rep2_id_valid_until"
        ]
    );

    let sole = Answers {
        custody: Some(CUSTODY_SOLE_PARENT.into()),
        ..Default::default()
    };
    let mut alone = loaded(
        true,
        sole,
        vec![complete_person(1, SLOT_REP1, ROLE_LEGAL_REPRESENTATIVE)],
    );
    alone.uploads = vec![upload(1, UPLOAD_IDENTITY)];
    assert!(missing_for_contract(&alone, today()).is_empty());

    alone.representation.answers.custody = Some(CUSTODY_GUARDIAN.into());
    assert_eq!(
        missing_for_contract(&alone, today()),
        vec!["rep1_authority_upload"]
    );
    alone.uploads.push(upload(1, UPLOAD_AUTHORITY));
    assert!(missing_for_contract(&alone, today()).is_empty());
}

#[test]
fn a_parents_own_document_needs_only_that_parents_data() {
    let mut second = complete_person(2, SLOT_REP2, ROLE_LEGAL_REPRESENTATIVE);
    second.phone = None;
    second.extras.citizenships.clear();
    let mut both = loaded(
        true,
        Answers::default(),
        vec![
            complete_person(1, SLOT_REP1, ROLE_LEGAL_REPRESENTATIVE),
            second,
        ],
    );
    both.uploads = vec![upload(1, UPLOAD_IDENTITY), upload(2, UPLOAD_IDENTITY)];
    assert!(missing_for_representative(&both, today(), id(1)).is_empty());
    assert_eq!(
        missing_for_representative(&both, today(), id(2)),
        vec!["rep2_citizenships", "rep2_phone"]
    );
    assert_eq!(
        missing_for_contract(&both, today()),
        vec!["custody", "rep2_citizenships", "rep2_phone"]
    );
    assert!(missing_for_representative(&both, today(), id(9)).is_empty());
    both.representation.answers.custody = Some(CUSTODY_GUARDIAN.into());
    assert_eq!(
        missing_for_representative(&both, today(), id(1)),
        vec!["rep1_authority_upload"]
    );
}

#[test]
fn the_gwg_sheet_scopes_its_signature_to_its_person() {
    let representative = id(4);
    let bindings = json!({"gwg_identification": {"subject": subject_of(representative)}});
    assert_eq!(
        SignatureDetails::of_document(
            Some("gwg_identification"),
            "gwg_identification",
            Some(&bindings)
        ),
        SignatureDetails::Representative(representative)
    );
    assert_eq!(
        SignatureDetails::of_document(
            Some("gwg_identification"),
            "gwg_identification",
            Some(&json!({"gwg_identification": {"subject": "contract_partner"}}))
        ),
        SignatureDetails::Patient
    );
    assert_eq!(
        SignatureDetails::of_document(
            Some("gwg_identification"),
            "gwg_identification",
            Some(&json!({"gwg_identification": {"subject": "payer"}}))
        ),
        SignatureDetails::PayerPerson
    );
    assert_eq!(
        SignatureDetails::of_document(
            Some("gwg_identification"),
            "gwg_identification",
            Some(&json!({}))
        ),
        SignatureDetails::Nobody
    );
    assert_eq!(
        SignatureDetails::of_document(None, "gwg_identification", None),
        SignatureDetails::Nobody
    );
    assert_eq!(
        SignatureDetails::of_document(
            Some("gwg_identification"),
            "gwg_identification",
            Some(&json!({"gwg_identification": {"subject": "payer", "form": "legal_entity"}}))
        ),
        SignatureDetails::PayerOrganisation
    );
    assert_eq!(
        SignatureDetails::of_document(
            Some("gwg_identification"),
            "gwg_identification",
            Some(
                &json!({"gwg_identification": {"subject": "contract_partner", "form": "legal_entity"}})
            )
        ),
        SignatureDetails::Patient
    );
    assert_eq!(
        SignatureDetails::of_document(
            Some("enhanced_due_diligence"),
            "enhanced_due_diligence",
            None
        ),
        SignatureDetails::Nobody
    );
    assert_eq!(
        SignatureDetails::of_document(None, "enhanced_due_diligence", None),
        SignatureDetails::Nobody
    );
    for template in ["framework_contract", "single_order", "order_cost_estimate"] {
        assert_eq!(
            SignatureDetails::of_document(Some(template), "contract", Some(&bindings)),
            SignatureDetails::Contract
        );
    }
    for (template, art) in [
        (Some("cost_estimate"), "contract"),
        (Some("power_of_attorney"), "power_of_attorney"),
        (None, "Sonstiges"),
    ] {
        assert_eq!(
            SignatureDetails::of_document(template, art, Some(&bindings)),
            SignatureDetails::FormParent
        );
    }
    for (template, art) in [
        (Some("consent_data_release_child"), "consent_data_release"),
        (Some("consent_data_release_single"), "consent_data_release"),
        (Some("consent_data_release"), "consent_data_release"),
        (Some("confidentiality_release"), "confidentiality_release"),
        (None, "confidentiality_release"),
    ] {
        assert_eq!(
            SignatureDetails::of_document(template, art, Some(&bindings)),
            SignatureDetails::ConsentBothParents
        );
    }
}

#[test]
fn a_minor_contract_party_needs_only_one_legal_representative_while_consents_need_both() {
    let mut second = complete_person(2, SLOT_REP2, ROLE_LEGAL_REPRESENTATIVE);
    second.email = None;
    second.extras.id_valid_until = None;
    let mut joint = loaded(
        true,
        Answers {
            custody: Some(CUSTODY_JOINT.into()),
            ..Default::default()
        },
        vec![
            complete_person(1, SLOT_REP1, ROLE_LEGAL_REPRESENTATIVE),
            second,
        ],
    );
    joint.uploads = vec![upload(1, UPLOAD_IDENTITY)];

    assert!(missing_for_contract_party(&joint, today(), Some(id(1))).is_empty());
    assert!(missing_for_contract_party(&joint, today(), None).is_empty());

    let rep2_missing = missing_for_contract_party(&joint, today(), Some(id(2)));
    assert!(
        rep2_missing.contains(&"rep2_email".to_string()),
        "{rep2_missing:?}"
    );
    assert!(
        rep2_missing.iter().all(|key| key.starts_with("rep2_")),
        "{rep2_missing:?}"
    );

    let consent_missing = missing_for_contract(&joint, today());
    assert!(
        consent_missing.contains(&"rep2_email".to_string()),
        "{consent_missing:?}"
    );
    assert!(
        consent_missing.contains(&"rep2_id_upload".to_string()),
        "{consent_missing:?}"
    );
}

#[test]
fn a_minor_one_parent_document_also_asks_the_data_of_the_parent_who_signs_it() {
    let mut first = complete_person(1, SLOT_REP1, ROLE_LEGAL_REPRESENTATIVE);
    first.login_user_ids = vec![id(9)];
    first.extras.id_valid_until = None;
    let mut second = complete_person(2, SLOT_REP2, ROLE_LEGAL_REPRESENTATIVE);
    second.email = Some("ioann.muster@example.com".into());
    let mut joint = loaded(
        true,
        Answers {
            custody: Some(CUSTODY_JOINT.into()),
            ..Default::default()
        },
        vec![first, second],
    );
    joint.uploads = vec![upload(1, UPLOAD_IDENTITY), upload(2, UPLOAD_IDENTITY)];

    assert!(missing_for_contract_party(&joint, today(), Some(id(2))).is_empty());
    let signer = form_parent_signer(&joint.representation, &[], Some(id(2)));
    assert_eq!(signer, Some(id(1)));
    assert_eq!(
        missing_for_form_parent(&joint, today(), Some(id(2)), signer),
        vec!["rep1_id_valid_until".to_string()]
    );

    joint.representation.representatives[0]
        .login_user_ids
        .clear();
    let signer = form_parent_signer(&joint.representation, &[], Some(id(2)));
    assert_eq!(signer, Some(id(2)));
    assert!(missing_for_form_parent(&joint, today(), Some(id(2)), signer).is_empty());

    joint.representation.answers.custody = Some(CUSTODY_SOLE_PARENT.into());
    assert_eq!(
        form_parent_signer(&joint.representation, &[], Some(id(2))),
        None
    );
}

#[test]
fn a_minor_intake_is_short_but_contract_details_are_still_required() {
    let mut parent = complete_person(1, SLOT_REP1, ROLE_LEGAL_REPRESENTATIVE);
    parent.date_of_birth = None;
    parent.extras = Extras {
        country: Some("DE".into()),
        citizenships: vec!["DE".into()],
        country_questions: parent.extras.country_questions.clone(),
        ..Default::default()
    };
    let mut child = loaded(
        true,
        Answers {
            custody: Some(CUSTODY_GUARDIAN.into()),
            ..Default::default()
        },
        vec![parent],
    );
    assert!(missing_for_submit(&child, today()).is_empty());
    let full = missing_for_contract(&child, today());
    for key in [
        "rep1_date_of_birth",
        "rep1_street",
        "rep1_id_document_number",
        "rep1_id_upload",
        "rep1_authority_upload",
    ] {
        assert!(full.contains(&key.to_string()), "{key}");
    }
    child.document_stage = true;
    assert_eq!(
        missing_for_submit(&child, today()),
        full,
        "an explicit document request reveals full requirements"
    );
}

fn patch(body: Value) -> PersonPatch {
    parse_person_patch(&body).unwrap_or_else(|_| panic!("refused: {body}"))
}

#[test]
fn a_person_patch_is_validated_and_names_the_changed_fields() {
    let entered = apply_person_patch(
        &Person::default(),
        &patch(json!({
            "role": " Legal_Representative ",
            "first_name": "  Ben ",
            "last_name": "Muster",
            "date_of_birth": "1984-07-09",
            "birth_country": "de",
            "citizenships": ["de", "UA", "DE"],
            "street": "Musterweg 1",
            "zip": "10115",
            "city": "Berlin",
            "country": "DE",
            "email": "Ben.Muster@Example.com",
            "phone": "+49 30 000000",
            "id_document_type": "id_card",
            "id_valid_until": "2026-10-05",
        })),
        today(),
    )
    .unwrap();
    assert_eq!(entered.name(), "Ben Muster");
    assert_eq!(entered.birth_country.as_deref(), Some("DE"));
    assert_eq!(entered.citizenships, vec!["DE", "UA"]);
    assert_eq!(entered.email.as_deref(), Some("ben.muster@example.com"));
    assert_eq!(
        entered.address_line().as_deref(),
        Some("Musterweg 1, 10115 Berlin, Deutschland")
    );
    assert_eq!(
        patch(json!({ "role": " Legal_Representative " }))
            .role
            .as_deref(),
        Some(ROLE_LEGAL_REPRESENTATIVE)
    );

    let cleared = apply_person_patch(
        &entered,
        &patch(json!({ "phone": null, "street": "", "citizenships": null, "city": "Berlin" })),
        today(),
    )
    .unwrap();
    assert_eq!(
        changed_person_fields(&entered, &cleared),
        vec!["citizenships", "street", "phone"]
    );
    assert_eq!(
        cleared.address_line().as_deref(),
        Some("10115 Berlin, Deutschland")
    );

    let refused = |body: Value| {
        apply_person_patch(&entered, &patch(body), today())
            .map(|_| ())
            .unwrap_err()
    };
    assert_eq!(refused(json!({ "last_name": " " })).field, "last_name");
    assert_eq!(
        refused(json!({ "date_of_birth": "2010-01-01" })).field,
        "date_of_birth"
    );
    assert_eq!(
        refused(json!({ "date_of_birth": "2027-01-01" })).field,
        "date_of_birth"
    );
    assert_eq!(refused(json!({ "country": "Germany" })).field, "country");
    assert_eq!(
        refused(json!({ "citizenships": ["XX"] })).field,
        "citizenships"
    );
    assert_eq!(refused(json!({ "email": "ben.muster" })).field, "email");
    assert_eq!(refused(json!({ "phone": "12" })).field, "phone");
    assert_eq!(
        refused(json!({ "id_document_type": "licence" })).field,
        "id_document_type"
    );
    assert_eq!(
        refused(json!({ "id_issued_on": "2026-10-06" })).field,
        "id_issued_on"
    );
    let expired = refused(json!({ "id_valid_until": "2026-10-04" }));
    assert_eq!(
        (expired.code, expired.field),
        ("id_document_expired", "id_valid_until")
    );

    assert!(parse_person_patch(&json!({ "mine": true })).is_err());
    assert!(parse_person_patch(&json!({ "first_name": 5 })).is_err());
    assert!(parse_person_patch(&json!({ "citizenships": "DE" })).is_err());
    assert!(parse_person_patch(&json!(["first_name"])).is_err());
}

#[test]
fn the_answers_fit_the_age_of_the_lead() {
    let adult = parse_answers_patch(
        &json!({ "has_representative": true, "under_guardianship": null }),
        false,
    )
    .unwrap_or_else(|_| panic!("refused"));
    assert_eq!(adult.has_representative, Some(Some(true)));
    assert_eq!(adult.under_guardianship, Some(None));
    assert_eq!(adult.custody, None);
    let minor = parse_answers_patch(&json!({ "custody": "Sole_Parent" }), true)
        .unwrap_or_else(|_| panic!("refused"));
    assert_eq!(minor.custody, Some(Some(CUSTODY_SOLE_PARENT.to_string())));

    assert!(parse_answers_patch(&json!({ "custody": "joint" }), false).is_err());
    assert!(parse_answers_patch(&json!({ "has_representative": true }), true).is_err());
    assert!(parse_answers_patch(&json!({ "has_representative": "yes" }), false).is_err());
    assert!(parse_answers_patch(&json!({ "custody": "both" }), true).is_err());
    assert!(parse_answers_patch(&json!({ "minor": false }), false).is_err());
}

#[test]
fn a_save_with_the_loaded_list_keeps_what_the_cabinet_changed_since() {
    let loaded = json!([
        contact(1, "Anna Muster", "mother"),
        contact(2, "Ben Muster", "father"),
    ]);
    let mut stored = loaded.clone();
    stored[0]["phone"] = json!("+49 30 111111");
    stored
        .as_array_mut()
        .unwrap()
        .push(contact(3, "Tante Muster", "aunt"));
    let mut incoming = loaded.clone();
    incoming[1]["birth_date"] = json!("1983-04-06");
    let merged = merge_with_base(Some(&stored), &loaded, incoming);
    assert_eq!(merged[0]["phone"], "+49 30 111111");
    assert_eq!(merged[1]["birth_date"], "1983-04-06");
    assert_eq!(entry_id(&merged[2]), Some(id(3)));
    let mut incoming = json!([loaded[0].clone()]);
    incoming[0]["phone"] = json!("+49 30 222222");
    let merged = merge_with_base(Some(&stored), &loaded, incoming);
    assert_eq!(merged[0]["phone"], "+49 30 222222");
    assert_eq!(
        merged
            .as_array()
            .unwrap()
            .iter()
            .filter_map(entry_id)
            .collect::<Vec<_>>(),
        vec![id(1), id(3)]
    );
}

#[test]
fn a_save_with_an_older_list_keeps_the_contacts_the_cabinet_added_to() {
    let stored = json!([
        contact(1, "Anna Muster", "mother"),
        contact(2, "Ben Muster", "parent"),
        contact(3, "Tante Muster", "aunt"),
    ]);
    let incoming = json!([contact(1, "Anna Muster", "mother")]);
    let merged = merge_represented_contacts(Some(&stored), &[id(1), id(2)], incoming.clone());
    assert_eq!(
        merged
            .as_array()
            .unwrap()
            .iter()
            .filter_map(entry_id)
            .collect::<Vec<_>>(),
        vec![id(1), id(2)]
    );
    assert_eq!(
        merge_represented_contacts(Some(&stored), &[], incoming.clone()),
        incoming
    );
    assert_eq!(
        merge_represented_contacts(Some(&json!("broken")), &[id(2)], incoming.clone()),
        incoming
    );
}

#[test]
fn a_parent_who_pays_is_the_same_person_as_the_representative() {
    let parent = complete_person(1, SLOT_REP1, ROLE_LEGAL_REPRESENTATIVE);
    let minor = Representation {
        minor: true,
        answers: Answers::default(),
        representatives: vec![parent.clone()],
    };
    let payer = |email: Option<&str>, last_name: &str| lead_payer::Declaration {
        payer_kind: lead_payer::PAYER_KIND_THIRD_PARTY.into(),
        payer_type: Some(lead_payer::PAYER_TYPE_PERSON.into()),
        first_name: Some("anna".into()),
        last_name: Some(last_name.into()),
        date_of_birth: NaiveDate::from_ymd_opt(1985, 3, 2),
        email: email.map(str::to_string),
        ..Default::default()
    };
    assert_eq!(
        payer_same_person(
            &minor,
            Some(&payer(Some(" Anna.Muster@example.com "), "Zahler"))
        ),
        Some(id(1))
    );
    assert_eq!(
        payer_same_person(&minor, Some(&payer(Some("other@example.com"), "Muster"))),
        None
    );
    assert_eq!(
        payer_same_person(&minor, Some(&payer(None, "MUSTER"))),
        Some(id(1))
    );
    assert_eq!(
        payer_same_person(&minor, Some(&payer(None, "Zahler"))),
        None
    );
    let without_custody = Representation {
        representatives: vec![Representative {
            slot: None,
            ..parent.clone()
        }],
        ..minor.clone()
    };
    assert_eq!(
        payer_same_person(
            &without_custody,
            Some(&payer(Some("anna.muster@example.com"), "Muster"))
        ),
        None
    );
    let declared = lead_payer::Declaration {
        payer_kind: lead_payer::PAYER_KIND_REPRESENTATIVE.into(),
        payer_representative_id: Some(id(1)),
        ..Default::default()
    };
    assert_eq!(payer_same_person(&minor, Some(&declared)), Some(id(1)));
    assert_eq!(payer_same_person(&without_custody, Some(&declared)), None);
    let company = lead_payer::Declaration {
        payer_type: Some("company".into()),
        ..payer(Some("anna.muster@example.com"), "Muster")
    };
    assert_eq!(payer_same_person(&minor, Some(&company)), None);
    let own = lead_payer::Declaration {
        payer_kind: lead_payer::PAYER_KIND_SELF.into(),
        ..payer(Some("anna.muster@example.com"), "Muster")
    };
    assert_eq!(payer_same_person(&minor, Some(&own)), None);
    assert_eq!(payer_same_person(&minor, None), None);
    let adult = Representation {
        minor: false,
        ..minor
    };
    assert_eq!(
        payer_same_person(
            &adult,
            Some(&payer(Some("anna.muster@example.com"), "Muster"))
        ),
        None
    );
}

#[test]
fn a_paying_parent_is_named_as_the_representative_never_as_a_third_party() {
    let mother = complete_person(1, SLOT_REP1, ROLE_LEGAL_REPRESENTATIVE);
    let father = Representative {
        id: id(2),
        slot: Some(SLOT_REP2),
        first_name: "Ben".into(),
        email: Some("ben.muster@example.com".into()),
        ..complete_person(2, SLOT_REP2, ROLE_LEGAL_REPRESENTATIVE)
    };
    let minor = Representation {
        minor: true,
        answers: Answers::default(),
        representatives: vec![mother, father],
    };
    let representative = |n: u8| lead_payer::Declaration {
        payer_kind: lead_payer::PAYER_KIND_REPRESENTATIVE.into(),
        payer_representative_id: Some(id(n)),
        ..Default::default()
    };
    assert_eq!(
        payer_same_person(&minor, Some(&representative(2))),
        Some(id(2))
    );
    assert_eq!(payer_same_person(&minor, Some(&representative(9))), None);

    let mut named = lead_payer::Declaration {
        payer_kind: lead_payer::PAYER_KIND_THIRD_PARTY.into(),
        payer_type: Some(lead_payer::PAYER_TYPE_PERSON.into()),
        first_name: Some("Anna".into()),
        last_name: Some("Muster".into()),
        email: Some("anna.muster@example.com".into()),
        citizenships: vec!["DE".into()],
        relationship_kind: Some("parent".into()),
        invoice_to: Some(lead_payer::INVOICE_TO_PAYER.into()),
        ..Default::default()
    };
    lead_payer::fit_to_representation(&mut named, &minor, None).unwrap();
    assert!(named.is_representative());
    assert!(!named.is_third_party());
    assert_eq!(named.payer_representative_id, Some(id(1)));
    assert_eq!(named.first_name, None);
    assert!(named.citizenships.is_empty());
    assert_eq!(named.relationship_kind, None);
    assert_eq!(named.invoice_to, None);
    let shown = named.with_representative(&minor);
    assert_eq!(shown.payer_name().as_deref(), Some("Anna Muster"));
    assert_eq!(shown.date_of_birth, NaiveDate::from_ymd_opt(1985, 3, 2));
    assert_eq!(shown.street.as_deref(), Some("Musterweg 1"));
    assert_eq!(shown.zip.as_deref(), Some("10115"));
    assert_eq!(shown.city.as_deref(), Some("Berlin"));
    assert_eq!(shown.country.as_deref(), Some("DE"));
    assert_eq!(shown.citizenships, ["DE"]);
    let record = named.representative_payer_record(&minor, None).unwrap();
    assert_eq!(record.contact_name.as_deref(), Some("Anna Muster"));
    assert_eq!(record.payer_role.as_deref(), Some("contracting_party"));
    assert_eq!(record.address_city.as_deref(), Some("Berlin"));
    assert!(named.order_payer_record(None, None).is_none());

    let mut own = lead_payer::Declaration {
        payer_kind: lead_payer::PAYER_KIND_SELF.into(),
        ..Default::default()
    };
    assert_eq!(
        lead_payer::fit_to_representation(&mut own, &minor, None),
        Err("payer_self_minor")
    );
    assert_eq!(
        lead_payer::fit_to_representation(&mut representative(9), &minor, None),
        Err("payer_representative_invalid")
    );
    let adult = Representation {
        minor: false,
        ..minor.clone()
    };
    assert_eq!(
        lead_payer::fit_to_representation(&mut representative(1), &adult, None),
        Err("payer_representative_not_minor")
    );
    assert!(lead_payer::fit_to_representation(&mut own, &adult, None).is_ok());
    let mut aunt = lead_payer::Declaration {
        payer_kind: lead_payer::PAYER_KIND_THIRD_PARTY.into(),
        payer_type: Some(lead_payer::PAYER_TYPE_PERSON.into()),
        first_name: Some("Erika".into()),
        last_name: Some("Zahler".into()),
        email: Some("erika@example.com".into()),
        ..Default::default()
    };
    lead_payer::fit_to_representation(&mut aunt, &minor, None).unwrap();
    assert!(aunt.is_third_party());
}

#[test]
fn a_staff_save_of_a_representatives_details_writes_only_staff_changes() {
    let patch = staff_details_patch(&json!({
        "values": {
            "street": "Neue Str. 2",
            "city": "Berlin",
            "zip": "",
            "citizenships": ["UA"],
            "birth_place": "Kyiv",
        },
        "base": {
            "street": "Musterweg 1",
            "city": "Berlin",
            "zip": null,
            "citizenships": ["UA"],
            "birth_place": "Lviv",
        },
    }))
    .unwrap();
    assert_eq!(patch.text("street"), Some("Neue Str. 2"));
    assert_eq!(patch.text("birth_place"), Some("Kyiv"));
    assert_eq!(patch.text("city"), None);
    assert_eq!(patch.text("zip"), None);
    assert_eq!(patch.citizenships, None);
    assert!(patch.sends_address());
    let all = staff_details_patch(&json!({ "values": { "country": "de" } })).unwrap();
    assert_eq!(all.text("country"), Some("de"));
    for key in ["email", "phone", "id_document_number"] {
        assert!(
            staff_details_patch(&json!({ "values": { key: "x" } })).is_err(),
            "{key}"
        );
    }
    assert!(staff_details_patch(&json!({ "values": {}, "other": 1 })).is_err());
    let person = Person {
        last_name: Some("Muster".into()),
        ..Person::default()
    };
    let today = NaiveDate::from_ymd_opt(2026, 10, 24).unwrap();
    let country = staff_details_patch(&json!({ "values": { "country": "XX" } })).unwrap();
    assert_eq!(
        apply_person_patch(&person, &country, today)
            .unwrap_err()
            .field,
        "country"
    );
    let city = staff_details_patch(&json!({ "values": { "city": "y".repeat(121) } })).unwrap();
    assert_eq!(
        apply_person_patch(&person, &city, today).unwrap_err().field,
        "city"
    );
}

#[test]
fn the_subject_of_a_representative_round_trips() {
    let subject = subject_of(id(7));
    assert_eq!(subject, format!("representative:{}", id(7)));
    assert_eq!(subject_representative(&subject), Some(id(7)));
    assert_eq!(subject_representative("representative:someone"), None);
    assert_eq!(subject_representative("payer"), None);
}

#[test]
fn an_address_the_cabinet_wrote_is_not_staffs() {
    assert!(cabinet_wrote_email(
        Some(" Mother@Example.com "),
        Some("mother@example.com")
    ));
    assert!(!cabinet_wrote_email(
        Some("other@example.com"),
        Some("mother@example.com")
    ));
    assert!(!cabinet_wrote_email(Some("mother@example.com"), None));
    assert!(!cabinet_wrote_email(None, None));
    assert!(!cabinet_wrote_email(Some(" "), Some("")));

    let mut parent = complete_person(1, SLOT_REP1, ROLE_LEGAL_REPRESENTATIVE);
    parent.login_user_ids.clear();
    parent.extras.contact_origin = ORIGIN_STAFF.into();
    parent.email = Some("mother@example.com".into());
    parent.extras.cabinet_email = None;
    assert!(parent.email_set_by_staff());
    assert!(!parent.email_set_by_cabinet());
    parent.extras.cabinet_email = Some("mother@example.com".into());
    assert!(!parent.email_set_by_staff());
    assert!(parent.email_set_by_cabinet());
    parent.email = Some("staff-checked@example.com".into());
    assert!(parent.email_set_by_staff());
    assert!(!parent.email_set_by_cabinet());
}

#[test]
fn an_added_twin_of_a_stored_contact_is_merged_into_it() {
    let mut mother = contact(1, "Petra Muster", "mother");
    mother["email"] = Value::Null;
    let stored = json!([mother.clone(), contact(2, "Ivan Muster", "father")]);
    let mut again = contact(3, "petra  Muster", "mother");
    again["email"] = json!("petra@example.com");
    let other_birth = {
        let mut entry = contact(4, "Ivan Muster", "father");
        entry["birth_date"] = json!("1990-01-01");
        entry
    };
    let merged = drop_added_duplicates(
        Some(&stored),
        json!([
            mother,
            contact(2, "Ivan Muster", "father"),
            again,
            other_birth
        ]),
    );
    let ids = merged
        .as_array()
        .unwrap()
        .iter()
        .filter_map(entry_id)
        .collect::<Vec<_>>();
    assert_eq!(ids, vec![id(1), id(2), id(4)]);
    assert_eq!(merged[0]["email"], "petra@example.com");
    let twice = json!([
        contact(1, "Petra Muster", "mother"),
        contact(5, "Petra Muster", "mother")
    ]);
    assert_eq!(drop_added_duplicates(Some(&twice), twice.clone()), twice);
}

#[test]
fn reused_other_request_copy_is_emitted_locked_and_satisfies_upload_check() {
    let user_id = Uuid::new_v4();
    let mut parent = complete_person(1, SLOT_REP1, ROLE_LEGAL_REPRESENTATIVE);
    parent.login_user_ids = vec![user_id];
    let mut child = loaded(
        true,
        Answers {
            custody: Some(CUSTODY_SOLE_PARENT.into()),
            ..Default::default()
        },
        vec![parent],
    );
    child.document_stage = true;
    assert!(
        missing_for_submit(&child, today()).contains(&"rep1_id_upload".to_string()),
        "{:?}",
        missing_for_submit(&child, today())
    );

    let uploaded_at = DateTime::parse_from_rfc3339("2026-12-07T10:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let reused_doc = Upload {
        uploaded_at: Some(uploaded_at),
        uploaded_by: Some(user_id),
        reviewed: false,
        locked: true,
        from_other_request: true,
        ..upload(1, UPLOAD_IDENTITY)
    };
    child.uploads = vec![reused_doc.clone()];

    assert!(child.has_upload(id(1), UPLOAD_IDENTITY));
    assert!(
        !missing_for_submit(&child, today()).contains(&"rep1_id_upload".to_string()),
        "{:?}",
        missing_for_submit(&child, today())
    );
    assert!(!child.minor_representatives_identified());
    assert_eq!(updated_at(&child, &json!({})), None);

    let portal = portal_payload(&child, user_id);
    let copy = &portal["representatives"][0]["identity_documents"][0];
    assert_eq!(copy["from_other_request"], json!(true), "{portal}");
    assert_eq!(copy["can_delete"], json!(false), "{portal}");
    assert_eq!(copy["uploaded_by_me"], json!(true), "{portal}");
    assert_eq!(copy["reviewed"], json!(false), "{portal}");
    assert!(copy.get("from_patient_record").is_none(), "{copy}");
    assert!(copy.get("from_earlier_request").is_none(), "{copy}");

    let staff = staff_payload(&child);
    let staff_copy = &staff["representatives"][0]["identity_documents"][0];
    assert_eq!(staff_copy["from_other_request"], json!(true), "{staff}");
    assert_eq!(staff_copy["reviewed"], json!(false), "{staff}");

    child.uploads = vec![Upload {
        reviewed: true,
        ..reused_doc
    }];
    assert!(child.minor_representatives_identified());

    child.uploads = vec![upload(1, UPLOAD_IDENTITY)];
    let direct = &portal_payload(&child, user_id)["representatives"][0]["identity_documents"][0];
    assert!(direct.get("from_other_request").is_none(), "{direct}");
}

#[test]
fn min_reused_upload_time_blocks_pre_refusal_and_expired_copies() {
    let on = NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();
    let entered = DateTime::parse_from_rfc3339("2026-12-07T09:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let valid_future = NaiveDate::from_ymd_opt(2030, 1, 1);
    let expired = NaiveDate::from_ymd_opt(2026, 12, 6);

    assert_eq!(min_reused_upload_time(None, true, expired, on), None);
    assert_eq!(
        min_reused_upload_time(Some(entered), false, valid_future, on),
        None
    );
    assert_eq!(
        min_reused_upload_time(Some(entered), false, Some(on), on),
        None
    );
    assert_eq!(
        min_reused_upload_time(Some(entered), true, valid_future, on),
        Some(entered)
    );
    assert_eq!(
        min_reused_upload_time(Some(entered), false, expired, on),
        Some(entered)
    );
}
