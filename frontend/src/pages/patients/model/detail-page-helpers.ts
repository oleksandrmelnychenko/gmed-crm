import {
  addDaysToDateKey,
  appDateKey,
  appDateKeyOf,
  formatAppDate,
  formatAppDateTime,
  isoToBerlinLocalInput,
} from "@/lib/app-time-zone";
import {
  formatEnumLabel,
  getLang,
  t as translateCatalog,
  useLanguageBound,
} from "@/lib/i18n";
import { formatMoneyAmount } from "@/lib/money";

import {
  patientRelationTypeLabel,
  type PatientTimelineRangeFilter,
} from "./detail-model";
import type {
  ContractItem,
  DunningEvent,
  InvoiceItem,
} from "./detail-tab-types";
import type { PatientDetail } from "./list-model";

export type ContractStatus = "draft" | "sent" | "signed" | "expired" | "terminated";

export type ContractFormState = {
  status: ContractStatus;
  validFrom: string;
  signedAt: string;
};

export type InvoiceStatus =
  | "draft"
  | "sent"
  | "partially_paid"
  | "paid"
  | "overdue"
  | "cancelled";

export type InvoiceStatusFormState = {
  status: InvoiceStatus;
  dueDate: string;
  paidAmount: string;
  notes: string;
};

export type DunningLevel = "first" | "second" | "collections";

export type WorkflowChecklistFormState = {
  itemText: string;
  ownerUserId: string;
  priority: string;
  dueDate: string;
};

export const CONTRACT_STATUS_OPTIONS: ContractStatus[] = ["draft", "sent", "signed"];

export const INVOICE_STATUS_OPTIONS: InvoiceStatus[] = [
  "draft",
  "sent",
  "partially_paid",
  "paid",
  "overdue",
  "cancelled",
];

export const STATUS_COLORS: Record<string, string> = {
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

export const ROLE_COLORS: Record<string, string> = {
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

export const PATIENT_DETAIL_REALTIME_EVENTS = [
  "patient.updated",
  "patient.assigned",
  "patient.assignment_revoked",
  "patient.activated",
  "patient.deactivated",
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

const ADMIN_ASSIGNABLE_ROLES = new Set([
  "patient_manager",
  "teamlead_interpreter",
  "interpreter",
  "concierge",
]);

const PM_ASSIGNABLE_ROLES = new Set([
  "teamlead_interpreter",
  "interpreter",
  "concierge",
]);

export function uniqueSortedNonEmpty(values: Iterable<string | null | undefined>) {
  const uniqueValues = new Set<string>();
  for (const value of values) {
    const normalized = (value ?? "").trim();
    if (normalized) {
      uniqueValues.add(normalized);
    }
  }
  return [...uniqueValues].toSorted((left, right) => left.localeCompare(right));
}

export function patientName(p: PatientDetail) {
  const t = p.title ? `${p.title} ` : "";
  const n = [p.first_name, p.last_name].filter(Boolean).join(" ").trim();
  return `${t}${n || p.patient_id}`.trim();
}

export function fmtDate(v?: string | null, fb = "") {
  if (!v) return fb;
  return formatAppDate(v) || v;
}

export function fmtDateTime(v?: string | null, fb = "") {
  if (!v) return fb;
  return formatAppDateTime(v) || v;
}

export function patientDetailText(key: string) {
  return translateCatalog(getLang()).uiText[key] ?? key;
}

function patientDetailUnknownEnumLabel(value: string | null | undefined) {
  return formatEnumLabel(value, {}, translateCatalog(getLang()));
}

export function appointmentCarePathKindLabel(value?: string | null) {
  if (value === "preventive") return patientDetailText("patients_detail_preventive");
  if (value === "control") return patientDetailText("patients_detail_control");
  if (value === "followup") return patientDetailText("patients_detail_follow_up");
  return patientDetailText("patients_detail_regular");
}

export function fieldVal(v: string | string[] | null | undefined, fb: string) {
  if (Array.isArray(v)) return v.length ? v.join(", ") : fb;
  return v && v.trim() ? v : fb;
}

export function fmtMoney(v?: string | null, currency = "EUR") {
  if (!v) return patientDetailText("patients_detail_not_set");
  const numeric = Number(v);
  if (Number.isNaN(numeric)) return `${v} ${currency}`;
  try {
    return formatMoneyAmount(numeric, currency || "EUR");
  } catch {
    return `${v} ${currency}`;
  }
}

export function toOptional(value: string) {
  const trimmed = value.trim();
  return trimmed ? trimmed : null;
}

export function genderLbl(v: string | null | undefined, tr: Record<string, string>) {
  switch (v) {
    case "male":
      return tr.gender_male;
    case "female":
      return tr.gender_female;
    case "diverse":
      return tr.gender_diverse;
    default:
      return tr.common_not_set;
  }
}

export function insuranceLbl(v: string | null | undefined, tr: Record<string, string>) {
  switch (v) {
    case "private":
      return tr.insurance_private;
    case "public":
      return tr.insurance_public;
    case "self_pay":
      return tr.insurance_self_pay;
    case "foreign":
      return tr.insurance_foreign;
    default:
      return tr.common_not_set;
  }
}

export function roleLbl(v: string | null | undefined, tr: Record<string, string>) {
  if (!v) return tr.common_unknown;
  return tr[`role_${v}`] ?? tr.common_unknown_value ?? tr.common_unknown;
}

export function relationTypeLabel(value: string) {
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
      return patientRelationTypeLabel(value);
  }
}

export function orderPhaseLabel(value: string) {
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

export function appointmentTypeLabel(value: string) {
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

export function invoiceTypeLabel(value: string) {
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

export function canAssignTarget(managerRole: string | undefined, targetRole: string) {
  switch (managerRole) {
    case "ceo":
    case "it_admin":
      return ADMIN_ASSIGNABLE_ROLES.has(targetRole);
    case "patient_manager":
      return PM_ASSIGNABLE_ROLES.has(targetRole);
    case "teamlead_interpreter":
      return targetRole === "interpreter";
    default:
      return false;
  }
}

export function blankContractForm(): ContractFormState {
  return {
    status: "draft",
    validFrom: appDateKey(),
    signedAt: "",
  };
}

export function contractToForm(contract: ContractItem): ContractFormState {
  return {
    status: (contract.status as ContractStatus) ?? "draft",
    validFrom: contract.valid_from ?? "",
    signedAt: isoToBerlinLocalInput(contract.signed_at),
  };
}

export function invoiceToStatusForm(invoice: InvoiceItem): InvoiceStatusFormState {
  return {
    status: (invoice.status as InvoiceStatus) ?? "draft",
    dueDate: invoice.due_date ?? "",
    paidAmount: invoice.paid_amount ?? "",
    notes: invoice.notes ?? "",
  };
}

export function blankWorkflowChecklistForm(): WorkflowChecklistFormState {
  return {
    itemText: "",
    ownerUserId: "",
    priority: "normal",
    dueDate: "",
  };
}

export function workflowChecklistLabel(key: string) {
  switch (key) {
    case "patient_intake":
      return patientDetailText("patients_detail_patient_intake");
    case "patient_custom":
      return patientDetailText("patients_detail_custom");
    default:
      return patientDetailUnknownEnumLabel(key);
  }
}

export function patientDetailStatusLabel(status: string) {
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

export function priorityLabel(priority: string) {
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

export function timelineRangeOptions(): Array<{ value: PatientTimelineRangeFilter; label: string }> {
  return [
    { value: "all", label: patientDetailText("patients_timeline_range_all") },
    { value: "30d", label: patientDetailText("patients_timeline_range_30d") },
    { value: "90d", label: patientDetailText("patients_timeline_range_90d") },
    { value: "180d", label: patientDetailText("patients_timeline_range_180d") },
    { value: "365d", label: patientDetailText("patients_timeline_range_365d") },
  ];
}

export function normalizeTimelineRangeFilterValue(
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

export function normalizeTimelineQueryValue(value: string | null | undefined) {
  const normalized = (value ?? "").trim();
  return normalized || "all";
}

export function normalizeTimelineSearchValue(value: string | null | undefined) {
  return (value ?? "").trim();
}

export function normalizeTimelineOffsetValue(value: string | null | undefined) {
  const numeric = Number(value);
  if (!Number.isFinite(numeric) || numeric <= 0) return 0;
  return Math.floor(numeric);
}

export function moneyValueNumber(value?: string | null) {
  const numeric = Number(value);
  return Number.isFinite(numeric) ? numeric : 0;
}

export function priorityBadgeClass(priority: string) {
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

export function timelineEntityDotClass(entityType: string) {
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

export function timelineItemSurfaceClass(status: string) {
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

export function timelineDateGroupKey(value?: string | null) {
  return appDateKeyOf(value) || "unknown";
}

export function timelineDateGroupLabel(value: string | null | undefined) {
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

export function nextDunningLevel(events: DunningEvent[]): DunningLevel | null {
  const levels = new Set(events.map((event) => event.level));
  if (!levels.has("first")) return "first";
  if (!levels.has("second")) return "second";
  if (!levels.has("collections")) return "collections";
  return null;
}

const PATIENT_DETAIL_LANGUAGE_HELPERS = {
  appointmentCarePathKindLabel,
  appointmentTypeLabel,
  fmtMoney,
  invoiceTypeLabel,
  orderPhaseLabel,
  patientDetailStatusLabel,
  patientDetailText,
  priorityLabel,
  relationTypeLabel,
  timelineDateGroupLabel,
  timelineRangeOptions,
  workflowChecklistLabel,
};

export function usePatientDetailLanguageHelpers() {
  return useLanguageBound(PATIENT_DETAIL_LANGUAGE_HELPERS);
}
