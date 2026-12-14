import { ApiRequestError } from "@/lib/api";

export function orderLoadErrorKey(error: unknown): string | null {
  if (!(error instanceof ApiRequestError)) return null;
  if (error.status === 403 && error.code === "order_draft") return "orders_error_draft";
  if (error.status === 403) return "orders_error_no_access";
  if (error.status === 404) return "orders_error_not_found";
  return null;
}

export type OrderDraftTarget = { href: string; labelKey: string };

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
