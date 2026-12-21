import { describe, expect, it } from "vitest";

import {
  conciergeTaskCalendarEvent,
  conciergeTaskCalendarEvents,
  conciergeTaskIdOfEvent,
} from "./calendar-tasks-model";
import type { ConciergeTask } from "./model";

function task(overrides: Partial<ConciergeTask>): ConciergeTask {
  return {
    id: "t1",
    title: "Meet the driver",
    kind: "task",
    status: "open",
    assigned_to: "me",
    starts_at: null,
    ends_at: null,
    due_at: null,
    archived_at: null,
    patient_name: "Anna Portal",
    location: "BER Terminal 1",
    ...overrides,
  } as ConciergeTask;
}

describe("concierge tasks on the appointments calendar", () => {
  it("puts an event on its Berlin start and end", () => {
    const event = conciergeTaskCalendarEvent(task({
      kind: "event",
      starts_at: "2026-12-22T13:00:00Z",
      ends_at: "2026-12-22T14:30:00Z",
    }));
    expect(event).toMatchObject({
      id: "task:t1",
      start: "2026-12-22T14:00",
      end: "2026-12-22T15:30",
      editable: false,
      className: "fc-apt-event-task",
    });
    expect(event?.extendedProps).toMatchObject({ conciergeTask: true, patientName: "Anna Portal" });
  });

  it("puts a task on its deadline", () => {
    expect(conciergeTaskCalendarEvent(task({ due_at: "2026-07-01T08:00:00Z" })))
      .toMatchObject({ start: "2026-07-01T10:00", end: undefined });
    expect(conciergeTaskCalendarEvent(task({ starts_at: "2026-07-01T07:00:00Z", due_at: "2026-07-01T08:00:00Z" })))
      .toMatchObject({ start: "2026-07-01T09:00", end: "2026-07-01T10:00" });
    expect(conciergeTaskCalendarEvent(task({ starts_at: "2026-06-01T08:00:00Z", due_at: "2026-07-01T08:00:00Z" })))
      .toMatchObject({ start: "2026-07-01T10:00", end: undefined });
  });

  it("marks finished work and leaves out undated, cancelled and archived work", () => {
    expect(conciergeTaskCalendarEvent(task({ due_at: "2026-07-01T08:00:00Z", status: "completed" }))?.className)
      .toBe("fc-apt-event-task fc-apt-event-task-done");
    expect(conciergeTaskCalendarEvent(task({}))).toBeNull();
    expect(conciergeTaskCalendarEvent(task({ due_at: "2026-07-01T08:00:00Z", status: "cancelled" }))).toBeNull();
    expect(conciergeTaskCalendarEvent(task({ due_at: "2026-07-01T08:00:00Z", archived_at: "2026-07-02T08:00:00Z" }))).toBeNull();
  });

  it("keeps only his own tasks and tells a task from an appointment", () => {
    const rows = [
      task({ id: "a", due_at: "2026-07-01T08:00:00Z" }),
      task({ id: "b", due_at: "2026-07-01T08:00:00Z", assigned_to: "someone" }),
    ];
    expect(conciergeTaskCalendarEvents(rows, "me").map((event) => event.id)).toEqual(["task:a"]);
    const scoped = [
      task({ id: "a", due_at: "2026-07-01T08:00:00Z", patient_id: "p1", order_id: "o1" }),
      task({ id: "c", due_at: "2026-07-01T08:00:00Z", patient_id: "p1", order_id: "o2" }),
      task({ id: "d", due_at: "2026-07-01T08:00:00Z", patient_id: "p2", order_id: null }),
    ];
    expect(conciergeTaskCalendarEvents(scoped, "me", { patientId: "p1" }).map((event) => event.id))
      .toEqual(["task:a", "task:c"]);
    expect(conciergeTaskCalendarEvents(scoped, "me", { orderId: "o2" }).map((event) => event.id))
      .toEqual(["task:c"]);
    expect(conciergeTaskIdOfEvent("task:a")).toBe("a");
    expect(conciergeTaskIdOfEvent("0b1c")).toBeNull();
  });
});
