use super::*;

fn body(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap()
}

#[test]
fn the_recipient_who_pays_follows_the_payer_staff_named() {
    let recipient = Recipient {
        recipient: Some(RECIPIENT_THIRD_PARTY.into()),
        is_payer: Some(true),
        recipient_type: Some(RECIPIENT_TYPE_PERSON.into()),
        first_name: Some("Klaus".into()),
        last_name: Some("Zimmermann".into()),
        email: Some("old@example.com".into()),
        ..Recipient::default()
    };
    let mut corrected = third_party_payer("Klaus", "Zimmermann");
    corrected.email = Some("new@example.com".into());
    let next = following_payer(&recipient, &corrected, None).unwrap();
    assert_eq!(next.email.as_deref(), Some("new@example.com"));
    assert_eq!(next.is_payer, Some(true));

    let own = Declaration {
        payer_kind: lead_payer::PAYER_KIND_SELF.into(),
        ..Declaration::default()
    };
    let next = following_payer(&recipient, &own, None).unwrap();
    assert_eq!(next.recipient.as_deref(), Some(RECIPIENT_SELF));
    assert_eq!(next.first_name, None);

    let apart = Recipient {
        is_payer: Some(false),
        ..recipient
    };
    assert_eq!(following_payer(&apart, &own, None), None);

    let patient = Recipient {
        recipient: Some(RECIPIENT_SELF.into()),
        is_payer: Some(true),
        ..Recipient::default()
    };
    let next = following_payer(&patient, &corrected, None).unwrap();
    assert_eq!(next.is_payer, Some(false));
}

#[test]
fn the_parent_recipient_who_pays_follows_the_other_parent() {
    let (mother, father) = (Uuid::from_u128(1), Uuid::from_u128(2));
    let recipient = Recipient {
        recipient: Some(RECIPIENT_SELF.into()),
        is_payer: Some(true),
        representative_contact_id: Some(mother),
        first_name: Some("Ilse".into()),
        ..Recipient::default()
    };
    let declaration = Declaration {
        payer_kind: lead_payer::PAYER_KIND_REPRESENTATIVE.into(),
        payer_representative_id: Some(father),
        ..Declaration::default()
    };
    let next = following_payer(&recipient, &declaration, Some(father)).unwrap();
    assert_eq!(next.representative_contact_id, Some(father));
    assert_eq!(next.is_payer, Some(true));
    assert_eq!(next.first_name, None);

    let same = Declaration {
        payer_representative_id: Some(mother),
        ..declaration.clone()
    };
    assert_eq!(following_payer(&recipient, &same, Some(mother)), None);
    let apart = Recipient {
        is_payer: Some(false),
        ..recipient
    };
    let followed = following_payer(&apart, &declaration, Some(father)).unwrap();
    assert_eq!(followed.representative_contact_id, Some(father));
    assert_eq!(followed.is_payer, Some(true));

    let next = following_payer(&apart, &same, Some(mother)).unwrap();
    assert_eq!(next.representative_contact_id, Some(mother));
    assert_eq!(next.is_payer, Some(true));
}

#[test]
fn a_tab_that_shows_another_recipient_is_stale() {
    let (mother, father) = (Uuid::from_u128(1), Uuid::from_u128(2));
    let father_receives = Recipient {
        recipient: Some(RECIPIENT_SELF.into()),
        representative_contact_id: Some(father),
        ..Recipient::default()
    };
    let email = json!({ "recipient_email": "a@gmx.de" });
    let email = email.as_object().unwrap();
    let shows = |kind: &str, parent: Option<Uuid>| json!({ "invoice_recipient": kind, "representative_id": parent });
    let stored = Some(&father_receives);
    assert!(!recipient_changed_since(
        &shows("self", Some(father)),
        stored,
        &father_receives,
        email
    ));
    assert!(recipient_changed_since(
        &shows("self", Some(mother)),
        stored,
        &father_receives,
        email
    ));
    assert!(recipient_changed_since(
        &shows("third_party", None),
        stored,
        &father_receives,
        email
    ));
    assert!(recipient_changed_since(
        &shows("", None),
        stored,
        &father_receives,
        email
    ));
    let choice = json!({ "recipient_representative_id": mother });
    assert!(!recipient_changed_since(
        &shows("self", Some(mother)),
        stored,
        &father_receives,
        choice.as_object().unwrap()
    ));
    let unnamed = Recipient {
        representative_contact_id: None,
        ..father_receives.clone()
    };
    assert!(!recipient_changed_since(
        &shows("self", Some(father)),
        Some(&unnamed),
        &father_receives,
        email
    ));
}

fn third_party_payer(first: &str, last: &str) -> Declaration {
    Declaration {
        payer_kind: lead_payer::PAYER_KIND_THIRD_PARTY.into(),
        payer_type: Some("person".into()),
        first_name: Some(first.into()),
        last_name: Some(last.into()),
        ..Declaration::default()
    }
}

#[test]
fn answers_are_validated_and_dependent_data_cleared() {
    let person = apply(
        &Recipient::default(),
        &body(json!({
            "invoice_recipient": "third_party",
            "recipient_type": "person",
            "recipient_first_name": "  Viktor ",
            "recipient_last_name": "Zahler",
            "recipient_country": "de",
            "recipient_relationship_kind": "friend",
            "recipient_relationship": "kept only for other",
            "recipient_email": "viktor@example.com",
        })),
    )
    .unwrap();
    assert_eq!(person.first_name.as_deref(), Some("Viktor"));
    assert_eq!(person.country.as_deref(), Some("DE"));
    assert_eq!(person.relationship, None);
    assert_eq!(person.name().as_deref(), Some("Viktor Zahler"));
    assert_eq!(person.is_payer, Some(true));
    let unticked = apply(
        &person,
        &body(json!({ "invoice_recipient_is_payer": false })),
    )
    .unwrap();
    assert_eq!(unticked.is_payer, Some(false));
    let cleared = apply(
        &unticked,
        &body(json!({ "invoice_recipient_is_payer": null })),
    )
    .unwrap();
    assert_eq!(cleared.is_payer, Some(true));
    let none = apply(&person, &body(json!({ "invoice_recipient": null }))).unwrap();
    assert_eq!(none.is_payer, None);

    let organisation = apply(
        &person,
        &body(json!({
            "recipient_type": "organisation",
            "recipient_organisation_name": "Beispiel GmbH",
            "recipient_payment_reason": "Arbeitgeber übernimmt die Rechnung",
        })),
    )
    .unwrap();
    assert_eq!(organisation.first_name, None);
    assert_eq!(organisation.relationship_kind, None);
    assert_eq!(organisation.name().as_deref(), Some("Beispiel GmbH"));

    let paying = apply(
        &organisation,
        &body(json!({ "invoice_recipient_is_payer": true })),
    )
    .unwrap();
    assert_eq!(paying.payment_reason, None);

    let own = apply(&organisation, &body(json!({ "invoice_recipient": "self" }))).unwrap();
    assert_eq!(
        own,
        Recipient {
            recipient: Some("self".into()),
            is_payer: Some(true),
            ..Recipient::default()
        }
    );
    let own = apply(
        &own,
        &body(json!({ "recipient_email": "rechnung@example.com" })),
    )
    .unwrap();
    assert_eq!(own.email.as_deref(), Some("rechnung@example.com"));

    for (key, value) in [
        ("invoice_recipient", json!("insurer")),
        ("invoice_recipient_is_payer", json!("yes")),
        ("recipient_type", json!("company")),
        ("recipient_country", json!("Germany")),
        ("recipient_email", json!("no-at-sign")),
        ("recipient_relationship_kind", json!("cousin")),
        ("recipient_zip", json!("1".repeat(21))),
        ("unknown", json!("x")),
    ] {
        assert!(
            apply(&Recipient::default(), &body(json!({ key: value }))).is_err(),
            "{key}"
        );
    }
}

#[test]
fn section_seven_follows_the_answers() {
    let payer = third_party_payer("Viktor", "Zahler");
    let own = Recipient {
        recipient: Some("self".into()),
        is_payer: Some(false),
        email: Some("rechnung@example.com".into()),
        ..Recipient::default()
    };
    assert_eq!(
        SectionSeven::of_recipient(&own, &payer),
        SectionSeven {
            invoice_to: Some("self".into()),
            invoice_email: Some("rechnung@example.com".into()),
            ..SectionSeven::default()
        }
    );
    let paying = Recipient {
        recipient: Some("third_party".into()),
        is_payer: Some(true),
        recipient_type: Some("person".into()),
        first_name: Some("Viktor".into()),
        last_name: Some("Zahler".into()),
        ..Recipient::default()
    };
    assert_eq!(
        SectionSeven::of_recipient(&paying, &payer)
            .invoice_to
            .as_deref(),
        Some("payer")
    );
    assert_eq!(
        SectionSeven::of_recipient(&paying, &Declaration::default()).invoice_to,
        None
    );
    let other = Recipient {
        recipient: Some("third_party".into()),
        is_payer: Some(false),
        recipient_type: Some("organisation".into()),
        organisation_name: Some("Beispiel GmbH".into()),
        street: Some("Hauptstraße 1".into()),
        zip: Some("10115".into()),
        city: Some("Berlin".into()),
        country: Some("DE".into()),
        ..Recipient::default()
    };
    let section = SectionSeven::of_recipient(&other, &Declaration::default());
    assert_eq!(section.invoice_to.as_deref(), Some("other"));
    assert_eq!(section.invoice_name.as_deref(), Some("Beispiel GmbH"));
    assert_eq!(section.invoice_city.as_deref(), Some("Berlin"));
}

#[test]
fn rows_made_from_section_seven_read_back_as_before() {
    let own_payer = Declaration {
        payer_kind: lead_payer::PAYER_KIND_SELF.into(),
        ..Declaration::default()
    };
    let own = LeadRecipient {
        answers: Recipient {
            recipient: Some("self".into()),
            is_payer: Some(true),
            email: Some("rechnung@example.com".into()),
            from_section_seven: true,
            ..Recipient::default()
        },
        parent_removed: false,
    };
    assert_eq!(
        own.section_seven(&own_payer),
        SectionSeven {
            invoice_to: Some("self".into()),
            invoice_email: Some("rechnung@example.com".into()),
            ..SectionSeven::default()
        }
    );
    assert!(payer_fits(&own.answers, Some(&own_payer), false));

    let other = LeadRecipient {
        answers: Recipient {
            recipient: Some("third_party".into()),
            is_payer: Some(false),
            street: Some("Nebenweg 2".into()),
            zip: Some("10115".into()),
            city: Some("Berlin".into()),
            country: Some("DE".into()),
            email: Some("rechnung@example.com".into()),
            legacy_name: Some("Mia Muster".into()),
            from_section_seven: true,
            ..Recipient::default()
        },
        parent_removed: false,
    };
    assert_eq!(
        other.section_seven(&own_payer),
        SectionSeven {
            invoice_to: Some("other".into()),
            invoice_name: Some("Mia Muster".into()),
            invoice_address_supplement: None,
            invoice_street: Some("Nebenweg 2".into()),
            invoice_zip: Some("10115".into()),
            invoice_city: Some("Berlin".into()),
            invoice_country: Some("DE".into()),
            invoice_email: Some("rechnung@example.com".into()),
        }
    );
    assert!(missing(&other.answers).is_empty());
    assert_eq!(other.answers.name().as_deref(), Some("Mia Muster"));

    let mut viktor = third_party_payer("Viktor", "Zahler");
    viktor.street = Some("Zahlerweg 1".into());
    viktor.email = Some("viktor@example.com".into());
    let paying = LeadRecipient {
        answers: Recipient {
            recipient: Some("third_party".into()),
            is_payer: Some(true),
            recipient_type: Some("person".into()),
            first_name: Some("Viktor".into()),
            last_name: Some("Zahler".into()),
            street: Some("Zahlerweg 1".into()),
            email: Some("viktor@example.com".into()),
            from_section_seven: true,
            ..Recipient::default()
        },
        parent_removed: false,
    };
    assert_eq!(
        paying.section_seven(&viktor),
        SectionSeven {
            invoice_to: Some("payer".into()),
            ..SectionSeven::default()
        }
    );
    assert!(payer_fits(&paying.answers, Some(&viktor), false));

    let removed = LeadRecipient {
        parent_removed: true,
        ..own.clone()
    };
    assert_eq!(removed.section_seven(&own_payer), SectionSeven::default());

    let mut declaration = own_payer.clone();
    other.section_seven(&own_payer).write_to(&mut declaration);
    assert_eq!(declaration.invoice_name.as_deref(), Some("Mia Muster"));
    assert_eq!(
        SectionSeven::of_declaration(&declaration),
        other.section_seven(&own_payer)
    );
    assert_eq!(
        SectionSeven::default().changed_keys(&SectionSeven::of_declaration(&declaration)),
        [
            "invoice_to",
            "invoice_name",
            "invoice_street",
            "invoice_zip",
            "invoice_city",
            "invoice_country",
            "invoice_email"
        ]
    );
}

#[test]
fn an_answer_ends_the_reading_of_an_older_request() {
    let older = Recipient {
        recipient: Some("third_party".into()),
        is_payer: Some(false),
        city: Some("Berlin".into()),
        legacy_name: Some("Mia Muster".into()),
        from_section_seven: true,
        ..Recipient::default()
    };
    let email = apply(
        &older,
        &body(json!({ "recipient_email": "mia@example.com" })),
    )
    .unwrap();
    assert!(!email.from_section_seven);
    assert_eq!(email.legacy_name.as_deref(), Some("Mia Muster"));
    let typed = apply(
        &older,
        &body(json!({
            "recipient_type": "person",
            "recipient_first_name": "Mia",
            "recipient_last_name": "Muster",
        })),
    )
    .unwrap();
    assert_eq!(typed.legacy_name, None);
    assert_eq!(typed.name().as_deref(), Some("Mia Muster"));
    let own = apply(&older, &body(json!({ "invoice_recipient": "self" }))).unwrap();
    assert_eq!(own.legacy_name, None);
}

#[test]
fn the_payer_must_fit_the_answers() {
    let own_payer = Declaration {
        payer_kind: lead_payer::PAYER_KIND_SELF.into(),
        ..Declaration::default()
    };
    let viktor = third_party_payer("Viktor", "Zahler");
    let answers = |recipient: &str, is_payer: bool| Recipient {
        recipient: Some(recipient.into()),
        is_payer: Some(is_payer),
        ..Recipient::default()
    };
    assert!(payer_fits(&answers("self", true), Some(&own_payer), false));
    assert!(!payer_fits(&answers("self", true), Some(&viktor), false));
    assert!(payer_fits(&answers("self", true), Some(&viktor), true));
    assert!(!payer_fits(
        &answers("self", false),
        Some(&own_payer),
        false
    ));
    assert!(payer_fits(&answers("self", false), Some(&viktor), false));
    assert!(!payer_fits(
        &answers("third_party", true),
        Some(&viktor),
        false
    ));
    assert!(!payer_fits(
        &answers("third_party", true),
        Some(&own_payer),
        false
    ));
    assert!(payer_fits(
        &answers("third_party", false),
        Some(&own_payer),
        false
    ));
    let mut recipient = answers("third_party", false);
    recipient.recipient_type = Some("person".into());
    recipient.first_name = Some("viktor".into());
    recipient.last_name = Some("ZAHLER".into());
    assert!(!payer_fits(&recipient, Some(&viktor), false));
    recipient.is_payer = Some(true);
    assert!(payer_fits(&recipient, Some(&viktor), false));
    assert!(!payer_fits(&answers("self", false), Some(&viktor), true));
    recipient.first_name = Some("Mia".into());
    assert!(!payer_fits(&recipient, Some(&viktor), false));
    recipient.is_payer = Some(false);
    assert!(payer_fits(&recipient, Some(&viktor), false));
    assert!(!payer_fits(&answers("self", true), None, false));
    assert!(!payer_fits(&Recipient::default(), Some(&own_payer), false));
}

#[test]
fn missing_keys_follow_the_form() {
    assert_eq!(missing(&Recipient::default()), ["invoice_recipient"]);
    let mut recipient = Recipient {
        recipient: Some("self".into()),
        ..Recipient::default()
    };
    assert_eq!(missing(&recipient), ["invoice_recipient_is_payer"]);
    recipient.is_payer = Some(true);
    assert!(missing(&recipient).is_empty());
    let mut third = Recipient {
        recipient: Some("third_party".into()),
        ..Recipient::default()
    };
    assert_eq!(
        missing(&third),
        [
            "recipient_type",
            "recipient_street",
            "recipient_zip",
            "recipient_city",
            "recipient_country",
            "invoice_recipient_is_payer",
        ]
    );
    third.recipient_type = Some("person".into());
    third.is_payer = Some(false);
    third.relationship_kind = Some("other".into());
    assert_eq!(
        missing(&third),
        [
            "recipient_first_name",
            "recipient_last_name",
            "recipient_street",
            "recipient_zip",
            "recipient_city",
            "recipient_country",
            "recipient_relationship",
        ]
    );
    third.recipient_type = Some("organisation".into());
    assert_eq!(
        missing(&third),
        [
            "recipient_organisation_name",
            "recipient_street",
            "recipient_zip",
            "recipient_city",
            "recipient_country",
            "recipient_payment_reason",
        ]
    );
    third.is_payer = Some(true);
    assert_eq!(
        missing(&third),
        [
            "recipient_organisation_name",
            "recipient_legal_form",
            "recipient_contact_name",
            "recipient_street",
            "recipient_zip",
            "recipient_city",
            "recipient_country"
        ]
    );
    third.legal_form = Some("GmbH".into());
    third.contact_name = Some("  ".into());
    assert_eq!(
        missing(&third),
        [
            "recipient_organisation_name",
            "recipient_contact_name",
            "recipient_street",
            "recipient_zip",
            "recipient_city",
            "recipient_country"
        ]
    );
    third.contact_name = None;
    third.legal_form = None;
    third.is_payer = Some(false);
    assert!(!missing(&third).contains(&"recipient_legal_form"));
    assert!(!missing(&third).contains(&"recipient_contact_name"));
}

fn parent(
    n: u128,
    slot: &'static str,
    login: Option<Uuid>,
    country: &str,
) -> super::super::lead_representatives::Representative {
    super::super::lead_representatives::Representative {
        id: Uuid::from_u128(n),
        slot: Some(slot),
        role: "legal_representative",
        relation: Some("parent".into()),
        first_name: format!("Parent{n}"),
        last_name: "Test".into(),
        date_of_birth: None,
        email: Some(format!("parent{n}@example.com")),
        phone: None,
        login_user_ids: login.into_iter().collect(),
        has_data: false,
        extras: super::super::lead_representatives::Extras {
            country: Some(country.into()),
            ..Default::default()
        },
    }
}

#[test]
fn me_is_the_signed_in_parent_and_the_country_is_a_code() {
    let viewer = Uuid::from_u128(99);
    let representation = super::super::lead_representatives::Representation {
        minor: true,
        representatives: vec![
            parent(1, "rep1", None, "DE"),
            parent(2, "rep2", Some(viewer), "Ukraine"),
        ],
        ..Default::default()
    };
    let mut recipient = apply(
        &Recipient::default(),
        &body(json!({ "invoice_recipient": "self" })),
    )
    .unwrap();
    assert!(parent_choice_missing(&recipient, &representation));
    default_parent_to_viewer(&mut recipient, &representation, viewer);
    assert_eq!(
        recipient.representative_contact_id,
        Some(Uuid::from_u128(2))
    );
    resolve_parent(&mut recipient, &representation).unwrap();
    assert_eq!(recipient.country.as_deref(), Some("UA"));
    assert!(!parent_choice_missing(&recipient, &representation));

    let mut chosen = apply(
        &Recipient::default(),
        &body(json!({
            "invoice_recipient": "self",
            "recipient_representative_id": Uuid::from_u128(1).to_string(),
        })),
    )
    .unwrap();
    default_parent_to_viewer(&mut chosen, &representation, viewer);
    assert_eq!(chosen.representative_contact_id, Some(Uuid::from_u128(1)));
    let mut stranger = apply(
        &Recipient::default(),
        &body(json!({ "invoice_recipient": "self" })),
    )
    .unwrap();
    default_parent_to_viewer(&mut stranger, &representation, Uuid::from_u128(7));
    assert_eq!(stranger.representative_contact_id, None);
    let mut foreign = apply(
        &Recipient::default(),
        &body(json!({
            "invoice_recipient": "self",
            "recipient_representative_id": Uuid::from_u128(5).to_string(),
        })),
    )
    .unwrap();
    assert!(resolve_parent(&mut foreign, &representation).is_err());
}

#[test]
fn the_recipient_who_pays_is_recorded_as_the_payer() {
    let adult = super::super::lead_representatives::Representation::default();
    let self_pays = apply(
        &Recipient::default(),
        &body(json!({ "invoice_recipient": "self" })),
    )
    .unwrap();
    assert_eq!(
        payer_input_for_recipient(&self_pays, &adult, None),
        Some(json!({ "payer_kind": "self" }))
    );
    let self_declaration = Declaration {
        payer_kind: lead_payer::PAYER_KIND_SELF.into(),
        ..Declaration::default()
    };
    assert_eq!(
        payer_input_for_recipient(&self_pays, &adult, Some(&self_declaration)),
        None
    );
    let not_paying = apply(
        &Recipient::default(),
        &body(json!({ "invoice_recipient": "self", "invoice_recipient_is_payer": false })),
    )
    .unwrap();
    assert_eq!(payer_input_for_recipient(&not_paying, &adult, None), None);

    let minor = super::super::lead_representatives::Representation {
        minor: true,
        representatives: vec![parent(1, "rep1", None, "DE"), parent(2, "rep2", None, "DE")],
        ..Default::default()
    };
    assert_eq!(payer_input_for_recipient(&self_pays, &minor, None), None);
    let mut to_parent = apply(
        &Recipient::default(),
        &body(json!({
            "invoice_recipient": "self",
            "recipient_representative_id": Uuid::from_u128(2).to_string(),
        })),
    )
    .unwrap();
    resolve_parent(&mut to_parent, &minor).unwrap();
    assert_eq!(
        payer_input_for_recipient(&to_parent, &minor, Some(&self_declaration)),
        Some(json!({
            "payer_kind": "representative",
            "payer_representative_id": Uuid::from_u128(2),
        }))
    );

    let person = apply(
        &Recipient::default(),
        &body(json!({
            "invoice_recipient": "third_party",
            "recipient_type": "person",
            "recipient_first_name": "Olga",
            "recipient_last_name": "Muster",
            "recipient_street": "Weg 1",
            "recipient_zip": "10115",
            "recipient_city": "Berlin",
            "recipient_country": "DE",
            "recipient_email": "olga@example.com",
            "recipient_relationship_kind": "friend",
        })),
    )
    .unwrap();
    let first = payer_input_for_recipient(&person, &adult, Some(&self_declaration)).unwrap();
    assert_eq!(first["payer_kind"], "third_party");
    assert_eq!(first["payer_type"], "person");
    assert_eq!(first["first_name"], "Olga");
    assert_eq!(first["last_name"], "Muster");
    assert_eq!(first["relationship_kind"], "friend");
    assert_eq!(first["street"], "Weg 1");
    assert_eq!(first["country"], "DE");
    assert_eq!(first["email"], "olga@example.com");
    assert!(first.get("citizenships").is_none());
    assert_eq!(
        payer_input_for_recipient(&person, &adult, Some(&third_party_payer("Olga", "Muster"))),
        None
    );
    assert_eq!(
        payer_input_for_recipient(&person, &adult, Some(&third_party_payer("Old", "Payer"))),
        None
    );

    let organisation = apply(
        &Recipient::default(),
        &body(json!({
            "invoice_recipient": "third_party",
            "recipient_type": "organisation",
            "recipient_organisation_name": "Muster GmbH",
        })),
    )
    .unwrap();
    let input = payer_input_for_recipient(&organisation, &adult, None).unwrap();
    assert_eq!(input["payer_type"], "organisation");
    assert_eq!(input["organisation_name"], "Muster GmbH");
    assert!(input.get("first_name").is_none());
    let unnamed = apply(
        &Recipient::default(),
        &body(json!({ "invoice_recipient": "third_party", "recipient_type": "person" })),
    )
    .unwrap();
    assert_eq!(payer_input_for_recipient(&unnamed, &adult, None), None);
    for input in [first, input] {
        assert!(serde_json::from_value::<lead_payer::PortalPayerInput>(input).is_ok());
    }
}

#[test]
fn the_patient_side_replaces_a_third_party_payer_only_when_it_would_pay() {
    let adult = super::super::lead_representatives::Representation::default();
    let third = third_party_payer("Old", "Payer");
    let self_declaration = Declaration {
        payer_kind: lead_payer::PAYER_KIND_SELF.into(),
        ..Declaration::default()
    };
    let self_pays = apply(
        &Recipient::default(),
        &body(json!({ "invoice_recipient": "self" })),
    )
    .unwrap();
    assert!(replaces_third_party_payer(&self_pays, &adult, Some(&third)));
    assert!(!replaces_third_party_payer(&self_pays, &adult, None));
    assert!(!replaces_third_party_payer(
        &self_pays,
        &adult,
        Some(&self_declaration)
    ));
    let not_paying = apply(
        &Recipient::default(),
        &body(json!({ "invoice_recipient": "self", "invoice_recipient_is_payer": false })),
    )
    .unwrap();
    assert!(!replaces_third_party_payer(
        &not_paying,
        &adult,
        Some(&third)
    ));
    let other = apply(
        &Recipient::default(),
        &body(json!({
            "invoice_recipient": "third_party",
            "recipient_type": "person",
            "recipient_first_name": "Olga",
            "recipient_last_name": "Muster",
        })),
    )
    .unwrap();
    assert!(!replaces_third_party_payer(&other, &adult, Some(&third)));
}
