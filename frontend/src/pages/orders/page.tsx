import {
  Suspense,
  lazy,
  startTransition,
  useCallback,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
  type SetStateAction,
} from "react";
import { useParams, useSearchParams } from "react-router-dom";
import { OrderWorkspaceNav } from "@/components/order-workspace-nav";
import { ReadOnlyScope } from "@/components/read-only-scope";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { hasCapability } from "@/lib/permissions";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { cn } from "@/lib/utils";
import type {
  CompanyFinancialAccount,
  CompanyProviderLiability,
} from "@/pages/company-finance/types";
import {
  DEFAULT_FILTERS,
  ORDER_STATUSES,
  blankOrderExecutionForm,
  blankOrderFollowupForm,
  blankOrderPlanningForm,
  blankOrderProcessGateForm,
  orderPermissions,
} from "./model/order-model";
import {
  buildOrderWorkspaceHref,
  createOrderPageLabels,
  createOrdersPageFieldPatch,
  ordersPageReducer,
  type OrdersPageState,
} from "./model/orders-page-helpers";
import type { LeistungFormState } from "./model/types";
import { useOrdersPageActions } from "./model/use-orders-page-actions";
import { useOrdersPageData } from "./model/use-orders-page-data";
import { useOrdersPageDerived } from "./model/use-orders-page-derived";
import {
  DEFAULT_ORDER_SECTION,
  type OrderPlanningStep,
  type OrderSectionKey,
  normalizeOrderSectionKey,
  resolveOrderCommercialSubTab,
  resolveOrderFollowupSubTab,
  resolveOrderPlanningStep,
} from "./sections";
import type { CancelLeistungTarget } from "./ui/cancel-leistung-dialog";
import type { DeliverLeistungTarget } from "./ui/deliver-leistung-dialog";
import type { VisitClinicInvoiceTarget } from "./ui/order-after-visits";
import type { BasketOutlayDraft } from "./ui/order-basket-panel";
import { EmptyState, OrderSectionLoadingFallback } from "./ui/shared/orders-primitives";
import type { PlannedCostEditorTarget } from "./ui/sheets/order-planned-cost-sheet";

const LazyOrdersListSection = lazy(async () => {
  const mod = await import("./ui/sections/orders-list-section");
  return { default: mod.OrdersListSection };
});

const LazyOrderDetailWorkspace = lazy(async () => {
  const mod = await import("./ui/sections/order-detail-workspace");
  return { default: mod.OrderDetailWorkspace };
});

const LazyOrderPageOverlays = lazy(async () => {
  const mod = await import("./ui/sheets/order-page-overlays");
  return { default: mod.OrderPageOverlays };
});

function createInitialOrdersPageState(seed: {
  patientContextId: string;
  routeOrderId: string;
  searchParams: URLSearchParams;
}): OrdersPageState {
  return {
    filters: {
      ...DEFAULT_FILTERS,
      patientId: seed.patientContextId,
      providerId: seed.searchParams.get("provider") ?? "",
      doctorId: seed.searchParams.get("doctor") ?? "",
      providerTaxonomyNodeId: seed.searchParams.get("taxonomy") ?? "",
      status: ORDER_STATUSES.find((status) => status === seed.searchParams.get("status")) ?? "",
    },
    orders: [],
    loading: true,
    listError: null,
    reloadNonce: 0,
    patients: [],
    providers: [],
    taxonomyNodes: [],
    providerDoctors: {},
    orderDocuments: [],
    selectedOrderId: seed.routeOrderId || null,
    orderDetail: null,
    orderServiceGroups: [],
    serviceGroupPreviews: {},
    serviceGroupsLoading: false,
    serviceGroupsError: null,
    generatingServiceGroupId: null,
    workflowChecklist: null,
    workflowAssignments: [],
    detailLoading: false,
    detailError: null,
    phaseSaving: false,
    phaseError: null,
    approvingLeistungId: null,
    workflowBusy: false,
    processGateBusy: false,
    processGateError: null,
    processGateForm: blankOrderProcessGateForm(),
    debtQueue: [],
    debtQueueLoading: false,
    debtQueueError: null,
    planningBusy: false,
    planningError: null,
    planningForm: blankOrderPlanningForm(),
    executionBusy: false,
    executionError: null,
    executionForm: blankOrderExecutionForm(),
    followupBusy: false,
    followupError: null,
    followupForm: blankOrderFollowupForm(),
    externalInvoiceUpdatingId: null,
  };
}

function useOrdersPageContent() {
  const { t, lang } = useLang();
  const tx = t as unknown as Record<string, string>;
  const { user } = useAuth();
  const { staffGo } = useStaffNavigate();
  const { orderId: routeOrderIdParam } = useParams();
  const [searchParams, setSearchParams] = useSearchParams();
  const routeOrderId = routeOrderIdParam ?? "";
  const isOrderRouteDetail = routeOrderId !== "";
  const patientContextId = searchParams.get("patient") ?? "";
  const rawOrderSection = searchParams.get("section");
  const activeOrderSection = normalizeOrderSectionKey(rawOrderSection);
  const activePlanningStep = resolveOrderPlanningStep(searchParams.get("step"));
  const activeCommercialSubTab = resolveOrderCommercialSubTab(
    rawOrderSection,
    searchParams.get("sub"),
  );
  const activeFollowupSubTab = resolveOrderFollowupSubTab(
    rawOrderSection,
    searchParams.get("sub"),
  );
  const permissions = orderPermissions(user);
  const canManageOrderGroupAndAmendments =
    permissions.canManagePhase || hasCapability(user, "invoices.finance");
  const canManageDebt = hasCapability(user, "orders.economics");
  const canViewDebt = canManageDebt || user?.role === "ceo_assistant";

  const labels = useMemo(() => createOrderPageLabels(lang, t), [lang, t]);

  const [state, dispatch] = useReducer(
    ordersPageReducer,
    { patientContextId, routeOrderId, searchParams },
    createInitialOrdersPageState,
  );

  const setField = useCallback(
    <K extends keyof OrdersPageState>(
      field: K,
      nextValue: SetStateAction<OrdersPageState[K]>,
    ) => dispatch(createOrdersPageFieldPatch(field, nextValue)),
    [],
  );

  const [createSheetState, setCreateSheetState] = useState<{
    initialPatientId: string;
  } | null>(null);
  const [leistungSheetState, setLeistungSheetState] = useState<{
    form: LeistungFormState;
    appointmentId: string | null;
  } | null>(null);
  const [externalInvoiceSheetState, setExternalInvoiceSheetState] = useState<{
    visitTarget: VisitClinicInvoiceTarget | null;
  } | null>(null);
  const [serviceGroupWizardOpen, setServiceGroupWizardOpen] = useState(false);
  const [workflowCreateOpen, setWorkflowCreateOpen] = useState(false);
  const [debtManagementSheetOpen, setDebtManagementSheetOpen] = useState(false);
  const [externalInvoiceAllocationId, setExternalInvoiceAllocationId] = useState<string | null>(
    null,
  );
  const [providerSettlementTarget, setProviderSettlementTarget] =
    useState<CompanyProviderLiability | null>(null);
  const [providerSettlementAccounts, setProviderSettlementAccounts] = useState<
    CompanyFinancialAccount[]
  >([]);
  const [plannedCostEditor, setPlannedCostEditor] = useState<PlannedCostEditorTarget | null>(null);
  const [cancelOrderOpen, setCancelOrderOpen] = useState(false);
  const [pauseOrderOpen, setPauseOrderOpen] = useState(false);
  const [cancelLeistungTarget, setCancelLeistungTarget] = useState<CancelLeistungTarget | null>(
    null,
  );
  const [deliverLeistungTarget, setDeliverLeistungTarget] = useState<DeliverLeistungTarget | null>(
    null,
  );
  const [basketOutlayDraft, setBasketOutlayDraft] = useState<BasketOutlayDraft | null>(null);
  const clearBasketOutlayDraft = useCallback(() => setBasketOutlayDraft(null), []);

  const closeOrderBoundSheets = useCallback(() => {
    setServiceGroupWizardOpen(false);
    setWorkflowCreateOpen(false);
    setDebtManagementSheetOpen(false);
    setLeistungSheetState(null);
    setExternalInvoiceSheetState(null);
  }, []);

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
  }, [closeOrderBoundSheets]);

  const {
    approvingLeistungId,
    debtQueue,
    debtQueueError,
    debtQueueLoading,
    detailError,
    detailLoading,
    executionBusy,
    executionError,
    executionForm,
    externalInvoiceUpdatingId,
    filters,
    followupBusy,
    followupError,
    followupForm,
    generatingServiceGroupId,
    listError,
    loading,
    orderDetail,
    orderDocuments,
    orderServiceGroups,
    orders,
    patients,
    taxonomyNodes,
    phaseError,
    phaseSaving,
    planningBusy,
    planningError,
    planningForm,
    processGateBusy,
    processGateError,
    processGateForm,
    providerDoctors,
    providers,
    reloadNonce,
    selectedOrderId,
    serviceGroupPreviews,
    serviceGroupsError,
    serviceGroupsLoading,
    workflowBusy,
    workflowChecklist,
  } = state;

  function buildWorkspaceHref(
    orderId: string,
    section: OrderSectionKey = DEFAULT_ORDER_SECTION,
    patientIdOverride = "",
    agencyServiceId = "",
    options?: { sub?: string | null; step?: OrderPlanningStep | null },
  ) {
    return buildOrderWorkspaceHref(
      orderId,
      { filters, patientContextId, searchParams },
      section,
      patientIdOverride,
      agencyServiceId,
      options,
    );
  }

  const derived = useOrdersPageDerived({
    state,
    user,
    labels,
    activeOrderSection,
    patientContextId,
    buildWorkspaceHref,
  });

  const data = useOrdersPageData({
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
    estimateLeistungen: derived.estimateLeistungen,
    isLeistungSheetOpen: leistungSheetState !== null,
    setLeistungSheetState,
    setCreateSheetState,
    closeOrderBoundSheets,
    resetOrderWorkspace,
  });

  const actions = useOrdersPageActions({
    state,
    dispatch,
    labels,
    packageCoverageDirty: derived.packageCoverageDirty,
    planningDirty: derived.planningDirty,
    executionDirty: derived.executionDirty,
    followupDirty: derived.followupDirty,
    orderStepsLocked: derived.orderStepsLocked,
    triggerReload: data.triggerReload,
    setCancelOrderOpen,
    setPauseOrderOpen,
    setDeliverLeistungTarget,
    setProviderSettlementTarget,
    setProviderSettlementAccounts,
  });

  const orderSectionAnchorRef = useRef<HTMLDivElement>(null);
  const orderWorkspaceTopRef = useRef<HTMLDivElement>(null);
  const pendingOrderAnchorRef = useRef<string | null>(null);
  const scrollToOrderAnchor = useCallback((elementId: string) => {
    pendingOrderAnchorRef.current = elementId;
    let frames = 0;
    const tick = () => {
      if (pendingOrderAnchorRef.current !== elementId) return;
      const element = document.getElementById(elementId);
      if (element && element.getClientRects().length > 0) {
        pendingOrderAnchorRef.current = null;
        element.scrollIntoView?.({ behavior: "smooth", block: "start" });
        element.animate?.(
          [
            { boxShadow: "0 0 0 3px rgb(245 158 11 / 0.85)" },
            { boxShadow: "0 0 0 3px rgb(245 158 11 / 0)" },
          ],
          { duration: 2200, easing: "ease-out" },
        );
        return;
      }
      frames += 1;
      if (frames < 60) {
        window.requestAnimationFrame(tick);
      } else {
        pendingOrderAnchorRef.current = null;
        orderSectionAnchorRef.current?.scrollIntoView?.({
          behavior: "smooth",
          block: "start",
        });
      }
    };
    window.requestAnimationFrame(tick);
  }, []);

  const previousOrderSectionRef = useRef<OrderSectionKey | null>(null);
  useEffect(() => {
    if (!isOrderRouteDetail) {
      previousOrderSectionRef.current = null;
      return;
    }
    const previous = previousOrderSectionRef.current;
    previousOrderSectionRef.current = activeOrderSection;
    if (previous === null || previous === activeOrderSection) return;
    if (pendingOrderAnchorRef.current) return;
    orderWorkspaceTopRef.current?.scrollIntoView?.({
      behavior: "smooth",
      block: "start",
    });
  }, [activeOrderSection, isOrderRouteDetail]);

  function syncQuery(next: Record<string, string | null>) {
    const params = new URLSearchParams(searchParams);
    Object.entries(next).forEach(([key, value]) => {
      if (value) {
        params.set(key, value);
      } else {
        params.delete(key);
      }
    });
    setSearchParams(params, { replace: true });
  }

  function closeOrderWorkspace() {
    resetOrderWorkspace();
    if (isOrderRouteDetail) {
      if (patientContextId) {
        staffGo(`/patients/${patientContextId}?tab=orders`);
        return;
      }
      staffGo("/orders");
      return;
    }
    syncQuery({ order: null });
  }

  function openOrder(orderId: string, patientId?: string | null, agencyServiceId = "") {
    dispatch({ detailError: null, detailLoading: true });
    startTransition(() => {
      dispatch({ selectedOrderId: orderId });
    });
    staffGo(buildWorkspaceHref(orderId, DEFAULT_ORDER_SECTION, patientId ?? "", agencyServiceId));
  }

  function closeCreateDialog(clearRequestedService: boolean) {
    setCreateSheetState(null);
    if (clearRequestedService && searchParams.has("service")) {
      const params = new URLSearchParams(searchParams);
      params.delete("service");
      setSearchParams(params, { replace: true });
    }
  }

  if (!permissions.canViewPage) {
    return <EmptyState title={tx.orders_title} description={tx.orders_subtitle} />;
  }

  const assignedToMe = searchParams.get("assigned") === "me";
  const requestedAgencyServiceId = searchParams.get("service") ?? "";

  const hasOpenOverlay = Boolean(
    externalInvoiceAllocationId ||
      providerSettlementTarget ||
      (debtManagementSheetOpen && selectedOrderId) ||
      (plannedCostEditor && selectedOrderId) ||
      deliverLeistungTarget ||
      cancelLeistungTarget ||
      cancelOrderOpen ||
      pauseOrderOpen ||
      externalInvoiceSheetState ||
      serviceGroupWizardOpen ||
      workflowCreateOpen ||
      createSheetState ||
      leistungSheetState ||
      actions.signedTermsAsk ||
      actions.completeOrderAsk,
  );

  const sectionFallback = <OrderSectionLoadingFallback label={t.common_loading} />;

  return (
    <div
      ref={orderWorkspaceTopRef}
      className={cn("order-workspace space-y-2", isOrderRouteDetail && "min-h-0")}
    >
      {isOrderRouteDetail ? <OrderWorkspaceNav mobile /> : null}
      {!isOrderRouteDetail ? (
        <Suspense fallback={sectionFallback}>
          <LazyOrdersListSection
            orders={orders}
            loading={loading}
            listError={listError}
            selectedOrderId={selectedOrderId}
            filters={filters}
            assignedToMe={assignedToMe}
            patients={patients}
            providers={providers}
            taxonomyNodes={taxonomyNodes}
            filterDoctorOptions={derived.filterDoctorOptions}
            canCreate={permissions.canCreate}
            readsOnlyOrderPart={permissions.readsOnlyOrderPart}
            canViewDebt={canViewDebt}
            debtQueue={debtQueue}
            debtQueueLoading={debtQueueLoading}
            debtQueueError={debtQueueError}
            onFiltersChange={(next) => setField("filters", next)}
            onSyncQuery={syncQuery}
            onOpenOrder={(orderId) => openOrder(orderId)}
            onOpenCreateDialog={() =>
              setCreateSheetState({ initialPatientId: filters.patientId })
            }
            onReload={data.triggerReload}
          />
        </Suspense>
      ) : null}

      {isOrderRouteDetail || selectedOrderId ? (
        <Suspense fallback={sectionFallback}>
          <LazyOrderDetailWorkspace
            isOrderRouteDetail={isOrderRouteDetail}
            selectedOrderId={selectedOrderId}
            activeOrderSection={activeOrderSection}
            activePlanningStep={activePlanningStep}
            activeCommercialSubTab={activeCommercialSubTab}
            activeFollowupSubTab={activeFollowupSubTab}
            orderDetail={orderDetail}
            detailLoading={detailLoading}
            detailError={detailError}
            detailDraftTarget={data.detailDraftTarget}
            orderDocuments={orderDocuments}
            orderEconomics={data.orderEconomics}
            orderEconomicsLoading={data.orderEconomicsLoading}
            orderEconomicsError={data.orderEconomicsError}
            orderServiceGroups={orderServiceGroups}
            serviceGroupPreviews={serviceGroupPreviews}
            serviceGroupsLoading={serviceGroupsLoading}
            serviceGroupsError={serviceGroupsError}
            generatingServiceGroupId={generatingServiceGroupId}
            workflowChecklist={workflowChecklist}
            workflowBusy={workflowBusy}
            workflowPatientRequired={derived.workflowPatientRequired}
            agencyServices={data.agencyServices}
            estimateLeistungen={derived.estimateLeistungen}
            leistungMetrics={derived.leistungMetrics}
            externalInvoiceMetrics={derived.externalInvoiceMetrics}
            orderNextStep={derived.orderNextStep}
            orderNextStepReasons={derived.orderNextStepReasons}
            orderNextStepBlocked={derived.orderNextStepBlocked}
            nextLifecycleTransition={derived.nextLifecycleTransition}
            signatureResetPending={derived.signatureResetPending}
            planningReadinessApplicable={derived.planningReadinessApplicable}
            processGateReadinessApplicable={derived.processGateReadinessApplicable}
            executionReadinessApplicable={derived.executionReadinessApplicable}
            followupReadinessApplicable={derived.followupReadinessApplicable}
            processGateForm={processGateForm}
            processGateBusy={processGateBusy}
            packageCoverageDirty={derived.packageCoverageDirty}
            processGateError={processGateError}
            planningForm={planningForm}
            planningBusy={planningBusy}
            planningDirty={derived.planningDirty}
            planningError={planningError}
            executionForm={executionForm}
            executionBusy={executionBusy}
            executionDirty={derived.executionDirty}
            executionError={executionError}
            followupForm={followupForm}
            followupBusy={followupBusy}
            followupDirty={derived.followupDirty}
            followupError={followupError}
            phaseSaving={phaseSaving}
            phaseError={phaseError}
            statusSaving={actions.statusSaving}
            statusError={actions.statusError}
            approvingLeistungId={approvingLeistungId}
            externalInvoiceUpdatingId={externalInvoiceUpdatingId}
            interpreterDaysEmpty={data.interpreterDaysEmpty}
            basketOutlayDraft={basketOutlayDraft}
            reloadNonce={reloadNonce}
            user={user}
            permissions={permissions}
            canManageOrderGroupAndAmendments={canManageOrderGroupAndAmendments}
            canManageDebt={canManageDebt}
            orderStepsLocked={derived.orderStepsLocked}
            orderPaused={derived.orderPaused}
            orderPausedTitle={derived.orderPausedTitle}
            basketEditable={derived.basketEditable}
            basketBillable={derived.basketBillable}
            detailPatientId={derived.detailPatientId}
            detailLeadId={derived.detailLeadId}
            detailRequiresPatient={derived.detailRequiresPatient}
            detailSubjectName={derived.detailSubjectName}
            detailSubjectLabel={derived.detailSubjectLabel}
            detailSubjectReference={derived.detailSubjectReference}
            detailSubjectHref={derived.detailSubjectHref}
            detailAppointmentsHref={derived.detailAppointmentsHref}
            detailNewAppointmentHref={derived.detailNewAppointmentHref}
            detailDocumentsHref={derived.detailDocumentsHref}
            detailInvoicesHref={derived.detailInvoicesHref}
            canReleaseOrderPlan={derived.canReleaseOrderPlan}
            canDraftOrderPlan={derived.canDraftOrderPlan}
            interpretersByDayShown={derived.interpretersByDayShown}
            labels={labels}
            orderSectionAnchorRef={orderSectionAnchorRef}
            buildWorkspaceHref={(orderId, section, options) =>
              buildWorkspaceHref(orderId, section, patientContextId, "", options)
            }
            askSignedTermsChange={actions.askSignedTermsChange}
            onCloseWorkspace={closeOrderWorkspace}
            onSyncQuery={syncQuery}
            onNavigate={staffGo}
            onScrollToAnchor={scrollToOrderAnchor}
            onReload={data.triggerReload}
            onBumpReloadNonce={() =>
              dispatch((current) => ({ reloadNonce: current.reloadNonce + 1 }))
            }
            onAdvancePhase={() => void actions.handleAdvancePhase()}
            onOrderStatusChange={(status) => void actions.handleOrderStatusChange(status)}
            onOpenDebtManagement={() => {
              if (orderDetail?.process_gates) setDebtManagementSheetOpen(true);
            }}
            onProcessGateFormChange={(next) => setField("processGateForm", next)}
            onSavePackageCoverage={() => void actions.handleSavePackageCoverage()}
            onPlanningFormChange={(next) => setField("planningForm", next)}
            onSavePlanningPreparation={() => void actions.handleSavePlanningPreparation()}
            onInterpreterDaysEmptyChange={data.setInterpreterDaysEmpty}
            onExecutionFormChange={(next) => setField("executionForm", next)}
            onSaveExecutionFlow={() => void actions.handleSaveExecutionFlow()}
            onFollowupFormChange={(next) => setField("followupForm", next)}
            onSaveFollowupFlow={() => void actions.handleSaveFollowupFlow()}
            onOpenWorkflowCreate={() => setWorkflowCreateOpen(true)}
            onCompleteWorkflowItem={actions.handleCompleteWorkflowItem}
            onMarkWorkflowItemNotRequired={actions.handleMarkWorkflowItemNotRequired}
            onReopenWorkflowItem={actions.handleReopenWorkflowItem}
            onClearBasketOutlayDraft={clearBasketOutlayDraft}
            onOpenLeistungSheet={setLeistungSheetState}
            onOpenServiceGroupWizard={() => setServiceGroupWizardOpen(true)}
            onDeliverLeistung={actions.handleDeliverLeistung}
            onEditServiceDate={setDeliverLeistungTarget}
            onApproveLeistung={(leistungId) => void actions.handleApproveLeistung(leistungId)}
            onOpenPlannedCostEditor={setPlannedCostEditor}
            onOpenCancelLeistung={setCancelLeistungTarget}
            onGenerateServiceGroupLines={(serviceGroupId, overrideDuplicates) =>
              void actions.handleGenerateServiceGroupLines(serviceGroupId, overrideDuplicates)
            }
            onOpenExternalInvoiceSheet={(visitTarget) =>
              setExternalInvoiceSheetState({ visitTarget })
            }
            onExternalInvoiceServiceChange={(invoiceId, orderLeistungId) =>
              void actions.handleExternalInvoiceServiceChange(invoiceId, orderLeistungId)
            }
            onOpenExternalInvoiceAllocation={setExternalInvoiceAllocationId}
            onMarkExternalInvoiceDelivered={(invoiceId) =>
              void actions.handleMarkExternalInvoiceDelivered(invoiceId)
            }
            onUpdateExternalInvoiceStatus={(invoiceId, status, paidBy) =>
              void actions.handleUpdateExternalInvoiceStatus(invoiceId, status, paidBy)
            }
            onPayViaCompanyBalance={actions.handlePayViaCompanyBalance}
          />
        </Suspense>
      ) : null}

      {hasOpenOverlay ? (
        <Suspense fallback={null}>
          <LazyOrderPageOverlays
            selectedOrderId={selectedOrderId}
            orderDetail={orderDetail}
            detailPatientId={derived.detailPatientId}
            estimateLeistungen={derived.estimateLeistungen}
            locale={labels.locale}
            currentUserId={user?.id ?? null}
            patients={patients}
            providers={providers}
            taxonomyNodes={taxonomyNodes}
            providerDoctors={providerDoctors}
            agencyServices={data.agencyServices}
            agencyServicesLoaded={data.agencyServicesLoaded}
            requestedAgencyServiceId={requestedAgencyServiceId}
            supportingDocumentOptions={derived.supportingDocumentOptions}
            activeWorkflowAssignments={derived.activeWorkflowAssignments}
            canManagePartnerCosts={permissions.canManagePartnerCosts}
            readsOnlyOrderPart={permissions.readsOnlyOrderPart}
            canViewInvoices={hasCapability(user, "invoices.view")}
            canDecideExternalInvoicePayment={permissions.canDecideExternalInvoicePayment}
            basketEditable={derived.basketEditable}
            statusSaving={actions.statusSaving}
            externalInvoiceAllocationId={externalInvoiceAllocationId}
            providerSettlementTarget={providerSettlementTarget}
            providerSettlementAccounts={providerSettlementAccounts}
            debtManagementSheetOpen={debtManagementSheetOpen}
            plannedCostEditor={plannedCostEditor}
            deliverLeistungTarget={deliverLeistungTarget}
            cancelLeistungTarget={cancelLeistungTarget}
            cancelOrderOpen={cancelOrderOpen}
            pauseOrderOpen={pauseOrderOpen}
            externalInvoiceSheetState={externalInvoiceSheetState}
            serviceGroupWizardOpen={serviceGroupWizardOpen}
            workflowCreateOpen={workflowCreateOpen}
            createSheetState={createSheetState}
            leistungSheetState={leistungSheetState}
            signedTermsAsk={actions.signedTermsAsk}
            completeOrderAsk={actions.completeOrderAsk}
            completeOrderOpenTasks={actions.completeOrderOpenTasks}
            completeOrderOpenServices={actions.completeOrderOpenServices}
            completeOrderBillingWarnings={derived.completeOrderBillingWarnings}
            askSignedTermsServiceChoice={actions.askSignedTermsServiceChoice}
            onCloseExternalInvoiceAllocation={() => setExternalInvoiceAllocationId(null)}
            onCloseProviderSettlement={() => setProviderSettlementTarget(null)}
            onCloseDebtManagement={() => setDebtManagementSheetOpen(false)}
            onClosePlannedCostEditor={() => setPlannedCostEditor(null)}
            onCloseDeliverLeistung={() => setDeliverLeistungTarget(null)}
            onCloseCancelLeistung={() => setCancelLeistungTarget(null)}
            onCloseCancelOrder={() => setCancelOrderOpen(false)}
            onClosePauseOrder={() => setPauseOrderOpen(false)}
            onCloseExternalInvoiceSheet={() => setExternalInvoiceSheetState(null)}
            onMoveExternalInvoiceToBasket={(draft) => {
              setBasketOutlayDraft(draft);
              syncQuery({ section: "commercial", sub: "basket" });
            }}
            onCloseServiceGroupWizard={() => setServiceGroupWizardOpen(false)}
            onCloseWorkflowCreate={() => setWorkflowCreateOpen(false)}
            onCloseCreateOrder={closeCreateDialog}
            onOrderCreated={(orderId, patientId, agencyServiceId) => {
              openOrder(orderId, patientId, agencyServiceId);
              data.triggerReload();
            }}
            onCloseLeistungSheet={() => setLeistungSheetState(null)}
            onEnsureProviderDoctors={(providerId) => {
              void data.ensureProviderDoctors(providerId).catch(() => {
                dispatch((current) => ({
                  providerDoctors: {
                    ...current.providerDoctors,
                    [providerId]: [],
                  },
                }));
              });
            }}
            onResolveSignedTerms={(choice) => {
              actions.signedTermsAsk?.resolve(choice);
              actions.setSignedTermsAsk(null);
            }}
            onConfirmCompleteOrder={() => {
              actions.setCompleteOrderAsk(false);
              void actions.handleOrderStatusChange("completed", true);
            }}
            onCancelCompleteOrder={() => actions.setCompleteOrderAsk(false)}
            onReload={data.triggerReload}
          />
        </Suspense>
      ) : null}
    </div>
  );
}

export function OrdersPage(...args: Parameters<typeof useOrdersPageContent>) {
  const { user } = useAuth();
  const content = useOrdersPageContent(...args);
  const readOnly =
    !hasCapability(user, "orders.edit") && !hasCapability(user, "orders.economics");
  return (
    <ReadOnlyScope active={readOnly} banner={user?.role !== "concierge"}>
      {content}
    </ReadOnlyScope>
  );
}
