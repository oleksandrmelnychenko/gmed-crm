import { SectionHeading } from "@/components/ui/section-heading";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  ORDER_LOADED_EVENT,
  ORDER_NAV_REQUEST_EVENT,
  OrderWorkspaceNav,
} from "@/components/order-workspace-nav";
import { StaffLink } from "@/components/staff-link";
import { OrderBudgetIndicator } from "@/components/order-budget/order-budget-indicator";
import { serviceLineDeltaGross } from "@/components/order-budget/order-budget";
import { taxProfileLabel } from "@/lib/tax-profile-label";
import { knownRoleLabel } from "@/lib/role-labels";
import { moneyLineDiscount, parseDiscountPercent, parseMoneyInput } from "@/lib/money";
import { DocumentSignatureAction } from "@/pages/documents/ui/document-signature-action";
import { openDetachedDocument } from "@/pages/documents/ui/floating-viewer/detached-document-store";
import { fetchCompanyFinancialAccounts } from "@/pages/company-finance/data";
import { ProviderSettlementDialog } from "@/pages/company-finance/provider-settlement-dialog";
import type {
  CompanyFinancialAccount,
  CompanyProviderLiability,
} from "@/pages/company-finance/types";
import {
  startTransition,
  useCallback,
  useDeferredValue,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
  type FormEvent,
  type ReactNode,
  type SetStateAction,
} from "react";
import { useParams, useSearchParams } from "react-router-dom";
import {
  ArrowUpRight,
  Ban,
  BriefcaseMedical,
  CalendarClock,
  CalendarRange,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  CirclePlus,
  CircleSlash,
  ClipboardList,
  ClipboardPlus,
  Coins,
  FileText,
  FolderOpen,
  HandCoins,
  History,
  ListChecks,
  ListOrdered,
  ListPlus,
  ListTodo,
  LoaderCircle,
  NotebookPen,
  NotebookText,
  Paperclip,
  Plus,
  ReceiptText,
  RefreshCw,
  RotateCcw,
  Route,
  Search,
  ShieldAlert,
  SlidersHorizontal,
  Split,
  Stethoscope,
  UserRound,
  UserRoundCheck,
  UsersRound,
  Wallet,
  WalletCards,
  X,
  type LucideIcon,
  Pencil,
  Info,
} from "lucide-react";
import { StatusChip } from "@/components/ui/status-chip";

import { Badge } from "@/components/ui/badge";
import {
  AdminSheetScaffold,
  AdminInlineMetric,
  SheetFormFooter,
} from "@/components/admin-page-patterns";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { Button, buttonVariants } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { ToolbarField } from "@/components/data-table/toolbar-field";
import {
  Sheet,
  SheetContent,
} from "@/components/ui/sheet";
import {
  Banner,
  Field,
  PageHeader,
  Section as FormSection,
  StatusBadge,
  checkboxClass,
  inputClass as shellInputClassName,
  selectClass as shellSelectClassName,
  textareaClass as shellTextareaClass,
  tokens,
} from "@/components/ui-shell";
import { ApiRequestError, apiFetch, clearApiCache } from "@/lib/api";
import { toast } from "@/components/ui/toast";
import {
  discardInvoiceImportSource,
  parseInvoiceFile,
  uploadInvoiceSource,
} from "@/pages/invoices/data/invoice-import-api";
import {
  invoiceSourceCanSave,
  isInvoiceXml,
  type InvoiceImportPreview,
} from "@/pages/invoices/model/import-model";
import { localizeTaskTitle } from "@/lib/task-labels";
import { appDateKey, berlinLocalInputToIso, formatAppDate } from "@/lib/app-time-zone";
import { hasFormChanges } from "@/lib/form-changes";
import {
  agencyCatalogItemDescription,
  agencyCatalogItemName,
  agencyServiceLineDescription,
  agencyServiceLineDisplayName,
  agencyServiceNameLabel,
  agencyServiceStoredName,
  agencyServiceUnitLabel,
} from "@/lib/agency-service-labels";
import { useAuth } from "@/lib/auth";
import { hasCapability } from "@/lib/permissions";
import { OrderTerminationBanner } from "@/pages/invoices/termination-settlement/ui";
import { localizeInvoiceError } from "@/pages/invoices/model/invoice-errors";
import { transitLineRebilledWarning } from "@/pages/patients/ui/sections/patient-billing-double-billing";
import { useOrderRebilledReceipts } from "@/pages/patients/ui/sections/use-order-rebilled-receipts";
import { ReadOnlyScope } from "@/components/read-only-scope";
import {
  formatEnumLabel,
  formatEnumLabelFromKeys,
  formatUnknownValue,
  formatUiText,
  type TranslationKey,
  type UiTextValues,
  useLang,
} from "@/lib/i18n";
import { formatCount } from "@/lib/i18n/plural";
import { localizeDocumentCode } from "@/lib/required-document-labels";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { cn } from "@/lib/utils";
import { localizeWorkflowItemText } from "@/lib/workflow-labels";
import { localizeOrderNeedLabel, summarizeOrderNeeds } from "./model/order-needs";
import {
  createOrderServiceGroup,
  fetchOrderServiceGroup,
  fetchOrderServiceGroupLinePreview,
  fetchOrderServiceGroups,
  generateServiceGroupLines,
  type CreateOrderServiceGroupInput,
  type OrderServiceGroup,
  type OrderServiceGroupLinePreview,
} from "@/lib/api/clinical";
import {
  orderPhaseTone,
  orderStatusTone,
  priorityBadgeClass,
  recheckBadgeClass,
  statusClassName,
} from "./appearance/status-appearance";
import {
  DEFAULT_ORDER_SECTION,
  type OrderPlanningStep,
  type OrderSectionKey,
  normalizeOrderSectionKey,
  resolveOrderCommercialSubTab,
  resolveOrderFollowupSubTab,
  resolveOrderPlanningStep,
} from "./sections";
import {
  isOrderReadinessGateApplicable,
  isOverageDeclineBlockingReason,
  isPendingOverageBlockingReason,
  orderBlockingReasonAnchor,
  orderBlockingReasonPlanningStep,
  orderBlockingReasonSection,
  orderBlockingReasonSubTab,
  withStandingBlockingReasons,
  READINESS_GATES_ANCHOR_ID,
  SIGNATURE_RESET_REASON,
  resolveOrderBlockingReason,
} from "./model/blocking-reasons";
import { isOutdatedCurrentVersion } from "@/pages/documents/model/outdated-document-version";
import {
  isCreateOrderPatientChange,
  resolveCreateOrderSubmitBlock,
} from "./model/create-order-gate";
import { mergeOrderDraft } from "./model/order-draft";
import {
  orderPrepaymentError,
  orderPrepaymentErrorMessage,
  orderPrepaymentPayload,
} from "./model/order-prepayment";
import { OrderPlanningContext } from "./ui/order-planning-context";
import { OrderPeriodCard, orderPeriodError } from "./ui/order-period-card";
import { OrderPrepaymentCard } from "./ui/order-prepayment-card";
import { OrderPrepaymentFields } from "./ui/order-prepayment-fields";
import {
  editPartnerCostAmounts,
  partnerCostAmountsError,
  partnerCostAmountsForSubmit,
  partnerCostAmountsFrom,
  type PartnerCostAmounts,
} from "./model/partner-cost-amounts";
import { parseOrderStatusBlocker, resolveOrderNextStep } from "./model/order-next-step";
import { billedOutsideOrderTotalGross, orderNotYetBilledGross } from "./model/order-prepayment";
import { orderInvoiceStripFigures } from "./model/order-invoice-strip";
import { orderDraftTarget, orderLoadErrorKey, type OrderDraftTarget } from "./model/order-load-error";
import { LeadConfirmDialog } from "@/pages/leads/ui/lead-confirm-dialog";
import {
  clientSignatureNote,
  keepsSignatureOnServiceAdd,
  signedTermsBudgetBufferNote,
  signedTermsChangeConfirmText,
  withSignedTermsChoice,
  withSignedTermsConfirmation,
  type SignedTermsChoice,
} from "./model/client-signature";
import { OrderResignAction } from "./ui/order-resign-action";
import { OrderKeyValueCard, OrderKeyValueRow } from "./ui/order-key-value-card";
import { OrderCommandHeader } from "./ui/order-command-header";
import { ORDER_NEXT_STEPS_ANCHOR_ID, OrderNextStepsCard } from "./ui/order-next-steps-card";
import { OrderReadinessGatesCard } from "./ui/order-readiness-gates-card";
import { skipPassiveOrderRefresh } from "./model/order-realtime";
import { billingSourceLabel } from "./model/billing-source";
import {
  leistungUnitPriceProblem,
  leistungVatRateProblem,
  localizeLeistungServerError,
} from "./model/leistung-form-errors";
import { orderServiceDescriptionText, priceVersionDisplayName } from "./model/order-service-presentation";
import {
  canCancelLeistung,
  leistungCancellationNote,
} from "./model/leistung-cancellation";
import {
  approveOrderLeistung,
  completeWorkflowChecklistItem,
  markWorkflowChecklistItemNotRequired,
  reopenWorkflowChecklistItem,
  createOrder,
  createOrderLeistung,
  updateOrderLeistungTerms,
  createWorkflowChecklistItem,
  fetchBillingWorkflowOwners,
  fetchOrderDebtQueue,
  fetchOrderDirectory,
  fetchOrderEconomics,
  fetchOrderWorkspace,
  fetchOrders,
  fetchPatientOrderRecheck,
  fetchProviderDoctors,
  markExternalInvoicePaidByPatient,
  updateExternalInvoice,
  updateOrderDebtManagement,
  updateOrderExecutionFlow,
  updateOrderFollowupFlow,
  updateOrderPhase,
  updateOrderStatus,
  fetchOrderOpenTaskTitles,
  fetchOrderOpenConciergeServices,
  updateOrderPlanningPreparation,
  updateOrderProcessGates,
  updateOrderLeistungPlannedCost,
} from "./data/order-api";
import type { ProviderTaxonomyNode } from "@/pages/providers/model/types";
import { ProviderSelectWithTaxonomyFilter } from "@/pages/providers/ui/provider-select-with-taxonomy-filter";
import { doctorSpecialtyLabel } from "@/pages/providers/model/specialization-labels";
import { fetchAgencyServices } from "@/pages/contracts/data/contracts-api";
import type { AgencyServiceItem } from "@/pages/contracts/model/types";
import {
  listAgencyServicePriceChoices,
  resolveAgencyServicePrice,
} from "@/pages/contracts/model/contracts-model";
import {
  DEFAULT_FILTERS,
  ORDER_PHASES,
  ORDER_STATUSES,
  blankCreateOrderForm,
  blankExternalInvoiceForm,
  blankLeistungForm,
  orderServiceTariff,
  withCostPassthrough,
  withTaxProfile,
  type PositionTaxProfile,
  blankOrderExecutionForm,
  blankOrderFollowupForm,
  blankOrderPlanningForm,
  blankOrderProcessGateForm,
  blankWorkflowChecklistForm,
  formatCurrency,
  formatOptionalCurrency,
  formatDate,
  formatDateOnly,
  formatDateTime,
  formatNumber,
  estimateServices,
  externalInvoiceCreateStatuses,
  inputDateTimeToApiValue,
  isPartialOrderRead,
  nextPhase,
  numberFromUnknown,
  optString,
  orderExecutionToForm,
  orderFollowupToForm,
  orderPermissions,
  canCompleteOrderChecklistItem,
  workflowChecklistErrorText,
  orderPlanningToForm,
  orderProcessGatesToForm,
  patientLabel,
  leistungLineAmounts,
  leistungVatLabel,
  summarizeLeistungMetrics,
  sumDeliveredLeistungGross,
  supplierInvoiceServiceOptions,
  supplierInvoiceServiceRequired,
  supplierInvoiceServiceRequiredText,
  useOrderLabels,
} from "./model/order-model";
import { orderPeriodPastWarning } from "./model/order-date-warnings";
import type {
  CreateOrderFormState,
  DoctorOption,
  ExternalInvoiceFormState,
  ExternalInvoicePaidBy,
  ExternalInvoiceStatus,
  LeistungBillingStatus,
  LeistungFormState,
  OrderDebtQueueItem,
  OrderDetail,
  OrderEconomics,
  OrderExecutionFormState,
  OrderFollowupFormState,
  OrderPlanningFormState,
  OrderProcessGateFormState,
  OrdersFilters,
  OrderSummary,
  PatientAssignmentOption,
  PatientOption,
  PatientOrderRecheck,
  ProviderOption,
  OrderStatus,
  SupportingDocumentOption,
  WorkflowChecklistItem,
  WorkflowChecklistFormState,
  WorkflowChecklistResponse,
} from "./model/types";
import { OrderAmendmentsPanel } from "./ui/order-amendments-panel";
import { OrderConciergeSales } from "./ui/order-concierge-sales";
import {
  OrderCommercialSubNav,
  OrderPatientInvoicesPanel,
  OrderQuotesEmbeddedPanel,
} from "./ui/order-commercial-panels";
import { OrderBasketPanel, type BasketOutlayDraft } from "./ui/order-basket-panel";
import { OrderFullEconomicsCard } from "./ui/order-full-economics-card";
import { OrderFollowupSubNav } from "./ui/order-followup-subnav";
import { OrderExistingPatientDocuments } from "./ui/order-existing-patient-documents";
import { OrderGroupPanel } from "./ui/order-group-panel";
import { OrderLineTermsEditor } from "./ui/order-line-terms-editor";
import { usePositionTaxProfiles } from "./data/use-position-tax-profiles";
import { OrderSubscriptionCard } from "./ui/order-subscription-card";
import { ScopedOrderDetail } from "./ui/scoped-order-detail";
import { OrderPlanningWorkspace } from "./ui/order-planning-workspace";
import { OrderExecutionWorkspace } from "./ui/order-execution-workspace";
import type { VisitClinicInvoiceTarget } from "./ui/order-after-visits";
import {
  OrderExternalInvoiceUpload,
  applyRecognizedInvoiceToOrderForm,
  buildOrderExternalInvoiceUploadFields,
  matchProviderBySupplierName,
  resolveExternalInvoiceSupplierName,
  validateOrderInvoiceFile,
} from "./ui/order-external-invoice-upload";
import { OrderWorkCenterTasks } from "./ui/order-work-center-tasks";
import { ExternalInvoiceAllocationSheet } from "./ui/external-invoice-allocation-sheet";
import { OrderSupplierInvoicesPanel } from "./ui/order-supplier-invoices-panel";
import {
  CancelLeistungDialog,
  type CancelLeistungTarget,
} from "./ui/cancel-leistung-dialog";
import {
  DeliverLeistungDialog,
  type DeliverLeistungTarget,
} from "./ui/deliver-leistung-dialog";
import { canSplitLeistungDelivery } from "./model/deliver-leistung";
import {
  OrderCancellationBanner,
  OrderCancellationDialog,
} from "./ui/order-cancellation";
import { OrderPauseDialog } from "./ui/order-pause-dialog";
import {
  normalizeOrderCancellationSettlement,
  orderCancellationReasonLabel,
} from "./model/order-cancellation";
import { mergedOrderHistory } from "./model/order-status-history";
import { debtRecheckCopy } from "./model/debt-recheck";
import { OrderFollowupMilestones } from "./ui/order-followup-milestones";
import { readableServiceLineNotes } from "./model/service-line-notes";
import {
  OrderServiceGroupPanel,
  OrderServiceGroupWizard,
} from "./ui/order-service-group-panel";

const ORDER_REALTIME_EVENTS = [
  "realtime.connected",
  "realtime.resync_required",
  "order.created",
  "order.updated",
  "order.phase_changed",
  "order.status_changed",
  "order.process_gates_updated",
  "order.payment_status_changed",
  "order.debt_management_updated",
  "order.planning_preparation_updated",
  "order.execution_flow_updated",
  "order.followup_flow_updated",
  "order.external_invoice_created",
  "order.external_invoice_updated",
  "order.external_invoice_overdue",
  "order.external_invoice_allocation_created",
  "order.external_invoice_allocation_reversed",
  "order.leistung_added",
  "order.leistung_delivered",
  "order.leistung_planned_cost_updated",
  "order.leistung_approved",
  "order.leistung_cancelled",
  "appointment.created",
  "appointment.updated",
  "appointment.status_changed",
  "appointment.deleted",
  "appointment.portal_released",
  "document.created",
  "document.updated",
  "document.signed",
  "quote.created",
  "quote.updated",
  "quote.status_changed",
  "concierge_service.created",
  "concierge_service.updated",
  "service_package.updated",
  "reminder.created",
  "reminder.completed",
  "invoice.created",
  "invoice.status_changed",
  "invoice.prepayment_applied",
  "invoice.prepayment_released",
  "task.created",
  "task.status_changed",
  "concierge_operational_item.created",
  "concierge_operational_item.updated",
  "concierge_operational_item.deleted",
  "concierge_operational_item.archived",
  "concierge_operational_item.restored",
  "workflow_checklist_item.created",
  "workflow_checklist_item.completed",
  "workflow_checklist_item.updated",
] as const;

type SectionCardProps = {
  icon?: LucideIcon;
  title: string;
  action?: ReactNode;
  children: ReactNode;
  className?: string;
};

/** A tax profile in a select: the UI name of a system profile (it names its
 * rate), a profile staff created with its rate (QA3). */
function taxProfileOptionLabel(profile: PositionTaxProfile, lang: string) {
  const label = taxProfileLabel(profile, lang);
  return label === profile.name ? `${profile.name} · ${String(Number(profile.vat_rate))} %` : label;
}

type EmptyStateProps = {
  title: string;
  description?: string;
  action?: ReactNode;
};

const inputClassName = shellInputClassName;
const selectClassName = shellSelectClassName;
const textareaClassName = shellTextareaClass;
const ORDER_DEFAULT_FROZEN_COLUMNS = ["order_number", "patient"];
const ORDER_MAX_FROZEN_COLUMNS = 3;
const ORDER_PAGE_SIZE = 50;
const ORDER_TASK_STATUS_LABEL_KEYS = {
  open: "orders_task_status_open",
  in_progress: "orders_task_status_in_progress",
  on_hold: "orders_task_status_on_hold",
  review: "orders_task_status_review",
  completed: "orders_task_status_completed",
  done: "orders_task_status_completed",
  cancelled: "orders_task_status_cancelled",
} satisfies Partial<Record<string, TranslationKey>>;

/** The main step of a service line («Отметить как оказанную», «Одобрить»): green. */
const LEISTUNG_PRIMARY_ACTION_CLASS =
  "h-7 rounded-md bg-emerald-600 px-2.5 text-xs text-white hover:bg-emerald-700 dark:bg-emerald-600 dark:hover:bg-emerald-500";

function SectionCard({
  icon,
  title,
  action,
  children,
  className,
}: SectionCardProps) {
  return (
    <section
      className={cn(
        "@container min-w-0 overflow-hidden rounded-lg border border-border/70 bg-card",
        className,
      )}
    >
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/60 bg-card px-3 py-2">
        {/* A basis, so the actions wrap below a narrow title instead of squeezing it to a letter per line (QA T8-06). */}
        <div className="min-w-0 flex-[1_1_12rem]">
          <h2 className={tokens.text.sectionTitle}><SectionHeading icon={icon}>{title}</SectionHeading></h2>
        </div>
        {action ? <div className="flex max-w-full flex-wrap gap-2">{action}</div> : null}
      </div>
      <div className="min-w-0 p-3">{children}</div>
    </section>
  );
}

function OrderSheetSection({
  icon,
  title,
  children,
}: {
  icon?: LucideIcon;
  title: ReactNode;
  children: ReactNode;
}) {
  return (
    <section className="rounded-lg border border-border/70 bg-card p-6">
      <h2 className={tokens.text.sectionTitle}><SectionHeading icon={icon}>{title}</SectionHeading></h2>
      <div className="mt-5 space-y-4">{children}</div>
    </section>
  );
}

/** One fact of an order line: a label over its value in an even grid, no boxes. */
function LineFact({ label, value }: { label: string; value: ReactNode }) {
  return (
    <div className="min-w-0">
      <div className="break-words text-[11px] leading-4 text-muted-foreground">{label}</div>
      <div className="mt-0.5 min-w-0 break-words text-xs font-medium leading-snug text-foreground">
        {value}
      </div>
    </div>
  );
}

function OrderFinancialMetric({
  label,
  value,
  emphasis = false,
}: {
  label: string;
  value: ReactNode;
  emphasis?: boolean;
}) {
  return (
    <div
      className={cn(
        "flex min-w-0 flex-col justify-between gap-1 rounded-lg border px-3 py-2",
        emphasis
          ? "border-border bg-muted/50"
          : "border-border/70 bg-card",
      )}
    >
      <dt className="text-xs font-medium leading-5 text-muted-foreground">{label}</dt>
      <dd
        className={cn(
          "min-w-0 font-mono text-base font-semibold leading-5 tabular-nums",
          "text-foreground",
        )}
      >
        {value}
      </dd>
    </div>
  );
}

function leistungBillingStatusClass(status: LeistungBillingStatus) {
  switch (status) {
    case "paid":
      return "border-emerald-200 bg-emerald-50 text-emerald-700";
    case "partially_paid":
      return "border-sky-200 bg-sky-50 text-sky-700";
    case "awaiting_payment":
      return "border-amber-200 bg-amber-50 text-amber-700";
    case "partially_invoiced":
      return "border-violet-200 bg-violet-50 text-violet-700";
    case "not_invoiced":
    case "not_billable":
      return "border-slate-200 bg-slate-50 text-slate-600";
    case "credited":
      return "border-rose-200 bg-rose-50 text-rose-700";
  }
}

function EmptyState({ title, description, action }: EmptyStateProps) {
  return (
    <div className={cn("flex flex-wrap items-center gap-3 rounded-lg p-3", tokens.surface.dashed)}>
      <ClipboardList className="size-5 shrink-0 text-muted-foreground" aria-hidden />
      <div className="min-w-0 flex-1 basis-48">
        <h3 className="text-[13px] font-semibold leading-5 text-foreground">{title}</h3>
        {description ? <p className="mt-0.5 text-[13px] leading-5 text-muted-foreground">{description}</p> : null}
      </div>
      {action}
    </div>
  );
}

function providerTaxonomyLabel(
  item: {
    provider_taxonomy_node_code?: string | null;
    provider_taxonomy_node_name_de?: string | null;
    provider_taxonomy_node_name_ru?: string | null;
  },
  lang: string,
) {
  if (lang === "ru") {
    return (
      item.provider_taxonomy_node_name_ru ||
      item.provider_taxonomy_node_name_de ||
      item.provider_taxonomy_node_code ||
      ""
    );
  }
  return (
    item.provider_taxonomy_node_name_de ||
    item.provider_taxonomy_node_name_ru ||
    item.provider_taxonomy_node_code ||
    ""
  );
}

type OrdersPageState = {
  filters: OrdersFilters;
  orders: OrderSummary[];
  loading: boolean;
  listError: string | null;
  reloadNonce: number;
  patients: PatientOption[];
  providers: ProviderOption[];
  taxonomyNodes: ProviderTaxonomyNode[];
  providerDoctors: Record<string, DoctorOption[]>;
  orderDocuments: SupportingDocumentOption[];
  selectedOrderId: string | null;
  orderDetail: OrderDetail | null;
  orderServiceGroups: OrderServiceGroup[];
  serviceGroupPreviews: Record<string, OrderServiceGroupLinePreview>;
  serviceGroupsLoading: boolean;
  serviceGroupsError: string | null;
  serviceGroupWizardError: string | null;
  serviceGroupWizardOpen: boolean;
  serviceGroupCreating: boolean;
  generatingServiceGroupId: string | null;
  workflowChecklist: WorkflowChecklistResponse | null;
  workflowAssignments: PatientAssignmentOption[];
  detailLoading: boolean;
  detailError: string | null;
  phaseSaving: boolean;
  phaseError: string | null;
  approvingLeistungId: string | null;
  workflowBusy: boolean;
  workflowCreateOpen: boolean;
  workflowForm: WorkflowChecklistFormState;
  processGateBusy: boolean;
  processGateError: string | null;
  processGateForm: OrderProcessGateFormState;
  debtQueue: OrderDebtQueueItem[];
  debtQueueLoading: boolean;
  debtQueueError: string | null;
  planningBusy: boolean;
  planningError: string | null;
  planningForm: OrderPlanningFormState;
  executionBusy: boolean;
  executionError: string | null;
  executionForm: OrderExecutionFormState;
  followupBusy: boolean;
  followupError: string | null;
  followupForm: OrderFollowupFormState;
  createOpen: boolean;
  createForm: CreateOrderFormState;
  createSaving: boolean;
  createError: string | null;
  createRecheck: PatientOrderRecheck | null;
  createRecheckLoading: boolean;
  createRecheckError: string | null;
  leistungOpen: boolean;
  leistungForm: LeistungFormState;
  leistungSaving: boolean;
  leistungError: string | null;
  externalInvoiceOpen: boolean;
  externalInvoiceForm: ExternalInvoiceFormState;
  externalInvoiceSaving: boolean;
  externalInvoiceError: string | null;
  externalInvoiceUpdatingId: string | null;
};

type OrdersPagePatch =
  | Partial<OrdersPageState>
  | ((current: OrdersPageState) => Partial<OrdersPageState>);

function ordersPageReducer(
  current: OrdersPageState,
  patch: OrdersPagePatch,
): OrdersPageState {
  return {
    ...current,
    ...(typeof patch === "function" ? patch(current) : patch),
  };
}

function resolveOrdersPageStateAction<T>(
  action: SetStateAction<T>,
  current: T,
): T {
  return typeof action === "function"
    ? (action as (value: T) => T)(current)
    : action;
}

function createOrdersPageFieldPatch<K extends keyof OrdersPageState>(
  field: K,
  nextValue: SetStateAction<OrdersPageState[K]>,
): OrdersPagePatch {
  return (current) => ({
    [field]: resolveOrdersPageStateAction(nextValue, current[field]),
  } as Partial<OrdersPageState>);
}

function useOrdersPageContent() {
  const { recheckMissingFieldLabel, workflowChecklistLabel } = useOrderLabels();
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
  // Grouping, the group payer and amount amendments are open to the order
  // owner and finance (the server allows PM, billing and CEO); read-only roles
  // such as the CEO assistant only see them.
  const canManageOrderGroupAndAmendments =
    permissions.canManagePhase || hasCapability(user, "invoices.finance");
  const locale = lang === "de" ? "de-DE" : "ru-RU";
  // A counted text takes its plural form (`key_one` / `_few` / `_many` /
  // `_other`) when the catalogue has one: "2 позиции", "5 позиций" (QA C2-04).
  const l = useCallback(
    (key: string, values?: UiTextValues) => {
      const count = values?.count;
      if (typeof count === "number") {
        const plural = t.uiText[`${key}_${new Intl.PluralRules(lang).select(count)}`];
        if (plural) return formatUiText(plural, values);
      }
      return formatUiText(t.uiText[key] ?? key, values);
    },
    [lang, t],
  );
  const lWorkflow = useCallback(
    (key: string) => t.uiText[key] ?? key,
    [t],
  );
  const orderColumnGroupLabels = useMemo(
    () => ({
      identity: t.operations_column_group_identity,
      workflow: t.operations_column_group_workflow,
      finance: t.operations_column_group_finance,
      audit: t.operations_column_group_audit,
    }),
    [t],
  );
  const workflowTaskStatusLabel = useCallback(
    (status: string | null | undefined) =>
      formatEnumLabelFromKeys(status, ORDER_TASK_STATUS_LABEL_KEYS, t),
    [t],
  );
  const normalizeLeistungDescription = useCallback(
    (value: string) =>
      value === "Discovery and provider shortlist"
        ? l("orders_bedarfsklarung")
        : value,
    [l],
  );
  const phaseLabels = useMemo(
    () => ({
      discovery: l("orders_bedarfsklarung"),
      intake: l("orders_aufnahme"),
      execution: l("orders_durchfuhrung"),
      closure: l("orders_abschluss"),
      followup: l("orders_nachsorge"),
    }),
    [l],
  );
  const workflowGroupLabels = useMemo(
    () => ({
      ...phaseLabels,
      custom: l("orders_individuell"),
    }),
    [l, phaseLabels],
  );
  const orderStatusLabels = useMemo(
    () => ({
      active: l("orders_aktiv"),
      paused: l("orders_pausiert"),
      completed: l("orders_abgeschlossen"),
      cancelled: l("orders_storniert"),
    }),
    [l],
  );
  const frameworkContractStatusLabels = useMemo(
    () => ({
      draft: l("orders_entwurf"),
      sent: l("orders_versendet"),
      signed: l("orders_unterzeichnet"),
      expired: l("orders_abgelaufen"),
      terminated: l("orders_beendet"),
    }),
    [l],
  );
  const debtStatusLabels = useMemo(
    () => ({
      review_required: l("orders_review_erforderlich"),
      payment_plan: l("orders_zahlungsplan"),
      awaiting_payment: l("orders_zahlung_ausstehend"),
      escalated: l("orders_eskaliert"),
      cleared: l("orders_geklart"),
      not_required: l("orders_nicht_erforderlich"),
    }),
    [l],
  );
  const packageCoverageLabels = useMemo(
    () => ({
      unknown: l("orders_unbekannt"),
      covered: l("orders_abgedeckt"),
      not_covered: l("orders_nicht_abgedeckt"),
    }),
    [l],
  );
  const roleLabels = useMemo(
    () => ({
      admin: l("orders_admin"),
      debt_owner: l("orders_debt_owner"),
    }),
    [l],
  );
  const labelFor = (
    value: string | null | undefined,
    labels: Partial<Record<string, string>>,
  ) => formatEnumLabel(value, labels, t);
  const formatMoney = (value: unknown, currency = "EUR") =>
    formatCurrency(value, currency, locale);
  const formatOptionalMoney = (value: unknown, currency = "EUR") =>
    formatOptionalCurrency(
      value,
      currency,
      locale,
      lang === "de" ? "Nicht berechenbar" : "Нельзя рассчитать",
    );
  const formatDateLabel = (value: string | null | undefined) =>
    formatDate(value, locale, l("orders_nicht_festgelegt"));
  const formatDateTimeLabel = (value: string | null | undefined) =>
    formatDateTime(value, locale, l("orders_nicht_festgelegt"));
  const formatDateOnlyLabel = (value: string | null | undefined) =>
    formatDateOnly(value, locale, l("orders_nicht_festgelegt"));
  const phaseLabel = (value: string) => labelFor(value, phaseLabels);
  const orderStatusLabel = (value: string) => labelFor(value, orderStatusLabels);
  const frameworkContractStatusLabel = (value: string) =>
    labelFor(value, frameworkContractStatusLabels);
  const debtStatusLabel = (value: string) => labelFor(value, debtStatusLabels);
  const packageCoverageLabel = (value: string) =>
    labelFor(value, packageCoverageLabels);
  const leistungStatusLabel = (value: string) =>
    labelFor(value, {
      planned: l("orders_geplant"),
      delivered: l("orders_erbracht"),
      approved: l("orders_freigegeben_2"),
      invoiced: lang === "de" ? "Abgerechnet" : "Выставлен счёт",
      cancelled: lang === "de" ? "Storniert" : "Отменено",
    });
  const leistungBillingStatusLabel = (value: LeistungBillingStatus) =>
    labelFor(value, {
      not_invoiced: lang === "de" ? "Noch nicht abgerechnet" : "Счёт не выставлен",
      not_billable: lang === "de" ? "Erfasst, nicht berechnet" : "Учтено, не выставляется",
      partially_invoiced:
        lang === "de" ? "Teilweise abgerechnet" : "Частично выставлено",
      awaiting_payment:
        lang === "de" ? "Zahlung ausstehend" : "Ожидает оплаты",
      partially_paid: lang === "de" ? "Teilweise bezahlt" : "Частично оплачено",
      paid: lang === "de" ? "Vollständig bezahlt" : "Полностью оплачено",
      credited:
        lang === "de"
          ? "Per Gutschrift korrigiert – nicht abgerechnet"
          : "Скорректировано кредит-нотой — не выставлено",
    });
  const externalInvoiceStatusLabel = (value: string) =>
    labelFor(value, {
      expected: l("orders_erwartet"),
      received: l("orders_eingegangen"),
      approved: l("orders_freigegeben_3"),
      paid: l("orders_bezahlt"),
      overdue: l("orders_uberfallig"),
      cancelled: l("orders_storniert"),
    });
  const treatmentPlanStatusLabel = (value: string) =>
    labelFor(value, {
      draft: l("orders_entwurf"),
      sent: l("orders_plan_an_patienten_gesendet"),
      agreed: l("orders_abgestimmt"),
      correction_requested: l("orders_korrektur_angefragt"),
      finalized: l("orders_finalisiert"),
    });
  const preparationDocumentStatusLabel = (value: string) =>
    labelFor(value, {
      pending: l("orders_dokumente_ausstehend"),
      sent: l("orders_dokumente_versendet"),
      not_required: l("orders_dokumente_nicht_erforderlich"),
    });
  const interpreterBriefingStatusLabel = (value: string) =>
    labelFor(value, {
      not_needed: l("orders_nicht_erforderlich"),
      pending: l("orders_briefing_ausstehend"),
      completed: l("orders_briefing_abgeschlossen"),
    });
  const arrivalStatusLabel = (value: string) =>
    labelFor(value, {
      pending: l("orders_ankunft_ausstehend"),
      arrived: l("orders_angekommen"),
      not_required: l("orders_nicht_erforderlich"),
    });
  const executionStatusLabel = (value: string) =>
    labelFor(value, {
      pending: l("orders_ausstehend"),
      in_progress: l("orders_in_bearbeitung"),
      completed: l("orders_abgeschlossen_2"),
      not_required: l("orders_nicht_erforderlich"),
    });
  const issueStatusLabel = (value: string) =>
    labelFor(value, {
      pending: l("orders_offene_punkte"),
      monitoring: l("orders_unter_beobachtung"),
      resolved: l("orders_geklart_2"),
      not_required: l("orders_keine_punkte"),
    });
  const followupStatusLabel = (value: string) =>
    labelFor(value, {
      pending: l("orders_ausstehend"),
      scheduled: l("orders_geplant"),
      completed: l("orders_abgeschlossen_2"),
      not_required: l("orders_nicht_erforderlich"),
    });
  const resultsHandoffStatusLabel = (value: string) =>
    labelFor(value, {
      pending: l("orders_ausstehend"),
      completed: l("orders_abgeschlossen_2"),
      not_required: l("orders_nicht_erforderlich"),
    });
  const priorityLabel = (value: string) =>
    labelFor(value, {
      low: l("orders_niedrig"),
      normal: l("orders_normal"),
      high: l("orders_hoch"),
      urgent: l("orders_dringend"),
    });
  const transitionKindLabel = (value: string) =>
    labelFor(value, {
      created: l("orders_erstellt"),
      phase_change: l("orders_phasenwechsel"),
    });
  const roleLabel = (value: string) => knownRoleLabel(value, t) ?? labelFor(value, roleLabels);
  const debtBlockingReasonLabel = (status: string, overdueInvoiceCount: number) => {
    if (overdueInvoiceCount > 0) {
      const key =
        status === "payment_plan"
          ? "orders_debt_reason_payment_plan_overdue"
          : status === "awaiting_payment"
            ? "orders_debt_reason_awaiting_payment_overdue"
            : status === "escalated"
              ? "orders_debt_reason_escalated_overdue"
              : "orders_debt_reason_review_overdue";
      return l(key, { count: overdueInvoiceCount });
    }

    const key =
      status === "payment_plan"
        ? "orders_debt_reason_payment_plan_open"
        : status === "awaiting_payment"
          ? "orders_debt_reason_awaiting_payment_open"
          : status === "escalated"
            ? "orders_debt_reason_escalated_open"
            : "orders_debt_reason_review_open";
    return l(key);
  };
  const localizedBlockingReason = (reason: string) => {
    const completionLabels: Record<string, [string, string]> = {
      "Order must reach the follow-up phase before completion": [
        "Der Auftrag muss vor dem Abschluss die Nachsorgephase erreichen.",
        "Перед завершением заказ должен перейти в этап наблюдения.",
      ],
      "Follow-up state has not been prepared": [
        "Die Nachsorge wurde noch nicht vorbereitet.",
        "Этап наблюдения ещё не подготовлен.",
      ],
      "Doctor follow-up must be completed or marked not required": [
        "Die ärztliche Nachsorge muss abgeschlossen oder als nicht erforderlich markiert sein.",
        "Врачебное наблюдение нужно завершить или отметить как необязательное.",
      ],
      "1-week follow-up must be completed or marked not required": [
        "Die 1-Wochen-Nachsorge muss abgeschlossen oder als nicht erforderlich markiert sein.",
        "Наблюдение через неделю нужно завершить или отметить как необязательное.",
      ],
      "1-month follow-up must be completed or marked not required": [
        "Die 1-Monats-Nachsorge muss abgeschlossen oder als nicht erforderlich markiert sein.",
        "Наблюдение через месяц нужно завершить или отметить как необязательное.",
      ],
      "6-month follow-up must be completed or marked not required": [
        "Die 6-Monats-Nachsorge muss abgeschlossen oder als nicht erforderlich markiert sein.",
        "Наблюдение через шесть месяцев нужно завершить или отметить как необязательное.",
      ],
      "Package-end follow-up must be completed or marked not required": [
        "Die Nachsorge zum Paketende muss abgeschlossen oder als nicht erforderlich markiert sein.",
        "Наблюдение по окончании пакета нужно завершить или отметить как необязательное.",
      ],
      "Results handoff must be completed or marked not required": [
        "Die Ergebnisübergabe muss abgeschlossen oder als nicht erforderlich markiert sein.",
        "Передачу результатов нужно завершить или отметить как необязательную.",
      ],
    };
    const completionLabel = completionLabels[reason];
    if (completionLabel) return lang === "de" ? completionLabel[0] : completionLabel[1];
    const openWorkflowItems = reason.match(
      /^(\d+) workflow checklist item\(s\) are still open$/,
    );
    if (openWorkflowItems) {
      return lang === "de"
        ? `${openWorkflowItems[1]} Workflow-Punkt(e) sind noch offen.`
        : `В чеклисте ещё открыто пунктов: ${openWorkflowItems[1]}.`;
    }
    const unsettledServices = reason.match(
      /^(\d+) service item\(s\) are not approved or invoiced$/,
    );
    if (unsettledServices) {
      return lang === "de"
        ? `Noch nicht freigegebene oder abgerechnete Leistungen: ${unsettledServices[1]}.`
        : `Не согласовано или не выставлено в счёт услуг: ${unsettledServices[1]}.`;
    }
    const blockingStatus = parseOrderStatusBlocker(reason);
    if (blockingStatus) {
      const statusLabel =
        orderStatusLabels[blockingStatus as keyof typeof orderStatusLabels] ?? blockingStatus;
      return lang === "de"
        ? `Der Auftrag muss aktiv sein (aktuell: ${statusLabel}). Den Status ändern Sie unter „Mehr“ in der Kopfzeile.`
        : `Заказ должен быть активным (сейчас: ${statusLabel}). Статус меняется в меню «Ещё» в шапке заказа.`;
    }
    const translation = resolveOrderBlockingReason(reason);
    if (translation) return l(translation.key, translation.values);
    return formatUnknownValue(reason, t);
  };

  const [ordersPageState, dispatchOrdersPageState] = useReducer(
    ordersPageReducer,
    undefined,
    (): OrdersPageState => ({
      filters: {
        ...DEFAULT_FILTERS,
        patientId: patientContextId,
        providerId: searchParams.get("provider") ?? "",
        doctorId: searchParams.get("doctor") ?? "",
        providerTaxonomyNodeId: searchParams.get("taxonomy") ?? "",
        // A dashboard counter opens the list with its status (QA 2026-11-12, B S3-4).
        status: ORDER_STATUSES.find((status) => status === searchParams.get("status")) ?? "",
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
      selectedOrderId: routeOrderId || null,
      orderDetail: null,
      orderServiceGroups: [],
      serviceGroupPreviews: {},
      serviceGroupsLoading: false,
      serviceGroupsError: null,
      serviceGroupWizardError: null,
      serviceGroupWizardOpen: false,
      serviceGroupCreating: false,
      generatingServiceGroupId: null,
      workflowChecklist: null,
      workflowAssignments: [],
      detailLoading: false,
      detailError: null,
      phaseSaving: false,
      phaseError: null,
      approvingLeistungId: null,
      workflowBusy: false,
      workflowCreateOpen: false,
      workflowForm: blankWorkflowChecklistForm(),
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
      createOpen: false,
      createForm: blankCreateOrderForm(),
      createSaving: false,
      createError: null,
      createRecheck: null,
      createRecheckLoading: false,
      createRecheckError: null,
      leistungOpen: false,
      leistungForm: blankLeistungForm(),
      leistungSaving: false,
      leistungError: null,
      externalInvoiceOpen: false,
      externalInvoiceForm: blankExternalInvoiceForm(),
      externalInvoiceSaving: false,
      externalInvoiceError: null,
      externalInvoiceUpdatingId: null,
    }),
  );
  const {
    approvingLeistungId,
    createError,
    createForm,
    createOpen,
    createRecheck,
    createRecheckError,
    createRecheckLoading,
    createSaving,
    debtQueue,
    debtQueueError,
    debtQueueLoading,
    detailError,
    detailLoading,
    executionBusy,
    executionError,
    executionForm,
    externalInvoiceError,
    externalInvoiceForm,
    externalInvoiceOpen,
    externalInvoiceSaving,
    externalInvoiceUpdatingId,
    filters,
    followupBusy,
    followupError,
    followupForm,
    generatingServiceGroupId,
    leistungError,
    leistungForm,
    leistungOpen,
    leistungSaving,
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
    serviceGroupCreating,
    serviceGroupPreviews,
    serviceGroupsError,
    serviceGroupsLoading,
    serviceGroupWizardError,
    serviceGroupWizardOpen,
    workflowAssignments,
    workflowBusy,
    workflowChecklist,
    workflowCreateOpen,
    workflowForm,
  } = ordersPageState;
  const initialProcessGateForm = orderProcessGatesToForm(orderDetail?.process_gates);
  const debtDirty = Boolean(orderDetail) && hasFormChanges(
    [processGateForm.debtStatus, processGateForm.debtNote, processGateForm.debtOwnerUserId,
      processGateForm.debtNextReviewAt, processGateForm.debtLastContactAt, processGateForm.debtResolutionNote],
    [initialProcessGateForm.debtStatus, initialProcessGateForm.debtNote, initialProcessGateForm.debtOwnerUserId,
      initialProcessGateForm.debtNextReviewAt, initialProcessGateForm.debtLastContactAt, initialProcessGateForm.debtResolutionNote],
  );
  const packageCoverageDirty = Boolean(orderDetail) && hasFormChanges(
    [processGateForm.packageCoverageStatus, processGateForm.packageCoverageNote],
    [initialProcessGateForm.packageCoverageStatus, initialProcessGateForm.packageCoverageNote],
  );
  const initialPlanningForm = orderPlanningToForm(orderDetail?.planning_preparation);
  const planningInterpreterRequired = Boolean(
    orderDetail?.planning_preparation?.interpreter_required,
  );
  const planningDirty = Boolean(orderDetail) && hasFormChanges(
    [
      planningForm.preparationDocumentsStatus,
      planningInterpreterRequired ? planningForm.interpreterBriefingStatus : "",
    ],
    [
      initialPlanningForm.preparationDocumentsStatus,
      planningInterpreterRequired ? initialPlanningForm.interpreterBriefingStatus : "",
    ],
  );
  const executionDirty = Boolean(orderDetail) && hasFormChanges(
    executionForm, orderExecutionToForm(orderDetail?.execution_flow),
  );
  const followupDirty = Boolean(orderDetail) && hasFormChanges(
    followupForm, orderFollowupToForm(orderDetail?.followup_flow),
  );
  const phaseAdvancePending = useRef(false);
  // A double click on «Завершить» reaches the handler twice before the busy
  // state renders: the ref lets one status request through (QA T2-10).
  const statusChangePending = useRef(false);
  const plannedCostSaveInFlightRef = useRef(false);
  const createExternalInvoiceInFlightRef = useRef(false);
  const externalInvoiceStatusInFlightRef = useRef(false);
  const externalInvoiceMountedRef = useRef(true);
  const externalInvoiceParseAbortRef = useRef<AbortController | null>(null);
  const externalInvoiceParseGenRef = useRef(0);
  const externalInvoiceSourceDocIdRef = useRef<string | null>(null);
  const externalInvoiceSourceDocOrderIdRef = useRef<string | null>(null);
  const [externalInvoiceFile, setExternalInvoiceFile] = useState<File | null>(null);
  const [externalInvoicePreview, setExternalInvoicePreview] =
    useState<InvoiceImportPreview | null>(null);
  const [externalInvoiceParsing, setExternalInvoiceParsing] = useState(false);
  const [externalInvoiceParseError, setExternalInvoiceParseError] = useState<string | null>(null);
  const [externalInvoiceFileError, setExternalInvoiceFileError] = useState<string | null>(null);
  const [externalInvoiceRecognizedCount, setExternalInvoiceRecognizedCount] = useState(0);
  const [externalInvoiceSupplierName, setExternalInvoiceSupplierName] = useState("");
  const [externalInvoiceMatchedProviderName, setExternalInvoiceMatchedProviderName] =
    useState<string | null>(null);
  const [pendingInvoiceAppointmentId, setPendingInvoiceAppointmentId] = useState<string | null>(
    null,
  );
  const [pendingInvoiceVisitSummary, setPendingInvoiceVisitSummary] = useState<string | null>(
    null,
  );

  const discardUncommittedExternalInvoiceDoc = useCallback(() => {
    const docId = externalInvoiceSourceDocIdRef.current;
    externalInvoiceSourceDocIdRef.current = null;
    externalInvoiceSourceDocOrderIdRef.current = null;
    if (docId) {
      void discardInvoiceImportSource(docId).catch(() => {});
    }
  }, []);

  const clearExternalInvoiceUploadState = useCallback(() => {
    externalInvoiceParseGenRef.current += 1;
    externalInvoiceParseAbortRef.current?.abort();
    externalInvoiceParseAbortRef.current = null;
    discardUncommittedExternalInvoiceDoc();
    setExternalInvoiceFile(null);
    setExternalInvoicePreview(null);
    setExternalInvoiceParsing(false);
    setExternalInvoiceParseError(null);
    setExternalInvoiceFileError(null);
    setExternalInvoiceRecognizedCount(0);
    setExternalInvoiceSupplierName("");
    setExternalInvoiceMatchedProviderName(null);
  }, [discardUncommittedExternalInvoiceDoc]);

  useEffect(() => {
    externalInvoiceMountedRef.current = true;
    return () => {
      externalInvoiceMountedRef.current = false;
      externalInvoiceParseGenRef.current += 1;
      externalInvoiceParseAbortRef.current?.abort();
      externalInvoiceParseAbortRef.current = null;
      discardUncommittedExternalInvoiceDoc();
    };
  }, [discardUncommittedExternalInvoiceDoc]);
  // When the workspace last loaded (mount, a reload): a passive realtime
  // frame shortly after it does not load everything again (QA C-33).
  const workspaceLoadedAtRef = useRef(0);
  useEffect(() => {
    workspaceLoadedAtRef.current = Date.now();
  }, []);
  const [workflowRenderedAtMs] = useState(() => Date.now());
  // «Переводчики по дням» hides itself while the order has no appointment.
  const [interpreterDaysEmpty, setInterpreterDaysEmpty] = useState(false);
  // A wizard draft opened by URL points to its wizard (route crawl 2026-11-30).
  const [detailDraftTarget, setDetailDraftTarget] = useState<OrderDraftTarget | null>(null);
  const [expandedLeistungIds, setExpandedLeistungIds] = useState<Record<string, boolean>>({});
  // The catalogue name is edited in German, as documents print it (QA 2026-11-19).
  const [serviceDescriptionFocused, setServiceDescriptionFocused] = useState(false);
  const [statusSaving, setStatusSaving] = useState<OrderStatus | null>(null);
  // The change of signed terms asks in the app's own dialog, never the
  // browser's confirm() (QA 2026-10-31, R3-4), as «Отменить услугу» does.
  const [signedTermsAsk, setSignedTermsAsk] = useState<{
    text: string;
    bufferNote: string | null;
    allowKeepSignature: boolean;
    resolve: (choice: SignedTermsChoice) => void;
  } | null>(null);
  const askSignedTermsChange = (refusal: ApiRequestError) =>
    new Promise<boolean>((resolve) => {
      setSignedTermsAsk({
        text: signedTermsChangeConfirmText(refusal, null),
        bufferNote: null,
        allowKeepSignature: false,
        resolve: (choice) => resolve(choice === "reset_signature"),
      });
    });
  // «Добавить без сброса подписи» only where the server allows it (QA T1-06).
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
  // The provider, category and doctor filters of the list sit in a second row
  // that opens on demand (or whenever one of them is set).
  const [moreFiltersOpen, setMoreFiltersOpen] = useState(false);
  const [statusError, setStatusError] = useState<string | null>(null);
  const [workflowCreateError, setWorkflowCreateError] = useState<string | null>(null);
  const [debtManagementSheetOpen, setDebtManagementSheetOpen] = useState(false);
  // The signed framework contract the new order is attached to (create sheet).
  const [createContractId, setCreateContractId] = useState<string | null>(null);
  const [externalInvoiceAllocationId, setExternalInvoiceAllocationId] = useState<string | null>(null);
  const [providerSettlementTarget, setProviderSettlementTarget] =
    useState<CompanyProviderLiability | null>(null);
  const [providerSettlementAccounts, setProviderSettlementAccounts] = useState<
    CompanyFinancialAccount[]
  >([]);
  const [orderEconomics, setOrderEconomics] = useState<OrderEconomics | null>(null);
  const [orderEconomicsLoading, setOrderEconomicsLoading] = useState(false);
  const [orderEconomicsError, setOrderEconomicsError] = useState<string | null>(null);
  const [plannedCostEditor, setPlannedCostEditor] = useState<{
    leistungId: string;
    serviceName: string;
    amounts: PartnerCostAmounts;
    reason: string;
    requestId: string;
  } | null>(null);
  const [plannedCostSaving, setPlannedCostSaving] = useState(false);
  const [plannedCostError, setPlannedCostError] = useState<string | null>(null);
  const [cancelOrderOpen, setCancelOrderOpen] = useState(false);
  const [pauseOrderOpen, setPauseOrderOpen] = useState(false);
  const [completeOrderAsk, setCompleteOrderAsk] = useState(false);
  const [completeOrderOpenTasks, setCompleteOrderOpenTasks] = useState<string[]>([]);
  const [completeOrderOpenServices, setCompleteOrderOpenServices] = useState<string[]>([]);
  const [cancelLeistungTarget, setCancelLeistungTarget] =
    useState<CancelLeistungTarget | null>(null);
  const [deliverLeistungTarget, setDeliverLeistungTarget] =
    useState<DeliverLeistungTarget | null>(null);
  const [agencyServices, setAgencyServices] = useState<AgencyServiceItem[]>([]);
  const [agencyServicesLoaded, setAgencyServicesLoaded] = useState(false);
  // «Добавить в смету» at a visit: the new line belongs to that appointment.
  const [leistungAppointmentId, setLeistungAppointmentId] = useState<string | null>(null);
  const setOrdersPageField = <K extends keyof OrdersPageState>(
    field: K,
    nextValue: SetStateAction<OrdersPageState[K]>,
  ) => dispatchOrdersPageState(createOrdersPageFieldPatch(field, nextValue));
  const setFilters = (nextValue: SetStateAction<OrdersFilters>) =>
    setOrdersPageField("filters", nextValue);
  const deferredSearch = useDeferredValue(filters.search);
  const orderPaginationResetKey = JSON.stringify(filters);
  const setOrders = (nextValue: SetStateAction<OrderSummary[]>) =>
    setOrdersPageField("orders", nextValue);
  const setLoading = (nextValue: SetStateAction<boolean>) =>
    setOrdersPageField("loading", nextValue);
  const setListError = (nextValue: SetStateAction<string | null>) =>
    setOrdersPageField("listError", nextValue);
  const setReloadNonce = (nextValue: SetStateAction<number>) =>
    setOrdersPageField("reloadNonce", nextValue);
  const setPatients = (nextValue: SetStateAction<PatientOption[]>) =>
    setOrdersPageField("patients", nextValue);
  const setProviders = (nextValue: SetStateAction<ProviderOption[]>) =>
    setOrdersPageField("providers", nextValue);
  const setTaxonomyNodes = (nextValue: SetStateAction<ProviderTaxonomyNode[]>) =>
    setOrdersPageField("taxonomyNodes", nextValue);
  const setProviderDoctors = (
    nextValue: SetStateAction<Record<string, DoctorOption[]>>,
  ) => setOrdersPageField("providerDoctors", nextValue);
  const setOrderDocuments = (
    nextValue: SetStateAction<SupportingDocumentOption[]>,
  ) => setOrdersPageField("orderDocuments", nextValue);
  const setSelectedOrderId = (nextValue: SetStateAction<string | null>) =>
    setOrdersPageField("selectedOrderId", nextValue);
  const setOrderDetail = (nextValue: SetStateAction<OrderDetail | null>) =>
    setOrdersPageField("orderDetail", nextValue);
  const setOrderServiceGroups = (
    nextValue: SetStateAction<OrderServiceGroup[]>,
  ) => setOrdersPageField("orderServiceGroups", nextValue);
  const setServiceGroupPreviews = (
    nextValue: SetStateAction<Record<string, OrderServiceGroupLinePreview>>,
  ) => setOrdersPageField("serviceGroupPreviews", nextValue);
  const setServiceGroupsLoading = (nextValue: SetStateAction<boolean>) =>
    setOrdersPageField("serviceGroupsLoading", nextValue);
  const setServiceGroupsError = (
    nextValue: SetStateAction<string | null>,
  ) => setOrdersPageField("serviceGroupsError", nextValue);
  const setServiceGroupWizardError = (
    nextValue: SetStateAction<string | null>,
  ) => setOrdersPageField("serviceGroupWizardError", nextValue);
  const setServiceGroupWizardOpen = (nextValue: SetStateAction<boolean>) =>
    setOrdersPageField("serviceGroupWizardOpen", nextValue);
  const setServiceGroupCreating = (nextValue: SetStateAction<boolean>) =>
    setOrdersPageField("serviceGroupCreating", nextValue);
  const setGeneratingServiceGroupId = (
    nextValue: SetStateAction<string | null>,
  ) => setOrdersPageField("generatingServiceGroupId", nextValue);
  const setWorkflowChecklist = (
    nextValue: SetStateAction<WorkflowChecklistResponse | null>,
  ) => setOrdersPageField("workflowChecklist", nextValue);
  const setWorkflowAssignments = (
    nextValue: SetStateAction<PatientAssignmentOption[]>,
  ) => setOrdersPageField("workflowAssignments", nextValue);
  const setDetailLoading = (nextValue: SetStateAction<boolean>) =>
    setOrdersPageField("detailLoading", nextValue);
  const setDetailError = (nextValue: SetStateAction<string | null>) =>
    setOrdersPageField("detailError", nextValue);
  const setPhaseSaving = (nextValue: SetStateAction<boolean>) =>
    setOrdersPageField("phaseSaving", nextValue);
  const setPhaseError = (nextValue: SetStateAction<string | null>) =>
    setOrdersPageField("phaseError", nextValue);
  const setApprovingLeistungId = (
    nextValue: SetStateAction<string | null>,
  ) => setOrdersPageField("approvingLeistungId", nextValue);
  const setWorkflowBusy = (nextValue: SetStateAction<boolean>) =>
    setOrdersPageField("workflowBusy", nextValue);
  const setWorkflowCreateOpen = (nextValue: SetStateAction<boolean>) =>
    setOrdersPageField("workflowCreateOpen", nextValue);
  const setWorkflowForm = (
    nextValue: SetStateAction<WorkflowChecklistFormState>,
  ) => setOrdersPageField("workflowForm", nextValue);
  const setProcessGateBusy = (nextValue: SetStateAction<boolean>) =>
    setOrdersPageField("processGateBusy", nextValue);
  const setProcessGateError = (
    nextValue: SetStateAction<string | null>,
  ) => setOrdersPageField("processGateError", nextValue);
  const setProcessGateForm = (
    nextValue: SetStateAction<OrderProcessGateFormState>,
  ) => setOrdersPageField("processGateForm", nextValue);
  const setDebtQueue = (nextValue: SetStateAction<OrderDebtQueueItem[]>) =>
    setOrdersPageField("debtQueue", nextValue);
  const setDebtQueueLoading = (nextValue: SetStateAction<boolean>) =>
    setOrdersPageField("debtQueueLoading", nextValue);
  const setDebtQueueError = (nextValue: SetStateAction<string | null>) =>
    setOrdersPageField("debtQueueError", nextValue);
  const setPlanningBusy = (nextValue: SetStateAction<boolean>) =>
    setOrdersPageField("planningBusy", nextValue);
  const setPlanningError = (nextValue: SetStateAction<string | null>) =>
    setOrdersPageField("planningError", nextValue);
  const setPlanningForm = (
    nextValue: SetStateAction<OrderPlanningFormState>,
  ) => setOrdersPageField("planningForm", nextValue);
  const setExecutionBusy = (nextValue: SetStateAction<boolean>) =>
    setOrdersPageField("executionBusy", nextValue);
  const setExecutionError = (nextValue: SetStateAction<string | null>) =>
    setOrdersPageField("executionError", nextValue);
  const setExecutionForm = (
    nextValue: SetStateAction<OrderExecutionFormState>,
  ) => setOrdersPageField("executionForm", nextValue);
  const setFollowupBusy = (nextValue: SetStateAction<boolean>) =>
    setOrdersPageField("followupBusy", nextValue);
  const setFollowupError = (nextValue: SetStateAction<string | null>) =>
    setOrdersPageField("followupError", nextValue);
  const setFollowupForm = (
    nextValue: SetStateAction<OrderFollowupFormState>,
  ) => setOrdersPageField("followupForm", nextValue);
  const setCreateOpen = (nextValue: SetStateAction<boolean>) =>
    setOrdersPageField("createOpen", nextValue);
  const setCreateForm = (nextValue: SetStateAction<CreateOrderFormState>) =>
    setOrdersPageField("createForm", nextValue);
  const setCreateSaving = (nextValue: SetStateAction<boolean>) =>
    setOrdersPageField("createSaving", nextValue);
  const setCreateError = (nextValue: SetStateAction<string | null>) =>
    setOrdersPageField("createError", nextValue);
  const setCreateRecheck = (
    nextValue: SetStateAction<PatientOrderRecheck | null>,
  ) => setOrdersPageField("createRecheck", nextValue);
  const setCreateRecheckLoading = (nextValue: SetStateAction<boolean>) =>
    setOrdersPageField("createRecheckLoading", nextValue);
  const setCreateRecheckError = (
    nextValue: SetStateAction<string | null>,
  ) => setOrdersPageField("createRecheckError", nextValue);
  const setLeistungOpen = (nextValue: SetStateAction<boolean>) =>
    setOrdersPageField("leistungOpen", nextValue);
  const setLeistungForm = (nextValue: SetStateAction<LeistungFormState>) =>
    setOrdersPageField("leistungForm", nextValue);
  const setLeistungSaving = (nextValue: SetStateAction<boolean>) =>
    setOrdersPageField("leistungSaving", nextValue);
  const setLeistungError = (nextValue: SetStateAction<string | null>) =>
    setOrdersPageField("leistungError", nextValue);
  const setExternalInvoiceOpen = (nextValue: SetStateAction<boolean>) =>
    setOrdersPageField("externalInvoiceOpen", nextValue);
  const [basketOutlayDraft, setBasketOutlayDraft] = useState<BasketOutlayDraft | null>(null);
  const clearBasketOutlayDraft = useCallback(() => setBasketOutlayDraft(null), []);
  const setExternalInvoiceForm = (
    nextValue: SetStateAction<ExternalInvoiceFormState>,
  ) => setOrdersPageField("externalInvoiceForm", nextValue);
  const setExternalInvoiceSaving = (nextValue: SetStateAction<boolean>) =>
    setOrdersPageField("externalInvoiceSaving", nextValue);
  const setExternalInvoiceError = (
    nextValue: SetStateAction<string | null>,
  ) => setOrdersPageField("externalInvoiceError", nextValue);
  const setExternalInvoiceUpdatingId = (
    nextValue: SetStateAction<string | null>,
  ) => setOrdersPageField("externalInvoiceUpdatingId", nextValue);

  const filterDoctorOptions = useMemo(
    () =>
      filters.providerId ? (providerDoctors[filters.providerId] ?? []) : [],
    [filters.providerId, providerDoctors],
  );
  const leistungDoctorOptions = useMemo(
    () =>
      leistungForm.providerId
        ? (providerDoctors[leistungForm.providerId] ?? [])
        : [],
    [leistungForm.providerId, providerDoctors],
  );
  // Tax profiles a position can carry (owner 2026-11-19), read when the
  // service form opens.
  const [positionTaxProfiles, setPositionTaxProfiles] = useState<PositionTaxProfile[]>([]);
  // The positions of a running order change discount and profile in place.
  const workspaceTaxProfiles = usePositionTaxProfiles(permissions.canAddLeistung);
  useEffect(() => {
    if (!leistungOpen || positionTaxProfiles.length) return;
    let cancelled = false;
    apiFetch<PositionTaxProfile[] | { items?: PositionTaxProfile[] }>("/tax-profiles")
      .then((payload) => {
        if (cancelled) return;
        const items = Array.isArray(payload) ? payload : payload.items ?? [];
        setPositionTaxProfiles(items.filter((profile) => profile.is_active));
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [leistungOpen, positionTaxProfiles.length]);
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
  const requestedAgencyServiceId = searchParams.get("service") ?? "";
  const pendingCreateAgencyService = requestedAgencyServiceId
    ? agencyServices.find((item) => item.id === requestedAgencyServiceId) ?? null
    : null;
  const createSubmitBlock = resolveCreateOrderSubmitBlock({
    patientId: createForm.patientId,
    requestedAgencyServiceId,
    agencyServicesLoaded,
    hasPendingAgencyService: pendingCreateAgencyService !== null,
    recheck: createRecheck,
    recheckLoading: createRecheckLoading,
    recheckError: createRecheckError,
  });
  const createSubmitBlockMessage = (() => {
    switch (createSubmitBlock?.kind) {
      case undefined:
        return null;
      case "agency_service_loading":
        return lang === "de"
          ? "Der Leistungskatalog wird noch geladen."
          : "Каталог услуг ещё загружается.";
      case "agency_service_unavailable":
        return lang === "de"
          ? "Die ausgewählte Katalogleistung ist nicht mehr aktiv oder nicht verfügbar."
          : "Выбранная позиция каталога больше не активна или недоступна.";
      case "recheck_loading":
        return l("orders_error_recheck_still_loading");
      case "recheck_unavailable":
        return createSubmitBlock.error ?? l("orders_error_load_patient_recheck");
      case "recheck_blocked":
        return createSubmitBlock.reason
          ? localizedBlockingReason(createSubmitBlock.reason)
          : l("orders_error_recheck_incomplete");
    }
  })();
  const selectedLeistungAgencyService = useMemo(
    () =>
      leistungForm.agencyServiceId
        ? agencyServices.find((item) => item.id === leistungForm.agencyServiceId) ?? null
        : null,
    [agencyServices, leistungForm.agencyServiceId],
  );
  const recommendedLeistungPriceVersion = useMemo(
    () =>
      selectedLeistungAgencyService
        ? resolveAgencyServicePrice(
            selectedLeistungAgencyService,
            orderDetail?.date_from || undefined,
          )
        : null,
    [orderDetail?.date_from, selectedLeistungAgencyService],
  );
  const leistungPriceVersions = useMemo(() => {
    if (!selectedLeistungAgencyService) return [];
    return listAgencyServicePriceChoices(
      selectedLeistungAgencyService,
      orderDetail?.date_from || undefined,
    ).filter((price) => price.id || price.is_effective);
  }, [orderDetail?.date_from, selectedLeistungAgencyService]);

  const allOrderTableColumns: ColumnDef<OrderSummary>[] = [
    {
      id: "order_number",
      label: l("orders_auftrag"),
      accessor: (row) => row.order_number,
      filterType: "text",
      group: "identity",
      sortable: true,
      searchable: true,
      required: true,
      pinned: "left",
      width: 160,
      render: (row) => (
        <span className="font-mono text-xs tracking-[0.12em] text-foreground">
          {row.order_number}
        </span>
      ),
    },
    {
      id: "patient",
      label: t.orders_patient,
      accessor: (row) => row.patient_name,
      filterType: "text",
      group: "identity",
      sortable: true,
      searchable: true,
      required: true,
      pinned: "left",
      width: 220,
      render: (row) => (
        <span className="truncate font-mono text-xs text-foreground">
          {row.patient_name}
        </span>
      ),
    },
    {
      id: "total_estimated",
      label: l("orders_geschaftsvolumen"),
      accessor: (row) => numberFromUnknown(row.total_estimated) ?? 0,
      filterType: "number",
      group: "finance",
      sortable: true,
      width: 170,
      render: (row) => (
        <span className="block text-right font-mono text-xs tabular-nums text-foreground">
          {formatMoney(row.total_estimated)}
        </span>
      ),
    },
    {
      id: "phase",
      label: t.orders_phase,
      accessor: (row) => phaseLabel(row.phase),
      filterType: "enum",
      filterOptions: ORDER_PHASES.map((phase) => ({
        value: phase,
        label: phaseLabel(phase),
      })),
      group: "workflow",
      sortable: true,
      width: 170,
      render: (row) => (
        <StatusBadge tone={orderPhaseTone(row.phase)}>
          {phaseLabel(row.phase)}
        </StatusBadge>
      ),
    },
    {
      id: "status",
      label: t.users_status,
      accessor: (row) => orderStatusLabel(row.status),
      filterType: "enum",
      filterOptions: ORDER_STATUSES.map((status) => ({
        value: status,
        label: orderStatusLabel(status),
      })),
      group: "workflow",
      sortable: true,
      width: 150,
      render: (row) => (
        <StatusBadge tone={orderStatusTone(row.status)}>
          {orderStatusLabel(row.status)}
        </StatusBadge>
      ),
    },
    {
      id: "created_at",
      label: l("orders_erstellt"),
      accessor: (row) => row.created_at,
      filterType: "date",
      group: "audit",
      sortable: true,
      width: 160,
      render: (row) => (
        <span className="text-xs text-foreground">
          {formatDateOnlyLabel(row.created_at)}
        </span>
      ),
    },
  ];
  // Order-part readers receive no commercial fields; the finance columns stay out.
  const orderTableColumns = permissions.readsOnlyOrderPart
    ? allOrderTableColumns.filter((column) => column.group !== "finance")
    : allOrderTableColumns;

  const estimateLeistungen = useMemo(
    () => estimateServices(orderDetail?.leistungen),
    [orderDetail],
  );
  const leistungMetrics = useMemo(
    () => summarizeLeistungMetrics(estimateLeistungen),
    [estimateLeistungen],
  );
  // Completing never waits for billing, but the dialog names what is still
  // open: the server's billing reasons and delivered services not yet
  // approved (QA T2-01).
  const completeOrderBillingWarnings = [
    ...(orderDetail?.followup_flow?.billing_closure_reasons ?? []).map(localizedBlockingReason),
    ...(leistungMetrics.awaitingApproval > 0
      ? [
          lang === "de"
            ? `Erbracht, aber noch nicht freigegeben: ${leistungMetrics.awaitingApproval}.`
            : `Оказано, но ещё не утверждено: ${leistungMetrics.awaitingApproval}.`,
        ]
      : []),
  ];
  // A programme that already ended is warned in the create dialog, not refused (QA T2-12).
  const createPeriodWarning = orderPeriodPastWarning(createForm, appDateKey(), lang);
  const orderNeedSummary = useMemo(
    () => summarizeOrderNeeds(orderDetail?.needs_description),
    [orderDetail?.needs_description],
  );
  // Phase and status changes (pause, completion, cancellation) in one history (QA T2-33).
  const orderHistoryEntries = useMemo(
    () => mergedOrderHistory(orderDetail?.lifecycle?.history, orderDetail?.lifecycle?.status_history),
    [orderDetail?.lifecycle?.history, orderDetail?.lifecycle?.status_history],
  );
  const serviceGroupMetrics = useMemo(
    () => ({
      total: orderServiceGroups.length,
      participants: orderServiceGroups.reduce(
        (sum, group) => sum + (group.participants?.length ?? 0),
        0,
      ),
      generated: orderServiceGroups.reduce(
        (sum, group) => sum + (group.generated_line_count ?? 0),
        0,
      ),
    }),
    [orderServiceGroups],
  );
  const externalInvoiceMetrics = useMemo(() => {
    // A cancelled supplier invoice stays listed but counts nowhere (QA T3-16).
    const items = (orderDetail?.external_invoices ?? []).filter(
      (item) => item.status !== "cancelled",
    );
    return {
      total: items.length,
      overdue: items.filter((item) => item.status === "overdue").length,
      paid: items.filter((item) => item.status === "paid").length,
      gross: items.reduce(
        (sum, item) => sum + (numberFromUnknown(item.amount_gross) ?? 0),
        0,
      ),
      receivable: items.reduce(
        (sum, item) =>
          sum + (numberFromUnknown(item.remaining_receivable_gross) ?? 0),
        0,
      ),
      allocated: items.reduce(
        (sum, item) =>
          sum + (numberFromUnknown(item.allocated_receivable_gross) ?? 0),
        0,
      ),
      liability: items.reduce(
        (sum, item) =>
          sum + (numberFromUnknown(item.provider_liability_gross) ?? 0),
        0,
      ),
    };
  }, [orderDetail]);
  const workflowChecklistGroups = useMemo(() => {
    const items = workflowChecklist?.items ?? [];
    const grouped = new Map<string, WorkflowChecklistItem[]>();
    for (const item of items) {
      const current = grouped.get(item.checklist_key) ?? [];
      current.push(item);
      grouped.set(item.checklist_key, current);
    }
    return Array.from(grouped.entries()).map(([key, groupItems]) => ({
      key,
      label: workflowChecklistLabel(key, workflowGroupLabels, t),
      items: groupItems,
    }));
  }, [t, workflowChecklist, workflowGroupLabels]);
  const workflowMetrics = useMemo(() => {
    const items = workflowChecklist?.items ?? [];
    const ownerKeys = new Set<string>();
    const now = workflowRenderedAtMs;
    let overdue = 0;

    for (const item of items) {
      if (item.is_completed) continue;
      ownerKeys.add(item.owner_user_id ?? item.owner_role);

      if (!item.due_date) continue;
      const dueTime = Date.parse(item.due_date);
      if (Number.isFinite(dueTime) && dueTime < now) {
        overdue += 1;
      }
    }

    return {
      total: items.length,
      owners: ownerKeys.size,
      overdue,
    };
  }, [workflowChecklist]);
  const nextLifecycleTransition = useMemo(
    () => orderDetail?.lifecycle?.allowed_transitions?.[0] ?? null,
    [orderDetail?.lifecycle],
  );
  // The header shows one next step: the next phase, completion in the last
  // phase, or nothing for a cancelled/completed order.
  const orderNextStep = useMemo(
    () =>
      orderDetail
        ? resolveOrderNextStep({ status: orderDetail.status, lifecycle: orderDetail.lifecycle })
        : null,
    [orderDetail],
  );
  // Signatures reset by a change of the services hold every phase, not only
  // «Оформление» where the process gate is checked (QA3 C S2-3).
  const signatureResetPending = Boolean(
    orderDetail?.process_gates?.blocking_reasons?.includes(SIGNATURE_RESET_REASON),
  );
  const orderNextStepReasons =
    orderNextStep?.kind === "phase" || orderNextStep?.kind === "completion"
      ? withStandingBlockingReasons(orderNextStep.reasons, orderDetail?.process_gates?.blocking_reasons)
      : [];
  const orderNextStepBlocked =
    (orderNextStep?.kind === "phase" || orderNextStep?.kind === "completion") &&
    (orderNextStep.blocked || signatureResetPending);
  // The workspace rail renders in the app shell and learns the phase and the
  // read scope from here instead of fetching the order a second time; it
  // asks again after a remount.
  const navOrderId = orderDetail?.id ?? null;
  const navOrderPhase = orderDetail?.phase ?? null;
  const navPartialRead = Boolean(orderDetail && isPartialOrderRead(orderDetail));
  useEffect(() => {
    if (!navOrderId || !navOrderPhase) return;
    const announce = () =>
      window.dispatchEvent(
        new CustomEvent(ORDER_LOADED_EVENT, {
          detail: { orderId: navOrderId, phase: navOrderPhase, partialRead: navPartialRead },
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
    () =>
      workflowAssignments.filter(
        (item) => !item.revoked_at && item.user_active,
      ),
    [workflowAssignments],
  );
  // A checklist item is internal work (QA 2026-11-13, D-09): the patient's and
  // the parents' portal accounts own none; billing owns the billing items.
  const [billingWorkflowOwners, setBillingWorkflowOwners] = useState<
    { id: string; name: string; role: string }[] | null
  >(null);
  useEffect(() => {
    if (!workflowCreateOpen || billingWorkflowOwners !== null) return;
    let active = true;
    fetchBillingWorkflowOwners()
      .then((owners) => { if (active) setBillingWorkflowOwners(owners); })
      .catch(() => { if (active) setBillingWorkflowOwners([]); });
    return () => { active = false; };
  }, [billingWorkflowOwners, workflowCreateOpen]);
  const workflowOwnerOptions = useMemo(() => {
    const staff = activeWorkflowAssignments
      .filter((item) => item.user_role !== "patient")
      .map((item) => ({ user_id: item.user_id, user_name: item.user_name, user_role: item.user_role }));
    for (const owner of billingWorkflowOwners ?? []) {
      if (!staff.some((item) => item.user_id === owner.id)) {
        staff.push({ user_id: owner.id, user_name: owner.name, user_role: owner.role });
      }
    }
    return staff;
  }, [activeWorkflowAssignments, billingWorkflowOwners]);
  const debtOwnerOptions = useMemo(() => {
    // Debt collection is owned by staff; the patient's portal account is
    // part of the assignments but never an owner.
    const items = activeWorkflowAssignments.filter(
      (item) => item.user_role !== "patient",
    );
    const currentOwnerId =
      orderDetail?.process_gates?.debt_management?.owner_user_id;
    const currentOwnerName =
      orderDetail?.process_gates?.debt_management?.owner_name;
    if (
      currentOwnerId &&
      !items.some((item) => item.user_id === currentOwnerId)
    ) {
      items.push({
        user_id: currentOwnerId,
        user_name: currentOwnerName ?? l("orders_aktueller_owner"),
        user_role: "debt_owner",
        user_active: true,
        revoked_at: null,
      });
    }
    return items;
  }, [
    activeWorkflowAssignments,
    l,
    orderDetail?.process_gates?.debt_management?.owner_name,
    orderDetail?.process_gates?.debt_management?.owner_user_id,
  ]);
  const canManageDebt = hasCapability(user, "orders.economics");
  // The CEO Assistant reads the debt queue (QA D2-07); editing stays with
  // `orders.economics`.
  const canViewDebt = canManageDebt || user?.role === "ceo_assistant";
  // One source for the debt line of the re-check (QA D2-08).
  const createDebtCopy = debtRecheckCopy(
    createRecheck?.overdue_invoice_count ?? 0,
    createRecheck?.debt_management?.overdue_invoices,
    lang,
  );
  const orderSectionAnchorRef = useRef<HTMLDivElement>(null);
  const orderWorkspaceTopRef = useRef<HTMLDivElement>(null);
  // Set while a blocker opens a section and scrolls to one of its controls,
  // so the section change itself does not scroll to the top as well.
  const pendingOrderAnchorRef = useRef<string | null>(null);
  // Scrolls to an element of the section that is being opened; it renders
  // after the navigation, so wait a few frames for it.
  const scrollToOrderAnchor = useCallback((elementId: string) => {
    pendingOrderAnchorRef.current = elementId;
    let frames = 0;
    const tick = () => {
      if (pendingOrderAnchorRef.current !== elementId) return;
      const element = document.getElementById(elementId);
      // A block that has rendered nothing yet is hidden (`empty:hidden`) and
      // cannot be scrolled to: keep waiting for its content.
      if (element && element.getClientRects().length > 0) {
        pendingOrderAnchorRef.current = null;
        element.scrollIntoView?.({ behavior: "smooth", block: "start" });
        // A short glow shows which block the blocker meant.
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
      if (frames < 30) {
        window.requestAnimationFrame(tick);
      } else {
        pendingOrderAnchorRef.current = null;
        orderSectionAnchorRef.current?.scrollIntoView?.({ behavior: "smooth", block: "start" });
      }
    };
    window.requestAnimationFrame(tick);
  }, []);
  // Another section opened from the rail starts at the top of the workspace,
  // header first; otherwise the previous scroll offset lands somewhere in the
  // middle of the new section.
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
    orderWorkspaceTopRef.current?.scrollIntoView?.({ behavior: "smooth", block: "start" });
  }, [activeOrderSection, isOrderRouteDetail]);
  const shouldRenderOrderSection = (section: OrderSectionKey) =>
    !isOrderRouteDetail || activeOrderSection === normalizeOrderSectionKey(section);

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

  function triggerReload() {
    workspaceLoadedAtRef.current = Date.now();
    startTransition(() => {
      setReloadNonce((current) => current + 1);
    });
  }

  const resetOrderWorkspace = useCallback(() => {
    setSelectedOrderId(null);
    setOrderDetail(null);
    setOrderServiceGroups([]);
    setServiceGroupPreviews({});
    setServiceGroupsError(null);
    setServiceGroupWizardError(null);
    setServiceGroupWizardOpen(false);
    setServiceGroupCreating(false);
    setServiceGroupsLoading(false);
    setGeneratingServiceGroupId(null);
    setWorkflowChecklist(null);
    setWorkflowAssignments([]);
    setWorkflowCreateOpen(false);
    // Order-bound sheets close with the order: Back to the list left the
    // «Добавить услугу» sheet open over it, and saving it then failed with
    // «Сначала выберите заказ.» (QA T1-29).
    setLeistungOpen(false);
    setLeistungError(null);
    setExternalInvoiceOpen(false);
    setExternalInvoiceError(null);
    clearExternalInvoiceUploadState();
    setPendingInvoiceAppointmentId(null);
    setPendingInvoiceVisitSummary(null);
    setDetailError(null);
    setProcessGateError(null);
    setProcessGateForm(blankOrderProcessGateForm());
  }, [clearExternalInvoiceUploadState]);

  function buildOrderWorkspaceHref(
    orderId: string,
    section: OrderSectionKey = DEFAULT_ORDER_SECTION,
    patientIdOverride = "",
    agencyServiceId = "",
    options?: { sub?: string | null; step?: OrderPlanningStep | null },
  ) {
    const params = new URLSearchParams();
    const patientId = patientIdOverride || filters.patientId || patientContextId;
    const providerId = filters.providerId || searchParams.get("provider") || "";
    const doctorId = filters.doctorId || searchParams.get("doctor") || "";
    const taxonomyNodeId =
      filters.providerTaxonomyNodeId || searchParams.get("taxonomy") || "";

    if (patientId) params.set("patient", patientId);
    if (taxonomyNodeId) params.set("taxonomy", taxonomyNodeId);
    if (providerId) params.set("provider", providerId);
    if (doctorId) params.set("doctor", doctorId);
    if (agencyServiceId) params.set("add_service", agencyServiceId);
    if (section !== DEFAULT_ORDER_SECTION) params.set("section", section);
    if (options?.sub) params.set("sub", options.sub);
    if (section === "planning" && options?.step && options.step !== "appointments") {
      params.set("step", options.step);
    }

    const query = params.toString();
    return query ? `/orders/${orderId}?${query}` : `/orders/${orderId}`;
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

  useDebouncedRealtimeSubscription(ORDER_REALTIME_EVENTS, (_event, events) => {
    if (!permissions.canViewPage) return;
    // QA C-33: the socket's own "connected" frame right after an order
    // workspace loaded is no change; reloading then requested every endpoint
    // of the workspace twice. The list keeps reloading on every connect.
    if (selectedOrderId && skipPassiveOrderRefresh(events, workspaceLoadedAtRef.current)) return;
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
  }, 250);

  // Opening an order loads its workspace (QA C-33, see above).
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
      setProviderDoctors((current) => ({
        ...current,
        [providerId]: doctors,
      }));
      return doctors;
    },
    [providerDoctors],
  );

  useEffect(() => {
    if (workflowForm.ownerUserId) return;
    // A new item goes to the current user, otherwise to the first staff
    // member of the order; the patient's portal account is never the default.
    const preferredAssignee =
      activeWorkflowAssignments.find((item) => item.user_id === user?.id)
        ?.user_id ??
      activeWorkflowAssignments.find((item) => item.user_role !== "patient")
        ?.user_id ??
      "";
    if (!preferredAssignee) return;
    setWorkflowForm((current) => ({
      ...current,
      ownerUserId: preferredAssignee,
    }));
  }, [activeWorkflowAssignments, user?.id, workflowForm.ownerUserId]);

  function openOrder(
    orderId: string,
    patientId?: string | null,
    agencyServiceId = "",
  ) {
    setDetailError(null);
    setDetailLoading(true);
    startTransition(() => {
      setSelectedOrderId(orderId);
    });
    staffGo(
      buildOrderWorkspaceHref(
        orderId,
        DEFAULT_ORDER_SECTION,
        patientId ?? "",
        agencyServiceId,
      ),
    );
  }

  function updateCreateDialog(open: boolean, clearRequestedService: boolean) {
    setCreateOpen(open);
    if (!open) {
      setCreateError(null);
      setCreateForm(blankCreateOrderForm());
      setCreateSaving(false);
      setCreateRecheck(null);
      setCreateRecheckError(null);
      setCreateRecheckLoading(false);
      if (clearRequestedService && searchParams.has("service")) {
        const params = new URLSearchParams(searchParams);
        params.delete("service");
        setSearchParams(params, { replace: true });
      }
    }
  }

  function resetCreateDialog(open: boolean) {
    updateCreateDialog(open, true);
  }

  function openCreateDialog() {
    setCreateError(null);
    setCreateRecheck(null);
    setCreateForm({ ...blankCreateOrderForm(), patientId: filters.patientId });
    setCreateOpen(true);
  }

  /** The service form takes a catalogue item: the order tariff of a service it
   * already has (owner 2026-11-18), else the catalogue price of the order date. */
  function applyCatalogServiceToLeistungForm(agencyServiceId: string, extra: Partial<LeistungFormState> = {}) {
      const service = agencyServices.find(
        (item) => item.id === agencyServiceId,
      );
      const effectivePrice = service
        ? resolveAgencyServicePrice(
            service,
            orderDetail?.date_from || undefined,
          )
        : null;
      const selectedPrice = service
        ? (
            effectivePrice
            && (
              !orderDetail?.currency
              || effectivePrice.currency.toUpperCase()
                === orderDetail.currency.toUpperCase()
            )
              ? effectivePrice
              : listAgencyServicePriceChoices(
                  service,
                  orderDetail?.date_from || undefined,
                ).find((price) => (
                  (price.id || price.is_effective)
                  && (
                    !orderDetail?.currency
                    || price.currency.toUpperCase()
                      === orderDetail.currency.toUpperCase()
                  )
                ))
          )
        : null;
      setLeistungError(null);
      // The order's tariff of a service it already has (owner 2026-11-18).
      const tariff = service ? orderServiceTariff(estimateLeistungen, service.id) : null;
      if (tariff) {
        setLeistungForm((current) => ({
          ...current,
          ...extra,
          agencyServiceId,
          agencyServicePriceVersionId: tariff.priceVersionId,
          description: service
            ? agencyServiceStoredName(service.service_key, service.service_name, t)
            : current.description,
          unitPrice: tariff.unitPrice,
          currency: orderDetail?.currency || current.currency,
          vatRate: tariff.vatRate,
          discountPercent: tariff.discountPercent,
          taxProfileId: tariff.taxProfileId,
        }));
        return;
      }
      setLeistungForm((current) => ({
        ...current,
        ...extra,
        agencyServiceId,
        agencyServicePriceVersionId: selectedPrice?.id ?? "",
        description: service
          ? agencyServiceStoredName(
              service.service_key,
              service.service_name,
              t,
            )
          : current.description,
        unitPrice: selectedPrice
          ? String(selectedPrice.unit_price ?? "")
          : current.unitPrice,
        currency: selectedPrice?.currency
          || orderDetail?.currency
          || current.currency,
        vatRate: selectedPrice
          ? String(selectedPrice.vat_rate ?? "0")
          : current.vatRate,
        discountPercent: extra.discountPercent ?? "",
        taxProfileId: extra.taxProfileId ?? "",
      }));
  }

  function resetLeistungDialog(open: boolean) {
    setLeistungOpen(open);
    setLeistungAppointmentId(null);
    setLeistungError(null);
    setLeistungForm(
      open
        ? {
            ...blankLeistungForm(),
            currency: orderDetail?.currency || "EUR",
          }
        : blankLeistungForm(),
    );
    setLeistungSaving(false);
  }

  function resetExternalInvoiceDialog(open: boolean) {
    if (!open && createExternalInvoiceInFlightRef.current) return;
    clearExternalInvoiceUploadState();
    setPendingInvoiceAppointmentId(null);
    setPendingInvoiceVisitSummary(null);
    setExternalInvoiceOpen(open);
    if (open) {
      setExternalInvoiceError(null);
      setExternalInvoiceForm({
        ...blankExternalInvoiceForm(),
        currency: orderDetail?.currency || "EUR",
      });
    } else {
      setExternalInvoiceError(null);
      setExternalInvoiceForm(blankExternalInvoiceForm());
      setExternalInvoiceSaving(false);
    }
  }

  async function parseExternalInvoiceUpload(file: File) {
    externalInvoiceParseAbortRef.current?.abort();
    const controller = new AbortController();
    externalInvoiceParseAbortRef.current = controller;
    const version = ++externalInvoiceParseGenRef.current;
    setExternalInvoiceParsing(true);
    setExternalInvoiceParseError(null);
    setExternalInvoicePreview(null);
    setExternalInvoiceRecognizedCount(0);
    setExternalInvoiceMatchedProviderName(null);
    try {
      const result = await parseInvoiceFile(file, controller.signal);
      if (
        !externalInvoiceMountedRef.current ||
        version !== externalInvoiceParseGenRef.current
      ) {
        return;
      }
      const previewMapping = applyRecognizedInvoiceToOrderForm(
        blankExternalInvoiceForm(),
        result,
        providers,
      );
      setExternalInvoicePreview(result);
      setExternalInvoiceRecognizedCount(previewMapping.recognizedCount);
      setExternalInvoiceSupplierName(previewMapping.supplierName);
      setExternalInvoiceMatchedProviderName(previewMapping.matchedProvider?.name ?? null);
      setExternalInvoiceForm(
        (current) => applyRecognizedInvoiceToOrderForm(current, result, providers).form,
      );
    } catch (error) {
      if (
        !externalInvoiceMountedRef.current ||
        version !== externalInvoiceParseGenRef.current ||
        controller.signal.aborted
      ) {
        return;
      }
      const status = error instanceof ApiRequestError ? error.status : undefined;
      setExternalInvoiceParseError(
        isInvoiceXml(file)
          ? lang === "de"
            ? "Rechnungs-XML konnte nicht geprüft werden. Eine lesbare UBL- oder CII-Datei ist erforderlich; Prüfung wiederholen oder andere Datei wählen."
            : "Не удалось проверить XML счёта. Нужен читаемый XML UBL или CII; повторите проверку или выберите другой файл."
          : status === 429
            ? lang === "de"
              ? "Die Erkennung ist ausgelastet. Datei bleibt angehängt — erneut versuchen oder Angaben manuell eintragen."
              : "Сервис распознавания занят. Файл останется прикреплённым — повторите попытку или заполните поля вручную."
            : status === 503 || status === 404
              ? lang === "de"
                ? "Erkennungsdienst vorübergehend nicht verfügbar. Datei bleibt angehängt — Angaben bitte manuell eintragen."
                : "Сервис распознавания временно недоступен. Файл останется прикреплённым — заполните поля вручную."
              : lang === "de"
                ? "Rechnung konnte nicht automatisch erkannt werden. Datei bleibt angehängt — Angaben bitte manuell eintragen."
                : "Не удалось автоматически распознать счёт. Файл останется прикреплённым — заполните поля вручную.",
      );
    } finally {
      if (
        externalInvoiceMountedRef.current &&
        version === externalInvoiceParseGenRef.current
      ) {
        setExternalInvoiceParsing(false);
      }
    }
  }

  function handleSelectExternalInvoiceFile(rawFile: File) {
    if (externalInvoiceSaving) return;
    const validation = validateOrderInvoiceFile(rawFile);
    if (!validation.ok) {
      setExternalInvoiceFileError(
        lang === "de"
          ? "Bitte PDF, PNG oder JPG bis 25 MB oder UBL/CII-XML bis 5 MB auswählen."
          : "Выберите PDF, PNG или JPG до 25 МБ либо XML UBL/CII до 5 МБ.",
      );
      return;
    }
    discardUncommittedExternalInvoiceDoc();
    setExternalInvoiceFileError(null);
    setExternalInvoiceError(null);
    setExternalInvoiceFile(validation.file);
    setExternalInvoicePreview(null);
    setExternalInvoiceParseError(null);
    setExternalInvoiceRecognizedCount(0);
    setExternalInvoiceMatchedProviderName(null);
    setExternalInvoiceForm((current) =>
      current.status === "expected" ? { ...current, status: "received" } : current,
    );
    void parseExternalInvoiceUpload(validation.file);
  }

  function handleClearExternalInvoiceFile() {
    if (externalInvoiceSaving) return;
    clearExternalInvoiceUploadState();
  }

  function openExternalInvoiceForVisit(visit: VisitClinicInvoiceTarget) {
    clearExternalInvoiceUploadState();
    const matchedProviderId =
      visit.providerId && providers.some((provider) => provider.id === visit.providerId)
        ? visit.providerId
        : (matchProviderBySupplierName(providers, visit.providerName)?.id ?? "");
    setExternalInvoiceError(null);
    setExternalInvoiceSaving(false);
    setExternalInvoiceForm({
      ...blankExternalInvoiceForm(),
      currency: orderDetail?.currency || "EUR",
      providerId: matchedProviderId,
      status: "received",
      serviceDelivered: visit.completed,
    });
    if (!matchedProviderId && visit.providerName?.trim()) {
      setExternalInvoiceSupplierName(visit.providerName.trim());
    }
    setPendingInvoiceAppointmentId(visit.id);
    const visitSummary = [
      visit.date ? formatAppDate(visit.date) || visit.date : "",
      visit.providerName?.trim() || "",
    ]
      .filter(Boolean)
      .join(" · ");
    setPendingInvoiceVisitSummary(visitSummary || null);
    setExternalInvoiceOpen(true);
  }

  const hydrateFiltersFromRoute = useCallback(
    (
      patientParam: string,
      providerParam: string,
      doctorParam: string,
      taxonomyParam: string,
      statusParam: string | null,
    ) => {
      setFilters((current) => {
        const nextStatus = statusParam !== null ? statusParam : current.status;
        if (
          current.patientId === patientParam &&
          current.providerId === providerParam &&
          current.doctorId === doctorParam &&
          current.providerTaxonomyNodeId === taxonomyParam &&
          current.status === nextStatus
        ) {
          return current;
        }
        return {
          ...current,
          patientId: patientParam,
          providerId: providerParam,
          providerTaxonomyNodeId: taxonomyParam,
          doctorId: doctorParam,
          status: nextStatus,
        };
      });
    },
    [],
  );

  const openRouteOrderWorkspace = useCallback((orderId: string) => {
    setSelectedOrderId(orderId);
    setDetailLoading(true);
    setDetailError(null);
    setPhaseError(null);
    setProcessGateError(null);
    setPlanningError(null);
    setExecutionError(null);
    setFollowupError(null);
    setLeistungError(null);
    setLeistungOpen(false);
    setExternalInvoiceError(null);
    setExternalInvoiceOpen(false);
    clearExternalInvoiceUploadState();
    setPendingInvoiceAppointmentId(null);
    setPendingInvoiceVisitSummary(null);
    setWorkflowCreateOpen(false);
    setOrderServiceGroups([]);
    setServiceGroupPreviews({});
    setServiceGroupsError(null);
    setServiceGroupWizardOpen(false);
  }, [clearExternalInvoiceUploadState]);

  const openCreateDialogFromRoute = useCallback(
    (patientParam: string, currentSearchParams: URLSearchParams) => {
      setCreateError(null);
      setCreateForm({
        ...blankCreateOrderForm(),
        patientId: patientParam,
      });
      setCreateOpen(true);
      const params = new URLSearchParams(currentSearchParams);
      params.delete("create");
      setSearchParams(params, { replace: true });
    },
    [setSearchParams],
  );

  const applyOrderDirectory = useCallback((directory: Awaited<ReturnType<typeof fetchOrderDirectory>>) => {
    setPatients(directory.patients);
    setProviders(directory.providers);
    setTaxonomyNodes(directory.taxonomyNodes);
  }, []);

  const clearOrderDirectory = useCallback(() => {
    setPatients([]);
    setProviders([]);
    setTaxonomyNodes([]);
  }, []);

  const resetCreateRecheckState = useCallback(() => {
    setCreateRecheck(null);
    setCreateRecheckError(null);
    setCreateRecheckLoading(false);
  }, []);

  const startCreateRecheckLoad = useCallback(() => {
    setCreateRecheckLoading(true);
    setCreateRecheckError(null);
  }, []);

  const applyCreateRecheck = useCallback((response: Awaited<ReturnType<typeof fetchPatientOrderRecheck>>) => {
    setCreateRecheck(response);
  }, []);

  const failCreateRecheck = useCallback((error: unknown) => {
    setCreateRecheck(null);
    setCreateRecheckError(
      error instanceof Error
        ? error.message
        : l("orders_error_load_patient_recheck"),
    );
  }, [l]);

  const finishCreateRecheckLoad = useCallback(() => {
    setCreateRecheckLoading(false);
  }, []);

  const startOrdersLoad = useCallback(() => {
    setLoading(true);
    setListError(null);
  }, []);

  const applyOrders = useCallback((response: Awaited<ReturnType<typeof fetchOrders>>) => {
    setOrders(response);
  }, []);

  const failOrdersLoad = useCallback((error: unknown) => {
    setListError(
      error instanceof Error ? error.message : l("orders_error_load_orders"),
    );
    setOrders([]);
  }, [l]);

  const finishOrdersLoad = useCallback(() => {
    setLoading(false);
  }, []);

  const resetDebtQueue = useCallback(() => {
    setDebtQueue([]);
    setDebtQueueError(null);
    setDebtQueueLoading(false);
  }, []);

  const startDebtQueueLoad = useCallback(() => {
    setDebtQueueLoading(true);
    setDebtQueueError(null);
  }, []);

  const applyDebtQueue = useCallback((response: Awaited<ReturnType<typeof fetchOrderDebtQueue>>) => {
    setDebtQueue(response);
  }, []);

  const failDebtQueueLoad = useCallback((error: unknown) => {
    setDebtQueue([]);
    setDebtQueueError(
      error instanceof Error
        ? error.message
        : l("orders_error_load_debt_queue"),
    );
  }, [l]);

  const finishDebtQueueLoad = useCallback(() => {
    setDebtQueueLoading(false);
  }, []);

  const resetSelectedOrderWorkspaceData = useCallback(() => {
    setOrderDetail(null);
    setOrderDocuments([]);
    setOrderServiceGroups([]);
    setServiceGroupsError(null);
    setServiceGroupsLoading(false);
    setGeneratingServiceGroupId(null);
    setWorkflowChecklist(null);
    setWorkflowAssignments([]);
    setProcessGateForm(blankOrderProcessGateForm());
    setProcessGateError(null);
    setPlanningForm(blankOrderPlanningForm());
    setPlanningError(null);
    setExecutionForm(blankOrderExecutionForm());
    setExecutionError(null);
    setFollowupForm(blankOrderFollowupForm());
    setFollowupError(null);
  }, []);

  const startOrderDetailLoad = useCallback(() => {
    setDetailDraftTarget(null);
    dispatchOrdersPageState(current => ({
      detailLoading: current.orderDetail?.id !== current.selectedOrderId,
      detailError: null,
    }));
  }, []);

  const applyOrderWorkspace = useCallback((workspace: Awaited<ReturnType<typeof fetchOrderWorkspace>>) => {
    dispatchOrdersPageState(current => {
      const previous = current.orderDetail;
      const sameOrder = previous?.id === workspace.detail.id;
      const merge = <T extends object>(draft: T, before: T, incoming: T) =>
        sameOrder ? mergeOrderDraft(draft, before, incoming) : incoming;
      return {
        orderDetail: workspace.detail,
        orderDocuments: workspace.documents,
        workflowChecklist: workspace.workflow,
        workflowAssignments: workspace.assignments,
        processGateForm: merge(current.processGateForm, orderProcessGatesToForm(previous?.process_gates), orderProcessGatesToForm(workspace.detail.process_gates)),
        planningForm: merge(current.planningForm, orderPlanningToForm(previous?.planning_preparation), orderPlanningToForm(workspace.detail.planning_preparation)),
        executionForm: merge(current.executionForm, orderExecutionToForm(previous?.execution_flow), orderExecutionToForm(workspace.detail.execution_flow)),
        followupForm: merge(current.followupForm, orderFollowupToForm(previous?.followup_flow), orderFollowupToForm(workspace.detail.followup_flow)),
        ...(!sameOrder ? {processGateError:null, planningError:null, executionError:null, followupError:null, phaseError:null} : {}),
      };
    });
    window.dispatchEvent(new CustomEvent("gmed:order-phase-changed", {
      detail: {orderId: workspace.detail.id, phase: workspace.detail.phase},
    }));
  }, []);

  const failOrderWorkspaceLoad = useCallback((error: unknown) => {
    const translatedKey = orderLoadErrorKey(error);
    setDetailDraftTarget(orderDraftTarget(error));
    dispatchOrdersPageState(current => ({
      orderDetail: current.orderDetail?.id === current.selectedOrderId ? current.orderDetail : null,
      detailError: translatedKey
        ? l(translatedKey)
        : error instanceof Error ? error.message : l("orders_error_load_order"),
    }));
  }, [l]);

  const finishOrderDetailLoad = useCallback(() => {
    setDetailLoading(false);
  }, []);

  const resetOrderServiceGroupsData = useCallback(() => {
    setOrderServiceGroups([]);
    setServiceGroupPreviews({});
    setServiceGroupsError(null);
    setServiceGroupsLoading(false);
  }, []);

  const startOrderServiceGroupsLoad = useCallback(() => {
    setServiceGroupsLoading(true);
    setServiceGroupsError(null);
  }, []);

  const applyOrderServiceGroups = useCallback((groups: Parameters<typeof setOrderServiceGroups>[0]) => {
    setOrderServiceGroups(groups);
  }, []);

  const applyOrderServiceGroupPreviews = useCallback((previews: Record<string, OrderServiceGroupLinePreview>) => {
    setServiceGroupPreviews(previews);
  }, []);

  const failOrderServiceGroupsLoad = useCallback((error: unknown) => {
    setOrderServiceGroups([]);
    setServiceGroupPreviews({});
    setServiceGroupsError(
      error instanceof Error
        ? error.message
        : t.orders_service_groups_failed_load,
    );
  }, [t.orders_service_groups_failed_load]);

  const finishOrderServiceGroupsLoad = useCallback(() => {
    setServiceGroupsLoading(false);
  }, []);

  useEffect(() => {
    const patientParam = searchParams.get("patient") ?? "";
    const providerParam = searchParams.get("provider") ?? "";
    const doctorParam = searchParams.get("doctor") ?? "";
    const taxonomyParam = searchParams.get("taxonomy") ?? "";
    const statusQuery = searchParams.get("status");
    const statusParam =
      statusQuery === null
        ? null
        : ORDER_STATUSES.find((status) => status === statusQuery) ?? "";
    const legacyOrderParam = searchParams.get("order") ?? "";
    const createParam = searchParams.get("create") ?? "";

    if (!routeOrderId && legacyOrderParam) {
      const params = new URLSearchParams(searchParams);
      params.delete("order");
      const suffix = params.toString();
      staffGo(`/orders/${legacyOrderParam}${suffix ? `?${suffix}` : ""}`, { replace: true });
      return;
    }

    const orderParam = routeOrderId;

    hydrateFiltersFromRoute(
      patientParam,
      providerParam,
      doctorParam,
      taxonomyParam,
      statusParam,
    );

    if (orderParam && orderParam !== selectedOrderId) {
      openRouteOrderWorkspace(orderParam);
    } else if (!orderParam && selectedOrderId) {
      resetOrderWorkspace();
    }

    if (createParam && permissions.canCreate) {
      openCreateDialogFromRoute(patientParam, searchParams);
    }
  }, [
    hydrateFiltersFromRoute,
    openCreateDialogFromRoute,
    openRouteOrderWorkspace,
    permissions.canCreate,
    resetOrderWorkspace,
    routeOrderId,
    searchParams,
    selectedOrderId,
    staffGo,
  ]);

  useEffect(() => {
    if (!permissions.canViewPage) return;

    let cancelled = false;
    async function loadDirectory() {
      try {
        const directory = await fetchOrderDirectory();
        if (cancelled) return;
        applyOrderDirectory(directory);
      } catch {
        if (cancelled) return;
        clearOrderDirectory();
      }
    }

    void loadDirectory();
    return () => {
      cancelled = true;
    };
  }, [applyOrderDirectory, clearOrderDirectory, permissions.canViewPage]);

  useEffect(() => {
    if (!createOpen || !createForm.patientId) {
      resetCreateRecheckState();
      return;
    }

    let cancelled = false;
    startCreateRecheckLoad();

    async function loadCreateRecheck() {
      try {
        const response = await fetchPatientOrderRecheck(createForm.patientId);
        if (cancelled) return;
        applyCreateRecheck(response);
      } catch (error) {
        if (cancelled) return;
        failCreateRecheck(error);
      } finally {
        if (!cancelled) {
          finishCreateRecheckLoad();
        }
      }
    }

    void loadCreateRecheck();
    return () => {
      cancelled = true;
    };
  }, [
    applyCreateRecheck,
    createForm.patientId,
    createOpen,
    failCreateRecheck,
    finishCreateRecheckLoad,
    resetCreateRecheckState,
    startCreateRecheckLoad,
  ]);

  useEffect(() => {
    if (!permissions.canAddLeistung) {
      setAgencyServices([]);
      setAgencyServicesLoaded(true);
      return;
    }

    let cancelled = false;
    setAgencyServicesLoaded(false);
    void fetchAgencyServices("/agency-services?active_only=true", { forceFresh: true })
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
      leistungOpen
    ) {
      return;
    }

    const params = new URLSearchParams(searchParams);
    params.delete("add_service");
    setSearchParams(params, { replace: true });

    // A completed or cancelled order takes no new services (the server refuses them).
    if (orderDetail.status === "completed" || orderDetail.status === "cancelled") return;

    const service = agencyServices.find((item) => item.id === agencyServiceId);
    const effectivePrice = service
      ? resolveAgencyServicePrice(service, orderDetail.date_from || undefined)
      : null;
    const selectedPrice = service
      ? (
          effectivePrice
          && (
            !orderDetail.currency
            || effectivePrice.currency.toUpperCase() === orderDetail.currency.toUpperCase()
          )
            ? effectivePrice
            : listAgencyServicePriceChoices(
                service,
                orderDetail.date_from || undefined,
              ).find((price) => (
                (price.id || price.is_effective)
                && (
                !orderDetail.currency
                || price.currency.toUpperCase() === orderDetail.currency.toUpperCase()
                )
              ))
        )
      : null;
    if (!service || !selectedPrice) {
      setDetailError(
        lang === "de"
          ? "Die ausgewählte Katalogleistung ist nicht mehr aktiv oder nicht verfügbar."
          : "Выбранная позиция каталога больше не активна или недоступна.",
      );
      return;
    }

    setLeistungError(null);
    // A service the order already has keeps the order's tariff (owner 2026-11-18).
    const tariff = orderServiceTariff(estimateLeistungen, service.id);
    setLeistungForm({
      ...blankLeistungForm(),
      agencyServiceId: service.id,
      agencyServicePriceVersionId: tariff?.priceVersionId ?? selectedPrice.id,
      description: agencyServiceStoredName(
        service.service_key,
        service.service_name,
        t,
      ),
      unitPrice: tariff?.unitPrice ?? String(selectedPrice.unit_price ?? ""),
      currency: selectedPrice.currency || orderDetail.currency || "EUR",
      vatRate: tariff?.vatRate ?? String(selectedPrice.vat_rate ?? "0"),
      discountPercent: tariff?.discountPercent ?? "",
    });
    setLeistungAppointmentId(null);
    setLeistungOpen(true);
  }, [
    agencyServices,
    agencyServicesLoaded,
    estimateLeistungen,
    lang,
    leistungOpen,
    orderDetail,
    routeOrderId,
    searchParams,
    setSearchParams,
    t,
  ]);

  useEffect(() => {
    if (!permissions.canViewPage || isOrderRouteDetail) return;

    let cancelled = false;
    startOrdersLoad();

    // Wait for route hydration when React reuses the workspace for another patient.
    if (
      filters.patientId !== (searchParams.get("patient") ?? "") ||
      filters.providerId !== (searchParams.get("provider") ?? "") ||
      filters.doctorId !== (searchParams.get("doctor") ?? "") ||
      filters.providerTaxonomyNodeId !== (searchParams.get("taxonomy") ?? "")
    ) return;

    const controller = new AbortController();
    async function loadOrders() {
      try {
        const params = new URLSearchParams();
        if (deferredSearch.trim()) params.set("search", deferredSearch.trim());
        if (filters.phase) params.set("phase", filters.phase);
        if (filters.status) params.set("status", filters.status);
        if (filters.patientId) params.set("patient_id", filters.patientId);
        // «Активные заказы по вашим пациентам» of the PM home (QA 2026-11-12, B S3-4).
        if (searchParams.get("assigned") === "me") params.set("assigned_to_me", "true");
        // Provider/doctor filters would reveal lines outside an order-part
        // reader's projection; the server refuses them for these roles.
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
          // Lookup dropdowns share this endpoint and may cache an empty list.
          // A workspace entry or refresh must fetch its own current snapshot.
          { signal: controller.signal, forceFresh: true },
        );
        if (cancelled) return;
        applyOrders(response);
      } catch (error) {
        if (cancelled) return;
        failOrdersLoad(error);
      } finally {
        if (!cancelled) {
          finishOrdersLoad();
        }
      }
    }

    void loadOrders();
    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [
    deferredSearch,
    applyOrders,
    failOrdersLoad,
    filters.doctorId,
    filters.patientId,
    filters.phase,
    filters.providerId,
    filters.providerTaxonomyNodeId,
    filters.status,
    finishOrdersLoad,
    isOrderRouteDetail,
    permissions.canViewPage,
    permissions.readsOnlyOrderPart,
    reloadNonce,
    searchParams,
    startOrdersLoad,
  ]);

  useEffect(() => {
    if (!permissions.canViewPage || !canViewDebt) {
      resetDebtQueue();
      return;
    }

    let cancelled = false;
    startDebtQueueLoad();

    async function loadDebtQueue() {
      try {
        const response = await fetchOrderDebtQueue(filters.providerTaxonomyNodeId);
        if (cancelled) return;
        applyDebtQueue(response);
      } catch (error) {
        if (cancelled) return;
        failDebtQueueLoad(error);
      } finally {
        if (!cancelled) {
          finishDebtQueueLoad();
        }
      }
    }

    void loadDebtQueue();
    return () => {
      cancelled = true;
    };
  }, [
    applyDebtQueue,
    canViewDebt,
    failDebtQueueLoad,
    filters.providerTaxonomyNodeId,
    finishDebtQueueLoad,
    permissions.canViewPage,
    reloadNonce,
    resetDebtQueue,
    startDebtQueueLoad,
  ]);

  useEffect(() => {
    if (!filters.providerId) return;
    void ensureProviderDoctors(filters.providerId).catch(() => {
      setProviderDoctors((current) => ({
        ...current,
        [filters.providerId]: [],
      }));
    });
  }, [ensureProviderDoctors, filters.providerId]);

  useEffect(() => {
    if (!leistungForm.providerId) return;
    void ensureProviderDoctors(leistungForm.providerId).catch(() => {
      setProviderDoctors((current) => ({
        ...current,
        [leistungForm.providerId]: [],
      }));
    });
  }, [ensureProviderDoctors, leistungForm.providerId]);

  useEffect(() => {
    if (!selectedOrderId) {
      resetSelectedOrderWorkspaceData();
      setOrderEconomics(null);
      setOrderEconomicsError(null);
      return;
    }

    const currentOrderId = selectedOrderId;
    let cancelled = false;
    startOrderDetailLoad();

    async function loadDetail() {
      try {
        const workspace = await fetchOrderWorkspace(currentOrderId, {
          readsOnlyOrderPart: permissions.readsOnlyOrderPart,
        });
        if (cancelled) return;
        applyOrderWorkspace(workspace);
      } catch (error) {
        if (cancelled) return;
        failOrderWorkspaceLoad(error);
      } finally {
        if (!cancelled) {
          finishOrderDetailLoad();
        }
      }
    }

    void loadDetail();
    return () => {
      cancelled = true;
    };
  }, [
    applyOrderWorkspace,
    failOrderWorkspaceLoad,
    finishOrderDetailLoad,
    permissions.readsOnlyOrderPart,
    reloadNonce,
    resetSelectedOrderWorkspaceData,
    selectedOrderId,
    startOrderDetailLoad,
  ]);

  useEffect(() => {
    // Order-part readers get no economics (the server answers 403).
    if (!selectedOrderId || permissions.readsOnlyOrderPart) return;
    const currentOrderId = selectedOrderId;
    let cancelled = false;
    setOrderEconomics(current => current?.order_id === currentOrderId ? current : null);
    setOrderEconomicsLoading(true);
    setOrderEconomicsError(null);
    void fetchOrderEconomics(currentOrderId)
      .then((value) => {
        if (!cancelled) setOrderEconomics(value);
      })
      .catch((error) => {
        if (cancelled) return;
        setOrderEconomics(null);
        setOrderEconomicsError(
          error instanceof Error ? error.message : String(error),
        );
      })
      .finally(() => {
        if (!cancelled) setOrderEconomicsLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [permissions.readsOnlyOrderPart, reloadNonce, selectedOrderId]);

  useEffect(() => {
    // Service groups are outside the concierge's and team lead's order part.
    if (!selectedOrderId || permissions.readsOnlyOrderPart) {
      resetOrderServiceGroupsData();
      return;
    }

    const currentOrderId = selectedOrderId;
    let cancelled = false;
    startOrderServiceGroupsLoad();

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
              return {
                ...group,
                participants: group.participants ?? [],
              };
            }
          }),
        );
        if (cancelled) return;
        applyOrderServiceGroups(detailedGroups);
        const previews = await Promise.all(
          detailedGroups.map(async (group) => {
            try {
              return [
                group.id,
                await fetchOrderServiceGroupLinePreview(group.id),
              ] as const;
            } catch {
              return null;
            }
          }),
        );
        if (cancelled) return;
        applyOrderServiceGroupPreviews(
          Object.fromEntries(previews.filter(Boolean) as Array<readonly [string, OrderServiceGroupLinePreview]>),
        );
      } catch (error) {
        if (cancelled) return;
        failOrderServiceGroupsLoad(error);
      } finally {
        if (!cancelled) finishOrderServiceGroupsLoad();
      }
    }

    void loadServiceGroups();
    return () => {
      cancelled = true;
    };
  }, [
    applyOrderServiceGroupPreviews,
    applyOrderServiceGroups,
    failOrderServiceGroupsLoad,
    finishOrderServiceGroupsLoad,
    reloadNonce,
    resetOrderServiceGroupsData,
    selectedOrderId,
    startOrderServiceGroupsLoad,
    permissions.readsOnlyOrderPart,
  ]);

  async function handleCreateOrder(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!createForm.patientId) {
      setCreateError(l("orders_error_patient_required"));
      return;
    }
    if (createSubmitBlock) {
      setCreateError(createSubmitBlockMessage);
      return;
    }
    const prepaymentError = orderPrepaymentError(createForm.prepayment, null);
    if (prepaymentError) {
      setCreateError(orderPrepaymentErrorMessage(prepaymentError, lang));
      return;
    }
    // The programme period, as an order from a lead has it (QA 2026-11-11, F6);
    // it can also be set later in the order workspace.
    const periodGiven = Boolean(createForm.date_from || createForm.date_to);
    const periodError = periodGiven ? orderPeriodError(createForm, lang) : null;
    if (periodError) {
      setCreateError(periodError);
      return;
    }

    setCreateSaving(true);
    setCreateError(null);
    try {
      const agencyServiceId = searchParams.get("service") ?? "";
      const created = await createOrder({
        patient_id: createForm.patientId,
        // Without a choice the server attaches the latest signed contract.
        contract_id: createContractId,
        needs_description: optString(createForm.needsDescription),
        ...(periodGiven ? { date_from: createForm.date_from, date_to: createForm.date_to } : {}),
        ...orderPrepaymentPayload(createForm.prepayment),
      });

      updateCreateDialog(false, false);
      openOrder(created.id, createForm.patientId, agencyServiceId);
      triggerReload();
    } catch (error) {
      setCreateError(
        error instanceof Error ? error.message : l("orders_error_create_order"),
      );
    } finally {
      setCreateSaving(false);
    }
  }

  async function handleAdvancePhase() {
    if (!orderDetail || phaseSaving || statusSaving || phaseAdvancePending.current || orderDetail.status !== "active") return;
    const phase =
      orderDetail.lifecycle?.next_stage ?? nextPhase(orderDetail.phase);
    const transition = orderDetail.lifecycle?.allowed_transitions.find(item => item.phase === phase);
    if (!phase || transition?.blocked) return;
    phaseAdvancePending.current = true;
    setPhaseSaving(true);
    setPhaseError(null);
    try {
      await updateOrderPhase(orderDetail.id, phase);
      window.dispatchEvent(new CustomEvent("gmed:order-phase-changed", {
        detail: { orderId: orderDetail.id, phase },
      }));
      triggerReload();
    } catch (error) {
      setPhaseError(error instanceof Error ? error.message : l("orders_error_advance_phase"));
    } finally {
      phaseAdvancePending.current = false;
      setPhaseSaving(false);
    }
  }

  async function handleOrderStatusChange(status: OrderStatus, confirmed = false) {
    if (!orderDetail || status === orderDetail.status || statusSaving || phaseSaving) return;
    // Cancelling needs a reason and shows what is cancelled and what stays
    // for final billing; the dialog sends it.
    if (status === "cancelled") {
      setCancelOrderOpen(true);
      return;
    }
    // A pause needs its reason (QA T2-34); the dialog sends it.
    if (status === "paused") {
      setPauseOrderOpen(true);
      return;
    }
    // Completing closes the order for good: asked first (QA 2026-11-11 L8).
    if (status === "completed" && !confirmed) {
      setCompleteOrderAsk(true);
      setCompleteOrderOpenTasks([]);
      // Completing does not close the order's tasks (they belong to their
      // assignees); the confirmation names those still open (QA L7).
      const orderId = orderDetail.id;
      void fetchOrderOpenTaskTitles(orderId)
        .then((titles) => setCompleteOrderOpenTasks(titles.map((title) => localizeTaskTitle(title, lang))))
        .catch(() => setCompleteOrderOpenTasks([]));
      // Open concierge bookings of the order are named too; completing
      // closes none of them (QA final-A F4, no auto-close).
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

  async function handleSaveDebtManagement() {
    if (!selectedOrderId || processGateBusy || !debtDirty) return;

    setProcessGateBusy(true);
    setProcessGateError(null);
    try {
      await updateOrderDebtManagement(selectedOrderId, {
        status: processGateForm.debtStatus,
        note: optString(processGateForm.debtNote),
        owner_user_id: processGateForm.debtOwnerUserId || null,
        next_review_at: inputDateTimeToApiValue(
          processGateForm.debtNextReviewAt,
        ),
        last_contact_at: inputDateTimeToApiValue(
          processGateForm.debtLastContactAt,
        ),
        resolution_note: optString(processGateForm.debtResolutionNote),
      });
      setDebtManagementSheetOpen(false);
      triggerReload();
    } catch (error) {
      setProcessGateError(
        error instanceof Error
          ? error.message
          : l("orders_error_update_debt_workflow"),
      );
    } finally {
      setProcessGateBusy(false);
    }
  }

  function openDebtManagementSheet() {
    if (!orderDetail?.process_gates) return;

    const saved = orderProcessGatesToForm(orderDetail.process_gates);
    setProcessGateForm(current => ({
      ...current,
      debtStatus: saved.debtStatus,
      debtNote: saved.debtNote,
      debtOwnerUserId: saved.debtOwnerUserId,
      debtNextReviewAt: saved.debtNextReviewAt,
      debtLastContactAt: saved.debtLastContactAt,
      debtResolutionNote: saved.debtResolutionNote,
    }));
    setProcessGateError(null);
    setDebtManagementSheetOpen(true);
  }

  async function handleSavePackageCoverage() {
    if (!selectedOrderId || processGateBusy || !packageCoverageDirty) return;
    if (orderStepsLocked) {
      setProcessGateError(l("orders_steps_locked"));
      return;
    }

    setProcessGateBusy(true);
    setProcessGateError(null);
    try {
      await updateOrderProcessGates(selectedOrderId, {
        package_coverage_status: processGateForm.packageCoverageStatus,
        package_coverage_note: optString(processGateForm.packageCoverageNote),
      });
      triggerReload();
    } catch (error) {
      setProcessGateError(
        error instanceof Error
          ? error.message
          : l("orders_error_update_package_coverage"),
      );
    } finally {
      setProcessGateBusy(false);
    }
  }

  // The steps of a completed or cancelled order are locked on the server.
  const orderStepsLocked =
    orderDetail?.status === "completed" || orderDetail?.status === "cancelled";
  // A paused order takes no new appointments or planned services; delivering
  // and the basket stay open (QA T2-34, refused on the server too).
  const orderPaused = orderDetail?.status === "paused";
  const orderPausedTitle = lang === "de" ? "Auftrag pausiert" : "Заказ на паузе";
  const basketRole =
    user?.role === "ceo" || user?.role === "patient_manager" || user?.role === "billing";
  // Completed orders still accept late outlays (Kostenübernahme) and delivered
  // services in the basket; only cancelled orders stay locked.
  const basketEditable = basketRole && orderDetail?.status !== "cancelled";
  // What a completed order delivered is still billed; a cancelled order is
  // settled by its termination.
  const basketBillable = basketRole && orderDetail?.status !== "cancelled";

  // A supplier invoice GMED paid is a Kostenübernahme: it continues in the basket,
  // which files the supplier invoice itself and puts the amount 1:1 on the patient invoice.
  function moveExternalInvoiceToBasket() {
    const provider = providers.find((candidate) => candidate.id === externalInvoiceForm.providerId);
    const recognizedSupplier = externalInvoiceSupplierName.trim();
    const number = externalInvoiceForm.externalInvoiceNumber.trim();
    const supplierLabel = provider?.name?.trim() || recognizedSupplier;
    const description = [supplierLabel, number ? `Nr. ${number}` : ""].filter(Boolean).join(", ");
    resetExternalInvoiceDialog(false);
    setBasketOutlayDraft({
      key: Date.now(),
      description,
      amount: externalInvoiceForm.amountGross.trim(),
      providerId: provider?.id || undefined,
      providerName: provider?.name?.trim() || undefined,
      supplierName: supplierLabel || undefined,
      invoiceNumber: number || undefined,
      invoiceDate: externalInvoiceForm.invoiceDate || undefined,
    });
    syncQuery({ section: "commercial", sub: "basket" });
  }

  async function handleSavePlanningPreparation() {
    if (!selectedOrderId || planningBusy || !planningDirty) return;
    if (orderStepsLocked) {
      setPlanningError(l("orders_steps_locked"));
      return;
    }

    setPlanningBusy(true);
    setPlanningError(null);
    try {
      const interpreterRequired = Boolean(
        orderDetail?.planning_preparation?.interpreter_required,
      );
      await updateOrderPlanningPreparation(selectedOrderId, {
        preparation_documents_status: planningForm.preparationDocumentsStatus,
        interpreter_briefing_status: interpreterRequired
          ? planningForm.interpreterBriefingStatus
          : "not_needed",
      });
      triggerReload();
    } catch (error) {
      setPlanningError(
        error instanceof Error
          ? error.message
          : l("orders_error_update_planning"),
      );
    } finally {
      setPlanningBusy(false);
    }
  }

  async function handleSaveExecutionFlow() {
    if (!selectedOrderId || executionBusy || !executionDirty) return;
    if (orderStepsLocked) {
      setExecutionError(l("orders_steps_locked"));
      return;
    }

    setExecutionBusy(true);
    setExecutionError(null);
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
      setExecutionError(
        error instanceof Error
          ? error.message
          : l("orders_error_update_execution_flow"),
      );
    } finally {
      setExecutionBusy(false);
    }
  }

  async function handleSaveFollowupFlow() {
    if (!selectedOrderId || followupBusy || !followupDirty) return;
    if (orderStepsLocked) {
      setFollowupError(l("orders_steps_locked"));
      return;
    }

    setFollowupBusy(true);
    setFollowupError(null);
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
      // A milestone refused as completed (visit still open, date ahead)
      // comes back as a blocking reason of the follow-up section.
      const reason = error instanceof Error ? resolveOrderBlockingReason(error.message) : null;
      setFollowupError(
        reason
          ? l(reason.key, reason.values)
          : error instanceof Error
            ? error.message
            : l("orders_error_update_followup_flow"),
      );
    } finally {
      setFollowupBusy(false);
    }
  }

  async function handleAddLeistung(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();

    if (!selectedOrderId) {
      setLeistungError(l("orders_error_select_order_first"));
      return;
    }

    const quantity = Number(leistungForm.quantity.replace(",", "."));
    const unitPrice = parseMoneyInput(leistungForm.unitPrice);
    const vatRate = Number(leistungForm.vatRate.replace(",", "."));
    const plannedCost = partnerCostAmountsForSubmit(leistungForm.plannedPartnerCost);

    if (!leistungForm.description.trim()) {
      setLeistungError(l("orders_error_description_required"));
      return;
    }
    if (!Number.isFinite(quantity) || quantity <= 0) {
      setLeistungError(l("orders_error_quantity_positive"));
      return;
    }
    // Each refusal names its own rule: a negative price or a third decimal
    // is not "must be a number" (QA 2026-11-10, D-08).
    const unitPriceProblem = leistungUnitPriceProblem(leistungForm.unitPrice, lang);
    if (unitPriceProblem) {
      setLeistungError(unitPriceProblem);
      return;
    }
    const vatRateProblem = leistungVatRateProblem(leistungForm.vatRate, lang);
    if (vatRateProblem) {
      setLeistungError(vatRateProblem);
      return;
    }
    if (!plannedCost) {
      setLeistungError(partnerCostAmountsError(lang));
      return;
    }
    const discountPercent = parseDiscountPercent(leistungForm.discountPercent);
    if (discountPercent === null) {
      setLeistungError(lang === "de"
        ? "Rabatt: 0 bis 100 % mit höchstens zwei Nachkommastellen."
        : "Скидка: от 0 до 100 % с не более чем двумя знаками после запятой.");
      return;
    }

    setLeistungSaving(true);
    setLeistungError(null);
    try {
      // A signed order: the user can either add an operational service in
      // progress without resetting the signature (keeping the signed total
      // recorded next to the new total), or reset the order signatures.
      await withSignedTermsChoice((mode) => createOrderLeistung(selectedOrderId, {
        confirm_signature_reset: mode === "reset_signature",
        keep_signature: mode === "keep_signature",
        agency_service_id: optString(leistungForm.agencyServiceId),
        agency_service_price_version_id: optString(
          leistungForm.agencyServicePriceVersionId,
        ),
        description: leistungForm.description.trim(),
        quantity,
        unit_price: unitPrice,
        vat_rate: vatRate,
        discount_percent: leistungForm.isCostPassthrough ? 0 : discountPercent,
        planned_partner_cost_net: plannedCost.net,
        planned_partner_cost_vat: plannedCost.vat,
        planned_partner_cost_gross: plannedCost.gross,
        is_cost_passthrough: leistungForm.isCostPassthrough,
        tax_profile_id: optString(leistungForm.taxProfileId),
        provider_id: optString(leistungForm.providerId),
        doctor_id: optString(leistungForm.doctorId),
        external_document_id: optString(leistungForm.externalDocumentId),
        notes: optString(leistungForm.notes),
        source_medical_appointment_id: leistungAppointmentId ?? undefined,
      }), askSignedTermsServiceChoice);
      resetLeistungDialog(false);
      triggerReload();
    } catch (error) {
      // The server's refusals of a service line in the UI language (QA D-07).
      setLeistungError(
        error instanceof Error
          ? localizeLeistungServerError(error.message, lang)
          : l("orders_error_add_leistung"),
      );
    } finally {
      setLeistungSaving(false);
    }
  }

  function editLeistungPartnerCost(field: "net" | "vat" | "gross", value: string) {
    setLeistungForm((current) => ({
      ...current,
      plannedPartnerCost: editPartnerCostAmounts(current.plannedPartnerCost, field, value),
    }));
  }

  function editPlannedCostEditorAmount(field: "net" | "vat" | "gross", value: string) {
    setPlannedCostEditor((current) =>
      current
        ? { ...current, amounts: editPartnerCostAmounts(current.amounts, field, value) }
        : current,
    );
  }

  async function handlePlannedCostSave(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (plannedCostSaveInFlightRef.current || plannedCostSaving) return;
    if (!selectedOrderId || !plannedCostEditor) return;
    const amounts = partnerCostAmountsForSubmit(plannedCostEditor.amounts);
    if (!amounts) {
      setPlannedCostError(partnerCostAmountsError(lang));
      return;
    }
    if (!plannedCostEditor.reason.trim()) {
      setPlannedCostError(
        lang === "de"
          ? "Bitte geben Sie einen Grund für die Änderung an."
          : "Укажите причину изменения.",
      );
      return;
    }
    plannedCostSaveInFlightRef.current = true;
    setPlannedCostSaving(true);
    setPlannedCostError(null);
    try {
      await updateOrderLeistungPlannedCost(
        selectedOrderId,
        plannedCostEditor.leistungId,
        {
          request_id: plannedCostEditor.requestId,
          amount_net: amounts.net.toFixed(2),
          amount_vat: amounts.vat.toFixed(2),
          amount_gross: amounts.gross.toFixed(2),
          reason: plannedCostEditor.reason.trim(),
        },
      );
      setPlannedCostEditor(null);
      triggerReload();
    } catch (error) {
      setPlannedCostError(error instanceof Error ? error.message : String(error));
    } finally {
      plannedCostSaveInFlightRef.current = false;
      setPlannedCostSaving(false);
    }
  }

  // «Отметить как оказанную» asks for the day(s) and delivered quantity
  // (partial, excess, or multi-date split on unbilled planned lines).
  function handleDeliverLeistung(leistungId: string) {
    if (!selectedOrderId) return;
    const line = orderDetail?.leistungen?.find((item) => item.id === leistungId);
    setDeliverLeistungTarget({
      id: leistungId,
      name: line ? normalizeLeistungDescription(line.description) : "",
      plannedQuantity: line?.quantity,
      unitLabel: line?.agency_service_unit_label_snapshot ?? line?.agency_service_unit_label ?? null,
      unitPrice: line?.unit_price,
      currency: line?.currency || orderDetail?.currency || "EUR",
      // An over-delivery shows its effect on the contract sum (QA T3-13).
      vatRate: line?.vat_rate_snapshot ?? line?.vat_rate,
      discountPercent: line?.discount_percent,
      isCostPassthrough: line?.is_cost_passthrough ?? false,
      allowSplit: canSplitLeistungDelivery(line),
    });
  }

  async function handleApproveLeistung(leistungId: string) {
    if (!selectedOrderId) return;

    setApprovingLeistungId(leistungId);
    try {
      await approveOrderLeistung(selectedOrderId, leistungId);
      triggerReload();
    } catch (error) {
      setDetailError(
        error instanceof Error ? error.message : l("orders_error_approve_leistung"),
      );
    } finally {
      setApprovingLeistungId(null);
    }
  }

  async function handleGenerateServiceGroupLines(
    serviceGroupId: string,
    overrideDuplicates = false,
  ) {
    setGeneratingServiceGroupId(serviceGroupId);
    setServiceGroupsError(null);
    try {
      await withSignedTermsConfirmation((confirmSignatureReset) => (
        generateServiceGroupLines(serviceGroupId, overrideDuplicates, confirmSignatureReset)
      ), askSignedTermsChange);
      triggerReload();
    } catch (error) {
      setServiceGroupsError(
        error instanceof Error
          ? error.message
          : t.orders_service_group_lines_failed_generate,
      );
    } finally {
      setGeneratingServiceGroupId(null);
    }
  }

  async function handleCreateServiceGroup(input: CreateOrderServiceGroupInput) {
    if (!selectedOrderId) {
      setServiceGroupWizardError(l("orders_error_select_order_first"));
      return;
    }
    setServiceGroupCreating(true);
    setServiceGroupWizardError(null);
    try {
      await createOrderServiceGroup(selectedOrderId, input);
      triggerReload();
    } catch (error) {
      setServiceGroupWizardError(
        error instanceof Error
          ? error.message
          : t.orders_service_group_failed_create,
      );
      throw error;
    } finally {
      setServiceGroupCreating(false);
    }
  }

  async function handleCreateExternalInvoice(
    event: FormEvent<HTMLFormElement>,
  ) {
    event.preventDefault();
    if (createExternalInvoiceInFlightRef.current || externalInvoiceSaving || externalInvoiceParsing) {
      return;
    }
    if (!selectedOrderId) {
      setExternalInvoiceError(l("orders_error_select_order_first"));
      return;
    }
    if (externalInvoiceFile && !invoiceSourceCanSave(externalInvoiceFile, externalInvoicePreview)) {
      setExternalInvoiceError(
        lang === "de"
          ? "Die ausgewählte XML-Datei konnte nicht erfolgreich geprüft werden. Bitte Prüfung wiederholen oder eine andere Datei wählen."
          : "Выбранный XML-файл не прошёл проверку. Повторите проверку или выберите другой файл.",
      );
      return;
    }
    if (externalInvoiceFile && !detailPatientId) {
      setExternalInvoiceError(
        lang === "de"
          ? "Zum Anhängen einer Rechnungsdatei muss der Auftrag zuerst einem Patienten zugeordnet sein."
          : "Чтобы прикрепить файл счёта, заказ должен быть привязан к пациенту.",
      );
      return;
    }
    if (!externalInvoiceForm.externalInvoiceNumber.trim()) {
      setExternalInvoiceError(l("orders_error_external_invoice_number_required"));
      return;
    }
    // An order with pass-through lines: the supplier invoice names the
    // service it pays (owner 2026-11-30).
    if (supplierInvoiceServiceRequired(orderDetail?.leistungen) && !externalInvoiceForm.orderLeistungId) {
      setExternalInvoiceError(lang === "de"
        ? "Bitte die Leistung des Auftrags wählen, die diese Rechnung bezahlt."
        : "Выберите услугу заказа, которую оплачивает этот счёт.");
      return;
    }

    const amountNet = parseMoneyInput(externalInvoiceForm.amountNet);
    const amountVat = parseMoneyInput(externalInvoiceForm.amountVat);
    const amountGross = parseMoneyInput(externalInvoiceForm.amountGross);

    if (!externalInvoiceForm.amountGross.trim() || !Number.isFinite(amountGross) || amountGross < 0) {
      setExternalInvoiceError(l("orders_error_gross_amount_numeric"));
      return;
    }
    if (
      externalInvoiceForm.amountNet.trim() &&
      (!Number.isFinite(amountNet) || amountNet < 0)
    ) {
      setExternalInvoiceError(l("orders_error_net_amount_numeric"));
      return;
    }
    if (
      externalInvoiceForm.amountVat.trim() &&
      (!Number.isFinite(amountVat) || amountVat < 0)
    ) {
      setExternalInvoiceError(l("orders_error_vat_amount_numeric"));
      return;
    }
    // Due on or after the invoice date; the server refuses it too (QA T5-36).
    if (
      externalInvoiceForm.invoiceDate.trim() &&
      externalInvoiceForm.dueDate.trim() &&
      externalInvoiceForm.dueDate.trim() < externalInvoiceForm.invoiceDate.trim()
    ) {
      setExternalInvoiceError(
        lang === "de"
          ? "Das Fälligkeitsdatum darf nicht vor dem Rechnungsdatum liegen."
          : "Срок оплаты не может быть раньше даты счёта.",
      );
      return;
    }
    const normalizedNet = externalInvoiceForm.amountNet.trim() ? amountNet : 0;
    const normalizedVat = externalInvoiceForm.amountVat.trim() ? amountVat : 0;
    if (Math.abs(normalizedNet + normalizedVat - amountGross) > 0.005) {
      setExternalInvoiceError(
        lang === "de"
          ? "Bruttobetrag muss dem Nettobetrag zuzüglich Mehrwertsteuer entsprechen."
          : "Сумма с налогом должна быть равна сумме без налога плюс налог.",
      );
      return;
    }

    createExternalInvoiceInFlightRef.current = true;
    setExternalInvoiceSaving(true);
    setExternalInvoiceError(null);
    try {
      let sourceDocumentId =
        externalInvoiceFile && externalInvoiceSourceDocOrderIdRef.current === selectedOrderId
          ? externalInvoiceSourceDocIdRef.current
          : null;
      if (externalInvoiceFile && !sourceDocumentId && detailPatientId) {
        const uploadFields = buildOrderExternalInvoiceUploadFields(
          externalInvoiceForm,
          providers,
          externalInvoiceSupplierName,
        );
        const uploaded = await uploadInvoiceSource(
          externalInvoiceFile,
          "patient_order",
          detailPatientId,
          selectedOrderId,
          uploadFields,
        );
        if (!externalInvoiceMountedRef.current) {
          void discardInvoiceImportSource(uploaded.id).catch(() => {});
          return;
        }
        sourceDocumentId = uploaded.id;
        externalInvoiceSourceDocIdRef.current = uploaded.id;
        externalInvoiceSourceDocOrderIdRef.current = selectedOrderId;
      }

      const supplierName = resolveExternalInvoiceSupplierName(
        externalInvoiceForm,
        externalInvoiceSupplierName,
      );
      const created = await apiFetch<{ id?: string }>(
        `/orders/${selectedOrderId}/external-invoices`,
        {
          method: "POST",
          body: JSON.stringify({
            provider_id: optString(externalInvoiceForm.providerId),
            supplier_name: supplierName,
            source_document_id: sourceDocumentId,
            order_leistung_id: optString(externalInvoiceForm.orderLeistungId),
            external_invoice_number:
              externalInvoiceForm.externalInvoiceNumber.trim(),
            invoice_date: optString(externalInvoiceForm.invoiceDate),
            due_date: optString(externalInvoiceForm.dueDate),
            amount_net: normalizedNet,
            amount_vat: normalizedVat,
            amount_gross: amountGross,
            currency: optString(externalInvoiceForm.currency) ?? "EUR",
            status: externalInvoiceForm.status,
            paid_by: externalInvoiceForm.paidBy,
            service_delivered: externalInvoiceForm.serviceDelivered,
            notes: optString(externalInvoiceForm.notes),
          }),
        },
      );
      // Mark uploaded source document committed before resetting the dialog so cleanup won't delete it.
      externalInvoiceSourceDocIdRef.current = null;
      externalInvoiceSourceDocOrderIdRef.current = null;
      const appointmentIdToLink = pendingInvoiceAppointmentId;
      if (appointmentIdToLink && created?.id) {
        try {
          await apiFetch(
            `/orders/${selectedOrderId}/external-invoices/${created.id}/appointments`,
            {
              method: "POST",
              body: JSON.stringify({ appointment_ids: [appointmentIdToLink] }),
            },
          );
        } catch {
          toast.warning(
            lang === "de"
              ? "Rechnung wurde erfasst, konnte dem Termin aber nicht automatisch zugeordnet werden. Bitte im Bereich „Termine & Durchführung“ manuell zuordnen."
              : "Счёт сохранён, но не удалось автоматически привязать его к визиту. Привяжите его вручную в блоке «Визиты и исполнение».",
          );
        }
      }
      createExternalInvoiceInFlightRef.current = false;
      resetExternalInvoiceDialog(false);
      triggerReload();
    } catch (error) {
      // The server reason in RU/DE when it has a translation (QA T5-36).
      setExternalInvoiceError(
        localizeInvoiceError(error, lang, l("orders_error_create_external_invoice")),
      );
    } finally {
      createExternalInvoiceInFlightRef.current = false;
      setExternalInvoiceSaving(false);
    }
  }

  async function handleUpdateExternalInvoiceStatus(
    externalInvoiceId: string,
    status: ExternalInvoiceStatus,
    paidBy?: ExternalInvoicePaidBy,
  ) {
    if (
      !selectedOrderId
      || externalInvoiceStatusInFlightRef.current
      || externalInvoiceUpdatingId !== null
    ) return;

    externalInvoiceStatusInFlightRef.current = true;
    setExternalInvoiceUpdatingId(externalInvoiceId);
    setDetailError(null);
    try {
      if (status === "paid" && paidBy === "patient") {
        // The patient-payment route keeps the payment journal and its date.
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
      setDetailError(
        message.includes("allocations of this supplier invoice before cancelling")
          ? l("orders_external_invoice_cancel_allocations_first")
          : supplierInvoiceServiceRequiredText(error, lang) ?? (message || l("orders_error_update_external_invoice")),
      );
    } finally {
      externalInvoiceStatusInFlightRef.current = false;
      setExternalInvoiceUpdatingId(null);
    }
  }

  async function handleMarkExternalInvoiceDelivered(externalInvoiceId: string) {
    if (!selectedOrderId) return;
    setExternalInvoiceUpdatingId(externalInvoiceId);
    setDetailError(null);
    try {
      await updateExternalInvoice(selectedOrderId, externalInvoiceId, {
        service_delivered: true,
      });
      triggerReload();
    } catch (error) {
      setDetailError(
        supplierInvoiceServiceRequiredText(error, lang) ?? (error instanceof Error
          ? error.message
          : l("orders_error_update_external_invoice")),
      );
    } finally {
      setExternalInvoiceUpdatingId(null);
    }
  }

  async function handleExternalInvoiceServiceChange(
    externalInvoiceId: string,
    orderLeistungId: string,
  ) {
    if (!selectedOrderId) return;
    setExternalInvoiceUpdatingId(externalInvoiceId);
    setDetailError(null);
    try {
      await updateExternalInvoice(selectedOrderId, externalInvoiceId, orderLeistungId
        ? { order_leistung_id: orderLeistungId }
        : { clear_order_leistung: true });
      triggerReload();
    } catch (error) {
      setDetailError(supplierInvoiceServiceRequiredText(error, lang) ?? (error instanceof Error ? error.message : String(error)));
    } finally {
      setExternalInvoiceUpdatingId(null);
    }
  }

  async function handleAddWorkflowItem(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!selectedOrderId || !workflowForm.itemText.trim()) {
      setWorkflowCreateError(l("orders_error_checklist_item_text_required"));
      return;
    }

    setWorkflowBusy(true);
    setWorkflowCreateError(null);
    try {
      await createWorkflowChecklistItem(selectedOrderId, {
        item_text: workflowForm.itemText.trim(),
        owner_user_id: optString(workflowForm.ownerUserId),
        priority: workflowForm.priority,
        due_date: workflowForm.dueDate
          ? berlinLocalInputToIso(workflowForm.dueDate)
          : null,
      });
      setWorkflowForm((current) => ({
        ...blankWorkflowChecklistForm(),
        ownerUserId: current.ownerUserId,
      }));
      setWorkflowCreateOpen(false);
      triggerReload();
    } catch (error) {
      setWorkflowCreateError(
        workflowChecklistErrorText(error, {
          fallback: l("orders_error_create_checklist_item"),
          forbidden: l("orders_checklist_action_forbidden"),
        }),
      );
    } finally {
      setWorkflowBusy(false);
    }
  }

  async function handleCompleteWorkflowItem(itemId: string) {
    await changeWorkflowItem(() => completeWorkflowChecklistItem(selectedOrderId!, itemId));
  }

  async function handleWorkflowItemNotRequired(itemId: string) {
    await changeWorkflowItem(() =>
      markWorkflowChecklistItemNotRequired(selectedOrderId!, itemId),
    );
  }

  async function handleReopenWorkflowItem(itemId: string) {
    await changeWorkflowItem(() => reopenWorkflowChecklistItem(selectedOrderId!, itemId));
  }

  async function changeWorkflowItem(action: () => Promise<unknown>) {
    if (!selectedOrderId) return;

    setWorkflowBusy(true);
    setDetailError(null);
    try {
      await action();
      triggerReload();
    } catch (error) {
      setDetailError(
        workflowChecklistErrorText(error, {
          fallback: l("orders_error_complete_checklist_item"),
          forbidden: l("orders_checklist_action_forbidden"),
        }),
      );
    } finally {
      setWorkflowBusy(false);
    }
  }

  // A new transit line while receipts of the order are already re-billed:
  // the same cost may be billed twice (owner 2026-11-12, C-2). Warning only.
  const transitRebilledReceipts = useOrderRebilledReceipts({
    patientId: orderDetail?.patient_id,
    orderId: selectedOrderId,
    enabled: leistungOpen && leistungForm.isCostPassthrough && hasCapability(user, "invoices.view"),
  });

  if (!permissions.canViewPage) {
    return (
      <EmptyState title={tx.orders_title} description={tx.orders_subtitle} />
    );
  }

  const assignedToMe = searchParams.get("assigned") === "me";
  const anyQuickFilterActive =
    assignedToMe ||
    filters.search.trim() !== "" ||
    filters.phase !== "" ||
    filters.status !== "" ||
    filters.patientId !== "" ||
    filters.providerId !== "" ||
    filters.providerTaxonomyNodeId !== "" ||
    filters.doctorId !== "";
  const providerFiltersCount = [
    filters.providerId,
    filters.providerTaxonomyNodeId,
    filters.doctorId,
  ].filter(Boolean).length;
  const providerFiltersShown = moreFiltersOpen || providerFiltersCount > 0;
  const detailPatientId = orderDetail?.patient_id || null;
  const transitRebilledWarning = leistungForm.isCostPassthrough
    ? transitLineRebilledWarning(lang, [leistungForm.description], transitRebilledReceipts)
    : null;
  const detailLeadId =
    orderDetail?.lead_id || orderDetail?.source_lead_id || null;
  const detailLeadLabel = lang === "de" ? "Lead" : "Лид";
  const detailSubjectLabel = detailPatientId
    ? t.orders_patient
    : detailLeadId
      ? detailLeadLabel
      : t.orders_patient;
  const detailSubjectName =
    orderDetail?.patient_name?.trim() || tx.common_not_set;
  const detailSubjectReference = detailPatientId
    ? orderDetail?.patient_pid?.trim() || ""
    : detailLeadId
      ? detailLeadLabel
      : "";
  const detailLeadHref = detailLeadId
    ? `/leads?lead=${encodeURIComponent(detailLeadId)}`
    : "";
  const detailSubjectHref = detailPatientId
    ? `/patients/${detailPatientId}?tab=orders`
    : detailLeadHref;
  const detailPatientQuery = detailPatientId
    ? `&patient=${encodeURIComponent(detailPatientId)}`
    : "";
  const detailOrderHref = orderDetail
    ? `order=${encodeURIComponent(orderDetail.id)}`
    : "";
  const detailAppointmentsHref = orderDetail
    ? `/appointments?${detailOrderHref}${detailPatientQuery}&return_to=${encodeURIComponent(
        buildOrderWorkspaceHref(orderDetail.id, activeOrderSection, patientContextId),
      )}`
    : "";
  // A new appointment belongs to a patient, so a lead's order plans none yet.
  const detailNewAppointmentHref =
    orderDetail && detailPatientId && !orderStepsLocked && hasCapability(user, "appointments.edit")
      ? `${detailAppointmentsHref}&create=1`
      : "";
  // Showing the plan to the patient is the planners' step (CEO, patient
  // manager), as on the server (owner decision 2026-11-02).
  const canReleaseOrderPlan = Boolean(
    detailNewAppointmentHref && (user?.role === "ceo" || user?.role === "patient_manager"),
  );
  // A lead's order has no patient yet: CEO and PM lay the visits out on
  // the grid as a draft (owner 2026-11-13).
  const canDraftOrderPlan = Boolean(
    orderDetail &&
      !detailPatientId &&
      detailLeadId &&
      !orderStepsLocked &&
      (user?.role === "ceo" || user?.role === "patient_manager"),
  );
  // The same condition as inside OrderInterpretersByDay.
  const interpretersByDayShown = Boolean(
    detailPatientId && hasCapability(user, "appointments.assign_interpreter"),
  );
  const detailDocumentsHref = orderDetail
    ? `/documents?${detailOrderHref}${detailPatientQuery}`
    : "";
  const detailInvoicesHref = orderDetail
    ? `/invoices?${detailOrderHref}${detailPatientQuery}`
    : "";
  const detailRequiresPatient = Boolean(
    orderDetail && !detailPatientId && detailLeadId,
  );
  const workflowPatientRequired =
    workflowChecklist?.blocked_reason === "patient_required" ||
    detailRequiresPatient;

  return (
    <div ref={orderWorkspaceTopRef} className={cn("order-workspace space-y-2", isOrderRouteDetail && "min-h-0")}>
      {isOrderRouteDetail ? <OrderWorkspaceNav mobile /> : null}
      {!isOrderRouteDetail ? (
        <>
      <PageHeader
        title={t.orders_title}
        description={t.orders_subtitle}
        actions={
          <>
            {permissions.canCreate ? (
              <Button
                type="button"
                className="h-9 rounded-lg px-3.5"
                onClick={openCreateDialog}
              >
                <Plus className="size-4" />
                {t.orders_new_button}
              </Button>
            ) : null}
          </>
        }
      />

      {canViewDebt && (Boolean(debtQueueError) || debtQueue.length > 0) ? (
        <section className="rounded-lg border border-border/70 bg-card p-5">
          <div className="flex flex-col gap-3 lg:flex-row lg:items-start lg:justify-between">
            <div>
              <h2 className={cn(tokens.text.sectionTitle, "flex flex-wrap items-center gap-2")}>
                <SectionHeading icon={ShieldAlert}>{l("orders_orders_blocked_by_overdue_receivables_or_an_open_debt_wo")}</SectionHeading>
                <Badge variant="outline" className="rounded-full border-rose-200 bg-rose-50 text-rose-700">
                  {debtQueue.length}
                </Badge>
              </h2>
            </div>
          </div>

          <div className="mt-4">
            {debtQueueError ? (
              <div className="rounded-xl border border-rose-200 bg-rose-50 px-4 py-3 text-sm text-rose-700">
                {debtQueueError}
              </div>
            ) : debtQueueLoading ? (
              <div className="flex items-center gap-2 rounded-xl border border-border/70 bg-muted/20 px-4 py-5 text-sm text-muted-foreground">
                <LoaderCircle className="size-4 animate-spin" />
                {l("orders_debt_management_queue_wird_geladen")}
              </div>
            ) : (
              <ul className="divide-y divide-border/60 overflow-hidden rounded-lg border border-border/70">
                {debtQueue.slice(0, 6).map((item) => (
                  <li key={item.order_id}>
                    <button
                      type="button"
                      onClick={() => openOrder(item.order_id)}
                      className="flex w-full min-w-0 flex-wrap items-center gap-x-4 gap-y-1 px-4 py-2.5 text-left transition-colors hover:bg-muted/40 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
                    >
                      <span className="font-mono text-xs font-semibold text-foreground">
                        {item.order_number}
                      </span>
                      <span className="min-w-0 max-w-full truncate text-sm font-medium text-foreground">
                        {item.patient_name}
                      </span>
                      <Badge
                        variant="outline"
                        className={cn("rounded-full", statusClassName(item.effective_status))}
                      >
                        {debtStatusLabel(item.effective_status)}
                      </Badge>
                      <span className="hidden min-w-0 flex-1 truncate text-xs text-muted-foreground xl:inline">
                        {debtBlockingReasonLabel(
                          item.effective_status,
                          item.overdue_invoice_count,
                        )}
                      </span>
                      <span className="ml-auto flex flex-wrap items-center gap-x-4 gap-y-1 text-xs">
                        <span className="whitespace-nowrap">
                          <span className="text-muted-foreground">{l("orders_open_balance")}: </span>
                          <span className="font-mono font-semibold tabular-nums text-foreground">
                            {formatMoney(item.outstanding_balance)}
                          </span>
                        </span>
                        <span className="whitespace-nowrap">
                          <span className="text-muted-foreground">{l("orders_overdue_balance")}: </span>
                          <span className="font-mono font-semibold tabular-nums text-rose-600">
                            {formatMoney(item.overdue_balance)}
                          </span>
                        </span>
                        <ChevronRight className="size-4 shrink-0 text-muted-foreground" />
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>
        </section>
      ) : null}

      <div>
        {listError ? (
          <div className="mb-3 rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-sm text-rose-700">
            {listError}
          </div>
        ) : null}
        <DataTableSurface
          rows={orders}
          pagination={{pageSize: ORDER_PAGE_SIZE, resetKey: orderPaginationResetKey}}
          columns={orderTableColumns}
          rowId={(row) => row.id}
          defaultDensity="compact"
          defaultFrozenColumns={ORDER_DEFAULT_FROZEN_COLUMNS}
          dictionary={tx}
          groupLabels={orderColumnGroupLabels}
          loading={loading}
          maxFrozenColumns={ORDER_MAX_FROZEN_COLUMNS}
          mobilePrimaryColumnId="order_number"
          mobileDetailColumnIds={
            permissions.readsOnlyOrderPart
              ? ["patient", "phase", "status", "created_at"]
              : ["patient", "total_estimated", "phase", "status", "created_at"]
          }
          toolbarClassName="items-end gap-2.5 bg-muted/[0.14] px-4 py-3 sm:flex-wrap sm:overflow-x-visible"
          toolbarStart={
            <div className="flex min-w-0 flex-1 flex-wrap items-end gap-x-2 gap-y-2.5 max-sm:basis-full">
              <ToolbarField label={t.common_search} className="w-full min-w-0 flex-1 max-sm:basis-full sm:w-auto sm:min-w-[200px] sm:max-w-xs">
                <div className="relative">
                  <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
                  <Input
                    id="orders-search"
                    value={filters.search}
                    data-readonly="exempt"
                    onChange={(event) => {
                      // Read the value now: the reducer runs the updater later,
                      // and a controlled input must update synchronously.
                      // deferredSearch already keeps the list fetch off the
                      // typing path.
                      const search = event.target.value;
                      setFilters((current) => ({ ...current, search }));
                    }}
                    onKeyDown={(event) => {
                      if (event.key === "Escape") {
                        setFilters((current) => ({ ...current, search: "" }));
                        (event.target as HTMLInputElement).blur();
                      }
                    }}
                    placeholder={t.search_placeholder}
                    className={cn(shellInputClassName, "h-9 rounded-md bg-field pl-8 text-base pointer-coarse:text-base lg:h-8 lg:text-xs")}
                  />
                </div>
              </ToolbarField>

              <ToolbarField label={t.orders_patient} className="w-full min-w-0 flex-1 max-sm:basis-full sm:w-auto sm:min-w-[180px] sm:max-w-[260px]">
                <NativeComboboxSelect
                  value={filters.patientId || "__all__"}
                  onChange={(event) => {
                    const patientId = event.target.value && event.target.value !== "__all__" ? event.target.value : "";
                    setFilters((current) => ({ ...current, patientId }));
                    syncQuery({ patient: patientId || null });
                  }}
                  className={cn(selectClassName, "min-h-9 w-full rounded-md bg-field text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
                >
                  <option value="__all__">{t.orders_all_patients}</option>
                  {patients.map((patient) => (
                    <option key={patient.id} value={patient.id}>
                      {patientLabel(patient, t.orders_patient_fallback)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </ToolbarField>

              <ToolbarField label={t.orders_phase} className="w-full max-sm:flex-1 max-sm:basis-[40%] sm:w-[160px]">
                <NativeComboboxSelect
                  value={filters.phase || "__all__"}
                  onChange={(event) =>
                    setFilters((current) => ({
                      ...current,
                      phase:
                        event.target.value && event.target.value !== "__all__"
                          ? event.target.value
                          : "",
                    }))
                  }
                  className={cn(selectClassName, "min-h-9 w-full rounded-md bg-field text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
                >
                  <option value="__all__">{t.orders_phase}</option>
                  {ORDER_PHASES.map((phase) => (
                    <option key={phase} value={phase}>
                      {phaseLabel(phase)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </ToolbarField>

              <ToolbarField label={t.users_status} className="w-full max-sm:flex-1 max-sm:basis-[40%] sm:w-[140px]">
                <NativeComboboxSelect
                  value={filters.status || "__all__"}
                  onChange={(event) =>
                    setFilters((current) => ({
                      ...current,
                      status:
                        event.target.value && event.target.value !== "__all__"
                          ? event.target.value
                          : "",
                    }))
                  }
                  className={cn(selectClassName, "min-h-9 w-full rounded-md bg-field text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
                >
                  <option value="__all__">{t.users_status}</option>
                  {ORDER_STATUSES.map((status) => (
                    <option key={status} value={status}>
                      {orderStatusLabel(status)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </ToolbarField>

              {permissions.readsOnlyOrderPart ? null : (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  aria-expanded={providerFiltersShown}
                  className="min-h-9 rounded-md bg-field px-2.5 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                  onClick={() => setMoreFiltersOpen((open) => !open)}
                >
                  <SlidersHorizontal className="size-3.5" />
                  {lang === "de" ? "Anbieter und Arzt" : "Провайдер и врач"}
                  {providerFiltersCount > 0 ? (
                    <Badge
                      variant="outline"
                      className="rounded-full border-orange-300 bg-orange-50 px-1.5 py-0 text-[10px] text-orange-900"
                    >
                      {providerFiltersCount}
                    </Badge>
                  ) : null}
                  <ChevronDown
                    className={cn(
                      "size-3.5 transition-transform",
                      providerFiltersShown && "rotate-180",
                    )}
                  />
                </Button>
              )}
              <div className="flex flex-wrap items-center gap-1.5">
                  {assignedToMe ? (
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      className="min-h-9 rounded-md bg-field px-2.5 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                      data-testid="orders-assigned-to-me-filter"
                      title={lang === "de" ? "Filter entfernen" : "Снять фильтр"}
                      onClick={() => syncQuery({ assigned: null })}
                    >
                      {lang === "de" ? "Nur meine Patienten" : "Только мои пациенты"}
                      <X className="size-3.5" />
                    </Button>
                  ) : null}
                  <Button
                    type="button"
                    variant="outline"
                    size="icon-sm"
                    className="size-9 shrink-0 rounded-md bg-field pointer-coarse:size-11 lg:pointer-fine:size-8"
                    title={t.orders_refresh}
                    aria-label={t.orders_refresh}
                    onClick={triggerReload}
                  >
                    <RefreshCw className={cn("size-3.5", loading && "animate-spin")} />
                  </Button>
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    className="min-h-9 rounded-md bg-field px-2.5 pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                    disabled={!anyQuickFilterActive}
                    onClick={() => {
                      setFilters(DEFAULT_FILTERS);
                      syncQuery({
                        assigned: null,
                        status: null,
                        patient: null,
                        taxonomy: null,
                        provider: null,
                        doctor: null,
                        order: null,
                      });
                    }}
                  >
                    <X className="size-3.5" />
                    {t.common_reset}
                  </Button>
                </div>
            </div>
          }
          toolbarAfter={
            !permissions.readsOnlyOrderPart && providerFiltersShown ? (
              <div className="flex flex-wrap items-end gap-x-2 gap-y-2.5 border-b border-border/70 bg-muted/[0.14] px-4 pb-3 pt-1">
              <ToolbarField
                label={`${t.common_provider} / ${t.providers_category}`}
                className="w-full min-w-0 flex-1 sm:min-w-[260px] lg:max-w-2xl"
              >
                <ProviderSelectWithTaxonomyFilter
                  value={filters.providerId}
                  data-readonly="exempt"
                  providers={providers}
                  taxonomyNodes={taxonomyNodes}
                  taxonomyValue={filters.providerTaxonomyNodeId}
                  providerPlaceholder={t.common_provider}
                  taxonomyPlaceholder={t.providers_category}
                  taxonomyAllLabel={t.providers_category}
                  containerClassName="grid w-full grid-cols-1 gap-2 sm:grid-cols-2"
                  taxonomySelectClassName={cn(selectClassName, "min-h-9 min-w-0 rounded-md bg-field text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
                  providerSelectClassName={cn(selectClassName, "min-h-9 min-w-0 rounded-md bg-field text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
                  providerLabel={(provider) =>
                    `${provider.name}${provider.address_city ? ` (${provider.address_city})` : ""}`
                  }
                  onTaxonomyChange={(providerTaxonomyNodeId) => {
                    setFilters((current) => ({
                      ...current,
                      providerTaxonomyNodeId,
                    }));
                    syncQuery({ taxonomy: providerTaxonomyNodeId || null });
                  }}
                  onChange={(providerId) => {
                    setFilters((current) => ({
                      ...current,
                      providerId,
                      doctorId: "",
                    }));
                    syncQuery({ provider: providerId || null, doctor: null });
                  }}
                />
              </ToolbarField>

              <ToolbarField label={t.orders_filter_doctor} className="w-full min-w-0 flex-1 sm:min-w-[200px] lg:max-w-xs">
                <NativeComboboxSelect
                  value={filters.doctorId || "__all__"}
                  onChange={(event) => {
                    const doctorId = event.target.value && event.target.value !== "__all__" ? event.target.value : "";
                    setFilters((current) => ({ ...current, doctorId }));
                    syncQuery({ doctor: doctorId || null });
                  }}
                  disabled={!filters.providerId}
                  className={cn(selectClassName, "min-h-9 w-full rounded-md bg-field text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0")}
                >
                  <option value="__all__">{t.orders_filter_doctor}</option>
                  {filterDoctorOptions.map((doctor) => (
                    <option key={doctor.id} value={doctor.id}>
                      {doctor.name}
                      {doctorSpecialtyLabel(doctor, lang) ? ` (${doctorSpecialtyLabel(doctor, lang)})` : ""}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </ToolbarField>

              </div>
            ) : undefined
          }
          activeRowId={selectedOrderId}
          onRowClick={(row) => openOrder(row.id)}
          rowAccent={(row) => {
            if (row.id === selectedOrderId) return "bg-sky-500";
            if (row.status === "cancelled") return "bg-rose-500";
            if (row.status === "completed") return "bg-emerald-500";
            if (row.phase === "execution") return "bg-amber-500";
            return null;
          }}
          emptyState={
            <EmptyState
              title={lang === "de" ? "Keine Aufträge gefunden" : "Заказы не найдены"}
              description={anyQuickFilterActive
                ? (lang === "de" ? "Für die ausgewählten Filter gibt es keine Aufträge. Ändern Sie die Filter oder setzen Sie sie zurück." : "По выбранным фильтрам заказов нет. Измените или сбросьте фильтры.")
                : tx.orders_subtitle}
              action={
                permissions.canCreate ? (
                  <Button
                    type="button"
                    className="h-9 rounded-lg px-3.5"
                    onClick={openCreateDialog}
                  >
                    <Plus className="size-4" />
                    {t.orders_new_button}
                  </Button>
                ) : undefined
              }
            />
          }
        />
      </div>
        </>
      ) : null}

      <Sheet
        dirty={packageCoverageDirty || planningDirty || executionDirty || followupDirty}
        open={!isOrderRouteDetail && Boolean(selectedOrderId)}
        onOpenChange={(open) => {
          if (!open) {
            closeOrderWorkspace();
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
            description={l("orders_vollstandige_operative_sicht_auf_den_aktuellen_auftrag_i")}
            bodyClassName={isOrderRouteDetail ? "p-0" : undefined}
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
                  <span>{l(detailDraftTarget.labelKey)}</span>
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
              <ScopedOrderDetail
                detail={orderDetail}
                lang={lang}
                subjectName={detailSubjectName}
                phaseLabel={phaseLabel}
                statusLabel={orderStatusLabel}
                lineStatusLabel={leistungStatusLabel}
                formatDate={formatDateOnlyLabel}
                viewerRole={user?.role}
                onDeliverLine={(lineId) => void handleDeliverLeistung(lineId)}
                deliveringLineId={approvingLeistungId}
                error={detailError}
              />
            ) : (
              <div className="min-w-0 space-y-2 rounded-xl">
                {detailError ? <Banner tone="error" withIcon>{detailError}</Banner> : null}
                {orderDetail.cancellation_reason === "contract_terminated" ? (
                  <OrderTerminationBanner
                    orderId={orderDetail.id}
                    patientId={orderDetail.patient_id}
                    lang={lang}
                  />
                ) : orderDetail.status === "cancelled" ? (
                  <OrderCancellationBanner
                    reason={orderDetail.cancellation?.reason ?? orderDetail.cancellation_reason ?? null}
                    cancelledAtLabel={
                      orderDetail.cancelled_at
                        ? formatDateTimeLabel(orderDetail.cancelled_at) +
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
                ) : null}
                {orderDetail.status === "cancelled"
                  && orderDetail.cancellation_reason !== "contract_terminated"
                  && orderDetail.termination_settlement ? (
                    <OrderTerminationBanner
                      orderId={orderDetail.id}
                      patientId={orderDetail.patient_id}
                      lang={lang}
                      cancelledByHand
                    />
                  ) : null}
                {/* Staff only: the sanctions gate holds new work on this order. The
                    same neutral text as the refused action, no names or reasons (QA C2-07). */}
                {orderDetail.sanctions_hold && orderDetail.status !== "cancelled" ? (
                  <div data-testid="order-sanctions-hold">
                    <Banner tone="warning" withIcon>
                      {l(`api_${orderDetail.sanctions_hold}`)}
                    </Banner>
                  </div>
                ) : null}
                <OrderCommandHeader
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
                  documentsLabel={l("orders_dokumente")}
                  totalServicesCount={leistungMetrics.total}
                  orderNextStep={orderNextStep}
                  orderNextStepReasons={orderNextStepReasons}
                  orderNextStepBlocked={orderNextStepBlocked}
                  nextLifecycleTransitionBlocked={Boolean(nextLifecycleTransition?.blocked)}
                  phaseSaving={phaseSaving}
                  statusSaving={statusSaving}
                  phaseError={phaseError}
                  statusError={statusError}
                  orderStatusLabel={orderStatusLabel}
                  phaseLabel={phaseLabel}
                  localizedBlockingReason={localizedBlockingReason}
                  formatMoney={formatMoney}
                  formatDateTimeLabel={formatDateTimeLabel}
                  onAdvancePhase={() => void handleAdvancePhase()}
                  onOrderStatusChange={(nextStatus) =>
                    void handleOrderStatusChange(nextStatus)
                  }
                  onOpenSection={(section, sub) =>
                    staffGo(
                      buildOrderWorkspaceHref(
                        orderDetail.id,
                        section,
                        patientContextId,
                        "",
                        { sub },
                      ),
                    )
                  }
                  onOpenNextSteps={() => {
                    scrollToOrderAnchor(ORDER_NEXT_STEPS_ANCHOR_ID);
                    if (activeOrderSection !== "overview") {
                      staffGo(
                        buildOrderWorkspaceHref(orderDetail.id, "overview", patientContextId),
                      );
                    }
                  }}
                  onDocumentsChanged={() => {
                    clearApiCache(`/documents?order_id=${orderDetail.id}`);
                    triggerReload();
                  }}
                />
                <div ref={orderSectionAnchorRef} className="absolute h-0 scroll-mt-2" />
                {shouldRenderOrderSection("overview") ? (
                  <>
                    {/* The phases and the open items, once (owner 2026-12-10, QA T8-28). */}
                    {!permissions.readsOnlyOrderPart ? (
                      <OrderNextStepsCard
                        orderDetail={orderDetail}
                        lang={lang}
                        orderNextStep={orderNextStep}
                        orderNextStepReasons={orderNextStepReasons}
                        orderNextStepBlocked={orderNextStepBlocked}
                        phaseLabel={phaseLabel}
                        localizedBlockingReason={localizedBlockingReason}
                        onOpenSection={(section) =>
                          staffGo(
                            buildOrderWorkspaceHref(orderDetail.id, section, patientContextId),
                          )
                        }
                        onOpenBlocker={(reason) => {
                          if (
                            (isOverageDeclineBlockingReason(reason) ||
                              isPendingOverageBlockingReason(reason)) &&
                            detailPatientId
                          ) {
                            staffGo(`/patients/${detailPatientId}?tab=invoices`);
                            return;
                          }
                          const targetSection = orderBlockingReasonSection(reason);
                          const targetSub = orderBlockingReasonSubTab(reason);
                          const targetStep = orderBlockingReasonPlanningStep(reason);
                          const targetAnchor =
                            orderBlockingReasonAnchor(reason) ??
                            (targetSection === "overview" && reason !== SIGNATURE_RESET_REASON
                              ? READINESS_GATES_ANCHOR_ID
                              : null);
                          if (targetAnchor) {
                            scrollToOrderAnchor(targetAnchor);
                          }
                          staffGo(
                            buildOrderWorkspaceHref(
                              orderDetail.id,
                              targetSection,
                              patientContextId,
                              "",
                              { sub: targetSub, step: targetStep },
                            ),
                          );
                        }}
                      />
                    ) : null}
                    <OrderKeyValueCard
                      icon={ClipboardList}
                      title={lang === "de" ? "Auftrag auf einen Blick" : "Главное о заказе"}
                      testId="order-overview-card"
                      action={orderNeedSummary.interpreterRequired ? (
                        <StatusBadge tone="warning">
                          {lang === "de" ? "Dolmetscher erforderlich" : "Нужен переводчик"}
                        </StatusBadge>
                      ) : null}
                    >
                      <OrderKeyValueRow label={lang === "de" ? "Hauptanliegen" : "Основная потребность"}>
                        {orderNeedSummary.primaryNeed || tx.common_not_set}
                      </OrderKeyValueRow>
                      {orderNeedSummary.services.map((service, index) => (
                        <OrderKeyValueRow
                          key={`${service.name}-${index}`}
                          label={index === 0 ? (lang === "de" ? "Gewünschte Leistungen" : "Запрошенные услуги") : ""}
                        >
                          <span className="grid grid-cols-[1.25rem_minmax(0,1fr)] gap-1">
                            <span className="pt-px font-mono text-[11px] text-muted-foreground">{index + 1}</span>
                            <span className="min-w-0">
                              <span className="block">{localizeOrderNeedLabel(service.name, lang)}</span>
                              {service.note ? (
                                <span className="mt-0.5 block whitespace-pre-line text-xs font-normal leading-5 text-muted-foreground">
                                  {service.note}
                                </span>
                              ) : null}
                            </span>
                          </span>
                        </OrderKeyValueRow>
                      ))}
                      {orderNeedSummary.facts.map((fact) => (
                        <OrderKeyValueRow key={`${fact.label}-${fact.value}`} label={localizeOrderNeedLabel(fact.label, lang)}>
                          {fact.value}
                        </OrderKeyValueRow>
                      ))}
                      {orderNeedSummary.additionalNotes.map((note, index) => (
                        <OrderKeyValueRow
                          key={`${note}-${index}`}
                          label={index === 0 ? (lang === "de" ? "Hinweise" : "Примечания") : ""}
                        >
                          <span className="whitespace-pre-line font-normal">{note}</span>
                        </OrderKeyValueRow>
                      ))}
                      <OrderKeyValueRow label={lang === "de" ? "Erstellt" : "Создан"}>
                        {formatDateTimeLabel(orderDetail.created_at)}
                      </OrderKeyValueRow>
                      <OrderKeyValueRow label={lang === "de" ? "Leistungsfortschritt" : "Состояние услуг"}>
                        {l("orders_leistung_metrics_summary", {
                          count: leistungMetrics.total,
                          total: leistungMetrics.total,
                          delivered: leistungMetrics.delivered,
                          approved: leistungMetrics.approved,
                        })}
                      </OrderKeyValueRow>
                      {(() => {
                        // The version the client signed (QA C3-01).
                        const note = clientSignatureNote(
                          orderDetail.client_signature,
                          Boolean(orderDetail.signed_patient),
                          orderDetail.total_estimated,
                          orderDetail.currency,
                          sumDeliveredLeistungGross(orderDetail.leistungen),
                        );
                        // While an outdated Einzelauftrag is shown in the
                        // «Устарел» banner above, suppress the duplicate card;
                        // once v2 is regenerated (current, unsigned), keep the
                        // signing reminder visible so v2 is not forgotten.
                        const singleOrderCovered = Boolean(orderDetail.patient_id) && orderDocuments.some(
                          (document) => document.order_id === orderDetail.id
                            && document.generated_template_id === "single_order"
                            && isOutdatedCurrentVersion(document),
                        );
                        if (note?.tone === "warning" && singleOrderCovered) return null;
                        return note ? (
                          <div className="space-y-2 px-3.5 py-2.5">
                            <p
                              data-testid="order-client-signed-version"
                              className={note.tone === "warning"
                                ? "rounded-lg border border-amber-200 bg-amber-50/70 px-3 py-2 text-xs leading-5 text-amber-900 dark:border-amber-800 dark:bg-amber-950/30 dark:text-amber-200"
                                : "rounded-lg border border-sky-200 bg-sky-50/70 px-3 py-2 text-xs leading-5 text-sky-900 dark:border-sky-800 dark:bg-sky-950/30 dark:text-sky-200"}
                            >
                              {note.text}
                            </p>
                            {/* After a reset the client signs a new version (QA C3-01). */}
                            {note.tone === "warning" ? (
                              <OrderResignAction
                                orderId={orderDetail.id}
                                patientId={orderDetail.patient_id}
                                leadId={orderDetail.source_lead_id}
                                lang={lang}
                              />
                            ) : null}
                          </div>
                        ) : null;
                      })()}
                    </OrderKeyValueCard>

                    {orderDetail.process_gates ? (
                      <OrderReadinessGatesCard
                        orderDetail={orderDetail}
                        lang={lang}
                        processGateReadinessApplicable={processGateReadinessApplicable}
                        signatureResetPending={signatureResetPending}
                        detailRequiresPatient={detailRequiresPatient}
                        detailDocumentsHref={detailDocumentsHref}
                        canManageDebt={canManageDebt}
                        canManagePhase={permissions.canManagePhase && !orderStepsLocked}
                        processGateForm={processGateForm}
                        processGateBusy={processGateBusy}
                        packageCoverageDirty={packageCoverageDirty}
                        processGateError={processGateError}
                        selectClassName={selectClassName}
                        textareaClassName={textareaClassName}
                        l={l}
                        debtStatusLabel={debtStatusLabel}
                        packageCoverageLabel={packageCoverageLabel}
                        localizedBlockingReason={localizedBlockingReason}
                        formatMoney={formatMoney}
                        formatDateLabel={formatDateLabel}
                        formatDateTimeLabel={formatDateTimeLabel}
                        onOpenDebtManagement={openDebtManagementSheet}
                        onOpenCommercialInvoices={() =>
                          staffGo(
                            buildOrderWorkspaceHref(
                              orderDetail.id,
                              "commercial",
                              patientContextId,
                              "",
                              { sub: "invoices" },
                            ),
                          )
                        }
                        onProcessGateFormChange={setProcessGateForm}
                        onSavePackageCoverage={() => void handleSavePackageCoverage()}
                      />
                    ) : null}

                    {orderDetail.patient_id ? (
                      <OrderSubscriptionCard key={orderDetail.id} orderId={orderDetail.id} orderStatus={orderDetail.status} lang={lang} />
                    ) : null}

                    <div className="grid gap-2 @min-[48rem]:grid-cols-2">
                      <OrderPeriodCard
                        order={orderDetail}
                        canEdit={permissions.canManagePhase && !orderStepsLocked}
                        lang={lang}
                        onSaved={triggerReload}
                      />

                      <OrderPrepaymentCard
                        order={orderDetail}
                        canEdit={permissions.canManagePhase && !orderStepsLocked}
                        lang={lang}
                        onSaved={triggerReload}
                        advanceInvoiceHref={
                          detailPatientId
                            ? buildOrderWorkspaceHref(
                                orderDetail.id,
                                "commercial",
                                patientContextId,
                                "",
                                { sub: "invoices" },
                              )
                            : null
                        }
                      />
                    </div>

                    <SectionCard
                      icon={Wallet}
                      title={lang === "de" ? "Finanzen des Auftrags" : "Деньги по заказу"}
                      action={
                        orderDetail ? (
                          <>
                            <Button
                              type="button"
                              variant="outline"
                              size="sm"
                              className="h-8 rounded-md"
                              onClick={() =>
                                staffGo(
                                  buildOrderWorkspaceHref(
                                    orderDetail.id,
                                    "commercial",
                                    patientContextId,
                                    "",
                                    { sub: "services" },
                                  ),
                                )
                              }
                            >
                              <WalletCards className="size-3.5" />
                              {lang === "de" ? "Leistungen & KV" : "Услуги и сметы"}
                            </Button>
                            <Button
                              type="button"
                              variant="outline"
                              size="sm"
                              className="h-8 rounded-md"
                              onClick={() =>
                                staffGo(
                                  buildOrderWorkspaceHref(
                                    orderDetail.id,
                                    "commercial",
                                    patientContextId,
                                    "",
                                    { sub: "invoices" },
                                  ),
                                )
                              }
                            >
                              <ReceiptText className="size-3.5" />
                              {lang === "de" ? "Rechnungen" : "Счета по заказу"}
                            </Button>
                          </>
                        ) : undefined
                      }
                    >
                      {orderEconomicsLoading && !orderEconomics ? (
                        <div className="flex items-center gap-2 text-sm text-muted-foreground">
                          <LoaderCircle className="size-4 animate-spin" />
                          {t.common_loading}
                        </div>
                      ) : orderEconomicsError ? (
                        <Banner tone="error" withIcon>
                          {orderEconomicsError}
                        </Banner>
                      ) : orderEconomics ? (
                        <div className="space-y-4">
                          <dl className="grid gap-2 @min-[30rem]:grid-cols-2 @min-[56rem]:grid-cols-4">
                            <OrderFinancialMetric
                              label={lang === "de" ? "Auftragssumme" : "Сумма заказа"}
                              value={formatMoney(
                                // The same order total as the header and the
                                // services section (gross of the services).
                                orderDetail.total_estimated ??
                                  orderEconomics.planned.revenue_gross,
                                orderEconomics.currency,
                              )}
                              emphasis
                            />
                            <OrderFinancialMetric
                              label={lang === "de" ? "Dem Patienten berechnet" : "Выставлено пациенту"}
                              value={formatMoney(
                                orderEconomics.actual.billed_to_patient_gross ??
                                  orderEconomics.actual.recognized_revenue_gross,
                                orderEconomics.currency,
                              )}
                            />
                            <OrderFinancialMetric
                              label={lang === "de" ? "Vom Patienten erhalten" : "Получено от пациента"}
                              value={formatMoney(
                                orderEconomics.actual.patient_cash_collected_gross,
                                orderEconomics.currency,
                              )}
                            />
                            <OrderFinancialMetric
                              label={lang === "de" ? "Noch vom Patienten zu erhalten" : "Осталось получить"}
                              value={formatMoney(
                                orderEconomics.actual.patient_open_gross ??
                                  orderEconomics.actual.invoice_outstanding_gross,
                                orderEconomics.currency,
                              )}
                            />
                          </dl>
                          {orderNotYetBilledGross(
                            orderDetail.total_estimated,
                            orderEconomics.actual.billed_to_patient_gross,
                            orderEconomics.actual.final_invoice_issued,
                            billedOutsideOrderTotalGross(orderEconomics.services),
                          ) > 0 ? (
                            <StatusChip tone="warning" className="w-fit whitespace-normal" data-testid="order-not-yet-billed">
                              <Info aria-hidden="true" className="size-3.5 shrink-0" />
                              <span>
                                {lang === "de" ? "Noch nicht in Rechnung gestellt:" : "Ещё не выставлено счётом:"}{" "}
                                <span className="money">{formatMoney(orderNotYetBilledGross(orderDetail.total_estimated, orderEconomics.actual.billed_to_patient_gross, orderEconomics.actual.final_invoice_issued, billedOutsideOrderTotalGross(orderEconomics.services)), orderEconomics.currency)}</span>
                              </span>
                            </StatusChip>
                          ) : null}
                          <OrderConciergeSales economics={orderEconomics} lang={lang} formatMoney={formatOptionalMoney} />

                          {orderEconomics.warnings.length > 0 ? (
                            <Banner tone="warning" withIcon>
                              {lang === "de"
                                ? "Einige Beträge benötigen Aufmerksamkeit. Öffnen Sie den vollständigen Bericht für Details."
                                : "Некоторые суммы требуют внимания. Откройте полный расчёт для подробностей."}
                            </Banner>
                          ) : null}

                          <div className="flex justify-end">
                            <Button
                              type="button"
                              variant="outline"
                              size="sm"
                              className="h-8 rounded-md text-xs"
                              onClick={() =>
                                staffGo(
                                  buildOrderWorkspaceHref(
                                    orderDetail.id,
                                    "commercial",
                                    patientContextId,
                                    "",
                                    { sub: "invoices" },
                                  ),
                                )
                              }
                            >
                              {lang === "de"
                                ? "Vollständige Wirtschaftlichkeit & Rechnungen öffnen"
                                : "Открыть полную экономику и счета"}
                              <ChevronRight className="size-3.5" />
                            </Button>
                          </div>
                        </div>
                      ) : null}
                    </SectionCard>
                  </>
                ) : null}

                {shouldRenderOrderSection("planning") && orderDetail.planning_preparation ? (
                  <OrderPlanningContext
                    patientId={detailPatientId}
                    dateFrom={orderDetail.date_from}
                    dateTo={orderDetail.date_to}
                    lang={lang}
                  />
                ) : null}
                {shouldRenderOrderSection("planning") && orderDetail.planning_preparation ? (
                  <OrderPlanningWorkspace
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
                    l={l}
                    treatmentPlanStatusLabel={treatmentPlanStatusLabel}
                    preparationDocumentStatusLabel={preparationDocumentStatusLabel}
                    interpreterBriefingStatusLabel={interpreterBriefingStatusLabel}
                    localizedBlockingReason={localizedBlockingReason}
                    onStepChange={(step) =>
                      syncQuery({
                        section: "planning",
                        step: step === "appointments" ? null : step,
                      })
                    }
                    onScrollToAnchor={scrollToOrderAnchor}
                    onNavigate={staffGo}
                    onReload={triggerReload}
                    onInterpreterDaysEmptyChange={setInterpreterDaysEmpty}
                    onAddToEstimate={
                      permissions.canAddLeistung && !orderStepsLocked && !orderPaused
                        ? (appointment) => {
                            setLeistungError(null);
                            const base = {
                              ...blankLeistungForm(),
                              quantity: "1",
                              providerId: appointment.provider_id ?? "",
                              doctorId: appointment.doctor_id ?? "",
                              currency: orderDetail.currency || "EUR",
                            };
                            setLeistungForm(base);
                            setLeistungAppointmentId(appointment.id);
                            const organisation = agencyServices.find(
                              (item) =>
                                item.service_key === "treatment_organization" &&
                                item.is_active !== false,
                            );
                            if (organisation) {
                              applyCatalogServiceToLeistungForm(organisation.id, base);
                            } else {
                              setLeistungForm({
                                ...base,
                                description: appointment.title?.trim() ?? "",
                              });
                            }
                            setLeistungOpen(true);
                          }
                        : undefined
                    }
                    onPlanningFormChange={setPlanningForm}
                    onSavePrepAndBriefing={() => void handleSavePlanningPreparation()}
                  />
                ) : null}

                {shouldRenderOrderSection("execution") && orderDetail.execution_flow ? (
                  <OrderExecutionWorkspace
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
                    nextPhaseBlockingReasons={nextLifecycleTransition?.reasons ?? []}
                    detailPatientId={detailPatientId}
                    detailAppointmentsHref={detailAppointmentsHref}
                    detailDocumentsHref={detailDocumentsHref}
                    executionForm={executionForm}
                    executionBusy={executionBusy}
                    executionDirty={executionDirty}
                    executionError={executionError}
                    selectClassName={selectClassName}
                    textareaClassName={textareaClassName}
                    l={l}
                    arrivalStatusLabel={arrivalStatusLabel}
                    executionStatusLabel={executionStatusLabel}
                    issueStatusLabel={issueStatusLabel}
                    localizedBlockingReason={localizedBlockingReason}
                    formatDateTimeLabel={formatDateTimeLabel}
                    onExecutionFormChange={setExecutionForm}
                    onSaveExecutionFlow={() => void handleSaveExecutionFlow()}
                    onAdvancePhase={() => void handleAdvancePhase()}
                    onOpenPlanning={() => syncQuery({ section: "planning", step: null })}
                    onOpenOverview={() => syncQuery({ section: null })}
                    onOpenExecutionChecklist={() => syncQuery({ section: "followup", sub: "tasks" })}
                    onUploadClinicInvoice={
                      permissions.canManageExternalInvoices
                        ? openExternalInvoiceForVisit
                        : undefined
                    }
                    onReload={triggerReload}
                  />
                ) : null}

                {shouldRenderOrderSection("followup") ? (
                  <OrderFollowupSubNav
                    activeSubTab={activeFollowupSubTab}
                    openTasksCount={workflowChecklist?.open_count ?? 0}
                    lang={lang}
                    onSelect={(sub) =>
                      syncQuery({
                        section: "followup",
                        sub: sub === "milestones" ? null : sub,
                      })
                    }
                  />
                ) : null}

                {shouldRenderOrderSection("followup") &&
                activeFollowupSubTab === "milestones" &&
                orderDetail.followup_flow ? (
                  <section className="rounded-lg border border-border/70 bg-card p-6">
                    <div className="flex flex-col gap-3 lg:flex-row lg:items-start lg:justify-between">
                      <div className="flex flex-wrap items-center gap-2">
                        <h2 className={tokens.text.sectionTitle}>
                          <SectionHeading icon={Route}>{l("orders_nachsorge_ablauf")}</SectionHeading>
                        </h2>
                        {/* No «Недоступен» beside a working section (QA T2-16). */}
                        {followupReadinessApplicable ? (
                          <Badge
                            variant="outline"
                            className={cn(
                              "inline-flex items-center gap-1 rounded-full",
                              orderDetail.followup_flow.followup_ready
                                ? "border-border bg-muted/40 text-muted-foreground"
                                : "border-amber-200 bg-amber-50 text-amber-700",
                            )}
                          >
                            {orderDetail.followup_flow.followup_ready ? (
                              <CheckCircle2 aria-hidden className="size-3 text-emerald-600 dark:text-emerald-400" />
                            ) : null}
                            {orderDetail.followup_flow.followup_ready
                              ? l("orders_bereit")
                              : l("orders_blockiert")}
                          </Badge>
                        ) : null}
                      </div>
                      <div className="flex flex-wrap items-center gap-1.5">
                        {[
                          { label: l("orders_termine"), href: detailAppointmentsHref },
                          { label: l("orders_dokumente"), href: detailDocumentsHref },
                          {
                            label: detailPatientId ? l("orders_patientenprofil") : detailLeadLabel,
                            href: detailSubjectHref,
                          },
                        ]
                          .filter((link) => Boolean(link.href))
                          .map((link) => (
                            <StaffLink
                              key={link.label}
                              to={link.href}
                              className={cn(
                                buttonVariants({ variant: "outline", size: "sm" }),
                                "h-7 gap-1 rounded-md px-2.5 text-xs",
                              )}
                            >
                              <span>{link.label}</span>
                              <ArrowUpRight aria-hidden className="size-3" />
                            </StaffLink>
                          ))}
                      </div>
                    </div>

                    <div className="mt-3 space-y-3">
                      <div className="flex flex-wrap items-center gap-x-5 gap-y-1 rounded-lg border border-border/70 bg-muted/20 px-3 py-2 text-xs text-muted-foreground">
                        <span>
                          {l("orders_nachsorge_aktivitat")}:{" "}
                          <span className="font-medium tabular-nums text-foreground">
                            {l("orders_followup_activity_summary", {
                              appointments:
                                orderDetail.followup_flow.followup_appointments_total,
                              reminders:
                                orderDetail.followup_flow.followup_1w_reminders +
                                orderDetail.followup_flow.followup_1m_reminders +
                                orderDetail.followup_flow.followup_6m_reminders +
                                orderDetail.followup_flow.package_end_reminders,
                            })}
                          </span>
                        </span>
                        <span>
                          {l("orders_portal_freigaben")}:{" "}
                          <span className="font-medium tabular-nums text-foreground">
                            {orderDetail.followup_flow.results_portal_shares}
                          </span>
                        </span>
                        {orderDetail.followup_flow.closure_anchor_at ? (
                          <span>
                            {lang === "de" ? "Basisdatum" : "Базовая дата"}:{" "}
                            <span className="font-mono font-medium text-foreground">
                              {formatDateTimeLabel(orderDetail.followup_flow.closure_anchor_at)}
                            </span>
                          </span>
                        ) : null}
                        {!followupReadinessApplicable ? (
                          <span className="ml-auto text-[11px] text-muted-foreground">
                            {lang === "de"
                              ? "Aktiv ab Phase „Abschluss“"
                              : "Проверка включается на этапе «Закрытие»"}
                          </span>
                        ) : null}
                      </div>

                      {followupReadinessApplicable &&
                      orderDetail.followup_flow.blocking_reasons.length > 0 ? (
                        <div className="rounded-lg border border-amber-200 bg-amber-50/90 px-3 py-2 text-xs text-amber-900">
                          <div className="font-semibold text-foreground">
                            {l("orders_blocker_fur_den_start_der_nachsorge")}
                          </div>
                          <ul className="mt-1 space-y-0.5">
                            {orderDetail.followup_flow.blocking_reasons.map((reason) => (
                              <li key={reason}>• {localizedBlockingReason(reason)}</li>
                            ))}
                          </ul>
                        </div>
                      ) : null}

                      {followupError ? (
                        <div className="rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-700">
                          {followupError}
                        </div>
                      ) : null}

                      <fieldset
                        disabled={!permissions.canManagePhase}
                        className="space-y-3"
                      >
                        <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
                          <Field label={l("orders_ergebnisubergabe")}>
                            <NativeComboboxSelect
                              aria-label={l("orders_ergebnisubergabe")}
                              value={followupForm.resultsHandoffStatus}
                              onChange={(event) =>
                                setFollowupForm((current) => ({
                                  ...current,
                                  resultsHandoffStatus: event.target.value as OrderFollowupFormState["resultsHandoffStatus"],
                                }))
                              }
                              className={cn(selectClassName, "h-8 min-h-8 py-0 text-xs")}
                            >
                              <option value="pending">
                                {resultsHandoffStatusLabel("pending")}
                              </option>
                              <option value="completed">
                                {resultsHandoffStatusLabel("completed")}
                              </option>
                              <option value="not_required">
                                {resultsHandoffStatusLabel("not_required")}
                              </option>
                            </NativeComboboxSelect>
                          </Field>
                          <Field label={l("orders_arztgesteuert")}>
                            <NativeComboboxSelect
                              aria-label={l("orders_arztgesteuert")}
                              value={followupForm.doctorFollowupStatus}
                              onChange={(event) =>
                                setFollowupForm((current) => ({
                                  ...current,
                                  doctorFollowupStatus: event.target.value as OrderFollowupFormState["doctorFollowupStatus"],
                                }))
                              }
                              className={cn(selectClassName, "h-8 min-h-8 py-0 text-xs")}
                            >
                              <option value="not_required">
                                {followupStatusLabel("not_required")}
                              </option>
                              <option value="pending">
                                {followupStatusLabel("pending")}
                              </option>
                              <option value="scheduled">
                                {followupStatusLabel("scheduled")}
                              </option>
                              <option value="completed">
                                {followupStatusLabel("completed")}
                              </option>
                            </NativeComboboxSelect>
                          </Field>
                          <Field label={l("orders_paketende_status")}>
                            <NativeComboboxSelect
                              value={followupForm.packageEndStatus}
                              onChange={(event) =>
                                setFollowupForm((current) => ({
                                  ...current,
                                  packageEndStatus: event.target.value as OrderFollowupFormState["packageEndStatus"],
                                }))
                              }
                              className={cn(selectClassName, "h-8 min-h-8 py-0 text-xs")}
                            >
                              <option value="not_required">
                                {l("orders_paketende_nicht_erforderlich")}
                              </option>
                              <option value="pending">
                                {l("orders_paketende_ausstehend")}
                              </option>
                              <option value="scheduled">
                                {l("orders_paketende_geplant")}
                              </option>
                              <option value="completed">
                                {l("orders_paketende_abgeschlossen")}
                              </option>
                            </NativeComboboxSelect>
                          </Field>
                          <Field
                            label={
                              orderDetail.followup_flow.recommended_package_end_followup_at
                                ? `${l("orders_paketende")} (${formatDateOnlyLabel(orderDetail.followup_flow.recommended_package_end_followup_at)})`
                                : l("orders_paketende")
                            }
                          >
                            <Input
                              type="date"
                              value={followupForm.packageEndDate}
                              onChange={(event) =>
                                setFollowupForm((current) => ({
                                  ...current,
                                  packageEndDate: event.target.value,
                                }))
                              }
                              className={cn(inputClassName, "h-8 text-xs")}
                            />
                          </Field>
                        </div>

                        <OrderFollowupMilestones
                          orderId={orderDetail.id}
                          patientId={detailPatientId || null}
                          flow={orderDetail.followup_flow}
                          form={followupForm}
                          onFormChange={setFollowupForm}
                          canManage={permissions.canManagePhase}
                          currentUserId={user?.id ?? null}
                          lang={lang}
                          statusLabel={followupStatusLabel}
                          onCreated={triggerReload}
                        />

                        <div className="flex flex-col gap-2 sm:flex-row sm:items-end">
                          <textarea
                            rows={2}
                            value={followupForm.followupSummary}
                            onChange={(event) =>
                              setFollowupForm((current) => ({
                                ...current,
                                followupSummary: event.target.value,
                              }))
                            }
                            className={cn(textareaClassName, "min-h-[58px] flex-1 py-2 text-xs")}
                            placeholder={l("orders_patientenkommunikation_arztbrief_ubergabe_outreach_plan")}
                          />
                          <Button
                            type="button"
                            size="sm"
                            variant={followupDirty ? "default" : "outline"}
                            className="h-8 shrink-0 rounded-md px-3 text-xs"
                            onClick={() => void handleSaveFollowupFlow()}
                            disabled={followupBusy || !followupDirty || orderStepsLocked}
                          >
                            {followupBusy ? (
                              <LoaderCircle className="mr-1.5 size-3.5 animate-spin" />
                            ) : null}
                            {l("orders_nachsorge_stand_speichern")}
                          </Button>
                        </div>
                      </fieldset>
                    </div>
                  </section>
                ) : null}

                {shouldRenderOrderSection("followup") && activeFollowupSubTab === "tasks" ? (
                  <>
                  <OrderWorkCenterTasks
                    orderId={orderDetail.id}
                    patientId={detailPatientId}
                    lang={lang}
                    reloadNonce={reloadNonce}
                    canCreate={permissions.canManagePhase && !orderStepsLocked}
                  />
                  <section className="rounded-lg border border-border/70 bg-card p-6">
                    <div className="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
                      <h2 className={tokens.text.sectionTitle}>
                        <SectionHeading icon={ListTodo}>{l("orders_workflow_checkliste")}</SectionHeading>
                      </h2>
                      <div className="flex flex-wrap items-center gap-2">
                        {workflowChecklist ? (
                          <Badge
                            variant="outline"
                            className="rounded-full border-border bg-muted text-muted-foreground"
                          >
                            {l("orders_punkte")}: {workflowMetrics.total}
                          </Badge>
                        ) : null}
                        {/* A cancelled or completed order takes no new checklist work (server: order_checklist_closed). */}
                        {permissions.canManagePhase && !workflowPatientRequired && !orderStepsLocked ? (
                          <Button
                            type="button"
                            className="rounded-xl"
                            onClick={() => { setWorkflowCreateError(null); setWorkflowCreateOpen(true); }}
                          >
                            <Plus className="size-4" />
                            {l("orders_punkt_hinzufugen")}
                          </Button>
                        ) : null}
                      </div>
                    </div>
                  {workflowChecklist ? (
                    <div className="mt-5 space-y-5">
                      <div className="flex flex-wrap gap-6 rounded-xl border border-border px-4 py-3">
                        <AdminInlineMetric
                          icon={ClipboardList}
                          label={l("orders_aktive_workflow_punkte")}
                          value={String(workflowChecklist.open_count)}
                          description={l("orders_offen")}
                          tone="sky"
                        />
                        <AdminInlineMetric
                          icon={CheckCircle2}
                          label={l("orders_erledigte_punkte")}
                          value={String(workflowChecklist.completed_count)}
                          description={l("orders_abgeschlossen_2")}
                          tone="emerald"
                        />
                        {(workflowChecklist.not_required_count ?? 0) > 0 ? (
                          <AdminInlineMetric
                            icon={CircleSlash}
                            label={l("orders_checklist_not_required_count")}
                            value={String(workflowChecklist.not_required_count)}
                            description={l("orders_checklist_not_required_count_hint")}
                            tone="slate"
                          />
                        ) : null}
                        <AdminInlineMetric
                          icon={CalendarClock}
                          label={l("orders_uberfallig_3")}
                          value={String(workflowMetrics.overdue)}
                          description={l("orders_nach_falligkeit")}
                          tone={workflowMetrics.overdue > 0 ? "amber" : "slate"}
                        />
                        <AdminInlineMetric
                          icon={UserRound}
                          label={l("orders_owner_im_workflow")}
                          value={String(workflowMetrics.owners)}
                          description={l("orders_offene_zustandigkeiten")}
                          tone="slate"
                        />
                      </div>

                      {workflowChecklistGroups.length === 0 ? (
                        <EmptyState
                          title={
                            workflowPatientRequired
                              ? lang === "de"
                                ? "Patient wurde noch nicht angelegt"
                                : "Пациент ещё не создан"
                              : l("orders_noch_keine_workflow_punkte")
                          }
                          description={
                            workflowPatientRequired
                              ? lang === "de"
                                ? "Öffnen Sie den ursprünglichen Lead und schließen Sie die Konvertierung ab. Danach wird die Checkliste automatisch erstellt."
                                : "Откройте исходный лид и завершите конвертацию. После этого чеклист заказа будет создан автоматически."
                              : l("orders_checklistenpunkte_werden_aus_der_auftragsphase_erzeugt_u")
                          }
                        />
                      ) : (
                        <>
                          <div className="flex items-center gap-2" aria-hidden>
                            <span className="h-px flex-1 bg-gradient-to-r from-transparent via-border to-border" />
                            <span className="size-1.5 rounded-full bg-orange-400" />
                            <span className="size-1.5 rounded-full bg-orange-300" />
                            <span className="size-1.5 rounded-full bg-orange-200" />
                            <span className="h-px flex-1 bg-gradient-to-r from-border via-border to-transparent" />
                          </div>

                          <div className="space-y-4">
                            {workflowChecklistGroups.map((group, index) => {
                              const openItems = group.items.filter(
                                (item) => !item.is_completed,
                              ).length;
                              const completedItems = group.items.filter(
                                (item) => item.is_completed && !item.not_required,
                              ).length;
                              const groupIsActive = openItems > 0;

                              return (
                                <div key={group.key} className="relative pl-9">
                                  {index < workflowChecklistGroups.length - 1 ? (
                                    <span
                                      aria-hidden
                                      className="absolute bottom-[-18px] left-[13px] top-11 w-px bg-border/70"
                                    />
                                  ) : null}
                                  <span
                                    aria-hidden
                                    className={cn(
                                      "absolute left-0 top-3 flex size-7 items-center justify-center rounded-full ring-1",
                                      groupIsActive
                                        ? "bg-sky-50 text-sky-700 ring-sky-200"
                                        : "bg-emerald-50 text-emerald-700 ring-emerald-200",
                                    )}
                                  >
                                    {groupIsActive ? (
                                      <ClipboardList className="size-3.5" />
                                    ) : (
                                      <CheckCircle2 className="size-3.5" />
                                    )}
                                  </span>

                                  <div className="rounded-xl border border-border bg-muted/60 p-3">
                                    <div className="grid gap-1.5 lg:grid-cols-[minmax(0,1fr)_auto] lg:items-start">
                                      <div className="min-w-0">
                                        <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
                                          <p className="min-w-0 max-w-full break-words text-[15px] font-semibold leading-5 text-foreground">
                                            {group.label}
                                          </p>
                                          <span className="size-1 rounded-full bg-muted-foreground/35" />
                                          <span className="text-xs tabular-nums text-muted-foreground">
                                            {openItems} {l("orders_offen_2")} /{" "}
                                            {group.items.length} {l("orders_gesamt")}
                                          </span>
                                        </div>
                                        <div className="mt-1.5 flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
                                          <span className="inline-flex items-center gap-1">
                                            <ClipboardList className="size-3.5 shrink-0 text-muted-foreground/65" />
                                            {formatCount(lang, group.items.length, { ru: ["запись", "записи", "записей"], de: ["Eintrag", "Einträge"] })}
                                          </span>
                                          {completedItems > 0 ? (
                                            <>
                                              <span className="size-1 rounded-full bg-muted-foreground/35" />
                                              <span>
                                                {completedItems}{" "}
                                                {l("orders_abgeschlossen_3")}
                                              </span>
                                            </>
                                          ) : null}
                                        </div>
                                      </div>
                                      <div className="flex min-w-0 flex-wrap justify-start gap-1.5 lg:justify-end">
                                        <Badge
                                          variant="outline"
                                          className={cn(
                                            "rounded-full text-[10px]",
                                            groupIsActive
                                              ? "border-sky-200 bg-sky-50 text-sky-700"
                                              : "border-emerald-200 bg-emerald-50 text-emerald-700",
                                          )}
                                        >
                                          {groupIsActive
                                            ? l("orders_in_arbeit")
                                            : l("orders_fertig")}
                                        </Badge>
                                        <Badge
                                          variant="outline"
                                          className="rounded-full border-0 bg-card px-2 py-0.5 text-[10px] font-medium text-muted-foreground shadow-sm"
                                        >
                                          {l("orders_offen")}:{" "}
                                          <span className="ml-1 font-semibold text-foreground">
                                            {openItems}
                                          </span>
                                        </Badge>
                                      </div>
                                    </div>

                                    <div className="mt-2.5 grid gap-1.5">
                                      {group.items.map((item) => {
                                        const itemStatus = item.is_completed
                                          ? "completed"
                                          : item.linked_task_status ?? "open";
                                        const notRequired = item.not_required === true;

                                        return (
                                          <article
                                            key={item.id}
                                            className={cn(
                                              "rounded-md bg-card px-3 py-2 text-xs shadow-sm ring-1 ring-border/40",
                                              item.is_completed && "opacity-75",
                                            )}
                                          >
                                            <div className="flex flex-col gap-2 md:flex-row md:items-start md:justify-between">
                                              <div className="min-w-0">
                                                <div className="flex min-w-0 flex-wrap items-center gap-2">
                                                  <p className="min-w-0 max-w-full break-words text-sm font-medium text-foreground">
                                                    {localizeWorkflowItemText(
                                                      item.item_key,
                                                      item.item_text,
                                                      lWorkflow,
                                                    )}
                                                  </p>
                                                  <Badge
                                                    variant="outline"
                                                    className={cn(
                                                      "rounded-full text-[10px]",
                                                      priorityBadgeClass(item.priority),
                                                    )}
                                                  >
                                                    {priorityLabel(item.priority)}
                                                  </Badge>
                                                  <Badge
                                                    variant="outline"
                                                    className={cn(
                                                      "rounded-full text-[10px]",
                                                      notRequired
                                                        ? "border-slate-200 bg-slate-100 text-slate-600"
                                                        : item.is_completed
                                                          ? "border-emerald-200 bg-emerald-100 text-emerald-800"
                                                          : statusClassName(itemStatus),
                                                    )}
                                                    title={
                                                      notRequired && item.not_required_reason
                                                        ? l(
                                                            `orders_checklist_not_required_reason_${item.not_required_reason}`,
                                                          )
                                                        : undefined
                                                    }
                                                  >
                                                    {notRequired
                                                      ? l("orders_checklist_not_required")
                                                      : workflowTaskStatusLabel(itemStatus)}
                                                  </Badge>
                                                </div>
                                                <div className="mt-1.5 flex flex-wrap items-center gap-x-2 gap-y-1 text-[11px] text-muted-foreground">
                                                  <span className="inline-flex items-center gap-1">
                                                    <UserRound className="size-3.5 shrink-0 text-muted-foreground/65" />
                                                    {item.owner_name
                                                      ? `${item.owner_name} · ${roleLabel(item.owner_user_role ?? item.owner_role)}`
                                                      : roleLabel(item.owner_role)}
                                                  </span>
                                                  <span className="size-1 rounded-full bg-muted-foreground/35" />
                                                  <span className="inline-flex items-center gap-1">
                                                    <CalendarClock className="size-3.5 shrink-0 text-muted-foreground/65" />
                                                    {formatDateTimeLabel(item.due_date)}
                                                  </span>
                                                  <span className="size-1 rounded-full bg-muted-foreground/35" />
                                                  <span>
                                                    {l("orders_erstellt")}:{" "}
                                                    {formatDateTimeLabel(item.created_at)}
                                                  </span>
                                                  {item.completed_at ? (
                                                    <>
                                                      <span className="size-1 rounded-full bg-muted-foreground/35" />
                                                      <span>
                                                        {notRequired
                                                          ? l("orders_checklist_not_required_since")
                                                          : l("orders_erledigt_2")}
                                                        :{" "}
                                                        {formatDateTimeLabel(
                                                          item.completed_at,
                                                        )}
                                                        {item.completed_by_name
                                                          ? ` · ${item.completed_by_name}`
                                                          : ""}
                                                      </span>
                                                    </>
                                                  ) : null}
                                                  {notRequired && item.not_required_reason ? (
                                                    <>
                                                      <span className="size-1 rounded-full bg-muted-foreground/35" />
                                                      <span>
                                                        {l(
                                                          `orders_checklist_not_required_reason_${item.not_required_reason}`,
                                                        )}
                                                      </span>
                                                    </>
                                                  ) : null}
                                                </div>
                                              </div>
                                              {!item.is_completed &&
                                              (canCompleteOrderChecklistItem(user, item) ||
                                                permissions.canManagePhase) ? (
                                                <div className="flex shrink-0 flex-wrap gap-1.5">
                                                  {/* Only roles the server lets complete the item (QA F-C10). */}
                                                  {canCompleteOrderChecklistItem(user, item) ? (
                                                    <Button
                                                      type="button"
                                                      variant="outline"
                                                      size="sm"
                                                      className="h-7 shrink-0 gap-1.5 rounded-lg px-2 text-xs"
                                                      disabled={workflowBusy}
                                                      onClick={() =>
                                                        void handleCompleteWorkflowItem(
                                                          item.id,
                                                        )
                                                      }
                                                    >
                                                      <CheckCircle2 className="size-3.5" />
                                                      {l("orders_abschliessen")}
                                                    </Button>
                                                  ) : null}
                                                  {permissions.canManagePhase ? (
                                                    <Button
                                                      type="button"
                                                      variant="ghost"
                                                      size="sm"
                                                      className="h-7 shrink-0 gap-1.5 rounded-lg px-2 text-xs text-muted-foreground"
                                                      disabled={workflowBusy}
                                                      title={l("orders_checklist_mark_not_required_hint")}
                                                      onClick={() =>
                                                        void handleWorkflowItemNotRequired(
                                                          item.id,
                                                        )
                                                      }
                                                    >
                                                      <CircleSlash className="size-3.5" />
                                                      {l("orders_checklist_mark_not_required")}
                                                    </Button>
                                                  ) : null}
                                                </div>
                                              ) : notRequired &&
                                                item.not_required_reason !== "order_cancelled" &&
                                                !orderStepsLocked &&
                                                permissions.canManagePhase ? (
                                                <Button
                                                  type="button"
                                                  variant="outline"
                                                  size="sm"
                                                  className="h-7 shrink-0 gap-1.5 rounded-lg px-2 text-xs"
                                                  disabled={workflowBusy}
                                                  onClick={() =>
                                                    void handleReopenWorkflowItem(item.id)
                                                  }
                                                >
                                                  <RotateCcw className="size-3.5" />
                                                  {l("orders_checklist_reopen")}
                                                </Button>
                                              ) : null}
                                            </div>
                                          </article>
                                        );
                                      })}
                                    </div>
                                  </div>
                                </div>
                              );
                            })}
                          </div>
                        </>
                      )}
                    </div>
                  ) : (
                    <div className="mt-5">
                      <EmptyState
                        title={l("orders_noch_keine_workflow_punkte")}
                        description={l("orders_checklistenpunkte_werden_aus_der_aktuellen_phase_erzeugt")}
                      />
                    </div>
                  )}
                  </section>
                  </>
                ) : null}

                {shouldRenderOrderSection("followup") &&
                activeFollowupSubTab === "tasks" &&
                orderHistoryEntries.length > 0 ? (
                  <details className="group overflow-hidden rounded-xl border border-border/70 bg-card">
                    <summary className="flex cursor-pointer list-none items-center justify-between gap-2 px-4 py-3 text-sm font-semibold text-foreground hover:bg-muted/30 [&::-webkit-details-marker]:hidden">
                      <SectionHeading icon={History}>
                        {l("orders_historie")} ({orderHistoryEntries.length})
                      </SectionHeading>
                      <ChevronDown className="size-4 shrink-0 text-muted-foreground transition-transform group-open:rotate-180" />
                    </summary>
                    <div className="space-y-3 border-t border-border/60 p-4 pl-8">
                      {orderHistoryEntries.map((entry, index) => (
                        <div
                          key={
                            entry.kind === "phase"
                              ? [
                                  entry.at,
                                  entry.event.from_stage ?? "",
                                  entry.event.to_stage,
                                  entry.event.transition_kind,
                                  entry.event.note ?? "",
                                ].join("|")
                              : [entry.at, "status", entry.change.status].join("|")
                          }
                          data-testid={entry.kind === "status" ? "order-history-status-change" : undefined}
                          className={cn(
                            "relative",
                            index < orderHistoryEntries.length - 1 &&
                              "before:absolute before:-bottom-5 before:-left-4 before:top-3 before:w-px before:bg-border",
                          )}
                        >
                          <span className="absolute -left-[1.125rem] top-1.5 z-10 size-2 rounded-full bg-muted-foreground ring-4 ring-background" />
                          <div className="flex flex-wrap items-center gap-2">
                            <div className={tokens.text.sectionTitle}>
                              {entry.kind === "status"
                                ? entry.change.from_status
                                  ? `${orderStatusLabel(entry.change.from_status)} → ${orderStatusLabel(entry.change.status)}`
                                  : orderStatusLabel(entry.change.status)
                                : entry.event.from_stage
                                  ? `${phaseLabel(entry.event.from_stage)} → ${phaseLabel(entry.event.to_stage)}`
                                  : phaseLabel(entry.event.to_stage)}
                            </div>
                            <span className="text-xs text-muted-foreground">
                              {formatDateTimeLabel(entry.at)}
                            </span>
                          </div>
                          {entry.kind === "status" ? (
                            entry.change.changed_by_name ||
                            entry.change.note ||
                            entry.change.contract_terminated ? (
                              <div className="mt-1.5 rounded-lg border border-border/70 bg-muted/40 px-3 py-2 text-xs text-muted-foreground">
                                {entry.change.changed_by_name ? (
                                  <span className="font-medium text-foreground">
                                    {entry.change.changed_by_name}
                                  </span>
                                ) : null}
                                {entry.change.contract_terminated ? (
                                  <p className="mt-1 leading-snug">
                                    {lang === "de"
                                      ? "Rahmenvertrag gekündigt"
                                      : "Рамочный договор расторгнут"}
                                  </p>
                                ) : entry.change.note ? (
                                  <p className="mt-1 whitespace-pre-line break-words leading-snug">
                                    {orderCancellationReasonLabel(entry.change.note, lang)}
                                  </p>
                                ) : null}
                              </div>
                            ) : null
                          ) : (
                            <div className="mt-1.5 rounded-lg border border-border/70 bg-muted/40 px-3 py-2 text-xs text-muted-foreground">
                              <span className="font-medium text-foreground">
                                {transitionKindLabel(entry.event.transition_kind)}
                              </span>
                              {entry.event.note ? (
                                <p className="mt-1 leading-snug">{entry.event.note}</p>
                              ) : null}
                            </div>
                          )}
                        </div>
                      ))}
                    </div>
                  </details>
                ) : null}

                {shouldRenderOrderSection("commercial") ? (
                  <OrderCommercialSubNav
                    activeSubTab={activeCommercialSubTab}
                    servicesCount={leistungMetrics.total}
                    externalInvoicesCount={externalInvoiceMetrics.total}
                    lang={lang}
                    onSelect={(sub) =>
                      syncQuery({
                        section: "commercial",
                        sub: sub === "services" ? null : sub,
                      })
                    }
                  />
                ) : null}

                {shouldRenderOrderSection("commercial") && activeCommercialSubTab === "basket" ? (
                  <OrderBasketPanel
                    orderId={orderDetail.id}
                    patientId={detailPatientId || null}
                    currency={orderDetail.currency || "EUR"}
                    lang={lang}
                    currentUserId={user?.id ?? null}
                    canEdit={basketEditable}
                    canBill={basketBillable}
                    billingView={user?.role === "ceo" || user?.role === "billing"}
                    reloadNonce={reloadNonce}
                    onChanged={() => setReloadNonce((current) => current + 1)}
                    outlayDraft={basketOutlayDraft}
                    onOutlayDraftUsed={clearBasketOutlayDraft}
                    canRecordPayment={
                      (user?.role === "ceo" || user?.role === "billing") && hasCapability(user, "company_finance.edit")
                    }
                  />
                ) : null}

                {shouldRenderOrderSection("commercial") && activeCommercialSubTab === "services" ? (
                  <>
                    <OrderQuotesEmbeddedPanel
                      orderId={orderDetail.id}
                      currency={orderDetail.currency || "EUR"}
                      lang={lang}
                      reloadNonce={reloadNonce}
                      canCreateQuote={
                        !orderStepsLocked &&
                        (permissions.canManagePhase ||
                          hasCapability(user, "invoices.finance"))
                      }
                      openEstimateOutdated={
                        orderDetail.process_gates?.open_estimate_outdated ?? null
                      }
                      onChanged={triggerReload}
                    />

                    <section className="min-w-0 overflow-hidden rounded-xl border border-border/70 bg-card">
                      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/60 px-4 py-3">
                        <div className="flex flex-wrap items-center gap-2">
                          <h2 className={tokens.text.sectionTitle}>
                            <SectionHeading icon={BriefcaseMedical}>
                              {tx.providers_services}
                            </SectionHeading>
                          </h2>
                          {leistungMetrics.total > 0 ? (
                            <StatusChip tone="neutral" className="py-0 text-[11px] leading-5 tabular-nums">
                              {leistungMetrics.total}
                            </StatusChip>
                          ) : null}
                        </div>
                        {permissions.canAddLeistung && !orderStepsLocked ? (
                          <div className="flex flex-wrap gap-2">
                            <Button
                              type="button"
                              size="sm"
                              className="h-8 rounded-lg px-3"
                              disabled={orderPaused}
                              title={orderPaused ? orderPausedTitle : undefined}
                              onClick={() => resetLeistungDialog(true)}
                            >
                              <Plus className="size-4" />
                              {t.orders_add_service}
                            </Button>
                            <Button
                              type="button"
                              variant="outline"
                              size="sm"
                              className="h-8 rounded-lg px-3"
                              disabled={orderPaused}
                              title={orderPaused ? orderPausedTitle : undefined}
                              onClick={() => setServiceGroupWizardOpen(true)}
                            >
                              <Plus className="size-4" />
                              {t.orders_service_group_wizard_create}
                            </Button>
                          </div>
                        ) : null}
                      </div>

                      {estimateLeistungen.length > 0 || serviceGroupMetrics.total > 0 ? (
                        <div className="flex flex-wrap items-center gap-x-6 gap-y-2 border-b border-border/60 bg-muted/20 px-4 py-2.5">
                          <dl className="shrink-0">
                            <dt className="text-[11px] font-medium leading-4 text-muted-foreground">
                              {lang === "de" ? "Auftragssumme (brutto)" : "Сумма заказа (с НДС)"}
                            </dt>
                            <dd className="inline-flex flex-wrap items-baseline gap-x-1.5 font-mono text-sm font-semibold leading-snug tabular-nums text-foreground">
                              <span>
                                {formatMoney(
                                  estimateLeistungen.length > 0
                                    ? (orderDetail.total_estimated ?? leistungMetrics.gross)
                                    : leistungMetrics.gross,
                                )}
                              </span>
                              <span className="text-[11px] font-normal text-muted-foreground">
                                <span className="font-sans">{lang === "de" ? "netto " : "нетто "}</span>
                                {formatMoney(leistungMetrics.net)}
                              </span>
                            </dd>
                          </dl>
                          {leistungMetrics.awaitingApproval > 0 ? (
                            <dl className="shrink-0">
                              <dt className="text-[11px] font-medium leading-4 text-muted-foreground">
                                {t.orders_services_pending_approval_label}
                              </dt>
                              <dd className="font-mono text-sm font-semibold leading-snug tabular-nums text-amber-700 dark:text-amber-300">
                                {leistungMetrics.awaitingApproval}
                              </dd>
                            </dl>
                          ) : null}
                          {leistungMetrics.approved > 0 ? (
                            <dl className="shrink-0">
                              <dt className="text-[11px] font-medium leading-4 text-muted-foreground">
                                {t.orders_services_approved_label}
                              </dt>
                              <dd className="font-mono text-sm font-semibold leading-snug tabular-nums text-emerald-700 dark:text-emerald-300">
                                {leistungMetrics.approved}
                              </dd>
                            </dl>
                          ) : null}
                          {serviceGroupMetrics.total > 0 ? (
                            <dl className="shrink-0">
                              <dt className="text-[11px] font-medium leading-4 text-muted-foreground">
                                {t.orders_service_group_split_title}
                              </dt>
                              <dd className="font-mono text-sm font-semibold leading-snug tabular-nums text-foreground">
                                {serviceGroupMetrics.total}
                              </dd>
                            </dl>
                          ) : null}
                        </div>
                      ) : null}

                      <div className="space-y-2 p-3">
                        {estimateLeistungen.length === 0 ? (
                          <EmptyState
                            title={lang === "de" ? "Noch keine Leistungen hinzugefügt" : "Услуги ещё не добавлены"}
                          />
                        ) : (
                          estimateLeistungen.map((leistung, index) => {
                            const lineAmounts = leistungLineAmounts(leistung);
                            const taxonomyLabel = providerTaxonomyLabel(
                              leistung,
                              lang,
                            );
                            const hasProvider = Boolean(leistung.provider_id || leistung.provider_name);
                            const hasDoctor = Boolean(
                              (leistung.provider_id && leistung.doctor_id) || leistung.doctor_name,
                            );
                            const providerValue = leistung.provider_id ? (
                              <StaffLink
                                to={`/providers/${leistung.provider_id}?return_to=/orders/${orderDetail.id}`}
                                className="min-w-0 max-w-full break-words text-left font-semibold text-sky-700 hover:text-sky-800"
                              >
                                {leistung.provider_name || t.orders_open_provider}
                              </StaffLink>
                            ) : (
                              leistung.provider_name || t.orders_unlinked
                            );
                            const doctorValue =
                              leistung.provider_id && leistung.doctor_id ? (
                                <StaffLink
                                  to={`/appointments?provider=${leistung.provider_id}&doctor=${leistung.doctor_id}`}
                                  className="min-w-0 max-w-full break-words text-left font-semibold text-sky-700 hover:text-sky-800"
                                >
                                  {leistung.doctor_name ||
                                    t.orders_open_doctor_context}
                                </StaffLink>
                              ) : (
                                leistung.doctor_name || t.orders_not_specified
                              );
                            const supportingDocumentValue =
                              leistung.external_document_id ? (
                                <div className="inline-flex flex-wrap items-center gap-1">
                                <button
                                  type="button"
                                  className="min-w-0 max-w-full break-words text-left font-semibold text-sky-700 hover:text-sky-800"
                                  onClick={() =>
                                    staffGo(detailDocumentsHref)
                                  }
                                >
                                  {leistung.external_document_auto_name ||
                                    leistung.external_document_filename ||
                                    t.orders_open_linked_document}
                                </button>
                                <DocumentSignatureAction documentId={leistung.external_document_id} title={leistung.external_document_auto_name || leistung.external_document_filename || t.orders_open_linked_document} iconOnly />
                                </div>
                              ) : leistung.is_cost_passthrough ? (
                                t.orders_supporting_document_auto_link_hint
                              ) : (
                                t.orders_unlinked
                              );
                            const agencyServiceValue =
                              leistung.agency_service_name || leistung.agency_service_key
                                ? agencyServiceNameLabel(
                                    leistung.agency_service_key,
                                    leistung.agency_service_name,
                                    t,
                                  )
                                : t.orders_not_catalog_linked;
                            // Name and catalogue description in the UI language; the line keeps
                            // the German text for documents (QA 2026-10-11 C-09).
                            const catalogDescription = agencyServiceLineDescription(
                              leistung.agency_service_key,
                              orderServiceDescriptionText(
                                leistung.agency_service_description_snapshot
                                  ?? leistung.agency_service_description,
                                orderDetail,
                              ),
                              t,
                            );
                            const leistungTitle = agencyServiceLineDisplayName(
                              normalizeLeistungDescription(leistung.description),
                              agencyServices.find((service) => service.id === leistung.agency_service_id),
                              t,
                              lang,
                            );
                            const showDistinctAgencyBadge =
                              Boolean(leistung.agency_service_name || leistung.agency_service_key) &&
                              agencyServiceValue.trim().toLowerCase() !==
                                leistungTitle.trim().toLowerCase();
                            const billingStatus =
                              leistung.billing_status ?? "not_invoiced";
                            const invoiceReferences =
                              leistung.invoice_references ?? [];
                            const cancellation =
                              leistungCancellationNote(leistung);
                            const discountPercent = Number(leistung.discount_percent ?? 0);
                            const plannedPartnerCostGross =
                              numberFromUnknown(leistung.planned_partner_cost_gross) ?? 0;
                            const hasDelivered = Boolean(leistung.service_date || leistung.delivered_at);
                            const canEditServiceDate =
                              permissions.canApproveLeistung &&
                              Boolean(leistung.delivered_at) &&
                              (leistung.status === "delivered" || leistung.status === "approved") &&
                              !leistung.source_interpreter_report_id &&
                              !leistung.source_medical_appointment_id &&
                              !leistung.source_service_group_id &&
                              invoiceReferences.length === 0;
                            const deliveredDisplay = leistung.service_date
                              ? formatAppDate(leistung.service_date) || leistung.service_date
                              : formatDateTimeLabel(leistung.delivered_at);
                            const detailsExpanded = Boolean(expandedLeistungIds[leistung.id]);
                            const lineNotes = readableServiceLineNotes(leistung.notes, lang);

                            return (
                              <article
                                key={leistung.id}
                                className="overflow-hidden rounded-xl border border-border/80 bg-card"
                              >
                                <div className="flex flex-col gap-2 px-3.5 py-2.5 sm:flex-row sm:items-start sm:justify-between">
                                  <div className="min-w-0 flex-1">
                                    <div className="flex items-start gap-2.5">
                                      <div className="mt-0.5 flex size-6 shrink-0 items-center justify-center rounded-full border border-border bg-muted/40 text-[11px] font-semibold text-muted-foreground tabular-nums">
                                        {index + 1}
                                      </div>
                                      <div className="min-w-0 flex-1">
                                        <div className="flex flex-wrap items-center gap-1.5">
                                          <h3 className="min-w-0 max-w-full break-words text-[13.5px] font-semibold leading-snug text-foreground">
                                            {leistungTitle}
                                          </h3>
                                          <Badge
                                            variant="outline"
                                            className={cn(
                                              "rounded-full px-2 py-0 text-[11px] leading-5",
                                              statusClassName(leistung.status),
                                            )}
                                          >
                                            {leistungStatusLabel(leistung.status)}
                                          </Badge>
                                          <Badge
                                            variant="outline"
                                            className={cn(
                                              "rounded-full px-2 py-0 text-[11px] leading-5",
                                              leistungBillingStatusClass(billingStatus),
                                            )}
                                          >
                                            {leistungBillingStatusLabel(billingStatus)}
                                          </Badge>
                                          <Badge
                                            variant="outline"
                                            data-testid="leistung-invoiced-quantity"
                                            className="rounded-full px-2 py-0 text-[11px] leading-5 tabular-nums text-muted-foreground"
                                          >
                                            {lang === "de" ? "Abgerechnet" : "Выставлено"}:{" "}
                                            <span className="ml-1 font-medium text-foreground">
                                              {formatNumber(leistung.invoiced_quantity ?? 0, locale)} /{" "}
                                              {formatNumber(leistung.quantity, locale)}
                                            </span>
                                          </Badge>
                                          {leistung.is_cost_passthrough ? (
                                            <Badge
                                              variant="outline"
                                              className="rounded-full border-violet-200 bg-violet-100 px-2 py-0 text-[11px] leading-5 text-violet-700"
                                            >
                                              {t.orders_cost_pass_through_badge}
                                            </Badge>
                                          ) : null}
                                          {leistung.source_interpreter_report_id ? (
                                            <Badge
                                              variant="outline"
                                              className="rounded-full border-emerald-200 bg-emerald-100 px-2 py-0 text-[11px] leading-5 text-emerald-700"
                                            >
                                              {
                                                t.orders_auto_billed_from_interpreter_report
                                              }
                                            </Badge>
                                          ) : null}
                                          {leistung.source_medical_appointment_id ? (
                                            <Badge
                                              variant="outline"
                                              className="rounded-full border-amber-200 bg-amber-100 px-2 py-0 text-[11px] leading-5 text-amber-700"
                                            >
                                              {
                                                t.orders_auto_billed_from_completed_appointment
                                              }
                                            </Badge>
                                          ) : null}
                                          {leistung.source_order_amendment_id ? (
                                            <Badge
                                              variant="outline"
                                              className="rounded-full border-orange-200 bg-orange-100 px-2 py-0 text-[11px] leading-5 text-orange-800"
                                            >
                                              {lang === "de"
                                                ? "Genehmigte Betragsänderung"
                                                : "Одобренное изменение суммы"}
                                            </Badge>
                                          ) : null}
                                          {showDistinctAgencyBadge ? (
                                            <Badge
                                              variant="outline"
                                              className="rounded-full border-sky-200 bg-sky-100 px-2 py-0 text-[11px] leading-5 text-sky-700"
                                            >
                                              {agencyServiceValue}
                                            </Badge>
                                          ) : null}
                                          {taxonomyLabel ? (
                                            <Badge variant="outline" className="h-auto max-w-full whitespace-normal break-words rounded-full px-2 py-0 text-left text-[11px] leading-5">
                                              {taxonomyLabel}
                                            </Badge>
                                          ) : null}
                                        </div>
                                        {catalogDescription?.trim() && !detailsExpanded ? (
                                          <p
                                            title={catalogDescription.trim()}
                                            className="mt-1 line-clamp-1 max-w-3xl text-[11.5px] leading-4 text-muted-foreground"
                                          >
                                            {catalogDescription.trim().replace(/\s+/g, " ")}
                                          </p>
                                        ) : null}
                                        {cancellation ? (
                                          <div
                                            className="mt-1.5 max-w-3xl rounded-md border border-rose-200 bg-rose-50 px-2.5 py-1.5 text-xs leading-snug text-rose-800"
                                            data-testid="leistung-cancellation-note"
                                          >
                                            <span className="font-semibold">
                                              {lang === "de" ? "Storniert" : "Отменено"}
                                              {cancellation.cancelledAt
                                                ? ` · ${formatDateTimeLabel(cancellation.cancelledAt)}`
                                                : ""}
                                            </span>
                                            {cancellation.reason ? (
                                              <span className="ml-1.5 whitespace-pre-wrap break-words">
                                                · {lang === "de" ? "Grund" : "Причина"}:{" "}
                                                {cancellation.reason}
                                              </span>
                                            ) : null}
                                          </div>
                                        ) : null}
                                      </div>
                                    </div>
                                  </div>

                                  <div className="shrink-0 sm:pl-4 sm:text-right">
                                    {leistung.status === "cancelled" ? (
                                      // A cancelled line adds nothing to the order total.
                                      <div
                                        className="text-xs leading-5 text-muted-foreground"
                                        data-testid="leistung-cancelled-total"
                                      >
                                        {lang === "de"
                                          ? "Storniert – zählt nicht zur Auftragssumme."
                                          : "Отменена — не входит в сумму заказа."}
                                      </div>
                                    ) : (
                                      <div className="money">
                                        <div className="text-base font-semibold leading-tight text-foreground">
                                          {formatMoney(lineAmounts.gross, leistung.currency)}
                                        </div>
                                        <div className="mt-0.5 text-[11px] leading-4 text-muted-foreground">
                                          {formatNumber(leistung.quantity, locale)} ×{" "}
                                          {formatMoney(leistung.unit_price, leistung.currency)}
                                          {discountPercent > 0
                                            ? ` · −${formatNumber(leistung.discount_percent, locale)}%`
                                            : ""}
                                          {" · "}
                                          {leistungVatLabel(leistung, locale, lang)}
                                          {" · "}
                                          {lang === "de" ? "netto " : "нетто "}
                                          {formatMoney(lineAmounts.net, leistung.currency)}
                                        </div>
                                      </div>
                                    )}
                                  </div>
                                </div>

                                <div
                                  className="flex flex-wrap items-center gap-x-4 gap-y-1 border-t border-border/60 bg-muted/15 px-3.5 py-1.5 text-xs empty:hidden"
                                  data-testid="leistung-facts"
                                >
                                  {invoiceReferences.length > 0 ? (
                                    <span className="inline-flex flex-wrap items-center gap-1">
                                      <span className="text-muted-foreground">
                                        {lang === "de" ? "Rechnungen" : "Счета"}:
                                      </span>
                                      {invoiceReferences.map((invoice) => (
                                        <button
                                          key={invoice.invoice_id}
                                          type="button"
                                          className={cn(
                                            "rounded-full border border-border bg-background px-2 py-0.5 text-[11px] font-semibold text-sky-700 hover:border-sky-300 hover:text-sky-800",
                                            invoice.line_credited && "text-muted-foreground line-through",
                                          )}
                                          onClick={() =>
                                            staffGo(`/invoices?invoice=${invoice.invoice_id}`)
                                          }
                                          title={`${formatMoney(invoice.line_gross, leistung.currency)} · ${leistungBillingStatusLabel(invoice.line_credited ? "credited" : billingStatus)}`}
                                        >
                                          {invoice.invoice_number ||
                                            (lang === "de" ? "Rechnung" : "Счёт")}
                                        </button>
                                      ))}
                                    </span>
                                  ) : null}
                                  {hasProvider ? (
                                    <span className="inline-flex items-center gap-1 text-muted-foreground">
                                      <span>{t.common_provider}:</span>
                                      <span className="text-foreground">{providerValue}</span>
                                    </span>
                                  ) : null}
                                  {hasDoctor ? (
                                    <span className="inline-flex items-center gap-1 text-muted-foreground">
                                      <span>{t.common_doctor}:</span>
                                      <span className="text-foreground">{doctorValue}</span>
                                    </span>
                                  ) : null}
                                  {hasDelivered ? (
                                    <span className="inline-flex items-center gap-1 text-muted-foreground">
                                      <span>{l("orders_erbracht")}:</span>
                                      <span className="font-medium text-foreground">{deliveredDisplay}</span>
                                      {canEditServiceDate ? (
                                        <button
                                          type="button"
                                          data-testid="leistung-service-date-edit"
                                          aria-label={lang === "de" ? "Leistungsdatum ändern" : "Изменить дату оказания"}
                                          title={lang === "de" ? "Leistungsdatum ändern" : "Изменить дату оказания"}
                                          className="inline-flex size-5 items-center justify-center rounded text-muted-foreground hover:bg-muted hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                                          onClick={() =>
                                            setDeliverLeistungTarget({
                                              id: leistung.id,
                                              name: normalizeLeistungDescription(leistung.description),
                                              correctDate: leistung.service_date ?? "",
                                            })
                                          }
                                        >
                                          <Pencil aria-hidden="true" className="size-3" />
                                        </button>
                                      ) : null}
                                    </span>
                                  ) : null}
                                  {leistung.approved_at ? (
                                    <span className="inline-flex items-center gap-1 text-muted-foreground">
                                      <span>{l("orders_freigegeben_2")}:</span>
                                      <span className="font-medium text-foreground">
                                        {formatDateTimeLabel(leistung.approved_at)}
                                      </span>
                                    </span>
                                  ) : null}
                                  {permissions.canManagePartnerCosts && plannedPartnerCostGross > 0 ? (
                                    <span className="inline-flex items-center gap-1 tabular-nums text-muted-foreground">
                                      <span>{lang === "de" ? "Partnerkosten" : "Затраты на партнёра"}:</span>
                                      <span className="money font-medium text-foreground">
                                        {formatMoney(leistung.planned_partner_cost_gross, leistung.currency)}
                                      </span>
                                    </span>
                                  ) : null}
                                  {leistung.external_document_id || leistung.is_cost_passthrough ? (
                                    <span className="inline-flex items-center gap-1 text-muted-foreground">
                                      <span>{t.orders_supporting_document}:</span>
                                      <span className="text-foreground">{supportingDocumentValue}</span>
                                    </span>
                                  ) : null}
                                </div>

                                <div
                                  className="flex flex-wrap items-center gap-1.5 border-t border-border/50 px-3.5 py-1.5"
                                  data-testid="leistung-actions"
                                >
                                    {permissions.canApproveLeistung &&
                                    !leistung.delivered_at &&
                                    leistung.status !== "cancelled" &&
                                    // Billed estimated outlays are a placeholder, never delivered (QA3 C S1-1).
                                    // Pre-invoiced interpreter hour pools are settled from approved interpreter reports.
                                    !(leistung.status === "invoiced" && leistung.is_cost_passthrough &&
                                      leistung.description.trim() === "Voraussichtliche Auslagen") &&
                                    !(leistung.status === "invoiced" && !leistung.approved_at &&
                                      !leistung.source_medical_appointment_id &&
                                      (leistung.agency_service_key_snapshot ?? leistung.agency_service_key) === "interpreter_hours") ? (
                                      <Button
                                        size="sm"
                                        className={LEISTUNG_PRIMARY_ACTION_CLASS}
                                        onClick={() =>
                                          void handleDeliverLeistung(leistung.id)
                                        }
                                        disabled={
                                          approvingLeistungId === leistung.id
                                        }
                                      >
                                        {approvingLeistungId === leistung.id ? (
                                          <LoaderCircle className="size-3.5 animate-spin" />
                                        ) : (
                                          <CheckCircle2 className="size-3.5" />
                                        )}
                                        {lang === "de" ? "Als erbracht markieren" : "Отметить как оказанную"}
                                      </Button>
                                    ) : null}
                                    {permissions.canApproveLeistung &&
                                    leistung.status === "delivered" ? (
                                      <Button
                                        size="sm"
                                        className={LEISTUNG_PRIMARY_ACTION_CLASS}
                                        onClick={() =>
                                          void handleApproveLeistung(leistung.id)
                                        }
                                        disabled={
                                          approvingLeistungId === leistung.id
                                        }
                                      >
                                        {approvingLeistungId === leistung.id ? (
                                          <LoaderCircle className="size-3.5 animate-spin" />
                                        ) : (
                                          <CheckCircle2 className="size-3.5" />
                                        )}
                                        {t.orders_approve}
                                      </Button>
                                    ) : null}
                                    {permissions.canManagePartnerCosts && leistung.status !== "cancelled" ? (
                                      <Button
                                        type="button"
                                        variant="outline"
                                        size="sm"
                                        className="h-7 rounded-md px-2.5 text-xs"
                                        onClick={() => {
                                          setPlannedCostError(null);
                                          setPlannedCostEditor({
                                            leistungId: leistung.id,
                                            serviceName: normalizeLeistungDescription(leistung.description),
                                            amounts: partnerCostAmountsFrom(
                                              leistung.planned_partner_cost_net,
                                              leistung.planned_partner_cost_vat,
                                              leistung.planned_partner_cost_gross,
                                            ),
                                            reason: "",
                                            requestId: crypto.randomUUID(),
                                          });
                                        }}
                                      >
                                        {lang === "de" ? "Geplante Partnerkosten bearbeiten" : "Изменить плановые затраты на партнёра"}
                                      </Button>
                                    ) : null}
                                  <div className="ml-auto flex flex-wrap items-center gap-1">
                                    {canCancelLeistung(
                                      leistung,
                                      permissions.canCancelLeistung,
                                    ) ? (
                                      <Button
                                        type="button"
                                        variant="ghost"
                                        size="sm"
                                        className="h-7 rounded-md px-2 text-xs text-destructive hover:bg-destructive/10 hover:text-destructive"
                                        onClick={() =>
                                          setCancelLeistungTarget({
                                            id: leistung.id,
                                            name: normalizeLeistungDescription(
                                              leistung.description,
                                            ),
                                          })
                                        }
                                        disabled={
                                          approvingLeistungId === leistung.id
                                        }
                                      >
                                        <Ban className="size-3.5" />
                                        {lang === "de" ? "Leistung stornieren" : "Отменить услугу"}
                                      </Button>
                                    ) : null}
                                  <button
                                    type="button"
                                    aria-expanded={detailsExpanded}
                                    onClick={() =>
                                      setExpandedLeistungIds((current) => ({
                                        ...current,
                                        [leistung.id]: !current[leistung.id],
                                      }))
                                    }
                                    className="inline-flex h-7 items-center gap-1 rounded-md px-2 text-xs font-medium text-muted-foreground hover:bg-muted/60 hover:text-foreground"
                                  >
                                    <span>{lang === "de" ? "Details" : "Подробности"}</span>
                                    <ChevronDown
                                      aria-hidden="true"
                                      className={cn(
                                        "size-3.5 transition-transform",
                                        detailsExpanded && "rotate-180",
                                      )}
                                    />
                                  </button>
                                  </div>
                                </div>

                                {detailsExpanded ? (
                                  <div className="space-y-2.5 border-t border-border/60 bg-muted/10 px-3.5 py-2.5">
                                    {catalogDescription?.trim() ? (
                                      <p className="max-w-3xl whitespace-pre-wrap text-xs leading-relaxed text-muted-foreground">
                                        {catalogDescription.trim()}
                                      </p>
                                    ) : null}
                                    <div className="grid grid-cols-2 gap-x-5 gap-y-2 md:grid-cols-3 xl:grid-cols-4">
                                      <LineFact label={t.common_provider} value={providerValue} />
                                      <LineFact label={t.common_doctor} value={doctorValue} />
                                      <LineFact label={t.orders_agency_service} value={agencyServiceValue} />
                                      <LineFact label={t.orders_billing_source} value={billingSourceLabel(leistung, lang)} />
                                      <LineFact label={t.orders_supporting_document} value={supportingDocumentValue} />
                                      {permissions.canManagePartnerCosts ? (
                                        <LineFact
                                          label={lang === "de" ? "Geplante Partnerkosten (brutto)" : "Плановые затраты на партнёра"}
                                          value={
                                            <span className="money">
                                              {formatMoney(leistung.planned_partner_cost_gross, leistung.currency)}
                                            </span>
                                          }
                                        />
                                      ) : null}
                                      {discountPercent > 0 ? (
                                        <LineFact
                                          label={lang === "de" ? "Rabatt" : "Скидка"}
                                          value={
                                            <>
                                              {formatNumber(leistung.discount_percent, locale)} % · −
                                              <span className="money">
                                                {formatMoney(
                                                  moneyLineDiscount(
                                                    Number(leistung.quantity ?? 0),
                                                    Number(leistung.unit_price_snapshot ?? leistung.unit_price ?? 0),
                                                    discountPercent,
                                                  ),
                                                  leistung.currency,
                                                )}
                                              </span>
                                            </>
                                          }
                                        />
                                      ) : null}
                                      <LineFact label={l("orders_erbracht")} value={deliveredDisplay} />
                                      <LineFact label={l("orders_freigegeben_2")} value={formatDateTimeLabel(leistung.approved_at)} />
                                    </div>
                                  </div>
                                ) : null}

                                {/* Discount and tax profile sit under «Подробности» (owner 2026-11-30). */}
                                {detailsExpanded && permissions.canAddLeistung && !orderStepsLocked
                                  && leistung.status !== "cancelled" && leistung.status !== "invoiced"
                                  && invoiceReferences.length === 0 ? (
                                  <OrderLineTermsEditor
                                    key={`${leistung.id}:${String(leistung.discount_percent ?? "")}:${leistung.tax_profile_id ?? ""}`}
                                    discountPercent={leistung.discount_percent}
                                    taxProfileId={leistung.tax_profile_id}
                                    isCostPassthrough={Boolean(leistung.is_cost_passthrough)}
                                    profiles={workspaceTaxProfiles}
                                    lang={lang === "de" ? "de" : "ru"}
                                    onSave={async (payload) => {
                                      await withSignedTermsConfirmation(
                                        (confirmSignatureReset) => updateOrderLeistungTerms(orderDetail.id, leistung.id, {
                                          ...payload,
                                          confirm_signature_reset: confirmSignatureReset,
                                        }),
                                        askSignedTermsChange,
                                      );
                                      triggerReload();
                                    }}
                                  />
                                ) : null}
                                {lineNotes ? (
                                  <div className="whitespace-pre-line border-t border-border/60 px-3.5 py-2 text-xs leading-snug text-muted-foreground">
                                    {lineNotes}
                                  </div>
                                ) : null}
                              </article>
                            );
                          })
                        )}
                      </div>
                    </section>

                    <details className="group overflow-hidden rounded-xl border border-border/70 bg-card">
                      <summary className="flex cursor-pointer list-none items-center justify-between gap-2 px-4 py-3 text-sm font-semibold text-foreground hover:bg-muted/30 [&::-webkit-details-marker]:hidden">
                        <SectionHeading icon={Coins}>
                          {lang === "de" ? "Betragsänderungen" : "Изменения суммы"}
                        </SectionHeading>
                        <ChevronDown className="size-4 shrink-0 text-muted-foreground transition-transform group-open:rotate-180" />
                      </summary>
                      <div className="border-t border-border/60 p-4">
                        <OrderAmendmentsPanel
                          key={orderDetail.id}
                          orderId={orderDetail.id}
                          refreshKey={reloadNonce}
                          onChanged={triggerReload}
                          currentUserId={user?.id ?? null}
                          canManage={
                            canManageOrderGroupAndAmendments &&
                            !orderStepsLocked &&
                            Boolean(orderDetail.patient_id)
                          }
                        />
                      </div>
                    </details>

                    <details
                      open={orderServiceGroups.length > 0}
                      className="group overflow-hidden rounded-xl border border-border/70 bg-card"
                    >
                      <summary className="flex cursor-pointer list-none items-center justify-between gap-2 px-4 py-3 text-sm font-semibold text-foreground hover:bg-muted/30 [&::-webkit-details-marker]:hidden">
                        <SectionHeading icon={Split}>
                          {t.orders_service_group_split_title}
                          {orderServiceGroups.length > 0
                            ? ` (${orderServiceGroups.length})`
                            : ""}
                        </SectionHeading>
                        <ChevronDown className="size-4 shrink-0 text-muted-foreground transition-transform group-open:rotate-180" />
                      </summary>
                      <div className="space-y-3 border-t border-border/60 p-4">
                        {serviceGroupsError ? (
                          <Banner tone="error" withIcon>
                            {serviceGroupsError}
                          </Banner>
                        ) : null}
                        {serviceGroupsLoading ? (
                          <div className="rounded-xl border border-border/50 bg-muted/25 px-4 py-5 text-sm text-muted-foreground">
                            {t.orders_service_groups_loading}
                          </div>
                        ) : null}
                        {orderServiceGroups.map((group) => (
                          <OrderServiceGroupPanel
                            key={group.id}
                            group={{
                              ...group,
                              participants: group.participants ?? [],
                            }}
                            preview={serviceGroupPreviews[group.id] ?? null}
                            generating={generatingServiceGroupId === group.id}
                            onGenerate={
                              permissions.canAddLeistung && !orderStepsLocked && !orderPaused
                                ? (overrideDuplicates) =>
                                    void handleGenerateServiceGroupLines(
                                      group.id,
                                      overrideDuplicates,
                                    )
                                : undefined
                            }
                          />
                        ))}
                        {!serviceGroupsLoading &&
                        !serviceGroupsError &&
                        orderServiceGroups.length === 0 ? (
                          <EmptyState
                            title={l("orders_keine_servicegruppen")}
                            description={l("orders_erstellen_sie_eine_gruppe_um_leistungen_aus_beteiligten")}
                          />
                        ) : null}
                      </div>
                    </details>

                    <details className="group overflow-hidden rounded-xl border border-border/70 bg-card">
                      <summary className="flex cursor-pointer list-none items-center justify-between gap-2 px-4 py-3 text-sm font-semibold text-foreground hover:bg-muted/30 [&::-webkit-details-marker]:hidden">
                        <SectionHeading icon={UsersRound}>
                          {lang === "de" ? "Auftragsgruppe" : "Групповой заказ"}
                        </SectionHeading>
                        <ChevronDown className="size-4 shrink-0 text-muted-foreground transition-transform group-open:rotate-180" />
                      </summary>
                      <div className="border-t border-border/60 p-4">
                        <OrderGroupPanel
                          key={orderDetail.id}
                          orderId={orderDetail.id}
                          refreshKey={`${String(orderDetail.total_estimated ?? "")}|${orderDetail.leistungen?.length ?? 0}`}
                          canManage={canManageOrderGroupAndAmendments}
                          onPayerSaved={() => setReloadNonce((current) => current + 1)}
                        />
                      </div>
                    </details>
                  </>
                ) : null}

                {shouldRenderOrderSection("commercial") && activeCommercialSubTab === "invoices" ? (
                  <>
                    <OrderPatientInvoicesPanel
                      orderId={orderDetail.id}
                      patientId={detailPatientId}
                      currency={orderDetail.currency || "EUR"}
                      lang={lang}
                      reloadNonce={reloadNonce}
                      invoicesHref={detailInvoicesHref}
                      canCreateInvoice={hasCapability(user, "invoices.finance")}
                      orderStepsLocked={orderStepsLocked}
                      economicsFigures={orderInvoiceStripFigures(
                        orderEconomics?.order_id === orderDetail.id ? orderEconomics.actual : null,
                      )}
                      onChanged={triggerReload}
                    />

                    <OrderFullEconomicsCard
                      orderDetail={orderDetail}
                      orderEconomics={orderEconomics}
                      orderEconomicsLoading={orderEconomicsLoading}
                      orderEconomicsError={orderEconomicsError}
                      lang={lang}
                      locale={locale}
                      loadingLabel={t.common_loading}
                      openInvoicesLabel={t.finance_order_open_invoices}
                      advanceAvailableLabel={t.finance_order_advance_available}
                      patientCreditLabel={t.finance_order_patient_credit}
                      formatMoney={formatMoney}
                      formatOptionalMoney={formatOptionalMoney}
                      formatNumber={formatNumber}
                    />
                  </>
                ) : null}

                {shouldRenderOrderSection("commercial") && activeCommercialSubTab === "supplier-invoices" ? (
                  <OrderSupplierInvoicesPanel
                    orderId={orderDetail.id}
                    currency={orderDetail.currency || "EUR"}
                    invoices={orderDetail.external_invoices ?? []}
                    leistungen={orderDetail.leistungen}
                    metrics={externalInvoiceMetrics}
                    lang={lang}
                    canManage={permissions.canManageExternalInvoices}
                    canDecidePayment={permissions.canDecideExternalInvoicePayment}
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
                    onCreateClick={() => resetExternalInvoiceDialog(true)}
                    onOpenDocument={(documentId) => {
                      const inv = (orderDetail.external_invoices ?? []).find(
                        (item) => item.source_document_id === documentId,
                      );
                      openDetachedDocument({
                        documentId,
                        title: inv?.external_invoice_number || t.orders_open_linked_document,
                      });
                    }}
                    onServiceChange={(invoiceId, orderLeistungId) =>
                      void handleExternalInvoiceServiceChange(invoiceId, orderLeistungId)
                    }
                    onOpenAllocation={(invoiceId) => setExternalInvoiceAllocationId(invoiceId)}
                    onMarkDelivered={(invoiceId) =>
                      void handleMarkExternalInvoiceDelivered(invoiceId)
                    }
                    onUpdateStatus={(invoiceId, status, paidBy) =>
                      void handleUpdateExternalInvoiceStatus(invoiceId, status, paidBy)
                    }
                    onPayViaCompanyBalance={(invoiceId) => {
                      const invoice = (orderDetail.external_invoices ?? []).find(
                        (item) => item.id === invoiceId,
                      );
                      if (!invoice) return;
                      const invCurrency = invoice.currency || orderDetail.currency || "EUR";
                      setProviderSettlementAccounts([]);
                      setProviderSettlementTarget({
                        id: invoice.id,
                        external_invoice_number: invoice.external_invoice_number,
                        source_document_id: invoice.source_document_id ?? null,
                        source_document_name: null,
                        invoice_date: invoice.invoice_date,
                        due_date: invoice.due_date,
                        status: invoice.status,
                        paid_by: invoice.paid_by,
                        liability_kind:
                          invoice.status === "expected"
                            ? "expected"
                            : invoice.status === "paid"
                              ? "settled"
                              : "payable",
                        amount_gross: String(invoice.amount_gross ?? "0"),
                        company_paid_gross: String(invoice.company_paid_gross ?? "0"),
                        remaining_gross: String(
                          invoice.provider_liability_gross ?? invoice.amount_gross ?? "0",
                        ),
                        settlement_status: invoice.provider_settlement_status ?? "unpaid",
                        latest_payment_on: invoice.paid_at
                          ? String(invoice.paid_at).slice(0, 10)
                          : null,
                        payment_count: 0,
                        order_id: orderDetail.id,
                        order_number: orderDetail.order_number,
                        patient_id: orderDetail.patient_id,
                        patient_pid: orderDetail.patient_pid ?? null,
                        patient_name: orderDetail.patient_name || "",
                        provider_id: invoice.provider_id,
                        provider_name: invoice.provider_name,
                        updated_at: invoice.updated_at,
                      });
                      void fetchCompanyFinancialAccounts(invCurrency, true)
                        .then((data) => setProviderSettlementAccounts(data.items ?? []))
                        .catch(() => setProviderSettlementAccounts([]));
                    }}
                  />
                ) : null}
              </div>
            )}
          </AdminSheetScaffold>
      </SheetContent>
      </Sheet>

      <ExternalInvoiceAllocationSheet
        open={Boolean(externalInvoiceAllocationId)}
        orderId={selectedOrderId ?? ""}
        externalInvoiceId={externalInvoiceAllocationId}
        onOpenChange={(open) => {
          if (!open) setExternalInvoiceAllocationId(null);
        }}
        onChanged={triggerReload}
      />

      <ProviderSettlementDialog
        liability={providerSettlementTarget}
        accounts={providerSettlementAccounts}
        locale={locale}
        onClose={() => setProviderSettlementTarget(null)}
        onChanged={triggerReload}
      />

      <Sheet
        requireChanges
        dirty={debtDirty}
        open={debtManagementSheetOpen}
        onOpenChange={(open) => {
          if (!open && !processGateBusy) {
            setDebtManagementSheetOpen(false);
            setProcessGateError(null);
          }
        }}
      >
        <SheetContent
          side="right"
          className="w-full border-l border-border p-0 sm:max-w-xl"
        >
          <form
            className="flex h-full min-h-0 flex-col"
            onSubmit={(event) => {
              event.preventDefault();
              void handleSaveDebtManagement();
            }}
          >
            <AdminSheetScaffold
              icon={Wallet}
              title={l("orders_debt_management")}
              description={l("orders_aktiven_debt_workflow_nachverfolgen_owner_zuweisen_und_d")}
              footer={
                <SheetFormFooter
                  cancelLabel={t.common_cancel}
                  error={processGateError}
                  submitLabel={l("orders_debt_workflow_speichern")}
                  submittingLabel={l("orders_debt_workflow_speichern")}
                  submitting={processGateBusy}
                  submitDisabled={processGateBusy}
                  onCancel={() => {
                    setDebtManagementSheetOpen(false);
                    setProcessGateError(null);
                  }}
                />
              }
              headerClassName="px-4 py-3"
              bodyClassName="min-h-0 overscroll-y-contain px-5 py-4"
            >
              <div className="space-y-4 rounded-xl">
                {orderDetail?.process_gates ? (
                  <div className="grid grid-cols-2 gap-px overflow-hidden rounded-xl border border-border bg-border sm:grid-cols-3">
                    <div className="bg-card px-3 py-3">
                      <div className="text-[11px] text-muted-foreground">
                        {l("orders_uberfallig_2")}
                      </div>
                      <div className="mt-1 font-mono text-sm font-semibold tabular-nums text-foreground">
                        {orderDetail.process_gates.overdue_invoice_count}
                      </div>
                    </div>
                    <div className="bg-card px-3 py-3">
                      <div className="text-[11px] text-muted-foreground">
                        {l("orders_open_balance")}
                      </div>
                      <div className="mt-1 font-mono text-sm font-semibold tabular-nums text-foreground">
                        {formatMoney(
                          orderDetail.process_gates.debt_management
                            ?.outstanding_balance ??
                            orderDetail.process_gates.outstanding_balance ??
                            0,
                        )}
                      </div>
                    </div>
                    <div className="col-span-2 bg-card px-3 py-3 sm:col-span-1">
                      <div className="text-[11px] text-muted-foreground">
                        {l("orders_erledigt")}
                      </div>
                      <div className="mt-1 text-sm font-medium text-foreground">
                        {formatDateTimeLabel(
                          orderDetail.process_gates.debt_management?.resolved_at,
                        )}
                      </div>
                    </div>
                  </div>
                ) : null}

                <div className="grid gap-4 sm:grid-cols-2">
                  <Field label={l("orders_debt_status")}>
                    <NativeComboboxSelect
                      value={processGateForm.debtStatus}
                      onChange={(event) =>
                        setProcessGateForm((current) => ({
                          ...current,
                          debtStatus: event.target.value as OrderProcessGateFormState["debtStatus"],
                        }))
                      }
                      className={selectClassName}
                    >
                      {[
                        "review_required",
                        "payment_plan",
                        "awaiting_payment",
                        "escalated",
                        "cleared",
                        "not_required",
                      ].map((status) => (
                        <option key={status} value={status}>
                          {debtStatusLabel(status)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>

                  <Field label={l("orders_owner")}>
                    <NativeComboboxSelect
                      value={processGateForm.debtOwnerUserId}
                      onChange={(event) =>
                        setProcessGateForm((current) => ({
                          ...current,
                          debtOwnerUserId: event.target.value,
                        }))
                      }
                      className={selectClassName}
                    >
                      <option value="">
                        {l("orders_aktuellen_owner_beibehalten")}
                      </option>
                      {debtOwnerOptions.map((item) => (
                        <option key={item.user_id} value={item.user_id}>
                          {item.user_name} · {roleLabel(item.user_role)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>

                  <Field label={l("orders_letzter_kontakt")}>
                    <Input
                      type="datetime-local"
                      value={processGateForm.debtLastContactAt}
                      onChange={(event) =>
                        setProcessGateForm((current) => ({
                          ...current,
                          debtLastContactAt: event.target.value,
                        }))
                      }
                      className={inputClassName}
                    />
                  </Field>

                  <Field label={l("orders_nachstes_review")}>
                    <Input
                      type="datetime-local"
                      value={processGateForm.debtNextReviewAt}
                      onChange={(event) =>
                        setProcessGateForm((current) => ({
                          ...current,
                          debtNextReviewAt: event.target.value,
                        }))
                      }
                      className={inputClassName}
                    />
                  </Field>

                  <Field
                    label={l("orders_debt_notiz")}
                    className="sm:col-span-2"
                  >
                    <textarea
                      value={processGateForm.debtNote}
                      onChange={(event) =>
                        setProcessGateForm((current) => ({
                          ...current,
                          debtNote: event.target.value,
                        }))
                      }
                      className={textareaClassName}
                      placeholder={l("orders_notiz_zum_debt_workflow")}
                    />
                  </Field>

                  <Field
                    label={l("orders_losungsnotiz")}
                    className="sm:col-span-2"
                  >
                    <textarea
                      value={processGateForm.debtResolutionNote}
                      onChange={(event) =>
                        setProcessGateForm((current) => ({
                          ...current,
                          debtResolutionNote: event.target.value,
                        }))
                      }
                      className={textareaClassName}
                      placeholder={l("orders_losungsnotiz")}
                    />
                  </Field>
                </div>
              </div>
            </AdminSheetScaffold>
          </form>
        </SheetContent>
      </Sheet>

      <Sheet
        requireChanges
        open={plannedCostEditor != null}
        onOpenChange={(open) => {
          if (!open && !plannedCostSaving) {
            setPlannedCostEditor(null);
            setPlannedCostError(null);
          }
        }}
      >
        <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-[620px]">
          {plannedCostEditor ? (
            <form onSubmit={handlePlannedCostSave} className="flex h-full min-h-0 flex-col">
              <AdminSheetScaffold
                icon={Coins}
                title={lang === "de" ? "Geplante Partnerkosten" : "Плановые затраты на партнёра"}
                description={plannedCostEditor.serviceName}
                footer={
                  <SheetFormFooter
                    cancelLabel={t.common_cancel}
                    submitLabel={lang === "de" ? "Änderung speichern" : "Сохранить изменение"}
                    submittingLabel={lang === "de" ? "Wird gespeichert" : "Сохранение"}
                    submitting={plannedCostSaving}
                    submitDisabled={plannedCostSaving}
                    onCancel={() => setPlannedCostEditor(null)}
                  />
                }
                headerClassName="px-4 py-3"
                bodyClassName="min-h-0 space-y-4 px-5 py-4"
              >
                {plannedCostError ? <Banner tone="error" withIcon>{plannedCostError}</Banner> : null}
                <OrderSheetSection icon={Coins} title={lang === "de" ? "Kostenplanung" : "Планирование затрат"}>
                  <div className="grid gap-3">
                    <Field label={lang === "de" ? "Betrag ohne Mehrwertsteuer" : "Сумма без налога"}>
                      <Input
                        inputMode="decimal"
                        value={plannedCostEditor.amounts.net}
                        onChange={(event) => editPlannedCostEditorAmount("net", event.target.value)}
                        className={inputClassName}
                      />
                    </Field>
                    <Field label={lang === "de" ? "Mehrwertsteuer" : "Налог на добавленную стоимость"}>
                      <Input
                        inputMode="decimal"
                        value={plannedCostEditor.amounts.vat}
                        onChange={(event) => editPlannedCostEditorAmount("vat", event.target.value)}
                        className={inputClassName}
                      />
                    </Field>
                    <Field label={lang === "de" ? "Betrag mit Mehrwertsteuer" : "Сумма с налогом"}>
                      <Input
                        inputMode="decimal"
                        value={plannedCostEditor.amounts.gross}
                        onChange={(event) => editPlannedCostEditorAmount("gross", event.target.value)}
                        className={inputClassName}
                      />
                    </Field>
                    <Field label={lang === "de" ? "Grund der Änderung" : "Причина изменения"}>
                      <textarea
                        value={plannedCostEditor.reason}
                        onChange={(event) => setPlannedCostEditor((current) => current ? ({ ...current, reason: event.target.value }) : current)}
                        className={textareaClassName}
                      />
                    </Field>
                  </div>
                </OrderSheetSection>
              </AdminSheetScaffold>
            </form>
          ) : null}
        </SheetContent>
      </Sheet>

      <DeliverLeistungDialog
        orderId={selectedOrderId}
        leistung={deliverLeistungTarget}
        lang={lang}
        unsignedOrder={
          (orderDetail?.phase === "discovery" || orderDetail?.phase === "intake") &&
          !(orderDetail.signed_patient && orderDetail.signed_agency)
        }
        onClose={() => setDeliverLeistungTarget(null)}
        onDelivered={triggerReload}
      />
      <CancelLeistungDialog
        orderId={selectedOrderId}
        leistung={cancelLeistungTarget}
        lang={lang}
        onClose={() => setCancelLeistungTarget(null)}
        onCancelled={() => triggerReload()}
        onStale={() => {
          if (selectedOrderId) clearApiCache(`/orders/${selectedOrderId}`);
          triggerReload();
        }}
      />

      <OrderCancellationDialog
        orderId={orderDetail?.id ?? null}
        open={cancelOrderOpen}
        lang={lang}
        onClose={() => setCancelOrderOpen(false)}
        onCancelled={() => {
          if (orderDetail) clearApiCache(`/orders/${orderDetail.id}`);
          triggerReload();
        }}
      />
      <OrderPauseDialog
        orderId={orderDetail?.id ?? null}
        open={pauseOrderOpen}
        lang={lang}
        onClose={() => setPauseOrderOpen(false)}
        onPaused={() => {
          if (orderDetail) clearApiCache(`/orders/${orderDetail.id}`);
          triggerReload();
        }}
      />

      <Sheet open={externalInvoiceOpen} onOpenChange={resetExternalInvoiceDialog}>
        <SheetContent
          side="right"
          className="w-full border-l border-border p-0 sm:max-w-[860px]"
        >
          <form
            onSubmit={handleCreateExternalInvoice}
            className="flex h-full min-h-0 flex-col"
          >
            <AdminSheetScaffold
              icon={ReceiptText}
              title={t.orders_external_invoice_create_title}
              description={t.orders_external_invoice_create_description}
              footer={
                <SheetFormFooter
                  cancelLabel={t.common_cancel}
                  submitLabel={t.orders_external_invoice_add}
                  submittingLabel={t.orders_external_invoice_add}
                  submitting={externalInvoiceSaving}
                  submitDisabled={externalInvoiceSaving || externalInvoiceParsing}
                  onCancel={() => resetExternalInvoiceDialog(false)}
                />
              }
              headerClassName="px-4 py-3"
              bodyClassName="min-h-0 overscroll-y-contain space-y-4 px-5 py-4"
            >
              {externalInvoiceError ? (
                <Banner tone="error" withIcon>
                  {externalInvoiceError}
                </Banner>
              ) : null}

              {pendingInvoiceAppointmentId ? (
                <div
                  role="status"
                  data-testid="order-external-invoice-visit-banner"
                  className="flex items-start gap-2 rounded-lg border border-sky-200 bg-sky-50/70 px-3 py-2 text-xs text-sky-900 dark:border-sky-900 dark:bg-sky-950/30 dark:text-sky-200"
                >
                  <CalendarClock aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
                  <span>
                    {pendingInvoiceVisitSummary
                      ? lang === "de"
                        ? `Die Rechnung wird nach dem Speichern automatisch dem Termin zugeordnet: ${pendingInvoiceVisitSummary}.`
                        : `После сохранения счёт будет автоматически привязан к визиту: ${pendingInvoiceVisitSummary}.`
                      : lang === "de"
                        ? "Die Rechnung wird nach dem Speichern automatisch dem ausgewählten Termin zugeordnet."
                        : "После сохранения счёт будет автоматически привязан к выбранному визиту."}
                  </span>
                </div>
              ) : null}

              <OrderExternalInvoiceUpload
                lang={lang}
                file={externalInvoiceFile}
                parsing={externalInvoiceParsing}
                preview={externalInvoicePreview}
                parseError={externalInvoiceParseError}
                fileError={externalInvoiceFileError}
                recognizedCount={externalInvoiceRecognizedCount}
                recognizedSupplierName={externalInvoiceSupplierName}
                matchedProviderName={externalInvoiceMatchedProviderName}
                disabled={externalInvoiceSaving}
                onSelectFile={handleSelectExternalInvoiceFile}
                onRetryParse={() => {
                  if (externalInvoiceFile) {
                    void parseExternalInvoiceUpload(externalInvoiceFile);
                  }
                }}
                onClearFile={handleClearExternalInvoiceFile}
              />

              <OrderSheetSection icon={ClipboardList} title={l("orders_grunddaten")}>
                <div className="grid gap-3 md:grid-cols-4">
                  <Field htmlFor="order-external-invoice-externalInvoiceNumber"
                    label={t.orders_external_invoice_number}
                    className="md:col-span-2"
                  >
                    <Input
                      id="order-external-invoice-externalInvoiceNumber"
                      value={externalInvoiceForm.externalInvoiceNumber}
                      onChange={(event) =>
                        setExternalInvoiceForm((current) => ({
                          ...current,
                          externalInvoiceNumber: event.target.value,
                        }))
                      }
                      className={inputClassName}
                    />
                  </Field>
                  <div className="md:col-span-2">
                    <ProviderSelectWithTaxonomyFilter
                      value={externalInvoiceForm.providerId}
                      providers={providers}
                      taxonomyNodes={taxonomyNodes}
                      providerPlaceholder={t.common_not_set}
                      taxonomyPlaceholder={t.providers_category}
                      taxonomyAllLabel={t.providers_all}
                      taxonomyLabel={t.providers_category}
                      providerSelectLabel={t.common_provider}
                      containerClassName="grid-cols-1 sm:grid-cols-2"
                      taxonomySelectClassName={selectClassName}
                      providerSelectClassName={selectClassName}
                      providerLabel={(provider) => provider.name}
                      onChange={(providerId) =>
                        setExternalInvoiceForm((current) => ({
                          ...current,
                          providerId,
                        }))
                      }
                    />
                  </div>
                  <Field htmlFor="order-external-invoice-orderLeistungId"
                    label={lang === "de" ? "Zugeordnete Leistung" : "Связанная услуга"}
                    className="md:col-span-2"
                    required={supplierInvoiceServiceRequired(orderDetail?.leistungen)}
                  >
                    <NativeComboboxSelect
                      id="order-external-invoice-orderLeistungId"
                      value={externalInvoiceForm.orderLeistungId}
                      onChange={(event) =>
                        setExternalInvoiceForm((current) => ({
                          ...current,
                          orderLeistungId: event.target.value,
                        }))
                      }
                      className={selectClassName}
                    >
                      <option value="">
                        {lang === "de" ? "Noch keiner Leistung zugeordnet" : "Пока не связана с услугой"}
                      </option>
                      {supplierInvoiceServiceOptions(orderDetail?.leistungen, externalInvoiceForm.orderLeistungId).map((leistung) => (
                        <option key={leistung.id} value={leistung.id}>
                          {normalizeLeistungDescription(leistung.description)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>
                  <Field htmlFor="order-external-invoice-invoiceDate" label={t.orders_external_invoice_date}>
                    <Input
                      type="date"
                      id="order-external-invoice-invoiceDate"
                      value={externalInvoiceForm.invoiceDate}
                      onChange={(event) =>
                        setExternalInvoiceForm((current) => ({
                          ...current,
                          invoiceDate: event.target.value,
                        }))
                      }
                      className={inputClassName}
                    />
                  </Field>
                  <Field htmlFor="order-external-invoice-dueDate" label={t.orders_external_invoice_due_date}>
                    <Input
                      type="date"
                      id="order-external-invoice-dueDate"
                      value={externalInvoiceForm.dueDate}
                      onChange={(event) =>
                        setExternalInvoiceForm((current) => ({
                          ...current,
                          dueDate: event.target.value,
                        }))
                      }
                      className={inputClassName}
                    />
                  </Field>
                  <Field htmlFor="order-external-invoice-status" label={t.orders_external_invoice_status}>
                    <NativeComboboxSelect
                      id="order-external-invoice-status"
                      value={externalInvoiceForm.status}
                      onChange={(event) =>
                        setExternalInvoiceForm((current) => ({
                          ...current,
                          status: event.target.value as ExternalInvoiceStatus,
                            paidBy:
                              event.target.value === "paid"
                                ? current.paidBy === "unpaid"
                                  ? "patient"
                                  : current.paidBy
                                : "unpaid",
                        }))
                      }
                      className={selectClassName}
                    >
                      {externalInvoiceCreateStatuses(
                        permissions.canDecideExternalInvoicePayment,
                      ).map((status) => (
                        <option key={status} value={status}>
                          {externalInvoiceStatusLabel(status)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>
                  <Field htmlFor="order-external-invoice-paidBy" label={lang === "de" ? "Bezahlt durch" : "Кто оплатил"}>
                    <NativeComboboxSelect
                      id="order-external-invoice-paidBy"
                      value={externalInvoiceForm.paidBy}
                      disabled={externalInvoiceForm.status !== "paid"}
                      onChange={(event) => {
                        if (event.target.value === "agency") {
                          moveExternalInvoiceToBasket();
                          return;
                        }
                        setExternalInvoiceForm((current) => ({
                          ...current,
                          paidBy: event.target.value as ExternalInvoicePaidBy,
                        }));
                      }}
                      className={selectClassName}
                    >
                      <option value="unpaid">
                        {lang === "de" ? "Noch unbezahlt" : "Не оплачено"}
                      </option>
                      <option value="patient">
                        {lang === "de" ? "Patient" : "Пациент"}
                      </option>
                      {basketEditable ? <option value="agency">GMED</option> : null}
                    </NativeComboboxSelect>
                  </Field>
                  <label className="flex items-center gap-3 rounded-lg border border-border px-3 py-2 text-sm text-foreground md:col-span-2">
                    <input
                      type="checkbox"
                      checked={externalInvoiceForm.serviceDelivered}
                      onChange={(event) =>
                        setExternalInvoiceForm((current) => ({
                          ...current,
                          serviceDelivered: event.target.checked,
                        }))
                      }
                      className="size-4 rounded border-border"
                    />
                    <span>
                      {lang === "de"
                        ? "Leistung wurde dem Patienten bereits erbracht"
                        : "Услуга пациенту уже оказана"}
                    </span>
                  </label>
                </div>
              </OrderSheetSection>

              <OrderSheetSection icon={Wallet} title={l("orders_kosten")}>
                <div className="grid gap-3 md:grid-cols-4">
                  <Field htmlFor="order-external-invoice-amountNet" label={t.orders_external_invoice_net}>
                    <Input
                      id="order-external-invoice-amountNet"
                      value={externalInvoiceForm.amountNet}
                      onChange={(event) =>
                        setExternalInvoiceForm((current) => ({
                          ...current,
                          amountNet: event.target.value,
                        }))
                      }
                      className={inputClassName}
                    />
                  </Field>
                  <Field htmlFor="order-external-invoice-amountVat" label={t.orders_external_invoice_vat}>
                    <Input
                      id="order-external-invoice-amountVat"
                      value={externalInvoiceForm.amountVat}
                      onChange={(event) =>
                        setExternalInvoiceForm((current) => ({
                          ...current,
                          amountVat: event.target.value,
                        }))
                      }
                      className={inputClassName}
                    />
                  </Field>
                  <Field htmlFor="order-external-invoice-amountGross" label={t.orders_external_invoice_gross}>
                    <Input
                      id="order-external-invoice-amountGross"
                      value={externalInvoiceForm.amountGross}
                      onChange={(event) =>
                        setExternalInvoiceForm((current) => ({
                          ...current,
                          amountGross: event.target.value,
                        }))
                      }
                      className={inputClassName}
                    />
                  </Field>
                  <Field htmlFor="order-external-invoice-currency" label={t.orders_service_group_currency}>
                    <Input
                      id="order-external-invoice-currency"
                      value={externalInvoiceForm.currency}
                      onChange={(event) =>
                        setExternalInvoiceForm((current) => ({
                          ...current,
                          currency: event.target.value,
                        }))
                      }
                      className={inputClassName}
                    />
                  </Field>
                </div>
              </OrderSheetSection>

              <OrderSheetSection icon={NotebookPen} title={t.patients_notes}>
                <Field htmlFor="order-external-invoice-notes" label={t.patients_notes}>
                  <textarea
                    id="order-external-invoice-notes"
                    value={externalInvoiceForm.notes}
                    onChange={(event) =>
                      setExternalInvoiceForm((current) => ({
                        ...current,
                        notes: event.target.value,
                      }))
                    }
                    className={textareaClassName}
                  />
                </Field>
              </OrderSheetSection>
            </AdminSheetScaffold>
          </form>
        </SheetContent>
      </Sheet>

      <Sheet open={serviceGroupWizardOpen} onOpenChange={setServiceGroupWizardOpen}>
        <SheetContent
          side="right"
          className="w-full border-l border-border p-0 sm:max-w-[860px]"
        >
          <AdminSheetScaffold
            icon={Split}
            title={t.orders_service_group_wizard_title}
            description={t.orders_service_group_wizard_steps}
            headerClassName="px-4 py-3"
            bodyClassName="min-h-0 overscroll-y-contain space-y-4 px-5 py-4"
          >
            <OrderServiceGroupWizard
              embedded
              providers={providers}
              taxonomyNodes={taxonomyNodes}
              providerDoctors={providerDoctors}
              agencyServices={agencyServices}
              orderDate={orderDetail?.date_from}
              orderCurrency={orderDetail?.currency}
              creating={serviceGroupCreating}
              error={serviceGroupWizardError}
              onLoadProviderDoctors={(providerId) =>
                void ensureProviderDoctors(providerId)
              }
              onCreate={handleCreateServiceGroup}
              onCreated={() => setServiceGroupWizardOpen(false)}
              onCancel={() => setServiceGroupWizardOpen(false)}
            />
          </AdminSheetScaffold>
        </SheetContent>
      </Sheet>

      <Sheet open={workflowCreateOpen} onOpenChange={setWorkflowCreateOpen}>
        <SheetContent
          side="right"
          className="w-full border-l border-border p-0 sm:max-w-[760px]"
        >
          <form className="flex h-full flex-col" onSubmit={handleAddWorkflowItem}>
            <AdminSheetScaffold
              icon={ListPlus}
              title={l("orders_neuer_workflow_punkt")}
              footer={
                <SheetFormFooter
                  cancelLabel={t.common_cancel}
                  submitLabel={l("orders_punkt_hinzufugen")}
                  submittingLabel={l("orders_wird_hinzugefugt")}
                  submitting={workflowBusy}
                  submitDisabled={!workflowForm.itemText.trim()}
                  error={workflowCreateError}
                  onCancel={() => setWorkflowCreateOpen(false)}
                />
              }
              headerClassName="px-4 py-3"
              bodyClassName="min-h-0 overscroll-y-contain space-y-4 px-5 py-4"
            >
              <FormSection icon={ListChecks} title={l("orders_workflow_punkt")}>
                <Field
                  label={l("orders_beschreibung")}
                  htmlFor="order-workflow-item-sheet"
                >
                  <Input
                    id="order-workflow-item-sheet"
                    // The server takes up to 255 characters (QA T2-13).
                    maxLength={255}
                    value={workflowForm.itemText}
                    onChange={(event) =>
                      setWorkflowForm((current) => ({
                        ...current,
                        itemText: event.target.value,
                      }))
                    }
                    className={inputClassName}
                    placeholder={l("orders_eskalationsanruf_klinik_nachverfolgung_dokumentenubergab")}
                    disabled={workflowBusy}
                  />
                </Field>
              </FormSection>

              <FormSection icon={UserRoundCheck} title={l("orders_zustandigkeit")}>
                <div className="grid gap-3 md:grid-cols-2">
                  <Field
                    htmlFor="order-workflow-owner-sheet"
                    label={l("orders_verantwortlich")}
                  >
                    <NativeComboboxSelect
                      id="order-workflow-owner-sheet"
                      className={selectClassName}
                      value={workflowForm.ownerUserId}
                      onChange={(event) =>
                        setWorkflowForm((current) => ({
                          ...current,
                          ownerUserId: event.target.value,
                        }))
                      }
                      disabled={workflowBusy}
                    >
                      <option value="">
                        {l("orders_aktueller_benutzer")}
                      </option>
                      {workflowOwnerOptions.map((item) => (
                        <option key={item.user_id} value={item.user_id}>
                          {item.user_name} · {roleLabel(item.user_role)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>

                  <Field
                    htmlFor="order-workflow-priority-sheet"
                    label={l("orders_prioritat")}
                  >
                    <NativeComboboxSelect
                      id="order-workflow-priority-sheet"
                      className={selectClassName}
                      value={workflowForm.priority}
                      onChange={(event) =>
                        setWorkflowForm((current) => ({
                          ...current,
                          priority: event.target.value,
                        }))
                      }
                      disabled={workflowBusy}
                    >
                      {["low", "normal", "high", "urgent"].map((priority) => (
                        <option key={priority} value={priority}>
                          {priorityLabel(priority)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>

                  <Field
                    htmlFor="order-workflow-due-sheet"
                    label={l("orders_fallig_bis")}
                  >
                    <Input
                      id="order-workflow-due-sheet"
                      type="datetime-local"
                      value={workflowForm.dueDate}
                      onChange={(event) =>
                        setWorkflowForm((current) => ({
                          ...current,
                          dueDate: event.target.value,
                        }))
                      }
                      className={inputClassName}
                      disabled={workflowBusy}
                    />
                  </Field>
                </div>
              </FormSection>
            </AdminSheetScaffold>
          </form>
        </SheetContent>
      </Sheet>

      <Sheet open={createOpen} onOpenChange={resetCreateDialog}>
        <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-2xl">
          <form className="flex h-full flex-col" onSubmit={handleCreateOrder}>
            <AdminSheetScaffold
              icon={ClipboardPlus}
              title={t.orders_create_title}
              description={t.orders_create_description}
              footer={
                <SheetFormFooter
                  cancelLabel={t.common_cancel}
                  submitLabel={t.common_save}
                  submitting={createSaving}
                  submitDisabled={createSubmitBlock !== null}
                  hint={createSubmitBlockMessage}
                  onCancel={() => resetCreateDialog(false)}
                />
              }
            >
              <div className="space-y-4 rounded-xl">
                {createError ? (
                  <div className="rounded-xl border border-rose-200 bg-rose-50 px-4 py-3 text-sm text-rose-700">
                    {createError}
                  </div>
                ) : null}

                {requestedAgencyServiceId ? (
                  <OrderSheetSection icon={ListOrdered} title={t.revenue_agency_service_catalog_items}>
                    {!agencyServicesLoaded ? (
                      <div className="flex items-center gap-2 text-sm text-muted-foreground">
                        <LoaderCircle className="size-4 animate-spin" />
                        {lang === "de"
                          ? "Leistungskatalog wird geladen …"
                          : "Загружается каталог услуг…"}
                      </div>
                    ) : pendingCreateAgencyService ? (
                      <div className="rounded-lg border border-border bg-muted/20 px-4 py-3">
                        <div className="font-medium text-foreground">
                          {agencyCatalogItemName(pendingCreateAgencyService, t, lang)}
                        </div>
                        <div className="mt-1 text-sm text-muted-foreground">
                          {pendingCreateAgencyService.description
                            ? agencyCatalogItemDescription(pendingCreateAgencyService, t, lang)
                            : t.common_not_set}
                        </div>
                        <div className="mt-2 text-xs font-medium text-foreground">
                          <span className="money">
                            {formatMoney(
                              pendingCreateAgencyService.unit_price,
                              pendingCreateAgencyService.currency,
                            )}
                          </span>
                          {` · ${pendingCreateAgencyService.vat_rate}% ${t.finance_catalog_vat_label}`}
                        </div>
                      </div>
                    ) : (
                      <Banner tone="error" withIcon>
                        {lang === "de"
                          ? "Die ausgewählte Katalogleistung ist nicht mehr aktiv oder nicht verfügbar."
                          : "Выбранная позиция каталога больше не активна или недоступна."}
                      </Banner>
                    )}
                  </OrderSheetSection>
                ) : null}

                <OrderSheetSection icon={ClipboardList} title={l("orders_grunddaten")}>
                  <Field label={t.orders_patient}>
                    <NativeComboboxSelect
                      value={createForm.patientId || "__empty__"}
                      onChange={(event) => {
                        const patientId =
                          event.target.value && event.target.value !== "__empty__"
                            ? event.target.value
                            : "";
                        if (
                          !isCreateOrderPatientChange(
                            createForm.patientId,
                            patientId,
                          )
                        ) {
                          return;
                        }
                        setCreateError(null);
                        setCreateRecheck(null);
                        setCreateForm((current) => ({
                          ...current,
                          patientId,
                        }));
                      }}
                      className={selectClassName}
                    >
                      <option value="__empty__">{t.orders_patient}</option>
                      {patients.map((patient) => (
                        <option key={patient.id} value={patient.id}>
                          {patientLabel(patient, t.orders_patient_fallback)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </Field>
                </OrderSheetSection>

                {createForm.patientId ? (
                  <OrderSheetSection icon={UserRoundCheck} title={l("orders_re_check_fur_bestandskunden")}>
                    <div className="space-y-4">
                {createRecheck ? (
                <div className="flex flex-wrap items-start justify-between gap-3">
                    <Badge
                      variant="outline"
                      className={cn(
                        "rounded-full",
                        !createRecheck.requires_recheck ||
                          createRecheck.can_create_order
                          ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                          : "border-amber-200 bg-amber-50 text-amber-700",
                      )}
                    >
                      {!createRecheck.requires_recheck
                        ? l("orders_nicht_erforderlich")
                        : createRecheck.can_create_order
                          ? l("orders_bereit_fur_auftrag")
                          : l("orders_blockiert_2")}
                    </Badge>
                </div>
                ) : null}

                {createRecheckLoading ? (
                  <div className="mt-3 flex items-center gap-2 text-sm text-muted-foreground">
                    <LoaderCircle className="size-4 animate-spin" />
                    {l("orders_patienten_re_check_wird_geladen")}
                  </div>
                ) : null}

                {createRecheckError ? (
                  <div className="mt-3 rounded-xl border border-rose-200 bg-rose-50 px-3 py-2 text-sm text-rose-700">
                    {createRecheckError}
                  </div>
                ) : null}

                {createRecheck ? (
                  <div className="mt-4 space-y-4">
                    {createRecheck.requires_recheck ? (
                      <div className="grid gap-2 sm:grid-cols-2">
                        {createRecheck.checks.map((check) => (
                          <div
                            key={check.key}
                            className="rounded-lg border border-border/70 bg-card px-3 py-2"
                          >
                            <div className="flex items-center justify-between gap-2">
                              <span className="text-sm text-foreground">
                                {check.key === "base_data"
                                  ? l("orders_stammdaten_vollstandig")
                                  : check.key === "compliance"
                                    ? l("orders_compliance_dokumente_gultig")
                                    : check.key === "confidentiality_release"
                                      ? lang === "de"
                                        ? "Schweigepflichtsentbindung unterschrieben"
                                        : "Освобождение от врачебной тайны подписано"
                                    : check.key === "identity"
                                      ? l("orders_identitat_verifiziert")
                                      : check.key === "document_pack"
                                        ? l("orders_erforderliche_patientendokumente_vollstandig")
                                        : check.key === "contract"
                                          ? l("orders_vertragsunterlagen_gultig")
                                          : check.key === "debt_clear"
                                            ? createDebtCopy.label
                                            : check.key === "passport_valid"
                                              ? l("orders_recheck_passport_valid")
                                              : check.label}
                              </span>
                              {check.key === "passport_valid" &&
                              check.status === "unknown" ? (
                                <Badge
                                  variant="outline"
                                  className="rounded-full border-slate-200 bg-slate-50 text-slate-600"
                                >
                                  {t.common_not_set}
                                </Badge>
                              ) : check.key === "passport_valid" &&
                              (check.status === "expired" ||
                                check.status === "expiring") ? (
                                <Badge
                                  variant="outline"
                                  className={cn(
                                    "rounded-full",
                                    check.status === "expired"
                                      ? "border-rose-200 bg-rose-50 text-rose-700"
                                      : "border-amber-200 bg-amber-50 text-amber-700",
                                  )}
                                >
                                  {check.status === "expired"
                                    ? l("orders_recheck_passport_expired")
                                    : l("orders_recheck_passport_expiring")}
                                </Badge>
                              ) : check.key === "debt_clear" && createDebtCopy.overdue ? (
                                // Overdue debt is shown for attention; it never
                                // blocks a new order (QA D2-08).
                                <Badge
                                  variant="outline"
                                  className="rounded-full border-amber-200 bg-amber-50 text-amber-700"
                                >
                                  {createDebtCopy.badge}
                                </Badge>
                              ) : (
                                <Badge
                                  variant="outline"
                                  className={cn(
                                    "rounded-full",
                                    recheckBadgeClass(check.passed),
                                  )}
                                >
                                  {check.passed
                                    ? t.common_yes
                                    : l("orders_aktualisierung_notig")}
                                </Badge>
                              )}
                            </div>
                            {check.key === "debt_clear" && createDebtCopy.invoices.length ? (
                              <ul className="mt-1 space-y-0.5 text-xs text-muted-foreground">
                                {createDebtCopy.invoices.map((line) => (
                                  <li key={line}>{line}</li>
                                ))}
                              </ul>
                            ) : null}
                            {check.key === "passport_valid" &&
                            check.expiry &&
                            (check.status === "expired" ||
                              check.status === "expiring") ? (
                              <p className="mt-1 text-xs text-muted-foreground">
                                {l("orders_recheck_passport_expires_on")}{" "}
                                {check.expiry}
                                {check.status === "expiring" &&
                                typeof check.days_until_expiry === "number"
                                  ? ` · ${check.days_until_expiry} ${l("orders_recheck_days")}`
                                  : ""}
                              </p>
                            ) : null}
                          </div>
                        ))}
                      </div>
                    ) : (
                      <div className="rounded-xl border border-emerald-200 bg-emerald-50 p-3 text-sm text-emerald-800">
                        {createRecheck.reason
                          ? localizedBlockingReason(createRecheck.reason)
                          : l("orders_vor_dem_ersten_operativen_auftrag_ist_kein_bestandskunde")}
                      </div>
                    )}

                    {createRecheck.requires_recheck &&
                    createRecheck.base_data_missing_fields.length ? (
                      <div className="rounded-xl border border-amber-200 bg-amber-50 p-3 text-sm text-amber-800">
                        {l("orders_fehlende_stammdaten")}:{" "}
                        {createRecheck.base_data_missing_fields
                          .map((field) =>
                            recheckMissingFieldLabel(field, {
                              primary_contact: l("orders_hauptkontakt"),
                              country: l("orders_land"),
                              language: l("orders_bevorzugte_sprache"),
                            }, t),
                          )
                          .join(", ")}
                      </div>
                    ) : null}

                    {createRecheck.requires_recheck &&
                    createRecheck.blocking_reasons.length ? (
                      <div className="rounded-xl border border-amber-200 bg-amber-50 p-3 text-sm text-amber-800">
                        <div className="font-medium">
                          {l("orders_blockierende_grunde")}
                        </div>
                        <ul className="mt-2 list-disc space-y-1 pl-5">
                          {createRecheck.blocking_reasons.map((reason) => (
                            <li key={reason}>{localizedBlockingReason(reason)}</li>
                          ))}
                        </ul>
                      </div>
                    ) : createRecheck.requires_recheck ? (
                      <div className="rounded-xl border border-emerald-200 bg-emerald-50 p-3 text-sm text-emerald-800">
                        {l("orders_der_bestandskunden_re_check_ist_vollstandig_der_patient")}
                      </div>
                    ) : null}

                    <div className="flex flex-wrap items-center justify-between gap-3 text-xs text-muted-foreground">
                      <div className="space-y-1">
                        <div>
                          {createRecheck.requires_recheck &&
                          !createRecheck.document_pack_ready &&
                          createRecheck.document_alerts.missing_count > 0
                            ? l("orders_recheck_missing_required_documents_count", {
                                count:
                                  createRecheck.document_alerts.missing_count,
                              })
                            : createRecheck.requires_recheck
                              ? l("orders_erforderliches_dokumentenpaket_ist_vollstandig")
                              : l("orders_fur_bestandskundendokumente_ist_noch_kein_check_erforder")}
                        </div>
                        <div>
                          {createRecheck.requires_recheck &&
                          createRecheck.debt_hold
                            ? l("orders_recheck_overdue_invoice_debt_hold_count", {
                                count: createRecheck.overdue_invoice_count,
                              })
                            : createRecheck.requires_recheck
                              ? createDebtCopy.summary
                              : l("orders_debt_hold_wird_gepruft_sobald_eine_fruhere_kundenhistori")}
                        </div>
                        {createRecheck.requires_recheck &&
                        createRecheck.outstanding_balance ? (
                          <div>
                            {l("orders_offener_saldo")}:{" "}
                            <span className="money">{formatMoney(createRecheck.outstanding_balance)}</span>
                          </div>
                        ) : null}
                        {createRecheck.requires_recheck &&
                        createRecheck.debt_management?.latest_workflow ? (
                          <div>
                            {l("orders_letzter_debt_workflow")}:{" "}
                            {
                              createRecheck.debt_management.latest_workflow
                                .order_number
                            }{" "}
                            /{" "}
                            {debtStatusLabel(
                              createRecheck.debt_management.latest_workflow
                                .effective_status,
                            )}
                            {createRecheck.debt_management.latest_workflow
                              .owner_name
                              ? ` / ${createRecheck.debt_management.latest_workflow.owner_name}`
                              : ""}
                          </div>
                        ) : null}
                        {createRecheck.latest_framework_contract ? (
                          <div>
                            {l("orders_letzter_rahmenvertrag")}:{" "}
                            {
                              createRecheck.latest_framework_contract
                                .contract_number
                            }{" "}
                            ({frameworkContractStatusLabel(
                              createRecheck.latest_framework_contract.status,
                            )})
                          </div>
                        ) : (
                          <div>
                            {l("orders_noch_kein_rahmenvertrag_hinterlegt")}
                          </div>
                        )}
                      </div>
                      <Button
                        type="button"
                        variant="outline"
                        className="h-9 rounded-lg px-3.5"
                        onClick={() =>
                          staffGo(`/patients?patient=${createForm.patientId}`)
                        }
                      >
                        {l("orders_patientenprofil_offnen")}
                      </Button>
                    </div>
                  </div>
                ) : null}
                    </div>
                  </OrderSheetSection>
                ) : null}

                {createForm.patientId ? (
                  <OrderSheetSection
                    icon={FolderOpen}
                    title={lang === "de" ? "Vorhandene Dokumente des Patienten" : "Имеющиеся документы пациента"}
                  >
                    <OrderExistingPatientDocuments
                      key={createForm.patientId}
                      patientId={createForm.patientId}
                      lang={lang}
                      selectedContractId={createContractId}
                      onSelectContract={setCreateContractId}
                      onOpenPatient={() =>
                        staffGo(`/patients?patient=${createForm.patientId}`)
                      }
                    />
                  </OrderSheetSection>
                ) : null}

                <OrderSheetSection icon={CalendarRange} title={lang === "de" ? "Programmzeitraum" : "Период программы"}>
                  <div className="grid gap-3 sm:grid-cols-2">
                    <Field label={lang === "de" ? "Beginn" : "Начало"}>
                      <Input
                        type="date"
                        data-testid="order-create-date-from"
                        value={createForm.date_from}
                        onChange={(event) =>
                          setCreateForm((current) => ({ ...current, date_from: event.target.value }))
                        }
                      />
                    </Field>
                    <Field label={lang === "de" ? "Ende" : "Окончание"}>
                      <Input
                        type="date"
                        data-testid="order-create-date-to"
                        value={createForm.date_to}
                        onChange={(event) =>
                          setCreateForm((current) => ({ ...current, date_to: event.target.value }))
                        }
                      />
                    </Field>
                  </div>
                  {createPeriodWarning ? (
                    <p data-testid="order-create-period-warning" className="mt-2 text-xs text-amber-700 dark:text-amber-400">
                      {createPeriodWarning}
                    </p>
                  ) : null}
                </OrderSheetSection>

                <OrderSheetSection icon={NotebookText} title={l("orders_zusatzlich")}>
                  <Field label={t.orders_intake_note}>
                    <textarea
                      value={createForm.needsDescription}
                      onChange={(event) =>
                        setCreateForm((current) => ({
                          ...current,
                          needsDescription: event.target.value,
                        }))
                      }
                      className={cn(textareaClassName, "min-h-[140px]")}
                      placeholder={tx.patients_notes}
                    />
                  </Field>
                </OrderSheetSection>

                <OrderSheetSection icon={HandCoins} title={lang === "de" ? "Zahlungsbedingungen" : "Условия оплаты"}>
                  <div className="space-y-3">
                    <OrderPrepaymentFields
                      value={createForm.prepayment}
                      lang={lang}
                      onChange={(patch) =>
                        setCreateForm((current) => ({
                          ...current,
                          prepayment: { ...current.prepayment, ...patch },
                        }))
                      }
                    />
                  </div>
                </OrderSheetSection>
              </div>

            </AdminSheetScaffold>
          </form>
        </SheetContent>
      </Sheet>

      <Sheet open={leistungOpen} onOpenChange={resetLeistungDialog}>
        <SheetContent
          side="right"
          className="w-full border-l border-border p-0 sm:max-w-[860px]"
        >
          <form onSubmit={handleAddLeistung} className="flex h-full min-h-0 flex-col">
            <AdminSheetScaffold
              icon={CirclePlus}
              title={t.orders_add_service_title}
              footer={
                <SheetFormFooter
                  cancelLabel={t.common_cancel}
                  submitLabel={t.common_save}
                  submittingLabel={t.common_save}
                  submitting={leistungSaving}
                  submitDisabled={leistungSaving}
                  onCancel={() => resetLeistungDialog(false)}
                  secondaryAction={permissions.readsOnlyOrderPart ? null : (
                    <OrderBudgetIndicator
                      orderId={selectedOrderId}
                      lang={lang}
                      deltaGross={serviceLineDeltaGross(leistungForm)}
                      testId="order-service-budget"
                    />
                  )}
                />
              }
              headerClassName="px-4 py-3"
              bodyClassName="min-h-0 overscroll-y-contain space-y-4 px-5 py-4"
            >
            {leistungError ? (
              <Banner tone="error" withIcon>{leistungError}</Banner>
            ) : null}

            <OrderSheetSection icon={FileText} title={l("orders_basis")}>
              <div className="grid grid-cols-1 gap-3 md:grid-cols-4">
                <Field htmlFor="order-service-agencyServiceId"
                  label={t.revenue_agency_service_catalog_items}
                  className="md:col-span-4"
                >
                  <NativeComboboxSelect
                    id="order-service-agencyServiceId"
                    value={leistungForm.agencyServiceId}
                    onChange={(event) => applyCatalogServiceToLeistungForm(event.target.value)}
                    className={selectClassName}
                  >
                    <option value="">
                      {lang === "de"
                        ? "Individuelle Leistung ohne Katalogbezug"
                        : "Индивидуальная услуга без позиции каталога"}
                    </option>
                    {agencyServices.map((service) => {
                      const compatiblePrices = listAgencyServicePriceChoices(
                        service,
                        orderDetail?.date_from || undefined,
                      ).filter((price) => (
                        (price.id || price.is_effective)
                        && (
                          !orderDetail?.currency
                          || price.currency.toUpperCase() === orderDetail.currency.toUpperCase()
                        )
                      ));
                      const previewPrice = compatiblePrices.find(
                        (price) => price.is_effective,
                      ) ?? compatiblePrices[0];
                      return (
                        <option key={service.id} value={service.id} disabled={!previewPrice}>
                          {agencyCatalogItemName(service, t, lang)}
                          {previewPrice
                            ? ` · ${formatMoney(previewPrice.unit_price, previewPrice.currency)} · ${agencyServiceUnitLabel(service.unit_label, t)}`
                            : " · —"}
                        </option>
                      );
                    })}
                  </NativeComboboxSelect>
                  {leistungForm.agencyServiceId ? (
                    <p className="mt-2 text-xs text-muted-foreground">
                      {(() => {
                        const service = agencyServices.find(
                          (item) => item.id === leistungForm.agencyServiceId,
                        );
                        return service?.description
                          ? agencyCatalogItemDescription(service, t, lang)
                          : t.common_not_set;
                      })()}
                    </p>
                  ) : null}
                </Field>
                {selectedLeistungAgencyService ? (
                  <Field htmlFor="order-service-agencyServicePriceVersionId"
                    label={lang === "de" ? "Katalogpreis" : "Цена каталога"}
                    className="md:col-span-4"
                  >
                    <NativeComboboxSelect
                      id="order-service-agencyServicePriceVersionId"
                      value={leistungForm.agencyServicePriceVersionId}
                      onChange={(event) => {
                        const agencyServicePriceVersionId = event.target.value;
                        const priceVersion = leistungPriceVersions.find(
                          (version) => version.id === agencyServicePriceVersionId,
                        );
                        if (!priceVersion) return;
                        setLeistungForm((current) => ({
                          ...current,
                          agencyServicePriceVersionId,
                          unitPrice: String(priceVersion.unit_price ?? ""),
                          currency: priceVersion.currency || current.currency,
                          vatRate: String(priceVersion.vat_rate ?? "0"),
                        }));
                      }}
                      className={selectClassName}
                    >
                      {leistungPriceVersions.map((priceVersion) => {
                        const isRecommended =
                          priceVersion.id === recommendedLeistungPriceVersion?.id;
                        const period = `${formatDateOnlyLabel(priceVersion.valid_from)} — ${
                          priceVersion.valid_to
                            ? formatDateOnlyLabel(priceVersion.valid_to)
                            : t.finance_catalog_open_ended
                        }`;
                        // The automatic "YYYY-MM-DD · 95 EUR" name only repeats
                        // the start date and the price shown beside it.
                        const versionName = priceVersionDisplayName(priceVersion);
                        return (
                          <option
                            key={priceVersion.id || "catalog-fallback"}
                            value={priceVersion.id}
                            disabled={Boolean(
                              orderDetail?.currency
                                && priceVersion.currency.toUpperCase()
                                  !== orderDetail.currency.toUpperCase(),
                            )}
                          >
                            {formatMoney(priceVersion.unit_price, priceVersion.currency)}
                            {versionName ? ` · ${versionName}` : ""}
                            {` · ${period}`}
                            {isRecommended
                              ? ` · ${
                                  lang === "de"
                                    ? "Empfohlen zum Auftragsdatum"
                                    : "Рекомендуется на дату заказа"
                                }`
                              : ""}
                          </option>
                        );
                      })}
                    </NativeComboboxSelect>
                  </Field>
                ) : null}
                {(() => {
                  // The line keeps the catalogue's own (German) name for the
                  // documents; the field shows it in the UI language while it
                  // is untouched (QA C2-13: "Flughafentransfer" in the RU form).
                  const catalogStoredName = selectedLeistungAgencyService
                    ? agencyServiceStoredName(
                        selectedLeistungAgencyService.service_key,
                        selectedLeistungAgencyService.service_name,
                        t,
                      )
                    : "";
                  const showsCatalogName = Boolean(selectedLeistungAgencyService)
                    && leistungForm.description.trim() === catalogStoredName;
                  const displayValue = showsCatalogName && selectedLeistungAgencyService
                    ? agencyCatalogItemName(selectedLeistungAgencyService, t, lang)
                    : leistungForm.description;
                  // Focused, the field holds the German name the documents
                  // print: an edit of the Russian display text was stored and
                  // printed on German PDFs (QA 2026-11-19).
                  const fieldValue = serviceDescriptionFocused ? leistungForm.description : displayValue;
                  return (
                    <Field htmlFor="order-service-description" label={t.orders_service_description} className="md:col-span-2">
                      <Input
                        required
                        id="order-service-description"
                        value={fieldValue}
                        onFocus={() => setServiceDescriptionFocused(true)}
                        onBlur={() => setServiceDescriptionFocused(false)}
                        onChange={(event) => {
                          const typed = event.target.value;
                          setLeistungForm((current) => ({
                            ...current,
                            description: !serviceDescriptionFocused && showsCatalogName && typed === displayValue
                              ? current.description
                              : typed,
                          }));
                        }}
                        className={inputClassName}
                      />
                      {showsCatalogName && displayValue !== catalogStoredName ? (
                        <p className="mt-1 text-xs text-muted-foreground">
                          {lang === "de" ? "In Dokumenten: " : "В документах: "}
                          {catalogStoredName}
                        </p>
                      ) : null}
                    </Field>
                  );
                })()}
                <Field htmlFor="order-service-notes" label={t.orders_service_notes} className="md:col-span-2">
                  <Input
                    id="order-service-notes"
                    value={leistungForm.notes}
                    onChange={(event) =>
                      setLeistungForm((current) => ({
                        ...current,
                        notes: event.target.value,
                      }))
                    }
                    className={inputClassName}
                  />
                </Field>
              </div>
            </OrderSheetSection>

            <OrderSheetSection icon={Coins} title={l("orders_kosten")}>
              <div className="grid grid-cols-1 gap-3 md:grid-cols-3">
                <Field htmlFor="order-service-quantity" label={t.orders_service_quantity}>
                  <Input
                    id="order-service-quantity"
                    value={leistungForm.quantity}
                    onChange={(event) =>
                      setLeistungForm((current) => ({
                        ...current,
                        quantity: event.target.value,
                      }))
                    }
                    className={inputClassName}
                  />
                </Field>
                <Field htmlFor="order-service-unitPrice"
                  label={`${t.orders_service_unit_price} (${leistungForm.currency})`}
                >
                  <Input
                    id="order-service-unitPrice"
                    value={leistungForm.unitPrice}
                    readOnly={Boolean(leistungForm.agencyServiceId)}
                    disabled={Boolean(leistungForm.agencyServiceId)}
                    onChange={(event) =>
                      setLeistungForm((current) => ({
                        ...current,
                        unitPrice: event.target.value,
                      }))
                    }
                    className={inputClassName}
                  />
                </Field>
                <Field htmlFor="order-service-discount" label={lang === "de" ? "Rabatt, %" : "Скидка, %"}>
                  <Input
                    id="order-service-discount"
                    inputMode="decimal"
                    placeholder="0"
                    value={leistungForm.isCostPassthrough ? "" : leistungForm.discountPercent}
                    disabled={leistungForm.isCostPassthrough}
                    onChange={(event) =>
                      setLeistungForm((current) => ({
                        ...current,
                        discountPercent: event.target.value,
                      }))
                    }
                    className={inputClassName}
                  />
                </Field>
                <Field htmlFor="order-service-taxProfile" label={lang === "de" ? "Steuerprofil" : "Налоговый профиль"}>
                  <NativeComboboxSelect
                    id="order-service-taxProfile"
                    data-testid="order-service-tax-profile"
                    value={leistungForm.taxProfileId}
                    disabled={leistungForm.isCostPassthrough}
                    onChange={(event) =>
                      setLeistungForm((current) => withTaxProfile(current, event.target.value, positionTaxProfiles))
                    }
                    className={selectClassName}
                  >
                    <option value="">{lang === "de" ? "Standard des Katalogs" : "По каталогу"}</option>
                    {positionTaxProfiles
                      .filter((profile) => leistungForm.isCostPassthrough === (profile.vat_category === "pass_through"))
                      .map((profile) => (
                        <option key={profile.id} value={profile.id}>
                          {taxProfileOptionLabel(profile, lang)}
                        </option>
                      ))}
                  </NativeComboboxSelect>
                </Field>
                <Field htmlFor="order-service-vatRate" label={t.orders_service_vat_percent}>
                  <Input
                    id="order-service-vatRate"
                    value={leistungForm.vatRate}
                    readOnly={Boolean(leistungForm.agencyServiceId || leistungForm.taxProfileId || leistungForm.isCostPassthrough)}
                    disabled={Boolean(leistungForm.agencyServiceId || leistungForm.taxProfileId || leistungForm.isCostPassthrough)}
                    onChange={(event) =>
                      setLeistungForm((current) => ({
                        ...current,
                        vatRate: event.target.value,
                      }))
                    }
                    className={inputClassName}
                  />
                </Field>
                {permissions.canManagePartnerCosts ? <>
                <Field htmlFor="order-service-plannedPartnerCostNet" label={lang === "de" ? "Geplante Partnerkosten ohne Mehrwertsteuer" : "Плановые затраты на партнёра без налога"}>
                  <Input
                    id="order-service-plannedPartnerCostNet"
                    inputMode="decimal"
                    value={leistungForm.plannedPartnerCost.net}
                    onChange={(event) => editLeistungPartnerCost("net", event.target.value)}
                    className={inputClassName}
                  />
                </Field>
                <Field htmlFor="order-service-plannedPartnerCostVat" label={lang === "de" ? "Mehrwertsteuer auf geplante Partnerkosten" : "Налог на плановые затраты партнёра"}>
                  <Input
                    id="order-service-plannedPartnerCostVat"
                    inputMode="decimal"
                    value={leistungForm.plannedPartnerCost.vat}
                    onChange={(event) => editLeistungPartnerCost("vat", event.target.value)}
                    className={inputClassName}
                  />
                </Field>
                <Field htmlFor="order-service-plannedPartnerCostGross" label={lang === "de" ? "Geplante Partnerkosten mit Mehrwertsteuer" : "Плановые затраты на партнёра с налогом"}>
                  <Input
                    id="order-service-plannedPartnerCostGross"
                    inputMode="decimal"
                    value={leistungForm.plannedPartnerCost.gross}
                    onChange={(event) => editLeistungPartnerCost("gross", event.target.value)}
                    className={inputClassName}
                  />
                </Field>
                </> : null}
              </div>
            </OrderSheetSection>

            <OrderSheetSection icon={Stethoscope} title={t.orders_service_group_doctors}>
              <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
                <Field label={t.orders_service_provider}>
                  <ProviderSelectWithTaxonomyFilter
                    value={leistungForm.providerId}
                    providers={providers}
                    taxonomyNodes={taxonomyNodes}
                    providerPlaceholder={t.common_provider}
                    taxonomyPlaceholder={t.providers_category}
                    taxonomyAllLabel={t.providers_all}
                    containerClassName="grid-cols-1 sm:grid-cols-2"
                    taxonomySelectClassName={selectClassName}
                    providerSelectClassName={selectClassName}
                    providerLabel={(provider) =>
                      provider.address_city
                        ? `${provider.name} (${provider.address_city})`
                        : provider.name
                    }
                    onChange={(providerId) => {
                      setLeistungForm((current) => ({
                        ...current,
                        providerId,
                        doctorId: "",
                      }));
                    }}
                  />
                </Field>
                <Field htmlFor="order-service-doctorId" label={t.orders_service_doctor}>
                  <NativeComboboxSelect
                    id="order-service-doctorId"
                    value={leistungForm.doctorId}
                    onChange={(event) =>
                      setLeistungForm((current) => ({
                        ...current,
                        doctorId: event.target.value,
                      }))
                    }
                    className={selectClassName}
                    disabled={!leistungForm.providerId}
                  >
                    <option value="">{t.common_doctor}</option>
                    {leistungDoctorOptions.map((doctor) => (
                      <option key={doctor.id} value={doctor.id}>
                        {doctor.name}
                        {doctorSpecialtyLabel(doctor, lang) ? ` (${doctorSpecialtyLabel(doctor, lang)})` : ""}
                      </option>
                    ))}
                  </NativeComboboxSelect>
                </Field>
              </div>
            </OrderSheetSection>

            <OrderSheetSection icon={Paperclip} title={t.orders_supporting_document}>
            <div className={cn("rounded-lg px-4 py-3", tokens.surface.mutedCard)}>
              <label
                htmlFor="leistung-cost-passthrough"
                aria-label={t.orders_treat_as_cost_pass_through}
                className="flex items-start gap-3"
              >
                <input
                  id="leistung-cost-passthrough"
                  type="checkbox"
                  checked={leistungForm.isCostPassthrough}
                  onChange={(event) => {
                    const checked = event.target.checked;
                    setLeistungForm((current) => withCostPassthrough(current, checked, positionTaxProfiles));
                  }}
                  className={cn(checkboxClass, "mt-1")}
                />
                <span className="text-sm font-medium text-foreground">
                  {t.orders_treat_as_cost_pass_through}
                </span>
              </label>
            </div>

            {transitRebilledWarning ? (
              <div data-testid="order-transit-rebilled-warning">
                <Banner tone="warning" withIcon>{transitRebilledWarning}</Banner>
              </div>
            ) : null}

            {leistungForm.isCostPassthrough ? (
              <Field htmlFor="order-service-externalDocumentId" label={t.orders_supporting_document}>
                <NativeComboboxSelect
                  id="order-service-externalDocumentId"
                  value={leistungForm.externalDocumentId}
                  onChange={(event) =>
                    setLeistungForm((current) => ({
                      ...current,
                      externalDocumentId: event.target.value,
                    }))
                  }
                  className={selectClassName}
                >
                  <option value="">
                    {t.orders_supporting_document_select_hint}
                  </option>
                  {supportingDocumentOptions.map((document) => (
                    <option key={document.id} value={document.id}>
                      {document.auto_name ||
                        document.original_filename ||
                        document.id}
                      {document.art ? ` · ${localizeDocumentCode(document.art, l)}` : ""}
                      {document.original_filename
                        ? ` · ${document.original_filename}`
                        : ""}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
            ) : null}
            </OrderSheetSection>

            </AdminSheetScaffold>
          </form>
        </SheetContent>
      </Sheet>
      <LeadConfirmDialog
        open={Boolean(signedTermsAsk)}
        testId="order-signed-terms-change-dialog"
        title={lang === "de" ? "Unterschriebene Auftragsbedingungen ändern?" : "Изменить подписанные условия заказа?"}
        description={
          signedTermsAsk ? (
            <>
              <span className="block">{signedTermsAsk.text}</span>
              {signedTermsAsk.bufferNote ? (
                <span className="mt-2 block text-foreground font-medium">
                  {signedTermsAsk.bufferNote}
                </span>
              ) : null}
            </>
          ) : null
        }
        secondaryLabel={
          signedTermsAsk?.allowKeepSignature
            ? (lang === "de" ? "Im Ablauf hinzufügen (Unterschrift behalten)" : "Добавить без сброса подписи")
            : undefined
        }
        confirmLabel={lang === "de" ? "Ändern, Unterschrift entfällt" : "Изменить, подпись сбросится"}
        cancelLabel={lang === "de" ? "Abbrechen" : "Отмена"}
        destructive
        onSecondary={
          signedTermsAsk?.allowKeepSignature
            ? () => {
                signedTermsAsk.resolve("keep_signature");
                setSignedTermsAsk(null);
              }
            : undefined
        }
        onConfirm={() => {
          signedTermsAsk?.resolve("reset_signature");
          setSignedTermsAsk(null);
        }}
        onCancel={() => {
          signedTermsAsk?.resolve("cancel");
          setSignedTermsAsk(null);
        }}
      />
      <LeadConfirmDialog
        open={completeOrderAsk}
        testId="order-complete-dialog"
        title={lang === "de" ? "Auftrag abschließen?" : "Завершить заказ?"}
        description={
          <>
            <span className="block">
              {lang === "de"
                ? `Der Auftrag ${orderDetail?.order_number ?? ""} wird als abgeschlossen markiert.`
                : `Заказ ${orderDetail?.order_number ?? ""} будет отмечен как завершённый.`}
            </span>
            {completeOrderOpenTasks.length > 0 ? (
              <span className="mt-2 block" data-testid="order-complete-open-tasks">
                {lang === "de"
                  ? `Diese Aufgaben bleiben offen und müssen von ihren Verantwortlichen erledigt werden: ${completeOrderOpenTasks.join(", ")}.`
                  : `Эти задачи останутся открытыми, их закрывают ответственные: ${completeOrderOpenTasks.join(", ")}.`}
              </span>
            ) : null}
            {completeOrderOpenServices.length > 0 ? (
              <span className="mt-2 block" data-testid="order-complete-open-services">
                {lang === "de"
                  ? `Diese Concierge-Buchungen sind noch offen und bleiben bestehen: ${completeOrderOpenServices.join(", ")}.`
                  : `Эти консьерж-бронирования ещё открыты и останутся без изменений: ${completeOrderOpenServices.join(", ")}.`}
              </span>
            ) : null}
            {completeOrderBillingWarnings.length > 0 ? (
              <span
                className="mt-2 block font-medium text-amber-800 dark:text-amber-300"
                data-testid="order-complete-billing-open"
              >
                <span className="block">
                  {lang === "de" ? "Abrechnung noch offen:" : "Расчёты по заказу не закрыты:"}
                </span>
                {completeOrderBillingWarnings.map((warning) => (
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
        busy={statusSaving === "completed"}
        onConfirm={() => {
          setCompleteOrderAsk(false);
          void handleOrderStatusChange("completed", true);
        }}
        onCancel={() => setCompleteOrderAsk(false)}
      />
    </div>
  );
}

export function OrdersPage(...args: Parameters<typeof useOrdersPageContent>) {
  const { user } = useAuth();
  const content = useOrdersPageContent(...args);
  // Billing keeps its provider-invoice and economics controls; pure viewers get read-only.
  const readOnly = !hasCapability(user, "orders.edit") && !hasCapability(user, "orders.economics");
  // A concierge records its service lines as delivered (RBAC matrix): its
  // order view says what it may do instead of "read only" (QA C3-09).
  return (
    <ReadOnlyScope active={readOnly} banner={user?.role !== "concierge"}>
      {content}
    </ReadOnlyScope>
  );
}
