use super::*;

fn time(hour: u32, minute: u32) -> chrono::NaiveTime {
    chrono::NaiveTime::from_hms_opt(hour, minute, 0).expect("valid test time")
}

#[test]
fn the_patient_reads_the_doctor_only_of_a_visit_that_took_place() {
    let day = |d: u32| chrono::NaiveDate::from_ymd_opt(2026, 11, d);
    let today = day(28).expect("valid test day");
    assert!(patient_visit_took_place("planned", day(27), today));
    assert!(patient_visit_took_place("completed", day(28), today));
    assert!(!patient_visit_took_place("planned", day(28), today));
    assert!(!patient_visit_took_place("confirmed", day(29), today));
    assert!(!patient_visit_took_place("planned", None, today));
}

#[test]
fn a_future_visit_title_does_not_name_the_doctor() {
    let doctor = Some("Johannes Keller");
    let clinic = Some("Charité");
    assert_eq!(
        patient_visit_title("Johannes Keller", doctor, clinic, false),
        "Charité"
    );
    assert_eq!(
        patient_visit_title("Kardiologie – Johannes Keller", doctor, clinic, false),
        "Kardiologie"
    );
    assert_eq!(
        patient_visit_title("johannes keller ", doctor, None, false),
        "Termin"
    );
    assert_eq!(
        patient_visit_title("Kardiologie", doctor, clinic, false),
        "Kardiologie"
    );
    assert_eq!(
        patient_visit_title("Johannes Keller", doctor, clinic, true),
        "Johannes Keller"
    );
}

#[test]
fn approval_keeps_the_reviewers_note() {
    assert_eq!(
        approve_report_note(br#"{"notes":"  Stunden geprueft  "}"#).unwrap(),
        Some("Stunden geprueft".to_string())
    );
    assert_eq!(approve_report_note(b"").unwrap(), None);
    assert_eq!(approve_report_note(b"  \n").unwrap(), None);
    assert_eq!(approve_report_note(b"{}").unwrap(), None);
    assert_eq!(approve_report_note(br#"{"notes":"   "}"#).unwrap(), None);
    assert_eq!(approve_report_note(br#"{"notes":null}"#).unwrap(), None);
    let rejected = approve_report_note(b"not json").unwrap_err();
    assert_eq!(rejected.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[test]
fn concierge_preparation_is_due_ahead_of_the_service() {
    let date = chrono::NaiveDate::from_ymd_opt(2026, 10, 14).unwrap();
    let long_before = chrono::DateTime::parse_from_rfc3339("2026-10-01T08:00:00Z")
        .unwrap()
        .with_timezone(&chrono::Utc);
    let (reminder_at, prep_due) = concierge_preparation_due(
        date,
        Some(time(19, 30)),
        ConciergeLeadTimes::default(),
        long_before,
    );
    assert_eq!(reminder_at.to_rfc3339(), "2026-10-13T17:30:00+00:00");
    assert_eq!(prep_due.to_rfc3339(), "2026-10-14T15:30:00+00:00");

    let (reminder_at, prep_due) = concierge_preparation_due(
        date,
        None,
        ConciergeLeadTimes {
            reminder_hours: 48,
            prep_hours: 0,
        },
        long_before,
    );
    assert_eq!(reminder_at.to_rfc3339(), "2026-10-12T07:00:00+00:00");
    assert_eq!(prep_due.to_rfc3339(), "2026-10-14T07:00:00+00:00");

    let short_notice = chrono::DateTime::parse_from_rfc3339("2026-10-14T16:45:00Z")
        .unwrap()
        .with_timezone(&chrono::Utc);
    let (reminder_at, prep_due) = concierge_preparation_due(
        date,
        Some(time(19, 30)),
        ConciergeLeadTimes::default(),
        short_notice,
    );
    assert_eq!(reminder_at, short_notice);
    assert_eq!(prep_due, short_notice);
    let after_start = short_notice + chrono::Duration::hours(3);
    let (reminder_at, _) = concierge_preparation_due(
        date,
        Some(time(19, 30)),
        ConciergeLeadTimes::default(),
        after_start,
    );
    assert_eq!(reminder_at.to_rfc3339(), "2026-10-14T17:30:00+00:00");
}

#[test]
fn only_roles_that_open_and_work_on_appointments_can_own_them() {
    for role in [
        Role::Ceo,
        Role::PatientManager,
        Role::TeamleadInterpreter,
        Role::Concierge,
    ] {
        assert!(is_appointment_owner_role(role), "{role:?}");
    }
    for role in [
        Role::ItAdmin,
        Role::Billing,
        Role::Interpreter,
        Role::CeoAssistant,
        Role::Sales,
        Role::Patient,
    ] {
        assert!(!is_appointment_owner_role(role), "{role:?}");
    }
}

#[test]
fn reminders_go_only_to_users_who_can_work_on_the_appointment() {
    let interpreter = Uuid::new_v4();
    let owner = Uuid::new_v4();
    let other = Uuid::new_v4();
    let visit = |status: &str, response: Option<&str>| ReminderAppointment {
        status: status.to_string(),
        interpreter_id: Some(interpreter),
        interpreter_response: response.map(str::to_string),
        owner_user_id: Some(owner),
    };
    let booked = visit("confirmed", Some("accepted"));

    assert_eq!(
        reminder_recipient_refusal("interpreter", interpreter, &booked, false),
        None
    );
    assert_eq!(
        reminder_recipient_refusal(
            "interpreter",
            interpreter,
            &visit("planned", Some("pending")),
            false
        ),
        None
    );
    for (who, appointment) in [
        (other, visit("confirmed", Some("accepted"))),
        (interpreter, visit("confirmed", Some("declined"))),
        (interpreter, visit("cancelled", Some("accepted"))),
    ] {
        assert_eq!(
            reminder_recipient_refusal("interpreter", who, &appointment, true),
            Some(REMINDER_INTERPRETER_NOT_BOOKED)
        );
    }

    for role in ["patient_manager", "concierge", "teamlead_interpreter"] {
        assert_eq!(
            reminder_recipient_refusal(role, other, &booked, false),
            Some(REMINDER_NO_APPOINTMENT_ACCESS),
            "{role}"
        );
        assert_eq!(
            reminder_recipient_refusal(role, other, &booked, true),
            None,
            "{role}"
        );
        assert_eq!(
            reminder_recipient_refusal(role, owner, &booked, false),
            None,
            "{role}"
        );
    }
    assert_eq!(
        reminder_recipient_refusal("teamlead_interpreter", interpreter, &booked, false),
        None
    );
    assert_eq!(
        reminder_recipient_refusal("ceo", other, &booked, false),
        None
    );

    for role in ["billing", "it_admin", "sales", "patient", "unknown"] {
        assert_eq!(
            reminder_recipient_refusal(role, other, &booked, true),
            Some(REMINDER_ROLE_REFUSED),
            "{role}"
        );
    }
    assert_eq!(
        reminder_recipient_refusal("ceo_assistant", other, &booked, true),
        Some(REMINDER_ROLE_REFUSED)
    );
}

#[test]
fn appointment_times_must_be_paired_and_increasing() {
    assert!(validate_appointment_time_range(None, None, None).is_ok());
    assert!(validate_appointment_time_range(Some(time(9, 0)), Some(time(10, 0)), None).is_ok());
    assert!(validate_appointment_time_range(Some(time(9, 0)), None, None).is_err());
    assert!(validate_appointment_time_range(Some(time(10, 0)), Some(time(10, 0)), None).is_err());
    assert!(validate_appointment_time_range(Some(time(11, 0)), Some(time(10, 0)), None).is_err());
}

#[test]
fn a_visit_that_ends_on_a_later_day_may_end_at_any_time() {
    let day = |d| chrono::NaiveDate::from_ymd_opt(2026, 12, d).expect("valid date");
    assert!(
        validate_appointment_time_range(Some(time(20, 0)), Some(time(10, 0)), Some(day(2))).is_ok()
    );
    assert!(validate_appointment_time_range(None, None, Some(day(3))).is_ok());
    assert!(validate_appointment_time_range(Some(time(20, 0)), None, Some(day(2))).is_err());

    assert_eq!(
        parse_optional_end_date(Some("2026-12-01"), day(1)),
        Ok(None)
    );
    assert_eq!(parse_optional_end_date(Some(" "), day(1)), Ok(None));
    assert_eq!(parse_optional_end_date(None, day(1)), Ok(None));
    assert_eq!(
        parse_optional_end_date(Some("2026-12-02"), day(1)),
        Ok(Some(day(2)))
    );
    assert!(parse_optional_end_date(Some("2026-11-30"), day(1)).is_err());
    assert!(parse_optional_end_date(Some("02.12.2026"), day(1)).is_err());
    assert!(parse_optional_end_date(Some("2027-02-01"), day(1)).is_err());
    assert_eq!(
        appointment_span_days(day(1), Some(day(3))).collect::<Vec<_>>(),
        vec![day(1), day(2), day(3)]
    );
    assert_eq!(
        appointment_span_days(day(1), None).collect::<Vec<_>>(),
        vec![day(1)]
    );
}

#[test]
fn spans_overlap_across_midnight() {
    let day = |d| chrono::NaiveDate::from_ymd_opt(2026, 12, d).expect("valid date");
    let overnight =
        AppointmentSpan::new(day(1), Some(day(2)), Some(time(20, 0)), Some(time(10, 0)));
    let timed = |d, from: (u32, u32), to: (u32, u32)| {
        AppointmentSpan::new(
            day(d),
            None,
            Some(time(from.0, from.1)),
            Some(time(to.0, to.1)),
        )
    };
    assert!(overnight.overlaps(&timed(1, (21, 0), (22, 0))));
    assert!(overnight.overlaps(&timed(2, (8, 0), (9, 0))));
    assert!(timed(2, (9, 30), (11, 0)).overlaps(&overnight));
    assert!(!overnight.overlaps(&timed(1, (18, 0), (20, 0))));
    assert!(!overnight.overlaps(&timed(2, (10, 0), (11, 0))));
    assert!(!overnight.overlaps(&timed(3, (8, 0), (9, 0))));
    assert!(overnight.overlaps(&AppointmentSpan::new(day(2), None, None, None)));
    let stay = AppointmentSpan::new(day(1), Some(day(3)), None, None);
    assert!(stay.overlaps(&timed(3, (23, 0), (23, 30))));
    assert!(!stay.overlaps(&timed(4, (0, 0), (1, 0))));
}

#[test]
fn appointment_query_date_range_must_be_increasing() {
    let earlier = chrono::NaiveDate::from_ymd_opt(2026, 7, 17);
    let later = chrono::NaiveDate::from_ymd_opt(2026, 7, 18);

    assert_eq!(
        validate_query_date_range(later, earlier),
        Err("date_to must be on or after date_from")
    );
    assert!(validate_query_date_range(earlier, later).is_ok());
}

#[test]
fn all_day_appointments_overlap_every_timed_slot_on_the_same_date() {
    let date = chrono::NaiveDate::from_ymd_opt(2026, 7, 17).expect("valid date");
    let all_day = AppointmentSpan::new(date, None, None, None);
    let morning = AppointmentSpan::new(date, None, Some(time(9, 0)), Some(time(10, 0)));
    let next = AppointmentSpan::new(date, None, Some(time(10, 0)), Some(time(11, 0)));
    assert!(all_day.overlaps(&morning));
    assert!(morning.overlaps(&all_day));
    assert!(!morning.overlaps(&next));
}

#[test]
fn appointment_statuses_only_move_forward_or_to_cancelled() {
    assert!(is_allowed_appointment_status_transition(
        "planned", "planned"
    ));
    assert!(is_allowed_appointment_status_transition(
        "planned",
        "completed"
    ));
    assert!(is_allowed_appointment_status_transition(
        "confirmed",
        "cancelled"
    ));
    assert!(!is_allowed_appointment_status_transition(
        "in_progress",
        "confirmed"
    ));
    assert!(!is_allowed_appointment_status_transition(
        "completed",
        "planned"
    ));
    assert!(!is_allowed_appointment_status_transition(
        "cancelled",
        "confirmed"
    ));
}

#[test]
fn completion_opens_on_the_appointment_date() {
    let today = chrono::NaiveDate::from_ymd_opt(2026, 9, 25).expect("valid date");

    assert!(completion_precedes_appointment_date(
        chrono::NaiveDate::from_ymd_opt(2026, 10, 5).expect("valid date"),
        today,
    ));
    assert!(completion_precedes_appointment_date(
        chrono::NaiveDate::from_ymd_opt(2026, 9, 26).expect("valid date"),
        today,
    ));
    assert!(!completion_precedes_appointment_date(today, today));
    assert!(!completion_precedes_appointment_date(
        chrono::NaiveDate::from_ymd_opt(2026, 9, 24).expect("valid date"),
        today,
    ));
}

#[test]
fn automatic_due_dates_use_berlin_daylight_saving_time() {
    let summer = appointment_due_at(
        chrono::NaiveDate::from_ymd_opt(2026, 7, 17).expect("valid date"),
        Some(time(9, 0)),
        9,
    );
    let winter = appointment_due_at(
        chrono::NaiveDate::from_ymd_opt(2026, 1, 17).expect("valid date"),
        Some(time(9, 0)),
        9,
    );

    assert_eq!(summer.to_rfc3339(), "2026-07-17T07:00:00+00:00");
    assert_eq!(winter.to_rfc3339(), "2026-01-17T08:00:00+00:00");
}

#[test]
fn concierge_receipts_are_due_after_the_service_ends() {
    let date = chrono::NaiveDate::from_ymd_opt(2026, 9, 26).expect("valid date");
    assert_eq!(
        concierge_receipts_due_at(date, Some(time(21, 30))).to_rfc3339(),
        "2026-09-26T19:30:00+00:00"
    );
    assert_eq!(
        concierge_receipts_due_at(date, Some(time(11, 0))).to_rfc3339(),
        "2026-09-26T16:00:00+00:00"
    );
    assert_eq!(
        concierge_receipts_due_at(date, None).to_rfc3339(),
        "2026-09-26T16:00:00+00:00"
    );
}

#[test]
fn patient_visit_notices_name_the_visit_and_its_slot_in_both_languages() {
    let date = chrono::NaiveDate::from_ymd_opt(2026, 12, 17).expect("valid date");
    assert_eq!(
        patient_notice_slot(date, Some(time(14, 0))),
        "17.12.2026 14:00"
    );
    assert_eq!(patient_notice_slot(date, None), "17.12.2026");

    let (title, body) = patient_appointment_notice_texts(
        PatientAppointmentNotice::Rescheduled,
        "MRT Knie",
        "17.12.2026 14:00",
        Some("15.12.2026 09:00"),
        1,
    );
    assert_eq!(title.ru, "Приём перенесён");
    assert_eq!(title.de, "Termin verschoben");
    assert_eq!(title.uk, "Візит перенесено");
    assert_eq!(title.en, "Visit rescheduled");
    assert_eq!(body.ru, "MRT Knie: 15.12.2026 09:00 → 17.12.2026 14:00");
    assert_eq!(body.de, body.ru);
    assert_eq!(body.en, body.ru);

    let (_, body) = patient_appointment_notice_texts(
        PatientAppointmentNotice::Cancelled,
        "Physiotherapie",
        "17.12.2026 14:00",
        None,
        3,
    );
    assert_eq!(
        body.ru,
        "Physiotherapie · 17.12.2026 14:00 (и ещё приёмов серии: 2)"
    );
    assert_eq!(
        body.de,
        "Physiotherapie · 17.12.2026 14:00 (und weitere Termine der Serie: 2)"
    );
    assert_eq!(
        body.en,
        "Physiotherapie · 17.12.2026 14:00 (and further visits of the series: 2)"
    );
    assert_eq!(
        PatientAppointmentNotice::Added.kind(),
        "patient_appointment_added"
    );
    assert_eq!(
        PatientAppointmentNotice::Confirmed.kind(),
        "patient_appointment_confirmed"
    );
}

#[test]
fn normalize_additional_doctors_dedupes_strips_primary_and_guards_type() {
    let primary = Uuid::new_v4();
    let co_a = Uuid::new_v4();
    let co_b = Uuid::new_v4();
    let clinic_a = Uuid::new_v4();
    let clinic_b = Uuid::new_v4();

    assert_eq!(
        normalize_additional_doctors("medical", Some(primary), None),
        Ok(None)
    );
    assert_eq!(
        normalize_additional_doctors("non_medical", None, Some(&[])),
        Ok(Some(Vec::new()))
    );
    assert_eq!(
        normalize_additional_doctors(
            "non_medical",
            None,
            Some(&[AdditionalAppointmentDoctorInput {
                provider_id: clinic_a,
                doctor_id: co_a,
            }]),
        ),
        Err("Additional doctors are only allowed for medical appointments")
    );

    let normalized = normalize_additional_doctors(
        "medical",
        Some(primary),
        Some(&[
            AdditionalAppointmentDoctorInput {
                provider_id: clinic_a,
                doctor_id: primary,
            },
            AdditionalAppointmentDoctorInput {
                provider_id: clinic_a,
                doctor_id: co_a,
            },
            AdditionalAppointmentDoctorInput {
                provider_id: clinic_b,
                doctor_id: co_a,
            },
            AdditionalAppointmentDoctorInput {
                provider_id: clinic_b,
                doctor_id: co_b,
            },
        ]),
    )
    .expect("valid additional doctors")
    .expect("Some list");

    assert_eq!(
        normalized,
        vec![
            AdditionalAppointmentDoctorInput {
                provider_id: clinic_a,
                doctor_id: co_a,
            },
            AdditionalAppointmentDoctorInput {
                provider_id: clinic_b,
                doctor_id: co_b,
            },
        ]
    );
    assert_eq!(
        collect_appointment_doctor_ids(Some(primary), &normalized),
        vec![primary, co_a, co_b]
    );
}
