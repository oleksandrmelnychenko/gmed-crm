import { useMemo } from "react";
import { BookOpen } from "lucide-react";

import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { Badge } from "@/components/ui/badge";
import { SectionHeading } from "@/components/ui/section-heading";
import { EmptyCell } from "@/components/ui-shell";
import type { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { localizeFinancialDescription } from "../../../model/account-statement-labels";
import type { PatientFinancialLedgerEntry } from "../../../model/detail-tab-types";
import { usePortalLabels } from "../../../model/portal-shared";

import {
  ledgerCategoryChipClass,
  moneyNumeric,
  type DateFormatter,
  type MoneyFormatter,
} from "./helpers";

export function AccountingLedgerSection({
  tabLoading,
  ledgerEntries,
  commonNotSet,
  lang,
  t,
  formatDate,
  formatMoney,
}: {
  tabLoading: boolean;
  ledgerEntries: PatientFinancialLedgerEntry[];
  commonNotSet: string;
  lang: string;
  t: ReturnType<typeof useLang>["t"];
  formatDate: DateFormatter;
  formatMoney: MoneyFormatter;
}) {
  const {
    patientInvoiceLedgerCategoryLabel,
    patientInvoiceLedgerDirectionLabel,
  } = usePortalLabels();

  const ledgerLabels = useMemo(
    () => ({
      documents: lang === "de" ? "Belege" : "Документы",
      isIncome: (direction: string) =>
        direction === "revenue" || direction === "income",
    }),
    [lang],
  );

  const ledgerColumns = useMemo<ColumnDef<PatientFinancialLedgerEntry>[]>(
    () => [
      {
        id: "entry_date",
        label: t.appointments_date,
        accessor: (entry) => entry.entry_date,
        sortable: true,
        filterType: "date",
        required: true,
        width: 120,
        render: (entry) => (
          <span className="font-mono text-xs tabular-nums text-foreground">
            {formatDate(entry.entry_date)}
          </span>
        ),
      },
      {
        id: "direction",
        label: t.appointments_type,
        accessor: (entry) => patientInvoiceLedgerDirectionLabel(entry.direction),
        sortable: true,
        filterType: "enum",
        filterOptions: [
          ...new Set(
            ledgerEntries.map((entry) => patientInvoiceLedgerDirectionLabel(entry.direction)),
          ),
        ].map((label) => ({ value: label, label })),
        width: 130,
        render: (entry) => (
          <Badge
            variant="outline"
            className={cn(
              "rounded-full text-[10px]",
              ledgerLabels.isIncome(entry.direction)
                ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                : "border-rose-200 bg-rose-50 text-rose-700",
            )}
          >
            {patientInvoiceLedgerDirectionLabel(entry.direction)}
          </Badge>
        ),
      },
      {
        id: "category",
        label: t.services_category,
        accessor: (entry) => patientInvoiceLedgerCategoryLabel(entry.category),
        sortable: true,
        filterType: "enum",
        filterOptions: [
          ...new Set(
            ledgerEntries.map((entry) => patientInvoiceLedgerCategoryLabel(entry.category)),
          ),
        ].map((label) => ({ value: label, label })),
        width: 160,
        render: (entry) => (
          <Badge
            variant="outline"
            className={cn(
              "rounded-full font-mono text-[10px]",
              ledgerCategoryChipClass(entry.category),
            )}
          >
            {patientInvoiceLedgerCategoryLabel(entry.category)}
          </Badge>
        ),
      },
      {
        id: "description",
        label: t.contracts_notes,
        accessor: (entry) => localizeFinancialDescription(entry.description, lang),
        filterType: "text",
        width: 300,
        render: (entry) => (
          <span
            className="block truncate text-xs text-foreground"
            title={localizeFinancialDescription(entry.description, lang)}
          >
            {localizeFinancialDescription(entry.description, lang)}
          </span>
        ),
      },
      {
        id: "documents",
        label: ledgerLabels.documents,
        accessor: (entry) =>
          [entry.order_number, entry.invoice_number, entry.external_invoice_number]
            .filter(Boolean)
            .join(" / "),
        filterType: "text",
        width: 220,
        render: (entry) => {
          const value = [entry.order_number, entry.invoice_number, entry.external_invoice_number]
            .filter(Boolean)
            .join(" / ");
          return value ? (
            <span className="block truncate font-mono text-xs text-foreground" title={value}>
              {value}
            </span>
          ) : (
            <span className="text-xs text-muted-foreground">{commonNotSet}</span>
          );
        },
      },
      {
        id: "amount",
        label: t.invoices_amount,
        accessor: (entry) =>
          (ledgerLabels.isIncome(entry.direction) ? 1 : -1) * Number(entry.amount_gross || 0),
        sortable: true,
        filterType: "number",
        width: 150,
        render: (entry) => {
          const signed =
            (ledgerLabels.isIncome(entry.direction) ? 1 : -1) * moneyNumeric(entry.amount_gross);
          return (
            <span
              className={cn(
                "block text-right font-mono text-xs font-medium tabular-nums",
                signed >= 0 ? "text-emerald-700" : "text-rose-700",
              )}
            >
              {signed >= 0 ? "+" : "−"}
              {formatMoney(String(Math.abs(signed)), entry.currency)}
            </span>
          );
        },
      },
    ],
    [
      commonNotSet,
      formatDate,
      formatMoney,
      lang,
      ledgerEntries,
      ledgerLabels,
      patientInvoiceLedgerCategoryLabel,
      patientInvoiceLedgerDirectionLabel,
      t,
    ],
  );

  if (tabLoading || ledgerEntries.length === 0) {
    return null;
  }

  return (
    <details className="mt-3 overflow-hidden rounded-xl border border-border/70 bg-card">
      <summary className="flex cursor-pointer list-none items-center justify-between gap-2 px-4 py-3 text-xs font-semibold text-foreground hover:bg-muted/30 [&::-webkit-details-marker]:hidden">
        <SectionHeading icon={BookOpen}>
          {t.patient_invoices_accounting_ledger} ({ledgerEntries.length})
        </SectionHeading>
      </summary>
      <div className="border-t border-border/60 p-3">
        <DataTableSurface
          rows={ledgerEntries}
          columns={ledgerColumns}
          rowId={(entry) => entry.id}
          dictionary={t as unknown as Record<string, string>}
          emptyState={<EmptyCell>{t.patient_invoices_no_ledger_entries}</EmptyCell>}
          pagination={{ resetKey: ledgerEntries.map((entry) => entry.id).join(":") }}
        />
      </div>
    </details>
  );
}
