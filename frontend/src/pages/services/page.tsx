import {
  Suspense,
  lazy,
  startTransition,
  useCallback,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  type SetStateAction,
} from "react";
import { useSearchParams } from "react-router-dom";
import { LoaderCircle, Plus } from "lucide-react";

import type { FilterPredicate, SortStack } from "@/components/data-table/types";
import { ReadOnlyScope } from "@/components/read-only-scope";
import { PageHeader } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { hasCapability } from "@/lib/permissions";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import type { CreateConciergeServiceInitial } from "@/pages/concierge/create-service-dialog";
import type { StaffConciergeService } from "@/pages/concierge/service-form";
import { readsAgencyCatalogWithoutPrices } from "@/pages/services-agency-catalog.model";
import { servicesPermissions } from "@/pages/services.model";

import {
  clearStaffServicesCache,
  fetchStaffServiceById,
  fetchStaffServiceLookups,
  fetchStaffServices,
} from "./data/services-api";
import {
  STAFF_SERVICES_INITIAL_STATE,
  STAFF_SERVICES_REALTIME_EVENTS,
  createStaffServicesFieldAction,
  staffServicesPageReducer,
} from "./model/services-page-model";
import type { StaffServicesPageState } from "./model/types";
import { ServicesTableSection } from "./ui/sections/services-table-section";

const PatientServicesPage = lazy(() =>
  import("@/pages/patients/portal-services-page").then((module) => ({
    default: module.PatientServicesPage,
  })),
);

const LazyAgencyCatalogReadOnly = lazy(() =>
  import("@/pages/services-agency-catalog").then((module) => ({
    default: module.AgencyCatalogReadOnly,
  })),
);

const LazyCreateConciergeServiceDialog = lazy(() =>
  import("@/pages/concierge/create-service-dialog").then((module) => ({
    default: module.CreateConciergeServiceDialog,
  })),
);

const LazyServiceDetailSheet = lazy(
  () => import("./ui/sheets/service-detail-sheet"),
);

function StaffServicesPage() {
  const { t } = useLang();
  const { user } = useAuth();
  const [
    {
      items,
      loading,
      refreshing,
      error,
      version,
      search,
      mineOnly,
      taxonomyNodeId,
      filterPredicates,
      sortStack,
      density,
      hiddenColumns,
      frozenColumns,
      selectedServiceId,
      patients,
      providers,
      taxonomyNodes,
      conciergeStaff,
      lookupError,
      lookupsLoading,
      createOpen,
      createInitial,
    },
    dispatchStaffServicesState,
  ] = useReducer(
    staffServicesPageReducer,
    STAFF_SERVICES_INITIAL_STATE,
    (initial) => ({
      ...initial,
      selectedServiceId: new URLSearchParams(window.location.search).get("service"),
    }),
  );

  const setStaffServicesField = useCallback(
    <K extends keyof StaffServicesPageState>(
      field: K,
      value: SetStateAction<StaffServicesPageState[K]>,
    ) => dispatchStaffServicesState(createStaffServicesFieldAction(field, value)),
    [],
  );

  const setSearch = useCallback(
    (value: SetStateAction<string>) => setStaffServicesField("search", value),
    [setStaffServicesField],
  );
  const setMineOnly = useCallback(
    (value: SetStateAction<boolean>) => setStaffServicesField("mineOnly", value),
    [setStaffServicesField],
  );
  const setTaxonomyNodeId = useCallback(
    (value: SetStateAction<string>) => setStaffServicesField("taxonomyNodeId", value),
    [setStaffServicesField],
  );
  const setFilterPredicates = useCallback(
    (value: SetStateAction<FilterPredicate[]>) =>
      setStaffServicesField("filterPredicates", value),
    [setStaffServicesField],
  );
  const setSortStack = useCallback(
    (value: SetStateAction<SortStack>) => setStaffServicesField("sortStack", value),
    [setStaffServicesField],
  );
  const setHiddenColumns = useCallback(
    (value: SetStateAction<string[]>) => setStaffServicesField("hiddenColumns", value),
    [setStaffServicesField],
  );
  const setFrozenColumns = useCallback(
    (value: SetStateAction<string[]>) => setStaffServicesField("frozenColumns", value),
    [setStaffServicesField],
  );
  const setSelectedServiceId = useCallback(
    (value: SetStateAction<string | null>) =>
      setStaffServicesField("selectedServiceId", value),
    [setStaffServicesField],
  );
  const setCreateOpen = useCallback(
    (value: SetStateAction<boolean>) => setStaffServicesField("createOpen", value),
    [setStaffServicesField],
  );
  const setCreateInitial = useCallback(
    (value: SetStateAction<CreateConciergeServiceInitial | null>) =>
      setStaffServicesField("createInitial", value),
    [setStaffServicesField],
  );

  const {
    canCreateService,
    canEditService,
    canEditProtectedServiceFields,
    canEditServiceCostEstimate,
  } = servicesPermissions(user);
  const editsCostEstimateOnly =
    canEditServiceCostEstimate && !canEditProtectedServiceFields;

  useDebouncedRealtimeSubscription(
    STAFF_SERVICES_REALTIME_EVENTS,
    () => {
      clearStaffServicesCache();
      dispatchStaffServicesState({ type: "bump-version" });
    },
    250,
  );

  const selectedService = useMemo(
    () => items.find((item) => item.id === selectedServiceId) ?? null,
    [items, selectedServiceId],
  );

  const openCreateSheet = useCallback(() => {
    setCreateInitial(null);
    setCreateOpen(true);
  }, [setCreateInitial, setCreateOpen]);

  const closeCreateSheet = useCallback(() => {
    setCreateOpen(false);
    setCreateInitial(null);
  }, [setCreateInitial, setCreateOpen]);

  const openServiceDetail = useCallback(
    (service: StaffConciergeService) => {
      setSelectedServiceId(service.id);
    },
    [setSelectedServiceId],
  );

  const closeServiceDetail = useCallback(() => {
    setSelectedServiceId(null);
  }, [setSelectedServiceId]);

  const [searchParams, setSearchParams] = useSearchParams();
  const deepLinkedServiceId = searchParams.get("service");
  const deepLinkedCreate = searchParams.get("create") === "1";
  const deepLinkedPatientId = searchParams.get("patient")?.trim() ?? "";
  const deepLinkedOrderId = searchParams.get("order")?.trim() ?? "";
  const deepLinkCreateHandledRef = useRef(false);

  useEffect(() => {
    if (!deepLinkedServiceId || loading) return;
    let cancelled = false;
    const clearParam = () =>
      setSearchParams(
        (current) => {
          const next = new URLSearchParams(current);
          next.delete("service");
          return next;
        },
        { replace: true },
      );
    const target = items.find((item) => item.id === deepLinkedServiceId);
    if (target) {
      openServiceDetail(target);
      clearParam();
      return;
    }
    void fetchStaffServiceById(deepLinkedServiceId)
      .then((fetched) => {
        if (!cancelled && fetched) {
          openServiceDetail(fetched);
        }
      })
      .catch(() => {})
      .finally(() => {
        if (!cancelled) clearParam();
      });
    return () => {
      cancelled = true;
    };
  }, [deepLinkedServiceId, items, loading, openServiceDetail, setSearchParams]);

  useEffect(() => {
    if (!deepLinkedCreate) {
      deepLinkCreateHandledRef.current = false;
      return;
    }
    if (!canCreateService || deepLinkCreateHandledRef.current) return;
    deepLinkCreateHandledRef.current = true;
    setCreateInitial({ patientId: deepLinkedPatientId, orderId: deepLinkedOrderId });
    setCreateOpen(true);
    setSearchParams(
      (current) => {
        const next = new URLSearchParams(current);
        next.delete("create");
        return next;
      },
      { replace: true },
    );
  }, [
    canCreateService,
    deepLinkedCreate,
    deepLinkedOrderId,
    deepLinkedPatientId,
    setCreateInitial,
    setCreateOpen,
    setSearchParams,
  ]);

  useEffect(() => {
    let cancelled = false;

    async function loadLookups() {
      dispatchStaffServicesState({ type: "lookups-start" });
      try {
        const lookups = await fetchStaffServiceLookups(canCreateService);
        if (cancelled) return;
        dispatchStaffServicesState({
          type: "lookups-success",
          ...lookups,
        });
      } catch (err) {
        if (cancelled) return;
        dispatchStaffServicesState({
          type: "lookups-error",
          message:
            err instanceof Error ? err.message : t.staff_services_lookup_failed,
        });
      }
    }

    void loadLookups();
    return () => {
      cancelled = true;
    };
  }, [canCreateService, t]);

  useEffect(() => {
    let cancelled = false;

    async function load() {
      dispatchStaffServicesState({ type: "services-load-start" });

      try {
        const rows = await fetchStaffServices({
          search,
          mineOnly,
          taxonomyNodeId,
          patientId: deepLinkedCreate ? "" : deepLinkedPatientId,
          orderId: deepLinkedCreate ? "" : deepLinkedOrderId,
        });
        if (cancelled) return;
        startTransition(() => {
          dispatchStaffServicesState({ type: "services-load-success", items: rows });
        });
      } catch (err) {
        if (cancelled) return;
        dispatchStaffServicesState({
          type: "services-load-error",
          message:
            err instanceof Error ? err.message : t.staff_services_load_failed,
        });
      }
    }

    void load();
    return () => {
      cancelled = true;
    };
  }, [
    deepLinkedCreate,
    deepLinkedOrderId,
    deepLinkedPatientId,
    mineOnly,
    search,
    t,
    taxonomyNodeId,
    version,
  ]);

  if (loading) {
    return (
      <div className="flex min-h-[60vh] items-center justify-center">
        <div className="flex items-center gap-3 rounded-full border border-border bg-card px-5 py-3 text-sm text-muted-foreground shadow-sm">
          <LoaderCircle className="size-4 animate-spin" />
          {t.staff_services_loading}
        </div>
      </div>
    );
  }

  return (
    <div className="space-y-4">
      <PageHeader
        title={t.staff_services_title}
        actions={
          canCreateService ? (
            <Button
              type="button"
              size="sm"
              onClick={openCreateSheet}
              disabled={lookupsLoading && patients.length === 0}
            >
              <Plus className="size-3.5" />
              {t.staff_services_add_service}
            </Button>
          ) : null
        }
      />

      {error ? (
        <div className="rounded-xl border border-rose-200 bg-rose-50 px-4 py-3 text-sm text-rose-700">
          {error}
        </div>
      ) : null}
      {lookupError ? (
        <div className="rounded-xl border border-amber-200 bg-amber-50 px-4 py-3 text-sm text-amber-800">
          {lookupError}
        </div>
      ) : null}

      <ServicesTableSection
        items={items}
        refreshing={refreshing}
        search={search}
        onSearchChange={setSearch}
        mineOnly={mineOnly}
        onMineOnlyChange={setMineOnly}
        taxonomyNodeId={taxonomyNodeId}
        onTaxonomyNodeIdChange={setTaxonomyNodeId}
        taxonomyNodes={taxonomyNodes}
        lookupsLoading={lookupsLoading}
        filterPredicates={filterPredicates}
        onFilterPredicatesChange={setFilterPredicates}
        sortStack={sortStack}
        onSortStackChange={setSortStack}
        density={density}
        hiddenColumns={hiddenColumns}
        onHiddenColumnsChange={setHiddenColumns}
        frozenColumns={frozenColumns}
        onFrozenColumnsChange={setFrozenColumns}
        selectedServiceId={selectedServiceId}
        onRowClick={openServiceDetail}
        onRefresh={() => dispatchStaffServicesState({ type: "bump-version" })}
      />

      {selectedService ? (
        <Suspense fallback={null}>
          <LazyServiceDetailSheet
            key={selectedService.id}
            service={selectedService}
            providers={providers}
            taxonomyNodes={taxonomyNodes}
            conciergeStaff={conciergeStaff}
            canEditService={canEditService}
            canEditProtectedServiceFields={canEditProtectedServiceFields}
            editsCostEstimateOnly={editsCostEstimateOnly}
            onClose={closeServiceDetail}
            onUpdated={(updated) =>
              dispatchStaffServicesState({ type: "update-success", updated })
            }
          />
        </Suspense>
      ) : null}

      {createOpen ? (
        <Suspense fallback={null}>
          <LazyCreateConciergeServiceDialog
            open={createOpen}
            initial={createInitial}
            onClose={closeCreateSheet}
            onCreated={(created) =>
              dispatchStaffServicesState({ type: "create-success", created })
            }
          />
        </Suspense>
      ) : null}
    </div>
  );
}

export function ServicesPage() {
  const { user } = useAuth();

  if (user?.role === "patient") {
    return (
      <Suspense fallback={<div className="min-h-[40vh]" />}>
        <PatientServicesPage />
      </Suspense>
    );
  }

  return (
    <ReadOnlyScope active={!hasCapability(user, "services.edit")}>
      <StaffServicesPage />
      {readsAgencyCatalogWithoutPrices(user?.role) ? (
        <div className="mt-4">
          <Suspense fallback={null}>
            <LazyAgencyCatalogReadOnly />
          </Suspense>
        </div>
      ) : null}
    </ReadOnlyScope>
  );
}
