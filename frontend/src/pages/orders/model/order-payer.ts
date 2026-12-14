import { isValidEmailAddress } from "@/lib/contact-validation";
import { relationNameSuggestsOrganisation } from "@/pages/patients/model/sheet-forms";

export type OrderPayerRole = "contracting_party" | "cost_bearer" | "invoice_address";

const ORDER_PAYER_ROLES: readonly OrderPayerRole[] = [
  "contracting_party",
  "cost_bearer",
  "invoice_address",
];

export type OrderPayerForm = {
  relationId: string;
  patientPid: string;
  role: OrderPayerRole | "";
  name: string;
  relationship: string;
  email: string;
  phone: string;
  addressSupplement: string;
  street: string;
  zip: string;
  city: string;
  country: string;
  notes: string;
  isOrganisation: boolean;
  organisationTouched: boolean;
};

export type OrderPayerSource = {
  payer_patient_relation_id: string | null;
  payer_patient_pid?: string | null;
  payer_role?: string | null;
  payer_contact_name: string | null;
  payer_contact_relationship: string | null;
  payer_contact_email: string | null;
  payer_contact_phone: string | null;
  payer_address_supplement?: string | null;
  payer_address_street?: string | null;
  payer_address_zip?: string | null;
  payer_address_city?: string | null;
  payer_address_country?: string | null;
  payer_notes: string | null;
  payer_contact_is_organisation?: boolean | null;
};

export const EMPTY_ORDER_PAYER: OrderPayerForm = {
  relationId: "",
  patientPid: "",
  role: "",
  name: "",
  relationship: "",
  email: "",
  phone: "",
  addressSupplement: "",
  street: "",
  zip: "",
  city: "",
  country: "",
  notes: "",
  isOrganisation: false,
  organisationTouched: false,
};

export function orderPayerToForm(source: OrderPayerSource): OrderPayerForm {
  const role = ORDER_PAYER_ROLES.find((known) => known === source.payer_role) ?? "";
  const name = source.payer_contact_name ?? "";
  return {
    relationId: source.payer_patient_relation_id ?? "",
    patientPid: source.payer_patient_pid ?? "",
    role,
    name,
    relationship: source.payer_contact_relationship ?? "",
    email: source.payer_contact_email ?? "",
    phone: source.payer_contact_phone ?? "",
    addressSupplement: source.payer_address_supplement ?? "",
    street: source.payer_address_street ?? "",
    zip: source.payer_address_zip ?? "",
    city: source.payer_address_city ?? "",
    country: source.payer_address_country ?? "",
    notes: source.payer_notes ?? "",
    isOrganisation: Boolean(name.trim()) && source.payer_contact_is_organisation === true,
    organisationTouched: Boolean(name.trim()),
  };
}

export function organisationAfterTypedName(
  form: { isOrganisation: boolean; organisationTouched: boolean },
  name: string,
): boolean {
  return form.organisationTouched ? form.isOrganisation : relationNameSuggestsOrganisation(name);
}

export function orderPayerPayload(form: OrderPayerForm) {
  const text = (value: string) => value.trim() || null;
  const relationId = form.relationId || null;
  const patientPid = relationId ? null : text(form.patientPid);
  const hasPayer = Boolean(relationId || patientPid || text(form.name));
  return {
    payer_patient_relation_id: relationId,
    payer_patient_pid: patientPid,
    payer_role: hasPayer ? form.role || null : null,
    payer_contact_name: text(form.name),
    payer_contact_relationship: text(form.relationship),
    payer_contact_email: text(form.email),
    payer_contact_phone: text(form.phone),
    payer_address_supplement: text(form.addressSupplement),
    payer_address_street: text(form.street),
    payer_address_zip: text(form.zip),
    payer_address_city: text(form.city),
    payer_address_country: text(form.country),
    payer_notes: text(form.notes),
    payer_contact_is_organisation: text(form.name) ? form.isOrganisation : null,
  };
}

export function isPlausiblePayerEmail(value: string) {
  return !value.trim() || isValidEmailAddress(value);
}
