import { describe, expect, it } from "vitest";

import {
  calculateInvoiceSelectionTotals,
  invoiceSelectionPackageOverage,
  blankCreateForm,
  createInvoiceLineSelection,
  invoiceLineQuantityAvailable,
  toggleInvoiceLineSelection,
  invoiceLineSelectionPayload,
  isInvoiceSelectionValid,
  interimServiceRest,
  interimServiceSplits,
  isInterimServiceQuantityValid,
  isOverageOnlyInvoice,
  isQuoteAvailableForInvoice,
  isClosingFinalPossible,
  isQuoteLineInDraft,
  quoteHeldByDraft,
  quoteUnavailableReason,
  isQuoteClosedForInvoicing,
  isCoveredByPrepaymentOnly,
  formatCurrency,
  formatDate,
  formatDateTime,
  canEditInvoiceDueDate,
  canPickInvoiceStatus,
  canStornoInvoice,
  defaultReleaseDueDate,
  dunningLetterFileName,
  invoiceDisplayNumber,
  invoiceDisplayStatus,
  invoiceIssuedAt,
  invoiceDocumentState,
  invoiceStatusFormProblem,
  invoiceListFilterQuery,
  invoiceListFiltersFromUrl,
  isInvoiceReleased,
  invoiceRecipientAddressLines,
  invoiceToPayerForm,
  knownPayerRole,
  statusFormChanges,
  statusFormEdited,
  payerFormToPayload,
  payerRelationOptionLabel,
  payerRoleLabel,
  advancePrepaymentDueDate,
  invoicePaidByOtherThanRecipient,
  invoicePayerRelationshipLabel,
  effectiveAdvanceBasis,
  interimLimitBesideOpenAdvance,
  prepaymentExceedsUnbilledQuote,
  netForGross,
  prepaymentAdvanceSplit,
  quoteRequiredPrepayment,
  INVOICE_TYPES,
  NEW_INVOICE_TYPES,
  invoiceBillsEstimate,
  invoiceDisplayQuoteNumber,
} from "./invoice-model";
import type { InvoiceItem, InvoiceLineItem, QuoteOption } from "./types";

it("offers the interim type for a new invoice again", () => {
  // Owner 2026-11-18: «Промежуточный» is back in «Новый счёт».
  expect(NEW_INVOICE_TYPES).toEqual(["advance", "interim", "final"]);
  // Lists and filters still know interim invoices.
  expect(INVOICE_TYPES).toContain("interim");
});

it("calls an invoice covered by prepayment only when the credited advance settled it", () => {
  // 1,000 final invoice, 300 advance credited, 700 still open: not covered.
  expect(isCoveredByPrepaymentOnly({ paid_amount: "0", prepayment_applied_amount: "300", balance_due: "700" })).toBe(false);
  expect(isCoveredByPrepaymentOnly({ paid_amount: "0", prepayment_applied_amount: "1000", balance_due: "0" })).toBe(true);
  expect(isCoveredByPrepaymentOnly({ paid_amount: "0", prepayment_applied_amount: "0", balance_due: "0" })).toBe(false);
  expect(isCoveredByPrepaymentOnly({ paid_amount: "200", prepayment_applied_amount: "800", balance_due: "0" })).toBe(false);
});

it("formats both date-only values and timestamps as a date", () => {
  expect(formatDate("2026-10-01", "de-DE")).toBe(formatDate("2026-10-01T12:00:00", "de-DE"));
  expect(formatDate("2026-09-25T12:00:00+00:00", "de-DE")).not.toContain("T");
  expect(formatDate("2026-09-25T12:00:00+00:00", "de-DE")).toContain("2026");
  expect(formatDate(null, "de-DE", "—")).toBe("—");
});

it("formats dates and timestamps as DD.MM.YYYY on their Berlin day in every language", () => {
  expect(formatDate("2026-09-27", "de-DE")).toBe("27.09.2026");
  expect(formatDate("2026-09-27", "ru-RU")).toBe("27.09.2026");
  // 23:30 in Berlin, already 28 Sep in Kyiv.
  expect(formatDate("2026-09-27T21:30:00Z", "de-DE")).toBe("27.09.2026");
  // 00:30 in Berlin, still 27 Sep in UTC.
  expect(formatDate("2026-09-27T22:30:00Z", "ru-RU")).toBe("28.09.2026");
  expect(formatDateTime("2026-09-27T21:30:00Z", "de-DE")).toBe("27.09.2026 23:30");
  expect(formatDateTime("2026-09-27T21:30:00Z", "ru-RU")).toBe("27.09.2026 23:30");
});

describe("invoice release and numbering", () => {
  const today = new Date("2026-09-27T10:00:00Z");

  it("never offers a way back to draft once an invoice is released", () => {
    expect(canPickInvoiceStatus("draft", "sent")).toBe(true);
    expect(canPickInvoiceStatus("draft", "cancelled")).toBe(true);
    expect(canPickInvoiceStatus("sent", "draft")).toBe(false);
    expect(canPickInvoiceStatus("overdue", "draft")).toBe(false);
    expect(canPickInvoiceStatus("sent", "cancelled")).toBe(true);
  });

  it("labels drafts without a number and tells released invoices apart", () => {
    expect(invoiceDisplayNumber({ invoice_number: null }, "Entwurf")).toBe("Entwurf");
    expect(invoiceDisplayNumber({ invoice_number: "INV-20260927-0042" }, "Entwurf")).toBe(
      "INV-20260927-0042",
    );
    expect(isInvoiceReleased({ status: "cancelled", released_at: null })).toBe(false);
    expect(isInvoiceReleased({ status: "cancelled", released_at: "2026-09-27T10:00:00Z" })).toBe(true);
    expect(isInvoiceReleased({ status: "sent" })).toBe(true);
  });

  it("shows no invoice date for a draft: it gets one only on release", () => {
    const created = "2026-09-28T07:23:00Z";
    expect(invoiceIssuedAt({ status: "draft", released_at: null, issued_at: created })).toBeNull();
    expect(invoiceIssuedAt({ status: "cancelled", released_at: null, issued_at: created })).toBeNull();
    expect(
      invoiceIssuedAt({ status: "sent", released_at: "2026-09-28T07:25:00Z", issued_at: "2026-09-28T07:25:00Z" }),
    ).toBe("2026-09-28T07:25:00Z");
  });

  it("requires a due date on or after the invoice date when releasing", () => {
    const draft = { status: "draft", released_at: null, due_date: null };
    expect(invoiceStatusFormProblem(draft, { status: "sent", dueDate: "2026-09-26" }, today)).toBe(
      "due_date_before_invoice_date",
    );
    expect(invoiceStatusFormProblem(draft, { status: "sent", dueDate: "2026-09-27" }, today)).toBeNull();
    expect(invoiceStatusFormProblem(draft, { status: "sent", dueDate: "" }, today)).toBeNull();
    // Only the release checks the date; a draft may keep an old one until then.
    expect(invoiceStatusFormProblem(draft, { status: "draft", dueDate: "2026-09-01" }, today)).toBeNull();
    expect(defaultReleaseDueDate(today)).toBe("2026-10-11");
  });

  it("takes the invoice date from the Berlin calendar", () => {
    const draft = { status: "draft", released_at: null, due_date: null };
    // 00:30 on 28 Sep in Berlin while UTC still shows 27 Sep.
    const afterBerlinMidnight = new Date("2026-09-27T22:30:00Z");
    expect(
      invoiceStatusFormProblem(draft, { status: "sent", dueDate: "2026-09-27" }, afterBerlinMidnight),
    ).toBe("due_date_before_invoice_date");
    expect(defaultReleaseDueDate(afterBerlinMidnight)).toBe("2026-10-12");
    // 23:30 on 27 Sep in Berlin while Kyiv already shows 28 Sep.
    const beforeBerlinMidnight = new Date("2026-09-27T21:30:00Z");
    expect(
      invoiceStatusFormProblem(draft, { status: "sent", dueDate: "2026-09-27" }, beforeBerlinMidnight),
    ).toBeNull();
    expect(defaultReleaseDueDate(beforeBerlinMidnight)).toBe("2026-10-11");
  });

  it("tells a draft preview from the archived document", () => {
    expect(invoiceDocumentState({ status: "draft", released_at: null })).toBe("draft_preview");
    expect(
      invoiceDocumentState({
        status: "sent",
        released_at: "2026-09-27T10:00:00Z",
        stored_document: {
          file_name: "RECHNUNG-INV-1.pdf",
          sha256: "0".repeat(64),
          generation_trigger: "release",
          generated_at: "2026-09-27T10:00:00Z",
        },
      }),
    ).toBe("archived");
    expect(
      invoiceDocumentState({ status: "paid", released_at: "2026-01-02T10:00:00Z", stored_document: null }),
    ).toBe("archived_on_first_download");
  });

  it("keeps the due date of a released invoice", () => {
    const released = { status: "sent", released_at: "2026-09-20T10:00:00Z", due_date: "2026-10-04" };
    expect(invoiceStatusFormProblem(released, { status: "sent", dueDate: "2026-10-30" }, today)).toBe(
      "due_date_locked",
    );
    expect(invoiceStatusFormProblem(released, { status: "overdue", dueDate: "2026-10-04" }, today)).toBeNull();
    expect(canEditInvoiceDueDate(released)).toBe(false);
    expect(canEditInvoiceDueDate({ ...released, due_date: null })).toBe(true);
    expect(canEditInvoiceDueDate({ status: "draft", released_at: null, due_date: "2026-10-04" })).toBe(true);
  });

  it("asks a Storno reason of 3 or more characters before the confirmation (QA T4-14)", () => {
    const released = { status: "sent", released_at: "2026-09-20T10:00:00Z", due_date: "2026-10-04" };
    const cancel = { status: "cancelled", dueDate: "2026-10-04" } as const;
    expect(invoiceStatusFormProblem(released, { ...cancel, reason: "" }, today)).toBe("reason_required");
    expect(invoiceStatusFormProblem(released, { ...cancel, reason: " ab " }, today)).toBe("reason_required");
    expect(invoiceStatusFormProblem(released, { ...cancel, reason: "Doppelt" }, today)).toBeNull();
    // A draft is deleted or cancelled without a Storno document and reason.
    const draft = { status: "draft", released_at: null, due_date: null };
    expect(invoiceStatusFormProblem(draft, { status: "cancelled", dueDate: "", reason: "" }, today)).toBeNull();
  });
});

describe("list filters in the URL (QA T4-06)", () => {
  it("reads only known values back from the URL", () => {
    expect(
      invoiceListFiltersFromUrl(new URLSearchParams("q=0016&status=overdue&scope=counterparty&type=interim")),
    ).toEqual({ search: "0016", status: "overdue", scope: "counterparty", invoiceType: "interim" });
    expect(
      invoiceListFiltersFromUrl(new URLSearchParams("status=gone&scope=all&type=storno&invoice_type=interim")),
    ).toEqual({ search: "", status: "", scope: "", invoiceType: "" });
  });

  it("writes a value and drops an empty one", () => {
    expect(invoiceListFilterQuery({ search: "  CN-2026 ", status: "", scope: "patient", invoiceType: "final" })).toEqual({
      page: null,
      q: "CN-2026",
      status: null,
      scope: "patient",
      type: "final",
    });
    expect(invoiceListFilterQuery({ status: "draft" })).toEqual({ page: null, status: "draft" });
  });
});

describe("dunning letters", () => {
  it("names the letter by its level unless the stored name is known", () => {
    expect(dunningLetterFileName({ level: "first", letter: null }, "INV-20260927-0042")).toBe(
      "ZAHLUNGSERINNERUNG-INV-20260927-0042.pdf",
    );
    expect(dunningLetterFileName({ level: "second" }, "INV/1")).toBe("1-MAHNUNG-INV-1.pdf");
    expect(dunningLetterFileName({ level: "collections" }, null)).toBe("2-MAHNUNG-RECHNUNG.pdf");
    expect(
      dunningLetterFileName(
        { level: "first", letter: { file_name: "stored.pdf", generated_at: null } },
        "INV-1",
      ),
    ).toBe("stored.pdf");
  });
});

describe("invoice payer and recipient", () => {
  it("sends the payer relation and address with blank fields cleared", () => {
    expect(
      payerFormToPayload({
        payerPatientRelationId: "",
        payerPatientPid: "",
        payerRole: "",
        contactName: "  Ivan Payer ",
        isOrganisation: false,
        organisationTouched: false,
        contactEmail: "",
        contactPhone: " ",
        contactRelationship: "father",
        addressStreet: "Kyivska 5",
        addressZip: "01001",
        addressCity: " Kyiv ",
        addressCountry: "",
        notes: "",
      }),
    ).toEqual({
      payer_patient_relation_id: null,
      payer_patient_pid: null,
      payer_role: null,
      payer_contact_name: "Ivan Payer",
      payer_contact_email: null,
      payer_contact_phone: null,
      payer_contact_relationship: "father",
      payer_address_supplement: null,
      payer_address_street: "Kyivska 5",
      payer_address_zip: "01001",
      payer_address_city: "Kyiv",
      payer_address_country: null,
      payer_notes: null,
      payer_contact_is_organisation: false,
    });
  });

  it("shows and sends the organisation box of a contact payer", () => {
    const invoice = {
      payer: { contact_name: "Polartek Shipping", contact_is_organisation: true },
    } as unknown as InvoiceItem;
    const form = invoiceToPayerForm(invoice);
    expect(form.isOrganisation).toBe(true);
    expect(form.organisationTouched).toBe(true);
    expect(payerFormToPayload(form)).toMatchObject({
      payer_contact_name: "Polartek Shipping",
      payer_contact_is_organisation: true,
    });
    expect(payerFormToPayload({ ...form, isOrganisation: false })).toMatchObject({
      payer_contact_is_organisation: false,
    });
    // No contact: no answer.
    const empty = invoiceToPayerForm({ payer: null } as unknown as InvoiceItem);
    expect(empty.isOrganisation).toBe(false);
    expect(empty.organisationTouched).toBe(false);
    expect(payerFormToPayload({ ...empty, isOrganisation: true })).toMatchObject({
      payer_contact_is_organisation: null,
    });
  });

  it("sends one payer record: a relative wins over a patient number, the role only with a payer", () => {
    const base = {
      payerPatientRelationId: "",
      payerPatientPid: "",
      payerRole: "" as const,
      contactName: "",
      isOrganisation: false,
      organisationTouched: false,
      contactEmail: "",
      contactPhone: "",
      contactRelationship: "",
      addressStreet: "",
      addressZip: "",
      addressCity: "",
      addressCountry: "",
      notes: "",
    };
    expect(
      payerFormToPayload({
        ...base,
        payerPatientRelationId: "rel-1",
        payerPatientPid: "P-20260101-0001",
        payerRole: "cost_bearer",
      }),
    ).toMatchObject({
      payer_patient_relation_id: "rel-1",
      payer_patient_pid: null,
      payer_role: "cost_bearer",
    });
    expect(
      payerFormToPayload({ ...base, payerPatientPid: " P-20260101-0001 ", payerRole: "contracting_party" }),
    ).toMatchObject({
      payer_patient_relation_id: null,
      payer_patient_pid: "P-20260101-0001",
      payer_role: "contracting_party",
    });
    // Without a payer the patient receives the invoice; a stale role is dropped.
    expect(payerFormToPayload({ ...base, payerRole: "cost_bearer" })).toMatchObject({
      payer_role: null,
    });
  });

  it("shows and keeps the role invoice_address (the party at another address)", () => {
    const invoice = {
      payer: {
        role: "invoice_address",
        contact_name: "Beispiel GmbH",
        contact_email: "rechnung@example.com",
        address_street: "Industriestraße 9",
        address_zip: "50667",
        address_city: "Köln",
        address_country: "DE",
      },
    } as unknown as InvoiceItem;
    const form = invoiceToPayerForm(invoice);
    expect(form.payerRole).toBe("invoice_address");
    expect(payerFormToPayload({ ...form, contactPhone: "+49 221 0000" })).toMatchObject({
      payer_role: "invoice_address",
      payer_contact_name: "Beispiel GmbH",
      payer_contact_phone: "+49 221 0000",
    });
    const labels = {
      contracting_party: "Rechnungsempfänger ist Vertragspartner",
      cost_bearer: "Abweichender Rechnungsempfänger (Zahler/in)",
      invoice_address: "Rechnungsanschrift (keine Kostenübernahme)",
    };
    expect(payerRoleLabel("invoice_address", labels, "nicht gesetzt")).toBe(
      "Rechnungsanschrift (keine Kostenübernahme)",
    );
    expect(payerRoleLabel("cost_bearer", labels, "nicht gesetzt")).toBe(labels.cost_bearer);
    expect(payerRoleLabel(null, labels, "nicht gesetzt")).toBe("nicht gesetzt");
    // QA 2026-11-01, V3: a parent who only receives is no payer on the sheet.
    expect(invoicePaidByOtherThanRecipient({ relation_patient_name: "Anke Muster", order_contact_name: "Rolf Muster" })).toBe("Rolf Muster");
    expect(invoicePaidByOtherThanRecipient({ relation_patient_name: "Anke Muster", order_contact_name: " anke muster " })).toBeNull();
    expect(invoicePaidByOtherThanRecipient({ relation_patient_name: "Anke Muster" })).toBeNull();
    expect(invoicePaidByOtherThanRecipient({ order_contact_name: "Rolf Muster" })).toBeNull();
    // QA 2026-11-01, U-4: the stored label of the lead's payer, a relation type, free text.
    const relationLabel = (value?: string | null) => `type:${value}`;
    expect(invoicePayerRelationshipLabel("Ehepartner/in", null, relationLabel, "ru")).toBe("Супруг / супруга");
    expect(invoicePayerRelationshipLabel("Ehepartner/in", null, relationLabel, "de")).toBe("Ehepartner/in");
    expect(invoicePayerRelationshipLabel("father", null, relationLabel, "ru")).toBe("type:father");
    expect(invoicePayerRelationshipLabel("Patenonkel", "parent", relationLabel, "ru")).toBe("Patenonkel");
    expect(invoicePayerRelationshipLabel(" ", "parent", relationLabel, "ru")).toBe("type:parent");
    expect(invoicePayerRelationshipLabel(null, null, relationLabel, "ru")).toBe("");
    // A role this client does not know reads as unset and is not sent back.
    expect(knownPayerRole("guarantor")).toBe("");
    expect(
      invoiceToPayerForm({ payer: { role: "guarantor" } } as unknown as InvoiceItem).payerRole,
    ).toBe("");
  });

  it("labels a relative offered as payer by name, relation and patient number", () => {
    const relationLabel = (value: string) => (value === "parent" ? "Parent" : value);
    expect(
      payerRelationOptionLabel(
        {
          id: "r1",
          related_name: "Dad",
          relation_type: "parent",
          related_patient_name: "Otto Muster",
          related_patient_pid: "PT-7",
          has_address: true,
        },
        relationLabel,
      ),
    ).toBe("Otto Muster (Parent, PT-7)");
    expect(
      payerRelationOptionLabel(
        { id: "r2", related_name: "Aunt", relation_type: "relative", has_address: false },
        relationLabel,
      ),
    ).toBe("Aunt (relative)");
  });

  it("prints the recipient address as street, postcode with city and country", () => {
    expect(
      invoiceRecipientAddressLines({
        name: "Ivan Payer",
        street: "Kyivska 5",
        zip: "01001",
        city: "Kyiv",
        country: "Ukraine",
        is_payer: true,
        has_postal_address: true,
      }),
    ).toEqual(["Kyivska 5", "01001 Kyiv", "Ukraine"]);
    expect(
      invoiceRecipientAddressLines({
        name: "X",
        city: "Kyiv",
        is_payer: false,
        has_postal_address: false,
      }),
    ).toEqual(["Kyiv"]);
  });
});

it("formats the invoice currency without converting or relabelling the amount", () => {
  expect(formatCurrency("1234.56", "de-DE", "USD")).toBe("1.234,56 $");
  expect(formatCurrency("1234.56", "ru-RU", "EUR")).toBe("1.234,56 €");
});

function line(overrides: Partial<InvoiceLineItem> = {}): InvoiceLineItem {
  return {
    description: "Service",
    quantity: "2",
    unit_price: "100",
    vat_rate: "19",
    is_cost_passthrough: false,
    line_net: "200",
    line_vat: "38",
    line_gross: "238",
    ...overrides,
  };
}

describe("ticking a position in «Новый счёт» (QA T1-24, T4-08)", () => {
  const open = line({ quantity: "3", remaining_quantity: "2" });

  it("fills an empty quantity with what is left to bill", () => {
    const form = { selectedLineIndexes: [0], lineQuantities: {}, invoiceType: "interim" as const };
    expect(toggleInvoiceLineSelection(form, open, 2, true)).toEqual({
      selectedLineIndexes: [0, 2],
      lineQuantities: { "2": "2" },
    });
    expect(toggleInvoiceLineSelection({ ...form, lineQuantities: { "2": "0" } }, open, 2, true).lineQuantities).toEqual({ "2": "2" });
    // An advance bills the quoted quantity no invoice bills yet.
    expect(toggleInvoiceLineSelection({ ...form, invoiceType: "advance" }, open, 2, true).lineQuantities).toEqual({ "2": "3" });
  });

  it("keeps a typed quantity and only drops the line when unticked", () => {
    const form = { selectedLineIndexes: [1], lineQuantities: { "1": "1,5" }, invoiceType: "interim" as const };
    expect(toggleInvoiceLineSelection({ ...form, selectedLineIndexes: [] }, open, 1, true).lineQuantities).toEqual({ "1": "1,5" });
    expect(toggleInvoiceLineSelection({ ...form, lineQuantities: { "1": "1.5" } }, open, 1, true).lineQuantities).toEqual({ "1": "1.5" });
    expect(toggleInvoiceLineSelection(form, open, 1, false)).toEqual({ selectedLineIndexes: [], lineQuantities: { "1": "1,5" } });
  });
});

describe("quotes available for invoicing", () => {
  const quote: QuoteOption = { id: "quote", order_id: "order", order_number: "A-1", patient_id: "patient", patient_name: "Test", patient_pid: "P-1", quote_number: "KV-1", total_gross: "238", status: "accepted", line_items: [line()] };

  it("hides fully billed scope, including paid final invoices, for every invoice type", () => {
    for (const type of ["advance", "interim", "final"] as const) {
      expect(isQuoteAvailableForInvoice({ ...quote, line_items: [line({ remaining_quantity: "0" })] }, type)).toBe(false);
      expect(isQuoteAvailableForInvoice({ ...quote, active_invoice_types: ["final"] }, type)).toBe(false);
    }
  });

  it("offers a closing final once interims billed every line (QA2 D S2-2)", () => {
    const billed = { ...quote, active_invoice_types: ["interim"], line_items: [line({ remaining_quantity: "0" })] };
    expect(isClosingFinalPossible(billed, { invoiceType: "final" })).toBe(true);
    expect(isQuoteAvailableForInvoice(billed, "final")).toBe(true);
    expect(isQuoteAvailableForInvoice(billed, "interim")).toBe(false);
    // Not without interims, beside a final, or with a delivered service outside the estimate.
    expect(isClosingFinalPossible({ ...billed, active_invoice_types: [] }, { invoiceType: "final" })).toBe(false);
    expect(isClosingFinalPossible({ ...billed, active_invoice_types: ["interim", "final"] }, { invoiceType: "final" })).toBe(false);
    expect(isClosingFinalPossible({ ...billed, delivered_services_outside_quote: [{ order_leistung_id: "s" } as never] }, { invoiceType: "final" })).toBe(false);
  });

  it("offers an interim for delivered basket services once the estimate is billed (owner 2026-12-03)", () => {
    const extra = { order_leistung_id: "basket-1" } as never;
    const billed = { ...quote, active_invoice_types: ["interim"], line_items: [line({ remaining_quantity: "0" })] };
    expect(isQuoteAvailableForInvoice({ ...billed, delivered_services_outside_quote: [extra] }, "interim")).toBe(true);
    const draft = { id: "draft-1", invoice_type: "interim", line_indexes: [0] };
    const held = { ...billed, draft_invoices: [draft], line_items: [line({ remaining_quantity: "0", invoiced_quantity: "2", final_quantity: "0" })], delivered_services_outside_quote: [extra] };
    expect(isQuoteAvailableForInvoice(held, "interim")).toBe(true);
    expect(quoteUnavailableReason(held, "interim", "ru")).toBeNull();
    // Not for an advance, and not beside an issued final invoice.
    expect(isQuoteAvailableForInvoice({ ...billed, delivered_services_outside_quote: [extra] }, "advance")).toBe(false);
    expect(isQuoteAvailableForInvoice({ ...billed, active_invoice_types: ["final"], delivered_services_outside_quote: [extra] }, "interim")).toBe(false);
  });

  it("bills part of a basket service on an interim and splits off the rest (owner 2026-12-03)", () => {
    const hours = { order_leistung_id: "hours", quantity: "5", unit_price: "71.40", vat_rate: "19", is_cost_passthrough: false } as never;
    const outlay = { order_leistung_id: "outlay", quantity: "1", unit_price: "95.40", vat_rate: "0", is_cost_passthrough: true } as never;
    expect(isInterimServiceQuantityValid(hours, 2)).toBe(true);
    expect(isInterimServiceQuantityValid(hours, 5)).toBe(true);
    expect(isInterimServiceQuantityValid(hours, 5.5)).toBe(false);
    expect(isInterimServiceQuantityValid(hours, -1)).toBe(false);
    // A Kostenübernahme is billed at its amount, never in parts.
    expect(isInterimServiceQuantityValid(outlay, 0.5)).toBe(false);
    expect(isInterimServiceQuantityValid(outlay, 1)).toBe(true);
    expect(interimServiceRest(hours, 2)).toBe(3);
    expect(interimServiceRest(hours, 5)).toBe(0);
    expect(interimServiceRest(hours, 0)).toBe(0);
    const form = { ...blankCreateForm(""), invoiceType: "interim" as const, selectedLineIndexes: [], orderServiceQuantities: { hours: "2", outlay: "1" } };
    expect(isInvoiceSelectionValid([], form, [hours, outlay])).toBe(true);
    expect(interimServiceSplits(form, [hours, outlay])).toEqual([{ orderLeistungId: "hours", quantity: "2", remainder: "open" }]);
    expect(interimServiceSplits({ ...form, orderServiceRemainders: { hours: "not_billable" } }, [hours, outlay]))
      .toEqual([{ orderLeistungId: "hours", quantity: "2", remainder: "not_billable" }]);
    // A final invoice splits nothing.
    expect(interimServiceSplits({ ...form, invoiceType: "final" }, [hours, outlay])).toEqual([]);
  });

  it("names the unreleased draft that reserves the positions (owner 2026-11-28)", () => {
    const draft = { id: "draft-1", invoice_type: "interim", line_indexes: [0] };
    // DEV A-20261124-0008: the only line waits in an interim draft.
    const held = { ...quote, active_invoice_types: ["interim"], draft_invoices: [draft], line_items: [line({ remaining_quantity: "0", invoiced_quantity: "2", final_quantity: "0" })] };
    for (const type of ["advance", "interim", "final"] as const) {
      expect(isQuoteAvailableForInvoice(held, type)).toBe(false);
      expect(quoteHeldByDraft(held, type)).toEqual(draft);
      expect(quoteUnavailableReason(held, type, "ru")).toBe("черновик счёта не выставлен");
    }
    expect(quoteUnavailableReason(held, "interim", "de")).toContain("Rechnungsentwurf");
    // A draft interim is no ground for a closing final at 0,00 €.
    expect(isClosingFinalPossible(held, { invoiceType: "final" })).toBe(false);
    expect(isQuoteLineInDraft(held, 0)).toBe(true);
    expect(isQuoteLineInDraft(held, 1)).toBe(false);
    // The lines an interim never bills do not hide the draft as the reason.
    const withOutlays = { ...held, line_items: [...held.line_items, line({ remaining_quantity: "1", interim_blocked: "estimated_outlays" })] };
    expect(quoteHeldByDraft(withOutlays, "interim")).toEqual(draft);
    expect(isQuoteAvailableForInvoice(withOutlays, "final")).toBe(true);
    expect(quoteHeldByDraft(withOutlays, "final")).toBeNull();
    // An open line keeps the quote billable; fully issued quotes have no draft to name.
    const partly = { ...held, line_items: [...held.line_items, line({ remaining_quantity: "1" })] };
    expect(quoteHeldByDraft(partly, "interim")).toBeNull();
    expect(quoteUnavailableReason({ ...held, draft_invoices: [] }, "interim", "ru")).toBeNull();
    expect(quoteHeldByDraft({ ...held, status: "superseded" }, "interim")).toBeNull();
  });

  it("names why a second positions advance is not offered (QA2 D S2-4)", () => {
    const advanced = { ...quote, active_invoice_types: ["advance"], line_items: [line({ remaining_quantity: "2" })] };
    expect(isQuoteAvailableForInvoice(advanced, "advance")).toBe(false);
    expect(quoteUnavailableReason(advanced, "advance", "ru")).toContain("аванс уже выставлен");
    expect(quoteUnavailableReason(advanced, "interim", "ru")).toBeNull();
  });

  it("offers a line credited in full on an interim invoice beside the active final invoice", () => {
    const credited = { ...quote, active_invoice_types: ["final"], line_items: [line({ remaining_quantity: "0" }), line({ remaining_quantity: "1" })] };
    expect(isQuoteAvailableForInvoice(credited, "interim")).toBe(true);
    expect(isQuoteAvailableForInvoice(credited, "final")).toBe(false);
    expect(isQuoteAvailableForInvoice(credited, "advance")).toBe(false);
  });

  it("offers overage approved after the final invoice as an interim invoice without lines", () => {
    const billed = { ...quote, active_invoice_types: ["final"], open_package_overage_gross: "113.05", line_items: [line({ remaining_quantity: "0" })] };
    expect(isQuoteAvailableForInvoice(billed, "interim")).toBe(true);
    expect(isQuoteAvailableForInvoice(billed, "final")).toBe(false);
    expect(isQuoteAvailableForInvoice(billed, "advance")).toBe(false);
    expect(isOverageOnlyInvoice(billed, { invoiceType: "interim" })).toBe(true);
    expect(isOverageOnlyInvoice(billed, { invoiceType: "final" })).toBe(false);
    // Open lines take the overage with them.
    expect(isOverageOnlyInvoice({ ...billed, line_items: [line({ remaining_quantity: "1" })] }, { invoiceType: "interim" })).toBe(false);
  });

  it("keeps a settlement after a paid advance but prevents a second advance", () => {
    const prepaid = { ...quote, active_invoice_types: ["advance"] };
    expect(isQuoteAvailableForInvoice(prepaid, "final")).toBe(true);
    expect(isQuoteAvailableForInvoice(prepaid, "interim")).toBe(true);
    expect(isQuoteAvailableForInvoice(prepaid, "advance")).toBe(false);
  });

  it("keeps remaining interim quantities and reopened scope after cancellation", () => {
    expect(isQuoteAvailableForInvoice({ ...quote, active_invoice_types: ["interim"], line_items: [line({ remaining_quantity: "0.5" })] }, "final")).toBe(true);
    expect(isQuoteAvailableForInvoice({ ...quote, active_invoice_types: [] }, "final")).toBe(true);
  });

  it("excludes rejected, expired and lead-only quotes", () => {
    for (const status of ["rejected", "expired"]) expect(isQuoteAvailableForInvoice({ ...quote, status }, "final")).toBe(false);
    expect(isQuoteAvailableForInvoice({ ...quote, patient_id: "" }, "final")).toBe(false);
  });

  it("excludes a quote superseded by a newer quote of the order for every invoice type", () => {
    // Even with remaining quantity and only an advance issued, nothing more is
    // invoiced from it; the advance is credited on the newer quote's invoice.
    const superseded = { ...quote, status: "superseded", active_invoice_types: ["advance"] };
    for (const type of ["advance", "interim", "final"] as const) {
      expect(isQuoteAvailableForInvoice(superseded, type)).toBe(false);
    }
    expect(isQuoteClosedForInvoicing("superseded")).toBe(true);
    for (const status of ["draft", "sent", "accepted", undefined]) {
      expect(isQuoteClosedForInvoicing(status)).toBe(false);
    }
  });
});

describe("invoice creation totals", () => {
  it("adds the approved package overage only to the invoice of the last open quantities", () => {
    const quote = { open_package_overage_net: "95", open_package_overage_gross: "113.05" };
    const lines = [line(), line({ unit_price: "50" })];
    const all = createInvoiceLineSelection(lines, "final");
    expect(invoiceSelectionPackageOverage(quote, lines, { invoiceType: "final", ...all })).toEqual({
      net: 95,
      vat: 18.05,
      gross: 113.05,
    });
    expect(
      invoiceSelectionPackageOverage(quote, lines, {
        invoiceType: "interim",
        selectedLineIndexes: [0],
        lineQuantities: all.lineQuantities,
      }).gross,
    ).toBe(0);
    expect(invoiceSelectionPackageOverage(quote, lines, { invoiceType: "advance", ...all }).gross).toBe(0);
    expect(invoiceSelectionPackageOverage(null, lines, { invoiceType: "final", ...all }).gross).toBe(0);
  });

  it("shows net, VAT and gross for the actually selected quantities", () => {
    expect(
      calculateInvoiceSelectionTotals(
        [line(), line({ unit_price: "50", vat_rate: "7" })],
        [0, 1],
        { "0": "0.5", "1": "1" },
      ),
    ).toEqual({
      net: 100,
      vat: 13,
      gross: 113,
      lineGrossByIndex: { 0: 59.5, 1: 53.5 },
    });
  });

  it("rounds VAT midpoints half up like the server invoice (2.5 h x 95 EUR = 282.63)", () => {
    expect(
      calculateInvoiceSelectionTotals(
        [line({ quantity: "2.5", unit_price: "95" })],
        [0],
        { "0": "2.5" },
      ),
    ).toEqual({
      net: 237.5,
      vat: 45.13,
      gross: 282.63,
      lineGrossByIndex: { 0: 282.63 },
    });
  });

  it("prices the part completing a quote line as its exact rest (QA 2026-11-15, A-1)", () => {
    const hours = line({
      quantity: "3",
      unit_price: "33.33",
      vat_rate: "19",
      line_net: "99.99",
      line_vat: "19",
      line_gross: "118.99",
      invoiced_quantity: "2.5",
      invoiced_net: "83.33",
      invoiced_gross: "99.16",
      remaining_quantity: "0.5",
    });
    expect(calculateInvoiceSelectionTotals([hours], [0], { "0": "0.5" })).toEqual({
      net: 16.66,
      vat: 3.17,
      gross: 19.83,
      lineGrossByIndex: { 0: 19.83 },
    });
  });

  it("uses the quoted scope no invoice bills for an advance and the remaining scope for settlements", () => {
    const quoteLine = line({ quantity: "3", remaining_quantity: "1" });
    expect(invoiceLineQuantityAvailable(quoteLine, "advance")).toBe(3);
    expect(invoiceLineQuantityAvailable(quoteLine, "interim")).toBe(1);
    expect(invoiceLineQuantityAvailable(quoteLine, "final")).toBe(1);
    // A line an interim invoice bills is not offered again (QA 2026-11-01, Y2 B1).
    expect(invoiceLineQuantityAvailable(line({ quantity: "3", invoiced_quantity: "2", remaining_quantity: "1" }), "advance")).toBe(1);
    expect(invoiceLineQuantityAvailable(line({ quantity: "1", invoiced_quantity: "1", remaining_quantity: "0" }), "advance")).toBe(0);
  });
});

describe("invoice creation selection", () => {
  const lines = [line({ quantity: "3", remaining_quantity: "1" }), line({ remaining_quantity: "0" })];

  it("initializes final invoices with the delivered quantities and advances with the quoted scope", () => {
    // Without a proposal from the server the remaining quantity is proposed.
    expect(createInvoiceLineSelection(lines, "final")).toEqual({
      selectedLineIndexes: [0, 1], lineQuantities: { "0": "1", "1": "" }, orderServiceQuantities: {},
    });
    expect(createInvoiceLineSelection([line({ quantity: "3", final_quantity: "5" })], "final").lineQuantities).toEqual({ "0": "5" });
    expect(createInvoiceLineSelection(lines, "advance")).toEqual({
      selectedLineIndexes: [0, 1], lineQuantities: { "0": "3", "1": "2" }, orderServiceQuantities: {},
    });
  });

  it.each(["", "0", "-1", "1.01", "NaN", "Infinity"])("rejects an invalid selected quantity: %s", (quantity) => {
    expect(isInvoiceSelectionValid(lines, {
      ...blankCreateForm("quote"), invoiceType: "interim", selectedLineIndexes: [0], lineQuantities: { "0": quantity },
    })).toBe(false);
  });

  it("caps interim quantities and lets a final invoice bill the delivered quantity", () => {
    const form = { ...blankCreateForm("quote"), selectedLineIndexes: [0], lineQuantities: { "0": "0.5" } };
    expect(isInvoiceSelectionValid(lines, { ...form, invoiceType: "interim" })).toBe(true);
    expect(isInvoiceSelectionValid(lines, { ...form, invoiceType: "interim", lineQuantities: { "0": "2" } })).toBe(false);
    // Owner 2026-11-17: below or above the quote, 0 leaves a line out.
    expect(isInvoiceSelectionValid(lines, form)).toBe(true);
    expect(isInvoiceSelectionValid(lines, { ...form, lineQuantities: { "0": "5" } })).toBe(true);
    expect(isInvoiceSelectionValid(lines, { ...form, lineQuantities: { "0": "0", "1": "0" } })).toBe(false);
  });

  it("lets a final invoice leave a line out", () => {
    expect(isInvoiceSelectionValid([line(), line()], {
      ...blankCreateForm("quote"), selectedLineIndexes: [0, 1], lineQuantities: { "0": "2", "1": "0" },
    })).toBe(true);
  });

  it("sends a remark only for the selected positions that have one", () => {
    expect(invoiceLineSelectionPayload({
      selectedLineIndexes: [0, 2],
      lineQuantities: { "0": "2", "1": "1", "2": "1" },
      lineComments: { "0": "  2. und 3. Quartal 2026 ", "1": "not selected", "2": "   " },
    })).toEqual([
      { line_index: 0, quantity: 2, comment: "2. und 3. Quartal 2026" },
      { line_index: 2, quantity: 1 },
    ]);
  });

  it("rejects unavailable, duplicate and nonexistent selections", () => {
    for (const selectedLineIndexes of [[], [1], [0, 0], [5]]) {
      expect(isInvoiceSelectionValid(lines, {
        ...blankCreateForm("quote"), invoiceType: "interim", selectedLineIndexes,
        lineQuantities: { "0": "1", "1": "1", "5": "1" },
      })).toBe(false);
    }
  });
});

describe("prepayment advance invoices", () => {
  const quoteLine = (lineGross: string, vatRate: string, isCostPassthrough = false) => ({
    description: "Service",
    quantity: "1",
    unit_price: lineGross,
    vat_rate: vatRate,
    is_cost_passthrough: isCostPassthrough,
    line_net: lineGross,
    line_vat: "0",
    line_gross: lineGross,
  }) as InvoiceLineItem;
  const quote = (orderPrepaymentAmount: string | null) => ({
    id: "quote",
    order_id: "order",
    order_number: "A-1",
    patient_id: "patient",
    patient_name: "Patient",
    patient_pid: "P-1",
    quote_number: "Q-1",
    total_gross: "669",
    order_prepayment_amount: orderPrepaymentAmount,
    line_items: [quoteLine("550", "0"), quoteLine("119", "19")],
  }) as QuoteOption;

  it("offers the order's required prepayment and falls back to positions without one", () => {
    expect(quoteRequiredPrepayment(quote("500"))).toBe(500);
    expect(quoteRequiredPrepayment(quote(null))).toBeNull();
    const form = { ...blankCreateForm("quote"), invoiceType: "advance" as const };
    expect(effectiveAdvanceBasis(form, quote("500"))).toBe("prepayment");
    expect(effectiveAdvanceBasis({ ...form, advanceBasis: "positions" }, quote("500"))).toBe("positions");
    expect(effectiveAdvanceBasis(form, quote(null))).toBe("positions");
    expect(effectiveAdvanceBasis({ ...form, invoiceType: "final" }, quote("500"))).toBeNull();
  });

  it("starts the advance from the order's prepayment deadline (W1 B2)", () => {
    const form = { ...blankCreateForm("quote"), invoiceType: "advance" as const };
    const due = "2026-11-20T11:00:00Z";
    expect(advancePrepaymentDueDate(form, quote("300"), due, "2026-11-01")).toBe("2026-11-20");
    expect(advancePrepaymentDueDate(form, quote("300"), due, "2026-11-20")).toBe("2026-11-20");
    expect(advancePrepaymentDueDate(form, quote("300"), due, "2026-11-21")).toBe("");
    expect(advancePrepaymentDueDate(form, quote("300"), null, "2026-11-01")).toBe("");
    expect(advancePrepaymentDueDate({ ...form, advanceBasis: "positions" }, quote("300"), due, "2026-11-01")).toBe("");
    expect(advancePrepaymentDueDate({ ...form, invoiceType: "final" }, quote("300"), due, "2026-11-01")).toBe("");
  });

  it("splits the prepayment over the quote's VAT groups like the server", () => {
    const split = prepaymentAdvanceSplit(quote("500").line_items, 500);
    expect(split.lines).toEqual([
      { vatRate: 0, isCostPassthrough: false, net: 411.06, vat: 0, gross: 411.06 },
      { vatRate: 19, isCostPassthrough: false, net: 74.74, vat: 14.2, gross: 88.94 },
    ]);
    expect(split.gross).toBe(500);
    expect(split.exceedsQuote).toBe(false);
    expect(prepaymentAdvanceSplit(quote("500").line_items, 1000).exceedsQuote).toBe(true);
    // Of a part-billed quote only the unbilled gross counts (QA 2026-11-01, Y2 B1).
    const partBilled = [
      line({ quantity: "1", invoiced_quantity: "1", line_gross: "500", vat_rate: "19" }),
      line({ quantity: "2", invoiced_quantity: "1", line_gross: "476", vat_rate: "19" }),
    ];
    expect(prepaymentAdvanceSplit(partBilled, 238).quoteGross).toBe(238);
    expect(prepaymentAdvanceSplit(partBilled, 238).exceedsQuote).toBe(false);
    expect(prepaymentAdvanceSplit(partBilled, 239).exceedsQuote).toBe(true);
  });

  it("bills exactly the required prepayment at every amount and mix of rates (W1 B1)", () => {
    const single = [line({ quantity: "1", line_gross: "1190", vat_rate: "19" })];
    expect(prepaymentAdvanceSplit(single, 87.4).lines).toEqual([
      { vatRate: 19, isCostPassthrough: false, net: 73.45, vat: 13.95, gross: 87.4 },
    ]);
    const mixed = [
      line({ quantity: "1", line_gross: "550", vat_rate: "0" }),
      line({ quantity: "1", line_gross: "226.10", vat_rate: "19" }),
      line({ quantity: "1", line_gross: "107", vat_rate: "7" }),
      line({ quantity: "1", line_gross: "40", vat_rate: "0", is_cost_passthrough: true }),
    ];
    for (let cents = 1; cents <= 92310; cents += 7) {
      const amount = cents / 100;
      for (const lines of [single, mixed]) {
        const split = prepaymentAdvanceSplit(lines, amount);
        if (split.exceedsQuote) continue;
        expect(split.gross).toBe(amount);
        expect(Math.round((split.net + split.vat) * 100)).toBe(cents);
      }
    }
  });

  it("starts from the positions when the prepayment exceeds what the quote has left (Z1 N5)", () => {
    const form = { ...blankCreateForm("quote"), invoiceType: "advance" as const };
    const partBilled = {
      ...quote("600"),
      line_items: [
        line({ quantity: "1", invoiced_quantity: "1", line_gross: "500", vat_rate: "0" }),
        line({ quantity: "2", invoiced_quantity: "0", line_gross: "238", vat_rate: "19" }),
      ],
    } as QuoteOption;
    expect(prepaymentExceedsUnbilledQuote(partBilled)).toBe(true);
    expect(effectiveAdvanceBasis(form, partBilled)).toBe("positions");
    expect(prepaymentExceedsUnbilledQuote({ ...partBilled, order_prepayment_amount: "200" })).toBe(false);
  });

  it("limits an interim invoice beside an unpaid advance (Z1 N1)", () => {
    const lines = [
      line({ quantity: "1", invoiced_quantity: "0", line_gross: "500", vat_rate: "0" }),
      line({ quantity: "2", invoiced_quantity: "1", line_gross: "476", vat_rate: "19" }),
    ];
    const interim = { invoiceType: "interim" as const };
    expect(interimLimitBesideOpenAdvance({ open_advance_rest: "138" }, lines, interim))
      .toEqual({ openAdvance: 138, maxGross: 600 });
    expect(interimLimitBesideOpenAdvance({ open_advance_rest: "900" }, lines, interim))
      .toEqual({ openAdvance: 900, maxGross: 0 });
    expect(interimLimitBesideOpenAdvance({ open_advance_rest: "0" }, lines, interim)).toBeNull();
    expect(interimLimitBesideOpenAdvance({ open_advance_rest: "138" }, lines, { invoiceType: "final" })).toBeNull();
  });

  it("hits the agreed gross with a cent-exact net", () => {
    expect(netForGross(150, 19)).toBe(126.05);
    expect(netForGross(550, 0)).toBe(550);
  });
});

describe("canStornoInvoice", () => {
  const released = "2026-11-16T10:00:00Z";
  const base = { released_at: released, paid_amount: "0", credited_amount: "0", prepayment_applied_amount: "0" };

  it("offers the Storno of a final whose advances settled it, also when paid", () => {
    for (const status of ["sent", "partially_paid", "paid", "overdue"]) {
      expect(
        canStornoInvoice({ ...base, status, invoice_type: "final", prepayment_applied_amount: "1700.00" }),
      ).toBe(true);
    }
  });

  it("refuses it with cash or credit notes, and for other invoices with applied prepayment", () => {
    const final = { ...base, status: "partially_paid", invoice_type: "final", prepayment_applied_amount: "1700.00" };
    expect(canStornoInvoice({ ...final, paid_amount: "10.00" })).toBe(false);
    expect(canStornoInvoice({ ...final, credited_amount: "10.00" })).toBe(false);
    expect(canStornoInvoice({ ...final, invoice_type: "interim" })).toBe(false);
    expect(canStornoInvoice({ ...base, status: "paid", invoice_type: "final" })).toBe(false);
    expect(canStornoInvoice({ ...base, status: "sent", invoice_type: "standard" })).toBe(true);
    expect(canStornoInvoice({ ...base, status: "draft", released_at: null, invoice_type: "final" })).toBe(false);
  });

  // verify2-A S2-3: the advance rest the release set off goes back with the Storno.
  it("offers it when the only money on the final is the advance rest its release set off", () => {
    const final = { ...base, status: "partially_paid", invoice_type: "final", prepayment_applied_amount: "912.23" };
    expect(canStornoInvoice({ ...final, paid_amount: "87.77", release_advance_rest_gross: "87.77" })).toBe(true);
    expect(canStornoInvoice({ ...final, prepayment_applied_amount: "0", paid_amount: "87.77", release_advance_rest_gross: "87.77" })).toBe(true);
    expect(canStornoInvoice({ ...final, paid_amount: "100.00", release_advance_rest_gross: "87.77" })).toBe(false);
  });
});

describe("display status of an invoice covered by an advance", () => {
  // QA 2026-11-19, S2-3: an interim read «Оплачен» with 0,00 paid.
  it("reads paid only once the advance is set off on it", () => {
    const interim = { status: "sent", display_status: null, amount_to_pay: "0", prepayment_applied_amount: "0", advance_credit_available: "548" };
    expect(invoiceDisplayStatus(interim)).toBe("advance_covered");
    expect(invoiceDisplayStatus({ ...interim, prepayment_applied_amount: "548", advance_credit_available: "0" })).toBe("paid");
    expect(invoiceDisplayStatus({ ...interim, amount_to_pay: "10" })).toBe("sent");
  });

  // QA 2026-12-08, T4-01: 600 of the advance set off on a 1.000 interim, the
  // other 400 still open and only covered by the advance not set off yet.
  it("does not read paid while part of it waits for advance money", () => {
    const interim = {
      status: "partially_paid",
      display_status: "partially_paid",
      paid_amount: "0",
      prepayment_applied_amount: "600",
      advance_credit_available: "400",
      amount_to_pay: "0",
    };
    expect(invoiceDisplayStatus(interim)).toBe("advance_covered");
    expect(invoiceDisplayStatus({ ...interim, advance_credit_available: "0" })).toBe("paid");
  });
});

describe("status form changes", () => {
  // QA 2026-11-19, S2-2: a reason alone changed nothing and answered 200.
  it("sends only a status, due date or (before the release) remark change", () => {
    const sent = { status: "sent", due_date: "2026-12-01", notes: "Bemerkung", released_at: "2026-11-19T10:00:00Z" } as unknown as InvoiceItem;
    const form = { status: "sent", dueDate: "2026-12-01", notes: "Bemerkung", reason: "" } as const;
    expect(statusFormChanges({ ...form, reason: "Fehler" }, sent)).toBe(false);
    expect(statusFormChanges({ ...form, status: "cancelled", reason: "Fehler" }, sent)).toBe(true);
    expect(statusFormChanges({ ...form, notes: "neu" }, sent)).toBe(false);
    const draft = { ...sent, status: "draft", released_at: null } as unknown as InvoiceItem;
    expect(statusFormChanges({ ...form, status: "draft", notes: "neu" }, draft)).toBe(true);
  });

  // QA T4-13, T5-30: «Выставить» presets the status; a refused release left nothing typed.
  it("counts only input since the dialog opened as unsaved", () => {
    const opened = { status: "sent", dueDate: "2026-12-01", notes: "", reason: "" } as const;
    expect(statusFormEdited({ ...opened }, opened)).toBe(false);
    expect(statusFormEdited({ ...opened, reason: "Fehler" }, opened)).toBe(true);
    expect(statusFormEdited({ ...opened, dueDate: "2026-12-15" }, opened)).toBe(true);
    expect(statusFormEdited({ ...opened, status: "draft" }, opened)).toBe(true);
    expect(statusFormEdited(opened, null)).toBe(false);
  });
});

describe("invoiceBillsEstimate (QA T3-18)", () => {
  it("names the estimate only for an advance or a line of the estimate", () => {
    const basket = [
      { description: "Labor", source: "final_order_service", source_order_leistung_id: "x" },
    ] as unknown as InvoiceItem["line_items"];
    expect(invoiceBillsEstimate({ invoice_type: "interim", line_items: basket })).toBe(false);
    expect(invoiceBillsEstimate({ invoice_type: "advance", line_items: basket })).toBe(true);
    expect(
      invoiceBillsEstimate({
        invoice_type: "interim",
        line_items: [{ description: "MRT" }] as unknown as InvoiceItem["line_items"],
      }),
    ).toBe(true);
    expect(
      invoiceBillsEstimate({
        invoice_type: "final",
        line_items: [{ description: "MRT", quote_line_index: 0 }] as unknown as InvoiceItem["line_items"],
      }),
    ).toBe(true);
    // Explicit null estimate keys do not count as billing the estimate.
    expect(
      invoiceBillsEstimate({
        invoice_type: "interim",
        line_items: [
          {
            description: "Labor",
            source: "final_order_service",
            quote_id: null,
            quote_line_index: null,
            credited_quote_line_index: null,
          },
        ] as unknown as InvoiceItem["line_items"],
      }),
    ).toBe(false);
    expect(
      invoiceDisplayQuoteNumber({
        invoice_type: "interim",
        quote_number: "KV-2026-0001",
        line_items: basket,
      }),
    ).toBeNull();
    expect(
      invoiceDisplayQuoteNumber({
        invoice_type: "interim",
        quote_number: "KV-2026-0001",
        line_items: [{ description: "MRT", quote_line_index: 0 }] as unknown as InvoiceItem["line_items"],
      }),
    ).toBe("KV-2026-0001");
  });
});
