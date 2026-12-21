import { describe, expect, it } from "vitest";

import { hasCyrillicText } from "./patient-billing-tab";

import {
  buildDirectOrderServicesPayload,
  buildExternalInvoiceDescriptions,
  openServicesGrossTotal,
  selectableOpenServicesForDraft,
  visibleOpenServicesForDraft,
  type BillingOpenService,
} from "./patient-billing-tab";
import { conciergeServiceState, type BillingConciergeService } from "./patient-billing-concierge";

function openService(overrides: Partial<BillingOpenService> = {}): BillingOpenService {
  return {
    id: "svc-1",
    order_id: "ord-1",
    order_number: "AUF-001",
    order_status: "completed",
    status: "delivered",
    description: "Dolmetscherdienst",
    name: "Dolmetscherdienst",
    unit: "Std.",
    service_date: "2026-10-01",
    service_date_to: null,
    quantity: "2",
    billed_quantity: "0",
    open_quantity: "2",
    unit_price: "95.00",
    vat_rate: "19",
    discount_percent: "0",
    currency: "EUR",
    net: "190.00",
    vat: "36.10",
    gross: "226.10",
    open_gross: "226.10",
    is_cost_passthrough: false,
    outlay_kind: null,
    invoice_note: "Termin Kardiologie",
    performed_by_name: "Anna Muster",
    ...overrides,
  };
}

function concierge(overrides: Partial<BillingConciergeService> = {}): BillingConciergeService {
  return {
    id: "cs-1",
    title: "Transfer Flughafen",
    service_kind: "transfer",
    order_id: "ord-1",
    order_number: "AUF-001",
    service_date: "2026-10-02",
    currency: "EUR",
    quantity: "1",
    unit_price: "120.00",
    sale_price_net: "120.00",
    invoice_id: null,
    invoice_number: null,
    billable: true,
    ...overrides,
  };
}

describe("patient-level multi-order open services in patient billing tab", () => {
  const fromCompletedOrder = openService({
    id: "svc-completed",
    order_id: "ord-1",
    order_number: "AUF-001",
    order_status: "completed",
    description: "Kostenübernahme: Labor Berlin Nr. 99",
    is_cost_passthrough: true,
    outlay_kind: "patient_invoice",
    quantity: "1",
    open_quantity: "1",
    unit_price: "340.50",
    vat_rate: "0",
    net: "340.50",
    vat: "0.00",
    gross: "340.50",
    open_gross: "340.50",
    invoice_note: "Nachzügler Laborrechnung",
  });
  const fromActiveOrder = openService({
    id: "svc-active",
    order_id: "ord-2",
    order_number: "AUF-002",
    order_status: "active",
    open_gross: "226.10",
  });
  const otherCurrencyService = openService({
    id: "svc-usd",
    order_id: "ord-3",
    order_number: "AUF-003",
    order_status: "completed",
    currency: "USD",
    open_gross: "100.00",
  });

  it("shows and allows selecting open services across all orders (including completed) when 'Ohne Auftrag' is active", () => {
    const all = [fromCompletedOrder, fromActiveOrder, otherCurrencyService];
    expect(visibleOpenServicesForDraft(all, "").map(s => s.id)).toEqual([
      "svc-completed",
      "svc-active",
      "svc-usd",
    ]);
    const selectable = selectableOpenServicesForDraft(all, "", "EUR");
    expect(selectable.map(s => s.id)).toEqual(["svc-completed", "svc-active"]);
    expect(openServicesGrossTotal(selectable)).toBe(566.6);
  });

  it("filters open services to the chosen order when a single order is selected", () => {
    const all = [fromCompletedOrder, fromActiveOrder];
    expect(visibleOpenServicesForDraft(all, "ord-1").map(s => s.id)).toEqual(["svc-completed"]);
    expect(selectableOpenServicesForDraft(all, "ord-2", "EUR").map(s => s.id)).toEqual(["svc-active"]);
  });

  it("builds order_services payload preserving default notes unless explicitly edited", () => {
    const payload = buildDirectOrderServicesPayload(
      [fromCompletedOrder, fromActiveOrder],
      { "svc-active": "  Begleitung Klinik  " },
    );
    expect(payload).toEqual([
      { order_leistung_id: "svc-completed", quantity: "1" },
      { order_leistung_id: "svc-active", quantity: "2", comment: "Begleitung Klinik" },
    ]);
  });

  it("sends only edited receipt line texts that differ from the default", () => {
    expect(buildExternalInvoiceDescriptions(
      ["ext-1", "ext-2", "ext-3", "ext-4"],
      { "ext-1": "Transfer Flughafen", "ext-2": "Hotel", "ext-3": "Taxi", "ext-4": null },
      { "ext-1": "  Flughafentransfer am 02.10.  ", "ext-2": " Hotel ", "ext-3": "   ", "ext-5": "Not selected" },
    )).toEqual({ "ext-1": "Flughafentransfer am 02.10." });
  });

  it("allows combining concierge services from multiple orders on an orderless patient invoice", () => {
    const c1 = concierge({ id: "cs-1", order_id: "ord-1", order_number: "AUF-001" });
    const c2 = concierge({ id: "cs-2", order_id: "ord-2", order_number: "AUF-002" });
    expect(conciergeServiceState(c1, { orderId: "", currency: "EUR" })).toBe("selectable");
    expect(conciergeServiceState(c2, { orderId: "", currency: "EUR" })).toBe("selectable");
  });
});

describe("re-billing line text", () => {
  it("notices a line written in Cyrillic", () => {
    expect(hasCyrillicText("Купил лекарство")).toBe(true);
    expect(hasCyrillicText("Transfer zum Flughafen, 2 Std.")).toBe(false);
    expect(hasCyrillicText(null)).toBe(false);
  });
});
