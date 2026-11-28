import { apiFetch } from "@/lib/api";
import { normalizeAppointmentEndDate } from "@/pages/appointments/model/appointment-span";
import { serializeAppointmentTimes } from "@/pages/appointments/model/date-time";
import type {
  AppointmentKind,
  AppointmentRequestItem,
  AppointmentRequestStatus,
  AppointmentRecurringActionScope,
  AppointmentStatus,
  ConflictSummary,
} from "@/pages/appointments/model/types";

type UpdateAppointmentScheduleInput = {
  appointmentId: string;
  appointmentType: AppointmentKind;
  providerId: string | null;
  doctorId: string | null;
  ownerUserId: string | null;
  interpreterId: string | null;
  title: string;
  date: string;
  /**
   * The visit's last day: a later day, or null for a visit that ends on its
   * first day. Left out, the server keeps the visit's length in days.
   */
  endDate?: string | null;
  timeStart: string | null;
  timeEnd: string | null;
  location: string | null;
  skipMedicalProviderBinding: boolean;
};

type UpdateAppointmentScheduleResult = {
  ok: boolean;
  conflicts?: ConflictSummary;
};

export type ConvertAppointmentRequestInput = {
  providerId: string | null;
  doctorId: string | null;
  ownerUserId: string | null;
  interpreterId: string | null;
  orderId: string | null;
  title: string;
  date: string;
  timeStart: string | null;
  timeEnd: string | null;
  location: string | null;
  category: string | null;
  notes: string | null;
  skipMedicalProviderBinding: boolean;
};

export function assignLinkedPatient(
  patientId: string,
  userId: string,
) {
  return apiFetch(`/patients/${patientId}/assign`, {
    method: "POST",
    body: JSON.stringify({ user_id: userId }),
  });
}

export function updateAppointmentSchedule({
  appointmentId,
  appointmentType,
  providerId,
  doctorId,
  ownerUserId,
  interpreterId,
  title,
  date,
  endDate,
  timeStart,
  timeEnd,
  location,
  skipMedicalProviderBinding,
}: UpdateAppointmentScheduleInput) {
  const times = serializeAppointmentTimes(timeStart, timeEnd);
  return apiFetch<UpdateAppointmentScheduleResult>(
    `/appointments/${appointmentId}/update`,
    {
      method: "POST",
      body: JSON.stringify({
        provider_id: providerId,
        doctor_id: doctorId,
        owner_user_id: ownerUserId,
        interpreter_id: interpreterId,
        title,
        date,
        // `undefined` drops the key: the server keeps the length then.
        end_date: endDate === undefined ? undefined : normalizeAppointmentEndDate(date, endDate),
        time_start: times.timeStart,
        time_end: times.timeEnd,
        location,
        skip_medical_provider_binding:
          appointmentType === "medical" &&
          !providerId &&
          skipMedicalProviderBinding,
      }),
    },
  );
}

export function updateAppointmentStatus(
  appointmentId: string,
  status: AppointmentStatus,
  recurrenceScope: AppointmentRecurringActionScope = "single",
) {
  return apiFetch<{ ok: boolean }>(`/appointments/${appointmentId}/status`, {
    method: "POST",
    body: JSON.stringify({
      status,
      recurrence_scope: recurrenceScope,
    }),
  });
}

export function deleteAppointment(appointmentId: string) {
  return apiFetch<{ ok: boolean; id: string }>(
    `/appointments/${appointmentId}`,
    { method: "DELETE" },
  );
}

/** Staff cancel an open appointment request; a reason is required. */
export function cancelAppointmentRequest(requestId: string, reason: string) {
  return apiFetch<AppointmentRequestItem>(
    `/appointments/requests/${requestId}/cancel`,
    { method: "POST", body: JSON.stringify({ reason }) },
  );
}

export function reviewAppointmentRequest(
  requestId: string,
  status: Extract<AppointmentRequestStatus, "approved" | "rejected">,
  reviewNote?: string,
) {
  return apiFetch<AppointmentRequestItem>(
    `/appointments/requests/${requestId}/review`,
    {
      method: "POST",
      body: JSON.stringify({
        status,
        review_note: reviewNote?.trim() || undefined,
      }),
    },
  );
}

export function convertAppointmentRequest(
  requestId: string,
  input: ConvertAppointmentRequestInput,
) {
  const times = serializeAppointmentTimes(input.timeStart, input.timeEnd);
  return apiFetch<{
    ok: boolean;
    request_id: string;
    appointment_id: string;
    status: "converted";
  }>(`/appointments/requests/${requestId}/convert`, {
    method: "POST",
    body: JSON.stringify({
      provider_id: input.providerId,
      doctor_id: input.doctorId,
      owner_user_id: input.ownerUserId,
      interpreter_id: input.interpreterId,
      order_id: input.orderId,
      title: input.title.trim(),
      date: input.date,
      time_start: times.timeStart,
      time_end: times.timeEnd,
      location: input.location?.trim() || null,
      category: input.category?.trim() || null,
      notes: input.notes?.trim() || null,
      skip_medical_provider_binding: input.skipMedicalProviderBinding,
    }),
  });
}
