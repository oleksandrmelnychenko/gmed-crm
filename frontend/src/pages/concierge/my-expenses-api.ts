import { apiFetch } from "@/lib/api";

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
  status: MyExpenseStatus;
  reimbursed: boolean;
  reimbursed_on: string | null;
  created_at: string | null;
};

/** Own-pocket receipts that are pending or approved, per currency. */
export type MyExpenseTotals = {
  currency: string;
  spent_own: string;
  reimbursed: string;
  outstanding: string;
};

export type MyExpensesResponse = {
  items: MyExpenseItem[];
  totals: MyExpenseTotals[];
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
  if (!item.paid_by_submitter || !open) return [item.status];
  const reimbursement: MyExpenseChip = item.reimbursed ? "reimbursed" : "notReimbursed";
  return item.status === "pending_review" ? [item.status, reimbursement] : [reimbursement];
}

export type MyExpensePayer = "self" | MyExpensePaidBy;

export function myExpensePayer(item: MyExpenseItem): MyExpensePayer {
  return item.paid_by_submitter ? "self" : item.paid_by;
}
