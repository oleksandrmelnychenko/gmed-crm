export type ConciergeBillingQueueItem = {
  id: string;
  patient_id: string;
  patient_pid: string | null;
  patient_name: string;
  order_id: string | null;
  order_number: string | null;
  title: string;
  service_kind: string;
  status: string;
  service_date: string | null;
  completed_at: string | null;
  quantity: string;
  unit_price: string | null;
  sale_price: string | null;
  currency: string;
  draft_invoice_id?: string | null;
  receipt_invoice_id?: string | null;
  receipt_invoice_number?: string | null;
};

export type ConciergeQueueAction =
  | { kind: "set_price"; href: string }
  | { kind: "open_draft"; href: string }
  | { kind: "billed_by_receipt"; href: string; invoiceNumber: string | null }
  | { kind: "bill"; href: string };

export function conciergeQueueAction(item: ConciergeBillingQueueItem): ConciergeQueueAction {
  if (item.receipt_invoice_id) {
    return {
      kind: "billed_by_receipt",
      href: `/invoices?invoice=${encodeURIComponent(item.receipt_invoice_id)}`,
      invoiceNumber: item.receipt_invoice_number ?? null,
    };
  }
  if (item.sale_price === null) return { kind: "set_price", href: conciergeServiceHref(item.id) };
  if (item.draft_invoice_id) {
    return { kind: "open_draft", href: `/invoices?invoice=${encodeURIComponent(item.draft_invoice_id)}` };
  }
  return { kind: "bill", href: patientBillingHref(item.patient_id) };
}

export function conciergeServiceHref(serviceId: string): string {
  return `/services?service=${encodeURIComponent(serviceId)}`;
}

export type ConciergeBillingQueue = {
  items: ConciergeBillingQueueItem[];
  total: number;
  truncated: boolean;
};

const QUEUE_ROLES = new Set(["billing", "ceo", "ceo_assistant", "patient_manager"]);

export function canReadConciergeBillingQueue(role: string | null | undefined): boolean {
  return Boolean(role && QUEUE_ROLES.has(role));
}

export function patientLabel(item: Pick<ConciergeBillingQueueItem, "patient_name" | "patient_pid">): string {
  const name = item.patient_name.trim();
  if (name && item.patient_pid) return `${name} · ${item.patient_pid}`;
  return name || item.patient_pid || "—";
}

export type ConciergeQueuePatientOption = { id: string; label: string };

export function conciergeQueuePatients(items: ConciergeBillingQueueItem[]): ConciergeQueuePatientOption[] {
  const byId = new Map<string, string>();
  for (const item of items) {
    if (!byId.has(item.patient_id)) byId.set(item.patient_id, patientLabel(item));
  }
  return [...byId.entries()]
    .map(([id, label]) => ({ id, label }))
    .sort((left, right) => left.label.localeCompare(right.label, "de"));
}

export function mergeConciergeQueuePatients(
  base: readonly ConciergeQueuePatientOption[],
  extra: readonly ConciergeQueuePatientOption[],
): ConciergeQueuePatientOption[] {
  const byId = new Map<string, string>();
  for (const option of base) byId.set(option.id, option.label);
  for (const option of extra) {
    if (!byId.has(option.id)) byId.set(option.id, option.label);
  }
  return [...byId.entries()]
    .map(([id, label]) => ({ id, label }))
    .sort((left, right) => left.label.localeCompare(right.label, "de"));
}

export function filterConciergeQueue(items: ConciergeBillingQueueItem[], patientId: string): ConciergeBillingQueueItem[] {
  return patientId ? items.filter((item) => item.patient_id === patientId) : items;
}

export function patientBillingHref(patientId: string): string {
  return `/patients/${encodeURIComponent(patientId)}?tab=billing`;
}

export function conciergeQueueBadge(count: number): string | null {
  if (!Number.isFinite(count) || count <= 0) return null;
  return count > 99 ? "99+" : String(Math.floor(count));
}
