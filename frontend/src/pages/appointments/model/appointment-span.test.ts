import { describe, expect, it } from "vitest";

import {
  APPOINTMENT_MAX_EXTRA_DAYS,
  appointmentContinuationLabel,
  appointmentCoversDay,
  appointmentDaySegment,
  appointmentDays,
  appointmentDurationMinutes,
  appointmentEndDateBounds,
  appointmentEndDateProblem,
  appointmentEndFromDuration,
  appointmentEndPoint,
  appointmentLastDay,
  appointmentListDays,
  appointmentSpansOverlap,
  appointmentTouchesRange,
  hasValidAppointmentSpanTimes,
  isMultiDayAppointment,
  moveAppointmentFormDate,
  multiDayAppointmentLabel,
  normalizeAppointmentEndDate,
} from "./appointment-span";

/** An operation with an overnight stay: 01.12 20:00 → 02.12 10:00. */
const overnight = {
  date: "2026-12-01",
  end_date: "2026-12-02",
  time_start: "20:00",
  time_end: "10:00",
};
/** A hospital stay without times: 01.12 → 03.12. */
const stay = { date: "2026-12-01", end_date: "2026-12-03", time_start: null, time_end: null };
const sameDay = { date: "2026-12-01", end_date: null, time_start: "09:00", time_end: "10:00" };

const plainDay = (day: string) => day.split("-").reverse().join(".");

describe("the days of a visit", () => {
  it("ends an overnight visit on its end date", () => {
    expect(appointmentLastDay(overnight)).toBe("2026-12-02");
    expect(isMultiDayAppointment(overnight)).toBe(true);
    expect(appointmentDays(overnight)).toEqual(["2026-12-01", "2026-12-02"]);
    expect(appointmentDurationMinutes(overnight)).toBe(14 * 60);
  });

  it("gives a visit without times each of its days", () => {
    expect(appointmentDays(stay)).toEqual(["2026-12-01", "2026-12-02", "2026-12-03"]);
    expect(appointmentDurationMinutes(stay)).toBeNull();
    expect(appointmentCoversDay(stay, "2026-12-02")).toBe(true);
    expect(appointmentCoversDay(stay, "2026-12-04")).toBe(false);
  });

  it("leaves a visit of one day as it was", () => {
    expect(appointmentLastDay(sameDay)).toBe("2026-12-01");
    expect(isMultiDayAppointment(sameDay)).toBe(false);
    expect(appointmentDays(sameDay)).toEqual(["2026-12-01"]);
    expect(appointmentDurationMinutes(sameDay)).toBe(60);
    // The key may be missing, and an end date on the first day is no end date.
    expect(isMultiDayAppointment({ date: "2026-12-01" })).toBe(false);
    expect(isMultiDayAppointment({ date: "2026-12-01", end_date: "2026-12-01" })).toBe(false);
  });

  it("finds a visit that began before a window and still runs in it", () => {
    expect(appointmentTouchesRange(overnight, "2026-12-02", "2026-12-08")).toBe(true);
    expect(appointmentTouchesRange(overnight, "2026-12-03", "2026-12-08")).toBe(false);
    expect(appointmentTouchesRange(sameDay, "2026-12-02", "2026-12-08")).toBe(false);
  });
});

describe("appointmentDaySegment", () => {
  it("cuts an overnight visit at midnight", () => {
    expect(appointmentDaySegment(overnight, "2026-12-01")).toEqual({
      start: 20 * 60,
      end: 24 * 60,
      startsHere: true,
      endsHere: false,
    });
    expect(appointmentDaySegment(overnight, "2026-12-02")).toEqual({
      start: 0,
      end: 10 * 60,
      startsHere: false,
      endsHere: true,
    });
    expect(appointmentDaySegment(overnight, "2026-12-03")).toBeNull();
  });

  it("takes the days in between and the days of a visit without times in full", () => {
    const long = { ...overnight, end_date: "2026-12-03" };
    expect(appointmentDaySegment(long, "2026-12-02")).toMatchObject({ start: 0, end: 24 * 60 });
    expect(appointmentDaySegment(stay, "2026-12-03")).toEqual({
      start: 0,
      end: 24 * 60,
      startsHere: false,
      endsHere: true,
    });
  });

  it("keeps the segment of a visit of one day", () => {
    expect(appointmentDaySegment(sameDay, "2026-12-01")).toEqual({
      start: 9 * 60,
      end: 10 * 60,
      startsHere: true,
      endsHere: true,
    });
  });

  it("has nothing on the last day of a visit that ends at midnight", () => {
    const untilMidnight = { ...overnight, time_end: "00:00" };
    expect(appointmentDaySegment(untilMidnight, "2026-12-02")).toBeNull();
    expect(appointmentListDays(untilMidnight)).toEqual(["2026-12-01"]);
  });
});

describe("appointmentListDays", () => {
  it("lists a visit under each of its days inside the loaded window", () => {
    expect(appointmentListDays(stay)).toEqual(["2026-12-01", "2026-12-02", "2026-12-03"]);
    expect(appointmentListDays(stay, { dateFrom: "2026-12-02", dateTo: "2026-12-02" })).toEqual([
      "2026-12-02",
    ]);
    // A visit of one day is never dropped by the window.
    expect(appointmentListDays(sameDay, { dateFrom: "2026-12-05" })).toEqual(["2026-12-01"]);
  });
});

describe("appointmentSpansOverlap", () => {
  it("sees an overlap across midnight", () => {
    const morning = { date: "2026-12-02", time_start: "09:00", time_end: "09:30" };
    const lateEvening = { date: "2026-12-01", time_start: "22:00", time_end: "23:00" };
    const nextNoon = { date: "2026-12-02", time_start: "12:00", time_end: "13:00" };
    expect(appointmentSpansOverlap(overnight, morning)).toBe(true);
    expect(appointmentSpansOverlap(morning, overnight)).toBe(true);
    expect(appointmentSpansOverlap(overnight, lateEvening)).toBe(true);
    expect(appointmentSpansOverlap(overnight, nextNoon)).toBe(false);
  });

  it("does not count a visit that ends exactly when the other starts", () => {
    const after = { date: "2026-12-02", time_start: "10:00", time_end: "11:00" };
    const before = { date: "2026-12-01", time_start: "19:00", time_end: "20:00" };
    expect(appointmentSpansOverlap(overnight, after)).toBe(false);
    expect(appointmentSpansOverlap(before, overnight)).toBe(false);
  });

  it("blocks every day of a visit without times", () => {
    expect(
      appointmentSpansOverlap(stay, { date: "2026-12-03", time_start: "23:00", time_end: "23:30" }),
    ).toBe(true);
    expect(
      appointmentSpansOverlap(stay, { date: "2026-12-04", time_start: "00:00", time_end: "01:00" }),
    ).toBe(false);
  });
});

describe("the end of a visit", () => {
  it("moves an end past midnight to the next day", () => {
    expect(appointmentEndFromDuration("2026-12-01", 20 * 60, 14 * 60)).toEqual({
      endDate: "2026-12-02",
      timeEnd: "10:00",
    });
    expect(appointmentEndFromDuration("2026-12-01", 9 * 60, 60)).toEqual({
      endDate: null,
      timeEnd: "10:00",
    });
    expect(appointmentEndFromDuration("2026-12-01", 23 * 60, 60)).toEqual({
      endDate: "2026-12-02",
      timeEnd: "00:00",
    });
  });

  it("is over on its last day", () => {
    expect(appointmentEndPoint(overnight)).toEqual({ day: "2026-12-02", time: "10:00" });
    expect(appointmentEndPoint(stay)).toEqual({ day: "2026-12-03", time: "" });
    expect(appointmentEndPoint(sameDay)).toEqual({ day: "2026-12-01", time: "10:00" });
    // One day, a start and no end: the start counts.
    expect(appointmentEndPoint({ date: "2026-12-01", time_start: "09:00" })).toEqual({
      day: "2026-12-01",
      time: "09:00",
    });
  });
});

describe("the end date of a form", () => {
  it("is null unless it is a later day", () => {
    expect(normalizeAppointmentEndDate("2026-12-01", "")).toBeNull();
    expect(normalizeAppointmentEndDate("2026-12-01", "2026-12-01")).toBeNull();
    expect(normalizeAppointmentEndDate("2026-12-01", "2026-11-30")).toBeNull();
    expect(normalizeAppointmentEndDate("2026-12-01", "2026-12-02")).toBe("2026-12-02");
  });

  it("names an end before the start and a span that is too long", () => {
    expect(appointmentEndDateProblem("2026-12-01", "")).toBeNull();
    expect(appointmentEndDateProblem("2026-12-01", "2026-12-02")).toBeNull();
    expect(appointmentEndDateProblem("2026-12-01", "2026-11-30")).toBe("end_before_start");
    expect(appointmentEndDateProblem("2026-12-01", "2027-01-30")).toBeNull();
    expect(appointmentEndDateProblem("2026-12-01", "2027-01-31")).toBe("span_too_long");
    expect(APPOINTMENT_MAX_EXTRA_DAYS).toBe(60);
  });

  it("accepts an end time before the start only on a later day", () => {
    expect(hasValidAppointmentSpanTimes("2026-12-01", "2026-12-02", "20:00", "10:00")).toBe(true);
    expect(hasValidAppointmentSpanTimes("2026-12-01", "", "20:00", "10:00")).toBe(false);
    expect(hasValidAppointmentSpanTimes("2026-12-01", "2026-12-01", "20:00", "10:00")).toBe(false);
    expect(hasValidAppointmentSpanTimes("2026-12-01", "", "09:00", "10:00")).toBe(true);
    expect(hasValidAppointmentSpanTimes("2026-12-01", "2026-12-03", "", "")).toBe(true);
    expect(hasValidAppointmentSpanTimes("2026-12-01", "2026-12-03", "09:00", "")).toBe(false);
  });

  it("offers the days from the visit's day up to the longest span", () => {
    expect(appointmentEndDateBounds("2026-12-01")).toEqual({
      min: "2026-12-01",
      max: "2027-01-30",
    });
    expect(appointmentEndDateBounds("")).toEqual({});
  });

  it("drops an end date the day reached or passed", () => {
    const form = { date: "2026-12-01", endDate: "2026-12-03", title: "OP" };
    expect(moveAppointmentFormDate(form, "2026-12-02")).toEqual({
      date: "2026-12-02",
      endDate: "2026-12-03",
      title: "OP",
    });
    expect(moveAppointmentFormDate(form, "2026-12-03").endDate).toBe("");
    expect(moveAppointmentFormDate(form, "2026-12-10").endDate).toBe("");
    // A cleared day keeps what was entered.
    expect(moveAppointmentFormDate(form, "").endDate).toBe("2026-12-03");
  });
});

describe("how a visit over several days reads", () => {
  it("names both days and both times", () => {
    expect(multiDayAppointmentLabel(overnight, plainDay)).toBe(
      "01.12.2026 · 20:00 – 02.12.2026 10:00",
    );
    expect(multiDayAppointmentLabel({ ...overnight, time_end: "10:00:00" }, plainDay)).toBe(
      "01.12.2026 · 20:00 – 02.12.2026 10:00",
    );
  });

  it("names only the days of a visit without times", () => {
    expect(multiDayAppointmentLabel(stay, plainDay)).toBe("01.12.2026 – 03.12.2026");
  });

  it("shows the end on a later day", () => {
    expect(appointmentContinuationLabel(overnight, plainDay, "до")).toBe("до 02.12.2026 10:00");
    expect(appointmentContinuationLabel(stay, plainDay, "bis")).toBe("bis 03.12.2026");
  });
});
