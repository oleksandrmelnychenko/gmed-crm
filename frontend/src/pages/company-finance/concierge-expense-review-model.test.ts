import { describe, expect, it } from "vitest";

import {
  buildExpensePostPayload,
  defaultExpenseAccount,
  eligibleExpenseOrderServices,
  externalInvoiceCodeLabel,
  filterConciergeExpenseQueue,
  proposedExpenseOrderId,
  resolveStableRequestId,
  unmappedTransitLines,
  proposedExpensePartnerId,
  validateExpensePostForm,
  validateExpenseRejection,
} from "./concierge-expense-review-model";
import type {
  CompanyConciergeExpenseContext,
  CompanyConciergeExpenseItem,
  CompanyConciergeServiceSummary,
  CompanyFinancialAccount,
} from "./types";

function expense(overrides: Partial<CompanyConciergeExpenseItem> = {}): CompanyConciergeExpenseItem {
  return {
    id: "expense-1",
    concierge_service_id: null,
    task_id: "task-1",
    patient_id: "patient-1",
    order_id: null,
    order_number: null,
    order_leistung_id: null,
    order_leistung_name: null,
    vendor: "Fahrdienst Berlin",
    expense_date: "2026-08-18",
    amount_net: "100.00",
    amount_vat: "19.00",
    amount_gross: "119.00",
    currency: "EUR",
    paid_by: "agency",
    service_delivered: true,
    note: null,
    status: "pending_review",
    submitted_by: { id: "user-1", display_name: "Concierge" },
    submitted_at: "2026-08-19T10:00:00Z",
    receipt: {
      document_id: "document-1",
      original_filename: "receipt.pdf",
      mime_type: "application/pdf",
      file_size: 1000,
      download_url: "/receipt",
    },
    external_invoice: null,
    balance_consequence: {
      posting_pending: true,
      patient_receivable_gross: "0.00",
      company_paid_gross: "0.00",
      provider_liability_gross: "0.00",
      intended_patient_receivable_gross: "119.00",
      intended_company_paid_gross: "119.00",
      intended_provider_liability_gross: "0.00",
    },
    history: [],
    ...overrides,
  };
}

const service: CompanyConciergeServiceSummary = {
  id: null,
  task_id: "task-1",
  patient_id: "patient-1",
  patient_name: "Anna Patient",
  patient_pid: "P-001",
  title: "Transfer",
  status: "completed",
  currency: "EUR",
  provider_id: "provider-1",
  provider_name: "Fahrdienst Berlin",
};

const context: CompanyConciergeExpenseContext = {
  patient: { id: "patient-1", display_name: "Anna Patient", pid: "P-001" },
  service: null,
  task: {
    id: "task-1",
    title: "Transfer",
    currency: "EUR",
    provider_id: "provider-1",
    assigned_to: "user-1",
    assigned_by: "user-2",
  },
  mapped_order: null,
  eligible_orders: [
    {
      id: "order-eur",
      order_number: "O-100",
      currency: "EUR",
      status: "active",
      leistungen: [
        { id: "line-match", name: "Transfer", description: null, provider_id: "provider-1" },
        { id: "line-other", name: "Other", description: null, provider_id: "provider-2" },
      ],
    },
    {
      id: "order-usd",
      order_number: "O-200",
      currency: "USD",
      status: "active",
      leistungen: [],
    },
  ],
};

const account: CompanyFinancialAccount = {
  id: "account-1",
  name: "Bank EUR",
  account_type: "bank",
  currency: "EUR",
  iban: null,
  opening_balance: "0.00",
  opening_balance_on: "2026-01-01",
  movement_balance: "0.00",
  adjustment_balance: "0.00",
  transfer_balance: "0.00",
  current_balance: "0.00",
  movement_count: 0,
  transfer_count: 0,
  latest_movement_on: null,
  is_default: true,
  is_active: true,
  created_at: "2026-01-01T00:00:00Z",
  updated_at: "2026-01-01T00:00:00Z",
};

describe("Concierge expense finance review model", () => {
  it("filters the server-provided review queue by status, patient, or vendor", () => {
    const posted = expense({ id: "posted", status: "posted", submitted_at: "2026-08-20T10:00:00Z" });
    const pending = expense({ id: "pending", status: "pending_review" });
    const rows = [
      { ...pending, service },
      { ...posted, service },
    ];

    expect(filterConciergeExpenseQueue(rows, "pending_review", "anna")).toHaveLength(1);
    expect(filterConciergeExpenseQueue(rows, "all", "fahrdienst")).toHaveLength(2);
  });

  it("keeps order and service choices currency- and provider-safe", () => {
    expect(eligibleExpenseOrderServices(expense(), context, "order-eur").map((row) => row.id))
      .toEqual(["line-match"]);
    expect(eligibleExpenseOrderServices(expense(), context, "order-usd")).toEqual([]);
  });

  it("requires complete agency settlement fields and strips them for other payers", () => {
    const form = {
      orderId: "order-eur",
      orderLeistungId: "line-match",
      financialAccountId: "",
      paidOn: "",
      paymentMethod: "bank_transfer" as const,
      paymentReference: "",
    };
    expect(validateExpensePostForm(expense(), context, [account], form, "2026-08-20"))
      .toEqual(expect.arrayContaining([
        "paid_on_required",
        "financial_account_required",
        "payment_reference_required",
      ]));

    const patientExpense = expense({ paid_by: "patient" });
    expect(buildExpensePostPayload(patientExpense, {
      ...form,
      financialAccountId: "stale-account",
      paidOn: "2026-08-19",
      paymentReference: "stale reference",
    }, "request-1")).toMatchObject({
      financial_account_id: null,
      paid_on: null,
      payment_method: null,
      payment_reference: null,
    });
  });

  it("allows finance to post a Concierge expense without assigning an order", () => {
    const form = {
      orderId: "",
      orderLeistungId: "",
      providerId: "",
      financialAccountId: "account-1",
      paidOn: "2026-08-19",
      paymentMethod: "bank_transfer" as const,
      paymentReference: "BANK-OPTIONAL-ORDER",
    };

    expect(validateExpensePostForm(expense(), context, [account], form, "2026-08-20"))
      .toEqual([]);
    expect(buildExpensePostPayload(expense(), form, "request-orderless"))
      .toMatchObject({
        request_id: "request-orderless",
        order_id: null,
        order_leistung_id: null,
      });
  });

  it("posts a GMED-paid receipt of an unregistered vendor but keeps a partner for unpaid ones", () => {
    const form = {
      orderId: "",
      orderLeistungId: "",
      providerId: "",
      financialAccountId: "account-1",
      paidOn: "2026-08-19",
      paymentMethod: "bank_transfer" as const,
      paymentReference: "",
    };
    const partnerless = {
      ...context,
      task: { ...context.task!, provider_id: null },
    };
    const restaurant = expense({ vendor: "Ristorante Da Mario" });
    expect(validateExpensePostForm(restaurant, partnerless, [account], form, "2026-08-20"))
      .not.toContain("provider_required");
    expect(validateExpensePostForm(expense({ vendor: "  " }), partnerless, [account], form, "2026-08-20"))
      .toContain("provider_required");
    expect(validateExpensePostForm(expense({ paid_by: "unpaid" }), partnerless, [account], form, "2026-08-20"))
      .toContain("provider_required");
    const withPartners = { ...partnerless, partners: [{ id: "partner-9", name: "Hotel Adler" }] };
    const unpaid = expense({ paid_by: "unpaid", vendor: " hotel adler " });
    expect(proposedExpensePartnerId(unpaid, withPartners)).toBe("partner-9");
    expect(validateExpensePostForm(unpaid, withPartners, [account], { ...form, providerId: "partner-9" }, "2026-08-20"))
      .not.toContain("provider_required");
    expect(validateExpensePostForm(unpaid, withPartners, [account], { ...form, providerId: "other" }, "2026-08-20"))
      .toContain("provider_required");
    // The task has a partner, the unpaid receipt names another vendor.
    const foreign = {
      ...context,
      task: { ...context.task!, provider_id: "partner-1" },
      partners: [{ id: "partner-1", name: "Berlin Driver" }, { id: "partner-9", name: "Hotel Adler" }],
    };
    expect(validateExpensePostForm(unpaid, foreign, [account], form, "2026-08-20"))
      .toContain("provider_required");
    expect(validateExpensePostForm(unpaid, foreign, [account], { ...form, providerId: "partner-1" }, "2026-08-20"))
      .toContain("provider_required");
    expect(validateExpensePostForm(unpaid, foreign, [account], { ...form, providerId: "partner-9" }, "2026-08-20"))
      .not.toContain("provider_required");
    expect(validateExpensePostForm(expense({ paid_by: "unpaid", vendor: "berlin driver" }), foreign, [account], form, "2026-08-20"))
      .not.toContain("provider_required");
  });

  it("reuses request ids only for an identical retry payload", () => {
    const registry = new Map();
    let counter = 0;
    const generate = () => `request-${++counter}`;
    expect(resolveStableRequestId(registry, "post:expense-1", { order: "a" }, generate))
      .toBe("request-1");
    expect(resolveStableRequestId(registry, "post:expense-1", { order: "a" }, generate))
      .toBe("request-1");
    expect(resolveStableRequestId(registry, "post:expense-1", { order: "b" }, generate))
      .toBe("request-2");
    expect(validateExpenseRejection("  missing receipt  ")).toBe(true);
    expect(validateExpenseRejection("   ")).toBe(false);
  });

  it("proposes the order of the Concierge service when the receipt names none (QA 2026-11-12 C-1)", () => {
    const linked = { ...context, mapped_order: context.eligible_orders[0] };
    expect(proposedExpenseOrderId(expense(), linked)).toBe("order-eur");
    expect(proposedExpenseOrderId(expense(), context)).toBe("");
    expect(proposedExpenseOrderId(expense({ order_id: "order-x" }), linked)).toBe("order-x");
    expect(proposedExpenseOrderId(expense(), { ...context, mapped_order: context.eligible_orders[1] })).toBe("");
  });

  it("proposes the patient's only active order for a standalone task receipt (QA 2026-12-08 T7-20)", () => {
    const oneActive: CompanyConciergeExpenseContext = {
      ...context,
      eligible_orders: [context.eligible_orders[0], { ...context.eligible_orders[1], status: "completed" }],
    };
    expect(proposedExpenseOrderId(expense(), oneActive)).toBe("order-eur");
    expect(proposedExpenseOrderId(expense(), context)).toBe("");
    const paused = {
      ...oneActive,
      eligible_orders: oneActive.eligible_orders.map((order) => ({ ...order, status: "paused" })),
    };
    expect(proposedExpenseOrderId(expense(), paused)).toBe("");
    expect(proposedExpenseOrderId(expense({ currency: "USD" }), oneActive)).toBe("");
    const serviceContext: CompanyConciergeExpenseContext = {
      ...oneActive,
      service: { id: "service-1", title: "Transfer", currency: "EUR", provider_id: null },
      task: null,
    };
    expect(proposedExpenseOrderId(expense({ concierge_service_id: "service-1", task_id: null }), serviceContext)).toBe("");
  });

  it("warns about a transit line of the chosen order unless the receipt is mapped to it (C-2)", () => {
    const withTransit: CompanyConciergeExpenseContext = {
      ...context,
      eligible_orders: [{
        ...context.eligible_orders[0],
        leistungen: [
          ...context.eligible_orders[0].leistungen,
          { id: "line-transit", name: "Durchlaufposten Transfer", description: null, provider_id: null, is_cost_passthrough: true },
        ],
      }],
    };
    expect(unmappedTransitLines(withTransit, "order-eur", "").map((line) => line.id)).toEqual(["line-transit"]);
    expect(unmappedTransitLines(withTransit, "order-eur", "line-match").map((line) => line.id)).toEqual(["line-transit"]);
    expect(unmappedTransitLines(withTransit, "order-eur", "line-transit")).toEqual([]);
    expect(unmappedTransitLines(withTransit, "", "")).toEqual([]);
    expect(unmappedTransitLines(context, "order-eur", "")).toEqual([]);
  });

  it("requires the order service on an order with pass-through lines (owner 2026-11-30)", () => {
    const withTransit: CompanyConciergeExpenseContext = {
      ...context,
      eligible_orders: [{
        ...context.eligible_orders[0],
        leistungen: [
          ...context.eligible_orders[0].leistungen,
          { id: "line-transit", name: "Durchlaufposten Transfer", description: null, provider_id: null, is_cost_passthrough: true },
        ],
      }],
    };
    const form = {
      orderId: "order-eur",
      orderLeistungId: "",
      providerId: "",
      financialAccountId: "account-1",
      paidOn: "2026-08-19",
      paymentMethod: "bank_transfer" as const,
      paymentReference: "REF-1",
    };
    expect(validateExpensePostForm(expense(), withTransit, [account], form, "2026-08-20"))
      .toContain("order_service_required");
    expect(validateExpensePostForm(expense(), withTransit, [account], { ...form, orderLeistungId: "line-match" }, "2026-08-20"))
      .not.toContain("order_service_required");
    expect(validateExpensePostForm(expense(), context, [account], form, "2026-08-20"))
      .not.toContain("order_service_required");
    expect(validateExpensePostForm(expense(), withTransit, [account], { ...form, orderId: "" }, "2026-08-20"))
      .not.toContain("order_service_required");
  });

  it("names the codes of the posted document in the user's language (C-5)", () => {
    expect(externalInvoiceCodeLabel("status", "paid", "ru")).toBe("Оплачен");
    expect(externalInvoiceCodeLabel("status", "cancelled", "de")).toBe("Storniert");
    expect(externalInvoiceCodeLabel("paid_by", "agency", "ru")).toBe("GMED");
    expect(externalInvoiceCodeLabel("paid_by", "unpaid", "ru")).toBe("Ещё не оплачено");
    expect(externalInvoiceCodeLabel("settlement_status", "paid_by_patient", "ru")).toBe("Оплачено пациентом");
    expect(externalInvoiceCodeLabel("settlement_status", "partial", "de")).toBe("Teilweise bezahlt");
    expect(externalInvoiceCodeLabel("status", null, "ru")).toBe("—");
    expect(externalInvoiceCodeLabel("status", "constructor", "ru")).toBe("constructor");
  });

  it("prefers the active default account in the expense currency over the first account", () => {
    const secondary: CompanyFinancialAccount = {
      ...account,
      id: "account-secondary",
      name: "Secondary EUR",
      is_default: false,
    };
    const primary: CompanyFinancialAccount = {
      ...account,
      id: "account-default",
      name: "Default EUR",
      is_default: true,
    };
    const inactiveDefault: CompanyFinancialAccount = {
      ...account,
      id: "account-inactive",
      name: "Inactive EUR",
      is_default: true,
      is_active: false,
    };
    expect(defaultExpenseAccount([secondary, primary], "EUR")?.id).toBe("account-default");
    expect(defaultExpenseAccount([inactiveDefault, secondary], "EUR")?.id).toBe("account-secondary");
    expect(defaultExpenseAccount([secondary, primary], "USD")).toBeUndefined();
  });
});
