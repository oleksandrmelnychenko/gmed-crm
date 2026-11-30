import { ApiRequestError } from "@/lib/api";

/**
 * The translated state of an order that cannot be opened: a Patient Manager
 * who is not assigned to the patient gets 403 "Insufficient permissions" from
 * the server (QA 2026-10-11 C-14), which must not reach the UI in English.
 * Returns a `uiText` key, or `null` when the error has its own text.
 */
export function orderLoadErrorKey(error: unknown): string | null {
  if (!(error instanceof ApiRequestError)) return null;
  if (error.status === 403 && error.code === "order_draft") return "orders_error_draft";
  if (error.status === 403) return "orders_error_no_access";
  if (error.status === 404) return "orders_error_not_found";
  return null;
}

export type OrderDraftTarget = { href: string; labelKey: string };

/**
 * Where a wizard draft opened by `/orders/:id` continues (route crawl
 * 2026-11-30): the request wizard of its lead, or the patient's orders where
 * the order wizard opens the draft. `null` for every other error.
 */
export function orderDraftTarget(error: unknown): OrderDraftTarget | null {
  if (!(error instanceof ApiRequestError) || error.status !== 403) return null;
  if (error.code !== "order_draft") return null;
  const leadId = typeof error.body?.lead_id === "string" ? error.body.lead_id : "";
  if (leadId) {
    return {
      href: `/leads?lead=${encodeURIComponent(leadId)}`,
      labelKey: "orders_error_draft_open_lead",
    };
  }
  const patientId = typeof error.body?.patient_id === "string" ? error.body.patient_id : "";
  if (patientId) {
    return {
      href: `/patients/${encodeURIComponent(patientId)}?tab=orders`,
      labelKey: "orders_error_draft_open_patient",
    };
  }
  return null;
}
