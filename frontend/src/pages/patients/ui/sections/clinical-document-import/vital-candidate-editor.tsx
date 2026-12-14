import { CheckCircle2 } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";
import type { ClinicalDocumentImportCandidate } from "@/pages/patients/data/clinical-document-import";
import {
  isCanonicalClinicalImportSourceCountry,
  vitalImportValidation,
} from "@/pages/patients/data/clinical-document-import-payloads";
import {
  localizedLabNumber,
  vitalEditorFields,
  vitalValidationLabels,
  type Bilingual,
} from "./constants-and-helpers";

export function VitalCandidateEditor({
  candidate,
  disabled,
  sourceCountry,
  importId,
  tx,
  onPatch,
  onFocus,
  onSourceCountryChange,
}: {
  candidate: ClinicalDocumentImportCandidate;
  disabled: boolean;
  sourceCountry: string;
  importId: string;
  tx: Bilingual;
  onPatch: (patch: Partial<ClinicalDocumentImportCandidate>) => void;
  onFocus: () => void;
  onSourceCountryChange: (country: string) => void;
}) {
  const validation = vitalImportValidation(candidate, sourceCountry, importId);
  const normalizedNumber = (key: string) => {
    const value = candidate.normalized[key];
    return typeof value === "number" && Number.isFinite(value) ? String(value) : "";
  };
  const updateNumber = (key: string, rawValue: string) => {
    const normalized = { ...candidate.normalized };
    if (!rawValue.trim()) delete normalized[key];
    else normalized[key] = localizedLabNumber(rawValue);
    onPatch({ normalized });
  };
  const calculatedBmi = validation.calculatedBmi;
  const explicitBmi = typeof candidate.normalized.bmi === "number" ? candidate.normalized.bmi : null;
  const bmiConflict = validation.issues.includes("bmi_conflict");

  return (
    <div
      data-clinical-import-candidate-editor
      className="space-y-4 rounded-xl border border-pink-200/80 bg-card/70 p-4"
      onClick={(event) => event.stopPropagation()}
    >
      <div className="flex flex-wrap items-start justify-between gap-3 rounded-lg border border-pink-100 bg-pink-50/70 px-3 py-2.5">
        <p className="text-xs font-semibold text-pink-950">
          {tx("Проверьте дату и каждое измерение", "Datum und jeden Messwert prüfen")}
        </p>
        <Badge variant="outline" className="border-pink-200 bg-white text-[10px] text-pink-800">
          {candidate.source.page
            ? tx(`Страница ${candidate.source.page}`, `Seite ${candidate.source.page}`)
            : tx("Страница не определена", "Seite nicht erkannt")}
        </Badge>
      </div>

      <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
        <label className="space-y-1 sm:col-span-2">
          <span className="text-[10px] font-semibold text-muted-foreground">
            {tx("Дата / время измерения", "Messdatum / -zeit")} *
          </span>
          <Input
            value={typeof candidate.normalized.measured_at === "string" ? candidate.normalized.measured_at : ""}
            disabled={disabled}
            placeholder="YYYY-MM-DD / YYYY-MM-DDTHH:MM:SSZ"
            aria-invalid={validation.issues.includes("missing_date") || validation.issues.includes("invalid_date")}
            className="h-11 bg-field font-mono"
            onFocus={onFocus}
            onChange={(event) => onPatch({
              normalized: { ...candidate.normalized, measured_at: event.target.value },
            })}
          />
        </label>
        <label className="space-y-1">
          <span className="text-[10px] font-semibold text-muted-foreground">
            {tx("Страна источника", "Ursprungsland")} *
          </span>
          <Input
            value={sourceCountry}
            maxLength={2}
            disabled={disabled}
            aria-invalid={!isCanonicalClinicalImportSourceCountry(sourceCountry)}
            className="h-11 bg-field uppercase"
            onFocus={onFocus}
            onChange={(event) => onSourceCountryChange(
              event.target.value.toUpperCase().replace(/[^A-Z]/g, ""),
            )}
          />
        </label>
        <div className="space-y-1">
          <span className="text-[10px] font-semibold text-muted-foreground">
            {tx("Источник", "Quelle")}
          </span>
          <div className="flex h-11 items-center rounded-md border border-input bg-muted/30 px-3 text-xs text-muted-foreground">
            {candidate.source.section}
            {candidate.source.page ? ` · S. ${candidate.source.page}` : ""}
          </div>
        </div>
      </div>

      <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
        {vitalEditorFields.map((field) => (
          <label key={field.key} className="space-y-1 rounded-lg border border-pink-100 bg-pink-50/35 p-3">
            <span className="flex items-center justify-between gap-2 text-[10px] font-semibold text-muted-foreground">
              <span>{tx(field.ru, field.de)}</span>
              <span className="normal-case text-pink-700">{field.unit}</span>
            </span>
            <Input
              type="number"
              min={field.min}
              max={field.max}
              step={field.step}
              inputMode="decimal"
              value={normalizedNumber(field.key)}
              disabled={disabled}
              className="h-11 bg-field text-base font-semibold"
              onFocus={onFocus}
              onChange={(event) => updateNumber(field.key, event.target.value)}
            />
            <span className="block text-[10px] text-muted-foreground">
              {field.min}–{field.max} {field.unit}
            </span>
          </label>
        ))}
      </div>

      {calculatedBmi != null ? (
        <div className={cn(
          "flex flex-wrap items-center justify-between gap-3 rounded-lg border px-3 py-2.5 text-xs",
          bmiConflict
            ? "border-amber-300 bg-amber-50 text-amber-950"
            : "border-emerald-200 bg-emerald-50 text-emerald-900",
        )}>
          <div>
            <p className="font-semibold">
              {tx("BMI по весу и росту", "BMI aus Gewicht und Größe")}: {calculatedBmi.toFixed(1)} kg/m²
            </p>
            {explicitBmi != null ? (
              <p className="mt-0.5 text-[11px] opacity-80">
                {tx("В документе", "Im Dokument")}: {explicitBmi.toFixed(1)} kg/m²
              </p>
            ) : null}
          </div>
          {bmiConflict && !disabled ? (
            <Button
              type="button"
              size="sm"
              variant="outline"
              className="h-8 bg-card"
              onClick={() => updateNumber("bmi", String(calculatedBmi))}
            >
              {tx("Использовать расчётный BMI", "Berechneten BMI übernehmen")}
            </Button>
          ) : null}
        </div>
      ) : null}

      {validation.issues.length > 0 ? (
        <div role="alert" className="rounded-lg border border-amber-300 bg-amber-50 px-3 py-2.5 text-xs text-amber-950">
          <p className="font-semibold">
            {tx("Запись нельзя подготовить, пока не исправлены поля:", "Der Eintrag kann erst nach Korrektur vorbereitet werden:")}
          </p>
          <ul className="mt-1 list-disc space-y-0.5 pl-4">
            {validation.issues.map((issue) => (
              <li key={issue}>{tx(vitalValidationLabels[issue].ru, vitalValidationLabels[issue].de)}</li>
            ))}
          </ul>
        </div>
      ) : (
        <div className="flex items-center gap-2 rounded-lg border border-emerald-200 bg-emerald-50 px-3 py-2 text-xs font-medium text-emerald-800">
          <CheckCircle2 className="size-4" />
          {tx("Показатели готовы к фиксации", "Vitalwerte sind zur Vorbereitung bereit")}
        </div>
      )}
    </div>
  );
}
