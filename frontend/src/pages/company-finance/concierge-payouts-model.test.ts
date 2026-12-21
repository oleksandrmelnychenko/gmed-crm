import { describe, expect, it } from "vitest";

import {
  defaultPayoutAccount,
  payoutAccounts,
  payoutEarliestDate,
  payoutSelectedTotal,
  validatePayoutForm,
  type ConciergePayoutOpenGroup,
} from "./concierge-payouts-model";
import type { CompanyFinancialAccount } from "./types";

function account(overrides: Partial<CompanyFinancialAccount>): CompanyFinancialAccount {
  return {
    id: "bank",
    name: "Hauptkonto",
    account_type: "bank",
    currency: "EUR",
    iban: null,
    opening_balance: "0.00",
    opening_balance_on: "2026-01-01",
    movement_balance: "0.00",
    adjustment_balance: "0.00",
    transfer_balance: "0.00",
    current_balance: "0.00",
    movement_count: 0,
    transfer_count: 0,
    latest_movement_on: null,
    is_default: false,
    is_active: true,
    created_at: "",
    updated_at: "",
    ...overrides,
  };
}

const group: ConciergePayoutOpenGroup = {
  concierge_user_id: "c1",
  concierge_name: "Concierge",
  currency: "EUR",
  total: "30.30",
  items: [
    { expense_id: "a", vendor_name: "Apotheke", expense_date: "2026-12-10", amount_gross: "0.10", patient_name: null, order_number: null },
    { expense_id: "b", vendor_name: "Taxi", expense_date: "2026-12-14", amount_gross: "0.20", patient_name: null, order_number: null },
    { expense_id: "c", vendor_name: "Hemd", expense_date: "2026-12-12", amount_gross: "30.00", patient_name: null, order_number: null },
  ],
};

describe("concierge payouts model", () => {
  it("adds the ticked receipts in cents", () => {
    expect(payoutSelectedTotal(group, new Set(["a", "b"]))).toBe("0.30");
    expect(payoutSelectedTotal(group, new Set(["a", "b", "c"]))).toBe("30.30");
    expect(payoutSelectedTotal(group, new Set())).toBe("0.00");
  });

  it("dates the payout no earlier than the latest ticked receipt", () => {
    expect(payoutEarliestDate(group, new Set(["a", "c"]))).toBe("2026-12-12");
    expect(payoutEarliestDate(group, new Set(["a", "b", "c"]))).toBe("2026-12-14");
  });

  it("offers active accounts of the currency opened by the payout day", () => {
    const accounts = [
      account({ id: "eur" }),
      account({ id: "usd", currency: "USD" }),
      account({ id: "closed", is_active: false }),
      account({ id: "late", opening_balance_on: "2026-12-20" }),
    ];
    expect(payoutAccounts(accounts, "eur", "2026-12-15").map((item) => item.id)).toEqual(["eur"]);
    expect(payoutAccounts(accounts, "EUR", "2026-12-21").map((item) => item.id)).toEqual(["eur", "late"]);
  });

  it("prefers the default bank account", () => {
    expect(defaultPayoutAccount([
      account({ id: "cash", account_type: "cash", is_default: true }),
      account({ id: "bank" }),
    ])?.id).toBe("bank");
    expect(defaultPayoutAccount([])).toBeNull();
  });

  it("names what is missing in the payout form", () => {
    const accounts = [account({ id: "eur" })];
    expect(validatePayoutForm(group, new Set(["a"]), "2026-12-15", "eur", accounts, "2026-12-21")).toEqual([]);
    expect(validatePayoutForm(group, new Set(), "2026-12-15", "eur", accounts, "2026-12-21")).toEqual(["receipts"]);
    expect(validatePayoutForm(group, new Set(["b"]), "2026-12-13", "eur", accounts, "2026-12-21")).toEqual(["date"]);
    expect(validatePayoutForm(group, new Set(["a"]), "2026-12-22", "eur", accounts, "2026-12-21")).toEqual(["date"]);
    expect(validatePayoutForm(group, new Set(["a"]), "2026-12-15", "", accounts, "2026-12-21")).toEqual(["account"]);
  });
});
