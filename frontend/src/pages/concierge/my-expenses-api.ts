import { apiFetch } from "@/lib/api";

import type { CompanyCard } from "./expense-receipt-model";

/**
 * The receipts an order page lists: the order's own, and those of its patient
 * that have no order yet, so a fresh receipt does not vanish until it is posted.
 */
export function myExpensesOfOrder<T extends Pick<MyExpenseItem, "order_id" | "patient_id">>(
  items: readonly T[],
  orderId: string,
  patientId: string | null | undefined,
): T[] {
  return items.filter((item) =>
    item.order_id === orderId || (!item.order_id && Boolean(patientId) && item.patient_id === patientId));
}

export type MyExpenseStatus = "pending_review" | "posted" | "rejected" | "reversed";
export type MyExpensePaidBy = "patient" | "agency" | "unpaid";

export type MyExpenseItem = {
  id: string;
  task_id: string | null;
  task_title: string;
  patient_name: string;
  /** The order the receipt belongs to, while the work is still his. */
  order_id?: string | null;
  /** The patient of the receipt, while the work is still his. */
  patient_id?: string | null;
  vendor: string;
  expense_date: string | null;
  amount_gross: string;
  currency: string;
  paid_by: MyExpensePaidBy;
  /** The concierge paid out of his own pocket; GMED owes him the amount. */
  paid_by_submitter: boolean;
  /** Paid from money GMED gave him beforehand, so nothing is owed back. */
  from_advance?: boolean;
  /** The company card it was paid with. */
  paid_account_name?: string | null;
  status: MyExpenseStatus;
  reimbursed: boolean;
  reimbursed_on: string | null;
  /** Who bears an approved cost; «open» until Billing has settled it. */
  billing_outcome?: "open" | "patient" | "agency" | null;
  created_at: string | null;
};

/** Own-pocket receipts that are pending or approved, per currency. */
export type MyExpenseTotals = {
  currency: string;
  spent_own: string;
  reimbursed: string;
  outstanding: string;
};

/** Money GMED gave him: below zero only on receipts from before 2026-12-26. */
export type MyAdvanceBalance = {
  currency: string;
  issued: string;
  returned: string;
  spent: string;
  pending: string;
  balance: string;
};

/** What he can still pay with: receipts waiting for the review are spent as well. */
export function availableAdvance(row: { balance: string; pending: string | null } | null | undefined): number {
  const cents = Math.round(Number(row?.balance ?? 0) * 100) - Math.round(Number(row?.pending ?? 0) * 100);
  return Number.isFinite(cents) && cents > 0 ? cents / 100 : 0;
}

/** Receipts from the time when a concierge could pay with his own money. */
export function hasOwnMoneyReceipts(items: readonly Pick<MyExpenseItem, "paid_by_submitter" | "from_advance">[]): boolean {
  return items.some((item) => item.paid_by_submitter && !item.from_advance);
}

export type MyAdvanceMove = {
  id: string;
  kind: "issue" | "return";
  amount: string;
  currency: string;
  effective_on: string | null;
  note: string | null;
  reversed: boolean;
};

export type MyExpensesResponse = {
  cards?: CompanyCard[];
  items: MyExpenseItem[];
  totals: MyExpenseTotals[];
  advances?: MyAdvanceBalance[];
  advance_moves?: MyAdvanceMove[];
};

export function getMyExpenses() {
  return apiFetch<MyExpensesResponse>("/concierge-expenses/mine", { forceFresh: true });
}

export type MyExpenseChip = "reimbursed" | "notReimbursed" | MyExpenseStatus;

/**
 * The states a row names: an own-pocket receipt says whether the money came
 * back, unless it was declined or reversed; every receipt still waiting for
 * the review says so.
 */
export function myExpenseChips(item: MyExpenseItem): MyExpenseChip[] {
  const open = item.status === "pending_review" || item.status === "posted";
  if (!item.paid_by_submitter || item.from_advance || !open) return [item.status];
  const reimbursement: MyExpenseChip = item.reimbursed ? "reimbursed" : "notReimbursed";
  return item.status === "pending_review" ? [item.status, reimbursement] : [reimbursement];
}

export type MyExpenseFilter = "all" | "pending_review" | "posted" | "notReimbursed" | "reimbursed" | "declined";

/** His own list by month of the receipt («2026-12», empty: every month) and by state. */
export function filterMyExpenses(items: readonly MyExpenseItem[], filter: MyExpenseFilter, month: string): MyExpenseItem[] {
  return items.filter((item) => {
    if (month && !item.expense_date?.startsWith(month)) return false;
    if (filter === "all") return true;
    if (filter === "declined") return item.status === "rejected" || item.status === "reversed";
    return myExpenseChips(item).includes(filter);
  });
}

/** The months that have receipts, the latest first. */
export function myExpenseMonths(items: readonly MyExpenseItem[]): string[] {
  return [...new Set(items.map((item) => item.expense_date?.slice(0, 7)).filter((month): month is string => Boolean(month)))].sort().reverse();
}

export type MyExpensePayer = "self" | "advance" | MyExpensePaidBy;

export function myExpensePayer(item: MyExpenseItem): MyExpensePayer {
  if (item.from_advance) return "advance";
  return item.paid_by_submitter ? "self" : item.paid_by;
}
