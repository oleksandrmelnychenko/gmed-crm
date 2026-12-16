import { getAccessTokenSubject } from "@/lib/api";
import { addDaysToDateKey, daysBetweenDateKeys, parseDateKey, startOfIsoWeekKey } from "@/lib/app-time-zone";
import {
  APPOINTMENT_MAX_EXTRA_DAYS,
  appointmentDaySegment,
  appointmentDurationMinutes,
  appointmentEndDateProblem,
  appointmentEndFromDuration,
  appointmentLastDay,
  appointmentSpansOverlap,
  isMultiDayAppointment,
  normalizeAppointmentEndDate,
  type AppointmentSpanSource,
} from "@/pages/appointments/model/appointment-span";

import { appointmentCreateTimes } from "@/pages/appointments/model/date-time";
import type { AppointmentAdditionalDoctor } from "@/pages/appointments/model/types";
import { specializationLabelForValue } from "@/pages/providers/model/specialization-labels";

import type { OrderPipelineEstimateService } from "./order-pipeline";
import type { PlanningDoctor } from "./order-planned-appointments";
import { multiDaySpanLabel, shortDayLabel } from "./visit-span-label";

const MINUTES_PER_DAY = 24 * 60;

export const GRID_START_MINUTES = 0;
export const GRID_END_MINUTES = 24 * 60;
export const SAME_DAY_END_MINUTES = Math.min(GRID_END_MINUTES, MINUTES_PER_DAY - 1);
export const GRID_STEP_MINUTES = 30;
export const GRID_DAY_COUNT = 7;
export const DEFAULT_VISIT_MINUTES = 60;
export const VISIT_DURATIONS = [30, 45, 60, 90, 120, 180, 240, 360, 480] as const;

export function visitDurationLabel(minutes: number, de: boolean): string {
  return minutes > 120 && minutes % 60 === 0
    ? `${minutes / 60} ${de ? "Std." : "ч"}`
    : `${minutes} ${de ? "Min." : "мин"}`;
}

export type DraftVisit = {
  key: string;
  doctor: PlanningDoctor;
  additionalDoctors?: PlanningDoctor[];
  date: string;
  start: number;
  duration: number;
  title: string;
  interpreterNeeded: boolean;
  interpreterId: string;
  patientPlanText: string;
  patientPreparationNote: string;
  allDay?: boolean;
};

export function draftAllDoctors(
  draft: Pick<DraftVisit, "doctor" | "additionalDoctors">,
): PlanningDoctor[] {
  return [draft.doctor, ...(draft.additionalDoctors ?? [])];
}

export function draftDoctorIds(
  draft: Pick<DraftVisit, "doctor" | "additionalDoctors">,
): string[] {
  const ids = new Set<string>();
  for (const doctor of draftAllDoctors(draft)) {
    if (doctor.doctorId) ids.add(doctor.doctorId);
  }
  return [...ids];
}

export function draftDoctorsLabel(
  draft: Pick<DraftVisit, "doctor" | "additionalDoctors">,
): string {
  return draftAllDoctors(draft)
    .map((doctor) => doctor.doctorName ?? doctor.providerName)
    .filter(Boolean)
    .join(", ");
}

export function serializeDraftAdditionalDoctors(
  draft: Pick<DraftVisit, "doctor" | "additionalDoctors">,
): Array<{ provider_id: string; doctor_id: string }> {
  const seen = new Set<string>(draft.doctor.doctorId ? [draft.doctor.doctorId] : []);
  const out: Array<{ provider_id: string; doctor_id: string }> = [];
  for (const extra of draft.additionalDoctors ?? []) {
    if (!extra.providerId || !extra.doctorId || seen.has(extra.doctorId)) continue;
    seen.add(extra.doctorId);
    out.push({ provider_id: extra.providerId, doctor_id: extra.doctorId });
  }
  return out;
}

export type BusySlot = {
  id: string | null;
  date: string;
  end_date?: string | null;
  time_start: string | null;
  time_end: string | null;
  scopes: Array<"patient" | "doctor" | "interpreter">;
  doctor_id: string | null;
  doctor_ids?: string[];
  interpreter_id: string | null;
  title: string | null;
  same_order: boolean;
  doctor_name?: string | null;
  provider_name?: string | null;
  all_day?: boolean;
};

export function splitAllDayBusy(busy: readonly BusySlot[]): {
  timedBusy: BusySlot[];
  allDayBusy: BusySlot[];
} {
  const timedBusy: BusySlot[] = [];
  const allDayBusy: BusySlot[] = [];
  for (const slot of busy) {
    if (!slot.all_day) {
      timedBusy.push(slot);
      continue;
    }
    if (slot.scopes.includes("patient")) allDayBusy.push(slot);
    const others = slot.scopes.filter((scope) => scope !== "patient");
    if (others.length > 0) timedBusy.push({ ...slot, scopes: others });
  }
  return { timedBusy, allDayBusy };
}

function busySlotDoctorIds(slot: BusySlot): string[] {
  if (Array.isArray(slot.doctor_ids) && slot.doctor_ids.length > 0) {
    return slot.doctor_ids.filter(Boolean);
  }
  return slot.doctor_id ? [slot.doctor_id] : [];
}

export type DraftSpan = {
  date: string;
  end_date: string | null;
  time_start: string;
  time_end: string;
};

export function draftSpan(draft: Pick<DraftVisit, "date" | "start" | "duration">): DraftSpan {
  const end = appointmentEndFromDuration(draft.date, draft.start, draft.duration);
  return {
    date: draft.date,
    end_date: end.endDate,
    time_start: minutesToTime(draft.start),
    time_end: end.timeEnd,
  };
}

export function isMultiDayDraft(draft: Pick<DraftVisit, "start" | "duration">): boolean {
  return draft.start + draft.duration >= MINUTES_PER_DAY;
}

export type GridSegment = {
  start: number;
  end: number;
  edge: "top" | "bottom" | null;
  startsHere: boolean;
  endsHere: boolean;
};

export function gridDaySegment(item: AppointmentSpanSource, day: string): GridSegment | null {
  const segment = appointmentDaySegment(item, day);
  if (!segment) return null;
  const start = Math.max(segment.start, GRID_START_MINUTES);
  const end = Math.min(segment.end, GRID_END_MINUTES);
  if (end > start) return { ...segment, start, end, edge: null };
  if (!isMultiDayAppointment(item)) return null;
  return { ...segment, edge: segment.start >= GRID_END_MINUTES ? "bottom" : "top" };
}

export function edgeMarkerLabel(segment: GridSegment, lang: string): string {
  const de = lang === "de";
  return segment.edge === "bottom"
    ? `${de ? "ab" : "с"} ${minutesToTime(segment.start)}`
    : `${de ? "bis" : "до"} ${minutesToTime(segment.end)}`;
}

export function busySpanLabel(slot: BusySlot): string {
  return multiDaySpanLabel(slot) ?? `${slot.time_start ?? ""}–${slot.time_end ?? ""}`;
}

export function draftSpanLabel(draft: Pick<DraftVisit, "date" | "start" | "duration">): string {
  const span = draftSpan(draft);
  return multiDaySpanLabel(span) ?? `${span.time_start}–${span.time_end}`;
}

export const MAX_BUSY_WINDOW_DAYS = 31;

export function busyWindowEnd(days: readonly string[], drafts: readonly DraftVisit[]): string {
  const first = days[0];
  let end = days[days.length - 1];
  const sunday = end;
  for (const draft of drafts) {
    const last = appointmentLastDay(draftSpan(draft));
    if (draft.date <= sunday && last >= first && last > end) end = last;
  }
  return end;
}

export function busyDateWindows(
  days: readonly string[],
  drafts: readonly DraftVisit[],
  maxRangeDays = MAX_BUSY_WINDOW_DAYS,
): Array<{ from: string; to: string }> {
  if (days.length === 0) return [];
  const cap = Math.max(1, maxRangeDays);
  const raw: Array<{ from: string; to: string }> = [
    { from: days[0], to: days[days.length - 1] },
  ];
  for (const draft of drafts) {
    const last = appointmentLastDay(draftSpan(draft));
    raw.push({ from: draft.date, to: last >= draft.date ? last : draft.date });
  }
  raw.sort((a, b) => a.from.localeCompare(b.from) || a.to.localeCompare(b.to));

  const merged: Array<{ from: string; to: string }> = [];
  for (const interval of raw) {
    const prev = merged[merged.length - 1];
    if (!prev) {
      merged.push({ ...interval });
      continue;
    }
    const candidateTo = interval.to > prev.to ? interval.to : prev.to;
    if (daysBetweenDateKeys(prev.from, candidateTo) <= cap) {
      prev.to = candidateTo;
    } else if (interval.from <= prev.to) {
      const cappedEnd = addDaysToDateKey(prev.from, cap);
      if (cappedEnd > prev.to) prev.to = cappedEnd;
      if (candidateTo > prev.to) {
        merged.push({ from: addDaysToDateKey(prev.to, 1), to: candidateTo });
      }
    } else {
      merged.push({ ...interval });
    }
  }

  const windows: Array<{ from: string; to: string }> = [];
  for (const interval of merged) {
    let cursor = interval.from;
    while (daysBetweenDateKeys(cursor, interval.to) > cap) {
      const sliceEnd = addDaysToDateKey(cursor, cap);
      windows.push({ from: cursor, to: sliceEnd });
      cursor = addDaysToDateKey(sliceEnd, 1);
    }
    windows.push({ from: cursor, to: interval.to });
  }
  return windows;
}

export function dedupeBusySlots(slots: readonly BusySlot[]): BusySlot[] {
  const seen = new Set<string>();
  const out: BusySlot[] = [];
  for (const slot of slots) {
    const key = [
      slot.id ?? "",
      [...slot.scopes].sort().join(","),
      slot.date,
      slot.end_date ?? "",
      slot.time_start ?? "",
      slot.time_end ?? "",
      busySlotDoctorIds(slot).sort().join(","),
      slot.interpreter_id ?? "",
    ].join("|");
    if (seen.has(key)) continue;
    seen.add(key);
    out.push(slot);
  }
  return out;
}

export function existingVisitLabel(slot: BusySlot) {
  const who = slot.doctor_name || slot.provider_name;
  return [multiDaySpanLabel(slot) ?? slot.time_start ?? "", slot.title ?? "", who ? `(${who})` : ""]
    .filter(Boolean)
    .join(" ");
}

export type ConflictDetail =
  | { kind: "existing"; slot: BusySlot }
  | { kind: "doctor_busy"; slot: BusySlot }
  | { kind: "interpreter_busy"; slot: BusySlot }
  | { kind: "plan"; other: DraftVisit; scopes: Array<"patient" | "doctor" | "interpreter"> };

export function draftConflictDetails(
  drafts: readonly DraftVisit[],
  busy: readonly BusySlot[],
): Map<string, ConflictDetail[]> {
  const result = new Map<string, ConflictDetail[]>();
  const push = (key: string, detail: ConflictDetail) => {
    result.set(key, [...(result.get(key) ?? []), detail]);
  };
  const spans = drafts.map(draftSpan);
  const draftDoctors = drafts.map(draftDoctorIds);
  const draftDoctorIdSets = draftDoctors.map((ids) => new Set(ids));
  drafts.forEach((draft, index) => {
    const span = spans[index];
    const doctorIds = draftDoctors[index];
    const doctorIdSet = draftDoctorIdSets[index];
    for (const slot of busy) {
      if (!appointmentSpansOverlap(span, slot)) continue;
      if (slot.scopes.includes("patient") && !draft.allDay) push(draft.key, { kind: "existing", slot });
      else if (
        slot.scopes.includes("doctor") &&
        busySlotDoctorIds(slot).some((id) => doctorIdSet.has(id))
      ) {
        push(draft.key, { kind: "doctor_busy", slot });
      } else if (
        slot.scopes.includes("interpreter") &&
        draft.interpreterId &&
        slot.interpreter_id === draft.interpreterId
      ) {
        push(draft.key, { kind: "interpreter_busy", slot });
      }
    }
    drafts.forEach((other, otherIndex) => {
      if (other.key === draft.key) return;
      if (!appointmentSpansOverlap(span, spans[otherIndex])) return;
      const otherDoctorIdSet = draftDoctorIdSets[otherIndex];
      const scopes: Array<"patient" | "doctor" | "interpreter"> =
        draft.allDay || other.allDay ? [] : ["patient"];
      if (doctorIds.some((id) => otherDoctorIdSet.has(id))) scopes.push("doctor");
      if (draft.interpreterId && draft.interpreterId === other.interpreterId) scopes.push("interpreter");
      if (scopes.length > 0) push(draft.key, { kind: "plan", other, scopes });
    });
  });
  return result;
}

export function conflictDetailText(detail: ConflictDetail, lang: string): string {
  const de = lang === "de";
  const range = busySpanLabel;
  const planStart = (other: DraftVisit) =>
    other.allDay
      ? `${shortDayLabel(other.date)} (${de ? "ganztägig" : "весь день"})`
      : isMultiDayDraft(other)
        ? `${shortDayLabel(other.date)} ${minutesToTime(other.start)}`
        : minutesToTime(other.start);
  switch (detail.kind) {
    case "existing":
      return de
        ? `Patient hat schon um ${existingVisitLabel(detail.slot)}`
        : `пациент уже записан на ${existingVisitLabel(detail.slot)}`;
    case "doctor_busy":
      return de ? `Arzt belegt ${range(detail.slot)}` : `врач занят ${range(detail.slot)}`;
    case "interpreter_busy":
      return de ? `Dolmetscher belegt ${range(detail.slot)}` : `переводчик занят ${range(detail.slot)}`;
    default: {
      const who = draftDoctorsLabel(detail.other);
      return de
        ? `überschneidet sich mit ${planStart(detail.other)} ${who} im Plan`
        : `пересекается с ${planStart(detail.other)} ${who} в плане`;
    }
  }
}

export function existingVisitAt(
  date: string,
  start: number,
  duration: number,
  busy: readonly BusySlot[],
): BusySlot | null {
  const span = draftSpan({ date, start, duration });
  return (
    busy.find((slot) => slot.scopes.includes("patient") && appointmentSpansOverlap(span, slot)) ?? null
  );
}

export function patientTakenSlotStarts(date: string, busy: readonly BusySlot[]): Set<number> {
  return coveredSlotStarts(
    date,
    busy.filter((slot) => slot.scopes.includes("patient")),
    [],
  );
}

export function layoutLanes(
  items: ReadonlyArray<{ id: string; start: number; end: number }>,
): Map<string, { lane: number; lanes: number }> {
  const sorted = [...items].sort((a, b) => a.start - b.start);
  const result = new Map<string, { lane: number; lanes: number }>();
  let group: Array<{ id: string; lane: number }> = [];
  let groupEnd = -1;
  let laneEnds: number[] = [];
  const close = () => {
    const lanes = Math.max(1, laneEnds.length);
    for (const item of group) result.set(item.id, { lane: item.lane, lanes });
    group = [];
    laneEnds = [];
  };
  for (const item of sorted) {
    if (item.start >= groupEnd && group.length > 0) close();
    let lane = laneEnds.findIndex((end) => end <= item.start);
    if (lane < 0) {
      lane = laneEnds.length;
      laneEnds.push(item.end);
    } else {
      laneEnds[lane] = item.end;
    }
    group.push({ id: item.id, lane });
    groupEnd = Math.max(groupEnd, item.end);
  }
  close();
  return result;
}

export type BatchFailure = {
  index: number;
  code: "invalid" | "batch_overlap" | "conflict" | "busy_retry" | string;
  message?: string;
  other_index?: number;
  scopes?: string[];
  conflicts?: {
    patient_conflict_count?: number;
    doctor_conflict_count?: number;
    interpreter_conflict_count?: number;
  };
};

export function minutesToTime(minutes: number): string {
  const hours = Math.floor(minutes / 60);
  return `${String(hours).padStart(2, "0")}:${String(minutes % 60).padStart(2, "0")}`;
}

export function timeToMinutes(value: string | null | undefined): number | null {
  if (!value) return null;
  const [hours, minutes] = value.split(":").map(Number);
  if (!Number.isFinite(hours) || !Number.isFinite(minutes)) return null;
  return hours * 60 + minutes;
}

export function gridDays(day: string): string[] {
  const monday = startOfIsoWeekKey(day);
  return Array.from({ length: GRID_DAY_COUNT }, (_, index) => addDaysToDateKey(monday, index));
}

export function gridRangeLabel(days: readonly string[]): string {
  const first = days[0];
  const last = days[days.length - 1];
  if (!first || !last) return "";
  const short = (key: string) => `${key.slice(8, 10)}.${key.slice(5, 7)}`;
  const full = (key: string) => `${short(key)}.${key.slice(0, 4)}`;
  return first.slice(0, 4) === last.slice(0, 4)
    ? `${short(first)} – ${full(last)}`
    : `${full(first)} – ${full(last)}`;
}

export function coveredSlotStarts(
  date: string,
  busy: readonly BusySlot[],
  drafts: readonly DraftVisit[],
): Set<number> {
  const timedDrafts = drafts.filter((draft) => !draft.allDay);
  const ranges = [...busy, ...timedDrafts.map(draftSpan)].flatMap((item): Array<[number, number]> => {
    const segment = appointmentDaySegment(item, date);
    return segment ? [[segment.start, segment.end]] : [];
  });
  const covered = new Set<number>();
  for (const minutes of gridSlots()) {
    if (ranges.some(([start, end]) => minutes < end && start < minutes + GRID_STEP_MINUTES)) {
      covered.add(minutes);
    }
  }
  return covered;
}

export function gridSlots(): number[] {
  const slots: number[] = [];
  for (let minutes = GRID_START_MINUTES; minutes < GRID_END_MINUTES; minutes += GRID_STEP_MINUTES) {
    slots.push(minutes);
  }
  return slots;
}

export function doctorKeyOf(doctor: PlanningDoctor) {
  return `${doctor.providerId}:${doctor.doctorId ?? ""}`;
}

export type PlannerWorkType = {
  id: string;
  name_de: string;
  name_ru: string;
  duration_hours?: number | null;
  specialization_code?: string | null;
  specialization_de: string;
  specialization_ru: string;
};

export type PlannerEstimateAppointment = {
  id: string;
  title: string;
  appointment_type: string;
  status: string;
  provider_id?: string | null;
  doctor_id?: string | null;
  is_blocked?: boolean;
};

export type PlannerEstimateItem = {
  key: string;
  kind: "work_type" | "service";
  visitTitle: string;
  label: string;
  subtitle: string | null;
  matchTitles: string[];
  durationMinutes: number | null;
  specializationCode: string | null;
  doctor: PlanningDoctor | null;
  linkedAppointmentId: string | null;
  state: "pending" | "draft" | "scheduled";
  plannedCount: number;
};

const MAX_AUTO_ESTIMATE_MINUTES = 480;

function normalizeEstimateText(value: string | null | undefined): string {
  return (value ?? "").trim().toLowerCase().replace(/\s+/g, " ");
}

function normalizedTitleMatchesAliases(
  normalized: string,
  aliases: readonly string[],
): boolean {
  if (!normalized) return false;
  for (const alias of aliases) {
    if (
      alias === normalized ||
      (alias.length >= 6 && normalized.includes(alias)) ||
      (normalized.length >= 6 && alias.includes(normalized))
    ) {
      return true;
    }
  }
  return false;
}

export function estimateDurationMinutes(hours: number | null | undefined): number | null {
  if (typeof hours !== "number" || !Number.isFinite(hours) || hours <= 0) return null;
  return Math.max(GRID_STEP_MINUTES, Math.min(Math.round(hours * 60), MAX_AUTO_ESTIMATE_MINUTES));
}

export function clampDraftDuration(start: number, durationMinutes: number): number {
  const maxSameDay = Math.max(1, SAME_DAY_END_MINUTES - start);
  return Math.max(Math.min(GRID_STEP_MINUTES, maxSameDay), Math.min(durationMinutes, maxSameDay));
}

export function buildPlannerEstimateItems({
  workTypes = [],
  estimateServices = [],
  appointments = [],
  drafts = [],
  lang,
}: {
  workTypes?: readonly PlannerWorkType[];
  estimateServices?: readonly OrderPipelineEstimateService[];
  appointments?: readonly PlannerEstimateAppointment[];
  drafts?: readonly DraftVisit[];
  lang: string;
}): PlannerEstimateItem[] {
  const de = lang === "de";

  type RawItem = Omit<PlannerEstimateItem, "state" | "plannedCount"> & { orderIndex: number };
  const raw: RawItem[] = [];

  for (const item of workTypes) {
    const spec = de ? item.specialization_de : item.specialization_ru;
    const name = de ? item.name_de : item.name_ru;
    const visitTitle = (item.name_de || item.name_ru || "").trim();
    const aliases = [
      item.name_de,
      item.name_ru,
      `${item.specialization_de}: ${item.name_de}`,
      `${item.specialization_ru}: ${item.name_ru}`,
    ]
      .map(normalizeEstimateText)
      .filter((value, index, all) => value.length > 0 && all.indexOf(value) === index);
    raw.push({
      key: `wt:${item.id}`,
      kind: "work_type",
      visitTitle,
      label: name || visitTitle,
      subtitle: spec || null,
      matchTitles: aliases,
      durationMinutes: estimateDurationMinutes(item.duration_hours),
      specializationCode: item.specialization_code ?? null,
      doctor: null,
      linkedAppointmentId: null,
      orderIndex: raw.length,
    });
  }

  for (const service of estimateServices) {
    const description = (service.description ?? "").trim();
    if (!description) continue;
    const normalizedDescription = normalizeEstimateText(description);
    const serviceDoctor: PlanningDoctor = {
      providerId: service.provider_id,
      providerName: service.provider_name,
      doctorId: service.doctor_id,
      doctorName: service.doctor_name,
      ...(service.doctor_specialty ? { specialty: service.doctor_specialty } : {}),
    };
    const duplicateWorkType = raw.find(
      (existing) =>
        existing.kind === "work_type" &&
        normalizedTitleMatchesAliases(normalizedDescription, existing.matchTitles),
    );
    if (duplicateWorkType) {
      if (!duplicateWorkType.doctor) duplicateWorkType.doctor = serviceDoctor;
      if (!duplicateWorkType.linkedAppointmentId && service.source_medical_appointment_id) {
        duplicateWorkType.linkedAppointmentId = service.source_medical_appointment_id;
      }
      continue;
    }
    const subtitle = service.doctor_name
      ? `${service.doctor_name} · ${service.provider_name}`
      : service.provider_name;
    raw.push({
      key: `svc:${service.id}`,
      kind: "service",
      visitTitle: description,
      label: description,
      subtitle: subtitle || null,
      matchTitles: normalizedDescription ? [normalizedDescription] : [],
      durationMinutes: null,
      specializationCode: null,
      doctor: serviceDoctor,
      linkedAppointmentId: service.source_medical_appointment_id ?? null,
      orderIndex: raw.length,
    });
  }

  const activeAppointments = appointments.filter(
    (appointment) =>
      appointment.status !== "cancelled" &&
      !appointment.is_blocked &&
      appointment.appointment_type === "medical",
  );

  const scheduledCounts = new Map<string, number>();
  const draftCounts = new Map<string, number>();
  const claimedAppointments = new Set<string>();
  const claimedDrafts = new Set<string>();

  const bump = (map: Map<string, number>, key: string) => map.set(key, (map.get(key) ?? 0) + 1);

  const activeAppointmentsById = new Map<string, (typeof activeAppointments)[number]>();
  for (const appointment of activeAppointments) {
    if (!activeAppointmentsById.has(appointment.id)) {
      activeAppointmentsById.set(appointment.id, appointment);
    }
  }

  for (const item of raw) {
    if (!item.linkedAppointmentId) continue;
    const match = activeAppointmentsById.get(item.linkedAppointmentId);
    if (match) {
      bump(scheduledCounts, item.key);
      claimedAppointments.add(match.id);
    }
  }

  const normalizedAppointmentTitles = activeAppointments.map((appointment) =>
    normalizeEstimateText(appointment.title),
  );
  const normalizedDraftTitles = drafts.map((draft) => normalizeEstimateText(draft.title));

  for (const item of raw) {
    for (let i = 0; i < activeAppointments.length; i += 1) {
      const appointment = activeAppointments[i];
      if (claimedAppointments.has(appointment.id)) continue;
      if (normalizedTitleMatchesAliases(normalizedAppointmentTitles[i], item.matchTitles)) {
        bump(scheduledCounts, item.key);
        claimedAppointments.add(appointment.id);
      }
    }
    for (let i = 0; i < drafts.length; i += 1) {
      const draft = drafts[i];
      if (claimedDrafts.has(draft.key)) continue;
      if (normalizedTitleMatchesAliases(normalizedDraftTitles[i], item.matchTitles)) {
        bump(draftCounts, item.key);
        claimedDrafts.add(draft.key);
      }
    }
  }

  for (const item of raw) {
    if (item.kind !== "service" || !item.doctor) continue;
    if ((scheduledCounts.get(item.key) ?? 0) > 0 || (draftCounts.get(item.key) ?? 0) > 0) continue;
    const matchesDoctor = (providerId?: string | null, doctorId?: string | null) =>
      providerId === item.doctor!.providerId &&
      (item.doctor!.doctorId === null || doctorId === item.doctor!.doctorId);
    const appointment = activeAppointments.find(
      (candidate) =>
        !claimedAppointments.has(candidate.id) &&
        matchesDoctor(candidate.provider_id, candidate.doctor_id),
    );
    if (appointment) {
      bump(scheduledCounts, item.key);
      claimedAppointments.add(appointment.id);
      continue;
    }
    const draft = drafts.find(
      (candidate) =>
        !claimedDrafts.has(candidate.key) &&
        matchesDoctor(candidate.doctor.providerId, candidate.doctor.doctorId),
    );
    if (draft) {
      bump(draftCounts, item.key);
      claimedDrafts.add(draft.key);
    }
  }

  const stateRank = { pending: 0, draft: 1, scheduled: 2 } as const;

  return raw
    .map((item) => {
      const scheduled = scheduledCounts.get(item.key) ?? 0;
      const inDraft = draftCounts.get(item.key) ?? 0;
      const state: PlannerEstimateItem["state"] =
        scheduled > 0 ? "scheduled" : inDraft > 0 ? "draft" : "pending";
      const normalized: PlannerEstimateItem = {
        key: item.key,
        kind: item.kind,
        visitTitle: item.visitTitle,
        label: item.label,
        subtitle: item.subtitle,
        matchTitles: item.matchTitles,
        durationMinutes: item.durationMinutes,
        specializationCode: item.specializationCode,
        doctor: item.doctor,
        linkedAppointmentId: item.linkedAppointmentId,
        state,
        plannedCount: scheduled + inDraft,
      };
      return { item: normalized, orderIndex: item.orderIndex };
    })
    .sort((a, b) => stateRank[a.item.state] - stateRank[b.item.state] || a.orderIndex - b.orderIndex)
    .map((entry) => entry.item);
}

type EstimateTitleIndex = {
  length: number;
  exactIndexByAlias: Map<string, number>;
  longAliasEntries: Array<{
    index: number;
    key: string;
    longAliases: string[];
  }>;
};

const estimateTitleIndexCache = new WeakMap<
  readonly PlannerEstimateItem[],
  EstimateTitleIndex
>();

function getEstimateTitleIndex(
  estimateItems: readonly PlannerEstimateItem[],
): EstimateTitleIndex {
  const cached = estimateTitleIndexCache.get(estimateItems);
  if (cached && cached.length === estimateItems.length) {
    return cached;
  }
  const exactIndexByAlias = new Map<string, number>();
  const longAliasEntries: EstimateTitleIndex["longAliasEntries"] = [];
  for (let index = 0; index < estimateItems.length; index += 1) {
    const item = estimateItems[index];
    const longAliases: string[] = [];
    for (const alias of item.matchTitles) {
      if (!exactIndexByAlias.has(alias)) {
        exactIndexByAlias.set(alias, index);
      }
      if (alias.length >= 6) {
        longAliases.push(alias);
      }
    }
    if (longAliases.length > 0) {
      longAliasEntries.push({ index, key: item.key, longAliases });
    }
  }
  const built: EstimateTitleIndex = {
    length: estimateItems.length,
    exactIndexByAlias,
    longAliasEntries,
  };
  estimateTitleIndexCache.set(estimateItems, built);
  return built;
}

export function matchDraftEstimateKey(
  draft: Pick<DraftVisit, "title" | "doctor">,
  estimateItems: readonly PlannerEstimateItem[],
): string {
  const normalized = normalizeEstimateText(draft.title);
  if (!normalized || estimateItems.length === 0) return "";
  const index = getEstimateTitleIndex(estimateItems);
  const exactIdx = index.exactIndexByAlias.get(normalized);
  if (exactIdx === 0 || normalized.length < 6) {
    return exactIdx !== undefined ? estimateItems[exactIdx].key : "";
  }
  const limit = exactIdx ?? estimateItems.length;
  for (const entry of index.longAliasEntries) {
    if (entry.index >= limit) break;
    for (const alias of entry.longAliases) {
      if (normalized.includes(alias) || alias.includes(normalized)) {
        return entry.key;
      }
    }
  }
  return exactIdx !== undefined ? estimateItems[exactIdx].key : "";
}

export function sortDoctorsForEstimateItem(
  doctors: readonly PlanningDoctor[],
  estimateItem: PlannerEstimateItem | null,
): Array<{ doctor: PlanningDoctor; fromEstimate: boolean }> {
  if (!estimateItem) {
    return doctors.map((doctor) => ({ doctor, fromEstimate: false }));
  }

  const estimateDoctor = estimateItem.doctor;
  const estimateDoctorKey = estimateDoctor ? doctorKeyOf(estimateDoctor) : null;
  const estimateProviderId = estimateDoctor?.providerId ?? null;

  const specHints = [estimateItem.specializationCode, estimateItem.subtitle]
    .map(normalizeEstimateText)
    .filter((value) => value.length >= 4);

  const scoreDoctor = (doctor: PlanningDoctor, key: string | null): number => {
    if (estimateDoctorKey !== null) {
      if (key === estimateDoctorKey) return 0;
      if (doctor.providerId === estimateProviderId) return 1;
    }
    if (specHints.length > 0) {
      const docSpec = normalizeEstimateText(doctor.specialty);
      if (
        docSpec &&
        specHints.some((hint) => docSpec.includes(hint) || hint.includes(docSpec))
      ) {
        return 2;
      }
    }
    return 3;
  };

  let hasEstimateDoctor = false;
  const ranked: Array<{ doctor: PlanningDoctor; index: number; rank: number }> = [];
  for (let index = 0; index < doctors.length; index += 1) {
    const doctor = doctors[index];
    const key = estimateDoctorKey !== null ? doctorKeyOf(doctor) : null;
    if (estimateDoctorKey !== null && key === estimateDoctorKey) {
      hasEstimateDoctor = true;
    }
    ranked.push({ doctor, index: index + 1, rank: scoreDoctor(doctor, key) });
  }
  if (estimateDoctor && !hasEstimateDoctor) {
    ranked.push({ doctor: estimateDoctor, index: 0, rank: 0 });
  }

  return ranked
    .sort((a, b) => a.rank - b.rank || a.index - b.index)
    .map(({ doctor, rank }) => ({ doctor, fromEstimate: rank < 3 }));
}

/** A place picked in the grid; `duration` is set only when a range was dragged. */
export type SlotPlacement = { date: string; start: number; duration?: number; allDay?: boolean };

/** The range between two half-hour slots, whichever way it was dragged; both slots count. */
export function slotRangePlacement(
  from: { date: string; start: number },
  to: { date: string; start: number },
): SlotPlacement {
  const forward = from.date < to.date || (from.date === to.date && from.start <= to.start);
  const [first, last] = forward ? [from, to] : [to, from];
  const end = Math.min(last.start + GRID_STEP_MINUTES, SAME_DAY_END_MINUTES);
  const extraDays = last.date > first.date ? daysBetweenDateKeys(first.date, last.date) : 0;
  return { date: first.date, start: first.start, duration: extraDays * MINUTES_PER_DAY + end - first.start };
}

export function allDayPlacement(from: string, to: string): SlotPlacement {
  const [first, last] = from <= to ? [from, to] : [to, from];
  return { date: first, start: 0, duration: allDayDraftDuration(first, last), allDay: true };
}

export function newDraft(
  key: string,
  doctor: PlanningDoctor,
  date: string,
  start: number,
  estimateItem?: Pick<PlannerEstimateItem, "visitTitle" | "durationMinutes"> | null,
  placed?: Pick<SlotPlacement, "duration" | "allDay"> | null,
): DraftVisit {
  const targetDuration = estimateItem?.durationMinutes ?? DEFAULT_VISIT_MINUTES;
  return {
    key,
    doctor,
    date,
    start,
    duration: placed?.duration ?? clampDraftDuration(start, targetDuration),
    ...(placed?.allDay ? { allDay: true } : {}),
    title:
      estimateItem?.visitTitle?.trim() ||
      specializationLabelForValue(doctor.specialty?.trim() ?? "", [], "de") ||
      doctor.providerName,
    interpreterNeeded: false,
    interpreterId: "",
    patientPlanText: "",
    patientPreparationNote: "",
  };
}

export type DraftEndProblem = "end_before_start" | "span_too_long";

export function allDayDraftDuration(date: string, endDate: string | null | undefined): number {
  const extraDays = endDate && endDate > date ? daysBetweenDateKeys(date, endDate) : 0;
  return extraDays * MINUTES_PER_DAY + MINUTES_PER_DAY - 1;
}

export function draftWithAllDay(
  draft: Pick<DraftVisit, "date" | "start" | "duration">,
  allDay: boolean,
  timed?: Pick<DraftVisit, "date" | "start" | "duration" | "allDay"> | null,
): Pick<DraftVisit, "allDay" | "start" | "duration"> {
  const endDate = draftSpan(draft).end_date;
  if (allDay) return { allDay: true, start: 0, duration: allDayDraftDuration(draft.date, endDate) };
  if (timed && !timed.allDay && timed.date === draft.date) {
    return { allDay: false, start: timed.start, duration: timed.duration };
  }
  const start = 9 * 60;
  const extraDays = endDate && endDate > draft.date ? daysBetweenDateKeys(draft.date, endDate) : 0;
  return { allDay: false, start, duration: extraDays * MINUTES_PER_DAY + DEFAULT_VISIT_MINUTES };
}

export function allDayDraftDurationForEnd(
  draft: Pick<DraftVisit, "date">,
  endDate: string,
): { duration: number; problem: null } | { duration: null; problem: DraftEndProblem } {
  if (!endDate || endDate === draft.date) return { duration: allDayDraftDuration(draft.date, null), problem: null };
  if (!parseDateKey(endDate) || !parseDateKey(draft.date)) return { duration: null, problem: "end_before_start" };
  const problem = appointmentEndDateProblem(draft.date, endDate);
  if (problem) return { duration: null, problem };
  return { duration: allDayDraftDuration(draft.date, endDate), problem: null };
}

export function draftDurationForEnd(
  draft: Pick<DraftVisit, "date" | "start" | "duration">,
  endDate: string,
  timeEnd: string,
): { duration: number; problem: null } | { duration: null; problem: DraftEndProblem } {
  if (!endDate || endDate === draft.date) {
    const maxSameDay = Math.max(1, MINUTES_PER_DAY - 1 - draft.start);
    const sameDay = Math.min(
      maxSameDay,
      Math.max(GRID_STEP_MINUTES, Math.min(DEFAULT_VISIT_MINUTES, SAME_DAY_END_MINUTES -draft.start)),
    );
    return { duration: isMultiDayDraft(draft) ? sameDay : draft.duration, problem: null };
  }
  if (!parseDateKey(endDate) || !parseDateKey(draft.date)) {
    return { duration: null, problem: "end_before_start" };
  }
  const problem = appointmentEndDateProblem(draft.date, endDate);
  if (problem) return { duration: null, problem };
  const end = timeToMinutes(timeEnd) ?? (draft.start + draft.duration) % MINUTES_PER_DAY;
  return {
    duration: daysBetweenDateKeys(draft.date, endDate) * MINUTES_PER_DAY + end - draft.start,
    problem: null,
  };
}

export function draftForStartChange(
  draft: Pick<DraftVisit, "date" | "start" | "duration">,
  nextDate: string,
  nextStartTime: string,
): Pick<DraftVisit, "date" | "start" | "duration"> | null {
  if (!nextDate || !parseDateKey(nextDate)) return null;
  const parsedStart = timeToMinutes(nextStartTime);
  const nextStart = parsedStart === null ? draft.start : parsedStart;
  if (nextStart < 0 || nextStart >= MINUTES_PER_DAY) return null;

  if (!isMultiDayDraft(draft)) {
    if (nextStart >= SAME_DAY_END_MINUTES) return null;
    const maxSameDay = SAME_DAY_END_MINUTES - nextStart;
    return {
      date: nextDate,
      start: nextStart,
      duration: Math.min(draft.duration, maxSameDay),
    };
  }

  const span = draftSpan(draft);
  const currentEndDate = span.end_date!;
  const currentEndMinutes = timeToMinutes(span.time_end) ?? 0;

  if (nextDate < currentEndDate) {
    const extraDays = daysBetweenDateKeys(nextDate, currentEndDate);
    if (extraDays <= APPOINTMENT_MAX_EXTRA_DAYS) {
      return {
        date: nextDate,
        start: nextStart,
        duration: extraDays * MINUTES_PER_DAY + currentEndMinutes - nextStart,
      };
    }
  } else if (nextDate === currentEndDate) {
    if (currentEndMinutes > nextStart) {
      return {
        date: nextDate,
        start: nextStart,
        duration: currentEndMinutes - nextStart,
      };
    }
    if (nextStart >= SAME_DAY_END_MINUTES) return null;
    const maxSameDay = SAME_DAY_END_MINUTES - nextStart;
    const sameDay = Math.min(
      maxSameDay,
      Math.max(GRID_STEP_MINUTES, Math.min(DEFAULT_VISIT_MINUTES, SAME_DAY_END_MINUTES - nextStart)),
    );
    return {
      date: nextDate,
      start: nextStart,
      duration: sameDay,
    };
  }

  const maxSpan = (APPOINTMENT_MAX_EXTRA_DAYS + 1) * MINUTES_PER_DAY - 1 - nextStart;
  return {
    date: nextDate,
    start: nextStart,
    duration: Math.max(1, Math.min(draft.duration, maxSpan)),
  };
}

export function draftDurationForEndTime(
  draft: Pick<DraftVisit, "date" | "start" | "duration">,
  timeEnd: string,
): { duration: number; problem: null } | { duration: null; problem: "end_before_start" } | null {
  const endMinutes = timeToMinutes(timeEnd);
  if (endMinutes === null || endMinutes < 0 || endMinutes >= MINUTES_PER_DAY) return null;
  const span = draftSpan(draft);
  if (span.end_date) {
    const result = draftDurationForEnd(draft, span.end_date, timeEnd);
    return result.problem === null ? result : { duration: null, problem: "end_before_start" };
  }
  if (endMinutes <= draft.start) {
    return { duration: null, problem: "end_before_start" };
  }
  return { duration: endMinutes - draft.start, problem: null };
}

export function draftConflicts(
  drafts: readonly DraftVisit[],
  busy: readonly BusySlot[],
): Map<string, Set<"patient" | "doctor" | "interpreter">> {
  const result = new Map<string, Set<"patient" | "doctor" | "interpreter">>();
  const mark = (key: string, scope: "patient" | "doctor" | "interpreter") => {
    const current = result.get(key) ?? new Set();
    current.add(scope);
    result.set(key, current);
  };
  const spans = drafts.map(draftSpan);
  const draftDoctors = drafts.map(draftDoctorIds);
  const draftDoctorIdSets = draftDoctors.map((ids) => new Set(ids));
  drafts.forEach((a, index) => {
    const aSpan = spans[index];
    const aDoctorIds = draftDoctors[index];
    const aDoctorIdSet = draftDoctorIdSets[index];
    for (let other = index + 1; other < drafts.length; other += 1) {
      const b = drafts[other];
      if (!appointmentSpansOverlap(aSpan, spans[other])) continue;
      if (!a.allDay && !b.allDay) for (const draft of [a, b]) mark(draft.key, "patient");
      const bDoctorIdSet = draftDoctorIdSets[other];
      if (aDoctorIds.some((id) => bDoctorIdSet.has(id))) {
        mark(a.key, "doctor");
        mark(b.key, "doctor");
      }
      if (a.interpreterId && a.interpreterId === b.interpreterId) {
        mark(a.key, "interpreter");
        mark(b.key, "interpreter");
      }
    }
    for (const slot of busy) {
      if (!appointmentSpansOverlap(aSpan, slot)) continue;
      if (slot.scopes.includes("patient") && !a.allDay) mark(a.key, "patient");
      if (
        slot.scopes.includes("doctor") &&
        busySlotDoctorIds(slot).some((id) => aDoctorIdSet.has(id))
      ) {
        mark(a.key, "doctor");
      }
      if (
        slot.scopes.includes("interpreter") &&
        a.interpreterId &&
        slot.interpreter_id === a.interpreterId
      ) {
        mark(a.key, "interpreter");
      }
    }
  });
  return result;
}

export function batchPayload(drafts: readonly DraftVisit[], dryRun: boolean) {
  return {
    dry_run: dryRun,
    items: drafts.map((draft) => {
      const span = draftSpan(draft);
      const additionalDoctors = serializeDraftAdditionalDoctors(draft);
      return {
        provider_id: draft.doctor.providerId,
        doctor_id: draft.doctor.doctorId,
        ...(additionalDoctors.length > 0 ? { additional_doctors: additionalDoctors } : {}),
        title: draft.title.trim(),
        date: span.date,
        end_date: span.end_date,
        ...appointmentCreateTimes(draft.allDay, span.time_start, span.time_end),
        interpreter_needed: draft.interpreterNeeded ? true : null,
        interpreter_id: draft.interpreterNeeded && draft.interpreterId ? draft.interpreterId : null,
        patient_plan_text: draft.patientPlanText.trim() || null,
        patient_preparation_note: draft.patientPreparationNote.trim() || null,
        location: draft.doctor.providerName,
      };
    }),
  };
}

export type SavedVisitDraft = {
  id: string;
  provider_id: string;
  provider_name: string;
  doctor_id: string | null;
  doctor_name: string | null;
  additional_doctors?: AppointmentAdditionalDoctor[];
  title: string;
  date: string;
  end_date?: string | null;
  time_start: string | null;
  time_end: string | null;
  all_day?: boolean;
  interpreter_needed: boolean;
  interpreter_id: string | null;
  interpreter_name?: string | null;
  patient_plan_text?: string | null;
  patient_preparation_note?: string | null;
};

export function savedDraftInterpreterNames(
  saved: readonly SavedVisitDraft[],
): Record<string, string> {
  const names: Record<string, string> = {};
  for (const item of saved) {
    if (item.interpreter_id && item.interpreter_name) {
      names[item.interpreter_id] = item.interpreter_name;
    }
  }
  return names;
}

export function draftsFromSaved(saved: readonly SavedVisitDraft[]): DraftVisit[] {
  return saved.flatMap((item) => {
    const allDay = item.all_day === true;
    const start = allDay ? 0 : timeToMinutes(item.time_start);
    if (start === null || !parseDateKey(item.date)) return [];
    const endDate = normalizeAppointmentEndDate(item.date, item.end_date);
    if (endDate && (!parseDateKey(endDate) || appointmentEndDateProblem(item.date, endDate))) return [];
    const duration = allDay
      ? allDayDraftDuration(item.date, endDate)
      : appointmentDurationMinutes({
          date: item.date,
          end_date: endDate,
          time_start: item.time_start,
          time_end: item.time_end,
        });
    if (duration === null || !(duration > 0)) return [];
    const additionalDoctors: PlanningDoctor[] = (item.additional_doctors ?? [])
      .filter((extra) => extra.provider_id && extra.doctor_id && extra.doctor_id !== item.doctor_id)
      .map((extra) => ({
        providerId: extra.provider_id,
        providerName: extra.provider_name,
        doctorId: extra.doctor_id,
        doctorName: extra.doctor_name,
      }));
    return [
      {
        key: `saved-${item.id}`,
        doctor: {
          providerId: item.provider_id,
          providerName: item.provider_name,
          doctorId: item.doctor_id,
          doctorName: item.doctor_name,
        },
        ...(additionalDoctors.length > 0 ? { additionalDoctors } : {}),
        date: item.date,
        start,
        duration,
        title: item.title,
        interpreterNeeded: item.interpreter_needed,
        interpreterId: item.interpreter_id ?? "",
        patientPlanText: item.patient_plan_text ?? "",
        patientPreparationNote: item.patient_preparation_note ?? "",
        ...(allDay ? { allDay } : {}),
      },
    ];
  });
}

export function draftSavePayload(drafts: readonly DraftVisit[]) {
  return {
    items: batchPayload(drafts, false).items.map((item) => ({
      provider_id: item.provider_id,
      doctor_id: item.doctor_id,
      ...(item.additional_doctors ? { additional_doctors: item.additional_doctors } : {}),
      title: item.title,
      date: item.date,
      time_start: item.time_start,
      end_date: item.end_date,
      time_end: item.time_end,
      ...("all_day" in item ? { all_day: item.all_day } : {}),
      interpreter_needed: item.interpreter_needed === true,
      interpreter_id: item.interpreter_id,
      patient_plan_text: item.patient_plan_text,
      patient_preparation_note: item.patient_preparation_note,
    })),
  };
}

const SCOPE_TEXT = {
  ru: { patient: "пациент", doctor: "врач", interpreter: "переводчик" },
  de: { patient: "Patient", doctor: "Arzt", interpreter: "Dolmetscher" },
} as const;

export function scopesLabel(scopes: Iterable<string>, lang: string) {
  const texts = lang === "de" ? SCOPE_TEXT.de : SCOPE_TEXT.ru;
  return [...scopes]
    .map((scope) => texts[scope as keyof typeof texts] ?? scope)
    .join(", ");
}

export function batchFailureText(failure: BatchFailure, lang: string): string {
  const de = lang === "de";
  if (failure.code === "batch_overlap") {
    return de
      ? `Überschneidet sich mit einem anderen Termin dieses Plans (${scopesLabel(failure.scopes ?? ["patient"], lang)})`
      : `Пересекается с другим приёмом плана (${scopesLabel(failure.scopes ?? ["patient"], lang)})`;
  }
  if (failure.code === "conflict") {
    const scopes: string[] = [];
    if (failure.conflicts?.patient_conflict_count) scopes.push("patient");
    if (failure.conflicts?.doctor_conflict_count) scopes.push("doctor");
    if (failure.conflicts?.interpreter_conflict_count) scopes.push("interpreter");
    const who = scopes.length ? scopesLabel(scopes, lang) : de ? "Termin" : "запись";
    return de ? `Zeit bereits belegt (${who})` : `Время уже занято (${who})`;
  }
  if (failure.code === "busy_retry") {
    return de
      ? "Der Kalender wird gerade geändert, bitte erneut versuchen"
      : "Календарь сейчас меняется, попробуйте ещё раз";
  }
  return de
    ? "Arzt, Klinik oder Dolmetscher können nicht gebucht werden"
    : "Врача, клинику или переводчика нельзя записать";
}

export type PlannerDraftStore = Pick<Storage, "getItem" | "setItem" | "removeItem">;

export const STORED_DRAFT_MAX_AGE_MS = 30 * 24 * 60 * 60 * 1000;

export function plannerDraftStorageKey(orderId: string, userId: string | null) {
  return `gmed:secure:${userId ?? "anon"}:v1:visit-plan:${orderId}`;
}

function isStoredPlanningDoctor(value: unknown): value is PlanningDoctor {
  if (!value || typeof value !== "object") return false;
  const doctor = value as Record<string, unknown>;
  return (
    typeof doctor.providerId === "string" &&
    typeof doctor.providerName === "string" &&
    (doctor.doctorId === null || typeof doctor.doctorId === "string") &&
    (doctor.doctorName === null || typeof doctor.doctorName === "string")
  );
}

function isStoredDraft(value: unknown): value is DraftVisit {
  if (!value || typeof value !== "object") return false;
  const draft = value as Record<string, unknown>;
  return (
    typeof draft.key === "string" &&
    typeof draft.date === "string" &&
    /^\d{4}-\d{2}-\d{2}$/.test(draft.date) &&
    parseDateKey(draft.date) !== null &&
    typeof draft.start === "number" &&
    draft.start >= 0 &&
    draft.start < MINUTES_PER_DAY &&
    typeof draft.duration === "number" &&
    draft.duration > 0 &&
    draft.start + draft.duration < (APPOINTMENT_MAX_EXTRA_DAYS + 1) * MINUTES_PER_DAY &&
    typeof draft.title === "string" &&
    typeof draft.interpreterNeeded === "boolean" &&
    typeof draft.interpreterId === "string" &&
    typeof draft.patientPlanText === "string" &&
    typeof draft.patientPreparationNote === "string" &&
    (draft.allDay === undefined || typeof draft.allDay === "boolean") &&
    isStoredPlanningDoctor(draft.doctor) &&
    (draft.additionalDoctors === undefined ||
      (Array.isArray(draft.additionalDoctors) &&
        draft.additionalDoctors.every(isStoredPlanningDoctor)))
  );
}

export function readStoredPlannerDrafts(
  store: PlannerDraftStore | null,
  key: string,
  now = Date.now(),
): DraftVisit[] {
  if (!store) return [];
  try {
    const raw = store.getItem(key);
    if (!raw) return [];
    const parsed = JSON.parse(raw) as { savedAt?: unknown; drafts?: unknown } | null;
    const fresh =
      typeof parsed?.savedAt === "number" && now - parsed.savedAt <= STORED_DRAFT_MAX_AGE_MS;
    if (!fresh || !Array.isArray(parsed?.drafts) || !parsed.drafts.every(isStoredDraft)) {
      store.removeItem(key);
      return [];
    }
    return parsed.drafts;
  } catch {
    return [];
  }
}

export function writeStoredPlannerDrafts(
  store: PlannerDraftStore | null,
  key: string,
  drafts: readonly DraftVisit[],
  now = Date.now(),
) {
  if (!store) return;
  try {
    if (drafts.length === 0) store.removeItem(key);
    else store.setItem(key, JSON.stringify({ savedAt: now, drafts }));
  } catch {
    void 0;
  }
}

export function browserPlannerStore(): PlannerDraftStore | null {
  try {
    return typeof window === "undefined" ? null : window.localStorage;
  } catch {
    return null;
  }
}

export function currentPlannerDraftKey(orderId: string) {
  return plannerDraftStorageKey(orderId, getAccessTokenSubject());
}

export function storedPlannerDraftCount(orderId: string) {
  return readStoredPlannerDrafts(browserPlannerStore(), currentPlannerDraftKey(orderId)).length;
}

export function nextDraftNumber(drafts: readonly DraftVisit[]) {
  let max = 0;
  for (const draft of drafts) {
    const match = /^draft-(\d+)$/.exec(draft.key);
    if (match) max = Math.max(max, Number(match[1]));
  }
  return max + 1;
}
