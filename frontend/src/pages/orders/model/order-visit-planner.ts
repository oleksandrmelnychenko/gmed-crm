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

import type { OrderPipelineEstimateService } from "./order-pipeline";
import type { PlanningDoctor } from "./order-planned-appointments";
import { multiDaySpanLabel, shortDayLabel } from "./visit-span-label";

const MINUTES_PER_DAY = 24 * 60;

/**
 * The grid (planning stage 6): 00:00–24:00 in half hours, Europe/Berlin wall
 * clock, one calendar week Monday to Sunday (full 24-hour day).
 */
export const GRID_START_MINUTES = 0;
export const GRID_END_MINUTES = 24 * 60;
/**
 * The latest end of a visit of one day: 23:59, since a visit that reaches
 * 24:00 ends on the next day ({@link isMultiDayDraft}).
 */
export const SAME_DAY_END_MINUTES = Math.min(GRID_END_MINUTES, MINUTES_PER_DAY - 1);
export const GRID_STEP_MINUTES = 30;
export const GRID_DAY_COUNT = 7;
export const DEFAULT_VISIT_MINUTES = 60;
/** Up to eight hours: an operation takes six to eight (owner 2026-11-28). */
export const VISIT_DURATIONS = [30, 45, 60, 90, 120, 180, 240, 360, 480] as const;

/** «90 мин» up to two hours, «3 ч» from three hours on. */
export function visitDurationLabel(minutes: number, de: boolean): string {
  return minutes > 120 && minutes % 60 === 0
    ? `${minutes / 60} ${de ? "Std." : "ч"}`
    : `${minutes} ${de ? "Min." : "мин"}`;
}

/** A visit laid out on the grid, not created yet. */
export type DraftVisit = {
  key: string;
  doctor: PlanningDoctor;
  /** Co-operating doctors participating in the same visit/operation. */
  additionalDoctors?: PlanningDoctor[];
  date: string;
  /** Minutes after midnight. */
  start: number;
  /** Minutes; a duration that runs past midnight ends on a later day. */
  duration: number;
  title: string;
  interpreterNeeded: boolean;
  interpreterId: string;
  /** «Текст для пациента»: the visit's line in the patient's plan (fix 63). */
  patientPlanText: string;
  /** «Примечание» under the day heading of the patient's plan, e.g. «Bitte nicht frühstücken!». */
  patientPreparationNote: string;
  /**
   * «Весь день»: the visit takes its days as a whole, held as 00:00 of the
   * first day to 23:59 of the last; it is sent without times.
   */
  allDay?: boolean;
};

/** All doctors participating in a planned visit: primary first, then additional. */
export function draftAllDoctors(
  draft: Pick<DraftVisit, "doctor" | "additionalDoctors">,
): PlanningDoctor[] {
  return [draft.doctor, ...(draft.additionalDoctors ?? [])];
}

/** Unique non-null doctor IDs participating in a planned visit. */
export function draftDoctorIds(
  draft: Pick<DraftVisit, "doctor" | "additionalDoctors">,
): string[] {
  const ids = new Set<string>();
  for (const doctor of draftAllDoctors(draft)) {
    if (doctor.doctorId) ids.add(doctor.doctorId);
  }
  return [...ids];
}

/** Combined display label for all participating doctors ("Prof. Dr. A, Prof. Dr. B"). */
export function draftDoctorsLabel(
  draft: Pick<DraftVisit, "doctor" | "additionalDoctors">,
): string {
  return draftAllDoctors(draft)
    .map((doctor) => doctor.doctorName ?? doctor.providerName)
    .filter(Boolean)
    .join(", ");
}

/** Deduplicated additional doctors payload for batch create, draft save and update. */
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

/** Taken time the server reports (`GET /orders/{id}/appointments/busy`). */
export type BusySlot = {
  id: string | null;
  /** The first day; a slot that began before the asked days is reported too. */
  date: string;
  /** The last day when it is later than `date`; null or absent for one day. */
  end_date?: string | null;
  time_start: string | null;
  time_end: string | null;
  scopes: Array<"patient" | "doctor" | "interpreter">;
  doctor_id: string | null;
  /** All requested doctor IDs that match this busy slot (primary and co-doctors). */
  doctor_ids?: string[];
  interpreter_id: string | null;
  title: string | null;
  same_order: boolean;
  /** The patient's own visit only: who it is with (older servers leave them out). */
  doctor_name?: string | null;
  provider_name?: string | null;
  /** A stay that takes its days as a whole; it does not hold the patient's hours. */
  all_day?: boolean;
};

/**
 * The patient's all-day visits (a hospital stay, client list 2026-12-10) go
 * above the day instead of filling its hours: the patient's other visits of
 * those days lie inside the stay, as the server allows. What the same visit
 * holds for its doctor or interpreter stays taken time.
 */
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

/** A planned visit as the days and times the shared span helpers read. */
export type DraftSpan = {
  date: string;
  end_date: string | null;
  time_start: string;
  time_end: string;
};

/** The planned visit's first and last day with its times. */
export function draftSpan(draft: Pick<DraftVisit, "date" | "start" | "duration">): DraftSpan {
  const end = appointmentEndFromDuration(draft.date, draft.start, draft.duration);
  return {
    date: draft.date,
    end_date: end.endDate,
    time_start: minutesToTime(draft.start),
    time_end: end.timeEnd,
  };
}

/** Whether the planned visit ends on a later day than it starts. */
export function isMultiDayDraft(draft: Pick<DraftVisit, "start" | "duration">): boolean {
  return draft.start + draft.duration >= MINUTES_PER_DAY;
}

/** A visit's part on one day of the grid. */
export type GridSegment = {
  /**
   * Minutes of the day, cut to the visible hours; for an `edge` part the
   * real minutes, which lie outside them.
   */
  start: number;
  end: number;
  /**
   * The part lies wholly outside the visible hours (an evening start, a
   * morning end): a marker at that edge of the day column.
   */
  edge: "top" | "bottom" | null;
  startsHere: boolean;
  endsHere: boolean;
};

/**
 * Where a visit shows in a day column: its part of that day cut to
 * 07:00–24:00. A visit of several days whose part lies outside those hours
 * (a morning that ends before 07:00) still shows, as an edge marker; a visit
 * of one day outside them is off the grid.
 */
export function gridDaySegment(item: AppointmentSpanSource, day: string): GridSegment | null {
  const segment = appointmentDaySegment(item, day);
  if (!segment) return null;
  const start = Math.max(segment.start, GRID_START_MINUTES);
  const end = Math.min(segment.end, GRID_END_MINUTES);
  if (end > start) return { ...segment, start, end, edge: null };
  if (!isMultiDayAppointment(item)) return null;
  return { ...segment, edge: segment.start >= GRID_END_MINUTES ? "bottom" : "top" };
}

/** «до 06:00» (or «с …» at the bottom edge of a shorter grid): what an edge marker says. */
export function edgeMarkerLabel(segment: GridSegment, lang: string): string {
  const de = lang === "de";
  return segment.edge === "bottom"
    ? `${de ? "ab" : "с"} ${minutesToTime(segment.start)}`
    : `${de ? "bis" : "до"} ${minutesToTime(segment.end)}`;
}

/** «10:00–11:00»; «01.12 20:00 – 02.12 10:00» for taken time that ends on a later day. */
export function busySpanLabel(slot: BusySlot): string {
  return multiDaySpanLabel(slot) ?? `${slot.time_start ?? ""}–${slot.time_end ?? ""}`;
}

/** «10:00–11:00» of a planned visit; with both days when it ends on a later one. */
export function draftSpanLabel(draft: Pick<DraftVisit, "date" | "start" | "duration">): string {
  const span = draftSpan(draft);
  return multiDaySpanLabel(span) ?? `${span.time_start}–${span.time_end}`;
}

/** Matches the server's `MAX_BUSY_RANGE_DAYS` cap on `GET /orders/{id}/appointments/busy`. */
export const MAX_BUSY_WINDOW_DAYS = 31;

/**
 * The last day taken time is asked for: the grid's Sunday, or later when a
 * planned visit of the week runs past it.
 */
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

/**
 * Covers the visible week plus every unsaved draft's full multi-day span in
 * one or more server-bounded windows (<= `maxRangeDays` days each). Keeps the
 * common single-month case to one request while avoiding HTTP 422 when browsing
 * >31 days away from a draft or placing a 32–60-day stay.
 */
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

  // First merge overlapping/contiguous intervals without losing multi-day spans.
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
      // Overlaps prev, but merging would exceed cap: extend prev up to cap and push remainder.
      const cappedEnd = addDaysToDateKey(prev.from, cap);
      if (cappedEnd > prev.to) prev.to = cappedEnd;
      if (candidateTo > prev.to) {
        merged.push({ from: addDaysToDateKey(prev.to, 1), to: candidateTo });
      }
    } else {
      merged.push({ ...interval });
    }
  }

  // Slice any single interval that still exceeds `cap` (e.g., a 35–60 day stay).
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

/** Deduplicates busy slots fetched across adjacent/sliced date windows. */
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

/** «08:00 Check up-Kardiologie (Hölzenbein)»: the patient's existing visit, named. */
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

/**
 * What each planned visit clashes with, named: the patient's existing visit,
 * a doctor's or interpreter's other booking, or another visit of the plan.
 */
export function draftConflictDetails(
  drafts: readonly DraftVisit[],
  busy: readonly BusySlot[],
): Map<string, ConflictDetail[]> {
  const result = new Map<string, ConflictDetail[]>();
  const push = (key: string, detail: ConflictDetail) => {
    result.set(key, [...(result.get(key) ?? []), detail]);
  };
  const spans = drafts.map(draftSpan);
  drafts.forEach((draft, index) => {
    const span = spans[index];
    const doctorIds = draftDoctorIds(draft);
    for (const slot of busy) {
      if (!appointmentSpansOverlap(span, slot)) continue;
      if (slot.scopes.includes("patient") && !draft.allDay) push(draft.key, { kind: "existing", slot });
      else if (
        slot.scopes.includes("doctor") &&
        busySlotDoctorIds(slot).some((id) => doctorIds.includes(id))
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
      const otherDoctorIds = draftDoctorIds(other);
      const scopes: Array<"patient" | "doctor" | "interpreter"> =
        draft.allDay || other.allDay ? [] : ["patient"];
      if (doctorIds.some((id) => otherDoctorIds.includes(id))) scopes.push("doctor");
      if (draft.interpreterId && draft.interpreterId === other.interpreterId) scopes.push("interpreter");
      if (scopes.length > 0) push(draft.key, { kind: "plan", other, scopes });
    });
  });
  return result;
}

/** One line per clash, in the planner's words. */
export function conflictDetailText(detail: ConflictDetail, lang: string): string {
  const de = lang === "de";
  const range = busySpanLabel;
  // A planned visit of several days is named with its first day.
  const planStart = (other: DraftVisit) =>
    isMultiDayDraft(other)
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

/**
 * The patient's existing visit a new visit at this time would overlap, if
 * any: the doctor picker names it before anything is placed.
 */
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

/** Half-hour slots the patient's own visits take: no new visit is offered there. */
export function patientTakenSlotStarts(date: string, busy: readonly BusySlot[]): Set<number> {
  return coveredSlotStarts(
    date,
    busy.filter((slot) => slot.scopes.includes("patient")),
    [],
  );
}

/**
 * Side-by-side lanes for cards that overlap in one day column, so a new
 * visit never hides an existing one: each card gets its lane and the number
 * of lanes of its overlapping group.
 */
export function layoutLanes(
  items: ReadonlyArray<{ id: string; start: number; end: number }>,
): Map<string, { lane: number; lanes: number }> {
  // Stable by start: earlier-listed cards (existing visits) keep the left lanes.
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

/** One refusal of `POST /orders/{id}/appointments/batch`, by item index. */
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

/** "HH:MM" (or "HH:MM:SS") to minutes; null for an empty value. */
export function timeToMinutes(value: string | null | undefined): number | null {
  if (!value) return null;
  const [hours, minutes] = value.split(":").map(Number);
  if (!Number.isFinite(hours) || !Number.isFinite(minutes)) return null;
  return hours * 60 + minutes;
}

/** The Monday-to-Sunday week that holds `day`. */
export function gridDays(day: string): string[] {
  const monday = startOfIsoWeekKey(day);
  return Array.from({ length: GRID_DAY_COUNT }, (_, index) => addDaysToDateKey(monday, index));
}

/** «09.11 – 15.11.2026»: the grid's days, short (DD.MM.YYYY at the end). */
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

/**
 * Half-hour slots of a day that a card covers (taken time or a planned
 * visit): the «+ приём» hover hint is not drawn there, so it never shows
 * through a card.
 */
export function coveredSlotStarts(
  date: string,
  busy: readonly BusySlot[],
  drafts: readonly DraftVisit[],
): Set<number> {
  // Each visit's part of this day: one that began earlier takes the morning,
  // one that ends later the evening, a day in between all of it.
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

/** A work type of the order's estimate, as the pipeline names it. */
export type PlannerWorkType = {
  id: string;
  name_de: string;
  name_ru: string;
  duration_hours?: number | null;
  specialization_code?: string | null;
  specialization_de: string;
  specialization_ru: string;
};

/** Minimal appointment facts used to detect which estimate items are already planned. */
export type PlannerEstimateAppointment = {
  id: string;
  title: string;
  appointment_type: string;
  status: string;
  provider_id?: string | null;
  doctor_id?: string | null;
  is_blocked?: boolean;
};

/** One high-priority item from the order's estimate to plan on the calendar. */
export type PlannerEstimateItem = {
  key: string;
  kind: "work_type" | "service";
  /** Visit title placed into the appointment (German canonical for catalog work types). */
  visitTitle: string;
  /** Staff-facing label in the UI language. */
  label: string;
  /** Subtle hint (specialization or clinic/doctor). */
  subtitle: string | null;
  /** Normalized title aliases used to match existing visits and drafts. */
  matchTitles: string[];
  /** Suggested visit length in minutes (from catalog `duration_hours`). */
  durationMinutes: number | null;
  /** Preferred specialization code for the doctor picker, when known. */
  specializationCode: string | null;
  /** Concrete doctor/provider from `order_leistungen`, when bound in the estimate. */
  doctor: PlanningDoctor | null;
  /** Linked appointment id when an estimate line was created from a visit. */
  linkedAppointmentId: string | null;
  /** `pending` = still needs to be scheduled (high priority). */
  state: "pending" | "draft" | "scheduled";
  /** Count of matching active visits + drafts. */
  plannedCount: number;
};

const MAX_AUTO_ESTIMATE_MINUTES = 480;

function normalizeEstimateText(value: string | null | undefined): string {
  return (value ?? "").trim().toLowerCase().replace(/\s+/g, " ");
}

function titleMatchesAliases(title: string | null | undefined, aliases: readonly string[]): boolean {
  const normalized = normalizeEstimateText(title);
  if (!normalized) return false;
  return aliases.some(
    (alias) =>
      alias === normalized ||
      (alias.length >= 6 && normalized.includes(alias)) ||
      (normalized.length >= 6 && alias.includes(normalized)),
  );
}

/** Converts catalog `duration_hours` into a sane single-day default duration in minutes. */
export function estimateDurationMinutes(hours: number | null | undefined): number | null {
  if (typeof hours !== "number" || !Number.isFinite(hours) || hours <= 0) return null;
  return Math.max(GRID_STEP_MINUTES, Math.min(Math.round(hours * 60), MAX_AUTO_ESTIMATE_MINUTES));
}

/** Clamps a suggested single-day visit duration so it fits cleanly within the day. */
export function clampDraftDuration(start: number, durationMinutes: number): number {
  const maxSameDay = Math.max(1, SAME_DAY_END_MINUTES - start);
  return Math.max(Math.min(GRID_STEP_MINUTES, maxSameDay), Math.min(durationMinutes, maxSameDay));
}

/**
 * Combines the order's medical work types and medical `order_leistungen` lines
 * into a prioritized planning queue: unscheduled (`pending`) items first, then
 * items currently in drafts on the grid (`draft`), then already scheduled (`scheduled`).
 */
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
    const serviceDoctor: PlanningDoctor = {
      providerId: service.provider_id,
      providerName: service.provider_name,
      doctorId: service.doctor_id,
      doctorName: service.doctor_name,
      ...(service.doctor_specialty ? { specialty: service.doctor_specialty } : {}),
    };
    const duplicateWorkType = raw.find(
      (existing) =>
        existing.kind === "work_type" && titleMatchesAliases(description, existing.matchTitles),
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
      matchTitles: [normalizeEstimateText(description)].filter(Boolean),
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

  // Pass 1: exact source_medical_appointment_id linkage.
  for (const item of raw) {
    if (!item.linkedAppointmentId) continue;
    const match = activeAppointments.find((a) => a.id === item.linkedAppointmentId);
    if (match) {
      bump(scheduledCounts, item.key);
      claimedAppointments.add(match.id);
    }
  }

  // Pass 2: title match against appointments and drafts.
  for (const item of raw) {
    for (const appointment of activeAppointments) {
      if (claimedAppointments.has(appointment.id)) continue;
      if (titleMatchesAliases(appointment.title, item.matchTitles)) {
        bump(scheduledCounts, item.key);
        claimedAppointments.add(appointment.id);
      }
    }
    for (const draft of drafts) {
      if (claimedDrafts.has(draft.key)) continue;
      if (titleMatchesAliases(draft.title, item.matchTitles)) {
        bump(draftCounts, item.key);
        claimedDrafts.add(draft.key);
      }
    }
  }

  // Pass 3: doctor/provider fallback for commercial medical estimate lines without title match yet.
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

/** Finds the estimate item key matching a draft's current title, or `""` when off-estimate. */
export function matchDraftEstimateKey(
  draft: Pick<DraftVisit, "title" | "doctor">,
  estimateItems: readonly PlannerEstimateItem[],
): string {
  const byTitle = estimateItems.find((item) => titleMatchesAliases(draft.title, item.matchTitles));
  return byTitle?.key ?? "";
}

/**
 * Orders doctors for «Какой врач?» when placing a selected estimate item:
 * bound estimate doctor/provider first, then matching specialty, then others.
 */
export function sortDoctorsForEstimateItem(
  doctors: readonly PlanningDoctor[],
  estimateItem: PlannerEstimateItem | null,
): Array<{ doctor: PlanningDoctor; fromEstimate: boolean }> {
  if (!estimateItem) {
    return doctors.map((doctor) => ({ doctor, fromEstimate: false }));
  }

  const pool = [...doctors];
  if (
    estimateItem.doctor &&
    !pool.some((doctor) => doctorKeyOf(doctor) === doctorKeyOf(estimateItem.doctor!))
  ) {
    pool.unshift(estimateItem.doctor);
  }

  const specHints = [estimateItem.specializationCode, estimateItem.subtitle]
    .map(normalizeEstimateText)
    .filter((value) => value.length >= 4);

  const score = (doctor: PlanningDoctor): number => {
    if (estimateItem.doctor) {
      if (doctorKeyOf(doctor) === doctorKeyOf(estimateItem.doctor)) return 0;
      if (doctor.providerId === estimateItem.doctor.providerId) return 1;
    }
    const docSpec = normalizeEstimateText(doctor.specialty);
    if (
      docSpec &&
      specHints.some((hint) => docSpec.includes(hint) || hint.includes(docSpec))
    ) {
      return 2;
    }
    return 3;
  };

  return pool
    .map((doctor, index) => ({ doctor, index, rank: score(doctor) }))
    .sort((a, b) => a.rank - b.rank || a.index - b.index)
    .map(({ doctor, rank }) => ({ doctor, fromEstimate: rank < 3 }));
}

/** A visit placed at a slot ends the same day (by 23:59) at the latest. */
export function newDraft(
  key: string,
  doctor: PlanningDoctor,
  date: string,
  start: number,
  estimateItem?: Pick<PlannerEstimateItem, "visitTitle" | "durationMinutes"> | null,
): DraftVisit {
  const targetDuration = estimateItem?.durationMinutes ?? DEFAULT_VISIT_MINUTES;
  return {
    key,
    doctor,
    date,
    start,
    duration: clampDraftDuration(start, targetDuration),
    // Never the doctor's name: the patient's portal shows the title of a
    // visit still ahead, and names the doctor only once it took place.
    title: estimateItem?.visitTitle?.trim() || doctor.specialty?.trim() || doctor.providerName,
    interpreterNeeded: false,
    interpreterId: "",
    patientPlanText: "",
    patientPreparationNote: "",
  };
}

export type DraftEndProblem = "end_before_start" | "span_too_long";

/** An all-day visit's length: 00:00 of its first day to 23:59 of its last. */
export function allDayDraftDuration(date: string, endDate: string | null | undefined): number {
  const extraDays = endDate && endDate > date ? daysBetweenDateKeys(date, endDate) : 0;
  return extraDays * MINUTES_PER_DAY + MINUTES_PER_DAY - 1;
}

/**
 * The «Весь день» mark set or cleared in the grid's editor. Marked, the visit
 * keeps its days and loses its times; cleared, it gets `timed` (its stored
 * times on the same day) or 09:00 for an hour, still ending on its last day.
 */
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

/** A new last day of an all-day visit; empty or the first day is a stay of one day. */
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

/**
 * The duration a planned visit gets from an entered end («Дата окончания»
 * and «Конец»). An empty end date, or the first day itself, is a visit of one
 * day: it keeps its duration, and one that ran overnight goes back to an
 * hour. An end date before the start or more than 60 days after it is not
 * accepted.
 */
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
  // Without an entered time the visit ends at the time of day it ended before.
  const end = timeToMinutes(timeEnd) ?? (draft.start + draft.duration) % MINUTES_PER_DAY;
  return {
    duration: daysBetweenDateKeys(draft.date, endDate) * MINUTES_PER_DAY + end - draft.start,
    problem: null,
  };
}

/**
 * Updates the visit's start date/time from the editor.
 * - Single-day visit: keeps its duration (clamped within the day so changing the
 *   start time never turns a same-day visit into an overnight stay by surprise).
 * - Multi-day visit: keeps the visible end date & time fixed while the new start
 *   stays within 60 days before it; moving the start past the old end (or more
 *   than 60 days before it) shifts the whole span preserving its duration.
 */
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

/**
 * Updates duration when editing «Время завершения» directly.
 * Works both for single-day visits (must end after start) and multi-day visits
 * (any end time on the end day is valid).
 */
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

/**
 * Who would be in two places, seen on the client before the server's dry
 * run: the patient for any two overlapping drafts, plus the doctor or the
 * interpreter they share; and the taken time the server reported.
 */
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
  drafts.forEach((a, index) => {
    const aSpan = spans[index];
    const aDoctorIds = draftDoctorIds(a);
    for (let other = index + 1; other < drafts.length; other += 1) {
      const b = drafts[other];
      if (!appointmentSpansOverlap(aSpan, spans[other])) continue;
      // An all-day visit is the frame of the patient's other visits, as on the server.
      if (!a.allDay && !b.allDay) for (const draft of [a, b]) mark(draft.key, "patient");
      const bDoctorIds = draftDoctorIds(b);
      if (aDoctorIds.some((id) => bDoctorIds.includes(id))) {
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
        busySlotDoctorIds(slot).some((id) => aDoctorIds.includes(id))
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

/** The body of `POST /orders/{id}/appointments/batch`. */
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
        // Null for a visit that ends on its first day; with a later day the
        // end time may lie before the start time.
        end_date: span.end_date,
        // «Весь день» goes without times, as the appointment form sends it.
        ...appointmentCreateTimes(draft.allDay, span.time_start, span.time_end),
        // An unticked box leaves the visit to the order's planning (null), as
        // the appointment form does; only a tick is the visit's own answer.
        interpreter_needed: draft.interpreterNeeded ? true : null,
        interpreter_id: draft.interpreterNeeded && draft.interpreterId ? draft.interpreterId : null,
        patient_plan_text: draft.patientPlanText.trim() || null,
        patient_preparation_note: draft.patientPreparationNote.trim() || null,
        // The appointment form fills the place from the provider the same way.
        location: draft.doctor.providerName,
      };
    }),
  };
}

/** A saved grid draft line (`GET /orders/{id}/visit-drafts`). */
export type SavedVisitDraft = {
  id: string;
  provider_id: string;
  provider_name: string;
  doctor_id: string | null;
  doctor_name: string | null;
  additional_doctors?: AppointmentAdditionalDoctor[];
  title: string;
  date: string;
  /** The last day when it is later than `date`; null or absent for one day. */
  end_date?: string | null;
  /** Null for an all-day line. */
  time_start: string | null;
  time_end: string | null;
  all_day?: boolean;
  interpreter_needed: boolean;
  interpreter_id: string | null;
  /** The name of `interpreter_id`, also of one the viewer's own list leaves out. */
  interpreter_name?: string | null;
  patient_plan_text?: string | null;
  patient_preparation_note?: string | null;
};

/**
 * The interpreters the saved draft names, by id. A planner's list leaves out
 * a CEO who laid themselves into the draft; the draft keeps that booking, so
 * the grid still has to show whose it is.
 */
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

/** The saved draft back on the grid; a line whose times cannot be read is left out. */
export function draftsFromSaved(saved: readonly SavedVisitDraft[]): DraftVisit[] {
  return saved.flatMap((item) => {
    const allDay = item.all_day === true;
    const start = allDay ? 0 : timeToMinutes(item.time_start);
    if (start === null || !parseDateKey(item.date)) return [];
    const endDate = normalizeAppointmentEndDate(item.date, item.end_date);
    if (endDate && (!parseDateKey(endDate) || appointmentEndDateProblem(item.date, endDate))) return [];
    // From the start to the end across the days: an end time before the
    // start is a duration only with a later end day.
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

/** The body of `POST /orders/{id}/visit-drafts`: the grid as it stands. */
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

/** A server refusal in the planner's words; the raw English message is not shown. */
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
  // The server's own text stays in the tooltip; the line is translated.
  return de
    ? "Arzt, Klinik oder Dolmetscher können nicht gebucht werden"
    : "Врача, клинику или переводчика нельзя записать";
}

/** The browser storage the unsaved grid is kept in (a test passes a map). */
export type PlannerDraftStore = Pick<Storage, "getItem" | "setItem" | "removeItem">;

/** Unsaved grid visits older than this are not brought back. */
export const STORED_DRAFT_MAX_AGE_MS = 30 * 24 * 60 * 60 * 1000;

/**
 * Per viewer and order, under the `gmed:secure:` prefix that sign-out wipes:
 * a patient order's grid not created yet survives a view switch, another
 * section and a reload (owner bug 77: the planned visits «disappeared»).
 */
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
    // A real calendar day: the end day of an overnight visit is counted from it.
    parseDateKey(draft.date) !== null &&
    typeof draft.start === "number" &&
    draft.start >= 0 &&
    draft.start < MINUTES_PER_DAY &&
    typeof draft.duration === "number" &&
    draft.duration > 0 &&
    // The longest visit ends within 60 days after its first day.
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

/** The kept grid; nothing when storage is off, the entry is stale or unreadable. */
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

/** Keeps the grid as it stands; an empty grid removes the entry. */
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
    // Storage full or blocked: the grid still works, it is just not kept.
  }
}

/** The browser's localStorage, or nothing where it is blocked. */
export function browserPlannerStore(): PlannerDraftStore | null {
  try {
    return typeof window === "undefined" ? null : window.localStorage;
  } catch {
    return null;
  }
}

/** This viewer's key for the order's unsaved grid. */
export function currentPlannerDraftKey(orderId: string) {
  return plannerDraftStorageKey(orderId, getAccessTokenSubject());
}

/** How many grid visits of the order wait for «Создать все приёмы». */
export function storedPlannerDraftCount(orderId: string) {
  return readStoredPlannerDrafts(browserPlannerStore(), currentPlannerDraftKey(orderId)).length;
}

/** The next free `draft-N` number after restored visits. */
export function nextDraftNumber(drafts: readonly DraftVisit[]) {
  let max = 0;
  for (const draft of drafts) {
    const match = /^draft-(\d+)$/.exec(draft.key);
    if (match) max = Math.max(max, Number(match[1]));
  }
  return max + 1;
}
