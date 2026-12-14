import { hasCapability, type Capability } from "@/lib/permissions";

export type RoleCabinetModule = {
  id: string;
  to: string;
  labelKey: string;
  capability: Capability;
};

const define = (
  id: string,
  to: string,
  labelKey: string,
  capability: Capability,
): RoleCabinetModule => ({ id, to, labelKey, capability });

const PATIENTS = define("patients", "/patients", "patients_title", "patients.view");
const LEADS = define("leads", "/leads", "leads_title", "leads.view");
const ORDERS = define("orders", "/orders", "orders_title", "orders.view");
const CONTRACTS = define("contracts", "/contracts", "nav_contracts", "contracts.view");
const INVOICES = define("invoices", "/invoices", "nav_invoices", "invoices.view");
const COMPANY_FINANCE = define(
  "company-finance",
  "/company-finance",
  "nav_company_finance",
  "company_finance.view",
);
const SERVICES = define("services", "/services", "staff_services_title", "services.view");
const HOTELS = define("hotels", "/hotels", "nav_hotels", "hotels.view");
const APPOINTMENTS = define(
  "appointments",
  "/appointments",
  "appointments_title",
  "appointments.view",
);
const PROVIDERS = define("providers", "/providers", "nav_providers", "providers.view");
const REPORTS = define("reports", "/reports", "nav_reports", "reports.view");
const CHAT = define("chat", "/chat", "nav_chat", "chat.use");
const TASK_MANAGER = define("task-manager", "/task-manager", "nav_task_manager", "tasks.use");
const DOCUMENTS = define("documents", "/documents", "nav_documents", "documents.view");
const INTERPRETERS = define(
  "interpreters",
  "/interpreters",
  "nav_interpreters",
  "interpreters.view",
);
const HOURS = define(
  "hours",
  "/appointments?focus=reports",
  "cabinet_module_hours",
  "interpreters.hours.submit",
);
const USERS = define("admin/users", "/admin/users", "nav_users_roles", "users.view");
const SECURITY = define("admin/security", "/admin/security", "nav_security", "admin.security");
const SETTINGS = define("admin/settings", "/admin/settings", "settings_title", "admin.settings");
const ACTIVITY = define("admin/activity", "/admin/activity", "nav_activity", "admin.activity");
const HEALTH = define("admin/health", "/admin/health", "nav_health", "admin.health");
const API_CONNECTIONS = define(
  "admin/api-connections",
  "/admin/api-connections",
  "nav_api_connections",
  "admin.signatures",
);
const DATEV = define("admin/datev", "/admin/datev", "nav_datev", "datev.admin");
const INCIDENTS = define("incidents", "/incidents", "nav_incident_report", "incidents.manage");

export const ROLE_PRIMARY_MODULES: Readonly<Record<string, readonly RoleCabinetModule[]>> = {
  ceo: [],
  billing: [INVOICES, ORDERS, COMPANY_FINANCE, CONTRACTS],
  concierge: [SERVICES, HOTELS, APPOINTMENTS, LEADS],
  patient_manager: [PATIENTS, LEADS, ORDERS, CONTRACTS],
  sales: [LEADS, PROVIDERS, REPORTS, CHAT],
  ceo_assistant: [TASK_MANAGER, APPOINTMENTS, PATIENTS, REPORTS],
  teamlead_interpreter: [APPOINTMENTS, INTERPRETERS, DOCUMENTS, TASK_MANAGER],
  interpreter: [APPOINTMENTS, DOCUMENTS, TASK_MANAGER, HOURS],
  it_admin: [USERS, SECURITY, SETTINGS, ACTIVITY, HEALTH, API_CONNECTIONS, DATEV, INCIDENTS],
};

export function primaryModulesFor(
  role: string,
  capabilities?: readonly string[] | null,
): RoleCabinetModule[] {
  const holder = { role, capabilities };
  return (ROLE_PRIMARY_MODULES[role] ?? []).filter((item) =>
    hasCapability(holder, item.capability),
  );
}

export function primaryModuleIds(role: string): readonly string[] {
  return (ROLE_PRIMARY_MODULES[role] ?? []).map((item) => item.id);
}
