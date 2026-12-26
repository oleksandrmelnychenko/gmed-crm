import { appDateKey, formatAppDate, isoToBerlinLocalInput } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";

import { moneyStringToMinorUnits } from "./expense-receipt-model";
import type { ConciergeExpenseItem } from "./expense-receipt-model";
import {
  CONCIERGE_TASK_SERVICE_TYPES,
  type ConciergeTask,
  type ConciergeTaskServiceDetails,
  type ConciergeTaskServiceType,
  type ConciergeTaskWorkLogInput,
} from "./model";

import { receiptDateOf } from "./quick-expense-model";

export const TASK_WORK_LOG_LIMIT = 100_000;

type DetailKey = keyof ConciergeTaskServiceDetails;

export const TASK_WORK_LOG_DETAIL_KEYS: Record<ConciergeTaskServiceType, readonly DetailKey[]> = {
  transfer: ["pickup_place", "dropoff_place", "flight_number"],
  purchase: ["purchased_items"],
  escort: [],
  booking: [],
  other: [],
};

export type TaskWorkLogDraft = {
  serviceType: ConciergeTaskServiceType | "";
  details: Record<DetailKey, string>;
  workSummary: string;
  /** «2026-12-25» and «12:00»; the clock is optional. */
  workDate: string;
  workFrom: string;
  workTo: string;
  hours: string;
  minutes: string;
  mileageKm: string;
};

type WorkLogSource = Pick<
  ConciergeTask,
  "service_type" | "service_details" | "work_summary" | "spent_minutes" | "mileage_km" | "work_date" | "work_from" | "work_to"
> & Partial<Pick<ConciergeTask, "starts_at" | "due_at">>;

function knownServiceType(value: unknown): ConciergeTaskServiceType | "" {
  return CONCIERGE_TASK_SERVICE_TYPES.find((type) => type === value) ?? "";
}

function wholeNumber(value: unknown): number | null {
  return typeof value === "number" && Number.isInteger(value) && value >= 0 ? value : null;
}

export function taskWorkLogDraft(task: WorkLogSource | null | undefined): TaskWorkLogDraft {
  const details = task?.service_details ?? {};
  const spent = wholeNumber(task?.spent_minutes);
  const mileage = wholeNumber(task?.mileage_km);
  return {
    serviceType: knownServiceType(task?.service_type),
    details: {
      pickup_place: details.pickup_place ?? "",
      dropoff_place: details.dropoff_place ?? "",
      flight_number: details.flight_number ?? "",
      purchased_items: details.purchased_items ?? "",
    },
    workSummary: task?.work_summary ?? "",
    // Until he says otherwise: the planned day, or today.
    workDate: task?.work_date ?? receiptDateOf(isoToBerlinLocalInput(task?.starts_at ?? task?.due_at ?? null), appDateKey()),
    workFrom: task?.work_from ?? "",
    workTo: task?.work_to ?? "",
    hours: spent === null ? "" : String(Math.floor(spent / 60)),
    minutes: spent === null ? "" : String(spent % 60),
    mileageKm: mileage === null ? "" : String(mileage),
  };
}

/** Digits only, so the field never holds a sign, a fraction or an exponent. */
export function wholeNumberInput(value: string, maxDigits: number) {
  return value.replace(/\D/g, "").slice(0, maxDigits);
}

function clockMinutes(value: string): number | null {
  const match = /^([01]\d|2[0-3]):([0-5]\d)$/.exec(value);
  return match ? Number(match[1]) * 60 + Number(match[2]) : null;
}

function clockText(minutes: number): string {
  const day = ((minutes % 1440) + 1440) % 1440;
  return `${String(Math.floor(day / 60)).padStart(2, "0")}:${String(day % 60).padStart(2, "0")}`;
}

/** Start and end make the duration; an end before the start is on the next day. */
export function workClockMinutes(from: string, to: string): number | null {
  const [start, end] = [clockMinutes(from), clockMinutes(to)];
  if (start === null || end === null || start === end) return null;
  return (end - start + 1440) % 1440;
}

/**
 * One of the three was changed: start and end give the duration, a start with a
 * duration gives the end.
 */
export function withWorkTime(
  draft: TaskWorkLogDraft,
  patch: Partial<Pick<TaskWorkLogDraft, "workFrom" | "workTo" | "hours" | "minutes">>,
): TaskWorkLogDraft {
  const next = { ...draft, ...patch };
  const typedDuration = patch.hours !== undefined || patch.minutes !== undefined;
  const start = clockMinutes(next.workFrom);
  const spent = Number(next.hours || 0) * 60 + Number(next.minutes || 0);
  if (typedDuration || !next.workTo) {
    // A cleared end stays empty until the start or the duration is typed.
    if (patch.workTo === "" || start === null) return next;
    if (spent > 0 && spent < 1440) return { ...next, workTo: clockText(start + spent) };
    // A day or longer has no clock.
    return typedDuration ? { ...next, workTo: "", workFrom: spent >= 1440 ? "" : next.workFrom } : next;
  }
  const clock = workClockMinutes(next.workFrom, next.workTo);
  return clock === null ? next : { ...next, hours: String(Math.floor(clock / 60)), minutes: String(clock % 60) };
}

/** The clock of finished work as the task's own start and end; none without a clock. */
export function workLogMoments(draft: Pick<TaskWorkLogDraft, "workDate" | "workFrom" | "workTo">): { start: string; end: string } {
  if (!draft.workDate || workClockMinutes(draft.workFrom, draft.workTo) === null) return { start: "", end: "" };
  const next = new Date(`${draft.workDate}T12:00:00Z`);
  if (draft.workTo < draft.workFrom) next.setUTCDate(next.getUTCDate() + 1);
  return { start: `${draft.workDate}T${draft.workFrom}`, end: `${next.toISOString().slice(0, 10)}T${draft.workTo}` };
}

/** «25.12.2026, 12:00–13:00», without a clock only the day. */
export function formatWorkMoment(task: Pick<ConciergeTask, "work_date" | "work_from" | "work_to">): string | null {
  if (!task.work_date) return null;
  const day = formatAppDate(task.work_date) || task.work_date;
  return task.work_from && task.work_to ? `${day}, ${task.work_from}–${task.work_to}` : day;
}

function parseWhole(value: string): number | null | "invalid" {
  const text = value.trim();
  if (!text) return null;
  if (!/^\d+$/.test(text)) return "invalid";
  const parsed = Number(text);
  return Number.isSafeInteger(parsed) ? parsed : "invalid";
}

export type TaskWorkLogResult =
  | { ok: true; input: ConciergeTaskWorkLogInput }
  | { ok: false; field: "time" | "mileage" | "date" | "clock" };

/** The whole record as the server takes it; only the details of the chosen type are sent. */
export function taskWorkLogInput(draft: TaskWorkLogDraft): TaskWorkLogResult {
  const hours = parseWhole(draft.hours);
  const minutes = parseWhole(draft.minutes);
  if (hours === "invalid" || minutes === "invalid") return { ok: false, field: "time" };
  const spent = hours === null && minutes === null ? null : (hours ?? 0) * 60 + (minutes ?? 0);
  if (spent !== null && spent > TASK_WORK_LOG_LIMIT) return { ok: false, field: "time" };
  const mileage = parseWhole(draft.mileageKm);
  if (mileage === "invalid" || (mileage !== null && mileage > TASK_WORK_LOG_LIMIT)) {
    return { ok: false, field: "mileage" };
  }
  const hasFrom = Boolean(draft.workFrom);
  const hasTo = Boolean(draft.workTo);
  if (hasFrom !== hasTo || (hasFrom && workClockMinutes(draft.workFrom, draft.workTo) === null)) return { ok: false, field: "clock" };
  const summary = draft.workSummary.trim() || null;
  const worked = spent !== null || mileage !== null || summary !== null;
  if (worked && (!draft.workDate || draft.workDate > appDateKey())) return { ok: false, field: "date" };
  const serviceType = draft.serviceType || null;
  const details: ConciergeTaskServiceDetails = {};
  for (const key of serviceType ? TASK_WORK_LOG_DETAIL_KEYS[serviceType] : []) {
    const text = draft.details[key].trim();
    if (text) details[key] = text;
  }
  return {
    ok: true,
    input: {
      service_type: serviceType,
      details: Object.keys(details).length > 0 ? details : null,
      work_summary: summary,
      spent_minutes: spent,
      mileage_km: mileage,
      work_date: worked ? draft.workDate : null,
      work_from: hasFrom ? draft.workFrom : null,
      work_to: hasTo ? draft.workTo : null,
    },
  };
}

export function sameTaskWorkLog(left: ConciergeTaskWorkLogInput, right: ConciergeTaskWorkLogInput) {
  const detailKeys: DetailKey[] = ["pickup_place", "dropoff_place", "flight_number", "purchased_items"];
  return left.service_type === right.service_type
    && left.work_summary === right.work_summary
    && left.spent_minutes === right.spent_minutes
    && left.mileage_km === right.mileage_km
    && left.work_date === right.work_date
    && left.work_from === right.work_from
    && left.work_to === right.work_to
    && detailKeys.every((key) => (left.details?.[key] ?? "") === (right.details?.[key] ?? ""));
}

/**
 * After somebody else changed the task: what was typed here stays, every other
 * field takes the fresh record, so saving again does not undo it.
 */
export function rebaseTaskWorkLogDraft(
  draft: TaskWorkLogDraft,
  initial: TaskWorkLogDraft,
  fresh: TaskWorkLogDraft,
): TaskWorkLogDraft {
  const typedTime = draft.hours !== initial.hours || draft.minutes !== initial.minutes
    || draft.workFrom !== initial.workFrom || draft.workTo !== initial.workTo;
  const details = { ...fresh.details };
  for (const key of Object.keys(details) as DetailKey[]) {
    if (draft.details[key] !== initial.details[key]) details[key] = draft.details[key];
  }
  return {
    serviceType: draft.serviceType !== initial.serviceType ? draft.serviceType : fresh.serviceType,
    details,
    workSummary: draft.workSummary !== initial.workSummary ? draft.workSummary : fresh.workSummary,
    workDate: draft.workDate !== initial.workDate ? draft.workDate : fresh.workDate,
    workFrom: typedTime ? draft.workFrom : fresh.workFrom,
    workTo: typedTime ? draft.workTo : fresh.workTo,
    hours: typedTime ? draft.hours : fresh.hours,
    minutes: typedTime ? draft.minutes : fresh.minutes,
    mileageKm: draft.mileageKm !== initial.mileageKm ? draft.mileageKm : fresh.mileageKm,
  };
}

/**
 * The server takes the record from the concierge who does the task, or from the
 * one who created it when it is not another concierge's work.
 */
export function canRecordTaskWorkLog(
  task: Pick<ConciergeTask, "assigned_to" | "assigned_by" | "assigned_to_role"> | null | undefined,
  userId: string | null | undefined,
) {
  if (!userId) return false;
  return !task
    || task.assigned_to === userId
    || (task.assigned_by === userId && task.assigned_to_role !== "concierge");
}

/** Finishing a task without a word about the work: the concierge is asked for it first. */
export function needsWorkReport(
  task: Pick<ConciergeTask, "assigned_to" | "work_summary">,
  status: string,
  userId: string | null | undefined,
) {
  return Boolean(userId) && (status === "completed" || status === "review")
    && !task.work_summary?.trim()
    && task.assigned_to === userId;
}

export function formatSpentMinutes(minutes: number | null | undefined, lang: Lang): string | null {
  const total = wholeNumber(minutes);
  if (total === null) return null;
  const hours = Math.floor(total / 60);
  const rest = total % 60;
  const [hourUnit, minuteUnit] = lang === "de" ? ["Std.", "Min."] : ["ч", "мин"];
  const parts: string[] = [];
  if (hours > 0) parts.push(`${hours} ${hourUnit}`);
  if (rest > 0 || hours === 0) parts.push(`${rest} ${minuteUnit}`);
  return parts.join(" ");
}

/** Gross sums of the expenses that still count, per currency, in minor units. */
export function taskExpenseTotals(
  items: Pick<ConciergeExpenseItem, "status" | "amount_gross" | "currency">[],
): { currency: string; minor: number }[] {
  const totals = new Map<string, number>();
  for (const item of items) {
    if (item.status === "rejected" || item.status === "reversed") continue;
    const amount = Number(item.amount_gross);
    const minor = moneyStringToMinorUnits(item.amount_gross)
      ?? (item.amount_gross.trim() && Number.isFinite(amount) ? Math.round(amount * 100) : null);
    if (minor === null) continue;
    const currency = (item.currency || "EUR").toUpperCase();
    totals.set(currency, (totals.get(currency) ?? 0) + minor);
  }
  return Array.from(totals, ([currency, minor]) => ({ currency, minor }));
}
