import { Fragment, useEffect, useMemo, useRef, useState } from "react";
import { OrderBudgetIndicator } from "@/components/order-budget/order-budget-indicator";
import { LoaderCircle, PencilLine, Plus, Trash2, UserRound } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { MoneyInput } from "@/components/ui/money-input";
import { SectionHeading } from "@/components/ui/section-heading";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Banner as ShellBanner, inputClass, selectClass, textareaClass } from "@/components/ui-shell";
import { appDateKey } from "@/lib/app-time-zone";
import { useAuth } from "@/lib/auth";
import { hasCapability } from "@/lib/permissions";
import { formatMoneyAmount } from "@/lib/money";
import { agencyServiceNameLabel } from "@/lib/agency-service-labels";
import { t as translationsFor, type Lang } from "@/lib/i18n";

import { fetchInvoiceDraftEditor, fetchInvoiceTaxProfiles, updateInvoiceDraft } from "../data/invoice-api";
import { runAsyncAction } from "../model/async-action";
import {
  advanceSplitPreview,
  advanceSplitProblem,
  blankFreeFormLineFor,
  defaultSplitForm,
  draftFormDirty,
  draftFormFrom,
  draftFreeFormProblem,
  draftFreeFormRunningTotals,
  draftLinesProblem,
  draftKeptServices,
  draftLinesTotal,
  draftOwnServicesTotal,
  draftUpdatePayload,
  draftFinalLineComparison,
  draftFinalSummary,
  isFinalDraft,
  freeFormVatChoices,
  freeFormVatValue,
  type DraftEditorPayload,
  type DraftForm,
  type DraftFreeFormLineForm,
} from "../model/draft-editor";
import type { TaxProfileOption } from "../model/types";
import { formatFinalDifference, formatQuantity } from "../model/final-invoice";
import { localizeInvoiceError } from "../model/invoice-errors";
import {
  paymentMethodLabel,
  receivedPaymentExcess,
  receivedPaymentExcessText,
  receivedPaymentProblem,
  receivedPaymentProblemText,
  servicePeriodProblem,
  servicePeriodProblemText,
} from "../model/document-terms";
import { INVOICE_PAYMENT_METHODS } from "../model/payment-correction";
import { InvoiceLineDeviationPill } from "./final-invoice-lines";
import { GuardedDateInput } from "./guarded-date-input";
import { ReleaseDueDateField } from "./release-due-date-field";

type Props = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  invoiceId: string;
  currency: string;
  lang: string;
  receivedDefaultGross?: number | null;
  orderId?: string | null;
  canEditRecipient: boolean;
  onEditRecipient: () => void;
  onSaved: () => void;
};

type Copy = Record<string, string>;

const COPY: Record<"ru" | "de", Copy> = {
  ru: {
    title: "Редактировать черновик",
    dueDate: "Оплатить до",
    notes: "Примечание в счёте",
    recipient: "Получатель счёта…",
    lines: "Позиции из сметы",
    open: "открыто",
    estimate: "по смете",
    actual: "фактически",
    outsideEstimate: "вне сметы",
    quantity: "Кол-во",
    comment: "Примечание к позиции",
    split: "Распределение аванса",
    splitDefault: "Сначала услуги GMED",
    ownGroup: "Услуги GMED, НДС {rate} %",
    passthroughGroup: "Расходы третьих лиц (без НДС)",
    net: "Нетто",
    vat: "НДС",
    gross: "Брутто",
    total: "Итого",
    advanceAmount: "Сумма аванса",
    difference: "Разница",
    save: "Сохранить черновик",
    locked_no_quote: "Позиции этого черновика не из сметы и здесь не меняются: удалите черновик и создайте новый.",
    locked_other_sources:
      "Черновик содержит позиции не из сметы (счета поставщиков, консьерж-услуги): удалите черновик и создайте новый.",
    locked_termination_settlement: "Позиции итогового счёта при расторжении меняются только через расчёт расторжения.",
    locked_quote_closed: "Смета закрыта или заменена: позиции не меняются, удалите черновик.",
    locked_nothing_open: "В смете больше нечего распределять.",
    no_line: "Выберите хотя бы одну позицию.",
    quantity_invalid: "Введите количество больше нуля.",
    quantity_over_open: "Количество больше открытого остатка позиции.",
    unreadable: "Введите сумму числом, например 119,00.",
    negative: "Доля не может быть отрицательной.",
    over_open: "Доля больше открытого остатка группы.",
    sum_mismatch: "Сумма долей должна равняться сумме аванса.",
    due_past: "Срок оплаты не может быть раньше даты счёта (сегодня).",
    loadError: "Не удалось загрузить черновик.",
    servicePeriod: "Период оказания услуг",
    expectedServicePeriod: "Предполагаемый период оказания услуг",
    periodFrom: "С",
    periodTo: "По",
    paymentReceived: "Оплата уже поступила",
    receivedOn: "Дата поступления",
    receivedAmount: "Сумма",
    paymentMethod: "Способ оплаты",
    documentLanguage: "Язык документа",
    freeFormLines: "Позиции счёта",
    addLine: "Добавить позицию",
    removeLine: "Удалить позицию",
    description: "Описание",
    serviceDate: "Дата услуги",
    unit: "Ед.",
    unitPriceNet: "Цена нетто",
    vatRate: "НДС %",
    taxProfile: "Налоговый профиль",
    discountPercent: "Скидка %",
    free_form_empty: "Добавьте хотя бы одну позицию.",
    free_form_description: "Заполните описание для каждой позиции.",
    free_form_quantity: "Введите количество больше нуля.",
    free_form_price: "Введите корректную цену нетто (не отрицательную).",
    free_form_vat: "Ставка НДС должна быть от 0 до 100 %.",
    free_form_discount: "Скидка должна быть от 0 до 100 %.",
  },
  de: {
    title: "Entwurf bearbeiten",
    dueDate: "Zahlbar bis",
    notes: "Anmerkung auf der Rechnung",
    recipient: "Rechnungsempfänger…",
    lines: "Positionen aus dem Angebot",
    open: "offen",
    estimate: "laut Angebot",
    actual: "erbracht",
    outsideEstimate: "nicht im Angebot",
    quantity: "Menge",
    comment: "Anmerkung zur Position",
    split: "Aufteilung der Anzahlung",
    splitDefault: "Zuerst GMED-Leistungen",
    ownGroup: "GMED-Leistungen, {rate} % USt.",
    passthroughGroup: "Fremdkosten (ohne USt.)",
    net: "Netto",
    vat: "USt.",
    gross: "Brutto",
    total: "Summe",
    advanceAmount: "Betrag der Anzahlung",
    difference: "Differenz",
    save: "Entwurf speichern",
    locked_no_quote:
      "Die Positionen dieses Entwurfs stammen nicht aus einem Angebot: Entwurf löschen und neu erstellen.",
    locked_other_sources:
      "Der Entwurf enthält Positionen außerhalb des Angebots (Lieferantenrechnungen, Concierge-Leistungen): Entwurf löschen und neu erstellen.",
    locked_termination_settlement: "Die Positionen der Schlussrechnung einer Kündigung ändert nur die Kündigungsabrechnung.",
    locked_quote_closed: "Das Angebot ist geschlossen oder ersetzt: Positionen bleiben, Entwurf löschen.",
    locked_nothing_open: "Im Angebot ist nichts mehr offen.",
    no_line: "Bitte mindestens eine Position wählen.",
    quantity_invalid: "Bitte eine Menge größer als null eingeben.",
    quantity_over_open: "Die Menge ist größer als der offene Rest der Position.",
    unreadable: "Bitte den Betrag als Zahl eingeben, z. B. 119,00.",
    negative: "Ein Anteil darf nicht negativ sein.",
    over_open: "Ein Anteil ist größer als der offene Betrag seiner Gruppe.",
    sum_mismatch: "Die Anteile müssen zusammen den Betrag der Anzahlung ergeben.",
    due_past: "Die Fälligkeit darf nicht vor dem Rechnungsdatum (heute) liegen.",
    loadError: "Der Entwurf konnte nicht geladen werden.",
    servicePeriod: "Leistungszeitraum",
    expectedServicePeriod: "Voraussichtlicher Leistungszeitraum",
    periodFrom: "Von",
    periodTo: "Bis",
    paymentReceived: "Zahlung bereits eingegangen",
    receivedOn: "Eingangsdatum",
    receivedAmount: "Betrag",
    paymentMethod: "Zahlungsart",
    documentLanguage: "Dokumentensprache",
    freeFormLines: "Rechnungspositionen",
    addLine: "Position hinzufügen",
    removeLine: "Position entfernen",
    description: "Beschreibung",
    serviceDate: "Leistungsdatum",
    unit: "Einheit",
    unitPriceNet: "Einzelpreis netto",
    vatRate: "USt. %",
    taxProfile: "Steuerprofil",
    discountPercent: "Rabatt %",
    free_form_empty: "Bitte mindestens eine Position hinzufügen.",
    free_form_description: "Bitte eine Beschreibung für jede Position angeben.",
    free_form_quantity: "Bitte eine Menge größer als null eingeben.",
    free_form_price: "Bitte einen gültigen Nettopreis (>= 0) eingeben.",
    free_form_vat: "Der USt.-Satz muss zwischen 0 und 100 % liegen.",
    free_form_discount: "Der Rabatt muss zwischen 0 und 100 % liegen.",
  },
};

export function DraftInvoiceEditorDialog(props: Props) {
  if (!props.open) return null;
  return <DraftInvoiceEditorDialogContent key={props.invoiceId} {...props} />;
}

function DraftInvoiceEditorDialogContent(props: Props) {
  const {
    open,
    onOpenChange,
    invoiceId,
    currency,
    lang,
    orderId,
    canEditRecipient,
    onEditRecipient,
    onSaved,
  } = props;
  const receivedDefaultGross = props.receivedDefaultGross ?? null;
  const copy = COPY[lang === "de" ? "de" : "ru"];
  const uiTranslations = translationsFor((lang === "de" ? "de" : "ru") as Lang);
  const lineName = (description: string | null | undefined) => agencyServiceNameLabel(undefined, description, uiTranslations);
  const [payload, setPayload] = useState<DraftEditorPayload | null>(null);
  const [form, setForm] = useState<DraftForm | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false);
  const [receivedDateRefused, setReceivedDateRefused] = useState(false);
  const [taxProfiles, setTaxProfiles] = useState<TaxProfileOption[]>([]);
  const { user } = useAuth();
  const canRecordPayment = hasCapability(user, "invoices.finance");
  const loadCopyRef = useRef({ lang, loadError: copy.loadError });
  useEffect(() => {
    loadCopyRef.current = { lang, loadError: copy.loadError };
  }, [lang, copy.loadError]);

  useEffect(() => {
    let cancelled = false;
    fetchInvoiceDraftEditor(invoiceId)
      .then((value) => {
        if (cancelled) return;
        setPayload(value);
        setForm(draftFormFrom(value));
        if (value.lines_mode === "free_form") {
          fetchInvoiceTaxProfiles()
            .then((profiles) => {
              if (!cancelled) setTaxProfiles(profiles);
            })
            .catch(() => {});
        }
      })
      .catch((error) => {
        if (!cancelled) {
          const { lang: currentLang, loadError: fallback } = loadCopyRef.current;
          setLoadError(localizeInvoiceError(error, currentLang, fallback));
        }
      });
    return () => {
      cancelled = true;
    };
  }, [invoiceId]);

  const money = (value: unknown) => formatMoneyAmount(value, currency || "EUR");
  const today = appDateKey();
  const dirty = Boolean(payload && form && draftFormDirty(payload, form));
  const dueProblem = form?.dueDate && form.dueDate < today ? copy.due_past : null;
  const linesProblem = payload && form ? draftLinesProblem(payload, form) : null;
  const freeFormProblem = payload && form ? draftFreeFormProblem(payload, form.freeFormLines) : null;
  const splitProblem = payload && form ? advanceSplitProblem(payload, form.split) : null;
  const receivedProblem = form ? receivedPaymentProblem(form.receivedPayment, 1, today) : null;
  const receivedExcess = form ? receivedPaymentExcess(form.receivedPayment, receivedDefaultGross) : 0;
  const periodProblem = form ? servicePeriodProblem(form.servicePeriod) : null;
  const problem =
    dueProblem ??
    (linesProblem ? copy[linesProblem] : null) ??
    (freeFormProblem ? copy[freeFormProblem] : null) ??
    (splitProblem ? copy[splitProblem] : null) ??
    (periodProblem ? servicePeriodProblemText(periodProblem, lang === "de") : null) ??
    (receivedProblem ? receivedPaymentProblemText(receivedProblem, lang === "de") : null) ??
    (receivedDateRefused ? receivedPaymentProblemText("future_date", lang === "de") : null);
  const preview = payload && form && payload.advance ? advanceSplitPreview(payload, form.split) : null;
  const linesTotal = payload && form ? draftLinesTotal(payload, form) : null;
  const freeFormTotal = payload?.lines_mode === "free_form" && form ? draftFreeFormRunningTotals(form.freeFormLines) : null;
  const finalDraft = Boolean(payload && isFinalDraft(payload));
  const finalSummary = payload && form && finalDraft ? draftFinalSummary(payload, form) : null;
  const ownLinesTotal = payload && form ? draftOwnServicesTotal(payload, form) : null;
  const { keptByQuoteLine, unlinkedKeptServices, quoteLineIndexes } = useMemo(() => {
    const services = payload && finalDraft ? draftKeptServices(payload) : [];
    const indexes = new Set(payload?.quote_lines.map((line) => line.line_index) ?? []);
    const byLine = new Map<number, typeof services>();
    const unlinked: typeof services = [];
    for (const service of services) {
      if (service.quote_line_index != null && indexes.has(service.quote_line_index)) {
        const bucket = byLine.get(service.quote_line_index);
        if (bucket) bucket.push(service);
        else byLine.set(service.quote_line_index, [service]);
      } else {
        unlinked.push(service);
      }
    }
    return { keptByQuoteLine: byLine, unlinkedKeptServices: unlinked, quoteLineIndexes: indexes };
  }, [payload, finalDraft]);
  const isDayOfLine = (service: (typeof unlinkedKeptServices)[number]) =>
    service.quote_line_index != null && quoteLineIndexes.has(service.quote_line_index);

  async function save() {
    if (!payload || !form || busyRef.current || problem || !dirty) return;
    busyRef.current = true;
    setBusy(true);
    setSaveError(null);
    await runAsyncAction(
      async () => {
        await updateInvoiceDraft(invoiceId, draftUpdatePayload(payload, form));
        onOpenChange(false);
        onSaved();
      },
      (error) => {
        setSaveError(localizeInvoiceError(error, lang, copy.loadError));
      },
      () => {
        busyRef.current = false;
        setBusy(false);
      },
    );
  }

  const setLine = (index: number, patch: Partial<DraftForm["lines"][number]>) =>
    setForm((current) =>
      current ? { ...current, lines: { ...current.lines, [index]: { ...current.lines[index], ...patch } } } : current,
    );

  const setFreeFormLine = (index: number, patch: Partial<DraftFreeFormLineForm>) =>
    setForm((current) =>
      current
        ? {
            ...current,
            freeFormLines: current.freeFormLines.map((line, i) =>
              i === index ? { ...line, ...patch } : line,
            ),
          }
        : current,
    );

  const setServiceComment = (serviceId: string, value: string) =>
    setForm((current) =>
      current ? { ...current, serviceComments: { ...current.serviceComments, [serviceId]: value } } : current,
    );

  const keptServiceRow = (service: (typeof unlinkedKeptServices)[number]) => {
    const day = isDayOfLine(service);
    return (
      <div
        key={service.order_leistung_id}
        className={`flex flex-wrap items-baseline justify-between gap-x-3 gap-y-1 py-2 pr-3 text-sm ${day ? "pl-8" : "pl-3"}`}
        data-testid="invoice-draft-kept-service"
      >
        <span className="min-w-0">
          <span className="block break-words text-foreground">{lineName(service.description)}</span>
          <span className="flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground">
            {money(service.unit_price)} · {service.is_cost_passthrough ? copy.passthroughGroup : `${service.vat_rate ?? "0"} %`} · {formatQuantity(service.quantity)}
            {day ? null : <span className="rounded-sm bg-amber-100 px-1.5 py-0.5 text-[11px] text-amber-800 dark:bg-amber-950/40 dark:text-amber-300">{copy.outsideEstimate}</span>}
          </span>
        </span>
        <span className="whitespace-nowrap font-mono tabular-nums text-foreground">{money(service.amounts.gross)}</span>
        <Input
          className={`${inputClass} w-full`}
          maxLength={300}
          placeholder={copy.comment}
          aria-label={`${copy.comment}: ${lineName(service.description)}`}
          value={form?.serviceComments?.[service.order_leistung_id] ?? ""}
          onChange={(event) => setServiceComment(service.order_leistung_id, event.target.value)}
        />
      </div>
    );
  };

  return (
    <Dialog dirty={dirty} open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-3xl">
        <div className="space-y-5" data-testid="invoice-draft-editor">
          <DialogHeader>
            <DialogTitle>
              <SectionHeading icon={PencilLine}>{copy.title}</SectionHeading>
            </DialogTitle>
          </DialogHeader>
          {loadError ? <ShellBanner tone="error">{loadError}</ShellBanner> : null}
          {saveError ? <ShellBanner tone="error">{saveError}</ShellBanner> : null}
          {!payload || !form ? (
            loadError ? null : <LoaderCircle className="mx-auto size-5 animate-spin text-muted-foreground" />
          ) : (
            <div className="space-y-5">
              <div className="grid items-start gap-4 sm:grid-cols-2">
                <div className="block space-y-1.5 text-sm">
                  <label htmlFor="invoice-draft-due-date" className="block font-medium text-foreground">{copy.dueDate}</label>
                  <ReleaseDueDateField
                    id="invoice-draft-due-date"
                    className={inputClass}
                    ariaLabel={copy.dueDate}
                    termDays={payload.payment_term_days}
                    value={form.dueDate}
                    onChange={(value) => setForm({ ...form, dueDate: value })}
                  />
                </div>
                {canEditRecipient ? (
                  <div className="space-y-1.5 text-sm">
                    <span aria-hidden="true" className="hidden select-none font-medium sm:block">
                      &nbsp;
                    </span>
                    <Button
                      type="button"
                      variant="outline"
                      className="h-9 w-full justify-start gap-1.5 rounded-lg"
                      onClick={() => {
                        onOpenChange(false);
                        onEditRecipient();
                      }}
                    >
                      <UserRound className="size-4" />
                      {copy.recipient}
                    </Button>
                  </div>
                ) : null}
                {payload.invoice_scope === "counterparty" ? (
                  <label className="block space-y-1.5 text-sm">
                    <span className="block font-medium text-foreground">{copy.documentLanguage}</span>
                    <NativeComboboxSelect
                      className={selectClass}
                      aria-label={copy.documentLanguage}
                      value={form.recipientLanguage || "de"}
                      onChange={(event) => setForm({ ...form, recipientLanguage: event.target.value })}
                    >
                      <option value="de">Deutsch (DE)</option>
                      <option value="en">English (EN)</option>
                      <option value="ru">Русский (RU)</option>
                    </NativeComboboxSelect>
                  </label>
                ) : null}
                <label className="block space-y-1.5 text-sm sm:col-span-2">
                  <span className="block font-medium text-foreground">{copy.notes}</span>
                  <textarea
                    className={textareaClass}
                    value={form.notes}
                    onChange={(event) => setForm({ ...form, notes: event.target.value })}
                    data-testid="invoice-draft-notes"
                  />
                </label>
              </div>

              <section className="space-y-2" data-testid="invoice-draft-service-period">
                <h3 className="text-sm font-medium text-foreground">
                  {payload.invoice_type === "advance" ? copy.expectedServicePeriod : copy.servicePeriod}
                </h3>
                <div className="grid gap-4 sm:grid-cols-2">
                  <label className="block space-y-1.5 text-sm">
                    <span className="block text-muted-foreground">{copy.periodFrom}</span>
                    <Input type="date" className={inputClass} aria-label={`${copy.servicePeriod}: ${copy.periodFrom}`}
                      value={form.servicePeriod.from}
                      onChange={(event) => setForm({ ...form, servicePeriod: { ...form.servicePeriod, from: event.target.value } })} />
                  </label>
                  <label className="block space-y-1.5 text-sm">
                    <span className="block text-muted-foreground">{copy.periodTo}</span>
                    <Input type="date" className={inputClass} aria-label={`${copy.servicePeriod}: ${copy.periodTo}`}
                      value={form.servicePeriod.to}
                      onChange={(event) => setForm({ ...form, servicePeriod: { ...form.servicePeriod, to: event.target.value } })} />
                  </label>
                </div>
              </section>

              {canRecordPayment || form.receivedPayment.enabled ? (
                <section className="space-y-2" data-testid="invoice-draft-received-payment">
                  <label className="flex items-center gap-2 text-sm font-medium text-foreground">
                    <input type="checkbox" checked={form.receivedPayment.enabled} disabled={!canRecordPayment}
                      onChange={(event) => setForm({ ...form, receivedPayment: { ...form.receivedPayment, enabled: event.target.checked } })} />
                    {copy.paymentReceived}
                  </label>
                  {form.receivedPayment.enabled ? (
                    <div className="grid gap-4 sm:grid-cols-3">
                      <label className="space-y-1.5 text-sm">
                        <span className="text-muted-foreground">{copy.receivedOn}</span>
                        <GuardedDateInput className={inputClass} aria-label={copy.receivedOn} max={today}
                          disabled={!canRecordPayment} value={form.receivedPayment.receivedOn}
                          onRefusedChange={setReceivedDateRefused}
                          onChange={(event) => setForm({ ...form, receivedPayment: { ...form.receivedPayment, receivedOn: event.target.value } })} />
                      </label>
                      <label className="space-y-1.5 text-sm">
                        <span className="text-muted-foreground">{copy.receivedAmount}</span>
                        <MoneyInput className={`${inputClass} text-right${receivedExcess > 0 ? " border-amber-400" : ""}`} aria-label={copy.receivedAmount}
                          disabled={!canRecordPayment} value={form.receivedPayment.amount}
                          placeholder={receivedDefaultGross != null ? money(receivedDefaultGross) : undefined}
                          onChange={(event) => setForm({ ...form, receivedPayment: { ...form.receivedPayment, amount: event.target.value } })} />
                      </label>
                      <label className="space-y-1.5 text-sm">
                        <span className="text-muted-foreground">{copy.paymentMethod}</span>
                        <NativeComboboxSelect className={selectClass} aria-label={copy.paymentMethod}
                          disabled={!canRecordPayment} value={form.receivedPayment.method}
                          onChange={(event) => setForm({ ...form, receivedPayment: { ...form.receivedPayment, method: event.target.value } })}>
                          {INVOICE_PAYMENT_METHODS.map((method) => (
                            <option key={method} value={method}>{paymentMethodLabel(method, lang === "de")}</option>
                          ))}
                        </NativeComboboxSelect>
                      </label>
                    </div>
                  ) : null}
                  {form.receivedPayment.enabled && receivedExcess > 0 && receivedDefaultGross != null ? (
                    <p role="status" data-testid="invoice-draft-received-excess" className="text-xs leading-5 text-amber-700 dark:text-amber-300">
                      {receivedPaymentExcessText(money(receivedDefaultGross), money(receivedExcess), lang === "de")}
                    </p>
                  ) : null}
                </section>
              ) : null}

              {payload.lines_mode === "locked" ? (
                <ShellBanner tone="warning">
                  {copy[`locked_${payload.lines_locked_reason ?? "other_sources"}`] ?? copy.locked_other_sources}
                </ShellBanner>
              ) : null}

              {payload.lines_mode === "free_form" ? (
                <section className="space-y-3" data-testid="invoice-draft-free-form-lines">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <h3 className="text-sm font-medium text-foreground">{copy.freeFormLines}</h3>
                    <Button
                      type="button"
                      size="sm"
                      onClick={() =>
                        setForm((current) =>
                          current
                            ? {
                                ...current,
                                freeFormLines: [
                                  ...current.freeFormLines,
                                  blankFreeFormLineFor(`line-${Date.now()}-${current.freeFormLines.length}`, taxProfiles),
                                ],
                              }
                            : current,
                        )
                      }
                    >
                      <Plus className="mr-1.5 size-3.5" />
                      {copy.addLine}
                    </Button>
                  </div>
                  <div className="space-y-2.5">
                    {form.freeFormLines.map((line, index) => {
                      const vatChoices = taxProfiles.length > 0 ? freeFormVatChoices(taxProfiles, line, lang) : [];
                      return (
                      <div
                        key={line.key}
                        className="space-y-2 rounded-lg border border-border p-3"
                        data-testid={`invoice-draft-free-line-${index}`}
                      >
                        <div className="flex items-start gap-2">
                          <Input
                            className={`${inputClass} flex-1`}
                            placeholder={copy.description}
                            aria-label={`${copy.description} ${index + 1}`}
                            value={line.description}
                            onChange={(event) => setFreeFormLine(index, { description: event.target.value })}
                          />
                          <Button
                            type="button"
                            variant="ghost"
                            size="icon"
                            className="size-9 shrink-0 text-muted-foreground hover:text-destructive"
                            disabled={form.freeFormLines.length <= 1}
                            onClick={() =>
                              setForm((current) =>
                                current
                                  ? {
                                      ...current,
                                      freeFormLines: current.freeFormLines.filter((_, i) => i !== index),
                                    }
                                  : current,
                              )
                            }
                            aria-label={`${copy.removeLine} ${index + 1}`}
                            title={copy.removeLine}
                          >
                            <Trash2 className="size-4" />
                          </Button>
                        </div>
                        <div className="grid gap-2 sm:grid-cols-6">
                          <Input
                            type="date"
                            className={inputClass}
                            aria-label={`${copy.serviceDate} ${index + 1}`}
                            value={line.serviceDate}
                            onChange={(event) => setFreeFormLine(index, { serviceDate: event.target.value })}
                          />
                          <Input
                            className={inputClass}
                            inputMode="decimal"
                            placeholder={copy.quantity}
                            aria-label={`${copy.quantity} ${index + 1}`}
                            value={line.quantity}
                            onChange={(event) => setFreeFormLine(index, { quantity: event.target.value })}
                          />
                          <Input
                            className={inputClass}
                            placeholder={copy.unit}
                            aria-label={`${copy.unit} ${index + 1}`}
                            value={line.unit}
                            onChange={(event) => setFreeFormLine(index, { unit: event.target.value })}
                          />
                          <MoneyInput
                            allowZero
                            hideMessage
                            className={`${inputClass} text-right`}
                            placeholder={copy.unitPriceNet}
                            aria-label={`${copy.unitPriceNet} ${index + 1}`}
                            value={line.unitPriceNet}
                            onChange={(event) => setFreeFormLine(index, { unitPriceNet: event.target.value })}
                          />
                          {taxProfiles.length > 0 ? (
                            <NativeComboboxSelect
                              className={selectClass}
                              aria-label={`${copy.taxProfile} ${index + 1}`}
                              value={freeFormVatValue(line)}
                              onChange={(event) => {
                                const choice = vatChoices.find(
                                  (item) => item.value === event.target.value,
                                );
                                if (choice) setFreeFormLine(index, choice.patch);
                              }}
                            >
                              {vatChoices.map((choice) => (
                                <option key={choice.value} value={choice.value}>
                                  {choice.label}
                                </option>
                              ))}
                            </NativeComboboxSelect>
                          ) : (
                            <Input
                              className={inputClass}
                              inputMode="decimal"
                              placeholder={copy.vatRate}
                              aria-label={`${copy.vatRate} ${index + 1}`}
                              value={line.vatRate}
                              onChange={(event) => setFreeFormLine(index, { vatRate: event.target.value, taxProfileId: "" })}
                            />
                          )}
                          <Input
                            className={inputClass}
                            inputMode="decimal"
                            placeholder={copy.discountPercent}
                            aria-label={`${copy.discountPercent} ${index + 1}`}
                            value={line.discountPercent}
                            onChange={(event) => setFreeFormLine(index, { discountPercent: event.target.value })}
                          />
                        </div>
                        <Input
                          className={inputClass}
                          maxLength={300}
                          placeholder={copy.comment}
                          aria-label={`${copy.comment} ${index + 1}`}
                          value={line.comment}
                          onChange={(event) => setFreeFormLine(index, { comment: event.target.value })}
                        />
                      </div>
                      );
                    })}
                  </div>
                  {freeFormTotal ? (
                    <div
                      className="flex flex-wrap justify-end gap-x-4 gap-y-1 text-sm tabular-nums"
                      data-testid="invoice-draft-free-form-total"
                    >
                      <span className="text-muted-foreground">{copy.net}: {money(freeFormTotal.net)}</span>
                      <span className="text-muted-foreground">{copy.vat}: {money(freeFormTotal.vat)}</span>
                      <span className="font-medium text-foreground">{copy.total}: {money(freeFormTotal.gross)}</span>
                    </div>
                  ) : null}
                </section>
              ) : null}

              {payload.lines_mode === "quote_positions" ? (
                <section className="space-y-2">
                  <h3 className="text-sm font-medium text-foreground">{copy.lines}</h3>
                  <div className="divide-y divide-border rounded-lg border border-border">
                    {payload.quote_lines.map((line) => {
                      const entry = form.lines[line.line_index];
                      const comparison = finalDraft ? draftFinalLineComparison(payload, line, form) : null;
                      return (
                        <Fragment key={line.line_index}>
                        <div
                          className="grid gap-2 p-3 sm:grid-cols-[1fr_7rem]"
                          data-testid={`invoice-draft-line-${line.line_index}`}
                        >
                          <label className="flex min-w-0 items-start gap-2 text-sm">
                            <input
                              type="checkbox"
                              className="mt-1"
                              checked={entry?.selected ?? false}
                              onChange={(event) => setLine(line.line_index, { selected: event.target.checked })}
                            />
                            <span className="min-w-0">
                              <span className="block break-words text-foreground">{lineName(line.description)}</span>
                              <span className="block text-xs text-muted-foreground">
                                {money(line.unit_price)} · {line.is_cost_passthrough ? copy.passthroughGroup : `${line.vat_rate ?? "0"} %`}
                                {Number(line.discount_percent ?? 0) > 0 ? (
                                  <span data-testid="invoice-draft-line-discount">
                                    {" · "}{lang === "de" ? "Rabatt" : "Скидка"} {formatQuantity(Number(line.discount_percent ?? 0))} %
                                  </span>
                                ) : null}
                                {comparison ? null : <>{" · "}{copy.open}: {line.open_quantity.replace(".", ",")} / {line.quoted_quantity.replace(".", ",")}</>}
                              </span>
                              {comparison ? (
                                <span className="mt-0.5 flex flex-wrap items-center gap-1.5 text-xs" data-testid="invoice-draft-final-comparison">
                                  <span className="text-muted-foreground">
                                    {copy.estimate} {formatQuantity(comparison.estimate)}
                                    {comparison.recorded ? ` · ${copy.actual} ${formatQuantity(comparison.ownActual)}` : ""}
                                  </span>
                                  {!comparison.recorded ? <span className="rounded-sm bg-muted px-1.5 py-0.5 text-[11px] text-muted-foreground">{copy.estimate}</span> : null}
                                  {comparison.notDelivered || comparison.difference !== 0 ? (
                                    <InvoiceLineDeviationPill deviation={{
                                      kind: comparison.notDelivered ? "not_delivered" : comparison.difference > 0 ? "above" : "below",
                                      difference: comparison.difference === 0 ? null : comparison.notDelivered
                                        ? `${comparison.differenceGross > 0 ? "+" : "−"}${money(Math.abs(comparison.differenceGross))}`
                                        : formatFinalDifference(comparison.difference, comparison.differenceGross, (value) => value, (value) => money(value)),
                                    }} />
                                  ) : null}
                                </span>
                              ) : null}
                            </span>
                          </label>
                          <Input
                            className={inputClass}
                            inputMode="decimal"
                            aria-label={`${copy.quantity}: ${lineName(line.description)}`}
                            disabled={!entry?.selected}
                            value={entry?.quantity ?? ""}
                            onChange={(event) => setLine(line.line_index, { quantity: event.target.value })}
                          />
                          {entry?.selected ? (
                            <Input
                              className={`${inputClass} sm:col-span-2`}
                              maxLength={300}
                              placeholder={copy.comment}
                              aria-label={`${copy.comment}: ${lineName(line.description)}`}
                              value={entry.comment}
                              onChange={(event) => setLine(line.line_index, { comment: event.target.value })}
                            />
                          ) : null}
                        </div>
                        {(keptByQuoteLine.get(line.line_index) ?? []).map(keptServiceRow)}
                        </Fragment>
                      );
                    })}
                    {unlinkedKeptServices.map(keptServiceRow)}
                  </div>
                  {linesTotal ? (
                    <div
                      className="flex flex-wrap justify-end gap-x-4 gap-y-1 text-sm tabular-nums"
                      data-testid="invoice-draft-lines-total"
                    >
                      <span className="text-muted-foreground">{copy.net}: {money(linesTotal.net)}</span>
                      <span className="text-muted-foreground">{copy.vat}: {money(linesTotal.vat)}</span>
                      <span className="font-medium text-foreground">{copy.total}: {money(linesTotal.gross)}</span>
                    </div>
                  ) : null}
                  {finalSummary ? (
                    <div className="flex flex-wrap justify-end gap-x-4 gap-y-1 text-sm tabular-nums" data-testid="invoice-draft-final-summary">
                      <span className="text-muted-foreground">{copy.estimate}: {money(finalSummary.estimate)}</span>
                      <span className="text-muted-foreground">{copy.actual}: {money(finalSummary.actual)}</span>
                      {finalSummary.difference !== 0 ? (
                        <span className={finalSummary.difference > 0 ? "text-amber-700 dark:text-amber-300" : "text-foreground"}>
                          {finalSummary.difference > 0 ? "+" : "−"}{money(Math.abs(finalSummary.difference))}
                        </span>
                      ) : null}
                    </div>
                  ) : null}
                </section>
              ) : null}

              {payload.lines_mode === "advance_split" && payload.advance && preview ? (
                <section className="space-y-2">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <h3 className="text-sm font-medium text-foreground">{copy.split}</h3>
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      onClick={() => setForm({ ...form, split: defaultSplitForm(payload) })}
                    >
                      {copy.splitDefault}
                    </Button>
                  </div>
                  <div className="overflow-x-auto overscroll-x-contain [-webkit-overflow-scrolling:touch] rounded-lg border border-border">
                    <table className="w-full min-w-[34rem] text-sm">
                      <thead className="bg-muted/40 text-xs text-muted-foreground">
                        <tr>
                          <th className="p-2 text-left font-medium" />
                          <th className="p-2 text-right font-medium">{copy.open}</th>
                          <th className="p-2 text-right font-medium">{copy.gross}</th>
                          <th className="p-2 text-right font-medium">{copy.net}</th>
                          <th className="p-2 text-right font-medium">{copy.vat}</th>
                        </tr>
                      </thead>
                      <tbody>
                        {payload.advance.groups.map((group, index) => {
                          const label = group.is_cost_passthrough
                            ? copy.passthroughGroup
                            : copy.ownGroup.replace("{rate}", group.vat_rate.replace(".", ","));
                          return (
                            <tr key={`${group.is_cost_passthrough}-${group.vat_rate}`} className="border-t border-border">
                              <td className="p-2">{label}</td>
                              <td className="p-2 text-right text-muted-foreground">{money(group.open_gross)}</td>
                              <td className="p-2 text-right">
                                <MoneyInput
                                  className={`${inputClass} ml-auto w-32 text-right`}
                                  aria-label={`${copy.gross}: ${label}`}
                                  value={form.split[index] ?? ""}
                                  onChange={(event) => {
                                    const split = [...form.split];
                                    split[index] = event.target.value;
                                    setForm({ ...form, split });
                                  }}
                                />
                              </td>
                              <td className="p-2 text-right">{money(preview.rows[index]?.net ?? 0)}</td>
                              <td className="p-2 text-right">{money(preview.rows[index]?.vat ?? 0)}</td>
                            </tr>
                          );
                        })}
                        <tr className="border-t border-border font-medium">
                          <td className="p-2">{copy.total}</td>
                          <td className="p-2 text-right text-muted-foreground">
                            {copy.advanceAmount}: {money(payload.advance.amount_gross)}
                          </td>
                          <td className="p-2 text-right" data-testid="invoice-draft-split-gross">
                            {money(preview.total.gross)}
                          </td>
                          <td className="p-2 text-right">{money(preview.total.net)}</td>
                          <td className="p-2 text-right">{money(preview.total.vat)}</td>
                        </tr>
                      </tbody>
                    </table>
                  </div>
                  {preview.difference !== 0 ? (
                    <p className="text-xs text-muted-foreground">
                      {copy.difference}: {money(preview.difference)}
                    </p>
                  ) : null}
                </section>
              ) : null}

              {payload.invoice_type !== "advance" && payload.lines_mode === "quote_positions" ? (
                <OrderBudgetIndicator
                  orderId={orderId}
                  lang={lang === "de" ? "de" : "ru"}
                  basis="invoiced"
                  deltaGross={ownLinesTotal?.gross ?? 0}
                  testId="invoice-draft-budget"
                />
              ) : null}
              {problem ? (
                <p role="alert" className="text-xs text-destructive">
                  {problem}
                </p>
              ) : null}
              <div className="flex justify-end">
                <Button
                  type="button"
                  disabled={busy || !dirty || Boolean(problem)}
                  onClick={() => void save()}
                  data-testid="invoice-draft-save"
                >
                  {busy ? <LoaderCircle className="mr-2 size-4 animate-spin" /> : null}
                  {copy.save}
                </Button>
              </div>
            </div>
          )}
        </div>
      </DialogContent>
    </Dialog>
  );
}
