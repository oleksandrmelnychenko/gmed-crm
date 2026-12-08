import { useState, type ReactNode } from "react";
import { LoaderCircle } from "lucide-react";

import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { MoneyInput } from "@/components/ui/money-input";
import { inputClass, selectClass, tokens } from "@/components/ui-shell";
import { hasFormChanges } from "@/lib/form-changes";
import { appDateKey } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { formatMoneyAmount, moneyInputText, parseMoneyInput } from "@/lib/money";
import { cn } from "@/lib/utils";

import {
  INVOICE_PAYMENT_METHODS,
  buildPaymentCorrectionPayload,
  paymentCorrectionOverpayment,
  paymentCorrectionProblem,
  type PaymentCorrectionForm,
} from "../model/payment-correction";
import { paymentSplitOffered, paymentSplitPayload, paymentSplitProblem, type PaymentSplitValues } from "../model/payment-split";
import type { AdvanceCategory, InvoicePaymentTransaction } from "../model/types";
import { PaymentCategorySplit } from "./payment-category-split";
import { GuardedDateInput } from "./guarded-date-input";

type PaymentEditFormProps = {
  lang: string;
  payment: InvoicePaymentTransaction;
  /**
   * What the invoice asks for from this receipt: open balance plus this
   * payment. More is recorded as the recipient's credit (overpayment).
   */
  maxAmount: number;
  currency?: string;
  /** Counterparty invoice: the overpayment stays with the invoice recipient, not a patient. */
  counterparty?: boolean;
  methodLabels: Record<string, string>;
  busy: boolean;
  cancelLabel: string;
  onCancel: () => void;
  /** Reports whether the correction differs from the recorded payment. */
  onDirtyChange?: (dirty: boolean) => void;
  /** Advance: its VAT categories, so the corrected receipt can be split by hand (owner 2026-11-15). */
  splitCategories?: AdvanceCategory[] | null;
  onSubmit: (payload: ReturnType<typeof buildPaymentCorrectionPayload> & { category_split?: ReturnType<typeof paymentSplitPayload> }) => void;
};

function Field({ label, className, children }: { label: string; className?: string; children: ReactNode }) {
  return (
    <label className={cn("flex flex-col gap-1.5", className)}>
      <span className={tokens.text.label}>{label}</span>
      {children}
    </label>
  );
}

export function PaymentEditForm({
  lang,
  payment,
  maxAmount,
  currency = "EUR",
  counterparty = false,
  methodLabels,
  busy,
  cancelLabel,
  onCancel,
  onDirtyChange,
  splitCategories,
  onSubmit,
}: PaymentEditFormProps) {
  const de = lang === "de";
  const { t } = useLang();
  const [initialForm] = useState<PaymentCorrectionForm>(() => ({
    requestId: crypto.randomUUID(),
    amountGross: moneyInputText(payment.amount_gross),
    paymentMethod: payment.payment_method,
    paymentReference: payment.payment_reference ?? "",
    receivedOn: payment.received_on,
    note: payment.note ?? "",
    reason: "",
    payerName: payment.payer_name ?? "",
  }));
  const [form, setForm] = useState<PaymentCorrectionForm>(initialForm);
  const [dateRefused, setDateRefused] = useState(false);
  const [split, setSplit] = useState<PaymentSplitValues | null>(null);
  const amount = parseMoneyInput(form.amountGross);
  const splitShown = Boolean(splitCategories && paymentSplitOffered(splitCategories, amount));
  const splitActive = splitShown && split !== null;
  const splitInvalid = splitActive && paymentSplitProblem(splitCategories ?? [], amount, split ?? {}, lang) !== null;
  const formProblem = paymentCorrectionProblem(form, payment);
  // Changing only the VAT split is a correction too.
  const problem = formProblem === "unchanged" && splitActive && form.reason.trim() ? null : formProblem;
  const overpayment = paymentCorrectionOverpayment(form, maxAmount);
  const set = (patch: Partial<PaymentCorrectionForm>) => {
    const next = { ...form, ...patch };
    setForm(next);
    onDirtyChange?.(hasFormChanges(next, initialForm));
  };

  return (
    <div className="mt-3 space-y-3 border-t border-border/60 pt-3">
      <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
        <Field label={de ? "Eingang brutto" : "Сумма брутто"}>
          <MoneyInput
            value={form.amountGross}
            onChange={(event) => set({ amountGross: event.target.value })}
            className={inputClass}
          />
        </Field>
        {splitShown && splitCategories ? (
          <PaymentCategorySplit
            lang={lang}
            categories={splitCategories}
            amount={amount}
            value={split}
            disabled={busy}
            onChange={setSplit}
          />
        ) : null}
        <Field label={de ? "Zahlungsart" : "Способ оплаты"}>
          <NativeComboboxSelect
            value={form.paymentMethod}
            onChange={(event) => set({ paymentMethod: event.target.value })}
            className={selectClass}
          >
            {INVOICE_PAYMENT_METHODS.map((method) => (
              <option key={method} value={method}>
                {methodLabels[method] ?? method}
              </option>
            ))}
          </NativeComboboxSelect>
        </Field>
        <Field label={de ? "Eingangsdatum" : "Дата поступления"}>
          <GuardedDateInput
            onRefusedChange={setDateRefused}
            max={appDateKey()}
            value={form.receivedOn}
            onChange={(event) => set({ receivedOn: event.target.value })}
            className={inputClass}
          />
        </Field>
        <Field label={de ? "Referenz" : "Референс"}>
          <Input
            value={form.paymentReference}
            onChange={(event) => set({ paymentReference: event.target.value })}
            className={inputClass}
          />
        </Field>
        <Field label={de ? "Zahler (falls nicht der Rechnungsempfänger)" : "Плательщик (если не получатель счёта)"}>
          <Input
            value={form.payerName ?? ""}
            maxLength={200}
            onChange={(event) => set({ payerName: event.target.value })}
            className={inputClass}
          />
        </Field>
        <Field label={de ? "Interner Vermerk zur Zahlung" : "Комментарий к оплате (для сотрудников)"} className="sm:col-span-2">
          <Input
            value={form.note}
            onChange={(event) => set({ note: event.target.value })}
            className={inputClass}
          />
        </Field>
        <Field label={de ? "Grund der Korrektur" : "Причина исправления"} className="sm:col-span-2 lg:col-span-3">
          <Input
            value={form.reason}
            onChange={(event) => set({ reason: event.target.value })}
            className={inputClass}
          />
        </Field>
      </div>
      {overpayment > 0 ? (
        <p className="text-xs text-amber-700" aria-live="polite">
          {(counterparty ? t.finance_payment_overpayment_notice_recipient : t.finance_payment_overpayment_notice).replace(
            "{amount}",
            formatMoneyAmount(overpayment, currency),
          )}
        </p>
      ) : null}
      <div className="flex justify-end gap-2">
        {/* Closes only this form, not the invoice card around it. */}
        <Button type="button" variant="outline" data-inline-cancel="" onClick={onCancel}>
          {cancelLabel}
        </Button>
        <Button
          type="button"
          disabled={busy || problem !== null || dateRefused || splitInvalid}
          onClick={() =>
            onSubmit({
              ...buildPaymentCorrectionPayload(form, maxAmount),
              ...(splitActive && split ? { category_split: paymentSplitPayload(splitCategories ?? [], split) } : {}),
            })
          }
        >
          {busy ? <LoaderCircle className="mr-2 size-4 animate-spin" /> : null}
          {de ? "Korrektur speichern" : "Сохранить исправление"}
        </Button>
      </div>
    </div>
  );
}
