import { ArrowDown, ArrowUp, Check, ChevronDown, ChevronUp, ChevronsUpDown, Pin, PinOff } from "lucide-react";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  type RefObject,
  type ReactNode,
  type SetStateAction,
} from "react";
import { useVirtualizer } from "@tanstack/react-virtual";

import { useLang, type Translations } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import { DENSITY_ROW_HEIGHT } from "./density-toggle";
import { toggleSort } from "./sort-logic";
import type { ColumnDef, DensityLevel, SortStack } from "./types";
import { useOutsideClose } from "./use-outside-close";

const SELECTION_COLUMN_WIDTH = 40;
export const MOBILE_DIRECT_DETAIL_LIMIT = 8;
export const MOBILE_COLLAPSED_DETAIL_LIMIT = 5;
export const STICKY_PINNING_MIN_VIEWPORT_WIDTH = 1024;
export const STICKY_PINNING_MAX_VIEWPORT_RATIO = 0.45;
export const STICKY_PINNING_MAX_CONTAINER_RATIO = 0.52;
const EMPTY_STRING_ARRAY: readonly string[] = [];
const EMPTY_SORT_STACK: SortStack = [];

type DataTableRowStyle = CSSProperties & {
  "--dt-row-bg": string;
  "--dt-row-hover-bg": string;
};

type ColumnHeaderContextMenuLabels = {
  column?: string;
  freeze?: string;
  unfreeze?: string;
  frozen?: string;
  freezeLimitReached?: string;
};

export type DataTableProps<T> = {
  rows: readonly T[];
  columns: readonly ColumnDef<T>[];
  hiddenColumns?: readonly string[];
  sort?: SortStack;
  onSortChange?: (next: SortStack) => void;
  onColumnFreezeChange?: (columnId: string, frozen: boolean) => void;
  isColumnFreezeDisabled?: (column: ColumnDef<T>, nextFrozen: boolean) => boolean;
  columnHeaderContextMenuLabels?: ColumnHeaderContextMenuLabels;
  density?: DensityLevel;
  rowId: (row: T) => string;
  activeRowId?: string | null;
  onRowClick?: (row: T) => void;
  onRowDoubleClick?: (row: T) => void;
  selectedIds?: readonly string[];
  onSelectedIdsChange?: (next: string[]) => void;
  selectionEnabled?: boolean;
  rowAccent?: (row: T) => string | null;
  rowBackground?: (row: T) => string | null;
  rowActions?: (row: T) => ReactNode;
  /**
   * Full-width panel rendered under a row (an expandable row). Return null to
   * keep the row plain. With this prop rows are measured, so the panel may
   * have any height.
   */
  renderRowDetail?: (row: T) => ReactNode | null;
  rowActionsAlwaysVisible?: boolean;
  rowActionsLabel?: ReactNode;
  rowActionsWidth?: number;
  rowHeightOverrides?: Partial<Record<DensityLevel, number>>;
  /**
   * The density height becomes a minimum: a row whose cells wrap (two buttons,
   * an amount with a sub-line, a long badge) grows to fit them instead of
   * spilling into the neighbouring rows. Rows are measured.
   */
  rowsGrowWithContent?: boolean;
  mobilePrimaryColumnId?: string;
  mobileDetailColumnIds?: readonly string[];
  disableRowHover?: boolean;
  loading?: boolean;
  emptyState?: ReactNode;
  loadingState?: ReactNode;
  footer?: ReactNode;
  className?: string;
  overscan?: number;
  storageKey?: string;
};

const COLUMN_WIDTH_MIN = 60;
const COLUMN_WIDTH_MAX = 800;

function widthStorageKey(storageKey?: string) {
  return storageKey ? `${storageKey}:column-widths` : null;
}

function loadStoredWidths(storageKey?: string): Record<string, number> {
  const key = widthStorageKey(storageKey);
  if (!key || typeof window === "undefined") return {};
  try {
    const raw = window.localStorage.getItem(key);
    if (!raw) return {};
    const parsed = JSON.parse(raw) as unknown;
    if (!parsed || typeof parsed !== "object") return {};
    const result: Record<string, number> = {};
    for (const [id, value] of Object.entries(parsed as Record<string, unknown>)) {
      const num = Number(value);
      if (Number.isFinite(num) && num >= COLUMN_WIDTH_MIN && num <= COLUMN_WIDTH_MAX) {
        result[id] = num;
      }
    }
    return result;
  } catch {
    return {};
  }
}

function saveStoredWidths(storageKey: string | undefined, widths: Record<string, number>) {
  const key = widthStorageKey(storageKey);
  if (!key || typeof window === "undefined") return;
  try {
    window.localStorage.setItem(key, JSON.stringify(widths));
  } catch {
    // ignore quota / disabled storage
  }
}

function useDataTableContent<T>({
  rows,
  columns,
  hiddenColumns = EMPTY_STRING_ARRAY,
  sort = EMPTY_SORT_STACK,
  onSortChange,
  onColumnFreezeChange,
  isColumnFreezeDisabled,
  columnHeaderContextMenuLabels,
  density = "comfortable",
  rowId,
  activeRowId = null,
  onRowClick,
  onRowDoubleClick,
  selectedIds = EMPTY_STRING_ARRAY,
  onSelectedIdsChange,
  selectionEnabled = false,
  rowAccent,
  rowBackground,
  rowActions,
  renderRowDetail,
  rowActionsAlwaysVisible = true,
  rowActionsLabel,
  rowActionsWidth = 44,
  rowHeightOverrides,
  rowsGrowWithContent = false,
  mobilePrimaryColumnId,
  mobileDetailColumnIds,
  disableRowHover = false,
  loading = false,
  emptyState,
  loadingState,
  footer,
  className,
  overscan = 10,
  storageKey,
}: DataTableProps<T>) {
  // tanstack-virtual's returned functions defeat React Compiler memoization —
  // opt this hook out so virtualization callbacks stay live.
  "use no memo";
  const { t } = useLang();
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const columnMenuRef = useRef<HTMLDivElement | null>(null);
  const [columnMenu, setColumnMenu] = useState<{
    columnId: string;
    x: number;
    y: number;
  } | null>(null);
  const rowHeight = rowHeightOverrides?.[density] ?? DENSITY_ROW_HEIGHT[density];
  const resolvedRowActionsLabel = rowActionsLabel ?? t.table_actions;

  const [widthOverrideState, setWidthOverrideState] = useState<{
    storageKey?: string;
    widths: Record<string, number>;
  }>(() => ({
    storageKey,
    widths: loadStoredWidths(storageKey),
  }));
  const widthOverrides =
    widthOverrideState.storageKey === storageKey
      ? widthOverrideState.widths
      : loadStoredWidths(storageKey);
  const setWidthOverrides = useCallback(
    (value: SetStateAction<Record<string, number>>) => {
      setWidthOverrideState((current) => {
        const currentWidths =
          current.storageKey === storageKey
            ? current.widths
            : loadStoredWidths(storageKey);
        const widths =
          typeof value === "function"
            ? (value as (previous: Record<string, number>) => Record<string, number>)(currentWidths)
            : value;
        return { storageKey, widths };
      });
    },
    [storageKey],
  );

  const baseVisibleCols = useMemo(
    () => orderColumnsForPinning(columns.filter((c) => !hiddenColumns.includes(c.id) || c.required)),
    [columns, hiddenColumns],
  );

  const visibleCols = useMemo<ColumnDef<T>[]>(
    () =>
      baseVisibleCols.map((col) =>
        widthOverrides[col.id]
          ? { ...col, width: widthOverrides[col.id] }
          : col,
      ),
    [baseVisibleCols, widthOverrides],
  );

  const headerCellRefs = useRef<Map<string, HTMLElement>>(new Map());

  const beginColumnResize = useCallback(
    (columnId: string, event: ReactMouseEvent<HTMLSpanElement>) => {
      event.preventDefault();
      event.stopPropagation();
      const cellEl = headerCellRefs.current.get(columnId);
      const startX = event.clientX;
      const startWidth = cellEl?.getBoundingClientRect().width ?? 160;
      const handleMove = (moveEvent: MouseEvent) => {
        const next = Math.min(
          COLUMN_WIDTH_MAX,
          Math.max(COLUMN_WIDTH_MIN, startWidth + moveEvent.clientX - startX),
        );
        setWidthOverrides((current) => {
          if (current[columnId] === next) return current;
          return { ...current, [columnId]: next };
        });
      };
      const handleUp = () => {
        window.removeEventListener("mousemove", handleMove);
        window.removeEventListener("mouseup", handleUp);
        document.body.style.cursor = "";
        setWidthOverrides((current) => {
          saveStoredWidths(storageKey, current);
          return current;
        });
      };
      window.addEventListener("mousemove", handleMove);
      window.addEventListener("mouseup", handleUp);
      document.body.style.cursor = "col-resize";
    },
    [storageKey],
  );

  // A measured height belongs to its row, not to a position: a new row list
  // (filter, «Запросы пациентов») must not inherit an opened row's height,
  // which left an empty band between rows (owner 2026-12-13). The key function
  // changes only with the rows: the virtualizer recomputes every measurement
  // whenever it gets a new one.
  const rowIdRef = useRef(rowId);
  useLayoutEffect(() => {
    rowIdRef.current = rowId;
  });
  const getItemKey = useCallback(
    (index: number) => {
      const row = rows[index];
      return row === undefined ? index : rowIdRef.current(row);
    },
    [rows],
  );

  // eslint-disable-next-line react-hooks/incompatible-library -- tanstack-virtual returns functions that the React compiler can't memoize; safe here because DataTable is not memoized.
  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => rowHeight,
    getItemKey,
    overscan,
  });

  const virtualRows = virtualizer.getVirtualItems();
  const totalSize = virtualizer.getTotalSize();

  useEffect(() => {
    virtualizer.measure();
  }, [rowHeight, virtualizer]);

  // Measure the visible table scroll container continuously: both sticky detail
  // panels and dynamic sticky-pinning protection rely on its live width.
  const measuredRows = Boolean(renderRowDetail) || rowsGrowWithContent;
  const [viewportWidth, setViewportWidth] = useState(0);
  const [windowWidth, setWindowWidth] = useState(() =>
    typeof window === "undefined" ? 0 : window.innerWidth,
  );
  const [expandedMobileCardIds, setExpandedMobileCardIds] = useState<string[]>([]);
  const expandedMobileCardSet = useMemo(
    () => new Set(expandedMobileCardIds),
    [expandedMobileCardIds],
  );
  const toggleMobileCardExpanded = useCallback((id: string) => {
    setExpandedMobileCardIds((current) =>
      current.includes(id) ? current.filter((item) => item !== id) : [...current, id],
    );
  }, []);

  useEffect(() => {
    const element = scrollRef.current;
    if (!element || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => setViewportWidth(element.clientWidth));
    observer.observe(element);
    setViewportWidth(element.clientWidth);
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    if (typeof window === "undefined") return;
    const handleResize = () => setWindowWidth(window.innerWidth);
    handleResize();
    window.addEventListener("resize", handleResize);
    return () => window.removeEventListener("resize", handleResize);
  }, []);

  const selectedSet = useMemo(() => new Set(selectedIds), [selectedIds]);

  const toggleSelection = (id: string, event: { stopPropagation: () => void }) => {
    if (!onSelectedIdsChange) return;
    event.stopPropagation();
    if (selectedSet.has(id)) {
      onSelectedIdsChange(selectedIds.filter((sid) => sid !== id));
    } else {
      onSelectedIdsChange([...selectedIds, id]);
    }
  };

  const toggleSelectAll = () => {
    if (!onSelectedIdsChange) return;
    if (selectedIds.length === rows.length) {
      onSelectedIdsChange([]);
    } else {
      onSelectedIdsChange(rows.map(rowId));
    }
  };

  const handleSortClick = (col: ColumnDef<T>, event: React.MouseEvent) => {
    if (!col.sortable || !onSortChange) return;
    const next = toggleSort(sort, col.id, { multi: event.shiftKey });
    onSortChange(next);
  };

  const activeIndex = activeRowId
    ? rows.findIndex((row) => rowId(row) === activeRowId)
    : -1;

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (!onRowClick || rows.length === 0) return;
    if (event.key === "ArrowDown") {
      event.preventDefault();
      const next = activeIndex < 0 ? 0 : Math.min(activeIndex + 1, rows.length - 1);
      onRowClick(rows[next]);
      virtualizer.scrollToIndex(next, { align: "auto" });
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      const next = activeIndex <= 0 ? 0 : activeIndex - 1;
      onRowClick(rows[next]);
      virtualizer.scrollToIndex(next, { align: "auto" });
    } else if (event.key === "Home") {
      event.preventDefault();
      onRowClick(rows[0]);
      virtualizer.scrollToIndex(0, { align: "start" });
    } else if (event.key === "End") {
      event.preventDefault();
      onRowClick(rows[rows.length - 1]);
      virtualizer.scrollToIndex(rows.length - 1, { align: "end" });
    } else if (event.key === "Enter" && activeIndex >= 0) {
      event.preventDefault();
      onRowClick(rows[activeIndex]);
    }
  };

  const sortLookup = useMemo(
    () => new Map(sort.map((s, i) => [s.field, { ...s, index: i }])),
    [sort],
  );

  const gridTemplate = useMemo(
    () =>
      buildGridTemplate(visibleCols, {
        selection: selectionEnabled,
        actions: Boolean(rowActions),
        actionsWidth: rowActionsWidth,
      }),
    [rowActions, rowActionsWidth, selectionEnabled, visibleCols],
  );
  // Sticky detail panels and horizontally scrolled rows need a containing block
  // as wide as the columns so row stripes and trailing actions never clip.
  const gridMinWidth = visibleCols.reduce(
    (width, col) => width + (columnWidth(col) ?? col.minWidth ?? 120),
    (selectionEnabled ? SELECTION_COLUMN_WIDTH : 0) + (rowActions ? rowActionsWidth : 0),
  );
  const pinnedTotalWidth = useMemo(
    () =>
      calculatePinnedTotalWidth(visibleCols, {
        selectionEnabled,
        hasRowActions: Boolean(rowActions),
        rowActionsWidth,
      }),
    [rowActions, rowActionsWidth, selectionEnabled, visibleCols],
  );
  const stickyPinningEnabled = shouldEnableStickyPinning({
    windowWidth,
    containerWidth: viewportWidth,
    pinnedTotalWidth,
  });

  const allSelected = selectionEnabled && rows.length > 0 && selectedIds.length === rows.length;
  const someSelected = selectionEnabled && selectedIds.length > 0 && !allSelected;
  const columnMenuColumn = columnMenu
    ? (visibleCols.find((column) => column.id === columnMenu.columnId) ?? null)
    : null;
  const columnMenuNextFrozen = columnMenuColumn ? columnMenuColumn.pinned !== "left" : false;
  const columnMenuFreezeDisabled =
    columnMenuColumn && isColumnFreezeDisabled
      ? isColumnFreezeDisabled(columnMenuColumn, columnMenuNextFrozen)
      : false;
  const closeColumnMenu = useCallback(() => setColumnMenu(null), []);
  const closeColumnMenuRef = useRef(closeColumnMenu);

  const showEmpty = !loading && rows.length === 0;
  const showLoading = loading;
  const mobilePrimaryColumn = useMemo(() => {
    const configured = visibleCols.find((column) => column.id === mobilePrimaryColumnId);
    if (configured) return configured;
    const preferredIds = [
      "filename",
      "patient",
      "provider",
      "person",
      "title",
      "name",
      "document",
      "operation",
    ];
    return preferredIds
      .map((id) => visibleCols.find((column) => column.id === id))
      .find(Boolean) ?? visibleCols[0];
  }, [mobilePrimaryColumnId, visibleCols]);
  const mobileDetailPartition = useMemo(
    () => partitionMobileDetailColumns(visibleCols, mobilePrimaryColumn?.id, mobileDetailColumnIds),
    [mobileDetailColumnIds, mobilePrimaryColumn?.id, visibleCols],
  );

  useOutsideClose(columnMenuRef, closeColumnMenu, { enabled: Boolean(columnMenu) });

  useEffect(() => {
    closeColumnMenuRef.current = closeColumnMenu;
  }, [closeColumnMenu]);

  useEffect(() => {
    if (!columnMenu) return;
    const closeOpenColumnMenu = () => closeColumnMenuRef.current();
    window.addEventListener("resize", closeOpenColumnMenu);
    window.addEventListener("scroll", closeOpenColumnMenu, true);
    return () => {
      window.removeEventListener("resize", closeOpenColumnMenu);
      window.removeEventListener("scroll", closeOpenColumnMenu, true);
    };
  }, [columnMenu]);

  const handleColumnContextMenu = (
    col: ColumnDef<T>,
    event: ReactMouseEvent<HTMLButtonElement>,
  ) => {
    if (!onColumnFreezeChange) return;
    event.preventDefault();
    event.stopPropagation();
    const menuWidth = 224;
    const menuHeight = 116;
    setColumnMenu({
      columnId: col.id,
      x: Math.min(event.clientX, Math.max(8, window.innerWidth - menuWidth - 8)),
      y: Math.min(event.clientY, Math.max(8, window.innerHeight - menuHeight - 8)),
    });
  };

  return (
    <div data-slot="data-table" className={cn("flex min-h-0 flex-col overflow-hidden rounded-lg border border-border/70 bg-card shadow-sm", className)}>
      <div
        ref={scrollRef}
        className="relative hidden min-h-0 flex-1 overflow-auto overscroll-x-contain [-webkit-overflow-scrolling:touch] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/30 md:block [@media(pointer:coarse)_and_(max-height:500px)]:hidden"
        role="table"
        aria-rowcount={rows.length}
        tabIndex={0}
        onKeyDown={handleKeyDown}
      >
        <div
          role="row"
          aria-rowindex={1}
          className="data-table-header-row sticky top-0 z-20 grid h-8 items-center border-b border-border/40 bg-card text-xs font-medium text-muted-foreground pointer-coarse:h-auto pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
          style={{
            gridTemplateColumns: gridTemplate,
            minWidth: gridMinWidth,
          }}
        >
          {selectionEnabled ? (
            <div
              className={cn(
                "flex h-full items-center justify-center border-r border-b border-border/50 bg-card px-0",
                stickyPinningEnabled &&
                  "sticky left-0 z-30 shadow-[1px_0_0_color-mix(in_oklch,var(--border)_70%,transparent)]",
              )}
            >
              <SelectCheckbox
                checked={allSelected}
                indeterminate={someSelected}
                onChange={toggleSelectAll}
                ariaLabel={t.table_select_all}
              />
            </div>
          ) : null}
          {visibleCols.map((col, index) => {
            const sortState = sortLookup.get(col.id);
            const effectivePinned = stickyPinningEnabled ? col.pinned : undefined;
            const pinStyle = stickyPinningEnabled
              ? pinnedStyle(col, index, visibleCols, selectionEnabled)
              : {};
            const isPinned = Boolean(effectivePinned);
            const isActionsColumn = col.id === "actions" || col.id.endsWith("_actions");
            return (
              <button
                key={col.id}
                ref={(el) => {
                  if (el) headerCellRefs.current.set(col.id, el);
                  else headerCellRefs.current.delete(col.id);
                }}
                type="button"
                role="columnheader"
                data-column-id={col.id}
                data-pinned={effectivePinned ?? undefined}
                aria-sort={
                  sortState
                    ? sortState.dir === "asc"
                      ? "ascending"
                      : "descending"
                    : "none"
                }
                onClick={(e) => handleSortClick(col, e)}
                onContextMenu={(e) => handleColumnContextMenu(col, e)}
                className={cn(
                  "data-table-header-cell relative flex h-full items-center gap-1 border-b border-border/40 bg-card px-2 text-left pointer-coarse:min-h-11 lg:pointer-fine:min-h-0",
                  columnAlign(col) === "right" && "justify-end text-right",
                  col.sortable && "cursor-pointer hover:bg-muted/65",
                  pinStyle.className,
                  isPinned && "bg-card shadow-[1px_0_0_color-mix(in_oklch,var(--border)_70%,transparent)]",
                )}
                style={pinStyle.style}
                aria-disabled={!col.sortable}
                aria-haspopup={onColumnFreezeChange ? "menu" : undefined}
                aria-label={isActionsColumn ? col.label : undefined}
                disabled={!col.sortable && !onColumnFreezeChange}
              >
                <span className={cn("truncate", isActionsColumn && "sr-only")}>{col.label}</span>
                {isPinned ? (
                  <span
                    title={columnHeaderContextMenuLabels?.frozen ?? t.table_columns_frozen}
                    className="inline-flex shrink-0 items-center text-primary"
                  >
                    <Pin className="size-3" />
                  </span>
                ) : null}
                {col.sortable ? (
                  sortState ? (
                    <span className="inline-flex items-center gap-0.5 text-foreground">
                      {sortState.dir === "asc" ? (
                        <ArrowUp className="size-3" />
                      ) : (
                        <ArrowDown className="size-3" />
                      )}
                      {sort.length > 1 ? (
                        <span className="tabular-nums text-[10px] text-muted-foreground">
                          {sortState.index + 1}
                        </span>
                      ) : null}
                    </span>
                  ) : (
                    <ChevronsUpDown className="size-3 opacity-40" />
                  )
                ) : null}
                <span
                  role="separator"
                  aria-orientation="vertical"
                  aria-label={t.table_resize_column}
                  onMouseDown={(e) => beginColumnResize(col.id, e)}
                  onClick={(e) => e.stopPropagation()}
                  onKeyDown={(e) => e.stopPropagation()}
                  onContextMenu={(e) => e.stopPropagation()}
                  className="absolute right-0 top-0 z-10 h-full w-1 cursor-col-resize select-none bg-transparent transition-colors hover:bg-primary/40 active:bg-primary/60"
                />
              </button>
            );
          })}
          {rowActions ? (
            <div
              role="columnheader"
              data-column-id="__actions"
              className={cn(
                "flex h-full items-center justify-end border-l border-b border-border/50 bg-card px-2 text-right",
                stickyPinningEnabled &&
                  "sticky right-0 z-30 shadow-[-1px_0_0_color-mix(in_oklch,var(--border)_70%,transparent)]",
              )}
              style={{ gridColumn: `${visibleCols.length + (selectionEnabled ? 2 : 1)}` }}
            >
              <span className="sr-only">{resolvedRowActionsLabel}</span>
            </div>
          ) : null}
        </div>

        {showLoading ? (
          loadingState ?? <DefaultSkeleton rows={12} height={rowHeight} />
        ) : showEmpty ? (
          <div data-slot="data-table-empty" className="flex min-h-48 items-center justify-center p-8 text-sm text-muted-foreground">
            {emptyState ?? t.common_no_results}
          </div>
        ) : (
          <div style={{ height: totalSize, position: "relative", minWidth: gridMinWidth }}>
            {virtualRows.map((vRow) => {
              const row = rows[vRow.index];
              if (!row) return null;
              const id = rowId(row);
              const isActive = activeRowId === id;
              const isSelected = selectedSet.has(id);
              const isOdd = vRow.index % 2 === 1;
              const accent = rowAccent?.(row);
              const customRowBackground = rowBackground?.(row);
              const rowTone = rowToneStyle({ isActive, isOdd, isSelected });
              const effectiveRowTone: DataTableRowStyle = {
                ...rowTone,
                ...(disableRowHover
                  ? { "--dt-row-hover-bg": rowTone["--dt-row-bg"] }
                  : {}),
                ...(customRowBackground
                  ? {
                      "--dt-row-bg": customRowBackground,
                      "--dt-row-hover-bg": customRowBackground,
                    }
                  : {}),
              };
              const detail = renderRowDetail ? renderRowDetail(row) : null;

              const rowNode = (
                <div
                  key={measuredRows ? undefined : id}
                  role="row"
                  aria-rowindex={vRow.index + 2}
                  aria-selected={isActive}
                  data-state={isSelected ? "selected" : undefined}
                  data-row-hover={disableRowHover ? "disabled" : undefined}
                  onClick={() => onRowClick?.(row)}
                  onDoubleClick={() => onRowDoubleClick?.(row)}
                  onKeyDown={(event) => {
                    if (!onRowClick || (event.key !== "Enter" && event.key !== " ")) return;
                    event.preventDefault();
                    onRowClick(row);
                  }}
                  tabIndex={onRowClick ? -1 : undefined}
                  className={cn(
                    "data-table-row group/row grid cursor-pointer items-center border-b border-border/30 transition-[background-color,box-shadow]",
                    measuredRows ? "relative" : "absolute inset-x-0",
                  )}
                  style={{
                    ...(measuredRows
                      ? rowsGrowWithContent
                        ? { minHeight: rowHeight }
                        : { height: rowHeight }
                      : { top: vRow.start, height: vRow.size }),
                    gridTemplateColumns: gridTemplate,
                    minWidth: gridMinWidth,
                    ...effectiveRowTone,
                  }}
                >
                  {accent ? (
                    <span
                      aria-hidden="true"
                      className={cn("absolute left-0 top-0 h-full w-0.5", accent)}
                    />
                  ) : null}
                  {selectionEnabled ? (
                    <div
                      className={cn(
                        "data-table-cell flex h-full items-center justify-center border-r border-border/45 px-0 transition-colors",
                        stickyPinningEnabled &&
                          "sticky left-0 z-20 shadow-[1px_0_0_color-mix(in_oklch,var(--border)_65%,transparent)]",
                      )}
                    >
                      <SelectCheckbox
                        checked={isSelected}
                        onChange={(e) => toggleSelection(id, e)}
                        ariaLabel={t.table_select_row}
                      />
                    </div>
                  ) : null}
                  {visibleCols.map((col, index) => {
                    const effectivePinned = stickyPinningEnabled ? col.pinned : undefined;
                    const pinStyle = stickyPinningEnabled
                      ? pinnedStyle(col, index, visibleCols, selectionEnabled)
                      : {};
                    const isPinned = Boolean(effectivePinned);
                    return (
                      <div
                        key={col.id}
                        role="cell"
                        data-column-id={col.id}
                        data-pinned={effectivePinned ?? undefined}
                        data-frozen-opaque={isPinned ? "true" : undefined}
                        className={cn(
                          "data-table-cell flex h-full items-center overflow-hidden px-2 text-xs text-foreground transition-colors",
                          rowsGrowWithContent && "py-0.5",
                          pinStyle.className,
                          isPinned && "z-20 shadow-[1px_0_0_color-mix(in_oklch,var(--border)_65%,transparent)]",
                        )}
                        style={pinStyle.style}
                      >
                        <div
                          className={cn(
                            "w-full",
                            col.cellClassName ?? "truncate",
                            columnAlign(col) === "right" && "text-right font-mono tabular-nums",
                          )}
                        >
                          {col.render ? col.render(row) : defaultRender(col.accessor(row), t)}
                        </div>
                      </div>
                    );
                  })}
                  {rowActions ? (
                    <div
                      role="presentation"
                      className={cn(
                        "data-table-cell flex h-full items-center justify-end gap-1 border-l border-border/45 px-1",
                        stickyPinningEnabled &&
                          "sticky right-0 z-20 shadow-[-1px_0_0_color-mix(in_oklch,var(--border)_65%,transparent)]",
                      )}
                      style={{
                        gridColumn: `${visibleCols.length + (selectionEnabled ? 2 : 1)}`,
                        width: rowActionsWidth,
                      }}
                      onClick={(e) => e.stopPropagation()}
                      onKeyDown={(e) => e.stopPropagation()}
                    >
                      <span
                        className={cn(
                          "flex items-center justify-end gap-1 transition-opacity",
                          // The cell stays opaque over scrolled content; only the actions fade.
                          rowActionsAlwaysVisible
                            ? "opacity-100"
                            : "opacity-0 group-focus-within/row:opacity-100 group-hover/row:opacity-100",
                        )}
                      >
                        {rowActions(row)}
                      </span>
                    </div>
                  ) : null}
                </div>
              );

              if (!measuredRows) return rowNode;
              return (
                <div
                  key={id}
                  data-index={vRow.index}
                  ref={virtualizer.measureElement}
                  className="absolute inset-x-0"
                  style={{ top: vRow.start }}
                >
                  {rowNode}
                  {detail ? (
                    <div
                      role="row"
                      data-row-detail={id}
                      className="sticky left-0 border-b border-border/40 bg-muted/20"
                      style={viewportWidth ? { width: viewportWidth } : undefined}
                    >
                      {detail}
                    </div>
                  ) : null}
                </div>
              );
            })}
          </div>
        )}
      </div>
      <div
        data-slot="data-table-mobile-list"
        className="min-h-0 flex-1 overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] bg-muted/20 p-2 md:hidden [@media(pointer:coarse)_and_(max-height:500px)]:block"
      >
        {showLoading ? (
          <div className="space-y-2" aria-label={t.common_loading}>
            {Array.from({ length: 5 }, (_, index) => (
              <div key={index} className="h-32 animate-pulse rounded-xl border border-border/60 bg-card" />
            ))}
          </div>
        ) : showEmpty ? (
          <div data-slot="data-table-empty" className="flex min-h-48 items-center justify-center rounded-xl border border-dashed border-border bg-card p-6 text-center text-sm text-muted-foreground">
            {emptyState ?? t.common_no_results}
          </div>
        ) : (
          <div className="space-y-2" role="list">
            {rows.map((row, index) => {
              const id = rowId(row);
              const isActive = activeRowId === id;
              const isSelected = selectedSet.has(id);
              const accent = rowAccent?.(row);
              const customRowBackground = rowBackground?.(row);
              const isCardExpanded = expandedMobileCardSet.has(id);
              const renderedMobileDetails = isCardExpanded
                ? [...mobileDetailPartition.initial, ...mobileDetailPartition.overflow]
                : mobileDetailPartition.initial;
              return (
                <article
                  key={id}
                  role="listitem"
                  aria-current={isActive ? "true" : undefined}
                  data-state={isSelected ? "selected" : undefined}
                  tabIndex={onRowClick ? 0 : undefined}
                  onClick={() => onRowClick?.(row)}
                  onDoubleClick={() => onRowDoubleClick?.(row)}
                  onKeyDown={(event) => {
                    if (!onRowClick || (event.key !== "Enter" && event.key !== " ")) return;
                    event.preventDefault();
                    onRowClick(row);
                  }}
                  className={cn(
                    "relative overflow-hidden rounded-xl border border-border/70 bg-card p-3 shadow-xs transition-colors",
                    onRowClick && "cursor-pointer active:bg-muted/45",
                    isActive && "border-primary/50 bg-primary/[0.025] ring-1 ring-primary/15",
                    isSelected && "bg-primary/[0.045]",
                  )}
                  style={customRowBackground ? { backgroundColor: customRowBackground } : undefined}
                >
                  {accent ? <span aria-hidden="true" className={cn("absolute inset-y-0 left-0 w-0.5", accent)} /> : null}
                  <div className="flex min-w-0 items-start gap-2.5">
                    {selectionEnabled ? (
                      <div className="-m-1.5 shrink-0" onClick={(event) => event.stopPropagation()}>
                        <SelectCheckbox
                          checked={isSelected}
                          onChange={(event) => toggleSelection(id, event)}
                          ariaLabel={t.table_select_row}
                        />
                      </div>
                    ) : null}
                    <div className="min-w-0 flex-1">
                      {mobilePrimaryColumn ? (
                        <div>
                          <p className="mb-1 text-[10px] font-medium text-muted-foreground">
                            {mobilePrimaryColumn.label}
                          </p>
                          <div className="min-w-0 text-sm font-semibold text-foreground [&_.truncate]:whitespace-normal">
                            {mobilePrimaryColumn.render
                              ? mobilePrimaryColumn.render(row)
                              : defaultRender(mobilePrimaryColumn.accessor(row), t)}
                          </div>
                        </div>
                      ) : null}
                    </div>
                    <span className="shrink-0 rounded-full bg-muted px-2 py-0.5 font-mono text-[10px] text-muted-foreground">
                      {index + 1}
                    </span>
                  </div>
                  {renderedMobileDetails.length > 0 ? (
                    <dl className="mt-3 grid grid-cols-2 gap-x-3 gap-y-2 border-t border-border/60 pt-3 sm:grid-cols-3">
                      {renderedMobileDetails.map((column) => (
                        <div key={column.id} data-mobile-column-id={column.id} className="min-w-0">
                          <dt className="truncate text-[10px] text-muted-foreground">{column.label}</dt>
                          <dd className={cn(
                            // A badge wraps inside the narrow card column instead of
                            // being clipped on both sides (QA 2026-10-11 B-21).
                            "mt-0.5 min-w-0 break-words text-xs text-foreground [&_.flex]:flex-wrap [&_.truncate]:whitespace-normal [&_[data-slot=badge]]:h-auto [&_[data-slot=badge]]:min-h-5 [&_[data-slot=badge]]:max-w-full [&_[data-slot=badge]]:justify-start [&_[data-slot=badge]]:whitespace-normal [&_[data-slot=badge]]:break-words [&_[data-slot=badge]]:text-left",
                            columnAlign(column) === "right" && "font-mono tabular-nums",
                          )}>
                            {column.render ? column.render(row) : defaultRender(column.accessor(row), t)}
                          </dd>
                        </div>
                      ))}
                    </dl>
                  ) : null}
                  {mobileDetailPartition.overflow.length > 0 ? (
                    <div className="mt-2.5">
                      <button
                        type="button"
                        data-slot="data-table-card-expand"
                        aria-expanded={isCardExpanded}
                        onClick={(event) => {
                          event.stopPropagation();
                          toggleMobileCardExpanded(id);
                        }}
                        onKeyDown={(event) => {
                          if (event.key === "Enter" || event.key === " ") {
                            event.stopPropagation();
                          }
                        }}
                        className="inline-flex min-h-10 w-full items-center justify-center gap-1.5 rounded-lg border border-border/70 bg-muted/40 px-3 py-1.5 text-xs font-medium text-foreground transition-colors hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/40 pointer-coarse:min-h-11"
                      >
                        {isCardExpanded ? (
                          <>
                            <span>{t.common_dismiss}</span>
                            <ChevronUp className="size-3.5 text-muted-foreground" aria-hidden="true" />
                          </>
                        ) : (
                          <>
                            <span className="tabular-nums">+{mobileDetailPartition.overflow.length}</span>
                            <span>{t.table_columns_show_all}</span>
                            <ChevronDown className="size-3.5 text-muted-foreground" aria-hidden="true" />
                          </>
                        )}
                      </button>
                    </div>
                  ) : null}
                  {rowActions ? (
                    <div
                      className="mt-3 flex flex-wrap items-center justify-end gap-1.5 border-t border-border/60 pt-2.5"
                      onClick={(event) => event.stopPropagation()}
                      onKeyDown={(event) => event.stopPropagation()}
                    >
                      {rowActions(row)}
                    </div>
                  ) : null}
                  {renderRowDetail ? (() => {
                    const detail = renderRowDetail(row);
                    return detail ? (
                      <div
                        className="mt-3 border-t border-border/60 pt-2.5"
                        onClick={(event) => event.stopPropagation()}
                        onKeyDown={(event) => event.stopPropagation()}
                      >
                        {detail}
                      </div>
                    ) : null;
                  })() : null}
                </article>
              );
            })}
          </div>
        )}
      </div>
      {columnMenu && columnMenuColumn && onColumnFreezeChange ? (
        <ColumnHeaderContextMenu
          refEl={columnMenuRef}
          column={columnMenuColumn}
          disabled={columnMenuFreezeDisabled}
          labels={{
            column: columnHeaderContextMenuLabels?.column ?? t.table_columns,
            freeze: columnHeaderContextMenuLabels?.freeze ?? t.table_columns_freeze,
            unfreeze: columnHeaderContextMenuLabels?.unfreeze ?? t.table_columns_unfreeze,
            frozen: columnHeaderContextMenuLabels?.frozen ?? t.table_columns_frozen,
            freezeLimitReached:
              columnHeaderContextMenuLabels?.freezeLimitReached ?? t.table_columns_freeze_limit,
          }}
          x={columnMenu.x}
          y={columnMenu.y}
          onClose={closeColumnMenu}
          onFreezeChange={onColumnFreezeChange}
        />
      ) : null}
      {footer ? <div className="shrink-0 border-t border-border/60 bg-muted/15 px-3 py-2 text-xs text-muted-foreground sm:py-1.5">{footer}</div> : null}
    </div>
  );
}

export function DataTable<T>(props: DataTableProps<T>) {
  return useDataTableContent(props);
}

function defaultRender(value: unknown, translations: Translations): ReactNode {
  if (value == null) {
    return <span className="text-muted-foreground">{translations.common_not_set}</span>;
  }
  if (Array.isArray(value)) return value.join(", ");
  if (typeof value === "boolean") {
    return value ? translations.common_yes : translations.common_no;
  }
  return String(value);
}

type ColumnHeaderContextMenuProps<T> = {
  column: ColumnDef<T>;
  disabled: boolean;
  labels?: ColumnHeaderContextMenuLabels;
  refEl: RefObject<HTMLDivElement | null>;
  x: number;
  y: number;
  onClose: () => void;
  onFreezeChange: (columnId: string, frozen: boolean) => void;
};

function ColumnHeaderContextMenu<T>({
  column,
  disabled,
  labels,
  refEl,
  x,
  y,
  onClose,
  onFreezeChange,
}: ColumnHeaderContextMenuProps<T>) {
  const { t } = useLang();
  const isFrozen = column.pinned === "left";
  const actionLabel = isFrozen
    ? (labels?.unfreeze ?? t.table_columns_unfreeze)
    : (labels?.freeze ?? t.table_columns_freeze);

  return (
    <div
      ref={refEl}
      data-column-header-context-menu
      role="menu"
      aria-label={`${labels?.column ?? t.table_columns} ${column.label}`}
      className="animate-menu-in fixed z-[120] w-56 max-w-[calc(100vw-1rem)] overflow-hidden rounded-lg border border-border bg-popover text-popover-foreground shadow-xl"
      style={{ left: x, top: y }}
    >
      <div className="flex items-center justify-between gap-2 border-b border-border px-2.5 py-2">
        <span className="min-w-0 truncate text-xs font-medium">{column.label}</span>
        {isFrozen ? (
          <span className="inline-flex shrink-0 items-center gap-1 rounded bg-primary/10 px-1.5 py-0.5 text-[10px] font-medium text-primary">
            <Pin className="size-3" />
            {labels?.frozen ?? t.table_columns_frozen}
          </span>
        ) : null}
      </div>
      <div className="p-1">
        <button
          type="button"
          role="menuitemcheckbox"
          aria-checked={isFrozen}
          disabled={disabled}
          onClick={() => {
            if (disabled) return;
            onFreezeChange(column.id, !isFrozen);
            onClose();
          }}
          className={cn(
            "flex min-h-9 w-full items-center gap-2 rounded-md px-2 text-left text-xs transition-colors pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0",
            "hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/40",
            disabled && "pointer-events-none opacity-45",
          )}
        >
          {isFrozen ? <PinOff className="size-3.5" /> : <Pin className="size-3.5" />}
          <span className="min-w-0 flex-1 truncate">{actionLabel}</span>
          {isFrozen ? <Check className="size-3.5 text-primary" /> : null}
        </button>
        {disabled ? (
          <div className="px-2 py-1 text-[11px] leading-4 text-muted-foreground">
            {labels?.freezeLimitReached ?? t.table_columns_freeze_limit}
          </div>
        ) : null}
      </div>
    </div>
  );
}

function rowToneStyle(opts: {
  isActive: boolean;
  isOdd: boolean;
  isSelected: boolean;
}): DataTableRowStyle {
  if (opts.isSelected) {
    return {
      "--dt-row-bg": "var(--table-row-selected, color-mix(in oklch, var(--primary) 8%, var(--card)))",
      "--dt-row-hover-bg": "var(--table-row-hover, color-mix(in oklch, var(--primary) 14%, var(--card)))",
    };
  }

  if (opts.isActive) {
    return {
      "--dt-row-bg": "var(--table-row-active, color-mix(in oklch, var(--muted) 72%, var(--card)))",
      "--dt-row-hover-bg": "var(--table-row-hover, color-mix(in oklch, var(--primary) 7%, color-mix(in oklch, var(--muted) 84%, var(--card))))",
    };
  }

  if (opts.isOdd) {
    return {
      "--dt-row-bg": "var(--table-row-alternate, color-mix(in oklch, var(--muted) 55%, var(--card)))",
      "--dt-row-hover-bg": "var(--table-row-hover, color-mix(in oklch, var(--primary) 5%, color-mix(in oklch, var(--muted) 78%, var(--card))))",
    };
  }

  return {
    "--dt-row-bg": "var(--card)",
    "--dt-row-hover-bg": "var(--table-row-hover, color-mix(in oklch, var(--primary) 5%, color-mix(in oklch, var(--muted) 68%, var(--card))))",
  };
}

function buildGridTemplate<T>(
  cols: readonly ColumnDef<T>[],
  opts: { selection: boolean; actions: boolean; actionsWidth: number },
): string {
  const parts: string[] = [];
  if (opts.selection) parts.push(`${SELECTION_COLUMN_WIDTH}px`);
  for (const col of cols) {
    const width = columnWidth(col);
    parts.push(width ? `${width}px` : `minmax(${col.minWidth ?? 120}px, 1fr)`);
  }
  if (opts.actions) parts.push(`${opts.actionsWidth}px`);
  return parts.join(" ");
}

function isActionColumnId(id: string): boolean {
  const lower = id.toLowerCase();
  return (
    lower === "action" ||
    lower === "actions" ||
    lower === "preview" ||
    lower.endsWith("_action") ||
    lower.endsWith("_actions") ||
    lower.endsWith(":action") ||
    lower.endsWith(":actions") ||
    lower.includes("statement") ||
    lower.includes("undo")
  );
}

function isStatusColumnId(id: string): boolean {
  return /(^|[_:-])(status|state)($|[_:-])/i.test(id);
}

function isKeyFinancialColumn<T>(col: ColumnDef<T>): boolean {
  return /(^|[_:-])(gross|net|vat|total|amount|balance|paid|due|price|margin|revenue|cost|latest|avg|change|volume|fee|sum)($|[_:-])/i.test(
    col.id,
  );
}

function isNumericColumn<T>(col: ColumnDef<T>): boolean {
  return col.filterType === "number" || col.align === "right";
}

export function partitionMobileDetailColumns<T>(
  visibleCols: readonly ColumnDef<T>[],
  primaryColumnId: string | undefined,
  mobileDetailColumnIds?: readonly string[],
): { initial: ColumnDef<T>[]; overflow: ColumnDef<T>[] } {
  const details = visibleCols.filter((column) => column.id !== primaryColumnId);
  if (mobileDetailColumnIds) {
    const initial = mobileDetailColumnIds.flatMap((id) =>
      details.filter((column) => column.id === id),
    );
    return { initial, overflow: [] };
  }
  if (details.length <= MOBILE_DIRECT_DETAIL_LIMIT) {
    return { initial: details, overflow: [] };
  }

  const chosenIds = new Set<string>();
  const tryAdd = (col: ColumnDef<T>) => {
    if (chosenIds.size < MOBILE_COLLAPSED_DETAIL_LIMIT) {
      chosenIds.add(col.id);
    }
  };

  for (const col of details) {
    if (isActionColumnId(col.id)) tryAdd(col);
  }
  for (const col of details) {
    if (isStatusColumnId(col.id)) {
      tryAdd(col);
      break;
    }
  }
  const keyFinancial = details.filter(
    (col) => !chosenIds.has(col.id) && isKeyFinancialColumn(col),
  );
  // Prefer the trailing summary metrics (e.g. latest_value, avg, gross) when
  // a table lists several financial columns.
  for (const col of keyFinancial.slice(-2)) {
    tryAdd(col);
  }
  if (keyFinancial.length === 0) {
    const numeric = details.filter(
      (col) => !chosenIds.has(col.id) && isNumericColumn(col),
    );
    for (const col of numeric.slice(-1)) {
      tryAdd(col);
    }
  }
  for (const col of details) {
    if (!chosenIds.has(col.id)) tryAdd(col);
  }

  return {
    initial: details.filter((col) => chosenIds.has(col.id)),
    overflow: details.filter((col) => !chosenIds.has(col.id)),
  };
}

export function calculatePinnedTotalWidth<T>(
  visibleCols: readonly ColumnDef<T>[],
  opts: { selectionEnabled: boolean; hasRowActions: boolean; rowActionsWidth: number },
): number {
  let total = opts.selectionEnabled ? SELECTION_COLUMN_WIDTH : 0;
  for (const col of visibleCols) {
    if (col.pinned === "left" || col.pinned === "right") {
      total += columnWidth(col) ?? col.minWidth ?? 160;
    }
  }
  if (opts.hasRowActions) {
    total += opts.rowActionsWidth;
  }
  return total;
}

export function shouldEnableStickyPinning(params: {
  windowWidth: number;
  containerWidth: number;
  pinnedTotalWidth: number;
}): boolean {
  const { windowWidth, containerWidth, pinnedTotalWidth } = params;
  if (windowWidth > 0 && windowWidth < STICKY_PINNING_MIN_VIEWPORT_WIDTH) {
    return false;
  }
  if (windowWidth > 0 && pinnedTotalWidth > windowWidth * STICKY_PINNING_MAX_VIEWPORT_RATIO) {
    return false;
  }
  if (containerWidth > 0 && pinnedTotalWidth > containerWidth * STICKY_PINNING_MAX_CONTAINER_RATIO) {
    return false;
  }
  return true;
}

function orderColumnsForPinning<T>(cols: readonly ColumnDef<T>[]): ColumnDef<T>[] {
  const left: ColumnDef<T>[] = [];
  const center: ColumnDef<T>[] = [];
  const right: ColumnDef<T>[] = [];

  for (const col of cols) {
    if (col.pinned === "left") {
      left.push(col);
    } else if (col.pinned === "right") {
      right.push(col);
    } else {
      center.push(col);
    }
  }

  return [...left, ...center, ...right];
}

type PinInfo = { className?: string; style?: CSSProperties };

function columnAlign<T>(col: ColumnDef<T>): "left" | "right" {
  return col.align ?? (col.filterType === "number" ? "right" : "left");
}

function columnWidth<T>(col: ColumnDef<T>): number | null {
  if (col.width) return col.width;
  return col.pinned ? 160 : null;
}

function pinnedStyle<T>(
  col: ColumnDef<T>,
  index: number,
  cols: readonly ColumnDef<T>[],
  selectionEnabled: boolean,
): PinInfo {
  if (col.pinned === "left") {
    let offset = selectionEnabled ? SELECTION_COLUMN_WIDTH : 0;
    for (let i = 0; i < index; i += 1) {
      if (cols[i].pinned === "left") offset += columnWidth(cols[i]) ?? 120;
    }
    return {
      className: "sticky z-20",
      style: { left: offset },
    };
  }
  if (col.pinned === "right") {
    let offset = 0;
    for (let i = cols.length - 1; i > index; i -= 1) {
      if (cols[i].pinned === "right") offset += columnWidth(cols[i]) ?? 120;
    }
    return {
      className: "sticky z-20",
      style: { right: offset },
    };
  }
  return {};
}

type SelectCheckboxProps = {
  checked: boolean;
  indeterminate?: boolean;
  onChange: (event: React.ChangeEvent<HTMLInputElement>) => void;
  ariaLabel: string;
};

function SelectCheckbox({ checked, indeterminate = false, onChange, ariaLabel }: SelectCheckboxProps) {
  return (
    <label
      onClick={(e) => e.stopPropagation()}
      className="inline-flex min-h-10 min-w-10 cursor-pointer items-center justify-center rounded-md pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:min-h-7 lg:pointer-fine:min-w-7"
    >
      <input
        type="checkbox"
        aria-label={ariaLabel}
        checked={checked}
        ref={(el) => {
          if (el) el.indeterminate = indeterminate;
        }}
        onChange={onChange}
        onClick={(e) => e.stopPropagation()}
        className="size-3.5 cursor-pointer rounded border-border text-primary focus-visible:ring-2 focus-visible:ring-ring/50"
      />
    </label>
  );
}

type DefaultSkeletonProps = { rows: number; height: number };

const SKELETON_BAR_WIDTHS = [
  ["w-24", "w-40", "w-16", "w-24"],
  ["w-32", "w-28", "w-20", "w-16"],
  ["w-20", "w-44", "w-14", "w-28"],
] as const;

function DefaultSkeleton({ rows, height }: DefaultSkeletonProps) {
  return (
    <div className="flex flex-col">
      {Array.from({ length: rows }).map((_, i) => {
        const widths = SKELETON_BAR_WIDTHS[i % SKELETON_BAR_WIDTHS.length];
        return (
          <div
            key={`skeleton-row-${i + 1}`}
            className="border-b border-border/40 px-3"
            style={{ height }}
          >
            <div className="flex h-full items-center gap-3">
              {widths.map((width, barIndex) => (
                <div
                  key={`skeleton-bar-${barIndex + 1}`}
                  className={cn("shimmer h-3 rounded", width)}
                />
              ))}
            </div>
          </div>
        );
      })}
    </div>
  );
}
