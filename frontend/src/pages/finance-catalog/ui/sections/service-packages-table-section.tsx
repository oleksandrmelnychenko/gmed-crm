import {
  createContext,
  useCallback,
  useContext,
  useMemo,
  useState,
} from "react";
import { ChevronDown, CornerDownRight, Pencil, Plus } from "lucide-react";

import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { EmptyCell } from "@/components/ui-shell";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  agencyServiceNameLabel,
  agencyServiceUnitCount,
} from "@/lib/agency-service-labels";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import {
  dateLabel,
  formatMoney,
  pricePeriodState,
  priceVersionNameLabel,
  seedTaxProfileText,
  sortPriceVersionsForDisplay,
} from "../../model/finance-catalog-model";
import type {
  PackageTableRow,
  ServicePackage,
  ServicePackagePriceVersion,
} from "../../model/types";

const EMPTY_EXPANDED_PACKAGES: ReadonlySet<string> = new Set();

type PackageTableExpandContextValue = {
  expandedIds: ReadonlySet<string>;
  onToggleExpanded: (packageId: string) => void;
};

const PackageTableExpandContext = createContext<PackageTableExpandContextValue>(
  {
    expandedIds: EMPTY_EXPANDED_PACKAGES,
    onToggleExpanded: () => undefined,
  },
);

function PackagePricesToggleCell({
  rowId,
  priceCount,
  childCount,
  countTemplate,
}: {
  rowId: string;
  priceCount: number;
  childCount: number;
  countTemplate: string;
}) {
  const { expandedIds, onToggleExpanded } = useContext(
    PackageTableExpandContext,
  );
  const expanded = expandedIds.has(rowId);
  return (
    <button
      type="button"
      className="flex min-h-8 w-fit items-center gap-1.5 rounded-md focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/30 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0"
      aria-expanded={expanded}
      disabled={childCount === 0}
      onClick={(event) => {
        event.stopPropagation();
        onToggleExpanded(rowId);
      }}
    >
      <Badge
        variant="outline"
        className="h-5 shrink-0 rounded-full border-orange-200 bg-orange-50 px-2 py-0 text-[10px] font-semibold text-orange-700 tabular-nums"
      >
        {countTemplate.replace("{count}", String(priceCount))}
      </Badge>
      {childCount > 0 ? (
        <ChevronDown
          className={cn(
            "size-3.5 shrink-0 text-muted-foreground transition-transform",
            expanded && "rotate-180",
          )}
        />
      ) : null}
    </button>
  );
}

export type ServicePackagesTableSectionProps = {
  loading: boolean;
  servicePackages: ServicePackage[];
  canManageTaxProfiles: boolean;
  onCreatePackage: () => void;
  onEditPackage: (pkg: ServicePackage) => void;
  onOpenServicePackagePriceVersion: (
    pkg: ServicePackage,
    version?: ServicePackagePriceVersion,
  ) => void;
};

export function ServicePackagesTableSection({
  loading,
  servicePackages,
  canManageTaxProfiles,
  onCreatePackage,
  onEditPackage,
  onOpenServicePackagePriceVersion,
}: ServicePackagesTableSectionProps) {
  const { t, lang } = useLang();

  const [expandedPackages, setExpandedPackages] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  const togglePackageExpanded = useCallback((packageId: string) => {
    setExpandedPackages((current) => {
      const next = new Set(current);
      if (next.has(packageId)) next.delete(packageId);
      else next.add(packageId);
      return next;
    });
  }, []);

  const packageTableRows = useMemo<PackageTableRow[]>(
    () =>
      servicePackages.map((pkg) => ({
        rowId: pkg.id,
        kind: "package",
        name: pkg.name,
        itemCount: pkg.items?.length ?? 0,
        childCount: (pkg.items?.length ?? 0) + (pkg.price_versions?.length ?? 0),
        gross: Number(pkg.base_price_gross) || 0,
        net: Number(pkg.base_price_net) || 0,
        vat: Number(pkg.base_price_vat) || 0,
        currency: pkg.currency,
        isActive: pkg.is_active,
        description: pkg.description ?? "",
        pkg,
      })),
    [servicePackages],
  );

  const expandPackageRow = useCallback(
    (row: PackageTableRow): PackageTableRow[] | null => {
      if (
        row.kind !== "package" ||
        !row.pkg ||
        !expandedPackages.has(row.rowId)
      ) {
        return null;
      }
      const priceRows: PackageTableRow[] = sortPriceVersionsForDisplay(
        row.pkg.price_versions ?? [],
      ).map((price) => ({
        rowId: `${row.rowId}:price:${price.id}`,
        kind: "price" as const,
        name:
          priceVersionNameLabel(price.name, price.currency) ||
          t.finance_catalog_price_period
            .replace("{from}", dateLabel(price.valid_from))
            .replace(
              "{to}",
              price.valid_to
                ? dateLabel(price.valid_to)
                : t.finance_catalog_open_ended,
            ),
        itemCount: 0,
        childCount: 0,
        gross: Number(price.base_price_gross) || 0,
        net: Number(price.base_price_net) || 0,
        vat: Number(price.base_price_vat) || 0,
        currency: price.currency,
        isActive:
          pricePeriodState(price.valid_from, price.valid_to) === "current",
        description: [
          t.finance_catalog_price_period
            .replace("{from}", dateLabel(price.valid_from))
            .replace(
              "{to}",
              price.valid_to
                ? dateLabel(price.valid_to)
                : t.finance_catalog_open_ended,
            ),
          price.tax_profile_name
            ? seedTaxProfileText(
                price.tax_profile_key,
                price.tax_profile_name,
                "name",
                lang,
              ) ?? price.tax_profile_name
            : null,
        ]
          .filter(Boolean)
          .join(" · "),
        pkg: row.pkg,
        priceVersion: price,
      }));
      const itemRows: PackageTableRow[] = (row.pkg.items ?? []).map((item) => ({
        rowId: `${row.rowId}:item:${item.id}`,
        kind: "item" as const,
        name:
          item.agency_service_name ||
          agencyServiceNameLabel(
            item.service_key ?? "",
            item.agency_service_name ?? null,
            t,
          ) ||
          item.description,
        itemCount: 0,
        childCount: 0,
        gross: 0,
        net: Number(item.agency_service_unit_price) || 0,
        vat: 0,
        currency: item.agency_service_currency || row.currency,
        isActive: true,
        description: item.description,
        quantity: item.included_quantity,
        quantityLabel: agencyServiceUnitCount(
          item.included_quantity,
          item.unit_label,
          t,
          lang,
        ),
      }));
      return [...priceRows, ...itemRows];
    },
    [expandedPackages, lang, t],
  );

  const expandContextValue = useMemo<PackageTableExpandContextValue>(
    () => ({
      expandedIds: expandedPackages,
      onToggleExpanded: togglePackageExpanded,
    }),
    [expandedPackages, togglePackageExpanded],
  );

  const packageTableColumns = useMemo<ColumnDef<PackageTableRow>[]>(
    () => [
      {
        id: "name",
        label: t.finance_catalog_service,
        accessor: (row) => row.name,
        filterType: "text",
        sortable: true,
        searchable: true,
        required: true,
        width: 380,
        render: (row) =>
          row.kind !== "package" ? (
            <div
              className="flex min-w-0 items-center gap-1.5 pl-7"
              title={row.description || undefined}
            >
              <CornerDownRight
                className={cn(
                  "size-3 shrink-0",
                  row.kind === "price"
                    ? "text-amber-600"
                    : "text-foreground/60",
                )}
              />
              <span className="min-w-0">
                <span className="block truncate text-xs font-medium text-foreground">
                  {row.name}
                </span>
                {row.kind === "price" ? (
                  <span className="block truncate font-mono text-[10px] text-muted-foreground">
                    {row.description}
                  </span>
                ) : null}
              </span>
            </div>
          ) : (
            <span className="block truncate font-mono text-xs font-medium text-foreground">
              {row.name}
            </span>
          ),
      },
      {
        id: "prices",
        label: t.finance_catalog_prices_column,
        accessor: (row) =>
          row.kind === "package" ? row.pkg?.price_versions?.length ?? 0 : null,
        filterType: "number",
        sortable: true,
        align: "left",
        width: 130,
        render: (row) =>
          row.kind === "package" ? (
            <PackagePricesToggleCell
              rowId={row.rowId}
              priceCount={row.pkg?.price_versions?.length ?? 0}
              childCount={row.childCount}
              countTemplate={t.finance_catalog_price_versions_count}
            />
          ) : null,
      },
      {
        id: "items",
        label: t.finance_catalog_packages_column,
        accessor: (row) =>
          row.kind === "package" ? row.itemCount : Number(row.quantity) || 0,
        filterType: "number",
        sortable: true,
        width: 110,
        render: (row) =>
          row.kind === "item" ? (
            <span className="tabular-nums text-foreground">
              {row.quantityLabel}
            </span>
          ) : row.kind === "package" ? (
            <span className="tabular-nums text-foreground">{row.itemCount}</span>
          ) : null,
      },
      {
        id: "net",
        label: t.finance_catalog_net_label,
        accessor: (row) => row.net,
        filterType: "number",
        sortable: true,
        width: 130,
        render: (row) => (
          <span
            className={cn(
              "money",
              row.kind === "item" ? "text-muted-foreground" : "text-foreground",
            )}
          >
            {row.net || row.kind === "price"
              ? formatMoney(String(row.net), row.currency)
              : "—"}
          </span>
        ),
      },
      {
        id: "vat",
        label: t.finance_catalog_vat_label,
        accessor: (row) => row.vat,
        filterType: "number",
        sortable: true,
        width: 120,
        render: (row) =>
          row.kind === "item" ? null : (
            <span className="money text-foreground">
              {formatMoney(String(row.vat), row.currency)}
            </span>
          ),
      },
      {
        id: "gross",
        label: t.finance_catalog_package_total,
        accessor: (row) => row.gross,
        filterType: "number",
        sortable: true,
        width: 140,
        render: (row) =>
          row.kind === "item" ? null : (
            <span className="money text-foreground">
              {formatMoney(String(row.gross), row.currency)}
            </span>
          ),
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (row) => (row.isActive ? "active" : "inactive"),
        filterType: "enum",
        filterOptions: [
          { value: "active", label: t.common_active },
          { value: "inactive", label: t.finance_catalog_status_archived },
        ],
        sortable: true,
        width: 110,
        render: (row) => {
          if (row.kind === "item") return null;
          if (row.kind === "price" && row.priceVersion) {
            const periodState = pricePeriodState(
              row.priceVersion.valid_from,
              row.priceVersion.valid_to,
            );
            return (
              <Badge
                variant="outline"
                className={cn(
                  "w-fit rounded-full",
                  periodState === "current"
                    ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                    : periodState === "future"
                      ? "border-sky-200 bg-sky-50 text-sky-700"
                      : "border-violet-200 bg-violet-50 text-violet-700",
                )}
              >
                {periodState === "current"
                  ? t.finance_catalog_price_current
                  : periodState === "future"
                    ? t.finance_catalog_price_future
                    : t.finance_catalog_price_past}
              </Badge>
            );
          }
          return (
            <Badge
              variant="outline"
              className={cn(
                "w-fit rounded-full",
                row.isActive
                  ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                  : "border-slate-200 bg-slate-50 text-slate-600",
              )}
            >
              {row.isActive
                ? t.common_active
                : t.finance_catalog_status_archived}
            </Badge>
          );
        },
      },
    ],
    [t],
  );

  return (
    <PackageTableExpandContext value={expandContextValue}>
      <DataTableSurface
      loading={loading}
      rows={packageTableRows}
      columns={packageTableColumns}
      dictionary={t as unknown as Record<string, string>}
      rowId={(row) => row.rowId}
      expandRow={expandPackageRow}
      mobilePrimaryColumnId="name"
      mobileDetailColumnIds={["prices", "items", "net", "vat", "gross", "status"]}
      emptyState={<EmptyCell>{t.finance_catalog_empty_packages}</EmptyCell>}
      toolbarStart={
        <>
          <span className="flex h-8 shrink-0 items-center gap-2 self-end text-[13px] font-semibold tracking-tight text-foreground">
            <span
              aria-hidden
              className="size-1.5 shrink-0 rounded-full bg-[var(--dot,var(--brand))]"
            />
            {t.finance_catalog_service_package_catalog}
          </span>
          <span
            aria-hidden
            className="mx-1 mb-2 hidden h-4 w-px shrink-0 self-end bg-border sm:block"
          />
          {canManageTaxProfiles ? (
            <Button
              type="button"
              size="sm"
              className="min-h-9 rounded-md px-3 text-sm pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
              onClick={onCreatePackage}
            >
              <Plus className="size-4" />
              {t.finance_catalog_new_package}
            </Button>
          ) : null}
        </>
      }
      rowActionsLabel={<span className="sr-only">{t.table_actions}</span>}
      rowActionsWidth={44}
      rowActions={
        canManageTaxProfiles
          ? (row) =>
              row.pkg ? (
                <div className="flex items-center gap-1">
                  {row.kind !== "item" ? (
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon-sm"
                      className="size-9 rounded-full text-muted-foreground hover:text-foreground pointer-coarse:size-11 lg:pointer-fine:size-7"
                      onClick={() => {
                        if (!row.pkg) return;
                        if (row.kind === "price" && row.priceVersion) {
                          onOpenServicePackagePriceVersion(
                            row.pkg,
                            row.priceVersion,
                          );
                        } else {
                          onEditPackage(row.pkg);
                        }
                      }}
                      aria-label={t.finance_catalog_edit}
                      title={t.finance_catalog_edit}
                    >
                      <Pencil className="size-3.5" />
                    </Button>
                  ) : null}
                </div>
              ) : null
          : undefined
      }
      />
    </PackageTableExpandContext>
  );
}
