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

describe("concierge events on the phone's day list", () => {
  it("lists a running event on every day it covers", async () => {
    const { conciergeTaskAgendaDays } = await import("./calendar-tasks-model");
    const event = { start: "2026-12-20T10:00", end: "2026-12-23T12:00" };
    expect(conciergeTaskAgendaDays(event, "2026-12-21", "9999-12-31")).toEqual([
      { day: "2026-12-21", time: "00:00" },
      { day: "2026-12-22", time: "00:00" },
      { day: "2026-12-23", time: "00:00" },
    ]);
    expect(conciergeTaskAgendaDays(event, "2026-12-01", "2026-12-20")).toEqual([{ day: "2026-12-20", time: "10:00" }]);
    expect(conciergeTaskAgendaDays({ start: "2026-12-20T10:00", end: "2026-12-21T00:00" }, "2026-12-01", "2026-12-31"))
      .toEqual([{ day: "2026-12-20", time: "10:00" }]);
    expect(conciergeTaskAgendaDays({ start: "2026-12-20T10:00", end: undefined }, "2026-12-21", "2026-12-31")).toEqual([]);
  });
});

describe("moving a concierge task on the calendar", () => {
  it("lets him drag only a task he may change and has not finished", async () => {
    const { canMoveConciergeTask } = await import("./calendar-tasks-model");
    const own = task({ due_at: "2026-12-22T09:00:00Z", can_manage: true });
    expect(canMoveConciergeTask(own, "u1")).toBe(true);
    expect(conciergeTaskCalendarEvent(own, true)).toMatchObject({ editable: false, startEditable: true });
    expect(canMoveConciergeTask({ ...own, can_manage: false }, "u1")).toBe(false);
    expect(canMoveConciergeTask({ ...own, status: "completed" }, "u1")).toBe(false);
    expect(canMoveConciergeTask({ ...own, follows_service: true }, "u1")).toBe(false);
    expect(canMoveConciergeTask({ ...own, concierge_service_id: "s1" }, "u1")).toBe(false);
  });

  it("moves every date by the same step on the Berlin clock", async () => {
    const { rescheduledTaskFields, shiftTaskInstant } = await import("./calendar-tasks-model");
    // Across the change to winter time a day later is the same hour, not 24 h.
    expect(shiftTaskInstant("2026-10-24T08:00:00Z", { days: 1 })).toBe("2026-10-25T09:00:00.000Z");
    expect(shiftTaskInstant("2026-12-22T09:00:00Z", { milliseconds: 90 * 60_000 })).toBe("2026-12-22T10:30:00.000Z");
    expect(shiftTaskInstant(null, { days: 1 })).toBeNull();
    const moved = rescheduledTaskFields(
      task({
        kind: "event",
        starts_at: "2026-12-22T13:00:00Z",
        ends_at: "2026-12-22T14:30:00Z",
        reminder_at: "2026-12-22T12:00:00Z",
      }),
      { days: 2 },
    );
    expect(moved).toMatchObject({
      kind: "event",
      starts_at: "2026-12-24T13:00:00.000Z",
      ends_at: "2026-12-24T14:30:00.000Z",
      reminder_at: "2026-12-24T12:00:00.000Z",
      due_at: null,
    });
  });
});
