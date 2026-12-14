import { useEffect, useMemo, useRef } from "react";
import { BookOpen, ChartColumn, Download, FileText, RefreshCw } from "lucide-react";

import {
  DataTablePager,
  useDataTablePagination,
} from "@/components/data-table/data-table-pager";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import { ToolbarField } from "@/components/data-table/toolbar-field";
import type { ColumnDef } from "@/components/data-table/types";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import {
  Banner as ShellBanner,
  StatusBadge,
  inputClass as shellInputClassName,
} from "@/components/ui-shell";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { describeCashMovement } from "@/pages/company-finance/table-model";
import { DocumentSignatureAction } from "@/pages/documents/ui/document-signature-action";
import { formatDate } from "../../model/invoice-model";
import {
  ACCOUNTING_DEFAULT_FROZEN_COLUMNS,
  ACCOUNTING_MAX_FROZEN_COLUMNS,
  buildAccountingColumnGroups,
  getAccountingCategoryLabel,
  getAccountingDirectionLabel,
  type InvoicesPageText,
} from "../../model/invoices-page-helpers";
import type {
  AccountingEntry,
  AccountingLedgerPayload,
  AccountingMonthlyItem,
} from "../../model/types";
import { downloadAccountingLedgerExport } from "../shared/invoice-downloads";
import { EmptyState } from "../shared/invoices-primitives";

const PERIOD_YM_RE = /^(\d{4})-(\d{2})$/;

export type AccountingLedgerSectionProps = {
  accountingLedger: AccountingLedgerPayload | null;
  accountingBusy: boolean;
  accountingError: string | null;
  accountingYear: string;
  accountingCurrency: string;
  currentYear: string;
  text: InvoicesPageText;
  locale: string;
  formatMoney: (value: unknown, currency?: string) => string;
  onAccountingYearChange: (year: string) => void;
  onAccountingCurrencyChange: (currency: string) => void;
  onAccountingError: (message: string | null) => void;
  onRefresh: () => void;
  onOpenInvoice: (invoiceId: string) => void;
  onOpenAccountingEntry: (entry: AccountingEntry) => void;
  onOpenAccountingOriginal: (documentId: string) => void;
};

export function AccountingLedgerSection({
  accountingLedger,
  accountingBusy,
  accountingError,
  accountingYear,
  accountingCurrency,
  currentYear,
  text,
  locale,
  formatMoney,
  onAccountingYearChange,
  onAccountingCurrencyChange,
  onAccountingError,
  onRefresh,
  onOpenInvoice,
  onOpenAccountingEntry,
  onOpenAccountingOriginal,
}: AccountingLedgerSectionProps) {
  const { t, lang } = useLang();
  const accountingColumnGroups = useMemo(() => buildAccountingColumnGroups(t), [t]);
  const actionCallbacksRef = useRef({ onOpenInvoice, onOpenAccountingOriginal });
  useEffect(() => {
    actionCallbacksRef.current = { onOpenInvoice, onOpenAccountingOriginal };
  }, [onOpenInvoice, onOpenAccountingOriginal]);

  const accountingEntries = Array.isArray(accountingLedger?.entries)
    ? accountingLedger.entries
    : [];
  const accountingMonthly = Array.isArray(accountingLedger?.monthly)
    ? accountingLedger.monthly
    : [];
  const accountingEntriesPagination = useDataTablePagination(accountingEntries, accountingYear);
  const accountingMonthlyPagination = useDataTablePagination(accountingMonthly, accountingYear);
  const ledgerCurrency = accountingLedger?.currency ?? accountingCurrency;

  const accountingTableColumns = useMemo<ColumnDef<AccountingEntry>[]>(() => {
    const directionLabel = (direction: string) => getAccountingDirectionLabel(direction, t);
    const categoryLabel = (category: string) => getAccountingCategoryLabel(category, t);
    return [
      {
        id: "entry_date",
        label: text.ledgerDate,
        accessor: (row) => row.entry_date,
        filterType: "date",
        group: "audit",
        sortable: true,
        required: true,
        pinned: "left",
        width: 130,
        render: (row) => formatDate(row.entry_date, locale, t.common_not_set),
      },
      {
        id: "direction",
        label: text.ledgerDirection,
        accessor: (row) => row.direction,
        filterType: "enum",
        filterOptions: ["income", "expense"].map((direction) => ({
          value: direction,
          label: directionLabel(direction),
        })),
        group: "accounting",
        sortable: true,
        width: 130,
        render: (row) => (
          <StatusBadge tone={row.direction === "income" ? "success" : "error"}>
            {directionLabel(row.direction)}
          </StatusBadge>
        ),
      },
      {
        id: "invoice_number",
        label: t.invoices_number,
        accessor: (row) => row.invoice_number ?? row.external_invoice_number ?? "",
        filterType: "text",
        group: "context",
        sortable: true,
        searchable: true,
        width: 260,
        render: (row) => {
          const invoiceNumber = row.invoice_number ?? row.external_invoice_number;
          const canOpenInvoice = Boolean(row.invoice_id);
          const canOpenOriginal = Boolean(row.source_document_id);
          if (!invoiceNumber) return t.common_not_set;

          return (
            <div className="flex min-w-0 items-center gap-1.5">
              {canOpenInvoice || canOpenOriginal ? (
                <button
                  type="button"
                  className="min-w-0 truncate rounded px-1 py-0.5 text-left font-mono text-xs text-primary underline-offset-2 hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                  title={invoiceNumber}
                  onClick={(event) => {
                    event.stopPropagation();
                    if (row.invoice_id) {
                      actionCallbacksRef.current.onOpenInvoice(row.invoice_id);
                    } else if (row.source_document_id) {
                      actionCallbacksRef.current.onOpenAccountingOriginal(row.source_document_id);
                    }
                  }}
                >
                  {invoiceNumber}
                </button>
              ) : (
                <span
                  className="min-w-0 truncate font-mono text-xs text-foreground"
                  title={invoiceNumber}
                >
                  {invoiceNumber}
                </span>
              )}
              {row.source_document_id ? (
                <>
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    className="h-7 shrink-0 gap-1.5 px-2 text-xs"
                    title={row.source_document_name ?? text.originalDocument}
                    aria-label={`${text.originalDocument}: ${row.source_document_name ?? invoiceNumber}`}
                    onClick={(event) => {
                      event.stopPropagation();
                      if (row.source_document_id) {
                        actionCallbacksRef.current.onOpenAccountingOriginal(row.source_document_id);
                      }
                    }}
                  >
                    <FileText className="size-3.5 text-primary" />
                    {text.originalDocument}
                  </Button>
                  <DocumentSignatureAction
                    documentId={row.source_document_id}
                    title={row.source_document_name ?? invoiceNumber}
                    iconOnly
                  />
                </>
              ) : null}
            </div>
          );
        },
      },
      {
        id: "description",
        label: text.ledgerEntry,
        accessor: (row) => `${describeCashMovement(row.description, lang).label} ${row.description}`,
        filterType: "text",
        group: "accounting",
        sortable: true,
        searchable: true,
        pinned: "left",
        width: 260,
        render: (row) => (
          <span className="block truncate text-xs text-foreground" title={row.description}>
            {describeCashMovement(row.description, lang).label}
          </span>
        ),
      },
      {
        id: "category",
        label: text.ledgerCategory,
        accessor: (row) => categoryLabel(row.category),
        filterType: "text",
        group: "accounting",
        sortable: true,
        width: 150,
        render: (row) => (
          <span className="block truncate text-xs text-foreground">
            {categoryLabel(row.category)}
          </span>
        ),
      },
      {
        id: "order_number",
        label: t.orders_title,
        accessor: (row) => row.order_number ?? "",
        filterType: "text",
        group: "context",
        sortable: true,
        searchable: true,
        width: 160,
        render: (row) =>
          row.order_number ??
          (row.patient_id && row.external_invoice_id ? (
            <StatusBadge tone="warning">{text.noOrder}</StatusBadge>
          ) : (
            text.noOrder
          )),
      },
      {
        id: "patient_name",
        label: t.invoices_patient,
        accessor: (row) => row.patient_name ?? "",
        filterType: "text",
        group: "context",
        sortable: true,
        searchable: true,
        width: 210,
        render: (row) => row.patient_name || text.noPatient,
      },
      {
        id: "patient_pid",
        label: t.revenue_common_patient_id,
        accessor: (row) => row.patient_pid ?? "",
        filterType: "text",
        group: "context",
        sortable: true,
        searchable: true,
        width: 120,
        render: (row) => row.patient_pid || t.common_not_set,
      },
      {
        id: "amount_net",
        label: text.net,
        accessor: (row) => Number(row.amount_net ?? 0),
        filterType: "number",
        group: "finance",
        sortable: true,
        width: 130,
        render: (row) => (
          <span className="block text-right money text-foreground">
            {formatMoney(row.amount_net, row.currency)}
          </span>
        ),
      },
      {
        id: "amount_vat",
        label: t.invoices_vat,
        accessor: (row) => Number(row.amount_vat ?? 0),
        filterType: "number",
        group: "finance",
        sortable: true,
        width: 130,
        render: (row) => (
          <span className="block text-right money text-foreground">
            {formatMoney(row.amount_vat, row.currency)}
          </span>
        ),
      },
      {
        id: "amount_gross",
        label: text.gross,
        accessor: (row) => Number(row.amount_gross ?? 0),
        filterType: "number",
        group: "finance",
        sortable: true,
        width: 140,
        render: (row) => (
          <span className="block text-right money text-foreground">
            {formatMoney(row.amount_gross, row.currency)}
          </span>
        ),
      },
    ];
  }, [formatMoney, lang, locale, t, text]);

  const accountingMonthlyTableColumns = useMemo<ColumnDef<AccountingMonthlyItem>[]>(
    () => [
      {
        id: "period",
        label: text.ledgerPeriod,
        accessor: (row) => row.period,
        filterType: "text",
        group: "audit",
        sortable: true,
        required: true,
        pinned: "left",
        width: 160,
        render: (row) => (
          <span className="text-foreground">{row.period.replace(PERIOD_YM_RE, "$2.$1")}</span>
        ),
      },
      {
        id: "income_gross",
        label: text.income,
        accessor: (row) => Number(row.income_gross ?? 0),
        filterType: "number",
        group: "finance",
        sortable: true,
        width: 170,
        render: (row) => (
          <span className="block text-right money text-foreground">
            {formatMoney(row.income_gross, ledgerCurrency)}
          </span>
        ),
      },
      {
        id: "expense_gross",
        label: text.expense,
        accessor: (row) => Number(row.expense_gross ?? 0),
        filterType: "number",
        group: "finance",
        sortable: true,
        width: 170,
        render: (row) => (
          <span className="block text-right money text-foreground">
            {formatMoney(row.expense_gross, ledgerCurrency)}
          </span>
        ),
      },
      {
        id: "net_surplus",
        label: text.surplus,
        accessor: (row) => Number(row.net_surplus ?? 0),
        filterType: "number",
        group: "finance",
        sortable: true,
        width: 180,
        render: (row) => {
          const value = Number(row.net_surplus ?? 0);
          return (
            <span
              className={cn(
                "block text-right money",
                value > 0 ? "text-emerald-700" : value < 0 ? "text-rose-700" : "text-foreground",
              )}
            >
              {formatMoney(row.net_surplus, ledgerCurrency)}
            </span>
          );
        },
      },
    ],
    [formatMoney, ledgerCurrency, text],
  );

  return (
    <>
      <div className="space-y-2">
        {accountingError ? <ShellBanner tone="error">{accountingError}</ShellBanner> : null}
        {accountingLedger || accountingBusy ? (
          <DataTableSurface
            loading={accountingBusy}
            rows={accountingEntriesPagination.pagedRows}
            columns={accountingTableColumns}
            rowId={(row) => row.id}
            onRowClick={onOpenAccountingEntry}
            defaultDensity="compact"
            defaultFrozenColumns={ACCOUNTING_DEFAULT_FROZEN_COLUMNS}
            dictionary={t as unknown as Record<string, string>}
            groupLabels={accountingColumnGroups}
            maxFrozenColumns={ACCOUNTING_MAX_FROZEN_COLUMNS}
            mobilePrimaryColumnId="entry_date"
            mobileDetailColumnIds={[
              "direction",
              "invoice_number",
              "description",
              "patient_name",
              "amount_net",
              "amount_vat",
              "amount_gross",
            ]}
            toolbarStart={
              <>
                <span className="flex h-8 shrink-0 items-center self-end text-[13px] font-semibold tracking-tight text-foreground">
                  <SectionHeading icon={BookOpen}>{text.accountingTitle}</SectionHeading>
                </span>
                <span
                  aria-hidden
                  className="mx-1 mb-2 hidden h-4 w-px shrink-0 self-end bg-border sm:block"
                />
                <ToolbarField label={lang === "de" ? "Währung" : "Валюта"}>
                  <NativeComboboxSelect
                    value={accountingCurrency}
                    onChange={(event) => onAccountingCurrencyChange(event.target.value)}
                    aria-label={lang === "de" ? "Währung" : "Валюта"}
                    className={cn(
                      shellInputClassName,
                      "min-h-9 w-24 rounded-md text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0",
                    )}
                  >
                    {[
                      ...new Set([
                        accountingCurrency,
                        "EUR",
                        ...(accountingLedger?.available_currencies ?? []),
                      ]),
                    ]
                      .sort()
                      .map((currency) => (
                        <option key={currency} value={currency}>
                          {currency}
                        </option>
                      ))}
                  </NativeComboboxSelect>
                </ToolbarField>
                <ToolbarField label={t.dash_this_year}>
                  <Input
                    type="number"
                    min="2020"
                    max="2100"
                    value={accountingYear}
                    onChange={(event) => onAccountingYearChange(event.target.value || currentYear)}
                    aria-label={text.accountingTitle}
                    className={cn(
                      shellInputClassName,
                      "h-9 w-24 shrink-0 rounded-md bg-field text-base pointer-coarse:text-base lg:h-8 lg:text-xs",
                    )}
                  />
                </ToolbarField>
                <Button
                  type="button"
                  variant="outline"
                  size="icon-sm"
                  className="size-9 pointer-coarse:size-11 lg:pointer-fine:size-8"
                  title={text.refreshLedger}
                  aria-label={text.refreshLedger}
                  onClick={onRefresh}
                >
                  <RefreshCw className={cn("size-3.5", accountingBusy && "animate-spin")} />
                </Button>
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                  onClick={() =>
                    void downloadAccountingLedgerExport(accountingYear, accountingCurrency).catch(
                      (error) =>
                        onAccountingError(
                          error instanceof Error ? error.message : t.common_error,
                        ),
                    )
                  }
                >
                  <Download className="size-3.5" />
                  {text.exportCsv}
                </Button>
              </>
            }
            toolbarAfter={
              <DataTablePager
                pageIndex={accountingEntriesPagination.pageIndex}
                pageSize={accountingEntriesPagination.pageSize}
                totalPages={accountingEntriesPagination.totalPages}
                totalRows={accountingEntriesPagination.totalRows}
                previousLabel={t.pagination_previous}
                nextLabel={t.pagination_next}
                onPageChange={accountingEntriesPagination.onPageChange}
              />
            }
            rowAccent={(row) => (row.direction === "income" ? "bg-emerald-500" : "bg-rose-500")}
            emptyState={
              <EmptyState
                title={text.noAccountingEntries}
                description={text.noAccountingEntriesDescription}
              />
            }
          />
        ) : null}
      </div>
      {!accountingBusy && !accountingError && accountingLedger ? (
        <section>
          <DataTableSurface
            toolbarStart={
              <>
                <span className="flex h-8 shrink-0 items-center self-end text-[13px] font-semibold tracking-tight text-foreground">
                  <SectionHeading icon={ChartColumn}>{text.monthlyEuer}</SectionHeading>
                </span>
                <span aria-hidden className="mx-1 mb-2 h-4 w-px shrink-0 self-end bg-border" />
              </>
            }
            rows={accountingMonthlyPagination.pagedRows}
            columns={accountingMonthlyTableColumns}
            rowId={(row) => row.period}
            defaultDensity="compact"
            defaultFrozenColumns={["period"]}
            dictionary={t as unknown as Record<string, string>}
            groupLabels={accountingColumnGroups}
            maxFrozenColumns={2}
            toolbarClassName="border-b border-border/70 bg-card px-3 py-2"
            toolbarAfter={
              <DataTablePager
                pageIndex={accountingMonthlyPagination.pageIndex}
                pageSize={accountingMonthlyPagination.pageSize}
                totalPages={accountingMonthlyPagination.totalPages}
                totalRows={accountingMonthlyPagination.totalRows}
                previousLabel={t.pagination_previous}
                nextLabel={t.pagination_next}
                onPageChange={accountingMonthlyPagination.onPageChange}
              />
            }
            rowAccent={(row) => {
              const value = Number(row.net_surplus ?? 0);
              if (value > 0) return "bg-emerald-500";
              if (value < 0) return "bg-rose-500";
              return "bg-slate-300";
            }}
            emptyState={
              <EmptyState
                title={text.monthlyEuer}
                description={text.noCashMovement.replace("{year}", accountingYear)}
              />
            }
          />
        </section>
      ) : null}
    </>
  );
}
