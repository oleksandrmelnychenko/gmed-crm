import { describe, expect, it } from "vitest";

import { blankCreateForm } from "@/pages/invoices/model/invoice-model";
import type { DeliveredOrderService, InvoiceLineItem, QuoteOption } from "@/pages/invoices/model/types";

import { orderInvoiceCreateForm, orderInvoiceUnavailableMessage } from "./order-invoice-create";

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

  it("never proposes or preselects cancelled services in interim or final invoices (T1-26)", () => {
    const quoteWithCancelled = {
      id: "quote-2",
      line_items: [
        line({
          description: "Stornierte Konsultation",
          quantity: "2",
          remaining_quantity: "0",
          final_quantity: "0",
          service_cancelled: true,
          interim_blocked: "service_cancelled",
        }),
        line({
          description: "Dolmetscherbetreuung",
          quantity: "3",
          remaining_quantity: "3",
          final_quantity: "3",
          service_cancelled: false,
          interim_blocked: null,
        }),
      ],
      delivered_services_outside_quote: [],
    };
    const interimForm = orderInvoiceCreateForm(quoteWithCancelled, "interim");
    expect(interimForm.selectedLineIndexes).toEqual([1]);
    expect(interimForm.lineQuantities).toEqual({ "0": "0", "1": "3" });

    const finalForm = orderInvoiceCreateForm(quoteWithCancelled, "final");
    expect(finalForm.selectedLineIndexes).toEqual([1]);
    expect(finalForm.lineQuantities).toEqual({ "0": "", "1": "3" });
  });

  it("keeps the blank form when the order has no quote", () => {
    expect(orderInvoiceCreateForm(null, "final")).toEqual({
      ...blankCreateForm(""),
      invoiceType: "final",
    });
  });
});

describe("orderInvoiceUnavailableMessage (QA 2026-12-08, T4-09)", () => {
  const option = (overrides: Partial<QuoteOption>): QuoteOption => ({
    id: "quote-1",
    order_id: "order-1",
    order_number: "A-1",
    patient_id: "patient-1",
    patient_name: "Synthetic Patient",
    patient_pid: "P-1",
    quote_number: "KV-1",
    status: "accepted",
    total_gross: "339.15",
    line_items: [line({ remaining_quantity: "3", final_quantity: "3" })],
    ...overrides,
  });

  it("says nothing when a quote of the order can be billed with the type", () => {
    expect(orderInvoiceUnavailableMessage([option({})], "advance", "ru")).toBeNull();
    expect(orderInvoiceUnavailableMessage([option({})], "final", "de")).toBeNull();
  });

  it("names the missing estimate and the type nothing can be billed with", () => {
    expect(orderInvoiceUnavailableMessage([], "final", "ru")).toBe("По заказу ещё нет сметы.");
    expect(orderInvoiceUnavailableMessage([], "advance", "de")).toBe(
      "Zum Auftrag gibt es noch keinen Kostenvoranschlag.",
    );
    // After the released final invoice: no advance, no reason on the quote.
    const settled = option({
      active_invoice_types: ["final"],
      line_items: [line({ remaining_quantity: "0", final_quantity: "0" })],
    });
    expect(orderInvoiceUnavailableMessage([settled], "advance", "ru")).toBe(
      "Аванс: по сметам заказа сейчас нечего выставить.",
    );
    expect(orderInvoiceUnavailableMessage([settled], "interim", "de")).toBe(
      "Zwischenrechnung: Aus den Kostenvoranschlägen des Auftrags ist derzeit nichts abzurechnen.",
    );
  });

  it("adds the reason a quote is blocked for the type", () => {
    const advanced = option({ active_invoice_types: ["advance"] });
    expect(orderInvoiceUnavailableMessage([advanced], "advance", "ru")).toBe(
      "Аванс: по сметам заказа сейчас нечего выставить. KV-1: аванс уже выставлен – остаток промежуточным или финальным счётом.",
    );
    expect(orderInvoiceUnavailableMessage([advanced], "interim", "ru")).toBeNull();
  });

  it("opens the dialog for a quote held by an unreleased draft, which names that draft", () => {
    const held = option({
      draft_invoices: [{ id: "draft-1", invoice_type: "interim", line_indexes: [0] }],
      line_items: [line({ remaining_quantity: "0", final_quantity: "0" })],
    });
    expect(orderInvoiceUnavailableMessage([held], "interim", "ru")).toBeNull();
  });
});
