import type { SetStateAction } from "react";

import type { StatusChipTone } from "@/components/ui/status-chip";
import { appDateKeyOf, formatAppDate } from "@/lib/app-time-zone";
import {
  formatEnumLabelFromKeys,
  formatUnknownValue,
  uiText,
  type Lang,
  type TranslationKey,
  type Translations,
} from "@/lib/i18n";
import type { PrivacyRequestStepFacts } from "@/pages/admin/ui/privacy-request-steps";
import {
  patientLabel as composePatientLabel,
  privacySourceUiKey,
} from "@/pages/admin-compliance.helpers";

export interface RecordSummary {
  appointments?: number;
  cases?: number;
  orders?: number;
  documents?: number;
  invoices?: number;
  active_assignments?: number;
}

export interface PrivacyRequestRecord {
  id: string;
  patient_id: string;
  patient_pid: string;
  patient_name: string;
  requested_by_name: string;
  reviewed_by_name?: string | null;
  executed_by_name?: string | null;
  request_type: string;
  source: string;
  created_via?: string | null;
  status: string;
  reason?: string | null;
  due_at: string | null;
  retention_until: string | null;
  patient_retention_until?: string | null;
  erasure_blocked_by_retention?: boolean;
  review_note?: string | null;
  decision_reason?: string | null;
  identity_verification_required?: boolean;
  requested_at: string;
  reviewed_at: string | null;
  executed_at: string | null;
  record_summary?: RecordSummary | null;
  manual_override: boolean;
  is_overdue: boolean;
  identity_verification?: PrivacyRequestStepFacts["identity_verification"];
  deadline_extension?: PrivacyRequestStepFacts["deadline_extension"];
  subject_notification?: PrivacyRequestStepFacts["subject_notification"];
  hold_reason?: "retention" | "open_business" | "date" | null;
  patient_open_business?: boolean;
  patient_languages?: string[] | null;
}

export type PrivacyRequestType =
  | "erasure"
  | "restriction"
  | "third_party_revoke"
  | "access"
  | "rectification"
  | "portability"
  | "objection";

export type PrivacyReviewAction = "approve" | "hold" | "reject";

export type PrivacyRequestSource = "patient_request" | "admin_intake";

export type PatientOption = { id: string; label: string };

export type LoadedPatientSummary = {
  id: string;
  patient_pid?: string | null;
  patient_name?: string | null;
};

export type PrivacySheetPatient = {
  id: string;
  label: string;
};

export type PrivacyCounters = {
  requested: number;
  retentionHold: number;
  approved: number;
  overdue: number;
  open: number;
};

export const PRIVACY_REQUEST_TYPE_VALUES = [
  "erasure",
  "restriction",
  "third_party_revoke",
  "access",
  "rectification",
  "portability",
  "objection",
] as const;

export const PRIVACY_SOURCE_LABEL_KEYS = {
  patient_request: "compliance_privacy_source_patient_request",
  admin_intake: "compliance_privacy_source_admin_intake",
  legal_hold: "compliance_privacy_source_legal_hold",
  patient_portal: "compliance_privacy_source_patient_portal",
  manual: "compliance_privacy_source_manual",
  system: "compliance_privacy_source_system",
  compliance_workspace: "compliance_privacy_source_compliance_workspace",
} as const satisfies Partial<Record<string, TranslationKey>>;

export const COMPLIANCE_REALTIME_EVENTS = [
  "privacy_request.created",
  "privacy_request.reviewed",
  "privacy_request.executed",
] as const;

export function compactDt(dt: string | null | undefined): string {
  if (!dt) return "\u2014";
  return formatAppDate(dt) || dt;
}

export function dateSortKey(dt: string | null | undefined): string {
  return dt ? appDateKeyOf(dt) : "";
}

export function privacyRequestTypeLabel(requestType: string, t: Translations): string {
  switch (requestType) {
    case "erasure":
      return t.compliance_request_type_erasure;
    case "restriction":
      return t.compliance_request_type_restriction;
    case "third_party_revoke":
      return t.compliance_request_type_third_party_revoke;
    case "access":
      return t.compliance_request_type_access;
    case "rectification":
      return t.compliance_request_type_rectification;
    case "portability":
      return t.compliance_request_type_portability;
    case "objection":
      return t.compliance_request_type_objection;
    default:
      return formatUnknownValue(requestType, t);
  }
}

export function privacyStatusLabel(status: string, t: Translations): string {
  switch (status) {
    case "requested":
      return t.compliance_privacy_status_requested;
    case "retention_hold":
      return t.compliance_privacy_status_retention_hold;
    case "approved":
      return t.compliance_privacy_status_approved;
    case "rejected":
      return t.compliance_privacy_status_rejected;
    case "completed":
      return t.compliance_privacy_status_completed;
    default:
      return formatUnknownValue(status, t);
  }
}

export function privacyRecordStatusLabel(
  record: Pick<PrivacyRequestRecord, "status" | "hold_reason">,
  t: Translations,
  lang: Lang,
): string {
  if (record.status === "retention_hold" && record.hold_reason === "open_business") {
    return uiText("privacy_status_open_business_hold", lang);
  }
  return privacyStatusLabel(record.status, t);
}

export function privacySourceLabel(
  source: string,
  t: Translations,
  lang: Lang,
  createdVia?: string | null,
): string {
  const uiKey = privacySourceUiKey(source, createdVia);
  return uiKey ? uiText(uiKey, lang) : formatEnumLabelFromKeys(source, PRIVACY_SOURCE_LABEL_KEYS, t);
}

export function privacyStatusTone(status: string): StatusChipTone {
  switch (status) {
    case "requested":
      return "warning";
    case "retention_hold":
      return "warning";
    case "approved":
      return "info";
    case "rejected":
      return "neutral";
    case "completed":
      return "success";
    default:
      return "neutral";
  }
}

export function patientLabel(patientPid?: string | null, patientName?: string | null): string {
  return composePatientLabel(patientPid, patientName) || "\u2014";
}

export function recordSummaryLabel(
  summary: RecordSummary | null | undefined,
  t: Translations,
): string {
  if (!summary) {
    return "\u2014";
  }

  return [
    `${t.admin_system_record_count_appointments}: ${summary.appointments ?? 0}`,
    `${t.admin_system_record_count_cases}: ${summary.cases ?? 0}`,
    `${t.admin_system_record_count_orders}: ${summary.orders ?? 0}`,
    `${t.admin_system_record_count_documents}: ${summary.documents ?? 0}`,
    `${t.admin_system_record_count_invoices}: ${summary.invoices ?? 0}`,
  ].join(" - ");
}

export function privacyNotesLabel(record: PrivacyRequestRecord, lang: Lang): string {
  const decisionReason = record.decision_reason?.trim();
  const parts = [
    record.reason?.trim(),
    decisionReason
      ? `${uiText("privacy_decision_reason_label", lang)}: ${decisionReason}`
      : undefined,
    record.review_note?.trim(),
  ].filter(Boolean);
  return parts.length > 0 ? parts.join(" / ") : "\u2014";
}

export function canExecutePrivacyRequest(
  role: string | null | undefined,
  requestType: string,
): boolean {
  if (role === "ceo" || role === "it_admin") {
    return true;
  }

  return (
    role === "patient_manager" &&
    requestType !== "erasure" &&
    requestType !== "restriction"
  );
}

export function computePrivacyCounters(privacyQueue: PrivacyRequestRecord[]): PrivacyCounters {
  const requested = privacyQueue.filter((record) => record.status === "requested").length;
  const retentionHold = privacyQueue.filter((record) => record.status === "retention_hold").length;
  const approved = privacyQueue.filter((record) => record.status === "approved").length;
  const overdue = privacyQueue.filter(
    (record) =>
      record.is_overdue &&
      (record.status === "requested" || record.status === "approved"),
  ).length;

  return {
    requested,
    retentionHold,
    approved,
    overdue,
    open: requested + retentionHold + approved,
  };
}

export function buildReviewSheetImpactSummary(
  record: PrivacyRequestRecord,
  t: Translations,
  lang: Lang,
): string[] {
  return [
    `${t.compliance_col_due}: ${compactDt(record.due_at)}`,
    `${t.compliance_col_retention_until}: ${compactDt(
      record.patient_retention_until ?? record.retention_until,
    )}`,
    `${uiText("privacy_source_label", lang)}: ${privacySourceLabel(
      record.source,
      t,
      lang,
      record.created_via,
    )}`,
    `${t.compliance_col_linked_records}: ${recordSummaryLabel(record.record_summary, t)}`,
    `${t.compliance_col_notes}: ${privacyNotesLabel(record, lang)}`,
  ];
}

export type AdminComplianceState = {
  privacyQueue: PrivacyRequestRecord[];
  privacyQueueLoading: boolean;
  patientInput: string;
  activePatientId: string;
  patientPrivacyRequests: PrivacyRequestRecord[];
  patientLoading: boolean;
  patientError: string;
  privacyRequestType: PrivacyRequestType | "";
  privacyRequestSource: PrivacyRequestSource | "";
  privacyReason: string;
  privacyCreateBusy: boolean;
  privacyActionBusy: string | null;
  privacySheetOpen: boolean;
  reviewSheetRecord: PrivacyRequestRecord | null;
  exportResult: string | null;
  actionError: string;
};

export type AdminCompliancePatch =
  | Partial<AdminComplianceState>
  | ((current: AdminComplianceState) => Partial<AdminComplianceState>);

export function adminComplianceReducer(
  current: AdminComplianceState,
  patch: AdminCompliancePatch,
): AdminComplianceState {
  return {
    ...current,
    ...(typeof patch === "function" ? patch(current) : patch),
  };
}

function resolveAdminComplianceStateAction<T>(action: SetStateAction<T>, current: T): T {
  return typeof action === "function" ? (action as (value: T) => T)(current) : action;
}

export function createAdminComplianceFieldPatch<K extends keyof AdminComplianceState>(
  field: K,
  nextValue: SetStateAction<AdminComplianceState[K]>,
): AdminCompliancePatch {
  return (current) =>
    ({
      [field]: resolveAdminComplianceStateAction(nextValue, current[field]),
    }) as Partial<AdminComplianceState>;
}

export function createInitialAdminComplianceState(patientParam: string): AdminComplianceState {
  return {
    privacyQueue: [],
    privacyQueueLoading: true,
    patientInput: patientParam,
    activePatientId: patientParam,
    patientPrivacyRequests: [],
    patientLoading: false,
    patientError: "",
    privacyRequestType: "",
    privacyRequestSource: "",
    privacyReason: "",
    privacyCreateBusy: false,
    privacyActionBusy: null,
    privacySheetOpen: false,
    reviewSheetRecord: null,
    exportResult: null,
    actionError: "",
  };
}
