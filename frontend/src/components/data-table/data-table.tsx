import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type KeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  type ReactNode,
  type SetStateAction,
} from "react";

import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import {
  SELECTION_COLUMN_WIDTH,
  columnWidth,
  computeColumnLayouts,
} from "./data-table-layout";
import {
  ColumnHeaderContextMenu,
  DataTableDesktopRow,
  DataTableHeader,
  DataTableMobileCard,
  DefaultSkeleton,
  type ColumnHeaderContextMenuLabels,
} from "./data-table-parts";
import { DENSITY_ROW_HEIGHT } from "./density-toggle";
import { toggleSort } from "./sort-logic";
import type { ColumnDef, DensityLevel, SortStack } from "./types";
import { useIsMobileCardView } from "./use-mobile-card-view";
import { useOutsideClose } from "./use-outside-close";
import { useTableVirtualizer } from "./use-table-virtualizer";

export const MOBILE_DIRECT_DETAIL_LIMIT = 8;
export const MOBILE_COLLAPSED_DETAIL_LIMIT = 5;
export const STICKY_PINNING_MIN_VIEWPORT_WIDTH = 1024;
export const STICKY_PINNING_MAX_VIEWPORT_RATIO = 0.45;
export const STICKY_PINNING_MAX_CONTAINER_RATIO = 0.52;
const EMPTY_STRING_ARRAY: readonly string[] = [];
const EMPTY_SORT_STACK: SortStack = [];
const PREFERRED_MOBILE_PRIMARY_IDS = [
  "filename",
  "patient",
  "provider",
  "person",
  "title",
  "name",
  "document",
  "operation",
] as const;
const MOBILE_LOADING_SKELETON_KEYS = ["m-1", "m-2", "m-3", "m-4", "m-5"] as const;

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

type ResizeChannel = {
  listeners: Set<() => void>;
  onResize: () => void;
  attached: boolean;
};

const WINDOW_RESIZE_CHANNELS = new WeakMap<Window, ResizeChannel>();

function subscribeWindowWidth(onChange: () => void): () => void {
  if (typeof window === "undefined" || typeof window.addEventListener !== "function") {
    return () => {};
  }
  const win = window;
  let channel = WINDOW_RESIZE_CHANNELS.get(win);
  if (!channel) {
    const listeners = new Set<() => void>();
    const onResize = () => {
      for (const listener of listeners) listener();
    };
    channel = { listeners, onResize, attached: false };
    WINDOW_RESIZE_CHANNELS.set(win, channel);
  }
  channel.listeners.add(onChange);
  if (!channel.attached) {
    win.addEventListener("resize", channel.onResize, { passive: true });
    channel.attached = true;
  }
  return () => {
    channel.listeners.delete(onChange);
    if (channel.listeners.size === 0 && channel.attached) {
      win.removeEventListener("resize", channel.onResize);
      channel.attached = false;
    }
  };
}

function getWindowWidthSnapshot(): number {
  return typeof window === "undefined" ? 0 : (window.innerWidth ?? 0);
}

function getServerWindowWidthSnapshot(): number {
  return 0;
}

function useWindowWidth(): number {
  return useSyncExternalStore(
    subscribeWindowWidth,
    getWindowWidthSnapshot,
    getServerWindowWidthSnapshot,
  );
}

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

export function DataTable<T>({
  rows,
  columns,
  hiddenColumns,
  sort,
  onSortChange,
  onColumnFreezeChange,
  isColumnFreezeDisabled,
  columnHeaderContextMenuLabels,
  density,
  rowId,
  activeRowId,
  onRowClick,
  onRowDoubleClick,
  selectedIds,
  onSelectedIdsChange,
  selectionEnabled,
  rowAccent,
  rowBackground,
  rowActions,
  renderRowDetail,
  rowActionsAlwaysVisible,
  rowActionsLabel,
  rowActionsWidth,
  rowHeightOverrides,
  rowsGrowWithContent,
  mobilePrimaryColumnId,
  mobileDetailColumnIds,
  disableRowHover,
  loading,
  emptyState,
  loadingState,
  footer,
  className,
  overscan,
  storageKey,
}: DataTableProps<T>) {
  const { t } = useLang();
  const resolvedHiddenColumns = hiddenColumns ?? EMPTY_STRING_ARRAY;
  const resolvedSort = sort ?? EMPTY_SORT_STACK;
  const resolvedDensity = density ?? "comfortable";
  const resolvedActiveRowId = activeRowId ?? null;
  const resolvedSelectedIds = selectedIds ?? EMPTY_STRING_ARRAY;
  const isSelectionEnabled = selectionEnabled ?? false;
  const isRowActionsAlwaysVisible = rowActionsAlwaysVisible ?? true;
  const resolvedRowActionsWidth = rowActionsWidth ?? 44;
  const doesGrowWithContent = rowsGrowWithContent ?? false;
  const isRowHoverDisabled = disableRowHover ?? false;
  const isLoading = loading ?? false;
  const resolvedOverscan = overscan ?? 10;

  const hasMatchMedia =
    typeof window !== "undefined" && typeof window.matchMedia === "function";
  const isMobileCardView = useIsMobileCardView();
  const shouldRenderDesktopRows = !hasMatchMedia || !isMobileCardView;
  const shouldRenderMobileCards = !hasMatchMedia || isMobileCardView;

  const scrollRef = useRef<HTMLDivElement | null>(null);
  const columnMenuRef = useRef<HTMLDivElement | null>(null);
  const activeResizeCleanupRef = useRef<(() => void) | null>(null);
  const [columnMenu, setColumnMenu] = useState<{
    columnId: string;
    x: number;
    y: number;
  } | null>(null);
  const rowHeight = rowHeightOverrides?.[resolvedDensity] ?? DENSITY_ROW_HEIGHT[resolvedDensity];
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
            ? (value as (previous: Record<string, number>) => Record<string, number>)(
                currentWidths,
              )
            : value;
        return { storageKey, widths };
      });
    },
    [storageKey],
  );

  const baseVisibleCols = useMemo(() => {
    const hiddenSet = new Set(resolvedHiddenColumns);
    return orderColumnsForPinning(
      columns.filter((c) => !hiddenSet.has(c.id) || c.required),
    );
  }, [columns, resolvedHiddenColumns]);

  const visibleCols = useMemo<ColumnDef<T>[]>(
    () =>
      baseVisibleCols.map((col) =>
        widthOverrides[col.id] ? { ...col, width: widthOverrides[col.id] } : col,
      ),
    [baseVisibleCols, widthOverrides],
  );

  const headerCellRefs = useRef<Map<string, HTMLElement>>(new Map());
  const registerHeaderCell = useCallback((columnId: string, el: HTMLElement | null) => {
    if (el) headerCellRefs.current.set(columnId, el);
    else headerCellRefs.current.delete(columnId);
  }, []);

  useEffect(() => {
    return () => {
      activeResizeCleanupRef.current?.();
      activeResizeCleanupRef.current = null;
    };
  }, []);

  const beginColumnResize = useCallback(
    (columnId: string, event: ReactMouseEvent<HTMLSpanElement>) => {
      event.preventDefault();
      event.stopPropagation();
      activeResizeCleanupRef.current?.();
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
      const cleanup = () => {
        window.removeEventListener("mousemove", handleMove);
        window.removeEventListener("mouseup", handleUp);
        document.body.style.cursor = "";
      };
      const handleUp = () => {
        cleanup();
        activeResizeCleanupRef.current = null;
        setWidthOverrides((current) => {
          saveStoredWidths(storageKey, current);
          return current;
        });
      };
      activeResizeCleanupRef.current = cleanup;
      window.addEventListener("mousemove", handleMove);
      window.addEventListener("mouseup", handleUp);
      document.body.style.cursor = "col-resize";
    },
    [setWidthOverrides, storageKey],
  );

  const handleKeyboardColumnResize = useCallback(
    (columnId: string, deltaPx: number) => {
      const cellEl = headerCellRefs.current.get(columnId);
      const baseWidth = cellEl?.getBoundingClientRect().width ?? 160;
      setWidthOverrides((current) => {
        const currentWidth = current[columnId] ?? baseWidth;
        const next = Math.min(
          COLUMN_WIDTH_MAX,
          Math.max(COLUMN_WIDTH_MIN, Math.round(currentWidth + deltaPx)),
        );
        if (current[columnId] === next) return current;
        const updated = { ...current, [columnId]: next };
        saveStoredWidths(storageKey, updated);
        return updated;
      });
    },
    [setWidthOverrides, storageKey],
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

  const { virtualRows, totalSize, measureElement, scrollToIndex } = useTableVirtualizer({
    count: rows.length,
    scrollRef,
    estimateSize: rowHeight,
    getItemKey,
    overscan: resolvedOverscan,
    enabled: shouldRenderDesktopRows,
  });

  // Measure the visible table scroll container continuously: both sticky detail
  // panels and dynamic sticky-pinning protection rely on its live width.
  const measuredRows = Boolean(renderRowDetail) || doesGrowWithContent;
  const [viewportWidth, setViewportWidth] = useState(0);
  const windowWidth = useWindowWidth();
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
    const observer = new ResizeObserver(() => {
      const nextWidth = element.clientWidth;
      setViewportWidth((prev) => (prev === nextWidth ? prev : nextWidth));
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  const selectedSet = useMemo(() => new Set(resolvedSelectedIds), [resolvedSelectedIds]);

  const interactionRef = useRef({
    onRowClick,
    onRowDoubleClick,
    onSelectedIdsChange,
    onSortChange,
    onColumnFreezeChange,
    selectedIds: resolvedSelectedIds,
    selectedSet,
    rows,
    sort: resolvedSort,
  });
  useLayoutEffect(() => {
    interactionRef.current = {
      onRowClick,
      onRowDoubleClick,
      onSelectedIdsChange,
      onSortChange,
      onColumnFreezeChange,
      selectedIds: resolvedSelectedIds,
      selectedSet,
      rows,
      sort: resolvedSort,
    };
  });

  const handleRowClick = useCallback((row: T) => {
    interactionRef.current.onRowClick?.(row);
  }, []);

  const handleRowDoubleClick = useCallback((row: T) => {
    interactionRef.current.onRowDoubleClick?.(row);
  }, []);

  const toggleSelection = useCallback(
    (id: string, event: { stopPropagation: () => void }) => {
      const {
        onSelectedIdsChange: commit,
        selectedIds: currentIds,
        selectedSet: currentSet,
      } = interactionRef.current;
      if (!commit) return;
      event.stopPropagation();
      if (currentSet.has(id)) {
        commit(currentIds.filter((sid) => sid !== id));
      } else {
        commit([...currentIds, id]);
      }
    },
    [],
  );

  const toggleSelectAll = useCallback(() => {
    const {
      onSelectedIdsChange: commit,
      selectedIds: currentIds,
      rows: currentRows,
    } = interactionRef.current;
    if (!commit) return;
    if (currentIds.length === currentRows.length) {
      commit([]);
    } else {
      commit(currentRows.map((row) => rowIdRef.current(row)));
    }
  }, []);

  const handleSortClick = useCallback(
    (col: ColumnDef<T>, event: ReactMouseEvent<HTMLButtonElement>) => {
      const { onSortChange: commit, sort: currentSort } = interactionRef.current;
      if (!col.sortable || !commit) return;
      const next = toggleSort(currentSort, col.id, { multi: event.shiftKey });
      commit(next);
    },
    [],
  );

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (!onRowClick || rows.length === 0) return;
    if (
      event.key !== "ArrowDown" &&
      event.key !== "ArrowUp" &&
      event.key !== "Home" &&
      event.key !== "End" &&
      event.key !== "Enter"
    ) {
      return;
    }
    const activeIndex = resolvedActiveRowId
      ? rows.findIndex((row) => rowId(row) === resolvedActiveRowId)
      : -1;
    if (event.key === "ArrowDown") {
      event.preventDefault();
      const next = activeIndex < 0 ? 0 : Math.min(activeIndex + 1, rows.length - 1);
      onRowClick(rows[next]);
      scrollToIndex(next, { align: "auto" });
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      const next = activeIndex <= 0 ? 0 : activeIndex - 1;
      onRowClick(rows[next]);
      scrollToIndex(next, { align: "auto" });
    } else if (event.key === "Home") {
      event.preventDefault();
      onRowClick(rows[0]);
      scrollToIndex(0, { align: "start" });
    } else if (event.key === "End") {
      event.preventDefault();
      onRowClick(rows[rows.length - 1]);
      scrollToIndex(rows.length - 1, { align: "end" });
    } else if (event.key === "Enter" && activeIndex >= 0) {
      event.preventDefault();
      onRowClick(rows[activeIndex]);
    }
  };

  const sortLookup = useMemo(
    () => new Map(resolvedSort.map((s, i) => [s.field, { ...s, index: i }])),
    [resolvedSort],
  );

  const hasRowActions = Boolean(rowActions);
  const gridTemplate = useMemo(
    () =>
      buildGridTemplate(visibleCols, {
        selection: isSelectionEnabled,
        actions: hasRowActions,
        actionsWidth: resolvedRowActionsWidth,
      }),
    [hasRowActions, isSelectionEnabled, resolvedRowActionsWidth, visibleCols],
  );
  // Sticky detail panels and horizontally scrolled rows need a containing block
  // as wide as the columns so row stripes and trailing actions never clip.
  const gridMinWidth = useMemo(
    () =>
      visibleCols.reduce(
        (width, col) => width + (columnWidth(col) ?? col.minWidth ?? 120),
        (isSelectionEnabled ? SELECTION_COLUMN_WIDTH : 0) +
          (hasRowActions ? resolvedRowActionsWidth : 0),
      ),
    [hasRowActions, isSelectionEnabled, resolvedRowActionsWidth, visibleCols],
  );
  const pinnedTotalWidth = useMemo(
    () =>
      calculatePinnedTotalWidth(visibleCols, {
        selectionEnabled: isSelectionEnabled,
        hasRowActions,
        rowActionsWidth: resolvedRowActionsWidth,
      }),
    [hasRowActions, isSelectionEnabled, resolvedRowActionsWidth, visibleCols],
  );
  const stickyPinningEnabled = shouldEnableStickyPinning({
    windowWidth,
    containerWidth: viewportWidth,
    pinnedTotalWidth,
  });

  const columnLayouts = useMemo(
    () => computeColumnLayouts(visibleCols, isSelectionEnabled, stickyPinningEnabled),
    [isSelectionEnabled, stickyPinningEnabled, visibleCols],
  );

  const allSelected =
    isSelectionEnabled && rows.length > 0 && resolvedSelectedIds.length === rows.length;
  const someSelected = isSelectionEnabled && resolvedSelectedIds.length > 0 && !allSelected;
  const columnMenuColumn = columnMenu
    ? (visibleCols.find((column) => column.id === columnMenu.columnId) ?? null)
    : null;
  const columnMenuNextFrozen = columnMenuColumn ? columnMenuColumn.pinned !== "left" : false;
  const columnMenuFreezeDisabled =
    columnMenuColumn && isColumnFreezeDisabled
      ? isColumnFreezeDisabled(columnMenuColumn, columnMenuNextFrozen)
      : false;
  const closeColumnMenu = useCallback(() => setColumnMenu(null), []);

  const showEmpty = !isLoading && rows.length === 0;
  const showLoading = isLoading;

  const mobilePrimaryColumn = useMemo(() => {
    if (!shouldRenderMobileCards) return undefined;
    const byId = new Map<string, ColumnDef<T>>();
    for (const column of visibleCols) byId.set(column.id, column);
    if (mobilePrimaryColumnId) {
      const configured = byId.get(mobilePrimaryColumnId);
      if (configured) return configured;
    }
    for (const id of PREFERRED_MOBILE_PRIMARY_IDS) {
      const preferred = byId.get(id);
      if (preferred) return preferred;
    }
    return visibleCols[0];
  }, [mobilePrimaryColumnId, shouldRenderMobileCards, visibleCols]);

  const mobileDetailPartition = useMemo(
    () =>
      shouldRenderMobileCards
        ? partitionMobileDetailColumns(
            visibleCols,
            mobilePrimaryColumn?.id,
            mobileDetailColumnIds,
          )
        : { initial: [] as ColumnDef<T>[], overflow: [] as ColumnDef<T>[] },
    [mobileDetailColumnIds, mobilePrimaryColumn?.id, shouldRenderMobileCards, visibleCols],
  );

  useOutsideClose(columnMenuRef, closeColumnMenu, { enabled: Boolean(columnMenu) });

  useEffect(() => {
    if (!columnMenu) return;
    const closeOpenColumnMenu = () => closeColumnMenu();
    window.addEventListener("resize", closeOpenColumnMenu, { passive: true });
    window.addEventListener("scroll", closeOpenColumnMenu, { capture: true, passive: true });
    return () => {
      window.removeEventListener("resize", closeOpenColumnMenu);
      window.removeEventListener("scroll", closeOpenColumnMenu, true);
    };
  }, [closeColumnMenu, columnMenu]);

  const handleColumnContextMenu = useCallback(
    (col: ColumnDef<T>, event: ReactMouseEvent<HTMLButtonElement>) => {
      if (!interactionRef.current.onColumnFreezeChange) return;
      event.preventDefault();
      event.stopPropagation();
      const menuWidth = 224;
      const menuHeight = 116;
      setColumnMenu({
        columnId: col.id,
        x: Math.min(event.clientX, Math.max(8, window.innerWidth - menuWidth - 8)),
        y: Math.min(event.clientY, Math.max(8, window.innerHeight - menuHeight - 8)),
      });
    },
    [],
  );

  const hasRowClick = Boolean(onRowClick);
  const frozenHeaderLabel = columnHeaderContextMenuLabels?.frozen ?? t.table_columns_frozen;

  return (
    <div
      data-slot="data-table"
      className={cn(
        "flex min-h-0 flex-col overflow-hidden rounded-lg border border-border/70 bg-card shadow-sm",
        className,
      )}
    >
      <div
        ref={scrollRef}
        className="relative hidden min-h-0 flex-1 overflow-auto overscroll-x-contain [-webkit-overflow-scrolling:touch] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/30 md:block [@media(pointer:coarse)_and_(max-height:500px)]:hidden"
        role="table"
        aria-rowcount={rows.length}
        tabIndex={0}
        onKeyDown={handleKeyDown}
      >
        <DataTableHeader
          columnLayouts={columnLayouts}
          selectionEnabled={isSelectionEnabled}
          stickyPinningEnabled={stickyPinningEnabled}
          allSelected={allSelected}
          someSelected={someSelected}
          gridTemplate={gridTemplate}
          gridMinWidth={gridMinWidth}
          sortLookup={sortLookup}
          sortLength={resolvedSort.length}
          hasColumnFreeze={Boolean(onColumnFreezeChange)}
          hasRowActions={hasRowActions}
          resolvedRowActionsLabel={resolvedRowActionsLabel}
          frozenLabel={frozenHeaderLabel}
          selectAllLabel={t.table_select_all}
          resizeColumnLabel={t.table_resize_column}
          onToggleSelectAll={toggleSelectAll}
          onSortClick={handleSortClick}
          onColumnContextMenu={handleColumnContextMenu}
          onBeginColumnResize={beginColumnResize}
          onKeyboardColumnResize={handleKeyboardColumnResize}
          registerHeaderCell={registerHeaderCell}
        />

        {showLoading ? (
          loadingState ?? <DefaultSkeleton rows={12} height={rowHeight} />
        ) : showEmpty ? (
          <div
            data-slot="data-table-empty"
            className="flex min-h-48 items-center justify-center p-8 text-sm text-muted-foreground"
          >
            {emptyState ?? t.common_no_results}
          </div>
        ) : shouldRenderDesktopRows ? (
          <div style={{ height: totalSize, position: "relative", minWidth: gridMinWidth }}>
            {virtualRows.map((vRow) => {
              const row = rows[vRow.index];
              if (!row) return null;
              const id = rowId(row);
              const isActive = resolvedActiveRowId === id;
              const isSelected = selectedSet.has(id);
              const isOdd = vRow.index % 2 === 1;
              const accent = rowAccent?.(row) ?? null;
              const customRowBackground = rowBackground?.(row) ?? null;
              const detail = renderRowDetail ? renderRowDetail(row) : null;

              const rowElement = (
                <DataTableDesktopRow
                  key={measuredRows ? undefined : id}
                  row={row}
                  id={id}
                  rowIndex={vRow.index}
                  columnLayouts={columnLayouts}
                  gridTemplate={gridTemplate}
                  gridMinWidth={gridMinWidth}
                  rowHeight={rowHeight}
                  top={measuredRows ? undefined : vRow.start}
                  size={measuredRows ? undefined : vRow.size}
                  measuredRows={measuredRows}
                  rowsGrowWithContent={doesGrowWithContent}
                  isActive={isActive}
                  isSelected={isSelected}
                  isOdd={isOdd}
                  disableRowHover={isRowHoverDisabled}
                  selectionEnabled={isSelectionEnabled}
                  stickyPinningEnabled={stickyPinningEnabled}
                  accent={accent}
                  customRowBackground={customRowBackground}
                  rowActions={rowActions}
                  rowActionsAlwaysVisible={isRowActionsAlwaysVisible}
                  rowActionsWidth={resolvedRowActionsWidth}
                  hasRowClick={hasRowClick}
                  onRowClick={handleRowClick}
                  onRowDoubleClick={handleRowDoubleClick}
                  onToggleSelection={toggleSelection}
                  selectRowLabel={t.table_select_row}
                  translations={t}
                />
              );

              if (!measuredRows) return rowElement;
              return (
                <div
                  key={id}
                  data-index={vRow.index}
                  ref={measureElement}
                  className="absolute inset-x-0"
                  style={{ top: vRow.start }}
                >
                  {rowElement}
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
        ) : null}
      </div>
      <div
        data-slot="data-table-mobile-list"
        className="min-h-0 flex-1 overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] bg-muted/20 p-2 md:hidden [@media(pointer:coarse)_and_(max-height:500px)]:block"
      >
        {!shouldRenderMobileCards ? null : showLoading ? (
          <div className="space-y-2" aria-label={t.common_loading}>
            {MOBILE_LOADING_SKELETON_KEYS.map((skeletonKey) => (
              <div
                key={skeletonKey}
                className="h-32 animate-pulse rounded-xl border border-border/60 bg-card"
              />
            ))}
          </div>
        ) : showEmpty ? (
          <div
            data-slot="data-table-empty"
            className="flex min-h-48 items-center justify-center rounded-xl border border-dashed border-border bg-card p-6 text-center text-sm text-muted-foreground"
          >
            {emptyState ?? t.common_no_results}
          </div>
        ) : (
          <ul className="m-0 list-none space-y-2 p-0">
            {rows.map((row, index) => {
              const id = rowId(row);
              const detail = renderRowDetail ? renderRowDetail(row) : null;
              return (
                <DataTableMobileCard
                  key={id}
                  row={row}
                  id={id}
                  index={index}
                  primaryColumn={mobilePrimaryColumn}
                  initialDetails={mobileDetailPartition.initial}
                  overflowDetails={mobileDetailPartition.overflow}
                  isActive={resolvedActiveRowId === id}
                  isSelected={selectedSet.has(id)}
                  isExpanded={expandedMobileCardSet.has(id)}
                  selectionEnabled={isSelectionEnabled}
                  accent={rowAccent?.(row) ?? null}
                  customRowBackground={rowBackground?.(row) ?? null}
                  rowActions={rowActions}
                  detail={detail}
                  hasRowClick={hasRowClick}
                  onRowClick={handleRowClick}
                  onRowDoubleClick={handleRowDoubleClick}
                  onToggleSelection={toggleSelection}
                  onToggleExpand={toggleMobileCardExpanded}
                  translations={t}
                />
              );
            })}
          </ul>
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
      {footer ? (
        <div className="shrink-0 border-t border-border/60 bg-muted/15 px-3 py-2 text-xs text-muted-foreground sm:py-1.5">
          {footer}
        </div>
      ) : null}
    </div>
  );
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
    const detailById = new Map<string, ColumnDef<T>>();
    for (const column of details) {
      detailById.set(column.id, column);
    }
    const initial: ColumnDef<T>[] = [];
    for (const id of mobileDetailColumnIds) {
      const col = detailById.get(id);
      if (col) initial.push(col);
    }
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
