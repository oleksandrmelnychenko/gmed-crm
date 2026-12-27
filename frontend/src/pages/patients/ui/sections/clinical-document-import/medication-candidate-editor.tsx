import { AlertTriangle } from "lucide-react";

import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";
import type { ClinicalDocumentImportCandidate } from "@/pages/patients/data/clinical-document-import";
import {
  medicationCandidateDisplay,
  medicationCandidateNeedsStatusConfirmation,
  medicationFieldConfidence,
  medicationIdentifiers,
  updateMedicationCandidateField,
  updateMedicationCandidateLifecycle,
} from "@/pages/patients/data/medication-document-import";
import { MEDICATION_CATEGORIES } from "@/pages/patients/data/clinical-import-constructor";
import {
  darreichungsformOptions,
  einnahmeformOptions,
  matchMedicationOption,
  type MedicationOption,
} from "@/pages/patients/data/medication-options";
import type { AllDoctorOption } from "@/pages/patients/data/patient-clinical";
import type { ProviderSummary } from "@/pages/providers/model/types";
import { ProviderDoctorFields } from "../provider-doctor-fields";
import {
  CREATE_NEW_MEDICATION_SERIES,
  type Bilingual,
  type ExistingClinicalImportItem,
  type MedicationReviewDisposition,
} from "./constants-and-helpers";

export function MedicationCandidateEditor({
  candidate,
  disabled,
  disposition,
  defaultSourceCountry,
  onSourceCountryChange,
  seriesOptions,
  requiresExplicitSeries,
  providers,
  allDoctors,
  lang,
  tx,
  onPatch,
  onFocus,
}: {
  candidate: ClinicalDocumentImportCandidate;
  disabled: boolean;
  disposition: MedicationReviewDisposition;
  defaultSourceCountry: string;
  onSourceCountryChange: (country: string) => void;
  seriesOptions: ExistingClinicalImportItem[];
  requiresExplicitSeries: boolean;
  providers: ProviderSummary[];
  allDoctors: AllDoctorOption[];
  lang: string;
  tx: Bilingual;
  onPatch: (patch: Partial<ClinicalDocumentImportCandidate>) => void;
  onFocus: () => void;
}) {
  const normalizedValue = (field: string) => {
    if (field === "source_date") {
      const value = candidate.normalized.source_date ?? candidate.normalized.effective_date;
      return typeof value === "string" ? value : "";
    }
    const value = candidate.normalized[field];
    return typeof value === "string" ? value : "";
  };
  const update = (field: string, value: string | boolean) => {
    onPatch(updateMedicationCandidateField(candidate, field, value));
  };
  const updateStatus = (value: string) => {
    onPatch(updateMedicationCandidateLifecycle(candidate, {
      status: value as "aktiv" | "pausiert" | "abgesetzt" | "geplant",
    }));
  };
  const updateOnHold = (checked: boolean) => {
    onPatch(updateMedicationCandidateLifecycle(candidate, { onHold: checked }));
  };
  const confidence = (field: string) => medicationFieldConfidence(candidate, field);
  const identifiers = medicationIdentifiers(candidate);
  const field = (
    key: string,
    label: string,
    options: { type?: "text" | "date"; className?: string; required?: boolean } = {},
  ) => {
    const score = confidence(key);
    return (
      <label className={cn("space-y-1", options.className)}>
        <span className="flex items-center justify-between gap-2 text-[10px] font-semibold text-muted-foreground">
          <span>{label}{options.required ? " *" : ""}</span>
          {score !== null ? (
            <span className={cn(score < 0.7 && "text-amber-700")}>
              OCR {Math.round(score * 100)}%
            </span>
          ) : null}
        </span>
        <Input
          type={options.type ?? "text"}
          value={normalizedValue(key)}
          disabled={disabled}
          aria-required={options.required}
          aria-invalid={options.required && !normalizedValue(key).trim()}
          className={cn(
            "h-11 bg-field",
            options.required && !normalizedValue(key).trim() && "border-amber-400",
          )}
          onFocus={onFocus}
          onChange={(event) => update(key, event.target.value)}
        />
      </label>
    );
  };
  const optionLang = lang === "de" ? "de" : "ru";
  const choice = (key: string, label: string, options: readonly MedicationOption[]) => {
    const printed = normalizedValue(key).trim();
    // The German names stand in the document whatever language the page has.
    const known = matchMedicationOption(options, matchMedicationOption(key === "form" ? darreichungsformOptions("de") : einnahmeformOptions("de"), printed));
    return (
      <div className="space-y-1">
        <span className="block text-[10px] font-semibold text-muted-foreground">{label}</span>
        <NativeComboboxSelect
          value={known}
          disabled={disabled}
          aria-label={label}
          className="h-11 w-full rounded-md border border-input bg-field px-3 text-sm"
          onChange={(event) => update(key, event.target.value)}
        >
          <option value="">—</option>
          {options.map((option) => <option key={option.value} value={option.value}>{option.label}</option>)}
          {known && !options.some((option) => option.value === known) ? <option value={known}>{known}</option> : null}
        </NativeComboboxSelect>
      </div>
    );
  };
  const onHold = candidate.normalized.on_hold === true || candidate.normalized.on_hold === "true";
  const statusNeedsConfirmation = medicationCandidateNeedsStatusConfirmation(candidate);
  const asNeeded = candidate.normalized.as_needed === true || candidate.normalized.as_needed === "true";
  const country = defaultSourceCountry;
  const start = normalizedValue("einnahme_von");
  const end = normalizedValue("einnahme_bis");
  const invalidDateRange = Boolean(start && end && end < start);
  const holdStart = normalizedValue("hold_from");
  const holdEnd = normalizedValue("hold_until");
  const invalidHoldRange = Boolean(holdStart && holdEnd && holdEnd < holdStart);
  const selectedSeriesId = normalizedValue("medication_series_id");
  const createsNewSeries = candidate.normalized.create_new_series === true;
  const seriesSelection = createsNewSeries ? CREATE_NEW_MEDICATION_SERIES : selectedSeriesId;
  const ambiguousSeries = requiresExplicitSeries && !selectedSeriesId && !createsNewSeries;
  const updateSeriesSelection = (selection: string) => {
    const normalized = { ...candidate.normalized };
    delete normalized.medication_series_id;
    delete normalized.create_new_series;
    if (selection === CREATE_NEW_MEDICATION_SERIES) {
      normalized.create_new_series = true;
    } else if (selection) {
      normalized.medication_series_id = selection;
    }
    onPatch({ normalized, value: medicationCandidateDisplay(normalized) });
  };

  return (
    <div
      data-clinical-import-candidate-editor
      className="space-y-4 rounded-lg border border-white/70 bg-card/55 p-4"
      onClick={(event) => event.stopPropagation()}
    >
      {disposition === "blocked" ? (
        <div className="flex items-start gap-2 rounded-lg border border-amber-200 bg-amber-50 px-3 py-2.5 text-xs leading-5 text-amber-900">
          <AlertTriangle className="mt-0.5 size-4 shrink-0" />
          <p className="font-medium">
            {tx(
              "Укажите ACT-значение — без него запись нельзя импортировать",
              "ACT-Bedeutung ergänzen – ohne ACT-Bedeutung ist kein Import möglich",
            )}
          </p>
        </div>
      ) : null}

      {seriesOptions.length > 0 || requiresExplicitSeries ? (
        <label className="block space-y-1 rounded-lg border border-sky-200 bg-sky-50/70 p-3">
          <span className="text-[10px] font-semibold text-sky-900">
            {tx("Линия медикамента", "Medikationsserie")}{requiresExplicitSeries ? " *" : ""}
          </span>
          <NativeComboboxSelect
            value={seriesSelection}
            disabled={disabled}
            aria-required={requiresExplicitSeries}
            aria-invalid={ambiguousSeries}
            className={cn(
              "h-11 w-full rounded-md border bg-field px-3 text-sm",
              ambiguousSeries ? "border-amber-400" : "border-input",
            )}
            onChange={(event) => updateSeriesSelection(event.target.value)}
          >
            <option value="">
              {requiresExplicitSeries
                ? tx("Выберите подходящую линию", "Passende Medikationsserie auswählen")
                : tx("Определить при сохранении", "Beim Speichern zuordnen")}
            </option>
            {seriesOptions.map((option) => (
              <option key={option.medicationSeriesId ?? option.id} value={option.medicationSeriesId ?? ""}>
                {option.primary}{option.secondary ? ` · ${option.secondary}` : ""}
              </option>
            ))}
            <option value={CREATE_NEW_MEDICATION_SERIES}>
              {tx("Создать новую линию", "Neue Medikationsserie erstellen")}
            </option>
          </NativeComboboxSelect>
          {ambiguousSeries ? (
            <span className="block text-[11px] text-amber-800">
              {tx(
                "Есть несколько текущих или выбранных записей с этим ACT-значением. Выберите линию вручную — система не будет угадывать.",
                "Mehrere aktuelle oder ausgewählte Einträge haben diese ACT-Bedeutung. Serie manuell wählen; es erfolgt keine automatische Zuordnung.",
              )}
            </span>
          ) : null}
        </label>
      ) : null}

      <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
        {field("wirkstoff", tx("ACT-значение", "ACT-Bedeutung"), { required: true, className: "xl:col-span-2" })}
        {field("handelsname", tx("Торговое название", "Handelsname"), { className: "xl:col-span-2" })}
        {field("staerke", tx("Дозировка / концентрация", "Stärke / Konzentration"))}
        {choice("form", tx("Форма выпуска", "Darreichungsform"), darreichungsformOptions(optionLang))}
        {choice("einnahmeform", tx("Способ применения", "Einnahmeform"), einnahmeformOptions(optionLang))}
        <div className="space-y-1">
          <span className="block text-[10px] font-semibold text-muted-foreground">{tx("Категория", "Kategorie")}</span>
          <NativeComboboxSelect
            value={normalizedValue("category") || "dauer"}
            disabled={disabled}
            aria-label={tx("Категория", "Kategorie")}
            className="h-11 w-full rounded-md border border-input bg-field px-3 text-sm"
            onChange={(event) => update("category", event.target.value)}
          >
            {MEDICATION_CATEGORIES.map((option) => (
              <option key={option.value} value={option.value}>{option.label[optionLang]}</option>
            ))}
          </NativeComboboxSelect>
        </div>
      </div>

      <div className="rounded-lg border border-sky-100 bg-sky-50/60 p-3">
        <p className="mb-2 text-[10px] font-semibold text-sky-800">
          {tx("Схема приёма", "Einnahmeschema")}
        </p>
        <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
          {field("dose_morgens", tx("Утро", "Morgens"))}
          {field("dose_mittags", tx("День", "Mittags"))}
          {field("dose_abends", tx("Вечер", "Abends"))}
          {field("dose_nachts", tx("Ночь", "Nachts"))}
        </div>
        <label className="mt-3 inline-flex items-center gap-2 text-xs font-medium text-sky-950">
          <input
            type="checkbox"
            checked={asNeeded}
            disabled={disabled}
            className="size-4 rounded border-sky-300 accent-sky-600"
            onChange={(event) => update("as_needed", event.target.checked)}
          />
          {tx("При необходимости (PRN)", "Bei Bedarf (PRN)")}
        </label>
      </div>

      <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-5">
        {field("verordnet_am", tx("Дата назначения", "Verordnet am"), { type: "date" })}
        {field("einnahme_von", tx("Приём с", "Einnahme von"), { type: "date" })}
        {field("einnahme_bis", tx("Приём до", "Einnahme bis"), { type: "date" })}
        <label className="space-y-1">
          <span className="text-[10px] font-semibold text-muted-foreground">
            {tx("Статус", "Status")}
          </span>
          <NativeComboboxSelect
            value={statusNeedsConfirmation ? "" : normalizedValue("status") || "aktiv"}
            disabled={disabled}
            aria-invalid={statusNeedsConfirmation}
            className={cn(
              "h-11 w-full rounded-md border bg-field px-3 text-sm",
              statusNeedsConfirmation ? "border-amber-400" : "border-input",
            )}
            onChange={(event) => updateStatus(event.target.value)}
          >
            <option value="" disabled>{tx("Подтвердите статус", "Status bestätigen")}</option>
            <option value="aktiv">{tx("Активный", "Aktiv")}</option>
            <option value="pausiert">{tx("Приостановлен", "Pausiert")}</option>
            <option value="abgesetzt">{tx("Отменён", "Abgesetzt")}</option>
            <option value="geplant">{tx("Запланирован", "Geplant")}</option>
          </NativeComboboxSelect>
        </label>
        {field("source_date", tx("Дата документа", "Dokumentdatum"), { type: "date" })}
      </div>
      {invalidDateRange ? (
        <p className="text-xs font-medium text-destructive">
          {tx("Дата окончания раньше даты начала.", "Das Enddatum liegt vor dem Startdatum.")}
        </p>
      ) : null}

      <fieldset disabled={disabled} className="min-w-0">
        <ProviderDoctorFields
          value={{ provider_id: normalizedValue("provider_id") || null, doctor_id: normalizedValue("doctor_id") || null, provider_name: null, doctor_name: null, doctor_title: null, doctor_fachbereich: null }}
          providers={providers}
          allDoctors={allDoctors}
          tx={tx}
          onChange={(next) => onPatch({
            normalized: { ...candidate.normalized, provider_id: next.provider_id ?? null, doctor_id: next.doctor_id ?? null },
          })}
        />
      </fieldset>

      <div className="grid gap-3 lg:grid-cols-2">
        <label className="space-y-1">
          <span className="text-[10px] font-semibold text-muted-foreground">
            {tx("Указания", "Hinweise")}
          </span>
          <textarea
            value={normalizedValue("hinweis")}
            disabled={disabled}
            className="min-h-24 w-full resize-y rounded-md border border-input bg-field px-3 py-2 text-base lg:text-sm pointer-coarse:text-base outline-none focus:border-ring focus:ring-2 focus:ring-ring"
            onFocus={onFocus}
            onChange={(event) => update("hinweis", event.target.value)}
          />
        </label>
        <label className="space-y-1">
          <span className="text-[10px] font-semibold text-muted-foreground">
            {tx("Показания / причина", "Grund / Indikation")}
          </span>
          <textarea
            value={normalizedValue("grund")}
            disabled={disabled}
            className="min-h-24 w-full resize-y rounded-md border border-input bg-field px-3 py-2 text-base lg:text-sm pointer-coarse:text-base outline-none focus:border-ring focus:ring-2 focus:ring-ring"
            onFocus={onFocus}
            onChange={(event) => update("grund", event.target.value)}
          />
        </label>
      </div>

      <div className="grid gap-3 rounded-lg border border-border/60 bg-card/70 p-3 sm:grid-cols-2 xl:grid-cols-4">
        <label className="space-y-1">
          <span className="text-[10px] font-semibold text-muted-foreground">
            {tx("Страна источника", "Ursprungsland")}
          </span>
          <Input
            value={country}
            maxLength={2}
            disabled={disabled}
            className="h-11 bg-field uppercase"
            onChange={(event) => {
              const nextCountry = event.target.value.toUpperCase().replace(/[^A-Z]/g, "");
              onSourceCountryChange(nextCountry);
            }}
          />
        </label>
        <label className="flex items-center gap-2 self-end pb-3 text-xs font-medium">
          <input
            type="checkbox"
            checked={onHold}
            disabled={disabled}
            className="size-4 rounded border-border accent-orange-500"
            onChange={(event) => updateOnHold(event.target.checked)}
          />
          {tx("Приём приостановлен", "Einnahme pausiert")}
        </label>
        {onHold ? field("hold_from", tx("Пауза с", "Pause von"), { type: "date" }) : null}
        {onHold ? field("hold_until", tx("Пауза до", "Pause bis"), { type: "date" }) : null}
        {onHold ? field("hold_note", tx("Причина паузы", "Pausengrund"), { className: "sm:col-span-2 xl:col-span-4" }) : null}
      </div>
      {invalidHoldRange ? (
        <p className="text-xs font-medium text-destructive">
          {tx("Дата завершения паузы раньше даты начала.", "Das Ende der Pause liegt vor ihrem Beginn.")}
        </p>
      ) : null}

      {identifiers ? (
        <p className="break-words rounded-md border border-border/60 bg-card px-3 py-2 text-[11px] text-muted-foreground">
          <span className="font-semibold text-foreground">{tx("Идентификаторы", "Kennungen")}:</span>{" "}
          {identifiers}
        </p>
      ) : null}
    </div>
  );
}
