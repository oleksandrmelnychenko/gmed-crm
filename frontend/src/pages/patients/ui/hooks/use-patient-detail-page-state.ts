import {
  useCallback,
  useEffect,
  useReducer,
  type SetStateAction,
} from "react";
import type { SetURLSearchParams } from "react-router-dom";

import {
  normalizePatientDetailTab,
  type PatientTimelineRangeFilter,
} from "../../model/detail-model";
import {
  normalizeTimelineOffsetValue,
  normalizeTimelineQueryValue,
  normalizeTimelineRangeFilterValue,
  normalizeTimelineSearchValue,
  type ContractFormState,
  type InvoiceStatusFormState,
  type WorkflowChecklistFormState,
} from "../../model/detail-page-helpers";
import {
  createInitialPatientDetailPageState,
  createPatientDetailPageFieldPatch,
  patientDetailPageReducer,
  type PatientDetailPageState,
} from "../../model/detail-page-state";
import type { RelationItem } from "../../model/detail-tab-types";

type PatientDetailTabCapabilities = {
  canViewOperationalSurface: boolean;
  canViewCareHistory: boolean;
  canViewAppointments: boolean;
  canViewAssignments: boolean;
  canViewClinical: boolean;
  canUseMedicationAi: boolean;
  canViewDocuments: boolean;
  canViewContracts: boolean;
  canViewInvoices: boolean;
  canViewFinance: boolean;
};

type UsePatientDetailPageStateParams = {
  id: string | undefined;
  searchParams: URLSearchParams;
  setSearchParams: SetURLSearchParams;
  capabilities: PatientDetailTabCapabilities;
};

export function usePatientDetailPageState({
  id,
  searchParams,
  setSearchParams,
  capabilities,
}: UsePatientDetailPageStateParams) {
  const [pageState, dispatchPageState] = useReducer(
    patientDetailPageReducer,
    searchParams,
    createInitialPatientDetailPageState,
  );

  const setActionErrorState = useCallback(
    (value: SetStateAction<PatientDetailPageState["actionErrorState"]>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("actionErrorState", value)),
    [],
  );
  const setSelectedAssignee = useCallback(
    (value: SetStateAction<string>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("selectedAssignee", value)),
    [],
  );
  const setAssignBusy = useCallback(
    (value: SetStateAction<boolean>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("assignBusy", value)),
    [],
  );
  const setActiveTab = useCallback(
    (value: SetStateAction<string>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("activeTab", value)),
    [],
  );
  const setVersion = useCallback(
    (value: SetStateAction<number>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("version", value)),
    [],
  );
  const setTabVersion = useCallback(
    (value: SetStateAction<number>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("tabVersion", value)),
    [],
  );
  const setTabActionError = useCallback(
    (value: SetStateAction<string>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("tabActionError", value)),
    [],
  );
  const setProfileEditorOpen = useCallback(
    (value: SetStateAction<boolean>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("profileEditorOpen", value)),
    [],
  );
  const setLegalStatusSheetOpen = useCallback(
    (value: SetStateAction<boolean>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("legalStatusSheetOpen", value)),
    [],
  );
  const setNotesSheetOpen = useCallback(
    (value: SetStateAction<boolean>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("notesSheetOpen", value)),
    [],
  );
  const setAppointmentSheetOpen = useCallback(
    (value: SetStateAction<boolean>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("appointmentSheetOpen", value)),
    [],
  );
  const setRelationEditorOpen = useCallback(
    (value: SetStateAction<boolean>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("relationEditorOpen", value)),
    [],
  );
  const setEditingRelation = useCallback(
    (value: SetStateAction<RelationItem | null>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("editingRelation", value)),
    [],
  );
  const setDocumentUploadOpen = useCallback(
    (value: SetStateAction<boolean>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("documentUploadOpen", value)),
    [],
  );
  const setContractCreateOpen = useCallback(
    (value: SetStateAction<boolean>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("contractCreateOpen", value)),
    [],
  );
  const setContractCreateForm = useCallback(
    (value: SetStateAction<ContractFormState>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("contractCreateForm", value)),
    [],
  );
  const setContractBusy = useCallback(
    (value: SetStateAction<boolean>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("contractBusy", value)),
    [],
  );
  const setContractStatusId = useCallback(
    (value: SetStateAction<string>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("contractStatusId", value)),
    [],
  );
  const setContractStatusForm = useCallback(
    (value: SetStateAction<ContractFormState>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("contractStatusForm", value)),
    [],
  );
  const setInvoiceManageId = useCallback(
    (value: SetStateAction<string>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("invoiceManageId", value)),
    [],
  );
  const setInvoiceStatusForm = useCallback(
    (value: SetStateAction<InvoiceStatusFormState>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("invoiceStatusForm", value)),
    [],
  );
  const setInvoiceBusy = useCallback(
    (value: SetStateAction<boolean>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("invoiceBusy", value)),
    [],
  );
  const setDunningBusy = useCallback(
    (value: SetStateAction<boolean>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("dunningBusy", value)),
    [],
  );
  const setDunningNote = useCallback(
    (value: SetStateAction<string>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("dunningNote", value)),
    [],
  );
  const setComplianceExportBusy = useCallback(
    (value: SetStateAction<boolean>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("complianceExportBusy", value)),
    [],
  );
  const setPatientLabelBusy = useCallback(
    (value: SetStateAction<boolean>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("patientLabelBusy", value)),
    [],
  );
  const setWorkflowBusy = useCallback(
    (value: SetStateAction<boolean>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("workflowBusy", value)),
    [],
  );
  const setWorkflowForm = useCallback(
    (value: SetStateAction<WorkflowChecklistFormState>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("workflowForm", value)),
    [],
  );
  const setDocumentStatusFilter = useCallback(
    (value: SetStateAction<string>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("documentStatusFilter", value)),
    [],
  );
  const setDocumentCategoryFilter = useCallback(
    (value: SetStateAction<string>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("documentCategoryFilter", value)),
    [],
  );
  const setTimelineEntityFilter = useCallback(
    (value: SetStateAction<string>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("timelineEntityFilter", value)),
    [],
  );
  const setTimelineCategoryFilter = useCallback(
    (value: SetStateAction<string>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("timelineCategoryFilter", value)),
    [],
  );
  const setTimelineSourceFilter = useCallback(
    (value: SetStateAction<string>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("timelineSourceFilter", value)),
    [],
  );
  const setTimelineRangeFilter = useCallback(
    (value: SetStateAction<PatientTimelineRangeFilter>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("timelineRangeFilter", value)),
    [],
  );
  const setTimelineSearch = useCallback(
    (value: SetStateAction<string>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("timelineSearch", value)),
    [],
  );
  const setTimelineOffset = useCallback(
    (value: SetStateAction<number>) =>
      dispatchPageState(createPatientDetailPageFieldPatch("timelineOffset", value)),
    [],
  );

  const reload = useCallback(() => {
    setActionErrorState((current) =>
      current.patientId === (id ?? "") ? { patientId: id ?? "", message: "" } : current,
    );
    setVersion((v) => v + 1);
    setTabVersion((v) => v + 1);
  }, [id, setActionErrorState, setTabVersion, setVersion]);

  const applyActiveTab = useCallback(
    (nextTab: string) => {
      setActiveTab(nextTab);
      setTabActionError("");
    },
    [setActiveTab, setTabActionError],
  );

  const handleTabChange = useCallback(
    (nextTab: string) => {
      applyActiveTab(nextTab);
      const nextParams = new URLSearchParams(searchParams);
      if (nextTab === "profile") {
        nextParams.delete("tab");
      } else {
        nextParams.set("tab", nextTab);
      }
      setSearchParams(nextParams, { replace: true });
    },
    [applyActiveTab, searchParams, setSearchParams],
  );

  const isTimelineTabActive = pageState.activeTab === "timeline";
  const {
    timelineEntityFilter,
    timelineCategoryFilter,
    timelineSourceFilter,
    timelineRangeFilter,
    timelineSearch,
    timelineOffset,
  } = pageState;

  const applyTimelineFiltersFromQuery = useCallback(
    ({
      category,
      entity,
      offset,
      range,
      search,
      source,
    }: {
      category: string;
      entity: string;
      offset: number;
      range: PatientTimelineRangeFilter;
      search: string;
      source: string;
    }) => {
      if (timelineEntityFilter !== entity) setTimelineEntityFilter(entity);
      if (timelineCategoryFilter !== category) setTimelineCategoryFilter(category);
      if (timelineSourceFilter !== source) setTimelineSourceFilter(source);
      if (timelineRangeFilter !== range) setTimelineRangeFilter(range);
      if (timelineSearch !== search) setTimelineSearch(search);
      if (timelineOffset !== offset) setTimelineOffset(offset);
    },
    [
      setTimelineCategoryFilter,
      setTimelineEntityFilter,
      setTimelineOffset,
      setTimelineRangeFilter,
      setTimelineSearch,
      setTimelineSourceFilter,
      timelineCategoryFilter,
      timelineEntityFilter,
      timelineOffset,
      timelineRangeFilter,
      timelineSearch,
      timelineSourceFilter,
    ],
  );

  useEffect(() => {
    if (!isTimelineTabActive) return;
    const nextEntityFilter = normalizeTimelineQueryValue(searchParams.get("entity_type"));
    const nextCategoryFilter = normalizeTimelineQueryValue(searchParams.get("category"));
    const nextSourceFilter = normalizeTimelineQueryValue(searchParams.get("source"));
    const nextRangeFilter = normalizeTimelineRangeFilterValue(searchParams.get("range"));
    const nextSearch = normalizeTimelineSearchValue(searchParams.get("search"));
    const nextOffset = normalizeTimelineOffsetValue(searchParams.get("offset"));

    applyTimelineFiltersFromQuery({
      category: nextCategoryFilter,
      entity: nextEntityFilter,
      offset: nextOffset,
      range: nextRangeFilter,
      search: nextSearch,
      source: nextSourceFilter,
    });
  }, [applyTimelineFiltersFromQuery, isTimelineTabActive, searchParams]);

  useEffect(() => {
    if (!isTimelineTabActive) return;
    const nextParams = new URLSearchParams(searchParams);

    if (timelineEntityFilter === "all") nextParams.delete("entity_type");
    else nextParams.set("entity_type", timelineEntityFilter);

    if (timelineCategoryFilter === "all") nextParams.delete("category");
    else nextParams.set("category", timelineCategoryFilter);

    if (timelineSourceFilter === "all") nextParams.delete("source");
    else nextParams.set("source", timelineSourceFilter);

    if (timelineRangeFilter === "all") nextParams.delete("range");
    else nextParams.set("range", timelineRangeFilter);

    if (!timelineSearch.trim()) nextParams.delete("search");
    else nextParams.set("search", timelineSearch.trim());

    if (timelineOffset <= 0) nextParams.delete("offset");
    else nextParams.set("offset", String(timelineOffset));

    if (nextParams.toString() !== searchParams.toString()) {
      setSearchParams(nextParams, { replace: true });
    }
  }, [
    isTimelineTabActive,
    searchParams,
    setSearchParams,
    timelineCategoryFilter,
    timelineEntityFilter,
    timelineOffset,
    timelineRangeFilter,
    timelineSearch,
    timelineSourceFilter,
  ]);

  const {
    canViewOperationalSurface,
    canViewCareHistory,
    canViewAppointments,
    canViewAssignments,
    canViewClinical,
    canUseMedicationAi,
    canViewDocuments,
    canViewContracts,
    canViewInvoices,
    canViewFinance,
  } = capabilities;

  useEffect(() => {
    const requestedTab = searchParams.get("tab");
    const normalizedTab = normalizePatientDetailTab(requestedTab, {
      canViewOperationalSurface,
      canViewCareHistory,
      canViewAppointments,
      canViewAssignments,
      canViewClinical,
      canUseMedicationAi,
      canViewDocuments,
      canViewContracts,
      canViewInvoices,
      canViewFinance,
    });

    if (pageState.activeTab !== normalizedTab) {
      applyActiveTab(normalizedTab);
    }

    if ((requestedTab ?? "profile") !== normalizedTab) {
      const nextParams = new URLSearchParams(searchParams);
      if (normalizedTab === "profile") {
        nextParams.delete("tab");
      } else {
        nextParams.set("tab", normalizedTab);
      }
      setSearchParams(nextParams, { replace: true });
    }
  }, [
    applyActiveTab,
    canUseMedicationAi,
    canViewAppointments,
    canViewAssignments,
    canViewCareHistory,
    canViewClinical,
    canViewContracts,
    canViewDocuments,
    canViewFinance,
    canViewInvoices,
    canViewOperationalSurface,
    pageState.activeTab,
    searchParams,
    setSearchParams,
  ]);

  const handleResetDocumentFilters = useCallback(() => {
    setDocumentStatusFilter("all");
    setDocumentCategoryFilter("all");
  }, [setDocumentCategoryFilter, setDocumentStatusFilter]);

  const handleResetTimelineFilters = useCallback(() => {
    setTimelineEntityFilter("all");
    setTimelineCategoryFilter("all");
    setTimelineSourceFilter("all");
    setTimelineRangeFilter("all");
    setTimelineSearch("");
    setTimelineOffset(0);
  }, [
    setTimelineCategoryFilter,
    setTimelineEntityFilter,
    setTimelineOffset,
    setTimelineRangeFilter,
    setTimelineSearch,
    setTimelineSourceFilter,
  ]);

  return {
    pageState,
    setActionErrorState,
    setSelectedAssignee,
    setAssignBusy,
    setTabActionError,
    setProfileEditorOpen,
    setLegalStatusSheetOpen,
    setNotesSheetOpen,
    setAppointmentSheetOpen,
    setRelationEditorOpen,
    setEditingRelation,
    setDocumentUploadOpen,
    setContractCreateOpen,
    setContractCreateForm,
    setContractBusy,
    setContractStatusId,
    setContractStatusForm,
    setInvoiceManageId,
    setInvoiceStatusForm,
    setInvoiceBusy,
    setDunningBusy,
    setDunningNote,
    setComplianceExportBusy,
    setPatientLabelBusy,
    setWorkflowBusy,
    setWorkflowForm,
    setDocumentStatusFilter,
    setDocumentCategoryFilter,
    setTimelineEntityFilter,
    setTimelineCategoryFilter,
    setTimelineSourceFilter,
    setTimelineRangeFilter,
    setTimelineSearch,
    setTimelineOffset,
    reload,
    handleTabChange,
    handleResetDocumentFilters,
    handleResetTimelineFilters,
  };
}
