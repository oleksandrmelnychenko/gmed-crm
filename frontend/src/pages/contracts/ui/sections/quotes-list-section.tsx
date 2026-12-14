import { useMemo, type SetStateAction } from "react";
import { FileText, Plus, Search, X } from "lucide-react";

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
import type { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import { quoteStatusClassName } from "../../appearance/status-appearance";
import {
  DEFAULT_QUOTE_FILTERS,
  QUOTE_FILTER_STATUSES,
  formatCurrency,
  formatDate,
  formatDateTime,
  orderOptionLabel,
  patientOptionLabel,
} from "../../model/contracts-model";
import {
  selectClassName,
  useContractTablePagination,
  type ContractsPageText,
} from "../../model/contracts-page-helpers";
import type { OrderOption, PatientOption, QuoteFilters, QuoteItem } from "../../model/types";
import { ContractsPager, EmptyState } from "../shared/contracts-primitives";

export function QuotesListSection({
  quotes,
  quoteFilters,
  quotesLoading,
  quotesError,
  selectedQuoteId,
  patients,
  orders,
  filteredOrderOptions,
  canCreateQuote,
  urlPatientId,
  urlOrderId,
  locale,
  t,
  text,
  quoteStatusLabel,
  onFiltersChange,
  onSyncQuery,
  onOpenQuote,
  onOpenCreateQuote,
}: {
  quotes: QuoteItem[];
  quoteFilters: QuoteFilters;
  quotesLoading: boolean;
  quotesError: string | null;
  selectedQuoteId: string;
  patients: PatientOption[];
  orders: OrderOption[];
  filteredOrderOptions: OrderOption[];
  canCreateQuote: boolean;
  urlPatientId: string;
  urlOrderId: string;
  locale: string;
  t: ReturnType<typeof useLang>["t"];
  text: ContractsPageText;
  quoteStatusLabel: (status: string) => string;
  onFiltersChange: (nextValue: SetStateAction<QuoteFilters>) => void;
  onSyncQuery: (patch: Record<string, string | null | undefined>) => void;
  onOpenQuote: (quoteId: string) => void;
  onOpenCreateQuote: () => void;
}) {
  const pagination = useContractTablePagination(
    quotes,
    JSON.stringify(quoteFilters),
  );

  const columns = useMemo<ColumnDef<QuoteItem>[]>(
    () => [
      {
        id: "quote_number",
        label: text.quotesTab,
        accessor: (row) => row.quote_number,
        sortable: true,
        required: true,
        width: 220,
        render: (row) => <span className="font-mono text-xs">{row.quote_number}</span>,
      },
      {
        id: "patient_name",
        label: t.contracts_patient,
        accessor: (row) => row.patient_name,
        sortable: true,
        required: true,
        width: 280,
        render: (row) => <span className="font-mono text-xs">{row.patient_name}</span>,
      },
      {
        id: "order_number",
        label: t.orders_title,
        accessor: (row) => row.order_number,
        sortable: true,
        width: 160,
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (row) => row.status,
        sortable: true,
        width: 150,
        render: (row) => (
          <Badge variant="outline" className={cn("rounded-full", quoteStatusClassName(row.status))}>
            {quoteStatusLabel(row.status)}
          </Badge>
        ),
      },
      {
        id: "total_gross",
        label: text.grossTotal,
        accessor: (row) => Number(row.total_gross ?? 0),
        filterType: "number",
        sortable: true,
        width: 150,
        render: (row) => <span className="money">{formatCurrency(row.total_gross, row.currency)}</span>,
      },
      {
        id: "valid_until",
        label: t.providers_service_valid_to,
        accessor: (row) => row.valid_until ?? "",
        sortable: true,
        width: 150,
        render: (row) => formatDate(row.valid_until, locale, t.common_not_set),
      },
      {
        id: "paid_amount",
        label: t.invoices_paid,
        accessor: (row) => Number(row.paid_amount ?? 0),
        filterType: "number",
        sortable: true,
        width: 150,
        render: (row) => <span className="money">{formatCurrency(row.paid_amount, row.currency)}</span>,
      },
      {
        id: "updated_at",
        label: text.updatedAt,
        accessor: (row) => row.updated_at,
        sortable: true,
        width: 180,
        render: (row) => formatDateTime(row.updated_at, locale, t.common_not_set),
      },
    ],
    [
      locale,
      quoteStatusLabel,
      t.common_not_set,
      t.contracts_patient,
      t.invoices_paid,
      t.orders_title,
      t.providers_service_valid_to,
      t.users_status,
      text.grossTotal,
      text.quotesTab,
      text.updatedAt,
    ],
  );

  return (
    <section>
      {quotesError ? (
        <div className="mb-3">
          <ShellBanner tone="error">{quotesError}</ShellBanner>
        </div>
      ) : null}

      <DataTableSurface
        rows={pagination.pagedRows}
        columns={columns}
        rowId={(row) => row.id}
        defaultDensity="compact"
        mobilePrimaryColumnId="quote_number"
        mobileDetailColumnIds={["patient_name", "order_number", "status", "total_gross", "paid_amount", "valid_until", "updated_at"]}
        dictionary={t as unknown as Record<string, string>}
        loading={quotesLoading}
        activeRowId={selectedQuoteId || null}
        onRowClick={(row) => onOpenQuote(row.id)}
        toolbarStart={
          <>
            <h2 className="flex h-8 shrink-0 items-center self-end text-[13px] font-semibold tracking-tight text-foreground">
              <SectionHeading icon={FileText}>{text.quotesTab}</SectionHeading>
            </h2>
            <span aria-hidden className="mx-1 mb-2 hidden h-4 w-px shrink-0 self-end bg-border sm:block" />
            <ToolbarField label={t.common_search} className="w-full min-w-0 flex-1 sm:w-auto sm:min-w-[220px] sm:max-w-sm">
              <div className="relative">
                <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
                <Input
                  type="search"
                  aria-label={`${text.quotesTab} ${t.common_search}`}
                  value={quoteFilters.search}
                  data-readonly="exempt"
                  onChange={(event) =>
                    onFiltersChange((current) => ({ ...current, search: event.target.value }))
                  }
                  className={cn(shellInputClassName, "h-9 rounded-md bg-field pl-8 text-base pointer-coarse:text-base lg:h-8 lg:text-xs")}
                  placeholder={t.common_search}
                />
              </div>
            </ToolbarField>
            <ToolbarField label={t.contracts_patient} className="w-full sm:w-auto">
              <NativeComboboxSelect
                value={quoteFilters.patientId || "__all__"}
                onChange={(event) => {
                  const patientId = event.target.value && event.target.value !== "__all__" ? event.target.value : "";
                  onFiltersChange((current) => ({
                    ...current,
                    patientId,
                    orderId:
                      patientId &&
                      current.orderId &&
                      orders.some((order) => order.id === current.orderId && order.patient_id === patientId)
                        ? current.orderId
                        : patientId
                          ? ""
                          : current.orderId,
                  }));
                  onSyncQuery({ patient: patientId || null, order: null });
                }}
                className={cn(selectClassName, "min-h-9 w-full min-w-0 pointer-coarse:min-h-11 sm:w-[260px] lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
              >
                <option value="__all__">
                  {t.revenue_filter_all_patients}
                </option>
                {patients.map((patient) => (
                  <option key={patient.id} value={patient.id}>
                    {patientOptionLabel(patient)}
                  </option>
                ))}
              </NativeComboboxSelect>
            </ToolbarField>
            <ToolbarField label={t.orders_title} className="w-full sm:w-auto">
              <NativeComboboxSelect
                value={quoteFilters.orderId || "__all__"}
                onChange={(event) => {
                  const orderId = event.target.value && event.target.value !== "__all__" ? event.target.value : "";
                  onFiltersChange((current) => ({ ...current, orderId }));
                  onSyncQuery({ order: orderId || null });
                }}
                className={cn(selectClassName, "min-h-9 w-full min-w-0 pointer-coarse:min-h-11 sm:w-[260px] lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
              >
                <option value="__all__">
                  {t.revenue_filter_all_orders}
                </option>
                {filteredOrderOptions.map((order) => (
                  <option key={order.id} value={order.id}>
                    {orderOptionLabel(order)}
                  </option>
                ))}
              </NativeComboboxSelect>
            </ToolbarField>
            <ToolbarField label={t.users_status} className="w-full sm:w-auto">
              <NativeComboboxSelect
                value={quoteFilters.status || "__all__"}
                onChange={(event) =>
                  onFiltersChange((current) => ({
                    ...current,
                    status:
                      event.target.value && event.target.value !== "__all__"
                        ? event.target.value
                        : "",
                  }))
                }
                className={cn(selectClassName, "min-h-9 w-full min-w-0 pointer-coarse:min-h-11 sm:w-[180px] lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
              >
                <option value="__all__">{t.providers_all}</option>
                {QUOTE_FILTER_STATUSES.map((status) => (
                  <option key={status} value={status}>
                    {quoteStatusLabel(status)}
                  </option>
                ))}
              </NativeComboboxSelect>
            </ToolbarField>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
              onClick={() => {
                onFiltersChange({
                  ...DEFAULT_QUOTE_FILTERS,
                  patientId: urlPatientId,
                  orderId: urlOrderId,
                });
              }}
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
            title={t.common_not_set}
            description={t.contracts_subtitle}
            action={
              canCreateQuote ? (
                <Button
                  type="button"
                  className="h-9 rounded-lg px-3.5"
                  onClick={onOpenCreateQuote}
                >
                  <Plus className="size-4" />
                  {text.createQuote}
                </Button>
              ) : null
            }
          />
        }
      />
    </section>
  );
}
