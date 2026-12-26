import { ScanText } from "lucide-react";

import { StatusChip } from "@/components/ui/status-chip";

/** How far the data of a document came: read by the recognition, or already in the patient's record. */
export type ClinicalImportState = "processing" | "review_required" | "applied" | "failed";

const STATES: Record<ClinicalImportState, { tone: "info" | "warning" | "success" | "error"; ru: string; de: string }> = {
  processing: { tone: "info", ru: "Распознаётся", de: "Wird erkannt" },
  review_required: { tone: "warning", ru: "Распознан, не сохранён", de: "Erkannt, nicht übernommen" },
  applied: { tone: "success", ru: "Данные в карте", de: "Daten in der Akte" },
  failed: { tone: "error", ru: "Не распознан", de: "Nicht erkannt" },
};

export function clinicalImportLabel(state: string | null | undefined, lang: string): string | null {
  const known = state && state in STATES ? STATES[state as ClinicalImportState] : null;
  return known ? known[lang === "de" ? "de" : "ru"] : null;
}

export function ClinicalImportChip({ state, lang }: { state?: string | null; lang: string }) {
  const label = clinicalImportLabel(state, lang);
  if (!label) return null;
  return (
    <StatusChip
      tone={STATES[state as ClinicalImportState].tone}
      data-testid={`document-clinical-import-${state}`}
      className="shrink-0 gap-1 whitespace-nowrap"
    >
      <ScanText aria-hidden="true" className="size-3" />
      {label}
    </StatusChip>
  );
}

const ICON_COLOUR: Record<ClinicalImportState, string> = {
  processing: "text-sky-600",
  review_required: "text-amber-600",
  applied: "text-emerald-600",
  failed: "text-rose-600",
};

/** The same beside the name of the file, where the status column is out of sight. */
export function ClinicalImportIcon({ state, lang }: { state?: string | null; lang: string }) {
  const label = clinicalImportLabel(state, lang);
  if (!label) return null;
  return (
    <span role="img" aria-label={label} title={label} data-testid={`document-clinical-import-icon-${state}`} className="inline-flex shrink-0">
      <ScanText aria-hidden="true" className={`size-4 ${ICON_COLOUR[state as ClinicalImportState]}`} />
    </span>
  );
}
