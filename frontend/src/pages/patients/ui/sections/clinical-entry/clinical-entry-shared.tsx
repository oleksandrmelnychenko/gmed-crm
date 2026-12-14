import { useState, type ReactNode } from "react";
import { LoaderCircle, Pencil, Plus, Trash2, type LucideIcon } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { toast } from "@/components/ui/toast";
import { doctorNameWithTitle } from "@/lib/doctor-name";
import { cn } from "@/lib/utils";
import type { AllDoctorOption, ClinicalAttribution } from "@/pages/patients/data/patient-clinical";
import type { ProviderSummary } from "@/pages/providers/model/types";

import { runWithFinally } from "../../../model/async-task";
import { doctorsForProviderBranch } from "../provider-doctor-selection";

export type Bilingual = (ru: string, de: string) => string;
export type SectionTone = "neutral" | "danger" | "warning";
export type IndexedItem<T> = { item: T; index: number };
export type SectionGroup = { key: string; label: string };

export const clinicalEntryInputClass =
  "h-9 w-full rounded-lg border border-border bg-field px-3 text-[13px] text-foreground focus:outline-none focus:ring-2 focus:ring-ring/40";

export function blankToNull(value: string): string | null {
  return value === "" ? null : value;
}

export function trimDraftStrings<T>(draft: T): T {
  if (!draft || typeof draft !== "object") return draft;
  const out = { ...(draft as Record<string, unknown>) };
  Object.keys(out).forEach((key) => {
    const value = out[key];
    if (typeof value !== "string") return;
    const trimmed = value.trim();
    out[key] = trimmed === "" ? null : trimmed;
  });
  return out as T;
}

export function blankAttribution(): ClinicalAttribution {
  return {
    provider_id: null,
    provider_name: null,
    doctor_id: null,
    doctor_name: null,
    doctor_title: null,
    doctor_fachbereich: null,
  };
}

function fieldToneClasses(tone: SectionTone) {
  if (tone === "danger") {
    return {
      section: "border-border/70 bg-card",
      header: "border-border/60",
      row: "border-rose-300 bg-rose-50/40",
    };
  }
  if (tone === "warning") {
    return {
      section: "border-border/70 bg-card",
      header: "border-border/60",
      row: "border-orange-300 bg-orange-50/40",
    };
  }
  return {
    section: "border-border/70 bg-card",
    header: "border-border/60 bg-muted/20",
    row: "border-border/50 bg-background",
  };
}

export function Field(props: {
  label: ReactNode;
  children: ReactNode;
  required?: boolean;
}) {
  const { label, children } = props;
  const required = props.required ?? false;
  return (
    <label className="block">
      <span className="mb-1 block text-[11.5px] font-medium leading-tight text-muted-foreground">
        {label}
        {required ? <span aria-hidden="true" className="ml-0.5 text-destructive">*</span> : null}
      </span>
      {children}
    </label>
  );
}

export function CheckboxField({
  label,
  checked,
  onChange,
}: {
  label: ReactNode;
  checked: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <label className="flex items-center gap-2 text-sm text-foreground">
      <input
        type="checkbox"
        className="size-4 rounded border-border"
        checked={checked}
        onChange={(event) => onChange(event.target.checked)}
      />
      {label}
    </label>
  );
}

export function ProviderDoctorFields({
  value,
  providers,
  allDoctors,
  onChange,
  tx,
}: {
  value: ClinicalAttribution;
  providers: ProviderSummary[];
  allDoctors: AllDoctorOption[];
  onChange: (next: ClinicalAttribution) => void;
  tx: Bilingual;
}) {
  const doctors = doctorsForProviderBranch(providers, allDoctors, value.provider_id);
  return (
    <div className="grid gap-2 md:grid-cols-2">
      <Field label={tx("Провайдер", "Anbieter")}>
        <NativeComboboxSelect
          value={value.provider_id ?? ""}
          aria-label={tx("Провайдер", "Anbieter")}
          className={clinicalEntryInputClass}
          onChange={(event) => {
            const id = event.target.value || null;
            onChange({
              ...value,
              provider_id: id,
              provider_name: providers.find((provider) => provider.id === id)?.name ?? null,
              doctor_id: null,
              doctor_name: null,
              doctor_title: null,
              doctor_fachbereich: null,
            });
          }}
        >
          <option value="">{tx("Провайдер", "Anbieter")}</option>
          {providers.map((provider) => (
            <option key={provider.id} value={provider.id}>
              {provider.name}
            </option>
          ))}
        </NativeComboboxSelect>
      </Field>
      <Field label={tx("Врач", "Arzt")}>
        <NativeComboboxSelect
          value={value.doctor_id ?? ""}
          disabled={!value.provider_id}
          aria-label={tx("Врач", "Arzt")}
          className={clinicalEntryInputClass}
          onChange={(event) => {
            const id = event.target.value || null;
            const doctor = doctors.find((item) => item.id === id);
            onChange({
              ...value,
              doctor_id: id,
              doctor_name: doctor?.name ?? null,
              doctor_title: doctor?.title ?? null,
              doctor_fachbereich: doctor?.fachbereich ?? null,
            });
          }}
        >
          <option value="">{tx("Врач", "Arzt")}</option>
          {doctors.map((doctor) => (
            <option key={doctor.id} value={doctor.id}>
              {[
                doctorNameWithTitle(doctor.title, doctor.name),
                doctor.selected_provider_name,
              ].filter(Boolean).join(" · ")}
            </option>
          ))}
        </NativeComboboxSelect>
      </Field>
    </div>
  );
}

export type ListViewArgs<T extends { id?: string | null }> = {
  indexed: IndexedItem<T>[];
  groups?: SectionGroup[];
  groupOf?: (item: T) => string;
  renderActions: (item: T, index: number) => ReactNode;
};

export function ClinicalListSection<T extends { id?: string | null }>(props: {
  icon?: LucideIcon;
  title: string;
  items: T[];
  blank: () => T;
  isValid: (draft: T) => boolean;
  rowView?: (item: T) => ReactNode;
  listView?: (args: ListViewArgs<T>) => ReactNode;
  form: (draft: T, set: (patch: Partial<T>) => void) => ReactNode;
  onSave: (next: T[]) => Promise<unknown>;
  canManage: boolean;
  tx: Bilingual;
  groups?: SectionGroup[];
  groupOf?: (item: T) => string;
  tone?: SectionTone;
  headerAction?: ReactNode;
  editorClassName?: string;
}) {
  const {
    icon,
    title,
    items,
    blank,
    isValid,
    rowView,
    listView,
    form,
    onSave,
    canManage,
    tx,
    groups,
    groupOf,
    headerAction,
    editorClassName,
  } = props;
  const tone = props.tone ?? "neutral";
  const [optimisticList, setOptimisticList] = useState<{
    baseItems: T[];
    items: T[];
  } | null>(null);
  const [editing, setEditing] = useState<{ index: number | null; draft: T } | null>(null);
  const [busy, setBusy] = useState(false);

  const list = optimisticList?.baseItems === items ? optimisticList.items : items;

  const set = (patch: Partial<T>) =>
    setEditing((current) =>
      current ? { ...current, draft: { ...current.draft, ...patch } } : current,
    );

  async function persist(next: T[]) {
    setBusy(true);
    await runWithFinally(
      async () => {
        let saved: unknown;
        try {
          saved = await onSave(next);
        } catch (error) {
          toast.error(
            error instanceof Error ? error.message : tx("Не удалось сохранить", "Speichern fehlgeschlagen"),
          );
          return;
        }
        setOptimisticList({
          baseItems: items,
          items: Array.isArray(saved) ? (saved as T[]) : next,
        });
        setEditing(null);
      },
      () => {
        setBusy(false);
      },
    );
  }

  function submitDraft() {
    if (!editing || !isValid(editing.draft)) return;
    const next = [...list];
    const cleaned = trimDraftStrings(editing.draft);
    if (editing.index === null) next.push(cleaned);
    else next[editing.index] = cleaned;
    void persist(next);
  }

  const renderActions = (item: T, index: number) =>
    canManage ? (
      <div className="flex shrink-0 gap-1">
        <Button
          type="button"
          size="icon-sm"
          variant="ghost"
          className="size-7 rounded-md p-0"
          aria-label={tx("Редактировать", "Bearbeiten")}
          title={tx("Редактировать", "Bearbeiten")}
          onClick={() => setEditing({ index, draft: { ...item } })}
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
          onClick={() => void persist(list.filter((_, itemIndex) => itemIndex !== index))}
        >
          <Trash2 className="size-3.5" />
        </Button>
      </div>
    ) : null;

  const toneClasses = fieldToneClasses(tone);
  const indexed = list.map((item, index) => ({ item, index }));
  return (
    <section className={cn("overflow-hidden rounded-lg border", toneClasses.section)}>
      <header className={cn("flex flex-wrap items-center justify-between gap-2 border-b px-3 py-2", toneClasses.header)}>
        <div className="flex min-w-0 items-center gap-2">
          <h3 className="min-w-0 break-words text-[13px] font-semibold tracking-tight text-foreground"><SectionHeading icon={icon}>{title}</SectionHeading></h3>
          <Badge variant="outline" className="h-5 rounded-full bg-background px-2 text-[10px] font-medium tabular-nums">
            {list.length}
          </Badge>
        </div>
        <div className={cn("flex flex-wrap items-center justify-end gap-2", headerAction && "w-full sm:w-auto")}>
          {headerAction}
          {canManage ? (
            <Button
              type="button"
              size="sm"
              variant="default"
              className="rounded-lg px-3"
              onClick={() => setEditing({ index: null, draft: blank() })}
            >
              <Plus className="size-3.5" />
              {tx("Добавить", "Hinzufügen")}
            </Button>
          ) : null}
        </div>
      </header>

      <div className={cn(listView && list.length > 0 ? "min-w-0" : "space-y-1.5 p-3")}>
        {list.length === 0 ? (
          <p className="px-1 py-2 text-center text-xs text-muted-foreground">
            {tx("Пока нет записей", "Noch keine Einträge")}
          </p>
        ) : listView ? (
          listView({ indexed, groups, groupOf, renderActions })
        ) : (
          indexed.map(({ item, index }) => (
            <div
              key={item.id ?? `entry-${index}`}
              className={cn(
                "grid grid-cols-[minmax(0,1fr)_auto] items-start gap-2.5 rounded-lg border px-3 py-2 [content-visibility:auto] [contain-intrinsic-size:auto_60px]",
                toneClasses.row,
              )}
            >
              <div className="min-w-0">{rowView?.(item)}</div>
              {renderActions(item, index)}
            </div>
          ))
        )}

        {editing ? (
          <Dialog
            open
            onOpenChange={(nextOpen) => {
              if (!nextOpen) setEditing(null);
            }}
          >
            <DialogContent overlayClassName="bg-[color-mix(in_srgb,var(--overlay,#000)_40%,transparent)]" className={cn("flex max-h-[calc(100dvh-2rem)] min-w-0 flex-col gap-0 overflow-hidden rounded-xl p-0 sm:max-w-[680px] sm:pb-0", editorClassName)} data-testid="clinical-entry-editor-dialog">
              <DialogHeader className="shrink-0 border-b border-border/50 bg-card px-4 py-3 pr-14 text-left">
                <DialogTitle className="text-[15px] font-semibold">
                  <SectionHeading icon={icon}>{editing.index === null
                    ? `${tx("Добавить", "Hinzufügen")}: ${title}`
                    : `${tx("Редактировать", "Bearbeiten")}: ${title}`}</SectionHeading>
                </DialogTitle>
              </DialogHeader>
              <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain bg-muted px-3 py-3 sm:px-4">
                {form(editing.draft, set)}
              </div>
              <DialogFooter className="mx-0 mb-0 shrink-0 rounded-none border-t border-border/50 bg-card px-4 py-3 pb-[max(0.75rem,env(safe-area-inset-bottom))]">
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  className="h-9 rounded-lg text-xs"
                  onClick={() => setEditing(null)}
                >
                  {tx("Отмена", "Abbrechen")}
                </Button>
                <Button
                  type="button"
                  size="sm"
                  className="h-9 rounded-lg text-xs"
                  disabled={busy || !isValid(editing.draft)}
                  onClick={submitDraft}
                >
                  {busy ? <LoaderCircle aria-hidden="true" className="size-3.5 animate-spin" /> : null}
                  {busy ? tx("Сохранение…", "Wird gespeichert…") : tx("Сохранить", "Speichern")}
                </Button>
              </DialogFooter>
            </DialogContent>
          </Dialog>
        ) : null}
      </div>
    </section>
  );
}
