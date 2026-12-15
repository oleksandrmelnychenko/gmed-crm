use super::*;

#[test]
fn paid_advance_cash_never_nets_the_advance_itself() {
    let dec = |value: &str| value.parse::<rust_decimal::Decimal>().unwrap();
    assert_eq!(
        order_patient_open_gross(dec("0"), dec("600"), dec("400"), dec("0")),
        dec("600")
    );
    assert_eq!(
        order_patient_open_gross(dec("0"), dec("300"), dec("500"), dec("0")),
        dec("300")
    );
    assert_eq!(
        order_patient_open_gross(dec("1000"), dec("600"), dec("400"), dec("0")),
        dec("1200")
    );
    assert_eq!(
        order_patient_open_gross(dec("100"), dec("0"), dec("0"), dec("150")),
        dec("0")
    );
}

#[test]
fn order_numbers_carry_the_german_date() {
    use chrono::TimeZone;
    let late_evening_utc = chrono::Utc
        .with_ymd_and_hms(2026, 9, 27, 22, 30, 0)
        .unwrap();
    assert_eq!(
        order_number_on(gmed_doc_engine::app_time::date_of(late_evening_utc), 42),
        "A-20260928-0042"
    );
}

fn followup_visit(milestone: &str, date: &str, status: &str) -> FollowupVisit {
    FollowupVisit {
        id: Uuid::new_v4(),
        milestone: Some(milestone.to_string()),
        date: chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap(),
        status: status.to_string(),
    }
}

#[test]
fn a_followup_milestone_is_completed_through_its_visits_and_date() {
    let today = chrono::NaiveDate::from_ymd_opt(2026, 9, 28).unwrap();
    let ahead = chrono::NaiveDate::from_ymd_opt(2026, 10, 20).unwrap();
    let open = followup_visit("post_1w", "2026-10-20", "planned");
    let visits = vec![
        open.clone(),
        followup_visit("post_6m", "2026-09-01", "completed"),
    ];

    assert_eq!(
        followup_completion_block(&visits, "post_1w", None, today),
        Some(FollowupCompletionBlock::OpenVisit {
            appointment_id: open.id,
            date: ahead,
        })
    );
    assert_eq!(
        followup_completion_block(&visits, "post_6m", Some(ahead), today),
        None
    );
    assert_eq!(
        followup_completion_block(&visits, "post_1m", Some(ahead), today),
        Some(FollowupCompletionBlock::BeforeDate { date: ahead })
    );
    assert_eq!(
        followup_completion_block(&visits, "post_1m", Some(today), today),
        None
    );
    assert_eq!(
        followup_completion_block(&visits, "post_1m", None, today),
        None
    );
    assert_eq!(
        FollowupCompletionBlock::OpenVisit {
            appointment_id: open.id,
            date: ahead,
        }
        .reason("1-week follow-up"),
        "1-week follow-up visit on 20.10.2026 is still open"
    );
    assert_eq!(
        FollowupCompletionBlock::BeforeDate { date: ahead }.reason("1-month follow-up"),
        "1-month follow-up cannot be completed before 20.10.2026"
    );
}

#[test]
fn billing_closure_lists_every_open_item() {
    assert!(order_billing_closure_reasons(0, 0, &[]).is_empty());
    assert_eq!(
        order_billing_closure_reasons(
            2,
            1,
            &[
                "RE-2026-0007|sent".to_string(),
                "RE-2026-0009|overdue".to_string(),
            ],
        ),
        vec![
            "2 approved service item(s) are not invoiced yet".to_string(),
            "1 draft patient invoice(s) are not issued yet".to_string(),
            "Patient invoice RE-2026-0007 is not paid yet (sent)".to_string(),
            "Patient invoice RE-2026-0009 is not paid yet (overdue)".to_string(),
        ]
    );
}

#[test]
fn open_package_overages_hold_the_closure() {
    assert!(package_overage_closure_reasons(0, 0, 0, true).is_empty());
    assert_eq!(
        package_overage_closure_reasons(1, 0, 2, true),
        vec![
            "1 approved package overage(s) are not invoiced yet".to_string(),
            "2 package overage(s) still await a decision".to_string(),
        ]
    );
    assert_eq!(
        package_overage_closure_reasons(1, 2, 0, false),
        vec![
            "1 approved package overage(s) have no quote to bill them".to_string(),
            "2 approved package overage(s) have no price".to_string(),
        ]
    );
}

#[test]
fn a_new_order_requires_a_positive_prepayment_amount() {
    assert_eq!(
        parse_create_order_prepayment(None, Some("50"), None).ok(),
        Some(None)
    );
    assert_eq!(
        parse_create_order_prepayment(Some(false), Some("50"), Some("2026-10-15T12:00:00Z")).ok(),
        Some(None)
    );
    assert_eq!(
        parse_create_order_prepayment(Some(true), Some(" 150.005 "), Some("2026-10-15T12:00:00Z"))
            .ok(),
        Some(Some(CreateOrderPrepayment {
            amount: rust_decimal::Decimal::new(15001, 2),
            due_at: Some("2026-10-15T12:00:00Z".parse().unwrap()),
        }))
    );
    assert_eq!(
        parse_create_order_prepayment(Some(true), Some("80"), Some("")).ok(),
        Some(Some(CreateOrderPrepayment {
            amount: rust_decimal::Decimal::new(80, 0),
            due_at: None,
        }))
    );
    for (amount, due_at) in [
        (None, None),
        (Some(""), None),
        (Some("0"), None),
        (Some("0.004"), None),
        (Some("-5"), None),
        (Some("abc"), None),
        (Some("10000000000"), None),
        (Some("10"), Some("2026-10-15")),
    ] {
        let response = parse_create_order_prepayment(Some(true), amount, due_at)
            .expect_err("invalid prepayment");
        assert_eq!(
            response.status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{amount:?} {due_at:?}"
        );
    }
}

#[test]
fn new_order_lines_name_where_their_vat_comes_from() {
    let profile = Uuid::new_v4();
    assert_eq!(
        order_line_vat_source(true, Some(profile)),
        (Some(profile), "tax_profile")
    );
    assert_eq!(order_line_vat_source(true, None), (None, "catalog"));
    assert_eq!(order_line_vat_source(false, None), (None, "manual"));
    assert_eq!(
        order_line_vat_source(false, Some(profile)),
        (None, "manual")
    );
}

#[test]
fn copied_interpreter_report_text_is_replaced_by_a_reference() {
    let report_id = Uuid::new_v4();
    let text = "Patient reported chest pain;\nnext visit cardiology";
    let notes = format!(
        "Automatisch aus freigegebenem Dolmetscherbericht {report_id} erstellt\nStunden: 2\nReport: {text}"
    );
    let redacted = redact_interpreter_report_text(Some(notes.clone()), Some(report_id), Some(text))
        .expect("notes stay");
    assert!(!redacted.contains("chest pain"), "{redacted}");
    assert!(!redacted.contains("cardiology"), "{redacted}");
    assert!(redacted.contains("Stunden: 2"), "{redacted}");
    assert!(
        redacted.ends_with(&format!("Bericht: {report_id}")),
        "{redacted}"
    );

    let with_follow_up = format!("{notes}\nManuell: Rechnung an Kasse");
    let redacted =
        redact_interpreter_report_text(Some(with_follow_up), Some(report_id), Some(text))
            .expect("notes stay");
    assert!(
        redacted.contains("Manuell: Rechnung an Kasse"),
        "{redacted}"
    );
    assert!(!redacted.contains("chest pain"), "{redacted}");

    let redacted = redact_interpreter_report_text(
        Some(format!("Stunden: 2\nReport: {text}")),
        Some(report_id),
        Some("edited later"),
    )
    .expect("notes stay");
    assert_eq!(redacted, format!("Stunden: 2\nBericht: {report_id}"));

    assert_eq!(
        redact_interpreter_report_text(Some("Report: manual".to_string()), None, None),
        Some("Report: manual".to_string())
    );
    assert_eq!(
        redact_interpreter_report_text(None, Some(report_id), Some(text)),
        None
    );
}

#[test]
fn order_service_period_accepts_empty_or_forward_ranges() {
    let from = chrono::NaiveDate::from_ymd_opt(2026, 9, 1).expect("valid date");
    let to = chrono::NaiveDate::from_ymd_opt(2026, 9, 15).expect("valid date");

    assert!(validate_order_date_range(None, None).is_ok());
    assert!(validate_order_date_range(Some(from), None).is_ok());
    assert!(validate_order_date_range(Some(from), Some(to)).is_ok());
}

#[test]
fn order_service_period_rejects_a_reversed_range() {
    let from = chrono::NaiveDate::from_ymd_opt(2026, 9, 15).expect("valid date");
    let to = chrono::NaiveDate::from_ymd_opt(2026, 9, 1).expect("valid date");

    let response = validate_order_date_range(Some(from), Some(to))
        .expect_err("reversed period must be rejected");
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[test]
fn pass_through_services_stay_out_of_the_agency_margin() {
    let passthrough = PassthroughAmounts {
        revenue_net: rust_decimal::Decimal::new(1200, 0),
        cost_net: rust_decimal::Decimal::new(1150, 0),
    };
    assert_eq!(
        passthrough.margin_of(
            rust_decimal::Decimal::new(384_605, 2),
            rust_decimal::Decimal::new(1770, 0)
        ),
        rust_decimal::Decimal::new(202_605, 2)
    );
    assert_eq!(
        PassthroughAmounts::default().margin_of(
            rust_decimal::Decimal::new(100, 0),
            rust_decimal::Decimal::new(40, 0)
        ),
        rust_decimal::Decimal::new(60, 0)
    );
}

#[test]
fn concierge_sale_price_is_quantity_times_unit_price_in_cents() {
    assert_eq!(
        concierge_sale_price(
            rust_decimal::Decimal::new(2, 0),
            rust_decimal::Decimal::new(18_000, 2)
        ),
        rust_decimal::Decimal::new(36_000, 2)
    );
    assert_eq!(
        concierge_sale_price(
            rust_decimal::Decimal::new(15, 1),
            rust_decimal::Decimal::new(3333, 2)
        ),
        rust_decimal::Decimal::new(5000, 2)
    );
}

#[test]
fn a_concierge_service_counts_exactly_only_through_its_invoice_line() {
    assert_eq!(
        concierge_sale_state("billed", true),
        ConciergeSaleState::Invoiced
    );
    assert_eq!(
        concierge_sale_state("settled", true),
        ConciergeSaleState::Invoiced
    );
    assert_eq!(
        concierge_sale_state("billed", false),
        ConciergeSaleState::BilledWithoutInvoiceLine
    );
    assert_eq!(
        concierge_sale_state("settled", false),
        ConciergeSaleState::BilledWithoutInvoiceLine
    );
    assert_eq!(
        concierge_sale_state("ready", false),
        ConciergeSaleState::NotBilled
    );
    assert_eq!(
        concierge_sale_state("draft", false),
        ConciergeSaleState::NotBilled
    );
}

#[test]
fn explicit_null_clears_optional_fields_in_order_flow_patches() {
    let debt: UpdateOrderDebtManagementRequest = serde_json::from_str(
        r#"{"note": null, "owner_user_id": null, "next_review_at": null, "resolution_note": "cleared"}"#,
    )
    .expect("debt patch parses");
    assert_eq!(debt.note, Some(None));
    assert_eq!(debt.owner_user_id, Some(None));
    assert_eq!(debt.next_review_at, Some(None));
    assert_eq!(debt.last_contact_at, None);
    assert_eq!(debt.resolution_note, Some(Some("cleared".to_string())));

    let exec: UpdateOrderExecutionFlowRequest =
        serde_json::from_str(r#"{"deviation_note": null}"#).expect("execution patch parses");
    assert_eq!(exec.deviation_note, Some(None));
    assert_eq!(exec.execution_summary, None);

    let followup: UpdateOrderFollowupFlowRequest =
        serde_json::from_str(r#"{"followup_summary": null, "followup_1w_date": null}"#)
            .expect("followup patch parses");
    assert_eq!(followup.followup_summary, Some(None));
    assert_eq!(followup.followup_1w_date, Some(None));
    assert_eq!(followup.followup_1m_date, None);

    assert_eq!(parse_optional_date_update(None, "d").unwrap(), None);
    assert_eq!(
        parse_optional_date_update(Some(None), "d").unwrap(),
        Some(None)
    );
    assert_eq!(
        parse_optional_date_update(Some(Some("")), "d").unwrap(),
        Some(None)
    );
    assert_eq!(
        parse_optional_date_update(Some(Some("2026-12-01")), "d").unwrap(),
        Some(Some(
            chrono::NaiveDate::from_ymd_opt(2026, 12, 1).expect("valid date")
        ))
    );
}

#[test]
fn resolve_interpreter_briefing_status_resets_not_needed_when_required() {
    assert_eq!(
        resolve_interpreter_briefing_status(false, Some("completed"), "pending"),
        "not_needed"
    );
    assert_eq!(
        resolve_interpreter_briefing_status(true, None, "not_needed"),
        "pending"
    );
    assert_eq!(
        resolve_interpreter_briefing_status(true, Some("not_needed"), "not_needed"),
        "pending"
    );
    assert_eq!(
        resolve_interpreter_briefing_status(true, None, "completed"),
        "completed"
    );
    assert_eq!(
        resolve_interpreter_briefing_status(true, Some("completed"), "not_needed"),
        "completed"
    );
}

#[test]
fn concierge_billing_closure_reason_reports_unbilled_services() {
    assert_eq!(concierge_billing_closure_reason(0), None);
    assert_eq!(
        concierge_billing_closure_reason(2),
        Some("2 billable concierge service(s) are not invoiced yet".to_string())
    );
}

#[test]
fn planning_blocking_reasons_follow_planning_steps_order() {
    assert_eq!(
        build_planning_blocking_reasons(false, false, false, true, true, true, false, false),
        vec![
            "At least one confirmed medical appointment is required",
            "Required non-medical services still need a confirmed booking",
            "Treatment plan must be finalized before execution",
            "Preparation documents still need to be sent",
            "Interpreter briefing is still pending",
        ]
    );
    assert_eq!(
        build_planning_blocking_reasons(false, true, false, true, false, false, false, false),
        vec![
            "At least one confirmed medical appointment is required",
            "Treatment plan must be finalized before execution",
            "Interpreter is required but not assigned yet",
            "Preparation documents still need to be sent",
        ]
    );
    assert_eq!(
        build_planning_blocking_reasons(true, true, true, true, true, false, false, false),
        vec![
            "Assigned interpreter has not confirmed yet",
            "Preparation documents still need to be sent",
        ]
    );
}

#[test]
fn economics_planned_excludes_basket_when_planned_exists_and_skips_unbillable() {
    assert!(economics_line_counts_as_planned(
        true, true, false, true, false, true
    ));
    assert!(!economics_line_counts_as_planned(
        true, true, false, true, true, true
    ));
    assert!(economics_line_counts_as_planned(
        true, true, false, true, true, false
    ));
    assert!(!economics_line_counts_as_planned(
        true, true, false, false, false, true
    ));
    assert!(!economics_line_counts_as_planned(
        true, true, false, false, true, false
    ));
    assert!(!economics_line_counts_as_planned(
        true, true, true, true, false, true
    ));
    assert!(!economics_line_counts_as_planned(
        false, true, false, true, false, true
    ));
    assert!(!economics_line_counts_as_planned(
        true, false, false, true, false, true
    ));
}

#[test]
fn delivery_chunk_parsing_accepts_decimals_and_rejects_bad_inputs() {
    let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();
    let parsed = parse_delivery_chunks(
        &[
            DeliveryChunkRequest {
                service_date: "2026-12-01".into(),
                quantity: serde_json::json!("2,5"),
            },
            DeliveryChunkRequest {
                service_date: "2026-12-07".into(),
                quantity: serde_json::json!(3.25),
            },
        ],
        today,
    )
    .unwrap();
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].quantity, rust_decimal::Decimal::new(25, 1));
    assert_eq!(parsed[1].quantity, rust_decimal::Decimal::new(325, 2));

    assert!(matches!(
        parse_delivery_chunks(&[], today),
        Err(DeliveryPlanError::Unprocessable(_))
    ));
    assert!(matches!(
        parse_delivery_chunks(
            &[DeliveryChunkRequest {
                service_date: "2026-12-08".into(),
                quantity: serde_json::json!(1),
            }],
            today,
        ),
        Err(DeliveryPlanError::Unprocessable(_))
    ));
    assert!(matches!(
        parse_delivery_chunks(
            &[DeliveryChunkRequest {
                service_date: "2026-12-07".into(),
                quantity: serde_json::json!(0),
            }],
            today,
        ),
        Err(DeliveryPlanError::Unprocessable(_))
    ));
    let too_many: Vec<DeliveryChunkRequest> = (0..=MAX_DELIVERY_CHUNKS)
        .map(|_| DeliveryChunkRequest {
            service_date: "2026-12-07".into(),
            quantity: serde_json::json!(1),
        })
        .collect();
    assert!(matches!(
        parse_delivery_chunks(&too_many, today),
        Err(DeliveryPlanError::Unprocessable(_))
    ));
}

#[test]
fn service_delivery_planner_handles_full_split_partial_excess_and_guards() {
    let d1 = chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
    let d2 = chrono::NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
    let d3 = chrono::NaiveDate::from_ymd_opt(2026, 12, 5).unwrap();
    let nine = rust_decimal::Decimal::from(9);
    let price = rust_decimal::Decimal::from(100);
    let chunk = |day, qty: i64| PlannedDeliveryChunk {
        service_date: day,
        quantity: rust_decimal::Decimal::from(qty),
    };

    assert_eq!(
        plan_service_delivery(nine, price, false, d1, None, false),
        Ok(DeliveryExecutionPlan::SingleInPlace { service_date: d1 })
    );
    assert_eq!(
        plan_service_delivery(nine, price, false, d1, Some(vec![chunk(d2, 9)]), false),
        Ok(DeliveryExecutionPlan::SingleInPlace { service_date: d2 })
    );
    assert_eq!(
        plan_service_delivery(
            nine,
            price,
            true,
            d1,
            Some(vec![chunk(d1, 3), chunk(d2, 4), chunk(d3, 2)]),
            false,
        ),
        Ok(DeliveryExecutionPlan::DeliverInPlaceAndSplit {
            first: chunk(d1, 3),
            extra: vec![chunk(d2, 4), chunk(d3, 2)],
            closed_remainder_quantity: rust_decimal::Decimal::ZERO,
            excess_quantity: rust_decimal::Decimal::ZERO,
        })
    );
    assert_eq!(
        plan_service_delivery(
            nine,
            price,
            true,
            d1,
            Some(vec![chunk(d1, 4), chunk(d2, 2)]),
            false,
        ),
        Ok(DeliveryExecutionPlan::PartialKeepRemainder {
            remaining_quantity: rust_decimal::Decimal::from(3),
            chunks: vec![chunk(d1, 4), chunk(d2, 2)],
        })
    );
    assert_eq!(
        plan_service_delivery(
            nine,
            price,
            true,
            d1,
            Some(vec![chunk(d1, 4), chunk(d2, 2)]),
            true,
        ),
        Ok(DeliveryExecutionPlan::DeliverInPlaceAndSplit {
            first: chunk(d1, 4),
            extra: vec![chunk(d2, 2)],
            closed_remainder_quantity: rust_decimal::Decimal::from(3),
            excess_quantity: rust_decimal::Decimal::ZERO,
        })
    );
    assert_eq!(
        plan_service_delivery(
            nine,
            price,
            true,
            d1,
            Some(vec![chunk(d1, 5), chunk(d2, 4), chunk(d3, 3)]),
            false,
        ),
        Ok(DeliveryExecutionPlan::DeliverInPlaceAndSplit {
            first: chunk(d1, 5),
            extra: vec![chunk(d2, 4), chunk(d3, 3)],
            closed_remainder_quantity: rust_decimal::Decimal::ZERO,
            excess_quantity: rust_decimal::Decimal::from(3),
        })
    );
    assert!(matches!(
        plan_service_delivery(nine, price, false, d1, Some(vec![chunk(d1, 6)]), false),
        Err(DeliveryPlanError::SplitNotAllowed(_))
    ));
    assert!(matches!(
        plan_service_delivery(
            nine,
            price,
            false,
            d1,
            Some(vec![chunk(d1, 4), chunk(d2, 5)]),
            false,
        ),
        Err(DeliveryPlanError::SplitNotAllowed(_))
    ));
}

#[test]
fn estimate_outdated_skips_unquoted_keep_signature_lines_until_quoted() {
    assert!(estimate_outdated_includes_order_line(
        false, false, false, false, false
    ));
    assert!(!estimate_outdated_includes_order_line(
        false, true, false, false, false
    ));
    assert!(!estimate_outdated_includes_order_line(
        false, false, true, false, false
    ));
    assert!(estimate_outdated_includes_order_line(
        false, false, true, false, true
    ));
    assert!(!estimate_outdated_includes_order_line(
        true, false, false, false, true
    ));
    assert!(!estimate_outdated_includes_order_line(
        false, false, false, true, false
    ));
    assert!(estimate_outdated_includes_order_line(
        false, false, false, true, true
    ));
}

#[test]
fn counterparty_passthrough_net_follows_lines_and_credits() {
    let dec = |value: &str| value.parse::<rust_decimal::Decimal>().unwrap();
    let lines = serde_json::json!([
        { "line_net": "190.00", "vat_category": "standard", "is_cost_passthrough": false },
        { "line_net": "200.00", "vat_category": "pass_through", "is_cost_passthrough": true },
        { "line_net": "10.00", "is_cost_passthrough": true },
    ]);
    let none = serde_json::json!([]);
    assert_eq!(
        counterparty_passthrough_net(&lines, dec("400"), &none, dec("400")),
        dec("210")
    );
    let line_credits = serde_json::json!([
        { "amount_net": "50.00", "line_items": [
            { "invoice_line_index": 1, "line_net": "50.00", "is_cost_passthrough": true }
        ] },
        { "amount_net": "40.00", "line_items": [
            { "invoice_line_index": 0, "line_net": "40.00", "is_cost_passthrough": false }
        ] },
    ]);
    assert_eq!(
        counterparty_passthrough_net(&lines, dec("400"), &line_credits, dec("310")),
        dec("160")
    );
    let legacy = serde_json::json!([{ "amount_net": "100.00", "line_items": null }]);
    assert_eq!(
        counterparty_passthrough_net(&lines, dec("400"), &legacy, dec("300")),
        dec("157.5")
    );
    assert_eq!(
        counterparty_passthrough_net(&lines, dec("400"), &none, dec("120")),
        dec("120")
    );
    let own_only = serde_json::json!([{ "line_net": "190.00", "vat_category": "standard" }]);
    assert_eq!(
        counterparty_passthrough_net(&own_only, dec("190"), &none, dec("190")),
        dec("0")
    );
}
