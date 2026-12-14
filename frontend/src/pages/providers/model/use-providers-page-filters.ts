import {
  useCallback,
  useDeferredValue,
  useEffect,
  useMemo,
  useRef,
  useState,
  type SetStateAction,
} from "react";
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
  const catalogMode: ProviderCatalogMode =
    searchParams.get("mode") === "people" ? "people" : "providers";
  const peopleFilters = useMemo(
    () => readProviderPeopleFilters(searchParams, forceNonMedical),
    [forceNonMedical, searchParams],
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

  const [rawFilters, setRawFilters] = useState<ProviderFilters>(() => {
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

  const filters = useMemo<ProviderFilters>(
    () =>
      forceNonMedical && rawFilters.providerType !== "non_medical"
        ? { ...rawFilters, providerType: "non_medical" }
        : rawFilters,
    [forceNonMedical, rawFilters],
  );

  const filtersRef = useRef(filters);
  useEffect(() => {
    filtersRef.current = filters;
  }, [filters]);

  const setFilters = useCallback(
    (value: SetStateAction<ProviderFilters>) => {
      const next =
        typeof value === "function"
          ? (value as (p: ProviderFilters) => ProviderFilters)(filtersRef.current)
          : value;
      filtersRef.current = next;
      setRawFilters(next);
      setPersistedProviderFilters(pickPersistedProviderFilters(next));
    },
    [setPersistedProviderFilters],
  );

  const deferredSearch = useDeferredValue(filters.search);
  const deferredPeopleSearch = useDeferredValue(peopleFilters.search);

  const {
    activeOnly: peopleActiveOnly,
    fachbereich: peopleFachbereich,
    gender: peopleGender,
    insuranceProvider: peopleInsuranceProvider,
    patientId: peoplePatientId,
    personType: peoplePersonType,
    providerId: peopleProviderId,
    providerType: peopleProviderType,
    role: peopleRole,
    specialization: peopleSpecialization,
    taxonomyNodeId: peopleTaxonomyNodeId,
  } = peopleFilters;

  const deferredPeopleFilters = useMemo<ProviderPeopleFilters>(
    () => ({
      activeOnly: peopleActiveOnly,
      fachbereich: peopleFachbereich,
      gender: peopleGender,
      insuranceProvider: peopleInsuranceProvider,
      patientId: peoplePatientId,
      personType: peoplePersonType,
      providerId: peopleProviderId,
      providerType: peopleProviderType,
      role: peopleRole,
      search: deferredPeopleSearch,
      specialization: peopleSpecialization,
      taxonomyNodeId: peopleTaxonomyNodeId,
    }),
    [
      deferredPeopleSearch,
      peopleActiveOnly,
      peopleFachbereich,
      peopleGender,
      peopleInsuranceProvider,
      peoplePatientId,
      peoplePersonType,
      peopleProviderId,
      peopleProviderType,
      peopleRole,
      peopleSpecialization,
      peopleTaxonomyNodeId,
    ],
  );

  const {
    activeOnly: filterActiveOnly,
    city: filterCity,
    country: filterCountry,
    doctorFachbereich: filterDoctorFachbereich,
    doctorName: filterDoctorName,
    fachbereich: filterFachbereich,
    hasContract: filterHasContract,
    insuranceProvider: filterInsuranceProvider,
    internalRatingGte: filterInternalRatingGte,
    providerType: filterProviderType,
    ratingGte: filterRatingGte,
    serviceName: filterServiceName,
    specializations: filterSpecializations,
    taxonomyAttributeKey: filterTaxonomyAttributeKey,
    taxonomyAttributeValue: filterTaxonomyAttributeValue,
    taxonomyNodeId: filterTaxonomyNodeId,
  } = filters;

  const effectiveFilters = useMemo<ProviderFilters>(
    () => ({
      activeOnly: filterActiveOnly,
      city: filterCity,
      country: filterCountry,
      doctorFachbereich: filterDoctorFachbereich,
      doctorName: filterDoctorName,
      fachbereich: filterFachbereich,
      hasContract: filterHasContract,
      insuranceProvider: filterInsuranceProvider,
      internalRatingGte: filterInternalRatingGte,
      providerType: filterProviderType,
      ratingGte: filterRatingGte,
      search: deferredSearch,
      serviceName: filterServiceName,
      specializations: filterSpecializations,
      taxonomyAttributeKey: filterTaxonomyAttributeKey,
      taxonomyAttributeValue: filterTaxonomyAttributeValue,
      taxonomyNodeId: filterTaxonomyNodeId,
    }),
    [
      deferredSearch,
      filterActiveOnly,
      filterCity,
      filterCountry,
      filterDoctorFachbereich,
      filterDoctorName,
      filterFachbereich,
      filterHasContract,
      filterInsuranceProvider,
      filterInternalRatingGte,
      filterProviderType,
      filterRatingGte,
      filterServiceName,
      filterSpecializations,
      filterTaxonomyAttributeKey,
      filterTaxonomyAttributeValue,
      filterTaxonomyNodeId,
    ],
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
      setSearchParams(
        (currentParams) => {
          const params = stripLegacyProviderTableQuery(new URLSearchParams(currentParams));
          Object.entries(next).forEach(([key, value]) => {
            if (value) {
              params.set(key, value);
            } else {
              params.delete(key);
            }
          });
          return params;
        },
        { replace: true },
      );
    },
    [setSearchParams],
  );

  const setSearch = useCallback(
    (value: string) => {
      setFilters((current) => ({ ...current, search: value }));
      setSearchParams(
        (currentParams) =>
          stripLegacyProviderTableQuery(
            writeDataTableState(new URLSearchParams(currentParams), { search: value }),
          ),
        { replace: true },
      );
    },
    [setFilters, setSearchParams],
  );

  const setServerFilter = useCallback(
    (key: keyof ProviderFilters, value: string, queryKey: string) => {
      setFilters((current) => ({ ...current, [key]: value }));
      syncQuery({ [queryKey]: value || null });
    },
    [setFilters, syncQuery],
  );

  const setCatalogMode = useCallback(
    (nextMode: ProviderCatalogMode) => {
      syncQuery({ mode: nextMode === "people" ? "people" : null });
    },
    [syncQuery],
  );

  const syncPeopleFilters = useCallback(
    (nextFilters: ProviderPeopleFilters) => {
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
    },
    [syncQuery],
  );

  const handlePeopleFiltersChange = useCallback(
    (nextFilters: ProviderPeopleFilters) => {
      const scopedFilters = normalizeProviderPeopleFiltersForScope(nextFilters, forceNonMedical);
      syncPeopleFilters(scopedFilters);
    },
    [forceNonMedical, syncPeopleFilters],
  );

  const resetPeopleFilters = useCallback(() => {
    const nextFilters = normalizeProviderPeopleFiltersForScope(
      DEFAULT_PROVIDER_PEOPLE_FILTERS,
      forceNonMedical,
    );
    syncPeopleFilters(nextFilters);
  }, [forceNonMedical, syncPeopleFilters]);

  const refreshPeople = useCallback(() => {
    setPeopleVersion((current) => current + 1);
  }, []);

  return {
    catalogMode,
    setCatalogMode,
    peopleFilters,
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
