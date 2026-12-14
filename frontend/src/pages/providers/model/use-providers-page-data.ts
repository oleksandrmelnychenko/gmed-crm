import {
  startTransition,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type Dispatch,
  type SetStateAction,
} from "react";

import { clearApiCache } from "@/lib/api";
import { useLang } from "@/lib/i18n";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import { recordLoadErrorText } from "@/lib/section-load-error";
import { fetchCompanyProviderFinancialSummary } from "@/pages/company-finance/data";
import type { CompanyProviderFinancialSummary } from "@/pages/company-finance/types";

import {
  fetchInsuranceProviders,
  fetchProviderDetail,
  fetchProviders,
  fetchProviderStaffRoles,
  fetchProviderTaxonomy,
  fetchSpecializationsForAdmin,
} from "../data/provider-api";
import { fetchProviderPeople, fetchProviderPeoplePatients } from "../data/provider-people-api";
import {
  existingDoctorLinkOptions,
  providerToForm,
  taxonomyAttributeValueOptions,
  useProviderListLabels,
} from "./list-model";
import type { ProviderPeopleFilters, ProviderPeopleRow } from "./people-types";
import {
  PROVIDER_REALTIME_EVENTS,
  createProvidersPageFieldPatch,
  taxonomyAttributeKeys,
  type CatalogPersonContext,
  type ProviderCatalogMode,
  type ProvidersPagePatch,
  type ProvidersPageState,
} from "./providers-page-helpers";
import type {
  ProviderDetail,
  ProviderFilters,
  ProviderPermissions,
  ProviderSummary,
} from "./types";

const EMPTY_PROVIDERS: ProviderSummary[] = [];
const EMPTY_PEOPLE_ROWS: ProviderPeopleRow[] = [];

type UseProvidersPageDataParams = {
  pageState: ProvidersPageState;
  dispatchPageState: Dispatch<ProvidersPagePatch>;
  detailPageMode: boolean;
  detailRouteId: string;
  searchParams: URLSearchParams;
  permissions: ProviderPermissions;
  canViewPatients: boolean;
  canViewCompanyFinance: boolean;
  catalogPersonContext: CatalogPersonContext | null;
  filters: ProviderFilters;
  setFilters: Dispatch<SetStateAction<ProviderFilters>>;
  syncQuery: (next: Record<string, string | null>) => void;
  providersPath: string;
  attributeValueOptionsPath: string;
  catalogMode: ProviderCatalogMode;
  deferredPeopleFilters: ProviderPeopleFilters;
  peopleFilters: ProviderPeopleFilters;
  peopleVersion: number;
};

export function useProvidersPageData({
  pageState,
  dispatchPageState,
  detailPageMode,
  detailRouteId,
  searchParams,
  permissions,
  canViewPatients,
  canViewCompanyFinance,
  catalogPersonContext,
  filters,
  setFilters,
  syncQuery,
  providersPath,
  attributeValueOptionsPath,
  catalogMode,
  deferredPeopleFilters,
  peopleFilters,
  peopleVersion,
}: UseProvidersPageDataParams) {
  const { providerLoadErrorMessage } = useProviderListLabels();
  const { t, lang } = useLang();

  const errorCopyRef = useRef({
    lang,
    failedLoad: t.common_failed_load,
    providerLoadErrorMessage,
  });
  useEffect(() => {
    errorCopyRef.current = {
      lang,
      failedLoad: t.common_failed_load,
      providerLoadErrorMessage,
    };
  }, [lang, providerLoadErrorMessage, t.common_failed_load]);

  const {
    listVersion,
    taxonomyNodes,
    parentProviderOptions,
    detailOpen,
    selectedId,
    detail,
    detailVersion,
    doctorForm,
    doctorDialogOpen,
  } = pageState;

  const attributeOptionsFetchKey =
    permissions.canViewPage && !detailPageMode && attributeValueOptionsPath
      ? `${attributeValueOptionsPath}:${listVersion}`
      : "";
  const [attributeOptionsState, setAttributeOptionsState] = useState<{
    key: string;
    items: ProviderSummary[];
  }>({ key: "", items: EMPTY_PROVIDERS });
  const attributeOptionProviders =
    attributeOptionsFetchKey && attributeOptionsState.key === attributeOptionsFetchKey
      ? attributeOptionsState.items
      : EMPTY_PROVIDERS;

  const existingDoctorProviderId = catalogPersonContext?.providerId ?? detail?.id ?? "";
  const existingDoctorProviderType =
    catalogPersonContext?.providerType ?? detail?.provider_type ?? "medical";
  const shouldLoadExistingDoctors =
    permissions.canViewPage &&
    doctorDialogOpen &&
    !doctorForm.id &&
    existingDoctorProviderType === "medical" &&
    Boolean(existingDoctorProviderId);
  const existingDoctorsKey = shouldLoadExistingDoctors
    ? `${existingDoctorProviderId}:${detail?.id === existingDoctorProviderId ? detail.doctors.length : 0}`
    : "";
  const [existingDoctorsState, setExistingDoctorsState] = useState<{
    key: string;
    options: ProviderPeopleRow[];
    error: string;
  }>({ key: "", options: EMPTY_PEOPLE_ROWS, error: "" });
  const existingDoctorOptions =
    existingDoctorsKey && existingDoctorsState.key === existingDoctorsKey
      ? existingDoctorsState.options
      : EMPTY_PEOPLE_ROWS;
  const existingDoctorOptionsBusy =
    Boolean(existingDoctorsKey) && existingDoctorsState.key !== existingDoctorsKey;
  const existingDoctorOptionsError =
    existingDoctorsKey && existingDoctorsState.key === existingDoctorsKey
      ? existingDoctorsState.error
      : "";

  const shouldLoadFinancialSummary =
    canViewCompanyFinance && (detailOpen || detailPageMode) && Boolean(selectedId);
  const financialSummaryKey = shouldLoadFinancialSummary
    ? `${selectedId}:${detailVersion}`
    : "";
  const [financialSummaryState, setFinancialSummaryState] = useState<{
    key: string;
    summary: CompanyProviderFinancialSummary | null;
    error: string;
  }>({ key: "", summary: null, error: "" });
  const providerFinancialSummary =
    financialSummaryKey && financialSummaryState.key === financialSummaryKey
      ? financialSummaryState.summary
      : null;
  const providerFinancialSummaryBusy =
    Boolean(financialSummaryKey) && financialSummaryState.key !== financialSummaryKey;
  const providerFinancialSummaryError =
    financialSummaryKey && financialSummaryState.key === financialSummaryKey
      ? financialSummaryState.error
      : "";

  const selectedPeopleProviderValid = useMemo(() => {
    if (!peopleFilters.providerId || parentProviderOptions.length === 0) return true;
    const selectedProvider = parentProviderOptions.find(
      (provider) => provider.id === peopleFilters.providerId,
    );
    return Boolean(
      selectedProvider &&
        (!permissions.forceNonMedical || selectedProvider.provider_type === "non_medical"),
    );
  }, [parentProviderOptions, peopleFilters.providerId, permissions.forceNonMedical]);

  const effectivePeopleFilters = useMemo(
    () =>
      selectedPeopleProviderValid
        ? peopleFilters
        : { ...peopleFilters, providerId: "" },
    [peopleFilters, selectedPeopleProviderValid],
  );

  const effectiveDeferredPeopleFilters = useMemo(
    () =>
      selectedPeopleProviderValid
        ? deferredPeopleFilters
        : { ...deferredPeopleFilters, providerId: "" },
    [deferredPeopleFilters, selectedPeopleProviderValid],
  );

  const relationshipProviderOptions = useMemo(() => {
    const withDoctors = parentProviderOptions.filter(
      (provider) => provider.doctor_count > 0,
    );
    if (!detail) return withDoctors;
    if (withDoctors.some((provider) => provider.id === detail.id)) {
      return withDoctors;
    }
    if (detail.doctors.length === 0) {
      return withDoctors;
    }
    const currentProvider: ProviderSummary = {
      id: detail.id,
      name: detail.name,
      provider_type: detail.provider_type,
      legal_name: detail.legal_name,
      tax_id: detail.tax_id,
      address_city: detail.address_city,
      address_country: detail.address_country,
      fachbereich: detail.fachbereich,
      phone: detail.phone,
      email: detail.email,
      opening_hours: detail.opening_hours,
      parent_provider_id: detail.parent_provider_id,
      parent_provider_name: detail.parent_provider_name,
      organization_level: detail.organization_level,
      taxonomy_node_id: detail.taxonomy_node_id,
      taxonomy_node_ids: detail.taxonomy_node_ids,
      taxonomy_node: detail.taxonomy_node,
      taxonomy_path: detail.taxonomy_path,
      taxonomy_attributes: detail.taxonomy_attributes,
      specializations: detail.specializations,
      insurance_providers: detail.insurance_providers,
      is_active: detail.is_active,
      has_contract: detail.kooperationsvertrag !== null && detail.kooperationsvertrag !== undefined,
      doctor_count: detail.doctors.length,
      staff_count: detail.staff.length,
      patient_count: detail.linked_patients.length,
      appointment_count: 0,
      service_count: detail.services.length,
      concierge_service_count: 0,
      open_concierge_service_count: 0,
      rating_count: 0,
      avg_rating: null,
      last_interaction_at: null,
      created_at: detail.created_at,
    };
    return [currentProvider, ...withDoctors];
  }, [detail, parentProviderOptions]);

  const selectedFilterTaxonomyNode = taxonomyNodes.find(
    (node) => node.id === filters.taxonomyNodeId,
  );
  const filterAttributeKeys = taxonomyAttributeKeys(selectedFilterTaxonomyNode);
  const filterAttributeValueOptions = useMemo(
    () =>
      taxonomyAttributeValueOptions(
        attributeOptionProviders,
        filters.taxonomyAttributeKey,
      ),
    [attributeOptionProviders, filters.taxonomyAttributeKey],
  );

  useEffect(() => {
    if (
      !filters.taxonomyAttributeKey ||
      !filters.taxonomyAttributeValue ||
      filterAttributeValueOptions.length === 0 ||
      filterAttributeValueOptions.includes(filters.taxonomyAttributeValue)
    ) {
      return;
    }

    setFilters((current) =>
      current.taxonomyAttributeValue === filters.taxonomyAttributeValue
        ? { ...current, taxonomyAttributeValue: "" }
        : current,
    );
    syncQuery({ attr_value: null });
  }, [
    filterAttributeValueOptions,
    filters.taxonomyAttributeKey,
    filters.taxonomyAttributeValue,
    setFilters,
    syncQuery,
  ]);

  const applyDetailRouteState = useCallback(
    (providerId: string) => {
      dispatchPageState({
        selectedId: providerId,
        detailOpen: Boolean(providerId),
        detail: null,
      });
    },
    [dispatchPageState],
  );

  const openProviderFromQuery = useCallback(
    (providerId: string) => {
      dispatchPageState({
        selectedId: providerId,
        detailOpen: true,
      });
    },
    [dispatchPageState],
  );

  const clearProviderList = useCallback(() => {
    dispatchPageState({ providers: [] });
  }, [dispatchPageState]);

  const startProviderListLoad = useCallback(() => {
    dispatchPageState({ listBusy: true, listError: "" });
  }, [dispatchPageState]);

  const applyProviderList = useCallback(
    (items: ProviderSummary[]) => {
      dispatchPageState({ providers: items });
    },
    [dispatchPageState],
  );

  const applyProviderListError = useCallback(
    (error: unknown) => {
      const { failedLoad, providerLoadErrorMessage: formatLoadError } = errorCopyRef.current;
      dispatchPageState({
        listError: formatLoadError(error, failedLoad),
      });
    },
    [dispatchPageState],
  );

  const finishProviderListLoad = useCallback(() => {
    dispatchPageState({ listBusy: false });
  }, [dispatchPageState]);

  const startProviderDetailLoad = useCallback(() => {
    dispatchPageState({
      detailBusy: true,
      detailError: "",
      providerError: "",
      doctorError: "",
      serviceError: "",
      staffError: "",
    });
  }, [dispatchPageState]);

  const applyProviderDetail = useCallback(
    (item: ProviderDetail) => {
      dispatchPageState({
        detail: item,
        providerForm: providerToForm(item),
      });
    },
    [dispatchPageState],
  );

  const applyProviderDetailError = useCallback(
    (error: unknown) => {
      const {
        lang: currentLang,
        failedLoad,
        providerLoadErrorMessage: formatLoadError,
      } = errorCopyRef.current;
      const status = (error as { status?: unknown } | null)?.status;
      if (status === 403) {
        dispatchPageState({
          detailError:
            currentLang === "de"
              ? "Dieser Provider ist für Ihre Rolle nicht freigegeben."
              : "Этот провайдер недоступен для вашей роли.",
        });
        return;
      }
      if (status === 400 || status === 404 || status === 422) {
        dispatchPageState({ detailError: recordLoadErrorText(error, currentLang) });
        return;
      }
      dispatchPageState({
        detailError: formatLoadError(error, failedLoad),
      });
    },
    [dispatchPageState],
  );

  const finishProviderDetailLoad = useCallback(() => {
    dispatchPageState({ detailBusy: false });
  }, [dispatchPageState]);

  useEffect(() => {
    if (!detailPageMode) return;
    applyDetailRouteState(detailRouteId);
  }, [applyDetailRouteState, detailPageMode, detailRouteId]);

  useEffect(() => {
    if (detailPageMode) return;
    const providerParam = searchParams.get("provider") ?? "";
    if (!providerParam) {
      if (detailOpen || selectedId) {
        dispatchPageState({
          selectedId: "",
          detailOpen: false,
          detail: null,
        });
      }
      return;
    }
    if (providerParam && providerParam !== selectedId) {
      openProviderFromQuery(providerParam);
    }
  }, [detailOpen, detailPageMode, dispatchPageState, openProviderFromQuery, searchParams, selectedId]);

  useEffect(() => {
    if (!permissions.canViewPage || detailPageMode) {
      startTransition(() => clearProviderList());
      return;
    }

    let cancelled = false;
    const controller = new AbortController();
    startProviderListLoad();

    void fetchProviders(providersPath, controller.signal)
      .then((items) => {
        if (cancelled) return;
        startTransition(() => applyProviderList(items));
      })
      .catch((error: unknown) => {
        if (cancelled) return;
        applyProviderListError(error);
      })
      .finally(() => {
        if (!cancelled) {
          finishProviderListLoad();
        }
      });

    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [
    applyProviderList,
    applyProviderListError,
    clearProviderList,
    detailPageMode,
    finishProviderListLoad,
    listVersion,
    permissions.canViewPage,
    providersPath,
    startProviderListLoad,
  ]);

  useEffect(() => {
    if (!attributeOptionsFetchKey || !attributeValueOptionsPath) {
      return;
    }

    let cancelled = false;
    const controller = new AbortController();

    void fetchProviders(attributeValueOptionsPath, controller.signal)
      .then((items) => {
        if (cancelled) return;
        setAttributeOptionsState({ key: attributeOptionsFetchKey, items });
      })
      .catch(() => {
        if (cancelled) return;
        setAttributeOptionsState({ key: attributeOptionsFetchKey, items: EMPTY_PROVIDERS });
      });

    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [attributeOptionsFetchKey, attributeValueOptionsPath]);

  useEffect(() => {
    if (!permissions.canViewPage || detailPageMode || catalogMode !== "people") {
      return;
    }

    let cancelled = false;
    const controller = new AbortController();
    dispatchPageState({ peopleBusy: true, peopleError: "" });

    void fetchProviderPeople(effectiveDeferredPeopleFilters, controller.signal)
      .then((items) => {
        if (cancelled) return;
        dispatchPageState({ peopleRows: items, peopleBusy: false });
      })
      .catch((error: unknown) => {
        if (cancelled) return;
        const { failedLoad, providerLoadErrorMessage: formatLoadError } = errorCopyRef.current;
        dispatchPageState({
          peopleBusy: false,
          peopleError: formatLoadError(error, failedLoad),
        });
      });

    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [
    catalogMode,
    detailPageMode,
    dispatchPageState,
    effectiveDeferredPeopleFilters,
    peopleVersion,
    permissions.canViewPage,
  ]);

  useEffect(() => {
    if (!existingDoctorsKey) {
      return;
    }

    let cancelled = false;
    const controller = new AbortController();
    const linkedDoctorIdentityIds =
      existingDoctorProviderId === detail?.id
        ? new Set((detail.doctors ?? []).map((doctor) => doctor.shared_identity_id ?? doctor.id))
        : new Set<string>();

    void fetchProviderPeople(
      { personType: "doctor", providerType: "medical" },
      controller.signal,
    )
      .then((rows) => {
        if (cancelled) return;
        setExistingDoctorsState({
          key: existingDoctorsKey,
          options: existingDoctorLinkOptions(
            rows,
            existingDoctorProviderId,
            linkedDoctorIdentityIds,
          ),
          error: "",
        });
      })
      .catch((error: unknown) => {
        if (cancelled) return;
        const { failedLoad, providerLoadErrorMessage: formatLoadError } = errorCopyRef.current;
        setExistingDoctorsState({
          key: existingDoctorsKey,
          options: EMPTY_PEOPLE_ROWS,
          error: formatLoadError(error, failedLoad),
        });
      });

    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [detail?.doctors, detail?.id, existingDoctorProviderId, existingDoctorsKey]);

  useEffect(() => {
    if (!permissions.canViewPage) return;
    let cancelled = false;
    const controller = new AbortController();
    void Promise.all([
      fetchSpecializationsForAdmin(),
      fetchInsuranceProviders(true),
      fetchProviders("/providers?active_only=false", controller.signal),
      fetchProviderStaffRoles(true),
      canViewPatients ? fetchProviderPeoplePatients() : Promise.resolve([]),
      fetchProviderTaxonomy(undefined, controller.signal),
    ])
      .then(
        ([
          specializationItems,
          insuranceProviderItems,
          providerItems,
          roleItems,
          patientItems,
          taxonomy,
        ]) => {
          if (cancelled) return;
          dispatchPageState({
            specializations: specializationItems,
            insuranceProviders: insuranceProviderItems,
            parentProviderOptions: providerItems,
            staffRoles: roleItems,
            peoplePatientOptions: patientItems,
            taxonomyNodes: taxonomy.nodes,
          });
        },
      )
      .catch(() => {
        if (cancelled) return;
        dispatchPageState({
          specializations: [],
          insuranceProviders: [],
          parentProviderOptions: [],
          staffRoles: [],
          peoplePatientOptions: [],
          taxonomyNodes: [],
        });
      });
    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [canViewPatients, dispatchPageState, permissions.canViewPage]);

  useEffect(() => {
    const shouldLoadDetail = detailOpen || detailPageMode;
    if (!shouldLoadDetail || !selectedId) return;

    let cancelled = false;
    const controller = new AbortController();
    startProviderDetailLoad();

    void fetchProviderDetail(selectedId, controller.signal)
      .then((item) => {
        if (cancelled) return;
        startTransition(() => {
          applyProviderDetail(item);
        });
      })
      .catch((error: unknown) => {
        if (cancelled) return;
        applyProviderDetailError(error);
      })
      .finally(() => {
        if (!cancelled) {
          finishProviderDetailLoad();
        }
      });

    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [
    applyProviderDetail,
    applyProviderDetailError,
    detailOpen,
    detailPageMode,
    detailVersion,
    finishProviderDetailLoad,
    selectedId,
    startProviderDetailLoad,
  ]);

  useEffect(() => {
    if (!financialSummaryKey || !selectedId) {
      return;
    }

    let cancelled = false;
    void fetchCompanyProviderFinancialSummary(selectedId, "EUR", detailVersion > 0)
      .then((summary) => {
        if (cancelled) return;
        setFinancialSummaryState({
          key: financialSummaryKey,
          summary,
          error: "",
        });
      })
      .catch((error: unknown) => {
        if (cancelled) return;
        const { failedLoad, providerLoadErrorMessage: formatLoadError } = errorCopyRef.current;
        setFinancialSummaryState({
          key: financialSummaryKey,
          summary: null,
          error: formatLoadError(error, failedLoad),
        });
      });

    return () => {
      cancelled = true;
    };
  }, [detailVersion, financialSummaryKey, selectedId]);

  const refreshList = useCallback(() => {
    dispatchPageState(createProvidersPageFieldPatch("listVersion", (current) => current + 1));
  }, [dispatchPageState]);

  const refreshDetail = useCallback(() => {
    dispatchPageState(createProvidersPageFieldPatch("detailVersion", (current) => current + 1));
  }, [dispatchPageState]);

  const refreshInsuranceProviderOptions = useCallback(() => {
    void fetchInsuranceProviders(true)
      .then((items) => dispatchPageState({ insuranceProviders: items }))
      .catch(() => {
      });
  }, [dispatchPageState]);

  useDebouncedRealtimeSubscription(
    PROVIDER_REALTIME_EVENTS,
    (_event, events) => {
      if (!permissions.canViewPage) return;
      clearApiCache("/providers");
      const selectedWasUpdated = events.some((event) => event.entity_id === selectedId);
      for (const event of events) {
        if (event.entity_type === "provider" && event.entity_id) {
          clearApiCache(`/providers/${event.entity_id}`);
          clearApiCache(`/providers/${event.entity_id}/patients`);
          clearApiCache(`/providers/${event.entity_id}/templates`);
          clearApiCache(`/appointments?provider_id=${event.entity_id}`);
        }
      }
      if (selectedId) {
        clearApiCache(`/providers/${selectedId}`);
        clearApiCache(`/providers/${selectedId}/patients`);
        clearApiCache(`/providers/${selectedId}/templates`);
        clearApiCache(`/appointments?provider_id=${selectedId}`);
      }
      startTransition(() => {
        dispatchPageState(createProvidersPageFieldPatch("listVersion", (current) => current + 1));
        if (!selectedId || selectedWasUpdated) {
          dispatchPageState(
            createProvidersPageFieldPatch("detailVersion", (current) => current + 1),
          );
        }
      });
    },
    250,
  );

  return {
    effectivePeopleFilters,
    existingDoctorOptions,
    existingDoctorOptionsBusy,
    existingDoctorOptionsError,
    providerFinancialSummary,
    providerFinancialSummaryBusy,
    providerFinancialSummaryError,
    relationshipProviderOptions,
    filterAttributeKeys,
    filterAttributeValueOptions,
    refreshList,
    refreshDetail,
    refreshInsuranceProviderOptions,
  };
}
