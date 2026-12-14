mod changed_trusted_contact_tests {
    use super::super::*;

    const ID: &str = "7a4c2f1e-0000-4000-8000-000000000001";

    fn contact(id: &str, name: &str, phone: &str, relation: &str) -> Value {
        json!({ "id": id, "name": name, "phone": phone, "relation": relation })
    }

    #[test]
    fn a_new_minors_lead_may_state_the_custody_an_adults_may_not() {
        assert_eq!(new_lead_custody(None, true), Ok(None));
        assert_eq!(new_lead_custody(Some("  "), true), Ok(None));
        assert_eq!(
            new_lead_custody(Some(" Guardian "), true),
            Ok(Some("guardian".into()))
        );
        assert_eq!(
            new_lead_custody(Some("joint"), true),
            Ok(Some("joint".into()))
        );
        assert_eq!(
            new_lead_custody(Some("sole_parent"), true),
            Ok(Some("sole_parent".into()))
        );
        assert_eq!(new_lead_custody(Some("guardian"), false), Err(()));
        assert_eq!(new_lead_custody(Some("both"), true), Err(()));
    }

    #[test]
    fn a_guardian_named_with_the_custody_guardian_passes_the_new_lead_check() {
        let guardian = json!([contact(ID, "Vera Vormund", "+49 170 1234567", "guardian")]);
        assert!(matches!(
            changed_trusted_contact_issue(&guardian, &json!([]), true),
            Some(TrustedContactIssue::GuardianRelation { .. })
        ));
        assert_eq!(
            changed_trusted_contact_issue(&guardian, &json!([]), false),
            None
        );
        let bad_phone = json!([contact(ID, "Vera Vormund", "12", "guardian")]);
        assert!(matches!(
            changed_trusted_contact_issue(&bad_phone, &json!([]), false),
            Some(TrustedContactIssue::InvalidPhone { .. })
        ));
    }

    #[test]
    fn a_parent_or_representative_born_less_than_18_years_ago_is_refused() {
        let born = |id: &str, birth_date: &str, relation: &str| json!({ "id": id, "name": "Anna", "relation": relation, "birth_date": birth_date });
        let child = json!([born(ID, "2015-03-02", "mother")]);
        assert_eq!(
            changed_trusted_contact_issue(&child, &json!([]), true),
            Some(TrustedContactIssue::MinorRepresentative {
                index: 0,
                id: ID.into(),
                name: "Anna".into()
            })
        );
        let agent = json!([born(ID, "2015-03-02", "representative")]);
        assert!(matches!(
            changed_trusted_contact_issue(&agent, &json!([]), false),
            Some(TrustedContactIssue::MinorRepresentative { .. })
        ));
        let sibling = json!([born(ID, "2015-03-02", "relative")]);
        assert_eq!(
            changed_trusted_contact_issue(&sibling, &json!([]), true),
            None
        );
        let adult = json!([born(ID, "1985-03-02", "father")]);
        assert_eq!(
            changed_trusted_contact_issue(&adult, &json!([]), true),
            None
        );
        assert_eq!(changed_trusted_contact_issue(&child, &child, true), None);
    }

    #[test]
    fn a_representatives_new_or_changed_name_is_spelled_as_in_the_passport() {
        let digits = json!([contact(ID, "Kindermann-H1", "+49 170 1234567", "mother")]);
        assert_eq!(
            changed_trusted_contact_issue(&digits, &json!([]), true),
            Some(TrustedContactIssue::InvalidName {
                index: 0,
                id: ID.into(),
                name: "Kindermann-H1".into()
            })
        );
        let cyrillic = json!([contact(
            ID,
            "Анна Кіндерманн",
            "+49 170 1234567",
            "representative"
        )]);
        assert!(matches!(
            changed_trusted_contact_issue(&cyrillic, &json!([]), false),
            Some(TrustedContactIssue::InvalidName { .. })
        ));
        let latin = json!([contact(
            ID,
            "Zoë-Élise O'Neill",
            "+49 170 1234567",
            "mother"
        )]);
        assert_eq!(
            changed_trusted_contact_issue(&latin, &json!([]), true),
            None
        );
        let friend = json!([contact(ID, "Друг 1", "+49 170 1234567", "friend")]);
        assert_eq!(
            changed_trusted_contact_issue(&friend, &json!([]), true),
            None
        );
        assert_eq!(changed_trusted_contact_issue(&digits, &digits, true), None);
        let renamed = json!([contact(ID, "Kindermann-H2", "+49 170 1234567", "mother")]);
        assert!(matches!(
            changed_trusted_contact_issue(&renamed, &digits, true),
            Some(TrustedContactIssue::InvalidName { .. })
        ));
        let stored_friend = json!([contact(ID, "Freund 2", "+49 170 1234567", "friend")]);
        let now_parent = json!([contact(ID, "Freund 2", "+49 170 1234567", "father")]);
        assert!(matches!(
            changed_trusted_contact_issue(&now_parent, &stored_friend, true),
            Some(TrustedContactIssue::InvalidName { .. })
        ));
        let response = trusted_contact_issue_response(&TrustedContactIssue::InvalidName {
            index: 0,
            id: ID.into(),
            name: "Kindermann-H1".into(),
        });
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    #[test]
    fn renamed_contacts_are_listed_with_the_stored_and_the_new_name() {
        let stored = json!([
            contact(ID, "Anna Muster", "+49 170 1234567", "mother"),
            contact("7a4c2f1e-0000-4000-8000-000000000002", "Ben Muster", "", "father"),
            { "name": "Legacy Entry", "relation": "friend" },
        ]);
        let sent = json!([
            contact(ID, "Anna  Mustermann", "+49 170 1234567", "mother"),
            contact("7a4c2f1e-0000-4000-8000-000000000002", "Ben   Muster", "", "father"),
            { "name": "Legacy Renamed", "relation": "friend" },
            contact("7a4c2f1e-0000-4000-8000-000000000003", "New Contact", "", "friend"),
        ]);
        assert_eq!(
            renamed_trusted_contacts(&stored, &sent),
            vec![(
                Uuid::parse_str(ID).unwrap(),
                "Anna Muster".to_string(),
                "Anna  Mustermann".to_string()
            )]
        );
    }

    #[test]
    fn an_unchanged_invalid_phone_keeps_saving() {
        let stored = json!([contact(ID, "Anna", "12", "mother")]);
        let sent = json!([contact(ID, "Anna Maria", "12", "mother")]);
        assert_eq!(changed_trusted_contact_issue(&sent, &stored, true), None);
    }

    #[test]
    fn a_new_or_changed_invalid_phone_is_refused_with_its_index() {
        let stored = json!([contact(ID, "Anna", "+49 170 1234567", "mother")]);
        let changed = json!([contact(ID, "Anna", "abc", "mother")]);
        assert_eq!(
            changed_trusted_contact_issue(&changed, &stored, false),
            Some(TrustedContactIssue::InvalidPhone {
                index: 0,
                id: ID.into(),
                name: "Anna".into()
            })
        );
        let added = json!([
            contact(ID, "Anna", "+49 170 1234567", "mother"),
            contact(
                "7a4c2f1e-0000-4000-8000-000000000002",
                "Ivan",
                "123",
                "father"
            ),
        ]);
        assert!(matches!(
            changed_trusted_contact_issue(&added, &stored, false),
            Some(TrustedContactIssue::InvalidPhone { index: 1, .. })
        ));
    }

    #[test]
    fn a_legacy_entry_without_id_is_matched_by_name() {
        let stored = json!([{ "name": "Anna", "phone": "12", "relation": "Опекун" }]);
        let sent = json!([contact(ID, "anna", "12", "guardian")]);
        assert_eq!(changed_trusted_contact_issue(&sent, &stored, true), None);
    }

    #[test]
    fn a_new_guardian_of_a_minor_is_reported_an_adults_is_not() {
        let stored = json!([contact(ID, "Anna", "", "mother")]);
        let sent = json!([contact(ID, "Anna", "", "guardian")]);
        assert!(matches!(
            changed_trusted_contact_issue(&sent, &stored, true),
            Some(TrustedContactIssue::GuardianRelation { index: 0, .. })
        ));
        assert_eq!(changed_trusted_contact_issue(&sent, &stored, false), None);
        assert_eq!(changed_trusted_contact_issue(&sent, &sent, true), None);
    }

    #[test]
    fn the_refusal_names_the_code_the_field_and_the_contact() {
        let response = trusted_contact_issue_response(&TrustedContactIssue::GuardianRelation {
            index: 2,
            id: ID.into(),
            name: "Anna".into(),
        });
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }
}

mod lead_picker_contact_tests {
    use super::super::*;

    fn patient_candidate() -> GuardianCandidate {
        GuardianCandidate {
            id: Uuid::nil(),
            source: "patient".into(),
            patient_record_id: Some(Uuid::nil()),
            display_id: Some("P-2026-0001".into()),
            first_name: "Anna".into(),
            last_name: "Muster".into(),
            birth_date: NaiveDate::from_ymd_opt(1980, 1, 2),
            email: Some("anna@example.test".into()),
            phone: Some("+49 170 1234567".into()),
            address: "Hauptstr. 1, 10115, Berlin, DE".into(),
            details: json!({
                "street": "Hauptstr. 1",
                "zip": "10115",
                "city": "Berlin",
                "country": "Ukraine",
                "citizenships": ["UA", "de"],
                "birth_place": "Kyiv",
                "birth_country": "UA",
                "id_document_type": "passport",
                "id_document_number": "FA1234567",
                "id_issuing_authority": "Passamt 8031",
                "id_issuing_country": "UA",
                "id_issued_on": "2020-01-02",
                "id_valid_until": "2030-01-01",
            }),
        }
    }

    fn referrer() -> ReferrerPatient {
        ReferrerPatient {
            id: Uuid::nil(),
            patient_id: "P-2026-0001".into(),
            title: None,
            first_name: "Anna".into(),
            last_name: "Muster".into(),
            birth_date: NaiveDate::from_ymd_opt(1980, 1, 2),
            email: Some("anna@example.test".into()),
            phone: Some("+49 170 1234567".into()),
        }
    }

    #[test]
    fn sales_sees_only_name_and_number_of_a_patient() {
        assert!(Role::Sales.can(Capability::LeadsEdit));
        assert!(!Role::Sales.can(Capability::PatientsView));
        let value = guardian_candidate_value(
            patient_candidate(),
            Role::Sales.can(Capability::PatientsView),
        );
        assert_eq!(value["display_id"], "P-2026-0001");
        assert_eq!(value["last_name"], "Muster");
        for key in ["birth_date", "email", "phone", "address"] {
            assert!(value[key].is_null(), "{key} must be hidden");
        }
        for key in crate::services::lead_guardian_identity::PERSON_DETAIL_KEYS {
            if key == "citizenships" {
                assert_eq!(value[key], json!([]), "{key} must be hidden");
            } else {
                assert!(value[key].is_null(), "{key} must be hidden");
            }
        }
        assert_eq!(value["contact_hidden"], true);

        let value = referrer_patient_value(referrer(), false);
        assert_eq!(value["patient_id"], "P-2026-0001");
        assert_eq!(value["first_name"], "Anna");
        for key in ["birth_date", "email", "phone"] {
            assert!(value.get(key).is_none(), "{key} must be absent");
        }
    }

    #[test]
    fn a_role_with_patients_view_keeps_the_contact_data() {
        assert!(Role::Ceo.can(Capability::PatientsView));
        let value = guardian_candidate_value(patient_candidate(), true);
        assert_eq!(value["email"], "anna@example.test");
        assert_eq!(value["birth_date"], "1980-01-02");
        assert_eq!(value["contact_hidden"], false);
        assert_eq!(value["street"], "Hauptstr. 1");
        assert_eq!(value["country"], "UA");
        assert_eq!(value["citizenships"], json!(["UA", "DE"]));
        assert_eq!(value["birth_place"], "Kyiv");
        assert_eq!(value["id_document_number"], "FA1234567");
        assert_eq!(value["id_valid_until"], "2030-01-01");
        let value = referrer_patient_value(referrer(), true);
        assert_eq!(value["phone"], "+49 170 1234567");
        assert_eq!(value["birth_date"], "1980-01-02");
    }

    #[test]
    fn the_search_term_is_taken_literally() {
        assert_eq!(like_contains_pattern(""), "%%");
        assert_eq!(like_contains_pattern("   "), "%%");
        assert_eq!(like_contains_pattern(" Muster "), "%Muster%");
        assert_eq!(like_contains_pattern("%"), "%\\%%");
        assert_eq!(like_contains_pattern("a_b%c"), "%a\\_b\\%c%");
        assert_eq!(like_contains_pattern("a\\b"), "%a\\\\b%");
    }

    #[test]
    fn a_lead_candidate_stays_complete_for_sales() {
        let mut candidate = patient_candidate();
        candidate.source = "lead".into();
        candidate.patient_record_id = None;
        candidate.display_id = None;
        let value = guardian_candidate_value(candidate, false);
        assert_eq!(value["email"], "anna@example.test");
        assert_eq!(value["contact_hidden"], false);
    }
}

mod lead_service_grid_projection_tests {
    use super::super::*;

    fn full_lead() -> Value {
        json!({
            "id": "0b6a2a44-3a0f-4a67-9b5d-2ec4c4a1f9c1",
            "first_name": "Olena",
            "last_name": "Koval",
            "email": "olena@example.com",
            "phone": "+380501234567",
            "primary_phone_type": "mobile",
            "whatsapp_number": "+380501234567",
            "whatsapp_consent": true,
            "source": "Website",
            "country": "UA",
            "city": "Kyiv",
            "street_address": "Khreshchatyk 1",
            "zip_code": "01001",
            "date_of_birth": "1980-01-01",
            "legal_sex": "female",
            "primary_language": "uk",
            "locale": "ru",
            "needs_interpreter": true,
            "services": ["driver", "concierge"],
            "preferred_location": "Munich",
            "visit_timing": "asap",
            "location": "Germany",
            "can_travel": true,
            "wants_membership": false,
            "lead_type": "questionnaire",
            "intake_source": "website_wizard",
            "flow": "wizard",
            "qualification_status": "qualified",
            "compliance_status": "signed",
            "status_changed_at": "2026-09-01T10:00:00+00:00",
            "submitted_at": "2026-08-30T10:00:00+00:00",
            "created_at": "2026-08-30T10:00:00+00:00",
            "updated_at": "2026-09-01T10:00:00+00:00",
            "repeat_patient_id": null,
            "attachment_count": 2,
            "notes": "internal note",
            "message": "free text",
            "primary_concern_text": "oncology second opinion",
            "additional_concerns": "diabetes",
            "requested_specialties": ["oncology"],
            "has_medical_records": true,
            "currently_in_treatment": true,
            "has_health_risk_for_travel": false,
            "has_insurance": true,
            "insurance_covers_germany": false,
            "insurance_provider": "ACME",
            "insurance_number": "123",
            "insurance_type": "private",
            "trusted_contacts": [{ "name": "Ivan" }],
            "trusted_contact_name": "Ivan",
            "raw_payload": { "secret": true },
            "wizard_state": { "quote_total": "1200.00" },
            "readiness": { "qualification_ready": true, "conversion_ready": true, "checks": [{ "key": "quote" }] },
            "qualification_ready": true,
            "conversion_ready": true,
            "lifecycle": { "history": [] },
            "attachments": [{ "id": "a1" }],
            "failed_outcome": { "status": "none", "reason": "n/a" },
            "converted_patient_id": null,
            "prospect_patient_id": "p1",
            "referrer_patient_id": "p2",
            "console_promoted_by": "u1",
            "user_agent": "Mozilla"
        })
    }

    #[test]
    fn keeps_only_service_grid_fields() {
        let projected = lead_service_grid_projection(&full_lead());
        let projected = projected.as_object().expect("object");

        for key in LEAD_SERVICE_GRID_FIELDS {
            assert!(projected.contains_key(*key), "missing service field {key}");
        }
        assert_eq!(projected["first_name"], "Olena");
        assert_eq!(projected["qualification_status"], "qualified");
        assert_eq!(projected["lead_type"], "questionnaire");
        assert_eq!(projected["country"], "UA");
        assert_eq!(projected["services"], json!(["driver", "concierge"]));
        assert_eq!(projected["needs_interpreter"], true);

        for key in [
            "notes",
            "message",
            "primary_concern_text",
            "additional_concerns",
            "has_medical_records",
            "currently_in_treatment",
            "has_health_risk_for_travel",
            "has_insurance",
            "insurance_covers_germany",
            "insurance_provider",
            "insurance_number",
            "insurance_type",
            "street_address",
            "zip_code",
            "date_of_birth",
            "legal_sex",
            "compliance_status",
            "trusted_contact_name",
            "raw_payload",
            "lifecycle",
            "failed_outcome",
            "prospect_patient_id",
            "referrer_patient_id",
            "console_promoted_by",
            "user_agent",
            "intake_source",
            "flow",
        ] {
            let value = projected.get(key);
            assert!(
                value.is_none() || value == Some(&Value::Null),
                "{key} leaked into the service grid: {value:?}"
            );
        }
        assert_eq!(projected["wizard_state"], json!({}));
        assert_eq!(projected["requested_specialties"], json!([]));
        assert_eq!(projected["trusted_contacts"], json!([]));
        assert_eq!(projected["attachments"], json!([]));
        assert_eq!(projected["readiness"]["checks"], json!([]));
        assert_eq!(projected["readiness"]["qualification_ready"], false);
        assert_eq!(projected["conversion_ready"], false);
        assert_eq!(projected["qualification_ready"], false);
    }

    #[test]
    fn projection_of_a_non_object_is_null() {
        assert_eq!(lead_service_grid_projection(&json!([])), Value::Null);
        assert_eq!(lead_service_grid_projection(&Value::Null), Value::Null);
    }

    #[test]
    fn missing_fields_are_not_invented() {
        let projected = lead_service_grid_projection(&json!({ "id": "x", "first_name": "A" }));
        let projected = projected.as_object().expect("object");
        assert_eq!(projected["id"], "x");
        assert!(!projected.contains_key("email"));
        assert!(!projected.contains_key("services"));
    }
}

mod unqualified_lead_retention_tests {
    use super::super::*;

    fn at(day: i64) -> chrono::DateTime<chrono::Utc> {
        chrono::DateTime::parse_from_rfc3339("2026-10-01T12:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc)
            + chrono::Duration::days(day)
    }

    #[test]
    fn deadline_counts_from_creation_or_from_the_start_of_the_rule() {
        let policy = UnqualifiedLeadRetention {
            days: 14,
            effective_at: at(0),
        };
        assert_eq!(
            policy.deadline("in_progress", "pending", at(3)),
            Some(at(17))
        );
        assert_eq!(
            policy.deadline("new", "documents_sent", at(-40)),
            Some(at(14))
        );
        assert_eq!(
            policy.deadline("archived", "rejected", at(-40)),
            Some(at(14))
        );
        assert_eq!(
            policy.deadline("not_qualified", "pending", at(1)),
            Some(at(15))
        );
    }

    #[test]
    fn the_deletion_instant_waits_for_the_warning_lead_time() {
        let now = at(20);
        assert_eq!(effective_deletion_at(at(14), None, now), at(23));
        assert_eq!(effective_deletion_at(at(14), Some(at(13)), now), at(16));
        assert_eq!(effective_deletion_at(at(14), Some(at(9)), now), at(14));
        assert_eq!(effective_deletion_at(at(30), None, now), at(30));
        let policy = UnqualifiedLeadRetention {
            days: 14,
            effective_at: at(0),
        };
        assert_eq!(
            policy.deletion_at("in_progress", "pending", at(0), None, now),
            Some(at(23))
        );
        assert_eq!(
            policy.deletion_at("in_progress", "signed", at(0), None, now),
            None
        );
    }

    #[test]
    fn rule_spares_qualified_converted_deleted_leads_and_signed_consent() {
        let policy = UnqualifiedLeadRetention {
            days: 14,
            effective_at: at(0),
        };
        for status in ["qualified", "converted", "deleted"] {
            assert_eq!(policy.deadline(status, "pending", at(1)), None, "{status}");
        }
        assert_eq!(policy.deadline("in_progress", "signed", at(1)), None);
    }
}

mod questionnaire_mapping_tests {
    use super::super::*;

    #[test]
    fn intake_language_uses_supported_code_or_locale_fallback() {
        assert_eq!(
            normalize_intake_language(Some("English"), Some("de")),
            Some("en".to_string())
        );
        assert_eq!(
            normalize_intake_language(Some("broken@example.com"), Some("ru-RU")),
            Some("ru".to_string())
        );
        assert_eq!(
            normalize_intake_language(None, Some("uk_UA")),
            Some("uk".to_string())
        );
        assert_eq!(
            normalize_intake_language(Some("ky"), Some("ru-RU")),
            Some("ky".to_string())
        );
    }

    #[test]
    fn a_converted_patient_always_has_a_language() {
        assert_eq!(
            converted_patient_languages(Some("Russian"), Some("de")),
            vec!["ru".to_string()]
        );
        assert_eq!(
            converted_patient_languages(None, Some("uk-UA")),
            vec!["uk".to_string()]
        );
        assert_eq!(
            converted_patient_languages(None, None),
            vec!["de".to_string()]
        );
        assert_eq!(
            converted_patient_languages(Some("  "), Some("")),
            vec!["de".to_string()]
        );
    }

    #[test]
    fn patient_country_names_become_lead_country_codes() {
        assert_eq!(lead_country_code(Some("Ukraine")), Some("UA".to_string()));
        assert_eq!(lead_country_code(Some(" ukraine ")), Some("UA".to_string()));
        assert_eq!(lead_country_code(Some("Denmark")), Some("DK".to_string()));
        assert_eq!(
            lead_country_code(Some("Saudi Arabia")),
            Some("SA".to_string())
        );
        assert_eq!(lead_country_code(Some("de")), Some("DE".to_string()));
        assert_eq!(lead_country_code(Some("Narnia")), None);
        assert_eq!(lead_country_code(Some("  ")), None);
        assert_eq!(lead_country_code(None), None);
    }

    #[test]
    fn questionnaire_country_codes_become_patient_country_names() {
        assert_eq!(patient_country(Some("DE")), Some("Germany".to_string()));
        assert_eq!(
            patient_country(Some("Ukraine")),
            Some("Ukraine".to_string())
        );
        assert_eq!(patient_country(Some("  ")), None);
    }

    #[test]
    fn questionnaire_contacts_are_deduplicated_and_keep_whatsapp_context() {
        let contacts = lead_patient_contacts(
            Some("person@example.com"),
            Some(true),
            Some("+49 151 123 45 67"),
            &json!([
                { "number": "+491511234567", "type": "mobile" },
                { "number": "+49 30 9988", "type": "work" }
            ]),
            Some("+49 (151) 123-45-67"),
            Some(false),
        );

        assert_eq!(contacts.len(), 3);
        assert_eq!(
            contacts
                .iter()
                .filter(|contact| contact.contact_kind == "phone" && contact.is_primary)
                .count(),
            1
        );
        let primary_phone = contacts
            .iter()
            .find(|contact| contact.contact_kind == "phone" && contact.is_primary)
            .expect("primary phone contact");
        assert!(
            primary_phone
                .notes
                .as_deref()
                .is_some_and(|notes| notes.contains("WhatsApp"))
        );
        assert!(
            primary_phone
                .notes
                .as_deref()
                .is_some_and(|notes| { notes.contains("Questionnaire contact consent: declined") })
        );
        assert!(contacts.iter().any(|contact| {
            contact.contact_kind == "email"
                && contact.notes.as_deref() == Some("Questionnaire contact consent: granted")
        }));
        assert!(contacts.iter().any(|contact| {
            contact.contact_kind == "phone"
                && contact.contact_type == "work"
                && contact.value == "+49 30 9988"
        }));
    }
}

mod manual_compliance_tests {
    use super::super::*;

    #[test]
    fn staff_cannot_set_signed_by_hand() {
        for current in ["pending", "documents_sent", "rejected"] {
            assert_eq!(
                manual_compliance_update(current, Some("signed")),
                Err(MANUAL_COMPLIANCE_SIGNED_REFUSED)
            );
        }
    }

    #[test]
    fn a_signed_lead_keeps_signed_when_the_form_sends_it_back() {
        assert_eq!(manual_compliance_update("signed", Some("signed")), Ok(None));
    }

    #[test]
    fn other_statuses_stay_manual() {
        assert_eq!(manual_compliance_update("pending", None), Ok(None));
        for requested in ["pending", "documents_sent", "rejected"] {
            assert_eq!(
                manual_compliance_update("signed", Some(requested)),
                Ok(Some(requested.to_string()))
            );
        }
    }
}

mod relation_type_tests {
    use super::super::normalized_patient_relation_type;

    #[test]
    fn ukrainian_parents_are_parents_and_batko_is_the_father() {
        assert_eq!(normalized_patient_relation_type(Some("Батьки")), "parent");
        assert_eq!(
            normalized_patient_relation_type(Some("один із батьків")),
            "parent"
        );
        assert_eq!(normalized_patient_relation_type(Some("батько")), "father");
        assert_eq!(normalized_patient_relation_type(Some("мати")), "mother");
        assert_eq!(normalized_patient_relation_type(Some("Vater")), "father");
    }
}

mod lead_conversion_readiness_tests {
    use super::super::*;

    #[test]
    fn overdue_invoices_are_surfaced_without_blocking_an_existing_customer() {
        let mut input = ready_input();
        input.debt_attention = true;
        let readiness = evaluate_lead_conversion_readiness(&input);
        assert!(
            readiness.conversion_ready,
            "{:?}",
            readiness.conversion_reasons
        );
        let check = readiness.payload["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|check| check["key"] == "debt_clear")
            .unwrap();
        assert_eq!(check["passed"], false);
    }

    #[test]
    fn package_covered_repeat_order_needs_no_separate_cost_estimate() {
        let mut input = ready_input();
        input.package_covered = true;
        input.order_cost_estimate_document_generated = false;
        input.quote_accepted = false;
        input.cost_estimate_work_types_selected = false;
        input.cost_estimate_document_generated = false;
        let readiness = evaluate_lead_conversion_readiness(&input);
        assert!(
            readiness.conversion_ready,
            "{:?}",
            readiness.conversion_reasons
        );
        input.package_covered = false;
        assert!(!evaluate_lead_conversion_readiness(&input).conversion_ready);
    }

    fn ready_input() -> LeadConversionReadinessInput {
        LeadConversionReadinessInput {
            qualification_status: "qualified".to_string(),
            compliance_status: "signed".to_string(),
            converted_patient_id: None,
            date_of_birth: Some(
                NaiveDate::from_ymd_opt(1990, 1, 1).expect("static test date must be valid"),
            ),
            legal_sex: Some("female".to_string()),
            email: Some("lead@example.com".to_string()),
            phone: None,
            street_address: Some("Hauptstr. 1".to_string()),
            city: Some("Berlin".to_string()),
            zip_code: Some("10115".to_string()),
            address_country: Some("DE".to_string()),
            requested_specialties: json!(["orthopedics"]),
            consent_privacy_practices: true,
            consent_healthcare: true,
            cabinet_consent_privacy: false,
            cabinet_consent_healthcare: false,
            cabinet_consent_privacy_recorded: Value::Null,
            cabinet_consent_healthcare_recorded: Value::Null,
            identity_document_verified: true,
            dsgvo_document_signed: true,
            confidentiality_release_signed: true,
            enhanced_due_diligence_required: false,
            enhanced_due_diligence_document_generated: false,
            enhanced_due_diligence_document_signed: false,
            payer_gwg_sheet_unsigned: false,
            contract_signed: true,
            contract_terminated: false,
            framework_document_generated: true,
            order_exists: true,
            order_service_ready: true,
            order_document_generated: true,
            order_cost_estimate_document_generated: true,
            order_signed_patient: true,
            order_signed_agency: true,
            quote_accepted: true,
            cost_estimate_catalog_available: true,
            cost_estimate_work_types_selected: true,
            cost_estimate_document_generated: true,
            prepayment_ready: true,
            debt_attention: false,
            debt_attention_reason: None,
            package_covered: false,
            payer: crate::routes::lead_payer::PayerReadiness::ready(),
            risk_assessment_held: false,
            guardian_contact_present: false,
            self_disclosure: crate::lead_self_disclosure::Status {
                required: true,
                signed: true,
            },
            contract_details_missing: Vec::new(),
            sanctions_confirmed: false,
            uncounted_parents_unacknowledged: Vec::new(),
        }
    }

    #[test]
    fn a_confirmed_sanctions_match_is_the_first_blocking_reason() {
        let mut input = ready_input();
        input.sanctions_confirmed = true;
        let readiness = evaluate_lead_conversion_readiness(&input);
        assert!(!readiness.qualification_ready);
        assert!(!readiness.conversion_ready);
        assert_eq!(readiness.qualification_reasons[0], SANCTIONS_CONFIRMED);
        assert_eq!(readiness.conversion_reasons[0], SANCTIONS_CONFIRMED);
        assert_eq!(readiness.payload["checks"][0]["key"], "sanctions_clear");
        assert_eq!(readiness.payload["checks"][0]["passed"], false);
        let clear = evaluate_lead_conversion_readiness(&ready_input());
        assert_eq!(clear.payload["checks"][0]["key"], "sanctions_clear");
        assert_eq!(clear.payload["checks"][0]["passed"], true);
    }

    #[test]
    fn an_unacknowledged_parent_holds_the_conversion_only() {
        let mut input = ready_input();
        input.uncounted_parents_unacknowledged = vec!["Ivan Testkind".to_string()];
        let readiness = evaluate_lead_conversion_readiness(&input);
        assert!(readiness.qualification_ready);
        assert!(!readiness.conversion_ready);
        assert_eq!(
            readiness.conversion_reasons,
            [UNCOUNTED_PARENT_UNACKNOWLEDGED]
        );
        let check = readiness.payload["checks"]
            .as_array()
            .and_then(|checks| {
                checks
                    .iter()
                    .find(|check| check["key"] == "uncounted_parents_acknowledged")
            })
            .cloned()
            .expect("the check is listed");
        assert_eq!(check["passed"], false);
        assert_eq!(check["names"], json!(["Ivan Testkind"]));
        let clear = evaluate_lead_conversion_readiness(&ready_input());
        assert!(clear.conversion_ready);
        assert!(clear.payload["checks"].as_array().is_some_and(|checks| {
            checks
                .iter()
                .all(|check| check["key"] != "uncounted_parents_acknowledged")
        }));
    }

    #[test]
    fn a_new_patients_first_onboarding_needs_the_signed_patient_form() {
        let mut input = ready_input();
        assert!(evaluate_lead_conversion_readiness(&input).conversion_ready);
        input.self_disclosure.signed = false;
        let readiness = evaluate_lead_conversion_readiness(&input);
        assert!(!readiness.conversion_ready);
        assert!(
            readiness
                .conversion_reasons
                .iter()
                .any(|reason| reason == SELF_DISCLOSURE_UNSIGNED),
            "{:?}",
            readiness.conversion_reasons
        );
        let check = readiness.payload["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|check| check["key"] == "self_disclosure_signed")
            .unwrap()
            .clone();
        assert_eq!(check["passed"], false);
        assert_eq!(check["required"], true);
        assert_eq!(readiness.payload["steps"][3]["ready"], false);

        input.self_disclosure.required =
            crate::lead_self_disclosure::required(None, Some(Uuid::new_v4()));
        let readiness = evaluate_lead_conversion_readiness(&input);
        assert!(
            readiness.conversion_ready,
            "{:?}",
            readiness.conversion_reasons
        );
        assert!(
            !readiness
                .conversion_reasons
                .iter()
                .any(|reason| reason == SELF_DISCLOSURE_UNSIGNED)
        );
    }

    #[test]
    fn a_minor_is_reached_through_a_parent_contact() {
        let mut input = ready_input();
        input.date_of_birth = Some(crate::app_time::today() - chrono::Duration::days(365 * 9));
        input.email = None;
        input.phone = None;
        let reasons = evaluate_lead_conversion_readiness(&input).conversion_reasons;
        assert!(
            reasons
                .iter()
                .any(|reason| reason == "Email or phone is required"),
            "{reasons:?}"
        );

        input.guardian_contact_present = true;
        let reasons = evaluate_lead_conversion_readiness(&input).conversion_reasons;
        assert!(
            !reasons
                .iter()
                .any(|reason| reason == "Email or phone is required"),
            "{reasons:?}"
        );

        input.date_of_birth = NaiveDate::from_ymd_opt(1990, 1, 1);
        let reasons = evaluate_lead_conversion_readiness(&input).conversion_reasons;
        assert!(
            reasons
                .iter()
                .any(|reason| reason == "Email or phone is required"),
            "{reasons:?}"
        );
    }

    #[test]
    fn a_birth_date_must_be_plausible() {
        let today = NaiveDate::from_ymd_opt(2026, 10, 22).expect("date");
        assert!(plausible_birth_date(today, today).is_ok());
        assert!(
            plausible_birth_date(NaiveDate::from_ymd_opt(1900, 1, 1).expect("date"), today).is_ok()
        );
        assert_eq!(
            plausible_birth_date(NaiveDate::from_ymd_opt(2026, 10, 23).expect("date"), today),
            Err("date_of_birth cannot be in the future")
        );
        assert_eq!(
            plausible_birth_date(NaiveDate::from_ymd_opt(1899, 12, 31).expect("date"), today),
            Err("date_of_birth is too early")
        );
    }

    #[test]
    fn staff_names_and_city_follow_the_shared_rule_when_changed() {
        let long = "x".repeat(101);
        assert_eq!(
            new_name_too_long(&[("first_name", "Anna", None), ("last_name", &long, None)]),
            Some("last_name")
        );
        assert_eq!(
            new_name_too_long(&[("last_name", &long, Some(long.as_str()))]),
            None
        );
        assert_eq!(new_name_too_long(&[("middle_name", "", None)]), None);
        assert!(new_city_too_long(Some(&"y".repeat(121)), None));
        assert!(!new_city_too_long(
            Some(&"y".repeat(121)),
            Some(&"y".repeat(121))
        ));
        assert!(!new_city_too_long(Some("Berlin"), None));
        assert!(!new_city_too_long(None, None));
    }

    #[test]
    fn a_trusted_contact_born_in_the_future_is_refused() {
        let contact = |birth_date: &str| TrustedContactRequest {
            id: None,
            related_patient_id: None,
            name: "Anna Muster".to_string(),
            phone: None,
            email: None,
            relation: Some("mother".to_string()),
            birth_date: Some(birth_date.to_string()),
            address: None,
            scope_codes: None,
            citizenships: None,
            birth_place: None,
            birth_country: None,
        };
        assert!(normalize_trusted_contacts(&[contact("1985-03-02")]).is_ok());
        assert_eq!(
            normalize_trusted_contacts(&[contact("2999-01-01")]),
            Err("Trusted contact birth_date is not plausible")
        );
    }

    #[test]
    fn guardian_contact_needs_a_parent_relation_and_a_channel() {
        assert!(guardian_contact_present(&json!([
            { "name": "Anna Muster", "relation": "mother", "email": null, "phone": "+49 30 1" }
        ])));
        assert!(!guardian_contact_present(&json!([
            { "name": "Anna Muster", "relation": "mother", "email": " ", "phone": null }
        ])));
        assert!(!guardian_contact_present(&json!([
            { "name": "Eva Friend", "relation": "other", "email": "eva@example.com" }
        ])));
        assert!(!guardian_contact_present(&json!(null)));
    }

    #[test]
    fn the_reason_of_the_request_is_optional_for_readiness() {
        let readiness = evaluate_lead_conversion_readiness(&ready_input());
        assert!(
            readiness.conversion_ready,
            "{:?}",
            readiness.conversion_reasons
        );
        let checks = readiness.payload["checks"]
            .as_array()
            .expect("readiness checks");
        assert!(
            checks.iter().all(|check| !matches!(
                check["key"].as_str(),
                Some("primary_concern_present" | "medical_characteristics_present")
            )),
            "{checks:?}"
        );
        let steps = readiness.payload["steps"].as_array().expect("steps");
        let step = |key: &str| {
            steps
                .iter()
                .find(|step| step["key"] == key)
                .map(|step| step["ready"].clone())
        };
        assert_eq!(step("medical"), Some(json!(true)));
        assert_eq!(step("service"), Some(json!(true)));

        let mut input = ready_input();
        input.requested_specialties = json!([]);
        let readiness = evaluate_lead_conversion_readiness(&input);
        assert!(
            readiness
                .conversion_reasons
                .contains(&"Requested specialty is missing".to_string())
        );
    }

    #[test]
    fn missing_payer_declaration_blocks_conversion_on_the_documents_step() {
        let mut input = ready_input();
        input.payer = crate::routes::lead_payer::PayerReadiness::default();
        let readiness = evaluate_lead_conversion_readiness(&input);
        assert!(!readiness.conversion_ready);
        assert!(readiness.qualification_ready);
        assert!(
            readiness
                .conversion_reasons
                .contains(&"Payer declaration is missing".to_string()),
            "{:?}",
            readiness.conversion_reasons
        );
        let documents = readiness.payload["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|step| step["key"] == "documents")
            .unwrap();
        assert_eq!(documents["ready"], false);
    }

    #[test]
    fn conversion_readiness_is_true_for_fully_ready_qualified_lead() {
        let readiness = evaluate_lead_conversion_readiness(&ready_input());

        assert!(readiness.qualification_ready);
        assert!(readiness.conversion_ready);
        assert!(readiness.qualification_reasons.is_empty());
        assert!(readiness.conversion_reasons.is_empty());
    }

    #[test]
    fn missing_contract_details_of_representatives_block_the_conversion_only() {
        let mut input = ready_input();
        input.contract_details_missing = vec!["representative:abc:birth_place".to_string()];
        let readiness = evaluate_lead_conversion_readiness(&input);
        assert!(readiness.qualification_ready);
        assert!(!readiness.conversion_ready);
        assert_eq!(
            readiness.conversion_reasons,
            vec![CONTRACT_DETAILS_MISSING.to_string()]
        );
        assert!(readiness.qualification_reasons.is_empty());
        assert_eq!(
            readiness.payload["contract_details_missing"],
            json!(["representative:abc:birth_place"])
        );
        let ready = evaluate_lead_conversion_readiness(&ready_input());
        assert!(ready.payload.get("contract_details_missing").is_none());
    }

    #[test]
    fn signed_lead_can_convert_while_awaiting_prepayment() {
        let mut input = ready_input();
        input.prepayment_ready = false;
        let readiness = evaluate_lead_conversion_readiness(&input);
        assert!(readiness.conversion_ready);
        assert!(readiness.conversion_reasons.is_empty());
        let payment_check = readiness.payload["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|check| check["key"] == "prepayment_ready")
            .unwrap();
        assert_eq!(payment_check["passed"], false);
        assert!(payment_check["blocking_for"].is_null());
    }

    #[test]
    fn signed_confidentiality_release_is_required_for_conversion() {
        let mut input = ready_input();
        input.confidentiality_release_signed = false;

        let readiness = evaluate_lead_conversion_readiness(&input);

        assert!(!readiness.conversion_ready);
        assert_eq!(
            readiness.conversion_reasons,
            vec!["Signed confidentiality release is missing".to_string()]
        );
        assert_eq!(
            readiness.payload["checks"]
                .as_array()
                .and_then(|checks| checks
                    .iter()
                    .find(|check| { check["key"] == "confidentiality_release_signed" }))
                .map(|check| &check["passed"]),
            Some(&Value::Bool(false))
        );
    }

    #[test]
    fn enhanced_due_diligence_document_is_required_when_the_rule_requires_the_check() {
        let mut input = ready_input();
        input.enhanced_due_diligence_required = true;

        let readiness = evaluate_lead_conversion_readiness(&input);

        assert!(!readiness.conversion_ready);
        assert_eq!(
            readiness.conversion_reasons,
            vec!["Enhanced due diligence document is missing".to_string()]
        );

        input.enhanced_due_diligence_document_generated = true;
        assert_eq!(
            evaluate_lead_conversion_readiness(&input).conversion_reasons,
            vec!["Enhanced due diligence document is not signed".to_string()]
        );
        input.enhanced_due_diligence_document_signed = true;
        assert!(evaluate_lead_conversion_readiness(&input).conversion_ready);
    }

    #[test]
    fn an_open_payer_gwg_sheet_keeps_the_compliance_open() {
        let mut input = ready_input();
        assert!(evaluate_lead_conversion_readiness(&input).conversion_ready);
        input.payer_gwg_sheet_unsigned = true;
        let readiness = evaluate_lead_conversion_readiness(&input);
        assert!(!readiness.conversion_ready);
        assert!(
            readiness.payload["checks"]
                .as_array()
                .unwrap()
                .iter()
                .any(|check| check["key"] == "compliance_completed" && check["passed"] == false)
        );
        assert!(
            readiness.payload["blocking_reasons"]
                .as_array()
                .unwrap()
                .iter()
                .any(|reason| reason == "Payer GwG sheet is not signed")
        );
        assert!(
            !readiness.payload["blocking_reasons"]
                .as_array()
                .unwrap()
                .iter()
                .any(|reason| reason == "Compliance is not signed yet")
        );
    }

    #[test]
    fn a_held_risk_assessment_keeps_the_documents_step_open() {
        let step_ready = |readiness: &LeadConversionReadiness, key: &str| {
            readiness.payload["steps"]
                .as_array()
                .unwrap()
                .iter()
                .find(|step| step["key"] == key)
                .unwrap()["ready"]
                == true
        };
        let mut input = ready_input();
        assert!(step_ready(
            &evaluate_lead_conversion_readiness(&input),
            "documents"
        ));
        input.risk_assessment_held = true;
        let held = evaluate_lead_conversion_readiness(&input);
        assert!(!step_ready(&held, "documents"));
        assert!(
            held.payload["checks"]
                .as_array()
                .unwrap()
                .iter()
                .any(|check| {
                    check["key"] == "risk_assessment_released"
                        && check["stage"] == "documents"
                        && check["passed"] == false
                })
        );
        assert!(
            held.qualification_reasons
                .contains(&"Risk assessment waits for a staff decision".to_string())
        );
    }

    #[test]
    fn order_cost_estimate_document_is_required_for_conversion() {
        let mut input = ready_input();
        input.order_cost_estimate_document_generated = false;

        let readiness = evaluate_lead_conversion_readiness(&input);

        assert!(!readiness.conversion_ready);
        assert_eq!(
            readiness.conversion_reasons,
            vec!["Order cost estimate document is missing".to_string()]
        );
    }

    #[test]
    fn preliminary_cost_calculation_is_not_required_without_catalog_work_types() {
        let mut input = ready_input();
        input.cost_estimate_catalog_available = false;
        input.cost_estimate_work_types_selected = false;
        input.cost_estimate_document_generated = false;
        let readiness = evaluate_lead_conversion_readiness(&input);
        assert!(
            readiness.conversion_ready,
            "{:?}",
            readiness.conversion_reasons
        );
        let check = readiness.payload["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|check| check["key"] == "cost_estimate_document_generated")
            .unwrap();
        assert_eq!(check["passed"], true);

        input.cost_estimate_catalog_available = true;
        assert_eq!(
            evaluate_lead_conversion_readiness(&input).conversion_reasons,
            vec![COST_ESTIMATE_WORK_TYPES_MISSING.to_string()]
        );
    }

    #[test]
    fn preliminary_cost_calculation_asks_for_medical_work_types_first() {
        let mut input = ready_input();
        input.cost_estimate_work_types_selected = false;
        let readiness = evaluate_lead_conversion_readiness(&input);
        assert!(!readiness.conversion_ready);
        assert_eq!(
            readiness.conversion_reasons,
            vec![COST_ESTIMATE_WORK_TYPES_MISSING.to_string()]
        );
        let check = readiness.payload["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|check| check["key"] == "cost_estimate_document_generated")
            .unwrap();
        assert_eq!(check["passed"], false);
        let commercial = readiness.payload["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|step| step["key"] == "commercial")
            .unwrap();
        assert_eq!(commercial["ready"], false);

        input.cost_estimate_work_types_selected = true;
        input.cost_estimate_document_generated = false;
        assert_eq!(
            evaluate_lead_conversion_readiness(&input).conversion_reasons,
            vec!["Preliminary cost calculation document is missing".to_string()]
        );
    }

    #[test]
    fn cost_estimate_work_type_selection_reads_the_wizard_state() {
        let id = "6f1c2d3e-4b5a-4c7d-8e9f-0a1b2c3d4e5f";
        assert!(lead_cost_estimate_work_types_selected(
            &json!({ "selected_specialization_work_type_ids": [id] })
        ));
        assert!(lead_cost_estimate_work_types_selected(
            &json!({ "selectedSpecializationWorkTypeIds": [id] })
        ));
        for state in [
            json!({}),
            json!({ "selected_specialization_work_type_ids": [] }),
            json!({ "selected_specialization_work_type_ids": null }),
            json!({ "selected_specialization_work_type_ids": ["not-a-uuid"] }),
        ] {
            assert!(!lead_cost_estimate_work_types_selected(&state), "{state}");
        }
    }

    #[test]
    fn address_is_not_required_before_healthcare_consent() {
        let mut input = ready_input();
        input.consent_healthcare = false;
        input.street_address = None;
        input.city = None;
        input.zip_code = None;

        let readiness = evaluate_lead_conversion_readiness(&input);

        assert!(!readiness.conversion_ready);
        assert_eq!(
            readiness.qualification_reasons,
            vec!["Healthcare consent is missing".to_string()]
        );
        assert!(
            !readiness
                .conversion_reasons
                .contains(&"Complete street, city and postal code".to_string())
        );
        assert_eq!(readiness.payload["steps"][0]["ready"], true);
    }

    #[test]
    fn complete_address_is_required_after_healthcare_consent() {
        for missing_field in ["street", "city", "postal_code"] {
            let mut input = ready_input();
            match missing_field {
                "street" => input.street_address = None,
                "city" => input.city = None,
                "postal_code" => input.zip_code = None,
                _ => unreachable!(),
            }

            let readiness = evaluate_lead_conversion_readiness(&input);

            assert!(!readiness.conversion_ready, "missing {missing_field}");
            assert_eq!(
                readiness.conversion_reasons,
                vec!["Complete street, city and postal code".to_string()],
                "missing {missing_field}"
            );
            assert_eq!(
                readiness.payload["steps"][0]["ready"], false,
                "missing {missing_field}"
            );
        }
    }

    #[test]
    fn an_unsigned_consent_form_is_one_blocker_and_disclosure_is_never_required() {
        let mut input = ready_input();
        input.qualification_status = "in_progress".to_string();
        input.compliance_status = "documents_sent".to_string();
        input.dsgvo_document_signed = false;

        let readiness = evaluate_lead_conversion_readiness(&input);

        assert_eq!(
            readiness.qualification_reasons,
            vec!["Compliance is not signed yet".to_string()]
        );
        assert_eq!(
            readiness.conversion_reasons,
            vec![
                "Lead must be qualified before conversion".to_string(),
                "Signed DSGVO document is missing".to_string(),
            ]
        );
    }

    #[test]
    fn converted_patient_id_forces_conversion_ready_false() {
        let mut input = ready_input();
        input.converted_patient_id = Some(Uuid::new_v4());

        let readiness = evaluate_lead_conversion_readiness(&input);

        assert!(readiness.qualification_ready);
        assert!(!readiness.conversion_ready);
        assert_eq!(
            readiness.conversion_reasons,
            vec!["Lead is already converted".to_string()]
        );
        assert_eq!(
            readiness.payload["conversion_ready"].as_bool(),
            Some(false),
            "payload must mirror the computed conversion gate"
        );
        assert!(
            readiness.payload["blocking_reasons"]
                .as_array()
                .is_some_and(|reasons| reasons
                    .iter()
                    .any(|value| value == "Lead is already converted")),
            "payload must keep the converted-lead blocking reason"
        );
    }
}

mod auto_purge_tests {
    use super::super::*;
    use chrono::{Duration, Utc};

    fn now() -> chrono::DateTime<chrono::Utc> {
        Utc::now()
    }

    #[test]
    fn prospect_of_unconverted_lead_is_purged() {
        assert!(should_purge_prospect("prospective", false));
    }

    #[test]
    fn prospect_of_converted_lead_is_never_purged() {
        assert!(!should_purge_prospect("prospective", true));
    }

    #[test]
    fn active_patient_is_never_purged() {
        assert!(!should_purge_prospect("active", false));
        assert!(!should_purge_prospect("active", true));
    }

    #[test]
    fn inactive_patient_is_never_purged() {
        assert!(!should_purge_prospect("inactive", false));
    }

    #[test]
    fn deleted_patient_is_never_purged_again() {
        assert!(!should_purge_prospect("deleted", false));
    }

    #[test]
    fn archived_older_than_retention_is_purged() {
        let ref_at = now() - Duration::days(200);
        assert!(should_auto_purge(
            "archived",
            None,
            "Alice",
            ref_at,
            now(),
            180
        ));
    }

    #[test]
    fn not_qualified_older_than_retention_is_purged() {
        let ref_at = now() - Duration::days(200);
        assert!(should_auto_purge(
            "not_qualified",
            None,
            "Bob",
            ref_at,
            now(),
            180
        ));
    }

    #[test]
    fn archived_within_retention_is_kept() {
        let ref_at = now() - Duration::days(90);
        assert!(!should_auto_purge(
            "archived",
            None,
            "Alice",
            ref_at,
            now(),
            180
        ));
    }

    #[test]
    fn already_anonymized_sentinel_name_is_skipped() {
        let ref_at = now() - Duration::days(365);
        assert!(!should_auto_purge(
            "archived",
            None,
            ANONYMIZED_FIRST_NAME,
            ref_at,
            now(),
            180
        ));
    }

    #[test]
    fn already_marked_delete_anonymized_is_skipped() {
        let ref_at = now() - Duration::days(365);
        assert!(!should_auto_purge(
            "archived",
            Some("delete_anonymized"),
            "Alice",
            ref_at,
            now(),
            180
        ));
    }

    #[test]
    fn an_anonymised_lead_keeps_only_a_reason_code() {
        for code in [
            "not_our_lead",
            "duplicate",
            "costs",
            "other",
            "dsgvo_erasure",
            "auto_purge_storage_limitation",
            "auto_purge_unqualified_retention",
        ] {
            assert_eq!(anonymised_failure_reason(code), code);
        }
        for typed in [
            "Synthetischer QA-Fall: Patient aus gesperrtem Land",
            "Anna Muster hat abgesagt",
            "mueller",
            "Diagnose: Diabetes",
            "",
        ] {
            assert_eq!(anonymised_failure_reason(typed), "other", "{typed}");
        }
    }

    #[test]
    fn the_deletion_scrubs_typed_words_but_keeps_codes() {
        use super::super::{
            ERASED_AUDIT_TEXT, failure_reason_is_free_text, scrubbed_audit_context,
            scrubbed_lifecycle_event,
        };
        use serde_json::json;
        assert!(failure_reason_is_free_text("Ben Muster, Diagnose X"));
        assert!(!failure_reason_is_free_text(" costs "));
        assert!(!failure_reason_is_free_text(
            "auto_purge_storage_limitation"
        ));
        assert!(!failure_reason_is_free_text("  "));

        let (note, metadata) = scrubbed_lifecycle_event(
            "status_change",
            Some("Ben Muster, Diagnose X"),
            &json!({ "status": "not_qualified" }),
        )
        .unwrap();
        assert_eq!(note.as_deref(), Some("other"));
        assert_eq!(metadata, json!({ "status": "not_qualified" }));
        let (note, metadata) = scrubbed_lifecycle_event(
            "archived",
            Some("duplicate"),
            &json!({ "resolution": "archived", "note": "Interne Notiz" }),
        )
        .unwrap();
        assert_eq!(note.as_deref(), Some("duplicate"));
        assert_eq!(metadata, json!({ "resolution": "archived" }));
        assert_eq!(
            scrubbed_lifecycle_event("converted", Some("Lead converted to patient"), &json!({})),
            None
        );
        assert_eq!(
            scrubbed_lifecycle_event("deleted", Some("other"), &json!({ "note": null })),
            None
        );

        let context = json!({
            "status": "not_qualified",
            "reason": "Ben Muster, Diagnose X",
            "note": "Interne Notiz",
            "lead_reason": "costs",
            "reason_free_text": true,
            "cancelled_service_ids": []
        });
        let scrubbed = scrubbed_audit_context(&context).unwrap();
        assert_eq!(scrubbed["reason"], ERASED_AUDIT_TEXT);
        assert_eq!(scrubbed["note"], ERASED_AUDIT_TEXT);
        assert_eq!(scrubbed["lead_reason"], "costs");
        assert_eq!(scrubbed["reason_free_text"], true);
        assert_eq!(scrubbed["status"], "not_qualified");
        assert_eq!(scrubbed["cancelled_service_ids"], json!([]));
        assert_eq!(scrubbed_audit_context(&scrubbed), None, "idempotent");
        assert_eq!(
            scrubbed_audit_context(&json!({ "reason": "no_response", "note": null })),
            None
        );
    }

    #[test]
    fn converted_lead_is_never_purged() {
        let ref_at = now() - Duration::days(3650);
        assert!(!should_auto_purge(
            "converted",
            None,
            "Alice",
            ref_at,
            now(),
            180
        ));
    }

    #[test]
    fn boundary_at_exactly_retention_days_is_purged() {
        let ref_at = now() - Duration::days(180);
        assert!(should_auto_purge(
            "archived",
            None,
            "Alice",
            ref_at,
            now(),
            180
        ));
    }

    #[test]
    fn new_lead_is_never_purged() {
        let ref_at = now() - Duration::days(3650);
        assert!(!should_auto_purge("new", None, "Alice", ref_at, now(), 180));
    }

    #[test]
    fn in_progress_lead_is_never_purged() {
        let ref_at = now() - Duration::days(3650);
        assert!(!should_auto_purge(
            "in_progress",
            None,
            "Alice",
            ref_at,
            now(),
            180
        ));
    }
}

mod repeat_conversion_relation_tests {
    use super::super::*;

    fn identity(
        contact_id: Option<Uuid>,
        citizenships: &[&str],
    ) -> crate::services::lead_guardian_identity::CanonicalGuardianIdentity {
        crate::services::lead_guardian_identity::CanonicalGuardianIdentity {
            contact_id,
            related_patient_id: None,
            position: 0,
            name: "Anna Muster".into(),
            citizenships: citizenships.iter().map(|code| code.to_string()).collect(),
            residences: Vec::new(),
            role: "legal_representative".into(),
            contact: json!({}),
            extras: json!({}),
        }
    }

    #[test]
    fn the_conversion_keeps_each_contacts_citizenships_on_its_relation() {
        let anna = Uuid::from_bytes([1; 16]);
        let ben = Uuid::from_bytes([2; 16]);
        let kept = relation_citizenships_by_contact(vec![
            identity(Some(anna), &["DE", "UA"]),
            identity(Some(ben), &[]),
            identity(None, &["PL"]),
        ]);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[&anna], vec!["DE".to_string(), "UA".to_string()]);
    }

    #[test]
    fn a_repeat_request_takes_the_relations_valid_citizenships() {
        assert_eq!(
            repeat_representative_citizenships(vec![
                "de".into(),
                " UA ".into(),
                "DE".into(),
                "Ukraine".into(),
                "XX".into(),
            ]),
            vec!["DE".to_string(), "UA".to_string()]
        );
        assert!(repeat_representative_citizenships(Vec::new()).is_empty());
    }

    fn relation(n: u8, name: &str, relation_type: &str) -> ExistingRelation {
        ExistingRelation {
            id: Uuid::from_bytes([n; 16]),
            related_patient_id: None,
            related_name: name.into(),
            relation_type: relation_type.into(),
            source_contact_id: None,
        }
    }

    #[test]
    fn a_repeat_conversion_finds_the_relation_of_the_same_person() {
        let contact = Uuid::from_bytes([9; 16]);
        let older = relation(1, "Anna Muster", "parent");
        assert_eq!(
            matching_relation(
                std::slice::from_ref(&older),
                &[],
                None,
                None,
                "Anna Muster",
                "mother"
            ),
            Some(older.id)
        );
        assert_eq!(
            matching_relation(
                std::slice::from_ref(&older),
                &[],
                None,
                None,
                "Anna Petrovna Muster",
                "mother"
            ),
            Some(older.id)
        );
        assert_eq!(
            matching_relation(
                std::slice::from_ref(&older),
                &[],
                None,
                None,
                "Anna Muster",
                "spouse"
            ),
            None
        );
        assert_eq!(
            matching_relation(
                std::slice::from_ref(&older),
                &[older.id],
                None,
                None,
                "Anna Muster",
                "mother"
            ),
            None
        );
        let created = ExistingRelation {
            source_contact_id: Some(contact),
            ..relation(2, "Anna Alt", "mother")
        };
        assert_eq!(
            matching_relation(
                &[older.clone(), created.clone()],
                &[],
                Some(contact),
                None,
                "Anna Neu",
                "mother"
            ),
            Some(created.id)
        );
        assert_eq!(
            matching_relation(
                &[older.clone(), created.clone()],
                &[],
                Some(created.id),
                None,
                "Anna Alt",
                "mother"
            ),
            Some(created.id)
        );
        assert_eq!(
            matching_relation(
                std::slice::from_ref(&created),
                &[],
                Some(Uuid::from_bytes([8; 16])),
                None,
                "Anna Alt",
                "mother"
            ),
            None
        );
        let person = Uuid::from_bytes([7; 16]);
        let linked = ExistingRelation {
            related_patient_id: Some(person),
            ..relation(3, "Ben Muster", "parent")
        };
        assert_eq!(
            matching_relation(
                std::slice::from_ref(&linked),
                &[],
                None,
                Some(person),
                "Benjamin Muster",
                "father"
            ),
            Some(linked.id)
        );
        assert_eq!(
            matching_relation(
                std::slice::from_ref(&linked),
                &[],
                None,
                Some(Uuid::from_bytes([6; 16])),
                "Ben Muster",
                "father"
            ),
            None
        );
        let first = relation(4, "Anna Maria Muster", "mother");
        let second = relation(5, "Anna Luise Muster", "mother");
        assert_eq!(
            matching_relation(&[first, second], &[], None, None, "Anna Muster", "mother"),
            None
        );
    }
}

mod payer_relation_tests {
    use super::super::payer_relation_type;

    #[test]
    fn a_payers_relationship_becomes_a_relation_type() {
        assert_eq!(payer_relation_type(Some("parent")), "parent");
        assert_eq!(payer_relation_type(Some("grandparent")), "relative");
        assert_eq!(payer_relation_type(Some("sibling")), "sibling");
        assert_eq!(payer_relation_type(Some("employer")), "other");
        assert_eq!(payer_relation_type(None), "other");
    }
}
