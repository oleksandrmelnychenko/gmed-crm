import { lazy, Suspense, useMemo, useState } from "react";
import { FlaskConical, Merge, TestTubes } from "lucide-react";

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
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import { toast } from "@/components/ui/toast";
import { CountBadge } from "@/components/ui-shell";
import { cn } from "@/lib/utils";
import { formatCount } from "@/lib/i18n/plural";
import type { PatientLabResult } from "../../../model/detail-resource-types";
import {
  PatientLabCorrectionMetadata,
  PatientLabResultDeleteAction,
  PatientLabResultEditAction,
} from "./lab-result-row-actions";
import { ClinicalRecordSource } from "../clinical-record-source";
import { LabResultsPdfAction } from "../lab-results-pdf-action";

import { Field } from "./clinical-primitives";
import {
  MEASUREMENT_WORDS,
  PARAMETER_WORDS,
  datePillClass,
  filterPatientLabResultsByPeriod,
  groupPatientLabResults,
  patientLabLatestDate,
  patientVitalDateTime,
  uiLang,
  type Bilingual,
} from "./helpers";

const LazyPatientLabMergeSheet = lazy(async () => {
  const mod = await import("../../sheets/patient-lab-merge-sheet");
  return { default: mod.PatientLabMergeSheet };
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
            {row.result_text}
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
            <span className="block font-medium text-foreground/80">{row.reference_text || "—"}</span>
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
  const [openGroups, setOpenGroups] = useState<Record<string, boolean>>({});

  const filteredLabResults = useMemo(
    () => filterPatientLabResultsByPeriod(
      labResults,
      labPeriodApplied.dateFrom,
      labPeriodApplied.dateTo,
    ),
    [labPeriodApplied.dateFrom, labPeriodApplied.dateTo, labResults],
  );

  const labResultGroups = useMemo(() => {
    return groupPatientLabResults(filteredLabResults);
  }, [filteredLabResults]);
  const allLabResultGroups = useMemo(() => groupPatientLabResults(labResults), [labResults]);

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
    const latestLabDate = patientLabLatestDate(labResults);
    onLabPeriodDraftChange({ dateFrom: latestLabDate, dateTo: latestLabDate });
    onLabPeriodAppliedChange({ dateFrom: "", dateTo: "" });
  }

  if (!canManage && labResults.length === 0) return null;

  return (
    <>
      <section className="rounded-xl border border-border/70 bg-card">
        <header className="flex flex-wrap items-center justify-between gap-3 border-b border-border/60 px-4 py-3">
          <div className="flex items-center gap-2">
            <h3 className="text-sm font-semibold text-foreground"><SectionHeading icon={TestTubes}>{tx("История анализов", "Laborverlauf")}</SectionHeading></h3>
            <CountBadge>{formatCount(uiLang(tx), labResultGroups.length, PARAMETER_WORDS)}</CountBadge>
          </div>
          <div className="flex flex-wrap items-center justify-end gap-2">
            {canManage && allLabResultGroups.length >= 2 ? (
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

        <div className="grid items-end gap-2.5 border-b border-border/50 bg-card px-3 py-3 sm:grid-cols-[minmax(150px,220px)_minmax(150px,220px)_auto]">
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
        </div>

        <div className="max-h-[680px] space-y-2 overflow-y-auto p-3">
          {labResultGroups.length === 0 ? (
            <div className="rounded-xl border border-dashed border-border/60 bg-muted/25 px-4 py-6 text-sm text-muted-foreground">
              {labResults.length === 0
                ? tx(
                    "Анализов пока нет. Загрузите лабораторный документ через OCR-билдер, чтобы создать историю.",
                    "Noch keine Laborwerte. Laden Sie einen Laborbefund über den OCR-Builder hoch, um den Verlauf anzulegen.",
                  )
                : tx(
                    "За выбранный период результатов нет.",
                    "Für den gewählten Zeitraum liegen keine Ergebnisse vor.",
                  )}
            </div>
          ) : null}
          {labResultGroups.map((group, groupIndex) => {
            const latest = group.rows[0];
            const groupKey = group.name.toLocaleLowerCase();
            const isOpen = openGroups[groupKey] ?? groupIndex === 0;
            return (
              <details
                key={groupKey}
                open={isOpen}
                onToggle={(event) => {
                  const nextOpen = event.currentTarget.open;
                  setOpenGroups((current) =>
                    current[groupKey] === nextOpen ? current : { ...current, [groupKey]: nextOpen },
                  );
                }}
                className="group overflow-hidden rounded-lg border border-border/60 bg-card [content-visibility:auto] [contain-intrinsic-size:auto_76px]"
              >
                <summary className="grid cursor-pointer list-none gap-2 px-3 py-2.5 sm:grid-cols-[minmax(220px,300px)_140px_minmax(0,1fr)_auto] sm:items-center [&::-webkit-details-marker]:hidden">
                  <div className="min-w-0">
                    <p className="truncate text-sm font-semibold text-foreground">{group.name}</p>
                    <div className="mt-1 flex flex-wrap items-center gap-1.5">
                      <span className="text-[11px] text-muted-foreground">
                        {formatCount(uiLang(tx), group.rows.length, MEASUREMENT_WORDS)}
                      </span>
                      <span className={datePillClass}>
                        {patientVitalDateTime(
                          latest.measured_at,
                          latest.measured_at,
                          latest.measured_at_precision,
                        )}
                      </span>
                    </div>
                  </div>
                  <div className="flex items-center">
                    <span className="font-mono text-sm font-semibold tabular-nums text-foreground">
                      {latest.result_text}{latest.unit ? ` ${latest.unit}` : ""}
                    </span>
                  </div>
                  <div className="flex items-center">
                    {latest.abnormal_flag !== "normal" && latest.abnormal_flag !== "unknown" ? (
                      <Badge variant="outline" className="border-rose-200 bg-rose-50 text-rose-700">
                        {tx("Отклонение", "Auffällig")}
                      </Badge>
                    ) : null}
                  </div>
                  <span aria-hidden className="text-xs text-muted-foreground transition-transform group-open:rotate-90">›</span>
                </summary>

                {isOpen ? (
                  <div className="border-t border-border/50 bg-muted/40 p-1.5">
                    <PatientLabHistoryTable
                      rows={group.rows}
                      storageKey={`patient-clinical:lab-history:${groupKey}`}
                      canManage={canManage}
                      tx={tx}
                      onEdit={setLabResultEditor}
                      onDelete={setLabResultDeleteTarget}
                    />
                  </div>
                ) : null}
              </details>
            );
          })}
        </div>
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
              <LazyPatientLabMergeSheet
                patientId={patientId}
                groups={allLabResultGroups}
                open={labMergeOpen}
                onOpenChange={setLabMergeOpen}
                onMerged={onReload}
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
