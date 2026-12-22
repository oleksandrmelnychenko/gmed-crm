import { describe, expect, it } from "vitest";

import {
  canRecordTaskWorkLog,
  formatSpentMinutes,
  rebaseTaskWorkLogDraft,
  sameTaskWorkLog,
  taskExpenseTotals,
  taskWorkLogDraft,
  taskWorkLogInput,
  wholeNumberInput,
} from "./task-work-log-model";

describe("concierge task work log", () => {
  it("prefills the form from the task and sends the same record back", () => {
    const draft = taskWorkLogDraft({
      service_type: "transfer",
      service_details: { pickup_place: "BER", dropoff_place: "Charité", flight_number: "LH 123" },
      work_summary: "Встретил",
      spent_minutes: 135,
      mileage_km: 42,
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
      },
    });
  });

  it("sends nulls for an empty form and only the details of the chosen type", () => {
    const empty = taskWorkLogInput(taskWorkLogDraft(null));
    expect(empty).toEqual({
      ok: true,
      input: { service_type: null, details: null, work_summary: null, spent_minutes: null, mileage_km: null },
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
