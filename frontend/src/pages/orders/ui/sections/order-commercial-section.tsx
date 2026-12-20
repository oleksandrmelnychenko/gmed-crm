import { Suspense, lazy, useMemo } from "react";
import type { ApiRequestError } from "@/lib/api";
import type {
  OrderServiceGroup,
  OrderServiceGroupLinePreview,
} from "@/lib/api/clinical";
import { useLang } from "@/lib/i18n";
import type { AgencyServiceItem } from "@/pages/contracts/model/types";
import { openDetachedDocument } from "@/pages/documents/ui/floating-viewer/detached-document-store";
import {
  createOrderPageLabels,
  type ExternalInvoiceMetrics,
} from "../../model/orders-page-helpers";
import type {
  ExternalInvoicePaidBy,
  ExternalInvoiceStatus,
  Leistung,
  OrderDetail,
  OrderEconomics,
} from "../../model/types";
import type { OrderCommercialSubTab } from "../../sections";
import type { CancelLeistungTarget } from "../cancel-leistung-dialog";
import type { DeliverLeistungTarget } from "../deliver-leistung-dialog";
import type { BasketOutlayDraft } from "../order-basket-panel";
import { OrderCommercialSubNav } from "../order-commercial-subnav";
import { OrderSectionLoadingFallback } from "../shared/orders-primitives";
import type { PlannedCostEditorTarget } from "../sheets/order-planned-cost-sheet";

const LazyOrderBasketPanel = lazy(async () => {
  const mod = await import("../order-basket-panel");
  return { default: mod.OrderBasketPanel };
});

const LazyOrderCommercialServicesSection = lazy(async () => {
  const mod = await import("./order-commercial-services-section");
  return { default: mod.OrderCommercialServicesSection };
});

const LazyOrderCommercialInvoicesSection = lazy(async () => {
  const mod = await import("./order-commercial-invoices-section");
  return { default: mod.OrderCommercialInvoicesSection };
});

const LazyOrderSupplierInvoicesPanel = lazy(async () => {
  const mod = await import("../order-supplier-invoices-panel");
  return { default: mod.OrderSupplierInvoicesPanel };
});

export type OrderCommercialSectionProps = {
  orderDetail: OrderDetail;
  activeCommercialSubTab: OrderCommercialSubTab;
  estimateLeistungen: Leistung[];
  leistungMetrics: {
    total: number;
    gross: number;
    net: number;
    awaitingApproval: number;
    approved: number;
  };
  externalInvoiceMetrics: ExternalInvoiceMetrics;
  orderEconomics: OrderEconomics | null;
  orderEconomicsLoading: boolean;
  orderEconomicsError: string | null;
  agencyServices: AgencyServiceItem[];
  orderServiceGroups: OrderServiceGroup[];
  serviceGroupPreviews: Record<string, OrderServiceGroupLinePreview>;
  serviceGroupsLoading: boolean;
  serviceGroupsError: string | null;
  generatingServiceGroupId: string | null;
  approvingLeistungId: string | null;
  externalInvoiceUpdatingId: string | null;
  reloadNonce: number;
  currentUserId: string | null;
  detailPatientId: string | null;
  detailRequiresPatient: boolean;
  detailDocumentsHref: string;
  detailInvoicesHref: string;
  basketEditable: boolean;
  basketBillable: boolean;
  basketBillingView: boolean;
  basketCanRecordPayment: boolean;
  basketOutlayDraft: BasketOutlayDraft | null;
  canCreateQuote: boolean;
  canCreateInvoice: boolean;
  canAddLeistung: boolean;
  canApproveLeistung: boolean;
  canManagePartnerCosts: boolean;
  canCancelLeistungPermission: boolean;
  canManageOrderGroupAndAmendments: boolean;
  canManageExternalInvoices: boolean;
  canDecideExternalInvoicePayment: boolean;
  readsOnlyOrderPart: boolean;
  orderStepsLocked: boolean;
  orderPaused: boolean;
  orderPausedTitle: string;
  askSignedTermsChange: (refusal: ApiRequestError) => Promise<boolean>;
  onSelectSubTab: (sub: OrderCommercialSubTab) => void;
  onNavigate: (href: string) => void;
  onReload: () => void;
  onBumpReloadNonce: () => void;
  onClearBasketOutlayDraft: () => void;
  onOpenAddLeistung: () => void;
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
  onOpenCreateExternalInvoice: () => void;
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

export function OrderCommercialSection({
  orderDetail,
  activeCommercialSubTab,
  estimateLeistungen,
  leistungMetrics,
  externalInvoiceMetrics,
  orderEconomics,
  orderEconomicsLoading,
  orderEconomicsError,
  agencyServices,
  orderServiceGroups,
  serviceGroupPreviews,
  serviceGroupsLoading,
  serviceGroupsError,
  generatingServiceGroupId,
  approvingLeistungId,
  externalInvoiceUpdatingId,
  reloadNonce,
  currentUserId,
  detailPatientId,
  detailRequiresPatient,
  detailDocumentsHref,
  detailInvoicesHref,
  basketEditable,
  basketBillable,
  basketBillingView,
  basketCanRecordPayment,
  basketOutlayDraft,
  canCreateQuote,
  canCreateInvoice,
  canAddLeistung,
  canApproveLeistung,
  canManagePartnerCosts,
  canCancelLeistungPermission,
  canManageOrderGroupAndAmendments,
  canManageExternalInvoices,
  canDecideExternalInvoicePayment,
  readsOnlyOrderPart,
  orderStepsLocked,
  orderPaused,
  orderPausedTitle,
  askSignedTermsChange,
  onSelectSubTab,
  onNavigate,
  onReload,
  onBumpReloadNonce,
  onClearBasketOutlayDraft,
  onOpenAddLeistung,
  onOpenServiceGroupWizard,
  onDeliverLeistung,
  onEditServiceDate,
  onApproveLeistung,
  onOpenPlannedCostEditor,
  onOpenCancelLeistung,
  onGenerateServiceGroupLines,
  onOpenCreateExternalInvoice,
  onExternalInvoiceServiceChange,
  onOpenExternalInvoiceAllocation,
  onMarkExternalInvoiceDelivered,
  onUpdateExternalInvoiceStatus,
  onPayViaCompanyBalance,
}: OrderCommercialSectionProps) {
  const { t, lang } = useLang();
  const labels = useMemo(() => createOrderPageLabels(lang, t), [lang, t]);
  const {
    externalInvoiceStatusLabel,
    normalizeLeistungDescription,
    formatMoney,
    formatDateLabel,
    formatDateTimeLabel,
    formatDateOnlyLabel,
  } = labels;

  return (
    <>
      <OrderCommercialSubNav
        activeSubTab={activeCommercialSubTab}
        servicesCount={leistungMetrics.total}
        externalInvoicesCount={externalInvoiceMetrics.total}
        lang={lang}
        onSelect={onSelectSubTab}
      />

      {activeCommercialSubTab === "basket" ? (
        <Suspense fallback={<OrderSectionLoadingFallback label={t.common_loading} />}>
          <LazyOrderBasketPanel
            orderId={orderDetail.id}
            patientId={detailPatientId || null}
            currency={orderDetail.currency || "EUR"}
            lang={lang}
            currentUserId={currentUserId}
            canEdit={basketEditable}
            canBill={basketBillable}
            billingView={basketBillingView}
            reloadNonce={reloadNonce}
            onChanged={onBumpReloadNonce}
            outlayDraft={basketOutlayDraft}
            onOutlayDraftUsed={onClearBasketOutlayDraft}
            onBillConciergeReceipt={canManageExternalInvoices ? onOpenExternalInvoiceAllocation : undefined}
            canRecordPayment={basketCanRecordPayment}
          />
        </Suspense>
      ) : null}

      {activeCommercialSubTab === "services" ? (
        <Suspense fallback={<OrderSectionLoadingFallback label={t.common_loading} />}>
          <LazyOrderCommercialServicesSection
            orderDetail={orderDetail}
            estimateLeistungen={estimateLeistungen}
            leistungMetrics={leistungMetrics}
            agencyServices={agencyServices}
            orderServiceGroups={orderServiceGroups}
            serviceGroupPreviews={serviceGroupPreviews}
            serviceGroupsLoading={serviceGroupsLoading}
            serviceGroupsError={serviceGroupsError}
            generatingServiceGroupId={generatingServiceGroupId}
            approvingLeistungId={approvingLeistungId}
            reloadNonce={reloadNonce}
            currentUserId={currentUserId}
            canCreateQuote={canCreateQuote}
            canAddLeistung={canAddLeistung}
            canApproveLeistung={canApproveLeistung}
            canManagePartnerCosts={canManagePartnerCosts}
            canCancelLeistungPermission={canCancelLeistungPermission}
            canManageOrderGroupAndAmendments={canManageOrderGroupAndAmendments}
            readsOnlyOrderPart={readsOnlyOrderPart}
            orderStepsLocked={orderStepsLocked}
            orderPaused={orderPaused}
            orderPausedTitle={orderPausedTitle}
            detailDocumentsHref={detailDocumentsHref}
            askSignedTermsChange={askSignedTermsChange}
            onNavigate={onNavigate}
            onReload={onReload}
            onBumpReloadNonce={onBumpReloadNonce}
            onOpenAddLeistung={onOpenAddLeistung}
            onOpenServiceGroupWizard={onOpenServiceGroupWizard}
            onDeliverLeistung={onDeliverLeistung}
            onEditServiceDate={onEditServiceDate}
            onApproveLeistung={onApproveLeistung}
            onOpenPlannedCostEditor={onOpenPlannedCostEditor}
            onOpenCancelLeistung={onOpenCancelLeistung}
            onGenerateServiceGroupLines={onGenerateServiceGroupLines}
          />
        </Suspense>
      ) : null}

      {activeCommercialSubTab === "invoices" ? (
        <Suspense fallback={<OrderSectionLoadingFallback label={t.common_loading} />}>
          <LazyOrderCommercialInvoicesSection
            orderDetail={orderDetail}
            orderEconomics={orderEconomics}
            orderEconomicsLoading={orderEconomicsLoading}
            orderEconomicsError={orderEconomicsError}
            detailPatientId={detailPatientId}
            detailInvoicesHref={detailInvoicesHref}
            reloadNonce={reloadNonce}
            canCreateInvoice={canCreateInvoice}
            orderStepsLocked={orderStepsLocked}
            onReload={onReload}
          />
        </Suspense>
      ) : null}

      {activeCommercialSubTab === "supplier-invoices" ? (
        <Suspense fallback={<OrderSectionLoadingFallback label={t.common_loading} />}>
          <LazyOrderSupplierInvoicesPanel
            orderId={orderDetail.id}
            currency={orderDetail.currency || "EUR"}
            invoices={orderDetail.external_invoices ?? []}
            leistungen={orderDetail.leistungen}
            metrics={externalInvoiceMetrics}
            lang={lang}
            canManage={canManageExternalInvoices}
            canDecidePayment={canDecideExternalInvoicePayment}
            detailRequiresPatient={detailRequiresPatient}
            updatingId={externalInvoiceUpdatingId}
            labels={{
              sectionTitle: t.orders_external_invoices_title,
              createTitle: t.orders_external_invoice_create_title,
              emptyTitle: t.orders_external_invoices_empty_title,
              emptyDescription: t.orders_external_invoices_empty_description,
              openLinkedDocument: t.orders_open_linked_document,
              providerFallback: t.common_provider,
              net: t.orders_external_invoice_net,
              vat: t.orders_external_invoice_vat,
              invoiceDate: t.orders_external_invoice_date,
              dueDate: t.orders_external_invoice_due_date,
              received: t.orders_external_invoice_received,
              paid: t.orders_external_invoice_paid,
              markApproved: t.orders_external_invoice_mark_approved,
              cancel: t.orders_external_invoice_cancel,
            }}
            externalInvoiceStatusLabel={externalInvoiceStatusLabel}
            normalizeLeistungDescription={normalizeLeistungDescription}
            formatMoney={formatMoney}
            formatDateLabel={formatDateLabel}
            formatDateTimeLabel={formatDateTimeLabel}
            formatDateOnlyLabel={formatDateOnlyLabel}
            onCreateClick={onOpenCreateExternalInvoice}
            onOpenDocument={(documentId) => {
              const inv = (orderDetail.external_invoices ?? []).find(
                (item) => item.source_document_id === documentId,
              );
              openDetachedDocument({
                documentId,
                title:
                  inv?.external_invoice_number || t.orders_open_linked_document,
              });
            }}
            onServiceChange={onExternalInvoiceServiceChange}
            onOpenAllocation={onOpenExternalInvoiceAllocation}
            onMarkDelivered={onMarkExternalInvoiceDelivered}
            onUpdateStatus={onUpdateExternalInvoiceStatus}
            onPayViaCompanyBalance={onPayViaCompanyBalance}
          />
        </Suspense>
      ) : null}
    </>
  );
}
