import { apiFetch } from "@/lib/api";

import type { InvoiceDraftLine, OrderBasket } from "../model/order-basket";
import { basketInvoiceSelection } from "../model/order-basket";

type JsonPayload = Record<string, unknown>;

export function fetchOrderBasket(orderId: string) {
  return apiFetch<OrderBasket>(`/orders/${encodeURIComponent(orderId)}/basket`, { forceFresh: true });
}

export function addOrderBasketItem(orderId: string, payload: JsonPayload) {
  return apiFetch<{ id: string; external_invoice_id?: string | null }>(
    `/orders/${encodeURIComponent(orderId)}/basket`,
    { method: "POST", body: JSON.stringify(payload) },
  );
}

export function updateOrderBasketItem(orderId: string, itemId: string, payload: JsonPayload) {
  return apiFetch<{ id: string }>(
    `/orders/${encodeURIComponent(orderId)}/basket/${encodeURIComponent(itemId)}`,
    { method: "PATCH", body: JSON.stringify(payload) },
  );
}

export function removeOrderBasketItem(orderId: string, itemId: string, reason: string) {
  return apiFetch<{ id: string }>(
    `/orders/${encodeURIComponent(orderId)}/basket/${encodeURIComponent(itemId)}`,
    { method: "DELETE", body: JSON.stringify({ reason }) },
  );
}

export function splitOrderBasketItem(
  orderId: string,
  itemId: string,
  quantity: string,
  remainder: "open" | "not_billable",
) {
  return apiFetch<{ id: string; remainder_id: string | null }>(
    `/orders/${encodeURIComponent(orderId)}/basket/${encodeURIComponent(itemId)}/split`,
    { method: "POST", body: JSON.stringify({ quantity, remainder }) },
  );
}

export async function splitOrderBasketItemsSequentially(
  orderId: string,
  splits: readonly { orderLeistungId: string; quantity: string; remainder: "open" | "not_billable" }[],
  onSplitApplied?: () => void,
) {
  await splits.reduce<Promise<void>>(
    (chain, split) =>
      chain.then(async () => {
        await splitOrderBasketItem(orderId, split.orderLeistungId, split.quantity, split.remainder);
        onSplitApplied?.();
      }),
    Promise.resolve(),
  );
}

export function uploadOutlayDocument(file: File, patientId: string, orderId: string, title: string, paidOn: string) {
  const body = new FormData();
  body.set("file", file);
  body.set("invoice_scope", "patient_order");
  body.set("patient_id", patientId);
  body.set("order_id", orderId);
  body.set("auto_name", title.trim() || file.name);
  if (paidOn) body.set("document_date", paidOn);
  return apiFetch<{ id: string }>("/invoices/import-document", { method: "POST", body, timeoutMs: 120_000 });
}

export type BasketDocument = {
  id: string;
  name: string | null;
  file_name: string | null;
  mime_type: string | null;
  document_date: string | null;
  created_at: string;
  on_order: boolean;
  in_use: boolean;
  in_use_invoice_number: string | null;
};

export function fetchBasketDocuments(orderId: string, signal?: AbortSignal) {
  return apiFetch<{ items: BasketDocument[] }>(
    `/orders/${encodeURIComponent(orderId)}/basket/documents`,
    { forceFresh: true, signal },
  );
}

export function fetchOrderQuotes(orderId: string) {
  return apiFetch<Array<{ id: string; status: string; created_at?: string | null }>>(
    `/quotes?order_id=${encodeURIComponent(orderId)}`,
    { forceFresh: true },
  );
}

export function createOrderEstimate(orderId: string) {
  return apiFetch<{ id: string }>(`/orders/${encodeURIComponent(orderId)}/quotes`, {
    method: "POST",
    body: JSON.stringify({}),
  });
}

export function fetchQuoteLines(quoteId: string) {
  return apiFetch<{
    line_items?: Array<{ source_order_leistung_id?: string | null; discount_percent?: string | number | null }>;
  }>(
    `/quotes/${encodeURIComponent(quoteId)}`,
    { forceFresh: true },
  );
}

export async function createBasketInvoice({
  requestId,
  patientId,
  orderId,
  quoteId,
  currency,
  invoiceType,
  lines,
}: {
  requestId: string;
  patientId: string;
  orderId: string;
  quoteId: string;
  currency: string;
  invoiceType: "interim" | "final";
  lines: readonly InvoiceDraftLine[];
}) {
  const quote = await fetchQuoteLines(quoteId);
  const selection = basketInvoiceSelection(lines, quote.line_items ?? []);
  return apiFetch<{ id: string; invoice_number?: string | null }>(
    `/patients/${encodeURIComponent(patientId)}/billing-invoices`,
    {
      method: "POST",
      body: JSON.stringify({
        request_id: requestId,
        order_id: orderId,
        quote_id: quoteId,
        currency,
        invoice_type: invoiceType,
        line_items: selection.line_items,
        external_invoice_ids: [],
        order_services: selection.order_services,
        concierge_service_ids: selection.concierge_service_ids,
      }),
    },
  );
}
