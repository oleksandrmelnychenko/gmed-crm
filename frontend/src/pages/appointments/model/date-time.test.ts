import { describe, expect, it } from "vitest";

import {
  calendarRangeSlot,
  currentDateInput,
  normalizeAppointmentTimePair,
  serializeAppointmentTimes,
  inclusiveCalendarVisibleRange,
  initialCalendarVisibleRange,
  rescheduledAppointmentSlot,
  endOfWeekInput,
  startOfWeekInput,
  shiftAppointmentSlot,
  shiftLocalDateTime,
  toDateTimeLocalInput,
} from "./date-time";

describe("appointment time serialization", () => {
  it("preserves one-sided payload values but omits them from conflict pairs", () => {
    expect(serializeAppointmentTimes("09:00", "")).toEqual({
      timeStart: "09:00",
      timeEnd: null,
    });
    expect(normalizeAppointmentTimePair("09:00", "")).toEqual({
      timeStart: null,
      timeEnd: null,
    });
  });
});

describe("appointment calendar date ranges", () => {
  it("uses the Europe/Berlin clinic date", () => {
    expect(currentDateInput(new Date("2026-07-16T22:30:00Z"))).toBe(
      "2026-07-17",
    );
  });

  it("converts FullCalendar's exclusive end to an inclusive API range", () => {
    expect(
      inclusiveCalendarVisibleRange(
        new Date("2026-07-13T00:00:00"),
        new Date("2026-07-20T00:00:00"),
      ),
    ).toEqual({
      dateFrom: "2026-07-13",
      dateTo: "2026-07-19",
    });
  });

  it("builds stable initial ranges for day, week and month views", () => {
    expect(initialCalendarVisibleRange("timeGridDay", "2026-07-17")).toEqual({
      dateFrom: "2026-07-17",
      dateTo: "2026-07-17",
    });
    expect(initialCalendarVisibleRange("timeGridWeek", "2026-07-17")).toEqual({
      dateFrom: "2026-07-13",
      dateTo: "2026-07-19",
    });
    expect(initialCalendarVisibleRange("dayGridMonth", "2026-07-17")).toEqual({
      dateFrom: "2026-07-01",
      dateTo: "2026-07-31",
    });
  });

  it("uses Monday through Sunday for every weekly range", () => {
    expect(startOfWeekInput("2026-08-23")).toBe("2026-08-17");
    expect(endOfWeekInput("2026-08-23")).toBe("2026-08-23");
    expect(endOfWeekInput("2026-10-21")).toBe("2026-10-25");
  });

  it("uses the Berlin day, not the browser's, for today", () => {
    // 21:30Z is still 27 Sep in Berlin but already 28 Sep in Kyiv.
    expect(currentDateInput(new Date("2026-09-27T21:30:00Z"))).toBe("2026-09-27");
  });
});

describe("datetime-local values", () => {
  it("fills inputs with the Berlin wall clock of a timestamp", () => {
    expect(toDateTimeLocalInput("2026-09-27T21:30:00Z")).toBe("2026-09-27T23:30");
    expect(toDateTimeLocalInput("2026-01-15T08:00:00Z")).toBe("2026-01-15T09:00");
    expect(toDateTimeLocalInput(null)).toBe("");
    expect(toDateTimeLocalInput("nope")).toBe("");
  });
});

describe("follow-up slot presets", () => {
  it("moves start and end together and keeps the duration", () => {
    expect(shiftAppointmentSlot({ date: "2026-10-05", timeStart: "10:00", timeEnd: "11:00" }, { days: 7 }))
      .toMatchObject({ date: "2026-10-12", timeStart: "10:00", timeEnd: "11:00" });
    expect(shiftAppointmentSlot({ date: "2026-10-05", timeStart: "10:00:00", timeEnd: "11:30:00" }, { months: 6 }))
      .toMatchObject({ date: "2027-04-05", timeStart: "10:00", timeEnd: "11:30" });
  });

  it("shifts naive Berlin wall times without DST or browser-zone drift", () => {
    expect(shiftLocalDateTime("2026-03-28T02:30", { days: 1 })).toBe("2026-03-29T02:30");
    expect(shiftLocalDateTime("2026-10-24T09:00", { days: 1 })).toBe("2026-10-25T09:00");
    expect(shiftLocalDateTime("2026-01-31T09:00", { months: 1 })).toBe("2026-02-28T09:00");
    expect(shiftLocalDateTime("", { days: 1 })).toBe("");
  });

  it("leaves the end empty when the source has none", () => {
    expect(shiftAppointmentSlot({ date: "2026-10-05", timeStart: "10:00", timeEnd: null }, { months: 1 }))
      .toMatchObject({ date: "2026-11-05", timeStart: "10:00", timeEnd: "" });
  });
});

describe("calendarRangeSlot", () => {
  it("keeps a range inside one day on that day", () => {
    expect(
      calendarRangeSlot({
        start: new Date("2026-12-01T09:00:00"),
        end: new Date("2026-12-01T10:30:00"),
        allDay: false,
      }),
    ).toEqual({ date: "2026-12-01", endDate: "", timeStart: "09:00", timeEnd: "10:30" });
  });

  it("gives a range over midnight its end date", () => {
    expect(
      calendarRangeSlot({
        start: new Date("2026-12-01T20:00:00"),
        end: new Date("2026-12-02T10:00:00"),
        allDay: false,
      }),
    ).toEqual({ date: "2026-12-01", endDate: "2026-12-02", timeStart: "20:00", timeEnd: "10:00" });
  });

  it("reads the exclusive end of an all-day range", () => {
    // One day cell: the end is the next midnight.
    expect(
      calendarRangeSlot({
        start: new Date("2026-12-01T00:00:00"),
        end: new Date("2026-12-02T00:00:00"),
        allDay: true,
      }),
    ).toEqual({ date: "2026-12-01", endDate: "", timeStart: "", timeEnd: "" });
    expect(
      calendarRangeSlot({
        start: new Date("2026-12-01T00:00:00"),
        end: new Date("2026-12-04T00:00:00"),
        allDay: true,
      }),
    ).toEqual({ date: "2026-12-01", endDate: "2026-12-03", timeStart: "", timeEnd: "" });
    expect(
      calendarRangeSlot({ start: new Date("2026-12-01T00:00:00"), end: null, allDay: true }),
    ).toEqual({ date: "2026-12-01", endDate: "", timeStart: "", timeEnd: "" });
  });
});

describe("rescheduledAppointmentSlot", () => {
  const overnight = {
    date: "2026-12-01",
    end_date: "2026-12-02",
    time_start: "20:00",
    time_end: "10:00",
  };

  it("keeps the length of an overnight visit that was dragged to another day", () => {
    expect(
      rescheduledAppointmentSlot(overnight, {
        start: new Date("2026-12-03T20:00:00"),
        end: new Date("2026-12-04T10:00:00"),
        allDay: false,
      }),
    ).toEqual({ date: "2026-12-03", endDate: "2026-12-04", timeStart: "20:00", timeEnd: "10:00" });
    // The calendar gave no end: the visit's own length counts.
    expect(
      rescheduledAppointmentSlot(overnight, {
        start: new Date("2026-12-03T21:00:00"),
        end: null,
        allDay: false,
      }),
    ).toEqual({ date: "2026-12-03", endDate: "2026-12-04", timeStart: "21:00", timeEnd: "10:00" });
  });

  it("sets and clears the end date when a visit is resized over midnight and back", () => {
    const sameDay = { date: "2026-12-01", end_date: null, time_start: "20:00", time_end: "22:00" };
    expect(
      rescheduledAppointmentSlot(sameDay, {
        start: new Date("2026-12-01T20:00:00"),
        end: new Date("2026-12-02T01:30:00"),
        allDay: false,
      }),
    ).toMatchObject({ date: "2026-12-01", endDate: "2026-12-02", timeEnd: "01:30" });
    expect(
      rescheduledAppointmentSlot(overnight, {
        start: new Date("2026-12-01T20:00:00"),
        end: new Date("2026-12-01T23:00:00"),
        allDay: false,
      }),
    ).toMatchObject({ date: "2026-12-01", endDate: "", timeEnd: "23:00" });
  });

  it("moves an all-day visit over several days as a whole", () => {
    const stay = { date: "2026-12-01", end_date: "2026-12-03", time_start: null, time_end: null };
    expect(
      rescheduledAppointmentSlot(stay, {
        start: new Date("2026-12-08T00:00:00"),
        end: new Date("2026-12-11T00:00:00"),
        allDay: true,
      }),
    ).toEqual({ date: "2026-12-08", endDate: "2026-12-10", timeStart: "", timeEnd: "" });
  });

  it("leaves a visit of one day without an end date", () => {
    expect(
      rescheduledAppointmentSlot(
        { date: "2026-12-01", time_start: "09:00", time_end: null },
        { start: new Date("2026-12-02T11:00:00"), end: null, allDay: false },
      ),
    ).toEqual({ date: "2026-12-02", endDate: "", timeStart: "11:00", timeEnd: "" });
  });
});
