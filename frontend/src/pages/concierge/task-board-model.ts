import { CircleCheck, CircleX, ClipboardCheck, Inbox, Pause, Play } from "lucide-react";

import { formatAppDateTime } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";

import {
  conciergeTaskInterval,
  filterConciergeTasks,
  isConciergeTaskOverdue,
  isConciergeTaskPastCompletedVisibility,
  type ConciergeAssignee,
  type ConciergeTask,
  type ConciergeTaskFilters,
  type ConciergeTaskStatus,
} from "./model";
import { formatWorkMoment } from "./task-work-log-model";

export const TASK_STATUSES: readonly ConciergeTaskStatus[] = [
  "open", "in_progress", "on_hold", "review", "completed", "cancelled",
];

export const taskStatusIcons = {
  open: Inbox,
  in_progress: Play,
  on_hold: Pause,
  review: ClipboardCheck,
  completed: CircleCheck,
  cancelled: CircleX,
} as const;

/**
 * Everybody a task list can be filtered by: who may get tasks, and who has any
 * in the list, so the archive of a former colleague stays reachable.
 */
export function taskPeople(
  tasks: readonly Pick<ConciergeTask, "assigned_to" | "assigned_to_name">[],
  assignees: readonly Pick<ConciergeAssignee, "id" | "name">[],
): { id: string; name: string }[] {
  const people = new Map(tasks.map((task) => [task.assigned_to, task.assigned_to_name]));
  for (const assignee of assignees) people.set(assignee.id, assignee.name);
  return [...people].map(([id, name]) => ({ id, name })).sort((left, right) => left.name.localeCompare(right.name));
}

/** The one step a card offers as its button; the other moves are in its menu. */
export function nextTaskStatus(
  task: Pick<ConciergeTask, "status">,
  available: readonly ConciergeTaskStatus[],
): ConciergeTaskStatus | null {
  const wanted: Partial<Record<ConciergeTaskStatus, ConciergeTaskStatus[]>> = {
    open: ["in_progress"],
    on_hold: ["in_progress"],
    in_progress: ["completed", "review"],
    review: ["completed"],
  };
  return wanted[task.status]?.find((status) => available.includes(status)) ?? null;
}

const timeWords = {
  de: { from: "ab", until: "bis", overdue: "Überfällig", none: "Ohne Frist" },
  ru: { from: "с", until: "до", overdue: "Просрочено", none: "Без срока" },
} as const;

/** When the task is due, in one line. */
export function taskTimeLine(task: ConciergeTask, now: Date, lang: Lang): { text: string; overdue: boolean } {
  const words = timeWords[lang];
  // Finished work is shown when it was done, not when it was planned.
  const worked = task.status === "completed" ? formatWorkMoment(task) : null;
  if (worked) return { text: worked, overdue: false };
  const interval = conciergeTaskInterval(task);
  const start = interval.start ? formatAppDateTime(interval.start) : "";
  const end = interval.end ? formatAppDateTime(interval.end) : "";
  if (isConciergeTaskOverdue(task, now)) {
    return { text: `${words.overdue}: ${end || start}`, overdue: true };
  }
  if (start && end) {
    if (start === end) return { text: start, overdue: false };
    // Both ends on one day: the date once.
    const sameDay = start.slice(0, 10) === end.slice(0, 10);
    return { text: `${start} – ${sameDay ? end.slice(10).trim() : end}`, overdue: false };
  }
  if (end) return { text: `${words.until} ${end}`, overdue: false };
  if (start) return { text: `${words.from} ${start}`, overdue: false };
  return { text: words.none, overdue: false };
}

/** Every patient of the listed tasks: those with an order under way first, then by name. */
export function taskPatients(
  tasks: readonly Pick<ConciergeTask, "patient_id" | "patient_name" | "patient_has_active_order">[],
): { id: string; name: string; activeOrder: boolean }[] {
  const patients = new Map<string, { id: string; name: string; activeOrder: boolean }>();
  for (const task of tasks) {
    if (task.patient_id && task.patient_name) {
      patients.set(task.patient_id, { id: task.patient_id, name: task.patient_name, activeOrder: Boolean(task.patient_has_active_order) });
    }
  }
  return [...patients.values()].sort((left, right) =>
    Number(right.activeOrder) - Number(left.activeOrder) || left.name.localeCompare(right.name));
}

/** Completed a week ago or longer: folded under "earlier" until asked for. */
export function earlierCompletedTasks(
  tasks: ConciergeTask[],
  filters: ConciergeTaskFilters,
  now: Date,
): ConciergeTask[] {
  if (filters.archive !== "active" || filters.status !== "all" || filters.query.trim()) return [];
  return filterConciergeTasks(tasks, { ...filters, status: "completed" }, now)
    .filter((task) => isConciergeTaskPastCompletedVisibility(task, now));
}

/** The columns worth showing: the two work starts in, and every one with tasks. */
export function boardStatuses(
  tasks: readonly Pick<ConciergeTask, "status">[],
  filters: Pick<ConciergeTaskFilters, "status" | "archive">,
  hasEarlierCompleted: boolean,
): ConciergeTaskStatus[] {
  const filled = new Set(tasks.map((task) => task.status));
  const alwaysOpen = filters.status === "all" && filters.archive !== "archived";
  return TASK_STATUSES.filter((status) =>
    filled.has(status)
    || (alwaysOpen && (status === "open" || status === "in_progress"))
    || (status === "completed" && hasEarlierCompleted));
}
