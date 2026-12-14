import { useMemo, type SetStateAction } from "react";
import { FileOutput, PencilLine, Plus, RefreshCw, Search, X } from "lucide-react";

import { DataTablePager } from "@/components/data-table/data-table-pager";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import { ToolbarField } from "@/components/data-table/toolbar-field";
import type { ColumnDef } from "@/components/data-table/types";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import { StatusChip } from "@/components/ui/status-chip";
import {
  Banner as ShellBanner,
  StatusBadge,
  inputClass as shellInputClassName,
  selectClass as shellSelectClassName,
} from "@/components/ui-shell";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { invoiceTypeTone, statusBadgeClass } from "../../appearance/status-appearance";
import { invoiceListAmounts } from "../../model/invoice-amounts";
import {
  DEFAULT_FILTERS,
  DEFAULT_INVOICE_PAGE_SIZE,
  INVOICE_FILTER_STATUSES,
  INVOICE_TYPES,
  activeDunningBlock,
  formatDate,
  formatDateTime,
  invoiceDisplayNumber,
  invoiceDisplayQuoteNumber,
  invoiceDisplayStatus,
  invoiceIssuedAt,
  invoiceListFilterQuery,
  invoiceSubjectName,
  isCounterpartyInvoice,
  recipientEntityTypeLabel,
} from "../../model/invoice-model";
import {
  INVOICE_AMOUNT_CELL_CLASS,
  INVOICE_DEFAULT_FROZEN_COLUMNS,
  INVOICE_DEFAULT_HIDDEN_COLUMNS,
  INVOICE_MAX_FROZEN_COLUMNS,
  buildInvoiceColumnGroups,
  getInvoiceStatusLabel,
  getInvoiceTypeLabel,
  quoteOptionLabel,
  type InvoicesPageText,
} from "../../model/invoices-page-helpers";
import type {
  Filters,
  InvoiceItem,
  OrderOption,
  PatientOption,
  QuoteOption,
} from "../../model/types";
import { EmptyState, InvoiceSubAmount } from "../shared/invoices-primitives";

const selectClassName = shellSelectClassName;

export type InvoicesListSectionProps = {
  invoices: InvoiceItem[];
  invoicePage: number;
  invoiceTotal: number;
  invoiceTotalPages: number;
  listBusy: boolean;
  listError: string | null;
  optionsError: string | null;
  filters: Filters;
  patients: PatientOption[];
  orders: OrderOption[];
  quotes: QuoteOption[];
  filteredOrders: OrderOption[];
  filteredQuotes: QuoteOption[];
  createdWithinDays: number | null;
  openAdvances: boolean;
  anyQuickFilterActive: boolean;
  selectedInvoiceId: string;
  canCreate: boolean;
  text: InvoicesPageText;
  locale: string;
  formatMoney: (value: unknown, currency?: string) => string;
  onFiltersChange: (value: SetStateAction<Filters>) => void;
  onPageChange: (value: SetStateAction<number>) => void;
  onSyncQuery: (
    patch: Record<string, string | null | undefined>,
    options?: { replace?: boolean },
  ) => void;
  onRefresh: () => void;
  onOpenInvoice: (invoiceId: string) => void;
  onOpenCreate: () => void;
};

export function InvoicesListSection({
  invoices,
  invoicePage,
  invoiceTotal,
  invoiceTotalPages,
  listBusy,
  listError,
  optionsError,
  filters,
  patients,
  orders,
  quotes,
  filteredOrders,
  filteredQuotes,
  createdWithinDays,
  openAdvances,
  anyQuickFilterActive,
  selectedInvoiceId,
  canCreate,
  text,
  locale,
  formatMoney,
  onFiltersChange,
  onPageChange,
  onSyncQuery,
  onRefresh,
  onOpenInvoice,
  onOpenCreate,
}: InvoicesListSectionProps) {
  const { t, lang } = useLang();
  const invoiceColumnGroups = useMemo(() => buildInvoiceColumnGroups(t), [t]);
  const invoiceStatusLabel = (status: string) => getInvoiceStatusLabel(status, t);
  const invoiceTypeLabel = (invoiceType: string) => getInvoiceTypeLabel(invoiceType, t);

  const invoiceTableColumns = useMemo<ColumnDef<InvoiceItem>[]>(() => {
    const statusLabel = (status: string) => getInvoiceStatusLabel(status, t);
    const typeLabel = (invoiceType: string) => getInvoiceTypeLabel(invoiceType, t);
    return [
      {
        id: "invoice_number",
        label: t.invoices_number,
        accessor: (row) => invoiceDisplayNumber(row, t.revenue_invoices_draft_number),
        filterType: "text",
        group: "identity",
        sortable: true,
        searchable: true,
        required: true,
        pinned: "left",
        width: 180,
        render: (row) =>
          row.invoice_number ? (
            <span className="font-mono text-xs tracking-[0.14em] text-foreground">
              {row.invoice_number}
            </span>
          ) : (
            <StatusChip className="w-fit">
              <PencilLine aria-hidden="true" className="size-3" />
              {t.revenue_invoices_draft_number}
            </StatusChip>
          ),
      },
      {
        id: "issued_at",
        label: t.invoices_issued_at,
        accessor: (row) => row.issued_at,
        filterType: "date",
        group: "audit",
        sortable: true,
        width: 150,
        render: (row) => formatDateTime(invoiceIssuedAt(row), locale, t.common_not_set),
      },
      {
        id: "patient_name",
        label: lang === "de" ? "Patient / Empfänger" : "Пациент / получатель",
        accessor: (row) => invoiceSubjectName(row, ""),
        filterType: "text",
        group: "identity",
        sortable: true,
        searchable: true,
        required: true,
        pinned: "left",
        width: 240,
        render: (row) => {
          const subject = invoiceSubjectName(row, t.common_not_set);
          const counterparty = isCounterpartyInvoice(row);
          const entityBadge = counterparty
            ? recipientEntityTypeLabel(
                row.recipient_entity_type ?? row.recipient?.entity_type ?? "custom",
                lang === "de" ? "de" : "ru",
              )
            : null;
          return (
            <div className="flex flex-wrap items-center gap-1.5">
              <span className="font-mono text-xs text-foreground">{subject}</span>
              {entityBadge ? (
                <Badge variant="outline" className="rounded-full px-1.5 py-0 text-[10px] font-normal">
                  {entityBadge}
                </Badge>
              ) : null}
            </div>
          );
        },
      },
      {
        id: "recipient_name",
        label: text.payerRole,
        accessor: (row) =>
          isCounterpartyInvoice(row) || row.recipient?.is_payer
            ? (row.recipient?.name ?? invoiceSubjectName(row, ""))
            : "",
        filterType: "text",
        group: "identity",
        sortable: true,
        searchable: true,
        width: 200,
        render: (row) =>
          isCounterpartyInvoice(row) || row.recipient?.is_payer ? (
            <span className="text-xs text-foreground">
              {row.recipient?.name || invoiceSubjectName(row, t.common_not_set)}
            </span>
          ) : (
            <span className="text-xs text-muted-foreground">{t.invoices_patient}</span>
          ),
      },
      {
        id: "patient_pid",
        label: t.revenue_common_patient_id,
        accessor: (row) => row.patient_pid ?? "",
        sortable: true,
        width: 130,
        render: (row) => (
          <span className="text-xs text-foreground">{row.patient_pid || t.common_not_set}</span>
        ),
      },
      {
        id: "order_number",
        label: t.orders_title,
        accessor: (row) => row.order_number ?? row.related_order_number,
        filterType: "text",
        group: "context",
        sortable: true,
        searchable: true,
        width: 180,
        render: (row) =>
          row.order_number ??
          row.related_order_number ?? <StatusBadge tone="neutral">{text.noOrder}</StatusBadge>,
      },
      {
        id: "quote_number",
        label: text.createQuoteSection,
        accessor: (row) => invoiceDisplayQuoteNumber(row) ?? "",
        filterType: "text",
        group: "context",
        sortable: true,
        searchable: true,
        width: 160,
        render: (row) => invoiceDisplayQuoteNumber(row) ?? t.common_not_set,
      },
      {
        id: "invoice_type",
        label: t.invoices_type,
        accessor: (row) => row.invoice_type,
        filterType: "enum",
        filterOptions: INVOICE_TYPES.map((invoiceType) => ({
          value: invoiceType,
          label: typeLabel(invoiceType),
        })),
        group: "status",
        sortable: true,
        width: 140,
        render: (row) => (
          <StatusBadge tone={invoiceTypeTone(row.invoice_type)}>
            {typeLabel(row.invoice_type)}
          </StatusBadge>
        ),
      },
      {
        id: "status",
        label: t.invoices_status,
        accessor: (row) => invoiceDisplayStatus(row),
        filterType: "enum",
        filterOptions: INVOICE_FILTER_STATUSES.map((status) => ({
          value: status,
          label: statusLabel(status),
        })),
        group: "status",
        sortable: true,
        width: 150,
        render: (row) => (
          <span className="inline-flex flex-wrap items-center gap-1">
            <StatusBadge tone={statusBadgeClass(invoiceDisplayStatus(row))}>
              {statusLabel(invoiceDisplayStatus(row))}
            </StatusBadge>
            {activeDunningBlock(row) ? (
              <StatusBadge tone="warning">{t.revenue_invoices_dunning_block}</StatusBadge>
            ) : null}
          </span>
        ),
      },
      {
        id: "due_date",
        label: t.invoices_due_at,
        accessor: (row) => row.due_date ?? "",
        filterType: "date",
        group: "audit",
        sortable: true,
        width: 150,
        render: (row) => formatDate(row.due_date, locale, t.common_not_set),
      },
      {
        id: "paid_amount",
        label: lang === "de" ? "Bezahlt / angerechnet" : "Оплачено / зачтено",
        accessor: (row) => invoiceListAmounts(row).settled,
        filterType: "number",
        group: "finance",
        sortable: true,
        width: 150,
        cellClassName: INVOICE_AMOUNT_CELL_CLASS,
        render: (row) => {
          const amounts = invoiceListAmounts(row);
          return (
            <span className="block text-right money text-foreground">
              {formatMoney(amounts.settled, row.currency)}
              {amounts.prepayment > 0 ? (
                <InvoiceSubAmount
                  label={lang === "de" ? "davon Vorauszahlung" : "в т.ч. предоплата"}
                  amount={formatMoney(amounts.prepayment, row.currency)}
                />
              ) : null}
            </span>
          );
        },
      },
      {
        id: "balance_due",
        label: text.balance,
        accessor: (row) => Number(row.balance_due ?? 0),
        filterType: "number",
        group: "finance",
        sortable: true,
        width: 140,
        cellClassName: INVOICE_AMOUNT_CELL_CLASS,
        render: (row) => {
          const amounts = invoiceListAmounts(row);
          return (
            <span className="block text-right money text-foreground">
              {formatMoney(row.balance_due, row.currency)}
              {Number(row.advance_credit_available ?? 0) > 0 && row.invoice_type !== "final" ? (
                <InvoiceSubAmount
                  label={`${t.finance_invoice_amount_to_pay}:`}
                  amount={formatMoney(row.amount_to_pay, row.currency)}
                  title={t.finance_invoice_advance_credit}
                />
              ) : null}
              {amounts.credit > 0 ? (
                <InvoiceSubAmount
                  className="text-amber-700"
                  label={lang === "de" ? "Guthaben" : "Переплата"}
                  amount={formatMoney(amounts.credit, row.currency)}
                />
              ) : null}
            </span>
          );
        },
      },
      {
        id: "total_gross",
        label: t.invoices_total,
        accessor: (row) => invoiceListAmounts(row).total,
        filterType: "number",
        group: "finance",
        sortable: true,
        width: 150,
        cellClassName: INVOICE_AMOUNT_CELL_CLASS,
        render: (row) => {
          const amounts = invoiceListAmounts(row);
          return (
            <span className="block text-right money text-foreground">
              {formatMoney(amounts.total, row.currency)}
              {amounts.credited > 0 ? (
                <InvoiceSubAmount
                  leadingAmount={formatMoney(amounts.issuedTotal, row.currency)}
                  label={`− ${lang === "de" ? "Gutschriften" : "кредит-ноты"}`}
                  amount={formatMoney(amounts.credited, row.currency)}
                />
              ) : null}
            </span>
          );
        },
      },
    ];
  }, [formatMoney, lang, locale, t, text]);

  return (
    <>
      {optionsError ? <ShellBanner tone="error">{optionsError}</ShellBanner> : null}

      <div className="space-y-3">
        {listError ? <ShellBanner tone="error">{listError}</ShellBanner> : null}
        <DataTableSurface
          rows={invoices}
          columns={invoiceTableColumns}
          rowId={(row) => row.id}
          defaultDensity="compact"
          rowsGrowWithContent
          defaultFrozenColumns={INVOICE_DEFAULT_FROZEN_COLUMNS}
          dictionary={t as unknown as Record<string, string>}
          groupLabels={invoiceColumnGroups}
          loading={listBusy}
          maxFrozenColumns={INVOICE_MAX_FROZEN_COLUMNS}
          defaultHiddenColumns={INVOICE_DEFAULT_HIDDEN_COLUMNS}
          mobilePrimaryColumnId="invoice_number"
          mobileDetailColumnIds={[
            "patient_name",
            "invoice_type",
            "status",
            "due_date",
            "paid_amount",
            "balance_due",
            "total_gross",
            "order_number",
          ]}
          toolbarClassName="sm:flex-wrap sm:overflow-x-visible"
          toolbarStart={
            <>
              <span className="flex h-8 shrink-0 items-center self-end text-[13px] font-semibold tracking-tight text-foreground">
                <SectionHeading icon={FileOutput}>
                  {lang === "de" ? "Ausgangsrechnungen" : "Исходящие счета"}
                </SectionHeading>
              </span>
              <span aria-hidden className="mx-1 mb-2 hidden h-4 w-px shrink-0 self-end bg-border sm:block" />
              <ToolbarField
                label={t.common_search}
                className="w-full min-w-0 flex-1 sm:w-auto sm:min-w-[200px] sm:max-w-xs"
              >
                <div className="relative">
                  <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
                  <Input
                    value={filters.search}
                    data-readonly="exempt"
                    onChange={(event) => {
                      onFiltersChange((current) => ({ ...current, search: event.target.value }));
                      onPageChange(1);
                    }}
                    onKeyDown={(event) => {
                      if (event.key === "Escape") {
                        onFiltersChange((current) => ({ ...current, search: "" }));
                        onPageChange(1);
                        (event.target as HTMLInputElement).blur();
                      }
                    }}
                    className={cn(
                      shellInputClassName,
                      "h-9 rounded-md bg-field pl-8 text-base pointer-coarse:text-base lg:h-8 lg:text-xs",
                    )}
                    placeholder={text.searchPlaceholder}
                  />
                </div>
              </ToolbarField>

              <ToolbarField label={t.invoices_patient} className="w-full sm:w-auto">
                <NativeComboboxSelect
                  value={filters.patientId || "__all__"}
                  onChange={(event) => {
                    const patientId =
                      event.target.value && event.target.value !== "__all__"
                        ? event.target.value
                        : "";
                    onFiltersChange((current) => ({
                      ...current,
                      patientId,
                      orderId:
                        current.orderId &&
                        orders.some(
                          (order) => order.id === current.orderId && order.patient_id === patientId,
                        )
                          ? current.orderId
                          : "",
                      quoteId:
                        current.quoteId &&
                        quotes.some(
                          (quote) => quote.id === current.quoteId && quote.patient_id === patientId,
                        )
                          ? current.quoteId
                          : "",
                    }));
                    onPageChange(1);
                    onSyncQuery({ patient: patientId || null, order: null, quote: null, page: null });
                  }}
                  className={cn(
                    selectClassName,
                    "min-h-9 w-full min-w-0 rounded-md bg-field text-xs pointer-coarse:min-h-11 sm:w-[200px] lg:pointer-fine:h-8 lg:pointer-fine:min-h-0",
                  )}
                >
                  <option value="__all__">{t.invoices_patient}</option>
                  {patients.map((patient) => (
                    <option key={patient.id} value={patient.id}>
                      {`${patient.patient_id} | ${[patient.first_name, patient.last_name]
                        .filter(Boolean)
                        .join(" ")}`}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </ToolbarField>

              <ToolbarField label={t.orders_title} className="w-full sm:w-auto">
                <NativeComboboxSelect
                  value={filters.orderId || "__all__"}
                  onChange={(event) => {
                    const orderId =
                      event.target.value && event.target.value !== "__all__"
                        ? event.target.value
                        : "";
                    onFiltersChange((current) => ({
                      ...current,
                      orderId,
                      quoteId:
                        current.quoteId &&
                        quotes.some(
                          (quote) => quote.id === current.quoteId && quote.order_id === orderId,
                        )
                          ? current.quoteId
                          : "",
                    }));
                    onPageChange(1);
                    onSyncQuery({ order: orderId || null, quote: null, page: null });
                  }}
                  className={cn(
                    selectClassName,
                    "min-h-9 w-full min-w-0 rounded-md bg-field text-xs pointer-coarse:min-h-11 sm:w-[200px] lg:pointer-fine:h-8 lg:pointer-fine:min-h-0",
                  )}
                >
                  <option value="__all__">{text.allOrders}</option>
                  {filteredOrders.map((order) => (
                    <option key={order.id} value={order.id}>
                      {`${order.order_number} | ${order.patient_pid} | ${order.patient_name}`}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </ToolbarField>

              <ToolbarField label={text.allQuotes} className="w-full sm:w-auto">
                <NativeComboboxSelect
                  value={filters.quoteId || "__all__"}
                  onChange={(event) => {
                    const quoteId =
                      event.target.value && event.target.value !== "__all__"
                        ? event.target.value
                        : "";
                    onFiltersChange((current) => ({ ...current, quoteId }));
                    onPageChange(1);
                    onSyncQuery({ quote: quoteId || null, page: null });
                  }}
                  className={cn(
                    selectClassName,
                    "min-h-9 w-full min-w-0 rounded-md bg-field text-xs pointer-coarse:min-h-11 sm:w-[170px] lg:pointer-fine:h-8 lg:pointer-fine:min-h-0",
                  )}
                >
                  <option value="__all__">{text.allQuotes}</option>
                  {filteredQuotes.map((quote) => (
                    <option key={quote.id} value={quote.id}>
                      {quoteOptionLabel(quote)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </ToolbarField>

              <ToolbarField label={t.invoices_status} className="w-full sm:w-auto">
                <NativeComboboxSelect
                  value={filters.status || "__all__"}
                  onChange={(event) => {
                    const status =
                      event.target.value && event.target.value !== "__all__"
                        ? event.target.value
                        : "";
                    onFiltersChange((current) => ({ ...current, status }));
                    onPageChange(1);
                    onSyncQuery({ ...invoiceListFilterQuery({ status }), page: null });
                  }}
                  className={cn(
                    selectClassName,
                    "min-h-9 w-full min-w-0 rounded-md bg-field text-xs pointer-coarse:min-h-11 sm:w-[140px] lg:pointer-fine:h-8 lg:pointer-fine:min-h-0",
                  )}
                >
                  <option value="__all__">{t.invoices_status}</option>
                  {INVOICE_FILTER_STATUSES.map((status) => (
                    <option key={status} value={status}>
                      {invoiceStatusLabel(status)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </ToolbarField>

              <ToolbarField
                label={lang === "de" ? "Empfängergruppe" : "Категория"}
                className="w-full sm:w-auto"
              >
                <NativeComboboxSelect
                  value={filters.scope || "__all__"}
                  data-testid="invoices-scope-filter"
                  onChange={(event) => {
                    const scope =
                      event.target.value === "patient" || event.target.value === "counterparty"
                        ? event.target.value
                        : "";
                    onFiltersChange((current) => ({ ...current, scope }));
                    onPageChange(1);
                    onSyncQuery({ ...invoiceListFilterQuery({ scope }), page: null });
                  }}
                  className={cn(
                    selectClassName,
                    "min-h-9 w-full min-w-0 rounded-md bg-field text-xs pointer-coarse:min-h-11 sm:w-[180px] lg:pointer-fine:h-8 lg:pointer-fine:min-h-0",
                  )}
                >
                  <option value="__all__">{lang === "de" ? "Alle Rechnungen" : "Все счета"}</option>
                  <option value="patient">{lang === "de" ? "Patienten" : "Пациенты"}</option>
                  <option value="counterparty">
                    {lang === "de" ? "Kliniken & Empfänger" : "Клиники и контрагенты"}
                  </option>
                </NativeComboboxSelect>
              </ToolbarField>

              <ToolbarField label={t.invoices_type} className="w-full sm:w-auto">
                <NativeComboboxSelect
                  value={filters.invoiceType || "__all__"}
                  onChange={(event) => {
                    const invoiceType =
                      event.target.value && event.target.value !== "__all__"
                        ? event.target.value
                        : "";
                    onFiltersChange((current) => ({ ...current, invoiceType }));
                    onPageChange(1);
                    onSyncQuery({ ...invoiceListFilterQuery({ invoiceType }), page: null });
                  }}
                  className={cn(
                    selectClassName,
                    "min-h-9 w-full min-w-0 rounded-md bg-field text-xs pointer-coarse:min-h-11 sm:w-[140px] lg:pointer-fine:h-8 lg:pointer-fine:min-h-0",
                  )}
                >
                  <option value="__all__">{t.invoices_type}</option>
                  {INVOICE_TYPES.map((invoiceType) => (
                    <option key={invoiceType} value={invoiceType}>
                      {invoiceTypeLabel(invoiceType)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </ToolbarField>

              <div className="ml-auto flex items-center gap-1">
                {createdWithinDays !== null ? (
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    data-testid="invoices-created-within-filter"
                    title={lang === "de" ? "Filter entfernen" : "Снять фильтр"}
                    onClick={() => {
                      onPageChange(1);
                      onSyncQuery({ created_within_days: null, page: null });
                    }}
                  >
                    {lang === "de"
                      ? `Erstellt in ${createdWithinDays} Tagen`
                      : `Созданы за ${createdWithinDays} дн.`}
                    <X className="size-3.5" />
                  </Button>
                ) : null}
                {openAdvances ? (
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    data-testid="invoices-open-advances-filter"
                    title={lang === "de" ? "Filter entfernen" : "Снять фильтр"}
                    onClick={() => {
                      onPageChange(1);
                      onSyncQuery({ open_advances: null, page: null });
                    }}
                  >
                    {lang === "de"
                      ? "Angeforderte Anzahlungen (unbezahlt)"
                      : "Запрошенные авансы (не оплачены)"}
                    <X className="size-3.5" />
                  </Button>
                ) : null}
                <Button
                  type="button"
                  variant="outline"
                  size="icon-sm"
                  title={text.refresh}
                  aria-label={text.refresh}
                  onClick={onRefresh}
                >
                  <RefreshCw className={cn("size-3.5", listBusy && "animate-spin")} />
                </Button>
                {anyQuickFilterActive ? (
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    onClick={() => {
                      onFiltersChange(DEFAULT_FILTERS);
                      onPageChange(1);
                      onSyncQuery({
                        patient: null,
                        order: null,
                        quote: null,
                        page: null,
                        status: null,
                        q: null,
                        scope: null,
                        type: null,
                        created_within_days: null,
                        open_advances: null,
                      });
                    }}
                  >
                    <X className="size-3.5" />
                    {t.common_reset}
                  </Button>
                ) : null}
              </div>
            </>
          }
          toolbarAfter={
            <DataTablePager
              pageIndex={Math.max(0, invoicePage - 1)}
              pageSize={DEFAULT_INVOICE_PAGE_SIZE}
              totalPages={invoiceTotalPages}
              totalRows={invoiceTotal}
              previousLabel={t.pagination_previous}
              nextLabel={t.pagination_next}
              onPageChange={(pageIndex) => {
                const nextPage = pageIndex + 1;
                onPageChange(nextPage);
                onSyncQuery({ page: nextPage > 1 ? String(nextPage) : null }, { replace: true });
              }}
            />
          }
          activeRowId={selectedInvoiceId || null}
          onRowClick={(row) => onOpenInvoice(row.id)}
          rowAccent={(row) => {
            if (row.id === selectedInvoiceId) return "bg-sky-500";
            if (row.status === "overdue") return "bg-rose-500";
            if (row.status === "paid") return "bg-emerald-500";
            return null;
          }}
          emptyState={
            anyQuickFilterActive ? (
              <EmptyState
                title={
                  lang === "de"
                    ? "Keine Rechnungen für diesen Filter"
                    : "Нет счетов по этому фильтру"
                }
                description={
                  lang === "de"
                    ? "Keine Rechnung passt zu den gewählten Filtern. Setzen Sie die Filter zurück, um alle Rechnungen zu sehen."
                    : "Ни один счёт не подходит под выбранные фильтры. Сбросьте фильтры, чтобы увидеть все счета."
                }
              />
            ) : (
              <EmptyState
                title={t.common_not_set}
                description={text.emptyInvoicesDescription}
                action={
                  canCreate ? (
                    <Button type="button" onClick={onOpenCreate}>
                      <Plus className="mr-2 size-4" />
                      {t.invoices_new}
                    </Button>
                  ) : null
                }
              />
            )
          }
          footer={({ filteredCount, totalCount }) => {
            const pageRowsLabel =
              filteredCount === totalCount
                ? `${totalCount}`
                : `${filteredCount} / ${totalCount}`;
            return `${text.pageLabel} ${invoicePage} ${text.pageOf} ${invoiceTotalPages} | ${pageRowsLabel} / ${invoiceTotal} ${text.invoiceCount}`;
          }}
        />
      </div>
    </>
  );
}
