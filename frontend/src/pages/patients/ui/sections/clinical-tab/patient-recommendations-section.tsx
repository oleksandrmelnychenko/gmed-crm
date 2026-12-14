import { lazy, Suspense, useMemo, useState } from "react";
import { ClipboardCheck, Pencil, Plus, Trash2 } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { SectionHeading } from "@/components/ui/section-heading";
import { toast } from "@/components/ui/toast";
import { appDateKeyOf, formatAppDate } from "@/lib/app-time-zone";
import { cn } from "@/lib/utils";
import {
  createPatientRecommendation,
  deduplicateAllDoctorOptions,
  deletePatientRecommendation,
  updatePatientRecommendation,
  type AllDoctorOption,
  type PatientRecommendation,
  type RecommendationLifecycleStatus,
} from "@/pages/patients/data/patient-clinical";
import { runWithFinally } from "../../../model/async-task";
import { ClinicalRecordSource } from "../clinical-record-source";

import {
  LIFECYCLE_OPTIONS,
  RECOMMENDATION_TYPE_OPTIONS,
  blankRecommendationDraft,
  dateOnly,
  datePillClass,
  lifecycleBadgeClass,
  periodPillClass,
  recommendationDoctorLabel,
  recommendationDraftPayload,
  recommendationPeriodInverted,
  recommendationToDraft,
  reminderPillClass,
  type Bilingual,
  type RecommendationDraft,
} from "./helpers";

const LazyRecommendationEditorDialog = lazy(async () => {
  const mod = await import("./recommendation-editor-dialog");
  return { default: mod.RecommendationEditorDialog };
});

const RECOMMENDATION_TYPE_MAP = new Map(
  RECOMMENDATION_TYPE_OPTIONS.map((option) => [option.value, option] as const),
);

const LIFECYCLE_OPTION_MAP = new Map(
  LIFECYCLE_OPTIONS.map((option) => [option.value, option] as const),
);

export function PatientRecommendationsSection({
  recommendations,
  allDoctors,
  patientId,
  canManage,
  lang,
  onReload,
  tx,
}: {
  recommendations: PatientRecommendation[];
  allDoctors: AllDoctorOption[];
  patientId: string;
  canManage: boolean;
  lang: "de" | "ru";
  onReload: () => void;
  tx: Bilingual;
}) {
  const [editing, setEditing] = useState<RecommendationDraft | null>(null);
  const [busy, setBusy] = useState(false);
  const [showDone, setShowDone] = useState(false);

  const set = (patch: Partial<RecommendationDraft>) =>
    setEditing((current) => (current ? { ...current, ...patch } : current));

  const typeLabel = (value: string | null) => {
    if (!value) return null;
    const option = RECOMMENDATION_TYPE_MAP.get(value);
    return option ? tx(option.ru, option.de) : null;
  };
  const doctorOptions = useMemo(
    () => deduplicateAllDoctorOptions(allDoctors),
    [allDoctors],
  );
  const doctorById = useMemo(
    () => new Map(doctorOptions.map((doctor) => [doctor.id, doctor] as const)),
    [doctorOptions],
  );
  const lifecycleLabel = (value: RecommendationLifecycleStatus) => {
    const option = LIFECYCLE_OPTION_MAP.get(value);
    return option ? tx(option.ru, option.de) : value;
  };
  const doctorName = (rec: PatientRecommendation) =>
    recommendationDoctorLabel(rec, doctorOptions, lang, doctorById);
  const validityLabel = (rec: PatientRecommendation) =>
    [rec.valid_from, rec.valid_to].some(Boolean)
      ? `${rec.valid_from ? formatAppDate(rec.valid_from) || rec.valid_from : "…"} – ${rec.valid_to ? formatAppDate(rec.valid_to) || rec.valid_to : "…"}`
      : null;
  const dueAtLabel = (rec: PatientRecommendation) => (rec.due_at ? formatAppDate(appDateKeyOf(rec.due_at)) || null : null);

  const isValid = (draft: RecommendationDraft) => draft.title.trim() !== "" && !recommendationPeriodInverted(draft);

  async function submitDraft() {
    if (!editing || !isValid(editing)) return;
    setBusy(true);
    await runWithFinally(
      async () => {
        try {
          const payload = recommendationDraftPayload(editing);
          if (editing.id) {
            await updatePatientRecommendation(patientId, editing.id, payload);
          } else {
            await createPatientRecommendation(patientId, payload);
          }
          setEditing(null);
          onReload();
        } catch (error) {
          toast.error(error instanceof Error ? error.message : tx("Не удалось сохранить", "Speichern fehlgeschlagen"));
        }
      },
      () => {
        setBusy(false);
      },
    );
  }

  async function removeRecommendation(rec: PatientRecommendation) {
    setBusy(true);
    await runWithFinally(
      async () => {
        try {
          await deletePatientRecommendation(patientId, rec.id);
          onReload();
        } catch (error) {
          toast.error(error instanceof Error ? error.message : tx("Не удалось удалить", "Löschen fehlgeschlagen"));
        }
      },
      () => {
        setBusy(false);
      },
    );
  }

  const { activeRecs, doneRecs } = useMemo(() => {
    const active: PatientRecommendation[] = [];
    const done: PatientRecommendation[] = [];
    for (const rec of recommendations) {
      if (rec.lifecycle_status === "erfolg") done.push(rec);
      else active.push(rec);
    }
    return { activeRecs: active, doneRecs: done };
  }, [recommendations]);

  const renderRow = (rec: PatientRecommendation, muted: boolean) => {
    const recTypeLabel = typeLabel(rec.recommendation_type);
    const recValidityLabel = validityLabel(rec);
    const recDueAtLabel = dueAtLabel(rec);
    const recDoctorName = doctorName(rec);
    return (
      <div
        key={rec.id}
        className={cn(
          "grid grid-cols-[minmax(0,1fr)_auto] items-start gap-2.5 rounded-lg border border-border/40 bg-card px-3 py-2",
          muted && "opacity-70",
        )}
      >
        <div className="min-w-0 space-y-1">
          <div className="flex min-w-0 flex-wrap items-center gap-1.5">
            <span className="min-w-0 max-w-full break-words text-sm font-medium text-foreground">{rec.title}</span>
            {recTypeLabel ? (
              <Badge variant="outline" className="rounded-full text-[10px]">
                {recTypeLabel}
              </Badge>
            ) : null}
            <Badge variant="outline" className={cn("rounded-full text-[10px]", lifecycleBadgeClass(rec.lifecycle_status))}>
              {lifecycleLabel(rec.lifecycle_status)}
            </Badge>
            {rec.recommended_on ? (
              <span className={datePillClass}>{formatAppDate(rec.recommended_on) || rec.recommended_on}</span>
            ) : null}
            {recValidityLabel ? (
              <span className={periodPillClass}>
                {tx("Период", "Zeitraum")}: {recValidityLabel}
              </span>
            ) : null}
            {rec.reminder_at ? (
              <span className={reminderPillClass}>
                {tx("Дата напоминания", "Erinnerungsdatum")}: {formatAppDate(rec.reminder_at) || dateOnly(rec.reminder_at)}
              </span>
            ) : null}
            {recDueAtLabel ? <span className={datePillClass}>{recDueAtLabel}</span> : null}
          </div>
          {rec.description ? (
            <p className="min-w-0 max-w-full break-words text-[11px] text-muted-foreground">{rec.description}</p>
          ) : null}
          <div className="mt-0.5 flex flex-wrap items-center gap-x-3 gap-y-0.5 text-[11px]">
            {recDoctorName ? (
              <span className="min-w-0 max-w-full break-words text-foreground">{recDoctorName}</span>
            ) : null}
          </div>
          <ClinicalRecordSource item={rec} tx={tx} />
        </div>
        {canManage ? (
          <div className="flex shrink-0 gap-1">
            <Button
              type="button"
              size="icon-sm"
              variant="ghost"
              className="size-7 rounded-md p-0"
              aria-label={tx("Редактировать", "Bearbeiten")}
              title={tx("Редактировать", "Bearbeiten")}
              onClick={() => setEditing(recommendationToDraft(rec))}
            >
              <Pencil className="size-3.5" />
            </Button>
            <Button
              type="button"
              size="icon-sm"
              variant="ghost"
              className="size-7 rounded-md p-0 text-destructive"
              aria-label={tx("Удалить", "Löschen")}
              title={tx("Удалить", "Löschen")}
              disabled={busy}
              onClick={() => void removeRecommendation(rec)}
            >
              <Trash2 className="size-3.5" />
            </Button>
          </div>
        ) : null}
      </div>
    );
  };

  return (
    <section className="rounded-xl border border-border/70 bg-card">
      <header className="flex flex-wrap items-center justify-between gap-2 border-b border-border/60 px-4 py-3">
        <div className="flex min-w-0 items-center gap-2">
          <h3 className="text-sm font-semibold text-foreground"><SectionHeading icon={ClipboardCheck}>{tx("Рекомендации", "Empfehlungen")}</SectionHeading></h3>
          <Badge variant="outline" className="rounded-full text-[11px]">{recommendations.length}</Badge>
        </div>
        {canManage ? (
          <Button
            type="button"
            size="sm"
            className="h-8 max-w-full rounded-lg"
            onClick={() => setEditing(blankRecommendationDraft())}
          >
            <Plus className="size-3.5" />
            {tx("Добавить рекомендацию", "Empfehlung hinzufügen")}
          </Button>
        ) : null}
      </header>

      <div className="space-y-1.5 p-3">
        {recommendations.length === 0 ? (
          <p className="px-1 py-4 text-center text-xs text-muted-foreground">
            {tx("Рекомендаций нет", "Keine Empfehlungen")}
          </p>
        ) : null}

        {activeRecs.map((rec) => renderRow(rec, false))}

        {doneRecs.length > 0 ? (
          <div className="space-y-1.5">
            <button
              type="button"
              className="flex w-full items-center gap-2 px-1 text-[11px] font-semibold text-muted-foreground"
              onClick={() => setShowDone((current) => !current)}
            >
              <span>{tx("Выполнено", "Erledigt")}</span>
              <Badge variant="outline" className="rounded-full text-[10px]">{doneRecs.length}</Badge>
              <span className="ml-auto text-[10px]">{showDone ? tx("Скрыть", "Ausblenden") : tx("Показать", "Anzeigen")}</span>
            </button>
            {showDone ? doneRecs.map((rec) => renderRow(rec, true)) : null}
          </div>
        ) : null}

        {editing ? (
          <Suspense fallback={null}>
            <LazyRecommendationEditorDialog
              editing={editing}
              busy={busy}
              canSubmit={isValid(editing)}
              doctorOptions={doctorOptions}
              tx={tx}
              onChange={set}
              onClose={() => setEditing(null)}
              onSubmit={() => void submitDraft()}
            />
          </Suspense>
        ) : null}
      </div>
    </section>
  );
}
