import { useEffect, useRef, useState, type ChangeEvent, type FormEvent } from "react";
import { AlertCircle, Camera, FileText, LoaderCircle, Save, Upload, Wallet, X } from "lucide-react";

import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Dialog, DialogContent } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { ApiRequestError, apiFetch, clearApiCache } from "@/lib/api";
import { appDateKey } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import { formatMoneyAmount } from "@/lib/money";
import { cn } from "@/lib/utils";
import type { PatientSummary } from "@/pages/patients/model/list-model";

import {
  ConciergeDialogBody,
  ConciergeDialogHeader,
  ConciergeField,
  conciergeDialogContentClassName,
} from "./dialog-layout";
import { getTaskExpenseContext, uploadTaskExpense } from "./expense-receipt-api";
import { getMyExpenses } from "./my-expenses-api";
import {
  conciergeExpenseSubmitErrorMessage,
  validateConciergeExpenseReceiptFile,
  type ConciergeExpenseContext,
  type ConciergeExpenseSubmitInput,
  type ReceiptFileValidationError,
} from "./expense-receipt-model";
import {
  CONCIERGE_TASK_SERVICE_TYPES,
  conciergeTaskErrorMessage,
  conciergeTaskServiceTypeLabel,
  saveConciergeTaskWorkLog,
  type ConciergeTask,
  type ConciergeTaskServiceType,
} from "./model";
import {
  QUICK_EXPENSE_COMMENT_MAX,
  QUICK_EXPENSE_VENDOR_MAX,
  QUICK_EXPENSE_VAT_RATES,
  quickExpenseAmounts,
  quickExpenseTaskTitle,
  type QuickExpenseVatRate,
} from "./quick-expense-model";

const copy = {
  de: {
    title: "Schnelle Ausgabe",
    patient: "Patient",
    patientPlaceholder: "Patient auswählen",
    patientSearch: "Patient suchen",
    type: "Art",
    amount: "Betrag",
    vendor: "Wo bezahlt",
    receipt: "Beleg",
    camera: "Foto aufnehmen",
    retake: "Neu aufnehmen",
    chooseFile: "Datei wählen",
    removeFile: "Beleg entfernen",
    documentMissing: "Kein Dokument vorhanden",
    fileRequired: "Bitte einen Beleg auswählen.",
    fileTooLarge: "Die Datei ist leer oder größer als 25 MB.",
    fileUnsupported: "Nur PDF-, JPEG-, PNG- oder WEBP-Dateien sind erlaubt.",
    paidBy: "Bezahlt von",
    paidSelf: "Selbst bezahlt",
    paidAdvance: "Aus GMED-Vorschuss",
    paidPatient: "Patient",
    paidAgency: "GMED / Agentur",
    unpaid: "Noch nicht bezahlt",
    comment: "Kommentar",
    order: "Auftrag",
    pickOrder: "Bitte den Auftrag auswählen.",
    save: "Speichern",
    saving: "Wird gespeichert",
    cancel: "Schließen",
    incomplete: "Bitte Patient, Art, Betrag und Ort der Zahlung angeben. Fügen Sie einen Beleg hinzu oder markieren Sie, dass kein Dokument vorhanden ist.",
    taskFailed: "Aufgabe nicht erstellt",
    workLogFailed: "Aufgabe erstellt, Art der Leistung nicht gespeichert",
    contextFailed: "Aufgabe erstellt, Daten für die Ausgabe nicht geladen",
    expenseFailed: "Aufgabe erstellt, Ausgabe nicht gespeichert",
    failed: "Speichern fehlgeschlagen.",
  },
  ru: {
    title: "Быстрый расход",
    patient: "Пациент",
    patientPlaceholder: "Выберите пациента",
    patientSearch: "Поиск пациента",
    type: "Тип",
    amount: "Сумма",
    vendor: "Где оплачено",
    receipt: "Чек",
    camera: "Сфотографировать",
    retake: "Переснять",
    chooseFile: "Выбрать файл",
    removeFile: "Убрать чек",
    documentMissing: "Документа нет",
    fileRequired: "Выберите подтверждающий документ.",
    fileTooLarge: "Файл пустой или превышает 25 МБ.",
    fileUnsupported: "Разрешены только PDF, JPEG, PNG и WEBP.",
    paidBy: "Кто оплатил",
    paidSelf: "Оплатил сам",
    paidAdvance: "Из выданных GMED",
    paidPatient: "Пациент",
    paidAgency: "GMED / агентство",
    unpaid: "Ещё не оплачено",
    comment: "Комментарий",
    order: "Заказ",
    pickOrder: "Выберите заказ.",
    save: "Сохранить",
    saving: "Сохранение",
    cancel: "Закрыть",
    incomplete: "Укажите пациента, тип, сумму и где оплачено. Добавьте чек или отметьте, что документа нет.",
    taskFailed: "Задача не создана",
    workLogFailed: "Задача создана, тип услуги не сохранён",
    contextFailed: "Задача создана, данные для расхода не загружены",
    expenseFailed: "Задача создана, расход не сохранён",
    failed: "Не удалось сохранить.",
  },
} as const;

type Labels = (typeof copy)[Lang];
type PaidBy = ConciergeExpenseSubmitInput["paidBy"];
type QuickExpenseOrder = { id: string; order_number: string; currency: string; status: string };
/** The task context also lists the orders a receipt may go to; the shared type does not name them. */
type QuickExpenseContext = ConciergeExpenseContext & { eligible_orders?: QuickExpenseOrder[] };
type PatientOption = { id: string; name: string; pid: string };

const PAID_BY_OPTIONS: Array<{ value: PaidBy; label: keyof Labels }> = [
  { value: "submitter", label: "paidSelf" },
  { value: "patient", label: "paidPatient" },
  { value: "agency", label: "paidAgency" },
  { value: "unpaid", label: "unpaid" },
];

const choiceClass =
  "flex min-h-12 w-full items-center justify-center rounded-md border border-input bg-field px-2 py-2 text-center text-sm leading-tight text-foreground outline-none transition-colors focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/30 disabled:opacity-60";
const choiceActiveClass = "border-primary bg-primary/10 font-medium";
const textAreaClass =
  "min-h-20 w-full resize-y rounded-md border border-input bg-field px-3 py-2 text-base text-foreground outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/30";

function fileErrorText(error: ReceiptFileValidationError | null, labels: Labels) {
  if (error === "required") return labels.fileRequired;
  if (error === "too_large") return labels.fileTooLarge;
  if (error === "unsupported_type") return labels.fileUnsupported;
  return "";
}

/** The request may have reached the server: no status, or a server-side failure. */
function outcomeUnknown(error: unknown) {
  if (!(error instanceof ApiRequestError)) return true;
  return typeof error.status !== "number" || error.status >= 500;
}

export type QuickExpenseDialogProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** The concierge himself: the new task is assigned to him. */
  currentUserId: string;
  lang: Lang;
  onSaved?: (taskId: string) => void;
  /** The card was closed after its task was created but before the receipt was saved. */
  onDiscarded?: () => void;
  /** Opened from an order: the patient is set and the task joins that order. */
  initialPatientId?: string;
  initialPatientName?: string;
  initialOrderId?: string;
};

export function QuickExpenseDialog({
  open,
  onOpenChange,
  currentUserId,
  lang,
  onSaved,
  onDiscarded,
  initialPatientId,
  initialPatientName,
  initialOrderId,
}: QuickExpenseDialogProps) {
  const labels = copy[lang];
  const cameraInputRef = useRef<HTMLInputElement>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);
  const taskRequestIdRef = useRef("");
  const expenseRequestIdRef = useRef("");
  const taskIdRef = useRef<string | null>(null);
  const taskBodyRef = useRef<Record<string, unknown> | null>(null);
  const taskOrderIdRef = useRef<string | null>(null);
  const contextRef = useRef<QuickExpenseContext | null>(null);
  const orderChoicesRef = useRef<QuickExpenseOrder[]>([]);

  const [patients, setPatients] = useState<PatientOption[]>([]);
  const [patientId, setPatientId] = useState("");
  const [patientLocked, setPatientLocked] = useState(false);
  const [type, setType] = useState<ConciergeTaskServiceType | null>(null);
  const [grossInput, setGrossInput] = useState("");
  const [vendor, setVendor] = useState("");
  const [file, setFile] = useState<File | null>(null);
  const [previewUrl, setPreviewUrl] = useState<string | null>(null);
  const [documentMissing, setDocumentMissing] = useState(false);
  const [fileError, setFileError] = useState<ReceiptFileValidationError | null>(null);
  const [paidBy, setPaidBy] = useState<PaidBy>("submitter");
  const paidByTouchedRef = useRef(false);
  const [advanceBalance, setAdvanceBalance] = useState<string | null>(null);
  const [vatRate, setVatRate] = useState<QuickExpenseVatRate>("19");
  const [comment, setComment] = useState("");
  const [orderChoices, setOrderChoices] = useState<QuickExpenseOrder[]>([]);
  const [orderId, setOrderId] = useState("");
  const [saving, setSaving] = useState(false);
  const [progress, setProgress] = useState(0);
  const [error, setError] = useState("");
  const [currency, setCurrency] = useState("EUR");

  useEffect(() => {
    if (!open) return;
    taskRequestIdRef.current = crypto.randomUUID();
    expenseRequestIdRef.current = crypto.randomUUID();
    taskIdRef.current = null;
    taskBodyRef.current = null;
    taskOrderIdRef.current = null;
    contextRef.current = null;
    orderChoicesRef.current = [];
    setPatientId(initialPatientId ?? "");
    setPatientLocked(Boolean(initialPatientId));
    setType(null);
    setGrossInput("");
    setVendor("");
    setFile(null);
    setDocumentMissing(false);
    setFileError(null);
    setPaidBy("submitter");
    paidByTouchedRef.current = false;
    setAdvanceBalance(null);
    setVatRate("19");
    setComment("");
    setOrderChoices([]);
    setOrderId("");
    setProgress(0);
    setError("");
    setCurrency("EUR");
  }, [initialPatientId, open]);

  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    void apiFetch<PatientSummary[]>("/patients?active_only=true", { cacheTtlMs: 30_000 })
      .catch(() => [] as PatientSummary[])
      .then((rows) => {
        if (cancelled) return;
        setPatients(rows.map((patient) => ({
          id: patient.id,
          name: [patient.first_name, patient.last_name].filter(Boolean).join(" ") || patient.patient_id,
          pid: patient.patient_id,
        })).sort((left, right) => left.name.localeCompare(right.name)));
      });
    return () => { cancelled = true; };
  }, [open]);

  // Whoever has GMED's money in his hands usually pays with it.
  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    void getMyExpenses()
      .catch(() => null)
      .then((response) => {
        const advance = response?.advances?.find((row) => row.currency === "EUR");
        if (cancelled || !advance) return;
        setAdvanceBalance(advance.balance);
        if (Number(advance.balance) > 0 && !paidByTouchedRef.current) setPaidBy("advance");
      });
    return () => { cancelled = true; };
  }, [open]);

  useEffect(() => {
    if (!file) {
      setPreviewUrl(null);
      return;
    }
    const url = URL.createObjectURL(file);
    setPreviewUrl(url);
    return () => URL.revokeObjectURL(url);
  }, [file]);

  function resetFileInputs() {
    if (cameraInputRef.current) cameraInputRef.current.value = "";
    if (fileInputRef.current) fileInputRef.current.value = "";
  }

  function chooseFile(event: ChangeEvent<HTMLInputElement>) {
    const next = event.target.files?.[0] ?? null;
    const validation = validateConciergeExpenseReceiptFile(next);
    setFileError(validation);
    setFile(validation ? null : next);
    if (!validation && next) setDocumentMissing(false);
    setError("");
  }

  function removeFile() {
    setFile(null);
    setFileError(null);
    resetFileInputs();
  }

  async function save(event: FormEvent) {
    event.preventDefault();
    if (saving) return;
    const amounts = quickExpenseAmounts(grossInput, vatRate);
    const vendorName = vendor.trim();
    const fileProblem = documentMissing ? null : validateConciergeExpenseReceiptFile(file);
    if (!patientId || !type || !amounts || !vendorName || fileProblem) {
      setFileError(fileProblem);
      setError(labels.incomplete);
      return;
    }
    setSaving(true);
    setProgress(0);
    setError("");
    let failure: string = labels.taskFailed;
    let expenseStep = false;
    try {
      if (!taskIdRef.current) {
        // A retry after an unanswered request repeats the same body, so the
        // server answers with the task it already created.
        const body = taskBodyRef.current ?? {
          request_id: taskRequestIdRef.current,
          kind: "task",
          title: quickExpenseTaskTitle(type, lang, vendorName, comment),
          note: null,
          concierge_service_id: null,
          due_at: null,
          starts_at: null,
          ends_at: null,
          location: null,
          priority: "normal",
          assigned_to: currentUserId,
          reminder_at: null,
          task_audience: "internal",
          patient_id: patientId,
          ...(initialOrderId && patientId === initialPatientId ? { order_id: initialOrderId } : {}),
          provider_id: null,
          project_id: null,
          external_assignee_type: null,
          external_assignee_name: null,
          external_assignee_phone: null,
          external_assignee_email: null,
        };
        try {
          const saved = await apiFetch<ConciergeTask>("/concierge-operational-items", {
            method: "POST",
            body: JSON.stringify(body),
          });
          taskIdRef.current = saved.id;
          taskOrderIdRef.current = saved.order_id ?? null;
          taskBodyRef.current = body;
          setPatientLocked(true);
          clearApiCache("/concierge-operational-items");
        } catch (createError) {
          if (outcomeUnknown(createError)) {
            taskBodyRef.current = body;
            setPatientLocked(true);
          } else {
            taskBodyRef.current = null;
          }
          throw createError;
        }
      }
      const taskId = taskIdRef.current;

      failure = labels.workLogFailed;
      await saveConciergeTaskWorkLog(taskId, {
        service_type: type,
        details: null,
        work_summary: comment.trim().slice(0, QUICK_EXPENSE_COMMENT_MAX) || null,
        spent_minutes: null,
        mileage_km: null,
      });

      failure = labels.contextFailed;
      if (!contextRef.current) {
        const context: QuickExpenseContext = await getTaskExpenseContext(taskId);
        contextRef.current = context;
        const taskCurrency = (context.task?.currency || "EUR").toUpperCase();
        setCurrency(taskCurrency);
        const choices = taskOrderIdRef.current || context.mapped_order
          ? []
          : (context.eligible_orders ?? []).filter((order) => order.currency.toUpperCase() === taskCurrency);
        orderChoicesRef.current = choices.length > 1 ? choices : [];
        setOrderChoices(orderChoicesRef.current);
      }
      if (orderChoicesRef.current.length > 1 && !orderChoicesRef.current.some((order) => order.id === orderId)) {
        setError(labels.pickOrder);
        return;
      }

      failure = labels.expenseFailed;
      expenseStep = true;
      await uploadTaskExpense(taskId, {
        requestId: expenseRequestIdRef.current,
        orderId: orderChoicesRef.current.length > 1 ? orderId : null,
        orderLeistungId: null,
        vendor: vendorName,
        expenseDate: appDateKey(),
        amountNet: amounts.net,
        amountVat: amounts.vat,
        amountGross: amounts.gross,
        currency: contextRef.current.task?.currency || "EUR",
        paidBy,
        serviceDelivered: true,
        note: comment.trim() || null,
        documentMissing,
        file: documentMissing ? null : file,
      }, setProgress);
      clearApiCache(`/tasks/${taskId}/expenses`);
      clearApiCache("/concierge-operational-items");
      resetFileInputs();
      taskIdRef.current = null;
      onSaved?.(taskId);
      onOpenChange(false);
    } catch (saveError) {
      // Without an HTTP answer there is only a technical English message.
      const answered = saveError instanceof ApiRequestError && typeof saveError.status === "number";
      const detail = !answered
        ? ""
        : expenseStep
          ? conciergeExpenseSubmitErrorMessage(saveError, lang, labels.failed)
          : conciergeTaskErrorMessage(saveError, lang, labels.failed);
      setError(detail ? `${failure}: ${detail}` : `${failure}.`);
    } finally {
      setSaving(false);
    }
  }

  // The task exists only to carry this receipt. Closing the card before the
  // receipt is saved takes the task away again; the server keeps a task that
  // already has a receipt, so a save whose answer was lost is never undone.
  const close = () => {
    const orphanTaskId = taskIdRef.current;
    taskIdRef.current = null;
    onOpenChange(false);
    if (!orphanTaskId) return;
    void apiFetch(`/concierge-operational-items/${orphanTaskId}/delete`, { method: "POST" })
      .catch(() => undefined)
      .finally(() => {
        clearApiCache("/concierge-operational-items");
        onDiscarded?.();
      });
  };

  return (
    <Dialog open={open} onOpenChange={(nextOpen) => {
      if (saving) return;
      if (nextOpen) onOpenChange(true);
      else close();
    }}>
      <DialogContent className={cn(conciergeDialogContentClassName, "sm:w-[calc(100vw-2rem)] sm:max-w-md")}>
        <ConciergeDialogHeader icon={Wallet} title={labels.title} />
        <form className="flex min-h-0 flex-col" onSubmit={(event) => void save(event)}>
          <ConciergeDialogBody className="space-y-4">
            <ConciergeField label={labels.patient}>
              <NativeComboboxSelect
                className="h-12 text-base"
                value={patientId}
                disabled={patientLocked || saving}
                searchPlaceholder={labels.patientSearch}
                onChange={(event) => {
                  setPatientId(event.target.value);
                  setError("");
                }}
              >
                <option value="">{labels.patientPlaceholder}</option>
                {initialPatientId && !patients.some((patient) => patient.id === initialPatientId) ? (
                  <option value={initialPatientId}>{initialPatientName || initialPatientId}</option>
                ) : null}
                {patients.map((patient) => (
                  <option key={patient.id} value={patient.id} data-search-text={`${patient.name} ${patient.pid}`}>
                    {patient.name}
                  </option>
                ))}
              </NativeComboboxSelect>
            </ConciergeField>

            <div className="grid gap-1 text-xs text-muted-foreground" role="group" aria-label={labels.type}>
              <span className="font-mono font-medium">{labels.type}</span>
              <div className="grid grid-cols-2 gap-2">
                {CONCIERGE_TASK_SERVICE_TYPES.map((value, index) => (
                  <button
                    key={value}
                    type="button"
                    aria-pressed={type === value}
                    disabled={saving}
                    className={cn(
                      choiceClass,
                      type === value && choiceActiveClass,
                      index === CONCIERGE_TASK_SERVICE_TYPES.length - 1
                        && CONCIERGE_TASK_SERVICE_TYPES.length % 2 === 1
                        && "col-span-2",
                    )}
                    onClick={() => {
                      setType(value);
                      setError("");
                    }}
                  >
                    {conciergeTaskServiceTypeLabel(value, lang)}
                  </button>
                ))}
              </div>
            </div>

            <ConciergeField label={labels.amount}>
              <div className="relative">
                <Input
                  className="h-14 pr-14 font-mono text-2xl md:text-2xl"
                  inputMode="decimal"
                  autoComplete="off"
                  placeholder="0,00"
                  value={grossInput}
                  disabled={saving}
                  onChange={(event) => {
                    setGrossInput(event.target.value);
                    setError("");
                  }}
                />
                <span className="pointer-events-none absolute inset-y-0 right-3 flex items-center font-mono text-sm text-muted-foreground">{currency}</span>
              </div>
            </ConciergeField>

            <ConciergeField label={labels.vendor}>
              <Input
                className="h-12 text-base md:text-base"
                value={vendor}
                maxLength={QUICK_EXPENSE_VENDOR_MAX}
                disabled={saving}
                onChange={(event) => {
                  setVendor(event.target.value);
                  setError("");
                }}
              />
            </ConciergeField>

            <div className="grid gap-2 text-xs text-muted-foreground">
              <span className="font-mono font-medium">{labels.receipt}</span>
              <input ref={cameraInputRef} className="sr-only" type="file" accept="image/jpeg,image/png,image/webp" capture="environment" tabIndex={-1} onChange={chooseFile} />
              <input ref={fileInputRef} className="sr-only" type="file" accept="application/pdf,image/jpeg,image/png,image/webp,.pdf,.jpg,.jpeg,.png,.webp" tabIndex={-1} onChange={chooseFile} />
              <div className="grid grid-cols-[minmax(0,1fr)_auto] gap-2">
                <Button type="button" variant="outline" className="h-12 text-base" disabled={documentMissing || saving} onClick={() => cameraInputRef.current?.click()}>
                  <Camera />{file ? labels.retake : labels.camera}
                </Button>
                <Button type="button" variant="outline" className="h-12" disabled={documentMissing || saving} aria-label={labels.chooseFile} title={labels.chooseFile} onClick={() => fileInputRef.current?.click()}>
                  <Upload />
                </Button>
              </div>
              {file && previewUrl ? (
                <div className="flex items-center gap-3 rounded-lg bg-muted/20 p-2">
                  {file.type.startsWith("image/") ? (
                    <img src={previewUrl} alt={file.name} className="size-20 shrink-0 rounded-md object-cover" />
                  ) : (
                    <div className="flex size-20 shrink-0 items-center justify-center rounded-md bg-card"><FileText className="size-6 text-foreground" /></div>
                  )}
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-sm font-medium text-foreground">{file.name}</p>
                    <p className="font-mono text-[11px]">{(file.size / 1024).toFixed(1)} KB</p>
                  </div>
                  <Button type="button" variant="ghost" className="size-11 shrink-0 p-0" disabled={saving} aria-label={labels.removeFile} title={labels.removeFile} onClick={removeFile}>
                    <X />
                  </Button>
                </div>
              ) : null}
              <label className="flex min-h-11 cursor-pointer items-center gap-3 text-sm text-foreground">
                <input
                  type="checkbox"
                  className="size-5 rounded border-input accent-primary"
                  checked={documentMissing}
                  disabled={saving}
                  onChange={(event) => {
                    const checked = event.target.checked;
                    setDocumentMissing(checked);
                    setFileError(null);
                    setError("");
                    if (checked) removeFile();
                  }}
                />
                <span>{labels.documentMissing}</span>
              </label>
              {fileError ? (
                <p role="alert" className="flex items-start gap-1.5 text-xs text-destructive"><AlertCircle className="mt-0.5 size-3.5 shrink-0" />{fileErrorText(fileError, labels)}</p>
              ) : null}
            </div>

            <div className="grid gap-1 text-xs text-muted-foreground" role="group" aria-label={lang === "de" ? "MwSt." : "НДС"}>
              <span className="font-mono font-medium">{lang === "de" ? "MwSt." : "НДС"}</span>
              <div className="grid grid-cols-3 gap-2">
                {QUICK_EXPENSE_VAT_RATES.map((rate) => (
                  <button
                    key={rate}
                    type="button"
                    aria-pressed={vatRate === rate}
                    disabled={saving}
                    className={cn(choiceClass, "font-mono", vatRate === rate && choiceActiveClass)}
                    onClick={() => setVatRate(rate)}
                  >
                    {rate} %
                  </button>
                ))}
              </div>
            </div>

            <div className="grid gap-1 text-xs text-muted-foreground" role="group" aria-label={labels.paidBy}>
              <span className="font-mono font-medium">{labels.paidBy}</span>
              <div className="grid grid-cols-2 gap-2">
                {advanceBalance !== null ? (
                  <button
                    type="button"
                    aria-pressed={paidBy === "advance"}
                    disabled={saving}
                    className={cn(choiceClass, "col-span-2 flex-wrap gap-x-2", paidBy === "advance" && choiceActiveClass)}
                    onClick={() => {
                      paidByTouchedRef.current = true;
                      setPaidBy("advance");
                    }}
                  >
                    {labels.paidAdvance}
                    <span className="money">{formatMoneyAmount(advanceBalance, "EUR")}</span>
                  </button>
                ) : null}
                {PAID_BY_OPTIONS.map((option) => (
                  <button
                    key={option.value}
                    type="button"
                    aria-pressed={paidBy === option.value}
                    disabled={saving}
                    className={cn(choiceClass, paidBy === option.value && choiceActiveClass)}
                    onClick={() => {
                      paidByTouchedRef.current = true;
                      setPaidBy(option.value);
                    }}
                  >
                    {labels[option.label]}
                  </button>
                ))}
              </div>
            </div>

            <ConciergeField label={labels.comment}>
              <textarea
                className={textAreaClass}
                value={comment}
                maxLength={QUICK_EXPENSE_COMMENT_MAX}
                disabled={saving}
                onChange={(event) => setComment(event.target.value)}
              />
            </ConciergeField>

            {orderChoices.length > 1 ? (
              <div className="grid gap-1 text-xs text-muted-foreground" role="group" aria-label={labels.order}>
                <span className="font-mono font-medium">{labels.order}</span>
                <div className="grid grid-cols-2 gap-2">
                  {orderChoices.map((order) => (
                    <button
                      key={order.id}
                      type="button"
                      aria-pressed={orderId === order.id}
                      disabled={saving}
                      className={cn(choiceClass, "font-mono", orderId === order.id && choiceActiveClass)}
                      onClick={() => {
                        setOrderId(order.id);
                        setError("");
                      }}
                    >
                      {order.order_number}
                    </button>
                  ))}
                </div>
              </div>
            ) : null}

            {saving && progress > 0 ? (
              <div className="h-2 overflow-hidden rounded-full bg-muted" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={progress}>
                <div className="h-full rounded-full bg-primary transition-[width]" style={{ width: `${progress}%` }} />
              </div>
            ) : null}
            {error ? (
              <p role="alert" className="flex items-start gap-2 rounded-lg border border-destructive/30 bg-destructive/5 p-3 text-sm text-destructive"><AlertCircle className="mt-0.5 size-4 shrink-0" />{error}</p>
            ) : null}
          </ConciergeDialogBody>
          <div className="flex flex-col-reverse gap-2 border-t border-border/70 bg-card px-3 pt-2.5 pb-[max(0.625rem,var(--safe-area-bottom,env(safe-area-inset-bottom,0px)))] sm:flex-row sm:items-center sm:justify-end">
            <Button type="button" variant="outline" className="h-12 text-base sm:h-11" disabled={saving} onClick={close}>{labels.cancel}</Button>
            <Button type="submit" className="h-12 text-base sm:h-11" disabled={saving}>
              {saving ? <LoaderCircle className="animate-spin" /> : <Save />}{saving ? labels.saving : labels.save}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}
