import type { EventInput } from "@fullcalendar/react";

import { isoToBerlinLocalInput } from "@/lib/app-time-zone";

import type { ConciergeTask } from "./model";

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
export function conciergeTaskCalendarEvent(task: ConciergeTask): EventInput | null {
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
    .map(conciergeTaskCalendarEvent)
    .filter((event): event is EventInput => event !== null);
}
