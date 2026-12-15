#[test]
fn staff_are_judged_as_the_staff_view_of_the_payment_route() {
    let user = uuid::Uuid::new_v4();
    assert_eq!(super::route_caller(super::AccessKind::Staff, user), None);
    assert_eq!(
        super::route_caller(super::AccessKind::Own, user),
        Some(user)
    );
    assert_eq!(
        super::route_caller(super::AccessKind::Guardian, user),
        Some(user)
    );
}

use super::*;

#[test]
fn portal_times_never_step_back() {
    let at = |micros: i64| DateTime::from_timestamp_micros(micros).unwrap();
    let base = Utc::now().timestamp_micros();
    let first = monotonic_portal_time(at(base));
    let stepped_back = monotonic_portal_time(at(base - 600_000));
    assert!(stepped_back > first, "{first} {stepped_back}");
    let ahead = monotonic_portal_time(at(base + 5_000));
    assert!(ahead >= at(base + 5_000), "{ahead}");
}

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 10, 3).unwrap()
}

#[test]
fn the_accept_list_is_the_allowed_types() {
    assert_eq!(LEAD_UPLOAD_ACCEPT, ".pdf,.jpg,.jpeg,.png");
    let by_extension = |extension: &str| match extension {
        ".pdf" => "application/pdf",
        ".jpg" | ".jpeg" => "image/jpeg",
        ".png" => "image/png",
        other => panic!("unexpected {other}"),
    };
    let mut mime: Vec<&str> = LEAD_UPLOAD_ACCEPT.split(',').map(by_extension).collect();
    mime.dedup();
    assert_eq!(mime, IDENTITY_DOCUMENT_MIME_TYPES.to_vec());
}

#[test]
fn heic_photos_are_recognised_by_name_type_or_content() {
    assert!(is_heic_upload("IMG_0001.HEIC", None, b""));
    assert!(is_heic_upload("photo", Some("image/heif"), b""));
    assert!(is_heic_upload(
        "photo.jpg",
        Some("image/jpeg"),
        b"\0\0\0\x18ftypheic\0\0"
    ));
    assert!(!is_heic_upload(
        "scan.pdf",
        Some("application/pdf"),
        b"%PDF-1.7"
    ));
}

#[test]
fn block_i_counts_only_copies_uploaded_after_the_identity_data() {
    let since: DateTime<Utc> = "2026-10-10T12:00:00Z".parse().unwrap();
    let old = json!({ "id": Uuid::nil(), "uploaded_at": "2026-10-10T11:59:59.5Z" });
    let new = json!({ "id": Uuid::nil(), "uploaded_at": "2026-10-10T12:00:00.000001Z" });
    assert!(!uploaded_after(&old, since));
    assert!(uploaded_after(&new, since));
    assert!(!uploaded_after(&json!({ "id": Uuid::nil() }), since));
}

fn anna() -> PersonalData {
    PersonalData {
        first_name: "Anna".into(),
        last_name: "Muster".into(),
        ..Default::default()
    }
}

#[test]
fn patch_changes_only_the_sent_fields() {
    let patch = PersonalDataPatch {
        city: Some("  Berlin ".into()),
        citizenships: Some(vec!["ua".into(), "DE".into(), "UA".into()]),
        ..Default::default()
    };
    let next = apply_personal_data_patch(&anna(), &patch, today()).unwrap();
    assert_eq!(next.city.as_deref(), Some("Berlin"));
    assert_eq!(next.citizenships, vec!["UA".to_string(), "DE".to_string()]);
    assert_eq!(next.first_name, "Anna");
    assert_eq!(changed_fields(&anna(), &next), vec!["citizenships", "city"]);
}

#[test]
fn patch_rejects_invalid_values() {
    let cases: Vec<(PersonalDataPatch, &str)> = vec![
        (
            PersonalDataPatch {
                first_name: Some("  ".into()),
                ..Default::default()
            },
            "first_name",
        ),
        (
            PersonalDataPatch {
                date_of_birth: Some("2027-01-01".into()),
                ..Default::default()
            },
            "date_of_birth",
        ),
        (
            PersonalDataPatch {
                date_of_birth: Some("03.10.1990".into()),
                ..Default::default()
            },
            "date_of_birth",
        ),
        (
            PersonalDataPatch {
                legal_sex: Some("other".into()),
                ..Default::default()
            },
            "legal_sex",
        ),
        (
            PersonalDataPatch {
                citizenships: Some(vec!["Ukraine".into()]),
                ..Default::default()
            },
            "citizenships",
        ),
        (
            PersonalDataPatch {
                country: Some("DEU".into()),
                ..Default::default()
            },
            "country",
        ),
        (
            PersonalDataPatch {
                country: Some("XX".into()),
                ..Default::default()
            },
            "country",
        ),
        (
            PersonalDataPatch {
                citizenships: Some(vec!["DE".into(), "QQ".into()]),
                ..Default::default()
            },
            "citizenships",
        ),
        (
            PersonalDataPatch {
                phone: Some("call me".into()),
                ..Default::default()
            },
            "phone",
        ),
        (
            PersonalDataPatch {
                phone: Some("+49 123".into()),
                ..Default::default()
            },
            "phone",
        ),
    ];
    for (patch, field) in cases {
        assert_eq!(
            apply_personal_data_patch(&anna(), &patch, today())
                .unwrap_err()
                .field,
            field
        );
    }
}

#[test]
fn empty_strings_clear_optional_fields() {
    let mut current = anna();
    current.city = Some("Berlin".into());
    current.date_of_birth = NaiveDate::from_ymd_opt(1990, 1, 2);
    let patch = PersonalDataPatch {
        city: Some(String::new()),
        date_of_birth: Some(String::new()),
        ..Default::default()
    };
    let next = apply_personal_data_patch(&current, &patch, today()).unwrap();
    assert_eq!(next.city, None);
    assert_eq!(next.date_of_birth, None);
}

#[test]
fn the_email_cannot_be_patched() {
    let parsed: Result<PersonalDataPatch, _> =
        serde_json::from_value(json!({ "email": "other@example.de" }));
    assert!(parsed.is_err());
}

#[test]
fn progress_counts_the_step_one_fields() {
    let mut data = anna();
    assert_eq!(data.filled_count(), 2);
    assert_eq!(
        data.missing_for_submit(),
        vec![
            "date_of_birth",
            "legal_sex",
            "citizenships",
            "street_address",
            "zip_code",
            "city",
            "country",
            "phone"
        ]
    );
    data.middle_name = Some("Maria".into());
    data.phone = Some("+49 30 1234567".into());
    assert_eq!(data.filled_count(), 3);
    data.has_insurance = Some(false);
    data.insurance_type = Some("self_pay".into());
    assert_eq!(data.filled_count(), 4);
    assert_eq!(PROGRESS_FIELDS.len(), 12);
    assert!(!data.missing_for_submit().contains(&"has_insurance"));
}

#[test]
fn an_insured_person_names_the_insurance() {
    let insurance_keys = |data: &PersonalData| {
        data.missing_for_submit()
            .into_iter()
            .filter(|key| key.starts_with("insurance_"))
            .collect::<Vec<_>>()
    };
    let mut data = anna();
    assert!(insurance_keys(&data).is_empty());
    data.has_insurance = Some(false);
    assert!(insurance_keys(&data).is_empty());
    data.has_insurance = Some(true);
    assert_eq!(
        insurance_keys(&data),
        ["insurance_type", "insurance_provider", "insurance_number"]
    );
    data.insurance_type = Some("private".into());
    data.insurance_provider = Some("  ".into());
    assert_eq!(
        insurance_keys(&data),
        ["insurance_provider", "insurance_number"]
    );
    data.insurance_provider = Some("Beispiel Versicherung".into());
    data.insurance_number = Some("A123".into());
    assert!(insurance_keys(&data).is_empty());
    data.insurance_type = Some("self_pay".into());
    data.insurance_provider = None;
    data.insurance_number = None;
    assert!(insurance_keys(&data).is_empty());
    assert!(
        !data
            .missing_for_submit()
            .contains(&"insurance_covers_germany")
    );
}

#[test]
fn passport_spelling_is_required_only_for_submission() {
    for accepted in [
        "",
        " ",
        "Anna",
        "Müller",
        "José",
        "Łukasz",
        "O'Neil",
        "Jean-Luc",
        "Jose\u{301}",
    ] {
        assert!(!name_needs_latin_spelling(accepted), "{accepted}");
    }
    for rejected in [
        "Анна", "王", "Anna2", "Anna🙂", "--", "...", "’", "\u{301}", "\u{5b0}",
    ] {
        assert!(name_needs_latin_spelling(rejected), "{rejected}");
    }
    let data = apply_personal_data_patch(
        &anna(),
        &PersonalDataPatch {
            first_name: Some("Анна".into()),
            ..Default::default()
        },
        today(),
    )
    .unwrap();
    assert!(data.missing_for_submit().contains(&"name_latin"));
    assert_eq!(ConsentPurpose::InquiryProcessing.version(), "2026-10-03");
    assert_eq!(ConsentPurpose::HealthData.version(), "2026-11-02");
}

#[test]
fn insurance_follows_the_staff_wizard() {
    let insured = apply_personal_data_patch(
        &anna(),
        &PersonalDataPatch {
            has_insurance: Some("yes".into()),
            insurance_type: Some("Private".into()),
            insurance_provider: Some("  Allianz   Care ".into()),
            insurance_number: Some("A-123".into()),
            insurance_covers_germany: Some("not_sure".into()),
            ..Default::default()
        },
        today(),
    )
    .unwrap();
    assert_eq!(insured.has_insurance, Some(true));
    assert_eq!(insured.insurance_type.as_deref(), Some("private"));
    assert_eq!(insured.insurance_provider.as_deref(), Some("Allianz Care"));
    assert_eq!(
        insured.insurance_covers_germany.as_deref(),
        Some("not_sure")
    );
    assert_eq!(
        changed_fields(&anna(), &insured),
        vec![
            "has_insurance",
            "insurance_type",
            "insurance_provider",
            "insurance_number",
            "insurance_covers_germany"
        ]
    );

    let self_payer = apply_personal_data_patch(
        &insured,
        &PersonalDataPatch {
            has_insurance: Some("no".into()),
            ..Default::default()
        },
        today(),
    )
    .unwrap();
    assert_eq!(self_payer.has_insurance, Some(false));
    assert_eq!(self_payer.insurance_type.as_deref(), Some("self_pay"));
    assert_eq!(self_payer.insurance_provider, None);
    assert_eq!(self_payer.insurance_number, None);
    assert_eq!(self_payer.insurance_covers_germany, None);

    let unstated = apply_personal_data_patch(
        &insured,
        &PersonalDataPatch {
            has_insurance: Some(String::new()),
            ..Default::default()
        },
        today(),
    )
    .unwrap();
    assert_eq!(unstated.has_insurance, None);
    assert_eq!(unstated.insurance_provider.as_deref(), Some("Allianz Care"));

    for (patch, field) in [
        (
            PersonalDataPatch {
                has_insurance: Some("maybe".into()),
                ..Default::default()
            },
            "has_insurance",
        ),
        (
            PersonalDataPatch {
                insurance_type: Some("gold".into()),
                ..Default::default()
            },
            "insurance_type",
        ),
        (
            PersonalDataPatch {
                insurance_covers_germany: Some("partly".into()),
                ..Default::default()
            },
            "insurance_covers_germany",
        ),
    ] {
        let error = apply_personal_data_patch(&anna(), &patch, today()).unwrap_err();
        assert_eq!(error.field, field);
    }
}

fn identification_patch(body: Value) -> IdentificationPatch {
    serde_json::from_value(body).unwrap()
}

#[test]
fn identification_patch_changes_only_the_sent_keys_and_normalises() {
    let stated = apply_identification_patch(
        &Identification::default(),
        &identification_patch(json!({
            "salutation": "MS",
            "former_names": "  Anna   Beispiel ",
            "birth_place": " Kyiv ",
            "birth_country": "ua",
            "contact_channels": ["messenger", "email", "email", ""],
            "id_document_type": "Passport",
            "id_document_number": " AB  123456 ",
            "id_issuing_authority": "Stadt Kyiv",
            "id_issuing_country": "ua",
            "id_issued_on": "2021-02-01",
            "id_valid_until": "2026-10-03",
            "pep_self": false,
            "pep_related": true,
            "pep_related_details": " Bruder,\r\nMinister \n",
            "payment_background": "Mein Onkel zahlt."
        })),
        today(),
    )
    .unwrap();
    assert_eq!(stated.salutation.as_deref(), Some("ms"));
    assert_eq!(stated.former_names.as_deref(), Some("Anna Beispiel"));
    assert_eq!(stated.birth_place.as_deref(), Some("Kyiv"));
    assert_eq!(stated.birth_country.as_deref(), Some("UA"));
    assert_eq!(stated.contact_channels, ["email", "messenger"]);
    assert_eq!(stated.id_document_type.as_deref(), Some("passport"));
    assert_eq!(stated.id_document_number.as_deref(), Some("AB 123456"));
    assert_eq!(stated.id_valid_until, Some(today()));
    assert_eq!(stated.pep_self, Some(false));
    assert_eq!(
        stated.pep_related_details.as_deref(),
        Some("Bruder,\nMinister")
    );
    assert_eq!(
        changed_identification_fields(&Identification::default(), &stated),
        vec![
            "salutation",
            "former_names",
            "birth_place",
            "birth_country",
            "contact_channels",
            "id_document_type",
            "id_document_number",
            "id_issuing_authority",
            "id_issuing_country",
            "id_issued_on",
            "id_valid_until",
            "pep_self",
            "pep_related",
            "pep_related_details",
            "payment_background"
        ]
    );

    let next = apply_identification_patch(
        &stated,
        &identification_patch(json!({
            "former_names": null,
            "birth_place": "",
            "id_issued_on": "",
            "contact_channels": null,
            "pep_self": null
        })),
        today(),
    )
    .unwrap();
    assert_eq!(
        changed_identification_fields(&stated, &next),
        vec![
            "former_names",
            "birth_place",
            "contact_channels",
            "id_issued_on",
            "pep_self"
        ]
    );
    assert_eq!(next.pep_self, None);
    assert_eq!(next.birth_country.as_deref(), Some("UA"));
    assert_ne!(next.marker_value(), stated.marker_value());

    let same = apply_identification_patch(
        &stated,
        &identification_patch(json!({ "birth_country": "UA", "pep_related": true })),
        today(),
    )
    .unwrap();
    assert!(changed_identification_fields(&stated, &same).is_empty());
}

#[test]
fn details_of_a_legal_question_belong_to_a_yes() {
    let yes = apply_identification_patch(
        &Identification::default(),
        &identification_patch(json!({
            "pep_self": true,
            "pep_self_details": "Abgeordnete, Ukraine, 2019–2023",
            "high_risk_country": true,
            "high_risk_country_code": "ir",
            "sanctions_links": true,
            "sanctions_links_details": "Geschäftspartner"
        })),
        today(),
    )
    .unwrap();
    assert_eq!(yes.high_risk_country_code.as_deref(), Some("IR"));
    assert!(yes.pep_self_details.is_some());

    let no = apply_identification_patch(
        &yes,
        &identification_patch(json!({
            "pep_self": false,
            "high_risk_country": null,
            "sanctions_links": false
        })),
        today(),
    )
    .unwrap();
    assert_eq!(no.pep_self_details, None);
    assert_eq!(no.high_risk_country_code, None);
    assert_eq!(no.sanctions_links_details, None);

    let stray = apply_identification_patch(
        &Identification::default(),
        &identification_patch(json!({ "pep_related_details": "Bruder" })),
        today(),
    )
    .unwrap();
    assert_eq!(stray, Identification::default());
}

#[test]
fn identification_patch_rejects_invalid_values() {
    for (body, field, code) in [
        (json!({ "salutation": "dr" }), "salutation", "invalid_field"),
        (
            json!({ "former_names": "x".repeat(201) }),
            "former_names",
            "invalid_field",
        ),
        (
            json!({ "birth_country": "Ukraine" }),
            "birth_country",
            "invalid_field",
        ),
        (
            json!({ "habitual_residence_country": "DEU" }),
            "habitual_residence_country",
            "invalid_field",
        ),
        (
            json!({ "contact_channels": ["email", "fax"] }),
            "contact_channels",
            "invalid_field",
        ),
        (
            json!({ "id_document_type": "driving_licence" }),
            "id_document_type",
            "invalid_field",
        ),
        (
            json!({ "id_document_number": "1".repeat(61) }),
            "id_document_number",
            "id_document_number_too_long",
        ),
        (
            json!({ "id_document_number": "AB/12345" }),
            "id_document_number",
            "id_document_number_invalid",
        ),
        (
            json!({ "id_issued_on": "2021-02-01", "id_valid_until": "2021-01-31" }),
            "id_valid_until",
            "id_document_expired",
        ),
        (
            json!({ "id_issued_on": "2026-10-04" }),
            "id_issued_on",
            "invalid_field",
        ),
        (
            json!({ "id_issued_on": "01.02.2021" }),
            "id_issued_on",
            "invalid_field",
        ),
        (
            json!({ "id_valid_until": "2031-02-30" }),
            "id_valid_until",
            "invalid_field",
        ),
        (
            json!({ "id_valid_until": "2026-10-02" }),
            "id_valid_until",
            "id_document_expired",
        ),
        (
            json!({ "pep_self": true, "pep_self_details": "x".repeat(2001) }),
            "pep_self_details",
            "invalid_field",
        ),
        (
            json!({ "high_risk_country": true, "high_risk_country_code": "Iran" }),
            "high_risk_country_code",
            "invalid_field",
        ),
    ] {
        let error = apply_identification_patch(
            &Identification::default(),
            &identification_patch(body),
            today(),
        )
        .unwrap_err();
        assert_eq!((error.field, error.code), (field, code));
    }

    let expired = Identification {
        id_valid_until: NaiveDate::from_ymd_opt(2026, 10, 1),
        ..Default::default()
    };
    let next = apply_identification_patch(
        &expired,
        &identification_patch(json!({ "birth_place": "Wien" })),
        today(),
    )
    .unwrap();
    assert_eq!(next.id_valid_until, expired.id_valid_until);
}

#[test]
fn the_confirmation_and_unknown_keys_cannot_be_patched() {
    for body in [
        json!({ "declared_correct_at": "2026-10-05T09:20:00Z" }),
        json!({ "declared_correct": true }),
        json!({ "first_name": "Anna" }),
    ] {
        assert!(serde_json::from_value::<IdentificationPatch>(body).is_err());
    }
    for body in ["", "{}", "null", r#"{"declared_correct":false}"#] {
        let request: SubmitRequest = serde_json::from_slice(body.as_bytes()).unwrap_or_default();
        assert!(!request.declared_correct, "{body}");
    }
    let request: SubmitRequest =
        serde_json::from_slice(br#"{"declared_correct":true}"#).unwrap_or_default();
    assert!(request.declared_correct);
}

#[test]
fn sending_needs_the_identification_in_form_order() {
    let mut data = anna();
    data.phone = Some("+4930123456".into());
    data.date_of_birth = NaiveDate::from_ymd_opt(1988, 5, 1);
    data.legal_sex = Some("female".into());
    data.citizenships = vec!["UA".into()];
    data.street_address = Some("Musterweg 1".into());
    data.zip_code = Some("10115".into());
    data.city = Some("Berlin".into());
    data.country = Some("DE".into());
    let representation = || {
        vec![
            "has_representative".to_string(),
            "under_guardianship".to_string(),
        ]
    };
    assert_eq!(
        missing_for_submit(
            &data,
            None,
            &Identification::default(),
            false,
            representation(),
            PaymentRouteBy::Patient,
            ExtraState::default(),
            today(),
            &crate::risk::cabinet::BaseExtra::default(),
        ),
        vec![
            "payer_kind",
            "id_document_upload",
            "has_representative",
            "under_guardianship",
            "payment_method"
        ]
    );

    let payer = lead_payer::Declaration {
        payer_kind: lead_payer::PAYER_KIND_THIRD_PARTY.into(),
        first_name: Some("Viktor".into()),
        last_name: Some("Zahler".into()),
        citizenships: vec!["AT".into()],
        acts_on_own_account: false,
        own_account_answered: true,
        ..Default::default()
    };
    let stated = Identification {
        birth_place: Some("Kyiv".into()),
        birth_country: Some("UA".into()),
        id_document_type: Some("passport".into()),
        id_document_number: Some("AB123456".into()),
        id_issuing_authority: Some("Stadt Kyiv".into()),
        id_issuing_country: Some("UA".into()),
        id_valid_until: NaiveDate::from_ymd_opt(2026, 10, 2),
        pep_self: Some(true),
        pep_related: Some(false),
        high_risk_country: Some(true),
        sanctions_links: Some(true),
        ..Default::default()
    };
    assert_eq!(
        missing_for_submit(
            &data,
            Some(&payer),
            &stated,
            true,
            Vec::new(),
            PaymentRouteBy::Payer,
            ExtraState::default(),
            today(),
            &crate::risk::cabinet::BaseExtra::default(),
        ),
        vec![
            "payer_relationship_kind",
            "payer_contact_consent",
            "payer_cost_estimate_consent",
            "payer_email",
            "payer_country",
        ]
    );

    let complete = Identification {
        id_valid_until: NaiveDate::from_ymd_opt(2031, 2, 1),
        pep_self: Some(false),
        high_risk_country: Some(false),
        sanctions_links: Some(false),
        ..stated
    };
    let payer = lead_payer::Declaration {
        beneficial_owner_name: Some("Viktor Zahler".into()),
        relationship_kind: Some("parent".into()),
        contact_consent_at: Some(Utc::now()),
        cost_estimate_consent_at: Some(Utc::now()),
        invoice_to: Some("payer".into()),
        email: Some("viktor@example.com".into()),
        phone: Some("+43 1 234".into()),
        country: Some("AT".into()),
        city: Some("Wien".into()),
        ..payer
    };
    assert!(
        missing_for_submit(
            &data,
            Some(&payer),
            &complete,
            true,
            Vec::new(),
            PaymentRouteBy::Payer,
            ExtraState::default(),
            today(),
            &crate::risk::cabinet::BaseExtra::default(),
        )
        .is_empty()
    );
    let unreachable = lead_payer::Declaration {
        email: None,
        phone: None,
        city: None,
        ..payer.clone()
    };
    assert_eq!(
        missing_for_submit(
            &data,
            Some(&unreachable),
            &complete,
            true,
            Vec::new(),
            PaymentRouteBy::Guardian,
            ExtraState::default(),
            today(),
            &crate::risk::cabinet::BaseExtra::default(),
        ),
        vec!["payment_method"]
    );
    assert_eq!(
        missing_for_submit(
            &data,
            Some(&unreachable),
            &complete,
            true,
            Vec::new(),
            PaymentRouteBy::Payer,
            ExtraState {
                payer_contact_known: true,
                ..ExtraState::default()
            },
            today(),
            &crate::risk::cabinet::BaseExtra::default(),
        ),
        Vec::<String>::new()
    );
    let without_consent = lead_payer::Declaration {
        contact_consent_at: None,
        cost_estimate_consent_at: None,
        payment_method: Some("card".into()),
        account_country: Some("DE".into()),
        account_holder: Some("Anna Muster".into()),
        via_third_party: Some(false),
        ..payer
    };
    assert!(
        missing_for_submit(
            &data,
            Some(&without_consent),
            &complete,
            true,
            Vec::new(),
            PaymentRouteBy::Guardian,
            ExtraState::default(),
            today(),
            &crate::risk::cabinet::BaseExtra::default(),
        )
        .is_empty()
    );
    assert_eq!(
        missing_for_submit(
            &data,
            Some(&without_consent),
            &complete,
            true,
            Vec::new(),
            PaymentRouteBy::Payer,
            ExtraState::default(),
            today(),
            &crate::risk::cabinet::BaseExtra::default(),
        ),
        vec!["payer_contact_consent", "payer_cost_estimate_consent"]
    );
    assert!(
        missing_for_submit(
            &data,
            Some(&without_consent),
            &complete,
            true,
            Vec::new(),
            PaymentRouteBy::Payer,
            ExtraState {
                paying_parent: true,
                ..ExtraState::default()
            },
            today(),
            &crate::risk::cabinet::BaseExtra::default(),
        )
        .is_empty()
    );
    let triggered = |route_by| ExtraState {
        questions: ExtraQuestions::of(true, Some(&without_consent), route_by, false),
        ..ExtraState::default()
    };
    assert_eq!(
        missing_for_submit(
            &data,
            Some(&without_consent),
            &complete,
            true,
            Vec::new(),
            PaymentRouteBy::Guardian,
            triggered(PaymentRouteBy::Guardian),
            today(),
            &crate::risk::cabinet::BaseExtra::default(),
        ),
        Vec::<String>::new()
    );
    assert_eq!(
        missing_for_submit(
            &data,
            Some(&without_consent),
            &complete,
            true,
            Vec::new(),
            PaymentRouteBy::Payer,
            triggered(PaymentRouteBy::Payer),
            today(),
            &crate::risk::cabinet::BaseExtra::default(),
        ),
        vec!["payer_contact_consent", "payer_cost_estimate_consent"]
    );
    let answered = Identification {
        payment_background: Some("Mein Vater unterstützt mich.".into()),
        occupation: Some("Lehrerin".into()),
        sector: Some("Bildung".into()),
        ..complete
    };
    assert_eq!(
        missing_for_submit(
            &data,
            Some(&without_consent),
            &answered,
            true,
            Vec::new(),
            PaymentRouteBy::Payer,
            triggered(PaymentRouteBy::Payer),
            today(),
            &crate::risk::cabinet::BaseExtra::default(),
        ),
        vec!["payer_contact_consent", "payer_cost_estimate_consent"]
    );
}

#[test]
fn the_payment_route_is_asked_of_the_patient_or_the_paying_parent() {
    let parent_id = Uuid::new_v4();
    let login = Uuid::new_v4();
    let parent = |email: Option<&str>, logins: Vec<Uuid>| lead_representatives::Representative {
        id: parent_id,
        slot: Some("rep1"),
        role: "legal_representative",
        relation: Some("mother".into()),
        first_name: "Anna".into(),
        last_name: "Muster".into(),
        date_of_birth: NaiveDate::from_ymd_opt(1985, 3, 2),
        email: email.map(str::to_string),
        phone: None,
        login_user_ids: logins,
        has_data: false,
        extras: Default::default(),
    };
    let minor =
        |people: Vec<lead_representatives::Representative>| lead_representatives::Representation {
            minor: true,
            answers: Default::default(),
            representatives: people,
        };
    let anna_pays = lead_payer::Declaration {
        payer_kind: lead_payer::PAYER_KIND_THIRD_PARTY.into(),
        payer_type: Some("person".into()),
        first_name: Some("Anna".into()),
        last_name: Some("Muster".into()),
        email: Some("Anna.Muster@example.com".into()),
        ..Default::default()
    };
    let own = lead_payer::Declaration {
        payer_kind: lead_payer::PAYER_KIND_SELF.into(),
        ..Default::default()
    };

    let adult = lead_representatives::Representation::default();
    assert_eq!(
        payment_route_by(None, &adult, Some(login)),
        PaymentRouteBy::Patient
    );
    assert_eq!(
        payment_route_by(Some(&own), &adult, Some(login)),
        PaymentRouteBy::Patient
    );
    let with_login = minor(vec![parent(Some("anna.muster@example.com"), vec![login])]);
    assert_eq!(
        payment_route_by(Some(&anna_pays), &with_login, Some(login)),
        PaymentRouteBy::Guardian
    );
    assert_eq!(
        payment_route_by(Some(&anna_pays), &with_login, Some(Uuid::new_v4())),
        PaymentRouteBy::Payer
    );
    let without_login = minor(vec![parent(Some("anna.muster@example.com"), Vec::new())]);
    assert_eq!(
        payment_route_by(Some(&anna_pays), &without_login, Some(login)),
        PaymentRouteBy::Payer
    );
    let viktor = lead_payer::Declaration {
        first_name: Some("Viktor".into()),
        last_name: Some("Zahler".into()),
        email: Some("viktor.zahler@example.com".into()),
        ..anna_pays.clone()
    };
    assert_eq!(
        payment_route_by(Some(&viktor), &with_login, Some(login)),
        PaymentRouteBy::Payer
    );
    assert_eq!(
        payment_route_by(Some(&anna_pays), &with_login, None),
        PaymentRouteBy::Patient
    );
    assert_eq!(
        payment_route_by(Some(&anna_pays), &without_login, None),
        PaymentRouteBy::Payer
    );
    assert_eq!(
        payment_route_by(Some(&viktor), &with_login, None),
        PaymentRouteBy::Payer
    );
    assert_eq!(
        payment_route_by(Some(&own), &with_login, None),
        PaymentRouteBy::Patient
    );
}

#[test]
fn a_parent_as_payer_is_prefilled_from_the_trusted_contact_and_the_own_row() {
    let contact = json!({
        "id": "5d0c1f0e-0000-4000-8000-000000000001",
        "name": "  Olga Maria  Kind ",
        "relation": "mother",
        "email": " olga.kind@example.com ",
        "phone": "+49 30 000000",
        "birth_date": "1985-03-04",
        "address": "Musterweg 1, 10115 Berlin"
    });
    let template = payer_template_from_contact(&contact, None);
    assert_eq!(
        template,
        json!({
            "representative_id": "5d0c1f0e-0000-4000-8000-000000000001",
            "first_name": "Olga Maria",
            "last_name": "Kind",
            "date_of_birth": "1985-03-04",
            "email": "olga.kind@example.com",
            "phone": "+49 30 000000",
            "citizenships": [],
            "address_supplement": null,
            "street": null,
            "zip": null,
            "city": null,
            "country": null
        })
    );
    let row = |first: &str, last: &str| lead_representatives::Extras {
        first_name: Some(first.into()),
        last_name: Some(last.into()),
        citizenships: vec!["DE".into(), "UA".into()],
        street: Some("Musterweg 1".into()),
        zip: Some("10115".into()),
        city: Some("Berlin".into()),
        country: Some("DE".into()),
        ..Default::default()
    };
    let entered = payer_template_from_contact(&contact, Some(&row("Olga", "Maria Kind")));
    assert_eq!(
        (&entered["first_name"], &entered["last_name"]),
        (&json!("Olga"), &json!("Maria Kind"))
    );
    assert_eq!(entered["citizenships"], json!(["DE", "UA"]));
    assert_eq!(
        (
            &entered["street"],
            &entered["zip"],
            &entered["city"],
            &entered["country"]
        ),
        (
            &json!("Musterweg 1"),
            &json!("10115"),
            &json!("Berlin"),
            &json!("DE")
        )
    );
    let renamed = payer_template_from_contact(&contact, Some(&row("Olga", "Beispiel")));
    assert_eq!(renamed["last_name"], "Kind");
    assert_eq!(
        payer_template_from_contact(
            &json!({ "name": "Kind", "birth_date": "", "phone": null }),
            Some(&lead_representatives::Extras::default())
        ),
        json!({
            "representative_id": null,
            "first_name": "",
            "last_name": "Kind",
            "date_of_birth": null,
            "email": null,
            "phone": null,
            "citizenships": [],
            "address_supplement": null,
            "street": null,
            "zip": null,
            "city": null,
            "country": null
        })
    );
}

#[test]
fn markers_follow_the_current_value() {
    let lead_id = Uuid::new_v4();
    let mut data = anna();
    data.city = Some("Berlin".into());
    let updates = json!({
        "city": {
            "at": "2026-10-03T10:00:00Z",
            "kind": "self",
            "hash": value_marker(lead_id, "city", Some("Berlin")),
        },
        "first_name": {
            "at": "2026-10-03T10:00:00Z",
            "kind": "self",
            "hash": value_marker(lead_id, "first_name", Some("Annette")),
        },
    });
    let markers = patient_field_markers(lead_id, &data, &updates);
    assert_eq!(markers["city"]["access_kind"], "self");
    assert!(markers.get("first_name").is_none());
}

#[test]
fn consent_texts_exist_for_both_access_kinds() {
    for kind in [AccessKind::Own, AccessKind::Guardian] {
        for language in CONSENT_LANGUAGES {
            let text = health_consent_text(kind, language).unwrap();
            assert!(text.contains("9"), "{language}");
            assert!(
                text.contains("GMED – Agentur für Patientenbetreuung"),
                "{language}"
            );
            assert!(!text.contains("GMed"), "{language}");
            assert!(inquiry_consent_text(kind, language).is_some(), "{language}");
        }
        assert!(health_consent_text(kind, "tr").is_none());
        assert!(inquiry_consent_text(kind, "tr").is_none());
    }
}

#[test]
fn guardianship_wording_names_no_parent_and_keeps_the_parents_text_otherwise() {
    for language in CONSENT_LANGUAGES {
        for purpose in ConsentPurpose::ALL {
            let parents = purpose
                .wording(AccessKind::Guardian, language, false)
                .unwrap();
            let guardian = purpose
                .wording(AccessKind::Guardian, language, true)
                .unwrap();
            assert_ne!(parents, guardian, "{language}");
            for word in [
                "Elternteil",
                "meines Kindes",
                "родитель",
                "моего ребёнка",
                "батько",
                "моєї дитини",
                "parent",
                "my child",
            ] {
                assert!(!guardian.contains(word), "{language}: {guardian}");
            }
            assert_eq!(
                purpose.wording(AccessKind::Own, language, true),
                purpose.text(AccessKind::Own, language).map(str::to_string)
            );
        }
    }
}

#[test]
fn the_request_guard_reads_an_encoded_lead_id_and_fails_closed() {
    let id = Uuid::parse_str("0f4e7a52-1c3b-4d5e-8f90-a1b2c3d4e5f6").unwrap();
    for path in [
        "/me/lead-requests/0f4e7a52-1c3b-4d5e-8f90-a1b2c3d4e5f6",
        "/api/v1/me/lead-requests/0f4e7a52-1c3b-4d5e-8f90-a1b2c3d4e5f6/documents",
        "/me/lead-requests/0F4E7A52-1C3B-4D5E-8F90-A1B2C3D4E5F6/send",
        "/me/lead-requests/%30f4e7a52-1c3b-4d5e-8f90-a1b2c3d4e5f6/documents",
        "/me/lead-requests/0f4e7a52%2D1c3b%2d4d5e-8f90-a1b2c3d4e5f6",
        "/api/v1/me/lead-requests/%30%66%34%65%37%61%35%32-1c3b-4d5e-8f90-a1b2c3d4e5f6/x",
    ] {
        assert_eq!(lead_request_path_id(path), Some(Some(id)), "{path}");
    }
    for path in [
        "/me/lead-requests/",
        "/me/lead-requests/0f4e/documents",
        "/me/lead-requests/%",
        "/me/lead-requests/%3",
        "/me/lead-requests/%zz4e7a52-1c3b-4d5e-8f90-a1b2c3d4e5f6",
        "/me/lead-requests/%+30f4e7a52-1c3b-4d5e-8f90-a1b2c3d4e5f6",
        "/me/lead-requests/%ff%fe",
        "/me/lead-requests/0f4e7a52-1c3b-4d5e-8f90-a1b2c3d4e5f6%2Fdocuments",
    ] {
        assert_eq!(lead_request_path_id(path), Some(None), "{path}");
    }
    for path in [
        "/me",
        "/me/lead-requests",
        "/me/lead-requestsX/1",
        "/leads/1",
    ] {
        assert_eq!(lead_request_path_id(path), None, "{path}");
    }
    assert_eq!(percent_decode_segment("a%20b%2f").as_deref(), Some("a b/"));
    assert_eq!(percent_decode_segment("plain").as_deref(), Some("plain"));
    assert_eq!(percent_decode_segment("%4"), None);
}

#[test]
fn lead_cabinet_allows_only_request_account_and_legal_paths() {
    for allowed in [
        "/me",
        "/api/v1/me",
        "/me/password",
        "/me/profile",
        "/me/appearance",
        "/me/lead-requests",
        "/me/lead-requests/0f4e/documents",
        "/me/totp/setup",
        "/auth/sessions",
        "/legal/privacy",
        "/video-calls",
        "/api/v1/video-calls/active",
        "/video-calls/0f4e/join",
        "/notifications",
        "/api/v1/notifications/unread-count",
        "/notifications/0f4e/read",
        "/notifications/read-all",
    ] {
        assert!(lead_portal_allows_path(allowed), "{allowed}");
    }
    for blocked in [
        "/me/documents",
        "/me/clinical",
        "/me/appointments",
        "/me/invoices",
        "/me/export",
        "/me/privacy-requests",
        "/me/next-actions",
        "/messages/conversations",
        "/announcements",
        "/me/lead-requestsX",
        "/video-callsx",
        "/notificationsx",
    ] {
        assert!(!lead_portal_allows_path(blocked), "{blocked}");
    }
}

#[test]
fn consent_purposes_round_trip() {
    for purpose in ConsentPurpose::ALL {
        assert_eq!(ConsentPurpose::parse(purpose.consent_type()), Some(purpose));
    }
    assert_eq!(
        ConsentPurpose::InquiryProcessing.consent_type(),
        "lead_inquiry_processing"
    );
    assert_eq!(ConsentPurpose::parse("dsgvo_data_transfer"), None);
}

#[test]
fn the_extra_step_asks_the_funds_of_a_self_payer_only_with_the_triggers() {
    let mut data = anna();
    data.phone = Some("+4930123456".into());
    data.date_of_birth = NaiveDate::from_ymd_opt(1988, 5, 1);
    data.legal_sex = Some("female".into());
    data.citizenships = vec!["KP".into()];
    data.street_address = Some("Musterweg 1".into());
    data.zip_code = Some("10115".into());
    data.city = Some("Berlin".into());
    data.country = Some("DE".into());
    let complete = Identification {
        birth_place: Some("Kyiv".into()),
        birth_country: Some("UA".into()),
        id_document_type: Some("passport".into()),
        id_document_number: Some("AB123456".into()),
        id_issuing_authority: Some("Stadt Kyiv".into()),
        id_issuing_country: Some("UA".into()),
        id_valid_until: NaiveDate::from_ymd_opt(2031, 2, 1),
        pep_self: Some(false),
        pep_related: Some(false),
        high_risk_country: Some(false),
        sanctions_links: Some(false),
        ..Default::default()
    };
    let own = lead_payer::Declaration {
        payer_kind: lead_payer::PAYER_KIND_SELF.into(),
        own_account_answered: true,
        acts_on_own_account: true,
        invoice_to: Some("self".into()),
        payment_method: Some("cash".into()),
        via_third_party: Some(false),
        ..Default::default()
    };
    let missing = |payer: &lead_payer::Declaration,
                   statements: &Identification,
                   triggers: bool,
                   uploaded: bool| {
        missing_for_submit(
            &data,
            Some(payer),
            statements,
            true,
            Vec::new(),
            PaymentRouteBy::Patient,
            ExtraState {
                questions: ExtraQuestions::of(
                    triggers,
                    Some(payer),
                    PaymentRouteBy::Patient,
                    false,
                ),
                funds_proof_uploaded: uploaded,
                payer_contact_known: false,
                paying_parent: false,
            },
            today(),
            &crate::risk::cabinet::BaseExtra::default(),
        )
    };
    assert!(missing(&own, &complete, false, false).is_empty());
    assert!(!ExtraQuestions::of(false, Some(&own), PaymentRouteBy::Patient, false).required);
    assert!(missing(&own, &complete, true, false).is_empty());
    let stated = lead_payer::Declaration {
        self_funds_source: Some("income".into()),
        self_funds_description: Some("Gehalt als Lehrerin".into()),
        ..own.clone()
    };
    let profile = Identification {
        occupation: Some("Lehrerin".into()),
        sector: Some("Bildung".into()),
        ..complete.clone()
    };
    assert!(missing(&stated, &profile, true, false).is_empty());
    let undescribed = lead_payer::Declaration {
        self_funds_description: None,
        ..stated.clone()
    };
    let extra_of = |declaration: &lead_payer::Declaration| ExtraState {
        questions: ExtraQuestions::of(true, Some(declaration), PaymentRouteBy::Patient, false),
        funds_proof_uploaded: true,
        payer_contact_known: false,
        paying_parent: false,
    };
    assert!(missing_extra(Some(&undescribed), &profile, extra_of(&undescribed)).is_empty());
    let other = lead_payer::Declaration {
        self_funds_source: Some("other".into()),
        ..undescribed.clone()
    };
    assert_eq!(
        missing_extra(Some(&other), &profile, extra_of(&other)),
        ["enhanced_funds_description"]
    );
    let shown = ExtraQuestions::of(true, Some(&own), PaymentRouteBy::Patient, false).to_json();
    assert_eq!(shown["required"], true);
    assert_eq!(shown["asks"]["funds"], true);
    assert_eq!(shown["asks"]["funds_proof"], true);
    assert_eq!(shown["asks"]["payment_background"], false);
    assert_eq!(
        shown["funds_source_options"],
        json!([
            "income",
            "savings",
            "asset_sale",
            "inheritance_gift",
            "other"
        ])
    );
    let text = shown.to_string();
    for word in ["reason", "countr", "sanction", "blacklist", "KP"] {
        assert!(!text.contains(word), "{word}");
    }
    assert_eq!(UploadKind::SelfFundsProof.as_str(), "self_funds_proof");
    assert_eq!(
        UploadKind::SelfFundsProof.consent(),
        Some(ConsentPurpose::InquiryProcessing)
    );
    assert!(!UploadKind::SelfFundsProof.of_representative());
}

#[test]
fn a_payer_outside_the_first_circle_opens_the_extra_step_without_triggers() {
    let person = |kind: &str| lead_payer::Declaration {
        payer_kind: lead_payer::PAYER_KIND_THIRD_PARTY.into(),
        payer_type: Some(lead_payer::PAYER_TYPE_PERSON.into()),
        first_name: Some("Mia".into()),
        last_name: Some("Muster".into()),
        relationship_kind: Some(kind.into()),
        ..Default::default()
    };
    let route = PaymentRouteBy::Payer;
    for kind in ["spouse", "parent", "child"] {
        let questions = ExtraQuestions::of(false, Some(&person(kind)), route, false);
        assert_eq!(questions, ExtraQuestions::default(), "{kind}");
    }
    let company = lead_payer::Declaration {
        payer_type: Some("company".into()),
        organisation_name: Some("Beispiel GmbH".into()),
        ..person("employer")
    };
    for payer in [person("sibling"), person("friend"), company] {
        let questions = ExtraQuestions::of(false, Some(&payer), route, false);
        assert!(questions.required);
        assert!(!questions.check_required);
        assert!(questions.payment_background && !questions.payer_funds);
        assert!(!questions.funds && !questions.occupation && !questions.sector);
        assert!(!questions.payer_states_funds);
        let missing = missing_extra(
            Some(&payer),
            &Identification::default(),
            ExtraState {
                questions,
                ..ExtraState::default()
            },
        );
        assert_eq!(missing, ["enhanced_payment_background",]);
    }
    let sister = lead_payer::Declaration {
        payer_funds_source_stated: Some("savings".into()),
        payer_funds_description_stated: Some("Ersparnisse aus ihrem Gehalt".into()),
        ..person("sibling")
    };
    let questions = ExtraQuestions::of(false, Some(&sister), route, false);
    let why = Identification {
        payment_background: Some("Meine Schwester hilft mir.".into()),
        ..Default::default()
    };
    assert!(
        missing_extra(
            Some(&sister),
            &why,
            ExtraState {
                questions,
                ..ExtraState::default()
            }
        )
        .is_empty()
    );
    let answered = ExtraQuestions::of(false, Some(&sister), route, true);
    assert!(answered.payment_background && !answered.payer_funds);
    let full = ExtraQuestions::of(true, Some(&person("grandparent")), route, false);
    assert!(full.payment_background && !full.payer_funds && full.payer_states_funds);
    assert!(full.occupation && full.sector && !full.funds);
    assert_eq!(
        missing_extra(
            Some(&person("grandparent")),
            &Identification::default(),
            ExtraState {
                questions: full,
                ..ExtraState::default()
            }
        ),
        [
            "enhanced_payment_background",
            "enhanced_occupation",
            "enhanced_sector"
        ]
    );
    let parent = ExtraQuestions::of(true, Some(&person("parent")), route, false);
    assert!(parent.payment_background && !parent.payer_funds);
    let own_login = ExtraQuestions::of(
        true,
        Some(&person("parent")),
        PaymentRouteBy::Guardian,
        false,
    );
    assert!(own_login.sector && !own_login.occupation);
    assert!(!own_login.payment_background && !own_login.payer_funds);
    assert!(
        !ExtraQuestions::of(
            false,
            Some(&person("friend")),
            PaymentRouteBy::Guardian,
            false
        )
        .required
    );
}

fn enhanced_patch(body: Value) -> Result<EnhancedDetailsPatch, serde_json::Error> {
    serde_json::from_value(body)
}

#[test]
fn the_extra_steps_profile_is_validated_and_names_the_changed_keys() {
    let current = Identification::default();
    let patch = enhanced_patch(json!({
        "occupation": "  Lehrerin ",
        "sector": "Bildung",
        "funds_source": "income"
    }))
    .unwrap();
    let (next, changed) = apply_profile_patch(&current, &patch).unwrap();
    assert_eq!(next.occupation.as_deref(), Some("Lehrerin"));
    assert_eq!(next.sector.as_deref(), Some("Bildung"));
    assert_eq!(changed, ["occupation", "sector"]);
    assert_eq!(patch.funds().funds_source, Some(Some("income".to_string())));
    let (cleared, changed) =
        apply_profile_patch(&next, &enhanced_patch(json!({ "sector": null })).unwrap()).unwrap();
    assert_eq!(cleared.sector, None);
    assert_eq!(changed, ["sector"]);
    let too_long = enhanced_patch(json!({ "occupation": "x".repeat(201) })).unwrap();
    assert_eq!(
        apply_profile_patch(&current, &too_long).unwrap_err().field,
        "occupation"
    );
    assert!(enhanced_patch(json!({ "self_funds_sources": ["savings"] })).is_err());
    assert!(enhanced_patch(json!({ "occupation": 5 })).is_err());
    assert_eq!(current.marker_value(), next.marker_value());
    assert!(!IDENTIFICATION_FIELDS.contains(&"occupation"));
}

fn keys(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| value.to_string()).collect()
}

#[test]
fn step_three_asks_the_invoice_recipient_before_the_payer() {
    use lead_invoice_recipient::Recipient;
    let base = keys(&[
        "first_name",
        "has_insurance",
        "payer_kind",
        "invoice_to",
        "payment_method",
    ]);
    assert_eq!(
        with_invoice_recipient(base.clone(), &Recipient::default(), None, false, false),
        keys(&["first_name", "has_insurance", "invoice_recipient"])
    );
    let incomplete_recipient = Recipient {
        recipient: Some("third_party".into()),
        is_payer: Some(true),
        ..Recipient::default()
    };
    let missing = with_invoice_recipient(base.clone(), &incomplete_recipient, None, false, false);
    assert!(
        missing.contains(&"recipient_type".to_string()),
        "{missing:?}"
    );
    assert!(
        missing.contains(&"invoice_recipient_is_payer".to_string()),
        "{missing:?}"
    );
    assert!(!missing.contains(&"payer_kind".to_string()), "{missing:?}");
    let own = Recipient {
        recipient: Some("self".into()),
        ..Recipient::default()
    };
    assert_eq!(
        with_invoice_recipient(base.clone(), &own, None, false, false),
        keys(&["first_name", "has_insurance", "invoice_recipient_is_payer",])
    );
    let not_paying = Recipient {
        is_payer: Some(false),
        ..own.clone()
    };
    assert_eq!(
        with_invoice_recipient(base.clone(), &not_paying, None, false, false),
        keys(&["first_name", "has_insurance", "payer_kind",])
    );
    let own_payer = lead_payer::Declaration {
        payer_kind: lead_payer::PAYER_KIND_SELF.into(),
        ..lead_payer::Declaration::default()
    };
    assert!(
        with_invoice_recipient(base.clone(), &not_paying, Some(&own_payer), false, false)
            .contains(&"payer_kind".to_string())
    );
    let organisation = lead_payer::Declaration {
        payer_kind: lead_payer::PAYER_KIND_THIRD_PARTY.into(),
        payer_type: Some("organisation".into()),
        ..lead_payer::Declaration::default()
    };
    let missing = keys(&[
        "payer_organisation_name",
        "payer_relationship_kind",
        "payer_contact_consent",
        "payment_method",
    ]);
    assert_eq!(
        with_invoice_recipient(
            missing.clone(),
            &not_paying,
            Some(&organisation),
            false,
            false
        ),
        keys(&[
            "payer_organisation_name",
            "payer_contact_consent",
            "payment_method",
        ])
    );
    assert!(
        !with_invoice_recipient(missing, &not_paying, Some(&organisation), false, true)
            .contains(&"payer_payment_reason".to_string())
    );
    let person = lead_payer::Declaration {
        payer_kind: lead_payer::PAYER_KIND_THIRD_PARTY.into(),
        payer_type: Some("person".into()),
        ..lead_payer::Declaration::default()
    };
    assert_eq!(
        with_invoice_recipient(
            keys(&["payer_first_name", "invoice_to"]),
            &Recipient::default(),
            Some(&person),
            false,
            false,
        ),
        keys(&["invoice_recipient", "payer_first_name"])
    );
}
