const METRIC_ROUTES: Record<string, string> = {
  active_patients: "/patients",
  active_orders: "/orders?status=active",
  appointments_next_7d: "/appointments",
  completed_appointments_30d: "/appointments",
  upcoming_hours_30d: "/appointments",
  team_size: "/interpreters",
  pending_reports: "/appointments?focus=reports",
  approved_hours_30d: "/appointments?focus=reports",
  open_tasks: "/task-manager",
  overdue_tasks: "/task-manager?timing=overdue",
  open_checklist_items: "/task-manager",
  active_services: "/services",
  completed_services_30d: "/services",
  ready_for_billing: "/services",
  portal_requests_30d: "/services",
  qualified_leads: "/leads?status=qualified",
  new_leads_30d: "/leads?archived=true&created_within_days=30",
  qualified_leads_30d: "/leads?status=qualified&status_within_days=30",
  converted_leads_30d: "/leads?status=converted&status_within_days=30",
  lead_to_patient_conversion_rate_pct: "/leads?status=converted&status_within_days=90",
  outstanding_receivables_total: "/company-finance",
  open_advance_requests_total: "/invoices?open_advances=1",
  overdue_invoice_count: "/invoices?status=overdue",
  invoices_30d: "/invoices?created_within_days=30",
  active_sessions: "/admin/health",
  locked_accounts: "/admin/users",
  pending_logins: "/admin/health",
  failed_logins_24h: "/admin/activity",
  blocked_logins_24h: "/admin/activity",
  active_users: "/admin/users",
  db_active_connections: "/admin/health",
  audit_events_24h: "/admin/activity",
};

const ROLE_METRIC_ROUTES: Record<string, Record<string, string>> = {
  patient_manager: { active_orders: "/orders?status=active&assigned=me" },
};

export function metricRoute(role: string, key: string): string | undefined {
  return ROLE_METRIC_ROUTES[role]?.[key] ?? METRIC_ROUTES[key];
}
