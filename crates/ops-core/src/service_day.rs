/// SQL for the day of the visit an order service comes from: its medical
/// appointment, the appointment of its interpreter report or of its service
/// group. NULL when the service has no visit or the visit was cancelled.
/// `line` is the alias of `order_leistungen` in the surrounding query.
pub fn appointment_day_sql(line: &str) -> String {
    from_appointment_sql(line, "appointment.date")
}

fn from_appointment_sql(line: &str, value: &str) -> String {
    format!(
        r#"COALESCE(
    (SELECT {value} FROM appointments appointment
      WHERE appointment.id = {line}.source_medical_appointment_id
        AND appointment.status <> 'cancelled'),
    (SELECT {value}
       FROM interpreter_reports report
       JOIN appointments appointment ON appointment.id = report.appointment_id
      WHERE report.id = {line}.source_interpreter_report_id
        AND appointment.status <> 'cancelled'),
    (SELECT {value}
       FROM order_service_groups service_group
       JOIN appointments appointment ON appointment.id = service_group.appointment_id
      WHERE service_group.id = {line}.source_service_group_id
        AND appointment.status <> 'cancelled')
)"#
    )
}

/// The day an order service was rendered: its visit, else the day staff
/// stated, else the day it was marked delivered (Europe/Berlin).
pub fn rendered_day_sql(line: &str) -> String {
    format!(
        "COALESCE({}, {line}.service_date, ({line}.delivered_at AT TIME ZONE 'Europe/Berlin')::date)",
        appointment_day_sql(line)
    )
}

/// Only an explicit period has an end. A linked visit replaces the whole
/// period, even when its day happens to match the stated start.
pub fn rendered_until_sql(line: &str) -> String {
    format!(
        "CASE WHEN {line}.service_date_to > {line}.service_date \
         THEN CASE WHEN {} IS NULL THEN {line}.service_date_to END END",
        appointment_day_sql(line)
    )
}

/// The moment an order service belongs to in a chronology: the start of its
/// visit, else the stated day, else when it was marked delivered. A service
/// not delivered yet keeps the moment it was recorded.
pub fn rendered_at_sql(line: &str) -> String {
    let visit_start = from_appointment_sql(
        line,
        "(appointment.date::timestamp + COALESCE(appointment.time_start, TIME '00:00')) AT TIME ZONE 'Europe/Berlin'",
    );
    format!(
        "CASE WHEN {line}.delivered_at IS NULL THEN COALESCE({line}.approved_at, {line}.created_at) \
         ELSE COALESCE({visit_start}, {line}.service_date::timestamp AT TIME ZONE 'Europe/Berlin', {line}.delivered_at) END"
    )
}
