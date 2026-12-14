import { formatAppDate } from "@/lib/app-time-zone";

export type DocumentValidityStatus = "valid" | "expiring" | "expired";

export type DocumentValidity = {
  valid_until?: string | null;
  validity_status?: DocumentValidityStatus | null;
  validity_days_left?: number | null;
  status?: string | null;
  is_latest_version?: boolean | null;
  generated_template_id?: string | null;
  signed_at?: string | null;
};

export type DocumentValidityFilter = "" | "attention" | "expired" | "expiring";

type Tx = (ru: string, de: string) => string;

function isSignedCostEstimate(document: DocumentValidity): boolean {
  return document.generated_template_id === "order_cost_estimate" && Boolean(document.signed_at);
}

export function validityStatusText(document: DocumentValidity, tx: Tx): string | null {
  if (!document.valid_until || !document.validity_status || isSignedCostEstimate(document)) return null;
  if (document.validity_status === "expired") return tx("Просрочен", "Abgelaufen");
  if (document.validity_status === "expiring") {
    const days = Math.max(0, document.validity_days_left ?? 0);
    if (days === 0) return tx("Истекает сегодня", "Läuft heute ab");
    return tx(`Истекает через ${days} дн.`, days === 1 ? "Läuft in 1 Tag ab" : `Läuft in ${days} Tagen ab`);
  }
  return tx("Действует", "Gültig");
}

export function validUntilText(document: DocumentValidity, tx: Tx): string | null {
  if (!document.valid_until) return null;
  const date = formatAppDate(document.valid_until);
  return date ? tx(`Действует до ${date}`, `Gültig bis ${date}`) : null;
}

export function needsValidityAttention(document: DocumentValidity): boolean {
  return Boolean(document.valid_until)
    && !isSignedCostEstimate(document)
    && (document.validity_status === "expiring" || document.validity_status === "expired")
    && document.is_latest_version !== false
    && document.status !== "archived";
}

export type ValidityRenewalKind = "extend_quote" | "new_version" | "upload_new";

export function validityRenewalKind(
  document: DocumentValidity & { generated_template_id?: string | null; order_id?: string | null },
): ValidityRenewalKind | null {
  if (!needsValidityAttention(document)) return null;
  if (document.generated_template_id === "order_cost_estimate" && document.order_id) return "extend_quote";
  if (document.generated_template_id) return "new_version";
  return "upload_new";
}

export const DEFAULT_QUOTE_VALIDITY_DAYS = 30;

export function countValidityAttention(documents: ReadonlyArray<DocumentValidity>): number {
  return documents.filter(needsValidityAttention).length;
}

export function matchesValidityFilter(document: DocumentValidity, filter: DocumentValidityFilter): boolean {
  if (!filter) return true;
  if (!needsValidityAttention(document)) return false;
  return filter === "attention" || document.validity_status === filter;
}

export function parseValidityFilter(value: string | null | undefined): DocumentValidityFilter {
  return value === "attention" || value === "expired" || value === "expiring" ? value : "";
}
