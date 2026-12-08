import {
  BedDouble,
  BusFront,
  CarFront,
  ConciergeBell,
  Crown,
  Languages,
  Plane,
  type LucideIcon,
} from "lucide-react";

import {
  inputClass as shellInputClassName,
  selectClass as shellSelectClassName,
  textareaClass as shellTextareaClassName,
} from "@/components/ui-shell";
import { formatEnumLabelFromKeys, type TranslationKey, type Translations } from "@/lib/i18n";
import { moneyInputText, parseMoneyInput, roundCents } from "@/lib/money";
import { cn } from "@/lib/utils";
import {
  blankServiceDetailsForm,
  type ServiceDetails,
  type ServiceDetailsForm,
} from "@/pages/concierge/service-details";
import { formatPortalCurrency } from "@/pages/patients/model/portal-shared";
import type { ProviderTaxonomyNode, ServiceItem } from "@/pages/providers/model/types";

/*
 * The concierge service form pieces the services page and the create dialog
 * share (the dialog also opens on an order's planning, owner 2026-11-30).
 */

export type StaffConciergeService = {
  id: string;
  patient_id: string;
  patient_name: string;
  patient_pid: string;
  appointment_id: string | null;
  appointment_title: string | null;
  /** The order the service counts for: linked directly or through its appointment (QA 2026-11-11 L1). */
  order_id?: string | null;
  order_number?: string | null;
  /** True when the order is linked on the service itself, not through an appointment. */
  order_linked_directly?: boolean;
  provider_id: string | null;
  provider_name: string | null;
  provider_service_id: string | null;
  provider_service_name: string | null;
  taxonomy_node_id: string | null;
  taxonomy_node_code: string | null;
  taxonomy_node_name_de: string | null;
  taxonomy_node_name_ru: string | null;
  assigned_concierge_id: string | null;
  assigned_concierge_name: string | null;
  service_kind: string;
  title: string;
  status: string;
  booking_reference: string | null;
  vendor_name: string | null;
  vendor_contact: string | null;
  service_address?: string | null;
  starts_at: string | null;
  ends_at: string | null;
  cost_estimate: string | null;
  actual_cost: string | null;
  quantity: string;
  unit_price: string | null;
  currency: string;
  billing_status: string;
  /** Internal staff note; never sent to the patient. */
  service_notes: string | null;
  /** The patient's own request text; read-only for staff. */
  patient_note?: string | null;
  /** The patient's own budget from the portal request; read-only for staff, shown to the patient. */
  patient_budget?: string | null;
  /** The only staff text the patient portal shows. */
  patient_visible_note?: string | null;
  /** The kind with own fields (restaurant, transfer, tickets); null keeps the generic form. */
  details_kind?: string | null;
  /** The own fields of that kind; the patient sees them too. */
  details?: ServiceDetails | null;
  billing_notes: string | null;
  request_source: string;
  completed_at: string | null;
  billed_at: string | null;
  linked_task_id?: string | null;
  allowed_statuses?: string[];
  allowed_billing_statuses?: string[];
  financial_locked?: boolean;
  booking_decision_required_at?: string | null;
  created_at: string;
  updated_at: string;
};

export type PatientOption = {
  id: string;
  patient_id: string;
  first_name?: string | null;
  last_name?: string | null;
};

export type ProviderOption = {
  id: string;
  name: string;
  provider_type: string;
  address_city?: string | null;
  taxonomy_node_id?: string | null;
  taxonomy_node_code?: string | null;
  taxonomy_node_name_de?: string | null;
  taxonomy_node_name_ru?: string | null;
  taxonomy_node?: ProviderTaxonomyNode | null;
  taxonomy_path?: ProviderTaxonomyNode[];
  taxonomy_node_ids?: string[];
};

export type StaffOption = {
  id: string;
  name: string;
  role: string;
};

/** An order a concierge service can be linked to (QA 2026-11-11 L1). */
export type ServiceOrderOption = {
  id: string;
  order_number: string;
  status?: string | null;
};

/** Only an open order takes a new service; the server refuses others. */
export function openServiceOrders(rows: ServiceOrderOption[]) {
  return rows.filter((row) => !row.status || row.status === "active" || row.status === "paused");
}

export type CreateServiceFormState = {
  patientId: string;
  /** An open order of the patient the service belongs to; "" for none. */
  orderId: string;
  providerId: string;
  providerServiceId: string;
  taxonomyNodeId: string;
  assignedConciergeId: string;
  serviceKind: string;
  title: string;
  bookingReference: string;
  vendorName: string;
  vendorContact: string;
  startsAt: string;
  endsAt: string;
  costEstimate: string;
  actualCost: string;
  quantity: string;
  currency: string;
  serviceNotes: string;
  patientVisibleNote: string;
  billingNotes: string;
  /** The own fields of the service kind (restaurant, transfer, tickets). */
  details: ServiceDetailsForm;
};

export const SERVICE_LOOKUPS_CACHE_TTL_MS = 30_000;

export const formInputClassName = shellInputClassName;
export const formSelectClassName = shellSelectClassName;
export const providerPickerContainerClassName =
  "sm:grid-cols-[minmax(180px,0.85fr)_minmax(220px,1.15fr)]";
export const formTextareaClassName = cn(
  shellTextareaClassName,
  "min-h-24 text-base lg:text-sm pointer-coarse:text-base",
);
export const SERVICE_KIND_ICONS: Record<string, LucideIcon | undefined> = {
  hotel: BedDouble,
  transfer: BusFront,
  vip_terminal: Crown,
  flight: Plane,
  chauffeur: CarFront,
  translation_support: Languages,
  other: ConciergeBell,
};
export const SERVICE_KIND_OPTIONS = Object.keys(SERVICE_KIND_ICONS);

export const SERVICE_KIND_LABEL_KEYS = {
  hotel: "staff_services_kind_hotel",
  transfer: "staff_services_kind_transfer",
  vip_terminal: "staff_services_kind_vip_terminal",
  flight: "staff_services_kind_flight",
  chauffeur: "staff_services_kind_chauffeur",
  translation_support: "staff_services_kind_translation_support",
  other: "staff_services_kind_other",
} satisfies Partial<Record<string, TranslationKey>>;

export function blankCreateServiceForm(defaultConciergeId = ""): CreateServiceFormState {
  return {
    patientId: "",
    orderId: "",
    providerId: "",
    providerServiceId: "",
    taxonomyNodeId: "",
    assignedConciergeId: defaultConciergeId,
    serviceKind: "other",
    title: "",
    bookingReference: "",
    vendorName: "",
    vendorContact: "",
    startsAt: "",
    endsAt: "",
    costEstimate: "",
    actualCost: "",
    quantity: "1",
    currency: "EUR",
    serviceNotes: "",
    patientVisibleNote: "",
    billingNotes: "",
    details: blankServiceDetailsForm(),
  };
}

/** Says next to a field label whether the patient sees it on the portal (release QA S2-1). */
export function PatientVisibilityMark({ visible, label }: { visible: boolean; label: string }) {
  return (
    <span
      className={cn(
        "ml-1.5 font-normal",
        visible ? "text-amber-700 dark:text-amber-300" : "text-muted-foreground/80",
      )}
    >
      · {label}
    </span>
  );
}

export function patientOptionLabel(patient: PatientOption) {
  const name = [patient.first_name, patient.last_name].filter(Boolean).join(" ");
  return name ? `${patient.patient_id} | ${name}` : patient.patient_id;
}

// Typed in the German money format like every money field (owner 2026-11-11).
export function optionalMoney(value: string) {
  if (!value.trim()) return null;
  return parseMoneyInput(value);
}

export function integerInputValue(value: string) {
  const trimmed = value.trim();
  if (!/^\d+$/.test(trimmed)) return Number.NaN;
  const parsed = Number(trimmed);
  return Number.isSafeInteger(parsed) ? parsed : Number.NaN;
}

export function formatMoneyInput(value: number) {
  if (!Number.isFinite(value)) return "";
  return moneyInputText(value);
}

export function providerServiceUnitPrice(service: ServiceItem | null | undefined) {
  if (!service || service.price_type === "on_request") return null;
  const candidates =
    service.price_type === "range"
      ? [service.price_from, service.price, service.price_to]
      : [service.price, service.price_from, service.price_to];
  for (const value of candidates) {
    if (value === null || value === undefined || String(value).trim() === "") continue;
    const parsed = Number(String(value).replace(",", "."));
    if (Number.isFinite(parsed)) return parsed;
  }
  return null;
}

export function providerServiceOptionLabel(service: ServiceItem) {
  const unitPrice = providerServiceUnitPrice(service);
  return unitPrice === null
    ? service.service_name
    : `${service.service_name} | ${formatPortalCurrency(unitPrice)}`;
}

export function calculatedServiceTotal(service: ServiceItem | null | undefined, quantityInput: string) {
  const unitPrice = providerServiceUnitPrice(service);
  const quantity = integerInputValue(quantityInput);
  if (unitPrice === null || !Number.isFinite(quantity) || quantity <= 0) return null;
  return roundCents(unitPrice * quantity);
}

export function serviceKindLabel(value: string, t: Translations) {
  return formatEnumLabelFromKeys(value, SERVICE_KIND_LABEL_KEYS, t);
}
