use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, TimeZone, Utc};

pub const APP_TIME_ZONE: chrono_tz::Tz = chrono_tz::Europe::Berlin;

pub fn today() -> NaiveDate {
    date_of(Utc::now())
}

pub fn local(instant: DateTime<Utc>) -> DateTime<chrono_tz::Tz> {
    instant.with_timezone(&APP_TIME_ZONE)
}

pub fn date_of(instant: DateTime<Utc>) -> NaiveDate {
    instant.with_timezone(&APP_TIME_ZONE).date_naive()
}

pub fn from_local(local: NaiveDateTime) -> DateTime<Utc> {
    for minutes in 0..=180 {
        let candidate = local + Duration::minutes(minutes);
        if let Some(value) = APP_TIME_ZONE.from_local_datetime(&candidate).earliest() {
            return value.with_timezone(&Utc);
        }
    }
    unreachable!("Europe/Berlin must have a valid local instant within three hours")
}

pub fn add_local_days(instant: DateTime<Utc>, days: u64) -> DateTime<Utc> {
    let wall = local(instant).naive_local();
    from_local(
        wall.checked_add_days(chrono::Days::new(days))
            .unwrap_or(wall),
    )
}

pub fn add_local_months(instant: DateTime<Utc>, months: u32) -> DateTime<Utc> {
    let wall = local(instant).naive_local();
    from_local(
        wall.checked_add_months(chrono::Months::new(months))
            .unwrap_or(wall),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follow_up_dates_keep_the_german_day_and_time() {
        let anchor = Utc.with_ymd_and_hms(2026, 11, 11, 19, 49, 0).unwrap();
        assert_eq!(
            add_local_months(anchor, 6),
            Utc.with_ymd_and_hms(2027, 5, 11, 18, 49, 0).unwrap()
        );
        assert_eq!(
            add_local_months(anchor, 1),
            Utc.with_ymd_and_hms(2026, 12, 11, 19, 49, 0).unwrap()
        );
        assert_eq!(
            add_local_days(anchor, 7),
            Utc.with_ymd_and_hms(2026, 11, 18, 19, 49, 0).unwrap()
        );
        let end_of_month = Utc.with_ymd_and_hms(2026, 8, 31, 8, 0, 0).unwrap();
        assert_eq!(
            date_of(add_local_months(end_of_month, 6)),
            NaiveDate::from_ymd_opt(2027, 2, 28).unwrap()
        );
    }

    #[test]
    fn instants_after_german_midnight_belong_to_the_next_day() {
        let summer = Utc.with_ymd_and_hms(2026, 9, 27, 22, 30, 0).unwrap();
        assert_eq!(
            date_of(summer),
            NaiveDate::from_ymd_opt(2026, 9, 28).unwrap()
        );
        let winter = Utc.with_ymd_and_hms(2026, 12, 31, 23, 30, 0).unwrap();
        assert_eq!(
            date_of(winter),
            NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()
        );
        let before = Utc.with_ymd_and_hms(2026, 12, 31, 22, 59, 0).unwrap();
        assert_eq!(
            date_of(before),
            NaiveDate::from_ymd_opt(2026, 12, 31).unwrap()
        );
    }

    fn wall(value: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M").unwrap()
    }

    #[test]
    fn german_wall_clock_times_resolve_across_daylight_saving_changes() {
        assert_eq!(
            from_local(wall("2026-09-27T10:00")),
            Utc.with_ymd_and_hms(2026, 9, 27, 8, 0, 0).unwrap()
        );
        assert_eq!(
            from_local(wall("2026-12-01T10:00")),
            Utc.with_ymd_and_hms(2026, 12, 1, 9, 0, 0).unwrap()
        );
        assert_eq!(
            from_local(wall("2026-03-29T02:30")),
            Utc.with_ymd_and_hms(2026, 3, 29, 1, 0, 0).unwrap()
        );
        assert_eq!(
            from_local(wall("2026-10-25T02:30")),
            Utc.with_ymd_and_hms(2026, 10, 25, 0, 30, 0).unwrap()
        );
    }
}
