import {
  ArrowDown,
  ArrowUp,
  Check,
  ChevronDown,
  ChevronUp,
  ChevronsUpDown,
  Pin,
  PinOff,
} from "lucide-react";
import {
  memo,
  useMemo,
  type ChangeEvent,
  type CSSProperties,
  type KeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  type ReactNode,
  type RefObject,
} from "react";

import { useLang, type Translations } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import {
  columnAlign,
  type ComputedColumnLayout,
} from "./data-table-layout";
import type { ColumnDef, SortStack } from "./types";

export type DataTableRowStyle = CSSProperties & {
  "--dt-row-bg": string;
  "--dt-row-hover-bg": string;
};

export type ColumnHeaderContextMenuLabels = {
  column?: string;
  freeze?: string;
  unfreeze?: string;
  frozen?: string;
  freezeLimitReached?: string;
};

const ROW_TONE_SELECTED: DataTableRowStyle = {
  "--dt-row-bg":
    "var(--table-row-selected, color-mix(in oklch, var(--primary) 8%, var(--card)))",
  "--dt-row-hover-bg":
    "var(--table-row-hover, color-mix(in oklch, var(--primary) 14%, var(--card)))",
};

const ROW_TONE_ACTIVE: DataTableRowStyle = {
  "--dt-row-bg":
    "var(--table-row-active, color-mix(in oklch, var(--muted) 72%, var(--card)))",
  "--dt-row-hover-bg":
    "var(--table-row-hover, color-mix(in oklch, var(--primary) 7%, color-mix(in oklch, var(--muted) 84%, var(--card))))",
};

const ROW_TONE_ODD: DataTableRowStyle = {
  "--dt-row-bg":
    "var(--table-row-alternate, color-mix(in oklch, var(--muted) 55%, var(--card)))",
  "--dt-row-hover-bg":
    "var(--table-row-hover, color-mix(in oklch, var(--primary) 5%, color-mix(in oklch, var(--muted) 78%, var(--card))))",
};

const ROW_TONE_EVEN: DataTableRowStyle = {
  "--dt-row-bg": "var(--card)",
  "--dt-row-hover-bg":
    "var(--table-row-hover, color-mix(in oklch, var(--primary) 5%, color-mix(in oklch, var(--muted) 68%, var(--card))))",
};

function resolveRowToneStyle(opts: {
  isActive: boolean;
  isOdd: boolean;
  isSelected: boolean;
  disableRowHover: boolean;
  customRowBackground: string | null;
}): DataTableRowStyle {
  if (opts.customRowBackground) {
    return {
      "--dt-row-bg": opts.customRowBackground,
      "--dt-row-hover-bg": opts.customRowBackground,
    };
  }
  const base = opts.isSelected
    ? ROW_TONE_SELECTED
    : opts.isActive
      ? ROW_TONE_ACTIVE
      : opts.isOdd
        ? ROW_TONE_ODD
        : ROW_TONE_EVEN;
  if (!opts.disableRowHover) return base;
  return {
    "--dt-row-bg": base["--dt-row-bg"],
    "--dt-row-hover-bg": base["--dt-row-bg"],
  };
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

type SelectCheckboxProps = {
  checked: boolean;
  indeterminate?: boolean;
  onChange: (event: ChangeEvent<HTMLInputElement>) => void;
  ariaLabel: string;
};

export const SelectCheckbox = memo(function SelectCheckbox({
  checked,
  indeterminate,
  onChange,
  ariaLabel,
}: SelectCheckboxProps) {
  const isIndeterminate = indeterminate ?? false;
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
          if (el) el.indeterminate = isIndeterminate;
        }}
        onChange={onChange}
        onClick={(e) => e.stopPropagation()}
        className="size-3.5 cursor-pointer rounded border-border text-primary focus-visible:ring-2 focus-visible:ring-ring/50"
      />
    </label>
  );
});

type SortLookupEntry = SortStack[number] & { index: number };

type DataTableHeaderProps<T> = {
  columnLayouts: readonly ComputedColumnLayout<T>[];
  selectionEnabled: boolean;
  stickyPinningEnabled: boolean;
  allSelected: boolean;
  someSelected: boolean;
  gridTemplate: string;
  gridMinWidth: number;
  sortLookup: ReadonlyMap<string, SortLookupEntry>;
  sortLength: number;
  hasColumnFreeze: boolean;
  hasRowActions: boolean;
  resolvedRowActionsLabel: ReactNode;
  frozenLabel: string;
  selectAllLabel: string;
  resizeColumnLabel: string;
  onToggleSelectAll: () => void;
  onSortClick: (col: ColumnDef<T>, event: ReactMouseEvent<HTMLButtonElement>) => void;
  onColumnContextMenu: (col: ColumnDef<T>, event: ReactMouseEvent<HTMLButtonElement>) => void;
  onBeginColumnResize: (columnId: string, event: ReactMouseEvent<HTMLSpanElement>) => void;
  onKeyboardColumnResize: (columnId: string, deltaPx: number) => void;
  registerHeaderCell: (columnId: string, el: HTMLElement | null) => void;
};

function DataTableHeaderInner<T>({
  columnLayouts,
  selectionEnabled,
  stickyPinningEnabled,
  allSelected,
  someSelected,
  gridTemplate,
  gridMinWidth,
  sortLookup,
  sortLength,
  hasColumnFreeze,
  hasRowActions,
  resolvedRowActionsLabel,
  frozenLabel,
  selectAllLabel,
  resizeColumnLabel,
  onToggleSelectAll,
  onSortClick,
  onColumnContextMenu,
  onBeginColumnResize,
  onKeyboardColumnResize,
  registerHeaderCell,
}: DataTableHeaderProps<T>) {
  return (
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
            onChange={onToggleSelectAll}
            ariaLabel={selectAllLabel}
          />
        </div>
      ) : null}
      {columnLayouts.map((layout) => {
        const { col, effectivePinned, isPinned, pinClassName, pinStyle, align, isActionsColumn } =
          layout;
        const sortState = sortLookup.get(col.id);
        return (
          <button
            key={col.id}
            ref={(el) => registerHeaderCell(col.id, el)}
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
            onClick={(e) => onSortClick(col, e)}
            onContextMenu={(e) => onColumnContextMenu(col, e)}
            className={cn(
              "data-table-header-cell relative flex h-full items-center gap-1 border-b border-border/40 bg-card px-2 text-left pointer-coarse:min-h-11 lg:pointer-fine:min-h-0",
              align === "right" && "justify-end text-right",
              col.sortable && "cursor-pointer hover:bg-muted/65",
              pinClassName,
              isPinned &&
                "bg-card shadow-[1px_0_0_color-mix(in_oklch,var(--border)_70%,transparent)]",
            )}
            style={pinStyle}
            aria-disabled={!col.sortable}
            aria-haspopup={hasColumnFreeze ? "menu" : undefined}
            aria-label={isActionsColumn ? col.label : undefined}
            disabled={!col.sortable && !hasColumnFreeze}
          >
            <span className={cn("truncate", isActionsColumn && "sr-only")}>{col.label}</span>
            {isPinned ? (
              <span
                title={frozenLabel}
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
                  {sortLength > 1 ? (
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
              tabIndex={0}
              aria-orientation="vertical"
              aria-label={resizeColumnLabel}
              onMouseDown={(e) => onBeginColumnResize(col.id, e)}
              onClick={(e) => e.stopPropagation()}
              onKeyDown={(e) => {
                e.stopPropagation();
                if (e.key === "ArrowLeft") {
                  e.preventDefault();
                  onKeyboardColumnResize(col.id, -16);
                } else if (e.key === "ArrowRight") {
                  e.preventDefault();
                  onKeyboardColumnResize(col.id, 16);
                }
              }}
              onContextMenu={(e) => e.stopPropagation()}
              className="absolute right-0 top-0 z-10 h-full w-1 cursor-col-resize select-none bg-transparent transition-colors hover:bg-primary/40 focus-visible:bg-primary/60 focus-visible:outline-none active:bg-primary/60"
            />
          </button>
        );
      })}
      {hasRowActions ? (
        <div
          role="columnheader"
          data-column-id="__actions"
          className={cn(
            "flex h-full items-center justify-end border-l border-b border-border/50 bg-card px-2 text-right",
            stickyPinningEnabled &&
              "sticky right-0 z-30 shadow-[-1px_0_0_color-mix(in_oklch,var(--border)_70%,transparent)]",
          )}
          style={{ gridColumn: `${columnLayouts.length + (selectionEnabled ? 2 : 1)}` }}
        >
          <span className="sr-only">{resolvedRowActionsLabel}</span>
        </div>
      ) : null}
    </div>
  );
}

export const DataTableHeader = memo(DataTableHeaderInner) as typeof DataTableHeaderInner;

type DataTableDesktopRowProps<T> = {
  row: T;
  id: string;
  rowIndex: number;
  columnLayouts: readonly ComputedColumnLayout<T>[];
  gridTemplate: string;
  gridMinWidth: number;
  rowHeight: number;
  top?: number;
  size?: number;
  measuredRows: boolean;
  rowsGrowWithContent: boolean;
  isActive: boolean;
  isSelected: boolean;
  isOdd: boolean;
  disableRowHover: boolean;
  selectionEnabled: boolean;
  stickyPinningEnabled: boolean;
  accent: string | null;
  customRowBackground: string | null;
  rowActions?: (row: T) => ReactNode;
  rowActionsAlwaysVisible: boolean;
  rowActionsWidth: number;
  hasRowClick: boolean;
  onRowClick: (row: T) => void;
  onRowDoubleClick: (row: T) => void;
  onToggleSelection: (id: string, event: { stopPropagation: () => void }) => void;
  selectRowLabel: string;
  translations: Translations;
};

function DataTableDesktopRowInner<T>({
  row,
  id,
  rowIndex,
  columnLayouts,
  gridTemplate,
  gridMinWidth,
  rowHeight,
  top,
  size,
  measuredRows,
  rowsGrowWithContent,
  isActive,
  isSelected,
  isOdd,
  disableRowHover,
  selectionEnabled,
  stickyPinningEnabled,
  accent,
  customRowBackground,
  rowActions,
  rowActionsAlwaysVisible,
  rowActionsWidth,
  hasRowClick,
  onRowClick,
  onRowDoubleClick,
  onToggleSelection,
  selectRowLabel,
  translations,
}: DataTableDesktopRowProps<T>) {
  const effectiveRowTone = resolveRowToneStyle({
    isActive,
    isOdd,
    isSelected,
    disableRowHover,
    customRowBackground,
  });

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (!hasRowClick || (event.key !== "Enter" && event.key !== " ")) return;
    event.preventDefault();
    onRowClick(row);
  };

  return (
    <div
      role="row"
      aria-rowindex={rowIndex + 2}
      aria-selected={isActive}
      data-state={isSelected ? "selected" : undefined}
      data-row-hover={disableRowHover ? "disabled" : undefined}
      onClick={() => onRowClick(row)}
      onDoubleClick={() => onRowDoubleClick(row)}
      onKeyDown={handleKeyDown}
      tabIndex={hasRowClick ? -1 : undefined}
      className={cn(
        "data-table-row group/row grid cursor-pointer items-center border-b border-border/30 transition-[background-color,box-shadow]",
        measuredRows ? "relative" : "absolute inset-x-0",
      )}
      style={{
        ...(measuredRows
          ? rowsGrowWithContent
            ? { minHeight: rowHeight }
            : { height: rowHeight }
          : { top, height: size }),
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
            onChange={(e) => onToggleSelection(id, e)}
            ariaLabel={selectRowLabel}
          />
        </div>
      ) : null}
      {columnLayouts.map((layout) => {
        const { col, effectivePinned, isPinned, pinClassName, pinStyle, align } = layout;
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
              pinClassName,
              isPinned &&
                "z-20 shadow-[1px_0_0_color-mix(in_oklch,var(--border)_65%,transparent)]",
            )}
            style={pinStyle}
          >
            <div
              className={cn(
                "w-full",
                col.cellClassName ?? "truncate",
                align === "right" && "text-right font-mono tabular-nums",
              )}
            >
              {col.render ? col.render(row) : defaultRender(col.accessor(row), translations)}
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
            gridColumn: `${columnLayouts.length + (selectionEnabled ? 2 : 1)}`,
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
}

export const DataTableDesktopRow = memo(
  DataTableDesktopRowInner,
) as typeof DataTableDesktopRowInner;

type DataTableMobileCardProps<T> = {
  row: T;
  id: string;
  index: number;
  primaryColumn: ColumnDef<T> | undefined;
  initialDetails: readonly ColumnDef<T>[];
  overflowDetails: readonly ColumnDef<T>[];
  isActive: boolean;
  isSelected: boolean;
  isExpanded: boolean;
  selectionEnabled: boolean;
  accent: string | null;
  customRowBackground: string | null;
  rowActions?: (row: T) => ReactNode;
  detail: ReactNode | null;
  hasRowClick: boolean;
  onRowClick: (row: T) => void;
  onRowDoubleClick: (row: T) => void;
  onToggleSelection: (id: string, event: { stopPropagation: () => void }) => void;
  onToggleExpand: (id: string) => void;
  translations: Translations;
};

function DataTableMobileCardInner<T>({
  row,
  id,
  index,
  primaryColumn,
  initialDetails,
  overflowDetails,
  isActive,
  isSelected,
  isExpanded,
  selectionEnabled,
  accent,
  customRowBackground,
  rowActions,
  detail,
  hasRowClick,
  onRowClick,
  onRowDoubleClick,
  onToggleSelection,
  onToggleExpand,
  translations,
}: DataTableMobileCardProps<T>) {
  const renderedMobileDetails = useMemo(
    () => (isExpanded ? [...initialDetails, ...overflowDetails] : initialDetails),
    [initialDetails, isExpanded, overflowDetails],
  );

  return (
    <li
      aria-current={isActive ? "true" : undefined}
      data-state={isSelected ? "selected" : undefined}
      className="list-none [content-visibility:auto] [contain-intrinsic-size:auto_180px]"
    >
      <div
        tabIndex={hasRowClick ? 0 : undefined}
        onClick={() => onRowClick(row)}
        onDoubleClick={() => onRowDoubleClick(row)}
        onKeyDown={(event) => {
          if (!hasRowClick || (event.key !== "Enter" && event.key !== " ")) return;
          event.preventDefault();
          onRowClick(row);
        }}
        className={cn(
          "relative overflow-hidden rounded-xl border border-border/70 bg-card p-3 shadow-xs transition-colors",
          hasRowClick && "cursor-pointer active:bg-muted/45",
          isActive && "border-primary/50 bg-primary/[0.025] ring-1 ring-primary/15",
          isSelected && "bg-primary/[0.045]",
        )}
        style={customRowBackground ? { backgroundColor: customRowBackground } : undefined}
      >
        {accent ? (
          <span
            aria-hidden="true"
            className={cn("absolute inset-y-0 left-0 w-0.5", accent)}
          />
        ) : null}
        <div className="flex min-w-0 items-start gap-2.5">
          {selectionEnabled ? (
            <div className="-m-1.5 shrink-0" onClick={(event) => event.stopPropagation()}>
              <SelectCheckbox
                checked={isSelected}
                onChange={(event) => onToggleSelection(id, event)}
                ariaLabel={translations.table_select_row}
              />
            </div>
          ) : null}
          <div className="min-w-0 flex-1">
            {primaryColumn ? (
              <div>
                <p className="mb-1 text-[10px] font-medium text-muted-foreground">
                  {primaryColumn.label}
                </p>
                <div className="min-w-0 text-sm font-semibold text-foreground [&_.truncate]:whitespace-normal">
                  {primaryColumn.render
                    ? primaryColumn.render(row)
                    : defaultRender(primaryColumn.accessor(row), translations)}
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
                <dd
                  className={cn(
                    // A badge wraps inside the narrow card column instead of
                    // being clipped on both sides (QA 2026-10-11 B-21).
                    "mt-0.5 min-w-0 break-words text-xs text-foreground [&_.flex]:flex-wrap [&_.truncate]:whitespace-normal [&_[data-slot=badge]]:h-auto [&_[data-slot=badge]]:min-h-5 [&_[data-slot=badge]]:max-w-full [&_[data-slot=badge]]:justify-start [&_[data-slot=badge]]:whitespace-normal [&_[data-slot=badge]]:break-words [&_[data-slot=badge]]:text-left",
                    columnAlign(column) === "right" && "font-mono tabular-nums",
                  )}
                >
                  {column.render
                    ? column.render(row)
                    : defaultRender(column.accessor(row), translations)}
                </dd>
              </div>
            ))}
          </dl>
        ) : null}
        {overflowDetails.length > 0 ? (
          <div className="mt-2.5">
            <button
              type="button"
              data-slot="data-table-card-expand"
              aria-expanded={isExpanded}
              onClick={(event) => {
                event.stopPropagation();
                onToggleExpand(id);
              }}
              onKeyDown={(event) => {
                if (event.key === "Enter" || event.key === " ") {
                  event.stopPropagation();
                }
              }}
              className="inline-flex min-h-10 w-full items-center justify-center gap-1.5 rounded-lg border border-border/70 bg-muted/40 px-3 py-1.5 text-xs font-medium text-foreground transition-colors hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/40 pointer-coarse:min-h-11"
            >
              {isExpanded ? (
                <>
                  <span>{translations.common_dismiss}</span>
                  <ChevronUp className="size-3.5 text-muted-foreground" aria-hidden="true" />
                </>
              ) : (
                <>
                  <span className="tabular-nums">+{overflowDetails.length}</span>
                  <span>{translations.table_columns_show_all}</span>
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
        {detail ? (
          <div
            className="mt-3 border-t border-border/60 pt-2.5"
            onClick={(event) => event.stopPropagation()}
            onKeyDown={(event) => event.stopPropagation()}
          >
            {detail}
          </div>
        ) : null}
      </div>
    </li>
  );
}

export const DataTableMobileCard = memo(
  DataTableMobileCardInner,
) as typeof DataTableMobileCardInner;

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

export function ColumnHeaderContextMenu<T>({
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

const SKELETON_BAR_WIDTHS = [
  ["w-24", "w-40", "w-16", "w-24"],
  ["w-32", "w-28", "w-20", "w-16"],
  ["w-20", "w-44", "w-14", "w-28"],
] as const;

export const DefaultSkeleton = memo(function DefaultSkeleton({
  rows,
  height,
}: {
  rows: number;
  height: number;
}) {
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
});
