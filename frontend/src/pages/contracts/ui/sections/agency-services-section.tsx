import { useMemo, type SetStateAction } from "react";
import { BookOpen, Plus, Search, X } from "lucide-react";

import { DataTableSurface } from "@/components/data-table/data-table-surface";
import { ToolbarField } from "@/components/data-table/toolbar-field";
import type { ColumnDef } from "@/components/data-table/types";
import { Banner as ShellBanner } from "@/components/record-workspace/recipes";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import { inputClass as shellInputClassName } from "@/components/ui-shell";
import {
  agencyCatalogItemDescription,
  agencyCatalogItemName,
  agencyServiceUnitLabel,
} from "@/lib/agency-service-labels";
import type { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import {
  DEFAULT_AGENCY_SERVICE_FILTERS,
  formatCurrency,
  formatDateTime,
  valueToInput,
} from "../../model/contracts-model";
import {
  selectClassName,
  useContractTablePagination,
  type ContractsPageText,
} from "../../model/contracts-page-helpers";
import type { AgencyServiceFilters, AgencyServiceItem } from "../../model/types";
import { ContractsPager, EmptyState } from "../shared/contracts-primitives";

export function AgencyServicesSection({
  filteredAgencyServices,
  agencyServiceFilters,
  agencyServicesLoading,
  agencyServicesError,
  activeServiceId,
  canManageCatalog,
  lang,
  locale,
  t,
  text,
  onFiltersChange,
  onEditAgencyService,
  onOpenNewAgencyService,
}: {
  filteredAgencyServices: AgencyServiceItem[];
  agencyServiceFilters: AgencyServiceFilters;
  agencyServicesLoading: boolean;
  agencyServicesError: string | null;
  activeServiceId: string | null;
  canManageCatalog: boolean;
  lang: "de" | "ru";
  locale: string;
  t: ReturnType<typeof useLang>["t"];
  text: ContractsPageText;
  onFiltersChange: (nextValue: SetStateAction<AgencyServiceFilters>) => void;
  onEditAgencyService: (service: AgencyServiceItem) => void;
  onOpenNewAgencyService: () => void;
}) {
  const pagination = useContractTablePagination(
    filteredAgencyServices,
    JSON.stringify(agencyServiceFilters),
  );

  const columns = useMemo<ColumnDef<AgencyServiceItem>[]>(
    () => [
      {
        id: "service_name",
        label: text.serviceName,
        accessor: (row) => agencyCatalogItemName(row, t, lang),
        sortable: true,
        required: true,
        width: 260,
        render: (row) => (
          <span className="font-mono text-xs text-foreground">
            {agencyCatalogItemName(row, t, lang)}
          </span>
        ),
      },
      {
        id: "description",
        label: text.description,
        accessor: (row) => agencyCatalogItemDescription(row, t, lang),
        width: 460,
        render: (row) => (
          <span
            className="block truncate text-xs text-foreground"
            title={agencyCatalogItemDescription(row, t, lang)}
          >
            {agencyCatalogItemDescription(row, t, lang)}
          </span>
        ),
      },
      {
        id: "unit_price",
        label: text.unitPrice,
        accessor: (row) => Number(row.unit_price ?? 0),
        filterType: "number",
        sortable: true,
        width: 140,
        render: (row) => (
          <span className="money text-foreground">{formatCurrency(row.unit_price, row.currency)}</span>
        ),
      },
      {
        id: "unit_label",
        label: text.unit,
        accessor: (row) => agencyServiceUnitLabel(row.unit_label, t),
        width: 120,
        render: (row) => (
          <span className="text-xs text-foreground">
            {agencyServiceUnitLabel(row.unit_label, t)}
          </span>
        ),
      },
      {
        id: "vat_rate",
        label: text.vatPercent,
        accessor: (row) => Number(valueToInput(row.vat_rate)) || 0,
        filterType: "number",
        width: 120,
        render: (row) => `${valueToInput(row.vat_rate) || "0"}%`,
      },
      {
        id: "is_active",
        label: t.users_status,
        accessor: (row) => (row.is_active ? "active" : "inactive"),
        width: 140,
        render: (row) => (
          <Badge
            variant="outline"
            className={cn(
              "rounded-full",
              row.is_active
                ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                : "border-slate-200 bg-slate-100 text-slate-600",
            )}
          >
            {row.is_active ? text.activeState : text.inactiveState}
          </Badge>
        ),
      },
      {
        id: "updated_at",
        label: text.updated,
        accessor: (row) => row.updated_at ?? "",
        sortable: true,
        width: 180,
        render: (row) => (
          <span className="text-xs text-foreground">
            {formatDateTime(row.updated_at, locale, t.common_not_set)}
          </span>
        ),
      },
    ],
    [lang, locale, t, text],
  );

  return (
    <section>
      {agencyServicesError ? (
        <div className="mb-3">
          <ShellBanner tone="error">{agencyServicesError}</ShellBanner>
        </div>
      ) : null}

      <DataTableSurface
        rows={pagination.pagedRows}
        columns={columns}
        rowId={(row) => row.id}
        defaultDensity="compact"
        mobilePrimaryColumnId="service_name"
        mobileDetailColumnIds={["unit_price", "unit_label", "vat_rate", "is_active", "description", "updated_at"]}
        dictionary={t as unknown as Record<string, string>}
        loading={agencyServicesLoading}
        activeRowId={activeServiceId}
        onRowClick={canManageCatalog ? onEditAgencyService : undefined}
        toolbarStart={
          <>
            <h2 className="flex h-8 shrink-0 items-center self-end text-[13px] font-semibold tracking-tight text-foreground">
              <SectionHeading icon={BookOpen}>{text.agencyServiceTitle}</SectionHeading>
            </h2>
            <span aria-hidden className="mx-1 mb-2 hidden h-4 w-px shrink-0 self-end bg-border sm:block" />
            <ToolbarField label={t.common_search} className="w-full min-w-0 flex-1 sm:w-auto sm:min-w-[220px] sm:max-w-sm">
              <div className="relative">
                <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
                <Input
                  type="search"
                  aria-label={text.agencyServiceSearchPlaceholder}
                  value={agencyServiceFilters.search}
                  data-readonly="exempt"
                  onChange={(event) =>
                    onFiltersChange((current) => ({
                      ...current,
                      search: event.target.value,
                    }))
                  }
                  className={cn(shellInputClassName, "h-9 rounded-md bg-field pl-8 text-base pointer-coarse:text-base lg:h-8 lg:text-xs")}
                  placeholder={text.agencyServiceSearchPlaceholder}
                />
              </div>
            </ToolbarField>
            <ToolbarField label={t.users_status} className="w-full sm:w-auto">
              <NativeComboboxSelect
                value={agencyServiceFilters.activeOnly || "__all__"}
                onChange={(event) =>
                  onFiltersChange((current) => ({
                    ...current,
                    activeOnly:
                      event.target.value && event.target.value !== "__all__"
                        ? event.target.value
                        : "",
                  }))
                }
                className={cn(selectClassName, "min-h-9 w-full min-w-0 rounded-md bg-field text-xs pointer-coarse:min-h-11 sm:w-[180px] lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
              >
                <option value="true">{text.activeOnly}</option>
                <option value="__all__">{text.allStatuses}</option>
                <option value="false">{text.inactiveOnly}</option>
              </NativeComboboxSelect>
            </ToolbarField>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
              onClick={() => onFiltersChange(DEFAULT_AGENCY_SERVICE_FILTERS)}
            >
              <X className="size-3.5" />
              {t.access_reset}
            </Button>
          </>
        }
        toolbarAfter={
          <ContractsPager
            pageIndex={pagination.pageIndex}
            totalPages={pagination.totalPages}
            totalRows={pagination.totalRows}
            onPageChange={pagination.onPageChange}
            previousLabel={t.pagination_previous}
            nextLabel={t.pagination_next}
          />
        }
        emptyState={
          <EmptyState
            title={text.noCatalogItems}
            description={text.noCatalogItemsDescription}
            action={
              canManageCatalog ? (
                <Button type="button" className="h-9 rounded-lg px-3.5" onClick={onOpenNewAgencyService}>
                  <Plus className="size-4" />
                  {text.createCatalogItem}
                </Button>
              ) : null
            }
          />
        }
      />
    </section>
  );
}
