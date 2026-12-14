import { Suspense, lazy } from "react";
import { type ApiRequestError, clearApiCache } from "@/lib/api";
import { useLang } from "@/lib/i18n";
import type {
  CompanyFinancialAccount,
  CompanyProviderLiability,
} from "@/pages/company-finance/types";
import type { AgencyServiceItem } from "@/pages/contracts/model/types";
import type { ProviderTaxonomyNode } from "@/pages/providers/model/types";
import type { SignedTermsChoice } from "../../model/client-signature";
import type {
  DoctorOption,
  Leistung,
  LeistungFormState,
  OrderDetail,
  OrderStatus,
  PatientAssignmentOption,
  PatientOption,
  ProviderOption,
  SupportingDocumentOption,
} from "../../model/types";
import type { CancelLeistungTarget } from "../cancel-leistung-dialog";
import type { DeliverLeistungTarget } from "../deliver-leistung-dialog";
import type { VisitClinicInvoiceTarget } from "../order-after-visits";
import type { BasketOutlayDraft } from "../order-basket-panel";
import type { PlannedCostEditorTarget } from "./order-planned-cost-sheet";

const LazyExternalInvoiceAllocationSheet = lazy(async () => {
  const mod = await import("../external-invoice-allocation-sheet");
  return { default: mod.ExternalInvoiceAllocationSheet };
});

const LazyProviderSettlementDialog = lazy(async () => {
  const mod = await import("@/pages/company-finance/provider-settlement-dialog");
  return { default: mod.ProviderSettlementDialog };
});

const LazyOrderDebtManagementSheet = lazy(async () => {
  const mod = await import("./order-debt-management-sheet");
  return { default: mod.OrderDebtManagementSheet };
});

const LazyOrderPlannedCostSheet = lazy(async () => {
  const mod = await import("./order-planned-cost-sheet");
  return { default: mod.OrderPlannedCostSheet };
});

const LazyDeliverLeistungDialog = lazy(async () => {
  const mod = await import("../deliver-leistung-dialog");
  return { default: mod.DeliverLeistungDialog };
});

const LazyCancelLeistungDialog = lazy(async () => {
  const mod = await import("../cancel-leistung-dialog");
  return { default: mod.CancelLeistungDialog };
});

const LazyOrderCancellationDialog = lazy(async () => {
  const mod = await import("../order-cancellation");
  return { default: mod.OrderCancellationDialog };
});

const LazyOrderPauseDialog = lazy(async () => {
  const mod = await import("../order-pause-dialog");
  return { default: mod.OrderPauseDialog };
});

const LazyOrderExternalInvoiceSheet = lazy(async () => {
  const mod = await import("./order-external-invoice-sheet");
  return { default: mod.OrderExternalInvoiceSheet };
});

const LazyOrderServiceGroupWizardSheet = lazy(async () => {
  const mod = await import("./order-service-group-wizard-sheet");
  return { default: mod.OrderServiceGroupWizardSheet };
});

const LazyOrderWorkflowCreateSheet = lazy(async () => {
  const mod = await import("./order-workflow-create-sheet");
  return { default: mod.OrderWorkflowCreateSheet };
});

const LazyCreateOrderSheet = lazy(async () => {
  const mod = await import("./create-order-sheet");
  return { default: mod.CreateOrderSheet };
});

const LazyCreateLeistungSheet = lazy(async () => {
  const mod = await import("./create-leistung-sheet");
  return { default: mod.CreateLeistungSheet };
});

const LazyLeadConfirmDialog = lazy(async () => {
  const mod = await import("@/pages/leads/ui/lead-confirm-dialog");
  return { default: mod.LeadConfirmDialog };
});

export type SignedTermsAskState = {
  text: string;
  bufferNote: string | null;
  allowKeepSignature: boolean;
  resolve: (choice: SignedTermsChoice) => void;
};

export type OrderPageOverlaysProps = {
  selectedOrderId: string | null;
  orderDetail: OrderDetail | null;
  detailPatientId: string | null;
  estimateLeistungen: Leistung[];
  locale: string;
  currentUserId: string | null;
  patients: PatientOption[];
  providers: ProviderOption[];
  taxonomyNodes: ProviderTaxonomyNode[];
  providerDoctors: Record<string, DoctorOption[]>;
  agencyServices: AgencyServiceItem[];
  agencyServicesLoaded: boolean;
  requestedAgencyServiceId: string;
  supportingDocumentOptions: SupportingDocumentOption[];
  activeWorkflowAssignments: PatientAssignmentOption[];
  canManagePartnerCosts: boolean;
  readsOnlyOrderPart: boolean;
  canViewInvoices: boolean;
  canDecideExternalInvoicePayment: boolean;
  basketEditable: boolean;
  statusSaving: OrderStatus | null;
  externalInvoiceAllocationId: string | null;
  providerSettlementTarget: CompanyProviderLiability | null;
  providerSettlementAccounts: CompanyFinancialAccount[];
  debtManagementSheetOpen: boolean;
  plannedCostEditor: PlannedCostEditorTarget | null;
  deliverLeistungTarget: DeliverLeistungTarget | null;
  cancelLeistungTarget: CancelLeistungTarget | null;
  cancelOrderOpen: boolean;
  pauseOrderOpen: boolean;
  externalInvoiceSheetState: {
    visitTarget: VisitClinicInvoiceTarget | null;
  } | null;
  serviceGroupWizardOpen: boolean;
  workflowCreateOpen: boolean;
  createSheetState: { initialPatientId: string } | null;
  leistungSheetState: {
    form: LeistungFormState;
    appointmentId: string | null;
  } | null;
  signedTermsAsk: SignedTermsAskState | null;
  completeOrderAsk: boolean;
  completeOrderOpenTasks: string[];
  completeOrderOpenServices: string[];
  completeOrderBillingWarnings: string[];
  askSignedTermsServiceChoice: (
    refusal: ApiRequestError,
  ) => Promise<SignedTermsChoice>;
  onCloseExternalInvoiceAllocation: () => void;
  onCloseProviderSettlement: () => void;
  onCloseDebtManagement: () => void;
  onClosePlannedCostEditor: () => void;
  onCloseDeliverLeistung: () => void;
  onCloseCancelLeistung: () => void;
  onCloseCancelOrder: () => void;
  onClosePauseOrder: () => void;
  onCloseExternalInvoiceSheet: () => void;
  onMoveExternalInvoiceToBasket: (draft: BasketOutlayDraft) => void;
  onCloseServiceGroupWizard: () => void;
  onCloseWorkflowCreate: () => void;
  onCloseCreateOrder: (clearRequestedService: boolean) => void;
  onOrderCreated: (
    orderId: string,
    patientId: string,
    agencyServiceId: string,
  ) => void;
  onCloseLeistungSheet: () => void;
  onEnsureProviderDoctors: (providerId: string) => void;
  onResolveSignedTerms: (choice: SignedTermsChoice) => void;
  onConfirmCompleteOrder: () => void;
  onCancelCompleteOrder: () => void;
  onReload: () => void;
};

function SignedTermsConfirmOverlay({
  lang,
  signedTermsAsk,
  onResolveSignedTerms,
}: {
  lang: string;
  signedTermsAsk: SignedTermsAskState;
  onResolveSignedTerms: (choice: SignedTermsChoice) => void;
}) {
  return (
    <Suspense fallback={null}>
      <LazyLeadConfirmDialog
        open
        testId="order-signed-terms-change-dialog"
        title={
          lang === "de"
            ? "Unterschriebene Auftragsbedingungen ändern?"
            : "Изменить подписанные условия заказа?"
        }
        description={
          <>
            <span className="block">{signedTermsAsk.text}</span>
            {signedTermsAsk.bufferNote ? (
              <span className="mt-2 block font-medium text-foreground">
                {signedTermsAsk.bufferNote}
              </span>
            ) : null}
          </>
        }
        secondaryLabel={
          signedTermsAsk.allowKeepSignature
            ? lang === "de"
              ? "Im Ablauf hinzufügen (Unterschrift behalten)"
              : "Добавить без сброса подписи"
            : undefined
        }
        confirmLabel={
          lang === "de"
            ? "Ändern, Unterschrift entfällt"
            : "Изменить, подпись сбросится"
        }
        cancelLabel={lang === "de" ? "Abbrechen" : "Отмена"}
        destructive
        onSecondary={
          signedTermsAsk.allowKeepSignature
            ? () => onResolveSignedTerms("keep_signature")
            : undefined
        }
        onConfirm={() => onResolveSignedTerms("reset_signature")}
        onCancel={() => onResolveSignedTerms("cancel")}
      />
    </Suspense>
  );
}

function CompleteOrderConfirmOverlay({
  lang,
  orderNumber,
  openTasks,
  openServices,
  billingWarnings,
  busy,
  onConfirm,
  onCancel,
}: {
  lang: string;
  orderNumber: string;
  openTasks: string[];
  openServices: string[];
  billingWarnings: string[];
  busy: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  return (
    <Suspense fallback={null}>
      <LazyLeadConfirmDialog
        open
        testId="order-complete-dialog"
        title={lang === "de" ? "Auftrag abschließen?" : "Завершить заказ?"}
        description={
          <>
            <span className="block">
              {lang === "de"
                ? `Der Auftrag ${orderNumber} wird als abgeschlossen markiert.`
                : `Заказ ${orderNumber} будет отмечен как завершённый.`}
            </span>
            {openTasks.length > 0 ? (
              <span className="mt-2 block" data-testid="order-complete-open-tasks">
                {lang === "de"
                  ? `Diese Aufgaben bleiben offen und müssen von ihren Verantwortlichen erledigt werden: ${openTasks.join(", ")}.`
                  : `Эти задачи останутся открытыми, их закрывают ответственные: ${openTasks.join(", ")}.`}
              </span>
            ) : null}
            {openServices.length > 0 ? (
              <span className="mt-2 block" data-testid="order-complete-open-services">
                {lang === "de"
                  ? `Diese Concierge-Buchungen sind noch offen und bleiben bestehen: ${openServices.join(", ")}.`
                  : `Эти консьерж-бронирования ещё открыты и останутся без изменений: ${openServices.join(", ")}.`}
              </span>
            ) : null}
            {billingWarnings.length > 0 ? (
              <span
                className="mt-2 block font-medium text-amber-800 dark:text-amber-300"
                data-testid="order-complete-billing-open"
              >
                <span className="block">
                  {lang === "de"
                    ? "Abrechnung noch offen:"
                    : "Расчёты по заказу не закрыты:"}
                </span>
                {billingWarnings.map((warning) => (
                  <span key={warning} className="block">
                    {`• ${warning}`}
                  </span>
                ))}
              </span>
            ) : null}
          </>
        }
        confirmLabel={lang === "de" ? "Abschließen" : "Завершить"}
        cancelLabel={lang === "de" ? "Abbrechen" : "Отмена"}
        busy={busy}
        onConfirm={onConfirm}
        onCancel={onCancel}
      />
    </Suspense>
  );
}

function OrderBillingAndStatusOverlays({
  selectedOrderId,
  orderDetail,
  locale,
  lang,
  activeWorkflowAssignments,
  externalInvoiceAllocationId,
  providerSettlementTarget,
  providerSettlementAccounts,
  debtManagementSheetOpen,
  plannedCostEditor,
  deliverLeistungTarget,
  cancelLeistungTarget,
  cancelOrderOpen,
  pauseOrderOpen,
  onCloseExternalInvoiceAllocation,
  onCloseProviderSettlement,
  onCloseDebtManagement,
  onClosePlannedCostEditor,
  onCloseDeliverLeistung,
  onCloseCancelLeistung,
  onCloseCancelOrder,
  onClosePauseOrder,
  onReload,
}: Pick<
  OrderPageOverlaysProps,
  | "selectedOrderId"
  | "orderDetail"
  | "locale"
  | "activeWorkflowAssignments"
  | "externalInvoiceAllocationId"
  | "providerSettlementTarget"
  | "providerSettlementAccounts"
  | "debtManagementSheetOpen"
  | "plannedCostEditor"
  | "deliverLeistungTarget"
  | "cancelLeistungTarget"
  | "cancelOrderOpen"
  | "pauseOrderOpen"
  | "onCloseExternalInvoiceAllocation"
  | "onCloseProviderSettlement"
  | "onCloseDebtManagement"
  | "onClosePlannedCostEditor"
  | "onCloseDeliverLeistung"
  | "onCloseCancelLeistung"
  | "onCloseCancelOrder"
  | "onClosePauseOrder"
  | "onReload"
> & { lang: "de" | "ru" }) {
  const unsignedOrder =
    (orderDetail?.phase === "discovery" || orderDetail?.phase === "intake") &&
    !(orderDetail.signed_patient && orderDetail.signed_agency);

  return (
    <>
      {externalInvoiceAllocationId ? (
        <Suspense fallback={null}>
          <LazyExternalInvoiceAllocationSheet
            key={externalInvoiceAllocationId}
            open
            orderId={selectedOrderId ?? ""}
            externalInvoiceId={externalInvoiceAllocationId}
            onOpenChange={(open) => {
              if (!open) onCloseExternalInvoiceAllocation();
            }}
            onChanged={onReload}
          />
        </Suspense>
      ) : null}

      {providerSettlementTarget ? (
        <Suspense fallback={null}>
          <LazyProviderSettlementDialog
            liability={providerSettlementTarget}
            accounts={providerSettlementAccounts}
            locale={locale}
            onClose={onCloseProviderSettlement}
            onChanged={onReload}
          />
        </Suspense>
      ) : null}

      {debtManagementSheetOpen && selectedOrderId ? (
        <Suspense fallback={null}>
          <LazyOrderDebtManagementSheet
            key={selectedOrderId}
            open
            orderId={selectedOrderId}
            processGates={orderDetail?.process_gates}
            activeWorkflowAssignments={activeWorkflowAssignments}
            onClose={onCloseDebtManagement}
            onSaved={onReload}
          />
        </Suspense>
      ) : null}

      {plannedCostEditor && selectedOrderId ? (
        <Suspense fallback={null}>
          <LazyOrderPlannedCostSheet
            key={plannedCostEditor.leistungId}
            orderId={selectedOrderId}
            target={plannedCostEditor}
            onClose={onClosePlannedCostEditor}
            onSaved={onReload}
          />
        </Suspense>
      ) : null}

      {deliverLeistungTarget ? (
        <Suspense fallback={null}>
          <LazyDeliverLeistungDialog
            key={deliverLeistungTarget.id}
            orderId={selectedOrderId}
            leistung={deliverLeistungTarget}
            lang={lang}
            unsignedOrder={unsignedOrder}
            onClose={onCloseDeliverLeistung}
            onDelivered={onReload}
          />
        </Suspense>
      ) : null}

      {cancelLeistungTarget ? (
        <Suspense fallback={null}>
          <LazyCancelLeistungDialog
            key={cancelLeistungTarget.id}
            orderId={selectedOrderId}
            leistung={cancelLeistungTarget}
            lang={lang}
            onClose={onCloseCancelLeistung}
            onCancelled={onReload}
            onStale={() => {
              if (selectedOrderId) clearApiCache(`/orders/${selectedOrderId}`);
              onReload();
            }}
          />
        </Suspense>
      ) : null}

      {cancelOrderOpen ? (
        <Suspense fallback={null}>
          <LazyOrderCancellationDialog
            orderId={orderDetail?.id ?? null}
            open
            lang={lang}
            onClose={onCloseCancelOrder}
            onCancelled={() => {
              if (orderDetail) clearApiCache(`/orders/${orderDetail.id}`);
              onReload();
            }}
          />
        </Suspense>
      ) : null}

      {pauseOrderOpen ? (
        <Suspense fallback={null}>
          <LazyOrderPauseDialog
            orderId={orderDetail?.id ?? null}
            open
            lang={lang}
            onClose={onClosePauseOrder}
            onPaused={() => {
              if (orderDetail) clearApiCache(`/orders/${orderDetail.id}`);
              onReload();
            }}
          />
        </Suspense>
      ) : null}
    </>
  );
}

export function OrderPageOverlays({
  selectedOrderId,
  orderDetail,
  detailPatientId,
  estimateLeistungen,
  locale,
  currentUserId,
  patients,
  providers,
  taxonomyNodes,
  providerDoctors,
  agencyServices,
  agencyServicesLoaded,
  requestedAgencyServiceId,
  supportingDocumentOptions,
  activeWorkflowAssignments,
  canManagePartnerCosts,
  readsOnlyOrderPart,
  canViewInvoices,
  canDecideExternalInvoicePayment,
  basketEditable,
  statusSaving,
  externalInvoiceAllocationId,
  providerSettlementTarget,
  providerSettlementAccounts,
  debtManagementSheetOpen,
  plannedCostEditor,
  deliverLeistungTarget,
  cancelLeistungTarget,
  cancelOrderOpen,
  pauseOrderOpen,
  externalInvoiceSheetState,
  serviceGroupWizardOpen,
  workflowCreateOpen,
  createSheetState,
  leistungSheetState,
  signedTermsAsk,
  completeOrderAsk,
  completeOrderOpenTasks,
  completeOrderOpenServices,
  completeOrderBillingWarnings,
  askSignedTermsServiceChoice,
  onCloseExternalInvoiceAllocation,
  onCloseProviderSettlement,
  onCloseDebtManagement,
  onClosePlannedCostEditor,
  onCloseDeliverLeistung,
  onCloseCancelLeistung,
  onCloseCancelOrder,
  onClosePauseOrder,
  onCloseExternalInvoiceSheet,
  onMoveExternalInvoiceToBasket,
  onCloseServiceGroupWizard,
  onCloseWorkflowCreate,
  onCloseCreateOrder,
  onOrderCreated,
  onCloseLeistungSheet,
  onEnsureProviderDoctors,
  onResolveSignedTerms,
  onConfirmCompleteOrder,
  onCancelCompleteOrder,
  onReload,
}: OrderPageOverlaysProps) {
  const { lang } = useLang();

  return (
    <>
      <OrderBillingAndStatusOverlays
        selectedOrderId={selectedOrderId}
        orderDetail={orderDetail}
        locale={locale}
        lang={lang}
        activeWorkflowAssignments={activeWorkflowAssignments}
        externalInvoiceAllocationId={externalInvoiceAllocationId}
        providerSettlementTarget={providerSettlementTarget}
        providerSettlementAccounts={providerSettlementAccounts}
        debtManagementSheetOpen={debtManagementSheetOpen}
        plannedCostEditor={plannedCostEditor}
        deliverLeistungTarget={deliverLeistungTarget}
        cancelLeistungTarget={cancelLeistungTarget}
        cancelOrderOpen={cancelOrderOpen}
        pauseOrderOpen={pauseOrderOpen}
        onCloseExternalInvoiceAllocation={onCloseExternalInvoiceAllocation}
        onCloseProviderSettlement={onCloseProviderSettlement}
        onCloseDebtManagement={onCloseDebtManagement}
        onClosePlannedCostEditor={onClosePlannedCostEditor}
        onCloseDeliverLeistung={onCloseDeliverLeistung}
        onCloseCancelLeistung={onCloseCancelLeistung}
        onCloseCancelOrder={onCloseCancelOrder}
        onClosePauseOrder={onClosePauseOrder}
        onReload={onReload}
      />

      {externalInvoiceSheetState ? (
        <Suspense fallback={null}>
          <LazyOrderExternalInvoiceSheet
            key={externalInvoiceSheetState.visitTarget?.id ?? "blank"}
            open
            orderId={selectedOrderId}
            orderDetail={orderDetail}
            detailPatientId={detailPatientId}
            initialVisitTarget={externalInvoiceSheetState.visitTarget}
            providers={providers}
            taxonomyNodes={taxonomyNodes}
            canDecidePayment={canDecideExternalInvoicePayment}
            basketEditable={basketEditable}
            onClose={onCloseExternalInvoiceSheet}
            onCreated={onReload}
            onMoveToBasket={onMoveExternalInvoiceToBasket}
          />
        </Suspense>
      ) : null}

      {serviceGroupWizardOpen ? (
        <Suspense fallback={null}>
          <LazyOrderServiceGroupWizardSheet
            open
            orderId={selectedOrderId}
            orderDate={orderDetail?.date_from}
            orderCurrency={orderDetail?.currency}
            providers={providers}
            taxonomyNodes={taxonomyNodes}
            providerDoctors={providerDoctors}
            agencyServices={agencyServices}
            onLoadProviderDoctors={onEnsureProviderDoctors}
            onClose={onCloseServiceGroupWizard}
            onCreated={onReload}
          />
        </Suspense>
      ) : null}

      {workflowCreateOpen ? (
        <Suspense fallback={null}>
          <LazyOrderWorkflowCreateSheet
            open
            orderId={selectedOrderId}
            activeWorkflowAssignments={activeWorkflowAssignments}
            currentUserId={currentUserId}
            onClose={onCloseWorkflowCreate}
            onCreated={onReload}
          />
        </Suspense>
      ) : null}

      {createSheetState ? (
        <Suspense fallback={null}>
          <LazyCreateOrderSheet
            key={createSheetState.initialPatientId}
            open
            initialPatientId={createSheetState.initialPatientId}
            requestedAgencyServiceId={requestedAgencyServiceId}
            patients={patients}
            agencyServices={agencyServices}
            agencyServicesLoaded={agencyServicesLoaded}
            onClose={onCloseCreateOrder}
            onCreated={onOrderCreated}
          />
        </Suspense>
      ) : null}

      {leistungSheetState ? (
        <Suspense fallback={null}>
          <LazyCreateLeistungSheet
            key={leistungSheetState.appointmentId ?? "new"}
            open
            orderId={selectedOrderId}
            orderDetail={orderDetail}
            estimateLeistungen={estimateLeistungen}
            initialForm={leistungSheetState.form}
            appointmentId={leistungSheetState.appointmentId}
            providers={providers}
            taxonomyNodes={taxonomyNodes}
            providerDoctors={providerDoctors}
            agencyServices={agencyServices}
            supportingDocumentOptions={supportingDocumentOptions}
            canManagePartnerCosts={canManagePartnerCosts}
            readsOnlyOrderPart={readsOnlyOrderPart}
            canViewInvoices={canViewInvoices}
            askSignedTermsServiceChoice={askSignedTermsServiceChoice}
            onEnsureProviderDoctors={onEnsureProviderDoctors}
            onClose={onCloseLeistungSheet}
            onCreated={onReload}
          />
        </Suspense>
      ) : null}

      {signedTermsAsk ? (
        <SignedTermsConfirmOverlay
          lang={lang}
          signedTermsAsk={signedTermsAsk}
          onResolveSignedTerms={onResolveSignedTerms}
        />
      ) : null}

      {completeOrderAsk ? (
        <CompleteOrderConfirmOverlay
          lang={lang}
          orderNumber={orderDetail?.order_number ?? ""}
          openTasks={completeOrderOpenTasks}
          openServices={completeOrderOpenServices}
          billingWarnings={completeOrderBillingWarnings}
          busy={statusSaving === "completed"}
          onConfirm={onConfirmCompleteOrder}
          onCancel={onCancelCompleteOrder}
        />
      ) : null}
    </>
  );
}
