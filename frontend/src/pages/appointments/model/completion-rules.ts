import { appointmentLastDay } from "@/pages/appointments/model/appointment-span";
import { currentDateInput } from "@/pages/appointments/model/date-time";

/** Error code the server returns when completion is requested too early. */
export const APPOINTMENT_COMPLETION_BEFORE_DATE_CODE =
  "appointment_completion_before_date";

/** Error code the server returns when a visit with open checklist items is completed; it lists them. */
export const APPOINTMENT_COMPLETION_OPEN_CHECKLIST_CODE = "appointment_completion_open_checklist";

/** Error code the server returns when a report is submitted or approved too early. */
export const APPOINTMENT_REPORT_BEFORE_DATE_CODE = "appointment_report_before_date";

/** Error code the server returns when a reported appointment is moved to a future date. */
export const APPOINTMENT_REPORTED_FUTURE_DATE_CODE = "appointment_reported_future_date";

/** Error code the server returns when a report is sent for an unconfirmed appointment. */
export const APPOINTMENT_REPORT_STATUS_NOT_OPEN_CODE = "appointment_report_status_not_open";

/**
 * Error code the server returns when a visit with an approved, billed
 * interpreter report is cancelled before that billing is reversed.
 */
export const APPOINTMENT_CANCEL_BILLED_REPORT_CODE = "appointment_cancel_billed_report";

/** Error code the server returns when a team lead reviews its own report. */
export const INTERPRETER_REPORT_SELF_REVIEW_CODE = "interpreter_report_self_review";

/**
 * Error code the server returns when the interpreter changed the pending
 * report after the reviewer opened it: the approval names other hours.
 */
export const INTERPRETER_REPORT_CHANGED_CODE = "interpreter_report_changed";

/** Error code the server returns when a report is returned without a reason. */
export const INTERPRETER_REPORT_REJECTION_REASON_REQUIRED_CODE =
  "interpreter_report_rejection_reason_required";

/**
 * Completed and cancelled appointments are closed: the server refuses to
 * reschedule them, to assign an interpreter or to change their checklist.
 */
export function isClosedAppointmentStatus(status: string | null | undefined): boolean {
  return status === "completed" || status === "cancelled";
}

/**
 * The interpreter answer worth showing for a visit. A cancelled visit waits
 * for no answer any more, so its «pending» is hidden (concierge QA
 * 2026-11-12, E F6); an answer given before the cancellation stays.
 */
export function visibleInterpreterResponse<T extends string>(
  status: string | null | undefined,
  response: T | null | undefined,
): T | null {
  if (!response) return null;
  if (status === "cancelled" && response === "pending") return null;
  return response;
}

/**
 * Interpreter reports (submit and approve) open once the coordinator has
 * confirmed the appointment; planned or cancelled appointments take none.
 */
export function isInterpreterReportStatusOpen(
  status: string | null | undefined,
): boolean {
  return status === "confirmed" || status === "in_progress" || status === "completed";
}

/**
 * Completion counts as delivery (billing lines, order execution), so it only
 * opens on the appointment's own day in Europe/Berlin. Same day is allowed.
 */
export function isAppointmentCompletionTooEarly(
  appointmentDate: string | null | undefined,
  today: string = currentDateInput(),
): boolean {
  const day = String(appointmentDate ?? "").slice(0, 10);
  return day.length === 10 && day > today;
}

/**
 * Interpreter reports follow the same rule: approval bills the reported hours,
 * so neither submitting nor approving a report opens before the appointment day.
 */
export const isInterpreterReportTooEarly = isAppointmentCompletionTooEarly;

/** Open targets of a completion scope whose final day is still after today. */
export function futureCompletionTargets<
  T extends { date: string; end_date?: string | null; status: string },
>(targets: readonly T[], today: string = currentDateInput()): T[] {
  return targets.filter(
    (item) =>
      item.status !== "completed" &&
      item.status !== "cancelled" &&
      isAppointmentCompletionTooEarly(appointmentLastDay(item), today),
  );
}
