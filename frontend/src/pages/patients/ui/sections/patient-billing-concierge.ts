import { cachedNumberFormat } from "@/lib/intl-cache";
import { roundCents } from "@/lib/money";

export type BillingConciergeService = {
  id: string;
  title: string;
  service_kind: string;
  order_id: string | null;
  order_number: string | null;
  service_date: string | null;
  currency: string;
  quantity: string;
  unit_price: string | null;
  sale_price_net: string | null;
  invoice_id: string | null;
  invoice_number: string | null;
  receipt_external_invoice_ids?: string[];
  receipt_invoice_id?: string | null;
  receipt_invoice_number?: string | null;
  billable: boolean;
};

export type ConciergeServiceState =
  | "selectable"
  | "no_price"
  | "in_draft"
  | "billed_by_receipt"
  | "receipt_selected"
  | "other_order"
  | "other_currency";

function amount(value: string | null | undefined): number {
  const parsed = Number(value);
  return Number.isFinite(parsed) ? parsed : 0;
}

export function hasSalePrice(service: BillingConciergeService): boolean {
  return amount(service.sale_price_net) > 0;
}

export function conciergeServiceState(
  service: BillingConciergeService,
  draft: { orderId: string; currency: string; selectedExpenseIds?: readonly string[] },
): ConciergeServiceState {
  if (service.receipt_invoice_id) return "billed_by_receipt";
  if (!hasSalePrice(service)) return "no_price";
  const selectedExpenseIdSet = draft.selectedExpenseIds ? new Set(draft.selectedExpenseIds) : null;
  if (selectedExpenseIdSet && (service.receipt_external_invoice_ids ?? []).some(id => selectedExpenseIdSet.has(id))) return "receipt_selected";
  if (service.invoice_id || !service.billable) return "in_draft";
  if (service.currency.toUpperCase() !== draft.currency.toUpperCase()) return "other_currency";
  if (service.order_id && draft.orderId && service.order_id !== draft.orderId) return "other_order";
  return "selectable";
}

export function conciergeLineAmounts(service: BillingConciergeService, vatRate: string | null | undefined) {
  const net = roundCents(amount(service.sale_price_net));
  const vat = roundCents(net * amount(vatRate) / 100);
  return { net, vat, gross: roundCents(net + vat) };
}

export function formatBillingQuantity(value: unknown): string {
  const numeric = typeof value === "number" ? value : Number(String(value ?? "").trim());
  if (!Number.isFinite(numeric)) return String(value ?? "");
  return cachedNumberFormat("de-DE", { maximumFractionDigits: 4 }).format(numeric);
}
