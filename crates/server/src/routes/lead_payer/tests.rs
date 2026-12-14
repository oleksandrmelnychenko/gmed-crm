use super::*;

fn input(kind: &str) -> DeclarationInput {
    DeclarationInput {
        payer_kind: kind.to_string(),
        payer_representative_id: None,
        acts_on_own_account: Some(true),
        beneficial_owner_name: None,
        beneficial_owner_note: None,
        source_of_funds: Some("employment".into()),
        source_of_funds_description: None,
        source_of_funds_document_id: None,
        payer_type: None,
        organisation_name: None,
        first_name: Some(" Erika ".into()),
        last_name: Some("Muster".into()),
        date_of_birth: Some("1970-05-01".into()),
        place_of_birth: None,
        address_supplement: None,
        street: Some("Hauptstr. 1".into()),
        zip: Some("10115".into()),
        city: Some("Berlin".into()),
        country: Some("de".into()),
        citizenships: vec!["de".into(), "AT".into()],
        relationship_kind: None,
        relationship: Some("Tochter".into()),
        email: Some("erika@example.org".into()),
        phone: None,
        messenger: None,
        payer_informed: true,
        self_funds_source: (kind == PAYER_KIND_SELF).then(|| Some("income".into())),
        self_funds_description: None,
        invoice_vat_id: None,
        invoice_tax_number: None,
        organisation_legal_form: None,
        organisation_register_number: None,
    }
}

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 10, 3).unwrap()
}

fn now() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-10-03T09:20:00Z")
        .unwrap()
        .with_timezone(&Utc)
}

fn from_input(input: &DeclarationInput) -> Result<Declaration, &'static str> {
    declaration_from_input(input, None, today())
}

fn from_portal(
    previous: Option<&Declaration>,
    input: &PortalPayerInput,
) -> Result<Declaration, &'static str> {
    declaration_from_portal(previous, input, today(), now())
}

#[test]
fn staff_cannot_transfer_patient_consents_to_a_new_payer() {
    let mut previous = from_input(&input("third_party")).unwrap();
    previous.contact_consent_at = Some(now());
    previous.cost_estimate_consent_at = Some(now());
    let mut next = previous.clone();
    next.street = Some("New address 1".into());
    next.keep_patient_consents(Some(&previous));
    assert_eq!(next.contact_consent_at, Some(now()));
    next.last_name = Some("Another".into());
    next.keep_patient_consents(Some(&previous));
    assert_eq!(next.contact_consent_at, None);
    assert_eq!(next.cost_estimate_consent_at, None);
    assert!(
        changed_json_fields(&previous.to_json(), &next.to_json()).contains(&"last_name".into())
    );
}

#[test]
fn self_payer_needs_only_the_source_of_funds() {
    let declaration = from_input(&input("self")).unwrap();
    assert!(declaration.first_name.is_none(), "third-party data dropped");
    assert!(declaration.citizenships.is_empty());
    assert_eq!(declaration.self_funds_entered_by.as_deref(), Some("staff"));
    assert!(declaration.missing().is_empty());
    let mut unstated = input("self");
    unstated.self_funds_source = None;
    let declaration = from_input(&unstated).unwrap();
    assert_eq!(declaration.source_of_funds, None);
    assert_eq!(declaration.missing(), [PayerReason::SourceOfFundsMissing]);
}

#[test]
fn other_source_of_funds_needs_a_description() {
    let mut value = input("self");
    value.self_funds_source = Some(Some("other".into()));
    let declaration = from_input(&value).unwrap();
    assert_eq!(declaration.missing(), [PayerReason::SourceOfFundsMissing]);
    value.self_funds_description = Some(Some("Stipendium".into()));
    assert!(from_input(&value).unwrap().missing().is_empty());
    let mut third = input("third_party");
    third.source_of_funds = Some("other".into());
    let declaration = from_input(&third).unwrap();
    assert!(
        declaration
            .missing()
            .contains(&PayerReason::SourceOfFundsMissing)
    );
    third.source_of_funds_description = Some("Stipendium".into());
    assert!(
        !from_input(&third)
            .unwrap()
            .missing()
            .contains(&PayerReason::SourceOfFundsMissing)
    );
}

#[test]
fn third_party_payer_is_normalized_and_needs_identity() {
    let declaration = from_input(&input("third_party")).unwrap();
    assert_eq!(declaration.first_name.as_deref(), Some("Erika"));
    assert_eq!(declaration.country.as_deref(), Some("DE"));
    assert_eq!(declaration.citizenships, ["DE", "AT"]);
    assert_eq!(declaration.missing(), [PayerReason::PayerNotInformed]);
    assert!(informed(declaration).missing().is_empty());
    let mut incomplete = input("third_party");
    incomplete.citizenships.clear();
    let declaration = informed(from_input(&incomplete).unwrap());
    assert_eq!(
        declaration.missing(),
        [PayerReason::PayerIdentityIncomplete]
    );
}

fn informed(mut declaration: Declaration) -> Declaration {
    declaration.payer_informed_at = Some(Utc::now());
    declaration.payer_informed_by = Some(Uuid::nil());
    declaration
}

#[test]
fn a_left_out_own_account_answer_keeps_the_stored_one() {
    let mut no = input("self");
    no.acts_on_own_account = Some(false);
    no.beneficial_owner_name = Some("Viktor Zahler".into());
    let stored = from_input(&no).unwrap();
    let mut silent = input("self");
    silent.acts_on_own_account = None;
    silent.beneficial_owner_name = Some("Viktor Zahler".into());
    let kept = declaration_from_input(&silent, Some(&stored), today()).unwrap();
    assert!(!kept.acts_on_own_account);
    assert_eq!(kept.beneficial_owner_name.as_deref(), Some("Viktor Zahler"));
    let fresh = from_input(&silent).unwrap();
    assert!(fresh.acts_on_own_account);
    assert!(!fresh.own_account_answered);
}

#[test]
fn beneficial_owner_is_required_when_not_on_own_account() {
    let mut value = input("self");
    value.acts_on_own_account = Some(false);
    let declaration = from_input(&value).unwrap();
    assert_eq!(declaration.missing(), [PayerReason::BeneficialOwnerMissing]);
    value.acts_on_own_account = Some(true);
    value.beneficial_owner_name = Some("Someone".into());
    let declaration = from_input(&value).unwrap();
    assert!(declaration.beneficial_owner_name.is_none());
}

#[test]
fn invalid_values_are_rejected() {
    let mut value = input("someone");
    assert_eq!(from_input(&value), Err("payer_kind_invalid"));
    value = input("third_party");
    value.source_of_funds = Some("lottery".into());
    assert_eq!(from_input(&value), Err("source_of_funds_invalid"));
    value = input("third_party");
    value.country = Some("Germany".into());
    assert_eq!(from_input(&value), Err("payer_country_invalid"));
    value = input("third_party");
    value.date_of_birth = Some("2030-01-01".into());
    assert_eq!(from_input(&value), Err("payer_date_of_birth_invalid"));
    value = input("third_party");
    value.email = Some("no-at-sign".into());
    assert_eq!(from_input(&value), Err("payer_email_invalid"));
    let stored = from_input(&input("third_party")).unwrap();
    value = input("third_party");
    value.email = Some(" ERIKA@example.org ".into());
    let kept = declaration_from_input(&value, Some(&stored), today()).unwrap();
    assert_eq!(kept.email.as_deref(), Some("ERIKA@example.org"));
    assert_eq!(portal_field_of("payer_email_domain_no_mail"), "payer_email");
    value = input("third_party");
    value.phone = Some("+49 12".into());
    assert_eq!(from_input(&value), Err("payer_phone_invalid"));
    assert_eq!(portal_field_of("payer_phone_invalid"), "payer_phone");
    value.phone = Some("+49 (30) 123-456".into());
    assert!(from_input(&value).is_ok());
}

#[test]
fn a_legacy_payer_phone_is_kept_and_a_changed_one_is_checked() {
    let mut value = input("third_party");
    value.phone = Some("12".into());
    let mut stored = from_input(&input("third_party")).unwrap();
    stored.phone = Some("12".into());
    value.city = Some("Wien".into());
    let kept = declaration_from_input(&value, Some(&stored), today()).unwrap();
    assert_eq!(kept.phone.as_deref(), Some("12"));
    assert_eq!(kept.city.as_deref(), Some("Wien"));
    value.phone = Some("123".into());
    assert_eq!(
        declaration_from_input(&value, Some(&stored), today()),
        Err("payer_phone_invalid")
    );
    assert!(is_valid_payer_phone(" +43 1 5555 "));
    assert!(!is_valid_payer_phone("abc"));
    assert!(!is_valid_payer_phone("tel. 0301234567"));
}

#[test]
fn the_payers_names_and_city_follow_the_shared_rule() {
    let mut value = input("third_party");
    value.first_name = Some("  Anna   Maria ".into());
    let saved = from_input(&value).unwrap();
    assert_eq!(saved.first_name.as_deref(), Some("Anna Maria"));
    value.last_name = Some("x".repeat(101));
    assert_eq!(from_input(&value), Err("payer_field_too_long"));
    value = input("third_party");
    value.city = Some("y".repeat(121));
    assert_eq!(from_input(&value), Err("payer_field_too_long"));
    let mut stored = from_input(&input("third_party")).unwrap();
    stored.last_name = Some("x".repeat(150));
    value = input("third_party");
    value.last_name = Some("x".repeat(150));
    value.city = Some("Wien".into());
    assert!(declaration_from_input(&value, Some(&stored), today()).is_ok());
}

#[test]
fn a_cosmetic_correction_of_the_name_is_the_same_payer() {
    let stored = from_input(&input("third_party")).unwrap();
    let mut corrected = stored.clone();
    corrected.first_name = Some("erika ".into());
    corrected.last_name = Some(" MUSTER".into());
    assert!(stored.same_payer(&corrected));
    corrected.first_name = Some("Anna-Maria".into());
    let mut spaced = corrected.clone();
    spaced.first_name = Some("Anna  Maria".into());
    assert!(corrected.same_payer(&spaced));
    assert!(same_payer_key(&corrected.payer_key(), &spaced.payer_key()));
    let raw_link_key = json!([
        PAYER_TYPE_PERSON,
        Value::Null,
        " Erika ",
        "Muster",
        "1970-05-01"
    ]);
    assert!(same_payer_key(&raw_link_key, &stored.payer_key()));
    let mut another = stored.clone();
    another.last_name = Some("Mustermann".into());
    assert!(!stored.same_payer(&another));
    let mut born = stored.clone();
    born.date_of_birth = NaiveDate::from_ymd_opt(1971, 5, 1);
    assert!(!stored.same_payer(&born));
    let mut organisation = stored.clone();
    organisation.payer_type = Some("company".into());
    assert!(!stored.same_payer(&organisation));
}

fn third_party_state(document: CostAssumptionDocument) -> PayerState {
    PayerState {
        declaration: Some(informed(from_input(&input("third_party")).unwrap())),
        cost_assumption: document,
        lead_citizenships: vec!["UA".into()],
        ..PayerState::default()
    }
}

#[test]
fn a_paying_parent_of_the_minor_signs_no_separate_cost_assumption() {
    let parent = PayerState {
        paying_parent: true,
        ..third_party_state(CostAssumptionDocument::default())
    };
    assert_eq!(
        parent.agency_gate(false),
        [PayerReason::ClientOrderSignatureMissing]
    );
    assert!(parent.agency_gate(true).is_empty());
    assert!(!parent.cost_assumption_required());
    assert!(third_party_state(CostAssumptionDocument::default()).cost_assumption_required());

    let mut uninformed = parent.clone();
    if let Some(declaration) = uninformed.declaration.as_mut() {
        declaration.payer_informed_at = None;
    }
    assert!(uninformed.readiness().reasons.is_empty());

    let gone = PayerState {
        declaration: Some(Declaration {
            payer_kind: PAYER_KIND_REPRESENTATIVE.to_string(),
            payer_representative_id: Some(Uuid::nil()),
            source_of_funds: Some("employment".into()),
            ..from_input(&input("self")).unwrap()
        }),
        ..PayerState::default()
    };
    assert_eq!(
        gone.readiness().reasons,
        [PayerReason::PayerRepresentativeMissing]
    );

    let minor_self = PayerState {
        declaration: Some(from_input(&input("self")).unwrap()),
        minor_self: true,
        ..PayerState::default()
    };
    assert!(
        minor_self
            .readiness()
            .reasons
            .contains(&PayerReason::PayerRepresentativeMissing)
    );
    let adult_self = PayerState {
        minor_self: false,
        ..minor_self.clone()
    };
    assert!(
        !adult_self
            .readiness()
            .reasons
            .contains(&PayerReason::PayerRepresentativeMissing)
    );
}

#[test]
fn third_party_gate_waits_for_the_client_and_the_signed_cost_assumption() {
    let missing = third_party_state(CostAssumptionDocument::default());
    assert_eq!(
        missing.agency_gate(false),
        [
            PayerReason::ClientOrderSignatureMissing,
            PayerReason::CostAssumptionMissing
        ]
    );
    let outdated = third_party_state(CostAssumptionDocument {
        document_id: Some(Uuid::nil()),
        signed_at: Some(Utc::now()),
        current: false,
        terms_only: false,
    });
    assert_eq!(
        outdated.agency_gate(true),
        [PayerReason::CostAssumptionOutdated]
    );
    let stale_terms = third_party_state(CostAssumptionDocument {
        document_id: Some(Uuid::nil()),
        signed_at: None,
        current: false,
        terms_only: true,
    });
    assert_eq!(
        stale_terms.agency_gate(true),
        [PayerReason::CostAssumptionTermsOutdated]
    );
    let unsigned = third_party_state(CostAssumptionDocument {
        document_id: Some(Uuid::nil()),
        signed_at: None,
        current: true,
        terms_only: false,
    });
    assert_eq!(
        unsigned.agency_gate(true),
        [PayerReason::CostAssumptionUnsigned]
    );
    let signed = third_party_state(CostAssumptionDocument {
        document_id: Some(Uuid::nil()),
        signed_at: Some(Utc::now()),
        current: true,
        terms_only: false,
    });
    assert!(signed.agency_gate(true).is_empty());
    let readiness = signed.readiness();
    assert!(readiness.ready_for_conversion());
    assert_eq!(readiness.aml_countries, ["UA", "DE", "AT"]);
}

#[test]
fn missing_declaration_blocks_and_is_the_default() {
    let state = PayerState::default();
    assert_eq!(state.agency_gate(true), [PayerReason::DeclarationMissing]);
    assert!(!PayerReadiness::default().ready_for_conversion());
    let mut checks = Vec::new();
    let mut reasons = Vec::new();
    PayerReadiness::default().extend(&mut checks, &mut reasons);
    assert_eq!(reasons, ["Payer declaration is missing"]);
    assert_eq!(checks[0]["passed"], false);
    assert_eq!(checks[1]["passed"], true);
}

fn portal(kind: &str) -> PortalPayerInput {
    PortalPayerInput {
        payer_kind: kind.to_string(),
        ..PortalPayerInput::default()
    }
}

#[test]
fn the_cabinet_answers_the_own_account_question() {
    let unanswered = from_portal(None, &portal("self")).unwrap();
    assert!(!unanswered.own_account_answered);
    assert_eq!(
        portal_missing_own_account(Some(&unanswered)),
        ["payer_own_account"]
    );
    assert_eq!(portal_missing_own_account(None), ["payer_own_account"]);
    assert!(unanswered.portal_json()["acts_on_own_account"].is_null());

    let mut answer = portal("self");
    answer.acts_on_own_account = Some(false);
    answer.beneficial_owner = Some("  ".into());
    let no = from_portal(Some(&unanswered), &answer).unwrap();
    assert!(no.own_account_answered);
    assert!(!no.acts_on_own_account);
    assert_eq!(
        portal_missing_own_account(Some(&no)),
        ["payer_beneficial_owner"]
    );
    answer.beneficial_owner = Some(" Viktor Zahler, 06.05.1970, Wien ".into());
    let named = from_portal(Some(&no), &answer).unwrap();
    assert_eq!(
        named.beneficial_owner_name.as_deref(),
        Some("Viktor Zahler, 06.05.1970, Wien")
    );
    assert!(portal_missing_own_account(Some(&named)).is_empty());
    assert_eq!(named.portal_json()["acts_on_own_account"], false);
    assert_eq!(
        named.portal_json()["beneficial_owner"],
        "Viktor Zahler, 06.05.1970, Wien"
    );

    let mut with_note = named.clone();
    with_note.beneficial_owner_note = Some("Onkel".into());
    let kept = from_portal(Some(&with_note), &portal("self")).unwrap();
    assert_eq!(kept, with_note);

    let mut yes = portal("self");
    yes.acts_on_own_account = Some(true);
    yes.beneficial_owner = Some("Viktor Zahler".into());
    let own = from_portal(Some(&with_note), &yes).unwrap();
    assert!(own.acts_on_own_account && own.own_account_answered);
    assert_eq!(own.beneficial_owner_name, None);
    assert_eq!(own.beneficial_owner_note, None);
    assert!(portal_missing_own_account(Some(&own)).is_empty());
    assert_eq!(own.portal_json()["acts_on_own_account"], true);
    assert!(own.portal_json()["beneficial_owner"].is_null());

    answer.beneficial_owner = Some("Erika Anders".into());
    let other = from_portal(Some(&with_note), &answer).unwrap();
    assert_eq!(other.beneficial_owner_name.as_deref(), Some("Erika Anders"));
    assert_eq!(other.beneficial_owner_note, None);

    answer.beneficial_owner = Some("x".repeat(LONG_TEXT_MAX + 1));
    let error = from_portal(None, &answer).unwrap_err();
    assert_eq!(portal_field_of(error), "payer_beneficial_owner");
}

#[test]
fn identity_key_changes_only_with_the_payer() {
    let declaration = from_input(&input("third_party")).unwrap();
    let mut other = declaration.clone();
    other.email = Some("new@example.org".into());
    other.source_of_funds = Some("savings".into());
    assert_eq!(declaration.identity_key(), other.identity_key());
    other.last_name = Some("Anders".into());
    assert_ne!(declaration.identity_key(), other.identity_key());

    let company = from_input(&organisation("company", "Beispiel GmbH")).unwrap();
    let renamed = from_input(&organisation("company", "Beispiel Holding GmbH")).unwrap();
    let insurer = from_input(&organisation("insurance", "Beispiel GmbH")).unwrap();
    assert_ne!(company.identity_key(), renamed.identity_key());
    assert_ne!(company.identity_key(), insurer.identity_key());
    assert_ne!(company.identity_key(), declaration.identity_key());
}

#[test]
fn the_kind_of_organisation_names_no_other_payer() {
    let company = from_input(&organisation("organisation", "Beispiel AG")).unwrap();
    let insurer = from_input(&organisation("insurance", "Beispiel AG")).unwrap();
    let renamed = from_input(&organisation("insurance", "Anders AG")).unwrap();
    assert!(company.same_payer(&insurer));
    assert!(company.same_identity(&insurer));
    assert!(same_payer_key(&company.payer_key(), &insurer.payer_key()));
    assert!(!company.same_payer(&renamed));
    let person = from_input(&input("third_party")).unwrap();
    assert!(!person.same_payer(&company));
}

#[test]
fn a_cosmetic_correction_keeps_the_identity() {
    let stored = from_input(&input("third_party")).unwrap();
    let mut corrected = stored.clone();
    corrected.first_name = stored
        .first_name
        .as_deref()
        .map(|name| format!("{} ", name.to_uppercase()));
    corrected.street = stored
        .street
        .as_deref()
        .map(|street| street.replace(' ', "  "));
    assert_ne!(stored.identity_key(), corrected.identity_key());
    assert!(stored.same_identity(&corrected));
    let mut moved = stored.clone();
    moved.city = Some("Graz".into());
    assert!(!stored.same_identity(&moved));
    let mut other = stored.clone();
    other.last_name = Some("Anders".into());
    assert!(!stored.same_identity(&other));
    let company = from_input(&organisation("company", "Beispiel GmbH")).unwrap();
    let spaced = from_input(&organisation("company", " beispiel  gmbh")).unwrap();
    assert!(company.same_identity(&spaced));
    assert!(!company.same_identity(&stored));
}

#[test]
fn a_value_added_where_none_was_completes_the_same_payer() {
    let full = from_input(&input("third_party")).unwrap();
    let mut sparse = full.clone();
    sparse.date_of_birth = None;
    sparse.street = None;
    sparse.zip = None;
    sparse.city = Some("  ".into());
    assert!(sparse.same_payer(&full));
    assert!(sparse.same_identity(&full));
    assert!(!full.same_payer(&sparse));
    assert!(!full.same_identity(&sparse));
    let snapshot = json!([
        PAYER_TYPE_PERSON,
        Value::Null,
        "Erika",
        "Muster",
        Value::Null
    ]);
    assert!(same_payer_key(&snapshot, &full.payer_key()));
    assert!(!same_payer_key(&full.payer_key(), &snapshot));
    let mut unnamed = full.clone();
    unnamed.first_name = None;
    assert!(!unnamed.same_payer(&full));
    let mut untyped = full.clone();
    untyped.payer_type = None;
    assert!(!untyped.same_payer(&full));
    let at = Utc::now();
    let mut previous = sparse.clone();
    previous.contact_consent_at = Some(at);
    previous.cost_estimate_consent_at = Some(at);
    let mut next = full.clone();
    next.keep_patient_consents(Some(&previous));
    assert_eq!(
        (next.contact_consent_at, next.cost_estimate_consent_at),
        (Some(at), Some(at))
    );
    let mut previous = full.clone();
    previous.contact_consent_at = Some(at);
    let mut moved = full.clone();
    moved.date_of_birth = NaiveDate::from_ymd_opt(1971, 5, 1);
    moved.keep_patient_consents(Some(&previous));
    assert_eq!(moved.contact_consent_at, None);
}

fn organisation(payer_type: &str, name: &str) -> DeclarationInput {
    DeclarationInput {
        payer_type: Some(Some(payer_type.into())),
        organisation_name: Some(Some(name.into())),
        ..input("third_party")
    }
}

#[test]
fn an_organisation_payer_has_a_name_and_a_seat_and_no_person_data() {
    let mut value = organisation("company", " Beispiel GmbH ");
    value.date_of_birth = Some("not a date".into());
    value.place_of_birth = Some("Wien".into());
    value.citizenships = vec!["XX".into()];
    let declaration = from_input(&value).unwrap();
    assert!(declaration.is_organisation());
    assert_eq!(declaration.payer_type.as_deref(), Some("company"));
    assert_eq!(
        declaration.organisation_name.as_deref(),
        Some("Beispiel GmbH")
    );
    assert_eq!(declaration.first_name, None);
    assert_eq!(declaration.last_name, None);
    assert_eq!(declaration.date_of_birth, None);
    assert_eq!(declaration.place_of_birth, None);
    assert!(declaration.citizenships.is_empty());
    assert_eq!(declaration.street.as_deref(), Some("Hauptstr. 1"));
    assert_eq!(declaration.country.as_deref(), Some("DE"));
    assert_eq!(declaration.email.as_deref(), Some("erika@example.org"));
    assert_eq!(declaration.payer_name().as_deref(), Some("Beispiel GmbH"));
    assert_eq!(declaration.to_json()["organisation_name"], "Beispiel GmbH");
    assert_eq!(declaration.missing(), [PayerReason::PayerNotInformed]);
    assert!(informed(declaration).missing().is_empty());

    let mut no_seat = organisation("insurance", "Beispiel Versicherung AG");
    no_seat.city = None;
    assert_eq!(
        informed(from_input(&no_seat).unwrap()).missing(),
        [PayerReason::PayerIdentityIncomplete]
    );
    let unnamed = informed(from_input(&organisation("organisation", " ")).unwrap());
    assert_eq!(unnamed.payer_name(), None);
    assert_eq!(unnamed.missing(), [PayerReason::PayerIdentityIncomplete]);

    let person = from_input(&organisation("person", "Beispiel GmbH")).unwrap();
    assert!(!person.is_organisation());
    assert_eq!(person.organisation_name, None);
    assert_eq!(person.payer_name().as_deref(), Some("Erika Muster"));

    let mut own = organisation("company", "Beispiel GmbH");
    own.payer_kind = PAYER_KIND_SELF.into();
    own.relationship_kind = Some(Some("employer".into()));
    let own = from_input(&own).unwrap();
    assert_eq!(own.payer_type, None);
    assert_eq!(own.organisation_name, None);
    assert_eq!(own.relationship_kind, None);
    assert_eq!(own.street, None);

    assert_eq!(
        from_input(&organisation("club", "Beispiel e. V.")),
        Err("payer_type_invalid")
    );
    assert_eq!(
        from_input(&organisation("company", &"x".repeat(SHORT_TEXT_MAX + 1))),
        Err("payer_organisation_name_too_long")
    );
}

#[test]
fn a_staff_save_keeps_what_its_body_leaves_out() {
    let mut first = organisation("company", "Beispiel GmbH");
    first.relationship_kind = Some(Some("employer".into()));
    let stored = from_input(&first).unwrap();

    let kept = declaration_from_input(&input("third_party"), Some(&stored), today()).unwrap();
    assert_eq!(kept.payer_type.as_deref(), Some("company"));
    assert_eq!(kept.organisation_name.as_deref(), Some("Beispiel GmbH"));
    assert_eq!(kept.relationship_kind.as_deref(), Some("employer"));
    assert_eq!(kept.first_name, None, "still an organisation");
    assert_eq!(kept, stored);

    let mut cleared = input("third_party");
    cleared.payer_type = Some(None);
    cleared.relationship_kind = Some(None);
    let person = declaration_from_input(&cleared, Some(&stored), today()).unwrap();
    assert_eq!(person.payer_type.as_deref(), Some(PAYER_TYPE_PERSON));
    assert_eq!(person.organisation_name, None);
    assert_eq!(person.relationship_kind, None);
    assert_eq!(person.first_name.as_deref(), Some("Erika"));

    let own = from_input(&input("self")).unwrap();
    let named = declaration_from_input(&input("third_party"), Some(&own), today()).unwrap();
    assert_eq!(named.payer_type.as_deref(), Some(PAYER_TYPE_PERSON));

    let body: DeclarationInput =
        serde_json::from_value(json!({ "payer_kind": "third_party" })).unwrap();
    assert!(body.payer_type.is_none());
    assert!(body.organisation_name.is_none());
    assert!(body.relationship_kind.is_none());
    let body: DeclarationInput = serde_json::from_value(json!({
        "payer_kind": "third_party",
        "payer_type": null,
        "organisation_name": "Beispiel GmbH",
        "relationship_kind": "friend"
    }))
    .unwrap();
    assert_eq!(body.payer_type, Some(None));
    assert_eq!(body.organisation_name, Some(Some("Beispiel GmbH".into())));
    assert_eq!(body.relationship_kind, Some(Some("friend".into())));
    assert!(
        serde_json::from_value::<DeclarationInput>(json!({
            "payer_kind": "third_party",
            "contact_consent_at": "2026-10-03T09:20:00Z"
        }))
        .is_err()
    );
}

#[test]
fn the_relationship_is_a_kind_and_words_only_for_other() {
    let mut value = input("third_party");
    value.relationship_kind = Some(Some("parent".into()));
    let declaration = from_input(&value).unwrap();
    assert_eq!(declaration.relationship_kind.as_deref(), Some("parent"));
    assert_eq!(
        declaration.relationship, None,
        "the words belong to `other`"
    );
    assert_eq!(
        declaration.relationship_label().as_deref(),
        Some("Elternteil")
    );

    value.relationship_kind = Some(Some("other".into()));
    let declaration = from_input(&value).unwrap();
    assert_eq!(declaration.relationship.as_deref(), Some("Tochter"));
    assert_eq!(declaration.relationship_label().as_deref(), Some("Tochter"));

    let earlier = from_input(&input("third_party")).unwrap();
    assert_eq!(earlier.relationship_kind, None);
    assert_eq!(earlier.relationship.as_deref(), Some("Tochter"));

    value.relationship_kind = Some(Some("neighbour".into()));
    assert_eq!(from_input(&value), Err("payer_relationship_kind_invalid"));
}

fn portal_person() -> PortalPayerInput {
    PortalPayerInput {
        first_name: Some("Viktor".into()),
        last_name: Some("Zahler".into()),
        citizenships: vec!["AT".into()],
        ..portal("third_party")
    }
}

#[test]
fn the_cabinet_names_a_person_or_an_organisation_and_what_is_missing() {
    let person = from_portal(None, &portal_person()).unwrap();
    assert_eq!(person.payer_type.as_deref(), Some(PAYER_TYPE_PERSON));
    assert_eq!(
        portal_missing(Some(&person)),
        [
            "payer_relationship_kind",
            "payer_contact_consent",
            "payer_cost_estimate_consent"
        ]
    );

    let mut answer = portal_person();
    answer.relationship_kind = Some("other".into());
    answer.contact_consent = Some(true);
    let other = from_portal(Some(&person), &answer).unwrap();
    assert_eq!(
        portal_missing(Some(&other)),
        ["payer_relationship", "payer_cost_estimate_consent"]
    );
    answer.relationship = Some(" Nachbar ".into());
    let mut complete = from_portal(Some(&other), &answer).unwrap();
    assert_eq!(complete.relationship.as_deref(), Some("Nachbar"));
    assert_eq!(
        portal_missing(Some(&complete)),
        ["payer_cost_estimate_consent"]
    );
    complete.cost_estimate_consent_at = Some(
        DateTime::parse_from_rfc3339("2026-10-06T09:00:00Z")
            .unwrap()
            .with_timezone(&Utc),
    );
    assert!(portal_missing(Some(&complete)).is_empty());
    let same = from_portal(Some(&complete), &answer).unwrap();
    assert_eq!(
        same.cost_estimate_consent_at,
        complete.cost_estimate_consent_at
    );
    assert!(portal_payload(Some(&same), true)["cost_estimate_consent_at"].is_string());
    assert!(
        same.portal_json().get("cost_estimate_consent_at").is_none(),
        "not part of the marker of the answer"
    );

    let company = PortalPayerInput {
        payer_type: Some("company".into()),
        organisation_name: Some("Beispiel GmbH".into()),
        ..portal_person()
    };
    let organisation = from_portal(Some(&complete), &company).unwrap();
    assert!(organisation.is_organisation());
    assert_eq!(organisation.first_name, None);
    assert_eq!(organisation.last_name, None);
    assert!(organisation.citizenships.is_empty());
    assert_eq!(organisation.cost_estimate_consent_at, None);
    assert_eq!(
        portal_missing(Some(&organisation)),
        [
            "payer_relationship_kind",
            "payer_country",
            "payer_contact_consent",
            "payer_cost_estimate_consent"
        ]
    );
    let shown = organisation.portal_json();
    assert_eq!(shown["payer_type"], "company");
    assert_eq!(shown["organisation_name"], "Beispiel GmbH");
    assert!(shown["relationship_kind"].is_null());
    assert!(shown["contact_consent_at"].is_null());

    let unnamed = PortalPayerInput {
        payer_type: Some("organisation".into()),
        relationship_kind: Some("business_partner".into()),
        country: Some("de".into()),
        contact_consent: Some(true),
        ..portal("third_party")
    };
    let insurer = from_portal(None, &unnamed).unwrap();
    assert_eq!(
        portal_missing(Some(&insurer)),
        ["payer_organisation_name", "payer_cost_estimate_consent"]
    );
    let shown = insurer.portal_json();
    assert_eq!(shown["relationship_kind"], "business_partner");
    assert_eq!(shown["contact_consent_at"], "2026-10-03T09:20:00Z");

    assert_eq!(
        from_portal(
            None,
            &PortalPayerInput {
                payer_type: Some("insurance".into()),
                ..portal("third_party")
            }
        ),
        Err("payer_type_invalid")
    );

    for (refused, code, field) in [
        (
            PortalPayerInput {
                payer_type: Some("club".into()),
                ..portal("third_party")
            },
            "payer_type_invalid",
            "payer_type",
        ),
        (
            PortalPayerInput {
                payer_type: Some("company".into()),
                organisation_name: Some("x".repeat(SHORT_TEXT_MAX + 1)),
                ..portal("third_party")
            },
            "payer_organisation_name_too_long",
            "payer_organisation_name",
        ),
        (
            PortalPayerInput {
                relationship_kind: Some("neighbour".into()),
                ..portal("third_party")
            },
            "payer_relationship_kind_invalid",
            "payer_relationship_kind",
        ),
    ] {
        let error = from_portal(None, &refused).unwrap_err();
        assert_eq!((error, portal_field_of(error)), (code, field));
    }
}

#[test]
fn the_contact_consent_is_recorded_once_and_belongs_to_the_named_payer() {
    let later = now() + chrono::Duration::hours(2);
    let save = |previous: &Declaration, input: &PortalPayerInput| {
        declaration_from_portal(Some(previous), input, today(), later).unwrap()
    };
    let mut answer = portal_person();
    answer.contact_consent = Some(true);
    let agreed = from_portal(None, &answer).unwrap();
    assert_eq!(agreed.contact_consent_at, Some(now()));

    assert_eq!(save(&agreed, &answer), agreed);
    answer.contact_consent = None;
    answer.street = Some("Zahlweg 7".into());
    assert_eq!(save(&agreed, &answer).contact_consent_at, Some(now()));

    answer.last_name = Some("Anders".into());
    assert_eq!(save(&agreed, &answer).contact_consent_at, None);
    answer.contact_consent = Some(true);
    let other = save(&agreed, &answer);
    assert_eq!(other.contact_consent_at, Some(later));

    answer.contact_consent = Some(false);
    assert_eq!(save(&other, &answer).contact_consent_at, None);
    let mut own = portal("self");
    own.contact_consent = Some(true);
    assert_eq!(save(&agreed, &own).contact_consent_at, None);
}

#[test]
fn the_order_payer_record_and_the_card_projection_name_the_third_party_only() {
    let third_party = informed(from_input(&input("third_party")).unwrap());
    let record = third_party
        .order_payer_record(Some("Notiz".into()), Some("GmbH"))
        .unwrap();
    assert_eq!(record.contact_name.as_deref(), Some("Erika Muster"));
    assert_eq!(
        organisation_full_name("Müller und Söhne Spedition".into(), Some(" GmbH ")),
        "Müller und Söhne Spedition GmbH"
    );
    assert_eq!(
        organisation_full_name("Müller GmbH".into(), Some("gmbh")),
        "Müller GmbH"
    );
    assert_eq!(
        organisation_full_name("Müller GmbH & Co. KG".into(), Some("GmbH & Co. KG")),
        "Müller GmbH & Co. KG"
    );
    assert_eq!(
        organisation_full_name("Stadt Köln".into(), None),
        "Stadt Köln"
    );
    assert_eq!(record.contact_relationship.as_deref(), Some("Tochter"));
    assert_eq!(record.address_country.as_deref(), Some("DE"));
    assert_eq!(record.notes.as_deref(), Some("Notiz"));
    assert_eq!(record.payer_role.as_deref(), Some(PAYER_ROLE_COST_BEARER));
    let mut nameless = third_party.clone();
    nameless.first_name = None;
    nameless.last_name = None;
    assert!(nameless.order_payer_record(None, None).is_none());
    assert!(
        from_input(&input("self"))
            .unwrap()
            .order_payer_record(None, None)
            .is_none()
    );

    let card = third_party.billing_json();
    assert_eq!(card["name"], "Erika Muster");
    assert_eq!(card["payer_type"], "person");
    assert!(card["payer_informed_at"].is_string());
    for key in [
        "date_of_birth",
        "place_of_birth",
        "citizenships",
        "source_of_funds",
        "acts_on_own_account",
        "beneficial_owner_name",
    ] {
        assert!(card.get(key).is_none(), "{key} must not be shown");
    }
    let own = from_input(&input("self")).unwrap().billing_json();
    assert_eq!(own["payer_kind"], "self");
    assert!(own["name"].is_null());
    assert!(own["payer_type"].is_null());
}

fn patch(body: Value) -> PortalBillingPatch {
    PortalBillingPatch::parse(&body).unwrap()
}

fn refused_field(result: Result<Declaration, PortalBillingError>) -> String {
    match result {
        Err(PortalBillingError::Invalid { field, .. }) => field,
        other => panic!("not refused: {other:?}"),
    }
}

#[test]
fn the_billing_patch_names_the_refused_key_and_clears_what_depends_on_an_answer() {
    for (body, field) in [
        (json!({ "invoice_vat_id": "DE123" }), "invoice_vat_id"),
        (json!({ "via_third_party": "yes" }), "via_third_party"),
        (json!({ "invoice_city": 7 }), "invoice_city"),
        (json!([]), "body"),
    ] {
        match PortalBillingPatch::parse(&body) {
            Err(PortalBillingError::Invalid { field: named, .. }) => assert_eq!(named, field),
            other => panic!("{body} accepted: {other:?}"),
        }
    }

    for key in [
        "invoice_to",
        "invoice_name",
        "invoice_street",
        "invoice_zip",
        "invoice_city",
        "invoice_country",
        "invoice_email",
    ] {
        match PortalBillingPatch::parse(&json!({ key: "self" })) {
            Err(PortalBillingError::Invalid { field, message }) => {
                assert_eq!(field, key);
                assert_eq!(message, "Unknown field");
            }
            other => panic!("{key} accepted: {other:?}"),
        }
    }
    let own = from_input(&input("self")).unwrap();
    let derived = Declaration {
        invoice_to: Some("other".into()),
        invoice_name: Some("Anna Muster".into()),
        invoice_city: Some("Berlin".into()),
        ..own.clone()
    };
    let kept = apply_billing_patch(&derived, &patch(json!({ "payment_method": "cash" }))).unwrap();
    assert_eq!(kept.invoice_to.as_deref(), Some("other"));
    assert_eq!(kept.invoice_name.as_deref(), Some("Anna Muster"));
    assert_eq!(kept.invoice_city.as_deref(), Some("Berlin"));
    for (body, field) in [
        (json!({ "payment_method": "cheque" }), "payment_method"),
        (json!({ "account_country": "Austria" }), "account_country"),
        (
            json!({ "via_third_party_details": "x".repeat(LONG_TEXT_MAX + 1) }),
            "via_third_party_details",
        ),
    ] {
        assert_eq!(
            refused_field(apply_billing_patch(&own, &patch(body))),
            field
        );
    }

    let transfer = apply_billing_patch(
        &own,
        &patch(json!({
            "payment_method": "bank_transfer",
            "account_country": "de",
            "account_holder": "Anna Muster",
            "bank_name": "Musterbank",
            "via_third_party": true,
            "via_third_party_details": " Mein Bruder überweist.\r\n "
        })),
    )
    .unwrap();
    assert_eq!(transfer.account_country.as_deref(), Some("DE"));
    assert_eq!(
        transfer.via_third_party_details.as_deref(),
        Some("Mein Bruder überweist.")
    );
    assert_eq!(
        transfer.payment_route_flags(),
        ["third_party_payment"],
        "a transfer through a third person is flagged"
    );
    let cash = apply_billing_patch(
        &transfer,
        &patch(json!({ "payment_method": "cash", "via_third_party": false })),
    )
    .unwrap();
    assert_eq!(cash.account_country, None);
    assert_eq!(cash.account_holder, None);
    assert_eq!(cash.bank_name, None);
    assert_eq!(cash.via_third_party, Some(false));
    assert_eq!(cash.via_third_party_details, None);
    assert_eq!(cash.payment_route_flags(), ["cash_payment"]);
    assert!(
        apply_billing_patch(
            &cash,
            &patch(json!({ "payment_method": "other", "payment_method_details": "Scheck" })),
        )
        .is_err()
    );
    let other = Declaration {
        payment_method: Some("other".into()),
        payment_method_details: Some("Scheck".into()),
        ..cash.clone()
    };
    assert_eq!(
        portal_missing_billing(Some(&other), PaymentRouteBy::Patient),
        ["payment_method"]
    );
    assert_eq!(other.payment_route_flags(), ["other_method"]);
    assert!(apply_billing_patch(&other, &patch(json!({ "payment_method": "crypto" }))).is_err());
    let crypto = Declaration {
        payment_method: Some("crypto".into()),
        payment_method_details: None,
        ..other.clone()
    };
    assert_eq!(crypto.payment_route_flags(), ["crypto_payment"]);
    assert!(
        from_input(&input("self"))
            .unwrap()
            .payment_route_flags()
            .is_empty()
    );

    let mut taxed = crypto.clone();
    taxed.invoice_vat_id = Some("DE123456789".into());
    assert_eq!(taxed.billing_marker_value(), crypto.billing_marker_value());
    assert_ne!(cash.billing_marker_value(), crypto.billing_marker_value());
    assert!(!patch(json!({})).touches_payment_route());
    assert!(patch(json!({ "bank_name": null })).touches_payment_route());
}

#[test]
fn the_billing_sections_survive_every_save_and_follow_the_named_payer() {
    let mut stored = apply_billing_patch(
        &from_input(&input("third_party")).unwrap(),
        &patch(json!({
            "payment_method": "card",
            "account_country": "AT",
            "account_holder": "Erika Muster",
            "via_third_party": false
        })),
    )
    .unwrap();
    stored.invoice_to = Some("payer".into());

    let kept = declaration_from_input(&input("third_party"), Some(&stored), today()).unwrap();
    assert_eq!(kept, stored);
    let mut with_tax = input("third_party");
    with_tax.invoice_vat_id = Some(Some(" DE123456789 ".into()));
    with_tax.invoice_tax_number = Some(Some("12/345/67890".into()));
    let taxed = declaration_from_input(&with_tax, Some(&stored), today()).unwrap();
    assert_eq!(taxed.invoice_vat_id.as_deref(), Some("DE123456789"));
    assert_eq!(taxed.invoice_tax_number.as_deref(), Some("12/345/67890"));
    assert_eq!(taxed.payment_method.as_deref(), Some("card"));
    let mut cleared = input("third_party");
    cleared.invoice_vat_id = Some(None);
    let cleared = declaration_from_input(&cleared, Some(&taxed), today()).unwrap();
    assert_eq!(cleared.invoice_vat_id, None);
    assert_eq!(cleared.invoice_tax_number.as_deref(), Some("12/345/67890"));
    let mut too_long = input("third_party");
    too_long.invoice_vat_id = Some(Some("x".repeat(INVOICE_VAT_ID_MAX + 1)));
    assert_eq!(
        declaration_from_input(&too_long, Some(&taxed), today()),
        Err("invoice_vat_id_too_long")
    );
    let body: DeclarationInput = serde_json::from_value(json!({
        "payer_kind": "third_party",
        "invoice_vat_id": null
    }))
    .unwrap();
    assert_eq!(body.invoice_vat_id, Some(None));
    assert!(body.invoice_tax_number.is_none());
    assert!(
        serde_json::from_value::<DeclarationInput>(json!({
            "payer_kind": "third_party",
            "invoice_to": "self"
        }))
        .is_err()
    );

    let mut renamed = input("third_party");
    renamed.last_name = Some("Anders".into());
    let other = declaration_from_input(&renamed, Some(&taxed), today()).unwrap();
    assert_eq!(other.invoice_to.as_deref(), Some("payer"));
    assert_eq!(other.payment_method, None);
    assert_eq!(other.account_holder, None);
    assert_eq!(other.via_third_party, None);
    assert_eq!(other.invoice_vat_id.as_deref(), Some("DE123456789"));
    let mut moved = input("third_party");
    moved.street = Some("Zahlweg 7".into());
    let moved = declaration_from_input(&moved, Some(&taxed), today()).unwrap();
    assert_eq!(moved.payment_method.as_deref(), Some("card"));

    let own = declaration_from_input(&input("self"), Some(&taxed), today()).unwrap();
    assert_eq!(own.invoice_to, None);
    assert_eq!(own.payment_method, None);
    assert_eq!(own.invoice_vat_id.as_deref(), Some("DE123456789"));
    let other_address = Declaration {
        invoice_to: Some("other".into()),
        invoice_name: Some("Beispiel GmbH".into()),
        ..taxed.clone()
    };
    let own = from_portal(Some(&other_address), &portal("self")).unwrap();
    assert_eq!(own.invoice_to.as_deref(), Some("other"));
    assert_eq!(own.invoice_name.as_deref(), Some("Beispiel GmbH"));
    assert_eq!(own.payment_method, None);
    let again = from_portal(Some(&own), &portal_person()).unwrap();
    assert_eq!(again.payment_method, None);
    assert_eq!(again.invoice_to.as_deref(), Some("other"));
}

#[test]
fn the_adopted_identity_stays_with_the_same_payer_only() {
    let mut adopted = from_input(&input("third_party")).unwrap();
    adopted.identity_adopted_at = Some(now());
    adopted.identity_adopted_key = Some(adopted.payer_key());
    assert!(adopted.identity_adopted_for_current_payer());

    let kept = declaration_from_input(&input("third_party"), Some(&adopted), today()).unwrap();
    assert_eq!(kept, adopted);
    let mut readdressed = input("third_party");
    readdressed.email = Some("erika.neu@example.org".into());
    readdressed.phone = Some("+43 1 5550100".into());
    readdressed.street = Some("Neuweg 2".into());
    let readdressed = declaration_from_input(&readdressed, Some(&adopted), today()).unwrap();
    assert_eq!(readdressed.identity_adopted_at, Some(now()));
    assert!(readdressed.identity_adopted_for_current_payer());
    let billed =
        apply_billing_patch(&adopted, &patch(json!({ "via_third_party": false }))).unwrap();
    assert!(billed.identity_adopted_for_current_payer());

    let mut renamed = input("third_party");
    renamed.last_name = Some("Anders".into());
    let renamed = declaration_from_input(&renamed, Some(&adopted), today()).unwrap();
    assert_eq!(renamed.identity_adopted_at, None);
    assert_eq!(renamed.identity_adopted_key, None);
    assert!(!renamed.identity_adopted_for_current_payer());
    let mut younger = input("third_party");
    younger.date_of_birth = Some("1980-05-01".into());
    let younger = declaration_from_input(&younger, Some(&adopted), today()).unwrap();
    assert!(!younger.identity_adopted_for_current_payer());
    let mut company = input("third_party");
    company.payer_type = Some(Some("company".into()));
    company.organisation_name = Some(Some("Zahl GmbH".into()));
    let company = declaration_from_input(&company, Some(&adopted), today()).unwrap();
    assert_eq!(company.identity_adopted_at, None);
    let own = declaration_from_input(&input("self"), Some(&adopted), today()).unwrap();
    assert_eq!(own.identity_adopted_at, None);
    assert!(!own.identity_adopted_for_current_payer());
    let back = declaration_from_input(&input("third_party"), Some(&renamed), today()).unwrap();
    assert!(!back.identity_adopted_for_current_payer());

    let mut stale = adopted.clone();
    stale.last_name = Some("Anders".into());
    assert!(!stale.identity_adopted_for_current_payer());
}

#[test]
fn the_cabinet_needs_the_invoice_recipient_and_the_route_of_whoever_answers() {
    assert_eq!(
        portal_missing_billing(None, PaymentRouteBy::Patient),
        ["payment_method", "via_third_party"]
    );
    assert!(portal_missing_billing(None, PaymentRouteBy::Payer).is_empty());
    let own = from_input(&input("self")).unwrap();
    let other = apply_billing_patch(
        &own,
        &patch(json!({
            "payment_method": "bank_transfer",
            "via_third_party": true
        })),
    )
    .unwrap();
    assert_eq!(
        portal_missing_billing(Some(&other), PaymentRouteBy::Guardian),
        [
            "account_country",
            "account_holder",
            "bank_name",
            "via_third_party_details"
        ]
    );
    let card = apply_billing_patch(
        &other,
        &patch(json!({
            "payment_method": "card",
            "account_country": "DE",
            "via_third_party": false
        })),
    )
    .unwrap();
    assert_eq!(
        portal_missing_billing(Some(&card), PaymentRouteBy::Patient),
        ["account_holder"],
        "the bank is optional for a card"
    );
    let described = Declaration {
        payment_method: Some("other".into()),
        payment_method_details: None,
        ..card.clone()
    };
    assert_eq!(
        portal_missing_billing(Some(&described), PaymentRouteBy::Patient),
        ["payment_method"]
    );
    let complete =
        apply_billing_patch(&described, &patch(json!({ "payment_method": "cash" }))).unwrap();
    assert!(portal_missing_billing(Some(&complete), PaymentRouteBy::Patient).is_empty());

    let shown = complete.billing_portal_json(PaymentRouteBy::Patient, Some("Anna Muster"));
    assert_eq!(shown["payer_declared"], false);
    assert_eq!(shown["payment_route_by"], "patient");
    assert_eq!(shown["account_holder_suggestion"], "Anna Muster");
    assert_eq!(shown["payment_method"], "cash");
    assert!(shown.get("invoice_vat_id").is_none());
    let staff = complete.billing_staff_json(PaymentRouteBy::Patient);
    assert_eq!(staff["compliance_flags"], json!(["cash_payment"]));
    assert!(staff["invoice_vat_id"].is_null());
    assert!(staff.get("payer_declared").is_none());
    let empty = portal_billing_payload(None, PaymentRouteBy::Payer, None);
    assert!(empty["invoice_to"].is_null());
    assert_eq!(empty["payment_route_by"], "payer");
    assert!(empty["account_holder_suggestion"].is_null());
    let hidden = complete.billing_portal_json(PaymentRouteBy::Payer, None);
    for key in [
        "payment_method",
        "payment_method_details",
        "account_country",
        "account_holder",
        "bank_name",
        "via_third_party",
        "via_third_party_details",
    ] {
        assert!(hidden[key].is_null(), "{key}");
    }
    assert_eq!(hidden["payment_route_by"], "payer");
}

fn refused_funds(result: Result<Declaration, PortalFundsError>) -> &'static str {
    match result {
        Err(PortalFundsError::Invalid { field, .. }) => field,
        other => panic!("expected a refused field, got {other:?}"),
    }
}

fn set(value: &str) -> Option<Option<String>> {
    Some(Some(value.to_string()))
}

#[test]
fn the_self_payer_states_one_source_of_funds_and_staff_need_not_repeat_it() {
    let own = Declaration {
        payer_kind: PAYER_KIND_SELF.into(),
        ..Declaration::default()
    };
    assert!(own.missing().contains(&PayerReason::SourceOfFundsMissing));
    let stated = apply_funds_patch(
        &own,
        &PortalFundsPatch {
            funds_source: set(" income "),
            funds_description: set("  Gehalt als Lehrerin \n seit 2010  "),
            ..PortalFundsPatch::default()
        },
    )
    .unwrap();
    assert_eq!(stated.self_funds_source.as_deref(), Some("income"));
    assert_eq!(
        stated.self_funds_description.as_deref(),
        Some("Gehalt als Lehrerin \n seit 2010")
    );
    assert_eq!(
        changed_funds_fields(&own, &stated),
        ["funds_source", "funds_description"]
    );
    assert!(stated.source_of_funds_stated(None));
    assert!(
        !stated
            .missing()
            .contains(&PayerReason::SourceOfFundsMissing)
    );
    assert_eq!(stated.to_json()["self_funds_source"], "income");
    let other = apply_funds_patch(
        &stated,
        &PortalFundsPatch {
            funds_source: set("other"),
            funds_description: Some(None),
            ..PortalFundsPatch::default()
        },
    )
    .unwrap();
    assert!(!other.source_of_funds_stated(None));
    assert_ne!(stated.funds_marker_value(), other.funds_marker_value());

    for value in ["employment", "loan", "income,savings"] {
        assert_eq!(
            refused_funds(apply_funds_patch(
                &own,
                &PortalFundsPatch {
                    funds_source: set(value),
                    ..PortalFundsPatch::default()
                }
            )),
            "funds_source",
            "{value}"
        );
    }
    assert_eq!(
        refused_funds(apply_funds_patch(
            &own,
            &PortalFundsPatch {
                funds_description: set(&"x".repeat(2001)),
                ..PortalFundsPatch::default()
            }
        )),
        "funds_description"
    );
    assert!(matches!(
        apply_funds_patch(
            &own,
            &PortalFundsPatch {
                payer_funds_source: set("savings"),
                ..PortalFundsPatch::default()
            }
        ),
        Err(PortalFundsError::NotThirdParty)
    ));

    let resaved = declaration_from_input(&input(PAYER_KIND_SELF), Some(&stated), today()).unwrap();
    assert_eq!(resaved.self_funds_source, stated.self_funds_source);
    assert_eq!(
        resaved.self_funds_description,
        stated.self_funds_description
    );
    let third =
        declaration_from_input(&input(PAYER_KIND_THIRD_PARTY), Some(&stated), today()).unwrap();
    assert!(third.self_funds_source.is_none());
    assert!(third.self_funds_description.is_none());
}

#[test]
fn the_patient_states_what_he_knows_of_the_payers_funds_for_the_same_payer() {
    let third = from_input(&input(PAYER_KIND_THIRD_PARTY)).unwrap();
    assert!(matches!(
        apply_funds_patch(
            &third,
            &PortalFundsPatch {
                funds_source: set("savings"),
                ..PortalFundsPatch::default()
            }
        ),
        Err(PortalFundsError::NotSelf)
    ));
    let stated = apply_funds_patch(
        &third,
        &PortalFundsPatch {
            payer_funds_source: set("inheritance_gift"),
            payer_funds_description: set("Erbe der Großmutter"),
            ..PortalFundsPatch::default()
        },
    )
    .unwrap();
    assert_eq!(
        stated.payer_funds_source_stated.as_deref(),
        Some("inheritance_gift")
    );
    assert_eq!(
        changed_funds_fields(&third, &stated),
        ["payer_funds_source", "payer_funds_description"]
    );
    let funds = super::super::lead_funds::lead_funds(Some(&stated), None);
    assert_eq!(funds.relevant().sources, ["employment"], "staff's entry");
    assert_eq!(funds.relevant().entered_by, Some("staff"));
    assert!(funds.payer_stated_by_patient.is_some());
    assert_eq!(
        stated.to_json()["payer_funds_description_stated"],
        "Erbe der Großmutter"
    );
    let same =
        declaration_from_input(&input(PAYER_KIND_THIRD_PARTY), Some(&stated), today()).unwrap();
    assert_eq!(
        same.payer_funds_source_stated,
        stated.payer_funds_source_stated
    );
    let mut other_person = input(PAYER_KIND_THIRD_PARTY);
    other_person.first_name = Some("Mia".into());
    let other = declaration_from_input(&other_person, Some(&stated), today()).unwrap();
    assert!(other.payer_funds_source_stated.is_none());
    assert!(other.payer_funds_description_stated.is_none());
    let own = declaration_from_input(&input(PAYER_KIND_SELF), Some(&stated), today()).unwrap();
    assert!(own.payer_funds_source_stated.is_none());
}

#[test]
fn the_first_circle_is_spouse_parent_and_child() {
    let person = |kind: Option<&str>| Declaration {
        payer_kind: PAYER_KIND_THIRD_PARTY.into(),
        payer_type: Some(PAYER_TYPE_PERSON.into()),
        relationship_kind: kind.map(str::to_string),
        ..Declaration::default()
    };
    for kind in ["spouse", "parent", "child"] {
        assert!(!outside_first_circle(Some(&person(Some(kind)))), "{kind}");
    }
    for kind in [
        "sibling",
        "grandparent",
        "relative",
        "employer",
        "friend",
        "business_partner",
        "other",
    ] {
        assert!(outside_first_circle(Some(&person(Some(kind)))), "{kind}");
        assert!(RELATIONSHIP_KINDS.contains(&kind));
    }
    assert!(!outside_first_circle(Some(&person(None))));
    let company = Declaration {
        payer_type: Some("company".into()),
        ..person(Some("parent"))
    };
    assert!(outside_first_circle(Some(&company)));
    let own = Declaration {
        payer_kind: PAYER_KIND_SELF.into(),
        ..Declaration::default()
    };
    assert!(!outside_first_circle(Some(&own)));
    assert!(!outside_first_circle(None));
    let mut sister = input(PAYER_KIND_THIRD_PARTY);
    sister.relationship_kind = Some(Some("sibling".into()));
    let declaration = from_input(&sister).unwrap();
    assert_eq!(
        declaration.relationship_label().as_deref(),
        Some("Bruder/Schwester")
    );
    assert_eq!(
        stated_funds_source_label("asset_sale"),
        "Verkauf von Vermögenswerten"
    );
}

#[test]
fn a_third_party_needs_its_contact_data_and_keeps_its_messenger() {
    let bare = from_portal(None, &portal_person()).unwrap();
    assert_eq!(
        portal_missing_contact(Some(&bare)),
        ["payer_email", "payer_country"]
    );
    let mut answer = portal_person();
    answer.email = Some("viktor@example.com".into());
    answer.phone = Some("+49 30 1234".into());
    answer.messenger = Some(Some(" +49 170 5555 ".into()));
    answer.country = Some("at".into());
    answer.city = Some("Wien".into());
    let complete = from_portal(Some(&bare), &answer).unwrap();
    assert!(portal_missing_contact(Some(&complete)).is_empty());
    assert_eq!(complete.messenger.as_deref(), Some("+49 170 5555"));
    assert_eq!(complete.portal_json()["messenger"], "+49 170 5555");
    assert_eq!(complete.to_json()["messenger"], "+49 170 5555");
    let company = PortalPayerInput {
        payer_type: Some("company".into()),
        organisation_name: Some("Beispiel GmbH".into()),
        ..portal("third_party")
    };
    assert_eq!(
        portal_missing_contact(Some(&from_portal(None, &company).unwrap())),
        ["payer_email"]
    );
    assert!(portal_missing_contact(Some(&from_portal(None, &portal("self")).unwrap())).is_empty());
    assert!(portal_missing_contact(None).is_empty());
    let mut invalid = answer.clone();
    invalid.email = Some("no address".into());
    assert_eq!(
        declaration_from_portal(Some(&complete), &invalid, today(), now()),
        Err("payer_email_invalid")
    );
    let mut long = answer.clone();
    long.messenger = Some(Some("1".repeat(61)));
    assert_eq!(
        declaration_from_portal(Some(&complete), &long, today(), now()),
        Err("payer_messenger_too_long")
    );
    assert_eq!(
        portal_field_of("payer_messenger_too_long"),
        "payer_messenger"
    );
    let mut older = answer.clone();
    older.messenger = None;
    let kept = from_portal(Some(&complete), &older).unwrap();
    assert_eq!(kept.messenger, complete.messenger);
    let mut staff = input(PAYER_KIND_THIRD_PARTY);
    staff.first_name = Some("Viktor".into());
    staff.last_name = Some("Zahler".into());
    staff.date_of_birth = None;
    let resaved = declaration_from_input(&staff, Some(&complete), today()).unwrap();
    assert_eq!(resaved.messenger, complete.messenger);
    staff.messenger = Some(None);
    let cleared = declaration_from_input(&staff, Some(&complete), today()).unwrap();
    assert_eq!(cleared.messenger, None);
    let mut other = answer.clone();
    other.first_name = Some("Ben".into());
    other.messenger = None;
    let changed = from_portal(Some(&complete), &other).unwrap();
    assert_eq!(changed.messenger, None);
    assert!(portal_payload(Some(&complete), true)["messenger"].is_null());
    assert!(bare.portal_json().get("messenger").is_none());
}

#[test]
fn staff_correct_the_leads_own_record_of_the_funds() {
    let lead = Declaration {
        self_funds_source: Some("income".into()),
        self_funds_description: Some("Gehalt".into()),
        self_funds_entered_by: Some("lead".into()),
        source_of_funds: Some("savings".into()),
        ..from_input(&input(PAYER_KIND_SELF)).unwrap()
    };
    let mut staff = input(PAYER_KIND_SELF);
    staff.self_funds_source = None;
    staff.source_of_funds = Some("asset_sale".into());
    let kept = declaration_from_input(&staff, Some(&lead), today()).unwrap();
    assert_eq!(kept.self_funds_source.as_deref(), Some("income"));
    assert_eq!(kept.self_funds_entered_by.as_deref(), Some("lead"));
    assert_eq!(kept.source_of_funds.as_deref(), Some("savings"));
    assert!(kept.source_of_funds_stated(None));

    staff.self_funds_source = Some(Some("other".into()));
    staff.self_funds_description = Some(Some(" Verkauf eines Autos ".into()));
    let corrected = declaration_from_input(&staff, Some(&lead), today()).unwrap();
    assert_eq!(corrected.self_funds_source.as_deref(), Some("other"));
    assert_eq!(
        corrected.self_funds_description.as_deref(),
        Some("Verkauf eines Autos")
    );
    assert_eq!(corrected.self_funds_entered_by.as_deref(), Some("staff"));
    assert_eq!(corrected.to_json()["self_funds_entered_by"], "staff");
    let funds = super::super::lead_funds::lead_funds(Some(&corrected), None);
    assert_eq!(
        funds.relevant().text().as_deref(),
        Some("Sonstiges: Verkauf eines Autos")
    );
    let same = declaration_from_input(&staff, Some(&corrected), today()).unwrap();
    assert_eq!(same, corrected);
    staff.self_funds_source = Some(Some("employment".into()));
    assert_eq!(
        declaration_from_input(&staff, Some(&lead), today()),
        Err("self_funds_source_invalid")
    );
    staff.self_funds_source = Some(None);
    staff.self_funds_description = Some(None);
    let emptied = declaration_from_input(&staff, Some(&lead), today()).unwrap();
    assert_eq!(emptied.self_funds_entered_by, None);
    assert!(!emptied.source_of_funds_stated(None));
    assert_eq!(
        emptied.missing(),
        [PayerReason::SourceOfFundsMissing],
        "staff's earlier choice does not count"
    );

    let relabelled = apply_funds_patch(
        &corrected,
        &PortalFundsPatch {
            funds_description: Some(Some("Verkauf meines Autos".into())),
            ..PortalFundsPatch::default()
        },
    )
    .unwrap();
    assert_eq!(relabelled.self_funds_entered_by.as_deref(), Some("lead"));

    let mut third = input(PAYER_KIND_THIRD_PARTY);
    third.self_funds_source = Some(Some("income".into()));
    let third = declaration_from_input(&third, Some(&lead), today()).unwrap();
    assert_eq!(third.self_funds_source, None);
    assert_eq!(third.self_funds_entered_by, None);
}

#[test]
fn the_payers_statement_states_the_payers_funds() {
    let mut staff = input(PAYER_KIND_THIRD_PARTY);
    staff.source_of_funds = None;
    let declaration = informed(from_input(&staff).unwrap());
    assert!(
        declaration
            .missing_with(true, None)
            .contains(&PayerReason::SourceOfFundsMissing)
    );
    let sent = super::super::lead_funds::StatementFunds {
        sources: vec!["employment".into()],
        description: None,
    };
    assert!(
        !declaration
            .missing_with(true, Some(&sent))
            .contains(&PayerReason::SourceOfFundsMissing)
    );
    let patient_words = Declaration {
        payer_funds_source_stated: Some("savings".into()),
        payer_funds_description_stated: Some("Ersparnisse".into()),
        ..declaration.clone()
    };
    assert!(!patient_words.source_of_funds_stated(None));
    let stand_in = Declaration {
        source_of_funds: Some("savings".into()),
        ..declaration
    };
    assert!(stand_in.source_of_funds_stated(None));
    assert!(stand_in.missing_with(false, None).is_empty());
}
