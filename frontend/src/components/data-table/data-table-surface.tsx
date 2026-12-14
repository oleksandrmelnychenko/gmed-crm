import {
  memo,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
  type ReactNode,
  type SetStateAction,
} from "react";

import { WritableScope } from "@/components/read-only-scope";
import { useLang, type Translations } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import { ColumnVisibilityMenu } from "./column-visibility-menu";
import { DataTable, type DataTableProps } from "./data-table";
import { DataTablePager, useDataTablePagination } from "./data-table-pager";
import { FilterBuilder, type FilterBuilderTranslations } from "./filter-builder";
import { applyFilters } from "./filter-logic";
import { SortBuilder, type SortBuilderTranslations } from "./sort-builder";
import { applySort } from "./sort-logic";
import {
  isPersistableFilter,
  readTablePreferences,
  sameSortStack,
  sameStringList,
  tablePreferenceScope,
  writeTablePreferences,
} from "./table-preferences";
import type {
  ColumnDef,
  DensityLevel,
  FilterPredicate,
  SortStack,
} from "./types";

type DataTableSurfaceFooterContext<T> = {
  rows: readonly T[];
  visibleRows: readonly T[];
  filteredCount: number;
  totalCount: number;
};

export type DataTableSurfaceProps<T> = Omit<
  DataTableProps<T>,
  | "columns"
  | "density"
  | "footer"
  | "hiddenColumns"
  | "isColumnFreezeDisabled"
  | "onColumnFreezeChange"
  | "onSortChange"
  | "rows"
  | "sort"
> & {
  columns: readonly ColumnDef<T>[];
  defaultDensity?: DensityLevel;
  defaultFrozenColumns?: readonly string[];
  defaultHiddenColumns?: readonly string[];
  defaultSort?: SortStack;
  dictionary?: Record<string, string>;
  /**
   * Injects synthetic child rows directly under a parent row, after
   * filtering and sorting (children are exempt from both).
   */
  expandRow?: (row: T) => readonly T[] | null;
  /** Custom controls rendered at the start of the toolbar row (before filter/sort). */
  toolbarStart?: ReactNode;
  /** Optional content rendered directly below the toolbar and above the table. */
  toolbarAfter?: ReactNode;
  footer?: ReactNode | ((context: DataTableSurfaceFooterContext<T>) => ReactNode);
  groupLabels?: Record<string, string>;
  maxFrozenColumns?: number;
  /** Told how many rows the table's own filters leave (for a count shown outside the table). */
  onFilteredCountChange?: (count: number) => void;
  /** Told whether the table's own sorting or filters change the given row order. */
  onViewStateChange?: (state: { sorted: boolean; filtered: boolean }) => void;
  pagination?: {
    className?: string;
    pageSize?: number;
    resetKey?: string;
  };
  rows: readonly T[];
  surfaceClassName?: string;
  tableClassName?: string;
  toolbarClassName?: string;
};

const DEFAULT_MAX_FROZEN_COLUMNS = 3;
const EMPTY_STRING_ARRAY: readonly string[] = [];
const EMPTY_SORT_STACK: SortStack = [];

type DataTableSurfaceState = {
  density: DensityLevel;
  filters: FilterPredicate[];
  frozenColumns: string[];
  hiddenColumns: string[];
  sortStack: SortStack;
};

type DataTableSurfacePatch =
  | Partial<DataTableSurfaceState>
  | ((current: DataTableSurfaceState) => Partial<DataTableSurfaceState>);

function dataTableSurfaceReducer(
  state: DataTableSurfaceState,
  patch: DataTableSurfacePatch,
): DataTableSurfaceState {
  return {
    ...state,
    ...(typeof patch === "function" ? patch(state) : patch),
  };
}

function createDataTableSurfaceFieldPatch<K extends keyof DataTableSurfaceState>(
  field: K,
  value: SetStateAction<DataTableSurfaceState[K]>,
): DataTableSurfacePatch {
  return (current) => {
    const nextValue =
      typeof value === "function"
        ? (value as (previous: DataTableSurfaceState[K]) => DataTableSurfaceState[K])(
            current[field],
          )
        : value;
    return { [field]: nextValue } as Partial<DataTableSurfaceState>;
  };
}

function buildInitialSurfaceState(params: {
  preferenceScope: string;
  defaultHiddenColumns: readonly string[];
  defaultDensity: DensityLevel;
  initialFrozenColumns: readonly string[];
  defaultSort: SortStack;
  lang: string;
}): DataTableSurfaceState {
  const stored = readTablePreferences(params.preferenceScope);
  const shown = new Set(stored?.shown ?? []);
  const hidden = params.defaultHiddenColumns.filter((id) => !shown.has(id));
  const hiddenSet = new Set(hidden);
  for (const id of stored?.hidden ?? []) {
    if (!hiddenSet.has(id)) {
      hiddenSet.add(id);
      hidden.push(id);
    }
  }
  return {
    density: stored?.density ?? params.defaultDensity,
    // Enum filters hold shown labels: set in another language they match nothing.
    filters: stored?.filters && stored.lang === params.lang ? stored.filters : [],
    frozenColumns: (stored?.frozen ?? params.initialFrozenColumns).slice(),
    hiddenColumns: hidden,
    sortStack: (stored?.sort ?? params.defaultSort).slice(),
  };
}

type SurfaceCallbacks = {
  onFilteredCountChange?: (count: number) => void;
  onViewStateChange?: (state: { sorted: boolean; filtered: boolean }) => void;
};

function notifyFilteredCount(
  callbacksRef: { current: SurfaceCallbacks },
  lastCountRef: { current: number | null },
  filteredCount: number,
): void {
  const cb = callbacksRef.current.onFilteredCountChange;
  if (!cb || lastCountRef.current === filteredCount) return;
  lastCountRef.current = filteredCount;
  cb(filteredCount);
}

function notifyViewState(
  callbacksRef: { current: SurfaceCallbacks },
  lastViewRef: { current: { sorted: boolean; filtered: boolean } | null },
  sorted: boolean,
  filtered: boolean,
): void {
  const cb = callbacksRef.current.onViewStateChange;
  const prev = lastViewRef.current;
  if (!cb || (prev && prev.sorted === sorted && prev.filtered === filtered)) return;
  lastViewRef.current = { sorted, filtered };
  cb({ sorted, filtered });
}

type SurfaceLabels = Translations;

type DataTableSurfaceToolbarProps<T> = {
  toolbarClassName?: string;
  toolbarStart?: ReactNode;
  enhancedColumns: readonly ColumnDef<T>[];
  rows: readonly T[];
  effectiveFilters: readonly FilterPredicate[];
  onFiltersChange: (value: SetStateAction<FilterPredicate[]>) => void;
  sortStack: SortStack;
  onSortChange: (value: SetStateAction<SortStack>) => void;
  effectiveHiddenColumns: readonly string[];
  onHiddenColumnsChange: (value: SetStateAction<string[]>) => void;
  defaultHiddenColumns: readonly string[];
  effectiveFrozenColumns: readonly string[];
  onFrozenColumnsChange: (value: SetStateAction<string[]>) => void;
  initialFrozenColumns: readonly string[];
  maxFrozenColumns: number;
  groupLabels?: Record<string, string>;
  labels: SurfaceLabels;
};

function DataTableSurfaceToolbarInner<T>({
  toolbarClassName,
  toolbarStart,
  enhancedColumns,
  rows,
  effectiveFilters,
  onFiltersChange,
  sortStack,
  onSortChange,
  effectiveHiddenColumns,
  onHiddenColumnsChange,
  defaultHiddenColumns,
  effectiveFrozenColumns,
  onFrozenColumnsChange,
  initialFrozenColumns,
  maxFrozenColumns,
  groupLabels,
  labels,
}: DataTableSurfaceToolbarProps<T>) {
  const filterTranslations = useMemo<FilterBuilderTranslations>(
    () => ({
      addFilter: labels.table_filter,
      clearAll: labels.table_sort_clear,
      searchPlaceholder: labels.table_filter_search_fields,
      noFields: labels.table_filter_no_fields,
      remove: labels.table_filter_remove,
      valuePlaceholder: labels.table_filter_value,
      daysSuffix: labels.table_filter_days_suffix,
      yes: labels.common_yes,
      no: labels.common_no,
      operatorLabels: {
        contains: labels.filter_op_contains,
        does_not_contain: labels.filter_op_does_not_contain,
        is_empty: labels.filter_op_is_empty,
        is_not_empty: labels.filter_op_is_not_empty,
        is: labels.filter_op_is,
        is_not: labels.filter_op_is_not,
        is_any_of: labels.filter_op_is_any_of,
        is_none_of: labels.filter_op_is_none_of,
        has_any: labels.filter_op_has_any,
        has_all: labels.filter_op_has_all,
        has_none: labels.filter_op_has_none,
        before: labels.filter_op_before,
        after: labels.filter_op_after,
        between: labels.filter_op_between,
        last_n_days: labels.filter_op_last_n_days,
        equals: labels.filter_op_equals,
      },
    }),
    [labels],
  );

  const sortTranslations = useMemo<SortBuilderTranslations>(
    () => ({
      addSort: labels.table_sort_add,
      clearAll: labels.table_sort_clear,
      ascending: labels.table_sort_ascending,
      descending: labels.table_sort_descending,
      emptyHint: labels.common_sort,
      moveUp: labels.table_sort_move_up,
      moveDown: labels.table_sort_move_down,
      remove: labels.table_sort_remove,
    }),
    [labels],
  );

  return (
    <div
      className={cn(
        "relative z-30 flex flex-wrap items-end gap-2 border-b border-border/70 bg-card p-2.5 sm:gap-1.5 sm:px-3 sm:py-2 [&>button]:shrink-0",
        toolbarClassName,
      )}
    >
      {/* Filters, search, sorting and columns are reading: they stay usable on a
          read-only page (CEO assistant: the status/type filters of the patient
          documents were disabled). Pages show write buttons here by capability. */}
      <WritableScope>
        {toolbarStart}
        <FilterBuilder
          columns={enhancedColumns}
          rows={rows}
          filters={effectiveFilters}
          onChange={onFiltersChange}
          groupLabels={groupLabels}
          translations={filterTranslations}
        />
        <SortBuilder
          columns={enhancedColumns}
          value={sortStack}
          onChange={onSortChange}
          translations={sortTranslations}
        />
        <div className="flex items-center gap-1">
          <ColumnVisibilityMenu
            columns={enhancedColumns}
            hiddenColumns={effectiveHiddenColumns}
            onChange={onHiddenColumnsChange}
            defaultHidden={defaultHiddenColumns}
            frozenColumns={effectiveFrozenColumns}
            onFrozenColumnsChange={onFrozenColumnsChange}
            defaultFrozen={initialFrozenColumns}
            maxFrozenColumns={maxFrozenColumns}
            groupLabels={groupLabels}
            buttonLabel={labels.table_columns}
            searchPlaceholder={labels.table_columns_search}
            resetLabel={labels.common_reset}
            showAllLabel={labels.table_columns_show_all}
            hideAllLabel={labels.table_columns_hide_all}
            noMatchLabel={labels.common_no_results}
            requiredNoteLabel={labels.table_columns_required}
            freezeLabel={labels.table_columns_freeze}
            unfreezeLabel={labels.table_columns_unfreeze}
            frozenNoteLabel={labels.table_columns_frozen}
          />
        </div>
      </WritableScope>
    </div>
  );
}

const DataTableSurfaceToolbar = memo(
  DataTableSurfaceToolbarInner,
) as typeof DataTableSurfaceToolbarInner;

export function DataTableSurface<T>({
  columns,
  defaultDensity,
  defaultFrozenColumns,
  defaultHiddenColumns,
  defaultSort,
  dictionary,
  expandRow,
  footer,
  groupLabels,
  maxFrozenColumns,
  onFilteredCountChange,
  onViewStateChange,
  pagination,
  rowActionsLabel,
  rowActionsWidth,
  rows,
  surfaceClassName,
  tableClassName,
  toolbarClassName,
  toolbarAfter,
  toolbarStart,
  ...tableProps
}: DataTableSurfaceProps<T>) {
  const { lang, t } = useLang();
  const resolvedDefaultDensity = defaultDensity ?? "comfortable";
  const resolvedDefaultHiddenColumns = defaultHiddenColumns ?? EMPTY_STRING_ARRAY;
  const resolvedDefaultSort = defaultSort ?? EMPTY_SORT_STACK;
  const resolvedMaxFrozenColumns = maxFrozenColumns ?? DEFAULT_MAX_FROZEN_COLUMNS;

  const initialFrozenColumns = useMemo(() => {
    if (defaultFrozenColumns) return defaultFrozenColumns;
    const pinnedColumnIds: string[] = [];
    for (const column of columns) {
      if (column.pinned === "left") {
        pinnedColumnIds.push(column.id);
      }
    }
    return pinnedColumnIds;
  }, [columns, defaultFrozenColumns]);

  // The view comes back as the user left it, per user and table (owner
  // 2026-12-13): columns, frozen columns, density, sort and filters.
  const [preferenceScope] = useState(() =>
    tablePreferenceScope(
      tableProps.storageKey,
      columns.map((column) => column.id),
      typeof window === "undefined" ? "" : window.location.pathname,
    ),
  );
  const [surfaceState, dispatchSurfaceState] = useReducer(
    dataTableSurfaceReducer,
    undefined,
    () =>
      buildInitialSurfaceState({
        preferenceScope,
        defaultHiddenColumns: resolvedDefaultHiddenColumns,
        defaultDensity: resolvedDefaultDensity,
        initialFrozenColumns,
        defaultSort: resolvedDefaultSort,
        lang,
      }),
  );
  const { density, filters, frozenColumns, hiddenColumns, sortStack } = surfaceState;

  const setFilters = useCallback(
    (value: SetStateAction<FilterPredicate[]>) =>
      dispatchSurfaceState(createDataTableSurfaceFieldPatch("filters", value)),
    [],
  );
  const setFrozenColumns = useCallback(
    (value: SetStateAction<string[]>) =>
      dispatchSurfaceState(createDataTableSurfaceFieldPatch("frozenColumns", value)),
    [],
  );
  const setHiddenColumns = useCallback(
    (value: SetStateAction<string[]>) =>
      dispatchSurfaceState(createDataTableSurfaceFieldPatch("hiddenColumns", value)),
    [],
  );
  const setSortStack = useCallback(
    (value: SetStateAction<SortStack>) =>
      dispatchSurfaceState(createDataTableSurfaceFieldPatch("sortStack", value)),
    [],
  );

  const { visibleColumnIds, requiredColumnIds } = useMemo(() => {
    const visible = new Set<string>();
    const required = new Set<string>();
    for (const column of columns) {
      visible.add(column.id);
      if (column.required) required.add(column.id);
    }
    return { visibleColumnIds: visible, requiredColumnIds: required };
  }, [columns]);

  const effectiveFrozenColumns = useMemo(
    () => frozenColumns.filter((id) => visibleColumnIds.has(id)),
    [frozenColumns, visibleColumnIds],
  );
  const frozenSet = useMemo(() => new Set(effectiveFrozenColumns), [effectiveFrozenColumns]);

  const effectiveHiddenColumns = useMemo(
    () =>
      hiddenColumns.filter(
        (id) => visibleColumnIds.has(id) && !requiredColumnIds.has(id),
      ),
    [hiddenColumns, requiredColumnIds, visibleColumnIds],
  );

  // A filter on a column the table does not show (yet) is left aside.
  const effectiveFilters = useMemo(
    () => filters.filter((predicate) => visibleColumnIds.has(predicate.field)),
    [filters, visibleColumnIds],
  );

  const enhancedColumns = useMemo<ColumnDef<T>[]>(() => {
    return columns.map((column) => {
      const isUtilityColumn =
        column.id === "actions" ||
        column.id === "preview" ||
        column.id.endsWith("_actions") ||
        column.id.endsWith(":actions");
      const pinned: ColumnDef<T>["pinned"] = frozenSet.has(column.id)
        ? "left"
        : column.pinned === "right"
          ? "right"
          : undefined;
      return {
        ...column,
        filterType: column.filterType ?? (isUtilityColumn ? undefined : "text"),
        pinned,
        sortable: column.sortable ?? !isUtilityColumn,
      };
    });
  }, [columns, frozenSet]);

  // The language the filters were set in, not the one shown now.
  const filtersLangRef = useRef({ filters, lang });
  const persistConfigRef = useRef({
    enhancedColumns,
    defaultHiddenColumns: resolvedDefaultHiddenColumns,
    defaultDensity: resolvedDefaultDensity,
    initialFrozenColumns,
    defaultSort: resolvedDefaultSort,
    lang,
  });
  useLayoutEffect(() => {
    persistConfigRef.current = {
      enhancedColumns,
      defaultHiddenColumns: resolvedDefaultHiddenColumns,
      defaultDensity: resolvedDefaultDensity,
      initialFrozenColumns,
      defaultSort: resolvedDefaultSort,
      lang,
    };
  });
  const didMountPersistRef = useRef(false);

  useEffect(() => {
    const config = persistConfigRef.current;
    if (filtersLangRef.current.filters !== filters) {
      filtersLangRef.current = { filters, lang: config.lang };
    }
    if (!didMountPersistRef.current) {
      didMountPersistRef.current = true;
      return;
    }
    const columnById = new Map(config.enhancedColumns.map((column) => [column.id, column]));
    const defaultHidden = new Set(config.defaultHiddenColumns);
    const hiddenSet = new Set(hiddenColumns);
    const storedFilters = filters.filter((predicate) =>
      isPersistableFilter(predicate, columnById.get(predicate.field)),
    );
    writeTablePreferences(preferenceScope, {
      lang: filtersLangRef.current.lang,
      density: density === config.defaultDensity ? undefined : density,
      filters: storedFilters.length > 0 ? storedFilters : undefined,
      frozen: sameStringList(frozenColumns, config.initialFrozenColumns)
        ? undefined
        : frozenColumns,
      hidden: hiddenColumns.filter((id) => !defaultHidden.has(id)),
      shown: config.defaultHiddenColumns.filter((id) => !hiddenSet.has(id)),
      sort: sameSortStack(sortStack, config.defaultSort) ? undefined : sortStack,
    });
  }, [density, filters, frozenColumns, hiddenColumns, sortStack, preferenceScope]);

  const accessors = useMemo(() => {
    const map: Record<string, ColumnDef<T>["accessor"]> = {};
    for (const column of enhancedColumns) {
      map[column.id] = column.accessor;
    }
    return map;
  }, [enhancedColumns]);
  const sortAccessors = useMemo(() => {
    const map: Record<string, ColumnDef<T>["accessor"]> = {};
    for (const column of enhancedColumns) {
      map[column.id] = column.sortAccessor ?? column.accessor;
    }
    return map;
  }, [enhancedColumns]);

  const { visibleRows, filteredCount } = useMemo(() => {
    const filtered = applyFilters(rows, effectiveFilters, { accessors });
    const sorted = applySort(filtered, sortStack, { accessors: sortAccessors });
    // Child rows are injected after filtering/sorting so they always stay
    // attached directly under their parent row. The count names the rows
    // themselves, not their opened sub-rows (QA C2-03: "5 / 4").
    return {
      visibleRows: expandRow
        ? sorted.flatMap((row) => {
            const children = expandRow(row);
            return children && children.length > 0 ? [row, ...children] : [row];
          })
        : sorted,
      filteredCount: sorted.length,
    };
  }, [accessors, effectiveFilters, expandRow, rows, sortAccessors, sortStack]);

  const surfaceCallbacksRef = useRef<SurfaceCallbacks>({
    onFilteredCountChange,
    onViewStateChange,
  });
  useLayoutEffect(() => {
    surfaceCallbacksRef.current = { onFilteredCountChange, onViewStateChange };
  });
  const lastFilteredCountRef = useRef<number | null>(null);
  const lastViewStateRef = useRef<{ sorted: boolean; filtered: boolean } | null>(null);

  useEffect(() => {
    notifyFilteredCount(surfaceCallbacksRef, lastFilteredCountRef, filteredCount);
  }, [filteredCount]);

  const viewSorted = sortStack.length > 0;
  const viewFiltered = effectiveFilters.length > 0;
  useEffect(() => {
    notifyViewState(surfaceCallbacksRef, lastViewStateRef, viewSorted, viewFiltered);
  }, [viewFiltered, viewSorted]);

  const paginationResetPrefix = pagination?.resetKey ?? "";
  const paginationEnabled = Boolean(pagination);
  const paginationResetKey = useMemo(() => {
    if (!paginationEnabled) return "";
    if (effectiveFilters.length === 0 && sortStack.length === 0) {
      return `${paginationResetPrefix}:[]:[]`;
    }
    return `${paginationResetPrefix}:${JSON.stringify(effectiveFilters)}:${JSON.stringify(sortStack)}`;
  }, [effectiveFilters, paginationEnabled, paginationResetPrefix, sortStack]);

  const paginationState = useDataTablePagination(
    visibleRows,
    paginationResetKey,
    pagination?.pageSize ?? Math.max(visibleRows.length, 1),
  );
  const renderedRows = pagination ? paginationState.pagedRows : visibleRows;

  const handleColumnFreezeChange = useCallback(
    (columnId: string, frozen: boolean) => {
      setFrozenColumns((current) => {
        const effective = current.filter((id) => visibleColumnIds.has(id));
        if (frozen) {
          if (effective.includes(columnId) || effective.length >= resolvedMaxFrozenColumns) {
            return current;
          }
          return [...effective, columnId];
        }
        return effective.filter((id) => id !== columnId);
      });
    },
    [resolvedMaxFrozenColumns, setFrozenColumns, visibleColumnIds],
  );

  const isColumnFreezeDisabled = useCallback(
    (column: ColumnDef<T>, nextFrozen: boolean) =>
      nextFrozen &&
      !frozenSet.has(column.id) &&
      effectiveFrozenColumns.length >= resolvedMaxFrozenColumns,
    [effectiveFrozenColumns.length, frozenSet, resolvedMaxFrozenColumns],
  );

  const footerNode =
    typeof footer === "function"
      ? footer({
          rows,
          visibleRows,
          filteredCount,
          totalCount: rows.length,
        })
      : footer ?? (
          <span className="tabular-nums">
            {filteredCount === rows.length
              ? `${rows.length}`
              : `${filteredCount} / ${rows.length}`}
          </span>
        );

  const labels = useMemo<SurfaceLabels>(
    () => (dictionary ? ({ ...t, ...dictionary } as SurfaceLabels) : t),
    [dictionary, t],
  );

  const columnHeaderContextMenuLabels = useMemo(
    () => ({
      column: labels.table_columns,
      freeze: labels.table_columns_freeze,
      unfreeze: labels.table_columns_unfreeze,
      frozen: labels.table_columns_frozen,
      freezeLimitReached: labels.table_columns_freeze_limit,
    }),
    [labels],
  );

  return (
    <div
      data-slot="data-table-surface"
      className={cn(
        "flex min-h-0 flex-col space-y-0 overflow-hidden rounded-lg border border-border/70 bg-card shadow-sm",
        surfaceClassName,
      )}
    >
      <DataTableSurfaceToolbar
        toolbarClassName={toolbarClassName}
        toolbarStart={toolbarStart}
        enhancedColumns={enhancedColumns}
        rows={rows}
        effectiveFilters={effectiveFilters}
        onFiltersChange={setFilters}
        sortStack={sortStack}
        onSortChange={setSortStack}
        effectiveHiddenColumns={effectiveHiddenColumns}
        onHiddenColumnsChange={setHiddenColumns}
        defaultHiddenColumns={resolvedDefaultHiddenColumns}
        effectiveFrozenColumns={effectiveFrozenColumns}
        onFrozenColumnsChange={setFrozenColumns}
        initialFrozenColumns={initialFrozenColumns}
        maxFrozenColumns={resolvedMaxFrozenColumns}
        groupLabels={groupLabels}
        labels={labels}
      />
      {toolbarAfter}
      {pagination ? (
        <DataTablePager
          className={pagination.className}
          pageIndex={paginationState.pageIndex}
          pageSize={paginationState.pageSize}
          totalPages={paginationState.totalPages}
          totalRows={paginationState.totalRows}
          previousLabel={labels.pagination_previous}
          nextLabel={labels.pagination_next}
          onPageChange={paginationState.onPageChange}
        />
      ) : null}
      <DataTable
        {...tableProps}
        rows={renderedRows}
        columns={enhancedColumns}
        hiddenColumns={effectiveHiddenColumns}
        sort={sortStack}
        onSortChange={setSortStack}
        onColumnFreezeChange={handleColumnFreezeChange}
        isColumnFreezeDisabled={isColumnFreezeDisabled}
        columnHeaderContextMenuLabels={columnHeaderContextMenuLabels}
        density={density}
        footer={footerNode}
        rowActionsLabel={rowActionsLabel ?? labels.table_actions}
        rowActionsWidth={rowActionsWidth}
        className={cn("rounded-none border-0 shadow-none", tableClassName)}
      />
    </div>
  );
}
