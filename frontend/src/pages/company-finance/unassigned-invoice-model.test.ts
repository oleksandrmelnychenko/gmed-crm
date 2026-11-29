import { describe, expect, it } from "vitest";

import {
  buildUnassignedInvoiceUpdatePayload,
  canCorrectUnassignedInvoice,
  validateUnassignedInvoiceAmounts,
} from "./unassigned-invoice-model";

describe("canCorrectUnassignedInvoice", () => {
  const base = { order_id: null, paid_by: "unpaid" as const, company_paid_gross: "0", status: "approved" };

  it("allows correcting an unpaid invoice without an order", () => {
    for (const status of ["expected", "received", "approved", "overdue"]) {
      expect(canCorrectUnassignedInvoice({ ...base, status })).toBe(true);
    }
  });

  it("keeps order invoices, paid and cancelled invoices unchanged", () => {
    expect(canCorrectUnassignedInvoice({ ...base, order_id: "order-1" })).toBe(false);
    expect(canCorrectUnassignedInvoice({ ...base, company_paid_gross: "10.00" })).toBe(false);
    expect(canCorrectUnassignedInvoice({ ...base, status: "paid", paid_by: "patient" })).toBe(false);
    expect(canCorrectUnassignedInvoice({ ...base, status: "cancelled" })).toBe(false);
  });
});

describe("validateUnassignedInvoiceAmounts & buildUnassignedInvoiceUpdatePayload", () => {
  it("omits amounts when all three fields are empty and sends expected_updated_at when present", () => {
    const amounts = validateUnassignedInvoiceAmounts("", "", "");
    expect(amounts).toEqual({ kind: "empty" });
    expect(
      buildUnassignedInvoiceUpdatePayload({
        number: " INV-1 ",
        invoiceDate: "2026-03-01",
        dueDate: "",
        amounts,
        expectedUpdatedAt: "2026-03-01T10:00:00Z",
      }),
    ).toEqual({
      external_invoice_number: "INV-1",
      invoice_date: "2026-03-01",
      due_date: null,
      expected_updated_at: "2026-03-01T10:00:00Z",
    });
  });

  it("rejects unreadable or negative amounts instead of producing NaN", () => {
    expect(validateUnassignedInvoiceAmounts("100,00", "abc", "119,00")).toEqual({
      kind: "invalid",
      problem: "unreadable",
    });
    expect(validateUnassignedInvoiceAmounts("100,00", "-10", "90,00")).toEqual({
      kind: "invalid",
      problem: "negative",
    });
    expect(validateUnassignedInvoiceAmounts("100,00", "", "100,00")).toEqual({
      kind: "partial",
    });
  });

  it("serializes valid finite amounts including zero VAT", () => {
    const amounts = validateUnassignedInvoiceAmounts("1.000,00", "0,00", "1.000,00");
    expect(amounts).toEqual({ kind: "valid", net: 1000, vat: 0, gross: 1000 });
    expect(
      buildUnassignedInvoiceUpdatePayload({
        number: "INV-2",
        invoiceDate: "",
        dueDate: "2026-04-01",
        amounts,
      }),
    ).toEqual({
      external_invoice_number: "INV-2",
      invoice_date: null,
      due_date: "2026-04-01",
      amount_net: 1000,
      amount_vat: 0,
      amount_gross: 1000,
    });
  });
});
