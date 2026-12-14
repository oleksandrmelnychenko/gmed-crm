import type { SetStateAction } from "react";

import type { TranslationKey, Translations } from "@/lib/i18n";

export interface IpEntry {
  id: string;
  cidr: string;
  description: string | null;
  is_active: boolean;
}

export interface GeoLogin {
  user_name: string;
  user_email: string;
  ip_address: string | null;
  user_agent: string | null;
  geo_data: unknown;
  created_at: string;
  is_revoked: boolean;
}

export interface AuditAnalyticsSummary {
  failed_logins_24h: number;
  blocked_logins_24h: number;
  token_theft_30d: number;
  executive_sensitive_access_7d: number;
  off_hours_sensitive_access_7d: number;
}

export interface AuditAnalyticsEvent {
  id: number;
  user_name: string | null;
  user_role: string | null;
  action: string;
  entity_type: string;
  reason_code?: string | null;
  reason: string;
  method?: string | null;
  route: string | null;
  status: number | null;
  ip_hash: string | null;
  created_at: string;
}

export interface AuditAnalyticsReader {
  user_id: string | null;
  user_name: string | null;
  user_role: string;
  event_count: number;
  distinct_entities: number;
}

export interface AuditAnalyticsPayload {
  summary: AuditAnalyticsSummary;
  recent_suspicious_events: AuditAnalyticsEvent[];
  top_sensitive_readers: AuditAnalyticsReader[];
}

export type FlashState =
  | { tone: "success"; text: string }
  | { tone: "error"; text: string }
  | null;

export type AdminSecurityState = {
  ips: IpEntry[];
  geo: GeoLogin[];
  auditAnalytics: AuditAnalyticsPayload | null;
  loading: boolean;
  error: string;
  flash: FlashState;
  deleteBusyId: string;
  maintEnabled: boolean;
  maintMsg: string;
  maintDraftMsg: string;
  maintOpen: boolean;
  maintBusy: boolean;
  maintError: string;
  ipOpen: boolean;
  ipBusy: boolean;
  ipError: string;
  newCidr: string;
  newDesc: string;
};

export type AdminSecurityPatch =
  | Partial<AdminSecurityState>
  | ((current: AdminSecurityState) => Partial<AdminSecurityState>);

export function adminSecurityReducer(
  state: AdminSecurityState,
  patch: AdminSecurityPatch,
): AdminSecurityState {
  return {
    ...state,
    ...(typeof patch === "function" ? patch(state) : patch),
  };
}

export function createAdminSecurityFieldPatch<K extends keyof AdminSecurityState>(
  field: K,
  value: SetStateAction<AdminSecurityState[K]>,
): AdminSecurityPatch {
  return (current) => {
    const nextValue =
      typeof value === "function"
        ? (value as (previous: AdminSecurityState[K]) => AdminSecurityState[K])(current[field])
        : value;

    return { [field]: nextValue } as Partial<AdminSecurityState>;
  };
}

export function createInitialAdminSecurityState(): AdminSecurityState {
  return {
    ips: [],
    geo: [],
    auditAnalytics: null,
    loading: true,
    error: "",
    flash: null,
    deleteBusyId: "",
    maintEnabled: false,
    maintMsg: "",
    maintDraftMsg: "",
    maintOpen: false,
    maintBusy: false,
    maintError: "",
    ipOpen: false,
    ipBusy: false,
    ipError: "",
    newCidr: "",
    newDesc: "",
  };
}

export const ADMIN_SECURITY_REALTIME_EVENTS = [
  "security.ip_whitelist_added",
  "security.ip_whitelist_deleted",
  "system_setting.updated",
  "system_setting.maintenance_toggled",
  "session.revoked",
  "session.revoked_all",
  "pending_login.approved",
  "pending_login.rejected",
  "user.unlocked",
  "user.force_password_reset",
  "user.mfa_toggled",
] as const;

export const ROLE_LABEL_KEYS = {
  ceo: "role_ceo",
  ceo_assistant: "role_ceo_assistant",
  patient_manager: "role_patient_manager",
  teamlead_interpreter: "role_teamlead_interpreter",
  interpreter: "role_interpreter",
  concierge: "role_concierge",
  billing: "role_billing",
  sales: "role_sales",
  it_admin: "role_it_admin",
  patient: "role_patient",
} as const satisfies Partial<Record<string, TranslationKey>>;

const SECURITY_REASON_LABEL_KEYS = {
  token_theft: "security_reason_token_theft",
  login_blocked: "security_reason_login_blocked",
  login_failure: "security_reason_login_failure",
  revoked_session_refresh: "security_reason_revoked_session_refresh",
  executive_access: "security_reason_executive_access",
  off_hours_read: "security_reason_off_hours_read",
} as const satisfies Partial<Record<string, TranslationKey>>;

const LEGACY_SECURITY_REASON_CODES: Record<string, keyof typeof SECURITY_REASON_LABEL_KEYS> = {
  "Refresh token theft detected": "token_theft",
  "Blocked login attempt": "login_blocked",
  "Failed login attempt": "login_failure",
  "Refresh attempted on revoked session family": "revoked_session_refresh",
  "Executive access to sensitive communication surface": "executive_access",
  "Off-hours sensitive read": "off_hours_read",
};

const DEFAULT_MAINTENANCE_MESSAGE = "System maintenance in progress";

export function securityEventRoute(event: Pick<AuditAnalyticsEvent, "method" | "route">): string {
  if (!event.route) return "—";
  return event.method ? `${event.method} ${event.route}` : event.route;
}

export function securityActorName(
  actor: { user_name: string | null; user_role: string | null },
  t: Translations,
): string {
  if (actor.user_name) return actor.user_name;
  return actor.user_role === "patient" ? t.activity_portal_actor : t.security_anonymous;
}

export function securitySessionStatus(isRevoked: boolean, t: Translations): string {
  return isRevoked ? t.uiText.security_session_revoked : t.uiText.security_session_active;
}

export function securityReasonLabel(
  event: Pick<AuditAnalyticsEvent, "reason" | "reason_code">,
  t: Translations,
): string {
  const code = event.reason_code ?? LEGACY_SECURITY_REASON_CODES[event.reason];
  const key = code
    ? SECURITY_REASON_LABEL_KEYS[code as keyof typeof SECURITY_REASON_LABEL_KEYS]
    : undefined;
  return key ? t[key] : event.reason;
}

export function customMaintenanceMessage(message: string): string {
  const trimmed = message.trim();
  return trimmed === DEFAULT_MAINTENANCE_MESSAGE ? "" : trimmed;
}

const IPV4_PART = /^(25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)$/;

function isIpv4(text: string): boolean {
  const parts = text.split(".");
  return parts.length === 4 && parts.every((part) => IPV4_PART.test(part));
}

function isIpv6(text: string): boolean {
  if (!/^[0-9a-fA-F:.]+$/.test(text) || !text.includes(":")) return false;
  try {
    return new URL(`http://[${text}]/`).hostname.length > 2;
  } catch {
    return false;
  }
}

export function isValidIpWhitelistEntry(raw: string): boolean {
  const text = raw.trim();
  const slash = text.indexOf("/");
  const address = slash === -1 ? text : text.slice(0, slash);
  const prefix = slash === -1 ? null : text.slice(slash + 1);
  const v4 = isIpv4(address);
  if (!v4 && !isIpv6(address)) return false;
  if (prefix === null) return true;
  if (!/^\d{1,3}$/.test(prefix)) return false;
  return Number(prefix) <= (v4 ? 32 : 128);
}
