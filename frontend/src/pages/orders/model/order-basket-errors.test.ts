import { describe, expect, it } from "vitest";

import { ApiRequestError } from "@/lib/api";

import { localizeBasketError } from "./order-basket-errors";

function apiError(
  message: string,
  options: {
    status?: number;
    code?: string;
    body?: Record<string, unknown> | null;
  } = {},
) {
  return new ApiRequestError(message, {
    status: options.status ?? 422,
    code: options.code ?? "Unprocessable Entity",
    body: options.body ?? { error: options.code ?? "Unprocessable Entity", message },
  });
}

describe("localizeBasketError", () => {
  it("localizes every basket and order error code in RU and DE", () => {
    const cases: Array<[string, RegExp, RegExp]> = [
      ["order_closed_for_new_services", /завершённый или отменённый/i, /abgeschlossener oder stornierter/i],
      ["order_paused", /паузе/i, /pausiert/i],
      ["basket_item_invoiced", /уже в счёте/i, /bereits in einer Rechnung/i],
      ["basket_quantity_above_delivered", /больше выполненного/i, /übersteigt die erbrachte/i],
      ["basket_item_quoted_terms", /входит в смету/i, /Kostenvoranschlag/i],
      ["outlay_kind_required", /Выберите вид счёта/i, /Art der Rechnung/i],
      ["basket_outlay_supplier_invoice_settled", /уже утверждён или оплачен/i, /bereits freigegeben oder bezahlt/i],
      ["basket_amount_out_of_range", /Сумма слишком велика/i, /Betrag ist zu groß/i],
      ["order_service_whole_quantity", /целое число/i, /ganze Zahl/i],
      ["basket_outlay_supplier_invoice_billed", /уже в счёте пациенту/i, /bereits in einer Patientenrechnung/i],
      ["basket_outlay_cancel_in_basket", /удаляется в корзине/i, /im Leistungskorb/i],
      ["agency_service_no_active_price", /неактивна|действующей цены/i, /nicht aktiv|gültigen Preis/i],
      ["agency_service_currency_mismatch", /Валюта услуги каталога/i, /Währung der Katalogleistung/i],
      ["quote_outdated", /не совпадает с текущими услугами/i, /aktuellen Leistungen/i],
      ["final_order_service_not_billable", /уже включена в другой счёт/i, /anderen Rechnung abgerechnet/i],
      ["order_service_not_patient_billable", /Не выставлять пациенту/i, /Nicht an Patient berechnen/i],
      ["interim_order_service_whole", /Промежуточный счёт/i, /Zwischenrechnung/i],
      ["concierge_service_without_price", /цена продажи/i, /Verkaufspreis/i],
      ["invalid_request", /Некорректные данные запроса/i, /Ungültige Eingaben/i],
      ["network", /Ошибка сети/i, /Netzwerkfehler/i],
    ];

    for (const [code, ruPattern, dePattern] of cases) {
      const err = apiError("Raw English message", { code, body: { error: code, message: "Raw English message" } });
      expect(localizeBasketError(err, "ru", "fallback")).toMatch(ruPattern);
      expect(localizeBasketError(err, "de", "fallback")).toMatch(dePattern);
    }
  });

  it("preserves specific sub-messages for settled outlay supplier invoices", () => {
    const providerErr = apiError(
      "The supplier invoice of this outlay is already approved or paid: change its provider there first",
      {
        status: 409,
        code: "basket_outlay_supplier_invoice_settled",
        body: {
          error: "basket_outlay_supplier_invoice_settled",
          message: "The supplier invoice of this outlay is already approved or paid: change its provider there first",
        },
      },
    );
    expect(localizeBasketError(providerErr, "ru", "fallback")).toContain("измените провайдера");
    expect(localizeBasketError(providerErr, "de", "fallback")).toContain("Anbieter zuerst dort");

    const amountErr = apiError(
      "The supplier invoice of this outlay is already approved or paid: change its amount there first",
      {
        status: 409,
        code: "basket_outlay_supplier_invoice_settled",
        body: {
          error: "basket_outlay_supplier_invoice_settled",
          message: "The supplier invoice of this outlay is already approved or paid: change its amount there first",
        },
      },
    );
    expect(localizeBasketError(amountErr, "ru", "fallback")).toContain("измените сумму");
    expect(localizeBasketError(amountErr, "de", "fallback")).toContain("Betrag zuerst dort");

    const paidErr = apiError("The supplier invoice of this outlay is paid: reverse the payment first", {
      status: 409,
      code: "basket_outlay_supplier_invoice_settled",
      body: {
        error: "basket_outlay_supplier_invoice_settled",
        message: "The supplier invoice of this outlay is paid: reverse the payment first",
      },
    });
    expect(localizeBasketError(paidErr, "ru", "fallback")).toContain("сторнируйте оплату");
    expect(localizeBasketError(paidErr, "de", "fallback")).toContain("Zahlung stornieren");
  });

  it("localizes uncoded English backend messages from basket, estimate, invoice, upload, and payment endpoints", () => {
    const messages: Array<[string, RegExp, RegExp]> = [
      ["The service date cannot lie in the future", /не может быть в будущем/i, /nicht in der Zukunft/i],
      ["The end of the period lies before its first day", /Конец периода/i, /Enddatum des Zeitraums/i],
      ["Service quantity must be greater than zero", /Количество должно быть больше нуля/i, /Menge muss größer als null/i],
      ["quantity must be a whole number", /целое число/i, /ganze Zahl/i],
      ["Invalid unit price", /Некорректная цена/i, /Ungültiger Einzelpreis/i],
      ["Invalid amount", /Некорректная сумма/i, /Ungültiger Betrag/i],
      [
        "The provider is inactive or archived and cannot be used for new records",
        /провайдер неактивен или в архиве/i,
        /Anbieter ist inaktiv oder archiviert/i,
      ],
      [
        "Discount must be between 0 and 100 % with at most two decimals",
        /Скидка должна быть от 0 до 100 %/i,
        /Rabatt muss zwischen 0 und 100 %/i,
      ],
      ["A pass-through cost cannot have a discount", /нельзя назначить скидку/i, /kein Rabatt/i],
      [
        "Only an item added through the basket is removed here; cancel other services in the order services",
        /только позиции, добавленные через корзину/i,
        /direkt im Leistungskorb erfasste Positionen/i,
      ],
      ["A cancellation reason of 3 to 1000 characters is required", /от 3 до 1000 символов/i, /3 bis 1000 Zeichen/i],
      ["The billed quantity must be greater than zero", /больше нуля/i, /größer als null/i],
      ["A Kostenübernahme is billed at its amount, not in parts", /без разделения/i, /nicht in Teilen/i],
      ["This invoice number or source document has already been imported", /уже добавлен/i, /bereits erfasst/i],
      ["No order services available for quote", /нет услуг для создания сметы/i, /keine Leistungen für einen Kostenvoranschlag/i],
      ["An active invoice already exists for this quote scope", /уже есть активный счёт/i, /bereits eine aktive Rechnung/i],
      ["File too large (max 25MB)", /максимум 25 МБ/i, /maximal 25 MB/i],
      ["Payment date precedes the account opening balance", /начального остатка/i, /Anfangssaldo/i],
      ["patient_required", /не привязан пациент/i, /kein Patient zugeordnet/i],
    ];

    for (const [message, ruPattern, dePattern] of messages) {
      expect(localizeBasketError(apiError(message), "ru", "fallback")).toMatch(ruPattern);
      expect(localizeBasketError(apiError(message), "de", "fallback")).toMatch(dePattern);
    }
  });

  it("localizes dynamic date, note-length, and JSON parse English errors", () => {
    expect(localizeBasketError(apiError("Invalid service_date (YYYY-MM-DD)"), "ru", "fallback")).toBe(
      "Некорректная дата оказания услуги.",
    );
    expect(localizeBasketError(apiError("Invalid paid_on (YYYY-MM-DD)"), "de", "fallback")).toBe(
      "Ungültiges Zahlungsdatum.",
    );
    expect(localizeBasketError(apiError("invoice_note is longer than 300 characters"), "ru", "fallback")).toBe(
      "Примечание в счёте слишком длинное (не более 300 символов).",
    );
    expect(localizeBasketError(apiError("not_billable_reason is longer than 300 characters"), "de", "fallback")).toBe(
      "Der Grund ist zu lang (max. 300 Zeichen).",
    );
    expect(
      localizeBasketError(apiError("Failed to deserialize the JSON body into the target type"), "ru", "fallback"),
    ).toContain("Некорректные данные запроса");
  });

  it("reuses localizeInvoiceError for invoice, release, reload-hint, and cash-box errors", () => {
    const cashErr = apiError("Cash account cannot go below zero", {
      status: 409,
      code: "cash_account_insufficient_balance",
      body: {
        error: "cash_account_insufficient_balance",
        available_balance: "120.50",
        currency: "EUR",
      },
    });
    expect(localizeBasketError(cashErr, "ru", "fallback", "EUR")).toContain("120,50");
    expect(localizeBasketError(cashErr, "de", "fallback", "EUR")).toContain("Die Kasse");

    const addressErr = apiError("Recipient address incomplete", {
      status: 422,
      code: "recipient_address_incomplete",
      body: { error: "recipient_address_incomplete", missing: ["street", "city"] },
    });
    expect(localizeBasketError(addressErr, "ru", "fallback")).toContain("улица, город");
    expect(localizeBasketError(addressErr, "de", "fallback")).toContain("Straße, Ort");

    const reloadErr = apiError("Invoice quantities changed; reload and try again", { status: 409 });
    expect(localizeBasketError(reloadErr, "ru", "fallback")).toContain("Обновите страницу");
    expect(localizeBasketError(reloadErr, "de", "fallback")).toContain("Seite neu laden");
  });

  it("never leaks unknown raw English backend messages and respects contextual fallbacks", () => {
    const unknown500 = apiError("Failed", {
      status: 500,
      code: "Internal Server Error",
      body: { error: "Internal Server Error", message: "Failed" },
    });
    expect(localizeBasketError(unknown500, "ru", "Корзина не загружена")).toBe("Корзина не загружена");
    expect(localizeBasketError(unknown500, "de", "Leistungskorb nicht geladen")).toBe("Leistungskorb nicht geladen");

    const unknownEnglish = apiError("Unexpected constraint violation on foo_bar", { status: 422 });
    expect(localizeBasketError(unknownEnglish, "ru", "Не сохранено")).toBe("Не сохранено");
    expect(localizeBasketError(unknownEnglish, "de", "Nicht gespeichert")).toBe("Nicht gespeichert");

    const plainError = new Error("Some raw English exception");
    expect(localizeBasketError(plainError, "ru", "Счёт не создан")).toBe("Счёт не создан");
    expect(localizeBasketError(plainError, "de", "Rechnung nicht erstellt")).toBe("Rechnung nicht erstellt");

    const forbidden = apiError("Unexpected forbidden detail", { status: 403, code: "Forbidden" });
    expect(localizeBasketError(forbidden, "ru", "Не сохранено")).toBe("Недостаточно прав для этого действия.");
    expect(localizeBasketError(forbidden, "de", "Nicht gespeichert")).toBe("Keine Berechtigung für diese Aktion.");
  });

  it("keeps messages already localized by apiFetch for other global server codes and formats dynamic upload limits", () => {
    const sanctionsErr = new ApiRequestError("Пациент в санкционном списке.", {
      status: 403,
      code: "sanctions_confirmed",
      body: { error: "sanctions_confirmed", message: "Blocked by sanctions" },
    });
    expect(localizeBasketError(sanctionsErr, "ru", "Не сохранено")).toBe("Пациент в санкционном списке.");

    const tooLargeErr = new ApiRequestError("File too large", {
      status: 413,
      code: "upload_too_large",
      body: { error: "upload_too_large", max_mb: 10, message: "File too large (max 25MB)" },
    });
    expect(localizeBasketError(tooLargeErr, "ru", "Не сохранено")).toBe("Файл слишком большой (максимум 10 МБ).");
    expect(localizeBasketError(tooLargeErr, "de", "Nicht gespeichert")).toBe("Die Datei ist zu groß (maximal 10 MB).");

    const settledGeneric = apiError("Supplier invoice is already approved", {
      status: 409,
      code: "basket_outlay_supplier_invoice_settled",
      body: { error: "basket_outlay_supplier_invoice_settled", message: "Supplier invoice is already approved" },
    });
    expect(localizeBasketError(settledGeneric, "ru", "Не сохранено")).not.toContain("отмените оплату");
    expect(localizeBasketError(settledGeneric, "de", "Nicht gespeichert")).not.toContain("Zahlung");
  });
});
