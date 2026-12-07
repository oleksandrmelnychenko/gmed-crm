import { ApiRequestError } from "@/lib/api";
import { localizeTaskTitle } from "@/lib/task-labels";
import {
  APPOINTMENT_CANCEL_BILLED_REPORT_CODE,
  APPOINTMENT_COMPLETION_BEFORE_DATE_CODE,
  APPOINTMENT_COMPLETION_OPEN_CHECKLIST_CODE,
  APPOINTMENT_REPORT_BEFORE_DATE_CODE,
  APPOINTMENT_REPORT_STATUS_NOT_OPEN_CODE,
  APPOINTMENT_REPORTED_FUTURE_DATE_CODE,
  INTERPRETER_REPORT_CHANGED_CODE,
  INTERPRETER_REPORT_REJECTION_REASON_REQUIRED_CODE,
  INTERPRETER_REPORT_SELF_REVIEW_CODE,
} from "@/pages/appointments/model/completion-rules";
import { appointmentText } from "@/pages/appointments/model/labels";
import { getLang, useLanguageBound } from "@/lib/i18n";

const LOCALIZED_TRANSPORT_CODES = new Set(["aborted", "network", "timeout"]);

/** A visit with an end date was given a recurrence, or belongs to a series. */
export const APPOINTMENT_MULTI_DAY_RECURRENCE_CODE = "appointment_multi_day_recurrence";

/** Server rejections whose reason the staff can act on get a localized text. */
const LOCALIZED_BODY_CODE_KEYS = new Map<string, string>([
  [APPOINTMENT_MULTI_DAY_RECURRENCE_CODE, "appointments_multi_day_recurrence_error"],
  [
    APPOINTMENT_COMPLETION_BEFORE_DATE_CODE,
    "appointments_status_completion_not_before_date",
  ],
  [APPOINTMENT_REPORT_BEFORE_DATE_CODE, "appointments_report_not_before_date"],
  [
    APPOINTMENT_REPORT_STATUS_NOT_OPEN_CODE,
    "appointments_report_requires_confirmed_appointment",
  ],
  [
    APPOINTMENT_REPORTED_FUTURE_DATE_CODE,
    "appointments_reported_not_to_future_date",
  ],
  [INTERPRETER_REPORT_SELF_REVIEW_CODE, "appointments_report_self_review"],
  [INTERPRETER_REPORT_CHANGED_CODE, "appointments_report_changed_before_approval"],
  [
    INTERPRETER_REPORT_REJECTION_REASON_REQUIRED_CODE,
    "appointments_report_rejection_reason_required",
  ],
]);

/**
 * Refusals the server sends as `{ error: <code> }` (coded_err): the code reaches
 * the client as `ApiRequestError.code`.
 */
export const CONCIERGE_APPOINTMENT_TYPE_FORBIDDEN_CODE =
  "concierge_appointment_type_forbidden";
const LOCALIZED_ERROR_CODE_KEYS = new Map<string, string>([
  [
    CONCIERGE_APPOINTMENT_TYPE_FORBIDDEN_CODE,
    "appointments_concierge_type_forbidden",
  ],
]);

function bodyText(body: Record<string, unknown>, key: string): string {
  const value = body[key];
  return typeof value === "string" || typeof value === "number" ? String(value) : "";
}

/**
 * Cancelling a visit whose approved interpreter report is billed: the answer
 * names the report and the order line whose billing has to be reversed.
 */
export function billedReportCancelMessage(body: Record<string, unknown>) {
  const hours = Number(bodyText(body, "hours"));
  return appointmentText(
    body.order_leistung_id
      ? "appointments_cancel_billed_report_line"
      : "appointments_cancel_billed_report_pending",
    {
      interpreter: bodyText(body, "interpreter_name") || "—",
      hours: Number.isFinite(hours) ? String(hours).replace(".", ",") : bodyText(body, "hours"),
      line: bodyText(body, "order_leistung_description") || bodyText(body, "order_leistung_id"),
      order: bodyText(body, "order_number") || "—",
    },
  );
}

/**
 * Completing a visit whose checklist is not done: the answer names the open
 * items in the UI language, instead of "could not change the status"
 * (QA 2026-11-11 L2).
 */
export function openChecklistCompletionMessage(body: Record<string, unknown>) {
  const raw = Array.isArray(body.open_checklist_items) ? body.open_checklist_items : [];
  const names = raw
    .map((item) =>
      item && typeof item === "object" ? bodyText(item as Record<string, unknown>, "item_text").trim() : "",
    )
    .filter(Boolean)
    .map((text) => localizeTaskTitle(text, getLang()));
  const unique = [...new Set(names)];
  const shown = unique.slice(0, 5).map((name) => `«${name}»`);
  if (unique.length > shown.length) shown.push(`+${unique.length - shown.length}`);
  return appointmentText("appointments_status_completion_open_checklist", {
    items: shown.join(", ") || "—",
  });
}

export function appointmentActionErrorMessage(
  error: unknown,
  localizedFallback: string,
) {
  if (error instanceof ApiRequestError) {
    if (
      error.code &&
      LOCALIZED_TRANSPORT_CODES.has(error.code) &&
      error.message.trim()
    ) {
      return error.message;
    }
    if (
      error.message.includes(
        "The booking cannot be declined after a report was submitted",
      )
    ) {
      return getLang() === "de"
        ? "Der Einsatz kann nicht mehr abgelehnt werden, nachdem bereits ein Bericht eingereicht wurde."
        : "Нельзя отклонить назначение после отправки отчёта.";
    }
    const bodyCode = error.body?.code;
    if (bodyCode === APPOINTMENT_CANCEL_BILLED_REPORT_CODE && error.body) {
      return billedReportCancelMessage(error.body as Record<string, unknown>);
    }
    if (bodyCode === APPOINTMENT_COMPLETION_OPEN_CHECKLIST_CODE && error.body) {
      return openChecklistCompletionMessage(error.body as Record<string, unknown>);
    }
    const bodyCodeKey =
      typeof bodyCode === "string"
        ? LOCALIZED_BODY_CODE_KEYS.get(bodyCode)
        : undefined;
    if (bodyCodeKey) {
      return appointmentText(bodyCodeKey);
    }
    const errorCodeKey = error.code
      ? LOCALIZED_ERROR_CODE_KEYS.get(error.code)
      : undefined;
    if (errorCodeKey) {
      return appointmentText(errorCodeKey);
    }
    return localizedFallback;
  }

  return error instanceof Error && error.message.trim()
    ? error.message
    : localizedFallback;
}

/**
 * The helpers of this module that read the UI language themselves.
 * Components and hooks take them from `useAppointmentErrorMessages()`, which binds them to
 * the current language, so their text follows a live language switch.
 */
export const APPOINTMENT_ERROR_LANGUAGE_HELPERS = {
  appointmentActionErrorMessage,
};

export function useAppointmentErrorMessages() {
  return useLanguageBound(APPOINTMENT_ERROR_LANGUAGE_HELPERS);
}
