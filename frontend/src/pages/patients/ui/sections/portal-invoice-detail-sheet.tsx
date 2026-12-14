import type { ReactNode } from "react";
import {
  Bell,
  Download,
  FileCheck,
  FileMinus,
  History,
  ListOrdered,
  LoaderCircle,
  ReceiptText,
  Undo2,
  Upload,
  X,
} from "lucide-react";

import { AdminSheetScaffold } from "@/components/admin-page-patterns";
import { PaymentMethodWithMark } from "@/components/mollie-mark";
import { Button } from "@/components/ui/button";
import { SectionHeading } from "@/components/ui/section-heading";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { Banner, CountBadge, StatusBadge, tokens } from "@/components/ui-shell";
import { agencyServiceNameLabel } from "@/lib/agency-service-labels";
import { useLang } from "@/lib/i18n";
import { usePortalLang } from "@/lib/portal-i18n";
import { cn } from "@/lib/utils";
import { invoiceDisplayQuoteNumber } from "@/pages/invoices/model/invoice-model";
import type { InvoiceItem } from "@/pages/invoices/model/types";
import {
  downloadPortalCreditNotePdf,
  downloadPortalDunningLetter,
  downloadPortalInvoicePdf,
  downloadPortalStornoPdf,
  openPortalInvoicePdf,
  portalInvoiceHasStornoDocument,
  portalInvoiceLineFigures,
  portalInvoiceNeedsNoPaymentProof,
  portalInvoiceNothingToPay,
  portalInvoiceShownStatus,
  portalThirdPartyPayerLabel,
  usePortalLabels,
  type PortalDunningLetter,
  type PortalInvoiceCreditNoteTransaction,
  type PortalInvoiceItem,
  type PortalInvoiceLineItem,
  type PortalInvoicePaymentTransaction,
  type PortalInvoiceRefundTransaction,
} from "@/pages/patients/model/portal-shared";

import {
  invoiceAmountsVisible,
  invoicePdfVisible,
  invoiceTypeBadgeTone,
  portalInvoicesText,
  portalPaymentMethodLabel,
  type PortalInvoicesCopy,
} from "../../model/portal-invoices-model";
import { PortalDateChip, PortalInfoRow as InfoRow } from "../portal-page-layout";
import { PortalInvoicePayOnlineButton } from "./portal-invoice-list-section";

function withStableLineKeys<T>(items: readonly T[], getBaseKey: (item: T) => string) {
  const seen = new Map<string, number>();
  return items.map((item) => {
    const base = getBaseKey(item);
    const count = (seen.get(base) ?? 0) + 1;
    seen.set(base, count);
    return { item, key: count === 1 ? base : `${base}#${count}` };
  });
}

function InvoiceLineCard({ line, currency }: { line: PortalInvoiceLineItem; currency?: string }) {
  const { portalLang } = usePortalLang();
  const copy = portalInvoicesText(portalLang);
  const { formatPortalCurrency } = usePortalLabels(portalLang);
  const { t } = useLang();
  const description = agencyServiceNameLabel(undefined, line.description, t);
  const figures = portalInvoiceLineFigures(
    line,
    {
      quantity: copy.qty,
      unitPrice: copy.unit,
      discount: copy.discount,
      net: copy.net,
      vat: copy.vat,
    },
    (value) => formatPortalCurrency(value, currency),
  );
  return (
    <article className={cn("rounded-xl px-3 py-3", tokens.surface.mutedCard)}>
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0 flex-1">
          <p className="text-sm font-semibold text-foreground">{description}</p>
          {figures.length > 0 ? (
            <p className={cn("mt-1", tokens.text.muted)}>{figures.join(" · ")}</p>
          ) : null}
        </div>
        <CountBadge>{formatPortalCurrency(line.line_gross, currency)}</CountBadge>
      </div>
      {line.comment ? (
        <p className="mt-3 break-words text-sm text-foreground">{line.comment}</p>
      ) : null}
      {line.notes ? <p className={cn("mt-3", tokens.text.muted)}>{line.notes}</p> : null}
    </article>
  );
}

export function PortalInvoiceDetailSheet({
  open,
  detail,
  detailListItem,
  detailIsThirdParty,
  detailPaidByRepresentative,
  detailPayments,
  detailCreditNotes,
  detailRefunds,
  detailDunningLetters,
  detailBusy,
  detailError,
  detailActionError,
  uploadBusy,
  payBusyId,
  copy,
  onClose,
  onClearActionError,
  onSetActionError,
  onPayOnline,
  onOpenUploadProof,
}: {
  open: boolean;
  detail: PortalInvoiceItem | null;
  detailListItem: PortalInvoiceItem | null;
  detailIsThirdParty: boolean;
  detailPaidByRepresentative: boolean;
  detailPayments: PortalInvoicePaymentTransaction[];
  detailCreditNotes: PortalInvoiceCreditNoteTransaction[];
  detailRefunds: PortalInvoiceRefundTransaction[];
  detailDunningLetters: PortalDunningLetter[];
  detailBusy: boolean;
  detailError: string;
  detailActionError: string;
  uploadBusy: boolean;
  payBusyId: string;
  copy: PortalInvoicesCopy;
  onClose: () => void;
  onClearActionError: () => void;
  onSetActionError: (message: string) => void;
  onPayOnline: (invoiceId: string) => void;
  onOpenUploadProof: () => void;
}) {
  const { portalLang, ptx } = usePortalLang();
  const {
    formatPortalCurrency,
    formatPortalDate,
    invoiceTypeLabel,
    portalStatusLabel,
  } = usePortalLabels(portalLang);

  return (
    <Sheet open={open} onOpenChange={(nextOpen) => !nextOpen && onClose()}>
      <SheetContent
        side="right"
        className="portal-invoice-sheet w-full border-l border-border p-0 sm:w-[calc(100vw-2rem)] sm:max-w-3xl data-[side=right]:sm:max-w-[min(48rem,calc(100vw-2rem))]"
      >
        <AdminSheetScaffold
          title={detail ? detail.invoice_number : copy.invoiceDetail}
          headerClassName="px-4 py-3"
          bodyClassName="min-h-0 overscroll-y-contain [-webkit-overflow-scrolling:touch] space-y-3 px-4 py-3 pb-[max(1rem,var(--safe-area-bottom,env(safe-area-inset-bottom)))]"
        >
          <div className="space-y-3">
            {detailBusy ? (
              <div
                className={cn(
                  "flex items-center gap-3 rounded-xl px-4 py-3 text-sm text-muted-foreground",
                  tokens.surface.softCard,
                )}
              >
                <LoaderCircle className="size-4 animate-spin" />
                {copy.loadingInvoiceDetail}
              </div>
            ) : detailError ? (
              <Banner tone="error">{detailError}</Banner>
            ) : !detail ? (
              <div
                className={cn(
                  "rounded-xl px-3 py-3 text-sm text-muted-foreground",
                  tokens.surface.dashed,
                )}
              >
                {copy.chooseInvoiceCard}
              </div>
            ) : (
              <>
                {detailActionError ? (
                  <Banner tone="error">
                    <div className="flex items-start justify-between gap-2">
                      <span>{detailActionError}</span>
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        className="size-11 shrink-0 px-0 text-xs sm:h-6 sm:w-auto sm:px-1.5 pointer-coarse:size-11"
                        aria-label={copy.close}
                        onClick={onClearActionError}
                      >
                        <X className="size-3.5" />
                      </Button>
                    </div>
                  </Banner>
                ) : null}

                <section className={cn("rounded-xl p-3", tokens.surface.card)}>
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <h2 className={cn(tokens.text.sectionTitle, "inline-flex items-center gap-2")}>
                      <SectionHeading icon={ReceiptText}>{copy.invoiceOverview}</SectionHeading>
                    </h2>
                    <div className="flex flex-wrap items-center gap-1.5">
                      <StatusBadge status={portalInvoiceShownStatus(detail)}>
                        {portalStatusLabel(portalInvoiceShownStatus(detail))}
                      </StatusBadge>
                      <StatusBadge tone={invoiceTypeBadgeTone(detail.invoice_type)}>
                        {invoiceTypeLabel(detail.invoice_type)}
                      </StatusBadge>
                    </div>
                  </div>
                  {detail.online_payment_available || invoicePdfVisible(detail) ? (
                    <div className="mt-2.5 grid grid-cols-1 gap-2 min-[390px]:grid-cols-2 sm:flex sm:flex-wrap sm:items-center">
                      <PortalInvoicePayOnlineButton
                        invoice={detail}
                        payBusyId={payBusyId}
                        label={copy.payOnline}
                        className="min-[390px]:col-span-2 sm:col-span-1"
                        onPayOnline={onPayOnline}
                      />
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        className={cn(
                          "h-auto min-h-11 w-full justify-center whitespace-normal py-2 text-center sm:min-h-8 sm:w-auto sm:py-1.5 pointer-coarse:min-h-11",
                          !invoicePdfVisible(detail) && "hidden",
                        )}
                        onClick={() => {
                          onClearActionError();
                          void openPortalInvoicePdf(
                            detail.id,
                            `${detail.invoice_number}.pdf`,
                          ).catch((err) => {
                            onSetActionError(
                              err instanceof Error ? err.message : copy.failedToOpenPdf,
                            );
                          });
                        }}
                      >
                        {copy.previewPdf}
                      </Button>
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        className={cn(
                          "h-auto min-h-11 w-full justify-center whitespace-normal py-2 text-center sm:min-h-8 sm:w-auto sm:py-1.5 pointer-coarse:min-h-11",
                          !invoicePdfVisible(detail) && "hidden",
                        )}
                        onClick={() => {
                          onClearActionError();
                          void downloadPortalInvoicePdf(
                            detail.id,
                            `${detail.invoice_number}.pdf`,
                          ).catch((err) => {
                            onSetActionError(
                              err instanceof Error ? err.message : copy.failedToDownloadPdf,
                            );
                          });
                        }}
                      >
                        <Download className="size-4 shrink-0" />
                        {copy.downloadPdf}
                      </Button>
                      {portalInvoiceHasStornoDocument(detail) && invoicePdfVisible(detail) ? (
                        <Button
                          type="button"
                          variant="outline"
                          className={cn(
                            tokens.control.primaryButton,
                            "h-auto min-h-11 w-full justify-center whitespace-normal py-2 text-center min-[390px]:col-span-2 sm:col-span-1 sm:min-h-9 sm:w-auto sm:py-1.5 pointer-coarse:min-h-11",
                          )}
                          data-testid="portal-storno-download"
                          onClick={() => {
                            onClearActionError();
                            void downloadPortalStornoPdf(detail.id, detail.invoice_number).catch(
                              (err) => {
                                onSetActionError(
                                  err instanceof Error ? err.message : copy.failedToDownloadPdf,
                                );
                              },
                            );
                          }}
                        >
                          <Download className="size-4" />
                          {copy.stornoPdf}
                        </Button>
                      ) : null}
                    </div>
                  ) : null}
                  {(() => {
                    const overviewRows: Array<{ label: string; value: ReactNode }> = [
                      {
                        label: copy.issuedAt,
                        value: <PortalDateChip timestamp={detail.issued_at} />,
                      },
                      {
                        label: copy.dueDate,
                        value: <PortalDateChip>{formatPortalDate(detail.due_date)}</PortalDateChip>,
                      },
                      { label: copy.order, value: detail.order_number },
                      {
                        label: copy.quote,
                        value:
                          invoiceDisplayQuoteNumber({
                            invoice_type: detail.invoice_type,
                            quote_number: detail.quote_number,
                            line_items: (detail.line_items ??
                              []) as unknown as InvoiceItem["line_items"],
                          }) || copy.notSet,
                      },
                      {
                        label: copy.totalGross,
                        value: invoiceAmountsVisible(detail) ? (
                          <span className="money">
                            {formatPortalCurrency(detail.total_gross, detail.currency)}
                          </span>
                        ) : (
                          copy.hidden
                        ),
                      },
                    ];
                    if (invoiceAmountsVisible(detail) && Number(detail.credited_amount ?? 0) > 0) {
                      overviewRows.push({
                        label: copy.creditNotesTitle,
                        value: (
                          <span className="money">
                            {`−${formatPortalCurrency(detail.credited_amount, detail.currency)}`}
                          </span>
                        ),
                      });
                    }
                    if (
                      invoiceAmountsVisible(detail) &&
                      Number(detail.prepayment_applied_amount ?? 0) > 0
                    ) {
                      overviewRows.push({
                        label: ptx({
                          de: "Angerechnete Vorauszahlung",
                          ru: "Зачтённая предоплата",
                          en: "Applied advance",
                          es: "Anticipo aplicado",
                        }),
                        value: (
                          <span className="money">
                            {`−${formatPortalCurrency(detail.prepayment_applied_amount, detail.currency)}`}
                          </span>
                        ),
                      });
                    }
                    if (invoiceAmountsVisible(detail) && Number(detail.paid_amount ?? 0) > 0) {
                      overviewRows.push({
                        label: ptx({ de: "Bezahlt", ru: "Оплачено", en: "Paid", es: "Pagado" }),
                        value: (
                          <span className="money">
                            {`−${formatPortalCurrency(Math.max(0, Number(detail.paid_amount ?? 0) - Math.max(0, Number(detail.credit_balance ?? 0))), detail.currency)}`}
                          </span>
                        ),
                      });
                    }
                    if (detailPaidByRepresentative) {
                      overviewRows.push({
                        label: ptx({
                          de: "Zahler",
                          ru: "Плательщик",
                          en: "Payer",
                          es: "Pagador",
                        }),
                        value: portalThirdPartyPayerLabel(
                          detailListItem?.third_party_payer_name,
                          detail.status === "paid",
                          portalLang,
                        ),
                      });
                    } else {
                      overviewRows.push({
                        label: copy.openBalance,
                        value: invoiceAmountsVisible(detail) ? (
                          <span className="money">
                            {formatPortalCurrency(detail.balance_due, detail.currency)}
                          </span>
                        ) : (
                          copy.hidden
                        ),
                      });
                    }
                    if (invoiceAmountsVisible(detail) && Number(detail.credit_balance ?? 0) > 0) {
                      overviewRows.push({
                        label: ptx({
                          de: "Überzahlung als Guthaben (noch nicht verrechnet)",
                          ru: "Переплата на балансе (ещё не зачтена)",
                          en: "Overpayment as credit (not yet applied)",
                          es: "Saldo a favor por sobrepago (aún no aplicado)",
                        }),
                        value: (
                          <span className="money">
                            {formatPortalCurrency(detail.credit_balance, detail.currency)}
                          </span>
                        ),
                      });
                    }
                    if (
                      invoiceAmountsVisible(detail) &&
                      !detailPaidByRepresentative &&
                      Number(detail.advance_credit_available ?? 0) > 0
                    ) {
                      overviewRows.push({
                        label: copy.amountToPay,
                        value: (
                          <span className="money">
                            {formatPortalCurrency(detail.amount_to_pay, detail.currency)}
                          </span>
                        ),
                      });
                    }
                    return (
                      <>
                        <dl className="mt-3 divide-y divide-border/50 rounded-xl border border-border/60 bg-muted/20 px-3 sm:hidden">
                          {overviewRows.map((row) => (
                            <div
                              key={row.label}
                              className="flex items-baseline justify-between gap-3 py-2 text-xs"
                            >
                              <dt className="min-w-0 text-muted-foreground">{row.label}</dt>
                              <dd className="shrink-0 text-right font-medium text-foreground">
                                {row.value}
                              </dd>
                            </div>
                          ))}
                        </dl>
                        <div className="mt-3 hidden gap-2 sm:grid sm:grid-cols-2">
                          {overviewRows.map((row) => (
                            <InfoRow
                              key={row.label}
                              className={cn("rounded-lg px-3 py-2", tokens.surface.mutedCard)}
                              label={row.label}
                              value={row.value}
                            />
                          ))}
                        </div>
                      </>
                    );
                  })()}
                  {detail.notes ? (
                    <div
                      className={cn(
                        "mt-3 rounded-lg px-3 py-2 text-sm text-muted-foreground",
                        tokens.surface.mutedCard,
                      )}
                    >
                      {detail.notes}
                    </div>
                  ) : null}
                </section>

                {detailCreditNotes.length > 0 ? (
                  <section className={cn("rounded-xl p-3", tokens.surface.card)}>
                    <h2 className={cn(tokens.text.sectionTitle, "inline-flex items-center gap-2")}>
                      <SectionHeading icon={FileMinus}>{copy.creditNotesTitle}</SectionHeading>
                    </h2>
                    <p className={cn("mt-1", tokens.text.muted)}>
                      {ptx({
                        de: "Hier sehen Sie freigegebene Gutschriften und Stornierungen.",
                        ru: "Здесь показаны доступные вам кредит-ноты и их отмены.",
                        en: "Here you can view released credit notes and reversals.",
                        es: "Aquí puede consultar las notas de abono publicadas y sus anulaciones.",
                      })}
                    </p>
                    <div className="mt-3 space-y-2">
                      {detailCreditNotes.map((credit) => {
                        const isReversal = credit.transaction_type === "reversal";
                        return (
                          <div
                            key={credit.id}
                            className={cn(
                              "flex flex-wrap items-start justify-between gap-3 rounded-lg border border-border/70 bg-background/70 p-3",
                              credit.is_reversed && "opacity-70",
                            )}
                          >
                            <div className="min-w-0">
                              <div className="text-sm font-semibold text-foreground">
                                {credit.document_number}
                              </div>
                              <div className="mt-1 text-xs text-muted-foreground">
                                <PortalDateChip timestamp={credit.issued_on} /> · {credit.reason}
                              </div>
                              {withStableLineKeys(
                                credit.line_items ?? [],
                                (line) => `${credit.id}|${line.description}|${line.vat_rate}|${line.line_gross}`,
                              ).map(({ item: line, key }) => (
                                <div
                                  key={key}
                                  className="mt-1 text-xs text-muted-foreground"
                                >
                                  {line.description} · {line.vat_rate} % ·{" "}
                                  <span className="money">
                                    {formatPortalCurrency(line.line_gross, detail.currency)}
                                  </span>
                                </div>
                              ))}
                            </div>
                            <div className="text-right">
                              <div className="font-mono font-semibold tabular-nums text-emerald-700 dark:text-emerald-400">
                                {credit.amounts_visible
                                  ? `${isReversal ? "+" : "−"}${formatPortalCurrency(credit.amount_gross, detail.currency)}`
                                  : copy.hidden}
                              </div>
                              {credit.pdf_available ? (
                                <Button
                                  type="button"
                                  variant="ghost"
                                  size="sm"
                                  className="mt-1.5 min-h-10 px-3 text-xs sm:mt-1 sm:h-7 sm:min-h-0 sm:px-2"
                                  onClick={() => {
                                    onClearActionError();
                                    void downloadPortalCreditNotePdf(
                                      detail.id,
                                      credit.id,
                                      credit.document_number,
                                    ).catch(() => {
                                      onSetActionError(copy.creditNotePdfError);
                                    });
                                  }}
                                >
                                  {copy.creditNotePdf}
                                </Button>
                              ) : null}
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  </section>
                ) : null}

                {invoiceAmountsVisible(detail) ? (
                  <section className={cn("rounded-xl p-3", tokens.surface.card)}>
                    <h2 className={cn(tokens.text.sectionTitle, "inline-flex items-center gap-2")}>
                      <SectionHeading icon={History}>{copy.paymentHistory}</SectionHeading>
                    </h2>
                    <div className="mt-3 space-y-2">
                      {detailPayments.length === 0 ? (
                        <div
                          className={cn(
                            "rounded-xl px-3 py-3 text-sm text-muted-foreground",
                            tokens.surface.dashed,
                          )}
                        >
                          {copy.noPayments}
                        </div>
                      ) : (
                        detailPayments.map((payment) => {
                          const isReversal = payment.transaction_type === "reversal";
                          return (
                            <div
                              key={payment.id}
                              className={cn(
                                "flex flex-wrap items-start justify-between gap-3 rounded-lg border border-border/70 bg-background/70 p-3",
                                payment.is_reversed && "opacity-70",
                              )}
                            >
                              <div>
                                <div className="flex flex-wrap items-center gap-2 text-sm font-semibold text-foreground">
                                  <span>
                                    {isReversal
                                      ? copy.paymentReversal
                                      : payment.payment_method === "credit_transfer"
                                        ? ptx({
                                            de: "Guthaben einer anderen Rechnung angerechnet",
                                            ru: "Зачтена переплата с другого счёта",
                                            en: "Credit from another invoice applied",
                                            es: "Saldo a favor de otra factura aplicado",
                                          })
                                        : copy.paymentReceived}
                                  </span>
                                  {payment.is_reversed ? (
                                    <StatusBadge tone="neutral">{copy.paymentReversed}</StatusBadge>
                                  ) : null}
                                </div>
                                <div className="mt-1 text-xs text-muted-foreground">
                                  <PortalDateChip timestamp={payment.received_on} /> ·{" "}
                                  <PaymentMethodWithMark
                                    method={payment.payment_method}
                                    label={portalPaymentMethodLabel(
                                      payment.payment_method,
                                      portalLang,
                                    )}
                                  />
                                </div>
                                {payment.payment_reference ? (
                                  <div className="mt-1 text-xs text-muted-foreground">
                                    {copy.paymentReference}: {payment.payment_reference}
                                  </div>
                                ) : null}
                              </div>
                              <div
                                className={cn(
                                  "font-mono font-semibold tabular-nums",
                                  isReversal
                                    ? "text-rose-700 dark:text-rose-400"
                                    : "text-emerald-700 dark:text-emerald-400",
                                )}
                              >
                                {isReversal ? "−" : "+"}
                                {formatPortalCurrency(payment.amount_gross, detail.currency)}
                              </div>
                            </div>
                          );
                        })
                      )}
                    </div>
                  </section>
                ) : null}

                {invoiceAmountsVisible(detail) && detailRefunds.length > 0 ? (
                  <section className={cn("rounded-xl p-3", tokens.surface.card)}>
                    <h2 className={cn(tokens.text.sectionTitle, "inline-flex items-center gap-2")}>
                      <SectionHeading icon={Undo2}>
                        {ptx({
                          de: "Rückzahlungen",
                          ru: "Возвраты",
                          en: "Refunds",
                          es: "Reembolsos",
                        })}
                      </SectionHeading>
                    </h2>
                    <p className={cn("mt-1", tokens.text.muted)}>
                      {ptx({
                        de: "Hier sehen Sie tatsächlich ausgezahlte Guthaben und eventuelle Stornierungen.",
                        ru: "Здесь показаны фактически возвращённые суммы и возможные сторнирования.",
                        en: "Here you can view paid-out refunds and any reversals.",
                        es: "Aquí puede consultar los reembolsos abonados y sus posibles anulaciones.",
                      })}
                    </p>
                    <div className="mt-3 space-y-2">
                      {detailRefunds.map((refund) => {
                        const isReversal = refund.transaction_type === "reversal";
                        return (
                          <div
                            key={refund.id}
                            className={cn(
                              "flex flex-wrap items-start justify-between gap-3 rounded-lg border border-border/70 bg-background/70 p-3",
                              refund.is_reversed && "opacity-70",
                            )}
                          >
                            <div>
                              <div className="flex flex-wrap items-center gap-2 text-sm font-semibold text-foreground">
                                <span>
                                  {refund.payment_method === "credit_transfer"
                                    ? isReversal
                                      ? ptx({
                                          de: "Umbuchung des Guthabens storniert",
                                          ru: "Перенос переплаты отменён",
                                          en: "Credit transfer reversed",
                                          es: "Transferencia de saldo anulada",
                                        })
                                      : ptx({
                                          de: "Guthaben auf eine andere Rechnung umgebucht",
                                          ru: "Переплата перенесена на другой счёт",
                                          en: "Credit transferred to another invoice",
                                          es: "Saldo transferido a otra factura",
                                        })
                                    : isReversal
                                      ? ptx({
                                          de: "Rückzahlungsstorno",
                                          ru: "Сторно возврата",
                                          en: "Refund reversal",
                                          es: "Anulación de reembolso",
                                        })
                                      : ptx({
                                          de: "Rückzahlung ausgeführt",
                                          ru: "Возврат выполнен",
                                          en: "Refund issued",
                                          es: "Reembolso emitido",
                                        })}
                                </span>
                                {refund.is_reversed ? (
                                  <StatusBadge tone="neutral">
                                    {ptx({
                                      de: "Storniert",
                                      ru: "Сторнирован",
                                      en: "Reversed",
                                      es: "Anulado",
                                    })}
                                  </StatusBadge>
                                ) : null}
                              </div>
                              <div className="mt-1 text-xs text-muted-foreground">
                                <PortalDateChip timestamp={refund.refunded_on} /> · {refund.reason}
                              </div>
                              <div className="mt-1 text-xs text-muted-foreground">
                                {portalPaymentMethodLabel(refund.payment_method, portalLang)}
                                {refund.payment_reference ? ` · ${refund.payment_reference}` : ""}
                              </div>
                            </div>
                            <div
                              className={cn(
                                "font-mono font-semibold tabular-nums",
                                isReversal
                                  ? "text-foreground"
                                  : "text-rose-700 dark:text-rose-400",
                              )}
                            >
                              {isReversal ? "+" : "−"}
                              {formatPortalCurrency(refund.amount_gross, detail.currency)}
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  </section>
                ) : null}

                {detailDunningLetters.length > 0 ? (
                  <section
                    className={cn("rounded-xl p-3", tokens.surface.card)}
                    data-testid="portal-dunning-letters"
                  >
                    <h2 className={cn(tokens.text.sectionTitle, "inline-flex items-center gap-2")}>
                      <SectionHeading icon={Bell}>
                        {ptx({
                          de: "Zahlungserinnerungen und Mahnungen",
                          ru: "Напоминания и требования об оплате",
                          en: "Payment reminders and dunning notices",
                          es: "Recordatorios y requerimientos de pago",
                        })}
                      </SectionHeading>
                    </h2>
                    <div className="mt-3 space-y-2">
                      {detailDunningLetters.map((letter) => (
                        <div
                          key={letter.id}
                          className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-border/70 bg-background/70 p-3"
                        >
                          <div>
                            <div className="text-sm font-semibold text-foreground">
                              {letter.title}
                            </div>
                            <div className="mt-1 text-xs text-muted-foreground">
                              <PortalDateChip timestamp={letter.sent_at} />
                              {letter.payment_due_date ? (
                                <>
                                  {" "}
                                  ·{" "}
                                  {ptx({
                                    de: "zahlbar bis",
                                    ru: "оплатить до",
                                    en: "payable by",
                                    es: "pagadero hasta",
                                  })}{" "}
                                  <PortalDateChip timestamp={letter.payment_due_date} />
                                </>
                              ) : (
                                ""
                              )}
                              {" · "}
                              <span className="money">
                                {formatPortalCurrency(letter.balance_due, detail.currency)}
                              </span>
                            </div>
                          </div>
                          <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            className="min-h-10 gap-1.5 rounded-lg px-3 sm:h-8 sm:min-h-0"
                            onClick={() => {
                              onClearActionError();
                              void downloadPortalDunningLetter(detail.id, letter).catch((err) => {
                                onSetActionError(
                                  err instanceof Error ? err.message : copy.failedToDownloadPdf,
                                );
                              });
                            }}
                          >
                            <Download className="size-3.5" />
                            PDF
                          </Button>
                        </div>
                      ))}
                    </div>
                  </section>
                ) : null}

                {portalInvoiceNothingToPay(detail) &&
                !(Number(detail.payment_proof_count ?? 0) > 0) ? null : (
                  <section className={cn("rounded-xl p-3", tokens.surface.card)}>
                    <div className="flex flex-wrap items-start justify-between gap-3">
                      <div>
                        <h2
                          className={cn(tokens.text.sectionTitle, "inline-flex items-center gap-2")}
                        >
                          <SectionHeading icon={FileCheck}>{copy.paymentProof}</SectionHeading>
                        </h2>
                        <p className={cn("mt-1", tokens.text.muted)}>
                          {detailPaidByRepresentative
                            ? ptx({
                                de: `Diese Rechnung zahlt ${detailListItem?.third_party_payer_name?.trim() || "die andere gesetzliche Vertretung"}; von Ihnen ist kein Zahlungsnachweis nötig.`,
                                ru: `Этот счёт оплачивает ${detailListItem?.third_party_payer_name?.trim() || "другой законный представитель"}; подтверждение оплаты от вас не нужно.`,
                                en: `This invoice is paid by ${detailListItem?.third_party_payer_name?.trim() || "the other legal representative"}; no payment proof is needed from you.`,
                                es: `Esta factura la paga ${detailListItem?.third_party_payer_name?.trim() || "el otro representante legal"}; no es necesario que suba un comprobante de pago.`,
                              })
                            : detailIsThirdParty
                              ? ptx({
                                  de: "Diese Rechnung zahlt der Zahler; von Ihnen ist kein Zahlungsnachweis nötig.",
                                  ru: "Этот счёт оплачивает плательщик; подтверждение оплаты от вас не нужно.",
                                  en: "This invoice is paid by the payer; no payment proof is needed from you.",
                                  es: "Esta factura la paga el pagador; no es necesario que suba un comprobante de pago.",
                                })
                              : portalInvoiceNothingToPay(detail)
                                ? null
                                : copy.uploadProofHint}
                        </p>
                      </div>
                      {detailIsThirdParty || portalInvoiceNothingToPay(detail) ? null : (
                        <Button
                          type="button"
                          variant={detail.online_payment_available ? "outline" : "default"}
                          className={cn(
                            tokens.control.primaryButton,
                            "min-h-11 w-full justify-center sm:min-h-9 sm:w-auto pointer-coarse:min-h-11",
                          )}
                          disabled={uploadBusy || ["paid", "cancelled"].includes(detail.status)}
                          onClick={onOpenUploadProof}
                        >
                          <Upload className="size-4" />
                          {copy.uploadPaymentProof}
                        </Button>
                      )}
                    </div>
                    {detailIsThirdParty && !(Number(detail.payment_proof_count ?? 0) > 0) ? null : (
                      <div className="mt-3 grid grid-cols-1 gap-2 sm:grid-cols-2">
                        <InfoRow
                          className={cn("rounded-lg px-3 py-2", tokens.surface.mutedCard)}
                          label={copy.uploadedProofs}
                          value={String(detail.payment_proof_count ?? 0)}
                        />
                        <InfoRow
                          className={cn("rounded-lg px-3 py-2", tokens.surface.mutedCard)}
                          label={copy.latestUpload}
                          value={
                            detail.last_payment_proof_at ? (
                              <PortalDateChip timestamp={detail.last_payment_proof_at} />
                            ) : detailIsThirdParty || portalInvoiceNeedsNoPaymentProof(detail) ? (
                              "—"
                            ) : (
                              copy.notUploaded
                            )
                          }
                        />
                      </div>
                    )}
                  </section>
                )}

                <section className={cn("rounded-xl p-3", tokens.surface.card)}>
                  <h2 className={cn(tokens.text.sectionTitle, "inline-flex items-center gap-2")}>
                    <SectionHeading icon={ListOrdered}>{copy.lineItems}</SectionHeading>
                  </h2>
                  <div className="mt-3 space-y-2">
                    {!detail.line_items || detail.line_items.length === 0 ? (
                      <div
                        className={cn(
                          "rounded-xl px-3 py-3 text-sm text-muted-foreground",
                          tokens.surface.dashed,
                        )}
                      >
                        {copy.noLineItems}
                      </div>
                    ) : (
                      withStableLineKeys(
                        detail.line_items,
                        (line) =>
                          [
                            detail.id,
                            line.description,
                            line.quantity,
                            line.unit_price,
                            line.line_gross,
                          ].join("|"),
                      ).map(({ item: line, key }) => (
                        <InvoiceLineCard
                          key={key}
                          line={line}
                          currency={detail.currency}
                        />
                      ))
                    )}
                  </div>
                </section>
              </>
            )}
          </div>
        </AdminSheetScaffold>
      </SheetContent>
    </Sheet>
  );
}
