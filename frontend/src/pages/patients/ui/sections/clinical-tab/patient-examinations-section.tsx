import { useMemo, useState } from "react";
import { ChevronRight, FileHeart, Search } from "lucide-react";

import { ParagraphText } from "@/components/paragraph-text";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { formatAppDate } from "@/lib/app-time-zone";
import { cn } from "@/lib/utils";
import { examinationTypeOptions, useExaminationTypes } from "@/pages/patients/data/examination-types-store";
import {
  savePatientExaminations,
  type AllDoctorOption,
  type ClinicalAttribution,
  type ClinicalExamination,
} from "@/pages/patients/data/patient-clinical";
import { specializationLabelForItem } from "@/pages/providers/model/specialization-labels";
import type { ProviderSummary, SpecializationItem } from "@/pages/providers/model/types";
import { ClinicalRecordSource } from "../clinical-record-source";
import { ClinicalSpecializationsField } from "../clinical-specializations-field";
import { ProviderDoctorFields } from "../provider-doctor-fields";

import {
  examinationChoices,
  examinationTypeName,
  keepStoredOrder,
  organName,
  viewExaminations,
  type ExaminationOrder,
} from "../../../model/examination-view";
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
  providers: ProviderSummary[];
  allDoctors: AllDoctorOption[];
  specializations: SpecializationItem[];
  canManage: boolean;
  lang: "de" | "ru";
  tx: Bilingual;
  onExaminationsChange: (next: ClinicalExamination[]) => void;
}) {
  const [expandedExaminations, setExpandedExaminations] = useState<ReadonlySet<string>>(() => new Set());

  const [search, setSearch] = useState("");
  const [type, setType] = useState<string | null>(null);
  const [organ, setOrgan] = useState<string | null>(null);
  const [order, setOrder] = useState<ExaminationOrder>("newest");
  const types = useExaminationTypes();
  const choices = useMemo(() => examinationChoices(visibleExaminations, types), [types, visibleExaminations]);
  const organs = useMemo(
    () => examinationChoices(type ? viewExaminations(visibleExaminations, { search: "", type, organ: null }, "newest", lang, () => [], types).items : visibleExaminations).organs,
    [lang, type, types, visibleExaminations],
  );
  const view = useMemo(
    () => viewExaminations(visibleExaminations, { search, type, organ }, order, lang, (item) =>
      (item.specializations ?? []).map((entry) => specializationLabelForItem(entry, lang)), types),
    [lang, order, organ, search, type, types, visibleExaminations],
  );
  const pills = (
    label: string,
    entries: readonly (readonly [string, number])[],
    active: string | null,
    nameOf: (id: string) => string,
    choose: (id: string | null) => void,
  ) => entries.length > 1 || active ? (
    <div role="group" aria-label={label} className="flex flex-wrap items-center gap-1.5">
      <span className="w-14 shrink-0 text-xs font-semibold text-muted-foreground">{label}</span>
      {entries.map(([id, count]) => (
        <button
          key={id}
          type="button"
          aria-pressed={active === id}
          onClick={() => choose(active === id ? null : id)}
          className={cn(
            "inline-flex items-center gap-1.5 rounded-full border px-2.5 py-0.5 text-xs font-medium transition-colors pointer-coarse:min-h-10",
            active === id
              ? "border-primary bg-primary text-primary-foreground"
              : "border-border/70 bg-background text-muted-foreground hover:text-foreground",
          )}
        >
          {nameOf(id)}
          <span className="font-mono text-[11px] tabular-nums opacity-80">{count}</span>
        </button>
      ))}
    </div>
  ) : null;

  const collapsibleExaminationKeys = view.items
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
      items={view.items}
      groups={view.groups}
      groupOf={view.groupOf}
      count={
        <Badge variant="outline" className="rounded-full text-[11px]">
          {view.items.length === visibleExaminations.length ? view.items.length : `${view.items.length} / ${visibleExaminations.length}`}
        </Badge>
      }
      lead={visibleExaminations.length > 1 ? (
        <div className="space-y-2 pb-1.5" data-testid="examination-filters">
          <div className="flex flex-wrap items-center gap-2">
            <div className="relative min-w-48 flex-1">
              <Search aria-hidden="true" className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
              <Input
                type="search"
                data-readonly="exempt"
                value={search}
                onChange={(event) => setSearch(event.target.value)}
                placeholder={tx("Поиск по обследованиям", "Befunde durchsuchen")}
                aria-label={tx("Поиск по обследованиям", "Befunde durchsuchen")}
                className="h-8 rounded-lg bg-field pl-8"
              />
            </div>
            <NativeComboboxSelect
              value={order}
              aria-label={tx("Сортировка", "Sortierung")}
              className="h-8 w-52 max-w-full"
              onChange={(event) => setOrder(event.target.value as ExaminationOrder)}
            >
              <option value="newest">{tx("Сначала новые", "Neueste zuerst")}</option>
              <option value="oldest">{tx("Сначала старые", "Älteste zuerst")}</option>
              <option value="type">{tx("По типу", "Nach Art")}</option>
              <option value="specialization">{tx("По специализации", "Nach Spezialisierung")}</option>
              <option value="doctor">{tx("По врачу", "Nach Arzt")}</option>
              <option value="provider">{tx("По провайдеру", "Nach Provider")}</option>
            </NativeComboboxSelect>
          </div>
          {pills(tx("Тип", "Art"), choices.types, type, (id) => examinationTypeName(id, lang, types), (id) => {
            setType(id);
            setOrgan(null);
          })}
          {pills(tx("Орган", "Organ"), organs, organ, (id) => organName(id, lang), setOrgan)}
          {view.items.length === 0 ? (
            <p className="py-3 text-center text-xs text-muted-foreground">{tx("Ничего не найдено", "Nichts gefunden")}</p>
          ) : null}
        </div>
      ) : undefined}
      blank={blankExamination}
      isValid={(e) => e.title.trim() !== ""}
      canManage={canManage}
      tx={tx}
      onSave={async (next) => {
        const merged = keepStoredOrder(examinations, view.items, next);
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
              {e.kind ? (
                <Badge variant="outline" className="rounded-full text-[10px]">{examinationTypeName(e.kind, lang, types)}</Badge>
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
                {examinationTypeOptions(types, draft.kind, lang).map((option) => (
                  <option key={option.value} value={option.value}>{option.label}</option>
                ))}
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
