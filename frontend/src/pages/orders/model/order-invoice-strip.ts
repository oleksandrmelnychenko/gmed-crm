import { isInvoiceReleased } from "@/pages/invoices/model/invoice-model";
import type { InvoiceItem } from "@/pages/invoices/model/types";

import type { OrderEconomics } from "./types";

/**
 * The money of the order's «Счета пациенту» strip (QA 2026-12-08, T2-03 =
 * T4-04 = T7-12): the order economics' own figures, so «Выставлено» is the
 * «Выставлено пациенту» of the economics card. The invoices listed can't
 * give it: an advance counts once next to the invoice it is applied to, and
 * a patient invoice without an order counts only with its lines of this order.
 */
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
    // The fallbacks of the economics card («Выставлено пациенту», «Осталось получить»).
    billedGross: amount(actual.billed_to_patient_gross ?? actual.recognized_revenue_gross),
    openGross: amount(actual.patient_open_gross ?? actual.invoice_outstanding_gross),
    collectedGross: amount(actual.patient_cash_collected_gross),
  };
}

/**
 * An invoice of the order itself; a patient invoice without an order that
 * bills lines of it is listed too (server `order_lines=true`) but belongs
 * to the patient's billing and is only shown here.
 */
export function isOwnOrderInvoice(invoice: Pick<InvoiceItem, "order_id">, orderId: string): boolean {
  return invoice.order_id === orderId;
}

/** The order's own unreleased drafts: their count and gross. */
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
