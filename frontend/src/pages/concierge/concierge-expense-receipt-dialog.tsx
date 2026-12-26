import { useEffect, useId, useMemo, useRef, useState, type ChangeEvent, type FormEvent } from "react";
import {
  ContactRound,
  Paperclip,
  History,
  Wallet,
  Scale,
  ReceiptText,
  AlertCircle,
  Camera,
  Download,
  X,
  LoaderCircle,
  Upload,
} from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Dialog, DialogContent } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { appDateKey, formatAppDateTime } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import { formatMoneyAmount, moneyInputText, normalizeMoneyInput } from "@/lib/money";
import { cn } from "@/lib/utils";
import { GuardedDateInput } from "@/pages/invoices/ui/guarded-date-input";

import {
  calculateConciergeExpenseGross,
  calculateConciergeExpenseNetFromGross,
  calculateConciergeExpenseVat,
  calculateConciergeExpenseVatFromGross,
  conciergeExpenseConsequencePreview,
  expenseDecisionReason,
  expenseHeading,
  expensePayerOf,
  expenseVatRate,
  moneyStringToMinorUnits,
  purchaseLimitExceededTotal,
  validateConciergeExpenseReceiptFile,
  type ConciergeExpenseContext,
  type ConciergeExpenseItem,
  type ConciergeExpenseMutationResponse,
  type ConciergeExpensePaidBy,
  type ConciergeExpensePayerChoice,
  type ConciergeExpenseSubmitInput,
  type ReceiptFileValidationError,
} from "./expense-receipt-model";
import { availableAdvance } from "./my-expenses-api";
import { payerCopy } from "./payer-choice";
import {
  ConciergeDialogBody,
  ConciergeDialogHeader,
  ConciergeField,
  ConciergeProfileDialogSection,
  conciergeDialogContentClassName,
} from "./dialog-layout";
import { BillingSuggestionChoice, type BillingSuggestion } from "./billing-suggestion";
import { ChosenFilePreview } from "./file-preview";
import { QUICK_EXPENSE_VAT_RATES, receiptDateOf } from "./quick-expense-model";

const copy = {
  de: {
    title: "Ausgabe und Beleg erfassen",
    context: "Kunde",
    patient: "Name und PID",
    receipt: "Beleg",
    camera: "Foto aufnehmen",
    chooseFile: "Foto oder PDF wählen",
    fileHint: "PDF, JPEG, PNG oder WEBP · maximal 25 MB",
    documentMissing: "Kein Dokument vorhanden",
    fileRequired: "Bitte einen Beleg auswählen.",
    fileTooLarge: "Die Datei ist leer oder größer als 25 MB.",
    fileUnsupported: "Nur PDF-, JPEG-, PNG- oder WEBP-Dateien sind erlaubt.",
    expense: "Ausgabedaten",
    vendor: "Wo bezahlt",
    vendorPlaceholder: "Geschäft, Taxi, Parkhaus …",
    expenseDate: "Belegdatum",
    correctTitle: "Beleg korrigieren",
    removeFile: "Datei entfernen",
    saveCorrection: "Korrektur speichern",
    net: "Netto",
    vat: "MwSt., %",
    gross: "Brutto",
    currency: "Währung",
    paidBy: "Bezahlt von",
    paidPatient: "Patient",
    paidAgency: "GMED (Karte / Konto)",
    paidAdvance: "Aus GMED-Vorschuss",
    limitExceeded: "Über dem Einkaufslimit: {total} bei einem Limit von {limit}",
    unpaid: "Noch nicht bezahlt",
    serviceDelivered: "Leistung wurde erbracht",
    note: "Notiz (optional)",
    notePlaceholder: "Operative Angaben zum Beleg oder zur Leistung",
    consequence: "Voraussichtliche Auswirkung nach Finanzfreigabe",
    patientReceivable: "Forderung an Patient",
    afterDelivery: "wird nach Erbringung der Leistung gebucht",
    providerLiability: "Verbindlichkeit gegenüber Partner",
    companyPaid: "Zahlung / Ausgabe GMED",
    fromAdvance: "Aus GMED-Vorschuss bezahlt",
    billingDecides: "Billing entscheidet",
    submit: "Zur Prüfung einreichen",
    submitting: "Ausgabe wird gesendet",
    cancel: "Schließen",
    history: "Verlauf",
    historyEmpty: "Für diesen Service wurden noch keine Ausgaben eingereicht.",
    pending_review: "Zur Prüfung",
    posted: "Bestätigt",
    rejected: "Abgelehnt",
    reversed: "Storniert",
    decisionReason: "Grund",
    download: "Beleg herunterladen",
    noDocument: "Kein Dokument",
    submittedBy: "Eingereicht von {name}",
    loading: "Kundendaten werden geladen",
    incomplete: "Bitte Zahlungsort und Beträge angeben. Wählen Sie einen Beleg oder markieren Sie, dass kein Dokument vorhanden ist.",
  },
  ru: {
    title: "Расход и подтверждение",
    context: "Клиент",
    patient: "Имя и PID",
    receipt: "Подтверждение расхода",
    camera: "Сфотографировать",
    chooseFile: "Выбрать фото или PDF",
    fileHint: "PDF, JPEG, PNG или WEBP · не более 25 МБ",
    documentMissing: "Документа нет",
    fileRequired: "Выберите подтверждающий документ.",
    fileTooLarge: "Файл пустой или превышает 25 МБ.",
    fileUnsupported: "Разрешены только PDF, JPEG, PNG и WEBP.",
    expense: "Данные расхода",
    vendor: "Где оплачено",
    vendorPlaceholder: "Магазин, такси, парковка…",
    expenseDate: "Дата чека",
    correctTitle: "Исправить чек",
    removeFile: "Убрать файл",
    saveCorrection: "Сохранить исправление",
    net: "Нетто",
    vat: "НДС, %",
    gross: "Брутто",
    currency: "Валюта",
    paidBy: "Кто оплатил",
    paidPatient: "Пациент",
    paidAgency: "GMED (карта / счёт)",
    paidAdvance: "Из выданных GMED",
    limitExceeded: "Больше лимита на покупку: {total} при лимите {limit}",
    unpaid: "Ещё не оплачено",
    serviceDelivered: "Услуга уже оказана",
    note: "Комментарий (необязательно)",
    notePlaceholder: "Рабочие данные о документе или оказанной услуге",
    consequence: "Ожидаемое влияние после финансового подтверждения",
    patientReceivable: "К оплате пациентом",
    afterDelivery: "начисляется после оказания услуги",
    providerLiability: "Обязательство перед партнёром",
    companyPaid: "Оплата / расход GMED",
    fromAdvance: "Оплачено из выданных GMED",
    billingDecides: "решает Billing",
    submit: "Отправить на проверку",
    submitting: "Отправка расхода",
    cancel: "Закрыть",
    history: "История",
    historyEmpty: "Для этой услуги расходы ещё не отправлялись.",
    pending_review: "На проверке",
    posted: "Подтверждено",
    rejected: "Отклонено",
    reversed: "Сторнировано",
    decisionReason: "Причина",
    download: "Скачать документ",
    noDocument: "Документа нет",
    submittedBy: "Отправил(а): {name}",
    loading: "Загрузка данных клиента",
    incomplete: "Укажите, где оплачено, и суммы. Добавьте документ или отметьте, что документа нет.",
  },
} as const;

const selectClass = "h-9 w-full rounded-md border border-input bg-field px-3 text-base lg:text-sm pointer-coarse:text-base outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/30";

function todayInputValue() {
  return appDateKey();
}

function formatMoney(value: string, currency: string) {
  const amount = Number(value);
  if (!Number.isFinite(amount)) return `${value} ${currency}`;
  return formatMoneyAmount(amount, currency || "EUR");
}

function formatDate(value: string) {
  return formatAppDateTime(value) || value;
}

function statusTone(status: ConciergeExpenseItem["status"]) {
  if (status === "posted") return "border-emerald-200 bg-emerald-50 text-emerald-700";
  if (status === "rejected") return "border-rose-200 bg-rose-50 text-rose-700";
  if (status === "reversed") return "border-slate-200 bg-slate-50 text-slate-700";
  return "border-amber-200 bg-amber-50 text-amber-700";
}

function fileErrorText(error: ReceiptFileValidationError | null, labels: (typeof copy)[Lang]) {
  if (error === "required") return labels.fileRequired;
  if (error === "too_large") return labels.fileTooLarge;
  if (error === "unsupported_type") return labels.fileUnsupported;
  return "";
}

export type ConciergeExpenseSubject = {
  id: string;
  patient_name: string;
  patient_pid: string;
  provider_name: string | null;
  vendor_name: string | null;
  currency: string;
  status: string;
};

export function ConciergeExpenseReceiptDialog({
  service,
  lang,
  open,
  context,
  expenses,
  loading,
  error,
  submitting,
  progress,
  vendorSuggestions = [],
  workDay = null,
  correcting = null,
  onOpenChange,
  onSubmit,
  onDownload,
}: {
  service: ConciergeExpenseSubject | null;
  lang: Lang;
  open: boolean;
  context: ConciergeExpenseContext | null;
  expenses: ConciergeExpenseItem[];
  loading: boolean;
  error: string;
  submitting: boolean;
  progress: number;
  vendorSuggestions?: Array<{ id: string; value: string; description: string }>;
  /** When the work was done: the receipt starts with this date. */
  workDay?: string | null;
  /** An own receipt that still waits for the review: the form changes it. */
  correcting?: ConciergeExpenseItem | null;
  onOpenChange: (open: boolean) => void;
  onSubmit: (input: ConciergeExpenseSubmitInput) => Promise<ConciergeExpenseMutationResponse>;
  onDownload: (item: ConciergeExpenseItem) => Promise<void>;
}) {
  const labels = copy[lang];
  const requestIdRef = useRef<string | null>(null);
  const activeServiceIdRef = useRef<string | null>(null);
  const cameraInputRef = useRef<HTMLInputElement>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);
  const [file, setFile] = useState<File | null>(null);
  const [documentMissing, setDocumentMissing] = useState(false);
  const [fileError, setFileError] = useState<ReceiptFileValidationError | null>(null);
  const [vendor, setVendor] = useState("");
  const vendorListId = useId();
  const [expenseDate, setExpenseDate] = useState(todayInputValue);
  const [expenseDateRefused, setExpenseDateRefused] = useState(false);
  const [netInput, setNetInput] = useState("");
  const [grossInput, setGrossInput] = useState("");
  const [amountSource, setAmountSource] = useState<"net" | "gross">("gross");
  const [vatRate, setVatRate] = useState("19");
  // The stored sums stand until one of them is typed over: a receipt with two
  // VAT rates cannot be recalculated from one.
  const [suggestion, setSuggestion] = useState<BillingSuggestion | null>(null);
  const [storedFileRemoved, setStoredFileRemoved] = useState(false);
  const [keptAmounts, setKeptAmounts] = useState<Pick<ConciergeExpenseItem, "amount_net" | "amount_vat" | "amount_gross"> | null>(null);
  const [paidBy, setPaidBy] = useState<ConciergeExpensePayerChoice>("unpaid");
  const [serviceDelivered, setServiceDelivered] = useState(false);
  const [note, setNote] = useState("");
  const [formError, setFormError] = useState("");
  const [downloadingId, setDownloadingId] = useState<string | null>(null);
  const partners = context?.partners;
  const vendorOptions = useMemo(() => {
    const seen = new Set<string>();
    return [
      ...vendorSuggestions,
      ...(partners ?? []).map((partner) => ({
        id: `partner:${partner.id}`,
        value: partner.name,
        description: "",
      })),
    ].filter((suggestion) => {
      const value = suggestion.value.trim();
      if (!value || seen.has(value)) return false;
      seen.add(value);
      return true;
    });
  }, [partners, vendorSuggestions]);

  const amountNet = keptAmounts ? keptAmounts.amount_net : amountSource === "net"
    ? netInput
    : calculateConciergeExpenseNetFromGross(grossInput, vatRate);
  const amountGross = keptAmounts ? keptAmounts.amount_gross : amountSource === "gross"
    ? grossInput
    : calculateConciergeExpenseGross(netInput, vatRate);
  const amountVat = keptAmounts ? keptAmounts.amount_vat : amountSource === "gross"
    ? calculateConciergeExpenseVatFromGross(grossInput, vatRate)
    : calculateConciergeExpenseVat(netInput, vatRate);
  const consequence = conciergeExpenseConsequencePreview(paidBy === "advance" || paidBy.startsWith("card:") ? "agency" : paidBy as ConciergeExpensePaidBy, serviceDelivered, amountGross);
  const paidLabel = paidBy === "advance" ? labels.fromAdvance
    : paidBy === "agency" || paidBy.startsWith("card:") ? labels.companyPaid : null;
  // The card of a receipt being corrected stays on offer, also when it was taken from him since.
  const cards = [...(context?.own_cards ?? [])];
  if (correcting?.paid_account_id && !cards.some((card) => card.id === correcting.paid_account_id)) {
    cards.push({ id: correcting.paid_account_id, name: correcting.paid_account_name ?? "", currency: correcting.currency });
  }
  const currency = context?.task?.currency || context?.service?.currency || service?.currency || "EUR";
  // A receipt being corrected frees the money it had taken.
  const advanceLeft = availableAdvance(context?.own_advance)
    + (correcting?.from_advance ? Number(correcting.amount_gross) || 0 : 0);
  const overLimitTotal = purchaseLimitExceededTotal(context?.purchase, amountGross);
  const netMinor = moneyStringToMinorUnits(amountNet);
  const vatMinor = moneyStringToMinorUnits(amountVat);
  const grossMinor = moneyStringToMinorUnits(amountGross);
  const validMoney = netMinor !== null
    && vatMinor !== null
    && grossMinor !== null
    && grossMinor > 0
    && netMinor + vatMinor === grossMinor;
  const keepsFile = Boolean(correcting?.receipt) && !storedFileRemoved && !file && !documentMissing;
  const canSubmit = Boolean(
      service &&
      context &&
      vendor.trim() &&
      expenseDate &&
      !expenseDateRefused &&
      (documentMissing || keepsFile || (file && !validateConciergeExpenseReceiptFile(file))) &&
      validMoney &&
      !submitting,
  );

  useEffect(() => {
    if (!open || !service) {
      requestIdRef.current = null;
      activeServiceIdRef.current = null;
      return;
    }
    const subject = correcting ? `${service.id}:${correcting.id}` : service.id;
    if (activeServiceIdRef.current === subject) return;
    activeServiceIdRef.current = subject;
    requestIdRef.current = crypto.randomUUID();
    setFile(null);
    setDocumentMissing(Boolean(correcting) && !correcting?.receipt);
    setFileError(null);
    setKeptAmounts(correcting);
    setStoredFileRemoved(false);
    setSuggestion(correcting ? correcting.billing_suggestion ?? null : "patient");
    const ownName = correcting && correcting.vendor.trim() === correcting.submitted_by.display_name?.trim();
    const initialVendor = ownName ? "" : correcting?.vendor || service.provider_name || service.vendor_name || "";
    setVendor(initialVendor);
    setExpenseDate(correcting?.expense_date || receiptDateOf(workDay, todayInputValue()));
    setNetInput(correcting ? moneyInputText(correcting.amount_net) : "");
    setGrossInput(correcting ? moneyInputText(correcting.amount_gross) : "");
    setAmountSource("gross");
    setVatRate(correcting ? String(expenseVatRate(correcting) ?? "") : "19");
    const payer = correcting ? expensePayerOf(correcting) : "unpaid";
    setPaidBy(payer === "submitter" ? "agency" : payer);
    setServiceDelivered(correcting ? correcting.service_delivered : service.status === "completed");
    setNote(correcting?.note ?? "");
    setFormError("");
  }, [correcting, open, service, workDay]);

  function chooseFile(event: ChangeEvent<HTMLInputElement>) {
    const next = event.target.files?.[0] ?? null;
    const validation = validateConciergeExpenseReceiptFile(next);
    setFileError(validation);
    setFile(validation ? null : next);
    if (!validation && next) setDocumentMissing(false);
    setFormError("");
  }

  function resetFileInputs() {
    if (cameraInputRef.current) cameraInputRef.current.value = "";
    if (fileInputRef.current) fileInputRef.current.value = "";
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (expenseDateRefused) {
      setFormError("");
      return;
    }
    const validation = documentMissing || keepsFile ? null : validateConciergeExpenseReceiptFile(file);
    if (validation || !service || !context || !canSubmit) {
      setFileError(validation);
      setFormError(labels.incomplete);
      return;
    }
    setFormError("");
    const requestId = requestIdRef.current ?? crypto.randomUUID();
    requestIdRef.current = requestId;
    try {
      await onSubmit({
        requestId,
        orderId: null,
        orderLeistungId: null,
        vendor: vendor.trim(),
        expenseDate,
        amountNet: normalizeMoneyInput(amountNet) ?? amountNet,
        amountVat,
        amountGross: normalizeMoneyInput(amountGross) ?? amountGross,
        currency,
        paidBy,
        billingSuggestion: suggestion,
        serviceDelivered,
        note: note.trim() || null,
        documentMissing,
        file,
      });
      requestIdRef.current = crypto.randomUUID();
      setFile(null);
      resetFileInputs();
      setNetInput("");
      setGrossInput("");
      setAmountSource("gross");
      setVatRate("19");
      setNote("");
      setDocumentMissing(false);
      onOpenChange(false);
    } catch {
      void 0;
    }
  }

  async function download(item: ConciergeExpenseItem) {
    setDownloadingId(item.id);
    try {
      await onDownload(item);
    } finally {
      setDownloadingId(null);
    }
  }

  if (!service) return null;

  return (
    <Dialog open={open} onOpenChange={(nextOpen) => {
      if (!submitting) onOpenChange(nextOpen);
    }}>
      <DialogContent className={conciergeDialogContentClassName}>
        <ConciergeDialogHeader
          icon={ReceiptText}
          title={correcting ? labels.correctTitle : labels.title}
          meta={<Badge variant="outline" className="rounded-full font-mono text-[10px]">{service.patient_pid}</Badge>}
        />

        <form className="flex min-h-0 flex-col" onSubmit={(event) => void submit(event)}>
          <ConciergeDialogBody>
            {loading ? (
              <div className="flex min-h-16 items-center justify-center gap-2 text-sm text-muted-foreground">
                <LoaderCircle className="size-4 animate-spin" />{labels.loading}
              </div>
            ) : (
              <div className="grid items-start gap-3 lg:grid-cols-[minmax(0,0.92fr)_minmax(20rem,1.08fr)]">
                <div className="space-y-3">
                  <ConciergeProfileDialogSection icon={ContactRound} title={labels.context}>
                    <div className="flex flex-col gap-1.5 sm:flex-row sm:items-center sm:justify-between">
                      <span className="text-xs text-muted-foreground">{labels.patient}</span>
                      <div className="flex min-w-0 flex-wrap items-center gap-2 sm:justify-end">
                        <span className="truncate text-sm font-medium text-foreground">
                          {context?.patient?.display_name || service.patient_name || "—"}
                        </span>
                        <Badge variant="outline" className="rounded-full font-mono text-[10px]">
                          {context?.patient?.pid || service.patient_pid || "—"}
                        </Badge>
                      </div>
                    </div>
                  </ConciergeProfileDialogSection>

                  <ConciergeProfileDialogSection icon={Paperclip} title={labels.receipt}>
                    <input ref={cameraInputRef} className="sr-only" type="file" accept="image/jpeg,image/png,image/webp" capture="environment" onChange={chooseFile} />
                    <input ref={fileInputRef} className="sr-only" type="file" accept="application/pdf,image/jpeg,image/png,image/webp,.pdf,.jpg,.jpeg,.png,.webp" onChange={chooseFile} />
                    <div className="flex flex-wrap items-center gap-2">
                      <Button type="button" size="sm" variant="outline" className="h-8 rounded-md" disabled={documentMissing} onClick={() => cameraInputRef.current?.click()}><Camera />{labels.camera}</Button>
                      <Button type="button" size="sm" variant="outline" className="h-8 rounded-md" disabled={documentMissing} onClick={() => fileInputRef.current?.click()}><Upload />{labels.chooseFile}</Button>
                    </div>
                    <p className="mt-2 text-[11px] text-muted-foreground">{labels.fileHint}</p>
                    <label className="mt-2 flex cursor-pointer items-start gap-2 py-1 text-sm">
                      <input
                        type="checkbox"
                        className="mt-0.5 size-4 rounded border-input accent-primary"
                        checked={documentMissing}
                        onChange={(event) => {
                          const checked = event.target.checked;
                          setDocumentMissing(checked);
                          setFileError(null);
                          setFormError("");
                          if (checked) {
                            setFile(null);
                            resetFileInputs();
                          }
                        }}
                      />
                      <span className="font-medium text-foreground">{labels.documentMissing}</span>
                    </label>
                    {keepsFile ? <div className="mt-2 flex min-w-0 items-center gap-1 rounded-lg border border-border/60 bg-card py-1 pr-1 pl-3" data-testid="stored-receipt-file">
                        <span className="min-w-0 flex-1 truncate text-sm font-medium text-foreground" title={correcting?.receipt?.original_filename ?? undefined}>{correcting?.receipt?.original_filename}</span>
                        <Button type="button" variant="ghost" className="size-10 shrink-0 p-0" disabled={submitting || downloadingId !== null} aria-label={labels.download} title={labels.download} onClick={() => { if (correcting) void download(correcting); }}><Download /></Button>
                        <Button type="button" variant="ghost" className="size-10 shrink-0 p-0" disabled={submitting} aria-label={labels.removeFile} title={labels.removeFile} onClick={() => setStoredFileRemoved(true)}><X /></Button>
                      </div> : null}
                    {file ? <div className="mt-2"><ChosenFilePreview file={file} lang={lang} disabled={submitting} removeLabel={labels.removeFile} onRemove={() => { setFile(null); resetFileInputs(); }} /></div> : null}
                    {fileError ? <p role="alert" className="mt-2 flex items-start gap-1.5 text-xs text-destructive"><AlertCircle className="mt-0.5 size-3.5 shrink-0" />{fileErrorText(fileError, labels)}</p> : null}
                    {submitting ? (
                      <div className="mt-3 space-y-1.5">
                        <div className="flex justify-between text-[11px] text-muted-foreground"><span>{labels.submitting}</span><span>{progress}%</span></div>
                        <div className="h-2 overflow-hidden rounded-full bg-muted" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={progress}>
                          <div className="h-full rounded-full bg-primary transition-[width]" style={{ width: `${progress}%` }} />
                        </div>
                      </div>
                    ) : null}
                  </ConciergeProfileDialogSection>

                  <ConciergeProfileDialogSection icon={History} title={labels.history}>
                    {expenses.length === 0 ? <p className="px-3 py-3 text-center text-xs text-muted-foreground">{labels.historyEmpty}</p> : (
                      <ol className="divide-y divide-border/60">
                        {expenses.map((item) => (
                          <li key={item.id} className="py-2 first:pt-0 last:pb-0">
                            <div className="flex flex-wrap items-center justify-between gap-2">
                              <div className="flex items-center gap-2"><Badge variant="outline" className={cn("rounded-full text-[10px]", statusTone(item.status))}>{labels[item.status]}</Badge><span className="text-xs font-medium">{expenseHeading(item).title}</span></div>
                              <span className="font-mono text-xs font-semibold">{formatMoney(item.amount_gross, item.currency)}</span>
                            </div>
                            <p className="mt-1 text-[11px] text-muted-foreground">{context?.patient?.display_name || service.patient_name || "—"} · {formatDate(item.submitted_at)}</p>
                            {expenseDecisionReason(item) ? (
                              <p className="mt-1 whitespace-pre-wrap break-words text-[11px]"><span className="text-muted-foreground">{labels.decisionReason}: </span>{expenseDecisionReason(item)}</p>
                            ) : null}
                            <div className="mt-2 flex flex-wrap items-center justify-between gap-2">
                              <p className="text-[10px] text-muted-foreground">{labels.submittedBy.replace("{name}", item.submitted_by.display_name)}</p>
                              {item.receipt ? (
                                <Button type="button" size="sm" variant="ghost" className="min-h-10 text-[11px] pointer-coarse:min-h-11 lg:pointer-fine:h-7 lg:pointer-fine:min-h-0" disabled={downloadingId === item.id} onClick={() => void download(item)}>
                                  {downloadingId === item.id ? <LoaderCircle className="animate-spin" /> : <Download />}{labels.download}
                                </Button>
                              ) : <Badge variant="outline" className="rounded-full text-[10px]">{labels.noDocument}</Badge>}
                            </div>
                          </li>
                        ))}
                      </ol>
                    )}
                  </ConciergeProfileDialogSection>
                </div>

                <div className="space-y-3 lg:sticky lg:top-0">
                  <ConciergeProfileDialogSection icon={Wallet} title={labels.expense}>
                    <div className="grid gap-3 sm:grid-cols-2">
                      <ConciergeField label={labels.vendor} className="sm:col-span-2">
                        <Input
                          value={vendor}
                          list={vendorListId}
                          maxLength={255}
                          required
                          autoComplete="off"
                          placeholder={labels.vendorPlaceholder}
                          onChange={(event) => {
                            setVendor(event.target.value);
                            setFormError("");
                          }}
                        />
                        <datalist id={vendorListId}>
                          {vendorOptions.map((option) => <option key={option.id} value={option.value} />)}
                        </datalist>
                      </ConciergeField>
                      <ConciergeField label={labels.expenseDate}><GuardedDateInput value={expenseDate} max={todayInputValue()} required onRefusedChange={setExpenseDateRefused} onChange={(event) => setExpenseDate(event.target.value)} /></ConciergeField>
                      <ConciergeField label={labels.currency}><Input readOnly value={currency} /></ConciergeField>
                      <div className="grid gap-3 sm:col-span-2 sm:grid-cols-2">
                      <ConciergeField label={labels.gross}><Input inputMode="decimal" value={amountSource === "gross" ? grossInput : moneyInputText(amountGross)} placeholder="0,00" required onChange={(event) => { setKeptAmounts(null); setAmountSource("gross"); setGrossInput(event.target.value); }} /></ConciergeField>
                      <ConciergeField label={labels.vat}>
                        <div className="relative">
                          <Input className="pr-8" inputMode="decimal" placeholder={keptAmounts && !vatRate ? "—" : "19"} value={vatRate} required={!keptAmounts} onChange={(event) => { setKeptAmounts(null); setVatRate(event.target.value); }} />
                          <span className="pointer-events-none absolute inset-y-0 right-3 flex items-center text-sm text-muted-foreground">%</span>
                        </div>
                      </ConciergeField>
                        <div className="grid grid-cols-3 gap-2 sm:order-2 sm:self-end" role="group" aria-label={labels.vat}>
                          {QUICK_EXPENSE_VAT_RATES.map((rate) => (
                            <button
                              key={rate}
                              type="button"
                              aria-pressed={vatRate === rate}
                              disabled={submitting}
                              className={cn("h-9 rounded-md border border-input bg-field px-2 font-mono text-sm text-foreground outline-none transition-colors focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/30 disabled:opacity-60 pointer-coarse:h-12", vatRate === rate && "border-primary bg-primary/10 font-medium")}
                              onClick={() => { setKeptAmounts(null); setVatRate(rate); }}
                            >
                              {rate} %
                            </button>
                          ))}
                        </div>
                      <ConciergeField label={labels.net} className="sm:order-1"><Input inputMode="decimal" placeholder="0,00" value={amountSource === "net" ? netInput : moneyInputText(amountNet)} required onChange={(event) => { setKeptAmounts(null); setAmountSource("net"); setNetInput(event.target.value); }} /></ConciergeField>
                      </div>
                      <ConciergeField label={labels.paidBy} className="sm:col-span-2">
                        <NativeComboboxSelect className={selectClass} value={paidBy} onChange={(event) => setPaidBy(event.target.value as ConciergeExpensePayerChoice)}>
                          {cards.map((card) => <option key={card.id} value={`card:${card.id}`}>{payerCopy[lang].card}: {card.name}</option>)}
                          <option value="agency">{cards.length > 0 ? payerCopy[lang].account : labels.paidAgency}</option>
                          <option value="patient">{labels.paidPatient}</option>
                          {advanceLeft > 0 || paidBy === "advance" ? <option value="advance">{labels.paidAdvance} · {formatMoneyAmount(advanceLeft, currency)}</option> : null}
                          <option value="unpaid">{labels.unpaid}</option>
                        </NativeComboboxSelect>
                      </ConciergeField>
                      {paidBy === "patient" ? null : <BillingSuggestionChoice className="sm:col-span-2" value={suggestion} lang={lang} disabled={submitting} onChange={setSuggestion} />}
                      {overLimitTotal && context?.purchase ? (
                        <p role="status" data-testid="receipt-over-limit" className="flex items-start gap-2 rounded-lg sm:col-span-2 border border-amber-200 bg-amber-50 p-3 text-xs text-amber-800">
                          <AlertCircle className="size-4 shrink-0" />
                          {labels.limitExceeded
                            .replace("{total}", formatMoney(overLimitTotal, currency))
                            .replace("{limit}", formatMoney(context.purchase.limit, currency))}
                        </p>
                      ) : null}
                      <label className="inline-flex w-fit cursor-pointer items-center gap-2 px-0.5 py-1 text-xs font-medium text-foreground sm:col-span-2">
                        <input type="checkbox" className="size-4 rounded border-input accent-primary" checked={serviceDelivered} onChange={(event) => setServiceDelivered(event.target.checked)} />
                        <span>{labels.serviceDelivered}</span>
                      </label>
                      <ConciergeField label={labels.note} className="sm:col-span-2"><textarea className="min-h-24 w-full resize-y rounded-md border border-input bg-field px-3 py-2 text-base lg:text-sm pointer-coarse:text-base outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/30" value={note} maxLength={2000} placeholder={labels.notePlaceholder} onChange={(event) => setNote(event.target.value)} /></ConciergeField>
                    </div>
                  </ConciergeProfileDialogSection>

                  <ConciergeProfileDialogSection icon={Scale} title={labels.consequence}>
                    <dl className="divide-y divide-border/60">
                      {([
                        [labels.patientReceivable, consequence.patientReceivableGross],
                        ...(paidBy === "unpaid" ? [[labels.providerLiability, consequence.providerLiabilityGross] as const] : []),
                        ...(paidLabel ? [[paidLabel, consequence.companyPaidGross] as const] : []),
                      ] as const).map(([label, value]) => (
                        <div key={label} className="flex items-center justify-between gap-3 py-2">
                          <dt className="text-xs text-muted-foreground">
                            {label}
                            {label === labels.patientReceivable && consequence.patientReceivableAfterDelivery
                              ? <span className="block text-[11px]">{labels.afterDelivery}</span>
                              : null}
                            {label === labels.patientReceivable && suggestion === "agency" && paidBy !== "patient"
                              ? <span className="block text-[11px]">{labels.billingDecides}</span>
                              : null}
                          </dt>
                          <dd className="money text-xs font-semibold">{formatMoney(value, currency)}</dd>
                        </div>
                      ))}
                    </dl>
                  </ConciergeProfileDialogSection>

                  {formError ? <p role="alert" className="flex items-start gap-2 rounded-lg border border-amber-200 bg-amber-50 p-3 text-xs text-amber-800"><AlertCircle className="size-4 shrink-0" />{formError}</p> : null}
                  {error ? <p role="alert" className="flex items-start gap-2 rounded-lg border border-destructive/30 bg-destructive/5 p-3 text-xs text-destructive"><AlertCircle className="size-4 shrink-0" />{error}</p> : null}
                </div>
              </div>
            )}
          </ConciergeDialogBody>
          <div className="flex flex-col-reverse gap-2 border-t border-border/70 bg-card px-3 pt-2.5 pb-[max(0.625rem,var(--safe-area-bottom,env(safe-area-inset-bottom,0px)))] sm:flex-row sm:items-center sm:justify-end">
            <Button type="button" variant="outline" disabled={submitting} onClick={() => onOpenChange(false)}>{labels.cancel}</Button>
            <Button type="submit" disabled={submitting || loading || !context}>{submitting ? <LoaderCircle className="animate-spin" /> : <Upload />}{submitting ? labels.submitting : correcting ? labels.saveCorrection : labels.submit}</Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}
