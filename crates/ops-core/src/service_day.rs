/// SQL for the day of the visit an order service comes from: its medical
/// appointment, the appointment of its interpreter report or of its service
/// group. NULL when the service has no visit or the visit was cancelled.
/// `line` is the alias of `order_leistungen` in the surrounding query.
pub fn appointment_day_sql(line: &str) -> String {
    format!(
        r#"COALESCE(
    (SELECT appointment.date FROM appointments appointment
      WHERE appointment.id = {line}.source_medical_appointment_id
        AND appointment.status <> 'cancelled'),
    (SELECT appointment.date
       FROM interpreter_reports report
       JOIN appointments appointment ON appointment.id = report.appointment_id
      WHERE report.id = {line}.source_interpreter_report_id
        AND appointment.status <> 'cancelled'),
    (SELECT appointment.date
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
