import { useCallback, useMemo, useState, type Dispatch, type SetStateAction } from "react";
import {
  ChevronDown,
  ChevronRight,
  LoaderCircle,
  Plus,
  RefreshCw,
  Search,
  ShieldAlert,
  SlidersHorizontal,
  X,
} from "lucide-react";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import { ToolbarField } from "@/components/data-table/toolbar-field";
import type { ColumnDef } from "@/components/data-table/types";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import {
  PageHeader,
  StatusBadge,
  inputClass as shellInputClassName,
  selectClass as selectClassName,
  tokens,
} from "@/components/ui-shell";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { doctorSpecialtyLabel } from "@/pages/providers/model/specialization-labels";
import type { ProviderTaxonomyNode } from "@/pages/providers/model/types";
import { ProviderSelectWithTaxonomyFilter } from "@/pages/providers/ui/provider-select-with-taxonomy-filter";
import { orderListRowAccent } from "../../appearance/orders-page-appearance";
import {
  orderPhaseTone,
  orderStatusTone,
  statusClassName,
} from "../../appearance/status-appearance";
import {
  DEFAULT_FILTERS,
  ORDER_PHASES,
  ORDER_STATUSES,
  numberFromUnknown,
  patientLabel,
} from "../../model/order-model";
import {
  ORDER_DEFAULT_FROZEN_COLUMNS,
  ORDER_MAX_FROZEN_COLUMNS,
  ORDER_PAGE_SIZE,
  createOrderPageLabels,
} from "../../model/orders-page-helpers";
import type {
  DoctorOption,
  OrderDebtQueueItem,
  OrdersFilters,
  OrderSummary,
  PatientOption,
  ProviderOption,
} from "../../model/types";
import { EmptyState } from "../shared/orders-primitives";

const LIST_MOBILE_DETAIL_COLS_SCOPED = ["patient", "phase", "status", "created_at"];
const LIST_MOBILE_DETAIL_COLS_FULL = [
  "patient",
  "total_estimated",
  "phase",
  "status",
  "created_at",
];
const getOrderRowId = (row: OrderSummary) => row.id;

export type OrdersListSectionProps = {
  orders: OrderSummary[];
  loading: boolean;
  listError: string | null;
  selectedOrderId: string | null;
  filters: OrdersFilters;
  assignedToMe: boolean;
  patients: PatientOption[];
  providers: ProviderOption[];
  taxonomyNodes: ProviderTaxonomyNode[];
  filterDoctorOptions: DoctorOption[];
  canCreate: boolean;
  readsOnlyOrderPart: boolean;
  canViewDebt: boolean;
  debtQueue: OrderDebtQueueItem[];
  debtQueueLoading: boolean;
  debtQueueError: string | null;
  onFiltersChange: Dispatch<SetStateAction<OrdersFilters>>;
  onSyncQuery: (next: Record<string, string | null>) => void;
  onOpenOrder: (orderId: string) => void;
  onOpenCreateDialog: () => void;
  onReload: () => void;
};

export function OrdersListSection({
  orders,
  loading,
  listError,
  selectedOrderId,
  filters,
  assignedToMe,
  patients,
  providers,
  taxonomyNodes,
  filterDoctorOptions,
  canCreate,
  readsOnlyOrderPart,
  canViewDebt,
  debtQueue,
  debtQueueLoading,
  debtQueueError,
  onFiltersChange,
  onSyncQuery,
  onOpenOrder,
  onOpenCreateDialog,
  onReload,
}: OrdersListSectionProps) {
  const { t, lang } = useLang();
  const tx = t as unknown as Record<string, string>;
  const labels = useMemo(() => createOrderPageLabels(lang, t), [lang, t]);
  const {
    l,
    orderColumnGroupLabels,
    formatMoney,
    formatDateOnlyLabel,
    phaseLabel,
    orderStatusLabel,
    debtStatusLabel,
    debtBlockingReasonLabel,
  } = labels;

  const [moreFiltersOpen, setMoreFiltersOpen] = useState(false);

  const orderPaginationResetKey = `${filters.search}\u0000${filters.phase}\u0000${filters.status}\u0000${filters.patientId}\u0000${filters.providerId}\u0000${filters.providerTaxonomyNodeId}\u0000${filters.doctorId}`;
  const anyQuickFilterActive =
    assignedToMe ||
    filters.search.trim() !== "" ||
    filters.phase !== "" ||
    filters.status !== "" ||
    filters.patientId !== "" ||
    filters.providerId !== "" ||
    filters.providerTaxonomyNodeId !== "" ||
    filters.doctorId !== "";
  const providerFiltersCount = [
    filters.providerId,
    filters.providerTaxonomyNodeId,
    filters.doctorId,
  ].filter(Boolean).length;
  const providerFiltersShown = moreFiltersOpen || providerFiltersCount > 0;

  const allOrderTableColumns = useMemo<ColumnDef<OrderSummary>[]>(
    () => [
      {
        id: "order_number",
        label: l("orders_auftrag"),
        accessor: (row) => row.order_number,
        filterType: "text",
        group: "identity",
        sortable: true,
        searchable: true,
        required: true,
        pinned: "left",
        width: 160,
        render: (row) => (
          <span className="font-mono text-xs tracking-[0.12em] text-foreground">
            {row.order_number}
          </span>
        ),
      },
      {
        id: "patient",
        label: t.orders_patient,
        accessor: (row) => row.patient_name,
        filterType: "text",
        group: "identity",
        sortable: true,
        searchable: true,
        required: true,
        pinned: "left",
        width: 220,
        render: (row) => (
          <span className="truncate font-mono text-xs text-foreground">
            {row.patient_name}
          </span>
        ),
      },
      {
        id: "total_estimated",
        label: l("orders_geschaftsvolumen"),
        accessor: (row) => numberFromUnknown(row.total_estimated) ?? 0,
        filterType: "number",
        group: "finance",
        sortable: true,
        width: 170,
        render: (row) => (
          <span className="block text-right font-mono text-xs tabular-nums text-foreground">
            {formatMoney(row.total_estimated)}
          </span>
        ),
      },
      {
        id: "phase",
        label: t.orders_phase,
        accessor: (row) => phaseLabel(row.phase),
        filterType: "enum",
        filterOptions: ORDER_PHASES.map((phase) => ({
          value: phase,
          label: phaseLabel(phase),
        })),
        group: "workflow",
        sortable: true,
        width: 170,
        render: (row) => (
          <StatusBadge tone={orderPhaseTone(row.phase)}>
            {phaseLabel(row.phase)}
          </StatusBadge>
        ),
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (row) => orderStatusLabel(row.status),
        filterType: "enum",
        filterOptions: ORDER_STATUSES.map((status) => ({
          value: status,
          label: orderStatusLabel(status),
        })),
        group: "workflow",
        sortable: true,
        width: 150,
        render: (row) => (
          <StatusBadge tone={orderStatusTone(row.status)}>
            {orderStatusLabel(row.status)}
          </StatusBadge>
        ),
      },
      {
        id: "created_at",
        label: l("orders_erstellt"),
        accessor: (row) => row.created_at,
        filterType: "date",
        group: "audit",
        sortable: true,
        width: 160,
        render: (row) => (
          <span className="text-xs text-foreground">
            {formatDateOnlyLabel(row.created_at)}
          </span>
        ),
      },
    ],
    [
      formatDateOnlyLabel,
      formatMoney,
      l,
      orderStatusLabel,
      phaseLabel,
      t.orders_patient,
      t.orders_phase,
      t.users_status,
    ],
  );

  const orderTableColumns = useMemo(
    () =>
      readsOnlyOrderPart
        ? allOrderTableColumns.filter((column) => column.group !== "finance")
        : allOrderTableColumns,
    [allOrderTableColumns, readsOnlyOrderPart],
  );

  const pagination = useMemo(
    () => ({
      pageSize: ORDER_PAGE_SIZE,
      resetKey: orderPaginationResetKey,
    }),
    [orderPaginationResetKey],
  );

  const handleOrderRowClick = useCallback(
    (row: OrderSummary) => onOpenOrder(row.id),
    [onOpenOrder],
  );

  const getOrderRowAccent = useCallback(
    (row: OrderSummary) => orderListRowAccent(row, selectedOrderId),
    [selectedOrderId],
  );

  return (
    <>
      <PageHeader
        title={t.orders_title}
        description={t.orders_subtitle}
        actions={
          <>
            {canCreate ? (
              <Button
                type="button"
                className="h-9 rounded-lg px-3.5"
                onClick={onOpenCreateDialog}
              >
                <Plus className="size-4" />
                {t.orders_new_button}
              </Button>
            ) : null}
          </>
        }
      />

      {canViewDebt && (Boolean(debtQueueError) || debtQueue.length > 0) ? (
        <section className="rounded-lg border border-border/70 bg-card p-5">
          <div className="flex flex-col gap-3 lg:flex-row lg:items-start lg:justify-between">
            <div>
              <h2
                className={cn(
                  tokens.text.sectionTitle,
                  "flex flex-wrap items-center gap-2",
                )}
              >
                <SectionHeading icon={ShieldAlert}>
                  {l(
                    "orders_orders_blocked_by_overdue_receivables_or_an_open_debt_wo",
                  )}
                </SectionHeading>
                <Badge
                  variant="outline"
                  className="rounded-full border-rose-200 bg-rose-50 text-rose-700"
                >
                  {debtQueue.length}
                </Badge>
              </h2>
            </div>
          </div>

          <div className="mt-4">
            {debtQueueError ? (
              <div className="rounded-xl border border-rose-200 bg-rose-50 px-4 py-3 text-sm text-rose-700">
                {debtQueueError}
              </div>
            ) : debtQueueLoading ? (
              <div className="flex items-center gap-2 rounded-xl border border-border/70 bg-muted/20 px-4 py-5 text-sm text-muted-foreground">
                <LoaderCircle className="size-4 animate-spin" />
                {l("orders_debt_management_queue_wird_geladen")}
              </div>
            ) : (
              <ul className="divide-y divide-border/60 overflow-hidden rounded-lg border border-border/70">
                {debtQueue.slice(0, 6).map((item) => (
                  <li key={item.order_id}>
                    <button
                      type="button"
                      onClick={() => onOpenOrder(item.order_id)}
                      className="flex w-full min-w-0 flex-wrap items-center gap-x-4 gap-y-1 px-4 py-2.5 text-left transition-colors hover:bg-muted/40 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
                    >
                      <span className="font-mono text-xs font-semibold text-foreground">
                        {item.order_number}
                      </span>
                      <span className="min-w-0 max-w-full truncate text-sm font-medium text-foreground">
                        {item.patient_name}
                      </span>
                      <Badge
                        variant="outline"
                        className={cn(
                          "rounded-full",
                          statusClassName(item.effective_status),
                        )}
                      >
                        {debtStatusLabel(item.effective_status)}
                      </Badge>
                      <span className="hidden min-w-0 flex-1 truncate text-xs text-muted-foreground xl:inline">
                        {debtBlockingReasonLabel(
                          item.effective_status,
                          item.overdue_invoice_count,
                        )}
                      </span>
                      <span className="ml-auto flex flex-wrap items-center gap-x-4 gap-y-1 text-xs">
                        <span className="whitespace-nowrap">
                          <span className="text-muted-foreground">
                            {l("orders_open_balance")}:{" "}
                          </span>
                          <span className="font-mono font-semibold tabular-nums text-foreground">
                            {formatMoney(item.outstanding_balance)}
                          </span>
                        </span>
                        <span className="whitespace-nowrap">
                          <span className="text-muted-foreground">
                            {l("orders_overdue_balance")}:{" "}
                          </span>
                          <span className="font-mono font-semibold tabular-nums text-rose-600">
                            {formatMoney(item.overdue_balance)}
                          </span>
                        </span>
                        <ChevronRight className="size-4 shrink-0 text-muted-foreground" />
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>
        </section>
      ) : null}

      <div>
        {listError ? (
          <div className="mb-3 rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-sm text-rose-700">
            {listError}
          </div>
        ) : null}
        <DataTableSurface
          rows={orders}
          pagination={pagination}
          columns={orderTableColumns}
          rowId={getOrderRowId}
          defaultDensity="compact"
          defaultFrozenColumns={ORDER_DEFAULT_FROZEN_COLUMNS}
          dictionary={tx}
          groupLabels={orderColumnGroupLabels}
          loading={loading}
          maxFrozenColumns={ORDER_MAX_FROZEN_COLUMNS}
          mobilePrimaryColumnId="order_number"
          mobileDetailColumnIds={
            readsOnlyOrderPart
              ? LIST_MOBILE_DETAIL_COLS_SCOPED
              : LIST_MOBILE_DETAIL_COLS_FULL
          }
          toolbarClassName="items-end gap-2.5 bg-muted/[0.14] px-4 py-3 sm:flex-wrap sm:overflow-x-visible"
          toolbarStart={
            <div className="flex min-w-0 flex-1 flex-wrap items-end gap-x-2 gap-y-2.5 max-sm:basis-full">
              <ToolbarField
                label={t.common_search}
                className="w-full min-w-0 flex-1 max-sm:basis-full sm:w-auto sm:min-w-[200px] sm:max-w-xs"
              >
                <div className="relative">
                  <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
                  <Input
                    id="orders-search"
                    value={filters.search}
                    data-readonly="exempt"
                    onChange={(event) => {
                      const search = event.target.value;
                      onFiltersChange((current) => ({ ...current, search }));
                    }}
                    onKeyDown={(event) => {
                      if (event.key === "Escape") {
                        onFiltersChange((current) => ({ ...current, search: "" }));
                        (event.target as HTMLInputElement).blur();
                      }
                    }}
                    placeholder={t.search_placeholder}
                    className={cn(
                      shellInputClassName,
                      "h-9 rounded-md bg-field pl-8 text-base pointer-coarse:text-base lg:h-8 lg:text-xs",
                    )}
                  />
                </div>
              </ToolbarField>

              <ToolbarField
                label={t.orders_patient}
                className="w-full min-w-0 flex-1 max-sm:basis-full sm:w-auto sm:min-w-[180px] sm:max-w-[260px]"
              >
                <NativeComboboxSelect
                  value={filters.patientId || "__all__"}
                  onChange={(event) => {
                    const patientId =
                      event.target.value && event.target.value !== "__all__"
                        ? event.target.value
                        : "";
                    onFiltersChange((current) => ({ ...current, patientId }));
                    onSyncQuery({ patient: patientId || null });
                  }}
                  className={cn(
                    selectClassName,
                    "min-h-9 w-full rounded-md bg-field text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0",
                  )}
                >
                  <option value="__all__">{t.orders_all_patients}</option>
                  {patients.map((patient) => (
                    <option key={patient.id} value={patient.id}>
                      {patientLabel(patient, t.orders_patient_fallback)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </ToolbarField>

              <ToolbarField
                label={t.orders_phase}
                className="w-full max-sm:flex-1 max-sm:basis-[40%] sm:w-[160px]"
              >
                <NativeComboboxSelect
                  value={filters.phase || "__all__"}
                  onChange={(event) =>
                    onFiltersChange((current) => ({
                      ...current,
                      phase:
                        event.target.value && event.target.value !== "__all__"
                          ? event.target.value
                          : "",
                    }))
                  }
                  className={cn(
                    selectClassName,
                    "min-h-9 w-full rounded-md bg-field text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0",
                  )}
                >
                  <option value="__all__">{t.orders_phase}</option>
                  {ORDER_PHASES.map((phase) => (
                    <option key={phase} value={phase}>
                      {phaseLabel(phase)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </ToolbarField>

              <ToolbarField
                label={t.users_status}
                className="w-full max-sm:flex-1 max-sm:basis-[40%] sm:w-[140px]"
              >
                <NativeComboboxSelect
                  value={filters.status || "__all__"}
                  onChange={(event) =>
                    onFiltersChange((current) => ({
                      ...current,
                      status:
                        event.target.value && event.target.value !== "__all__"
                          ? event.target.value
                          : "",
                    }))
                  }
                  className={cn(
                    selectClassName,
                    "min-h-9 w-full rounded-md bg-field text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0",
                  )}
                >
                  <option value="__all__">{t.users_status}</option>
                  {ORDER_STATUSES.map((status) => (
                    <option key={status} value={status}>
                      {orderStatusLabel(status)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </ToolbarField>

              {readsOnlyOrderPart ? null : (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  aria-expanded={providerFiltersShown}
                  className="min-h-9 rounded-md bg-field px-2.5 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                  onClick={() => setMoreFiltersOpen((open) => !open)}
                >
                  <SlidersHorizontal className="size-3.5" />
                  {lang === "de" ? "Anbieter und Arzt" : "Провайдер и врач"}
                  {providerFiltersCount > 0 ? (
                    <Badge
                      variant="outline"
                      className="rounded-full border-orange-300 bg-orange-50 px-1.5 py-0 text-[10px] text-orange-900"
                    >
                      {providerFiltersCount}
                    </Badge>
                  ) : null}
                  <ChevronDown
                    className={cn(
                      "size-3.5 transition-transform",
                      providerFiltersShown && "rotate-180",
                    )}
                  />
                </Button>
              )}
              <div className="flex flex-wrap items-center gap-1.5">
                {assignedToMe ? (
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    className="min-h-9 rounded-md bg-field px-2.5 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                    data-testid="orders-assigned-to-me-filter"
                    title={lang === "de" ? "Filter entfernen" : "Снять фильтр"}
                    onClick={() => onSyncQuery({ assigned: null })}
                  >
                    {lang === "de" ? "Nur meine Patienten" : "Только мои пациенты"}
                    <X className="size-3.5" />
                  </Button>
                ) : null}
                <Button
                  type="button"
                  variant="outline"
                  size="icon-sm"
                  className="size-9 shrink-0 rounded-md bg-field pointer-coarse:size-11 lg:pointer-fine:size-8"
                  title={t.orders_refresh}
                  aria-label={t.orders_refresh}
                  onClick={onReload}
                >
                  <RefreshCw className={cn("size-3.5", loading && "animate-spin")} />
                </Button>
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="min-h-9 rounded-md bg-field px-2.5 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                  disabled={!anyQuickFilterActive}
                  onClick={() => {
                    onFiltersChange(DEFAULT_FILTERS);
                    onSyncQuery({
                      assigned: null,
                      status: null,
                      patient: null,
                      taxonomy: null,
                      provider: null,
                      doctor: null,
                      order: null,
                    });
                  }}
                >
                  <X className="size-3.5" />
                  {t.common_reset}
                </Button>
              </div>
            </div>
          }
          toolbarAfter={
            !readsOnlyOrderPart && providerFiltersShown ? (
              <div className="flex flex-wrap items-end gap-x-2 gap-y-2.5 border-b border-border/70 bg-muted/[0.14] px-4 pb-3 pt-1">
                <ToolbarField
                  label={`${t.common_provider} / ${t.providers_category}`}
                  className="w-full min-w-0 flex-1 sm:min-w-[260px] lg:max-w-2xl"
                >
                  <ProviderSelectWithTaxonomyFilter
                    value={filters.providerId}
                    data-readonly="exempt"
                    providers={providers}
                    taxonomyNodes={taxonomyNodes}
                    taxonomyValue={filters.providerTaxonomyNodeId}
                    providerPlaceholder={t.common_provider}
                    taxonomyPlaceholder={t.providers_category}
                    taxonomyAllLabel={t.providers_category}
                    containerClassName="grid w-full grid-cols-1 gap-2 sm:grid-cols-2"
                    taxonomySelectClassName={cn(
                      selectClassName,
                      "min-h-9 min-w-0 rounded-md bg-field text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0",
                    )}
                    providerSelectClassName={cn(
                      selectClassName,
                      "min-h-9 min-w-0 rounded-md bg-field text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0",
                    )}
                    providerLabel={(provider) =>
                      `${provider.name}${provider.address_city ? ` (${provider.address_city})` : ""}`
                    }
                    onTaxonomyChange={(providerTaxonomyNodeId) => {
                      onFiltersChange((current) => ({
                        ...current,
                        providerTaxonomyNodeId,
                      }));
                      onSyncQuery({ taxonomy: providerTaxonomyNodeId || null });
                    }}
                    onChange={(providerId) => {
                      onFiltersChange((current) => ({
                        ...current,
                        providerId,
                        doctorId: "",
                      }));
                      onSyncQuery({ provider: providerId || null, doctor: null });
                    }}
                  />
                </ToolbarField>

                <ToolbarField
                  label={t.orders_filter_doctor}
                  className="w-full min-w-0 flex-1 sm:min-w-[200px] lg:max-w-xs"
                >
                  <NativeComboboxSelect
                    value={filters.doctorId || "__all__"}
                    onChange={(event) => {
                      const doctorId =
                        event.target.value && event.target.value !== "__all__"
                          ? event.target.value
                          : "";
                      onFiltersChange((current) => ({ ...current, doctorId }));
                      onSyncQuery({ doctor: doctorId || null });
                    }}
                    disabled={!filters.providerId}
                    className={cn(
                      selectClassName,
                      "min-h-9 w-full rounded-md bg-field text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0",
                    )}
                  >
                    <option value="__all__">{t.orders_filter_doctor}</option>
                    {filterDoctorOptions.map((doctor) => (
                      <option key={doctor.id} value={doctor.id}>
                        {doctor.name}
                        {doctorSpecialtyLabel(doctor, lang)
                          ? ` (${doctorSpecialtyLabel(doctor, lang)})`
                          : ""}
                      </option>
                    ))}
                  </NativeComboboxSelect>
                </ToolbarField>
              </div>
            ) : undefined
          }
          activeRowId={selectedOrderId}
          onRowClick={handleOrderRowClick}
          rowAccent={getOrderRowAccent}
          emptyState={
            <EmptyState
              title={
                lang === "de" ? "Keine Aufträge gefunden" : "Заказы не найдены"
              }
              description={
                anyQuickFilterActive
                  ? lang === "de"
                    ? "Für die ausgewählten Filter gibt es keine Aufträge. Ändern Sie die Filter oder setzen Sie sie zurück."
                    : "По выбранным фильтрам заказов нет. Измените или сбросьте фильтры."
                  : tx.orders_subtitle
              }
              action={
                canCreate ? (
                  <Button
                    type="button"
                    className="h-9 rounded-lg px-3.5"
                    onClick={onOpenCreateDialog}
                  >
                    <Plus className="size-4" />
                    {t.orders_new_button}
                  </Button>
                ) : undefined
              }
            />
          }
        />
      </div>
    </>
  );
}
