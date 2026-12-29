import { lazy, Suspense, useMemo, useState } from "react";
import { FlaskConical, Merge, Droplet, X } from "lucide-react";

import { DataTable } from "@/components/data-table/data-table";
import type { ColumnDef } from "@/components/data-table/types";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import { toast } from "@/components/ui/toast";
import { CountBadge } from "@/components/ui-shell";
import { cn } from "@/lib/utils";
import { formatAppDate } from "@/lib/app-time-zone";
import { formatLabReference, formatLabResult } from "../../../model/lab-format";
import { formatCount } from "@/lib/i18n/plural";
import type { PatientLabResult } from "../../../model/detail-resource-types";
import {
  PatientLabCorrectionMetadata,
  PatientLabResultDeleteAction,
  PatientLabResultEditAction,
} from "./lab-result-row-actions";
import { ClinicalRecordSource } from "../clinical-record-source";
import { LabResultsPdfAction } from "../lab-results-pdf-action";

import { saveLabUnit, splitLabAnalyte, useLabCategories, useLabUnits } from "../../../data/lab-categories-store";
import { labAnalyteKey } from "../../../model/lab-categories";
import { labUnitChoices } from "../../../model/lab-units";
import { LabCategorySelect } from "../../lab-category-select";

import { Field } from "./clinical-primitives";
import { LabMatrix } from "./lab-matrix";
import { buildLabMatrix, isAbnormal } from "./lab-matrix-model";
import {
  PARAMETER_WORDS,
  datePillClass,
  filterPatientLabResultsByPeriod,
  groupPatientLabResults,
  patientLabWholePeriod,
  patientVitalDateTime,
  uiLang,
  type Bilingual,
} from "./helpers";

const LazyLabMergeSheet = lazy(async () => {
  const mod = await import("../../sheets/patient-lab-merge-sheet");
  return { default: mod.LabMergeSheet };
});

const LazyPatientLabResultEditSheet = lazy(async () => {
  const mod = await import("../../sheets/patient-lab-result-edit-sheet");
  return { default: mod.PatientLabResultEditSheet };
});

const LazyPatientLabResultDeleteSheet = lazy(async () => {
  const mod = await import("../../sheets/patient-lab-result-edit-sheet");
  return { default: mod.PatientLabResultDeleteSheet };
});

function PatientLabHistoryTable({
  rows,
  storageKey,
  canManage,
  tx,
  onEdit,
  onDelete,
}: {
  rows: PatientLabResult[];
  storageKey: string;
  canManage: boolean;
  tx: Bilingual;
  onEdit: (row: PatientLabResult) => void;
  onDelete: (row: PatientLabResult) => void;
}) {
  const [notePreview, setNotePreview] = useState<PatientLabResult | null>(null);
  const columns = useMemo<ColumnDef<PatientLabResult>[]>(
    () => [
      {
        id: "measured_at",
        label: tx("Дата", "Datum"),
        accessor: (row) => row.measured_at,
        width: 180,
        pinned: "left",
        required: true,
        render: (row) => (
          <span className={datePillClass}>
            {patientVitalDateTime(row.measured_at, row.measured_at, row.measured_at_precision)}
          </span>
        ),
      },
      {
        id: "result",
        label: tx("Значение", "Wert"),
        accessor: (row) => row.result_text,
        width: 105,
        align: "left",
        render: (row) => (
          <span
            className={cn(
              "font-mono font-semibold tabular-nums",
              row.abnormal_flag === "normal" && "text-emerald-700",
              (row.abnormal_flag === "low"
                || row.abnormal_flag === "high"
                || row.abnormal_flag === "abnormal")
                && "text-rose-700",
            )}
          >
            {formatLabResult(row, uiLang(tx))}
          </span>
        ),
      },
      {
        id: "unit",
        label: tx("Единица", "Einheit"),
        accessor: (row) => row.unit,
        width: 105,
        render: (row) => <span className="text-muted-foreground">{row.unit || "—"}</span>,
      },
      {
        id: "reference",
        label: tx("Референс", "Referenz"),
        accessor: (row) => `${row.reference_text ?? ""} ${row.interpretation_note ?? ""}`.trim(),
        width: 280,
        cellClassName: "whitespace-normal",
        render: (row) => (
          <div className="min-w-0 space-y-1 text-muted-foreground">
            <span className="block font-medium text-foreground/80">{formatLabReference(row.reference_text, uiLang(tx)) || "—"}</span>
            {row.interpretation_note ? (
              <button
                type="button"
                className="block max-w-full truncate text-left text-[11px] font-medium leading-4 text-blue-700 hover:text-blue-800 hover:underline"
                title={row.interpretation_note}
                onClick={(event) => {
                  event.stopPropagation();
                  setNotePreview(row);
                }}
              >
                {tx("Примечание лаборатории", "Laborhinweis")}
              </button>
            ) : null}
          </div>
        ),
      },
      {
        id: "laboratory",
        label: tx("Лаборатория", "Labor"),
        accessor: (row) => row.laboratory_name,
        width: 180,
        cellClassName: "whitespace-normal",
        render: (row) => (
          <span className={cn("block truncate", !row.laboratory_name && "text-muted-foreground")} title={row.laboratory_name ?? undefined}>
            {row.laboratory_name ?? tx("Не указана", "Nicht angegeben")}
          </span>
        ),
      },
      {
        id: "document",
        label: tx("Документ", "Dokument"),
        accessor: (row) => row.source_document_name,
        width: 320,
        cellClassName: "whitespace-normal",
        render: (row) => (
          <div className="min-w-0 space-y-0.5 text-muted-foreground">
            <ClinicalRecordSource item={row} tx={tx} />
            <div className="flex min-w-0 items-center gap-x-2 whitespace-nowrap text-[10px]">
              {row.source_country ? <span className="shrink-0">{row.source_country}</span> : null}
              {row.document_analyte_name && row.document_analyte_name.trim() !== row.analyte_name.trim() ? (
                <span className="min-w-0 truncate font-medium text-foreground" title={`${tx("В документе", "Im Dokument")}: ${row.document_analyte_name}`}>{row.document_analyte_name}</span>
              ) : null}
              {row.recorded_by_name ? (
                <span className="min-w-0 truncate" title={row.recorded_by_name}>
                  {tx("Внёс", "Erfasst von")}: {row.recorded_by_name}
                </span>
              ) : null}
              <PatientLabCorrectionMetadata item={row} tx={tx} />
            </div>
          </div>
        ),
      },
    ],
    [tx],
  );

  return (
    <>
      <DataTable
        rows={rows}
        columns={columns}
        rowId={(row) => row.id}
        storageKey={storageKey}
        density="compact"
        disableRowHover
        rowHeightOverrides={{ comfortable: 56, compact: 48, condensed: 42 }}
        rowActions={canManage ? (row) => (
          <div className="flex items-center justify-end gap-1">
            <PatientLabResultEditAction
              label={tx("Исправить", "Korrigieren")}
              onEdit={() => onEdit(row)}
            />
            <PatientLabResultDeleteAction
              label={tx("Удалить", "Löschen")}
              onDelete={() => onDelete(row)}
            />
          </div>
        ) : undefined}
        rowActionsLabel={tx("Действия", "Aktionen")}
        rowActionsWidth={72}
        className="w-full min-w-0 shadow-none"
      />

      {notePreview ? (
        <Dialog open onOpenChange={(open) => !open && setNotePreview(null)}>
          <DialogContent className="max-h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] overflow-y-auto sm:max-w-xl">
            <DialogHeader>
              <DialogTitle><SectionHeading icon={FlaskConical}>{tx("Примечание лаборатории", "Laborhinweis")}</SectionHeading></DialogTitle>
              <DialogDescription>
                {[notePreview.analyte_name, notePreview.reference_text].filter(Boolean).join(" · ")}
              </DialogDescription>
            </DialogHeader>
            <div className="whitespace-pre-line rounded-xl border border-blue-100 bg-blue-50/60 p-4 text-sm leading-6 text-slate-700">
              {notePreview.interpretation_note}
            </div>
          </DialogContent>
        </Dialog>
      ) : null}
    </>
  );
}

/** The unit an analyte is shown in, for all patients; its documents keep what they print. */
function LabUnitSelect({ name, rows, chosen, tx }: {
  name: string;
  rows: readonly PatientLabResult[];
  chosen: string | undefined;
  tx: Bilingual;
}) {
  const [busy, setBusy] = useState(false);
  const choices = labUnitChoices(name, [
    chosen,
    ...rows.filter((row) => labAnalyteKey(row.analyte_name) === labAnalyteKey(name)).map((row) => row.unit),
  ]);
  if (choices.length < 2 && !chosen) return null;
  async function change(unit: string) {
    setBusy(true);
    try {
      await saveLabUnit(name, unit || null);
    } catch (error) {
      toast.error(error instanceof Error ? error.message : tx("Не удалось сохранить", "Speichern fehlgeschlagen"));
    } finally {
      setBusy(false);
    }
  }
  return (
    <span className="flex items-center gap-2">
      {tx("Единица", "Einheit")}
      <NativeComboboxSelect
        value={chosen ?? ""}
        disabled={busy}
        aria-label={`${tx("Единица", "Einheit")}: ${name}`}
        className="w-44 max-w-full px-2 font-medium md:h-7 md:rounded-md md:py-0 md:text-xs"
        onChange={(event) => void change(event.target.value)}
      >
        <option value="">{tx("Как в документе", "Wie im Dokument")}</option>
        {choices.map((unit) => <option key={unit} value={unit}>{unit}</option>)}
      </NativeComboboxSelect>
    </span>
  );
}

export function PatientLabHistorySection({
  patientId,
  labResults,
  labPeriodDraft,
  labPeriodApplied,
  canManage,
  tx,
  onLabPeriodDraftChange,
  onLabPeriodAppliedChange,
  onLabResultsChange,
  onReload,
}: {
  patientId: string;
  labResults: PatientLabResult[];
  labPeriodDraft: { dateFrom: string; dateTo: string };
  labPeriodApplied: { dateFrom: string; dateTo: string };
  canManage: boolean;
  tx: Bilingual;
  onLabPeriodDraftChange: (
    updater:
      | { dateFrom: string; dateTo: string }
      | ((current: { dateFrom: string; dateTo: string }) => { dateFrom: string; dateTo: string }),
  ) => void;
  onLabPeriodAppliedChange: (next: { dateFrom: string; dateTo: string }) => void;
  onLabResultsChange: (updater: (current: PatientLabResult[]) => PatientLabResult[]) => void;
  onReload: () => void;
}) {
  const [labResultEditor, setLabResultEditor] = useState<PatientLabResult | null>(null);
  const [labResultDeleteTarget, setLabResultDeleteTarget] = useState<PatientLabResult | null>(null);
  const [labMergeOpen, setLabMergeOpen] = useState(false);
  const [selectedRows, setSelectedRows] = useState<ReadonlyMap<string, string>>(new Map());
  const selectedNames = [...new Set(selectedRows.values())];
  const [splitting, setSplitting] = useState(false);

  async function splitName(name: string) {
    setSplitting(true);
    try {
      await splitLabAnalyte(name);
      onReload();
    } catch (error) {
      toast.error(error instanceof Error ? error.message : tx("Не удалось сохранить", "Speichern fehlgeschlagen"));
    } finally {
      setSplitting(false);
    }
  }
  const [search, setSearch] = useState("");
  const [abnormalOnly, setAbnormalOnly] = useState(false);
  const decisions = useLabCategories();
  const units = useLabUnits();
  const [category, setCategory] = useState<string | null>(null);
  const [closedPanels, setClosedPanels] = useState<ReadonlySet<string>>(new Set());

  const filteredLabResults = useMemo(
    () => filterPatientLabResultsByPeriod(
      labResults,
      labPeriodApplied.dateFrom,
      labPeriodApplied.dateTo,
    ),
    [labPeriodApplied.dateFrom, labPeriodApplied.dateTo, labResults],
  );

  const matrix = useMemo(() => {
    const whole = buildLabMatrix(filteredLabResults, uiLang(tx), decisions, units);
    const query = search.trim().toLocaleLowerCase();
    if (!query && !abnormalOnly && !category) return whole;
    const panels = whole.panels
      .filter((panel) => !category || panel.key === category)
      .map((panel) => ({
        ...panel,
        rows: panel.rows.filter((row) =>
          (!query || row.name.toLocaleLowerCase().includes(query)) && (!abnormalOnly || row.results.some(isAbnormal))),
      }))
      .filter((panel) => panel.rows.length > 0);
    return { ...whole, panels, rowCount: panels.reduce((sum, panel) => sum + panel.rows.length, 0) };
  }, [abnormalOnly, category, decisions, filteredLabResults, search, tx, units]);
  const categories = useMemo(
    () => buildLabMatrix(filteredLabResults, uiLang(tx), decisions, units).panels,
    [decisions, filteredLabResults, tx, units],
  );
  const mergeGroups = useMemo(() => groupPatientLabResults(labResults).map(({ name, rows }) => ({
    name,
    detail: `${rows.length} · ${formatAppDate(rows[0].measured_at)}`,
    value: [rows[0].result_text, rows[0].unit?.trim()].filter(Boolean).join(" "),
    units: [...new Set(rows.map((row) => row.unit?.trim() ?? "").filter(Boolean))],
  })), [labResults]);

  const labPeriodIsApplied = Boolean(labPeriodApplied.dateFrom || labPeriodApplied.dateTo);

  function applyLabPeriod() {
    if (!labPeriodDraft.dateFrom || !labPeriodDraft.dateTo) return;
    if (labPeriodDraft.dateFrom > labPeriodDraft.dateTo) {
      toast.error(tx("Дата начала должна быть не позже даты окончания.", "Das Startdatum darf nicht nach dem Enddatum liegen."));
      return;
    }
    onLabPeriodAppliedChange(labPeriodDraft);
  }

  function resetLabPeriod() {
    onLabPeriodDraftChange(patientLabWholePeriod(labResults));
    onLabPeriodAppliedChange({ dateFrom: "", dateTo: "" });
  }

  if (!canManage && labResults.length === 0) return null;

  /** What the documents call this analyte besides its name here. */
  const joinedNames = (rows: readonly PatientLabResult[]) => [...new Set(
    rows
      .filter((row) => row.document_analyte_name && labAnalyteKey(row.document_analyte_name) !== labAnalyteKey(row.analyte_name))
      .map((row) => String(row.document_analyte_name).trim()),
  )];

  return (
    <>
      <section className="rounded-xl border border-border/70 bg-card">
        <header className="flex flex-wrap items-center justify-between gap-3 border-b border-border/60 px-4 py-3">
          <div className="flex items-center gap-2">
            <h3 className="text-sm font-semibold text-foreground"><SectionHeading icon={Droplet}>{tx("История анализов", "Laborverlauf")}</SectionHeading></h3>
            <CountBadge>{formatCount(uiLang(tx), matrix.rowCount, PARAMETER_WORDS)}</CountBadge>
          </div>
          <div className="flex flex-wrap items-center justify-end gap-2">
            {canManage && mergeGroups.length >= 2 ? (
              <Button
                type="button"
                size="sm"
                variant="outline"
                className="h-8 gap-1.5 rounded-lg"
                onClick={() => setLabMergeOpen(true)}
              >
                <Merge className="size-3.5" />
                {tx("Объединить", "Zusammenführen")}
              </Button>
            ) : null}
            <LabResultsPdfAction patientId={patientId} hasResults={labResults.length > 0} />
            <Badge variant="outline" className="rounded-full border-cyan-200 bg-cyan-50 text-cyan-800">
              {filteredLabResults.length}
              {labPeriodIsApplied ? ` / ${labResults.length}` : ""} {tx("результатов", "Ergebnisse")}
            </Badge>
          </div>
        </header>

        <div className="grid items-end gap-2.5 border-b border-border/50 bg-card px-3 py-3 sm:grid-cols-[minmax(140px,170px)_minmax(140px,170px)_auto_minmax(160px,1fr)_auto]">
          <Field label={tx("С", "Von")}>
            <Input
              data-readonly="exempt"
              type="date"
              value={labPeriodDraft.dateFrom}
              max={labPeriodDraft.dateTo || undefined}
              onChange={(event) => onLabPeriodDraftChange((current) => ({
                ...current,
                dateFrom: event.target.value,
              }))}
              className="h-9 rounded-lg border-border/60 bg-field"
            />
          </Field>
          <Field label={tx("По", "Bis")}>
            <Input
              data-readonly="exempt"
              type="date"
              value={labPeriodDraft.dateTo}
              min={labPeriodDraft.dateFrom || undefined}
              onChange={(event) => onLabPeriodDraftChange((current) => ({
                ...current,
                dateTo: event.target.value,
              }))}
              className="h-9 rounded-lg border-border/60 bg-field"
            />
          </Field>
          <div className="flex flex-wrap items-center gap-2 sm:flex-nowrap">
            <Button
              type="button"
              size="sm"
              className="h-9 rounded-lg px-4"
              disabled={!labPeriodDraft.dateFrom || !labPeriodDraft.dateTo || labResults.length === 0}
              onClick={applyLabPeriod}
            >
              {tx("Выполнить", "Anwenden")}
            </Button>
            <Button
              type="button"
              size="sm"
              variant="outline"
              className="h-9 rounded-lg px-4"
              disabled={labResults.length === 0}
              onClick={resetLabPeriod}
            >
              {tx("Сбросить", "Zurücksetzen")}
            </Button>
          </div>
          <Field label={tx("Показатель", "Parameter")}>
            <Input
              data-readonly="exempt"
              type="search"
              value={search}
              placeholder={tx("Поиск", "Suche")}
              onChange={(event) => setSearch(event.target.value)}
              className="h-9 rounded-lg border-border/60 bg-field"
            />
          </Field>
          <Button
            type="button"
            size="sm"
            variant={abnormalOnly ? "default" : "outline"}
            className="h-9 rounded-lg px-4"
            aria-pressed={abnormalOnly}
            onClick={() => setAbnormalOnly((current) => !current)}
          >
            {tx("Только отклонения", "Nur auffällige")}
          </Button>
        </div>

        {categories.length > 1 ? (
          <div className="flex flex-wrap items-center gap-1.5 border-b border-border/50 px-3 py-2.5" data-testid="lab-categories">
            {[{ key: null, name: tx("Все категории", "Alle Kategorien"), count: categories.reduce((sum, panel) => sum + panel.rows.length, 0), abnormal: 0 },
              ...categories.map((panel) => ({ key: panel.key, name: panel.name ?? tx("Без категории", "Ohne Kategorie"), count: panel.rows.length, abnormal: panel.abnormal }))].map((pill) => (
              <button
                key={pill.key ?? "all"}
                type="button"
                aria-pressed={category === pill.key}
                onClick={() => setCategory(category === pill.key ? null : pill.key)}
                className={cn(
                  "inline-flex shrink-0 items-center gap-1.5 rounded-full border px-2.5 py-1 text-xs font-medium transition-colors pointer-coarse:min-h-10",
                  category === pill.key
                    ? "border-primary bg-primary text-primary-foreground"
                    : "border-border/70 bg-background text-muted-foreground hover:text-foreground",
                )}
              >
                {pill.name}
                <span className="font-mono text-[11px] tabular-nums opacity-80">{pill.count}</span>
                {pill.abnormal > 0 && category !== pill.key ? <span aria-hidden="true" className="size-1.5 rounded-full bg-rose-500" /> : null}
              </button>
            ))}
            <span className="ml-auto flex gap-2">
              <Button type="button" size="sm" variant="outline" className="h-8 rounded-lg" disabled={closedPanels.size === 0} onClick={() => setClosedPanels(new Set())}>
                {tx("Развернуть все", "Alle aufklappen")}
              </Button>
              <Button type="button" size="sm" variant="outline" className="h-8 rounded-lg" disabled={categories.every((panel) => closedPanels.has(panel.key))} onClick={() => setClosedPanels(new Set(categories.map((panel) => panel.key)))}>
                {tx("Свернуть все", "Alle zuklappen")}
              </Button>
            </span>
          </div>
        ) : null}

        {canManage && selectedRows.size > 0 ? (
          <div className="flex flex-wrap items-center gap-2 border-b border-border/50 bg-primary/5 px-3 py-2 text-sm" data-testid="lab-selection">
            <span className="font-semibold text-foreground">{tx("Выбрано", "Ausgewählt")}: {selectedRows.size}</span>
            <span className="min-w-0 flex-1 basis-40 truncate text-muted-foreground" title={selectedNames.join(" · ")}>{selectedNames.join(" · ")}</span>
            <Button type="button" size="sm" className="h-8 gap-1.5 rounded-lg" disabled={selectedNames.length < 2} onClick={() => setLabMergeOpen(true)}>
              <Merge className="size-3.5" />
              {tx("Объединить", "Zusammenführen")}
            </Button>
            <Button type="button" size="sm" variant="outline" className="h-8 rounded-lg" onClick={() => setSelectedRows(new Map())}>
              {tx("Снять выбор", "Auswahl aufheben")}
            </Button>
          </div>
        ) : null}

        {matrix.rowCount === 0 ? (
          <div className="m-3 rounded-xl border border-dashed border-border/60 bg-muted/25 px-4 py-6 text-sm text-muted-foreground">
            {labResults.length === 0
              ? tx("Анализов пока нет.", "Noch keine Laborwerte.")
              : tx("Ничего не найдено.", "Keine Ergebnisse gefunden.")}
          </div>
        ) : (
          <LabMatrix
            matrix={matrix}
            tx={tx}
            closedPanels={closedPanels}
            onClosedPanelsChange={setClosedPanels}
            selected={canManage ? new Set(selectedRows.keys()) : undefined}
            onToggleSelected={(row) => setSelectedRows((current) => {
              const next = new Map(current);
              if (!next.delete(row.key)) next.set(row.key, row.name);
              return next;
            })}
            renderDetails={(row) => (
              <>
              {canManage ? (
                <div className="flex flex-wrap items-center gap-2 px-1.5 pt-1 pb-2 text-xs font-semibold text-muted-foreground">
                  {tx("Категория", "Kategorie")}
                  <LabCategorySelect analyteName={row.latest.analyte_name} unit={row.latest.unit} panel={row.latest.panel} className="w-56 max-w-full px-2 font-medium md:h-7 md:rounded-md md:py-0 md:text-xs" />
                  <LabUnitSelect name={row.latest.analyte_name} rows={labResults} chosen={units.get(labAnalyteKey(row.latest.analyte_name))} tx={tx} />
                  {joinedNames(row.results).map((name) => (
                    <span key={name} className="inline-flex items-center gap-1 rounded-full border border-border/60 bg-card py-0.5 pr-1 pl-2 font-normal text-foreground">
                      {name}
                      <button
                        type="button"
                        disabled={splitting}
                        className="rounded-full p-0.5 text-muted-foreground hover:text-destructive"
                        aria-label={`${tx("Отделить", "Trennen")}: ${name}`}
                        title={tx("Отделить", "Trennen")}
                        onClick={() => void splitName(name)}
                      >
                        <X className="size-3" aria-hidden="true" />
                      </button>
                    </span>
                  ))}
                </div>
              ) : null}
              <PatientLabHistoryTable
                rows={row.results}
                storageKey={`patient-clinical:lab-history:${row.key}`}
                canManage={canManage}
                tx={tx}
                onEdit={setLabResultEditor}
                onDelete={setLabResultDeleteTarget}
              />
              </>
            )}
          />
        )}
      </section>

      {canManage ? (
        <>
          {labResultEditor ? (
            <Suspense fallback={null}>
              <LazyPatientLabResultEditSheet
                patientId={patientId}
                item={labResultEditor}
                open
                onOpenChange={(open) => {
                  if (!open) setLabResultEditor(null);
                }}
                onSaved={(updated) => {
                  onLabResultsChange((current) =>
                    current.map((item) => (item.id === updated.id ? updated : item)),
                  );
                  setLabResultEditor(null);
                }}
              />
            </Suspense>
          ) : null}
          {labMergeOpen ? (
            <Suspense fallback={null}>
              <LazyLabMergeSheet
                groups={mergeGroups}
                open={labMergeOpen}
                onOpenChange={setLabMergeOpen}
                initialNames={selectedNames}
                onMerged={() => {
                  setSelectedRows(new Map());
                  onReload();
                }}
              />
            </Suspense>
          ) : null}
          {labResultDeleteTarget ? (
            <Suspense fallback={null}>
              <LazyPatientLabResultDeleteSheet
                patientId={patientId}
                item={labResultDeleteTarget}
                open
                onOpenChange={(open) => {
                  if (!open) setLabResultDeleteTarget(null);
                }}
                onDeleted={(labResultId) => {
                  onLabResultsChange((current) => current.filter((item) => item.id !== labResultId));
                  setLabResultDeleteTarget(null);
                }}
              />
            </Suspense>
          ) : null}
        </>
      ) : null}
    </>
  );
}
