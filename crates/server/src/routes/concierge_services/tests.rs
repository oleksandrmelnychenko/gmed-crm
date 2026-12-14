mod service_kind_tests {
    use super::super::derive_service_kind;

    #[test]
    fn a_ticket_alone_is_not_a_flight() {
        assert_eq!(derive_service_kind(None, None, "Museum tickets"), "other");
        assert_eq!(
            derive_service_kind(None, None, "Ticket für die Oper"),
            "other"
        );
        assert_eq!(
            derive_service_kind(None, None, "Plane ticket to Kyiv"),
            "flight"
        );
        assert_eq!(derive_service_kind(None, None, "Flight home"), "flight");
    }

    #[test]
    fn a_ride_from_the_hotel_is_not_a_hotel() {
        assert_eq!(
            derive_service_kind(None, None, "QA-LC Chauffeur Hotel → Helios (Concierge)"),
            "chauffeur"
        );
        assert_eq!(
            derive_service_kind(None, None, "Hotel transfer to the clinic"),
            "transfer"
        );
        assert_eq!(derive_service_kind(None, None, "Hotel Adlon"), "hotel");
        assert_eq!(derive_service_kind(None, None, "Begleitung"), "other");
    }

    #[test]
    fn the_partner_category_and_an_explicit_category_win_over_the_title() {
        assert_eq!(
            derive_service_kind(
                Some("nonmedical_restaurants"),
                None,
                "Hotel restaurant dinner"
            ),
            "other"
        );
        assert_eq!(
            derive_service_kind(Some("nonmedical_hotels"), None, "Room"),
            "hotel"
        );
        assert_eq!(
            derive_service_kind(None, Some("transfer"), "Hotel pickup"),
            "transfer"
        );
        assert_eq!(
            derive_service_kind(Some("nonmedical_other"), Some("Freizeit"), "VIP terminal"),
            "vip_terminal"
        );
    }
}

mod completion_tests {
    use super::super::normalize_optional_non_negative;
    use crate::services::concierge_service_tasks::completion_precedes_start;
    use chrono::{NaiveDate, TimeZone, Utc};

    #[test]
    fn a_service_of_a_later_berlin_day_is_not_completed_yet() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 12).unwrap();
        let tomorrow = Utc.with_ymd_and_hms(2026, 11, 13, 7, 0, 0).unwrap();
        assert!(completion_precedes_start(tomorrow, today));
        let late_today = Utc.with_ymd_and_hms(2026, 11, 12, 21, 30, 0).unwrap();
        assert!(!completion_precedes_start(late_today, today));
        let after_midnight = Utc.with_ymd_and_hms(2026, 11, 12, 23, 30, 0).unwrap();
        assert!(completion_precedes_start(after_midnight, today));
    }

    #[test]
    fn negative_amounts_are_refused_on_create() {
        assert_eq!(
            normalize_optional_non_negative(Some(-5.0), "cost_estimate"),
            Err("value must be non-negative")
        );
        assert_eq!(
            normalize_optional_non_negative(Some(-0.01), "actual_cost"),
            Err("value must be non-negative")
        );
        assert_eq!(
            normalize_optional_non_negative(Some(95.25), "cost_estimate"),
            Ok(Some(95.25))
        );
        assert_eq!(
            normalize_optional_non_negative(None, "actual_cost"),
            Ok(None)
        );
    }
}
