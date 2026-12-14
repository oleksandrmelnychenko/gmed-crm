export type BasketBillingQueueItem = {
  order_id: string;
  order_number: string;
  order_status: string;
  patient_id: string;
  patient_pid: string | null;
  patient_name: string;
  currency: string;
  open_items: number;
  outlay_items: number;
  services_gross: string;
  outlays_gross: string;
  total_gross: string;
  first_day: string | null;
  last_day: string | null;
};

export type BasketBillingQueue = {
  items: BasketBillingQueueItem[];
  total: number;
  truncated: boolean;
};

const QUEUE_ROLES = new Set(["billing", "ceo", "ceo_assistant", "patient_manager"]);

export function canReadBasketBillingQueue(role: string | null | undefined): boolean {
  return Boolean(role && QUEUE_ROLES.has(role));
}

export function orderBasketHref(orderId: string): string {
  return `/orders/${encodeURIComponent(orderId)}?section=commercial&sub=basket`;
}

export function patientBillingHref(patientId: string): string {
  return `/patients/${encodeURIComponent(patientId)}?tab=billing`;
}

export function basketQueuePatientLabel(item: Pick<BasketBillingQueueItem, "patient_name" | "patient_pid">): string {
  const name = item.patient_name.trim();
  if (name && item.patient_pid) return `${name} · ${item.patient_pid}`;
  return name || item.patient_pid || "—";
}

export function basketQueuePeriod(
  item: Pick<BasketBillingQueueItem, "first_day" | "last_day">,
  format: (day: string) => string,
): string {
  const first = item.first_day ? format(item.first_day) : "";
  const last = item.last_day ? format(item.last_day) : "";
  if (first && last && first !== last) return `${first} – ${last}`;
  return first || last || "—";
}
