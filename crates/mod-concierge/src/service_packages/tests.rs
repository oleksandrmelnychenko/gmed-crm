mod subscription_tests {
    use super::super::*;

    #[test]
    fn a_package_is_consumed_inside_its_period_only() {
        let day = |value: u32| NaiveDate::from_ymd_opt(2026, 11, value);
        let today = day(10).unwrap();
        assert!(package_period_covers(None, None, today));
        assert!(package_period_covers(day(10), day(10), today));
        assert!(!package_period_covers(day(11), None, today));
        assert!(!package_period_covers(None, day(9), today));
    }

    #[test]
    fn the_concierge_reads_packages_without_any_price() {
        assert!(reads_package_catalog_without_prices(Role::Concierge));
        assert!(!reads_package_catalog_without_prices(Role::Sales));
        let full = serde_json::json!({
            "id": "p",
            "package_key": "gmed_one",
            "name": "GMED One",
            "description": "Programm",
            "is_active": true,
            "currency": "EUR",
            "base_price_net": "1000.00",
            "base_price_vat": "190.00",
            "base_price_gross": "1190.00",
            "tax_profile_id": "t",
            "tax_profile_vat_rate": "19",
            "valid_from": "2026-01-01",
            "price_versions": [{ "base_price_net": "900.00" }],
            "usage_count": 4,
            "items": [{
                "id": "i",
                "agency_service_name": "Transfer",
                "description": "Transfer",
                "included_quantity": "2",
                "unit_label": "trip",
                "overage_unit_price_net": "50.00",
                "agency_service_unit_price": "50.00",
                "agency_service_currency": "EUR",
                "agency_service_vat_rate": "19",
                "agency_service_price_version_id": "v",
                "tax_profile_id": "t",
                "tax_profile_name": "Standard",
                "tax_profile_vat_rate": "19",
            }],
        });
        let view = priceless_service_package(&full);
        assert_eq!(view["name"], "GMED One");
        assert_eq!(view["items"][0]["included_quantity"], "2");
        assert_eq!(view["items"][0]["agency_service_name"], "Transfer");
        let package_keys = view.as_object().unwrap();
        for hidden in [
            "currency",
            "base_price_net",
            "base_price_vat",
            "base_price_gross",
            "tax_profile_id",
            "tax_profile_vat_rate",
            "valid_from",
            "price_versions",
            "usage_count",
        ] {
            assert!(!package_keys.contains_key(hidden), "{hidden}");
        }
        let item_keys = view["items"][0].as_object().unwrap();
        for hidden in [
            "overage_unit_price_net",
            "agency_service_unit_price",
            "agency_service_currency",
            "agency_service_vat_rate",
            "agency_service_price_version_id",
            "tax_profile_id",
            "tax_profile_name",
            "tax_profile_vat_rate",
        ] {
            assert!(!item_keys.contains_key(hidden), "{hidden}");
        }
    }

    #[test]
    fn the_three_tariffs_are_the_account_types() {
        assert_eq!(subscription_kind("gmed_one_programm"), "gmed_one");
        assert_eq!(
            subscription_kind("gmed_reserve_programm_35to49_1"),
            "gmed_reserve"
        );
        assert_eq!(subscription_kind("treatment_ambulant_5"), "treatment");
        assert_eq!(subscription_kind("vip_concierge"), "other");
        assert!(is_order_tariff("GMED_ONE_Programm"));
        assert!(!is_order_tariff("vip_concierge"));
    }
}
