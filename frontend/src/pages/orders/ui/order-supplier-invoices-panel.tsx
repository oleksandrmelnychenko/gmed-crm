import { useState, type ReactNode } from "react";
import {
  Ban,
  CheckCircle2,
  ChevronDown,
  ClipboardList,
  FileText,
  Inbox,
  LoaderCircle,
  Plus,
  ReceiptText,
} from "lucide-react";

import { StaffLink } from "@/components/staff-link";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { SectionHeading } from "@/components/ui/section-heading";
import { StatusChip, type StatusChipTone } from "@/components/ui/status-chip";
import { selectClass as shellSelectClassName, tokens } from "@/components/ui-shell";
import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { DocumentSignatureAction } from "@/pages/documents/ui/document-signature-action";

import { statusClassName } from "../appearance/status-appearance";
import {
  externalInvoiceStatusTransitions,
  numberFromUnknown,
  supplierInvoiceServiceOptions,
  supplierInvoiceServiceRequired,
} from "../model/order-model";
import type {
  ExternalInvoice,
  ExternalInvoicePaidBy,
  ExternalInvoiceStatus,
  Leistung,
} from "../model/types";

const PRIMARY_ACTION_CLASS =
  "h-auto min-h-8 max-w-full whitespace-normal rounded-md bg-emerald-600 px-2.5 py-1 text-left text-xs text-white hover:bg-emerald-700 pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0 lg:pointer-fine:py-0 dark:bg-emerald-600 dark:hover:bg-emerald-500";

export type SupplierInvoiceMetrics = {
  total: number;
  overdue: number;
  paid: number;
  gross: number;
  receivable: number;
  allocated: number;
  liability: number;
};

/**
 * Count, paid count and gross of the tab's summary without cancelled
 * invoices: a cancelled one stays listed, struck through, and counts nowhere
 * (QA T3-16: «Всего» and «Оплачено 0 / 2» included it).
 */
export function activeSupplierInvoiceTotals(invoices: readonly { status: string; amount_gross?: unknown }[]) {
  const active = invoices.filter((invoice) => invoice.status !== "cancelled");
  return {
    total: active.length,
    paid: active.filter((invoice) => invoice.status === "paid").length,
    gross: active.reduce((sum, invoice) => sum + (numberFromUnknown(invoice.amount_gross) ?? 0), 0),
  };
}

export type SupplierInvoicesPanelLabels = {
  sectionTitle: string;
  createTitle: string;
  emptyTitle: string;
  emptyDescription: string;
  openLinkedDocument: string;
  providerFallback: string;
  net: string;
  vat: string;
  invoiceDate: string;
  dueDate: string;
  received: string;
  paid: string;
  markApproved: string;
  cancel: string;
};

/**
 * Strips repeated Kostenübernahme / outlay boilerplate when the linked order
 * line only echoes the provider name already shown beside it.
 */
export function distinctLinkedServiceLabel(
  serviceDescription: string | null | undefined,
  providerName: string | null | undefined,
): string | null {
  const cleanService = serviceDescription?.trim();
  if (!cleanService) return null;
  const cleanProvider = providerName?.trim().toLowerCase();
  if (!cleanProvider) return cleanService;
  const normalizedService = cleanService
    .replace(/^(?:kostenübernahme|возмещение расходов)\s*[:–—-]?\s*/i, "")
    .trim()
    .toLowerCase();
  if (
    normalizedService === cleanProvider ||
    normalizedService.startsWith(cleanProvider) ||
    cleanProvider.startsWith(normalizedService)
  ) {
    return null;
  }
  return cleanService;
}

/**
 * Payment badge only when it adds new information beyond the invoice status
 * (unpaid invoices under review/expected/approved do not repeat "Не оплачено").
 */
export function supplierInvoicePayerChip(
  invoice: Pick<ExternalInvoice, "paid_by" | "provider_settlement_status">,
  lang: Lang,
): { label: string; tone: StatusChipTone } | null {
  const de = lang === "de";
  if (invoice.provider_settlement_status === "partial") {
    return {
      label: de ? "Teilweise von GMED bezahlt" : "Частично оплачено GMED",
      tone: "info",
    };
  }
  if (invoice.paid_by === "agency") {
    return {
      label: de ? "Bezahlt: GMED" : "Плательщик: GMED",
      tone: "neutral",
    };
  }
  if (invoice.paid_by === "patient") {
    return {
      label: de ? "Bezahlt: Patient" : "Плательщик: пациент",
      tone: "neutral",
    };
  }
  return null;
}

/**
 * One contextual figure under the gross amount: open allocation, open partner
 * liability, payment day, or VAT breakdown when VAT is non-zero.
 */
export function supplierInvoiceSubAmount(
  invoice: Pick<
    ExternalInvoice,
    | "status"
    | "currency"
    | "amount_vat"
    | "remaining_receivable_gross"
    | "provider_liability_gross"
    | "paid_at"
  >,
  lang: Lang,
  formatMoney: (value: unknown, currency?: string) => string,
  formatDateOnlyLabel: (value: string | null | undefined) => string,
): { text: string; tone: "muted" | "warning" } | null {
  const de = lang === "de";
  const remainingReceivable = numberFromUnknown(invoice.remaining_receivable_gross) ?? 0;
  const providerLiability = numberFromUnknown(invoice.provider_liability_gross) ?? 0;
  const amountVat = numberFromUnknown(invoice.amount_vat) ?? 0;

  if (invoice.status !== "cancelled" && remainingReceivable > 0) {
    return {
      text: `${de ? "Zuzuordnen" : "К распределению"}: ${formatMoney(remainingReceivable, invoice.currency)}`,
      tone: "warning",
    };
  }
  if (invoice.status !== "cancelled" && providerLiability > 0) {
    return {
      text: `${de ? "Offen an Partner" : "К выплате"}: ${formatMoney(providerLiability, invoice.currency)}`,
      tone: "warning",
    };
  }
  if (invoice.paid_at) {
    return {
      text: `${de ? "Bezahlt" : "Оплачен"} ${formatDateOnlyLabel(invoice.paid_at)}`,
      tone: "muted",
    };
  }
  if (amountVat > 0) {
    return {
      text: `${de ? "inkl. MwSt" : "вкл. НДС"} ${formatMoney(amountVat, invoice.currency)}`,
      tone: "muted",
    };
  }
  return null;
}

function SummaryFigure({
  label,
  value,
  tone = "default",
}: {
  label: string;
  value: string;
  tone?: "default" | "success" | "warning" | "error";
}) {
  return (
    <dl className="shrink-0">
      <dt className="text-[11px] font-medium leading-4 text-muted-foreground">{label}</dt>
      <dd
        className={cn(
          "font-mono text-sm font-semibold leading-snug tabular-nums",
          tone === "success" && "text-emerald-700 dark:text-emerald-300",
          tone === "warning" && "text-amber-700 dark:text-amber-300",
          tone === "error" && "text-destructive",
          tone === "default" && "text-foreground",
        )}
      >
        {value}
      </dd>
    </dl>
  );
}

function DetailFact({
  label,
  value,
  mono = false,
}: {
  label: string;
  value: ReactNode;
  mono?: boolean;
}) {
  return (
    <div className="min-w-0">
      <div className="break-words text-[11px] leading-4 text-muted-foreground">{label}</div>
      <div
        className={cn(
          "mt-0.5 min-w-0 break-words text-xs font-medium leading-snug text-foreground",
          mono && "font-mono tabular-nums",
        )}
      >
        {value}
      </div>
    </div>
  );
}

function providerTaxonomyText(
  invoice: Pick<
    ExternalInvoice,
    | "provider_taxonomy_node_code"
    | "provider_taxonomy_node_name_de"
    | "provider_taxonomy_node_name_ru"
  >,
  lang: Lang,
): string {
  if (lang === "ru") {
    return (
      invoice.provider_taxonomy_node_name_ru ||
      invoice.provider_taxonomy_node_name_de ||
      invoice.provider_taxonomy_node_code ||
      ""
    );
  }
  return (
    invoice.provider_taxonomy_node_name_de ||
    invoice.provider_taxonomy_node_name_ru ||
    invoice.provider_taxonomy_node_code ||
    ""
  );
}

export type OrderSupplierInvoicesPanelProps = {
  orderId: string;
  currency: string;
  invoices: ExternalInvoice[];
  leistungen: Leistung[];
  metrics: SupplierInvoiceMetrics;
  lang: Lang;
  canManage: boolean;
  canDecidePayment: boolean;
  detailRequiresPatient: boolean;
  updatingId: string | null;
  labels: SupplierInvoicesPanelLabels;
  externalInvoiceStatusLabel: (status: string) => string;
  normalizeLeistungDescription: (description: string) => string;
  formatMoney: (value: unknown, currency?: string) => string;
  formatDateLabel: (value: string | null | undefined) => string;
  formatDateTimeLabel: (value: string | null | undefined) => string;
  formatDateOnlyLabel: (value: string | null | undefined) => string;
  onCreateClick: () => void;
  onOpenDocument: (documentId: string) => void;
  onServiceChange: (invoiceId: string, orderLeistungId: string) => void;
  onOpenAllocation: (invoiceId: string) => void;
  onMarkDelivered: (invoiceId: string) => void;
  onUpdateStatus: (
    invoiceId: string,
    status: ExternalInvoiceStatus,
    paidBy?: ExternalInvoicePaidBy,
  ) => void;
  onPayViaCompanyBalance: (invoiceId: string) => void;
};

/**
 * Clinic & partner incoming invoices section on the Order detail page.
 * Follows the Leads Wizard progressive-disclosure grammar:
 * - Single card header with compact non-zero figures (no 7-box metric grid).
 * - Divided scannable rows with chevron + icon + aligned sub-lines.
 * - No repeated provider/service/boilerplate text or zero-value strips.
 * - Green primary next-step action, quiet red ghost cancel, expandable `.t-acc` details.
 */
export function OrderSupplierInvoicesPanel({
  orderId,
  currency,
  invoices,
  leistungen,
  metrics,
  lang,
  canManage,
  canDecidePayment,
  detailRequiresPatient,
  updatingId,
  labels,
  externalInvoiceStatusLabel,
  normalizeLeistungDescription,
  formatMoney,
  formatDateLabel,
  formatDateTimeLabel,
  formatDateOnlyLabel,
  onCreateClick,
  onOpenDocument,
  onServiceChange,
  onOpenAllocation,
  onMarkDelivered,
  onUpdateStatus,
  onPayViaCompanyBalance,
}: OrderSupplierInvoicesPanelProps) {
  const de = lang === "de";
  const [expandedIds, setExpandedIds] = useState<Record<string, boolean>>({});
  const [cancelTarget, setCancelTarget] = useState<ExternalInvoice | null>(null);
  const serviceRequired = supplierInvoiceServiceRequired(leistungen);
  const totals = activeSupplierInvoiceTotals(invoices);

  const toggleExpanded = (invoiceId: string) => {
    setExpandedIds((current) => ({ ...current, [invoiceId]: !current[invoiceId] }));
  };

  return (
    <section
      data-testid="order-supplier-invoices-panel"
      className="min-w-0 overflow-hidden rounded-xl border border-border/70 bg-card"
    >
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/60 px-4 py-3">
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <h2 className={tokens.text.sectionTitle}>
            <SectionHeading icon={Inbox}>{labels.sectionTitle}</SectionHeading>
          </h2>
          {totals.total > 0 ? (
            <StatusChip
              tone={
                metrics.overdue > 0
                  ? "error"
                  : totals.paid === totals.total
                    ? "success"
                    : "neutral"
              }
              className="py-0 text-[11px] leading-5 tabular-nums"
            >
              {totals.total}
            </StatusChip>
          ) : null}
          {metrics.overdue > 0 ? (
            <StatusChip tone="error" className="py-0 text-[11px] leading-5 tabular-nums">
              {de ? `Überfällig: ${metrics.overdue}` : `Просрочено: ${metrics.overdue}`}
            </StatusChip>
          ) : null}
        </div>
        {canManage && !detailRequiresPatient ? (
          <Button
            type="button"
            size="sm"
            className="h-8 rounded-lg px-3"
            onClick={onCreateClick}
          >
            <Plus className="size-4" />
            {labels.createTitle}
          </Button>
        ) : null}
      </div>

      {invoices.length > 0 ? (
        <div
          data-testid="order-supplier-invoices-summary"
          className="flex flex-wrap items-center gap-x-6 gap-y-2 border-b border-border/60 bg-muted/20 px-4 py-2.5"
        >
          <SummaryFigure
            label={de ? "Gesamt" : "Всего"}
            value={formatMoney(totals.gross, currency)}
          />
          <SummaryFigure
            label={de ? "Bezahlt" : "Оплачено"}
            value={`${totals.paid} / ${totals.total}`}
            tone={totals.total > 0 && totals.paid === totals.total ? "success" : "default"}
          />
          {metrics.liability > 0 ? (
            <SummaryFigure
              label={de ? "Offen an Partner" : "К выплате партнёру"}
              value={formatMoney(metrics.liability, currency)}
              tone="warning"
            />
          ) : null}
          {metrics.receivable > 0 ? (
            <SummaryFigure
              label={de ? "Nicht zugeordnet" : "Не распределено"}
              value={formatMoney(metrics.receivable, currency)}
              tone="warning"
            />
          ) : null}
          {metrics.allocated > 0 ? (
            <SummaryFigure
              label={de ? "Zugeordnet" : "Распределено"}
              value={formatMoney(metrics.allocated, currency)}
            />
          ) : null}
        </div>
      ) : null}

      {invoices.length === 0 ? (
        <div className="p-4">
          <div className={cn("flex flex-wrap items-center gap-3 rounded-lg p-3", tokens.surface.dashed)}>
            <ClipboardList className="size-5 shrink-0 text-muted-foreground" aria-hidden="true" />
            <div className="min-w-0 flex-1 basis-48">
              <h3 className="text-[13px] font-semibold leading-5 text-foreground">
                {detailRequiresPatient
                  ? de
                    ? "Patient wurde noch nicht angelegt"
                    : "Пациент ещё не создан"
                  : labels.emptyTitle}
              </h3>
              <p className="mt-0.5 text-[13px] leading-5 text-muted-foreground">
                {detailRequiresPatient
                  ? de
                    ? "Externe Rechnungen können nach der Konvertierung des Leads erfasst werden."
                    : "Внешние счета можно добавлять после конвертации лида."
                  : labels.emptyDescription}
              </p>
            </div>
          </div>
        </div>
      ) : (
        <div className="divide-y divide-border/60">
          {invoices.map((invoice) => {
            const expanded = Boolean(expandedIds[invoice.id]);
            const invoiceUpdating = updatingId === invoice.id;
            const taxonomyLabel = providerTaxonomyText(invoice, lang);
            const linkedService = leistungen.find(
              (leistung) => leistung.id === invoice.order_leistung_id,
            );
            const normalizedLinkedService = linkedService
              ? normalizeLeistungDescription(linkedService.description)
              : null;
            const distinctService = distinctLinkedServiceLabel(
              normalizedLinkedService,
              invoice.provider_name,
            );
            const payerChip = supplierInvoicePayerChip(invoice, lang);
            const subAmount = supplierInvoiceSubAmount(
              invoice,
              lang,
              formatMoney,
              formatDateOnlyLabel,
            );

            const transitions = canManage
              ? externalInvoiceStatusTransitions(invoice.status, canDecidePayment)
              : [];
            const positiveTransitions = transitions.filter((status) => status !== "cancelled");
            // A basket Kostenübernahme and its supplier invoice leave together, in the basket.
            const basketOutlay = Boolean(
              linkedService?.basket_item &&
                linkedService.is_cost_passthrough &&
                linkedService.status !== "cancelled",
            );
            const canCancel = transitions.includes("cancelled") && !basketOutlay;
            const showAllocationButton =
              canManage &&
              ((numberFromUnknown(invoice.patient_receivable_gross) ?? 0) > 0 ||
                (numberFromUnknown(invoice.allocated_receivable_gross) ?? 0) > 0);
            const showDeliverButton =
              canManage && !invoice.service_delivered && invoice.status !== "cancelled";
            // Keep service linking one click away when no service is linked yet;
            // already-linked invoices keep the combobox cleanly inside Details.
            const showInlineServiceSelect =
              canManage && !invoice.order_leistung_id && invoice.status !== "cancelled";
            const showActionRow =
              positiveTransitions.length > 0 ||
              canCancel ||
              showAllocationButton ||
              showDeliverButton ||
              showInlineServiceSelect;

            const serviceOptions = supplierInvoiceServiceOptions(
              leistungen,
              invoice.order_leistung_id,
            );
            const providerNode = invoice.provider_id ? (
              <StaffLink
                to={`/providers/${invoice.provider_id}?return_to=/orders/${orderId}`}
                className="min-w-0 max-w-full break-words font-medium text-sky-700 hover:text-sky-800 hover:underline dark:text-sky-400"
              >
                {invoice.provider_name || labels.providerFallback}
              </StaffLink>
            ) : invoice.provider_name ? (
              <span className="min-w-0 break-words font-medium text-foreground/80">
                {invoice.provider_name}
              </span>
            ) : null;

            const metaParts: ReactNode[] = [];
            if (providerNode) metaParts.push(providerNode);
            if (taxonomyLabel) metaParts.push(<span key="tax">{taxonomyLabel}</span>);
            if (distinctService) {
              metaParts.push(
                <span key="svc" className="min-w-0 break-words">
                  {distinctService}
                </span>,
              );
            }
            if (invoice.invoice_date) {
              metaParts.push(
                <span key="inv-date" className="tabular-nums">
                  {formatDateLabel(invoice.invoice_date)}
                </span>,
              );
            }
            if (invoice.due_date) {
              metaParts.push(
                <span
                  key="due-date"
                  className={cn(
                    "tabular-nums",
                    invoice.status === "overdue" && "font-medium text-destructive",
                  )}
                >
                  {de ? "Fällig" : "до"} {formatDateLabel(invoice.due_date)}
                </span>,
              );
            }

            const renderServiceCombobox = (className: string) => (
              <NativeComboboxSelect
                value={invoice.order_leistung_id ?? ""}
                onChange={(event) => onServiceChange(invoice.id, event.target.value)}
                className={cn(shellSelectClassName, className)}
                disabled={invoiceUpdating || basketOutlay}
                aria-label={de ? "Zugeordnete Leistung" : "Связанная услуга"}
              >
                {serviceRequired ? (
                  <option value="" disabled>
                    {de ? "Leistung wählen" : "Выберите услугу"}
                  </option>
                ) : (
                  <option value="">
                    {de ? "Keine Leistung zugeordnet" : "Услуга не привязана"}
                  </option>
                )}
                {serviceOptions.map((leistung) => (
                  <option key={leistung.id} value={leistung.id}>
                    {normalizeLeistungDescription(leistung.description)}
                  </option>
                ))}
              </NativeComboboxSelect>
            );

            return (
              <div
                key={invoice.id}
                data-testid="external-invoice-row"
                data-open={String(expanded)}
                className={cn(
                  "t-acc px-4 py-3 transition-colors hover:bg-muted/15",
                  invoice.status === "cancelled" && "opacity-75",
                )}
              >
                <div className="flex flex-col gap-2 sm:flex-row sm:items-start sm:justify-between">
                  {/* Sub-lines start cleanly under the invoice number on sm+: chevron (3.5) + icon (4) + 2 gaps (1.5) = 2.625rem */}
                  <div className="min-w-0 flex-1 space-y-1 pl-3 sm:pl-[2.625rem]">
                    <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
                      <h3 className="m-0 -ml-3 min-w-0 sm:-ml-[2.625rem]">
                        <button
                          type="button"
                          className="t-acc-head inline-flex min-w-0 items-center gap-1.5 rounded-md text-left text-sm font-semibold text-foreground hover:text-[var(--brand)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                          aria-expanded={expanded}
                          onClick={() => toggleExpanded(invoice.id)}
                        >
                          <span className="t-acc-chevron flex size-3.5 shrink-0 items-center justify-center text-muted-foreground">
                            <ChevronDown aria-hidden="true" className="size-3.5" />
                          </span>
                          <ReceiptText
                            aria-hidden="true"
                            className="size-4 shrink-0 text-foreground/80"
                          />
                          <span className="min-w-0 break-words font-mono text-[13.5px] font-semibold leading-snug">
                            {invoice.external_invoice_number}
                          </span>
                        </button>
                      </h3>
                      <Badge
                        variant="outline"
                        className={cn(
                          "rounded-full px-2 py-0 text-[11px] leading-5",
                          statusClassName(invoice.status),
                        )}
                      >
                        {externalInvoiceStatusLabel(invoice.status)}
                      </Badge>
                      {payerChip ? (
                        <StatusChip
                          tone={payerChip.tone}
                          className="py-0 text-[11px] leading-5"
                        >
                          {payerChip.label}
                        </StatusChip>
                      ) : null}
                    </div>

                    {metaParts.length > 0 ? (
                      <div className="flex min-w-0 flex-wrap items-center gap-x-1.5 gap-y-0.5 text-xs leading-5 text-muted-foreground">
                        {metaParts.map((part, partIndex) => (
                          <span key={partIndex} className="inline-flex min-w-0 items-center gap-1.5">
                            {partIndex > 0 ? (
                              <span aria-hidden="true" className="text-border">
                                ·
                              </span>
                            ) : null}
                            {part}
                          </span>
                        ))}
                      </div>
                    ) : null}
                  </div>

                  <div className="flex shrink-0 items-start justify-between gap-3 pl-3 sm:justify-end sm:pl-4">
                    {!showActionRow && invoice.source_document_id ? (
                      <div className="flex items-center gap-1 pt-0.5">
                        <Button
                          type="button"
                          variant="ghost"
                          size="sm"
                          className="h-7 rounded-md px-2 text-xs text-muted-foreground hover:text-foreground"
                          onClick={() => onOpenDocument(invoice.source_document_id!)}
                        >
                          <FileText className="size-3.5" />
                          {de ? "Original öffnen" : "Открыть оригинал"}
                        </Button>
                        <DocumentSignatureAction
                          documentId={invoice.source_document_id}
                          title={invoice.external_invoice_number || labels.openLinkedDocument}
                          iconOnly
                        />
                      </div>
                    ) : null}
                    <div className="text-right tabular-nums">
                      <div
                        className={cn(
                          "font-mono text-sm font-semibold leading-5 text-foreground",
                          invoice.status === "cancelled" && "line-through text-muted-foreground",
                        )}
                      >
                        {formatMoney(invoice.amount_gross, invoice.currency)}
                      </div>
                      {subAmount ? (
                        <div
                          className={cn(
                            "mt-0.5 text-[11px] leading-4",
                            subAmount.tone === "warning"
                              ? "font-medium text-amber-700 dark:text-amber-300"
                              : "text-muted-foreground",
                          )}
                        >
                          {subAmount.text}
                        </div>
                      ) : null}
                    </div>
                  </div>
                </div>

                {showActionRow ? (
                  <div
                    data-testid="external-invoice-actions"
                    className="mt-2.5 flex flex-wrap items-center gap-1.5 pl-3 sm:pl-[2.625rem]"
                  >
                    {positiveTransitions.map((nextStatus) =>
                      nextStatus === "paid" ? (
                        <div key={nextStatus} className="inline-flex max-w-full flex-wrap items-center gap-1.5">
                          <Button
                            type="button"
                            size="sm"
                            className={PRIMARY_ACTION_CLASS}
                            onClick={() => onPayViaCompanyBalance(invoice.id)}
                            disabled={invoiceUpdating}
                          >
                            {invoiceUpdating ? (
                              <LoaderCircle className="size-3.5 shrink-0 animate-spin" />
                            ) : null}
                            {de
                              ? "Zahlung über Unternehmenssaldo erfassen"
                              : "Записать выплату в балансе компании"}
                          </Button>
                          <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            className="h-auto min-h-8 max-w-full whitespace-normal rounded-md px-2.5 py-1 text-left text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0 lg:pointer-fine:py-0"
                            onClick={() => onUpdateStatus(invoice.id, nextStatus, "patient")}
                            disabled={invoiceUpdating}
                          >
                            {de ? "Vom Patienten bezahlt" : "Оплачено пациентом"}
                          </Button>
                        </div>
                      ) : (
                        <Button
                          key={nextStatus}
                          type="button"
                          size="sm"
                          className={PRIMARY_ACTION_CLASS}
                          onClick={() => onUpdateStatus(invoice.id, nextStatus)}
                          disabled={invoiceUpdating}
                        >
                          {invoiceUpdating ? (
                            <LoaderCircle className="size-3.5 shrink-0 animate-spin" />
                          ) : (
                            <CheckCircle2 className="size-3.5 shrink-0" />
                          )}
                          {nextStatus === "received"
                            ? de
                              ? "Als eingegangen markieren"
                              : "Отметить как полученный"
                            : labels.markApproved}
                        </Button>
                      ),
                    )}

                    {showAllocationButton ? (
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        className="h-auto min-h-8 max-w-full whitespace-normal rounded-md px-2.5 py-1 text-left text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0 lg:pointer-fine:py-0"
                        onClick={() => onOpenAllocation(invoice.id)}
                        disabled={invoiceUpdating}
                      >
                        {de ? "Patientenrechnung zuordnen" : "Связать со счётом пациента"}
                      </Button>
                    ) : null}

                    {showDeliverButton ? (
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        className="h-auto min-h-8 max-w-full whitespace-normal rounded-md px-2.5 py-1 text-left text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0 lg:pointer-fine:py-0"
                        onClick={() => onMarkDelivered(invoice.id)}
                        disabled={invoiceUpdating}
                      >
                        {de ? "Leistung als erbracht markieren" : "Отметить услугу оказанной"}
                      </Button>
                    ) : null}

                    {showInlineServiceSelect
                      ? renderServiceCombobox("min-h-9 w-full max-w-full py-0 text-xs pointer-coarse:min-h-11 sm:w-60 lg:pointer-fine:h-7 lg:pointer-fine:min-h-7")
                      : null}

                    {invoice.source_document_id ? (
                      <>
                        <Button
                          type="button"
                          variant="outline"
                          size="sm"
                          className="h-auto min-h-8 max-w-full whitespace-normal rounded-md px-2.5 py-1 text-left text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0 lg:pointer-fine:py-0"
                          onClick={() => onOpenDocument(invoice.source_document_id!)}
                        >
                          <FileText className="size-3.5 shrink-0" />
                          {de ? "Original öffnen" : "Открыть оригинал"}
                        </Button>
                        <DocumentSignatureAction
                          documentId={invoice.source_document_id}
                          title={invoice.external_invoice_number || labels.openLinkedDocument}
                          iconOnly
                        />
                      </>
                    ) : null}

                    {canCancel ? (
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        className="ml-auto min-h-8 rounded-md px-2 text-xs text-destructive hover:bg-destructive/10 hover:text-destructive pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0"
                        onClick={() => setCancelTarget(invoice)}
                        disabled={invoiceUpdating}
                        data-testid="external-invoice-cancel"
                      >
                        <Ban className="size-3.5 shrink-0" />
                        {labels.cancel}
                      </Button>
                    ) : null}
                  </div>
                ) : null}

                <div className="t-acc-panel" aria-hidden={!expanded} inert={!expanded}>
                  <div className="t-acc-panel-inner">
                    <div
                      data-testid="external-invoice-details"
                      className="mt-2.5 ml-0 space-y-3 rounded-lg border border-border/60 bg-muted/20 p-3 sm:ml-[2.625rem]"
                    >
                      <div className="grid grid-cols-2 gap-x-5 gap-y-2 sm:grid-cols-3 lg:grid-cols-4">
                        <DetailFact
                          label={labels.net}
                          value={formatMoney(invoice.amount_net, invoice.currency)}
                          mono
                        />
                        <DetailFact
                          label={labels.vat}
                          value={formatMoney(invoice.amount_vat, invoice.currency)}
                          mono
                        />
                        <DetailFact
                          label={de ? "Forderung Patient" : "Долг пациента"}
                          value={formatMoney(invoice.patient_receivable_gross, invoice.currency)}
                          mono
                        />
                        <DetailFact
                          label={de ? "Zugeordnet" : "Распределено"}
                          value={formatMoney(invoice.allocated_receivable_gross, invoice.currency)}
                          mono
                        />
                        <DetailFact
                          label={de ? "Noch zuzuordnen" : "Осталось распределить"}
                          value={formatMoney(invoice.remaining_receivable_gross, invoice.currency)}
                          mono
                        />
                        <DetailFact
                          label={de ? "Offen an Partner" : "К выплате партнёру"}
                          value={formatMoney(invoice.provider_liability_gross, invoice.currency)}
                          mono
                        />
                        <DetailFact
                          label={de ? "Leistung erbracht" : "Услуга оказана"}
                          value={invoice.service_delivered ? (de ? "Ja" : "Да") : de ? "Nein" : "Нет"}
                        />
                        {invoice.invoice_date ? (
                          <DetailFact
                            label={labels.invoiceDate}
                            value={formatDateLabel(invoice.invoice_date)}
                            mono
                          />
                        ) : null}
                        {invoice.due_date ? (
                          <DetailFact
                            label={labels.dueDate}
                            value={formatDateLabel(invoice.due_date)}
                            mono
                          />
                        ) : null}
                        {invoice.received_at ? (
                          <DetailFact
                            label={labels.received}
                            value={formatDateTimeLabel(invoice.received_at)}
                            mono
                          />
                        ) : null}
                        {invoice.paid_at ? (
                          <DetailFact
                            label={labels.paid}
                            value={formatDateOnlyLabel(invoice.paid_at)}
                            mono
                          />
                        ) : null}
                        {!canManage ? (
                          <DetailFact
                            label={de ? "Zugeordnete Leistung" : "Связанная услуга"}
                            value={
                              normalizedLinkedService ||
                              (de ? "Keine Leistung zugeordnet" : "Услуга не привязана")
                            }
                          />
                        ) : null}
                      </div>

                      {canManage && !showInlineServiceSelect ? (
                        <div className="flex flex-wrap items-center gap-2 border-t border-border/50 pt-2.5">
                          <span className="text-[11px] font-medium text-muted-foreground">
                            {de ? "Zugeordnete Leistung" : "Связанная услуга"}:
                          </span>
                          {renderServiceCombobox("h-7 min-h-7 w-full max-w-md py-0 text-xs")}
                        </div>
                      ) : null}

                      {invoice.notes?.trim() ? (
                        <div className="border-t border-border/50 pt-2 text-xs leading-relaxed text-muted-foreground">
                          <span className="font-medium text-foreground/80">
                            {de ? "Notiz" : "Примечание"}:{" "}
                          </span>
                          <span className="whitespace-pre-wrap break-words">
                            {invoice.notes.trim()}
                          </span>
                        </div>
                      ) : null}
                    </div>
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      )}

      <Dialog
        open={cancelTarget !== null}
        onOpenChange={(open) => (!open ? setCancelTarget(null) : undefined)}
      >
        <DialogContent className="sm:max-w-md" data-testid="external-invoice-cancel-dialog">
          <DialogHeader>
            <DialogTitle>
              <SectionHeading icon={Ban}>
                {de ? "Lieferantenrechnung stornieren?" : "Отменить счёт поставщика?"}
              </SectionHeading>
            </DialogTitle>
          </DialogHeader>
          {cancelTarget ? (
            <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border/60 bg-muted/25 px-3 py-2 text-xs">
              <div className="min-w-0 space-y-0.5">
                <div className="break-words font-mono font-medium text-foreground">
                  {cancelTarget.external_invoice_number}
                </div>
                {cancelTarget.provider_name ? (
                  <div className="break-words text-muted-foreground">
                    {cancelTarget.provider_name}
                  </div>
                ) : null}
              </div>
              <div className="font-mono text-sm font-semibold tabular-nums text-foreground">
                {formatMoney(cancelTarget.amount_gross, cancelTarget.currency)}
              </div>
            </div>
          ) : null}
          <DialogFooter>
            <Button type="button" variant="outline" onClick={() => setCancelTarget(null)}>
              {de ? "Zurück" : "Назад"}
            </Button>
            <Button
              type="button"
              variant="destructive"
              data-testid="external-invoice-cancel-confirm"
              onClick={() => {
                if (!cancelTarget) return;
                const invoiceId = cancelTarget.id;
                setCancelTarget(null);
                onUpdateStatus(invoiceId, "cancelled");
              }}
            >
              <Ban className="size-4" />
              {labels.cancel}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </section>
  );
}
