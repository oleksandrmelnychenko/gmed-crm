import { appDateKey, formatAppDate } from "@/lib/app-time-zone";
import {
  formatEnumLabelFromKeys,
  formatUnknownValue,
  type Lang,
  type TranslationKey,
  type Translations,
} from "@/lib/i18n";
import {
  formatMoneyAmount,
  moneyInputText,
  moneyLineAmounts,
  parseMoneyInput,
} from "@/lib/money";
import { seedTaxProfileText } from "@/lib/tax-profile-labels";
import {
  blankAgencyServiceForm,
  valueToInput,
} from "@/pages/contracts/model/contracts-model";
import type {
  AgencyServiceFormState,
  AgencyServiceItem,
} from "@/pages/contracts/model/types";

import {
  SYSTEM_AGENCY_SERVICE_KEYS,
  type AgencyServicePackageUsage,
  type AgencyServiceValidationMessages,
  type CatalogTaxProfile,
  type PackageItemPricingMode,
  type PricePeriod,
  type PriceVersionForm,
  type ServicePackage,
  type ServicePackageForm,
  type ServicePackageItem,
  type ServicePackageItemForm,
  type SystemAgencyServiceAssignment,
  type TaxProfile,
  type TaxProfileForm,
} from "./types";

export { seedTaxProfileText, SYSTEM_AGENCY_SERVICE_KEYS };
export type {
  AgencyServicePackageUsage,
  PackageItemPricingMode,
  SystemAgencyServiceAssignment,
};

export function catalogDate(value: string | null | undefined) {
  return formatAppDate(value ?? "") || (value ?? "");
}

export function catalogEffectiveVatRate(
  row: Pick<CatalogTaxProfile, "vat_rate" | "effective_vat_rate">,
) {
  return row.effective_vat_rate ?? row.vat_rate;
}

export function taxProfileRemovable(
  profile: Pick<TaxProfile, "is_default" | "is_active" | "is_system">,
) {
  return !profile.is_system && !(profile.is_default && profile.is_active);
}

export function selectableTaxProfiles<
  T extends Pick<TaxProfile, "id" | "is_active">,
>(profiles: T[], selectedId: string | null | undefined) {
  return profiles.filter(
    (profile) => profile.is_active || profile.id === selectedId,
  );
}

export function activeTaxProfileId<
  T extends Pick<TaxProfile, "id" | "is_active">,
>(profiles: T[], id: string | null | undefined): string {
  return id &&
    profiles.some((profile) => profile.id === id && profile.is_active)
    ? id
    : "";
}

export const BLANK_TAX_PROFILE_FORM: TaxProfileForm = {
  profileKey: "",
  name: "",
  description: "",
  exemptionReason: "",
  exemptionReasonCode: "",
  vatRate: "19",
  vatCategory: "standard",
  isDefault: false,
  isActive: true,
  validFrom: "",
  validTo: "",
};

let packageItemFormKeySeed = 0;

export function nextPackageItemFormKey() {
  packageItemFormKeySeed += 1;
  return `package-item-form-${packageItemFormKeySeed}`;
}

export const BLANK_PACKAGE_ITEM_FORM: ServicePackageItemForm = {
  formKey: "package-item-form-template",
  agencyServiceId: "",
  agencyServicePriceVersionId: "",
  pricingMode: "automatic",
  description: "",
  serviceKey: "",
  includedQuantity: "1",
  unitLabel: "",
  overageUnitPriceNet: "",
  taxProfileId: "",
  requiresPatientApproval: false,
};

export const BLANK_PACKAGE_FORM: ServicePackageForm = {
  id: "",
  packageKey: "",
  name: "",
  description: "",
  currency: "EUR",
  basePriceNet: "0",
  taxProfileId: "",
  isActive: true,
  validFrom: "",
  validTo: "",
  items: [],
};

export function createBlankPackageItem(unitLabel: string): ServicePackageItemForm {
  return {
    ...BLANK_PACKAGE_ITEM_FORM,
    formKey: nextPackageItemFormKey(),
    unitLabel,
  };
}

export function createBlankPackageForm(unitLabel: string): ServicePackageForm {
  return { ...BLANK_PACKAGE_FORM, items: [createBlankPackageItem(unitLabel)] };
}

export function todayInputDate() {
  return appDateKey();
}

function priceVersionSignature(form: PriceVersionForm): string {
  const { name, netPrice, currency, vatRate, taxProfileId, validFrom, validTo } =
    form;
  return JSON.stringify([
    name,
    netPrice,
    currency,
    vatRate,
    taxProfileId,
    validFrom,
    validTo,
  ]);
}

export function withPriceBaseline(form: PriceVersionForm): PriceVersionForm {
  return { ...form, baseline: priceVersionSignature(form) };
}

export function priceVersionDirty(form: PriceVersionForm): boolean {
  return (
    form.baseline !== undefined && priceVersionSignature(form) !== form.baseline
  );
}

export const BLANK_PRICE_VERSION_FORM: PriceVersionForm = {
  open: false,
  busy: false,
  error: "",
  kind: "agency-service",
  parentId: "",
  versionId: "",
  title: "",
  name: "",
  netPrice: "0",
  currency: "EUR",
  vatRate: "19",
  taxProfileId: "",
  validFrom: "",
  validTo: "",
};

export function pricePeriodState(
  validFrom: string,
  validTo?: string | null,
  today = todayInputDate(),
) {
  if (validFrom > today) return "future" as const;
  if (validTo && validTo < today) return "past" as const;
  return "current" as const;
}

export function sortPriceVersionsForDisplay<T extends PricePeriod>(
  versions: readonly T[],
  today = todayInputDate(),
) {
  const statePriority = { current: 0, future: 1, past: 2 } as const;
  return [...versions].sort((left, right) => {
    const leftState = pricePeriodState(left.valid_from, left.valid_to, today);
    const rightState = pricePeriodState(right.valid_from, right.valid_to, today);
    const stateDifference = statePriority[leftState] - statePriority[rightState];
    if (stateDifference !== 0) return stateDifference;
    if (leftState === "future") {
      return left.valid_from.localeCompare(right.valid_from);
    }
    return right.valid_from.localeCompare(left.valid_from);
  });
}

export function createBlankAgencyServiceForm(
  unitLabel: string,
): AgencyServiceFormState {
  return {
    ...blankAgencyServiceForm(unitLabel),
    validFrom: todayInputDate(),
  };
}

export const VAT_CATEGORIES = [
  "standard",
  "zero_rated",
  "exempt",
  "reverse_charge",
  "custom",
  "pass_through",
];

export const VAT_CATEGORY_LABEL_KEYS = {
  standard: "finance_catalog_vat_category_standard",
  zero_rated: "finance_catalog_vat_category_zero_rated",
  exempt: "finance_catalog_vat_category_exempt",
  reverse_charge: "finance_catalog_vat_category_reverse_charge",
  custom: "finance_catalog_vat_category_custom",
  pass_through: "finance_catalog_vat_category_pass_through",
} satisfies Partial<Record<string, TranslationKey>>;

export const VAT_SOURCE_LABEL_KEYS = {
  catalog: "finance_catalog_vat_source_catalog",
  tax_profile: "finance_catalog_vat_source_tax_profile",
  manual: "finance_catalog_vat_source_manual",
  legacy: "finance_catalog_vat_source_legacy",
} satisfies Partial<Record<string, TranslationKey>>;

export const createButtonClassName = "h-9 rounded-lg px-3.5";

export function vatCategoryLabel(
  value: string | null | undefined,
  t: Translations,
) {
  return formatEnumLabelFromKeys(value, VAT_CATEGORY_LABEL_KEYS, t);
}

export function vatSourceLabel(
  value: string | null | undefined,
  t: Translations,
) {
  return formatEnumLabelFromKeys(value, VAT_SOURCE_LABEL_KEYS, t);
}

export function taxProfileLabel(
  name: string | null | undefined,
  key: string | null | undefined,
  t: Translations,
  lang: Lang,
) {
  const seeded = seedTaxProfileText(key, name, "name", lang);
  if (seeded) return seeded;
  const trimmedName = name?.trim();
  if (trimmedName) return trimmedName;
  if (key?.trim()) return formatUnknownValue(key, t);
  return t.common_not_set;
}

export function numberValue(value: string | null | undefined) {
  const numeric = Number(value);
  return Number.isFinite(numeric) ? numeric : 0;
}

export function formatMoney(
  value: string | number | null | undefined,
  currency = "EUR",
) {
  const numeric = typeof value === "number" ? value : numberValue(value);
  return formatMoneyAmount(numeric, currency);
}

export function packageItemVatRate(
  item: ServicePackageItem,
  servicePackage: ServicePackage,
) {
  return (
    item.tax_profile_vat_rate ??
    item.agency_service_vat_rate ??
    servicePackage.tax_profile_vat_rate ??
    "0"
  );
}

export function taxProfileToForm(profile: TaxProfile): TaxProfileForm {
  return {
    profileKey: profile.profile_key,
    name: profile.name,
    description: profile.description ?? "",
    exemptionReason: profile.exemption_reason ?? "",
    exemptionReasonCode: profile.exemption_reason_code ?? "",
    vatRate: profile.vat_rate,
    vatCategory: profile.vat_category,
    isDefault: profile.is_default,
    isActive: profile.is_active,
    validFrom: profile.valid_from ?? "",
    validTo: profile.valid_to ?? "",
  };
}

export function packageItemToForm(
  item: ServicePackageItem,
  defaultUnitLabel: string,
): ServicePackageItemForm {
  return {
    formKey: item.id || nextPackageItemFormKey(),
    agencyServiceId: item.agency_service_id ?? "",
    agencyServicePriceVersionId: item.agency_service_price_version_id ?? "",
    pricingMode: item.agency_service_price_version_id
      ? "specific"
      : item.overage_unit_price_net != null
        ? "manual"
        : "automatic",
    description: item.description,
    serviceKey: item.service_key ?? "",
    includedQuantity: item.included_quantity,
    unitLabel: item.unit_label || defaultUnitLabel,
    overageUnitPriceNet: moneyInputText(item.overage_unit_price_net),
    taxProfileId: item.tax_profile_id ?? "",
    requiresPatientApproval: item.requires_patient_approval,
  };
}

export function packageToForm(
  item: ServicePackage,
  defaultUnitLabel: string,
): ServicePackageForm {
  return {
    id: item.id,
    packageKey: item.package_key,
    name: item.name,
    description: item.description ?? "",
    currency: item.currency || "EUR",
    basePriceNet: moneyInputText(item.base_price_net),
    taxProfileId: item.tax_profile_id ?? "",
    isActive: item.is_active,
    validFrom: item.valid_from ?? "",
    validTo: item.valid_to ?? "",
    items:
      item.items && item.items.length > 0
        ? item.items.map((packageItem) =>
            packageItemToForm(packageItem, defaultUnitLabel),
          )
        : [createBlankPackageItem(defaultUnitLabel)],
  };
}

export function packageItemPatchFromAgencyService(
  service: Pick<
    AgencyServiceItem,
    "id" | "description" | "service_key" | "service_name" | "unit_label" | "unit_price"
  >,
  defaultUnitLabel: string,
) {
  return {
    agencyServiceId: service.id,
    agencyServicePriceVersionId: "",
    pricingMode: "automatic" as const,
    description: service.description?.trim() || service.service_name,
    serviceKey: service.service_key,
    unitLabel: service.unit_label || defaultUnitLabel,
    overageUnitPriceNet: "",
  };
}

export function recommendedPackageItemPriceVersion(
  service: Pick<AgencyServiceItem, "price_versions"> | null | undefined,
  today = todayInputDate(),
  currency?: string,
) {
  return packageItemSelectablePriceVersions(service, currency, today).find(
    (version) =>
      pricePeriodState(version.valid_from, version.valid_to, today) === "current",
  );
}

export function packageItemSelectablePriceVersions(
  service: Pick<AgencyServiceItem, "price_versions"> | null | undefined,
  currency?: string,
  today = todayInputDate(),
) {
  const normalizedCurrency = currency?.trim().toUpperCase();
  return sortPriceVersionsForDisplay(service?.price_versions ?? [], today).filter(
    (version) =>
      !normalizedCurrency ||
      version.currency.trim().toUpperCase() === normalizedCurrency,
  );
}

export function createPackageItemFromAgencyService(
  service: Pick<
    AgencyServiceItem,
    "id" | "description" | "service_key" | "service_name" | "unit_label" | "unit_price"
  >,
  defaultUnitLabel: string,
): ServicePackageItemForm {
  return {
    ...createBlankPackageItem(defaultUnitLabel),
    ...packageItemPatchFromAgencyService(service, defaultUnitLabel),
  };
}

export function agencyServiceGrossAmount(
  service: Pick<AgencyServiceItem, "unit_price" | "vat_rate">,
) {
  const net = numberValue(valueToInput(service.unit_price));
  const vatRate = numberValue(valueToInput(service.vat_rate));
  return moneyLineAmounts(1, net, vatRate).gross;
}

export function agencyServicePackageUsagesByServiceId(
  servicePackages: ServicePackage[],
) {
  const usages = new Map<string, AgencyServicePackageUsage[]>();
  const seenPackageLinks = new Set<string>();

  for (const servicePackage of servicePackages) {
    for (const item of servicePackage.items ?? []) {
      const serviceId = item.agency_service_id?.trim();
      if (!serviceId) continue;

      const linkKey = `${servicePackage.id}:${serviceId}`;
      if (seenPackageLinks.has(linkKey)) continue;
      seenPackageLinks.add(linkKey);

      const current = usages.get(serviceId) ?? [];
      current.push({
        id: servicePackage.id,
        packageKey: servicePackage.package_key,
        name: servicePackage.name,
        isActive: servicePackage.is_active,
      });
      usages.set(serviceId, current);
    }
  }

  for (const [serviceId, items] of usages.entries()) {
    usages.set(
      serviceId,
      [...items].sort((left, right) => {
        if (left.isActive !== right.isActive) return left.isActive ? -1 : 1;
        return left.name.localeCompare(right.name, "de");
      }),
    );
  }

  return usages;
}

export function decimalPayload(value: string, fallback = 0) {
  const parsed = Number(value.replace(",", "."));
  return Number.isFinite(parsed) ? parsed : fallback;
}

export function decimalInputIsValid(value: string) {
  return Number.isFinite(Number(value.replace(",", ".")));
}

export function moneyPayload(value: string, fallback = 0) {
  if (!value.trim()) return fallback;
  const parsed = parseMoneyInput(value);
  return Number.isFinite(parsed) ? parsed : fallback;
}

export function moneyInputIsValid(value: string) {
  return !value.trim() || Number.isFinite(parseMoneyInput(value));
}

export function agencyServiceSystemAssignmentValue(
  serviceKey: string | null | undefined,
): SystemAgencyServiceAssignment {
  const normalized = (serviceKey ?? "").trim().toLowerCase();
  if (
    normalized === "interpreter_hours" ||
    normalized === "treatment_organization"
  ) {
    return normalized;
  }
  return "";
}

export function applyAgencyServiceSystemAssignment(
  initialKey: string | null | undefined,
  nextAssignment: SystemAgencyServiceAssignment,
): string {
  if (nextAssignment) return nextAssignment;
  const trimmedInitial = (initialKey ?? "").trim();
  if (
    trimmedInitial &&
    agencyServiceSystemAssignmentValue(trimmedInitial) === ""
  ) {
    return trimmedInitial;
  }
  return "";
}

export function agencyServiceKeyPayload(
  formServiceKey: string,
  initialServiceKey?: string | null,
): string | undefined {
  const trimmed = formServiceKey.trim();
  if (initialServiceKey == null) {
    return trimmed || undefined;
  }
  if (trimmed === initialServiceKey.trim()) {
    return undefined;
  }
  return trimmed;
}

export function localizeAgencyServiceSaveError(
  error: unknown,
  lang: string,
  fallback: string,
): string {
  const de = lang === "de";
  const body =
    error && typeof error === "object" && "body" in error
      ? (error as { body?: { error?: string; code?: string; message?: string } })
          .body
      : undefined;
  const code =
    (error &&
    typeof error === "object" &&
    "code" in error &&
    typeof (error as { code?: unknown }).code === "string"
      ? (error as { code: string }).code
      : undefined) ??
    body?.error ??
    body?.code;
  const rawMessage = error instanceof Error ? error.message : body?.message ?? "";
  const status =
    error && typeof error === "object" && "status" in error
      ? Number((error as { status?: unknown }).status)
      : NaN;

  if (
    code === "agency_service_key_taken" ||
    (status === 409 && /service key|service_key/i.test(rawMessage)) ||
    /agency_service_catalog_service_key_key|Agency service key already exists/i.test(
      rawMessage,
    )
  ) {
    return de
      ? "Diese Systemzuordnung ist bereits einer anderen Leistung zugewiesen. Entfernen Sie die Zuordnung zuerst dort."
      : "Это системное назначение уже закреплено за другой услугой. Сначала снимите его там.";
  }
  if (code === "price_version_used_locked") {
    return de
      ? "Diese Preisversion wird bereits verwendet. Legen Sie stattdessen eine neue Preisversion an."
      : "Эта версия цены уже используется. Создайте новую версию цены вместо изменения текущей.";
  }
  return rawMessage || fallback;
}

export function validateAgencyServiceForm(
  form: Pick<
    AgencyServiceFormState,
    "serviceName" | "unitPrice" | "vatRate" | "validFrom"
  >,
  messages: AgencyServiceValidationMessages,
) {
  if (!form.serviceName.trim() || !form.validFrom) {
    return messages.required;
  }
  if (
    !form.unitPrice.trim() ||
    !moneyInputIsValid(form.unitPrice) ||
    moneyPayload(form.unitPrice) < 0
  ) {
    return messages.unitPrice;
  }
  if (form.vatRate.trim()) {
    const vatRate = decimalPayload(form.vatRate);
    if (!decimalInputIsValid(form.vatRate) || vatRate < 0 || vatRate > 100) {
      return messages.vatRate;
    }
  }
  return "";
}

export function taxProfileVatRateIsValid(rate: number) {
  return Number.isFinite(rate) && rate >= 0 && rate <= 100;
}

export function taxProfileErrorCode(error: unknown) {
  if (error && typeof error === "object" && "code" in error) {
    const code = (error as { code?: unknown }).code;
    if (typeof code === "string") return code;
  }
  return "";
}

export function dateLabel(value: string | null | undefined) {
  return value ? formatAppDate(value) || value : "";
}

export function pricePeriodLabel(
  from: string,
  to: string | null | undefined,
  openEnded: string,
) {
  return `${dateLabel(from)} — ${to ? dateLabel(to) : openEnded}`;
}

export function priceVersionNameLabel(
  name: string | null | undefined,
  currency = "EUR",
) {
  const trimmed = name?.trim() ?? "";
  const automatic = /^(\d{4}-\d{2}-\d{2}) · ([\d.,]+) ([A-Z]{3})$/u.exec(trimmed);
  if (automatic) {
    return `${dateLabel(automatic[1])} · ${formatMoneyAmount(Number(automatic[2].replace(",", ".")), automatic[3] || currency)}`;
  }
  return trimmed.replace(/\b(\d{4})-(\d{2})-(\d{2})\b/gu, "$3.$2.$1");
}
