import { useMemo } from "react";
import { History, Search, X } from "lucide-react";

import { AdminToolbar } from "@/components/admin-page-patterns";
import { DataTablePager } from "@/components/data-table/data-table-pager";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { Banner, EmptyCell, TabLoader, tokens } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import { StatusChip } from "@/components/ui/status-chip";
import type { Translations } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { formatAdminDateTime } from "@/pages/admin-pages.helpers";

import {
  activityInitials,
  actorLabel,
  contextSummary,
  entityDisplay,
  entityTechnicalValue,
  type ActivityActionOption,
  type ActivityRow,
} from "../../model/activity-model";
import { ActivityActionBadge } from "../shared/activity-action-badge";

export interface ActivityTableSectionProps {
  activities: ActivityRow[];
  loading: boolean;
  error: string;
  search: string;
  filterAction: string;
  dateFrom: string;
  dateTo: string;
  pageSize: number;
  pageIndex: number;
  totalPages: number;
  total: number;
  actionOptions: ActivityActionOption[];
  anyFilterActive: boolean;
  selectedActivityId: string | null;
  lang: Parameters<typeof formatAdminDateTime>[1];
  t: Translations;
  onSearchChange: (value: string) => void;
  onFilterActionChange: (value: string) => void;
  onDateFromChange: (value: string) => void;
  onDateToChange: (value: string) => void;
  onPageSizeChange: (value: number) => void;
  onPageChange: (nextPageIndex: number) => void;
  onResetFilters: () => void;
  onSelectActivity: (activity: ActivityRow) => void;
}

export function ActivityTableSection({
  activities,
  loading,
  error,
  search,
  filterAction,
  dateFrom,
  dateTo,
  pageSize,
  pageIndex,
  totalPages,
  total,
  actionOptions,
  anyFilterActive,
  selectedActivityId,
  lang,
  t,
  onSearchChange,
  onFilterActionChange,
  onDateFromChange,
  onDateToChange,
  onPageSizeChange,
  onPageChange,
  onResetFilters,
  onSelectActivity,
}: ActivityTableSectionProps) {
  const columns = useMemo<ColumnDef<ActivityRow>[]>(
    () => [
      {
        id: "created_at",
        label: t.activity_time,
        accessor: (activity) => activity.created_at,
        width: 170,
        render: (activity) => (
          <span className="whitespace-nowrap font-mono text-xs text-foreground">
            {formatAdminDateTime(activity.created_at, lang)}
          </span>
        ),
      },
      {
        id: "user",
        label: t.activity_user,
        accessor: (activity) => `${activity.user_name} ${activity.user_email}`,
        width: 260,
        render: (activity) => (
          <div
            className="flex min-w-0 items-center gap-2"
            title={[actorLabel(activity, t), activity.user_email].filter(Boolean).join(" · ")}
          >
            <div className="flex size-6 shrink-0 items-center justify-center rounded-full bg-muted text-[10px] font-medium text-foreground">
              {activityInitials(actorLabel(activity, t))}
            </div>
            <span className="min-w-0 truncate text-xs font-medium text-foreground">
              {actorLabel(activity, t)}
            </span>
          </div>
        ),
      },
      {
        id: "action",
        label: t.activity_action,
        accessor: (activity) => activity.action,
        width: 180,
        render: (activity) => (
          <ActivityActionBadge action={activity.action} translations={t} />
        ),
      },
      {
        id: "entity",
        label: t.activity_entity,
        accessor: (activity) =>
          [
            entityTechnicalValue(activity.entity_type, activity.entity_id),
            activity.entity_name ?? "",
            activity.entity_email ?? "",
          ]
            .filter(Boolean)
            .join(" "),
        width: 220,
        render: (activity) => {
          const entity = entityDisplay(
            activity.entity_type,
            activity.entity_id,
            t,
            activity.entity_name,
          );
          return (
            <span
              className={cn(
                "block truncate text-xs text-foreground",
                activity.entity_name ? "" : "font-mono",
              )}
              title={[entity, activity.entity_email].filter(Boolean).join(" · ")}
            >
              {entity}
            </span>
          );
        },
      },
      {
        id: "details",
        label: t.activity_details,
        accessor: (activity) => contextSummary(activity.context, activity.action, t, activity),
        width: 360,
        render: (activity) => {
          const details = contextSummary(activity.context, activity.action, t, activity);
          return (
            <span className="truncate text-xs text-foreground" title={details}>
              {details}
            </span>
          );
        },
      },
    ],
    [lang, t],
  );

  return (
    <section className="min-w-0 space-y-3 overflow-hidden rounded-xl border border-border/70 bg-card p-3">
      <AdminToolbar className="grid min-w-0 grid-cols-1 items-end gap-3 rounded-none border-0 bg-transparent p-0 shadow-none sm:grid-cols-2 xl:grid-cols-[minmax(0,1.2fr)_minmax(0,1fr)_140px_140px_90px_auto]">
        <div className="relative min-w-0 w-full">
          <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
          <Input
            type="text"
            value={search}
            onChange={(event) => onSearchChange(event.target.value)}
            placeholder={t.activity_search_placeholder}
            className="h-10 w-full rounded-lg bg-field pl-8 text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-8 lg:pointer-fine:text-[13px]"
          />
        </div>

        <NativeComboboxSelect
          value={filterAction || "__all__"}
          onChange={(event) =>
            onFilterActionChange(
              event.target.value && event.target.value !== "__all__" ? event.target.value : "",
            )
          }
          className="h-10 w-full rounded-lg bg-field text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-8 lg:pointer-fine:text-[13px]"
        >
          <option value="__all__">{t.providers_all}</option>
          {actionOptions.map((option) => (
            <option key={option.value} value={option.value}>
              {option.label}
            </option>
          ))}
        </NativeComboboxSelect>

        <div className="grid gap-1">
          <span className={cn(tokens.text.label, "text-[11px]")}>{t.documents_date_from}</span>
          <Input
            type="date"
            value={dateFrom}
            onChange={(event) => onDateFromChange(event.target.value)}
            className="h-10 w-full rounded-lg bg-field text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-8 lg:pointer-fine:text-[13px]"
          />
        </div>

        <div className="grid gap-1">
          <span className={cn(tokens.text.label, "text-[11px]")}>{t.documents_date_to}</span>
          <Input
            type="date"
            value={dateTo}
            onChange={(event) => onDateToChange(event.target.value)}
            className="h-10 w-full rounded-lg bg-field text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-8 lg:pointer-fine:text-[13px]"
          />
        </div>

        <div className="grid gap-1">
          <span className={cn(tokens.text.label, "text-[11px]")}>{t.pagination_per_page}</span>
          <NativeComboboxSelect
            value={String(pageSize)}
            onChange={(event) => onPageSizeChange(Number(event.target.value))}
            className="h-10 w-full rounded-lg bg-field text-base pointer-coarse:h-11 pointer-coarse:text-base lg:pointer-fine:h-8 lg:pointer-fine:text-[13px]"
          >
            {[25, 50, 100, 200].map((value) => (
              <option key={value} value={value}>
                {value}
              </option>
            ))}
          </NativeComboboxSelect>
        </div>

        {anyFilterActive ? (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="min-h-10 gap-1 rounded-lg text-[12.5px] text-muted-foreground pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-8"
            onClick={onResetFilters}
          >
            <X className="size-3.5" />
            {t.common_reset}
          </Button>
        ) : null}
      </AdminToolbar>

      <DataTablePager
        className="rounded-lg border border-border/60"
        pageIndex={pageIndex}
        pageSize={pageSize}
        totalPages={totalPages}
        totalRows={total}
        previousLabel={t.pagination_previous}
        nextLabel={t.pagination_next}
        onPageChange={onPageChange}
      />

      {loading ? <TabLoader /> : null}
      {!loading && error ? <Banner tone="error">{error}</Banner> : null}

      {!loading && !error ? (
        <div className="min-w-0 space-y-3">
          <div className="flex items-center gap-2 text-[13px] font-semibold">
            <h2>
              <SectionHeading icon={History}>{t.activity_title}</SectionHeading>
            </h2>
            <StatusChip className="font-mono">{total}</StatusChip>
          </div>
          {activities.length === 0 ? (
            <div className="p-4">
              <EmptyCell>{t.activity_no_events}</EmptyCell>
            </div>
          ) : (
            <DataTableSurface
              rows={activities}
              columns={columns}
              defaultDensity="compact"
              defaultSort={[{ field: "created_at", dir: "desc" }]}
              dictionary={t as unknown as Record<string, string>}
              rowId={(activity) => activity.id}
              activeRowId={selectedActivityId}
              onRowClick={onSelectActivity}
            />
          )}
        </div>
      ) : null}
    </section>
  );
}
