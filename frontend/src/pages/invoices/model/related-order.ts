import type { InvoiceItem, OrderOption } from "./types";

/** Orders offered at once; the search narrows the rest. */
export const RELATED_ORDER_OPTION_LIMIT = 50;

type RelatedOrderFields = Pick<
  InvoiceItem,
  "related_order_id" | "related_order_number" | "related_order_patient_id" | "related_order_patient_pid"
>;

/** «ORD-… · P-…» of the order a counterparty invoice names. */
export function relatedOrderLabel(invoice: RelatedOrderFields): string {
  return [invoice.related_order_number, invoice.related_order_patient_pid].filter(Boolean).join(" · ");
}

/**
 * The orders to choose from: the search results, with the linked order kept
 * on top when the results do not contain it (so the field can show it).
 * A request's order without a patient yet (`A-…`) has no economics to count
 * the invoice in and is not offered.
 */
export function relatedOrderOptions(invoice: RelatedOrderFields, results: OrderOption[]): OrderOption[] {
  const limited = results.filter((order) => Boolean(order.patient_id)).slice(0, RELATED_ORDER_OPTION_LIMIT);
  const linkedId = invoice.related_order_id;
  if (!linkedId || limited.some((order) => order.id === linkedId)) return limited;
  const found = results.find((order) => order.id === linkedId);
  return [
    found ?? {
      id: linkedId,
      order_number: invoice.related_order_number ?? "",
      patient_id: invoice.related_order_patient_id ?? "",
      patient_name: "",
      patient_pid: invoice.related_order_patient_pid ?? "",
    },
    ...limited,
  ];
}
