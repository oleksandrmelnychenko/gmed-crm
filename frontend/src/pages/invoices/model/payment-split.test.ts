import { describe, expect, it } from "vitest";

import { parseMoneyInput } from "@/lib/money";

import {
  categoriesForPaymentCorrection,
  paymentSplitOffered,
  paymentSplitPayload,
  paymentSplitProblem,
  paymentSplitSummary,
  proRataSplit,
} from "./payment-split";
import type { AdvanceCategory } from "./types";

const categories: AdvanceCategory[] = [
  { kind: "taxed", vat_rate: "19", gross: "119", paid_gross: "0", open_gross: "119" },
  { kind: "zero_rated", vat_rate: "0", gross: "550", paid_gross: "0", open_gross: "550" },
  { kind: "passthrough", vat_rate: "0", gross: "300", paid_gross: "0", open_gross: "300" },
];

describe("payment split of an advance (owner 2026-11-15)", () => {
  it("is offered for a part payment only", () => {
    expect(paymentSplitOffered(categories, 669)).toBe(true);
    expect(paymentSplitOffered(categories, 969)).toBe(false);
    expect(paymentSplitOffered(categories, 0)).toBe(false);
    expect(paymentSplitOffered([categories[0]], 50)).toBe(false);
  });

  it("prefills pro rata and adds up to the payment", () => {
    const values = proRataSplit(categories, 669);
    expect(Object.values(values).every((value) => value.includes(","))).toBe(true);
    const sum = Object.values(values).reduce((total, value) => total + parseMoneyInput(value), 0);
    expect(Math.round(sum * 100)).toBe(66900);
    expect(paymentSplitProblem(categories, 669, values, "ru")).toBeNull();
  });

  it("never produces negative shares or exceeds open_gross on rounding edge cases", () => {
    const four: AdvanceCategory[] = [
      { kind: "taxed", vat_rate: "19", gross: "100.00", paid_gross: "0", open_gross: "100.00" },
      { kind: "taxed", vat_rate: "7", gross: "100.00", paid_gross: "0", open_gross: "100.00" },
      { kind: "zero_rated", vat_rate: "0", gross: "100.00", paid_gross: "0", open_gross: "100.00" },
      { kind: "passthrough", vat_rate: "0", gross: "0.01", paid_gross: "0", open_gross: "0.01" },
    ];
    const values = proRataSplit(four, 100.01);
    expect(values).toEqual({
      "taxed:19": "33,34",
      "taxed:7": "33,34",
      "zero_rated:0": "33,33",
      "passthrough:0": "0,00",
    });
    expect(paymentSplitProblem(four, 100.01, values, "ru")).toBeNull();

    const nearFull: AdvanceCategory[] = [
      { kind: "taxed", vat_rate: "19", gross: "100.00", paid_gross: "0", open_gross: "100.00" },
      { kind: "zero_rated", vat_rate: "0", gross: "100.00", paid_gross: "0", open_gross: "100.00" },
      { kind: "passthrough", vat_rate: "0", gross: "0.01", paid_gross: "0", open_gross: "0.01" },
    ];
    const nearFullValues = proRataSplit(nearFull, 200.0);
    expect(paymentSplitProblem(nearFull, 200.0, nearFullValues, "de")).toBeNull();
  });

  it("names the first problem in one sentence", () => {
    expect(paymentSplitProblem(categories, 669, { "taxed:19": "119", "zero_rated:0": "550" }, "ru")).toBeNull();
    expect(paymentSplitProblem(categories, 669, { "taxed:19": "200", "zero_rated:0": "469" }, "de"))
      .toBe("Ein Anteil ist größer als der offene Betrag seiner Kategorie.");
    expect(paymentSplitProblem(categories, 669, { "taxed:19": "119" }, "ru"))
      .toBe("Сумма долей не равна сумме платежа.");
  });

  it("shows a recorded split in one short line", () => {
    expect(paymentSplitSummary([
      { kind: "taxed", vat_rate: "19", amount_gross: "50.00" },
      { kind: "zero_rated", vat_rate: "0", amount_gross: "150.00" },
      { kind: "passthrough", vat_rate: "0", amount_gross: "0.00" },
    ], "ru", "EUR")).toBe("19 % 50,00 € · 0 % 150,00 €");
    expect(paymentSplitSummary(null, "ru")).toBeNull();
  });

  it("reads the German money format with thousands", () => {
    const large: AdvanceCategory[] = [
      { kind: "taxed", vat_rate: "19", gross: "2000", paid_gross: "0", open_gross: "2000" },
      { kind: "passthrough", vat_rate: "0", gross: "3000", paid_gross: "0", open_gross: "3000" },
    ];
    expect(paymentSplitProblem(large, 3000, { "taxed:19": "1.234,56", "passthrough:0": "1.765,44" }, "ru")).toBeNull();
    expect(paymentSplitPayload(large, { "taxed:19": "1.234,56", "passthrough:0": "1.765,44" })).toEqual([
      { kind: "taxed", vat_rate: "19", amount_gross: "1234.56" },
      { kind: "passthrough", vat_rate: "0", amount_gross: "1765.44" },
    ]);
    expect(paymentSplitProblem(large, 3000, { "taxed:19": "12,345", "passthrough:0": "0" }, "ru"))
      .toBe("Доля указана неверно.");
  });

  it("sends kind, rate and amount per open category", () => {
    expect(paymentSplitPayload(categories, { "taxed:19": "119", "zero_rated:0": "550,00" })).toEqual([
      { kind: "taxed", vat_rate: "19", amount_gross: "119.00" },
      { kind: "zero_rated", vat_rate: "0", amount_gross: "550.00" },
      { kind: "passthrough", vat_rate: "0", amount_gross: "0.00" },
    ]);
  });

  it("excludes only the edited payment when computing open capacity on a multi-payment advance", () => {
    // Payment 1 paid all 500 EUR of 19% VAT; Payment 2 paid 200 EUR of 0% passthrough.
    const advance: AdvanceCategory[] = [
      { kind: "taxed", vat_rate: "19", gross: "500.00", paid_gross: "500.00", open_gross: "0.00" },
      { kind: "passthrough", vat_rate: "0", gross: "500.00", paid_gross: "200.00", open_gross: "300.00" },
    ];
    const p1 = {
      id: "p1",
      transaction_type: "payment",
      is_reversed: false,
      amount_gross: "500.00",
      category_split: [{ kind: "taxed", vat_rate: "19", amount_gross: "500.00" }],
    };
    const p2ProRata = {
      id: "p2",
      transaction_type: "payment",
      is_reversed: false,
      amount_gross: "200.00",
      category_split: null,
    };

    // Editing p2 (pro-rata): p1 still occupies 19% VAT, so only passthrough (500 EUR) is open.
    const forP2 = categoriesForPaymentCorrection(advance, p2ProRata, [p1, p2ProRata]);
    expect(forP2.map((c) => c.open_gross)).toEqual(["0.00", "500.00"]);
    expect(paymentSplitOffered(forP2, 200)).toBe(false);

    // Editing a payment with an explicit manual split restores only its own split parts.
    const partialAdvance: AdvanceCategory[] = [
      { kind: "taxed", vat_rate: "19", gross: "500.00", paid_gross: "400.00", open_gross: "100.00" },
      { kind: "passthrough", vat_rate: "0", gross: "500.00", paid_gross: "300.00", open_gross: "200.00" },
    ];
    const p2Manual = {
      id: "p2",
      amount_gross: "200.00",
      category_split: [
        { kind: "taxed", vat_rate: "19", amount_gross: "100.00" },
        { kind: "passthrough", vat_rate: "0", amount_gross: "100.00" },
      ],
    };
    const forP2Manual = categoriesForPaymentCorrection(partialAdvance, p2Manual);
    expect(forP2Manual.map((c) => c.open_gross)).toEqual(["200.00", "300.00"]);
    expect(paymentSplitProblem(forP2Manual, 200, { "taxed:19": "250", "passthrough:0": "-50" }, "de")).not.toBeNull();
    expect(paymentSplitProblem(forP2Manual, 200, { "taxed:19": "200", "passthrough:0": "0" }, "de")).toBeNull();
  });
});
