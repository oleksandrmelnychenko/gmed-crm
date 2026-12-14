import type { SetStateAction } from "react";
import {
  Banknote,
  Calculator,
  Download,
  FileMinus,
  LoaderCircle,
  Undo2,
  WalletCards,
  X,
} from "lucide-react";

import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { MoneyInput } from "@/components/ui/money-input";
import {
  Banner as ShellBanner,
  StatusBadge,
  inputClass as shellInputClassName,
  selectClass as shellSelectClassName,
} from "@/components/ui-shell";
import { appDateKey, appDateKeyOf } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { parseMoneyInput } from "@/lib/money";
import { cn } from "@/lib/utils";
import {
  creditedSupplierCostGross,
  type CreditNotePreview,
  type CreditNoteSelectionDraft,
} from "../../model/credit-note";
import { creditNoteReleases } from "../../model/invoice-amounts";
import type {
  InvoiceCreditNoteDraft,
  InvoiceRefundDraft,
} from "../../model/invoice-detail-drafts";
import { formatDate, prepaymentLockedByFinal } from "../../model/invoice-model";
import {
  INVOICE_CREDIT_NOTE_SECTION_ID,
  INVOICE_REFUND_METHOD_OPTIONS,
  cappedPrepaymentAmount,
  type InvoicesPageText,
} from "../../model/invoices-page-helpers";
import { CREDIT_TRANSFER_METHOD, creditablePrepayments } from "../../model/overpayment";
import type {
  InvoiceCreditNoteTransaction,
  InvoiceItem,
  InvoiceRefundTransaction,
} from "../../model/types";
import { zugferdErrorMessage } from "../../model/zugferd";
import { CreditBalancePanel } from "../credit-balance-panel";
import { CreditNoteForm, CreditNoteLinesSummary } from "../credit-note-form";
import { GuardedDateInput } from "../guarded-date-input";
import {
  downloadCreditNotePdf,
  downloadCreditNoteZugferdXml,
} from "../shared/invoice-downloads";
import { Field, SectionCard } from "../shared/invoices-primitives";

const selectClassName = shellSelectClassName;

export type InvoiceDetailCreditRefundSectionProps = {
  detail: InvoiceItem;
  counterpartyDetail: boolean;
  canManage: boolean;
  creditNoteTransactions: InvoiceCreditNoteTransaction[];
  creditNoteForm: InvoiceCreditNoteDraft;
  creditNoteLimitGross: number | null;
  creditNoteSelection: CreditNoteSelectionDraft;
  creditNotePreview: CreditNotePreview;
  creditNoteBusy: boolean;
  creditNoteError: string | null;
  creditNoteNotice: string | null;
  reversingCreditNoteId: string;
  creditNoteReversalReason: string;
  cashRefundTransactions: InvoiceRefundTransaction[];
  refundForm: InvoiceRefundDraft;
  refundBusy: boolean;
  refundError: string | null;
  refundDateRefused: boolean;
  refundProblem: string | null;
  reversingRefundId: string;
  refundReversalReason: string;
  prepaymentInvoiceId: string;
  prepaymentAmount: string;
  prepaymentBusy: boolean;
  prepaymentError: string | null;
  advanceRestBusy: boolean;
  advanceRestError: string | null;
  text: InvoicesPageText;
  locale: string;
  formatMoney: (value: unknown, currency?: string) => string;
  onCreditNoteFormChange: (value: SetStateAction<InvoiceCreditNoteDraft>) => void;
  onCreateCreditNote: () => void;
  onCreditNoteError: (message: string | null) => void;
  onReversingCreditNoteIdChange: (id: string) => void;
  onCreditNoteReversalReasonChange: (reason: string) => void;
  onReverseCreditNote: (creditNoteId: string) => void;
  onRefundFormChange: (value: SetStateAction<InvoiceRefundDraft>) => void;
  onRefundDateRefusedChange: (refused: boolean) => void;
  onRecordRefund: () => void;
  onReversingRefundIdChange: (id: string) => void;
  onRefundReversalReasonChange: (reason: string) => void;
  onReverseRefund: (refundId: string) => void;
  onPrepaymentInvoiceIdChange: (invoiceId: string) => void;
  onPrepaymentAmountChange: (amount: string) => void;
  onApplyPrepayment: () => void;
  onReleasePrepayment: (allocationId: string) => void;
  onCloseAdvanceRest: () => void;
  onReload: () => void;
};

export function InvoiceDetailCreditRefundSection({
  detail,
  counterpartyDetail,
  canManage,
  creditNoteTransactions,
  creditNoteForm,
  creditNoteLimitGross,
  creditNoteSelection,
  creditNotePreview,
  creditNoteBusy,
  creditNoteError,
  creditNoteNotice,
  reversingCreditNoteId,
  creditNoteReversalReason,
  cashRefundTransactions,
  refundForm,
  refundBusy,
  refundError,
  refundDateRefused,
  refundProblem,
  reversingRefundId,
  refundReversalReason,
  prepaymentInvoiceId,
  prepaymentAmount,
  prepaymentBusy,
  prepaymentError,
  advanceRestBusy,
  advanceRestError,
  text,
  locale,
  formatMoney,
  onCreditNoteFormChange,
  onCreateCreditNote,
  onCreditNoteError,
  onReversingCreditNoteIdChange,
  onCreditNoteReversalReasonChange,
  onReverseCreditNote,
  onRefundFormChange,
  onRefundDateRefusedChange,
  onRecordRefund,
  onReversingRefundIdChange,
  onRefundReversalReasonChange,
  onReverseRefund,
  onPrepaymentInvoiceIdChange,
  onPrepaymentAmountChange,
  onApplyPrepayment,
  onReleasePrepayment,
  onCloseAdvanceRest,
  onReload,
}: InvoiceDetailCreditRefundSectionProps) {
  const { t, lang } = useLang();

  const creditNoteReleaseWarning = (() => {
    if (!canManage || creditNotePreview.error) return null;
    const releases = creditNoteReleases(
      detail,
      creditNotePreview.gross,
      creditedSupplierCostGross(detail.creditable_lines, detail.line_items, creditNoteSelection),
    );
    if (releases.prepayment <= 0 && releases.supplierCost <= 0) return null;
    return releases;
  })();

  return (
    <>
      <div id={INVOICE_CREDIT_NOTE_SECTION_ID} className="scroll-mt-4">
        <SectionCard icon={FileMinus} title={t.finance_credit_note_section_title}>
          <div className="space-y-4">
            {canManage &&
            !["draft", "cancelled"].includes(detail.status) &&
            Number(detail.adjusted_total_gross ?? detail.total_gross) > 0 ? (
              <CreditNoteForm
                key={detail.id}
                lines={detail.creditable_lines}
                limit={creditNoteLimitGross}
                isAdvance={detail.invoice_type === "advance"}
                draft={creditNoteForm}
                onChange={onCreditNoteFormChange}
                preview={creditNotePreview}
                currency={detail.currency ?? "EUR"}
                minDate={appDateKeyOf(detail.issued_at)}
                busy={creditNoteBusy}
                portalOption={!counterpartyDetail}
                onSubmit={onCreateCreditNote}
              />
            ) : null}
            {creditNoteReleaseWarning ? (
              <ShellBanner tone="warning">
                {creditNoteReleaseWarning.prepayment > 0
                  ? lang === "de"
                    ? `Die angerechnete Vorauszahlung sinkt um ${formatMoney(creditNoteReleaseWarning.prepayment, detail.currency)}: Die Anzahlung wird in dieser Höhe per Gutschrift geschlossen, das Geld wird erstattbares Guthaben des Patienten. `
                    : `Зачтённая предоплата уменьшится на ${formatMoney(creditNoteReleaseWarning.prepayment, detail.currency)}: аванс будет закрыт кредит-нотой на эту сумму, деньги станут переплатой пациента (к возврату). `
                  : ""}
                {creditNoteReleaseWarning.supplierCost > 0
                  ? lang === "de"
                    ? `Weiterberechnete Kosten über ${formatMoney(creditNoteReleaseWarning.supplierCost, detail.currency)} gelten danach wieder als nicht berechnet (Liste „Kosten zur Weiterberechnung“).`
                    : `Перевыставленные расходы на ${formatMoney(creditNoteReleaseWarning.supplierCost, detail.currency)} снова станут невыставленными (список «Расходы для перевыставления»).`
                  : ""}
              </ShellBanner>
            ) : null}
            {creditNoteError ? <ShellBanner tone="error">{creditNoteError}</ShellBanner> : null}
            {creditNoteNotice ? <ShellBanner tone="warning">{creditNoteNotice}</ShellBanner> : null}
            {creditNoteTransactions.length === 0 ? (
              <div className="rounded-lg border border-dashed border-border px-3 py-4 text-sm text-muted-foreground">
                {t.finance_credit_note_empty}
              </div>
            ) : (
              <div className="space-y-2">
                {creditNoteTransactions.map((credit) => {
                  const isReversal = credit.transaction_type === "reversal";
                  const canReverse =
                    canManage &&
                    !isReversal &&
                    !credit.is_reversed &&
                    detail.status !== "cancelled";
                  return (
                    <div
                      key={credit.id}
                      className={cn(
                        "rounded-lg border border-border/70 bg-background/70 p-3",
                        credit.is_reversed && "opacity-70",
                      )}
                    >
                      <div className="flex flex-wrap items-start justify-between gap-3">
                        <div className="min-w-[12rem] flex-1 [overflow-wrap:anywhere]">
                          <div className="flex flex-wrap items-center gap-2">
                            <span className="font-semibold text-foreground">
                              {credit.document_number}
                            </span>
                            {isReversal ? (
                              <StatusBadge tone="info">{t.finance_credit_note_reversal}</StatusBadge>
                            ) : null}
                            {credit.is_reversed ? (
                              <StatusBadge tone="neutral">{text.reversed}</StatusBadge>
                            ) : null}
                          </div>
                          <div className="mt-1 text-xs text-muted-foreground">
                            {formatDate(credit.issued_on, locale, t.common_not_set)} ·{" "}
                            {credit.reason}
                          </div>
                          {counterpartyDetail ? null : (
                            <div className="mt-1 text-xs text-muted-foreground">
                              {credit.portal_visible
                                ? t.finance_credit_note_visible_in_portal
                                : t.finance_credit_note_staff_only}
                            </div>
                          )}
                          <CreditNoteLinesSummary
                            credit={credit}
                            currency={detail.currency ?? "EUR"}
                            invoiceLines={detail.line_items}
                          />
                        </div>
                        <div className="ml-auto min-w-0 max-w-full text-right">
                          <div
                            className={cn(
                              "font-mono font-semibold tabular-nums",
                              isReversal ? "text-foreground" : "text-emerald-700",
                            )}
                          >
                            {isReversal ? "+" : "−"}
                            {formatMoney(credit.amount_gross, detail?.currency)}
                          </div>
                          <div className="mt-1 text-xs tabular-nums text-muted-foreground">
                            {t.finance_credit_note_preview
                              .replace("{net}", formatMoney(credit.amount_net, detail?.currency))
                              .replace("{vat}", formatMoney(credit.amount_vat, detail?.currency))
                              .replace(
                                "{gross}",
                                formatMoney(credit.amount_gross, detail?.currency),
                              )}
                          </div>
                          <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            className="mt-1 h-7 gap-1 px-2 text-xs"
                            onClick={() =>
                              void downloadCreditNotePdf(
                                detail.id,
                                credit.id,
                                credit.document_number,
                              ).catch(() => onCreditNoteError(t.finance_credit_note_pdf_error))
                            }
                          >
                            <Download className="size-3.5" />
                            {t.finance_credit_note_pdf}
                          </Button>
                          <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            className="mt-1 h-7 gap-1 px-2 text-xs"
                            title="ZUGFeRD / Factur-X (EN 16931, CII)"
                            data-testid="credit-note-zugferd-xml"
                            onClick={() =>
                              void downloadCreditNoteZugferdXml(
                                detail.id,
                                credit.id,
                                credit.document_number,
                              ).catch((error) =>
                                onCreditNoteError(
                                  zugferdErrorMessage(error, lang, t.finance_credit_note_pdf_error),
                                ),
                              )
                            }
                          >
                            <Download className="size-3.5" />
                            {lang === "de" ? "E-Rechnung XML" : "E-счёт XML"}
                          </Button>
                          {canReverse ? (
                            <Button
                              type="button"
                              variant="outline"
                              size="sm"
                              className="mt-1 h-7 gap-1.5 px-2 text-xs"
                              onClick={() => {
                                onReversingCreditNoteIdChange(credit.id);
                                onCreditNoteReversalReasonChange("");
                              }}
                            >
                              <Undo2 aria-hidden="true" className="size-3.5" />
                              {t.finance_credit_note_reverse}
                            </Button>
                          ) : null}
                        </div>
                      </div>
                      {reversingCreditNoteId === credit.id ? (
                        <div className="mt-3 flex flex-col gap-2 border-t border-border/60 pt-3 sm:flex-row">
                          <Input
                            value={creditNoteReversalReason}
                            onChange={(event) =>
                              onCreditNoteReversalReasonChange(event.target.value)
                            }
                            placeholder={t.finance_credit_note_reversal_reason}
                            className={shellInputClassName}
                          />
                          <div className="flex gap-2">
                            <Button
                              type="button"
                              variant="outline"
                              onClick={() => {
                                onReversingCreditNoteIdChange("");
                                onCreditNoteReversalReasonChange("");
                              }}
                            >
                              {t.common_cancel}
                            </Button>
                            <Button
                              type="button"
                              disabled={creditNoteBusy || !creditNoteReversalReason.trim()}
                              onClick={() => onReverseCreditNote(credit.id)}
                            >
                              {t.finance_credit_note_reverse}
                            </Button>
                          </div>
                        </div>
                      ) : null}
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        </SectionCard>
      </div>

      {Number(detail.credit_balance ?? 0) > 0 || (detail.credit_transfers?.length ?? 0) > 0 ? (
        <SectionCard icon={WalletCards} title={t.finance_credit_section_title}>
          <CreditBalancePanel
            key={detail.id}
            invoiceId={detail.id}
            currency={detail.currency ?? "EUR"}
            creditBalance={detail.credit_balance}
            transfers={detail.credit_transfers}
            targets={detail.credit_transfer_targets}
            canManage={canManage}
            released={!["draft", "cancelled"].includes(detail.status)}
            counterparty={counterpartyDetail}
            onChanged={onReload}
          />
        </SectionCard>
      ) : null}

      <SectionCard icon={Undo2} title={text.refunds}>
        <div className="space-y-4">
          <div className="flex flex-wrap items-start justify-end gap-3">
            <div className="rounded-lg border border-border/70 bg-muted/20 px-3 py-2 text-right">
              <div className="text-xs text-muted-foreground">
                {lang === "de" ? "Verfügbar zur Auszahlung" : "Доступно к возврату"}
              </div>
              <div className="font-mono font-semibold tabular-nums text-foreground">
                {formatMoney(detail.refundable_cash_amount ?? 0, detail?.currency)}
              </div>
            </div>
          </div>

          {canManage &&
          !["draft", "cancelled"].includes(detail.status) &&
          Number(detail.refundable_cash_amount ?? 0) > 0 ? (
            <div className="grid gap-3 rounded-lg border border-border/70 bg-muted/20 p-3 sm:grid-cols-2 lg:grid-cols-3">
              <Field label={text.refundAmount}>
                <MoneyInput
                  value={refundForm.amountGross}
                  onChange={(event) =>
                    onRefundFormChange((current) => ({
                      ...current,
                      amountGross: event.target.value,
                    }))
                  }
                  className={shellInputClassName}
                />
              </Field>
              <Field label={text.paymentMethod}>
                <NativeComboboxSelect
                  value={refundForm.paymentMethod}
                  onChange={(event) =>
                    onRefundFormChange((current) => ({
                      ...current,
                      paymentMethod: event.target.value,
                    }))
                  }
                  className={selectClassName}
                >
                  {INVOICE_REFUND_METHOD_OPTIONS.map((method) => (
                    <option key={method} value={method}>
                      {text.paymentMethods[method]}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
              <Field label={text.refundDate}>
                <GuardedDateInput
                  key={`refund-date:${detail.id}`}
                  onRefusedChange={onRefundDateRefusedChange}
                  min={appDateKeyOf(detail.issued_at)}
                  max={appDateKey()}
                  value={refundForm.refundedOn}
                  onChange={(event) =>
                    onRefundFormChange((current) => ({
                      ...current,
                      refundedOn: event.target.value,
                    }))
                  }
                  className={shellInputClassName}
                />
              </Field>
              <Field label={text.refundReason} className="sm:col-span-2">
                <Input
                  value={refundForm.reason}
                  onChange={(event) =>
                    onRefundFormChange((current) => ({
                      ...current,
                      reason: event.target.value,
                    }))
                  }
                  className={shellInputClassName}
                />
              </Field>
              <Field label={text.paymentReference}>
                <Input
                  value={refundForm.paymentReference}
                  onChange={(event) =>
                    onRefundFormChange((current) => ({
                      ...current,
                      paymentReference: event.target.value,
                    }))
                  }
                  className={shellInputClassName}
                />
              </Field>
              <Field label={text.refundNote} className="sm:col-span-2">
                <Input
                  value={refundForm.note}
                  onChange={(event) =>
                    onRefundFormChange((current) => ({
                      ...current,
                      note: event.target.value,
                    }))
                  }
                  className={shellInputClassName}
                />
              </Field>
              <div className="flex flex-col items-end justify-end gap-1.5">
                {refundProblem ? (
                  <p
                    className="text-right text-xs text-rose-700"
                    aria-live="polite"
                    data-testid="refund-problem"
                  >
                    {refundProblem}
                  </p>
                ) : null}
                <Button
                  type="button"
                  disabled={
                    refundBusy ||
                    refundDateRefused ||
                    !(parseMoneyInput(refundForm.amountGross) > 0) ||
                    parseMoneyInput(refundForm.amountGross) >
                      Number(detail.refundable_cash_amount ?? 0) ||
                    !refundForm.reason.trim() ||
                    !refundForm.refundedOn
                  }
                  onClick={onRecordRefund}
                >
                  {refundBusy ? <LoaderCircle className="mr-2 size-4 animate-spin" /> : null}
                  {text.recordRefund}
                </Button>
              </div>
            </div>
          ) : null}

          {refundError ? <ShellBanner tone="error">{refundError}</ShellBanner> : null}

          {cashRefundTransactions.length === 0 ? (
            <div className="rounded-lg border border-dashed border-border px-3 py-4 text-sm text-muted-foreground">
              {text.noRefunds}
            </div>
          ) : (
            <div className="space-y-2">
              {cashRefundTransactions.map((refund) => {
                const isReversal = refund.transaction_type === "reversal";
                const isCreditTransfer = refund.payment_method === CREDIT_TRANSFER_METHOD;
                const canReverse =
                  canManage &&
                  !isReversal &&
                  !refund.is_reversed &&
                  !isCreditTransfer &&
                  detail.status !== "cancelled";
                return (
                  <div
                    key={refund.id}
                    className={cn(
                      "rounded-lg border border-border/70 bg-background/70 p-3",
                      refund.is_reversed && "opacity-70",
                    )}
                  >
                    <div className="flex flex-wrap items-start justify-between gap-3">
                      <div className="min-w-0">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="font-semibold text-foreground">
                            {isReversal ? text.reversal : text.refundEntry}
                          </span>
                          {refund.is_reversed ? (
                            <StatusBadge tone="neutral">{text.reversed}</StatusBadge>
                          ) : null}
                        </div>
                        <div className="mt-1 text-xs text-muted-foreground">
                          {formatDate(refund.refunded_on, locale, t.common_not_set)} ·{" "}
                          {isCreditTransfer
                            ? t.finance_refund_credit_transfer_to.replace(
                                "{number}",
                                refund.payment_reference ?? "—",
                              )
                            : refund.reason}
                        </div>
                        <div className="mt-1 text-xs text-muted-foreground">
                          {text.paymentMethods[refund.payment_method] ?? refund.payment_method}
                          {refund.payment_reference ? ` · ${refund.payment_reference}` : ""}
                        </div>
                        {refund.note ? (
                          <div className="mt-2 text-xs text-muted-foreground">{refund.note}</div>
                        ) : null}
                        {refund.created_by_name ? (
                          <div className="mt-1 text-xs text-muted-foreground">
                            {refund.created_by_name}
                          </div>
                        ) : null}
                      </div>
                      <div className="text-right">
                        <div
                          className={cn(
                            "font-mono font-semibold tabular-nums",
                            isReversal ? "text-foreground" : "text-rose-700",
                          )}
                        >
                          {isReversal ? "+" : "−"}
                          {formatMoney(refund.amount_gross, detail?.currency)}
                        </div>
                        {canReverse ? (
                          <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            className="mt-1 h-7 gap-1.5 px-2 text-xs"
                            onClick={() => {
                              onReversingRefundIdChange(refund.id);
                              onRefundReversalReasonChange("");
                            }}
                          >
                            <Undo2 aria-hidden="true" className="size-3.5" />
                            {text.reverseRefund}
                          </Button>
                        ) : null}
                      </div>
                    </div>
                    {reversingRefundId === refund.id ? (
                      <div className="mt-3 flex flex-col gap-2 border-t border-border/60 pt-3 sm:flex-row">
                        <Input
                          value={refundReversalReason}
                          onChange={(event) => onRefundReversalReasonChange(event.target.value)}
                          placeholder={text.reversalReason}
                          className={shellInputClassName}
                        />
                        <div className="flex gap-2">
                          <Button
                            type="button"
                            variant="outline"
                            onClick={() => {
                              onReversingRefundIdChange("");
                              onRefundReversalReasonChange("");
                            }}
                          >
                            {t.common_cancel}
                          </Button>
                          <Button
                            type="button"
                            disabled={refundBusy || !refundReversalReason.trim()}
                            onClick={() => onReverseRefund(refund.id)}
                          >
                            {text.reverseRefund}
                          </Button>
                        </div>
                      </div>
                    ) : null}
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </SectionCard>

      {detail.invoice_type !== "advance" &&
      (creditablePrepayments(detail.available_prepayments).length > 0 ||
        (detail.prepayment_allocations?.length ?? 0) > 0) ? (
        <SectionCard icon={Banknote} title={text.prepayment}>
          <div className="space-y-4">
            {(detail.prepayment_allocations?.length ?? 0) > 0 ? (
              <div className="space-y-2">
                {detail.prepayment_allocations?.map((allocation) => (
                  <div
                    key={allocation.id}
                    className="flex items-center justify-between gap-4 rounded-lg border border-border/70 bg-muted/20 px-3 py-2 text-sm"
                  >
                    <span className="text-muted-foreground">
                      {allocation.advance_invoice_number}
                    </span>
                    <span className="font-mono font-semibold tabular-nums text-foreground">
                      {formatMoney(allocation.amount_gross, detail?.currency)}
                    </span>
                    {canManage && !prepaymentLockedByFinal(detail) ? (
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon"
                        className="size-7 rounded-md"
                        disabled={prepaymentBusy}
                        onClick={() => onReleasePrepayment(allocation.id)}
                        aria-label={
                          lang === "de" ? "Vorauszahlung entfernen" : "Убрать предоплату"
                        }
                      >
                        <X className="size-3.5" />
                      </Button>
                    ) : null}
                  </div>
                ))}
              </div>
            ) : null}
            {creditablePrepayments(detail.available_prepayments).length > 0 && canManage ? (
              <div className="grid gap-3 sm:grid-cols-[1fr_10rem_auto] sm:items-end">
                <Field label={text.availableAdvance}>
                  <NativeComboboxSelect
                    value={prepaymentInvoiceId}
                    onChange={(event) => {
                      const invoiceId = event.target.value;
                      const advance = creditablePrepayments(detail.available_prepayments).find(
                        (item) => item.invoice_id === invoiceId,
                      );
                      onPrepaymentInvoiceIdChange(invoiceId);
                      onPrepaymentAmountChange(
                        advance
                          ? cappedPrepaymentAmount(advance.available_amount, detail.balance_due)
                          : "",
                      );
                    }}
                    className={selectClassName}
                  >
                    {creditablePrepayments(detail.available_prepayments).map((advance) => (
                      <option key={advance.invoice_id} value={advance.invoice_id}>
                        {advance.invoice_number} ·{" "}
                        {formatMoney(advance.available_amount, detail?.currency)}
                      </option>
                    ))}
                  </NativeComboboxSelect>
                </Field>
                <Field label={text.amountToApply}>
                  <MoneyInput
                    value={prepaymentAmount}
                    onChange={(event) => onPrepaymentAmountChange(event.target.value)}
                    className={shellInputClassName}
                  />
                </Field>
                <Button
                  type="button"
                  disabled={
                    prepaymentBusy ||
                    !prepaymentInvoiceId ||
                    !(parseMoneyInput(prepaymentAmount) > 0)
                  }
                  onClick={onApplyPrepayment}
                >
                  {prepaymentBusy ? <LoaderCircle className="mr-2 size-4 animate-spin" /> : null}
                  {text.applyPrepayment}
                </Button>
              </div>
            ) : null}
            {prepaymentError ? <ShellBanner tone="error">{prepaymentError}</ShellBanner> : null}
          </div>
        </SectionCard>
      ) : null}

      {detail.invoice_type === "advance" && detail.advance_settlement ? (
        <SectionCard
          icon={Calculator}
          title={
            lang === "de" ? "Abrechnung über die Schlussrechnung" : "Расчёт через финальный счёт"
          }
        >
          <div className="space-y-3 text-sm">
            <p className="text-muted-foreground">
              {lang === "de"
                ? `Die Schlussrechnung ${detail.advance_settlement.final_invoice_number} berechnet die Leistung und zieht ${formatMoney(detail.advance_settlement.applied_amount, detail.currency)} dieser Anzahlung ab.${Number(detail.advance_settlement.other_applied_amount ?? 0) > 0 ? ` ${formatMoney(detail.advance_settlement.other_applied_amount, detail.currency)} dieser Anzahlung wurden bereits auf andere Rechnungen angerechnet.` : ""} Weitere Zahlungen bitte auf die Schlussrechnung buchen (offen: ${formatMoney(detail.advance_settlement.final_balance_due, detail.currency)}).`
                : `Финальный счёт ${detail.advance_settlement.final_invoice_number} выставляет услуги и зачитывает ${formatMoney(detail.advance_settlement.applied_amount, detail.currency)} из этого аванса.${Number(detail.advance_settlement.other_applied_amount ?? 0) > 0 ? ` Ещё ${formatMoney(detail.advance_settlement.other_applied_amount, detail.currency)} из него зачтено в другие счета.` : ""} Дальнейшие оплаты записывайте на финальный счёт (к оплате: ${formatMoney(detail.advance_settlement.final_balance_due, detail.currency)}).`}
            </p>
            {Number(detail.advance_settlement.open_rest ?? 0) > 0 ? (
              <div className="space-y-2 rounded-lg border border-amber-200 bg-amber-50/60 p-3">
                <p className="text-amber-900">
                  {lang === "de"
                    ? `Offener Rest dieser Anzahlung: ${formatMoney(detail.advance_settlement.open_rest, detail.currency)}${Number(detail.advance_settlement.unpaid_rest ?? 0) > 0 ? `, davon nicht bezahlt ${formatMoney(detail.advance_settlement.unpaid_rest, detail.currency)}` : ""}. Eine Gutschrift schließt ihn: Nicht Bezahltes wird nicht mehr verlangt, bezahltes, nicht angerechnetes Geld wird Guthaben des Patienten (Erstattung oder Umbuchung).`
                    : `Открытый остаток аванса: ${formatMoney(detail.advance_settlement.open_rest, detail.currency)}${Number(detail.advance_settlement.unpaid_rest ?? 0) > 0 ? `, из них не оплачено ${formatMoney(detail.advance_settlement.unpaid_rest, detail.currency)}` : ""}. Кредит-нота закроет его: неоплаченное больше не требуется, оплаченная, но не зачтённая сумма станет переплатой пациента (к возврату или переносу).`}
                </p>
                {canManage ? (
                  <Button
                    type="button"
                    variant="outline"
                    disabled={advanceRestBusy}
                    onClick={onCloseAdvanceRest}
                  >
                    {advanceRestBusy ? <LoaderCircle className="mr-2 size-4 animate-spin" /> : null}
                    {lang === "de"
                      ? "Rest per Gutschrift schließen"
                      : "Закрыть остаток кредит-нотой"}
                  </Button>
                ) : null}
              </div>
            ) : null}
            {advanceRestError ? <ShellBanner tone="error">{advanceRestError}</ShellBanner> : null}
          </div>
        </SectionCard>
      ) : null}
    </>
  );
}
