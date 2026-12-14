import { startTransition, useEffect, useMemo, useState } from "react";

import { apiFetch, clearApiCache } from "@/lib/api";
import { appDateKey, appDateKeyOf } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import { localizeWorkflowGroupLabel } from "@/lib/workflow-labels";

import { ASSIGNABLE_STAFF_CACHE_TTL_MS } from "../../data/use-patient-detail-core-data";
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

const EMPTY_STAFF_OPTIONS: StaffOption[] = [];
const EMPTY_STRINGS: string[] = [];
const EMPTY_TIMELINE: PatientTimelineItem[] = [];
const EMPTY_TIMELINE_GROUPS: Array<{
  key: string;
  label: string;
  items: PatientTimelineItem[];
}> = [];
const EMPTY_TIMELINE_RANGE_OPTIONS: Array<{
  value: PatientTimelineRangeFilter;
  label: string;
}> = [];
const EMPTY_WORKFLOW_GROUPS: Array<{
  key: string;
  label: string;
  items: WorkflowChecklistItem[];
}> = [];
const EMPTY_DOCUMENTS: DocumentItem[] = [];

type UsePatientDetailDerivedParams = {
  id: string | undefined;
  user: PatientDetailUser;
  lang: Lang;
  l: (key: string) => string;
  canManage: boolean;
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
};

export function usePatientDetailDerived({
  id,
  user,
  lang,
  l,
  canManage,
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

  const isCuratorsTabActive = activeTab === "curators";
  const assignStaffFallbackKey = patientAssignStaffFallbackPaths(user, canManage).join("|");
  const needsAssignStaffFallback = assignStaffFallbackKey !== "";
  const shouldLoadFallbackStaff = needsAssignStaffFallback && isCuratorsTabActive;
  const [fallbackAssignState, setFallbackAssignState] = useState<{
    key: string;
    items: StaffOption[];
  }>({ key: "", items: EMPTY_STAFF_OPTIONS });

  useEffect(() => {
    if (!shouldLoadFallbackStaff) return;
    let cancelled = false;
    const controller = new AbortController();
    const { signal } = controller;
    const paths = new Set(assignStaffFallbackKey.split("|"));
    const load = (path: string) =>
      paths.has(path)
        ? apiFetch<Array<StaffOption & { assignable?: boolean }>>(path, {
            cacheTtlMs: ASSIGNABLE_STAFF_CACHE_TTL_MS,
            signal,
          })
        : Promise.resolve([] as Array<StaffOption & { assignable?: boolean }>);
    void Promise.all([load("/appointments/meta/staff"), load("/appointments/meta/interpreters")])
      .then(([staffRows, interpreterRows]) => {
        if (!cancelled && !signal.aborted) {
          startTransition(() => {
            setFallbackAssignState({
              key: assignStaffFallbackKey,
              items: mergePatientAssignStaffFallback(staffRows, interpreterRows),
            });
          });
        }
      })
      .catch(() => {
        if (!cancelled && !signal.aborted) {
          startTransition(() => {
            setFallbackAssignState({ key: assignStaffFallbackKey, items: EMPTY_STAFF_OPTIONS });
          });
        }
      });
    return () => {
      cancelled = true;
      controller.abort();
    };
  }, [assignStaffFallbackKey, shouldLoadFallbackStaff]);

  const userRole = user?.role;
  const fallbackAssignStaff =
    needsAssignStaffFallback && fallbackAssignState.key === assignStaffFallbackKey
      ? fallbackAssignState.items
      : EMPTY_STAFF_OPTIONS;

  const assignableStaff = useMemo(
    () =>
      isCuratorsTabActive
        ? (needsAssignStaffFallback ? fallbackAssignStaff : staff).filter((s) =>
            canAssignTarget(userRole, s.role),
          )
        : EMPTY_STAFF_OPTIONS,
    [fallbackAssignStaff, isCuratorsTabActive, needsAssignStaffFallback, staff, userRole],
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
      isTimelineTabActive ? timelineCategoryFacets.map((facet) => facet.value) : EMPTY_STRINGS,
    [isTimelineTabActive, timelineCategoryFacets],
  );
  const timelineSourceOptions = useMemo(
    () =>
      isTimelineTabActive ? timelineSourceFacets.map((facet) => facet.value) : EMPTY_STRINGS,
    [isTimelineTabActive, timelineSourceFacets],
  );

  const filteredTimeline = isTimelineTabActive ? timeline : EMPTY_TIMELINE;
  const groupedTimeline = useMemo(() => {
    if (!isTimelineTabActive || filteredTimeline.length === 0) return EMPTY_TIMELINE_GROUPS;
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
    () => (isTimelineTabActive ? timelineRangeOptions() : EMPTY_TIMELINE_RANGE_OPTIONS),
    [isTimelineTabActive, timelineRangeOptions],
  );
  const timelineHasNextPage =
    isTimelineTabActive && timelineOffset + timeline.length < timelineTotal;

  const workflowChecklistGroups = useMemo(() => {
    if (!isWorkflowTabActive) return EMPTY_WORKFLOW_GROUPS;
    const items = workflowChecklist?.items ?? [];
    if (items.length === 0) return EMPTY_WORKFLOW_GROUPS;
    const grouped = new Map<string, WorkflowChecklistItem[]>();
    for (const item of items) {
      const current = grouped.get(item.checklist_key);
      if (current) {
        current.push(item);
      } else {
        grouped.set(item.checklist_key, [item]);
      }
    }
    return Array.from(grouped.entries()).map(([key, groupItems]) => ({
      key,
      label: localizeWorkflowGroupLabel(key, workflowChecklistLabel(key), l),
      items: groupItems,
    }));
  }, [isWorkflowTabActive, l, workflowChecklist, workflowChecklistLabel]);

  const defaultWorkflowOwnerUserId = useMemo(() => {
    if (!isWorkflowTabActive) return "";
    return (
      activeWorkflowAssignees.find((item) => item.user_id === user?.id)?.user_id ??
      activeWorkflowAssignees[0]?.user_id ??
      ""
    );
  }, [activeWorkflowAssignees, isWorkflowTabActive, user?.id]);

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

  const { documentStatusOptions, documentCategoryOptions } = useMemo(() => {
    if (!isDocumentsTabActive || documents.length === 0) {
      return {
        documentStatusOptions: EMPTY_STRINGS,
        documentCategoryOptions: EMPTY_STRINGS,
      };
    }
    const statuses: Array<string | null | undefined> = [];
    const categories: Array<string | null | undefined> = [];
    for (const item of documents) {
      statuses.push(item.status);
      categories.push(item.category);
    }
    return {
      documentStatusOptions: uniqueSortedNonEmpty(statuses),
      documentCategoryOptions: uniqueSortedNonEmpty(categories),
    };
  }, [documents, isDocumentsTabActive]);

  const filteredDocuments = useMemo(() => {
    if (!isDocumentsTabActive) return EMPTY_DOCUMENTS;
    if (documentStatusFilter === "all" && documentCategoryFilter === "all") {
      return documents;
    }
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

  const { contractSignedCount, contractPendingCount } = useMemo(() => {
    if (!isContractsTabActive || contracts.length === 0) {
      return { contractSignedCount: 0, contractPendingCount: 0 };
    }
    let signed = 0;
    let pending = 0;
    for (const item of contracts) {
      if (item.status === "signed" || item.status === "active") signed += 1;
      else if (item.status === "draft" || item.status === "sent") pending += 1;
    }
    return { contractSignedCount: signed, contractPendingCount: pending };
  }, [contracts, isContractsTabActive]);

  const {
    invoiceOutstandingAmount,
    invoicePaidAmountTotal,
    invoiceOpenCount,
    invoiceOverdueCount,
  } = useMemo(() => {
    if (!isInvoicesTabActive || invoices.length === 0) {
      return {
        invoiceOutstandingAmount: 0,
        invoicePaidAmountTotal: 0,
        invoiceOpenCount: 0,
        invoiceOverdueCount: 0,
      };
    }
    const today = appDateKey();
    let outstanding = 0;
    let paidTotal = 0;
    let openCount = 0;
    let overdueCount = 0;
    for (const item of invoices) {
      const balanceDue = moneyValueNumber(item.balance_due);
      outstanding += balanceDue;
      paidTotal += moneyValueNumber(item.paid_amount);
      if (balanceDue > 0) openCount += 1;
      if (item.status === "overdue") {
        overdueCount += 1;
      } else if (
        item.status !== "draft" &&
        item.status !== "cancelled" &&
        balanceDue > 0 &&
        item.due_date
      ) {
        const dueDate = appDateKeyOf(item.due_date);
        if (dueDate && dueDate < today) overdueCount += 1;
      }
    }
    return {
      invoiceOutstandingAmount: outstanding,
      invoicePaidAmountTotal: paidTotal,
      invoiceOpenCount: openCount,
      invoiceOverdueCount: overdueCount,
    };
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
      clearApiCache(`/patients/${id}/relations`);
      clearApiCache(`/patients/${id}/clinical`);
      clearApiCache(`/patients/${id}/recommendations`);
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

  return {
    assignableStaff,
    activeWorkflowAssignees,
    defaultWorkflowOwnerUserId,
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
