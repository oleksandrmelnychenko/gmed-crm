import { describe, expect, it } from "vitest";

import type { InvoiceLineItem } from "@/pages/invoices/model/types";
import { lineGross } from "./patient-billing-tab";
import {
  conciergeLineAmounts,
  conciergeServiceState,
  formatBillingQuantity,
  hasSalePrice,
  type BillingConciergeService,
} from "./patient-billing-concierge";

function service(overrides: Partial<BillingConciergeService> = {}): BillingConciergeService {
  return {
    id: "s1",
    title: "Airport transfer",
    service_kind: "transfer",
    order_id: "o1",
    order_number: "A-1",
    service_date: null,
    currency: "EUR",
    quantity: "1",
    unit_price: "120",
    sale_price_net: "120",
    invoice_id: null,
    invoice_number: null,
    billable: true,
    ...overrides,
  };
}

describe("concierge services in the patient billing tab", () => {
  it("offers a priced ready service on a draft of its order or before an order is chosen", () => {
    expect(conciergeServiceState(service(), { orderId: "o1", currency: "EUR" })).toBe("selectable");
    expect(conciergeServiceState(service(), { orderId: "", currency: "EUR" })).toBe("selectable");
    expect(conciergeServiceState(service({ order_id: null }), { orderId: "o2", currency: "EUR" })).toBe("selectable");
  });

  it("does not offer a service without price, on a draft, of another order or currency", () => {
    const unpriced = service({ unit_price: null, sale_price_net: null, billable: false });
    expect(hasSalePrice(unpriced)).toBe(false);
    expect(conciergeServiceState(unpriced, { orderId: "o1", currency: "EUR" })).toBe("no_price");
    expect(conciergeServiceState(service({ invoice_id: "i1", billable: false }), { orderId: "o1", currency: "EUR" })).toBe("in_draft");
    expect(conciergeServiceState(service(), { orderId: "o2", currency: "EUR" })).toBe("other_order");
    expect(conciergeServiceState(service(), { orderId: "o1", currency: "USD" })).toBe("other_currency");
  });

  it("does not offer a service whose receipt is re-billed or chosen for the same draft (QA D-02)", () => {
    expect(conciergeServiceState(service({ receipt_invoice_id: "i2", billable: false }), { orderId: "o1", currency: "EUR" })).toBe("billed_by_receipt");
    const withReceipt = service({ receipt_external_invoice_ids: ["e1"] });
    expect(conciergeServiceState(withReceipt, { orderId: "o1", currency: "EUR", selectedExpenseIds: ["e1"] })).toBe("receipt_selected");
    expect(conciergeServiceState(withReceipt, { orderId: "o1", currency: "EUR", selectedExpenseIds: ["e2"] })).toBe("selectable");
  });

  it("adds the VAT on the rounded net like the server", () => {
    expect(conciergeLineAmounts(service(), "19")).toEqual({ net: 120, vat: 22.8, gross: 142.8 });
    expect(conciergeLineAmounts(service({ sale_price_net: "49.99" }), "19")).toEqual({ net: 49.99, vat: 9.5, gross: 59.49 });
    expect(conciergeLineAmounts(service(), null)).toEqual({ net: 120, vat: 0, gross: 120 });
  });
});

describe("formatBillingQuantity (QA 2026-11-13 F-B6)", () => {
  it("writes a quantity in German like the invoice PDF", () => {
    expect(formatBillingQuantity(2.5)).toBe("2,5");
    expect(formatBillingQuantity("2.5000")).toBe("2,5");
    expect(formatBillingQuantity(3)).toBe("3");
    expect(formatBillingQuantity("1.125")).toBe("1,125");
  });
});

describe("lineGross fractional quantities (FE-5)", () => {
  const fractionalLine = (overrides: Partial<InvoiceLineItem> = {}): InvoiceLineItem => ({
    description: "Dolmetscher",
    quantity: "0.5",
    remaining_quantity: "0.5",
    unit_price: "200.00",
    vat_rate: "19",
    is_cost_passthrough: false,
    line_net: "100.00",
    line_vat: "19.00",
    line_gross: "119.00",
    ...overrides,
  });

  it("never clamps 0 < line.quantity < 1 to denominator 1 on interim invoices", () => {
    expect(lineGross(fractionalLine(), "interim")).toBe(119);
    expect(
      lineGross(
        fractionalLine({
          quantity: "0.5",
          remaining_quantity: "0.25",
          invoiced_quantity: "0.25",
          invoiced_net: "50.00",
          invoiced_gross: "59.50",
        }),
        "interim",
      ),
    ).toBe(59.5);
    // Fallback path when unit_price is absent still divides by exact fractional quantity.
    expect(lineGross(fractionalLine({ unit_price: "" }), "interim")).toBe(119);
  });

  it("uses finalLineAmounts for final invoices", () => {
    expect(lineGross(fractionalLine({ final_quantity: "0.5" }), "final")).toBe(119);
  });
});
