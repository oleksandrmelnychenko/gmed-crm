/**
 * Issued invoices to clinics and other counterparties that name the order
 * (owner 2026-12-07). They are not the patient's invoices: the amount is in
 * the order's margin and nowhere in the patient figures. Sent only to the
 * roles that see the margin.
 */
export type OrderCounterpartyIncomeInvoice = {
  id: string;
  invoice_number: string | null;
  status: string;
  recipient_name: string | null;
  currency: string;
  /** Same currency as the order: counted in the margin. */
  counted: boolean;
  revenue_net: string;
  revenue_gross: string;
  outstanding_gross: string;
};

export type OrderCounterpartyIncome = {
  revenue_net: string;
  revenue_vat: string;
  revenue_gross: string;
  outstanding_gross: string;
  invoices: OrderCounterpartyIncomeInvoice[];
};

export type CounterpartyIncomeRow = {
  id: string;
  title: string;
  amount: string;
  outsideTotals: boolean;
  /** The invoice on the invoices page. */
  href: string;
};

export type CounterpartyIncomeView = {
  /** Net income counted in the margin. */
  revenueNet: number;
  total: string;
  rows: CounterpartyIncomeRow[];
};

function amount(value: unknown): number {
  const parsed = Number(value);
  return Number.isFinite(parsed) ? parsed : 0;
}

/** Net income from counterparties counted in the order's margin. */
export function counterpartyIncomeNet(income: OrderCounterpartyIncome | null | undefined): number {
  return amount(income?.revenue_net);
}

/**
 * The view of the order's income from counterparties, or `null` when no
 * issued counterparty invoice names the order (nothing to show).
 */
export function counterpartyIncomeView(
  income: OrderCounterpartyIncome | null | undefined,
  formatMoney: (value: unknown, currency: string) => string,
  orderCurrency: string,
): CounterpartyIncomeView | null {
  if (!income || income.invoices.length === 0) return null;
  return {
    revenueNet: counterpartyIncomeNet(income),
    total: formatMoney(income.revenue_net, orderCurrency),
    rows: income.invoices.map((invoice) => ({
      id: invoice.id,
      title: [invoice.invoice_number, invoice.recipient_name].filter(Boolean).join(" · ") || "—",
      amount: formatMoney(invoice.revenue_net, invoice.currency || orderCurrency),
      outsideTotals: !invoice.counted,
      href: `/invoices?invoice=${encodeURIComponent(invoice.id)}`,
    })),
  };
}
