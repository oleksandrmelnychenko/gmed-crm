import { useEffect, useMemo, useState, type Dispatch, type FormEvent, type SetStateAction } from "react";
import {
  CirclePlus,
  Coins,
  FileText,
  Paperclip,
  Stethoscope,
} from "lucide-react";
import { AdminSheetScaffold, SheetFormFooter } from "@/components/admin-page-patterns";
import { serviceLineDeltaGross } from "@/components/order-budget/order-budget";
import { OrderBudgetIndicator } from "@/components/order-budget/order-budget-indicator";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import {
  Banner,
  Field,
  checkboxClass,
  inputClass as inputClassName,
  selectClass as selectClassName,
  tokens,
} from "@/components/ui-shell";
import {
  agencyCatalogItemDescription,
  agencyCatalogItemName,
  agencyServiceStoredName,
  agencyServiceUnitLabel,
} from "@/lib/agency-service-labels";
import { ApiRequestError, apiFetch } from "@/lib/api";
import { useLang } from "@/lib/i18n";
import { parseDiscountPercent, parseMoneyInput } from "@/lib/money";
import { localizeDocumentCode } from "@/lib/required-document-labels";
import { cn } from "@/lib/utils";
import {
  listAgencyServicePriceChoices,
  resolveAgencyServicePrice,
} from "@/pages/contracts/model/contracts-model";
import type { AgencyServiceItem } from "@/pages/contracts/model/types";
import { transitLineRebilledWarning } from "@/pages/patients/ui/sections/patient-billing-double-billing";
import { useOrderRebilledReceipts } from "@/pages/patients/ui/sections/use-order-rebilled-receipts";
import { doctorSpecialtyLabel } from "@/pages/providers/model/specialization-labels";
import type { ProviderTaxonomyNode } from "@/pages/providers/model/types";
import { ProviderSelectWithTaxonomyFilter } from "@/pages/providers/ui/provider-select-with-taxonomy-filter";
import { createOrderLeistung } from "../../data/order-api";
import { runWithFinally } from "../../model/async-task";
import {
  withSignedTermsChoice,
  type SignedTermsChoice,
} from "../../model/client-signature";
import {
  leistungUnitPriceProblem,
  leistungVatRateProblem,
  localizeLeistungServerError,
} from "../../model/leistung-form-errors";
import {
  optString,
  withCostPassthrough,
  withTaxProfile,
  type PositionTaxProfile,
} from "../../model/order-model";
import { priceVersionDisplayName } from "../../model/order-service-presentation";
import {
  applyAgencyServiceToLeistungForm,
  createOrderPageLabels,
  taxProfileOptionLabel,
} from "../../model/orders-page-helpers";
import {
  editPartnerCostAmounts,
  partnerCostAmountsError,
  partnerCostAmountsForSubmit,
} from "../../model/partner-cost-amounts";
import type {
  DoctorOption,
  Leistung,
  LeistungFormState,
  OrderDetail,
  ProviderOption,
  SupportingDocumentOption,
} from "../../model/types";
import { OrderSheetSection } from "../shared/orders-primitives";

export type CreateLeistungSheetProps = {
  open: boolean;
  orderId: string | null;
  orderDetail: OrderDetail | null;
  estimateLeistungen: Leistung[];
  initialForm: LeistungFormState;
  appointmentId: string | null;
  providers: ProviderOption[];
  taxonomyNodes: ProviderTaxonomyNode[];
  providerDoctors: Record<string, DoctorOption[]>;
  agencyServices: AgencyServiceItem[];
  supportingDocumentOptions: SupportingDocumentOption[];
  canManagePartnerCosts: boolean;
  readsOnlyOrderPart: boolean;
  canViewInvoices: boolean;
  askSignedTermsServiceChoice: (
    refusal: ApiRequestError,
  ) => Promise<SignedTermsChoice>;
  onEnsureProviderDoctors: (providerId: string) => void;
  onClose: () => void;
  onCreated: () => void;
};

type LeistungCatalogOption = {
  id: string;
  label: string;
  disabled: boolean;
};

function LeistungBasisSection({
  t,
  lang,
  labels,
  orderDetail,
  leistungForm,
  catalogOptions,
  selectedService,
  recommendedPriceVersion,
  priceVersions,
  serviceDescriptionFocused,
  onSelectAgencyService,
  onDescriptionFocusChange,
  onFormChange,
}: {
  t: ReturnType<typeof useLang>["t"];
  lang: ReturnType<typeof useLang>["lang"];
  labels: ReturnType<typeof createOrderPageLabels>;
  orderDetail: OrderDetail | null;
  leistungForm: LeistungFormState;
  catalogOptions: readonly LeistungCatalogOption[];
  selectedService: AgencyServiceItem | null;
  recommendedPriceVersion: ReturnType<typeof resolveAgencyServicePrice> | null;
  priceVersions: ReturnType<typeof listAgencyServicePriceChoices>;
  serviceDescriptionFocused: boolean;
  onSelectAgencyService: (agencyServiceId: string) => void;
  onDescriptionFocusChange: (focused: boolean) => void;
  onFormChange: Dispatch<SetStateAction<LeistungFormState>>;
}) {
  const { l, formatMoney, formatDateOnlyLabel } = labels;
  const catalogStoredName = selectedService
    ? agencyServiceStoredName(selectedService.service_key, selectedService.service_name, t)
    : "";
  const showsCatalogName =
    Boolean(selectedService) && leistungForm.description.trim() === catalogStoredName;
  const displayValue =
    showsCatalogName && selectedService
      ? agencyCatalogItemName(selectedService, t, lang)
      : leistungForm.description;
  const fieldValue = serviceDescriptionFocused ? leistungForm.description : displayValue;

  return (
    <OrderSheetSection icon={FileText} title={l("orders_basis")}>
      <div className="grid grid-cols-1 gap-3 md:grid-cols-4">
        <Field
          htmlFor="order-service-agencyServiceId"
          label={t.revenue_agency_service_catalog_items}
          className="md:col-span-4"
        >
          <NativeComboboxSelect
            id="order-service-agencyServiceId"
            value={leistungForm.agencyServiceId}
            onChange={(event) => onSelectAgencyService(event.target.value)}
            className={selectClassName}
          >
            <option value="">
              {lang === "de"
                ? "Individuelle Leistung ohne Katalogbezug"
                : "Индивидуальная услуга без позиции каталога"}
            </option>
            {catalogOptions.map((option) => (
              <option key={option.id} value={option.id} disabled={option.disabled}>
                {option.label}
              </option>
            ))}
          </NativeComboboxSelect>
          {leistungForm.agencyServiceId ? (
            <p className="mt-2 text-xs text-muted-foreground">
              {selectedService?.description
                ? agencyCatalogItemDescription(selectedService, t, lang)
                : t.common_not_set}
            </p>
          ) : null}
        </Field>
        {selectedService ? (
          <Field
            htmlFor="order-service-agencyServicePriceVersionId"
            label={lang === "de" ? "Katalogpreis" : "Цена каталога"}
            className="md:col-span-4"
          >
            <NativeComboboxSelect
              id="order-service-agencyServicePriceVersionId"
              value={leistungForm.agencyServicePriceVersionId}
              onChange={(event) => {
                const agencyServicePriceVersionId = event.target.value;
                const priceVersion = priceVersions.find(
                  (version) => version.id === agencyServicePriceVersionId,
                );
                if (!priceVersion) return;
                onFormChange((current) => ({
                  ...current,
                  agencyServicePriceVersionId,
                  unitPrice: String(priceVersion.unit_price ?? ""),
                  currency: priceVersion.currency || current.currency,
                  vatRate: String(priceVersion.vat_rate ?? "0"),
                }));
              }}
              className={selectClassName}
            >
              {priceVersions.map((priceVersion) => {
                const isRecommended = priceVersion.id === recommendedPriceVersion?.id;
                const period = `${formatDateOnlyLabel(priceVersion.valid_from)} — ${
                  priceVersion.valid_to
                    ? formatDateOnlyLabel(priceVersion.valid_to)
                    : t.finance_catalog_open_ended
                }`;
                const versionName = priceVersionDisplayName(priceVersion);
                return (
                  <option
                    key={priceVersion.id || "catalog-fallback"}
                    value={priceVersion.id}
                    disabled={Boolean(
                      orderDetail?.currency &&
                        priceVersion.currency.toUpperCase() !==
                          orderDetail.currency.toUpperCase(),
                    )}
                  >
                    {formatMoney(priceVersion.unit_price, priceVersion.currency)}
                    {versionName ? ` · ${versionName}` : ""}
                    {` · ${period}`}
                    {isRecommended
                      ? ` · ${
                          lang === "de"
                            ? "Empfohlen zum Auftragsdatum"
                            : "Рекомендуется на дату заказа"
                        }`
                      : ""}
                  </option>
                );
              })}
            </NativeComboboxSelect>
          </Field>
        ) : null}
        <Field
          htmlFor="order-service-description"
          label={t.orders_service_description}
          className="md:col-span-2"
        >
          <Input
            required
            id="order-service-description"
            value={fieldValue}
            onFocus={() => onDescriptionFocusChange(true)}
            onBlur={() => onDescriptionFocusChange(false)}
            onChange={(event) => {
              const typed = event.target.value;
              onFormChange((current) => ({
                ...current,
                description:
                  !serviceDescriptionFocused &&
                  showsCatalogName &&
                  typed === displayValue
                    ? current.description
                    : typed,
              }));
            }}
            className={inputClassName}
          />
          {showsCatalogName && displayValue !== catalogStoredName ? (
            <p className="mt-1 text-xs text-muted-foreground">
              {lang === "de" ? "In Dokumenten: " : "В документах: "}
              {catalogStoredName}
            </p>
          ) : null}
        </Field>
        <Field
          htmlFor="order-service-notes"
          label={t.orders_service_notes}
          className="md:col-span-2"
        >
          <Input
            id="order-service-notes"
            value={leistungForm.notes}
            onChange={(event) =>
              onFormChange((current) => ({
                ...current,
                notes: event.target.value,
              }))
            }
            className={inputClassName}
          />
        </Field>
      </div>
    </OrderSheetSection>
  );
}

function LeistungCostSection({
  t,
  lang,
  title,
  leistungForm,
  positionTaxProfiles,
  filteredTaxProfiles,
  canManagePartnerCosts,
  onFormChange,
  onEditPartnerCost,
}: {
  t: ReturnType<typeof useLang>["t"];
  lang: ReturnType<typeof useLang>["lang"];
  title: string;
  leistungForm: LeistungFormState;
  positionTaxProfiles: readonly PositionTaxProfile[];
  filteredTaxProfiles: readonly PositionTaxProfile[];
  canManagePartnerCosts: boolean;
  onFormChange: Dispatch<SetStateAction<LeistungFormState>>;
  onEditPartnerCost: (field: "net" | "vat" | "gross", value: string) => void;
}) {
  const vatLocked = Boolean(
    leistungForm.agencyServiceId ||
      leistungForm.taxProfileId ||
      leistungForm.isCostPassthrough,
  );

  return (
    <OrderSheetSection icon={Coins} title={title}>
      <div className="grid grid-cols-1 gap-3 md:grid-cols-3">
        <Field htmlFor="order-service-quantity" label={t.orders_service_quantity}>
          <Input
            id="order-service-quantity"
            value={leistungForm.quantity}
            onChange={(event) =>
              onFormChange((current) => ({ ...current, quantity: event.target.value }))
            }
            className={inputClassName}
          />
        </Field>
        <Field
          htmlFor="order-service-unitPrice"
          label={`${t.orders_service_unit_price} (${leistungForm.currency})`}
        >
          <Input
            id="order-service-unitPrice"
            value={leistungForm.unitPrice}
            readOnly={Boolean(leistungForm.agencyServiceId)}
            disabled={Boolean(leistungForm.agencyServiceId)}
            onChange={(event) =>
              onFormChange((current) => ({ ...current, unitPrice: event.target.value }))
            }
            className={inputClassName}
          />
        </Field>
        <Field
          htmlFor="order-service-discount"
          label={lang === "de" ? "Rabatt, %" : "Скидка, %"}
        >
          <Input
            id="order-service-discount"
            inputMode="decimal"
            placeholder="0"
            value={leistungForm.isCostPassthrough ? "" : leistungForm.discountPercent}
            disabled={leistungForm.isCostPassthrough}
            onChange={(event) =>
              onFormChange((current) => ({
                ...current,
                discountPercent: event.target.value,
              }))
            }
            className={inputClassName}
          />
        </Field>
        <Field
          htmlFor="order-service-taxProfile"
          label={lang === "de" ? "Steuerprofil" : "Налоговый профиль"}
        >
          <NativeComboboxSelect
            id="order-service-taxProfile"
            data-testid="order-service-tax-profile"
            value={leistungForm.taxProfileId}
            disabled={leistungForm.isCostPassthrough}
            onChange={(event) =>
              onFormChange((current) =>
                withTaxProfile(current, event.target.value, positionTaxProfiles),
              )
            }
            className={selectClassName}
          >
            <option value="">
              {lang === "de" ? "Standard des Katalogs" : "По каталогу"}
            </option>
            {filteredTaxProfiles.map((profile) => (
              <option key={profile.id} value={profile.id}>
                {taxProfileOptionLabel(profile, lang)}
              </option>
            ))}
          </NativeComboboxSelect>
        </Field>
        <Field htmlFor="order-service-vatRate" label={t.orders_service_vat_percent}>
          <Input
            id="order-service-vatRate"
            value={leistungForm.vatRate}
            readOnly={vatLocked}
            disabled={vatLocked}
            onChange={(event) =>
              onFormChange((current) => ({ ...current, vatRate: event.target.value }))
            }
            className={inputClassName}
          />
        </Field>
        {canManagePartnerCosts ? (
          <>
            <Field
              htmlFor="order-service-plannedPartnerCostNet"
              label={
                lang === "de"
                  ? "Geplante Partnerkosten ohne Mehrwertsteuer"
                  : "Плановые затраты на партнёра без налога"
              }
            >
              <Input
                id="order-service-plannedPartnerCostNet"
                inputMode="decimal"
                value={leistungForm.plannedPartnerCost.net}
                onChange={(event) => onEditPartnerCost("net", event.target.value)}
                className={inputClassName}
              />
            </Field>
            <Field
              htmlFor="order-service-plannedPartnerCostVat"
              label={
                lang === "de"
                  ? "Mehrwertsteuer auf geplante Partnerkosten"
                  : "Налог на плановые затраты партнёра"
              }
            >
              <Input
                id="order-service-plannedPartnerCostVat"
                inputMode="decimal"
                value={leistungForm.plannedPartnerCost.vat}
                onChange={(event) => onEditPartnerCost("vat", event.target.value)}
                className={inputClassName}
              />
            </Field>
            <Field
              htmlFor="order-service-plannedPartnerCostGross"
              label={
                lang === "de"
                  ? "Geplante Partnerkosten mit Mehrwertsteuer"
                  : "Плановые затраты на партнёра с налогом"
              }
            >
              <Input
                id="order-service-plannedPartnerCostGross"
                inputMode="decimal"
                value={leistungForm.plannedPartnerCost.gross}
                onChange={(event) => onEditPartnerCost("gross", event.target.value)}
                className={inputClassName}
              />
            </Field>
          </>
        ) : null}
      </div>
    </OrderSheetSection>
  );
}

export function CreateLeistungSheet(props: CreateLeistungSheetProps) {
  if (!props.open) return null;
  return (
    <CreateLeistungSheetContent
      key={props.appointmentId ?? "new"}
      orderId={props.orderId}
      orderDetail={props.orderDetail}
      estimateLeistungen={props.estimateLeistungen}
      initialForm={props.initialForm}
      appointmentId={props.appointmentId}
      providers={props.providers}
      taxonomyNodes={props.taxonomyNodes}
      providerDoctors={props.providerDoctors}
      agencyServices={props.agencyServices}
      supportingDocumentOptions={props.supportingDocumentOptions}
      canManagePartnerCosts={props.canManagePartnerCosts}
      readsOnlyOrderPart={props.readsOnlyOrderPart}
      canViewInvoices={props.canViewInvoices}
      askSignedTermsServiceChoice={props.askSignedTermsServiceChoice}
      onEnsureProviderDoctors={props.onEnsureProviderDoctors}
      onClose={props.onClose}
      onCreated={props.onCreated}
    />
  );
}

function CreateLeistungSheetContent({
  orderId,
  orderDetail,
  estimateLeistungen,
  initialForm,
  appointmentId,
  providers,
  taxonomyNodes,
  providerDoctors,
  agencyServices,
  supportingDocumentOptions,
  canManagePartnerCosts,
  readsOnlyOrderPart,
  canViewInvoices,
  askSignedTermsServiceChoice,
  onEnsureProviderDoctors,
  onClose,
  onCreated,
}: Omit<CreateLeistungSheetProps, "open">) {
  const { t, lang } = useLang();
  const labels = useMemo(() => createOrderPageLabels(lang, t), [lang, t]);
  const { l, formatMoney } = labels;

  const [leistungForm, setLeistungForm] = useState<LeistungFormState>(() => initialForm);
  const [leistungSaving, setLeistungSaving] = useState(false);
  const [leistungError, setLeistungError] = useState<string | null>(null);
  const [serviceDescriptionFocused, setServiceDescriptionFocused] = useState(false);
  const [positionTaxProfiles, setPositionTaxProfiles] = useState<PositionTaxProfile[]>([]);

  useEffect(() => {
    let cancelled = false;
    apiFetch<PositionTaxProfile[] | { items?: PositionTaxProfile[] }>("/tax-profiles")
      .then((payload) => {
        if (cancelled) return;
        const items = Array.isArray(payload) ? payload : (payload.items ?? []);
        setPositionTaxProfiles(items.filter((profile) => profile.is_active));
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, []);

  const initialProviderId = initialForm.providerId;
  useEffect(() => {
    if (initialProviderId) {
      onEnsureProviderDoctors(initialProviderId);
    }
  }, [initialProviderId, onEnsureProviderDoctors]);

  const leistungDoctorOptions = useMemo(
    () =>
      leistungForm.providerId
        ? (providerDoctors[leistungForm.providerId] ?? [])
        : [],
    [leistungForm.providerId, providerDoctors],
  );

  const agencyServiceById = useMemo(
    () => new Map(agencyServices.map((item) => [item.id, item])),
    [agencyServices],
  );

  const selectedLeistungAgencyService = leistungForm.agencyServiceId
    ? (agencyServiceById.get(leistungForm.agencyServiceId) ?? null)
    : null;

  const catalogOptions = useMemo<LeistungCatalogOption[]>(() => {
    const effectiveDate = orderDetail?.date_from || undefined;
    const orderCurrencyUpper = orderDetail?.currency?.toUpperCase() ?? null;
    return agencyServices.map((service) => {
      const compatiblePrices = listAgencyServicePriceChoices(service, effectiveDate).filter(
        (price) =>
          (price.id || price.is_effective) &&
          (!orderCurrencyUpper || price.currency.toUpperCase() === orderCurrencyUpper),
      );
      const previewPrice =
        compatiblePrices.find((price) => price.is_effective) ?? compatiblePrices[0];
      return {
        id: service.id,
        disabled: !previewPrice,
        label: `${agencyCatalogItemName(service, t, lang)}${
          previewPrice
            ? ` · ${formatMoney(previewPrice.unit_price, previewPrice.currency)} · ${agencyServiceUnitLabel(service.unit_label, t)}`
            : " · —"
        }`,
      };
    });
  }, [agencyServices, formatMoney, lang, orderDetail?.currency, orderDetail?.date_from, t]);

  const recommendedLeistungPriceVersion = useMemo(
    () =>
      selectedLeistungAgencyService
        ? resolveAgencyServicePrice(
            selectedLeistungAgencyService,
            orderDetail?.date_from || undefined,
          )
        : null,
    [orderDetail?.date_from, selectedLeistungAgencyService],
  );

  const leistungPriceVersions = useMemo(() => {
    if (!selectedLeistungAgencyService) return [];
    return listAgencyServicePriceChoices(
      selectedLeistungAgencyService,
      orderDetail?.date_from || undefined,
    ).filter((price) => price.id || price.is_effective);
  }, [orderDetail?.date_from, selectedLeistungAgencyService]);

  const filteredTaxProfiles = useMemo(
    () =>
      positionTaxProfiles.filter(
        (profile) =>
          leistungForm.isCostPassthrough === (profile.vat_category === "pass_through"),
      ),
    [leistungForm.isCostPassthrough, positionTaxProfiles],
  );

  const transitRebilledReceipts = useOrderRebilledReceipts({
    patientId: orderDetail?.patient_id,
    orderId,
    enabled: leistungForm.isCostPassthrough && canViewInvoices,
  });

  const transitRebilledWarning = leistungForm.isCostPassthrough
    ? transitLineRebilledWarning(lang, [leistungForm.description], transitRebilledReceipts)
    : null;

  function applyCatalogServiceToLeistungForm(agencyServiceId: string) {
    setLeistungError(null);
    setLeistungForm((current) =>
      applyAgencyServiceToLeistungForm(
        current,
        agencyServiceId,
        agencyServices,
        estimateLeistungen,
        orderDetail,
        t,
      ),
    );
  }

  function editLeistungPartnerCost(field: "net" | "vat" | "gross", value: string) {
    setLeistungForm((current) => ({
      ...current,
      plannedPartnerCost: editPartnerCostAmounts(
        current.plannedPartnerCost,
        field,
        value,
      ),
    }));
  }

  async function handleAddLeistung(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();

    if (!orderId) {
      setLeistungError(l("orders_error_select_order_first"));
      return;
    }

    const quantity = Number(leistungForm.quantity.replace(",", "."));
    const unitPrice = parseMoneyInput(leistungForm.unitPrice);
    const vatRate = Number(leistungForm.vatRate.replace(",", "."));
    const plannedCost = partnerCostAmountsForSubmit(leistungForm.plannedPartnerCost);

    if (!leistungForm.description.trim()) {
      setLeistungError(l("orders_error_description_required"));
      return;
    }
    if (!Number.isFinite(quantity) || quantity <= 0) {
      setLeistungError(l("orders_error_quantity_positive"));
      return;
    }
    const unitPriceProblem = leistungUnitPriceProblem(leistungForm.unitPrice, lang);
    if (unitPriceProblem) {
      setLeistungError(unitPriceProblem);
      return;
    }
    const vatRateProblem = leistungVatRateProblem(leistungForm.vatRate, lang);
    if (vatRateProblem) {
      setLeistungError(vatRateProblem);
      return;
    }
    if (!plannedCost) {
      setLeistungError(partnerCostAmountsError(lang));
      return;
    }
    const discountPercent = parseDiscountPercent(leistungForm.discountPercent);
    if (discountPercent === null) {
      setLeistungError(
        lang === "de"
          ? "Rabatt: 0 bis 100 % mit höchstens zwei Nachkommastellen."
          : "Скидка: от 0 до 100 % с не более чем двумя знаками после запятой.",
      );
      return;
    }

    setLeistungSaving(true);
    setLeistungError(null);
    await runWithFinally(
      async () => {
        try {
          await withSignedTermsChoice(
            (mode) =>
              createOrderLeistung(orderId, {
                confirm_signature_reset: mode === "reset_signature",
                keep_signature: mode === "keep_signature",
                agency_service_id: optString(leistungForm.agencyServiceId),
                agency_service_price_version_id: optString(
                  leistungForm.agencyServicePriceVersionId,
                ),
                description: leistungForm.description.trim(),
                quantity,
                unit_price: unitPrice,
                vat_rate: vatRate,
                discount_percent: leistungForm.isCostPassthrough ? 0 : discountPercent,
                planned_partner_cost_net: plannedCost.net,
                planned_partner_cost_vat: plannedCost.vat,
                planned_partner_cost_gross: plannedCost.gross,
                is_cost_passthrough: leistungForm.isCostPassthrough,
                tax_profile_id: optString(leistungForm.taxProfileId),
                provider_id: optString(leistungForm.providerId),
                doctor_id: optString(leistungForm.doctorId),
                external_document_id: optString(leistungForm.externalDocumentId),
                notes: optString(leistungForm.notes),
                source_medical_appointment_id: appointmentId ?? undefined,
              }),
            askSignedTermsServiceChoice,
          );
          onClose();
          onCreated();
        } catch (err) {
          setLeistungError(
            err instanceof Error
              ? localizeLeistungServerError(err.message, lang)
              : l("orders_error_add_leistung"),
          );
        }
      },
      () => {
        setLeistungSaving(false);
      },
    );
  }

  return (
    <Sheet
      open
      onOpenChange={(nextOpen) => {
        if (!nextOpen) onClose();
      }}
    >
      <SheetContent
        side="right"
        className="w-full border-l border-border p-0 sm:max-w-[860px]"
      >
        <form onSubmit={handleAddLeistung} className="flex h-full min-h-0 flex-col">
          <AdminSheetScaffold
            icon={CirclePlus}
            title={t.orders_add_service_title}
            footer={
              <SheetFormFooter
                cancelLabel={t.common_cancel}
                submitLabel={t.common_save}
                submittingLabel={t.common_save}
                submitting={leistungSaving}
                submitDisabled={leistungSaving}
                onCancel={onClose}
                secondaryAction={
                  readsOnlyOrderPart ? null : (
                    <OrderBudgetIndicator
                      orderId={orderId}
                      lang={lang}
                      deltaGross={serviceLineDeltaGross(leistungForm)}
                      testId="order-service-budget"
                    />
                  )
                }
              />
            }
            headerClassName="px-4 py-3"
            bodyClassName="min-h-0 overscroll-y-contain space-y-4 px-5 py-4"
          >
            {leistungError ? (
              <Banner tone="error" withIcon>
                {leistungError}
              </Banner>
            ) : null}

            <LeistungBasisSection
              t={t}
              lang={lang}
              labels={labels}
              orderDetail={orderDetail}
              leistungForm={leistungForm}
              catalogOptions={catalogOptions}
              selectedService={selectedLeistungAgencyService}
              recommendedPriceVersion={recommendedLeistungPriceVersion}
              priceVersions={leistungPriceVersions}
              serviceDescriptionFocused={serviceDescriptionFocused}
              onSelectAgencyService={applyCatalogServiceToLeistungForm}
              onDescriptionFocusChange={setServiceDescriptionFocused}
              onFormChange={setLeistungForm}
            />

            <LeistungCostSection
              t={t}
              lang={lang}
              title={l("orders_kosten")}
              leistungForm={leistungForm}
              positionTaxProfiles={positionTaxProfiles}
              filteredTaxProfiles={filteredTaxProfiles}
              canManagePartnerCosts={canManagePartnerCosts}
              onFormChange={setLeistungForm}
              onEditPartnerCost={editLeistungPartnerCost}
            />

            <OrderSheetSection
              icon={Stethoscope}
              title={t.orders_service_group_doctors}
            >
              <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
                <Field label={t.orders_service_provider}>
                  <ProviderSelectWithTaxonomyFilter
                    value={leistungForm.providerId}
                    providers={providers}
                    taxonomyNodes={taxonomyNodes}
                    providerPlaceholder={t.common_provider}
                    taxonomyPlaceholder={t.providers_category}
                    taxonomyAllLabel={t.providers_all}
                    containerClassName="grid-cols-1 sm:grid-cols-2"
                    taxonomySelectClassName={selectClassName}
                    providerSelectClassName={selectClassName}
                    providerLabel={(provider) =>
                      provider.address_city
                        ? `${provider.name} (${provider.address_city})`
                        : provider.name
                    }
                    onChange={(providerId) => {
                      if (providerId) onEnsureProviderDoctors(providerId);
                      setLeistungForm((current) => ({
                        ...current,
                        providerId,
                        doctorId: "",
                      }));
                    }}
                  />
                </Field>
                <Field
                  htmlFor="order-service-doctorId"
                  label={t.orders_service_doctor}
                >
                  <NativeComboboxSelect
                    id="order-service-doctorId"
                    value={leistungForm.doctorId}
                    onChange={(event) =>
                      setLeistungForm((current) => ({
                        ...current,
                        doctorId: event.target.value,
                      }))
                    }
                    className={selectClassName}
                    disabled={!leistungForm.providerId}
                  >
                    <option value="">{t.common_doctor}</option>
                    {leistungDoctorOptions.map((doctor) => (
                      <option key={doctor.id} value={doctor.id}>
                        {doctor.name}
                        {doctorSpecialtyLabel(doctor, lang)
                          ? ` (${doctorSpecialtyLabel(doctor, lang)})`
                          : ""}
                      </option>
                    ))}
                  </NativeComboboxSelect>
                </Field>
              </div>
            </OrderSheetSection>

            <OrderSheetSection
              icon={Paperclip}
              title={t.orders_supporting_document}
            >
              <div className={cn("rounded-lg px-4 py-3", tokens.surface.mutedCard)}>
                <label
                  htmlFor="leistung-cost-passthrough"
                  aria-label={t.orders_treat_as_cost_pass_through}
                  className="flex items-start gap-3"
                >
                  <input
                    id="leistung-cost-passthrough"
                    type="checkbox"
                    checked={leistungForm.isCostPassthrough}
                    onChange={(event) => {
                      const checked = event.target.checked;
                      setLeistungForm((current) =>
                        withCostPassthrough(current, checked, positionTaxProfiles),
                      );
                    }}
                    className={cn(checkboxClass, "mt-1")}
                  />
                  <span className="text-sm font-medium text-foreground">
                    {t.orders_treat_as_cost_pass_through}
                  </span>
                </label>
              </div>

              {transitRebilledWarning ? (
                <div data-testid="order-transit-rebilled-warning">
                  <Banner tone="warning" withIcon>
                    {transitRebilledWarning}
                  </Banner>
                </div>
              ) : null}

              {leistungForm.isCostPassthrough ? (
                <Field
                  htmlFor="order-service-externalDocumentId"
                  label={t.orders_supporting_document}
                >
                  <NativeComboboxSelect
                    id="order-service-externalDocumentId"
                    value={leistungForm.externalDocumentId}
                    onChange={(event) =>
                      setLeistungForm((current) => ({
                        ...current,
                        externalDocumentId: event.target.value,
                      }))
                    }
                    className={selectClassName}
                  >
                    <option value="">
                      {t.orders_supporting_document_select_hint}
                    </option>
                    {supportingDocumentOptions.map((document) => (
                      <option key={document.id} value={document.id}>
                        {document.auto_name ||
                          document.original_filename ||
                          document.id}
                        {document.art
                          ? ` · ${localizeDocumentCode(document.art, l)}`
                          : ""}
                        {document.original_filename
                          ? ` · ${document.original_filename}`
                          : ""}
                      </option>
                    ))}
                  </NativeComboboxSelect>
                </Field>
              ) : null}
            </OrderSheetSection>
          </AdminSheetScaffold>
        </form>
      </SheetContent>
    </Sheet>
  );
}
