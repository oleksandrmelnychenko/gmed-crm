mod priceless_catalog_tests {
    use super::super::{priceless_agency_service, reads_agency_catalog_without_prices};
    use gmed_domain::role::Role;
    use serde_json::json;

    #[test]
    fn the_concierge_reads_agency_services_without_any_price() {
        assert!(reads_agency_catalog_without_prices(Role::Concierge));
        assert!(!reads_agency_catalog_without_prices(Role::Interpreter));
        let full = json!({
            "id": "a",
            "service_key": "transfer",
            "service_name": "Transfer",
            "name_ru": "Трансфер",
            "unit_label": "trip",
            "is_active": true,
            "unit_price": "89.5",
            "currency": "EUR",
            "vat_rate": "19",
            "valid_from": "2026-01-01",
            "valid_to": null,
            "usage_count": 3,
            "due_in_full_on_termination": true,
            "price_versions": [{ "unit_price": "80" }],
        });
        let view = priceless_agency_service(&full);
        let keys = view.as_object().unwrap();
        assert_eq!(view["service_name"], "Transfer");
        assert_eq!(view["name_ru"], "Трансфер");
        assert_eq!(view["unit_label"], "trip");
        for hidden in [
            "unit_price",
            "currency",
            "vat_rate",
            "valid_from",
            "valid_to",
            "usage_count",
            "due_in_full_on_termination",
            "price_versions",
        ] {
            assert!(!keys.contains_key(hidden), "{hidden}");
        }
    }

    #[test]
    fn agency_service_key_update_distinguishes_keep_clear_and_set() {
        use super::super::{AgencyServiceKeyUpdate, parse_agency_service_key_update};

        assert_eq!(
            parse_agency_service_key_update(None),
            Ok(AgencyServiceKeyUpdate::Keep)
        );
        assert_eq!(
            parse_agency_service_key_update(Some("   ")),
            Ok(AgencyServiceKeyUpdate::ClearToGenerated)
        );
        assert_eq!(
            parse_agency_service_key_update(Some(" Interpreter_Hours ")),
            Ok(AgencyServiceKeyUpdate::Set("interpreter_hours".to_string()))
        );
        assert!(parse_agency_service_key_update(Some("bad key!")).is_err());
    }
}

use super::{
    QuoteLineItemInput, compute_quote_totals, contract_number_on, normalize_custom_line_items,
    patient_contract_status, quote_lines_match_persisted, quote_number_on,
};
use chrono::{TimeZone, Utc};
use rust_decimal::Decimal;
use serde_json::json;

#[test]
fn contract_and_quote_numbers_carry_the_german_date() {
    let late_evening_utc = Utc.with_ymd_and_hms(2026, 9, 27, 22, 30, 0).unwrap();
    let berlin = gmed_doc_engine::app_time::date_of(late_evening_utc);
    assert_eq!(contract_number_on(berlin, 7), "FC-20260928-0007");
    assert_eq!(quote_number_on(berlin, 12), "KV-20260928-0012");
    let new_year =
        gmed_doc_engine::app_time::date_of(Utc.with_ymd_and_hms(2026, 12, 31, 23, 30, 0).unwrap());
    assert_eq!(contract_number_on(new_year, 1), "FC-20270101-0001");
}

#[test]
fn a_signed_contract_keeps_its_signing_time_dates_and_conditions() {
    use super::{FrameworkContractTerms, changed_signed_contract_fields};
    use chrono::NaiveDate;
    use serde_json::json;

    let stored = FrameworkContractTerms {
        signed_at: Some(Utc.with_ymd_and_hms(2026, 10, 11, 9, 30, 42).unwrap()),
        valid_from: None,
        valid_to: None,
        conditions: Some(json!({ "discount": 5 })),
    };
    let nothing = FrameworkContractTerms {
        signed_at: None,
        valid_from: None,
        valid_to: None,
        conditions: None,
    };
    assert!(changed_signed_contract_fields(&stored, &nothing).is_empty());
    let same = FrameworkContractTerms {
        signed_at: Some(Utc.with_ymd_and_hms(2026, 10, 11, 9, 30, 0).unwrap()),
        conditions: Some(json!({ "discount": 5 })),
        ..nothing.clone()
    };
    assert!(changed_signed_contract_fields(&stored, &same).is_empty());
    let rewritten = FrameworkContractTerms {
        signed_at: Some(Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap()),
        valid_from: NaiveDate::from_ymd_opt(2026, 1, 1),
        valid_to: NaiveDate::from_ymd_opt(2026, 12, 31),
        conditions: Some(json!({ "discount": 50 })),
    };
    assert_eq!(
        changed_signed_contract_fields(&stored, &rewritten),
        vec!["signed_at", "valid_from", "valid_to", "conditions"]
    );
    let untimed = FrameworkContractTerms {
        signed_at: None,
        ..stored.clone()
    };
    assert_eq!(
        changed_signed_contract_fields(&untimed, &same),
        vec!["signed_at"]
    );
}

#[test]
fn framework_contract_status_maps_to_patient_profile_domain() {
    assert_eq!(patient_contract_status("draft"), "not_started");
    for status in ["sent", "signed", "terminated"] {
        assert_eq!(patient_contract_status(status), status);
    }
}

#[test]
fn generated_signature_documents_need_proof_to_count_as_signed() {
    use super::mark_signed_needs_proof as needs_proof;
    for (kind, template) in [
        ("dsgvo", "privacy_consents"),
        ("confidentiality_release", "confidentiality_release"),
        ("framework_contract", "framework_contract"),
        ("enhanced_due_diligence", "enhanced_due_diligence"),
        ("cost_coverage_declaration", "cost_coverage_declaration"),
        ("other", "lead_self_disclosure"),
        ("other", "enhanced_due_diligence"),
        ("other", "cost_coverage_declaration"),
        ("other", "single_order"),
    ] {
        assert!(
            needs_proof(kind, Some(template), false),
            "{kind} {template}"
        );
        assert!(
            !needs_proof(kind, Some(template), true),
            "{kind} {template}"
        );
    }
    assert!(!needs_proof("enhanced_due_diligence", None, false));
    assert!(!needs_proof("cost_coverage_declaration", Some("  "), false));
    assert!(!needs_proof("identity", Some("passport"), false));
    assert!(!needs_proof("other", Some("gwg_identification"), false));
}

#[test]
fn contracts_have_no_expired_status() {
    assert!(!super::is_valid_contract_status("expired"));
    for status in ["draft", "sent", "signed", "terminated"] {
        assert!(super::is_valid_contract_status(status));
    }
}

#[test]
fn a_signed_contract_with_running_orders_stays_signed() {
    use super::contract_status_rollback_blocked as blocked;
    assert!(blocked("signed", "draft", 1));
    assert!(blocked("signed", "sent", 2));
    assert!(blocked("signed", "sent", 0));
    assert!(!blocked("signed", "signed", 3));
    assert!(!blocked("sent", "draft", 3));
}

#[test]
fn quotes_expire_after_their_valid_until_day() {
    use super::quote_validity_passed as passed;
    let today = chrono::NaiveDate::from_ymd_opt(2026, 9, 28).unwrap();
    assert!(!passed(None, today));
    assert!(!passed(Some(today), today));
    assert!(passed(today.pred_opt(), today));
}

fn quote_line(quantity: f64, unit_price: f64, vat_rate: f64) -> QuoteLineItemInput {
    QuoteLineItemInput {
        description_items: None,
        description: "Dolmetscherleistung".to_string(),
        quantity,
        unit_price,
        vat_rate: Some(vat_rate),
        is_cost_passthrough: None,
        discount_percent: None,
        source_order_leistung_id: None,
        external_document_id: None,
        provider_id: None,
        doctor_id: None,
        notes: None,
        tax_profile_id: None,
    }
}

#[test]
fn a_discounted_quote_line_takes_the_vat_from_the_discounted_net() {
    let mut line = quote_line(2.0, 180.0, 19.0);
    line.discount_percent = Some(json!("10"));
    let items = normalize_custom_line_items(&[line]).expect("valid quote line");
    assert_eq!(items[0].discount_percent.as_deref(), Some("10"));
    assert_eq!(items[0].discount_amount.as_deref(), Some("36"));
    assert_eq!(items[0].line_net, "324");
    assert_eq!(items[0].line_vat, "61.56");
    assert_eq!(items[0].line_gross, "385.56");
    let stored = serde_json::to_value(&items).expect("stored lines");
    assert!(quote_lines_match_persisted(&stored, &items));
    let plain = normalize_custom_line_items(&[quote_line(2.0, 180.0, 19.0)]).expect("valid");
    let plain_json = serde_json::to_value(&plain[0]).expect("json");
    assert!(plain_json.get("discount_percent").is_none());
    assert!(!quote_lines_match_persisted(&stored, &plain));
    let mut invalid = quote_line(1.0, 10.0, 19.0);
    invalid.discount_percent = Some(json!(100.5));
    assert!(normalize_custom_line_items(&[invalid]).is_err());
}

#[test]
fn quote_rounds_vat_midpoints_half_up_like_the_lead_wizard() {
    let items =
        normalize_custom_line_items(&[quote_line(2.5, 95.0, 19.0)]).expect("valid quote line");
    assert_eq!(items[0].line_net, "237.5");
    assert_eq!(items[0].line_vat, "45.13");
    assert_eq!(items[0].line_gross, "282.63");

    let totals = compute_quote_totals(&items);
    assert_eq!(totals.total_net, Decimal::new(23750, 2));
    assert_eq!(totals.total_vat, Decimal::new(4513, 2));
    assert_eq!(totals.total_gross, Decimal::new(28263, 2));
}

#[test]
fn quote_totals_sum_commercially_rounded_lines() {
    let items =
        normalize_custom_line_items(&[quote_line(0.5, 95.0, 19.0), quote_line(4.5, 95.0, 19.0)])
            .expect("valid quote lines");
    assert_eq!(items[0].line_gross, "56.53");
    assert_eq!(items[1].line_gross, "508.73");

    let totals = compute_quote_totals(&items);
    assert_eq!(totals.total_net, Decimal::new(47500, 2));
    assert_eq!(totals.total_vat, Decimal::new(9026, 2));
    assert_eq!(totals.total_gross, Decimal::new(56526, 2));
}

#[test]
fn quote_line_matching_distinguishes_zero_vat_tax_profiles() {
    let profile_a = uuid::Uuid::new_v4();
    let profile_b = uuid::Uuid::new_v4();
    let mut line_a = quote_line(1.0, 200.0, 0.0);
    line_a.tax_profile_id = Some(profile_a);
    let mut line_b = quote_line(1.0, 200.0, 0.0);
    line_b.tax_profile_id = Some(profile_b);

    let items_a = normalize_custom_line_items(&[line_a]).expect("valid");
    let items_b = normalize_custom_line_items(&[line_b]).expect("valid");
    let stored_a = serde_json::to_value(&items_a).expect("json");
    assert!(quote_lines_match_persisted(&stored_a, &items_a));
    assert!(
        !quote_lines_match_persisted(&stored_a, &items_b),
        "changing between 0% tax profiles must mark the quote line as changed"
    );
    let mut legacy = stored_a.clone();
    legacy.as_array_mut().unwrap().iter_mut().for_each(|item| {
        item.as_object_mut().unwrap().remove("tax_profile_id");
    });
    assert!(quote_lines_match_persisted(&legacy, &items_a));
    assert!(quote_lines_match_persisted(&legacy, &items_b));

    let items_plain = normalize_custom_line_items(&[quote_line(1.0, 200.0, 0.0)]).expect("valid");
    let stored_plain = serde_json::to_value(&items_plain).expect("json");
    assert!(quote_lines_match_persisted(&stored_plain, &items_a));
    assert!(quote_lines_match_persisted(&stored_plain, &items_b));
}

#[test]
fn cancelled_linked_service_is_blocked_and_zeroed_for_interim_and_final_billing() {
    use super::build_invoiceable_quote_lines;
    use std::collections::BTreeSet;
    use uuid::Uuid;

    let cancelled_id = Uuid::new_v4();
    let active_id = Uuid::new_v4();
    let line_items = json!([
        {
            "description": "Cancelled consultation",
            "quantity": "2",
            "unit_price": "100",
            "vat_rate": "19",
            "is_cost_passthrough": false,
            "line_net": "200",
            "line_vat": "38",
            "line_gross": "238",
            "source_order_leistung_id": cancelled_id.to_string()
        },
        {
            "description": "Active interpreter hours",
            "quantity": "3",
            "unit_price": "95",
            "vat_rate": "19",
            "is_cost_passthrough": false,
            "line_net": "285",
            "line_vat": "54.15",
            "line_gross": "339.15",
            "source_order_leistung_id": active_id.to_string()
        }
    ]);
    let service_quantities = json!({ active_id.to_string(): 3 });
    let cancelled_ids = BTreeSet::from([cancelled_id]);

    let (enriched, _) = build_invoiceable_quote_lines(
        line_items,
        &json!({}),
        &service_quantities,
        &json!({}),
        &[],
        &[],
        &cancelled_ids,
    );
    let lines = enriched.as_array().expect("enriched array");
    assert_eq!(lines[0]["service_cancelled"], json!(true));
    assert_eq!(lines[0]["interim_blocked"], json!("service_cancelled"));
    assert_eq!(lines[0]["remaining_quantity"], json!("0"));
    assert_eq!(lines[0]["final_quantity"], json!("0"));
    assert_eq!(lines[0]["fully_invoiced"], json!(true));
    assert_eq!(lines[0]["delivery_basis"], json!("actual"));

    assert_eq!(lines[1]["service_cancelled"], json!(false));
    assert_eq!(lines[1]["interim_blocked"], json!(null));
    assert_eq!(lines[1]["remaining_quantity"], json!("3"));
    assert_eq!(lines[1]["fully_invoiced"], json!(false));
}

#[test]
fn framework_contract_deletion_rbac_and_guards() {
    use super::{can_delete_framework_contract, framework_contract_delete_blocker};
    use gmed_domain::role::Role;

    assert!(can_delete_framework_contract(Role::Ceo));
    assert!(can_delete_framework_contract(Role::PatientManager));
    for forbidden in [
        Role::Billing,
        Role::CeoAssistant,
        Role::Sales,
        Role::Concierge,
        Role::Interpreter,
        Role::TeamleadInterpreter,
        Role::ItAdmin,
        Role::Patient,
    ] {
        assert!(
            !can_delete_framework_contract(forbidden),
            "{forbidden:?} must not delete framework contracts"
        );
    }

    assert_eq!(
        framework_contract_delete_blocker("draft", false, false, false, false),
        None
    );

    for status in ["sent", "signed", "terminated"] {
        let (code, _) = framework_contract_delete_blocker(status, false, false, false, false)
            .expect("non-draft blocked");
        assert_eq!(code, "framework_contract_delete_status_blocked");
    }
    assert_eq!(
        framework_contract_delete_blocker("draft", true, false, false, false).map(|(c, _)| c),
        Some("framework_contract_delete_status_blocked")
    );

    assert_eq!(
        framework_contract_delete_blocker("draft", false, true, false, false).map(|(c, _)| c),
        Some("framework_contract_has_linked_orders")
    );
    assert_eq!(
        framework_contract_delete_blocker("draft", false, false, true, false).map(|(c, _)| c),
        Some("framework_contract_has_linked_orders")
    );
    assert_eq!(
        framework_contract_delete_blocker("draft", false, false, false, true).map(|(c, _)| c),
        Some("framework_contract_has_signed_document")
    );
}
