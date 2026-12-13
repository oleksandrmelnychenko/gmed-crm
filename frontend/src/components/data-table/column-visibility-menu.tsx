import { Check, ChevronDown, Columns3, Pin, PinOff, RotateCcw, Search } from "lucide-react";
import { useMemo, useRef, useState } from "react";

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

export function ColumnVisibilityMenu<T>({
  columns,
  hiddenColumns,
  onChange,
  defaultHidden = EMPTY_STRING_ARRAY,
  frozenColumns = EMPTY_STRING_ARRAY,
  onFrozenColumnsChange,
  defaultFrozen = EMPTY_STRING_ARRAY,
  maxFrozenColumns = 4,
  groupLabels = EMPTY_GROUP_LABELS,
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
  const isFreezeUnavailable = freezeUnavailable ?? isMobileCardView;
  const resolvedButtonLabel = buttonLabel ?? t.table_columns;
  const resolvedSearchPlaceholder = searchPlaceholder ?? t.table_columns_search;
  const resolvedResetLabel = resetLabel ?? t.common_reset;
  const resolvedShowAllLabel = showAllLabel ?? t.table_columns_show_all;
  const resolvedHideAllLabel = hideAllLabel ?? t.table_columns_hide_all;
  const resolvedNoMatchLabel = noMatchLabel ?? t.common_no_results;
  const resolvedRequiredNoteLabel = requiredNoteLabel ?? t.table_columns_required;
  const resolvedFreezeLabel = freezeLabel ?? t.table_columns_freeze;
  const resolvedUnfreezeLabel = unfreezeLabel ?? t.table_columns_unfreeze;
  const resolvedFrozenNoteLabel = frozenNoteLabel ?? t.table_columns_frozen;
  const resolvedFreezeUnavailableLabel =
    freezeUnavailableLabel ??
    (lang === "de"
      ? "Fixieren nur in Tabellenansicht"
      : "Закрепление доступно в табличном виде");
  const [open, setOpen] = useState(false);
  const [search, setSearch] = useState("");
  const menuRef = useRef<HTMLDivElement | null>(null);
  const panelRef = useRef<HTMLDivElement | null>(null);
  const panelPosition = useFixedDropdownPosition(menuRef, panelRef, open, "end");
  useOutsideClose(menuRef, () => setOpen(false), { enabled: open, panelRef });

  const hiddenSet = useMemo(() => new Set(hiddenColumns), [hiddenColumns]);
  const columnIdSet = useMemo(() => new Set(columns.map((column) => column.id)), [columns]);
  const totalVisible = columns.filter((c) => !hiddenSet.has(c.id)).length;
  const totalCols = columns.length;
  const frozenSet = useMemo(() => new Set(frozenColumns), [frozenColumns]);
  const totalFrozen = frozenColumns.filter((id) => columnIdSet.has(id)).length;

  const grouped = useMemo(() => {
    const query = search.trim().toLowerCase();
    const queryPattern = query ? new RegExp(query.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")) : null;
    const groups = new Map<string, ColumnDef<T>[]>();
    for (const col of columns) {
      if (
        queryPattern &&
        !queryPattern.test(col.label.toLowerCase()) &&
        !queryPattern.test(col.id.toLowerCase())
      ) {
        continue;
      }
      const key = col.group ?? "";
      if (!groups.has(key)) groups.set(key, []);
      groups.get(key)!.push(col);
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
    const requiredHidden = hiddenColumns.filter((id) =>
      columns.find((c) => c.id === id)?.required,
    );
    onChange(requiredHidden);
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
      const requiredIds = new Set<string>();
      for (const column of columns) {
        if (column.required) {
          requiredIds.add(column.id);
        }
      }
      onFrozenColumnsChange(frozenColumns.filter((id) => requiredIds.has(id)));
    }
  };
  const resetToDefault = () => {
    onChange(defaultHidden.slice());
    onFrozenColumnsChange?.(defaultFrozen.slice());
  };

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
          {resolvedButtonLabel} <span className="tabular-nums text-muted-foreground">({totalVisible} / {totalCols})</span>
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
                placeholder={resolvedSearchPlaceholder}
                className="h-9 border-0 px-0 text-base shadow-none focus-visible:ring-0 lg:text-xs pointer-coarse:h-10 pointer-coarse:text-base lg:pointer-fine:h-7"
              />
            </div>
            {onFrozenColumnsChange && isFreezeUnavailable ? (
              <div
                data-slot="column-freeze-unavailable-note"
                className="border-b border-border/70 bg-muted/40 px-2.5 py-1.5 text-[11px] leading-4 text-muted-foreground"
              >
                {resolvedFreezeUnavailableLabel}
              </div>
            ) : null}
            <div className="max-h-80 overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] p-1">
              {grouped.length === 0 ? (
                <div className="px-3 py-4 text-center text-xs text-muted-foreground">{resolvedNoMatchLabel}</div>
              ) : (
                grouped.map(([groupKey, cols]) => (
                  <div key={groupKey || "default"} className="mb-2 last:mb-0">
                    {groupKey ? (
                      <div className="px-2 py-1 text-[10px] font-semibold text-muted-foreground">
                        {groupLabels[groupKey] ?? t.common_unknown_value}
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
                        ? `${resolvedFreezeLabel} ${col.label} (${resolvedFreezeUnavailableLabel})`
                        : isFrozen
                          ? `${resolvedUnfreezeLabel} ${col.label}`
                          : `${resolvedFreezeLabel} ${col.label}`;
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
                              <span className="text-[10px] text-muted-foreground">{resolvedRequiredNoteLabel}</span>
                            ) : null}
                            {isFrozen && !isFreezeUnavailable ? (
                              <span className="text-[10px] text-muted-foreground">{resolvedFrozenNoteLabel}</span>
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
                              {isFrozen ? <PinOff className="size-4 lg:pointer-fine:size-3.5" /> : <Pin className="size-4 lg:pointer-fine:size-3.5" />}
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
                title={resolvedResetLabel}
              >
                <RotateCcw className="size-3" />
                <span>{resolvedResetLabel}</span>
              </Button>
              <div className="flex flex-wrap gap-1">
                <Button
                  type="button"
                  variant="ghost"
                  size="xs"
                  className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0"
                  onClick={showAll}
                >
                  {resolvedShowAllLabel}
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  size="xs"
                  className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0"
                  onClick={hideAll}
                >
                  {resolvedHideAllLabel}
                </Button>
              </div>
            </div>
          </div>
        </FloatingLayer>
      ) : null}
    </div>
  );
}
