import type { InvoiceItem, OrderOption } from "./types";

/** Orders offered at once; the search narrows the rest. */
export const RELATED_ORDER_OPTION_LIMIT = 50;

type RelatedOrderFields = Pick<
  InvoiceItem,
  "related_order_id" | "related_order_number" | "related_order_patient_id" | "related_order_patient_pid"
>;

/** The order a counterparty invoice names, as a picker option; `null` without a link. */
export function invoiceRelatedOrder(invoice: RelatedOrderFields): OrderOption | null {
  if (!invoice.related_order_id) return null;
  return {
    id: invoice.related_order_id,
    order_number: invoice.related_order_number ?? "",
    patient_id: invoice.related_order_patient_id ?? "",
    patient_name: "",
    patient_pid: invoice.related_order_patient_pid ?? "",
  };
}

/** «ORD-… · P-…» of a chosen order. */
export function relatedOrderLabel(order: Pick<OrderOption, "order_number" | "patient_pid"> | null): string {
  return order ? [order.order_number, order.patient_pid].filter(Boolean).join(" · ") : "";
}

/**
 * The orders to choose from: the search results, with the chosen order kept
 * on top when the results do not contain it (so the field can show it).
 * A request's order without a patient yet (`A-…`) has no economics to count
 * the invoice in and is not offered.
 */
export function relatedOrderOptions(chosen: OrderOption | null, results: OrderOption[]): OrderOption[] {
  const limited = results.filter((order) => Boolean(order.patient_id)).slice(0, RELATED_ORDER_OPTION_LIMIT);
  if (!chosen || limited.some((order) => order.id === chosen.id)) return limited;
  return [results.find((order) => order.id === chosen.id) ?? chosen, ...limited];
}
