import { actorRole, hasCapability, type Actor } from "@/lib/permissions";
import type {
  ProviderFilters,
  ProviderPermissions,
  ProviderSummary,
  ProviderType,
} from "../types";

export const DEFAULT_FILTERS: ProviderFilters = {
  search: "",
  providerType: "",
  activeOnly: "true",
  city: "",
  country: "",
  fachbereich: "",
  specializations: "",
  doctorName: "",
  doctorFachbereich: "",
  serviceName: "",
  hasContract: "",
  ratingGte: "",
  taxonomyNodeId: "",
  taxonomyAttributeKey: "",
  taxonomyAttributeValue: "",
  internalRatingGte: "",
  insuranceProvider: "",
};

export function providerPermissions(actor?: Actor): ProviderPermissions {
  const canEdit = hasCapability(actor, "providers.edit");
  const canManageRegistry = hasCapability(actor, "providers.registry");
  return {
    canViewPage: hasCapability(actor, "providers.view"),
    canCreateProvider: canEdit,
    canEditProvider: canEdit,
    canManageRegistry,
    forceNonMedical: canEdit && !canManageRegistry,
  };
}

const PROVIDER_DOCUMENT_LIST_ROLES = new Set([
  "ceo",
  "ceo_assistant",
  "patient_manager",
  "concierge",
  "billing",
  "sales",
]);

export function canListProviderDocuments(actor: Actor) {
  const role = actorRole(actor);
  return Boolean(role && PROVIDER_DOCUMENT_LIST_ROLES.has(role));
}

export function canManageProviderPeople(actor: Actor, providerType: ProviderType) {
  const { canEditProvider, forceNonMedical } = providerPermissions(actor);
  return canEditProvider && (!forceNonMedical || providerType === "non_medical");
}

export function parseTaxonomyAttributes(value: string) {
  try {
    const parsed = JSON.parse(value || "{}");
    if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
      return parsed as Record<string, unknown>;
    }
  } catch {
    return {};
  }
  return {};
}

export function taxonomyAttributeValue(value: string, key: string) {
  const raw = parseTaxonomyAttributes(value)[key];
  if (raw === null || raw === undefined) return "";
  if (typeof raw === "string") return raw;
  return String(raw);
}

function taxonomyAttributeFilterValueParts(key: string, raw: string | number | boolean) {
  const value = String(raw).trim();
  if (!value) return [];
  if (key !== "cuisine") return [value];
  return value
    .split(/[,./;&\n\r]+/u)
    .map((part) => part.trim())
    .filter(Boolean);
}

export function taxonomyAttributeValueOptions(
  providers: readonly ProviderSummary[],
  key: string,
) {
  const attributeKey = key.trim();
  if (!attributeKey) return [];

  const seen = new Set<string>();
  const values: string[] = [];
  const addValue = (raw: unknown) => {
    if (Array.isArray(raw)) {
      for (const item of raw) addValue(item);
      return;
    }
    if (
      typeof raw !== "string" &&
      typeof raw !== "number" &&
      typeof raw !== "boolean"
    ) {
      return;
    }
    const candidates = taxonomyAttributeFilterValueParts(attributeKey, raw);
    for (const value of candidates) {
      const normalized = value.toLocaleLowerCase();
      if (seen.has(normalized)) continue;
      seen.add(normalized);
      values.push(value);
    }
  };

  for (const provider of providers) {
    addValue(provider.taxonomy_attributes?.[attributeKey]);
  }

  return values.sort((left, right) =>
    left.localeCompare(right, undefined, { sensitivity: "base" }),
  );
}

export function updateTaxonomyAttributeValue(value: string, key: string, nextValue: string) {
  const next = parseTaxonomyAttributes(value);
  if (nextValue.trim()) {
    next[key] = nextValue;
  } else {
    delete next[key];
  }
  return JSON.stringify(next, null, 2);
}

export function buildProvidersQuery(filters: ProviderFilters, forceNonMedical: boolean) {
  const params = new URLSearchParams();
  const providerType = forceNonMedical ? "non_medical" : filters.providerType;
  if (filters.search.trim()) params.set("search", filters.search.trim());
  if (providerType) params.set("provider_type", providerType);
  if (filters.activeOnly === "true") {
    params.set("active_only", "true");
  } else if (filters.activeOnly === "false") {
    params.set("is_active", "false");
  } else {
    params.set("active_only", "false");
  }
  if (filters.city.trim()) params.set("city", filters.city.trim());
  if (filters.country.trim()) params.set("country", filters.country.trim());
  if (filters.fachbereich.trim()) params.set("fachbereich", filters.fachbereich.trim());
  if (filters.specializations.trim()) params.set("specializations", filters.specializations.trim());
  if (filters.doctorName.trim()) params.set("doctor_name", filters.doctorName.trim());
  if (filters.doctorFachbereich.trim()) {
    params.set("doctor_fachbereich", filters.doctorFachbereich.trim());
  }
  if (filters.serviceName.trim()) params.set("service_name", filters.serviceName.trim());
  if (filters.hasContract) params.set("has_contract", filters.hasContract);
  if (filters.ratingGte) params.set("rating_gte", filters.ratingGte);
  if (filters.taxonomyNodeId.trim()) params.set("taxonomy_node_id", filters.taxonomyNodeId.trim());
  if (filters.taxonomyAttributeKey.trim()) {
    params.set("taxonomy_attribute_key", filters.taxonomyAttributeKey.trim());
  }
  if (filters.taxonomyAttributeValue.trim()) {
    params.set("taxonomy_attribute_value", filters.taxonomyAttributeValue.trim());
  }
  if (filters.internalRatingGte) params.set("internal_rating_gte", filters.internalRatingGte);
  if (filters.insuranceProvider.trim()) {
    params.set("insurance_provider", filters.insuranceProvider.trim());
  }
  const query = params.toString();
  return query ? `/providers?${query}` : "/providers";
}

export function buildProviderAttributeValueOptionsQuery(
  filters: ProviderFilters,
  forceNonMedical: boolean,
) {
  if (!filters.taxonomyAttributeKey.trim()) return "";
  return buildProvidersQuery(
    {
      ...filters,
      taxonomyAttributeValue: "",
    },
    forceNonMedical,
  );
}
