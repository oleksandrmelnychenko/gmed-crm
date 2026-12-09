import { describe, expect, it } from "vitest";

import { ApiRequestError } from "@/lib/api";

import {
  blankLeistungForm,
  canCompleteOrderChecklistItem,
  estimateServices,
  externalInvoiceCreateStatuses,
  externalInvoiceStatusTransitions,
  formatDate,
  formatDateOnly,
  formatDateTime,
  formatOptionalCurrency,
  inputDateTimeToApiValue,
  leistungLineAmounts,
  leistungVatLabel,
  orderProcessGatesToForm,
  orderServiceTariff,
  sumDeliveredLeistungGross,
  sumLeistungGross,
  summarizeLeistungMetrics,
  supplierInvoiceServiceOptions,
  supplierInvoiceServiceRequired,
  supplierInvoiceServiceRequiredText,
  sumLeistungTotals,
  withCostPassthrough,
  withTaxProfile,
  workflowChecklistErrorText,
} from "./order-model";
import type { Leistung, OrderProcessGates } from "./types";

describe("externalInvoiceStatusTransitions", () => {
  it("keeps incoming invoices on the explicit approval path", () => {
    expect(externalInvoiceStatusTransitions("expected")).toEqual([
      "received",
      "cancelled",
    ]);
    expect(externalInvoiceStatusTransitions("received")).toEqual([
      "approved",
      "cancelled",
    ]);
    expect(externalInvoiceStatusTransitions("approved")).toEqual([
      "paid",
      "cancelled",
    ]);
  });

  it("treats paid and cancelled invoices as terminal", () => {
    expect(externalInvoiceStatusTransitions("paid")).toEqual([]);
    expect(externalInvoiceStatusTransitions("cancelled")).toEqual([]);
  });

  it("leaves approval and payment to finance", () => {
    expect(externalInvoiceStatusTransitions("received", false)).toEqual(["cancelled"]);
    expect(externalInvoiceStatusTransitions("approved", false)).toEqual(["cancelled"]);
    expect(externalInvoiceStatusTransitions("expected", false)).toEqual([
      "received",
      "cancelled",
    ]);
    expect(externalInvoiceCreateStatuses(false)).toEqual(["expected", "received", "cancelled"]);
    // QA T5-40: approval is its own step, also for Billing and the CEO.
    expect(externalInvoiceCreateStatuses(true)).toEqual(["expected", "received", "paid", "cancelled"]);
  });
});

describe("order workspace dates", () => {
  it("shows every date as DD.MM.YYYY, whatever the staff language", () => {
    expect(formatDate("2026-09-27", "ru-RU")).toBe("27.09.2026");
    expect(formatDateOnly("2026-09-27", "ru-RU")).toBe("27.09.2026");
    // 14:05 in Berlin (CEST, UTC+2).
    const timestamp = "2026-09-27T12:05:00Z";
    expect(formatDateTime(timestamp, "ru-RU")).toBe("27.09.2026 14:05");
    expect(formatDateOnly(timestamp, "de-DE")).toBe("27.09.2026");
  });

  it("shows timestamps in Berlin time whatever the browser zone", () => {
    // 23:30 in Berlin, already 28 Sep in Kyiv.
    expect(formatDateTime("2026-09-27T21:30:00Z", "ru-RU")).toBe("27.09.2026 23:30");
    expect(formatDate("2026-09-27T21:30:00Z")).toBe("27.09.2026");
    // 00:30 in Berlin, still 27 Sep in UTC.
    expect(formatDateTime("2026-09-27T22:30:00Z", "de-DE")).toBe("28.09.2026 00:30");
    expect(formatDateOnly("2026-09-27T22:30:00Z", "de-DE")).toBe("28.09.2026");
  });

  it("reads datetime-local values as Berlin time", () => {
    expect(inputDateTimeToApiValue("2026-09-27T23:30")).toBe("2026-09-27T21:30:00.000Z");
    expect(inputDateTimeToApiValue("2026-12-01T09:00")).toBe("2026-12-01T08:00:00.000Z");
    expect(inputDateTimeToApiValue("")).toBeNull();
    expect(inputDateTimeToApiValue("  ")).toBeNull();
    expect(inputDateTimeToApiValue("not a date")).toBeNull();
  });

  it("prefills debt follow-up times in Berlin time", () => {
    const form = orderProcessGatesToForm({
      package_coverage_status: "not_required",
      debt_management: {
        status: "in_follow_up",
        next_review_at: "2026-09-27T21:30:00Z",
        last_contact_at: "2026-09-27T22:30:00Z",
      },
    } as unknown as OrderProcessGates);
    expect(form.debtNextReviewAt).toBe("2026-09-27T23:30");
    expect(form.debtLastContactAt).toBe("2026-09-28T00:30");
  });

  it("does not show a time for date-only values", () => {
    expect(formatDateTime("2026-09-27", "ru-RU")).toBe("27.09.2026");
    // A date stored as a UTC-midnight timestamp is not "27.09.2026, 03:00".
    expect(formatDateTime("2026-09-27T00:00:00+00:00", "ru-RU")).toBe("27.09.2026");
    expect(formatDateTime("2026-09-27T00:00:00Z", "de-DE")).toBe("27.09.2026");
    expect(formatDate("2026-09-27T00:00:00.000Z")).toBe("27.09.2026");
  });

  it("keeps empty and unparseable values readable", () => {
    expect(formatDate(null, "de-DE", "—")).toBe("—");
    expect(formatDateTime("not a date", "de-DE", "—")).toBe("not a date");
  });
});

describe("formatOptionalCurrency", () => {
  it("does not render unavailable financial values as zero", () => {
    expect(formatOptionalCurrency(null, "EUR", "de-DE", "Nicht berechenbar"))
      .toBe("Nicht berechenbar");
    expect(formatOptionalCurrency("12.50", "EUR")).toContain("12,50");
  });
});

describe("blankLeistungForm", () => {
  it("starts as a manual service until a catalog item is selected", () => {
    expect(blankLeistungForm()).toMatchObject({
      agencyServiceId: "",
      agencyServicePriceVersionId: "",
      description: "",
      quantity: "1",
      unitPrice: "",
      currency: "EUR",
      vatRate: "19",
    });
  });
});

describe("sumLeistungTotals", () => {
  const line = (status: Leistung["status"], quantity: string, unitPrice: string) =>
    ({ status, quantity, unit_price: unitPrice }) as Leistung;

  it("leaves cancelled service lines out of the net total", () => {
    expect(sumLeistungTotals([
      line("planned", "2", "100"),
      line("approved", "1", "50.5"),
      line("cancelled", "3", "80"),
    ])).toBeCloseTo(250.5);
  });
});

describe("summarizeLeistungMetrics", () => {
  const line = (status: Leistung["status"], extra: Partial<Leistung> = {}) =>
    ({ status, quantity: "1", unit_price: "100", vat_rate: "19", is_cost_passthrough: false, ...extra }) as Leistung;

  it("counts delivered and approved services, also after invoicing, and leaves cancelled lines out", () => {
    expect(
      summarizeLeistungMetrics([
        line("planned"),
        line("delivered", { delivered_at: "2026-10-01T10:00:00Z" }),
        line("approved", { delivered_at: "2026-10-01T10:00:00Z", approved_at: "2026-10-02T10:00:00Z" }),
        line("invoiced", { delivered_at: "2026-10-01T10:00:00Z", approved_at: "2026-10-02T10:00:00Z" }),
        line("cancelled"),
      ]),
    ).toEqual({
      total: 4,
      cancelled: 1,
      delivered: 3,
      awaitingApproval: 1,
      approved: 2,
      net: 400,
      gross: 476,
    });
  });

  it("does not count a service invoiced in advance as delivered or approved (QA D3-07)", () => {
    const metrics = summarizeLeistungMetrics([line("invoiced"), line("invoiced"), line("planned")]);
    expect(metrics.total).toBe(3);
    expect(metrics.delivered).toBe(0);
    expect(metrics.approved).toBe(0);
    expect(metrics.awaitingApproval).toBe(0);
  });

  it("excludes basket actuals from estimateServices so basket items never duplicate into the estimate or double totals", () => {
    const planned1 = line("planned", { id: "p1", quantity: "4", unit_price: "60", basket_item: false });
    const planned2 = line("planned", { id: "p2", quantity: "1", unit_price: "360", basket_item: false });
    const planned3 = line("planned", { id: "p3", quantity: "2", unit_price: "100", basket_item: false });
    const basket1 = line("delivered", { id: "b1", quantity: "1", unit_price: "360", delivered_at: "2026-11-17T10:00:00Z", basket_item: true });
    const basket2 = line("delivered", { id: "b2", quantity: "2", unit_price: "100", delivered_at: "2026-11-27T10:00:00Z", basket_item: true });

    const estimate = estimateServices([planned1, planned2, planned3, basket1, basket2]);
    expect(estimate.map((item) => item.id)).toEqual(["p1", "p2", "p3"]);

    const metrics = summarizeLeistungMetrics(estimate);
    expect(metrics.total).toBe(3);
    expect(metrics.awaitingApproval).toBe(0);
    expect(metrics.net).toBe(800);
    expect(metrics.gross).toBe(952);
  });

  it("sums the delivered part of the order only (QA T2-09)", () => {
    expect(
      sumDeliveredLeistungGross([
        line("planned"),
        line("delivered", { delivered_at: "2026-10-01T10:00:00Z" }),
        line("approved", { delivered_at: "2026-10-01T10:00:00Z", approved_at: "2026-10-02T10:00:00Z" }),
        // Invoiced in advance, never delivered.
        line("invoiced"),
        line("cancelled", { delivered_at: "2026-10-01T10:00:00Z" }),
        // Basket actuals stay out while the order has estimate lines.
        line("delivered", { delivered_at: "2026-10-01T10:00:00Z", basket_item: true }),
      ]),
    ).toBe(238);
    // Without estimate lines the billed basket items are the order total.
    expect(
      sumDeliveredLeistungGross([
        line("delivered", { delivered_at: "2026-10-01T10:00:00Z", basket_item: true }),
        line("delivered", {
          delivered_at: "2026-10-01T10:00:00Z",
          basket_item: true,
          patient_billable: false,
        }),
      ]),
    ).toBe(119);
  });
});

describe("leistungLineAmounts / sumLeistungGross", () => {
  const line = (
    status: Leistung["status"],
    quantity: string,
    unitPrice: string,
    vatRate: string,
    isCostPassthrough = false,
  ) =>
    ({
      status,
      quantity,
      unit_price: unitPrice,
      unit_price_snapshot: unitPrice,
      vat_rate: vatRate,
      vat_rate_snapshot: vatRate,
      is_cost_passthrough: isCostPassthrough,
    }) as Leistung;

  it("shows the billed 0 % for a pass-through line and its purchase rate as info", () => {
    expect(leistungVatLabel(line("planned", "3", "120", "7", true), "de-DE", "ru")).toBe(
      "0 % (закупка 7 %)",
    );
    expect(leistungVatLabel(line("planned", "3", "120", "7", true), "de-DE", "de")).toBe(
      "0 % (Einkauf 7 %)",
    );
    expect(leistungVatLabel(line("planned", "3", "120", "0", true), "de-DE", "ru")).toBe("0 %");
    expect(leistungVatLabel(line("planned", "2.5", "95", "19"), "de-DE", "ru")).toBe("19 %");
  });

  it("rounds each line like quotes and invoices", () => {
    expect(leistungLineAmounts(line("planned", "2.5", "95", "19"))).toEqual({
      net: 237.5,
      vat: 45.13,
      gross: 282.63,
    });
    // Pass-through costs carry no VAT even with a rate on the line.
    expect(leistungLineAmounts(line("planned", "1", "100", "19", true)).gross).toBe(100);
  });

  it("is the gross order total: amendment line included, cancelled lines left out", () => {
    expect(
      sumLeistungGross([
        line("planned", "1", "550", "0"),
        // An approved amendment of +150 EUR gross at 19 %.
        line("approved", "1", "126.05", "19"),
        line("cancelled", "3", "80", "19"),
      ]),
    ).toBe(700);
  });
});

describe("canCompleteOrderChecklistItem (QA F-C10)", () => {
  const item = { owner_user_id: "u-billing" };
  it("offers «Завершить» to the roles the server lets complete the item", () => {
    expect(canCompleteOrderChecklistItem({ role: "ceo", id: "x" }, item)).toBe(true);
    expect(canCompleteOrderChecklistItem({ role: "patient_manager", id: "x" }, item)).toBe(true);
    expect(canCompleteOrderChecklistItem({ role: "billing", id: "u-billing" }, item)).toBe(true);
  });
  it("hides it from the read-only CEO assistant and from billing on others' items", () => {
    expect(canCompleteOrderChecklistItem({ role: "ceo_assistant", id: "u-billing" }, item)).toBe(false);
    expect(canCompleteOrderChecklistItem({ role: "billing", id: "other" }, item)).toBe(false);
    expect(canCompleteOrderChecklistItem(null, item)).toBe(false);
  });
});

describe("workflowChecklistErrorText (QA F-C10)", () => {
  const texts = { fallback: "Не удалось", forbidden: "Для вашей роли это действие недоступно." };
  it("never shows the raw English server text", () => {
    const refused = new ApiRequestError("Insufficient permissions", {
      status: 403,
      code: "Forbidden",
      body: { error: "Forbidden", message: "Insufficient permissions" },
    });
    expect(workflowChecklistErrorText(refused, texts)).toBe(texts.forbidden);
    const conflict = new ApiRequestError("reopen it first", {
      status: 409,
      body: { error: "Conflict", message: "reopen it first" },
    });
    expect(workflowChecklistErrorText(conflict, texts)).toBe(texts.fallback);
  });
});

describe("supplier invoice service options", () => {
  it("lists pass-through and clinic lines, not GMED's own catalogue services", () => {
    const line = (id: string, extra: Partial<Leistung>) =>
      ({ id, status: "planned", is_cost_passthrough: false, provider_id: null, agency_service_id: null, ...extra }) as Leistung;
    const lines = [
      line("own", { agency_service_id: "svc-interpreter" }),
      line("passthrough", { is_cost_passthrough: true, agency_service_id: "svc-outlays" }),
      line("clinic", { provider_id: "clinic-1", agency_service_id: "svc-mrt", planned_partner_cost_gross: "800" }),
      line("organisation", { provider_id: "clinic-1", agency_service_id: "svc-org" }),
      line("manual", {}),
      line("doctor-visit", { provider_id: "clinic-1" }),
      line("cancelled", { is_cost_passthrough: true, status: "cancelled" }),
    ];
    expect(supplierInvoiceServiceOptions(lines).map((item) => item.id)).toEqual(["passthrough", "clinic"]);
    // A line linked before stays selectable.
    expect(supplierInvoiceServiceOptions(lines, "own").map((item) => item.id)).toEqual(["own", "passthrough", "clinic"]);
  });

  it("is mandatory while the order has a pass-through line that is not cancelled (owner 2026-11-30)", () => {
    const line = (id: string, extra: Partial<Leistung>) =>
      ({ id, status: "planned", is_cost_passthrough: false, provider_id: null, agency_service_id: null, ...extra }) as Leistung;
    expect(supplierInvoiceServiceRequired(undefined)).toBe(false);
    expect(supplierInvoiceServiceRequired([
      line("own", {}),
      line("clinic", { provider_id: "clinic-1", planned_partner_cost_gross: "800" }),
      line("cancelled", { is_cost_passthrough: true, status: "cancelled" }),
    ])).toBe(false);
    expect(supplierInvoiceServiceRequired([line("passthrough", { is_cost_passthrough: true, status: "delivered" })])).toBe(true);
  });

  it("says to choose the service when a change would leave the invoice unlinked (owner 2026-11-30)", () => {
    const refused = new ApiRequestError("Choose the order service this supplier invoice belongs to", {
      status: 422,
      code: "external_invoice_service_required",
    });
    expect(supplierInvoiceServiceRequiredText(refused, "ru")).toBe("Выберите услугу заказа, которую оплачивает этот счёт.");
    expect(supplierInvoiceServiceRequiredText(refused, "de")).toBe("Bitte die Leistung des Auftrags wählen, die diese Rechnung bezahlt.");
    expect(supplierInvoiceServiceRequiredText(new ApiRequestError("other", { status: 422, code: "invalid" }), "ru")).toBeNull();
    expect(supplierInvoiceServiceRequiredText(new Error("plain"), "ru")).toBeNull();
  });
});

describe("position tax profile (owner 2026-11-19)", () => {
  const profiles = [
    { id: "std", profile_key: "standard_vat", name: "Standard", vat_rate: "19", vat_category: "standard", is_active: true },
    { id: "pt", profile_key: "pass_through_0", name: "Durchlaufender Posten 0 %", vat_rate: "0", vat_category: "pass_through", is_active: true },
  ];

  it("gives a pass-through cost the pass-through profile at 0 %", () => {
    const form = { ...blankLeistungForm(), vatRate: "19", discountPercent: "10" };
    const transit = withCostPassthrough(form, true, profiles);
    expect(transit).toMatchObject({ isCostPassthrough: true, taxProfileId: "pt", vatRate: "0", discountPercent: "" });
    expect(withCostPassthrough(transit, false, profiles)).toMatchObject({ isCostPassthrough: false, taxProfileId: "" });
  });

  it("takes the VAT rate of a picked profile", () => {
    expect(withTaxProfile({ ...blankLeistungForm(), vatRate: "7" }, "std", profiles)).toMatchObject({ taxProfileId: "std", vatRate: "19" });
    expect(withTaxProfile(blankLeistungForm(), "", profiles).taxProfileId).toBe("");
  });

  it("carries the order tariff's tax profile and discount to subsequent lines of the same service", () => {
    const existing = {
      id: "l1",
      agency_service_id: "svc-1",
      agency_service_price_version_id: "pv-1",
      status: "planned",
      is_cost_passthrough: false,
      unit_price_snapshot: "120",
      vat_rate_snapshot: "0",
      discount_percent: "15",
      tax_profile_id: "tp-0",
    } as Leistung;
    expect(orderServiceTariff([existing], "svc-1")).toEqual({
      priceVersionId: "pv-1",
      unitPrice: "120",
      vatRate: "0",
      discountPercent: "15",
      taxProfileId: "tp-0",
    });
  });
});
