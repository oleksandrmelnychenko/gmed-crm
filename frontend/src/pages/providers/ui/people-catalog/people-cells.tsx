import {
  ChevronLeft,
  ChevronRight,
  Mail,
  Phone,
  Stethoscope,
  UserRound,
} from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { useProviderListLabels } from "../../model/list-model";
import type { ProviderPeopleRow } from "../../model/people-types";
import type { ProviderType } from "../../model/types";
import {
  PROVIDER_PEOPLE_PAGE_SIZE,
  countLabel,
  isContactPersonType,
  localizedFallback,
  personDisplayName,
  personTypeLabel,
  visibleCounts,
} from "./people-helpers";

export function PersonTypeBadge({
  forceNonMedical,
  lang,
  row,
  labels,
  uiText,
}: {
  forceNonMedical: boolean;
  lang: Lang;
  labels: Record<string, string>;
  row: ProviderPeopleRow;
  uiText: Record<string, string>;
}) {
  const isContactPerson = isContactPersonType(row.person_type, row.provider_type, forceNonMedical);
  return (
    <Badge
      variant="outline"
      className={cn(
        "rounded-full text-[10px]",
        row.person_type === "doctor" && !isContactPerson
          ? "border-sky-200 bg-sky-50 text-sky-700"
          : "border-amber-200 bg-amber-50 text-amber-700",
      )}
    >
      {personTypeLabel(row.person_type, labels, uiText, lang, row.provider_type, forceNonMedical)}
    </Badge>
  );
}

export function ProviderTypeBadge({
  providerType,
  labels,
}: {
  labels: Record<string, string>;
  providerType: ProviderType;
}) {
  const { providerTypeLabel } = useProviderListLabels();
  return (
    <Badge
      variant="outline"
      className={cn(
        "rounded-full text-[10px]",
        providerType === "medical"
          ? "border-sky-200 bg-sky-50 text-sky-700"
          : "border-violet-200 bg-violet-50 text-violet-700",
      )}
    >
      {providerTypeLabel(providerType, labels)}
    </Badge>
  );
}

export function PersonIdentityCell({
  forceNonMedical,
  row,
}: {
  forceNonMedical: boolean;
  row: ProviderPeopleRow;
}) {
  const isContactPerson = isContactPersonType(row.person_type, row.provider_type, forceNonMedical);
  return (
    <div className="flex min-w-0 items-center gap-2">
      {row.person_type === "doctor" && !isContactPerson ? (
        <Stethoscope className="size-3.5 shrink-0 text-muted-foreground" />
      ) : (
        <UserRound className="size-3.5 shrink-0 text-muted-foreground" />
      )}
      <span className="truncate font-mono text-xs font-medium text-foreground">
        {personDisplayName(row, forceNonMedical)}
      </span>
    </div>
  );
}

export function ContactLine({
  icon,
  value,
}: {
  icon: "email" | "phone";
  value: string;
}) {
  const Icon = icon === "email" ? Mail : Phone;
  return (
    <span className="inline-flex min-w-0 items-center gap-1.5">
      <Icon className="size-3 shrink-0 text-muted-foreground/70" />
      <span className="truncate">{value}</span>
    </span>
  );
}

export function CountsInline({
  labels,
  row,
  uiText,
}: {
  labels: Record<string, string>;
  row: ProviderPeopleRow;
  uiText: Record<string, string>;
}) {
  const counts = visibleCounts(row).slice(0, 3);
  if (counts.length === 0) {
    return <span className="text-xs text-muted-foreground">{labels.common_not_set ?? "-"}</span>;
  }

  return (
    <div className="flex flex-wrap gap-1">
      {counts.map((count) => (
        <span
          key={count.key}
          className="inline-flex items-center gap-1 rounded-md border border-border/70 bg-muted/30 px-1.5 py-0.5 text-[10px] text-muted-foreground"
          title={`${count.value} ${countLabel(count.key, labels, uiText)}`}
        >
          <span className="font-semibold tabular-nums text-foreground">{count.value}</span>
          <span className="max-w-20 truncate">{countLabel(count.key, labels, uiText)}</span>
        </span>
      ))}
    </div>
  );
}

export function ErrorBanner({
  error,
  lang,
  labels,
  onRetry,
}: {
  error: string;
  lang: Lang;
  labels: Record<string, string>;
  onRetry?: () => void;
}) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-rose-200 bg-rose-50 px-4 py-3 text-sm text-rose-700">
      <span>{error}</span>
      {onRetry ? (
        <Button
          type="button"
          variant="outline"
          size="sm"
          className="h-8 border-rose-200 bg-white/70 text-rose-700 hover:bg-white"
          onClick={onRetry}
        >
          {labels.common_retry ?? localizedFallback(lang, "Erneut versuchen", "Повторить")}
        </Button>
      ) : null}
    </div>
  );
}

export function PeoplePager({
  pageIndex,
  totalPages,
  totalRows,
  labels,
  onPageChange,
}: {
  labels: Record<string, string>;
  onPageChange: (pageIndex: number) => void;
  pageIndex: number;
  totalPages: number;
  totalRows: number;
}) {
  const pageStart = pageIndex * PROVIDER_PEOPLE_PAGE_SIZE;
  return (
    <div className="flex min-h-8 items-center justify-between gap-2 border-b border-border/60 bg-field px-4 py-0.5">
      <span className="font-mono text-xs tabular-nums text-foreground">
        {pageStart + 1}-{Math.min(pageStart + PROVIDER_PEOPLE_PAGE_SIZE, totalRows)} / {totalRows}
      </span>
      <div className="flex items-center gap-1.5">
        <Button
          type="button"
          variant="outline"
          size="icon-sm"
          className="size-7 rounded-md pointer-coarse:min-h-11 pointer-coarse:min-w-11"
          disabled={pageIndex === 0}
          aria-label={labels.pagination_previous ?? "Previous"}
          title={labels.pagination_previous ?? "Previous"}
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
          className="size-7 rounded-md pointer-coarse:min-h-11 pointer-coarse:min-w-11"
          disabled={pageIndex >= totalPages - 1}
          aria-label={labels.pagination_next ?? "Next"}
          title={labels.pagination_next ?? "Next"}
          onClick={() => onPageChange(Math.min(totalPages - 1, pageIndex + 1))}
        >
          <ChevronRight className="size-3.5" />
        </Button>
      </div>
    </div>
  );
}
