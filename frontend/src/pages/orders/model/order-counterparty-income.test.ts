import { describe, expect, it } from "vitest";

import {
  counterpartyIncomeNet,
  counterpartyIncomeView,
  type OrderCounterpartyIncome,
} from "./order-counterparty-income";

const formatMoney = (value: unknown, currency: string) => `${Number(value).toFixed(2)} ${currency}`;

const income: OrderCounterpartyIncome = {
  revenue_net: "800",
  revenue_vat: "152",
  revenue_gross: "952",
  outstanding_gross: "952",
  invoices: [
    {
      id: "inv-1",
      invoice_number: "RE-2026-0042",
      status: "sent",
      recipient_name: "Universitätsklinikum Muster GmbH",
      currency: "EUR",
      counted: true,
      revenue_net: "800",
      revenue_gross: "952",
      outstanding_gross: "952",
    },
    {
      id: "inv 2",
      invoice_number: null,
      status: "paid",
      recipient_name: "Partner Inc.",
      currency: "USD",
      counted: false,
      revenue_net: "400",
      revenue_gross: "476",
      outstanding_gross: "0",
    },
  ],
};

describe("counterpartyIncomeView", () => {
  it("shows nothing without an issued counterparty invoice of the order", () => {
    expect(counterpartyIncomeView(null, formatMoney, "EUR")).toBeNull();
    expect(counterpartyIncomeView(undefined, formatMoney, "EUR")).toBeNull();
    expect(counterpartyIncomeView({ ...income, invoices: [] }, formatMoney, "EUR")).toBeNull();
  });

  it("lists the invoices with the counted total and marks another currency", () => {
    const view = counterpartyIncomeView(income, formatMoney, "EUR");
    expect(view?.revenueNet).toBe(800);
    expect(view?.total).toBe("800.00 EUR");
    expect(view?.passthrough).toBeNull();
    expect(view?.rows).toEqual([
      {
        id: "inv-1",
        title: "RE-2026-0042 · Universitätsklinikum Muster GmbH",
        amount: "800.00 EUR",
        outsideTotals: false,
        href: "/invoices?invoice=inv-1",
      },
      {
        id: "inv 2",
        title: "Partner Inc.",
        amount: "400.00 USD",
        outsideTotals: true,
        href: "/invoices?invoice=inv%202",
      },
    ]);
  });
});

describe("counterpartyIncomeNet", () => {
  it("is zero when the block is absent or broken", () => {
    expect(counterpartyIncomeNet(null)).toBe(0);
    expect(counterpartyIncomeNet({ ...income, revenue_net: "n/a" })).toBe(0);
    expect(counterpartyIncomeNet(income)).toBe(800);
  });

  it("leaves the pass-through lines out of the margin (QA T5-41)", () => {
    const withHotel = { ...income, revenue_net: "390", passthrough_revenue_net: "200", agency_revenue_net: "190" };
    expect(counterpartyIncomeNet(withHotel)).toBe(190);
    const view = counterpartyIncomeView(withHotel, formatMoney, "EUR");
    expect(view?.total).toBe("390.00 EUR");
    expect(view?.passthrough).toBe("200.00 EUR");
  });
});
