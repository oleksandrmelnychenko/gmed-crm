import { describe, expect, it } from "vitest";

import { toCalendarEvent } from "./calendar-events";
import type { AppointmentListItem } from "./types";

function item(patch: Partial<AppointmentListItem>): AppointmentListItem {
  return {
    id: "appointment-1",
    title: "OP",
    date: "2026-12-01",
    time_start: "09:00",
    time_end: "10:00",
    type: "medical",
    status: "planned",
    patient_pid: "P-0030",
    patient_name: "Vorname Nachname",
    is_blocked: false,
    ...patch,
  } as AppointmentListItem;
}

describe("toCalendarEvent", () => {
  it("keeps a visit of one day on its day", () => {
    expect(toCalendarEvent(item({}), true)).toMatchObject({
      start: "2026-12-01T09:00",
      end: "2026-12-01T10:00",
      allDay: false,
    });
    expect(toCalendarEvent(item({ end_date: null }), true)).toMatchObject({
      start: "2026-12-01T09:00",
      end: "2026-12-01T10:00",
    });
    expect(toCalendarEvent(item({ time_end: null }), true).end).toBeUndefined();
  });

  it("ends an overnight visit on its end date", () => {
    expect(
      toCalendarEvent(
        item({ end_date: "2026-12-02", time_start: "20:00", time_end: "10:00" }),
        true,
      ),
    ).toMatchObject({
      start: "2026-12-01T20:00",
      end: "2026-12-02T10:00",
      allDay: false,
    });
  });

  it("ends an all-day visit over several days exclusively, on the day after", () => {
    expect(
      toCalendarEvent(item({ end_date: "2026-12-03", time_start: null, time_end: null }), true),
    ).toMatchObject({ start: "2026-12-01", end: "2026-12-04", allDay: true });
  });

  it("gives an all-day visit of one day no end", () => {
    const event = toCalendarEvent(item({ time_start: null, time_end: null }), true);
    expect(event).toMatchObject({ start: "2026-12-01", allDay: true });
    expect(event.end).toBeUndefined();
  });

  it("draws a restricted record with open logistics as a normal visit that cannot be moved", () => {
    const logistics = toCalendarEvent(
      item({ is_blocked: true, visibility_mode: "logistics", can_edit: false }),
      true,
    );
    expect(logistics.className).toBe("fc-apt-event-status-planned");
    expect(logistics.extendedProps).toMatchObject({ isBlocked: false });
    expect(logistics.editable).toBe(false);

    const masked = toCalendarEvent(item({ is_blocked: true }), true);
    expect(masked.className).toBe("fc-apt-event-blocked");
    expect(masked.extendedProps).toMatchObject({ isBlocked: true });
  });
});
