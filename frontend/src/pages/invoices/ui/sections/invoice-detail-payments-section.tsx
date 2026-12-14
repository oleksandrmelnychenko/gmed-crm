import type { SetStateAction } from "react";
import {
  CreditCard,
  FileBadge2,
  FileText,
  LoaderCircle,
  Pencil,
  Undo2,
} from "lucide-react";

import { PaymentMethodWithMark } from "@/components/mollie-mark";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { MoneyInput } from "@/components/ui/money-input";
import { SectionHeading } from "@/components/ui/section-heading";
import { StatusChip } from "@/components/ui/status-chip";
import {
  Banner as ShellBanner,
  StatusBadge,
  inputClass as shellInputClassName,
  selectClass as shellSelectClassName,
} from "@/components/ui-shell";
import { appDateKey } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { parseMoneyInput } from "@/lib/money";
import { cn } from "@/lib/utils";
import type { CompanyFinancialAccount } from "@/pages/company-finance/types";
import { paymentCorrectionLimit } from "../../model/invoice-amounts";
import type { InvoicePaymentDraft } from "../../model/invoice-detail-drafts";
import {
  INVOICE_PAYMENT_METHOD_OPTIONS,
  MOLLIE_PAY_LINK_NOTE,
  type InvoicesPageText,
} from "../../model/invoices-page-helpers";
import { formatDate, formatDateTime } from "../../model/invoice-model";
import {
  CREDIT_TRANSFER_METHOD,
  overpaymentConfirmed,
  paymentOverpayment,
} from "../../model/overpayment";
import {
  buildPaymentCorrectionPayload,
  canCorrectPayment,
} from "../../model/payment-correction";
import {
  categoriesForPaymentCorrection,
  paymentSplitSummary,
  type PaymentSplitValues,
} from "../../model/payment-split";
import type { InvoiceItem, InvoicePaymentTransaction } from "../../model/types";
import { GuardedDateInput } from "../guarded-date-input";
import { PaymentCategorySplit } from "../payment-category-split";
import { PaymentEditForm } from "../payment-edit-form";
import { Field, SectionCard } from "../shared/invoices-primitives";

const selectClassName = shellSelectClassName;

export type InvoiceDetailPaymentsSectionProps = {
  detail: InvoiceItem;
  counterpartyDetail: boolean;
  canManage: boolean;
  paymentTransactions: InvoicePaymentTransaction[];
  paymentForm: InvoicePaymentDraft;
  paymentBusy: boolean;
  paymentError: string | null;
  paymentDateRefused: boolean;
  paymentSplit: PaymentSplitValues | null;
  paymentSplitShown: boolean;
  paymentSplitInvalid: boolean;
  offeredPaymentAccounts: CompanyFinancialAccount[];
  paymentAccountId: string;
  overpaymentAcceptedFor: string | null;
  editingPaymentId: string;
  reversingPaymentId: string;
  reversalNote: string;
  text: InvoicesPageText;
  locale: string;
  formatMoney: (value: unknown, currency?: string) => string;
  onPaymentFormChange: (value: SetStateAction<InvoicePaymentDraft>) => void;
  onPaymentDateRefusedChange: (refused: boolean) => void;
  onPaymentSplitChange: (value: PaymentSplitValues | null) => void;
  onPickedPaymentAccountIdChange: (accountId: string) => void;
  onOverpaymentAcceptedForChange: (value: string | null) => void;
  onRecordPayment: () => void;
  onEditingPaymentIdChange: (id: string) => void;
  onPaymentCorrectionDirtyChange: (dirty: boolean) => void;
  onReversingPaymentIdChange: (id: string) => void;
  onReversalNoteChange: (note: string) => void;
  onCorrectPayment: (
    paymentId: string,
    payload: ReturnType<typeof buildPaymentCorrectionPayload>,
  ) => void;
  onReversePayment: (paymentId: string) => void;
};

export function InvoiceDetailPaymentsSection({
  detail,
  counterpartyDetail,
  canManage,
  paymentTransactions,
  paymentForm,
  paymentBusy,
  paymentError,
  paymentDateRefused,
  paymentSplit,
  paymentSplitShown,
  paymentSplitInvalid,
  offeredPaymentAccounts,
  paymentAccountId,
  overpaymentAcceptedFor,
  editingPaymentId,
  reversingPaymentId,
  reversalNote,
  text,
  locale,
  formatMoney,
  onPaymentFormChange,
  onPaymentDateRefusedChange,
  onPaymentSplitChange,
  onPickedPaymentAccountIdChange,
  onOverpaymentAcceptedForChange,
  onRecordPayment,
  onEditingPaymentIdChange,
  onPaymentCorrectionDirtyChange,
  onReversingPaymentIdChange,
  onReversalNoteChange,
  onCorrectPayment,
  onReversePayment,
}: InvoiceDetailPaymentsSectionProps) {
  const { t, lang } = useLang();

  return (
    <SectionCard icon={CreditCard} title={text.payments}>
      <div className="space-y-4">
        {detail.invoice_type === "advance" && detail.advance_settlement ? (
          <ShellBanner tone="warning">
            {lang === "de"
              ? `Diese Anzahlung rechnet die Schlussrechnung ${detail.advance_settlement.final_invoice_number} ab. Neue Zahlungen bitte auf die Schlussrechnung buchen.`
              : `Этот аванс закрыт финальным счётом ${detail.advance_settlement.final_invoice_number}. Новые оплаты записывайте на финальный счёт.`}
          </ShellBanner>
        ) : null}

        {(detail.payment_proofs?.length ?? 0) > 0 ? (
          <div className="space-y-2 rounded-lg border border-sky-200 bg-sky-50/60 p-3">
            <h3>
              <SectionHeading icon={FileBadge2}>
                {lang === "de"
                  ? "Zahlungsnachweise des Patienten"
                  : "Подтверждения оплаты от пациента"}
              </SectionHeading>
            </h3>
            {detail.payment_proofs?.map((proof) => (
              <div
                key={proof.id}
                className="flex flex-wrap items-center justify-between gap-2 text-xs"
              >
                <span className="min-w-0 break-words text-foreground">
                  <FileText className="mr-1 inline size-3.5 text-sky-700" />
                  {proof.auto_name || proof.original_filename || proof.id}
                  {" · "}
                  {formatDateTime(proof.uploaded_at, locale, t.common_not_set)}
                  {proof.notes ? ` · ${proof.notes}` : ""}
                </span>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  className="h-7 px-2 text-xs"
                  onClick={() =>
                    window.open(`/documents/${proof.id}`, "_blank", "noopener,noreferrer")
                  }
                >
                  {lang === "de" ? "Öffnen" : "Открыть"}
                </Button>
              </div>
            ))}
          </div>
        ) : null}

        {canManage &&
        !["draft", "cancelled"].includes(detail.status) &&
        !(detail.invoice_type === "advance" && detail.advance_settlement) ? (
          <div className="grid gap-3 rounded-lg border border-border/70 bg-muted/20 p-3 sm:grid-cols-2 lg:grid-cols-3">
            <Field label={text.paymentAmount}>
              <MoneyInput
                value={paymentForm.amountGross}
                onChange={(event) =>
                  onPaymentFormChange((current) => ({
                    ...current,
                    amountGross: event.target.value,
                  }))
                }
                className={shellInputClassName}
              />
            </Field>
            {paymentSplitShown && detail.advance_categories ? (
              <PaymentCategorySplit
                lang={lang}
                categories={detail.advance_categories.categories}
                amount={parseMoneyInput(paymentForm.amountGross)}
                value={paymentSplit}
                disabled={paymentBusy}
                onChange={onPaymentSplitChange}
              />
            ) : null}
            <Field label={text.paymentMethod}>
              <NativeComboboxSelect
                value={paymentForm.paymentMethod}
                onChange={(event) =>
                  onPaymentFormChange((current) => ({
                    ...current,
                    paymentMethod: event.target.value,
                  }))
                }
                className={selectClassName}
              >
                {INVOICE_PAYMENT_METHOD_OPTIONS.map((method) => (
                  <option key={method} value={method}>
                    {text.paymentMethods[method]}
                  </option>
                ))}
              </NativeComboboxSelect>
            </Field>
            {offeredPaymentAccounts.length > 1 ? (
              <Field
                label={
                  lang === "de"
                    ? "GMED-Konto, auf dem das Geld eingegangen ist"
                    : "Счёт GMED, куда поступили деньги"
                }
              >
                <NativeComboboxSelect
                  value={paymentAccountId}
                  data-testid="payment-financial-account"
                  onChange={(event) => onPickedPaymentAccountIdChange(event.target.value)}
                  className={selectClassName}
                >
                  {offeredPaymentAccounts.map((account) => (
                    <option key={account.id} value={account.id}>
                      {account.name}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
            ) : null}
            <Field label={text.paymentDate}>
              <GuardedDateInput
                key={`payment-date:${detail.id}`}
                onRefusedChange={onPaymentDateRefusedChange}
                max={appDateKey()}
                value={paymentForm.receivedOn}
                onChange={(event) =>
                  onPaymentFormChange((current) => ({
                    ...current,
                    receivedOn: event.target.value,
                  }))
                }
                className={shellInputClassName}
              />
            </Field>
            <Field label={text.paymentReference}>
              <Input
                value={paymentForm.paymentReference}
                onChange={(event) =>
                  onPaymentFormChange((current) => ({
                    ...current,
                    paymentReference: event.target.value,
                  }))
                }
                className={shellInputClassName}
              />
            </Field>
            <Field
              label={
                lang === "de"
                  ? "Zahler (falls nicht der Rechnungsempfänger)"
                  : "Плательщик (если не получатель счёта)"
              }
            >
              <Input
                value={paymentForm.payerName}
                maxLength={200}
                placeholder={detail.recipient?.name ?? ""}
                onChange={(event) =>
                  onPaymentFormChange((current) => ({
                    ...current,
                    payerName: event.target.value,
                  }))
                }
                className={shellInputClassName}
              />
            </Field>
            <Field label={text.paymentNote} className="sm:col-span-2">
              <Input
                value={paymentForm.note}
                onChange={(event) =>
                  onPaymentFormChange((current) => ({
                    ...current,
                    note: event.target.value,
                  }))
                }
                className={shellInputClassName}
              />
            </Field>
            <div className="flex flex-wrap items-end justify-between gap-3 sm:col-span-2 lg:col-span-3">
              <p className="max-w-xl text-xs text-amber-700" aria-live="polite">
                {paymentOverpayment(paymentForm.amountGross, detail.balance_due) > 0
                  ? (counterpartyDetail
                      ? t.finance_payment_overpayment_notice_recipient
                      : t.finance_payment_overpayment_notice
                    ).replace(
                      "{amount}",
                      formatMoney(
                        paymentOverpayment(paymentForm.amountGross, detail.balance_due),
                        detail.currency,
                      ),
                    )
                  : null}
              </p>
              {paymentOverpayment(paymentForm.amountGross, detail.balance_due) > 0 ? (
                <label className="flex items-center gap-2 text-xs text-amber-800">
                  <input
                    type="checkbox"
                    data-testid="payment-overpayment-confirm"
                    checked={overpaymentConfirmed(overpaymentAcceptedFor, paymentForm.amountGross)}
                    onChange={(event) =>
                      onOverpaymentAcceptedForChange(
                        event.target.checked ? paymentForm.amountGross : null,
                      )
                    }
                  />
                  {lang === "de" ? "Überzahlung bestätigen" : "Подтверждаю переплату"}
                </label>
              ) : null}
              {paymentForm.receivedOn &&
              detail.issued_at &&
              paymentForm.receivedOn < detail.issued_at.slice(0, 10) ? (
                <p
                  className="max-w-xl text-xs text-amber-700"
                  data-testid="payment-date-before-invoice"
                >
                  {lang === "de"
                    ? "Das Zahlungsdatum liegt vor dem Rechnungsdatum."
                    : "Дата оплаты раньше даты счёта."}
                </p>
              ) : null}
              <Button
                type="button"
                disabled={
                  paymentBusy ||
                  paymentDateRefused ||
                  paymentSplitInvalid ||
                  !(parseMoneyInput(paymentForm.amountGross) > 0) ||
                  !paymentForm.receivedOn ||
                  (paymentOverpayment(paymentForm.amountGross, detail.balance_due) > 0 &&
                    !overpaymentConfirmed(overpaymentAcceptedFor, paymentForm.amountGross))
                }
                onClick={onRecordPayment}
              >
                {paymentBusy ? <LoaderCircle className="mr-2 size-4 animate-spin" /> : null}
                {text.recordPayment}
              </Button>
            </div>
          </div>
        ) : null}

        {paymentError ? <ShellBanner tone="error">{paymentError}</ShellBanner> : null}

        {paymentTransactions.length === 0 ? (
          <div className="rounded-lg border border-dashed border-border px-3 py-4 text-sm text-muted-foreground">
            {text.noPayments}
          </div>
        ) : (
          <div className="space-y-2">
            {paymentTransactions.map((payment) => {
              const isReversal = payment.transaction_type === "reversal";
              const canReverse =
                canManage &&
                !isReversal &&
                !payment.is_reversed &&
                payment.payment_method !== CREDIT_TRANSFER_METHOD &&
                detail.status !== "cancelled";
              const canEdit = canManage && canCorrectPayment(payment, detail.status);
              return (
                <div
                  key={payment.id}
                  className={cn(
                    "rounded-lg border border-border/70 bg-background/70 p-3",
                    payment.is_reversed && "opacity-70",
                  )}
                >
                  <div className="flex flex-wrap items-start justify-between gap-3">
                    <div className="min-w-[12rem] flex-1">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="font-semibold text-foreground">
                          {isReversal ? text.reversal : text.paymentEntry}
                        </span>
                        {payment.is_reversed ? (
                          <StatusBadge tone="neutral">{text.reversed}</StatusBadge>
                        ) : null}
                        {payment.corrected_by_transaction_id ? (
                          <StatusBadge tone="neutral">
                            {lang === "de" ? "Korrigiert" : "Исправлен"}
                          </StatusBadge>
                        ) : null}
                        {payment.corrects_transaction_id ? (
                          <StatusBadge tone="info">
                            {lang === "de" ? "Korrektur" : "Исправление"}
                          </StatusBadge>
                        ) : null}
                      </div>
                      <div className="mt-1 text-xs text-muted-foreground [overflow-wrap:anywhere]">
                        {formatDate(payment.received_on, locale, t.common_not_set)} ·{" "}
                        <PaymentMethodWithMark
                          method={payment.payment_method}
                          label={text.paymentMethods[payment.payment_method] ?? payment.payment_method}
                        />
                        {payment.payment_reference ? ` · ${payment.payment_reference}` : ""}
                      </div>
                      {payment.payer_name ? (
                        <div className="mt-1 text-xs text-foreground [overflow-wrap:anywhere]">
                          {lang === "de" ? "Zahler" : "Плательщик"}: {payment.payer_name}
                        </div>
                      ) : null}
                      {paymentSplitSummary(payment.category_split, lang, detail?.currency) ? (
                        <div
                          className="mt-1 text-xs text-muted-foreground"
                          data-testid="payment-category-split-summary"
                        >
                          {lang === "de" ? "Aufteilung" : "Распределение"}:{" "}
                          {paymentSplitSummary(payment.category_split, lang, detail?.currency)}
                        </div>
                      ) : null}
                      {payment.payment_method === CREDIT_TRANSFER_METHOD ? (
                        <div className="mt-2 text-xs text-muted-foreground">
                          {t.finance_payment_credit_transfer_from.replace(
                            "{number}",
                            payment.payment_reference ?? "—",
                          )}
                        </div>
                      ) : payment.note === MOLLIE_PAY_LINK_NOTE ? null : payment.note ? (
                        <div className="mt-2 text-xs text-muted-foreground">
                          {payment.transaction_type === "payment" &&
                          payment.payment_method === "legacy_import" &&
                          payment.note === "Imported opening payment balance"
                            ? text.importedOpeningPaymentNote
                            : payment.note.replace(/^Correction: /, text.correctionNotePrefix)}
                        </div>
                      ) : null}
                      {payment.note === MOLLIE_PAY_LINK_NOTE || payment.created_by_name ? (
                        <div className="mt-2 flex flex-col items-start gap-1.5">
                          {payment.note === MOLLIE_PAY_LINK_NOTE ? (
                            <StatusChip tone="info" data-testid="payment-pay-link-chip">
                              {lang === "de"
                                ? MOLLIE_PAY_LINK_NOTE
                                : "Онлайн-оплата через Mollie (ссылка на оплату без входа)"}
                            </StatusChip>
                          ) : null}
                          {payment.note === MOLLIE_PAY_LINK_NOTE ? (
                            payment.payer_name ? null : (
                              <StatusChip data-testid="payment-payer-chip">
                                {lang === "de" ? "Zahler" : "Плательщик"}:{" "}
                                {detail.recipient?.name?.trim() || detail.patient_name}
                              </StatusChip>
                            )
                          ) : payment.created_by_name ? (
                            <StatusChip data-testid="payment-booked-by-chip">
                              {lang === "de" ? "Gebucht von" : "Провёл"}: {payment.created_by_name}
                            </StatusChip>
                          ) : null}
                        </div>
                      ) : null}
                    </div>
                    <div className="ml-auto min-w-0 max-w-full text-right">
                      <div
                        className={cn(
                          "whitespace-nowrap font-mono font-semibold tabular-nums",
                          isReversal ? "text-rose-700" : "text-emerald-700",
                        )}
                      >
                        {isReversal ? "−" : "+"}
                        {formatMoney(payment.amount_gross, detail?.currency)}
                      </div>
                      {canEdit || canReverse ? (
                        <div className="mt-2 flex flex-wrap justify-end gap-1.5">
                          {canEdit ? (
                            <Button
                              type="button"
                              variant="outline"
                              size="sm"
                              className="h-7 gap-1.5 px-2 text-xs"
                              onClick={() => {
                                onEditingPaymentIdChange(payment.id);
                                onPaymentCorrectionDirtyChange(false);
                                onReversingPaymentIdChange("");
                              }}
                            >
                              <Pencil aria-hidden="true" className="size-3.5" />
                              {lang === "de" ? "Bearbeiten" : "Редактировать"}
                            </Button>
                          ) : null}
                          {canReverse ? (
                            <Button
                              type="button"
                              variant="outline"
                              size="sm"
                              className="h-7 gap-1.5 px-2 text-xs"
                              onClick={() => {
                                onReversingPaymentIdChange(payment.id);
                                onEditingPaymentIdChange("");
                                onReversalNoteChange("");
                              }}
                            >
                              <Undo2 aria-hidden="true" className="size-3.5" />
                              {text.reversePayment}
                            </Button>
                          ) : null}
                        </div>
                      ) : null}
                    </div>
                  </div>
                  {editingPaymentId === payment.id && canEdit ? (
                    <PaymentEditForm
                      lang={lang}
                      payment={payment}
                      maxAmount={paymentCorrectionLimit(detail, payment)}
                      currency={detail.currency ?? "EUR"}
                      counterparty={counterpartyDetail}
                      methodLabels={text.paymentMethods}
                      busy={paymentBusy}
                      cancelLabel={t.common_cancel}
                      onCancel={() => onEditingPaymentIdChange("")}
                      onDirtyChange={onPaymentCorrectionDirtyChange}
                      splitCategories={
                        detail.invoice_type === "advance" &&
                        detail.advance_categories &&
                        !detail.advance_categories.split_frozen
                          ?
                            categoriesForPaymentCorrection(
                              detail.advance_categories.categories,
                              payment,
                              paymentTransactions,
                            )
                          : null
                      }
                      onSubmit={(payload) => onCorrectPayment(payment.id, payload)}
                    />
                  ) : null}
                  {reversingPaymentId === payment.id ? (
                    <div className="mt-3 flex flex-col gap-2 border-t border-border/60 pt-3 sm:flex-row">
                      <Input
                        value={reversalNote}
                        onChange={(event) => onReversalNoteChange(event.target.value)}
                        placeholder={text.reversalReason}
                        className={shellInputClassName}
                      />
                      <div className="flex gap-2">
                        <Button
                          type="button"
                          variant="outline"
                          data-inline-cancel=""
                          onClick={() => {
                            onReversingPaymentIdChange("");
                            onReversalNoteChange("");
                          }}
                        >
                          {t.common_cancel}
                        </Button>
                        <Button
                          type="button"
                          disabled={paymentBusy || !reversalNote.trim()}
                          onClick={() => onReversePayment(payment.id)}
                        >
                          {text.reversePayment}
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
  );
}
