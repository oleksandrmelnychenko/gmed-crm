import { useEffect, useMemo, useRef, useState } from "react";
import { Building2, Check, LoaderCircle, Plus, Search, Trash2, UserRound, X } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { MoneyInput } from "@/components/ui/money-input";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { SectionHeading } from "@/components/ui/section-heading";
import { Banner as ShellBanner, Field, inputClass, selectClass, textareaClass } from "@/components/ui-shell";
import { formatMoneyAmount, normalizeMoneyInput, parseMoneyInput } from "@/lib/money";

import {
  createCounterpartyInvoice,
  fetchInvoiceTaxProfiles,
  searchInvoiceRecipientDirectory,
} from "../data/invoice-api";
import {
  blankFreeFormLine,
  draftFreeFormTotals,
  type DraftFreeFormLineForm,
} from "../model/draft-editor";
import { localizeInvoiceError } from "../model/invoice-errors";
import { recipientEntityTypeLabel } from "../model/invoice-model";
import type {
  InvoiceDocumentLanguage,
  InvoiceItem,
  RecipientDirectoryItem,
  TaxProfileOption,
} from "../model/types";

export type RecipientCategoryTab = "provider" | "provider_doctor" | "patient" | "other";

export type CounterpartyInvoiceFormState = {
  category: RecipientCategoryTab;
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
  lines: DraftFreeFormLineForm[];
};

const CURRENCIES = ["EUR", "USD", "CHF", "GBP"] as const;

export function blankCounterpartyInvoiceForm(): CounterpartyInvoiceFormState {
  return {
    category: "provider",
    selectedRecord: null,
    contactName: "",
    isOrganisation: true,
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
    country: item.address_country ?? "",
    vatId: item.vat_id ?? "",
    taxNumber: item.tax_number ?? "",
  };
}

export function counterpartyInvoiceFormProblem(
  form: CounterpartyInvoiceFormState,
  lang: "de" | "ru",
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
  if (form.lines.length === 0) {
    return lang === "de"
      ? "Bitte mindestens eine Rechnungsposition hinzufügen."
      : "Добавьте хотя бы одну позицию счёта.";
  }
  for (const line of form.lines) {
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
  return null;
}

export function buildCounterpartyInvoicePayload(
  form: CounterpartyInvoiceFormState,
  requestId: string,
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
    line_items: form.lines.map((line) => ({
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
  onCreated: (invoice: InvoiceItem) => void;
};

export function CreateCounterpartyInvoiceDialog({
  open,
  onOpenChange,
  lang,
  onCreated,
}: Props) {
  const uiLang: "de" | "ru" = lang === "de" ? "de" : "ru";
  const de = uiLang === "de";

  const [form, setForm] = useState<CounterpartyInvoiceFormState>(blankCounterpartyInvoiceForm);
  const [searchQuery, setSearchQuery] = useState("");
  const [directoryItems, setDirectoryItems] = useState<RecipientDirectoryItem[]>([]);
  const [directoryBusy, setDirectoryBusy] = useState(false);
  const [taxProfiles, setTaxProfiles] = useState<TaxProfileOption[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const requestIdRef = useRef<string>("");

  useEffect(() => {
    if (!open) return;
    requestIdRef.current =
      typeof crypto !== "undefined" && typeof crypto.randomUUID === "function"
        ? crypto.randomUUID()
        : `${Date.now()}-${Math.random().toString(16).slice(2)}`;
    setForm(blankCounterpartyInvoiceForm());
    setSearchQuery("");
    setError(null);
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
  }, [open]);

  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    const entityType =
      form.category === "other" ? undefined : form.category;
    const timer = window.setTimeout(() => {
      setDirectoryBusy(true);
      searchInvoiceRecipientDirectory({
        search: searchQuery,
        entityType,
        limit: 25,
      })
        .then((items) => {
          if (cancelled) return;
          const filtered =
            form.category === "other"
              ? items.filter(
                  (item) =>
                    !["provider", "provider_doctor", "patient"].includes(item.entity_type),
                )
              : items;
          setDirectoryItems(filtered);
        })
        .catch(() => {
          if (!cancelled) setDirectoryItems([]);
        })
        .finally(() => {
          if (!cancelled) setDirectoryBusy(false);
        });
    }, 180);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [open, form.category, searchQuery]);

  const totals = useMemo(() => draftFreeFormTotals(form.lines), [form.lines]);
  const problem = useMemo(() => counterpartyInvoiceFormProblem(form, uiLang), [form, uiLang]);
  const money = (value: unknown) => formatMoneyAmount(value, form.currency || "EUR");

  const setLine = (index: number, patch: Partial<DraftFreeFormLineForm>) =>
    setForm((current) => ({
      ...current,
      lines: current.lines.map((line, i) => (i === index ? { ...line, ...patch } : line)),
    }));

  const addLine = () => {
    const standard = taxProfiles.find((p) => Number(p.vat_rate) === 19 && p.vat_category === "standard");
    const next = blankFreeFormLine(`line-${Date.now()}-${form.lines.length}`);
    if (standard) {
      next.taxProfileId = standard.id;
      next.vatRate = String(standard.vat_rate).replace(".", ",");
      next.vatCategory = standard.vat_category;
    }
    setForm((current) => ({ ...current, lines: [...current.lines, next] }));
  };

  async function handleSubmit() {
    if (busy || problem) return;
    setBusy(true);
    setError(null);
    try {
      const payload = buildCounterpartyInvoicePayload(form, requestIdRef.current);
      const created = await createCounterpartyInvoice(payload);
      onOpenChange(false);
      onCreated(created);
    } catch (err) {
      setError(
        localizeInvoiceError(
          err,
          uiLang,
          de
            ? "Die Rechnung konnte nicht erstellt werden."
            : "Не удалось создать счёт контрагенту.",
        ),
      );
    } finally {
      setBusy(false);
    }
  }

  const tabs: { id: RecipientCategoryTab; label: string }[] = [
    { id: "provider", label: de ? "Klinik / Anbieter" : "Клиника / провайдер" },
    { id: "provider_doctor", label: de ? "Arzt" : "Врач" },
    { id: "patient", label: de ? "Patient" : "Пациент" },
    { id: "other", label: de ? "Kontakt / Manuell" : "Другой контакт / вручную" },
  ];

  return (
    <Dialog open={open} onOpenChange={(next) => !busy && onOpenChange(next)}>
      <DialogContent className="max-h-[92vh] overflow-y-auto sm:max-w-4xl">
        <div className="space-y-5" data-testid="create-counterparty-invoice-dialog">
          <DialogHeader>
            <DialogTitle>
              <SectionHeading icon={Building2}>
                {de ? "Rechnung an Klinik / Empfänger" : "Счёт контрагенту / клинике"}
              </SectionHeading>
            </DialogTitle>
          </DialogHeader>

          {error ? <ShellBanner tone="error">{error}</ShellBanner> : null}

          <section className="space-y-3 rounded-lg border border-border/70 bg-card p-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h3 className="text-sm font-semibold text-foreground">
                {de ? "1. Rechnungsempfänger" : "1. Получатель счёта"}
              </h3>
              <div className="flex flex-wrap gap-1" role="tablist">
                {tabs.map((tab) => (
                  <Button
                    key={tab.id}
                    type="button"
                    size="sm"
                    variant={form.category === tab.id ? "default" : "outline"}
                    className="h-7 px-2.5 text-xs"
                    data-testid={`counterparty-tab-${tab.id}`}
                    onClick={() => {
                      setForm((current) => ({
                        ...current,
                        category: tab.id,
                        isOrganisation: tab.id === "provider",
                      }));
                      setSearchQuery("");
                    }}
                  >
                    {tab.label}
                  </Button>
                ))}
              </div>
            </div>

            <div className="space-y-2">
              <div className="relative">
                <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
                <Input
                  className={`${inputClass} pl-8`}
                  value={searchQuery}
                  onChange={(event) => setSearchQuery(event.target.value)}
                  data-testid="counterparty-directory-search"
                  placeholder={
                    de
                      ? "Im Verzeichnis suchen (Name, Stadt, E-Mail, Patienten-ID)…"
                      : "Поиск в системе (название, имя, город, email, ID пациента)…"
                  }
                />
              </div>

              {form.selectedRecord ? (
                <div
                  className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-emerald-500/40 bg-emerald-50/50 px-3 py-2 text-xs dark:bg-emerald-950/20"
                  data-testid="counterparty-selected-record"
                >
                  <div className="flex min-w-0 items-center gap-2">
                    <Check className="size-3.5 shrink-0 text-emerald-600" />
                    <span className="truncate font-medium text-foreground">
                      {form.selectedRecord.display_name}
                    </span>
                    {recipientEntityTypeLabel(form.selectedRecord.entity_type, uiLang) ? (
                      <Badge variant="secondary" className="text-[11px]">
                        {recipientEntityTypeLabel(form.selectedRecord.entity_type, uiLang)}
                      </Badge>
                    ) : null}
                    {form.selectedRecord.subtitle ? (
                      <span className="truncate text-muted-foreground">
                        {form.selectedRecord.subtitle}
                      </span>
                    ) : null}
                  </div>
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    className="h-6 px-2 text-xs"
                    onClick={() =>
                      setForm((current) => ({ ...current, selectedRecord: null }))
                    }
                  >
                    <X className="mr-1 size-3" />
                    {de ? "Auswahl lösen" : "Сбросить"}
                  </Button>
                </div>
              ) : null}

              <div className="max-h-40 overflow-y-auto rounded-md border border-border/70 divide-y divide-border/60">
                {directoryBusy ? (
                  <div className="flex items-center justify-center gap-2 py-4 text-xs text-muted-foreground">
                    <LoaderCircle className="size-3.5 animate-spin" />
                    {de ? "Suche…" : "Поиск…"}
                  </div>
                ) : directoryItems.length === 0 ? (
                  <div className="px-3 py-3 text-xs text-muted-foreground">
                    {de
                      ? "Keine Einträge gefunden — Empfängerdaten können unten frei eingegeben werden."
                      : "Записей не найдено — вы можете ввести данные получателя вручную ниже."}
                  </div>
                ) : (
                  directoryItems.map((item) => {
                    const selected =
                      form.selectedRecord?.entity_id === item.entity_id &&
                      form.selectedRecord?.entity_type === item.entity_type;
                    const badge = recipientEntityTypeLabel(item.entity_type, uiLang);
                    return (
                      <button
                        key={`${item.entity_type}:${item.entity_id}`}
                        type="button"
                        data-testid={`counterparty-option-${item.entity_type}-${item.entity_id}`}
                        className={`flex w-full items-center justify-between gap-2 px-3 py-2 text-left text-xs transition-colors hover:bg-muted/40 ${
                          selected ? "bg-muted/60 font-medium" : ""
                        }`}
                        onClick={() => setForm((current) => applyDirectoryRecordToForm(current, item))}
                      >
                        <div className="min-w-0">
                          <div className="flex items-center gap-1.5">
                            <UserRound className="size-3.5 shrink-0 text-muted-foreground" />
                            <span className="truncate text-foreground">{item.display_name}</span>
                            {badge ? (
                              <Badge variant="outline" className="text-[10px]">
                                {badge}
                              </Badge>
                            ) : null}
                          </div>
                          {(item.subtitle || item.address_city || item.email) ? (
                            <p className="mt-0.5 truncate pl-5 text-[11px] text-muted-foreground">
                              {[item.subtitle, item.address_city, item.email]
                                .filter(Boolean)
                                .join(" · ")}
                            </p>
                          ) : null}
                        </div>
                        {selected ? <Check className="size-3.5 shrink-0 text-emerald-600" /> : null}
                      </button>
                    );
                  })
                )}
              </div>
            </div>

            <div className="grid gap-3 pt-1 sm:grid-cols-2">
              <Field label={de ? "Name / Organisation *" : "Имя / организация *"}>
                <Input
                  className={inputClass}
                  value={form.contactName}
                  data-testid="counterparty-contact-name"
                  onChange={(event) =>
                    setForm((current) => ({ ...current, contactName: event.target.value }))
                  }
                />
              </Field>
              <div className="flex items-end pb-1">
                <label className="flex min-h-9 w-full items-center gap-2 rounded-lg border border-input bg-card px-3 py-1.5 text-xs text-foreground">
                  <input
                    type="checkbox"
                    className="size-4"
                    checked={form.isOrganisation}
                    onChange={(event) =>
                      setForm((current) => ({ ...current, isOrganisation: event.target.checked }))
                    }
                  />
                  {de
                    ? "Organisation / Unternehmen (B2B)"
                    : "Организация / компания (B2B)"}
                </label>
              </div>
              <Field label="Email">
                <Input
                  className={inputClass}
                  value={form.email}
                  onChange={(event) =>
                    setForm((current) => ({ ...current, email: event.target.value }))
                  }
                />
              </Field>
              <Field label={de ? "Telefon" : "Телефон"}>
                <Input
                  className={inputClass}
                  value={form.phone}
                  onChange={(event) =>
                    setForm((current) => ({ ...current, phone: event.target.value }))
                  }
                />
              </Field>
              <Field label={de ? "Adresszusatz" : "Доп. строка адреса"} className="sm:col-span-2">
                <Input
                  className={inputClass}
                  value={form.addressSupplement}
                  data-testid="counterparty-address-supplement"
                  onChange={(event) =>
                    setForm((current) => ({ ...current, addressSupplement: event.target.value }))
                  }
                />
              </Field>
              <Field label={de ? "Straße & Hausnr." : "Улица и дом"} className="sm:col-span-2">
                <Input
                  className={inputClass}
                  value={form.street}
                  data-testid="counterparty-address-street"
                  onChange={(event) =>
                    setForm((current) => ({ ...current, street: event.target.value }))
                  }
                />
              </Field>
              <div className="grid gap-3 sm:col-span-2 sm:grid-cols-3">
                <Field label={de ? "PLZ" : "Индекс"}>
                  <Input
                    className={inputClass}
                    value={form.zip}
                    data-testid="counterparty-address-zip"
                    onChange={(event) =>
                      setForm((current) => ({ ...current, zip: event.target.value }))
                    }
                  />
                </Field>
                <Field label={de ? "Stadt" : "Город"}>
                  <Input
                    className={inputClass}
                    value={form.city}
                    data-testid="counterparty-address-city"
                    onChange={(event) =>
                      setForm((current) => ({ ...current, city: event.target.value }))
                    }
                  />
                </Field>
                <Field label={de ? "Land (ISO, z. B. DE)" : "Страна (ISO, напр. DE)"}>
                  <Input
                    className={inputClass}
                    value={form.country}
                    data-testid="counterparty-address-country"
                    onChange={(event) =>
                      setForm((current) => ({ ...current, country: event.target.value }))
                    }
                  />
                </Field>
              </div>
              <div className="grid gap-3 sm:col-span-2 sm:grid-cols-3">
                <Field label="USt-IdNr. (BT-48)">
                  <Input
                    className={inputClass}
                    placeholder="DE123456789"
                    value={form.vatId}
                    data-testid="counterparty-vat-id"
                    onChange={(event) =>
                      setForm((current) => ({ ...current, vatId: event.target.value }))
                    }
                  />
                </Field>
                <Field label="Steuernummer">
                  <Input
                    className={inputClass}
                    value={form.taxNumber}
                    onChange={(event) =>
                      setForm((current) => ({ ...current, taxNumber: event.target.value }))
                    }
                  />
                </Field>
                <Field label={de ? "Leitweg-ID / Bestellref. (BT-10)" : "Leitweg-ID / референс (BT-10)"}>
                  <Input
                    className={inputClass}
                    placeholder="PO-2026-001"
                    value={form.buyerReference}
                    data-testid="counterparty-buyer-reference"
                    onChange={(event) =>
                      setForm((current) => ({ ...current, buyerReference: event.target.value }))
                    }
                  />
                </Field>
              </div>
            </div>
          </section>

          <section className="space-y-3 rounded-lg border border-border/70 bg-card p-4">
            <h3 className="text-sm font-semibold text-foreground">
              {de ? "2. Rechnungsdaten" : "2. Параметры счёта"}
            </h3>
            <div className="grid gap-3 sm:grid-cols-5">
              <Field label={de ? "Währung" : "Валюта"}>
                <NativeComboboxSelect
                  className={selectClass}
                  value={form.currency}
                  onChange={(event) =>
                    setForm((current) => ({ ...current, currency: event.target.value }))
                  }
                >
                  {CURRENCIES.map((code) => (
                    <option key={code} value={code}>
                      {code}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
              <Field label={de ? "Sprache" : "Язык документа"}>
                <NativeComboboxSelect
                  className={selectClass}
                  value={form.recipientLanguage}
                  onChange={(event) =>
                    setForm((current) => ({
                      ...current,
                      recipientLanguage: event.target.value as InvoiceDocumentLanguage,
                    }))
                  }
                >
                  <option value="de">Deutsch (DE)</option>
                  <option value="en">English (EN)</option>
                  <option value="ru">Русский (RU)</option>
                  <option value="uk">Українська (UK)</option>
                </NativeComboboxSelect>
              </Field>
              <Field label={de ? "Zahlbar bis" : "Оплатить до"}>
                <Input
                  type="date"
                  className={inputClass}
                  value={form.dueDate}
                  onChange={(event) =>
                    setForm((current) => ({ ...current, dueDate: event.target.value }))
                  }
                />
              </Field>
              <Field label={de ? "Leistung von" : "Услуги с"}>
                <Input
                  type="date"
                  className={inputClass}
                  value={form.serviceDateFrom}
                  onChange={(event) =>
                    setForm((current) => ({ ...current, serviceDateFrom: event.target.value }))
                  }
                />
              </Field>
              <Field label={de ? "Leistung bis" : "Услуги по"}>
                <Input
                  type="date"
                  className={inputClass}
                  value={form.serviceDateTo}
                  onChange={(event) =>
                    setForm((current) => ({ ...current, serviceDateTo: event.target.value }))
                  }
                />
              </Field>
            </div>
          </section>

          <section className="space-y-3 rounded-lg border border-border/70 bg-card p-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h3 className="text-sm font-semibold text-foreground">
                {de ? "3. Positionen" : "3. Позиции"}
              </h3>
              <Button type="button" variant="outline" size="sm" onClick={addLine} data-testid="counterparty-add-line">
                <Plus className="mr-1.5 size-3.5" />
                {de ? "Position hinzufügen" : "Добавить позицию"}
              </Button>
            </div>

            <div className="space-y-2.5">
              {form.lines.map((line, index) => (
                <div
                  key={line.key}
                  className="space-y-2 rounded-lg border border-border/70 p-3"
                  data-testid={`counterparty-line-${index}`}
                >
                  <div className="flex items-start gap-2">
                    <Input
                      className={`${inputClass} flex-1`}
                      placeholder={de ? "Leistungsbeschreibung *" : "Описание услуги / позиции *"}
                      value={line.description}
                      data-testid={`counterparty-line-description-${index}`}
                      onChange={(event) => setLine(index, { description: event.target.value })}
                    />
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon"
                      className="size-9 shrink-0 text-muted-foreground hover:text-destructive"
                      disabled={form.lines.length <= 1}
                      onClick={() =>
                        setForm((current) => ({
                          ...current,
                          lines: current.lines.filter((_, i) => i !== index),
                        }))
                      }
                      aria-label={de ? "Position entfernen" : "Удалить позицию"}
                    >
                      <Trash2 className="size-4" />
                    </Button>
                  </div>
                  <div className="grid gap-2 sm:grid-cols-6">
                    <Input
                      type="date"
                      className={inputClass}
                      aria-label={de ? "Leistungsdatum" : "Дата услуги"}
                      value={line.serviceDate}
                      onChange={(event) => setLine(index, { serviceDate: event.target.value })}
                    />
                    <Input
                      className={inputClass}
                      inputMode="decimal"
                      placeholder={de ? "Menge" : "Кол-во"}
                      value={line.quantity}
                      data-testid={`counterparty-line-qty-${index}`}
                      onChange={(event) => setLine(index, { quantity: event.target.value })}
                    />
                    <Input
                      className={inputClass}
                      placeholder={de ? "Einheit" : "Ед."}
                      value={line.unit}
                      onChange={(event) => setLine(index, { unit: event.target.value })}
                    />
                    <MoneyInput
                      className={`${inputClass} text-right`}
                      placeholder={de ? "Netto-Preis *" : "Цена нетто *"}
                      value={line.unitPriceNet}
                      data-testid={`counterparty-line-price-${index}`}
                      onChange={(event) => setLine(index, { unitPriceNet: event.target.value })}
                    />
                    {taxProfiles.length > 0 ? (
                      <NativeComboboxSelect
                        className={selectClass}
                        aria-label={de ? "Steuerprofil" : "Налоговый профиль"}
                        value={line.taxProfileId}
                        onChange={(event) => {
                          const profile = taxProfiles.find((p) => p.id === event.target.value);
                          if (profile) {
                            setLine(index, {
                              taxProfileId: profile.id,
                              vatRate: String(profile.vat_rate).replace(".", ","),
                              vatCategory: profile.vat_category,
                            });
                          } else {
                            setLine(index, { taxProfileId: "" });
                          }
                        }}
                      >
                        <option value="">{`${line.vatRate || "0"} %`}</option>
                        {taxProfiles.map((profile) => (
                          <option key={profile.id} value={profile.id}>
                            {`${profile.name} (${profile.vat_rate}%)`}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                    ) : (
                      <Input
                        className={inputClass}
                        inputMode="decimal"
                        placeholder={de ? "USt. %" : "НДС %"}
                        value={line.vatRate}
                        onChange={(event) => setLine(index, { vatRate: event.target.value, taxProfileId: "" })}
                      />
                    )}
                    <Input
                      className={inputClass}
                      inputMode="decimal"
                      placeholder={de ? "Rabatt %" : "Скидка %"}
                      value={line.discountPercent}
                      onChange={(event) => setLine(index, { discountPercent: event.target.value })}
                    />
                  </div>
                  <Input
                    className={inputClass}
                    maxLength={300}
                    placeholder={de ? "Anmerkung zur Position (optional)" : "Примечание к позиции (необязательно)"}
                    value={line.comment}
                    onChange={(event) => setLine(index, { comment: event.target.value })}
                  />
                </div>
              ))}
            </div>

            {totals ? (
              <div
                className="flex flex-wrap justify-end gap-x-5 gap-y-1 border-t border-border pt-2.5 text-sm tabular-nums"
                data-testid="counterparty-totals"
              >
                <span className="text-muted-foreground">
                  {de ? "Netto" : "Нетто"}: {money(totals.net)}
                </span>
                <span className="text-muted-foreground">
                  {de ? "USt." : "НДС"}: {money(totals.vat)}
                </span>
                <span className="font-semibold text-foreground">
                  {de ? "Brutto" : "Итого брутто"}: {money(totals.gross)}
                </span>
              </div>
            ) : null}
          </section>

          <div className="grid gap-3 sm:grid-cols-2">
            <Field label={de ? "Hinweise auf der Rechnung" : "Примечание в счёте (печатается)"}>
              <textarea
                className={textareaClass}
                value={form.notes}
                onChange={(event) => setForm((current) => ({ ...current, notes: event.target.value }))}
              />
            </Field>
            <Field label={de ? "Interne Notiz (nur Mitarbeiter)" : "Внутренняя заметка (не печатается)"}>
              <textarea
                className={textareaClass}
                value={form.internalNote}
                onChange={(event) => setForm((current) => ({ ...current, internalNote: event.target.value }))}
              />
            </Field>
          </div>

          {problem ? (
            <p role="alert" className="text-xs text-destructive">
              {problem}
            </p>
          ) : null}

          <div className="flex justify-end gap-2">
            <Button type="button" variant="outline" disabled={busy} onClick={() => onOpenChange(false)}>
              {de ? "Abbrechen" : "Отмена"}
            </Button>
            <Button
              type="button"
              disabled={busy || Boolean(problem)}
              data-testid="counterparty-invoice-submit"
              onClick={() => void handleSubmit()}
            >
              {busy ? <LoaderCircle className="mr-2 size-4 animate-spin" /> : null}
              {de ? "Entwurf erstellen" : "Создать черновик счёта"}
            </Button>
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}
