import { describe, expect, it } from "vitest";

import {
  buildDeliverLeistungPayload,
  canSplitLeistungDelivery,
  deliveryQuantityProblemMessage,
  evaluateDeliveryPlan,
  excessOwnServicesGross,
  formatDeliveryQuantityDisplay,
  formatDeliveryQuantityInput,
  formatDeliveryQuantityPayload,
  initialDeliveryRows,
  MAX_DELIVERY_QUANTITY,
  MAX_DELIVERY_ROWS,
  nextDeliveryRowQuantity,
  parseDeliveryQuantityInput,
  parseOptionalUnitPrice,
  parseStoredQuantity,
  type DeliveryRowDraft,
} from "./deliver-leistung";

const TODAY = "2026-12-07";

describe("excessOwnServicesGross", () => {
  it("adds the excess at the line's price, discount and VAT to the plan, never a pass-through line (QA T3-13)", () => {
    // 4.687,50 planned → 4.973,10 after one more day at 240,00 + 19 %.
    expect(excessOwnServicesGross({ excessQuantity: 1, unitPrice: 240, vatRate: "19.00" })).toBe(285.6);
    expect(excessOwnServicesGross({ excessQuantity: 2, unitPrice: 100, vatRate: "19.00", discountPercent: "10.00" })).toBe(214.2);
    expect(excessOwnServicesGross({ excessQuantity: 1, unitPrice: 240, vatRate: "0", isCostPassthrough: true })).toBe(0);
    expect(excessOwnServicesGross({ excessQuantity: 1, unitPrice: null, vatRate: "19.00" })).toBe(0);
    expect(excessOwnServicesGross({ excessQuantity: 1, unitPrice: 240 })).toBe(0);
    expect(excessOwnServicesGross({ excessQuantity: 0, unitPrice: 240, vatRate: "19.00" })).toBe(0);
  });
});

function row(overrides: Partial<DeliveryRowDraft> = {}): DeliveryRowDraft {
  return {
    id: "r1",
    serviceDate: "2026-12-05",
    quantity: "9",
    dateRefused: false,
    ...overrides,
  };
}

describe("canSplitLeistungDelivery", () => {
  it("allows split delivery only on unbilled planned non-group lines with positive quantity", () => {
    expect(
      canSplitLeistungDelivery({
        status: "planned",
        invoiced_quantity: "0",
        source_service_group_id: null,
        quantity: "9.00",
      }),
    ).toBe(true);
    expect(
      canSplitLeistungDelivery({
        status: "planned",
        quantity: 3.5,
      }),
    ).toBe(true);
  });

  it("refuses split delivery for non-planned, billed, service-group, or empty lines", () => {
    expect(canSplitLeistungDelivery({ status: "invoiced", quantity: "9" })).toBe(false);
    expect(canSplitLeistungDelivery({ status: "delivered", quantity: "9" })).toBe(false);
    expect(canSplitLeistungDelivery({ status: "cancelled", quantity: "9" })).toBe(false);
    expect(canSplitLeistungDelivery({ status: "planned", invoiced_quantity: "1", quantity: "9" })).toBe(false);
    expect(
      canSplitLeistungDelivery({ status: "planned", source_service_group_id: "grp-1", quantity: "9" }),
    ).toBe(false);
    expect(canSplitLeistungDelivery({ status: "planned", quantity: "0" })).toBe(false);
    expect(canSplitLeistungDelivery(null)).toBe(false);
  });
});

describe("quantity parsing and formatting", () => {
  it("parses integers, dot/comma decimals, and German thousands grouping up to 4 decimals", () => {
    expect(parseDeliveryQuantityInput("9")).toEqual({ value: 9, problem: null });
    expect(parseDeliveryQuantityInput("1,5")).toEqual({ value: 1.5, problem: null });
    expect(parseDeliveryQuantityInput("1.5")).toEqual({ value: 1.5, problem: null });
    expect(parseDeliveryQuantityInput("1.250,25")).toEqual({ value: 1250.25, problem: null });
    expect(parseDeliveryQuantityInput("0,1255")).toEqual({ value: 0.1255, problem: null });
  });

  it("rejects empty, invalid, too-many-decimals, non-positive, and oversized quantities", () => {
    expect(parseDeliveryQuantityInput("")).toEqual({ value: null, problem: "empty" });
    expect(parseDeliveryQuantityInput("abc")).toEqual({ value: null, problem: "invalid" });
    expect(parseDeliveryQuantityInput("-2")).toEqual({ value: null, problem: "invalid" });
    expect(parseDeliveryQuantityInput("1,12345")).toEqual({ value: null, problem: "too_many_decimals" });
    expect(parseDeliveryQuantityInput("0")).toEqual({ value: null, problem: "not_positive" });
    expect(parseDeliveryQuantityInput("0,0000")).toEqual({ value: null, problem: "not_positive" });
    expect(parseDeliveryQuantityInput(String(MAX_DELIVERY_QUANTITY + 1))).toEqual({
      value: null,
      problem: "exceeds_max",
    });
  });

  it("formats input, payload, and display strings cleanly without trailing zeros", () => {
    expect(formatDeliveryQuantityInput(9)).toBe("9");
    expect(formatDeliveryQuantityInput(1.5)).toBe("1,5");
    expect(formatDeliveryQuantityPayload(9)).toBe("9");
    expect(formatDeliveryQuantityPayload(1.5)).toBe("1.5");
    expect(formatDeliveryQuantityPayload(0.0001)).toBe("0.0001");
    expect(formatDeliveryQuantityDisplay(1.5, "de")).toBe("1,5");
    expect(formatDeliveryQuantityDisplay(9, "ru")).toBe("9");
    expect(parseStoredQuantity("9.00")).toBe(9);
    expect(parseOptionalUnitPrice("120.50")).toBe(120.5);
    expect(parseOptionalUnitPrice(null)).toBeNull();
  });

  it("provides localized error messages in RU and DE", () => {
    expect(deliveryQuantityProblemMessage("not_positive", "ru")).toContain("больше 0");
    expect(deliveryQuantityProblemMessage("too_many_decimals", "de")).toContain("4");
  });
});

describe("initialDeliveryRows and nextDeliveryRowQuantity", () => {
  it("defaults to 1 row pre-filled with (today, plannedQty) and auto-fills remaining qty on add", () => {
    const initial = initialDeliveryRows(TODAY, 9);
    expect(initial).toEqual([
      { id: "delivery-row-1", serviceDate: TODAY, quantity: "9", dateRefused: false },
    ]);
    // Plan already covered -> leave new row empty to avoid accidental over-delivery.
    expect(nextDeliveryRowQuantity(initial, 9)).toBe("");
    // Partial -> pre-fill exact remaining quantity.
    expect(nextDeliveryRowQuantity([row({ quantity: "4" })], 9)).toBe("5");
    expect(nextDeliveryRowQuantity([row({ quantity: "1,25" })], 3.5)).toBe("2,25");
  });
});

describe("evaluateDeliveryPlan and buildDeliverLeistungPayload", () => {
  it("handles 1-row full delivery matching plan", () => {
    const rows = initialDeliveryRows(TODAY, 9);
    const evaluation = evaluateDeliveryPlan(rows, { today: TODAY, plannedQuantity: 9, unitPrice: 100 });
    expect(evaluation.valid).toBe(true);
    expect(evaluation.kind).toBe("exact");
    expect(evaluation.totalQuantity).toBe(9);
    expect(evaluation.remainingQuantity).toBe(0);
    expect(evaluation.excessQuantity).toBe(0);
    expect(buildDeliverLeistungPayload(rows, evaluation, true)).toEqual({
      deliveries: [{ service_date: TODAY, quantity: "9" }],
      close_remainder: false,
    });
  });

  it("handles multi-date split summing to planned quantity (3 + 4 + 2 = 9)", () => {
    const rows = [
      row({ id: "r1", serviceDate: "2026-12-01", quantity: "3" }),
      row({ id: "r2", serviceDate: "2026-12-03", quantity: "4" }),
      row({ id: "r3", serviceDate: "2026-12-06", quantity: "2" }),
    ];
    const evaluation = evaluateDeliveryPlan(rows, { today: TODAY, plannedQuantity: 9, unitPrice: 80 });
    expect(evaluation.valid).toBe(true);
    expect(evaluation.kind).toBe("exact");
    expect(evaluation.totalQuantity).toBe(9);
    expect(buildDeliverLeistungPayload(rows, evaluation, false)).toEqual({
      deliveries: [
        { service_date: "2026-12-01", quantity: "3" },
        { service_date: "2026-12-03", quantity: "4" },
        { service_date: "2026-12-06", quantity: "2" },
      ],
      close_remainder: false,
    });
  });

  it("handles partial delivery (< planned) for both keep-in-plan and close-remainder modes", () => {
    const rows = [
      row({ id: "r1", serviceDate: "2026-12-01", quantity: "4" }),
      row({ id: "r2", serviceDate: "2026-12-04", quantity: "2" }),
    ];
    const evaluation = evaluateDeliveryPlan(rows, { today: TODAY, plannedQuantity: 9 });
    expect(evaluation.valid).toBe(true);
    expect(evaluation.kind).toBe("partial");
    expect(evaluation.totalQuantity).toBe(6);
    expect(evaluation.remainingQuantity).toBe(3);
    expect(evaluation.excessQuantity).toBe(0);

    expect(buildDeliverLeistungPayload(rows, evaluation, false)).toEqual({
      deliveries: [
        { service_date: "2026-12-01", quantity: "4" },
        { service_date: "2026-12-04", quantity: "2" },
      ],
      close_remainder: false,
    });
    expect(buildDeliverLeistungPayload(rows, evaluation, true)).toEqual({
      deliveries: [
        { service_date: "2026-12-01", quantity: "4" },
        { service_date: "2026-12-04", quantity: "2" },
      ],
      close_remainder: true,
    });
  });

  it("handles excess / over-delivery (> planned, e.g. 5 + 7 = 12 of 9)", () => {
    const rows = [
      row({ id: "r1", serviceDate: "2026-12-02", quantity: "5" }),
      row({ id: "r2", serviceDate: "2026-12-05", quantity: "7" }),
    ];
    const evaluation = evaluateDeliveryPlan(rows, { today: TODAY, plannedQuantity: 9, unitPrice: 120 });
    expect(evaluation.valid).toBe(true);
    expect(evaluation.kind).toBe("excess");
    expect(evaluation.totalQuantity).toBe(12);
    expect(evaluation.remainingQuantity).toBe(0);
    expect(evaluation.excessQuantity).toBe(3);
    expect(buildDeliverLeistungPayload(rows, evaluation, true)).toEqual({
      deliveries: [
        { service_date: "2026-12-02", quantity: "5" },
        { service_date: "2026-12-05", quantity: "7" },
      ],
      close_remainder: false,
    });
  });

  it("avoids floating-point drift on decimal multi-date splits", () => {
    const rows = [
      row({ id: "r1", serviceDate: "2026-12-01", quantity: "0,1" }),
      row({ id: "r2", serviceDate: "2026-12-02", quantity: "0,2" }),
    ];
    const evaluation = evaluateDeliveryPlan(rows, { today: TODAY, plannedQuantity: 0.3 });
    expect(evaluation.valid).toBe(true);
    expect(evaluation.kind).toBe("exact");
    expect(evaluation.totalQuantity).toBe(0.3);
  });

  it("flags future dates, refused dates, bad quantities, row overflow, and total overflow", () => {
    const futureEval = evaluateDeliveryPlan([row({ serviceDate: "2026-12-08" })], {
      today: TODAY,
      plannedQuantity: 9,
    });
    expect(futureEval.valid).toBe(false);
    expect(futureEval.rows[0].dateProblem).toBe("future");

    const refusedEval = evaluateDeliveryPlan([row({ dateRefused: true })], {
      today: TODAY,
      plannedQuantity: 9,
    });
    expect(refusedEval.valid).toBe(false);
    expect(refusedEval.rows[0].dateProblem).toBe("refused");

    const sumOverflowEval = evaluateDeliveryPlan(
      [
        row({ id: "r1", quantity: "600000" }),
        row({ id: "r2", quantity: "500000" }),
      ],
      { today: TODAY, plannedQuantity: 9 },
    );
    expect(sumOverflowEval.valid).toBe(false);
    expect(sumOverflowEval.totalExceedsMax).toBe(true);

    const amountOverflowEval = evaluateDeliveryPlan([row({ quantity: "100000" })], {
      today: TODAY,
      plannedQuantity: 9,
      unitPrice: 200_000,
    });
    expect(amountOverflowEval.valid).toBe(false);
    expect(amountOverflowEval.totalAmountExceedsMax).toBe(true);

    const tooManyRows = Array.from({ length: MAX_DELIVERY_ROWS + 1 }, (_, i) =>
      row({ id: `r-${i}`, quantity: "1" }),
    );
    expect(evaluateDeliveryPlan(tooManyRows, { today: TODAY, plannedQuantity: 9 }).valid).toBe(false);
  });
});
