import { parseMoneyInput, toCents } from "@/lib/money";

import { defaultPayoutAccount, payoutAccounts } from "./concierge-payouts-model";
import type { CompanyFinancialAccount } from "./types";

export type ConciergeAdvanceKind = "issue" | "return";

export type ConciergeAdvanceBalance = {
  concierge_user_id: string;
  concierge_name: string;
  currency: string;
  issued: string;
  returned: string;
  /** Approved receipts paid from the advance. */
  spent: string;
  /** Receipts of the advance still waiting for the review. */
  pending: string;
  /** Below zero GMED owes the concierge the difference. */
  balance: string;
};

export type ConciergeAdvanceMove = {
  id: string;
  kind: ConciergeAdvanceKind;
  concierge_user_id: string;
  concierge_name: string;
  amount: string;
  currency: string;
  effective_on: string | null;
  note: string | null;
  account_name: string;
  created_by_name: string;
  reversal: { effective_on: string; reason: string | null } | null;
};

export type ConciergeAdvancesPayload = {
  balances: ConciergeAdvanceBalance[];
  concierges: Array<{ id: string; name: string }>;
  moves: ConciergeAdvanceMove[];
  can_manage: boolean;
};

/** Everything undone leaves a row of zeros that says nothing. */
export function hasAdvanceFigures(
  row: Pick<ConciergeAdvanceBalance, "issued" | "returned" | "spent" | "pending">,
): boolean {
  return [row.issued, row.returned, row.spent, row.pending].some((value) => Number(value) !== 0);
}

/** Cash is handed over from the cash box while it has money, else from the bank. */
export function defaultAdvanceAccount(accounts: CompanyFinancialAccount[]): CompanyFinancialAccount | null {
  return accounts.find((account) => account.account_type === "cash" && Number(account.current_balance) > 0)
    ?? defaultPayoutAccount(accounts);
}

export type AdvanceForm = {
  kind: ConciergeAdvanceKind;
  conciergeId: string;
  accountId: string;
  amount: string;
  effectiveOn: string;
  /** A return names the balance it is taken from; an issue leaves both open. */
  currency: string | null;
  held: string | null;
};

export type AdvanceFormError = "concierge" | "amount" | "date" | "account" | "held";

export function validateAdvanceForm(
  form: AdvanceForm,
  accounts: CompanyFinancialAccount[],
  today: string,
): AdvanceFormError[] {
  const errors: AdvanceFormError[] = [];
  if (!form.conciergeId) errors.push("concierge");
  const amount = parseMoneyInput(form.amount);
  if (!(amount > 0)) errors.push("amount");
  else if (form.kind === "return" && form.held !== null && toCents(amount) > toCents(Number(form.held))) {
    errors.push("held");
  }
  if (!form.effectiveOn || form.effectiveOn > today) errors.push("date");
  if (!advanceAccounts(accounts, form.currency, form.effectiveOn).some((account) => account.id === form.accountId)) {
    errors.push("account");
  }
  return errors;
}

/** Company accounts open on that day; a return stays in its own currency. */
export function advanceAccounts(
  accounts: CompanyFinancialAccount[],
  currency: string | null,
  day: string,
): CompanyFinancialAccount[] {
  if (currency) return payoutAccounts(accounts, currency, day);
  return accounts.filter((account) => account.is_active && (!day || account.opening_balance_on <= day));
}
