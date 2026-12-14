import { useMemo, useState, type ReactNode } from "react";
import { Pencil, Plus, Trash2, type LucideIcon } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { SectionHeading } from "@/components/ui/section-heading";
import { TabsContent } from "@/components/ui/tabs";
import { toast } from "@/components/ui/toast";
import { cn } from "@/lib/utils";

import { runWithFinally } from "../../../model/async-task";
import { PatientSheetScaffold } from "../../shared/patient-sheet-scaffold";
import {
  clinicalSectionToneClasses,
  trimDraftStrings,
  type Bilingual,
  type ClinicalSectionGroup,
  type ClinicalSectionListViewArgs,
  type ClinicalSectionTone,
} from "./helpers";

export function ClinicalSection<T extends { id?: string | null }>(props: {
  lead?: ReactNode;
  icon?: LucideIcon;
  title: string;
  count?: ReactNode;
  items: T[];
  blank: () => T;
  isValid: (draft: T) => boolean;
  rowView?: (item: T) => ReactNode;
  listView?: (args: ClinicalSectionListViewArgs<T>) => ReactNode;
  form: (draft: T, set: (patch: Partial<T>) => void) => ReactNode;
  onSave: (next: T[]) => Promise<unknown>;
  canManage: boolean;
  tx: Bilingual;
  groups?: ClinicalSectionGroup[];
  groupOf?: (item: T) => string;
  tone?: ClinicalSectionTone;
  sectionClassName?: string;
  rowClassName?: string;
  headerAction?: ReactNode;
  editorClassName?: string;
  editorHasSections?: boolean;
}) {
  const {
    icon,
    title,
    count,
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
    sectionClassName,
    rowClassName,
    headerAction,
    editorClassName,
    lead,
  } = props;
  const tone = props.tone ?? "neutral";
  const editorHasSections = props.editorHasSections ?? false;
  const [optimisticList, setOptimisticList] = useState<{
    baseItems: T[];
    items: T[];
  } | null>(null);
  const [editing, setEditing] = useState<{ index: number | null; draft: T } | null>(null);
  const [busy, setBusy] = useState(false);

  const list = optimisticList?.baseItems === items ? optimisticList.items : items;

  const set = (patch: Partial<T>) =>
    setEditing((current) => (current ? { ...current, draft: { ...current.draft, ...patch } } : current));

  async function persist(next: T[]) {
    setBusy(true);
    await runWithFinally(
      async () => {
        let saved: unknown;
        try {
          saved = await onSave(next);
        } catch (error) {
          toast.error(error instanceof Error ? error.message : tx("Не удалось сохранить", "Speichern fehlgeschlagen"));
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
    const cleaned = trimDraftStrings(editing.draft);
    const next = [...list];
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
          onClick={() => void persist(list.filter((_, i) => i !== index))}
        >
          <Trash2 className="size-3.5" />
        </Button>
      </div>
    ) : null;

  const toneClasses = clinicalSectionToneClasses(tone);

  const renderRow = (item: T, position: number) => (
    <div
      key={item.id ?? `row-${position}`}
      className={cn(
        "grid grid-cols-[minmax(0,1fr)_auto] items-start gap-2.5 rounded-lg border px-3 py-2 [content-visibility:auto] [contain-intrinsic-size:auto_60px]",
        toneClasses.row,
        rowClassName,
      )}
    >
      <div className="min-w-0">{rowView ? rowView(item) : null}</div>
      {renderActions(item, position)}
    </div>
  );

  const indexed = useMemo(
    () => list.map((item, index) => ({ item, index })),
    [list],
  );
  const groupedRows = useMemo(() => {
    if (!groups || !groupOf) return null;
    const byGroup = new Map<string, typeof indexed>();
    for (const entry of indexed) {
      const key = groupOf(entry.item);
      const bucket = byGroup.get(key);
      if (bucket) bucket.push(entry);
      else byGroup.set(key, [entry]);
    }
    return byGroup;
  }, [groupOf, groups, indexed]);

  return (
    <section className={cn("rounded-xl border", toneClasses.section, sectionClassName)}>
      <header className={cn("flex flex-wrap items-center justify-between gap-3 border-b px-4 py-3", toneClasses.header)}>
        <div className="flex items-center gap-2">
          <h3 className="text-sm font-semibold text-foreground"><SectionHeading icon={icon}>{title}</SectionHeading></h3>
          {count ?? <Badge variant="outline" className="rounded-full text-[11px]">{list.length}</Badge>}
        </div>
        <div className={cn("flex flex-wrap items-center justify-end gap-2", headerAction && "w-full sm:w-auto")}>
          {headerAction}
          {canManage ? (
            <Button
              type="button"
              size="sm"
              variant="outline"
              className={cn("h-8 rounded-lg", toneClasses.addButton)}
              onClick={() => setEditing({ index: null, draft: blank() })}
            >
              <Plus className="size-3.5" />
              {tx("Добавить", "Hinzufügen")}
            </Button>
          ) : null}
        </div>
      </header>

      <div className={cn(listView && list.length > 0 ? "min-w-0" : "space-y-1.5 p-3")}>
        {lead}
        {list.length === 0 && !lead ? (
          <p className="px-1 py-4 text-center text-xs text-muted-foreground">
            {tx("Пока нет записей", "Noch keine Einträge")}
          </p>
        ) : null}

        {list.length > 0 ? (
          listView
            ? listView({ indexed, groups, groupOf, renderActions })
            : groups && groupedRows
              ? groups.map((group) => {
                  const rows = groupedRows.get(group.key) ?? [];
                  if (rows.length === 0) return null;
                  return (
                    <div key={group.key} className="space-y-1.5">
                      <p className="px-1 text-[11px] font-semibold text-muted-foreground">
                        {group.label}
                      </p>
                      {rows.map(({ item, index }) => renderRow(item, index))}
                    </div>
                  );
                })
              : indexed.map(({ item, index }) => renderRow(item, index))
        ) : null}

        {editing ? (
          <PatientSheetScaffold
            icon={icon}
            presentation="dialog"
            open
            onOpenChange={(open) => {
              if (!open) setEditing(null);
            }}
            width="form-heavy"
            maxWidthClassName={editorClassName}
            headerClassName={editorClassName ? "border-b border-border/70" : undefined}
            title={
              editing.index === null
                ? `${tx("Добавить", "Hinzufügen")}: ${title}`
                : `${tx("Редактировать", "Bearbeiten")}: ${title}`
            }
            footer={
              <>
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  className="h-8 rounded-lg"
                  onClick={() => setEditing(null)}
                >
                  {tx("Отмена", "Abbrechen")}
                </Button>
                <Button
                  type="button"
                  size="sm"
                  className="h-8 rounded-lg"
                  disabled={busy || !isValid(editing.draft)}
                  onClick={submitDraft}
                >
                  {tx("Сохранить", "Speichern")}
                </Button>
              </>
            }
          >
            {editorHasSections
              ? form(editing.draft, set)
              : <section className="min-w-0 space-y-3 rounded-xl border border-border/50 bg-card p-3.5">{form(editing.draft, set)}</section>}
          </PatientSheetScaffold>
        ) : null}
      </div>
    </section>
  );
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
      <span className="mb-1 block text-[11px] font-medium text-muted-foreground">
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
        onChange={(e) => onChange(e.target.checked)}
      />
      {label}
    </label>
  );
}

export function ClinicalWrapper({
  embedded,
  className,
  children,
}: {
  embedded: boolean;
  className?: string;
  children: ReactNode;
}) {
  if (embedded) return <div className={className}>{children}</div>;
  return (
    <TabsContent value="clinical" className={className}>
      {children}
    </TabsContent>
  );
}
