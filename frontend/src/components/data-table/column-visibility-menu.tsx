import { Check, ChevronDown, Columns3, Pin, PinOff, RotateCcw, Search } from "lucide-react";
import { memo, useCallback, useMemo, useRef, useState, type RefObject } from "react";

import { Button } from "@/components/ui/button";
import { FloatingLayer } from "@/components/ui/floating-layer";
import { Input } from "@/components/ui/input";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import type { ColumnDef } from "./types";
import { useIsMobileCardView } from "./use-mobile-card-view";
import { useOutsideClose } from "./use-outside-close";
import { fixedDropdownStyle, useFixedDropdownPosition } from "./use-fixed-dropdown-position";

const EMPTY_STRING_ARRAY: readonly string[] = [];
const EMPTY_GROUP_LABELS: Record<string, string> = {};

export type ColumnVisibilityMenuProps<T> = {
  columns: readonly ColumnDef<T>[];
  hiddenColumns: readonly string[];
  onChange: (hidden: string[]) => void;
  defaultHidden?: readonly string[];
  frozenColumns?: readonly string[];
  onFrozenColumnsChange?: (frozen: string[]) => void;
  defaultFrozen?: readonly string[];
  maxFrozenColumns?: number;
  groupLabels?: Record<string, string>;
  buttonLabel?: string;
  searchPlaceholder?: string;
  resetLabel?: string;
  showAllLabel?: string;
  hideAllLabel?: string;
  noMatchLabel?: string;
  requiredNoteLabel?: string;
  freezeLabel?: string;
  unfreezeLabel?: string;
  frozenNoteLabel?: string;
  freezeUnavailable?: boolean;
  freezeUnavailableLabel?: string;
  className?: string;
};

type PanelLabels = {
  searchPlaceholder: string;
  resetLabel: string;
  showAllLabel: string;
  hideAllLabel: string;
  noMatchLabel: string;
  requiredNoteLabel: string;
  freezeLabel: string;
  unfreezeLabel: string;
  frozenNoteLabel: string;
  freezeUnavailableLabel: string;
  unknownValueLabel: string;
};

type ColumnVisibilityMenuPanelProps<T> = {
  anchorRef: RefObject<HTMLDivElement | null>;
  columns: readonly ColumnDef<T>[];
  hiddenColumns: readonly string[];
  hiddenSet: ReadonlySet<string>;
  onChange: (hidden: string[]) => void;
  defaultHidden: readonly string[];
  frozenColumns: readonly string[];
  frozenSet: ReadonlySet<string>;
  onFrozenColumnsChange?: (frozen: string[]) => void;
  defaultFrozen: readonly string[];
  maxFrozenColumns: number;
  groupLabels: Record<string, string>;
  isFreezeUnavailable: boolean;
  labels: PanelLabels;
  onClose: () => void;
};

function ColumnVisibilityMenuPanel<T>({
  anchorRef,
  columns,
  hiddenColumns,
  hiddenSet,
  onChange,
  defaultHidden,
  frozenColumns,
  frozenSet,
  onFrozenColumnsChange,
  defaultFrozen,
  maxFrozenColumns,
  groupLabels,
  isFreezeUnavailable,
  labels,
  onClose,
}: ColumnVisibilityMenuPanelProps<T>) {
  const [search, setSearch] = useState("");
  const panelRef = useRef<HTMLDivElement | null>(null);
  const panelPosition = useFixedDropdownPosition(anchorRef, panelRef, true, "end");
  useOutsideClose(anchorRef, onClose, { enabled: true, panelRef });

  const requiredColumnIds = useMemo(() => {
    const ids = new Set<string>();
    for (const column of columns) {
      if (column.required) ids.add(column.id);
    }
    return ids;
  }, [columns]);

  const grouped = useMemo(() => {
    const query = search.trim().toLowerCase();
    const groups = new Map<string, ColumnDef<T>[]>();
    for (const col of columns) {
      if (
        query &&
        !col.label.toLowerCase().includes(query) &&
        !col.id.toLowerCase().includes(query)
      ) {
        continue;
      }
      const key = col.group ?? "";
      const list = groups.get(key);
      if (list) list.push(col);
      else groups.set(key, [col]);
    }
    return Array.from(groups.entries());
  }, [columns, search]);

  const toggle = (col: ColumnDef<T>) => {
    if (col.required) return;
    const isHidden = hiddenSet.has(col.id);
    const next = isHidden
      ? hiddenColumns.filter((id) => id !== col.id)
      : [...hiddenColumns, col.id];
    onChange(next);
    if (!isHidden && frozenSet.has(col.id)) {
      onFrozenColumnsChange?.(frozenColumns.filter((id) => id !== col.id));
    }
  };

  const toggleFrozen = (col: ColumnDef<T>) => {
    if (!onFrozenColumnsChange || isFreezeUnavailable) return;
    if (frozenSet.has(col.id)) {
      onFrozenColumnsChange(frozenColumns.filter((id) => id !== col.id));
      return;
    }
    if (frozenColumns.length >= maxFrozenColumns) return;
    onFrozenColumnsChange([...frozenColumns, col.id]);
  };

  const showAll = () => {
    onChange(hiddenColumns.filter((id) => requiredColumnIds.has(id)));
  };

  const hideAll = () => {
    const nextHidden: string[] = [];
    for (const column of columns) {
      if (!column.required) {
        nextHidden.push(column.id);
      }
    }
    onChange(nextHidden);
    if (onFrozenColumnsChange) {
      onFrozenColumnsChange(frozenColumns.filter((id) => requiredColumnIds.has(id)));
    }
  };

  const resetToDefault = () => {
    onChange(defaultHidden.slice());
    onFrozenColumnsChange?.(defaultFrozen.slice());
  };

  return (
    <FloatingLayer>
      <div
        ref={panelRef}
        role="menu"
        className="animate-menu-in fixed z-[110] flex w-80 max-w-[calc(100vw-1rem)] flex-col rounded-lg border border-border bg-popover text-popover-foreground shadow-xl"
        style={fixedDropdownStyle(panelPosition)}
      >
        <div className="flex items-center gap-2 border-b border-border p-2">
          <Search className="size-3.5 shrink-0 text-muted-foreground" />
          <Input
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder={labels.searchPlaceholder}
            className="h-9 border-0 px-0 text-base shadow-none focus-visible:ring-0 lg:text-xs pointer-coarse:h-10 pointer-coarse:text-base lg:pointer-fine:h-7"
          />
        </div>
        {onFrozenColumnsChange && isFreezeUnavailable ? (
          <div
            data-slot="column-freeze-unavailable-note"
            className="border-b border-border/70 bg-muted/40 px-2.5 py-1.5 text-[11px] leading-4 text-muted-foreground"
          >
            {labels.freezeUnavailableLabel}
          </div>
        ) : null}
        <div className="max-h-80 overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] p-1">
          {grouped.length === 0 ? (
            <div className="px-3 py-4 text-center text-xs text-muted-foreground">
              {labels.noMatchLabel}
            </div>
          ) : (
            grouped.map(([groupKey, cols]) => (
              <div key={groupKey || "default"} className="mb-2 last:mb-0">
                {groupKey ? (
                  <div className="px-2 py-1 text-[10px] font-semibold text-muted-foreground">
                    {groupLabels[groupKey] ?? labels.unknownValueLabel}
                  </div>
                ) : null}
                {cols.map((col) => {
                  const isHidden = hiddenSet.has(col.id);
                  const isVisible = !isHidden;
                  const isFrozen = frozenSet.has(col.id);
                  const freezeDisabled =
                    !onFrozenColumnsChange ||
                    isFreezeUnavailable ||
                    (isHidden && !isFrozen) ||
                    (!isFrozen && frozenColumns.length >= maxFrozenColumns);
                  const freezeTitle = isFreezeUnavailable
                    ? `${labels.freezeLabel} ${col.label} (${labels.freezeUnavailableLabel})`
                    : isFrozen
                      ? `${labels.unfreezeLabel} ${col.label}`
                      : `${labels.freezeLabel} ${col.label}`;
                  return (
                    <div
                      key={col.id}
                      className={cn(
                        "flex w-full items-center gap-2 rounded-md px-2 py-1 text-left text-xs transition-colors lg:pointer-fine:py-1.5",
                        "hover:bg-muted focus-within:bg-muted",
                      )}
                    >
                      <button
                        type="button"
                        role="menuitemcheckbox"
                        aria-checked={isVisible}
                        disabled={col.required}
                        onClick={() => toggle(col)}
                        className={cn(
                          "flex min-h-9 min-w-0 flex-1 items-center gap-2 text-left focus-visible:outline-none pointer-coarse:min-h-11 lg:pointer-fine:min-h-0",
                          col.required && "cursor-not-allowed opacity-60",
                        )}
                      >
                        <span
                          className={cn(
                            "flex size-4 shrink-0 items-center justify-center rounded border border-border",
                            isVisible && "border-primary bg-primary text-primary-foreground",
                          )}
                        >
                          {isVisible ? <Check className="size-3" /> : null}
                        </span>
                        <span className="min-w-0 flex-1 truncate">{col.label}</span>
                        {col.required ? (
                          <span className="text-[10px] text-muted-foreground">
                            {labels.requiredNoteLabel}
                          </span>
                        ) : null}
                        {isFrozen && !isFreezeUnavailable ? (
                          <span className="text-[10px] text-muted-foreground">
                            {labels.frozenNoteLabel}
                          </span>
                        ) : null}
                      </button>
                      {onFrozenColumnsChange ? (
                        <button
                          type="button"
                          aria-label={freezeTitle}
                          title={freezeTitle}
                          disabled={freezeDisabled}
                          onClick={() => toggleFrozen(col)}
                          className={cn(
                            "inline-flex min-h-9 min-w-9 shrink-0 items-center justify-center rounded-md text-muted-foreground pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:size-6 lg:pointer-fine:min-h-0 lg:pointer-fine:min-w-0",
                            "hover:bg-background hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/40",
                            isFrozen && !isFreezeUnavailable && "bg-primary/10 text-primary",
                            freezeDisabled && "pointer-events-none opacity-40",
                          )}
                        >
                          {isFrozen ? (
                            <PinOff className="size-4 lg:pointer-fine:size-3.5" />
                          ) : (
                            <Pin className="size-4 lg:pointer-fine:size-3.5" />
                          )}
                        </button>
                      ) : null}
                    </div>
                  );
                })}
              </div>
            ))
          )}
        </div>
        <div className="flex flex-wrap items-center justify-between gap-1 border-t border-border p-1.5">
          <Button
            type="button"
            variant="ghost"
            size="xs"
            className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0"
            onClick={resetToDefault}
            title={labels.resetLabel}
          >
            <RotateCcw className="size-3" />
            <span>{labels.resetLabel}</span>
          </Button>
          <div className="flex flex-wrap gap-1">
            <Button
              type="button"
              variant="ghost"
              size="xs"
              className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0"
              onClick={showAll}
            >
              {labels.showAllLabel}
            </Button>
            <Button
              type="button"
              variant="ghost"
              size="xs"
              className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0"
              onClick={hideAll}
            >
              {labels.hideAllLabel}
            </Button>
          </div>
        </div>
      </div>
    </FloatingLayer>
  );
}

function ColumnVisibilityMenuInner<T>({
  columns,
  hiddenColumns,
  onChange,
  defaultHidden,
  frozenColumns,
  onFrozenColumnsChange,
  defaultFrozen,
  maxFrozenColumns,
  groupLabels,
  buttonLabel,
  searchPlaceholder,
  resetLabel,
  showAllLabel,
  hideAllLabel,
  noMatchLabel,
  requiredNoteLabel,
  freezeLabel,
  unfreezeLabel,
  frozenNoteLabel,
  freezeUnavailable,
  freezeUnavailableLabel,
  className,
}: ColumnVisibilityMenuProps<T>) {
  const { lang, t } = useLang();
  const isMobileCardView = useIsMobileCardView();
  const resolvedDefaultHidden = defaultHidden ?? EMPTY_STRING_ARRAY;
  const resolvedFrozenColumns = frozenColumns ?? EMPTY_STRING_ARRAY;
  const resolvedDefaultFrozen = defaultFrozen ?? EMPTY_STRING_ARRAY;
  const resolvedMaxFrozenColumns = maxFrozenColumns ?? 4;
  const resolvedGroupLabels = groupLabels ?? EMPTY_GROUP_LABELS;
  const isFreezeUnavailable = freezeUnavailable ?? isMobileCardView;
  const resolvedButtonLabel = buttonLabel ?? t.table_columns;

  const [open, setOpen] = useState(false);
  const menuRef = useRef<HTMLDivElement | null>(null);
  const closeMenu = useCallback(() => setOpen(false), []);

  const hiddenSet = useMemo(() => new Set(hiddenColumns), [hiddenColumns]);
  const frozenSet = useMemo(() => new Set(resolvedFrozenColumns), [resolvedFrozenColumns]);

  const { totalVisible, totalFrozen } = useMemo(() => {
    let visible = 0;
    let frozen = 0;
    for (const column of columns) {
      if (!hiddenSet.has(column.id)) visible += 1;
      if (frozenSet.has(column.id)) frozen += 1;
    }
    return { totalVisible: visible, totalFrozen: frozen };
  }, [columns, frozenSet, hiddenSet]);

  const totalCols = columns.length;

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
        <Columns3 className="size-3.5" />
        <span>
          {resolvedButtonLabel}{" "}
          <span className="tabular-nums text-muted-foreground">
            ({totalVisible} / {totalCols})
          </span>
        </span>
        {onFrozenColumnsChange && !isFreezeUnavailable ? (
          <span className="inline-flex items-center gap-0.5 text-muted-foreground">
            <Pin className="size-3" />
            <span className="tabular-nums">{totalFrozen}</span>
          </span>
        ) : null}
        <ChevronDown className="size-3.5 text-muted-foreground" />
      </Button>
      {open ? (
        <ColumnVisibilityMenuPanel
          anchorRef={menuRef}
          columns={columns}
          hiddenColumns={hiddenColumns}
          hiddenSet={hiddenSet}
          onChange={onChange}
          defaultHidden={resolvedDefaultHidden}
          frozenColumns={resolvedFrozenColumns}
          frozenSet={frozenSet}
          onFrozenColumnsChange={onFrozenColumnsChange}
          defaultFrozen={resolvedDefaultFrozen}
          maxFrozenColumns={resolvedMaxFrozenColumns}
          groupLabels={resolvedGroupLabels}
          isFreezeUnavailable={isFreezeUnavailable}
          labels={{
            searchPlaceholder: searchPlaceholder ?? t.table_columns_search,
            resetLabel: resetLabel ?? t.common_reset,
            showAllLabel: showAllLabel ?? t.table_columns_show_all,
            hideAllLabel: hideAllLabel ?? t.table_columns_hide_all,
            noMatchLabel: noMatchLabel ?? t.common_no_results,
            requiredNoteLabel: requiredNoteLabel ?? t.table_columns_required,
            freezeLabel: freezeLabel ?? t.table_columns_freeze,
            unfreezeLabel: unfreezeLabel ?? t.table_columns_unfreeze,
            frozenNoteLabel: frozenNoteLabel ?? t.table_columns_frozen,
            freezeUnavailableLabel:
              freezeUnavailableLabel ??
              (lang === "de"
                ? "Fixieren nur in Tabellenansicht"
                : "Закрепление доступно в табличном виде"),
            unknownValueLabel: t.common_unknown_value,
          }}
          onClose={closeMenu}
        />
      ) : null}
    </div>
  );
}

export const ColumnVisibilityMenu = memo(
  ColumnVisibilityMenuInner,
) as typeof ColumnVisibilityMenuInner;
