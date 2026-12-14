import type { ReactNode } from "react";
import { Activity, Download, LoaderCircle, type LucideIcon } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import type { ReportExportSection } from "../../model/reports-page-helpers";

export function ReportTaxonomyBadge({
  label,
  code,
}: {
  label: string;
  code?: string | null;
}) {
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <Badge
        variant="outline"
        className="h-auto w-fit max-w-full whitespace-normal rounded-md px-2 py-1 text-left text-[11px] leading-snug"
        title={label}
      >
        <span className="block whitespace-normal break-words">{label}</span>
      </Badge>
      {code ? (
        <span className="break-all text-[11px] leading-snug text-muted-foreground">
          {code}
        </span>
      ) : null}
    </div>
  );
}

export function ReportTableEmpty({ message }: { message: string }) {
  return (
    <div className="px-3 py-4 text-center text-sm text-muted-foreground">
      {message}
    </div>
  );
}

export function ReportMetricCard({
  label,
  value,
  icon,
  borderless,
  grouped,
  groupedLast,
  hideIcon,
  connector,
}: {
  label: string;
  value: ReactNode;
  icon: LucideIcon;
  borderless?: boolean;
  grouped?: boolean;
  groupedLast?: boolean;
  hideIcon?: boolean;
  connector?: boolean;
}) {
  const Icon = icon;
  if (!borderless) {
    return (
      <article
        className={cn(
          "relative min-h-[44px] min-w-[190px] px-3 py-1",
          grouped ? null : "border border-border",
        )}
      >
        {grouped && !groupedLast ? (
          <span className="absolute right-0 top-1/2 hidden -translate-y-1/2 space-y-1 xl:block">
            <span className="block h-1.5 w-px bg-border" />
            <span className="block h-1.5 w-px bg-border" />
            <span className="block h-1.5 w-px bg-border" />
          </span>
        ) : null}
        <div className="flex items-baseline gap-2">
          <Icon className="size-4.5 shrink-0 text-muted-foreground/55" />
          <p className="text-2xl font-semibold leading-[0.75] text-foreground">
            {value}
          </p>
        </div>
        <p className="mt-0.5 break-words text-xs font-medium leading-tight text-muted-foreground">
          {label}
        </p>
      </article>
    );
  }

  return (
    <article
      className={cn(
        "flex min-w-0 flex-wrap items-center justify-between gap-x-3 gap-y-0.5 px-3 py-1.5 sm:min-w-[210px]",
        borderless ? null : "border border-border",
      )}
    >
      <span className="flex min-w-0 items-center gap-2">
        {hideIcon ? null : (
          <Icon className="size-3.5 shrink-0 text-muted-foreground" />
        )}
        <span className="min-w-0 max-w-full break-words text-xs font-medium text-muted-foreground">
          {label}
        </span>
      </span>
      {connector ? (
        <span className="h-px min-w-6 flex-1 bg-border/70" />
      ) : null}
      <span className="min-w-0 max-w-full text-right text-base font-semibold leading-tight text-foreground [overflow-wrap:anywhere]">
        {value}
      </span>
    </article>
  );
}

export function ReportLineMetric({
  label,
  value,
}: {
  label: string;
  value: ReactNode;
}) {
  return (
    <ReportMetricCard
      label={label}
      value={value}
      icon={Activity}
      borderless
      connector
      hideIcon
    />
  );
}

export function ReportCapsuleMetric({
  label,
  value,
}: {
  label: string;
  value: ReactNode;
}) {
  return (
    <div
      className="flex min-w-0 flex-1 flex-wrap items-center justify-between gap-x-3 gap-y-1 px-2 py-1.5 sm:min-w-[210px]"
      data-testid="report-capsule-metric"
    >
      <span className="min-w-0 max-w-full break-words text-xs font-medium text-muted-foreground">
        {label}
      </span>
      <span className="min-w-0 max-w-full text-sm font-semibold leading-tight text-foreground [overflow-wrap:anywhere]">
        {value}
      </span>
    </div>
  );
}

export function ReportExportButton({
  section,
  exportingSection,
  label,
  onExport,
}: {
  section: ReportExportSection;
  exportingSection: string;
  label: string;
  onExport: (section: ReportExportSection) => void;
}) {
  const isExporting = exportingSection === section;
  return (
    <Button
      variant="outline"
      size="sm"
      className="pointer-coarse:min-h-11"
      disabled={isExporting}
      onClick={() => onExport(section)}
    >
      {isExporting ? <LoaderCircle className="size-4 animate-spin" /> : <Download className="size-4" />}
      {label}
    </Button>
  );
}
