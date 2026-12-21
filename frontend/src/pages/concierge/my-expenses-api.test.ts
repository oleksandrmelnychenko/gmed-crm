import { describe, expect, it } from "vitest";

import { myExpenseChips, myExpensePayer, type MyExpenseItem } from "./my-expenses-api";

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

  it("names who paid", () => {
    expect(myExpensePayer(expense({}))).toBe("self");
    expect(myExpensePayer(expense({ paid_by: "patient", paid_by_submitter: false }))).toBe("patient");
  });
});
