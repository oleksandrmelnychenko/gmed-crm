import type { CompanyFinancialAccount } from "./types";

export type ConciergePayoutReceipt = {
  expense_id: string;
  vendor_name: string;
  expense_date: string | null;
  amount_gross: string;
  patient_name: string | null;
  order_number: string | null;
};

export type ConciergePayoutOpenGroup = {
  concierge_user_id: string;
  concierge_name: string;
  currency: string;
  total: string;
  items: ConciergePayoutReceipt[];
};

export type ConciergePayout = {
  id: string;
  concierge_user_id: string;
  concierge_name: string;
  amount: string;
  currency: string;
  paid_on: string | null;
  reference: string | null;
  note: string | null;
  source_account_id: string;
  source_account_name: string;
  created_at: string | null;
  created_by_name: string;
  reversal: { effective_on: string; reason: string | null; created_by_name: string | null } | null;
  items: ConciergePayoutReceipt[];
};

export type ConciergePayoutsPayload = {
  open: ConciergePayoutOpenGroup[];
  payouts: ConciergePayout[];
  can_pay: boolean;
};

export type ConciergePayoutCreatePayload = {
  request_id: string;
  concierge_user_id: string;
  expense_ids: string[];
  source_account_id: string;
  paid_on: string;
  reference: string | null;
  note: string | null;
  confirm_negative_balance: boolean;
};

/** Sum of the ticked receipts in cents, so that 0.1 + 0.2 stays 0.30. */
export function payoutSelectedTotal(group: ConciergePayoutOpenGroup, selected: ReadonlySet<string>): string {
  let cents = 0;
  for (const item of group.items) {
    if (!selected.has(item.expense_id)) continue;
    const value = Math.round(Number(item.amount_gross) * 100);
    if (Number.isFinite(value)) cents += value;
  }
  return (cents / 100).toFixed(2);
}

/** A payout cannot be dated before the latest receipt it covers. */
export function payoutEarliestDate(group: ConciergePayoutOpenGroup, selected: ReadonlySet<string>): string {
  let latest = "";
  for (const item of group.items) {
    if (selected.has(item.expense_id) && item.expense_date && item.expense_date > latest) {
      latest = item.expense_date;
    }
  }
  return latest;
}

/** Real company accounts the money can leave from on that day. */
export function payoutAccounts(
  accounts: CompanyFinancialAccount[],
  currency: string,
  paidOn: string,
): CompanyFinancialAccount[] {
  const wanted = currency.toLocaleUpperCase();
  return accounts.filter((account) => (
    account.is_active
    && account.currency.toLocaleUpperCase() === wanted
    && (!paidOn || account.opening_balance_on <= paidOn)
  ));
}

export function defaultPayoutAccount(accounts: CompanyFinancialAccount[]): CompanyFinancialAccount | null {
  return accounts.find((account) => account.is_default && account.account_type === "bank")
    ?? accounts.find((account) => account.account_type === "bank")
    ?? accounts.find((account) => account.is_default)
    ?? accounts[0]
    ?? null;
}

export type PayoutFormError = "receipts" | "date" | "account";

export function validatePayoutForm(
  group: ConciergePayoutOpenGroup,
  selected: ReadonlySet<string>,
  paidOn: string,
  accountId: string,
  accounts: CompanyFinancialAccount[],
  today: string,
): PayoutFormError[] {
  const errors: PayoutFormError[] = [];
  const chosen = group.items.filter((item) => selected.has(item.expense_id));
  if (!chosen.length) errors.push("receipts");
  if (!paidOn || paidOn > today || paidOn < payoutEarliestDate(group, selected)) errors.push("date");
  if (!payoutAccounts(accounts, group.currency, paidOn).some((account) => account.id === accountId)) {
    errors.push("account");
  }
  return errors;
}
