import { invoiceListAmounts, type InvoiceListAmounts } from "@/pages/invoices/model/invoice-amounts";

import type { InvoiceItem } from "./detail-tab-types";

export function patientInvoiceAmounts(invoice: InvoiceItem): InvoiceListAmounts {
  return invoiceListAmounts({
    total_gross: invoice.total_gross,
    credited_amount: invoice.credited_amount,
    adjusted_total_gross: invoice.adjusted_total_gross,
    paid_amount: invoice.paid_amount,
    prepayment_applied_amount: invoice.prepayment_applied_amount,
    balance_due: invoice.balance_due,
    credit_balance: invoice.credit_balance,
  });
}
