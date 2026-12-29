/**
 * Single source of truth for staff route access (pathname + role/capabilities).
 * See docs/testing/ui-rbac-route-guard-plan_ua.md and
 * docs/role-cabinets-plan-2026-09-20_ua.md (stage 2).
 */

import { capabilitiesFor } from "@/lib/permissions";
import { primaryModuleIds } from "@/lib/role-cabinets";

export const ALL_STAFF_ROLES = [
  "ceo",
  "ceo_assistant",
  "patient_manager",
  "teamlead_interpreter",
  "interpreter",
  "concierge",
  "billing",
  "sales",
  "it_admin",
] as const;

type StaffRole = (typeof ALL_STAFF_ROLES)[number];

const ROLES_CHAT = [
  "ceo",
  "ceo_assistant",
  "patient_manager",
  "teamlead_interpreter",
  "interpreter",
  "concierge",
  "billing",
  "it_admin",
  "sales",
] as const satisfies readonly StaffRole[];

const ROLES_NOTES = ALL_STAFF_ROLES;

// `feedback.view` in docs/backlog/02_rbac-capability-snapshot.md; the page hides
// capture for roles without `feedback.capture`.
const ROLES_FEEDBACK = [
  "ceo",
  "ceo_assistant",
  "patient_manager",
  "teamlead_interpreter",
  "concierge",
] as const satisfies readonly StaffRole[];

const ROLES_REPORTS = [
  "ceo",
  "billing",
] as const satisfies readonly StaffRole[];

const ROLES_CONTRACTS_INVOICES = [
  "ceo",
  "billing",
] as const satisfies readonly StaffRole[];

// Mirrors can_read_invoices on the server; the page itself limits what each role may change.
const ROLES_INVOICES = [
  "ceo",
  "ceo_assistant",
  "patient_manager",
  "billing",
] as const satisfies readonly StaffRole[];

const ROLES_FINANCE_CATALOG = [
  "ceo",
  "billing",
] as const satisfies readonly StaffRole[];

const ROLES_DOCUMENTS = [
  "ceo",
  "concierge",
  "billing",
] as const satisfies readonly StaffRole[];

const ROLES_SOPS = ["ceo", "billing"] as const satisfies readonly StaffRole[];

/** `crates/server/src/routes/appointments.rs` (`list_appointments`) */
const ROLES_APPOINTMENTS = [
  "ceo",
  "patient_manager",
  "teamlead_interpreter",
  "interpreter",
  "concierge",
] as const satisfies readonly StaffRole[];

const ROLES_INTERPRETERS = [
  "ceo",
] as const satisfies readonly StaffRole[];

// Work contacts of the staff (`list_staff_directory` in
// `crates/server/src/routes/users.rs`). The CEO assistant reads them like the
// CEO (owner decision 2026-10-11); the access rules behind the list stay
// CEO-only (`canManageStaffAccess`).
const ROLES_EMPLOYEES = [
  "ceo",
  "ceo_assistant",
  "concierge",
] as const satisfies readonly StaffRole[];
// As the server: the PM manages the catalogue (also on the providers page),
// the CEO assistant reads it (QA 2026-11-12 A-08).
const ROLES_SPECIALIZATIONS = ["ceo", "patient_manager", "ceo_assistant"] as const satisfies readonly StaffRole[];

// CEO has full access by policy — `AuthUser::require_any_role` in
// `crates/server/src/auth/middleware.rs` short-circuits to Ok for Ceo,
// so the frontend guard mirrors that by including "ceo" everywhere.
const ROLES_ADMIN = ["ceo"] as const satisfies readonly StaffRole[];

const ROLES_COMPLIANCE = [
  "ceo",
  "ceo_assistant",
] as const satisfies readonly StaffRole[];

const ROLES_ADMIN_USERS = [
  "ceo",
] as const satisfies readonly StaffRole[];

const ROLES_ADMIN_CUSTOM_FIELDS = [
  "ceo",
] as const satisfies readonly StaffRole[];

const ROLES_TRANSLATION_GLOSSARY = [
  "ceo",
  "ceo_assistant",
  "patient_manager",
  "teamlead_interpreter",
  "interpreter",
  "it_admin",
] as const satisfies readonly StaffRole[];

// Role constants below are aligned with the canonical "list" handler each
// staff workspace page hits on mount. See
// `docs/testing/phase-f-ssot-drift-audit.md` for the cross-reference table.

/** `crates/server/src/routes/leads.rs:114` (`list_leads`) — CEO passes via `require_any_role` bypass. */
const ROLES_LEADS = [
  "ceo",
  "concierge",
] as const satisfies readonly StaffRole[];

/** `crates/server/src/routes/cases.rs:275` (`list_cases`) */
const ROLES_CASES = [
  "ceo",
] as const satisfies readonly StaffRole[];

/** `crates/server/src/routes/orders.rs:157` (`list_orders`) */
const ROLES_ORDERS = [
  "ceo",
  "patient_manager",
  "billing",
] as const satisfies readonly StaffRole[];

/** `crates/server/src/routes/patients.rs:445` (`list_patients`) */
const ROLES_PATIENTS = [
  "ceo",
  "ceo_assistant",
  "patient_manager",
  "billing",
  "teamlead_interpreter",
  "interpreter",
  "concierge",
] as const satisfies readonly StaffRole[];

/** `crates/server/src/routes/providers.rs:132` (`list_providers`) */
const ROLES_PROVIDERS = [
  "ceo",
  "concierge",
  "billing",
] as const satisfies readonly StaffRole[];

/** `crates/server/src/routes/concierge_services.rs:564` (`list_concierge_services`) */
const ROLES_SERVICES = [
  "ceo",
  "concierge",
  "billing",
] as const satisfies readonly StaffRole[];

const ROLES_TASK_MANAGER = [
  "ceo",
  "ceo_assistant",
  "patient_manager",
  "sales",
  "concierge",
  "billing",
  "teamlead_interpreter",
  "interpreter",
] as const satisfies readonly StaffRole[];

const ROLES_PROJECTS = ROLES_TASK_MANAGER;

const ROLES_FILES = ROLES_TASK_MANAGER;

type RouteRule = {
  id: string;
  match: "exact" | "prefix";
  path: string;
  /** Fallback when the rule carries no capability. */
  roles: readonly string[];
  /**
   * Capability (or any-of list) that opens the route; evaluated against the
   * user's capabilities from `/me`, or the role mirror in `@/lib/permissions`.
   */
  capability?: string | readonly string[];
  /**
   * Roles that never get this route (nor its menu entry), whatever capability
   * they hold: a page that is always empty for them. Navigation only; the
   * server keeps its own rights.
   */
  excludedRoles?: readonly StaffRole[];
  nav?: {
    section: StaffNavSection;
    labelKey: string;
    after?: string;
    /** Shown only when the signed-in user has this property (see `StaffNavContext`). */
    requires?: keyof StaffNavContext;
    /** Hidden when the user may open the route rule with this id (no duplicate entries). */
    unlessAllowed?: string;
  };
};

/**
 * Per-user facts from `/me` that decide whether a nav entry is shown beyond
 * role and capabilities (a linked personnel file). They only hide or show the
 * entry; the server checks ownership.
 */
export type StaffNavContext = {
  hasPersonnelFile?: boolean;
  /** `video_calls_enabled` from `/me`, and not the native app. */
  videoCallsEnabled?: boolean;
};

export type StaffNavSection =
  | "main"
  | "crm"
  | "medicine"
  | "accounting"
  | "security"
  | "dsgvo"
  | "admin";
/**
 * The groups of the patient portal menu: the same ones as the rail of the
 * staff patient card (owner 2026-11-28). An entry without a group stands
 * below them, without a heading.
 */
export type PatientPortalNavGroup = "patient" | "medicine" | "coordination" | "finance";
export const PATIENT_PORTAL_NAV_GROUPS: readonly { id: PatientPortalNavGroup; labelKey: string }[] = [
  { id: "patient", labelKey: "nav_portal_group_patient" },
  { id: "medicine", labelKey: "nav_medicine" },
  { id: "coordination", labelKey: "nav_portal_group_coordination" },
  { id: "finance", labelKey: "nav_portal_group_finance" },
];
export type PatientPortalNavItem = {
  id: string;
  to: string;
  labelKey: string;
  group?: PatientPortalNavGroup;
  /** A page of the portal that has no menu entry: reached from the overview and from notifications. */
  hidden?: boolean;
  /** Pages without a menu entry that this entry stands for: it is highlighted there too. */
  alsoActiveOn?: readonly string[];
};
export type StaffNavItem = {
  id: string;
  to: string;
  labelKey: string;
  section: StaffNavSection;
  after?: string;
};

function pathMatches(pathname: string, rule: RouteRule): boolean {
  if (rule.match === "exact") {
    return pathname === rule.path;
  }
  return pathname === rule.path || pathname.startsWith(`${rule.path}/`);
}

/**
 * More specific rules must appear earlier than broader prefixes.
 */
const STAFF_ROUTE_RULES: RouteRule[] = [
  {
    id: "concierge",
    match: "exact",
    path: "/concierge",
    roles: ROLES_TASK_MANAGER,
    capability: "tasks.use",
  },
  {
    id: "task-manager",
    match: "exact",
    path: "/task-manager",
    roles: ROLES_TASK_MANAGER,
    capability: "tasks.use",
    nav: { section: "main", labelKey: "nav_task_manager" },
  },
  {
    id: "projects",
    match: "exact",
    path: "/projects",
    roles: ROLES_PROJECTS,
    capability: "tasks.use",
    nav: { section: "main", labelKey: "nav_projects", after: "task-manager" },
  },
  // Administration in three groups: access and security, DSGVO, system.
  // Keep the order in sync with the nav test.
  {
    id: "admin/users",
    match: "prefix",
    path: "/admin/users",
    roles: ROLES_ADMIN_USERS,
    capability: "users.view",
    nav: { section: "security", labelKey: "nav_users_roles" },
  },
  {
    id: "admin/access",
    match: "prefix",
    path: "/admin/access",
    roles: ROLES_ADMIN,
    capability: "admin.security",
    nav: { section: "security", labelKey: "nav_access_matrix" },
  },
  {
    id: "admin/security",
    match: "prefix",
    path: "/admin/security",
    roles: ROLES_ADMIN,
    capability: "admin.security",
    nav: { section: "security", labelKey: "nav_security" },
  },
  {
    id: "account",
    match: "exact",
    path: "/account",
    roles: ALL_STAFF_ROLES,
    nav: { section: "security", labelKey: "nav_account" },
  },
  // Own personnel file: every staff user may open the page (the server answers
  // 404 without a linked file); the nav entry needs a linked file.
  {
    id: "my-personnel-file",
    match: "exact",
    path: "/my-personnel-file",
    roles: ALL_STAFF_ROLES,
    nav: {
      section: "security",
      labelKey: "nav_my_personnel_file",
      after: "account",
      requires: "hasPersonnelFile",
    },
  },
  // Alias of the two-factor section on /account; kept for old links, no nav item.
  {
    id: "security/two-factor",
    match: "exact",
    path: "/security/two-factor",
    roles: ALL_STAFF_ROLES,
  },
  {
    id: "admin/compliance",
    match: "prefix",
    path: "/admin/compliance",
    roles: ROLES_COMPLIANCE,
    // `compliance.view`: the read-only DSGVO register of the CEO Assistant (QA B3-11).
    capability: ["admin.compliance", "compliance.view"],
    nav: { section: "dsgvo", labelKey: "nav_compliance" },
  },
  // EU sanctions list screening, CEO only (docs/architecture/sanctions-screening_ua.md).
  {
    id: "sanctions",
    match: "prefix",
    path: "/sanctions",
    roles: ["ceo"],
    capability: "sanctions.review",
    nav: { section: "dsgvo", labelKey: "nav_sanctions", after: "admin/compliance" },
  },
  {
    id: "incidents",
    match: "exact",
    path: "/incidents",
    roles: ALL_STAFF_ROLES,
    nav: { section: "dsgvo", labelKey: "nav_incident_report" },
  },
  {
    id: "admin/activity",
    match: "prefix",
    path: "/admin/activity",
    roles: ROLES_ADMIN,
    capability: "admin.activity",
    nav: { section: "admin", labelKey: "nav_activity" },
  },
  {
    id: "admin/health",
    match: "prefix",
    path: "/admin/health",
    roles: ROLES_ADMIN,
    capability: "admin.health",
    nav: { section: "admin", labelKey: "nav_health" },
  },
  {
    id: "admin/settings",
    match: "prefix",
    path: "/admin/settings",
    roles: ROLES_ADMIN,
    capability: "admin.settings",
    nav: { section: "admin", labelKey: "settings_title" },
  },
  {
    id: "admin/signatures",
    match: "prefix",
    path: "/admin/signatures",
    roles: ["ceo", "it_admin"],
    capability: "admin.signatures",
    // No menu item: the old address forwards to the API connections page.
  },
  // The one menu item for external services (owner decision 2026-10-05): a
  // tab per service. The signature provider is its first tab, hence the same
  // roles and capability.
  {
    id: "admin/api-connections",
    match: "prefix",
    path: "/admin/api-connections",
    roles: ["ceo", "it_admin"],
    capability: "admin.signatures",
    nav: { section: "admin", labelKey: "nav_api_connections" },
  },
  // Notification channels are hidden (owner decision 2026-11-12): e-mail goes
  // through the mail provider and no channel delivery is built. No menu item and no
  // role opens the page, so the address leads back to the dashboard; the
  // server endpoints and stored channels stay as they are.
  {
    id: "admin/notifications",
    match: "prefix",
    path: "/admin/notifications",
    roles: [],
  },
  {
    id: "admin/announcements",
    match: "prefix",
    path: "/admin/announcements",
    roles: ROLES_ADMIN,
    capability: "admin.announcements",
    nav: { section: "admin", labelKey: "nav_announcements" },
  },
  {
    id: "admin/custom-fields",
    match: "prefix",
    path: "/admin/custom-fields",
    roles: ROLES_ADMIN_CUSTOM_FIELDS,
    capability: "admin.custom_fields",
    nav: { section: "admin", labelKey: "nav_custom_fields" },
  },
  {
    id: "admin/datev",
    match: "prefix",
    path: "/admin/datev",
    roles: ROLES_ADMIN,
    capability: ["datev.admin", "datev.read"],
    nav: { section: "accounting", labelKey: "nav_datev", after: "finance-catalog" },
  },
  // Personnel files (§ 8 BVV), see docs/personnel-files-plan-2026-09-30_ua.md.
  {
    id: "personnel",
    match: "prefix",
    path: "/personnel",
    roles: ["ceo"],
    capability: "personnel.view",
    nav: { section: "accounting", labelKey: "nav_personnel", after: "admin/datev" },
  },
  {
    id: "admin/translation-glossary",
    match: "prefix",
    path: "/admin/translation-glossary",
    roles: ROLES_TRANSLATION_GLOSSARY,
    nav: { section: "main", labelKey: "nav_translation_glossary", after: "sops" },
  },
  { id: "admin", match: "prefix", path: "/admin", roles: ROLES_ADMIN },
  {
    id: "appointments",
    match: "prefix",
    path: "/appointments",
    roles: ROLES_APPOINTMENTS,
    capability: "appointments.view",
    nav: { section: "medicine", labelKey: "appointments_title" },
  },
  {
    id: "employees",
    match: "exact",
    path: "/employees",
    roles: ROLES_EMPLOYEES,
    nav: { section: "medicine", labelKey: "nav_interpreters" },
  },
  // The team list of the teamlead (and the PM, `interpreters.view`); the CEO
  // reaches the same people through "employees" (QA E-34).
  {
    id: "interpreters",
    match: "prefix",
    path: "/interpreters",
    roles: ROLES_INTERPRETERS,
    capability: "interpreters.view",
    nav: {
      section: "medicine",
      labelKey: "nav_interpreters",
      after: "appointments",
      unlessAllowed: "employees",
    },
  },
  {
    id: "specializations",
    match: "exact",
    path: "/specializations",
    roles: ROLES_SPECIALIZATIONS,
    nav: {
      section: "medicine",
      labelKey: "nav_specializations",
      after: "employees",
    },
  },
  {
    id: "medications",
    match: "exact",
    path: "/medications",
    roles: ["ceo"],
    nav: { section: "medicine", labelKey: "nav_medications", after: "specializations" },
  },
  {
    id: "chat",
    match: "exact",
    path: "/chat",
    roles: ROLES_CHAT,
    capability: "chat.use",
    nav: { section: "main", labelKey: "nav_chat" },
  },
  {
    id: "video-calls",
    match: "exact",
    path: "/video-calls",
    roles: ROLES_CHAT,
    capability: "video_calls.use",
    nav: { section: "main", labelKey: "nav_video_calls", after: "chat", requires: "videoCallsEnabled" },
  },
  {
    id: "notes",
    match: "exact",
    path: "/notes",
    roles: ROLES_NOTES,
    nav: { section: "main", labelKey: "nav_notes", after: "chat" },
  },
  {
    id: "feedback",
    match: "exact",
    path: "/feedback",
    roles: ROLES_FEEDBACK,
    capability: "feedback.view",
    nav: { section: "main", labelKey: "nav_feedback" },
  },
  {
    id: "reports",
    match: "exact",
    path: "/reports",
    roles: ROLES_REPORTS,
    capability: "reports.view",
    nav: { section: "main", labelKey: "nav_reports" },
  },
  {
    id: "hotel-statistics",
    match: "exact",
    path: "/reports/hotels",
    roles: ["ceo", "ceo_assistant", "billing", "patient_manager", "concierge"],
    capability: "hotels.view",
  },
  {
    id: "hotels",
    match: "exact",
    path: "/hotels",
    roles: ["ceo", "ceo_assistant", "billing", "patient_manager", "concierge"],
    capability: "hotels.view",
    nav: { section: "crm", labelKey: "nav_hotels", after: "providers" },
  },
  {
    id: "recommendations",
    match: "exact",
    path: "/recommendations",
    roles: ["ceo"],
  },
  {
    id: "leads",
    match: "exact",
    path: "/leads",
    roles: ROLES_LEADS,
    capability: "leads.view",
    nav: { section: "crm", labelKey: "leads_title" },
  },
  {
    // The client's form filled in by staff from the wizard (owner 2026-10-29).
    id: "leads/client-form",
    match: "prefix",
    // After the exact "/leads": matches "/leads/{id}/client-form".
    path: "/leads",
    roles: ROLES_LEADS,
    capability: "leads.edit",
  },
  {
    // The patient list. The interpreter team lead has no list and no menu item
    // (owner 2026-11-11: it is empty for the role); the role reads its
    // assigned patients through the appointments.
    id: "patients",
    match: "exact",
    path: "/patients",
    roles: ROLES_PATIENTS,
    capability: "patients.view",
    excludedRoles: ["teamlead_interpreter"],
    nav: { section: "crm", labelKey: "patients_title" },
  },
  {
    // A patient record, e.g. opened from an appointment's patient tile (the
    // server decides per patient, `can_open_patient`).
    id: "patients/record",
    match: "prefix",
    path: "/patients",
    roles: ROLES_PATIENTS,
    capability: "patients.view",
  },
  {
    id: "orders",
    match: "prefix",
    path: "/orders",
    roles: ROLES_ORDERS,
    capability: "orders.view",
    nav: { section: "crm", labelKey: "orders_title" },
  },
  {
    id: "contracts",
    match: "exact",
    path: "/contracts",
    roles: ROLES_CONTRACTS_INVOICES,
    capability: "contracts.view",
    nav: { section: "crm", labelKey: "nav_contracts" },
  },
  {
    id: "providers",
    match: "prefix",
    path: "/providers",
    roles: ROLES_PROVIDERS,
    capability: "providers.view",
    nav: { section: "crm", labelKey: "nav_providers" },
  },
  {
    id: "services",
    match: "exact",
    path: "/services",
    roles: ROLES_SERVICES,
    capability: "services.view",
    // The page title's name (QA C-24); the patient portal's item stays "Каталог сервисов".
    nav: { section: "crm", labelKey: "staff_services_title" },
  },
  {
    id: "documents",
    match: "prefix",
    path: "/documents",
    roles: ROLES_DOCUMENTS,
    capability: "documents.view",
    nav: { section: "crm", labelKey: "nav_documents" },
  },
  {
    // Medical images are for the CEO alone (owner 2026-12-23): by role, no capability opens them.
    id: "imaging",
    match: "exact",
    path: "/imaging-studies",
    roles: ROLES_ADMIN,
    nav: { section: "crm", labelKey: "nav_my_imaging" },
  },
  {
    id: "files",
    match: "exact",
    path: "/files",
    roles: ROLES_FILES,
    capability: "tasks.use",
    nav: { section: "crm", labelKey: "nav_files", after: "documents" },
  },
  {
    id: "invoices",
    match: "exact",
    path: "/invoices",
    roles: ROLES_INVOICES,
    capability: "invoices.view",
    nav: { section: "accounting", labelKey: "nav_invoices" },
  },
  {
    id: "company-finance",
    match: "exact",
    path: "/company-finance",
    roles: ROLES_REPORTS,
    capability: "company_finance.view",
    nav: {
      section: "accounting",
      labelKey: "nav_company_finance",
      after: "invoices",
    },
  },
  {
    id: "finance-catalog",
    match: "exact",
    path: "/finance-catalog",
    roles: ROLES_FINANCE_CATALOG,
    capability: "company_finance.view",
    nav: { section: "accounting", labelKey: "nav_finance_catalog" },
  },
  {
    id: "cases",
    match: "prefix",
    path: "/cases",
    roles: ROLES_CASES,
  },
  {
    id: "sops",
    match: "exact",
    path: "/sops",
    roles: ROLES_SOPS,
    capability: "sops.view",
    nav: { section: "main", labelKey: "nav_learning" },
  },
  {
    id: "privacy",
    match: "exact",
    path: "/privacy",
    roles: ["ceo"],
  },
  // The link of a video call invitation: every signed-in role (the server
  // decides whether the person is in the call).
  {
    id: "call",
    match: "prefix",
    path: "/call",
    roles: ALL_STAFF_ROLES,
  },
  {
    id: "dashboard",
    match: "exact",
    path: "/",
    roles: ALL_STAFF_ROLES,
    nav: { section: "main", labelKey: "nav_dashboard" },
  },
];

// The entry a page without its own entry is reached from stays highlighted there (QA 2026-12-08, T6-18).
const PATIENT_PORTAL_NAV_ITEMS: readonly PatientPortalNavItem[] = [
  { id: "dashboard", to: "/", labelKey: "nav_portal_overview", group: "patient", alsoActiveOn: ["/recommendations", "/notifications"] },
  { id: "documents", to: "/documents", labelKey: "nav_my_documents", group: "patient" },
  // Fewer menu entries (owner 2026-11-28): data protection and the legal notice are
  // reached from the account, subscriptions from the services, notifications from the bell.
  { id: "privacy", to: "/privacy", labelKey: "nav_my_privacy", group: "patient", hidden: true },
  { id: "account", to: "/account", labelKey: "nav_account", group: "patient", alsoActiveOn: ["/privacy", "/legal"] },
  { id: "medical_record", to: "/medical-record", labelKey: "nav_my_medical_record", group: "medicine" },
  { id: "lab_results", to: "/lab-results", labelKey: "nav_my_lab_results", group: "medicine" },
  { id: "imaging", to: "/imaging", labelKey: "nav_my_imaging", group: "medicine" },
  { id: "appointments", to: "/appointments", labelKey: "nav_my_appointments", group: "medicine" },
  // Recommendations stand on the overview (owner 2026-11-28); the page stays for the links to it.
  { id: "recommendations", to: "/recommendations", labelKey: "nav_my_recommendations", group: "medicine", hidden: true },
  { id: "services", to: "/services", labelKey: "nav_my_services", group: "coordination", alsoActiveOn: ["/subscriptions"] },
  { id: "subscriptions", to: "/subscriptions", labelKey: "nav_my_subscriptions", group: "coordination", hidden: true },
  { id: "chat", to: "/chat", labelKey: "nav_chat", group: "coordination" },
  { id: "notifications", to: "/notifications", labelKey: "nav_my_notifications", group: "coordination", hidden: true },
  { id: "feedback", to: "/feedback", labelKey: "nav_my_feedback", group: "coordination" },
  { id: "invoices", to: "/invoices", labelKey: "nav_my_invoices", group: "finance" },
  { id: "legal", to: "/legal", labelKey: "nav_legal_notice", hidden: true },
] as const;

const STAFF_ROUTE_ROLE_SETS = new Map(
  STAFF_ROUTE_RULES.map((rule) => [rule.id, new Set(rule.roles)]),
);

/**
 * Whether `role` (with `capabilities` from `/me`, or the role mirror when
 * absent) may use `rule`: the capability decides when the rule has one, the
 * role list otherwise.
 */
function ruleAllows(
  rule: RouteRule,
  role: string,
  hasCapability: (capability: string) => boolean,
): boolean {
  if ((rule.excludedRoles as readonly string[] | undefined)?.includes(role)) {
    return false;
  }
  if (rule.capability === undefined) {
    return STAFF_ROUTE_ROLE_SETS.get(rule.id)?.has(role) ?? false;
  }
  return typeof rule.capability === "string"
    ? hasCapability(rule.capability)
    : rule.capability.some(hasCapability);
}

function normalizePathname(pathname: string): string {
  const base = pathname.split("?")[0] ?? "/";
  if (base === "") {
    return "/";
  }
  return base.startsWith("/") ? base : `/${base}`;
}

/** `/call/<id>`: the link of a video call, open to every signed-in login. */
function isCallLinkPath(p: string): boolean {
  return /^\/call\/[^/]+$/.test(p);
}

/**
 * Whether a patient may open this pathname inside the portal shell.
 * Query string is ignored; only mounted portal routes are allowed.
 */
/** A patient who also fills in a request (e.g. as a parent) gets it after the dashboard. */
const PATIENT_LEAD_REQUEST_ITEM: PatientPortalNavItem = {
  id: "lead_request",
  to: "/request",
  labelKey: "nav_my_request",
  group: "patient",
};

/**
 * Legacy bookmark. The form is now a step of "Your request" (owner 2026-10-15).
 */
const TRUSTED_PERSONS_ITEM: PatientPortalNavItem = {
  id: "trusted_persons",
  to: "/trusted-persons",
  labelKey: "nav_trusted_persons",
};

export function canAccessPatientPortalRoute(pathname: string): boolean {
  const p = normalizePathname(pathname);
  return (
    isCallLinkPath(p) ||
    p === PATIENT_LEAD_REQUEST_ITEM.to ||
    p === TRUSTED_PERSONS_ITEM.to ||
    PATIENT_PORTAL_NAV_ITEMS.some((item) => item.to === p)
  );
}

/** Whether `pathname` is one of the pages without a menu entry that `item` stands for. */
export function portalNavItemAlsoActive(item: Pick<PatientPortalNavItem, "alsoActiveOn">, pathname: string): boolean {
  const p = normalizePathname(pathname).replace(/\/+$/, "") || "/";
  return (item.alsoActiveOn ?? []).some((path) => p === path || p.startsWith(`${path}/`));
}

export function listPatientPortalNavItems(options: { leadRequests?: boolean } = {}): PatientPortalNavItem[] {
  const items = PATIENT_PORTAL_NAV_ITEMS.filter((item) => !item.hidden);
  if (!options.leadRequests) return items;
  const [dashboard, ...rest] = items;
  return [dashboard, PATIENT_LEAD_REQUEST_ITEM, ...rest];
}

/**
 * Lead cabinet (owner decision 2026-10-03): a patient login that reaches only
 * requests (`/me.portal_mode === "lead"`) sees the request page,
 * the account and the legal notice — nothing else of the
 * patient portal. The server enforces the same (`lead_portal_only`).
 */
const LEAD_PORTAL_NAV_ITEMS: readonly PatientPortalNavItem[] = [
  { id: "lead_request", to: "/", labelKey: "nav_my_request" },
  { id: "account", to: "/account", labelKey: "nav_account" },
  { id: "legal", to: "/legal", labelKey: "nav_legal_notice" },
] as const;

export function canAccessLeadPortalRoute(pathname: string): boolean {
  const p = normalizePathname(pathname);
  return isCallLinkPath(p) || p === PATIENT_LEAD_REQUEST_ITEM.to || p === TRUSTED_PERSONS_ITEM.to || LEAD_PORTAL_NAV_ITEMS.some((item) => item.to === p);
}

export function listLeadPortalNavItems(): PatientPortalNavItem[] {
  return [...LEAD_PORTAL_NAV_ITEMS];
}

/** The login is in the lead cabinet: decided by the server flag, never guessed. */
export function isLeadPortalUser(
  user: { role?: string | null; portal_mode?: string | null } | null | undefined,
): boolean {
  return user?.role === "patient" && user.portal_mode === "lead";
}

/**
 * Whether a logged-in staff user may open this pathname. Pass the user's
 * `capabilities` from `/me` when available; otherwise the role mirror in
 * `@/lib/permissions` is used.
 */
export function canAccessStaffRoute(
  role: string,
  pathname: string,
  capabilities?: readonly string[] | null,
): boolean {
  if (role === "patient") {
    return false;
  }
  if (!(ALL_STAFF_ROLES as readonly string[]).includes(role)) {
    return false;
  }
  const p = normalizePathname(pathname);
  for (const rule of STAFF_ROUTE_RULES) {
    if (!pathMatches(p, rule)) {
      continue;
    }
    const held = capabilitiesFor(role, capabilities);
    return ruleAllows(rule, role, (capability) => held.includes(capability));
  }
  return false;
}

/**
 * Whether `pathname` is an address of the app at all (a staff, patient-portal
 * or lead-cabinet page), whoever may open it. An unknown address shows the
 * 404 page inside the shell; a known one the user may not open still leads to
 * the home page (QA 2026-11-12, B S3-3).
 */
export function isKnownAppPath(pathname: string): boolean {
  const p = normalizePathname(pathname);
  return (
    STAFF_ROUTE_RULES.some((rule) => pathMatches(p, rule)) ||
    canAccessPatientPortalRoute(p) ||
    canAccessLeadPortalRoute(p)
  );
}

/**
 * The catalog key of the page's name for the browser tab: the menu entry of
 * the address (a record page takes its list's entry). `null`: no named page.
 */
export function pageLabelKeyForPath(
  pathname: string,
  portal: "staff" | "patient" | "lead" = "staff",
): { id: string; labelKey: string } | null {
  const p = normalizePathname(pathname);
  if (portal !== "staff") {
    const items = portal === "lead"
      ? [...LEAD_PORTAL_NAV_ITEMS, PATIENT_LEAD_REQUEST_ITEM, TRUSTED_PERSONS_ITEM]
      : [...PATIENT_PORTAL_NAV_ITEMS, PATIENT_LEAD_REQUEST_ITEM, TRUSTED_PERSONS_ITEM];
    const item = items.find((candidate) => candidate.to === p);
    return item ? { id: item.id, labelKey: item.labelKey } : null;
  }
  const list = `/${p.split("/")[1] ?? ""}`;
  for (const candidate of p === list ? [p] : [p, list]) {
    const rule = STAFF_ROUTE_RULES.find((entry) => entry.nav && pathMatches(candidate, entry));
    if (rule?.nav) return { id: rule.id, labelKey: rule.nav.labelKey };
  }
  return null;
}

export type StaffRouteRulePeek = {
  id: string;
  roles: readonly string[];
};

/**
 * First matching staff route rule for `pathname` (query string ignored).
 * Used by tests to assert `canAccessStaffRoute` stays aligned with `STAFF_ROUTE_RULES`.
 */
export function peekStaffRouteRule(pathname: string): StaffRouteRulePeek | null {
  const p = normalizePathname(pathname);
  for (const rule of STAFF_ROUTE_RULES) {
    if (pathMatches(p, rule)) {
      return { id: rule.id, roles: rule.roles };
    }
  }
  return null;
}

/**
 * Returns `href` when the current role may open that path; otherwise `/`.
 */
export function staffHrefIfAllowed(
  role: string,
  href: string,
  capabilities?: readonly string[] | null,
): string {
  const pathname = normalizePathname(href);
  if (role === "patient") {
    return canAccessPatientPortalRoute(pathname) ? href : "/";
  }
  if (!canAccessStaffRoute(role, pathname, capabilities)) {
    return "/";
  }
  return href;
}

export function listStaffNavItems(
  role: string,
  capabilities?: readonly string[] | null,
  context: StaffNavContext = {},
): StaffNavItem[] {
  if (role === "patient") {
    return [];
  }
  if (!(ALL_STAFF_ROLES as readonly string[]).includes(role)) {
    return [];
  }
  const items: StaffNavItem[] = [];
  const held = new Set(capabilitiesFor(role, capabilities));
  const hasCapability = (capability: string) => held.has(capability);
  for (const rule of STAFF_ROUTE_RULES) {
    if (!rule.nav || !ruleAllows(rule, role, hasCapability)) {
      continue;
    }
    if (rule.nav.requires && !context[rule.nav.requires]) {
      continue;
    }
    const unlessAllowed = rule.nav.unlessAllowed;
    if (unlessAllowed) {
      const other = STAFF_ROUTE_RULES.find((candidate) => candidate.id === unlessAllowed);
      if (other && ruleAllows(other, role, hasCapability)) {
        continue;
      }
    }
    items.push({
      id: rule.id,
      to: rule.path,
      labelKey: rule.nav.labelKey,
      section: rule.nav.section,
      after: rule.nav.after,
    });
  }

  const ordered: StaffNavItem[] = [];
  const pending = new Map<string, StaffNavItem[]>();
  const append = (item: StaffNavItem) => {
    ordered.push(item);
    for (const dependent of pending.get(item.id) ?? []) {
      append(dependent);
    }
    pending.delete(item.id);
  };

  for (const item of items) {
    if (item.after && !ordered.some((candidate) => candidate.id === item.after)) {
      pending.set(item.after, [...(pending.get(item.after) ?? []), item]);
      continue;
    }
    append(item);
  }
  for (const deferred of pending.values()) {
    deferred.forEach(append);
  }
  return orderPrimaryModulesFirst(role, ordered);
}

/**
 * Puts the role's primary cabinet modules first, in cabinet order (see
 * `@/lib/role-cabinets`), and keeps everything else in rule order. The nav
 * panel groups by section, so within each section the primary modules lead.
 */
function orderPrimaryModulesFirst(role: string, items: StaffNavItem[]): StaffNavItem[] {
  const primary = primaryModuleIds(role);
  if (primary.length === 0) {
    return items;
  }
  const rank = (item: StaffNavItem) => {
    const index = primary.indexOf(item.id);
    return index === -1 ? primary.length : index;
  };
  return [...items].sort((a, b) => rank(a) - rank(b));
}
