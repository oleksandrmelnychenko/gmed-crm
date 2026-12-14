use super::*;

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 10, 6).unwrap()
}

fn person_payer() -> Declaration {
    Declaration {
        payer_kind: lead_payer::PAYER_KIND_THIRD_PARTY.to_string(),
        payer_type: Some("person".into()),
        first_name: Some("Viktor".into()),
        last_name: Some("Zahler".into()),
        date_of_birth: NaiveDate::from_ymd_opt(1970, 5, 1),
        country: Some("AT".into()),
        citizenships: vec!["AT".into()],
        relationship_kind: Some("friend".into()),
        email: Some("viktor.zahler@example.com".into()),
        ..Declaration::default()
    }
}

fn patch(body: Value) -> Map<String, Value> {
    body.as_object().cloned().unwrap()
}

#[test]
fn invitation_requires_the_current_consent_to_be_in_the_submitted_request() {
    let at = Utc::now();
    let mut payer = person_payer();
    payer.contact_consent_at = Some(at);
    let mut context = LeadContext {
        patient_name: "Synthetic Patient".into(),
        primary_language: None,
        converted: false,
        open: true,
        request_submitted_at: Some(at - Duration::minutes(1)),
        staff_fills: false,
        contact_consent_by_staff: false,
        declaration: Some(payer),
        organisation_mask: OrganisationMask::default(),
        loaded: lead_representatives::Loaded::default(),
        statement: None,
        uploads: Vec::new(),
        identity_on_file: false,
        register_extract_on_file: false,
        funds_proof_on_file: false,
    };
    assert_eq!(context.blocked_reason(), Some("request_not_submitted"));
    context.request_submitted_at = Some(at);
    assert_eq!(context.blocked_reason(), None);
    context.declaration.as_mut().unwrap().contact_consent_at = None;
    assert_eq!(context.blocked_reason(), Some("contact_consent_missing"));

    context.declaration.as_mut().unwrap().contact_consent_at = Some(at);
    context.request_submitted_at = None;
    assert_eq!(context.blocked_reason(), Some("request_not_submitted"));
    context.staff_fills = true;
    assert_eq!(context.blocked_reason(), None);
    context.declaration.as_mut().unwrap().email = None;
    assert_eq!(context.blocked_reason(), Some("payer_email_missing"));
    assert!(staff_fill_mode(None) && staff_fill_mode(Some("staff")));
    assert!(!staff_fill_mode(Some("patient")));
}

#[test]
fn secrets_are_random_hex_and_codes_six_digits() {
    let (first, second) = (new_secret(), new_secret());
    assert!(is_secret(&first) && is_secret(&second));
    assert_ne!(first, second);
    assert!(!is_secret(&first.to_uppercase()));
    assert!(!is_secret(&first[..63]));
    let code = new_code();
    assert_eq!(code.len(), 6);
    assert!(code.bytes().all(|byte| byte.is_ascii_digit()));
    let link = Uuid::new_v4();
    assert_ne!(
        code_hash(link, "123456"),
        code_hash(Uuid::new_v4(), "123456")
    );
    assert!(same_hash(
        &code_hash(link, "123456"),
        &code_hash(link, "123456")
    ));
    assert!(!same_hash(
        &code_hash(link, "123456"),
        &code_hash(link, "123457")
    ));
}

#[test]
fn the_code_email_takes_only_a_language_the_page_offers() {
    assert_eq!(
        page_language(br#"{"language":"ru"}"#).as_deref(),
        Some("ru")
    );
    assert_eq!(
        page_language(br#"{"language":" en "}"#).as_deref(),
        Some("en")
    );
    let refused: [&[u8]; 8] = [
        b"",
        b"{}",
        br#"{"language":null}"#,
        br#"{"language":"uk"}"#,
        br#"{"language":"fr"}"#,
        br#"{"language":7}"#,
        b"[]",
        b"not json",
    ];
    for body in refused {
        assert_eq!(page_language(body), None);
    }
}

#[test]
fn the_address_is_masked_and_amounts_are_hundredths() {
    assert_eq!(mask_email("viktor.zahler@example.com"), "v***r@example.com");
    assert_eq!(mask_email("v@example.com"), "v***@example.com");
    assert_eq!(parse_cents("12000", MAX_TOTAL_CENTS), Some(1_200_000));
    assert_eq!(parse_cents("12000,5", MAX_TOTAL_CENTS), Some(1_200_050));
    assert_eq!(parse_cents("33.33", FULL_SHARE), Some(3333));
    assert_eq!(parse_cents("1.234", MAX_TOTAL_CENTS), None);
    assert_eq!(parse_cents("-1", MAX_TOTAL_CENTS), None);
    assert_eq!(parse_cents("100.01", FULL_SHARE), None);
    assert_eq!(cents_of(&json!(25.5), FULL_SHARE), Some(2550));
    assert_eq!(cents_text(1_200_000), "12000.00");
    assert_eq!(share_value(3333), json!(33.33));
}

#[test]
fn the_answers_patch_validates_each_key_and_clears_what_depends() {
    let stored = Answers::default();
    let next = apply_answers_patch(
        &stored,
        &patch(json!({
            "salutation": "MR",
            "citizenships": ["at", "DE", "AT"],
            "funds_sources": ["savings", "employment"],
            "pep_self": false,
            "pep_self_details": "stray",
            "high_risk_country": true,
            "high_risk_country_code": "ir",
            "id_valid_until": "2030-01-01"
        })),
        false,
        today(),
    )
    .unwrap();
    assert_eq!(next.salutation.as_deref(), Some("mr"));
    assert_eq!(next.citizenships, ["AT", "DE"]);
    assert_eq!(next.funds_sources, ["employment", "savings"], "form order");
    assert!(next.pep_self_details.is_none());
    assert_eq!(next.high_risk_country_code.as_deref(), Some("IR"));
    for (body, field) in [
        (json!({ "salutation": "dr" }), "salutation"),
        (json!({ "country": "Austria" }), "country"),
        (json!({ "date_of_birth": "2999-01-01" }), "date_of_birth"),
        (json!({ "funds_sources": ["lottery"] }), "funds_sources"),
        (json!({ "pep_self": "yes" }), "pep_self"),
        (json!({ "first_name": "x".repeat(101) }), "first_name"),
        (
            json!({ "relationship_kind": "neighbour" }),
            "relationship_kind",
        ),
    ] {
        let error = apply_answers_patch(&stored, &patch(body), false, today()).unwrap_err();
        assert_eq!(error.field, field);
        assert_eq!(error.code, "invalid_field");
    }
    let expired = apply_answers_patch(
        &stored,
        &patch(json!({ "id_valid_until": "2026-10-05" })),
        false,
        today(),
    )
    .unwrap_err();
    assert_eq!(expired.code, "id_document_expired");
    let stored_expired = apply_answers_patch_with(
        &stored,
        &patch(json!({ "id_valid_until": "2026-10-05" })),
        false,
        today(),
        true,
    )
    .unwrap();
    assert_eq!(
        stored_expired.id_valid_until,
        NaiveDate::from_ymd_opt(2026, 10, 5)
    );
}

#[test]
fn a_new_payer_phone_follows_the_phone_rule() {
    let stored = Answers::default();
    for phone in ["call me", "12345", "+43 1 23"] {
        let error = apply_answers_patch(&stored, &patch(json!({ "phone": phone })), false, today())
            .unwrap_err();
        assert_eq!((error.code, error.field), ("payer_phone_invalid", "phone"));
    }
    let next = apply_answers_patch(
        &stored,
        &patch(json!({ "phone": "+43 (1) 234-567" })),
        false,
        today(),
    )
    .unwrap();
    assert_eq!(next.phone.as_deref(), Some("+43 (1) 234-567"));
    let older = Answers {
        phone: Some("12345".into()),
        ..Answers::default()
    };
    let kept =
        apply_answers_patch(&older, &patch(json!({ "phone": "12345" })), false, today()).unwrap();
    assert_eq!(kept.phone.as_deref(), Some("12345"));
    let cleared =
        apply_answers_patch(&older, &patch(json!({ "phone": "" })), false, today()).unwrap();
    assert_eq!(cleared.phone, None);
}

#[test]
fn an_organisation_states_its_own_sources_of_funds() {
    let stored = Answers::default();
    let next = apply_answers_patch(
        &stored,
        &patch(json!({ "funds_sources": ["loan", "other", "business_revenue"] })),
        true,
        today(),
    )
    .unwrap();
    assert_eq!(
        next.funds_sources,
        ["business_revenue", "loan", "other"],
        "form order"
    );
    for (sources, organisation) in [
        (json!(["employment"]), true),
        (json!(["inheritance_gift", "equity"]), true),
        (json!(["equity"]), false),
        (json!(["donation"]), false),
    ] {
        let error = apply_answers_patch(
            &stored,
            &patch(json!({ "funds_sources": sources })),
            organisation,
            today(),
        )
        .unwrap_err();
        assert_eq!(
            (error.code, error.field),
            ("invalid_field", "funds_sources")
        );
    }
    assert_eq!(funds_source_options(true), ORGANISATION_FUNDS_SOURCES);
    assert_eq!(funds_source_options(false), lead_payer::SOURCE_OF_FUNDS);
}

#[test]
fn beneficial_owners_need_names_and_shares_up_to_a_hundred_percent() {
    let owner = |share: Value| json!({ "first_name": "Anna", "last_name": "Muster", "country": "de", "share_percent": share });
    let owners = owners_of(&json!([owner(json!(60)), owner(json!("40.00"))]), today()).unwrap();
    assert_eq!(owners.len(), 2);
    assert_eq!(owners[0].country.as_deref(), Some("DE"));
    assert_eq!(owners[1].share_cents, 4000);
    for invalid in [
        json!([owner(json!(60)), owner(json!(40.01))]),
        json!([owner(json!(0))]),
        json!([owner(json!(12.345))]),
        json!([{ "first_name": "Anna", "share_percent": 10 }]),
        json!([{ "first_name": "Anna", "last_name": "Muster", "share_percent": 10, "email": "x" }]),
        Value::Array((0..11).map(|_| owner(json!(1))).collect()),
    ] {
        assert_eq!(
            owners_of(&invalid, today()).unwrap_err().field,
            "beneficial_owners"
        );
    }
    let cleared = apply_answers_patch(
        &Answers {
            beneficial_owners: owners,
            ..Answers::default()
        },
        &patch(json!({ "beneficial_owners_none": true })),
        true,
        today(),
    )
    .unwrap();
    assert!(cleared.beneficial_owners.is_empty());
}

#[test]
fn the_patch_takes_only_the_keys_of_the_payer_type_and_writer() {
    let person = PatchScope {
        organisation: false,
        cabinet: false,
    };
    let refused =
        |body: Value, scope: PatchScope| split_patch(body.to_string().as_bytes(), scope).is_err();
    assert!(refused(
        json!({ "organisation_name": "Beispiel GmbH" }),
        person
    ));
    assert!(refused(json!({ "invoice_to": "payer" }), person));
    assert!(refused(json!({ "email": "x@example.com" }), person));
    let (answers, route) = split_patch(
        json!({ "first_name": "Viktor", "payment_method": "card" })
            .to_string()
            .as_bytes(),
        person,
    )
    .unwrap();
    assert!(answers.contains_key("first_name"));
    assert!(route.contains_key("payment_method"));
    let organisation = PatchScope {
        organisation: true,
        cabinet: false,
    };
    assert!(refused(json!({ "first_name": "Viktor" }), organisation));
    let cabinet = PatchScope {
        organisation: false,
        cabinet: true,
    };
    assert!(refused(json!({ "first_name": "Anna" }), cabinet));
    assert!(refused(json!({ "payment_method": "card" }), cabinet));
    assert!(!refused(
        json!({ "occupation": "Lehrerin", "pep_self": false }),
        cabinet
    ));
}

#[test]
fn the_link_takes_what_the_lead_entered_about_the_payer_as_defaults() {
    let declaration = Declaration {
        place_of_birth: Some("Graz".into()),
        street: Some("Ringstraße 9".into()),
        zip: Some("1010".into()),
        city: Some("Wien".into()),
        phone: Some("+43 1 000000".into()),
        relationship_kind: Some("other".into()),
        relationship: Some("Onkel".into()),
        ..person_payer()
    };
    let stored = Answers {
        first_name: Some("Viktor Paul".into()),
        ..Answers::default()
    };
    let none = OrganisationMask::default();
    let answers = effective_answers(&stored, &declaration, None, &none);
    assert_eq!(answers.first_name.as_deref(), Some("Viktor Paul"));
    assert_eq!(answers.last_name.as_deref(), Some("Zahler"));
    assert_eq!(answers.relationship_kind.as_deref(), Some("other"));
    assert_eq!(answers.relationship.as_deref(), Some("Onkel"));
    assert_eq!(answers.date_of_birth, NaiveDate::from_ymd_opt(1970, 5, 1));
    assert_eq!(answers.citizenships, ["AT"]);
    assert_eq!(
        (
            answers.street.as_deref(),
            answers.zip.as_deref(),
            answers.city.as_deref(),
            answers.country.as_deref(),
            answers.phone.as_deref()
        ),
        (
            Some("Ringstraße 9"),
            Some("1010"),
            Some("Wien"),
            Some("AT"),
            Some("+43 1 000000")
        )
    );
    assert_eq!(answers.birth_place, None);
    assert_eq!(answers.id_document_number, None);
    let stated = Answers {
        date_of_birth: NaiveDate::from_ymd_opt(1962, 4, 12),
        citizenships: vec!["DE".into()],
        street: Some("Zahlerstraße 5".into()),
        ..Answers::default()
    };
    let answers = effective_answers(&stated, &declaration, None, &none);
    assert_eq!(answers.date_of_birth, NaiveDate::from_ymd_opt(1962, 4, 12));
    assert_eq!(answers.citizenships, ["DE"]);
    assert_eq!(answers.street.as_deref(), Some("Zahlerstraße 5"));
    assert_eq!(answers.first_name.as_deref(), Some("Viktor"));
    let adopted = Declaration {
        identity_adopted_at: Some(Utc::now()),
        ..declaration.clone()
    };
    let answers = effective_answers(&Answers::default(), &adopted, None, &none);
    assert_eq!(answers.first_name.as_deref(), Some("Viktor"));
    assert_eq!(answers.date_of_birth, None);
    assert!(answers.citizenships.is_empty());
    assert_eq!((&answers.street, &answers.phone), (&None, &None));
    let company = Declaration {
        payer_type: Some("company".into()),
        organisation_name: Some("Beispiel GmbH".into()),
        first_name: None,
        last_name: None,
        ..declaration.clone()
    };
    let mask = OrganisationMask {
        legal_form: Some("GmbH".into()),
        register_number: Some("HRB 12345".into()),
        contact_name: Some("Anna Maria Muster".into()),
        payment_reason: Some("Der Arbeitgeber übernimmt die Kosten.".into()),
    };
    let answers = effective_answers(&Answers::default(), &company, None, &mask);
    assert_eq!(answers.organisation_name.as_deref(), Some("Beispiel GmbH"));
    assert_eq!(answers.legal_form.as_deref(), Some("GmbH"));
    assert_eq!(
        answers.payment_reason.as_deref(),
        Some("Der Arbeitgeber übernimmt die Kosten.")
    );
    assert_eq!(answers.register_number.as_deref(), Some("HRB 12345"));
    assert_eq!(
        answers.representative_first_name.as_deref(),
        Some("Anna Maria")
    );
    assert_eq!(answers.representative_last_name.as_deref(), Some("Muster"));
    assert_eq!(answers.street.as_deref(), Some("Ringstraße 9"));
    assert_eq!(answers.date_of_birth, None, "a person's data only");
    assert!(answers.citizenships.is_empty());
    assert_eq!(split_name(" Muster "), (None, Some("Muster".into())));
    assert_eq!(split_name("  "), (None, None));
    let long = Declaration {
        last_name: Some("Z".repeat(101)),
        ..person_payer()
    };
    assert!(
        effective_answers(
            &Answers::default(),
            &long,
            None,
            &OrganisationMask::default()
        )
        .last_name
        .is_none()
    );
}

#[test]
fn an_emptied_default_is_not_offered_again() {
    let declaration = Declaration {
        street: Some("Zahlerweg 3".into()),
        zip: Some("1010".into()),
        ..person_payer()
    };
    let none = OrganisationMask::default();
    let emptied = apply_answers_patch(
        &Answers::default(),
        &patch(json!({ "street": "", "first_name": "", "citizenships": [] })),
        false,
        today(),
    )
    .unwrap();
    assert_eq!(emptied.cleared, ["citizenships", "first_name", "street"]);
    let answers = effective_answers(&emptied, &declaration, None, &none);
    assert_eq!((&answers.street, &answers.first_name), (&None, &None));
    assert!(answers.citizenships.is_empty());
    assert_eq!(answers.zip.as_deref(), Some("1010"));
    assert_eq!(answers.last_name.as_deref(), Some("Zahler"));
    let required = Requirements {
        privacy_acknowledged: true,
        payer_type: "person",
        id_uploaded: true,
        register_extract: false,
        funds_required: false,
        funds_proof_required: false,
        funds_proof_uploaded: false,
        payment_route: None,
        organisation_follow_up: false,
        today: today(),
    };
    let missing = missing_for_submit(&answers, &required);
    assert!(missing.contains(&"street") && missing.contains(&"first_name"));
    let given = apply_answers_patch(
        &emptied,
        &patch(json!({ "street": "Neue Gasse 1" })),
        false,
        today(),
    )
    .unwrap();
    assert_eq!(given.cleared, ["citizenships", "first_name"]);
    assert_eq!(
        effective_answers(&given, &declaration, None, &none)
            .street
            .as_deref(),
        Some("Neue Gasse 1")
    );
    let other = apply_answers_patch(
        &Answers::default(),
        &patch(json!({ "birth_place": "" })),
        false,
        today(),
    )
    .unwrap();
    assert!(other.cleared.is_empty());
    let company = Declaration {
        payer_type: Some("company".into()),
        organisation_name: Some("Beispiel GmbH".into()),
        ..person_payer()
    };
    let mask = OrganisationMask {
        legal_form: Some("GmbH".into()),
        ..OrganisationMask::default()
    };
    let emptied = apply_answers_patch(
        &Answers::default(),
        &patch(json!({ "legal_form": "" })),
        true,
        today(),
    )
    .unwrap();
    assert_eq!(
        effective_answers(&emptied, &company, None, &mask).legal_form,
        None
    );
}

#[test]
fn the_check_level_follows_the_enhanced_check() {
    use crate::routes::lead_enhanced_check::{Screening, Subjects, evaluate};

    assert_eq!(check_level(&EnhancedCheck::default()), (1, vec![]));
    let russia = evaluate(&Subjects {
        patient_citizenships: vec!["RU".into()],
        payer_residence: vec!["RU".into()],
        ..Subjects::default()
    });
    assert_eq!(check_level(&russia), (1, vec![]), "the high-risk list");
    let payer = evaluate(&Subjects {
        payer_residence: vec!["AT".into(), "IR".into()],
        ..Subjects::default()
    });
    assert_eq!(check_level(&payer), (2, vec!["payer_residence_blacklist"]));
    let patient = evaluate(&Subjects {
        patient_citizenships: vec!["KP".into()],
        ..Subjects::default()
    });
    assert_eq!(
        check_level(&patient),
        (2, vec!["patient_citizenship_blacklist"])
    );
    let pending = evaluate(&Subjects {
        payer_screening: Screening::ReviewPending,
        review_pending: true,
        ..Subjects::default()
    });
    assert_eq!(check_level(&pending), (1, vec!["sanctions_review_pending"]));
}

#[test]
fn a_pep_cash_and_a_high_total_leave_the_proof_of_funds_optional() {
    let declaration = Declaration {
        payment_method: Some("cash".into()),
        ..person_payer()
    };
    let answers = Answers {
        country: Some("AT".into()),
        citizenships: vec!["AT".into()],
        pep_self: Some(true),
        pep_related: Some(true),
        high_risk_country: Some(true),
        ..effective_answers(
            &Answers::default(),
            &declaration,
            None,
            &OrganisationMask::default(),
        )
    };
    let required = |level: u8| Requirements {
        privacy_acknowledged: true,
        payer_type: "person",
        id_uploaded: true,
        register_extract: false,
        funds_required: level == 2,
        funds_proof_required: level == 2,
        funds_proof_uploaded: false,
        payment_route: None,
        organisation_follow_up: false,
        today: today(),
    };
    let (level, reasons) = check_level(&EnhancedCheck::default());
    assert_eq!((level, reasons), (1, vec![]));
    assert!(!missing_for_submit(&answers, &required(level)).contains(&"funds_proof_upload"));
    assert!(missing_for_submit(&answers, &required(2)).contains(&"funds_proof_upload"));
    for key in ["high_risk_country", "high_risk_country_code"] {
        assert!(!missing_for_submit(&answers, &required(2)).contains(&key));
        assert!(!missing_for_submit(&Answers::default(), &required(1)).contains(&key));
    }
    assert!(!missing_for_submit(&answers, &required(1)).contains(&"funds_sources"));
    assert!(missing_for_submit(&answers, &required(2)).contains(&"funds_sources"));
    assert!(answers.occupation.is_none());
    assert!(!missing_for_submit(&answers, &required(1)).contains(&"occupation"));
    assert!(missing_for_submit(&answers, &required(2)).contains(&"occupation"));
}

#[test]
fn the_missing_list_follows_the_form_order() {
    let declaration = Declaration {
        date_of_birth: None,
        citizenships: Vec::new(),
        country: None,
        ..person_payer()
    };
    let answers = effective_answers(
        &Answers::default(),
        &declaration,
        None,
        &OrganisationMask::default(),
    );
    let required = Requirements {
        privacy_acknowledged: false,
        payer_type: "person",
        id_uploaded: false,
        register_extract: false,
        funds_required: true,
        funds_proof_required: true,
        funds_proof_uploaded: false,
        payment_route: Some(&declaration),
        organisation_follow_up: false,
        today: today(),
    };
    assert_eq!(
        missing_for_submit(&answers, &required),
        [
            "privacy_ack",
            "date_of_birth",
            "birth_place",
            "birth_country",
            "citizenships",
            "street",
            "zip",
            "city",
            "country",
            "id_document_type",
            "id_document_number",
            "id_issuing_authority",
            "id_issuing_country",
            "id_valid_until",
            "id_document_upload",
            "occupation",
            "funds_sources",
            "funds_proof_upload",
            "payment_method",
            "via_third_party",
            "pep_self",
            "pep_related",
            "sanctions_links",
        ]
    );
    let company = Declaration {
        payer_type: Some("company".into()),
        organisation_name: Some("Beispiel GmbH".into()),
        first_name: None,
        last_name: None,
        date_of_birth: None,
        citizenships: Vec::new(),
        country: None,
        ..person_payer()
    };
    let answers = effective_answers(
        &Answers::default(),
        &company,
        None,
        &OrganisationMask::default(),
    );
    let required = Requirements {
        privacy_acknowledged: true,
        payer_type: "company",
        id_uploaded: true,
        register_extract: false,
        funds_required: false,
        funds_proof_required: false,
        funds_proof_uploaded: false,
        payment_route: None,
        organisation_follow_up: false,
        today: today(),
    };
    let missing = missing_for_submit(&answers, &required);
    assert_eq!(
        &missing[..6],
        [
            "street",
            "zip",
            "city",
            "country",
            "register_court",
            "register_number"
        ]
    );
    assert!(missing.contains(&"representative_first_name"));
    assert!(missing.contains(&"beneficial_owners"));
    assert!(missing.contains(&"id_document_number"));
    let with_extract = missing_for_submit(
        &answers,
        &Requirements {
            register_extract: true,
            ..required
        },
    );
    for key in [
        "id_document_type",
        "id_document_number",
        "id_issuing_authority",
        "id_issuing_country",
        "id_valid_until",
        "id_document_upload",
    ] {
        assert!(!with_extract.contains(&key), "{key}");
    }
    assert!(with_extract.contains(&"representative_first_name"));
    assert!(!missing.contains(&"industry"));
    assert!(
        missing_for_submit(
            &answers,
            &Requirements {
                funds_required: true,
                ..required
            },
        )
        .contains(&"industry")
    );
    assert!(!missing.contains(&"first_name"));
    assert!(!missing.contains(&"payment_method"), "not asked here");
    assert!(!missing.contains(&"legal_form"), "only with block E");
    let missing = missing_for_submit(
        &answers,
        &Requirements {
            organisation_follow_up: true,
            funds_required: true,
            ..required
        },
    );
    let at = |key: &str| missing.iter().position(|known| *known == key);
    assert_eq!(at("legal_form"), Some(0));
    assert!(at("payment_reason") > at("relationship") && at("payment_reason") < at("industry"));
    let answered = Answers {
        legal_form: Some("GmbH".into()),
        payment_reason: Some("Arbeitgeber".into()),
        ..answers.clone()
    };
    let missing = missing_for_submit(
        &answered,
        &Requirements {
            organisation_follow_up: true,
            ..required
        },
    );
    assert!(!missing.contains(&"legal_form") && !missing.contains(&"payment_reason"));
    let organisation = missing_for_submit(
        &answers,
        &Requirements {
            payer_type: "organisation",
            ..required
        },
    );
    assert!(organisation.contains(&"beneficial_owners"));
    assert!(
        !organisation.contains(&"register_court") && !organisation.contains(&"register_number")
    );
    let none = Answers {
        beneficial_owners_none: Some(true),
        ..answers.clone()
    };
    assert!(
        !missing_for_submit(
            &none,
            &Requirements {
                payer_type: "organisation",
                ..required
            },
        )
        .contains(&"beneficial_owners")
    );
    let insurer = missing_for_submit(
        &answers,
        &Requirements {
            payer_type: "insurance",
            ..required
        },
    );
    assert!(!insurer.contains(&"beneficial_owners"));
}

#[test]
fn adoption_takes_the_identity_and_leaves_the_funds_to_the_statement() {
    let declaration = person_payer();
    let answers = Answers {
        first_name: Some("Viktor".into()),
        last_name: Some("Zahler".into()),
        birth_place: Some("Graz".into()),
        street: Some("Hauptstraße 1".into()),
        relationship_kind: Some("other".into()),
        relationship: Some("Onkel".into()),
        funds_sources: vec!["employment".into(), "savings".into()],
        funds_description: Some("Gehalt und Sparbuch".into()),
        ..Answers::default()
    };
    let adopted = adopted_declaration(&declaration, &answers);
    assert_eq!(adopted.place_of_birth.as_deref(), Some("Graz"));
    assert_eq!(adopted.street.as_deref(), Some("Hauptstraße 1"));
    assert_eq!(adopted.relationship.as_deref(), Some("Onkel"));
    assert_eq!(
        adopted.email, declaration.email,
        "the address never changes"
    );
    assert_eq!(adopted.source_of_funds, declaration.source_of_funds);
    assert_eq!(
        adopted.source_of_funds_description,
        declaration.source_of_funds_description
    );
    assert_eq!(
        adopted.source_of_funds_document_id,
        declaration.source_of_funds_document_id
    );
    let statement = crate::routes::lead_funds::StatementFunds {
        sources: answers.funds_sources.clone(),
        description: answers.funds_description.clone(),
    };
    let funds = crate::routes::lead_funds::lead_funds(Some(&adopted), Some(&statement));
    assert_eq!(funds.relevant().entered_by, Some("payer"));
    assert_eq!(
        funds.relevant().text().as_deref(),
        Some("Gehalt / nichtselbständige Arbeit, Ersparnisse: Gehalt und Sparbuch")
    );
}

#[test]
fn every_source_of_the_payer_has_a_label() {
    for source in ORGANISATION_FUNDS_SOURCES
        .iter()
        .chain(lead_payer::SOURCE_OF_FUNDS)
    {
        assert_ne!(funds_source_label(source), *source, "{source} has a label");
    }
}
