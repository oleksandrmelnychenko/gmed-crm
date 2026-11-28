import { describe, expect, it } from "vitest";

import {
  isPastPortalVisit,
  isUpcomingPortalAppointment,
  localCalendarDateInput,
  orderPortalVisits,
} from "./portal-appointment-visibility";
import type { PortalAppointmentItem } from "@/pages/patients/model/portal-shared";

const appointment = {
  id: "appointment-1",
  title: "Consultation",
  date: "2026-07-17",
  time_start: "09:00",
  time_end: "10:00",
  appointment_type: "medical",
  care_path_kind: "regular",
  status: "planned",
  location: null,
  category: null,
  provider_name: null,
  doctor_name: null,
  created_at: "2026-07-01T09:00:00Z",
} satisfies PortalAppointmentItem;

describe("portal appointment visibility", () => {
  it("formats the clinic calendar date in Europe/Berlin", () => {
    expect(localCalendarDateInput(new Date("2026-07-17T10:00:00Z"))).toBe(
      "2026-07-17",
    );
    expect(localCalendarDateInput(new Date("2026-07-16T22:30:00Z"))).toBe(
      "2026-07-17",
    );
  });

  it("keeps active future appointments and excludes terminal statuses", () => {
    expect(isUpcomingPortalAppointment(appointment, "2026-07-17")).toBe(true);
    expect(
      isUpcomingPortalAppointment(
        { ...appointment, status: "in_progress" },
        "2026-07-17",
      ),
    ).toBe(true);
    expect(
      isUpcomingPortalAppointment(
        { ...appointment, status: "completed" },
        "2026-07-17",
      ),
    ).toBe(false);
    expect(
      isUpcomingPortalAppointment(
        { ...appointment, status: "cancelled" },
        "2026-07-17",
      ),
    ).toBe(false);
  });

  it("drops a visit of today once it is over (global QA 2026-11-10)", () => {
    // 09:00–10:00: ahead in the morning, over in the afternoon.
    expect(isUpcomingPortalAppointment(appointment, "2026-07-17T08:30:00")).toBe(true);
    expect(isUpcomingPortalAppointment(appointment, "2026-07-17T09:30:00")).toBe(true);
    expect(isUpcomingPortalAppointment(appointment, "2026-07-17T10:00:00")).toBe(false);
    expect(isUpcomingPortalAppointment(appointment, "2026-07-17T16:15:00")).toBe(false);
    // Without an end the start decides; without any time the day counts.
    expect(
      isUpcomingPortalAppointment({ ...appointment, time_end: null }, "2026-07-17T09:01:00"),
    ).toBe(false);
    expect(
      isUpcomingPortalAppointment({ ...appointment, time_start: null, time_end: null }, "2026-07-17T23:00:00"),
    ).toBe(true);
    // A running visit stays; other days follow the date alone.
    expect(
      isUpcomingPortalAppointment({ ...appointment, status: "in_progress" }, "2026-07-17T16:15:00"),
    ).toBe(true);
    expect(isUpcomingPortalAppointment(appointment, "2026-07-16T23:59:00")).toBe(true);
    expect(isUpcomingPortalAppointment(appointment, "2026-07-18T00:01:00")).toBe(false);
  });
});

describe("portal visit list order (QA 2026-11-12 S3-16)", () => {
  const visit = (id: string, date: string, time_start: string | null, status = "planned") => ({
    id,
    date,
    time_start,
    time_end: null,
    status,
  });

  it("moves today's finished visit below the past line, newest first", () => {
    const now = "2026-11-12T14:00:00";
    const { items, firstPastIndex } = orderPortalVisits(
      [
        visit("today-morning", "2026-11-12", "09:00:00"),
        visit("today-afternoon", "2026-11-12", "16:00:00"),
        visit("tomorrow", "2026-11-13", "10:00:00"),
        visit("yesterday", "2026-11-11", "10:00:00"),
      ],
      now,
    );
    expect(items.map((item) => item.id)).toEqual(["today-afternoon", "tomorrow", "today-morning", "yesterday"]);
    expect(firstPastIndex).toBe(2);
  });

  it("keeps a running visit and one without a time ahead", () => {
    const now = "2026-11-12T14:00:00";
    expect(isPastPortalVisit(visit("running", "2026-11-12", "09:00:00", "in_progress"), now)).toBe(false);
    expect(isPastPortalVisit(visit("no-time", "2026-11-12", null), now)).toBe(false);
    expect(orderPortalVisits([visit("tomorrow", "2026-11-13", null)], now).firstPastIndex).toBe(-1);
  });
});

describe("a portal visit that ends on a later day", () => {
  // 17.07 20:00 → 18.07 10:00.
  const overnight = {
    ...appointment,
    end_date: "2026-07-18",
    time_start: "20:00",
    time_end: "10:00",
  };
  // 17.07 → 19.07 without times.
  const stay = { ...appointment, end_date: "2026-07-19", time_start: null, time_end: null };

  it("stays ahead until its end on the last day has passed", () => {
    expect(isUpcomingPortalAppointment(overnight, "2026-07-17T23:30:00")).toBe(true);
    expect(isUpcomingPortalAppointment(overnight, "2026-07-18T09:59:00")).toBe(true);
    expect(isUpcomingPortalAppointment(overnight, "2026-07-18T10:00:00")).toBe(false);
    expect(isPastPortalVisit(overnight, "2026-07-18T00:30:00")).toBe(false);
    expect(isPastPortalVisit(overnight, "2026-07-18T09:59:00")).toBe(false);
    expect(isPastPortalVisit(overnight, "2026-07-18T10:00:00")).toBe(true);
    expect(isPastPortalVisit(overnight, "2026-07-19T08:00:00")).toBe(true);
  });

  it("counts a visit without times until the end of its last day", () => {
    expect(isPastPortalVisit(stay, "2026-07-18T12:00:00")).toBe(false);
    expect(isPastPortalVisit(stay, "2026-07-19T23:00:00")).toBe(false);
    expect(isPastPortalVisit(stay, "2026-07-20T00:01:00")).toBe(true);
    expect(isUpcomingPortalAppointment(stay, "2026-07-19T23:00:00")).toBe(true);
    expect(isUpcomingPortalAppointment(stay, "2026-07-20T00:01:00")).toBe(false);
  });

  it("puts a visit that began yesterday above the past line while it runs", () => {
    const visits = [
      { ...appointment, id: "morning", date: "2026-07-18", time_start: "08:00", time_end: "08:30" },
      { ...overnight, id: "overnight" },
    ];
    expect(orderPortalVisits(visits, "2026-07-18T09:00:00")).toMatchObject({
      firstPastIndex: 1,
      items: [{ id: "overnight" }, { id: "morning" }],
    });
    // Over at 10:00 of its last day: today's finished visits, newest first.
    const later = orderPortalVisits(visits, "2026-07-18T11:00:00");
    expect(later.firstPastIndex).toBe(0);
    expect(later.items.map((item) => item.id)).toEqual(["overnight", "morning"]);
  });
});
