import { describe, expect, it } from "vitest";

import { blankCreateForm } from "@/pages/invoices/model/invoice-model";
import type { DeliveredOrderService, InvoiceLineItem } from "@/pages/invoices/model/types";

import { orderInvoiceCreateForm } from "./order-invoice-create";

function line(overrides: Partial<InvoiceLineItem>): InvoiceLineItem {
  return {
    description: "Dolmetscherbetreuung",
    quantity: "3",
    unit_price: "95.00",
    vat_rate: "19",
    is_cost_passthrough: false,
    line_net: "285.00",
    line_vat: "54.15",
    line_gross: "339.15",
    ...overrides,
  };
}

const basketService: DeliveredOrderService = {
  order_leistung_id: "svc-1",
  description: "Flughafentransfer",
  name: "Flughafentransfer",
  quantity: "1",
  unit_price: "120.00",
  vat_rate: "19",
  is_cost_passthrough: false,
  quote_line_index: null,
};

describe("orderInvoiceCreateForm (QA 2026-12-08, T4-02)", () => {
  const quote = {
    id: "quote-1",
    line_items: [
      line({ quantity: "3", remaining_quantity: "3", final_quantity: "2" }),
      line({ description: "Organisation", quantity: "1", remaining_quantity: "0", final_quantity: "1" }),
    ],
    delivered_services_outside_quote: [basketService],
  };

  it("opens a final invoice with the delivered quantities, as /invoices does", () => {
    const form = orderInvoiceCreateForm(quote, "final");
    expect(form.quoteId).toBe("quote-1");
    expect(form.invoiceType).toBe("final");
    expect(form.selectedLineIndexes).toEqual([0, 1]);
    expect(form.lineQuantities).toEqual({ "0": "2", "1": "1" });
    expect(form.orderServiceQuantities).toEqual({ "svc-1": "1" });
  });

  it("opens an interim invoice with the open quantities only", () => {
    const form = orderInvoiceCreateForm(quote, "interim");
    expect(form.selectedLineIndexes).toEqual([0]);
    expect(form.lineQuantities).toEqual({ "0": "3", "1": "0" });
    expect(form.orderServiceQuantities).toEqual({ "svc-1": "1" });
  });

  it("keeps the blank form when the order has no quote", () => {
    expect(orderInvoiceCreateForm(null, "final")).toEqual({
      ...blankCreateForm(""),
      invoiceType: "final",
    });
  });
});
