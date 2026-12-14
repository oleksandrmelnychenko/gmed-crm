import { useMemo } from "react";
import { BellRing, CircleDollarSign, ExternalLink, PencilLine } from "lucide-react";

import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { Badge } from "@/components/ui/badge";
import { SectionHeading } from "@/components/ui/section-heading";
import { StatusChip } from "@/components/ui/status-chip";
import { EmptyCell, TabLoader } from "@/components/ui-shell";
import { appDateKey, appDateKeyOf } from "@/lib/app-time-zone";
import type { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import type { InvoiceItem } from "../../../model/detail-tab-types";
import { patientInvoiceAmounts } from "../../../model/patient-invoice-amounts";

import {
  invoiceAccentClass,
  type DateFormatter,
  type DateTimeFormatter,
  type MoneyFormatter,
  type StatusLabelFn,
} from "./helpers";
import { RowActionsMenu } from "./row-menus";

function isPatientInvoiceOverdue(
  invoice: InvoiceItem,
  moneyValueNumber: (value?: string | null) => number,
  todayKey: string,
) {
  return (
    invoice.status === "overdue" ||
    (invoice.status !== "draft" &&
      invoice.status !== "cancelled" &&
      Boolean(appDateKeyOf(invoice.due_date)) &&
      moneyValueNumber(invoice.balance_due) > 0 &&
      appDateKeyOf(invoice.due_date) < todayKey)
  );
}

export function InvoicesTableSection({
  tabLoading,
  filteredInvoices,
  commonNotSet,
  canManageInvoices,
  statusColors,
  statusLabel,
  formatDate,
  formatDateTime,
  formatMoney,
  moneyValueNumber,
  invoiceTypeLabel,
  t,
  onOpenInvoice,
  onManageInvoice,
}: {
  tabLoading: boolean;
  filteredInvoices: InvoiceItem[];
  commonNotSet: string;
  canManageInvoices: boolean;
  statusColors: Record<string, string>;
  statusLabel: StatusLabelFn;
  formatDate: DateFormatter;
  formatDateTime: DateTimeFormatter;
  formatMoney: MoneyFormatter;
  moneyValueNumber: (value?: string | null) => number;
  invoiceTypeLabel: (value: string) => string;
  t: ReturnType<typeof useLang>["t"];
  onOpenInvoice: (invoiceId: string) => void;
  onManageInvoice: (invoice: InvoiceItem) => void;
}) {
  const todayKey = appDateKey();

  const invoiceColumns = useMemo<ColumnDef<InvoiceItem>[]>(
    () => [
      {
        id: "invoice_number",
        label: t.invoices_number,
        accessor: (invoice) => invoice.invoice_number || t.revenue_invoices_draft_number,
        sortable: true,
        searchable: true,
        required: true,
        width: 200,
        render: (invoice) =>
          invoice.invoice_number ? (
            <span className="inline-flex max-w-full truncate rounded-md border border-sky-200 bg-sky-50 px-1.5 py-0.5 font-mono text-[11px] font-medium text-sky-700">
              {invoice.invoice_number}
            </span>
          ) : (
            <StatusChip className="w-fit">
              <PencilLine aria-hidden="true" className="size-3" />
              {t.revenue_invoices_draft_number}
            </StatusChip>
          ),
      },
      {
        id: "invoice_type",
        label: t.invoices_type,
        accessor: (invoice) => invoiceTypeLabel(invoice.invoice_type),
        sortable: true,
        width: 150,
        render: (invoice) => (
          <Badge variant="outline" className="rounded-full font-mono text-[10px]">
            {invoiceTypeLabel(invoice.invoice_type)}
          </Badge>
        ),
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (invoice) => statusLabel(invoice.display_status ?? invoice.status),
        sortable: true,
        width: 150,
        render: (invoice) => (
          <Badge
            variant="outline"
            className={cn(
              "rounded-full font-mono text-[10px]",
              statusColors[invoice.display_status ?? invoice.status] ?? "",
            )}
          >
            {statusLabel(invoice.display_status ?? invoice.status)}
          </Badge>
        ),
      },
      {
        id: "issued_at",
        label: t.invoices_issued,
        accessor: (invoice) => invoice.issued_at,
        sortable: true,
        filterType: "date",
        width: 170,
        render: (invoice) => (
          <span className="font-mono text-xs tabular-nums text-foreground">
            {formatDateTime(invoice.issued_at)}
          </span>
        ),
      },
      {
        id: "due_date",
        label: t.patient_invoices_due,
        accessor: (invoice) => invoice.due_date ?? "",
        sortable: true,
        filterType: "date",
        width: 130,
        render: (invoice) => (
          <span
            className={cn(
              "font-mono text-xs tabular-nums",
              isPatientInvoiceOverdue(invoice, moneyValueNumber, todayKey)
                ? "font-medium text-rose-600"
                : "text-foreground",
            )}
          >
            {formatDate(invoice.due_date, commonNotSet)}
          </span>
        ),
      },
      {
        id: "order",
        label: t.patient_invoices_order,
        accessor: (invoice) => invoice.order_number ?? invoice.quote_number ?? "",
        searchable: true,
        width: 170,
        render: (invoice) => (
          <span className="truncate font-mono text-xs text-muted-foreground">
            {invoice.order_number ?? invoice.quote_number ?? commonNotSet}
          </span>
        ),
      },
      {
        id: "total_gross",
        label: t.patient_invoices_total,
        accessor: (invoice) => patientInvoiceAmounts(invoice).total,
        sortable: true,
        filterType: "number",
        width: 150,
        render: (invoice) => {
          const amounts = patientInvoiceAmounts(invoice);
          const currency = invoice.currency ?? undefined;
          return (
            <span className="block text-right font-mono text-xs font-medium tabular-nums text-foreground">
              {formatMoney(String(amounts.total), currency)}
              {amounts.credited > 0 ? (
                <span className="block font-sans text-[11px] font-normal text-muted-foreground">
                  {t.finance_invoice_after_credit_notes
                    .replace("{issued}", formatMoney(String(amounts.issuedTotal), currency))
                    .replace("{credited}", formatMoney(String(amounts.credited), currency))}
                </span>
              ) : null}
            </span>
          );
        },
      },
      {
        id: "paid_amount",
        label: t.finance_invoice_settled_column,
        accessor: (invoice) => patientInvoiceAmounts(invoice).settled,
        sortable: true,
        filterType: "number",
        width: 150,
        render: (invoice) => {
          const amounts = patientInvoiceAmounts(invoice);
          const currency = invoice.currency ?? undefined;
          return (
            <span className="block text-right font-mono text-xs tabular-nums text-foreground">
              {formatMoney(String(amounts.settled), currency)}
              {amounts.prepayment > 0 ? (
                <span className="block font-sans text-[11px] text-muted-foreground">
                  {t.finance_invoice_prepayment_part.replace(
                    "{amount}",
                    formatMoney(String(amounts.prepayment), currency),
                  )}
                </span>
              ) : null}
            </span>
          );
        },
      },
      {
        id: "balance_due",
        label: t.invoices_workspace_balance,
        accessor: (invoice) => patientInvoiceAmounts(invoice).balance,
        sortable: true,
        filterType: "number",
        width: 140,
        render: (invoice) => {
          const amounts = patientInvoiceAmounts(invoice);
          const currency = invoice.currency ?? undefined;
          return (
            <span
              className={cn(
                "block text-right font-mono text-xs font-semibold tabular-nums",
                amounts.balance > 0
                  ? invoice.status === "overdue"
                    ? "text-rose-600"
                    : "text-amber-700"
                  : "text-foreground",
              )}
            >
              {formatMoney(String(amounts.balance), currency)}
              {amounts.credit > 0 ? (
                <span className="block font-sans text-[11px] font-normal text-amber-700">
                  {t.finance_invoice_overpaid.replace(
                    "{amount}",
                    formatMoney(String(amounts.credit), currency),
                  )}
                </span>
              ) : null}
            </span>
          );
        },
      },
      {
        id: "patient_view",
        label: t.patient_invoices_patient_view,
        accessor: (invoice) =>
          invoice.portal_visibility?.visible_to_patient
            ? invoice.portal_visibility.amounts_visible_to_patient
              ? t.patient_invoices_amounts_visible
              : t.patient_invoices_amounts_hidden
            : t.patient_invoices_hidden,
        sortable: true,
        width: 170,
        render: (invoice) => {
          const visible = invoice.portal_visibility?.visible_to_patient;
          const amountsVisible = invoice.portal_visibility?.amounts_visible_to_patient;
          return (
            <Badge
              variant="outline"
              className={cn(
                "rounded-full font-mono text-[10px]",
                visible
                  ? amountsVisible
                    ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                    : "border-amber-200 bg-amber-50 text-amber-700"
                  : "border-border bg-muted/40 text-muted-foreground",
              )}
            >
              {visible
                ? amountsVisible
                  ? t.patient_invoices_amounts_visible
                  : t.patient_invoices_amounts_hidden
                : t.patient_invoices_hidden}
            </Badge>
          );
        },
      },
    ],
    [commonNotSet, formatDate, formatDateTime, formatMoney, invoiceTypeLabel, moneyValueNumber, statusColors, statusLabel, t, todayKey],
  );

  if (tabLoading) {
    return <TabLoader />;
  }

  return (
    <DataTableSurface
      rows={filteredInvoices}
      columns={invoiceColumns}
      rowId={(invoice) => invoice.id}
      dictionary={t as unknown as Record<string, string>}
      emptyState={<EmptyCell>{t.patient_invoices_no_invoices}</EmptyCell>}
      onRowClick={(invoice) => onOpenInvoice(invoice.id)}
      rowAccent={(invoice) => invoiceAccentClass(invoice.display_status ?? invoice.status)}
      toolbarStart={
        <>
          <span className="flex shrink-0 items-center gap-2 self-center text-[13px] font-semibold tracking-tight text-foreground">
            <SectionHeading icon={BellRing}>{t.patient_invoices_payment_followup}</SectionHeading>
          </span>
          <span aria-hidden className="mx-1 h-4 w-px shrink-0 self-center bg-border" />
        </>
      }
      rowActions={(invoice) => (
        <RowActionsMenu
          label={t.table_actions}
          items={[
            {
              key: "open",
              label: t.patient_invoices_open,
              icon: <ExternalLink className="size-3.5" />,
              onSelect: () => onOpenInvoice(invoice.id),
            },
            ...(canManageInvoices
              ? [
                  {
                    key: "billing",
                    label: t.patient_invoices_manage_billing,
                    icon: <CircleDollarSign className="size-3.5" />,
                    onSelect: () => onManageInvoice(invoice),
                  },
                ]
              : []),
          ]}
        />
      )}
      rowActionsWidth={44}
      pagination={{ resetKey: filteredInvoices.map((invoice) => invoice.id).join(":") }}
    />
  );
}
