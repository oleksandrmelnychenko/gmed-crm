use super::*;

fn day(value: &str) -> NaiveDate {
    NaiveDate::parse_from_str(value, "%Y-%m-%d").unwrap()
}

#[test]
fn a_task_is_opened_by_a_transition_and_never_by_a_plain_save() {
    let due = Some(day("2027-02-12"));
    assert_eq!(
        recommendation_task_plan(None, ("active", due)),
        RecommendationTaskPlan::Open
    );
    assert_eq!(
        recommendation_task_plan(None, ("active", None)),
        RecommendationTaskPlan::Keep
    );
    assert_eq!(
        recommendation_task_plan(None, ("completed", due)),
        RecommendationTaskPlan::Keep
    );
    assert_eq!(
        recommendation_task_plan(Some(("active", None)), ("active", due)),
        RecommendationTaskPlan::Open
    );
    assert_eq!(
        recommendation_task_plan(Some(("active", due)), ("active", Some(day("2027-03-01")))),
        RecommendationTaskPlan::Open
    );
    assert_eq!(
        recommendation_task_plan(Some(("active", due)), ("active", due)),
        RecommendationTaskPlan::Refresh
    );
    assert_eq!(
        recommendation_task_plan(Some(("completed", due)), ("active", due)),
        RecommendationTaskPlan::Open
    );
}

#[test]
fn the_task_is_closed_with_the_due_date_or_the_recommendation() {
    let due = Some(day("2027-02-12"));
    assert_eq!(
        recommendation_task_plan(Some(("active", due)), ("completed", due)),
        RecommendationTaskPlan::Close("completed")
    );
    for status in ["declined", "cancelled", "superseded"] {
        assert_eq!(
            recommendation_task_plan(Some(("active", due)), (status, due)),
            RecommendationTaskPlan::Close("cancelled")
        );
    }
    assert_eq!(
        recommendation_task_plan(Some(("active", due)), ("active", None)),
        RecommendationTaskPlan::Close("cancelled")
    );
    assert_eq!(
        recommendation_task_plan(Some(("declined", due)), ("cancelled", due)),
        RecommendationTaskPlan::Keep
    );
}

#[test]
fn the_due_reminders_fire_ahead_of_the_day_and_on_it() {
    let due = day("2027-02-12");
    assert_eq!(
        due_reminder_for(day("2027-02-08"), due, None, false, false),
        None
    );
    assert_eq!(
        due_reminder_for(day("2027-02-09"), due, None, false, false),
        Some(DueReminder::Soon)
    );
    assert_eq!(
        due_reminder_for(day("2027-02-09"), due, Some(0), false, false),
        Some(DueReminder::Soon)
    );
    assert_eq!(
        due_reminder_for(day("2027-02-02"), due, Some(10), false, false),
        Some(DueReminder::Soon)
    );
    assert_eq!(
        due_reminder_for(day("2027-02-10"), due, Some(1), false, false),
        None
    );
    assert_eq!(
        due_reminder_for(day("2027-02-10"), due, None, true, false),
        None
    );
    assert_eq!(
        due_reminder_for(due, due, None, false, false),
        Some(DueReminder::Today)
    );
    assert_eq!(
        due_reminder_for(due, due, None, true, false),
        Some(DueReminder::Today)
    );
    assert_eq!(due_reminder_for(due, due, None, true, true), None);
    assert_eq!(
        due_reminder_for(day("2027-02-14"), due, None, false, false),
        Some(DueReminder::Today)
    );
    assert_eq!(
        due_reminder_for(day("2027-02-15"), due, None, false, false),
        None
    );
    assert_eq!(DueReminder::Soon.kind(), "recommendation_due_soon");
    assert_eq!(DueReminder::Today.kind(), "recommendation_due_today");
}

#[test]
fn an_update_tells_an_absent_due_date_from_a_removed_one() {
    let absent: UpdateRecommendationRequest = serde_json::from_str("{}").unwrap();
    assert_eq!(absent.due_at, None);
    let removed: UpdateRecommendationRequest = serde_json::from_str(r#"{"due_at": null}"#).unwrap();
    assert_eq!(removed.due_at, Some(None));
    let moved: UpdateRecommendationRequest =
        serde_json::from_str(r#"{"due_at": "2027-02-12"}"#).unwrap();
    assert_eq!(moved.due_at, Some(Some("2027-02-12".to_string())));
}
