import { memo, useMemo } from "react";
import { CalendarDays, ChevronRight, History, Search } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { DataTablePager } from "@/components/data-table/data-table-pager";
import { WritableScope } from "@/components/read-only-scope";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { StatusChip } from "@/components/ui/status-chip";
import { TabsContent } from "@/components/ui/tabs";
import {
  EmptyCell,
  TabLoader,
} from "@/components/ui-shell";
import {
  localizeTimelineCategory,
  localizeTimelineEntityType,
  localizeTimelineSource,
} from "@/lib/timeline-labels";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import {
  resolvePatientTimelineRoute,
  type PatientTimelineItem,
  type PatientTimelineRangeFilter,
} from "../../model/detail-model";
import { patientTimelineItemLabels } from "../../model/timeline-item-labels";

type LocalizeFn = (key: string) => string;
type StatusLabelFn = (status: string) => string;
type DateTimeFormatter = (value?: string | null, fallback?: string) => string;

type TimelineGroup = {
  key: string;
  label: string;
  items: PatientTimelineItem[];
};

type TimelineSummary = {
  total: number;
  open: number;
  recent: number;
  entityCounts: Array<{
    entityType: string;
    count: number;
  }>;
};

type TimelineRangeOption = {
  value: PatientTimelineRangeFilter;
  label: string;
};

type PatientTimelineEventRowProps = {
  item: PatientTimelineItem;
  route: string | null;
  labels: ReturnType<typeof patientTimelineItemLabels>;
  entityLabel: string;
  statusColorClass: string | undefined;
  formattedDateTime: string;
  onOpenRoute: (route: string) => void;
};

const PatientTimelineEventRow = memo(function PatientTimelineEventRow({
  item,
  route,
  labels,
  entityLabel,
  statusColorClass,
  formattedDateTime,
  onOpenRoute,
}: PatientTimelineEventRowProps) {
  return (
    <button
      type="button"
      onClick={() => {
        if (route) {
          onOpenRoute(route);
        }
      }}
      className={cn(
        "flex w-full min-w-0 items-start gap-2.5 rounded-lg border border-border bg-card px-3 py-2.5 text-left transition-colors [content-visibility:auto] [contain-intrinsic-size:auto_76px]",
        route ? "cursor-pointer hover:border-primary/40 hover:bg-accent/40 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-primary/40" : "cursor-default",
      )}
    >
      <span className="mt-0.5 hidden size-5 shrink-0 items-center justify-center text-foreground sm:flex">
        <History className="size-5" aria-hidden="true" />
      </span>
      <div className="min-w-0 flex-1 space-y-2">
        <div className="flex min-w-0 flex-col gap-1.5 sm:flex-row sm:items-start sm:justify-between sm:gap-4">
          <p className="min-w-0 break-words text-sm font-semibold leading-5 text-foreground">
            {labels.title}
          </p>
          <time dateTime={item.happened_at} className="shrink-0 font-mono text-[11px] leading-5 tabular-nums text-muted-foreground">
            {formattedDateTime}
          </time>
        </div>
        <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1.5">
          <StatusChip className="text-[11px] leading-4">
            {entityLabel}
          </StatusChip>
          <StatusChip className={cn("text-[11px] leading-4", statusColorClass)}>
            {labels.status}
          </StatusChip>
          {(labels.category || labels.source) ? (
            <span className="min-w-0 break-words text-xs leading-5 text-muted-foreground">
              {[labels.category, labels.source].filter(Boolean).join(" · ")}
            </span>
          ) : null}
        </div>
      </div>
      {route ? <ChevronRight className="mt-0.5 size-4 shrink-0 text-muted-foreground" aria-hidden="true" /> : null}
    </button>
  );
});

type PatientTimelineGroupsListProps = {
  groupedTimeline: TimelineGroup[];
  routeAccess: {
    patientId?: string | null;
    canOpenDocumentsWorkspace: boolean;
    canViewContracts: boolean;
    canViewInvoices: boolean;
    canOpenComplianceWorkspace: boolean;
  };
  l: LocalizeFn;
  lang: "de" | "ru";
  statusColors: Record<string, string>;
  statusLabel: StatusLabelFn;
  formatDateTime: DateTimeFormatter;
  onOpenRoute: (route: string) => void;
};

const PatientTimelineGroupsList = memo(function PatientTimelineGroupsList({
  groupedTimeline,
  routeAccess,
  l,
  lang,
  statusColors,
  statusLabel,
  formatDateTime,
  onOpenRoute,
}: PatientTimelineGroupsListProps) {
  return (
    <div className="space-y-4 bg-card p-3">
      {groupedTimeline.map((group) => (
        <section key={group.key} className="space-y-2" aria-label={group.label}>
          <div className="flex items-center gap-2 px-1">
            <h3 className="text-xs font-medium text-muted-foreground">
              <SectionHeading icon={CalendarDays}>{group.label}</SectionHeading>
            </h3>
            <span className="h-px flex-1 bg-border" aria-hidden="true" />
          </div>
          {group.items.map((item, itemIndex) => {
            const route = resolvePatientTimelineRoute(item, routeAccess);
            const labels = patientTimelineItemLabels(item, l, statusLabel, lang);

            return (
              <PatientTimelineEventRow
                key={`${item.entity_type}-${item.entity_id}-${item.happened_at}-${itemIndex}`}
                item={item}
                route={route}
                labels={labels}
                entityLabel={localizeTimelineEntityType(item.entity_type, l)}
                statusColorClass={statusColors[item.status]}
                formattedDateTime={formatDateTime(item.happened_at)}
                onOpenRoute={onOpenRoute}
              />
            );
          })}
        </section>
      ))}
    </div>
  );
});

type PatientTimelineTabProps = {
  l: LocalizeFn;
  commonSearch: string;
  tabLoading: boolean;
  timeline: PatientTimelineItem[];
  filteredTimeline: PatientTimelineItem[];
  groupedTimeline: TimelineGroup[];
  timelineSummary: TimelineSummary;
  timelineTotal: number;
  timelineOffset: number;
  timelineLimit: number;
  timelineHasNextPage: boolean;
  timelineEntityFilter: string;
  timelineCategoryFilter: string;
  timelineSourceFilter: string;
  timelineRangeFilter: PatientTimelineRangeFilter;
  timelineSearch: string;
  localizedTimelineRangeOptions: TimelineRangeOption[];
  timelineCategoryOptions: string[];
  timelineSourceOptions: string[];
  statusColors: Record<string, string>;
  statusLabel: StatusLabelFn;
  formatDateTime: DateTimeFormatter;
  timelineEntityDotClass: (entityType: string) => string;
  timelineItemSurfaceClass: (status: string) => string;
  timelineAccess: {
    hasTimelineFilters: boolean;
    canOpenDocumentsWorkspace: boolean;
    canViewContracts: boolean;
    canViewInvoices: boolean;
    canOpenComplianceWorkspace: boolean;
  };
  patientId?: string | null;
  onTimelineEntityFilterChange: (value: string) => void;
  onTimelineCategoryFilterChange: (value: string) => void;
  onTimelineSourceFilterChange: (value: string) => void;
  onTimelineRangeFilterChange: (value: PatientTimelineRangeFilter) => void;
  onTimelineSearchChange: (value: string) => void;
  onTimelineOffsetChange: (value: number) => void;
  onResetTimelineFilters: () => void;
  onOpenRoute: (route: string) => void;
};

export const PatientTimelineTab = memo(function PatientTimelineTab({
  l,
  commonSearch,
  tabLoading,
  timeline,
  filteredTimeline,
  groupedTimeline,
  timelineSummary,
  timelineTotal,
  timelineOffset,
  timelineLimit,
  timelineEntityFilter,
  timelineCategoryFilter,
  timelineSourceFilter,
  timelineRangeFilter,
  timelineSearch,
  localizedTimelineRangeOptions,
  timelineCategoryOptions,
  timelineSourceOptions,
  statusColors,
  statusLabel,
  formatDateTime,
  timelineAccess,
  patientId,
  onTimelineEntityFilterChange,
  onTimelineCategoryFilterChange,
  onTimelineSourceFilterChange,
  onTimelineRangeFilterChange,
  onTimelineSearchChange,
  onTimelineOffsetChange,
  onResetTimelineFilters,
  onOpenRoute,
}: PatientTimelineTabProps) {
  const { lang } = useLang();
  const {
    hasTimelineFilters,
    canOpenDocumentsWorkspace,
    canViewContracts,
    canViewInvoices,
    canOpenComplianceWorkspace,
  } = timelineAccess;
  const timelineEntityTotal = useMemo(
    () => timelineSummary.entityCounts.reduce((total, entry) => total + entry.count, 0),
    [timelineSummary.entityCounts],
  );
  const routeAccess = useMemo(
    () => ({
      patientId,
      canOpenDocumentsWorkspace,
      canViewContracts,
      canViewInvoices,
      canOpenComplianceWorkspace,
    }),
    [
      canOpenComplianceWorkspace,
      canOpenDocumentsWorkspace,
      canViewContracts,
      canViewInvoices,
      patientId,
    ],
  );
  const timelineLang = lang === "de" ? "de" : "ru";
  const showInitialEmptyLoader =
    tabLoading && timelineTotal === 0 && timeline.length === 0 && !hasTimelineFilters;

  return (
    <TabsContent value="timeline" className="space-y-4 mt-4 min-h-[400px]">
      {showInitialEmptyLoader ? (
        <TabLoader />
      ) : timelineTotal === 0 && timeline.length === 0 && !hasTimelineFilters ? (
        <EmptyCell>
          {l("patients_no_timeline_events_have_been_recorded_for_this_patient_y")}
        </EmptyCell>
      ) : (
        <div className="overflow-hidden rounded-xl border border-border bg-card shadow-xs">
          <WritableScope>
          <div className="relative z-30 flex flex-wrap items-center gap-2 border-b border-border/70 bg-card px-3 py-3">
            <NativeComboboxSelect
              key={`entity-${timelineTotal}`}
              value={timelineEntityFilter}
              onChange={(event) => onTimelineEntityFilterChange(event.target.value ?? "all")}
              className="h-8 w-full rounded-lg bg-field text-[13px] sm:w-[190px]"
            >
              <option value="all">
                {l("patients_all")} · {timelineEntityTotal}
              </option>
              {timelineSummary.entityCounts.map((entry) => (
                <option key={entry.entityType} value={entry.entityType}>
                  {localizeTimelineEntityType(entry.entityType, l)} · {entry.count}
                </option>
              ))}
            </NativeComboboxSelect>
            <NativeComboboxSelect
              value={timelineRangeFilter}
              onChange={(event) =>
                onTimelineRangeFilterChange((event.target.value as PatientTimelineRangeFilter) ?? "all")
              }
              className="h-8 w-full rounded-lg bg-field text-[13px] sm:w-[150px]"
            >
              {localizedTimelineRangeOptions.map((option) => (
                <option key={option.value} value={option.value}>
                  {option.label}
                </option>
              ))}
            </NativeComboboxSelect>
            <NativeComboboxSelect
              value={timelineCategoryFilter}
              onChange={(event) => onTimelineCategoryFilterChange(event.target.value ?? "all")}
              className="h-8 w-full rounded-lg bg-field text-[13px] sm:w-[190px]"
            >
              <option value="all">{l("patients_all_categories")}</option>
              {timelineCategoryOptions.map((category) => (
                <option key={category} value={category}>
                  {localizeTimelineCategory(category, l)}
                </option>
              ))}
            </NativeComboboxSelect>
            <NativeComboboxSelect
              value={timelineSourceFilter}
              onChange={(event) => onTimelineSourceFilterChange(event.target.value ?? "all")}
              className="h-8 w-full rounded-lg bg-field text-[13px] sm:w-[180px]"
            >
              <option value="all">{l("patients_all_sources")}</option>
              {timelineSourceOptions.map((source) => (
                <option key={source} value={source}>
                  {localizeTimelineSource(source, l)}
                </option>
              ))}
            </NativeComboboxSelect>
            <div className="relative min-w-0 basis-full sm:min-w-[180px] sm:flex-1">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
              <Input
                value={timelineSearch}
                onChange={(event) => onTimelineSearchChange(event.target.value)}
                placeholder={commonSearch}
                className="h-8 rounded-lg bg-field pl-8 text-[13px]"
              />
            </div>
            {hasTimelineFilters ? (
              <Button
                type="button"
                variant="ghost"
                size="xs"
                className="shrink-0"
                onClick={onResetTimelineFilters}
              >
                {l("patients_reset_filters")}
              </Button>
            ) : null}
          </div>
          </WritableScope>
          <DataTablePager
            pageIndex={timelineLimit > 0 ? Math.floor(timelineOffset / timelineLimit) : 0}
            pageSize={timelineLimit}
            totalPages={Math.max(1, Math.ceil(timelineTotal / Math.max(1, timelineLimit)))}
            totalRows={timelineTotal}
            previousLabel={l("patients_previous")}
            nextLabel={l("patients_next")}
            onPageChange={(page) => onTimelineOffsetChange(page * timelineLimit)}
          />

          {tabLoading ? (
            <div className="px-4 py-6">
              <TabLoader />
            </div>
          ) : filteredTimeline.length === 0 ? (
            <div className="px-4 py-6">
              <EmptyCell>
                {l("patients_no_timeline_events_match_the_current_filters")}
              </EmptyCell>
            </div>
          ) : (
            <PatientTimelineGroupsList
              groupedTimeline={groupedTimeline}
              routeAccess={routeAccess}
              l={l}
              lang={timelineLang}
              statusColors={statusColors}
              statusLabel={statusLabel}
              formatDateTime={formatDateTime}
              onOpenRoute={onOpenRoute}
            />
          )}
        </div>
      )}
    </TabsContent>
  );
});
