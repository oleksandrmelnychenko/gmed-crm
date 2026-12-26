import { describe, expect, it } from "vitest";

import { appDateKey } from "@/lib/app-time-zone";

import {
  canRecordTaskWorkLog,
  formatSpentMinutes,
  rebaseTaskWorkLogDraft,
  sameTaskWorkLog,
  taskExpenseTotals,
  taskWorkLogDraft,
  taskWorkLogInput,
  wholeNumberInput,
  withWorkTime,
  workLogMoments,
} from "./task-work-log-model";

describe("concierge task work log", () => {
  it("prefills the form from the task and sends the same record back", () => {
    const draft = taskWorkLogDraft({
      service_type: "transfer",
      service_details: { pickup_place: "BER", dropoff_place: "Charité", flight_number: "LH 123" },
      work_summary: "Встретил",
      spent_minutes: 135,
      mileage_km: 42,
      work_date: "2026-12-20",
      work_from: "12:00",
      work_to: "14:15",
    });
    expect(draft.hours).toBe("2");
    expect(draft.minutes).toBe("15");
    expect(taskWorkLogInput(draft)).toEqual({
      ok: true,
      input: {
        service_type: "transfer",
        details: { pickup_place: "BER", dropoff_place: "Charité", flight_number: "LH 123" },
        work_summary: "Встретил",
        spent_minutes: 135,
        mileage_km: 42,
        work_date: "2026-12-20",
        work_from: "12:00",
        work_to: "14:15",
      },
    });
  });

  it("sends nulls for an empty form and only the details of the chosen type", () => {
    const empty = taskWorkLogInput(taskWorkLogDraft(null));
    expect(empty).toEqual({
      ok: true,
      input: { service_type: null, details: null, work_summary: null, spent_minutes: null, mileage_km: null, work_date: null, work_from: null, work_to: null },
    });
    const draft = taskWorkLogDraft(null);
    const purchase = taskWorkLogInput({
      ...draft,
      serviceType: "purchase",
      details: { ...draft.details, pickup_place: "BER", purchased_items: " Ibuprofen " },
      minutes: "45",
    });
    expect(purchase.ok && purchase.input).toEqual({
      service_type: "purchase",
      details: { purchased_items: "Ibuprofen" },
      work_summary: null,
      spent_minutes: 45,
      mileage_km: null,
      work_date: appDateKey(),
      work_from: null,
      work_to: null,
    });
    expect(empty.ok && purchase.ok && sameTaskWorkLog(empty.input, purchase.input)).toBe(false);
    expect(empty.ok && sameTaskWorkLog(empty.input, { ...empty.input, details: {} })).toBe(true);
  });

  it("refuses values the server would refuse", () => {
    const draft = taskWorkLogDraft(null);
    expect(taskWorkLogInput({ ...draft, hours: "1667" })).toEqual({ ok: false, field: "time" });
    expect(taskWorkLogInput({ ...draft, mileageKm: "100001" })).toEqual({ ok: false, field: "mileage" });
    expect(taskWorkLogInput({ ...draft, mileageKm: "100000" }).ok).toBe(true);
    expect(wholeNumberInput("1,5e3-", 4)).toBe("153");
  });

  it("works out the third of start, end and duration", () => {
    const draft = taskWorkLogDraft(null);
    expect(withWorkTime({ ...draft, workFrom: "12:00" }, { workTo: "13:00" })).toMatchObject({ hours: "1", minutes: "0" });
    expect(withWorkTime({ ...draft, workFrom: "23:30" }, { workTo: "01:00" })).toMatchObject({ hours: "1", minutes: "30" });
    expect(withWorkTime({ ...draft, workFrom: "12:00" }, { hours: "2" })).toMatchObject({ workTo: "14:00" });
    expect(withWorkTime({ ...draft, hours: "2" }, { workFrom: "12:00" })).toMatchObject({ workTo: "14:00" });
    expect(withWorkTime(draft, { hours: "2" })).toMatchObject({ workFrom: "", workTo: "", hours: "2" });
    const full = { ...draft, workFrom: "12:00", workTo: "13:00", hours: "1", minutes: "0" };
    expect(withWorkTime(full, { workTo: "" })).toMatchObject({ workFrom: "12:00", workTo: "", hours: "1" });
    expect(withWorkTime(full, { hours: "30" })).toMatchObject({ workFrom: "", workTo: "" });
  });

  it("needs a day for the work and a whole clock", () => {
    const draft = { ...taskWorkLogDraft(null), hours: "1" };
    expect(taskWorkLogInput({ ...draft, workDate: "" })).toEqual({ ok: false, field: "date" });
    expect(taskWorkLogInput({ ...draft, workDate: "2999-01-01" })).toEqual({ ok: false, field: "date" });
    expect(taskWorkLogInput({ ...draft, workFrom: "12:00" })).toEqual({ ok: false, field: "clock" });
    expect(workLogMoments({ workDate: "2026-12-31", workFrom: "23:30", workTo: "01:00" })).toEqual({ start: "2026-12-31T23:30", end: "2027-01-01T01:00" });
    expect(workLogMoments({ workDate: "2026-12-31", workFrom: "", workTo: "" })).toEqual({ start: "", end: "" });
  });

  it("keeps what was typed and takes the rest from the newer record", () => {
    const initial = taskWorkLogDraft({ work_summary: "Alt", spent_minutes: 75, mileage_km: 10 });
    const fresh = taskWorkLogDraft({ work_summary: "Neu", spent_minutes: 130, mileage_km: 20, service_details: { flight_number: "LH 1" } });
    const merged = rebaseTaskWorkLogDraft({ ...initial, minutes: "30" }, initial, fresh);
    // Hours and minutes are one value: a typed minute does not mix with a foreign hour.
    expect(merged).toMatchObject({ workSummary: "Neu", hours: "1", minutes: "30", mileageKm: "20", details: { flight_number: "LH 1" } });
  });

  it("is written by the assignee, and by the creator unless a colleague does the task", () => {
    expect(canRecordTaskWorkLog(null, "u-1")).toBe(true);
    expect(canRecordTaskWorkLog({ assigned_to: "u-1", assigned_by: "u-2" }, "u-1")).toBe(true);
    expect(canRecordTaskWorkLog({ assigned_to: "u-3", assigned_by: "u-2" }, "u-1")).toBe(false);
    expect(canRecordTaskWorkLog({ assigned_to: "u-2", assigned_by: "u-1", assigned_to_role: "patient_manager" }, "u-1")).toBe(true);
    expect(canRecordTaskWorkLog({ assigned_to: "u-2", assigned_by: "u-1", assigned_to_role: "concierge" }, "u-1")).toBe(false);
    expect(canRecordTaskWorkLog(null, null)).toBe(false);
  });

  it("writes the spent time in words", () => {
    expect(formatSpentMinutes(135, "ru")).toBe("2 ч 15 мин");
    expect(formatSpentMinutes(135, "de")).toBe("2 Std. 15 Min.");
    expect(formatSpentMinutes(120, "ru")).toBe("2 ч");
    expect(formatSpentMinutes(0, "de")).toBe("0 Min.");
    expect(formatSpentMinutes(null, "ru")).toBeNull();
  });

  it("sums gross amounts per currency without rejected and reversed expenses", () => {
    expect(taskExpenseTotals([
      { status: "posted", amount_gross: "10.10", currency: "EUR" },
      { status: "pending_review", amount_gross: "0.20", currency: "EUR" },
      { status: "rejected", amount_gross: "99.00", currency: "EUR" },
      { status: "reversed", amount_gross: "50.00", currency: "EUR" },
      { status: "posted", amount_gross: "5.00", currency: "USD" },
    ])).toEqual([{ currency: "EUR", minor: 1030 }, { currency: "USD", minor: 500 }]);
  });
});
