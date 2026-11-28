import { getAccessTokenSubject } from "@/lib/api";
import { addDaysToDateKey, startOfIsoWeekKey } from "@/lib/app-time-zone";

import type { PlanningDoctor } from "./order-planned-appointments";

/**
 * The grid (planning stage 6): 07:00–20:00 in half hours, Europe/Berlin wall
 * clock, one calendar week Monday to Sunday (owner 2026-11-28).
 */
export const GRID_START_MINUTES = 7 * 60;
export const GRID_END_MINUTES = 20 * 60;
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
  date: string;
  /** Minutes after midnight. */
  start: number;
  duration: number;
  title: string;
  interpreterNeeded: boolean;
  interpreterId: string;
  /** «Текст для пациента»: the visit's line in the patient's plan (fix 63). */
  patientPlanText: string;
  /** «Примечание» under the day heading of the patient's plan, e.g. «Bitte nicht frühstücken!». */
  patientPreparationNote: string;
};

/** Taken time the server reports (`GET /orders/{id}/appointments/busy`). */
export type BusySlot = {
  id: string | null;
  date: string;
  time_start: string | null;
  time_end: string | null;
  scopes: Array<"patient" | "doctor" | "interpreter">;
  doctor_id: string | null;
  interpreter_id: string | null;
  title: string | null;
  same_order: boolean;
  /** The patient's own visit only: who it is with (older servers leave them out). */
  doctor_name?: string | null;
  provider_name?: string | null;
};

/** Start and end in minutes; a visit without times blocks the whole day. */
export function busyRange(slot: BusySlot): [number, number] {
  return [timeToMinutes(slot.time_start) ?? 0, timeToMinutes(slot.time_end) ?? 24 * 60];
}

/** «08:00 Check up-Kardiologie (Hölzenbein)»: the patient's existing visit, named. */
export function existingVisitLabel(slot: BusySlot) {
  const who = slot.doctor_name || slot.provider_name;
  return [slot.time_start ?? "", slot.title ?? "", who ? `(${who})` : ""].filter(Boolean).join(" ");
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
  for (const draft of drafts) {
    const end = draft.start + draft.duration;
    for (const slot of busy) {
      if (slot.date !== draft.date) continue;
      const [start, stop] = busyRange(slot);
      if (!(draft.start < stop && start < end)) continue;
      if (slot.scopes.includes("patient")) push(draft.key, { kind: "existing", slot });
      else if (slot.scopes.includes("doctor") && slot.doctor_id && slot.doctor_id === draft.doctor.doctorId) {
        push(draft.key, { kind: "doctor_busy", slot });
      } else if (
        slot.scopes.includes("interpreter") &&
        draft.interpreterId &&
        slot.interpreter_id === draft.interpreterId
      ) {
        push(draft.key, { kind: "interpreter_busy", slot });
      }
    }
    for (const other of drafts) {
      if (other.key === draft.key || other.date !== draft.date) continue;
      if (!(draft.start < other.start + other.duration && other.start < end)) continue;
      const scopes: Array<"patient" | "doctor" | "interpreter"> = ["patient"];
      if (draft.doctor.doctorId && draft.doctor.doctorId === other.doctor.doctorId) scopes.push("doctor");
      if (draft.interpreterId && draft.interpreterId === other.interpreterId) scopes.push("interpreter");
      push(draft.key, { kind: "plan", other, scopes });
    }
  }
  return result;
}

/** One line per clash, in the planner's words. */
export function conflictDetailText(detail: ConflictDetail, lang: string): string {
  const de = lang === "de";
  const range = (slot: BusySlot) => `${slot.time_start ?? ""}–${slot.time_end ?? ""}`;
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
      const who = detail.other.doctor.doctorName ?? detail.other.doctor.providerName;
      return de
        ? `überschneidet sich mit ${minutesToTime(detail.other.start)} ${who} im Plan`
        : `пересекается с ${minutesToTime(detail.other.start)} ${who} в плане`;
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
  return (
    busy.find((slot) => {
      if (slot.date !== date || !slot.scopes.includes("patient")) return false;
      const [from, to] = busyRange(slot);
      return start < to && from < start + duration;
    }) ?? null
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
  const ranges: Array<[number, number]> = [
    ...busy
      .filter((slot) => slot.date === date)
      .map((slot): [number, number] => [
        timeToMinutes(slot.time_start) ?? 0,
        timeToMinutes(slot.time_end) ?? 24 * 60,
      ]),
    ...drafts
      .filter((draft) => draft.date === date)
      .map((draft): [number, number] => [draft.start, draft.start + draft.duration]),
  ];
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

/** A visit placed at a slot ends by 20:00 at the latest. */
export function newDraft(
  key: string,
  doctor: PlanningDoctor,
  date: string,
  start: number,
): DraftVisit {
  return {
    key,
    doctor,
    date,
    start,
    duration: Math.min(DEFAULT_VISIT_MINUTES, GRID_END_MINUTES - start),
    title: doctor.doctorName ?? doctor.providerName,
    interpreterNeeded: false,
    interpreterId: "",
    patientPlanText: "",
    patientPreparationNote: "",
  };
}

function rangesOverlap(aStart: number, aEnd: number, bStart: number, bEnd: number) {
  return aStart < bEnd && bStart < aEnd;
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
  drafts.forEach((a, index) => {
    const aEnd = a.start + a.duration;
    for (const b of drafts.slice(index + 1)) {
      if (a.date !== b.date || !rangesOverlap(a.start, aEnd, b.start, b.start + b.duration)) continue;
      for (const draft of [a, b]) mark(draft.key, "patient");
      if (a.doctor.doctorId && a.doctor.doctorId === b.doctor.doctorId) {
        mark(a.key, "doctor");
        mark(b.key, "doctor");
      }
      if (a.interpreterId && a.interpreterId === b.interpreterId) {
        mark(a.key, "interpreter");
        mark(b.key, "interpreter");
      }
    }
    for (const slot of busy) {
      if (slot.date !== a.date) continue;
      const start = timeToMinutes(slot.time_start) ?? 0;
      const end = timeToMinutes(slot.time_end) ?? 24 * 60;
      if (!rangesOverlap(a.start, aEnd, start, end)) continue;
      if (slot.scopes.includes("patient")) mark(a.key, "patient");
      if (slot.scopes.includes("doctor") && slot.doctor_id && slot.doctor_id === a.doctor.doctorId) {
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
    items: drafts.map((draft) => ({
      provider_id: draft.doctor.providerId,
      doctor_id: draft.doctor.doctorId,
      title: draft.title.trim(),
      date: draft.date,
      time_start: minutesToTime(draft.start),
      time_end: minutesToTime(draft.start + draft.duration),
      // An unticked box leaves the visit to the order's planning (null), as
      // the appointment form does; only a tick is the visit's own answer.
      interpreter_needed: draft.interpreterNeeded ? true : null,
      interpreter_id: draft.interpreterNeeded && draft.interpreterId ? draft.interpreterId : null,
      patient_plan_text: draft.patientPlanText.trim() || null,
      patient_preparation_note: draft.patientPreparationNote.trim() || null,
      // The appointment form fills the place from the provider the same way.
      location: draft.doctor.providerName,
    })),
  };
}

/** A saved grid draft line (`GET /orders/{id}/visit-drafts`). */
export type SavedVisitDraft = {
  id: string;
  provider_id: string;
  provider_name: string;
  doctor_id: string | null;
  doctor_name: string | null;
  title: string;
  date: string;
  time_start: string;
  time_end: string;
  interpreter_needed: boolean;
  interpreter_id: string | null;
  patient_plan_text?: string | null;
  patient_preparation_note?: string | null;
};

/** The saved draft back on the grid; a line whose times cannot be read is left out. */
export function draftsFromSaved(saved: readonly SavedVisitDraft[]): DraftVisit[] {
  return saved.flatMap((item) => {
    const start = timeToMinutes(item.time_start);
    const end = timeToMinutes(item.time_end);
    if (start === null || end === null || end <= start) return [];
    return [
      {
        key: `saved-${item.id}`,
        doctor: {
          providerId: item.provider_id,
          providerName: item.provider_name,
          doctorId: item.doctor_id,
          doctorName: item.doctor_name,
        },
        date: item.date,
        start,
        duration: end - start,
        title: item.title,
        interpreterNeeded: item.interpreter_needed,
        interpreterId: item.interpreter_id ?? "",
        patientPlanText: item.patient_plan_text ?? "",
        patientPreparationNote: item.patient_preparation_note ?? "",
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
      title: item.title,
      date: item.date,
      time_start: item.time_start,
      time_end: item.time_end,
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

function isStoredDraft(value: unknown): value is DraftVisit {
  if (!value || typeof value !== "object") return false;
  const draft = value as Record<string, unknown>;
  const doctor = draft.doctor as Record<string, unknown> | null | undefined;
  return (
    typeof draft.key === "string" &&
    typeof draft.date === "string" &&
    /^\d{4}-\d{2}-\d{2}$/.test(draft.date) &&
    typeof draft.start === "number" &&
    typeof draft.duration === "number" &&
    draft.duration > 0 &&
    typeof draft.title === "string" &&
    typeof draft.interpreterNeeded === "boolean" &&
    typeof draft.interpreterId === "string" &&
    typeof draft.patientPlanText === "string" &&
    typeof draft.patientPreparationNote === "string" &&
    !!doctor &&
    typeof doctor.providerId === "string" &&
    typeof doctor.providerName === "string" &&
    (doctor.doctorId === null || typeof doctor.doctorId === "string") &&
    (doctor.doctorName === null || typeof doctor.doctorName === "string")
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
