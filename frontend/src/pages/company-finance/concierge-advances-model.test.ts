import { describe, expect, it } from "vitest";

import { defaultAdvanceAccount, hasAdvanceFigures, validateAdvanceForm, type AdvanceForm } from "./concierge-advances-model";
import type { CompanyFinancialAccount } from "./types";

function account(patch: Partial<CompanyFinancialAccount>): CompanyFinancialAccount {
  return {
    id: "bank", name: "Bank", account_type: "bank", currency: "EUR", is_active: true, is_default: true,
    opening_balance_on: "2026-01-01", current_balance: "1000.00", ...patch,
  } as CompanyFinancialAccount;
}
const cash = account({ id: "cash", account_type: "cash", is_default: false, current_balance: "50.00" });
const form: AdvanceForm = {
  kind: "issue", conciergeId: "c1", accountId: "bank", amount: "500,00", effectiveOn: "2026-12-21", currency: null, held: null,
};
const today = "2026-12-21";

describe("concierge advances", () => {
  it("takes the cash box while it has money", () => {
    expect(defaultAdvanceAccount([account({}), cash])?.id).toBe("cash");
    expect(defaultAdvanceAccount([account({}), { ...cash, current_balance: "0.00" }])?.id).toBe("bank");
  });

  it("hides a balance whose every move was undone", () => {
    const zero = { issued: "0.00", returned: "0.00", spent: "0.00", pending: "0.00" };
    expect(hasAdvanceFigures(zero)).toBe(false);
    expect(hasAdvanceFigures({ ...zero, issued: "50.00", returned: "50.00" })).toBe(true);
    expect(hasAdvanceFigures({ ...zero, spent: "11.90" })).toBe(true);
  });

  it("names what is missing", () => {
    expect(validateAdvanceForm(form, [account({})], today)).toEqual([]);
    expect(validateAdvanceForm({ ...form, conciergeId: "", amount: "0", effectiveOn: "2026-12-22", accountId: "" }, [account({})], today))
      .toEqual(["concierge", "amount", "date", "account"]);
  });

  it("does not take back more than the concierge holds", () => {
    const back: AdvanceForm = { ...form, kind: "return", currency: "EUR", held: "81.00" };
    expect(validateAdvanceForm({ ...back, amount: "81" }, [account({})], today)).toEqual([]);
    expect(validateAdvanceForm({ ...back, amount: "81,01" }, [account({})], today)).toEqual(["held"]);
    expect(validateAdvanceForm({ ...back, amount: "10" }, [account({ currency: "USD" })], today)).toEqual(["account"]);
  });
});
