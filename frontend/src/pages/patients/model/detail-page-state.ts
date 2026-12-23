import type { SetStateAction } from "react";

import type { User } from "@/lib/auth";
import type { Translations } from "@/lib/i18n";
import { hasCapability } from "@/lib/permissions";
import type { ContractFormValidationMessages } from "@/pages/contracts/model/contracts-model";

import {
  canImportPatientClinicalDocuments,
  canLoadPatientAssignableStaff,
  canManagePatientProfile,
  canOpenPatientDocumentsWorkspace,
  canPrintPatientLabel as canPrintPatientLabelFor,
  canViewPatientAppointmentsSurface,
  canViewPatientAssignmentsSurface,
  canViewPatientCareHistorySurface,
  canViewPatientClinicalProfile,
  canViewPatientImaging,
  canViewPatientContractsSurface,
  canViewPatientDocumentsSurface,
  canViewPatientFinanceSurface,
  canViewPatientInvoicesSurface,
  canViewPatientOperationalSurface,
  type PatientTimelineRangeFilter,
} from "./detail-model";
import {
  blankContractForm,
  blankWorkflowChecklistForm,
  normalizeTimelineOffsetValue,
  normalizeTimelineQueryValue,
  normalizeTimelineRangeFilterValue,
  normalizeTimelineSearchValue,
  type ContractFormState,
  type InvoiceStatusFormState,
  type WorkflowChecklistFormState,
} from "./detail-page-helpers";
import type { RelationItem } from "./detail-tab-types";
import { patientPermissions } from "./list-model";

export type PatientDetailPageState = {
  actionErrorState: { patientId: string; message: string };
  selectedAssignee: string;
  assignBusy: boolean;
  activeTab: string;
  version: number;
  tabVersion: number;
  tabActionError: string;
  profileEditorOpen: boolean;
  legalStatusSheetOpen: boolean;
  notesSheetOpen: boolean;
  appointmentSheetOpen: boolean;
  relationEditorOpen: boolean;
  editingRelation: RelationItem | null;
  documentUploadOpen: boolean;
  contractCreateOpen: boolean;
  contractCreateForm: ContractFormState;
  contractBusy: boolean;
  contractStatusId: string;
  contractStatusForm: ContractFormState;
  invoiceManageId: string;
  invoiceStatusForm: InvoiceStatusFormState;
  invoiceBusy: boolean;
  dunningBusy: boolean;
  dunningNote: string;
  complianceExportBusy: boolean;
  patientLabelBusy: boolean;
  workflowBusy: boolean;
  workflowForm: WorkflowChecklistFormState;
  documentStatusFilter: string;
  documentCategoryFilter: string;
  timelineEntityFilter: string;
  timelineCategoryFilter: string;
  timelineSourceFilter: string;
  timelineRangeFilter: PatientTimelineRangeFilter;
  timelineSearch: string;
  timelineOffset: number;
};

export type PatientDetailPagePatch =
  | Partial<PatientDetailPageState>
  | ((current: PatientDetailPageState) => Partial<PatientDetailPageState>);

export function createInitialPatientDetailPageState(
  searchParams: URLSearchParams,
): PatientDetailPageState {
  return {
    actionErrorState: { patientId: "", message: "" },
    selectedAssignee: "",
    assignBusy: false,
    activeTab: searchParams.get("tab") || "profile",
    version: 0,
    tabVersion: 0,
    tabActionError: "",
    profileEditorOpen: false,
    legalStatusSheetOpen: false,
    notesSheetOpen: false,
    appointmentSheetOpen: false,
    relationEditorOpen: false,
    editingRelation: null,
    documentUploadOpen: false,
    contractCreateOpen: false,
    contractCreateForm: blankContractForm(),
    contractBusy: false,
    contractStatusId: "",
    contractStatusForm: blankContractForm(),
    invoiceManageId: "",
    invoiceStatusForm: {
      status: "draft",
      dueDate: "",
      paidAmount: "",
      notes: "",
    },
    invoiceBusy: false,
    dunningBusy: false,
    dunningNote: "",
    complianceExportBusy: false,
    patientLabelBusy: false,
    workflowBusy: false,
    workflowForm: blankWorkflowChecklistForm(),
    documentStatusFilter: "all",
    documentCategoryFilter: "all",
    timelineEntityFilter: normalizeTimelineQueryValue(searchParams.get("entity_type")),
    timelineCategoryFilter: normalizeTimelineQueryValue(searchParams.get("category")),
    timelineSourceFilter: normalizeTimelineQueryValue(searchParams.get("source")),
    timelineRangeFilter: normalizeTimelineRangeFilterValue(searchParams.get("range")),
    timelineSearch: normalizeTimelineSearchValue(searchParams.get("search")),
    timelineOffset: normalizeTimelineOffsetValue(searchParams.get("offset")),
  };
}

export function patientDetailPageReducer(
  state: PatientDetailPageState,
  patch: PatientDetailPagePatch,
): PatientDetailPageState {
  const resolved = typeof patch === "function" ? patch(state) : patch;
  let changed = false;
  for (const key of Object.keys(resolved) as Array<keyof PatientDetailPageState>) {
    if (!Object.is(state[key], resolved[key])) {
      changed = true;
      break;
    }
  }
  if (!changed) return state;
  return {
    ...state,
    ...resolved,
  };
}

export function createPatientDetailPageFieldPatch<K extends keyof PatientDetailPageState>(
  field: K,
  value: SetStateAction<PatientDetailPageState[K]>,
): PatientDetailPagePatch {
  return (current) => {
    const nextValue =
      typeof value === "function"
        ? (value as (previous: PatientDetailPageState[K]) => PatientDetailPageState[K])(
            current[field],
          )
        : value;
    return { [field]: nextValue } as Partial<PatientDetailPageState>;
  };
}

export function buildContractValidationMessages(
  lang: string,
  t: Translations,
): ContractFormValidationMessages {
  return {
    invalidConditionsJson:
      lang === "de"
        ? `${t.contracts_notes}: Bitte geben Sie gültiges JSON ein.`
        : `${t.contracts_notes}: введите корректный JSON.`,
    invalidDate:
      lang === "de"
        ? "Bitte prüfen Sie die Datumsfelder im Vertrag."
        : "Проверьте даты в договоре.",
    invalidDateTime:
      lang === "de"
        ? `${t.contracts_signed_at}: Bitte geben Sie Datum und Uhrzeit korrekt ein.`
        : `${t.contracts_signed_at}: укажите корректные дату и время.`,
    invalidPatient:
      lang === "de"
        ? `${t.contracts_patient}: Bitte wählen Sie einen gültigen Patienten aus.`
        : `${t.contracts_patient}: выберите корректного пациента.`,
    invalidStatus:
      lang === "de"
        ? `${t.users_status}: Bitte wählen Sie einen gültigen Status aus.`
        : `${t.users_status}: выберите корректный статус.`,
    patientRequired: `${t.contracts_patient}: ${t.cf_required}`,
    requiredFields:
      lang === "de"
        ? "Bitte füllen Sie die Pflichtfelder im Vertrag aus."
        : "Заполните обязательные поля договора.",
    sessionExpired: t.uiText.contracts_session_expired_retry ?? t.common_error,
  };
}

const TASK_CREATOR_ROLES = new Set([
  "ceo",
  "patient_manager",
  "concierge",
  "billing",
  "teamlead_interpreter",
  "interpreter",
]);

export type PatientDetailUser = User | null | undefined;

export function derivePatientDetailCapabilities(
  user: PatientDetailUser,
  canStaffPath: (path: string) => boolean,
) {
  const canManage = patientPermissions(user).canManageAssignments;
  const canCreateOrders = hasCapability(user, "orders.edit");
  const canCreateTasks = Boolean(user?.role && TASK_CREATOR_ROLES.has(user.role));
  const canManageRelations = hasCapability(user, "patients.edit");
  const canCreateLeadForRelation =
    hasCapability(user, "leads.edit") &&
    hasCapability(user, "leads.convert") &&
    canStaffPath("/leads");
  const canViewOperationalSurface = canViewPatientOperationalSurface(user);
  const canViewCareHistory = canViewPatientCareHistorySurface(user);
  const canViewAppointments = canViewPatientAppointmentsSurface(user);
  const canViewAssignments = canViewPatientAssignmentsSurface(user);
  const canLoadAssignableStaff = canLoadPatientAssignableStaff(user);
  const canViewClinical = canViewPatientClinicalProfile(user);
  const canViewImaging = canViewPatientImaging(user);
  const canUseMedicationAi = user?.role === "ceo";
  const canViewDocuments = canViewPatientDocumentsSurface(user);
  const canOpenDocumentsWorkspace = canOpenPatientDocumentsWorkspace(user);
  const canManageDocuments = hasCapability(user, "documents.manage");
  const canImportClinicalDocuments = canImportPatientClinicalDocuments(user);
  const canViewContracts = canViewPatientContractsSurface(user);
  const canManageContracts = hasCapability(user, "contracts.edit");
  const canViewInvoices = canViewPatientInvoicesSurface(user);
  const canViewFinance = canViewPatientFinanceSurface(user);
  const canManageInvoices = hasCapability(user, "invoices.finance");
  const canEditPatientProfile = canManagePatientProfile(user);
  const canExportPatientCompliance = canManagePatientProfile(user);
  const canOpenComplianceWorkspace =
    canManagePatientProfile(user) || hasCapability(user, "compliance.view");
  const canPrintPatientLabel = canPrintPatientLabelFor(user);
  const canManageWorkflowChecklist =
    hasCapability(user, "patients.edit") || hasCapability(user, "services.edit");

  return {
    canManage,
    canCreateOrders,
    canCreateTasks,
    canManageRelations,
    canCreateLeadForRelation,
    canViewOperationalSurface,
    canViewCareHistory,
    canViewAppointments,
    canViewAssignments,
    canLoadAssignableStaff,
    canViewClinical,
    canViewImaging,
    canUseMedicationAi,
    canViewDocuments,
    canOpenDocumentsWorkspace,
    canManageDocuments,
    canImportClinicalDocuments,
    canViewContracts,
    canManageContracts,
    canViewInvoices,
    canViewFinance,
    canManageInvoices,
    canEditPatientProfile,
    canExportPatientCompliance,
    canOpenComplianceWorkspace,
    canPrintPatientLabel,
    canManageWorkflowChecklist,
  };
}
