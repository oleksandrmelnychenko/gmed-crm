import {
  lazy,
  Suspense,
  useDeferredValue,
  useCallback,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
  type FormEvent,
  type SetStateAction,
} from "react";
import {
  buildPatientFrameworkContractUploadFormData,
  type DocumentUploadFormState,
} from "./model/sheet-forms";
import { useParams, useSearchParams } from "react-router-dom";
import {
  ArrowLeft,
  LoaderCircle,
} from "lucide-react";

import { Button } from "@/components/ui/button";
import {
  inputClass as formInputClassName,
  textareaClass as formTextareaClassName,
} from "@/components/ui-shell";
import { toast } from "@/components/ui/toast";
import {
  localizeWorkflowGroupLabel,
} from "@/lib/workflow-labels";
import { apiFetch, clearApiCache, downloadBlob } from "@/lib/api";
import {
  addDaysToDateKey,
  appDateKey,
  appDateKeyOf,
  berlinLocalInputToIso,
  formatAppDate,
  formatAppDateTime,
  isoToBerlinLocalInput,
} from "@/lib/app-time-zone";
import { useAuth } from "@/lib/auth";
import { formatMoneyAmount } from "@/lib/money";
import { hasCapability } from "@/lib/permissions";
import { newRequestForPersonHref } from "@/pages/leads/model/lead-source-person";
import { ReadOnlyScope } from "@/components/read-only-scope";
import {
  formatEnumLabel,
  getLang,
  t as translateCatalog,
  useLang,
  useLanguageBound,
} from "@/lib/i18n";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { cn } from "@/lib/utils";
import {
  contractActionErrorMessage,
  validateContractStatusForm,
  validateCreateContractForm,
  type ContractFormValidationMessages,
} from "@/pages/contracts/model/contracts-model";
import {
  invoiceConfirmationField,
  localizeInvoiceError,
} from "@/pages/invoices/model/invoice-errors";
import {
  canPickInvoiceStatus,
  isInvoiceReleased,
  statusChangeReasonKind,
} from "@/pages/invoices/model/invoice-model";
import { patientInvoiceStatusReasonTooShort } from "./ui/sheets/patient-financial-dialogs";

import {
  canImportPatientClinicalDocuments,
  canManagePatientProfile,
  canLoadPatientAssignableStaff,
  mergePatientAssignStaffFallback,
  patientAssignStaffFallbackPaths,
  canOpenPatientDocumentsWorkspace,
  canPrintPatientLabel as canPrintPatientLabelFor,
  canViewPatientAppointmentsSurface,
  canViewPatientAssignmentsSurface,
  canViewPatientCareHistorySurface,
  canViewPatientClinicalProfile,
  canViewPatientContractsSurface,
  canViewPatientDocumentsSurface,
  canViewPatientInvoicesSurface,
  canViewPatientFinanceSurface,
  canViewPatientOperationalSurface,
  DEFAULT_PATIENT_LABEL_FORMAT_ID,
  normalizePatientDetailTab,
  type PatientLabelFormatId,
  type PatientTimelineItem,
  type PatientTimelineRangeFilter,
  isPatientDetailTabReadOnly,
  patientRelationTypeLabel,
} from "./model/detail-model";
import {
  patientInitials,
  patientPermissions,
  type PatientAssignment,
  type PatientDetail,
  type StaffOption,
} from "./model/list-model";
import { patientWorkspaceNavigation } from "./model/patient-navigation";
import type { ProfileEditorFocus } from "./model/profile-validation";
import {
  canImportSignedContractScan,
  createSignedContractScanSaver,
  isAcceptedSignedContractScan,
  isSignedAtInFuture,
  notLaterThanNow,
  SignedContractScanUploadError,
  signedContractScanContentMatches,
  signedContractScanRefusalText,
} from "./model/signed-contract-scan";
import { usePatientDetailCoreData } from "./data/use-patient-detail-core-data";
import { ProcessingRestrictionBanner } from "./ui/shared/processing-restriction-banner";
import {
  completePatientWorkflowChecklistItem,
  createFrameworkContract,
  createInvoiceDunningEvent,
  createPatientWorkflowChecklistItem,
  deletePatientRelation,
  linkPatientRelation,
  exportPatientComplianceArchive,
  fetchPatientLabelPdf,
  markPatientDocumentSigned,
  revokePatientAssignment,
  updateFrameworkContractStatus,
  updateInvoiceStatus,
  uploadPatientDocument,
} from "./data/patient-detail-mutations";
import {
  assignPatient,
  togglePatientActivation,
} from "./data/patient-mutations";
import type {
  ContractItem,
  DunningEvent,
  InvoiceItem,
  RelationItem,
  WorkflowChecklistItem,
} from "./model/detail-tab-types";
import { usePatientDetailTabData } from "./data/use-patient-detail-tab-data";
import { usePatientInvoiceDunningEvents } from "./data/use-patient-invoice-dunning-events";
import { PatientDetailWorkspaceContent } from "./ui/workspace/patient-detail-workspace-content";
import {
  normalizePatientLegalStatus,
  useLegalStatusLabels,
} from "./model/legal-status";

const loadPatientDetailOverlayLayers = () => import("./ui/workspace/patient-detail-overlay-layers");

const LazyPatientDetailOverlayLayers = lazy(async () => {
  const mod = await loadPatientDetailOverlayLayers();
  return { default: mod.PatientDetailOverlayLayers };
});

function preloadPatientDetailOverlayLayers() {
  void loadPatientDetailOverlayLayers();
}

type PatientVitalFormState = {
  measuredAt: string;
  bpSystolic: string;
  bpDiastolic: string;
  heartRate: string;
  weightKg: string;
  heightCm: string;
  bmi: string;
  notes: string;
};

type PatientCardEntryFormState = {
  entryDate: string;
  category: string;
  source: string;
  content: string;
};

type PatientMedicalOrderFormState = {
  orderDate: string;
  orderType: string;
  title: string;
  instructions: string;
  dueDate: string;
  source: string;
};

type PatientRiskScoreFormState = {
  computedAt: string;
  scoreType: string;
  scoreValue: string;
  scaleMax: string;
  interpretation: string;
  source: string;
  inputsJson: string;
};

const PATIENT_CARD_ENTRY_CATEGORY_OPTIONS = [
  { value: "medical_update" },
  { value: "patient_report" },
  { value: "provider_report" },
  { value: "treatment_note" },
  { value: "followup_note" },
  { value: "warning" },
  { value: "other" },
] as const;

const PATIENT_MEDICAL_ORDER_TYPE_OPTIONS = [
  { value: "physiotherapy" },
  { value: "diet" },
  { value: "lab_recheck" },
  { value: "imaging" },
  { value: "medication_followup" },
  { value: "procedure" },
  { value: "other" },
] as const;

const PATIENT_RISK_SCORE_TYPE_OPTIONS = [
  { value: "cha2ds2_vasc" },
  { value: "has_bled" },
  { value: "framingham" },
  { value: "fall_risk" },
  { value: "frailty" },
  { value: "nutrition_risk" },
  { value: "other" },
] as const;

type ContractStatus = "draft" | "sent" | "signed" | "expired" | "terminated";

type ContractFormState = {
  status: ContractStatus;
  validFrom: string;
  signedAt: string;
};

type InvoiceStatus = "draft" | "sent" | "partially_paid" | "paid" | "overdue" | "cancelled";

type InvoiceStatusFormState = {
  status: InvoiceStatus;
  dueDate: string;
  paidAmount: string;
  notes: string;
};

type DunningLevel = "first" | "second" | "collections";

type WorkflowChecklistFormState = {
  itemText: string;
  ownerUserId: string;
  priority: string;
  dueDate: string;
};

function uniqueSortedNonEmpty(values: Iterable<string | null | undefined>) {
  const uniqueValues = new Set<string>();
  for (const value of values) {
    const normalized = (value ?? "").trim();
    if (normalized) {
      uniqueValues.add(normalized);
    }
  }
  return [...uniqueValues].toSorted((left, right) => left.localeCompare(right));
}

function patientName(p: PatientDetail) {
  const t = p.title ? `${p.title} ` : "";
  const n = [p.first_name, p.last_name].filter(Boolean).join(" ").trim();
  return `${t}${n || p.patient_id}`.trim();
}

function fmtDate(v?: string | null, fb = "") {
  if (!v) return fb;
  return formatAppDate(v) || v;
}

function fmtDateTime(v?: string | null, fb = "") {
  if (!v) return fb;
  return formatAppDateTime(v) || v;
}

function appointmentCarePathKindLabel(value?: string | null) {
  if (value === "preventive") return patientDetailText("patients_detail_preventive");
  if (value === "control") return patientDetailText("patients_detail_control");
  if (value === "followup") return patientDetailText("patients_detail_follow_up");
  return patientDetailText("patients_detail_regular");
}

function fieldVal(v: string | string[] | null | undefined, fb: string) {
  if (Array.isArray(v)) return v.length ? v.join(", ") : fb;
  return v && v.trim() ? v : fb;
}

function fmtMoney(v?: string | null, currency = "EUR") {
  if (!v) return patientDetailText("patients_detail_not_set");
  const numeric = Number(v);
  if (Number.isNaN(numeric)) return `${v} ${currency}`;
  try {
    return formatMoneyAmount(numeric, currency || "EUR");
  } catch {
    return `${v} ${currency}`;
  }
}

function patientDetailText(key: string) {
  return translateCatalog(getLang()).uiText[key] ?? key;
}

function patientDetailUnknownEnumLabel(value: string | null | undefined) {
  return formatEnumLabel(value, {}, translateCatalog(getLang()));
}

function toOptional(value: string) {
  const trimmed = value.trim();
  return trimmed ? trimmed : null;
}


function parseOptionalNumberInput(value: string) {
  const trimmed = value.trim();
  if (!trimmed) return undefined;
  const parsed = Number(trimmed.replace(",", "."));
  if (!Number.isFinite(parsed)) {
    throw new Error(
      patientDetailText("patients_detail_enter_a_valid_number"),
    );
  }
  return parsed;
}

function parseOptionalIntegerInput(value: string) {
  const parsed = parseOptionalNumberInput(value);
  if (parsed == null) return undefined;
  if (!Number.isInteger(parsed)) {
    throw new Error(
      patientDetailText("patients_detail_enter_a_whole_number"),
    );
  }
  return parsed;
}

function computeVitalBmi(weightKg: string, heightCm: string) {
  try {
    const weight = parseOptionalNumberInput(weightKg);
    const height = parseOptionalNumberInput(heightCm);
    if (weight == null || height == null || height <= 0) return null;
    const heightM = height / 100;
    return Math.round((weight / (heightM * heightM)) * 10) / 10;
  } catch {
    return null;
  }
}

function genderLbl(v: string | null | undefined, tr: Record<string, string>) {
  switch (v) { case "male": return tr.gender_male; case "female": return tr.gender_female; case "diverse": return tr.gender_diverse; default: return tr.common_not_set; }
}

function insuranceLbl(v: string | null | undefined, tr: Record<string, string>) {
  switch (v) { case "private": return tr.insurance_private; case "public": return tr.insurance_public; case "self_pay": return tr.insurance_self_pay; case "foreign": return tr.insurance_foreign; default: return tr.common_not_set; }
}

function roleLbl(v: string | null | undefined, tr: Record<string, string>) {
  if (!v) return tr.common_unknown;
  return tr[`role_${v}`] ?? tr.common_unknown_value ?? tr.common_unknown;
}

function relationTypeLabel(value: string) {
  switch (value) {
    case "spouse":
      return patientDetailText("patients_detail_spouse");
    case "parent":
      return patientDetailText("patients_detail_parent");
    case "child":
      return patientDetailText("patients_detail_child");
    case "sibling":
      return patientDetailText("patients_detail_sibling");
    case "relative":
      return patientDetailText("patients_detail_relative");
    case "guardian":
      return patientDetailText("patients_detail_guardian");
    case "caregiver":
      return patientDetailText("patients_detail_caregiver");
    case "friend":
      return patientDetailText("patients_detail_friend");
    case "other":
      return patientDetailText("patients_detail_other");
    default:
      // mother/father (stored since 2026-10-17) and any later type: the label
      // table of the relation editor and the profile.
      return patientRelationTypeLabel(value);
  }
}

function orderPhaseLabel(value: string) {
  switch (value) {
    case "discovery":
      return patientDetailText("patients_detail_discovery");
    case "intake":
      return patientDetailText("patients_detail_intake");
    case "execution":
      return patientDetailText("patients_detail_execution");
    case "closure":
      return patientDetailText("patients_detail_closure");
    case "followup":
      return patientDetailText("patients_detail_follow_up_2");
    default:
      return patientDetailUnknownEnumLabel(value);
  }
}

function appointmentTypeLabel(value: string) {
  switch (value) {
    case "medical":
      return translateCatalog(getLang()).apt_type_medical;
    case "non_medical":
      return translateCatalog(getLang()).apt_type_non_medical;
    case "consultation":
      return patientDetailText("patients_detail_consultation");
    case "followup":
      return patientDetailText("patients_detail_follow_up_3");
    case "diagnostics":
      return patientDetailText("patients_detail_diagnostics");
    case "procedure":
      return patientDetailText("patients_detail_procedure");
    default:
      return patientDetailUnknownEnumLabel(value);
  }
}

function invoiceTypeLabel(value: string) {
  switch (value) {
    case "advance":
      return patientDetailText("patients_detail_advance");
    case "interim":
      return patientDetailText("patients_detail_interim");
    case "final":
      return patientDetailText("patients_detail_final");
    default:
      return patientDetailUnknownEnumLabel(value);
  }
}

function canAssignTarget(managerRole: string | undefined, targetRole: string) {
  switch (managerRole) {
    case "ceo":
    case "it_admin":
      return [
        "patient_manager",
        "teamlead_interpreter",
        "interpreter",
        "concierge",
      ].includes(targetRole);
    case "patient_manager": return ["teamlead_interpreter", "interpreter", "concierge"].includes(targetRole);
    case "teamlead_interpreter": return targetRole === "interpreter";
    default: return false;
  }
}

const spaciousTextareaClassName = cn(
  formTextareaClassName,
  "min-h-[104px]",
);

// Terminated/expired are never set by hand: termination has its own action.
const CONTRACT_STATUS_OPTIONS: ContractStatus[] = ["draft", "sent", "signed"];
const INVOICE_STATUS_OPTIONS: InvoiceStatus[] = [
  "draft",
  "sent",
  "partially_paid",
  "paid",
  "overdue",
  "cancelled",
];
function blankContractForm(): ContractFormState {
  return {
    status: "draft",
    validFrom: appDateKey(),
    signedAt: "",
  };
}

function contractToForm(contract: ContractItem): ContractFormState {
  return {
    status: (contract.status as ContractStatus) ?? "draft",
    validFrom: contract.valid_from ?? "",
    signedAt: isoToBerlinLocalInput(contract.signed_at),
  };
}

function invoiceToStatusForm(invoice: InvoiceItem): InvoiceStatusFormState {
  return {
    status: (invoice.status as InvoiceStatus) ?? "draft",
    dueDate: invoice.due_date ?? "",
    paidAmount: invoice.paid_amount ?? "",
    notes: invoice.notes ?? "",
  };
}

function blankWorkflowChecklistForm(): WorkflowChecklistFormState {
  return {
    itemText: "",
    ownerUserId: "",
    priority: "normal",
    dueDate: "",
  };
}

function blankPatientVitalForm(): PatientVitalFormState {
  return {
    measuredAt: isoToBerlinLocalInput(new Date()),
    bpSystolic: "",
    bpDiastolic: "",
    heartRate: "",
    weightKg: "",
    heightCm: "",
    bmi: "",
    notes: "",
  };
}

function blankPatientCardEntryForm(): PatientCardEntryFormState {
  return {
    entryDate: isoToBerlinLocalInput(new Date()),
    category: PATIENT_CARD_ENTRY_CATEGORY_OPTIONS[0].value,
    source: "",
    content: "",
  };
}

function blankPatientMedicalOrderForm(): PatientMedicalOrderFormState {
  return {
    orderDate: isoToBerlinLocalInput(new Date()),
    orderType: PATIENT_MEDICAL_ORDER_TYPE_OPTIONS[0].value,
    title: "",
    instructions: "",
    dueDate: "",
    source: "",
  };
}

function blankPatientRiskScoreForm(): PatientRiskScoreFormState {
  return {
    computedAt: isoToBerlinLocalInput(new Date()),
    scoreType: PATIENT_RISK_SCORE_TYPE_OPTIONS[0].value,
    scoreValue: "",
    scaleMax: "",
    interpretation: "",
    source: "",
    inputsJson: "",
  };
}

function workflowChecklistLabel(key: string) {
  switch (key) {
    case "patient_intake":
      return patientDetailText("patients_detail_patient_intake");
    case "patient_custom":
      return patientDetailText("patients_detail_custom");
    default:
      return patientDetailUnknownEnumLabel(key);
  }
}

function patientDetailStatusLabel(status: string) {
  switch (status) {
    case "not_started":
      return patientDetailText("patients_detail_not_started");
    case "pending":
      return patientDetailText("patients_detail_pending");
    case "open":
      return patientDetailText("patients_detail_open");
    case "in_progress":
      return patientDetailText("patients_detail_in_progress");
    case "on_hold":
      return patientDetailText("patients_detail_on_hold");
    case "review":
      return patientDetailText("patients_detail_review");
    case "closed":
      return patientDetailText("patients_detail_closed");
    case "active":
      return patientDetailText("patients_detail_active");
    case "paused":
      return patientDetailText("patients_detail_paused");
    case "completed":
      return patientDetailText("patients_detail_completed");
    case "draft":
      return patientDetailText("patients_detail_draft");
    case "sent":
      return patientDetailText("patients_detail_sent");
    case "signed":
      return patientDetailText("patients_detail_signed");
    case "overdue":
      return patientDetailText("patients_detail_overdue");
    case "partially_paid":
      return patientDetailText("patients_detail_partially_paid");
    case "paid":
      return patientDetailText("patients_detail_paid");
    case "expired":
      return patientDetailText("patients_detail_expired");
    case "terminated":
      return patientDetailText("patients_detail_terminated");
    case "cancelled":
      return patientDetailText("patients_detail_cancelled");
    case "credited":
      return patientDetailText("patients_detail_credited");
    case "advance_covered":
      return translateCatalog(getLang()).revenue_invoice_status_advance_covered;
    case "advance_set_off":
      return translateCatalog(getLang()).revenue_invoice_status_advance_set_off;
    case "planned":
      return patientDetailText("patients_detail_planned");
    case "confirmed":
      return patientDetailText("patients_detail_confirmed");
    case "submitted":
      return patientDetailText("patients_detail_submitted");
    case "archived":
      return patientDetailText("patients_detail_archived");
    // Consent and privacy-request rows of the timeline.
    case "granted":
      return patientDetailText("patients_detail_granted");
    case "revoked":
      return patientDetailText("patients_detail_revoked");
    case "rejected":
      return patientDetailText("patients_detail_rejected");
    default:
      return patientDetailUnknownEnumLabel(status);
  }
}

function priorityLabel(priority: string) {
  switch (priority) {
    case "low":
      return patientDetailText("patients_detail_low");
    case "normal":
      return patientDetailText("patients_detail_normal");
    case "high":
      return patientDetailText("patients_detail_high");
    case "urgent":
      return patientDetailText("patients_detail_urgent");
    default:
      return patientDetailUnknownEnumLabel(priority);
  }
}

function timelineRangeOptions(): Array<{ value: PatientTimelineRangeFilter; label: string }> {
  return [
    { value: "all", label: patientDetailText("patients_timeline_range_all") },
    { value: "30d", label: patientDetailText("patients_timeline_range_30d") },
    { value: "90d", label: patientDetailText("patients_timeline_range_90d") },
    { value: "180d", label: patientDetailText("patients_timeline_range_180d") },
    { value: "365d", label: patientDetailText("patients_timeline_range_365d") },
  ];
}

function normalizeTimelineRangeFilterValue(
  value: string | null | undefined,
): PatientTimelineRangeFilter {
  switch (value) {
    case "30d":
    case "90d":
    case "180d":
    case "365d":
      return value;
    default:
      return "all";
  }
}

function normalizeTimelineQueryValue(value: string | null | undefined) {
  const normalized = (value ?? "").trim();
  return normalized || "all";
}

function normalizeTimelineSearchValue(value: string | null | undefined) {
  return (value ?? "").trim();
}

function normalizeTimelineOffsetValue(value: string | null | undefined) {
  const numeric = Number(value);
  if (!Number.isFinite(numeric) || numeric <= 0) return 0;
  return Math.floor(numeric);
}

function moneyValueNumber(value?: string | null) {
  const numeric = Number(value);
  return Number.isFinite(numeric) ? numeric : 0;
}

function priorityBadgeClass(priority: string) {
  switch (priority) {
    case "urgent":
      return "border-rose-200 bg-rose-50 text-rose-700";
    case "high":
      return "border-amber-200 bg-amber-50 text-amber-700";
    case "low":
      return "border-slate-200 bg-slate-50 text-slate-600";
    default:
      return "border-sky-200 bg-sky-50 text-sky-700";
  }
}

function timelineEntityDotClass(entityType: string) {
  switch (entityType) {
    case "case":
      return "bg-sky-500";
    case "order":
      return "bg-amber-500";
    case "appointment":
      return "bg-violet-500";
    case "document":
      return "bg-emerald-500";
    case "contract":
      return "bg-cyan-500";
    case "invoice":
      return "bg-rose-500";
    case "compliance":
      return "bg-slate-500";
    default:
      return "bg-[var(--brand)]";
  }
}

function timelineItemSurfaceClass(status: string) {
  switch (status) {
    case "open":
    case "in_progress":
    case "planned":
    case "confirmed":
      return "border-sky-200/80 bg-sky-50/40";
    case "completed":
    case "closed":
    case "paid":
    case "signed":
    case "archived":
      return "border-emerald-200/80 bg-emerald-50/35";
    case "overdue":
    case "cancelled":
    case "expired":
    case "terminated":
      return "border-rose-200/80 bg-rose-50/40";
    default:
      return "border-border/50 bg-background";
  }
}

function timelineDateGroupKey(value?: string | null) {
  return appDateKeyOf(value) || "unknown";
}

function timelineDateGroupLabel(value: string | null | undefined) {
  const key = timelineDateGroupKey(value);
  if (key === "unknown") {
    return patientDetailText("timeline_date_unknown");
  }

  const today = appDateKey();
  if (key === today) {
    return patientDetailText("timeline_date_today");
  }

  if (key === addDaysToDateKey(today, -1)) {
    return patientDetailText("timeline_date_yesterday");
  }

  return fmtDate(value, key);
}

function nextDunningLevel(events: DunningEvent[]): DunningLevel | null {
  const levels = new Set(events.map((event) => event.level));
  if (!levels.has("first")) return "first";
  if (!levels.has("second")) return "second";
  if (!levels.has("collections")) return "collections";
  return null;
}

const STATUS_COLORS: Record<string, string> = {
  open: "border-sky-200 bg-sky-50 text-sky-700",
  in_progress: "border-amber-200 bg-amber-50 text-amber-700",
  on_hold: "border-amber-200 bg-amber-50 text-amber-700",
  review: "border-violet-200 bg-violet-50 text-violet-700",
  closed: "border-emerald-200 bg-emerald-50 text-emerald-700",
  active: "border-emerald-200 bg-emerald-50 text-emerald-700",
  completed: "border-emerald-200 bg-emerald-50 text-emerald-700",
  draft: "border-slate-200 bg-slate-50 text-slate-700",
  sent: "border-sky-200 bg-sky-50 text-sky-700",
  signed: "border-emerald-200 bg-emerald-50 text-emerald-700",
  overdue: "border-rose-200 bg-rose-50 text-rose-700",
  partially_paid: "border-amber-200 bg-amber-50 text-amber-700",
  paid: "border-emerald-200 bg-emerald-50 text-emerald-700",
  expired: "border-slate-200 bg-slate-50 text-slate-600",
  terminated: "border-red-200 bg-red-50 text-red-700",
  cancelled: "border-red-200 bg-red-50 text-red-700",
  credited: "border-slate-200 bg-slate-50 text-slate-700",
  advance_covered: "border-sky-200 bg-sky-50 text-sky-700",
  advance_set_off: "border-sky-200 bg-sky-50 text-sky-700",
  planned: "border-sky-200 bg-sky-50 text-sky-700",
  confirmed: "border-sky-200 bg-sky-50 text-sky-700",
  granted: "border-emerald-200 bg-emerald-50 text-emerald-700",
  revoked: "border-rose-200 bg-rose-50 text-rose-700",
  rejected: "border-slate-200 bg-slate-50 text-slate-700",
  archived: "border-slate-200 bg-slate-50 text-slate-600",
};

const ROLE_COLORS: Record<string, string> = {
  ceo: "bg-purple-100 text-purple-700",
  ceo_assistant: "bg-purple-100 text-purple-700",
  patient_manager: "bg-blue-100 text-blue-700",
  teamlead_interpreter: "bg-cyan-100 text-cyan-700",
  interpreter: "bg-cyan-100 text-cyan-700",
  concierge: "bg-teal-100 text-teal-700",
  billing: "bg-amber-100 text-amber-700",
  sales: "bg-amber-100 text-amber-700",
  it_admin: "bg-slate-100 text-slate-700",
  patient: "bg-emerald-100 text-emerald-700",
};

const PATIENT_DETAIL_REALTIME_EVENTS = [
  "patient.updated",
  "patient.assigned",
  "patient.assignment_revoked",
  "patient.activated",
  "patient.deactivated",
  // Timed events of the coming-of-age job (owner request 2026-10-26): the
  // advance notice 30 days ahead and the end of the parents' access at 18.
  "patient.coming_of_age_soon",
  "patient.came_of_age",
  "patient.medication_evidence_review_created",
  "patient.medication_ai_analysis_requested",
  "patient.medication_ai_analysis_ready",
  "patient.medication_ai_analysis_failed",
  "patient.balance_adjustment_created",
  "patient.balance_adjustment_reversed",
  "appointment.created",
  "appointment.updated",
  "appointment.status_changed",
  "appointment_checklist.created",
  "appointment_checklist.completed",
  "appointment_request.created",
  "appointment_request.reviewed",
  "appointment_request.converted",
  "appointment_request.cancelled",
  "concierge_service.created",
  "concierge_service.updated",
  "concierge_service.cancelled",
  "concierge_service.billing_ready",
  "document.uploaded",
  "document.payment_proof_uploaded",
  "document.generated",
  "document.updated",
  "document.deleted",
  "document.portal_released",
  "document.portal_revoked",
  "document.confirmed",
  "document.translation_requested",
  "document.translation_updated",
  "invoice.created",
  "invoice.status_changed",
  "invoice.dunning_created",
  "invoice.overdue_marked",
  "privacy_request.created",
  "privacy_request.reviewed",
  "privacy_request.executed",
  "consent.granted",
  "consent.revoked",
  "reminder.created",
  "reminder.completed",
  "task.created",
  "task.status_changed",
  "feedback.submitted",
  "feedback.reviewed",
  "order.created",
  "order.phase_changed",
  "order.process_gates_updated",
  "order.debt_management_updated",
  "order.planning_preparation_updated",
  "order.execution_flow_updated",
  "order.followup_flow_updated",
  "order.external_invoice_created",
  "order.external_invoice_updated",
  "order.external_invoice_overdue",
  "order.leistung_added",
  "order.leistung_approved",
  "framework_contract.created",
  "framework_contract.deleted",
  "framework_contract.status_changed",
  "quote.created",
  "quote.status_changed",
  "case.created",
  "case.updated",
  "case.medication_expiry_confirmed",
  "case.medication_expiry_flagged",
  "workflow_checklist_item.created",
  "workflow_checklist_item.completed",
  "workflow_checklist_item.updated",
] as const;

type PatientDetailPageState = {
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
  timelineOffset: ReturnType<typeof normalizeTimelineOffsetValue>;
};

type PatientDetailPagePatch =
  | Partial<PatientDetailPageState>
  | ((current: PatientDetailPageState) => Partial<PatientDetailPageState>);

function patientDetailPageReducer(
  state: PatientDetailPageState,
  patch: PatientDetailPagePatch,
): PatientDetailPageState {
  return {
    ...state,
    ...(typeof patch === "function" ? patch(state) : patch),
  };
}

function createPatientDetailPageFieldPatch<K extends keyof PatientDetailPageState>(
  field: K,
  value: SetStateAction<PatientDetailPageState[K]>,
): PatientDetailPagePatch {
  return (current) => {
    const nextValue =
      typeof value === "function"
        ? (value as (previous: PatientDetailPageState[K]) => PatientDetailPageState[K])(current[field])
        : value;
    return { [field]: nextValue } as Partial<PatientDetailPageState>;
  };
}

function usePatientDetailPageContent() {
  const {
    appointmentCarePathKindLabel,
    appointmentTypeLabel,
    computeVitalBmi,
    fmtMoney,
    invoiceTypeLabel,
    orderPhaseLabel,
    parseOptionalIntegerInput,
    patientDetailStatusLabel,
    priorityLabel,
    relationTypeLabel,
    timelineDateGroupLabel,
    timelineRangeOptions,
    workflowChecklistLabel,
  } = useLanguageHelpers();
  const {
    getPatientLegalStatusChecklist,
    getPatientLegalStatusCompletion,
  } = useLegalStatusLabels();
  const { id } = useParams<{ id: string }>();
  const [searchParams, setSearchParams] = useSearchParams();
  const { staffGo, canStaffPath } = useStaffNavigate();
  const { user } = useAuth();
  const { t, lang } = useLang();
  const tr = t as unknown as Record<string, string>;
  const l = (key: string) => t.uiText[key] ?? key;
  const contractValidationMessages = useMemo<ContractFormValidationMessages>(
    () => ({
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
      sessionExpired:
        t.uiText.contracts_session_expired_retry ?? t.common_error,
    }),
    [l, lang, t],
  );

  const [pageState, dispatchPageState] = useReducer(
    patientDetailPageReducer,
    undefined,
    (): PatientDetailPageState => ({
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
    }),
  );
  const {
    actionErrorState,
    selectedAssignee,
    assignBusy,
    activeTab,
    version,
    tabVersion,
    tabActionError,
    profileEditorOpen,
    legalStatusSheetOpen,
    notesSheetOpen,
    appointmentSheetOpen,
    relationEditorOpen,
    editingRelation,
    documentUploadOpen,
    contractCreateOpen,
    contractCreateForm,
    contractBusy,
    contractStatusId,
    contractStatusForm,
    invoiceManageId,
    invoiceStatusForm,
    invoiceBusy,
    dunningBusy,
    dunningNote,
    complianceExportBusy,
    patientLabelBusy,
    workflowBusy,
    workflowForm,
    documentStatusFilter,
    documentCategoryFilter,
    timelineEntityFilter,
    timelineCategoryFilter,
    timelineSourceFilter,
    timelineRangeFilter,
    timelineSearch,
    timelineOffset,
  } = pageState;
  const setPageField = <K extends keyof PatientDetailPageState>(
    field: K,
    value: SetStateAction<PatientDetailPageState[K]>,
  ) => dispatchPageState(createPatientDetailPageFieldPatch(field, value));
  const setActionErrorState = (value: SetStateAction<PatientDetailPageState["actionErrorState"]>) =>
    setPageField("actionErrorState", value);
  const setSelectedAssignee = (value: SetStateAction<string>) =>
    setPageField("selectedAssignee", value);
  const setAssignBusy = (value: SetStateAction<boolean>) =>
    setPageField("assignBusy", value);
  const setActiveTab = (value: SetStateAction<string>) =>
    setPageField("activeTab", value);
  const setVersion = (value: SetStateAction<number>) =>
    setPageField("version", value);
  const setTabVersion = (value: SetStateAction<number>) =>
    setPageField("tabVersion", value);
  const setTabActionError = (value: SetStateAction<string>) =>
    setPageField("tabActionError", value);
  const setProfileEditorOpen = (value: SetStateAction<boolean>) =>
    setPageField("profileEditorOpen", value);
  const setLegalStatusSheetOpen = (value: SetStateAction<boolean>) =>
    setPageField("legalStatusSheetOpen", value);
  const setNotesSheetOpen = (value: SetStateAction<boolean>) =>
    setPageField("notesSheetOpen", value);
  const setAppointmentSheetOpen = (value: SetStateAction<boolean>) =>
    setPageField("appointmentSheetOpen", value);
  const setRelationEditorOpen = (value: SetStateAction<boolean>) =>
    setPageField("relationEditorOpen", value);
  const setEditingRelation = (value: SetStateAction<RelationItem | null>) =>
    setPageField("editingRelation", value);
  // «Загрузить новый»: the upload dialog starts as the next version of a document.
  const [documentUploadInitialForm, setDocumentUploadInitialForm] = useState<DocumentUploadFormState | null>(null);
  const [contractError, setContractError] = useState("");
  const [invoiceStatusError, setInvoiceStatusError] = useState("");
  const [dunningError, setDunningError] = useState("");
  const setDocumentUploadOpen = (value: SetStateAction<boolean>) =>
    setPageField("documentUploadOpen", value);
  const setContractCreateOpen = (value: SetStateAction<boolean>) =>
    setPageField("contractCreateOpen", value);
  const setContractCreateForm = (value: SetStateAction<ContractFormState>) =>
    setPageField("contractCreateForm", value);
  const setContractBusy = (value: SetStateAction<boolean>) =>
    setPageField("contractBusy", value);
  const setContractStatusId = (value: SetStateAction<string>) =>
    setPageField("contractStatusId", value);
  const setContractStatusForm = (value: SetStateAction<ContractFormState>) =>
    setPageField("contractStatusForm", value);
  const setInvoiceManageId = (value: SetStateAction<string>) =>
    setPageField("invoiceManageId", value);
  const setInvoiceStatusForm = (value: SetStateAction<InvoiceStatusFormState>) =>
    setPageField("invoiceStatusForm", value);
  const setInvoiceBusy = (value: SetStateAction<boolean>) =>
    setPageField("invoiceBusy", value);
  const setDunningBusy = (value: SetStateAction<boolean>) =>
    setPageField("dunningBusy", value);
  const setDunningNote = (value: SetStateAction<string>) =>
    setPageField("dunningNote", value);
  const setComplianceExportBusy = (value: SetStateAction<boolean>) =>
    setPageField("complianceExportBusy", value);
  const setPatientLabelBusy = (value: SetStateAction<boolean>) =>
    setPageField("patientLabelBusy", value);
  const patientLabelFormatRef = useRef<PatientLabelFormatId>(DEFAULT_PATIENT_LABEL_FORMAT_ID);
  const setWorkflowBusy = (value: SetStateAction<boolean>) =>
    setPageField("workflowBusy", value);
  const setWorkflowForm = (value: SetStateAction<WorkflowChecklistFormState>) =>
    setPageField("workflowForm", value);
  const setDocumentStatusFilter = (value: SetStateAction<string>) =>
    setPageField("documentStatusFilter", value);
  const setDocumentCategoryFilter = (value: SetStateAction<string>) =>
    setPageField("documentCategoryFilter", value);
  const setTimelineEntityFilter = (value: SetStateAction<string>) =>
    setPageField("timelineEntityFilter", value);
  const setTimelineCategoryFilter = (value: SetStateAction<string>) =>
    setPageField("timelineCategoryFilter", value);
  const setTimelineSourceFilter = (value: SetStateAction<string>) =>
    setPageField("timelineSourceFilter", value);
  const setTimelineRangeFilter = (value: SetStateAction<PatientTimelineRangeFilter>) =>
    setPageField("timelineRangeFilter", value);
  const setTimelineSearch = (value: SetStateAction<string>) =>
    setPageField("timelineSearch", value);
  const setTimelineOffset = (value: SetStateAction<ReturnType<typeof normalizeTimelineOffsetValue>>) =>
    setPageField("timelineOffset", value);
  const timelineLimit = 50;

  const canManage = patientPermissions(user).canManageAssignments;
  const canCreateOrders = hasCapability(user, "orders.edit");
  // Task creation follows the task-manager operational roles that can open
  // patients and create patient-linked tasks (H38).
  const canCreateTasks =
    user?.role === "ceo" ||
    user?.role === "patient_manager" ||
    user?.role === "concierge" ||
    user?.role === "billing" ||
    user?.role === "teamlead_interpreter" ||
    user?.role === "interpreter";
  const canManageRelations = hasCapability(user, "patients.edit");
  // A relation becomes a lead through the staff wizard: the leads page opens it only with both rights.
  const canCreateLeadForRelation = hasCapability(user, "leads.edit") && hasCapability(user, "leads.convert") && canStaffPath("/leads");
  const canViewOperationalSurface = canViewPatientOperationalSurface(user);
  const canViewCareHistory = canViewPatientCareHistorySurface(user);
  const canViewAppointments = canViewPatientAppointmentsSurface(user);
  const canViewAssignments = canViewPatientAssignmentsSurface(user);
  const canLoadAssignableStaff = canLoadPatientAssignableStaff(user);
  const canViewClinical = canViewPatientClinicalProfile(user);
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
  // The CEO Assistant reads the DSGVO register too (read-only, QA B3-11).
  const canOpenComplianceWorkspace =
    canManagePatientProfile(user) || hasCapability(user, "compliance.view");
  const canPrintPatientLabel = canPrintPatientLabelFor(user);
  const canManageWorkflowChecklist =
    hasCapability(user, "patients.edit") || hasCapability(user, "services.edit");
  const deferredTimelineSearch = useDeferredValue(timelineSearch);
  const {
    assignments,
    coreError,
    detail,
    loading,
    staff,
  } = usePatientDetailCoreData({
    canLoadAssignableStaff,
    canViewAssignments,
    id,
    version,
  });
  // Managers without `users.view` (patient manager, interpreter team lead) get
  // a 403 from `/users`; the Curators picker reads the staff lookups instead.
  const assignStaffFallbackKey = patientAssignStaffFallbackPaths(user, canManage).join("|");
  const needsAssignStaffFallback = assignStaffFallbackKey !== "";
  const [fallbackAssignStaff, setFallbackAssignStaff] = useState<StaffOption[]>([]);

  useEffect(() => {
    if (!assignStaffFallbackKey) {
      setFallbackAssignStaff([]);
      return;
    }
    const controller = new AbortController();
    const paths = assignStaffFallbackKey.split("|");
    const load = (path: string) =>
      paths.includes(path)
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
  const {
    appointments,
    contracts,
    documentAlerts,
    documents,
    financialLedger,
    financialSummary,
    invoices,
    orders,
    relations,
    servicePackages,
    tabError,
    tabLoading,
    timeline,
    timelineCategoryFacets,
    timelineSourceFacets,
    timelineSummary,
    timelineTotal,
    workflowChecklist,
  } = usePatientDetailTabData({
    activeTab,
    canViewAppointments,
    canViewCareHistory,
    canViewContracts,
    canViewDocuments,
    canViewInvoices,
    canViewOperationalSurface,
    deferredTimelineSearch,
    id,
    tabVersion,
    timelineCategoryFilter,
    timelineEntityFilter,
    timelineLimit,
    timelineOffset,
    timelineRangeFilter,
    timelineSourceFilter,
  });
  const { appendDunningEvent, dunningEvents } =
    usePatientInvoiceDunningEvents(invoiceManageId);
  const error =
    (actionErrorState.patientId === (id ?? "") ? actionErrorState.message : "") || coreError;
  const workspaceTabs = patientWorkspaceNavigation(user, lang, t);
  const activeWorkflowAssignees = useMemo(
    () =>
      // Checklist items are staff's: the patient's and parents' portal
      // accounts own none (QA 2026-11-13, D-09; the server refuses them).
      assignments.filter(
        (item) => !item.revoked_at && item.user_active && item.user_role !== "patient"
      ),
    [assignments]
  );
  const isDocumentsTabActive = activeTab === "documents";
  const isContractsTabActive = activeTab === "contracts";
  const isInvoicesTabActive = activeTab === "invoices";
  const isWorkflowTabActive = activeTab === "workflow";
  const isTimelineTabActive = activeTab === "timeline";
  const timelineCategoryOptions = useMemo(
    () =>
      isTimelineTabActive
        ? timelineCategoryFacets.map((facet) => facet.value)
        : [],
    [isTimelineTabActive, timelineCategoryFacets]
  );
  const timelineSourceOptions = useMemo(
    () =>
      isTimelineTabActive
        ? timelineSourceFacets.map((facet) => facet.value)
        : [],
    [isTimelineTabActive, timelineSourceFacets]
  );

  const filteredTimeline = useMemo(
    () => (isTimelineTabActive ? timeline : []),
    [isTimelineTabActive, timeline]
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
  }, [filteredTimeline, isTimelineTabActive, lang]);

  const localizedTimelineRangeOptions = useMemo(
    () => (isTimelineTabActive ? timelineRangeOptions() : []),
    [isTimelineTabActive, lang]
  );
  const timelineHasNextPage = isTimelineTabActive && timelineOffset + timeline.length < timelineTotal;
  const hasActiveOverlayLayer =
    profileEditorOpen ||
    relationEditorOpen ||
    documentUploadOpen ||
    contractCreateOpen ||
    Boolean(contractStatusId) ||
    Boolean(invoiceManageId);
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
  }, [isWorkflowTabActive, workflowChecklist, lang]);
  const legalStatus = useMemo(
    () => normalizePatientLegalStatus(detail?.legal_status),
    [detail?.legal_status]
  );
  const legalStatusChecklist = useMemo(
    () => getPatientLegalStatusChecklist(legalStatus, lang),
    [legalStatus, lang]
  );
  const legalStatusCompletion = useMemo(
    () => getPatientLegalStatusCompletion(legalStatus),
    [legalStatus]
  );
  const documentStatusOptions = useMemo(
    () => {
      if (!isDocumentsTabActive) return [];
      return uniqueSortedNonEmpty(documents.map((item) => item.status));
    },
    [documents, isDocumentsTabActive]
  );
  const documentCategoryOptions = useMemo(
    () => {
      if (!isDocumentsTabActive) return [];
      return uniqueSortedNonEmpty(documents.map((item) => item.category));
    },
    [documents, isDocumentsTabActive]
  );
  const filteredDocuments = useMemo(
    () => {
      if (!isDocumentsTabActive) return [];
      return documents.filter((item) => {
        if (documentStatusFilter !== "all" && (item.status ?? "") !== documentStatusFilter) return false;
        if (documentCategoryFilter !== "all" && (item.category ?? "") !== documentCategoryFilter) return false;
        return true;
      });
    },
    [documentCategoryFilter, documentStatusFilter, documents, isDocumentsTabActive]
  );
  const hasDocumentFilters =
    isDocumentsTabActive &&
    (documentStatusFilter !== "all" || documentCategoryFilter !== "all");
  const contractSignedCount = useMemo(
    () => (isContractsTabActive ? contracts.filter((item) => item.status === "signed" || item.status === "active").length : 0),
    [contracts, isContractsTabActive]
  );
  const contractPendingCount = useMemo(
    () => (isContractsTabActive ? contracts.filter((item) => item.status === "draft" || item.status === "sent").length : 0),
    [contracts, isContractsTabActive]
  );
  const invoiceOutstandingAmount = useMemo(
    () => (isInvoicesTabActive ? invoices.reduce((sum, item) => sum + moneyValueNumber(item.balance_due), 0) : 0),
    [invoices, isInvoicesTabActive]
  );
  const invoicePaidAmountTotal = useMemo(
    () => (isInvoicesTabActive ? invoices.reduce((sum, item) => sum + moneyValueNumber(item.paid_amount), 0) : 0),
    [invoices, isInvoicesTabActive]
  );
  const invoiceOpenCount = useMemo(
    () => (isInvoicesTabActive ? invoices.filter((item) => moneyValueNumber(item.balance_due) > 0).length : 0),
    [invoices, isInvoicesTabActive]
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

  const reload = useCallback(() => {
    setActionErrorState((current) =>
      current.patientId === (id ?? "") ? { patientId: id ?? "", message: "" } : current
    );
    setVersion((v) => v + 1);
    setTabVersion((v) => v + 1);
  }, [id]);
  const reloadTab = useCallback(() => setTabVersion((v) => v + 1), []);

  useDebouncedRealtimeSubscription(PATIENT_DETAIL_REALTIME_EVENTS, (_event, events) => {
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
  }, 250);

  void reloadTab;
  void blankPatientCardEntryForm;
  void blankPatientMedicalOrderForm;
  void blankPatientRiskScoreForm;
  void blankPatientVitalForm;
  void parseOptionalIntegerInput;
  void computeVitalBmi;
  const applyActiveTab = useCallback((nextTab: string) => {
    setActiveTab(nextTab);
    setTabActionError("");
  }, []);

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
    [applyActiveTab, searchParams, setSearchParams]
  );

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
  }, [
    applyTimelineFiltersFromQuery,
    isTimelineTabActive,
    searchParams,
  ]);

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

  useEffect(() => {
    if (!isWorkflowTabActive) return;
    if (workflowForm.ownerUserId) return;
    const preferredAssignee =
      activeWorkflowAssignees.find((item) => item.user_id === user?.id)?.user_id ??
      activeWorkflowAssignees[0]?.user_id ??
      "";
    if (!preferredAssignee) return;
    setWorkflowForm((current) => ({
      ...current,
      ownerUserId: preferredAssignee,
    }));
  }, [activeWorkflowAssignees, isWorkflowTabActive, user?.id, workflowForm.ownerUserId]);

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

    if (activeTab !== normalizedTab) {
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
    activeTab,
    applyActiveTab,
    canViewAppointments,
    canViewAssignments,
    canViewCareHistory,
    canViewContracts,
    canViewClinical,
    canUseMedicationAi,
    canViewDocuments,
    canViewInvoices,
    canViewFinance,
    canViewOperationalSurface,
    searchParams,
    setSearchParams,
  ]);

  const handleAssign = async () => {
    if (!id || !selectedAssignee) return;
    setAssignBusy(true);
    setActionErrorState({ patientId: id, message: "" });
    try {
      await assignPatient(id, selectedAssignee);
      setSelectedAssignee("");
      reload();
    } catch (error) {
      setActionErrorState({
        patientId: id,
        message: error instanceof Error ? error.message : String(error),
      });
    } finally { setAssignBusy(false); }
  };

  const workflowAddInFlightRef = useRef(false);
  const contractCreateInFlightRef = useRef(false);
  const contractCreateClientRef = useRef<string | null>(null);
  const contractCreateDraftIdRef = useRef<string | null>(null);
  const [contractSignedScanFile, setContractSignedScanFile] = useState<File | null>(null);
  const [contractStatusScanFile, setContractStatusScanFile] = useState<File | null>(null);
  // Remembers what a contract dialog has already saved for a picked scan, so
  // a retry after a later step failed does not upload the same scan again.
  const [saveSignedContractScan] = useState(() =>
    createSignedContractScanSaver({
      upload: (patientId, file) =>
        uploadPatientDocument(buildPatientFrameworkContractUploadFormData(patientId, file)),
      markSigned: (documentId, signedAtIso) =>
        markPatientDocumentSigned(documentId, {
          compliance_kind: "framework_contract",
          signed_at: signedAtIso,
        }),
    }),
  );
  const mayImportSignedContractScan = canImportSignedContractScan(user?.role);
  // A scan the server did not take is named as such, not as missing contract
  // fields (QA T6-05).
  function contractScanAwareErrorMessage(error: unknown, fallback: string) {
    if (error instanceof SignedContractScanUploadError) {
      return (
        signedContractScanRefusalText(error.reason, l("patient_contract_scan_refused")) ??
        contractActionErrorMessage(error.reason, contractValidationMessages, fallback)
      );
    }
    return contractActionErrorMessage(error, contractValidationMessages, fallback);
  }
  const invoiceStatusInFlightRef = useRef(false);
  const dunningCreateInFlightRef = useRef(false);

  async function handleAddWorkflowItem(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (workflowBusy || workflowAddInFlightRef.current) return;
    if (!id || !workflowForm.itemText.trim()) {
      setTabActionError(t.common_failed_create);
      return;
    }

    workflowAddInFlightRef.current = true;
    setWorkflowBusy(true);
    setTabActionError("");
    try {
      await createPatientWorkflowChecklistItem(id, {
        item_text: workflowForm.itemText.trim(),
        owner_user_id: toOptional(workflowForm.ownerUserId),
        priority: workflowForm.priority,
        due_date: berlinLocalInputToIso(workflowForm.dueDate),
      });
      toast.success(t.common_active);
      setWorkflowForm((current) => ({
        ...blankWorkflowChecklistForm(),
        ownerUserId: current.ownerUserId,
      }));
      reload();
    } catch (error) {
      setTabActionError(error instanceof Error ? error.message : t.common_failed_create);
    } finally {
      workflowAddInFlightRef.current = false;
      setWorkflowBusy(false);
    }
  }

  async function handleCompleteWorkflowItem(itemId: string) {
    if (!id) return;
    setWorkflowBusy(true);
    setTabActionError("");
    try {
      await completePatientWorkflowChecklistItem(id, itemId);
      toast.success(t.common_active);
      reload();
    } catch (error) {
      setTabActionError(error instanceof Error ? error.message : t.common_failed_update);
    } finally {
      setWorkflowBusy(false);
    }
  }

  // The field a pencil of the profile card opened the dialog at (QA T6-12).
  const [profileEditorFocus, setProfileEditorFocus] = useState<ProfileEditorFocus | null>(null);
  const handleProfileEditorOpenChange = useCallback((open: boolean) => {
    if (open) preloadPatientDetailOverlayLayers();
    else setProfileEditorFocus(null);
    setProfileEditorOpen(open);
  }, []);

  const handleRelationEditorOpenChange = useCallback((open: boolean) => {
    if (open) preloadPatientDetailOverlayLayers();
    setRelationEditorOpen(open);
    if (!open) {
      setEditingRelation(null);
    }
  }, []);

  const handleDocumentUploadOpenChange = useCallback((open: boolean) => {
    if (open) preloadPatientDetailOverlayLayers();
    // A closed dialog forgets «Загрузить новый»: the next plain upload must
    // not archive that document.
    else setDocumentUploadInitialForm(null);
    setDocumentUploadOpen(open);
  }, []);

  const openProfileEditor = useCallback((focus?: ProfileEditorFocus) => {
    if (!detail) return;
    preloadPatientDetailOverlayLayers();
    setProfileEditorFocus(focus ?? null);
    setProfileEditorOpen(true);
  }, [detail]);

  function openCreateRelation() {
    preloadPatientDetailOverlayLayers();
    setEditingRelation(null);
    setRelationEditorOpen(true);
  }

  function openEditRelation(relation: RelationItem) {
    preloadPatientDetailOverlayLayers();
    setEditingRelation(relation);
    setRelationEditorOpen(true);
  }

  // Asked first in the relations tab, naming the person and the payer role (QA T6-20).
  async function handleDeleteRelation(relationId: string) {
    if (!id) return;
    setTabActionError("");
    try {
      await deletePatientRelation(id, relationId);
      toast.success(lang === "de" ? "Verbindung gelöscht" : "Связь удалена");
      reload();
    } catch (error) {
      setTabActionError(error instanceof Error ? error.message : t.common_failed_update);
    }
  }

  async function handleLinkRelation(relation: RelationItem) {
    const suggestion = relation.link_suggestion;
    if (!id || !suggestion) return;
    const name = relation.related_display_name || relation.related_name;
    const question = lang === "de"
      ? `«${name}» mit der Patientenakte ${suggestion.patient_pid ?? ""} (${suggestion.name}) verknüpfen?`
      : `Привязать «${name}» к карточке пациента ${suggestion.patient_pid ?? ""} (${suggestion.name})?`;
    if (!window.confirm(question)) return;
    setTabActionError("");
    try {
      await linkPatientRelation(id, relation.id, suggestion.patient_id);
      toast.success(t.common_active);
      reload();
    } catch (error) {
      setTabActionError(error instanceof Error ? error.message : t.common_failed_update);
    }
  }

  async function handleCreateContract(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (contractBusy || contractCreateInFlightRef.current) return;
    if (!id) return;
    if (contractSignedScanFile && contractSignedScanFile.size > 25 * 1024 * 1024) {
      setContractError(
        lang === "de"
          ? "Die Datei darf höchstens 25 MB groß sein."
          : "Размер файла не должен превышать 25 МБ.",
      );
      return;
    }
    if (contractSignedScanFile && !isAcceptedSignedContractScan(contractSignedScanFile)) {
      setContractError(l("patient_contract_scan_type"));
      return;
    }
    const validationError = validateCreateContractForm(
      { ...contractCreateForm, patientId: id, conditionsText: "" },
      contractValidationMessages,
    );
    if (validationError) {
      setContractError(validationError);
      return;
    }
    if (isSignedAtInFuture(berlinLocalInputToIso(contractCreateForm.signedAt))) {
      setContractError(l("api_contracts_signed_at_in_future"));
      return;
    }
    const clientReference = contractCreateClientRef.current ?? crypto.randomUUID();
    contractCreateClientRef.current = clientReference;
    contractCreateInFlightRef.current = true;
    setContractBusy(true);
    setContractError("");
    setTabActionError("");
    try {
      if (contractSignedScanFile) {
        // A renamed file the server would refuse is named before anything is
        // created, so it leaves no draft contract behind (QA T6-05).
        if (!(await signedContractScanContentMatches(contractSignedScanFile))) {
          setContractError(l("patient_contract_scan_type"));
          return;
        }
        const signedAtIso =
          berlinLocalInputToIso(contractCreateForm.signedAt) ??
          notLaterThanNow(berlinLocalInputToIso(`${contractCreateForm.validFrom}T12:00`));
        const contractId =
          contractCreateDraftIdRef.current ??
          (
            await createFrameworkContract({
              patient_id: id,
              status: "draft",
              valid_from: contractCreateForm.validFrom,
              client_reference: clientReference,
            })
          ).id;
        contractCreateDraftIdRef.current = contractId;
        await saveSignedContractScan(id, contractSignedScanFile, signedAtIso);
        await updateFrameworkContractStatus(contractId, {
          status: "signed",
          signed_at: signedAtIso,
        });
        clearApiCache("/documents");
        clearApiCache(`/patients/${id}/documents`);
        clearApiCache(`/patients/${id}/framework-contracts`);
      } else {
        await createFrameworkContract({
          patient_id: id,
          status: contractCreateForm.status,
          valid_from: contractCreateForm.validFrom,
          signed_at: berlinLocalInputToIso(contractCreateForm.signedAt),
          client_reference: clientReference,
        });
      }
      toast.success(t.common_active);
      contractCreateClientRef.current = null;
      contractCreateDraftIdRef.current = null;
      setContractSignedScanFile(null);
      setContractCreateOpen(false);
      setContractCreateForm(blankContractForm());
      reload();
    } catch (error) {
      setContractError(contractScanAwareErrorMessage(error, t.common_failed_create));
    } finally {
      contractCreateInFlightRef.current = false;
      setContractBusy(false);
    }
  }

  function openContractStatusEditor(contract: ContractItem) {
    preloadPatientDetailOverlayLayers();
    setContractError("");
    setContractStatusScanFile(null);
    setContractStatusId(contract.id);
    setContractStatusForm(contractToForm(contract));
  }

  function openCreateContract() {
    preloadPatientDetailOverlayLayers();
    contractCreateClientRef.current = crypto.randomUUID();
    contractCreateDraftIdRef.current = null;
    setContractSignedScanFile(null);
    setContractError("");
    setContractCreateOpen(true);
  }

  async function handleSaveContractStatus(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!contractStatusId) return;
    if (contractStatusScanFile && contractStatusScanFile.size > 25 * 1024 * 1024) {
      setContractError(
        lang === "de"
          ? "Die Datei darf höchstens 25 MB groß sein."
          : "Размер файла не должен превышать 25 МБ.",
      );
      return;
    }
    if (
      contractStatusForm.status === "signed" &&
      contractStatusScanFile &&
      !isAcceptedSignedContractScan(contractStatusScanFile)
    ) {
      setContractError(l("patient_contract_scan_type"));
      return;
    }
    const validationError = validateContractStatusForm(
      { ...contractStatusForm, conditionsText: "" },
      contractValidationMessages,
    );
    if (validationError) {
      setContractError(validationError);
      return;
    }
    if (isSignedAtInFuture(berlinLocalInputToIso(contractStatusForm.signedAt))) {
      setContractError(l("api_contracts_signed_at_in_future"));
      return;
    }
    setContractBusy(true);
    setContractError("");
    setTabActionError("");
    try {
      const signedAtIso = berlinLocalInputToIso(contractStatusForm.signedAt);
      if (id && contractStatusForm.status === "signed" && contractStatusScanFile) {
        await saveSignedContractScan(id, contractStatusScanFile, signedAtIso);
        clearApiCache("/documents");
        clearApiCache(`/patients/${id}/documents`);
      }
      await updateFrameworkContractStatus(contractStatusId, {
        status: contractStatusForm.status,
        signed_at: signedAtIso,
      });
      if (id) clearApiCache(`/patients/${id}/framework-contracts`);
      toast.success(t.common_active);
      setContractStatusScanFile(null);
      setContractStatusId("");
      setContractStatusForm(blankContractForm());
      reload();
    } catch (error) {
      setContractError(contractScanAwareErrorMessage(error, t.common_failed_update));
    } finally {
      setContractBusy(false);
    }
  }

  function openInvoiceManager(invoice: InvoiceItem) {
    preloadPatientDetailOverlayLayers();
    setInvoiceStatusError("");
    setDunningError("");
    setInvoiceManageId(invoice.id);
    setInvoiceStatusForm(invoiceToStatusForm(invoice));
    setDunningNote("");
  }

  function openDocumentUpload(initialForm?: DocumentUploadFormState) {
    preloadPatientDetailOverlayLayers();
    setDocumentUploadInitialForm(initialForm ?? null);
    setDocumentUploadOpen(true);
  }

  // A released invoice keeps its printed remark: the text field then takes
  // the reason a cancellation or a dunning block asks for, or nothing.
  const managedInvoice = invoices.find((invoice) => invoice.id === invoiceManageId);
  const managedInvoiceReleased = Boolean(managedInvoice && isInvoiceReleased(managedInvoice));
  const invoiceStatusNeedsReason = Boolean(
    managedInvoice && statusChangeReasonKind(managedInvoice, invoiceStatusForm.status),
  );

  async function handleSaveInvoiceStatus(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (invoiceBusy || invoiceStatusInFlightRef.current) return;
    if (!invoiceManageId) return;
    if (patientInvoiceStatusReasonTooShort(invoiceStatusNeedsReason, invoiceStatusForm.notes)) {
      return;
    }
    invoiceStatusInFlightRef.current = true;
    setInvoiceBusy(true);
    setInvoiceStatusError("");
    setTabActionError("");
    try {
      // Payments go through the invoice payment journal, never through the
      // status change: `paid`/`partially_paid` are derived from it. Release
      // warnings about the recipient are confirmed one by one.
      const confirmed: Record<string, boolean> = {};
      for (;;) {
        try {
          await updateInvoiceStatus(invoiceManageId, {
            status: invoiceStatusForm.status,
            due_date: toOptional(invoiceStatusForm.dueDate),
            ...(managedInvoiceReleased
              ? { reason: toOptional(invoiceStatusForm.notes) }
              : { notes: toOptional(invoiceStatusForm.notes) }),
            ...confirmed,
          });
          break;
        } catch (error) {
          const field = invoiceConfirmationField(error);
          if (!field || confirmed[field] || !window.confirm(localizeInvoiceError(error, lang, t.common_failed_update))) {
            throw error;
          }
          confirmed[field] = true;
        }
      }
      toast.success(t.common_active);
      setInvoiceStatusError("");
      setDunningError("");
      setInvoiceManageId("");
      reload();
    } catch (error) {
      setInvoiceStatusError(localizeInvoiceError(error, lang, t.common_failed_update));
    } finally {
      invoiceStatusInFlightRef.current = false;
      setInvoiceBusy(false);
    }
  }

  async function handleCreateDunning() {
    if (dunningBusy || dunningCreateInFlightRef.current) return;
    const nextLevel = nextDunningLevel(dunningEvents);
    if (!invoiceManageId || !nextLevel) return;
    dunningCreateInFlightRef.current = true;
    setDunningBusy(true);
    setDunningError("");
    setTabActionError("");
    try {
      const created = await createInvoiceDunningEvent<DunningEvent>(invoiceManageId, {
        level: nextLevel,
        note: toOptional(dunningNote),
      });
      appendDunningEvent(created);
      setDunningNote("");
      toast.success(t.common_active);
      reload();
    } catch (error) {
      // E.g. the deadline of the previous letter still runs (QA D2-06).
      setDunningError(localizeInvoiceError(error, lang, t.common_failed_create));
    } finally {
      dunningCreateInFlightRef.current = false;
      setDunningBusy(false);
    }
  }

  async function handleExportPatientCompliance() {
    if (!id) return;
    setComplianceExportBusy(true);
    setTabActionError("");

    try {
      await exportPatientComplianceArchive(
        id,
        `${detail?.patient_id ?? "patient"}-dsgvo-export.zip`,
      );
      toast.success(l("patients_dsgvo_export_downloaded"));
    } catch (error) {
      setTabActionError(
        error instanceof Error ? error.message : t.common_failed_create
      );
    } finally {
      setComplianceExportBusy(false);
    }
  }

  async function handlePrintPatientLabel(format?: PatientLabelFormatId) {
    if (!id) return;
    const chosenFormat = format ?? patientLabelFormatRef.current;

    // The tab is opened synchronously before the async request so iOS Safari
    // and desktop pop-up blockers let it through; in standalone PWA mode we
    // skip opening a blank tab and trigger a direct download instead.
    const isStandalonePwa =
      (typeof window.matchMedia === "function" && window.matchMedia("(display-mode: standalone)").matches) ||
      Boolean((window.navigator as Navigator & { standalone?: boolean }).standalone);
    const tab = isStandalonePwa ? null : window.open("", "_blank");
    if (tab) tab.opener = null;

    setPatientLabelBusy(true);
    setTabActionError("");

    try {
      const { blob, filename } = await fetchPatientLabelPdf(id, chosenFormat);
      const pdf = blob.type === "application/pdf" ? blob : new Blob([blob], { type: "application/pdf" });
      if (tab && !tab.closed) {
        const url = URL.createObjectURL(pdf);
        try {
          tab.location.replace(url);
          window.setTimeout(() => URL.revokeObjectURL(url), 60_000);
          toast.info(l("patients_label_opened"));
        } catch {
          URL.revokeObjectURL(url);
          tab.close();
          downloadBlob(pdf, filename || `etikett-${chosenFormat}.pdf`);
        }
      } else {
        downloadBlob(pdf, filename || `etikett-${chosenFormat}.pdf`);
      }
    } catch (error) {
      tab?.close();
      setTabActionError(
        error instanceof Error ? error.message : t.common_failed_create
      );
    } finally {
      setPatientLabelBusy(false);
    }
  }

  if (loading) {
    return (
      <div className="flex items-center justify-center py-20">
        <LoaderCircle className="size-6 animate-spin text-muted-foreground" />
      </div>
    );
  }

  if (error || !detail) {
    return (
      <div className="space-y-3">
        <Button variant="ghost" size="sm" className="gap-1.5 h-9 rounded-lg" onClick={() => staffGo("/patients")}>
          <ArrowLeft className="size-4" /> {t.patients_title}
        </Button>
        <div className="rounded-xl border border-rose-200 bg-rose-50 px-4 py-3 text-sm text-rose-700">
          {error || t.common_failed_load}
        </div>
      </div>
    );
  }

  const initials = patientInitials(detail);
  const workflowItemCount = workflowChecklist?.items.length ?? 0;
  const handleTogglePatientActivation = async () => {
    try {
      await togglePatientActivation(id ?? "", detail.is_active);
    } catch (error) {
      setActionErrorState({
        patientId: id ?? "",
        message: error instanceof Error ? error.message : String(error),
      });
    }
    reload();
  };
  // Mirrors the server: only CEO and patient managers switch a file between
  // active and inactive; prospects follow the lead, and restricted (Art. 18)
  // or anonymised (Art. 17) files are locked.
  const legalFlags =
    detail.legal_status && typeof detail.legal_status === "object"
      ? (detail.legal_status as Record<string, unknown>)
      : {};
  // A restricted file may still be closed (owner decision 2026-09-28), not
  // reactivated.
  const canTogglePatientActivation =
    (user?.role === "ceo" || user?.role === "patient_manager") &&
    hasCapability(user, "patients.edit") &&
    detail.lifecycle_status !== "prospective" &&
    (legalFlags.processing_restricted !== true || detail.is_active) &&
    !legalFlags.anonymized_at;
  // Revoking needs the patient-manager role on the server (CEO included).
  const canRevokeAssignments = user?.role === "ceo" || user?.role === "patient_manager";
  const handleRevokeAssignment = (item: PatientAssignment) => {
    const confirmed = window.confirm(
      l("patients_revoke_assignment_confirm").replace(
        "{name}",
        item.user_name,
      ),
    );
    if (!confirmed) return;
    void revokePatientAssignment(id ?? "", item.user_id)
      .catch((error: unknown) => {
        setActionErrorState({
          patientId: id ?? "",
          message: error instanceof Error ? error.message : String(error),
        });
      })
      .finally(() => {
        reload();
      });
  };
  const handlePatientLabelSelect = (format: PatientLabelFormatId) => {
    patientLabelFormatRef.current = format;
    void handlePrintPatientLabel(format);
  };

  return (
    <>
      <ProcessingRestrictionBanner
        patientId={id ?? ""}
        legalStatus={detail?.legal_status}
        canLift={user?.role === "ceo" || user?.role === "it_admin"}
        formatDateTime={fmtDateTime}
        l={l}
        onLifted={reload}
      />
      <PatientDetailWorkspaceContent
        activeTab={activeTab}
        activeWorkflowAssignees={activeWorkflowAssignees}
        appointmentCarePathKindLabel={appointmentCarePathKindLabel}
        appointmentSheetOpen={appointmentSheetOpen}
        appointmentTypeLabel={appointmentTypeLabel}
        appointments={appointments}
        assignBusy={assignBusy}
        assignments={assignments}
        assignableStaff={assignableStaff}
        canCreateOrders={canCreateOrders}
        canViewLeads={canStaffPath("/leads")}
        canCreateTasks={canCreateTasks}
        canEditPatientProfile={canEditPatientProfile}
        canExportPatientCompliance={canExportPatientCompliance}
        canImportClinicalDocuments={canImportClinicalDocuments}
        canManage={canManage}
        canRevokeAssignments={canRevokeAssignments}
        canManageContracts={canManageContracts}
        canManageDocuments={canManageDocuments}
        canManageInvoices={canManageInvoices}
        canManageRelations={canManageRelations}
        canManageWorkflowChecklist={canManageWorkflowChecklist}
        canOpenComplianceWorkspace={canOpenComplianceWorkspace}
        canOpenDocumentsWorkspace={canOpenDocumentsWorkspace}
        canPrintPatientLabel={canPrintPatientLabel}
        canUseMedicationAi={canUseMedicationAi}
        canViewAppointments={canViewAppointments}
        canViewAssignments={canViewAssignments}
        canViewCareHistory={canViewCareHistory}
        canViewClinical={canViewClinical}
        canViewContracts={canViewContracts}
        canViewDocuments={canViewDocuments}
        canViewInvoices={canViewInvoices}
        canViewFinance={canViewFinance}
        canViewOperationalSurface={canViewOperationalSurface}
        complianceExportBusy={complianceExportBusy}
        contractPendingCount={contractPendingCount}
        contractSignedCount={contractSignedCount}
        contracts={contracts}
        detail={detail}
        documentAlerts={documentAlerts}
        documentCategoryFilter={documentCategoryFilter}
        documentCategoryOptions={documentCategoryOptions}
        documentStatusFilter={documentStatusFilter}
        documentStatusOptions={documentStatusOptions}
        documents={documents}
        documentsFilenameLabel={t.documents_filename}
        appointmentsTypeLabel={t.appointments_type}
        usersStatusLabel={t.users_status}
        patientsAssignedByLabel={t.patients_assigned_by}
        usersCreatedLabel={t.users_created}
        emptyOrdersLabel={l("patients_no_orders_have_been_recorded_for_this_patient_yet")}
        emptyAppointmentsLabel={l("patients_no_appointments_are_scheduled_for_this_patient_yet")}
        fieldValue={fieldVal}
        filteredDocuments={filteredDocuments}
        filteredTimeline={filteredTimeline}
        financialLedger={financialLedger}
        financialSummary={financialSummary}
        formatDate={fmtDate}
        formatDateTime={fmtDateTime}
        formatMoney={fmtMoney}
        formInputClassName={formInputClassName}
        genderLabel={genderLbl}
        groupedTimeline={groupedTimeline}
        handleExportPatientCompliance={handleExportPatientCompliance}
        handleTabChange={handleTabChange}
        hasDocumentFilters={hasDocumentFilters}
        hasTimelineFilters={hasTimelineFilters}
        id={id}
        initials={initials}
        insuranceLabel={insuranceLbl}
        invoiceOpenCount={invoiceOpenCount}
        invoiceOutstandingAmount={invoiceOutstandingAmount}
        invoiceOverdueCount={invoiceOverdueCount}
        invoicePaidAmountTotal={invoicePaidAmountTotal}
        invoiceTypeLabel={invoiceTypeLabel}
        invoices={invoices}
        lang={lang}
        l={l}
        legalStatus={legalStatus}
        legalStatusChecklist={legalStatusChecklist}
        legalStatusCompletion={legalStatusCompletion}
        legalStatusSheetOpen={legalStatusSheetOpen}
        localizedTimelineRangeOptions={localizedTimelineRangeOptions}
        moneyValueNumber={moneyValueNumber}
        notesSheetOpen={notesSheetOpen}
        onAppointmentSheetOpenChange={setAppointmentSheetOpen}
        onAssign={handleAssign}
        onCreateContract={openCreateContract}
        onCreateRelation={openCreateRelation}
        onDeleteRelation={(relationId) => { void handleDeleteRelation(relationId); }}
        onDocumentGenerated={reload}
        onDocumentCategoryFilterChange={setDocumentCategoryFilter}
        onDocumentStatusFilterChange={setDocumentStatusFilter}
        onEditContractStatus={openContractStatusEditor}
        onEditRelation={openEditRelation}
        onLinkRelation={(relation) => { void handleLinkRelation(relation); }}
        onLegalStatusSheetOpenChange={setLegalStatusSheetOpen}
        onManageInvoice={openInvoiceManager}
        onNotesSheetOpenChange={setNotesSheetOpen}
        onOpenAppointment={(appointmentId) => { staffGo(`/appointments?appointment=${appointmentId}`); }}
        onOpenInvoice={(invoiceId) => {
          window.open(`/invoices?invoice=${invoiceId}`, "_blank", "noopener,noreferrer");
        }}
        onOpenOrder={(orderId) => { staffGo(`/orders/${orderId}?patient=${id}`); }}
        onNewRequestForPerson={canCreateLeadForRelation && id
          ? (relation) => { staffGo(newRequestForPersonHref({ patient_id: id, relation_id: relation.id })); }
          : undefined}
        onOpenPatient={(patientId) => { staffGo(`/patients/${patientId}`); }}
        onOpenProfileEditor={openProfileEditor}
        onOpenUpload={openDocumentUpload}
        onPrintPatientLabel={handlePatientLabelSelect}
        onResetDocumentFilters={() => {
          setDocumentStatusFilter("all");
          setDocumentCategoryFilter("all");
        }}
        onResetTimelineFilters={() => {
          setTimelineEntityFilter("all");
          setTimelineCategoryFilter("all");
          setTimelineSourceFilter("all");
          setTimelineRangeFilter("all");
          setTimelineSearch("");
          setTimelineOffset(0);
        }}
        onRevokeAssignment={handleRevokeAssignment}
        onSelectedAssigneeChange={setSelectedAssignee}
        onTimelineCategoryFilterChange={(value) => {
          setTimelineCategoryFilter(value);
          setTimelineOffset(0);
        }}
        onTimelineEntityFilterChange={(value) => {
          setTimelineEntityFilter(value);
          setTimelineOffset(0);
        }}
        onTimelineOffsetChange={setTimelineOffset}
        onTimelineRangeFilterChange={(value) => {
          setTimelineRangeFilter(value);
          setTimelineOffset(0);
        }}
        onTimelineSearchChange={(value) => {
          setTimelineSearch(value);
          setTimelineOffset(0);
        }}
        onTimelineSourceFilterChange={(value) => {
          setTimelineSourceFilter(value);
          setTimelineOffset(0);
        }}
        onTogglePatientActivation={canTogglePatientActivation ? handleTogglePatientActivation : undefined}
        onWorkflowCompleteItem={handleCompleteWorkflowItem}
        onWorkflowDueDateChange={(value) => {
          setWorkflowForm((current) => ({ ...current, dueDate: value }));
        }}
        onWorkflowItemTextChange={(value) => {
          setWorkflowForm((current) => ({ ...current, itemText: value }));
        }}
        onWorkflowOwnerChange={(value) => {
          setWorkflowForm((current) => ({ ...current, ownerUserId: value }));
        }}
        onWorkflowPriorityChange={(value) => {
          setWorkflowForm((current) => ({ ...current, priority: value }));
        }}
        onWorkflowSubmit={handleAddWorkflowItem}
        orderPhaseLabel={orderPhaseLabel}
        orders={orders}
        patientDetailStatusLabel={patientDetailStatusLabel}
        patientLabelBusy={patientLabelBusy}
        patientName={patientName}
        priorityBadgeClass={priorityBadgeClass}
        priorityLabel={priorityLabel}
        relationTypeLabel={relationTypeLabel}
        relations={relations}
        reload={reload}
        reloadVersion={version}
        roleColors={ROLE_COLORS}
        roleLabel={roleLbl}
        selectedAssignee={selectedAssignee}
        servicePackages={servicePackages}
        staffGo={staffGo}
        statusColors={STATUS_COLORS}
        t={t}
        tabActionError={tabActionError}
        tabError={tabError}
        tabLoading={tabLoading}
        timeline={timeline}
        timelineCategoryFilter={timelineCategoryFilter}
        timelineCategoryOptions={timelineCategoryOptions}
        timelineEntityDotClass={timelineEntityDotClass}
        timelineEntityFilter={timelineEntityFilter}
        timelineHasNextPage={timelineHasNextPage}
        timelineItemSurfaceClass={timelineItemSurfaceClass}
        timelineLimit={timelineLimit}
        timelineOffset={timelineOffset}
        timelineRangeFilter={timelineRangeFilter}
        timelineSearch={timelineSearch}
        timelineSourceFilter={timelineSourceFilter}
        timelineSourceOptions={timelineSourceOptions}
        timelineSummary={timelineSummary}
        timelineTotal={timelineTotal}
        tr={tr}
        workflowBusy={workflowBusy}
        workflowChecklist={workflowChecklist}
        workflowChecklistGroups={workflowChecklistGroups}
        workflowForm={workflowForm}
        workflowItemCount={workflowItemCount}
        workspaceTabs={workspaceTabs}
      />

      {hasActiveOverlayLayer ? (
        <Suspense fallback={null}>
          <LazyPatientDetailOverlayLayers
            appointments={appointments}
            canManageInvoices={canManageInvoices}
            canManageRelations={canManageRelations}
            contractBusy={contractBusy}
            contractError={contractError}
            contractCreateForm={contractCreateForm}
            contractCreateOpen={contractCreateOpen}
            contractSignedScanFile={contractSignedScanFile}
            contractStatusForm={contractStatusForm}
            contractStatusId={contractStatusId}
            contractStatusScanFile={contractStatusScanFile}
            contractStatusOptions={CONTRACT_STATUS_OPTIONS}
            detail={detail}
            dictionary={tr}
            documentUploadOpen={documentUploadOpen}
            documentUploadInitialForm={documentUploadInitialForm}
            dunningBusy={dunningBusy}
            dunningError={dunningError}
            dunningEvents={dunningEvents}
            dunningNote={dunningNote}
            editingRelation={editingRelation}
            formatDate={fmtDate}
            formatDateTime={fmtDateTime}
            formatMoney={fmtMoney}
            invoiceBusy={invoiceBusy}
            invoiceManageId={invoiceManageId}
            invoiceNotesAreReason={invoiceStatusNeedsReason}
            invoiceNotesLocked={managedInvoiceReleased && !invoiceStatusNeedsReason}
            invoiceStatusError={invoiceStatusError}
            invoiceStatusForm={invoiceStatusForm}
            invoiceStatusOptions={INVOICE_STATUS_OPTIONS.filter((status) =>
              canPickInvoiceStatus(
                invoices.find((invoice) => invoice.id === invoiceManageId)?.status ?? "",
                status,
              ),
            )}
            managedInvoiceCurrency={managedInvoice?.currency ?? undefined}
            lang={lang}
            l={l}
            nextDunningLevel={nextDunningLevel}
            onCloseContractStatus={() => {
              setContractError("");
              setContractStatusScanFile(null);
              setContractStatusId("");
            }}
            onCloseInvoiceManager={() => {
              setInvoiceStatusError("");
              setDunningError("");
              setInvoiceManageId("");
            }}
            onContractCreateOpenChange={(open) => {
              if (!open) {
                // A draft a failed import left behind is shown at once: it
                // is finished from its own status dialog.
                const leftDraft = contractCreateDraftIdRef.current !== null;
                contractCreateClientRef.current = null;
                contractCreateDraftIdRef.current = null;
                setContractSignedScanFile(null);
                if (leftDraft) {
                  if (id) {
                    clearApiCache("/documents");
                    clearApiCache(`/patients/${id}/documents`);
                    clearApiCache(`/patients/${id}/framework-contracts`);
                  }
                  reload();
                }
              }
              setContractError("");
              setContractCreateOpen(open);
            }}
            onContractCreateSignedAtChange={(value) => setContractCreateForm((current) => ({ ...current, signedAt: value }))}
            onContractCreateValidFromChange={(value) => setContractCreateForm((current) => ({ ...current, validFrom: value }))}
            onContractCreateStatusChange={(value) => setContractCreateForm((current) => ({ ...current, status: value as ContractStatus }))}
            onContractCreateSubmit={handleCreateContract}
            onContractSignedScanFileChange={
              mayImportSignedContractScan ? setContractSignedScanFile : undefined
            }
            onContractStatusSignedAtChange={(value) => setContractStatusForm((current) => ({ ...current, signedAt: value }))}
            onContractStatusScanFileChange={
              mayImportSignedContractScan ? setContractStatusScanFile : undefined
            }
            onContractStatusSubmit={handleSaveContractStatus}
            onContractStatusValueChange={(value) => setContractStatusForm((current) => ({ ...current, status: value as ContractStatus }))}
            onCreateDunning={handleCreateDunning}
            onDocumentUploadOpenChange={handleDocumentUploadOpenChange}
            onDunningNoteChange={setDunningNote}
            onError={setTabActionError}
            onInvoiceDueDateChange={(value) => setInvoiceStatusForm((current) => ({ ...current, dueDate: value }))}
            invoiceReleasingDraft={managedInvoice?.status === "draft" && invoiceStatusForm.status === "sent"}
            invoicePaymentTermDays={managedInvoice?.payment_term_days}
            onInvoiceManageOpenChange={(open) => {
              if (!open) {
                setInvoiceStatusError("");
                setDunningError("");
                setInvoiceManageId("");
              }
            }}
            onInvoiceNotesChange={(value) => setInvoiceStatusForm((current) => ({ ...current, notes: value }))}
            onInvoicePaidAmountChange={(value) => setInvoiceStatusForm((current) => ({ ...current, paidAmount: value }))}
            onInvoiceStatusSubmit={handleSaveInvoiceStatus}
            onInvoiceStatusValueChange={(value) => {
              const nextStatus = value as InvoiceStatus;
              setInvoiceStatusForm((current) => {
                if (managedInvoice && managedInvoiceReleased) {
                  const wasReason = Boolean(statusChangeReasonKind(managedInvoice, current.status));
                  const needsReason = Boolean(statusChangeReasonKind(managedInvoice, nextStatus));
                  if (!wasReason && needsReason) {
                    return { ...current, status: nextStatus, notes: "" };
                  }
                  if (wasReason && !needsReason) {
                    return { ...current, status: nextStatus, notes: managedInvoice.notes ?? "" };
                  }
                }
                return { ...current, status: nextStatus };
              });
            }}
            onProfileEditorOpenChange={handleProfileEditorOpenChange}
            onRelationEditorOpenChange={handleRelationEditorOpenChange}
            onSaved={reload}
            orders={orders}
            patientId={id}
            patientDetailStatusLabel={patientDetailStatusLabel}
            profileEditorOpen={profileEditorOpen}
            profileEditorFocus={profileEditorFocus}
            relationEditorOpen={relationEditorOpen}
            textareaClassName={spaciousTextareaClassName}
          />
        </Suspense>
      ) : null}

    </>
  );
}

export function PatientDetailPage(...args: Parameters<typeof usePatientDetailPageContent>) {
  const { user } = useAuth();
  const [searchParams] = useSearchParams();
  const content = usePatientDetailPageContent(...args);
  return (
    <ReadOnlyScope active={isPatientDetailTabReadOnly(user, searchParams.get("tab"))}>
      {content}
    </ReadOnlyScope>
  );
}

/**
 * The helpers of this file that read the UI language themselves; its
 * components take them from `useLanguageHelpers()` (bound to the current language).
 */
const LANGUAGE_HELPERS = {
  appointmentCarePathKindLabel,
  appointmentTypeLabel,
  computeVitalBmi,
  fmtMoney,
  invoiceTypeLabel,
  orderPhaseLabel,
  parseOptionalIntegerInput,
  patientDetailStatusLabel,
  patientDetailText,
  priorityLabel,
  relationTypeLabel,
  timelineDateGroupLabel,
  timelineRangeOptions,
  workflowChecklistLabel,
};

function useLanguageHelpers() {
  return useLanguageBound(LANGUAGE_HELPERS);
}
