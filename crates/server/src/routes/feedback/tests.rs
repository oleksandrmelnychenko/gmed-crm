use super::{
    appointment_took_place, counted_interpreter_score, is_promoter_average,
    stored_interpreter_score,
};
use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use uuid::Uuid;

#[test]
fn an_interpreter_score_counts_only_with_a_named_interpreter() {
    let interpreter = Uuid::new_v4();
    assert_eq!(
        counted_interpreter_score(Some(interpreter), Some(4)),
        Some((interpreter, 4))
    );
    assert_eq!(counted_interpreter_score(None, Some(1)), None);
    assert_eq!(counted_interpreter_score(Some(interpreter), None), None);
}

#[test]
fn the_general_patient_survey_stores_no_interpreter_score() {
    let interpreter = Uuid::new_v4();
    assert_eq!(stored_interpreter_score(true, None, Some(3)), None);
    assert_eq!(
        stored_interpreter_score(true, Some(interpreter), Some(3)),
        Some(3)
    );
    assert_eq!(stored_interpreter_score(false, None, Some(3)), Some(3));
}

#[test]
fn only_an_average_of_nine_or_ten_is_a_promoter() {
    assert!(is_promoter_average(9, 1));
    assert!(is_promoter_average(19, 2));
    assert!(!is_promoter_average(12, 2));
    assert!(!is_promoter_average(17, 2));
    assert!(!is_promoter_average(0, 0));
}

fn at(value: &str) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M").unwrap()
}

fn day(value: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d").ok()
}

fn time(value: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(value, "%H:%M").ok()
}

#[test]
fn only_a_visit_that_took_place_is_rated() {
    let now = at("2026-11-10T16:15");
    assert!(appointment_took_place(
        "confirmed",
        day("2026-11-10"),
        time("09:00"),
        time("10:00"),
        now
    ));
    assert!(appointment_took_place(
        "planned",
        day("2026-11-10"),
        time("15:00"),
        time("16:15"),
        now
    ));
    assert!(appointment_took_place(
        "planned",
        day("2026-11-09"),
        None,
        None,
        now
    ));
    assert!(appointment_took_place(
        "completed",
        day("2026-11-10"),
        None,
        None,
        now
    ));
    assert!(!appointment_took_place(
        "in_progress",
        day("2026-11-10"),
        time("16:00"),
        time("17:00"),
        now
    ));
    assert!(!appointment_took_place(
        "confirmed",
        day("2026-11-10"),
        time("18:00"),
        None,
        now
    ));
    assert!(!appointment_took_place(
        "planned",
        day("2026-11-10"),
        None,
        None,
        now
    ));
    assert!(!appointment_took_place(
        "confirmed",
        day("2026-12-08"),
        time("09:00"),
        time("10:00"),
        now
    ));
    assert!(!appointment_took_place(
        "cancelled",
        day("2026-11-01"),
        time("09:00"),
        time("10:00"),
        now
    ));
    assert!(!appointment_took_place("planned", None, None, None, now));
}
