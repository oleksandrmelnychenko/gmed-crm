import { normalizeCitizenships } from "@/components/ui/citizenship-multi-select";
import type { LoginEmailDeliveryStatus } from "@/lib/api/types";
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
  /** The card header's statement summary behind the balance (QA verify2 B-3). */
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
  /**
   * The patient's portal login (`null` without one). Only sent to the CEO,
   * the CEO assistant and patient managers — `undefined` for everyone else.
   */
  portal_account?: PatientPortalAccountSummary | null;
  /** The current subscription — the account type; same audience. */
  subscription?: PatientSubscriptionSummary | null;
};

export type PatientPortalAccountSummary = {
  user_id: string;
  email: string | null;
  is_active: boolean;
  password_change_pending: boolean;
  last_login_at: string | null;
  login_emailed_at: string | null;
  login_email_delivery?: LoginEmailDeliveryStatus | null;
  /** Open «Passwort vergessen?» request of the login (sign-in page). */
  access_requested_at?: string | null;
};

/** The three tariffs an order can carry (owner decision 2026-10-05). */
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
  /** Citizenships as ISO 3166-1 alpha-2 codes; `nationality` keeps the first. */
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
  /** The identity document staff read from the scan (converted lead): passport, id_card, residence_permit. */
  id_document_type?: string | null;
  id_issuing_authority?: string | null;
  /** ISO alpha-2 code (an older value may still be a country name). */
  id_issuing_country?: string | null;
  id_issued_on?: string | null;
  passport_expiry?: string | null;
  passport_status?: "valid" | "expiring" | "expired" | "unknown";
  passport_expired?: boolean;
  passport_expiring?: boolean;
  passport_days_until_expiry?: number | null;
  legal_status?: unknown;
  /**
   * The signed documents behind DSGVO consent and the confidentiality
   * release, keyed by compliance kind (`normalizePatientLegalStatusEvidence`);
   * sent with `legal_status` only.
   */
  legal_status_evidence?: unknown;
  clinical_warnings?: string | null;
  notes?: string | null;
  /**
   * Field groups the caller's role does not receive (`patient_detail_hidden_fields`
   * on the server): "insurance", "address", "passport", "emergency_contact",
   * "legal_status", ... The card shows them as hidden, never as "not set".
   */
  hidden_fields?: string[];
};

/** Whether the server left `group` out of the patient detail for the caller's role. */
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
  /** "manual" (assigned by a manager) or "interpreter_booking" (ends with the booking). */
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
  /**
   * The person's date of birth (YYYY-MM-DD) and ISO citizenships (client decision 2026-11-02:
   * several may be entered). Asked only for a contact not linked to a patient record.
   */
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
  /**
   * ISO codes; several citizenships (client decision 2026-11-02). Saved as `citizenships` with
   * `nationality` = the first one, like the profile editor.
   */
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

const PATIENT_INSURANCE_TYPE_ORDER = ["private", "public", "self_pay", "foreign"] as const;
const PATIENT_INSURANCE_TYPE_ORDER_SET: ReadonlySet<string> = new Set(PATIENT_INSURANCE_TYPE_ORDER);

/** Distinct, ordered insurance types present on the given patients. */
export function collectPatientInsuranceTypeOptions(
  patients: readonly Pick<PatientSummary, "insurance_type">[],
): string[] {
  const present = new Set<string>();
  for (const patient of patients) {
    const value = (patient.insurance_type ?? "").trim();
    if (PATIENT_INSURANCE_TYPE_ORDER_SET.has(value)) {
      present.add(value);
    }
  }
  return PATIENT_INSURANCE_TYPE_ORDER.filter((value) => present.has(value));
}

/** Keep only patients whose insurance type matches the selection. */
export function filterPatientsByInsuranceType<
  T extends Pick<PatientSummary, "insurance_type">,
>(patients: readonly T[], insuranceType: string): T[] {
  const selected = insuranceType.trim();
  if (!selected) return patients as T[];
  return patients.filter(
    (patient) => (patient.insurance_type ?? "").trim() === selected,
  );
}

/**
 * Roles that take part in the patient assignment hierarchy (see
 * `canAssignTarget`); assignment stays role-based on top of `patients.view`.
 */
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
    // No default: the sex is chosen explicitly (a silent "male" got saved).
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

/**
 * The identity fields of a trusted contact for the relation payload: a separate contact's date of
 * birth and citizenships; a contact linked to a patient record leaves them out, so the server keeps
 * what the relation stores.
 */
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

/**
 * The languages of the language picker as the server stores them, the same
 * for "New patient" and the profile editor (QA 2026-10-12 B2-13): ISO codes
 * in lower case, each once. A value an older record keeps as a name
 * ("Русский") is sent back unchanged, so the server keeps it.
 */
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
  // A birth date in the future has no age: it made a "minor" nobody can be (QA 2026-11-11 V-15).
  return age < 0 ? null : age;
}

export function patientDisplayName(patient: Pick<PatientSummary, "first_name" | "last_name" | "title">): string {
  const parts = [patient.title, patient.first_name, patient.last_name].flatMap((part) => {
    const trimmed = part?.trim();
    return trimmed ? [trimmed] : [];
  });
  return parts.join(" ").trim();
}

/**
 * The list's order by patient: first and last name as shown, without the
 * title, so «Dr.» or an old «Frau» does not group the rows (QA T6-10).
 */
export function patientSortName(patient: Pick<PatientSummary, "first_name" | "last_name">): string {
  return [patient.first_name, patient.last_name]
    .map((part) => part?.trim() ?? "")
    .filter(Boolean)
    .join(" ")
    .toLocaleLowerCase();
}

/** The avatar's letters: first and last name, never the title (QA T6-10). */
export function patientInitials(
  patient: Pick<PatientSummary, "first_name" | "last_name"> & { patient_id?: string | null },
): string {
  const first = Array.from(patient.first_name?.trim() ?? "")[0] ?? "";
  const last = Array.from(patient.last_name?.trim() ?? "")[0] ?? "";
  const letters = `${first}${last}` || (Array.from(patient.patient_id?.trim() ?? "")[0] ?? "");
  return letters.toLocaleUpperCase();
}

/**
 * The titles printed before the name (the patient's `title`; the gendered
 * «Herr»/«Frau» comes from the gender, documents.rs). A list instead of free
 * text (QA T6-10); a title stored before stays offered as its own option.
 */
export const PATIENT_TITLE_OPTIONS = ["Dr.", "Prof.", "Prof. Dr."] as const;

export function patientTitleOptions(current: string | null | undefined): string[] {
  const value = current?.trim() ?? "";
  const options: string[] = [...PATIENT_TITLE_OPTIONS];
  return value && !options.includes(value) ? [...options, value] : options;
}

export function buildPatientsPath(filters: PatientFilters) {
  const params = new URLSearchParams();
  if (filters.search.trim()) params.set("search", filters.search.trim());
  // Server defaults active_only=true, so we always pass it explicitly:
  //   "true"        → only active rows from the server
  //   "false"       → only inactive (server returns all, client filters)
  //   ""            → "All" filter, also returns all from the server
  //   "prospective" → prospect patients only (server-side lifecycle filter)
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

/** "GMED Reserve", "GMED One", … for the account type of a subscription. */
export function subscriptionKindLabel(subscription: { kind: SubscriptionKind }, lang: string): string {
  const label = SUBSCRIPTION_KIND_LABELS[subscription.kind] ?? SUBSCRIPTION_KIND_LABELS.other;
  return lang === "de" ? label.de : label.ru;
}

