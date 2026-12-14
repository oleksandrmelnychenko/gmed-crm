import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { ChevronDown, Plus, Search, X } from "lucide-react";
import {
  memo,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type RefObject,
} from "react";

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

const EMPTY_OPTIONS: readonly FilterOption[] = [];
const EMPTY_STRING_ARRAY: readonly string[] = [];

function generatePredicateId(): string {
  return `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`;
}

function resolveOptions<T>(
  column: ColumnDef<T>,
  rows: readonly T[],
): readonly FilterOption[] {
  if (!column.filterOptions) return EMPTY_OPTIONS;
  if (typeof column.filterOptions === "function") return column.filterOptions(rows);
  return column.filterOptions;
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
    const days =
      typeof value === "object" && value && "days" in value
        ? (value as { days: number }).days
        : 0;
    return `${days}${translations?.daysSuffix ?? ""}`;
  }
  if (Array.isArray(value)) {
    if (value.length === 0) return translations?.notSet ?? "";
    const labelByValue = new Map<string, string>();
    for (let i = 0; i < options.length; i += 1) {
      labelByValue.set(options[i].value, options[i].label);
    }
    const labels = value.map(
      (v) => labelByValue.get(v) ?? translations?.unknownValue ?? "",
    );
    if (labels.length <= 2) return labels.join(", ");
    return `${labels.slice(0, 2).join(", ")} +${labels.length - 2}`;
  }
  if (typeof value === "boolean") {
    return value ? (translations?.yes ?? "") : (translations?.no ?? "");
  }
  if (value == null || value === "") return translations?.notSet ?? "";
  if (typeof value === "string" && fieldType === "date") return shownDate(value);
  const key = String(value);
  for (let i = 0; i < options.length; i += 1) {
    if (options[i].value === key) return options[i].label;
  }
  return options.length > 0 ? (translations?.unknownValue ?? "") : key;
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
  groupLabels?: Readonly<Record<string, string>>;
  className?: string;
};

type FilterFieldPickerPanelProps<T> = {
  anchorRef: RefObject<HTMLDivElement | null>;
  columns: readonly ColumnDef<T>[];
  filters: readonly FilterPredicate[];
  groupLabels?: Readonly<Record<string, string>>;
  searchPlaceholder?: string;
  noFieldsLabel?: string;
  onAdd: (column: ColumnDef<T>) => void;
  onClose: () => void;
};

function FilterFieldPickerPanel<T>({
  anchorRef,
  columns,
  filters,
  groupLabels,
  searchPlaceholder,
  noFieldsLabel,
  onAdd,
  onClose,
}: FilterFieldPickerPanelProps<T>) {
  const [pickerQuery, setPickerQuery] = useState("");
  const pickerMenuRef = useRef<HTMLDivElement | null>(null);
  const pickerPosition = useFixedDropdownPosition(anchorRef, pickerMenuRef, true);
  useOutsideClose(anchorRef, onClose, { enabled: true, panelRef: pickerMenuRef });

  const pickerOptions = useMemo(() => {
    const activeFields = new Set(filters.map((filter) => filter.field));
    const q = pickerQuery.trim().toLowerCase();
    const out: ColumnDef<T>[] = [];
    for (const column of columns) {
      if (!column.filterType || activeFields.has(column.id)) continue;
      if (
        q &&
        !column.label.toLowerCase().includes(q) &&
        !column.id.toLowerCase().includes(q)
      ) {
        continue;
      }
      out.push(column);
    }
    return out;
  }, [columns, filters, pickerQuery]);

  return (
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
            placeholder={searchPlaceholder}
            className="h-9 border-0 px-0 text-base shadow-none focus-visible:ring-0 lg:text-xs pointer-coarse:h-10 pointer-coarse:text-base lg:pointer-fine:h-6"
          />
        </div>
        <div className="max-h-64 overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] p-1">
          {pickerOptions.length === 0 ? (
            <div className="px-3 py-4 text-center text-xs text-muted-foreground">
              {noFieldsLabel}
            </div>
          ) : (
            pickerOptions.map((col) => {
              const groupLabel = filterColumnGroupLabel(col.group, groupLabels);
              return (
                <button
                  key={col.id}
                  type="button"
                  role="menuitem"
                  onClick={() => onAdd(col)}
                  className="flex min-h-9 w-full items-center gap-2 rounded px-2 py-1.5 text-left text-xs hover:bg-muted pointer-coarse:min-h-11 lg:pointer-fine:min-h-0"
                >
                  <span className="truncate">{col.label}</span>
                  {groupLabel ? (
                    <span className="ml-auto text-[10px] text-muted-foreground">
                      {groupLabel}
                    </span>
                  ) : null}
                </button>
              );
            })
          )}
        </div>
      </div>
    </FloatingLayer>
  );
}

function FilterBuilderInner<T>({
  columns,
  rows,
  filters,
  onChange,
  translations,
  groupLabels,
  className,
}: FilterBuilderProps<T>) {
  const { t } = useLang();
  const resolvedTranslations = useMemo<FilterBuilderTranslations>(
    () => ({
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
    }),
    [t, translations],
  );
  const addFilter = resolvedTranslations.addFilter ?? t.table_filter;
  const clearAll = resolvedTranslations.clearAll ?? t.common_clear;

  const columnById = useMemo(() => {
    const map = new Map<string, ColumnDef<T>>();
    for (const column of columns) {
      map.set(column.id, column);
    }
    return map;
  }, [columns]);

  const [pickerOpen, setPickerOpen] = useState(false);
  const pickerRef = useRef<HTMLDivElement | null>(null);
  const closePicker = useCallback(() => setPickerOpen(false), []);

  const [editing, setEditing] = useState<string | null>(null);
  const [dismissedAutoEditIds, setDismissedAutoEditIds] = useState<readonly string[]>(
    EMPTY_STRING_ARRAY,
  );

  const dismissedSet = useMemo(() => new Set(dismissedAutoEditIds), [dismissedAutoEditIds]);
  const activeEditingId = useMemo(() => {
    if (editing && filters.some((filter) => filter.id === editing)) {
      return editing;
    }
    const emptyFilter = filters.find(
      (filter) => hasEmptyEditableValue(filter) && !dismissedSet.has(filter.id),
    );
    return emptyFilter?.id ?? null;
  }, [dismissedSet, editing, filters]);

  const latestRef = useRef({ filters, onChange, activeEditingId });
  useEffect(() => {
    latestRef.current = { filters, onChange, activeEditingId };
  }, [activeEditingId, filters, onChange]);

  const handleAdd = useCallback((column: ColumnDef<T>) => {
    const type: FilterFieldType = column.filterType ?? "text";
    const operator = defaultOperatorForFieldType(type);
    const newPredicate: FilterPredicate = {
      id: generatePredicateId(),
      field: column.id,
      operator,
      value: defaultValueForOperator(operator, type),
    };
    latestRef.current.onChange([...latestRef.current.filters, newPredicate]);
    setPickerOpen(false);
    setDismissedAutoEditIds((current) =>
      current.includes(newPredicate.id)
        ? current.filter((item) => item !== newPredicate.id)
        : current,
    );
    setEditing(newPredicate.id);
  }, []);

  const handleToggleEdit = useCallback((id: string) => {
    const activeIds = new Set(latestRef.current.filters.map((filter) => filter.id));
    if (latestRef.current.activeEditingId === id) {
      setDismissedAutoEditIds((current) => {
        const pruned = current.filter((item) => activeIds.has(item));
        return pruned.includes(id) ? pruned : [...pruned, id];
      });
      setEditing(null);
      return;
    }
    setDismissedAutoEditIds((current) =>
      current.filter((item) => item !== id && activeIds.has(item)),
    );
    setEditing(id);
  }, []);

  const handleUpdate = useCallback((id: string, patch: Partial<FilterPredicate>) => {
    const { filters: currentFilters, onChange: commit } = latestRef.current;
    commit(currentFilters.map((f) => (f.id === id ? { ...f, ...patch } : f)));
  }, []);

  const handleRemove = useCallback((id: string) => {
    const { filters: currentFilters, onChange: commit } = latestRef.current;
    commit(currentFilters.filter((f) => f.id !== id));
    setDismissedAutoEditIds((current) =>
      current.includes(id) ? current.filter((item) => item !== id) : current,
    );
    setEditing((current) => (current === id ? null : current));
  }, []);

  const handleCloseChip = useCallback((id: string) => {
    setDismissedAutoEditIds((current) => (current.includes(id) ? current : [...current, id]));
    setEditing((current) => (current === id ? null : current));
  }, []);

  const handleClearAll = useCallback(() => {
    latestRef.current.onChange([]);
    setDismissedAutoEditIds(EMPTY_STRING_ARRAY);
    setEditing(null);
  }, []);

  return (
    <div className={cn("flex flex-wrap items-center gap-1.5", className)}>
      {filters.map((predicate) => {
        const column = columnById.get(predicate.field);
        if (!column) return null;
        return (
          <FilterChip
            key={predicate.id}
            column={column}
            rows={rows}
            predicate={predicate}
            isEditing={activeEditingId === predicate.id}
            onToggleEdit={handleToggleEdit}
            onUpdate={handleUpdate}
            onRemove={handleRemove}
            onClose={handleCloseChip}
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
          <FilterFieldPickerPanel
            anchorRef={pickerRef}
            columns={columns}
            filters={filters}
            groupLabels={groupLabels}
            searchPlaceholder={resolvedTranslations.searchPlaceholder}
            noFieldsLabel={resolvedTranslations.noFields}
            onAdd={handleAdd}
            onClose={closePicker}
          />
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

export const FilterBuilder = memo(FilterBuilderInner) as typeof FilterBuilderInner;

type FilterChipEditorPopoverProps<T> = {
  anchorRef: RefObject<HTMLDivElement | null>;
  column: ColumnDef<T>;
  rows: readonly T[];
  options: readonly FilterOption[];
  predicate: FilterPredicate;
  onChangeOperator: (next: FilterOperator) => void;
  onChangeValue: (value: FilterValue) => void;
  onClose: () => void;
  translations?: FilterBuilderTranslations;
};

function FilterChipEditorPopover<T>({
  anchorRef,
  column,
  rows,
  options,
  predicate,
  onChangeOperator,
  onChangeValue,
  onClose,
  translations,
}: FilterChipEditorPopoverProps<T>) {
  const { labelForFieldOperator: boundLabelForFieldOperator } = useFilterOperatorLabels();
  const editorRef = useRef<HTMLDivElement | null>(null);
  const editorPosition = useFixedDropdownPosition(anchorRef, editorRef, true);
  useOutsideClose(anchorRef, onClose, { enabled: true, panelRef: editorRef });

  const operators = OPERATORS_BY_FIELD_TYPE[column.filterType ?? "text"];
  const valueInputTranslations = useMemo(
    () => ({
      clear: translations?.clearAll,
      noMatch: translations?.noFields,
      searchPlaceholder: translations?.searchPlaceholder,
      valuePlaceholder: translations?.valuePlaceholder,
      yes: translations?.yes,
      no: translations?.no,
    }),
    [
      translations?.clearAll,
      translations?.no,
      translations?.noFields,
      translations?.searchPlaceholder,
      translations?.valuePlaceholder,
      translations?.yes,
    ],
  );

  return (
    <FloatingLayer>
      <div
        ref={editorRef}
        data-table-filter-editor
        className="fixed z-[120] flex max-w-[calc(100vw-1rem)] flex-wrap items-center gap-1.5 rounded-lg border border-border bg-popover p-1.5 text-popover-foreground shadow-xl"
        style={fixedDropdownStyle(editorPosition)}
      >
        <NativeComboboxSelect
          value={predicate.operator}
          onChange={(e) => onChangeOperator(e.target.value as FilterOperator)}
          className="h-9 min-h-9 max-w-full rounded-md border border-input bg-field px-2 text-sm outline-none focus:border-ring focus:ring-2 focus:ring-ring/30 pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0 lg:pointer-fine:text-xs"
        >
          {operators.map((op) => (
            <option key={op} value={op}>
              {boundLabelForFieldOperator(op, column.filterType, translations?.operatorLabels)}
            </option>
          ))}
        </NativeComboboxSelect>
        <FilterValueInput
          column={column}
          rows={rows}
          resolvedOptions={options}
          operator={predicate.operator}
          value={predicate.value}
          onChange={onChangeValue}
          translations={valueInputTranslations}
        />
      </div>
    </FloatingLayer>
  );
}

type ChipProps<T> = {
  column: ColumnDef<T>;
  rows: readonly T[];
  predicate: FilterPredicate;
  isEditing: boolean;
  onToggleEdit: (id: string) => void;
  onUpdate: (id: string, patch: Partial<FilterPredicate>) => void;
  onRemove: (id: string) => void;
  onClose: (id: string) => void;
  translations?: FilterBuilderTranslations;
};

function FilterChipInner<T>({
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
  const { labelForFieldOperator: boundLabelForFieldOperator } = useFilterOperatorLabels();
  const { valueSummary: boundValueSummary } = useLanguageHelpers();
  const chipRef = useRef<HTMLDivElement | null>(null);

  const options = useMemo(() => resolveOptions(column, rows), [column, rows]);
  const opLabel = boundLabelForFieldOperator(
    predicate.operator,
    column.filterType,
    translations?.operatorLabels,
  );
  const valSummary = boundValueSummary(predicate, options, translations, column.filterType);

  const changeOperator = useCallback(
    (next: FilterOperator) => {
      onUpdate(predicate.id, {
        operator: next,
        value: valueForOperatorChange(next, predicate.value, column.filterType ?? "text"),
      });
    },
    [column.filterType, onUpdate, predicate.id, predicate.value],
  );

  const changeValue = useCallback(
    (value: FilterValue) => {
      onUpdate(predicate.id, { value });
    },
    [onUpdate, predicate.id],
  );

  const closeThisChip = useCallback(() => {
    onClose(predicate.id);
  }, [onClose, predicate.id]);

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
          onClick={() => onToggleEdit(predicate.id)}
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
          onClick={() => onRemove(predicate.id)}
          aria-label={translations?.remove}
          title={translations?.remove}
          className="flex min-h-9 min-w-9 items-center justify-center border-l border-border px-1.5 text-muted-foreground hover:bg-muted-foreground/10 hover:text-foreground pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:min-h-0 lg:pointer-fine:min-w-7"
        >
          <X className="size-3.5 lg:pointer-fine:size-3" />
        </button>
      </div>
      {isEditing ? (
        <FilterChipEditorPopover
          anchorRef={chipRef}
          column={column}
          rows={rows}
          options={options}
          predicate={predicate}
          onChangeOperator={changeOperator}
          onChangeValue={changeValue}
          onClose={closeThisChip}
          translations={translations}
        />
      ) : null}
    </div>
  );
}

const FilterChip = memo(FilterChipInner) as typeof FilterChipInner;

const LANGUAGE_HELPERS = {
  valueSummary,
};

function useLanguageHelpers() {
  return useLanguageBound(LANGUAGE_HELPERS);
}
