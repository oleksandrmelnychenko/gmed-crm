import {
  startTransition,
  useCallback,
  useDeferredValue,
  useEffect,
  useRef,
  useState,
  type Dispatch,
  type SetStateAction,
} from "react";
import type { NavigateOptions, SetURLSearchParams } from "react-router-dom";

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
import { fetchAgencyServices } from "@/pages/contracts/data/contracts-api";
import type { AgencyServiceItem } from "@/pages/contracts/model/types";

import {
  fetchOrderDebtQueue,
  fetchOrderDirectory,
  fetchOrderEconomics,
  fetchOrderWorkspace,
  fetchOrders,
  fetchProviderDoctors,
} from "../data/order-api";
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

type UseOrdersPageDataParams = {
  state: OrdersPageState;
  dispatch: Dispatch<OrdersPagePatch>;
  routeOrderId: string;
  isOrderRouteDetail: boolean;
  searchParams: URLSearchParams;
  setSearchParams: SetURLSearchParams;
  staffGo: (to: string, options?: NavigateOptions) => void;
  permissions: OrdersPermissions;
  canViewDebt: boolean;
  labels: OrderPageLabels;
  estimateLeistungen: Leistung[];
  isLeistungSheetOpen: boolean;
  setLeistungSheetState: Dispatch<
    SetStateAction<{ form: LeistungFormState; appointmentId: string | null } | null>
  >;
  setCreateSheetState: Dispatch<SetStateAction<{ initialPatientId: string } | null>>;
  closeOrderBoundSheets: () => void;
  resetOrderWorkspace: () => void;
};

export function useOrdersPageData({
  state,
  dispatch,
  routeOrderId,
  isOrderRouteDetail,
  searchParams,
  setSearchParams,
  staffGo,
  permissions,
  canViewDebt,
  labels,
  estimateLeistungen,
  isLeistungSheetOpen,
  setLeistungSheetState,
  setCreateSheetState,
  closeOrderBoundSheets,
  resetOrderWorkspace,
}: UseOrdersPageDataParams) {
  const { t, lang } = useLang();

  const {
    filters,
    orderDetail,
    providerDoctors,
    reloadNonce,
    selectedOrderId,
  } = state;

  const deferredSearch = useDeferredValue(filters.search);

  const workspaceLoadedAtRef = useRef(0);
  useEffect(() => {
    workspaceLoadedAtRef.current = Date.now();
  }, []);

  const [interpreterDaysEmpty, setInterpreterDaysEmpty] = useState(false);
  const [detailDraftTarget, setDetailDraftTarget] = useState<OrderDraftTarget | null>(null);
  const [orderEconomics, setOrderEconomics] = useState<OrderEconomics | null>(null);
  const [orderEconomicsLoading, setOrderEconomicsLoading] = useState(false);
  const [orderEconomicsError, setOrderEconomicsError] = useState<string | null>(null);
  const [agencyServices, setAgencyServices] = useState<AgencyServiceItem[]>([]);
  const [agencyServicesLoaded, setAgencyServicesLoaded] = useState(false);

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
    setInterpreterDaysEmpty(false);
    if (selectedOrderId) workspaceLoadedAtRef.current = Date.now();
  }, [selectedOrderId]);

  const ensureProviderDoctors = useCallback(
    async (providerId: string) => {
      if (!providerId) return [] as DoctorOption[];
      const cached = providerDoctors[providerId];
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
    [dispatch, providerDoctors],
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
      dispatch({
        selectedOrderId: routeOrderId,
        detailLoading: true,
        detailError: null,
        phaseError: null,
        processGateError: null,
        planningError: null,
        executionError: null,
        followupError: null,
        orderServiceGroups: [],
        serviceGroupPreviews: {},
        serviceGroupsError: null,
      });
      closeOrderBoundSheets();
    } else if (!routeOrderId && selectedOrderId) {
      resetOrderWorkspace();
    }

    if (createParam && permissions.canCreate) {
      setCreateSheetState({ initialPatientId: patientParam });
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
    setCreateSheetState,
    setSearchParams,
    staffGo,
  ]);

  useEffect(() => {
    if (!permissions.canViewPage) return;

    let cancelled = false;
    void fetchOrderDirectory()
      .then((directory) => {
        if (!cancelled) {
          dispatch({
            patients: directory.patients,
            providers: directory.providers,
            taxonomyNodes: directory.taxonomyNodes,
          });
        }
      })
      .catch(() => {
        if (!cancelled) {
          dispatch({ patients: [], providers: [], taxonomyNodes: [] });
        }
      });
    return () => {
      cancelled = true;
    };
  }, [dispatch, permissions.canViewPage]);

  useEffect(() => {
    if (!permissions.canAddLeistung) {
      setAgencyServices([]);
      setAgencyServicesLoaded(true);
      return;
    }

    let cancelled = false;
    setAgencyServicesLoaded(false);
    void fetchAgencyServices("/agency-services?active_only=true", {
      forceFresh: true,
    })
      .then((items) => {
        if (!cancelled) setAgencyServices(items);
      })
      .catch(() => {
        if (!cancelled) setAgencyServices([]);
      })
      .finally(() => {
        if (!cancelled) setAgencyServicesLoaded(true);
      });

    return () => {
      cancelled = true;
    };
  }, [permissions.canAddLeistung]);

  useEffect(() => {
    const agencyServiceId = searchParams.get("add_service") ?? "";
    if (
      !agencyServiceId ||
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

    const service = agencyServices.find((item) => item.id === agencyServiceId);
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
    setLeistungSheetState({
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
    });
  }, [
    agencyServices,
    agencyServicesLoaded,
    dispatch,
    estimateLeistungen,
    lang,
    isLeistungSheetOpen,
    orderDetail,
    routeOrderId,
    searchParams,
    setLeistungSheetState,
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
        const response = await fetchOrders(`/orders${queryString ? `?${queryString}` : ""}`, {
          signal: controller.signal,
          forceFresh: true,
        });
        if (cancelled) return;
        dispatch({ orders: response });
      } catch (error) {
        if (cancelled) return;
        dispatch({
          listError:
            error instanceof Error ? error.message : labels.l("orders_error_load_orders"),
          orders: [],
        });
      } finally {
        if (!cancelled) dispatch({ loading: false });
      }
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
    if (!permissions.canViewPage || !canViewDebt) {
      dispatch({ debtQueue: [], debtQueueError: null, debtQueueLoading: false });
      return;
    }

    let cancelled = false;
    dispatch({ debtQueueLoading: true, debtQueueError: null });

    void fetchOrderDebtQueue(filters.providerTaxonomyNodeId)
      .then((response) => {
        if (!cancelled) dispatch({ debtQueue: response });
      })
      .catch((error) => {
        if (!cancelled) {
          dispatch({
            debtQueue: [],
            debtQueueError:
              error instanceof Error ? error.message : labels.l("orders_error_load_debt_queue"),
          });
        }
      })
      .finally(() => {
        if (!cancelled) dispatch({ debtQueueLoading: false });
      });

    return () => {
      cancelled = true;
    };
  }, [
    canViewDebt,
    dispatch,
    filters.providerTaxonomyNodeId,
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
      setOrderEconomics(null);
      setOrderEconomicsError(null);
      return;
    }

    const currentOrderId = selectedOrderId;
    let cancelled = false;
    setDetailDraftTarget(null);
    dispatch((current) => ({
      detailLoading: current.orderDetail?.id !== current.selectedOrderId,
      detailError: null,
    }));

    void fetchOrderWorkspace(currentOrderId, {
      readsOnlyOrderPart: permissions.readsOnlyOrderPart,
    })
      .then((workspace) => {
        if (cancelled) return;
        dispatch((current) => {
          const previous = current.orderDetail;
          const sameOrder = previous?.id === workspace.detail.id;
          const merge = <T extends object>(draft: T, before: T, incoming: T) =>
            sameOrder ? mergeOrderDraft(draft, before, incoming) : incoming;
          return {
            orderDetail: workspace.detail,
            orderDocuments: workspace.documents,
            workflowChecklist: workspace.workflow,
            workflowAssignments: workspace.assignments,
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
        if (cancelled) return;
        const translatedKey = orderLoadErrorKey(error);
        setDetailDraftTarget(orderDraftTarget(error));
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
        if (!cancelled) dispatch({ detailLoading: false });
      });

    return () => {
      cancelled = true;
    };
  }, [dispatch, labels, permissions.readsOnlyOrderPart, reloadNonce, selectedOrderId]);

  useEffect(() => {
    if (!selectedOrderId || permissions.readsOnlyOrderPart) return;
    const currentOrderId = selectedOrderId;
    let cancelled = false;
    setOrderEconomics((current) => (current?.order_id === currentOrderId ? current : null));
    setOrderEconomicsLoading(true);
    setOrderEconomicsError(null);
    void fetchOrderEconomics(currentOrderId)
      .then((value) => {
        if (!cancelled) setOrderEconomics(value);
      })
      .catch((error) => {
        if (cancelled) return;
        setOrderEconomics(null);
        setOrderEconomicsError(error instanceof Error ? error.message : String(error));
      })
      .finally(() => {
        if (!cancelled) setOrderEconomicsLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [permissions.readsOnlyOrderPart, reloadNonce, selectedOrderId]);

  useEffect(() => {
    if (!selectedOrderId || permissions.readsOnlyOrderPart) {
      dispatch({
        orderServiceGroups: [],
        serviceGroupPreviews: {},
        serviceGroupsError: null,
        serviceGroupsLoading: false,
      });
      return;
    }

    const currentOrderId = selectedOrderId;
    let cancelled = false;
    dispatch({ serviceGroupsLoading: true, serviceGroupsError: null });

    async function loadServiceGroups() {
      try {
        const groups = await fetchOrderServiceGroups(currentOrderId);
        const detailedGroups = await Promise.all(
          groups.map(async (group) => {
            try {
              const detail = await fetchOrderServiceGroup(group.id);
              return {
                ...group,
                ...detail,
                generated_line_count:
                  detail.generated_line_count ?? group.generated_line_count,
              };
            } catch {
              return { ...group, participants: group.participants ?? [] };
            }
          }),
        );
        if (cancelled) return;
        dispatch({ orderServiceGroups: detailedGroups });
        const previews = await Promise.all(
          detailedGroups.map(async (group) => {
            try {
              return [group.id, await fetchOrderServiceGroupLinePreview(group.id)] as const;
            } catch {
              return null;
            }
          }),
        );
        if (cancelled) return;
        dispatch({
          serviceGroupPreviews: Object.fromEntries(
            previews.filter(Boolean) as Array<readonly [string, OrderServiceGroupLinePreview]>,
          ),
        });
      } catch (error) {
        if (cancelled) return;
        dispatch({
          orderServiceGroups: [],
          serviceGroupPreviews: {},
          serviceGroupsError:
            error instanceof Error ? error.message : t.orders_service_groups_failed_load,
        });
      } finally {
        if (!cancelled) dispatch({ serviceGroupsLoading: false });
      }
    }

    void loadServiceGroups();
    return () => {
      cancelled = true;
    };
  }, [
    dispatch,
    permissions.readsOnlyOrderPart,
    reloadNonce,
    selectedOrderId,
    t.orders_service_groups_failed_load,
  ]);

  return {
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
