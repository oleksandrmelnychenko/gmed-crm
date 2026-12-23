import {
  formatEnumLabelFromKeys,
  getLang,
  t as translateCatalog,
  type TranslationKey,
  useLanguageBound,
} from "@/lib/i18n";
import { actorRole, hasAnyCapability, hasCapability, type Actor } from "@/lib/permissions";

export type PatientTimelineItem = {
  entity_type: string;
  entity_id: string;
  title: string;
  category: string;
  status: string;
  happened_at: string;
  source_label?: string | null;
};

export type PatientTimelineSummary = {
  total: number;
  open: number;
  recent: number;
  entityCounts: Array<{ entityType: string; count: number }>;
};

export type PatientTimelineFacet = {
  value: string;
  count: number;
};

export type PatientLabelFormatId =
  | "compact-90x48"
  | "standard-105x74"
  | "sheet-70x37";

export type PatientLabelFormat = {
  id: PatientLabelFormatId;
  labelKey: string;
  width_mm: number;
  height_mm: number;
};

export type PatientTimelineRangeFilter = "all" | "30d" | "90d" | "180d" | "365d";

const PATIENT_RELATION_TYPE_LABEL_KEYS = {
  caregiver: "patient_relation_type_caregiver",
  child: "patient_relation_type_child",
  friend: "patient_relation_type_friend",
  guardian: "patient_relation_type_guardian",
  ward: "patient_relation_type_ward",
  other: "patient_relation_type_other",
  parent: "patient_relation_type_parent",
  mother: "patient_relation_type_mother",
  father: "patient_relation_type_father",
  relative: "patient_relation_type_relative",
  sibling: "patient_relation_type_sibling",
  spouse: "patient_relation_type_spouse",
  wife: "patient_relation_type_wife",
  husband: "patient_relation_type_husband",
} satisfies Partial<Record<string, TranslationKey>>;

export function patientRelationTypeLabel(value?: string | null) {
  return formatEnumLabelFromKeys(
    value,
    PATIENT_RELATION_TYPE_LABEL_KEYS,
    translateCatalog(getLang()),
  );
}

type PatientTimelineNavigationAccess = {
  patientId?: string | null;
  canOpenDocumentsWorkspace: boolean;
  canViewContracts: boolean;
  canViewInvoices: boolean;
  canOpenComplianceWorkspace: boolean;
};

type PatientTabAccess = {
  canViewFinance?: boolean;
  canViewOperationalSurface: boolean;
  canViewCareHistory?: boolean;
  canViewAppointments?: boolean;
  canViewAssignments?: boolean;
  canViewDocuments: boolean;
  canViewContracts: boolean;
  canViewInvoices: boolean;
  canViewClinical?: boolean;
  canViewImaging?: boolean;
  canUseMedicationAi?: boolean;
};

type PatientTimelineFilters = {
  entityFilter: string;
  categoryFilter: string;
  sourceFilter: string;
  search: string;
  rangeFilter: PatientTimelineRangeFilter;
  now?: Date;
};

const TIMELINE_TERMINAL_STATUSES = new Set([
  "closed",
  "completed",
  "paid",
  "signed",
  "archived",
  "cancelled",
  "expired",
  "terminated",
  "invoiced",
  "rejected",
  "revoked",
]);

const TIMELINE_OPERATIONAL_ENTITY_TYPES = new Set([
  "appointment",
  "case",
  "order",
  "service",
  "service_group",
  "task",
  "workflow_task",
  "communication",
  "reminder",
  "recommendation",
  "translation_request",
  "medical_order",
]);

function isOpenTimelineItem(item: PatientTimelineItem) {
  const status = item.status.trim().toLowerCase();

  if (TIMELINE_OPERATIONAL_ENTITY_TYPES.has(item.entity_type)) {
    return !TIMELINE_TERMINAL_STATUSES.has(status);
  }

  switch (item.entity_type) {
    case "document":
      return status === "draft";
    case "contract":
      return status === "draft" || status === "sent" || status === "pending";
    case "invoice":
      return status === "draft" || status === "sent" || status === "overdue" || status === "partially_paid";
    case "quote":
      return status === "draft" || status === "sent";
    case "service_package_consumption":
      return status === "pending";
    case "compliance":
      return status === "open" || status === "in_progress";
    default:
      return false;
  }
}

const TIMELINE_RANGE_DAYS: Record<Exclude<PatientTimelineRangeFilter, "all">, number> = {
  "30d": 30,
  "90d": 90,
  "180d": 180,
  "365d": 365,
};

const PATIENT_CARE_HISTORY_TAB_KEYS = new Set(["orders", "timeline"]);
const PATIENT_OPERATIONAL_TAB_KEYS = new Set([
  "relations",
  "orders",
  "appointments",
  "workflow",
  "curators",
  "timeline",
]);

export const DEFAULT_PATIENT_LABEL_FORMAT_ID: PatientLabelFormatId = "compact-90x48";

export const PATIENT_LABEL_FORMAT_OPTIONS: PatientLabelFormat[] = [
  {
    id: "compact-90x48",
    labelKey: "patients_label_format_compact_90x48",
    width_mm: 90,
    height_mm: 48,
  },
  {
    id: "standard-105x74",
    labelKey: "patients_label_format_standard_105x74",
    width_mm: 105,
    height_mm: 74,
  },
  {
    id: "sheet-70x37",
    labelKey: "patients_label_format_sheet_70x37",
    width_mm: 70,
    height_mm: 36,
  },
];

export function patientLabelFormatLabel(format: PatientLabelFormat) {
  const tr = translateCatalog(getLang());
  return tr.uiText[format.labelKey] ?? format.labelKey;
}

const PATIENT_RECORD_SERVER_ROLES: ReadonlySet<string> = new Set([
  "ceo",
  "ceo_assistant",
  "patient_manager",
  "billing",
  "teamlead_interpreter",
  "interpreter",
  "concierge",
]);

const PATIENT_CARE_HISTORY_SERVER_ROLES: ReadonlySet<string> = new Set([
  "ceo",
  "ceo_assistant",
  "patient_manager",
  "billing",
  "teamlead_interpreter",
  "concierge",
]);

const PATIENT_APPOINTMENTS_SERVER_ROLES: ReadonlySet<string> = new Set([
  "ceo",
  "ceo_assistant",
  "patient_manager",
  "teamlead_interpreter",
  "concierge",
  "interpreter",
]);

const PATIENT_ASSIGNMENT_SERVER_ROLES: ReadonlySet<string> = new Set([
  "ceo",
  "ceo_assistant",
  "patient_manager",
  "teamlead_interpreter",
  "interpreter",
  "concierge",
]);

function serverAdmitsRole(actor: Actor | undefined, roles: ReadonlySet<string>) {
  const role = actorRole(actor);
  return role !== undefined && roles.has(role);
}

export function canViewPatientOperationalSurface(actor?: Actor) {
  return (
    hasCapability(actor, "patients.view") &&
    serverAdmitsRole(actor, PATIENT_RECORD_SERVER_ROLES)
  );
}

export function canViewPatientAssignmentsSurface(actor?: Actor) {
  return (
    hasCapability(actor, "patients.view") &&
    serverAdmitsRole(actor, PATIENT_ASSIGNMENT_SERVER_ROLES)
  );
}

export function canLoadPatientAssignableStaff(actor?: Actor) {
  return hasCapability(actor, "users.view");
}

const PATIENT_ASSIGN_INTERPRETER_ROLES = new Set(["interpreter", "teamlead_interpreter"]);

export function patientAssignStaffFallbackPaths(
  actor: Actor | undefined,
  canManageAssignments: boolean,
): string[] {
  if (!canManageAssignments || canLoadPatientAssignableStaff(actor)) return [];
  if (actorRole(actor) === "teamlead_interpreter") return ["/appointments/meta/interpreters"];
  return ["/appointments/meta/staff", "/appointments/meta/interpreters"];
}

export function mergePatientAssignStaffFallback(
  staff: ReadonlyArray<{ id: string; name: string; role: string }>,
  interpreters: ReadonlyArray<{ id: string; name: string; role: string; assignable?: boolean }>,
): Array<{ id: string; name: string; role: string }> {
  const rows = new Map<string, { id: string; name: string; role: string }>();
  for (const { id, name, role } of staff) {
    if (!PATIENT_ASSIGN_INTERPRETER_ROLES.has(role)) rows.set(id, { id, name, role });
  }
  for (const { id, name, role, assignable } of interpreters) {
    if (assignable !== false) rows.set(id, { id, name, role });
  }
  return [...rows.values()];
}

const PATIENT_LABEL_SERVER_ROLES: ReadonlySet<string> = new Set([
  "ceo",
  "ceo_assistant",
  "patient_manager",
]);

export function patientLabelPdfPath(patientId: string, format: PatientLabelFormatId) {
  return `/patients/${encodeURIComponent(patientId)}/label.pdf?format=${encodeURIComponent(format)}`;
}

export function canPrintPatientLabel(actor?: Actor) {
  return (
    hasCapability(actor, "patients.view") &&
    serverAdmitsRole(actor, PATIENT_LABEL_SERVER_ROLES)
  );
}

const PATIENT_DOCUMENTS_SERVER_ROLES: ReadonlySet<string> = new Set([
  ...PATIENT_RECORD_SERVER_ROLES,
  "ceo_assistant",
]);

export function canViewPatientDocumentsSurface(actor?: Actor) {
  return (
    hasCapability(actor, "patients.view") &&
    hasCapability(actor, "documents.view") &&
    serverAdmitsRole(actor, PATIENT_DOCUMENTS_SERVER_ROLES)
  );
}

export function canOpenPatientDocumentsWorkspace(actor?: Actor) {
  return canViewPatientDocumentsSurface(actor);
}

export function canViewPatientContractsSurface(actor?: Actor) {
  return hasCapability(actor, "contracts.view");
}

export function canViewPatientClinicalProfile(actor?: Actor) {
  const role = actorRole(actor);
  return (
    hasCapability(actor, "patients.medical.view") &&
    role !== "interpreter" &&
    role !== "teamlead_interpreter"
  );
}

export function canEditPatientClinicalProfile(actor?: Actor) {
  return hasCapability(actor, "patients.medical.edit");
}

const CLINICAL_IMPORT_SERVER_ROLES: ReadonlySet<string> = new Set(["ceo", "patient_manager"]);
const MEDICATION_NAME_CATALOG_SERVER_ROLES: ReadonlySet<string> = new Set(["ceo", "patient_manager"]);

export function canImportPatientClinicalDocuments(actor?: Actor) {
  return (
    hasCapability(actor, "documents.manage") &&
    serverAdmitsRole(actor, CLINICAL_IMPORT_SERVER_ROLES)
  );
}

export function canUseMedicationNameCatalog(actor?: Actor) {
  return serverAdmitsRole(actor, MEDICATION_NAME_CATALOG_SERVER_ROLES);
}

export function canManagePatientProfile(actor?: Actor) {
  return hasCapability(actor, "patients.edit");
}

export function canViewPatientInvoicesSurface(actor?: Actor) {
  return hasCapability(actor, "invoices.view");
}

export function canViewPatientFinanceSurface(actor?: Actor) {
  return hasCapability(actor, "invoices.view");
}

export function canViewPatientCareHistorySurface(actor?: Actor) {
  return (
    hasAnyCapability(actor, ["orders.view", "appointments.view"]) &&
    serverAdmitsRole(actor, PATIENT_CARE_HISTORY_SERVER_ROLES)
  );
}

export function canViewPatientAppointmentsSurface(actor?: Actor) {
  return (
    hasCapability(actor, "appointments.view") &&
    serverAdmitsRole(actor, PATIENT_APPOINTMENTS_SERVER_ROLES)
  );
}

/** Medical images are for the CEO alone (owner 2026-12-23); the server says the same. */
export function canViewPatientImaging(actor?: Actor) {
  return actorRole(actor) === "ceo";
}

const PATIENT_TAB_WRITE_CAPABILITIES: Readonly<Record<string, readonly string[]>> = {
  clinical: ["patients.medical.edit"],
  "medication-ai": ["patients.medical.edit"],
  imaging: ["patients.medical.edit"],
  documents: ["documents.upload", "documents.manage"],
  contracts: ["contracts.edit"],
  invoices: ["invoices.create", "invoices.finance"],
  billing: ["invoices.create", "invoices.finance"],
  finance: ["invoices.create", "invoices.finance"],
  orders: ["orders.edit"],
  appointments: ["appointments.edit"],
  workflow: ["patients.edit", "services.edit"],
  curators: ["patients.assign"],
};

export function isPatientDetailTabReadOnly(actor: Actor, tab: string | null | undefined) {
  const normalizedTab = (tab ?? "profile").trim() || "profile";
  if (
    normalizedTab === "curators" &&
    hasCapability(actor, "patients.view") &&
    actorRole(actor) === "teamlead_interpreter"
  ) {
    return false;
  }
  const wanted = PATIENT_TAB_WRITE_CAPABILITIES[normalizedTab] ?? [
    "patients.edit",
  ];
  return !hasAnyCapability(actor, wanted);
}

export function normalizePatientDetailTab(tab: string | null | undefined, access: PatientTabAccess) {
  const requestedTab = (tab ?? "profile").trim() || "profile";
  if (requestedTab === "cases" || requestedTab === "medical") {
    return access.canViewClinical ? "clinical" : "profile";
  }
  if (
    PATIENT_CARE_HISTORY_TAB_KEYS.has(requestedTab) &&
    !(access.canViewCareHistory ?? access.canViewOperationalSurface)
  ) {
    return "profile";
  }
  if (
    requestedTab === "appointments" &&
    !(access.canViewAppointments ?? access.canViewCareHistory ?? access.canViewOperationalSurface)
  ) {
    return "profile";
  }
  if (PATIENT_OPERATIONAL_TAB_KEYS.has(requestedTab) && !access.canViewOperationalSurface) {
    return "profile";
  }
  if (
    requestedTab === "curators" &&
    !(access.canViewAssignments ?? access.canViewOperationalSurface)
  ) {
    return "profile";
  }
  if (requestedTab === "clinical" && !access.canViewClinical) {
    return "profile";
  }
  if (requestedTab === "imaging" && !access.canViewImaging) {
    return "profile";
  }
  if (requestedTab === "medication-ai" && !access.canUseMedicationAi) {
    return "profile";
  }
  if (requestedTab === "documents" && !access.canViewDocuments) {
    return "profile";
  }
  if (requestedTab === "contracts" && !access.canViewContracts) {
    return "profile";
  }
  if ((requestedTab === "invoices" || requestedTab === "billing") && !access.canViewInvoices) {
    return "profile";
  }
  if (requestedTab === "finance" && !access.canViewFinance) {
    return "profile";
  }
  return requestedTab;
}

export function resolvePatientTimelineRoute(
  item: Pick<PatientTimelineItem, "entity_type" | "entity_id"> &
    Partial<Pick<PatientTimelineItem, "category">>,
  access: PatientTimelineNavigationAccess
) {
  switch (item.entity_type) {
    case "patient":
      return access.patientId ? `/patients/${access.patientId}` : null;
    case "case":
      return access.patientId
        ? `/patients/${access.patientId}?tab=clinical`
        : null;
    case "order":
      if (access.patientId) {
        return `/orders/${item.entity_id}?patient=${access.patientId}`;
      }
      return `/orders?order=${item.entity_id}`;
    case "service":
    case "service_group":
      return access.patientId ? `/patients/${access.patientId}?tab=orders` : null;
    case "appointment":
      return `/appointments?appointment=${item.entity_id}`;
    case "communication":
    case "reminder":
      return access.patientId ? `/patients/${access.patientId}?tab=appointments` : null;
    case "document":
      return access.canOpenDocumentsWorkspace ? `/documents?document=${item.entity_id}` : null;
    case "contract":
      return access.canViewContracts ? `/contracts?contract=${item.entity_id}` : null;
    case "invoice":
      return access.canViewInvoices ? `/invoices?invoice=${item.entity_id}` : null;
    case "invoice_visibility":
      return access.canViewInvoices ? `/invoices?invoice=${item.entity_id}` : null;
    case "dunning":
      return access.patientId && access.canViewInvoices
        ? `/patients/${access.patientId}?tab=invoices`
        : null;
    case "quote":
      return access.canViewContracts ? "/contracts" : null;
    case "clinical":
      return access.patientId ? `/patients/${access.patientId}?tab=clinical` : null;
    case "vital":
    case "card_entry":
    case "medical_order":
    case "risk_score":
      return access.patientId ? `/patients/${access.patientId}?tab=clinical` : null;
    case "relation":
      return access.patientId ? `/patients/${access.patientId}?tab=relations` : null;
    case "task":
      return access.patientId ? `/patients/${access.patientId}?tab=workflow` : null;
    case "workflow_task":
      if (!access.patientId) return null;
      return item.category?.startsWith("order_")
        ? `/patients/${access.patientId}?tab=orders`
        : `/patients/${access.patientId}?tab=workflow`;
    case "service_package":
    case "service_package_consumption":
    case "service_package_change":
      return access.patientId && access.canViewInvoices
        ? `/patients/${access.patientId}?tab=invoices`
        : null;
    case "interpreter_preference":
      return access.patientId
        ? `/patients/${access.patientId}?tab=appointments`
        : null;
    case "drug_verification":
      return access.patientId
        ? `/patients/${access.patientId}?tab=timeline&entity_type=drug_verification`
        : null;
    case "recommendation":
      return access.patientId
        ? `/patients/${access.patientId}?tab=timeline&entity_type=recommendation`
        : null;
    case "translation_request":
      return access.patientId && access.canOpenDocumentsWorkspace
        ? `/patients/${access.patientId}?tab=documents`
        : null;
    case "compliance":
      return access.canOpenComplianceWorkspace ? "/admin/compliance" : null;
    default:
      return null;
  }
}

export function filterPatientTimelineItems(
  items: PatientTimelineItem[],
  filters: PatientTimelineFilters
) {
  const {
    entityFilter,
    categoryFilter,
    sourceFilter,
    search,
    rangeFilter,
    now = new Date(),
  } = filters;
  const normalizedSearch = search.trim().toLowerCase();
  const normalizedSourceFilter = sourceFilter.trim().toLowerCase();
  const rangeCutoff =
    rangeFilter === "all"
      ? null
      : now.getTime() - TIMELINE_RANGE_DAYS[rangeFilter] * 24 * 60 * 60 * 1000;

  return items.filter((item) => {
    if (entityFilter !== "all" && item.entity_type !== entityFilter) {
      return false;
    }

    if (categoryFilter !== "all" && item.category !== categoryFilter) {
      return false;
    }

    if (normalizedSourceFilter && (item.source_label ?? "").toLowerCase() !== normalizedSourceFilter) {
      return false;
    }

    if (rangeCutoff !== null) {
      const happenedAt = Date.parse(item.happened_at);
      if (Number.isNaN(happenedAt) || happenedAt < rangeCutoff) {
        return false;
      }
    }

    if (!normalizedSearch) {
      return true;
    }

    const haystack = [
      item.title,
      item.category,
      item.status,
      item.entity_type,
      item.source_label ?? "",
    ]
      .join(" ")
      .toLowerCase();

    return haystack.includes(normalizedSearch);
  });
}

export function buildPatientTimelineSummary(
  items: PatientTimelineItem[],
  now: Date = new Date()
): PatientTimelineSummary {
  const entityCountsMap = new Map<string, number>();
  const recentCutoff = now.getTime() - 30 * 24 * 60 * 60 * 1000;
  let open = 0;
  let recent = 0;

  for (const item of items) {
    entityCountsMap.set(item.entity_type, (entityCountsMap.get(item.entity_type) ?? 0) + 1);

    if (isOpenTimelineItem(item)) {
      open += 1;
    }

    const happenedAt = Date.parse(item.happened_at);
    if (!Number.isNaN(happenedAt) && happenedAt >= recentCutoff && happenedAt <= now.getTime()) {
      recent += 1;
    }
  }

  return {
    total: items.length,
    open,
    recent,
    entityCounts: [...entityCountsMap.entries()]
      .map(([entityType, count]) => ({ entityType, count }))
      .toSorted((left, right) => right.count - left.count || left.entityType.localeCompare(right.entityType)),
  };
}

export function formatRelatedPatientOption(option: {
  patient_id: string;
  title?: string | null;
  first_name?: string | null;
  last_name?: string | null;
}) {
  const name = formatRelatedPatientName(option);
  return name ? `${option.patient_id} · ${name}` : option.patient_id;
}

export function formatRelatedPatientName(option: {
  patient_id: string;
  title?: string | null;
  first_name?: string | null;
  last_name?: string | null;
}) {
  const name = [option.title, option.first_name, option.last_name]
    .filter((value) => Boolean(value && value.trim()))
    .join(" ")
    .trim();
  return name || option.patient_id;
}

export const PATIENT_DETAIL_LANGUAGE_HELPERS = {
  patientLabelFormatLabel,
  patientRelationTypeLabel,
};

export function usePatientDetailLabels() {
  return useLanguageBound(PATIENT_DETAIL_LANGUAGE_HELPERS);
}

const WORKFLOW_COMPLETE_ROLES = new Set([
  "ceo",
  "patient_manager",
  "billing",
  "teamlead_interpreter",
  "interpreter",
  "concierge",
]);

export function canCompletePatientChecklistItem(
  actor: { role: string; id?: string } | null | undefined,
  item: { owner_user_id?: string | null; owner_role: string },
) {
  if (!actor) return false;
  if (!WORKFLOW_COMPLETE_ROLES.has(actor.role)) return false;
  if (actor.role === "ceo" || actor.role === "patient_manager") return true;
  if (actor.id && item.owner_user_id === actor.id) return true;
  return actor.role === "concierge" && item.owner_role === "concierge";
}
