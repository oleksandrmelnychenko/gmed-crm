import {
  AlertTriangle,
  ArrowDown,
  ArrowUp,
  ChevronRight,
  LoaderCircle,
  Plus,
  Trash2,
} from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import type {
  ClinicalDocumentImport,
  ClinicalDocumentImportCandidate,
} from "@/pages/patients/data/clinical-document-import";
import { medicationCandidateReviewDecision } from "@/pages/patients/data/medication-document-import";
import type { LabFillField } from "../../../data/lab-field-fill";
import type { LabImportMatch } from "../../../data/lab-import-match";
import { applyGermanCandidateDraft, germanCandidateDraft } from "../../../data/clinical-document-translation";
import { ClinicalImportCandidateDetails } from "../clinical-import-constructor-form";
import {
  autosizeCandidateTextArea,
  normalizedString,
  normalizedStringArray,
  reviewReasonLabels,
  semanticLabels,
  targetCardTone,
  targetLabels,
  targetTone,
  type Bilingual,
  type BuilderTab,
  type ExistingClinicalImportItem,
  type MedicationReviewDisposition,
} from "./constants-and-helpers";
import { LabCandidateEditor } from "./lab-candidate-editor";
import type { AllDoctorOption } from "@/pages/patients/data/patient-clinical";
import type { ProviderSummary } from "@/pages/providers/model/types";
import { MedicationCandidateEditor } from "./medication-candidate-editor";
import { VitalCandidateEditor } from "./vital-candidate-editor";

export function ClinicalImportCandidateCard({
  candidate,
  documentImport,
  active,
  activeTab,
  candidateGrouping,
  snapshotReadOnly,
  busy,
  lang,
  tx,
  sourceCountry,
  medicationDisposition,
  selectionBlocked,
  labMatch,
  seriesOptions,
  requiresExplicitSeries,
  providers,
  allDoctors,
  onActivate,
  onPatch,
  onSetMedicationDecision,
  onSourceCountryChange,
  onRescan,
  onMove,
  onRemove,
  labFillCounts,
  onFillLabField,
}: {
  candidate: ClinicalDocumentImportCandidate;
  documentImport: ClinicalDocumentImport;
  active: boolean;
  activeTab: BuilderTab;
  candidateGrouping: "type" | "page";
  snapshotReadOnly: boolean;
  busy: boolean;
  lang: string;
  tx: Bilingual;
  sourceCountry: string;
  medicationDisposition: MedicationReviewDisposition | null;
  selectionBlocked: boolean;
  labMatch: LabImportMatch | null;
  seriesOptions: ExistingClinicalImportItem[];
  requiresExplicitSeries: boolean;
  providers: ProviderSummary[];
  allDoctors: AllDoctorOption[];
  onActivate: () => void;
  onPatch: (patch: Partial<ClinicalDocumentImportCandidate>) => void;
  onSetMedicationDecision: (decision: "include" | "exclude") => void;
  onSourceCountryChange: (country: string) => void;
  onRescan: () => void;
  onMove: (direction: -1 | 1) => void;
  onRemove: () => void;
  labFillCounts: Record<LabFillField, number>;
  onFillLabField: (field: LabFillField) => void;
}) {
  const candidateSelected = candidate.selected;
  const explicitMedicationDecision = medicationCandidateReviewDecision(candidate);
  const medicationDecision = explicitMedicationDecision ?? (
    snapshotReadOnly
      ? candidateSelected ? "include" : "exclude"
      : null
  );
  const reviewReasons = normalizedStringArray(candidate, "review_reasons").filter(
    (reason) =>
      reason !== "laboratory_date_requires_confirmation" || !normalizedString(candidate, "measured_on"),
  );
  const semanticKey =
    normalizedString(candidate, "semantic_role") ??
    normalizedString(candidate, "assertion");
  const semanticLabel = semanticKey
    ? semanticLabels[semanticKey]?.[lang === "de" ? "de" : "ru"]
    : null;
  const germanDraft = germanCandidateDraft(candidate, documentImport.draft.translation);

  return (
    <article
      data-clinical-import-candidate-card
      data-clinical-import-candidate-id={candidate.id}
      tabIndex={-1}
      className={cn(
        "rounded-lg border px-3 py-2.5 transition-colors [content-visibility:auto] [contain-intrinsic-size:auto_160px]",
        targetCardTone[candidate.target],
      )}
      onFocus={(event) => {
        if (event.target === event.currentTarget) onActivate();
      }}
    >
      <div className="flex items-start gap-3">
        {candidate.target !== "medication" && candidate.target !== "lab_result" ? (
          <input
            type="checkbox"
            className="mt-2 size-4 shrink-0 rounded border-border accent-orange-500"
            checked={candidateSelected}
            disabled={snapshotReadOnly || selectionBlocked}
            onChange={(event) => onPatch({ selected: event.target.checked })}
            onClick={(event) => event.stopPropagation()}
            aria-label={tx("Импортировать запись", "Eintrag importieren")}
          />
        ) : null}
        <div className="min-w-0 flex-1">
          {germanDraft ? (
            <div className="mb-2 flex flex-wrap items-baseline gap-x-2 gap-y-1 rounded-md border border-blue-200 bg-blue-50/60 px-2.5 py-1.5">
              <span className="text-xs font-medium text-blue-900">
                {tx("Немецкий черновик для проверки", "Deutscher Entwurf zur Prüfung")}
              </span>
              <p lang="de" className="whitespace-pre-wrap break-words text-sm">{germanDraft}</p>
              {!snapshotReadOnly && ["diagnosis", "anamnesis", "examination", "recommendation"].includes(candidate.target) ? (
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  onClick={(event) => {
                    event.stopPropagation();
                    onPatch(applyGermanCandidateDraft(candidate, documentImport.draft.translation));
                  }}
                >
                  {tx("Использовать текст перевода", "Übersetzungstext verwenden")}
                </Button>
              ) : null}
            </div>
          ) : null}
          {candidate.target === "medication" ? (
            snapshotReadOnly ? (
              <div className="mb-3 flex flex-wrap items-center gap-3">
                <p className="text-sm font-medium text-muted-foreground">
                  {candidateSelected
                    ? tx("Добавлен в карту пациента", "In die Patientenakte übernommen")
                    : tx("Не добавлен в карту пациента", "Nicht in die Patientenakte übernommen")}
                </p>
                {!candidateSelected && documentImport.status === "applied" ? (
                  <Button
                    type="button"
                    size="sm"
                    className="h-8"
                    disabled={busy}
                    title={tx(
                      "Создать новую проверку документа и добавить медикамент",
                      "Neue Dokumentprüfung erstellen und Medikament übernehmen",
                    )}
                    onClick={(event) => {
                      event.stopPropagation();
                      onRescan();
                    }}
                  >
                    {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : <Plus className="size-3.5" />}
                    {tx("Добавить", "Übernehmen")}
                  </Button>
                ) : null}
              </div>
            ) : (
              <div className="mb-3 flex flex-wrap items-center gap-3">
                <label
                  className="inline-flex cursor-pointer items-center gap-2 text-sm font-medium text-foreground"
                  onClick={(event) => event.stopPropagation()}
                >
                  <input
                    type="checkbox"
                    className="size-4 shrink-0 rounded border-border accent-orange-500"
                    checked={medicationDecision === "include"}
                    onChange={(event) =>
                      onSetMedicationDecision(event.target.checked ? "include" : "exclude")
                    }
                  />
                  <span>
                    {medicationDecision === "include"
                      ? tx("Будет добавлен в карту пациента", "Wird in die Patientenakte übernommen")
                      : tx("Не будет добавлен в карту пациента", "Wird nicht in die Patientenakte übernommen")}
                  </span>
                </label>
                {medicationDecision !== "include" ? (
                  <Button
                    type="button"
                    size="sm"
                    className="h-8"
                    onClick={(event) => {
                      event.stopPropagation();
                      onSetMedicationDecision("include");
                    }}
                  >
                    <Plus className="size-3.5" />
                    {tx("Добавить", "Übernehmen")}
                  </Button>
                ) : null}
              </div>
            )
          ) : null}
          {candidate.target === "medication" && medicationDisposition ? (
            <MedicationCandidateEditor
              candidate={candidate}
              disabled={snapshotReadOnly}
              disposition={medicationDisposition}
              defaultSourceCountry={sourceCountry}
              onSourceCountryChange={onSourceCountryChange}
              seriesOptions={seriesOptions}
              requiresExplicitSeries={requiresExplicitSeries}
              providers={providers}
              allDoctors={allDoctors}
              lang={lang}
              tx={tx}
              onFocus={onActivate}
              onPatch={onPatch}
            />
          ) : candidate.target === "vital" ? (
            <VitalCandidateEditor
              candidate={candidate}
              disabled={snapshotReadOnly || !candidate.selected}
              sourceCountry={sourceCountry}
              importId={documentImport.id}
              tx={tx}
              onFocus={onActivate}
              onSourceCountryChange={onSourceCountryChange}
              onPatch={onPatch}
            />
          ) : candidate.target === "lab_result" ? (
            <LabCandidateEditor
              candidate={candidate}
              candidateSelected={candidateSelected}
              snapshotReadOnly={snapshotReadOnly}
              selectionBlocked={selectionBlocked}
              tx={tx}
              onFocus={onActivate}
              onPatch={onPatch}
              fillCounts={labFillCounts}
              onFill={onFillLabField}
            />
          ) : (
            <textarea
              data-clinical-import-candidate-editor
              aria-label={tx("Текст записи для импорта", "Eintragstext für den Import")}
              ref={candidate.target === "diagnosis" ? autosizeCandidateTextArea : undefined}
              value={candidate.value}
              disabled={snapshotReadOnly || !candidate.selected}
              className={cn(
                "max-h-[calc(var(--vvh,100dvh)*0.55)] w-full overflow-y-auto resize-y rounded-lg border-0 bg-transparent px-3 py-2.5 text-base lg:text-sm pointer-coarse:text-base font-medium leading-6 text-foreground outline-none disabled:cursor-default disabled:text-foreground disabled:opacity-100",
                candidate.target === "diagnosis"
                  ? "min-h-14 resize-none"
                  : active ? "min-h-44" : "min-h-32",
              )}
              onChange={(event) => {
                if (candidate.target === "diagnosis") {
                  autosizeCandidateTextArea(event.currentTarget);
                }
                onPatch({ value: event.target.value });
              }}
              onFocus={onActivate}
              onClick={(event) => event.stopPropagation()}
            />
          )}
          <ClinicalImportCandidateDetails
            candidate={candidate}
            lang={lang}
            disabled={snapshotReadOnly || !candidate.selected}
            onChange={(normalized) => onPatch({ normalized })}
          />
          <div className="mt-1.5 flex flex-wrap items-center gap-1.5">
            {activeTab === "all" && candidateGrouping === "page" ? (
              <Badge
                variant="outline"
                className={cn("rounded-full text-[10px]", targetTone[candidate.target])}
              >
                {targetLabels[candidate.target][lang === "de" ? "de" : "ru"]}
              </Badge>
            ) : null}
            <Badge
              variant="outline"
              className="rounded-full border-border/60 bg-card/80 text-[10px] font-medium text-muted-foreground"
              title={tx(
                "Качество распознавания и классификации для ручной проверки, а не медицинская достоверность.",
                "Qualität von Erkennung und Klassifikation für die manuelle Prüfung, keine medizinische Gewissheit.",
              )}
            >
              {tx("Качество проверки", "Prüfqualität")} {Math.round(candidate.confidence * 100)}%
            </Badge>
            {labMatch?.status === "known" ? (
              <Badge variant="outline" className="rounded-full border-emerald-200 bg-emerald-50 text-[10px] font-medium text-emerald-800">
                {tx("Уже в карте", "Bereits in der Akte")}
              </Badge>
            ) : null}
            {labMatch?.status === "different" ? (
              <Badge variant="outline" className="rounded-full border-rose-200 bg-rose-50 text-[10px] font-medium text-rose-700">
                {tx("На эту дату уже есть другое значение", "Zu diesem Datum gibt es einen anderen Wert")}: {labMatch.stored}
              </Badge>
            ) : null}
            {semanticLabel ? (
              <Badge
                variant="outline"
                className="rounded-full border-amber-200 bg-amber-50 text-[10px] font-medium text-amber-800"
              >
                {semanticLabel}
              </Badge>
            ) : null}
            <button
              type="button"
              className="inline-flex items-center gap-1 rounded-full border border-border/60 bg-white/80 px-2 py-0.5 text-[10px] font-medium text-muted-foreground transition-colors hover:border-orange-200 hover:text-orange-800"
              onClick={onActivate}
            >
              {candidate.source.section}
              {candidate.source.page ? ` · S. ${candidate.source.page}` : ""}
              <ChevronRight className="size-3" />
            </button>
            {!snapshotReadOnly && !(activeTab === "all" && candidateGrouping === "page") ? (
              <span className="ml-auto inline-flex items-center gap-0.5">
                {([-1, 1] as const).map((direction) => (
                  <Button
                    key={direction}
                    type="button"
                    size="icon"
                    variant="ghost"
                    className="size-7 text-muted-foreground"
                    aria-label={direction < 0 ? tx("Переместить выше", "Nach oben") : tx("Переместить ниже", "Nach unten")}
                    onClick={(event) => {
                      event.stopPropagation();
                      onMove(direction);
                    }}
                  >
                    {direction < 0 ? <ArrowUp className="size-3.5" /> : <ArrowDown className="size-3.5" />}
                  </Button>
                ))}
              </span>
            ) : null}
            {!snapshotReadOnly ? (
              <Button
                type="button"
                size="icon"
                variant="ghost"
                className={cn(
                  "size-7 text-muted-foreground hover:text-destructive",
                  activeTab === "all" && candidateGrouping === "page" && "ml-auto",
                )}
                aria-label={tx("Удалить блок", "Block entfernen")}
                onClick={(event) => {
                  event.stopPropagation();
                  onRemove();
                }}
              >
                <Trash2 className="size-3.5" />
              </Button>
            ) : null}
          </div>
          {reviewReasons.length > 0 ? (
            <div className="mt-1 flex flex-wrap gap-x-3 gap-y-0.5">
              {reviewReasons.map((reason) => (
                <p
                  key={reason}
                  className="flex items-center gap-1.5 text-[11px] leading-4 text-amber-800"
                >
                  <AlertTriangle className="size-3 shrink-0" />
                  {reviewReasonLabels[reason]?.[lang === "de" ? "de" : "ru"] ?? reason}
                </p>
              ))}
            </div>
          ) : null}
        </div>
      </div>
    </article>
  );
}
