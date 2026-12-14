import { startTransition, useEffect, useReducer } from "react";

import { apiFetch } from "@/lib/api";
import { localizeBlockedAppointmentTitle } from "@/lib/blocked-appointment";
import { uiText } from "@/lib/i18n";
import { publishPatientDocumentValidity } from "@/pages/documents/data/use-document-validity-count";

import type {
  PatientTimelineFacet,
  PatientTimelineItem,
  PatientTimelineRangeFilter,
  PatientTimelineSummary,
} from "../model/detail-model";
import type {
  AppointmentItem,
  ContractItem,
  DocumentAlerts,
  DocumentItem,
  PatientFinancialLedger,
  PatientFinancialSummary,
  PatientServicePackageItem,
  InvoiceItem,
  OrderItem,
  RelationItem,
  WorkflowChecklistResponse,
} from "../model/detail-tab-types";

export type UsePatientDetailTabDataArgs = {
  activeTab: string;
  canViewAppointments: boolean;
  canViewCareHistory: boolean;
  canViewContracts: boolean;
  canViewDocuments: boolean;
  canViewInvoices: boolean;
  canViewOperationalSurface: boolean;
  deferredTimelineSearch: string;
  id: string | undefined;
  tabVersion: number;
  timelineCategoryFilter: string;
  timelineEntityFilter: string;
  timelineLimit: number;
  timelineOffset: number;
  timelineRangeFilter: PatientTimelineRangeFilter;
  timelineSourceFilter: string;
};

export const PATIENT_DETAIL_TAB_CACHE_TTL_MS = 15_000;

type TabState = {
  appointments: AppointmentItem[];
  contracts: ContractItem[];
  documentAlerts: DocumentAlerts | null;
  documents: DocumentItem[];
  financialLedger: PatientFinancialLedger | null;
  financialSummary: PatientFinancialSummary | null;
  invoices: InvoiceItem[];
  orders: OrderItem[];
  relations: RelationItem[];
  servicePackages: PatientServicePackageItem[];
  timeline: PatientTimelineItem[];
  timelineCategoryFacets: PatientTimelineFacet[];
  timelineSourceFacets: PatientTimelineFacet[];
  timelineSummary: PatientTimelineSummary;
  timelineTotal: number;
  workflowChecklist: WorkflowChecklistResponse | null;
};

type InvoiceListResponse = {
  items: InvoiceItem[];
  page: number;
  per_page: number;
  total: number;
  total_pages: number;
};

const REMOTE_PATIENT_DETAIL_TABS = new Set([
  "relations",
  "orders",
  "appointments",
  "documents",
  "contracts",
  "invoices",
  "workflow",
  "timeline",
]);

export type PatientDocumentsTabBundle = {
  documents: DocumentItem[];
  orders: OrderItem[];
  appointments: AppointmentItem[];
  documentAlerts: DocumentAlerts | null;
};

export async function fetchPatientDocumentsTabBundle(
  patientId: string,
  options: {
    canViewCareHistory: boolean;
    canViewAppointments: boolean;
    signal?: AbortSignal;
    cacheTtlMs?: number;
    forceFresh?: boolean;
    fetcher?: typeof apiFetch;
  },
): Promise<PatientDocumentsTabBundle> {
  const fetcher = options.fetcher ?? apiFetch;
  const {
    canViewCareHistory,
    canViewAppointments,
    signal,
    cacheTtlMs = PATIENT_DETAIL_TAB_CACHE_TTL_MS,
    forceFresh = false,
  } = options;
  const init = { cacheTtlMs, forceFresh, signal };
  const [documents, orders, appointments, documentAlerts] = await Promise.all([
    fetcher<DocumentItem[]>(`/patients/${patientId}/documents`, init),
    canViewCareHistory
      ? fetcher<OrderItem[]>(`/patients/${patientId}/orders`, init).catch(() => [])
      : Promise.resolve([] as OrderItem[]),
    canViewCareHistory && canViewAppointments
      ? fetcher<AppointmentItem[]>(`/patients/${patientId}/appointments`, init).catch(
          () => [],
        )
      : Promise.resolve([] as AppointmentItem[]),
    canViewCareHistory
      ? fetcher<DocumentAlerts>(`/patients/${patientId}/document-alerts`, init).catch(
          () => null,
        )
      : Promise.resolve(null),
  ]);
  return { documents, orders, appointments, documentAlerts };
}

function buildTimelineQueryString({
  deferredTimelineSearch,
  timelineCategoryFilter,
  timelineEntityFilter,
  timelineLimit,
  timelineOffset,
  timelineRangeFilter,
  timelineSourceFilter,
}: {
  deferredTimelineSearch: string;
  timelineCategoryFilter: string;
  timelineEntityFilter: string;
  timelineLimit: number;
  timelineOffset: number;
  timelineRangeFilter: PatientTimelineRangeFilter;
  timelineSourceFilter: string;
}) {
  const params = new URLSearchParams();
  if (timelineEntityFilter !== "all") params.set("entity_type", timelineEntityFilter);
  if (timelineCategoryFilter !== "all") params.set("category", timelineCategoryFilter);
  if (timelineSourceFilter !== "all") params.set("source", timelineSourceFilter);
  if (timelineRangeFilter !== "all") params.set("range", timelineRangeFilter);
  const trimmedSearch = deferredTimelineSearch.trim();
  if (trimmedSearch) params.set("search", trimmedSearch);
  params.set("limit", String(timelineLimit));
  params.set("offset", String(timelineOffset));
  return params.toString();
}

export function buildPatientDetailTabRequestKey({
  activeTab,
  canViewAppointments,
  canViewCareHistory,
  canViewContracts,
  canViewDocuments,
  canViewInvoices,
  canViewOperationalSurface,
  deferredTimelineSearch,
  id,
  tabVersion,
  timelineCategoryFilter,
  timelineEntityFilter,
  timelineLimit,
  timelineOffset,
  timelineRangeFilter,
  timelineSourceFilter,
}: UsePatientDetailTabDataArgs): string {
  if (
    !id ||
    !REMOTE_PATIENT_DETAIL_TABS.has(activeTab) ||
    activeTab === "profile" ||
    (activeTab === "documents" && !canViewDocuments) ||
    (activeTab === "contracts" && !canViewContracts) ||
    (activeTab === "invoices" && !canViewInvoices) ||
    ((activeTab === "relations" || activeTab === "workflow") &&
      !canViewOperationalSurface) ||
    ((activeTab === "orders" || activeTab === "timeline") && !canViewCareHistory) ||
    (activeTab === "appointments" && !canViewAppointments)
  ) {
    return "";
  }
  if (activeTab === "timeline") {
    return [
      id,
      activeTab,
      tabVersion,
      timelineEntityFilter,
      timelineCategoryFilter,
      timelineSourceFilter,
      timelineRangeFilter,
      deferredTimelineSearch.trim(),
      timelineOffset,
      timelineLimit,
    ].join(":");
  }
  return `${id}:${activeTab}:${tabVersion}`;
}

const EMPTY_TAB_STATE: TabState = {
  appointments: [],
  contracts: [],
  documentAlerts: null,
  documents: [],
  financialLedger: null,
  financialSummary: null,
  invoices: [],
  orders: [],
  relations: [],
  servicePackages: [],
  timeline: [],
  timelineCategoryFacets: [],
  timelineSourceFacets: [],
  timelineSummary: {
    total: 0,
    open: 0,
    recent: 0,
    entityCounts: [],
  },
  timelineTotal: 0,
  workflowChecklist: null,
};

type PatientDetailTabDataState = {
  patientId: string;
  tabs: TabState;
  settledKeysByTab: Record<string, string>;
  errorByTab: Record<string, { key: string; message: string }>;
};

type PatientDetailTabDataAction = {
  type: "settle";
  patientId: string;
  tab: string;
  requestKey: string;
  update: (current: TabState) => TabState;
  error?: string;
};

const EMPTY_PATIENT_DETAIL_TAB_DATA_STATE: PatientDetailTabDataState = {
  patientId: "",
  tabs: EMPTY_TAB_STATE,
  settledKeysByTab: {},
  errorByTab: {},
};

export function patientDetailTabDataPresentation(args: {
  activeTab: string;
  requestedPatientId: string | undefined;
  loadedPatientId: string;
  requestKey: string;
  settledKeysByTab: Record<string, string>;
  errorByTab: Record<string, { key: string; message: string }>;
}) {
  const {
    activeTab,
    requestedPatientId,
    loadedPatientId,
    requestKey,
    settledKeysByTab,
    errorByTab,
  } = args;
  const isCurrentPatient = Boolean(
    requestedPatientId && loadedPatientId === requestedPatientId,
  );
  const settledKeyForTab = isCurrentPatient ? settledKeysByTab[activeTab] ?? "" : "";
  const errorEntryForTab = isCurrentPatient ? errorByTab[activeTab] : undefined;
  const isSuccessSettled = Boolean(requestKey) && settledKeyForTab === requestKey;
  const isErrorSettled = Boolean(requestKey) && errorEntryForTab?.key === requestKey;
  const isSettled = isSuccessSettled || isErrorSettled;
  const hasLoadedTabData = Boolean(settledKeyForTab);

  return {
    isSuccessSettled,
    isSettled,
    hasLoadedTabData,
    tabError: isErrorSettled ? (errorEntryForTab?.message ?? "") : "",
    tabLoading:
      Boolean(requestKey) &&
      !isSettled &&
      (activeTab === "timeline" || !hasLoadedTabData),
  };
}

function patientDetailTabDataReducer(
  state: PatientDetailTabDataState,
  action: PatientDetailTabDataAction,
): PatientDetailTabDataState {
  switch (action.type) {
    case "settle": {
      const samePatient = state.patientId === action.patientId;
      const baseTabs = samePatient ? state.tabs : EMPTY_TAB_STATE;
      const nextSettledKeys = samePatient ? { ...state.settledKeysByTab } : {};
      const nextErrorByTab = samePatient ? { ...state.errorByTab } : {};
      if (action.error) {
        delete nextSettledKeys[action.tab];
        nextErrorByTab[action.tab] = { key: action.requestKey, message: action.error };
      } else {
        nextSettledKeys[action.tab] = action.requestKey;
        delete nextErrorByTab[action.tab];
      }
      return {
        patientId: action.patientId,
        tabs: action.update(baseTabs),
        settledKeysByTab: nextSettledKeys,
        errorByTab: nextErrorByTab,
      };
    }
    default:
      return state;
  }
}

type PatientTabPayloadUpdate = (current: TabState) => TabState;

async function fetchPatientDetailTabUpdate({
  activeTab,
  canViewAppointments,
  canViewCareHistory,
  forceFresh,
  id,
  signal,
  timelineQuery,
}: {
  activeTab: UsePatientDetailTabDataArgs["activeTab"];
  canViewAppointments: boolean;
  canViewCareHistory: boolean;
  forceFresh: boolean;
  id: string;
  signal: AbortSignal;
  timelineQuery: string;
}): Promise<PatientTabPayloadUpdate | null> {
  const cachedInit = {
    cacheTtlMs: PATIENT_DETAIL_TAB_CACHE_TTL_MS,
    forceFresh,
    signal,
  };
  switch (activeTab) {
    case "relations": {
      const result = await apiFetch<RelationItem[]>(`/patients/${id}/relations`, cachedInit);
      if (signal.aborted) return null;
      return (current) => ({ ...current, relations: result });
    }
    case "orders": {
      const result = await apiFetch<OrderItem[]>(`/patients/${id}/orders`, cachedInit);
      if (signal.aborted) return null;
      return (current) => ({ ...current, orders: result });
    }
    case "appointments": {
      const result = (
        await apiFetch<AppointmentItem[]>(`/patients/${id}/appointments`, cachedInit)
      ).map((item) => localizeBlockedAppointmentTitle(item));
      if (signal.aborted) return null;
      return (current) => ({ ...current, appointments: result });
    }
    case "documents": {
      const { documents, orders, appointments, documentAlerts } =
        await fetchPatientDocumentsTabBundle(id, {
          canViewCareHistory,
          canViewAppointments,
          cacheTtlMs: PATIENT_DETAIL_TAB_CACHE_TTL_MS,
          forceFresh,
          signal,
        });
      if (signal.aborted) return null;
      if (id && Array.isArray(documents)) publishPatientDocumentValidity(id, documents);
      return (current) => ({
        ...current,
        appointments,
        documentAlerts,
        documents,
        orders,
      });
    }
    case "contracts": {
      const result = await apiFetch<ContractItem[]>(
        `/patients/${id}/framework-contracts`,
        cachedInit,
      );
      if (signal.aborted) return null;
      return (current) => ({ ...current, contracts: result });
    }
    case "invoices": {
      const [result, financialSummary, financialLedger, servicePackages] = await Promise.all([
        apiFetch<InvoiceListResponse>(
          `/invoices?patient_id=${encodeURIComponent(id)}&per_page=50`,
          { signal },
        ),
        apiFetch<PatientFinancialSummary>(`/patients/${id}/financial-summary`, { signal }).catch(
          () => null,
        ),
        apiFetch<PatientFinancialLedger>(`/patients/${id}/financial-ledger`, { signal }).catch(
          () => null,
        ),
        apiFetch<PatientServicePackageItem[]>(`/patients/${id}/service-packages`, cachedInit).catch(
          () => [],
        ),
      ]);
      if (signal.aborted) return null;
      return (current) => ({
        ...current,
        financialLedger,
        financialSummary,
        invoices: result.items ?? [],
        servicePackages,
      });
    }
    case "workflow": {
      const result = await apiFetch<WorkflowChecklistResponse>(
        `/patients/${id}/workflow-checklist`,
        { signal },
      );
      if (signal.aborted) return null;
      return (current) => ({ ...current, workflowChecklist: result });
    }
    case "timeline": {
      const result = await apiFetch<{
        items: PatientTimelineItem[];
        total: number;
        limit: number;
        offset: number;
        has_more: boolean;
        summary?: {
          total: number;
          open: number;
          recent: number;
          entity_counts: Array<{ entity_type: string; count: number }>;
        };
        facets?: {
          categories: PatientTimelineFacet[];
          sources: PatientTimelineFacet[];
        };
      }>(`/patients/${id}/timeline?${timelineQuery}`, { signal });
      if (signal.aborted) return null;
      return (current) => ({
        ...current,
        timeline: result.items ?? [],
        timelineCategoryFacets: result.facets?.categories ?? [],
        timelineSourceFacets: result.facets?.sources ?? [],
        timelineSummary: {
          total: result.summary?.total ?? result.total ?? 0,
          open: result.summary?.open ?? 0,
          recent: result.summary?.recent ?? 0,
          entityCounts: (result.summary?.entity_counts ?? []).map((entry) => ({
            entityType: entry.entity_type,
            count: entry.count,
          })),
        },
        timelineTotal: result.total ?? 0,
      });
    }
    default:
      return null;
  }
}

function resetPatientDetailTabOnError(
  activeTab: UsePatientDetailTabDataArgs["activeTab"],
): PatientTabPayloadUpdate {
  return (current) => {
    switch (activeTab) {
      case "relations":
        return { ...current, relations: [] };
      case "orders":
        return { ...current, orders: [] };
      case "appointments":
        return { ...current, appointments: [] };
      case "documents":
        return { ...current, documentAlerts: null, documents: [] };
      case "contracts":
        return { ...current, contracts: [] };
      case "invoices":
        return {
          ...current,
          financialLedger: null,
          financialSummary: null,
          invoices: [],
          servicePackages: [],
        };
      case "workflow":
        return { ...current, workflowChecklist: null };
      case "timeline":
        return {
          ...current,
          timeline: [],
          timelineCategoryFacets: [],
          timelineSourceFacets: [],
          timelineSummary: {
            total: 0,
            open: 0,
            recent: 0,
            entityCounts: [],
          },
          timelineTotal: 0,
        };
      default:
        return current;
    }
  };
}

export function usePatientDetailTabData({
  activeTab,
  canViewAppointments,
  canViewCareHistory,
  canViewContracts,
  canViewDocuments,
  canViewInvoices,
  canViewOperationalSurface,
  deferredTimelineSearch,
  id,
  tabVersion,
  timelineCategoryFilter,
  timelineEntityFilter,
  timelineLimit,
  timelineOffset,
  timelineRangeFilter,
  timelineSourceFilter,
}: UsePatientDetailTabDataArgs) {
  const [
    { patientId: loadedPatientId, tabs, settledKeysByTab, errorByTab },
    dispatchTabData,
  ] = useReducer(
    patientDetailTabDataReducer,
    EMPTY_PATIENT_DETAIL_TAB_DATA_STATE,
  );

  const requestKey = buildPatientDetailTabRequestKey({
    activeTab,
    canViewAppointments,
    canViewCareHistory,
    canViewContracts,
    canViewDocuments,
    canViewInvoices,
    canViewOperationalSurface,
    deferredTimelineSearch,
    id,
    tabVersion,
    timelineCategoryFilter,
    timelineEntityFilter,
    timelineLimit,
    timelineOffset,
    timelineRangeFilter,
    timelineSourceFilter,
  });

  const timelineQuery =
    activeTab === "timeline"
      ? buildTimelineQueryString({
          deferredTimelineSearch,
          timelineCategoryFilter,
          timelineEntityFilter,
          timelineLimit,
          timelineOffset,
          timelineRangeFilter,
          timelineSourceFilter,
        })
      : "";

  const { isSuccessSettled, hasLoadedTabData, tabError, tabLoading } =
    patientDetailTabDataPresentation({
      activeTab,
      requestedPatientId: id,
      loadedPatientId,
      requestKey,
      settledKeysByTab,
      errorByTab,
    });

  useEffect(() => {
    if (!requestKey || !id || isSuccessSettled) return;

    const controller = new AbortController();
    const { signal } = controller;

    const patientId = id;
    const forceFresh = hasLoadedTabData && tabVersion > 0;

    async function loadTabData() {
      try {
        const update = await fetchPatientDetailTabUpdate({
          activeTab,
          canViewAppointments,
          canViewCareHistory,
          forceFresh,
          id: patientId,
          signal,
          timelineQuery,
        });
        if (!update) return;
        if (signal.aborted) return;
        startTransition(() => {
          dispatchTabData({
            type: "settle",
            patientId,
            tab: activeTab,
            requestKey,
            update,
          });
        });
      } catch (error: unknown) {
        if (signal.aborted) return;
        const message =
          error instanceof Error ? error.message : uiText("patients_error_load_tab_data");
        const resetUpdate = resetPatientDetailTabOnError(activeTab);
        startTransition(() => {
          dispatchTabData({
            type: "settle",
            patientId,
            tab: activeTab,
            requestKey,
            error: message,
            update: resetUpdate,
          });
        });
      }
    }

    void loadTabData();

    return () => {
      controller.abort();
    };
  }, [
    activeTab,
    canViewAppointments,
    canViewCareHistory,
    hasLoadedTabData,
    id,
    isSuccessSettled,
    requestKey,
    tabVersion,
    timelineQuery,
  ]);

  const activeTabs = loadedPatientId === (id ?? "") ? tabs : EMPTY_TAB_STATE;

  return {
    ...activeTabs,
    tabError,
    tabLoading,
  };
}
