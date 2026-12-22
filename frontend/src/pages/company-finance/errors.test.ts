import { describe, expect, it } from "vitest";

import { ApiRequestError } from "@/lib/api";

import { companyFinanceErrorCode, localizeCompanyFinanceError } from "./errors";

function apiError(
  status: number,
  body: { error?: string; message?: string; [key: string]: unknown },
) {
  return new ApiRequestError(body.message ?? body.error ?? "", {
    status,
    code: body.error ?? "http_error",
    body,
  });
}

describe("localizeCompanyFinanceError", () => {
  it("translates the read-only refusal instead of showing 'Insufficient permissions'", () => {
    const error = apiError(403, { error: "Insufficient permissions" });
    expect(localizeCompanyFinanceError(error, "ru", "x")).toBe(
      "Недостаточно прав: ваша роль может только просматривать «Баланс компании».",
    );
    expect(localizeCompanyFinanceError(error, "de", "x")).toContain("Keine Berechtigung");
  });

  it("names the available cash when a cash box would go below zero", () => {
    const error = apiError(422, {
      error: "cash_account_insufficient_balance",
      message: "A cash account cannot go below zero",
      available_balance: "50",
    });
    expect(companyFinanceErrorCode(error)).toBe("cash_account_insufficient_balance");
    expect(localizeCompanyFinanceError(error, "ru", "x")).toBe(
      "Касса не может уйти в минус. Доступно: 50,00 €.",
    );
    expect(localizeCompanyFinanceError(error, "de", "x")).toBe(
      "Eine Kasse kann nicht ins Minus gehen. Verfügbar: 50,00 €.",
    );
  });

  it("asks to confirm a bank transfer into the red with the balance after it", () => {
    const error = apiError(409, {
      error: "account_negative_balance_confirmation_required",
      message: "The transfer takes the source account below zero; confirm to record it",
      available_balance: "150",
      balance_after: "-50",
    });
    expect(localizeCompanyFinanceError(error, "ru", "x")).toBe(
      "После перевода счёт уйдёт в минус (-50,00 €). Подтвердите перевод.",
    );
  });

  it("asks for the order service a Concierge receipt pays on an order with pass-through lines", () => {
    const error = apiError(422, {
      error: "external_invoice_service_required",
      code: "external_invoice_service_required",
      field: "order_leistung_id",
      message: "Choose the order service this supplier invoice belongs to",
    });
    expect(localizeCompanyFinanceError(error, "ru", "x")).toBe(
      "Выберите услугу заказа, которую оплачивает этот счёт.",
    );
    expect(localizeCompanyFinanceError(error, "de", "x")).toBe(
      "Bitte die Leistung des Auftrags wählen, die diese Rechnung bezahlt.",
    );
  });

  it("translates known server texts and keeps unknown ones", () => {
    expect(
      localizeCompanyFinanceError(new Error("Transfer date cannot be in the future"), "de", "x"),
    ).toBe("Das Datum der Umbuchung darf nicht in der Zukunft liegen.");
    expect(localizeCompanyFinanceError(new Error("Something new"), "ru", "x")).toBe("Something new");
    expect(localizeCompanyFinanceError(null, "ru", "Ошибка")).toBe("Ошибка");
  });
});

describe("Concierge receipt storno errors (QA 2026-11-12 C-5)", () => {
  it("explains that the re-billed patient invoice must be corrected first", () => {
    const error = apiError(409, { error: "Reverse the patient invoice allocation before reversing this expense" });
    expect(localizeCompanyFinanceError(error, "ru", "x")).toContain("Сначала отмените этот счёт");
    expect(localizeCompanyFinanceError(error, "de", "x")).toContain("Patientenrechnung");
  });
});

describe("Currency and unassigned supplier invoice errors", () => {
  it("uses the passed or server-returned currency instead of hardcoding EUR", () => {
    const cashUsd = apiError(422, {
      error: "cash_account_insufficient_balance",
      available_balance: "50",
    });
    expect(localizeCompanyFinanceError(cashUsd, "ru", "x", "USD")).toContain("$");
    expect(localizeCompanyFinanceError(cashUsd, "ru", "x", "USD")).not.toContain("€");

    const overdraftChf = apiError(409, {
      error: "account_negative_balance_confirmation_required",
      balance_after: "-75",
      currency: "CHF",
    });
    expect(localizeCompanyFinanceError(overdraftChf, "de", "x")).toContain("CHF");
    expect(localizeCompanyFinanceError(overdraftChf, "de", "x")).not.toContain("€");
  });

  it("names the return that keeps an advance from being reversed", () => {
    const error = apiError(409, {
      error: "The concierge already handed this money back; reverse the return first",
      code: "concierge_advance_already_returned",
    });
    expect(localizeCompanyFinanceError(error, "ru", "x")).toBe("Консьерж уже вернул эти деньги: сначала отмените возврат");
    expect(localizeCompanyFinanceError(error, "de", "x")).toBe("Der Concierge hat dieses Geld bereits zurückgegeben: zuerst die Rückgabe stornieren");
  });

  it("localizes unassigned invoice update and cancellation errors in RU and DE", () => {
    const messages = [
      "An invoice with this supplier and number already exists",
      "The invoice changed meanwhile; reload it and try again",
      "Invoice currency must be a three-letter code",
      "Invoice gross amount must equal net amount plus VAT",
      "A cancellation reason of 3 to 1000 characters is required",
      "Reverse the patient-invoice allocations of this supplier invoice before cancelling it",
      "Reverse the company payments of this invoice first",
    ];
    for (const raw of messages) {
      const error = apiError(409, { error: raw });
      const ru = localizeCompanyFinanceError(error, "ru", "fallback");
      const de = localizeCompanyFinanceError(error, "de", "fallback");
      expect(ru).not.toBe(raw);
      expect(de).not.toBe(raw);
    }
  });
});
