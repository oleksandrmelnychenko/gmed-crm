import { isInvoiceReleased } from "@/pages/invoices/model/invoice-model";
import type { InvoiceItem } from "@/pages/invoices/model/types";

import type { OrderEconomics } from "./types";

export type OrderInvoiceStripFigures = {
  billedGross: number;
  openGross: number;
  collectedGross: number;
};

function amount(value: string | null | undefined): number {
  const number = Number(value ?? 0);
  return Number.isFinite(number) ? number : 0;
}

export function orderInvoiceStripFigures(
  actual:
    | Pick<
        OrderEconomics["actual"],
        | "billed_to_patient_gross"
        | "recognized_revenue_gross"
        | "patient_open_gross"
        | "invoice_outstanding_gross"
        | "patient_cash_collected_gross"
      >
    | null
    | undefined,
): OrderInvoiceStripFigures | null {
  if (!actual) return null;
  return {
    billedGross: amount(actual.billed_to_patient_gross ?? actual.recognized_revenue_gross),
    openGross: amount(actual.patient_open_gross ?? actual.invoice_outstanding_gross),
    collectedGross: amount(actual.patient_cash_collected_gross),
  };
}

export function isOwnOrderInvoice(invoice: Pick<InvoiceItem, "order_id">, orderId: string): boolean {
  return invoice.order_id === orderId;
}

export function orderInvoiceDrafts(
  invoices: ReadonlyArray<Pick<InvoiceItem, "order_id" | "status" | "released_at" | "total_gross">>,
  orderId: string,
): { count: number; gross: number } {
  let count = 0;
  let gross = 0;
  for (const invoice of invoices) {
    if (!isOwnOrderInvoice(invoice, orderId)) continue;
    if (invoice.status !== "draft" || isInvoiceReleased(invoice)) continue;
    count += 1;
    gross += amount(invoice.total_gross == null ? null : String(invoice.total_gross));
  }
  return { count, gross };
}
