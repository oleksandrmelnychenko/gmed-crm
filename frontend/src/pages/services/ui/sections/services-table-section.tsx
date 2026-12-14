import { Fragment, useCallback, useMemo, useState } from "react";
import { ConciergeBell, RefreshCw, Search } from "lucide-react";

import { ColumnVisibilityMenu } from "@/components/data-table/column-visibility-menu";
import { DataTable } from "@/components/data-table/data-table";
import { FilterBuilder } from "@/components/data-table/filter-builder";
import { applyFilters } from "@/components/data-table/filter-logic";
import { SortBuilder } from "@/components/data-table/sort-builder";
import { applySort } from "@/components/data-table/sort-logic";
import { ToolbarField } from "@/components/data-table/toolbar-field";
import type {
  ColumnDef,
  DensityLevel,
  FilterPredicate,
  SortStack,
} from "@/components/data-table/types";
import { EmptyCell, checkboxClass } from "@/components/ui-shell";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { PortalDateChip } from "@/components/ui/portal-date-chip";
import { SectionHeading } from "@/components/ui/section-heading";
import { useLang, type Lang, type Translations } from "@/lib/i18n";
import { formatPortalTimeWindow } from "@/lib/portal-datetime";
import { cn } from "@/lib/utils";
import {
  SERVICE_KIND_ICONS,
  serviceKindLabel,
  type StaffConciergeService,
} from "@/pages/concierge/service-form";
import {
  conciergeServiceStatusTone,
  usePortalLabels,
} from "@/pages/patients/model/portal-shared";
import type { ProviderTaxonomyNode } from "@/pages/providers/model/types";
import { ProviderTaxonomyCascadeSelect } from "@/pages/providers/ui/provider-taxonomy-cascade-select";

import {
  DEFAULT_FROZEN_COLUMNS,
  MAX_FROZEN_COLUMNS,
  STAFF_SERVICES_PAGE_SIZE,
  billingStatusLabel,
  billingStatusTone,
  serviceSourceLabel,
  serviceStatusLabel,
  serviceTaxonomyLabel,
} from "../../model/services-page-model";
import { ServicesPager, ServiceTaxonomyBadge } from "../shared/service-ui-primitives";

function buildServiceColumns(
  t: Translations,
  lang: Lang,
  formatCurrency: (value: unknown, currency?: string | null) => string,
): ColumnDef<StaffConciergeService>[] {
  return [
    {
      id: "title",
      label: t.staff_services_column_service,
      accessor: (row) => row.title,
      filterType: "text",
      pinned: "left",
      width: 260,
      sortable: true,
      render: (row) => (
        <>
          <span className="hidden truncate text-xs text-foreground sm:block">{row.title}</span>
          <span className="sm:hidden">
            <SectionHeading icon={SERVICE_KIND_ICONS[row.service_kind] ?? ConciergeBell}>
              {row.title}
            </SectionHeading>
          </span>
        </>
      ),
    },
    {
      id: "status",
      label: t.staff_services_column_status,
      accessor: (row) => row.status,
      filterType: "enum",
      filterOptions: ["planned", "booked", "confirmed", "in_service", "completed", "cancelled"].map(
        (value) => ({ value, label: serviceStatusLabel(value, t) }),
      ),
      width: 130,
      sortable: true,
      render: (row) => (
        <Badge
          variant="outline"
          className={cn("rounded-full", conciergeServiceStatusTone(row.status))}
        >
          {serviceStatusLabel(row.status, t)}
        </Badge>
      ),
    },
    {
      id: "billing_status",
      label: t.staff_services_column_billing,
      accessor: (row) => row.billing_status,
      filterType: "enum",
      filterOptions: ["draft", "ready", "billed", "settled", "waived", "reversed"].map((value) => ({
        value,
        label: billingStatusLabel(value, t),
      })),
      width: 110,
      sortable: true,
      render: (row) => (
        <Badge
          variant="outline"
          className={cn("rounded-full", billingStatusTone(row.billing_status))}
        >
          {billingStatusLabel(row.billing_status, t)}
        </Badge>
      ),
    },
    {
      id: "patient",
      label: t.staff_services_column_patient,
      accessor: (row) => row.patient_name,
      filterType: "text",
      width: 200,
      sortable: true,
      render: (row) => (
        <span className="truncate text-xs text-foreground">{row.patient_name}</span>
      ),
    },
    {
      id: "schedule",
      label: t.staff_services_column_schedule,
      accessor: (row) => row.starts_at,
      filterType: "date",
      width: 300,
      sortable: true,
      render: (row) => {
        const range = formatPortalTimeWindow(row.starts_at, row.ends_at);
        if (!range) return <span className="text-xs">{t.common_not_set}</span>;
        return (
          <PortalDateChip>
            {!row.starts_at && <>{t.staff_services_form_end}: </>}
            {!row.ends_at && <>{t.staff_services_form_start}: </>}
            {range.split(" ").map((part, index) => (
              <Fragment key={index}>
                {index > 0 && " "}
                <span className="whitespace-nowrap">{part}</span>
              </Fragment>
            ))}
          </PortalDateChip>
        );
      },
    },
    {
      id: "service_kind",
      label: t.staff_services_column_kind,
      accessor: (row) => row.service_kind,
      filterType: "enum",
      filterOptions: [
        "hotel",
        "transfer",
        "vip_terminal",
        "flight",
        "chauffeur",
        "translation_support",
      ].map((value) => ({ value, label: serviceKindLabel(value, t) })),
      width: 140,
      sortable: true,
      render: (row) => (
        <Badge variant="outline" className="rounded-full">
          {serviceKindLabel(row.service_kind, t)}
        </Badge>
      ),
    },
    {
      id: "taxonomy",
      label: t.services_category,
      accessor: (row) => serviceTaxonomyLabel(row, lang, t.common_not_set),
      filterType: "text",
      width: 180,
      sortable: true,
      render: (row) => (
        <ServiceTaxonomyBadge
          label={serviceTaxonomyLabel(row, lang)}
          toneKey={row.taxonomy_node_code}
          fallback={t.common_not_set}
        />
      ),
    },
    {
      id: "request_source",
      label: t.staff_services_column_source,
      accessor: (row) => row.request_source,
      filterType: "enum",
      filterOptions: ["patient_portal", "appointment_bootstrap", "care_team"].map((value) => ({
        value,
        label: serviceSourceLabel(value, t),
      })),
      width: 160,
      sortable: true,
      render: (row) => (
        <Badge variant="outline" className="rounded-full">
          {serviceSourceLabel(row.request_source, t)}
        </Badge>
      ),
    },
    {
      id: "vendor",
      label: t.staff_services_column_vendor,
      accessor: (row) => row.vendor_name,
      filterType: "text",
      width: 180,
      sortable: true,
      render: (row) =>
        row.vendor_name ? (
          <span className="truncate text-xs text-foreground">{row.vendor_name}</span>
        ) : (
          <span className="truncate text-xs text-muted-foreground">
            {row.provider_name ?? t.common_not_set}
          </span>
        ),
    },
    {
      id: "booking",
      label: t.staff_services_column_booking,
      accessor: (row) => row.booking_reference,
      filterType: "text",
      width: 140,
      sortable: true,
      render: (row) => (
        <span className="truncate font-mono text-xs text-foreground tabular-nums">
          {row.booking_reference ?? t.common_not_set}
        </span>
      ),
    },
    {
      id: "cost",
      label: t.staff_services_column_cost,
      accessor: (row) => Number(row.actual_cost ?? row.cost_estimate ?? 0),
      filterType: "number",
      width: 110,
      sortable: true,
      render: (row) => {
        const cost = row.actual_cost ?? row.cost_estimate;
        return (
          <span className="truncate text-xs tabular-nums text-foreground">
            {cost ? <span className="money">{formatCurrency(cost)}</span> : t.common_not_set}
          </span>
        );
      },
    },
    {
      id: "concierge",
      label: t.staff_services_column_concierge,
      accessor: (row) => row.assigned_concierge_name,
      filterType: "text",
      width: 170,
      sortable: true,
      render: (row) => (
        <span className="truncate text-xs text-foreground">
          {row.assigned_concierge_name ?? t.common_not_set}
        </span>
      ),
    },
  ];
}

export type ServicesTableSectionProps = {
  items: StaffConciergeService[];
  refreshing: boolean;
  search: string;
  onSearchChange: (value: string) => void;
  mineOnly: boolean;
  onMineOnlyChange: (value: boolean) => void;
  taxonomyNodeId: string;
  onTaxonomyNodeIdChange: (value: string) => void;
  taxonomyNodes: ProviderTaxonomyNode[];
  lookupsLoading: boolean;
  filterPredicates: FilterPredicate[];
  onFilterPredicatesChange: (value: FilterPredicate[]) => void;
  sortStack: SortStack;
  onSortStackChange: (value: SortStack) => void;
  density: DensityLevel;
  hiddenColumns: string[];
  onHiddenColumnsChange: (value: string[]) => void;
  frozenColumns: string[];
  onFrozenColumnsChange: (value: string[] | ((current: string[]) => string[])) => void;
  selectedServiceId: string | null;
  onRowClick: (service: StaffConciergeService) => void;
  onRefresh: () => void;
};

export function ServicesTableSection({
  items,
  refreshing,
  search,
  onSearchChange,
  mineOnly,
  onMineOnlyChange,
  taxonomyNodeId,
  onTaxonomyNodeIdChange,
  taxonomyNodes,
  lookupsLoading,
  filterPredicates,
  onFilterPredicatesChange,
  sortStack,
  onSortStackChange,
  density,
  hiddenColumns,
  onHiddenColumnsChange,
  frozenColumns,
  onFrozenColumnsChange,
  selectedServiceId,
  onRowClick,
  onRefresh,
}: ServicesTableSectionProps) {
  const { lang, t } = useLang();
  const { formatPortalCurrency } = usePortalLabels();

  const baseColumns = useMemo(
    () => buildServiceColumns(t, lang, formatPortalCurrency),
    [formatPortalCurrency, lang, t],
  );
  const columns = useMemo<ColumnDef<StaffConciergeService>[]>(() => {
    const frozenSet = new Set(frozenColumns);
    return baseColumns.map((column) => ({
      ...column,
      pinned: frozenSet.has(column.id) ? "left" : column.pinned === "right" ? "right" : undefined,
    }));
  }, [baseColumns, frozenColumns]);

  const accessors = useMemo(() => {
    const map: Record<string, ColumnDef<StaffConciergeService>["accessor"]> = {};
    for (const column of columns) map[column.id] = column.accessor;
    return map;
  }, [columns]);

  const visibleRows = useMemo(() => {
    const filtered = applyFilters(items, filterPredicates, { accessors });
    return applySort(filtered, sortStack, { accessors });
  }, [accessors, filterPredicates, items, sortStack]);

  const servicesPaginationResetKey = JSON.stringify({
    filterPredicates,
    mineOnly,
    search,
    sortStack,
    taxonomyNodeId,
  });
  const [servicesPaginationState, setServicesPaginationState] = useState(() => ({
    pageIndex: 0,
    resetKey: servicesPaginationResetKey,
  }));
  const servicesPageIndex =
    servicesPaginationState.resetKey === servicesPaginationResetKey
      ? servicesPaginationState.pageIndex
      : 0;
  const servicesTotalPages = Math.max(
    1,
    Math.ceil(visibleRows.length / STAFF_SERVICES_PAGE_SIZE),
  );
  const safeServicesPageIndex = Math.min(servicesPageIndex, servicesTotalPages - 1);
  const pagedVisibleRows = useMemo(() => {
    const start = safeServicesPageIndex * STAFF_SERVICES_PAGE_SIZE;
    return visibleRows.slice(start, start + STAFF_SERVICES_PAGE_SIZE);
  }, [safeServicesPageIndex, visibleRows]);

  function handleServicesPageChange(pageIndex: number) {
    setServicesPaginationState({
      pageIndex,
      resetKey: servicesPaginationResetKey,
    });
  }

  const handleColumnFreezeChange = useCallback(
    (columnId: string, frozen: boolean) => {
      if (frozen) {
        onFrozenColumnsChange((current) =>
          current.includes(columnId) || current.length >= MAX_FROZEN_COLUMNS
            ? current
            : [...current, columnId],
        );
      } else {
        onFrozenColumnsChange((current) => current.filter((id) => id !== columnId));
      }
    },
    [onFrozenColumnsChange],
  );

  const operatorLabels = useMemo(
    () => ({
      contains: t.filter_op_contains,
      does_not_contain: t.filter_op_does_not_contain,
      is_empty: t.filter_op_is_empty,
      is_not_empty: t.filter_op_is_not_empty,
      is: t.filter_op_is,
      is_not: t.filter_op_is_not,
      is_any_of: t.filter_op_is_any_of,
      is_none_of: t.filter_op_is_none_of,
      has_any: t.filter_op_has_any,
      has_all: t.filter_op_has_all,
      has_none: t.filter_op_has_none,
      before: t.filter_op_before,
      after: t.filter_op_after,
      between: t.filter_op_between,
      last_n_days: t.filter_op_last_n_days,
      equals: t.filter_op_equals,
    }),
    [t],
  );

  return (
    <div className="overflow-hidden rounded-lg border border-border/70 bg-card shadow-sm">
      <div className="relative z-30 flex flex-wrap items-end gap-2 border-b border-border/70 bg-card px-3 py-2 sm:gap-1.5">
        <ToolbarField
          label={t.common_search}
          className="min-w-0 flex-[1_1_12rem] sm:min-w-[220px] sm:flex-1 sm:max-w-sm"
        >
          <div className="relative">
            <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
            <Input
              value={search}
              onChange={(event) => onSearchChange(event.target.value)}
              placeholder={t.staff_services_search_placeholder}
              className="h-8 w-full rounded-md bg-field pl-8 text-xs"
            />
          </div>
        </ToolbarField>

        <label className="flex h-8 shrink-0 items-center gap-1.5 self-end rounded-md border border-input bg-field px-2.5 text-xs text-foreground">
          <input
            type="checkbox"
            checked={mineOnly}
            onChange={(event) => onMineOnlyChange(event.target.checked)}
            className={checkboxClass}
          />
          {t.staff_services_mine}
        </label>

        <ToolbarField label={t.services_category} className="w-full sm:w-auto">
          <ProviderTaxonomyCascadeSelect
            value={taxonomyNodeId}
            nodes={taxonomyNodes}
            providerType="non_medical"
            mode="any"
            placeholder={t.services_category}
            allLabel={t.services_all_categories}
            containerClassName="w-full sm:w-auto sm:shrink-0"
            selectClassName="h-8 w-full min-w-0 rounded-md bg-field text-xs sm:w-auto sm:min-w-[180px]"
            disabled={lookupsLoading && taxonomyNodes.length === 0}
            aria-label={t.services_category}
            onChange={onTaxonomyNodeIdChange}
          />
        </ToolbarField>

        <FilterBuilder
          columns={columns}
          rows={items}
          filters={filterPredicates}
          onChange={onFilterPredicatesChange}
          translations={{
            addFilter: t.table_filter,
            clearAll: t.common_clear,
            searchPlaceholder: t.table_filter_search_fields,
            noFields: t.table_filter_no_fields,
            remove: t.table_filter_remove,
            valuePlaceholder: t.common_value,
            yes: t.common_yes,
            no: t.common_no,
            operatorLabels,
          }}
        />

        <SortBuilder
          columns={columns}
          value={sortStack}
          onChange={onSortStackChange}
          translations={{
            addSort: t.table_sort_add,
            clearAll: t.table_sort_clear,
            ascending: t.table_sort_ascending,
            descending: t.table_sort_descending,
            emptyHint: t.common_sort,
            moveUp: t.table_sort_move_up,
            moveDown: t.table_sort_move_down,
            remove: t.table_sort_remove,
          }}
        />

        <div className="flex items-center gap-1">
          <ColumnVisibilityMenu
            columns={columns}
            hiddenColumns={hiddenColumns}
            onChange={onHiddenColumnsChange}
            defaultHidden={[]}
            frozenColumns={frozenColumns}
            onFrozenColumnsChange={onFrozenColumnsChange}
            defaultFrozen={DEFAULT_FROZEN_COLUMNS}
            maxFrozenColumns={MAX_FROZEN_COLUMNS}
            buttonLabel={t.table_columns}
            searchPlaceholder={t.table_columns_search}
            resetLabel={t.common_reset}
            showAllLabel={t.table_columns_show_all}
            hideAllLabel={t.table_columns_hide_all}
            noMatchLabel={t.common_no_results}
            requiredNoteLabel={t.table_columns_required}
            freezeLabel={t.table_columns_freeze}
            unfreezeLabel={t.table_columns_unfreeze}
            frozenNoteLabel={t.table_columns_frozen}
          />
        </div>

        <div className="ml-auto flex shrink-0 items-center gap-1.5">
          <Button
            type="button"
            variant="outline"
            size="icon-sm"
            title={t.common_refresh}
            aria-label={t.common_refresh}
            onClick={onRefresh}
          >
            <RefreshCw className={cn("size-3.5", refreshing && "animate-spin")} />
          </Button>
        </div>
      </div>

      <ServicesPager
        pageIndex={safeServicesPageIndex}
        totalPages={servicesTotalPages}
        totalRows={visibleRows.length}
        previousLabel={t.pagination_previous}
        nextLabel={t.pagination_next}
        onPageChange={handleServicesPageChange}
      />

      {items.length === 0 ? (
        <div className="p-6">
          <EmptyCell>{t.staff_services_empty}</EmptyCell>
        </div>
      ) : (
        <DataTable
          rows={pagedVisibleRows}
          columns={columns}
          hiddenColumns={hiddenColumns}
          sort={sortStack}
          onSortChange={onSortStackChange}
          onColumnFreezeChange={handleColumnFreezeChange}
          isColumnFreezeDisabled={(column, nextFrozen) =>
            nextFrozen &&
            !frozenColumns.includes(column.id) &&
            frozenColumns.length >= MAX_FROZEN_COLUMNS
          }
          density={density}
          mobilePrimaryColumnId="title"
          rowId={(row) => row.id}
          activeRowId={selectedServiceId}
          onRowClick={onRowClick}
          className="min-h-[480px] rounded-none border-0 shadow-none"
        />
      )}
    </div>
  );
}
