import { describe, expect, it } from "vitest";

import {
  amountInputText,
  basketCatalogServiceLabel,
  basketDateLabel,
  basketInvoiceSelection,
  basketItemPartlyBilled,
  basketItemRemovable,
  basketOpenQuantity,
  basketQuantityProblem,
  basketQuantityProblemMessage,
  basketUnitRequiresWholeNumber,
  conciergeReceiptStateLabel,
  dayFarBeforeOrder,
  formatBasketQuantityInput,
  invoiceableQuoteId,
  invoiceDraftLine,
  invoiceDraftLineProblem,
  invoiceDraftRest,
  invoiceDraftTotals,
  openBasketItems,
  outlayKindLabel,
  parseBasketAmount,
  parseBasketQuantity,
  receiptKindLabel,
  type BasketConciergeReceipt,
  type BasketItem,
} from "./order-basket";

function item(overrides: Partial<BasketItem> = {}): BasketItem {
  return {
    id: "a",
    kind: "service",
    source: "basket",
    status: "delivered",
    description: "Dolmetscher",
    agency_service_id: "svc",
    service_name: "Dolmetscher",
    unit_label: "hour",
    service_date: "2026-11-30",
    service_date_to: null,
    quantity: "5.00",
    unit_price: "80.00",
    discount_percent: "0.00",
    vat_rate: "19.00",
    vat_category: "standard",
    net: "400.00",
    vat: "76.00",
    gross: "476.00",
    is_cost_passthrough: false,
    outlay_kind: null,
    invoice_note: "Begleitung",
    patient_billable: true,
    not_billable_reason: null,
    document_id: null,
    document_name: null,
    external_invoice_id: null,
    added_by: null,
    added_by_name: null,
    performed_by: null,
    performed_by_name: null,
    added_at: null,
    on_invoice: false,
    quoted: false,
    editable: true,
    basket_item: true,
    ...overrides,
  };
}

describe("order basket", () => {
  it("labels a day or a period in German date format", () => {
    expect(basketDateLabel({ service_date: "2026-11-30", service_date_to: null })).toBe("30.11.2026");
    expect(basketDateLabel({ service_date: "2026-11-30", service_date_to: "2026-12-08" })).toBe("30.11.2026–08.12.2026");
    expect(basketDateLabel({ service_date: null, service_date_to: null })).toBe("—");
  });

  it("names a receipt by its file type, a photo is no PDF (QA T3-09)", () => {
    expect(receiptKindLabel({ document_mime_type: "image/jpeg", document_name: "Kassenbon" })).toBe("JPG");
    expect(receiptKindLabel({ document_mime_type: "image/png", document_name: null })).toBe("PNG");
    expect(receiptKindLabel({ document_mime_type: "application/pdf", document_name: "Rechnung.jpg" })).toBe("PDF");
    expect(receiptKindLabel({ document_mime_type: null, document_name: "Beleg.jpeg" })).toBe("JPG");
    expect(receiptKindLabel({ document_mime_type: null, document_name: "Rechnung 12" })).toBe("PDF");
  });

  it("flags a day more than 30 days before the order, never a later one (QA T3-11)", () => {
    expect(dayFarBeforeOrder("2019-01-01", "2026-12-08")).toBe(true);
    expect(dayFarBeforeOrder("2026-11-08", "2026-12-08")).toBe(false);
    expect(dayFarBeforeOrder("2026-11-07", "2026-12-08")).toBe(true);
    expect(dayFarBeforeOrder("2026-12-09", "2026-12-08")).toBe(false);
    expect(dayFarBeforeOrder("", "2026-12-08")).toBe(false);
    expect(dayFarBeforeOrder("2019-01-01", null)).toBe(false);
  });

  it("names a catalogue service in the Russian picker with the German name the row carries (QA T3-21)", () => {
    const service = { service_name: "Dolmetscherbetreuung", name_ru: "Услуги переводчика" };
    expect(basketCatalogServiceLabel(service, false)).toBe("Услуги переводчика · Dolmetscherbetreuung");
    expect(basketCatalogServiceLabel(service, true)).toBe("Dolmetscherbetreuung");
    expect(basketCatalogServiceLabel({ service_name: "Dolmetscherbetreuung", name_ru: null }, false)).toBe("Dolmetscherbetreuung");
  });

  it("names the kind of a Kostenübernahme in both languages", () => {
    expect(outlayKindLabel("patient_invoice", true)).toBe("Rechnung des Patienten, von uns bezahlt");
    expect(outlayKindLabel("subcontractor", false)).toBe("Субподрядчик");
    expect(outlayKindLabel(null, true)).toBe("");
  });

  it("names where a Concierge receipt stands with the patient's billing (QA T7-19)", () => {
    const receipt = (state: BasketConciergeReceipt["state"], invoice_number: string | null = null, invoice_status: string | null = null) =>
      ({ state, invoice_number, invoice_status });
    expect(conciergeReceiptStateLabel(receipt("awaiting_rebilling"), false)).toBe("Ожидает перевыставления");
    expect(conciergeReceiptStateLabel(receipt("on_patient_invoice", "RE-2026-0042", "sent"), false)).toBe("В счёте пациенту RE-2026-0042");
    expect(conciergeReceiptStateLabel(receipt("on_patient_invoice", "RE-2026-0042", "sent"), true)).toBe("In Patientenrechnung RE-2026-0042");
    expect(conciergeReceiptStateLabel(receipt("on_patient_invoice", "ENTWURF-1", "draft"), false)).toBe("В черновике счёта");
    expect(conciergeReceiptStateLabel(receipt("billed_as_service"), false)).toBe("Через услугу заказа");
    expect(conciergeReceiptStateLabel(receipt("paid_by_patient"), true)).toBe("Vom Patienten bezahlt");
  });

  it("shows a stored amount with two decimals in the dialogs (QA T3-12)", () => {
    expect(amountInputText("45.1")).toBe("45,10");
    expect(amountInputText("45.10")).toBe("45,10");
    expect(amountInputText("1234.5")).toBe("1234,50");
    expect(amountInputText("")).toBe("");
    expect(amountInputText(null)).toBe("");
  });

  it("reads typed amounts", () => {
    expect(parseBasketAmount("1.234,56")).toBe(1234.56);
    expect(parseBasketAmount("4,5")).toBe(4.5);
    expect(parseBasketAmount("4.00")).toBe(4);
    expect(parseBasketAmount("-1")).toBeNull();
    expect(parseBasketAmount("")).toBeNull();
  });

  it("keeps open only billable items on no invoice that were not moved", () => {
    const items = [
      item({ id: "a" }),
      item({ id: "b", patient_billable: false }),
      item({ id: "c", on_invoice: true }),
      item({ id: "d" }),
    ];
    expect(openBasketItems(items, new Set(["d"])).map((entry) => entry.id)).toEqual(["a"]);
  });

  it("bills at most the delivered quantity and names the rest", () => {
    const delivered = item();
    const line = invoiceDraftLine(delivered);
    expect(line).toMatchObject({ quantity: "5.00", note: "Begleitung", remainder: "open" });
    expect(invoiceDraftLineProblem({ quantity: "4" }, delivered)).toBeNull();
    expect(invoiceDraftLineProblem({ quantity: "6" }, delivered)).toBe("above_delivered");
    expect(invoiceDraftLineProblem({ quantity: "0" }, delivered)).toBe("invalid");
    expect(invoiceDraftRest({ quantity: "4" }, delivered)).toBe(1);
    expect(invoiceDraftRest({ quantity: "5" }, delivered)).toBe(0);
    expect(invoiceDraftRest({ quantity: "1" }, item({ is_cost_passthrough: true, quantity: "1" }))).toBe(0);
  });

  it("totals the invoice column like the server: discount, no VAT on outlays", () => {
    const service = item({ id: "s" });
    const outlay = item({ id: "k", is_cost_passthrough: true, quantity: "1", unit_price: "123.45", vat_rate: "0" });
    const totals = invoiceDraftTotals(
      [
        { id: "s", quantity: "4", discount: "10", note: "", remainder: "open" },
        { id: "k", quantity: "1", discount: "0", note: "", remainder: "open" },
      ],
      new Map([["s", service], ["k", outlay]]),
    );
    expect(totals).toEqual({ net: 411.45, vat: 54.72, gross: 466.17 });
  });

  it("sends estimate items as quote lines, concierge items as concierge_service_ids, and the rest as order services", () => {
    const selection = basketInvoiceSelection(
      [
        { id: "quoted", quantity: "4,5", discount: "0", note: "", remainder: "open" },
        { id: "extra", quantity: "1", discount: "0", note: " Apotheke ", remainder: "open" },
        { id: "concierge-1", source: "concierge_service", quantity: "1", discount: "0", note: "", remainder: "open" },
      ],
      [{ source_order_leistung_id: "other" }, { source_order_leistung_id: "quoted" }],
    );
    expect(selection.line_items).toEqual([{ line_index: 1, quantity: "4.5" }]);
    expect(selection.order_services).toEqual([{ order_leistung_id: "extra", quantity: "1", comment: "Apotheke" }]);
    expect(selection.concierge_service_ids).toEqual(["concierge-1"]);
  });

  it("keeps the rest of an estimate line billed in part open and bills it without a split", () => {
    const partly = item({ id: "p", on_invoice: true, editable: false, quoted: true, billed_quantity: "2.00", open_quantity: "3.00", open_gross: "285.60" });
    const whole = item({ id: "w", on_invoice: true, editable: false, billed_quantity: "5.00", open_quantity: "0.00", open_gross: "0.00" });
    expect(basketOpenQuantity(item())).toBe(5);
    expect(basketOpenQuantity(partly)).toBe(3);
    expect(basketOpenQuantity(whole)).toBe(0);
    expect(basketItemPartlyBilled(partly)).toBe(true);
    expect(basketItemPartlyBilled(whole)).toBe(false);
    expect(openBasketItems([partly, whole], new Set()).map((entry) => entry.id)).toEqual(["p"]);
    const line = invoiceDraftLine(partly);
    expect(line.quantity).toBe("3.00");
    expect(invoiceDraftLineProblem(line, partly)).toBeNull();
    expect(invoiceDraftLineProblem({ quantity: "4" }, partly)).toBe("above_delivered");
    // Less than the rest leaves it on the estimate line: no split.
    expect(invoiceDraftRest({ quantity: "1" }, partly)).toBe(0);
  });

  it("picks the newest invoiceable quote", () => {
    expect(
      invoiceableQuoteId([
        { id: "old", status: "superseded", created_at: "2026-11-01" },
        { id: "a", status: "accepted", created_at: "2026-11-10" },
        { id: "b", status: "draft", created_at: "2026-11-20" },
      ]),
    ).toBe("b");
    expect(invoiceableQuoteId([{ id: "x", status: "rejected" }])).toBeNull();
  });

  it("allows removing only unbilled manual basket services and outlays when editing is permitted", () => {
    expect(basketItemRemovable(item(), true)).toBe(true);
    expect(basketItemRemovable(item({ patient_billable: false, is_cost_passthrough: true }), true)).toBe(true);
    expect(basketItemRemovable(item(), false)).toBe(false);
    expect(basketItemRemovable(item({ editable: false }), true)).toBe(false);
    expect(basketItemRemovable(item({ basket_item: false, source: "order" }), true)).toBe(false);
    expect(basketItemRemovable(item({ on_invoice: true }), true)).toBe(false);
    expect(basketItemRemovable(item({ billed_quantity: "0.50" }), true)).toBe(false);
  });

  it("classifies whole-number units (Stück/Fahrt/Termin) vs decimal-allowed units (QA T2-36)", () => {
    for (const whole of [
      "item",
      "items",
      "piece",
      "pieces",
      "pcs",
      "Stk.",
      "Stück",
      "шт.",
      "штука",
      "pro Stück",
      "ride",
      "rides",
      "trip",
      "trips",
      "Fahrt",
      "Fahrten",
      "Transfer",
      "поездка",
      "поездки",
      "appointment",
      "appointments",
      "Termin",
      "Termine",
      "приём",
      "приёмы",
    ]) {
      expect(basketUnitRequiresWholeNumber(whole), `expected whole-number for ${whole}`).toBe(true);
    }

    // Per backend order_document_texts.rs (T2-36), unit/package/Paket/Pauschale/Sitzung stay divisible.
    for (const decimal of [
      "unit",
      "Einheit",
      "ед.",
      "package",
      "Paket",
      "Pauschale",
      "Sitzung",
      "hour",
      "hours",
      "Std.",
      "Stunden",
      "час",
      "ч.",
      "day",
      "Tag",
      "день",
      "month",
      "Monat",
      "min",
      "km",
      "",
      null,
      undefined,
    ]) {
      expect(basketUnitRequiresWholeNumber(decimal), `expected decimals allowed for ${String(decimal)}`).toBe(false);
    }
  });

  it("blocks fractional quantities for Stück/Fahrt/Termin units while allowing them for hours and packages", () => {
    expect(parseBasketQuantity("1,5")).toBe(1.5);
    expect(parseBasketQuantity("1.255")).toBe(1.255);
    expect(parseBasketQuantity("1.")).toBeNull();
    expect(parseBasketQuantity("1,")).toBeNull();

    // Stück/Fahrt/Termin units reject fractional quantities and trailing decimal separators.
    expect(basketQuantityProblem("1", "item")).toBeNull();
    expect(basketQuantityProblem("2.00", "Stück")).toBeNull();
    expect(basketQuantityProblem("2,00", "Termin")).toBeNull();
    expect(basketQuantityProblem("1,5", "item")).toBe("whole_number_required");
    expect(basketQuantityProblem("0.5", "Termin")).toBe("whole_number_required");
    expect(basketQuantityProblem("2.25", "ride")).toBe("whole_number_required");
    expect(basketQuantityProblem("1,", "шт.")).toBe("whole_number_required");
    expect(basketQuantityProblem("0", "item")).toBe("invalid");
    expect(basketQuantityProblem("-2", "item")).toBe("invalid");

    // Hourly, day, package, unit, and Sitzung units allow fractional quantities.
    expect(basketQuantityProblem("1,5", "hour")).toBeNull();
    expect(basketQuantityProblem("0.25", "Std.")).toBeNull();
    expect(basketQuantityProblem("1.5", "day")).toBeNull();
    expect(basketQuantityProblem("0.5", "package")).toBeNull();
    expect(basketQuantityProblem("1.5", "unit")).toBeNull();
    expect(basketQuantityProblem("0.5", "Sitzung")).toBeNull();
    expect(basketQuantityProblem("0", "hour")).toBe("invalid");

    // Localized RU/DE messages.
    expect(basketQuantityProblemMessage("whole_number_required", false, "item")).toContain("целое число");
    expect(basketQuantityProblemMessage("whole_number_required", true, "item")).toContain("ganze Zahl");
    expect(basketQuantityProblemMessage("invalid", false, "item")).toContain("целое число больше нуля");
    expect(basketQuantityProblemMessage("invalid", true, "hour")).toContain("Menge größer als null");
  });

  it("formats whole-number unit quantities cleanly and blocks fractional splits in the invoice column", () => {
    expect(formatBasketQuantityInput("2.00", "item")).toBe("2");
    expect(formatBasketQuantityInput("1.50", "item")).toBe("1,50");
    expect(formatBasketQuantityInput("2.50", "hour")).toBe("2,50");

    const pieceItem = item({ id: "stk", unit_label: "Stück", quantity: "3.00" });
    expect(invoiceDraftLine(pieceItem).quantity).toBe("3");
    expect(invoiceDraftLineProblem({ quantity: "2" }, pieceItem)).toBeNull();
    expect(invoiceDraftLineProblem({ quantity: "3.00" }, pieceItem)).toBeNull();
    expect(invoiceDraftLineProblem({ quantity: "1,5" }, pieceItem)).toBe("whole_number_required");
    expect(invoiceDraftLineProblem({ quantity: "0.5" }, pieceItem)).toBe("whole_number_required");
    expect(invoiceDraftLineProblem({ quantity: "4" }, pieceItem)).toBe("above_delivered");

    // Hourly and package items still support fractional splits.
    const hourItem = item({ id: "hrs", unit_label: "hour", quantity: "5.00" });
    expect(invoiceDraftLineProblem({ quantity: "2,5" }, hourItem)).toBeNull();
    expect(invoiceDraftRest({ quantity: "2,5" }, hourItem)).toBe(2.5);
    const packageItem = item({ id: "pkg", unit_label: "Paket", quantity: "2.00" });
    expect(invoiceDraftLineProblem({ quantity: "0,5" }, packageItem)).toBeNull();
  });
});
