import { apiFetch, clearApiCache } from "@/lib/api";
import { normalizeAppointmentEndDate } from "@/pages/appointments/model/appointment-span";
import { appointmentUpdateTimes } from "@/pages/appointments/model/date-time";
import type { AppointmentDetail, ConflictSummary } from "@/pages/appointments/model/types";

import {
  allDayDraftDuration,
  DEFAULT_VISIT_MINUTES,
  draftDurationForEnd,
  draftSpan,
  serializeDraftAdditionalDoctors,
  timeToMinutes,
  type DraftVisit,
} from "./order-visit-planner";

/** The key of an existing visit opened in the grid's editor. */
export function visitDraftKey(appointmentId: string) {
  return `visit:${appointmentId}`;
}

/**
 * An existing visit as the grid's visit editor holds it (owner 2026-11-30:
 * «клік — я можу едітати цей блок як утворюю так і едітаю»).
 */
export function draftFromVisit(detail: AppointmentDetail): DraftVisit {
  const allDay = Boolean(detail.all_day);
  // An all-day visit is held as 00:00 of its first day to 23:59 of its last.
  const start = allDay ? 0 : timeToMinutes(detail.time_start) ?? 9 * 60;
  const end = timeToMinutes(detail.time_end);
  const lastDay = detail.end_date && detail.end_date > detail.date ? detail.end_date : null;
  let duration = DEFAULT_VISIT_MINUTES;
  if (allDay) {
    duration = allDayDraftDuration(detail.date, lastDay);
  } else if (lastDay) {
    const span = draftDurationForEnd(
      { date: detail.date, start, duration: DEFAULT_VISIT_MINUTES },
      lastDay,
      detail.time_end?.slice(0, 5) ?? "",
    );
    if (span.problem === null) duration = span.duration;
  } else if (end !== null && end > start) {
    duration = end - start;
  }
  const interpreterId = detail.interpreter_id ?? "";
  const additionalDoctors = (detail.additional_doctors ?? [])
    .filter((extra) => extra.provider_id && extra.doctor_id && extra.doctor_id !== detail.doctor_id)
    .map((extra) => ({
      providerId: extra.provider_id,
      providerName: extra.provider_name,
      doctorId: extra.doctor_id,
      doctorName: extra.doctor_name,
    }));
  return {
    key: visitDraftKey(detail.id),
    doctor: {
      providerId: detail.provider_id ?? "",
      providerName: detail.provider_name ?? "",
      doctorId: detail.doctor_id ?? null,
      doctorName:
        detail.primary_doctor_name ??
        (additionalDoctors.length > 0 ? null : detail.doctor_name) ??
        null,
    },
    ...(additionalDoctors.length > 0 ? { additionalDoctors } : {}),
    date: detail.date,
    start,
    duration,
    title: detail.title,
    interpreterNeeded: Boolean(detail.interpreter_needed) || Boolean(interpreterId),
    interpreterId,
    patientPlanText: detail.patient_plan_text ?? "",
    patientPreparationNote: detail.patient_preparation_note ?? "",
    allDay,
  };
}

/**
 * `POST /appointments/{id}/update` for a visit changed in the grid's editor.
 * The server takes provider, doctor, owner, interpreter and times as sent (a
 * left-out one is cleared), so everything the editor does not show is sent
 * as stored; type, care path, phase, order and milestone are left out and stay.
 */
export function visitUpdatePayload(detail: AppointmentDetail, draft: DraftVisit) {
  const span = draftSpan(draft);
  const providerChanged = (draft.doctor.providerId || null) !== (detail.provider_id ?? null);
  const payload: Record<string, unknown> = {
    provider_id: draft.doctor.providerId || null,
    doctor_id: draft.doctor.doctorId,
    additional_doctors: serializeDraftAdditionalDoctors(draft),
    owner_user_id: detail.owner_user_id ?? null,
    interpreter_id: draft.interpreterNeeded && draft.interpreterId ? draft.interpreterId : null,
    title: draft.title.trim(),
    date: span.date,
    end_date: normalizeAppointmentEndDate(span.date, span.end_date ?? ""),
    // An all-day visit sends no times, as the appointment form does.
    ...appointmentUpdateTimes(draft.allDay, span.time_start, span.time_end),
    // Another clinic is the new place, as when the visit was created.
    location: providerChanged ? draft.doctor.providerName || null : detail.location ?? null,
    category: detail.category ?? null,
    notes: detail.notes ?? null,
    patient_plan_text: draft.patientPlanText.trim() || null,
    patient_preparation_note: draft.patientPreparationNote.trim() || null,
    skip_medical_provider_binding: detail.type === "medical" && !draft.doctor.providerId,
    recurrence_scope: "single",
  };
  // The visit's own mark only when the box changed: an untouched one follows the order's planning.
  if (draft.interpreterNeeded !== draftFromVisit(detail).interpreterNeeded) {
    payload.interpreter_needed = draft.interpreterNeeded;
  }
  return payload;
}

function normalizeVisitDraftForCompare(draft: DraftVisit): DraftVisit {
  const additionalDoctors = draft.additionalDoctors?.length ? draft.additionalDoctors : undefined;
  return additionalDoctors
    ? { ...draft, additionalDoctors }
    : { ...draft, additionalDoctors: undefined };
}

/** Nothing in the editor changed: saving would only rewrite the visit. */
export function visitDraftUnchanged(detail: AppointmentDetail, draft: DraftVisit) {
  return (
    JSON.stringify(normalizeVisitDraftForCompare(draftFromVisit(detail))) ===
    JSON.stringify(normalizeVisitDraftForCompare(draft))
  );
}

/** The notice when the server took a moved visit back to «Запланирован». */
export function confirmationResetNotice(lang: string) {
  return lang === "de"
    ? "Der Termin ist wieder „Geplant“: Die Klinik muss die neue Zeit bestätigen."
    : "Приём снова «Запланирован»: клиника должна подтвердить новое время.";
}

/**
 * Saves the change; a confirmed visit moved to another day, time, clinic or
 * doctor is planned again on the server (QA 2026-11-30 D-6), which the
 * returned flag reports from the visit as it is now.
 */
export async function saveVisitUpdate(
  detail: AppointmentDetail,
  payload: Record<string, unknown>,
): Promise<{ conflicts?: ConflictSummary; confirmationReset: boolean }> {
  const result = await apiFetch<{ ok: boolean; conflicts?: ConflictSummary }>(
    `/appointments/${encodeURIComponent(detail.id)}/update`,
    { method: "POST", body: JSON.stringify(payload) },
  );
  clearApiCache("/appointments");
  let confirmationReset = false;
  if (detail.status === "confirmed") {
    try {
      const fresh = await apiFetch<AppointmentDetail>(
        `/appointments/${encodeURIComponent(detail.id)}`,
        { forceFresh: true },
      );
      confirmationReset = fresh.status === "planned";
    } catch {
      // The plan reloads anyway and shows the status.
    }
  }
  return { conflicts: result?.conflicts, confirmationReset };
}
