import { ApiRequestError } from "@/lib/api";
import { appointmentCoversDay } from "@/pages/appointments/model/appointment-span";
import type { VisitOrderPeriod } from "@/pages/appointments/model/visit-date-warnings";
import type { OrderPipelineAppointment, OrderPipelineEstimateService } from "../../model/order-pipeline";
import { plannedDayLabel, type PlanningDoctor } from "../../model/order-planned-appointments";
import {
  draftSpan,
  draftSpanLabel,
  GRID_END_MINUTES,
  GRID_START_MINUTES,
  GRID_STEP_MINUTES,
  gridDaySegment,
  gridSlots,
  layoutLanes,
  type BatchFailure,
  type BusySlot,
  type DraftSpan,
  type DraftVisit,
  type GridSegment,
  type PlannerEstimateAppointment,
  type PlannerWorkType,
  type SlotPlacement,
} from "../../model/order-visit-planner";

export const ROW_PX = 28;
export const DEFAULT_SCROLL_MINUTES = 8 * 60;
export const EDGE_MARKER_PX = 16;
export const INTERPRETER_META_TTL_MS = 120_000;
export const DRY_RUN_DELAY_MS = 500;
export const GRID_SLOTS: readonly number[] = gridSlots();

export const DOCTOR_TONES = [
  "border-sky-500 bg-sky-50 dark:bg-sky-950/40",
  "border-violet-500 bg-violet-50 dark:bg-violet-950/40",
  "border-teal-500 bg-teal-50 dark:bg-teal-950/40",
  "border-amber-500 bg-amber-50 dark:bg-amber-950/40",
  "border-rose-500 bg-rose-50 dark:bg-rose-950/40",
  "border-lime-600 bg-lime-50 dark:bg-lime-950/40",
];

export const DOCTOR_SWATCHES = [
  "bg-sky-500",
  "bg-violet-500",
  "bg-teal-500",
  "bg-amber-500",
  "bg-rose-500",
  "bg-lime-600",
];

export const ALL_DAY_CHIP_CLASS =
  "mt-1 block truncate rounded border border-sky-200 bg-sky-50 px-1 py-0.5 text-left text-[11px] font-normal text-sky-900 dark:border-sky-800 dark:bg-sky-950/50 dark:text-sky-100";

export type OrderVisitPlannerProps = {
  orderId: string;
  lang: string;
  doctors: PlanningDoctor[];
  onAddDoctor: (doctor: PlanningDoctor) => void;
  firstDay?: string;
  onCreated: (count: number) => void;
  mode?: "create" | "draft";
  preferredSpecialtyCodes?: readonly string[];
  onPendingChange?: (count: number) => void;
  workTypes?: readonly PlannerWorkType[];
  estimateServices?: readonly OrderPipelineEstimateService[];
  existingAppointments?: readonly (PlannerEstimateAppointment & Partial<OrderPipelineAppointment>)[];
  appointmentsHref?: string;
  onAddToEstimate?: (appointment: OrderPipelineAppointment) => void;
  plannedVisitIds?: ReadonlySet<string>;
  confirmingVisitIds?: readonly string[] | null;
  onConfirmVisit?: (appointmentId: string) => void;
  onCancelVisit?: (appointmentId: string) => void;
  editableVisitIds?: ReadonlySet<string>;
  onEditNonMedical?: (appointmentId: string) => void;
  onVisitUpdated?: (notice?: string) => void;
  onDraftDirtyChange?: (dirty: boolean) => void;
  onAddNonMedical?: (seed: { mode: "non_medical" | "concierge"; date: string; timeStart: string }) => void;
  orderPeriod?: VisitOrderPeriod | null;
  reloadNonce?: number;
};

export type DragPayload = { kind: "draft"; key: string };

export type PlannerPopoverState =
  | ({ kind: "slot" } & SlotPlacement)
  | { kind: "draft"; key: string; day?: string }
  | { kind: "visit"; id: string; day?: string }
  | null;

export type ConflictDisplay = { text: string; title?: string };

export type DayBusyEntry = {
  slot: BusySlot;
  segment: GridSegment;
  id: string;
};

export type DayDraftEntry = {
  draft: DraftVisit;
  span: DraftSpan;
  segment: GridSegment;
};

export type DayEdgePosition = {
  edge: "top" | "bottom";
  index: number;
  total: number;
};

export type DayColumnModel = {
  day: string;
  dayBusy: readonly DayBusyEntry[];
  dayDrafts: readonly DayDraftEntry[];
  covered: ReadonlySet<number>;
  taken: ReadonlySet<number>;
  lanes: ReadonlyMap<string, { lane: number; lanes: number }>;
  edgePositions: ReadonlyMap<string, DayEdgePosition>;
  draftKeys: ReadonlySet<string>;
  visitIds: ReadonlySet<string>;
};

export type AllDayHeaderBucket = {
  stays: readonly { key: string; slot: BusySlot }[];
  drafts: readonly DraftVisit[];
};

function markSlotRange(target: Set<number>, start: number, end: number) {
  if (end <= GRID_START_MINUTES || start >= GRID_END_MINUTES) return;
  const clampedStart = Math.max(start, GRID_START_MINUTES);
  const clampedEnd = Math.min(end, GRID_END_MINUTES);
  const firstSlot = Math.floor(clampedStart / GRID_STEP_MINUTES) * GRID_STEP_MINUTES;
  for (let minutes = firstSlot; minutes < clampedEnd; minutes += GRID_STEP_MINUTES) {
    target.add(minutes);
  }
}

export function buildDayColumnModels(
  days: readonly string[],
  timedBusy: readonly BusySlot[],
  timedDrafts: readonly DraftVisit[],
): Map<string, DayColumnModel> {
  const draftWithSpans = timedDrafts.map((draft) => ({ draft, span: draftSpan(draft) }));
  const models = new Map<string, DayColumnModel>();

  for (const day of days) {
    const dayBusy: DayBusyEntry[] = [];
    const dayDrafts: DayDraftEntry[] = [];
    const covered = new Set<number>();
    const taken = new Set<number>();
    const laneInputs: Array<{ id: string; start: number; end: number }> = [];
    const topEdgeIds: string[] = [];
    const bottomEdgeIds: string[] = [];
    const draftKeys = new Set<string>();
    const visitIds = new Set<string>();

    for (let index = 0; index < timedBusy.length; index += 1) {
      const slot = timedBusy[index];
      const segment = gridDaySegment(slot, day);
      if (!segment) continue;
      const id = `busy-${index}`;
      dayBusy.push({ slot, segment, id });
      markSlotRange(covered, segment.start, segment.end);
      const isPatient = slot.scopes.includes("patient");
      if (isPatient) {
        markSlotRange(taken, segment.start, segment.end);
        if (slot.id) visitIds.add(slot.id);
      }
      if (segment.edge === "top") {
        topEdgeIds.push(id);
      } else if (segment.edge === "bottom") {
        bottomEdgeIds.push(id);
      } else if (isPatient) {
        laneInputs.push({ id, start: segment.start, end: segment.end });
      }
    }

    for (const { draft, span } of draftWithSpans) {
      const segment = gridDaySegment(span, day);
      if (!segment) continue;
      dayDrafts.push({ draft, span, segment });
      draftKeys.add(draft.key);
      markSlotRange(covered, segment.start, segment.end);
      if (segment.edge === "top") {
        topEdgeIds.push(draft.key);
      } else if (segment.edge === "bottom") {
        bottomEdgeIds.push(draft.key);
      } else {
        laneInputs.push({ id: draft.key, start: segment.start, end: segment.end });
      }
    }

    const edgePositions = new Map<string, DayEdgePosition>();
    for (let i = 0; i < topEdgeIds.length; i += 1) {
      edgePositions.set(topEdgeIds[i], { edge: "top", index: i, total: topEdgeIds.length });
    }
    for (let i = 0; i < bottomEdgeIds.length; i += 1) {
      edgePositions.set(bottomEdgeIds[i], { edge: "bottom", index: i, total: bottomEdgeIds.length });
    }

    models.set(day, {
      day,
      dayBusy,
      dayDrafts,
      covered,
      taken,
      lanes: layoutLanes(laneInputs),
      edgePositions,
      draftKeys,
      visitIds,
    });
  }

  return models;
}

export function buildAllDayHeaderBuckets(
  days: readonly string[],
  allDayBusy: readonly BusySlot[],
  allDayDrafts: readonly DraftVisit[],
): Map<string, AllDayHeaderBucket> {
  const draftSpans = allDayDrafts.map((draft) => ({ draft, span: draftSpan(draft) }));
  const buckets = new Map<string, AllDayHeaderBucket>();

  for (const day of days) {
    const stays: Array<{ key: string; slot: BusySlot }> = [];
    const seenKeys = new Map<string, number>();
    for (const slot of allDayBusy) {
      if (!appointmentCoversDay(slot, day)) continue;
      const baseKey =
        slot.id ??
        `${slot.date}:${slot.end_date ?? ""}:${slot.time_start ?? ""}:${slot.title ?? ""}:${slot.provider_name ?? ""}`;
      const count = seenKeys.get(baseKey) ?? 0;
      seenKeys.set(baseKey, count + 1);
      stays.push({ key: count === 0 ? baseKey : `${baseKey}#${count}`, slot });
    }
    const drafts: DraftVisit[] = [];
    for (const { draft, span } of draftSpans) {
      if (appointmentCoversDay(span, day)) drafts.push(draft);
    }
    buckets.set(day, { stays, drafts });
  }

  return buckets;
}

export function earliestDraftDate(drafts: readonly DraftVisit[]): string | undefined {
  let min: string | undefined;
  for (const draft of drafts) {
    if (min === undefined || draft.date < min) min = draft.date;
  }
  return min;
}

export function visitStatusLabel(status: string, tx: (ru: string, german: string) => string): string {
  switch (status) {
    case "planned":
      return tx("Запланирован", "Geplant");
    case "confirmed":
      return tx("Подтверждён", "Bestätigt");
    case "in_progress":
      return tx("В процессе", "Läuft");
    case "completed":
      return tx("Состоялся", "Stattgefunden");
    case "cancelled":
      return tx("Отменён", "Abgesagt");
    default:
      return tx("Записан", "Gebucht");
  }
}

export function failuresOf(error: unknown): BatchFailure[] | null {
  if (!(error instanceof ApiRequestError)) return null;
  const failures = (error.body as { failures?: unknown } | null | undefined)?.failures;
  return Array.isArray(failures) ? (failures as BatchFailure[]) : null;
}

export function mapFailuresByKey(
  failures: readonly BatchFailure[],
  snapshotKeys: readonly string[],
) {
  const map = new Map<string, BatchFailure>();
  for (const failure of failures) {
    const key = snapshotKeys[failure.index];
    if (key && !map.has(key)) map.set(key, failure);
  }
  return map;
}

export function doctorName(doctor: PlanningDoctor) {
  return doctor.doctorName ?? doctor.providerName;
}

export function topOf(minutes: number) {
  return ((minutes - GRID_START_MINUTES) / GRID_STEP_MINUTES) * ROW_PX;
}

export function draftWhenLabel(draft: DraftVisit, lang: string) {
  const de = lang === "de";
  const allDayText = de ? "Ganztägig" : "Весь день";
  if (!draft.allDay) return draftSpanLabel(draft);
  const endDate = draftSpan(draft).end_date;
  return endDate
    ? `${allDayText} – ${plannedDayLabel(endDate, lang)}`
    : allDayText;
}
