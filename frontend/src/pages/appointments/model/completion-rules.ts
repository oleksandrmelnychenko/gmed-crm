import { appointmentLastDay } from "@/pages/appointments/model/appointment-span";
import { currentDateInput } from "@/pages/appointments/model/date-time";

export const APPOINTMENT_COMPLETION_BEFORE_DATE_CODE =
  "appointment_completion_before_date";

export const APPOINTMENT_COMPLETION_OPEN_CHECKLIST_CODE = "appointment_completion_open_checklist";

export const APPOINTMENT_REPORT_BEFORE_DATE_CODE = "appointment_report_before_date";

export const APPOINTMENT_REPORTED_FUTURE_DATE_CODE = "appointment_reported_future_date";

export const APPOINTMENT_REPORT_STATUS_NOT_OPEN_CODE = "appointment_report_status_not_open";

export const APPOINTMENT_CANCEL_BILLED_REPORT_CODE = "appointment_cancel_billed_report";

export const INTERPRETER_REPORT_SELF_REVIEW_CODE = "interpreter_report_self_review";

export const INTERPRETER_REPORT_CHANGED_CODE = "interpreter_report_changed";

export const INTERPRETER_REPORT_REJECTION_REASON_REQUIRED_CODE =
  "interpreter_report_rejection_reason_required";

export function isClosedAppointmentStatus(status: string | null | undefined): boolean {
  return status === "completed" || status === "cancelled";
}

export function visibleInterpreterResponse<T extends string>(
  status: string | null | undefined,
  response: T | null | undefined,
): T | null {
  if (!response) return null;
  if (status === "cancelled" && response === "pending") return null;
  return response;
}

export function isInterpreterReportStatusOpen(
  status: string | null | undefined,
): boolean {
  return status === "confirmed" || status === "in_progress" || status === "completed";
}

export function isAppointmentCompletionTooEarly(
  appointmentDate: string | null | undefined,
  today: string = currentDateInput(),
): boolean {
  const day = String(appointmentDate ?? "").slice(0, 10);
  return day.length === 10 && day > today;
}

export const isInterpreterReportTooEarly = isAppointmentCompletionTooEarly;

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
