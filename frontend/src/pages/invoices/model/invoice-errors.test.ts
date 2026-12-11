import { describe, expect, it } from "vitest";

import {
  invoiceConfirmationField,
  invoiceReleaseWarningText,
  localizeInvoiceError,
  translatedInvoiceRefusal,
} from "./invoice-errors";

// QA 2026-12-08, T5-05: the 422 reason of a refused incoming invoice was hidden.
describe("a refused save names its reason in RU/DE", () => {
  it("translates a known reason and keeps the generic text for an unknown one", () => {
    const future = new Error("Invoice date cannot be in the future");
    expect(translatedInvoiceRefusal(future, "ru", "Ошибка")).toBe("Дата инвойса не может быть в будущем.");
    expect(translatedInvoiceRefusal(future, "de", "Fehler")).toBe("Das Rechnungsdatum darf nicht in der Zukunft liegen.");
    expect(translatedInvoiceRefusal(new Error("Some new server rule"), "ru", "Ошибка")).toBe("Ошибка");
    expect(translatedInvoiceRefusal(undefined, "de", "Fehler")).toBe("Fehler");
  });
});

describe("money-relevant confirmations and refusals name their facts", () => {
  it("names the advances of another recipient a final invoice settles (QA D2-03)", () => {
    const advances = [
      {
        invoice_number: "INV-20261012-0005",
        recipient_name: "Ben Muster",
        total_gross: "214.2",
        paid_gross: "214.2",
        open_gross: "214.2",
      },
    ];
    const refused = {
      code: "advance_recipient_mismatch",
      body: {
        error: "advance_recipient_mismatch",
        confirm_field: "confirm_advance_recipient_mismatch",
        details: { advance_invoice_numbers: ["INV-20261012-0005"], advances },
      },
    };
    const ru = localizeInvoiceError(refused, "ru", "x");
    expect(ru).toContain("INV-20261012-0005");
    expect(ru).toContain("Ben Muster");
    expect(ru).toMatch(/оплачено 214,20\s€/);
    expect(localizeInvoiceError(refused, "de", "x")).toContain("Empfänger: Ben Muster");
    expect(
      invoiceReleaseWarningText({ code: "advance_recipient_mismatch", advances }, "ru"),
    ).toContain("Затронутые авансы: INV-20261012-0005");

    const usdAdvances = [
      { ...advances[0], currency: "USD" },
    ];
    expect(
      localizeInvoiceError(
        {
          code: "advance_recipient_mismatch",
          body: { error: "advance_recipient_mismatch", details: { advances: usdAdvances } },
        },
        "de",
        "x",
      ),
    ).toMatch(/bezahlt 214,20\s\$/);
    expect(
      invoiceReleaseWarningText({ code: "advance_recipient_mismatch", advances }, "ru", "CHF"),
    ).toMatch(/оплачено 214,20\sCHF/);
  });

  it("says until when the previous dunning letter runs (QA D2-06)", () => {
    const refused = {
      code: "dunning_previous_deadline_running",
      body: {
        error: "dunning_previous_deadline_running",
        previous_level: "first",
        payment_due_date: "2026-10-26",
        override_allowed: false,
      },
    };
    const ru = localizeInvoiceError(refused, "ru", "x");
    expect(ru).toContain("26.10.2026");
    expect(ru).not.toContain("CEO");
    expect(
      localizeInvoiceError({ ...refused, body: { ...refused.body, override_allowed: true } }, "de", "x"),
    ).toContain("Als CEO");
  });

  it("refuses correction documents without GMED's tax registration in the UI language (QA D2-09)", () => {
    const refused = { code: "issuer_tax_registration_missing", body: { error: "issuer_tax_registration_missing" } };
    expect(localizeInvoiceError(refused, "ru", "x")).toContain("документ корректировки");
    expect(localizeInvoiceError(refused, "de", "x")).toContain("Rechnungskorrektur");
  });
});

describe("localizeInvoiceError", () => {
  it("points to the system settings when GMED's tax number is missing", () => {
    const error = Object.assign(
      new Error("GMED's tax number or VAT ID is missing; set it in the system settings before releasing invoices"),
      { code: "issuer_tax_registration_missing", body: { error: "issuer_tax_registration_missing" } },
    );
    // Billing has no settings menu: the hint says who fills them (QA 2026-11-10, D-09).
    const ru = localizeInvoiceError(error, "ru", "Ошибка");
    expect(ru).toContain("Заполнить их может только CEO");
    expect(ru).toContain("Профиль агентства для документов");
    expect(ru).not.toContain("Администрирование →");
    const de = localizeInvoiceError(error, "de", "Fehler");
    expect(de).toContain("nur der CEO");
    expect(de).toContain("Systemeinstellungen");
    expect(
      invoiceReleaseWarningText({ code: "issuer_tax_registration_missing" }, "ru"),
    ).toContain("Steuernummer");
  });

  it("says why the credit note of a service storno is not reversed alone", () => {
    const error = Object.assign(
      new Error("This credit note belongs to the cancellation of an order service and cannot be reversed on its own"),
      // As `lib/api` builds it: `code` from the body's generic `error`.
      { code: "Conflict", body: { error: "Conflict", code: "credit_note_of_cancelled_order_service" } },
    );
    expect(localizeInvoiceError(error, "ru", "Ошибка")).toContain("услуга остаётся отменённой");
    expect(localizeInvoiceError(error, "de", "Fehler")).toContain("Leistung bleibt storniert");
  });

  it("names the cash left when a refund would take the Kasse below zero", () => {
    const error = Object.assign(new Error("A cash account cannot go below zero"), {
      code: "cash_account_insufficient_balance",
      body: { error: "cash_account_insufficient_balance", available_balance: "30" },
    });
    const ru = localizeInvoiceError(error, "ru", "Ошибка");
    expect(ru).toContain("Касса");
    expect(ru).toContain("30,00");
    expect(ru).toContain("€");
    expect(localizeInvoiceError(error, "de", "Fehler")).toContain("Kasse");

    const chfBodyError = Object.assign(new Error("A cash account cannot go below zero"), {
      code: "cash_account_insufficient_balance",
      body: { error: "cash_account_insufficient_balance", available_balance: "30", currency: "CHF" },
    });
    expect(localizeInvoiceError(chfBodyError, "ru", "Ошибка")).toContain("CHF");
    expect(localizeInvoiceError(chfBodyError, "ru", "Ошибка")).not.toContain("€");
    expect(localizeInvoiceError(error, "de", "Fehler", "CHF")).toContain("CHF");
    expect(localizeInvoiceError(error, "de", "Fehler", "CHF")).not.toContain("€");
  });

  it("localizes credit_note_external_invoice_rebilled in RU and DE", () => {
    const error = {
      code: "credit_note_external_invoice_rebilled",
      body: { error: "credit_note_external_invoice_rebilled" },
    };
    expect(localizeInvoiceError(error, "ru", "x")).toContain("повторно перевыставлен");
    expect(localizeInvoiceError(error, "de", "x")).toContain("erneut weiterberechnet");
  });

  it("says a credit note was already reversed in the UI language", () => {
    const error = new Error("Credit note was already reversed");
    expect(localizeInvoiceError(error, "ru", "Ошибка")).toBe("Эта кредит-нота уже сторнирована.");
    expect(localizeInvoiceError(error, "de", "Fehler")).toBe(
      "Diese Gutschrift wurde bereits storniert.",
    );
  });

  it("asks for the Storno reason the server requires (QA T4-14)", () => {
    const error = { code: "storno_reason_required", body: { error: "storno_reason_required" } };
    expect(localizeInvoiceError(error, "ru", "Ошибка")).toContain("Укажите причину сторно");
    expect(localizeInvoiceError(error, "de", "Fehler")).toContain("Stornogrund");
  });

  it("explains why the payer of a released invoice is locked", () => {
    const error = new Error(
      "The payer of a released invoice cannot change; cancel the invoice and issue a new one",
    );
    expect(localizeInvoiceError(error, "ru", "Ошибка")).toContain("Отмените счёт");
  });

  it("explains why the positions of a released invoice are locked and how long a remark may be", () => {
    const locked = new Error(
      "The positions of a released invoice cannot change; cancel the invoice and issue a new one",
    );
    expect(localizeInvoiceError(locked, "ru", "Ошибка")).toContain("Позиции выпущенного счёта");
    expect(localizeInvoiceError(locked, "de", "Fehler")).toContain("Positionen einer ausgestellten Rechnung");
    const tooLong = new Error("Invoice line comment is too long");
    expect(localizeInvoiceError(tooLong, "ru", "Ошибка")).toContain("300");
  });

  it("maps release checks by code and names the missing address parts", () => {
    const incomplete = {
      code: "recipient_address_incomplete",
      body: { error: "recipient_address_incomplete", missing: ["zip", "country"] },
      message: "The invoice recipient needs a full name and postal address with country before release",
    };
    expect(localizeInvoiceError(incomplete, "de", "x")).toBe(
      "Für die Ausstellung fehlen Name oder vollständige Anschrift des Rechnungsempfängers (Straße, PLZ, Ort, Land). Die Anschrift des Patienten ergänzen der CEO oder der Patient Manager in der Patientenkarte; einen Zahler mit eigener Anschrift hinterlegt Billing im Rechnungsempfänger. Es fehlt: PLZ, Land.",
    );
    // Billing cannot edit the patient: the message names who can (S2-1).
    expect(localizeInvoiceError(incomplete, "ru", "x")).toContain("CEO или менеджер пациента");
    expect(localizeInvoiceError(incomplete, "ru", "x")).toContain("Не хватает: индекс, страна.");
    expect(invoiceConfirmationField(incomplete)).toBeNull();

    // A counterparty invoice has no patient card (QA 2026-12-08, T5-07).
    const counterpartyRu = localizeInvoiceError(incomplete, "ru", "x", null, { counterparty: true });
    expect(counterpartyRu).not.toMatch(/пациент/i);
    expect(counterpartyRu).toContain("«Получатель счёта»");
    expect(counterpartyRu).toContain("Не хватает: индекс, страна.");
    const counterpartyDe = localizeInvoiceError(incomplete, "de", "x", null, { counterparty: true });
    expect(counterpartyDe).not.toMatch(/patient/i);
    expect(counterpartyDe).toContain("Es fehlt: PLZ, Land.");

    // QA 2026-12-08, T5-27: a 0,00 counterparty invoice is not released.
    const zeroTotal = {
      code: "counterparty_invoice_zero_total",
      body: { error: "counterparty_invoice_zero_total" },
      message: "A counterparty invoice without an amount cannot be released",
    };
    expect(localizeInvoiceError(zeroTotal, "ru", "x", null, { counterparty: true })).toBe(
      "Счёт на 0,00 выпустить нельзя. Добавьте позицию с суммой или удалите черновик.",
    );
    expect(localizeInvoiceError(zeroTotal, "de", "x", null, { counterparty: true })).toContain("0,00");

    const minor = {
      code: "minor_patient_recipient",
      body: { error: "minor_patient_recipient", confirm_field: "confirm_minor_recipient" },
    };
    expect(localizeInvoiceError(minor, "ru", "x")).toContain("несовершеннолетнему");
    expect(invoiceConfirmationField(minor)).toBe("confirm_minor_recipient");
    expect(
      invoiceConfirmationField({ body: { confirm_field: "drop table" } }),
    ).toBeNull();
    expect(
      localizeInvoiceError(
        { code: "recipient_not_contracting_party", body: { confirm_field: "confirm_recipient_not_party" } },
        "de",
        "x",
      ),
    ).toContain("Zahler als abweichenden Rechnungsempfänger");
    expect(
      invoiceReleaseWarningText({ code: "advance_recipient_mismatch" }, "ru"),
    ).toContain("закрывает именно эти авансы");
    expect(
      invoiceReleaseWarningText({ code: "services_not_delivered" }, "de"),
    ).toContain("Leistung noch nicht erbracht");
    // Owner 2026-11-04: a third party added on the patient side is identified first.
    expect(
      invoiceReleaseWarningText({ code: "payer_not_identified", missing: ["cost_coverage_signed"] }, "ru"),
    ).toContain("Kostenübernahmeerklärung");
    // QA 2026-11-10, D-01: the warning says what the invoice will print.
    expect(
      invoiceReleaseWarningText({ code: "services_not_delivered", scope: "all" }, "ru"),
    ).toContain("Вместо даты оказания услуг");
    const mixed = invoiceReleaseWarningText({ code: "services_not_delivered", scope: "some" }, "de");
    expect(mixed).toContain("Datum der erbrachten Leistungen");
    expect(mixed).toContain("Leistung noch nicht erbracht (Abrechnung vor Leistungserbringung)");
    // Owner 2026-11-10 (QA D-02): an "invoice address" under another name is a third party.
    const address = invoiceReleaseWarningText(
      {
        code: "payer_not_identified",
        missing: ["cost_coverage_signed", "payer_identity_document"],
        invoice_address_not_party: true,
        contracting_party_name: "Anna Portal",
      },
      "ru",
    );
    expect(address).toContain("Kostenübernahmeerklärung");
    expect(address).toContain("сама сторона договора (Anna Portal)");
    expect(
      localizeInvoiceError(
        {
          code: "payer_not_identified",
          body: { error: "payer_not_identified", invoice_address_not_party: true, contracting_party_name: "Anna Portal" },
        },
        "de",
        "x",
      ),
    ).toContain("Vertragspartner selbst (Anna Portal)");
    expect(
      invoiceReleaseWarningText({ code: "payer_not_identified", invoice_address_not_party: false }, "de"),
    ).not.toContain("Rechnungsanschrift");
    // QA T4-13: the declaration is «к заказу» only on an invoice of an order.
    expect(invoiceReleaseWarningText({ code: "payer_not_identified" }, "ru")).not.toContain("к заказу");
    expect(
      invoiceReleaseWarningText({ code: "payer_not_identified" }, "ru", null, { orderBound: true }),
    ).toContain("Kostenübernahmeerklärung к заказу");
    expect(
      localizeInvoiceError(
        { code: "payer_not_identified", body: { error: "payer_not_identified", invoice_address_not_party: true } },
        "de",
        "x",
        null,
        { orderBound: true },
      ),
    ).toMatch(/zum Auftrag.*Vertragspartner selbst/);
    expect(
      invoiceReleaseWarningText({ code: "recipient_not_contracting" }, "de"),
    ).toContain("Elternteil");
    expect(
      localizeInvoiceError({ code: "payer_email_invalid", body: {} }, "de", "x"),
    ).toBe("Die E-Mail-Adresse des Zahlers ist ungültig.");
  });

  it("translates payment and credit-note refusals instead of showing English (QA D-07, D-63)", () => {
    const overpaid = {
      code: "payment_exceeds_balance",
      body: {
        error: "payment_exceeds_balance",
        message:
          "Payment exceeds invoice balance; confirm the overpayment to record the excess as patient credit",
      },
    };
    expect(localizeInvoiceError(overpaid, "ru", "x")).toContain("переплату пациента");
    expect(
      localizeInvoiceError(new Error("Credit note violates invoice balance rules"), "de", "x"),
    ).toContain("Gutschrift");
    expect(
      localizeInvoiceError({ body: { error: "credit_note_below_applied_advance" } }, "ru", "x"),
    ).toContain("зачтён в финальный счёт");
    // Owner decision 2026-11-12: another person's advance is refused, no confirmation.
    expect(
      localizeInvoiceError({ body: { error: "prepayment_other_person" } }, "ru", "x"),
    ).toContain("того же получателя счёта");
    expect(
      localizeInvoiceError({ body: { error: "prepayment_other_person" } }, "de", "x"),
    ).toContain("desselben Rechnungsempfängers");
    expect(localizeInvoiceError(new Error("Refund exceeds the refundable cash credit"), "ru", "x")).toBe(
      "Сумма возврата больше доступной к возврату переплаты.",
    );
  });

  it("turns reload hints into a localized reload request", () => {
    expect(
      localizeInvoiceError(new Error("Invoice payment state changed; reload and try again"), "ru", "x"),
    ).toBe("Данные уже изменились. Обновите страницу и повторите действие.");
    expect(
      localizeInvoiceError(new Error("Invoice quantity changed; reload the quote and try again"), "de", "x"),
    ).toContain("neu laden");
  });

  it("localizes cancelled-service invoicing refusal in RU and DE (T1-26)", () => {
    const error = new Error("A cancelled service cannot be invoiced");
    expect(localizeInvoiceError(error, "ru", "Ошибка")).toBe(
      "Услуга отменена, по ней нельзя выставить счёт. Уберите её из выбора.",
    );
    expect(localizeInvoiceError(error, "de", "Fehler")).toBe(
      "Eine Leistung wurde storniert und kann nicht abgerechnet werden. Entfernen Sie sie aus der Auswahl.",
    );
  });

  it("keeps an unknown reason rather than hiding it, and falls back without one", () => {
    expect(localizeInvoiceError(new Error("Something specific"), "ru", "Ошибка")).toBe(
      "Something specific",
    );
    expect(localizeInvoiceError(undefined, "ru", "Ошибка")).toBe("Ошибка");
  });
});
