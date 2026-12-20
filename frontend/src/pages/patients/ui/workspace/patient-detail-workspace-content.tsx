import { lazy, memo, startTransition, Suspense, useCallback, useEffect, useMemo, useRef, useState, type FormEvent } from "react";

import {
  AlertTriangle,
  LoaderCircle,
  Plus,
  SquarePen,
} from "lucide-react";

import { TabLoader } from "@/components/record-workspace";
import { StatusActionPill } from "@/components/status-action-pill";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Tabs } from "@/components/ui/tabs";
import type { Translations } from "@/lib/i18n";
import { ApiRequestError, apiFetch } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { hasCapability } from "@/lib/permissions";
import { cn } from "@/lib/utils";
import { useFinanceAutoRefresh } from "@/pages/company-finance/use-finance-auto-refresh";

import { resolvePatientBalancePresentation, staffBalanceWithoutUnappliedAdvance, staffCreditSideLabel } from "../../model/account-balance";
import { StaffLink } from "@/components/staff-link";
import {
  patientNavItemMatchesTab,
  type PatientNavigationItem,
} from "../../model/patient-navigation";
import { PatientHubSubNav } from "./patient-hub-subnav";
import { PatientPortalHeaderActions } from "./patient-portal-header-actions";
import {
  canCompletePatientChecklistItem,
  PATIENT_LABEL_FORMAT_OPTIONS,
  type PatientLabelFormatId,
  type PatientTimelineItem,
  type PatientTimelineRangeFilter,
  type PatientTimelineSummary,
  usePatientDetailLabels,
} from "../../model/detail-model";
import type {
  AppointmentItem,
  ContractItem,
  DocumentAlerts,
  DocumentItem,
  PatientFinancialLedger,
  PatientFinancialSummary,
  PatientAccountStatement,
  PatientServicePackageItem,
  InvoiceItem,
  OrderItem,
  RelationItem,
  WorkflowChecklistItem,
  WorkflowChecklistResponse,
} from "../../model/detail-tab-types";
import type { PatientLegalStatus } from "../../model/legal-status";
import type { PatientAssignment, PatientDetail, PatientsDictionary, StaffOption } from "../../model/list-model";
import {
  createClinicalDocumentImport,
  fetchClinicalDocumentImports,
  type ClinicalDocumentImport,
} from "../../data/clinical-document-import";
import {
  functionalLabelChipClass,
  humanizeFunctionalLabel,
} from "../shared/patient-form-primitives";
import { PatientClinicalDocumentActions } from "../sections/patient-clinical-document-actions";
import type { ProfileEditorFocus } from "../../model/profile-validation";
import type { DocumentUploadFormState } from "../../model/sheet-forms";

import {
  loadCustomFieldsSection,
  loadLeadWizard,
  loadPatientAppointmentsTab,
  loadPatientBillingTab,
  loadPatientClinicalTab,
  loadPatientContractsTab,
  loadPatientCuratorsTab,
  loadPatientDocumentsTab,
  loadPatientFinanceTab,
  loadPatientInvoicesTab,
  loadPatientImagingTab,
  loadPatientMedicationAiTab,
  loadPatientOperationalSpotlight,
  loadPatientOrdersTab,
  loadPatientOverviewCard,
  loadPatientProfileTab,
  loadPatientRelationsTab,
  loadPatientTimelineTab,
  loadPatientWorkflowTab,
  loadRepeatIntakePicker,
  preloadPatientWorkspaceTab,
} from "./patient-workspace-tab-loaders";
const LazyPatientOrderCreateSheet = lazy(async () => {
  const mod = await import("../sheets/patient-order-create-sheet");
  return { default: mod.PatientOrderCreateSheet };
});

const LazyPatientOperationalSpotlight = lazy(async () => {
  const mod = await loadPatientOperationalSpotlight();
  return { default: mod.PatientOperationalSpotlight };
});

const LazyPatientOverviewCard = lazy(async () => {
  const mod = await loadPatientOverviewCard();
  return { default: mod.PatientOverviewCard };
});

const LazyCustomFieldsSection = lazy(async () => {
  const mod = await loadCustomFieldsSection();
  return { default: mod.CustomFieldsSection };
});

const LazyRepeatIntakePicker = lazy(async () => {
  const mod = await loadRepeatIntakePicker();
  return { default: mod.RepeatIntakePicker };
});

const LazyPatientProfileTab = lazy(async () => {
  const mod = await loadPatientProfileTab();
  return { default: mod.PatientProfileTab };
});

const LazyPatientCuratorsTab = lazy(async () => {
  const mod = await loadPatientCuratorsTab();
  return { default: mod.PatientCuratorsTab };
});

const LazyPatientRelationsTab = lazy(async () => {
  const mod = await loadPatientRelationsTab();
  return { default: mod.PatientRelationsTab };
});

const LazyPatientOrdersTab = lazy(async () => {
  const mod = await loadPatientOrdersTab();
  return { default: mod.PatientOrdersTab };
});

const LazyPatientAppointmentsTab = lazy(async () => {
  const mod = await loadPatientAppointmentsTab();
  return { default: mod.PatientAppointmentsTab };
});

const LazyPatientClinicalTab = lazy(async () => {
  const mod = await loadPatientClinicalTab();
  return { default: mod.PatientClinicalTab };
});

const LazyPatientMedicationAiTab = lazy(async () => {
  const mod = await loadPatientMedicationAiTab();
  return { default: mod.PatientMedicationAiTab };
});

const LazyPatientImagingTab = lazy(async () => {
  const mod = await loadPatientImagingTab();
  return { default: mod.PatientImagingTab };
});

const LazyPatientDocumentsTab = lazy(async () => {
  const mod = await loadPatientDocumentsTab();
  return { default: mod.PatientDocumentsTab };
});

const LazyPatientContractsTab = lazy(async () => {
  const mod = await loadPatientContractsTab();
  return { default: mod.PatientContractsTab };
});

const LazyPatientInvoicesTab = lazy(async () => {
  const mod = await loadPatientInvoicesTab();
  return { default: mod.PatientInvoicesTab };
});

const LazyPatientFinanceTab = lazy(async () => {
  const mod = await loadPatientFinanceTab();
  return { default: mod.PatientFinanceTab };
});

const LazyPatientBillingTab = lazy(async () => {
  const mod = await loadPatientBillingTab();
  return { default: mod.PatientBillingTab };
});

const LazyPatientWorkflowTab = lazy(async () => {
  const mod = await loadPatientWorkflowTab();
  return { default: mod.PatientWorkflowTab };
});

const LazyPatientTimelineTab = lazy(async () => {
  const mod = await loadPatientTimelineTab();
  return { default: mod.PatientTimelineTab };
});

const LazyLeadWizard = lazy(async () => {
  const mod = await loadLeadWizard();
  return { default: mod.LeadWizard };
});

type LocalizeFn = (key: string) => string;
type DateFormatter = (value?: string | null, fallback?: string) => string;
type DateTimeFormatter = (value?: string | null, fallback?: string) => string;
type MoneyFormatter = (value?: string | null, currency?: string) => string;
type FieldValueFn = (value: string | string[] | null | undefined, fallback: string) => string;

type WorkflowFormState = {
  itemText: string;
  ownerUserId: string;
  priority: string;
  dueDate: string;
};

type LegalStatusChecklistItem = {
  key: string;
  label: string;
  done: boolean;
};

type TimelineRangeOption = {
  value: PatientTimelineRangeFilter;
  label: string;
};

type WorkflowChecklistGroup = {
  key: string;
  label: string;
  items: WorkflowChecklistItem[];
};

type WorkspaceTab = PatientNavigationItem;

type PatientDetailWorkspaceContentProps = {
  activeTab: string;
  activeWorkflowAssignees: PatientAssignment[];
  appointmentCarePathKindLabel: (value?: string | null) => string;
  appointmentSheetOpen: boolean;
  appointmentTypeLabel: (value: string) => string;
  appointments: AppointmentItem[];
  assignBusy: boolean;
  assignments: PatientAssignment[];
  assignableStaff: StaffOption[];
  canCreateOrders: boolean;
  canViewLeads: boolean;
  canCreateTasks: boolean;
  canEditPatientProfile: boolean;
  canExportPatientCompliance: boolean;
  canImportClinicalDocuments: boolean;
  canManage: boolean;
  canRevokeAssignments: boolean;
  canManageContracts: boolean;
  canManageDocuments: boolean;
  canManageInvoices: boolean;
  canManageRelations: boolean;
  canManageWorkflowChecklist: boolean;
  canOpenComplianceWorkspace: boolean;
  canOpenDocumentsWorkspace: boolean;
  canPrintPatientLabel: boolean;
  canUseMedicationAi: boolean;
  canViewAppointments?: boolean;
  canViewAssignments?: boolean;
  canViewCareHistory?: boolean;
  canViewClinical: boolean;
  canViewContracts: boolean;
  canViewDocuments: boolean;
  canViewInvoices: boolean;
  canViewFinance: boolean;
  canViewOperationalSurface?: boolean;
  complianceExportBusy: boolean;
  contractPendingCount: number;
  contractSignedCount: number;
  contracts: ContractItem[];
  detail: PatientDetail;
  documentAlerts: DocumentAlerts | null;
  documentCategoryFilter: string;
  documentCategoryOptions: string[];
  documentStatusFilter: string;
  documentStatusOptions: string[];
  documents: DocumentItem[];
  documentsFilenameLabel: string;
  appointmentsTypeLabel: string;
  usersStatusLabel: string;
  patientsAssignedByLabel: string;
  usersCreatedLabel: string;
  emptyOrdersLabel: string;
  emptyAppointmentsLabel: string;
  fieldValue: FieldValueFn;
  filteredDocuments: DocumentItem[];
  filteredTimeline: PatientTimelineItem[];
  financialLedger: PatientFinancialLedger | null;
  financialSummary: PatientFinancialSummary | null;
  formatDate: DateFormatter;
  formatDateTime: DateTimeFormatter;
  formatMoney: MoneyFormatter;
  formInputClassName: string;
  genderLabel: (value: string | null | undefined, tr: PatientsDictionary) => string;
  groupedTimeline: Array<{ key: string; label: string; items: PatientTimelineItem[] }>;
  handleExportPatientCompliance: () => void | Promise<void>;
  handleTabChange: (nextTab: string) => void;
  hasDocumentFilters: boolean;
  hasTimelineFilters: boolean;
  id?: string;
  initials: string;
  insuranceLabel: (value: string | null | undefined, tr: PatientsDictionary) => string;
  invoiceOpenCount: number;
  invoiceOutstandingAmount: number;
  invoiceOverdueCount: number;
  invoicePaidAmountTotal: number;
  invoiceTypeLabel: (value: string) => string;
  invoices: InvoiceItem[];
  lang: "de" | "ru";
  l: LocalizeFn;
  legalStatus: PatientLegalStatus;
  legalStatusChecklist: LegalStatusChecklistItem[];
  legalStatusCompletion: {
    completed: number;
    total: number;
    ratio: number;
  };
  legalStatusSheetOpen: boolean;
  localizedTimelineRangeOptions: TimelineRangeOption[];
  moneyValueNumber: (value?: string | null) => number;
  notesSheetOpen: boolean;
  onAppointmentSheetOpenChange: (open: boolean) => void;
  onAssign: () => void;
  onCreateContract: () => void;
  onCreateRelation: () => void;
  onDeleteRelation: (relationId: string) => void;
  onDocumentCategoryFilterChange: (value: string) => void;
  onDocumentStatusFilterChange: (value: string) => void;
  onDocumentGenerated: () => void;
  onEditContractStatus: (contract: ContractItem) => void;
  onEditRelation: (relation: RelationItem) => void;
  onLinkRelation?: (relation: RelationItem) => void;
  onLegalStatusSheetOpenChange: (open: boolean) => void;
  onManageInvoice: (invoice: InvoiceItem) => void;
  onNotesSheetOpenChange: (open: boolean) => void;
  onOpenAppointment: (appointmentId: string) => void;
  onOpenInvoice: (invoiceId: string) => void;
  onOpenOrder: (orderId: string) => void;
  onNewRequestForPerson?: (relation: RelationItem) => void;
  onOpenPatient: (patientId: string) => void;
  onOpenProfileEditor: (focus?: ProfileEditorFocus) => void;
  onOpenUpload: (initialForm?: DocumentUploadFormState) => void;
  onPreloadOverlayLayers?: () => void;
  onPrintPatientLabel: (format: PatientLabelFormatId) => void;
  onResetDocumentFilters: () => void;
  onResetTimelineFilters: () => void;
  onRevokeAssignment: (item: PatientAssignment) => void;
  onSelectedAssigneeChange: (value: string) => void;
  onTimelineCategoryFilterChange: (value: string) => void;
  onTimelineEntityFilterChange: (value: string) => void;
  onTimelineOffsetChange: (value: number) => void;
  onTimelineRangeFilterChange: (value: PatientTimelineRangeFilter) => void;
  onTimelineSearchChange: (value: string) => void;
  onTimelineSourceFilterChange: (value: string) => void;
  onTogglePatientActivation?: () => Promise<void>;
  onWorkflowCompleteItem: (itemId: string) => void | Promise<void>;
  onWorkflowDueDateChange: (value: string) => void;
  onWorkflowItemTextChange: (value: string) => void;
  onWorkflowOwnerChange: (value: string) => void;
  onWorkflowPriorityChange: (value: string) => void;
  onWorkflowSubmit: (event: FormEvent<HTMLFormElement>) => void | Promise<void>;
  orderPhaseLabel: (value: string) => string;
  orders: OrderItem[];
  patientDetailStatusLabel: (status: string) => string;
  patientLabelBusy: boolean;
  patientName: (detail: PatientDetail) => string;
  priorityBadgeClass: (priority: string) => string;
  priorityLabel: (priority: string) => string;
  relationTypeLabel: (value: string) => string;
  relations: RelationItem[];
  reload: () => void;
  reloadVersion?: number;
  roleColors: Record<string, string>;
  roleLabel: (value: string | null | undefined, tr: PatientsDictionary) => string;
  selectedAssignee: string;
  servicePackages: PatientServicePackageItem[];
  staffGo: (to: string) => void;
  statusColors: Record<string, string>;
  t: Translations;
  tabActionError: string;
  tabError: string;
  tabLoading: boolean;
  timeline: PatientTimelineItem[];
  timelineCategoryFilter: string;
  timelineCategoryOptions: string[];
  timelineEntityDotClass: (entityType: string) => string;
  timelineEntityFilter: string;
  timelineHasNextPage: boolean;
  timelineItemSurfaceClass: (status: string) => string;
  timelineLimit: number;
  timelineOffset: number;
  timelineRangeFilter: PatientTimelineRangeFilter;
  timelineSearch: string;
  timelineSourceFilter: string;
  timelineSourceOptions: string[];
  timelineSummary: PatientTimelineSummary;
  timelineTotal: number;
  tr: PatientsDictionary;
  workflowBusy: boolean;
  workflowChecklist: WorkflowChecklistResponse | null;
  workflowChecklistGroups: WorkflowChecklistGroup[];
  workflowForm: WorkflowFormState;
  workflowItemCount: number;
  workspaceTabs: WorkspaceTab[];
};

const ACTIVE_CLINICAL_IMPORT_POLL_STATUSES = new Set([
  "queued",
  "processing",
  "applying",
]);
const ATTENTION_CLINICAL_IMPORT_STATUSES = new Set([
  "queued",
  "processing",
  "review_required",
  "applying",
]);
const FINANCE_BALANCE_TABS = new Set(["finance", "invoices", "billing"]);

type PatientHeaderAccountBalanceProps = {
  patientId: string | undefined;
  activeTab: string;
  accountRevision: number;
  reloadVersion: number;
  canViewFinance: boolean;
  canCreateInvoices: boolean;
  lang: "de" | "ru";
  balanceTitleLabel: string;
  formatMoney: MoneyFormatter;
  onOpenFinanceTab: () => void;
};

/**
 * Colocates the header balance / prepayment fetch and auto-refresh state so
 * periodic balance updates never re-render the 1,400-line patient workspace or
 * active tab content.
 */
const PatientHeaderAccountBalance = memo(function PatientHeaderAccountBalance({
  patientId,
  activeTab,
  accountRevision,
  reloadVersion,
  canViewFinance,
  canCreateInvoices,
  lang,
  balanceTitleLabel,
  formatMoney,
  onOpenFinanceTab,
}: PatientHeaderAccountBalanceProps) {
  const [autoRevision, setAutoRevision] = useState(0);
  const [statementState, setStatementState] = useState<{
    requestKey: string;
    statement: PatientAccountStatement | null;
    settled: boolean;
  }>({ requestKey: "", statement: null, settled: true });

  const isFinanceTab = FINANCE_BALANCE_TABS.has(activeTab);
  const requestKey =
    patientId && canViewFinance
      ? `${patientId}:${reloadVersion}:${accountRevision}:${autoRevision}:${isFinanceTab ? activeTab : "other"}`
      : "";
  const accountStatementLoading =
    Boolean(requestKey) && statementState.requestKey !== requestKey;
  const refreshAuto = useCallback(() => setAutoRevision((value) => value + 1), []);
  useFinanceAutoRefresh(refreshAuto, accountStatementLoading, Boolean(patientId && canViewFinance));

  useEffect(() => {
    if (!requestKey || !patientId) return;
    const controller = new AbortController();
    void apiFetch<PatientAccountStatement>(`/patients/${patientId}/account-statement`, {
      forceFresh: true,
      signal: controller.signal,
    })
      .then((statement) => {
        if (!controller.signal.aborted) {
          startTransition(() => {
            setStatementState({ requestKey, statement, settled: true });
          });
        }
      })
      .catch(() => {
        if (!controller.signal.aborted) {
          startTransition(() => {
            setStatementState({ requestKey, statement: null, settled: true });
          });
        }
      });

    return () => {
      controller.abort();
    };
  }, [patientId, requestKey]);

  if (!canViewFinance) return null;

  const accountStatement =
    statementState.statement && statementState.statement.patient_id === patientId
      ? statementState.statement
      : null;
  const availablePrepayment = accountStatement
    ? Number(accountStatement.summary.available_prepayment ?? 0)
    : 0;
  const balanceSummary = accountStatement ? accountStatement.summary : null;
  const balance = staffBalanceWithoutUnappliedAdvance(
    resolvePatientBalancePresentation(balanceSummary),
    balanceSummary,
  );
  const balanceSideLabel =
    balance?.side === "debit"
      ? lang === "de" ? "Offener Betrag" : "Долг"
      : balance?.side === "credit"
        ? staffCreditSideLabel(accountStatement?.summary, lang, balance)
        : "";
  const balanceValue = balance?.needsReconciliation
    ? [
        balance.signedAmount != null
          ? formatMoney(String(balance.signedAmount), accountStatement?.currency)
          : null,
        lang === "de" ? "Abstimmung erforderlich" : "Требуется сверка",
      ].filter(Boolean).join(" · ")
    : balance?.amount != null
      ? [formatMoney(String(balance.amount), accountStatement?.currency), balanceSideLabel]
          .filter(Boolean)
          .join(" ")
      : accountStatementLoading ? "…" : "—";
  const balanceDisplay = balance?.needsReconciliation
    ? <>
      {balance.signedAmount != null
        ? <><span className="money">{formatMoney(String(balance.signedAmount), accountStatement?.currency)}</span> · </>
        : null}
      {lang === "de" ? "Abstimmung erforderlich" : "Требуется сверка"}
    </>
    : balance?.amount != null
      ? <><span className="money">{formatMoney(String(balance.amount), accountStatement?.currency)}</span>{balanceSideLabel ? ` ${balanceSideLabel}` : ""}</>
      : balanceValue;
  const balanceThirdPartyNote = balance?.thirdPartyDue
    ? lang === "de"
      ? `Nicht enthalten: ${formatMoney(String(balance.thirdPartyDue), accountStatement?.currency)} offen auf Rechnungen, die ein Dritter zahlt. `
      : `Не включено: ${formatMoney(String(balance.thirdPartyDue), accountStatement?.currency)} открыто по счетам, которые оплачивает третье лицо. `
    : "";
  const balanceTitle = balance?.needsReconciliation
    ? lang === "de"
      ? "Berechneter Saldo – Abstimmung erforderlich. Finanzübersicht öffnen."
      : "Расчётное сальдо — требуется сверка. Открыть финансовый обзор."
    : lang === "de"
      ? `${balanceThirdPartyNote}Finanzübersicht öffnen`
      : `${balanceThirdPartyNote}Открыть финансовый обзор`;

  return (
    <>
      <button
        type="button"
        className="group shrink-0 rounded-md px-1 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        aria-label={`${balanceTitleLabel}: ${balanceValue}. ${balanceTitle}`}
        title={balanceTitle}
        onClick={onOpenFinanceTab}
      >
        <span className="block text-[10px] font-medium text-muted-foreground">
          {balanceTitleLabel}
        </span>
        <span
          className={cn(
            "flex items-center gap-1 text-sm font-semibold tabular-nums transition-colors",
            balance?.side === "debit"
              ? "text-red-600 group-hover:text-red-700"
              : balance?.side === "credit"
                ? "text-emerald-600 group-hover:text-emerald-700"
                : balance?.needsReconciliation
                  ? "text-amber-700 group-hover:text-amber-800"
                  : "text-foreground group-hover:text-primary",
          )}
        >
          <span>{balanceDisplay}</span>
          {balance?.needsReconciliation ? (
            <AlertTriangle className="size-3.5 text-amber-600" aria-hidden="true" />
          ) : null}
        </span>
      </button>
      {availablePrepayment > 0 ? (
        <div data-testid="patient-header-prepayment" className="shrink-0 px-1 text-left">
          <span className="block text-[10px] font-medium text-muted-foreground">
            {lang === "de" ? "Vorauszahlung (nicht verrechnet)" : "Предоплата (не зачтена)"}
          </span>
          <span className="flex flex-wrap items-center gap-2 text-sm font-semibold tabular-nums text-emerald-700">
            <span className="money">{formatMoney(String(availablePrepayment), accountStatement?.currency)}</span>
            {canCreateInvoices ? (
              <>
                <StaffLink
                  to={`/invoices?create=1&patient=${encodeURIComponent(patientId ?? "")}&invoice_type=final`}
                  className="inline-flex items-center rounded-md border border-emerald-300 px-1.5 py-0.5 text-[11px] font-semibold text-emerald-800 hover:bg-emerald-50 pointer-coarse:min-h-11 pointer-coarse:px-3 pointer-coarse:text-xs"
                  title={
                    lang === "de"
                      ? "Schlussrechnung erstellen: die Vorauszahlung wird bei der Ausgabe verrechnet"
                      : "Создать итоговый счёт: предоплата зачтётся при выпуске"
                  }
                >
                  {lang === "de" ? "Rechnung erstellen" : "Создать счёт"}
                </StaffLink>
                <StaffLink
                  to={`/invoices?create=1&patient=${encodeURIComponent(patientId ?? "")}&invoice_type=interim`}
                  data-testid="patient-header-interim-invoice"
                  className="inline-flex items-center rounded-md border border-border px-1.5 py-0.5 text-[11px] font-semibold text-foreground hover:bg-muted pointer-coarse:min-h-11 pointer-coarse:px-3 pointer-coarse:text-xs"
                >
                  {lang === "de" ? "Zwischenrechnung" : "Промежуточный"}
                </StaffLink>
              </>
            ) : null}
          </span>
        </div>
      ) : null}
    </>
  );
});

type PatientClinicalDocumentActionsBarProps = {
  patientId: string;
  lang: "de" | "ru";
  canViewClinical: boolean;
  canImportDocuments: boolean;
  canPollImports: boolean;
  refreshTrigger: number;
  onScan: () => void;
};

/**
 * Colocates clinical-import badge polling so 5-second background polls only
 * run while active import jobs exist and never re-render the surrounding
 * patient workspace or active tab.
 */
const PatientClinicalDocumentActionsBar = memo(function PatientClinicalDocumentActionsBar({
  patientId,
  lang,
  canViewClinical,
  canImportDocuments,
  canPollImports,
  refreshTrigger,
  onScan,
}: PatientClinicalDocumentActionsBarProps) {
  const [pollState, setPollState] = useState<{
    patientId: string;
    attentionCount: number;
    hasActiveJobs: boolean;
    forbidden: boolean;
  }>({
    patientId,
    attentionCount: 0,
    hasActiveJobs: false,
    forbidden: false,
  });

  useEffect(() => {
    if (!patientId || !canPollImports) return;
    const controller = new AbortController();
    const { signal } = controller;

    void fetchClinicalDocumentImports(patientId, { signal })
      .then(({ items }) => {
        if (signal.aborted) return;
        const rows = Array.isArray(items) ? items : [];
        let attentionCount = 0;
        let hasActiveJobs = false;
        for (const item of rows) {
          if (ATTENTION_CLINICAL_IMPORT_STATUSES.has(item.status)) attentionCount += 1;
          if (ACTIVE_CLINICAL_IMPORT_POLL_STATUSES.has(item.status)) hasActiveJobs = true;
        }
        startTransition(() => {
          setPollState((current) =>
            current.patientId === patientId &&
            current.attentionCount === attentionCount &&
            current.hasActiveJobs === hasActiveJobs &&
            !current.forbidden
              ? current
              : { patientId, attentionCount, hasActiveJobs, forbidden: false },
          );
        });
      })
      .catch((error: unknown) => {
        if (signal.aborted) return;
        if (error instanceof ApiRequestError && error.status === 403) {
          startTransition(() => {
            setPollState({ patientId, attentionCount: 0, hasActiveJobs: false, forbidden: true });
          });
        }
      });

    return () => {
      controller.abort();
    };
  }, [canPollImports, patientId, refreshTrigger]);

  const shouldPoll =
    canPollImports &&
    pollState.patientId === patientId &&
    pollState.hasActiveJobs &&
    !pollState.forbidden;

  useEffect(() => {
    if (!shouldPoll) return;
    let activeController: AbortController | null = null;
    let cancelled = false;

    const timer = window.setInterval(() => {
      if (typeof document !== "undefined" && document.visibilityState === "hidden") {
        return;
      }
      activeController?.abort();
      const controller = new AbortController();
      activeController = controller;
      const { signal } = controller;
      void fetchClinicalDocumentImports(patientId, { signal })
        .then(({ items }) => {
          if (cancelled || signal.aborted) return;
          const rows = Array.isArray(items) ? items : [];
          let attentionCount = 0;
          let hasActiveJobs = false;
          for (const item of rows) {
            if (ATTENTION_CLINICAL_IMPORT_STATUSES.has(item.status)) attentionCount += 1;
            if (ACTIVE_CLINICAL_IMPORT_POLL_STATUSES.has(item.status)) hasActiveJobs = true;
          }
          startTransition(() => {
            setPollState((current) =>
              current.patientId === patientId &&
              current.attentionCount === attentionCount &&
              current.hasActiveJobs === hasActiveJobs
                ? current
                : { patientId, attentionCount, hasActiveJobs, forbidden: false },
            );
          });
        })
        .catch((error: unknown) => {
          if (cancelled || signal.aborted) return;
          if (error instanceof ApiRequestError && error.status === 403) {
            window.clearInterval(timer);
            startTransition(() => {
              setPollState({ patientId, attentionCount: 0, hasActiveJobs: false, forbidden: true });
            });
          }
        });
    }, 5_000);

    return () => {
      cancelled = true;
      activeController?.abort();
      window.clearInterval(timer);
    };
  }, [patientId, shouldPoll]);

  const importAttentionCount =
    pollState.patientId === patientId ? pollState.attentionCount : 0;

  return (
    <PatientClinicalDocumentActions
      patientId={patientId}
      lang={lang}
      canViewClinical={canViewClinical}
      canImportDocuments={canImportDocuments}
      importAttentionCount={importAttentionCount}
      onScan={onScan}
    />
  );
});

function usePatientDetailWorkspaceContentContent(props: PatientDetailWorkspaceContentProps) {
  const { patientLabelFormatLabel } = usePatientDetailLabels();
  const { user: currentUser } = useAuth();
  const {
    activeTab,
    activeWorkflowAssignees,
    appointmentCarePathKindLabel,
    appointmentSheetOpen,
    appointmentTypeLabel,
    appointments,
    assignBusy,
    assignments,
    assignableStaff,
    canViewLeads,
    canCreateTasks,
    canEditPatientProfile,
    canExportPatientCompliance,
    canImportClinicalDocuments,
    canManage,
    canRevokeAssignments,
    canManageContracts,
    canManageDocuments,
    canManageInvoices,
    canManageRelations,
    canManageWorkflowChecklist,
    canOpenComplianceWorkspace,
    canOpenDocumentsWorkspace,
    canPrintPatientLabel,
    canUseMedicationAi,
    canViewClinical,
    canViewContracts,
    canViewDocuments,
    canViewInvoices,
    canViewFinance,
    complianceExportBusy,
    contractPendingCount,
    contractSignedCount,
    contracts,
    detail,
    documentAlerts,
    documentCategoryFilter,
    documentCategoryOptions,
    documentStatusFilter,
    documentStatusOptions,
    documents,
    documentsFilenameLabel,
    appointmentsTypeLabel,
    usersStatusLabel,
    patientsAssignedByLabel,
    usersCreatedLabel,
    emptyOrdersLabel,
    emptyAppointmentsLabel,
    fieldValue,
    filteredDocuments,
    filteredTimeline,
    financialLedger,
    financialSummary,
    formatDate,
    formatDateTime,
    formatMoney,
    formInputClassName,
    genderLabel,
    groupedTimeline,
    handleExportPatientCompliance,
    handleTabChange,
    hasDocumentFilters,
    hasTimelineFilters,
    id,
    initials,
    insuranceLabel,
    invoiceOpenCount,
    invoiceOutstandingAmount,
    invoiceOverdueCount,
    invoicePaidAmountTotal,
    invoiceTypeLabel,
    invoices,
    lang,
    l,
    legalStatus,
    legalStatusChecklist,
    legalStatusCompletion,
    legalStatusSheetOpen,
    localizedTimelineRangeOptions,
    moneyValueNumber,
    notesSheetOpen,
    onAppointmentSheetOpenChange,
    onAssign,
    onCreateContract,
    onCreateRelation,
    onDeleteRelation,
    onDocumentCategoryFilterChange,
    onDocumentGenerated,
    onDocumentStatusFilterChange,
    onEditContractStatus,
    onEditRelation,
    onLinkRelation,
    onLegalStatusSheetOpenChange,
    onManageInvoice,
    onNotesSheetOpenChange,
    onOpenAppointment,
    onOpenInvoice,
    onOpenOrder,
    onNewRequestForPerson,
    onOpenPatient,
    onOpenProfileEditor,
    onOpenUpload,
    onPreloadOverlayLayers,
    onPrintPatientLabel,
    onResetDocumentFilters,
    onResetTimelineFilters,
    onRevokeAssignment,
    onSelectedAssigneeChange,
    onTimelineCategoryFilterChange,
    onTimelineEntityFilterChange,
    onTimelineOffsetChange,
    onTimelineRangeFilterChange,
    onTimelineSearchChange,
    onTimelineSourceFilterChange,
    onTogglePatientActivation,
    onWorkflowCompleteItem,
    onWorkflowDueDateChange,
    onWorkflowItemTextChange,
    onWorkflowOwnerChange,
    onWorkflowPriorityChange,
    onWorkflowSubmit,
    orderPhaseLabel,
    orders,
    patientDetailStatusLabel,
    patientLabelBusy,
    patientName,
    priorityBadgeClass,
    priorityLabel,
    relationTypeLabel,
    relations,
    reload,
    roleColors,
    roleLabel,
    selectedAssignee,
    servicePackages,
    staffGo,
    statusColors,
    t,
    tabActionError,
    tabError,
    tabLoading,
    timeline,
    timelineCategoryFilter,
    timelineCategoryOptions,
    timelineEntityDotClass,
    timelineEntityFilter,
    timelineHasNextPage,
    timelineItemSurfaceClass,
    timelineLimit,
    timelineOffset,
    timelineRangeFilter,
    timelineSearch,
    timelineSourceFilter,
    timelineSourceOptions,
    timelineSummary,
    timelineTotal,
    tr,
    workflowBusy,
    workflowChecklist,
    workflowChecklistGroups,
    workflowForm,
    workflowItemCount,
    workspaceTabs,
  } = props;
  const canViewAppointments = Boolean(props.canViewAppointments);
  const canViewAssignments = Boolean(props.canViewAssignments);
  const canViewCareHistory = Boolean(props.canViewCareHistory);
  const canViewOperationalSurface = Boolean(props.canViewOperationalSurface);
  const reloadVersion = props.reloadVersion ?? 0;
  const processingRestricted =
    typeof detail.legal_status === "object" &&
    detail.legal_status !== null &&
    (detail.legal_status as Record<string, unknown>).processing_restricted === true;
  const canCreateOrders = props.canCreateOrders && !processingRestricted;
  const canStartClinicalImport = canImportClinicalDocuments && !processingRestricted;

  const [clinicalDocumentImportOpen, setClinicalDocumentImportOpen] = useState(false);
  const [initialClinicalDocumentImport, setInitialClinicalDocumentImport] =
    useState<ClinicalDocumentImport | null>(null);
  const [clinicalImportRefreshTick, setClinicalImportRefreshTick] = useState(0);
  const [accountRevision, setAccountRevision] = useState(0);
  const refreshAccount = useCallback(() => setAccountRevision((value) => value + 1), []);
  const [repeatIntakeLeadId, setRepeatIntakeLeadId] = useState<string | null>(null);
  const [repeatIntakeOpen, setRepeatIntakeOpen] = useState(false);
  const [repeatPickerOpen, setRepeatPickerOpen] = useState(false);
  const [repeatCreationKey, setRepeatCreationKey] = useState<string>();
  const openRepeatIntake = useCallback((leadId: string | null, creationKey?: string) => {
    setRepeatPickerOpen(false); setRepeatIntakeLeadId(leadId); setRepeatCreationKey(creationKey); setRepeatIntakeOpen(true);
  }, []);
  const [createOrderOpen, setCreateOrderOpen] = useState(false);
  const [intakeOrderId, setIntakeOrderId] = useState<string | undefined>();

  const groupedWorkspaceTabs = useMemo(() => {
    const groups = new Map<string, { label: string; tabs: WorkspaceTab[] }>();
    for (const tab of workspaceTabs) {
      const existing = groups.get(tab.group);
      if (existing) {
        existing.tabs.push(tab);
      } else {
        groups.set(tab.group, { label: tab.groupLabel, tabs: [tab] });
      }
    }
    return Array.from(groups.entries());
  }, [workspaceTabs]);

  const handleWorkspaceTabChange = useCallback(
    (nextTab: string) => {
      preloadPatientWorkspaceTab(nextTab);
      handleTabChange(nextTab);
    },
    [handleTabChange],
  );

  const handleOpenFinanceTab = useCallback(() => {
    handleWorkspaceTabChange("finance");
  }, [handleWorkspaceTabChange]);

  const clearInitialClinicalDocumentImport = useCallback(() => {
    setInitialClinicalDocumentImport(null);
  }, []);

  function handleClinicalDocumentImportOpenChange(nextOpen: boolean) {
    setClinicalDocumentImportOpen(nextOpen);
    if (!nextOpen) {
      setInitialClinicalDocumentImport(null);
      setClinicalImportRefreshTick((value) => value + 1);
    }
  }

  const activeTabRef = useRef(activeTab);
  useEffect(() => {
    activeTabRef.current = activeTab;
  }, [activeTab]);

  const openClinicalDocumentImport = useCallback(() => {
    setInitialClinicalDocumentImport(null);
    preloadPatientWorkspaceTab("clinical");
    if (activeTabRef.current !== "clinical") handleTabChange("clinical");
    setClinicalDocumentImportOpen(true);
  }, [handleTabChange]);

  async function recognizeExistingPatientDocument(documentId: string) {
    if (!id) return;
    const created = await createClinicalDocumentImport(id, documentId);
    setInitialClinicalDocumentImport(created);
    setClinicalImportRefreshTick((value) => value + 1);
    preloadPatientWorkspaceTab("clinical");
    if (activeTab !== "clinical") handleTabChange("clinical");
    setClinicalDocumentImportOpen(true);
  }

  return (
    <div className="patient-workspace space-y-3">
      <div className="patient-workspace-header flex flex-wrap items-center gap-3">
        <div className="flex items-center justify-center size-10 shrink-0 rounded-full bg-[var(--brand)] text-[12px] font-semibold text-primary-foreground">
          {initials}
        </div>
        <div className="min-w-[180px] flex-1 sm:min-w-[220px]">
          <div className="flex items-center gap-2 flex-wrap">
            <h1 className="min-w-0 max-w-full text-xl font-semibold tracking-tight text-foreground [overflow-wrap:anywhere]" title={patientName(detail)}>{patientName(detail)}</h1>
            <StatusActionPill
              isActive={detail.is_active}
              activeLabel={t.common_active}
              inactiveLabel={t.common_inactive}
              toggleActiveLabel={l("patients_deactivate_patient")}
              toggleInactiveLabel={l("patients_activate_patient")}
              onToggle={onTogglePatientActivation}
            />
            {detail.functional_labels?.map((label) => (
              <Badge
                key={`${detail.id}-${label}`}
                variant="outline"
                className={cn("rounded-full text-[10.5px]", functionalLabelChipClass(label))}
              >
                {humanizeFunctionalLabel(label)}
              </Badge>
            ))}
          </div>
          <p className="mt-0.5 text-[12px] font-mono text-muted-foreground">{detail.patient_id}</p>
        </div>
        <PatientHeaderAccountBalance
          patientId={id}
          activeTab={activeTab}
          accountRevision={accountRevision}
          reloadVersion={reloadVersion}
          canViewFinance={canViewFinance}
          canCreateInvoices={hasCapability(currentUser, "invoices.create")}
          lang={lang}
          balanceTitleLabel={t.invoices_workspace_balance}
          formatMoney={formatMoney}
          onOpenFinanceTab={handleOpenFinanceTab}
        />
        <div className="flex basis-full flex-wrap items-center justify-between gap-2 border-t border-border pt-2">
        <div className="flex flex-wrap items-center gap-2">
          {id ? (
            <PatientPortalHeaderActions
              key={id}
              patientId={id}
              patientEmail={detail.email}
              assignments={assignments}
              servicePackages={servicePackages}
              lang={lang}
              reloadKey={reloadVersion}
              onActivated={reload}
            />
          ) : null}
        </div>
        <div className="flex flex-wrap items-center justify-end gap-2">
        {canPrintPatientLabel ? (
          <NativeComboboxSelect
            value=""
            data-readonly="exempt"
            aria-label={l("patients_print_label")}
            title={l("patients_print_label")}
            hidePlaceholderOption
            disabled={patientLabelBusy}
            onChange={(event) => {
              if (!event.target.value) return;
              onPrintPatientLabel(event.target.value as PatientLabelFormatId);
            }}
            className="h-8 rounded-lg bg-field text-[13px] gap-1.5 w-auto"
          >
            <option value="">{l("patients_print_label")}</option>
            {PATIENT_LABEL_FORMAT_OPTIONS.map((option) => (
              <option key={option.id} value={option.id}>
                {patientLabelFormatLabel(option)}
              </option>
            ))}
          </NativeComboboxSelect>
        ) : null}
        {canCreateOrders && id ? (
          <Button
            type="button"
            size="sm"
            variant="outline"
            className="h-9 rounded-lg gap-1.5 px-3.5 whitespace-nowrap"
            onMouseEnter={() => {
              void loadRepeatIntakePicker();
              void loadLeadWizard();
            }}
            onFocus={() => {
              void loadRepeatIntakePicker();
              void loadLeadWizard();
            }}
            onClick={() => {
              void loadRepeatIntakePicker();
              setRepeatPickerOpen(true);
            }}
          >
            <Plus className="size-3.5" />
            {l("patients_repeat_intake")}
          </Button>
        ) : null}
        {canEditPatientProfile && !processingRestricted ? (
          <Button
            size="sm"
            className="h-9 rounded-lg gap-1.5 px-3.5"
            onMouseEnter={onPreloadOverlayLayers}
            onFocus={onPreloadOverlayLayers}
            onClick={() => onOpenProfileEditor()}
          >
            <SquarePen className="size-3.5" />
            {l("patients_edit_profile")}
          </Button>
        ) : null}
        </div>
        </div>
      </div>

      {id ? (
        <PatientClinicalDocumentActionsBar
          patientId={id}
          lang={lang}
          canViewClinical={canViewClinical}
          canImportDocuments={canStartClinicalImport}
          canPollImports={canImportClinicalDocuments}
          refreshTrigger={reloadVersion + clinicalImportRefreshTick}
          onScan={openClinicalDocumentImport}
        />
      ) : null}

      <Tabs value={activeTab} onValueChange={handleWorkspaceTabChange}>
        <div className="rounded-xl border border-border/70 bg-card p-3 shadow-sm lg:hidden">
          <label htmlFor="patient-workspace-section" className="mb-2 block text-xs font-medium text-muted-foreground">{lang === "de" ? "Patientenbereich" : "Раздел пациента"}</label>
          <NativeComboboxSelect
            id="patient-workspace-section"
            data-readonly="exempt"
            value={
              workspaceTabs.find((tab) => patientNavItemMatchesTab(tab, activeTab))?.key ??
              activeTab
            }
            onChange={(event) => handleWorkspaceTabChange(event.target.value)}
          >
            {groupedWorkspaceTabs.map(([group, { label, tabs }]) => (
              <optgroup key={group} label={label}>
                {tabs.map((tab) => (
                  <option key={tab.key} value={tab.key}>{tab.label}</option>
                ))}
              </optgroup>
            ))}
          </NativeComboboxSelect>
        </div>

        <PatientHubSubNav
          activeTab={activeTab}
          lang={lang}
          t={t}
          canViewInvoices={canViewInvoices}
          canViewFinance={canViewFinance}
          canViewContracts={canViewContracts}
          canViewOperationalSurface={canViewOperationalSurface}
          canViewAssignments={canViewAssignments}
          canViewCareHistory={canViewCareHistory}
          onSelectTab={handleWorkspaceTabChange}
          onPreloadTab={preloadPatientWorkspaceTab}
        />

        {tabActionError || tabError ? (
          <div className="mt-4 rounded-2xl border border-rose-200 bg-rose-50 px-4 py-3 text-sm text-rose-700">
            {tabActionError || tabError}
          </div>
        ) : null}

        <Suspense fallback={<TabLoader />}>
          {activeTab === "profile" ? (
            <div className="space-y-4">
              {id ? (
                <LazyPatientOperationalSpotlight
                  key={id}
                  patientId={id}
                  lang={lang}
                  reloadKey={reloadVersion}
                  canViewOrders={canViewCareHistory}
                  canViewAppointments={canViewAppointments}
                  canCreateOrders={canCreateOrders}
                  orderPhaseLabel={orderPhaseLabel}
                  statusLabel={patientDetailStatusLabel}
                  onOpenOrder={(selected) => {
                    if (selected.status === "cancelled" && selected.repeat_lead_id && canViewLeads) {
                      staffGo(`/leads?lead=${encodeURIComponent(selected.repeat_lead_id)}`);
                    } else if (selected.intake_state === "draft" && selected.status !== "cancelled" && canCreateOrders && selected.repeat_lead_id) {
                      openRepeatIntake(selected.repeat_lead_id);
                    } else if (selected.intake_state === "draft" && selected.status !== "cancelled" && canCreateOrders) {
                      setIntakeOrderId(selected.id); setCreateOrderOpen(true);
                    } else {
                      onOpenOrder(selected.id);
                    }
                  }}
                  onOpenAppointment={onOpenAppointment}
                  onOpenOrdersTab={() => handleWorkspaceTabChange("orders")}
                  onOpenAppointmentsTab={() => handleWorkspaceTabChange("appointments")}
                  onStartNewOrder={
                    canCreateOrders ? () => setRepeatPickerOpen(true) : undefined
                  }
                />
              ) : null}
              <LazyPatientOverviewCard
                patientId={id ?? ""}
                caveNote={detail.clinical_warnings ?? null}
                canViewClinical={canViewClinical}
                birthDate={detail.birth_date}
                gender={detail.gender}
                phone={detail.phone_primary}
                email={detail.email}
              />
              <LazyPatientProfileTab
              profileControls={{
                canCreateTasks,
                canEditPatientProfile,
                profileLocked: processingRestricted,
                canExportPatientCompliance,
                canOpenComplianceWorkspace,
                canViewContracts,
                canViewDocuments,
                canViewInvoices,
                canViewLeads,
                canManageDocuments,
              }}
              complianceExportBusy={complianceExportBusy}
              detail={detail}
              fieldValue={fieldValue}
              formatDate={formatDate}
              genderLabel={genderLabel}
              handleExportPatientCompliance={handleExportPatientCompliance}
              id={id}
              insuranceLabel={insuranceLabel}
              l={l}
              legalStatus={legalStatus}
              legalStatusChecklist={legalStatusChecklist}
              legalStatusCompletion={legalStatusCompletion}
              legalStatusSheetOpen={legalStatusSheetOpen}
              notesSheetOpen={notesSheetOpen}
              onLegalStatusSheetOpenChange={onLegalStatusSheetOpenChange}
              onNotesSheetOpenChange={onNotesSheetOpenChange}
              onOpenTab={handleWorkspaceTabChange}
              openProfileEditor={onOpenProfileEditor}
              patientDetailStatusLabel={patientDetailStatusLabel}
              reload={reload}
              reloadVersion={reloadVersion}
              staffGo={staffGo}
              t={t}
              tr={tr}
            />
              {id ? (
                <LazyCustomFieldsSection
                  key={`custom-fields-${id}`}
                  entityId={id}
                  locked={processingRestricted}
                  className="rounded-2xl border border-border/70 bg-card p-4 shadow-sm"
                />
              ) : null}
            </div>
          ) : null}

          {activeTab === "curators" ? (
            <LazyPatientCuratorsTab
              assignments={assignments}
              assignableStaff={assignableStaff}
              assignBusy={assignBusy}
              canManage={canManage}
              canRevoke={canRevokeAssignments}
              formInputClassName={formInputClassName}
              l={l}
              onAssign={onAssign}
              onRevoke={onRevokeAssignment}
              onSelectedAssigneeChange={onSelectedAssigneeChange}
              roleColors={roleColors}
              roleLabel={roleLabel}
              selectedAssignee={selectedAssignee}
              formatDateTime={formatDateTime}
              t={t}
              tr={tr}
            />
          ) : null}

          {activeTab === "relations" ? (
            <LazyPatientRelationsTab
              canManageRelations={canManageRelations}
              formatDateTime={formatDateTime}
              l={l}
              onCreateRelation={onCreateRelation}
              onDeleteRelation={onDeleteRelation}
              onEditRelation={onEditRelation}
              onLinkRelation={canManageRelations ? onLinkRelation : undefined}
              onNewRequestForPerson={onNewRequestForPerson}
              onOpenPatient={onOpenPatient}
              relationTypeLabel={relationTypeLabel}
              relations={relations}
              tabLoading={tabLoading}
            />
          ) : null}

          {activeTab === "orders" ? (
            <LazyPatientOrdersTab
              canCreateOrders={canCreateOrders}
              emptyLabel={emptyOrdersLabel}
              formatDate={formatDate}
              onDraftDeleted={reload}
              onOpenOrder={(orderId) => {
                const selected = orders.find(order => order.id === orderId);
                if (selected?.status === "cancelled" && selected.repeat_lead_id && canViewLeads) {
                  staffGo(`/leads?lead=${encodeURIComponent(selected.repeat_lead_id)}`);
                } else if (selected?.intake_state === "draft" && selected.status !== "cancelled" && canCreateOrders && selected.repeat_lead_id) {
                  openRepeatIntake(selected.repeat_lead_id);
                } else if (selected?.intake_state === "draft" && selected.status !== "cancelled" && canCreateOrders) {
                  setIntakeOrderId(orderId); setCreateOrderOpen(true);
                } else { onOpenOrder(orderId); }
              }}
              orderPhaseLabel={orderPhaseLabel}
              orders={orders}
              patientId={id}
              statusColors={statusColors}
              statusLabel={patientDetailStatusLabel}
              t={t}
              tabLoading={tabLoading}
            />
          ) : null}

          {activeTab === "appointments" ? (
            <LazyPatientAppointmentsTab
              key={detail.id}
              appointmentCarePathKindLabel={appointmentCarePathKindLabel}
              appointmentSheetOpen={appointmentSheetOpen}
              appointmentTypeLabel={appointmentTypeLabel}
              appointments={appointments}
              canManage={hasCapability(currentUser, "appointments.edit") && !processingRestricted}
              emptyLabel={emptyAppointmentsLabel}
              formatDate={formatDate}
              onAppointmentSheetOpenChange={onAppointmentSheetOpenChange}
              onOpenAppointment={onOpenAppointment}
              patientId={id}
              reload={reload}
              t={t}
              tabLoading={tabLoading}
            />
          ) : null}

          {activeTab === "clinical" && id ? (
            <LazyPatientClinicalTab
              patientId={id}
              patientIdentity={{
                firstName: detail.first_name,
                lastName: detail.last_name,
                birthDate: detail.birth_date,
                patientIdentifier: detail.patient_id,
              }}
              canManage={canManageDocuments && !processingRestricted}
              canImportDocuments={canStartClinicalImport}
              documentImportOpen={clinicalDocumentImportOpen}
              onDocumentImportOpenChange={handleClinicalDocumentImportOpenChange}
              initialDocumentImport={initialClinicalDocumentImport}
              onInitialDocumentImportConsumed={clearInitialClinicalDocumentImport}
              onOpenDocument={(documentId) => staffGo(`/documents/${encodeURIComponent(documentId)}`)}
            />
          ) : null}

          {activeTab === "imaging" && canViewClinical && id ? (
            <LazyPatientImagingTab
              patientId={id}
              patientBirthDate={detail.birth_date}
              canManage={hasCapability(currentUser, "patients.medical.edit") && !processingRestricted}
            />
          ) : null}

          {activeTab === "medication-ai" && canUseMedicationAi && id ? (
            <LazyPatientMedicationAiTab patientId={id} />
          ) : null}

          {activeTab === "documents" ? (
            <LazyPatientDocumentsTab
              l={l}
              patientId={id}
              patient={detail}
              commonNotSet={t.common_not_set}
              commonUnknown={t.common_unknown}
              documentsFilenameLabel={documentsFilenameLabel}
              appointmentsTypeLabel={appointmentsTypeLabel}
              usersStatusLabel={usersStatusLabel}
              patientsAssignedByLabel={patientsAssignedByLabel}
              usersCreatedLabel={usersCreatedLabel}
              tabLoading={tabLoading}
              documents={documents}
              filteredDocuments={filteredDocuments}
              documentAlerts={documentAlerts}
              documentCategoryOptions={documentCategoryOptions}
              documentStatusOptions={documentStatusOptions}
              hasDocumentFilters={hasDocumentFilters}
              documentStatusFilter={documentStatusFilter}
              documentCategoryFilter={documentCategoryFilter}
              onDocumentStatusFilterChange={onDocumentStatusFilterChange}
              onDocumentCategoryFilterChange={onDocumentCategoryFilterChange}
              onDocumentGenerated={onDocumentGenerated}
              onResetDocumentFilters={onResetDocumentFilters}
              canManageDocuments={canManageDocuments}
              onOpenUpload={onOpenUpload}
              onRecognizeDocument={canStartClinicalImport ? recognizeExistingPatientDocument : undefined}
              statusColors={statusColors}
              statusLabel={patientDetailStatusLabel}
              formatDate={formatDate}
            />
          ) : null}

          {activeTab === "contracts" && canViewContracts ? (
            <LazyPatientContractsTab
              l={l}
              commonNotSet={t.common_not_set}
              tabLoading={tabLoading}
              contracts={contracts}
              contractSignedCount={contractSignedCount}
              contractPendingCount={contractPendingCount}
              canManageContracts={canManageContracts}
              onCreateContract={onCreateContract}
              onEditContractStatus={onEditContractStatus}
              statusColors={statusColors}
              statusLabel={patientDetailStatusLabel}
              formatDate={formatDate}
              formatDateTime={formatDateTime}
              onContractTerminated={reload}
            />
          ) : null}

          {activeTab === "finance" && canViewFinance ? (
            <LazyPatientFinanceTab key={detail.id} patientId={detail.id} onOpenInvoices={() => handleWorkspaceTabChange("invoices")} />
          ) : null}

          {activeTab === "billing" && canViewInvoices ? (
            <LazyPatientBillingTab key={detail.id} patientId={detail.id} />
          ) : null}

          {activeTab === "invoices" && canViewInvoices ? (
            <LazyPatientInvoicesTab
              key={detail.id}
              l={l}
              commonNotSet={t.common_not_set}
              tabLoading={tabLoading}
              invoices={invoices}
              invoiceOpenCount={invoiceOpenCount}
              invoiceOverdueCount={invoiceOverdueCount}
              invoiceOutstandingAmount={invoiceOutstandingAmount}
              invoicePaidAmountTotal={invoicePaidAmountTotal}
              financialSummary={financialSummary}
              financialLedger={financialLedger}
              servicePackages={servicePackages}
              patientId={detail.id}
              patientName={patientName(detail)}
              patientEmail={detail.email}
              assignments={assignments}
              canManageInvoices={canManageInvoices}
              onBalanceChanged={refreshAccount}
              onReload={reload}
              onOpenInvoice={onOpenInvoice}
              onManageInvoice={onManageInvoice}
              statusColors={statusColors}
              statusLabel={patientDetailStatusLabel}
              formatDate={formatDate}
              formatDateTime={formatDateTime}
              formatMoney={formatMoney}
              moneyValueNumber={moneyValueNumber}
              invoiceTypeLabel={invoiceTypeLabel}
            />
          ) : null}

          {activeTab === "workflow" ? (
            <LazyPatientWorkflowTab
              l={l}
              commonNotSet={t.common_not_set}
              tabLoading={tabLoading}
              workflowChecklist={workflowChecklist}
              workflowChecklistGroups={workflowChecklistGroups}
              workflowItemCount={workflowItemCount}
              workflowBusy={workflowBusy}
              workflowForm={workflowForm}
              activeWorkflowAssignees={activeWorkflowAssignees}
              canManageWorkflowChecklist={canManageWorkflowChecklist}
              statusColors={statusColors}
              statusLabel={patientDetailStatusLabel}
              formatDateTime={formatDateTime}
              roleLabel={(value) => roleLabel(value, tr)}
              priorityLabel={priorityLabel}
              priorityBadgeClass={priorityBadgeClass}
              onCompleteWorkflowItem={onWorkflowCompleteItem}
              canCompleteWorkflowItem={(item) => canCompletePatientChecklistItem(currentUser, item)}
              onSubmitWorkflowItem={onWorkflowSubmit}
              onWorkflowItemTextChange={onWorkflowItemTextChange}
              onWorkflowOwnerChange={onWorkflowOwnerChange}
              onWorkflowPriorityChange={onWorkflowPriorityChange}
              onWorkflowDueDateChange={onWorkflowDueDateChange}
            />
          ) : null}

          {activeTab === "timeline" ? (
            <LazyPatientTimelineTab
              l={l}
              commonSearch={t.common_search}
              tabLoading={tabLoading}
              timeline={timeline}
              filteredTimeline={filteredTimeline}
              groupedTimeline={groupedTimeline}
              timelineSummary={timelineSummary}
              timelineTotal={timelineTotal}
              timelineOffset={timelineOffset}
              timelineLimit={timelineLimit}
              timelineHasNextPage={timelineHasNextPage}
              timelineEntityFilter={timelineEntityFilter}
              timelineCategoryFilter={timelineCategoryFilter}
              timelineSourceFilter={timelineSourceFilter}
              timelineRangeFilter={timelineRangeFilter}
              timelineSearch={timelineSearch}
              localizedTimelineRangeOptions={localizedTimelineRangeOptions}
              timelineCategoryOptions={timelineCategoryOptions}
              timelineSourceOptions={timelineSourceOptions}
              statusColors={statusColors}
              statusLabel={patientDetailStatusLabel}
              formatDateTime={formatDateTime}
              timelineEntityDotClass={timelineEntityDotClass}
              timelineItemSurfaceClass={timelineItemSurfaceClass}
              timelineAccess={{
                hasTimelineFilters,
                canOpenDocumentsWorkspace,
                canViewContracts,
                canViewInvoices,
                canOpenComplianceWorkspace,
              }}
              patientId={id}
              onTimelineEntityFilterChange={onTimelineEntityFilterChange}
              onTimelineCategoryFilterChange={onTimelineCategoryFilterChange}
              onTimelineSourceFilterChange={onTimelineSourceFilterChange}
              onTimelineRangeFilterChange={onTimelineRangeFilterChange}
              onTimelineSearchChange={onTimelineSearchChange}
              onTimelineOffsetChange={onTimelineOffsetChange}
              onResetTimelineFilters={onResetTimelineFilters}
              onOpenRoute={staffGo}
            />
          ) : null}
        </Suspense>
      </Tabs>

      {createOrderOpen && canCreateOrders ? (
        <Suspense fallback={<TabLoader />}>
          <LazyPatientOrderCreateSheet
            key={`${detail.id}:${intakeOrderId ?? "new"}`}
            patient={detail}
            orderId={intakeOrderId}
            onClose={() => { setCreateOrderOpen(false); setIntakeOrderId(undefined); reload(); }}
            onCreated={(orderId) => {
              setCreateOrderOpen(false);
              setIntakeOrderId(undefined);
              reload();
              onOpenOrder(orderId);
            }}
          />
        </Suspense>
      ) : null}

      {repeatPickerOpen ? (
        <Suspense fallback={null}>
          <LazyRepeatIntakePicker
            patientId={detail.id}
            lang={lang}
            onPick={openRepeatIntake}
            onClose={() => setRepeatPickerOpen(false)}
          />
        </Suspense>
      ) : null}
      {repeatIntakeOpen ? (
        <Suspense
          fallback={(
            <div className="fixed inset-0 z-50 flex items-center justify-center bg-[color-mix(in_srgb,var(--overlay,#000)_35%,transparent)] pt-[max(0.5rem,var(--safe-area-top))] pr-[max(0.5rem,var(--safe-area-right))] pb-[max(0.5rem,var(--safe-area-bottom))] pl-[max(0.5rem,var(--safe-area-left))]">
              <div className="flex h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] w-full items-center justify-center rounded-lg border border-border bg-background shadow-xl sm:h-[min(calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom)),52rem)] sm:w-[min(calc(100vw-2rem-var(--safe-area-left)-var(--safe-area-right)),84rem)]">
                <div role="status" className="flex items-center gap-2 text-sm text-muted-foreground">
                  <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
                  {lang === "de" ? "Anfrage wird geladen…" : "Загрузка обращения…"}
                </div>
              </div>
            </div>
          )}
        >
          <LazyLeadWizard
            entryPoint="repeat-patient"
            creationKey={repeatCreationKey}
            leadId={repeatIntakeLeadId}
            open
            createMode={repeatIntakeLeadId === null}
            existingPatient={detail}
            onCreated={(leadId) => {
              setRepeatIntakeLeadId(leadId);
              try { localStorage.removeItem(`gmed:repeat-intake:pending:${detail.id}`); } catch { void 0; }
            }}
            onOpenChange={(open) => {
              if (open) return;
              setRepeatIntakeOpen(false);
              setRepeatIntakeLeadId(null);
              reload();
            }}
            onArchived={() => {
              setRepeatIntakeOpen(false);
              setRepeatIntakeLeadId(null);
              reload();
            }}
            onShowDetails={canViewLeads ? (leadId) => staffGo(`/leads?lead=${encodeURIComponent(leadId)}`) : undefined}
            onConverted={() => {
              setRepeatIntakeOpen(false);
              setRepeatIntakeLeadId(null);
              reload();
            }}
            onOrderCreated={(orderId) => {
              setRepeatIntakeOpen(false);
              setRepeatIntakeLeadId(null);
              reload();
              onOpenOrder(orderId);
            }}
          />
        </Suspense>
      ) : null}
    </div>
  );
}

export const PatientDetailWorkspaceContent = memo(function PatientDetailWorkspaceContent(
  props: PatientDetailWorkspaceContentProps,
) {
  return usePatientDetailWorkspaceContentContent(props);
});
