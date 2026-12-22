import { describe, expect, it } from "vitest";

import {
  nextQuickExpenseAttempt,
  quickExpenseAmountProblem,
  quickExpenseAmounts,
  quickExpenseOrder,
  quickExpenseTaskTitle,
  receiptDateOf,
  QUICK_EXPENSE_TITLE_MAX,
  requestOutcomeUnknown,
} from "./quick-expense-model";

describe("quickExpenseTaskTitle", () => {
  it("joins the type label with the vendor", () => {
    expect(quickExpenseTaskTitle("purchase", "ru", " Apotheke am Markt ", "капли")).toBe(
      "Покупка / Аптека — Apotheke am Markt",
    );
    expect(quickExpenseTaskTitle("purchase", "de", "Apotheke am Markt", "")).toBe(
      "Einkauf / Apotheke — Apotheke am Markt",
    );
  });

  it("falls back to the comment, then to the bare label", () => {
    expect(quickExpenseTaskTitle("other", "ru", "", "вода\nи  сок")).toBe("Прочее — вода и сок");
    expect(quickExpenseTaskTitle("escort", "ru", " ", "")).toBe("Сопровождение");
  });

  it("keeps the title within the server limit", () => {
    const title = quickExpenseTaskTitle("transfer", "de", "x".repeat(400), "");
    expect(title.length).toBe(QUICK_EXPENSE_TITLE_MAX);
    expect(title.endsWith("…")).toBe(true);
  });
});

describe("quick expense repeats", () => {
  const payload = {
    orderId: null, orderLeistungId: null, vendor: "REWE", amountNet: "10.00", amountVat: "0.00", amountGross: "10.00",
    currency: "EUR", paidBy: "submitter" as const, serviceDelivered: true, note: null, documentMissing: true, file: null,
  };
  const changed = { ...payload, amountNet: "12.00", amountGross: "12.00" };
  let count = 0;
  const newId = () => `id-${++count}`;

  it("repeats unchanged data under the same id and gives changed data after a refusal a new one", () => {
    const first = nextQuickExpenseAttempt(null, payload, "2026-12-22", newId);
    expect(nextQuickExpenseAttempt(first, { ...payload }, "2026-12-22", newId)).toBe(first);
    expect(nextQuickExpenseAttempt(first, changed, "2026-12-22", newId).requestId).not.toBe(first.requestId);
  });

  it("keeps the id while an earlier send is unanswered, so no second receipt appears", () => {
    const first = { ...nextQuickExpenseAttempt(null, payload, "2026-12-22", newId), unanswered: true };
    const second = nextQuickExpenseAttempt(first, changed, "2026-12-23", newId);
    expect(second).toMatchObject({ requestId: first.requestId, expenseDate: "2026-12-23", unanswered: true });
  });

  it("sends a corrected receipt date as changed data", () => {
    const first = nextQuickExpenseAttempt(null, payload, "2026-12-22", newId);
    const second = nextQuickExpenseAttempt(first, payload, "2026-12-17", newId);
    expect(second.expenseDate).toBe("2026-12-17");
    expect(second.requestId).not.toBe(first.requestId);
  });

  it("takes the receipt date from the day of the work, but never from the future", () => {
    expect(receiptDateOf("2026-12-17T16:31", "2026-12-22")).toBe("2026-12-17");
    expect(receiptDateOf("2026-12-29T10:00", "2026-12-22")).toBe("2026-12-22");
    expect(receiptDateOf("", "2026-12-22")).toBe("2026-12-22");
  });

  it("knows which failures leave the outcome open", () => {
    expect(requestOutcomeUnknown(new Error("network"))).toBe(true);
    expect(requestOutcomeUnknown({ status: 503 })).toBe(true);
    // Saved, but the answer could not be read.
    expect(requestOutcomeUnknown({ status: 201 })).toBe(true);
    expect(requestOutcomeUnknown({ status: 422 })).toBe(false);
  });

  it("asks for the order again only when the picked one cannot take the receipt", () => {
    const [a, b] = [{ id: "a" }, { id: "b" }];
    expect(quickExpenseOrder([a, b], "b")).toEqual({ orderId: "b", ask: false });
    expect(quickExpenseOrder([a, b], "")).toEqual({ orderId: null, ask: true });
    expect(quickExpenseOrder([a], "")).toEqual({ orderId: null, ask: false });
    expect(quickExpenseOrder([a], "b")).toEqual({ orderId: null, ask: true });
    expect(quickExpenseOrder([], "b")).toEqual({ orderId: null, ask: false });
  });
});

describe("quickExpenseAmounts", () => {
  it("splits the gross by the receipt's VAT rate", () => {
    expect(quickExpenseAmounts("119")).toEqual({ net: "100.00", vat: "19.00", gross: "119.00" });
    expect(quickExpenseAmounts("10,70", "7")).toEqual({ net: "10.00", vat: "0.70", gross: "10.70" });
    expect(quickExpenseAmounts("12,5", "0")).toEqual({ net: "12.50", vat: "0.00", gross: "12.50" });
    expect(quickExpenseAmounts(" 1.234,56 ", "0")).toEqual({ net: "1234.56", vat: "0.00", gross: "1234.56" });
  });

  it("takes an amount typed with its euro sign and says what is wrong with others", () => {
    for (const value of ["12,5 €", "€12,50", "12.50 EUR", "12,5€"]) {
      expect(quickExpenseAmounts(value, "0")?.gross).toBe("12.50");
      expect(quickExpenseAmountProblem(value)).toBeNull();
    }
    expect(quickExpenseAmountProblem("12,5 $")).toBe("unreadable");
    expect(quickExpenseAmountProblem("0 €")).toBe("not_positive");
  });

  it("refuses empty, zero, negative and unreadable input", () => {
    for (const value of ["", "0", "0,00", "-5", "abc", "1,234"]) {
      expect(quickExpenseAmounts(value)).toBeNull();
    }
  });
});
