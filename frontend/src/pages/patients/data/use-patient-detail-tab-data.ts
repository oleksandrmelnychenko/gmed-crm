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

type UsePatientDetailTabDataArgs = {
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
  settledKey: string;
  error: string;
};

type PatientDetailTabDataAction = {
  type: "settle";
  patientId: string;
  requestKey: string;
  update: (current: TabState) => TabState;
  error?: string;
};

const EMPTY_PATIENT_DETAIL_TAB_DATA_STATE: PatientDetailTabDataState = {
  patientId: "",
  tabs: EMPTY_TAB_STATE,
  settledKey: "",
  error: "",
};

function patientDetailTabDataReducer(
  state: PatientDetailTabDataState,
  action: PatientDetailTabDataAction,
): PatientDetailTabDataState {
  switch (action.type) {
    case "settle": {
      const baseTabs =
        state.patientId === action.patientId ? state.tabs : EMPTY_TAB_STATE;
      return {
        patientId: action.patientId,
        tabs: action.update(baseTabs),
        settledKey: action.requestKey,
        error: action.error ?? "",
      };
    }
    default:
      return state;
  }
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
  const [{ patientId: loadedPatientId, tabs, settledKey, error }, dispatchTabData] = useReducer(
    patientDetailTabDataReducer,
    EMPTY_PATIENT_DETAIL_TAB_DATA_STATE,
  );

  const requestKey =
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
      ? ""
      : [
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

  useEffect(() => {
    if (!requestKey || !id) return;

    const controller = new AbortController();
    const { signal } = controller;

    async function loadTabData() {
      try {
        switch (activeTab) {
          case "relations": {
            const result = await apiFetch<RelationItem[]>(`/patients/${id}/relations`, { signal });
            if (signal.aborted) return;
            startTransition(() => {
              dispatchTabData({
                type: "settle",
                patientId: id ?? "",
                requestKey,
                update: (current) => ({ ...current, relations: result }),
              });
            });
            break;
          }
          case "orders": {
            const result = await apiFetch<OrderItem[]>(`/patients/${id}/orders`, { signal });
            if (signal.aborted) return;
            startTransition(() => {
              dispatchTabData({
                type: "settle",
                patientId: id ?? "",
                requestKey,
                update: (current) => ({ ...current, orders: result }),
              });
            });
            break;
          }
          case "appointments": {
            const result = (
              await apiFetch<AppointmentItem[]>(`/patients/${id}/appointments`, { signal })
            ).map((item) => localizeBlockedAppointmentTitle(item));
            if (signal.aborted) return;
            startTransition(() => {
              dispatchTabData({
                type: "settle",
                patientId: id ?? "",
                requestKey,
                update: (current) => ({ ...current, appointments: result }),
              });
            });
            break;
          }
          case "documents": {
            const documents = await apiFetch<DocumentItem[]>(`/patients/${id}/documents`, { signal });
            if (id && !signal.aborted && Array.isArray(documents)) publishPatientDocumentValidity(id, documents);
            const [orders, appointments, documentAlerts]: [
              OrderItem[],
              AppointmentItem[],
              DocumentAlerts | null,
            ] = canViewCareHistory
              ? await Promise.all([
                  apiFetch<OrderItem[]>(`/patients/${id}/orders`, { signal }).catch(() => []),
                  // Billing reads the care history without the calendar.
                  canViewAppointments
                    ? apiFetch<AppointmentItem[]>(`/patients/${id}/appointments`, { signal }).catch(() => [])
                    : Promise.resolve([]),
                  apiFetch<DocumentAlerts>(`/patients/${id}/document-alerts`, { signal }).catch(() => null),
                ])
              : [[], [], null];
            if (signal.aborted) return;
            startTransition(() => {
              dispatchTabData({
                type: "settle",
                patientId: id ?? "",
                requestKey,
                update: (current) => ({
                  ...current,
                  appointments,
                  documentAlerts,
                  documents,
                  orders,
                }),
              });
            });
            break;
          }
          case "contracts": {
            const result = await apiFetch<ContractItem[]>(`/patients/${id}/framework-contracts`, { signal });
            if (signal.aborted) return;
            startTransition(() => {
              dispatchTabData({
                type: "settle",
                patientId: id ?? "",
                requestKey,
                update: (current) => ({ ...current, contracts: result }),
              });
            });
            break;
          }
          case "invoices": {
            const [result, financialSummary, financialLedger, servicePackages] =
              await Promise.all([
                apiFetch<InvoiceListResponse>(
                  `/invoices?patient_id=${encodeURIComponent(id ?? "")}&per_page=50`,
                  { signal },
                ),
                apiFetch<PatientFinancialSummary>(
                  `/patients/${id}/financial-summary`,
                  { signal },
                ).catch(() => null),
                apiFetch<PatientFinancialLedger>(
                  `/patients/${id}/financial-ledger`,
                  { signal },
                ).catch(() => null),
                apiFetch<PatientServicePackageItem[]>(
                  `/patients/${id}/service-packages`,
                  { signal },
                ).catch(() => []),
              ]);
            if (signal.aborted) return;
            startTransition(() => {
              dispatchTabData({
                type: "settle",
                patientId: id ?? "",
                requestKey,
                update: (current) => ({
                  ...current,
                  financialLedger,
                  financialSummary,
                  invoices: result.items ?? [],
                  servicePackages,
                }),
              });
            });
            break;
          }
          case "workflow": {
            const result = await apiFetch<WorkflowChecklistResponse>(`/patients/${id}/workflow-checklist`, { signal });
            if (signal.aborted) return;
            startTransition(() => {
              dispatchTabData({
                type: "settle",
                patientId: id ?? "",
                requestKey,
                update: (current) => ({ ...current, workflowChecklist: result }),
              });
            });
            break;
          }
          case "timeline": {
            const params = new URLSearchParams();
            if (timelineEntityFilter !== "all") params.set("entity_type", timelineEntityFilter);
            if (timelineCategoryFilter !== "all") params.set("category", timelineCategoryFilter);
            if (timelineSourceFilter !== "all") params.set("source", timelineSourceFilter);
            if (timelineRangeFilter !== "all") params.set("range", timelineRangeFilter);
            if (deferredTimelineSearch.trim()) params.set("search", deferredTimelineSearch.trim());
            params.set("limit", String(timelineLimit));
            params.set("offset", String(timelineOffset));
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
            }>(`/patients/${id}/timeline?${params.toString()}`, { signal });
            if (signal.aborted) return;
            startTransition(() => {
              dispatchTabData({
                type: "settle",
                patientId: id ?? "",
                requestKey,
                update: (current) => ({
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
                }),
              });
            });
            break;
          }
          default:
            break;
        }
      } catch (error: unknown) {
        if (signal.aborted) return;
        const message = error instanceof Error ? error.message : uiText("patients_error_load_tab_data");
        startTransition(() => {
          dispatchTabData({
            type: "settle",
            patientId: id ?? "",
            requestKey,
            error: message,
            update: (current) => {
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
            },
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
    deferredTimelineSearch,
    id,
    requestKey,
    timelineCategoryFilter,
    timelineEntityFilter,
    timelineLimit,
    timelineOffset,
    timelineRangeFilter,
    timelineSourceFilter,
  ]);

  const activeTabs = loadedPatientId === (id ?? "") ? tabs : EMPTY_TAB_STATE;

  return {
    ...activeTabs,
    tabError: requestKey && settledKey === requestKey ? error : "",
    tabLoading: Boolean(requestKey) && settledKey !== requestKey,
  };
}
