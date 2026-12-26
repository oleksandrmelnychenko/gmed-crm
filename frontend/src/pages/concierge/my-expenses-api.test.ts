import { describe, expect, it } from "vitest";

import { availableAdvance, hasOwnMoneyReceipts, filterMyExpenses, myExpenseChips, myExpenseMonths, myExpensePayer, myExpensesOfOrder, type MyExpenseFilter, type MyExpenseItem } from "./my-expenses-api";

function expense(patch: Partial<MyExpenseItem>): MyExpenseItem {
  return {
    id: "e1",
    task_id: "t1",
    task_title: "Airport transfer",
    patient_name: "Concierge Receipt",
    vendor: "Berlin Driver GmbH",
    expense_date: "2026-12-20",
    amount_gross: "119.00",
    currency: "EUR",
    paid_by: "agency",
    paid_by_submitter: true,
    status: "pending_review",
    reimbursed: false,
    reimbursed_on: null,
    created_at: null,
    ...patch,
  };
}

describe("my expenses", () => {
  it("names the reimbursement of an own-pocket receipt", () => {
    expect(myExpenseChips(expense({}))).toEqual(["pending_review", "notReimbursed"]);
    expect(myExpenseChips(expense({ status: "posted" }))).toEqual(["notReimbursed"]);
    expect(myExpenseChips(expense({ status: "posted", reimbursed: true }))).toEqual(["reimbursed"]);
  });

  it("shows only the review status where nothing is owed", () => {
    expect(myExpenseChips(expense({ status: "rejected" }))).toEqual(["rejected"]);
    expect(myExpenseChips(expense({ status: "reversed" }))).toEqual(["reversed"]);
    expect(myExpenseChips(expense({ paid_by: "patient", paid_by_submitter: false, status: "posted" }))).toEqual(["posted"]);
  });

  it("owes nothing for a receipt paid from the advance", () => {
    expect(myExpenseChips(expense({ from_advance: true }))).toEqual(["pending_review"]);
    expect(myExpenseChips(expense({ from_advance: true, status: "posted" }))).toEqual(["posted"]);
    expect(myExpensePayer(expense({ from_advance: true }))).toBe("advance");
  });

  it("names who paid", () => {
    expect(myExpensePayer(expense({}))).toBe("self");
    expect(myExpensePayer(expense({ paid_by: "patient", paid_by_submitter: false }))).toBe("patient");
  });
});

describe("receipts of an order page", () => {
  it("lists the order's receipts and its patient's receipts without an order", () => {
    const items = [
      { id: "own", order_id: "o1", patient_id: "p1" },
      { id: "fresh", order_id: null, patient_id: "p1" },
      { id: "other-order", order_id: "o2", patient_id: "p1" },
      { id: "other-patient", order_id: null, patient_id: "p2" },
      { id: "hidden", order_id: null, patient_id: null },
    ];
    expect(myExpensesOfOrder(items, "o1", "p1").map((item) => item.id)).toEqual(["own", "fresh"]);
    expect(myExpensesOfOrder(items, "o1", null).map((item) => item.id)).toEqual(["own"]);
  });
});

describe("filterMyExpenses", () => {
  const item = (patch: Partial<MyExpenseItem>): MyExpenseItem => ({
    id: "x", task_id: null, task_title: "", patient_name: "", vendor: "v", expense_date: "2026-12-17",
    amount_gross: "10.00", currency: "EUR", paid_by: "agency", paid_by_submitter: true, status: "pending_review",
    reimbursed: false, reimbursed_on: null, created_at: null, ...patch,
  });
  const items = [
    item({ id: "pending" }),
    item({ id: "back", status: "posted", reimbursed: true, expense_date: "2026-11-02" }),
    item({ id: "no", status: "rejected" }),
  ];
  const ids = (filter: MyExpenseFilter, month = "") => filterMyExpenses(items, filter, month).map((row) => row.id);

  it("narrows by state and by the month of the receipt", () => {
    expect(ids("all")).toEqual(["pending", "back", "no"]);
    expect(ids("notReimbursed")).toEqual(["pending"]);
    expect(ids("reimbursed")).toEqual(["back"]);
    expect(ids("declined")).toEqual(["no"]);
    expect(ids("all", "2026-12")).toEqual(["pending", "no"]);
    expect(myExpenseMonths(items)).toEqual(["2026-12", "2026-11"]);
  });
});

describe("GMED money in his hands", () => {
  it("counts receipts under review as spent and never goes below zero", () => {
    expect(availableAdvance({ balance: "200.00", pending: "119.90" })).toBe(80.1);
    expect(availableAdvance({ balance: "81.00", pending: null })).toBe(81);
    expect(availableAdvance({ balance: "-19.00", pending: "0.00" })).toBe(0);
    expect(availableAdvance(null)).toBe(0);
  });

  it("asks for reimbursement figures only with older own-money receipts", () => {
    expect(hasOwnMoneyReceipts([expense({})])).toBe(true);
    expect(hasOwnMoneyReceipts([expense({ from_advance: true }), expense({ paid_by_submitter: false })])).toBe(false);
  });
});
