import { describe, expect, it } from "vitest";

import { ApiRequestError } from "@/lib/api";

import {
  localizeReceiptAccountError,
  payoutMethodForAccount,
  receiptAccounts,
  suggestedReceiptAccountId,
} from "./payment-account";

const account = (
  id: string,
  account_type: "bank" | "cash" | "card" | "other",
  extra: Partial<{ currency: string; is_default: boolean; is_active: boolean }> = {},
) => ({
  id,
  account_type,
  currency: extra.currency ?? "EUR",
  is_default: extra.is_default ?? false,
  is_active: extra.is_active ?? true,
});

const accounts = [
  account("card", "card"),
  account("bank", "bank", { is_default: true }),
  account("old-cash", "cash", { is_active: false }),
  account("cash", "cash"),
  account("usd", "bank", { currency: "USD", is_default: true }),
];

describe("receiptAccounts", () => {
  it("offers the active accounts of the invoice currency, the default first", () => {
    expect(receiptAccounts(accounts, "eur").map((item) => item.id)).toEqual(["bank", "card", "cash"]);
    expect(receiptAccounts(accounts, "CHF")).toEqual([]);
  });
});

describe("suggestedReceiptAccountId", () => {
  it("books a cash receipt in the cash box and anything else on the default account", () => {
    expect(suggestedReceiptAccountId(accounts, "EUR", "cash")).toBe("cash");
    expect(suggestedReceiptAccountId(accounts, "EUR", "bank_transfer")).toBe("bank");
    expect(suggestedReceiptAccountId(accounts, "EUR", "card")).toBe("bank");
  });

  it("falls back to the default account without a cash box, and to nothing without accounts", () => {
    expect(suggestedReceiptAccountId(accounts, "USD", "cash")).toBe("usd");
    expect(suggestedReceiptAccountId([], "EUR", "cash")).toBe("");
  });
});

describe("localizeReceiptAccountError", () => {
  it("names a refused account in the UI language", () => {
    const error = new ApiRequestError("Payment account is inactive", { status: 409 });
    expect(localizeReceiptAccountError(error, "ru")).toBe("Выбранный счёт GMED отключён.");
    expect(localizeReceiptAccountError(error, "de")).toBe("Das gewählte GMED-Konto ist deaktiviert.");
    expect(
      localizeReceiptAccountError(
        new ApiRequestError("Payment date precedes the opening balance of the payment account"),
        "ru",
      ),
    ).toBe("Дата оплаты раньше даты начального остатка выбранного счёта GMED.");
  });

  it("leaves other errors to the invoice error texts", () => {
    expect(localizeReceiptAccountError(new ApiRequestError("Invalid payment date"), "ru")).toBeNull();
    expect(localizeReceiptAccountError(null, "de")).toBeNull();
  });
});

// QA 2026-12-08 T5-31: a payout from the cash box kept «Банковский перевод».
describe("payoutMethodForAccount", () => {
  it("pays from a cash box in cash and from a card account by card", () => {
    expect(payoutMethodForAccount("cash", "bank_transfer")).toBe("cash");
    expect(payoutMethodForAccount("card", "bank_transfer")).toBe("card");
  });

  it("turns a cash method into a bank transfer on another account and keeps any other choice", () => {
    expect(payoutMethodForAccount("bank", "cash")).toBe("bank_transfer");
    expect(payoutMethodForAccount("other", "cash")).toBe("bank_transfer");
    expect(payoutMethodForAccount("bank", "other")).toBe("other");
    expect(payoutMethodForAccount(undefined, "cash")).toBe("cash");
  });
});
