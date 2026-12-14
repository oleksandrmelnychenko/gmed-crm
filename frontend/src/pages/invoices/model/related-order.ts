import type { InvoiceItem, OrderOption } from "./types";

export const RELATED_ORDER_OPTION_LIMIT = 50;

type RelatedOrderFields = Pick<
  InvoiceItem,
  "related_order_id" | "related_order_number" | "related_order_patient_id" | "related_order_patient_pid"
>;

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

export function relatedOrderLabel(order: Pick<OrderOption, "order_number" | "patient_pid"> | null): string {
  return order ? [order.order_number, order.patient_pid].filter(Boolean).join(" · ") : "";
}

export function relatedOrderOptions(chosen: OrderOption | null, results: OrderOption[]): OrderOption[] {
  const limited = results.filter((order) => Boolean(order.patient_id)).slice(0, RELATED_ORDER_OPTION_LIMIT);
  if (!chosen || limited.some((order) => order.id === chosen.id)) return limited;
  return [results.find((order) => order.id === chosen.id) ?? chosen, ...limited];
}
