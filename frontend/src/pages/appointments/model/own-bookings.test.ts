import { describe, expect, it } from "vitest";

import { ownBookingsWaiting, ownInterpreterBookings, type OwnBookingRow } from "./own-bookings";

function row(patch: Partial<OwnBookingRow>): OwnBookingRow {
  return {
    id: "a",
    title: "Check up",
    date: "2026-12-01",
    time_start: "09:00",
    status: "planned",
    patient_name: "Vorname Nachname",
    interpreter_id: "me",
    interpreter_response: "pending",
    ...patch,
  };
}

describe("ownInterpreterBookings", () => {
  it("lists the interpreter's open visits, what waits for an answer first", () => {
    const bookings = ownInterpreterBookings(
      [
        row({ id: "accepted", interpreter_response: "accepted", date: "2026-12-01" }),
        row({ id: "declined", interpreter_response: "declined", date: "2026-11-30" }),
        row({ id: "late", interpreter_response: null, date: "2026-12-03" }),
        row({ id: "early", interpreter_response: "pending", date: "2026-12-02" }),
        row({ id: "question", interpreter_response: "discussion_requested" }),
        row({ id: "other", interpreter_id: "colleague" }),
        row({ id: "done", status: "completed" }),
        row({ id: "off", status: "cancelled" }),
        row({ id: "blocked", is_blocked: true }),
      ],
      "me",
    );
    expect(bookings.map((booking) => booking.id)).toEqual([
      "early",
      "late",
      "question",
      "accepted",
      "declined",
    ]);
    expect(ownBookingsWaiting(bookings)).toBe(2);
  });

  it("has nothing without a signed-in user", () => {
    expect(ownInterpreterBookings([row({})], null)).toEqual([]);
  });
});

describe("a booking that ends on a later day", () => {
  it("carries the end date, null for a visit of one day", () => {
    const [overnight, plain] = ownInterpreterBookings(
      [
        row({ id: "overnight", end_date: "2026-12-02", time_start: "20:00", time_end: "10:00" }),
        row({ id: "plain", date: "2026-12-05", end_date: null }),
      ],
      "me",
    );
    expect(overnight).toMatchObject({
      id: "overnight",
      date: "2026-12-01",
      endDate: "2026-12-02",
      timeStart: "20:00",
      timeEnd: "10:00",
    });
    expect(plain.endDate).toBeNull();
  });
});
