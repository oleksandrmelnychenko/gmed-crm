import { normalizeCarePathKindForAppointmentType } from "./labels";
import {
  appointmentEndDateProblem,
  hasValidAppointmentSpanTimes,
  normalizeAppointmentEndDate,
} from "./appointment-span";
import {
  hasPairedAppointmentTimes,
  serializeAppointmentTimes,
} from "./date-time";
import type { AppointmentFormState } from "./types";
import { parsePositiveIntegerInput } from "./workflow-helpers";

export type CreateAppointmentValidationMessages = {
  patientRequired: string;
  titleRequired: string;
  dateRequired: string;
  medicalProviderRequired: string;
  timePairError: string;
  timeRangeError: string;
  /** The end date lies before the date; falls back to `timeRangeError`. */
  endDateBeforeStartError?: string;
  /** The visit is longer than the server accepts; falls back to `timeRangeError`. */
  endDateTooFarError?: string;
  /** A visit with an end date cannot repeat; falls back to `timeRangeError`. */
  multiDayRepeatError?: string;
  repeatIntervalError: string;
  repeatRequireEndError: string;
};

/**
 * What is wrong with the form's end date: before the date, or further away
 * than the server accepts. "" when it is fine.
 */
export function appointmentEndDateError(
  form: Pick<AppointmentFormState, "date" | "endDate">,
  messages: Pick<
    CreateAppointmentValidationMessages,
    "timeRangeError" | "endDateBeforeStartError" | "endDateTooFarError"
  >,
): string {
  const problem = appointmentEndDateProblem(form.date, form.endDate);
  if (problem === "end_before_start") {
    return messages.endDateBeforeStartError ?? messages.timeRangeError;
  }
  if (problem === "span_too_long") {
    return messages.endDateTooFarError ?? messages.timeRangeError;
  }
  return "";
}

export function validateCreateAppointmentForm(
  form: AppointmentFormState,
  messages: CreateAppointmentValidationMessages,
) {
  const repeatInterval = parsePositiveIntegerInput(form.repeatInterval);
  const repeatCount = parsePositiveIntegerInput(form.repeatCount);

  if (!form.patientId) {
    return { error: messages.patientRequired, repeatCount, repeatInterval };
  }
  if (!form.title.trim()) {
    return { error: messages.titleRequired, repeatCount, repeatInterval };
  }
  if (!form.date) {
    return { error: messages.dateRequired, repeatCount, repeatInterval };
  }
  if (!hasPairedAppointmentTimes(form.timeStart, form.timeEnd)) {
    return { error: messages.timePairError, repeatCount, repeatInterval };
  }
  const endDateError = appointmentEndDateError(form, messages);
  if (endDateError) {
    return { error: endDateError, repeatCount, repeatInterval };
  }
  if (!hasValidAppointmentSpanTimes(form.date, form.endDate, form.timeStart, form.timeEnd)) {
    return { error: messages.timeRangeError, repeatCount, repeatInterval };
  }
  if (form.repeatEnabled && normalizeAppointmentEndDate(form.date, form.endDate)) {
    return {
      error: messages.multiDayRepeatError ?? messages.timeRangeError,
      repeatCount,
      repeatInterval,
    };
  }
  if (
    form.appointmentType === "medical" &&
    !form.providerId &&
    !form.skipMedicalProviderBinding
  ) {
    return { error: messages.medicalProviderRequired, repeatCount, repeatInterval };
  }
  if (form.repeatEnabled) {
    if (!repeatInterval) {
      return { error: messages.repeatIntervalError, repeatCount, repeatInterval };
    }
    if (
      (form.repeatEndMode === "count" && !repeatCount) ||
      (form.repeatEndMode === "until" && !form.repeatUntil)
    ) {
      return { error: messages.repeatRequireEndError, repeatCount, repeatInterval };
    }
  }

  return { error: "", repeatCount, repeatInterval };
}

export function serializeAdditionalDoctors(
  form: Pick<AppointmentFormState, "appointmentType" | "doctorId" | "additionalDoctors">,
): Array<{ provider_id: string; doctor_id: string }> {
  if (form.appointmentType !== "medical") return [];
  const seen = new Set<string>(form.doctorId ? [form.doctorId] : []);
  const out: Array<{ provider_id: string; doctor_id: string }> = [];
  for (const item of form.additionalDoctors ?? []) {
    if (!item.provider_id || !item.doctor_id || seen.has(item.doctor_id)) continue;
    seen.add(item.doctor_id);
    out.push({ provider_id: item.provider_id, doctor_id: item.doctor_id });
  }
  return out;
}

export function buildCreateAppointmentPayload(
  form: AppointmentFormState,
  repeatInterval = parsePositiveIntegerInput(form.repeatInterval),
  repeatCount = parsePositiveIntegerInput(form.repeatCount),
) {
  const times = serializeAppointmentTimes(form.timeStart, form.timeEnd);
  const additionalDoctors = serializeAdditionalDoctors(form);
  const recurrenceUntil =
    form.repeatEnabled &&
    form.repeatEndMode === "until" &&
    form.repeatUntil
      ? form.repeatUntil
      : null;
  const recurrenceCount =
    form.repeatEnabled && form.repeatEndMode === "count"
      ? repeatCount
      : null;

  return {
    patient_id: form.patientId,
    provider_id: form.providerId || null,
    doctor_id: form.doctorId || null,
    ...(additionalDoctors.length > 0 ? { additional_doctors: additionalDoctors } : {}),
    owner_user_id: form.ownerUserId || null,
    interpreter_id: form.interpreterId || null,
    // The visit's own mark only when somebody set it: without the key the
    // planning of the visit's order decides.
    ...(form.appointmentType === "medical" &&
    typeof form.interpreterNeeded === "boolean"
      ? { interpreter_needed: form.interpreterNeeded }
      : {}),
    appointment_type: form.appointmentType,
    order_id: form.orderId || null,
    skip_medical_provider_binding:
      form.appointmentType === "medical" &&
      !form.providerId &&
      form.skipMedicalProviderBinding,
    care_path_kind: normalizeCarePathKindForAppointmentType(
      form.appointmentType,
      form.carePathKind,
    ),
    title: form.title.trim(),
    date: form.date,
    end_date: normalizeAppointmentEndDate(form.date, form.endDate),
    time_start: form.allDay ? null : times.timeStart,
    time_end: form.allDay ? null : times.timeEnd,
    ...(form.allDay ? { all_day: true } : {}),
    location: form.location.trim() || null,
    category: form.category.trim() || null,
    notes: form.notes.trim() || null,
    recurrence_frequency: form.repeatEnabled ? form.repeatFrequency : null,
    recurrence_interval: form.repeatEnabled ? repeatInterval : null,
    recurrence_count: recurrenceCount,
    recurrence_until: recurrenceUntil,
  };
}
