import { memo, useCallback, useMemo, useState, type ReactNode } from "react";
import { ChevronLeft, ChevronRight } from "lucide-react";

import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

export const DEFAULT_DATA_TABLE_PAGE_SIZE = 50;

export function useDataTablePagination<T>(
  rows: readonly T[],
  resetKey: string,
  pageSize = DEFAULT_DATA_TABLE_PAGE_SIZE,
) {
  const [state, setState] = useState(() => ({ pageIndex: 0, resetKey }));
  const pageIndex = state.resetKey === resetKey ? state.pageIndex : 0;
  const totalPages = Math.max(1, Math.ceil(rows.length / pageSize));
  const safePageIndex = Math.min(pageIndex, totalPages - 1);
  const pagedRows = useMemo(() => {
    if (safePageIndex === 0 && rows.length <= pageSize) {
      return rows;
    }
    const start = safePageIndex * pageSize;
    return rows.slice(start, start + pageSize);
  }, [pageSize, rows, safePageIndex]);

  const onPageChange = useCallback(
    (nextPageIndex: number) => {
      setState({ pageIndex: nextPageIndex, resetKey });
    },
    [resetKey],
  );

  return {
    pageIndex: safePageIndex,
    pagedRows,
    pageSize,
    totalPages,
    totalRows: rows.length,
    onPageChange,
  };
}

type DataTablePagerProps = {
  className?: string;
  controlsStart?: ReactNode;
  nextLabel: string;
  onPageChange: (pageIndex: number) => void;
  pageIndex: number;
  pageSize?: number;
  previousLabel: string;
  totalPages: number;
  totalRows: number;
};

export const DataTablePager = memo(function DataTablePager({
  pageIndex,
  pageSize,
  totalPages,
  totalRows,
  previousLabel,
  nextLabel,
  onPageChange,
  className,
  controlsStart,
}: DataTablePagerProps) {
  const resolvedPageSize = pageSize ?? DEFAULT_DATA_TABLE_PAGE_SIZE;
  const pageStart = pageIndex * resolvedPageSize;

  return (
    <div
      data-slot="data-table-pager"
      className={cn(
        "flex min-h-10 flex-wrap items-center justify-between gap-2 border-b border-border/60 bg-field px-3 py-1.5 sm:min-h-8 sm:flex-nowrap sm:px-4 sm:py-0.5",
        className,
      )}
    >
      <span className="font-mono text-xs tabular-nums text-foreground">
        {totalRows === 0
          ? "0 / 0"
          : `${pageStart + 1}-${Math.min(pageStart + resolvedPageSize, totalRows)} / ${totalRows}`}
      </span>
      <div className="flex items-center gap-1.5">
        {controlsStart}
        <Button
          type="button"
          variant="outline"
          size="icon-sm"
          className="size-10 min-h-10 min-w-10 rounded-md pointer-coarse:size-11 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:size-8 lg:pointer-fine:min-h-8 lg:pointer-fine:min-w-8"
          disabled={pageIndex === 0}
          aria-label={previousLabel}
          title={previousLabel}
          onClick={() => onPageChange(Math.max(0, pageIndex - 1))}
        >
          <ChevronLeft className="size-4 lg:pointer-fine:size-3.5" />
        </Button>
        <span className="min-w-12 text-center font-mono text-xs font-medium tabular-nums text-foreground">
          {pageIndex + 1} / {totalPages}
        </span>
        <Button
          type="button"
          variant="outline"
          size="icon-sm"
          className="size-10 min-h-10 min-w-10 rounded-md pointer-coarse:size-11 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:size-8 lg:pointer-fine:min-h-8 lg:pointer-fine:min-w-8"
          disabled={pageIndex >= totalPages - 1}
          aria-label={nextLabel}
          title={nextLabel}
          onClick={() => onPageChange(Math.min(totalPages - 1, pageIndex + 1))}
        >
          <ChevronRight className="size-4 lg:pointer-fine:size-3.5" />
        </Button>
      </div>
    </div>
  );
});
