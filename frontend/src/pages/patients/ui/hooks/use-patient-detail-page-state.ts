import {
  startTransition,
  useCallback,
  useEffect,
  useReducer,
  useState,
  type SetStateAction,
} from "react";
import { useSearchParams } from "react-router-dom";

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
  canViewImaging: boolean;
  canUseMedicationAi: boolean;
  canViewDocuments: boolean;
  canViewContracts: boolean;
  canViewInvoices: boolean;
  canViewFinance: boolean;
};

type UsePatientDetailPageStateParams = {
  id: string | undefined;
  capabilities: PatientDetailTabCapabilities;
};

export function usePatientDetailPageState({
  id,
  capabilities,
}: UsePatientDetailPageStateParams) {
  const [searchParams, setSearchParams] = useSearchParams();
  const [pageState, dispatchPageState] = useReducer(
    patientDetailPageReducer,
    searchParams,
    createInitialPatientDetailPageState,
  );
  const [tabActionErrorState, setTabActionErrorState] = useState<{
    tab: string;
    message: string;
  }>({ tab: "", message: "" });
  const [timelineSearchDraft, setTimelineSearchDraft] = useState<{
    urlSearch: string;
    raw: string;
  }>({ urlSearch: "", raw: "" });

  const {
    canViewOperationalSurface,
    canViewCareHistory,
    canViewAppointments,
    canViewAssignments,
    canViewClinical,
    canViewImaging,
    canUseMedicationAi,
    canViewDocuments,
    canViewContracts,
    canViewInvoices,
    canViewFinance,
  } = capabilities;

  const requestedTab = searchParams.get("tab");
  const activeTab = normalizePatientDetailTab(requestedTab, {
    canViewOperationalSurface,
    canViewCareHistory,
    canViewAppointments,
    canViewAssignments,
    canViewClinical,
    canViewImaging,
    canUseMedicationAi,
    canViewDocuments,
    canViewContracts,
    canViewInvoices,
    canViewFinance,
  });

  const needsTabUrlNormalization = (requestedTab ?? "profile") !== activeTab;

  useEffect(() => {
    if (!needsTabUrlNormalization) return;
    setSearchParams(
      (previous) => {
        const nextParams = new URLSearchParams(previous);
        if (activeTab === "profile") {
          nextParams.delete("tab");
        } else {
          nextParams.set("tab", activeTab);
        }
        return nextParams.toString() === previous.toString() ? previous : nextParams;
      },
      { replace: true },
    );
  }, [activeTab, needsTabUrlNormalization, setSearchParams]);

  const urlTimelineEntityFilter = normalizeTimelineQueryValue(searchParams.get("entity_type"));
  const urlTimelineCategoryFilter = normalizeTimelineQueryValue(searchParams.get("category"));
  const urlTimelineSourceFilter = normalizeTimelineQueryValue(searchParams.get("source"));
  const urlTimelineRangeFilter = normalizeTimelineRangeFilterValue(searchParams.get("range"));
  const urlTimelineSearch = normalizeTimelineSearchValue(searchParams.get("search"));
  const urlTimelineOffset = normalizeTimelineOffsetValue(searchParams.get("offset"));
  const timelineSearch =
    timelineSearchDraft.urlSearch === urlTimelineSearch
      ? timelineSearchDraft.raw
      : urlTimelineSearch;
  const tabActionError =
    tabActionErrorState.tab === activeTab ? tabActionErrorState.message : "";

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
    (value: SetStateAction<string>) => {
      setTabActionErrorState((current) => {
        const currentMessage = current.tab === activeTab ? current.message : "";
        const nextMessage = typeof value === "function" ? value(currentMessage) : value;
        if (current.tab === activeTab && current.message === nextMessage) return current;
        return { tab: activeTab, message: nextMessage };
      });
    },
    [activeTab],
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

  const updateTimelineParam = useCallback(
    (key: string, nextValue: string, resetOffset: boolean) => {
      startTransition(() => {
        setSearchParams(
          (previous) => {
            const nextParams = new URLSearchParams(previous);
            if (!nextValue || nextValue === "all") {
              nextParams.delete(key);
            } else {
              nextParams.set(key, nextValue);
            }
            if (resetOffset) {
              nextParams.delete("offset");
            }
            return nextParams.toString() === previous.toString() ? previous : nextParams;
          },
          { replace: true },
        );
      });
    },
    [setSearchParams],
  );

  const setTimelineEntityFilter = useCallback(
    (value: string) => updateTimelineParam("entity_type", value, true),
    [updateTimelineParam],
  );
  const setTimelineCategoryFilter = useCallback(
    (value: string) => updateTimelineParam("category", value, true),
    [updateTimelineParam],
  );
  const setTimelineSourceFilter = useCallback(
    (value: string) => updateTimelineParam("source", value, true),
    [updateTimelineParam],
  );
  const setTimelineRangeFilter = useCallback(
    (value: PatientTimelineRangeFilter) => updateTimelineParam("range", value, true),
    [updateTimelineParam],
  );
  const setTimelineSearch = useCallback(
    (value: string) => {
      const trimmed = value.trim();
      setTimelineSearchDraft({ urlSearch: trimmed, raw: value });
      startTransition(() => {
        setSearchParams(
          (previous) => {
            const nextParams = new URLSearchParams(previous);
            if (!trimmed) nextParams.delete("search");
            else nextParams.set("search", trimmed);
            nextParams.delete("offset");
            return nextParams.toString() === previous.toString() ? previous : nextParams;
          },
          { replace: true },
        );
      });
    },
    [setSearchParams],
  );
  const setTimelineOffset = useCallback(
    (value: number) => {
      startTransition(() => {
        setSearchParams(
          (previous) => {
            const nextParams = new URLSearchParams(previous);
            if (value <= 0) nextParams.delete("offset");
            else nextParams.set("offset", String(Math.floor(value)));
            return nextParams.toString() === previous.toString() ? previous : nextParams;
          },
          { replace: true },
        );
      });
    },
    [setSearchParams],
  );

  const reload = useCallback(() => {
    setActionErrorState((current) =>
      current.patientId === (id ?? "") ? { patientId: id ?? "", message: "" } : current,
    );
    setVersion((v) => v + 1);
    setTabVersion((v) => v + 1);
  }, [id, setActionErrorState, setTabVersion, setVersion]);

  const handleTabChange = useCallback(
    (nextTab: string) => {
      setTabActionErrorState({ tab: nextTab, message: "" });
      startTransition(() => {
        setSearchParams(
          (previous) => {
            const nextParams = new URLSearchParams(previous);
            if (nextTab === "profile") {
              nextParams.delete("tab");
            } else {
              nextParams.set("tab", nextTab);
            }
            return nextParams.toString() === previous.toString() ? previous : nextParams;
          },
          { replace: true },
        );
      });
    },
    [setSearchParams],
  );

  const handleResetDocumentFilters = useCallback(() => {
    dispatchPageState({
      documentStatusFilter: "all",
      documentCategoryFilter: "all",
    });
  }, []);

  const handleResetTimelineFilters = useCallback(() => {
    setTimelineSearchDraft({ urlSearch: "", raw: "" });
    startTransition(() => {
      setSearchParams(
        (previous) => {
          const nextParams = new URLSearchParams(previous);
          nextParams.delete("entity_type");
          nextParams.delete("category");
          nextParams.delete("source");
          nextParams.delete("range");
          nextParams.delete("search");
          nextParams.delete("offset");
          return nextParams.toString() === previous.toString() ? previous : nextParams;
        },
        { replace: true },
      );
    });
  }, [setSearchParams]);

  return {
    pageState: {
      ...pageState,
      activeTab,
      tabActionError,
      timelineEntityFilter: urlTimelineEntityFilter,
      timelineCategoryFilter: urlTimelineCategoryFilter,
      timelineSourceFilter: urlTimelineSourceFilter,
      timelineRangeFilter: urlTimelineRangeFilter,
      timelineSearch,
      timelineOffset: urlTimelineOffset,
    },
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
