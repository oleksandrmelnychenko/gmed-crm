mod patient_contact_validation_tests {
    use super::super::{
        PatientContactRequest, is_valid_contact_email, is_valid_contact_phone,
        validate_patient_contact_payload,
    };

    fn contact(kind: &str, value: &str) -> PatientContactRequest {
        PatientContactRequest {
            contact_kind: kind.to_string(),
            contact_type: None,
            value: value.to_string(),
            is_primary: None,
            notes: None,
        }
    }

    #[test]
    fn email_follows_the_lead_wizard_rule() {
        for valid in ["anna@example.com", " anna.muster@klinik.co.uk "] {
            assert!(is_valid_contact_email(valid), "{valid}");
        }
        for invalid in [
            "a@b.c",
            "a@b.c.",
            "bad@x",
            "bad@",
            "@example.com",
            "a b@example.com",
            "a@@b.de",
            "a@b.",
            "plain",
        ] {
            assert!(!is_valid_contact_email(invalid), "{invalid}");
        }
    }

    #[test]
    fn phone_needs_at_least_six_digits() {
        assert!(is_valid_contact_phone("+49 (151) 123-456"));
        assert!(is_valid_contact_phone("0151123456"));
        assert!(!is_valid_contact_phone("abc"));
        assert!(!is_valid_contact_phone("+49 12"));
    }

    #[test]
    fn contact_values_are_checked_by_kind_and_may_stay_empty() {
        assert_eq!(
            validate_patient_contact_payload(&contact("email", "bad@x")),
            Err("Enter a valid email address")
        );
        assert_eq!(
            validate_patient_contact_payload(&contact("phone", "abc")),
            Err("Enter a valid phone number")
        );
        assert!(validate_patient_contact_payload(&contact("email", "anna@example.com")).is_ok());
        assert!(validate_patient_contact_payload(&contact("phone", "+49 151 1234567")).is_ok());
        assert!(validate_patient_contact_payload(&contact("email", "  ")).is_ok());
        assert!(validate_patient_contact_payload(&contact("phone", "")).is_ok());
    }
}

mod nationality_validation_tests {
    use super::super::{ALLOWED_PATIENT_NATIONALITIES, validate_optional_patient_select};

    #[test]
    fn accepts_comprehensive_iso_citizenship_codes_and_legacy_values() {
        assert!(
            validate_optional_patient_select(
                Some("FR"),
                &ALLOWED_PATIENT_NATIONALITIES,
                "nationality",
            )
            .is_ok()
        );
        assert!(
            validate_optional_patient_select(
                Some("JP"),
                &ALLOWED_PATIENT_NATIONALITIES,
                "nationality",
            )
            .is_ok()
        );
        assert!(
            validate_optional_patient_select(
                Some("German"),
                &ALLOWED_PATIENT_NATIONALITIES,
                "nationality",
            )
            .is_ok()
        );
        assert!(
            validate_optional_patient_select(
                Some("ZZ"),
                &ALLOWED_PATIENT_NATIONALITIES,
                "nationality",
            )
            .is_err()
        );
    }
}

mod patient_language_validation_tests {
    use super::super::{
        normalize_patient_language_values, normalize_patient_language_values_for_update,
        validate_patient_languages,
    };

    #[test]
    fn accepts_and_normalizes_iso_639_1_languages() {
        let input = vec!["uz".to_string(), " UZ ".to_string(), "de".to_string()];

        assert!(validate_patient_languages(Some(&input)).is_ok());
        assert_eq!(
            normalize_patient_language_values(Some(input)).unwrap(),
            vec!["uz".to_string(), "de".to_string()]
        );
    }

    #[test]
    fn rejects_unknown_language_codes() {
        let input = vec!["xx".to_string()];

        assert_eq!(
            validate_patient_languages(Some(&input)),
            Err("Invalid patient language")
        );
    }

    #[test]
    fn preserves_legacy_values_during_update() {
        let current = vec!["Legacy language".to_string()];

        assert_eq!(
            normalize_patient_language_values_for_update(
                vec![" legacy LANGUAGE ".to_string()],
                &current,
            )
            .unwrap(),
            current
        );
    }
}

mod profile_change_tests {
    use super::super::{changed_profile_fields, legal_status_changed_keys};
    use serde_json::json;

    #[test]
    fn a_phone_change_names_only_the_phone() {
        let before = json!({
            "first_name": "Mia", "phone_primary": "+49 30 1234567", "email": null,
            "languages": [], "notes": "", "address_city": "Berlin"
        });
        let after = json!({
            "first_name": "Mia", "phone_primary": "+49 30 7654321", "email": "",
            "languages": [], "notes": null, "address_city": " Berlin "
        });
        assert_eq!(
            changed_profile_fields(&before, &after),
            vec!["phone_primary"]
        );
        assert!(changed_profile_fields(&before, &before).is_empty());
        let added = json!({ "languages": ["de", "uk"], "email": "mia.muster@example.com" });
        assert_eq!(
            changed_profile_fields(&before, &added),
            vec!["email", "languages"]
        );
    }

    #[test]
    fn a_phone_change_of_an_older_record_names_only_the_phone() {
        use super::super::{contact_list_changed_beyond_legacy_fields, shown_citizenships};
        let before = json!({
            "phone_primary": "+49 30 1234567", "email": "anna.muster@example.com",
            "nationality": "Deutschland",
            "citizenships": shown_citizenships(Vec::new(), Some("Deutschland")),
        });
        let after = json!({
            "phone_primary": "+49 30 7654321", "email": "anna.muster@example.com",
            "nationality": "DE", "citizenships": ["DE"],
        });
        assert_eq!(
            changed_profile_fields(&before, &after),
            vec!["phone_primary"]
        );
        assert_eq!(
            shown_citizenships(vec!["UA".into(), "DE".into()], Some("DE")),
            vec!["UA", "DE"]
        );
        assert!(shown_citizenships(Vec::new(), None).is_empty());
        let moved = json!({ "nationality": "AT", "citizenships": ["AT"] });
        assert_eq!(
            changed_profile_fields(&before, &moved),
            vec!["citizenships", "nationality"]
        );

        let contact = |kind: &str, value: &str, primary: bool| {
            (
                kind.to_string(),
                "private".to_string(),
                value.to_string(),
                primary,
                None::<String>,
            )
        };
        let stored = vec![
            contact("phone", "+49 30 1234567", true),
            contact("email", "anna.muster@example.com", true),
        ];
        let next = vec![
            contact("phone", "+49 30 7654321", true),
            contact("email", "anna.muster@example.com", true),
        ];
        assert!(!contact_list_changed_beyond_legacy_fields(
            &stored, &next, &before, &after
        ));
        let mut with_work = next.clone();
        with_work.push((
            "phone".to_string(),
            "work".to_string(),
            "+49 30 5550401".to_string(),
            false,
            None,
        ));
        assert!(contact_list_changed_beyond_legacy_fields(
            &stored, &with_work, &before, &after
        ));
        let mut noted = stored.clone();
        noted[0].4 = Some("nur abends".to_string());
        assert!(contact_list_changed_beyond_legacy_fields(
            &stored, &noted, &before, &before
        ));
        assert!(!contact_list_changed_beyond_legacy_fields(
            &stored, &stored, &before, &before
        ));
    }

    #[test]
    fn re_sending_the_unchanged_legal_status_changes_nothing() {
        let sent = json!({
            "dsgvo_signed": false, "confidentiality_release_signed": false,
            "identity_verified": false, "document_pack_complete": false,
            "compliance_completed": false, "contract_status": "not_started", "notes": null
        });
        assert!(legal_status_changed_keys(&json!(null), &sent).is_empty());
        assert!(legal_status_changed_keys(&json!({}), &sent).is_empty());
        let stored = json!({
            "dsgvo_signed": true, "confidentiality_release_signed": false,
            "contract_status": "signed", "notes": "Geprüft", "payer_declaration": {"lead_id": "x"}
        });
        let same = json!({
            "dsgvo_signed": true, "confidentiality_release_signed": false,
            "identity_verified": false, "document_pack_complete": false,
            "compliance_completed": false, "contract_status": "signed", "notes": "Geprüft"
        });
        assert!(legal_status_changed_keys(&stored, &same).is_empty());
        let mut changed = same.clone();
        changed["dsgvo_signed"] = json!(false);
        changed["notes"] = json!(null);
        assert_eq!(
            legal_status_changed_keys(&stored, &changed),
            vec!["dsgvo_signed", "notes"]
        );
    }

    #[test]
    fn document_bound_items_change_only_through_signed_documents() {
        use super::super::{manual_document_bound_changes, without_document_bound_items};
        let fresh = json!({});
        assert_eq!(
            manual_document_bound_changes(&fresh, &json!({ "dsgvo_signed": true })),
            vec!["dsgvo_signed"]
        );
        assert_eq!(
            manual_document_bound_changes(
                &fresh,
                &json!({ "dsgvo_signed": true, "confidentiality_release_signed": true })
            ),
            vec!["dsgvo_signed", "confidentiality_release_signed"]
        );
        let legacy = json!({ "dsgvo_signed": true, "confidentiality_release_signed": true });
        assert_eq!(
            manual_document_bound_changes(
                &legacy,
                &json!({ "confidentiality_release_signed": false })
            ),
            vec!["confidentiality_release_signed"]
        );
        assert!(manual_document_bound_changes(&legacy, &legacy).is_empty());
        assert!(
            manual_document_bound_changes(
                &fresh,
                &json!({ "dsgvo_signed": false, "confidentiality_release_signed": false })
            )
            .is_empty()
        );
        assert!(
            manual_document_bound_changes(
                &fresh,
                &json!({ "identity_verified": true, "compliance_completed": true })
            )
            .is_empty()
        );
        let patch = without_document_bound_items(json!({
            "dsgvo_signed": false, "confidentiality_release_signed": false,
            "identity_verified": true, "contract_status": "sent", "notes": null
        }));
        assert_eq!(
            patch,
            json!({ "identity_verified": true, "contract_status": "sent", "notes": null })
        );
    }

    #[test]
    fn a_revoked_consent_stays_active_until_a_new_signature_sets_the_item() {
        use super::super::{active_consent_revocations, consent_revocation_reason};
        let revoked = json!({
            "dsgvo_signed": false,
            "dsgvo_revoked_at": "2026-10-11T22:30:00+00:00",
            "confidentiality_release_signed": true,
        });
        let active = active_consent_revocations(&revoked);
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].0.key, "dsgvo_signed");
        assert_eq!(
            consent_revocation_reason(active[0].0, active[0].1),
            "DSGVO consent was revoked on 12.10.2026"
        );
        let signed_again = json!({
            "dsgvo_signed": true,
            "dsgvo_revoked_at": "2026-10-11T22:30:00+00:00",
        });
        assert!(active_consent_revocations(&signed_again).is_empty());
        assert!(active_consent_revocations(&json!({})).is_empty());
        let both = json!({
            "dsgvo_revoked_at": "2026-10-12T08:00:00Z",
            "confidentiality_release_revoked_at": "2026-10-12T08:00:00Z",
        });
        let active = active_consent_revocations(&both);
        assert_eq!(active.len(), 2);
        assert_eq!(
            consent_revocation_reason(active[1].0, active[1].1),
            "Medical confidentiality release was revoked on 12.10.2026"
        );
    }
}

mod unicode_pdf_tests {
    use super::super::{
        normalize_patient_lab_result_correction_payload, normalize_patient_lab_result_payload,
        normalize_patient_vital_measurement_payload,
    };
    use serde_json::json;

    #[test]
    fn vital_measurement_preserves_date_precision() {
        let date_only = normalize_patient_vital_measurement_payload(&json!({
            "measured_at": "2026-08-11",
            "heart_rate": 68,
        }))
        .expect("date-only vital should normalize");
        assert_eq!(date_only.measured_at_precision, "date");

        let timestamp = normalize_patient_vital_measurement_payload(&json!({
            "measured_at": "2026-08-11T09:00:00Z",
            "heart_rate": 68,
        }))
        .expect("timestamped vital should normalize");
        assert_eq!(timestamp.measured_at_precision, "datetime");

        assert!(
            normalize_patient_vital_measurement_payload(&json!({
                "measured_at": "2026-08-11T09:00:00",
                "heart_rate": 68,
                "source_country": "DE",
                "source_import_id": uuid::Uuid::nil(),
                "source_candidate_id": "vital-1",
            }))
            .is_err(),
            "imported naive datetimes must not be interpreted as UTC",
        );
    }

    #[test]
    fn lab_result_preserves_date_precision_and_rejects_imported_naive_time() {
        let date_only = normalize_patient_lab_result_payload(&json!({
            "measured_at": "2026-08-11",
            "analyte_name": "Leukocytes",
            "result_text": "6.1",
        }))
        .expect("date-only lab result should normalize");
        assert_eq!(date_only.measured_at_precision, "date");

        assert!(
            normalize_patient_lab_result_payload(&json!({
                "measured_at": "2026-08-11T09:00:00",
                "analyte_name": "Leukocytes",
                "result_text": "6.1",
                "source_country": "DE",
                "source_import_id": uuid::Uuid::nil(),
                "source_candidate_id": "lab-1",
            }))
            .is_err(),
            "imported naive lab datetimes must not be interpreted as UTC",
        );
    }

    #[test]
    fn lab_correction_note_limit_counts_unicode_characters() {
        let payload = |correction_note: String| {
            json!({
                "measured_at": "2026-08-11",
                "analyte_name": "Hemoglobin",
                "result_text": "12.8",
                "numeric_result": 12.8,
                "abnormal_flag": "normal",
                "correction_note": correction_note,
            })
        };

        assert!(
            normalize_patient_lab_result_correction_payload(&payload("я".repeat(500))).is_ok(),
            "500 Unicode characters must be accepted",
        );
        assert!(
            normalize_patient_lab_result_correction_payload(&payload("я".repeat(501))).is_err(),
            "501 Unicode characters must be rejected",
        );
    }

    #[test]
    fn lab_correction_requires_consistent_text_and_numeric_projection() {
        assert!(
            normalize_patient_lab_result_correction_payload(&json!({
                "measured_at": "2026-08-11",
                "analyte_name": "Leukozyten",
                "result_text": "14.000",
                "numeric_result": 14000.0,
                "unit": "/μL",
                "abnormal_flag": "unknown",
                "correction_note": "Checked against source",
            }))
            .is_ok(),
            "German thousands grouping must match the explicit numeric projection",
        );
        assert!(
            normalize_patient_lab_result_correction_payload(&json!({
                "measured_at": "2026-08-11",
                "analyte_name": "CRP",
                "result_text": "≤ 0,5 mg/L",
                "numeric_result": 0.5,
                "comparator": "<=",
                "unit": "mg/L",
                "abnormal_flag": "unknown",
                "correction_note": "Checked against source",
            }))
            .is_ok(),
            "comma decimals with a canonicalized Unicode comparator must be accepted",
        );
        for grouped in ["14 000", "14\u{00a0}000", "14\u{202f}000"] {
            assert!(
                normalize_patient_lab_result_correction_payload(&json!({
                    "measured_at": "2026-08-11",
                    "analyte_name": "Leukozyten",
                    "result_text": grouped,
                    "numeric_result": 14000.0,
                    "unit": "/μL",
                    "abnormal_flag": "unknown",
                    "correction_note": "Checked against source",
                }))
                .is_ok(),
                "grouping whitespace in {grouped:?} must be accepted",
            );
        }
        assert!(
            normalize_patient_lab_result_correction_payload(&json!({
                "measured_at": "2026-08-11",
                "analyte_name": "Qualitative result",
                "result_text": "negative",
                "numeric_result": 0.0,
                "abnormal_flag": "normal",
                "correction_note": "Checked against source",
            }))
            .is_err(),
            "textual results must not retain a stale numeric projection",
        );
        for complex_result in ["2+", "1:80", "0-1"] {
            assert!(
                normalize_patient_lab_result_correction_payload(&json!({
                    "measured_at": "2026-08-11",
                    "analyte_name": "Complex qualitative result",
                    "result_text": complex_result,
                    "abnormal_flag": "unknown",
                    "correction_note": "Checked against source",
                }))
                .is_ok(),
                "{complex_result:?} must remain a correctable complex textual value",
            );
        }
        assert!(
            normalize_patient_lab_result_correction_payload(&json!({
                "measured_at": "2026-08-11",
                "analyte_name": "Semi-quantitative result",
                "result_text": "2+",
                "numeric_result": 2.0,
                "abnormal_flag": "unknown",
                "correction_note": "Checked against source",
            }))
            .is_err(),
            "complex textual values must reject a stale numeric projection",
        );
        assert!(
            normalize_patient_lab_result_correction_payload(&json!({
                "measured_at": "2026-08-11",
                "analyte_name": "Hemoglobin",
                "result_text": "13.2 (H)",
                "numeric_result": 13.2,
                "abnormal_flag": "high",
                "correction_note": "Checked against source",
            }))
            .is_ok(),
            "a known high annotation must not be interpreted as a unit",
        );
        assert!(
            normalize_patient_lab_result_correction_payload(&json!({
                "measured_at": "2026-08-11",
                "analyte_name": "Hemoglobin",
                "result_text": "13.2 (H)",
                "numeric_result": 13.2,
                "abnormal_flag": "normal",
                "correction_note": "Checked against source",
            }))
            .is_err(),
            "a high annotation must reject a contradictory abnormal_flag",
        );
        assert!(
            normalize_patient_lab_result_correction_payload(&json!({
                "measured_at": "2026-08-11",
                "analyte_name": "Localized value",
                "result_text": "1.234,5",
                "numeric_result": 1234.5,
                "abnormal_flag": "unknown",
                "correction_note": "Checked against source",
            }))
            .is_ok(),
            "mixed German grouping/decimal separators must be supported",
        );
        assert!(
            normalize_patient_lab_result_correction_payload(&json!({
                "measured_at": "2026-08-11",
                "analyte_name": "Localized value",
                "result_text": "1,234.5",
                "numeric_result": 1234.5,
                "abnormal_flag": "unknown",
                "correction_note": "Checked against source",
            }))
            .is_ok(),
            "mixed English grouping/decimal separators must be supported",
        );
    }
}

mod required_document_rule_tests {
    use super::super::{
        RequiredDocumentCandidate, RequiredPatientDocumentRule, normalized_document_code,
        parse_required_patient_document_rules, required_document_rule_matches,
    };
    use serde_json::json;

    fn default_rules() -> (RequiredPatientDocumentRule, RequiredPatientDocumentRule) {
        let mut rules = parse_required_patient_document_rules(&json!([
            {
                "key": "passport",
                "label": "Reisepass",
                "art": ["identity", "passport", "passport_scan", "personal_passport", "reisepass"],
                "category": ["identity", "passport", "personal_passport"]
            },
            {
                "key": "consent_form",
                "label": "Einverständniserklärung",
                "art": [
                    "consent", "consent_data_release", "consent_data_release_child",
                    "consent_data_release_single", "consent_form",
                    "einverstaendniserklaerung", "gdpr_consent", "privacy_consents"
                ],
                "category": [],
                "signed": true
            }
        ]))
        .unwrap_or_else(|_| panic!("default rules parse"));
        let consent = rules.pop().unwrap();
        let passport = rules.pop().unwrap();
        (passport, consent)
    }

    fn document<'a>(
        art: &'a str,
        generated_template_id: &'a str,
        category: &'a str,
        signed: bool,
    ) -> RequiredDocumentCandidate<'a> {
        RequiredDocumentCandidate {
            art,
            generated_template_id,
            category,
            compliance_kind: "",
            signed,
        }
    }

    #[test]
    fn every_signed_dsgvo_consent_fulfils_the_consent_form() {
        let (passport, consent) = default_rules();
        let converted = RequiredDocumentCandidate {
            art: "dsgvo",
            generated_template_id: "",
            category: "",
            compliance_kind: "dsgvo",
            signed: true,
        };
        assert!(required_document_rule_matches(&consent, &converted));
        assert!(!required_document_rule_matches(&passport, &converted));
        let scan = RequiredDocumentCandidate {
            art: "uploaded_document",
            generated_template_id: "",
            category: "administrative",
            compliance_kind: "dsgvo",
            signed: true,
        };
        assert!(required_document_rule_matches(&consent, &scan));
        let draft = RequiredDocumentCandidate {
            signed: false,
            ..converted
        };
        assert!(!required_document_rule_matches(&consent, &draft));
        let release = RequiredDocumentCandidate {
            art: "confidentiality_release",
            generated_template_id: "confidentiality_release",
            category: "consent",
            compliance_kind: "confidentiality_release",
            signed: true,
        };
        assert!(!required_document_rule_matches(&consent, &release));
        let narrow = parse_required_patient_document_rules(&json!([
            { "key": "consent_form", "label": "EW", "art": ["einverstaendniserklaerung"], "signed": true }
        ]))
        .unwrap_or_else(|_| panic!("narrow rule parses"))
        .pop()
        .unwrap();
        assert!(required_document_rule_matches(&narrow, &converted));
        assert!(required_document_rule_matches(
            &narrow,
            &document("privacy_consents", "privacy_consents", "consent", true)
        ));
    }

    #[test]
    fn another_persons_file_never_fulfils_the_patients_rule() {
        let (passport, consent) = default_rules();
        assert!(required_document_rule_matches(
            &passport,
            &document("passport_scan", "", "", false)
        ));
        assert!(required_document_rule_matches(
            &passport,
            &document("identity", "", "identity", false)
        ));
        for art in ["payer_identity", "representative_identity"] {
            assert!(
                !required_document_rule_matches(&passport, &document(art, "", "identity", false)),
                "{art}"
            );
        }
        for art in ["payer_funds_proof", "representative_authority"] {
            assert!(
                !required_document_rule_matches(
                    &consent,
                    &document(art, "", "administrative", true)
                ),
                "{art}"
            );
        }
    }

    #[test]
    fn passport_rule_accepts_the_category_tree_and_the_identity_document() {
        let (passport, _) = default_rules();
        for (art, category) in [
            ("patient_upload", "personal_passport"),
            ("personal_passport", "personal_passport"),
            ("identity", "administrative"),
            ("document", "identity"),
        ] {
            assert!(
                required_document_rule_matches(&passport, &document(art, "", category, false)),
                "{art} / {category}"
            );
        }
        assert!(!required_document_rule_matches(
            &passport,
            &document("patient_upload", "", "personal_residence_permit", false)
        ));
    }

    #[test]
    fn consent_rule_needs_a_signed_consent_document() {
        let (_, consent) = default_rules();
        assert!(!required_document_rule_matches(
            &consent,
            &document("privacy_consents", "privacy_consents", "consent", false)
        ));
        assert!(required_document_rule_matches(
            &consent,
            &document("privacy_consents", "privacy_consents", "consent", true)
        ));
        assert!(required_document_rule_matches(
            &consent,
            &document(
                "consent_data_release",
                "consent_data_release_child",
                "consent",
                true
            )
        ));
        for (art, template, category) in [
            (
                "patient_sticker",
                "patient_sticker_compact",
                "administrative",
            ),
            (
                "confidentiality_release",
                "confidentiality_release",
                "consent",
            ),
            ("privacy_information", "privacy_information", "consent"),
            (
                "appointment_confirmation",
                "appointment_confirmation",
                "administrative_appointment_confirmation",
            ),
        ] {
            assert!(
                !required_document_rule_matches(&consent, &document(art, template, category, true)),
                "{template}"
            );
        }
        let typed = normalized_document_code("Einverständniserklärung");
        assert_eq!(typed, "einverstaendniserklaerung");
        assert!(required_document_rule_matches(
            &consent,
            &document(&typed, "", "", true)
        ));
    }

    #[test]
    fn a_rule_without_a_boolean_signed_flag_is_invalid() {
        assert!(
            parse_required_patient_document_rules(&json!([
                { "key": "consent_form", "label": "Consent", "art": ["consent"], "signed": "yes" }
            ]))
            .is_err()
        );
        let rules = parse_required_patient_document_rules(&json!([
            { "key": "passport", "label": "Passport", "art": ["Reise-Pass"] }
        ]))
        .unwrap_or_else(|_| panic!("rule parses"));
        assert!(!rules[0].signed);
        assert_eq!(rules[0].art, vec!["reise_pass".to_string()]);
    }

    #[test]
    fn patient_list_search_fields_exclude_hidden_and_masked_policies() {
        use super::super::{FieldPolicy, patient_list_search_fields_sql};
        use std::collections::HashMap;

        let mut policies = HashMap::new();
        policies.insert(
            "name".to_string(),
            FieldPolicy {
                access_level: "full".to_string(),
                condition_type: None,
            },
        );
        policies.insert(
            "email".to_string(),
            FieldPolicy {
                access_level: "masked".to_string(),
                condition_type: None,
            },
        );
        policies.insert(
            "phone".to_string(),
            FieldPolicy {
                access_level: "hidden".to_string(),
                condition_type: None,
            },
        );
        policies.insert(
            "insurance".to_string(),
            FieldPolicy {
                access_level: "hidden".to_string(),
                condition_type: None,
            },
        );
        policies.insert(
            "languages".to_string(),
            FieldPolicy {
                access_level: "full".to_string(),
                condition_type: None,
            },
        );

        let (sql, phone_allowed) = patient_list_search_fields_sql(&policies, false);
        assert!(sql.contains("p.patient_id"));
        assert!(sql.contains("p.first_name"));
        assert!(sql.contains("array_to_string(p.languages, ' ')"));
        assert!(!sql.contains("p.email"));
        assert!(!sql.contains("p.phone_primary"));
        assert!(!sql.contains("p.insurance_provider"));
        assert!(!sql.contains("p.insurance_number"));
        assert!(!phone_allowed);

        let (ceo_sql, ceo_phone) = patient_list_search_fields_sql(&HashMap::new(), true);
        assert!(ceo_sql.contains("p.email"));
        assert!(ceo_sql.contains("p.insurance_number"));
        assert!(ceo_phone);
    }

    #[test]
    fn internal_notes_policy_gates_patient_notes_and_hidden_fields() {
        use super::super::{
            AuthUser, FieldPolicy, Map, Role, Uuid, insert_internal_notes_field,
            patient_detail_hidden_fields,
        };
        use std::collections::HashMap;

        let pm = AuthUser {
            user_id: Uuid::new_v4(),
            role: Role::PatientManager,
            family_id: Uuid::new_v4(),
            access_token_jti: Uuid::new_v4(),
            access_token_expires_at: chrono::Utc::now() + chrono::Duration::hours(1),
            selected_patient_id: None,
        };
        let mut hidden_policies = HashMap::new();
        hidden_policies.insert(
            "internal_notes".to_string(),
            FieldPolicy {
                access_level: "hidden".to_string(),
                condition_type: None,
            },
        );
        let mut map = Map::new();
        insert_internal_notes_field(&mut map, &pm, &hidden_policies, Some("Secret note".into()));
        assert!(map.get("notes").is_none());
        assert!(patient_detail_hidden_fields(&pm, &hidden_policies).contains(&"notes"));

        let mut masked_policies = HashMap::new();
        masked_policies.insert(
            "internal_notes".to_string(),
            FieldPolicy {
                access_level: "masked".to_string(),
                condition_type: None,
            },
        );
        let mut masked_map = Map::new();
        insert_internal_notes_field(
            &mut masked_map,
            &pm,
            &masked_policies,
            Some("Secret note".into()),
        );
        assert_eq!(masked_map.get("notes"), Some(&json!("S***")));
        assert!(!patient_detail_hidden_fields(&pm, &masked_policies).contains(&"notes"));
    }

    #[test]
    fn allergy_category_validation_and_sorting_prioritizes_critical_categories() {
        use super::super::{
            allergy_category_sort_rank, is_critical_allergy_category, parse_allergy_category_input,
        };

        assert_eq!(
            parse_allergy_category_input(true, Some("  MEDICATION ")),
            Ok(Some("medication"))
        );
        assert_eq!(
            parse_allergy_category_input(true, Some("contrast_media")),
            Ok(Some("contrast_media"))
        );
        assert_eq!(parse_allergy_category_input(true, Some("   ")), Ok(None));
        assert_eq!(parse_allergy_category_input(true, None), Ok(None));
        assert!(parse_allergy_category_input(true, Some("pollen")).is_err());

        assert_eq!(
            parse_allergy_category_input(false, Some("medication")),
            Ok(None)
        );
        assert_eq!(
            parse_allergy_category_input(false, Some("anything")),
            Ok(None)
        );

        for critical in ["medication", "plaster", "contrast_media", "iodine", "latex"] {
            assert!(is_critical_allergy_category(Some(critical)), "{critical}");
            assert!(
                allergy_category_sort_rank(Some(critical))
                    < allergy_category_sort_rank(Some("other"))
            );
            assert!(allergy_category_sort_rank(Some(critical)) < allergy_category_sort_rank(None));
        }
        assert!(!is_critical_allergy_category(Some("other")));
        assert!(!is_critical_allergy_category(None));
        assert!(allergy_category_sort_rank(Some("other")) < allergy_category_sort_rank(None));
    }
}
