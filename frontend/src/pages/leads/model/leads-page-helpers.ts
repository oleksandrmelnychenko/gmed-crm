import type { CreateLeadBody, LeadDetail, LeadsStats } from "@/lib/api/types";
import type { Translations } from "@/lib/i18n";
import { PORTAL_REQUEST_CHANGED_EVENT } from "@/lib/portal-requests";
import type { LeadFailureReasonDraft } from "./lead-failure-reasons";
import type { LeadGateField } from "./lead-gate-form";
import type { LeadPortalStatus } from "./lead-portal-access";
import { LEAD_PURGED_EVENT, LEAD_TIME_REFRESH_EVENTS } from "./lead-time-events";
import { isMinor } from "./lead-wizard.model";
import {
  DEFAULT_FILTERS,
  blankFailedLeadResolutionForm,
  blankLeadForm,
  leadTypeFromLead,
  nonempty,
  type LeadListPeriod,
  type PersistedLeadFilters,
} from "./leads-model";
import type {
  FailedLeadResolutionForm,
  LeadConversionGate,
  LeadFilters,
  LeadForm,
  LeadGateForm,
  LeadListItem,
  LeadPermissions,
} from "./types";

export type LeadPaneTab = "overview" | "process" | "qualification" | "details";
export type LeadTypeTone = "warning" | "brand" | "info" | "neutral";
export type LeadTranslator = (ru: string, de: string) => string;
export type LeadsStateUpdater<T> = T | ((previous: T) => T);
export type LeadAttachmentItem = NonNullable<LeadDetail["attachments"]>[number];

export const GATE_FIELD_IDS: Record<LeadGateField, string> = {
  email: "lead-gate-email",
  phone: "lead-gate-phone",
  dateOfBirth: "lead-gate-date-of-birth",
  legalSex: "lead-gate-legal-sex",
};

export const PORTAL_STATUS_DOT: Record<LeadPortalStatus, string> = {
  none: "bg-transparent",
  disabled: "bg-rose-500",
  never_logged_in: "bg-amber-400",
  password_pending: "bg-amber-400",
  active: "bg-emerald-500",
};

export const LEAD_DEFAULT_FROZEN_COLUMNS = ["lead"];
export const LEAD_MAX_FROZEN_COLUMNS = 2;
export const LEAD_PAGE_SIZE = 50;
export const FAILED_OUTCOME_OPTIONS = ["archived", "delete_anonymized"] as const;
export const ACTIVE_WIZARD_LEAD_STATUSES = new Set(["new", "in_progress", "qualified"]);

export const CONCIERGE_VISIBLE_LEAD_COLUMN_IDS = new Set([
  "lead",
  "lead_type",
  "repeat_intake",
  "status",
  "days_in_status",
  "received_at",
  "email",
  "phone",
  "source",
  "country",
  "country_code",
]);

export const PERSISTED_LEAD_FILTERS_DEFAULTS: PersistedLeadFilters = {
  status: DEFAULT_FILTERS.status,
  leadType: DEFAULT_FILTERS.leadType,
  source: DEFAULT_FILTERS.source,
  country: DEFAULT_FILTERS.country,
  includeArchived: DEFAULT_FILTERS.includeArchived,
};

export const LEAD_REALTIME_EVENTS = [
  "lead.created",
  "lead.updated",
  "lead.status_changed",
  "lead.payment_status_changed",
  "lead.promoted_to_console",
  "lead.converted",
  "lead.failed_resolved",
  "lead.portal_updated",
  PORTAL_REQUEST_CHANGED_EVENT,
  ...LEAD_TIME_REFRESH_EVENTS,
  LEAD_PURGED_EVENT,
] as const;

export function isValidPersistedLeadFilters(value: unknown): value is PersistedLeadFilters {
  return (
    Boolean(value) &&
    typeof value === "object" &&
    typeof (value as Record<string, unknown>).status === "string" &&
    typeof (value as Record<string, unknown>).leadType === "string" &&
    typeof (value as Record<string, unknown>).source === "string" &&
    typeof (value as Record<string, unknown>).country === "string" &&
    typeof (value as Record<string, unknown>).includeArchived === "string"
  );
}

export function leadConsentGiven(lead: LeadDetail, key: "healthcare_consent" | "privacy_consent") {
  return lead.readiness.checks.some((check) => check.key === key && check.passed);
}

export function shouldOpenWizardFromRow(lead: LeadListItem, canConvert: boolean) {
  return (
    canConvert &&
    ACTIVE_WIZARD_LEAD_STATUSES.has(lead.qualification_status) &&
    (!lead.failed_outcome || lead.failed_outcome.status === "none")
  );
}

export function leadTypeTone(type: string): LeadTypeTone {
  if (type === "form") return "warning";
  if (type === "questionnaire") return "brand";
  if (type === "console") return "info";
  return "neutral";
}

export function omitZeroPlaceholder(value: string | null | undefined) {
  const trimmed = value?.trim();
  return trimmed && /^0+$/.test(trimmed) ? null : value;
}

export function rawLeadPayloadText(detail: LeadDetail, key: string) {
  const rawPayload = detail.raw_payload;
  if (!rawPayload || typeof rawPayload !== "object" || !("payload" in rawPayload)) {
    return null;
  }
  const payload = (rawPayload as { payload?: unknown }).payload;
  if (!payload || typeof payload !== "object" || !(key in payload)) {
    return null;
  }
  const value = (payload as Record<string, unknown>)[key];
  return typeof value === "string" && value.trim() ? value.trim() : null;
}

export function normalizeDisplayDate(value: string | null | undefined) {
  const trimmed = value?.trim();
  if (!trimmed) return null;
  const dmy = /^(\d{2})[./](\d{2})[./](\d{4})$/.exec(trimmed);
  if (dmy) {
    return `${dmy[3]}-${dmy[2]}-${dmy[1]}`;
  }
  return trimmed;
}

export function leadDetailDateOfBirth(detail: LeadDetail) {
  return detail.date_of_birth ?? normalizeDisplayDate(rawLeadPayloadText(detail, "dateOfBirth"));
}

export function joinLeadFullNameParts(
  detail: Pick<LeadDetail, "first_name" | "middle_name" | "last_name" | "suffix">,
) {
  return [detail.first_name, detail.middle_name, detail.last_name, detail.suffix]
    .filter(Boolean)
    .join(" ");
}

export type LeadsListState = {
  version: number;
  leads: LeadListItem[];
  loading: boolean;
  error: string;
  stats: LeadsStats | null;
};

export type LeadsDetailState = {
  detailOpen: boolean;
  selectedLeadId: string;
  detail: LeadDetail | null;
  detailLoading: boolean;
  detailError: string;
};

export type LeadsListPatch =
  | Partial<LeadsListState>
  | ((current: LeadsListState) => Partial<LeadsListState>);

export type LeadsDetailPatch =
  | Partial<LeadsDetailState>
  | ((current: LeadsDetailState) => Partial<LeadsDetailState>);

export type FailedLeadForm = FailedLeadResolutionForm & { reasonText: string };

export type LoadedFailedLeadFields = { reason: string; reasonText: string; note: string };

export function blankFailedLeadForm(): FailedLeadForm {
  return { ...blankFailedLeadResolutionForm(), reasonText: "" };
}

export type LeadsUiState = {
  successMessage: string;
  pendingConvertLead: LeadListItem | null;
  createOpen: boolean;
  createBusy: boolean;
  createError: string;
  createForm: LeadForm;
  paneTab: LeadPaneTab;
  gateForm: LeadGateForm | null;
  gateBusy: boolean;
  failedLeadForm: FailedLeadForm;
  failedLeadBusy: boolean;
  actionBusy: string | null;
};

export type LeadsUiPatch =
  | Partial<LeadsUiState>
  | ((current: LeadsUiState) => Partial<LeadsUiState>);

export function createInitialLeadsListState(): LeadsListState {
  return {
    version: 0,
    leads: [],
    loading: true,
    error: "",
    stats: null,
  };
}

export function createInitialLeadsDetailState(): LeadsDetailState {
  return {
    detailOpen: false,
    selectedLeadId: "",
    detail: null,
    detailLoading: false,
    detailError: "",
  };
}

export function createInitialLeadsUiState(): LeadsUiState {
  return {
    successMessage: "",
    pendingConvertLead: null,
    createOpen: false,
    createBusy: false,
    createError: "",
    createForm: blankLeadForm(),
    paneTab: "overview",
    gateForm: null,
    gateBusy: false,
    failedLeadForm: blankFailedLeadForm(),
    failedLeadBusy: false,
    actionBusy: null,
  };
}

export function leadsListReducer(
  state: LeadsListState,
  patch: LeadsListPatch,
): LeadsListState {
  return {
    ...state,
    ...(typeof patch === "function" ? patch(state) : patch),
  };
}

export function leadsDetailReducer(
  state: LeadsDetailState,
  patch: LeadsDetailPatch,
): LeadsDetailState {
  return {
    ...state,
    ...(typeof patch === "function" ? patch(state) : patch),
  };
}

export function leadsUiReducer(
  state: LeadsUiState,
  patch: LeadsUiPatch,
): LeadsUiState {
  return {
    ...state,
    ...(typeof patch === "function" ? patch(state) : patch),
  };
}

export function resolveLeadsStateAction<T>(current: T, nextValue: LeadsStateUpdater<T>): T {
  return typeof nextValue === "function"
    ? (nextValue as (previous: T) => T)(current)
    : nextValue;
}

export function createLeadsUiFieldPatch<K extends keyof LeadsUiState>(
  field: K,
  value: LeadsStateUpdater<LeadsUiState[K]>,
): LeadsUiPatch {
  return (current) => ({
    [field]: resolveLeadsStateAction(current[field], value),
  }) as Partial<LeadsUiState>;
}

export function hasActiveLeadQuickFilter(
  filters: LeadFilters,
  listPeriod: LeadListPeriod | null,
) {
  return (
    listPeriod !== null ||
    filters.search.trim() !== "" ||
    filters.status !== "" ||
    filters.leadType !== "" ||
    filters.includeArchived !== "false"
  );
}

export type LeadColumnGroupLabels = {
  identity: string;
  qualification: string;
  contact: string;
  origin: string;
  lifecycle: string;
};

export function createLeadColumnGroupLabels(t: Translations): LeadColumnGroupLabels {
  return {
    identity: t.lead_column_group_identity,
    qualification: t.lead_column_group_qualification,
    contact: t.lead_column_group_contact,
    origin: t.lead_column_group_origin,
    lifecycle: t.lead_column_group_lifecycle,
  };
}

export type LeadWorkflowSummary = {
  completedCount: number;
  totalCount: number;
  readyQualificationChecks: number;
  qualificationChecksTotal: number;
  leadQualified: boolean;
  leadConverted: boolean;
  failedResolved: boolean;
};

export function computeLeadWorkflowSummary(
  detail: LeadDetail | null,
  detailIsConsoleLead: boolean,
): LeadWorkflowSummary | null {
  if (!detail || !detailIsConsoleLead) return null;
  const qualificationChecks = detail.readiness.checks.filter(
    (check) => check.blocking_for === "qualification",
  );
  const readyQualificationChecks = qualificationChecks.filter(
    (check) => check.passed,
  ).length;
  const leadQualified =
    detail.qualification_status === "qualified" ||
    detail.qualification_status === "converted";
  const leadConverted =
    Boolean(detail.converted_patient_id) ||
    detail.qualification_status === "converted";
  const failedResolved = detail.failed_outcome.status !== "none";
  const completedCount = [
    detail.readiness.qualification_ready,
    leadQualified,
    leadConverted,
  ].filter(Boolean).length;

  return {
    completedCount,
    totalCount: 3,
    readyQualificationChecks,
    qualificationChecksTotal: qualificationChecks.length,
    leadQualified,
    leadConverted,
    failedResolved,
  };
}

export type LeadDetailDerivedState = {
  detailLeadType: ReturnType<typeof leadTypeFromLead>;
  detailMedicalHidden: boolean;
  detailIsConsoleLead: boolean;
  detailIsIntakeLead: boolean;
  detailCanPromoteToConsole: boolean;
  detailWizardIncomplete: boolean;
  leadWorkflow: LeadWorkflowSummary | null;
  detailConvertDisabledReason: string | undefined;
  detailOutOfWork: boolean;
  detailIsConverted: boolean;
  detailCanOpenWizard: boolean;
  detailCanReopen: boolean;
  detailCanConvertNow: boolean;
  gateEditable: boolean;
  detailIsMinor: boolean;
  detailSanctionsConfirmed: boolean;
};

export function computeLeadDetailDerivedState({
  detail,
  permissions,
  conversionGate,
  t,
  now,
}: {
  detail: LeadDetail | null;
  permissions: LeadPermissions;
  conversionGate: LeadConversionGate | null;
  t: Translations;
  now: Date;
}): LeadDetailDerivedState {
  const detailLeadType = detail ? leadTypeFromLead(detail) : "console";
  const detailMedicalHidden = detail?.medical_fields_hidden === true;
  const detailIsConsoleLead = detailLeadType === "console";
  const detailIsIntakeLead = Boolean(detail) && !detailIsConsoleLead;
  const detailCanPromoteToConsole =
    Boolean(detail) &&
    detailIsIntakeLead &&
    detail?.failed_outcome.status !== "delete_anonymized" &&
    !detail?.converted_patient_id;
  const detailWizardIncomplete =
    Boolean(detail) &&
    (!detail?.converted_patient_id || detail.wizard_state?.["phase"] !== "completed");

  const leadWorkflow = computeLeadWorkflowSummary(detail, detailIsConsoleLead);
  const detailConvertDisabledReason =
    detail && detail.failed_outcome.status !== "none"
      ? t.lead_workflow_locked
      : conversionGate && !conversionGate.canConvert
        ? conversionGate.disabledReason ?? t.lead_workflow_complete_required_fields
        : undefined;

  const detailOutOfWork =
    Boolean(detail) &&
    (detail?.failed_outcome.status !== "none" ||
      detail?.qualification_status === "archived" ||
      detail?.qualification_status === "deleted");
  const detailIsConverted =
    Boolean(detail?.converted_patient_id) || detail?.qualification_status === "converted";
  const detailCanOpenWizard =
    Boolean(detail) && permissions.canConvert && detailWizardIncomplete && !detailOutOfWork;
  const detailCanReopen =
    Boolean(detail) &&
    permissions.canEdit &&
    permissions.canConvert &&
    !detailIsConverted &&
    detail?.failed_outcome.status !== "delete_anonymized" &&
    ["not_qualified", "archived"].includes(detail?.qualification_status ?? "");
  const detailCanConvertNow =
    Boolean(detail) &&
    detailIsConsoleLead &&
    permissions.canConvert &&
    !detailIsConverted &&
    !detailOutOfWork &&
    Boolean(conversionGate?.canConvert);
  const gateEditable = permissions.canEdit && !detailOutOfWork && !detailIsConverted;
  const detailIsMinor =
    Boolean(detail?.date_of_birth) && isMinor(detail?.date_of_birth ?? "", now);
  const detailSanctionsConfirmed = Boolean(
    detail?.readiness.checks.some((check) => check.key === "sanctions_clear" && !check.passed),
  );

  return {
    detailLeadType,
    detailMedicalHidden,
    detailIsConsoleLead,
    detailIsIntakeLead,
    detailCanPromoteToConsole,
    detailWizardIncomplete,
    leadWorkflow,
    detailConvertDisabledReason,
    detailOutOfWork,
    detailIsConverted,
    detailCanOpenWizard,
    detailCanReopen,
    detailCanConvertNow,
    gateEditable,
    detailIsMinor,
    detailSanctionsConfirmed,
  };
}

export function buildCreateLeadPayload(createForm: LeadForm): CreateLeadBody {
  return {
    first_name: createForm.firstName.trim(),
    last_name: createForm.lastName.trim(),
    email: nonempty(createForm.email),
    phone: nonempty(createForm.phone),
    source: nonempty(createForm.source),
    country: nonempty(createForm.country),
    internal_note: nonempty(createForm.notes),
  };
}

export function buildLeadGateUpdatePayload(gateForm: LeadGateForm, detail: LeadDetail) {
  return {
    email: nonempty(gateForm.email),
    phone: nonempty(gateForm.phone),
    country: nonempty(gateForm.country),
    primary_language: nonempty(gateForm.primaryLanguage),
    date_of_birth: nonempty(gateForm.dateOfBirth),
    legal_sex: nonempty(gateForm.legalSex),
    compliance_status: nonempty(gateForm.complianceStatus),
    consent_healthcare: gateForm.consentHealthcare,
    consent_privacy_practices: gateForm.consentPrivacyPractices,
    ...(gateForm.internalNote.trim() !== (detail.services_internal_note ?? "").trim()
      ? { services_internal_note: gateForm.internalNote.trim() }
      : {}),
  };
}

export function toLeadFailureReasonDraft(failedLeadForm: FailedLeadForm): LeadFailureReasonDraft {
  return {
    choice: failedLeadForm.reason as LeadFailureReasonDraft["choice"],
    text: failedLeadForm.reasonText,
  };
}
