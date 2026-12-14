import { useState } from "react";
import { ChevronRight, FileHeart } from "lucide-react";

import { ParagraphText } from "@/components/paragraph-text";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { formatAppDate } from "@/lib/app-time-zone";
import { cn } from "@/lib/utils";
import {
  savePatientExaminations,
  type AllDoctorOption,
  type ClinicalAttribution,
  type ClinicalExamination,
} from "@/pages/patients/data/patient-clinical";
import { specializationLabelForItem } from "@/pages/providers/model/specialization-labels";
import type { ProviderSummary, SpecializationItem } from "@/pages/providers/model/types";
import { ClinicalRecordSource } from "../clinical-record-source";
import { mergeFilteredClinicalRecords } from "../clinical-specialization-filter";
import { ClinicalSpecializationsField } from "../clinical-specializations-field";
import { ProviderDoctorFields } from "../provider-doctor-fields";

import { ClinicalSection, Field } from "./clinical-primitives";
import {
  attributionLabel,
  blankExamination,
  blankToNull,
  datePillClass,
  examinationKey,
  inputClass,
  type Bilingual,
} from "./helpers";

const NON_ID_CHAR_RE = /[^A-Za-z0-9_-]/g;

export function PatientExaminationsSection({
  patientId,
  examinations,
  visibleExaminations,
  activeSpecializationId,
  providers,
  allDoctors,
  specializations,
  canManage,
  lang,
  tx,
  onExaminationsChange,
}: {
  patientId: string;
  examinations: ClinicalExamination[];
  visibleExaminations: ClinicalExamination[];
  activeSpecializationId: string | null;
  providers: ProviderSummary[];
  allDoctors: AllDoctorOption[];
  specializations: SpecializationItem[];
  canManage: boolean;
  lang: "de" | "ru";
  tx: Bilingual;
  onExaminationsChange: (next: ClinicalExamination[]) => void;
}) {
  const [expandedExaminations, setExpandedExaminations] = useState<ReadonlySet<string>>(() => new Set());

  const collapsibleExaminationKeys = visibleExaminations
    .filter((item) => Boolean(item.result?.trim()))
    .map(examinationKey);
  const allExaminationsExpanded = collapsibleExaminationKeys.every((key) => expandedExaminations.has(key));
  const anyExaminationExpanded = collapsibleExaminationKeys.some((key) => expandedExaminations.has(key));
  const toggleExamination = (key: string) =>
    setExpandedExaminations((current) => {
      const next = new Set(current);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });

  const attributionRow = (item: ClinicalAttribution) => {
    const label = attributionLabel(item, lang);
    return label ? (
      <p className="mt-0.5 min-w-0 max-w-full break-words text-[11px] text-foreground">
        {tx("Назначил", "Verordnet von")}: {label}
      </p>
    ) : null;
  };

  return (
    <ClinicalSection<ClinicalExamination>
      icon={FileHeart}
      title={tx("Обследования", "Befunde")}
      sectionClassName="bg-card"
      rowClassName="border-border/40 bg-card"
      items={visibleExaminations}
      blank={blankExamination}
      isValid={(e) => e.title.trim() !== ""}
      canManage={canManage}
      tx={tx}
      onSave={async (next) => {
        const merged = activeSpecializationId
          ? mergeFilteredClinicalRecords(examinations, visibleExaminations, next)
          : next;
        await savePatientExaminations(patientId, merged);
        onExaminationsChange(merged);
      }}
      headerAction={
        collapsibleExaminationKeys.length >= 2 ? (
          <>
            <Button
              type="button"
              size="sm"
              variant="outline"
              className="h-8 rounded-lg"
              disabled={allExaminationsExpanded}
              onClick={() =>
                setExpandedExaminations((current) => new Set([...current, ...collapsibleExaminationKeys]))
              }
            >
              {tx("Развернуть все", "Alle aufklappen")}
            </Button>
            <Button
              type="button"
              size="sm"
              variant="outline"
              className="h-8 rounded-lg"
              disabled={!anyExaminationExpanded}
              onClick={() =>
                setExpandedExaminations((current) => {
                  const next = new Set(current);
                  for (const key of collapsibleExaminationKeys) next.delete(key);
                  return next;
                })
              }
            >
              {tx("Свернуть все", "Alle zuklappen")}
            </Button>
          </>
        ) : undefined
      }
      rowView={(e) => {
        const key = examinationKey(e);
        const hasDetails = Boolean(e.result?.trim());
        const open = hasDetails && expandedExaminations.has(key);
        const detailsId = `examination-befund-${key.replace(NON_ID_CHAR_RE, "-")}`;
        return (
          <div
            className="min-w-0 space-y-1"
            data-examination-row
            data-expanded={hasDetails ? String(open) : undefined}
          >
            <div className="flex min-w-0 flex-wrap items-center gap-1.5">
              {hasDetails ? (
                <button
                  type="button"
                  className="-ml-1 inline-flex min-w-0 max-w-full items-start gap-1 rounded text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                  aria-expanded={open}
                  aria-controls={detailsId}
                  aria-label={`${open ? tx("Свернуть", "Zuklappen") : tx("Развернуть", "Aufklappen")}: ${e.title}`}
                  onClick={() => toggleExamination(key)}
                >
                  <span className="mt-px inline-flex size-5 shrink-0 items-center justify-center rounded text-muted-foreground hover:bg-muted hover:text-foreground">
                    <ChevronRight className={cn("size-3.5 transition-transform", open && "rotate-90")} />
                  </span>
                  <span className="min-w-0 max-w-full break-words text-sm font-medium text-foreground">
                    {e.title}
                  </span>
                </button>
              ) : (
                <span className="min-w-0 max-w-full break-words text-sm font-medium text-foreground">
                  {e.title}
                </span>
              )}
              {e.performed_on ? (
                <span className={datePillClass}>
                  {formatAppDate(e.performed_on) || e.performed_on}
                </span>
              ) : null}
              <ClinicalRecordSource item={e} tx={tx} className="shrink-0" />
              {e.status === "pending" ? (
                <Badge variant="outline" className="rounded-full border-amber-300 bg-amber-50 text-[10px] text-amber-700">
                  {tx("Ожидается", "Ausstehend")}
                </Badge>
              ) : null}
            </div>
            {hasDetails ? (
              <div id={detailsId} hidden={!open} data-row-toggle-ignore className="cursor-auto">
                {open ? (
                  <ParagraphText
                    text={e.result}
                    className="pt-0.5 text-xs leading-relaxed text-foreground"
                  />
                ) : null}
              </div>
            ) : null}
            {(e.specializations ?? []).length > 0 ? (
              <div className="flex flex-wrap gap-1">
                {(e.specializations ?? []).map((item) => (
                  <span
                    key={item.id}
                    className="rounded-full border border-amber-300 bg-amber-50 px-2 py-0.5 text-[10px] font-semibold text-amber-700"
                  >
                    {specializationLabelForItem(item, lang === "de" ? "de" : "ru")}
                  </span>
                ))}
              </div>
            ) : null}
            {e.red_flags ? (
              <p className="min-w-0 max-w-full break-words rounded-md border border-rose-200 bg-rose-50 px-2 py-1 text-[11px] text-rose-800">
                <span className="font-semibold">
                  {tx("Тревожные признаки", "Warnzeichen")}:
                </span>{" "}
                {e.red_flags}
              </p>
            ) : null}
            {attributionRow(e)}
          </div>
        );
      }}
      form={(draft, set) => (
        <div className="space-y-2">
          <div className="grid gap-2 md:grid-cols-2">
            <Field label={tx("Тип", "Art")}>
              <NativeComboboxSelect
                value={draft.kind ?? ""}
                aria-label={tx("Тип", "Art")}
                className={inputClass}
                onChange={(e) => set({ kind: (e.target.value || null) as ClinicalExamination["kind"] })}
              >
                <option value="">—</option>
                <option value="sonography">Sonografie</option>
                <option value="lab">Labor</option>
                <option value="histology">Histologie</option>
                <option value="ecg">EKG</option>
                <option value="microbiology">Mikrobiologie</option>
                <option value="radiology">Röntgen</option>
                <option value="exam">{tx("Осмотр", "Untersuchung")}</option>
                <option value="other">{tx("Другое", "Sonstige")}</option>
              </NativeComboboxSelect>
            </Field>
            <Field label={tx("Статус", "Status")}>
              <NativeComboboxSelect
                value={draft.status}
                aria-label={tx("Статус", "Status")}
                className={inputClass}
                onChange={(e) => set({ status: e.target.value as ClinicalExamination["status"] })}
              >
                <option value="final">{tx("Готов", "Final")}</option>
                <option value="pending">{tx("Ожидается", "Ausstehend")}</option>
              </NativeComboboxSelect>
            </Field>
          </div>
          <div className="grid gap-2 md:grid-cols-2">
            <Field label={tx("Название", "Titel")}>
              <Input
                value={draft.title}
                onChange={(e) => set({ title: e.target.value })}
                className={inputClass}
                placeholder="Röntgen-Thorax"
              />
            </Field>
            <Field label={tx("Дата", "Datum")}>
              <Input
                type="date"
                value={draft.performed_on ?? ""}
                onChange={(e) => set({ performed_on: blankToNull(e.target.value) })}
                className={inputClass}
              />
            </Field>
          </div>
          <Field label={tx("Результат / Befund", "Befund")}>
            <textarea
              value={draft.result ?? ""}
              onChange={(e) => set({ result: blankToNull(e.target.value) })}
              rows={8}
              className={cn(inputClass, "h-auto min-h-[160px] resize-y py-2 leading-relaxed")}
              placeholder={tx("Описание результата", "Befundtext")}
            />
          </Field>
          <Field label={tx("Специализации", "Spezialisierungen")}>
            <ClinicalSpecializationsField
              ids={draft.specialization_ids ?? []}
              selected={draft.specializations ?? []}
              options={specializations}
              lang={lang}
              tx={tx}
              onChange={(specializationIds, selectedItems) =>
                set({
                  specialization_ids: specializationIds,
                  specializations: selectedItems,
                })
              }
            />
          </Field>
          <Field label={tx("Тревожные признаки", "Warnzeichen")}>
            <textarea
              value={draft.red_flags ?? ""}
              onChange={(e) => set({ red_flags: blankToNull(e.target.value) })}
              className={cn(inputClass, "h-24 py-2")}
              placeholder={tx(
                "Тревожные признаки и особые риски",
                "Warnzeichen und besondere Risiken",
              )}
            />
          </Field>
          <ProviderDoctorFields
            value={draft}
            providers={providers}
            allDoctors={allDoctors}
            tx={tx}
            onChange={(attr) => set(attr as Partial<ClinicalExamination>)}
          />
        </div>
      )}
    />
  );
}
