import { describe, expect, it } from "vitest";

import { isOwnOrderInvoice, orderInvoiceDrafts, orderInvoiceStripFigures } from "./order-invoice-strip";

describe("orderInvoiceStripFigures (QA 2026-12-08, T2-03)", () => {
  it("shows the economics' «Выставлено пациенту», not the sum of the listed invoices", () => {
    // An advance of 500 applied to a final invoice of 1200: the list sums
    // 1700, the patient was billed 1200.
    expect(
      orderInvoiceStripFigures({
        billed_to_patient_gross: "1200.00",
        recognized_revenue_gross: "1200.00",
        patient_open_gross: "300.00",
        invoice_outstanding_gross: "800.00",
        patient_cash_collected_gross: "900.00",
      }),
    ).toEqual({ billedGross: 1200, openGross: 300, collectedGross: 900 });
  });

  it("falls back like the economics card and is empty without economics", () => {
    expect(
      orderInvoiceStripFigures({
        recognized_revenue_gross: "119.00",
        invoice_outstanding_gross: "119.00",
        patient_cash_collected_gross: "0",
      }),
    ).toEqual({ billedGross: 119, openGross: 119, collectedGross: 0 });
    expect(orderInvoiceStripFigures(null)).toBeNull();
  });
});

describe("order invoices listed for the strip", () => {
  const orderId = "order-1";
  const invoices = [
    { order_id: orderId, status: "draft", released_at: null, total_gross: "100.00" },
    { order_id: orderId, status: "sent", released_at: "2026-12-01T10:00:00Z", total_gross: "200.00" },
    // A patient invoice without an order billing lines of this order.
    { order_id: null, status: "draft", released_at: null, total_gross: "50.00" },
  ];

  it("counts only the order's own drafts", () => {
    expect(orderInvoiceDrafts(invoices, orderId)).toEqual({ count: 1, gross: 100 });
  });

  it("tells the order's own invoices from the patient's invoices without an order", () => {
    expect(isOwnOrderInvoice(invoices[0], orderId)).toBe(true);
    expect(isOwnOrderInvoice(invoices[2], orderId)).toBe(false);
  });
});
