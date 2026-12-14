use super::*;

#[test]
fn the_same_name_at_another_address_is_the_same_advance_recipient() {
    assert!(advance_names_same_person(
        Some("Anna Portal"),
        None,
        "  anna   PORTAL ",
        Some(PAYER_ROLE_INVOICE_ADDRESS),
    ));
    assert!(advance_names_same_person(
        Some("Anna Portal"),
        Some(PAYER_ROLE_CONTRACTING_PARTY),
        "Anna Portal",
        None,
    ));
    assert!(!advance_names_same_person(
        Some("Beispiel GmbH"),
        None,
        "Anna Portal",
        Some(PAYER_ROLE_INVOICE_ADDRESS),
    ));
    assert!(!advance_names_same_person(None, None, "Anna Portal", None));
    assert!(!advance_names_same_person(
        Some("Anna Portal"),
        Some(PAYER_ROLE_COST_BEARER),
        "Anna Portal",
        None,
    ));
    assert!(!advance_names_same_person(
        Some("Anna Portal"),
        None,
        "Anna Portal",
        Some(PAYER_ROLE_COST_BEARER),
    ));
}

#[test]
fn the_organisation_box_of_a_payer_contact_is_kept_with_its_name() {
    let input = |name: Option<&str>, organisation: Option<bool>| PayerInput {
        payer_contact_name: name.map(str::to_string),
        payer_patient_pid: None,
        payer_contact_is_organisation: organisation,
        ..PayerInput::default()
    };
    let record = payer_from_input(&input(Some(" Polartek Shipping "), Some(true)), None).unwrap();
    assert_eq!(record.contact_is_organisation, Some(true));
    assert_eq!(record.contact_is_organisation_shown(), Some(true));
    assert_eq!(
        record.to_audit_json()["payer_contact_is_organisation"],
        true
    );
    let without = payer_from_input(&input(None, Some(true)), None).unwrap();
    assert_eq!(without.contact_is_organisation, None);
    assert_eq!(without.contact_is_organisation_shown(), None);
    assert_eq!(
        contact_organisation_shown(Some("Beispiel GmbH".into()), None),
        Some(true)
    );
    assert_eq!(
        contact_organisation_shown(Some("Viktor Zahler".into()), None),
        Some(false)
    );
    assert_eq!(
        contact_organisation_shown(Some("Beispiel GmbH".into()), Some(false)),
        Some(false)
    );
    assert_eq!(
        contact_organisation_shown(Some("  ".into()), Some(true)),
        None
    );
    let mut older = payer_from_input(&input(Some("Polartek Shipping"), None), None).unwrap();
    older.keep_organisation_answer_of(&record);
    assert_eq!(older.contact_is_organisation, Some(true));
    let mut renamed = payer_from_input(&input(Some("Beispiel AG"), None), None).unwrap();
    renamed.keep_organisation_answer_of(&record);
    assert_eq!(renamed.contact_is_organisation, None);
    assert!(record.same_apart_from_organisation_box(&PayerRecord {
        contact_is_organisation: None,
        ..record.clone()
    }));
    assert!(!record.same_apart_from_organisation_box(&renamed));
}

#[test]
fn email_plausibility_rejects_obvious_typos() {
    assert!(is_plausible_email("max.muster@example.test"));
    assert!(!is_plausible_email("max.muster@example"));
    assert!(!is_plausible_email("max muster@example.test"));
    assert!(!is_plausible_email("@example.test"));
    assert!(!is_plausible_email("max@@example.test"));
    assert!(!is_plausible_email("max@example.test."));
}

#[test]
fn payer_input_is_normalized_and_validated() {
    let patient = Uuid::new_v4();
    let record = payer_from_input(
        &PayerInput {
            payer_contact_name: Some("  Ivan Zahler ".into()),
            payer_contact_email: Some(" ivan@example.test ".into()),
            payer_address_city: Some(" ".into()),
            payer_role: Some("cost_bearer".into()),
            ..PayerInput::default()
        },
        Some(patient),
    )
    .unwrap();
    assert_eq!(record.contact_name.as_deref(), Some("Ivan Zahler"));
    assert_eq!(record.contact_email.as_deref(), Some("ivan@example.test"));
    assert_eq!(record.address_city, None);

    let cleared = payer_from_input(
        &PayerInput {
            payer_notes: Some("left over".into()),
            payer_role: Some("cost_bearer".into()),
            ..PayerInput::default()
        },
        Some(patient),
    )
    .unwrap();
    assert_eq!(cleared, PayerRecord::default());

    for (input, code) in [
        (
            PayerInput {
                payer_contact_name: Some("Ivan".into()),
                payer_contact_email: Some("ivan@".into()),
                ..PayerInput::default()
            },
            "payer_email_invalid",
        ),
        (
            PayerInput {
                payer_patient_id: Some(Uuid::new_v4()),
                payer_patient_relation_id: Some(Uuid::new_v4()),
                ..PayerInput::default()
            },
            "payer_single_record",
        ),
        (
            PayerInput {
                payer_patient_id: Some(patient),
                ..PayerInput::default()
            },
            "payer_is_patient",
        ),
        (
            PayerInput {
                payer_contact_name: Some("Ivan".into()),
                payer_role: Some("guarantor".into()),
                ..PayerInput::default()
            },
            "payer_role_invalid",
        ),
    ] {
        assert_eq!(payer_from_input(&input, Some(patient)).unwrap_err().0, code);
    }
}

#[test]
fn the_declared_invoice_recipient_follows_section_7() {
    let addressee = |declaration: &lead_payer::Declaration| match DeclaredAddressee::of(declaration)
    {
        Some(DeclaredAddressee::Party) => "party".to_string(),
        Some(DeclaredAddressee::Named(name)) => name,
        None => "none".to_string(),
    };
    let own = lead_payer::Declaration {
        payer_kind: lead_payer::PAYER_KIND_SELF.into(),
        ..Default::default()
    };
    assert_eq!(addressee(&own), "party");
    let viktor = lead_payer::Declaration {
        payer_kind: lead_payer::PAYER_KIND_THIRD_PARTY.into(),
        payer_type: Some(lead_payer::PAYER_TYPE_PERSON.into()),
        first_name: Some("Viktor".into()),
        last_name: Some("Zahler".into()),
        ..Default::default()
    };
    assert_eq!(addressee(&viktor), "Viktor Zahler");
    for (invoice_to, name, expected) in [
        ("payer", None, "Viktor Zahler"),
        ("self", None, "party"),
        ("other", Some(" Beispiel GmbH "), "Beispiel GmbH"),
        ("other", None, "none"),
    ] {
        let declaration = lead_payer::Declaration {
            invoice_to: Some(invoice_to.into()),
            invoice_name: name.map(Into::into),
            ..viktor.clone()
        };
        assert_eq!(addressee(&declaration), expected, "{invoice_to}");
    }
    assert!(same_name(" Viktor  Zahler", "viktor zahler"));
    assert!(!same_name("", ""));
    assert!(!same_name("Viktor Zahler", "Viktoria Zahler"));
}
