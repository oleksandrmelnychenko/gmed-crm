import { isoToBerlinLocalInput } from "@/lib/app-time-zone";

import type { ConciergeTask, ConciergeTaskServiceType } from "./model";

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
  /** «12:00–13:00» when the clock was recorded. */
  clock: string | null;
  minutes: number;
  km: number;
};

export type WorkReportTotals = { tasks: number; minutes: number; km: number };

export type WorkReportGroup = WorkReportTotals & { key: string; name: string | null };

function whole(value: unknown): number {
  return typeof value === "number" && Number.isInteger(value) && value > 0 ? value : 0;
}

/**
 * The day a task's work counts for: the day the concierge named, else the day it was completed, else its planned
 * day (an event's start, a task's deadline), else the day the work was first
 * recorded, so a later edit never moves it to another month. Only a record
 * older than that field falls back to the last change.
 */
export function workReportDate(
  task: Pick<ConciergeTask, "kind" | "completed_at" | "starts_at" | "ends_at" | "due_at" | "work_logged_on" | "updated_at" | "work_date">,
): string {
  if (task.work_date) return task.work_date;
  const planned = task.kind === "event"
    ? task.starts_at ?? task.ends_at ?? task.due_at
    : task.due_at ?? task.starts_at;
  const moment = task.completed_at ?? planned;
  if (!moment && task.work_logged_on) return task.work_logged_on;
  return isoToBerlinLocalInput(moment ?? task.updated_at).slice(0, 10);
}

/**
 * Whose work it is: the one who recorded it, also after the task was given to
 * somebody else. A record older than that field goes by the roles: the
 * concierge writes it on a task he does or on one he gave to somebody who is
 * not a concierge. The roles come with the task, so a concierge who has left
 * keeps his past months.
 */
export function workReportConcierge(
  task: Pick<ConciergeTask, "assigned_to" | "assigned_to_name" | "assigned_to_role" | "assigned_by" | "assigned_by_name" | "assigned_by_role" | "work_logged_by" | "work_logged_by_name">,
): { id: string; name: string } | null {
  if (task.work_logged_by) return { id: task.work_logged_by, name: task.work_logged_by_name ?? "" };
  if (task.assigned_to_role === "concierge") return { id: task.assigned_to, name: task.assigned_to_name };
  if (task.assigned_by_role === "concierge") return { id: task.assigned_by, name: task.assigned_by_name };
  return null;
}

/** Everybody with recorded work in the list, by name. */
export function workReportConcierges(tasks: readonly ConciergeTask[]): { id: string; name: string }[] {
  const people = new Map<string, string>();
  for (const task of tasks) {
    if (whole(task.spent_minutes) === 0 && whole(task.mileage_km) === 0) continue;
    const person = workReportConcierge(task);
    if (person) people.set(person.id, person.name);
  }
  return [...people].map(([id, name]) => ({ id, name })).sort((left, right) => left.name.localeCompare(right.name));
}

export function workReportRows(
  tasks: readonly ConciergeTask[],
  options: { month?: string; from?: string; to?: string; conciergeId?: string | null },
): WorkReportRow[] {
  const bounds = options.month ? reportMonthBounds(options.month) : null;
  const from = options.from ?? bounds?.from ?? "";
  const to = options.to ?? bounds?.to ?? "9999-12-31";
  const rows: WorkReportRow[] = [];
  for (const task of tasks) {
    const minutes = whole(task.spent_minutes);
    const km = whole(task.mileage_km);
    if (minutes === 0 && km === 0) continue;
    const concierge = workReportConcierge(task);
    if (!concierge) continue;
    const conciergeId = concierge.id;
    if (options.conciergeId && options.conciergeId !== conciergeId) continue;
    const date = workReportDate(task);
    if (date < from || date > to) continue;
    rows.push({
      taskId: task.id,
      date,
      conciergeId,
      conciergeName: concierge.name ?? "",
      title: task.title,
      patientId: task.patient_id,
      patientName: task.patient_name,
      orderNumber: task.order_number ?? null,
      serviceType: task.service_type ?? null,
      workSummary: task.work_summary ?? null,
      clock: task.work_from && task.work_to ? `${task.work_from}–${task.work_to}` : null,
      minutes,
      km,
    });
  }
  return rows.sort((left, right) =>
    left.date.localeCompare(right.date) || (left.clock ?? "").localeCompare(right.clock ?? "") || left.title.localeCompare(right.title));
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

/** The latest day first, each with its own sum. */
export function workReportByDay(rows: readonly WorkReportRow[]): (WorkReportTotals & { date: string; rows: WorkReportRow[] })[] {
  const days = new Map<string, WorkReportRow[]>();
  for (const row of rows) days.set(row.date, [...(days.get(row.date) ?? []), row]);
  return [...days]
    .sort(([left], [right]) => right.localeCompare(left))
    .map(([date, dayRows]) => ({ date, rows: dayRows, ...workReportTotals(dayRows) }));
}

/** Work without a patient is one group with an empty key. */
export function workReportByPatient(rows: readonly WorkReportRow[]) {
  return grouped(rows, (row) => row.patientId ?? "", (row) => row.patientName);
}

/** Work with no type recorded is one group with an empty key. */
export function workReportByServiceType(rows: readonly WorkReportRow[]) {
  return grouped(rows, (row) => row.serviceType ?? "", (row) => row.serviceType);
}

/** First and last day of `2026-12`. */
export function reportMonthBounds(month: string): { from: string; to: string } {
  const [year, index] = month.split("-").map(Number);
  const last = new Date(Date.UTC(year, index, 0)).getUTCDate();
  return { from: `${month}-01`, to: `${month}-${String(last).padStart(2, "0")}` };
}

/** The month a period covers exactly, or null for any other period. */
export function reportPeriodMonth(from: string, to: string): string | null {
  const month = from.slice(0, 7);
  const bounds = /^\d{4}-\d{2}$/.test(month) ? reportMonthBounds(month) : null;
  return bounds && bounds.from === from && bounds.to === to ? month : null;
}

/** `2026-12` plus or minus whole months. */
export function shiftReportMonth(month: string, delta: number): string {
  const [year, index] = month.split("-").map(Number);
  const total = year * 12 + (index - 1) + delta;
  return `${Math.floor(total / 12)}-${String((total % 12) + 1).padStart(2, "0")}`;
}

/** A spreadsheet must not run a cell a person typed as a formula. */
export function workReportCsvText(value: string | null | undefined): string {
  const text = value ?? "";
  return /^[=+\-@\t\r]/.test(text) ? `'${text}` : text;
}
