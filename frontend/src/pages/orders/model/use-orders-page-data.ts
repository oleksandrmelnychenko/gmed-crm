import {
  startTransition,
  useCallback,
  useDeferredValue,
  useEffect,
  useReducer,
  useRef,
  useState,
  type Dispatch,
  type SetStateAction,
} from "react";
import { useSearchParams } from "react-router-dom";

import {
  ORDER_LOADED_EVENT,
  ORDER_NAV_REQUEST_EVENT,
} from "@/components/order-workspace-nav";
import { agencyServiceStoredName } from "@/lib/agency-service-labels";
import { clearApiCache } from "@/lib/api";
import {
  fetchOrderServiceGroup,
  fetchOrderServiceGroupLinePreview,
  fetchOrderServiceGroups,
  type OrderServiceGroupLinePreview,
} from "@/lib/api/clinical";
import { useLang } from "@/lib/i18n";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { fetchAgencyServices } from "@/pages/contracts/data/contracts-api";
import type { AgencyServiceItem } from "@/pages/contracts/model/types";

import {
  fetchOrderDebtQueue,
  fetchOrderDirectory,
  fetchOrderEconomics,
  fetchOrderWorkflowChecklist,
  fetchOrderWorkspace,
  fetchOrders,
  fetchPatientAssignments,
  fetchProviderDoctors,
} from "../data/order-api";
import type { OrderCommercialSubTab, OrderSectionKey } from "../sections";
import { runWithFinally } from "./async-task";
import { mergeOrderDraft } from "./order-draft";
import {
  orderDraftTarget,
  orderLoadErrorKey,
  type OrderDraftTarget,
} from "./order-load-error";
import {
  ORDER_STATUSES,
  blankLeistungForm,
  blankOrderExecutionForm,
  blankOrderFollowupForm,
  blankOrderPlanningForm,
  blankOrderProcessGateForm,
  isPartialOrderRead,
  orderExecutionToForm,
  orderFollowupToForm,
  orderPlanningToForm,
  orderProcessGatesToForm,
  orderServiceTariff,
  type orderPermissions,
} from "./order-model";
import { skipPassiveOrderRefresh } from "./order-realtime";
import {
  ORDER_REALTIME_EVENTS,
  resolveCompatibleAgencyServicePrice,
  type OrderPageLabels,
  type OrdersPagePatch,
  type OrdersPageState,
} from "./orders-page-helpers";
import type {
  DoctorOption,
  Leistung,
  LeistungFormState,
  OrderEconomics,
} from "./types";

type OrdersPermissions = ReturnType<typeof orderPermissions>;

const EMPTY_AGENCY_SERVICES: AgencyServiceItem[] = [];

type DeepLinkSheetsState = {
  createSheetState: { initialPatientId: string } | null;
  leistungSheetState: {
    form: LeistungFormState;
    appointmentId: string | null;
  } | null;
};

type DeepLinkSheetsAction =
  | {
      type: "setCreate";
      value: SetStateAction<DeepLinkSheetsState["createSheetState"]>;
    }
  | {
      type: "setLeistung";
      value: SetStateAction<DeepLinkSheetsState["leistungSheetState"]>;
    };

function deepLinkSheetsReducer(
  current: DeepLinkSheetsState,
  action: DeepLinkSheetsAction,
): DeepLinkSheetsState {
  if (action.type === "setCreate") {
    const next =
      typeof action.value === "function"
        ? action.value(current.createSheetState)
        : action.value;
    return Object.is(next, current.createSheetState)
      ? current
      : { ...current, createSheetState: next };
  }
  const next =
    typeof action.value === "function"
      ? action.value(current.leistungSheetState)
      : action.value;
  return Object.is(next, current.leistungSheetState)
    ? current
    : { ...current, leistungSheetState: next };
}

export type UseOrdersPageDataParams = {
  state: OrdersPageState;
  dispatch: Dispatch<OrdersPagePatch>;
  routeOrderId: string;
  isOrderRouteDetail: boolean;
  activeOrderSection: OrderSectionKey;
  activeCommercialSubTab: OrderCommercialSubTab;
  permissions: OrdersPermissions;
  canViewDebt: boolean;
  labels: OrderPageLabels;
  estimateLeistungen: Leistung[];
  hasProviderSheetOpen: boolean;
  hasAssignmentSheetOpen: boolean;
  closeExtraOrderSheets: () => void;
};

export function useOrdersPageData({
  state,
  dispatch,
  routeOrderId,
  isOrderRouteDetail,
  activeOrderSection,
  activeCommercialSubTab,
  permissions,
  canViewDebt,
  labels,
  estimateLeistungen,
  hasProviderSheetOpen,
  hasAssignmentSheetOpen,
  closeExtraOrderSheets,
}: UseOrdersPageDataParams) {
  const { t, lang } = useLang();
  const { staffGo } = useStaffNavigate();
  const [searchParams, setSearchParams] = useSearchParams();

  const {
    filters,
    orderDetail,
    providerDoctors,
    reloadNonce,
    selectedOrderId,
  } = state;

  const [sheets, dispatchSheets] = useReducer(deepLinkSheetsReducer, {
    createSheetState: null,
    leistungSheetState: null,
  });
  const { createSheetState, leistungSheetState } = sheets;

  const setCreateSheetState = useCallback(
    (value: SetStateAction<DeepLinkSheetsState["createSheetState"]>) => {
      dispatchSheets({ type: "setCreate", value });
    },
    [],
  );

  const setLeistungSheetState = useCallback(
    (value: SetStateAction<DeepLinkSheetsState["leistungSheetState"]>) => {
      dispatchSheets({ type: "setLeistung", value });
    },
    [],
  );

  const closeOrderBoundSheets = useCallback(() => {
    dispatchSheets({ type: "setLeistung", value: null });
    closeExtraOrderSheets();
  }, [closeExtraOrderSheets]);

  const resetOrderWorkspace = useCallback(() => {
    dispatch({
      selectedOrderId: null,
      orderDetail: null,
      orderServiceGroups: [],
      serviceGroupPreviews: {},
      serviceGroupsError: null,
      serviceGroupsLoading: false,
      generatingServiceGroupId: null,
      workflowChecklist: null,
      workflowAssignments: [],
      detailError: null,
      processGateError: null,
      processGateForm: blankOrderProcessGateForm(),
    });
    closeOrderBoundSheets();
  }, [closeOrderBoundSheets, dispatch]);

  const deferredSearch = useDeferredValue(filters.search);

  const workspaceLoadedAtRef = useRef(0);
  useEffect(() => {
    workspaceLoadedAtRef.current = Date.now();
  }, []);

  const providerDoctorsRef = useRef(providerDoctors);
  useEffect(() => {
    providerDoctorsRef.current = providerDoctors;
  }, [providerDoctors]);

  const [interpreterDaysEmptyState, setInterpreterDaysEmptyState] = useState<{
    orderId: string | null;
    empty: boolean;
  }>({ orderId: null, empty: false });
  const interpreterDaysEmpty =
    interpreterDaysEmptyState.orderId === selectedOrderId
      ? interpreterDaysEmptyState.empty
      : false;
  const setInterpreterDaysEmpty = useCallback(
    (next: SetStateAction<boolean>) => {
      setInterpreterDaysEmptyState((current) => {
        const currentEmpty =
          current.orderId === selectedOrderId ? current.empty : false;
        const resolved = typeof next === "function" ? next(currentEmpty) : next;
        if (current.orderId === selectedOrderId && current.empty === resolved) {
          return current;
        }
        return { orderId: selectedOrderId, empty: resolved };
      });
    },
    [selectedOrderId],
  );

  const [detailDraftState, setDetailDraftState] = useState<{
    orderId: string;
    nonce: number;
    target: OrderDraftTarget | null;
  } | null>(null);
  const detailDraftTarget =
    detailDraftState &&
    detailDraftState.orderId === selectedOrderId &&
    detailDraftState.nonce === reloadNonce
      ? detailDraftState.target
      : null;

  const [economicsState, setEconomicsState] = useState<{
    orderId: string;
    data: OrderEconomics | null;
    error: string | null;
  } | null>(null);

  const [agencyServicesState, setAgencyServicesState] = useState<{
    loaded: boolean;
    items: AgencyServiceItem[];
  }>({ loaded: false, items: [] });

  const directoryLoadedRef = useRef(false);
  const agencyServicesLoadedRef = useRef(false);
  const loadedWorkflowKeyRef = useRef<string | null>(null);
  const loadedAssignmentsKeyRef = useRef<string | null>(null);
  const loadedEconomicsKeyRef = useRef<string | null>(null);
  const loadedServiceGroupsKeyRef = useRef<string | null>(null);

  const triggerReload = useCallback(() => {
    workspaceLoadedAtRef.current = Date.now();
    startTransition(() => {
      dispatch((current) => ({ reloadNonce: current.reloadNonce + 1 }));
    });
  }, [dispatch]);

  const navOrderId = orderDetail?.id ?? null;
  const navOrderPhase = orderDetail?.phase ?? null;
  const navPartialRead = Boolean(orderDetail && isPartialOrderRead(orderDetail));
  useEffect(() => {
    if (!navOrderId || !navOrderPhase) return;
    const announce = () =>
      window.dispatchEvent(
        new CustomEvent(ORDER_LOADED_EVENT, {
          detail: {
            orderId: navOrderId,
            phase: navOrderPhase,
            partialRead: navPartialRead,
          },
        }),
      );
    const handleRequest = (event: Event) => {
      const detail = (event as CustomEvent<{ orderId?: string }>).detail;
      if (detail?.orderId === navOrderId) announce();
    };
    window.addEventListener(ORDER_NAV_REQUEST_EVENT, handleRequest);
    announce();
    return () => window.removeEventListener(ORDER_NAV_REQUEST_EVENT, handleRequest);
  }, [navOrderId, navOrderPhase, navPartialRead]);

  useDebouncedRealtimeSubscription(
    ORDER_REALTIME_EVENTS,
    (_event, events) => {
      if (!permissions.canViewPage) return;
      if (selectedOrderId && skipPassiveOrderRefresh(events, workspaceLoadedAtRef.current)) {
        return;
      }
      clearApiCache("/orders");
      clearApiCache("/orders/debt-management");
      clearApiCache("/concierge-services");

      const clearOrderCaches = (id: string) => {
        clearApiCache(`/orders/${id}`);
        clearApiCache(`/orders/${id}/workflow-checklist`);
        clearApiCache(`/orders/${id}/pipeline`);
        clearApiCache(`/orders/${id}/visit-invoices`);
        clearApiCache(`/orders/${id}/appointments/busy`);
        clearApiCache(`/documents?order_id=${id}`);
      };

      for (const event of events) {
        const eventOrderId =
          typeof event.payload?.order_id === "string" ? event.payload.order_id : null;
        if (event.entity_type === "order" && event.entity_id) {
          clearOrderCaches(event.entity_id);
        }
        if (eventOrderId) {
          clearOrderCaches(eventOrderId);
        }
      }

      if (selectedOrderId) {
        clearOrderCaches(selectedOrderId);
      }
      triggerReload();
    },
    250,
  );

  useEffect(() => {
    if (selectedOrderId) workspaceLoadedAtRef.current = Date.now();
  }, [selectedOrderId]);

  const ensureProviderDoctors = useCallback(
    async (providerId: string) => {
      if (!providerId) return [] as DoctorOption[];
      const cached = providerDoctorsRef.current[providerId];
      if (cached) return cached;

      const doctors = await fetchProviderDoctors(providerId);
      dispatch((current) => ({
        providerDoctors: {
          ...current.providerDoctors,
          [providerId]: doctors,
        },
      }));
      return doctors;
    },
    [dispatch],
  );

  useEffect(() => {
    const patientParam = searchParams.get("patient") ?? "";
    const providerParam = searchParams.get("provider") ?? "";
    const doctorParam = searchParams.get("doctor") ?? "";
    const taxonomyParam = searchParams.get("taxonomy") ?? "";
    const statusQuery = searchParams.get("status");
    const statusParam =
      statusQuery === null
        ? null
        : (ORDER_STATUSES.find((status) => status === statusQuery) ?? "");
    const legacyOrderParam = searchParams.get("order") ?? "";
    const createParam = searchParams.get("create") ?? "";

    if (!routeOrderId && legacyOrderParam) {
      const params = new URLSearchParams(searchParams);
      params.delete("order");
      const suffix = params.toString();
      staffGo(`/orders/${legacyOrderParam}${suffix ? `?${suffix}` : ""}`, {
        replace: true,
      });
      return;
    }

    dispatch((current) => {
      const nextStatus = statusParam !== null ? statusParam : current.filters.status;
      if (
        current.filters.patientId === patientParam &&
        current.filters.providerId === providerParam &&
        current.filters.doctorId === doctorParam &&
        current.filters.providerTaxonomyNodeId === taxonomyParam &&
        current.filters.status === nextStatus
      ) {
        return {};
      }
      return {
        filters: {
          ...current.filters,
          patientId: patientParam,
          providerId: providerParam,
          providerTaxonomyNodeId: taxonomyParam,
          doctorId: doctorParam,
          status: nextStatus,
        },
      };
    });

    if (routeOrderId && routeOrderId !== selectedOrderId) {
      loadedWorkflowKeyRef.current = null;
      loadedServiceGroupsKeyRef.current = null;
      loadedEconomicsKeyRef.current = null;
      dispatch({
        selectedOrderId: routeOrderId,
        detailLoading: true,
        detailError: null,
        phaseError: null,
        processGateError: null,
        planningError: null,
        executionError: null,
        followupError: null,
        workflowChecklist: null,
        workflowAssignments: [],
        orderServiceGroups: [],
        serviceGroupPreviews: {},
        serviceGroupsError: null,
      });
      closeOrderBoundSheets();
    } else if (!routeOrderId && selectedOrderId) {
      loadedWorkflowKeyRef.current = null;
      loadedAssignmentsKeyRef.current = null;
      loadedServiceGroupsKeyRef.current = null;
      loadedEconomicsKeyRef.current = null;
      resetOrderWorkspace();
    }

    if (createParam && permissions.canCreate) {
      dispatchSheets({
        type: "setCreate",
        value: { initialPatientId: patientParam },
      });
      const params = new URLSearchParams(searchParams);
      params.delete("create");
      setSearchParams(params, { replace: true });
    }
  }, [
    closeOrderBoundSheets,
    dispatch,
    permissions.canCreate,
    resetOrderWorkspace,
    routeOrderId,
    searchParams,
    selectedOrderId,
    setSearchParams,
    staffGo,
  ]);

  const needsDirectory =
    permissions.canViewPage &&
    (!isOrderRouteDetail ||
      hasProviderSheetOpen ||
      createSheetState !== null ||
      leistungSheetState !== null);

  useEffect(() => {
    if (!permissions.canViewPage) {
      directoryLoadedRef.current = false;
      return;
    }
    if (!needsDirectory || directoryLoadedRef.current) return;

    const controller = new AbortController();
    void fetchOrderDirectory(controller.signal)
      .then((directory) => {
        if (controller.signal.aborted) return;
        directoryLoadedRef.current = true;
        dispatch({
          patients: directory.patients,
          providers: directory.providers,
          taxonomyNodes: directory.taxonomyNodes,
        });
      })
      .catch(() => {
        if (!controller.signal.aborted) {
          dispatch({ patients: [], providers: [], taxonomyNodes: [] });
        }
      });
    return () => {
      controller.abort();
    };
  }, [dispatch, needsDirectory, permissions.canViewPage]);

  const addServiceParam = searchParams.get("add_service") ?? "";
  const needsAgencyServices =
    permissions.canAddLeistung &&
    (Boolean(addServiceParam) ||
      createSheetState !== null ||
      leistungSheetState !== null ||
      hasProviderSheetOpen ||
      (!isOrderRouteDetail && Boolean(selectedOrderId)) ||
      (isOrderRouteDetail &&
        (activeOrderSection === "planning" ||
          (activeOrderSection === "commercial" && activeCommercialSubTab === "services"))));

  useEffect(() => {
    if (!permissions.canAddLeistung) {
      agencyServicesLoadedRef.current = false;
      return;
    }
    if (!needsAgencyServices || agencyServicesLoadedRef.current) return;

    let cancelled = false;
    void fetchAgencyServices("/agency-services?active_only=true", {
      forceFresh: true,
    })
      .then((items) => {
        if (cancelled) return;
        agencyServicesLoadedRef.current = true;
        setAgencyServicesState({ loaded: true, items });
      })
      .catch(() => {
        if (cancelled) return;
        agencyServicesLoadedRef.current = true;
        setAgencyServicesState({ loaded: true, items: [] });
      });

    return () => {
      cancelled = true;
    };
  }, [needsAgencyServices, permissions.canAddLeistung]);

  const agencyServices = permissions.canAddLeistung
    ? agencyServicesState.items
    : EMPTY_AGENCY_SERVICES;
  const agencyServicesLoaded =
    !permissions.canAddLeistung || agencyServicesState.loaded;

  const isLeistungSheetOpen = leistungSheetState !== null;
  useEffect(() => {
    if (
      !addServiceParam ||
      !routeOrderId ||
      !orderDetail ||
      orderDetail.id !== routeOrderId ||
      !agencyServicesLoaded ||
      isLeistungSheetOpen
    ) {
      return;
    }

    const params = new URLSearchParams(searchParams);
    params.delete("add_service");
    setSearchParams(params, { replace: true });

    if (orderDetail.status === "completed" || orderDetail.status === "cancelled") {
      return;
    }

    const service = agencyServices.find((item) => item.id === addServiceParam);
    const selectedPrice = resolveCompatibleAgencyServicePrice(
      service,
      orderDetail.date_from,
      orderDetail.currency,
    );
    if (!service || !selectedPrice) {
      dispatch({
        detailError:
          lang === "de"
            ? "Die ausgewählte Katalogleistung ist nicht mehr aktiv oder nicht verfügbar."
            : "Выбранная позиция каталога больше не активна или недоступна.",
      });
      return;
    }

    const tariff = orderServiceTariff(estimateLeistungen, service.id);
    dispatchSheets({
      type: "setLeistung",
      value: {
        form: {
          ...blankLeistungForm(),
          agencyServiceId: service.id,
          agencyServicePriceVersionId: tariff?.priceVersionId ?? selectedPrice.id,
          description: agencyServiceStoredName(service.service_key, service.service_name, t),
          unitPrice: tariff?.unitPrice ?? String(selectedPrice.unit_price ?? ""),
          currency: selectedPrice.currency || orderDetail.currency || "EUR",
          vatRate: tariff?.vatRate ?? String(selectedPrice.vat_rate ?? "0"),
          discountPercent: tariff?.discountPercent ?? "",
        },
        appointmentId: null,
      },
    });
  }, [
    addServiceParam,
    agencyServices,
    agencyServicesLoaded,
    dispatch,
    estimateLeistungen,
    lang,
    isLeistungSheetOpen,
    orderDetail,
    routeOrderId,
    searchParams,
    setSearchParams,
    t,
  ]);

  useEffect(() => {
    if (!permissions.canViewPage || isOrderRouteDetail) return;

    let cancelled = false;
    dispatch({ loading: true, listError: null });

    if (
      filters.patientId !== (searchParams.get("patient") ?? "") ||
      filters.providerId !== (searchParams.get("provider") ?? "") ||
      filters.doctorId !== (searchParams.get("doctor") ?? "") ||
      filters.providerTaxonomyNodeId !== (searchParams.get("taxonomy") ?? "")
    ) {
      return;
    }

    const controller = new AbortController();
    async function loadOrders() {
      await runWithFinally(
        async () => {
          try {
            const params = new URLSearchParams();
            if (deferredSearch.trim()) params.set("search", deferredSearch.trim());
            if (filters.phase) params.set("phase", filters.phase);
            if (filters.status) params.set("status", filters.status);
            if (filters.patientId) params.set("patient_id", filters.patientId);
            if (searchParams.get("assigned") === "me") {
              params.set("assigned_to_me", "true");
            }
            if (!permissions.readsOnlyOrderPart) {
              if (filters.providerId) params.set("provider_id", filters.providerId);
              if (filters.providerTaxonomyNodeId) {
                params.set("provider_taxonomy_node_id", filters.providerTaxonomyNodeId);
              }
              if (filters.doctorId) params.set("doctor_id", filters.doctorId);
            }

            const queryString = params.toString();
            const response = await fetchOrders(
              `/orders${queryString ? `?${queryString}` : ""}`,
              {
                signal: controller.signal,
                forceFresh: true,
              },
            );
            if (cancelled) return;
            dispatch({ orders: response });
          } catch (error) {
            if (cancelled) return;
            dispatch({
              listError:
                error instanceof Error ? error.message : labels.l("orders_error_load_orders"),
              orders: [],
            });
          }
        },
        () => {
          if (!cancelled) dispatch({ loading: false });
        },
      );
    }

    void loadOrders();
    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [
    deferredSearch,
    dispatch,
    filters.doctorId,
    filters.patientId,
    filters.phase,
    filters.providerId,
    filters.providerTaxonomyNodeId,
    filters.status,
    isOrderRouteDetail,
    labels,
    permissions.canViewPage,
    permissions.readsOnlyOrderPart,
    reloadNonce,
    searchParams,
  ]);

  useEffect(() => {
    if (!permissions.canViewPage || !canViewDebt || isOrderRouteDetail) {
      dispatch({ debtQueue: [], debtQueueError: null, debtQueueLoading: false });
      return;
    }

    const controller = new AbortController();
    dispatch({ debtQueueLoading: true, debtQueueError: null });

    void fetchOrderDebtQueue(filters.providerTaxonomyNodeId, controller.signal)
      .then((response) => {
        if (!controller.signal.aborted) dispatch({ debtQueue: response });
      })
      .catch((error) => {
        if (!controller.signal.aborted) {
          dispatch({
            debtQueue: [],
            debtQueueError:
              error instanceof Error ? error.message : labels.l("orders_error_load_debt_queue"),
          });
        }
      })
      .finally(() => {
        if (!controller.signal.aborted) dispatch({ debtQueueLoading: false });
      });

    return () => {
      controller.abort();
    };
  }, [
    canViewDebt,
    dispatch,
    filters.providerTaxonomyNodeId,
    isOrderRouteDetail,
    labels,
    permissions.canViewPage,
    reloadNonce,
  ]);

  useEffect(() => {
    if (!filters.providerId) return;
    void ensureProviderDoctors(filters.providerId).catch(() => {
      dispatch((current) => ({
        providerDoctors: {
          ...current.providerDoctors,
          [filters.providerId]: [],
        },
      }));
    });
  }, [dispatch, ensureProviderDoctors, filters.providerId]);

  useEffect(() => {
    if (!selectedOrderId) {
      loadedWorkflowKeyRef.current = null;
      loadedAssignmentsKeyRef.current = null;
      loadedEconomicsKeyRef.current = null;
      loadedServiceGroupsKeyRef.current = null;
      dispatch({
        orderDetail: null,
        orderDocuments: [],
        orderServiceGroups: [],
        serviceGroupsError: null,
        serviceGroupsLoading: false,
        generatingServiceGroupId: null,
        workflowChecklist: null,
        workflowAssignments: [],
        processGateForm: blankOrderProcessGateForm(),
        processGateError: null,
        planningForm: blankOrderPlanningForm(),
        planningError: null,
        executionForm: blankOrderExecutionForm(),
        executionError: null,
        followupForm: blankOrderFollowupForm(),
        followupError: null,
      });
      return;
    }

    const currentOrderId = selectedOrderId;
    const currentReloadNonce = reloadNonce;
    const controller = new AbortController();
    dispatch((current) => ({
      detailLoading: current.orderDetail?.id !== current.selectedOrderId,
      detailError: null,
    }));

    void fetchOrderWorkspace(currentOrderId, {
      readsOnlyOrderPart: permissions.readsOnlyOrderPart,
      includeWorkflow: false,
      includeAssignments: false,
      signal: controller.signal,
    })
      .then((workspace) => {
        if (controller.signal.aborted) return;
        dispatch((current) => {
          const previous = current.orderDetail;
          const sameOrder = previous?.id === workspace.detail.id;
          const merge = <T extends object>(draft: T, before: T, incoming: T) =>
            sameOrder ? mergeOrderDraft(draft, before, incoming) : incoming;
          return {
            orderDetail: workspace.detail,
            orderDocuments: workspace.documents,
            processGateForm: merge(
              current.processGateForm,
              orderProcessGatesToForm(previous?.process_gates),
              orderProcessGatesToForm(workspace.detail.process_gates),
            ),
            planningForm: merge(
              current.planningForm,
              orderPlanningToForm(previous?.planning_preparation),
              orderPlanningToForm(workspace.detail.planning_preparation),
            ),
            executionForm: merge(
              current.executionForm,
              orderExecutionToForm(previous?.execution_flow),
              orderExecutionToForm(workspace.detail.execution_flow),
            ),
            followupForm: merge(
              current.followupForm,
              orderFollowupToForm(previous?.followup_flow),
              orderFollowupToForm(workspace.detail.followup_flow),
            ),
            ...(!sameOrder
              ? {
                  workflowChecklist: null,
                  workflowAssignments: [],
                  processGateError: null,
                  planningError: null,
                  executionError: null,
                  followupError: null,
                  phaseError: null,
                }
              : {}),
          };
        });
        window.dispatchEvent(
          new CustomEvent("gmed:order-phase-changed", {
            detail: {
              orderId: workspace.detail.id,
              phase: workspace.detail.phase,
            },
          }),
        );
      })
      .catch((error) => {
        if (controller.signal.aborted) return;
        const translatedKey = orderLoadErrorKey(error);
        setDetailDraftState({
          orderId: currentOrderId,
          nonce: currentReloadNonce,
          target: orderDraftTarget(error),
        });
        dispatch((current) => ({
          orderDetail:
            current.orderDetail?.id === current.selectedOrderId ? current.orderDetail : null,
          detailError: translatedKey
            ? labels.l(translatedKey)
            : error instanceof Error
              ? error.message
              : labels.l("orders_error_load_order"),
        }));
      })
      .finally(() => {
        if (!controller.signal.aborted) dispatch({ detailLoading: false });
      });

    return () => {
      controller.abort();
    };
  }, [dispatch, labels, permissions.readsOnlyOrderPart, reloadNonce, selectedOrderId]);

  const needsWorkflowChecklist = Boolean(
    selectedOrderId &&
      !permissions.readsOnlyOrderPart &&
      (!isOrderRouteDetail || activeOrderSection === "followup"),
  );

  useEffect(() => {
    if (!selectedOrderId || permissions.readsOnlyOrderPart) {
      loadedWorkflowKeyRef.current = null;
      return;
    }
    if (!needsWorkflowChecklist) return;
    const requestKey = `${selectedOrderId}:${reloadNonce}`;
    if (loadedWorkflowKeyRef.current === requestKey) return;

    const currentOrderId = selectedOrderId;
    const controller = new AbortController();
    void fetchOrderWorkflowChecklist(currentOrderId, controller.signal)
      .then((workflow) => {
        if (controller.signal.aborted) return;
        loadedWorkflowKeyRef.current = requestKey;
        dispatch({ workflowChecklist: workflow });
      })
      .catch(() => {
        if (controller.signal.aborted) return;
        loadedWorkflowKeyRef.current = requestKey;
        dispatch({ workflowChecklist: null });
      });

    return () => {
      controller.abort();
    };
  }, [
    dispatch,
    needsWorkflowChecklist,
    permissions.readsOnlyOrderPart,
    reloadNonce,
    selectedOrderId,
  ]);

  const detailPatientId = orderDetail?.patient_id || null;
  const needsWorkflowAssignments = Boolean(
    detailPatientId && !permissions.readsOnlyOrderPart && hasAssignmentSheetOpen,
  );

  useEffect(() => {
    if (!detailPatientId || permissions.readsOnlyOrderPart) {
      loadedAssignmentsKeyRef.current = null;
      return;
    }
    if (!needsWorkflowAssignments) return;
    const requestKey = `${detailPatientId}:${reloadNonce}`;
    if (loadedAssignmentsKeyRef.current === requestKey) return;

    const controller = new AbortController();
    void fetchPatientAssignments(detailPatientId, controller.signal)
      .then((assignments) => {
        if (controller.signal.aborted) return;
        loadedAssignmentsKeyRef.current = requestKey;
        dispatch({ workflowAssignments: assignments });
      })
      .catch(() => {
        if (controller.signal.aborted) return;
        loadedAssignmentsKeyRef.current = requestKey;
        dispatch({ workflowAssignments: [] });
      });

    return () => {
      controller.abort();
    };
  }, [
    detailPatientId,
    dispatch,
    needsWorkflowAssignments,
    permissions.readsOnlyOrderPart,
    reloadNonce,
  ]);

  const needsOrderEconomics = Boolean(
    selectedOrderId &&
      !permissions.readsOnlyOrderPart &&
      (!isOrderRouteDetail ||
        activeOrderSection === "overview" ||
        (activeOrderSection === "commercial" && activeCommercialSubTab === "invoices")),
  );

  useEffect(() => {
    if (!selectedOrderId || permissions.readsOnlyOrderPart) {
      loadedEconomicsKeyRef.current = null;
      return;
    }
    if (!needsOrderEconomics) return;
    const requestKey = `${selectedOrderId}:${reloadNonce}`;
    if (loadedEconomicsKeyRef.current === requestKey) return;

    const currentOrderId = selectedOrderId;
    const controller = new AbortController();
    void fetchOrderEconomics(currentOrderId, controller.signal)
      .then((value) => {
        if (controller.signal.aborted) return;
        loadedEconomicsKeyRef.current = requestKey;
        setEconomicsState({ orderId: currentOrderId, data: value, error: null });
      })
      .catch((error) => {
        if (controller.signal.aborted) return;
        loadedEconomicsKeyRef.current = requestKey;
        setEconomicsState({
          orderId: currentOrderId,
          data: null,
          error: error instanceof Error ? error.message : String(error),
        });
      });
    return () => {
      controller.abort();
    };
  }, [
    needsOrderEconomics,
    permissions.readsOnlyOrderPart,
    reloadNonce,
    selectedOrderId,
  ]);

  const economicsForSelected =
    !permissions.readsOnlyOrderPart && economicsState?.orderId === selectedOrderId
      ? economicsState
      : null;
  const orderEconomics = economicsForSelected?.data ?? null;
  const orderEconomicsError = economicsForSelected?.error ?? null;
  const orderEconomicsLoading = Boolean(needsOrderEconomics && !economicsForSelected);

  const needsServiceGroups = Boolean(
    selectedOrderId &&
      !permissions.readsOnlyOrderPart &&
      (!isOrderRouteDetail ||
        (activeOrderSection === "commercial" && activeCommercialSubTab === "services")),
  );

  useEffect(() => {
    if (!selectedOrderId || permissions.readsOnlyOrderPart) {
      loadedServiceGroupsKeyRef.current = null;
      dispatch({
        orderServiceGroups: [],
        serviceGroupPreviews: {},
        serviceGroupsError: null,
        serviceGroupsLoading: false,
      });
      return;
    }
    if (!needsServiceGroups) return;
    const requestKey = `${selectedOrderId}:${reloadNonce}`;
    if (loadedServiceGroupsKeyRef.current === requestKey) return;

    const currentOrderId = selectedOrderId;
    let cancelled = false;
    dispatch({ serviceGroupsLoading: true, serviceGroupsError: null });

    async function loadServiceGroups() {
      await runWithFinally(
        async () => {
          try {
            const groups = await fetchOrderServiceGroups(currentOrderId);
            const entries = await Promise.all(
              groups.map(async (group) => {
                const [detailed, preview] = await Promise.all([
                  fetchOrderServiceGroup(group.id)
                    .then((detail) => ({
                      ...group,
                      ...detail,
                      generated_line_count:
                        detail.generated_line_count ?? group.generated_line_count,
                    }))
                    .catch(() => ({ ...group, participants: group.participants ?? [] })),
                  fetchOrderServiceGroupLinePreview(group.id).catch(() => null),
                ]);
                return { detailed, preview };
              }),
            );
            if (cancelled) return;
            loadedServiceGroupsKeyRef.current = requestKey;
            const detailedGroups = entries.map((entry) => entry.detailed);
            const previewEntries: Array<readonly [string, OrderServiceGroupLinePreview]> = [];
            for (const entry of entries) {
              if (entry.preview) {
                previewEntries.push([entry.detailed.id, entry.preview]);
              }
            }
            dispatch({
              orderServiceGroups: detailedGroups,
              serviceGroupPreviews: Object.fromEntries(previewEntries),
            });
          } catch (error) {
            if (cancelled) return;
            dispatch({
              orderServiceGroups: [],
              serviceGroupPreviews: {},
              serviceGroupsError:
                error instanceof Error ? error.message : t.orders_service_groups_failed_load,
            });
          }
        },
        () => {
          if (!cancelled) dispatch({ serviceGroupsLoading: false });
        },
      );
    }

    void loadServiceGroups();
    return () => {
      cancelled = true;
    };
  }, [
    dispatch,
    needsServiceGroups,
    permissions.readsOnlyOrderPart,
    reloadNonce,
    selectedOrderId,
    t.orders_service_groups_failed_load,
  ]);

  return {
    createSheetState,
    setCreateSheetState,
    leistungSheetState,
    setLeistungSheetState,
    closeOrderBoundSheets,
    resetOrderWorkspace,
    triggerReload,
    ensureProviderDoctors,
    interpreterDaysEmpty,
    setInterpreterDaysEmpty,
    detailDraftTarget,
    orderEconomics,
    orderEconomicsLoading,
    orderEconomicsError,
    agencyServices,
    agencyServicesLoaded,
  };
}
