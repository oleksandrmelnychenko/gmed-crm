import { describe, expect, it } from "vitest";

import { orderLineFormula } from "./order-line-formula";

// Intl puts a no-break space before the euro sign.
const plain = (value: { formula: string; total: string }) => ({
  formula: value.formula.replace(/\s/g, " "),
  total: value.total.replace(/\s/g, " "),
});

describe("orderLineFormula (QA T1-10, T2-20)", () => {
  it("shows the discount, the net amount and the VAT before the gross amount", () => {
    // Before: «3 × 95,00 € = 305,24 €».
    const line = {
      quantity: "3",
      unit_price: "95.00",
      discount_percent: "10",
      vat_rate: "19.00",
      line_net: "256.50",
      line_gross: "305.24",
    };
    expect(plain(orderLineFormula(line, "EUR", "ru"))).toEqual({
      formula: "3 × 95,00 € − 10 % = 256,50 € нетто + НДС 19 % =",
      total: "305,24 €",
    });
    expect(plain(orderLineFormula(line, "EUR", "de")).formula).toBe(
      "3 × 95,00 € − 10 % = 256,50 € netto + MwSt. 19 % =",
    );
  });

  it("writes quantities with the German comma and ends a line without VAT with its amount", () => {
    expect(
      plain(
        orderLineFormula(
          { quantity: "1.5000", unit_price: "133.33", discount_percent: "12.5", vat_rate: "0", line_net: "175.00", line_gross: "175.00" },
          "EUR",
          "ru",
        ),
      ),
    ).toEqual({ formula: "1,5 × 133,33 € − 12,5 % =", total: "175,00 €" });
    expect(
      plain(
        orderLineFormula(
          { quantity: 2, unit_price: "95", discount_percent: null, vat_rate: "19", line_net: "190", line_gross: "226.10" },
          "EUR",
          "de",
        ),
      ),
    ).toEqual({ formula: "2 × 95,00 € = 190,00 € netto + MwSt. 19 % =", total: "226,10 €" });
  });
});
