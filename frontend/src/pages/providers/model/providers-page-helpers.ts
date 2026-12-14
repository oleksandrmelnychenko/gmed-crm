import type { SetStateAction } from "react";
import type { SortStack } from "@/components/data-table/types";
import { uiText, useLanguageBound, type TranslationKey, type Translations } from "@/lib/i18n";
import { formatMoneyRange } from "@/lib/money";
import type { SpecializationWorkType } from "@/pages/specializations/data/specialization-work-types-api";

import {
  blankDoctorForm,
  blankStaffForm,
  composeStaffDisplayName,
  doctorIdentityValue,
  doctorListDisplayName,
  humanizeCode,
  makeContactFormId,
  normalizeWeeklyAvailabilitySchedule,
  parseWeeklyAvailability,
} from "./list-model";
import {
  normalizeSpecializationLabelKey,
  specializationLabelForItem,
  specializationLabelForValue,
} from "./specialization-labels";
import {
  DEFAULT_PROVIDER_PEOPLE_FILTERS,
  type ProviderPeopleFilters,
  type ProviderPeoplePatientOption,
  type ProviderPeoplePersonType,
  type ProviderPeopleRow,
} from "./people-types";
import type {
  DoctorFormState,
  DoctorRelationship,
  DoctorRoleCode,
  DoctorSummary,
  InsuranceProviderItem,
  ProviderDetail,
  ProviderFilters,
  ProviderFormState,
  ProviderStaff,
  ProviderStaffRoleItem,
  ProviderSummary,
  ProviderTaxonomyNode,
  ProviderType,
  ServiceFormState,
  ServiceItem,
  SpecializationItem,
  StaffFormState,
} from "./types";

export const LINKED_PATIENTS_PAGE_SIZE = 10;

export const DEFAULT_PROVIDER_SORT: SortStack = [{ field: "provider", dir: "asc" }];

export const LEGACY_PROVIDER_TABLE_QUERY_KEYS = ["filters", "sort", "density", "hide"] as const;

export const PROVIDER_REALTIME_EVENTS = [
  "provider.created",
  "provider.updated",
  "provider.deleted",
  "provider.activated",
  "provider.deactivated",
  "provider.template_created",
  "provider.template_updated",
  "provider.doctor_created",
  "provider.doctor_updated",
  "provider.doctor_deleted",
  "provider.doctor_relationship_created",
  "provider.doctor_relationship_updated",
  "provider.doctor_relationship_deleted",
  "provider.service_created",
  "provider.service_updated",
  "provider.service_deleted",
  "provider.staff_created",
  "provider.staff_updated",
  "provider.staff_deleted",
] as const;

export type ContactWithPrimary = {
  id: string;
  contactKind: "phone" | "email";
  isPrimary: boolean;
};

export function normalizePrimaryContacts<T extends ContactWithPrimary>(contacts: T[]): T[] {
  const firstByKind = new Map<T["contactKind"], string>();
  const primaryByKind = new Map<T["contactKind"], string>();

  for (const contact of contacts) {
    if (!firstByKind.has(contact.contactKind)) {
      firstByKind.set(contact.contactKind, contact.id);
    }
    if (contact.isPrimary && !primaryByKind.has(contact.contactKind)) {
      primaryByKind.set(contact.contactKind, contact.id);
    }
  }

  return contacts.map((contact) => {
    const primaryId = primaryByKind.get(contact.contactKind) ?? firstByKind.get(contact.contactKind);
    const isPrimary = primaryId === contact.id;
    return contact.isPrimary === isPrimary ? contact : { ...contact, isPrimary };
  });
}

export function applyContactPatch<T extends ContactWithPrimary>(
  contacts: T[],
  contactId: string,
  patch: Partial<T>,
): T[] {
  let changedKind: T["contactKind"] | null = null;

  for (const contact of contacts) {
    if (contact.id === contactId) {
      changedKind = patch.contactKind ?? contact.contactKind;
      break;
    }
  }

  return contacts.map((contact) => {
    const next = contact.id === contactId ? { ...contact, ...patch } : contact;
    if (patch.isPrimary && changedKind && next.id !== contactId && next.contactKind === changedKind) {
      return { ...next, isPrimary: false };
    }
    return next;
  });
}

export function stripLegacyProviderTableQuery(params: URLSearchParams) {
  for (const key of LEGACY_PROVIDER_TABLE_QUERY_KEYS) {
    params.delete(key);
  }
  return params;
}

export function normalizeSpecializationKey(value: string) {
  return normalizeSpecializationLabelKey(value);
}

export function splitSpecializationValue(value: string) {
  const seen = new Set<string>();
  return value.split(",").flatMap((part) => {
    const trimmed = part.trim();
    const key = normalizeSpecializationKey(trimmed);
    if (!trimmed || seen.has(key)) return [];
    seen.add(key);
    return [trimmed];
  });
}

export function joinSpecializationValue(values: string[]) {
  return values.join(", ");
}

export function firstSpecializationValue(value: string) {
  return splitSpecializationValue(value)[0] ?? "";
}

export function normalizeInsuranceProviderKey(value: string) {
  return value.trim().replace(/\s+/g, " ").toLocaleLowerCase();
}

export function splitInsuranceProviderValue(value: string) {
  const seen = new Set<string>();
  return value.split(",").flatMap((part) => {
    const trimmed = part.trim();
    const key = normalizeInsuranceProviderKey(trimmed);
    if (!trimmed || seen.has(key)) return [];
    seen.add(key);
    return [trimmed];
  });
}

export function joinInsuranceProviderValue(values: string[]) {
  return values.join(", ");
}

export function insuranceProviderFieldLabel(lang: "de" | "ru") {
  return lang === "de" ? "Versicherungen" : "Страховые";
}

export function insuranceProviderPlaceholder(lang: "de" | "ru") {
  return lang === "de" ? "Versicherung auswählen" : "Выбрать страховую";
}

export const INSURANCE_TYPE_OPTION_VALUES = ["private", "public", "self_pay", "foreign"] as const;

export function insuranceTypeLabel(value: string, t: Translations) {
  if (value === "private") return t.insurance_private;
  if (value === "public") return t.insurance_public;
  if (value === "self_pay") return t.insurance_self_pay;
  if (value === "foreign") return t.insurance_foreign;
  return value;
}

export function specializationRuLabel(item: SpecializationItem) {
  return specializationLabelForItem(item, "ru");
}

export function specializationDeLabel(item: SpecializationItem) {
  return specializationLabelForItem(item, "de");
}

export function specializationOptionLabel(item: SpecializationItem, lang: "de" | "ru") {
  return specializationLabelForItem(item, lang);
}

export function specializationOptionValue(item: SpecializationItem) {
  return item.code || item.name_en;
}

export function specializationDisplayValue(
  value: string,
  items: SpecializationItem[],
  lang: "de" | "ru",
) {
  const key = normalizeSpecializationKey(value);
  const match = items.find((item) =>
    [
      item.code,
      item.name_en,
      item.name_de,
      item.name_ru,
    ].some((candidate) => candidate && normalizeSpecializationKey(candidate) === key),
  );
  return match ? specializationOptionLabel(match, lang) : specializationLabelForValue(value, items, lang);
}

export function taxonomyNodeLabel(node: ProviderTaxonomyNode | null | undefined, lang: "de" | "ru") {
  if (!node) return "";
  if (lang === "ru") {
    return node.name_ru || node.name_de || node.name_en || humanizeCode(node.code);
  }
  return node.name_de || node.name_en || node.name_ru || humanizeCode(node.code);
}

export function taxonomyPathLabel(
  node: ProviderTaxonomyNode | null | undefined,
  nodes: ProviderTaxonomyNode[],
  lang: "de" | "ru",
  options: { omitProviderKindRoot?: boolean } = {},
) {
  if (!node) return "";
  const nodesById = new Map(nodes.map((item) => [item.id, item]));
  const path: ProviderTaxonomyNode[] = [];
  let current: ProviderTaxonomyNode | undefined = node;
  while (current) {
    path.unshift(current);
    current = current.parent_id ? nodesById.get(current.parent_id) : undefined;
  }
  const visiblePath =
    options.omitProviderKindRoot && path.length > 1 && path[0]?.level === "category"
      ? path.slice(1)
      : path;
  return visiblePath.map((item) => taxonomyNodeLabel(item, lang)).join(" / ");
}

export function taxonomyLeafLabel(
  taxonomyNode: ProviderTaxonomyNode | null | undefined,
  taxonomyPath: ProviderTaxonomyNode[] | null | undefined,
  lang: "de" | "ru",
) {
  return taxonomyNodeLabel(taxonomyPath?.at(-1) ?? taxonomyNode, lang);
}

export const GENERIC_TAXONOMY_FILTER_KEYS = new Set([
  "city",
  "country",
  "fachbereich",
  "specializations",
  "doctor_name",
  "doctor_fachbereich",
  "service_name",
  "has_contract",
  "internal_rating",
  "linked_patient",
]);

export const TAXONOMY_ATTRIBUTE_LABELS: Record<string, { de: string; ru: string }> = {
  vehicle_class: { de: "Fahrzeugklasse", ru: "Класс автомобиля" },
  passenger_capacity: { de: "Passagierkapazitaet", ru: "Пассажировместимость" },
  medical_equipment: { de: "Medizinische Ausstattung", ru: "Медицинское оснащение" },
  airport: { de: "Flughafen", ru: "Аэропорт" },
  aircraft_type: { de: "Flugzeugtyp", ru: "Тип воздушного судна" },
  stars: { de: "Kategorie / Sterne", ru: "Категория / звёзды" },
  michelin_stars: { de: "Michelin-Sterne", ru: "Звёзды Michelin" },
  room_type: { de: "Zimmertyp", ru: "Тип номера" },
  cuisine: { de: "Kueche", ru: "Кухня" },
  diet: { de: "Diät / Ernährung", ru: "Диета / питание" },
  language: { de: "Sprache", ru: "Язык" },
  music_direction: { de: "Musikrichtung", ru: "Направление музыки" },
  sport_type: { de: "Sportart", ru: "Вид спорта" },
  government_affiliation: { de: "Staatliche Zugehörigkeit", ru: "Государственная принадлежность" },
  administrative_specialization: { de: "Verwaltungsspezialisierung", ru: "Административная специализация" },
  legal_area: { de: "Rechtsgebiet", ru: "Область права" },
};

export function taxonomyAttributeKeys(node: ProviderTaxonomyNode | null | undefined) {
  return (node?.filter_keys ?? []).filter((key) => !GENERIC_TAXONOMY_FILTER_KEYS.has(key));
}

export function taxonomyAttributeLabel(key: string, lang: "de" | "ru") {
  return TAXONOMY_ATTRIBUTE_LABELS[key]?.[lang] ?? humanizeCode(key);
}

export function serviceTaxonomyLabel(
  service: ServiceItem,
  nodes: ProviderTaxonomyNode[],
  lang: "de" | "ru",
) {
  const node =
    service.taxonomy_node ??
    nodes.find((item) => item.id === service.taxonomy_node_id) ??
    null;
  return taxonomyPathLabel(node, nodes, lang) || taxonomyNodeLabel(node, lang);
}

export type WeeklyAvailabilitySchedule = ReturnType<typeof parseWeeklyAvailability>;
export type WeeklyAvailabilityRow = WeeklyAvailabilitySchedule[number];

export function buildAvailabilityEditorSchedule(value: string) {
  return normalizeWeeklyAvailabilitySchedule(parseWeeklyAvailability(value));
}

export function weeklyAvailabilityIntervalItems(row: WeeklyAvailabilityRow) {
  return row.intervals.map((interval, intervalIndex) => ({
    interval,
    intervalIndex,
    key: `${row.day}-${intervalIndex}`,
  }));
}

export type ProvidersPageProps = {
  detailRouteId?: string;
};

export type ProviderCatalogMode = "providers" | "people";

export type CatalogPersonContext = {
  providerId: string;
  personId: string;
  personType: ProviderPeoplePersonType;
  providerType: ProviderType;
};

export type DoctorDetailView =
  | {
      source: "provider";
      providerName: string;
      providerType: ProviderType;
      doctor: DoctorSummary;
    }
  | {
      source: "catalog";
      row: ProviderPeopleRow;
    };

export type StaffDetailView =
  | {
      source: "provider";
      providerName: string;
      staff: ProviderStaff;
    }
  | {
      source: "catalog";
      row: ProviderPeopleRow;
    };

export type DoctorRelationshipFormState = {
  id: string;
  sourceDoctorId: string;
  targetProviderId: string;
  targetDoctorId: string;
  relationshipType: DoctorRelationship["relationship_type"];
  description: string;
  notes: string;
  isActive: boolean;
};

export const DOCTOR_ROLE_CODES: readonly DoctorRoleCode[] = [
  "clinical_director",
  "chefarzt",
  "oberarzt",
  "facharzt",
  "assistenzarzt",
  "other",
];

export function isDoctorRoleCode(value: string | null | undefined): value is DoctorRoleCode {
  return DOCTOR_ROLE_CODES.includes(value as DoctorRoleCode);
}

export function providerPeopleSpecializationsToText(row: ProviderPeopleRow) {
  const labels: string[] = [];
  for (const item of row.specializations) {
    const label = item.code || item.name_en || "";
    if (label) {
      labels.push(label);
    }
  }
  return labels.length > 0 ? labels.join(", ") : row.fachbereich ?? "";
}

export function providerPeopleInsuranceProvidersToText(row: ProviderPeopleRow) {
  return row.insurance_providers
    .flatMap((item) => {
      const label = item.name.trim();
      return label ? [label] : [];
    })
    .join(", ");
}

export function providerPeopleContactsToForm(row: ProviderPeopleRow): DoctorFormState["contacts"] {
  const contacts = row.contacts.flatMap((contact, index): DoctorFormState["contacts"] => {
    const value = contact.value.trim();
    if (!value) return [];
    return [{
      id: contact.id ?? makeContactFormId(`person-contact-${index}`),
      contactKind: contact.contact_kind === "email" ? "email" : "phone",
      contactType:
        contact.contact_type === "private" || contact.contact_type === "other"
          ? contact.contact_type
          : "work",
      value,
      isPrimary: contact.is_primary,
      notes: contact.notes ?? "",
    }];
  });

  if (contacts.length === 0) {
    if (row.phone) {
      contacts.push({
        id: makeContactFormId("person-phone"),
        contactKind: "phone",
        contactType: "work",
        value: row.phone,
        isPrimary: true,
        notes: "",
      });
    }
    if (row.email) {
      contacts.push({
        id: makeContactFormId("person-email"),
        contactKind: "email",
        contactType: "work",
        value: row.email,
        isPrimary: true,
        notes: "",
      });
    }
  }

  return normalizePrimaryContacts(contacts);
}

export function providerPeopleDoctorToForm(row: ProviderPeopleRow): DoctorFormState {
  const roleCode = isDoctorRoleCode(row.role_code) ? row.role_code : row.role_code ? "other" : "";
  const contacts = providerPeopleContactsToForm(row);
  return {
    ...blankDoctorForm(),
    id: row.person_id,
    sharedIdentityId: row.shared_identity_id ?? row.person_id,
    name: row.display_name ?? row.name,
    firstName: row.first_name ?? "",
    lastName: row.last_name ?? "",
    title: row.title ?? "",
    roleCode,
    roleLabel: roleCode === "other" ? row.role_label ?? row.role_code ?? "" : row.role_label ?? "",
    subrole: row.subrole ?? "",
    website: row.website ?? "",
    addressSupplement: row.address_supplement ?? "",
    schwerpunkt: row.schwerpunkt ?? "",
    gender: row.gender,
    openingHours: row.opening_hours ?? "",
    fachbereich: row.fachbereich ?? "",
    specializations: providerPeopleSpecializationsToText(row),
    insuranceProviders: providerPeopleInsuranceProvidersToText(row),
    languages: row.languages.join(", "),
    phone: row.phone ?? "",
    email: row.email ?? "",
    contacts,
    licenseNumber: row.license_number ?? "",
    licensingCountry: row.licensing_country ?? "",
    licensingValidUntil: row.licensing_valid_until ?? "",
    notes: row.notes ?? "",
  };
}

export function providerPeopleDoctorToNewProviderForm(row: ProviderPeopleRow): DoctorFormState {
  return {
    ...providerPeopleDoctorToForm(row),
    id: "",
    sharedIdentityId: doctorIdentityValue(row),
  };
}

export function providerPeopleDoctorOptionLabel(row: ProviderPeopleRow) {
  const name =
    doctorListDisplayName({
      name: row.display_name ?? row.name,
      title: row.title,
      gender: row.gender,
    }) || row.name;
  return [name, row.provider_name].filter(Boolean).join(" - ");
}

export function providerDoctorFormForPayload(
  form: DoctorFormState,
  providerType: ProviderType,
): DoctorFormState {
  if (providerType === "medical") return form;

  return {
    ...form,
    title: "",
    roleCode: "",
    roleLabel: "",
    fachbereich: "",
    schwerpunkt: "",
    specializations: "",
    insuranceProviders: "",
    licenseNumber: "",
    licensingCountry: "",
    licensingValidUntil: "",
  };
}

export function providerPeopleStaffToForm(row: ProviderPeopleRow): StaffFormState {
  const contacts = providerPeopleContactsToForm(row);
  const firstName = row.first_name ?? "";
  const lastName = row.last_name ?? "";
  const gender = row.gender;
  return {
    ...blankStaffForm(),
    id: row.person_id,
    firstName,
    lastName,
    displayName: composeStaffDisplayName(firstName, lastName, gender) || row.display_name || row.name,
    role: row.role_code ?? "staff",
    department: row.department ?? "",
    gender,
    openingHours: row.opening_hours ?? "",
    status: row.status,
    phone: row.phone ?? "",
    email: row.email ?? "",
    contacts,
    notes: row.notes ?? "",
  };
}

export type ProvidersPageState = {
  sortStack: SortStack;
  providers: ProviderSummary[];
  listBusy: boolean;
  listError: string;
  listVersion: number;
  taxonomyNodes: ProviderTaxonomyNode[];
  specializations: SpecializationItem[];
  insuranceProviders: InsuranceProviderItem[];
  specializationDialogOpen: boolean;
  specializationBusy: boolean;
  specializationError: string;
  staffRoles: ProviderStaffRoleItem[];
  parentProviderOptions: ProviderSummary[];
  peopleRows: ProviderPeopleRow[];
  peoplePatientOptions: ProviderPeoplePatientOption[];
  peopleBusy: boolean;
  peopleError: string;
  createOpen: boolean;
  createBusy: boolean;
  createError: string;
  createForm: ProviderFormState;
  detailOpen: boolean;
  selectedId: string;
  detail: ProviderDetail | null;
  detailBusy: boolean;
  detailError: string;
  detailVersion: number;
  providerForm: ProviderFormState;
  providerBusy: boolean;
  providerError: string;
  providerActionBusy: string | null;
  doctorForm: DoctorFormState;
  doctorDialogOpen: boolean;
  doctorBusy: boolean;
  doctorError: string;
  relationshipForm: DoctorRelationshipFormState;
  relationshipDialogOpen: boolean;
  relationshipBusy: boolean;
  relationshipError: string;
  relationshipTargetDoctors: DoctorSummary[];
  relationshipTargetDoctorsBusy: boolean;
  serviceForm: ServiceFormState;
  serviceDialogOpen: boolean;
  serviceBusy: boolean;
  serviceError: string;
  staffForm: StaffFormState;
  staffDialogOpen: boolean;
  staffRoleDialogOpen: boolean;
  staffRoleBusy: boolean;
  staffRoleError: string;
  staffBusy: boolean;
  staffError: string;
};

export type RelationshipDeleteTarget = {
  sourceDoctorId: string;
  relationshipId: string;
  doctorName: string;
};

export type ProvidersPagePatch =
  | Partial<ProvidersPageState>
  | ((current: ProvidersPageState) => Partial<ProvidersPageState>);

export function providersPageReducer(
  state: ProvidersPageState,
  patch: ProvidersPagePatch,
): ProvidersPageState {
  return {
    ...state,
    ...(typeof patch === "function" ? patch(state) : patch),
  };
}

export function createProvidersPageFieldPatch<K extends keyof ProvidersPageState>(
  field: K,
  value: SetStateAction<ProvidersPageState[K]>,
): ProvidersPagePatch {
  return (current) => {
    const nextValue =
      typeof value === "function"
        ? (value as (previous: ProvidersPageState[K]) => ProvidersPageState[K])(current[field])
        : value;
    return { [field]: nextValue } as Partial<ProvidersPageState>;
  };
}

export function blankDoctorRelationshipForm(
  sourceDoctorId = "",
  targetProviderId = "",
): DoctorRelationshipFormState {
  return {
    id: "",
    sourceDoctorId,
    targetProviderId,
    targetDoctorId: "",
    relationshipType: "professional",
    description: "",
    notes: "",
    isActive: true,
  };
}

export function normalizeProviderPeopleFiltersForScope(
  filters: ProviderPeopleFilters,
  forceNonMedical: boolean,
): ProviderPeopleFilters {
  if (!forceNonMedical) {
    return filters.personType === "doctor" && !filters.providerType
      ? { ...filters, providerType: "medical" }
      : filters;
  }
  return {
    ...filters,
    providerType: "non_medical",
    fachbereich: "",
    specialization: "",
    patientId: "",
    insuranceProvider: "",
  };
}

export function readProviderPeopleFilters(
  searchParams: URLSearchParams,
  forceNonMedical: boolean,
): ProviderPeopleFilters {
  return normalizeProviderPeopleFiltersForScope(
    {
      ...DEFAULT_PROVIDER_PEOPLE_FILTERS,
      search: searchParams.get("people_search") ?? "",
      personType:
        searchParams.get("person_type") === "doctor" ||
        searchParams.get("person_type") === "staff"
          ? (searchParams.get("person_type") as ProviderPeopleFilters["personType"])
          : "",
      providerId: searchParams.get("people_provider") ?? "",
      providerType:
        searchParams.get("people_provider_type") === "medical" ||
        searchParams.get("people_provider_type") === "non_medical"
          ? (searchParams.get(
              "people_provider_type",
            ) as ProviderPeopleFilters["providerType"])
          : "",
      taxonomyNodeId: searchParams.get("people_taxonomy") ?? "",
      gender:
        searchParams.get("people_gender") === "male" ||
        searchParams.get("people_gender") === "female" ||
        searchParams.get("people_gender") === "unknown"
          ? (searchParams.get("people_gender") as ProviderPeopleFilters["gender"])
          : "",
      fachbereich: searchParams.get("people_fachbereich") ?? "",
      specialization: searchParams.get("people_specialization") ?? "",
      role: searchParams.get("people_role") ?? "",
      patientId: searchParams.get("people_patient") ?? "",
      insuranceProvider: searchParams.get("people_insurance") ?? "",
      activeOnly: searchParams.get("people_active") !== "false",
    },
    forceNonMedical,
  );
}

export function providerPeopleFiltersEqual(
  left: ProviderPeopleFilters,
  right: ProviderPeopleFilters,
) {
  return (Object.keys(left) as (keyof ProviderPeopleFilters)[]).every(
    (key) => left[key] === right[key],
  );
}

export const PERSISTED_PROVIDER_FILTER_KEYS = [
  "providerType",
  "activeOnly",
  "hasContract",
  "taxonomyNodeId",
  "taxonomyAttributeKey",
  "taxonomyAttributeValue",
  "internalRatingGte",
  "specializations",
  "insuranceProvider",
] as const satisfies readonly (keyof ProviderFilters)[];

export type PersistedProviderFilters = Pick<
  ProviderFilters,
  (typeof PERSISTED_PROVIDER_FILTER_KEYS)[number]
>;

export const PROVIDER_FILTER_URL_PARAMS = [
  "q",
  "active",
  "provider_type",
  "contract",
  "specializations",
  "taxonomy",
  "internal_rating",
  "attr_key",
  "attr_value",
  "insurance",
] as const;

export function pickPersistedProviderFilters(filters: ProviderFilters): PersistedProviderFilters {
  return {
    providerType: filters.providerType,
    activeOnly: filters.activeOnly,
    hasContract: filters.hasContract,
    taxonomyNodeId: filters.taxonomyNodeId,
    taxonomyAttributeKey: filters.taxonomyAttributeKey,
    taxonomyAttributeValue: filters.taxonomyAttributeValue,
    internalRatingGte: filters.internalRatingGte,
    specializations: filters.specializations,
    insuranceProvider: filters.insuranceProvider,
  };
}

export function providerWebsiteInvalidText(lang: string) {
  return lang === "de"
    ? "Webseite: bitte eine Webadresse wie www.klinik.de eingeben."
    : "Сайт: укажите веб-адрес, например www.klinik.de.";
}

export function contactTypeDisplay(
  contactType: string | null | undefined,
  t: Translations,
) {
  const l = (key: string) => t.uiText[key] ?? key;
  if (contactType === "private") return l("providers_contact_type_private");
  if (contactType === "department") return l("providers_contact_type_department");
  if (contactType === "other") return l("providers_contact_type_other");
  return l("providers_contact_type_work");
}

export function contactAddLabel(
  contactKind: "phone" | "email",
  t: Translations,
  lang: "de" | "ru",
) {
  const addLabel = t.uiText.patients_add ?? "Добавить";
  if (lang === "de") {
    return `${contactKind === "email" ? t.field_email : t.field_phone} ${addLabel}`;
  }
  return contactKind === "email"
    ? `${addLabel} электронную почту`
    : `${addLabel} телефон`;
}

export function providerContactNames(contact: { label?: string | null; department?: string | null }): string[] {
  const names: string[] = [];
  for (const value of [contact.department, contact.label]) {
    const name = value?.trim();
    if (name && !names.some((known) => known.toLocaleLowerCase("de-DE") === name.toLocaleLowerCase("de-DE"))) {
      names.push(name);
    }
  }
  return names;
}

export function formatProviderRating(value: number | null | undefined, fallback: string) {
  if (typeof value !== "number" || !Number.isFinite(value)) return fallback;
  const bounded = Math.max(0, Math.min(5, value));
  const formatted = Number.isInteger(bounded) ? String(bounded) : bounded.toFixed(1);
  return `${formatted}/5`;
}

export function contractReadOnlyValue(value: unknown, fallback: string) {
  if (value === null || value === undefined) return fallback;
  if (typeof value === "string") return value.trim() || fallback;
  if (typeof value === "object") {
    const summary = (value as { summary?: unknown }).summary;
    return typeof summary === "string" && summary.trim() ? summary : fallback;
  }
  return fallback;
}

export function taxonomyAttributeReadOnlyRows(detail: ProviderDetail, lang: "de" | "ru") {
  const nodeKeys = taxonomyAttributeKeys(detail.taxonomy_node);
  const keys = new Set([
    ...nodeKeys,
    ...Object.keys(detail.taxonomy_attributes ?? {}),
  ]);

  return Array.from(keys).flatMap((key) => {
    const raw: unknown = detail.taxonomy_attributes?.[key];
    const plain = (item: unknown) =>
      typeof item === "string" || typeof item === "number" || typeof item === "boolean"
        ? String(item)
        : "";
    const value = Array.isArray(raw)
      ? raw.map(plain).filter((item) => item.trim()).join(", ")
      : plain(raw);
    return value.trim()
      ? [{ label: taxonomyAttributeLabel(key, lang), value }]
      : [];
  });
}

export function patientProfileHref(patientId: string) {
  return `/patients/${encodeURIComponent(patientId)}`;
}

export type SpecializationDraft = {
  nameEn: string;
  nameDe: string;
  nameRu: string;
  sortOrder: string;
  isActive: boolean;
};

export function blankSpecializationDraft(): SpecializationDraft {
  return {
    nameEn: "",
    nameDe: "",
    nameRu: "",
    sortOrder: "1000",
    isActive: true,
  };
}

export function specializationToDraft(item: SpecializationItem): SpecializationDraft {
  return {
    nameEn: item.name_en,
    nameDe: item.name_de ?? "",
    nameRu: item.name_ru ?? item.name_en ?? "",
    sortOrder: String(item.sort_order),
    isActive: item.is_active,
  };
}

export function specializationDraftPayload(draft: SpecializationDraft) {
  const ruName = draft.nameRu.trim();
  const deName = draft.nameDe.trim();
  const fallbackName = ruName || deName;

  return {
    name_en: draft.nameEn.trim() || fallbackName,
    name_de: deName || fallbackName || null,
    name_ru: ruName || fallbackName || null,
    sort_order: Number.parseInt(draft.sortOrder, 10) || 1000,
    is_active: draft.isActive,
  };
}

export function hasSpecializationDraftChanges(
  draft: SpecializationDraft,
  editingItem?: SpecializationItem,
) {
  const baseline = editingItem
    ? specializationToDraft(editingItem)
    : blankSpecializationDraft();

  return (
    draft.nameEn !== baseline.nameEn ||
    draft.nameDe !== baseline.nameDe ||
    draft.nameRu !== baseline.nameRu ||
    draft.sortOrder !== baseline.sortOrder ||
    draft.isActive !== baseline.isActive
  );
}

export type StaffRoleDraft = {
  nameDe: string;
  nameRu: string;
  sortOrder: string;
  isActive: boolean;
};

export function blankStaffRoleDraft(): StaffRoleDraft {
  return {
    nameDe: "",
    nameRu: "",
    sortOrder: "1000",
    isActive: true,
  };
}

export function staffRoleToDraft(role: ProviderStaffRoleItem): StaffRoleDraft {
  return {
    nameDe: role.name_de ?? "",
    nameRu: role.name_ru ?? "",
    sortOrder: String(role.sort_order),
    isActive: role.is_active,
  };
}

export function staffRoleDraftPayload(draft: StaffRoleDraft) {
  const ruName = draft.nameRu.trim();
  const deName = draft.nameDe.trim();
  const fallbackName = ruName || deName;

  return {
    name_en: fallbackName,
    name_de: deName || fallbackName || null,
    name_ru: ruName || fallbackName || null,
    sort_order: Number.parseInt(draft.sortOrder, 10) || 1000,
    is_active: draft.isActive,
  };
}

export function hasStaffRoleDraftChanges(
  draft: StaffRoleDraft,
  editingRole?: ProviderStaffRoleItem,
) {
  const baseline = editingRole
    ? staffRoleToDraft(editingRole)
    : blankStaffRoleDraft();

  return (
    draft.nameDe !== baseline.nameDe ||
    draft.nameRu !== baseline.nameRu ||
    draft.sortOrder !== baseline.sortOrder ||
    draft.isActive !== baseline.isActive
  );
}

export function specializationText(
  specializations:
    | { name_en?: string | null; name_de?: string | null; name_ru?: string | null; code?: string }[]
    | undefined,
  fallback?: string | null,
  lang: "de" | "ru" = "de",
) {
  const labels: string[] = [];
  for (const item of specializations ?? []) {
    const label = specializationOptionLabel(item as SpecializationItem, lang);
    if (label) {
      labels.push(label);
    }
  }
  if (labels.length) return labels.join(", ");
  return fallback ? specializationLabelForValue(fallback, specializations ?? [], lang) : "";
}

export function insuranceTypeLabels(
  items: { name?: string | null }[] | undefined,
  t: Translations,
) {
  const seen = new Set<string>();
  return (items ?? [])
    .flatMap((item) => {
      const raw = item.name?.trim();
      if (!raw) return [];
      const label = insuranceTypeLabel(raw, t);
      const key = normalizeInsuranceProviderKey(label);
      if (seen.has(key)) return [];
      seen.add(key);
      return [label];
    });
}

export function insuranceTypeText(
  items: { name?: string | null }[] | undefined,
  t: Translations,
) {
  return insuranceTypeLabels(items, t).join(", ");
}

export function insuranceCoverageSummary(
  items: { name?: string | null }[] | undefined,
  t: Translations,
) {
  const labels = insuranceTypeLabels(items, t);
  return {
    count: labels.length,
    text: labels.join(", "),
  };
}

export function contactSummary(
  contacts: { contact_kind: string; contact_type: string; value: string; is_primary?: boolean }[] | undefined,
  fallbackPhone?: string | null,
  fallbackEmail?: string | null,
) {
  const primaryPhone =
    contacts?.find((contact) => contact.contact_kind === "phone" && contact.is_primary)?.value ??
    contacts?.find((contact) => contact.contact_kind === "phone")?.value ??
    fallbackPhone;
  const primaryEmail =
    contacts?.find((contact) => contact.contact_kind === "email" && contact.is_primary)?.value ??
    contacts?.find((contact) => contact.contact_kind === "email")?.value ??
    fallbackEmail;
  return [primaryPhone, primaryEmail].filter(Boolean).join(" - ");
}

export function staffRoleDisplayName(role: ProviderStaffRoleItem | undefined, lang: "de" | "ru") {
  if (!role) return "";
  return lang === "de"
    ? role.name_de || role.name_ru || role.code
    : role.name_ru || role.name_de || role.code;
}

export function staffRoleLabel(code: string, roles: ProviderStaffRoleItem[], lang: "de" | "ru") {
  const roleLabel = staffRoleDisplayName(roles.find((role) => role.code === code), lang);
  if (roleLabel) return roleLabel;
  const uiTextKey = `providers_staff_role_${code}`;
  const fallbackLabel = uiText(uiTextKey, lang);
  return fallbackLabel === uiTextKey ? humanizeCode(code) : fallbackLabel;
}

export function providerWorkTypeName(
  workType: SpecializationWorkType,
  lang: "de" | "ru",
) {
  return lang === "de"
    ? workType.name_de ||
        workType.name_en ||
        workType.name_ru ||
        workType.name_es ||
        workType.code
    : workType.name_ru ||
        workType.name_de ||
        workType.name_en ||
        workType.name_es ||
        workType.code;
}

export function providerWorkTypePrice(workType: SpecializationWorkType) {
  return formatMoneyRange(workType.min_price_eur, workType.max_price_eur);
}

export const INTERACTION_KIND_LABEL_KEYS = {
  appointment: "interaction_appointment",
  concierge_service: "activity_entity_concierge_service",
  service: "interaction_service",
  activity: "interaction_activity",
} satisfies Partial<Record<string, TranslationKey>>;

export const INTERACTION_STATUS_LABEL_KEYS = {
  planned: "operations_status_planned",
  scheduled: "operations_status_planned",
  requested: "documents_requested",
  booked: "operations_status_booked",
  confirmed: "operations_status_confirmed",
  in_progress: "operations_status_in_progress",
  in_service: "operations_status_in_service",
  completed: "common_completed",
  cancelled: "invoices_workspace_status_cancelled",
  draft: "invoices_workspace_status_draft",
  delivered: "operations_status_delivered",
  approved: "operations_status_approved",
} satisfies Partial<Record<string, TranslationKey>>;

export const INTERACTION_TYPE_LABEL_KEYS = {
  medical: "providers_type_medical",
  non_medical: "providers_type_non_medical",
  internal: "operations_status_internal",
  hotel: "services_type_hotel",
  transfer: "services_type_transfer",
  vip_terminal: "services_type_vip_terminal",
  flight: "services_type_flight",
  chauffeur: "services_type_chauffeur",
  translation_support: "services_type_translation_support",
  other: "services_type_other",
} satisfies Partial<Record<string, TranslationKey>>;

export const AUTO_CREATED_NON_MEDICAL_NOTE = "auto-created from non-medical appointment";

export function normalizeInteractionCode(value: string | null | undefined) {
  return (value ?? "").trim().toLowerCase().replace(/[\s-]+/g, "_");
}

export function interactionLabel(
  value: string | null | undefined,
  labelKeys: Partial<Record<string, TranslationKey>>,
  translations: Translations,
) {
  const normalized = normalizeInteractionCode(value);
  if (!normalized) return translations.common_not_set;
  const labelKey = labelKeys[normalized];
  return labelKey ? translations[labelKey] : humanizeCode(normalized);
}

export function interactionKindLabel(value: string | null | undefined, translations: Translations) {
  return interactionLabel(value, INTERACTION_KIND_LABEL_KEYS, translations);
}

export function interactionStatusLabel(value: string | null | undefined, translations: Translations) {
  return interactionLabel(value, INTERACTION_STATUS_LABEL_KEYS, translations);
}

export function interactionTypeLabel(value: string | null | undefined, translations: Translations) {
  return interactionLabel(value, INTERACTION_TYPE_LABEL_KEYS, translations);
}

export function interactionNoteLabel(value: string | null | undefined, lang: "de" | "ru") {
  const note = value?.trim();
  if (!note) return null;
  if (note.toLowerCase() === AUTO_CREATED_NON_MEDICAL_NOTE) {
    return lang === "de"
      ? "Automatisch aus einem nicht-medizinischen Termin erstellt."
      : "Автоматически создано из немедицинского приёма.";
  }
  return note;
}

export const PROVIDERS_PAGE_LANGUAGE_HELPERS = {
  interactionKindLabel,
  interactionStatusLabel,
  interactionTypeLabel,
  serviceTaxonomyLabel,
  staffRoleLabel,
  taxonomyAttributeLabel,
  taxonomyAttributeReadOnlyRows,
  taxonomyLeafLabel,
};

export function useProvidersPageLanguageHelpers() {
  return useLanguageBound(PROVIDERS_PAGE_LANGUAGE_HELPERS);
}
