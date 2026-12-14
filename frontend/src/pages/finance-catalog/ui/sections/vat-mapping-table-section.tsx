import { useMemo } from "react";

import {
  DataTablePager,
  useDataTablePagination,
} from "@/components/data-table/data-table-pager";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { EmptyCell } from "@/components/ui-shell";
import { Badge } from "@/components/ui/badge";
import { agencyServiceNameLabel } from "@/lib/agency-service-labels";
import { useLang } from "@/lib/i18n";

import {
  catalogEffectiveVatRate,
  taxProfileLabel,
  vatSourceLabel,
} from "../../model/finance-catalog-model";
import type { CatalogTaxProfile } from "../../model/types";

export type VatMappingTableSectionProps = {
  loading: boolean;
  catalogRows: CatalogTaxProfile[];
};

export function VatMappingTableSection({
  loading,
  catalogRows,
}: VatMappingTableSectionProps) {
  const { t, lang } = useLang();

  const vatMappingPagination = useDataTablePagination(
    catalogRows,
    "agency-service-vat-mapping",
  );

  const vatMappingColumns = useMemo<ColumnDef<CatalogTaxProfile>[]>(
    () => [
      {
        id: "service",
        label: t.finance_catalog_service,
        accessor: (row) =>
          agencyServiceNameLabel(row.service_key, row.service_name, t),
        filterType: "text",
        sortable: true,
        searchable: true,
        required: true,
        width: 280,
        render: (row) => (
          <span className="truncate font-mono text-xs text-foreground">
            {agencyServiceNameLabel(row.service_key, row.service_name, t)}
          </span>
        ),
      },
      {
        id: "vat_rate",
        label: t.finance_catalog_vat_label,
        accessor: (row) => Number(catalogEffectiveVatRate(row)) || 0,
        filterType: "number",
        sortable: true,
        width: 110,
        render: (row) => {
          const effective = catalogEffectiveVatRate(row);
          const differs = Number(effective) !== Number(row.vat_rate);
          return (
            <span
              className="block text-right font-mono text-xs tabular-nums text-foreground"
              title={
                differs
                  ? t.finance_catalog_vat_effective_hint.replace(
                      "{rate}",
                      `${String(row.vat_rate).replace(".", ",")} %`,
                    )
                  : undefined
              }
            >
              {String(effective).replace(".", ",")} %
            </span>
          );
        },
      },
      {
        id: "vat_source",
        label: t.finance_catalog_source,
        accessor: (row) => vatSourceLabel(row.vat_source, t),
        filterType: "enum",
        sortable: true,
        width: 160,
        render: (row) => (
          <Badge variant="outline" className="rounded-full font-mono text-[10px]">
            {vatSourceLabel(row.vat_source, t)}
          </Badge>
        ),
      },
      {
        id: "tax_profile",
        label: t.finance_catalog_tax_profile_prefix,
        accessor: (row) =>
          taxProfileLabel(row.tax_profile_name, row.tax_profile_key, t, lang),
        filterType: "text",
        sortable: true,
        searchable: true,
        width: 240,
        render: (row) => (
          <span className="truncate text-xs text-foreground">
            {taxProfileLabel(
              row.tax_profile_name,
              row.tax_profile_key,
              t,
              lang,
            )}
          </span>
        ),
      },
    ],
    [lang, t],
  );

  return (
    <DataTableSurface
      loading={loading}
      rows={vatMappingPagination.pagedRows}
      columns={vatMappingColumns}
      dictionary={t as unknown as Record<string, string>}
      rowId={(row) => row.catalog_id}
      mobilePrimaryColumnId="service"
      mobileDetailColumnIds={["vat_rate", "vat_source", "tax_profile"]}
      emptyState={<EmptyCell>{t.finance_catalog_empty_mapping}</EmptyCell>}
      tableClassName="max-h-[560px]"
      toolbarStart={
        <>
          <span className="flex h-8 shrink-0 items-center gap-2 self-end text-[13px] font-semibold tracking-tight text-foreground">
            <span
              aria-hidden
              className="size-1.5 shrink-0 rounded-full bg-[var(--dot,var(--brand))]"
            />
            {t.finance_catalog_agency_service_vat_mapping}
          </span>
          <span
            aria-hidden
            className="mx-1 mb-2 hidden h-4 w-px shrink-0 self-end bg-border sm:block"
          />
        </>
      }
      toolbarAfter={
        <DataTablePager
          pageIndex={vatMappingPagination.pageIndex}
          pageSize={vatMappingPagination.pageSize}
          totalPages={vatMappingPagination.totalPages}
          totalRows={vatMappingPagination.totalRows}
          previousLabel={t.pagination_previous}
          nextLabel={t.pagination_next}
          onPageChange={vatMappingPagination.onPageChange}
        />
      }
    />
  );
}
