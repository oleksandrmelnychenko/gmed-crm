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
import type { InvoiceItem, RecipientDirectoryItem, TaxProfileOption } from "./types";
import {
  applyDirectoryRecordToForm,
  blankCounterpartyInvoiceForm,
  buildCounterpartyInvoicePayload,
  clearCounterpartyRecipient,
  counterpartyFormDirty,
  counterpartyInvoiceFormProblem,
  counterpartyLineHasExtras,
  counterpartyRecipientAddressIncomplete,
  counterpartyRecipientSummary,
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
    const zero = { ...form, lines: [{ ...form.lines[0], unitPriceNet: "0" }] };
    expect(counterpartyInvoiceFormProblem(zero, "ru")).toBe("Сумма счёта должна быть больше нуля.");
    expect(counterpartyInvoiceFormProblem({ ...form, lines: [...form.lines, { ...zero.lines[0], key: "l1" }] }, "de")).toBeNull();

    const body = buildCounterpartyInvoicePayload(form, "req-uuid-1");
    expect(body).toMatchObject({
      request_id: "req-uuid-1",
      provider_id: "prov-123",
      provider_doctor_id: null,
      payer_patient_id: null,
      entity_type: "provider",
      entity_id: "prov-123",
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

  const clinicRecord: RecipientDirectoryItem = {
    entity_type: "provider",
    entity_id: "prov-9",
    provider_id: "prov-9",
    display_name: "Synth Klinik Nord GmbH",
    is_organisation: true,
    email: "billing@synth-nord.example",
    phone: "+49 40 000000",
    address_supplement: "Haus 2",
    address_street: "Hafenweg 4",
    address_zip: "20095",
    address_city: "Hamburg",
    address_country: "DE",
    vat_id: "DE999888777",
    tax_number: "22/333/44444",
  };

  it("sends the internal order of the invoice, or none", () => {
    const form = applyDirectoryRecordToForm(blankCounterpartyInvoiceForm(), clinicRecord);
    expect(buildCounterpartyInvoicePayload(form, "req-1")).toMatchObject({ related_order_id: null });
    const linked = {
      ...form,
      relatedOrder: {
        id: "order-7",
        order_number: "ORD-7",
        patient_id: "patient-7",
        patient_name: "Synth Patient",
        patient_pid: "P-7",
      },
    };
    expect(buildCounterpartyInvoicePayload(linked, "req-1")).toMatchObject({ related_order_id: "order-7" });
  });

  it("leaves nothing of a dropped record for the next recipient", () => {
    const picked = {
      ...applyDirectoryRecordToForm(blankCounterpartyInvoiceForm(), clinicRecord),
      buyerReference: "PO-2026-001",
      notes: "Kooperation",
    };
    const cleared = clearCounterpartyRecipient(picked, "Neuer Partner GmbH");
    expect(cleared).toMatchObject({
      selectedRecord: null,
      contactName: "Neuer Partner GmbH",
      isOrganisation: true,
      email: "",
      phone: "",
      addressSupplement: "",
      street: "",
      zip: "",
      city: "",
      country: "DE",
      vatId: "",
      taxNumber: "",
      buyerReference: "PO-2026-001",
      notes: "Kooperation",
    });
    expect(buildCounterpartyInvoicePayload(cleared, "req-2")).toMatchObject({
      provider_id: null,
      entity_type: "custom",
      entity_id: null,
      payer_contact_name: "Neuer Partner GmbH",
      payer_address_street: null,
      payer_vat_id: null,
      payer_contact_email: null,
    });
    expect(clearCounterpartyRecipient(picked).contactName).toBe("");
  });

  it("summarises the recipient from the form, so an edited address is the one shown", () => {
    const form = { ...applyDirectoryRecordToForm(blankCounterpartyInvoiceForm(), clinicRecord), street: "Neuer Wall 1" };
    expect(counterpartyRecipientSummary(form)).toEqual({
      address: "Haus 2 · Neuer Wall 1 · 20095 Hamburg · Deutschland",
      contact: "USt-IdNr. DE999888777 · St.-Nr. 22/333/44444 · billing@synth-nord.example · +49 40 000000",
    });
    expect(counterpartyRecipientSummary(blankCounterpartyInvoiceForm())).toEqual({ address: "Deutschland", contact: "" });
    expect(counterpartyRecipientSummary(form, "ru").address).toBe("Haus 2 · Neuer Wall 1 · 20095 Hamburg · Германия");
  });

  it("takes the country of a record as its ISO code", () => {
    expect(applyDirectoryRecordToForm(blankCounterpartyInvoiceForm(), { ...clinicRecord, address_country: "Germany" }).country).toBe("DE");
    expect(applyDirectoryRecordToForm(blankCounterpartyInvoiceForm(), { ...clinicRecord, address_country: "Schweiz" }).country).toBe("CH");
    expect(applyDirectoryRecordToForm(blankCounterpartyInvoiceForm(), { ...clinicRecord, address_country: null }).country).toBe("");
  });

  it("opens the fields of a recipient whose postal address is not complete", () => {
    const complete = applyDirectoryRecordToForm(blankCounterpartyInvoiceForm(), clinicRecord);
    expect(counterpartyRecipientAddressIncomplete(complete)).toBe(false);
    const noStreet = applyDirectoryRecordToForm(blankCounterpartyInvoiceForm(), {
      ...clinicRecord,
      address_street: null,
    });
    expect(counterpartyRecipientAddressIncomplete(noStreet)).toBe(true);
    const noCountry = applyDirectoryRecordToForm(blankCounterpartyInvoiceForm(), {
      ...clinicRecord,
      address_country: null,
    });
    expect(counterpartyRecipientAddressIncomplete(noCountry)).toBe(true);
  });

  it("asks before closing once something was chosen or typed", () => {
    const blank = blankCounterpartyInvoiceForm();
    expect(counterpartyFormDirty(blank)).toBe(false);
    expect(counterpartyFormDirty({ ...blank, lines: [{ ...blank.lines[0], taxProfileId: "tp-19" }] })).toBe(false);
    expect(counterpartyFormDirty(applyDirectoryRecordToForm(blank, clinicRecord))).toBe(true);
    expect(counterpartyFormDirty({ ...blank, contactName: "Partner GmbH" })).toBe(true);
    expect(counterpartyFormDirty({ ...blank, internalNote: "Rückfrage" })).toBe(true);
    expect(counterpartyFormDirty({ ...blank, currency: "CHF" })).toBe(true);
    expect(counterpartyFormDirty({ ...blank, lines: [{ ...blank.lines[0], unitPriceNet: "10" }] })).toBe(true);
    expect(counterpartyFormDirty({ ...blank, lines: [{ ...blank.lines[0], comment: "Nachtrag" }] })).toBe(true);
    expect(counterpartyFormDirty({ ...blank, lines: [...blank.lines, blankFreeFormLine("l1")] })).toBe(true);
  });

  it("keeps the extra row of a position open while it holds data", () => {
    const line = blankFreeFormLine("l0");
    expect(counterpartyLineHasExtras(line)).toBe(false);
    expect(counterpartyLineHasExtras({ ...line, discountPercent: "10" })).toBe(true);
    expect(counterpartyLineHasExtras({ ...line, comment: " " })).toBe(false);
  });

  it("closes a prepayment that came before there was an order", () => {
    const form = blankCounterpartyInvoiceForm(true);
    expect(form).toMatchObject({ isOrganisation: false, receivedPayment: { enabled: true } });
    expect(counterpartyFormDirty({ ...form, isOrganisation: true })).toBe(false);
    form.contactName = "Max Muster";
    form.lines = [{ ...blankFreeFormLine("line-0"), description: "Koordination", unitPriceNet: "9500", vatRate: "0" }];
    const problem = (receivedOn: string, amount: string) =>
      counterpartyInvoiceFormProblem({ ...form, receivedPayment: { ...form.receivedPayment, receivedOn, amount } }, "ru", "2026-12-26");
    expect(problem("2026-10-26", "")).toMatch(/сумму предоплаты/);
    expect(problem("", "10000")).toMatch(/дату/);
    expect(problem("2026-12-27", "10000")).toMatch(/будущем/);
    expect(problem("2026-10-26", "10000")).toBeNull();
    form.receivedPayment = { ...form.receivedPayment, receivedOn: "2026-10-26", amount: "10.000,00" };
    expect(buildCounterpartyInvoicePayload(form, "r").payment_received).toEqual({ received_on: "2026-10-26", amount_gross: "10000.00", payment_method: "bank_transfer" });
    expect(buildCounterpartyInvoicePayload(blankCounterpartyInvoiceForm(), "r").payment_received).toBeNull();
  });

  it("passes on what clinics were paid, beside own services or alone", () => {
    const form = blankCounterpartyInvoiceForm(true);
    form.contactName = "Max Muster";
    form.receivedPayment = { ...form.receivedPayment, receivedOn: "2026-10-26", amount: "10000" };
    form.providerCosts = [{ key: "cost-1", provider: "Klinikum Nord", invoiceNumber: "R-17", date: "2026-11-02", amount: "7120,50" }];
    const profiles = [{ id: "costs", vat_rate: "0", vat_category: "pass_through", is_active: true }] as TaxProfileOption[];
    expect(counterpartyInvoiceFormProblem(form, "ru", "2026-12-26")).toBeNull();
    expect(buildCounterpartyInvoicePayload(form, "r", profiles).line_items).toEqual([
      expect.objectContaining({ description: "Klinikum Nord, Rechnung R-17", service_date: "2026-11-02", unit_price_net: "7120.50", tax_profile_id: "costs" }),
    ]);
    expect(buildCounterpartyInvoicePayload(form, "r").line_items).toEqual([expect.objectContaining({ vat_rate: "0", vat_category: "pass_through" })]);
    form.lines = [{ ...blankFreeFormLine("line-0"), description: "Koordination", unitPriceNet: "2000" }];
    expect(buildCounterpartyInvoicePayload(form, "r").line_items).toHaveLength(2);
    form.providerCosts = [{ ...form.providerCosts[0], amount: "" }];
    expect(counterpartyInvoiceFormProblem(form, "ru", "2026-12-26")).toMatch(/провайдера и сумму/);
  });
});
