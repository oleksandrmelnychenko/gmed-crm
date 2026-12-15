import { describe, expect, it } from "vitest";

import { appWallClockToInstant } from "@/lib/app-time-zone";

import {
  formatAppointmentVideoCallSummary,
  formatVideoCallDurationSeconds,
  isOnlineAppointmentAllowed,
  isWithinAppointmentCallWindow,
} from "./appointment-window";

describe("isOnlineAppointmentAllowed", () => {
  it("allows timed medical and non_medical appointments only", () => {
    expect(
      isOnlineAppointmentAllowed({
        appointmentType: "medical",
        allDay: false,
        timeStart: "10:00",
        timeEnd: "10:30",
      }),
    ).toBe(true);
    expect(
      isOnlineAppointmentAllowed({
        appointmentType: "non_medical",
        allDay: false,
        timeStart: "14:00",
        timeEnd: "15:00",
      }),
    ).toBe(true);
    expect(
      isOnlineAppointmentAllowed({
        appointmentType: "internal",
        allDay: false,
        timeStart: "10:00",
        timeEnd: "10:30",
      }),
    ).toBe(false);
    expect(
      isOnlineAppointmentAllowed({
        appointmentType: "medical",
        allDay: true,
        timeStart: "10:00",
        timeEnd: "10:30",
      }),
    ).toBe(false);
    expect(
      isOnlineAppointmentAllowed({
        appointmentType: "medical",
        allDay: false,
        timeStart: "10:00",
        timeEnd: "",
      }),
    ).toBe(false);
  });
});

describe("isWithinAppointmentCallWindow", () => {
  const winterAppointment = {
    date: "2026-12-15",
    end_date: null,
    time_start: "10:00:00",
    time_end: "11:00:00",
    all_day: false,
    is_online: true,
    status: "confirmed",
  };

  it("enforces [start - 15 min, end + 60 min] in Europe/Berlin", () => {
    const before = appWallClockToInstant(2026, 12, 15, 9, 44, 59).getTime();
    const atOpen = appWallClockToInstant(2026, 12, 15, 9, 45, 0).getTime();
    const during = appWallClockToInstant(2026, 12, 15, 10, 30, 0).getTime();
    const atClose = appWallClockToInstant(2026, 12, 15, 12, 0, 0).getTime();
    const after = appWallClockToInstant(2026, 12, 15, 12, 0, 1).getTime();

    expect(isWithinAppointmentCallWindow(winterAppointment, before)).toBe(false);
    expect(isWithinAppointmentCallWindow(winterAppointment, atOpen)).toBe(true);
    expect(isWithinAppointmentCallWindow(winterAppointment, during)).toBe(true);
    expect(isWithinAppointmentCallWindow(winterAppointment, atClose)).toBe(true);
    expect(isWithinAppointmentCallWindow(winterAppointment, after)).toBe(false);
  });

  it("rejects cancelled, offline, or all-day appointments", () => {
    const during = appWallClockToInstant(2026, 12, 15, 10, 30, 0).getTime();
    expect(isWithinAppointmentCallWindow({ ...winterAppointment, status: "cancelled" }, during)).toBe(false);
    expect(isWithinAppointmentCallWindow({ ...winterAppointment, is_online: false }, during)).toBe(false);
    expect(isWithinAppointmentCallWindow({ ...winterAppointment, all_day: true }, during)).toBe(false);
  });
});

describe("formatAppointmentVideoCallSummary", () => {
  it("formats active and ended appointment video calls without Ukrainian letters", () => {
    expect(formatVideoCallDurationSeconds(75)).toBe("01:15");
    expect(formatVideoCallDurationSeconds(3665)).toBe("1:01:05");

    expect(
      formatAppointmentVideoCallSummary(
        { id: "c1", state: "active", ended_at: null, end_reason: null, duration_seconds: null },
        "ru",
      ),
    ).toBe("Видеозвонок идёт");
    expect(
      formatAppointmentVideoCallSummary(
        { id: "c1", state: "ended", ended_at: "2026-12-15T10:15:00Z", end_reason: "completed", duration_seconds: 125 },
        "de",
      ),
    ).toBe("Videoanruf: beendet · 02:05");

    for (const lang of ["ru", "de", "en", "es"] as const) {
      for (const reason of ["completed", "missed", "declined", "staff_left", "timeout", "appointment_changed"] as const) {
        const line = formatAppointmentVideoCallSummary(
          { id: "c1", state: "ended", ended_at: "2026-12-15T10:15:00Z", end_reason: reason, duration_seconds: 60 },
          lang,
        );
        expect(line).not.toMatch(/[іїєґІЇЄҐ]/);
      }
    }
  });
});
