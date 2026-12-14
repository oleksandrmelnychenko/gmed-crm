mod lead_country_tests {
    use super::super::*;

    #[derive(Clone, Copy)]
    struct TestCountryDeps;

    impl StatsDeps for TestCountryDeps {
        async fn patient_not_denied_sql(
            &self,
            _state: &AppState,
            _auth: &AuthUser,
            _patient_col: &str,
        ) -> Result<String, axum::response::Response> {
            Ok("TRUE".to_string())
        }

        fn is_blocked_slot(&self, _auth: &AuthUser, _appointment_type: &str) -> bool {
            false
        }

        async fn open_patient_receivables(
            &self,
            _db: &sqlx::PgPool,
            _currency: &str,
        ) -> Result<Decimal, sqlx::Error> {
            Ok(Decimal::ZERO)
        }

        async fn open_advance_requests(
            &self,
            _db: &sqlx::PgPool,
            _currency: &str,
        ) -> Result<Decimal, sqlx::Error> {
            Ok(Decimal::ZERO)
        }

        fn is_country_code(&self, code: &str) -> bool {
            let upper = code.trim().to_ascii_uppercase();
            upper.len() == 2 && gmed_doc_pdfs::country::german_iso_country_name(&upper).is_some()
        }

        fn sanctions_country_code(&self, value: &str) -> Option<String> {
            match value.trim().to_lowercase().as_str() {
                "germany" | "deutschland" => Some("DE".to_string()),
                "china" => Some("CN".to_string()),
                "polen" | "poland" => Some("PL".to_string()),
                "frankreich" | "france" => Some("FR".to_string()),
                "украина" | "ukraine" => Some("UA".to_string()),
                _ => None,
            }
        }
    }

    #[test]
    fn codes_and_names_of_one_country_are_one_bar() {
        let tally = LeadCountryTally::from_rows(
            &TestCountryDeps,
            [
                (Some("Germany".to_string()), 13),
                (Some("DE".to_string()), 5),
                (Some("deutschland".to_string()), 1),
                (None, 2),
                (Some("  ".to_string()), 1),
                (Some("China".to_string()), 2),
                (Some("Polen".to_string()), 2),
                (Some("Frankreich".to_string()), 1),
                (Some("FR".to_string()), 1),
                (Some("Atlantis".to_string()), 1),
                (Some("atlantis".to_string()), 1),
            ],
        );
        assert_eq!(
            tally.top(10),
            vec![
                json!({ "country": "DE", "label": null, "lead_count": 19 }),
                json!({ "country": null, "label": null, "lead_count": 3 }),
                json!({ "country": "CN", "label": null, "lead_count": 2 }),
                json!({ "country": "FR", "label": null, "lead_count": 2 }),
                json!({ "country": "PL", "label": null, "lead_count": 2 }),
                json!({ "country": null, "label": "Atlantis", "lead_count": 2 }),
            ]
        );
        assert_eq!(tally.known_country_count(), 5);
        assert_eq!(tally.top(1).len(), 1);
    }

    #[test]
    fn lead_country_keys_follow_iso_codes() {
        assert_eq!(
            LeadCountryKey::of(&TestCountryDeps, Some("ua")),
            LeadCountryKey::Code("UA".to_string())
        );
        assert_eq!(
            LeadCountryKey::of(&TestCountryDeps, Some("Украина")),
            LeadCountryKey::Code("UA".to_string())
        );
        assert_eq!(
            LeadCountryKey::of(&TestCountryDeps, Some("XX")),
            LeadCountryKey::Text("xx".to_string())
        );
        assert_eq!(
            LeadCountryKey::of(&TestCountryDeps, Some("")),
            LeadCountryKey::Unspecified
        );
        assert_eq!(
            LeadCountryKey::of(&TestCountryDeps, None),
            LeadCountryKey::Unspecified
        );
    }
}

mod hours_approval_rate_tests {
    use super::super::*;

    #[test]
    fn a_pending_report_keeps_the_approval_rate_below_one_hundred_percent() {
        assert_eq!(
            hours_approval_rate_pct(Decimal::from(2), Decimal::ZERO),
            Some(100.0)
        );
        assert_eq!(
            hours_approval_rate_pct(Decimal::from(2), Decimal::from(2)),
            Some(50.0)
        );
        assert_eq!(
            hours_approval_rate_pct(Decimal::ZERO, Decimal::new(15, 1)),
            Some(0.0)
        );
        assert_eq!(hours_approval_rate_pct(Decimal::ZERO, Decimal::ZERO), None);
    }
}

mod csv_escape_tests {
    use super::super::{csv_escape, csv_row};

    #[test]
    fn text_that_starts_a_formula_is_neutralised() {
        assert_eq!(csv_escape("=1+1"), "'=1+1");
        assert_eq!(csv_escape("=SUM(A1,A2)"), "\"'=SUM(A1,A2)\"");
        assert_eq!(csv_escape("+49 170 1"), "'+49 170 1");
        assert_eq!(
            csv_escape("-2+3+cmd|' /C calc'!A0"),
            "'-2+3+cmd|' /C calc'!A0"
        );
        assert_eq!(csv_escape("@SUM(A1)"), "'@SUM(A1)");
        assert_eq!(csv_escape("\t=1"), "'\t=1");
        assert_eq!(csv_escape("\r=1"), "\"'\r=1\"");
    }

    #[test]
    fn numbers_and_plain_text_are_unchanged() {
        assert_eq!(
            csv_row(&[
                "Klinik A".to_string(),
                "-12.50".to_string(),
                "-3".to_string(),
                "4.5".to_string(),
                "=cmd".to_string(),
            ]),
            "Klinik A,-12.50,-3,4.5,'=cmd"
        );
        assert_eq!(csv_escape("Muster, Anna"), "\"Muster, Anna\"");
    }
}

mod case_reason_access_tests {
    use super::super::role_reads_case_reasons;
    use gmed_domain::role::Role;

    #[test]
    fn only_clinical_record_readers_get_the_case_reasons() {
        for role in [Role::Ceo, Role::CeoAssistant, Role::PatientManager] {
            assert!(role_reads_case_reasons(role), "{role:?}");
        }
        for role in [
            Role::TeamleadInterpreter,
            Role::Interpreter,
            Role::Billing,
            Role::Sales,
            Role::Concierge,
            Role::ItAdmin,
        ] {
            assert!(!role_reads_case_reasons(role), "{role:?}");
        }
    }
}
