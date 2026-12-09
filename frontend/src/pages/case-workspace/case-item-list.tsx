import { SectionHeading } from "@/components/ui/section-heading";
import { hasFormChanges } from "@/lib/form-changes";
import {
  useCallback,
  useEffect,
  useMemo,
  useState,
  type Dispatch,
  type ReactNode,
  type SetStateAction,
} from "react";
import { Plus, type LucideIcon } from "lucide-react";

import { Button } from "@/components/ui/button";
import { CountBadge } from "@/components/ui-shell";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import { DEFAULT_DATA_TABLE_PAGE_SIZE } from "@/components/data-table/data-table-pager";
import type { ColumnDef } from "@/components/data-table/types";
import { useLang } from "@/lib/i18n";
import { formatCount, type PluralWords } from "@/lib/i18n/plural";
import { cn } from "@/lib/utils";

import { CaseItemEditSheet } from "./item-sheet";
import { Panel } from "./primitives";

type SheetState =
  | { mode: "closed" }
  | { mode: "create" }
  | { mode: "edit"; index: number };

export type CaseItemListProps<T> = {
  icon?: LucideIcon;
  title: string;
  /** Not shown (owner 2026-11-15: no explanatory subtitles). */
  description?: string;
  items: readonly T[];
  blankItem: T;
  cloneItem: (item: T) => T;
  isValid: (form: T) => boolean;
  validate?: (form: T) => string | null;
  save: (nextItems: T[]) => Promise<boolean>;
  cardContent?: (item: T, index: number) => ReactNode;
  /** When provided, the section renders as a standard DataTableSurface instead of a card grid. */
  columns?: readonly ColumnDef<T>[];
  formContent: (args: {
    form: T;
    setForm: Dispatch<SetStateAction<T>>;
    updateField: <K extends keyof T>(field: K, value: T[K]) => void;
    disabled: boolean;
  }) => ReactNode;
  busy: boolean;
  sectionError: string;
  canEdit: boolean;
  sheetTitle: { create: string; edit: string };
  sheetDescription?: string;
  sheetWidth?: "default" | "wide";
  editorPresentation?: "sheet" | "dialog";
  emptyTitle: string;
  emptyHint?: string;
  addFirstLabel: string;
  missingPrimaryMessage: string;
};

function caseItemStableKey(item: unknown) {
  if (item && typeof item === "object") {
    const record = item as { id?: unknown };
    if (record.id != null) {
      return String(record.id);
    }
  }
  try {
    return JSON.stringify(item);
  } catch {
    return String(item);
  }
}

const CASE_ITEM_COUNT_WORDS: PluralWords = {
  ru: ["запись", "записи", "записей"],
  de: ["Eintrag", "Einträge"],
};

export function CaseItemList<T>({
  icon,
  title,
  items,
  blankItem,
  cloneItem,
  isValid,
  validate,
  save,
  cardContent,
  columns,
  formContent,
  busy,
  sectionError,
  canEdit,
  sheetTitle,
  sheetDescription,
  sheetWidth = "default",
  editorPresentation = "sheet",
  emptyTitle,
  emptyHint,
  addFirstLabel,
  missingPrimaryMessage,
}: CaseItemListProps<T>) {
  const { lang, t } = useLang();
  const [sheet, setSheet] = useState<SheetState>({ mode: "closed" });
  const [form, setForm] = useState<T>(() => cloneItem(blankItem));
  const [sheetError, setSheetError] = useState("");

  const [initialForm, setInitialForm] = useState(form);
  const dirty = hasFormChanges(form, initialForm);

  const closeSheet = useCallback(() => {
    setSheet({ mode: "closed" });
    setSheetError("");
  }, []);

  useEffect(() => {
    if (sheet.mode !== "closed" && sectionError) {
      // Mirror the section-level error into the open sheet so the user sees it
      // without losing their in-progress form.
      setSheetError(sectionError);
    }
  }, [sectionError, sheet.mode]);

  const updateField = useCallback(
    <K extends keyof T>(field: K, value: T[K]) => {
      setForm((current) => ({ ...current, [field]: value }));
    },
    [],
  );

  function openCreate() {
    if (!canEdit) return;
    const initial = cloneItem(blankItem);
    setInitialForm(initial);
    setForm(initial);
    setSheetError("");
    setSheet({ mode: "create" });
  }

  function openEdit(index: number) {
    const item = items[index];
    if (!item) return;
    const initial = cloneItem(item);
    setInitialForm(initial);
    setForm(initial);
    setSheetError("");
    setSheet({ mode: "edit", index });
  }

  async function handleSubmit() {
    if (!canEdit || busy || (sheet.mode === "edit" && !dirty)) return;

    if (!isValid(form)) {
      setSheetError(missingPrimaryMessage);
      return;
    }
    const customError = validate?.(form);
    if (customError) {
      setSheetError(customError);
      return;
    }

    const mutable = [...items];
    if (sheet.mode === "create") {
      mutable.push(form);
    } else if (sheet.mode === "edit") {
      mutable[sheet.index] = form;
    } else {
      return;
    }
    const ok = await save(mutable);
    if (ok) {
      closeSheet();
    } else {
      setSheetError(t.cases_workspace_item_save_failed);
    }
  }

  async function handleDelete() {
    if (sheet.mode !== "edit") return;
    if (!canEdit) return;
    const mutable = items.filter((_, idx) => idx !== sheet.index);
    const ok = await save(mutable);
    if (ok) {
      closeSheet();
    } else {
      setSheetError(t.cases_workspace_item_remove_failed);
    }
  }

  const populated = items.length > 0;

  const rowIndexes = useMemo(() => {
    const map = new Map<T, number>();
    items.forEach((item, index) => map.set(item, index));
    return map;
  }, [items]);

  if (columns) {
    return (
      <>
        <div className="space-y-3">
          {sectionError ? (
            <div className="rounded-xl border border-rose-200 bg-rose-50 px-4 py-3 text-sm text-rose-700">
              {sectionError}
            </div>
          ) : null}
          <DataTableSurface
            rows={items}
            columns={columns}
            rowId={(item) => `${rowIndexes.get(item) ?? caseItemStableKey(item)}`}
            dictionary={t as unknown as Record<string, string>}
            loading={busy}
            onRowClick={
              canEdit
                ? (item) => {
                    const index = rowIndexes.get(item);
                    if (index != null) openEdit(index);
                  }
                : undefined
            }
            pagination={{
              pageSize: DEFAULT_DATA_TABLE_PAGE_SIZE,
              resetKey: String(items.length),
            }}
            emptyState={
              <div className="px-4 py-8 text-center">
                <p className="text-sm font-medium text-foreground">{emptyTitle}</p>
                {emptyHint ? (
                  <p className="mt-1 text-xs leading-relaxed text-muted-foreground">
                    {emptyHint}
                  </p>
                ) : null}
                {canEdit ? (
                  <Button
                    type="button"
                    className="mt-4 h-8 rounded-lg"
                    onClick={openCreate}
                    disabled={busy}
                  >
                    <Plus className="size-4" />
                    {addFirstLabel}
                  </Button>
                ) : null}
              </div>
            }
            toolbarStart={
              <>
                <span className="flex shrink-0 items-center gap-2 self-center text-[13px] font-semibold tracking-tight text-foreground">
                  <SectionHeading icon={icon}>{title}</SectionHeading>
                </span>
                {canEdit ? (
                  <Button
                    type="button"
                    size="sm"
                    className="h-8 shrink-0 self-center rounded-lg"
                    onClick={openCreate}
                    disabled={busy}
                  >
                    <Plus className="size-3.5" />
                    {t.cases_workspace_item_add}
                  </Button>
                ) : null}
                <span aria-hidden className="mx-1 h-4 w-px shrink-0 self-center bg-border" />
              </>
            }
          />
        </div>

        <CaseItemEditSheet icon={icon} dirty={dirty}
          open={sheet.mode !== "closed"}
          onOpenChange={(nextOpen) => {
            if (!nextOpen) closeSheet();
          }}
          mode={sheet.mode === "edit" ? "edit" : "create"}
          title={sheet.mode === "edit" ? sheetTitle.edit : sheetTitle.create}
          description={sheetDescription}
          busy={busy}
          error={sheetError}
          canSubmit={canEdit && isValid(form)}
          canDelete={canEdit}
          onSubmit={handleSubmit}
          onDelete={sheet.mode === "edit" ? handleDelete : undefined}
          width={sheetWidth}
          presentation={editorPresentation}
        >
          {formContent({
            form,
            setForm,
            updateField,
            disabled: !canEdit || busy,
          })}
        </CaseItemEditSheet>
      </>
    );
  }

  return (
    <>
      <Panel
        icon={icon}
        title={title}
        action={
          <>
            <CountBadge>
              {formatCount(lang, items.length, CASE_ITEM_COUNT_WORDS)}
            </CountBadge>
            {canEdit ? (
              <Button
                type="button"
                size="sm"
                className="h-8 rounded-lg"
                onClick={openCreate}
                disabled={busy}
              >
                <Plus className="size-4" />
                {t.cases_workspace_item_add}
              </Button>
            ) : null}
          </>
        }
      >
        {sectionError ? (
          <div className="mb-4 rounded-xl border border-rose-200 bg-rose-50 px-4 py-3 text-sm text-rose-700">
            {sectionError}
          </div>
        ) : null}

        {!populated ? (
          <div className="rounded-xl border border-dashed border-border/60 bg-muted/25 px-4 py-8 text-center">
            <p className="text-sm font-medium text-foreground">{emptyTitle}</p>
            {emptyHint ? (
              <p className="mt-1 text-xs leading-relaxed text-muted-foreground">
                {emptyHint}
              </p>
            ) : null}
            {canEdit ? (
              <Button
                type="button"
                className="mt-4 h-8 rounded-lg"
                onClick={openCreate}
                disabled={busy}
              >
                <Plus className="size-4" />
                {addFirstLabel}
              </Button>
            ) : null}
          </div>
        ) : (
          <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
            {items.map((item, index) => (
              <button
                type="button"
                key={caseItemStableKey(item)}
                onClick={() => openEdit(index)}
                disabled={busy || !canEdit}
                className={cn(
                  "group relative flex flex-col gap-2 rounded-xl border border-border/50 bg-card px-4 py-3 text-left transition-colors",
                  "hover:border-border hover:bg-muted/30 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/40",
                  "disabled:opacity-60 disabled:cursor-not-allowed",
                )}
              >
                {cardContent?.(item, index)}
              </button>
            ))}
          </div>
        )}
      </Panel>

      <CaseItemEditSheet icon={icon} dirty={dirty}
        open={sheet.mode !== "closed"}
        onOpenChange={(nextOpen) => {
          if (!nextOpen) closeSheet();
        }}
        mode={sheet.mode === "edit" ? "edit" : "create"}
        title={sheet.mode === "edit" ? sheetTitle.edit : sheetTitle.create}
        description={sheetDescription}
        busy={busy}
        error={sheetError}
        canSubmit={canEdit && isValid(form)}
        canDelete={canEdit}
        onSubmit={handleSubmit}
        onDelete={sheet.mode === "edit" ? handleDelete : undefined}
        width={sheetWidth}
          presentation={editorPresentation}
      >
        {formContent({
          form,
          setForm,
          updateField,
          disabled: !canEdit || busy,
        })}
      </CaseItemEditSheet>
    </>
  );
}
