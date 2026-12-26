import {
  Ban,
  Download,
  Eye,
  LoaderCircle,
  NotebookPen,
  Pencil,
  ReceiptText,
  Send,
  Trash2,
} from "lucide-react";

import { InternalNoteEditor } from "@/components/internal-note-editor";
import { PdfFileIcon } from "@/components/pdf-file-icon";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { SectionHeading } from "@/components/ui/section-heading";
import { Banner as ShellBanner, StatusBadge, tokens } from "@/components/ui-shell";
import { useLang } from "@/lib/i18n";
import { roundCents } from "@/lib/money";
import { cn } from "@/lib/utils";
import { invoiceTypeTone, statusBadgeClass } from "../../appearance/status-appearance";
import { updateInvoiceInternalNote } from "../../data/invoice-api";
import { paymentMethodLabel } from "../../model/document-terms";
import {
  activeDunningBlock,
  canStornoInvoice,
  formatDate,
  formatDateTime,
  invoiceDisplayQuoteNumber,
  invoiceDisplayStatus,
  invoiceIssuedAt,
  invoiceSubjectName,
  invoiceToStatusForm,
  isCounterpartyInvoice,
  isCoveredByPrepaymentOnly,
  isInvoiceReleased,
  recipientEntityTypeLabel,
} from "../../model/invoice-model";
import {
  formatMollieIssueReasons,
  getInvoiceStatusLabel,
  getInvoiceTypeLabel,
  type InvoicesPageText,
} from "../../model/invoices-page-helpers";
import type { InvoiceItem, StatusForm } from "../../model/types";
import { zugferdErrorMessage } from "../../model/zugferd";
import { CounterpartyOrderLink } from "../counterparty-order-link";
import { downloadInvoicePdf, downloadInvoiceZugferdXml } from "../shared/invoice-downloads";
import { SectionCard, SummaryLine } from "../shared/invoices-primitives";

export type InvoiceDetailHeaderOverviewProps = {
  detail: InvoiceItem;
  counterpartyDetail: boolean;
  canCreate: boolean;
  canManage: boolean;
  canViewOrders: boolean;
  invoicePdfPreviewBusy: boolean;
  text: InvoicesPageText;
  locale: string;
  formatMoney: (value: unknown, currency?: string) => string;
  onOpenPdfPreview: (invoice: InvoiceItem) => void;
  onDetailError: (message: string | null) => void;
  onOpenStatusDialog: (form: StatusForm) => void;
  onOpenDraftEditor: () => void;
  onOpenDraftDelete: () => void;
  onDetailUpdated: (updated: InvoiceItem) => void;
  onReload: () => void;
  onInternalNoteDirtyChange: (dirty: boolean) => void;
};

export function InvoiceDetailHeaderOverview({
  detail,
  counterpartyDetail,
  canCreate,
  canManage,
  canViewOrders,
  invoicePdfPreviewBusy,
  text,
  locale,
  formatMoney,
  onOpenPdfPreview,
  onDetailError,
  onOpenStatusDialog,
  onOpenDraftEditor,
  onOpenDraftDelete,
  onDetailUpdated,
  onReload,
  onInternalNoteDirtyChange,
}: InvoiceDetailHeaderOverviewProps) {
  const { t, lang } = useLang();
  const invoiceStatusLabel = (status: string) => getInvoiceStatusLabel(status, t);
  const invoiceTypeLabel = (invoiceType: string) => getInvoiceTypeLabel(invoiceType, t);

  return (
    <>
      <section className="rounded-lg border border-border/70 bg-card">
        <div className="relative overflow-hidden p-4">
          <span
            className={cn(
              "absolute left-0 top-4 h-12 w-1 rounded-r-full",
              detail.status === "paid"
                ? "bg-emerald-500"
                : detail.status === "overdue"
                  ? "bg-rose-500"
                  : detail.status === "cancelled"
                    ? "bg-slate-400"
                    : "bg-sky-500",
            )}
          />
          <div className="grid gap-4 pl-3">
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-2">
                <StatusBadge tone={statusBadgeClass(invoiceDisplayStatus(detail))}>
                  {invoiceStatusLabel(invoiceDisplayStatus(detail))}
                </StatusBadge>
                {activeDunningBlock(detail) ? (
                  <StatusBadge tone="warning">{t.revenue_invoices_dunning_block}</StatusBadge>
                ) : null}
                <Badge variant="outline" className="rounded-full font-mono text-xs">
                  {invoiceTypeLabel(detail.invoice_type)}
                </Badge>
                {isCounterpartyInvoice(detail) ? (() => {
                  const uiLang = lang === "de" ? "de" : "ru";
                  const entityLabel = recipientEntityTypeLabel(
                    detail.recipient_entity_type ?? detail.recipient?.entity_type ?? "custom",
                    uiLang,
                  );
                  return (
                    <Badge variant="secondary" className="rounded-full text-xs">
                      {entityLabel ?? (lang === "de" ? "Empfänger" : "Контрагент")}
                    </Badge>
                  );
                })() : null}
              </div>
              <h3 className="mt-2 text-lg font-semibold leading-none text-foreground">
                {invoiceSubjectName(detail)}
              </h3>
              <p className="mt-2 text-xs leading-5 text-muted-foreground">
                {[detail.invoice_number?.trim(), detail.order_number, invoiceDisplayQuoteNumber(detail)]
                  .filter(Boolean)
                  .join(" - ")}
              </p>
            </div>
            <div className="flex flex-wrap items-center gap-3 border-t border-border pt-3">
              <div className="flex shrink-0 items-center justify-center">
                <PdfFileIcon className="size-6" />
              </div>
              <div className="min-w-[12rem] flex-1">
                <p className="truncate text-sm font-medium text-foreground">
                  {detail.invoice_number
                    ? `${detail.invoice_number}.pdf`
                    : t.revenue_invoices_draft_preview_pdf}
                </p>
                <div className="mt-1">
                  <StatusBadge tone={invoiceTypeTone(detail.invoice_type)}>
                    {invoiceTypeLabel(detail.invoice_type)}
                  </StatusBadge>
                </div>
              </div>
              <div className="flex min-w-0 flex-wrap items-center gap-2">
                <Button
                  type="button"
                  variant="default"
                  size="sm"
                  className="h-8 gap-1.5 rounded-lg"
                  disabled={invoicePdfPreviewBusy}
                  onClick={() => onOpenPdfPreview(detail)}
                >
                  {invoicePdfPreviewBusy ? (
                    <LoaderCircle className="size-3.5 animate-spin" />
                  ) : (
                    <Eye className="size-3.5" />
                  )}
                  {text.previewPdf}
                </Button>
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="h-8 gap-1.5 rounded-lg"
                  onClick={() =>
                    void downloadInvoicePdf(
                      detail.id,
                      detail.invoice_number ? `${detail.invoice_number}.pdf` : "",
                      t.revenue_invoices_pdf_fallback_filename,
                    ).catch((error) =>
                      onDetailError(
                        error instanceof Error ? error.message : text.pdfDownloadError,
                      ),
                    )
                  }
                >
                  <Download className="size-3.5" />
                  {text.downloadPdf}
                </Button>
                {isInvoiceReleased(detail) ? (
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    className="h-8 gap-1.5 rounded-lg"
                    title="ZUGFeRD / Factur-X (EN 16931, CII)"
                    onClick={() =>
                      void downloadInvoiceZugferdXml(detail.id, detail.invoice_number ?? "").catch(
                        (error) =>
                          onDetailError(zugferdErrorMessage(error, lang, text.pdfDownloadError)),
                      )
                    }
                  >
                    <Download className="size-3.5" />
                    {lang === "de" ? "E-Rechnung XML" : "E-счёт XML"}
                  </Button>
                ) : null}
              </div>
            </div>
          </div>
        </div>
      </section>

      <SectionCard
        icon={ReceiptText}
        title={text.invoiceOverview}
        action={
          <div className="flex flex-wrap items-center justify-end gap-2">
            {detail.status === "draft" && canManage ? (
              <Button
                type="button"
                size="sm"
                className="h-8 gap-1.5 rounded-lg"
                data-action="write"
                data-testid="invoice-issue-draft"
                onClick={() => {
                  onOpenStatusDialog({ ...invoiceToStatusForm(detail), status: "sent" });
                }}
              >
                <Send className="size-3.5" />
                {lang === "de" ? "Ausstellen" : "Выставить"}
              </Button>
            ) : null}
            {detail.status === "draft" && !isInvoiceReleased(detail) ? (
              <>
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="h-8 gap-1.5 rounded-lg"
                  data-testid="invoice-edit-draft"
                  disabled={!canCreate}
                  onClick={onOpenDraftEditor}
                >
                  <Pencil className="size-3.5" />
                  {lang === "de" ? "Bearbeiten" : "Редактировать"}
                </Button>
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="h-8 gap-1.5 rounded-lg text-destructive hover:text-destructive"
                  data-testid="invoice-delete-draft"
                  disabled={!canCreate}
                  onClick={onOpenDraftDelete}
                >
                  <Trash2 className="size-3.5" />
                  {lang === "de" ? "Entwurf löschen" : "Удалить черновик"}
                </Button>
              </>
            ) : (
              <>
                {canManage && canStornoInvoice(detail) ? (
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    className="h-8 gap-1.5 rounded-lg text-destructive hover:text-destructive"
                    data-testid="invoice-storno"
                    onClick={() => {
                      onOpenStatusDialog({ ...invoiceToStatusForm(detail), status: "cancelled" });
                    }}
                  >
                    <Ban className="size-3.5" />
                    {t.revenue_invoices_storno_action}
                  </Button>
                ) : null}
                <Button
                  type="button"
                  variant="outline"
                  size="icon"
                  className="size-8 rounded-lg"
                  onClick={() => {
                    onOpenStatusDialog(invoiceToStatusForm(detail));
                  }}
                  disabled={!canManage}
                  aria-label={t.common_edit}
                  title={t.common_edit}
                >
                  <Pencil className="size-3.5" />
                </Button>
              </>
            )}
          </div>
        }
      >
        <div className="space-y-4">
          {detail.mollie_issues && detail.mollie_issues.length > 0 ? (
            <ShellBanner tone="warning" data-testid="invoice-mollie-issues-banner">
              <div className="space-y-1.5">
                <div className="font-semibold">
                  {lang === "de"
                    ? "Mollie-Zahlung erfordert Prüfung durch die Buchhaltung"
                    : "Платёж Mollie требует проверки бухгалтерией"}
                </div>
                {detail.mollie_issues.map((issue) => {
                  const reasons = formatMollieIssueReasons(issue, lang, formatMoney);
                  return (
                    <div key={issue.id} className="text-xs leading-5">
                      <span className="font-mono font-medium">{issue.mollie_id}</span>
                      {` (${formatMoney(issue.amount_gross, issue.currency)}) — ${reasons.join("; ")}`}
                    </div>
                  );
                })}
              </div>
            </ShellBanner>
          ) : null}
          <div className="grid gap-x-5 sm:grid-cols-2">
            {detail.patient_id ? (
              <>
                <SummaryLine label={t.invoices_patient} value={detail.patient_pid ?? t.common_not_set} />
                <SummaryLine label={t.orders_title} value={detail.order_number ?? text.noOrder} />
                <SummaryLine
                  label={text.createQuoteSection}
                  value={invoiceDisplayQuoteNumber(detail) ?? t.common_not_set}
                />
              </>
            ) : (
              <>
                <SummaryLine
                  wide
                  label={lang === "de" ? "Empfänger" : "Получатель"}
                  value={invoiceSubjectName(detail, t.common_not_set)}
                />
                {isCounterpartyInvoice(detail) ? (
                  <SummaryLine
                    wide
                    label={lang === "de" ? "Auftrag" : "Заказ"}
                    value={
                      <CounterpartyOrderLink
                        key={detail.id}
                        invoice={detail}
                        canManage={canManage && canViewOrders}
                        onUpdated={(updated) => {
                          onDetailUpdated(updated);
                          onReload();
                        }}
                      />
                    }
                  />
                ) : null}
                {detail.recipient?.buyer_reference || detail.payer_buyer_reference ? (
                  <SummaryLine
                    label={lang === "de" ? "Leitweg-ID / Ref." : "Leitweg-ID / референс"}
                    value={
                      detail.recipient?.buyer_reference ??
                      detail.payer_buyer_reference ??
                      t.common_not_set
                    }
                  />
                ) : null}
                {detail.recipient?.vat_id || detail.payer_vat_id ? (
                  <SummaryLine
                    label="USt-IdNr."
                    value={detail.recipient?.vat_id ?? detail.payer_vat_id ?? t.common_not_set}
                  />
                ) : null}
              </>
            )}
            <SummaryLine
              label={t.invoices_issued_at}
              value={formatDateTime(invoiceIssuedAt(detail), locale, t.common_not_set)}
            />
            <SummaryLine
              label={t.invoices_due_at}
              value={formatDate(detail.due_date, locale, t.common_not_set)}
            />
            <SummaryLine
              label={t.invoices_paid_at}
              value={formatDate(detail.paid_at, locale, t.common_not_set)}
            />
            <SummaryLine
              label={text.grossTotal}
              value={formatMoney(detail.total_gross, detail?.currency)}
            />
            {Number(detail.credited_amount ?? 0) > 0 ? (
              <SummaryLine
                label={lang === "de" ? "Gutschriften" : "Кредит-ноты"}
                value={`−${formatMoney(detail.credited_amount, detail?.currency)}`}
              />
            ) : null}
            {Number(detail.credited_amount ?? 0) > 0 ? (
              <SummaryLine
                label={lang === "de" ? "Korrigierter Betrag" : "Сумма после корректировок"}
                value={formatMoney(detail.adjusted_total_gross ?? detail.total_gross, detail?.currency)}
              />
            ) : null}
            <SummaryLine
              label={t.invoices_paid}
              value={
                isCoveredByPrepaymentOnly(detail)
                  ? lang === "de"
                    ? "Durch Vorauszahlung gedeckt"
                    : "Зачтено предоплатой"
                  : formatMoney(detail.paid_amount, detail?.currency)
              }
            />
            {detail.status === "draft" && Number(detail.expected_prepayment_gross ?? 0) > 0 ? (
              <>
                <SummaryLine
                  label={lang === "de" ? "Anzurechnende Vorauszahlung" : "Предоплата к зачёту"}
                  value={formatMoney(detail.expected_prepayment_gross, detail?.currency)}
                />
                <SummaryLine
                  label={text.balanceDue}
                  value={formatMoney(
                    Math.max(
                      0,
                      roundCents(
                        Number(detail.balance_due ?? 0) -
                          Number(detail.expected_prepayment_gross ?? 0),
                      ),
                    ),
                    detail?.currency,
                  )}
                />
              </>
            ) : (
              <>
                <SummaryLine
                  label={text.prepaymentApplied}
                  value={formatMoney(detail.prepayment_applied_amount ?? 0, detail?.currency)}
                />
                <SummaryLine
                  label={text.balanceDue}
                  value={formatMoney(detail.balance_due, detail?.currency)}
                />
              </>
            )}
            {detail.status === "draft" && detail.payment_received ? (
              <SummaryLine
                wide
                label={lang === "de" ? "Zahlung bereits eingegangen" : "Оплата уже поступила"}
                value={[
                  formatDate(detail.payment_received.received_on, locale, t.common_not_set),
                  formatMoney(
                    detail.payment_received.amount_gross ??
                      Math.max(
                        0,
                        roundCents(
                          Number(detail.balance_due ?? 0) -
                            Number(detail.expected_prepayment_gross ?? 0),
                        ),
                      ),
                    detail?.currency,
                  ),
                  detail.payment_received.payment_method
                    ? paymentMethodLabel(detail.payment_received.payment_method, lang === "de")
                    : null,
                ]
                  .filter(Boolean)
                  .join(" · ")}
              />
            ) : null}
            {detail.service_period ? (
              <SummaryLine
                label={
                  detail.invoice_type === "advance"
                    ? lang === "de"
                      ? "Voraussichtlicher Leistungszeitraum"
                      : "Предполагаемый период оказания услуг"
                    : lang === "de"
                      ? "Leistungszeitraum"
                      : "Период оказания услуг"
                }
                value={
                  detail.service_period.from
                    ? `${formatDate(detail.service_period.from, locale, "")} – ${formatDate(detail.service_period.to, locale, "")}`
                    : `${lang === "de" ? "bis" : "до"} ${detail.service_period.to.slice(5, 7)}.${detail.service_period.to.slice(0, 4)}`
                }
              />
            ) : null}
            {Number(detail.advance_credit_available ?? 0) > 0 && detail.invoice_type !== "final" ? (
              <>
                <SummaryLine
                  label={t.finance_invoice_advance_credit}
                  value={formatMoney(detail.advance_credit_available, detail?.currency)}
                />
                <SummaryLine
                  label={t.finance_invoice_amount_to_pay}
                  value={formatMoney(detail.amount_to_pay, detail?.currency)}
                />
              </>
            ) : null}
            {Number(detail.credit_balance ?? 0) > 0 ? (
              <SummaryLine
                label={
                  counterpartyDetail
                    ? t.finance_credit_balance_amount_recipient
                    : lang === "de"
                      ? "Guthaben des Patienten"
                      : "Переплата пациента"
                }
                value={formatMoney(detail.credit_balance, detail?.currency)}
              />
            ) : null}
          </div>
          {detail.notes ? (
            <div className="space-y-2.5">
              <div className="flex items-start justify-between gap-4">
                <div>
                  <h2 className={tokens.text.sectionTitle}>
                    <SectionHeading icon={NotebookPen}>{text.notes}</SectionHeading>
                  </h2>
                </div>
              </div>
              <div className="rounded-xl border border-border bg-background/60 p-3.5 text-sm leading-snug text-muted-foreground">
                {detail.notes}
              </div>
            </div>
          ) : null}
          <InternalNoteEditor
            value={detail.internal_note}
            canEdit={canCreate || canManage}
            onDirtyChange={onInternalNoteDirtyChange}
            testId="invoice-internal-note"
            onSave={async (note) => {
              await updateInvoiceInternalNote(detail.id, note);
              onReload();
            }}
          />
        </div>
      </SectionCard>
    </>
  );
}
