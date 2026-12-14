import { dateKeyToDate, formatAppDate, formatAppDateTime } from "@/lib/app-time-zone";
import {
  formatEnumLabelFromKeys,
  getLang,
  t as translateCatalog,
  type TranslationKey,
  useLanguageBound,
} from "@/lib/i18n";
import type {
  LinkedPatient,
  ProviderDetail,
  ProviderSummary,
  ServiceItem,
} from "../types";

const PROVIDER_TYPE_LABEL_KEYS = {
  medical: "providers_type_medical",
  non_medical: "providers_type_non_medical",
} satisfies Partial<Record<string, TranslationKey>>;

const PROVIDER_CODE_LABEL_KEYS = {
  appointment: "appointments_title",
  leistung: "providers_leistungen",
  concierge_service: "services_title",
  medical: "providers_type_medical",
  non_medical: "providers_type_non_medical",
  active: "common_active",
  inactive: "common_inactive",
  external: "providers_staff_external",
  unknown: "common_unknown",
  internal: "operations_status_internal",
  planned: "operations_status_planned",
  scheduled: "operations_status_planned",
  requested: "documents_requested",
  booked: "operations_status_booked",
  confirmed: "operations_status_confirmed",
  in_progress: "operations_status_in_progress",
  in_service: "operations_status_in_service",
  completed: "common_completed",
  cancelled: "invoices_workspace_status_cancelled",
  draft: "invoices_workspace_status_draft",
  delivered: "operations_status_delivered",
  approved: "operations_status_approved",
  hotel: "services_type_hotel",
  transfer: "services_type_transfer",
  vip_terminal: "services_type_vip_terminal",
  flight: "services_type_flight",
  chauffeur: "services_type_chauffeur",
  translation_support: "services_type_translation_support",
  other: "services_type_other",
  regular: "appointment_care_path_regular",
  preventive: "appointment_care_path_preventive",
  control: "appointment_care_path_control",
  followup: "appointment_care_path_followup",
  follow_up: "appointment_care_path_followup",
} satisfies Partial<Record<string, TranslationKey>>;

const DOCTOR_ROLE_LABELS: Record<string, string> = {
  clinical_director: "providers_doctor_role_clinical_director",
  chefarzt: "providers_doctor_role_chefarzt",
  oberarzt: "providers_doctor_role_oberarzt",
  facharzt: "providers_doctor_role_facharzt",
  assistenzarzt: "providers_doctor_role_assistenzarzt",
  other: "providers_doctor_role_other",
};

const DOCTOR_RELATIONSHIP_LABELS: Record<string, string> = {
  professional: "providers_relationship_professional",
  referral: "providers_relationship_referral",
  knows: "providers_relationship_knows",
  approach_via: "providers_relationship_approach_via",
  other: "providers_relationship_other",
};

const moneyFormatters = new Map<string, Intl.NumberFormat>();

function moneyFormatter(currency: string) {
  const normalizedCurrency = currency || "EUR";
  const cached = moneyFormatters.get(normalizedCurrency);
  if (cached) return cached;
  const formatter = Intl.NumberFormat("de-DE", {
    style: "currency",
    currency: normalizedCurrency,
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  });
  moneyFormatters.set(normalizedCurrency, formatter);
  return formatter;
}

export function providerLoadErrorMessage(error: unknown, localizedFallback: string) {
  const fallback = localizedFallback.trim();
  if (fallback) return fallback;
  void error;
  return translateCatalog(getLang()).common_failed_load;
}

export function providerTypeLabel(value: string, tr: Record<string, string>) {
  const translations = translateCatalog(getLang());
  return formatEnumLabelFromKeys(value, PROVIDER_TYPE_LABEL_KEYS, {
    ...translations,
    providers_type_medical:
      tr.providers_type_medical ?? translations.providers_type_medical,
    providers_type_non_medical:
      tr.providers_type_non_medical ?? translations.providers_type_non_medical,
  });
}

export function providerContractStatusLabel(
  hasContract: boolean | null | undefined,
  tr: Record<string, string>,
): string | null {
  if (typeof hasContract !== "boolean") return null;
  const translations = translateCatalog(getLang());
  return hasContract
    ? (tr.providers_contract_status_with ?? translations.providers_contract_status_with)
    : (tr.providers_contract_status_without ?? translations.providers_contract_status_without);
}

export function providerPeopleCount(provider: Pick<ProviderSummary, "provider_type" | "doctor_count" | "staff_count">) {
  return provider.provider_type === "non_medical"
    ? provider.staff_count ?? provider.doctor_count
    : provider.doctor_count;
}

export function providerPeopleCountLabel(
  provider: Pick<ProviderSummary, "provider_type">,
  tr: Record<string, string>,
) {
  return provider.provider_type === "non_medical"
    ? tr.providers_staff ?? tr.providers_people_count ?? tr.common_not_set ?? "-"
    : tr.providers_doctors ?? tr.providers_people_count ?? tr.common_not_set ?? "-";
}

export function humanizeCode(value: string) {
  const translations = translateCatalog(getLang());
  return formatEnumLabelFromKeys(value, PROVIDER_CODE_LABEL_KEYS, translations);
}

export function doctorRoleLabel(value?: string | null) {
  if (!value) return translateCatalog(getLang()).common_not_set;
  const translations = translateCatalog(getLang());
  const key = DOCTOR_ROLE_LABELS[value];
  return (key ? translations.uiText[key] : undefined) ?? humanizeCode(value);
}

export function doctorRelationshipTypeLabel(value?: string | null) {
  if (!value) return translateCatalog(getLang()).common_not_set;
  const translations = translateCatalog(getLang());
  const key = DOCTOR_RELATIONSHIP_LABELS[value];
  return (key ? translations.uiText[key] : undefined) ?? humanizeCode(value);
}

export function personGenderLabel(value?: string | null) {
  const translations = translateCatalog(getLang());
  switch (value) {
    case "male":
      return translations.gender_male;
    case "female":
      return translations.gender_female;
    default:
      return translations.common_unknown;
  }
}

export function providerOrganizationLevelLabel(value?: string | null) {
  const translations = translateCatalog(getLang());
  const key = value ? `providers_level_${value}` : "";
  return (key ? translations.uiText[key] : undefined) ?? humanizeCode(value ?? "");
}

export function compactDateTime(
  value?: string | null,
  fallback = translateCatalog(getLang()).common_not_set,
) {
  if (!value) return fallback;
  return formatAppDateTime(value) || value;
}

export function compactDate(
  value?: string | null,
  fallback = translateCatalog(getLang()).common_not_set,
) {
  if (!value) return fallback;
  return dateKeyToDate(value) ? formatAppDate(value) : value;
}

function moneyLabel(price: string, currency: string) {
  const numeric = Number.parseFloat(price);
  if (!Number.isFinite(numeric)) return `${price} ${currency}`.trim();
  try {
    return moneyFormatter(currency).format(numeric);
  } catch {
    return `${numeric.toFixed(2)} ${currency}`.trim();
  }
}

export function servicePriceLabel(service: ServiceItem) {
  if (service.price_type === "on_request") {
    return (
      service.price_note ||
      translateCatalog(getLang()).uiText.providers_price_on_request ||
      "providers_price_on_request"
    );
  }
  if (service.price_type === "range") {
    const from = moneyLabel(service.price_from ?? service.price, service.currency);
    const to = moneyLabel(service.price_to ?? service.price_from ?? service.price, service.currency);
    return from === to ? from : `${from} – ${to}`;
  }
  return moneyLabel(service.price, service.currency);
}

export function patientLabel(patient: LinkedPatient) {
  return `${patient.patient_id} · ${patient.first_name} ${patient.last_name}`;
}

export function providerMeta(provider: ProviderSummary | ProviderDetail) {
  return [provider.address_city, provider.address_country].filter(Boolean).join(", ");
}

export const PROVIDER_LIST_LANGUAGE_HELPERS = {
  doctorRelationshipTypeLabel,
  doctorRoleLabel,
  humanizeCode,
  personGenderLabel,
  providerContractStatusLabel,
  providerLoadErrorMessage,
  providerOrganizationLevelLabel,
  providerTypeLabel,
  servicePriceLabel,
};

export function useProviderListLabels() {
  return useLanguageBound(PROVIDER_LIST_LANGUAGE_HELPERS);
}
