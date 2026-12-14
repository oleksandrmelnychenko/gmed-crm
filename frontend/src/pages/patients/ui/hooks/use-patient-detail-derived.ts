import { useEffect, useMemo, useState, type SetStateAction } from "react";

import { apiFetch, clearApiCache } from "@/lib/api";
import { appDateKey, appDateKeyOf } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import { localizeWorkflowGroupLabel } from "@/lib/workflow-labels";

import {
  mergePatientAssignStaffFallback,
  patientAssignStaffFallbackPaths,
  type PatientTimelineFacet,
  type PatientTimelineItem,
  type PatientTimelineRangeFilter,
} from "../../model/detail-model";
import {
  PATIENT_DETAIL_REALTIME_EVENTS,
  canAssignTarget,
  moneyValueNumber,
  timelineDateGroupKey,
  uniqueSortedNonEmpty,
  usePatientDetailLanguageHelpers,
  type WorkflowChecklistFormState,
} from "../../model/detail-page-helpers";
import type { PatientDetailUser } from "../../model/detail-page-state";
import type {
  ContractItem,
  DocumentItem,
  InvoiceItem,
  WorkflowChecklistItem,
  WorkflowChecklistResponse,
} from "../../model/detail-tab-types";
import {
  normalizePatientLegalStatus,
  useLegalStatusLabels,
} from "../../model/legal-status";
import type {
  PatientAssignment,
  PatientDetail,
  StaffOption,
} from "../../model/list-model";

type UsePatientDetailDerivedParams = {
  id: string | undefined;
  user: PatientDetailUser;
  lang: Lang;
  l: (key: string) => string;
  canManage: boolean;
  version: number;
  reload: () => void;
  activeTab: string;
  detail: PatientDetail | null;
  staff: StaffOption[];
  assignments: PatientAssignment[];
  documents: DocumentItem[];
  contracts: ContractItem[];
  invoices: InvoiceItem[];
  timeline: PatientTimelineItem[];
  timelineTotal: number;
  timelineCategoryFacets: PatientTimelineFacet[];
  timelineSourceFacets: PatientTimelineFacet[];
  workflowChecklist: WorkflowChecklistResponse | null;
  documentStatusFilter: string;
  documentCategoryFilter: string;
  timelineEntityFilter: string;
  timelineCategoryFilter: string;
  timelineSourceFilter: string;
  timelineRangeFilter: PatientTimelineRangeFilter;
  deferredTimelineSearch: string;
  timelineOffset: number;
  workflowOwnerUserId: string;
  setWorkflowForm: (value: SetStateAction<WorkflowChecklistFormState>) => void;
};

export function usePatientDetailDerived({
  id,
  user,
  lang,
  l,
  canManage,
  version,
  reload,
  activeTab,
  detail,
  staff,
  assignments,
  documents,
  contracts,
  invoices,
  timeline,
  timelineTotal,
  timelineCategoryFacets,
  timelineSourceFacets,
  workflowChecklist,
  documentStatusFilter,
  documentCategoryFilter,
  timelineEntityFilter,
  timelineCategoryFilter,
  timelineSourceFilter,
  timelineRangeFilter,
  deferredTimelineSearch,
  timelineOffset,
  workflowOwnerUserId,
  setWorkflowForm,
}: UsePatientDetailDerivedParams) {
  const {
    timelineDateGroupLabel,
    timelineRangeOptions,
    workflowChecklistLabel,
  } = usePatientDetailLanguageHelpers();
  const {
    getPatientLegalStatusChecklist,
    getPatientLegalStatusCompletion,
  } = useLegalStatusLabels();

  const assignStaffFallbackKey = patientAssignStaffFallbackPaths(user, canManage).join("|");
  const needsAssignStaffFallback = assignStaffFallbackKey !== "";
  const [fallbackAssignStaff, setFallbackAssignStaff] = useState<StaffOption[]>([]);

  useEffect(() => {
    if (!assignStaffFallbackKey) {
      setFallbackAssignStaff([]);
      return;
    }
    const controller = new AbortController();
    const paths = new Set(assignStaffFallbackKey.split("|"));
    const load = (path: string) =>
      paths.has(path)
        ? apiFetch<Array<StaffOption & { assignable?: boolean }>>(path, {
            signal: controller.signal,
          })
        : Promise.resolve([] as Array<StaffOption & { assignable?: boolean }>);
    Promise.all([load("/appointments/meta/staff"), load("/appointments/meta/interpreters")])
      .then(([staffRows, interpreterRows]) => {
        if (controller.signal.aborted) return;
        setFallbackAssignStaff(mergePatientAssignStaffFallback(staffRows, interpreterRows));
      })
      .catch(() => {
        if (!controller.signal.aborted) setFallbackAssignStaff([]);
      });
    return () => controller.abort();
  }, [assignStaffFallbackKey, version]);

  const assignableStaff = useMemo(
    () =>
      (needsAssignStaffFallback ? fallbackAssignStaff : staff).filter((s) =>
        canAssignTarget(user?.role, s.role),
      ),
    [fallbackAssignStaff, needsAssignStaffFallback, staff, user?.role],
  );

  const activeWorkflowAssignees = useMemo(
    () =>
      assignments.filter(
        (item) => !item.revoked_at && item.user_active && item.user_role !== "patient",
      ),
    [assignments],
  );

  const isDocumentsTabActive = activeTab === "documents";
  const isContractsTabActive = activeTab === "contracts";
  const isInvoicesTabActive = activeTab === "invoices";
  const isWorkflowTabActive = activeTab === "workflow";
  const isTimelineTabActive = activeTab === "timeline";

  const timelineCategoryOptions = useMemo(
    () =>
      isTimelineTabActive ? timelineCategoryFacets.map((facet) => facet.value) : [],
    [isTimelineTabActive, timelineCategoryFacets],
  );
  const timelineSourceOptions = useMemo(
    () =>
      isTimelineTabActive ? timelineSourceFacets.map((facet) => facet.value) : [],
    [isTimelineTabActive, timelineSourceFacets],
  );

  const filteredTimeline = useMemo(
    () => (isTimelineTabActive ? timeline : []),
    [isTimelineTabActive, timeline],
  );
  const groupedTimeline = useMemo(() => {
    const groups: Array<{
      key: string;
      label: string;
      items: PatientTimelineItem[];
    }> = [];
    let currentGroup:
      | {
          key: string;
          label: string;
          items: PatientTimelineItem[];
        }
      | null = null;

    if (!isTimelineTabActive) return groups;

    for (const item of filteredTimeline) {
      const key = timelineDateGroupKey(item.happened_at);
      const label = timelineDateGroupLabel(item.happened_at);

      if (!currentGroup || currentGroup.key !== key) {
        currentGroup = { key, label, items: [item] };
        groups.push(currentGroup);
      } else {
        currentGroup.items.push(item);
      }
    }

    return groups;
  }, [filteredTimeline, isTimelineTabActive, timelineDateGroupLabel]);

  const localizedTimelineRangeOptions = useMemo(
    () => (isTimelineTabActive ? timelineRangeOptions() : []),
    [isTimelineTabActive, timelineRangeOptions],
  );
  const timelineHasNextPage =
    isTimelineTabActive && timelineOffset + timeline.length < timelineTotal;

  const workflowChecklistGroups = useMemo(() => {
    if (!isWorkflowTabActive) return [];
    const items = workflowChecklist?.items ?? [];
    const grouped = new Map<string, WorkflowChecklistItem[]>();
    for (const item of items) {
      const current = grouped.get(item.checklist_key) ?? [];
      current.push(item);
      grouped.set(item.checklist_key, current);
    }
    return Array.from(grouped.entries()).map(([key, groupItems]) => ({
      key,
      label: localizeWorkflowGroupLabel(key, workflowChecklistLabel(key), l),
      items: groupItems,
    }));
  }, [isWorkflowTabActive, l, workflowChecklist, workflowChecklistLabel]);

  const legalStatus = useMemo(
    () => normalizePatientLegalStatus(detail?.legal_status),
    [detail?.legal_status],
  );
  const legalStatusChecklist = useMemo(
    () => getPatientLegalStatusChecklist(legalStatus, lang),
    [getPatientLegalStatusChecklist, lang, legalStatus],
  );
  const legalStatusCompletion = useMemo(
    () => getPatientLegalStatusCompletion(legalStatus),
    [getPatientLegalStatusCompletion, legalStatus],
  );

  const documentStatusOptions = useMemo(() => {
    if (!isDocumentsTabActive) return [];
    return uniqueSortedNonEmpty(documents.map((item) => item.status));
  }, [documents, isDocumentsTabActive]);

  const documentCategoryOptions = useMemo(() => {
    if (!isDocumentsTabActive) return [];
    return uniqueSortedNonEmpty(documents.map((item) => item.category));
  }, [documents, isDocumentsTabActive]);

  const filteredDocuments = useMemo(() => {
    if (!isDocumentsTabActive) return [];
    return documents.filter((item) => {
      if (documentStatusFilter !== "all" && (item.status ?? "") !== documentStatusFilter) {
        return false;
      }
      if (documentCategoryFilter !== "all" && (item.category ?? "") !== documentCategoryFilter) {
        return false;
      }
      return true;
    });
  }, [documentCategoryFilter, documentStatusFilter, documents, isDocumentsTabActive]);

  const hasDocumentFilters =
    isDocumentsTabActive &&
    (documentStatusFilter !== "all" || documentCategoryFilter !== "all");

  const contractSignedCount = useMemo(
    () =>
      isContractsTabActive
        ? contracts.filter((item) => item.status === "signed" || item.status === "active").length
        : 0,
    [contracts, isContractsTabActive],
  );
  const contractPendingCount = useMemo(
    () =>
      isContractsTabActive
        ? contracts.filter((item) => item.status === "draft" || item.status === "sent").length
        : 0,
    [contracts, isContractsTabActive],
  );

  const invoiceOutstandingAmount = useMemo(
    () =>
      isInvoicesTabActive
        ? invoices.reduce((sum, item) => sum + moneyValueNumber(item.balance_due), 0)
        : 0,
    [invoices, isInvoicesTabActive],
  );
  const invoicePaidAmountTotal = useMemo(
    () =>
      isInvoicesTabActive
        ? invoices.reduce((sum, item) => sum + moneyValueNumber(item.paid_amount), 0)
        : 0,
    [invoices, isInvoicesTabActive],
  );
  const invoiceOpenCount = useMemo(
    () =>
      isInvoicesTabActive
        ? invoices.filter((item) => moneyValueNumber(item.balance_due) > 0).length
        : 0,
    [invoices, isInvoicesTabActive],
  );
  const invoiceOverdueCount = useMemo(() => {
    if (!isInvoicesTabActive) return 0;
    const today = appDateKey();
    return invoices.filter((item) => {
      if (item.status === "overdue") return true;
      if (item.status === "draft" || item.status === "cancelled") return false;
      if (moneyValueNumber(item.balance_due) <= 0 || !item.due_date) return false;
      const dueDate = appDateKeyOf(item.due_date);
      return Boolean(dueDate) && dueDate < today;
    }).length;
  }, [invoices, isInvoicesTabActive]);

  const hasTimelineFilters =
    isTimelineTabActive &&
    (timelineEntityFilter !== "all" ||
      timelineCategoryFilter !== "all" ||
      timelineSourceFilter !== "all" ||
      timelineRangeFilter !== "all" ||
      deferredTimelineSearch.trim().length > 0);

  useDebouncedRealtimeSubscription(
    PATIENT_DETAIL_REALTIME_EVENTS,
    (_event, events) => {
      if (!id) return;
      const matchesCurrentPatient = events.some(
        (event) =>
          event.patient_id === id ||
          (event.entity_type === "patient" && event.entity_id === id),
      );
      if (!matchesCurrentPatient) return;

      clearApiCache(`/patients/${id}`);
      clearApiCache(`/patients/${id}/cases`);
      clearApiCache(`/patients/${id}/orders`);
      clearApiCache(`/patients/${id}/appointments`);
      clearApiCache(`/patients/${id}/documents`);
      clearApiCache(`/patients/${id}/document-alerts`);
      clearApiCache(`/patients/${id}/framework-contracts`);
      clearApiCache(`/patients/${id}/financial-ledger`);
      clearApiCache(`/patients/${id}/financial-summary`);
      clearApiCache(`/patients/${id}/account-statement`);
      clearApiCache(`/patients/${id}/invoices`);
      clearApiCache(`/patients/${id}/service-packages`);
      clearApiCache(`/patients/${id}/timeline`);
      clearApiCache(`/patients/${id}/workflow-checklist`);
      reload();
    },
    250,
  );

  useEffect(() => {
    if (!isWorkflowTabActive) return;
    if (workflowOwnerUserId) return;
    const preferredAssignee =
      activeWorkflowAssignees.find((item) => item.user_id === user?.id)?.user_id ??
      activeWorkflowAssignees[0]?.user_id ??
      "";
    if (!preferredAssignee) return;
    setWorkflowForm((current) => ({
      ...current,
      ownerUserId: preferredAssignee,
    }));
  }, [
    activeWorkflowAssignees,
    isWorkflowTabActive,
    setWorkflowForm,
    user?.id,
    workflowOwnerUserId,
  ]);

  return {
    assignableStaff,
    activeWorkflowAssignees,
    timelineCategoryOptions,
    timelineSourceOptions,
    filteredTimeline,
    groupedTimeline,
    localizedTimelineRangeOptions,
    timelineHasNextPage,
    workflowChecklistGroups,
    legalStatus,
    legalStatusChecklist,
    legalStatusCompletion,
    documentStatusOptions,
    documentCategoryOptions,
    filteredDocuments,
    hasDocumentFilters,
    contractSignedCount,
    contractPendingCount,
    invoiceOutstandingAmount,
    invoicePaidAmountTotal,
    invoiceOpenCount,
    invoiceOverdueCount,
    hasTimelineFilters,
  };
}
