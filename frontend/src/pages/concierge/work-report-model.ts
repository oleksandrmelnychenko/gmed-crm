import { isoToBerlinLocalInput } from "@/lib/app-time-zone";

import type { ConciergeAssignee, ConciergeTask, ConciergeTaskServiceType } from "./model";

export type WorkReportRow = {
  taskId: string;
  /** Berlin calendar day the work counts for. */
  date: string;
  conciergeId: string;
  conciergeName: string;
  title: string;
  patientId: string | null;
  patientName: string | null;
  orderNumber: string | null;
  serviceType: ConciergeTaskServiceType | null;
  workSummary: string | null;
  minutes: number;
  km: number;
};

export type WorkReportTotals = { tasks: number; minutes: number; km: number };

export type WorkReportGroup = WorkReportTotals & { key: string; name: string | null };

function whole(value: unknown): number {
  return typeof value === "number" && Number.isInteger(value) && value > 0 ? value : 0;
}

/**
 * The day a task's work counts for: the day it was completed, else its planned
 * day (an event's start, a task's deadline), else the day it was last changed.
 */
export function workReportDate(
  task: Pick<ConciergeTask, "kind" | "completed_at" | "starts_at" | "ends_at" | "due_at" | "updated_at">,
): string {
  const planned = task.kind === "event"
    ? task.starts_at ?? task.ends_at ?? task.due_at
    : task.due_at ?? task.starts_at;
  return isoToBerlinLocalInput(task.completed_at ?? planned ?? task.updated_at).slice(0, 10);
}

/**
 * Whose work it is. The concierge writes the record on a task he does or on
 * one he gave to somebody who is not a concierge.
 */
export function workReportConciergeId(
  task: Pick<ConciergeTask, "assigned_to" | "assigned_by">,
  conciergeIds: ReadonlySet<string>,
): string | null {
  if (conciergeIds.has(task.assigned_to)) return task.assigned_to;
  if (conciergeIds.has(task.assigned_by)) return task.assigned_by;
  return null;
}

export function workReportRows(
  tasks: readonly ConciergeTask[],
  concierges: readonly Pick<ConciergeAssignee, "id" | "name">[],
  options: { month: string; conciergeId?: string | null },
): WorkReportRow[] {
  const names = new Map(concierges.map((person) => [person.id, person.name]));
  const ids = new Set(names.keys());
  const rows: WorkReportRow[] = [];
  for (const task of tasks) {
    const minutes = whole(task.spent_minutes);
    const km = whole(task.mileage_km);
    if (minutes === 0 && km === 0) continue;
    const conciergeId = workReportConciergeId(task, ids);
    if (!conciergeId) continue;
    if (options.conciergeId && options.conciergeId !== conciergeId) continue;
    const date = workReportDate(task);
    if (date.slice(0, 7) !== options.month) continue;
    rows.push({
      taskId: task.id,
      date,
      conciergeId,
      conciergeName: names.get(conciergeId) ?? "",
      title: task.title,
      patientId: task.patient_id,
      patientName: task.patient_name,
      orderNumber: task.order_number ?? null,
      serviceType: task.service_type ?? null,
      workSummary: task.work_summary ?? null,
      minutes,
      km,
    });
  }
  return rows.sort((left, right) =>
    left.date.localeCompare(right.date) || left.title.localeCompare(right.title));
}

export function workReportTotals(rows: readonly WorkReportRow[]): WorkReportTotals {
  return rows.reduce(
    (total, row) => ({ tasks: total.tasks + 1, minutes: total.minutes + row.minutes, km: total.km + row.km }),
    { tasks: 0, minutes: 0, km: 0 },
  );
}

function grouped(
  rows: readonly WorkReportRow[],
  keyOf: (row: WorkReportRow) => string,
  nameOf: (row: WorkReportRow) => string | null,
): WorkReportGroup[] {
  const groups = new Map<string, WorkReportGroup>();
  for (const row of rows) {
    const key = keyOf(row);
    const group = groups.get(key) ?? { key, name: nameOf(row), tasks: 0, minutes: 0, km: 0 };
    group.tasks += 1;
    group.minutes += row.minutes;
    group.km += row.km;
    group.name = group.name ?? nameOf(row);
    groups.set(key, group);
  }
  return [...groups.values()].sort((left, right) =>
    right.minutes - left.minutes || right.km - left.km || (left.name ?? "").localeCompare(right.name ?? ""));
}

export function workReportByConcierge(rows: readonly WorkReportRow[]) {
  return grouped(rows, (row) => row.conciergeId, (row) => row.conciergeName || null);
}

/** Work without a patient is one group with an empty key. */
export function workReportByPatient(rows: readonly WorkReportRow[]) {
  return grouped(rows, (row) => row.patientId ?? "", (row) => row.patientName);
}

/** `2026-12` plus or minus whole months. */
export function shiftReportMonth(month: string, delta: number): string {
  const [year, index] = month.split("-").map(Number);
  const total = year * 12 + (index - 1) + delta;
  return `${Math.floor(total / 12)}-${String((total % 12) + 1).padStart(2, "0")}`;
}

/** Hours for a spreadsheet: a decimal number, two places. */
export function workReportHours(minutes: number): string {
  return (minutes / 60).toFixed(2);
}

/** A spreadsheet must not run a cell a person typed as a formula. */
export function workReportCsvText(value: string | null | undefined): string {
  const text = value ?? "";
  return /^[=+\-@\t\r]/.test(text) ? `'${text}` : text;
}
