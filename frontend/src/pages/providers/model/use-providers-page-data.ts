import {
  startTransition,
  useCallback,
  useEffect,
  useMemo,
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
  blankProviderForm,
  existingDoctorLinkOptions,
  providerToForm,
  taxonomyAttributeValueOptions,
  useProviderListLabels,
} from "./list-model";
import type { ProviderPeopleFilters, ProviderPeopleRow } from "./people-types";
import {
  PROVIDER_REALTIME_EVENTS,
  createProvidersPageFieldPatch,
  normalizeProviderPeopleFiltersForScope,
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
  setPeopleFilters: Dispatch<SetStateAction<ProviderPeopleFilters>>;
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
  setPeopleFilters,
  peopleVersion,
}: UseProvidersPageDataParams) {
  const { providerLoadErrorMessage } = useProviderListLabels();
  const { t, lang } = useLang();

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

  const [attributeOptionProviders, setAttributeOptionProviders] = useState<ProviderSummary[]>([]);
  const [existingDoctorOptions, setExistingDoctorOptions] = useState<ProviderPeopleRow[]>([]);
  const [existingDoctorOptionsBusy, setExistingDoctorOptionsBusy] = useState(false);
  const [existingDoctorOptionsError, setExistingDoctorOptionsError] = useState("");
  const [providerFinancialSummary, setProviderFinancialSummary] =
    useState<CompanyProviderFinancialSummary | null>(null);
  const [providerFinancialSummaryBusy, setProviderFinancialSummaryBusy] = useState(false);
  const [providerFinancialSummaryError, setProviderFinancialSummaryError] = useState("");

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
    searchParams,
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
      dispatchPageState({
        listError: providerLoadErrorMessage(error, t.common_failed_load),
      });
    },
    [dispatchPageState, providerLoadErrorMessage, t.common_failed_load],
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
      if ((error as { status?: unknown } | null)?.status === 403) {
        dispatchPageState({
          detailError:
            lang === "de"
              ? "Dieser Provider ist für Ihre Rolle nicht freigegeben."
              : "Этот провайдер недоступен для вашей роли.",
        });
        return;
      }
      const status = (error as { status?: unknown } | null)?.status;
      if (status === 400 || status === 404 || status === 422) {
        dispatchPageState({ detailError: recordLoadErrorText(error, lang) });
        return;
      }
      dispatchPageState({
        detailError: providerLoadErrorMessage(error, t.common_failed_load),
      });
    },
    [dispatchPageState, lang, providerLoadErrorMessage, t.common_failed_load],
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
    startProviderListLoad();

    void fetchProviders(providersPath)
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
    if (!permissions.canViewPage || detailPageMode || !attributeValueOptionsPath) {
      setAttributeOptionProviders([]);
      return;
    }

    let cancelled = false;

    void fetchProviders(attributeValueOptionsPath)
      .then((items) => {
        if (cancelled) return;
        setAttributeOptionProviders(items);
      })
      .catch(() => {
        if (cancelled) return;
        setAttributeOptionProviders([]);
      });

    return () => {
      cancelled = true;
    };
  }, [attributeValueOptionsPath, detailPageMode, listVersion, permissions.canViewPage]);

  useEffect(() => {
    if (!permissions.canViewPage || detailPageMode || catalogMode !== "people") {
      return;
    }

    let cancelled = false;
    dispatchPageState({ peopleBusy: true, peopleError: "" });

    void fetchProviderPeople(deferredPeopleFilters)
      .then((items) => {
        if (cancelled) return;
        dispatchPageState({ peopleRows: items, peopleBusy: false });
      })
      .catch((error: unknown) => {
        if (cancelled) return;
        dispatchPageState({
          peopleBusy: false,
          peopleError: providerLoadErrorMessage(error, t.common_failed_load),
        });
      });

    return () => {
      cancelled = true;
    };
  }, [
    catalogMode,
    deferredPeopleFilters,
    detailPageMode,
    dispatchPageState,
    peopleVersion,
    permissions.canViewPage,
    providerLoadErrorMessage,
    t.common_failed_load,
  ]);

  useEffect(() => {
    const providerId = catalogPersonContext?.providerId ?? detail?.id ?? "";
    const providerType = catalogPersonContext?.providerType ?? detail?.provider_type ?? "medical";
    const shouldLoad =
      permissions.canViewPage &&
      doctorDialogOpen &&
      !doctorForm.id &&
      providerType === "medical" &&
      Boolean(providerId);

    if (!shouldLoad) {
      setExistingDoctorOptions([]);
      setExistingDoctorOptionsBusy(false);
      setExistingDoctorOptionsError("");
      return;
    }

    let cancelled = false;
    const linkedDoctorIdentityIds =
      providerId === detail?.id
        ? new Set((detail.doctors ?? []).map((doctor) => doctor.shared_identity_id ?? doctor.id))
        : new Set<string>();
    setExistingDoctorOptionsBusy(true);
    setExistingDoctorOptionsError("");

    void fetchProviderPeople({ personType: "doctor", providerType: "medical" })
      .then((rows) => {
        if (cancelled) return;
        setExistingDoctorOptions(
          existingDoctorLinkOptions(rows, providerId, linkedDoctorIdentityIds),
        );
        setExistingDoctorOptionsBusy(false);
      })
      .catch((error: unknown) => {
        if (cancelled) return;
        setExistingDoctorOptions([]);
        setExistingDoctorOptionsBusy(false);
        setExistingDoctorOptionsError(
          providerLoadErrorMessage(error, t.common_failed_load),
        );
      });

    return () => {
      cancelled = true;
    };
  }, [
    catalogPersonContext?.providerId,
    catalogPersonContext?.providerType,
    detail?.doctors,
    detail?.id,
    detail?.provider_type,
    doctorDialogOpen,
    doctorForm.id,
    permissions.canViewPage,
    providerLoadErrorMessage,
    t.common_failed_load,
  ]);

  useEffect(() => {
    if (!permissions.canViewPage) return;
    let cancelled = false;
    void Promise.all([
      fetchSpecializationsForAdmin(),
      fetchInsuranceProviders(true),
      fetchProviders("/providers?active_only=false"),
      fetchProviderStaffRoles(true),
      canViewPatients ? fetchProviderPeoplePatients() : Promise.resolve([]),
      fetchProviderTaxonomy(),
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
    };
  }, [canViewPatients, dispatchPageState, permissions.canViewPage]);

  useEffect(() => {
    const shouldLoadDetail = detailOpen || detailPageMode;
    if (!shouldLoadDetail || !selectedId) return;

    let cancelled = false;
    startProviderDetailLoad();

    void fetchProviderDetail(selectedId)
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
    const shouldLoadSummary = canViewCompanyFinance && (detailOpen || detailPageMode) && selectedId;
    if (!shouldLoadSummary) {
      setProviderFinancialSummary(null);
      setProviderFinancialSummaryBusy(false);
      setProviderFinancialSummaryError("");
      return;
    }

    let cancelled = false;
    setProviderFinancialSummaryBusy(true);
    setProviderFinancialSummaryError("");
    void fetchCompanyProviderFinancialSummary(selectedId, "EUR", detailVersion > 0)
      .then((summary) => {
        if (cancelled) return;
        setProviderFinancialSummary(summary);
      })
      .catch((error: unknown) => {
        if (cancelled) return;
        setProviderFinancialSummary(null);
        setProviderFinancialSummaryError(
          providerLoadErrorMessage(error, t.common_failed_load),
        );
      })
      .finally(() => {
        if (!cancelled) setProviderFinancialSummaryBusy(false);
      });

    return () => {
      cancelled = true;
    };
  }, [
    canViewCompanyFinance,
    detailOpen,
    detailPageMode,
    detailVersion,
    providerLoadErrorMessage,
    selectedId,
    t.common_failed_load,
  ]);

  useEffect(() => {
    dispatchPageState({
      createForm: blankProviderForm(permissions.forceNonMedical ? "non_medical" : "medical"),
    });
    if (permissions.forceNonMedical) {
      setFilters((current) =>
        current.providerType === "non_medical"
          ? current
          : { ...current, providerType: "non_medical" },
      );
      setPeopleFilters((current) =>
        normalizeProviderPeopleFiltersForScope(current, true),
      );
    }
  }, [dispatchPageState, permissions.forceNonMedical, setFilters, setPeopleFilters]);

  useEffect(() => {
    if (!peopleFilters.providerId || parentProviderOptions.length === 0) return;
    const selectedProvider = parentProviderOptions.find(
      (provider) => provider.id === peopleFilters.providerId,
    );
    const selectedProviderFitsScope =
      selectedProvider &&
      (!permissions.forceNonMedical || selectedProvider.provider_type === "non_medical");
    if (selectedProviderFitsScope) return;

    setPeopleFilters((current) =>
      current.providerId === peopleFilters.providerId
        ? { ...current, providerId: "" }
        : current,
    );
  }, [parentProviderOptions, peopleFilters.providerId, permissions.forceNonMedical, setPeopleFilters]);

  function refreshList() {
    dispatchPageState(createProvidersPageFieldPatch("listVersion", (current) => current + 1));
  }

  function refreshDetail() {
    dispatchPageState(createProvidersPageFieldPatch("detailVersion", (current) => current + 1));
  }

  function refreshInsuranceProviderOptions() {
    void fetchInsuranceProviders(true)
      .then((items) => dispatchPageState({ insuranceProviders: items }))
      .catch(() => {
      });
  }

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
