import {
  formatEnumLabelFromKeys,
  type TranslationKey,
  type Translations,
} from "@/lib/i18n";
import { humanizeAuditCode } from "@/lib/i18n/catalogs/audit-activity";
import {
  activityActorLabel,
  activityChangeEntries,
  activityContextSummary,
} from "@/pages/admin-activity-context";

export interface ActivityRow {
  id: string;
  user_id: string;
  user_name: string;
  user_email: string;
  actor_role?: string | null;
  action: string;
  entity_type: string | null;
  entity_id: unknown;
  entity_name?: string | null;
  entity_email?: string | null;
  context: Record<string, unknown> | null;
  old_value?: Record<string, unknown> | null;
  new_value?: Record<string, unknown> | null;
  created_at: string;
}

export type ActivityView = "activity" | "security" | "technical" | "access";

export type ActivityActionOption = { value: string; label: string };

export type ActivityChangeSource = Pick<ActivityRow, "old_value" | "new_value">;

export type AdminActivityMetricsValue = {
  activity24h: number;
  activeUsers24h: number;
  changes24h: number;
  security24h: number;
  technical24h: number;
};

export interface AdminActivityPageState {
  activities: ActivityRow[];
  loading: boolean;
  error: string;
  search: string;
  filterAction: string;
  dateFrom: string;
  dateTo: string;
  pageSize: number;
  offset: number;
  total: number;
  hasMore: boolean;
  metrics: AdminActivityMetricsValue;
  retention: { technicalDays: number; meaningfulDays: number };
  view: ActivityView;
  detailOpen: boolean;
  selectedIndex: number | null;
}

export type AdminActivityPagePatch = Partial<AdminActivityPageState>;

export type AdminActivityLoadParams = {
  action: string;
  dateFrom: string;
  dateTo: string;
  limit: number;
  offset: number;
  search: string;
  view: ActivityView;
};

export const EMPTY_ACTIVITY_METRICS: AdminActivityMetricsValue = {
  activity24h: 0,
  activeUsers24h: 0,
  changes24h: 0,
  security24h: 0,
  technical24h: 0,
};

export const INITIAL_ADMIN_ACTIVITY_PAGE_STATE: AdminActivityPageState = {
  activities: [],
  loading: true,
  error: "",
  search: "",
  filterAction: "",
  dateFrom: "",
  dateTo: "",
  pageSize: 25,
  offset: 0,
  total: 0,
  hasMore: false,
  metrics: EMPTY_ACTIVITY_METRICS,
  retention: { technicalDays: 3, meaningfulDays: 365 },
  view: "activity",
  detailOpen: false,
  selectedIndex: null,
};

export function adminActivityPageReducer(
  current: AdminActivityPageState,
  patch: AdminActivityPagePatch,
): AdminActivityPageState {
  return {
    ...current,
    ...patch,
  };
}

export function isRedactedContext(context: Record<string, unknown> | null): boolean {
  return Boolean(context && context.redacted === true);
}

export function actorLabel(
  activity: Pick<ActivityRow, "user_name" | "actor_role" | "action" | "entity_type">,
  translations: Translations,
): string {
  return activityActorLabel(activity, translations);
}

export const ADMIN_ACTIVITY_REALTIME_EVENTS = [
  "access_policy.updated",
  "access_policy.reset",
  "announcement.created",
  "announcement.updated",
  "announcement.deleted",
  "appointment.created",
  "appointment.updated",
  "appointment.status_changed",
  "appointment_checklist.created",
  "appointment_checklist.completed",
  "appointment_request.created",
  "appointment_request.reviewed",
  "appointment_request.converted",
  "case.created",
  "case.updated",
  "case.medication_expiry_confirmed",
  "case.medication_expiry_flagged",
  "concierge_service.created",
  "concierge_service.updated",
  "concierge_service.cancelled",
  "concierge_service.billing_ready",
  "consent.granted",
  "consent.revoked",
  "custom_field.created",
  "custom_field.updated",
  "custom_field.deleted",
  "document.uploaded",
  "document.payment_proof_uploaded",
  "document.generated",
  "document.updated",
  "document.deleted",
  "document.portal_released",
  "document.portal_revoked",
  "document.translation_requested",
  "document.translation_updated",
  "feedback.submitted",
  "feedback.reviewed",
  "framework_contract.created",
  "framework_contract.status_changed",
  "invoice.created",
  "invoice.status_changed",
  "invoice.dunning_created",
  "invoice.overdue_marked",
  "lead.created",
  "lead.updated",
  "lead.status_changed",
  "lead.converted",
  "lead.failed_resolved",
  "notification_channel.created",
  "notification_channel.updated",
  "notification_channel.deleted",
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
  "patient.created",
  "patient.updated",
  "patient.assigned",
  "patient.assignment_revoked",
  "patient.activated",
  "patient.deactivated",
  "patient.medication_evidence_review_created",
  "patient.medication_ai_analysis_requested",
  "patient.medication_ai_analysis_ready",
  "patient.medication_ai_analysis_failed",
  "pending_login.approved",
  "pending_login.rejected",
  "privacy_request.created",
  "privacy_request.reviewed",
  "privacy_request.executed",
  "provider.created",
  "provider.updated",
  "provider.deleted",
  "provider.activated",
  "provider.deactivated",
  "provider.doctor_created",
  "provider.doctor_updated",
  "provider.doctor_deleted",
  "provider.service_created",
  "provider.service_updated",
  "provider.service_deleted",
  "quote.created",
  "quote.status_changed",
  "reminder.created",
  "reminder.completed",
  "security.ip_whitelist_added",
  "security.ip_whitelist_deleted",
  "session.revoked",
  "session.revoked_all",
  "system_setting.updated",
  "system_setting.maintenance_toggled",
  "task.created",
  "task.status_changed",
  "user.created",
  "user.updated",
  "user.deactivated",
  "user.activated",
  "user.password_reset",
  "user.unlocked",
  "user.force_password_reset",
  "user.mfa_toggled",
  "workflow_checklist_item.created",
  "workflow_checklist_item.completed",
] as const;

export function actionTone(action: string) {
  if (action.endsWith(".medication_ai_analysis_ready")) return "success" as const;
  if (action.endsWith(".medication_ai_analysis_failed")) return "error" as const;
  if (action.endsWith(".medication_ai_analysis_requested")) return "brand" as const;
  if (action.endsWith(".medication_evidence_review_created")) return "success" as const;
  switch (action) {
    case "login":
    case "login_success":
    case "create_lead":
    case "create_patient":
    case "convert_lead":
    case "create_medication_evidence_review":
    case "medication_evidence_review_created":
    case "medication_ai_analysis_ready":
      return "success" as const;
    case "revoke_all_sessions":
    case "admin_force_logout_user":
    case "revoke_all_users_sessions":
    case "token_theft_detected":
    case "login_failure":
    case "login_failed":
    case "login_blocked":
    case "refresh_token_theft":
    case "refresh_family_revoked":
    case "medication_ai_analysis_failed":
      return "error" as const;
    case "qualify_lead":
      return "warning" as const;
    case "update_setting":
    case "create_medication_ai_analysis":
    case "retry_medication_ai_analysis":
    case "medication_ai_analysis_requested":
      return "brand" as const;
    default:
      return "neutral" as const;
  }
}

const EXACT_ACTION_LABEL_KEYS = {
  login: "activity_action_login",
  login_success: "activity_action_login_success",
  login_failure: "activity_action_login_failure",
  login_failed: "activity_action_login_failure",
  login_blocked: "activity_action_login_blocked",
  login_mfa_requested: "activity_action_login_mfa_requested",
  create_lead: "activity_action_create_lead",
  create_patient: "activity_action_create_patient",
  convert_lead: "activity_action_convert_lead",
  qualify_lead: "activity_action_qualify_lead",
  update_setting: "activity_action_update_setting",
  revoke_all_sessions: "activity_action_revoke_all_sessions",
  admin_force_logout_user: "activity_action_admin_force_logout_user",
  revoke_all_users_sessions: "activity_action_revoke_all_users_sessions",
  token_theft_detected: "activity_action_token_theft_detected",
  refresh_token_theft: "activity_action_token_theft_detected",
  refresh_family_revoked: "activity_action_refresh_family_revoked",
  preview_medication_evidence_review: "activity_action_preview_medication_evidence_review",
  create_medication_evidence_review: "activity_action_create_medication_evidence_review",
  read_medication_evidence_review: "activity_action_read_medication_evidence_review",
  medication_evidence_review_created: "activity_action_medication_evidence_review_created",
  create_medication_ai_analysis: "activity_action_create_medication_ai_analysis",
  read_medication_ai_analysis: "activity_action_read_medication_ai_analysis",
  retry_medication_ai_analysis: "activity_action_retry_medication_ai_analysis",
  medication_ai_analysis_requested: "activity_action_medication_ai_analysis_requested",
  medication_ai_analysis_ready: "activity_action_medication_ai_analysis_ready",
  medication_ai_analysis_failed: "activity_action_medication_ai_analysis_failed",
} as const satisfies Partial<Record<string, TranslationKey>>;

export const ACCESS_ACTIONS = new Set([
  "create_user",
  "update_user",
  "revoke_user_resource_access_on_role_change",
  "deactivate_user",
  "activate_user",
  "unlock_user",
  "reset_password",
  "totp_reset",
  "toggle_mfa",
  "update_access_policy",
  "reset_access_policies",
  "create_staff_access_profile",
  "update_staff_access_profile",
  "clone_staff_access_profile",
  "update_staff_user_access",
]);

export function isAccessActivity(activity: Pick<ActivityRow, "action">): boolean {
  return ACCESS_ACTIONS.has(activity.action);
}

export function activityViewQuery(view: ActivityView): {
  view: "activity" | "security" | "technical";
  category?: "access";
} {
  return view === "access" ? { view: "activity", category: "access" } : { view };
}

const SECURITY_ACTIONS = new Set([
  "login",
  "login_success",
  "login_failure",
  "login_failed",
  "login_blocked",
  "login_mfa_requested",
  "refresh_token_theft",
  "refresh_family_revoked",
  "token_theft_detected",
  "session.revoked",
  "session.revoked_all",
  "admin_force_logout_user",
  "revoke_all_sessions",
  "revoke_all_users_sessions",
  "pending_login.approved",
  "pending_login.rejected",
  "user.password_reset",
  "user.unlocked",
  "user.force_password_reset",
  "user.mfa_toggled",
]);

function isSecurityActivity(activity: ActivityRow): boolean {
  return (
    activity.entity_type === "auth" ||
    activity.entity_type === "security" ||
    activity.entity_type === "session" ||
    SECURITY_ACTIONS.has(activity.action)
  );
}

export function filterLegacyActivity(items: ActivityRow[], view: ActivityView): ActivityRow[] {
  if (view === "technical") return items.filter((item) => item.action === "http_request");
  if (view === "security") return items.filter(isSecurityActivity);
  if (view === "access") return items.filter(isAccessActivity);
  return items.filter((item) => item.action !== "http_request");
}

const ACTIVITY_ENTITY_LABEL_KEYS = {
  access_policy: "activity_entity_access_policy",
  announcement: "activity_entity_announcement",
  appointment: "activity_entity_appointment",
  appointment_checklist: "activity_entity_appointment_checklist",
  appointment_request: "activity_entity_appointment_request",
  case: "activity_entity_case",
  concierge_service: "activity_entity_concierge_service",
  consent: "activity_entity_consent",
  custom_field: "activity_entity_custom_field",
  document: "activity_entity_document",
  feedback: "activity_entity_feedback",
  framework_contract: "activity_entity_framework_contract",
  invoice: "activity_entity_invoice",
  lead: "activity_entity_lead",
  notification_channel: "activity_entity_notification_channel",
  order: "activity_entity_order",
  patient: "activity_entity_patient",
  pending_login: "activity_entity_pending_login",
  privacy_request: "activity_entity_privacy_request",
  provider: "activity_entity_provider",
  quote: "activity_entity_quote",
  reminder: "activity_entity_reminder",
  security: "activity_entity_security",
  session: "activity_entity_session",
  system_setting: "activity_entity_system_setting",
  task: "activity_entity_task",
  user: "activity_entity_user",
  workflow_checklist_item: "activity_entity_workflow_checklist_item",
  http: "activity_entity_http",
} as const satisfies Partial<Record<string, TranslationKey>>;

const ACTIVITY_EVENT_LABEL_KEYS = {
  activated: "activity_event_activated",
  added: "activity_event_added",
  approved: "activity_event_approved",
  assigned: "activity_event_assigned",
  assignment_revoked: "activity_event_assignment_revoked",
  billing_ready: "activity_event_billing_ready",
  cancelled: "activity_event_cancelled",
  completed: "activity_event_completed",
  confirmed: "activity_event_confirmed",
  converted: "activity_event_converted",
  created: "activity_event_created",
  deactivated: "activity_event_deactivated",
  debt_management_updated: "activity_event_debt_management_updated",
  deleted: "activity_event_deleted",
  doctor_created: "activity_event_doctor_created",
  doctor_deleted: "activity_event_doctor_deleted",
  doctor_updated: "activity_event_doctor_updated",
  dunning_created: "activity_event_dunning_created",
  executed: "activity_event_executed",
  execution_flow_updated: "activity_event_execution_flow_updated",
  external_invoice_created: "activity_event_external_invoice_created",
  external_invoice_overdue: "activity_event_external_invoice_overdue",
  external_invoice_updated: "activity_event_external_invoice_updated",
  failed_resolved: "activity_event_failed_resolved",
  followup_flow_updated: "activity_event_followup_flow_updated",
  force_password_reset: "activity_event_force_password_reset",
  generated: "activity_event_generated",
  granted: "activity_event_granted",
  ip_whitelist_added: "activity_event_ip_whitelist_added",
  ip_whitelist_deleted: "activity_event_ip_whitelist_deleted",
  leistung_added: "activity_event_leistung_added",
  leistung_approved: "activity_event_leistung_approved",
  maintenance_toggled: "activity_event_maintenance_toggled",
  medication_expiry_confirmed: "activity_event_medication_expiry_confirmed",
  medication_expiry_flagged: "activity_event_medication_expiry_flagged",
  medication_evidence_review_created: "activity_action_medication_evidence_review_created",
  medication_ai_analysis_requested: "activity_action_medication_ai_analysis_requested",
  medication_ai_analysis_ready: "activity_action_medication_ai_analysis_ready",
  medication_ai_analysis_failed: "activity_action_medication_ai_analysis_failed",
  mfa_toggled: "activity_event_mfa_toggled",
  overdue_marked: "activity_event_overdue_marked",
  password_reset: "activity_event_password_reset",
  payment_proof_uploaded: "activity_event_payment_proof_uploaded",
  phase_changed: "activity_event_phase_changed",
  planning_preparation_updated: "activity_event_planning_preparation_updated",
  portal_released: "activity_event_portal_released",
  portal_revoked: "activity_event_portal_revoked",
  process_gates_updated: "activity_event_process_gates_updated",
  rejected: "activity_event_rejected",
  reset: "activity_event_reset",
  reviewed: "activity_event_reviewed",
  revoked: "activity_event_revoked",
  revoked_all: "activity_event_revoked_all",
  service_created: "activity_event_service_created",
  service_deleted: "activity_event_service_deleted",
  service_updated: "activity_event_service_updated",
  status_changed: "activity_event_status_changed",
  submitted: "activity_event_submitted",
  translation_requested: "activity_event_translation_requested",
  translation_updated: "activity_event_translation_updated",
  unlocked: "activity_event_unlocked",
  updated: "activity_event_updated",
  uploaded: "activity_event_uploaded",
} as const satisfies Partial<Record<string, TranslationKey>>;

export function isAiActivityAction(action: string): boolean {
  return action.includes("medication_ai_analysis");
}

export function actionLabel(action: string, translations: Translations): string {
  if (!action) return translations.common_not_set;
  if (action === "http_request") return translations.activity_http_request;

  const exact = formatEnumLabelFromKeys(action, EXACT_ACTION_LABEL_KEYS, translations);
  if (exact !== translations.common_unknown_value && exact !== translations.common_unknown) {
    return exact;
  }
  const statusChange = translations.uiText?.[`activity_action_${action}`];
  if (statusChange) return statusChange;

  const [entityKey, eventKey] = action.split(".");
  const entityLabel = entityKey
    ? formatEnumLabelFromKeys(entityKey, ACTIVITY_ENTITY_LABEL_KEYS, translations)
    : translations.common_not_set;
  const eventLabel = eventKey
    ? formatEnumLabelFromKeys(eventKey, ACTIVITY_EVENT_LABEL_KEYS, translations)
    : translations.common_not_set;
  if (
    entityKey &&
    eventKey &&
    entityLabel !== translations.common_unknown_value &&
    eventLabel !== translations.common_unknown_value
  ) {
    return `${entityLabel}: ${eventLabel}`;
  }

  return humanizeAuditCode(action);
}

export function activityActionOptions(
  codes: Iterable<string>,
  translations: Translations,
  selected = "",
): ActivityActionOption[] {
  const byLabel = new Map<string, Set<string>>();
  const add = (code: string) => {
    const trimmed = code.trim();
    if (!trimmed) return;
    const label = actionLabel(trimmed, translations);
    const group = byLabel.get(label) ?? new Set<string>();
    group.add(trimmed);
    byLabel.set(label, group);
  };
  for (const code of codes) add(code);
  const options = [...byLabel.entries()].map(([label, group]) => ({
    label,
    value: [...group].sort().join(","),
  }));
  if (selected && !options.some((option) => option.value === selected)) {
    const first = selected.split(",")[0] ?? selected;
    options.push({ label: actionLabel(first, translations), value: selected });
  }
  return options.sort((left, right) => left.label.localeCompare(right.label));
}

export function contextSummary(
  context: Record<string, unknown> | null,
  action: string,
  translations: Translations,
  changeSource?: ActivityChangeSource,
): string {
  const changes = changeSource
    ? activityChangeEntries(changeSource.old_value, changeSource.new_value, translations)
    : [];
  if (!context || typeof context !== "object") {
    return changes.length ? activityContextSummary(null, translations, changes) : "\u2014";
  }
  if (isRedactedContext(context)) return translations.activity_context_redacted;
  const method = typeof context.method === "string" ? context.method : "";
  const route = typeof context.route === "string" ? context.route : "";
  const status = typeof context.status === "number" ? context.status : null;
  const latency = typeof context.latency_ms === "number" ? context.latency_ms : null;

  if (action === "http_request") {
    return (
      [
        method && route ? `${method} ${route}` : route || method,
        status !== null ? `${translations.activity_technical_status} ${status}` : "",
        latency !== null ? `${latency} ms` : "",
      ]
        .filter(Boolean)
        .join(" · ") || "\u2014"
    );
  }

  return activityContextSummary(context, translations, changes);
}

export function entityTechnicalValue(entityType: string | null, entityId: unknown): string {
  const entity = entityType ?? "";
  let idStr = "";
  if (typeof entityId === "string") {
    idStr = entityId.slice(0, 8);
  } else if (entityId != null) {
    idStr = String(entityId).slice(0, 8);
  }
  if (!idStr) return entity || "\u2014";
  return entity ? `${entity} ${idStr}\u2026` : idStr;
}

export function entityTypeLabel(entityType: string | null, translations: Translations): string {
  if (!entityType) return translations.common_not_set;
  const known = formatEnumLabelFromKeys(entityType, ACTIVITY_ENTITY_LABEL_KEYS, translations);
  if (known !== translations.common_unknown_value && known !== translations.common_unknown) {
    return known;
  }
  return translations.uiText?.[`activity_entity_${entityType}`] ?? humanizeAuditCode(entityType);
}

const MAX_LABEL_MATCH_CODES = 120;

export function activityLabelMatches(
  search: string,
  translations: Translations,
): { actions: string[]; entities: string[] } {
  const needle = search.trim().toLocaleLowerCase();
  if (needle.length < 3) return { actions: [], entities: [] };
  const actionCodes = new Set<string>([
    ...Object.keys(EXACT_ACTION_LABEL_KEYS),
    ...ADMIN_ACTIVITY_REALTIME_EVENTS,
  ]);
  const entityTypes = new Set<string>(Object.keys(ACTIVITY_ENTITY_LABEL_KEYS));
  for (const key of Object.keys(translations.uiText ?? {})) {
    if (key.startsWith("activity_action_")) actionCodes.add(key.slice("activity_action_".length));
    else if (key.startsWith("activity_entity_"))
      entityTypes.add(key.slice("activity_entity_".length));
  }
  const matches = (label: string, code: string) =>
    label.toLocaleLowerCase().includes(needle) && !code.toLocaleLowerCase().includes(needle);
  return {
    actions: [...actionCodes]
      .filter((code) => matches(actionLabel(code, translations), code))
      .sort()
      .slice(0, MAX_LABEL_MATCH_CODES),
    entities: [...entityTypes]
      .filter((type) => matches(entityTypeLabel(type, translations), type))
      .sort()
      .slice(0, MAX_LABEL_MATCH_CODES),
  };
}

export function entityDisplay(
  entityType: string | null,
  entityId: unknown,
  translations: Translations,
  entityName?: string | null,
): string {
  const name = entityName?.trim();
  if (name) return `${entityTypeLabel(entityType, translations)}: ${name}`;
  let idStr = "";
  if (typeof entityId === "string") {
    idStr = entityId.slice(0, 8);
  } else if (entityId != null) {
    idStr = String(entityId).slice(0, 8);
  }

  const entity = entityTypeLabel(entityType, translations);
  return idStr ? `${entity} ${idStr}\u2026` : entity;
}

export function activityInitials(name: string): string {
  return name
    .split(/\s+/)
    .slice(0, 2)
    .map((part) => part[0]?.toUpperCase() ?? "")
    .join("");
}

export function prettyContext(context: Record<string, unknown> | null): string {
  return context ? JSON.stringify(context, null, 2) : "-";
}
