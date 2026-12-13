import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { ChevronDown, Plus, Search, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";

import { Button } from "@/components/ui/button";
import { FloatingLayer } from "@/components/ui/floating-layer";
import { Input } from "@/components/ui/input";
import { formatAppDate } from "@/lib/app-time-zone";
import { useLang, useLanguageBound } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import { FilterValueInput } from "./filter-value-input";
import {
  OPERATORS_BY_FIELD_TYPE,
  defaultOperatorForFieldType,
  defaultValueForOperator,
  labelForFieldOperator,
  operatorTakesValue,
  type FilterOperatorLabels,
  useFilterOperatorLabels,
  valueForOperatorChange,
} from "./filter-operator-meta";
import type {
  ColumnDef,
  FilterFieldType,
  FilterOperator,
  FilterOption,
  FilterPredicate,
  FilterValue,
} from "./types";
import { useOutsideClose } from "./use-outside-close";
import { fixedDropdownStyle, useFixedDropdownPosition } from "./use-fixed-dropdown-position";

function generatePredicateId(): string {
  return `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`;
}

function resolveOptions<T>(
  column: ColumnDef<T>,
  rows: readonly T[],
): FilterOption[] {
  if (!column.filterOptions) return [];
  if (typeof column.filterOptions === "function") return column.filterOptions(rows);
  return column.filterOptions.slice();
}

function hasEmptyEditableValue(predicate: FilterPredicate): boolean {
  if (!operatorTakesValue(predicate.operator)) return false;
  const { value } = predicate;
  if (value == null) return true;
  if (typeof value === "string") return value.trim() === "";
  if (Array.isArray(value)) return value.length === 0;
  if (typeof value === "object") {
    if ("from" in value || "to" in value) {
      return !value.from && !value.to;
    }
    if ("days" in value) {
      return !Number.isFinite(value.days) || value.days <= 0;
    }
  }
  return false;
}

export function valueSummary(
  predicate: FilterPredicate,
  options: readonly FilterOption[],
  translations?: FilterBuilderTranslations,
  fieldType?: FilterFieldType,
): string {
  const { operator, value } = predicate;
  if (!operatorTakesValue(operator)) return "";
  // Dates read DD.MM.YYYY everywhere, also on the filter chip (QA 2026-10-31).
  const shownDate = (day: string) => (fieldType === "date" ? formatAppDate(day) || day : day);
  if (operator === "between") {
    const range = (value ?? {}) as { from?: string; to?: string };
    if (range.from && range.to) return `${shownDate(range.from)} → ${shownDate(range.to)}`;
    if (range.from) {
      return `${labelForFieldOperator("after", fieldType, translations?.operatorLabels)} ${shownDate(range.from)}`;
    }
    if (range.to) {
      return `${labelForFieldOperator("before", fieldType, translations?.operatorLabels)} ${shownDate(range.to)}`;
    }
    return translations?.notSet ?? "";
  }
  if (operator === "last_n_days") {
    const days = typeof value === "object" && value && "days" in value
      ? (value as { days: number }).days
      : 0;
    return `${days}${translations?.daysSuffix ?? ""}`;
  }
  if (Array.isArray(value)) {
    if (value.length === 0) return translations?.notSet ?? "";
    const labels = value.map(
      (v) => options.find((o) => o.value === v)?.label ?? translations?.unknownValue ?? "",
    );
    if (labels.length <= 2) return labels.join(", ");
    return `${labels.slice(0, 2).join(", ")} +${labels.length - 2}`;
  }
  if (typeof value === "boolean") {
    return value ? translations?.yes ?? "" : translations?.no ?? "";
  }
  if (value == null || value === "") return translations?.notSet ?? "";
  if (typeof value === "string" && fieldType === "date") return shownDate(value);
  const opt = options.find((o) => o.value === String(value));
  if (opt) return opt.label;
  return options.length > 0 ? translations?.unknownValue ?? "" : String(value);
}

export type FilterBuilderTranslations = {
  addFilter?: string;
  clearAll?: string;
  searchPlaceholder?: string;
  noFields?: string;
  remove?: string;
  valuePlaceholder?: string;
  daysSuffix?: string;
  notSet?: string;
  unknownValue?: string;
  yes?: string;
  no?: string;
  operatorLabels?: FilterOperatorLabels;
};

/**
 * The group a field belongs to, as the field picker shows it: the table's
 * translated group name (the same names as the columns menu). A group key
 * without a name ("identity", "audit") is left out instead of being printed
 * raw (QA 2026-10-11, N-17 for every table).
 */
export function filterColumnGroupLabel(
  group: string | undefined,
  groupLabels?: Readonly<Record<string, string>>,
): string | null {
  if (!group) return null;
  const label = groupLabels?.[group]?.trim();
  if (label) return label;
  return /^[a-z0-9_-]+$/.test(group) ? null : group;
}

export type FilterBuilderProps<T> = {
  columns: readonly ColumnDef<T>[];
  rows: readonly T[];
  filters: readonly FilterPredicate[];
  onChange: (next: FilterPredicate[]) => void;
  translations?: FilterBuilderTranslations;
  /** Translated names of the column groups (`ColumnDef.group` → name). */
  groupLabels?: Readonly<Record<string, string>>;
  className?: string;
};

export function FilterBuilder<T>({
  columns,
  rows,
  filters,
  onChange,
  translations,
  groupLabels,
  className,
}: FilterBuilderProps<T>) {
  const { t } = useLang();
  const resolvedTranslations: FilterBuilderTranslations = {
    addFilter: t.table_filter,
    clearAll: t.common_clear,
    searchPlaceholder: t.table_filter_search_fields,
    noFields: t.table_filter_no_fields,
    remove: t.table_filter_remove,
    valuePlaceholder: t.table_filter_value,
    daysSuffix: t.table_filter_days_suffix,
    notSet: t.common_not_set,
    unknownValue: t.common_unknown_value,
    yes: t.common_yes,
    no: t.common_no,
    ...translations,
    operatorLabels: {
      contains: t.filter_op_contains,
      does_not_contain: t.filter_op_does_not_contain,
      is_empty: t.filter_op_is_empty,
      is_not_empty: t.filter_op_is_not_empty,
      is: t.filter_op_is,
      is_not: t.filter_op_is_not,
      is_any_of: t.filter_op_is_any_of,
      is_none_of: t.filter_op_is_none_of,
      has_any: t.filter_op_has_any,
      has_all: t.filter_op_has_all,
      has_none: t.filter_op_has_none,
      before: t.filter_op_before,
      after: t.filter_op_after,
      between: t.filter_op_between,
      last_n_days: t.filter_op_last_n_days,
      equals: t.filter_op_equals,
      ...translations?.operatorLabels,
    },
  };
  const addFilter = resolvedTranslations.addFilter ?? t.table_filter;
  const clearAll = resolvedTranslations.clearAll ?? t.common_clear;

  const filterable = useMemo(
    () => columns.filter((c) => Boolean(c.filterType)),
    [columns],
  );

  const [pickerOpen, setPickerOpen] = useState(false);
  const [pickerQuery, setPickerQuery] = useState("");
  const pickerRef = useRef<HTMLDivElement | null>(null);
  const pickerMenuRef = useRef<HTMLDivElement | null>(null);
  const pickerPosition = useFixedDropdownPosition(pickerRef, pickerMenuRef, pickerOpen);
  useOutsideClose(pickerRef, () => setPickerOpen(false), { enabled: pickerOpen, panelRef: pickerMenuRef });

  const [editing, setEditing] = useState<string | null>(null);
  const dismissedAutoEditIds = useRef<Set<string>>(new Set());

  useEffect(() => {
    const filterIds = new Set(filters.map((filter) => filter.id));
    for (const id of dismissedAutoEditIds.current) {
      if (!filterIds.has(id)) dismissedAutoEditIds.current.delete(id);
    }

    if (editing && filterIds.has(editing)) return;
    const emptyFilter = filters.find(
      (filter) =>
        hasEmptyEditableValue(filter) &&
        !dismissedAutoEditIds.current.has(filter.id),
    );
    if (emptyFilter) setEditing(emptyFilter.id);
  }, [editing, filters]);

  const handleAdd = (column: ColumnDef<T>) => {
    const type: FilterFieldType = column.filterType ?? "text";
    const operator = defaultOperatorForFieldType(type);
    const newPredicate: FilterPredicate = {
      id: generatePredicateId(),
      field: column.id,
      operator,
      value: defaultValueForOperator(operator, type),
    };
    onChange([...filters, newPredicate]);
    setPickerOpen(false);
    setPickerQuery("");
    dismissedAutoEditIds.current.delete(newPredicate.id);
    setEditing(newPredicate.id);
  };

  const handleUpdate = (id: string, patch: Partial<FilterPredicate>) => {
    onChange(filters.map((f) => (f.id === id ? { ...f, ...patch } : f)));
  };

  const handleRemove = (id: string) => {
    onChange(filters.filter((f) => f.id !== id));
    dismissedAutoEditIds.current.delete(id);
    if (editing === id) setEditing(null);
  };

  const handleClearAll = () => {
    onChange([]);
    setEditing(null);
  };

  const pickerOptions = useMemo(() => {
    const q = pickerQuery.trim().toLowerCase();
    const base = filterable.filter((c) => !filters.some((f) => f.field === c.id));
    if (!q) return base;
    return base.filter(
      (c) => c.label.toLowerCase().includes(q) || c.id.toLowerCase().includes(q),
    );
  }, [filterable, filters, pickerQuery]);

  return (
    <div className={cn("flex flex-wrap items-center gap-1.5", className)}>
      {filters.map((predicate) => {
        const column = columns.find((c) => c.id === predicate.field);
        if (!column) return null;
        return (
          <FilterChip
            key={predicate.id}
            column={column}
            rows={rows}
            predicate={predicate}
            isEditing={editing === predicate.id}
            onToggleEdit={() => {
              if (editing === predicate.id) {
                dismissedAutoEditIds.current.add(predicate.id);
                setEditing(null);
                return;
              }
              dismissedAutoEditIds.current.delete(predicate.id);
              setEditing(predicate.id);
            }}
            onUpdate={(patch) => handleUpdate(predicate.id, patch)}
            onRemove={() => handleRemove(predicate.id)}
            onClose={() => {
              dismissedAutoEditIds.current.add(predicate.id);
              setEditing(null);
            }}
            translations={resolvedTranslations}
          />
        );
      })}
      <div ref={pickerRef} className="relative">
        <Button
          type="button"
          variant="outline"
          size="sm"
          aria-expanded={pickerOpen}
          aria-haspopup="menu"
          onClick={() => setPickerOpen((v) => !v)}
        >
          <Plus className="size-3.5" />
          <span>{addFilter}</span>
        </Button>
        {pickerOpen ? (
          <FloatingLayer>
            <div
              ref={pickerMenuRef}
              role="menu"
              data-table-filter-picker
              className="fixed z-[110] flex w-64 max-w-[calc(100vw-1rem)] flex-col rounded-lg border border-border bg-popover text-popover-foreground shadow-xl"
              style={fixedDropdownStyle(pickerPosition)}
            >
              <div className="flex items-center gap-1.5 border-b border-border p-2">
                <Search className="size-3.5 shrink-0 text-muted-foreground" />
                <Input
                  value={pickerQuery}
                  onChange={(e) => setPickerQuery(e.target.value)}
                  placeholder={resolvedTranslations.searchPlaceholder}
                  className="h-9 border-0 px-0 text-base shadow-none focus-visible:ring-0 lg:text-xs pointer-coarse:h-10 pointer-coarse:text-base lg:pointer-fine:h-6"
                />
              </div>
              <div className="max-h-64 overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] p-1">
                {pickerOptions.length === 0 ? (
                  <div className="px-3 py-4 text-center text-xs text-muted-foreground">
                    {resolvedTranslations.noFields}
                  </div>
                ) : (
                  pickerOptions.map((col) => {
                    const groupLabel = filterColumnGroupLabel(col.group, groupLabels);
                    return (
                      <button
                        key={col.id}
                        type="button"
                        role="menuitem"
                        onClick={() => handleAdd(col)}
                        className="flex min-h-9 w-full items-center gap-2 rounded px-2 py-1.5 text-left text-xs hover:bg-muted pointer-coarse:min-h-11 lg:pointer-fine:min-h-0"
                      >
                        <span className="truncate">{col.label}</span>
                        {groupLabel ? (
                          <span className="ml-auto text-[10px] text-muted-foreground">{groupLabel}</span>
                        ) : null}
                      </button>
                    );
                  })
                )}
              </div>
            </div>
          </FloatingLayer>
        ) : null}
      </div>
      {filters.length > 0 ? (
        <Button
          type="button"
          variant="ghost"
          size="xs"
          className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0"
          onClick={handleClearAll}
        >
          {clearAll}
        </Button>
      ) : null}
    </div>
  );
}

type ChipProps<T> = {
  column: ColumnDef<T>;
  rows: readonly T[];
  predicate: FilterPredicate;
  isEditing: boolean;
  onToggleEdit: () => void;
  onUpdate: (patch: Partial<FilterPredicate>) => void;
  onRemove: () => void;
  onClose: () => void;
  translations?: FilterBuilderTranslations;
};

function FilterChip<T>({
  column,
  rows,
  predicate,
  isEditing,
  onToggleEdit,
  onUpdate,
  onRemove,
  onClose,
  translations,
}: ChipProps<T>) {
  const { labelForFieldOperator } = useFilterOperatorLabels();
  const { valueSummary } = useLanguageHelpers();
  const chipRef = useRef<HTMLDivElement | null>(null);
  const editorRef = useRef<HTMLDivElement | null>(null);
  const editorPosition = useFixedDropdownPosition(chipRef, editorRef, isEditing);
  useOutsideClose(chipRef, onClose, { enabled: isEditing, panelRef: editorRef });

  const options = resolveOptions(column, rows);
  const operators = OPERATORS_BY_FIELD_TYPE[column.filterType ?? "text"];
  const opLabel = labelForFieldOperator(predicate.operator, column.filterType, translations?.operatorLabels);
  const valSummary = valueSummary(predicate, options, translations, column.filterType);

  const changeOperator = (next: FilterOperator) => {
    onUpdate({
      operator: next,
      value: valueForOperatorChange(next, predicate.value, column.filterType ?? "text"),
    });
  };

  const changeValue = (value: FilterValue) => {
    onUpdate({ value });
  };

  return (
    <div
      ref={chipRef}
      data-filter-field={predicate.field}
      className={cn("relative", isEditing && "z-[120]")}
    >
      <div
        className={cn(
          "inline-flex items-center overflow-hidden rounded-md border border-border bg-muted text-xs",
          isEditing && "ring-2 ring-ring/40",
        )}
      >
        <button
          type="button"
          onClick={onToggleEdit}
          className="flex min-h-9 items-center gap-1 px-2 py-1 hover:bg-muted-foreground/10 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0"
          aria-expanded={isEditing}
        >
          <span className="font-medium">{column.label}</span>
          <span className="text-muted-foreground">{opLabel}</span>
          {valSummary ? <span className="font-medium">{valSummary}</span> : null}
          <ChevronDown className="size-3 text-muted-foreground" />
        </button>
        <button
          type="button"
          onClick={onRemove}
          aria-label={translations?.remove}
          title={translations?.remove}
          className="flex min-h-9 min-w-9 items-center justify-center border-l border-border px-1.5 text-muted-foreground hover:bg-muted-foreground/10 hover:text-foreground pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:min-h-0 lg:pointer-fine:min-w-7"
        >
          <X className="size-3.5 lg:pointer-fine:size-3" />
        </button>
      </div>
      {isEditing ? (
        <FloatingLayer>
          <div
            ref={editorRef}
            data-table-filter-editor
            className="fixed z-[120] flex max-w-[calc(100vw-1rem)] flex-wrap items-center gap-1.5 rounded-lg border border-border bg-popover p-1.5 text-popover-foreground shadow-xl"
            style={fixedDropdownStyle(editorPosition)}
          >
            <NativeComboboxSelect
              value={predicate.operator}
              onChange={(e) => changeOperator(e.target.value as FilterOperator)}
              className="h-9 min-h-9 max-w-full rounded-md border border-input bg-field px-2 text-sm outline-none focus:border-ring focus:ring-2 focus:ring-ring/30 pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0 lg:pointer-fine:text-xs"
            >
              {operators.map((op) => (
                <option key={op} value={op}>
                  {labelForFieldOperator(op, column.filterType, translations?.operatorLabels)}
                </option>
              ))}
            </NativeComboboxSelect>
            <FilterValueInput
              column={column}
              rows={rows}
              operator={predicate.operator}
              value={predicate.value}
              onChange={changeValue}
              translations={{
                clear: translations?.clearAll,
                noMatch: translations?.noFields,
                searchPlaceholder: translations?.searchPlaceholder,
                valuePlaceholder: translations?.valuePlaceholder,
                yes: translations?.yes,
                no: translations?.no,
              }}
            />
          </div>
        </FloatingLayer>
      ) : null}
    </div>
  );
}

/**
 * The helpers of this file that read the UI language themselves; its
 * components take them from `useLanguageHelpers()` (bound to the current language).
 */
const LANGUAGE_HELPERS = {
  valueSummary,
};

function useLanguageHelpers() {
  return useLanguageBound(LANGUAGE_HELPERS);
}
