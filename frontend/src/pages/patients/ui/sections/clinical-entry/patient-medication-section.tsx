import { useMemo, useState, type FormEvent, type ReactNode } from "react";
import { PauseCircle, Pill, PlayCircle } from "lucide-react";

import { DataTable } from "@/components/data-table/data-table";
import type { ColumnDef } from "@/components/data-table/types";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import { toast } from "@/components/ui/toast";
import { appDateKey, formatAppDate } from "@/lib/app-time-zone";
import { doctorNameWithTitle } from "@/lib/doctor-name";
import { cn } from "@/lib/utils";
import { darreichungsformLabel } from "@/pages/patients/data/medication-options";
import {
  updateClinicalMedicationLifecycle,
  type AllDoctorOption,
  type ClinicalAttribution,
  type ClinicalMedication,
} from "@/pages/patients/data/patient-clinical";
import { specializationLabelForValue } from "@/pages/providers/model/specialization-labels";
import type { ProviderSummary } from "@/pages/providers/model/types";

import { runWithFinally } from "../../../model/async-task";
import { MedicationEditorFields, MEDICATION_EDITOR_CLASS_NAME } from "../medication-editor-fields";
import {
  CheckboxField,
  ClinicalListSection,
  Field,
  ProviderDoctorFields,
  blankAttribution,
  blankToNull,
  clinicalEntryInputClass,
  trimDraftStrings,
  type Bilingual,
  type IndexedItem,
  type SectionGroup,
} from "./clinical-entry-shared";

type HoldDraft = Pick<
  ClinicalMedication,
  "on_hold" | "hold_from" | "hold_until" | "hold_note"
>;

type HoldEditor = {
  index: number;
  medication: ClinicalMedication;
  medications: ClinicalMedication[];
  draft: HoldDraft;
};

const ISO_DATE_RE = /^\d{4}-\d{2}-\d{2}$/;

function medicationHasEnded(item: ClinicalMedication, today = appDateKey()): boolean {
  const endDate = item.einnahme_bis?.slice(0, 10);
  return Boolean(endDate && ISO_DATE_RE.test(endDate) && endDate < today);
}

function medicationDateRangeValid(item: ClinicalMedication): boolean {
  const intakeStart = item.einnahme_von?.slice(0, 10);
  const intakeEnd = item.einnahme_bis?.slice(0, 10);
  const holdStart = item.hold_from?.slice(0, 10);
  const holdEnd = item.hold_until?.slice(0, 10);
  return !(
    (intakeStart && intakeEnd && intakeEnd < intakeStart)
    || (holdStart && holdEnd && holdEnd < holdStart)
  );
}

function blankMedication(): ClinicalMedication {
  return {
    ...blankAttribution(),
    category: "dauer",
    wirkstoff: null,
    handelsname: "",
    staerke: null,
    form: null,
    einnahmeform: null,
    dose_morgens: null,
    dose_mittags: null,
    dose_abends: null,
    dose_nachts: null,
    einheit: null,
    hinweis: null,
    grund: null,
    verordnet_am: null,
    einnahme_von: null,
    einnahme_bis: null,
    status: "aktiv",
    apothekenpflichtig: false,
    rezeptpflichtig: false,
    btm: false,
    aut_idem_sperre: false,
    abgabebeschraenkung: false,
    sonstige_vermerke: null,
    on_hold: false,
    hold_from: null,
    hold_until: null,
    hold_note: null,
  };
}

function attributionLabel(item: ClinicalAttribution, lang: "de" | "ru"): string | null {
  const doctor = doctorNameWithTitle(item.doctor_title, item.doctor_name).trim();
  const doctorWithSpecialty = [
    doctor || null,
    item.doctor_fachbereich?.trim() ? `(${specializationLabelForValue(item.doctor_fachbereich.trim(), [], lang)})` : null,
  ].filter(Boolean).join(" ");
  return [doctorWithSpecialty || null, item.provider_name].filter(Boolean).join(" · ") || null;
}

function groupedMedicationItems(
  indexed: IndexedItem<ClinicalMedication>[],
  groups: SectionGroup[] | undefined,
  groupOf: ((item: ClinicalMedication) => string) | undefined,
  fallbackLabel: string,
) {
  if (!groups || !groupOf) return [{ key: "all", label: null as string | null, rows: indexed }];
  const buckets = new Map<string, IndexedItem<ClinicalMedication>[]>();
  for (const group of groups) {
    buckets.set(group.key, []);
  }
  const remaining: IndexedItem<ClinicalMedication>[] = [];
  for (const entry of indexed) {
    const bucket = buckets.get(groupOf(entry.item));
    if (bucket) bucket.push(entry);
    else remaining.push(entry);
  }
  const sections: { key: string; label: string | null; rows: IndexedItem<ClinicalMedication>[] }[] = [];
  for (const group of groups) {
    const rows = buckets.get(group.key);
    if (rows && rows.length > 0) sections.push({ key: group.key, label: group.label, rows });
  }
  if (remaining.length > 0) {
    sections.push({ key: "other", label: fallbackLabel, rows: remaining });
  }
  return sections;
}

type MedicationTableRow = IndexedItem<ClinicalMedication> & {
  groupLabel: string | null;
  ended: boolean;
};

export function PatientMedicationTable({
  canManage,
  groupOf,
  groups,
  indexed,
  renderActions,
  tx,
}: {
  canManage: boolean;
  groupOf?: (item: ClinicalMedication) => string;
  groups?: SectionGroup[];
  indexed: IndexedItem<ClinicalMedication>[];
  renderActions: (item: ClinicalMedication, index: number) => ReactNode;
  tx: Bilingual;
}) {
  const fallbackLabel = tx("Другое", "Weitere");
  const formLang = tx("ru", "de") === "de" ? "de" : "ru";
  const today = appDateKey();
  const rows = useMemo<MedicationTableRow[]>(() => {
    const sections = groupedMedicationItems(indexed, groups, groupOf, fallbackLabel);
    return sections.flatMap((section) =>
      section.rows.map((row, sectionIndex) => ({
        ...row,
        groupLabel: sectionIndex === 0 && section.label && section.key !== "dauer" ? section.label : null,
        ended: medicationHasEnded(row.item, today),
      })),
    );
  }, [fallbackLabel, groupOf, groups, indexed, today]);

  const columns = useMemo<ColumnDef<MedicationTableRow>[]>(() => {
    const dose = (value: string | null) => value?.trim() ?? "";
    return [
      {
        id: "substance",
        label: tx("ACT-значение", "ACT-Bedeutung"),
        accessor: (row) => row.item.wirkstoff,
        width: 180,
        cellClassName: "whitespace-normal",
        render: (row) => (
          <div className="min-w-0">
            {row.groupLabel ? (
              <Badge variant="outline" className="mb-1 max-w-full truncate border-violet-200 bg-violet-50 text-[10px] text-violet-700">
                {row.groupLabel}
              </Badge>
            ) : null}
            <span className="block line-clamp-2 font-medium" title={row.item.wirkstoff ?? undefined}>
              {row.item.wirkstoff || "—"}
            </span>
          </div>
        ),
      },
      {
        id: "trade_name",
        label: tx("Торговое название", "Handelsname"),
        accessor: (row) => row.item.handelsname,
        width: 180,
        cellClassName: "whitespace-normal",
        render: (row) => (
          <div className="min-w-0">
            <span className="block line-clamp-2 font-medium" title={row.item.handelsname ?? undefined}>
              {row.item.handelsname || tx("Без названия", "Ohne Namen")}
            </span>
            {row.item.einnahme_bis ? (
              <span className={cn(
                "mt-0.5 block truncate text-[10px] font-semibold",
                row.ended ? "text-rose-700" : "text-emerald-700",
              )}>
                {row.ended ? tx("Приём завершён", "Einnahme beendet") : tx("Приём до", "Einnahme bis")}{" "}
                {formatAppDate(row.item.einnahme_bis) || row.item.einnahme_bis.slice(0, 10)}
              </span>
            ) : null}
          </div>
        ),
      },
      {
        id: "strength",
        label: tx("Дозировка", "Stärke"),
        accessor: (row) => row.item.staerke,
        width: 100,
        render: (row) => <span className="font-mono tabular-nums">{row.item.staerke || "—"}</span>,
      },
      {
        id: "form",
        label: tx("Форма", "Form"),
        accessor: (row) => darreichungsformLabel(row.item.form, formLang),
        width: 140,
        cellClassName: "whitespace-normal",
        render: (row) => {
          const label = darreichungsformLabel(row.item.form, formLang);
          return <span className="line-clamp-2" title={label}>{label || "—"}</span>;
        },
      },
      ...([
        ["morning", tx("Утро", "Morgens"), "dose_morgens"],
        ["noon", tx("День", "Mittags"), "dose_mittags"],
        ["evening", tx("Вечер", "Abends"), "dose_abends"],
        ["night", tx("Ночь", "Zur Nacht"), "dose_nachts"],
      ] as const).map(([id, label, field]) => ({
        id,
        label,
        accessor: (row: MedicationTableRow) => dose(row.item[field]),
        align: "right" as const,
        width: 72,
        render: (row: MedicationTableRow) => (
          <span className="font-mono tabular-nums">
            {row.item.on_hold ? <span aria-hidden className="text-muted-foreground/35">—</span> : dose(row.item[field]) || "—"}
          </span>
        ),
      })),
      {
        id: "unit",
        label: tx("Ед.", "Einheit"),
        accessor: (row) => row.item.einheit,
        width: 86,
        render: (row) => row.item.einheit || "—",
      },
      {
        id: "instructions",
        label: tx("Указания", "Hinweise"),
        accessor: (row) => [row.item.hold_note, row.item.hinweis, attributionLabel(row.item, formLang)].filter(Boolean).join(" "),
        width: 320,
        cellClassName: "whitespace-normal",
        render: (row) => {
          const attribution = attributionLabel(row.item, formLang);
          const instructions = [row.item.hold_note, row.item.hinweis].filter(Boolean).join(" · ");
          const holdPeriod = [
            row.item.hold_from ? `${tx("с", "seit")} ${formatAppDate(row.item.hold_from) || row.item.hold_from.slice(0, 10)}` : "",
            row.item.hold_until ? `${tx("до", "bis")} ${formatAppDate(row.item.hold_until) || row.item.hold_until.slice(0, 10)}` : "",
          ].filter(Boolean).join(" ");
          return (
            <div className="min-w-0">
              {row.item.on_hold ? (
                <Badge variant="outline" className="mb-1 max-w-full truncate border-amber-200 bg-amber-50 text-[10px] text-amber-800">
                  {tx("На холд", "Auf Hold")}{holdPeriod ? ` ${holdPeriod}` : ""}
                </Badge>
              ) : null}
              <span className={cn("block", row.item.on_hold ? "line-clamp-1" : "line-clamp-2")} title={instructions || undefined}>
                {instructions || "—"}
              </span>
              {attribution ? (
                <span className="mt-0.5 block line-clamp-1 text-[10px] leading-snug text-muted-foreground" title={attribution}>
                  {attribution}
                </span>
              ) : null}
            </div>
          );
        },
      },
      {
        id: "indication",
        label: tx("Показание", "Grund"),
        accessor: (row) => row.item.grund,
        width: 180,
        cellClassName: "whitespace-normal",
        render: (row) => <span className="line-clamp-2" title={row.item.grund ?? undefined}>{row.item.grund || "—"}</span>,
      },
    ];
  }, [formLang, tx]);

  return (
    <DataTable
      rows={rows}
      columns={columns}
      rowId={(row) => row.item.id ?? `medication-${row.index}`}
      density="compact"
      rowHeightOverrides={{ compact: 76 }}
      disableRowHover
      rowAccent={(row) => row.ended
        ? "bg-rose-500"
        : row.item.on_hold
          ? "bg-amber-500"
          : null}
      rowBackground={(row) => row.ended
        ? "color-mix(in oklch, var(--color-rose-500) 7%, var(--card))"
        : row.item.on_hold
          ? "color-mix(in oklch, var(--color-amber-500) 9%, var(--card))"
          : null}
      rowActions={canManage ? (row) => renderActions(row.item, row.index) : undefined}
      rowActionsLabel={tx("Действия", "Aktionen")}
      rowActionsWidth={104}
      mobilePrimaryColumnId="trade_name"
      mobileDetailColumnIds={["substance", "strength", "form", "instructions", "indication"]}
      storageKey="patient-clinical-medications"
      className="w-full min-w-0 rounded-none border-0 shadow-none"
    />
  );
}

function MedicationHoldDialog({
  editor,
  busy,
  onChange,
  onClose,
  onSubmit,
  tx,
}: {
  editor: HoldEditor | null;
  busy: boolean;
  onChange: (patch: Partial<HoldDraft>) => void;
  onClose: () => void;
  onSubmit: () => void;
  tx: Bilingual;
}) {
  function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    onSubmit();
  }
  const draft = editor?.draft;
  const holdRangeValid = Boolean(
    editor
    && draft
    && medicationDateRangeValid({ ...editor.medication, ...draft }),
  );
  return (
    <Dialog allowImplicitDismissal open={Boolean(editor)} onOpenChange={(nextOpen) => {
      if (!nextOpen && !busy) onClose();
    }}>
      <DialogContent className="sm:max-w-md">
        <form onSubmit={handleSubmit} className="space-y-4">
          <DialogHeader>
            <DialogTitle><SectionHeading icon={PauseCircle}>{tx("На холд", "Auf Hold")}</SectionHeading></DialogTitle>
            <DialogDescription>{editor?.medication.handelsname || editor?.medication.wirkstoff || tx("Медикамент", "Medikament")}</DialogDescription>
          </DialogHeader>
          {draft ? (
            <div className="space-y-3">
              <CheckboxField
                label={tx("Пациент не принимает препарат", "Patient nimmt das Medikament nicht")}
                checked={draft.on_hold}
                onChange={(checked) => onChange({
                  on_hold: checked,
                  hold_from: checked ? (draft.hold_from ?? appDateKey()) : null,
                  hold_until: checked ? draft.hold_until : null,
                  hold_note: checked ? draft.hold_note : null,
                })}
              />
              {draft.on_hold ? (
                <div className="grid gap-3">
                  <Field label={tx("Не принимает с", "Pausiert seit")}>
                    <Input type="date" value={draft.hold_from ?? ""} onChange={(event) => onChange({ hold_from: event.target.value || null })} className={clinicalEntryInputClass} />
                  </Field>
                  <Field label={tx("До какого числа", "Bis wann")}>
                    <Input type="date" min={draft.hold_from ?? undefined} value={draft.hold_until ?? ""} onChange={(event) => onChange({ hold_until: event.target.value || null })} className={clinicalEntryInputClass} />
                  </Field>
                  <Field label={tx("Заметка", "Notiz")}>
                    <textarea value={draft.hold_note ?? ""} onChange={(event) => onChange({ hold_note: blankToNull(event.target.value) })} className={cn(clinicalEntryInputClass, "h-24 resize-y py-2")} />
                  </Field>
                  {!holdRangeValid ? (
                    <p role="alert" className="text-xs text-destructive">
                      {tx(
                        "Дата окончания холда не может быть раньше даты начала.",
                        "Das Hold-Ende darf nicht vor dem Beginn liegen.",
                      )}
                    </p>
                  ) : null}
                </div>
              ) : null}
            </div>
          ) : null}
          <DialogFooter>
            <Button type="button" size="sm" variant="outline" className="h-8 rounded-lg" disabled={busy} onClick={onClose}>{tx("Отмена", "Abbrechen")}</Button>
            <Button type="submit" size="sm" className="h-8 rounded-lg" disabled={busy || !draft || !holdRangeValid}>
              {draft?.on_hold ? tx("Сохранить холд", "Hold speichern") : tx("Снять холд", "Hold entfernen")}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

export function PatientMedicationSection({
  items,
  providers,
  allDoctors,
  canManage,
  lang,
  onSave,
  headerAction,
}: {
  items: ClinicalMedication[];
  providers: ProviderSummary[];
  allDoctors: AllDoctorOption[];
  canManage: boolean;
  lang: string;
  onSave: (next: ClinicalMedication[]) => Promise<unknown>;
  headerAction?: ReactNode;
}) {
  const tx: Bilingual = (ru, de) => (lang === "de" ? de : ru);
  const [holdEditor, setHoldEditor] = useState<HoldEditor | null>(null);
  const [holdBusy, setHoldBusy] = useState(false);

  async function submitHold() {
    if (!holdEditor) return;
    const next = holdEditor.medications.map((item, index) =>
      index === holdEditor.index
        ? trimDraftStrings({
            ...updateClinicalMedicationLifecycle(item, { onHold: holdEditor.draft.on_hold }),
            hold_from: holdEditor.draft.on_hold ? holdEditor.draft.hold_from : null,
            hold_until: holdEditor.draft.on_hold ? holdEditor.draft.hold_until : null,
            hold_note: holdEditor.draft.on_hold ? holdEditor.draft.hold_note : null,
          })
        : item,
    );
    setHoldBusy(true);
    await runWithFinally(
      async () => {
        try {
          await onSave(next);
          setHoldEditor(null);
        } catch (error) {
          toast.error(error instanceof Error ? error.message : tx("Не удалось сохранить", "Speichern fehlgeschlagen"));
        }
      },
      () => {
        setHoldBusy(false);
      },
    );
  }

  return (
    <>
      <ClinicalListSection<ClinicalMedication>
        icon={Pill}
        title={tx("Медикаменты", "Medikation")}
        editorClassName={MEDICATION_EDITOR_CLASS_NAME}
        headerAction={headerAction}
        items={items}
        blank={blankMedication}
        isValid={(medication) =>
          Boolean(
            medication.wirkstoff?.trim()
            && medication.einnahmeform
            && medication.form
            && medicationDateRangeValid(medication),
          )
        }
        canManage={canManage}
        tx={tx}
        groups={[
          { key: "dauer", label: tx("Постоянная", "Dauermedikation") },
          { key: "besondere", label: tx("В особое время", "Zu besonderen Zeiten anzuwendende Medikamente") },
          { key: "selbst", label: tx("Самолечение", "Selbstmedikation") },
        ]}
        groupOf={(medication) => medication.category}
        onSave={onSave}
        listView={({ indexed, groups, groupOf, renderActions }) => (
          <PatientMedicationTable
            indexed={indexed}
            groups={groups}
            groupOf={groupOf}
            canManage={canManage}
            tx={tx}
            renderActions={(item, index) => (
              <div className="flex shrink-0 gap-1">
                <Button
                  type="button"
                  size="sm"
                  variant="ghost"
                  className={cn("size-7 rounded-md p-0", item.on_hold ? "text-emerald-700" : "text-amber-700")}
                  aria-label={item.on_hold ? tx("Снять с холда", "Hold entfernen") : tx("Поставить на холд", "Auf Hold setzen")}
                  title={item.on_hold ? tx("Снять с холда", "Hold entfernen") : tx("Поставить на холд", "Auf Hold setzen")}
                  disabled={holdBusy}
                  onClick={() => setHoldEditor({
                    index,
                    medication: item,
                    medications: indexed.map((entry) => entry.item),
                    draft: {
                      on_hold: Boolean(item.on_hold),
                      hold_from: item.hold_from ?? null,
                      hold_until: item.hold_until ?? null,
                      hold_note: item.hold_note ?? null,
                    },
                  })}
                >
                  {item.on_hold ? <PlayCircle className="size-3.5" /> : <PauseCircle className="size-3.5" />}
                </Button>
                {renderActions(item, index)}
              </div>
            )}
          />
        )}
        form={(draft, set) => (
          <MedicationEditorFields
            draft={draft}
            onChange={set}
            lang={lang}
            dateRangeValid={medicationDateRangeValid(draft)}
            attribution={<ProviderDoctorFields value={draft} providers={providers} allDoctors={allDoctors} tx={tx} onChange={(attribution) => set(attribution as Partial<ClinicalMedication>)} />}
          />
        )}
      />
      {holdEditor ? (
        <MedicationHoldDialog
          editor={holdEditor}
          busy={holdBusy}
          tx={tx}
          onChange={(patch) => setHoldEditor((current) => current ? { ...current, draft: { ...current.draft, ...patch } } : current)}
          onClose={() => {
            if (!holdBusy) setHoldEditor(null);
          }}
          onSubmit={() => void submitHold()}
        />
      ) : null}
    </>
  );
}
