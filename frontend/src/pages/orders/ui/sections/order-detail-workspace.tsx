import {
  Suspense,
  lazy,
  type Dispatch,
  type RefObject,
  type SetStateAction,
} from "react";
import { ArrowUpRight, ClipboardList, LoaderCircle } from "lucide-react";
import { AdminSheetScaffold } from "@/components/admin-page-patterns";
import { StaffLink } from "@/components/staff-link";
import { buttonVariants } from "@/components/ui/button";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import {
  Banner,
  checkboxClass,
  selectClass as selectClassName,
  textareaClass as textareaClassName,
  tokens,
} from "@/components/ui-shell";
import { type ApiRequestError, clearApiCache } from "@/lib/api";
import type {
  OrderServiceGroup,
  OrderServiceGroupLinePreview,
} from "@/lib/api/clinical";
import type { User } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { hasCapability } from "@/lib/permissions";
import { cn } from "@/lib/utils";
import type { AgencyServiceItem } from "@/pages/contracts/model/types";
import { normalizeOrderCancellationSettlement } from "../../model/order-cancellation";
import type { OrderDraftTarget } from "../../model/order-load-error";
import { isPartialOrderRead } from "../../model/order-model";
import type { OrderNextStep } from "../../model/order-next-step";
import {
  applyAgencyServiceToLeistungForm,
  createBlankLeistungFormForOrder,
  type ExternalInvoiceMetrics,
  type OrderPageLabels,
} from "../../model/orders-page-helpers";
import type {
  ExternalInvoicePaidBy,
  ExternalInvoiceStatus,
  Leistung,
  LeistungFormState,
  OrderDetail,
  OrderEconomics,
  OrderExecutionFormState,
  OrderFollowupFormState,
  OrderPlanningFormState,
  OrderProcessGateFormState,
  OrderStatus,
  OrdersPermissions,
  SupportingDocumentOption,
  WorkflowChecklistResponse,
} from "../../model/types";
import {
  type OrderCommercialSubTab,
  type OrderFollowupSubTab,
  type OrderPlanningStep,
  type OrderSectionKey,
  normalizeOrderSectionKey,
} from "../../sections";
import type { CancelLeistungTarget } from "../cancel-leistung-dialog";
import type { DeliverLeistungTarget } from "../deliver-leistung-dialog";
import type { VisitClinicInvoiceTarget } from "../order-after-visits";
import type { BasketOutlayDraft } from "../order-basket-panel";
import { ORDER_NEXT_STEPS_ANCHOR_ID } from "../order-next-steps-card";
import {
  EmptyState,
  OrderSectionLoadingFallback,
} from "../shared/orders-primitives";
import type { PlannedCostEditorTarget } from "../sheets/order-planned-cost-sheet";

const LazyOrderCommandHeader = lazy(async () => {
  const mod = await import("../order-command-header");
  return { default: mod.OrderCommandHeader };
});

const LazyScopedOrderDetail = lazy(async () => {
  const mod = await import("../scoped-order-detail");
  return { default: mod.ScopedOrderDetail };
});

const LazyOrderTerminationBanner = lazy(async () => {
  const mod = await import("@/pages/invoices/termination-settlement/ui");
  return { default: mod.OrderTerminationBanner };
});

const LazyOrderCancellationBanner = lazy(async () => {
  const mod = await import("../order-cancellation");
  return { default: mod.OrderCancellationBanner };
});

const LazyOrderOverviewSection = lazy(async () => {
  const mod = await import("./order-overview-section");
  return { default: mod.OrderOverviewSection };
});

const LazyOrderPlanningSection = lazy(async () => {
  const mod = await import("./order-planning-section");
  return { default: mod.OrderPlanningSection };
});

const LazyOrderExecutionWorkspace = lazy(async () => {
  const mod = await import("../order-execution-workspace");
  return { default: mod.OrderExecutionWorkspace };
});

const LazyOrderFollowupSection = lazy(async () => {
  const mod = await import("./order-followup-section");
  return { default: mod.OrderFollowupSection };
});

const LazyOrderCommercialSection = lazy(async () => {
  const mod = await import("./order-commercial-section");
  return { default: mod.OrderCommercialSection };
});

export type OrderDetailWorkspaceProps = {
  isOrderRouteDetail: boolean;
  selectedOrderId: string | null;
  activeOrderSection: OrderSectionKey;
  activePlanningStep: OrderPlanningStep;
  activeCommercialSubTab: OrderCommercialSubTab;
  activeFollowupSubTab: OrderFollowupSubTab;
  orderDetail: OrderDetail | null;
  detailLoading: boolean;
  detailError: string | null;
  detailDraftTarget: OrderDraftTarget | null;
  orderDocuments: SupportingDocumentOption[];
  orderEconomics: OrderEconomics | null;
  orderEconomicsLoading: boolean;
  orderEconomicsError: string | null;
  orderServiceGroups: OrderServiceGroup[];
  serviceGroupPreviews: Record<string, OrderServiceGroupLinePreview>;
  serviceGroupsLoading: boolean;
  serviceGroupsError: string | null;
  generatingServiceGroupId: string | null;
  workflowChecklist: WorkflowChecklistResponse | null;
  workflowBusy: boolean;
  workflowPatientRequired: boolean;
  agencyServices: AgencyServiceItem[];
  estimateLeistungen: Leistung[];
  leistungMetrics: {
    total: number;
    gross: number;
    net: number;
    delivered: number;
    awaitingApproval: number;
    approved: number;
  };
  externalInvoiceMetrics: ExternalInvoiceMetrics;
  orderNextStep: OrderNextStep | null;
  orderNextStepReasons: string[];
  orderNextStepBlocked: boolean;
  nextLifecycleTransition: {
    phase: string;
    blocked: boolean;
    reasons: string[];
  } | null;
  signatureResetPending: boolean;
  planningReadinessApplicable: boolean;
  processGateReadinessApplicable: boolean;
  executionReadinessApplicable: boolean;
  followupReadinessApplicable: boolean;
  processGateForm: OrderProcessGateFormState;
  processGateBusy: boolean;
  packageCoverageDirty: boolean;
  processGateError: string | null;
  planningForm: OrderPlanningFormState;
  planningBusy: boolean;
  planningDirty: boolean;
  planningError: string | null;
  executionForm: OrderExecutionFormState;
  executionBusy: boolean;
  executionDirty: boolean;
  executionError: string | null;
  followupForm: OrderFollowupFormState;
  followupBusy: boolean;
  followupDirty: boolean;
  followupError: string | null;
  phaseSaving: boolean;
  phaseError: string | null;
  statusSaving: OrderStatus | null;
  statusError: string | null;
  approvingLeistungId: string | null;
  externalInvoiceUpdatingId: string | null;
  interpreterDaysEmpty: boolean;
  basketOutlayDraft: BasketOutlayDraft | null;
  reloadNonce: number;
  user: User | null;
  permissions: OrdersPermissions;
  canManageOrderGroupAndAmendments: boolean;
  canManageDebt: boolean;
  orderStepsLocked: boolean;
  orderPaused: boolean;
  orderPausedTitle: string;
  basketEditable: boolean;
  basketBillable: boolean;
  detailPatientId: string | null;
  detailLeadId: string | null;
  detailRequiresPatient: boolean;
  detailSubjectName: string;
  detailSubjectLabel: string;
  detailSubjectReference: string;
  detailSubjectHref: string;
  detailAppointmentsHref: string;
  detailNewAppointmentHref: string;
  detailDocumentsHref: string;
  detailInvoicesHref: string;
  canReleaseOrderPlan: boolean;
  canDraftOrderPlan: boolean;
  interpretersByDayShown: boolean;
  labels: OrderPageLabels;
  orderSectionAnchorRef: RefObject<HTMLDivElement | null>;
  buildWorkspaceHref: (
    orderId: string,
    section: OrderSectionKey,
    options?: { sub?: string | null; step?: OrderPlanningStep | null },
  ) => string;
  askSignedTermsChange: (refusal: ApiRequestError) => Promise<boolean>;
  onCloseWorkspace: () => void;
  onSyncQuery: (next: Record<string, string | null>) => void;
  onNavigate: (href: string) => void;
  onScrollToAnchor: (elementId: string) => void;
  onReload: () => void;
  onBumpReloadNonce: () => void;
  onAdvancePhase: () => void;
  onOrderStatusChange: (status: OrderStatus) => void;
  onOpenDebtManagement: () => void;
  onProcessGateFormChange: Dispatch<SetStateAction<OrderProcessGateFormState>>;
  onSavePackageCoverage: () => void;
  onPlanningFormChange: Dispatch<SetStateAction<OrderPlanningFormState>>;
  onSavePlanningPreparation: () => void;
  onInterpreterDaysEmptyChange: Dispatch<SetStateAction<boolean>>;
  onExecutionFormChange: Dispatch<SetStateAction<OrderExecutionFormState>>;
  onSaveExecutionFlow: () => void;
  onFollowupFormChange: Dispatch<SetStateAction<OrderFollowupFormState>>;
  onSaveFollowupFlow: () => void;
  onOpenWorkflowCreate: () => void;
  onCompleteWorkflowItem: (itemId: string) => void;
  onMarkWorkflowItemNotRequired: (itemId: string) => void;
  onReopenWorkflowItem: (itemId: string) => void;
  onClearBasketOutlayDraft: () => void;
  onOpenLeistungSheet: (config: {
    form: LeistungFormState;
    appointmentId: string | null;
  }) => void;
  onOpenServiceGroupWizard: () => void;
  onDeliverLeistung: (leistungId: string) => void;
  onEditServiceDate: (target: DeliverLeistungTarget) => void;
  onApproveLeistung: (leistungId: string) => void;
  onOpenPlannedCostEditor: (target: PlannedCostEditorTarget) => void;
  onOpenCancelLeistung: (target: CancelLeistungTarget) => void;
  onGenerateServiceGroupLines: (
    serviceGroupId: string,
    overrideDuplicates?: boolean,
  ) => void;
  onOpenExternalInvoiceSheet: (visitTarget: VisitClinicInvoiceTarget | null) => void;
  onExternalInvoiceServiceChange: (
    invoiceId: string,
    orderLeistungId: string,
  ) => void;
  onOpenExternalInvoiceAllocation: (invoiceId: string) => void;
  onMarkExternalInvoiceDelivered: (invoiceId: string) => void;
  onUpdateExternalInvoiceStatus: (
    invoiceId: string,
    status: ExternalInvoiceStatus,
    paidBy?: ExternalInvoicePaidBy,
  ) => void;
  onPayViaCompanyBalance: (invoiceId: string) => void;
};

export function OrderDetailWorkspace({
  isOrderRouteDetail,
  selectedOrderId,
  activeOrderSection,
  activePlanningStep,
  activeCommercialSubTab,
  activeFollowupSubTab,
  orderDetail,
  detailLoading,
  detailError,
  detailDraftTarget,
  orderDocuments,
  orderEconomics,
  orderEconomicsLoading,
  orderEconomicsError,
  orderServiceGroups,
  serviceGroupPreviews,
  serviceGroupsLoading,
  serviceGroupsError,
  generatingServiceGroupId,
  workflowChecklist,
  workflowBusy,
  workflowPatientRequired,
  agencyServices,
  estimateLeistungen,
  leistungMetrics,
  externalInvoiceMetrics,
  orderNextStep,
  orderNextStepReasons,
  orderNextStepBlocked,
  nextLifecycleTransition,
  signatureResetPending,
  planningReadinessApplicable,
  processGateReadinessApplicable,
  executionReadinessApplicable,
  followupReadinessApplicable,
  processGateForm,
  processGateBusy,
  packageCoverageDirty,
  processGateError,
  planningForm,
  planningBusy,
  planningDirty,
  planningError,
  executionForm,
  executionBusy,
  executionDirty,
  executionError,
  followupForm,
  followupBusy,
  followupDirty,
  followupError,
  phaseSaving,
  phaseError,
  statusSaving,
  statusError,
  approvingLeistungId,
  externalInvoiceUpdatingId,
  interpreterDaysEmpty,
  basketOutlayDraft,
  reloadNonce,
  user,
  permissions,
  canManageOrderGroupAndAmendments,
  canManageDebt,
  orderStepsLocked,
  orderPaused,
  orderPausedTitle,
  basketEditable,
  basketBillable,
  detailPatientId,
  detailLeadId,
  detailRequiresPatient,
  detailSubjectName,
  detailSubjectLabel,
  detailSubjectReference,
  detailSubjectHref,
  detailAppointmentsHref,
  detailNewAppointmentHref,
  detailDocumentsHref,
  detailInvoicesHref,
  canReleaseOrderPlan,
  canDraftOrderPlan,
  interpretersByDayShown,
  labels,
  orderSectionAnchorRef,
  buildWorkspaceHref,
  askSignedTermsChange,
  onCloseWorkspace,
  onSyncQuery,
  onNavigate,
  onScrollToAnchor,
  onReload,
  onBumpReloadNonce,
  onAdvancePhase,
  onOrderStatusChange,
  onOpenDebtManagement,
  onProcessGateFormChange,
  onSavePackageCoverage,
  onPlanningFormChange,
  onSavePlanningPreparation,
  onInterpreterDaysEmptyChange,
  onExecutionFormChange,
  onSaveExecutionFlow,
  onFollowupFormChange,
  onSaveFollowupFlow,
  onOpenWorkflowCreate,
  onCompleteWorkflowItem,
  onMarkWorkflowItemNotRequired,
  onReopenWorkflowItem,
  onClearBasketOutlayDraft,
  onOpenLeistungSheet,
  onOpenServiceGroupWizard,
  onDeliverLeistung,
  onEditServiceDate,
  onApproveLeistung,
  onOpenPlannedCostEditor,
  onOpenCancelLeistung,
  onGenerateServiceGroupLines,
  onOpenExternalInvoiceSheet,
  onExternalInvoiceServiceChange,
  onOpenExternalInvoiceAllocation,
  onMarkExternalInvoiceDelivered,
  onUpdateExternalInvoiceStatus,
  onPayViaCompanyBalance,
}: OrderDetailWorkspaceProps) {
  const { t, lang } = useLang();
  const tx = t as unknown as Record<string, string>;

  const shouldRenderOrderSection = (section: OrderSectionKey) =>
    !isOrderRouteDetail ||
    activeOrderSection === normalizeOrderSectionKey(section);

  const sectionFallback = (
    <OrderSectionLoadingFallback label={t.common_loading} />
  );

  return (
    <Sheet
      dirty={
        packageCoverageDirty ||
        planningDirty ||
        executionDirty ||
        followupDirty
      }
      open={!isOrderRouteDetail && Boolean(selectedOrderId)}
      onOpenChange={(open) => {
        if (!open) {
          onCloseWorkspace();
        }
      }}
    >
      <SheetContent
        inline={isOrderRouteDetail}
        side="right"
        showCloseButton={!isOrderRouteDetail}
        showOverlay={!isOrderRouteDetail}
        className={cn(
          isOrderRouteDetail
            ? "min-h-0 flex-1 gap-1 rounded-none border-0 bg-transparent p-0 shadow-none sm:max-w-none"
            : "w-full border-l border-border p-0 sm:max-w-3xl",
        )}
      >
        <AdminSheetScaffold
          icon={ClipboardList}
          title={
            orderDetail
              ? `${orderDetail.order_number} / ${detailSubjectName}`
              : tx.orders_title
          }
          description={labels.l(
            "orders_vollstandige_operative_sicht_auf_den_aktuellen_auftrag_i",
          )}
          // On the order page the page itself scrolls: the body must not keep the wheel.
          bodyClassName={isOrderRouteDetail ? "overscroll-y-auto p-0" : undefined}
          bodyWrapperClassName="min-w-0 space-y-2 rounded-xl"
          hideHeader={isOrderRouteDetail}
        >
          {detailLoading ? (
            <div
              className={cn(
                "rounded-xl px-6 py-12 text-center text-sm text-muted-foreground",
                tokens.surface.card,
              )}
            >
              <LoaderCircle className="mx-auto mb-3 size-5 animate-spin" />
              {t.common_loading}
            </div>
          ) : detailError && !orderDetail && detailDraftTarget ? (
            <div className="flex flex-wrap items-center gap-2 rounded-xl border px-4 py-3 text-sm">
              <span>{detailError}</span>
              <StaffLink
                to={detailDraftTarget.href}
                className={cn(
                  buttonVariants({ variant: "outline", size: "sm" }),
                  "h-7 gap-1 rounded-md px-2.5 text-xs",
                )}
              >
                <span>{labels.l(detailDraftTarget.labelKey)}</span>
                <ArrowUpRight aria-hidden className="size-3" />
              </StaffLink>
            </div>
          ) : detailError && !orderDetail ? (
            <div className="rounded-xl border border-rose-200 bg-rose-50 px-4 py-3 text-sm text-rose-700">
              {detailError}
            </div>
          ) : !orderDetail ? (
            <EmptyState
              title={tx.common_not_set}
              description={tx.orders_subtitle}
            />
          ) : isPartialOrderRead(orderDetail) ? (
            <Suspense fallback={sectionFallback}>
              <LazyScopedOrderDetail
                detail={orderDetail}
                lang={lang}
                subjectName={detailSubjectName}
                phaseLabel={labels.phaseLabel}
                statusLabel={labels.orderStatusLabel}
                lineStatusLabel={labels.leistungStatusLabel}
                formatDate={labels.formatDateOnlyLabel}
                viewerRole={user?.role}
                onDeliverLine={onDeliverLeistung}
                deliveringLineId={approvingLeistungId}
                error={detailError}
              />
            </Suspense>
          ) : (
            <div className="min-w-0 space-y-2 rounded-xl">
              {detailError ? (
                <Banner tone="error" withIcon>
                  {detailError}
                </Banner>
              ) : null}
              {orderDetail.cancellation_reason === "contract_terminated" ? (
                <Suspense fallback={null}>
                  <LazyOrderTerminationBanner
                    orderId={orderDetail.id}
                    patientId={orderDetail.patient_id}
                    lang={lang}
                  />
                </Suspense>
              ) : orderDetail.status === "cancelled" ? (
                <Suspense fallback={null}>
                  <LazyOrderCancellationBanner
                    reason={
                      orderDetail.cancellation?.reason ??
                      orderDetail.cancellation_reason ??
                      null
                    }
                    cancelledAtLabel={
                      orderDetail.cancelled_at
                        ? labels.formatDateTimeLabel(orderDetail.cancelled_at) +
                          (orderDetail.cancellation?.cancelled_by_name
                            ? ` · ${orderDetail.cancellation.cancelled_by_name}`
                            : "")
                        : null
                    }
                    settlement={normalizeOrderCancellationSettlement(
                      orderDetail.cancellation?.settlement,
                    )}
                    lang={lang}
                  />
                </Suspense>
              ) : null}
              {orderDetail.status === "cancelled" &&
              orderDetail.cancellation_reason !== "contract_terminated" &&
              orderDetail.termination_settlement ? (
                <Suspense fallback={null}>
                  <LazyOrderTerminationBanner
                    orderId={orderDetail.id}
                    patientId={orderDetail.patient_id}
                    lang={lang}
                    cancelledByHand
                  />
                </Suspense>
              ) : null}
              {orderDetail.sanctions_hold &&
              orderDetail.status !== "cancelled" ? (
                <div data-testid="order-sanctions-hold">
                  <Banner tone="warning" withIcon>
                    {labels.l(`api_${orderDetail.sanctions_hold}`)}
                  </Banner>
                </div>
              ) : null}
              <Suspense fallback={sectionFallback}>
                <LazyOrderCommandHeader
                  orderDetail={orderDetail}
                  orderDocuments={orderDocuments}
                  lang={lang}
                  reloadNonce={reloadNonce}
                  readsOnlyOrderPart={permissions.readsOnlyOrderPart}
                  canManagePhase={permissions.canManagePhase}
                  detailRequiresPatient={detailRequiresPatient}
                  detailSubjectName={detailSubjectName}
                  detailSubjectLabel={detailSubjectLabel}
                  detailSubjectReference={detailSubjectReference}
                  detailSubjectHref={detailSubjectHref}
                  detailDocumentsHref={detailDocumentsHref}
                  documentsLabel={labels.l("orders_dokumente")}
                  totalServicesCount={leistungMetrics.total}
                  orderNextStep={orderNextStep}
                  orderNextStepReasons={orderNextStepReasons}
                  orderNextStepBlocked={orderNextStepBlocked}
                  nextLifecycleTransitionBlocked={Boolean(
                    nextLifecycleTransition?.blocked,
                  )}
                  phaseSaving={phaseSaving}
                  statusSaving={statusSaving}
                  phaseError={phaseError}
                  statusError={statusError}
                  orderStatusLabel={labels.orderStatusLabel}
                  phaseLabel={labels.phaseLabel}
                  localizedBlockingReason={labels.localizedBlockingReason}
                  formatMoney={labels.formatMoney}
                  formatDateTimeLabel={labels.formatDateTimeLabel}
                  onAdvancePhase={onAdvancePhase}
                  onOrderStatusChange={onOrderStatusChange}
                  onOpenSection={(section, sub) =>
                    onNavigate(buildWorkspaceHref(orderDetail.id, section, { sub }))
                  }
                  onOpenNextSteps={() => {
                    onScrollToAnchor(ORDER_NEXT_STEPS_ANCHOR_ID);
                    if (activeOrderSection !== "overview") {
                      onNavigate(buildWorkspaceHref(orderDetail.id, "overview"));
                    }
                  }}
                  onDocumentsChanged={() => {
                    clearApiCache(`/documents?order_id=${orderDetail.id}`);
                    onReload();
                  }}
                />
              </Suspense>
              <div
                ref={orderSectionAnchorRef}
                className="absolute h-0 scroll-mt-2"
              />

              {shouldRenderOrderSection("overview") ? (
                <Suspense fallback={sectionFallback}>
                  <LazyOrderOverviewSection
                    orderDetail={orderDetail}
                    orderDocuments={orderDocuments}
                    orderEconomics={orderEconomics}
                    orderEconomicsLoading={orderEconomicsLoading}
                    orderEconomicsError={orderEconomicsError}
                    readsOnlyOrderPart={permissions.readsOnlyOrderPart}
                    canManagePhase={permissions.canManagePhase}
                    canManageDebt={canManageDebt}
                    orderStepsLocked={orderStepsLocked}
                    detailPatientId={detailPatientId}
                    detailRequiresPatient={detailRequiresPatient}
                    detailDocumentsHref={detailDocumentsHref}
                    orderNextStep={orderNextStep}
                    orderNextStepReasons={orderNextStepReasons}
                    orderNextStepBlocked={orderNextStepBlocked}
                    leistungMetrics={leistungMetrics}
                    processGateReadinessApplicable={
                      processGateReadinessApplicable
                    }
                    signatureResetPending={signatureResetPending}
                    processGateForm={processGateForm}
                    processGateBusy={processGateBusy}
                    packageCoverageDirty={packageCoverageDirty}
                    processGateError={processGateError}
                    buildWorkspaceHref={buildWorkspaceHref}
                    onNavigate={onNavigate}
                    onScrollToAnchor={onScrollToAnchor}
                    onOpenDebtManagement={onOpenDebtManagement}
                    onProcessGateFormChange={onProcessGateFormChange}
                    onSavePackageCoverage={onSavePackageCoverage}
                    onReload={onReload}
                  />
                </Suspense>
              ) : null}

              {shouldRenderOrderSection("planning") &&
              orderDetail.planning_preparation ? (
                <Suspense fallback={sectionFallback}>
                  <LazyOrderPlanningSection
                    orderDetail={orderDetail}
                    lang={lang}
                    reloadNonce={reloadNonce}
                    activeStep={activePlanningStep}
                    planningReadinessApplicable={planningReadinessApplicable}
                    canManagePhase={permissions.canManagePhase}
                    canReleaseOrderPlan={canReleaseOrderPlan}
                    canDraftOrderPlan={canDraftOrderPlan}
                    canEditPlanAgreement={
                      permissions.canManagePhase &&
                      !orderStepsLocked &&
                      (user?.role === "ceo" || user?.role === "patient_manager")
                    }
                    orderStepsLocked={orderStepsLocked}
                    interpretersByDayShown={interpretersByDayShown}
                    interpreterDaysEmpty={interpreterDaysEmpty}
                    detailPatientId={detailPatientId}
                    detailLeadId={detailLeadId}
                    detailAppointmentsHref={detailAppointmentsHref}
                    detailNewAppointmentHref={detailNewAppointmentHref}
                    detailDocumentsHref={detailDocumentsHref}
                    newAppointmentLabel={t.appointments_new}
                    planningForm={planningForm}
                    planningBusy={planningBusy}
                    planningError={planningError}
                    selectClassName={selectClassName}
                    checkboxClass={checkboxClass}
                    l={labels.l}
                    treatmentPlanStatusLabel={labels.treatmentPlanStatusLabel}
                    preparationDocumentStatusLabel={
                      labels.preparationDocumentStatusLabel
                    }
                    interpreterBriefingStatusLabel={
                      labels.interpreterBriefingStatusLabel
                    }
                    localizedBlockingReason={labels.localizedBlockingReason}
                    onStepChange={(step) =>
                      onSyncQuery({
                        section: "planning",
                        step: step === "appointments" ? null : step,
                      })
                    }
                    onScrollToAnchor={onScrollToAnchor}
                    onNavigate={onNavigate}
                    onReload={onReload}
                    onInterpreterDaysEmptyChange={onInterpreterDaysEmptyChange}
                    onAddToEstimate={
                      permissions.canAddLeistung &&
                      !orderStepsLocked &&
                      !orderPaused
                        ? (appointment) => {
                            const base: LeistungFormState = {
                              ...createBlankLeistungFormForOrder(
                                orderDetail.currency,
                              ),
                              quantity: "1",
                              providerId: appointment.provider_id ?? "",
                              doctorId: appointment.doctor_id ?? "",
                            };
                            const organisation = agencyServices.find(
                              (item) =>
                                item.service_key === "treatment_organization" &&
                                item.is_active !== false,
                            );
                            const form = organisation
                              ? applyAgencyServiceToLeistungForm(
                                  base,
                                  organisation.id,
                                  agencyServices,
                                  estimateLeistungen,
                                  orderDetail,
                                  t,
                                  base,
                                )
                              : {
                                  ...base,
                                  description: appointment.title?.trim() ?? "",
                                };
                            onOpenLeistungSheet({
                              form,
                              appointmentId: appointment.id,
                            });
                          }
                        : undefined
                    }
                    onPlanningFormChange={onPlanningFormChange}
                    onSavePrepAndBriefing={onSavePlanningPreparation}
                  />
                </Suspense>
              ) : null}

              {shouldRenderOrderSection("execution") &&
              orderDetail.execution_flow ? (
                <Suspense fallback={sectionFallback}>
                  <LazyOrderExecutionWorkspace
                    orderDetail={orderDetail}
                    lang={lang}
                    reloadNonce={reloadNonce}
                    executionReadinessApplicable={executionReadinessApplicable}
                    canManagePhase={permissions.canManagePhase}
                    canEditAfterVisits={canReleaseOrderPlan}
                    canCompleteVisits={hasCapability(user, "appointments.status")}
                    orderStepsLocked={orderStepsLocked}
                    phaseSaving={phaseSaving}
                    nextPhase={nextLifecycleTransition?.phase ?? null}
                    nextPhaseBlocked={Boolean(nextLifecycleTransition?.blocked)}
                    nextPhaseBlockingReasons={
                      nextLifecycleTransition?.reasons ?? []
                    }
                    detailPatientId={detailPatientId}
                    detailAppointmentsHref={detailAppointmentsHref}
                    detailDocumentsHref={detailDocumentsHref}
                    executionForm={executionForm}
                    executionBusy={executionBusy}
                    executionDirty={executionDirty}
                    executionError={executionError}
                    selectClassName={selectClassName}
                    textareaClassName={textareaClassName}
                    l={labels.l}
                    arrivalStatusLabel={labels.arrivalStatusLabel}
                    executionStatusLabel={labels.executionStatusLabel}
                    issueStatusLabel={labels.issueStatusLabel}
                    localizedBlockingReason={labels.localizedBlockingReason}
                    formatDateTimeLabel={labels.formatDateTimeLabel}
                    onExecutionFormChange={onExecutionFormChange}
                    onSaveExecutionFlow={onSaveExecutionFlow}
                    onAdvancePhase={onAdvancePhase}
                    onOpenPlanning={() =>
                      onSyncQuery({ section: "planning", step: null })
                    }
                    onOpenOverview={() => onSyncQuery({ section: null })}
                    onOpenExecutionChecklist={() =>
                      onSyncQuery({ section: "followup", sub: "tasks" })
                    }
                    onUploadClinicInvoice={
                      permissions.canManageExternalInvoices
                        ? (visit) => onOpenExternalInvoiceSheet(visit)
                        : undefined
                    }
                    onReload={onReload}
                  />
                </Suspense>
              ) : null}

              {shouldRenderOrderSection("followup") ? (
                <Suspense fallback={sectionFallback}>
                  <LazyOrderFollowupSection
                    orderDetail={orderDetail}
                    activeFollowupSubTab={activeFollowupSubTab}
                    followupReadinessApplicable={followupReadinessApplicable}
                    followupForm={followupForm}
                    followupBusy={followupBusy}
                    followupDirty={followupDirty}
                    followupError={followupError}
                    workflowChecklist={workflowChecklist}
                    workflowBusy={workflowBusy}
                    workflowPatientRequired={workflowPatientRequired}
                    canManagePhase={permissions.canManagePhase}
                    orderStepsLocked={orderStepsLocked}
                    user={user}
                    reloadNonce={reloadNonce}
                    detailPatientId={detailPatientId}
                    detailAppointmentsHref={detailAppointmentsHref}
                    detailDocumentsHref={detailDocumentsHref}
                    detailSubjectHref={detailSubjectHref}
                    onSelectSubTab={(sub) =>
                      onSyncQuery({
                        section: "followup",
                        sub: sub === "milestones" ? null : sub,
                      })
                    }
                    onFollowupFormChange={onFollowupFormChange}
                    onSaveFollowupFlow={onSaveFollowupFlow}
                    onOpenWorkflowCreate={onOpenWorkflowCreate}
                    onCompleteWorkflowItem={onCompleteWorkflowItem}
                    onMarkWorkflowItemNotRequired={onMarkWorkflowItemNotRequired}
                    onReopenWorkflowItem={onReopenWorkflowItem}
                    onReload={onReload}
                  />
                </Suspense>
              ) : null}

              {shouldRenderOrderSection("commercial") ? (
                <Suspense fallback={sectionFallback}>
                  <LazyOrderCommercialSection
                    orderDetail={orderDetail}
                    activeCommercialSubTab={activeCommercialSubTab}
                    estimateLeistungen={estimateLeistungen}
                    leistungMetrics={leistungMetrics}
                    externalInvoiceMetrics={externalInvoiceMetrics}
                    orderEconomics={orderEconomics}
                    orderEconomicsLoading={orderEconomicsLoading}
                    orderEconomicsError={orderEconomicsError}
                    agencyServices={agencyServices}
                    orderServiceGroups={orderServiceGroups}
                    serviceGroupPreviews={serviceGroupPreviews}
                    serviceGroupsLoading={serviceGroupsLoading}
                    serviceGroupsError={serviceGroupsError}
                    generatingServiceGroupId={generatingServiceGroupId}
                    approvingLeistungId={approvingLeistungId}
                    externalInvoiceUpdatingId={externalInvoiceUpdatingId}
                    reloadNonce={reloadNonce}
                    currentUserId={user?.id ?? null}
                    detailPatientId={detailPatientId}
                    detailRequiresPatient={detailRequiresPatient}
                    detailDocumentsHref={detailDocumentsHref}
                    detailInvoicesHref={detailInvoicesHref}
                    basketEditable={basketEditable}
                    basketBillable={basketBillable}
                    basketBillingView={
                      user?.role === "ceo" || user?.role === "billing"
                    }
                    basketCanRecordPayment={
                      (user?.role === "ceo" || user?.role === "billing") &&
                      hasCapability(user, "company_finance.edit")
                    }
                    basketOutlayDraft={basketOutlayDraft}
                    canCreateQuote={
                      !orderStepsLocked &&
                      (permissions.canManagePhase ||
                        hasCapability(user, "invoices.finance"))
                    }
                    canCreateInvoice={hasCapability(user, "invoices.finance")}
                    canAddLeistung={permissions.canAddLeistung}
                    canApproveLeistung={permissions.canApproveLeistung}
                    canManagePartnerCosts={permissions.canManagePartnerCosts}
                    canCancelLeistungPermission={permissions.canCancelLeistung}
                    canManageOrderGroupAndAmendments={
                      canManageOrderGroupAndAmendments
                    }
                    canManageExternalInvoices={
                      permissions.canManageExternalInvoices
                    }
                    canDecideExternalInvoicePayment={
                      permissions.canDecideExternalInvoicePayment
                    }
                    readsOnlyOrderPart={permissions.readsOnlyOrderPart}
                    orderStepsLocked={orderStepsLocked}
                    orderPaused={orderPaused}
                    orderPausedTitle={orderPausedTitle}
                    askSignedTermsChange={askSignedTermsChange}
                    onSelectSubTab={(sub) =>
                      onSyncQuery({
                        section: "commercial",
                        sub: sub === "services" ? null : sub,
                      })
                    }
                    onNavigate={onNavigate}
                    onReload={onReload}
                    onBumpReloadNonce={onBumpReloadNonce}
                    onClearBasketOutlayDraft={onClearBasketOutlayDraft}
                    onOpenAddLeistung={() =>
                      onOpenLeistungSheet({
                        form: createBlankLeistungFormForOrder(
                          orderDetail.currency,
                        ),
                        appointmentId: null,
                      })
                    }
                    onOpenServiceGroupWizard={onOpenServiceGroupWizard}
                    onDeliverLeistung={onDeliverLeistung}
                    onEditServiceDate={onEditServiceDate}
                    onApproveLeistung={onApproveLeistung}
                    onOpenPlannedCostEditor={onOpenPlannedCostEditor}
                    onOpenCancelLeistung={onOpenCancelLeistung}
                    onGenerateServiceGroupLines={onGenerateServiceGroupLines}
                    onOpenCreateExternalInvoice={() =>
                      onOpenExternalInvoiceSheet(null)
                    }
                    onExternalInvoiceServiceChange={
                      onExternalInvoiceServiceChange
                    }
                    onOpenExternalInvoiceAllocation={
                      onOpenExternalInvoiceAllocation
                    }
                    onMarkExternalInvoiceDelivered={
                      onMarkExternalInvoiceDelivered
                    }
                    onUpdateExternalInvoiceStatus={
                      onUpdateExternalInvoiceStatus
                    }
                    onPayViaCompanyBalance={onPayViaCompanyBalance}
                  />
                </Suspense>
              ) : null}
            </div>
          )}
        </AdminSheetScaffold>
      </SheetContent>
    </Sheet>
  );
}
