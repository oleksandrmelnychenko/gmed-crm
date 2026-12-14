import { apiFetch } from "@/lib/api";

import {
  normalizeOrderCancellationSummary,
  type OrderCancellationSummary,
} from "../model/order-cancellation";

export async function fetchOrderCancellationPreview(
  orderId: string,
): Promise<OrderCancellationSummary> {
  return normalizeOrderCancellationSummary(
    await apiFetch<unknown>(`/orders/${orderId}/cancellation-preview`),
  );
}

export async function cancelOrder(
  orderId: string,
  reason: string,
): Promise<OrderCancellationSummary> {
  const response = await apiFetch<{ cancellation?: unknown }>(`/orders/${orderId}/status`, {
    method: "POST",
    body: JSON.stringify({ status: "cancelled", reason }),
  });
  return normalizeOrderCancellationSummary(response?.cancellation);
}
