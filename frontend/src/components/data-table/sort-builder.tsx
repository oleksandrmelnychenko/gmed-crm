import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { ArrowDown, ArrowUp, ArrowUpDown, ChevronDown, ChevronUp, Plus, X } from "lucide-react";
import { memo, useCallback, useMemo, useRef, useState, type RefObject } from "react";

import { Button } from "@/components/ui/button";
import { FloatingLayer } from "@/components/ui/floating-layer";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import { MAX_SORT_STACK } from "./sort-logic";
import type { ColumnDef, SortDir, SortKey, SortStack } from "./types";
import { useOutsideClose } from "./use-outside-close";
import { fixedDropdownStyle, useFixedDropdownPosition } from "./use-fixed-dropdown-position";

export type SortBuilderTranslations = {
  buttonLabel?: string;
  addSort?: string;
  clearAll?: string;
  ascending?: string;
  descending?: string;
  emptyHint?: string;
  moveUp?: string;
  moveDown?: string;
  remove?: string;
  unknownValue?: string;
};

export type SortBuilderProps<T> = {
  columns: readonly ColumnDef<T>[];
  value: SortStack;
  onChange: (next: SortStack) => void;
  translations?: SortBuilderTranslations;
  className?: string;
};

type SortBuilderPanelProps<T> = {
  anchorRef: RefObject<HTMLDivElement | null>;
  columns: readonly ColumnDef<T>[];
  value: SortStack;
  onChange: (next: SortStack) => void;
  translations: SortBuilderTranslations;
  fallbackEmptyHint: string;
  onClose: () => void;
};

function SortBuilderPanel<T>({
  anchorRef,
  columns,
  value,
  onChange,
  translations,
  fallbackEmptyHint,
  onClose,
}: SortBuilderPanelProps<T>) {
  const panelRef = useRef<HTMLDivElement | null>(null);
  const panelPosition = useFixedDropdownPosition(anchorRef, panelRef, true);
  useOutsideClose(anchorRef, onClose, { enabled: true, panelRef });

  const sortable = useMemo(() => columns.filter((c) => c.sortable), [columns]);

  const availableForIndex = (index: number): ColumnDef<T>[] => {
    const usedOthers = new Set<string>();
    for (let i = 0; i < value.length; i += 1) {
      if (i !== index) {
        usedOthers.add(value[i].field);
      }
    }
    return sortable.filter((c) => !usedOthers.has(c.id));
  };

  const updateAt = (index: number, patch: Partial<SortKey>) => {
    const next = value.slice();
    next[index] = { ...next[index], ...patch };
    onChange(next);
  };

  const removeAt = (index: number) => {
    onChange(value.filter((_, i) => i !== index));
  };

  const moveUp = (index: number) => {
    if (index === 0) return;
    const next = value.slice();
    [next[index - 1], next[index]] = [next[index], next[index - 1]];
    onChange(next);
  };

  const moveDown = (index: number) => {
    if (index === value.length - 1) return;
    const next = value.slice();
    [next[index + 1], next[index]] = [next[index], next[index + 1]];
    onChange(next);
  };

  const addSort = () => {
    const used = new Set(value.map((s) => s.field));
    const firstAvailable = sortable.find((c) => !used.has(c.id));
    if (!firstAvailable) return;
    onChange([...value, { field: firstAvailable.id, dir: "asc" }]);
  };

  const clearAll = () => onChange([]);

  return (
    <FloatingLayer>
      <div
        ref={panelRef}
        role="menu"
        data-table-sort-menu
        className="fixed z-[110] flex w-96 max-w-[calc(100vw-1rem)] flex-col rounded-lg border border-border bg-popover p-1.5 text-popover-foreground shadow-xl"
        style={fixedDropdownStyle(panelPosition)}
      >
        {value.length === 0 ? (
          <div className="px-3 py-4 text-center text-xs text-muted-foreground">
            {translations.emptyHint ?? fallbackEmptyHint}
          </div>
        ) : (
          <div className="flex flex-col gap-1">
            {value.map((key, index) => (
              <SortRow
                key={key.field}
                sortKey={key}
                columns={availableForIndex(index)}
                canMoveUp={index > 0}
                canMoveDown={index < value.length - 1}
                onUpdate={(patch) => updateAt(index, patch)}
                onRemove={() => removeAt(index)}
                onMoveUp={() => moveUp(index)}
                onMoveDown={() => moveDown(index)}
                translations={translations}
              />
            ))}
          </div>
        )}
        <div className="mt-1 flex flex-wrap items-center justify-between gap-1 border-t border-border pt-1.5">
          <Button
            type="button"
            variant="ghost"
            size="xs"
            className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0"
            disabled={value.length >= MAX_SORT_STACK || sortable.length <= value.length}
            onClick={addSort}
          >
            <Plus className="size-3" />
            <span>{translations.addSort}</span>
          </Button>
          {value.length > 0 ? (
            <Button
              type="button"
              variant="ghost"
              size="xs"
              className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0"
              onClick={clearAll}
            >
              {translations.clearAll}
            </Button>
          ) : null}
        </div>
      </div>
    </FloatingLayer>
  );
}

function SortBuilderInner<T>({
  columns,
  value,
  onChange,
  translations,
  className,
}: SortBuilderProps<T>) {
  const { t } = useLang();
  const resolvedTranslations = useMemo<SortBuilderTranslations>(
    () => ({
      buttonLabel: t.common_sort,
      addSort: t.table_sort_add,
      clearAll: t.common_clear,
      ascending: t.table_sort_ascending,
      descending: t.table_sort_descending,
      emptyHint: t.table_no_sort_applied,
      moveUp: t.table_sort_move_up,
      moveDown: t.table_sort_move_down,
      remove: t.table_sort_remove,
      unknownValue: t.common_unknown_value,
      ...translations,
    }),
    [t, translations],
  );
  const [open, setOpen] = useState(false);
  const menuRef = useRef<HTMLDivElement | null>(null);
  const closeMenu = useCallback(() => setOpen(false), []);

  const activeSummary = useMemo(() => {
    if (value.length === 0) return resolvedTranslations.buttonLabel ?? t.common_sort;
    const first = value[0];
    const firstCol = columns.find((c) => c.id === first.field);
    const firstLabel =
      firstCol?.label ?? resolvedTranslations.unknownValue ?? t.common_unknown_value;
    const extra = value.length > 1 ? ` +${value.length - 1}` : "";
    return `${firstLabel} ${first.dir === "asc" ? "↑" : "↓"}${extra}`;
  }, [
    columns,
    resolvedTranslations.buttonLabel,
    resolvedTranslations.unknownValue,
    t.common_sort,
    t.common_unknown_value,
    value,
  ]);

  return (
    <div ref={menuRef} className={cn("relative inline-block", className)}>
      <Button
        type="button"
        variant="outline"
        size="sm"
        aria-expanded={open}
        aria-haspopup="menu"
        onClick={() => setOpen((v) => !v)}
      >
        <ArrowUpDown className="size-3.5" />
        <span className="tabular-nums">{activeSummary}</span>
        <ChevronDown className="size-3.5 text-muted-foreground" />
      </Button>
      {open ? (
        <SortBuilderPanel
          anchorRef={menuRef}
          columns={columns}
          value={value}
          onChange={onChange}
          translations={resolvedTranslations}
          fallbackEmptyHint={t.table_no_sort_applied}
          onClose={closeMenu}
        />
      ) : null}
    </div>
  );
}

export const SortBuilder = memo(SortBuilderInner) as typeof SortBuilderInner;

type SortRowProps<T> = {
  sortKey: SortKey;
  columns: readonly ColumnDef<T>[];
  canMoveUp: boolean;
  canMoveDown: boolean;
  onUpdate: (patch: Partial<SortKey>) => void;
  onRemove: () => void;
  onMoveUp: () => void;
  onMoveDown: () => void;
  translations?: SortBuilderTranslations;
};

function SortRowInner<T>({
  sortKey,
  columns,
  canMoveUp,
  canMoveDown,
  onUpdate,
  onRemove,
  onMoveUp,
  onMoveDown,
  translations,
}: SortRowProps<T>) {
  const dirLabel = sortKey.dir === "asc"
    ? translations?.ascending ?? ""
    : translations?.descending ?? "";

  const toggleDir = () => {
    const next: SortDir = sortKey.dir === "asc" ? "desc" : "asc";
    onUpdate({ dir: next });
  };

  return (
    <div className="flex flex-wrap items-center gap-1 rounded-md p-1 hover:bg-muted/50 sm:flex-nowrap">
      <div className="flex items-center gap-0.5 lg:pointer-fine:flex-col lg:pointer-fine:gap-0">
        <button
          type="button"
          onClick={onMoveUp}
          disabled={!canMoveUp}
          aria-label={translations?.moveUp}
          title={translations?.moveUp}
          className="inline-flex min-h-9 min-w-9 items-center justify-center rounded-md text-muted-foreground hover:bg-muted hover:text-foreground disabled:opacity-30 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:h-3.5 lg:pointer-fine:min-h-0 lg:pointer-fine:w-5 lg:pointer-fine:min-w-0"
        >
          <ChevronUp className="size-3.5 lg:pointer-fine:size-3" />
        </button>
        <button
          type="button"
          onClick={onMoveDown}
          disabled={!canMoveDown}
          aria-label={translations?.moveDown}
          title={translations?.moveDown}
          className="inline-flex min-h-9 min-w-9 items-center justify-center rounded-md text-muted-foreground hover:bg-muted hover:text-foreground disabled:opacity-30 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:h-3.5 lg:pointer-fine:min-h-0 lg:pointer-fine:w-5 lg:pointer-fine:min-w-0"
        >
          <ChevronDown className="size-3.5 lg:pointer-fine:size-3" />
        </button>
      </div>
      <NativeComboboxSelect
        value={sortKey.field}
        onChange={(e) => onUpdate({ field: e.target.value })}
        className="h-9 min-h-9 min-w-32 flex-1 rounded-md border border-input bg-field px-2 text-sm outline-none focus:border-ring focus:ring-2 focus:ring-ring/30 pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0 lg:pointer-fine:text-xs"
      >
        <option value={sortKey.field}>
          {columns.find((c) => c.id === sortKey.field)?.label ?? translations?.unknownValue}
        </option>
        {columns.map((c) =>
          c.id === sortKey.field ? null : (
            <option key={c.id} value={c.id}>
              {c.label}
            </option>
          ),
        )}
      </NativeComboboxSelect>
      <button
        type="button"
        onClick={toggleDir}
        aria-label={dirLabel}
        title={dirLabel}
        className="inline-flex min-h-9 min-w-9 shrink-0 items-center justify-center gap-0.5 rounded-md border border-input bg-field text-xs hover:bg-muted pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0 lg:pointer-fine:w-10 lg:pointer-fine:min-w-0"
      >
        {sortKey.dir === "asc" ? (
          <ArrowUp className="size-3.5 lg:pointer-fine:size-3" />
        ) : (
          <ArrowDown className="size-3.5 lg:pointer-fine:size-3" />
        )}
      </button>
      <button
        type="button"
        onClick={onRemove}
        aria-label={translations?.remove}
        title={translations?.remove}
        className="inline-flex min-h-9 min-w-9 shrink-0 items-center justify-center rounded-md text-muted-foreground hover:bg-muted hover:text-foreground pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:size-7 lg:pointer-fine:min-h-0 lg:pointer-fine:min-w-0"
      >
        <X className="size-3.5 lg:pointer-fine:size-3" />
      </button>
    </div>
  );
}

const SortRow = memo(SortRowInner) as typeof SortRowInner;
