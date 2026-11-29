import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { conciergeSaleGross } from "@/components/order-budget/order-budget";
import { OrderBudgetIndicator } from "@/components/order-budget/order-budget-indicator";
import {
  Fragment,
  Suspense,
  lazy,
  startTransition,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
  type FormEvent,
  useReducer,
  type SetStateAction,
} from "react";
import { useSearchParams } from "react-router-dom";
import {
  BedDouble,
  BusFront,
  CalendarClock,
  CalendarPlus,
  CarFront,
  ClipboardList,
  ConciergeBell,
  ContactRound,
  Crown,
  Languages,
  NotebookPen,
  UserRoundCheck,
  WalletCards,
  ChevronLeft,
  ChevronRight,
  ListChecks,
  LoaderCircle,
  Pencil,
  Plane,
  Plus,
  RefreshCw,
  Search,
  type LucideIcon,
} from "lucide-react";
import { StaffLink } from "@/components/staff-link";
import { localizeTaskNote } from "@/lib/task-labels";
import {
  ConciergeKeepBookingAction,
  ConciergeProviderBookingAction,
} from "@/pages/concierge/provider-booking-dialog";
import { PostedReceiptsHint } from "@/pages/concierge/posted-receipts-hint";
import { readsServiceReceipts } from "@/pages/concierge/expense-receipt-model";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { PortalDateChip } from "@/components/ui/portal-date-chip";
import { SectionHeading } from "@/components/ui/section-heading";
import { formatPortalTimeWindow } from "@/lib/portal-datetime";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { Dialog } from "@/components/ui/dialog";
import { AdminDialogScaffold, AdminFormSection } from "@/components/admin-dialog-scaffold";
import { AdminSheetScaffold, SheetFormFooter } from "@/components/admin-page-patterns";
import { ColumnVisibilityMenu } from "@/components/data-table/column-visibility-menu";
import { DataTable } from "@/components/data-table/data-table";
import { FilterBuilder } from "@/components/data-table/filter-builder";
import { applyFilters } from "@/components/data-table/filter-logic";
import { SortBuilder } from "@/components/data-table/sort-builder";
import { applySort } from "@/components/data-table/sort-logic";
import { ToolbarField } from "@/components/data-table/toolbar-field";
import type {
  ColumnDef,
  DensityLevel,
  FilterPredicate,
  SortStack,
} from "@/components/data-table/types";
import {
  EmptyCell,
  PageHeader,
  Section,
  checkboxClass,
  inputClass as shellInputClassName,
  selectClass as shellSelectClassName,
  textareaClass as shellTextareaClassName,
} from "@/components/ui-shell";
import { ApiRequestError, apiFetch, clearApiCache } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { moneyInputMessage, moneyInputText, parseMoneyInput, roundCents } from "@/lib/money";
import { hasCapability } from "@/lib/permissions";
import { ReadOnlyScope } from "@/components/read-only-scope";
import { autoFilledCostEstimate, servicesPermissions } from "@/pages/services.model";
import { AgencyCatalogReadOnly } from "@/pages/services-agency-catalog";
import { readsAgencyCatalogWithoutPrices } from "@/pages/services-agency-catalog.model";
import {
  conciergeBillingStatusOptions,
  conciergeServiceStatusOptions,
  isConciergeServiceFinancialLocked,
} from "@/pages/concierge/model";
import {
  blankServiceDetailsForm,
  serviceDetailsError,
  serviceDetailsFormFrom,
  serviceDetailsKind,
  serviceDetailsPayload,
  serviceDetailsRows,
  serviceDetailsTitle,
  taxonomyCodeOf,
  type ServiceDetails,
  type ServiceDetailsForm,
  type ServiceDetailsKey,
  type ServiceDetailsKind,
} from "@/pages/concierge/service-details";
import { ServiceDetailsFields } from "@/pages/concierge/service-details-fields";
import {
  formatEnumLabelFromKeys,
  uiText,
  useLang,
  type Lang,
  type Translations,
  type TranslationKey,
  useLanguageBound,
} from "@/lib/i18n";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import { cn } from "@/lib/utils";
import {
  providerOptionLabel,
} from "@/pages/appointments/model/provider-taxonomy";
import { toDateTimeLocalInput } from "@/pages/appointments/model/date-time";
import { toRfc3339 } from "@/pages/appointments/model/workflow-helpers";
import {
  conciergeServiceStatusTone,
  formatPortalCurrency,
  usePortalLabels,
} from "@/pages/patients/model/portal-shared";
import { fetchProviderDetail, fetchProviderTaxonomy } from "@/pages/providers/data/provider-api";
import type { ProviderTaxonomyNode, ServiceItem } from "@/pages/providers/model/types";
import { ProviderSelectWithTaxonomyFilter } from "@/pages/providers/ui/provider-select-with-taxonomy-filter";
import { ProviderTaxonomyCascadeSelect } from "@/pages/providers/ui/provider-taxonomy-cascade-select";

const PatientServicesPage = lazy(() =>
  import("@/pages/patients/portal-services-page").then((module) => ({
    default: module.PatientServicesPage,
  })),
);

type StaffConciergeService = {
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

type PatientOption = {
  id: string;
  patient_id: string;
  first_name?: string | null;
  last_name?: string | null;
};

type ProviderOption = {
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

type StaffOption = {
  id: string;
  name: string;
  role: string;
};

/** An order a concierge service can be linked to (QA 2026-11-11 L1). */
type ServiceOrderOption = {
  id: string;
  order_number: string;
  status?: string | null;
};

/** Only an open order takes a new service; the server refuses others. */
function openServiceOrders(rows: ServiceOrderOption[]) {
  return rows.filter((row) => !row.status || row.status === "active" || row.status === "paused");
}

type CreateServiceFormState = {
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

type EditServiceFormState = CreateServiceFormState & {
  status: string;
  billingStatus: string;
};

type ConciergeServiceUpdatePayload = Partial<{
  provider_id: string | null;
  provider_service_id: string | null;
  taxonomy_node_id: string | null;
  assigned_concierge_id: string | null;
  service_kind: string;
  title: string;
  status: string;
  billing_status: string;
  booking_reference: string | null;
  vendor_name: string | null;
  vendor_contact: string | null;
  starts_at: string | null;
  ends_at: string | null;
  cost_estimate: number | null;
  actual_cost: number | null;
  quantity: number;
  unit_price: number | null;
  currency: string;
  service_notes: string | null;
  patient_visible_note: string | null;
  billing_notes: string | null;
  details: Record<string, string | number>;
}>;

const STAFF_SERVICES_CACHE_TTL_MS = 10_000;
const SERVICE_LOOKUPS_CACHE_TTL_MS = 30_000;
const DEFAULT_FROZEN_COLUMNS = ["title"];
const MAX_FROZEN_COLUMNS = 3;
const STAFF_SERVICES_PAGE_SIZE = 50;
const STAFF_SERVICES_REALTIME_EVENTS = [
  "concierge_service.created",
  "concierge_service.updated",
  "concierge_service.cancelled",
  "concierge_service.billing_ready",
  "concierge_service.booking_requested",
  "concierge_service.booking_confirmed",
] as const;
const formInputClassName = shellInputClassName;
const formSelectClassName = shellSelectClassName;
const providerPickerContainerClassName =
  "sm:grid-cols-[minmax(180px,0.85fr)_minmax(220px,1.15fr)]";
const formTextareaClassName = cn(shellTextareaClassName, "min-h-24");
const SERVICE_KIND_ICONS: Record<string, LucideIcon | undefined> = {
  hotel: BedDouble,
  transfer: BusFront,
  vip_terminal: Crown,
  flight: Plane,
  chauffeur: CarFront,
  translation_support: Languages,
  other: ConciergeBell,
};
const SERVICE_KIND_OPTIONS = Object.keys(SERVICE_KIND_ICONS);

const SERVICE_STATUS_LABEL_KEYS = {
  planned: "operations_status_planned",
  booked: "operations_status_booked",
  confirmed: "operations_status_confirmed",
  in_service: "operations_status_in_service",
  completed: "staff_services_status_completed",
  cancelled: "staff_services_status_cancelled",
} satisfies Partial<Record<string, TranslationKey>>;

const SERVICE_BILLING_STATUS_LABEL_KEYS = {
  draft: "staff_services_billing_status_draft",
  ready: "staff_services_billing_status_ready",
  billed: "staff_services_billing_status_billed",
  settled: "staff_services_billing_status_settled",
  waived: "appointment_billing_status_waived",
  reversed: "appointment_billing_status_reversed",
} satisfies Partial<Record<string, TranslationKey>>;

const SERVICE_KIND_LABEL_KEYS = {
  hotel: "staff_services_kind_hotel",
  transfer: "staff_services_kind_transfer",
  vip_terminal: "staff_services_kind_vip_terminal",
  flight: "staff_services_kind_flight",
  chauffeur: "staff_services_kind_chauffeur",
  translation_support: "staff_services_kind_translation_support",
  other: "staff_services_kind_other",
} satisfies Partial<Record<string, TranslationKey>>;

const SERVICE_SOURCE_LABEL_KEYS = {
  patient_portal: "staff_services_source_patient_portal",
  appointment_bootstrap: "staff_services_source_appointment_bootstrap",
  care_team: "staff_services_source_care_team",
  staff: "staff_services_source_care_team",
} satisfies Partial<Record<string, TranslationKey>>;

function blankCreateServiceForm(defaultConciergeId = ""): CreateServiceFormState {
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

function buildEditServiceForm(service: StaffConciergeService, lang: Lang): EditServiceFormState {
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
    // System notes ("Automatisch aus nichtmedizinischem Termin erstellt") in the UI language.
    serviceNotes: localizeTaskNote(service.service_notes, lang),
    patientVisibleNote: service.patient_visible_note ?? "",
    billingNotes: service.billing_notes ?? "",
    details: serviceDetailsFormFrom(service.details),
    status: service.status,
    billingStatus: service.billing_status,
  };
}

/** Says next to a field label whether the patient sees it on the portal (release QA S2-1). */
function PatientVisibilityMark({ visible, label }: { visible: boolean; label: string }) {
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

function patientOptionLabel(patient: PatientOption) {
  const name = [patient.first_name, patient.last_name].filter(Boolean).join(" ");
  return name ? `${patient.patient_id} | ${name}` : patient.patient_id;
}

// Typed in the German money format like every money field (owner 2026-11-11).
function optionalMoney(value: string) {
  if (!value.trim()) return null;
  return parseMoneyInput(value);
}

function integerInputValue(value: string) {
  const trimmed = value.trim();
  if (!/^\d+$/.test(trimmed)) return Number.NaN;
  const parsed = Number(trimmed);
  return Number.isSafeInteger(parsed) ? parsed : Number.NaN;
}

function formatMoneyInput(value: number) {
  if (!Number.isFinite(value)) return "";
  return moneyInputText(value);
}

function providerServiceUnitPrice(service: ServiceItem | null | undefined) {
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

function providerServiceOptionLabel(service: ServiceItem) {
  const unitPrice = providerServiceUnitPrice(service);
  return unitPrice === null
    ? service.service_name
    : `${service.service_name} | ${formatPortalCurrency(unitPrice)}`;
}

function calculatedServiceTotal(service: ServiceItem | null | undefined, quantityInput: string) {
  const unitPrice = providerServiceUnitPrice(service);
  const quantity = integerInputValue(quantityInput);
  if (unitPrice === null || !Number.isFinite(quantity) || quantity <= 0) return null;
  return roundCents(unitPrice * quantity);
}

function buildServicesPath(filters: {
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

function billingStatusTone(status: string) {
  if (status === "settled") return "border-emerald-200 bg-emerald-50 text-emerald-700";
  if (status === "billed" || status === "ready") {
    return "border-sky-200 bg-sky-50 text-sky-700";
  }
  return "border-neutral-200 bg-neutral-100 text-neutral-700";
}

function serviceStatusLabel(value: string, t: Translations) {
  return formatEnumLabelFromKeys(value, SERVICE_STATUS_LABEL_KEYS, t);
}

function billingStatusLabel(value: string, t: Translations) {
  return formatEnumLabelFromKeys(value, SERVICE_BILLING_STATUS_LABEL_KEYS, t);
}

function serviceKindLabel(value: string, t: Translations) {
  return formatEnumLabelFromKeys(value, SERVICE_KIND_LABEL_KEYS, t);
}

function serviceSourceLabel(value: string, t: Translations) {
  return formatEnumLabelFromKeys(value, SERVICE_SOURCE_LABEL_KEYS, t);
}

function ServicesPager({
  pageIndex,
  totalPages,
  totalRows,
  previousLabel,
  nextLabel,
  onPageChange,
}: {
  nextLabel: string;
  onPageChange: (pageIndex: number) => void;
  pageIndex: number;
  previousLabel: string;
  totalPages: number;
  totalRows: number;
}) {
  const pageStart = pageIndex * STAFF_SERVICES_PAGE_SIZE;

  return (
    <div className="flex min-h-8 items-center justify-between gap-2 border-b border-border/60 bg-field px-4 py-0.5">
      <span className="font-mono text-xs tabular-nums text-foreground">
        {totalRows === 0
          ? "0 / 0"
          : `${pageStart + 1}-${Math.min(pageStart + STAFF_SERVICES_PAGE_SIZE, totalRows)} / ${totalRows}`}
      </span>
      <div className="flex items-center gap-1.5">
        <Button
          type="button"
          variant="outline"
          size="icon-sm"
          className="size-7 rounded-md"
          disabled={pageIndex === 0}
          aria-label={previousLabel}
          title={previousLabel}
          onClick={() => onPageChange(Math.max(0, pageIndex - 1))}
        >
          <ChevronLeft className="size-3.5" />
        </Button>
        <span className="min-w-12 text-center font-mono text-xs font-medium tabular-nums text-foreground">
          {pageIndex + 1} / {totalPages}
        </span>
        <Button
          type="button"
          variant="outline"
          size="icon-sm"
          className="size-7 rounded-md"
          disabled={pageIndex >= totalPages - 1}
          aria-label={nextLabel}
          title={nextLabel}
          onClick={() => onPageChange(Math.min(totalPages - 1, pageIndex + 1))}
        >
          <ChevronRight className="size-3.5" />
        </Button>
      </div>
    </div>
  );
}

function serviceTaxonomyLabel(service: StaffConciergeService, lang: Lang, fallback = "") {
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

function serviceTaxonomyChipTone(text: string) {
  let hash = 0;
  for (let index = 0; index < text.length; index += 1) {
    hash = (hash * 31 + text.charCodeAt(index)) | 0;
  }
  return SERVICE_TAXONOMY_CHIP_TONES[Math.abs(hash) % SERVICE_TAXONOMY_CHIP_TONES.length];
}

function ServiceTaxonomyBadge({
  label,
  toneKey,
  fallback,
}: {
  label?: string | null;
  toneKey?: string | null;
  fallback: string;
}) {
  const text = label?.trim();
  return (
    <Badge
      variant="outline"
      className={cn(
        "max-w-full rounded-full",
        text
          ? serviceTaxonomyChipTone(toneKey?.trim() || text)
          : "border-border/80 bg-muted/30 text-muted-foreground",
      )}
    >
      <span className="truncate">{text || fallback}</span>
    </Badge>
  );
}

function ServiceDetailField({
  label,
  value,
  multiline = false,
}: {
  label: string;
  value?: string | null;
  multiline?: boolean;
}) {
  const displayValue = value?.trim() || "-";

  return (
    <ServiceSummaryLine label={label} value={displayValue} multiline={multiline} />
  );
}

function serviceDetailValue(value?: ReactNode) {
  if (typeof value === "string") return value.trim() || "-";
  if (value === null || value === undefined || value === false) return "-";
  return value;
}

function ServiceMiniMetric({
  label,
  value,
}: {
  label: string;
  value?: ReactNode;
}) {
  const displayValue = serviceDetailValue(value);

  return (
    <div className="flex min-w-[210px] flex-1 items-center justify-between gap-3 rounded-full border border-border bg-muted/20 px-4 py-2">
      <span className="min-w-0 truncate text-xs font-medium text-muted-foreground">
        {label}
      </span>
      <span className="flex min-w-0 max-w-[58%] justify-end text-right text-sm font-semibold leading-none text-foreground">
        {displayValue}
      </span>
    </div>
  );
}

function ServiceSummaryLine({
  label,
  value,
  multiline = false,
}: {
  label: string;
  value?: ReactNode;
  multiline?: boolean;
}) {
  const displayValue = serviceDetailValue(value);

  if (multiline) {
    return (
      <div className="rounded-lg px-2 py-1.5">
        <div className="flex min-w-0 items-center gap-3">
          <span className="min-w-0 shrink-0 truncate text-xs font-medium text-muted-foreground">
            {label}
          </span>
          <span className="h-px min-w-6 flex-1 bg-border/70" />
        </div>
        <div className="mt-1.5 whitespace-pre-wrap break-words text-sm font-medium leading-6 text-foreground">
          {displayValue}
        </div>
      </div>
    );
  }

  return (
    <div className="flex min-w-0 items-center gap-3 rounded-lg px-2 py-1.5">
      <span className="min-w-0 shrink-0 truncate text-xs font-medium text-muted-foreground">
        {label}
      </span>
      <span className="h-px min-w-6 flex-1 self-center bg-border/70" />
      <span
        className={cn(
          "min-w-0 max-w-full break-words text-right text-sm font-semibold leading-snug text-foreground",
          typeof displayValue === "string" ? undefined : "flex justify-end",
        )}
      >
        {displayValue}
      </span>
    </div>
  );
}

function buildServiceColumns(t: Translations, lang: Lang): ColumnDef<StaffConciergeService>[] {
  return [
    {
      id: "title",
      label: t.staff_services_column_service,
      accessor: (row) => row.title,
      filterType: "text",
      pinned: "left",
      width: 260,
      sortable: true,
      render: (row) => (
        <>
          <span className="hidden truncate text-xs text-foreground sm:block">{row.title}</span>
          <span className="sm:hidden">
            <SectionHeading icon={SERVICE_KIND_ICONS[row.service_kind] ?? ConciergeBell}>{row.title}</SectionHeading>
          </span>
        </>
      ),
    },
    {
      id: "status",
      label: t.staff_services_column_status,
      accessor: (row) => row.status,
      filterType: "enum",
      filterOptions: ["planned", "booked", "confirmed", "in_service", "completed", "cancelled"].map(
        (value) => ({ value, label: serviceStatusLabel(value, t) }),
      ),
      width: 130,
      sortable: true,
      render: (row) => (
        <Badge variant="outline" className={cn("rounded-full", conciergeServiceStatusTone(row.status))}>
          {serviceStatusLabel(row.status, t)}
        </Badge>
      ),
    },
    {
      id: "billing_status",
      label: t.staff_services_column_billing,
      accessor: (row) => row.billing_status,
      filterType: "enum",
      filterOptions: ["draft", "ready", "billed", "settled", "waived", "reversed"].map((value) => ({
        value,
        label: billingStatusLabel(value, t),
      })),
      width: 110,
      sortable: true,
      render: (row) => (
        <Badge variant="outline" className={cn("rounded-full", billingStatusTone(row.billing_status))}>
          {billingStatusLabel(row.billing_status, t)}
        </Badge>
      ),
    },
    {
      id: "patient",
      label: t.staff_services_column_patient,
      accessor: (row) => row.patient_name,
      filterType: "text",
      width: 200,
      sortable: true,
      render: (row) => (
        <span className="truncate text-xs text-foreground">{row.patient_name}</span>
      ),
    },
    {
      id: "schedule",
      label: t.staff_services_column_schedule,
      accessor: (row) => row.starts_at,
      filterType: "date",
      width: 300,
      sortable: true,
      render: (row) => {
        const range = formatPortalTimeWindow(row.starts_at, row.ends_at);
        if (!range) return <span className="text-xs">{t.common_not_set}</span>;
        return (
          <PortalDateChip>
            {!row.starts_at && <>{t.staff_services_form_end}: </>}
            {!row.ends_at && <>{t.staff_services_form_start}: </>}
            {range.split(" ").map((part, index) => (
              <Fragment key={index}>
                {index > 0 && " "}
                <span className="whitespace-nowrap">{part}</span>
              </Fragment>
            ))}
          </PortalDateChip>
        );
      },
    },
    {
      id: "service_kind",
      label: t.staff_services_column_kind,
      accessor: (row) => row.service_kind,
      filterType: "enum",
      filterOptions: ["hotel", "transfer", "vip_terminal", "flight", "chauffeur", "translation_support"].map(
        (value) => ({ value, label: serviceKindLabel(value, t) }),
      ),
      width: 140,
      sortable: true,
      render: (row) => (
        <Badge variant="outline" className="rounded-full">
          {serviceKindLabel(row.service_kind, t)}
        </Badge>
      ),
    },
    {
      id: "taxonomy",
      label: t.services_category,
      accessor: (row) => serviceTaxonomyLabel(row, lang, t.common_not_set),
      filterType: "text",
      width: 180,
      sortable: true,
      render: (row) => (
        <ServiceTaxonomyBadge
          label={serviceTaxonomyLabel(row, lang)}
          toneKey={row.taxonomy_node_code}
          fallback={t.common_not_set}
        />
      ),
    },
    {
      id: "request_source",
      label: t.staff_services_column_source,
      accessor: (row) => row.request_source,
      filterType: "enum",
      filterOptions: ["patient_portal", "appointment_bootstrap", "care_team"].map((value) => ({
        value,
        label: serviceSourceLabel(value, t),
      })),
      width: 160,
      sortable: true,
      render: (row) => (
        <Badge variant="outline" className="rounded-full">
          {serviceSourceLabel(row.request_source, t)}
        </Badge>
      ),
    },
    {
      id: "vendor",
      label: t.staff_services_column_vendor,
      accessor: (row) => row.vendor_name,
      filterType: "text",
      width: 180,
      sortable: true,
      render: (row) => (
        // Without a patient-facing name the linked partner is shown, muted:
        // "not set" read as if no partner were chosen (QA D-5).
        row.vendor_name ? (
          <span className="truncate text-xs text-foreground">{row.vendor_name}</span>
        ) : (
          <span className="truncate text-xs text-muted-foreground">
            {row.provider_name ?? t.common_not_set}
          </span>
        )
      ),
    },
    {
      id: "booking",
      label: t.staff_services_column_booking,
      accessor: (row) => row.booking_reference,
      filterType: "text",
      width: 140,
      sortable: true,
      render: (row) => (
        <span className="truncate font-mono text-xs text-foreground tabular-nums">
          {row.booking_reference ?? t.common_not_set}
        </span>
      ),
    },
    {
      id: "cost",
      label: t.staff_services_column_cost,
      accessor: (row) => Number(row.actual_cost ?? row.cost_estimate ?? 0),
      filterType: "number",
      width: 110,
      sortable: true,
      render: (row) => {
        const cost = row.actual_cost ?? row.cost_estimate;
        return (
          <span className="truncate text-xs tabular-nums text-foreground">
            {cost ? formatPortalCurrency(cost) : t.common_not_set}
          </span>
        );
      },
    },
    {
      id: "concierge",
      label: t.staff_services_column_concierge,
      accessor: (row) => row.assigned_concierge_name,
      filterType: "text",
      width: 170,
      sortable: true,
      render: (row) => (
        <span className="truncate text-xs text-foreground">
          {row.assigned_concierge_name ?? t.common_not_set}
        </span>
      ),
    },
  ];
}

type StaffServicesPageState = {
  items: StaffConciergeService[];
  loading: boolean;
  refreshing: boolean;
  error: string;
  version: number;
  search: string;
  mineOnly: boolean;
  taxonomyNodeId: string;
  filterPredicates: FilterPredicate[];
  sortStack: SortStack;
  density: DensityLevel;
  hiddenColumns: string[];
  frozenColumns: string[];
  selectedServiceId: string | null;
  patients: PatientOption[];
  providers: ProviderOption[];
  taxonomyNodes: ProviderTaxonomyNode[];
  conciergeStaff: StaffOption[];
  lookupError: string;
  lookupsLoading: boolean;
  createOpen: boolean;
  createBusy: boolean;
  createError: string;
  createForm: CreateServiceFormState;
  editMode: boolean;
  editBusy: boolean;
  editError: string;
  editForm: EditServiceFormState | null;
};

type StaffServicesPageAction =
  | { type: "patch"; value: Partial<StaffServicesPageState> }
  | { type: "update"; updater: (state: StaffServicesPageState) => StaffServicesPageState }
  | { type: "bump-version" }
  | { type: "lookups-start" }
  | {
      type: "lookups-success";
      patients: PatientOption[];
      providers: ProviderOption[];
      taxonomyNodes: ProviderTaxonomyNode[];
      conciergeStaff: StaffOption[];
    }
  | { type: "lookups-error"; message: string }
  | { type: "services-load-start" }
  | { type: "services-load-success"; items: StaffConciergeService[] }
  | { type: "services-load-error"; message: string }
  | {
      type: "create-success";
      created: StaffConciergeService;
      defaultConciergeId: string;
    }
  | { type: "update-success"; updated: StaffConciergeService };

const STAFF_SERVICES_INITIAL_STATE: StaffServicesPageState = {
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
  createBusy: false,
  createError: "",
  createForm: blankCreateServiceForm(),
  editMode: false,
  editBusy: false,
  editError: "",
  editForm: null,
};

function staffServicesPageReducer(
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
          state.selectedServiceId && action.items.some((item) => item.id === state.selectedServiceId)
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
        createForm: blankCreateServiceForm(action.defaultConciergeId),
        createOpen: false,
        version: state.version + 1,
      };
    case "update-success":
      return {
        ...state,
        items: state.items.map((item) =>
          item.id === action.updated.id ? action.updated : item,
        ),
        selectedServiceId: action.updated.id,
        editMode: false,
        editBusy: false,
        editError: "",
        editForm: null,
        version: state.version + 1,
      };
    default:
      return state;
  }
}

function createStaffServicesFieldAction<K extends keyof StaffServicesPageState>(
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

function useStaffServicesPageContent() {
  const { buildServiceColumns, providerServiceOptionLabel } = useLanguageHelpers();
  const { formatPortalCurrency } = usePortalLabels();
  const { lang, t } = useLang();
  const { user } = useAuth();
  const [
    {
      items,
      loading,
      refreshing,
      error,
      version,
      search,
      mineOnly,
      taxonomyNodeId,
      filterPredicates,
      sortStack,
      density,
      hiddenColumns,
      frozenColumns,
      selectedServiceId,
      patients,
      providers,
      taxonomyNodes,
      conciergeStaff,
      lookupError,
      lookupsLoading,
      createOpen,
      createBusy,
      createError,
      createForm,
      editMode,
      editBusy,
      editError,
      editForm,
    },
    dispatchStaffServicesState,
  ] = useReducer(staffServicesPageReducer, STAFF_SERVICES_INITIAL_STATE, (initial) => ({ ...initial, selectedServiceId: new URLSearchParams(window.location.search).get("service") })); // `?service=` opens a service (link from its task)
  const setStaffServicesField = <K extends keyof StaffServicesPageState>(
    field: K,
    value: SetStateAction<StaffServicesPageState[K]>,
  ) => dispatchStaffServicesState(createStaffServicesFieldAction(field, value));
  const setSearch = (value: SetStateAction<string>) =>
    setStaffServicesField("search", value);
  const setMineOnly = (value: SetStateAction<boolean>) =>
    setStaffServicesField("mineOnly", value);
  const setTaxonomyNodeId = (value: SetStateAction<string>) =>
    setStaffServicesField("taxonomyNodeId", value);
  const setFilterPredicates = (value: SetStateAction<FilterPredicate[]>) =>
    setStaffServicesField("filterPredicates", value);
  const setSortStack = (value: SetStateAction<SortStack>) =>
    setStaffServicesField("sortStack", value);
  const setHiddenColumns = (value: SetStateAction<string[]>) =>
    setStaffServicesField("hiddenColumns", value);
  const setFrozenColumns = (value: SetStateAction<string[]>) =>
    setStaffServicesField("frozenColumns", value);
  const setSelectedServiceId = (value: SetStateAction<string | null>) =>
    setStaffServicesField("selectedServiceId", value);
  const setCreateOpen = (value: SetStateAction<boolean>) =>
    setStaffServicesField("createOpen", value);
  const setCreateBusy = (value: SetStateAction<boolean>) =>
    setStaffServicesField("createBusy", value);
  const setCreateError = (value: SetStateAction<string>) =>
    setStaffServicesField("createError", value);
  const setCreateForm = (value: SetStateAction<CreateServiceFormState>) =>
    setStaffServicesField("createForm", value);
  const setEditMode = (value: SetStateAction<boolean>) =>
    setStaffServicesField("editMode", value);
  const setEditBusy = (value: SetStateAction<boolean>) =>
    setStaffServicesField("editBusy", value);
  const setEditError = (value: SetStateAction<string>) =>
    setStaffServicesField("editError", value);
  const setEditForm = (value: SetStateAction<EditServiceFormState | null>) =>
    setStaffServicesField("editForm", value);
  const [providerServices, setProviderServices] = useState<ServiceItem[]>([]);
  const [providerServicesLoading, setProviderServicesLoading] = useState(false);
  const [providerServicesError, setProviderServicesError] = useState("");
  const [editProviderServices, setEditProviderServices] = useState<ServiceItem[]>([]);
  const [editProviderServicesLoading, setEditProviderServicesLoading] = useState(false);
  const [editProviderServicesError, setEditProviderServicesError] = useState("");
  // The open orders of the patient in the create or edit form: a service
  // linked to one counts for its «non-medical services» gate (QA 2026-11-11 L1).
  const orderPatientId = createOpen ? createForm.patientId : editMode ? editForm?.patientId ?? "" : "";
  const [patientOrders, setPatientOrders] = useState<ServiceOrderOption[]>([]);
  useEffect(() => {
    let cancelled = false;
    if (!orderPatientId) {
      setPatientOrders([]);
      return () => {
        cancelled = true;
      };
    }
    apiFetch<ServiceOrderOption[]>(`/orders?patient_id=${encodeURIComponent(orderPatientId)}`)
      .then((rows) => {
        if (!cancelled) setPatientOrders(openServiceOrders(rows));
      })
      .catch(() => {
        if (!cancelled) setPatientOrders([]);
      });
    return () => {
      cancelled = true;
    };
  }, [orderPatientId]);
  const orderFieldLabel = lang === "de" ? "Auftrag" : "Заказ";
  const noOrderLabel = lang === "de" ? "Ohne Auftrag" : "Без заказа";

  const {
    canCreateService,
    canEditService,
    canEditProtectedServiceFields,
    canEditServiceCostEstimate,
  } = servicesPermissions(user);
  // The concierge edits the internal estimate alone, without provider,
  // quantity and price (owner decision 2026-11-12).
  const editsCostEstimateOnly = canEditServiceCostEstimate && !canEditProtectedServiceFields;

  useDebouncedRealtimeSubscription(STAFF_SERVICES_REALTIME_EVENTS, () => {
    clearApiCache("/concierge-services");
    dispatchStaffServicesState({ type: "bump-version" });
  }, 250);

  const baseColumns = useMemo(() => buildServiceColumns(t, lang), [lang, t]);
  const columns = useMemo<ColumnDef<StaffConciergeService>[]>(() => {
    const frozenSet = new Set(frozenColumns);
    return baseColumns.map((column) => ({
      ...column,
      pinned: frozenSet.has(column.id) ? "left" : column.pinned === "right" ? "right" : undefined,
    }));
  }, [baseColumns, frozenColumns]);

  const accessors = useMemo(() => {
    const map: Record<string, ColumnDef<StaffConciergeService>["accessor"]> = {};
    for (const column of columns) map[column.id] = column.accessor;
    return map;
  }, [columns]);

  const visibleRows = useMemo(() => {
    const filtered = applyFilters(items, filterPredicates, { accessors });
    return applySort(filtered, sortStack, { accessors });
  }, [accessors, filterPredicates, items, sortStack]);
  const servicesPaginationResetKey = JSON.stringify({
    filterPredicates,
    mineOnly,
    search,
    sortStack,
    taxonomyNodeId,
  });
  const [servicesPaginationState, setServicesPaginationState] = useState(() => ({
    pageIndex: 0,
    resetKey: servicesPaginationResetKey,
  }));
  const servicesPageIndex = servicesPaginationState.resetKey === servicesPaginationResetKey
    ? servicesPaginationState.pageIndex
    : 0;
  const servicesTotalPages = Math.max(
    1,
    Math.ceil(visibleRows.length / STAFF_SERVICES_PAGE_SIZE),
  );
  const safeServicesPageIndex = Math.min(servicesPageIndex, servicesTotalPages - 1);
  const pagedVisibleRows = useMemo(() => {
    const start = safeServicesPageIndex * STAFF_SERVICES_PAGE_SIZE;
    return visibleRows.slice(start, start + STAFF_SERVICES_PAGE_SIZE);
  }, [safeServicesPageIndex, visibleRows]);

  function handleServicesPageChange(pageIndex: number) {
    setServicesPaginationState({
      pageIndex,
      resetKey: servicesPaginationResetKey,
    });
  }

  // A concierge creates services for itself; others pick the concierge
  // explicitly instead of getting the first one of the list.
  const defaultConciergeId = useMemo(
    () => (user?.role === "concierge" ? user.id : ""),
    [user?.id, user?.role],
  );

  const selectedPatient = useMemo(
    () => patients.find((patient) => patient.id === createForm.patientId) ?? null,
    [createForm.patientId, patients],
  );
  const selectedService = useMemo(
    () => items.find((item) => item.id === selectedServiceId) ?? null,
    [items, selectedServiceId],
  );
  // The own fields follow the service kind (rides) or the chosen category.
  const createDetailsKind = serviceDetailsKind(
    createForm.serviceKind,
    taxonomyCodeOf(createForm.taxonomyNodeId, taxonomyNodes),
  );
  const editDetailsKind = editForm
    ? serviceDetailsKind(
        editForm.serviceKind,
        taxonomyCodeOf(editForm.taxonomyNodeId, taxonomyNodes, {
          id: selectedService?.taxonomy_node_id,
          code: selectedService?.taxonomy_node_code,
        }),
      )
    : null;
  const selectedServiceDetailsRows = serviceDetailsRows(
    selectedService?.details_kind,
    selectedService?.details,
    lang,
  );
  const setCreateDetailsField = (key: ServiceDetailsKey, value: string) =>
    setCreateForm((current) => ({ ...current, details: { ...current.details, [key]: value } }));
  const setEditDetailsField = (key: ServiceDetailsKey, value: string) =>
    setEditForm((current) =>
      current ? { ...current, details: { ...current.details, [key]: value } } : current,
    );
  const selectedProviderService = useMemo(
    () =>
      providerServices.find((service) => service.id === createForm.providerServiceId) ??
      null,
    [createForm.providerServiceId, providerServices],
  );
  const selectedProviderServiceUnitPrice = useMemo(
    () => providerServiceUnitPrice(selectedProviderService),
    [selectedProviderService],
  );
  const selectedProviderServiceTotal = useMemo(
    () => calculatedServiceTotal(selectedProviderService, createForm.quantity),
    [createForm.quantity, selectedProviderService],
  );
  const selectedEditProviderService = useMemo(
    () =>
      editProviderServices.find((service) => service.id === editForm?.providerServiceId) ??
      null,
    [editForm?.providerServiceId, editProviderServices],
  );
  const selectedEditProviderServiceUnitPrice = useMemo(
    () => providerServiceUnitPrice(selectedEditProviderService),
    [selectedEditProviderService],
  );
  // The amounts of a billed service are locked (the server refuses changes).
  const amountsLocked = selectedService ? isConciergeServiceFinancialLocked(selectedService) : false;
  const selectedEditProviderServiceTotal = useMemo(
    () =>
      editForm
        ? calculatedServiceTotal(selectedEditProviderService, editForm.quantity)
        : null,
    [editForm, selectedEditProviderService],
  );

  const lastAutoTitleRef = useRef<string>("");
  // The estimate the catalogue item filled in last: a catalogue change
  // replaces only that value or an empty field, never a typed one (QA D-4).
  const lastAutoCostEstimateRef = useRef<string>("");

  const handleServiceKindChange = (nextKind: string) => {
    const nextAutoTitle = serviceKindLabel(nextKind, t);
    const previousAutoTitle = lastAutoTitleRef.current;
    setCreateForm((current) => {
      const userEditedTitle =
        current.title.trim().length > 0 && current.title !== previousAutoTitle;
      const nextTitle = userEditedTitle ? current.title : nextAutoTitle;
      return { ...current, serviceKind: nextKind, title: nextTitle };
    });
    lastAutoTitleRef.current = nextAutoTitle;
  };

  const openCreateSheet = useCallback(() => {
    setCreateError("");
    setCreateForm(blankCreateServiceForm(defaultConciergeId));
    lastAutoTitleRef.current = "";
    lastAutoCostEstimateRef.current = "";
    setCreateOpen(true);
  }, [defaultConciergeId]);

  const closeCreateSheet = useCallback(() => {
    setCreateOpen(false);
    setCreateError("");
    setCreateBusy(false);
    setCreateForm(blankCreateServiceForm(defaultConciergeId));
    lastAutoTitleRef.current = "";
    lastAutoCostEstimateRef.current = "";
  }, [defaultConciergeId]);

  const openServiceDetail = useCallback((service: StaffConciergeService) => {
    setSelectedServiceId(service.id);
    setEditMode(false);
    setEditError("");
    setEditBusy(false);
    setEditForm(null);
  }, []);

  const closeServiceDetail = useCallback(() => {
    setSelectedServiceId(null);
    setEditMode(false);
    setEditError("");
    setEditBusy(false);
    setEditForm(null);
  }, []);

  // `?service=<id>` (a bell notification about a service, e.g. a patient
  // request) opens that service once the list has it (concierge QA D-2).
  // `?patient=<id>&order=<id>&create=1` (from an order's planning workspace)
  // opens the create modal prefilled with that patient and order.
  const [searchParams, setSearchParams] = useSearchParams();
  const deepLinkedServiceId = searchParams.get("service");
  const deepLinkedCreate = searchParams.get("create") === "1";
  const deepLinkedPatientId = searchParams.get("patient")?.trim() ?? "";
  const deepLinkedOrderId = searchParams.get("order")?.trim() ?? "";
  const deepLinkCreateHandledRef = useRef(false);
  useEffect(() => {
    if (!deepLinkedServiceId || loading) return;
    let cancelled = false;
    const clearParam = () =>
      setSearchParams(
        (current) => {
          const next = new URLSearchParams(current);
          next.delete("service");
          return next;
        },
        { replace: true },
      );
    const target = items.find((item) => item.id === deepLinkedServiceId);
    if (target) {
      openServiceDetail(target);
      clearParam();
      return;
    }
    // Fallback to direct detail fetch so notifications/links beyond LIMIT 200
    // or created within the 10s client cache still open cleanly.
    void apiFetch<StaffConciergeService>(
      `/concierge-services/${encodeURIComponent(deepLinkedServiceId)}`,
      { forceFresh: true },
    )
      .then((fetched) => {
        if (!cancelled && fetched) {
          openServiceDetail(fetched);
        }
      })
      .catch(() => {})
      .finally(() => {
        if (!cancelled) clearParam();
      });
    return () => {
      cancelled = true;
    };
  }, [deepLinkedServiceId, items, loading, openServiceDetail, setSearchParams]);

  useEffect(() => {
    if (!deepLinkedCreate) {
      deepLinkCreateHandledRef.current = false;
      return;
    }
    if (!canCreateService || deepLinkCreateHandledRef.current) return;
    deepLinkCreateHandledRef.current = true;
    setCreateError("");
    setCreateForm({
      ...blankCreateServiceForm(defaultConciergeId),
      patientId: deepLinkedPatientId,
      orderId: deepLinkedPatientId ? deepLinkedOrderId : "",
    });
    lastAutoTitleRef.current = "";
    lastAutoCostEstimateRef.current = "";
    setCreateOpen(true);
    setSearchParams(
      (current) => {
        const next = new URLSearchParams(current);
        next.delete("create");
        return next;
      },
      { replace: true },
    );
  }, [
    canCreateService,
    deepLinkedCreate,
    deepLinkedOrderId,
    deepLinkedPatientId,
    defaultConciergeId,
    setSearchParams,
  ]);

  const openEditService = useCallback(() => {
    if (!selectedService) return;
    setEditError("");
    setEditForm(buildEditServiceForm(selectedService, lang));
    setEditMode(true);
  }, [selectedService]);

  const closeEditService = useCallback(() => {
    setEditMode(false);
    setEditError("");
    setEditBusy(false);
    setEditForm(null);
  }, []);

  const handleColumnFreezeChange = useCallback((columnId: string, frozen: boolean) => {
    if (frozen) {
      setFrozenColumns((current) =>
        current.includes(columnId) || current.length >= MAX_FROZEN_COLUMNS
          ? current
          : [...current, columnId],
      );
    } else {
      setFrozenColumns((current) => current.filter((id) => id !== columnId));
    }
  }, []);

  useEffect(() => {
    let cancelled = false;

    async function loadLookups() {
      dispatchStaffServicesState({ type: "lookups-start" });
      try {
        const [patientRows, providerRows, staffRows, taxonomy] = await Promise.all([
          canCreateService
            ? apiFetch<PatientOption[]>("/patients?active_only=true", {
                cacheTtlMs: SERVICE_LOOKUPS_CACHE_TTL_MS,
              })
            : Promise.resolve([]),
          canCreateService
            ? apiFetch<ProviderOption[]>("/providers?provider_type=non_medical&active_only=true", {
                cacheTtlMs: SERVICE_LOOKUPS_CACHE_TTL_MS,
              })
            : Promise.resolve([]),
          canCreateService
            ? apiFetch<StaffOption[]>("/appointments/meta/staff", {
                cacheTtlMs: SERVICE_LOOKUPS_CACHE_TTL_MS,
              })
            : Promise.resolve([]),
          fetchProviderTaxonomy("non_medical"),
        ]);
        if (cancelled) return;
        dispatchStaffServicesState({
          type: "lookups-success",
          patients: patientRows,
          providers: providerRows.filter((provider) => provider.provider_type === "non_medical"),
          taxonomyNodes: taxonomy.nodes.filter((node) => node.is_active),
          conciergeStaff: staffRows.filter((member) => member.role === "concierge"),
        });
      } catch (err) {
        if (cancelled) return;
        dispatchStaffServicesState({
          type: "lookups-error",
          message:
            err instanceof Error
              ? err.message
              : t.staff_services_lookup_failed,
        });
      }
    }

    void loadLookups();
    return () => {
      cancelled = true;
    };
  }, [canCreateService, t]);

  useEffect(() => {
    let cancelled = false;

    if (!createOpen || !createForm.providerId) {
      setProviderServices([]);
      setProviderServicesError("");
      setProviderServicesLoading(false);
      dispatchStaffServicesState({
        type: "update",
        updater: (state) =>
          state.createForm.providerServiceId
            ? {
                ...state,
                createForm: {
                  ...state.createForm,
                  providerServiceId: "",
                },
              }
            : state,
      });
      return () => {
        cancelled = true;
      };
    }

    setProviderServicesLoading(true);
    setProviderServicesError("");
    fetchProviderDetail(createForm.providerId)
      .then((provider) => {
        if (cancelled) return;
        setProviderServices(provider.services);
        dispatchStaffServicesState({
          type: "update",
          updater: (state) => {
            if (
              !state.createForm.providerServiceId ||
              provider.services.some((service) => service.id === state.createForm.providerServiceId)
            ) {
              return state;
            }
            return {
              ...state,
              createForm: {
                ...state.createForm,
                providerServiceId: "",
              },
            };
          },
        });
      })
      .catch((err) => {
        if (cancelled) return;
        setProviderServices([]);
        setProviderServicesError(
          err instanceof Error ? err.message : t.staff_services_lookup_failed,
        );
      })
      .finally(() => {
        if (!cancelled) setProviderServicesLoading(false);
      });

    return () => {
      cancelled = true;
    };
  }, [createForm.providerId, createOpen, t.staff_services_lookup_failed]);

  useEffect(() => {
    let cancelled = false;

    if (!canEditProtectedServiceFields || !editMode || !editForm?.providerId) {
      setEditProviderServices([]);
      setEditProviderServicesError("");
      setEditProviderServicesLoading(false);
      return () => {
        cancelled = true;
      };
    }

    setEditProviderServicesLoading(true);
    setEditProviderServicesError("");
    fetchProviderDetail(editForm.providerId)
      .then((provider) => {
        if (cancelled) return;
        setEditProviderServices(provider.services);
        dispatchStaffServicesState({
          type: "update",
          updater: (state) => {
            if (
              !state.editForm?.providerServiceId ||
              provider.services.some((service) => service.id === state.editForm?.providerServiceId)
            ) {
              return state;
            }
            return {
              ...state,
              editForm: {
                ...state.editForm,
                providerServiceId: "",
              },
            };
          },
        });
      })
      .catch((err) => {
        if (cancelled) return;
        setEditProviderServices([]);
        setEditProviderServicesError(
          err instanceof Error ? err.message : t.staff_services_lookup_failed,
        );
      })
      .finally(() => {
        if (!cancelled) setEditProviderServicesLoading(false);
      });

    return () => {
      cancelled = true;
    };
  }, [canEditProtectedServiceFields, editForm?.providerId, editMode, t.staff_services_lookup_failed]);

  useEffect(() => {
    let cancelled = false;

    async function load() {
      dispatchStaffServicesState({ type: "services-load-start" });

      try {
        const rows = await apiFetch<StaffConciergeService[]>(
          buildServicesPath({
            search,
            mineOnly,
            taxonomyNodeId,
            patientId: deepLinkedCreate ? "" : deepLinkedPatientId,
            orderId: deepLinkedCreate ? "" : deepLinkedOrderId,
          }),
          { cacheTtlMs: STAFF_SERVICES_CACHE_TTL_MS },
        );
        if (cancelled) return;
        startTransition(() => {
          dispatchStaffServicesState({ type: "services-load-success", items: rows });
        });
      } catch (err) {
        if (cancelled) return;
        dispatchStaffServicesState({
          type: "services-load-error",
          message:
            err instanceof Error
              ? err.message
              : t.staff_services_load_failed,
        });
      }
    }

    void load();
    return () => {
      cancelled = true;
    };
  }, [deepLinkedCreate, deepLinkedOrderId, deepLinkedPatientId, mineOnly, search, t, taxonomyNodeId, version]);

  async function handleCreateService(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setCreateError("");

    const title = createForm.title.trim();
    if (!createForm.patientId) {
      setCreateError(t.staff_services_patient_required);
      return;
    }
    if (!title) {
      setCreateError(t.staff_services_title_required);
      return;
    }

    const quantity = integerInputValue(createForm.quantity);
    if (!Number.isFinite(quantity) || quantity <= 0) {
      setCreateError(t.staff_services_quantity_integer_required);
      return;
    }

    const calculatedCostEstimate =
      selectedProviderServiceTotal === null
        ? null
        : roundCents(selectedProviderServiceTotal);
    // A typed estimate wins; the catalogue total only fills an empty field (D-4).
    const costEstimate =
      optionalMoney(createForm.costEstimate) ?? calculatedCostEstimate;
    const actualCost = optionalMoney(createForm.actualCost);
    if (Number.isNaN(costEstimate) || Number.isNaN(actualCost)) {
      setCreateError(t.staff_services_cost_invalid);
      return;
    }
    // Never negative, like the server (D-1).
    if ((costEstimate ?? 0) < 0 || (actualCost ?? 0) < 0) {
      setCreateError(moneyInputMessage("negative", lang));
      return;
    }

    const currency = createForm.currency.trim().toUpperCase() || "EUR";
    if (currency.length !== 3) {
      setCreateError(t.staff_services_currency_invalid);
      return;
    }
    const detailsError = serviceDetailsError(createDetailsKind, createForm.details, lang);
    if (detailsError) {
      setCreateError(detailsError);
      return;
    }

    setCreateBusy(true);
    try {
      const created = await apiFetch<StaffConciergeService>("/concierge-services", {
        method: "POST",
        body: JSON.stringify({
          patient_id: createForm.patientId,
          order_id: createForm.orderId || null,
          provider_id: createForm.providerId || null,
          provider_service_id: createForm.providerServiceId || null,
          taxonomy_node_id: createForm.taxonomyNodeId || null,
          assigned_concierge_id: createForm.assignedConciergeId || null,
          service_kind: createForm.serviceKind,
          title,
          booking_reference: createForm.bookingReference.trim() || null,
          vendor_name: createForm.vendorName.trim() || null,
          vendor_contact: createForm.vendorContact.trim() || null,
          starts_at: createForm.startsAt ? toRfc3339(createForm.startsAt) : null,
          ends_at: createForm.endsAt ? toRfc3339(createForm.endsAt) : null,
          cost_estimate: costEstimate,
          actual_cost: actualCost,
          quantity,
          unit_price: selectedProviderServiceUnitPrice,
          currency,
          service_notes: createForm.serviceNotes.trim() || null,
          patient_visible_note: createForm.patientVisibleNote.trim() || null,
          billing_notes: createForm.billingNotes.trim() || null,
          details: serviceDetailsPayload(createDetailsKind, createForm.details),
        }),
      });
      clearApiCache("/concierge-services");
      dispatchStaffServicesState({
        type: "create-success",
        created,
        defaultConciergeId,
      });
    } catch (err) {
      setCreateError(
        err instanceof Error
          ? err.message
          : t.staff_services_create_failed,
      );
    } finally {
      setCreateBusy(false);
    }
  }

  async function handleEditServiceSave() {
    if (!selectedService || !editForm) return;
    setEditError("");

    const title = editForm.title.trim();
    if (canEditProtectedServiceFields && !title) {
      setEditError(t.staff_services_title_required);
      return;
    }

    const actualCost = optionalMoney(editForm.actualCost);
    if (Number.isNaN(actualCost)) {
      setEditError(t.staff_services_cost_invalid);
      return;
    }

    let quantity = 1;
    let costEstimate: number | null = null;
    let currency = "EUR";

    if (canEditProtectedServiceFields) {
      quantity = integerInputValue(editForm.quantity);
      if (!Number.isFinite(quantity) || quantity <= 0) {
        setEditError(t.staff_services_quantity_integer_required);
        return;
      }

      const providerServiceChanged =
        (editForm.providerServiceId || "") !== (selectedService.provider_service_id ?? "");
      const quantityChanged =
        Math.abs(quantity - (Number(selectedService.quantity) || 1)) >= 0.005;
      const calculatedCostEstimate =
        selectedEditProviderServiceTotal === null
          ? null
          : roundCents(selectedEditProviderServiceTotal);
      const parsedFormCostEstimate = optionalMoney(editForm.costEstimate);
      if (Number.isNaN(parsedFormCostEstimate)) {
        setEditError(t.staff_services_cost_invalid);
        return;
      }
      costEstimate = amountsLocked
        ? selectedService.cost_estimate === null || selectedService.cost_estimate === undefined
          ? null
          : Number(selectedService.cost_estimate)
        : providerServiceChanged || quantityChanged
          ? (calculatedCostEstimate ?? parsedFormCostEstimate)
          : (parsedFormCostEstimate ?? calculatedCostEstimate);

      currency = amountsLocked
        ? (selectedService.currency || "EUR").trim().toUpperCase()
        : editForm.currency.trim().toUpperCase() || "EUR";
      if (currency.length !== 3) {
        setEditError(t.staff_services_currency_invalid);
        return;
      }
    } else if (editsCostEstimateOnly) {
      costEstimate = optionalMoney(editForm.costEstimate);
      if (Number.isNaN(costEstimate)) {
        setEditError(t.staff_services_cost_invalid);
        return;
      }
    }

    if ((costEstimate ?? 0) < 0 || (actualCost ?? 0) < 0) {
      setEditError(moneyInputMessage("negative", lang));
      return;
    }
    const detailsError = serviceDetailsError(editDetailsKind, editForm.details, lang);
    if (detailsError) {
      setEditError(detailsError);
      return;
    }

    const operationalPayload: ConciergeServiceUpdatePayload = {
      status: editForm.status,
      booking_reference: editForm.bookingReference.trim() || null,
      vendor_name: editForm.vendorName.trim() || null,
      vendor_contact: editForm.vendorContact.trim() || null,
      starts_at: editForm.startsAt ? toRfc3339(editForm.startsAt) : null,
      ends_at: editForm.endsAt ? toRfc3339(editForm.endsAt) : null,
      actual_cost: amountsLocked
        ? selectedService.actual_cost === null || selectedService.actual_cost === undefined
          ? null
          : Number(selectedService.actual_cost)
        : actualCost,
      service_notes: editForm.serviceNotes.trim() || null,
      patient_visible_note: editForm.patientVisibleNote.trim() || null,
      details: serviceDetailsPayload(editDetailsKind, editForm.details),
    };
    const editUnitPricePayload = amountsLocked
      ? selectedService.unit_price === null || selectedService.unit_price === undefined
        ? null
        : Number(selectedService.unit_price)
      : (editForm.providerServiceId || "") !== (selectedService.provider_service_id ?? "")
        ? selectedEditProviderServiceUnitPrice
        : selectedService.unit_price !== null && selectedService.unit_price !== undefined
          ? Number(selectedService.unit_price)
          : selectedEditProviderServiceUnitPrice;
    const updatePayload: ConciergeServiceUpdatePayload =
      canEditProtectedServiceFields
        ? {
            provider_id: amountsLocked ? (selectedService.provider_id ?? null) : (editForm.providerId || null),
            provider_service_id: amountsLocked
              ? (selectedService.provider_service_id ?? null)
              : (editForm.providerServiceId || null),
            taxonomy_node_id: editForm.taxonomyNodeId || null,
            assigned_concierge_id: editForm.assignedConciergeId || null,
            service_kind: editForm.serviceKind,
            title,
            billing_status: editForm.billingStatus,
            cost_estimate: costEstimate,
            quantity: amountsLocked ? (Number(selectedService.quantity) || 1) : quantity,
            unit_price: editUnitPricePayload,
            currency,
            billing_notes: editForm.billingNotes.trim() || null,
            ...operationalPayload,
          }
        : editsCostEstimateOnly && !amountsLocked
          ? { ...operationalPayload, cost_estimate: costEstimate }
          : operationalPayload;

    setEditBusy(true);
    try {
      let updated = await apiFetch<StaffConciergeService>(
        `/concierge-services/${selectedService.id}/update`,
        {
          method: "POST",
          body: JSON.stringify(updatePayload),
        },
      );
      // The order link has its own call; a service with an appointment
      // belongs to the appointment's order (QA 2026-11-11 L1).
      const currentOrderId = selectedService.order_linked_directly ? selectedService.order_id ?? "" : "";
      if (!selectedService.appointment_id && editForm.orderId !== currentOrderId) {
        updated = await apiFetch<StaffConciergeService>(
          `/concierge-services/${selectedService.id}/order`,
          {
            method: "POST",
            body: JSON.stringify({ order_id: editForm.orderId || null }),
          },
        );
      }
      clearApiCache("/concierge-services");
      dispatchStaffServicesState({ type: "update-success", updated });
    } catch (err) {
      // A service is not completed before the day it starts (QA C-3).
      if (err instanceof ApiRequestError && err.code === "concierge_service_completion_before_start") {
        setEditError(
          lang === "de"
            ? "Der Service kann erst ab seinem Starttag abgeschlossen werden."
            : "Сервис можно завершить не раньше дня его начала.",
        );
        return;
      }
      setEditError(err instanceof Error ? err.message : t.common_failed_update);
    } finally {
      setEditBusy(false);
    }
  }


  const operatorLabels = useMemo(
    () => ({
      contains: t.filter_op_contains,
      does_not_contain: t.filter_op_does_not_contain,
      is_empty: t.filter_op_is_empty,
      is_not_empty: t.filter_op_is_not_empty,
      is: t.filter_op_is,
      is_not: t.filter_op_is_not,
      is_any_of: t.filter_op_is_any_of,
      is_none_of: t.filter_op_is_none_of,
      has_any: t.filter_op_has_any,
      has_all: t.filter_op_has_all,
      has_none: t.filter_op_has_none,
      before: t.filter_op_before,
      after: t.filter_op_after,
      between: t.filter_op_between,
      last_n_days: t.filter_op_last_n_days,
      equals: t.filter_op_equals,
    }),
    [t],
  );

  if (loading) {
    return (
      <div className="flex min-h-[60vh] items-center justify-center">
        <div className="flex items-center gap-3 rounded-full border border-border bg-card px-5 py-3 text-sm text-muted-foreground shadow-sm">
          <LoaderCircle className="size-4 animate-spin" />
          {t.staff_services_loading}
        </div>
      </div>
    );
  }

  return (
    <div className="space-y-4">
      <PageHeader
        title={t.staff_services_title}
        actions={
          canCreateService ? (
            <Button
              type="button"
              size="sm"
              onClick={openCreateSheet}
              disabled={lookupsLoading && patients.length === 0}
            >
              <Plus className="size-3.5" />
              {t.staff_services_add_service}
            </Button>
          ) : null
        }
      />

      {error ? (
        <div className="rounded-xl border border-rose-200 bg-rose-50 px-4 py-3 text-sm text-rose-700">
          {error}
        </div>
      ) : null}
      {lookupError ? (
        <div className="rounded-xl border border-amber-200 bg-amber-50 px-4 py-3 text-sm text-amber-800">
          {lookupError}
        </div>
      ) : null}

      <div className="overflow-hidden rounded-lg border border-border/70 bg-card shadow-sm">
        <div className="relative z-30 flex flex-wrap items-end gap-2 border-b border-border/70 bg-card px-3 py-2 sm:gap-1.5">
          <ToolbarField label={t.common_search} className="min-w-0 flex-[1_1_12rem] sm:min-w-[220px] sm:flex-1 sm:max-w-sm">
          <div className="relative">
            <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
            <Input
              value={search}
              onChange={(event) => setSearch(event.target.value)}
              placeholder={t.staff_services_search_placeholder}
              className="h-8 w-full rounded-md bg-field pl-8 text-xs"
            />
          </div>
          </ToolbarField>

          <label className="flex h-8 shrink-0 items-center gap-1.5 self-end rounded-md border border-input bg-field px-2.5 text-xs text-foreground">
            <input
              type="checkbox"
              checked={mineOnly}
              onChange={(event) => setMineOnly(event.target.checked)}
              className={checkboxClass}
            />
            {t.staff_services_mine}
          </label>

          <ToolbarField label={t.services_category} className="w-full sm:w-auto">
          <ProviderTaxonomyCascadeSelect
            value={taxonomyNodeId}
            nodes={taxonomyNodes}
            providerType="non_medical"
            mode="any"
            placeholder={t.services_category}
            allLabel={t.services_all_categories}
            containerClassName="w-full sm:w-auto sm:shrink-0"
            selectClassName="h-8 w-full min-w-0 rounded-md bg-field text-xs sm:w-auto sm:min-w-[180px]"
            disabled={lookupsLoading && taxonomyNodes.length === 0}
            aria-label={t.services_category}
            onChange={setTaxonomyNodeId}
          />
          </ToolbarField>

          <FilterBuilder
            columns={columns}
            rows={items}
            filters={filterPredicates}
            onChange={setFilterPredicates}
            translations={{
              addFilter: t.table_filter,
              clearAll: t.common_clear,
              searchPlaceholder: t.table_filter_search_fields,
              noFields: t.table_filter_no_fields,
              remove: t.table_filter_remove,
              valuePlaceholder: t.common_value,
              yes: t.common_yes,
              no: t.common_no,
              operatorLabels,
            }}
          />

          <SortBuilder
            columns={columns}
            value={sortStack}
            onChange={setSortStack}
            translations={{
              addSort: t.table_sort_add,
              clearAll: t.table_sort_clear,
              ascending: t.table_sort_ascending,
              descending: t.table_sort_descending,
              emptyHint: t.common_sort,
              moveUp: t.table_sort_move_up,
              moveDown: t.table_sort_move_down,
              remove: t.table_sort_remove,
            }}
          />

          <div className="flex items-center gap-1">
            <ColumnVisibilityMenu
              columns={columns}
              hiddenColumns={hiddenColumns}
              onChange={setHiddenColumns}
              defaultHidden={[]}
              frozenColumns={frozenColumns}
              onFrozenColumnsChange={setFrozenColumns}
              defaultFrozen={DEFAULT_FROZEN_COLUMNS}
              maxFrozenColumns={MAX_FROZEN_COLUMNS}
              buttonLabel={t.table_columns}
              searchPlaceholder={t.table_columns_search}
              resetLabel={t.common_reset}
              showAllLabel={t.table_columns_show_all}
              hideAllLabel={t.table_columns_hide_all}
              noMatchLabel={t.common_no_results}
              requiredNoteLabel={t.table_columns_required}
              freezeLabel={t.table_columns_freeze}
              unfreezeLabel={t.table_columns_unfreeze}
              frozenNoteLabel={t.table_columns_frozen}
            />
          </div>

          <div className="ml-auto flex shrink-0 items-center gap-1.5">
            <Button
              type="button"
              variant="outline"
              size="icon-sm"
              title={t.common_refresh}
              aria-label={t.common_refresh}
              onClick={() => dispatchStaffServicesState({ type: "bump-version" })}
            >
              <RefreshCw className={cn("size-3.5", refreshing && "animate-spin")} />
            </Button>
          </div>
        </div>

        <ServicesPager
          pageIndex={safeServicesPageIndex}
          totalPages={servicesTotalPages}
          totalRows={visibleRows.length}
          previousLabel={t.pagination_previous}
          nextLabel={t.pagination_next}
          onPageChange={handleServicesPageChange}
        />

        {items.length === 0 ? (
          <div className="p-6">
            <EmptyCell>{t.staff_services_empty}</EmptyCell>
          </div>
        ) : (
          <DataTable
            rows={pagedVisibleRows}
            columns={columns}
            hiddenColumns={hiddenColumns}
            sort={sortStack}
            onSortChange={setSortStack}
            onColumnFreezeChange={handleColumnFreezeChange}
            isColumnFreezeDisabled={(column, nextFrozen) =>
              nextFrozen &&
              !frozenColumns.includes(column.id) &&
              frozenColumns.length >= MAX_FROZEN_COLUMNS
            }
            density={density}
            mobilePrimaryColumnId="title"
            rowId={(row) => row.id}
            activeRowId={selectedServiceId}
            onRowClick={openServiceDetail}
            className="min-h-[480px] rounded-none border-0 shadow-none"
          />
        )}
      </div>

      <Sheet requireChanges open={Boolean(selectedService)} onOpenChange={(open) => (!open ? closeServiceDetail() : undefined)}>
        <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-[720px]">
          {selectedService ? (
            <AdminSheetScaffold
              icon={SERVICE_KIND_ICONS[selectedService.service_kind] ?? ConciergeBell}
              title={selectedService.title}
              description={`${selectedService.patient_name} · ${serviceKindLabel(selectedService.service_kind, t)}`}
              bodyClassName="space-y-3 px-4 py-3"
              footer={
                editMode && editForm ? (
                  <SheetFormFooter
                    cancelLabel={t.common_cancel}
                    submitLabel={t.common_save}
                    submittingLabel={t.common_save}
                    submitting={editBusy}
                    submitDisabled={
                      editBusy ||
                      (canEditProtectedServiceFields && editProviderServicesLoading)
                    }
                    onCancel={closeEditService}
                    onSubmit={handleEditServiceSave}
                  />
                ) : undefined
              }
            >
              {editError ? (
                <div className="rounded-xl border border-rose-200 bg-rose-50 px-4 py-3 text-sm text-rose-700">
                  {editError}
                </div>
              ) : null}
              {editMode && editForm ? (
                <>
                  <Section icon={ContactRound} title={t.staff_services_create_section_service}>
                    <div className="grid gap-3 md:grid-cols-2">
                      {canEditProtectedServiceFields ? (
                        <label className="space-y-1.5 text-sm">
                          <span className="text-xs font-medium text-muted-foreground">
                            {t.services_form_service_type}
                          </span>
                          <NativeComboboxSelect
                            value={editForm.serviceKind}
                            onChange={(event) =>
                              setEditForm((current) =>
                                current
                                  ? { ...current, serviceKind: event.target.value }
                                  : current,
                              )
                            }
                            className={formSelectClassName}
                          >
                            {SERVICE_KIND_OPTIONS.map((kind) => (
                              <option key={kind} value={kind}>
                                {serviceKindLabel(kind, t)}
                              </option>
                            ))}
                          </NativeComboboxSelect>
                        </label>
                      ) : null}
                      <label className="space-y-1.5 text-sm">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t.staff_services_column_status}
                        </span>
                        <NativeComboboxSelect
                          value={editForm.status}
                          onChange={(event) =>
                            setEditForm((current) =>
                              current ? { ...current, status: event.target.value } : current,
                            )
                          }
                          className={formSelectClassName}
                        >
                          {/* Only the moves the server accepts; booked and confirmed come from the provider booking. */}
                          {conciergeServiceStatusOptions(
                            selectedService?.status ?? editForm.status,
                            user?.role === "ceo" || user?.role === "patient_manager",
                            selectedService?.allowed_statuses,
                          ).map((status) => (
                            <option key={status} value={status}>
                              {serviceStatusLabel(status, t)}
                            </option>
                          ))}
                        </NativeComboboxSelect>
                      </label>
                      {canEditProtectedServiceFields ? (
                        <label className="space-y-1.5 text-sm md:col-span-2">
                          <span className="text-xs font-medium text-muted-foreground">
                            {t.staff_services_form_title}
                          </span>
                          <Input
                            value={editForm.title}
                            onChange={(event) =>
                              setEditForm((current) =>
                                current ? { ...current, title: event.target.value } : current,
                              )
                            }
                            className={formInputClassName}
                            required
                          />
                        </label>
                      ) : null}
                      <label className="space-y-1.5 text-sm md:col-span-2">
                        <span className="text-xs font-medium text-muted-foreground">{orderFieldLabel}</span>
                        {selectedService.appointment_id ? (
                          // A service with an appointment belongs to the appointment's order.
                          <span className="block text-sm text-foreground">
                            {selectedService.order_number ?? noOrderLabel}
                          </span>
                        ) : (
                          <>
                            <NativeComboboxSelect
                              value={editForm.orderId}
                              onChange={(event) =>
                                setEditForm((current) =>
                                  current ? { ...current, orderId: event.target.value } : current,
                                )
                              }
                              className={formSelectClassName}
                              aria-label={orderFieldLabel}
                              missingValueLabel={selectedService.order_number ?? undefined}
                            >
                              <option value="">{noOrderLabel}</option>
                              {patientOrders.map((order) => (
                                <option key={order.id} value={order.id}>
                                  {order.order_number}
                                </option>
                              ))}
                            </NativeComboboxSelect>
                          </>
                        )}
                      </label>
                    </div>
                  </Section>

                  {canEditProtectedServiceFields ? (
                    <Section icon={UserRoundCheck} title={t.staff_services_create_section_assignment}>
                      <div className="grid gap-3 md:grid-cols-2">
                        <label className="space-y-1.5 text-sm md:col-span-2">
                          <span className="text-xs font-medium text-muted-foreground">
                            {t.staff_services_form_provider}
                          </span>
                          <ProviderSelectWithTaxonomyFilter
                            value={editForm.providerId}
                            providers={providers}
                            taxonomyNodes={taxonomyNodes}
                            providerType="non_medical"
                            taxonomyValue={editForm.taxonomyNodeId}
                            taxonomyMode="leaf"
                            providerDisabled={amountsLocked}
                            providerPlaceholder={t.staff_services_optional}
                            taxonomyPlaceholder={t.services_category}
                            taxonomyAllLabel={t.services_category}
                            containerClassName={providerPickerContainerClassName}
                            taxonomySelectClassName={formSelectClassName}
                            providerSelectClassName={formSelectClassName}
                            providerLabel={(provider) => providerOptionLabel(provider, lang)}
                            onTaxonomyChange={(taxonomyNodeId) =>
                              setEditForm((current) =>
                                current ? { ...current, taxonomyNodeId } : current,
                              )
                            }
                            onChange={(providerId) =>
                              setEditForm((current) =>
                                current
                                  ? { ...current, providerId, providerServiceId: "" }
                                  : current,
                              )
                            }
                          />
                        </label>
                        <label className="space-y-1.5 text-sm">
                          <span className="text-xs font-medium text-muted-foreground">
                            {t.staff_services_form_concierge}
                          </span>
                          <NativeComboboxSelect
                            value={editForm.assignedConciergeId}
                            onChange={(event) =>
                              setEditForm((current) =>
                                current
                                  ? { ...current, assignedConciergeId: event.target.value }
                                  : current,
                              )
                            }
                            className={formSelectClassName}
                          >
                            <option value="">{t.staff_services_unassigned}</option>
                            {conciergeStaff.map((member) => (
                              <option key={member.id} value={member.id}>
                                {member.name}
                              </option>
                            ))}
                          </NativeComboboxSelect>
                        </label>
                      </div>
                    </Section>
                  ) : null}

                  <Section icon={CalendarClock} title={t.staff_services_create_section_schedule}>
                    <div className="grid gap-3 md:grid-cols-2">
                      <label className="space-y-1.5 text-sm">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t.staff_services_form_start}
                        </span>
                        <Input
                          type="datetime-local"
                          value={editForm.startsAt}
                          onChange={(event) =>
                            setEditForm((current) =>
                              current ? { ...current, startsAt: event.target.value } : current,
                            )
                          }
                          className={formInputClassName}
                        />
                      </label>
                      <label className="space-y-1.5 text-sm">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t.staff_services_form_end}
                        </span>
                        <Input
                          type="datetime-local"
                          value={editForm.endsAt}
                          onChange={(event) =>
                            setEditForm((current) =>
                              current ? { ...current, endsAt: event.target.value } : current,
                            )
                          }
                          className={formInputClassName}
                        />
                      </label>
                    </div>
                  </Section>

                  <Section icon={WalletCards} title={t.staff_services_create_section_finance}>
                    <div className="grid gap-3 md:grid-cols-2">
                      {canEditProtectedServiceFields ? (
                        <>
                          <label className="space-y-1.5 text-sm md:col-span-2">
                            <span className="text-xs font-medium text-muted-foreground">
                              {t.providers_services}
                            </span>
                            <NativeComboboxSelect
                              value={editForm.providerServiceId}
                              onChange={(event) => {
                                const providerServiceId = event.target.value;
                                const service =
                                  editProviderServices.find((item) => item.id === providerServiceId) ??
                                  null;
                                const nextTotal = calculatedServiceTotal(
                                  service,
                                  editForm.quantity,
                                );
                                setEditForm((current) =>
                                  current
                                    ? {
                                        ...current,
                                        providerServiceId,
                                        title:
                                          !current.title.trim() && service
                                            ? service.service_name
                                            : current.title,
                                        costEstimate:
                                          nextTotal === null
                                            ? current.costEstimate
                                            : formatMoneyInput(nextTotal),
                                        currency: service?.currency ?? current.currency,
                                      }
                                    : current,
                                );
                              }}
                              className={formSelectClassName}
                              disabled={
                                amountsLocked || !editForm.providerId || editProviderServicesLoading
                              }
                            >
                              <option value="">
                                {editProviderServicesLoading
                                  ? t.common_loading
                                  : t.staff_services_optional}
                              </option>
                              {editProviderServices.map((service) => (
                                <option key={service.id} value={service.id}>
                                  {providerServiceOptionLabel(service)}
                                </option>
                              ))}
                            </NativeComboboxSelect>
                          </label>
                          <label className="space-y-1.5 text-sm">
                            <span className="text-xs font-medium text-muted-foreground">
                              {t.invoices_workspace_quantity}
                            </span>
                            <Input
                              type="number"
                              min="1"
                              step="1"
                              inputMode="numeric"
                              value={editForm.quantity}
                              disabled={amountsLocked}
                              onChange={(event) => {
                                const quantity = event.target.value;
                                if (!/^\d*$/.test(quantity)) return;
                                const nextTotal = calculatedServiceTotal(
                                  selectedEditProviderService,
                                  quantity,
                                );
                                setEditForm((current) =>
                                  current
                                    ? {
                                        ...current,
                                        quantity,
                                        costEstimate:
                                          nextTotal === null
                                            ? current.costEstimate
                                            : formatMoneyInput(nextTotal),
                                      }
                                    : current,
                                );
                              }}
                              className={formInputClassName}
                            />
                          </label>
                          <label className="space-y-1.5 text-sm">
                            <span className="text-xs font-medium text-muted-foreground">
                              {t.providers_service_price}
                            </span>
                            <Input
                              readOnly
                              value={
                                selectedEditProviderServiceUnitPrice === null
                                  ? selectedService.unit_price
                                    ? formatMoneyInput(Number(selectedService.unit_price))
                                    : ""
                                  : formatMoneyInput(selectedEditProviderServiceUnitPrice)
                              }
                              className={formInputClassName}
                            />
                          </label>
                          <label className="space-y-1.5 text-sm">
                            <span className="text-xs font-medium text-muted-foreground">
                              {t.staff_services_form_cost_estimate}
                            </span>
                            <Input
                              inputMode="decimal"
                              readOnly={selectedEditProviderServiceTotal !== null || amountsLocked}
                              value={editForm.costEstimate}
                              onChange={(event) =>
                                setEditForm((current) =>
                                  current
                                    ? { ...current, costEstimate: event.target.value }
                                    : current,
                                )
                              }
                              className={formInputClassName}
                            />
                          </label>
                        </>
                      ) : null}
                      {editsCostEstimateOnly ? (
                        <label className="space-y-1.5 text-sm">
                          <span className="text-xs font-medium text-muted-foreground">
                            {t.staff_services_form_cost_estimate}
                            <PatientVisibilityMark visible={false} label={t.staff_services_hidden_from_patient} />
                          </span>
                          <Input
                            inputMode="decimal"
                            readOnly={amountsLocked}
                            value={editForm.costEstimate}
                            onChange={(event) =>
                              setEditForm((current) =>
                                current
                                  ? { ...current, costEstimate: event.target.value }
                                  : current,
                              )
                            }
                            className={formInputClassName}
                          />
                        </label>
                      ) : null}
                      <label className="space-y-1.5 text-sm">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t.staff_services_form_actual_cost}
                        </span>
                        <Input
                          inputMode="decimal"
                          value={editForm.actualCost}
                          readOnly={amountsLocked}
                          onChange={(event) =>
                            setEditForm((current) =>
                              current
                                ? { ...current, actualCost: event.target.value }
                                : current,
                            )
                          }
                          className={formInputClassName}
                        />
                        {selectedService ? (
                          <PostedReceiptsHint
                            serviceId={selectedService.id}
                            actualCost={editForm.actualCost}
                            currency={editForm.currency}
                            lang={lang}
                            enabled={readsServiceReceipts(
                              user?.role,
                              user?.id,
                              selectedService.assigned_concierge_id,
                            )}
                          />
                        ) : null}
                      </label>
                      {canEditProtectedServiceFields ? (
                        <>
                          <label className="space-y-1.5 text-sm">
                            <span className="text-xs font-medium text-muted-foreground">
                              {t.staff_services_form_currency}
                            </span>
                            <Input
                              value={editForm.currency}
                              readOnly={amountsLocked}
                              onChange={(event) =>
                                setEditForm((current) =>
                                  current ? { ...current, currency: event.target.value } : current,
                                )
                              }
                              className={formInputClassName}
                              maxLength={3}
                            />
                          </label>
                          <label className="space-y-1.5 text-sm">
                            <span className="text-xs font-medium text-muted-foreground">
                              {t.staff_services_column_billing}
                            </span>
                            <NativeComboboxSelect
                              value={editForm.billingStatus}
                              onChange={(event) =>
                                setEditForm((current) =>
                                  current
                                    ? { ...current, billingStatus: event.target.value }
                                    : current,
                                )
                              }
                              className={formSelectClassName}
                            >
                              {conciergeBillingStatusOptions(selectedService?.billing_status ?? editForm.billingStatus, selectedService?.allowed_billing_statuses).map((status) => (
                                <option key={status} value={status}>
                                  {billingStatusLabel(status, t)}
                                </option>
                              ))}
                            </NativeComboboxSelect>
                          </label>
                        </>
                      ) : null}
                    </div>
                    {canEditProtectedServiceFields && editProviderServicesError ? (
                      <p className="mt-2 text-xs text-rose-600">{editProviderServicesError}</p>
                    ) : null}
                  </Section>

                  {editDetailsKind ? (
                    <Section icon={ClipboardList} title={serviceDetailsTitle(editDetailsKind, lang)}>
                      <ServiceDetailsFields
                        kind={editDetailsKind}
                        value={editForm.details}
                        lang={lang}
                        onChange={setEditDetailsField}
                        inputClassName={formInputClassName}
                        textareaClassName={formTextareaClassName}
                        idPrefix="edit-service-details"
                      />
                      <p className="mt-2 text-xs text-muted-foreground">{t.staff_services_visible_to_patient}</p>
                    </Section>
                  ) : null}

                  <Section icon={NotebookPen} title={t.staff_services_create_section_vendor_notes}>
                    <div className="grid gap-3 md:grid-cols-2">
                      <label className="space-y-1.5 text-sm">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t.staff_services_form_booking_reference}
                          <PatientVisibilityMark visible label={t.staff_services_visible_to_patient} />
                        </span>
                        <Input
                          value={editForm.bookingReference}
                          onChange={(event) =>
                            setEditForm((current) =>
                              current
                                ? { ...current, bookingReference: event.target.value }
                                : current,
                            )
                          }
                          className={formInputClassName}
                        />
                      </label>
                      <label className="space-y-1.5 text-sm">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t.staff_services_form_vendor}
                          <PatientVisibilityMark visible label={t.staff_services_visible_to_patient} />
                        </span>
                        <Input
                          value={editForm.vendorName}
                          onChange={(event) =>
                            setEditForm((current) =>
                              current ? { ...current, vendorName: event.target.value } : current,
                            )
                          }
                          className={formInputClassName}
                        />
                      </label>
                      <label className="space-y-1.5 text-sm md:col-span-2">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t.staff_services_form_vendor_contact}
                          <PatientVisibilityMark visible={false} label={t.staff_services_hidden_from_patient} />
                        </span>
                        <Input
                          value={editForm.vendorContact}
                          onChange={(event) =>
                            setEditForm((current) =>
                              current
                                ? { ...current, vendorContact: event.target.value }
                                : current,
                            )
                          }
                          className={formInputClassName}
                        />
                      </label>
                      {selectedService.patient_note ? (
                        <div className="space-y-1.5 text-sm md:col-span-2">
                          <span className="text-xs font-medium text-muted-foreground">
                            {t.staff_services_form_patient_request_note}
                          </span>
                          <p className="whitespace-pre-wrap rounded-md border bg-muted/40 px-3 py-2">
                            {selectedService.patient_note}
                          </p>
                        </div>
                      ) : null}
                      {selectedService.patient_budget ? (
                        <div className="space-y-1.5 text-sm md:col-span-2">
                          <span className="text-xs font-medium text-muted-foreground">
                            {t.staff_services_form_patient_budget}
                            <PatientVisibilityMark visible label={t.staff_services_visible_to_patient} />
                          </span>
                          <p className="rounded-md border bg-muted/40 px-3 py-2 tabular-nums">
                            {formatPortalCurrency(selectedService.patient_budget, selectedService.currency)}
                          </p>
                        </div>
                      ) : null}
                      <label className="space-y-1.5 text-sm">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t.staff_services_form_service_notes}
                          <PatientVisibilityMark visible={false} label={t.staff_services_hidden_from_patient} />
                        </span>
                        <textarea
                          value={editForm.serviceNotes}
                          onChange={(event) =>
                            setEditForm((current) =>
                              current
                                ? { ...current, serviceNotes: event.target.value }
                                : current,
                            )
                          }
                          className={formTextareaClassName}
                          rows={4}
                        />
                      </label>
                      <label className="space-y-1.5 text-sm">
                        <span className="text-xs font-medium text-muted-foreground">
                          {t.staff_services_form_patient_visible_note}
                          <PatientVisibilityMark visible label={t.staff_services_visible_to_patient} />
                        </span>
                        <textarea
                          value={editForm.patientVisibleNote}
                          onChange={(event) =>
                            setEditForm((current) =>
                              current
                                ? { ...current, patientVisibleNote: event.target.value }
                                : current,
                            )
                          }
                          className={formTextareaClassName}
                          rows={4}
                        />
                      </label>
                      {canEditProtectedServiceFields ? (
                        <label className="space-y-1.5 text-sm">
                          <span className="text-xs font-medium text-muted-foreground">
                            {t.staff_services_form_billing_notes}
                          </span>
                          <textarea
                            value={editForm.billingNotes}
                            onChange={(event) =>
                              setEditForm((current) =>
                                current
                                  ? { ...current, billingNotes: event.target.value }
                                  : current,
                              )
                            }
                            className={formTextareaClassName}
                            rows={4}
                          />
                        </label>
                      ) : null}
                    </div>
                  </Section>
                </>
              ) : (
                <>
                  <div className="flex flex-wrap justify-end gap-2">
                    <ConciergeKeepBookingAction
                      service={selectedService}
                      lang={lang}
                      onKept={(updated) => dispatchStaffServicesState({ type: "update-success", updated })}
                    />
                    {selectedService.linked_task_id ? (
                      <Button
                        size="sm"
                        variant="outline"
                        nativeButton={false}
                        render={<StaffLink to={`/task-manager?task=${encodeURIComponent(selectedService.linked_task_id)}`} />}
                      >
                        <ListChecks className="size-3.5" />
                        {uiText("services_open_task", lang)}
                      </Button>
                    ) : null}
                    <ConciergeProviderBookingAction
                      service={selectedService}
                      lang={lang}
                      onBooked={(updated) => {
                        clearApiCache("/concierge-services");
                        dispatchStaffServicesState({ type: "update-success", updated });
                      }}
                    />
                    {canEditService ? (
                      <Button type="button" size="sm" variant="outline" onClick={openEditService}>
                        <Pencil className="size-3.5" />
                        {t.common_edit}
                      </Button>
                    ) : null}
                  </div>
                  <Section icon={ContactRound} title={t.staff_services_create_section_service}>
                    <div className="grid gap-1.5 md:grid-cols-2">
                      <ServiceMiniMetric label={t.staff_services_column_status} value={serviceStatusLabel(selectedService.status, t)} />
                      <ServiceMiniMetric label={t.staff_services_column_billing} value={billingStatusLabel(selectedService.billing_status, t)} />
                      <ServiceMiniMetric label={t.staff_services_column_patient} value={`${selectedService.patient_name} (${selectedService.patient_pid})`} />
                      <ServiceMiniMetric label={t.staff_services_column_source} value={serviceSourceLabel(selectedService.request_source, t)} />
                      <ServiceMiniMetric
                        label={t.services_category}
                        value={
                          <ServiceTaxonomyBadge
                            label={serviceTaxonomyLabel(selectedService, lang)}
                            toneKey={selectedService.taxonomy_node_code}
                            fallback={t.common_not_set}
                          />
                        }
                      />
                    </div>
                  </Section>

                  <Section icon={CalendarClock} title={t.staff_services_create_section_schedule}>
                    <div className="grid gap-1">
                      <ServiceSummaryLine label={t.staff_services_form_start} value={selectedService.starts_at && <PortalDateChip timestamp={selectedService.starts_at} />} />
                      <ServiceSummaryLine label={t.staff_services_form_end} value={selectedService.ends_at && <PortalDateChip timestamp={selectedService.ends_at} />} />
                    </div>
                  </Section>

                  {selectedServiceDetailsRows.length > 0 && selectedService.details_kind ? (
                    <Section
                      icon={ClipboardList}
                      title={serviceDetailsTitle(selectedService.details_kind as ServiceDetailsKind, lang)}
                    >
                      <div className="grid gap-1" data-testid="service-details-view">
                        {selectedServiceDetailsRows.map((row) => (
                          <ServiceDetailField
                            key={row.key}
                            label={`${row.label} · ${t.staff_services_visible_to_patient}`}
                            value={row.value}
                            multiline={row.key === "dietary_notes" || row.key === "luggage_note"}
                          />
                        ))}
                      </div>
                    </Section>
                  ) : null}

                  <Section icon={UserRoundCheck} title={t.staff_services_create_section_assignment}>
                    <div className="grid gap-1">
                      <ServiceDetailField label={t.staff_services_form_provider} value={selectedService.provider_name} />
                      <ServiceDetailField label={t.staff_services_form_concierge} value={selectedService.assigned_concierge_name} />
                      <ServiceDetailField label={orderFieldLabel} value={selectedService.order_number} />
                    </div>
                  </Section>

                  <Section icon={WalletCards} title={t.staff_services_create_section_finance}>
                    <div className="grid gap-1.5 md:grid-cols-3">
                      <ServiceMiniMetric label={t.providers_services} value={selectedService.provider_service_name} />
                      <ServiceMiniMetric label={t.invoices_workspace_quantity} value={selectedService.quantity} />
                      <ServiceMiniMetric label={t.providers_service_price} value={selectedService.unit_price ? formatPortalCurrency(selectedService.unit_price) : null} />
                      <ServiceMiniMetric label={t.staff_services_form_cost_estimate} value={selectedService.cost_estimate ? formatPortalCurrency(selectedService.cost_estimate) : null} />
                      <ServiceMiniMetric label={t.staff_services_form_actual_cost} value={selectedService.actual_cost ? formatPortalCurrency(selectedService.actual_cost) : null} />
                      <ServiceMiniMetric label={t.staff_services_form_currency} value={selectedService.currency} />
                    </div>
                  </Section>

                  <Section icon={NotebookPen} title={t.staff_services_create_section_vendor_notes}>
                    <div className="grid gap-1">
                      <ServiceDetailField label={`${t.staff_services_form_booking_reference} · ${t.staff_services_visible_to_patient}`} value={selectedService.booking_reference} />
                      <ServiceDetailField label={`${t.staff_services_form_vendor} · ${t.staff_services_visible_to_patient}`} value={selectedService.vendor_name} />
                      <ServiceDetailField label={t.staff_services_form_vendor_contact} value={selectedService.vendor_contact} />
                      <ServiceDetailField label={t.staff_services_form_patient_request_note} value={selectedService.patient_note ?? null} multiline />
                      <ServiceDetailField
                        label={`${t.staff_services_form_patient_budget} · ${t.staff_services_visible_to_patient}`}
                        value={selectedService.patient_budget ? formatPortalCurrency(selectedService.patient_budget, selectedService.currency) : null}
                      />
                      <ServiceDetailField label={`${t.staff_services_form_service_notes} · ${t.staff_services_hidden_from_patient}`} value={localizeTaskNote(selectedService.service_notes, lang) || null} multiline />
                      <ServiceDetailField label={`${t.staff_services_form_patient_visible_note} · ${t.staff_services_visible_to_patient}`} value={selectedService.patient_visible_note ?? null} multiline />
                      <ServiceDetailField label={t.staff_services_form_billing_notes} value={selectedService.billing_notes} multiline />
                    </div>
                  </Section>
                </>
              )}
            </AdminSheetScaffold>
          ) : null}
        </SheetContent>
      </Sheet>

      <Dialog open={createOpen} onOpenChange={(open) => (open ? setCreateOpen(true) : closeCreateSheet())}>
            <AdminDialogScaffold
              onSubmit={handleCreateService}
              maxWidthClassName="sm:max-w-[760px]"
              icon={CalendarPlus}
              title={t.staff_services_create_title}
              description={
                selectedPatient
                  ? patientOptionLabel(selectedPatient)
                  : t.staff_services_create_description
              }
              footer={
                <SheetFormFooter
                  cancelLabel={t.common_cancel}
                  submitLabel={t.common_save}
                  submittingLabel={t.common_save}
                  submitting={createBusy}
                  submitDisabled={createBusy || lookupsLoading}
                  onCancel={closeCreateSheet}
                />
              }
            >
              <div className="space-y-3 rounded-xl">
                {createError ? (
                  <div className="rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-sm text-rose-700">
                    {createError}
                  </div>
                ) : null}

                <AdminFormSection icon={ContactRound} title={t.staff_services_create_section_service}>
                  {/* One column never wider than the form: a long patient name no longer scrolls the form sideways on a phone (QA 2026-11-11, B-19). */}
                  <div className="grid grid-cols-[minmax(0,1fr)] gap-3 sm:grid-cols-2">
                    <label className="space-y-1.5 text-sm">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t.staff_services_form_patient}
                      </span>
                      <NativeComboboxSelect
                        required
                        value={createForm.patientId}
                        onChange={(event) =>
                          setCreateForm((current) => ({ ...current, patientId: event.target.value, orderId: "" }))
                        }
                        className={formSelectClassName}
                      >
                        <option value="">{t.staff_services_select}</option>
                        {patients.map((patient) => (
                          <option key={patient.id} value={patient.id}>
                            {patientOptionLabel(patient)}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                    </label>

                    <label className="space-y-1.5 text-sm">
                      <span className="text-xs font-medium text-muted-foreground">{orderFieldLabel}</span>
                      <NativeComboboxSelect
                        value={createForm.orderId}
                        disabled={!createForm.patientId}
                        onChange={(event) =>
                          setCreateForm((current) => ({ ...current, orderId: event.target.value }))
                        }
                        className={formSelectClassName}
                        aria-label={orderFieldLabel}
                      >
                        <option value="">{noOrderLabel}</option>
                        {patientOrders.map((order) => (
                          <option key={order.id} value={order.id}>
                            {order.order_number}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                      <OrderBudgetIndicator
                        orderId={createForm.orderId || null}
                        lang={lang}
                        deltaGross={(budget) =>
                          conciergeSaleGross(
                            budget,
                            (selectedProviderServiceUnitPrice ?? 0) * integerInputValue(createForm.quantity),
                          )
                        }
                        testId="concierge-service-budget"
                      />
                    </label>

                    <label className="space-y-1.5 text-sm">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t.staff_services_form_kind}
                      </span>
                      <NativeComboboxSelect
                        value={createForm.serviceKind}
                        onChange={(event) => handleServiceKindChange(event.target.value)}
                        className={formSelectClassName}
                      >
                        {SERVICE_KIND_OPTIONS.map((kind) => (
                          <option key={kind} value={kind}>
                            {serviceKindLabel(kind, t)}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                    </label>
                  </div>

                  <label className="block space-y-1.5 text-sm">
                    <span className="text-xs font-medium text-muted-foreground">
                      {t.staff_services_form_title}
                    </span>
                    <Input
                      required
                      value={createForm.title}
                      onChange={(event) =>
                        setCreateForm((current) => ({ ...current, title: event.target.value }))
                      }
                      className={formInputClassName}
                    />
                  </label>
                </AdminFormSection>

                <AdminFormSection icon={UserRoundCheck} title={t.staff_services_create_section_assignment}>
                  {/* minmax(0, 1fr) columns and min-w-0: a long name stays inside the 390 px dialog (QA D-10). */}
                  <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                    <label className="min-w-0 space-y-1.5 text-sm">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t.staff_services_form_concierge}
                      </span>
                      <NativeComboboxSelect
                        value={createForm.assignedConciergeId}
                        onChange={(event) =>
                          setCreateForm((current) => ({
                            ...current,
                            assignedConciergeId: event.target.value,
                          }))
                        }
                        className={cn(formSelectClassName, "w-full min-w-0 max-w-full")}
                      >
                        <option value="">{t.staff_services_unassigned}</option>
                        {conciergeStaff.map((member) => (
                          <option key={member.id} value={member.id}>
                            {member.name}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                    </label>
                  </div>
                </AdminFormSection>

                <AdminFormSection icon={CalendarClock} title={t.staff_services_create_section_schedule}>
                  <div className="grid gap-3 sm:grid-cols-2">
                    <label className="space-y-1.5 text-sm">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t.staff_services_form_start}
                      </span>
                      <Input
                        type="datetime-local"
                        value={createForm.startsAt}
                        onChange={(event) =>
                          setCreateForm((current) => ({ ...current, startsAt: event.target.value }))
                        }
                        className={formInputClassName}
                      />
                    </label>
                    <label className="space-y-1.5 text-sm">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t.staff_services_form_end}
                      </span>
                      <Input
                        type="datetime-local"
                        value={createForm.endsAt}
                        onChange={(event) =>
                          setCreateForm((current) => ({ ...current, endsAt: event.target.value }))
                        }
                        className={formInputClassName}
                      />
                    </label>
                  </div>
                </AdminFormSection>

                <AdminFormSection icon={WalletCards} title={t.staff_services_create_section_finance}>
                  <div className="grid gap-3 sm:grid-cols-3">
                    <label className="space-y-1.5 text-sm sm:col-span-3">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t.staff_services_form_provider}
                      </span>
                      <ProviderSelectWithTaxonomyFilter
                        value={createForm.providerId}
                        providers={providers}
                        taxonomyNodes={taxonomyNodes}
                        providerType="non_medical"
                        taxonomyValue={createForm.taxonomyNodeId}
                        taxonomyMode="leaf"
                        providerPlaceholder={t.staff_services_optional}
                        taxonomyPlaceholder={t.services_category}
                        taxonomyAllLabel={t.services_category}
                        containerClassName={providerPickerContainerClassName}
                        taxonomySelectClassName={formSelectClassName}
                        providerSelectClassName={formSelectClassName}
                        providerLabel={(provider) => providerOptionLabel(provider, lang)}
                        onTaxonomyChange={(taxonomyNodeId) =>
                          setCreateForm((current) => ({
                            ...current,
                            taxonomyNodeId,
                          }))
                        }
                        onChange={(providerId) =>
                          setCreateForm((current) => ({
                            ...current,
                            providerId,
                            providerServiceId: "",
                          }))
                        }
                      />
                    </label>

                    <label className="space-y-1.5 text-sm sm:col-span-2">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t.providers_services}
                      </span>
                      <NativeComboboxSelect
                        value={createForm.providerServiceId}
                        onChange={(event) => {
                          const providerServiceId = event.target.value;
                          const service =
                            providerServices.find((item) => item.id === providerServiceId) ??
                            null;
                          const nextTotal = calculatedServiceTotal(
                            service,
                            createForm.quantity,
                          );
                          const previousAuto = lastAutoCostEstimateRef.current;
                          const nextAuto = nextTotal === null ? "" : formatMoneyInput(nextTotal);
                          setCreateForm((current) => ({
                            ...current,
                            providerServiceId,
                            title:
                              !current.title.trim() && service
                                ? service.service_name
                                : current.title,
                            costEstimate: autoFilledCostEstimate(current.costEstimate, previousAuto, nextAuto),
                            currency: service?.currency ?? current.currency,
                          }));
                          lastAutoCostEstimateRef.current = nextAuto;
                        }}
                        className={formSelectClassName}
                        disabled={!createForm.providerId || providerServicesLoading}
                      >
                        <option value="">
                          {providerServicesLoading
                            ? t.common_loading
                            : t.staff_services_optional}
                        </option>
                        {providerServices.map((service) => (
                          <option key={service.id} value={service.id}>
                            {providerServiceOptionLabel(service)}
                          </option>
                        ))}
                      </NativeComboboxSelect>
                    </label>

                    <label className="space-y-1.5 text-sm">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t.invoices_workspace_quantity}
                      </span>
                      <Input
                        type="number"
                        min="1"
                        step="1"
                        inputMode="numeric"
                        value={createForm.quantity}
                        onChange={(event) => {
                          const quantity = event.target.value;
                          if (!/^\d*$/.test(quantity)) return;
                          const nextTotal = calculatedServiceTotal(
                            selectedProviderService,
                            quantity,
                          );
                          const previousAuto = lastAutoCostEstimateRef.current;
                          const nextAuto = nextTotal === null ? "" : formatMoneyInput(nextTotal);
                          setCreateForm((current) => ({
                            ...current,
                            quantity,
                            costEstimate: autoFilledCostEstimate(current.costEstimate, previousAuto, nextAuto),
                          }));
                          lastAutoCostEstimateRef.current = nextAuto;
                        }}
                        className={formInputClassName}
                      />
                    </label>

                    <label className="space-y-1.5 text-sm">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t.providers_service_price}
                      </span>
                      <Input
                        readOnly
                        value={
                          selectedProviderServiceUnitPrice === null
                            ? ""
                            : formatMoneyInput(selectedProviderServiceUnitPrice)
                        }
                        className={formInputClassName}
                      />
                    </label>

                    <label className="space-y-1.5 text-sm">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t.staff_services_form_cost_estimate}
                      </span>
                      <Input
                        inputMode="decimal"
                        value={createForm.costEstimate}
                        onChange={(event) =>
                          setCreateForm((current) => ({
                            ...current,
                            costEstimate: event.target.value,
                          }))
                        }
                        className={formInputClassName}
                      />
                      {selectedProviderServiceTotal !== null
                        && createForm.costEstimate.trim()
                        && createForm.costEstimate !== formatMoneyInput(selectedProviderServiceTotal) ? (
                        <span className="block text-xs text-muted-foreground">
                          {lang === "de"
                            ? `Weicht vom Katalogpreis ab (${formatMoneyInput(selectedProviderServiceTotal)}); Ihre Schätzung wird gespeichert.`
                            : `Отличается от цены каталога (${formatMoneyInput(selectedProviderServiceTotal)}); сохранится ваша оценка.`}
                        </span>
                      ) : null}
                    </label>
                    <label className="space-y-1.5 text-sm">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t.staff_services_form_actual_cost}
                      </span>
                      <Input
                        inputMode="decimal"
                        value={createForm.actualCost}
                        onChange={(event) =>
                          setCreateForm((current) => ({ ...current, actualCost: event.target.value }))
                        }
                        className={formInputClassName}
                      />
                    </label>
                    <label className="space-y-1.5 text-sm">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t.staff_services_form_currency}
                      </span>
                      <Input
                        value={createForm.currency}
                        maxLength={3}
                        onChange={(event) =>
                          setCreateForm((current) => ({ ...current, currency: event.target.value }))
                        }
                        className={cn(formInputClassName, "uppercase")}
                      />
                    </label>
                    {providerServicesError ? (
                      <div className="sm:col-span-3 rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-sm text-amber-800">
                        {providerServicesError}
                      </div>
                    ) : null}
                  </div>
                </AdminFormSection>

                {createDetailsKind ? (
                  <AdminFormSection icon={ClipboardList} title={serviceDetailsTitle(createDetailsKind, lang)}>
                    <ServiceDetailsFields
                      kind={createDetailsKind}
                      value={createForm.details}
                      lang={lang}
                      onChange={setCreateDetailsField}
                      inputClassName={formInputClassName}
                      textareaClassName={formTextareaClassName}
                      idPrefix="create-service-details"
                    />
                    <p className="mt-2 text-xs text-muted-foreground">{t.staff_services_visible_to_patient}</p>
                  </AdminFormSection>
                ) : null}

                <AdminFormSection icon={NotebookPen} title={t.staff_services_create_section_vendor_notes}>
                  <div className="grid gap-3 sm:grid-cols-2">
                    <label className="space-y-1.5 text-sm">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t.staff_services_form_booking_reference}
                        <PatientVisibilityMark visible label={t.staff_services_visible_to_patient} />
                      </span>
                      <Input
                        value={createForm.bookingReference}
                        onChange={(event) =>
                          setCreateForm((current) => ({
                            ...current,
                            bookingReference: event.target.value,
                          }))
                        }
                        className={formInputClassName}
                      />
                    </label>
                    <label className="space-y-1.5 text-sm">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t.staff_services_form_vendor}
                        <PatientVisibilityMark visible label={t.staff_services_visible_to_patient} />
                      </span>
                      <Input
                        value={createForm.vendorName}
                        onChange={(event) =>
                          setCreateForm((current) => ({ ...current, vendorName: event.target.value }))
                        }
                        className={formInputClassName}
                      />
                    </label>
                  </div>

                  <label className="block space-y-1.5 text-sm">
                    <span className="text-xs font-medium text-muted-foreground">
                      {t.staff_services_form_vendor_contact}
                      <PatientVisibilityMark visible={false} label={t.staff_services_hidden_from_patient} />
                    </span>
                    <Input
                      value={createForm.vendorContact}
                      onChange={(event) =>
                        setCreateForm((current) => ({ ...current, vendorContact: event.target.value }))
                      }
                      className={formInputClassName}
                    />
                  </label>

                  <div className="grid gap-3 sm:grid-cols-2">
                    <label className="block space-y-1.5 text-sm">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t.staff_services_form_service_notes}
                        <PatientVisibilityMark visible={false} label={t.staff_services_hidden_from_patient} />
                      </span>
                      <textarea
                        value={createForm.serviceNotes}
                        onChange={(event) =>
                          setCreateForm((current) => ({ ...current, serviceNotes: event.target.value }))
                        }
                        className={formTextareaClassName}
                        rows={4}
                      />
                    </label>

                    <label className="block space-y-1.5 text-sm">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t.staff_services_form_patient_visible_note}
                        <PatientVisibilityMark visible label={t.staff_services_visible_to_patient} />
                      </span>
                      <textarea
                        value={createForm.patientVisibleNote}
                        onChange={(event) =>
                          setCreateForm((current) => ({ ...current, patientVisibleNote: event.target.value }))
                        }
                        className={formTextareaClassName}
                        rows={4}
                      />
                    </label>

                    <label className="block space-y-1.5 text-sm">
                      <span className="text-xs font-medium text-muted-foreground">
                        {t.staff_services_form_billing_notes}
                      </span>
                      <textarea
                        value={createForm.billingNotes}
                        onChange={(event) =>
                          setCreateForm((current) => ({ ...current, billingNotes: event.target.value }))
                        }
                        className={formTextareaClassName}
                        rows={4}
                      />
                    </label>
                  </div>
                </AdminFormSection>
              </div>
            </AdminDialogScaffold>
      </Dialog>
    </div>
  );
}

function StaffServicesPage(...args: Parameters<typeof useStaffServicesPageContent>) {
  return useStaffServicesPageContent(...args);
}

export function ServicesPage() {
  const { user } = useAuth();

  if (user?.role === "patient") {
    return (
      <Suspense fallback={<div className="min-h-[40vh]" />}>
        <PatientServicesPage />
      </Suspense>
    );
  }

  return (
    <ReadOnlyScope active={!hasCapability(user, "services.edit")}>
      <StaffServicesPage />
      {readsAgencyCatalogWithoutPrices(user?.role) ? (
        <div className="mt-4">
          <AgencyCatalogReadOnly />
        </div>
      ) : null}
    </ReadOnlyScope>
  );
}

/**
 * The helpers of this file that read the UI language themselves; its
 * components take them from `useLanguageHelpers()` (bound to the current language).
 */
const LANGUAGE_HELPERS = {
  buildServiceColumns,
  providerServiceOptionLabel,
};

function useLanguageHelpers() {
  return useLanguageBound(LANGUAGE_HELPERS);
}
