import type { ReactNode } from "react";
import { ArrowUpRight, ChevronLeft, ChevronRight, LoaderCircle } from "lucide-react";

import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import {
  CONTRACT_TABLE_PAGE_SIZE,
  type LinkedRecordItem,
} from "../../model/contracts-page-helpers";

export function LinkedRecordLinks({ records }: { records: LinkedRecordItem[] }) {
  if (records.length === 0) return null;
  return (
    <div className="grid gap-2 sm:grid-cols-2">
      {records.map(({ href, label, icon: Icon, detail }) => (
        <a
          key={href}
          href={href}
          target="_blank"
          rel="noopener noreferrer"
          className="flex min-w-0 items-center gap-2 rounded-lg border border-border bg-card px-3 py-2 text-foreground hover:border-input hover:bg-muted/50 focus-visible:outline-2 focus-visible:outline-ring"
        >
          <Icon aria-hidden="true" className="size-4 shrink-0" />
          <span className="min-w-0 flex-1 break-words text-sm font-medium">
            {label}
            {detail ? <span className="block text-xs font-normal text-muted-foreground">{detail}</span> : null}
          </span>
          <ArrowUpRight aria-hidden="true" className="size-3.5 shrink-0 text-muted-foreground" />
        </a>
      ))}
    </div>
  );
}

export function ContractSummaryLine({ label, value }: { label: string; value: ReactNode }) {
  return (
    <div className="flex items-center gap-3 rounded-lg py-2">
      <span className="shrink-0 text-sm text-muted-foreground">{label}</span>
      <span className="h-px min-w-6 flex-1 bg-border/70" />
      <span className="max-w-[48%] text-right text-sm font-semibold leading-tight text-foreground">{value}</span>
    </div>
  );
}

export function ContractsPager({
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
  const pageStart = pageIndex * CONTRACT_TABLE_PAGE_SIZE;

  return (
    <div className="flex min-h-8 items-center justify-between gap-2 border-b border-border/60 bg-field px-4 py-0.5">
      <span className="font-mono text-xs tabular-nums text-foreground">
        {totalRows === 0
          ? "0 / 0"
          : `${pageStart + 1}-${Math.min(pageStart + CONTRACT_TABLE_PAGE_SIZE, totalRows)} / ${totalRows}`}
      </span>
      <div className="flex items-center gap-1.5">
        <Button
          type="button"
          variant="outline"
          size="icon-sm"
          className="size-9 rounded-md pointer-coarse:size-11 lg:pointer-fine:size-7"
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
          className="size-9 rounded-md pointer-coarse:size-11 lg:pointer-fine:size-7"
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

export function Field({
  label,
  className,
  children,
  required = false,
}: {
  label: string;
  className?: string;
  children: ReactNode;
  required?: boolean;
}) {
  return (
    <label className={cn("flex flex-col gap-1.5", className)}>
      <span className="text-[11.5px] font-medium text-muted-foreground leading-tight">
        {label}
        {required ? (
          <span aria-hidden="true" className="ml-1 text-[var(--brand)]">
            *
          </span>
        ) : null}
      </span>
      {children}
    </label>
  );
}

export function LoadingState({ label }: { label: string }) {
  return (
    <div className="rounded-lg border border-border/70 bg-card px-6 py-12 text-center text-sm text-muted-foreground">
      <LoaderCircle className="mx-auto mb-3 size-5 animate-spin" />
      {label}
    </div>
  );
}

export function EmptyState({
  title,
  description,
  action,
}: {
  title: string;
  description: string;
  action?: ReactNode;
}) {
  return (
    <div className="rounded-xl border border-dashed border-border bg-muted/20 px-6 py-12 text-center">
      <h3 className="text-lg font-semibold text-foreground">{title}</h3>
      <p className="mx-auto mt-3 max-w-2xl text-sm leading-6 text-muted-foreground">{description}</p>
      {action ? <div className="mt-5 flex justify-center">{action}</div> : null}
    </div>
  );
}
