export type OrderCounterpartyIncomeInvoice = {
  id: string;
  invoice_number: string | null;
  status: string;
  recipient_name: string | null;
  currency: string;
  counted: boolean;
  revenue_net: string;
  passthrough_revenue_net?: string;
  revenue_gross: string;
  outstanding_gross: string;
};

export type OrderCounterpartyIncome = {
  revenue_net: string;
  revenue_vat: string;
  revenue_gross: string;
  passthrough_revenue_net?: string;
  agency_revenue_net?: string;
  outstanding_gross: string;
  invoices: OrderCounterpartyIncomeInvoice[];
};

export type CounterpartyIncomeRow = {
  id: string;
  title: string;
  amount: string;
  outsideTotals: boolean;
  href: string;
};

export type CounterpartyIncomeView = {
  revenueNet: number;
  total: string;
  passthrough: string | null;
  rows: CounterpartyIncomeRow[];
};

function amount(value: unknown): number {
  const parsed = Number(value);
  return Number.isFinite(parsed) ? parsed : 0;
}

export function counterpartyIncomeNet(income: OrderCounterpartyIncome | null | undefined): number {
  return amount(income?.agency_revenue_net ?? income?.revenue_net);
}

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
