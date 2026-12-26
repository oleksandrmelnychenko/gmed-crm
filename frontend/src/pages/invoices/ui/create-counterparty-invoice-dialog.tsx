import { useEffect, useMemo, useRef, useState } from "react";
import { ArrowLeft, Banknote, Building2, Calculator, Check, FileText, ListOrdered, LoaderCircle, Pencil, Plus, SlidersHorizontal, Trash2, UsersRound, X } from "lucide-react";

import { Button } from "@/components/ui/button";
import { CountrySelect, countryCodeFromStoredValue, countryNameForDisplay } from "@/components/ui/country-select";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { MoneyInput } from "@/components/ui/money-input";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { SectionHeading } from "@/components/ui/section-heading";
import { StatusChip } from "@/components/ui/status-chip";
import { Banner as ShellBanner, Field, inputClass, selectClass, textareaClass } from "@/components/ui-shell";
import { appDateKey } from "@/lib/app-time-zone";
import { formatMoneyAmount, normalizeMoneyInput, parseMoneyInput, roundCents } from "@/lib/money";

import {
  createCounterpartyInvoice,
  fetchInvoiceTaxProfiles,
  searchInvoiceRecipientDirectory,
} from "../data/invoice-api";
import { runAsyncAction } from "../model/async-action";
import {
  blankFreeFormLine,
  draftFreeFormRunningTotals,
  draftFreeFormTotals,
  freeFormVatChoices,
  freeFormVatValue,
  type DraftFreeFormLineForm,
} from "../model/draft-editor";
import {
  blankReceivedPayment,
  paymentMethodLabel,
  receivedAmount,
  receivedPaymentPayload,
  receivedPaymentProblem,
  receivedPaymentProblemText,
  type ReceivedPaymentForm,
} from "../model/document-terms";
import { catalogServiceLine, type CatalogServicePick } from "../model/catalog-service-line";
import { INVOICE_PAYMENT_METHODS } from "../model/payment-correction";
import { blankProviderCost, providerCostIncomplete, providerCostLine, type ProviderCostForm } from "../model/provider-cost";
import { localizeInvoiceError } from "../model/invoice-errors";
import { recipientEntityTypeLabel } from "../model/invoice-model";
import type {
  InvoiceDocumentLanguage,
  InvoiceItem,
  OrderOption,
  RecipientDirectoryItem,
  TaxProfileOption,
} from "../model/types";
import { CatalogServicePicker } from "./catalog-service-picker";
import { GuardedDateInput } from "./guarded-date-input";
import { ProviderCostsSection } from "./provider-costs-section";
import { RelatedOrderPicker } from "./related-order-picker";
import { ReleaseDueDateField } from "./release-due-date-field";

export type CounterpartyInvoiceFormState = {
  selectedRecord: RecipientDirectoryItem | null;
  contactName: string;
  isOrganisation: boolean;
  email: string;
  phone: string;
  addressSupplement: string;
  street: string;
  zip: string;
  city: string;
  country: string;
  vatId: string;
  taxNumber: string;
  buyerReference: string;
  currency: string;
  recipientLanguage: InvoiceDocumentLanguage;
  dueDate: string;
  serviceDateFrom: string;
  serviceDateTo: string;
  notes: string;
  internalNote: string;
  relatedOrder: OrderOption | null;
  receivedPayment: ReceivedPaymentForm;
  providerCosts: ProviderCostForm[];
  lines: DraftFreeFormLineForm[];
};

const CURRENCIES = ["EUR", "USD", "CHF", "GBP"] as const;

const CATALOGUE_LIMIT = 50;
const SEARCH_LIMIT_PER_TYPE = 8;

export function blankCounterpartyInvoiceForm(prepaid = false): CounterpartyInvoiceFormState {
  return {
    selectedRecord: null,
    contactName: "",
    isOrganisation: !prepaid,
    email: "",
    phone: "",
    addressSupplement: "",
    street: "",
    zip: "",
    city: "",
    country: "DE",
    vatId: "",
    taxNumber: "",
    buyerReference: "",
    currency: "EUR",
    recipientLanguage: "de",
    dueDate: "",
    serviceDateFrom: "",
    serviceDateTo: "",
    notes: "",
    internalNote: "",
    relatedOrder: null,
    receivedPayment: { ...blankReceivedPayment(), enabled: prepaid },
    providerCosts: [],
    lines: [blankFreeFormLine("line-0")],
  };
}

export function applyDirectoryRecordToForm(
  current: CounterpartyInvoiceFormState,
  item: RecipientDirectoryItem,
): CounterpartyInvoiceFormState {
  return {
    ...current,
    selectedRecord: item,
    contactName: item.display_name || "",
    isOrganisation: item.is_organisation,
    email: item.email ?? "",
    phone: item.phone ?? "",
    addressSupplement: item.address_supplement ?? "",
    street: item.address_street ?? "",
    zip: item.address_zip ?? "",
    city: item.address_city ?? "",
    country: countryCodeFromStoredValue(item.address_country),
    vatId: item.vat_id ?? "",
    taxNumber: item.tax_number ?? "",
  };
}

export function clearCounterpartyRecipient(
  current: CounterpartyInvoiceFormState,
  contactName = "",
): CounterpartyInvoiceFormState {
  const blank = blankCounterpartyInvoiceForm();
  return {
    ...current,
    selectedRecord: null,
    contactName,
    isOrganisation: blank.isOrganisation,
    email: blank.email,
    phone: blank.phone,
    addressSupplement: blank.addressSupplement,
    street: blank.street,
    zip: blank.zip,
    city: blank.city,
    country: blank.country,
    vatId: blank.vatId,
    taxNumber: blank.taxNumber,
  };
}

export function counterpartyRecipientAddressIncomplete(form: CounterpartyInvoiceFormState): boolean {
  return [form.street, form.zip, form.city, form.country].some((part) => !part.trim());
}

export function counterpartyRecipientSummary(form: CounterpartyInvoiceFormState, lang: "de" | "ru" = "de"): {
  address: string;
  contact: string;
} {
  const join = (parts: string[]) => parts.map((part) => part.trim()).filter(Boolean).join(" · ");
  const place = [form.zip.trim(), form.city.trim()].filter(Boolean).join(" ");
  return {
    address: join([form.addressSupplement, form.street, place, countryNameForDisplay(form.country, lang)]),
    contact: join([
      form.vatId.trim() ? `USt-IdNr. ${form.vatId.trim()}` : "",
      form.taxNumber.trim() ? `St.-Nr. ${form.taxNumber.trim()}` : "",
      form.email,
      form.phone,
    ]),
  };
}

export function counterpartyLineHasExtras(line: DraftFreeFormLineForm): boolean {
  return [line.serviceDate, line.unit, line.discountPercent, line.comment].some((value) => value.trim() !== "");
}

export function counterpartyFormDirty(form: CounterpartyInvoiceFormState): boolean {
  const blank = blankCounterpartyInvoiceForm();
  const typed = [
    form.contactName, form.email, form.phone, form.addressSupplement, form.street, form.zip, form.city,
    form.vatId, form.taxNumber, form.buyerReference, form.dueDate, form.serviceDateFrom, form.serviceDateTo,
    form.notes, form.internalNote,
  ].some((value) => value.trim() !== "");
  return typed
    || Boolean(form.selectedRecord || form.relatedOrder || form.receivedPayment.receivedOn || form.receivedPayment.amount.trim())
    || form.country !== blank.country
    || form.currency !== blank.currency
    || form.recipientLanguage !== blank.recipientLanguage
    || form.providerCosts.length > 0
    || form.lines.length !== 1
    || form.lines.some((line) => line.description.trim() !== "" || line.unitPriceNet.trim() !== ""
      || line.quantity.trim() !== "1" || counterpartyLineHasExtras(line));
}

const lineFilled = (line: DraftFreeFormLineForm) =>
  Boolean(line.description.trim() || line.unitPriceNet.trim()) || counterpartyLineHasExtras(line);

/** The own services and what clinics were paid; the empty first row counts only while it stands alone. */
export function counterpartyInvoiceLines(form: CounterpartyInvoiceFormState, profiles: readonly TaxProfileOption[] = []): DraftFreeFormLineForm[] {
  if (form.providerCosts.length === 0) return form.lines;
  return [...form.lines.filter(lineFilled), ...form.providerCosts.map((cost) => providerCostLine(cost, profiles, form.recipientLanguage))];
}

export function counterpartyInvoiceFormProblem(
  form: CounterpartyInvoiceFormState,
  lang: "de" | "ru",
  today: string = appDateKey(),
): string | null {
  const hasRecipient = Boolean(
    form.selectedRecord?.provider_id ||
      form.selectedRecord?.provider_doctor_id ||
      form.selectedRecord?.payer_patient_id ||
      form.contactName.trim(),
  );
  if (!hasRecipient) {
    return lang === "de"
      ? "Bitte einen Empfänger wählen oder einen Namen angeben."
      : "Выберите получателя или укажите имя / организацию.";
  }
  if (form.serviceDateFrom && form.serviceDateTo && form.serviceDateFrom > form.serviceDateTo) {
    return lang === "de"
      ? "Das Startdatum des Leistungszeitraums darf nicht nach dem Enddatum liegen."
      : "Дата начала периода услуг не может быть позже даты окончания.";
  }
  if (form.providerCosts.some(providerCostIncomplete)) {
    return lang === "de" ? "Anbieter und Betrag der Kosten angeben." : "Укажите провайдера и сумму расхода.";
  }
  const lines = counterpartyInvoiceLines(form);
  if (lines.length === 0) {
    return lang === "de"
      ? "Bitte mindestens eine Rechnungsposition hinzufügen."
      : "Добавьте хотя бы одну позицию счёта.";
  }
  for (const line of lines) {
    if (!line.description.trim()) {
      return lang === "de"
        ? "Bitte für jede Position eine Beschreibung angeben."
        : "Укажите описание для каждой позиции.";
    }
    const qty = parseMoneyInput(line.quantity);
    if (!Number.isFinite(qty) || qty <= 0) {
      return lang === "de"
        ? "Die Menge muss größer als 0 sein."
        : "Количество должно быть больше нуля.";
    }
    const price = parseMoneyInput(line.unitPriceNet);
    if (!Number.isFinite(price) || price < 0) {
      return lang === "de"
        ? "Bitte einen gültigen Nettopreis (>= 0) eingeben."
        : "Введите корректную цену нетто (>= 0).";
    }
    if (!line.taxProfileId) {
      const vat = line.vatRate.trim() === "" ? 0 : parseMoneyInput(line.vatRate);
      if (!Number.isFinite(vat) || vat < 0 || vat > 100) {
        return lang === "de"
          ? "Der USt.-Satz muss zwischen 0 und 100 % liegen."
          : "Ставка НДС должна быть от 0 до 100 %.";
      }
    }
    if (line.discountPercent.trim() !== "") {
      const discount = parseMoneyInput(line.discountPercent);
      if (!Number.isFinite(discount) || discount < 0 || discount > 100) {
        return lang === "de"
          ? "Der Rabatt muss zwischen 0 und 100 % liegen."
          : "Скидка должна быть от 0 до 100 %.";
      }
    }
  }
  const totals = draftFreeFormTotals(lines);
  if (totals && totals.gross <= 0) {
    return lang === "de"
      ? "Der Rechnungsbetrag muss größer als 0 sein."
      : "Сумма счёта должна быть больше нуля.";
  }
  if (form.receivedPayment.enabled && !form.receivedPayment.amount.trim()) {
    return lang === "de" ? "Betrag der Vorauszahlung angeben." : "Укажите сумму предоплаты.";
  }
  const received = receivedPaymentProblem(form.receivedPayment, totals?.gross ?? 0, today);
  return received ? receivedPaymentProblemText(received, lang === "de") : null;
}

export function buildCounterpartyInvoicePayload(
  form: CounterpartyInvoiceFormState,
  requestId: string,
  profiles: readonly TaxProfileOption[] = [],
): Record<string, unknown> {
  const text = (value: string) => value.trim() || null;
  const record = form.selectedRecord;
  const providerId = record?.provider_id ?? (record?.entity_type === "provider" ? record.entity_id : null);
  const providerDoctorId =
    record?.provider_doctor_id ?? (record?.entity_type === "provider_doctor" ? record.entity_id : null);
  const payerPatientId =
    record?.payer_patient_id ?? (record?.entity_type === "patient" ? record.entity_id : null);

  return {
    request_id: requestId,
    provider_id: providerDoctorId ? null : providerId,
    provider_doctor_id: providerDoctorId,
    payer_patient_id: providerId || providerDoctorId ? null : payerPatientId,
    entity_type: record?.entity_type ?? "custom",
    entity_id: record?.entity_id ?? null,
    payer_contact_name: text(form.contactName),
    payer_contact_is_organisation: form.isOrganisation,
    payer_contact_email: text(form.email),
    payer_contact_phone: text(form.phone),
    payer_address_supplement: text(form.addressSupplement),
    payer_address_street: text(form.street),
    payer_address_zip: text(form.zip),
    payer_address_city: text(form.city),
    payer_address_country: text(form.country),
    payer_vat_id: text(form.vatId),
    payer_tax_number: text(form.taxNumber),
    payer_buyer_reference: text(form.buyerReference),
    currency: form.currency || "EUR",
    recipient_language: form.recipientLanguage || "de",
    due_date: form.dueDate || null,
    service_date_from: form.serviceDateFrom || null,
    service_date_to: form.serviceDateTo || null,
    notes: text(form.notes),
    internal_note: text(form.internalNote),
    related_order_id: form.relatedOrder?.id ?? null,
    payment_received: receivedPaymentPayload(form.receivedPayment),
    line_items: counterpartyInvoiceLines(form, profiles).map((line) => ({
      description: line.description.trim(),
      service_date: line.serviceDate || null,
      quantity: normalizeMoneyInput(line.quantity) ?? line.quantity,
      unit: text(line.unit),
      unit_price_net: normalizeMoneyInput(line.unitPriceNet) ?? line.unitPriceNet,
      ...(line.taxProfileId
        ? { tax_profile_id: line.taxProfileId }
        : {
            vat_rate: normalizeMoneyInput(line.vatRate || "0") ?? "0",
            vat_category: line.vatCategory || "standard",
          }),
      discount_percent: line.discountPercent.trim()
        ? normalizeMoneyInput(line.discountPercent) ?? line.discountPercent
        : null,
      comment: text(line.comment),
    })),
  };
}

type Props = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  lang: string;
  canLinkOrder?: boolean;
  onCreated: (invoice: InvoiceItem) => void;
  embedded?: boolean;
  /** Closes money that came before there was an order: who paid, when, how much. */
  prepaid?: boolean;
  onBusyChange?: (busy: boolean) => void;
  onDirtyChange?: (dirty: boolean) => void;
};

type RecipientEntry = "search" | "manual";

const RECIPIENT_REFUSAL = /payer|recipient|address|street|zip|city|country|vat|tax number|e-?mail|phone/i;

function RecipientChip({ entityType, lang }: { entityType: string; lang: "de" | "ru" }) {
  const label = recipientEntityTypeLabel(entityType, lang);
  if (!label) return null;
  return <StatusChip tone={entityType === "provider" ? "info" : "neutral"} className="shrink-0 text-[11px] leading-4">{label}</StatusChip>;
}

function recipientDetails(item: RecipientDirectoryItem) {
  return [...new Set([item.subtitle, item.address_city, item.email].filter(Boolean))].join(" · ");
}

export function CreateCounterpartyInvoiceDialog(props: Props) {
  if (!props.open) return null;
  return <CreateCounterpartyInvoiceDialogContent {...props} />;
}

function CreateCounterpartyInvoiceDialogContent(props: Props) {
  const { open, onOpenChange, lang, onCreated, onBusyChange, onDirtyChange } = props;
  const canLinkOrder = props.canLinkOrder ?? false;
  const embedded = props.embedded ?? false;
  const prepaid = props.prepaid ?? false;
  const uiLang: "de" | "ru" = lang === "de" ? "de" : "ru";
  const de = uiLang === "de";

  const [form, setForm] = useState<CounterpartyInvoiceFormState>(() => blankCounterpartyInvoiceForm(prepaid));
  const [recipientEntry, setRecipientEntry] = useState<RecipientEntry>("search");
  const [recipientFieldsOpen, setRecipientFieldsOpen] = useState(false);
  const [openLineExtras, setOpenLineExtras] = useState<ReadonlySet<string>>(() => new Set());
  const [searchQuery, setSearchQuery] = useState("");
  const [directory, setDirectory] = useState<{
    query: string;
    items: RecipientDirectoryItem[];
    failed: boolean;
  } | null>(null);
  const [taxProfiles, setTaxProfiles] = useState<TaxProfileOption[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const requestIdRef = useRef<string>("");
  const lastDirtyRef = useRef(false);
  const nextLineSeqRef = useRef(1);

  const dirty = counterpartyFormDirty(form);
  const [receivedDateRefused, setReceivedDateRefused] = useState(false);
  const setReceived = (next: Partial<ReceivedPaymentForm>) => commitForm({ ...form, receivedPayment: { ...form.receivedPayment, ...next } });

  function commitForm(next: CounterpartyInvoiceFormState) {
    setForm(next);
    const nextDirty = counterpartyFormDirty(next);
    if (nextDirty !== lastDirtyRef.current) {
      lastDirtyRef.current = nextDirty;
      onDirtyChange?.(nextDirty);
    }
  }

  const { selectedRecord } = form;
  const directoryQuery = searchQuery.trim();
  const searching = !selectedRecord && recipientEntry === "search";
  const directoryBusy = !directory || directory.query !== directoryQuery;
  const directoryItems = !directoryBusy && directory ? directory.items : [];
  // The invoice is the patient's own: name and address come from the card, the rest stays on the balance.
  const ownPatient = prepaid && selectedRecord?.entity_type === "patient";
  const showRecipientFields = selectedRecord ? recipientFieldsOpen && !ownPatient : recipientEntry === "manual";
  const summary = counterpartyRecipientSummary(form, uiLang);

  useEffect(() => {
    requestIdRef.current =
      typeof crypto !== "undefined" && typeof crypto.randomUUID === "function"
        ? crypto.randomUUID()
        : `${Date.now()}-${Math.random().toString(16).slice(2)}`;
    let cancelled = false;
    fetchInvoiceTaxProfiles()
      .then((profiles) => {
        if (cancelled) return;
        setTaxProfiles(profiles);
        const standard = profiles.find((p) => Number(p.vat_rate) === 19 && p.vat_category === "standard");
        if (standard) {
          setForm((current) => ({
            ...current,
            lines: current.lines.map((line) =>
              !line.taxProfileId
                ? {
                    ...line,
                    taxProfileId: standard.id,
                    vatRate: String(standard.vat_rate).replace(".", ","),
                    vatCategory: standard.vat_category,
                  }
                : line,
            ),
          }));
        }
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    if (!searching) return;
    let cancelled = false;
    const timer = window.setTimeout(() => {
      searchInvoiceRecipientDirectory(
        directoryQuery
          ? { search: directoryQuery, limit: SEARCH_LIMIT_PER_TYPE }
          : { entityType: prepaid ? "patient" : "provider", limit: CATALOGUE_LIMIT },
      )
        .then((items) => {
          if (!cancelled) setDirectory({ query: directoryQuery, items, failed: false });
        })
        .catch(() => {
          if (!cancelled) setDirectory({ query: directoryQuery, items: [], failed: true });
        });
    }, 180);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [searching, directoryQuery, prepaid]);

  const standardTaxProfile = useMemo(
    () => taxProfiles.find((p) => Number(p.vat_rate) === 19 && p.vat_category === "standard"),
    [taxProfiles],
  );
  const totals = useMemo(() => draftFreeFormRunningTotals(counterpartyInvoiceLines(form, taxProfiles)), [form, taxProfiles]);
  const problem = useMemo(() => counterpartyInvoiceFormProblem(form, uiLang), [form, uiLang]);
  const money = (value: unknown) => formatMoneyAmount(value, form.currency || "EUR");

  const setField = (patch: Partial<CounterpartyInvoiceFormState>) => {
    commitForm({ ...form, ...patch });
  };

  const setLine = (index: number, patch: Partial<DraftFreeFormLineForm>) => {
    commitForm({
      ...form,
      lines: form.lines.map((line, i) => (i === index ? { ...line, ...patch } : line)),
    });
  };

  const removeLine = (index: number) => {
    commitForm({
      ...form,
      lines: form.lines.filter((_, i) => i !== index),
    });
  };

  const addCatalogService = (pick: CatalogServicePick) => {
    const key = `line-${nextLineSeqRef.current}`;
    nextLineSeqRef.current += 1;
    // The empty row the window opens with makes room for the first service.
    commitForm({ ...form, lines: [...form.lines.filter(lineFilled), catalogServiceLine(key, pick, taxProfiles, form.recipientLanguage)] });
  };

  const addProviderCost = () => {
    const key = `cost-${nextLineSeqRef.current}`;
    nextLineSeqRef.current += 1;
    commitForm({ ...form, providerCosts: [...form.providerCosts, blankProviderCost(key)] });
  };

  const addLine = () => {
    const nextSeq = nextLineSeqRef.current;
    nextLineSeqRef.current = nextSeq + 1;
    const next = blankFreeFormLine(`line-${nextSeq}`);
    if (standardTaxProfile) {
      next.taxProfileId = standardTaxProfile.id;
      next.vatRate = String(standardTaxProfile.vat_rate).replace(".", ",");
      next.vatCategory = standardTaxProfile.vat_category;
    }
    commitForm({ ...form, lines: [...form.lines, next] });
  };

  const toggleLineExtras = (key: string, show: boolean) =>
    setOpenLineExtras((current) => {
      const next = new Set(current);
      if (show) next.add(key);
      else next.delete(key);
      return next;
    });

  function pickRecord(item: RecipientDirectoryItem) {
    const next = applyDirectoryRecordToForm(form, item);
    commitForm(next);
    setRecipientFieldsOpen(counterpartyRecipientAddressIncomplete(next));
    setSearchQuery("");
  }

  function backToSearch() {
    commitForm(clearCounterpartyRecipient(form));
    setRecipientEntry("search");
    setRecipientFieldsOpen(false);
    setSearchQuery("");
    window.setTimeout(
      () => document.getElementById("counterparty-recipient-select")?.focus({ preventScroll: true }),
      0,
    );
  }

  function enterManually() {
    commitForm(clearCounterpartyRecipient(form, searchQuery.trim()));
    setRecipientEntry("manual");
    setRecipientFieldsOpen(false);
  }

  async function handleSubmit() {
    if (busy || problem) return;
    setBusy(true);
    onBusyChange?.(true);
    setError(null);
    await runAsyncAction(
      async () => {
        const payload = buildCounterpartyInvoicePayload(ownPatient ? { ...form, relatedOrder: null } : form, requestIdRef.current, taxProfiles);
        const created = await createCounterpartyInvoice(payload);
        lastDirtyRef.current = false;
        onDirtyChange?.(false);
        onOpenChange(false);
        onCreated(created);
      },
      (err) => {
        if (selectedRecord && RECIPIENT_REFUSAL.test(err instanceof Error ? err.message : "")) {
          setRecipientFieldsOpen(true);
        }
        setError(
          localizeInvoiceError(
            err,
            uiLang,
            de
              ? "Die Rechnung konnte nicht erstellt werden."
              : "Не удалось создать счёт контрагенту.",
          ),
        );
      },
      () => {
        setBusy(false);
        onBusyChange?.(false);
      },
    );
  }

  const received = form.receivedPayment.enabled ? receivedAmount(form.receivedPayment, totals.gross) : Number.NaN;
  const receivedRows: [string, number][] = Number.isFinite(received) && received > 0
    ? [
        [de ? "Erhalten" : "Получено", received],
        [de ? "Noch zu zahlen" : "Осталось оплатить", Math.max(0, roundCents(totals.gross - received))],
        ...(received > totals.gross ? [[ownPatient ? (de ? "Auf das Patientenkonto" : "На баланс пациента") : de ? "Überzahlung" : "Переплата", roundCents(received - totals.gross)] as [string, number]] : []),
      ]
    : [];

  const recipientFields = (
    <div className="grid min-w-0 gap-3 sm:grid-cols-2" data-testid="counterparty-recipient-fields">
      <Field htmlFor="counterparty-contactName" label={de ? "Name / Organisation *" : "Имя / организация *"}>
        <Input id="counterparty-contactName"
          className={inputClass}
          value={form.contactName}
          data-testid="counterparty-contact-name"
          onChange={(event) => setField({ contactName: event.target.value })}
        />
      </Field>
      <div className="flex items-end">
        <label className="flex min-h-10 w-full cursor-pointer items-center gap-2 rounded-lg border border-input bg-card px-3 py-1.5 text-[13px] font-medium text-foreground hover:bg-muted has-checked:border-primary has-checked:bg-primary has-checked:text-primary-foreground has-focus-visible:outline-2 has-focus-visible:outline-offset-2 has-focus-visible:outline-ring sm:min-h-9">
          <input
            type="checkbox"
            className="peer sr-only forced-colors:not-sr-only"
            checked={form.isOrganisation}
            data-testid="counterparty-is-organisation"
            onChange={(event) => setField({ isOrganisation: event.target.checked })}
          />
          <span aria-hidden="true" className="grid size-4 shrink-0 place-items-center rounded-sm border border-current peer-checked:[&>svg]:visible forced-colors:hidden">
            <Check className="invisible size-3" strokeWidth={3} />
          </span>
          {de ? "Organisation / Unternehmen" : "Организация / компания"}
        </label>
      </div>
      <Field htmlFor="counterparty-addressSupplement" label={de ? "Adresszusatz" : "Доп. строка адреса"}>
        <Input id="counterparty-addressSupplement"
          className={inputClass}
          value={form.addressSupplement}
          data-testid="counterparty-address-supplement"
          onChange={(event) => setField({ addressSupplement: event.target.value })}
        />
      </Field>
      <Field htmlFor="counterparty-street" label={de ? "Straße & Hausnr." : "Улица и дом"}>
        <Input id="counterparty-street"
          className={inputClass}
          value={form.street}
          data-testid="counterparty-address-street"
          onChange={(event) => setField({ street: event.target.value })}
        />
      </Field>
      <div className="grid gap-3 sm:col-span-2 sm:grid-cols-3">
        <Field htmlFor="counterparty-zip" label={de ? "PLZ" : "Индекс"}>
          <Input id="counterparty-zip"
            className={inputClass}
            value={form.zip}
            data-testid="counterparty-address-zip"
            onChange={(event) => setField({ zip: event.target.value })}
          />
        </Field>
        <Field htmlFor="counterparty-city" label={de ? "Stadt" : "Город"}>
          <Input id="counterparty-city"
            className={inputClass}
            value={form.city}
            data-testid="counterparty-address-city"
            onChange={(event) => setField({ city: event.target.value })}
          />
        </Field>
        <Field htmlFor="counterparty-country" label={de ? "Land" : "Страна"}>
          <CountrySelect id="counterparty-country"
            className={selectClass}
            lang={uiLang}
            value={form.country}
            onChange={(code) => setField({ country: code ?? "" })}
          />
        </Field>
      </div>
      <Field htmlFor="counterparty-email" label="Email">
        <Input id="counterparty-email"
          className={inputClass}
          value={form.email}
          data-testid="counterparty-email"
          onChange={(event) => setField({ email: event.target.value })}
        />
      </Field>
      <Field htmlFor="counterparty-phone" label={de ? "Telefon" : "Телефон"}>
        <Input id="counterparty-phone"
          className={inputClass}
          value={form.phone}
          onChange={(event) => setField({ phone: event.target.value })}
        />
      </Field>
      <Field htmlFor="counterparty-vatId" label="USt-IdNr.">
        <Input id="counterparty-vatId"
          className={inputClass}
          placeholder="DE123456789"
          value={form.vatId}
          data-testid="counterparty-vat-id"
          onChange={(event) => setField({ vatId: event.target.value })}
        />
      </Field>
      <Field htmlFor="counterparty-taxNumber" label={de ? "Steuernummer" : "Налоговый номер"}>
        <Input id="counterparty-taxNumber"
          className={inputClass}
          value={form.taxNumber}
          onChange={(event) => setField({ taxNumber: event.target.value })}
        />
      </Field>
    </div>
  );

  const bodyAndFooter = (
    <>
        <div className="min-h-0 min-w-0 flex-1 overflow-y-auto overscroll-contain bg-muted [scrollbar-gutter:stable]" data-testid="counterparty-scroll-body">
          <div className="grid min-w-0 gap-3 p-3 sm:p-4 lg:grid-cols-[minmax(0,1fr)_22rem]">
            <div className="min-w-0 space-y-3">
          <section className="min-w-0 space-y-3 rounded-xl border border-border/50 bg-card p-3.5" data-testid="counterparty-recipient">
            <div className="flex min-w-0 flex-wrap items-center justify-between gap-x-3 gap-y-1">
              <h3><SectionHeading icon={UsersRound}>{de ? "Empfänger" : "Кому"}</SectionHeading></h3>
              {searching ? (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  onClick={enterManually}
                  data-testid="counterparty-enter-manually"
                >
                  <Pencil aria-hidden="true" />
                  {de ? "Manuell eingeben" : "Ввести вручную"}
                </Button>
              ) : !selectedRecord && recipientEntry === "manual" ? (
                <Button type="button" variant="ghost" size="sm" onClick={backToSearch} data-testid="counterparty-back-to-search">
                  <ArrowLeft aria-hidden="true" />
                  {de ? "Aus dem System wählen" : "Выбрать из системы"}
                </Button>
              ) : null}
            </div>

            {searching ? (
              <NativeComboboxSelect
                id="counterparty-recipient-select"
                className={selectClass}
                value=""
                hidePlaceholderOption
                data-testid="counterparty-directory-search"
                aria-label={de ? "Empfänger suchen" : "Поиск получателя"}
                onSearchChange={setSearchQuery}
                searchPlaceholder={de ? "Klinik, Arzt, Patient oder Kontakt" : "Клиника, врач, пациент или контакт"}
                emptyLabel={
                  directoryBusy
                    ? de
                      ? "Suche…"
                      : "Поиск…"
                    : directory?.failed
                      ? de
                        ? "Verzeichnis nicht verfügbar."
                        : "Справочник недоступен."
                      : de
                        ? "Nichts gefunden."
                        : "Ничего не найдено."
                }
                onChange={(event) => {
                  const chosen = directoryItems.find(
                    (item) => `${item.entity_type}:${item.entity_id}` === event.target.value,
                  );
                  if (chosen) pickRecord(chosen);
                }}
              >
                <option value="">
                  {prepaid
                    ? (de ? "Patient, Anfrage oder Kontakt wählen…" : "Выберите пациента, лида или контакт…")
                    : de
                      ? "Klinik, Arzt, Patient oder Kontakt wählen…"
                      : "Выберите клинику, врача, пациента или контакт…"}
                </option>
                {directoryItems.map((item) => {
                  const kind = recipientEntityTypeLabel(item.entity_type, uiLang);
                  const details = recipientDetails(item);
                  const key = `${item.entity_type}:${item.entity_id}`;
                  return (
                    <option
                      key={key}
                      value={key}
                      data-search-text={[item.display_name, kind, details, directoryQuery].filter(Boolean).join(" ")}
                    >
                      {[item.display_name, kind, details].filter(Boolean).join(" · ")}
                    </option>
                  );
                })}
              </NativeComboboxSelect>
            ) : null}

            {selectedRecord ? (
              <div
                className="flex items-start gap-2.5 rounded-lg border border-border bg-muted/45 px-3 py-2.5"
                data-testid="counterparty-selected-record"
              >
                <Check aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-foreground" />
                <div className="min-w-0 flex-1 space-y-0.5">
                  <div className="flex flex-wrap items-center gap-x-2 gap-y-0.5">
                    <span className="break-words text-[13px] font-semibold leading-5 text-foreground">
                      {form.contactName.trim() || selectedRecord.display_name}
                    </span>
                    <RecipientChip entityType={selectedRecord.entity_type} lang={uiLang} />
                  </div>
                  {summary.address ? (
                    <p className="break-words text-xs leading-4 text-muted-foreground" data-testid="counterparty-selected-address">{summary.address}</p>
                  ) : null}
                  {summary.contact ? (
                    <p className="break-words text-xs leading-4 text-muted-foreground">{summary.contact}</p>
                  ) : null}
                </div>
                <div className="flex shrink-0 items-center gap-1">
                  {ownPatient ? null : (
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      aria-expanded={recipientFieldsOpen}
                      data-testid="counterparty-edit-recipient"
                      onClick={() => setRecipientFieldsOpen((current) => !current)}
                    >
                      <Pencil aria-hidden="true" />
                      {de ? "Ändern" : "Изменить"}
                    </Button>
                  )}
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-sm"
                    title={de ? "Anderen Empfänger wählen" : "Выбрать другого получателя"}
                    aria-label={de ? "Anderen Empfänger wählen" : "Выбрать другого получателя"}
                    data-testid="counterparty-reset-recipient"
                    onClick={backToSearch}
                  >
                    <X aria-hidden="true" className="size-3.5" />
                  </Button>
                </div>
              </div>
            ) : null}

            {showRecipientFields ? recipientFields : null}
          </section>

          {prepaid ? (
            <section className="space-y-3 rounded-xl border border-border/50 bg-card p-3.5" data-testid="counterparty-received-payment">
              <h3><SectionHeading icon={Banknote}>{de ? "Erhaltene Vorauszahlung" : "Полученная предоплата"}</SectionHeading></h3>
              <div className="grid gap-3 sm:grid-cols-3">
                <Field htmlFor="counterparty-receivedOn" label={de ? "Eingegangen am *" : "Дата поступления *"}>
                  <GuardedDateInput id="counterparty-receivedOn" className={inputClass} max={appDateKey()} value={form.receivedPayment.receivedOn}
                    onRefusedChange={setReceivedDateRefused} onChange={(event) => setReceived({ receivedOn: event.target.value })} />
                </Field>
                <Field htmlFor="counterparty-receivedAmount" label={de ? "Betrag *" : "Сумма *"}>
                  <MoneyInput id="counterparty-receivedAmount" className={`${inputClass} text-right`} value={form.receivedPayment.amount}
                    onChange={(event) => setReceived({ amount: event.target.value })} />
                </Field>
                <Field htmlFor="counterparty-receivedMethod" label={de ? "Zahlungsart" : "Способ оплаты"}>
                  <NativeComboboxSelect id="counterparty-receivedMethod" className={selectClass} value={form.receivedPayment.method}
                    onChange={(event) => setReceived({ method: event.target.value })}>
                    {INVOICE_PAYMENT_METHODS.map((method) => <option key={method} value={method}>{paymentMethodLabel(method, de)}</option>)}
                  </NativeComboboxSelect>
                </Field>
              </div>
            </section>
          ) : null}

          <section className="space-y-3 rounded-xl border border-border/60 bg-card p-3.5">
            <h3><SectionHeading icon={ListOrdered}>{de ? "Positionen" : "Позиции"}</SectionHeading></h3>
            {prepaid ? (
              <CatalogServicePicker de={de} currency={form.currency} effectiveOn={form.serviceDateTo} disabled={busy} onPick={addCatalogService} />
            ) : null}

            <div className="space-y-2.5">
              {form.lines.map((line, index) => {
                const extrasOpen = openLineExtras.has(line.key) || counterpartyLineHasExtras(line);
                const lineTotals = draftFreeFormTotals([line]);
                const vatChoices = taxProfiles.length > 0 ? freeFormVatChoices(taxProfiles, line, uiLang) : [];
                return (
                  <div
                    key={line.key}
                    className="space-y-2 rounded-lg border border-border/70 p-3"
                    data-testid={`counterparty-line-${index}`}
                  >
                    <div className="grid min-w-0 grid-cols-2 gap-2 sm:grid-cols-[4.5rem_7.5rem_minmax(0,1fr)]">
                      <Field className="col-span-2 min-w-0 sm:col-span-3" htmlFor={`counterparty-${line.key}-description`} label={de ? "Leistung *" : "Услуга / позиция *"}>
                        <Input
                          id={`counterparty-${line.key}-description`}
                          className={inputClass}
                          value={line.description}
                          data-testid={`counterparty-line-description-${index}`}
                          onChange={(event) => setLine(index, { description: event.target.value })}
                        />
                      </Field>
                      <Field className="min-w-0" htmlFor={`counterparty-${line.key}-quantity`} label={de ? "Menge" : "Кол-во"}>
                        <Input
                          id={`counterparty-${line.key}-quantity`}
                          className={inputClass}
                          inputMode="decimal"
                          value={line.quantity}
                          data-testid={`counterparty-line-qty-${index}`}
                          onChange={(event) => setLine(index, { quantity: event.target.value })}
                        />
                      </Field>
                      <Field className="min-w-0" htmlFor={`counterparty-${line.key}-unitPriceNet`} label={de ? "Nettopreis *" : "Цена нетто *"}>
                        <MoneyInput
                          allowZero
                          hideMessage
                          id={`counterparty-${line.key}-unitPriceNet`}
                          className={`${inputClass} text-right`}
                          value={line.unitPriceNet}
                          data-testid={`counterparty-line-price-${index}`}
                          onChange={(event) => setLine(index, { unitPriceNet: event.target.value })}
                        />
                      </Field>
                      {taxProfiles.length > 0 ? (
                        <Field className="col-span-2 min-w-0 sm:col-span-1" htmlFor={`counterparty-${line.key}-taxProfileId`} label={de ? "USt." : "НДС"}>
                          <NativeComboboxSelect
                            id={`counterparty-${line.key}-taxProfileId`}
                            className={selectClass}
                            aria-label={de ? "Steuerprofil" : "Налоговый профиль"}
                            value={freeFormVatValue(line)}
                            onChange={(event) => {
                              const choice = vatChoices.find(
                                (item) => item.value === event.target.value,
                              );
                              if (choice) setLine(index, choice.patch);
                            }}
                          >
                            {vatChoices.map((choice) => (
                              <option key={choice.value} value={choice.value}>
                                {choice.label}
                              </option>
                            ))}
                          </NativeComboboxSelect>
                        </Field>
                      ) : (
                        <Field className="col-span-2 min-w-0 sm:col-span-1" htmlFor={`counterparty-${line.key}-vatRate`} label={de ? "USt. %" : "НДС %"}>
                          <Input
                            id={`counterparty-${line.key}-vatRate`}
                            className={inputClass}
                            inputMode="decimal"
                            value={line.vatRate}
                            onChange={(event) => setLine(index, { vatRate: event.target.value, taxProfileId: "" })}
                          />
                        </Field>
                      )}
                    </div>

                    {extrasOpen ? (
                      <div className="grid min-w-0 grid-cols-2 gap-2 sm:grid-cols-[9.5rem_6rem_6rem_minmax(0,1fr)]" data-testid={`counterparty-line-extras-${index}`}>
                        <Field className="col-span-2 min-w-0 sm:col-span-1" htmlFor={`counterparty-${line.key}-serviceDate`} label={de ? "Leistungsdatum" : "Дата услуги"}>
                          <Input
                            id={`counterparty-${line.key}-serviceDate`}
                            type="date"
                            className={inputClass}
                            value={line.serviceDate}
                            onChange={(event) => setLine(index, { serviceDate: event.target.value })}
                          />
                        </Field>
                        <Field className="min-w-0" htmlFor={`counterparty-${line.key}-unit`} label={de ? "Einheit" : "Единица"}>
                          <Input
                            id={`counterparty-${line.key}-unit`}
                            className={inputClass}
                            value={line.unit}
                            onChange={(event) => setLine(index, { unit: event.target.value })}
                          />
                        </Field>
                        <Field className="min-w-0" htmlFor={`counterparty-${line.key}-discountPercent`} label={de ? "Rabatt %" : "Скидка %"}>
                          <Input
                            id={`counterparty-${line.key}-discountPercent`}
                            className={inputClass}
                            inputMode="decimal"
                            value={line.discountPercent}
                            onChange={(event) => setLine(index, { discountPercent: event.target.value })}
                          />
                        </Field>
                        <Field className="col-span-2 min-w-0 sm:col-span-1" htmlFor={`counterparty-${line.key}-comment`} label={de ? "Anmerkung zur Position" : "Примечание к позиции"}>
                          <Input
                            id={`counterparty-${line.key}-comment`}
                            className={inputClass}
                            maxLength={300}
                            value={line.comment}
                            onChange={(event) => setLine(index, { comment: event.target.value })}
                          />
                        </Field>
                      </div>
                    ) : null}

                    <div className="flex min-w-0 flex-wrap items-center justify-between gap-x-3 gap-y-1">
                      <div className="flex items-center gap-1">
                        <Button
                          type="button"
                          variant="ghost"
                          size="xs"
                          className="text-muted-foreground hover:text-foreground"
                          aria-expanded={extrasOpen}
                          disabled={counterpartyLineHasExtras(line)}
                          data-testid={`counterparty-line-more-${index}`}
                          onClick={() => toggleLineExtras(line.key, !extrasOpen)}
                        >
                          <SlidersHorizontal aria-hidden="true" />
                          {de ? "Datum, Einheit, Rabatt" : "Дата, единица, скидка"}
                        </Button>
                        <Button
                          type="button"
                          variant="ghost"
                          size="icon-sm"
                          className="text-muted-foreground hover:text-destructive"
                          disabled={form.lines.length <= 1}
                          onClick={() => removeLine(index)}
                          title={de ? "Position entfernen" : "Удалить позицию"}
                          aria-label={de ? "Position entfernen" : "Удалить позицию"}
                        >
                          <Trash2 aria-hidden="true" className="size-4" />
                        </Button>
                      </div>
                      <span className="text-sm font-medium tabular-nums text-foreground" data-testid={`counterparty-line-total-${index}`}>
                        {lineTotals ? money(lineTotals.gross) : "—"}
                      </span>
                    </div>
                  </div>
                );
              })}
            </div>

            <div className="flex flex-wrap items-center justify-between gap-x-5 gap-y-2 border-t border-border pt-2.5">
              <Button type="button" size="sm" onClick={addLine} data-testid="counterparty-add-line">
                <Plus aria-hidden="true" />
                {de ? "Position hinzufügen" : "Добавить позицию"}
              </Button>
              <div className="flex flex-wrap justify-end gap-x-4 gap-y-1 text-xs tabular-nums lg:hidden">
                <span className="text-muted-foreground">
                  {de ? "Netto" : "Нетто"}: {money(totals.net)}
                </span>
                <span className="text-muted-foreground">
                  {de ? "USt." : "НДС"}: {money(totals.vat)}
                </span>
                <span className="font-semibold text-foreground">
                  {de ? "Brutto" : "Итого"}: {money(totals.gross)}
                </span>
              </div>
            </div>
          </section>

          {prepaid ? (
            <ProviderCostsSection de={de} costs={form.providerCosts} disabled={busy} onAdd={addProviderCost} onChange={(providerCosts) => setField({ providerCosts })} />
          ) : null}

          <section className="space-y-3 rounded-xl border border-border/50 bg-card p-3.5">
            <h3><SectionHeading icon={FileText}>{de ? "Details" : "Детали"}</SectionHeading></h3>
            <div className="grid gap-3 sm:grid-cols-3">
              <Field htmlFor="counterparty-dueDate" label={de ? "Zahlbar bis" : "Оплатить до"}>
                <ReleaseDueDateField
                  id="counterparty-dueDate"
                  ariaLabel={de ? "Zahlbar bis" : "Оплатить до"}
                  disabled={busy}
                  value={form.dueDate}
                  className={inputClass}
                  onChange={(dueDate) => setField({ dueDate })}
                />
              </Field>
              <Field htmlFor="counterparty-serviceDateFrom" label={de ? "Leistung von" : "Услуги с"}>
                <Input id="counterparty-serviceDateFrom"
                  type="date"
                  className={inputClass}
                  value={form.serviceDateFrom}
                  onChange={(event) => setField({ serviceDateFrom: event.target.value })}
                />
              </Field>
              <Field htmlFor="counterparty-serviceDateTo" label={de ? "Leistung bis" : "Услуги по"}>
                <Input id="counterparty-serviceDateTo"
                  type="date"
                  className={inputClass}
                  value={form.serviceDateTo}
                  onChange={(event) => setField({ serviceDateTo: event.target.value })}
                />
              </Field>
              <Field htmlFor="counterparty-recipientLanguage" label={de ? "Sprache" : "Язык документа"}>
                <NativeComboboxSelect id="counterparty-recipientLanguage"
                  className={selectClass}
                  value={form.recipientLanguage}
                  onChange={(event) => setField({ recipientLanguage: event.target.value as InvoiceDocumentLanguage })}
                >
                  <option value="de">Deutsch (DE)</option>
                  <option value="en">English (EN)</option>
                  <option value="ru">Русский (RU)</option>
                </NativeComboboxSelect>
              </Field>
              <Field htmlFor="counterparty-currency" label={de ? "Währung" : "Валюта"}>
                <NativeComboboxSelect id="counterparty-currency"
                  className={selectClass}
                  value={form.currency}
                  onChange={(event) => setField({ currency: event.target.value })}
                >
                  {CURRENCIES.map((code) => (
                    <option key={code} value={code}>
                      {code}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
              <Field htmlFor="counterparty-buyerReference" label={de ? "Bestellreferenz / Leitweg-ID" : "Референс покупателя / Leitweg-ID"}>
                <Input id="counterparty-buyerReference"
                  className={inputClass}
                  placeholder="PO-2026-001"
                  value={form.buyerReference}
                  data-testid="counterparty-buyer-reference"
                  onChange={(event) => setField({ buyerReference: event.target.value })}
                />
              </Field>
            </div>
            {canLinkOrder && !ownPatient ? (
              <Field htmlFor="counterparty-relatedOrder" label={de ? "Auftrag (wird nicht gedruckt)" : "Заказ (не печатается)"}>
                <RelatedOrderPicker
                  id="counterparty-relatedOrder"
                  className={selectClass}
                  data-testid="counterparty-related-order"
                  value={form.relatedOrder}
                  onChange={(relatedOrder) => setField({ relatedOrder })}
                />
              </Field>
            ) : null}
            <div className="grid gap-3 sm:grid-cols-2">
              <Field htmlFor="counterparty-notes" label={de ? "Hinweise auf der Rechnung" : "Примечание в счёте (печатается)"}>
                <textarea id="counterparty-notes"
                  rows={2}
                  className={textareaClass}
                  value={form.notes}
                  onChange={(event) => setField({ notes: event.target.value })}
                />
              </Field>
              <Field htmlFor="counterparty-internalNote" label={de ? "Interne Notiz (nur Mitarbeiter)" : "Внутренняя заметка (не печатается)"}>
                <textarea id="counterparty-internalNote"
                  rows={2}
                  className={textareaClass}
                  value={form.internalNote}
                  onChange={(event) => setField({ internalNote: event.target.value })}
                />
              </Field>
            </div>
          </section>
            </div>

            <aside className="min-w-0">
              <div className="space-y-4 rounded-xl border border-border/50 bg-card p-3.5 lg:sticky lg:top-0">
                <h3 className="flex items-center gap-2">
                  <SectionHeading icon={Calculator}>
                    {de ? "Rechnungsübersicht" : "Итог счёта"}
                  </SectionHeading>
                </h3>
                {form.contactName.trim() || selectedRecord || form.relatedOrder ? (
                  <dl className="space-y-2.5 text-sm">
                    {form.contactName.trim() || selectedRecord ? (
                      <div className="space-y-0.5">
                        <dt className="text-xs text-muted-foreground">{de ? "Empfänger" : "Получатель"}</dt>
                        <dd className="break-words font-medium text-foreground">
                          {form.contactName.trim() || selectedRecord?.display_name}
                        </dd>
                        {summary.address ? (
                          <dd className="break-words text-xs text-muted-foreground">{summary.address}</dd>
                        ) : null}
                      </div>
                    ) : null}
                    {form.relatedOrder ? (
                      <div className="space-y-0.5">
                        <dt className="text-xs text-muted-foreground">{de ? "Auftrag" : "Заказ"}</dt>
                        <dd className="font-mono text-xs text-foreground">{form.relatedOrder.order_number}</dd>
                      </div>
                    ) : null}
                  </dl>
                ) : null}
                <dl
                  className="space-y-3 border-t border-border pt-4 text-sm tabular-nums [&_dd]:whitespace-nowrap [&_dd]:font-mono"
                  data-testid="counterparty-totals"
                >
                  <div className="flex justify-between gap-3">
                    <dt className="text-muted-foreground">{de ? "Netto" : "Без НДС"}</dt>
                    <dd>{money(totals.net)}</dd>
                  </div>
                  <div className="flex justify-between gap-3">
                    <dt className="text-muted-foreground">{de ? "USt." : "НДС"}</dt>
                    <dd>{money(totals.vat)}</dd>
                  </div>
                  <div className="flex justify-between gap-3 border-t border-border pt-3 font-semibold">
                    <dt>{de ? "Gesamt" : "Итого"}</dt>
                    <dd className="text-lg">{money(totals.gross)}</dd>
                  </div>
                  {receivedRows.map(([label, amount]) => (
                    <div key={label} className="flex justify-between gap-3" data-testid="counterparty-received-row">
                      <dt className="text-muted-foreground">{label}</dt>
                      <dd>{money(amount)}</dd>
                    </div>
                  ))}
                </dl>
                {problem ? (
                  <p role="status" className="text-xs leading-5 text-muted-foreground">
                    {problem}
                  </p>
                ) : null}
              </div>
            </aside>
          </div>
        </div>
        <footer className="shrink-0 space-y-2 border-t border-border bg-card px-4 py-3 pb-[max(0.75rem,env(safe-area-inset-bottom))] sm:px-5">
          {error ? <ShellBanner tone="error">{error}</ShellBanner> : null}
          <div className="flex flex-wrap items-center justify-between gap-3">
            <p className="text-sm tabular-nums">
              <span className="text-muted-foreground">{de ? "Gesamt" : "Итого"}: </span>
              <strong>{money(totals.gross)}</strong>
            </p>
            <div className="flex flex-wrap justify-end gap-2">
              <Button type="button" size="sm" variant="outline" disabled={busy} onClick={() => onOpenChange(false)}>
                {de ? "Abbrechen" : "Отмена"}
              </Button>
              <Button
                type="button"
                size="sm"
                disabled={busy || Boolean(problem) || (form.receivedPayment.enabled && receivedDateRefused)}
                data-testid="counterparty-invoice-submit"
                onClick={() => void handleSubmit()}
              >
                {busy ? <LoaderCircle className="size-4 animate-spin" /> : null}
                {de ? "Entwurf erstellen" : "Создать черновик счёта"}
              </Button>
            </div>
          </div>
        </footer>
    </>
  );

  if (embedded) {
    return (
      <div
        data-testid="create-counterparty-invoice-dialog"
        className="flex min-h-0 flex-1 flex-col"
      >
        {bodyAndFooter}
      </div>
    );
  }

  return (
    <Dialog open={open} dirty={dirty} onOpenChange={(next) => !busy && onOpenChange(next)}>
      <DialogContent
        data-testid="create-counterparty-invoice-dialog"
        showCloseButton={!busy}
        overlayClassName="bg-[color-mix(in_srgb,var(--overlay,#000)_40%,transparent)]"
        className="flex max-h-[calc(100dvh-2rem)] min-w-0 flex-col gap-0 overflow-hidden rounded-xl p-0 sm:w-[calc(100vw-3rem)] sm:max-w-5xl sm:pb-0"
      >
        <DialogHeader className="shrink-0 border-b border-border/60 bg-card px-4 py-3 pr-12">
          <DialogTitle>
            <SectionHeading icon={Building2}>
              {de ? "Rechnung an Klinik / Empfänger" : "Счёт контрагенту / клинике"}
            </SectionHeading>
          </DialogTitle>
        </DialogHeader>
        {bodyAndFooter}
      </DialogContent>
    </Dialog>
  );
}
