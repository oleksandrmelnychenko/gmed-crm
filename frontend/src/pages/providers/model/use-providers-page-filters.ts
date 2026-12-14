import { useCallback, useDeferredValue, useEffect, useMemo, useState } from "react";
import type { SetURLSearchParams } from "react-router-dom";

import { readDataTableState, writeDataTableState } from "@/components/data-table/url-state";
import { useSecurePersistedState } from "@/lib/secure-persist";

import {
  DEFAULT_FILTERS,
  buildProviderAttributeValueOptionsQuery,
  buildProvidersQuery,
} from "./list-model";
import {
  DEFAULT_PROVIDER_PEOPLE_FILTERS,
  type ProviderPeopleFilters,
} from "./people-types";
import {
  PERSISTED_PROVIDER_FILTER_KEYS,
  PROVIDER_FILTER_URL_PARAMS,
  normalizeProviderPeopleFiltersForScope,
  pickPersistedProviderFilters,
  providerPeopleFiltersEqual,
  readProviderPeopleFilters,
  stripLegacyProviderTableQuery,
  type PersistedProviderFilters,
  type ProviderCatalogMode,
} from "./providers-page-helpers";
import type { ProviderFilters } from "./types";

type UseProvidersPageFiltersParams = {
  forceNonMedical: boolean;
  searchParams: URLSearchParams;
  setSearchParams: SetURLSearchParams;
};

export function useProvidersPageFilters({
  forceNonMedical,
  searchParams,
  setSearchParams,
}: UseProvidersPageFiltersParams) {
  const [catalogMode, setCatalogModeState] = useState<ProviderCatalogMode>(() =>
    searchParams.get("mode") === "people" ? "people" : "providers",
  );
  const [peopleFilters, setPeopleFilters] = useState<ProviderPeopleFilters>(() =>
    readProviderPeopleFilters(searchParams, forceNonMedical),
  );
  const [peopleVersion, setPeopleVersion] = useState(0);

  const persistedDefaults: PersistedProviderFilters = {
    ...pickPersistedProviderFilters(DEFAULT_FILTERS),
    providerType: forceNonMedical ? "non_medical" : DEFAULT_FILTERS.providerType,
  };
  const [persistedProviderFilters, setPersistedProviderFilters] =
    useSecurePersistedState<PersistedProviderFilters>(
      "providers.filters",
      persistedDefaults,
      {
        schemaVersion: 2,
        keepOnSignOut: true,
        validate: (value): value is PersistedProviderFilters =>
          Boolean(value) &&
          typeof value === "object" &&
          PERSISTED_PROVIDER_FILTER_KEYS.every(
            (key) => typeof (value as Record<string, unknown>)[key] === "string",
          ),
      },
    );

  const [filters, setFiltersState] = useState<ProviderFilters>(() => {
    let base: ProviderFilters = {
      ...DEFAULT_FILTERS,
      ...persistedProviderFilters,
      providerType: forceNonMedical
        ? "non_medical"
        : persistedProviderFilters.providerType,
    };
    if (typeof window === "undefined") return base;

    const params = new URLSearchParams(window.location.search);
    if (PROVIDER_FILTER_URL_PARAMS.some((key) => params.has(key))) {
      base = {
        ...DEFAULT_FILTERS,
        providerType: forceNonMedical ? "non_medical" : DEFAULT_FILTERS.providerType,
      };
    }
    const tableState = readDataTableState(params);
    const activeOnly = params.get("active");
    const providerType = params.get("provider_type");
    const hasContract = params.get("contract");
    const specializations = params.get("specializations");
    const taxonomyNodeId = params.get("taxonomy");
    const internalRatingGte = params.get("internal_rating");
    const taxonomyAttributeKey = params.get("attr_key");
    const taxonomyAttributeValue = params.get("attr_value");
    const insuranceProvider = params.get("insurance");

    return {
      ...base,
      search: tableState.search ?? "",
      providerType: forceNonMedical
        ? "non_medical"
        : providerType === "medical" || providerType === "non_medical"
          ? providerType
          : base.providerType,
      activeOnly:
        activeOnly === "" || activeOnly === "true" || activeOnly === "false"
          ? activeOnly
          : base.activeOnly,
      hasContract:
        hasContract === "true" || hasContract === "false" ? hasContract : base.hasContract,
      specializations: specializations ?? base.specializations,
      taxonomyNodeId: taxonomyNodeId ?? base.taxonomyNodeId,
      taxonomyAttributeKey: taxonomyAttributeKey ?? base.taxonomyAttributeKey,
      taxonomyAttributeValue: taxonomyAttributeValue ?? base.taxonomyAttributeValue,
      internalRatingGte: internalRatingGte ?? base.internalRatingGte,
      insuranceProvider: insuranceProvider ?? base.insuranceProvider,
    };
  });

  const setFilters: typeof setFiltersState = useCallback(
    (value) => {
      setFiltersState((prev) => {
        const next =
          typeof value === "function"
            ? (value as (p: ProviderFilters) => ProviderFilters)(prev)
            : value;
        setPersistedProviderFilters(pickPersistedProviderFilters(next));
        return next;
      });
    },
    [setPersistedProviderFilters],
  );

  const deferredSearch = useDeferredValue(filters.search);
  const deferredPeopleSearch = useDeferredValue(peopleFilters.search);
  const deferredPeopleFilters = useMemo(
    () => ({ ...peopleFilters, search: deferredPeopleSearch }),
    [
      deferredPeopleSearch,
      peopleFilters.activeOnly,
      peopleFilters.fachbereich,
      peopleFilters.gender,
      peopleFilters.insuranceProvider,
      peopleFilters.patientId,
      peopleFilters.personType,
      peopleFilters.providerId,
      peopleFilters.providerType,
      peopleFilters.role,
      peopleFilters.specialization,
      peopleFilters.taxonomyNodeId,
    ],
  );

  useEffect(() => {
    const nextMode = searchParams.get("mode") === "people" ? "people" : "providers";
    setCatalogModeState((current) => (current === nextMode ? current : nextMode));

    const nextPeopleFilters = readProviderPeopleFilters(searchParams, forceNonMedical);
    setPeopleFilters((current) =>
      providerPeopleFiltersEqual(current, nextPeopleFilters)
        ? current
        : nextPeopleFilters,
    );
  }, [forceNonMedical, searchParams]);

  const effectiveFilters = useMemo<ProviderFilters>(
    () => ({ ...filters, search: deferredSearch || filters.search }),
    [deferredSearch, filters],
  );

  const providersPath = useMemo(
    () => buildProvidersQuery(effectiveFilters, forceNonMedical),
    [effectiveFilters, forceNonMedical],
  );

  const attributeValueOptionsPath = useMemo(
    () => buildProviderAttributeValueOptionsQuery(effectiveFilters, forceNonMedical),
    [effectiveFilters, forceNonMedical],
  );

  const syncQuery = useCallback(
    (next: Record<string, string | null>) => {
      const params = stripLegacyProviderTableQuery(new URLSearchParams(searchParams));
      Object.entries(next).forEach(([key, value]) => {
        if (value) {
          params.set(key, value);
        } else {
          params.delete(key);
        }
      });
      setSearchParams(params, { replace: true });
    },
    [searchParams, setSearchParams],
  );

  function setSearch(value: string) {
    setFilters((current) => ({ ...current, search: value }));
    const params = stripLegacyProviderTableQuery(
      writeDataTableState(new URLSearchParams(searchParams), { search: value }),
    );
    setSearchParams(params, { replace: true });
  }

  function setServerFilter(key: keyof ProviderFilters, value: string, queryKey: string) {
    setFilters((current) => ({ ...current, [key]: value }));
    syncQuery({ [queryKey]: value || null });
  }

  function setCatalogMode(nextMode: ProviderCatalogMode) {
    setCatalogModeState(nextMode);
    syncQuery({ mode: nextMode === "people" ? "people" : null });
  }

  function syncPeopleFilters(nextFilters: ProviderPeopleFilters) {
    syncQuery({
      people_search: nextFilters.search || null,
      person_type: nextFilters.personType || null,
      people_provider: nextFilters.providerId || null,
      people_provider_type: nextFilters.providerType || null,
      people_taxonomy: nextFilters.taxonomyNodeId || null,
      people_gender: nextFilters.gender || null,
      people_fachbereich: nextFilters.fachbereich || null,
      people_specialization: nextFilters.specialization || null,
      people_role: nextFilters.role || null,
      people_patient: nextFilters.patientId || null,
      people_insurance: nextFilters.insuranceProvider || null,
      people_active: nextFilters.activeOnly ? null : "false",
    });
  }

  function handlePeopleFiltersChange(nextFilters: ProviderPeopleFilters) {
    const scopedFilters = normalizeProviderPeopleFiltersForScope(nextFilters, forceNonMedical);
    setPeopleFilters(scopedFilters);
    syncPeopleFilters(scopedFilters);
  }

  function resetPeopleFilters() {
    const nextFilters = normalizeProviderPeopleFiltersForScope(
      DEFAULT_PROVIDER_PEOPLE_FILTERS,
      forceNonMedical,
    );
    setPeopleFilters(nextFilters);
    syncPeopleFilters(nextFilters);
  }

  function refreshPeople() {
    setPeopleVersion((current) => current + 1);
  }

  return {
    catalogMode,
    setCatalogMode,
    peopleFilters,
    setPeopleFilters,
    peopleVersion,
    deferredPeopleFilters,
    filters,
    setFilters,
    deferredSearch,
    providersPath,
    attributeValueOptionsPath,
    syncQuery,
    setSearch,
    setServerFilter,
    handlePeopleFiltersChange,
    resetPeopleFilters,
    refreshPeople,
  };
}
