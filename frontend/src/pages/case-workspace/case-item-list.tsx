import {
  Suspense,
  lazy,
  useCallback,
  useMemo,
  useState,
  type Dispatch,
  type ReactNode,
  type SetStateAction,
} from "react";
import { Plus, type LucideIcon } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { hasFormChanges } from "@/lib/form-changes";
import { Button } from "@/components/ui/button";
import { CountBadge } from "@/components/ui-shell";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import { DEFAULT_DATA_TABLE_PAGE_SIZE } from "@/components/data-table/data-table-pager";
import type { ColumnDef } from "@/components/data-table/types";
import { useLang } from "@/lib/i18n";
import { formatCount, type PluralWords } from "@/lib/i18n/plural";
import { cn } from "@/lib/utils";

import { Panel } from "./primitives";

const LazyCaseItemEditSheet = lazy(() =>
  import("./item-sheet").then((mod) => ({ default: mod.CaseItemEditSheet })),
);

type SheetState =
  | { mode: "closed" }
  | { mode: "create"; nonce: number }
  | { mode: "edit"; index: number; nonce: number };

export type CaseItemListProps<T> = {
  icon?: LucideIcon;
  title: string;
  description?: string;
  items: readonly T[];
  blankItem: T;
  cloneItem: (item: T) => T;
  isValid: (form: T) => boolean;
  validate?: (form: T) => string | null;
  save: (nextItems: T[]) => Promise<boolean>;
  cardContent?: (item: T, index: number) => ReactNode;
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

type CaseItemEditorHostProps<T> = {
  sheet: Exclude<SheetState, { mode: "closed" }>;
  icon?: LucideIcon;
  items: readonly T[];
  initialValue: T;
  isValid: (form: T) => boolean;
  validate?: (form: T) => string | null;
  save: (nextItems: T[]) => Promise<boolean>;
  formContent: CaseItemListProps<T>["formContent"];
  busy: boolean;
  sectionError: string;
  canEdit: boolean;
  sheetTitle: { create: string; edit: string };
  sheetDescription?: string;
  sheetWidth: "default" | "wide";
  editorPresentation: "sheet" | "dialog";
  missingPrimaryMessage: string;
  onClose: () => void;
};

function CaseItemEditorHost<T>({
  sheet,
  icon,
  items,
  initialValue,
  isValid,
  validate,
  save,
  formContent,
  busy,
  sectionError,
  canEdit,
  sheetTitle,
  sheetDescription,
  sheetWidth,
  editorPresentation,
  missingPrimaryMessage,
  onClose,
}: CaseItemEditorHostProps<T>) {
  const { t } = useLang();
  const [initialForm] = useState<T>(() => initialValue);
  const [form, setForm] = useState<T>(() => initialValue);
  const [validationError, setValidationError] = useState("");
  const [saveFailedFallback, setSaveFailedFallback] = useState("");
  const dirty = hasFormChanges(form, initialForm);

  const updateField = useCallback(
    <K extends keyof T>(field: K, value: T[K]) => {
      setForm((current) => ({ ...current, [field]: value }));
    },
    [],
  );

  async function handleSubmit() {
    if (!canEdit || busy || (sheet.mode === "edit" && !dirty)) return;

    if (!isValid(form)) {
      setValidationError(missingPrimaryMessage);
      return;
    }
    const customError = validate?.(form);
    if (customError) {
      setValidationError(customError);
      return;
    }

    setValidationError("");
    setSaveFailedFallback("");

    const mutable = [...items];
    if (sheet.mode === "create") {
      mutable.push(form);
    } else {
      mutable[sheet.index] = form;
    }
    const ok = await save(mutable);
    if (ok) {
      onClose();
    } else {
      setSaveFailedFallback(t.cases_workspace_item_save_failed);
    }
  }

  async function handleDelete() {
    if (sheet.mode !== "edit" || !canEdit) return;
    setValidationError("");
    setSaveFailedFallback("");
    const mutable = items.filter((_, idx) => idx !== sheet.index);
    const ok = await save(mutable);
    if (ok) {
      onClose();
    } else {
      setSaveFailedFallback(t.cases_workspace_item_remove_failed);
    }
  }

  const displayedError =
    validationError || (saveFailedFallback ? sectionError || saveFailedFallback : sectionError);

  return (
    <Suspense fallback={null}>
      <LazyCaseItemEditSheet
        icon={icon}
        dirty={dirty}
        open
        onOpenChange={(nextOpen) => {
          if (!nextOpen) onClose();
        }}
        mode={sheet.mode}
        title={sheet.mode === "edit" ? sheetTitle.edit : sheetTitle.create}
        description={sheetDescription}
        busy={busy}
        error={displayedError}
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
      </LazyCaseItemEditSheet>
    </Suspense>
  );
}

export function CaseItemList<T>(props: CaseItemListProps<T>) {
  const {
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
    emptyTitle,
    emptyHint,
    addFirstLabel,
    missingPrimaryMessage,
  } = props;
  const sheetWidth = props.sheetWidth ?? "default";
  const editorPresentation = props.editorPresentation ?? "sheet";

  const { lang, t } = useLang();
  const [sheet, setSheet] = useState<SheetState>({ mode: "closed" });

  const closeSheet = useCallback(() => {
    setSheet({ mode: "closed" });
  }, []);

  function openCreate() {
    if (!canEdit) return;
    setSheet((current) => ({
      mode: "create",
      nonce: current.mode === "closed" ? 1 : current.nonce + 1,
    }));
  }

  function openEdit(index: number) {
    if (!items[index]) return;
    setSheet((current) => ({
      mode: "edit",
      index,
      nonce: current.mode === "closed" ? 1 : current.nonce + 1,
    }));
  }

  const rowIndexes = useMemo(() => {
    const map = new Map<T, number>();
    items.forEach((item, index) => map.set(item, index));
    return map;
  }, [items]);

  const editorInitialValue =
    sheet.mode === "create"
      ? cloneItem(blankItem)
      : sheet.mode === "edit" && items[sheet.index]
        ? cloneItem(items[sheet.index])
        : null;

  const editorOverlay =
    sheet.mode !== "closed" && editorInitialValue !== null ? (
      <CaseItemEditorHost
        key={`${sheet.mode}:${sheet.mode === "edit" ? sheet.index : "new"}:${sheet.nonce}`}
        sheet={sheet}
        icon={icon}
        items={items}
        initialValue={editorInitialValue}
        isValid={isValid}
        validate={validate}
        save={save}
        formContent={formContent}
        busy={busy}
        sectionError={sectionError}
        canEdit={canEdit}
        sheetTitle={sheetTitle}
        sheetDescription={sheetDescription}
        sheetWidth={sheetWidth}
        editorPresentation={editorPresentation}
        missingPrimaryMessage={missingPrimaryMessage}
        onClose={closeSheet}
      />
    ) : null;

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
        {editorOverlay}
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

        {items.length === 0 ? (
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
                  "group relative flex flex-col gap-2 rounded-xl border border-border/50 bg-card px-4 py-3 text-left transition-colors [content-visibility:auto] [contain-intrinsic-size:auto_108px]",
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
      {editorOverlay}
    </>
  );
}
