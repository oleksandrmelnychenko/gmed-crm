import { describe, expect, it } from "vitest";

import {
  blankFreeFormLine,
  draftFormDirty,
  draftFormFrom,
  draftFreeFormChanged,
  draftFreeFormProblem,
  draftFreeFormTotals,
  draftUpdatePayload,
  type DraftEditorPayload,
} from "./draft-editor";
import {
  DEFAULT_FILTERS,
  buildInvoicesPath,
  invoiceSubjectName,
  invoiceToPayerForm,
  isCounterpartyInvoice,
  payerFormToPayload,
  recipientEntityTypeLabel,
} from "./invoice-model";
import type { InvoiceItem, RecipientDirectoryItem } from "./types";
import {
  applyDirectoryRecordToForm,
  blankCounterpartyInvoiceForm,
  buildCounterpartyInvoicePayload,
  counterpartyInvoiceFormProblem,
} from "../ui/create-counterparty-invoice-dialog";

describe("counterparty outgoing invoices model", () => {
  it("detects counterparty invoices and resolves display subject and badge labels", () => {
    const clinicInvoice = {
      id: "inv-1",
      invoice_scope: "counterparty",
      patient_id: null,
      patient_name: null,
      patient_pid: null,
      recipient_provider_id: "prov-1",
      recipient_provider_name: "Klinikum München GmbH",
      recipient_entity_type: "provider",
      recipient: {
        name: "Klinikum München GmbH",
        is_payer: true,
        has_postal_address: true,
        kind: "provider",
      },
    } as unknown as InvoiceItem;

    expect(isCounterpartyInvoice(clinicInvoice)).toBe(true);
    expect(invoiceSubjectName(clinicInvoice)).toBe("Klinikum München GmbH");
    expect(recipientEntityTypeLabel("provider", "de")).toBe("Klinik / Anbieter");
    expect(recipientEntityTypeLabel("provider_doctor", "ru")).toBe("Врач");

    const patientInvoice = {
      id: "inv-2",
      invoice_scope: "patient",
      patient_id: "pat-1",
      patient_name: "Anna Muster",
      patient_pid: "P-1",
    } as unknown as InvoiceItem;
    expect(isCounterpartyInvoice(patientInvoice)).toBe(false);
    expect(invoiceSubjectName(patientInvoice)).toBe("Anna Muster");
  });

  it("adds scope query parameter to buildInvoicesPath", () => {
    expect(buildInvoicesPath({ ...DEFAULT_FILTERS, scope: "counterparty" }, 1)).toContain(
      "scope=counterparty",
    );
    expect(buildInvoicesPath({ ...DEFAULT_FILTERS, scope: "patient" }, 1)).toContain(
      "scope=patient",
    );
    expect(buildInvoicesPath(DEFAULT_FILTERS, 1)).not.toContain("scope=");
  });

  it("maps B2B VAT ID, tax number, buyer reference, and provider IDs through payer form helpers", () => {
    const invoice = {
      invoice_scope: "counterparty",
      patient_id: null,
      recipient_provider_id: "prov-1",
      payer: {
        provider_id: "prov-1",
        contact_name: "Klinikum München GmbH",
        contact_is_organisation: true,
        vat_id: "DE987654321",
        tax_number: "143/123/12345",
        buyer_reference: "04011000-12345-67",
      },
    } as unknown as InvoiceItem;

    const form = invoiceToPayerForm(invoice);
    expect(form.recipientProviderId).toBe("prov-1");
    expect(form.vatId).toBe("DE987654321");
    expect(form.taxNumber).toBe("143/123/12345");
    expect(form.buyerReference).toBe("04011000-12345-67");

    expect(payerFormToPayload(form, { includeCounterpartyFields: true })).toMatchObject({
      recipient_provider_id: "prov-1",
      recipient_provider_doctor_id: null,
      payer_vat_id: "DE987654321",
      payer_tax_number: "143/123/12345",
      payer_buyer_reference: "04011000-12345-67",
    });

    // Clearing B2B fields sends explicit nulls when includeCounterpartyFields is true.
    expect(
      payerFormToPayload(
        { ...form, vatId: "", taxNumber: "", buyerReference: "" },
        { includeCounterpartyFields: true },
      ),
    ).toMatchObject({
      payer_vat_id: null,
      payer_tax_number: null,
      payer_buyer_reference: null,
    });
  });

  it("supports free_form draft editing for counterparty drafts", () => {
    const payload: DraftEditorPayload = {
      invoice_id: "inv-cp-1",
      invoice_scope: "counterparty",
      invoice_type: "final",
      currency: "EUR",
      recipient_language: "de",
      due_date: "2026-12-31",
      notes: "Q4 Abrechnung",
      lines_mode: "free_form",
      lines_locked_reason: null,
      quote_lines: [],
      free_form_lines: [
        {
          description: "Fallkoordination",
          service_date: "2026-12-01",
          quantity: "2",
          unit: "Stk.",
          unit_price: "500.00",
          vat_rate: "19",
          vat_category: "standard",
        },
      ],
      advance: null,
    };

    const form = draftFormFrom(payload);
    expect(form.freeFormLines).toHaveLength(1);
    expect(draftFormDirty(payload, form)).toBe(false);
    expect(draftFreeFormProblem(payload, form.freeFormLines)).toBeNull();
    expect(draftFreeFormTotals(form.freeFormLines)).toEqual({
      net: 1000,
      vat: 190,
      gross: 1190,
    });

    const edited = {
      ...form,
      recipientLanguage: "en",
      freeFormLines: [
        ...form.freeFormLines,
        {
          ...blankFreeFormLine("line-1"),
          description: "Übersetzung",
          quantity: "1",
          unitPriceNet: "200,00",
          vatRate: "0",
          vatCategory: "exempt",
        },
      ],
    };
    expect(draftFreeFormChanged(payload, edited.freeFormLines)).toBe(true);
    expect(draftFormDirty(payload, edited)).toBe(true);
    expect(draftUpdatePayload(payload, edited)).toMatchObject({
      recipient_language: "en",
      free_form_lines: [
        expect.objectContaining({ description: "Fallkoordination", unit_price_net: "500.00" }),
        expect.objectContaining({ description: "Übersetzung", unit_price_net: "200.00", vat_category: "exempt" }),
      ],
    });
  });

  it("builds a valid counterparty creation payload from directory record and free-form lines", () => {
    const clinic: RecipientDirectoryItem = {
      entity_type: "provider",
      entity_id: "prov-123",
      provider_id: "prov-123",
      display_name: "Charité Partnerklinik",
      is_organisation: true,
      email: "finance@charite.example",
      address_supplement: "Campus Mitte, Verwaltung",
      address_street: "Charitéplatz 1",
      address_zip: "10117",
      address_city: "Berlin",
      address_country: "DE",
      vat_id: "DE111222333",
    };

    let form = blankCounterpartyInvoiceForm();
    expect(counterpartyInvoiceFormProblem(form, "de")).not.toBeNull();

    form = applyDirectoryRecordToForm(form, clinic);
    form = {
      ...form,
      buyerReference: "LEITWEG-991",
      lines: [
        {
          ...blankFreeFormLine("l0"),
          description: "Vermittlungsleistung",
          quantity: "1",
          unitPriceNet: "1500,00",
          vatRate: "19",
          vatCategory: "standard",
        },
      ],
    };
    expect(counterpartyInvoiceFormProblem(form, "de")).toBeNull();

    const body = buildCounterpartyInvoicePayload(form, "req-uuid-1");
    expect(body).toMatchObject({
      request_id: "req-uuid-1",
      provider_id: "prov-123",
      provider_doctor_id: null,
      payer_patient_id: null,
      entity_type: "provider",
      entity_id: "prov-123",
      // The explicit address replaces the record's one, supplement included.
      payer_address_supplement: "Campus Mitte, Verwaltung",
      payer_address_street: "Charitéplatz 1",
      payer_vat_id: "DE111222333",
      payer_buyer_reference: "LEITWEG-991",
      currency: "EUR",
      recipient_language: "de",
      line_items: [
        expect.objectContaining({
          description: "Vermittlungsleistung",
          quantity: "1",
          unit_price_net: "1500.00",
        }),
      ],
    });
  });
});
