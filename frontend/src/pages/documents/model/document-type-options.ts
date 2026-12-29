import { uiText, type Lang } from "@/lib/i18n";
import { localizeDocumentCode } from "@/lib/required-document-labels";

import { isUnspecificDocumentArt } from "./document-model";

/** The types offered everywhere: the program code where a type has one, otherwise its name. */
export const DOCUMENT_TYPES = [
  "arztbrief",
  "medical_entlassungsbrief",
  "befund",
  "Befundbericht",
  "medical_lab_results",
  "imaging_report",
  "Histologischer Befund",
  "pathology_report",
  "medical_operationsbericht",
  "Gutachten",
  "Verordnung",
  "medical_ueberweisung",
  "treatment_plan",
  "medication_summary",
  "invoice_document",
  "Kostenvoranschlag",
  "payment_proof",
  "insurance_document",
  "Korrespondenz",
  "passport",
  "contract_document",
  "consent_form",
  "Terminbestätigung",
  "translated_document",
  "other",
] as const;

export type DocumentTypeOption = { value: string; label: string };

const SYSTEM_CODE = /^[a-z0-9_]+$/;
const OFFERED_TYPES: ReadonlySet<string> = new Set(DOCUMENT_TYPES);

/** One option per name. `current` is the document's own type and keeps its value. */
export function documentTypeOptions(
  arts: readonly string[],
  lang: Lang,
  { specificOnly = false, current = "" }: { specificOnly?: boolean; current?: string } = {},
): DocumentTypeOption[] {
  const byName = new Map<string, DocumentTypeOption>();
  for (const value of [current, ...DOCUMENT_TYPES, ...arts]) {
    if (!value.trim()) continue;
    if (
      specificOnly &&
      (isUnspecificDocumentArt(value) || (SYSTEM_CODE.test(value) && !OFFERED_TYPES.has(value)))
    ) {
      continue;
    }
    const label = localizeDocumentCode(value, (key) => uiText(key, lang));
    const name = label.trim().toLowerCase();
    if (!byName.has(name)) byName.set(name, { value, label });
  }
  return [...byName.values()].sort((a, b) => a.label.localeCompare(b.label, lang));
}
