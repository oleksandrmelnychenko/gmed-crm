import { normalizeCarePathKindForAppointmentType } from "./labels";
import {
  hasValidAppointmentSpanTimes,
  normalizeAppointmentEndDate,
} from "./appointment-span";
import {
  appointmentEndDateError,
  serializeAdditionalDoctors,
} from "./create-payload";
import {
  hasPairedAppointmentTimes,
  serializeAppointmentTimes,
} from "./date-time";
import type {
  AppointmentDetail,
  AppointmentFormState,
  AppointmentRecurringActionScope,
} from "./types";
import { parsePositiveIntegerInput } from "./workflow-helpers";

export type EditAppointmentValidationMessages = {
  titleRequired: string;
  dateRequired: string;
  medicalProviderRequired: string;
  timePairError: string;
  timeRangeError: string;
  /** The end date lies before the date; falls back to `timeRangeError`. */
  endDateBeforeStartError?: string;
  /** The visit is longer than the server accepts; falls back to `timeRangeError`. */
  endDateTooFarError?: string;
  /** A visit of a series cannot get an end date; falls back to `timeRangeError`. */
  multiDayRepeatError?: string;
  repeatIntervalError: string;
  repeatRequireEndError: string;
};

export function defaultEditAppointmentRecurrenceScope(): AppointmentRecurringActionScope {
  return "single";
}

export function shouldApplyAppointmentRecurrenceRule(
  detail: AppointmentDetail,
  form: AppointmentFormState,
  recurrenceScope: AppointmentRecurringActionScope,
) {
  if (!detail.recurrence_frequency || recurrenceScope === "single") {
    return false;
  }

  const interval = parsePositiveIntegerInput(form.repeatInterval);
  const count = parsePositiveIntegerInput(form.repeatCount);
  const totalOccurrences =
    detail.recurrence_series_size || detail.recurrence_count;
  const detailEndMode = detail.recurrence_end_mode ?? "count";
  return (
    form.repeatFrequency !== detail.recurrence_frequency ||
    interval !== detail.recurrence_interval ||
    form.repeatEndMode !== detailEndMode ||
    (form.repeatEndMode === "count" && count !== totalOccurrences) ||
    (form.repeatEndMode === "until" &&
      (form.repeatUntil || null) !== detail.recurrence_until)
  );
}

export function validateEditAppointmentForm(
  detail: AppointmentDetail,
  form: AppointmentFormState,
  recurrenceScope: AppointmentRecurringActionScope,
  messages: EditAppointmentValidationMessages,
) {
  const applyRecurrenceRule = shouldApplyAppointmentRecurrenceRule(
    detail,
    form,
    recurrenceScope,
  );
  const repeatInterval = parsePositiveIntegerInput(form.repeatInterval);
  const repeatCount = parsePositiveIntegerInput(form.repeatCount);

  if (!form.title.trim()) {
    return { error: messages.titleRequired };
  }
  if (!form.date) {
    return { error: messages.dateRequired };
  }
  if (!hasPairedAppointmentTimes(form.timeStart, form.timeEnd)) {
    return { error: messages.timePairError };
  }
  const endDateError = appointmentEndDateError(form, messages);
  if (endDateError) {
    return { error: endDateError };
  }
  if (!hasValidAppointmentSpanTimes(form.date, form.endDate, form.timeStart, form.timeEnd)) {
    return { error: messages.timeRangeError };
  }
  // The server refuses an end date on a visit of a series, whatever the scope.
  if (detail.recurrence_frequency && normalizeAppointmentEndDate(form.date, form.endDate)) {
    return { error: messages.multiDayRepeatError ?? messages.timeRangeError };
  }
  if (
    form.appointmentType === "medical" &&
    !form.providerId &&
    !form.skipMedicalProviderBinding
  ) {
    return { error: messages.medicalProviderRequired };
  }
  if (applyRecurrenceRule && !repeatInterval) {
    return { error: messages.repeatIntervalError };
  }
  if (
    applyRecurrenceRule &&
    ((form.repeatEndMode === "count" && !repeatCount) ||
      (form.repeatEndMode === "until" && !form.repeatUntil))
  ) {
    return { error: messages.repeatRequireEndError };
  }

  return { error: "" };
}

export function buildEditAppointmentUpdatePayload({
  detail,
  form,
  recurrenceScope,
  canEditAppointmentType,
  canManageChecklist,
}: {
  detail: AppointmentDetail;
  form: AppointmentFormState;
  recurrenceScope: AppointmentRecurringActionScope;
  canEditAppointmentType: boolean;
  canManageChecklist: boolean;
}) {
  const applyRecurrenceRule = shouldApplyAppointmentRecurrenceRule(
    detail,
    form,
    recurrenceScope,
  );
  const repeatInterval = parsePositiveIntegerInput(form.repeatInterval);
  const repeatCount = parsePositiveIntegerInput(form.repeatCount);
  const times = serializeAppointmentTimes(form.timeStart, form.timeEnd);
  const payload: Record<string, unknown> = {
    provider_id: form.providerId || null,
    doctor_id: form.doctorId || null,
    additional_doctors: serializeAdditionalDoctors(form),
    owner_user_id: form.ownerUserId || null,
    interpreter_id: form.interpreterId || null,
    care_path_kind: normalizeCarePathKindForAppointmentType(
      form.appointmentType,
      form.carePathKind,
    ),
    order_id: form.orderId || null,
    title: form.title.trim(),
    date: form.date,
    // Always explicit: without the key the server would keep the old length.
    end_date: normalizeAppointmentEndDate(form.date, form.endDate),
    time_start: form.allDay ? null : times.timeStart,
    time_end: form.allDay ? null : times.timeEnd,
    all_day: Boolean(form.allDay),
    location: form.location.trim() || null,
    category: form.category.trim() || null,
    notes: form.notes.trim() || null,
    skip_medical_provider_binding:
      form.appointmentType === "medical" &&
      !form.providerId &&
      form.skipMedicalProviderBinding,
    recurrence_scope: detail.recurrence_frequency ? recurrenceScope : "single",
  };

  if (applyRecurrenceRule) {
    payload.recurrence_frequency = form.repeatFrequency;
    payload.recurrence_interval = repeatInterval;
    payload.recurrence_count =
      form.repeatEndMode === "count" ? repeatCount : null;
    payload.recurrence_until =
      form.repeatEndMode === "until" ? form.repeatUntil || null : null;
  }
  // The visit's own mark only when it was changed: an untouched form keeps
  // what is stored (a visit nobody marked follows its order's planning).
  if (
    form.appointmentType === "medical" &&
    typeof form.interpreterNeeded === "boolean" &&
    form.interpreterNeeded !== Boolean(detail.interpreter_needed)
  ) {
    payload.interpreter_needed = form.interpreterNeeded;
  }
  // The patient's plan texts only when the form carries them and they
  // changed: an untouched form keeps what is stored.
  if (
    form.patientPlanText !== undefined &&
    form.patientPlanText.trim() !== (detail.patient_plan_text ?? "").trim()
  ) {
    payload.patient_plan_text = form.patientPlanText.trim() || null;
  }
  if (
    form.patientPreparationNote !== undefined &&
    form.patientPreparationNote.trim() !== (detail.patient_preparation_note ?? "").trim()
  ) {
    payload.patient_preparation_note = form.patientPreparationNote.trim() || null;
  }
  if (canEditAppointmentType) {
    payload.appointment_type = form.appointmentType;
  }
  if (canManageChecklist) {
    payload.checklist_phase = form.checklistPhase;
  }

  return {
    applyRecurrenceRule,
    payload,
    repeatCount,
    repeatInterval,
  };
}
