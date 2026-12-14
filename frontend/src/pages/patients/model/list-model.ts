import { normalizeCitizenships } from "@/components/ui/citizenship-multi-select";
import type { LoginEmailDeliveryStatus } from "@/lib/api/types";
import type { OpenPortalRequest } from "@/lib/portal-requests";
import { nationalityCountryCode } from "./nationalities";
import { appDateKeyOf, appWallClock, parseDateKey } from "@/lib/app-time-zone";
import { actorRole, hasCapability, type Actor } from "@/lib/permissions";

export type PatientSummary = {
  id: string;
  patient_id: string;
  title?: string | null;
  first_name?: string | null;
  last_name?: string | null;
  birth_date?: string | null;
  gender: string;
  nationality?: string | null;
  residence_country?: string | null;
  languages?: string[];
  functional_labels?: string[];
  phone_primary?: string | null;
  email?: string | null;
  insurance_provider?: string | null;
  insurance_type?: string | null;
  account_balance?: string | null;
  account_balance_currency?: string | null;
  account_balance_side?: "debit" | "credit" | "settled" | "reconciliation_required";
  account_balance_summary?: {
    closing_balance: string | null;
    provisional_balance?: string | null;
    balance_side: "debit" | "credit" | "settled" | "reconciliation_required";
    third_party_open_due?: string | null;
    available_prepayment?: string | null;
  } | null;
  is_active: boolean;
  lifecycle_status?: "prospective" | "active" | "inactive" | "deleted";
  created_at: string;
  portal_account?: PatientPortalAccountSummary | null;
  subscription?: PatientSubscriptionSummary | null;
  open_portal_requests?: OpenPortalRequest[];
};

export type PatientPortalAccountSummary = {
  user_id: string;
  email: string | null;
  is_active: boolean;
  password_change_pending: boolean;
  last_login_at: string | null;
  login_emailed_at: string | null;
  login_email_delivery?: LoginEmailDeliveryStatus | null;
  access_requested_at?: string | null;
};

export type SubscriptionKind = "gmed_one" | "gmed_reserve" | "treatment" | "other";

export type PatientSubscriptionSummary = {
  kind: SubscriptionKind;
  package_key: string;
  name: string | null;
  status: "draft" | "active" | "paused" | null;
  starts_on: string | null;
  ends_on: string | null;
};

export type PatientDetail = PatientSummary & {
  citizenships?: string[];
  updated_at?: string;
  phone_secondary?: string | null;
  contacts?: PatientContact[];
  address_supplement?: string | null;
  address_street?: string | null;
  address_city?: string | null;
  address_zip?: string | null;
  address_country?: string | null;
  insurance_number?: string | null;
  emergency_contact_name?: string | null;
  emergency_contact_phone?: string | null;
  emergency_contact_relation?: string | null;
  intake_profile?: Record<string, unknown> | null;
  source_lead_id?: string | null;
  lead_snapshot?: Record<string, unknown> | null;
  passport_number?: string | null;
  id_document_type?: string | null;
  id_issuing_authority?: string | null;
  id_issuing_country?: string | null;
  id_issued_on?: string | null;
  passport_expiry?: string | null;
  passport_status?: "valid" | "expiring" | "expired" | "unknown";
  passport_expired?: boolean;
  passport_expiring?: boolean;
  passport_days_until_expiry?: number | null;
  legal_status?: unknown;
  legal_status_evidence?: unknown;
  clinical_warnings?: string | null;
  notes?: string | null;
  hidden_fields?: string[];
};

export function patientFieldHidden(
  detail: Pick<PatientDetail, "hidden_fields"> | null | undefined,
  group: string,
): boolean {
  return detail?.hidden_fields?.includes(group) ?? false;
}

export type PatientAssignment = {
  user_id: string;
  user_name: string;
  user_email?: string;
  user_role: string;
  user_active: boolean;
  source?: "manual" | "interpreter_booking" | "lead_guardian";
  assigned_by_name: string | null;
  assigned_at: string;
  revoked_at: string | null;
};

export type StaffOption = {
  id: string;
  name: string;
  role: string;
};

export type ProviderOption = {
  id: string;
  name: string;
  provider_type: string;
  address_city: string | null;
  taxonomy_node_id?: string | null;
  taxonomy_node_ids?: string[];
  taxonomy_path?: Array<{ id?: string | null }>;
};

export type DoctorOption = {
  id: string;
  name: string;
  title: string | null;
  fachbereich: string | null;
};

type PatientContact = {
  id: string | null;
  contact_kind: "phone" | "email";
  contact_type: "work" | "private" | "other";
  value: string;
  is_primary: boolean;
  notes: string | null;
};

export type PatientContactFormState = {
  id: string;
  contactKind: "phone" | "email";
  contactType: "work" | "private" | "other";
  value: string;
  isPrimary: boolean;
  notes: string;
};

export type PatientContactPayload = {
  contact_kind: "phone" | "email";
  contact_type: "work" | "private" | "other";
  value: string;
  is_primary: boolean;
  notes: string | null;
};

export type PatientTrustedContactFormState = {
  id: string;
  persistedId: string | null;
  relatedPatientId: string | null;
  name: string;
  phone: string;
  email: string;
  relation: string;
  notes: string;
  birthDate?: string;
  citizenships?: string[];
};

export type PatientFilters = {
  search: string;
  activeOnly: string;
  providerId: string;
  doctorId: string;
  insuranceProvider: string;
};

export type PatientFormState = {
  title: string;
  firstName: string;
  lastName: string;
  birthDate: string;
  gender: string;
  nationality: string;
  citizenships: string[];
  residenceCountry: string;
  languages: string;
  functionalLabels: string;
  phonePrimary: string;
  phoneSecondary: string;
  email: string;
  contacts: PatientContactFormState[];
  addressSupplement: string;
  addressStreet: string;
  addressCity: string;
  addressZip: string;
  addressCountry: string;
  insuranceProvider: string;
  insuranceNumber: string;
  insuranceType: string;
  trustedContacts: PatientTrustedContactFormState[];
  notes: string;
};

export type PatientPermissions = {
  canViewPage: boolean;
  canCreateEdit: boolean;
  canFilterLifecycle: boolean;
  canViewAssignments: boolean;
  canManageAssignments: boolean;
  canViewFinancialBalance: boolean;
};

export const DEFAULT_PATIENT_FILTERS: PatientFilters = {
  search: "",
  activeOnly: "true",
  providerId: "",
  doctorId: "",
  insuranceProvider: "",
};

export const PATIENT_INSURANCE_TYPE_OPTIONS: readonly string[] = ["private", "public", "self_pay", "foreign"];

export function filterPatientsByInsuranceType<
  T extends Pick<PatientSummary, "insurance_type">,
>(patients: readonly T[], insuranceType: string): T[] {
  const selected = insuranceType.trim();
  if (!selected) return patients as T[];
  return patients.filter(
    (patient) => (patient.insurance_type ?? "").trim() === selected,
  );
}

const ASSIGNMENT_PARTICIPANT_ROLES = new Set([
  "ceo",
  "patient_manager",
  "teamlead_interpreter",
  "interpreter",
  "concierge",
]);

export function patientPermissions(actor?: Actor): PatientPermissions {
  const role = actorRole(actor);
  const canView = hasCapability(actor, "patients.view");
  const canEdit = hasCapability(actor, "patients.edit");
  return {
    canViewPage: canView,
    canCreateEdit: canEdit,
    canFilterLifecycle: canEdit,
    canViewAssignments: canView && ASSIGNMENT_PARTICIPANT_ROLES.has(role ?? ""),
    canManageAssignments:
      hasCapability(actor, "patients.assign") || (canView && role === "teamlead_interpreter"),
    canViewFinancialBalance: hasCapability(actor, "invoices.view"),
  };
}

export function blankPatientForm(): PatientFormState {
  return {
    title: "",
    firstName: "",
    lastName: "",
    birthDate: "",
    gender: "",
    nationality: "",
    citizenships: [],
    residenceCountry: "",
    languages: "",
    functionalLabels: "",
    phonePrimary: "",
    phoneSecondary: "",
    email: "",
    contacts: [
      {
        id: makePatientContactFormId("patient-phone"),
        contactKind: "phone",
        contactType: "private",
        value: "",
        isPrimary: true,
        notes: "",
      },
      {
        id: makePatientContactFormId("patient-email"),
        contactKind: "email",
        contactType: "private",
        value: "",
        isPrimary: true,
        notes: "",
      },
    ],
    addressSupplement: "",
    addressStreet: "",
    addressCity: "",
    addressZip: "",
    addressCountry: "",
    insuranceProvider: "",
    insuranceNumber: "",
    insuranceType: "",
    trustedContacts: [],
    notes: "",
  };
}

export function makePatientContactFormId(prefix = "patient-contact") {
  if (typeof crypto !== "undefined" && "randomUUID" in crypto) {
    return `${prefix}-${crypto.randomUUID()}`;
  }
  return `${prefix}-${Date.now()}-${Math.random().toString(36).slice(2)}`;
}

export function makePatientTrustedContactForm(
  relation = "other",
): PatientTrustedContactFormState {
  return {
    id: makePatientContactFormId("trusted-contact"),
    persistedId: null,
    relatedPatientId: null,
    name: "",
    phone: "",
    email: "",
    relation,
    notes: "",
    birthDate: "",
    citizenships: [],
  };
}

export function patientTrustedContactIdentityPayload(
  contact: PatientTrustedContactFormState,
): { birth_date?: string; citizenships?: string[] } {
  if (contact.relatedPatientId) return {};
  return {
    birth_date: (contact.birthDate ?? "").trim(),
    citizenships: normalizeCitizenships(contact.citizenships ?? []),
  };
}

export function normalizePatientTrustedContactRelation(value: string) {
  const normalized = value.trim().toLocaleLowerCase();
  if (/spouse|partner|ehe|супруг/.test(normalized)) return "spouse";
  if (/mother|mutter|мать|мам|мати/.test(normalized)) return "mother";
  if (/father|vater|отец|пап|батьк/.test(normalized)) return "father";
  if (/parent|eltern|родител/.test(normalized)) return "parent";
  if (/child|son|daughter|kind|ребен|сын|доч/.test(normalized)) return "child";
  if (/sibling|brother|sister|bruder|schwester|брат|сестр/.test(normalized)) return "sibling";
  if (/guardian|vormund|опек/.test(normalized)) return "guardian";
  if (/caregiver|betreuung|сопровож/.test(normalized)) return "caregiver";
  if (/friend|freund|друг/.test(normalized)) return "friend";
  if (/relative|angehör|родствен/.test(normalized)) return "relative";
  return "other";
}

export function patientTrustedContactsFromRelations(
  relations: ReadonlyArray<{
    id: string;
    related_patient_id?: string | null;
    related_name: string;
    related_display_name?: string | null;
    relation_type: string;
    is_emergency_contact: boolean;
    phone?: string | null;
    email?: string | null;
    notes?: string | null;
    birth_date?: string | null;
    citizenships?: string[] | null;
  }>,
): PatientTrustedContactFormState[] {
  return relations
    .filter((relation) => relation.is_emergency_contact)
    .map((relation) => ({
      id: relation.id,
      persistedId: relation.id,
      relatedPatientId: relation.related_patient_id ?? null,
      name: relation.related_display_name || relation.related_name,
      phone: relation.phone ?? "",
      email: relation.email ?? "",
      relation: normalizePatientTrustedContactRelation(relation.relation_type),
      notes: relation.notes ?? "",
      birthDate: relation.birth_date ?? "",
      citizenships: normalizeCitizenships(relation.citizenships ?? []),
    }));
}

export function patientTrustedContactsToPayload(
  contacts: PatientTrustedContactFormState[],
) {
  return contacts.flatMap((contact) => {
    const name = contact.name.trim();
    const phone = contact.phone.trim();
    const email = contact.email.trim();
    const notes = contact.notes.trim();
    if (!name && !phone && !email && !notes) return [];
    return [{
      ...contact,
      name,
      phone,
      email,
      relation: contact.relation.trim() || "other",
      notes,
    }];
  });
}

export function patientContactsToForm(detail: PatientDetail): PatientContactFormState[] {
  const contacts = (detail.contacts ?? []).flatMap(
    (contact, index): PatientContactFormState[] => {
      const value = contact.value.trim();
      if (!value) return [];
      return [
        {
          id: contact.id ?? makePatientContactFormId(`patient-contact-${index}`),
          contactKind: contact.contact_kind === "email" ? "email" : "phone",
          contactType:
            contact.contact_type === "work" || contact.contact_type === "other"
              ? contact.contact_type
              : "private",
          value,
          isPrimary: contact.is_primary,
          notes: contact.notes ?? "",
        },
      ];
    },
  );

  if (contacts.length === 0) {
    if (detail.phone_primary) {
      contacts.push({
        id: makePatientContactFormId("patient-phone-primary"),
        contactKind: "phone",
        contactType: "private",
        value: detail.phone_primary,
        isPrimary: true,
        notes: "",
      });
    }
    if (detail.phone_secondary) {
      contacts.push({
        id: makePatientContactFormId("patient-phone-secondary"),
        contactKind: "phone",
        contactType: "private",
        value: detail.phone_secondary,
        isPrimary: false,
        notes: "",
      });
    }
    if (detail.email) {
      contacts.push({
        id: makePatientContactFormId("patient-email"),
        contactKind: "email",
        contactType: "private",
        value: detail.email,
        isPrimary: true,
        notes: "",
      });
    }
  }

  return normalizePatientContactForms(contacts.length > 0 ? contacts : blankPatientForm().contacts);
}

export function normalizePatientContactForms(contacts: PatientContactFormState[]) {
  return contacts.map((contact, _index, all) => {
    const sameKind = all.filter((item) => item.contactKind === contact.contactKind);
    const firstPrimary = sameKind.find((item) => item.isPrimary);
    if (firstPrimary) {
      return { ...contact, isPrimary: contact.id === firstPrimary.id };
    }
    return { ...contact, isPrimary: sameKind[0]?.id === contact.id };
  });
}

export function toOptional(value: string) {
  const trimmed = value.trim();
  return trimmed ? trimmed : null;
}

export function patientContactFormsToPayload(contacts: PatientContactFormState[]) {
  const normalized: PatientContactPayload[] = normalizePatientContactForms(contacts).flatMap(
    (contact) => {
      const value = contact.value.trim();
      if (!value) return [];
      return [
        {
          contact_kind: contact.contactKind,
          contact_type: contact.contactType,
          value,
          is_primary: contact.isPrimary,
          notes: toOptional(contact.notes),
        },
      ];
    },
  );
  const phones = normalized.filter((contact) => contact.contact_kind === "phone");
  const emails = normalized.filter((contact) => contact.contact_kind === "email");
  const primaryPhone = phones.find((contact) => contact.is_primary) ?? phones[0];
  const secondaryPhone =
    phones.find((contact) => contact !== primaryPhone) ??
    phones.find((contact) => contact.value !== primaryPhone?.value);
  const primaryEmail = emails.find((contact) => contact.is_primary) ?? emails[0];

  return {
    contacts: normalized,
    phonePrimary: primaryPhone?.value ?? "",
    phoneSecondary: secondaryPhone?.value ?? "",
    email: primaryEmail?.value ?? "",
  };
}

export function parseLanguages(value: string) {
  const seen = new Set<string>();
  return value.split(",").flatMap((item) => {
    const trimmed = item.trim();
    const language = /^[A-Za-z]{2,3}$/.test(trimmed) ? trimmed.toLowerCase() : trimmed;
    const key = language.toLocaleLowerCase();
    if (!language || seen.has(key)) return [];
    seen.add(key);
    return [language];
  });
}

export function patientToForm(detail: PatientDetail): PatientFormState {
  return {
    title: detail.title ?? "",
    firstName: detail.first_name ?? "",
    lastName: detail.last_name ?? "",
    birthDate: detail.birth_date ?? "",
    gender: detail.gender ?? "male",
    nationality: detail.nationality ?? "",
    citizenships: detail.citizenships?.length
      ? normalizeCitizenships(detail.citizenships)
      : normalizeCitizenships([nationalityCountryCode(detail.nationality)]),
    residenceCountry: detail.residence_country ?? "",
    languages: detail.languages?.join(", ") ?? "",
    functionalLabels: detail.functional_labels?.join(", ") ?? "",
    phonePrimary: detail.phone_primary ?? "",
    phoneSecondary: detail.phone_secondary ?? "",
    email: detail.email ?? "",
    contacts: patientContactsToForm(detail),
    addressSupplement: detail.address_supplement ?? "",
    addressStreet: detail.address_street ?? "",
    addressCity: detail.address_city ?? "",
    addressZip: detail.address_zip ?? "",
    addressCountry: detail.address_country ?? "",
    insuranceProvider: detail.insurance_provider ?? "",
    insuranceNumber: detail.insurance_number ?? "",
    insuranceType: detail.insurance_type ?? "",
    trustedContacts: detail.emergency_contact_name || detail.emergency_contact_phone
      ? [{
          ...makePatientTrustedContactForm(
            normalizePatientTrustedContactRelation(
              detail.emergency_contact_relation ?? "other",
            ),
          ),
          name: detail.emergency_contact_name ?? "",
          phone: detail.emergency_contact_phone ?? "",
        }]
      : [],
    notes: detail.notes ?? "",
  };
}

export type PatientsDictionary = Record<string, string>;

export function computeAge(birthDate: string | null | undefined, now: Date = new Date()): number | null {
  if (!birthDate) return null;
  const dob = parseDateKey(appDateKeyOf(birthDate));
  if (!dob) return null;
  const today = appWallClock(now);
  let age = today.year - dob.year;
  const m = today.month - dob.month;
  if (m < 0 || (m === 0 && today.day < dob.day)) age -= 1;
  return age < 0 ? null : age;
}

export function patientDisplayName(patient: Pick<PatientSummary, "first_name" | "last_name" | "title">): string {
  const parts = [patient.title, patient.first_name, patient.last_name].flatMap((part) => {
    const trimmed = part?.trim();
    return trimmed ? [trimmed] : [];
  });
  return parts.join(" ").trim();
}

export function patientSortName(patient: Pick<PatientSummary, "first_name" | "last_name">): string {
  return [patient.first_name, patient.last_name]
    .map((part) => part?.trim() ?? "")
    .filter(Boolean)
    .join(" ")
    .toLocaleLowerCase();
}

export function patientInitials(
  patient: Pick<PatientSummary, "first_name" | "last_name"> & { patient_id?: string | null },
): string {
  const first = Array.from(patient.first_name?.trim() ?? "")[0] ?? "";
  const last = Array.from(patient.last_name?.trim() ?? "")[0] ?? "";
  const letters = `${first}${last}` || (Array.from(patient.patient_id?.trim() ?? "")[0] ?? "");
  return letters.toLocaleUpperCase();
}

export const PATIENT_TITLE_OPTIONS = ["Dr.", "Prof.", "Prof. Dr."] as const;

export function patientTitleOptions(current: string | null | undefined): string[] {
  const value = current ?? "";
  const options: string[] = [...PATIENT_TITLE_OPTIONS];
  return value.trim() && !options.includes(value) ? [...options, value] : options;
}

export function buildPatientsPath(filters: PatientFilters) {
  const params = new URLSearchParams();
  if (filters.search.trim()) params.set("search", filters.search.trim());
  if (filters.activeOnly === "prospective") {
    params.set("active_only", "false");
    params.set("lifecycle", "prospective");
  } else {
    params.set("active_only", filters.activeOnly === "true" ? "true" : "false");
  }
  if (filters.providerId) params.set("provider_id", filters.providerId);
  if (filters.doctorId) params.set("doctor_id", filters.doctorId);
  const query = params.toString();
  return query ? `/patients?${query}` : "/patients";
}

export function canAssignTarget(managerRole: string | undefined, targetRole: string) {
  switch (managerRole) {
    case "ceo":
      return ["patient_manager", "teamlead_interpreter", "interpreter", "concierge"].includes(
        targetRole
      );
    case "patient_manager":
      return ["teamlead_interpreter", "interpreter", "concierge"].includes(targetRole);
    case "teamlead_interpreter":
      return targetRole === "interpreter";
    default:
      return false;
  }
}

const SUBSCRIPTION_KIND_LABELS: Record<SubscriptionKind, { ru: string; de: string }> = {
  gmed_one: { ru: "GMED One", de: "GMED One" },
  gmed_reserve: { ru: "GMED Reserve", de: "GMED Reserve" },
  treatment: { ru: "Организация лечения", de: "Organisation der Behandlung" },
  other: { ru: "Пакет", de: "Paket" },
};

export function subscriptionKindLabel(subscription: { kind: SubscriptionKind }, lang: string): string {
  const label = SUBSCRIPTION_KIND_LABELS[subscription.kind] ?? SUBSCRIPTION_KIND_LABELS.other;
  return lang === "de" ? label.de : label.ru;
}

