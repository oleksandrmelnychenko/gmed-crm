import { ApiRequestError } from "@/lib/api";
import type { OrderPipelineAppointment, OrderPipelineEstimateService } from "../../model/order-pipeline";
import { plannedDayLabel, type PlanningDoctor } from "../../model/order-planned-appointments";
import {
  draftSpan,
  draftSpanLabel,
  GRID_START_MINUTES,
  GRID_STEP_MINUTES,
  type BatchFailure,
  type DraftVisit,
  type PlannerEstimateAppointment,
  type PlannerWorkType,
} from "../../model/order-visit-planner";
import type { VisitOrderPeriod } from "@/pages/appointments/model/visit-date-warnings";

export const ROW_PX = 28;
export const DEFAULT_SCROLL_MINUTES = 8 * 60;
export const EDGE_MARKER_PX = 16;
export const INTERPRETER_META_TTL_MS = 120_000;
export const DRY_RUN_DELAY_MS = 500;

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
  | { kind: "slot"; date: string; start: number }
  | { kind: "draft"; key: string; day?: string }
  | { kind: "visit"; id: string; day?: string }
  | null;

export type ConflictDisplay = { text: string; title?: string };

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
