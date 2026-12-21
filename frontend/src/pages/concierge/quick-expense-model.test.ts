import { describe, expect, it } from "vitest";

import { quickExpenseAmounts, quickExpenseTaskTitle, QUICK_EXPENSE_TITLE_MAX } from "./quick-expense-model";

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

describe("quickExpenseAmounts", () => {
  it("splits the gross by the receipt's VAT rate", () => {
    expect(quickExpenseAmounts("119")).toEqual({ net: "100.00", vat: "19.00", gross: "119.00" });
    expect(quickExpenseAmounts("10,70", "7")).toEqual({ net: "10.00", vat: "0.70", gross: "10.70" });
    expect(quickExpenseAmounts("12,5", "0")).toEqual({ net: "12.50", vat: "0.00", gross: "12.50" });
    expect(quickExpenseAmounts(" 1.234,56 ", "0")).toEqual({ net: "1234.56", vat: "0.00", gross: "1234.56" });
  });

  it("refuses empty, zero, negative and unreadable input", () => {
    for (const value of ["", "0", "0,00", "-5", "abc", "1,234"]) {
      expect(quickExpenseAmounts(value)).toBeNull();
    }
  });
});
