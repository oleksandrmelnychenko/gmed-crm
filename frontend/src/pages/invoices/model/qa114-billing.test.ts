import { describe, expect, it } from "vitest";

import { orderBudgetState, orderBudgetText, type OrderBudget } from "@/components/order-budget/order-budget";

import { createFinalInvoiceSelection, finalInvoiceTotals, finalLineComparison, isFinalSelectionValid } from "./final-invoice";
import {
  createInvoiceLineSelection,
  invoiceDisplayStatus,
  invoiceLineQuantityAvailable,
  isInvoiceSelectionValid,
  isQuoteAvailableForInvoice,
  isQuoteLineCancelled,
  lineBlockedText,
} from "./invoice-model";
import type { CreateForm, DeliveredOrderService, InvoiceLineItem, QuoteOption } from "./types";

function line(overrides: Partial<InvoiceLineItem> = {}): InvoiceLineItem {
  return {
    description: "Dolmetscherstunden",
    quantity: "2",
    unit_price: "95",
    vat_rate: "19",
    is_cost_passthrough: false,
    line_net: "190",
    line_vat: "36.1",
    line_gross: "226.1",
    invoiced_quantity: "0",
    invoiced_net: "0",
    invoiced_gross: "0",
    remaining_quantity: "2",
    final_quantity: "2",
    ...overrides,
  };
}

const extra: DeliveredOrderService = {
  order_leistung_id: "svc-1",
  description: "Zusatzbegleitung",
  name: "Zusatzbegleitung",
  quantity: "2",
  unit_price: "80",
  vat_rate: "19",
  is_cost_passthrough: false,
  quote_line_index: null,
};

function form(overrides: Partial<CreateForm>): CreateForm {
  return {
    invoiceType: "interim",
    selectedLineIndexes: [],
    lineQuantities: {},
    orderServiceQuantities: {},
    ...overrides,
  } as CreateForm;
}

describe("order budget cent rounding (QA3 A S3-4 / D S3-1)", () => {
  const budget = {
    currency: "EUR",
    contract: null,
    contract_own_services_net: "513",
    contract_own_services_gross: "610.47",
    planned_own_services_net: "513",
    planned_own_services_gross: "610.48",
    invoiced_own_services_net: "513",
    invoiced_own_services_gross: "610.48",
    remaining_net: "0",
    remaining_gross: "0",
    over_by_net: null,
    over_by_gross: null,
  } as unknown as OrderBudget;

  it("shows no overrun of a cent when the nets agree", () => {
    const state = orderBudgetState(budget, { basis: "invoiced" });
    expect(state.kind).not.toBe("over");
    expect(orderBudgetText(state, "ru")).not.toContain("Превышение");
  });

  it("still shows a real overrun", () => {
    const over = { ...budget, invoiced_own_services_net: "600", invoiced_own_services_gross: "714" } as OrderBudget;
    expect(orderBudgetState(over, { basis: "invoiced" }).kind).toBe("over");
  });
});

describe("final status after the advance set-off (QA3 A S3-15)", () => {
  it("reads «advance set off» instead of part paid when only the advance was applied", () => {
    expect(invoiceDisplayStatus({ status: "partially_paid", amount_to_pay: "100", prepayment_applied_amount: "300", paid_amount: "0" }))
      .toBe("advance_set_off");
    expect(invoiceDisplayStatus({ status: "partially_paid", amount_to_pay: "100", prepayment_applied_amount: "300", paid_amount: "50" }))
      .toBe("partially_paid");
  });
});

describe("QA3 billing rules in the create dialog (qa-fix-114)", () => {
  it("never offers the estimated outlays on an interim", () => {
    const outlays = line({ description: "Voraussichtliche Auslagen", is_cost_passthrough: true, interim_blocked: "estimated_outlays" });
    expect(invoiceLineQuantityAvailable(outlays, "interim")).toBe(0);
    expect(invoiceLineQuantityAvailable(outlays, "advance")).toBe(2);
    expect(lineBlockedText(outlays, "interim", false)).toContain("Ожидаемые расходы");
  });

  it("offers no line whose terms changed after the estimate", () => {
    const changed = line({ terms_outdated: true });
    expect(invoiceLineQuantityAvailable(changed, "interim")).toBe(0);
    expect(lineBlockedText(changed, "final", false)).toContain("Смета устарела");
  });

  it("accepts an interim of services outside the estimate only", () => {
    const lines = [line()];
    expect(isInvoiceSelectionValid(lines, form({ orderServiceQuantities: { "svc-1": "2" } }), [extra])).toBe(true);
    expect(isInvoiceSelectionValid(lines, form({ orderServiceQuantities: { "svc-1": "3" } }), [extra])).toBe(false);
    expect(isInvoiceSelectionValid(lines, form({}), [extra])).toBe(false);
    expect(createInvoiceLineSelection(lines, "interim", [extra]).orderServiceQuantities).toEqual({ "svc-1": "2" });
    expect(createInvoiceLineSelection(lines, "advance", [extra]).orderServiceQuantities).toEqual({});
  });

  it("subtracts the credit of a quantity billed before and never delivered", () => {
    const outlays = line({
      description: "Voraussichtliche Auslagen",
      quantity: "1",
      unit_price: "1500",
      vat_rate: "0",
      is_cost_passthrough: true,
      final_quantity: "0",
      invoiced_quantity: "1",
      not_delivered_credit_quantity: "1",
      not_delivered_credit_net: "1500",
      not_delivered_credit_gross: "1500",
    });
    const totals = finalInvoiceTotals([line(), outlays], { selectedLineIndexes: [0, 1], lineQuantities: { "0": "2", "1": "0" }, orderServiceQuantities: {} });
    expect(totals.gross).toBe(226.1 - 1500);
  });

  it("never proposes or accepts a cancelled service line in interim, advance, or final billing (T1-26)", () => {
    const cancelled = line({
      description: "Stornierte Leistung",
      quantity: "2",
      // Even if a stale payload had remaining_quantity > 0, service_cancelled / interim_blocked blocks it.
      remaining_quantity: "2",
      final_quantity: "2",
      service_cancelled: true,
      interim_blocked: "service_cancelled",
    });
    const active = line({ description: "Dolmetscherstunden", remaining_quantity: "2", final_quantity: "2" });

    expect(isQuoteLineCancelled(cancelled)).toBe(true);
    expect(isQuoteLineCancelled(active)).toBe(false);
    expect(invoiceLineQuantityAvailable(cancelled, "interim")).toBe(0);
    expect(invoiceLineQuantityAvailable(cancelled, "advance")).toBe(0);
    expect(invoiceLineQuantityAvailable(cancelled, "final")).toBe(0);

    expect(lineBlockedText(cancelled, "interim", false)).toBe("Услуга отменена — не выставляется в счёт");
    expect(lineBlockedText(cancelled, "interim", true)).toBe("Leistung storniert – nicht abrechenbar");

    const interimSelection = createInvoiceLineSelection([cancelled, active], "interim");
    expect(interimSelection.selectedLineIndexes).toEqual([1]);
    expect(interimSelection.lineQuantities).toEqual({ "0": "0", "1": "2" });
    expect(
      isInvoiceSelectionValid([cancelled, active], form({ selectedLineIndexes: [0], lineQuantities: { "0": "1" } })),
    ).toBe(false);
    expect(
      isInvoiceSelectionValid([cancelled, active], form({ selectedLineIndexes: [1], lineQuantities: { "1": "2" } })),
    ).toBe(true);

    const finalSelection = createFinalInvoiceSelection([cancelled, active]);
    expect(finalSelection.selectedLineIndexes).toEqual([1]);
    expect(finalSelection.lineQuantities).toEqual({ "0": "", "1": "2" });
    expect(isFinalSelectionValid([cancelled, active], { ...finalSelection, lineQuantities: { "0": "1", "1": "2" } })).toBe(false);
    expect(isFinalSelectionValid([cancelled, active], finalSelection)).toBe(true);

    const allCancelledQuote = {
      id: "q-cancelled",
      order_id: "o-1",
      patient_id: "p-1",
      quote_number: "KV-20261209-0001",
      order_number: "A-20261209-0001",
      patient_name: "Test Patient",
      status: "accepted",
      active_invoice_types: [],
      line_items: [cancelled],
      delivered_services_outside_quote: [],
    } as unknown as QuoteOption;
    expect(isQuoteAvailableForInvoice(allCancelledQuote, "interim")).toBe(false);
    expect(isQuoteAvailableForInvoice(allCancelledQuote, "final")).toBe(false);
    expect(isQuoteAvailableForInvoice(allCancelledQuote, "advance")).toBe(false);
  });

  it("reads hours paid ahead and partly worked as the hours worked", () => {
    // Eight hours on an interim, five reported: the line bills nothing more,
    // three hours come back.
    const hours = line({
      quantity: "8",
      final_quantity: "0",
      invoiced_quantity: "8",
      not_delivered_credit_quantity: "3",
      delivery_basis: "actual",
    });
    const current = { selectedLineIndexes: [0], lineQuantities: { "0": "" }, orderServiceQuantities: {} };
    expect(finalLineComparison(hours, 0, current)).toMatchObject({ estimate: 8, actual: 5, difference: -3, notDelivered: false });
  });
});
