import type { ReactNode } from "react";
import { ChevronLeft, ChevronRight } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

import {
  STAFF_SERVICES_PAGE_SIZE,
  serviceTaxonomyChipTone,
} from "../../model/services-page-model";

export function ServicesPager({
  pageIndex,
  totalPages,
  totalRows,
  previousLabel,
  nextLabel,
  onPageChange,
}: {
  nextLabel: string;
  onPageChange: (pageIndex: number) => void;
  pageIndex: number;
  previousLabel: string;
  totalPages: number;
  totalRows: number;
}) {
  const pageStart = pageIndex * STAFF_SERVICES_PAGE_SIZE;

  return (
    <div className="flex min-h-8 items-center justify-between gap-2 border-b border-border/60 bg-field px-4 py-0.5">
      <span className="font-mono text-xs tabular-nums text-foreground">
        {totalRows === 0
          ? "0 / 0"
          : `${pageStart + 1}-${Math.min(pageStart + STAFF_SERVICES_PAGE_SIZE, totalRows)} / ${totalRows}`}
      </span>
      <div className="flex items-center gap-1.5">
        <Button
          type="button"
          variant="outline"
          size="icon-sm"
          className="size-7 rounded-md"
          disabled={pageIndex === 0}
          aria-label={previousLabel}
          title={previousLabel}
          onClick={() => onPageChange(Math.max(0, pageIndex - 1))}
        >
          <ChevronLeft className="size-3.5" />
        </Button>
        <span className="min-w-12 text-center font-mono text-xs font-medium tabular-nums text-foreground">
          {pageIndex + 1} / {totalPages}
        </span>
        <Button
          type="button"
          variant="outline"
          size="icon-sm"
          className="size-7 rounded-md"
          disabled={pageIndex >= totalPages - 1}
          aria-label={nextLabel}
          title={nextLabel}
          onClick={() => onPageChange(Math.min(totalPages - 1, pageIndex + 1))}
        >
          <ChevronRight className="size-3.5" />
        </Button>
      </div>
    </div>
  );
}

export function ServiceTaxonomyBadge({
  label,
  toneKey,
  fallback,
}: {
  label?: string | null;
  toneKey?: string | null;
  fallback: string;
}) {
  const text = label?.trim();
  return (
    <Badge
      variant="outline"
      className={cn(
        "max-w-full rounded-full",
        text
          ? serviceTaxonomyChipTone(toneKey?.trim() || text)
          : "border-border/80 bg-muted/30 text-muted-foreground",
      )}
    >
      <span className="truncate">{text || fallback}</span>
    </Badge>
  );
}

function serviceDetailValue(value?: ReactNode) {
  if (typeof value === "string") return value.trim() || "-";
  if (value === null || value === undefined || value === false) return "-";
  return value;
}

export function ServiceDetailField({
  label,
  value,
  multiline = false,
}: {
  label: string;
  value?: string | null;
  multiline?: boolean;
}) {
  const displayValue = value?.trim() || "-";

  return (
    <ServiceSummaryLine label={label} value={displayValue} multiline={multiline} />
  );
}

export function ServiceMiniMetric({
  label,
  value,
}: {
  label: string;
  value?: ReactNode;
}) {
  const displayValue = serviceDetailValue(value);

  return (
    <div className="flex min-w-0 flex-1 items-center justify-between gap-3 rounded-full border border-border bg-muted/20 px-4 py-2">
      <span className="min-w-0 truncate text-xs font-medium text-muted-foreground">
        {label}
      </span>
      <span className="flex min-w-0 max-w-[58%] justify-end text-right text-sm font-semibold leading-none text-foreground">
        {displayValue}
      </span>
    </div>
  );
}

export function ServiceSummaryLine({
  label,
  value,
  multiline = false,
}: {
  label: string;
  value?: ReactNode;
  multiline?: boolean;
}) {
  const displayValue = serviceDetailValue(value);

  if (multiline) {
    return (
      <div className="rounded-lg px-2 py-1.5">
        <div className="flex min-w-0 items-center gap-3">
          <span className="min-w-0 shrink-0 truncate text-xs font-medium text-muted-foreground">
            {label}
          </span>
          <span className="h-px min-w-6 flex-1 bg-border/70" />
        </div>
        <div className="mt-1.5 whitespace-pre-wrap break-words text-sm font-medium leading-6 text-foreground">
          {displayValue}
        </div>
      </div>
    );
  }

  return (
    <div className="flex min-w-0 items-center gap-3 rounded-lg px-2 py-1.5">
      <span className="min-w-0 shrink-0 truncate text-xs font-medium text-muted-foreground">
        {label}
      </span>
      <span className="h-px min-w-6 flex-1 self-center bg-border/70" />
      <span
        className={cn(
          "min-w-0 max-w-full break-words text-right text-sm font-semibold leading-snug text-foreground",
          typeof displayValue === "string" ? undefined : "flex justify-end",
        )}
      >
        {displayValue}
      </span>
    </div>
  );
}
