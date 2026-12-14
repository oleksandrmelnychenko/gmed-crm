import { appDateKey } from "@/lib/app-time-zone";
import { isValidEmailAddress } from "@/lib/contact-validation";
import { isKnownNoMailEmail } from "@/lib/email-domain-check";
import { moneyInputText, parseMoneyInput } from "@/lib/money";
import type {
  DoctorFormState,
  DoctorSummary,
  PersonContactFormState,
  ProviderContactFormState,
  ProviderDetail,
  ProviderFormState,
  ProviderPersonGender,
  ProviderType,
  ServiceFormState,
  ServiceItem,
  StaffFormState,
} from "../types";
import {
  composeDoctorDisplayName,
  composeStaffDisplayName,
  formatDoctorTitleValue,
} from "./doctor-names";

type ContactPayload = {
  contact_kind: "phone" | "email";
  contact_type: "work" | "private" | "other";
  value: string;
  is_primary: boolean;
  notes?: string | null;
};

type ProviderContactPayload = {
  contact_kind: "phone" | "email";
  contact_type: "work" | "department" | "other";
  label?: string | null;
  department?: string | null;
  value: string;
  is_primary: boolean;
  notes?: string | null;
};

export function blankProviderForm(providerType: ProviderType = "medical"): ProviderFormState {
  return {
    name: "",
    providerType,
    legalName: "",
    taxId: "",
    addressSupplement: "",
    addressStreet: "",
    addressCity: "",
    addressZip: "",
    addressCountry: "",
    phone: "",
    email: "",
    contacts: [],
    website: "",
    openingHours: "",
    fachbereich: "",
    specializations: "",
    insuranceProviders: "",
    parentProviderId: "",
    organizationLevel: "organization",
    taxonomyNodeId: "",
    taxonomyAttributes: "{}",
    internalRating: "",
    internalRatingNote: "",
    contractText: "",
    notes: "",
  };
}

export function blankDoctorForm(): DoctorFormState {
  return {
    id: "",
    sharedIdentityId: "",
    name: "",
    firstName: "",
    lastName: "",
    title: "",
    roleCode: "",
    roleLabel: "",
    subrole: "",
    website: "",
    addressSupplement: "",
    schwerpunkt: "",
    gender: "unknown",
    openingHours: "",
    fachbereich: "",
    specializations: "",
    insuranceProviders: "",
    languages: "",
    phone: "",
    email: "",
    privatePhone: "",
    privateEmail: "",
    contacts: [],
    licenseNumber: "",
    licensingCountry: "",
    licensingValidUntil: "",
    notes: "",
  };
}

export function blankServiceForm(priceType: ServiceFormState["priceType"] = "fixed"): ServiceFormState {
  return {
    id: "",
    serviceName: "",
    description: "",
    taxonomyNodeId: "",
    taxonomyAttributes: "{}",
    price: "",
    priceType,
    priceFrom: "",
    priceTo: "",
    priceNote: "",
    currency: "EUR",
    validFrom: appDateKey(),
    validTo: "",
  };
}

export function blankStaffForm(): StaffFormState {
  return {
    id: "",
    firstName: "",
    lastName: "",
    displayName: "",
    role: "staff",
    department: "",
    gender: "unknown",
    openingHours: "",
    status: "active",
    phone: "",
    email: "",
    privatePhone: "",
    privateEmail: "",
    contacts: [],
    notes: "",
  };
}

function toOptional(value: string) {
  const trimmed = value.trim();
  return trimmed ? trimmed : null;
}

function parseCommaList(value: string) {
  return value.split(",").flatMap((item) => {
    const trimmed = item.trim();
    return trimmed ? [trimmed] : [];
  });
}

function parseUniqueCommaList(value: string) {
  const seen = new Set<string>();
  const result: string[] = [];
  for (const item of parseCommaList(value)) {
    const key = item.toLocaleLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    result.push(item);
  }
  return result;
}

function specializationsToText(items?: { name_en?: string | null; code?: string }[], fallback = "") {
  const labels: string[] = [];
  for (const item of items ?? []) {
    const label = item.code || item.name_en || "";
    if (label) labels.push(label);
  }
  return labels.length ? labels.join(", ") : fallback;
}

function insuranceProvidersToText(items?: { name?: string | null }[]) {
  const seen = new Set<string>();
  const labels: string[] = [];
  for (const item of items ?? []) {
    const label = item.name?.trim();
    if (!label) continue;
    const key = label.toLocaleLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    labels.push(label);
  }
  return labels.join(", ");
}

function contactValue(
  contacts: { contact_kind: string; contact_type: string; value: string; is_primary?: boolean }[] | undefined,
  kind: "phone" | "email",
  type: "work" | "private",
  fallback = "",
) {
  const typed = contacts?.find((contact) => contact.contact_kind === kind && contact.contact_type === type);
  const primary = contacts?.find((contact) => contact.contact_kind === kind && contact.is_primary);
  return typed?.value ?? primary?.value ?? fallback;
}

export function makeContactFormId(prefix = "contact") {
  if (typeof crypto !== "undefined" && "randomUUID" in crypto) {
    return `${prefix}-${crypto.randomUUID()}`;
  }
  return `${prefix}-${Date.now()}-${Math.random().toString(36).slice(2)}`;
}

function ensureContactPrimary<T extends PersonContactFormState>(contacts: T[]) {
  return contacts.map((contact, _index, all) => {
    const sameKind = all.filter((item) => item.contactKind === contact.contactKind);
    const firstPrimary = sameKind.find((item) => item.isPrimary);
    if (firstPrimary) {
      return { ...contact, isPrimary: contact.id === firstPrimary.id };
    }
    return { ...contact, isPrimary: sameKind[0]?.id === contact.id };
  });
}

function ensureProviderContactPrimary<T extends ProviderContactFormState>(contacts: T[]) {
  return contacts.map((contact, _index, all) => {
    const sameKind = all.filter((item) => item.contactKind === contact.contactKind);
    const firstPrimary = sameKind.find((item) => item.isPrimary);
    if (firstPrimary) {
      return { ...contact, isPrimary: contact.id === firstPrimary.id };
    }
    return { ...contact, isPrimary: sameKind[0]?.id === contact.id };
  });
}

function toContactForms(
  contacts: {
    id?: string | null;
    contact_kind: string;
    contact_type: string;
    value: string;
    is_primary?: boolean;
    notes?: string | null;
  }[] | undefined,
  fallbackPhone = "",
  fallbackEmail = "",
) {
  const normalized = (contacts ?? []).flatMap((contact, index): PersonContactFormState[] => {
    const contactKind = contact.contact_kind === "email" ? "email" : "phone";
    const contactType =
      contact.contact_type === "private" || contact.contact_type === "other"
        ? contact.contact_type
        : "work";
    const value = contact.value?.trim() ?? "";
    if (!value) return [];
    return [{
      id: contact.id ?? makeContactFormId(`contact-${index}`),
      contactKind,
      contactType,
      value,
      isPrimary: Boolean(contact.is_primary),
      notes: contact.notes ?? "",
    }];
  });

  if (normalized.length > 0) {
    return ensureContactPrimary(normalized);
  }

  return ensureContactPrimary([
    fallbackPhone && {
      id: makeContactFormId("legacy-phone"),
      contactKind: "phone" as const,
      contactType: "work" as const,
      value: fallbackPhone,
      isPrimary: true,
      notes: "",
    },
    fallbackEmail && {
      id: makeContactFormId("legacy-email"),
      contactKind: "email" as const,
      contactType: "work" as const,
      value: fallbackEmail,
      isPrimary: true,
      notes: "",
    },
  ].filter(Boolean) as PersonContactFormState[]);
}

function toProviderContactForms(
  contacts: {
    id?: string | null;
    contact_kind: string;
    contact_type: string;
    label?: string | null;
    department?: string | null;
    value: string;
    is_primary?: boolean;
    notes?: string | null;
  }[] | undefined,
  fallbackPhone = "",
  fallbackEmail = "",
) {
  const normalized = (contacts ?? []).flatMap((contact, index): ProviderContactFormState[] => {
    const contactKind = contact.contact_kind === "email" ? "email" : "phone";
    const contactType =
      contact.contact_type === "department" || contact.contact_type === "other"
        ? contact.contact_type
        : "work";
    const value = contact.value?.trim() ?? "";
    if (!value) return [];
    return [{
      id: contact.id ?? makeContactFormId(`provider-contact-${index}`),
      contactKind,
      contactType,
      label: contact.label ?? "",
      department: contact.department ?? "",
      value,
      isPrimary: Boolean(contact.is_primary),
      notes: contact.notes ?? "",
    }];
  });

  if (normalized.length > 0) {
    return ensureProviderContactPrimary(normalized);
  }

  return ensureProviderContactPrimary([
    fallbackPhone && {
      id: makeContactFormId("provider-legacy-phone"),
      contactKind: "phone" as const,
      contactType: "work" as const,
      label: "",
      department: "",
      value: fallbackPhone,
      isPrimary: true,
      notes: "",
    },
    fallbackEmail && {
      id: makeContactFormId("provider-legacy-email"),
      contactKind: "email" as const,
      contactType: "work" as const,
      label: "",
      department: "",
      value: fallbackEmail,
      isPrimary: true,
      notes: "",
    },
  ].filter(Boolean) as ProviderContactFormState[]);
}

function buildDynamicContacts(contacts: PersonContactFormState[]): ContactPayload[] {
  return contacts.flatMap((contact): ContactPayload[] => {
    const value = toOptional(contact.value);
    if (!value) return [];
    return [{
      contact_kind: contact.contactKind,
      contact_type: contact.contactType,
      value,
      is_primary: contact.isPrimary,
      notes: toOptional(contact.notes),
    }];
  });
}

function buildProviderContacts(contacts: ProviderContactFormState[]): ProviderContactPayload[] {
  return contacts.flatMap((contact): ProviderContactPayload[] => {
    const value = toOptional(contact.value);
    if (!value) return [];
    return [{
      contact_kind: contact.contactKind,
      contact_type: contact.contactType,
      label: toOptional(contact.label),
      department: toOptional(contact.department),
      value,
      is_primary: contact.isPrimary,
      notes: toOptional(contact.notes),
    }];
  });
}

function buildDoctorContacts(form: DoctorFormState): ContactPayload[] {
  return buildDynamicContacts(form.contacts);
}

function buildStaffContacts(form: StaffFormState): ContactPayload[] {
  return buildDynamicContacts(form.contacts);
}

function primaryContact(
  contacts: ContactPayload[],
  kind: "phone" | "email",
) {
  return (
    contacts.find((contact) => contact.contact_kind === kind && contact.is_primary)?.value ??
    contacts.find((contact) => contact.contact_kind === kind)?.value ??
    null
  );
}

function primaryProviderContact(
  contacts: ProviderContactPayload[],
  kind: "phone" | "email",
) {
  return (
    contacts.find((contact) => contact.contact_kind === kind && contact.is_primary)?.value ??
    contacts.find((contact) => contact.contact_kind === kind)?.value ??
    null
  );
}

function normalizeGender(value?: string | null): ProviderPersonGender {
  return value === "male" || value === "female" ? value : "unknown";
}

function stringifyContract(value: unknown) {
  if (value === null || value === undefined || value === "") return "";
  if (typeof value === "string") return value;
  if (typeof value === "object" && value && "summary" in value) {
    const summary = (value as { summary?: unknown }).summary;
    if (typeof summary === "string") return summary;
  }
  try {
    return JSON.stringify(value, null, 2);
  } catch {
    return "";
  }
}

function parseContract(value: string) {
  const trimmed = value.trim();
  if (!trimmed) return null;
  if (trimmed.startsWith("{") || trimmed.startsWith("[")) {
    return JSON.parse(trimmed);
  }
  return { summary: trimmed };
}

function stringifyJsonRecord(value: Record<string, unknown> | null | undefined) {
  if (!value || Object.keys(value).length === 0) return "{}";
  try {
    return JSON.stringify(value, null, 2);
  } catch {
    return "{}";
  }
}

function parseJsonRecord(value: string) {
  const trimmed = value.trim();
  if (!trimmed) return {};
  const parsed = JSON.parse(trimmed);
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return {};

  const record: Record<string, unknown> = {};
  for (const [key, rawValue] of Object.entries(parsed as Record<string, unknown>)) {
    if (typeof rawValue === "string") {
      const trimmedValue = rawValue.trim();
      if (trimmedValue) {
        record[key] = trimmedValue;
      }
    } else if (rawValue !== null && rawValue !== undefined) {
      record[key] = rawValue;
    }
  }
  return record;
}

function parseOptionalNumber(value: string) {
  const trimmed = value.trim();
  if (!trimmed) return null;
  const parsed = Number.parseFloat(trimmed);
  return Number.isFinite(parsed) ? parsed : null;
}

export function providerToForm(detail: ProviderDetail): ProviderFormState {
  return {
    name: detail.name,
    providerType: detail.provider_type,
    legalName: detail.legal_name ?? "",
    taxId: detail.tax_id ?? "",
    addressSupplement: detail.address_supplement ?? "",
    addressStreet: detail.address_street ?? "",
    addressCity: detail.address_city ?? "",
    addressZip: detail.address_zip ?? "",
    addressCountry: detail.address_country ?? "",
    phone: detail.phone ?? "",
    email: detail.email ?? "",
    contacts: toProviderContactForms(detail.contacts, detail.phone ?? "", detail.email ?? ""),
    website: detail.website ?? "",
    openingHours: detail.opening_hours ?? "",
    fachbereich: detail.fachbereich ?? "",
    specializations: specializationsToText(detail.specializations, detail.fachbereich ?? ""),
    insuranceProviders: insuranceProvidersToText(detail.insurance_providers),
    parentProviderId: detail.parent_provider_id ?? "",
    organizationLevel: detail.organization_level ?? "organization",
    taxonomyNodeId: detail.taxonomy_node_id ?? detail.taxonomy_node?.id ?? "",
    taxonomyAttributes: stringifyJsonRecord(detail.taxonomy_attributes),
    internalRating: detail.internal_rating == null ? "" : String(detail.internal_rating),
    internalRatingNote: detail.internal_rating_note ?? "",
    contractText: stringifyContract(detail.kooperationsvertrag),
    notes: detail.notes ?? "",
  };
}

export function doctorToForm(doctor: DoctorSummary): DoctorFormState {
  return {
    id: doctor.id,
    sharedIdentityId: doctor.shared_identity_id ?? doctor.id,
    name: doctor.name,
    firstName: doctor.first_name ?? "",
    lastName: doctor.last_name ?? "",
    title: doctor.title ?? "",
    roleCode: doctor.role_code ?? "",
    roleLabel: doctor.role_label ?? "",
    subrole: doctor.subrole ?? "",
    website: doctor.website ?? "",
    addressSupplement: doctor.address_supplement ?? "",
    schwerpunkt: doctor.schwerpunkt ?? "",
    gender: normalizeGender(doctor.gender),
    openingHours: doctor.opening_hours ?? "",
    fachbereich: doctor.fachbereich ?? "",
    specializations: specializationsToText(doctor.specializations, doctor.fachbereich ?? ""),
    insuranceProviders: insuranceProvidersToText(doctor.insurance_providers),
    languages: doctor.languages?.join(", ") ?? "",
    phone: contactValue(doctor.contacts, "phone", "work", doctor.phone ?? ""),
    email: contactValue(doctor.contacts, "email", "work", doctor.email ?? ""),
    privatePhone: contactValue(doctor.contacts, "phone", "private"),
    privateEmail: contactValue(doctor.contacts, "email", "private"),
    contacts: toContactForms(doctor.contacts, doctor.phone ?? "", doctor.email ?? ""),
    licenseNumber: doctor.license_number ?? "",
    licensingCountry: doctor.licensing_country ?? "",
    licensingValidUntil: doctor.licensing_valid_until ?? "",
    notes: doctor.notes ?? "",
  };
}

export function applyDoctorFieldChange(
  current: DoctorFormState,
  field: keyof DoctorFormState,
  value: string,
): DoctorFormState {
  const next: DoctorFormState = { ...current, [field]: value };
  if (field === "firstName" || field === "lastName" || field === "gender") {
    next.name =
      composeDoctorDisplayName(next.firstName, next.lastName, next.gender) || next.name;
  }
  return next;
}

export function serviceToForm(service: ServiceItem): ServiceFormState {
  return {
    id: service.id,
    serviceName: service.service_name,
    description: service.description ?? "",
    taxonomyNodeId: service.taxonomy_node_id ?? service.taxonomy_node?.id ?? "",
    taxonomyAttributes: stringifyJsonRecord(service.taxonomy_attributes),
    price: moneyInputText(service.price),
    priceType: service.price_type || "fixed",
    priceFrom: moneyInputText(service.price_from ?? service.price),
    priceTo: moneyInputText(service.price_to ?? service.price),
    priceNote: service.price_note ?? "",
    currency: service.currency || "EUR",
    validFrom: service.valid_from || appDateKey(),
    validTo: service.valid_to ?? "",
  };
}

export function staffToForm(staff: {
  id: string;
  first_name: string | null;
  last_name: string | null;
  display_name: string;
  role: string;
  department: string | null;
  gender?: string | null;
  opening_hours?: string | null;
  status: StaffFormState["status"];
  phone?: string | null;
  email?: string | null;
  contacts?: { contact_kind: string; contact_type: string; value: string; is_primary?: boolean }[];
  notes: string | null;
}): StaffFormState {
  const contacts = toContactForms(staff.contacts, staff.phone ?? "", staff.email ?? "");
  const firstName = staff.first_name ?? "";
  const lastName = staff.last_name ?? "";
  const gender = normalizeGender(staff.gender);
  return {
    id: staff.id,
    firstName,
    lastName,
    displayName: composeStaffDisplayName(firstName, lastName, gender) || staff.display_name || "",
    role: staff.role ?? "staff",
    department: staff.department ?? "",
    gender,
    openingHours: staff.opening_hours ?? "",
    status: staff.status ?? "active",
    phone: contactValue(staff.contacts, "phone", "work", staff.phone ?? ""),
    email: contactValue(staff.contacts, "email", "work", staff.email ?? ""),
    privatePhone: contactValue(staff.contacts, "phone", "private"),
    privateEmail: contactValue(staff.contacts, "email", "private"),
    contacts,
    notes: staff.notes ?? "",
  };
}

export function applyStaffFieldChange(
  current: StaffFormState,
  field: keyof StaffFormState,
  value: string,
): StaffFormState {
  const next: StaffFormState = { ...current, [field]: value };
  if (field === "firstName" || field === "lastName" || field === "gender") {
    next.displayName =
      composeStaffDisplayName(next.firstName, next.lastName, next.gender) || next.displayName;
  }
  return next;
}

export function contactEmailsValid(contacts: readonly { contact_kind: "phone" | "email"; value: string }[]) {
  return contacts.every((contact) => contact.contact_kind !== "email" || !contact.value.trim() || isValidEmailAddress(contact.value));
}

const WEBSITE_HOST_LABEL = /^[A-Za-z0-9\u00C0-\uFFFF](?:[A-Za-z0-9\u00C0-\uFFFF-]{0,61}[A-Za-z0-9\u00C0-\uFFFF])?$/;

export function providerWebsiteHref(value: string | null | undefined): string | null {
  const raw = (value ?? "").trim();
  if (!raw || /\s/.test(raw)) return null;
  const withScheme = /^https?:\/\//i.test(raw) ? raw : `https://${raw}`;
  let url: URL;
  try {
    url = new URL(withScheme);
  } catch {
    return null;
  }
  if (url.username || url.password) return null;
  const host = url.hostname;
  const labels = host.split(".");
  if (labels.length < 2 || !labels.every((label) => WEBSITE_HOST_LABEL.test(label) || label.startsWith("xn--"))) {
    return null;
  }
  const tld = labels[labels.length - 1];
  if (!/^[A-Za-z]{2,}$/.test(tld) && !tld.toLowerCase().startsWith("xn--")) return null;
  return withScheme;
}

export function providerWebsiteValid(value: string | null | undefined) {
  return !(value ?? "").trim() || providerWebsiteHref(value) !== null;
}

export function firstNoMailContactEmail(contacts: readonly { contact_kind: "phone" | "email"; value: string }[]) {
  return contacts.find((contact) => contact.contact_kind === "email" && isKnownNoMailEmail(contact.value))?.value ?? null;
}

export function toProviderPayload(form: ProviderFormState, forceNonMedical: boolean) {
  const providerType = forceNonMedical ? "non_medical" : form.providerType;
  const isMedical = providerType === "medical";
  const contacts = buildProviderContacts(form.contacts);
  return {
    name: form.name.trim(),
    provider_type: providerType,
    legal_name: toOptional(form.legalName),
    tax_id: toOptional(form.taxId),
    address_supplement: toOptional(form.addressSupplement),
    address_street: toOptional(form.addressStreet),
    address_city: toOptional(form.addressCity),
    address_zip: toOptional(form.addressZip),
    address_country: toOptional(form.addressCountry),
    phone: primaryProviderContact(contacts, "phone"),
    email: primaryProviderContact(contacts, "email"),
    contacts,
    website: toOptional(form.website),
    opening_hours: toOptional(form.openingHours),
    fachbereich: isMedical ? toOptional(form.fachbereich) : null,
    specializations: isMedical ? parseCommaList(form.specializations || form.fachbereich) : [],
    insurance_providers: isMedical ? parseUniqueCommaList(form.insuranceProviders) : [],
    parent_provider_id: toOptional(form.parentProviderId),
    organization_level: form.organizationLevel,
    taxonomy_node_id: toOptional(form.taxonomyNodeId),
    taxonomy_attributes: parseJsonRecord(form.taxonomyAttributes),
    internal_rating: parseOptionalNumber(form.internalRating),
    internal_rating_note: toOptional(form.internalRatingNote),
    kooperationsvertrag: parseContract(form.contractText),
    notes: toOptional(form.notes),
  };
}

export function toDoctorPayload(form: DoctorFormState) {
  const name =
    composeDoctorDisplayName(form.firstName, form.lastName, form.gender) || form.name.trim();
  const contacts = buildDoctorContacts(form);
  return {
    name,
    shared_identity_id: toOptional(form.sharedIdentityId),
    first_name: toOptional(form.firstName),
    last_name: toOptional(form.lastName),
    display_name: name,
    title: toOptional(formatDoctorTitleValue(form.title)),
    role_code: toOptional(form.roleCode),
    role_label: form.roleCode === "other" ? toOptional(form.roleLabel) : null,
    subrole: toOptional(form.subrole),
    website: toOptional(form.website),
    address_supplement: toOptional(form.addressSupplement),
    schwerpunkt: toOptional(form.schwerpunkt),
    gender: form.gender,
    opening_hours: toOptional(form.openingHours),
    fachbereich: toOptional(form.fachbereich),
    specializations: parseCommaList(form.specializations || form.fachbereich),
    insurance_providers: parseUniqueCommaList(form.insuranceProviders),
    languages: parseCommaList(form.languages),
    phone: primaryContact(contacts, "phone"),
    email: primaryContact(contacts, "email"),
    contacts,
    license_number: toOptional(form.licenseNumber),
    licensing_country: toOptional(form.licensingCountry),
    licensing_valid_until: toOptional(form.licensingValidUntil),
    notes: toOptional(form.notes),
  };
}

function typedMoney(value: string): number {
  const amount = parseMoneyInput(value);
  return Number.isFinite(amount) ? amount : 0;
}

export function toServicePayload(form: ServiceFormState) {
  const priceType = form.priceType || "fixed";
  const fixedPrice = typedMoney(form.price || form.priceFrom || "0");
  const priceFrom = typedMoney(form.priceFrom || form.price || "0");
  const priceTo = typedMoney(form.priceTo || form.priceFrom || form.price || "0");
  return {
    service_name: form.serviceName.trim(),
    description: toOptional(form.description),
    price: priceType === "on_request" ? 0 : priceType === "range" ? priceFrom : fixedPrice,
    price_type: priceType,
    price_from: priceType === "on_request" ? null : priceFrom,
    price_to: priceType === "on_request" ? null : priceTo,
    price_note: toOptional(form.priceNote),
    currency: toOptional(form.currency) ?? "EUR",
    valid_from: toOptional(form.validFrom),
    valid_to: toOptional(form.validTo),
    taxonomy_node_id: toOptional(form.taxonomyNodeId),
    taxonomy_attributes: parseJsonRecord(form.taxonomyAttributes),
  };
}

export function toStaffPayload(form: StaffFormState) {
  const displayName =
    composeStaffDisplayName(form.firstName, form.lastName, form.gender) || form.displayName.trim();
  return {
    first_name: toOptional(form.firstName),
    last_name: toOptional(form.lastName),
    display_name: displayName,
    role: toOptional(form.role) ?? "staff",
    department: toOptional(form.department),
    gender: form.gender,
    opening_hours: toOptional(form.openingHours),
    status: form.status,
    notes: toOptional(form.notes),
    contacts: buildStaffContacts(form),
  };
}
