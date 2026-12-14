import type {
  AgencyServiceItem,
  AgencyServicePriceVersion,
} from "@/pages/contracts/model/types";

export type TaxProfile = {
  id: string;
  profile_key: string;
  name: string;
  description?: string | null;
  exemption_reason?: string | null;
  exemption_reason_code?: string | null;
  vat_rate: string;
  vat_category: string;
  is_default: boolean;
  is_active: boolean;
  valid_from: string;
  valid_to?: string | null;
  usage_count?: number;
  is_system?: boolean;
};

export type CatalogTaxProfile = {
  catalog_id: string;
  service_key: string;
  service_name: string;
  vat_rate: string;
  effective_vat_rate?: string | null;
  vat_source: string;
  tax_profile_id?: string | null;
  tax_profile_key?: string | null;
  tax_profile_name?: string | null;
  tax_profile_vat_rate?: string | null;
};

export type AgencyServiceRemovalResult = {
  ok: boolean;
  action: "archived" | "deleted";
  usage_count: number;
};

export type ServicePackagePriceVersion = {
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

export type ServicePackageItem = {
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

export type ServicePackage = {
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
  usage_count?: number;
};

export type CatalogRemovalResult = {
  ok: boolean;
  action: "archived" | "deleted";
  usage_count: number;
};

export type PriceVersionKind = "agency-service" | "service-package";

export type PriceVersionForm = {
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
  baseline?: string;
};

export type PackageItemPricingMode = "automatic" | "specific" | "manual";

export type TaxProfileForm = {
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

export type ServicePackageItemForm = {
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

export type ServicePackageForm = {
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

export type PricePeriod = {
  valid_from: string;
  valid_to?: string | null;
};

export type AgencyServicePackageUsage = {
  id: string;
  packageKey: string;
  name: string;
  isActive: boolean;
};

export type AgencyServiceValidationMessages = {
  required: string;
  unitPrice: string;
  vatRate: string;
};

export const SYSTEM_AGENCY_SERVICE_KEYS = [
  "interpreter_hours",
  "treatment_organization",
] as const;

export type SystemAgencyServiceAssignment =
  | ""
  | (typeof SYSTEM_AGENCY_SERVICE_KEYS)[number];

export type PackageTableRow = {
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

export type AgencyServiceTableRow = {
  rowId: string;
  kind: "service" | "price";
  service: AgencyServiceItem;
  version?: AgencyServicePriceVersion;
};
