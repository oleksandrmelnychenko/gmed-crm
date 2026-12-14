import { Coins, ListTree, ScanEye, Split, Stethoscope, type LucideIcon } from "lucide-react";
import { SectionHeading } from "@/components/ui/section-heading";
import { useEffect, useMemo, useState, type Dispatch, type FormEvent, type ReactNode, type SetStateAction } from "react";

import { formatAppDate } from "@/lib/app-time-zone";
import { formatMoneyAmount, moneyInputText, parseMoneyInput } from "@/lib/money";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { MoneyInput } from "@/components/ui/money-input";
import {
  Banner,
  CountBadge,
  Field,
  Section,
  inputClass,
  selectClass,
  tokens,
} from "@/components/ui-shell";
import { useLang, type Translations } from "@/lib/i18n";
import { doctorSpecialtyLabel } from "@/pages/providers/model/specialization-labels";
import type { ProviderTaxonomyNode, SpecializationItem } from "@/pages/providers/model/types";
import { ProviderSelectWithTaxonomyFilter } from "@/pages/providers/ui/provider-select-with-taxonomy-filter";
import { fetchAgencyServices } from "@/pages/contracts/data/contracts-api";
import { priceVersionDisplayName } from "../model/order-service-presentation";
import {
  listAgencyServicePriceChoices,
  type AgencyServicePriceChoice,
} from "@/pages/contracts/model/contracts-model";
import type { AgencyServiceItem } from "@/pages/contracts/model/types";
import {
  agencyServiceNameLabel,
  agencyServiceStoredName,
} from "@/lib/agency-service-labels";
import type {
  CreateOrderServiceGroupInput,
  ServiceGroupParticipantInput,
} from "@/lib/api/clinical";

export { OrderServiceGroupPanel } from "./order-service-group-card";

type ProviderOption = {
  id: string;
  name: string;
  address_city?: string | null;
  provider_type?: string | null;
  taxonomy_node_id?: string | null;
  taxonomy_node_ids?: string[];
  taxonomy_path?: Array<{ id?: string | null }>;
};

type DoctorOption = {
  id: string;
  name: string;
  fachbereich?: string | null;
  specializations?: SpecializationItem[];
};

type WizardParticipant = {
  clientKey: string;
  provider_id: string;
  doctor_id: string;
  role_label: string;
};

type WizardForm = {
  agency_service_id: string;
  agency_service_price_version_id: string;
  group_title: string;
  description: string;
  service_date: string;
  quantity: string;
  unit_price: string;
  currency: string;
  vat_rate: string;
  participants: WizardParticipant[];
};

type OrderServiceGroupWizardProps = {
  providers: ProviderOption[];
  taxonomyNodes: ProviderTaxonomyNode[];
  providerDoctors: Record<string, DoctorOption[]>;
  creating?: boolean;
  error?: string | null;
  embedded?: boolean;
  agencyServices?: AgencyServiceItem[];
  orderDate?: string | null;
  orderCurrency?: string | null;
  onLoadProviderDoctors?: (providerId: string) => void | Promise<void>;
  onCreate: (input: CreateOrderServiceGroupInput) => void | Promise<void>;
  onCreated?: () => void;
  onCancel?: () => void;
};

type WizardFormSetter = Dispatch<SetStateAction<WizardForm>>;

type UpdateWizardParticipant = (
  index: number,
  patch: Partial<WizardParticipant>,
) => void;

let wizardParticipantSequence = 0;

function createBlankParticipant(): WizardParticipant {
  wizardParticipantSequence += 1;
  return {
    clientKey: `participant-${wizardParticipantSequence}`,
    provider_id: "",
    doctor_id: "",
    role_label: "",
  };
}

function createBlankWizardForm(): WizardForm {
  return {
    agency_service_id: "",
    agency_service_price_version_id: "",
    group_title: "",
    description: "",
    service_date: "",
    quantity: "1",
    unit_price: "0",
    currency: "EUR",
    vat_rate: "19",
    participants: [createBlankParticipant()],
  };
}

function formatCountMessage(template: string, count: number) {
  return template.replace(/\{count\}/g, String(count));
}

function formatCatalogDate(value: string) {
  return formatAppDate(value) || value;
}

export function serviceGroupPriceChoiceLabel(
  choice: AgencyServicePriceChoice,
  _locale: string,
  openEndedLabel: string,
  recommendedLabel: string,
) {
  const numericPrice = Number(choice.unit_price);
  const price = Number.isFinite(numericPrice)
    ? formatMoneyAmount(numericPrice, choice.currency || "EUR")
    : `${String(choice.unit_price)} ${choice.currency}`;
  const period = `${formatCatalogDate(choice.valid_from)} — ${
    choice.valid_to
      ? formatCatalogDate(choice.valid_to)
      : openEndedLabel
  }`;
  return [
    price,
    priceVersionDisplayName(choice),
    period,
    choice.is_effective ? recommendedLabel : null,
  ].filter(Boolean).join(" · ");
}

function SheetSectionCard({
  icon,
  title,
  description,
  action,
  children,
}: {
  icon?: LucideIcon;
  title: ReactNode;
  description?: ReactNode;
  action?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="rounded-lg border border-border/70 bg-card p-6">
      <div className="flex flex-col gap-3 lg:flex-row lg:items-start lg:justify-between">
        <div>
          <h2 className={tokens.text.sectionTitle}><SectionHeading icon={icon}>{title}</SectionHeading></h2>
          {description ? <p className={tokens.text.muted}>{description}</p> : null}
        </div>
        {action ? <div className="shrink-0">{action}</div> : null}
      </div>
      <div className="mt-5">{children}</div>
    </section>
  );
}

function uiTextLabel(translations: Translations, key: string) {
  return translations.uiText[key] ?? key;
}

export function OrderServiceGroupWizard({
  providers,
  taxonomyNodes,
  providerDoctors,
  creating = false,
  error,
  embedded = false,
  agencyServices: providedAgencyServices,
  orderDate,
  orderCurrency,
  onLoadProviderDoctors,
  onCreate,
  onCreated,
  onCancel,
}: OrderServiceGroupWizardProps) {
  const { t, lang } = useLang();
  const locale = lang === "de" ? "de-DE" : "ru-RU";
  const [open, setOpen] = useState(false);
  const [form, setForm] = useState<WizardForm>(createBlankWizardForm);
  const [localError, setLocalError] = useState("");
  const [fetchedAgencyServices, setFetchedAgencyServices] = useState<AgencyServiceItem[]>([]);
  const agencyServices = providedAgencyServices ?? fetchedAgencyServices;
  const effectivePriceDate = form.service_date || orderDate || undefined;
  const agencyServiceById = useMemo(
    () => new Map(agencyServices.map((service) => [service.id, service])),
    [agencyServices],
  );
  const selectedAgencyService = form.agency_service_id
    ? (agencyServiceById.get(form.agency_service_id) ?? null)
    : null;
  const priceChoices = useMemo(
    () =>
      selectedAgencyService
        ? listAgencyServicePriceChoices(selectedAgencyService, effectivePriceDate).filter(
            (choice) => (choice.id || choice.is_effective) && (
              !orderCurrency
              || choice.currency.toUpperCase() === orderCurrency.toUpperCase()
            ),
          )
        : [],
    [effectivePriceDate, orderCurrency, selectedAgencyService],
  );
  const selectedDoctorCount = form.participants.filter(
    (item) => item.provider_id && item.doctor_id,
  ).length;

  useEffect(() => {
    if (providedAgencyServices !== undefined) return;

    let cancelled = false;
    void fetchAgencyServices("/agency-services?active_only=true", { forceFresh: true })
      .then((services) => {
        if (!cancelled) setFetchedAgencyServices(services.filter((service) => service.is_active));
      })
      .catch(() => {
        if (!cancelled) setFetchedAgencyServices([]);
      });
    return () => {
      cancelled = true;
    };
  }, [providedAgencyServices]);

  const duplicateDoctorCount = useMemo(() => {
    const selected = form.participants.flatMap((participant) =>
      participant.doctor_id ? [participant.doctor_id] : [],
    );
    return selected.length - new Set(selected).size;
  }, [form.participants]);

  function updateParticipant(index: number, patch: Partial<WizardParticipant>) {
    setForm((current) => ({
      ...current,
      participants: current.participants.map((participant, participantIndex) =>
        participantIndex === index ? { ...participant, ...patch } : participant,
      ),
    }));
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const title = form.group_title.trim();
    if (!title) {
      setLocalError(t.orders_service_group_wizard_title_required);
      return;
    }
    const participants = form.participants.reduce<ServiceGroupParticipantInput[]>((acc, participant) => {
      if (!participant.provider_id || !participant.doctor_id) return acc;
      acc.push({
        provider_id: participant.provider_id,
        doctor_id: participant.doctor_id,
        role_label: participant.role_label.trim() || null,
      });
      return acc;
    }, []);
    if (participants.length === 0) {
      setLocalError(t.orders_service_group_wizard_doctor_required);
      return;
    }
    if (duplicateDoctorCount > 0) {
      setLocalError(t.orders_service_group_wizard_duplicate_doctor);
      return;
    }
    const unitPrice = form.unit_price.trim() ? parseMoneyInput(form.unit_price) : 0;
    if (!(unitPrice >= 0)) {
      setLocalError(lang === "de" ? "Einzelpreis muss numerisch sein." : "Цена за единицу должна быть числом.");
      return;
    }

    setLocalError("");
    try {
      await onCreate({
        group_title: title,
        service_key: selectedAgencyService?.service_key ?? null,
        agency_service_id: form.agency_service_id || null,
        agency_service_price_version_id:
          form.agency_service_price_version_id || null,
        description: form.description.trim() || null,
        service_date: form.service_date || null,
        quantity: numberOrNull(form.quantity) ?? 1,
        unit_price: unitPrice,
        currency: form.currency.trim().toUpperCase() || "EUR",
        vat_rate: numberOrNull(form.vat_rate) ?? 19,
        participants,
      });
    } catch (error) {
      setLocalError(
        error instanceof Error ? error.message : t.orders_service_group_failed_create,
      );
      return;
    }
    setForm(createBlankWizardForm());
    if (embedded) {
      onCreated?.();
    } else {
      setOpen(false);
    }
  }

  const formMarkup = (
    <OrderServiceGroupWizardForm
      form={form}
      translations={t}
      lang={lang}
      locale={locale}
      basisTitle={uiTextLabel(t, "orders_basis")}
      costTitle={uiTextLabel(t, "orders_kosten")}
      agencyServices={agencyServices}
      effectivePriceDate={effectivePriceDate}
      orderDate={orderDate}
      orderCurrency={orderCurrency}
      priceChoices={priceChoices}
      providers={providers}
      taxonomyNodes={taxonomyNodes}
      providerDoctors={providerDoctors}
      creating={creating}
      error={error}
      localError={localError}
      selectedDoctorCount={selectedDoctorCount}
      duplicateDoctorCount={duplicateDoctorCount}
      setForm={setForm}
      onSubmit={(event) => void handleSubmit(event)}
      onLoadProviderDoctors={onLoadProviderDoctors}
      onUpdateParticipant={updateParticipant}
      onCancel={onCancel}
    />
  );

  if (embedded) {
    return formMarkup;
  }

  return (
    <Section
      icon={Split}
      title={t.orders_service_group_wizard_title}
      accessory={
        <Button
          type="button"
          size="sm"
          variant={open ? "outline" : "default"}
          className="rounded-lg"
          onClick={() => setOpen((current) => !current)}
        >
          {open ? t.orders_service_group_wizard_close : t.orders_service_group_wizard_create}
        </Button>
      }
    >
      <p className={tokens.text.muted}>
        {t.orders_service_group_wizard_steps}
      </p>
      {!open ? null : formMarkup}
    </Section>
  );
}

function OrderServiceGroupWizardForm({
  form,
  translations: t,
  lang,
  locale,
  basisTitle,
  costTitle,
  agencyServices,
  effectivePriceDate,
  orderDate,
  orderCurrency,
  priceChoices,
  providers,
  taxonomyNodes,
  providerDoctors,
  creating,
  error,
  localError,
  selectedDoctorCount,
  duplicateDoctorCount,
  setForm,
  onSubmit,
  onLoadProviderDoctors,
  onUpdateParticipant,
  onCancel,
}: {
  form: WizardForm;
  translations: Translations;
  lang: string;
  locale: string;
  basisTitle: ReactNode;
  costTitle: ReactNode;
  agencyServices: AgencyServiceItem[];
  effectivePriceDate?: string;
  orderDate?: string | null;
  orderCurrency?: string | null;
  priceChoices: AgencyServicePriceChoice[];
  providers: ProviderOption[];
  taxonomyNodes: ProviderTaxonomyNode[];
  providerDoctors: Record<string, DoctorOption[]>;
  creating: boolean;
  error?: string | null;
  localError: string;
  selectedDoctorCount: number;
  duplicateDoctorCount: number;
  setForm: WizardFormSetter;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
  onCancel?: () => void;
  onLoadProviderDoctors?: (providerId: string) => void | Promise<void>;
  onUpdateParticipant: UpdateWizardParticipant;
}) {
  return (
    <form onSubmit={onSubmit} className="space-y-4">
      {error || localError ? (
        <Banner tone="error" withIcon>{error ?? localError}</Banner>
      ) : null}

      <WizardBasicsSection
        form={form}
        setForm={setForm}
        title={basisTitle}
        translations={t}
        lang={lang}
        locale={locale}
        agencyServices={agencyServices}
        effectivePriceDate={effectivePriceDate}
        orderDate={orderDate}
        orderCurrency={orderCurrency}
        priceChoices={priceChoices}
      />
      <WizardCostSection
        form={form}
        setForm={setForm}
        title={costTitle}
        translations={t}
      />
      <WizardParticipantsSection
        form={form}
        setForm={setForm}
        providers={providers}
        taxonomyNodes={taxonomyNodes}
        providerDoctors={providerDoctors}
        selectedDoctorCount={selectedDoctorCount}
        translations={t}
        onLoadProviderDoctors={onLoadProviderDoctors}
        onUpdateParticipant={onUpdateParticipant}
      />
      <WizardPreviewSection
        duplicateDoctorCount={duplicateDoctorCount}
        selectedDoctorCount={selectedDoctorCount}
        translations={t}
      />
      <WizardSubmitActions creating={creating} translations={t} onCancel={onCancel} />
    </form>
  );
}

function WizardBasicsSection({
  form,
  setForm,
  title,
  translations: t,
  lang,
  locale,
  agencyServices,
  effectivePriceDate,
  orderDate,
  orderCurrency,
  priceChoices,
}: {
  form: WizardForm;
  setForm: WizardFormSetter;
  title: ReactNode;
  translations: Translations;
  lang: string;
  locale: string;
  agencyServices: AgencyServiceItem[];
  effectivePriceDate?: string;
  orderDate?: string | null;
  orderCurrency?: string | null;
  priceChoices: AgencyServicePriceChoice[];
}) {
  const agencyServiceOptions = useMemo(() => {
    const normalizedCurrency = orderCurrency?.toUpperCase();
    return agencyServices.map((service) => {
      const choices = listAgencyServicePriceChoices(service, effectivePriceDate).filter(
        (choice) =>
          (choice.id || choice.is_effective) &&
          (!normalizedCurrency || choice.currency.toUpperCase() === normalizedCurrency),
      );
      const recommendedPrice = choices.find((choice) => choice.is_effective);
      return { service, choices, recommendedPrice };
    });
  }, [agencyServices, effectivePriceDate, orderCurrency]);

  const agencyOptionById = useMemo(
    () => new Map(agencyServiceOptions.map((entry) => [entry.service.id, entry])),
    [agencyServiceOptions],
  );

  const selectedAgencyService = form.agency_service_id
    ? (agencyOptionById.get(form.agency_service_id)?.service ?? null)
    : null;
  const recommendedLabel = form.service_date
    ? (lang === "de"
        ? "Empfohlen zum Leistungsdatum"
        : "Рекомендуется на дату услуги")
    : orderDate
      ? (lang === "de"
          ? "Empfohlen zum Auftragsdatum"
          : "Рекомендуется на дату заказа")
      : (lang === "de"
          ? "Aktuell empfohlener Preis"
          : "Текущая рекомендуемая цена");

  function selectAgencyService(agencyServiceId: string) {
    const entry = agencyOptionById.get(agencyServiceId);
    if (!entry) {
      setForm((current) => ({
        ...current,
        agency_service_id: "",
        agency_service_price_version_id: "",
      }));
      return;
    }

    const { service, choices, recommendedPrice } = entry;
    const selectedPrice = recommendedPrice ?? choices[0];
    setForm((current) => ({
      ...current,
      agency_service_id: service.id,
      agency_service_price_version_id: selectedPrice?.id ?? "",
      group_title: agencyServiceStoredName(
        service.service_key,
        service.service_name,
        t,
      ),
      description: service.description
        ? service.description.trim()
        : current.description,
      unit_price: selectedPrice
        ? moneyInputText(selectedPrice.unit_price)
        : current.unit_price,
      currency: selectedPrice?.currency || current.currency,
      vat_rate: selectedPrice
        ? String(selectedPrice.vat_rate ?? "0")
        : current.vat_rate,
    }));
  }

  function selectPriceVersion(priceVersionId: string) {
    const selectedPrice = priceChoices.find((choice) => choice.id === priceVersionId);
    if (!selectedPrice) return;
    setForm((current) => ({
      ...current,
      agency_service_price_version_id: selectedPrice.id,
      unit_price: moneyInputText(selectedPrice.unit_price),
      currency: selectedPrice.currency,
      vat_rate: String(selectedPrice.vat_rate ?? "0"),
    }));
  }

  return (
    <SheetSectionCard icon={ListTree} title={title}>
      <div className="grid gap-3 md:grid-cols-4">
        <Field
          label={lang === "de" ? "Katalogleistung" : "Услуга каталога"}
          className="md:col-span-2"
        >
          <NativeComboboxSelect
            value={form.agency_service_id}
            onChange={(event) => selectAgencyService(event.target.value)}
            className={selectClass}
          >
            <option value="">
              {lang === "de"
                ? "Manuelle Gruppe ohne Katalogbezug"
                : "Ручная группа без позиции каталога"}
            </option>
            {agencyServiceOptions.map(({ service, choices, recommendedPrice }) => (
              <option key={service.id} value={service.id} disabled={choices.length === 0}>
                {agencyServiceNameLabel(service.service_key, service.service_name, t)}
                {recommendedPrice
                  ? ` · ${String(recommendedPrice.unit_price)} ${recommendedPrice.currency}`
                  : ""}
              </option>
            ))}
          </NativeComboboxSelect>
        </Field>
        <Field
          label={lang === "de" ? "Katalogpreis" : "Цена каталога"}
          className="md:col-span-2"
        >
          <NativeComboboxSelect
            value={form.agency_service_price_version_id}
            onChange={(event) => selectPriceVersion(event.target.value)}
            disabled={!selectedAgencyService || priceChoices.length === 0}
            className={selectClass}
          >
            {!selectedAgencyService ? (
              <option value="">
                {lang === "de"
                  ? "Zuerst Katalogleistung wählen"
                  : "Сначала выберите услугу каталога"}
              </option>
            ) : null}
            {priceChoices.map((choice) => (
              <option key={choice.id || "catalog-fallback"} value={choice.id}>
                {serviceGroupPriceChoiceLabel(
                  choice,
                  locale,
                  t.finance_catalog_open_ended,
                  recommendedLabel,
                )}
              </option>
            ))}
          </NativeComboboxSelect>
        </Field>
        <Field label={t.orders_service_group_title} className="md:col-span-2">
          <Input
            value={form.group_title}
            onChange={(event) =>
              setForm((current) => ({
                ...current,
                group_title: event.target.value,
              }))
            }
            className={inputClass}
            placeholder={t.orders_service_group_title_placeholder}
          />
        </Field>
        <Field label={t.orders_service_group_service_date}>
          <Input
            type="date"
            value={form.service_date}
            onChange={(event) =>
              setForm((current) => ({
                ...current,
                service_date: event.target.value,
              }))
            }
            className={inputClass}
          />
        </Field>
        <Field label={t.orders_service_group_description}>
          <Input
            value={form.description}
            onChange={(event) =>
              setForm((current) => ({
                ...current,
                description: event.target.value,
              }))
            }
            className={inputClass}
          />
        </Field>
      </div>
    </SheetSectionCard>
  );
}

function WizardCostSection({
  form,
  setForm,
  title,
  translations: t,
}: {
  form: WizardForm;
  setForm: WizardFormSetter;
  title: ReactNode;
  translations: Translations;
}) {
  return (
    <SheetSectionCard icon={Coins} title={title}>
      <div className="grid gap-3 md:grid-cols-4">
        <Field label={t.orders_service_group_quantity}>
          <Input
            value={form.quantity}
            onChange={(event) =>
              setForm((current) => ({
                ...current,
                quantity: event.target.value,
              }))
            }
            className={inputClass}
          />
        </Field>
        <Field label={t.orders_service_group_unit_price}>
          <MoneyInput
            allowZero
            value={form.unit_price}
            readOnly={Boolean(form.agency_service_id)}
            disabled={Boolean(form.agency_service_id)}
            onChange={(event) =>
              setForm((current) => ({
                ...current,
                unit_price: event.target.value,
              }))
            }
            className={inputClass}
          />
        </Field>
        <Field label={t.orders_service_group_vat_percent}>
          <Input
            value={form.vat_rate}
            readOnly={Boolean(form.agency_service_id)}
            disabled={Boolean(form.agency_service_id)}
            onChange={(event) =>
              setForm((current) => ({
                ...current,
                vat_rate: event.target.value,
              }))
            }
            className={inputClass}
          />
        </Field>
        <Field label={t.orders_service_group_currency}>
          <Input
            value={form.currency}
            readOnly={Boolean(form.agency_service_id)}
            disabled={Boolean(form.agency_service_id)}
            onChange={(event) =>
              setForm((current) => ({
                ...current,
                currency: event.target.value,
              }))
            }
            className={inputClass}
          />
        </Field>
      </div>
    </SheetSectionCard>
  );
}

function WizardParticipantsSection({
  form,
  setForm,
  providers,
  taxonomyNodes,
  providerDoctors,
  selectedDoctorCount,
  translations: t,
  onLoadProviderDoctors,
  onUpdateParticipant,
}: {
  form: WizardForm;
  setForm: WizardFormSetter;
  providers: ProviderOption[];
  taxonomyNodes: ProviderTaxonomyNode[];
  providerDoctors: Record<string, DoctorOption[]>;
  selectedDoctorCount: number;
  translations: Translations;
  onLoadProviderDoctors?: (providerId: string) => void | Promise<void>;
  onUpdateParticipant: UpdateWizardParticipant;
}) {
  function addParticipant() {
    setForm((current) => ({
      ...current,
      participants: [...current.participants, createBlankParticipant()],
    }));
  }

  function removeParticipant(index: number) {
    setForm((current) => ({
      ...current,
      participants: current.participants.filter(
        (_, participantIndex) => participantIndex !== index,
      ),
    }));
  }

  return (
    <SheetSectionCard
      icon={Stethoscope}
      title={t.orders_service_group_doctors}
      description={formatCountMessage(
        t.orders_service_group_wizard_preview_summary,
        selectedDoctorCount,
      )}
      action={
        <Button
          type="button"
          variant="outline"
          size="sm"
          className="rounded-lg"
          onClick={addParticipant}
        >
          {t.orders_service_group_add_doctor}
        </Button>
      }
    >
      <div className="space-y-2">
        {form.participants.map((participant, index) => (
          <WizardParticipantRow
            key={participant.clientKey}
            participant={participant}
            index={index}
            doctors={
              participant.provider_id
                ? providerDoctors[participant.provider_id] ?? []
                : []
            }
            providers={providers}
            taxonomyNodes={taxonomyNodes}
            translations={t}
            canRemove={form.participants.length > 1}
            onLoadProviderDoctors={onLoadProviderDoctors}
            onRemove={() => removeParticipant(index)}
            onUpdateParticipant={onUpdateParticipant}
          />
        ))}
      </div>
    </SheetSectionCard>
  );
}

function WizardParticipantRow({
  participant,
  index,
  doctors,
  providers,
  taxonomyNodes,
  translations: t,
  canRemove,
  onLoadProviderDoctors,
  onRemove,
  onUpdateParticipant,
}: {
  participant: WizardParticipant;
  index: number;
  doctors: DoctorOption[];
  providers: ProviderOption[];
  taxonomyNodes: ProviderTaxonomyNode[];
  translations: Translations;
  canRemove: boolean;
  onLoadProviderDoctors?: (providerId: string) => void | Promise<void>;
  onRemove: () => void;
  onUpdateParticipant: UpdateWizardParticipant;
}) {
  const { lang } = useLang();

  function handleProviderChange(providerId: string) {
    onUpdateParticipant(index, {
      provider_id: providerId,
      doctor_id: "",
    });
    if (providerId) void onLoadProviderDoctors?.(providerId);
  }

  return (
    <div className="grid gap-2 rounded-xl border border-border/50 bg-card/70 p-3 md:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_minmax(0,1fr)_auto]">
      <Field label={t.orders_service_group_provider}>
        <ProviderSelectWithTaxonomyFilter
          value={participant.provider_id}
          providers={providers}
          taxonomyNodes={taxonomyNodes}
          providerPlaceholder={t.orders_service_group_select_provider}
          taxonomyPlaceholder={t.providers_category}
          taxonomyAllLabel={t.providers_all}
          containerClassName="grid-cols-1"
          taxonomySelectClassName={selectClass}
          providerSelectClassName={selectClass}
          providerLabel={(provider) => provider.name}
          onChange={handleProviderChange}
        />
      </Field>
      <Field label={t.orders_service_group_doctor}>
        <NativeComboboxSelect
          value={participant.doctor_id}
          onChange={(event) =>
            onUpdateParticipant(index, { doctor_id: event.target.value })
          }
          className={selectClass}
          disabled={!participant.provider_id}
        >
          <option value="">{t.orders_service_group_select_doctor}</option>
          {doctors.map((doctor) => (
            <option key={doctor.id} value={doctor.id}>
              {doctor.name}
              {doctorSpecialtyLabel(doctor, lang) ? ` - ${doctorSpecialtyLabel(doctor, lang)}` : ""}
            </option>
          ))}
        </NativeComboboxSelect>
      </Field>
      <Field label={t.orders_service_group_role_label}>
        <Input
          value={participant.role_label}
          onChange={(event) =>
            onUpdateParticipant(index, { role_label: event.target.value })
          }
          className={inputClass}
          placeholder={t.orders_service_group_role_placeholder}
        />
      </Field>
      <div className="flex items-end">
        <Button
          type="button"
          variant="outline"
          size="sm"
          className="rounded-lg"
          disabled={!canRemove}
          onClick={onRemove}
        >
          {t.orders_service_group_remove}
        </Button>
      </div>
    </div>
  );
}

function WizardPreviewSection({
  duplicateDoctorCount,
  selectedDoctorCount,
  translations: t,
}: {
  duplicateDoctorCount: number;
  selectedDoctorCount: number;
  translations: Translations;
}) {
  return (
    <SheetSectionCard icon={ScanEye} title={t.orders_service_group_preview}>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className={tokens.text.muted}>
          {formatCountMessage(
            t.orders_service_group_wizard_preview_summary,
            selectedDoctorCount,
          )}
        </p>
        <CountBadge>
          {duplicateDoctorCount > 0
            ? t.orders_service_group_duplicates
            : t.orders_service_group_ready}
        </CountBadge>
      </div>
    </SheetSectionCard>
  );
}

function WizardSubmitActions({
  creating,
  translations: t,
  onCancel,
}: {
  creating: boolean;
  translations: Translations;
  onCancel?: () => void;
}) {
  return (
    <div className="flex justify-end gap-2">
      {onCancel ? (
        <Button type="button" variant="outline" className="rounded-lg" disabled={creating} onClick={onCancel}>
          {t.common_cancel}
        </Button>
      ) : null}
      <Button type="submit" className="rounded-lg" disabled={creating}>
        {creating
          ? t.orders_service_group_creating
          : t.orders_service_group_save_preview}
      </Button>
    </div>
  );
}

function numberOrNull(value: string) {
  const normalized = value.replace(",", ".").trim();
  if (!normalized) return null;
  const parsed = Number(normalized);
  return Number.isFinite(parsed) ? parsed : null;
}
