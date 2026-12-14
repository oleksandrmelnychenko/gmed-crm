import { useMemo } from "react";

import type { User } from "@/lib/auth";
import { hasFormChanges } from "@/lib/form-changes";
import { useLang } from "@/lib/i18n";
import { hasCapability } from "@/lib/permissions";

import type { OrderPlanningStep, OrderSectionKey } from "../sections";
import {
  SIGNATURE_RESET_REASON,
  isOrderReadinessGateApplicable,
  withStandingBlockingReasons,
} from "./blocking-reasons";
import {
  estimateServices,
  orderExecutionToForm,
  orderFollowupToForm,
  orderPlanningToForm,
  orderProcessGatesToForm,
  summarizeLeistungMetrics,
} from "./order-model";
import { resolveOrderNextStep } from "./order-next-step";
import {
  buildCompleteOrderBillingWarnings,
  summarizeExternalInvoiceMetrics,
  type OrderPageLabels,
  type OrdersPageState,
} from "./orders-page-helpers";

type UseOrdersPageDerivedParams = {
  state: OrdersPageState;
  user: User | null;
  labels: OrderPageLabels;
  activeOrderSection: OrderSectionKey;
  patientContextId: string;
  buildWorkspaceHref: (
    orderId: string,
    section?: OrderSectionKey,
    patientIdOverride?: string,
    agencyServiceId?: string,
    options?: { sub?: string | null; step?: OrderPlanningStep | null },
  ) => string;
};

export function useOrdersPageDerived({
  state,
  user,
  labels,
  activeOrderSection,
  patientContextId,
  buildWorkspaceHref,
}: UseOrdersPageDerivedParams) {
  const { t, lang } = useLang();
  const tx = t as unknown as Record<string, string>;

  const {
    executionForm,
    filters,
    followupForm,
    orderDetail,
    orderDocuments,
    planningForm,
    processGateForm,
    providerDoctors,
    selectedOrderId,
    workflowAssignments,
    workflowChecklist,
  } = state;

  const initialProcessGateForm = orderProcessGatesToForm(orderDetail?.process_gates);
  const packageCoverageDirty =
    Boolean(orderDetail) &&
    hasFormChanges(
      [processGateForm.packageCoverageStatus, processGateForm.packageCoverageNote],
      [initialProcessGateForm.packageCoverageStatus, initialProcessGateForm.packageCoverageNote],
    );

  const initialPlanningForm = orderPlanningToForm(orderDetail?.planning_preparation);
  const planningInterpreterRequired = Boolean(
    orderDetail?.planning_preparation?.interpreter_required,
  );
  const planningDirty =
    Boolean(orderDetail) &&
    hasFormChanges(
      [
        planningForm.preparationDocumentsStatus,
        planningInterpreterRequired ? planningForm.interpreterBriefingStatus : "",
      ],
      [
        initialPlanningForm.preparationDocumentsStatus,
        planningInterpreterRequired ? initialPlanningForm.interpreterBriefingStatus : "",
      ],
    );

  const executionDirty =
    Boolean(orderDetail) &&
    hasFormChanges(executionForm, orderExecutionToForm(orderDetail?.execution_flow));
  const followupDirty =
    Boolean(orderDetail) &&
    hasFormChanges(followupForm, orderFollowupToForm(orderDetail?.followup_flow));

  const filterDoctorOptions = useMemo(
    () => (filters.providerId ? (providerDoctors[filters.providerId] ?? []) : []),
    [filters.providerId, providerDoctors],
  );
  const supportingDocumentOptions = useMemo(
    () =>
      orderDocuments.filter(
        (document) =>
          document.order_id === selectedOrderId &&
          document.has_stored_file !== false &&
          !document.file_deleted_at,
      ),
    [orderDocuments, selectedOrderId],
  );

  const estimateLeistungen = useMemo(
    () => estimateServices(orderDetail?.leistungen),
    [orderDetail],
  );
  const leistungMetrics = useMemo(
    () => summarizeLeistungMetrics(estimateLeistungen),
    [estimateLeistungen],
  );
  const completeOrderBillingWarnings = useMemo(
    () =>
      buildCompleteOrderBillingWarnings(
        orderDetail?.followup_flow?.billing_closure_reasons,
        leistungMetrics.awaitingApproval,
        lang,
        labels.localizedBlockingReason,
      ),
    [
      labels.localizedBlockingReason,
      lang,
      leistungMetrics.awaitingApproval,
      orderDetail?.followup_flow?.billing_closure_reasons,
    ],
  );
  const externalInvoiceMetrics = useMemo(
    () => summarizeExternalInvoiceMetrics(orderDetail?.external_invoices),
    [orderDetail],
  );
  const nextLifecycleTransition = useMemo(
    () => orderDetail?.lifecycle?.allowed_transitions?.[0] ?? null,
    [orderDetail?.lifecycle],
  );
  const orderNextStep = useMemo(
    () =>
      orderDetail
        ? resolveOrderNextStep({
            status: orderDetail.status,
            lifecycle: orderDetail.lifecycle,
          })
        : null,
    [orderDetail],
  );
  const signatureResetPending = Boolean(
    orderDetail?.process_gates?.blocking_reasons?.includes(SIGNATURE_RESET_REASON),
  );
  const orderNextStepReasons = useMemo(
    () =>
      orderNextStep?.kind === "phase" || orderNextStep?.kind === "completion"
        ? withStandingBlockingReasons(
            orderNextStep.reasons,
            orderDetail?.process_gates?.blocking_reasons,
          )
        : [],
    [orderDetail?.process_gates?.blocking_reasons, orderNextStep],
  );
  const orderNextStepBlocked =
    (orderNextStep?.kind === "phase" || orderNextStep?.kind === "completion") &&
    (orderNextStep.blocked || signatureResetPending);

  const planningReadinessApplicable = isOrderReadinessGateApplicable(
    orderDetail?.phase,
    "planning",
  );
  const processGateReadinessApplicable = isOrderReadinessGateApplicable(
    orderDetail?.phase,
    "process",
  );
  const executionReadinessApplicable = isOrderReadinessGateApplicable(
    orderDetail?.phase,
    "execution",
  );
  const followupReadinessApplicable = isOrderReadinessGateApplicable(
    orderDetail?.phase,
    "followup",
  );
  const activeWorkflowAssignments = useMemo(
    () => workflowAssignments.filter((item) => !item.revoked_at && item.user_active),
    [workflowAssignments],
  );

  const orderStepsLocked =
    orderDetail?.status === "completed" || orderDetail?.status === "cancelled";
  const orderPaused = orderDetail?.status === "paused";
  const orderPausedTitle = lang === "de" ? "Auftrag pausiert" : "Заказ на паузе";
  const basketRole =
    user?.role === "ceo" || user?.role === "patient_manager" || user?.role === "billing";
  const basketEditable = basketRole && orderDetail?.status !== "cancelled";
  const basketBillable = basketRole && orderDetail?.status !== "cancelled";

  const detailPatientId = orderDetail?.patient_id || null;
  const detailLeadId = orderDetail?.lead_id || orderDetail?.source_lead_id || null;
  const detailLeadLabel = lang === "de" ? "Lead" : "Лид";
  const detailSubjectLabel = detailPatientId
    ? t.orders_patient
    : detailLeadId
      ? detailLeadLabel
      : t.orders_patient;
  const detailSubjectName = orderDetail?.patient_name?.trim() || tx.common_not_set;
  const detailSubjectReference = detailPatientId
    ? orderDetail?.patient_pid?.trim() || ""
    : detailLeadId
      ? detailLeadLabel
      : "";
  const detailLeadHref = detailLeadId ? `/leads?lead=${encodeURIComponent(detailLeadId)}` : "";
  const detailSubjectHref = detailPatientId
    ? `/patients/${detailPatientId}?tab=orders`
    : detailLeadHref;
  const detailPatientQuery = detailPatientId
    ? `&patient=${encodeURIComponent(detailPatientId)}`
    : "";
  const detailOrderHref = orderDetail ? `order=${encodeURIComponent(orderDetail.id)}` : "";
  const detailAppointmentsHref = orderDetail
    ? `/appointments?${detailOrderHref}${detailPatientQuery}&return_to=${encodeURIComponent(
        buildWorkspaceHref(orderDetail.id, activeOrderSection, patientContextId),
      )}`
    : "";
  const detailNewAppointmentHref =
    orderDetail &&
    detailPatientId &&
    !orderStepsLocked &&
    hasCapability(user, "appointments.edit")
      ? `${detailAppointmentsHref}&create=1`
      : "";
  const canReleaseOrderPlan = Boolean(
    detailNewAppointmentHref && (user?.role === "ceo" || user?.role === "patient_manager"),
  );
  const canDraftOrderPlan = Boolean(
    orderDetail &&
      !detailPatientId &&
      detailLeadId &&
      !orderStepsLocked &&
      (user?.role === "ceo" || user?.role === "patient_manager"),
  );
  const interpretersByDayShown = Boolean(
    detailPatientId && hasCapability(user, "appointments.assign_interpreter"),
  );
  const detailDocumentsHref = orderDetail
    ? `/documents?${detailOrderHref}${detailPatientQuery}`
    : "";
  const detailInvoicesHref = orderDetail
    ? `/invoices?${detailOrderHref}${detailPatientQuery}`
    : "";
  const detailRequiresPatient = Boolean(orderDetail && !detailPatientId && detailLeadId);
  const workflowPatientRequired =
    workflowChecklist?.blocked_reason === "patient_required" || detailRequiresPatient;

  return {
    packageCoverageDirty,
    planningDirty,
    executionDirty,
    followupDirty,
    filterDoctorOptions,
    supportingDocumentOptions,
    estimateLeistungen,
    leistungMetrics,
    completeOrderBillingWarnings,
    externalInvoiceMetrics,
    nextLifecycleTransition,
    orderNextStep,
    signatureResetPending,
    orderNextStepReasons,
    orderNextStepBlocked,
    planningReadinessApplicable,
    processGateReadinessApplicable,
    executionReadinessApplicable,
    followupReadinessApplicable,
    activeWorkflowAssignments,
    orderStepsLocked,
    orderPaused,
    orderPausedTitle,
    basketEditable,
    basketBillable,
    detailPatientId,
    detailLeadId,
    detailSubjectLabel,
    detailSubjectName,
    detailSubjectReference,
    detailSubjectHref,
    detailAppointmentsHref,
    detailNewAppointmentHref,
    canReleaseOrderPlan,
    canDraftOrderPlan,
    interpretersByDayShown,
    detailDocumentsHref,
    detailInvoicesHref,
    detailRequiresPatient,
    workflowPatientRequired,
  };
}
