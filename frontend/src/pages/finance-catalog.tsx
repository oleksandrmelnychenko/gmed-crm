import { SectionHeading } from "@/components/ui/section-heading";
import { hasFormChanges } from "@/lib/form-changes";
import { seedTaxProfileText } from "@/lib/tax-profile-labels";
import { ServiceDescriptionEditor } from "@/components/service-description-editor";
import { serviceDescriptionItems, serviceDescriptionText } from "@/lib/service-description";
import {
  useCallback,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
  type FormEvent,
  type KeyboardEvent,
  type PointerEvent,
  type SetStateAction,
} from "react";
import {
  Boxes,
  BriefcaseBusiness,
  CalendarDays,
  CalendarRange,
  FilePenLine,
  FileText,
  Fingerprint,
  ListChecks,
  ListTree,
  NotebookPen,
  Package,
  ReceiptEuro,
  ReceiptText,
  StickyNote,
  Tag,
  BadgeEuro,
  ChevronDown,
  ChevronUp,
  CornerDownRight,
  GripVertical,
  Pencil,
  Plus,
  Search,
  Trash2,
  X,
} from "lucide-react";

import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  DataTablePager,
  useDataTablePagination,
} from "@/components/data-table/data-table-pager";
import { DataTable } from "@/components/data-table/data-table";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import {
  AdminSheetScaffold,
  SheetActionsFooter,
  SheetFormFooter,
} from "@/components/admin-page-patterns";
import { Input } from "@/components/ui/input";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { ToolbarField } from "@/components/data-table/toolbar-field";
import {
  Banner,
  EmptyCell,
  Field,
  PageHeader,
  Section,
  inputClass,
  selectClass,
  textareaClass,
} from "@/components/ui-shell";
import { apiFetch, clearApiCache } from "@/lib/api";
import { priceVersionDisplayName } from "@/pages/orders/model/order-service-presentation";
import { appDateKey, formatAppDate } from "@/lib/app-time-zone";
import {
  agencyServiceDescriptionLabel,
  agencyServiceNameLabel,
  agencyServiceUnitCount,
  agencyServiceUnitLabel,
} from "@/lib/agency-service-labels";
import { useAuth } from "@/lib/auth";
import { hasCapability } from "@/lib/permissions";
import { ReadOnlyScope } from "@/components/read-only-scope";
import { IssuerTaxRegistrationBanner } from "@/components/issuer-tax-registration-banner";
import {
  formatEnumLabelFromKeys,
  formatUnknownValue,
  useLang,
  type TranslationKey,
} from "@/lib/i18n";
import {
  agencyServiceToForm,
  hasAgencyServiceFormChanges,
  blankAgencyServiceForm,
  toOptional,
  valueToInput,
} from "@/pages/contracts/model/contracts-model";
import type {
  AgencyServiceFormState,
  AgencyServiceItem,
  AgencyServicePriceVersion,
} from "@/pages/contracts/model/types";
import { reorderAgencyServices } from "@/pages/contracts/data/contracts-api";
import {
  findScrollParent,
  moveCatalogItemBy,
  moveCatalogItemTo,
  sameCatalogOrder,
  scrollTableWhileDragging,
} from "@/pages/finance-catalog-order";
import { cn } from "@/lib/utils";
import { formatMoneyAmount, moneyInputText, moneyLineAmounts, parseMoneyInput } from "@/lib/money";
import { MoneyInput } from "@/components/ui/money-input";
import { numberValidityProps } from "@/lib/number-validity";

/** A catalogue date as DD.MM.YYYY (owner rule), e.g. a price version period. */
function catalogDate(value: string | null | undefined) {
  return formatAppDate(value ?? "") || (value ?? "");
}

type TaxProfile = {
  id: string;
  profile_key: string;
  name: string;
  description?: string | null;
  /** German reason printed for lines without VAT (QA3 B S2-2). */
  exemption_reason?: string | null;
  /** Its VATEX code, e.g. VATEX-EU-132. */
  exemption_reason_code?: string | null;
  vat_rate: string;
  vat_category: string;
  is_default: boolean;
  is_active: boolean;
  valid_from: string;
  valid_to?: string | null;
  /** Records that name the profile; any use archives it instead of deleting. */
  usage_count?: number;
  /** Resolved by key on the server; never removed. */
  is_system?: boolean;
};

type CatalogTaxProfile = {
  catalog_id: string;
  service_key: string;
  service_name: string;
  vat_rate: string;
  /** The rate a new order line is billed with (price valid today, else `vat_rate`). */
  effective_vat_rate?: string | null;
  vat_source: string;
  tax_profile_id?: string | null;
  tax_profile_key?: string | null;
  tax_profile_name?: string | null;
  tax_profile_vat_rate?: string | null;
};

/** The rate the VAT mapping shows: the one the service is billed with now. */
export function catalogEffectiveVatRate(row: Pick<CatalogTaxProfile, "vat_rate" | "effective_vat_rate">) {
  return row.effective_vat_rate ?? row.vat_rate;
}

type AgencyServiceRemovalResult = {
  ok: boolean;
  action: "archived" | "deleted";
  usage_count: number;
};

type ServicePackage = {
  id: string;
  package_key: string;
  name: string;
  description?: string | null;
  currency: string;
  base_price_net: string;
  base_price_vat: string;
  base_price_gross: string;
  tax_profile_id?: string | null;
  tax_profile_key?: string | null;
  tax_profile_name?: string | null;
  tax_profile_vat_rate?: string | null;
  is_active: boolean;
  valid_from: string;
  valid_to?: string | null;
  price_versions?: ServicePackagePriceVersion[];
  items?: ServicePackageItem[];
  /** Patient assignments and cabinet requests; any use archives it instead of deleting. */
  usage_count?: number;
};

type CatalogRemovalResult = {
  ok: boolean;
  action: "archived" | "deleted";
  usage_count: number;
};

/** Whether a tax profile may be removed: never the active default or a system profile. */
export function taxProfileRemovable(profile: Pick<TaxProfile, "is_default" | "is_active" | "is_system">) {
  return !profile.is_system && !(profile.is_default && profile.is_active);
}

/** Profiles offered in a VAT select: active ones, plus the one already chosen (archived profiles stay readable on old entries). */
export function selectableTaxProfiles<T extends Pick<TaxProfile, "id" | "is_active">>(
  profiles: T[],
  selectedId: string | null | undefined,
) {
  return profiles.filter((profile) => profile.is_active || profile.id === selectedId);
}

/**
 * The profile a new entry starts with: the given one only while it is active. An archived profile
 * is never preselected for new use (QA round 14: «Добавить цену» kept the package's archived one).
 */
export function activeTaxProfileId<T extends Pick<TaxProfile, "id" | "is_active">>(
  profiles: T[],
  id: string | null | undefined,
): string {
  return id && profiles.some((profile) => profile.id === id && profile.is_active) ? id : "";
}

type ServicePackagePriceVersion = {
  id: string;
  name?: string | null;
  base_price_net: string;
  base_price_vat: string;
  base_price_gross: string;
  currency: string;
  tax_profile_id?: string | null;
  tax_profile_key?: string | null;
  tax_profile_name?: string | null;
  tax_profile_vat_rate?: string | null;
  valid_from: string;
  valid_to?: string | null;
  created_at?: string | null;
};

type PriceVersionKind = "agency-service" | "service-package";

type PriceVersionForm = {
  open: boolean;
  busy: boolean;
  error: string;
  kind: PriceVersionKind;
  parentId: string;
  versionId: string;
  title: string;
  name: string;
  netPrice: string;
  currency: string;
  vatRate: string;
  taxProfileId: string;
  validFrom: string;
  validTo: string;
  /** The editable values when the dialog opened: «Отмена» asks only after a real change (QA round 14). */
  baseline?: string;
};

type ServicePackageItem = {
  id: string;
  agency_service_id?: string | null;
  agency_service_price_version_id?: string | null;
  agency_service_name?: string | null;
  agency_service_unit_price?: string | null;
  agency_service_currency?: string | null;
  agency_service_vat_rate?: string | null;
  service_key?: string | null;
  description: string;
  included_quantity: string;
  unit_label: string;
  overage_unit_price_net?: string | null;
  tax_profile_id?: string | null;
  tax_profile_key?: string | null;
  tax_profile_name?: string | null;
  tax_profile_vat_rate?: string | null;
  requires_patient_approval: boolean;
  sort_order: number;
};

export type PackageItemPricingMode = "automatic" | "specific" | "manual";

type TaxProfileForm = {
  profileKey: string;
  name: string;
  description: string;
  exemptionReason: string;
  exemptionReasonCode: string;
  vatRate: string;
  vatCategory: string;
  isDefault: boolean;
  isActive: boolean;
  validFrom: string;
  validTo: string;
};

const BLANK_TAX_PROFILE_FORM: TaxProfileForm = {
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

type ServicePackageItemForm = {
  formKey: string;
  agencyServiceId: string;
  agencyServicePriceVersionId: string;
  pricingMode: PackageItemPricingMode;
  description: string;
  serviceKey: string;
  includedQuantity: string;
  unitLabel: string;
  overageUnitPriceNet: string;
  taxProfileId: string;
  requiresPatientApproval: boolean;
};

type ServicePackageForm = {
  id: string;
  packageKey: string;
  name: string;
  description: string;
  currency: string;
  basePriceNet: string;
  taxProfileId: string;
  isActive: boolean;
  validFrom: string;
  validTo: string;
  items: ServicePackageItemForm[];
};

let packageItemFormKeySeed = 0;

function nextPackageItemFormKey() {
  packageItemFormKeySeed += 1;
  return `package-item-form-${packageItemFormKeySeed}`;
}

const BLANK_PACKAGE_ITEM_FORM: ServicePackageItemForm = {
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

const BLANK_PACKAGE_FORM: ServicePackageForm = {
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

function createBlankPackageItem(unitLabel: string): ServicePackageItemForm {
  return { ...BLANK_PACKAGE_ITEM_FORM, formKey: nextPackageItemFormKey(), unitLabel };
}

function createBlankPackageForm(unitLabel: string): ServicePackageForm {
  return { ...BLANK_PACKAGE_FORM, items: [createBlankPackageItem(unitLabel)] };
}

function todayInputDate() {
  return appDateKey();
}

/** The values a person edits in the price dialog; busy state and errors are no change. */
function priceVersionSignature(form: PriceVersionForm): string {
  const { name, netPrice, currency, vatRate, taxProfileId, validFrom, validTo } = form;
  return JSON.stringify([name, netPrice, currency, vatRate, taxProfileId, validFrom, validTo]);
}

/** The opened price dialog with its starting values (see [`priceVersionDirty`]). */
function withPriceBaseline(form: PriceVersionForm): PriceVersionForm {
  return { ...form, baseline: priceVersionSignature(form) };
}

/** Whether the person changed the price dialog since it opened (QA round 14: not after a 409 alone). */
export function priceVersionDirty(form: PriceVersionForm): boolean {
  return form.baseline !== undefined && priceVersionSignature(form) !== form.baseline;
}

const BLANK_PRICE_VERSION_FORM: PriceVersionForm = {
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

type PricePeriod = {
  valid_from: string;
  valid_to?: string | null;
};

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
    if (leftState === "future") return left.valid_from.localeCompare(right.valid_from);
    return right.valid_from.localeCompare(left.valid_from);
  });
}

function createBlankAgencyServiceForm(unitLabel: string): AgencyServiceFormState {
  return {
    ...blankAgencyServiceForm(unitLabel),
    validFrom: todayInputDate(),
  };
}

const VAT_CATEGORIES = [
  "standard",
  "zero_rated",
  "exempt",
  "reverse_charge",
  "custom",
  "pass_through",
];

const VAT_CATEGORY_LABEL_KEYS = {
  standard: "finance_catalog_vat_category_standard",
  zero_rated: "finance_catalog_vat_category_zero_rated",
  exempt: "finance_catalog_vat_category_exempt",
  reverse_charge: "finance_catalog_vat_category_reverse_charge",
  custom: "finance_catalog_vat_category_custom",
  pass_through: "finance_catalog_vat_category_pass_through",
} satisfies Partial<Record<string, TranslationKey>>;

const VAT_SOURCE_LABEL_KEYS = {
  catalog: "finance_catalog_vat_source_catalog",
  tax_profile: "finance_catalog_vat_source_tax_profile",
  manual: "finance_catalog_vat_source_manual",
  legacy: "finance_catalog_vat_source_legacy",
} satisfies Partial<Record<string, TranslationKey>>;

const createButtonClassName =
  "h-9 rounded-lg px-3.5";

function numberValue(value: string | null | undefined) {
  const numeric = Number(value);
  return Number.isFinite(numeric) ? numeric : 0;
}

function formatMoney(value: string | number | null | undefined, currency = "EUR") {
  const numeric = typeof value === "number" ? value : numberValue(value);
  return formatMoneyAmount(numeric, currency);
}

export function packageItemVatRate(item: ServicePackageItem, servicePackage: ServicePackage) {
  return (
    item.tax_profile_vat_rate ??
    item.agency_service_vat_rate ??
    servicePackage.tax_profile_vat_rate ??
    "0"
  );
}

function taxProfileToForm(profile: TaxProfile): TaxProfileForm {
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

function packageItemToForm(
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

function packageToForm(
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
    // An empty override means that billing resolves the catalog price version
    // for the actual consumption date. A value entered by an operator remains
    // an explicit package-specific overage price.
    overageUnitPriceNet: "",
  };
}

export function recommendedPackageItemPriceVersion(
  service: Pick<AgencyServiceItem, "price_versions"> | null | undefined,
  today = todayInputDate(),
  currency?: string,
) {
  return packageItemSelectablePriceVersions(service, currency, today).find(
    (version) => pricePeriodState(version.valid_from, version.valid_to, today) === "current",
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
      !normalizedCurrency || version.currency.trim().toUpperCase() === normalizedCurrency,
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

export type AgencyServicePackageUsage = {
  id: string;
  packageKey: string;
  name: string;
  isActive: boolean;
};

export function agencyServiceGrossAmount(
  service: Pick<AgencyServiceItem, "unit_price" | "vat_rate">,
) {
  const net = numberValue(valueToInput(service.unit_price));
  const vatRate = numberValue(valueToInput(service.vat_rate));
  return moneyLineAmounts(1, net, vatRate).gross;
}

export function agencyServicePackageUsagesByServiceId(servicePackages: ServicePackage[]) {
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

function decimalPayload(value: string, fallback = 0) {
  const parsed = Number(value.replace(",", "."));
  return Number.isFinite(parsed) ? parsed : fallback;
}

function decimalInputIsValid(value: string) {
  return Number.isFinite(Number(value.replace(",", ".")));
}

// Prices are typed in the German money format like every money field
// (owner 2026-11-11): "1.234,56", "1234,56" or "1234.56". Rates and
// quantities stay plain decimals (above).
function moneyPayload(value: string, fallback = 0) {
  if (!value.trim()) return fallback;
  const parsed = parseMoneyInput(value);
  return Number.isFinite(parsed) ? parsed : fallback;
}

function moneyInputIsValid(value: string) {
  return !value.trim() || Number.isFinite(parseMoneyInput(value));
}

type AgencyServiceValidationMessages = {
  required: string;
  unitPrice: string;
  vatRate: string;
};

export const SYSTEM_AGENCY_SERVICE_KEYS = [
  "interpreter_hours",
  "treatment_organization",
] as const;

export type SystemAgencyServiceAssignment = "" | (typeof SYSTEM_AGENCY_SERVICE_KEYS)[number];

/** Maps a stored `service_key` to the system assignment select option. */
export function agencyServiceSystemAssignmentValue(
  serviceKey: string | null | undefined,
): SystemAgencyServiceAssignment {
  const normalized = (serviceKey ?? "").trim().toLowerCase();
  if (normalized === "interpreter_hours" || normalized === "treatment_organization") {
    return normalized;
  }
  return "";
}

/**
 * Updates `serviceKey` from the «Системное назначение» select while preserving
 * an existing custom `service_key` when the user stays on or returns to the
 * standard/custom option.
 */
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

/**
 * Value sent as `service_key` on create/update:
 * - `undefined` keeps an unchanged key on edit or generates a slug on create;
 * - `""` tells the update endpoint to unbind a system key to a generated slug;
 * - a system key string binds that key (validated + uniqueness-checked).
 */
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

/** Localizes known agency-service save errors (duplicate system key, locked price version). */
export function localizeAgencyServiceSaveError(
  error: unknown,
  lang: string,
  fallback: string,
): string {
  const de = lang === "de";
  const body =
    error && typeof error === "object" && "body" in error
      ? (error as { body?: { error?: string; code?: string; message?: string } }).body
      : undefined;
  const code =
    (error && typeof error === "object" && "code" in error && typeof (error as { code?: unknown }).code === "string"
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
    /agency_service_catalog_service_key_key|Agency service key already exists/i.test(rawMessage)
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

type FinanceCatalogState = {
  taxProfiles: TaxProfile[];
  catalogRows: CatalogTaxProfile[];
  agencyServices: AgencyServiceItem[];
  servicePackages: ServicePackage[];
  loading: boolean;
  error: string;
  createOpen: boolean;
  createBusy: boolean;
  createError: string;
  form: TaxProfileForm;
  editingTaxProfileId: string;
  taxEditBusy: boolean;
  taxEditError: string;
  taxEditForm: TaxProfileForm;
  packageFormOpen: boolean;
  packageBusy: boolean;
  packageError: string;
  packageForm: ServicePackageForm;
  agencyServiceFormOpen: boolean;
  agencyServiceBusy: boolean;
  agencyServiceError: string;
  agencyServiceForm: AgencyServiceFormState;
};

type FinanceCatalogPatch =
  | Partial<FinanceCatalogState>
  | ((current: FinanceCatalogState) => Partial<FinanceCatalogState>);

function financeCatalogReducer(
  current: FinanceCatalogState,
  patch: FinanceCatalogPatch,
): FinanceCatalogState {
  return {
    ...current,
    ...(typeof patch === "function" ? patch(current) : patch),
  };
}

function resolveFinanceCatalogStateAction<T>(
  action: SetStateAction<T>,
  current: T,
): T {
  return typeof action === "function"
    ? (action as (value: T) => T)(current)
    : action;
}

function createFinanceCatalogFieldPatch<K extends keyof FinanceCatalogState>(
  field: K,
  nextValue: SetStateAction<FinanceCatalogState[K]>,
): FinanceCatalogPatch {
  return (current) => ({
    [field]: resolveFinanceCatalogStateAction(nextValue, current[field]),
  } as Partial<FinanceCatalogState>);
}

// Seeded tax profiles in the UI language; shared with the invoice card.
export { seedTaxProfileText };

/** A tax profile's VAT rate: 0 to 100 % (the server refuses anything else). */
export function taxProfileVatRateIsValid(rate: number) {
  return Number.isFinite(rate) && rate >= 0 && rate <= 100;
}

function taxProfileErrorCode(error: unknown) {
  if (error && typeof error === "object" && "code" in error) {
    const code = (error as { code?: unknown }).code;
    if (typeof code === "string") return code;
  }
  return "";
}

/** "2026-04-14" → "14.04.2026"; other text unchanged. */
function dateLabel(value: string | null | undefined) {
  return value ? formatAppDate(value) || value : "";
}

/** "14.04.2026 — 31.12.2026" or "14.04.2026 — <open ended>". */
function pricePeriodLabel(from: string, to: string | null | undefined, openEnded: string) {
  return `${dateLabel(from)} — ${to ? dateLabel(to) : openEnded}`;
}

/**
 * Name of a price version: the automatic "YYYY-MM-DD · 240 EUR" name the
 * migration gave old versions is written "14.04.2026 · 240,00 €"; ISO dates in
 * other names become DD.MM.YYYY (owner rule).
 */
export function priceVersionNameLabel(name: string | null | undefined, currency = "EUR") {
  const trimmed = name?.trim() ?? "";
  const automatic = /^(\d{4}-\d{2}-\d{2}) · ([\d.,]+) ([A-Z]{3})$/u.exec(trimmed);
  if (automatic) {
    return `${dateLabel(automatic[1])} · ${formatMoneyAmount(Number(automatic[2].replace(",", ".")), automatic[3] || currency)}`;
  }
  return trimmed.replace(/\b(\d{4})-(\d{2})-(\d{2})\b/gu, "$3.$2.$1");
}

function useFinanceCatalogPageContent() {
  const { user } = useAuth();
  const { t, lang } = useLang();
  const vatCategoryLabel = (value: string | null | undefined) =>
    formatEnumLabelFromKeys(value, VAT_CATEGORY_LABEL_KEYS, t);
  const vatSourceLabel = (value: string | null | undefined) =>
    formatEnumLabelFromKeys(value, VAT_SOURCE_LABEL_KEYS, t);
  const taxProfileLabel = (
    name: string | null | undefined,
    key: string | null | undefined,
  ) => {
    const seeded = seedTaxProfileText(key, name, "name", lang);
    if (seeded) return seeded;
    const trimmedName = name?.trim();
    if (trimmedName) return trimmedName;
    if (key?.trim()) return formatUnknownValue(key, t);
    return t.common_not_set;
  };
  const blankPackageItem = useCallback(
    () => createBlankPackageItem(t.finance_catalog_unit_default),
    [t.finance_catalog_unit_default],
  );
  const blankPackageForm = useCallback(
    () => createBlankPackageForm(t.finance_catalog_unit_default),
    [t.finance_catalog_unit_default],
  );
  const canManageTaxProfiles = hasCapability(user, "company_finance.edit");

  const [financeCatalogState, dispatchFinanceCatalogState] = useReducer(
    financeCatalogReducer,
    undefined,
    (): FinanceCatalogState => ({
      taxProfiles: [],
      catalogRows: [],
      agencyServices: [],
      servicePackages: [],
      loading: true,
      error: "",
      createOpen: false,
      createBusy: false,
      createError: "",
      form: BLANK_TAX_PROFILE_FORM,
      editingTaxProfileId: "",
      taxEditBusy: false,
      taxEditError: "",
      taxEditForm: BLANK_TAX_PROFILE_FORM,
      packageFormOpen: false,
      packageBusy: false,
      packageError: "",
      packageForm: createBlankPackageForm(t.finance_catalog_unit_default),
      agencyServiceFormOpen: false,
      agencyServiceBusy: false,
      agencyServiceError: "",
      agencyServiceForm: createBlankAgencyServiceForm(t.finance_catalog_unit_default),
    }),
  );
  const {
    agencyServiceBusy,
    agencyServiceError,
    agencyServiceForm,
    agencyServiceFormOpen,
    agencyServices,
    catalogRows,
    createBusy,
    createError,
    createOpen,
    editingTaxProfileId,
    error,
    form,
    loading,
    packageBusy,
    packageError,
    packageForm,
    packageFormOpen,
    servicePackages,
    taxEditBusy,
    taxEditError,
    taxEditForm,
    taxProfiles,
  } = financeCatalogState;
  const setFinanceCatalogField = <K extends keyof FinanceCatalogState>(
    field: K,
    nextValue: SetStateAction<FinanceCatalogState[K]>,
  ) =>
    dispatchFinanceCatalogState(
      createFinanceCatalogFieldPatch(field, nextValue),
    );
  const setTaxProfiles = (nextValue: SetStateAction<TaxProfile[]>) =>
    setFinanceCatalogField("taxProfiles", nextValue);
  const setCatalogRows = (nextValue: SetStateAction<CatalogTaxProfile[]>) =>
    setFinanceCatalogField("catalogRows", nextValue);
  const setAgencyServices = (nextValue: SetStateAction<AgencyServiceItem[]>) =>
    setFinanceCatalogField("agencyServices", nextValue);
  const setServicePackages = (nextValue: SetStateAction<ServicePackage[]>) =>
    setFinanceCatalogField("servicePackages", nextValue);
  const setLoading = (nextValue: SetStateAction<boolean>) =>
    setFinanceCatalogField("loading", nextValue);
  const setError = (nextValue: SetStateAction<string>) =>
    setFinanceCatalogField("error", nextValue);
  const setCreateOpen = (nextValue: SetStateAction<boolean>) =>
    setFinanceCatalogField("createOpen", nextValue);
  const setCreateBusy = (nextValue: SetStateAction<boolean>) =>
    setFinanceCatalogField("createBusy", nextValue);
  const setCreateError = (nextValue: SetStateAction<string>) =>
    setFinanceCatalogField("createError", nextValue);
  const setForm = (nextValue: SetStateAction<TaxProfileForm>) =>
    setFinanceCatalogField("form", nextValue);
  const setEditingTaxProfileId = (nextValue: SetStateAction<string>) =>
    setFinanceCatalogField("editingTaxProfileId", nextValue);
  const setTaxEditBusy = (nextValue: SetStateAction<boolean>) =>
    setFinanceCatalogField("taxEditBusy", nextValue);
  const setTaxEditError = (nextValue: SetStateAction<string>) =>
    setFinanceCatalogField("taxEditError", nextValue);
  const setTaxEditForm = (nextValue: SetStateAction<TaxProfileForm>) =>
    setFinanceCatalogField("taxEditForm", nextValue);
  const setPackageFormOpen = (nextValue: SetStateAction<boolean>) =>
    setFinanceCatalogField("packageFormOpen", nextValue);
  const setPackageBusy = (nextValue: SetStateAction<boolean>) =>
    setFinanceCatalogField("packageBusy", nextValue);
  const setPackageError = (nextValue: SetStateAction<string>) =>
    setFinanceCatalogField("packageError", nextValue);
  const setPackageForm = (nextValue: SetStateAction<ServicePackageForm>) =>
    setFinanceCatalogField("packageForm", nextValue);
  const setAgencyServiceFormOpen = (nextValue: SetStateAction<boolean>) =>
    setFinanceCatalogField("agencyServiceFormOpen", nextValue);
  const setAgencyServiceBusy = (nextValue: SetStateAction<boolean>) =>
    setFinanceCatalogField("agencyServiceBusy", nextValue);
  const setAgencyServiceError = (nextValue: SetStateAction<string>) =>
    setFinanceCatalogField("agencyServiceError", nextValue);
  const setAgencyServiceForm = (nextValue: SetStateAction<AgencyServiceFormState>) =>
    setFinanceCatalogField("agencyServiceForm", nextValue);

  const agencyServicePackageUsages = useMemo(
    () => agencyServicePackageUsagesByServiceId(servicePackages),
    [servicePackages],
  );
  const [catalogSearch, setCatalogSearch] = useState("");
  const [priceVersionForm, setPriceVersionForm] = useState<PriceVersionForm>(
    BLANK_PRICE_VERSION_FORM,
  );
  const [priceDeleteConfirmOpen, setPriceDeleteConfirmOpen] = useState(false);
  const [agencyServiceDeleteConfirmOpen, setAgencyServiceDeleteConfirmOpen] =
    useState(false);
  const [taxProfileRemoveConfirmOpen, setTaxProfileRemoveConfirmOpen] = useState(false);
  const [packageRemoveConfirmOpen, setPackageRemoveConfirmOpen] = useState(false);
  const filteredAgencyServices = useMemo(() => {
    const query = catalogSearch.trim().toLowerCase();
    if (!query) return agencyServices;
    return agencyServices.filter((item) =>
      [
        agencyServiceNameLabel(item.service_key, item.service_name, t),
        item.service_key,
        item.description ? agencyServiceDescriptionLabel(item.service_key, item.description, t) : "",
        (agencyServicePackageUsages.get(item.id) ?? []).map((usage) => usage.name).join(" "),
      ]
        .join(" ")
        .toLowerCase()
        .includes(query),
    );
  }, [agencyServicePackageUsages, agencyServices, catalogSearch, t]);
  const agencyServicesPagination = useDataTablePagination(
    filteredAgencyServices,
    catalogSearch,
  );
  // Manual order of the catalog (owner 2026-11-18): only in the unsorted,
  // unfiltered default view, saved at once, rolled back when the save fails.
  const [catalogViewState, setCatalogViewState] = useState({ sorted: false, filtered: false });
  const handleCatalogViewStateChange = useCallback(
    (next: { sorted: boolean; filtered: boolean }) =>
      setCatalogViewState((current) =>
        current.sorted === next.sorted && current.filtered === next.filtered ? current : next,
      ),
    [],
  );
  const [draggingServiceId, setDraggingServiceId] = useState<string | null>(null);
  const catalogReorderEnabled =
    canManageTaxProfiles &&
    !loading &&
    !catalogSearch.trim() &&
    !catalogViewState.sorted &&
    !catalogViewState.filtered;
  const catalogDragRef = useRef<{
    id: string;
    pointerId: number;
    origin: AgencyServiceItem[];
    list: AgencyServiceItem[];
    scroller: HTMLElement | null;
    stop: () => void;
  } | null>(null);
  useEffect(() => () => catalogDragRef.current?.stop(), []);
  const catalogOrderSaveRef = useRef<Promise<void>>(Promise.resolve());
  const saveCatalogOrder = (next: AgencyServiceItem[], previous: AgencyServiceItem[]) => {
    if (sameCatalogOrder(next, previous)) return;
    setAgencyServices(next);
    const serviceIds = next.map((item) => item.id);
    catalogOrderSaveRef.current = catalogOrderSaveRef.current.then(() =>
      reorderAgencyServices(serviceIds).then(
        () => undefined,
        async () => {
          setError(t.finance_catalog_reorder_error);
          // A later move may already be queued: show what the server holds.
          try {
            setAgencyServices(
              await apiFetch<AgencyServiceItem[]>("/agency-services", { forceFresh: true }),
            );
          } catch {
            setAgencyServices(previous);
          }
        },
      ),
    );
  };
  const catalogOrderHandlers = {
    pointerDown(event: PointerEvent<HTMLButtonElement>, serviceId: string) {
      event.stopPropagation();
      if (!catalogReorderEnabled || event.button !== 0 || catalogDragRef.current) return;
      event.preventDefault();
      // The moved row re-mounts and a row scrolled out of the virtual window
      // unmounts: the drag listens on the window, not on the handle.
      const onMove = (moveEvent: globalThis.PointerEvent) =>
        catalogOrderHandlersRef.current.dragMove(moveEvent);
      const onEnd = (endEvent: globalThis.PointerEvent) =>
        catalogOrderHandlersRef.current.dragEnd(endEvent, endEvent.type === "pointercancel");
      window.addEventListener("pointermove", onMove);
      window.addEventListener("pointerup", onEnd);
      window.addEventListener("pointercancel", onEnd);
      catalogDragRef.current = {
        id: serviceId,
        pointerId: event.pointerId,
        origin: agencyServices,
        list: agencyServices,
        scroller: findScrollParent(event.currentTarget),
        stop: () => {
          window.removeEventListener("pointermove", onMove);
          window.removeEventListener("pointerup", onEnd);
          window.removeEventListener("pointercancel", onEnd);
        },
      };
      setDraggingServiceId(serviceId);
    },
    dragMove(event: globalThis.PointerEvent) {
      const drag = catalogDragRef.current;
      if (!drag || drag.pointerId !== event.pointerId) return;
      event.preventDefault();
      scrollTableWhileDragging(drag.scroller, event.clientY);
      const hit = document.elementFromPoint(event.clientX, event.clientY);
      const targetId = hit
        ?.closest('[role="row"], article')
        ?.querySelector<HTMLElement>("[data-agency-service-order]")
        ?.dataset.agencyServiceOrder;
      if (!targetId || targetId === drag.id) return;
      const next = moveCatalogItemTo(drag.list, drag.id, targetId);
      if (sameCatalogOrder(next, drag.list)) return;
      drag.list = next;
      setAgencyServices(next);
    },
    dragEnd(event: globalThis.PointerEvent, cancelled: boolean) {
      const drag = catalogDragRef.current;
      if (!drag || drag.pointerId !== event.pointerId) return;
      drag.stop();
      catalogDragRef.current = null;
      // The release over the moved row must not open its edit sheet.
      const swallowClick = (clickEvent: MouseEvent) => {
        clickEvent.stopPropagation();
        clickEvent.preventDefault();
      };
      window.addEventListener("click", swallowClick, { capture: true, once: true });
      window.setTimeout(() => window.removeEventListener("click", swallowClick, { capture: true }), 0);
      setDraggingServiceId(null);
      if (cancelled) {
        setAgencyServices(drag.origin);
        return;
      }
      saveCatalogOrder(drag.list, drag.origin);
    },
    moveBy(serviceId: string, delta: -1 | 1) {
      if (!catalogReorderEnabled || catalogDragRef.current) return;
      saveCatalogOrder(moveCatalogItemBy(agencyServices, serviceId, delta), agencyServices);
    },
    keyDown(event: KeyboardEvent<HTMLButtonElement>, serviceId: string) {
      // The row opens the edit sheet on Enter/Space; the handle never does.
      event.stopPropagation();
      if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
      event.preventDefault();
      if (!catalogReorderEnabled || catalogDragRef.current) return;
      saveCatalogOrder(
        moveCatalogItemBy(agencyServices, serviceId, event.key === "ArrowUp" ? -1 : 1),
        agencyServices,
      );
      requestAnimationFrame(() =>
        document
          .querySelector<HTMLElement>(`[data-agency-service-order="${serviceId}"]`)
          ?.focus(),
      );
    },
  };
  const catalogOrderHandlersRef = useRef(catalogOrderHandlers);
  useEffect(() => {
    catalogOrderHandlersRef.current = catalogOrderHandlers;
  });
  const [initialAgencyForm, setInitialAgencyForm] = useState<AgencyServiceFormState | null>(null);
  const [initialPackageForm, setInitialPackageForm] = useState<ServicePackageForm | null>(null);
  const [initialTaxForm, setInitialTaxForm] = useState<TaxProfileForm | null>(null);
  const agencyFormDirty = initialAgencyForm !== null && hasAgencyServiceFormChanges(agencyServiceForm, initialAgencyForm);
  const packageFormDirty = initialPackageForm !== null && hasFormChanges(packageForm, initialPackageForm);
  const taxFormDirty = initialTaxForm !== null && hasFormChanges(taxEditForm, initialTaxForm);
  const selectedAgencyService = agencyServiceForm.id
    ? agencyServices.find((item) => item.id === agencyServiceForm.id) ?? null
    : null;
  const selectedServicePackage = packageForm.id
    ? servicePackages.find((item) => item.id === packageForm.id) ?? null
    : null;
  const selectedTaxProfile = editingTaxProfileId
    ? taxProfiles.find((item) => item.id === editingTaxProfileId) ?? null
    : null;
  const taxProfileUsed = (selectedTaxProfile?.usage_count ?? 0) > 0;
  const packageUsed = (selectedServicePackage?.usage_count ?? 0) > 0;
  const servicePackagesById = useMemo(
    () => new Map(servicePackages.map((item) => [item.id, item] as const)),
    [servicePackages],
  );
  const selectedAgencyServicePrices = useMemo<AgencyServicePriceVersion[]>(() => {
    if (!selectedAgencyService) return [];
    const versions = selectedAgencyService.price_versions ?? [];
    if (versions.length > 0) {
      return sortPriceVersionsForDisplay(versions);
    }
    return [
      {
        id: "",
        name: selectedAgencyService.service_name,
        unit_price: selectedAgencyService.unit_price,
        currency: selectedAgencyService.currency,
        vat_rate: selectedAgencyService.vat_rate,
        valid_from: selectedAgencyService.valid_from ?? todayInputDate(),
        valid_to: selectedAgencyService.valid_to,
        created_at: selectedAgencyService.created_at,
      },
    ];
  }, [selectedAgencyService]);
  const selectedAgencyServicePriceColumns = useMemo<
    ColumnDef<AgencyServicePriceVersion>[]
  >(
    () => [
      {
        id: "name",
        label: t.finance_catalog_price_name,
        accessor: (version) => version.name ?? "",
        width: 180,
        render: (version) => (
          <span className="truncate font-medium text-foreground">
            {priceVersionNameLabel(version.name, version.currency) || `${t.finance_catalog_price_current} · ${dateLabel(version.valid_from)}`}
          </span>
        ),
      },
      {
        id: "unit_price",
        label: t.revenue_agency_service_unit_price,
        accessor: (version) => Number(version.unit_price) || 0,
        align: "right",
        width: 130,
        render: (version) => (
          <span className="font-medium tabular-nums text-foreground">
            {formatMoney(version.unit_price as string | number, version.currency)}
          </span>
        ),
      },
      {
        id: "vat_rate",
        label: t.revenue_agency_service_vat_percent,
        accessor: (version) => Number(version.vat_rate) || 0,
        align: "right",
        width: 90,
        render: (version) => (
          <span className="tabular-nums text-foreground">{String(version.vat_rate).replace(".", ",")} %</span>
        ),
      },
      {
        id: "period",
        label: t.revenue_common_validity_period,
        accessor: (version) => version.valid_from,
        width: 230,
        render: (version) => (
          <span className="font-mono text-xs text-foreground">
            {pricePeriodLabel(version.valid_from, version.valid_to, t.finance_catalog_open_ended)}
          </span>
        ),
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (version) => pricePeriodState(version.valid_from, version.valid_to),
        width: 110,
        render: (version) => {
          const periodState = pricePeriodState(version.valid_from, version.valid_to);
          return (
            <Badge
              variant="outline"
              className={cn(
                "w-fit rounded-full",
                periodState === "current"
                  ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                  : periodState === "future"
                    ? "border-sky-200 bg-sky-50 text-sky-700"
                    : "border-violet-200 bg-violet-50 text-violet-700",
              )}
            >
              {periodState === "current"
                ? t.finance_catalog_price_current
                : periodState === "future"
                  ? t.finance_catalog_price_future
                  : t.finance_catalog_price_past}
            </Badge>
          );
        },
      },
    ],
    [t],
  );
  const selectedServicePackagePrices = useMemo<ServicePackagePriceVersion[]>(() => {
    if (!selectedServicePackage) return [];
    const versions = selectedServicePackage.price_versions ?? [];
    if (versions.length > 0) {
      return sortPriceVersionsForDisplay(versions);
    }
    return [
      {
        id: "",
        name: selectedServicePackage.name,
        base_price_net: selectedServicePackage.base_price_net,
        base_price_vat: selectedServicePackage.base_price_vat,
        base_price_gross: selectedServicePackage.base_price_gross,
        currency: selectedServicePackage.currency,
        tax_profile_id: selectedServicePackage.tax_profile_id,
        tax_profile_key: selectedServicePackage.tax_profile_key,
        tax_profile_name: selectedServicePackage.tax_profile_name,
        tax_profile_vat_rate: selectedServicePackage.tax_profile_vat_rate,
        valid_from: selectedServicePackage.valid_from ?? todayInputDate(),
        valid_to: selectedServicePackage.valid_to,
      },
    ];
  }, [selectedServicePackage]);
  const selectedServicePackagePriceColumns = useMemo<
    ColumnDef<ServicePackagePriceVersion>[]
  >(
    () => [
      {
        id: "name",
        label: t.finance_catalog_price_name,
        accessor: (version) => version.name ?? "",
        width: 180,
        render: (version) => (
          <span className="truncate font-medium text-foreground">
            {priceVersionNameLabel(version.name, version.currency) || `${t.finance_catalog_price_current} · ${dateLabel(version.valid_from)}`}
          </span>
        ),
      },
      {
        id: "net",
        label: t.finance_catalog_base_net_price,
        accessor: (version) => Number(version.base_price_net) || 0,
        align: "right",
        width: 120,
        render: (version) => (
          <span className="font-medium tabular-nums text-foreground">
            {formatMoney(version.base_price_net, version.currency)}
          </span>
        ),
      },
      {
        id: "vat",
        label: t.finance_catalog_vat_label,
        accessor: (version) => Number(version.base_price_vat) || 0,
        align: "right",
        width: 110,
        render: (version) => (
          <span className="tabular-nums text-foreground">
            {formatMoney(version.base_price_vat, version.currency)}
          </span>
        ),
      },
      {
        id: "gross",
        label: t.finance_catalog_package_total,
        accessor: (version) => Number(version.base_price_gross) || 0,
        align: "right",
        width: 120,
        render: (version) => (
          <span className="font-medium tabular-nums text-foreground">
            {formatMoney(version.base_price_gross, version.currency)}
          </span>
        ),
      },
      {
        id: "period",
        label: t.revenue_common_validity_period,
        accessor: (version) => version.valid_from,
        width: 220,
        render: (version) => (
          <span className="font-mono text-xs text-foreground">
            {pricePeriodLabel(version.valid_from, version.valid_to, t.finance_catalog_open_ended)}
          </span>
        ),
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (version) => pricePeriodState(version.valid_from, version.valid_to),
        width: 105,
        render: (version) => {
          const periodState = pricePeriodState(version.valid_from, version.valid_to);
          return (
            <Badge
              variant="outline"
              className={cn(
                "w-fit rounded-full",
                periodState === "current"
                  ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                  : periodState === "future"
                    ? "border-sky-200 bg-sky-50 text-sky-700"
                    : "border-violet-200 bg-violet-50 text-violet-700",
              )}
            >
              {periodState === "current"
                ? t.finance_catalog_price_current
                : periodState === "future"
                  ? t.finance_catalog_price_future
                  : t.finance_catalog_price_past}
            </Badge>
          );
        },
      },
    ],
    [t],
  );
  const vatMappingPagination = useDataTablePagination(
    catalogRows,
    "agency-service-vat-mapping",
  );
  const vatMappingColumns = useMemo<ColumnDef<CatalogTaxProfile>[]>(
    () => [
      {
        id: "service",
        label: t.finance_catalog_service,
        accessor: (row) => agencyServiceNameLabel(row.service_key, row.service_name, t),
        filterType: "text",
        sortable: true,
        searchable: true,
        required: true,
        width: 280,
        render: (row) => (
          <span className="truncate font-mono text-xs text-foreground">
            {agencyServiceNameLabel(row.service_key, row.service_name, t)}
          </span>
        ),
      },
      {
        id: "vat_rate",
        label: t.finance_catalog_vat_label,
        accessor: (row) => Number(catalogEffectiveVatRate(row)) || 0,
        filterType: "number",
        sortable: true,
        width: 110,
        render: (row) => {
          const effective = catalogEffectiveVatRate(row);
          const differs = Number(effective) !== Number(row.vat_rate);
          return (
            <span
              className="block text-right font-mono text-xs tabular-nums text-foreground"
              title={differs
                ? t.finance_catalog_vat_effective_hint.replace("{rate}", `${String(row.vat_rate).replace(".", ",")} %`)
                : undefined}
            >
              {String(effective).replace(".", ",")} %
            </span>
          );
        },
      },
      {
        id: "vat_source",
        label: t.finance_catalog_source,
        accessor: (row) => vatSourceLabel(row.vat_source),
        filterType: "enum",
        sortable: true,
        width: 160,
        render: (row) => (
          <Badge variant="outline" className="rounded-full font-mono text-[10px]">
            {vatSourceLabel(row.vat_source)}
          </Badge>
        ),
      },
      {
        id: "tax_profile",
        label: t.finance_catalog_tax_profile_prefix,
        accessor: (row) => taxProfileLabel(row.tax_profile_name, row.tax_profile_key),
        filterType: "text",
        sortable: true,
        searchable: true,
        width: 240,
        render: (row) => (
          <span className="truncate text-xs text-foreground">
            {taxProfileLabel(row.tax_profile_name, row.tax_profile_key)}
          </span>
        ),
      },
    ],
    [t, vatSourceLabel, taxProfileLabel],
  );
  const taxProfileColumns = useMemo<ColumnDef<TaxProfile>[]>(
    () => [
      {
        id: "name",
        label: t.finance_catalog_tax_profile_prefix,
        accessor: (profile) => taxProfileLabel(profile.name, profile.profile_key),
        filterType: "text",
        sortable: true,
        searchable: true,
        required: true,
        width: 260,
        render: (profile) => (
          <div className="flex min-w-0 items-center gap-1.5">
            <span className="truncate font-mono text-xs text-foreground">
              {taxProfileLabel(profile.name, profile.profile_key)}
            </span>
            {profile.is_default ? (
              <Badge
                variant="outline"
                className="shrink-0 rounded-full border-sky-200 bg-sky-50 text-sky-700"
              >
                {t.finance_catalog_default_badge}
              </Badge>
            ) : null}
          </div>
        ),
      },
      {
        id: "vat_rate",
        label: t.finance_catalog_vat_label,
        accessor: (profile) => Number(profile.vat_rate) || 0,
        filterType: "number",
        sortable: true,
        width: 100,
        render: (profile) => (
          <span className="tabular-nums text-foreground">{String(profile.vat_rate).replace(".", ",")} %</span>
        ),
      },
      {
        id: "category",
        label: t.finance_catalog_source,
        accessor: (profile) => vatCategoryLabel(profile.vat_category),
        filterType: "text",
        sortable: true,
        searchable: true,
        width: 220,
        render: (profile) => (
          <span className="truncate text-foreground">
            {vatCategoryLabel(profile.vat_category)}
          </span>
        ),
      },
      {
        id: "description",
        label: t.revenue_agency_service_description_label,
        accessor: (profile) =>
          seedTaxProfileText(profile.profile_key, profile.description, "description", lang)
          ?? profile.description
          ?? "",
        filterType: "text",
        searchable: true,
        width: 320,
        render: (profile) => {
          const description =
            seedTaxProfileText(profile.profile_key, profile.description, "description", lang)
            ?? profile.description;
          return (
            <span className="truncate text-foreground" title={description ?? undefined}>
              {description || "—"}
            </span>
          );
        },
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (profile) => (profile.is_active ? "active" : "inactive"),
        filterType: "enum",
        filterOptions: [
          { value: "active", label: t.common_active },
          { value: "inactive", label: t.finance_catalog_status_archived },
        ],
        sortable: true,
        width: 110,
        render: (profile) => (
          <Badge
            variant="outline"
            className={cn(
              "w-fit rounded-full",
              profile.is_active
                ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                : "border-slate-200 bg-slate-50 text-slate-600",
            )}
          >
            {profile.is_active ? t.common_active : t.finance_catalog_status_archived}
          </Badge>
        ),
      },
    ],
    [lang, t, taxProfileLabel, vatCategoryLabel],
  );

  type PackageTableRow = {
    rowId: string;
    kind: "package" | "price" | "item";
    name: string;
    itemCount: number;
    childCount: number;
    gross: number;
    net: number;
    vat: number;
    currency: string;
    isActive: boolean;
    description: string;
    pkg?: ServicePackage;
    priceVersion?: ServicePackagePriceVersion;
    quantityLabel?: string;
    quantity?: string;
  };
  const [expandedPackages, setExpandedPackages] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  const togglePackageExpanded = useCallback((packageId: string) => {
    setExpandedPackages((current) => {
      const next = new Set(current);
      if (next.has(packageId)) next.delete(packageId);
      else next.add(packageId);
      return next;
    });
  }, []);
  const packageTableRows = useMemo<PackageTableRow[]>(
    () =>
      servicePackages.map((pkg) => ({
        rowId: pkg.id,
        kind: "package",
        name: pkg.name,
        itemCount: pkg.items?.length ?? 0,
        childCount: (pkg.items?.length ?? 0) + (pkg.price_versions?.length ?? 0),
        gross: Number(pkg.base_price_gross) || 0,
        net: Number(pkg.base_price_net) || 0,
        vat: Number(pkg.base_price_vat) || 0,
        currency: pkg.currency,
        isActive: pkg.is_active,
        description: pkg.description ?? "",
        pkg,
      })),
    [servicePackages],
  );
  const expandPackageRow = useCallback(
    (row: PackageTableRow): PackageTableRow[] | null => {
      if (row.kind !== "package" || !row.pkg || !expandedPackages.has(row.rowId)) {
        return null;
      }
      const priceRows: PackageTableRow[] = sortPriceVersionsForDisplay(
        row.pkg.price_versions ?? [],
      ).map((price) => ({
        rowId: `${row.rowId}:price:${price.id}`,
        kind: "price" as const,
        name:
          priceVersionNameLabel(price.name, price.currency) ||
          t.finance_catalog_price_period
            .replace("{from}", dateLabel(price.valid_from))
            .replace("{to}", price.valid_to ? dateLabel(price.valid_to) : t.finance_catalog_open_ended),
        itemCount: 0,
        childCount: 0,
        gross: Number(price.base_price_gross) || 0,
        net: Number(price.base_price_net) || 0,
        vat: Number(price.base_price_vat) || 0,
        currency: price.currency,
        isActive: pricePeriodState(price.valid_from, price.valid_to) === "current",
        description: [
          t.finance_catalog_price_period
            .replace("{from}", dateLabel(price.valid_from))
            .replace("{to}", price.valid_to ? dateLabel(price.valid_to) : t.finance_catalog_open_ended),
          price.tax_profile_name
            ? seedTaxProfileText(price.tax_profile_key, price.tax_profile_name, "name", lang)
              ?? price.tax_profile_name
            : null,
        ]
          .filter(Boolean)
          .join(" · "),
        pkg: row.pkg,
        priceVersion: price,
      }));
      const itemRows: PackageTableRow[] = (row.pkg.items ?? []).map((item) => ({
        rowId: `${row.rowId}:item:${item.id}`,
        kind: "item" as const,
        name:
          item.agency_service_name ||
          agencyServiceNameLabel(item.service_key ?? "", item.agency_service_name ?? null, t) ||
          item.description,
        itemCount: 0,
        childCount: 0,
        gross: 0,
        net: Number(item.agency_service_unit_price) || 0,
        vat: 0,
        currency: item.agency_service_currency || row.currency,
        isActive: true,
        description: item.description,
        quantity: item.included_quantity,
        quantityLabel: agencyServiceUnitCount(item.included_quantity, item.unit_label, t, lang),
      }));
      return [...priceRows, ...itemRows];
    },
    [expandedPackages, lang, t],
  );
  const packageTableColumns = useMemo<ColumnDef<PackageTableRow>[]>(
    () => [
      {
        id: "name",
        label: t.finance_catalog_service,
        accessor: (row) => row.name,
        filterType: "text",
        sortable: true,
        searchable: true,
        required: true,
        width: 380,
        render: (row) =>
          row.kind !== "package" ? (
            <div
              className="flex min-w-0 items-center gap-1.5 pl-7"
              title={row.description || undefined}
            >
              <CornerDownRight className={cn(
                "size-3 shrink-0",
                row.kind === "price" ? "text-amber-600" : "text-foreground/60",
              )} />
              <span className="min-w-0">
                <span className="block truncate text-xs font-medium text-foreground">
                  {row.name}
                </span>
                {row.kind === "price" ? (
                  <span className="block truncate font-mono text-[10px] text-muted-foreground">
                    {row.description}
                  </span>
                ) : null}
              </span>
            </div>
          ) : (
            <span className="block truncate font-mono text-xs font-medium text-foreground">
              {row.name}
            </span>
          ),
      },
      {
        id: "prices",
        label: t.finance_catalog_prices_column,
        accessor: (row) => row.kind === "package" ? row.pkg?.price_versions?.length ?? 0 : null,
        filterType: "number",
        sortable: true,
        align: "left",
        width: 130,
        render: (row) => row.kind === "package" ? (
            <button
              type="button"
              className="flex min-h-8 w-fit items-center gap-1.5 rounded-md focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/30 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0"
              aria-expanded={expandedPackages.has(row.rowId)}
              disabled={row.childCount === 0}
              onClick={(event) => {
                event.stopPropagation();
                togglePackageExpanded(row.rowId);
              }}
            >
              <Badge
                variant="outline"
                className="h-5 shrink-0 rounded-full border-orange-200 bg-orange-50 px-2 py-0 text-[10px] font-semibold text-orange-700 tabular-nums"
              >
                {t.finance_catalog_price_versions_count.replace(
                  "{count}",
                  String(row.pkg?.price_versions?.length ?? 0),
                )}
              </Badge>
              {row.childCount > 0 ? (
                <ChevronDown
                  className={cn(
                    "size-3.5 shrink-0 text-muted-foreground transition-transform",
                    expandedPackages.has(row.rowId) && "rotate-180",
                  )}
                />
              ) : null}
            </button>
          ) : null,
      },
      {
        id: "items",
        label: t.finance_catalog_packages_column,
        accessor: (row) => (row.kind === "package" ? row.itemCount : Number(row.quantity) || 0),
        filterType: "number",
        sortable: true,
        width: 110,
        render: (row) =>
          row.kind === "item" ? (
            <span className="tabular-nums text-foreground">
              {row.quantityLabel}
            </span>
          ) : row.kind === "package" ? (
            <span className="tabular-nums text-foreground">{row.itemCount}</span>
          ) : null,
      },
      {
        id: "net",
        label: t.finance_catalog_net_label,
        accessor: (row) => row.net,
        filterType: "number",
        sortable: true,
        width: 130,
        render: (row) => (
          <span className={cn("tabular-nums", row.kind === "item" ? "text-muted-foreground" : "text-foreground")}>
            {row.net || row.kind === "price" ? formatMoney(String(row.net), row.currency) : "—"}
          </span>
        ),
      },
      {
        id: "vat",
        label: t.finance_catalog_vat_label,
        accessor: (row) => row.vat,
        filterType: "number",
        sortable: true,
        width: 120,
        render: (row) =>
          row.kind === "item" ? null : (
            <span className="tabular-nums text-foreground">
              {formatMoney(String(row.vat), row.currency)}
            </span>
          ),
      },
      {
        id: "gross",
        label: t.finance_catalog_package_total,
        accessor: (row) => row.gross,
        filterType: "number",
        sortable: true,
        width: 140,
        render: (row) =>
          row.kind === "item" ? null : (
            <span className="tabular-nums text-foreground">
              {formatMoney(String(row.gross), row.currency)}
            </span>
          ),
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (row) => (row.isActive ? "active" : "inactive"),
        filterType: "enum",
        filterOptions: [
          { value: "active", label: t.common_active },
          { value: "inactive", label: t.finance_catalog_status_archived },
        ],
        sortable: true,
        width: 110,
        render: (row) =>
          row.kind === "item" ? null : row.kind === "price" && row.priceVersion ? (
            <Badge
              variant="outline"
              className={cn(
                "w-fit rounded-full",
                pricePeriodState(row.priceVersion.valid_from, row.priceVersion.valid_to) === "current"
                  ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                  : pricePeriodState(row.priceVersion.valid_from, row.priceVersion.valid_to) === "future"
                    ? "border-sky-200 bg-sky-50 text-sky-700"
                    : "border-violet-200 bg-violet-50 text-violet-700",
              )}
            >
              {pricePeriodState(row.priceVersion.valid_from, row.priceVersion.valid_to) === "current"
                ? t.finance_catalog_price_current
                : pricePeriodState(row.priceVersion.valid_from, row.priceVersion.valid_to) === "future"
                  ? t.finance_catalog_price_future
                  : t.finance_catalog_price_past}
            </Badge>
          ) : (
            <Badge
              variant="outline"
              className={cn(
                "w-fit rounded-full",
                row.isActive
                  ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                  : "border-slate-200 bg-slate-50 text-slate-600",
              )}
            >
              {row.isActive ? t.common_active : t.finance_catalog_status_archived}
            </Badge>
          ),
      },
    ],
    [expandedPackages, t, togglePackageExpanded],
  );

  type AgencyServiceTableRow = {
    rowId: string;
    kind: "service" | "price";
    service: AgencyServiceItem;
    version?: AgencyServicePriceVersion;
  };
  const [expandedAgencyServices, setExpandedAgencyServices] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  const toggleAgencyServiceExpanded = useCallback((serviceId: string) => {
    setExpandedAgencyServices((current) => {
      const next = new Set(current);
      if (next.has(serviceId)) next.delete(serviceId);
      else next.add(serviceId);
      return next;
    });
  }, []);
  const agencyServiceTableRows = useMemo<AgencyServiceTableRow[]>(
    () =>
      agencyServicesPagination.pagedRows.map((service) => ({
        rowId: service.id,
        kind: "service",
        service,
      })),
    [agencyServicesPagination.pagedRows],
  );
  const expandAgencyServiceRow = useCallback(
    (row: AgencyServiceTableRow): AgencyServiceTableRow[] | null => {
      if (row.kind !== "service" || !expandedAgencyServices.has(row.rowId)) return null;
      return sortPriceVersionsForDisplay(row.service.price_versions ?? []).map((version) => ({
        rowId: `${row.rowId}:price:${version.id}`,
        kind: "price",
        service: row.service,
        version,
      }));
    },
    [expandedAgencyServices],
  );

  const agencyServiceColumns = useMemo<ColumnDef<AgencyServiceTableRow>[]>(
    () => [
      ...(canManageTaxProfiles
        ? [
            {
              id: "order_actions",
              label: t.finance_catalog_reorder,
              ariaLabel: t.finance_catalog_reorder,
              headerRender: () => <span className="sr-only">{t.finance_catalog_reorder}</span>,
              accessor: () => null,
              sortable: false,
              required: true,
              width: 40,
              render: (row: AgencyServiceTableRow) =>
                row.kind === "service" ? (
                  <div className="inline-flex items-center gap-1">
                    <button
                      type="button"
                      data-agency-service-order={row.rowId}
                      aria-label={t.finance_catalog_reorder}
                      title={t.finance_catalog_reorder}
                      aria-disabled={!catalogReorderEnabled}
                      className={cn(
                        "flex size-9 touch-none items-center justify-center rounded text-muted-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/30 pointer-coarse:size-11 md:size-6 lg:pointer-fine:size-6",
                        catalogReorderEnabled
                          ? "cursor-grab hover:text-foreground active:cursor-grabbing"
                          : "cursor-not-allowed opacity-35",
                        draggingServiceId === row.rowId && "cursor-grabbing text-foreground",
                      )}
                      onClick={(event) => event.stopPropagation()}
                      onPointerDown={(event) =>
                        catalogOrderHandlersRef.current.pointerDown(event, row.rowId)
                      }
                      onKeyDown={(event) => catalogOrderHandlersRef.current.keyDown(event, row.rowId)}
                    >
                      <GripVertical className="size-3.5" />
                    </button>
                    <Button
                      type="button"
                      variant="outline"
                      size="icon-sm"
                      className="size-9 pointer-coarse:size-11 md:hidden"
                      disabled={!catalogReorderEnabled}
                      aria-label={`${t.finance_catalog_reorder} ↑`}
                      title={`${t.finance_catalog_reorder} ↑`}
                      onClick={(event) => {
                        event.stopPropagation();
                        catalogOrderHandlersRef.current.moveBy(row.rowId, -1);
                      }}
                    >
                      <ChevronUp className="size-4" />
                    </Button>
                    <Button
                      type="button"
                      variant="outline"
                      size="icon-sm"
                      className="size-9 pointer-coarse:size-11 md:hidden"
                      disabled={!catalogReorderEnabled}
                      aria-label={`${t.finance_catalog_reorder} ↓`}
                      title={`${t.finance_catalog_reorder} ↓`}
                      onClick={(event) => {
                        event.stopPropagation();
                        catalogOrderHandlersRef.current.moveBy(row.rowId, 1);
                      }}
                    >
                      <ChevronDown className="size-4" />
                    </Button>
                  </div>
                ) : null,
            } satisfies ColumnDef<AgencyServiceTableRow>,
          ]
        : []),
      {
        id: "service",
        label: t.finance_catalog_service,
        accessor: (row) =>
          row.kind === "price"
            ? priceVersionNameLabel(row.version?.name, row.version?.currency) || dateLabel(row.version?.valid_from)
            : agencyServiceNameLabel(row.service.service_key, row.service.service_name, t),
        filterType: "text",
        sortable: true,
        searchable: true,
        required: true,
        width: 360,
        render: (row) => {
          if (row.kind === "price" && row.version) {
            const isCurrent =
              pricePeriodState(row.version.valid_from, row.version.valid_to) === "current";
            return (
              <div className="flex min-w-0 items-center gap-1.5 pl-7 text-xs text-foreground">
                <CornerDownRight className="size-3 shrink-0 text-amber-600" />
                <span className="min-w-0 truncate font-medium">
                  {priceVersionNameLabel(row.version.name, row.version.currency) ||
                    t.finance_catalog_price_period
                      .replace("{from}", dateLabel(row.version.valid_from))
                      .replace("{to}", row.version.valid_to ? dateLabel(row.version.valid_to) : t.finance_catalog_open_ended)}
                </span>
                <span className="shrink-0 font-mono text-[10px] text-muted-foreground">
                  {pricePeriodLabel(row.version.valid_from, row.version.valid_to, t.finance_catalog_open_ended)}
                </span>
                {isCurrent ? (
                  <Badge
                    variant="outline"
                    className="h-5 shrink-0 rounded-full border-emerald-200 bg-emerald-50 px-2 text-[10px] font-semibold text-emerald-700"
                  >
                    {t.finance_catalog_price_active}
                  </Badge>
                ) : null}
              </div>
            );
          }
          const item = row.service;
          return (
            <span
              className="block truncate font-mono text-xs text-foreground"
              title={
                item.description
                  ? agencyServiceDescriptionLabel(item.service_key, item.description, t)
                  : undefined
              }
            >
              {agencyServiceNameLabel(item.service_key, item.service_name, t)}
            </span>
          );
        },
      },
      {
        id: "prices",
        label: t.finance_catalog_prices_column,
        accessor: (row) => row.kind === "service" ? row.service.price_versions?.length ?? 0 : null,
        filterType: "number",
        sortable: true,
        align: "left",
        width: 130,
        render: (row) => {
          if (row.kind !== "service") return null;
          const item = row.service;
          const priceCount = item.price_versions?.length ?? 0;
          return (
            <button
              type="button"
              className="flex min-h-8 w-fit items-center gap-1.5 rounded-md focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/30 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0"
              aria-expanded={expandedAgencyServices.has(row.rowId)}
              disabled={priceCount === 0}
              onClick={(event) => {
                event.stopPropagation();
                toggleAgencyServiceExpanded(row.rowId);
              }}
            >
              <Badge
                variant="outline"
                className="h-5 shrink-0 rounded-full border-orange-200 bg-orange-50 px-2 py-0 text-[10px] font-semibold text-orange-700 tabular-nums"
              >
                {t.finance_catalog_price_versions_count.replace("{count}", String(priceCount))}
              </Badge>
              {priceCount > 0 ? (
                <ChevronDown
                  className={cn(
                    "size-3.5 shrink-0 text-muted-foreground transition-transform",
                    expandedAgencyServices.has(row.rowId) && "rotate-180",
                  )}
                />
              ) : null}
            </button>
          );
        },
      },
      {
        id: "unit_price",
        label: t.revenue_agency_service_unit_price,
        accessor: (row) => Number(row.version?.unit_price ?? row.service.unit_price) || 0,
        filterType: "number",
        sortable: true,
        width: 120,
        render: (row) => (
          <span className="tabular-nums text-foreground">
            {formatMoney(
              (row.version?.unit_price ?? row.service.unit_price) as string | number,
              row.version?.currency ?? row.service.currency,
            )}
          </span>
        ),
      },
      {
        id: "gross",
        label: t.revenue_common_gross,
        accessor: (row) => {
          if (!row.version) return agencyServiceGrossAmount(row.service);
          const net = Number(row.version.unit_price) || 0;
          const vat = Number(row.version.vat_rate) || 0;
          return moneyLineAmounts(1, net, vat).gross;
        },
        filterType: "number",
        sortable: true,
        width: 120,
        render: (row) => {
          const gross = row.version
            ? moneyLineAmounts(1, Number(row.version.unit_price) || 0, Number(row.version.vat_rate) || 0).gross
            : agencyServiceGrossAmount(row.service);
          return (
          <span className="tabular-nums text-foreground">
            {formatMoney(gross, row.version?.currency ?? row.service.currency)}
          </span>
          );
        },
      },
      {
        id: "unit",
        label: t.revenue_agency_service_unit,
        accessor: (row) => agencyServiceUnitLabel(row.service.unit_label, t),
        filterType: "text",
        sortable: true,
        width: 110,
        render: (row) => (
          <span className="truncate text-foreground">
            {agencyServiceUnitLabel(row.service.unit_label, t)}
          </span>
        ),
      },
      {
        id: "vat",
        label: t.finance_catalog_vat_label,
        accessor: (row) => Number(valueToInput(row.version?.vat_rate ?? row.service.vat_rate)) || 0,
        filterType: "number",
        sortable: true,
        width: 80,
        render: (row) => (
          <span className="tabular-nums text-foreground">
            {valueToInput(row.version?.vat_rate ?? row.service.vat_rate) || "0"}%
          </span>
        ),
      },
      {
        id: "packages",
        label: t.finance_catalog_packages_column,
        accessor: (row) =>
          row.kind === "price"
            ? ""
            : (agencyServicePackageUsages.get(row.service.id) ?? [])
                .map((usage) => usage.name)
                .join(", "),
        filterType: "text",
        searchable: true,
        width: 380,
        render: (row) => {
          if (row.kind === "price") return null;
          const packageUsages = agencyServicePackageUsages.get(row.service.id) ?? [];
          if (packageUsages.length === 0) {
            return <span className="text-foreground">-</span>;
          }
          return (
            <div className="flex min-w-0 items-center gap-1.5 overflow-hidden">
              {packageUsages.slice(0, 2).map((usage) => {
                const servicePackage = servicePackagesById.get(usage.id);
                return (
                  <div
                    key={usage.id}
                    title={usage.packageKey}
                    className={cn(
                      "flex min-w-0 max-w-[230px] items-center overflow-hidden rounded-full border",
                      usage.isActive
                        ? "border-sky-200 bg-sky-50 text-sky-700"
                        : "border-border bg-muted text-muted-foreground",
                    )}
                  >
                    <span className="min-w-0 truncate px-2 py-0.5 text-xs font-medium">
                      {usage.name}
                    </span>
                    {servicePackage ? (
                      <span className="shrink-0 border-l border-current/15 px-1.5 py-0.5 font-mono text-[10px] tabular-nums">
                        {formatMoney(servicePackage.base_price_net, servicePackage.currency)}
                      </span>
                    ) : null}
                    {canManageTaxProfiles && servicePackage ? (
                      <button
                        type="button"
                        className="flex size-6 shrink-0 items-center justify-center border-l border-current/15 transition-colors hover:bg-card/70 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/30"
                        onClick={(event) => {
                          event.stopPropagation();
                          setPriceVersionForm(withPriceBaseline({
                            ...BLANK_PRICE_VERSION_FORM,
                            open: true,
                            kind: "service-package",
                            parentId: servicePackage.id,
                            title: servicePackage.name,
                            netPrice: moneyInputText(servicePackage.base_price_net),
                            currency: servicePackage.currency || "EUR",
                            taxProfileId: activeTaxProfileId(taxProfiles, servicePackage.tax_profile_id),
                            validFrom: todayInputDate(),
                          }));
                        }}
                        aria-label={t.finance_catalog_add_price_version}
                        title={t.finance_catalog_add_price_version}
                      >
                        <BadgeEuro className="size-3.5" />
                      </button>
                    ) : null}
                  </div>
                );
              })}
              {packageUsages.length > 2 ? (
                <Badge variant="outline" className="shrink-0 rounded-full">
                  {t.finance_catalog_more_packages.replace(
                    "{count}",
                    String(packageUsages.length - 2),
                  )}
                </Badge>
              ) : null}
            </div>
          );
        },
      },
      {
        id: "status",
        label: t.users_status,
        accessor: (row) => {
          if (row.version) return pricePeriodState(row.version.valid_from, row.version.valid_to);
          return row.service.is_active ? "active" : "inactive";
        },
        filterType: "enum",
        filterOptions: [
          { value: "active", label: t.common_active },
          { value: "inactive", label: t.finance_catalog_status_archived },
        ],
        sortable: true,
        width: 110,
        render: (row) => {
          if (row.version) {
            const periodState = pricePeriodState(row.version.valid_from, row.version.valid_to);
            return (
              <Badge
                variant="outline"
                className={cn(
                  "w-fit rounded-full",
                  periodState === "current"
                    ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                    : periodState === "future"
                      ? "border-sky-200 bg-sky-50 text-sky-700"
                      : "border-violet-200 bg-violet-50 text-violet-700",
                )}
              >
                {periodState === "current"
                  ? t.finance_catalog_price_current
                  : periodState === "future"
                    ? t.finance_catalog_price_future
                    : t.finance_catalog_price_past}
              </Badge>
            );
          }
          const item = row.service;
          return (
          <Badge
            variant="outline"
            className={cn(
              "w-fit rounded-full",
              item.is_active
                ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                : "border-slate-200 bg-slate-50 text-slate-600",
            )}
          >
            {item.is_active ? t.common_active : t.finance_catalog_status_archived}
          </Badge>
          );
        },
      },
    ],
    [
      agencyServicePackageUsages,
      canManageTaxProfiles,
      catalogReorderEnabled,
      draggingServiceId,
      expandedAgencyServices,
      servicePackagesById,
      t,
      toggleAgencyServiceExpanded,
    ],
  );

  const load = useCallback(async () => {
    setLoading(true);
    setError("");
    try {
      const [taxResult, catalogResult, packageResult, agencyServiceResult] = await Promise.all([
        apiFetch<TaxProfile[]>("/tax-profiles"),
        apiFetch<CatalogTaxProfile[]>("/tax-profiles/catalog"),
        apiFetch<ServicePackage[]>("/service-packages"),
        apiFetch<AgencyServiceItem[]>("/agency-services"),
      ]);
      setTaxProfiles(taxResult);
      setCatalogRows(catalogResult);
      setServicePackages(packageResult);
      setAgencyServices(agencyServiceResult);
    } catch (err) {
      setError(err instanceof Error ? err.message : t.finance_catalog_error_load);
    } finally {
      setLoading(false);
    }
  }, [t.finance_catalog_error_load]);

  useEffect(() => {
    void load();
  }, [load]);

  async function handleCreateTaxProfile(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setCreateError("");

    const vatRate = Number(form.vatRate.replace(",", "."));
    if (!form.profileKey.trim() || !form.name.trim()) {
      setCreateError(t.finance_catalog_error_profile_required);
      return;
    }
    if (!taxProfileVatRateIsValid(vatRate)) {
      setCreateError(t.finance_catalog_error_vat_rate);
      return;
    }

    setCreateBusy(true);
    try {
      await apiFetch("/tax-profiles", {
        method: "POST",
        body: JSON.stringify({
          profile_key: form.profileKey.trim(),
          name: form.name.trim(),
          description: form.description.trim() || null,
          exemption_reason: form.exemptionReason.trim() || null,
          exemption_reason_code: form.exemptionReasonCode.trim().toUpperCase() || null,
          vat_rate: vatRate,
          vat_category: form.vatCategory,
          is_default: form.isDefault,
          is_active: form.isActive,
          valid_from: form.validFrom || null,
          valid_to: form.validTo || null,
        }),
      });
      clearApiCache("/tax-profiles");
      setForm(BLANK_TAX_PROFILE_FORM);
      setCreateOpen(false);
      await load();
    } catch (err) {
      setCreateError(
        taxProfileErrorCode(err) === "vat_rate_out_of_range"
          ? t.finance_catalog_error_vat_rate
          : err instanceof Error ? err.message : t.finance_catalog_error_create_tax_profile,
      );
    } finally {
      setCreateBusy(false);
    }
  }

  async function handleSaveTaxProfile(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!taxFormDirty || taxEditBusy) return;
    if (!editingTaxProfileId) return;
    setTaxEditError("");

    const vatRate = Number(taxEditForm.vatRate.replace(",", "."));
    if (!taxEditForm.profileKey.trim() || !taxEditForm.name.trim()) {
      setTaxEditError(t.finance_catalog_error_profile_required);
      return;
    }
    if (!taxProfileVatRateIsValid(vatRate)) {
      setTaxEditError(t.finance_catalog_error_vat_rate);
      return;
    }

    setTaxEditBusy(true);
    try {
      await apiFetch(`/tax-profiles/${editingTaxProfileId}`, {
        method: "POST",
        body: JSON.stringify({
          profile_key: taxEditForm.profileKey.trim(),
          name: taxEditForm.name.trim(),
          description: taxEditForm.description.trim() || null,
          exemption_reason: taxEditForm.exemptionReason.trim() || null,
          exemption_reason_code: taxEditForm.exemptionReasonCode.trim().toUpperCase() || null,
          vat_rate: vatRate,
          vat_category: taxEditForm.vatCategory,
          is_default: taxEditForm.isDefault,
          is_active: taxEditForm.isActive,
          valid_from: taxEditForm.validFrom || null,
          valid_to: taxEditForm.validTo || null,
        }),
      });
      clearApiCache("/tax-profiles");
      setEditingTaxProfileId("");
      setTaxEditForm(BLANK_TAX_PROFILE_FORM);
      await load();
    } catch (err) {
      setTaxEditError(
        taxProfileErrorCode(err) === "vat_rate_out_of_range"
          ? t.finance_catalog_error_vat_rate
          : err instanceof Error ? err.message : t.finance_catalog_error_update_tax_profile,
      );
    } finally {
      setTaxEditBusy(false);
    }
  }

  function openCreateTaxProfile() {
    setForm(BLANK_TAX_PROFILE_FORM);
    setCreateError("");
    setEditingTaxProfileId("");
    setPackageFormOpen(false);
    setAgencyServiceFormOpen(false);
    setCreateOpen(true);
  }

  function closeCreateTaxProfile() {
    if (createBusy) return;
    setCreateOpen(false);
    setCreateError("");
    setForm(BLANK_TAX_PROFILE_FORM);
  }

  function openEditTaxProfile(profile: TaxProfile) {
    setCreateOpen(false);
    setCreateError("");
    setPackageFormOpen(false);
    setPackageError("");
    setAgencyServiceFormOpen(false);
    setAgencyServiceError("");
    setEditingTaxProfileId(profile.id);
    const initialForm = taxProfileToForm(profile);
    setInitialTaxForm(initialForm);
    setTaxEditForm(initialForm);
    setTaxEditError("");
  }

  function closeEditTaxProfile() {
    if (taxEditBusy) return;
    setEditingTaxProfileId("");
    setTaxEditError("");
    setTaxEditForm(BLANK_TAX_PROFILE_FORM);
  }
  function openCreatePackage() {
    setCreateOpen(false);
    setEditingTaxProfileId("");
    setAgencyServiceFormOpen(false);
    setAgencyServiceError("");
    setPackageForm(blankPackageForm());
    setPackageError("");
    setPackageFormOpen(true);
  }

  function openEditPackage(item: ServicePackage) {
    setCreateOpen(false);
    setEditingTaxProfileId("");
    setAgencyServiceFormOpen(false);
    setAgencyServiceError("");
    const initialForm = packageToForm(item, t.finance_catalog_unit_default);
    setInitialPackageForm(initialForm);
    setPackageForm(initialForm);
    setPackageError("");
    setPackageFormOpen(true);
  }

  function closePackageForm() {
    if (packageBusy) return;
    setPackageFormOpen(false);
    setPackageError("");
    setPackageForm(blankPackageForm());
  }

  function openCreateAgencyService() {
    setCreateOpen(false);
    setEditingTaxProfileId("");
    setPackageFormOpen(false);
    setAgencyServiceError("");
    setInitialAgencyForm(null);
    setAgencyServiceForm(createBlankAgencyServiceForm(t.finance_catalog_unit_default));
    setAgencyServiceFormOpen(true);
  }

  function openEditAgencyService(item: AgencyServiceItem) {
    setCreateOpen(false);
    setEditingTaxProfileId("");
    setPackageFormOpen(false);
    setAgencyServiceError("");
    const initialForm = agencyServiceToForm(item);
    setInitialAgencyForm(initialForm);
    setAgencyServiceForm(initialForm);
    setAgencyServiceFormOpen(true);
  }

  function closeAgencyServiceForm() {
    if (agencyServiceBusy) return;
    setAgencyServiceDeleteConfirmOpen(false);
    setAgencyServiceFormOpen(false);
    setAgencyServiceError("");
    setAgencyServiceForm(createBlankAgencyServiceForm(t.finance_catalog_unit_default));
  }

  function openAgencyServicePriceVersion(
    service: AgencyServiceItem,
    version?: AgencyServicePriceVersion,
  ) {
    setCreateOpen(false);
    setEditingTaxProfileId("");
    setPackageFormOpen(false);
    setPriceVersionForm(withPriceBaseline({
      ...BLANK_PRICE_VERSION_FORM,
      open: true,
      kind: "agency-service",
      parentId: service.id,
      versionId: version?.id ?? "",
      title: agencyServiceNameLabel(service.service_key, service.service_name, t),
      name: version
        ? priceVersionDisplayName(version) || `${service.service_name} · ${catalogDate(version.valid_from)}`
        : "",
      netPrice: moneyInputText(version?.unit_price ?? service.unit_price),
      currency: version?.currency ?? service.currency ?? "EUR",
      vatRate: valueToInput(version?.vat_rate ?? service.vat_rate) || "19",
      validFrom: version?.valid_from ?? todayInputDate(),
      validTo: version?.valid_to ?? "",
    }));
  }

  function openServicePackagePriceVersion(
    servicePackage: ServicePackage,
    version?: ServicePackagePriceVersion,
  ) {
    setCreateOpen(false);
    setEditingTaxProfileId("");
    setAgencyServiceFormOpen(false);
    setPriceVersionForm(withPriceBaseline({
      ...BLANK_PRICE_VERSION_FORM,
      open: true,
      kind: "service-package",
      parentId: servicePackage.id,
      versionId: version?.id ?? "",
      title: servicePackage.name,
      name: version
        ? priceVersionDisplayName(version) || `${servicePackage.name} · ${catalogDate(version.valid_from)}`
        : "",
      netPrice: moneyInputText(version?.base_price_net ?? servicePackage.base_price_net),
      currency: version?.currency ?? servicePackage.currency ?? "EUR",
      taxProfileId: version ? version.tax_profile_id ?? "" : activeTaxProfileId(taxProfiles, servicePackage.tax_profile_id),
      validFrom: version?.valid_from ?? todayInputDate(),
      validTo: version?.valid_to ?? "",
    }));
  }

  function closePriceVersionForm() {
    if (priceVersionForm.busy) return;
    setPriceDeleteConfirmOpen(false);
    setPriceVersionForm(BLANK_PRICE_VERSION_FORM);
  }

  async function handleSavePriceVersion(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (
      !priceVersionForm.parentId ||
      !priceVersionForm.name.trim() ||
      !priceVersionForm.validFrom
    ) {
      setPriceVersionForm((current) => ({
        ...current,
        error: t.finance_catalog_error_price_version_required,
      }));
      return;
    }
    if (!moneyInputIsValid(priceVersionForm.netPrice) || moneyPayload(priceVersionForm.netPrice) < 0) {
      setPriceVersionForm((current) => ({
        ...current,
        error: t.finance_catalog_error_base_price_numeric,
      }));
      return;
    }
    if (
      priceVersionForm.kind === "agency-service" &&
      (!decimalInputIsValid(priceVersionForm.vatRate) ||
        decimalPayload(priceVersionForm.vatRate) < 0 ||
        decimalPayload(priceVersionForm.vatRate) > 100)
    ) {
      setPriceVersionForm((current) => ({
        ...current,
        error: t.finance_catalog_error_agency_service_vat_rate,
      }));
      return;
    }
    if (
      priceVersionForm.validTo &&
      priceVersionForm.validTo < priceVersionForm.validFrom
    ) {
      setPriceVersionForm((current) => ({
        ...current,
        error: t.finance_catalog_error_price_period,
      }));
      return;
    }
    setPriceVersionForm((current) => ({ ...current, busy: true, error: "" }));
    try {
      const basePath =
        priceVersionForm.kind === "agency-service"
          ? `/agency-services/${priceVersionForm.parentId}/price-versions`
          : `/service-packages/${priceVersionForm.parentId}/price-versions`;
      const payload =
        priceVersionForm.kind === "agency-service"
          ? {
              name: priceVersionForm.name.trim(),
              unit_price: moneyPayload(priceVersionForm.netPrice),
              currency: priceVersionForm.currency.trim() || "EUR",
              vat_rate: decimalPayload(priceVersionForm.vatRate, 19),
              valid_from: priceVersionForm.validFrom,
              valid_to: priceVersionForm.validTo || null,
            }
          : {
              name: priceVersionForm.name.trim(),
              base_price_net: moneyPayload(priceVersionForm.netPrice),
              currency: priceVersionForm.currency.trim() || "EUR",
              tax_profile_id: priceVersionForm.taxProfileId || null,
              valid_from: priceVersionForm.validFrom,
              valid_to: priceVersionForm.validTo || null,
            };
      await apiFetch(
        priceVersionForm.versionId
          ? `${basePath}/${priceVersionForm.versionId}`
          : basePath,
        { method: "POST", body: JSON.stringify(payload) },
      );
      clearApiCache("/agency-services");
      clearApiCache("/service-packages");
      setPriceVersionForm(BLANK_PRICE_VERSION_FORM);
      setPriceDeleteConfirmOpen(false);
      await load();
    } catch (err) {
      setPriceVersionForm((current) => ({
        ...current,
        busy: false,
        error:
          err instanceof Error ? err.message : t.finance_catalog_error_save_price_version,
      }));
    }
  }

  async function handleDeletePriceVersion() {
    if (!priceVersionForm.parentId || !priceVersionForm.versionId || priceVersionForm.busy) return;
    setPriceDeleteConfirmOpen(false);
    setPriceVersionForm((current) => ({ ...current, busy: true, error: "" }));
    try {
      const basePath =
        priceVersionForm.kind === "agency-service"
          ? `/agency-services/${priceVersionForm.parentId}/price-versions`
          : `/service-packages/${priceVersionForm.parentId}/price-versions`;
      await apiFetch(`${basePath}/${priceVersionForm.versionId}`, { method: "DELETE" });
      clearApiCache("/agency-services");
      clearApiCache("/service-packages");
      setPriceVersionForm(BLANK_PRICE_VERSION_FORM);
      await load();
    } catch (err) {
      setPriceVersionForm((current) => ({
        ...current,
        busy: false,
        error:
          err instanceof Error ? err.message : t.finance_catalog_error_delete_price_version,
      }));
    }
  }

  function updatePackageItem(index: number, patch: Partial<ServicePackageItemForm>) {
    setPackageForm((current) => ({
      ...current,
      items: current.items.map((item, itemIndex) =>
        itemIndex === index ? { ...item, ...patch } : item,
      ),
    }));
  }

  function applyAgencyServiceToPackageItem(index: number, serviceId: string) {
    const service = agencyServices.find((item) => item.id === serviceId);
    if (!service) {
      updatePackageItem(index, {
        agencyServiceId: "",
        agencyServicePriceVersionId: "",
        pricingMode: "automatic",
        overageUnitPriceNet: "",
      });
      return;
    }

    updatePackageItem(index, {
      ...packageItemPatchFromAgencyService(
        service,
        t.finance_catalog_unit_default,
      ),
    });
  }

  function setPackageItemPricingMode(index: number, pricingMode: PackageItemPricingMode) {
    const item = packageForm.items[index];
    const service = agencyServices.find((candidate) => candidate.id === item?.agencyServiceId);
    const effectiveDate = packageForm.validFrom || todayInputDate();
    const versions = packageItemSelectablePriceVersions(
      service,
      packageForm.currency,
      effectiveDate,
    );
    const recommended = recommendedPackageItemPriceVersion(
      service,
      effectiveDate,
      packageForm.currency,
    );

    updatePackageItem(index, {
      pricingMode,
      agencyServicePriceVersionId:
        pricingMode === "specific" ? recommended?.id || versions[0]?.id || "" : "",
      overageUnitPriceNet: pricingMode === "manual" ? item?.overageUnitPriceNet ?? "" : "",
    });
  }

  function addAgencyServiceToPackage(serviceId: string) {
    const service = agencyServices.find((item) => item.id === serviceId);
    if (!service) return;
    const nextItem = createPackageItemFromAgencyService(
      service,
      t.finance_catalog_unit_default,
    );
    const isEmptyDefaultItem = (item: ServicePackageItemForm) =>
      !item.agencyServiceId &&
      !item.agencyServicePriceVersionId &&
      item.pricingMode === "automatic" &&
      !item.description.trim() &&
      !item.serviceKey.trim() &&
      (!item.includedQuantity.trim() || item.includedQuantity.trim() === "1") &&
      (!item.unitLabel.trim() ||
        item.unitLabel.trim() === t.finance_catalog_unit_default) &&
      !item.overageUnitPriceNet.trim() &&
      !item.taxProfileId &&
      !item.requiresPatientApproval;
    setPackageForm((current) => ({
      ...current,
      items:
        current.items.length === 1 && isEmptyDefaultItem(current.items[0])
          ? [nextItem]
          : [...current.items, nextItem],
    }));
  }

  function removePackageItem(index: number) {
    setPackageForm((current) => ({
      ...current,
      items:
        current.items.length <= 1
          ? [blankPackageItem()]
          : current.items.filter((_, itemIndex) => itemIndex !== index),
    }));
  }

  async function handleSaveServicePackage(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (packageBusy || (packageForm.id && !packageFormDirty)) return;
    setPackageError("");

    if (!packageForm.packageKey.trim() || !packageForm.name.trim()) {
      setPackageError(t.finance_catalog_error_package_required);
      return;
    }
    if (packageForm.items.some((item) => !item.description.trim())) {
      setPackageError(t.finance_catalog_error_package_item_description);
      return;
    }
    if (!moneyInputIsValid(packageForm.basePriceNet)) {
      setPackageError(t.finance_catalog_error_base_price_numeric);
      return;
    }
    if (
      packageForm.items.some(
        (item) =>
          !decimalInputIsValid(item.includedQuantity) ||
          (item.pricingMode === "manual" &&
            (!item.overageUnitPriceNet.trim() ||
              !moneyInputIsValid(item.overageUnitPriceNet) ||
              moneyPayload(item.overageUnitPriceNet) < 0)),
      )
    ) {
      setPackageError(t.finance_catalog_error_item_numbers);
      return;
    }
    if (
      packageForm.items.some(
        (item) =>
          item.pricingMode === "specific" &&
          (!item.agencyServiceId ||
            !item.agencyServicePriceVersionId ||
            !packageItemSelectablePriceVersions(
              agencyServices.find((service) => service.id === item.agencyServiceId),
              packageForm.currency,
              packageForm.validFrom || todayInputDate(),
            ).some((version) => version.id === item.agencyServicePriceVersionId)),
      )
    ) {
      setPackageError(t.finance_catalog_error_specific_price_required);
      return;
    }

    setPackageBusy(true);
    try {
      const payload = {
        package_key: packageForm.packageKey.trim(),
        name: packageForm.name.trim(),
        description: packageForm.description.trim() || null,
        currency: packageForm.currency.trim() || "EUR",
        base_price_net: moneyPayload(packageForm.basePriceNet),
        tax_profile_id: packageForm.taxProfileId || null,
        is_active: packageForm.isActive,
        valid_from: packageForm.validFrom || null,
        valid_to: packageForm.validTo || null,
        items: packageForm.items.map((item) => ({
          id: item.formKey.startsWith("package-item-form-")
            ? null
            : item.formKey,
          agency_service_id: item.agencyServiceId || null,
          agency_service_price_version_id:
            item.pricingMode === "specific"
              ? item.agencyServicePriceVersionId || null
              : null,
          description: item.description.trim(),
          service_key: item.serviceKey.trim() || null,
          included_quantity: decimalPayload(item.includedQuantity, 1),
          unit_label: item.unitLabel.trim() || t.finance_catalog_unit_default,
          overage_unit_price_net:
            item.pricingMode === "manual" && item.overageUnitPriceNet.trim()
            ? moneyPayload(item.overageUnitPriceNet)
            : null,
          tax_profile_id: item.taxProfileId || null,
          requires_patient_approval: item.requiresPatientApproval,
        })),
      };

      await apiFetch(
        packageForm.id ? `/service-packages/${packageForm.id}` : "/service-packages",
        {
          method: "POST",
          body: JSON.stringify(payload),
        },
      );
      clearApiCache("/service-packages");
      setPackageForm(blankPackageForm());
      setPackageFormOpen(false);
      await load();
    } catch (err) {
      setPackageError(
        err instanceof Error ? err.message : t.finance_catalog_error_save_package,
      );
    } finally {
      setPackageBusy(false);
    }
  }

  async function handleSaveAgencyService(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (agencyServiceBusy || (agencyServiceForm.id && !agencyFormDirty)) return;
    setAgencyServiceError("");
    const validationError = validateAgencyServiceForm(agencyServiceForm, {
      required: t.finance_catalog_error_agency_service_required,
      unitPrice: t.finance_catalog_error_agency_service_unit_price,
      vatRate: t.finance_catalog_error_agency_service_vat_rate,
    });
    if (validationError) {
      setAgencyServiceError(validationError);
      return;
    }
    setAgencyServiceBusy(true);
    try {
      const nextServiceKey = agencyServiceKeyPayload(
        agencyServiceForm.serviceKey,
        agencyServiceForm.id ? (initialAgencyForm?.serviceKey ?? "") : null,
      );
      await apiFetch(
        agencyServiceForm.id
          ? `/agency-services/${agencyServiceForm.id}/update`
          : "/agency-services",
        {
          method: "POST",
          body: JSON.stringify({
            ...(nextServiceKey !== undefined ? { service_key: nextServiceKey } : {}),
            service_name: agencyServiceForm.serviceName.trim(),
            description_items: serviceDescriptionItems(agencyServiceForm.descriptionItems, agencyServiceForm.description)
              .map((item) => ({ ...item, text: item.text.trim() })).filter((item) => item.text),
            unit_label: toOptional(agencyServiceForm.unitLabel),
            unit_price: moneyPayload(agencyServiceForm.unitPrice),
            currency: toOptional(agencyServiceForm.currency),
            vat_rate: agencyServiceForm.vatRate.trim()
              ? decimalPayload(agencyServiceForm.vatRate)
              : null,
            is_active: agencyServiceForm.isActive,
            valid_from: agencyServiceForm.validFrom || todayInputDate(),
            valid_to: toOptional(agencyServiceForm.validTo),
          }),
        },
      );
      clearApiCache("/agency-services");
      setAgencyServiceForm(createBlankAgencyServiceForm(t.finance_catalog_unit_default));
      setAgencyServiceFormOpen(false);
      await load();
    } catch (err) {
      setAgencyServiceError(
        localizeAgencyServiceSaveError(err, lang, t.finance_catalog_error_save_agency_service),
      );
    } finally {
      setAgencyServiceBusy(false);
    }
  }

  async function handleRemoveTaxProfile() {
    if (!editingTaxProfileId || taxEditBusy) return;
    setTaxProfileRemoveConfirmOpen(false);
    setTaxEditBusy(true);
    setTaxEditError("");
    try {
      await apiFetch<CatalogRemovalResult>(`/tax-profiles/${editingTaxProfileId}`, {
        method: "DELETE",
      });
      clearApiCache("/tax-profiles");
      setEditingTaxProfileId("");
      setTaxEditForm(BLANK_TAX_PROFILE_FORM);
      await load();
    } catch (err) {
      setTaxEditError(err instanceof Error ? err.message : t.finance_catalog_error_remove);
    } finally {
      setTaxEditBusy(false);
    }
  }

  async function handleRemoveServicePackage() {
    if (!packageForm.id || packageBusy) return;
    setPackageRemoveConfirmOpen(false);
    setPackageBusy(true);
    setPackageError("");
    try {
      await apiFetch<CatalogRemovalResult>(`/service-packages/${packageForm.id}`, {
        method: "DELETE",
      });
      clearApiCache("/service-packages");
      setPackageFormOpen(false);
      setPackageForm(blankPackageForm());
      await load();
    } catch (err) {
      setPackageError(err instanceof Error ? err.message : t.finance_catalog_error_remove);
    } finally {
      setPackageBusy(false);
    }
  }

  async function handleRemoveAgencyService() {
    if (!agencyServiceForm.id || agencyServiceBusy) return;
    setAgencyServiceDeleteConfirmOpen(false);
    setAgencyServiceBusy(true);
    setAgencyServiceError("");
    try {
      await apiFetch<AgencyServiceRemovalResult>(
        `/agency-services/${agencyServiceForm.id}`,
        { method: "DELETE" },
      );
      clearApiCache("/agency-services");
      setAgencyServiceForm(createBlankAgencyServiceForm(t.finance_catalog_unit_default));
      setAgencyServiceFormOpen(false);
      await load();
    } catch (err) {
      setAgencyServiceError(
        err instanceof Error
          ? err.message
          : t.finance_catalog_error_save_agency_service,
      );
    } finally {
      setAgencyServiceBusy(false);
    }
  }

  return (
    <div className="space-y-4">
      <PageHeader
        title={t.finance_catalog_title}
      />

      {/* GMED's tax registration is missing: no invoice or correction document
          can be issued (QA D2-10). */}
      <IssuerTaxRegistrationBanner />

      {error ? (
        <Banner tone="error" withIcon>
          {error}
        </Banner>
      ) : null}

      <DataTableSurface
        loading={loading}
        rows={taxProfiles}
        columns={taxProfileColumns}
        dictionary={t as unknown as Record<string, string>}
        rowId={(profile) => profile.id}
        mobilePrimaryColumnId="name"
        mobileDetailColumnIds={["vat_rate", "category", "status", "description"]}
        emptyState={<EmptyCell>{t.finance_catalog_empty_tax_profiles}</EmptyCell>}
        toolbarStart={
          <>
            <span className="flex h-8 shrink-0 items-center gap-2 self-end text-[13px] font-semibold tracking-tight text-foreground">
              <span aria-hidden className="size-1.5 shrink-0 rounded-full bg-[var(--dot,var(--brand))]" />
              {t.finance_catalog_tax_profiles}
            </span>
            <span aria-hidden className="mx-1 mb-2 hidden h-4 w-px shrink-0 self-end bg-border sm:block" />
            {canManageTaxProfiles ? (
              <Button
                type="button"
                className="min-h-9 rounded-md px-3 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                onClick={openCreateTaxProfile}
              >
                <Plus className="size-4" />
                {t.finance_catalog_new_tax_profile}
              </Button>
            ) : null}
          </>
        }
        rowActionsLabel={<span className="sr-only">{t.table_actions}</span>}
        rowActionsWidth={44}
        rowActions={
          canManageTaxProfiles
            ? (profile) => (
                <Button
                  type="button"
                  variant="ghost"
                  size="icon-sm"
                  className="size-9 rounded-full text-muted-foreground hover:text-foreground pointer-coarse:size-11 lg:pointer-fine:size-7"
                  onClick={() => openEditTaxProfile(profile)}
                  aria-label={t.finance_catalog_edit}
                  title={t.finance_catalog_edit}
                >
                  <Pencil className="size-3.5" />
                </Button>
              )
            : undefined
        }
      />

      <DataTableSurface
        loading={loading}
        rows={agencyServiceTableRows}
        columns={agencyServiceColumns}
        dictionary={t as unknown as Record<string, string>}
        rowId={(row) => row.rowId}
        expandRow={expandAgencyServiceRow}
        onViewStateChange={handleCatalogViewStateChange}
        rowBackground={(row) =>
          row.kind === "service" && row.rowId === draggingServiceId
            ? "color-mix(in oklch, var(--brand) 10%, var(--card))"
            : null
        }
        mobilePrimaryColumnId="service"
        mobileDetailColumnIds={
          canManageTaxProfiles
            ? ["prices", "unit_price", "gross", "unit", "vat", "status", "order_actions"]
            : ["prices", "unit_price", "gross", "unit", "vat", "status"]
        }
        activeRowId={agencyServiceFormOpen ? agencyServiceForm.id : null}
        onRowClick={
          canManageTaxProfiles
            ? (row) => {
                if (row.kind === "price" && row.version) {
                  openAgencyServicePriceVersion(row.service, row.version);
                } else {
                  openEditAgencyService(row.service);
                }
              }
            : undefined
        }
        emptyState={<EmptyCell>{t.revenue_agency_service_empty_title}</EmptyCell>}
        tableClassName="max-h-[560px]"
        toolbarStart={
          <>
            <span className="flex h-8 shrink-0 items-center gap-2 self-end text-[13px] font-semibold tracking-tight text-foreground">
              <span aria-hidden className="size-1.5 shrink-0 rounded-full bg-[var(--dot,var(--brand))]" />
              {t.revenue_agency_service_catalog_items}
            </span>
            <span aria-hidden className="mx-1 mb-2 hidden h-4 w-px shrink-0 self-end bg-border sm:block" />
            {canManageTaxProfiles ? (
              <Button
                type="button"
                className="min-h-9 rounded-md px-3 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                onClick={openCreateAgencyService}
              >
                <Plus className="size-4" />
                {t.revenue_agency_service_new_title}
              </Button>
            ) : null}
            <ToolbarField label={t.common_search} className="w-full min-w-0 flex-1 max-sm:basis-full sm:w-auto sm:min-w-[220px] sm:max-w-sm">
                <div className="relative">
                  <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
                  <Input
                    type="search"
                    value={catalogSearch}
                    onChange={(event) => setCatalogSearch(event.target.value)}
                    onKeyDown={(event) => {
                      if (event.key === "Escape") {
                        setCatalogSearch("");
                        (event.target as HTMLInputElement).blur();
                      }
                    }}
                    className={cn(inputClass, "h-9 rounded-md bg-field pl-8 text-base pointer-coarse:text-base lg:h-8 lg:text-xs")}
                    placeholder={t.common_search}
                    aria-label={t.common_search}
                  />
                </div>
            </ToolbarField>
            {catalogSearch ? (
              <Button
                type="button"
                variant="ghost"
                size="sm"
                className="min-h-9 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                onClick={() => setCatalogSearch("")}
              >
                <X className="size-3.5" />
                {t.common_reset}
              </Button>
            ) : null}
          </>
        }
        toolbarAfter={
          <DataTablePager
            pageIndex={agencyServicesPagination.pageIndex}
            pageSize={agencyServicesPagination.pageSize}
            totalPages={agencyServicesPagination.totalPages}
            totalRows={agencyServicesPagination.totalRows}
            previousLabel={t.pagination_previous}
            nextLabel={t.pagination_next}
            onPageChange={agencyServicesPagination.onPageChange}
          />
        }
        rowActionsAlwaysVisible
        rowActionsLabel={<span className="sr-only">{t.table_actions}</span>}
        rowActionsWidth={44}
        rowActions={
          canManageTaxProfiles
            ? (row) => (
                <Button
                  type="button"
                  variant="ghost"
                  size="icon-sm"
                  className="size-9 rounded-full text-muted-foreground hover:text-foreground pointer-coarse:size-11 lg:pointer-fine:size-7"
                  onClick={(event) => {
                    event.stopPropagation();
                    if (row.kind === "price" && row.version) {
                      openAgencyServicePriceVersion(row.service, row.version);
                    } else {
                      openEditAgencyService(row.service);
                    }
                  }}
                  aria-label={t.finance_catalog_edit}
                  title={t.finance_catalog_edit}
                >
                  <Pencil className="size-3.5" />
                </Button>
              )
            : undefined
        }
      />

      <DataTableSurface
        loading={loading}
        rows={packageTableRows}
        columns={packageTableColumns}
        dictionary={t as unknown as Record<string, string>}
        rowId={(row) => row.rowId}
        expandRow={expandPackageRow}
        mobilePrimaryColumnId="name"
        mobileDetailColumnIds={["prices", "items", "net", "vat", "gross", "status"]}
        emptyState={<EmptyCell>{t.finance_catalog_empty_packages}</EmptyCell>}
        toolbarStart={
          <>
            <span className="flex h-8 shrink-0 items-center gap-2 self-end text-[13px] font-semibold tracking-tight text-foreground">
              <span aria-hidden className="size-1.5 shrink-0 rounded-full bg-[var(--dot,var(--brand))]" />
              {t.finance_catalog_service_package_catalog}
            </span>
            <span aria-hidden className="mx-1 mb-2 hidden h-4 w-px shrink-0 self-end bg-border sm:block" />
            {canManageTaxProfiles ? (
              <Button
                type="button"
                size="sm"
                className="min-h-9 rounded-md px-3 text-sm pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                onClick={openCreatePackage}
              >
                <Plus className="size-4" />
                {t.finance_catalog_new_package}
              </Button>
            ) : null}
          </>
        }
        rowActionsLabel={<span className="sr-only">{t.table_actions}</span>}
        rowActionsWidth={44}
        rowActions={
          canManageTaxProfiles
            ? (row) =>
                row.pkg ? (
                  <div className="flex items-center gap-1">
                    {row.kind !== "item" ? (
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon-sm"
                        className="size-9 rounded-full text-muted-foreground hover:text-foreground pointer-coarse:size-11 lg:pointer-fine:size-7"
                        onClick={() => {
                          if (!row.pkg) return;
                          if (row.kind === "price" && row.priceVersion) {
                            openServicePackagePriceVersion(row.pkg, row.priceVersion);
                          } else {
                            openEditPackage(row.pkg);
                          }
                        }}
                        aria-label={t.finance_catalog_edit}
                        title={t.finance_catalog_edit}
                      >
                        <Pencil className="size-3.5" />
                      </Button>
                    ) : null}
                  </div>
                ) : null
            : undefined
        }
      />

      <DataTableSurface
        loading={loading}
        rows={vatMappingPagination.pagedRows}
        columns={vatMappingColumns}
        dictionary={t as unknown as Record<string, string>}
        rowId={(row) => row.catalog_id}
        mobilePrimaryColumnId="service"
        mobileDetailColumnIds={["vat_rate", "vat_source", "tax_profile"]}
        emptyState={<EmptyCell>{t.finance_catalog_empty_mapping}</EmptyCell>}
        tableClassName="max-h-[560px]"
        toolbarStart={
          <>
            <span className="flex h-8 shrink-0 items-center gap-2 self-end text-[13px] font-semibold tracking-tight text-foreground">
              <span aria-hidden className="size-1.5 shrink-0 rounded-full bg-[var(--dot,var(--brand))]" />
              {t.finance_catalog_agency_service_vat_mapping}
            </span>
            <span aria-hidden className="mx-1 mb-2 hidden h-4 w-px shrink-0 self-end bg-border sm:block" />
          </>
        }
        toolbarAfter={
          <DataTablePager
            pageIndex={vatMappingPagination.pageIndex}
            pageSize={vatMappingPagination.pageSize}
            totalPages={vatMappingPagination.totalPages}
            totalRows={vatMappingPagination.totalRows}
            previousLabel={t.pagination_previous}
            nextLabel={t.pagination_next}
            onPageChange={vatMappingPagination.onPageChange}
          />
        }
      />

      <Dialog
        dirty={priceVersionDirty(priceVersionForm)}
        requireChanges={Boolean(priceVersionForm.versionId)}
        open={priceVersionForm.open && canManageTaxProfiles}
        onOpenChange={(open) => {
          if (!open) closePriceVersionForm();
        }}
      >
        <DialogContent
          className="z-[70] flex max-h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] flex-col gap-0 overflow-hidden p-0 sm:max-w-2xl sm:pb-0"
          overlayClassName="z-[69]"
        >
          <DialogHeader className="shrink-0 border-b border-border px-5 py-4 pr-12">
            <DialogTitle>
              <SectionHeading icon={BadgeEuro}>{priceVersionForm.versionId ? t.finance_catalog_edit_price_version : t.finance_catalog_add_price_version}</SectionHeading>
            </DialogTitle>
          </DialogHeader>
          <form
            className="flex min-h-0 flex-1 flex-col overflow-hidden"
            onSubmit={handleSavePriceVersion}
          >
            <div className="min-h-0 flex-1 space-y-4 overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] p-5">
                {priceVersionForm.error ? (
                  <Banner tone="error" withIcon>
                    {priceVersionForm.error}
                  </Banner>
                ) : null}
                <Section icon={Tag} title={priceVersionForm.title}>
                  <div className="grid gap-3 sm:grid-cols-2">
                    <div className="sm:col-span-2">
                      <Field
                        label={t.finance_catalog_price_name}
                        htmlFor="catalog-price-version-name"
                      >
                        <Input
                          id="catalog-price-version-name"
                          required
                          maxLength={160}
                          autoFocus
                          value={priceVersionForm.name}
                          onChange={(event) =>
                            setPriceVersionForm((current) => ({
                              ...current,
                              name: event.target.value,
                            }))
                          }
                          className={inputClass}
                          placeholder={t.finance_catalog_price_name_placeholder}
                          disabled={priceVersionForm.busy}
                        />
                      </Field>
                    </div>
                    <Field
                      label={
                        priceVersionForm.kind === "agency-service"
                          ? t.revenue_agency_service_unit_price
                          : t.finance_catalog_base_net_price
                      }
                      htmlFor="catalog-price-version-net"
                    >
                      <MoneyInput
                        id="catalog-price-version-net"
                        allowZero
                        required
                        value={priceVersionForm.netPrice}
                        onChange={(event) =>
                          setPriceVersionForm((current) => ({
                            ...current,
                            netPrice: event.target.value,
                          }))
                        }
                        className={inputClass}
                        disabled={priceVersionForm.busy}
                      />
                    </Field>
                    <Field label={t.finance_catalog_currency} htmlFor="catalog-price-version-currency">
                      <Input
                        id="catalog-price-version-currency"
                        value={priceVersionForm.currency}
                        onChange={(event) =>
                          setPriceVersionForm((current) => ({
                            ...current,
                            currency: event.target.value.toUpperCase(),
                          }))
                        }
                        className={inputClass}
                        disabled={priceVersionForm.busy}
                      />
                    </Field>
                    {priceVersionForm.kind === "agency-service" ? (
                      <Field label={t.finance_catalog_vat_rate} htmlFor="catalog-price-version-vat">
                        <Input
                          id="catalog-price-version-vat"
                          inputMode="decimal"
                          required
                          value={priceVersionForm.vatRate}
                          onChange={(event) =>
                            setPriceVersionForm((current) => ({
                              ...current,
                              vatRate: event.target.value,
                            }))
                          }
                          className={inputClass}
                          disabled={priceVersionForm.busy}
                        />
                      </Field>
                    ) : (
                      <Field
                        label={t.finance_catalog_package_vat_profile}
                        htmlFor="catalog-price-version-tax-profile"
                      >
                        <NativeComboboxSelect
                          id="catalog-price-version-tax-profile"
                          value={priceVersionForm.taxProfileId}
                          onChange={(event) =>
                            setPriceVersionForm((current) => ({
                              ...current,
                              taxProfileId: event.target.value,
                            }))
                          }
                          className={selectClass}
                          disabled={priceVersionForm.busy}
                        >
                          <option value="">{t.finance_catalog_no_vat_profile}</option>
                          {selectableTaxProfiles(taxProfiles, priceVersionForm.taxProfileId).map((profile) => (
                            <option key={profile.id} value={profile.id}>
                              {taxProfileLabel(profile.name, profile.profile_key)} ({String(profile.vat_rate).replace(".", ",")} %)
                            </option>
                          ))}
                        </NativeComboboxSelect>
                      </Field>
                    )}
                    <Field label={t.finance_catalog_valid_from} htmlFor="catalog-price-version-from">
                      <Input
                        id="catalog-price-version-from"
                        type="date"
                        required
                        value={priceVersionForm.validFrom}
                        onChange={(event) =>
                          setPriceVersionForm((current) => ({
                            ...current,
                            validFrom: event.target.value,
                          }))
                        }
                        className={inputClass}
                        disabled={priceVersionForm.busy}
                      />
                    </Field>
                    <Field label={t.finance_catalog_valid_to} htmlFor="catalog-price-version-to">
                      <Input
                        id="catalog-price-version-to"
                        type="date"
                        value={priceVersionForm.validTo}
                        onChange={(event) =>
                          setPriceVersionForm((current) => ({
                            ...current,
                            validTo: event.target.value,
                          }))
                        }
                        className={inputClass}
                        disabled={priceVersionForm.busy}
                      />
                    </Field>
                  </div>
                </Section>
            </div>
            <DialogFooter className="mx-0 mb-0 shrink-0 flex-wrap gap-2 rounded-none px-5 py-3 pb-[max(0.75rem,var(--safe-area-bottom))] sm:justify-between">
              <div>
                {priceVersionForm.versionId ? (
                  <Button
                    type="button"
                    variant="ghost"
                    className="min-h-9 rounded-lg text-destructive hover:bg-destructive/10 hover:text-destructive pointer-coarse:min-h-11"
                    disabled={priceVersionForm.busy}
                    onClick={() => setPriceDeleteConfirmOpen(true)}
                  >
                    <Trash2 className="size-4" />
                    {t.common_delete}
                  </Button>
                ) : null}
              </div>
              <div className="flex flex-wrap items-center justify-end gap-2">
                <Button
                  type="button"
                  variant="outline"
                  className="min-h-9 rounded-lg pointer-coarse:min-h-11"
                  disabled={priceVersionForm.busy}
                  onClick={closePriceVersionForm}
                >
                  {t.common_cancel}
                </Button>
                <Button type="submit" className="min-h-9 rounded-lg pointer-coarse:min-h-11" disabled={priceVersionForm.busy}>
                  {t.common_save}
                </Button>
              </div>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>

      <DirtyDismissConfirmDialog
        open={priceDeleteConfirmOpen}
        destructive
        title={t.finance_catalog_delete_price_version_title}
        message={t.finance_catalog_confirm_delete_price_version}
        cancelLabel={t.common_cancel}
        confirmLabel={t.common_delete}
        confirmDisabled={priceVersionForm.busy}
        onCancel={() => setPriceDeleteConfirmOpen(false)}
        onConfirm={() => void handleDeletePriceVersion()}
      />

      <Sheet
        open={createOpen && canManageTaxProfiles}
        onOpenChange={(open) => {
          if (open) {
            setCreateOpen(true);
          } else {
            closeCreateTaxProfile();
          }
        }}
      >
        <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-[720px]">
          <form className="flex h-full min-h-0 flex-col" onSubmit={handleCreateTaxProfile}>
            <AdminSheetScaffold
              icon={ReceiptEuro}
              title={t.finance_catalog_new_tax_profile}
              footer={
                <SheetFormFooter
                  cancelLabel={t.common_cancel}
                  submitLabel={t.finance_catalog_create}
                  submitting={createBusy}
                  onCancel={closeCreateTaxProfile}
                />
              }
            >
              <div className="space-y-3 rounded-xl p-4">
                {createError ? (
                  <Banner tone="error" withIcon>
                    {createError}
                  </Banner>
                ) : null}

                <Section icon={Fingerprint} title={t.finance_catalog_tax_profile_identity}>
                  <div className="grid gap-3 sm:grid-cols-2">
                    <Field label={t.finance_catalog_profile_key} htmlFor="tax-profile-key">
                      <Input
                        id="tax-profile-key"
                        value={form.profileKey}
                        onChange={(event) =>
                          setForm((current) => ({
                            ...current,
                            profileKey: event.target.value,
                          }))
                        }
                        className={inputClass}
                        placeholder={t.uiText.finance_catalog_standard_code_placeholder}
                        disabled={createBusy}
                      />
                    </Field>
                    <Field label={t.finance_catalog_name} htmlFor="tax-profile-name">
                      <Input
                        id="tax-profile-name"
                        value={form.name}
                        onChange={(event) =>
                          setForm((current) => ({ ...current, name: event.target.value }))
                        }
                        className={inputClass}
                        disabled={createBusy}
                      />
                    </Field>
                    <Field label={t.finance_catalog_vat_rate} htmlFor="tax-profile-vat">
                      <Input
                        id="tax-profile-vat"
                        value={form.vatRate}
                        onChange={(event) =>
                          setForm((current) => ({
                            ...current,
                            vatRate: event.target.value,
                          }))
                        }
                        className={inputClass}
                        disabled={createBusy}
                      />
                    </Field>
                    <Field label={t.finance_catalog_vat_category} htmlFor="tax-profile-category">
                      <NativeComboboxSelect
                        id="tax-profile-category"
                        value={form.vatCategory}
                        onChange={(event) =>
                          setForm((current) => ({
                            ...current,
                            vatCategory: event.target.value,
                          }))
                        }
                        className={selectClass}
                        disabled={createBusy}
                      >
                        {VAT_CATEGORIES.map((category) => (
                          <option key={category} value={category}>
                            {vatCategoryLabel(category)}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                    </Field>
                  </div>
                </Section>

                <Section icon={ListChecks} title={t.finance_catalog_tax_profile_rules}>
                  <div className="grid gap-3 sm:grid-cols-2">
                    <Field label={t.finance_catalog_valid_from} htmlFor="tax-profile-valid-from">
                      <Input
                        id="tax-profile-valid-from"
                        type="date"
                        value={form.validFrom}
                        onChange={(event) =>
                          setForm((current) => ({ ...current, validFrom: event.target.value }))
                        }
                        className={inputClass}
                        disabled={createBusy}
                      />
                    </Field>
                    <Field label={t.finance_catalog_valid_to} htmlFor="tax-profile-valid-to">
                      <Input
                        id="tax-profile-valid-to"
                        type="date"
                        value={form.validTo}
                        onChange={(event) =>
                          setForm((current) => ({ ...current, validTo: event.target.value }))
                        }
                        className={inputClass}
                        disabled={createBusy}
                      />
                    </Field>
                    <label className="flex items-center gap-2 rounded-lg bg-muted/20 px-3 py-2 text-sm text-muted-foreground">
                      <input
                        type="checkbox"
                        checked={form.isDefault}
                        onChange={(event) =>
                          setForm((current) => ({
                            ...current,
                            isDefault: event.target.checked,
                          }))
                        }
                        disabled={createBusy}
                      />
                      {t.finance_catalog_default_profile}
                    </label>
                    <label className="flex items-center gap-2 rounded-lg bg-muted/20 px-3 py-2 text-sm text-muted-foreground">
                      <input
                        type="checkbox"
                        checked={form.isActive}
                        onChange={(event) =>
                          setForm((current) => ({
                            ...current,
                            isActive: event.target.checked,
                          }))
                        }
                        disabled={createBusy}
                      />
                      {t.finance_catalog_active}
                    </label>
                  </div>
                </Section>

                <Section icon={NotebookPen} title={t.finance_catalog_tax_profile_notes}>
                  <Field label={t.finance_catalog_description_label} htmlFor="tax-profile-description">
                    <textarea
                      id="tax-profile-description"
                      value={form.description}
                      onChange={(event) =>
                        setForm((current) => ({
                          ...current,
                          description: event.target.value,
                        }))
                      }
                      className={textareaClass}
                      rows={3}
                      disabled={createBusy}
                    />
                  </Field>
                  <Field label={lang === "de" ? "Befreiungsgrund (für Dokumente)" : "Основание освобождения (для документов)"} htmlFor="tax-profile-exemption-reason">
                    <Input
                      id="tax-profile-exemption-reason"
                      value={form.exemptionReason}
                      onChange={(event) => setForm((current) => ({ ...current, exemptionReason: event.target.value }))}
                      maxLength={300}
                      disabled={createBusy}
                    />
                  </Field>
                  <Field label={lang === "de" ? "VATEX-Code" : "Код VATEX"} htmlFor="tax-profile-exemption-code">
                    <Input
                      id="tax-profile-exemption-code"
                      value={form.exemptionReasonCode}
                      onChange={(event) => setForm((current) => ({ ...current, exemptionReasonCode: event.target.value }))}
                      placeholder="VATEX-EU-132"
                      maxLength={32}
                      disabled={createBusy}
                    />
                  </Field>
                </Section>
              </div>
            </AdminSheetScaffold>
          </form>
        </SheetContent>
      </Sheet>

      <Sheet
        requireChanges
        dirty={taxFormDirty}
        open={Boolean(editingTaxProfileId) && canManageTaxProfiles}
        onOpenChange={(open) => {
          if (!open) closeEditTaxProfile();
        }}
      >
        <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-[720px]">
          <form className="flex h-full min-h-0 flex-col" onSubmit={handleSaveTaxProfile}>
            <AdminSheetScaffold
              icon={ReceiptText}
              title={t.finance_catalog_edit_tax_profile}
              footer={
                <SheetFormFooter
                  cancelLabel={t.common_cancel}
                  submitLabel={t.finance_catalog_save_vat_profile}
                  submitting={taxEditBusy}
                  onCancel={closeEditTaxProfile}
                  secondaryAction={
                    selectedTaxProfile && taxProfileRemovable(selectedTaxProfile) ? (
                      <Button
                        type="button"
                        variant="ghost"
                        className="h-9 rounded-lg text-destructive hover:bg-destructive/10 hover:text-destructive"
                        disabled={taxEditBusy}
                        data-testid="tax-profile-remove"
                        onClick={() => setTaxProfileRemoveConfirmOpen(true)}
                      >
                        <Trash2 className="size-4" />
                        {taxProfileUsed ? t.common_archive : t.common_delete}
                      </Button>
                    ) : selectedTaxProfile ? (
                      <span className="text-xs text-muted-foreground">
                        {t.finance_catalog_tax_profile_locked_hint}
                      </span>
                    ) : null
                  }
                />
              }
            >
              <div className="space-y-3 rounded-xl p-4">
                {taxEditError ? (
                  <Banner tone="error" withIcon>
                    {taxEditError}
                  </Banner>
                ) : null}

                <Section icon={Fingerprint} title={t.finance_catalog_tax_profile_identity}>
                  <div className="grid gap-3 sm:grid-cols-2">
                    <Field label={t.finance_catalog_profile_key} htmlFor="tax-edit-profile-key">
                      <Input
                        id="tax-edit-profile-key"
                        value={taxEditForm.profileKey}
                        onChange={(event) =>
                          setTaxEditForm((current) => ({
                            ...current,
                            profileKey: event.target.value,
                          }))
                        }
                        className={inputClass}
                        disabled={taxEditBusy}
                      />
                    </Field>
                    <Field label={t.finance_catalog_name} htmlFor="tax-edit-profile-name">
                      <Input
                        id="tax-edit-profile-name"
                        value={taxEditForm.name}
                        onChange={(event) =>
                          setTaxEditForm((current) => ({ ...current, name: event.target.value }))
                        }
                        className={inputClass}
                        disabled={taxEditBusy}
                      />
                    </Field>
                    <Field label={t.finance_catalog_vat_rate} htmlFor="tax-edit-profile-vat">
                      <Input
                        id="tax-edit-profile-vat"
                        value={taxEditForm.vatRate}
                        onChange={(event) =>
                          setTaxEditForm((current) => ({
                            ...current,
                            vatRate: event.target.value,
                          }))
                        }
                        className={inputClass}
                        disabled={taxEditBusy}
                      />
                    </Field>
                    <Field label={t.finance_catalog_vat_category} htmlFor="tax-edit-profile-category">
                      <NativeComboboxSelect
                        id="tax-edit-profile-category"
                        value={taxEditForm.vatCategory}
                        onChange={(event) =>
                          setTaxEditForm((current) => ({
                            ...current,
                            vatCategory: event.target.value,
                          }))
                        }
                        className={selectClass}
                        disabled={taxEditBusy}
                      >
                        {VAT_CATEGORIES.map((category) => (
                          <option key={category} value={category}>
                            {vatCategoryLabel(category)}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                    </Field>
                  </div>
                </Section>

                <Section icon={ListChecks} title={t.finance_catalog_tax_profile_rules}>
                  <div className="grid gap-3 sm:grid-cols-2">
                    <Field label={t.finance_catalog_valid_from} htmlFor="tax-edit-valid-from">
                      <Input
                        id="tax-edit-valid-from"
                        type="date"
                        value={taxEditForm.validFrom}
                        onChange={(event) =>
                          setTaxEditForm((current) => ({
                            ...current,
                            validFrom: event.target.value,
                          }))
                        }
                        className={inputClass}
                        disabled={taxEditBusy}
                      />
                    </Field>
                    <Field label={t.finance_catalog_valid_to} htmlFor="tax-edit-valid-to">
                      <Input
                        id="tax-edit-valid-to"
                        type="date"
                        value={taxEditForm.validTo}
                        onChange={(event) =>
                          setTaxEditForm((current) => ({
                            ...current,
                            validTo: event.target.value,
                          }))
                        }
                        className={inputClass}
                        disabled={taxEditBusy}
                      />
                    </Field>
                    <label className="flex items-center gap-2 rounded-lg bg-muted/20 px-3 py-2 text-sm text-muted-foreground">
                      <input
                        type="checkbox"
                        checked={taxEditForm.isDefault}
                        onChange={(event) =>
                          setTaxEditForm((current) => ({
                            ...current,
                            isDefault: event.target.checked,
                          }))
                        }
                        disabled={taxEditBusy}
                      />
                      {t.finance_catalog_default_profile}
                    </label>
                    <label className="flex items-center gap-2 rounded-lg bg-muted/20 px-3 py-2 text-sm text-muted-foreground">
                      <input
                        type="checkbox"
                        checked={taxEditForm.isActive}
                        onChange={(event) =>
                          setTaxEditForm((current) => ({
                            ...current,
                            isActive: event.target.checked,
                          }))
                        }
                        disabled={taxEditBusy}
                      />
                      {t.finance_catalog_active}
                    </label>
                  </div>
                </Section>

                <Section icon={NotebookPen} title={t.finance_catalog_tax_profile_notes}>
                  <Field
                    label={t.finance_catalog_description_label}
                    htmlFor="tax-edit-profile-description"
                  >
                    <textarea
                      id="tax-edit-profile-description"
                      value={taxEditForm.description}
                      onChange={(event) =>
                        setTaxEditForm((current) => ({
                          ...current,
                          description: event.target.value,
                        }))
                      }
                      className={textareaClass}
                      rows={3}
                      disabled={taxEditBusy}
                    />
                  </Field>
                  <Field label={lang === "de" ? "Befreiungsgrund (für Dokumente)" : "Основание освобождения (для документов)"} htmlFor="tax-edit-profile-exemption-reason">
                    <Input
                      id="tax-edit-profile-exemption-reason"
                      value={taxEditForm.exemptionReason}
                      onChange={(event) => setTaxEditForm((current) => ({ ...current, exemptionReason: event.target.value }))}
                      maxLength={300}
                      disabled={taxEditBusy}
                    />
                  </Field>
                  <Field label={lang === "de" ? "VATEX-Code" : "Код VATEX"} htmlFor="tax-edit-profile-exemption-code">
                    <Input
                      id="tax-edit-profile-exemption-code"
                      value={taxEditForm.exemptionReasonCode}
                      onChange={(event) => setTaxEditForm((current) => ({ ...current, exemptionReasonCode: event.target.value }))}
                      placeholder="VATEX-EU-132"
                      maxLength={32}
                      disabled={taxEditBusy}
                    />
                  </Field>
                </Section>
              </div>
            </AdminSheetScaffold>
          </form>
        </SheetContent>
      </Sheet>

      <Sheet
        dirty={agencyServiceForm.id ? agencyFormDirty : undefined}
        requireChanges={Boolean(agencyServiceForm.id)}
        open={agencyServiceFormOpen && canManageTaxProfiles}
        onOpenChange={(open) => {
          if (!open) closeAgencyServiceForm();
        }}
      >
        <SheetContent
          side="right"
          className="w-full border-l border-border p-0 sm:max-w-[840px]"
        >
          <form className="flex h-full min-h-0 flex-col" onSubmit={handleSaveAgencyService}>
            <AdminSheetScaffold
              icon={BriefcaseBusiness}
              title={
                agencyServiceForm.id
                  ? t.revenue_agency_service_edit_title
                  : t.revenue_agency_service_new_title
              }
              footer={
                agencyServiceForm.id ? (
                  <SheetActionsFooter noChangesHint={!agencyServiceBusy}>
                    <div className="flex w-full flex-wrap items-center justify-between gap-2 pb-[max(0.25rem,var(--safe-area-bottom))]">
                      <Button
                        type="button"
                        variant="ghost"
                        className="min-h-9 rounded-lg text-destructive hover:bg-destructive/10 hover:text-destructive pointer-coarse:min-h-11"
                        disabled={agencyServiceBusy}
                        onClick={() => setAgencyServiceDeleteConfirmOpen(true)}
                      >
                        <Trash2 className="size-4" />
                        {(selectedAgencyService?.usage_count ?? 0) > 0
                          ? t.common_archive
                          : t.common_delete}
                      </Button>
                      <div className="flex flex-wrap items-center gap-2">
                        <Button
                          type="button"
                          variant="outline"
                          className="min-h-9 rounded-lg pointer-coarse:min-h-11"
                          disabled={agencyServiceBusy}
                          onClick={closeAgencyServiceForm}
                        >
                          {t.common_cancel}
                        </Button>
                        <Button
                          type="submit"
                          className="min-h-9 rounded-lg pointer-coarse:min-h-11"
                          disabled={agencyServiceBusy}
                        >
                          {t.revenue_agency_service_save}
                        </Button>
                      </div>
                    </div>
                  </SheetActionsFooter>
                ) : (
                  <SheetFormFooter
                    cancelLabel={t.common_cancel}
                    submitLabel={t.revenue_agency_service_create}
                    submitting={agencyServiceBusy}
                    onCancel={closeAgencyServiceForm}
                  />
                )
              }
            >
              <div className="space-y-3 rounded-xl p-4">
                {agencyServiceError ? (
                  <Banner tone="error" withIcon>
                    {agencyServiceError}
                  </Banner>
                ) : null}

                <Section icon={FileText} title={t.revenue_common_basic_data}>
                  <div className="grid gap-3 sm:grid-cols-2">
                    <div className="sm:col-span-2">
                      <Field label={t.revenue_agency_service_service_name}>
                        <Input
                          required
                          value={agencyServiceForm.serviceName}
                          onChange={(event) =>
                            setAgencyServiceForm((current) => ({
                              ...current,
                              serviceName: event.target.value,
                            }))
                          }
                          className={inputClass}
                          disabled={agencyServiceBusy}
                        />
                      </Field>
                    </div>
                    <Field label={t.revenue_agency_service_unit_label}>
                      <Input
                        value={agencyServiceForm.unitLabel}
                        onChange={(event) =>
                          setAgencyServiceForm((current) => ({
                            ...current,
                            unitLabel: event.target.value,
                          }))
                        }
                        className={inputClass}
                        disabled={agencyServiceBusy}
                      />
                    </Field>
                    <Field label={t.revenue_agency_service_currency}>
                      <Input
                        value={agencyServiceForm.currency}
                        onChange={(event) =>
                          setAgencyServiceForm((current) => ({
                            ...current,
                            currency: event.target.value,
                          }))
                        }
                        className={inputClass}
                        disabled={agencyServiceBusy}
                      />
                    </Field>
                    <div className="sm:col-span-2">
                      <Field label={lang === "de" ? "Systemzuordnung" : "Системное назначение"}>
                        <NativeComboboxSelect
                          aria-label={lang === "de" ? "Systemzuordnung" : "Системное назначение"}
                          data-testid="agency-service-system-assignment"
                          value={agencyServiceSystemAssignmentValue(agencyServiceForm.serviceKey)}
                          onChange={(event) => {
                            const next = (event.target.value ?? "") as SystemAgencyServiceAssignment;
                            setAgencyServiceForm((current) => ({
                              ...current,
                              serviceKey: applyAgencyServiceSystemAssignment(
                                agencyServiceForm.id ? initialAgencyForm?.serviceKey : "",
                                next,
                              ),
                            }));
                          }}
                          className={selectClass}
                          disabled={agencyServiceBusy}
                        >
                          <option value="">
                            {lang === "de" ? "Standardleistung (keine Systemzuordnung)" : "Обычная услуга (без системного назначения)"}
                          </option>
                          <option value="interpreter_hours">
                            {lang === "de"
                              ? "Dolmetscherbetreuung – automatische Stundenabrechnung"
                              : "Услуги переводчика — автосписание часов из отчётов"}
                          </option>
                          <option value="treatment_organization">
                            {lang === "de"
                              ? "Behandlungsorganisation"
                              : "Организация лечения / приёма"}
                          </option>
                        </NativeComboboxSelect>
                        <p className="text-xs text-muted-foreground">
                          {lang === "de"
                            ? "Verbindet diese Leistung mit automatischen Abrechnungsabläufen (z. B. Dolmetscherstunden aus Einsatzberichten)."
                            : "Связывает услугу с автоматическим учётом (например, списанием часов переводчика из отчётов)."}
                        </p>
                      </Field>
                    </div>
                  </div>
                </Section>

                <Section icon={BadgeEuro}
                  title={t.finance_catalog_package_pricing}
                  accessory={
                    selectedAgencyService ? (
                      <Button
                        type="button"
                        className="h-9 rounded-lg"
                        onClick={() => openAgencyServicePriceVersion(selectedAgencyService)}
                        disabled={agencyServiceBusy}
                      >
                        <BadgeEuro className="size-4" />
                        {t.finance_catalog_add_price_version}
                      </Button>
                    ) : null
                  }
                >
                  {selectedAgencyService ? (
                    <div>
                      <DataTable
                        rows={selectedAgencyServicePrices}
                        columns={selectedAgencyServicePriceColumns}
                        rowId={(version) => version.id || "catalog-current-price"}
                        density="compact"
                        storageKey="finance-catalog-agency-price-list"
                        mobilePrimaryColumnId="name"
                        mobileDetailColumnIds={["unit_price", "vat_rate", "period", "status"]}
                        rowActionsAlwaysVisible
                        rowActionsLabel={<span className="sr-only">{t.table_actions}</span>}
                        rowActionsWidth={44}
                        rowActions={(version) => (
                          <Button
                            type="button"
                            variant="ghost"
                            size="icon-sm"
                            className="size-9 rounded-full text-muted-foreground hover:text-foreground pointer-coarse:size-11 lg:pointer-fine:size-7"
                            onClick={() =>
                              openAgencyServicePriceVersion(selectedAgencyService, version)
                            }
                            aria-label={t.finance_catalog_edit_price_version}
                            title={t.finance_catalog_edit_price_version}
                          >
                            <Pencil className="size-3.5" />
                          </Button>
                        )}
                        footer={
                          <span className="tabular-nums">
                            {selectedAgencyServicePrices.length}
                          </span>
                        }
                      />
                    </div>
                  ) : (
                    <div className="grid gap-3 sm:grid-cols-2">
                      <Field label={t.revenue_agency_service_unit_price}>
                        <MoneyInput
                          required
                          allowZero
                          value={agencyServiceForm.unitPrice}
                          onChange={(event) =>
                            setAgencyServiceForm((current) => ({
                              ...current,
                              unitPrice: event.target.value,
                            }))
                          }
                          className={inputClass}
                          disabled={agencyServiceBusy}
                        />
                      </Field>
                      <Field label={t.revenue_agency_service_vat_percent}>
                        <Input
                          type="number"
                          {...numberValidityProps(lang)}
                          min="0"
                          max="100"
                          step="0.01"
                          value={agencyServiceForm.vatRate}
                          onChange={(event) =>
                            setAgencyServiceForm((current) => ({
                              ...current,
                              vatRate: event.target.value,
                            }))
                          }
                          className={inputClass}
                          disabled={agencyServiceBusy}
                        />
                      </Field>
                    </div>
                  )}
                </Section>

                <Section icon={CalendarRange} title={t.revenue_common_validity_period}>
                  <div className="grid gap-3 sm:grid-cols-2">
                    <Field label={t.finance_catalog_valid_from}>
                      <Input
                        required
                        type="date"
                        value={agencyServiceForm.validFrom}
                        onChange={(event) =>
                          setAgencyServiceForm((current) => ({
                            ...current,
                            validFrom: event.target.value,
                          }))
                        }
                        className={inputClass}
                        disabled={agencyServiceBusy}
                      />
                    </Field>
                    <Field label={t.finance_catalog_valid_to}>
                      <Input
                        type="date"
                        value={agencyServiceForm.validTo}
                        onChange={(event) =>
                          setAgencyServiceForm((current) => ({
                            ...current,
                            validTo: event.target.value,
                          }))
                        }
                        className={inputClass}
                        disabled={agencyServiceBusy}
                      />
                    </Field>
                    <label className="flex items-center gap-2 rounded-lg bg-muted/20 px-3 py-2 text-sm text-muted-foreground">
                      <input
                        type="checkbox"
                        checked={agencyServiceForm.isActive}
                        onChange={(event) =>
                          setAgencyServiceForm((current) => ({
                            ...current,
                            isActive: event.target.checked,
                          }))
                        }
                        disabled={agencyServiceBusy}
                      />
                      {t.revenue_agency_service_active_hint}
                    </label>
                  </div>
                </Section>

                <Section icon={FilePenLine} title={t.revenue_agency_service_description_status}>
                  <div className="space-y-2 rounded-lg border border-border bg-muted/20 p-3 text-xs">
                    <dl className="grid gap-2 sm:grid-cols-2 lg:grid-cols-3">
                      {[
                        ["[Fachrichtung 1]", lang === "de" ? "Ausgewählte Fachrichtungen (auch 2, 3, n, n+1)" : "Выбранные специализации (также 2, 3, n, n+1)"],
                        ["[Datum Beginn]", lang === "de" ? "Programmbeginn" : "Начало программы"],
                        ["[Datum Ende]", lang === "de" ? "Programmende" : "Окончание программы"],
                      ].map(([token, meaning]) => (
                        <div key={token} className="space-y-1">
                          <dt className="font-mono text-[var(--brand)]">{token}</dt>
                          <dd className="text-muted-foreground">{meaning}</dd>
                        </div>
                      ))}
                    </dl>
                  </div>
                  <ServiceDescriptionEditor
                    items={serviceDescriptionItems(agencyServiceForm.descriptionItems, agencyServiceForm.description)}
                    onChange={(descriptionItems) => setAgencyServiceForm((current) => ({
                      ...current, descriptionItems, description: serviceDescriptionText(descriptionItems),
                    }))}
                    lang={lang}
                    disabled={agencyServiceBusy}
                  />
                </Section>
              </div>
            </AdminSheetScaffold>
          </form>
        </SheetContent>
      </Sheet>

      <DirtyDismissConfirmDialog
        open={agencyServiceDeleteConfirmOpen}
        destructive
        title={t.finance_catalog_remove_agency_service_title}
        message={
          (selectedAgencyService?.usage_count ?? 0) > 0
            ? t.finance_catalog_archive_agency_service_message
            : t.finance_catalog_delete_agency_service_message
        }
        cancelLabel={t.common_cancel}
        confirmLabel={
          (selectedAgencyService?.usage_count ?? 0) > 0
            ? t.common_archive
            : t.common_delete
        }
        confirmDisabled={agencyServiceBusy}
        onCancel={() => setAgencyServiceDeleteConfirmOpen(false)}
        onConfirm={() => void handleRemoveAgencyService()}
      />

      <DirtyDismissConfirmDialog
        open={taxProfileRemoveConfirmOpen}
        destructive
        title={t.finance_catalog_remove_tax_profile_title}
        message={
          taxProfileUsed
            ? t.finance_catalog_archive_tax_profile_message
            : t.finance_catalog_delete_tax_profile_message
        }
        cancelLabel={t.common_cancel}
        confirmLabel={taxProfileUsed ? t.common_archive : t.common_delete}
        confirmDisabled={taxEditBusy}
        onCancel={() => setTaxProfileRemoveConfirmOpen(false)}
        onConfirm={() => void handleRemoveTaxProfile()}
      />

      <DirtyDismissConfirmDialog
        open={packageRemoveConfirmOpen}
        destructive
        title={t.finance_catalog_remove_package_title}
        message={
          packageUsed
            ? t.finance_catalog_archive_package_message
            : t.finance_catalog_delete_package_message
        }
        cancelLabel={t.common_cancel}
        confirmLabel={packageUsed ? t.common_archive : t.common_delete}
        confirmDisabled={packageBusy}
        onCancel={() => setPackageRemoveConfirmOpen(false)}
        onConfirm={() => void handleRemoveServicePackage()}
      />

      <Sheet
        dirty={packageForm.id ? packageFormDirty : undefined}
        requireChanges={Boolean(packageForm.id)}
        open={packageFormOpen && canManageTaxProfiles}
        onOpenChange={(open) => {
          if (!open) closePackageForm();
        }}
      >
        <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-[840px]">
          <form className="flex h-full min-h-0 flex-col" onSubmit={handleSaveServicePackage}>
            <AdminSheetScaffold
              icon={Boxes}
              title={
                packageForm.id
                  ? t.finance_catalog_edit_package
                  : t.finance_catalog_create_package
              }
              footer={
                <SheetFormFooter
                  cancelLabel={t.common_cancel}
                  submitLabel={
                    packageForm.id
                      ? t.finance_catalog_save_package
                      : t.finance_catalog_create_package
                  }
                  submitting={packageBusy}
                  onCancel={closePackageForm}
                  secondaryAction={
                    packageForm.id ? (
                      <Button
                        type="button"
                        variant="ghost"
                        className="h-9 rounded-lg text-destructive hover:bg-destructive/10 hover:text-destructive"
                        disabled={packageBusy}
                        data-testid="package-remove"
                        onClick={() => setPackageRemoveConfirmOpen(true)}
                      >
                        <Trash2 className="size-4" />
                        {packageUsed ? t.common_archive : t.common_delete}
                      </Button>
                    ) : null
                  }
                />
              }
            >
              <div className="space-y-3 rounded-xl p-4">
                {packageError ? (
                  <Banner tone="error" withIcon>
                    {packageError}
                  </Banner>
                ) : null}

                <Section icon={Package} title={t.finance_catalog_package_basics}>
                  <div className="grid gap-3 sm:grid-cols-2">
                    <Field label={t.finance_catalog_package_key} htmlFor="package-key">
                      <Input
                        id="package-key"
                        value={packageForm.packageKey}
                        onChange={(event) =>
                          setPackageForm((current) => ({
                            ...current,
                            packageKey: event.target.value,
                          }))
                        }
                        className={inputClass}
                        disabled={packageBusy}
                        placeholder={t.uiText.finance_catalog_package_key_placeholder}
                      />
                    </Field>
                    <Field label={t.finance_catalog_name} htmlFor="package-name">
                      <Input
                        id="package-name"
                        value={packageForm.name}
                        onChange={(event) =>
                          setPackageForm((current) => ({ ...current, name: event.target.value }))
                        }
                        className={inputClass}
                        disabled={packageBusy}
                      />
                    </Field>
                  </div>
                </Section>

                <Section icon={BadgeEuro}
                  title={t.finance_catalog_package_pricing}
                  accessory={
                    selectedServicePackage ? (
                      <Button
                        type="button"
                        className="h-9 rounded-lg"
                        onClick={() => openServicePackagePriceVersion(selectedServicePackage)}
                        disabled={packageBusy}
                      >
                        <BadgeEuro className="size-4" />
                        {t.finance_catalog_add_price_version}
                      </Button>
                    ) : null
                  }
                >
                  {selectedServicePackage ? (
                    <div>
                      <DataTable
                        rows={selectedServicePackagePrices}
                        columns={selectedServicePackagePriceColumns}
                        rowId={(version) => version.id || "package-current-price"}
                        density="compact"
                        storageKey="finance-catalog-package-price-list"
                        mobilePrimaryColumnId="name"
                        mobileDetailColumnIds={["net", "vat", "gross", "period", "status"]}
                        rowActionsAlwaysVisible
                        rowActionsLabel={<span className="sr-only">{t.table_actions}</span>}
                        rowActionsWidth={44}
                        rowActions={(version) => (
                          <Button
                            type="button"
                            variant="ghost"
                            size="icon-sm"
                            className="size-9 rounded-full text-muted-foreground hover:text-foreground pointer-coarse:size-11 lg:pointer-fine:size-7"
                            onClick={() =>
                              openServicePackagePriceVersion(selectedServicePackage, version)
                            }
                            aria-label={t.finance_catalog_edit_price_version}
                            title={t.finance_catalog_edit_price_version}
                          >
                            <Pencil className="size-3.5" />
                          </Button>
                        )}
                        footer={
                          <span className="tabular-nums">
                            {selectedServicePackagePrices.length}
                          </span>
                        }
                      />
                    </div>
                  ) : (
                    <div className="grid gap-3 sm:grid-cols-2">
                      <Field label={t.finance_catalog_base_net_price} htmlFor="package-base-price">
                        <MoneyInput
                          id="package-base-price"
                          allowZero
                          value={packageForm.basePriceNet}
                          onChange={(event) =>
                            setPackageForm((current) => ({
                              ...current,
                              basePriceNet: event.target.value,
                            }))
                          }
                          className={inputClass}
                          disabled={packageBusy}
                        />
                      </Field>
                      <Field
                        label={t.finance_catalog_package_vat_profile}
                        htmlFor="package-tax-profile"
                      >
                        <NativeComboboxSelect
                          id="package-tax-profile"
                          value={packageForm.taxProfileId || "__none__"}
                          onChange={(event) =>
                            setPackageForm((current) => ({
                              ...current,
                              taxProfileId:
                                event.target.value === "__none__" ? "" : event.target.value,
                            }))
                          }
                          className={selectClass}
                          disabled={packageBusy}
                        >
                          <option value="__none__">{t.finance_catalog_no_vat_profile}</option>
                          {selectableTaxProfiles(taxProfiles, packageForm.taxProfileId).map((profile) => (
                            <option key={profile.id} value={profile.id}>
                              {taxProfileLabel(profile.name, profile.profile_key)} ({String(profile.vat_rate).replace(".", ",")} %)
                            </option>
                          ))}
                        </NativeComboboxSelect>
                      </Field>
                      <Field label={t.finance_catalog_currency} htmlFor="package-currency">
                        <Input
                          id="package-currency"
                          value={packageForm.currency}
                          onChange={(event) =>
                            setPackageForm((current) => ({
                              ...current,
                              currency: event.target.value,
                            }))
                          }
                          className={inputClass}
                          disabled={packageBusy}
                        />
                      </Field>
                    </div>
                  )}
                </Section>

                <Section icon={CalendarDays} title={t.finance_catalog_package_validity}>
                  <div className="grid gap-3 sm:grid-cols-2">
                    <Field label={t.finance_catalog_valid_from} htmlFor="package-valid-from">
                      <Input
                        id="package-valid-from"
                        type="date"
                        value={packageForm.validFrom}
                        onChange={(event) =>
                          setPackageForm((current) => ({
                            ...current,
                            validFrom: event.target.value,
                          }))
                        }
                        className={inputClass}
                        disabled={packageBusy}
                      />
                    </Field>
                    <Field label={t.finance_catalog_valid_to} htmlFor="package-valid-to">
                      <Input
                        id="package-valid-to"
                        type="date"
                        value={packageForm.validTo}
                        onChange={(event) =>
                          setPackageForm((current) => ({
                            ...current,
                            validTo: event.target.value,
                          }))
                        }
                        className={inputClass}
                        disabled={packageBusy}
                      />
                    </Field>
                    <label className="flex items-center gap-2 rounded-lg bg-muted/20 px-3 py-2 text-sm text-muted-foreground">
                      <input
                        type="checkbox"
                        checked={packageForm.isActive}
                        onChange={(event) =>
                          setPackageForm((current) => ({
                            ...current,
                            isActive: event.target.checked,
                          }))
                        }
                        disabled={packageBusy}
                      />
                      {t.finance_catalog_active}
                    </label>
                  </div>
                </Section>

                <Section icon={StickyNote} title={t.finance_catalog_package_notes}>
                  <Field label={t.finance_catalog_description_label} htmlFor="package-description">
                    <textarea
                      id="package-description"
                      value={packageForm.description}
                      onChange={(event) =>
                        setPackageForm((current) => ({
                          ...current,
                          description: event.target.value,
                        }))
                      }
                      className={textareaClass}
                      rows={3}
                      disabled={packageBusy}
                    />
                  </Field>
                </Section>

                <Section icon={ListTree} title={t.finance_catalog_included_items}>
                  <div className="space-y-3">
                    <div className="flex flex-wrap items-center justify-end gap-3">
                      <div className="flex w-full flex-wrap items-center justify-end gap-2">
                        <NativeComboboxSelect
                          value="__select_existing__"
                          onChange={(event) => {
                            if (event.target.value !== "__select_existing__") {
                              addAgencyServiceToPackage(event.target.value);
                            }
                          }}
                          className={cn(selectClass, "min-h-9 w-full min-w-0 pointer-coarse:min-h-11 sm:w-auto sm:min-w-64 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
                          disabled={packageBusy || agencyServices.length === 0}
                        >
                          <option value="__select_existing__">
                            {t.finance_catalog_add_existing_item}
                          </option>
                          {agencyServices.map((service) => (
                            <option key={service.id} value={service.id}>
                              {agencyServiceNameLabel(
                                service.service_key,
                                service.service_name,
                                t,
                              )}{" "}
                              / {valueToInput(service.vat_rate) || "0"}%
                            </option>
                          ))}
                        </NativeComboboxSelect>
                        <Button
                          type="button"
                          className={createButtonClassName}
                          onClick={() =>
                            setPackageForm((current) => ({
                              ...current,
                              items: [...current.items, blankPackageItem()],
                            }))
                          }
                          disabled={packageBusy}
                        >
                          <Plus className="size-4" />
                          {t.finance_catalog_add_item}
                        </Button>
                      </div>
                    </div>
                    {packageForm.items.map((item, index) => (
                      <div
                        key={item.formKey}
                        className="rounded-xl border border-border bg-card p-4 shadow-xs"
                      >
                        <div className="grid gap-3 sm:grid-cols-2">
                          <Field label={t.revenue_agency_service_catalog_items}>
                            <NativeComboboxSelect
                              value={item.agencyServiceId || "__manual__"}
                              onChange={(event) =>
                                applyAgencyServiceToPackageItem(
                                  index,
                                  event.target.value === "__manual__"
                                    ? ""
                                    : event.target.value,
                                )
                              }
                              className={selectClass}
                              disabled={packageBusy}
                            >
                              <option value="__manual__">{t.common_not_set}</option>
                              {agencyServices.map((service) => (
                                <option key={service.id} value={service.id}>
                                  {agencyServiceNameLabel(
                                    service.service_key,
                                    service.service_name,
                                    t,
                                  )}{" "}
                                  / {valueToInput(service.vat_rate) || "0"}%
                                </option>
                              ))}
                            </NativeComboboxSelect>
                          </Field>
                          <Field label={t.finance_catalog_description_label}>
                            <Input
                              value={item.description}
                              onChange={(event) =>
                                updatePackageItem(index, { description: event.target.value })
                              }
                              className={inputClass}
                              disabled={packageBusy}
                            />
                          </Field>
                          <Field label={t.finance_catalog_included_quantity}>
                            <Input
                              value={item.includedQuantity}
                              onChange={(event) =>
                                updatePackageItem(index, {
                                  includedQuantity: event.target.value,
                                })
                              }
                              className={inputClass}
                              disabled={packageBusy}
                            />
                          </Field>
                          <Field label={t.finance_catalog_unit_label}>
                            <Input
                              value={item.unitLabel}
                              onChange={(event) =>
                                updatePackageItem(index, { unitLabel: event.target.value })
                              }
                              className={inputClass}
                              disabled={packageBusy}
                            />
                          </Field>
                          <Field label={t.finance_catalog_package_item_pricing_mode}>
                            <NativeComboboxSelect
                              value={item.pricingMode}
                              onChange={(event) =>
                                setPackageItemPricingMode(
                                  index,
                                  event.target.value as PackageItemPricingMode,
                                )
                              }
                              className={selectClass}
                              disabled={packageBusy}
                            >
                              <option value="automatic">
                                {t.finance_catalog_package_item_pricing_automatic}
                              </option>
                              <option value="specific" disabled={!item.agencyServiceId}>
                                {t.finance_catalog_package_item_pricing_specific}
                              </option>
                              <option value="manual">
                                {t.finance_catalog_package_item_pricing_manual}
                              </option>
                            </NativeComboboxSelect>
                          </Field>
                          {item.pricingMode === "specific" ? (
                            <Field label={t.finance_catalog_package_item_specific_price}>
                              <NativeComboboxSelect
                                value={item.agencyServicePriceVersionId}
                                onChange={(event) =>
                                  updatePackageItem(index, {
                                    agencyServicePriceVersionId: event.target.value,
                                  })
                                }
                                className={selectClass}
                                disabled={packageBusy || !item.agencyServiceId}
                              >
                                <option value="">
                                  {t.finance_catalog_package_item_choose_price}
                                </option>
                                {packageItemSelectablePriceVersions(
                                  agencyServices.find(
                                    (service) => service.id === item.agencyServiceId,
                                  ),
                                  packageForm.currency,
                                  packageForm.validFrom || todayInputDate(),
                                ).map((version) => {
                                  const isRecommended =
                                    recommendedPackageItemPriceVersion(
                                      agencyServices.find(
                                        (service) => service.id === item.agencyServiceId,
                                      ),
                                      packageForm.validFrom || todayInputDate(),
                                      packageForm.currency,
                                    )?.id === version.id;
                                  return (
                                    <option key={version.id} value={version.id}>
                                      {priceVersionDisplayName(version) || t.finance_catalog_price_name} ·{" "}
                                      {formatMoney(
                                        version.unit_price as string | number,
                                        version.currency,
                                      )} · {catalogDate(version.valid_from)} —{" "}
                                      {version.valid_to ? catalogDate(version.valid_to) : t.finance_catalog_open_ended}
                                      {isRecommended
                                        ? ` · ${t.finance_catalog_package_item_recommended}`
                                        : ""}
                                    </option>
                                  );
                                })}
                              </NativeComboboxSelect>
                            </Field>
                          ) : null}
                          {item.pricingMode === "manual" ? (
                            <Field label={t.finance_catalog_overage_net_price}>
                              <MoneyInput
                                allowZero
                                value={item.overageUnitPriceNet}
                                onChange={(event) =>
                                  updatePackageItem(index, {
                                    overageUnitPriceNet: event.target.value,
                                  })
                                }
                                className={inputClass}
                                disabled={packageBusy}
                              />
                            </Field>
                          ) : null}
                          <Field label={t.finance_catalog_item_vat_profile}>
                            <NativeComboboxSelect
                              value={item.taxProfileId || "__none__"}
                              onChange={(event) =>
                                updatePackageItem(index, {
                                  taxProfileId:
                                    event.target.value === "__none__" ? "" : event.target.value,
                                })
                              }
                              className={selectClass}
                              disabled={packageBusy}
                            >
                              <option value="__none__">
                                {t.finance_catalog_use_package_default_vat}
                              </option>
                              {selectableTaxProfiles(taxProfiles, item.taxProfileId).map((profile) => (
                                <option key={profile.id} value={profile.id}>
                                  {taxProfileLabel(profile.name, profile.profile_key)} ({String(profile.vat_rate).replace(".", ",")} %)
                                </option>
                              ))}
                            </NativeComboboxSelect>
                          </Field>
                          <label className="flex items-center gap-2 rounded-lg bg-muted/20 px-3 py-2 text-sm text-muted-foreground">
                            <input
                              type="checkbox"
                              checked={item.requiresPatientApproval}
                              onChange={(event) =>
                                updatePackageItem(index, {
                                  requiresPatientApproval: event.target.checked,
                                })
                              }
                              disabled={packageBusy}
                            />
                            {t.finance_catalog_approval_required}
                          </label>
                        </div>
                        <div className="mt-4 flex justify-end border-t border-border/70 pt-3">
                          <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            className="h-8 rounded-lg text-rose-700 hover:bg-rose-50 hover:text-rose-700"
                            onClick={() => removePackageItem(index)}
                            disabled={packageBusy}
                          >
                            <Trash2 className="size-4" />
                            {t.common_remove}
                          </Button>
                        </div>
                      </div>
                    ))}
                  </div>
                </Section>
              </div>
            </AdminSheetScaffold>
          </form>
        </SheetContent>
      </Sheet>
    </div>
  );
}

export function FinanceCatalogPage(...args: Parameters<typeof useFinanceCatalogPageContent>) {
  const { user } = useAuth();
  const content = useFinanceCatalogPageContent(...args);
  return <ReadOnlyScope active={!hasCapability(user, "company_finance.edit")}>{content}</ReadOnlyScope>;
}
