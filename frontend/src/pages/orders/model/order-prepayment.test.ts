import { describe, expect, it } from "vitest";

import {
  billedOutsideOrderTotalGross,
  blankOrderPrepaymentTerms,
  orderNotYetBilledGross,
  orderPrepaymentError,
  orderPrepaymentPayload,
  orderPrepaymentTerms,
  orderPrepaymentUpdate,
} from "./order-prepayment";

describe("orderNotYetBilledGross", () => {
  it("is what the order total holds beyond the invoices, never negative", () => {
    expect(orderNotYetBilledGross("788", "550")).toBe(238);
    expect(orderNotYetBilledGross(714, "827.05")).toBe(0);
    expect(orderNotYetBilledGross("550", "550.00")).toBe(0);
    expect(orderNotYetBilledGross(undefined, undefined)).toBe(0);
    // An issued final invoice settles the order with what was delivered.
    expect(orderNotYetBilledGross("788", "550", true)).toBe(0);
  });

  it("leaves out what was billed for services outside the order total (QA T1-27)", () => {
    // Order total 4.062,51 without the basket item; billed 2.776,71 with the
    // basket item's 226,10. Before: 1.285,80; after: 1.511,90.
    const services = [
      { planned_revenue_gross: "4062.51", actual_revenue_gross: "1000.00" },
      { planned_revenue_gross: null, actual_revenue_gross: "226.10" },
      { planned_revenue_gross: null, actual_revenue_gross: "0.00" },
    ];
    expect(orderNotYetBilledGross("4062.51", "2776.71")).toBe(1285.8);
    expect(billedOutsideOrderTotalGross(services)).toBe(226.1);
    expect(orderNotYetBilledGross("4062.51", "2776.71", false, billedOutsideOrderTotalGross(services))).toBe(1511.9);
    expect(billedOutsideOrderTotalGross(undefined)).toBe(0);
    // A basket-only order counts its items in the total: nothing is left out.
    expect(billedOutsideOrderTotalGross([{ planned_revenue_gross: "88.06", actual_revenue_gross: "88.06" }])).toBe(0);
  });
});

const required = (amount: string, dueAt: string | null = null) => ({
  prepayment_required: true,
  prepayment_amount: amount,
  prepayment_due_at: dueAt,
});

describe("order prepayment terms", () => {
  it("reads the stored terms and writes them back for the order workspace", () => {
    expect(orderPrepaymentTerms({})).toEqual(blankOrderPrepaymentTerms());
    const stored = orderPrepaymentTerms({
      prepayment_required: true,
      prepayment_amount: "500",
      prepayment_due_at: "2026-11-05T12:00:00Z",
    });
    expect(orderPrepaymentUpdate(stored)).toEqual({
      prepayment_required: true,
      prepayment_amount: "500.00",
      prepayment_due_at: "2026-11-05T12:00:00Z",
    });
    // An empty date clears the deadline; no prepayment clears the amount.
    expect(orderPrepaymentUpdate({ ...stored, prepayment_due_at: null })).toMatchObject({
      prepayment_due_at: "",
    });
    expect(orderPrepaymentUpdate({ ...stored, prepayment_required: false })).toEqual({
      prepayment_required: false,
    });
  });

  it("sends nothing when no prepayment is required", () => {
    expect(orderPrepaymentError(blankOrderPrepaymentTerms(), null)).toBeNull();
    expect(orderPrepaymentPayload(blankOrderPrepaymentTerms())).toEqual({});
    expect(
      orderPrepaymentPayload({ ...required("150"), prepayment_required: false }),
    ).toEqual({});
  });

  it("requires a positive amount", () => {
    for (const amount of ["", "0", "0.004", "-5", "abc"]) {
      expect(orderPrepaymentError(required(amount), null)).toBe("amount_required");
    }
    expect(orderPrepaymentError(required("150"), null)).toBeNull();
  });

  it("reads a typed «1.500» as thousands (QA 2026-10-31)", () => {
    expect(orderPrepaymentPayload(required("1.500"))).toEqual({
      prepayment_required: true,
      prepayment_amount: "1500.00",
    });
    expect(orderPrepaymentError(required("1.500"), 1000)).toBe("amount_exceeds_total");
    expect(orderPrepaymentError(required("1,500"), null)).toBe("amount_required");
  });

  it("refuses an amount above a known order total", () => {
    expect(orderPrepaymentError(required("119.01"), 119)).toBe("amount_exceeds_total");
    expect(orderPrepaymentError(required("119,00"), 119)).toBeNull();
    // A new order has no total yet; its quote has to cover the amount.
    expect(orderPrepaymentError(required("5000"), null)).toBeNull();
  });

  it("sends the amount in cents and the due date when set", () => {
    expect(orderPrepaymentPayload(required("150,01", "2026-10-15T12:00:00Z"))).toEqual({
      prepayment_required: true,
      prepayment_amount: "150.01",
      prepayment_due_at: "2026-10-15T12:00:00Z",
    });
    expect(orderPrepaymentPayload(required("80"))).toEqual({
      prepayment_required: true,
      prepayment_amount: "80.00",
    });
  });
});
