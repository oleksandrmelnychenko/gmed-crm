import {
  createContext,
  useCallback,
  useContext,
  useDeferredValue,
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type PointerEvent,
} from "react";
import {
  BadgeEuro,
  ChevronDown,
  ChevronUp,
  CornerDownRight,
  GripVertical,
  Pencil,
  Plus,
  Search,
  X,
} from "lucide-react";

import {
  DataTablePager,
  useDataTablePagination,
} from "@/components/data-table/data-table-pager";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import { ToolbarField } from "@/components/data-table/toolbar-field";
import type { ColumnDef } from "@/components/data-table/types";
import { EmptyCell, inputClass } from "@/components/ui-shell";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  agencyServiceDescriptionLabel,
  agencyServiceNameLabel,
  agencyServiceUnitLabel,
} from "@/lib/agency-service-labels";
import { useLang } from "@/lib/i18n";
import { moneyLineAmounts } from "@/lib/money";
import { cn } from "@/lib/utils";
import { valueToInput } from "@/pages/contracts/model/contracts-model";
import type {
  AgencyServiceItem,
  AgencyServicePriceVersion,
} from "@/pages/contracts/model/types";
import {
  findScrollParent,
  moveCatalogItemBy,
  moveCatalogItemTo,
  sameCatalogOrder,
  scrollTableWhileDragging,
} from "@/pages/finance-catalog-order";

import {
  fetchAgencyServicesFresh,
  reorderAgencyServices,
} from "../../data/finance-catalog-api";
import {
  agencyServiceGrossAmount,
  agencyServicePackageUsagesByServiceId,
  dateLabel,
  formatMoney,
  pricePeriodLabel,
  pricePeriodState,
  priceVersionNameLabel,
  sortPriceVersionsForDisplay,
} from "../../model/finance-catalog-model";
import type {
  AgencyServiceTableRow,
  ServicePackage,
} from "../../model/types";

const EMPTY_EXPANDED_IDS: ReadonlySet<string> = new Set();

type AgencyServiceTableUiContextValue = {
  expandedIds: ReadonlySet<string>;
  draggingServiceId: string | null;
  catalogReorderEnabled: boolean;
  onPointerDown: (event: PointerEvent<HTMLButtonElement>, serviceId: string) => void;
  onKeyDown: (event: KeyboardEvent<HTMLButtonElement>, serviceId: string) => void;
  onMoveBy: (serviceId: string, delta: -1 | 1) => void;
  onToggleExpanded: (serviceId: string) => void;
};

const AgencyServiceTableUiContext =
  createContext<AgencyServiceTableUiContextValue>({
    expandedIds: EMPTY_EXPANDED_IDS,
    draggingServiceId: null,
    catalogReorderEnabled: false,
    onPointerDown: () => undefined,
    onKeyDown: () => undefined,
    onMoveBy: () => undefined,
    onToggleExpanded: () => undefined,
  });

function agencyServiceTitleAccessor(
  row: AgencyServiceTableRow,
  t: ReturnType<typeof useLang>["t"],
): string {
  if (row.kind === "price") {
    const version = row.version;
    const label = priceVersionNameLabel(version?.name, version?.currency);
    return label || dateLabel(version?.valid_from);
  }
  return agencyServiceNameLabel(
    row.service.service_key,
    row.service.service_name,
    t,
  );
}

function AgencyServiceOrderActionsCell({
  rowId,
  reorderLabel,
}: {
  rowId: string;
  reorderLabel: string;
}) {
  const {
    draggingServiceId,
    catalogReorderEnabled,
    onPointerDown,
    onKeyDown,
    onMoveBy,
  } = useContext(AgencyServiceTableUiContext);
  return (
    <div className="inline-flex items-center gap-1">
      <button
        type="button"
        data-agency-service-order={rowId}
        aria-label={reorderLabel}
        title={reorderLabel}
        aria-disabled={!catalogReorderEnabled}
        className={cn(
          "flex size-9 touch-none items-center justify-center rounded text-muted-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/30 pointer-coarse:size-11 md:size-6 lg:pointer-fine:size-6",
          catalogReorderEnabled
            ? "cursor-grab hover:text-foreground active:cursor-grabbing"
            : "cursor-not-allowed opacity-35",
          draggingServiceId === rowId && "cursor-grabbing text-foreground",
        )}
        onClick={(event) => event.stopPropagation()}
        onPointerDown={(event) => onPointerDown(event, rowId)}
        onKeyDown={(event) => onKeyDown(event, rowId)}
      >
        <GripVertical className="size-3.5" />
      </button>
      <Button
        type="button"
        variant="outline"
        size="icon-sm"
        className="size-9 pointer-coarse:size-11 md:hidden"
        disabled={!catalogReorderEnabled}
        aria-label={`${reorderLabel} ↑`}
        title={`${reorderLabel} ↑`}
        onClick={(event) => {
          event.stopPropagation();
          onMoveBy(rowId, -1);
        }}
      >
        <ChevronUp className="size-4" />
      </Button>
      <Button
        type="button"
        variant="outline"
        size="icon-sm"
        className="size-9 pointer-coarse:size-11 md:hidden"
        disabled={!catalogReorderEnabled}
        aria-label={`${reorderLabel} ↓`}
        title={`${reorderLabel} ↓`}
        onClick={(event) => {
          event.stopPropagation();
          onMoveBy(rowId, 1);
        }}
      >
        <ChevronDown className="size-4" />
      </Button>
    </div>
  );
}

function AgencyServicePricesToggleCell({
  rowId,
  priceCount,
  countTemplate,
}: {
  rowId: string;
  priceCount: number;
  countTemplate: string;
}) {
  const { expandedIds, onToggleExpanded } = useContext(
    AgencyServiceTableUiContext,
  );
  const expanded = expandedIds.has(rowId);
  return (
    <button
      type="button"
      className="flex min-h-8 w-fit items-center gap-1.5 rounded-md focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/30 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0"
      aria-expanded={expanded}
      disabled={priceCount === 0}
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
      {priceCount > 0 ? (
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

export type AgencyServicesTableSectionProps = {
  loading: boolean;
  agencyServices: AgencyServiceItem[];
  servicePackages: ServicePackage[];
  canManageTaxProfiles: boolean;
  activeServiceId: string | null;
  onAgencyServicesChange: (next: AgencyServiceItem[]) => void;
  onError: (message: string) => void;
  onCreateAgencyService: () => void;
  onEditAgencyService: (service: AgencyServiceItem) => void;
  onOpenAgencyServicePriceVersion: (
    service: AgencyServiceItem,
    version?: AgencyServicePriceVersion,
  ) => void;
  onOpenServicePackagePriceVersion: (servicePackage: ServicePackage) => void;
};

export function AgencyServicesTableSection({
  loading,
  agencyServices,
  servicePackages,
  canManageTaxProfiles,
  activeServiceId,
  onAgencyServicesChange,
  onError,
  onCreateAgencyService,
  onEditAgencyService,
  onOpenAgencyServicePriceVersion,
  onOpenServicePackagePriceVersion,
}: AgencyServicesTableSectionProps) {
  const { t } = useLang();

  const [catalogSearch, setCatalogSearch] = useState("");
  const deferredCatalogSearch = useDeferredValue(catalogSearch);
  const [catalogViewState, setCatalogViewState] = useState({
    sorted: false,
    filtered: false,
  });
  const handleCatalogViewStateChange = useCallback(
    (next: { sorted: boolean; filtered: boolean }) =>
      setCatalogViewState((current) =>
        current.sorted === next.sorted && current.filtered === next.filtered
          ? current
          : next,
      ),
    [],
  );

  const [draggingServiceId, setDraggingServiceId] = useState<string | null>(
    null,
  );
  const [expandedAgencyServices, setExpandedAgencyServices] = useState<
    ReadonlySet<string>
  >(() => new Set());
  const toggleAgencyServiceExpanded = useCallback((serviceId: string) => {
    setExpandedAgencyServices((current) => {
      const next = new Set(current);
      if (next.has(serviceId)) next.delete(serviceId);
      else next.add(serviceId);
      return next;
    });
  }, []);

  const agencyServicePackageUsages = useMemo(
    () => agencyServicePackageUsagesByServiceId(servicePackages),
    [servicePackages],
  );
  const servicePackagesById = useMemo(
    () => new Map(servicePackages.map((item) => [item.id, item] as const)),
    [servicePackages],
  );

  const filteredAgencyServices = useMemo(() => {
    const query = deferredCatalogSearch.trim().toLowerCase();
    if (!query) return agencyServices;
    return agencyServices.filter((item) =>
      [
        agencyServiceNameLabel(item.service_key, item.service_name, t),
        item.service_key,
        item.description
          ? agencyServiceDescriptionLabel(item.service_key, item.description, t)
          : "",
        (agencyServicePackageUsages.get(item.id) ?? [])
          .map((usage) => usage.name)
          .join(" "),
      ]
        .join(" ")
        .toLowerCase()
        .includes(query),
    );
  }, [agencyServicePackageUsages, agencyServices, deferredCatalogSearch, t]);

  const agencyServicesPagination = useDataTablePagination(
    filteredAgencyServices,
    deferredCatalogSearch,
  );

  const catalogReorderEnabled =
    canManageTaxProfiles &&
    !loading &&
    !catalogSearch.trim() &&
    !catalogViewState.sorted &&
    !catalogViewState.filtered;

  const catalogDragRef = useRef<{
    id: string;
    pointerId: number;
    origin: AgencyServiceItem[];
    list: AgencyServiceItem[];
    scroller: HTMLElement | null;
    stop: () => void;
  } | null>(null);
  useEffect(() => () => catalogDragRef.current?.stop(), []);
  const catalogOrderSaveRef = useRef<Promise<void> | null>(null);

  const saveCatalogOrder = (
    next: AgencyServiceItem[],
    previous: AgencyServiceItem[],
  ) => {
    if (sameCatalogOrder(next, previous)) return;
    onAgencyServicesChange(next);
    const serviceIds = next.map((item) => item.id);
    catalogOrderSaveRef.current = (catalogOrderSaveRef.current ?? Promise.resolve()).then(() =>
      reorderAgencyServices(serviceIds).then(
        () => undefined,
        async () => {
          onError(t.finance_catalog_reorder_error);
          try {
            onAgencyServicesChange(await fetchAgencyServicesFresh());
          } catch {
            onAgencyServicesChange(previous);
          }
        },
      ),
    );
  };

  const catalogOrderHandlers = {
    pointerDown(event: PointerEvent<HTMLButtonElement>, serviceId: string) {
      event.stopPropagation();
      if (
        !catalogReorderEnabled ||
        event.button !== 0 ||
        catalogDragRef.current
      ) {
        return;
      }
      event.preventDefault();
      const onMove = (moveEvent: globalThis.PointerEvent) =>
        catalogOrderHandlersRef.current.dragMove(moveEvent);
      const onEnd = (endEvent: globalThis.PointerEvent) =>
        catalogOrderHandlersRef.current.dragEnd(
          endEvent,
          endEvent.type === "pointercancel",
        );
      window.addEventListener("pointermove", onMove);
      window.addEventListener("pointerup", onEnd);
      window.addEventListener("pointercancel", onEnd);
      catalogDragRef.current = {
        id: serviceId,
        pointerId: event.pointerId,
        origin: agencyServices,
        list: agencyServices,
        scroller: findScrollParent(event.currentTarget),
        stop: () => {
          window.removeEventListener("pointermove", onMove);
          window.removeEventListener("pointerup", onEnd);
          window.removeEventListener("pointercancel", onEnd);
        },
      };
      setDraggingServiceId(serviceId);
    },
    dragMove(event: globalThis.PointerEvent) {
      const drag = catalogDragRef.current;
      if (!drag || drag.pointerId !== event.pointerId) return;
      event.preventDefault();
      scrollTableWhileDragging(drag.scroller, event.clientY);
      const hit = document.elementFromPoint(event.clientX, event.clientY);
      const targetId = hit
        ?.closest('[role="row"], article')
        ?.querySelector<HTMLElement>("[data-agency-service-order]")
        ?.dataset.agencyServiceOrder;
      if (!targetId || targetId === drag.id) return;
      const next = moveCatalogItemTo(drag.list, drag.id, targetId);
      if (sameCatalogOrder(next, drag.list)) return;
      drag.list = next;
      onAgencyServicesChange(next);
    },
    dragEnd(event: globalThis.PointerEvent, cancelled: boolean) {
      const drag = catalogDragRef.current;
      if (!drag || drag.pointerId !== event.pointerId) return;
      drag.stop();
      catalogDragRef.current = null;
      const swallowClick = (clickEvent: MouseEvent) => {
        clickEvent.stopPropagation();
        clickEvent.preventDefault();
      };
      window.addEventListener("click", swallowClick, {
        capture: true,
        once: true,
      });
      window.setTimeout(
        () =>
          window.removeEventListener("click", swallowClick, { capture: true }),
        0,
      );
      setDraggingServiceId(null);
      if (cancelled) {
        onAgencyServicesChange(drag.origin);
        return;
      }
      saveCatalogOrder(drag.list, drag.origin);
    },
    moveBy(serviceId: string, delta: -1 | 1) {
      if (!catalogReorderEnabled || catalogDragRef.current) return;
      saveCatalogOrder(
        moveCatalogItemBy(agencyServices, serviceId, delta),
        agencyServices,
      );
    },
    keyDown(event: KeyboardEvent<HTMLButtonElement>, serviceId: string) {
      event.stopPropagation();
      if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
      event.preventDefault();
      if (!catalogReorderEnabled || catalogDragRef.current) return;
      saveCatalogOrder(
        moveCatalogItemBy(
          agencyServices,
          serviceId,
          event.key === "ArrowUp" ? -1 : 1,
        ),
        agencyServices,
      );
      requestAnimationFrame(() =>
        document
          .querySelector<HTMLElement>(
            `[data-agency-service-order="${serviceId}"]`,
          )
          ?.focus(),
      );
    },
  };
  const catalogOrderHandlersRef = useRef(catalogOrderHandlers);
  useEffect(() => {
    catalogOrderHandlersRef.current = catalogOrderHandlers;
  });

  const agencyServiceTableRows = useMemo<AgencyServiceTableRow[]>(
    () =>
      agencyServicesPagination.pagedRows.map((service) => ({
        rowId: service.id,
        kind: "service",
        service,
      })),
    [agencyServicesPagination.pagedRows],
  );

  const expandAgencyServiceRow = useCallback(
    (row: AgencyServiceTableRow): AgencyServiceTableRow[] | null => {
      if (row.kind !== "service" || !expandedAgencyServices.has(row.rowId)) {
        return null;
      }
      return sortPriceVersionsForDisplay(row.service.price_versions ?? []).map(
        (version) => ({
          rowId: `${row.rowId}:price:${version.id}`,
          kind: "price",
          service: row.service,
          version,
        }),
      );
    },
    [expandedAgencyServices],
  );

  const handleOrderPointerDown = useCallback(
    (event: PointerEvent<HTMLButtonElement>, serviceId: string) =>
      catalogOrderHandlersRef.current.pointerDown(event, serviceId),
    [],
  );
  const handleOrderKeyDown = useCallback(
    (event: KeyboardEvent<HTMLButtonElement>, serviceId: string) =>
      catalogOrderHandlersRef.current.keyDown(event, serviceId),
    [],
  );
  const handleOrderMoveBy = useCallback(
    (serviceId: string, delta: -1 | 1) =>
      catalogOrderHandlersRef.current.moveBy(serviceId, delta),
    [],
  );

  const tableUiContextValue = useMemo<AgencyServiceTableUiContextValue>(
    () => ({
      expandedIds: expandedAgencyServices,
      draggingServiceId,
      catalogReorderEnabled,
      onPointerDown: handleOrderPointerDown,
      onKeyDown: handleOrderKeyDown,
      onMoveBy: handleOrderMoveBy,
      onToggleExpanded: toggleAgencyServiceExpanded,
    }),
    [
      catalogReorderEnabled,
      draggingServiceId,
      expandedAgencyServices,
      handleOrderKeyDown,
      handleOrderMoveBy,
      handleOrderPointerDown,
      toggleAgencyServiceExpanded,
    ],
  );

  const agencyServiceColumns = useMemo<ColumnDef<AgencyServiceTableRow>[]>(
    () => [
      ...(canManageTaxProfiles
        ? [
            {
              id: "order_actions",
              label: t.finance_catalog_reorder,
              ariaLabel: t.finance_catalog_reorder,
              headerRender: () => (
                <span className="sr-only">{t.finance_catalog_reorder}</span>
              ),
              accessor: () => null,
              sortable: false,
              required: true,
              width: 40,
              render: (row: AgencyServiceTableRow) =>
                row.kind === "service" ? (
                  <AgencyServiceOrderActionsCell
                    rowId={row.rowId}
                    reorderLabel={t.finance_catalog_reorder}
                  />
                ) : null,
            } satisfies ColumnDef<AgencyServiceTableRow>,
          ]
        : []),
      {
        id: "service",
        label: t.finance_catalog_service,
        accessor: (row) => agencyServiceTitleAccessor(row, t),
        filterType: "text",
        sortable: true,
        searchable: true,
        required: true,
        width: 360,
        render: (row) => {
          if (row.kind === "price" && row.version) {
            const isCurrent =
              pricePeriodState(row.version.valid_from, row.version.valid_to) ===
              "current";
            return (
              <div className="flex min-w-0 items-center gap-1.5 pl-7 text-xs text-foreground">
                <CornerDownRight className="size-3 shrink-0 text-amber-600" />
                <span className="min-w-0 truncate font-medium">
                  {priceVersionNameLabel(
                    row.version.name,
                    row.version.currency,
                  ) ||
                    t.finance_catalog_price_period
                      .replace("{from}", dateLabel(row.version.valid_from))
                      .replace(
                        "{to}",
                        row.version.valid_to
                          ? dateLabel(row.version.valid_to)
                          : t.finance_catalog_open_ended,
                      )}
                </span>
                <span className="shrink-0 font-mono text-[10px] text-muted-foreground">
                  {pricePeriodLabel(
                    row.version.valid_from,
                    row.version.valid_to,
                    t.finance_catalog_open_ended,
                  )}
                </span>
                {isCurrent ? (
                  <Badge
                    variant="outline"
                    className="h-5 shrink-0 rounded-full border-emerald-200 bg-emerald-50 px-2 text-[10px] font-semibold text-emerald-700"
                  >
                    {t.finance_catalog_price_active}
                  </Badge>
                ) : null}
              </div>
            );
          }
          const item = row.service;
          return (
            <span
              className="block truncate font-mono text-xs text-foreground"
              title={
                item.description
                  ? agencyServiceDescriptionLabel(
                      item.service_key,
                      item.description,
                      t,
                    )
                  : undefined
              }
            >
              {agencyServiceNameLabel(item.service_key, item.service_name, t)}
            </span>
          );
        },
      },
      {
        id: "prices",
        label: t.finance_catalog_prices_column,
        accessor: (row) =>
          row.kind === "service"
            ? row.service.price_versions?.length ?? 0
            : null,
        filterType: "number",
        sortable: true,
        align: "left",
        width: 130,
        render: (row) => {
          if (row.kind !== "service") return null;
          return (
            <AgencyServicePricesToggleCell
              rowId={row.rowId}
              priceCount={row.service.price_versions?.length ?? 0}
              countTemplate={t.finance_catalog_price_versions_count}
            />
          );
        },
      },
      {
        id: "unit_price",
        label: t.revenue_agency_service_unit_price,
        accessor: (row) =>
          Number(row.version?.unit_price ?? row.service.unit_price) || 0,
        filterType: "number",
        sortable: true,
        width: 120,
        render: (row) => (
          <span className="money text-foreground">
            {formatMoney(
              (row.version?.unit_price ?? row.service.unit_price) as
                | string
                | number,
              row.version?.currency ?? row.service.currency,
            )}
          </span>
        ),
      },
      {
        id: "gross",
        label: t.revenue_common_gross,
        accessor: (row) => {
          if (!row.version) return agencyServiceGrossAmount(row.service);
          const net = Number(row.version.unit_price) || 0;
          const vat = Number(row.version.vat_rate) || 0;
          return moneyLineAmounts(1, net, vat).gross;
        },
        filterType: "number",
        sortable: true,
        width: 120,
        render: (row) => {
          const gross = row.version
            ? moneyLineAmounts(
                1,
                Number(row.version.unit_price) || 0,
                Number(row.version.vat_rate) || 0,
              ).gross
            : agencyServiceGrossAmount(row.service);
          return (
            <span className="money text-foreground">
              {formatMoney(
                gross,
                row.version?.currency ?? row.service.currency,
              )}
            </span>
          );
        },
      },
      {
        id: "unit",
        label: t.revenue_agency_service_unit,
        accessor: (row) => agencyServiceUnitLabel(row.service.unit_label, t),
        filterType: "text",
        sortable: true,
        width: 110,
        render: (row) => (
          <span className="truncate text-foreground">
            {agencyServiceUnitLabel(row.service.unit_label, t)}
          </span>
        ),
      },
      {
        id: "vat",
        label: t.finance_catalog_vat_label,
        accessor: (row) =>
          Number(valueToInput(row.version?.vat_rate ?? row.service.vat_rate)) ||
          0,
        filterType: "number",
        sortable: true,
        width: 80,
        render: (row) => (
          <span className="tabular-nums text-foreground">
            {valueToInput(row.version?.vat_rate ?? row.service.vat_rate) || "0"}%
          </span>
        ),
      },
      {
        id: "packages",
        label: t.finance_catalog_packages_column,
        accessor: (row) =>
          row.kind === "price"
            ? ""
            : (agencyServicePackageUsages.get(row.service.id) ?? [])
                .map((usage) => usage.name)
                .join(", "),
        filterType: "text",
        searchable: true,
        width: 380,
        render: (row) => {
          if (row.kind === "price") return null;
          const packageUsages =
            agencyServicePackageUsages.get(row.service.id) ?? [];
          if (packageUsages.length === 0) {
            return <span className="text-foreground">-</span>;
          }
          return (
            <div className="flex min-w-0 items-center gap-1.5 overflow-hidden">
              {packageUsages.slice(0, 2).map((usage) => {
                const servicePackage = servicePackagesById.get(usage.id);
                return (
                  <div
                    key={usage.id}
                    title={usage.packageKey}
                    className={cn(
                      "flex min-w-0 max-w-[230px] items-center overflow-hidden rounded-full border",
                      usage.isActive
                        ? "border-sky-200 bg-sky-50 text-sky-700"
                        : "border-border bg-muted text-muted-foreground",
                    )}
                  >
                    <span className="min-w-0 truncate px-2 py-0.5 text-xs font-medium">
                      {usage.name}
                    </span>
                    {servicePackage ? (
                      <span className="shrink-0 border-l border-current/15 px-1.5 py-0.5 font-mono text-[10px] tabular-nums">
                        {formatMoney(
                          servicePackage.base_price_net,
                          servicePackage.currency,
                        )}
                      </span>
                    ) : null}
                    {canManageTaxProfiles && servicePackage ? (
                      <button
                        type="button"
                        className="flex size-6 shrink-0 items-center justify-center border-l border-current/15 transition-colors hover:bg-card/70 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/30"
                        onClick={(event) => {
                          event.stopPropagation();
                          onOpenServicePackagePriceVersion(servicePackage);
                        }}
                        aria-label={t.finance_catalog_add_price_version}
                        title={t.finance_catalog_add_price_version}
                      >
                        <BadgeEuro className="size-3.5" />
                      </button>
                    ) : null}
                  </div>
                );
              })}
              {packageUsages.length > 2 ? (
                <Badge variant="outline" className="shrink-0 rounded-full">
                  {t.finance_catalog_more_packages.replace(
                    "{count}",
                    String(packageUsages.length - 2),
                  )}
                </Badge>
              ) : null}
            </div>
          );
        },
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (row) => {
          if (row.version) {
            return pricePeriodState(row.version.valid_from, row.version.valid_to);
          }
          return row.service.is_active ? "active" : "inactive";
        },
        filterType: "enum",
        filterOptions: [
          { value: "active", label: t.common_active },
          { value: "inactive", label: t.finance_catalog_status_archived },
        ],
        sortable: true,
        width: 110,
        render: (row) => {
          if (row.version) {
            const periodState = pricePeriodState(
              row.version.valid_from,
              row.version.valid_to,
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
          const item = row.service;
          return (
            <Badge
              variant="outline"
              className={cn(
                "w-fit rounded-full",
                item.is_active
                  ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                  : "border-slate-200 bg-slate-50 text-slate-600",
              )}
            >
              {item.is_active
                ? t.common_active
                : t.finance_catalog_status_archived}
            </Badge>
          );
        },
      },
    ],
    [
      agencyServicePackageUsages,
      canManageTaxProfiles,
      onOpenServicePackagePriceVersion,
      servicePackagesById,
      t,
    ],
  );

  return (
    <AgencyServiceTableUiContext value={tableUiContextValue}>
      <DataTableSurface
      loading={loading}
      rows={agencyServiceTableRows}
      columns={agencyServiceColumns}
      dictionary={t as unknown as Record<string, string>}
      rowId={(row) => row.rowId}
      expandRow={expandAgencyServiceRow}
      onViewStateChange={handleCatalogViewStateChange}
      rowBackground={(row) =>
        row.kind === "service" && row.rowId === draggingServiceId
          ? "color-mix(in oklch, var(--brand) 10%, var(--card))"
          : null
      }
      mobilePrimaryColumnId="service"
      mobileDetailColumnIds={
        canManageTaxProfiles
          ? [
              "prices",
              "unit_price",
              "gross",
              "unit",
              "vat",
              "status",
              "order_actions",
            ]
          : ["prices", "unit_price", "gross", "unit", "vat", "status"]
      }
      activeRowId={activeServiceId}
      onRowClick={
        canManageTaxProfiles
          ? (row) => {
              if (row.kind === "price" && row.version) {
                onOpenAgencyServicePriceVersion(row.service, row.version);
              } else {
                onEditAgencyService(row.service);
              }
            }
          : undefined
      }
      emptyState={<EmptyCell>{t.revenue_agency_service_empty_title}</EmptyCell>}
      tableClassName="max-h-[560px]"
      toolbarStart={
        <>
          <span className="flex h-8 shrink-0 items-center gap-2 self-end text-[13px] font-semibold tracking-tight text-foreground">
            <span
              aria-hidden
              className="size-1.5 shrink-0 rounded-full bg-[var(--dot,var(--brand))]"
            />
            {t.revenue_agency_service_catalog_items}
          </span>
          <span
            aria-hidden
            className="mx-1 mb-2 hidden h-4 w-px shrink-0 self-end bg-border sm:block"
          />
          {canManageTaxProfiles ? (
            <Button
              type="button"
              className="min-h-9 rounded-md px-3 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
              onClick={onCreateAgencyService}
            >
              <Plus className="size-4" />
              {t.revenue_agency_service_new_title}
            </Button>
          ) : null}
          <ToolbarField
            label={t.common_search}
            className="w-full min-w-0 flex-1 max-sm:basis-full sm:w-auto sm:min-w-[220px] sm:max-w-sm"
          >
            <div className="relative">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
              <Input
                type="search"
                value={catalogSearch}
                onChange={(event) => setCatalogSearch(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === "Escape") {
                    setCatalogSearch("");
                    (event.target as HTMLInputElement).blur();
                  }
                }}
                className={cn(
                  inputClass,
                  "h-9 rounded-md bg-field pl-8 text-base pointer-coarse:text-base lg:h-8 lg:text-xs",
                )}
                placeholder={t.common_search}
                aria-label={t.common_search}
              />
            </div>
          </ToolbarField>
          {catalogSearch ? (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
              onClick={() => setCatalogSearch("")}
            >
              <X className="size-3.5" />
              {t.common_reset}
            </Button>
          ) : null}
        </>
      }
      toolbarAfter={
        <DataTablePager
          pageIndex={agencyServicesPagination.pageIndex}
          pageSize={agencyServicesPagination.pageSize}
          totalPages={agencyServicesPagination.totalPages}
          totalRows={agencyServicesPagination.totalRows}
          previousLabel={t.pagination_previous}
          nextLabel={t.pagination_next}
          onPageChange={agencyServicesPagination.onPageChange}
        />
      }
      rowActionsAlwaysVisible
      rowActionsLabel={<span className="sr-only">{t.table_actions}</span>}
      rowActionsWidth={44}
      rowActions={
        canManageTaxProfiles
          ? (row) => (
              <Button
                type="button"
                variant="ghost"
                size="icon-sm"
                className="size-9 rounded-full text-muted-foreground hover:text-foreground pointer-coarse:size-11 lg:pointer-fine:size-7"
                onClick={(event) => {
                  event.stopPropagation();
                  if (row.kind === "price" && row.version) {
                    onOpenAgencyServicePriceVersion(row.service, row.version);
                  } else {
                    onEditAgencyService(row.service);
                  }
                }}
                aria-label={t.finance_catalog_edit}
                title={t.finance_catalog_edit}
              >
                <Pencil className="size-3.5" />
              </Button>
            )
          : undefined
      }
      />
    </AgencyServiceTableUiContext>
  );
}
