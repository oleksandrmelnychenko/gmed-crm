/**
 * The GMED account a receipt of an outgoing invoice is booked on (QA
 * 2026-12-08 T5-02): billing may choose it; a cash receipt goes to a cash
 * box unless billing picks another account.
 */

import { companyFinanceErrorCode } from "./errors";
import type { CompanyFinancialAccount } from "./types";

type ReceiptAccount = Pick<
  CompanyFinancialAccount,
  "id" | "account_type" | "currency" | "is_default" | "is_active"
>;

/** Active accounts of the invoice currency, the default one first. */
export function receiptAccounts<T extends ReceiptAccount>(
  accounts: readonly T[],
  currency: string | null | undefined,
): T[] {
  const wanted = (currency ?? "").trim().toUpperCase();
  return accounts
    .filter((account) => account.is_active && account.currency.toUpperCase() === wanted)
    .sort((left, right) => Number(right.is_default) - Number(left.is_default));
}

/**
 * The account offered before billing picks one: for a cash receipt a cash
 * box (the default account when it is one), otherwise the default account.
 * Empty when no account is known: the server then books on the default.
 */
export function suggestedReceiptAccountId(
  accounts: readonly ReceiptAccount[],
  currency: string | null | undefined,
  paymentMethod: string,
): string {
  const offered = receiptAccounts(accounts, currency);
  if (paymentMethod === "cash") {
    const cashBox = offered.find((account) => account.account_type === "cash");
    if (cashBox) return cashBox.id;
  }
  return offered[0]?.id ?? "";
}

/**
 * The payout method that goes with the GMED account it is paid from (QA
 * 2026-12-08 T5-31): a cash box pays in cash, a card account by card; a cash
 * method left over from a cash box becomes a bank transfer on any other
 * account. Any other method staff chose stays.
 */
export function payoutMethodForAccount(
  accountType: CompanyFinancialAccount["account_type"] | undefined,
  currentMethod: string,
): string {
  if (accountType === "cash") return "cash";
  if (accountType === "card") return "card";
  if (accountType && currentMethod === "cash") return "bank_transfer";
  return currentMethod;
}

type Pair = [de: string, ru: string];

const RECEIPT_ACCOUNT_ERRORS: Record<string, Pair> = {
  "payment account not found": [
    "Das gewählte GMED-Konto wurde nicht gefunden. Seite neu laden.",
    "Выбранный счёт GMED не найден. Обновите страницу.",
  ],
  "payment account currency does not match the invoice": [
    "Die Währung des gewählten GMED-Kontos passt nicht zur Rechnung.",
    "Валюта выбранного счёта GMED не совпадает с валютой счёта.",
  ],
  "payment account is inactive": [
    "Das gewählte GMED-Konto ist deaktiviert.",
    "Выбранный счёт GMED отключён.",
  ],
  "payment date precedes the opening balance of the payment account": [
    "Das Zahlungsdatum liegt vor dem Anfangsbestand des gewählten GMED-Kontos.",
    "Дата оплаты раньше даты начального остатка выбранного счёта GMED.",
  ],
};

/** A refusal of the chosen account in the UI language; null for any other error. */
export function localizeReceiptAccountError(error: unknown, lang: string): string | null {
  const message = (error instanceof Error ? error.message : companyFinanceErrorCode(error))
    .trim()
    .toLowerCase();
  const known = RECEIPT_ACCOUNT_ERRORS[message];
  if (!known) return null;
  return lang === "de" ? known[0] : known[1];
}
