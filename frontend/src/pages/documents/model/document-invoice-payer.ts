import type { StatusTone } from "@/components/record-workspace/primitives/status-tones";
import type { Lang } from "@/lib/i18n";

/** Who paid the incoming invoice this file is the original of. */
export type DocumentInvoicePayer = "gmed" | "gmed_partial" | "patient" | "unpaid" | "cancelled";

type WithInvoicePayer = {
  invoice_paid_by?: DocumentInvoicePayer | null;
  previous_versions?: WithInvoicePayer[];
};

const LABELS: Record<DocumentInvoicePayer, { de: string; ru: string; tone: StatusTone }> = {
  gmed: { de: "GMED", ru: "GMED", tone: "success" },
  gmed_partial: { de: "GMED, teilweise", ru: "GMED, частично", tone: "success" },
  patient: { de: "Patient", ru: "Пациент", tone: "info" },
  unpaid: { de: "Unbezahlt", ru: "Не оплачен", tone: "neutral" },
  cancelled: { de: "Rechnung storniert", ru: "Счёт отменён", tone: "neutral" },
};

export function invoicePayerColumnLabel(lang: Lang) {
  return lang === "de" ? "Bezahlt von" : "Кто оплатил";
}

export function invoicePayerLabel(payer: DocumentInvoicePayer | null | undefined, lang: Lang) {
  const entry = payer ? LABELS[payer] : undefined;
  return entry ? entry[lang === "de" ? "de" : "ru"] : "";
}

export function invoicePayerTone(payer: DocumentInvoicePayer): StatusTone {
  return LABELS[payer]?.tone ?? "neutral";
}

export function hasInvoicePayer(documents: readonly WithInvoicePayer[]) {
  return documents.some((document) => Boolean(document.invoice_paid_by));
}
