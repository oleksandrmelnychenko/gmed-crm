import {
  addMonthsToDateKey,
  appDateKey,
  appDayStart,
  startOfMonthKey,
} from "@/lib/app-time-zone";
import {
  addCalendarDays,
  startOfCalendarDay,
  startOfIsoWeek,
} from "@/lib/calendar-standards";
import { conciergeTaskInterval, type ConciergeTask } from "./model";

export { isoWeekNumber, startOfIsoWeek } from "@/lib/calendar-standards";

export type TaskCalendarScale = "day" | "week" | "month";

export function startOfTaskCalendarDay(date: Date) {
  return startOfCalendarDay(date);
}

export function addTaskCalendarDays(date: Date, amount: number) {
  return addCalendarDays(date, amount);
}

export function taskCalendarDayKey(date: Date) {
  return appDateKey(date);
}

export function isSameTaskCalendarDay(left: Date, right: Date) {
  return taskCalendarDayKey(left) === taskCalendarDayKey(right);
}

export function isSameTaskCalendarMonth(left: Date, right: Date) {
  return taskCalendarDayKey(left).slice(0, 7) === taskCalendarDayKey(right).slice(0, 7);
}

export function shiftTaskCalendarFocus(focus: Date, scale: TaskCalendarScale, direction: number) {
  if (scale === "month") return appDayStart(addMonthsToDateKey(taskCalendarDayKey(focus), direction));
  return addTaskCalendarDays(focus, direction * (scale === "week" ? 7 : 1));
}

export function taskCalendarDays(scale: TaskCalendarScale, focus: Date) {
  if (scale === "day") return [startOfTaskCalendarDay(focus)];
  if (scale === "week") {
    const start = startOfIsoWeek(focus);
    return Array.from({ length: 7 }, (_, index) => addTaskCalendarDays(start, index));
  }

  const first = appDayStart(startOfMonthKey(taskCalendarDayKey(focus)));
  const start = startOfIsoWeek(first);
  return Array.from({ length: 42 }, (_, index) => addTaskCalendarDays(start, index));
}

export function taskCalendarWeeks(days: Date[]) {
  const weeks: Date[][] = [];
  for (let index = 0; index < days.length; index += 7) {
    weeks.push(days.slice(index, index + 7));
  }
  return weeks;
}

export function taskOccursOnDay(task: ConciergeTask, day: Date) {
  const { start, end } = conciergeTaskInterval(task);
  const first = start ?? end;
  const last = end ?? start;
  // Finished work without a clock has only its day.
  if (!first || !last) return Boolean(task.work_date) && task.work_date === appDateKey(day);
  const dayStart = startOfTaskCalendarDay(day);
  const dayEnd = addTaskCalendarDays(dayStart, 1);
  return first < dayEnd && (first.getTime() === last.getTime() ? last >= dayStart : last > dayStart);
}

export function orderedTaskHierarchy(tasks: ConciergeTask[]) {
  const visible = new Set(tasks.map((task) => task.id));
  const visited = new Set<string>();
  const rows: { task: ConciergeTask; depth: number }[] = [];
  const children = new Map<string, ConciergeTask[]>();
  tasks.forEach((task) => {
    if (task.parent_task_id) children.set(task.parent_task_id, [...(children.get(task.parent_task_id) ?? []), task]);
  });
  function visit(task: ConciergeTask, depth: number) {
    if (visited.has(task.id)) return;
    visited.add(task.id);
    rows.push({ task, depth });
    children.get(task.id)?.forEach((child) => visit(child, depth + 1));
  }
  tasks.filter((task) => !task.parent_task_id || !visible.has(task.parent_task_id)).forEach((task) => visit(task, 0));
  tasks.forEach((task) => visit(task, 0));
  return rows;
}

export type TaskTimelineSpan = {
  start: Date;
  end: Date;
  impliedStart: boolean;
  running: boolean;
};

export function taskTimelineSpan(
  task: Pick<ConciergeTask, "kind" | "starts_at" | "ends_at" | "due_at" | "status" | "completed_at" | "created_at" | "work_date">,
  now: Date,
): TaskTimelineSpan | null {
  const { start: plannedStart, end: plannedEnd } = conciergeTaskInterval(task);
  const created = task.created_at ? new Date(task.created_at) : null;
  const start = plannedStart ?? (created && !Number.isNaN(created.getTime()) ? created : null) ?? plannedEnd;
  if (!start) return null;

  const closed = task.status === "completed" || task.status === "cancelled";
  const completed = task.completed_at ? new Date(task.completed_at) : null;
  let end: Date;
  let running = false;
  if (closed) {
    end = task.work_date && plannedStart && plannedEnd ? plannedEnd : completed && !Number.isNaN(completed.getTime()) ? completed : (plannedEnd ?? start);
  } else if (plannedEnd && plannedEnd > now) {
    end = plannedEnd;
  } else {
    end = now;
    running = true;
  }
  if (end < start) end = start;
  return { start, end, impliedStart: plannedStart === null, running };
}

export function taskTimelineColumns(span: TaskTimelineSpan, days: Date[]) {
  if (days.length === 0) return null;
  const first = startOfTaskCalendarDay(days[0]);
  const last = addTaskCalendarDays(startOfTaskCalendarDay(days[days.length - 1]), 1);
  if (span.end < first || span.start >= last) return null;
  const from = days.findIndex((day) => span.start < addTaskCalendarDays(startOfTaskCalendarDay(day), 1));
  let to = days.length - 1;
  for (let index = days.length - 1; index >= 0; index -= 1) {
    const dayStart = startOfTaskCalendarDay(days[index]);
    if (span.end > dayStart || (span.end.getTime() === span.start.getTime() && span.end >= dayStart)) {
      to = index;
      break;
    }
  }
  return { from: Math.max(from, 0), to: Math.max(to, Math.max(from, 0)), continuesBefore: span.start < first, continuesAfter: span.end >= last };
}
