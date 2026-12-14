import { useRef, useState, type FormEvent } from "react";
import { Ban, LoaderCircle, Save } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Banner as ShellBanner } from "@/components/ui-shell";
import { useLang } from "@/lib/i18n";
import { moneyInputMessage, moneyInputProblem } from "@/lib/money";

import { runAsyncAction } from "./async-action";
import { cancelUnassignedProviderInvoice, updateUnassignedProviderInvoice } from "./data";
import { localizeCompanyFinanceError } from "./errors";
import {
  buildUnassignedInvoiceUpdatePayload,
  validateUnassignedInvoiceAmounts,
} from "./unassigned-invoice-model";
import type { CompanyProviderLiability } from "./types";

const copy = {
  ru: {
    title: "Исправить или отменить счёт",
    number: "Номер счёта",
    invoiceDate: "Дата счёта",
    dueDate: "Оплатить до",
    net: "Нетто",
    vat: "НДС",
    gross: "Брутто",
    amountsHint: "Чтобы изменить сумму, укажите нетто, НДС и брутто (брутто = нетто + НДС).",
    save: "Сохранить исправление",
    saveFailed: "Не удалось сохранить исправление.",
    cancelReason: "Причина отмены (от 3 символов)",
    cancel: "Отменить счёт",
    cancelFailed: "Не удалось отменить счёт.",
  },
  de: {
    title: "Rechnung korrigieren oder stornieren",
    number: "Rechnungsnummer",
    invoiceDate: "Rechnungsdatum",
    dueDate: "Fällig am",
    net: "Netto",
    vat: "USt.",
    gross: "Brutto",
    amountsHint: "Zum Ändern des Betrags Netto, USt. und Brutto angeben (Brutto = Netto + USt.).",
    save: "Korrektur speichern",
    saveFailed: "Die Korrektur konnte nicht gespeichert werden.",
    cancelReason: "Stornogrund (mindestens 3 Zeichen)",
    cancel: "Rechnung stornieren",
    cancelFailed: "Die Rechnung konnte nicht storniert werden.",
  },
} as const;

type Props = {
  liability: CompanyProviderLiability;
  currency?: string;
  updatedAt?: string | null;
  onChanged: () => void;
  onDirtyChange: (dirty: boolean) => void;
};

export function UnassignedInvoiceCorrection(props: Props) {
  const { liability, updatedAt, onChanged, onDirtyChange } = props;
  const currency = props.currency ?? "EUR";
  const { lang } = useLang();
  const text = copy[lang];
  const [form, setForm] = useState({
    number: liability.external_invoice_number,
    invoiceDate: liability.invoice_date ?? "",
    dueDate: liability.due_date ?? "",
    net: "",
    vat: "",
    gross: "",
  });
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState<"save" | "cancel" | null>(null);
  const actionInFlight = useRef(false);
  const [error, setError] = useState<string | null>(null);

  const netProblem = moneyInputProblem(form.net, { allowZero: true });
  const vatProblem = moneyInputProblem(form.vat, { allowZero: true });
  const grossProblem = moneyInputProblem(form.gross, { allowZero: true });
  const amountValidation = validateUnassignedInvoiceAmounts(form.net, form.vat, form.gross);
  const inlineAmountError =
    amountValidation.kind === "invalid"
      ? moneyInputMessage(amountValidation.problem, lang)
      : null;

  async function handleSave(event: FormEvent) {
    event.preventDefault();
    if (busy !== null || actionInFlight.current) return;
    if (amountValidation.kind === "invalid") {
      setError(moneyInputMessage(amountValidation.problem, lang));
      return;
    }
    if (amountValidation.kind === "partial") {
      setError(text.amountsHint);
      return;
    }
    const payload = buildUnassignedInvoiceUpdatePayload({
      number: form.number,
      invoiceDate: form.invoiceDate,
      dueDate: form.dueDate,
      amounts: amountValidation,
      expectedUpdatedAt: updatedAt ?? liability.updated_at ?? null,
    });
    actionInFlight.current = true;
    setBusy("save");
    setError(null);
    await runAsyncAction(
      async () => {
        await updateUnassignedProviderInvoice(liability.id, payload);
        onDirtyChange(false);
        onChanged();
      },
      (saveError) => {
        setError(localizeCompanyFinanceError(saveError, lang, text.saveFailed, currency));
      },
      () => {
        actionInFlight.current = false;
        setBusy(null);
      },
    );
  }

  async function handleCancel() {
    if (busy !== null || actionInFlight.current || reason.trim().length < 3) return;
    actionInFlight.current = true;
    setBusy("cancel");
    setError(null);
    await runAsyncAction(
      async () => {
        await cancelUnassignedProviderInvoice(liability.id, reason.trim());
        onDirtyChange(false);
        onChanged();
      },
      (cancelError) => {
        setError(localizeCompanyFinanceError(cancelError, lang, text.cancelFailed, currency));
      },
      () => {
        actionInFlight.current = false;
        setBusy(null);
      },
    );
  }

  const fieldClassName = "grid min-w-0 gap-1.5 text-xs font-medium text-muted-foreground";
  const inputClassName = "h-9 min-w-0 bg-field font-normal text-foreground";

  return (
    <form
      className="space-y-3 p-3.5"
      onSubmit={handleSave}
      onChangeCapture={() => onDirtyChange(true)}
      aria-label={text.title}
    >
      {error ? <ShellBanner tone="error">{error}</ShellBanner> : null}
      <div className="grid gap-3 sm:grid-cols-3">
        <label className={fieldClassName}>
          <span>{text.number}</span>
          <Input className={inputClassName} required maxLength={250} value={form.number} onChange={(event) => setForm((current) => ({ ...current, number: event.target.value }))} />
        </label>
        <label className={fieldClassName}>
          <span>{text.invoiceDate}</span>
          <Input className={inputClassName} type="date" value={form.invoiceDate} onChange={(event) => setForm((current) => ({ ...current, invoiceDate: event.target.value }))} />
        </label>
        <label className={fieldClassName}>
          <span>{text.dueDate}</span>
          <Input className={inputClassName} type="date" value={form.dueDate} onChange={(event) => setForm((current) => ({ ...current, dueDate: event.target.value }))} />
        </label>
        <label className={fieldClassName}>
          <span>{text.net}</span>
          <Input className={inputClassName} inputMode="decimal" aria-invalid={Boolean(netProblem) || undefined} value={form.net} onChange={(event) => setForm((current) => ({ ...current, net: event.target.value }))} />
        </label>
        <label className={fieldClassName}>
          <span>{text.vat}</span>
          <Input className={inputClassName} inputMode="decimal" aria-invalid={Boolean(vatProblem) || undefined} value={form.vat} onChange={(event) => setForm((current) => ({ ...current, vat: event.target.value }))} />
        </label>
        <label className={fieldClassName}>
          <span>{text.gross}</span>
          <Input className={inputClassName} inputMode="decimal" aria-invalid={Boolean(grossProblem) || undefined} placeholder={liability.amount_gross} value={form.gross} onChange={(event) => setForm((current) => ({ ...current, gross: event.target.value }))} />
        </label>
      </div>
      {inlineAmountError ? (
        <p role="alert" className="text-xs text-rose-700 dark:text-rose-400">{inlineAmountError}</p>
      ) : null}
      <p className="text-[11px] leading-5 text-muted-foreground">{text.amountsHint}</p>
      <div className="flex justify-end">
        <Button type="submit" size="sm" className="h-8 rounded-md" disabled={busy !== null || amountValidation.kind === "partial" || amountValidation.kind === "invalid" || !form.number.trim()}>
          {busy === "save" ? <LoaderCircle className="size-4 animate-spin" /> : <Save className="size-4" />}
          {text.save}
        </Button>
      </div>
      <div className="grid gap-2 border-t border-border/60 pt-3 sm:grid-cols-[1fr_auto] sm:items-end">
        <label className={fieldClassName}>
          <span>{text.cancelReason}</span>
          <Input className={inputClassName} maxLength={1000} value={reason} onChange={(event) => setReason(event.target.value)} />
        </label>
        <Button type="button" variant="destructive" size="sm" className="h-9 rounded-md" data-action="write" disabled={busy !== null || reason.trim().length < 3} onClick={() => void handleCancel()}>
          {busy === "cancel" ? <LoaderCircle className="size-4 animate-spin" /> : <Ban className="size-4" />}
          {text.cancel}
        </Button>
      </div>
    </form>
  );
}
