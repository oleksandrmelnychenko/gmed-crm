import { createContext } from "react";
import { CircleAlert, Clock3, FileCheck2, FileSignature } from "lucide-react";
import { isSignaturePending } from "../data/document-signature-api";
import type { SignatureSummary } from "../data/use-signature-summary";

const SIGNATURE_STATUS_TEXT: Record<string, [string, string]> = {
  submitting: ["Отправка приглашений", "Einladungen werden versendet"],
  submission_unknown: ["Проверяем отправку", "Versand wird geprüft"],
  pending: ["Ожидание подписей", "Unterschriften ausstehend"],
  completed: ["Подписано", "Unterzeichnet"],
  needs_review: ["Требует проверки", "Prüfung erforderlich"],
  declined: ["Подписание отклонено", "Unterschrift abgelehnt"],
  withdrawn: ["Запрос отозван", "Anfrage zurückgezogen"],
  expired: ["Срок запроса истёк", "Anfrage abgelaufen"],
  error: ["Ошибка подписания", "Signatur fehlgeschlagen"],
};

export const OutdatedSignatureDocuments = createContext<readonly string[]>([]);

const INFORMATIONAL_TEMPLATES = ["privacy_information", "cost_estimate"];

export function isInformationalDocument(document: { generated_template_id?: string | null }): boolean {
  return INFORMATIONAL_TEMPLATES.includes(document.generated_template_id ?? "");
}

const AGENCY_ONLY_KINDS = ["gwg_identification", "enhanced_due_diligence"];

export function isClientSignableDocument(document: {
  generated_template_id?: string | null;
  compliance_kind?: string | null;
  art?: string | null;
  category?: string | null;
  is_medical?: boolean | null;
}): boolean {
  return !isInformationalDocument(document)
    && !document.is_medical
    && document.category !== "identity"
    && !/identity|passport|_proof$|authority/i.test(document.art ?? "")
    && !AGENCY_ONLY_KINDS.includes(document.generated_template_id ?? "")
    && !AGENCY_ONLY_KINDS.includes(document.compliance_kind ?? "")
    && !AGENCY_ONLY_KINDS.includes(document.art ?? "");
}

export function signatureStatusText(status: string, lang: string) {
  const [ru, de] = SIGNATURE_STATUS_TEXT[status] ?? SIGNATURE_STATUS_TEXT.needs_review;
  return lang === "de" ? de : ru;
}

export function signaturePresentation(summary: SignatureSummary | undefined, lang: string, documentSigned = false, outdated = false) {
  const tx = (ru: string, de: string) => lang === "de" ? de : ru;
  if (outdated) return { Icon: CircleAlert, label: tx("Устарел, нужна новая версия", "Veraltet, neue Version nötig"), className: "text-amber-700 dark:text-amber-400" };
  if (documentSigned) return { Icon: FileCheck2, label: signatureStatusText("completed", lang), className: "text-emerald-700 dark:text-emerald-400" };
  if (!summary) return { Icon: FileSignature, label: tx("Электронная подпись", "Elektronische Unterschrift"), className: "" };
  const prefix = summary.test_mode ? "TEST · " : "";
  if (summary.status === "completed") return { Icon: FileCheck2, label: prefix + signatureStatusText("completed", lang), className: "text-emerald-700 dark:text-emerald-400" };
  if (isSignaturePending(summary.status)) return { Icon: Clock3, label: prefix + signatureStatusText(summary.status, lang), className: "text-amber-700 dark:text-amber-400" };
  return { Icon: CircleAlert, label: prefix + signatureStatusText(summary.status, lang), className: "text-rose-700 dark:text-rose-400" };
}
