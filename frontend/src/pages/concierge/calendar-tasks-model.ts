import type { EventInput } from "@fullcalendar/react";

import { addDaysToDateKey, berlinLocalInputToIso, isoToBerlinLocalInput } from "@/lib/app-time-zone";

import { canModifyConciergeTask, type ConciergeTask } from "./model";
import type { SaveConciergeOperationalItemInput } from "./task-event-dialog";

export const CONCIERGE_TASK_EVENT_PREFIX = "task:";

export type ConciergeTaskEventProps = {
  conciergeTask: true;
  taskKind: ConciergeTask["kind"];
  taskStatus: string;
  patientName: string;
  location: string;
};

export function conciergeTaskIdOfEvent(eventId: string | null | undefined): string | null {
  return eventId?.startsWith(CONCIERGE_TASK_EVENT_PREFIX)
    ? eventId.slice(CONCIERGE_TASK_EVENT_PREFIX.length)
    : null;
}

/**
 * A task of his own on the appointments calendar: an event spans its start
 * and end, a task sits on its deadline. Undated, cancelled and archived work
 * has no place on a day.
 */
export function conciergeTaskCalendarEvent(task: ConciergeTask, draggable = false): EventInput | null {
  if (task.archived_at || task.status === "cancelled") return null;
  const from = isoToBerlinLocalInput(task.starts_at);
  const due = isoToBerlinLocalInput(task.due_at);
  let start: string;
  let end: string;
  if (task.kind === "event") {
    start = from || due;
    end = isoToBerlinLocalInput(task.ends_at);
  } else if (from && due && from.slice(0, 10) === due.slice(0, 10)) {
    start = from;
    end = due;
  } else {
    // A task with days until its deadline sits on the deadline; as a span it
    // would cover every day in between.
    start = due || from;
    end = "";
  }
  if (!start) return null;
  return {
    id: `${CONCIERGE_TASK_EVENT_PREFIX}${task.id}`,
    title: task.title,
    start,
    end: end && end > start ? end : undefined,
    allDay: false,
    editable: false,
    // He drags a task he may change to another day or hour; its length stays.
    startEditable: draggable,
    className: task.status === "completed"
      ? "fc-apt-event-task fc-apt-event-task-done"
      : "fc-apt-event-task",
    extendedProps: {
      conciergeTask: true,
      taskKind: task.kind,
      taskStatus: task.status,
      patientName: task.patient_name ?? "",
      location: task.location ?? "",
    } satisfies ConciergeTaskEventProps,
  };
}

/** The days an event covers within a range, with the hour it shows on each; a midnight end adds no day. */
export function conciergeTaskAgendaDays(
  event: Pick<EventInput, "start" | "end">,
  from: string,
  to: string,
): { day: string; time: string }[] {
  const start = String(event.start ?? "");
  const end = String(event.end ?? "");
  const firstDay = start.slice(0, 10);
  if (!firstDay) return [];
  let lastDay = end ? end.slice(0, 10) : firstDay;
  if (lastDay > firstDay && end.slice(11, 16) === "00:00") lastDay = addDaysToDateKey(lastDay, -1);
  const days: { day: string; time: string }[] = [];
  for (let day = firstDay < from ? from : firstDay; day <= lastDay && day <= to; day = addDaysToDateKey(day, 1)) {
    days.push({ day, time: day === firstDay ? start.slice(11, 16) : "00:00" });
  }
  return days;
}

export type ConciergeTaskCalendarFilter = { patientId?: string; orderId?: string };

/** His own tasks, narrowed like the appointments by patient and order. */
export function conciergeCalendarTasks(
  tasks: ConciergeTask[],
  userId: string,
  filter: ConciergeTaskCalendarFilter = {},
): ConciergeTask[] {
  return tasks.filter((task) =>
    task.assigned_to === userId
    && (!filter.patientId || task.patient_id === filter.patientId)
    && (!filter.orderId || task.order_id === filter.orderId));
}

export function conciergeTaskCalendarEvents(
  tasks: ConciergeTask[],
  userId: string,
  filter: ConciergeTaskCalendarFilter = {},
): EventInput[] {
  return conciergeCalendarTasks(tasks, userId, filter)
    .map((task) => conciergeTaskCalendarEvent(task, canMoveConciergeTask(task, userId)))
    .filter((event): event is EventInput => event !== null);
}

/**
 * A finished task keeps its day, and a task of a booked service keeps the
 * time of the service, which the patient sees; the rest he moves when he may
 * change them.
 */
export function canMoveConciergeTask(task: ConciergeTask, userId: string): boolean {
  return task.status !== "completed"
    && !task.archived_at
    && !task.follows_service
    && !task.concierge_service_id
    && canModifyConciergeTask(task, userId, "concierge");
}

export type TaskMoveDelta = { years?: number; months?: number; days?: number; milliseconds?: number };

/** Moves an instant by whole days and a time of day on the Berlin clock. */
export function shiftTaskInstant(iso: string | null, delta: TaskMoveDelta): string | null {
  const local = isoToBerlinLocalInput(iso);
  if (!local) return null;
  const wall = new Date(`${local}:00Z`);
  wall.setUTCFullYear(wall.getUTCFullYear() + (delta.years ?? 0), wall.getUTCMonth() + (delta.months ?? 0));
  const moved = wall.getTime() + (delta.days ?? 0) * 86_400_000 + (delta.milliseconds ?? 0);
  return berlinLocalInputToIso(new Date(moved).toISOString().slice(0, 16));
}

/** The task as it is, with every date of it moved by the same step. */
export function rescheduledTaskFields(
  task: ConciergeTask,
  delta: TaskMoveDelta,
): SaveConciergeOperationalItemInput {
  return {
    kind: task.kind,
    title: task.title,
    note: task.note,
    concierge_service_id: task.concierge_service_id,
    due_at: shiftTaskInstant(task.due_at, delta),
    starts_at: shiftTaskInstant(task.starts_at, delta),
    ends_at: shiftTaskInstant(task.ends_at, delta),
    location: task.location,
    priority: task.priority,
    status: task.status,
    assigned_to: task.assigned_to,
    reminder_at: task.reminder_sent_at ? task.reminder_at : shiftTaskInstant(task.reminder_at, delta),
    task_audience: task.task_audience,
    patient_id: task.patient_id,
    provider_id: task.provider_id,
    project_id: task.project_id,
    external_assignee_type: task.external_assignee_type,
    external_assignee_name: task.external_assignee_name,
    external_assignee_phone: task.external_assignee_phone,
    external_assignee_email: task.external_assignee_email,
  };
}
