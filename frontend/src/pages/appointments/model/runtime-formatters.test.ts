import { describe, expect, it } from "vitest";

import {
  formatAppointmentDateLabel,
  formatAppointmentDaySlotLabel,
  formatAppointmentSlotLabel,
  formatInterpreterHours,
} from "./runtime-formatters";

describe("formatInterpreterHours", () => {
  it("writes interpreter hours with a decimal comma like the order lines", () => {
    expect(formatInterpreterHours("1.5")).toBe("1,5");
    expect(formatInterpreterHours("2.50")).toBe("2,5");
    expect(formatInterpreterHours(3)).toBe("3");
    expect(formatInterpreterHours("0.25")).toBe("0,25");
  });

  it("leaves empty or unreadable values as they are", () => {
    expect(formatInterpreterHours(null)).toBe("");
    expect(formatInterpreterHours("")).toBe("");
    expect(formatInterpreterHours("n/a")).toBe("n/a");
  });
});

describe("formatAppointmentSlotLabel", () => {
  const first = formatAppointmentDateLabel("2026-12-01");
  const second = formatAppointmentDateLabel("2026-12-02");
  const third = formatAppointmentDateLabel("2026-12-03");
  const sameDay = { date: "2026-12-01", time_start: "09:00", time_end: "10:00" };
  const overnight = {
    date: "2026-12-01",
    end_date: "2026-12-02",
    time_start: "20:00",
    time_end: "10:00",
  };
  const stay = { date: "2026-12-01", end_date: "2026-12-03", time_start: null, time_end: null };

  it("names the weekday and the day", () => {
    expect(first).toMatch(/^\S+, 01\.12\.2026$/);
  });

  it("keeps the wording of a visit of one day", () => {
    expect(formatAppointmentSlotLabel(sameDay)).toBe(`${first} · 09:00 - 10:00`);
    expect(formatAppointmentSlotLabel({ ...sameDay, end_date: null })).toBe(
      `${first} · 09:00 - 10:00`,
    );
    expect(formatAppointmentSlotLabel({ ...sameDay, time_end: null })).toBe(`${first} · 09:00`);
    expect(formatAppointmentSlotLabel({ ...sameDay, time_start: null, time_end: null })).toBe(first);
  });

  it("names both days of a visit that ends on a later day", () => {
    expect(formatAppointmentSlotLabel(overnight)).toBe(`${first} · 20:00 – ${second} 10:00`);
    expect(formatAppointmentSlotLabel(stay)).toBe(`${first} – ${third}`);
  });

  it("shows only the end under a later day of the visit", () => {
    expect(formatAppointmentDaySlotLabel(overnight, "2026-12-01")).toBe(
      formatAppointmentSlotLabel(overnight),
    );
    expect(formatAppointmentDaySlotLabel(overnight, "2026-12-02")).toMatch(
      new RegExp(`^(до|bis) ${second.replace(/\./g, "\\.")} 10:00$`),
    );
    expect(formatAppointmentDaySlotLabel(sameDay, "2026-12-01")).toBe(
      formatAppointmentSlotLabel(sameDay),
    );
  });
});
