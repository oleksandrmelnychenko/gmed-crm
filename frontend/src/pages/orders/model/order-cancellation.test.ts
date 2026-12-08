import { describe, expect, it } from "vitest";

import { ApiRequestError } from "@/lib/api";

import {
  isValidOrderCancelReason,
  normalizeOrderCancellationSummary,
  orderCancellationBalance,
  orderCancellationErrorMessage,
  orderCancellationOverInvoiced,
  orderCancellationReasonLabel,
} from "./order-cancellation";

describe("orderCancellationReasonLabel", () => {
  it("names the reserved reasons of a failed lead's order and keeps staff text", () => {
    expect(orderCancellationReasonLabel("lead_archived", "ru")).toBe("Лид архивирован (заказ отозван)");
    expect(orderCancellationReasonLabel("lead_deleted", "de")).toBe("Lead gelöscht und anonymisiert");
    expect(orderCancellationReasonLabel("Patient postponed", "de")).toBe("Patient postponed");
  });
});

const tx = (...texts: [ru: string, de: string]) => texts[0];

describe("isValidOrderCancelReason", () => {
  it("requires 3 to 1000 characters of trimmed text", () => {
    expect(isValidOrderCancelReason("  ab ")).toBe(false);
    expect(isValidOrderCancelReason("Patient postponed")).toBe(true);
    expect(isValidOrderCancelReason("x".repeat(1001))).toBe(false);
  });
});

describe("normalizeOrderCancellationSummary", () => {
  it("reads the preview/cancellation payload of the server", () => {
    const summary = normalizeOrderCancellationSummary({
      reason: "Patient postponed",
      cancelled_services: [{ id: "l1", description: "Dolmetscher", quantity: "2", gross: "119" }],
      cancelled_appointment_ids: ["a1", "a2"],
      cancelled_past_appointment_ids: ["a1"],
      kept_past_appointment_ids: ["a0"],
      closed_quotes: [{ id: "q1", quote_number: "Q-1", previous_status: "sent" }],
      rejected_amendment_ids: ["m1"],
      settlement: {
        currency: "EUR",
        accrued_gross: "200",
        invoiced_gross: "0",
        paid_gross: "500",
        balance_gross: "-300",
        uninvoiced_gross: "200",
        lines: [{ description: "Organisation der Behandlung", status: "delivered", gross: "200" }],
      },
      draft_invoices: [{ id: "i1", total_gross: "178.5", currency: "EUR" }],
    });

    expect(summary.draft_invoices).toEqual([{ id: "i1", total_gross: 178.5, currency: "EUR" }]);
    expect(summary.cancelled_services[0]).toEqual({
      id: "l1",
      description: "Dolmetscher",
      quantity: "2",
      gross: 119,
    });
    expect(summary.cancelled_appointment_ids).toEqual(["a1", "a2"]);
    expect(summary.cancelled_past_appointment_ids).toEqual(["a1"]);
    expect(summary.kept_past_appointment_ids).toEqual(["a0"]);
    expect(summary.closed_quotes[0].quote_number).toBe("Q-1");
    expect(summary.settlement?.balance_gross).toBe(-300);
    expect(summary.settlement?.lines[0].gross).toBe(200);
  });

  it("is render-safe for an empty payload", () => {
    const summary = normalizeOrderCancellationSummary(null);
    expect(summary.cancelled_services).toEqual([]);
    expect(summary.settlement).toBeNull();
    expect(summary.reason).toBeNull();
  });
});

describe("orderCancellationBalance", () => {
  it("tells whether to bill, refund or nothing is open", () => {
    expect(orderCancellationBalance({ balance_gross: 200 })).toEqual({ kind: "to_bill", amount: 200 });
    expect(orderCancellationBalance({ balance_gross: -300 })).toEqual({
      kind: "to_refund",
      amount: 300,
    });
    expect(orderCancellationBalance({ balance_gross: 0.004 })).toEqual({ kind: "settled", amount: 0 });
    expect(orderCancellationBalance(null)).toEqual({ kind: "settled", amount: 0 });
  });
});

describe("orderCancellationOverInvoiced (QA 2026-11-11, F7)", () => {
  const base = { accrued_gross: 0, invoiced_gross: 0, advance_invoiced_gross: 0, to_credit_gross: 0 };

  it("names an invoice for services never rendered", () => {
    expect(orderCancellationOverInvoiced({ ...base, invoiced_gross: 1771.2, to_credit_gross: 1771.2 })).toBe(1771.2);
  });

  it("names an advance beyond the rendered amount even when an interim invoice exists", () => {
    expect(orderCancellationOverInvoiced({ ...base, advance_invoiced_gross: 300 })).toBe(300);
    expect(orderCancellationOverInvoiced({ ...base, advance_invoiced_gross: 300, accrued_gross: 663.05 })).toBe(0);
    expect(orderCancellationOverInvoiced({ ...base, advance_invoiced_gross: 300, accrued_gross: 663.05, invoiced_gross: 663.05 })).toBe(0);
    expect(orderCancellationOverInvoiced({ ...base, advance_invoiced_gross: 500, accrued_gross: 200, invoiced_gross: 200 })).toBe(300);
  });

  it("is 0 without a settlement", () => {
    expect(orderCancellationOverInvoiced(null)).toBe(0);
  });
});

describe("orderCancellationErrorMessage", () => {
  it("localizes the reason and terminal-status errors", () => {
    expect(
      orderCancellationErrorMessage(
        new ApiRequestError("A cancellation reason of 3 to 1000 characters is required", {
          status: 422,
        }),
        tx,
      ),
    ).toBe("Укажите причину отмены (3–1000 символов).");
    expect(
      orderCancellationErrorMessage(
        new ApiRequestError("Order status cannot change from completed to cancelled", {
          status: 422,
        }),
        tx,
      ),
    ).toBe("Заказ уже завершён или отменён — отменить его нельзя.");
  });
});
