import type { SetStateAction } from "react";

import {
  formatEnumLabelFromKeys,
  type Lang,
  type TranslationKey,
  type Translations,
} from "@/lib/i18n";
import { moneyInputText } from "@/lib/money";
import { localizeTaskNote } from "@/lib/task-labels";
import { toDateTimeLocalInput } from "@/pages/appointments/model/date-time";
import { serviceDetailsFormFrom } from "@/pages/concierge/service-details";
import type { StaffConciergeService } from "@/pages/concierge/service-form";

import type {
  EditServiceFormState,
  StaffServicesPageAction,
  StaffServicesPageState,
} from "./types";

export const STAFF_SERVICES_CACHE_TTL_MS = 10_000;
export const DEFAULT_FROZEN_COLUMNS = ["title"];
export const MAX_FROZEN_COLUMNS = 3;
export const STAFF_SERVICES_PAGE_SIZE = 50;
export const STAFF_SERVICES_REALTIME_EVENTS = [
  "concierge_service.created",
  "concierge_service.updated",
  "concierge_service.cancelled",
  "concierge_service.billing_ready",
  "concierge_service.booking_requested",
  "concierge_service.booking_confirmed",
] as const;

export const SERVICE_STATUS_LABEL_KEYS = {
  planned: "operations_status_planned",
  booked: "operations_status_booked",
  confirmed: "operations_status_confirmed",
  in_service: "operations_status_in_service",
  completed: "staff_services_status_completed",
  cancelled: "staff_services_status_cancelled",
} satisfies Partial<Record<string, TranslationKey>>;

export const SERVICE_BILLING_STATUS_LABEL_KEYS = {
  draft: "staff_services_billing_status_draft",
  ready: "staff_services_billing_status_ready",
  billed: "staff_services_billing_status_billed",
  settled: "staff_services_billing_status_settled",
  waived: "appointment_billing_status_waived",
  reversed: "appointment_billing_status_reversed",
} satisfies Partial<Record<string, TranslationKey>>;

export const SERVICE_SOURCE_LABEL_KEYS = {
  patient_portal: "staff_services_source_patient_portal",
  appointment_bootstrap: "staff_services_source_appointment_bootstrap",
  care_team: "staff_services_source_care_team",
  staff: "staff_services_source_care_team",
} satisfies Partial<Record<string, TranslationKey>>;

const SERVICE_TAXONOMY_CHIP_TONES = [
  "border-sky-200 bg-sky-50 text-sky-700",
  "border-emerald-200 bg-emerald-50 text-emerald-700",
  "border-amber-200 bg-amber-50 text-amber-700",
  "border-violet-200 bg-violet-50 text-violet-700",
  "border-rose-200 bg-rose-50 text-rose-700",
  "border-teal-200 bg-teal-50 text-teal-700",
  "border-indigo-200 bg-indigo-50 text-indigo-700",
  "border-orange-200 bg-orange-50 text-orange-700",
] as const;

export function buildEditServiceForm(
  service: StaffConciergeService,
  lang: Lang,
): EditServiceFormState {
  return {
    patientId: service.patient_id,
    orderId: service.order_linked_directly ? service.order_id ?? "" : "",
    providerId: service.provider_id ?? "",
    providerServiceId: service.provider_service_id ?? "",
    taxonomyNodeId: service.taxonomy_node_id ?? "",
    assignedConciergeId: service.assigned_concierge_id ?? "",
    serviceKind: service.service_kind,
    title: service.title,
    bookingReference: service.booking_reference ?? "",
    vendorName: service.vendor_name ?? "",
    vendorContact: service.vendor_contact ?? "",
    startsAt: toDateTimeLocalInput(service.starts_at),
    endsAt: toDateTimeLocalInput(service.ends_at),
    costEstimate: moneyInputText(service.cost_estimate),
    actualCost: moneyInputText(service.actual_cost),
    quantity: service.quantity || "1",
    currency: service.currency || "EUR",
    serviceNotes: localizeTaskNote(service.service_notes, lang),
    patientVisibleNote: service.patient_visible_note ?? "",
    billingNotes: service.billing_notes ?? "",
    details: serviceDetailsFormFrom(service.details),
    status: service.status,
    billingStatus: service.billing_status,
  };
}

export function buildServicesPath(filters: {
  search: string;
  mineOnly: boolean;
  taxonomyNodeId: string;
  patientId?: string;
  orderId?: string;
}) {
  const params = new URLSearchParams();
  const search = filters.search.trim();
  if (search) params.set("search", search);
  if (filters.mineOnly) params.set("mine_only", "true");
  if (filters.taxonomyNodeId) params.set("taxonomy_node_id", filters.taxonomyNodeId);
  if (filters.patientId) params.set("patient_id", filters.patientId);
  if (filters.orderId) params.set("order_id", filters.orderId);
  const query = params.toString();
  return query ? `/concierge-services?${query}` : "/concierge-services";
}

export function billingStatusTone(status: string) {
  if (status === "settled") return "border-emerald-200 bg-emerald-50 text-emerald-700";
  if (status === "billed" || status === "ready") {
    return "border-sky-200 bg-sky-50 text-sky-700";
  }
  return "border-neutral-200 bg-neutral-100 text-neutral-700";
}

export function serviceStatusLabel(value: string, t: Translations) {
  return formatEnumLabelFromKeys(value, SERVICE_STATUS_LABEL_KEYS, t);
}

export function billingStatusLabel(value: string, t: Translations) {
  return formatEnumLabelFromKeys(value, SERVICE_BILLING_STATUS_LABEL_KEYS, t);
}

export function serviceSourceLabel(value: string, t: Translations) {
  return formatEnumLabelFromKeys(value, SERVICE_SOURCE_LABEL_KEYS, t);
}

export function serviceTaxonomyLabel(
  service: StaffConciergeService,
  lang: Lang,
  fallback = "",
) {
  if (lang === "ru") {
    return (
      service.taxonomy_node_name_ru ||
      service.taxonomy_node_name_de ||
      service.taxonomy_node_code ||
      fallback
    );
  }
  return (
    service.taxonomy_node_name_de ||
    service.taxonomy_node_name_ru ||
    service.taxonomy_node_code ||
    fallback
  );
}

export function serviceTaxonomyChipTone(text: string) {
  let hash = 0;
  for (let index = 0; index < text.length; index += 1) {
    hash = (hash * 31 + text.charCodeAt(index)) | 0;
  }
  return SERVICE_TAXONOMY_CHIP_TONES[Math.abs(hash) % SERVICE_TAXONOMY_CHIP_TONES.length];
}

export const STAFF_SERVICES_INITIAL_STATE: StaffServicesPageState = {
  items: [],
  loading: true,
  refreshing: false,
  error: "",
  version: 0,
  search: "",
  mineOnly: false,
  taxonomyNodeId: "",
  filterPredicates: [],
  sortStack: [{ field: "schedule", dir: "desc" }],
  density: "comfortable",
  hiddenColumns: [],
  frozenColumns: DEFAULT_FROZEN_COLUMNS,
  selectedServiceId: null,
  patients: [],
  providers: [],
  taxonomyNodes: [],
  conciergeStaff: [],
  lookupError: "",
  lookupsLoading: false,
  createOpen: false,
  createInitial: null,
};

export function staffServicesPageReducer(
  state: StaffServicesPageState,
  action: StaffServicesPageAction,
): StaffServicesPageState {
  switch (action.type) {
    case "patch":
      return { ...state, ...action.value };
    case "update":
      return action.updater(state);
    case "bump-version":
      return { ...state, version: state.version + 1 };
    case "lookups-start":
      return { ...state, lookupsLoading: true };
    case "lookups-success":
      return {
        ...state,
        patients: action.patients,
        providers: action.providers,
        taxonomyNodes: action.taxonomyNodes,
        conciergeStaff: action.conciergeStaff,
        lookupError: "",
        lookupsLoading: false,
      };
    case "lookups-error":
      return {
        ...state,
        lookupError: action.message,
        lookupsLoading: false,
      };
    case "services-load-start":
      return { ...state, refreshing: !state.loading };
    case "services-load-success":
      return {
        ...state,
        items: action.items,
        selectedServiceId:
          state.selectedServiceId &&
          action.items.some((item) => item.id === state.selectedServiceId)
            ? state.selectedServiceId
            : null,
        error: "",
        loading: false,
        refreshing: false,
      };
    case "services-load-error":
      return {
        ...state,
        error: action.message,
        loading: false,
        refreshing: false,
      };
    case "create-success":
      return {
        ...state,
        items: [
          action.created,
          ...state.items.filter((item) => item.id !== action.created.id),
        ],
        createOpen: false,
        createInitial: null,
        version: state.version + 1,
      };
    case "update-success":
      return {
        ...state,
        items: state.items.map((item) =>
          item.id === action.updated.id ? action.updated : item,
        ),
        selectedServiceId: action.updated.id,
        version: state.version + 1,
      };
    default:
      return state;
  }
}

export function createStaffServicesFieldAction<K extends keyof StaffServicesPageState>(
  field: K,
  value: SetStateAction<StaffServicesPageState[K]>,
): StaffServicesPageAction {
  return {
    type: "update",
    updater: (state) => {
      const currentValue = state[field];
      const nextValue =
        typeof value === "function"
          ? (value as (current: StaffServicesPageState[K]) => StaffServicesPageState[K])(
              currentValue,
            )
          : value;

      if (Object.is(currentValue, nextValue)) return state;
      return { ...state, [field]: nextValue };
    },
  };
}
