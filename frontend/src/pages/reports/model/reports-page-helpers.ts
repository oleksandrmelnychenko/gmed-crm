import { countryNameForDisplay } from "@/components/ui/country-select";
import { agencyServiceNameLabel } from "@/lib/agency-service-labels";
import {
  formatEnumLabelFromKeys,
  formatUnknownValue,
  type Lang,
  type TranslationKey,
  type Translations,
} from "@/lib/i18n";
import type { getRevenueReportsText } from "@/lib/i18n/catalogs/revenue";
import { specializationSummaryForItems } from "@/pages/providers/model/specialization-labels";
import type { ProviderTaxonomyNode, SpecializationItem } from "@/pages/providers/model/types";

export type RevenueReportsText = ReturnType<typeof getRevenueReportsText>;

export type ReportExportSection =
  | "clinics"
  | "countries"
  | "service_types"
  | "medical_providers"
  | "provider_costs"
  | "doctors"
  | "non_medical_providers";

export type ReportSummary = {
  active_patients: number;
  active_orders: number;
  active_clinics: number;
  delivered_service_items: number;
  delivered_service_volume?: string | null;
};

export type ProviderReportTaxonomyFields = {
  taxonomy_node_id?: string | null;
  taxonomy_node_code?: string | null;
  taxonomy_node_name_de?: string | null;
  taxonomy_node_name_ru?: string | null;
};

export type ClinicReportRow = {
  provider_id: string;
  name: string;
  address_city?: string | null;
  address_country?: string | null;
  provider_type: string;
  active_patients_90d: number;
  appointments_90d: number;
  delivered_items: number;
  doctor_count: number;
  feedback_count: number;
  gross_service_volume?: string | null;
  avg_feedback_score?: number | null;
  avg_treatment_score?: number | null;
  avg_doctor_score?: number | null;
  avg_organization_score?: number | null;
  avg_service_score?: number | null;
  avg_infrastructure_score?: number | null;
  avg_price_value_score?: number | null;
  avg_response_hours?: number | null;
  avg_findings_turnaround_hours?: number | null;
  findings_sample_count: number;
  response_sample_count: number;
  open_communication_count: number;
  treatment_success_yes_rate?: number | null;
  treatment_success_partial_rate?: number | null;
  complication_rate?: number | null;
  followup_orders_total: number;
  followup_completed_orders: number;
  followup_completion_rate?: number | null;
} & ProviderReportTaxonomyFields;

export type CountryReportRow = {
  country: string;
  patient_count: number;
  active_orders: number;
  gross_invoiced?: string | null;
};

export type ServiceTypeReportRow = {
  service_type: string;
  item_count: number;
  patient_count: number;
  order_count: number;
  gross_total?: string | null;
};

export type MedicalProviderReportRow = {
  provider_id: string;
  name: string;
  address_city?: string | null;
  address_country?: string | null;
  active_patients_90d: number;
  appointments_90d: number;
  active_orders: number;
  delivered_items: number;
  doctor_count: number;
  gross_service_volume?: string | null;
  doctor_specialties: string[];
  service_focus: string[];
  patient_country_mix: string[];
  last_activity_at?: string | null;
} & ProviderReportTaxonomyFields;

export type TaxonomyPathNode = {
  id: string;
  code: string;
  name_de: string;
  name_ru?: string | null;
};

export type ProviderCostTrendPoint = {
  month: string;
  avg_unit_gross: string | number;
  sample_count: number;
};

export type ProviderCostRow = {
  provider_id: string;
  provider_name: string;
  address_city?: string | null;
  address_country?: string | null;
  service_label: string;
  sample_count: number;
  first_recorded_at?: string | null;
  last_recorded_at?: string | null;
  earliest_unit_gross?: string | null;
  latest_unit_gross?: string | null;
  avg_unit_gross?: string | null;
  min_unit_gross?: string | null;
  max_unit_gross?: string | null;
  change_pct?: number | null;
  trend_points: ProviderCostTrendPoint[];
} & ProviderReportTaxonomyFields;

export type DoctorReportRow = {
  doctor_id: string;
  provider_id: string;
  name: string;
  title?: string | null;
  fachbereich?: string | null;
  specializations?: SpecializationItem[];
  provider_name: string;
  address_city?: string | null;
  address_country?: string | null;
  active_patients_90d: number;
  appointments_90d: number;
  active_orders: number;
  delivered_items: number;
  feedback_count: number;
  avg_treatment_score?: number | null;
  avg_doctor_score?: number | null;
  avg_organization_score?: number | null;
  avg_service_score?: number | null;
  avg_infrastructure_score?: number | null;
  avg_price_value_score?: number | null;
  avg_response_hours?: number | null;
  avg_findings_turnaround_hours?: number | null;
  findings_sample_count: number;
  response_sample_count: number;
  open_communication_count: number;
  treatment_success_yes_rate?: number | null;
  treatment_success_partial_rate?: number | null;
  complication_rate?: number | null;
  followup_orders_total: number;
  followup_completed_orders: number;
  followup_completion_rate?: number | null;
  gross_service_volume?: string | null;
} & ProviderReportTaxonomyFields;

export type NonMedicalProviderReportRow = {
  provider_id: string;
  name: string;
  address_city?: string | null;
  address_country?: string | null;
  taxonomy_node_id?: string | null;
  taxonomy_node_code?: string | null;
  taxonomy_node_name_de?: string | null;
  taxonomy_node_name_ru?: string | null;
  taxonomy_path?: TaxonomyPathNode[];
  taxonomy_path_label?: string | null;
  taxonomy_attributes?: Record<string, unknown> | null;
  internal_rating?: number | null;
  internal_rating_note?: string | null;
  service_count: number;
  active_patients_90d: number;
  appointments_90d: number;
  concierge_requests_90d: number;
  open_concierge_requests: number;
  completed_concierge_requests_90d: number;
  delivered_items: number;
  vendor_count: number;
  service_focus: string[];
  avg_concierge_score?: number | null;
  feedback_count: number;
  gross_service_volume?: string | null;
};

export type ReportsBillingKpis = {
  invoices_30d: number;
  tracked_invoice_count: number;
  overdue_invoice_count: number;
  dunning_rate_pct?: number | null;
  avg_invoice_gross?: number | null;
  avg_service_to_invoice_days?: number | null;
  paid_within_14d_rate_pct?: number | null;
  outstanding_receivables_total?: string | null;
  self_pay_share_pct?: number | null;
  cost_passthrough_share_pct?: number | null;
};

export type ReportsSalesKpis = {
  new_leads_30d: number;
  qualified_leads_30d: number;
  converted_leads_30d: number;
  lead_to_patient_conversion_rate_pct?: number | null;
  active_lead_country_count: number;
  new_partner_clinics_90d: number;
  top_countries: Array<{ country: string | null; label?: string | null; lead_count: number }>;
};

export type ReportsWorkspacePayload = {
  summary: ReportSummary;
  allowed_sections: string[];
  clinics: ClinicReportRow[];
  countries: CountryReportRow[];
  service_types: ServiceTypeReportRow[];
  medical_providers: MedicalProviderReportRow[];
  provider_costs: ProviderCostRow[];
  billing_kpis?: ReportsBillingKpis | null;
  doctors: DoctorReportRow[];
  non_medical_providers: NonMedicalProviderReportRow[];
  sales_kpis?: ReportsSalesKpis | null;
  financial_metrics_visible: boolean;
};

export type ForecastQuotePipelineRow = {
  status: string;
  quote_count: number;
  expiring_next_14d: number;
  gross_total?: string | null;
  weighted_gross?: string | null;
};

export type ForecastCollections = {
  due_next_14d_count: number;
  due_next_14d_total?: string | null;
  overdue_invoice_count: number;
  overdue_open_total?: string | null;
  outstanding_open_total?: string | null;
  workflow_open_count: number;
  payment_plan_count: number;
  escalated_count: number;
  reviews_due_7d: number;
};

export type ForecastFollowup = {
  active_orders: number;
  doctor_followup_open: number;
  followup_1w_due_next_30d: number;
  followup_1m_due_next_30d: number;
  followup_6m_due_next_30d: number;
  package_end_due_next_30d: number;
  results_handoff_pending: number;
  milestones_due_next_30d: number;
};

export type ForecastClinicCapacityRow = {
  provider_id: string;
  name: string;
  address_city?: string | null;
  doctor_count: number;
  appointments_next_30d: number;
  followup_appointments_next_30d: number;
  patients_next_30d: number;
  active_orders_next_30d: number;
};

export type ForecastingPayload = {
  summary: {
    open_quotes: number;
    expiring_quotes_next_14d: number;
    pipeline_gross_total?: string | null;
    weighted_pipeline_gross?: string | null;
    due_next_14d_total?: string | null;
    overdue_open_total?: string | null;
    followup_milestones_next_30d: number;
    appointments_next_30d: number;
  };
  allowed_sections: string[];
  quote_pipeline?: {
    open_quotes: number;
    expiring_next_14d: number;
    gross_total?: string | null;
    weighted_gross?: string | null;
    by_status: ForecastQuotePipelineRow[];
  } | null;
  collections?: ForecastCollections | null;
  followup?: ForecastFollowup | null;
  clinic_capacity?: {
    appointments_next_30d_total: number;
    followup_appointments_next_30d_total: number;
    active_clinics: number;
    clinics: ForecastClinicCapacityRow[];
  } | null;
};

export type ReportDetailState =
  | { kind: "clinic"; row: ClinicReportRow }
  | { kind: "doctor"; row: DoctorReportRow }
  | { kind: "provider_cost"; row: ProviderCostRow }
  | null;

export const REPORT_PANEL_CLASS = "staff-overview-card min-w-0 p-3";

export const REPORT_PROVIDER_TYPE_LABEL_KEYS = {
  medical: "providers_type_medical",
  non_medical: "providers_type_non_medical",
} satisfies Partial<Record<string, TranslationKey>>;

export const REPORTS_REALTIME_EVENTS = [
  "patient.created",
  "patient.updated",
  "patient.activated",
  "patient.deactivated",
  "lead.created",
  "lead.updated",
  "lead.status_changed",
  "lead.converted",
  "lead.failed_resolved",
  "appointment.created",
  "appointment.updated",
  "appointment.status_changed",
  "appointment_checklist.created",
  "appointment_checklist.completed",
  "appointment_request.created",
  "appointment_request.converted",
  "case.created",
  "case.updated",
  "order.created",
  "order.phase_changed",
  "order.debt_management_updated",
  "order.followup_flow_updated",
  "order.external_invoice_created",
  "order.external_invoice_updated",
  "order.external_invoice_overdue",
  "order.leistung_added",
  "order.leistung_approved",
  "invoice.created",
  "invoice.status_changed",
  "invoice.dunning_created",
  "invoice.overdue_marked",
  "document.uploaded",
  "document.generated",
  "document.updated",
  "document.deleted",
  "document.translation_requested",
  "document.translation_updated",
  "feedback.submitted",
  "feedback.reviewed",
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
  "concierge_service.created",
  "concierge_service.updated",
  "concierge_service.cancelled",
  "concierge_service.billing_ready",
  "framework_contract.created",
  "framework_contract.status_changed",
  "quote.created",
  "quote.status_changed",
  "privacy_request.created",
  "privacy_request.reviewed",
  "privacy_request.executed",
  "reminder.created",
  "reminder.completed",
  "task.created",
  "task.status_changed",
  "consent.granted",
  "consent.revoked",
  "workflow_checklist_item.created",
  "workflow_checklist_item.completed",
] as const;

const CONCIERGE_SERVICE_KIND_RE = /^concierge_service_kind\.(.+)$/;

export function reportBackendLabel(
  value: string,
  text: RevenueReportsText,
  translations: Translations,
  resolveServiceKind: (kind: string) => string,
) {
  if (value === "provider_specialty.unknown") return text.common.unknownSpecialty;
  if (value === "order_service.unnamed") return text.common.unnamedService;
  const conciergeKind = value.match(CONCIERGE_SERVICE_KIND_RE)?.[1];
  if (conciergeKind) return resolveServiceKind(conciergeKind);
  return agencyServiceNameLabel(undefined, value, translations);
}

export function reportCountry(value: string | null | undefined, lang: Lang, unknown: string) {
  const text = (value ?? "").trim();
  if (!text || text.toLowerCase() === "unknown") return unknown;
  return countryNameForDisplay(text, lang) || text;
}

export function reportLocation(city: string | null | undefined, country: string | null | undefined, lang: Lang) {
  return [city, country ? countryNameForDisplay(country, lang) || country : null].filter(Boolean).join(", ");
}

export function reportTaxonomyLabel(
  row: ProviderReportTaxonomyFields & { taxonomy_path_label?: string | null },
  fallback: string,
  lang: Lang,
) {
  if (lang === "ru") {
    return row.taxonomy_node_name_ru || row.taxonomy_node_name_de || row.taxonomy_path_label || fallback;
  }
  return row.taxonomy_path_label || row.taxonomy_node_name_de || row.taxonomy_node_name_ru || fallback;
}

export function reportDoctorSpecialtyLabel(
  row: Pick<DoctorReportRow, "fachbereich" | "specializations">,
  lang: Lang,
  fallback: string,
) {
  return specializationSummaryForItems(row.specializations, row.fachbereich, lang, fallback);
}

export function reportTaxonomyLoadError(lang: Lang) {
  return lang === "ru"
    ? "Не удалось загрузить категории провайдеров."
    : "Provider-Kategorien konnten nicht geladen werden.";
}

export function reportSectionLabel(
  section: string,
  text: RevenueReportsText,
  translations: Translations,
) {
  return (
    text.sectionLabels[section as keyof typeof text.sectionLabels] ??
    formatUnknownValue(section, translations)
  );
}

export function reportQuoteStatusLabel(
  status: string,
  text: RevenueReportsText,
  translations: Translations,
) {
  return (
    text.forecast.quoteStatuses[status as keyof typeof text.forecast.quoteStatuses] ??
    formatUnknownValue(status, translations)
  );
}

export function reportProviderTypeLabel(providerType: string, translations: Translations) {
  return formatEnumLabelFromKeys(providerType, REPORT_PROVIDER_TYPE_LABEL_KEYS, translations);
}

export function filterClinicScopedRows<T extends { provider_id: string }>(
  rows: readonly T[] | undefined,
  selectedClinicId: string,
): T[] {
  if (!rows) return [];
  if (!selectedClinicId) return [...rows];
  return rows.filter((item) => item.provider_id === selectedClinicId);
}

export type ReportsPageState = {
  data: ReportsWorkspacePayload | null;
  forecasting: ForecastingPayload | null;
  loading: boolean;
  refreshing: boolean;
  error: string;
  errorFallback: boolean;
  version: number;
  selectedClinicId: string;
  selectedTaxonomyNodeId: string;
  taxonomyNodes: ProviderTaxonomyNode[];
  taxonomyLoading: boolean;
  taxonomyError: string;
  taxonomyErrorFallback: boolean;
  exportingSection: string;
  detail: ReportDetailState;
};

export type ReportsPageAction =
  | { type: "patch"; value: Partial<ReportsPageState> }
  | { type: "update"; updater: (state: ReportsPageState) => ReportsPageState }
  | { type: "bump-version" }
  | { type: "restricted" }
  | { type: "load-start" }
  | { type: "taxonomy-load-start" }
  | { type: "taxonomy-load-success"; nodes: ProviderTaxonomyNode[] }
  | { type: "taxonomy-load-error"; message: string; fallback?: boolean }
  | { type: "set-taxonomy-filter"; value: string }
  | {
      type: "load-success";
      payload: ReportsWorkspacePayload;
      forecastPayload: ForecastingPayload | null;
    }
  | { type: "load-error"; message: string; fallback?: boolean };

export const REPORTS_PAGE_INITIAL_STATE: ReportsPageState = {
  data: null,
  forecasting: null,
  loading: true,
  refreshing: false,
  error: "",
  errorFallback: false,
  version: 0,
  selectedClinicId: "",
  selectedTaxonomyNodeId: "",
  taxonomyNodes: [],
  taxonomyLoading: false,
  taxonomyError: "",
  taxonomyErrorFallback: false,
  exportingSection: "",
  detail: null,
};

export function reportsPageReducer(
  state: ReportsPageState,
  action: ReportsPageAction,
): ReportsPageState {
  switch (action.type) {
    case "patch":
      return { ...state, ...action.value };
    case "update":
      return action.updater(state);
    case "bump-version":
      return { ...state, version: state.version + 1 };
    case "restricted":
      return { ...state, loading: false, refreshing: false, taxonomyLoading: false };
    case "load-start":
      return { ...state, refreshing: !state.loading };
    case "taxonomy-load-start":
      return { ...state, taxonomyLoading: true, taxonomyError: "", taxonomyErrorFallback: false };
    case "taxonomy-load-success":
      return {
        ...state,
        taxonomyNodes: action.nodes,
        taxonomyLoading: false,
        taxonomyError: "",
        taxonomyErrorFallback: false,
      };
    case "taxonomy-load-error":
      return {
        ...state,
        taxonomyNodes: [],
        taxonomyLoading: false,
        taxonomyError: action.message,
        taxonomyErrorFallback: Boolean(action.fallback),
      };
    case "set-taxonomy-filter":
      if (state.selectedTaxonomyNodeId === action.value) return state;
      return {
        ...state,
        selectedTaxonomyNodeId: action.value,
        selectedClinicId: "",
        detail: null,
      };
    case "load-success":
      return {
        ...state,
        data: action.payload,
        forecasting: action.forecastPayload,
        error: "",
        errorFallback: false,
        loading: false,
        refreshing: false,
      };
    case "load-error":
      return {
        ...state,
        error: action.message,
        errorFallback: Boolean(action.fallback),
        forecasting: null,
        loading: false,
        refreshing: false,
      };
    default:
      return state;
  }
}

export type ReportsStateUpdater<T> = T | ((current: T) => T);

export function createReportsFieldAction<K extends keyof ReportsPageState>(
  field: K,
  value: ReportsStateUpdater<ReportsPageState[K]>,
): ReportsPageAction {
  return {
    type: "update",
    updater: (state) => {
      const currentValue = state[field];
      const nextValue =
        typeof value === "function"
          ? (value as (current: ReportsPageState[K]) => ReportsPageState[K])(currentValue)
          : value;

      if (Object.is(currentValue, nextValue)) return state;
      return { ...state, [field]: nextValue };
    },
  };
}
