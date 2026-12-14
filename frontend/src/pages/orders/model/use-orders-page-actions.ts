import { useRef, useState, type Dispatch, type SetStateAction } from "react";

import type { ApiRequestError } from "@/lib/api";
import { generateServiceGroupLines } from "@/lib/api/clinical";
import { appDateKey } from "@/lib/app-time-zone";
import { useLang } from "@/lib/i18n";
import { localizeTaskTitle } from "@/lib/task-labels";
import type {
  CompanyFinancialAccount,
  CompanyProviderLiability,
} from "@/pages/company-finance/types";

import {
  approveOrderLeistung,
  completeWorkflowChecklistItem,
  fetchOrderOpenConciergeServices,
  fetchOrderOpenTaskTitles,
  markExternalInvoicePaidByPatient,
  markWorkflowChecklistItemNotRequired,
  reopenWorkflowChecklistItem,
  updateExternalInvoice,
  updateOrderExecutionFlow,
  updateOrderFollowupFlow,
  updateOrderPhase,
  updateOrderPlanningPreparation,
  updateOrderProcessGates,
  updateOrderStatus,
} from "../data/order-api";
import type { DeliverLeistungTarget } from "../ui/deliver-leistung-dialog";
import type { SignedTermsAskState } from "../ui/sheets/order-page-overlays";
import { resolveOrderBlockingReason } from "./blocking-reasons";
import {
  keepsSignatureOnServiceAdd,
  signedTermsBudgetBufferNote,
  signedTermsChangeConfirmText,
  withSignedTermsConfirmation,
  type SignedTermsChoice,
} from "./client-signature";
import { canSplitLeistungDelivery } from "./deliver-leistung";
import {
  nextPhase,
  optString,
  supplierInvoiceServiceRequiredText,
  workflowChecklistErrorText,
} from "./order-model";
import {
  buildProviderLiabilityFromExternalInvoice,
  type OrderPageLabels,
  type OrdersPagePatch,
  type OrdersPageState,
} from "./orders-page-helpers";
import type {
  ExternalInvoicePaidBy,
  ExternalInvoiceStatus,
  OrderStatus,
} from "./types";

type UseOrdersPageActionsParams = {
  state: OrdersPageState;
  dispatch: Dispatch<OrdersPagePatch>;
  labels: OrderPageLabels;
  packageCoverageDirty: boolean;
  planningDirty: boolean;
  executionDirty: boolean;
  followupDirty: boolean;
  orderStepsLocked: boolean;
  triggerReload: () => void;
  setCancelOrderOpen: Dispatch<SetStateAction<boolean>>;
  setPauseOrderOpen: Dispatch<SetStateAction<boolean>>;
  setDeliverLeistungTarget: Dispatch<SetStateAction<DeliverLeistungTarget | null>>;
  setProviderSettlementTarget: Dispatch<SetStateAction<CompanyProviderLiability | null>>;
  setProviderSettlementAccounts: Dispatch<SetStateAction<CompanyFinancialAccount[]>>;
};

export function useOrdersPageActions({
  state,
  dispatch,
  labels,
  packageCoverageDirty,
  planningDirty,
  executionDirty,
  followupDirty,
  orderStepsLocked,
  triggerReload,
  setCancelOrderOpen,
  setPauseOrderOpen,
  setDeliverLeistungTarget,
  setProviderSettlementTarget,
  setProviderSettlementAccounts,
}: UseOrdersPageActionsParams) {
  const { t, lang } = useLang();

  const {
    executionBusy,
    executionForm,
    externalInvoiceUpdatingId,
    followupBusy,
    followupForm,
    orderDetail,
    phaseSaving,
    planningBusy,
    planningForm,
    processGateBusy,
    processGateForm,
    selectedOrderId,
  } = state;

  const phaseAdvancePending = useRef(false);
  const statusChangePending = useRef(false);
  const externalInvoiceStatusInFlightRef = useRef(false);

  const [statusSaving, setStatusSaving] = useState<OrderStatus | null>(null);
  const [statusError, setStatusError] = useState<string | null>(null);
  const [signedTermsAsk, setSignedTermsAsk] = useState<SignedTermsAskState | null>(null);
  const [completeOrderAsk, setCompleteOrderAsk] = useState(false);
  const [completeOrderOpenTasks, setCompleteOrderOpenTasks] = useState<string[]>([]);
  const [completeOrderOpenServices, setCompleteOrderOpenServices] = useState<string[]>([]);

  const askSignedTermsChange = (refusal: ApiRequestError) =>
    new Promise<boolean>((resolve) => {
      setSignedTermsAsk({
        text: signedTermsChangeConfirmText(refusal, null),
        bufferNote: null,
        allowKeepSignature: false,
        resolve: (choice) => resolve(choice === "reset_signature"),
      });
    });

  const askSignedTermsServiceChoice = (refusal: ApiRequestError) =>
    new Promise<SignedTermsChoice>((resolve) => {
      const allowKeepSignature = keepsSignatureOnServiceAdd(orderDetail?.phase);
      setSignedTermsAsk({
        text: signedTermsChangeConfirmText(refusal, null),
        bufferNote: allowKeepSignature ? signedTermsBudgetBufferNote(refusal, lang) : null,
        allowKeepSignature,
        resolve,
      });
    });

  async function handleAdvancePhase() {
    if (
      !orderDetail ||
      phaseSaving ||
      statusSaving ||
      phaseAdvancePending.current ||
      orderDetail.status !== "active"
    ) {
      return;
    }
    const phase = orderDetail.lifecycle?.next_stage ?? nextPhase(orderDetail.phase);
    const transition = orderDetail.lifecycle?.allowed_transitions.find(
      (item) => item.phase === phase,
    );
    if (!phase || transition?.blocked) return;
    phaseAdvancePending.current = true;
    dispatch({ phaseSaving: true, phaseError: null });
    try {
      await updateOrderPhase(orderDetail.id, phase);
      window.dispatchEvent(
        new CustomEvent("gmed:order-phase-changed", {
          detail: { orderId: orderDetail.id, phase },
        }),
      );
      triggerReload();
    } catch (error) {
      dispatch({
        phaseError:
          error instanceof Error ? error.message : labels.l("orders_error_advance_phase"),
      });
    } finally {
      phaseAdvancePending.current = false;
      dispatch({ phaseSaving: false });
    }
  }

  async function handleOrderStatusChange(status: OrderStatus, confirmed = false) {
    if (!orderDetail || status === orderDetail.status || statusSaving || phaseSaving) {
      return;
    }
    if (status === "cancelled") {
      setCancelOrderOpen(true);
      return;
    }
    if (status === "paused") {
      setPauseOrderOpen(true);
      return;
    }
    if (status === "completed" && !confirmed) {
      setCompleteOrderAsk(true);
      setCompleteOrderOpenTasks([]);
      const orderId = orderDetail.id;
      void fetchOrderOpenTaskTitles(orderId)
        .then((titles) =>
          setCompleteOrderOpenTasks(titles.map((title) => localizeTaskTitle(title, lang))),
        )
        .catch(() => setCompleteOrderOpenTasks([]));
      setCompleteOrderOpenServices([]);
      void fetchOrderOpenConciergeServices(orderId)
        .then(setCompleteOrderOpenServices)
        .catch(() => setCompleteOrderOpenServices([]));
      return;
    }

    if (statusChangePending.current) return;
    statusChangePending.current = true;
    setStatusSaving(status);
    setStatusError(null);
    try {
      await updateOrderStatus(orderDetail.id, status);
      triggerReload();
    } catch (error) {
      setStatusError(
        error instanceof Error
          ? error.message
          : lang === "de"
            ? "Der Auftragsstatus konnte nicht aktualisiert werden."
            : "Не удалось обновить статус заказа.",
      );
    } finally {
      statusChangePending.current = false;
      setStatusSaving(null);
    }
  }

  async function handleSavePackageCoverage() {
    if (!selectedOrderId || processGateBusy || !packageCoverageDirty) return;
    if (orderStepsLocked) {
      dispatch({ processGateError: labels.l("orders_steps_locked") });
      return;
    }
    dispatch({ processGateBusy: true, processGateError: null });
    try {
      await updateOrderProcessGates(selectedOrderId, {
        package_coverage_status: processGateForm.packageCoverageStatus,
        package_coverage_note: optString(processGateForm.packageCoverageNote),
      });
      triggerReload();
    } catch (error) {
      dispatch({
        processGateError:
          error instanceof Error
            ? error.message
            : labels.l("orders_error_update_package_coverage"),
      });
    } finally {
      dispatch({ processGateBusy: false });
    }
  }

  async function handleSavePlanningPreparation() {
    if (!selectedOrderId || planningBusy || !planningDirty) return;
    if (orderStepsLocked) {
      dispatch({ planningError: labels.l("orders_steps_locked") });
      return;
    }
    dispatch({ planningBusy: true, planningError: null });
    try {
      const interpreterRequired = Boolean(orderDetail?.planning_preparation?.interpreter_required);
      await updateOrderPlanningPreparation(selectedOrderId, {
        preparation_documents_status: planningForm.preparationDocumentsStatus,
        interpreter_briefing_status: interpreterRequired
          ? planningForm.interpreterBriefingStatus
          : "not_needed",
      });
      triggerReload();
    } catch (error) {
      dispatch({
        planningError:
          error instanceof Error ? error.message : labels.l("orders_error_update_planning"),
      });
    } finally {
      dispatch({ planningBusy: false });
    }
  }

  async function handleSaveExecutionFlow() {
    if (!selectedOrderId || executionBusy || !executionDirty) return;
    if (orderStepsLocked) {
      dispatch({ executionError: labels.l("orders_steps_locked") });
      return;
    }
    dispatch({ executionBusy: true, executionError: null });
    try {
      await updateOrderExecutionFlow(selectedOrderId, {
        arrival_status: executionForm.arrivalStatus,
        medical_execution_status: executionForm.medicalExecutionStatus,
        non_medical_execution_status: executionForm.nonMedicalExecutionStatus,
        interpreter_service_status: executionForm.interpreterServiceStatus,
        issue_status: executionForm.issueStatus,
        deviation_note: optString(executionForm.deviationNote),
        execution_summary: optString(executionForm.executionSummary),
      });
      triggerReload();
    } catch (error) {
      dispatch({
        executionError:
          error instanceof Error
            ? error.message
            : labels.l("orders_error_update_execution_flow"),
      });
    } finally {
      dispatch({ executionBusy: false });
    }
  }

  async function handleSaveFollowupFlow() {
    if (!selectedOrderId || followupBusy || !followupDirty) return;
    if (orderStepsLocked) {
      dispatch({ followupError: labels.l("orders_steps_locked") });
      return;
    }
    dispatch({ followupBusy: true, followupError: null });
    try {
      await updateOrderFollowupFlow(selectedOrderId, {
        doctor_followup_status: followupForm.doctorFollowupStatus,
        followup_1w_status: followupForm.followup1wStatus,
        followup_1m_status: followupForm.followup1mStatus,
        followup_6m_status: followupForm.followup6mStatus,
        followup_1w_date: followupForm.followup1wDate,
        followup_1m_date: followupForm.followup1mDate,
        followup_6m_date: followupForm.followup6mDate,
        package_end_date: followupForm.packageEndDate,
        package_end_status: followupForm.packageEndStatus,
        results_handoff_status: followupForm.resultsHandoffStatus,
        followup_summary: optString(followupForm.followupSummary),
      });
      triggerReload();
    } catch (error) {
      const reason = error instanceof Error ? resolveOrderBlockingReason(error.message) : null;
      dispatch({
        followupError: reason
          ? labels.l(reason.key, reason.values)
          : error instanceof Error
            ? error.message
            : labels.l("orders_error_update_followup_flow"),
      });
    } finally {
      dispatch({ followupBusy: false });
    }
  }

  function handleDeliverLeistung(leistungId: string) {
    if (!selectedOrderId) return;
    const line = orderDetail?.leistungen?.find((item) => item.id === leistungId);
    setDeliverLeistungTarget({
      id: leistungId,
      name: line ? labels.normalizeLeistungDescription(line.description) : "",
      plannedQuantity: line?.quantity,
      unitLabel:
        line?.agency_service_unit_label_snapshot ?? line?.agency_service_unit_label ?? null,
      unitPrice: line?.unit_price,
      currency: line?.currency || orderDetail?.currency || "EUR",
      vatRate: line?.vat_rate_snapshot ?? line?.vat_rate,
      discountPercent: line?.discount_percent,
      isCostPassthrough: line?.is_cost_passthrough ?? false,
      allowSplit: canSplitLeistungDelivery(line),
    });
  }

  async function handleApproveLeistung(leistungId: string) {
    if (!selectedOrderId) return;
    dispatch({ approvingLeistungId: leistungId });
    try {
      await approveOrderLeistung(selectedOrderId, leistungId);
      triggerReload();
    } catch (error) {
      dispatch({
        detailError:
          error instanceof Error ? error.message : labels.l("orders_error_approve_leistung"),
      });
    } finally {
      dispatch({ approvingLeistungId: null });
    }
  }

  async function handleGenerateServiceGroupLines(
    serviceGroupId: string,
    overrideDuplicates = false,
  ) {
    dispatch({
      generatingServiceGroupId: serviceGroupId,
      serviceGroupsError: null,
    });
    try {
      await withSignedTermsConfirmation(
        (confirmSignatureReset) =>
          generateServiceGroupLines(serviceGroupId, overrideDuplicates, confirmSignatureReset),
        askSignedTermsChange,
      );
      triggerReload();
    } catch (error) {
      dispatch({
        serviceGroupsError:
          error instanceof Error ? error.message : t.orders_service_group_lines_failed_generate,
      });
    } finally {
      dispatch({ generatingServiceGroupId: null });
    }
  }

  async function handleUpdateExternalInvoiceStatus(
    externalInvoiceId: string,
    status: ExternalInvoiceStatus,
    paidBy?: ExternalInvoicePaidBy,
  ) {
    if (
      !selectedOrderId ||
      externalInvoiceStatusInFlightRef.current ||
      externalInvoiceUpdatingId !== null
    ) {
      return;
    }
    externalInvoiceStatusInFlightRef.current = true;
    dispatch({ externalInvoiceUpdatingId: externalInvoiceId, detailError: null });
    try {
      if (status === "paid" && paidBy === "patient") {
        await markExternalInvoicePaidByPatient(externalInvoiceId, appDateKey());
      } else {
        await updateExternalInvoice(selectedOrderId, externalInvoiceId, {
          status,
          paid_by: paidBy,
        });
      }
      triggerReload();
    } catch (error) {
      const message = error instanceof Error ? error.message : "";
      dispatch({
        detailError: message.includes("allocations of this supplier invoice before cancelling")
          ? labels.l("orders_external_invoice_cancel_allocations_first")
          : (supplierInvoiceServiceRequiredText(error, lang) ??
              (message || labels.l("orders_error_update_external_invoice"))),
      });
    } finally {
      externalInvoiceStatusInFlightRef.current = false;
      dispatch({ externalInvoiceUpdatingId: null });
    }
  }

  async function handleMarkExternalInvoiceDelivered(externalInvoiceId: string) {
    if (!selectedOrderId) return;
    dispatch({ externalInvoiceUpdatingId: externalInvoiceId, detailError: null });
    try {
      await updateExternalInvoice(selectedOrderId, externalInvoiceId, {
        service_delivered: true,
      });
      triggerReload();
    } catch (error) {
      dispatch({
        detailError:
          supplierInvoiceServiceRequiredText(error, lang) ??
          (error instanceof Error
            ? error.message
            : labels.l("orders_error_update_external_invoice")),
      });
    } finally {
      dispatch({ externalInvoiceUpdatingId: null });
    }
  }

  async function handleExternalInvoiceServiceChange(
    externalInvoiceId: string,
    orderLeistungId: string,
  ) {
    if (!selectedOrderId) return;
    dispatch({ externalInvoiceUpdatingId: externalInvoiceId, detailError: null });
    try {
      await updateExternalInvoice(
        selectedOrderId,
        externalInvoiceId,
        orderLeistungId ? { order_leistung_id: orderLeistungId } : { clear_order_leistung: true },
      );
      triggerReload();
    } catch (error) {
      dispatch({
        detailError:
          supplierInvoiceServiceRequiredText(error, lang) ??
          (error instanceof Error ? error.message : String(error)),
      });
    } finally {
      dispatch({ externalInvoiceUpdatingId: null });
    }
  }

  async function changeWorkflowItem(action: () => Promise<unknown>) {
    if (!selectedOrderId) return;
    dispatch({ workflowBusy: true, detailError: null });
    try {
      await action();
      triggerReload();
    } catch (error) {
      dispatch({
        detailError: workflowChecklistErrorText(error, {
          fallback: labels.l("orders_error_complete_checklist_item"),
          forbidden: labels.l("orders_checklist_action_forbidden"),
        }),
      });
    } finally {
      dispatch({ workflowBusy: false });
    }
  }

  function handleCompleteWorkflowItem(itemId: string) {
    if (!selectedOrderId) return;
    void changeWorkflowItem(() => completeWorkflowChecklistItem(selectedOrderId, itemId));
  }

  function handleMarkWorkflowItemNotRequired(itemId: string) {
    if (!selectedOrderId) return;
    void changeWorkflowItem(() => markWorkflowChecklistItemNotRequired(selectedOrderId, itemId));
  }

  function handleReopenWorkflowItem(itemId: string) {
    if (!selectedOrderId) return;
    void changeWorkflowItem(() => reopenWorkflowChecklistItem(selectedOrderId, itemId));
  }

  function handlePayViaCompanyBalance(invoiceId: string) {
    const invoice = (orderDetail?.external_invoices ?? []).find((item) => item.id === invoiceId);
    if (!orderDetail || !invoice) return;
    const invCurrency = invoice.currency || orderDetail.currency || "EUR";
    setProviderSettlementAccounts([]);
    setProviderSettlementTarget(buildProviderLiabilityFromExternalInvoice(orderDetail, invoice));
    void import("@/pages/company-finance/data")
      .then(({ fetchCompanyFinancialAccounts }) =>
        fetchCompanyFinancialAccounts(invCurrency, true),
      )
      .then((data) => setProviderSettlementAccounts(data.items ?? []))
      .catch(() => setProviderSettlementAccounts([]));
  }

  return {
    statusSaving,
    statusError,
    signedTermsAsk,
    setSignedTermsAsk,
    askSignedTermsChange,
    askSignedTermsServiceChoice,
    completeOrderAsk,
    setCompleteOrderAsk,
    completeOrderOpenTasks,
    completeOrderOpenServices,
    handleAdvancePhase,
    handleOrderStatusChange,
    handleSavePackageCoverage,
    handleSavePlanningPreparation,
    handleSaveExecutionFlow,
    handleSaveFollowupFlow,
    handleDeliverLeistung,
    handleApproveLeistung,
    handleGenerateServiceGroupLines,
    handleUpdateExternalInvoiceStatus,
    handleMarkExternalInvoiceDelivered,
    handleExternalInvoiceServiceChange,
    handleCompleteWorkflowItem,
    handleMarkWorkflowItemNotRequired,
    handleReopenWorkflowItem,
    handlePayViaCompanyBalance,
  };
}
