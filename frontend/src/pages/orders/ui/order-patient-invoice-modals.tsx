import { useEffect, useRef, useState, type FormEvent } from "react";
import {
  AlertTriangle,
  Banknote,
  CheckCircle2,
  Download,
  ExternalLink,
  FileSearch,
  LoaderCircle,
  Trash2,
} from "lucide-react";

import { PdfPreview } from "@/components/pdf-pages-preview";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { MoneyInput } from "@/components/ui/money-input";
import { SectionHeading } from "@/components/ui/section-heading";
import { toast } from "@/components/ui/toast";
import {
  Banner,
  Field,
  selectClass as shellSelectClassName,
  textareaClass as shellTextareaClassName,
} from "@/components/ui-shell";
import { clearApiCache } from "@/lib/api";
import { appDateKey } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import {
  formatMoneyAmount,
  moneyInputMessage,
  moneyInputProblem,
  parseMoneyInput,
} from "@/lib/money";
import { cn } from "@/lib/utils";
import { invoiceBillsEstimate } from "@/pages/invoices/model/invoice-model";
import {
  createInvoicePayment,
  deleteInvoiceDraft,
  fetchInvoicePdfBlob,
  updateInvoiceStatus,
} from "@/pages/invoices/data/invoice-api";
import { paymentMethodLabel } from "@/pages/invoices/model/document-terms";
import {
  invoiceConfirmationField,
  localizeInvoiceError,
} from "@/pages/invoices/model/invoice-errors";
import { paymentOverpayment } from "@/pages/invoices/model/overpayment";
import { INVOICE_PAYMENT_METHODS } from "@/pages/invoices/model/payment-correction";
import type { InvoiceItem } from "@/pages/invoices/model/types";
import { GuardedDateInput } from "@/pages/invoices/ui/guarded-date-input";
import { ReleaseDueDateField } from "@/pages/invoices/ui/release-due-date-field";

const RELEASE_PRIMARY_CLASS =
  "bg-emerald-600 text-white hover:bg-emerald-700 dark:bg-emerald-600 dark:hover:bg-emerald-500";

function formatEditableAmount(value: unknown): string {
  const num = Number(value ?? 0);
  if (!Number.isFinite(num) || num <= 0) return "";
  return num.toFixed(2).replace(".", ",");
}

function isStandalonePwa(): boolean {
  return (
    (typeof window !== "undefined" &&
      typeof window.matchMedia === "function" &&
      window.matchMedia("(display-mode: standalone)").matches) ||
    Boolean(
      typeof window !== "undefined" &&
        (window.navigator as Navigator & { standalone?: boolean }).standalone,
    )
  );
}

function triggerBlobDownload(blob: Blob, filename: string) {
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = filename;
  document.body.appendChild(link);
  link.click();
  link.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), 60_000);
}

export async function downloadOrderInvoicePdf(invoiceId: string, invoiceNumber?: string | null) {
  const filename = invoiceNumber ? `${invoiceNumber}.pdf` : `invoice-${invoiceId.slice(0, 8)}.pdf`;
  const blob = await fetchInvoicePdfBlob(invoiceId);
  triggerBlobDownload(blob, filename);
}

export async function openOrderInvoicePdf(invoiceId: string, invoiceNumber?: string | null) {
  const filename = invoiceNumber ? `${invoiceNumber}.pdf` : `invoice-${invoiceId.slice(0, 8)}.pdf`;
  const tab = isStandalonePwa() ? null : window.open("", "_blank");
  if (tab) tab.opener = null;
  try {
    const blob = await fetchInvoicePdfBlob(invoiceId);
    const pdf = blob.type === "application/pdf" ? blob : new Blob([blob], { type: "application/pdf" });
    if (tab && !tab.closed) {
      const url = URL.createObjectURL(pdf);
      try {
        tab.location.replace(url);
        window.setTimeout(() => URL.revokeObjectURL(url), 60_000);
      } catch {
        URL.revokeObjectURL(url);
        tab.close();
        triggerBlobDownload(pdf, filename);
      }
    } else {
      triggerBlobDownload(pdf, filename);
    }
  } catch (error) {
    tab?.close();
    throw error;
  }
}

/**
 * In-place release/issue dialog for a draft patient invoice right inside an Order.
 * Mirrors the release flow in `/invoices`, including due date defaults and
 * server confirmation warnings (minor recipient, other payer, etc.).
 */
export function OrderInvoiceReleaseDialog({
  invoice,
  currency,
  lang,
  onClose,
  onReleased,
}: {
  invoice: InvoiceItem | null;
  currency: string;
  lang: Lang;
  onClose: () => void;
  onReleased: (released: InvoiceItem) => void;
}) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const [dueDate, setDueDate] = useState("");
  const [notes, setNotes] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [confirmation, setConfirmation] = useState<{
    field: string;
    message: string;
    confirmed: Record<string, boolean>;
  } | null>(null);
  const inFlight = useRef(false);

  useEffect(() => {
    if (!invoice) return;
    setDueDate(invoice.due_date ? String(invoice.due_date).slice(0, 10) : "");
    setNotes(invoice.notes ?? "");
    setError(null);
    setConfirmation(null);
    setBusy(false);
    inFlight.current = false;
  }, [invoice?.id]);

  const invCurrency = invoice?.currency || currency;

  async function submitRelease(confirmed: Record<string, boolean> = {}) {
    if (!invoice || inFlight.current) return;
    inFlight.current = true;
    setBusy(true);
    setError(null);
    setConfirmation(null);
    try {
      const updated = await updateInvoiceStatus(invoice.id, {
        status: "sent",
        due_date: dueDate || null,
        notes: notes.trim() || null,
        ...confirmed,
      });
      clearApiCache("/invoices");
      clearApiCache("/orders");
      const num = updated.invoice_number ? ` ${updated.invoice_number}` : "";
      toast.success(
        de ? `Rechnung${num} wurde ausgestellt.` : `Счёт${num} выставлен.`,
        6000,
      );
      onReleased(updated);
      onClose();
    } catch (cause: unknown) {
      const field = invoiceConfirmationField(cause);
      if (field && !confirmed[field]) {
        setConfirmation({
          field,
          message: localizeInvoiceError(
            cause,
            lang,
            tx("Не удалось выставить счёт.", "Rechnung konnte nicht ausgestellt werden."),
            invCurrency,
          ),
          confirmed,
        });
      } else {
        setError(
          localizeInvoiceError(
            cause,
            lang,
            tx("Не удалось выставить счёт.", "Rechnung konnte nicht ausgestellt werden."),
            invCurrency,
          ),
        );
      }
    } finally {
      inFlight.current = false;
      setBusy(false);
    }
  }

  function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    void submitRelease();
  }

  return (
    <Dialog
      open={Boolean(invoice)}
      onOpenChange={(open) => {
        if (!open && !busy) onClose();
      }}
    >
      <DialogContent className="sm:max-w-lg">
        <form onSubmit={handleSubmit} className="space-y-4">
          <DialogHeader>
            <DialogTitle>
              <SectionHeading icon={CheckCircle2}>
                {tx("Выставить счёт", "Rechnung ausstellen")}
              </SectionHeading>
            </DialogTitle>
            <DialogDescription>
              {tx(
                "Счёту будет присвоен официальный номер и зафиксирован PDF-документ. После выставления позиции счёта редактировать нельзя.",
                "Die Rechnung erhält eine fortlaufende Nummer und wird festgeschrieben. Positionen können danach nicht mehr geändert werden.",
              )}
            </DialogDescription>
          </DialogHeader>

          {invoice ? (
            <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border/60 bg-muted/25 px-3 py-2 text-xs">
              <div className="min-w-0 space-y-0.5">
                <div className="font-medium text-foreground">
                  {invoice.quote_number && invoiceBillsEstimate(invoice)
                    ? `${tx("По смете", "Zu KV")} ${invoice.quote_number}`
                    : tx("Черновик счёта", "Rechnungsentwurf")}
                </div>
                {invoice.payer?.contact_name ? (
                  <div className="text-muted-foreground">
                    {tx("Получатель", "Empfänger")}: {invoice.payer.contact_name}
                  </div>
                ) : null}
              </div>
              <div className="font-mono text-base font-semibold tabular-nums text-foreground">
                {formatMoneyAmount(invoice.total_gross, invCurrency)}
              </div>
            </div>
          ) : null}

          <Field
            htmlFor="order-invoice-release-due-date"
            label={tx("Оплатить до", "Fällig am")}
          >
            <ReleaseDueDateField
              value={dueDate}
              onChange={setDueDate}
              disabled={busy}
              ariaLabel={tx("Оплатить до", "Fällig am")}
            />
          </Field>

          <Field
            htmlFor="order-invoice-release-notes"
            label={tx("Примечание в счёте (печатается в PDF)", "Hinweis auf der Rechnung (wird gedruckt)")}
          >
            <textarea
              id="order-invoice-release-notes"
              rows={2}
              value={notes}
              disabled={busy}
              onChange={(event) => setNotes(event.target.value)}
              className={cn(shellTextareaClassName, "min-h-16")}
            />
          </Field>

          {error ? (
            <Banner tone="error" withIcon>
              {error}
            </Banner>
          ) : null}

          {confirmation ? (
            <div
              role="alert"
              className="space-y-2.5 rounded-lg border border-amber-300 bg-amber-50 p-3 text-xs text-amber-950 dark:border-amber-800 dark:bg-amber-950/30 dark:text-amber-100"
            >
              <div className="flex items-start gap-2">
                <AlertTriangle className="mt-0.5 size-4 shrink-0 text-amber-600" />
                <p className="leading-relaxed">{confirmation.message}</p>
              </div>
              <div className="flex justify-end gap-2">
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  disabled={busy}
                  onClick={() => setConfirmation(null)}
                >
                  {tx("Отмена", "Abbrechen")}
                </Button>
                <Button
                  type="button"
                  size="sm"
                  className={RELEASE_PRIMARY_CLASS}
                  disabled={busy}
                  onClick={() =>
                    void submitRelease({
                      ...confirmation.confirmed,
                      [confirmation.field]: true,
                    })
                  }
                >
                  {busy ? <LoaderCircle className="size-3.5 animate-spin" /> : null}
                  {tx("Подтвердить и выставить", "Bestätigen und ausstellen")}
                </Button>
              </div>
            </div>
          ) : null}

          <DialogFooter>
            <Button type="button" variant="outline" disabled={busy} onClick={onClose}>
              {tx("Отмена", "Abbrechen")}
            </Button>
            <Button
              type="submit"
              className={RELEASE_PRIMARY_CLASS}
              disabled={busy || Boolean(confirmation)}
              data-testid="order-invoice-release-submit"
            >
              {busy ? (
                <LoaderCircle className="size-4 animate-spin" />
              ) : (
                <CheckCircle2 className="size-4" />
              )}
              {tx("Выставить счёт", "Rechnung ausstellen")}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/**
 * In-place payment recording dialog for an issued open patient invoice.
 */
export function OrderInvoicePaymentDialog({
  invoice,
  currency,
  lang,
  onClose,
  onPaid,
}: {
  invoice: InvoiceItem | null;
  currency: string;
  lang: Lang;
  onClose: () => void;
  onPaid: () => void;
}) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const [amountGross, setAmountGross] = useState("");
  const [receivedOn, setReceivedOn] = useState(() => appDateKey());
  const [dateRefused, setDateRefused] = useState(false);
  const [paymentMethod, setPaymentMethod] = useState("bank_transfer");
  const [paymentReference, setPaymentReference] = useState("");
  const [note, setNote] = useState("");
  const [requestId, setRequestId] = useState(() => crypto.randomUUID());
  const [acceptOverpayment, setAcceptOverpayment] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const inFlight = useRef(false);

  useEffect(() => {
    if (!invoice) return;
    setAmountGross(formatEditableAmount(invoice.balance_due));
    setReceivedOn(appDateKey());
    setDateRefused(false);
    setPaymentMethod("bank_transfer");
    setPaymentReference("");
    setNote("");
    setRequestId(crypto.randomUUID());
    setAcceptOverpayment(false);
    setError(null);
    setBusy(false);
    inFlight.current = false;
  }, [invoice?.id]);

  const invCurrency = invoice?.currency || currency;
  const excess = invoice ? paymentOverpayment(amountGross, invoice.balance_due) : 0;

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!invoice || inFlight.current) return;
    const problem =
      moneyInputProblem(amountGross) ?? (amountGross.trim() === "" ? "not_positive" : null);
    if (problem) {
      setError(moneyInputMessage(problem, lang));
      return;
    }
    if (dateRefused || !receivedOn) {
      setError(
        tx(
          "Укажите корректную дату поступления оплаты.",
          "Bitte ein gültiges Zahlungsdatum angeben.",
        ),
      );
      return;
    }
    if (excess > 0 && !acceptOverpayment) {
      setError(
        tx(
          "Сумма больше остатка по счёту. Подтвердите запись переплаты ниже.",
          "Der Betrag übersteigt den offenen Restbetrag. Bitte bestätigen Sie die Überzahlung unten.",
        ),
      );
      return;
    }

    inFlight.current = true;
    setBusy(true);
    setError(null);
    try {
      await createInvoicePayment(invoice.id, {
        request_id: requestId,
        amount_gross: parseMoneyInput(amountGross),
        payment_method: paymentMethod,
        payment_reference: paymentReference.trim() || null,
        received_on: receivedOn,
        note: note.trim() || null,
        payer_name: null,
        accept_overpayment: excess > 0 && acceptOverpayment,
      });
      clearApiCache("/invoices");
      clearApiCache("/orders");
      toast.success(
        de ? "Zahlung wurde erfasst." : "Оплата записана.",
        5000,
      );
      onPaid();
      onClose();
    } catch (cause: unknown) {
      setError(
        localizeInvoiceError(
          cause,
          lang,
          tx("Не удалось записать оплату.", "Zahlung konnte nicht gespeichert werden."),
          invCurrency,
        ),
      );
    } finally {
      inFlight.current = false;
      setBusy(false);
    }
  }

  return (
    <Dialog
      open={Boolean(invoice)}
      onOpenChange={(open) => {
        if (!open && !busy) onClose();
      }}
    >
      <DialogContent className="sm:max-w-lg">
        <form onSubmit={handleSubmit} className="space-y-4">
          <DialogHeader>
            <DialogTitle>
              <SectionHeading icon={Banknote}>
                {tx("Записать оплату", "Zahlung erfassen")}
              </SectionHeading>
            </DialogTitle>
            {invoice ? (
              <DialogDescription>
                {invoice.invoice_number || tx("Счёт", "Rechnung")} ·{" "}
                {tx("К оплате", "Offen")}:{" "}
                <span className="font-mono font-medium text-foreground">
                  {formatMoneyAmount(invoice.balance_due, invCurrency)}
                </span>
              </DialogDescription>
            ) : null}
          </DialogHeader>

          <div className="grid gap-3 sm:grid-cols-2">
            <Field htmlFor="order-invoice-payment-amount" label={tx("Сумма оплаты", "Zahlungsbetrag")}>
              <MoneyInput
                id="order-invoice-payment-amount"
                value={amountGross}
                disabled={busy}
                onChange={(event) => {
                  setAmountGross(event.target.value);
                  setAcceptOverpayment(false);
                }}
              />
            </Field>
            <Field htmlFor="order-invoice-payment-date" label={tx("Дата поступления", "Eingangsdatum")}>
              <GuardedDateInput
                id="order-invoice-payment-date"
                value={receivedOn}
                max={appDateKey()}
                disabled={busy}
                onChange={(event) => setReceivedOn(event.target.value)}
                onRefusedChange={setDateRefused}
              />
            </Field>
          </div>

          <div className="grid gap-3 sm:grid-cols-2">
            <Field htmlFor="order-invoice-payment-method" label={tx("Способ оплаты", "Zahlungsart")}>
              <NativeComboboxSelect
                id="order-invoice-payment-method"
                value={paymentMethod}
                disabled={busy}
                className={shellSelectClassName}
                onChange={(event) => setPaymentMethod(event.target.value)}
              >
                {INVOICE_PAYMENT_METHODS.map((method) => (
                  <option key={method} value={method}>
                    {paymentMethodLabel(method, de)}
                  </option>
                ))}
              </NativeComboboxSelect>
            </Field>
            <Field
              htmlFor="order-invoice-payment-ref"
              label={tx("Назначение / номер операции", "Verwendungszweck / Referenz")}
            >
              <Input
                id="order-invoice-payment-ref"
                value={paymentReference}
                disabled={busy}
                onChange={(event) => setPaymentReference(event.target.value)}
              />
            </Field>
          </div>

          <Field htmlFor="order-invoice-payment-note" label={tx("Заметка", "Notiz")}>
            <Input
              id="order-invoice-payment-note"
              value={note}
              disabled={busy}
              onChange={(event) => setNote(event.target.value)}
            />
          </Field>

          {excess > 0 ? (
            <label className="flex items-start gap-2 rounded-lg border border-amber-300 bg-amber-50 p-2.5 text-xs text-amber-950 dark:border-amber-800 dark:bg-amber-950/30 dark:text-amber-100">
              <input
                type="checkbox"
                checked={acceptOverpayment}
                disabled={busy}
                onChange={(event) => setAcceptOverpayment(event.target.checked)}
                className="mt-0.5 size-4 rounded border-border"
              />
              <span>
                {tx(
                  `Подтверждаю переплату ${formatMoneyAmount(excess, invCurrency)} (остаток будет учтён как аванс/кредит пациента).`,
                  `Überzahlung von ${formatMoneyAmount(excess, invCurrency)} bestätigen (wird als Patientenguthaben geführt).`,
                )}
              </span>
            </label>
          ) : null}

          {error ? (
            <Banner tone="error" withIcon>
              {error}
            </Banner>
          ) : null}

          <DialogFooter>
            <Button type="button" variant="outline" disabled={busy} onClick={onClose}>
              {tx("Отмена", "Abbrechen")}
            </Button>
            <Button
              type="submit"
              className={RELEASE_PRIMARY_CLASS}
              disabled={busy || (excess > 0 && !acceptOverpayment)}
              data-testid="order-invoice-payment-submit"
            >
              {busy ? (
                <LoaderCircle className="size-4 animate-spin" />
              ) : (
                <Banknote className="size-4" />
              )}
              {tx("Записать оплату", "Zahlung erfassen")}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/**
 * Confirmation dialog for deleting an unreleased draft invoice right from the Order.
 */
export function OrderInvoiceDeleteDraftDialog({
  invoice,
  currency,
  lang,
  onClose,
  onDeleted,
}: {
  invoice: InvoiceItem | null;
  currency: string;
  lang: Lang;
  onClose: () => void;
  onDeleted: () => void;
}) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (invoice) {
      setError(null);
      setBusy(false);
    }
  }, [invoice?.id]);

  async function handleDelete() {
    if (!invoice || busy) return;
    setBusy(true);
    setError(null);
    try {
      await deleteInvoiceDraft(invoice.id);
      clearApiCache("/invoices");
      clearApiCache("/orders");
      toast.success(de ? "Rechnungsentwurf gelöscht." : "Черновик счёта удалён.", 5000);
      onDeleted();
      onClose();
    } catch (cause: unknown) {
      setError(
        localizeInvoiceError(
          cause,
          lang,
          tx("Не удалось удалить черновик.", "Entwurf konnte nicht gelöscht werden."),
          invoice.currency || currency,
        ),
      );
    } finally {
      setBusy(false);
    }
  }

  return (
    <Dialog
      open={Boolean(invoice)}
      onOpenChange={(open) => {
        if (!open && !busy) onClose();
      }}
    >
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>
            <SectionHeading icon={Trash2}>
              {tx("Удалить черновик счёта", "Rechnungsentwurf löschen")}
            </SectionHeading>
          </DialogTitle>
          <DialogDescription>
            {tx(
              "Черновик ещё не выставлен. После удаления позиции снова станут доступны для выставления счёта.",
              "Der Entwurf ist noch nicht ausgestellt. Die enthaltenen Positionen werden wieder frei.",
            )}
          </DialogDescription>
        </DialogHeader>
        {invoice ? (
          <div className="flex items-center justify-between rounded-lg border border-border/60 bg-muted/25 px-3 py-2 text-xs">
            <span className="font-medium text-foreground">
              {invoice.invoice_number || tx("Черновик счёта", "Rechnungsentwurf")}
            </span>
            <span className="font-mono font-semibold tabular-nums">
              {formatMoneyAmount(invoice.total_gross, invoice.currency || currency)}
            </span>
          </div>
        ) : null}
        {error ? (
          <Banner tone="error" withIcon>
            {error}
          </Banner>
        ) : null}
        <DialogFooter>
          <Button type="button" variant="outline" disabled={busy} onClick={onClose}>
            {tx("Отмена", "Abbrechen")}
          </Button>
          <Button
            type="button"
            variant="destructive"
            disabled={busy}
            onClick={() => void handleDelete()}
            data-testid="order-invoice-delete-confirm"
          >
            {busy ? <LoaderCircle className="size-4 animate-spin" /> : <Trash2 className="size-4" />}
            {tx("Удалить черновик", "Entwurf löschen")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/**
 * In-place PDF preview dialog for an order's patient invoice.
 */
export function OrderInvoicePdfPreviewDialog({
  preview,
  lang,
  onClose,
}: {
  preview: { invoiceId: string; invoiceNumber?: string | null; title: string; data: ArrayBuffer } | null;
  lang: Lang;
  onClose: () => void;
}) {
  const de = lang === "de";
  const tx = (ru: string, german: string) => (de ? german : ru);
  const [downloadError, setDownloadError] = useState<string | null>(null);

  useEffect(() => {
    setDownloadError(null);
  }, [preview?.invoiceId]);

  return (
    <Dialog
      open={Boolean(preview)}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <DialogContent className="flex h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] w-[calc(100vw-1rem)] max-w-none flex-col gap-0 overflow-hidden rounded-lg p-0 duration-0 data-closed:animate-none data-open:animate-none sm:h-[min(calc(var(--vvh,100dvh)-2rem),52rem)] sm:w-[min(96vw,84rem)] sm:max-w-[84rem]">
        <DialogHeader className="shrink-0 border-b border-border px-4 py-3 pr-14 sm:px-5 sm:pr-14">
          <div className="flex min-w-0 flex-wrap items-center justify-between gap-2 sm:gap-3">
            <div className="min-w-0 flex-1">
              <DialogTitle className="truncate text-base">
                <SectionHeading icon={FileSearch}>
                  {preview?.title || tx("Предпросмотр PDF", "PDF-Vorschau")}
                </SectionHeading>
              </DialogTitle>
              <DialogDescription className="truncate">application/pdf</DialogDescription>
            </div>
            {preview ? (
              <div className="flex flex-wrap items-center gap-1.5">
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="min-h-9 shrink-0 gap-1.5 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                  onClick={() =>
                    void openOrderInvoicePdf(preview.invoiceId, preview.invoiceNumber).catch(
                      (cause: unknown) =>
                        setDownloadError(
                          cause instanceof Error
                            ? cause.message
                            : tx("Не удалось открыть PDF.", "PDF konnte nicht geöffnet werden."),
                        ),
                    )
                  }
                >
                  <ExternalLink className="size-3.5" />
                  {tx("В новой вкладке", "In neuem Tab")}
                </Button>
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="min-h-9 shrink-0 gap-1.5 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                  onClick={() =>
                    void downloadOrderInvoicePdf(preview.invoiceId, preview.invoiceNumber).catch(
                      (cause: unknown) =>
                        setDownloadError(
                          cause instanceof Error
                            ? cause.message
                            : tx("Не удалось скачать PDF.", "PDF konnte nicht heruntergeladen werden."),
                        ),
                    )
                  }
                >
                  <Download className="size-3.5" />
                  {tx("Скачать PDF", "PDF herunterladen")}
                </Button>
              </div>
            ) : null}
          </div>
          {downloadError ? (
            <div className="mt-2">
              <Banner tone="error">{downloadError}</Banner>
            </div>
          ) : null}
        </DialogHeader>
        <div className="min-h-0 flex-1 bg-muted p-3 pb-[max(0.75rem,var(--safe-area-bottom))]">
          {preview ? (
            <PdfPreview
              source={preview.data}
              className="h-full overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] rounded-lg border border-border bg-muted/40 p-3"
            />
          ) : null}
        </div>
      </DialogContent>
    </Dialog>
  );
}
