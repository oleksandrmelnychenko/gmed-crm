import { lazy, Suspense, useMemo, useState } from "react";
import { Activity, Gauge, Pencil, Plus, Trash2 } from "lucide-react";

import { DataTable } from "@/components/data-table/data-table";
import type { ColumnDef } from "@/components/data-table/types";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { SectionHeading } from "@/components/ui/section-heading";
import { toast } from "@/components/ui/toast";
import { CountBadge, EmptyCell } from "@/components/ui-shell";
import { apiFetch } from "@/lib/api";
import type { Lang } from "@/lib/i18n";
import { formatCount } from "@/lib/i18n/plural";
import type {
  PatientRiskScore,
  PatientVitalMeasurement,
} from "../../../model/detail-resource-types";
import { runWithFinally } from "../../../model/async-task";
import { glucoseIn } from "../../portal-vitals-model";
import { ClinicalRecordSource } from "../clinical-record-source";

import {
  SCORE_WORDS,
  VITALS_ENTRY_WORDS,
  datePillClass,
  formatVitalNumber,
  patientRiskScoreTypeLabel,
  patientVitalDateTime,
  patientVitalIsImported,
  uiLang,
  type Bilingual,
} from "./helpers";

const loadPatientVitalsSheet = () => import("../../sheets/patient-vitals-sheet");
const loadPatientRiskScoreSheet = () => import("../../sheets/patient-risk-score-sheet");

const LazyPatientVitalsSheet = lazy(async () => {
  const mod = await loadPatientVitalsSheet();
  return { default: mod.PatientVitalsSheet };
});

const LazyPatientRiskScoreSheet = lazy(async () => {
  const mod = await loadPatientRiskScoreSheet();
  return { default: mod.PatientRiskScoreSheet };
});

function PatientVitalsHistoryTable({
  rows,
  canManage,
  tx,
  onEdit,
  onDelete,
}: {
  rows: PatientVitalMeasurement[];
  canManage: boolean;
  tx: Bilingual;
  onEdit: (row: PatientVitalMeasurement) => void;
  onDelete: (row: PatientVitalMeasurement) => void;
}) {
  const notSet = tx("Не указано", "Nicht gesetzt");
  const value = (number: number | null | undefined, suffix = "", maximumFractionDigits = 1) => {
    const formatted = formatVitalNumber(number, { maximumFractionDigits });
    return formatted ? `${formatted}${suffix}` : "—";
  };
  const columns = useMemo<ColumnDef<PatientVitalMeasurement>[]>(
    () => ([
      {
        id: "measured_at",
        label: tx("Дата", "Datum"),
        accessor: (row) => row.measured_at,
        width: 180,
        render: (row) => (
          <span className={datePillClass}>
            {patientVitalDateTime(row.measured_at, notSet, row.measured_at_precision)}
          </span>
        ),
      },
      {
        id: "blood_pressure",
        label: tx("АД", "RR"),
        accessor: (row) => row.bp_systolic,
        width: 100,
        align: "right",
        render: (row) => (
          <span className="font-mono tabular-nums">
            {row.bp_systolic != null && row.bp_diastolic != null
              ? `${value(row.bp_systolic, "", 0)}/${value(row.bp_diastolic, "", 0)}`
              : "—"}
          </span>
        ),
      },
      {
        id: "heart_rate",
        label: tx("ЧСС", "Herzfrequenz"),
        accessor: (row) => row.heart_rate,
        width: 100,
        align: "right",
        render: (row) => <span className="font-mono tabular-nums">{value(row.heart_rate, "", 0)}</span>,
      },
      {
        id: "temperature",
        label: tx("Темп.", "Temp."),
        accessor: (row) => row.temperature_c,
        width: 100,
        align: "right",
        render: (row) => <span className="font-mono tabular-nums">{value(row.temperature_c, " °C")}</span>,
      },
      {
        id: "oxygen_saturation",
        label: "SpO₂",
        accessor: (row) => row.oxygen_saturation,
        width: 90,
        align: "right",
        render: (row) => <span className="font-mono tabular-nums">{value(row.oxygen_saturation, " %")}</span>,
      },
      {
        id: "respiratory_rate",
        label: tx("ЧД", "AF"),
        accessor: (row) => row.respiratory_rate,
        width: 90,
        align: "right",
        render: (row) => <span className="font-mono tabular-nums">{value(row.respiratory_rate, " /min", 0)}</span>,
      },
      {
        id: "weight",
        label: tx("Вес", "Gewicht"),
        accessor: (row) => row.weight_kg,
        width: 100,
        align: "right",
        render: (row) => <span className="font-mono tabular-nums">{value(row.weight_kg, " kg")}</span>,
      },
      {
        id: "height",
        label: tx("Рост", "Größe"),
        accessor: (row) => row.height_cm,
        width: 100,
        align: "right",
        render: (row) => <span className="font-mono tabular-nums">{value(row.height_cm, " cm")}</span>,
      },
      {
        id: "bmi",
        label: "BMI",
        accessor: (row) => row.bmi,
        width: 80,
        align: "right",
        render: (row) => <span className="font-mono tabular-nums">{value(row.bmi)}</span>,
      },
      {
        id: "glucose",
        label: tx("Сахар", "Blutzucker"),
        accessor: (row) => row.glucose_mmol,
        width: 130,
        align: "right",
        render: (row) => row.glucose_mmol == null ? <span>—</span> : (
          <span className="block font-mono tabular-nums leading-tight">
            {formatVitalNumber(glucoseIn("mmol", row.glucose_mmol))} mmol/l
            <span className="block text-[11px] text-muted-foreground">{glucoseIn("mgdl", row.glucose_mmol)} mg/dl</span>
          </span>
        ),
      },
      {
        id: "steps",
        label: tx("Шаги", "Schritte"),
        accessor: (row) => row.steps,
        width: 90,
        align: "right",
        render: (row) => <span className="font-mono tabular-nums">{value(row.steps, "", 0)}</span>,
      },
      {
        id: "sleep",
        label: tx("Сон", "Schlaf"),
        accessor: (row) => row.sleep_hours,
        width: 90,
        align: "right",
        render: (row) => <span className="font-mono tabular-nums">{value(row.sleep_hours, tx(" ч", " Std."))}</span>,
      },
      {
        id: "waist",
        label: tx("Талия", "Taille"),
        accessor: (row) => row.waist_cm,
        width: 100,
        align: "right",
        render: (row) => <span className="font-mono tabular-nums">{value(row.waist_cm, " cm")}</span>,
      },
      {
        id: "source",
        label: tx("Источник", "Quelle"),
        accessor: (row) => row.source_document_name ?? row.recorded_by_name,
        width: 300,
        cellClassName: "whitespace-normal",
        render: (row) => (
          <div className="min-w-0 text-muted-foreground">
            <ClinicalRecordSource item={row} tx={tx} />
            {row.recorded_by_name ? (
              <p className="truncate text-[10px]" title={row.recorded_by_name}>
                {tx("Внёс", "Erfasst von")}: {row.recorded_by_name}
              </p>
            ) : null}
            {row.notes ? <p className="truncate text-[11px]" title={row.notes}>{row.notes}</p> : null}
          </div>
        ),
      },
    ] satisfies ColumnDef<PatientVitalMeasurement>[])
      // Nobody measures everything: a column stands only where there is a value.
      .filter((column) => column.id === "source" || rows.some((row) => column.accessor(row) != null)),
    [notSet, rows, tx],
  );

  return (
    <DataTable
      rows={rows}
      columns={columns}
      rowId={(row) => row.id}
      density="compact"
      disableRowHover
      rowHeightOverrides={{ comfortable: 56, compact: 50, condensed: 42 }}
      rowActions={canManage ? (row) => (
        patientVitalIsImported(row) ? null : (
          <>
            <Button
              type="button"
              size="icon-sm"
              variant="ghost"
              className="size-7 rounded-md p-0"
              aria-label={tx("Редактировать", "Bearbeiten")}
              title={tx("Редактировать", "Bearbeiten")}
              onClick={() => onEdit(row)}
            >
              <Pencil className="size-3.5" />
            </Button>
            <Button
              type="button"
              size="icon-sm"
              variant="ghost"
              className="size-7 rounded-md p-0 text-destructive"
              aria-label={tx("Удалить показатель", "Vitalwert löschen")}
              title={tx("Удалить показатель", "Vitalwert löschen")}
              onClick={() => onDelete(row)}
            >
              <Trash2 className="size-3.5" />
            </Button>
          </>
        )
      ) : undefined}
      rowActionsLabel={tx("Действия", "Aktionen")}
      rowActionsWidth={72}
      className="rounded-lg border-border/60 bg-card shadow-none"
    />
  );
}

function PatientRiskScoresTable({
  rows,
  canManage,
  tx,
  onEdit,
  onDelete,
}: {
  rows: PatientRiskScore[];
  canManage: boolean;
  tx: Bilingual;
  onEdit: (row: PatientRiskScore) => void;
  onDelete: (row: PatientRiskScore) => void;
}) {
  const notSet = tx("Не указано", "Nicht gesetzt");
  const columns = useMemo<ColumnDef<PatientRiskScore>[]>(
    () => [
      {
        id: "computed_at",
        label: tx("Дата", "Datum"),
        accessor: (row) => row.computed_at,
        width: 180,
        render: (row) => (
          <span className={datePillClass}>{patientVitalDateTime(row.computed_at, notSet)}</span>
        ),
      },
      {
        id: "score_type",
        label: tx("Тип", "Typ"),
        accessor: (row) => patientRiskScoreTypeLabel(row.score_type, tx),
        width: 190,
        render: (row) => (
          <span className="font-medium text-foreground">{patientRiskScoreTypeLabel(row.score_type, tx)}</span>
        ),
      },
      {
        id: "score_value",
        label: tx("Оценка риска", "Risikowert"),
        accessor: (row) => row.score_value,
        width: 130,
        align: "right",
        render: (row) => {
          const score = formatVitalNumber(row.score_value) ?? notSet;
          const scale = row.scale_max != null ? formatVitalNumber(row.scale_max) : null;
          return <span className="font-mono font-semibold tabular-nums">{scale ? `${score} / ${scale}` : score}</span>;
        },
      },
      {
        id: "interpretation",
        label: tx("Интерпретация", "Interpretation"),
        accessor: (row) => row.interpretation,
        width: 280,
        cellClassName: "whitespace-normal",
        render: (row) => (
          <span className="block truncate text-muted-foreground" title={row.interpretation ?? undefined}>
            {row.interpretation || "—"}
          </span>
        ),
      },
      {
        id: "source",
        label: tx("Источник", "Quelle"),
        accessor: (row) => row.source ?? row.recorded_by_name,
        width: 240,
        cellClassName: "whitespace-normal",
        render: (row) => (
          <div className="min-w-0 text-muted-foreground">
            <p className="truncate" title={row.source ?? undefined}>{row.source || "—"}</p>
            <p className="truncate text-[11px]">
              {tx("Записал", "Erfasst von")}: {row.recorded_by_name ?? tx("Неизвестно", "Unbekannt")}
            </p>
          </div>
        ),
      },
    ],
    [notSet, tx],
  );

  return (
    <DataTable
      rows={rows}
      columns={columns}
      rowId={(row) => row.id}
      density="compact"
      rowHeightOverrides={{ comfortable: 56, compact: 50, condensed: 42 }}
      rowActions={canManage ? (row) => (
        <>
          <Button
            type="button"
            size="icon-sm"
            variant="ghost"
            className="size-7 rounded-md p-0"
            aria-label={tx("Редактировать", "Bearbeiten")}
            title={tx("Редактировать", "Bearbeiten")}
            onClick={() => onEdit(row)}
          >
            <Pencil className="size-3.5" />
          </Button>
          <Button
            type="button"
            size="icon-sm"
            variant="ghost"
            className="size-7 rounded-md p-0 text-destructive"
            aria-label={tx("Удалить риск-скор", "Risikoscore löschen")}
            title={tx("Удалить риск-скор", "Risikoscore löschen")}
            onClick={() => onDelete(row)}
          >
            <Trash2 className="size-3.5" />
          </Button>
        </>
      ) : undefined}
      rowActionsLabel={tx("Действия", "Aktionen")}
      rowActionsWidth={72}
      className="rounded-lg border-border/60 bg-card shadow-none"
    />
  );
}

export function PatientVitalsHistorySection({
  patientId,
  vitalsHistory,
  canManage,
  lang,
  tx,
  onReload,
}: {
  patientId: string;
  vitalsHistory: PatientVitalMeasurement[];
  canManage: boolean;
  lang: Lang;
  tx: Bilingual;
  onReload: () => void;
}) {
  const [vitalsSheetOpen, setVitalsSheetOpen] = useState(false);
  const [vitalsEditor, setVitalsEditor] = useState<PatientVitalMeasurement | null>(null);
  const [vitalDeleteTarget, setVitalDeleteTarget] = useState<PatientVitalMeasurement | null>(null);
  const [deleteBusy, setDeleteBusy] = useState(false);

  async function deleteVitalMeasurement() {
    if (!vitalDeleteTarget) return;
    if (patientVitalIsImported(vitalDeleteTarget)) {
      setVitalDeleteTarget(null);
      toast.error(
        tx(
          "Импортированные показатели нельзя удалить из истории документа.",
          "Importierte Vitalwerte können nicht aus dem Dokumentverlauf gelöscht werden.",
        ),
      );
      return;
    }
    setDeleteBusy(true);
    await runWithFinally(
      async () => {
        try {
          await apiFetch(
            `/patients/${patientId}/vitals/${vitalDeleteTarget.id}/delete`,
            { method: "POST" },
          );
          setVitalDeleteTarget(null);
          onReload();
        } catch (err) {
          toast.error(
            err instanceof Error
              ? err.message
              : tx("Не удалось удалить показатель", "Vitalwert konnte nicht gelöscht werden"),
          );
        }
      },
      () => {
        setDeleteBusy(false);
      },
    );
  }

  if (!canManage && vitalsHistory.length === 0) return null;

  return (
    <>
      <section className="rounded-xl border border-border/70 bg-card">
        <header className="flex items-center justify-between gap-3 border-b border-border/60 px-4 py-3">
          <div className="flex items-center gap-2">
            <h3 className="text-sm font-semibold text-foreground"><SectionHeading icon={Activity}>{tx("История показателей", "Vitalwerte-Verlauf")}</SectionHeading></h3>
            <Badge variant="outline" className="rounded-full border-border/60 bg-muted/25 text-foreground">
              {formatCount(lang, vitalsHistory.length, VITALS_ENTRY_WORDS)}
            </Badge>
          </div>
          {canManage ? (
            <Button
              size="sm"
              className="h-8 rounded-lg gap-1.5"
              onClick={() => {
                setVitalsEditor(null);
                setVitalsSheetOpen(true);
              }}
            >
              <Plus className="size-3.5" />
              {tx("Добавить", "Hinzufügen")}
            </Button>
          ) : null}
        </header>

        <div className="space-y-3 p-3">
          {vitalsHistory.length === 0 ? (
            <div className="rounded-xl border border-dashed border-border/60 bg-muted/25 px-4 py-6 text-sm text-muted-foreground">
              {tx(
                "Для этого пациента пока не зафиксированы показатели.",
                "Für diesen Patienten wurden noch keine Vitalwerte dokumentiert.",
              )}
            </div>
          ) : null}

          {vitalsHistory.length > 0 ? (
            <PatientVitalsHistoryTable
              rows={vitalsHistory}
              canManage={canManage}
              tx={tx}
              onEdit={(item) => {
                setVitalsEditor(item);
                setVitalsSheetOpen(true);
              }}
              onDelete={setVitalDeleteTarget}
            />
          ) : null}
        </div>
      </section>

      {canManage && vitalsSheetOpen ? (
        <Suspense fallback={null}>
          <LazyPatientVitalsSheet
            patientId={patientId}
            initialMeasurement={vitalsEditor}
            open={vitalsSheetOpen}
            onOpenChange={(open) => {
              setVitalsSheetOpen(open);
              if (!open) setVitalsEditor(null);
            }}
            onSaved={onReload}
          />
        </Suspense>
      ) : null}

      {vitalDeleteTarget ? (
        <DirtyDismissConfirmDialog
          open
          title={tx("Удалить показатель?", "Vitalwert löschen?")}
          message={tx(
            "Запись будет удалена из истории показателей пациента.",
            "Der Eintrag wird aus dem Vitalwerte-Verlauf des Patienten gelöscht.",
          )}
          cancelLabel={tx("Отмена", "Abbrechen")}
          confirmLabel={
            deleteBusy
              ? tx("Удаление…", "Löschen…")
              : tx("Удалить", "Löschen")
          }
          onCancel={() => {
            if (!deleteBusy) setVitalDeleteTarget(null);
          }}
          onConfirm={() => {
            if (!deleteBusy) void deleteVitalMeasurement();
          }}
        />
      ) : null}
    </>
  );
}

export function PatientRiskScoresSection({
  patientId,
  riskScores,
  canManage,
  tx,
  onReload,
}: {
  patientId: string;
  riskScores: PatientRiskScore[];
  canManage: boolean;
  tx: Bilingual;
  onReload: () => void;
}) {
  const [riskScoreSheetOpen, setRiskScoreSheetOpen] = useState(false);
  const [riskScoreEditor, setRiskScoreEditor] = useState<PatientRiskScore | null>(null);
  const [riskScoreDeleteTarget, setRiskScoreDeleteTarget] = useState<PatientRiskScore | null>(null);
  const [deleteBusy, setDeleteBusy] = useState(false);

  async function deleteRiskScore() {
    if (!riskScoreDeleteTarget) return;
    setDeleteBusy(true);
    await runWithFinally(
      async () => {
        try {
          await apiFetch(
            `/patients/${patientId}/risk-scores/${riskScoreDeleteTarget.id}/delete`,
            { method: "POST" },
          );
          setRiskScoreDeleteTarget(null);
          onReload();
        } catch (err) {
          toast.error(
            err instanceof Error
              ? err.message
              : tx("Не удалось удалить риск-скор", "Risikoscore konnte nicht gelöscht werden"),
          );
        }
      },
      () => {
        setDeleteBusy(false);
      },
    );
  }

  if (!canManage && riskScores.length === 0) return null;

  return (
    <>
      <section className="rounded-xl border border-border/70 bg-card">
        <header className="flex items-center justify-between gap-3 border-b border-border/60 px-4 py-3">
          <div className="flex items-center gap-2">
            <h3 className="text-sm font-semibold text-foreground"><SectionHeading icon={Gauge}>{tx("Риск-скоры", "Risikoscores")}</SectionHeading></h3>
            <CountBadge>
              {formatCount(uiLang(tx), riskScores.length, SCORE_WORDS)}
            </CountBadge>
          </div>
          {canManage ? (
            <Button
              size="sm"
              className="h-8 rounded-lg gap-1.5"
              onClick={() => {
                setRiskScoreEditor(null);
                setRiskScoreSheetOpen(true);
              }}
            >
              <Plus className="size-3.5" />
              {tx("Добавить", "Hinzufügen")}
            </Button>
          ) : null}
        </header>

        <div className="space-y-3 p-3">
          {riskScores.length === 0 ? (
            <EmptyCell>
              {tx(
                "Для этого пациента пока нет риск-скоров.",
                "Für diesen Patienten wurden noch keine Risikoscores erfasst.",
              )}
            </EmptyCell>
          ) : (
            <PatientRiskScoresTable
              rows={riskScores}
              canManage={canManage}
              tx={tx}
              onEdit={(score) => {
                setRiskScoreEditor(score);
                setRiskScoreSheetOpen(true);
              }}
              onDelete={setRiskScoreDeleteTarget}
            />
          )}
        </div>
      </section>

      {canManage && riskScoreSheetOpen ? (
        <Suspense fallback={null}>
          <LazyPatientRiskScoreSheet
            patientId={patientId}
            initialScore={riskScoreEditor}
            open={riskScoreSheetOpen}
            onOpenChange={(open) => {
              setRiskScoreSheetOpen(open);
              if (!open) setRiskScoreEditor(null);
            }}
            onSaved={onReload}
          />
        </Suspense>
      ) : null}

      {riskScoreDeleteTarget ? (
        <DirtyDismissConfirmDialog
          open
          title={tx("Удалить риск-скор?", "Risikoscore löschen?")}
          message={tx(
            "Оценка риска и её входные данные будут удалены.",
            "Der Risikoscore und seine Eingabedaten werden gelöscht.",
          )}
          cancelLabel={tx("Отмена", "Abbrechen")}
          confirmLabel={
            deleteBusy
              ? tx("Удаление…", "Löschen…")
              : tx("Удалить", "Löschen")
          }
          onCancel={() => {
            if (!deleteBusy) setRiskScoreDeleteTarget(null);
          }}
          onConfirm={() => {
            if (!deleteBusy) void deleteRiskScore();
          }}
        />
      ) : null}
    </>
  );
}
