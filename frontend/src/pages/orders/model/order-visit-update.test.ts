import { describe, expect, it } from "vitest";

import type { AppointmentDetail } from "@/pages/appointments/model/types";

import { allDayDraftDurationForEnd, draftSpan, draftWithAllDay } from "./order-visit-planner";
import { draftFromVisit, visitDraftUnchanged, visitUpdatePayload } from "./order-visit-update";

function visit(patch: Partial<AppointmentDetail> = {}): AppointmentDetail {
  return {
    id: "a1",
    type: "medical",
    status: "planned",
    title: "Kardiologie",
    date: "2027-01-13",
    end_date: null,
    time_start: "08:30",
    time_end: "09:30",
    provider_id: "p1",
    provider_name: "DHSZ am Isarklinikum",
    doctor_id: null,
    recurrence_series_id: null,
    ...patch,
  } as AppointmentDetail;
}

describe("«Весь день» in the grid's visit editor", () => {
  it("marks a timed visit all-day: no times, all_day true, its days kept", () => {
    const detail = visit();
    const draft = { ...draftFromVisit(detail) };
    Object.assign(draft, draftWithAllDay(draft, true, draftFromVisit(detail)));
    expect(draft).toMatchObject({ allDay: true, start: 0, duration: 24 * 60 - 1 });
    expect(visitUpdatePayload(detail, draft)).toMatchObject({
      date: "2027-01-13",
      end_date: null,
      time_start: null,
      time_end: null,
      all_day: true,
    });
  });

  it("reads a stored stay over three days and clears the mark back to times", () => {
    const detail = visit({ all_day: true, time_start: null, time_end: null, end_date: "2027-01-15" });
    const draft = draftFromVisit(detail);
    expect(draft.allDay).toBe(true);
    expect(draftSpan(draft).end_date).toBe("2027-01-15");
    expect(visitDraftUnchanged(detail, draft)).toBe(true);
    expect(visitUpdatePayload(detail, draft)).toMatchObject({
      end_date: "2027-01-15",
      time_start: null,
      time_end: null,
      all_day: true,
    });

    const timed = { ...draft, ...draftWithAllDay(draft, false, draftFromVisit(detail)) };
    expect(visitUpdatePayload(detail, timed)).toMatchObject({
      date: "2027-01-13",
      end_date: "2027-01-15",
      time_start: "09:00",
      time_end: "10:00",
      all_day: false,
    });
  });

  it("gets its stored times back when the mark is cleared again", () => {
    const detail = visit();
    const marked = { ...draftFromVisit(detail), ...draftWithAllDay(draftFromVisit(detail), true) };
    const back = { ...marked, ...draftWithAllDay(marked, false, draftFromVisit(detail)) };
    expect(visitDraftUnchanged(detail, back)).toBe(true);
  });

  it("moves the last day of a stay", () => {
    expect(allDayDraftDurationForEnd({ date: "2027-01-13" }, "2027-01-14")).toEqual({
      duration: 2 * 24 * 60 - 1,
      problem: null,
    });
    expect(allDayDraftDurationForEnd({ date: "2027-01-13" }, "")).toEqual({ duration: 24 * 60 - 1, problem: null });
    expect(allDayDraftDurationForEnd({ date: "2027-01-13" }, "2027-01-12").problem).toBe("end_before_start");
  });
});
