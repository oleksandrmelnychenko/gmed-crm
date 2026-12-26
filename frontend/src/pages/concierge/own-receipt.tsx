import { useEffect, useRef, useState, type ChangeEvent, type ReactNode } from "react";
import { AlertCircle, Camera, ReceiptText, Upload } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { ApiRequestError, clearApiCache } from "@/lib/api";
import { appDateKey } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import { formatMoneyAmount, moneyInputMessage } from "@/lib/money";

import { BillingSuggestionChoice, type BillingSuggestion } from "./billing-suggestion";
import { ConciergeDialogSection, ConciergeField } from "./dialog-layout";
import { ChosenFilePreview } from "./file-preview";
import { getTaskExpenseContext, uploadTaskExpense } from "./expense-receipt-api";
import {
  conciergeExpenseSubmitErrorMessage,
  isExpenseRequestIdReused,
  validateConciergeExpenseReceiptFile,
} from "./expense-receipt-model";
import type { ConciergeTask } from "./model";
import { availableAdvance, getMyExpenses } from "./my-expenses-api";
import {
  PAID_BY_OPTIONS,
  choiceActiveClass,
  choiceClass,
  copy as quickCopy,
  fileErrorText,
  type PaidBy,
  type QuickExpenseContext,
} from "./quick-expense-dialog";
import {
  QUICK_EXPENSE_VAT_RATES,
  QUICK_EXPENSE_VENDOR_MAX,
  nextQuickExpenseAttempt,
  quickExpenseAmountProblem,
  quickExpenseAmounts,
  quickExpenseOrder,
  receiptDateOf,
  requestOutcomeUnknown,
  type QuickExpenseAttempt,
  type QuickExpenseVatRate,
} from "./quick-expense-model";
import { cn } from "@/lib/utils";

const copy = {
  de: {
    vat: "MwSt.",
    needPatient: "Für den Beleg bitte einen Patienten auswählen.",
    needDocument: "Bitte den Beleg fotografieren oder „Kein Dokument“ ankreuzen.",
    needFields: "Bitte Betrag und Zahlungsort des Belegs angeben.",
    sentBefore: "Der Beleg war bereits gespeichert. Spätere Änderungen daran wurden nicht gesendet; bitte erneut speichern.",
  },
  ru: {
    vat: "НДС",
    needPatient: "Чтобы добавить чек, выберите пациента.",
    needDocument: "Сфотографируйте чек или отметьте «Документа нет».",
    needFields: "Укажите сумму чека и где оплачено.",
    sentBefore: "Чек уже был сохранён. Более поздние изменения в нём не отправлены; нажмите сохранить ещё раз.",
  },
} as const;

type Order = NonNullable<QuickExpenseContext["eligible_orders"]>[number];

/** The receipt inside the concierge's report: photo, amount, where and who paid. */
export function useOwnReceipt({ active, patientId, workDay, lang, disabled }: {
  active: boolean;
  patientId: string | null;
  /** When the work was done: the receipt is dated by it until he says otherwise. */
  workDay: string | null;
  lang: Lang;
  disabled: boolean;
}): {
  fields: ReactNode;
  /** What keeps the receipt from being sent; null also when there is none. */
  problem: () => string | null;
  /** Sends the receipt once; throws an Error whose message is for the user. */
  submit: (task: Pick<ConciergeTask, "id">) => Promise<boolean>;
} {
  const labels = quickCopy[lang];
  const own = copy[lang];
  const cameraRef = useRef<HTMLInputElement>(null);
  const uploadRef = useRef<HTMLInputElement>(null);
  const attemptRef = useRef<QuickExpenseAttempt | null>(null);
  const sentRef = useRef(false);
  const paidTouchedRef = useRef(false);
  const [file, setFile] = useState<File | null>(null);
  const [fileProblem, setFileProblem] = useState<ReturnType<typeof validateConciergeExpenseReceiptFile>>(null);
  const [documentMissing, setDocumentMissing] = useState(false);
  const [gross, setGross] = useState("");
  const [vendor, setVendor] = useState("");
  const [vatRate, setVatRate] = useState<QuickExpenseVatRate>("19");
  const [paidBy, setPaidBy] = useState<PaidBy>("agency");
  const [advanceLeft, setAdvanceLeft] = useState(0);
  const [orders, setOrders] = useState<Order[]>([]);
  const [orderId, setOrderId] = useState("");
  const [suggestion, setSuggestion] = useState<BillingSuggestion | null>("patient");
  const [pickedDate, setPickedDate] = useState<string | null>(null);
  const receiptDate = pickedDate ?? receiptDateOf(workDay, appDateKey());
  const started = Boolean(file) || documentMissing || Boolean(gross.trim());

  useEffect(() => {
    if (!active) return;
    attemptRef.current = null;
    sentRef.current = false;
    paidTouchedRef.current = false;
    setFile(null);
    setFileProblem(null);
    setDocumentMissing(false);
    setGross("");
    setVendor("");
    setVatRate("19");
    setPaidBy("agency");
    setAdvanceLeft(0);
    setOrders([]);
    setOrderId("");
    setPickedDate(null);
    setSuggestion("patient");
    let cancelled = false;
    // Whoever has GMED's money in his hands usually pays with it.
    void getMyExpenses().catch(() => null).then((response) => {
      const left = availableAdvance(response?.advances?.find((row) => row.currency === "EUR"));
      if (cancelled || left === 0) return;
      setAdvanceLeft(left);
      if (!paidTouchedRef.current) setPaidBy("advance");
    });
    return () => { cancelled = true; };
  }, [active]);

  useEffect(() => {
    setOrders([]);
    setOrderId("");
  }, [patientId]);

  function choose(event: ChangeEvent<HTMLInputElement>) {
    const next = event.target.files?.[0] ?? null;
    event.target.value = "";
    if (!next) return;
    const validation = validateConciergeExpenseReceiptFile(next);
    setFileProblem(validation);
    setFile(validation ? null : next);
    if (!validation) setDocumentMissing(false);
  }

  function problem() {
    if (!active || !started || sentRef.current) return null;
    if (!patientId) return own.needPatient;
    if (!file && !documentMissing) return own.needDocument;
    const amountProblem = gross.trim() ? quickExpenseAmountProblem(gross) : null;
    if (amountProblem) return moneyInputMessage(amountProblem, lang);
    if (!quickExpenseAmounts(gross, vatRate) || !vendor.trim()) return own.needFields;
    if (!receiptDate) return labels.dateMissing;
    if (receiptDate > appDateKey()) return labels.dateFuture;
    if (orders.length > 0 && !orderId) return labels.pickOrder;
    return null;
  }

  async function submit(task: Pick<ConciergeTask, "id">) {
    const amounts = quickExpenseAmounts(gross, vatRate);
    if (!active || !started || sentRef.current || !amounts) return false;
    const context: QuickExpenseContext = await getTaskExpenseContext(task.id).catch(() => {
      throw new Error(`${labels.contextFailed}.`);
    });
    const currency = context.task?.currency || "EUR";
    const eligible = context.mapped_order
      ? []
      : (context.eligible_orders ?? []).filter((order) => (order.currency || "EUR").toUpperCase() === currency.toUpperCase());
    const order = quickExpenseOrder(eligible, orderId);
    if (order.ask) {
      setOrders(eligible);
      throw new Error(labels.pickOrder);
    }
    const payload = {
      orderId: order.orderId,
      orderLeistungId: null,
      vendor: vendor.trim(),
      amountNet: amounts.net,
      amountVat: amounts.vat,
      amountGross: amounts.gross,
      currency,
      paidBy,
      billingSuggestion: suggestion,
      serviceDelivered: true,
      note: null,
      documentMissing,
      file: documentMissing ? null : file,
    };
    const attempt = nextQuickExpenseAttempt(attemptRef.current, payload, receiptDate, () => crypto.randomUUID());
    attemptRef.current = attempt;
    try {
      await uploadTaskExpense(task.id, { ...payload, requestId: attempt.requestId, expenseDate: attempt.expenseDate }, () => undefined);
    } catch (uploadError) {
      if (isExpenseRequestIdReused(uploadError)) {
        sentRef.current = true;
        throw new Error(own.sentBefore, { cause: uploadError });
      }
      if (requestOutcomeUnknown(uploadError)) {
        attemptRef.current = { ...attempt, unanswered: true };
        throw new Error(labels.noAnswer, { cause: uploadError });
      }
      throw new Error(uploadError instanceof ApiRequestError
        ? conciergeExpenseSubmitErrorMessage(uploadError, lang, labels.failed)
        : labels.failed, { cause: uploadError });
    }
    sentRef.current = true;
    clearApiCache(`/tasks/${task.id}/expenses`);
    return true;
  }

  const fields = (
    <ConciergeDialogSection icon={ReceiptText} title={labels.receipt}>
      <div className="space-y-3" data-testid="own-receipt-fields">
        <input ref={cameraRef} className="sr-only" type="file" accept="image/jpeg,image/png,image/webp" capture="environment" tabIndex={-1} aria-hidden="true" onChange={choose} />
        <input ref={uploadRef} className="sr-only" type="file" accept="application/pdf,image/jpeg,image/png,image/webp,.pdf,.jpg,.jpeg,.png,.webp" tabIndex={-1} aria-hidden="true" onChange={choose} />
        {file ? (
          <ChosenFilePreview file={file} lang={lang} disabled={disabled} removeLabel={labels.removeFile} onRemove={() => setFile(null)} />
        ) : (
          <div className="grid grid-cols-2 gap-2">
            <Button type="button" className="h-11" disabled={disabled || documentMissing} onClick={() => cameraRef.current?.click()}><Camera />{labels.camera}</Button>
            <Button type="button" variant="outline" className="h-11" disabled={disabled || documentMissing} onClick={() => uploadRef.current?.click()}><Upload />{labels.chooseFile}</Button>
          </div>
        )}
        {fileProblem ? <p role="alert" className="flex items-start gap-1.5 text-xs text-destructive"><AlertCircle className="mt-0.5 size-3.5 shrink-0" />{fileErrorText(fileProblem, labels)}</p> : null}
        {file ? null : (
          <label className="flex min-h-9 cursor-pointer items-center gap-2.5 text-sm text-foreground">
            <input type="checkbox" className="size-4 rounded border-input accent-primary" checked={documentMissing} disabled={disabled} onChange={(event) => { setDocumentMissing(event.target.checked); setFileProblem(null); }} />
            {labels.documentMissing}
          </label>
        )}
        {started ? (
          <>
            <div className="grid gap-3 sm:grid-cols-2">
              <ConciergeField label={`${labels.amount}, EUR`}>
                <Input className="money bg-field" inputMode="decimal" autoComplete="off" placeholder="0,00" value={gross} disabled={disabled} onChange={(event) => setGross(event.target.value)} />
              </ConciergeField>
              <ConciergeField label={labels.receiptDate}>
                <Input type="date" className="bg-field" aria-label={labels.receiptDate} max={appDateKey()} value={receiptDate} disabled={disabled} onChange={(event) => setPickedDate(event.target.value)} />
              </ConciergeField>
              <ConciergeField label={labels.vendor} className="sm:col-span-2">
                <Input className="bg-field" value={vendor} maxLength={QUICK_EXPENSE_VENDOR_MAX} disabled={disabled} onChange={(event) => setVendor(event.target.value)} />
              </ConciergeField>
            </div>
            <Choices label={labels.paidBy} className="grid-cols-2">
              {advanceLeft > 0 ? (
                <Choice active={paidBy === "advance"} disabled={disabled} className="flex-wrap gap-x-2" onClick={() => { paidTouchedRef.current = true; setPaidBy("advance"); }}>
                  {labels.paidAdvance} <span className="money">{formatMoneyAmount(advanceLeft, "EUR")}</span>
                </Choice>
              ) : null}
              {PAID_BY_OPTIONS.map((option) => (
                <Choice key={option.value} active={paidBy === option.value} disabled={disabled} className={option.value === "agency" && advanceLeft === 0 ? "col-span-2" : undefined} onClick={() => { paidTouchedRef.current = true; setPaidBy(option.value); }}>{labels[option.label]}</Choice>
              ))}
            </Choices>
            {paidBy === "patient" ? null : <BillingSuggestionChoice value={suggestion} lang={lang} disabled={disabled} onChange={setSuggestion} />}
            <Choices label={own.vat} className="grid-cols-3">
              {QUICK_EXPENSE_VAT_RATES.map((rate) => (
                <Choice key={rate} active={vatRate === rate} disabled={disabled} className="font-mono" onClick={() => setVatRate(rate)}>{rate} %</Choice>
              ))}
            </Choices>
            {orders.length > 0 ? (
              <Choices label={labels.order} className="grid-cols-2">
                {orders.map((order) => (
                  <Choice key={order.id} active={orderId === order.id} disabled={disabled} className="font-mono" onClick={() => setOrderId(order.id)}>{order.order_number}</Choice>
                ))}
              </Choices>
            ) : null}
          </>
        ) : null}
      </div>
    </ConciergeDialogSection>
  );

  return { fields, problem, submit };
}

function Choices({ label, className, children }: { label: string; className: string; children: ReactNode }) {
  return (
    <div className="grid gap-1 text-xs text-muted-foreground" role="group" aria-label={label}>
      <span className="font-mono font-medium">{label}</span>
      <div className={cn("grid gap-2", className)}>{children}</div>
    </div>
  );
}

function Choice({ active, disabled, className, onClick, children }: { active: boolean; disabled: boolean; className?: string; onClick: () => void; children: ReactNode }) {
  return (
    <button type="button" aria-pressed={active} disabled={disabled} className={cn(choiceClass, "min-h-10 text-sm", className, active && choiceActiveClass)} onClick={onClick}>
      {children}
    </button>
  );
}
