import { toCents } from "@/lib/money";

import type { InvoiceItem, InvoicePaymentTransaction } from "./types";

function amount(value: unknown): number {
  const parsed = Number(value ?? 0);
  return Number.isFinite(parsed) ? parsed : 0;
}

function cents(value: number): number {
  return toCents(value) / 100;
}

export type InvoiceListAmounts = {
  total: number;
  issuedTotal: number;
  credited: number;
  settled: number;
  cash: number;
  prepayment: number;
  balance: number;
  credit: number;
};

export function invoiceListAmounts(
  row: Pick<
    InvoiceItem,
    | "total_gross"
    | "credited_amount"
    | "adjusted_total_gross"
    | "paid_amount"
    | "prepayment_applied_amount"
    | "balance_due"
    | "credit_balance"
  >,
): InvoiceListAmounts {
  const issuedTotal = amount(row.total_gross);
  const credited = amount(row.credited_amount);
  const total =
    row.adjusted_total_gross == null
      ? cents(Math.max(issuedTotal - credited, 0))
      : amount(row.adjusted_total_gross);
  const cash = amount(row.paid_amount);
  const prepayment = amount(row.prepayment_applied_amount);
  return {
    total,
    issuedTotal,
    credited,
    settled: cents(cash + prepayment),
    cash,
    prepayment,
    balance: amount(row.balance_due),
    credit: amount(row.credit_balance),
  };
}

export function paymentCorrectionLimit(
  invoice: Pick<
    InvoiceItem,
    "total_gross" | "credited_amount" | "adjusted_total_gross" | "paid_amount" | "prepayment_applied_amount"
  >,
  payment: Pick<InvoicePaymentTransaction, "amount_gross">,
): number {
  const { total, cash, prepayment } = invoiceListAmounts({
    ...invoice,
    balance_due: 0,
    credit_balance: 0,
  });
  const otherCash = cash - amount(payment.amount_gross);
  return cents(Math.max(total - prepayment - otherCash, 0));
}

export function creditNoteReleases(
  invoice: Pick<
    InvoiceItem,
    | "total_gross"
    | "credited_amount"
    | "adjusted_total_gross"
    | "prepayment_applied_amount"
    | "supplier_cost_allocated_gross"
  >,
  creditGross: number,
  creditedSupplierCost = 0,
): { prepayment: number; supplierCost: number } {
  if (!Number.isFinite(creditGross) || creditGross <= 0) {
    return { prepayment: 0, supplierCost: 0 };
  }
  const { total, prepayment } = invoiceListAmounts({
    ...invoice,
    paid_amount: 0,
    balance_due: 0,
    credit_balance: 0,
  });
  const remaining = Math.max(total - creditGross, 0);
  const supplierCost = amount(invoice.supplier_cost_allocated_gross);
  const onLines = Math.min(creditedSupplierCost, supplierCost);
  return {
    prepayment: cents(Math.max(prepayment - remaining, 0)),
    supplierCost: cents(onLines + Math.max(supplierCost - onLines - remaining, 0)),
  };
}
