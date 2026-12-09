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
  /** Pass-through lines in `revenue_net` (QA T5-41). */
  passthrough_revenue_net?: string;
  revenue_gross: string;
  outstanding_gross: string;
};

export type OrderCounterpartyIncome = {
  revenue_net: string;
  revenue_vat: string;
  revenue_gross: string;
  /**
   * Pass-through lines (Durchlaufende Posten) in `revenue_net`: billed on at
   * cost, outside the margin (owner 2026-12-09, QA T5-41).
   */
  passthrough_revenue_net?: string;
  /** `revenue_net` without the pass-through lines: what the margin counts. */
  agency_revenue_net?: string;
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
  /** The pass-through part of `total`, outside the margin; `null` when none. */
  passthrough: string | null;
  rows: CounterpartyIncomeRow[];
};

function amount(value: unknown): number {
  const parsed = Number(value);
  return Number.isFinite(parsed) ? parsed : 0;
}

/** Net income from counterparties counted in the order's margin. */
export function counterpartyIncomeNet(income: OrderCounterpartyIncome | null | undefined): number {
  return amount(income?.agency_revenue_net ?? income?.revenue_net);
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
    passthrough: amount(income.passthrough_revenue_net) > 0
      ? formatMoney(income.passthrough_revenue_net, orderCurrency)
      : null,
    rows: income.invoices.map((invoice) => ({
      id: invoice.id,
      title: [invoice.invoice_number, invoice.recipient_name].filter(Boolean).join(" · ") || "—",
      amount: formatMoney(invoice.revenue_net, invoice.currency || orderCurrency),
      outsideTotals: !invoice.counted,
      href: `/invoices?invoice=${encodeURIComponent(invoice.id)}`,
    })),
  };
}
