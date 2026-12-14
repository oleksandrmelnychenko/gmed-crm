import { cachedLanguageDisplayNames } from "@/lib/intl-cache";

import type {
  IdentificationPatch,
  LeadRequest,
  LeadRequestDocument,
  RefusedIdentityReason,
  LeadRequestIdentification,
  LeadRequestPayer,
  LeadRequestPayerInput,
  LeadRequestPersonalData,
  LeadRequestRepresentative,
  PayerSelfTemplate,
  PayerType,
  PersonalDataPatch,
} from "./lead-request-api";
import { BILLING_SUBMIT_FIELDS, type BillingSubmitField } from "./lead-request-billing-model";
import {
  RECIPIENT_SUBMIT_FIELDS,
  type PayerChoice,
  type RecipientDraft,
  type RecipientSubmitField,
} from "./lead-request-recipient-model";
import { REPRESENTATION_SUBMIT_FIELDS, type RepresentationSubmitField } from "./lead-request-representation-model";
import { followUpBeforeSubmit, followUpMissingAll } from "./lead-request-follow-up-model";
import { actsAsGuardian, staffForChild } from "./lead-request-access";
import { offeredPreferredLanguage } from "@/pages/leads/model/lead-wizard.model";

export type PersonalDraft = {
  first_name: string;
  middle_name: string;
  last_name: string;
  date_of_birth: string;
  legal_sex: string;
  citizenships: string[];
  address_supplement: string;
  street_address: string;
  zip_code: string;
  city: string;
  country: string;
  phone: string;
  primary_language: string;
  has_insurance: string;
  insurance_type: string;
  insurance_provider: string;
  insurance_number: string;
  insurance_covers_germany: string;
};

export type PersonalField = keyof PersonalDraft;

export const PERSONAL_FIELDS: PersonalField[] = [
  "first_name",
  "middle_name",
  "last_name",
  "date_of_birth",
  "legal_sex",
  "citizenships",
  "address_supplement",
  "street_address",
  "zip_code",
  "city",
  "country",
  "phone",
  "primary_language",
  "has_insurance",
  "insurance_type",
  "insurance_provider",
  "insurance_number",
  "insurance_covers_germany",
];

const PERSONAL_FIELD_SET: ReadonlySet<string> = new Set(PERSONAL_FIELDS);
const WHITESPACE_RE = /\s+/g;
const GERMAN_ZIP_RE = /^\d{5}$/;

export function draftFromPersonalData(data: LeadRequestPersonalData): PersonalDraft {
  return {
    first_name: data.first_name ?? "",
    middle_name: data.middle_name ?? "",
    last_name: data.last_name ?? "",
    date_of_birth: data.date_of_birth ?? "",
    legal_sex: data.legal_sex ?? "",
    citizenships: [...(data.citizenships ?? [])],
    address_supplement: data.address_supplement ?? "",
    street_address: data.street_address ?? "",
    zip_code: data.zip_code ?? "",
    city: data.city ?? "",
    country: data.country ?? "",
    phone: data.phone ?? "",
    primary_language: offeredPreferredLanguage(data.primary_language),
    has_insurance: data.has_insurance == null ? "" : data.has_insurance ? "yes" : "no",
    insurance_type: data.insurance_type ?? "",
    insurance_provider: data.insurance_provider ?? "",
    insurance_number: data.insurance_number ?? "",
    insurance_covers_germany: data.insurance_covers_germany ?? "",
  };
}

export function withInsuranceAnswer(draft: PersonalDraft, answer: string): PersonalDraft {
  if (answer === "no") {
    return {
      ...draft,
      has_insurance: "no",
      insurance_type: "self_pay",
      insurance_provider: "",
      insurance_number: "",
      insurance_covers_germany: "",
    };
  }
  return {
    ...draft,
    has_insurance: answer,
    insurance_type: draft.insurance_type === "self_pay" ? "" : draft.insurance_type,
  };
}

function normalized(field: PersonalField, draft: PersonalDraft): string {
  const value = draft[field];
  return Array.isArray(value) ? value.join(",") : value.trim().replace(WHITESPACE_RE, " ");
}

export type RejectedValue = { field: PersonalField; value: string };
export type RejectedPersonal = Partial<Record<PersonalField, string>>;

export function personalDataPatch(
  saved: PersonalDraft,
  draft: PersonalDraft,
  rejected: RejectedPersonal | RejectedValue | null = null,
): PersonalDataPatch {
  const patch: PersonalDataPatch = {};
  for (const field of PERSONAL_FIELDS) {
    const next = normalized(field, draft);
    if (next === normalized(field, saved)) continue;
    if ((field === "first_name" || field === "last_name" || (field === "date_of_birth" && saved.date_of_birth)) && !next) continue;
    if (rejected && ("field" in rejected ? rejected.field === field && rejected.value === next : rejected[field] === next)) continue;
    patch[field] = field === "citizenships" ? [...draft.citizenships] : next;
  }
  return patch;
}

export function rejectedValue(field: string, draft: PersonalDraft): RejectedValue | null {
  if (!PERSONAL_FIELD_SET.has(field)) return null;
  return { field: field as PersonalField, value: normalized(field as PersonalField, draft) };
}

export function insuranceDetailsMissing(data: {
  has_insurance: string | boolean | null | undefined;
  insurance_type?: string | null;
  insurance_provider?: string | null;
  insurance_number?: string | null;
}): ("insurance_type" | "insurance_provider" | "insurance_number")[] {
  if (data.has_insurance !== true && data.has_insurance !== "yes") return [];
  const type = (data.insurance_type ?? "").trim();
  const missing: ("insurance_type" | "insurance_provider" | "insurance_number")[] = [];
  if (!type) missing.push("insurance_type");
  if (type === "self_pay") return missing;
  if (!(data.insurance_provider ?? "").trim()) missing.push("insurance_provider");
  if (!(data.insurance_number ?? "").trim()) missing.push("insurance_number");
  return missing;
}

export function germanZipRefused(draft: Pick<PersonalDraft, "country" | "zip_code">): boolean {
  const zip = draft.zip_code.trim();
  return draft.country === "DE" && zip !== "" && !GERMAN_ZIP_RE.test(zip);
}

export const PAYER_BORN_AFTER_PATIENT = "payer_born_after_patient";

export function payerBornAfterPatient(
  payer: { payer_kind?: string | null; relationship_kind?: string | null; date_of_birth?: string | null },
  patientBirthDate: string | null | undefined,
): boolean {
  if (payer.payer_kind !== "third_party") return false;
  if (payer.relationship_kind !== "parent" && payer.relationship_kind !== "grandparent") return false;
  return Boolean(payer.date_of_birth && patientBirthDate && payer.date_of_birth >= patientBirthDate);
}

export const PAYER_TYPES = ["person", "company", "organisation", "insurance"] as const satisfies readonly PayerType[];

export type OrganisationPayerType = Exclude<PayerType, "person">;

export const RELATIONSHIP_KINDS = [
  "spouse",
  "parent",
  "child",
  "sibling",
  "grandparent",
  "relative",
  "employer",
  "friend",
  "business_partner",
  "other",
] as const;

export type RelationshipKind = (typeof RELATIONSHIP_KINDS)[number];

export type PayerAnswer = "" | "self" | "guardian" | "third_party";

export type PayerDraft = {
  payer_kind: string;
  guardian_pays: boolean;
  representative_id?: string;
  payer_type: string;
  organisation_name: string;
  organisation_legal_form: string;
  organisation_register_number: string;
  organisation_contact_name: string;
  first_name: string;
  last_name: string;
  date_of_birth: string;
  citizenships: string[];
  relationship_kind: string;
  relationship: string;
  address_supplement: string;
  street: string;
  zip: string;
  city: string;
  country: string;
  phone: string;
  email: string;
  messenger: string;
  contact_consent: boolean;
  acts_on_own_account: string;
  beneficial_owner: string;
};

export type PayerField =
  | "payer_kind"
  | "payer_type"
  | "payer_organisation_name"
  | "payer_legal_form"
  | "payer_register_number"
  | "payer_contact_name"
  | "payer_email_or_phone"
  | "payer_first_name"
  | "payer_last_name"
  | "payer_date_of_birth"
  | "payer_citizenships"
  | "payer_relationship_kind"
  | "payer_relationship"
  | "payer_payment_reason"
  | "payer_address_supplement"
  | "payer_street"
  | "payer_zip"
  | "payer_city"
  | "payer_country"
  | "payer_phone"
  | "payer_email"
  | "payer_messenger"
  | "payer_contact_consent"
  | "payer_cost_estimate_consent"
  | "payer_own_account"
  | "payer_beneficial_owner";

export const PAYER_FIELDS: PayerField[] = [
  "payer_kind",
  "payer_type",
  "payer_organisation_name",
  "payer_legal_form",
  "payer_register_number",
  "payer_contact_name",
  "payer_email_or_phone",
  "payer_first_name",
  "payer_last_name",
  "payer_date_of_birth",
  "payer_citizenships",
  "payer_relationship_kind",
  "payer_relationship",
  "payer_payment_reason",
  "payer_address_supplement",
  "payer_street",
  "payer_zip",
  "payer_city",
  "payer_country",
  "payer_phone",
  "payer_email",
  "payer_messenger",
  "payer_contact_consent",
  "payer_cost_estimate_consent",
  "payer_own_account",
  "payer_beneficial_owner",
];

export function payerFieldOfDraft(field: string): PayerField {
  switch (field) {
    case "payer_kind":
    case "guardian_pays":
    case "representative_id":
      return "payer_kind";
    case "organisation_name":
      return "payer_organisation_name";
    case "organisation_legal_form":
      return "payer_legal_form";
    case "organisation_register_number":
      return "payer_register_number";
    case "organisation_contact_name":
      return "payer_contact_name";
    case "acts_on_own_account":
      return "payer_own_account";
    case "beneficial_owner":
      return "payer_beneficial_owner";
    default:
      return (field.startsWith("payer_") ? field : `payer_${field}`) as PayerField;
  }
}

export function answerFromBoolean(value: boolean | null | undefined): string {
  return value == null ? "" : value ? "yes" : "no";
}

function booleanFromAnswer(answer: string): boolean | null {
  return answer === "yes" ? true : answer === "no" ? false : null;
}

function oneLine(value: string | null | undefined): string {
  return (value ?? "").trim().replace(WHITESPACE_RE, " ");
}

export function knowsPayerType(request: Pick<LeadRequest, "payer" | "payer_self_template">): boolean {
  return request.payer ? request.payer.payer_type !== undefined : request.payer_self_template !== undefined;
}

export function knowsOrganisationMask(request: Pick<LeadRequest, "payer" | "follow_up">): boolean {
  if (request.payer) return request.payer.organisation_legal_form !== undefined;
  return request.follow_up !== undefined;
}

export function organisationPayerType(type: string | null | undefined): OrganisationPayerType | null {
  return type === "company" || type === "organisation" || type === "insurance" ? type : null;
}

export function payerTypeOf(payer: { payer_type?: string | null }): PayerType {
  return organisationPayerType(payer.payer_type) ?? "person";
}

export function payerAnswer(
  payer: LeadRequestPayer | null | undefined,
  template: PayerSelfTemplate | null | undefined = null,
): PayerAnswer {
  if (!payer) return "";
  if (payer.payer_kind === "representative") {
    if (!template) return "guardian";
    const sameId = Boolean(template.representative_id) && template.representative_id === payer.payer_representative_id;
    const sameName = oneLine(payer.first_name) === oneLine(template.first_name)
      && oneLine(payer.last_name) === oneLine(template.last_name);
    return sameId || (!template.representative_id && sameName) ? "guardian" : "third_party";
  }
  if (payer.payer_kind !== "third_party") return "self";
  const parent =
    Boolean(template) &&
    payerTypeOf(payer) === "person" &&
    payer.relationship_kind === "parent" &&
    oneLine(payer.first_name) === oneLine(template?.first_name) &&
    oneLine(payer.last_name) === oneLine(template?.last_name);
  return parent ? "guardian" : "third_party";
}

export function payerSelfOffered(request: Pick<LeadRequest, "minor" | "payer">): boolean {
  return !request.minor || payerAnswer(request.payer) === "self";
}

export function payerContactRequired(
  draft: Pick<PayerDraft, "guardian_pays">,
  request: Pick<LeadRequest, "progress"> & Partial<Pick<LeadRequest, "payer">>,
  field: "payer_email" | "payer_phone" | "payer_country" | "payer_city",
): boolean {
  if (request.progress.missing_for_submit.includes(field)) return true;
  if (field === "payer_phone" || field === "payer_city") return false;
  return !draft.guardian_pays && request.payer?.payer_kind !== "representative";
}

export function costEstimateConsentAsked(request: Pick<LeadRequest, "payer" | "progress">, parentPays: boolean): boolean {
  const payer = request.payer;
  if (payer?.payer_kind !== "third_party") return false;
  if (request.progress.missing_for_submit.includes("payer_cost_estimate_consent")) return true;
  return payer.cost_estimate_consent_at !== undefined && !parentPays;
}

export function draftAnswer(draft: Pick<PayerDraft, "payer_kind" | "guardian_pays">): PayerAnswer {
  if (draft.payer_kind === "third_party") return draft.guardian_pays ? "guardian" : "third_party";
  return draft.payer_kind === "self" ? "self" : "";
}

export function draftFromPayer(
  payer: LeadRequestPayer | null | undefined,
  template: PayerSelfTemplate | null | undefined = null,
): PayerDraft {
  const guardianPays = payerAnswer(payer, template) === "guardian";
  return {
    payer_kind: payer?.payer_kind === "representative" ? "third_party" : payer?.payer_kind ?? "",
    guardian_pays: guardianPays,
    representative_id: guardianPays
      ? payer?.payer_representative_id ?? template?.representative_id ?? ""
      : payer?.payer_kind === "representative" ? payer.payer_representative_id ?? "" : "",
    payer_type: payer?.payer_type ?? "",
    organisation_name: payer?.organisation_name ?? "",
    organisation_legal_form: payer?.organisation_legal_form ?? "",
    organisation_register_number: payer?.organisation_register_number ?? "",
    organisation_contact_name: payer?.organisation_contact_name ?? "",
    first_name: payer?.first_name ?? "",
    last_name: payer?.last_name ?? "",
    date_of_birth: payer?.date_of_birth ?? "",
    citizenships: [...(payer?.citizenships ?? [])],
    relationship_kind: payer?.relationship_kind ?? "",
    relationship: payer?.relationship ?? "",
    address_supplement: payer?.address_supplement ?? "",
    street: payer?.street ?? "",
    zip: payer?.zip ?? "",
    city: payer?.city ?? "",
    country: payer?.country ?? "",
    phone: payer?.phone ?? "",
    email: payer?.email ?? "",
    messenger: payer?.messenger ?? "",
    contact_consent: Boolean(payer?.contact_consent_at),
    acts_on_own_account: answerFromBoolean(payer?.acts_on_own_account),
    beneficial_owner: payer?.beneficial_owner ?? "",
  };
}

function withoutPayerParty(draft: PayerDraft): PayerDraft {
  return {
    ...draft,
    guardian_pays: false,
    representative_id: "",
    payer_type: "",
    organisation_name: "",
    organisation_legal_form: "",
    organisation_register_number: "",
    organisation_contact_name: "",
    first_name: "",
    last_name: "",
    date_of_birth: "",
    citizenships: [],
    relationship_kind: "",
    relationship: "",
    address_supplement: "",
    street: "",
    zip: "",
    city: "",
    country: "",
    phone: "",
    email: "",
    messenger: "",
  };
}

export function withPayerAnswer(
  draft: PayerDraft,
  answer: string,
  template: PayerSelfTemplate | null | undefined = null,
): PayerDraft {
  if (answer === draftAnswer(draft)) return draft;
  const next: PayerDraft = { ...draft, contact_consent: false };
  if (answer === "guardian" && template) {
    if (draft.guardian_pays) return { ...next, payer_kind: "third_party" };
    return {
      ...withoutPayerParty(next),
      payer_kind: "third_party",
      guardian_pays: true,
      representative_id: template.representative_id ?? "",
      payer_type: "person",
      first_name: template.first_name ?? "",
      last_name: template.last_name ?? "",
      date_of_birth: template.date_of_birth ?? "",
      citizenships: [...(template.citizenships ?? [])],
      relationship_kind: "parent",
      address_supplement: template.address_supplement ?? "",
      street: template.street ?? "",
      zip: template.zip ?? "",
      city: template.city ?? "",
      country: template.country ?? "",
      phone: template.phone ?? "",
      email: template.email ?? "",
    };
  }
  if (answer === "third_party" || answer === "guardian") {
    return draft.guardian_pays
      ? { ...withoutPayerParty(next), payer_kind: "third_party" }
      : { ...next, payer_kind: "third_party" };
  }
  return { ...next, payer_kind: answer === "self" ? "self" : "" };
}

export function withPayerType(draft: PayerDraft, type: string): PayerDraft {
  if (type === payerTypeOf(draft)) return draft;
  const next: PayerDraft = { ...draft, payer_type: type, contact_consent: false };
  if (organisationPayerType(type)) {
    return { ...next, first_name: "", last_name: "", date_of_birth: "", citizenships: [] };
  }
  return {
    ...next,
    organisation_name: "",
    organisation_legal_form: "",
    organisation_register_number: "",
    organisation_contact_name: "",
  };
}

export function withRelationshipKind(draft: PayerDraft, kind: string): PayerDraft {
  return { ...draft, relationship_kind: kind, relationship: kind === "other" ? draft.relationship : "" };
}

export function unansweredPayerDraft(payer: LeadRequestPayer | null | undefined): PayerDraft {
  return { ...withoutPayerParty(draftFromPayer(payer)), payer_kind: "", contact_consent: false };
}

export type RecipientPayerExtras = {
  date_of_birth: string;
  citizenships: string[];
  messenger: string;
  register_number: string;
  contact_consent: boolean;
};

export type RecipientPayerMemo = { name: string; organisation: boolean; extras: RecipientPayerExtras; consentAskedAgain: boolean };

function editDistance(left: string, right: string): number {
  let row = Array.from({ length: right.length + 1 }, (_, index) => index);
  for (let i = 1; i <= left.length; i += 1) {
    const next = [i];
    for (let j = 1; j <= right.length; j += 1) {
      next[j] = Math.min(row[j] + 1, next[j - 1] + 1, row[j - 1] + (left[i - 1] === right[j - 1] ? 0 : 1));
    }
    row = next;
  }
  return row[right.length];
}

export function nameCorrected(anchor: string, current: string): boolean {
  const left = anchor.trim().replace(/\s+/g, " ").toLocaleLowerCase();
  const right = current.trim().replace(/\s+/g, " ").toLocaleLowerCase();
  if (!left || !right) return false;
  if (left === right) return true;
  const allowed = Math.min(3, Math.max(1, Math.floor(Math.max(left.length, right.length) / 5)));
  return editDistance(left, right) <= allowed;
}

export function recipientPayerExtras(payer: LeadRequestPayer | null | undefined): RecipientPayerExtras {
  const third = payer?.payer_kind === "third_party" ? payer : null;
  return {
    date_of_birth: third?.date_of_birth ?? "",
    citizenships: [...(third?.citizenships ?? [])],
    messenger: third?.messenger ?? "",
    register_number: third?.organisation_register_number ?? "",
    contact_consent: Boolean(third?.contact_consent_at),
  };
}

export function payerDraftFromRecipient(
  base: PayerDraft,
  recipient: RecipientDraft,
  extras: RecipientPayerExtras,
): PayerDraft {
  const organisation = recipient.type === "organisation";
  return {
    ...base,
    payer_kind: "third_party",
    guardian_pays: false,
    representative_id: "",
    payer_type: organisation ? organisationPayerType(base.payer_type) ?? "organisation" : "person",
    organisation_name: organisation ? recipient.organisation_name : "",
    organisation_legal_form: organisation ? recipient.legal_form : "",
    organisation_register_number: organisation ? extras.register_number : "",
    organisation_contact_name: organisation ? recipient.contact_name : "",
    first_name: organisation ? "" : recipient.first_name,
    last_name: organisation ? "" : recipient.last_name,
    date_of_birth: organisation ? "" : extras.date_of_birth,
    citizenships: organisation ? [] : [...extras.citizenships],
    relationship_kind: organisation ? "" : recipient.relationship_kind,
    relationship: organisation ? "" : recipient.relationship,
    address_supplement: recipient.address_supplement,
    street: recipient.street,
    zip: recipient.zip,
    city: recipient.city,
    country: recipient.country,
    phone: recipient.phone,
    email: recipient.email,
    messenger: extras.messenger,
    contact_consent: extras.contact_consent,
  };
}

export type OtherParentPayer = Pick<
  LeadRequestRepresentative,
  "id" | "first_name" | "last_name" | "date_of_birth" | "citizenships" | "address_supplement" | "street" | "zip" | "city" | "country" | "phone" | "email"
>;

export function otherParentOf(
  request: Pick<LeadRequest, "access_kind" | "minor" | "representation">,
  besides?: string | null,
): LeadRequestRepresentative | null {
  if (!actsAsGuardian(request) || !request.minor) return null;
  const parents = request.representation?.representatives.filter((person) => person.slot === "rep1" || person.slot === "rep2") ?? [];
  const named = parents.find((person) => person.mine)
    ?? (staffForChild(request) && besides ? parents.find((person) => person.id === besides) : undefined);
  if (!named) return null;
  return parents.find((person) => person.id !== named.id) ?? null;
}

export function payerChoiceOf(
  draft: Pick<PayerDraft, "payer_kind" | "guardian_pays" | "payer_type"> & Pick<Partial<PayerDraft>, "representative_id">,
): PayerChoice | "" {
  if (draft.payer_kind === "self") return "self";
  if (draft.payer_kind !== "third_party") return "";
  if (draft.guardian_pays) return "guardian";
  if (draft.representative_id && payerTypeOf(draft) === "person") return "other_parent";
  return organisationPayerType(draft.payer_type) ? "organisation" : "person";
}

export function withPayerChoice(
  draft: PayerDraft,
  choice: string,
  template: PayerSelfTemplate | null | undefined = null,
  otherParent: OtherParentPayer | null = null,
): PayerDraft {
  if (choice === payerChoiceOf(draft)) return draft;
  if (choice === "other_parent" && otherParent) {
    return {
      ...withoutPayerParty({ ...draft, contact_consent: false }),
      payer_kind: "third_party",
      representative_id: otherParent.id,
      payer_type: "person",
      first_name: otherParent.first_name ?? "",
      last_name: otherParent.last_name ?? "",
      date_of_birth: otherParent.date_of_birth ?? "",
      citizenships: [...(otherParent.citizenships ?? [])],
      relationship_kind: "parent",
      address_supplement: otherParent.address_supplement ?? "",
      street: otherParent.street ?? "",
      zip: otherParent.zip ?? "",
      city: otherParent.city ?? "",
      country: otherParent.country ?? "",
      phone: otherParent.phone ?? "",
      email: otherParent.email ?? "",
    };
  }
  if (choice === "self" || choice === "guardian" || choice === "") {
    return withPayerAnswer(draft, choice === "guardian" ? "guardian" : choice, template);
  }
  const third = withPayerAnswer(draft, "third_party", template);
  const other = { ...third, representative_id: "" };
  if (choice === "organisation") return organisationPayerType(other.payer_type) ? other : withPayerType(other, "organisation");
  return withPayerType(other, "person");
}

export function payerInput(draft: PayerDraft, typed = true, withConsent = true): LeadRequestPayerInput | null {
  if (draft.payer_kind !== "self" && draft.payer_kind !== "third_party") return null;
  const representativeId = draft.payer_kind === "third_party" && typed
    && (draft.guardian_pays || payerTypeOf(draft) === "person")
    ? draft.representative_id ?? ""
    : "";
  const input: LeadRequestPayerInput = representativeId
    ? { payer_kind: "representative", payer_representative_id: representativeId }
    : { payer_kind: draft.payer_kind };
  if (draft.payer_kind === "third_party" && !representativeId) {
    const type = typed ? payerTypeOf(draft) : "person";
    const put = (
      field:
        | "organisation_name"
        | "organisation_legal_form"
        | "organisation_register_number"
        | "organisation_contact_name"
        | "first_name"
        | "last_name"
        | "date_of_birth"
        | "relationship"
        | "address_supplement"
        | "street"
        | "zip"
        | "city"
        | "country"
        | "phone"
        | "email",
    ) => {
      const value = oneLine(draft[field]);
      if (value) input[field] = value;
    };
    if (typed) input.payer_type = type;
    if (type === "person") {
      put("first_name");
      put("last_name");
      put("date_of_birth");
    } else {
      put("organisation_name");
      if (typed) {
        put("organisation_legal_form");
        put("organisation_register_number");
        put("organisation_contact_name");
      }
    }
    if (typed && draft.relationship_kind) input.relationship_kind = draft.relationship_kind;
    if (!typed || !draft.relationship_kind || draft.relationship_kind === "other") put("relationship");
    put("address_supplement");
    put("street");
    put("zip");
    put("city");
    put("country");
    put("phone");
    put("email");
    if (typed) input.messenger = oneLine(draft.messenger);
    if (type === "person" && draft.citizenships.length > 0) input.citizenships = [...draft.citizenships];
    if (typed && withConsent) input.contact_consent = draft.contact_consent;
  }
  if (draft.acts_on_own_account === "yes") {
    input.acts_on_own_account = true;
  } else if (draft.acts_on_own_account === "no") {
    input.acts_on_own_account = false;
    input.beneficial_owner = draft.beneficial_owner.trim();
  }
  return input;
}

export function thirdPartyPayerNamed(draft: PayerDraft, typed = true): boolean {
  if (draft.payer_kind !== "third_party") return false;
  if (draft.guardian_pays) return true;
  const type = typed ? payerTypeOf(draft) : "person";
  return type === "person"
    ? Boolean(oneLine(draft.first_name) || oneLine(draft.last_name))
    : Boolean(oneLine(draft.organisation_name));
}

export function payerIdentityKey(draft: PayerDraft): string {
  return JSON.stringify([draft.payer_kind, payerTypeOf(draft) === "person" ? "person" : "organisation", oneLine(draft.organisation_name), oneLine(draft.first_name), oneLine(draft.last_name), draft.date_of_birth]);
}

export function withPayerField<K extends keyof PayerDraft>(draft: PayerDraft, field: K, value: PayerDraft[K]): PayerDraft {
  const next = { ...draft, [field]: value };
  if (payerIdentityKey(next) === payerIdentityKey(draft)) return next;
  return { ...next, contact_consent: false, ...(next.guardian_pays ? {} : { representative_id: "" }) };
}

export function payerAnswerSavable(saved: PayerDraft, draft: PayerDraft, typed = true): boolean {
  if (draft.payer_kind !== "third_party" || !saved.payer_kind || payerIdentityKey(saved) === payerIdentityKey(draft)) return true;
  if (saved.payer_kind === "third_party" && !thirdPartyPayerNamed(saved, typed)) return true;
  if (draft.guardian_pays) return Boolean(oneLine(draft.first_name) && oneLine(draft.last_name));
  if (draft.representative_id) return true;
  const named = (typed ? payerTypeOf(draft) : "person") === "person"
    ? Boolean(oneLine(draft.first_name) && oneLine(draft.last_name)) : Boolean(oneLine(draft.organisation_name));
  return named && Boolean(draft.country && (payerTypeOf(draft) !== "person" || oneLine(draft.city)));
}

export const LEGAL_QUESTIONS = ["pep_self", "pep_related", "sanctions_links"] as const;
const LEGAL_QUESTION_SET: ReadonlySet<string> = new Set(LEGAL_QUESTIONS);

export type LegalQuestion = (typeof LEGAL_QUESTIONS)[number];

export type IdentificationDraft = {
  salutation: string;
  former_names: string;
  birth_place: string;
  birth_country: string;
  habitual_residence_country: string;
  contact_channels: string[];
  id_document_type: string;
  id_document_number: string;
  id_issuing_authority: string;
  id_issuing_country: string;
  id_issued_on: string;
  id_valid_until: string;
  pep_self: string;
  pep_related: string;
  sanctions_links: string;
  payment_background: string;
  relationship_since: string;
  residence_since: string;
  other_residences: string;
  former_citizenships: string[];
  stay_reason: string;
  stay_reason_details: string;
  pep_office: string;
  pep_country: string;
  pep_period: string;
  pep_relationship: string;
  pep_wealth_origin: string;
  sanctions_link_name: string;
  sanctions_link_kind: string;
  sanctions_link_since_extent: string;
  request_reason: string;
};

export type IdentificationField = keyof IdentificationDraft;

export type IdentificationTextField = Exclude<IdentificationField, "contact_channels" | "former_citizenships">;

export const IDENTIFICATION_FIELDS: IdentificationField[] = [
  "salutation",
  "former_names",
  "birth_place",
  "birth_country",
  "habitual_residence_country",
  "contact_channels",
  "id_document_type",
  "id_document_number",
  "id_issuing_authority",
  "id_issuing_country",
  "id_issued_on",
  "id_valid_until",
  "pep_self",
  "pep_related",
  "sanctions_links",
  "payment_background",
  "relationship_since",
  "residence_since",
  "other_residences",
  "former_citizenships",
  "stay_reason",
  "stay_reason_details",
  "pep_office",
  "pep_country",
  "pep_period",
  "pep_relationship",
  "pep_wealth_origin",
  "sanctions_link_name",
  "sanctions_link_kind",
  "sanctions_link_since_extent",
  "request_reason",
];
const IDENTIFICATION_FIELD_SET: ReadonlySet<string> = new Set(IDENTIFICATION_FIELDS);

export const CONTACT_CHANNELS = ["email", "phone", "messenger"] as const;

export type ContactChannel = (typeof CONTACT_CHANNELS)[number];

export const STAY_REASONS = ["citizenship_or_birth", "work", "study", "family", "other"] as const;

export const SANCTIONS_LINK_KINDS = ["family", "business", "ownership", "other"] as const;

const MULTILINE_FIELDS: ReadonlySet<IdentificationField> = new Set([
  "payment_background",
  "other_residences",
  "stay_reason_details",
  "pep_office",
  "pep_relationship",
  "pep_wealth_origin",
  "sanctions_link_since_extent",
  "request_reason",
]);

function contactChannels(values: readonly string[]): string[] {
  return CONTACT_CHANNELS.filter((channel) => values.includes(channel));
}

function countryCodes(values: readonly string[]): string[] {
  return Array.from(new Set(values.map((value) => value.trim().toUpperCase()).filter(Boolean)));
}

export function draftFromIdentification(data: LeadRequestIdentification | null | undefined): IdentificationDraft {
  return {
    salutation: data?.salutation ?? "",
    former_names: data?.former_names ?? "",
    birth_place: data?.birth_place ?? "",
    birth_country: data?.birth_country ?? "",
    habitual_residence_country: data?.habitual_residence_country ?? "",
    contact_channels: contactChannels(data?.contact_channels ?? []),
    id_document_type: data?.id_document_type ?? "",
    id_document_number: data?.id_document_number ?? "",
    id_issuing_authority: data?.id_issuing_authority ?? "",
    id_issuing_country: data?.id_issuing_country ?? "",
    id_issued_on: data?.id_issued_on ?? "",
    id_valid_until: data?.id_valid_until ?? "",
    pep_self: answerFromBoolean(data?.pep_self),
    pep_related: answerFromBoolean(data?.pep_related),
    sanctions_links: answerFromBoolean(data?.sanctions_links),
    payment_background: data?.payment_background ?? "",
    relationship_since: data?.relationship_since ?? "",
    residence_since: data?.residence_since ?? "",
    other_residences: data?.other_residences ?? "",
    former_citizenships: countryCodes(data?.former_citizenships ?? []),
    stay_reason: data?.stay_reason ?? "",
    stay_reason_details: data?.stay_reason_details ?? "",
    pep_office: data?.pep_office ?? "",
    pep_country: data?.pep_country ?? "",
    pep_period: data?.pep_period ?? "",
    pep_relationship: data?.pep_relationship ?? "",
    pep_wealth_origin: data?.pep_wealth_origin ?? "",
    sanctions_link_name: data?.sanctions_link_name ?? "",
    sanctions_link_kind: data?.sanctions_link_kind ?? "",
    sanctions_link_since_extent: data?.sanctions_link_since_extent ?? "",
    request_reason: data?.request_reason ?? "",
  };
}

export function withLegalAnswer(draft: IdentificationDraft, question: LegalQuestion, answer: string): IdentificationDraft {
  return { ...draft, [question]: answer };
}

export function withContactChannel(draft: IdentificationDraft, channel: ContactChannel, chosen: boolean): IdentificationDraft {
  const rest = draft.contact_channels.filter((item) => item !== channel);
  return { ...draft, contact_channels: contactChannels(chosen ? [...rest, channel] : rest) };
}

export function withIdentificationField<Field extends IdentificationField>(
  draft: IdentificationDraft,
  field: Field,
  value: IdentificationDraft[Field],
): IdentificationDraft {
  const next = { ...draft, [field]: value };
  if (field === "stay_reason" && next.stay_reason !== "other") next.stay_reason_details = "";
  return next;
}

export function identificationValue(field: IdentificationField, draft: IdentificationDraft): string {
  if (field === "contact_channels") return contactChannels(draft.contact_channels).join(",");
  if (field === "former_citizenships") return countryCodes(draft.former_citizenships).join(",");
  const value = draft[field].trim();
  return MULTILINE_FIELDS.has(field) ? value : value.replace(/\s+/g, " ");
}

export type RejectedIdentification = Partial<Record<IdentificationField, string>>;

export function identificationPatch(
  saved: IdentificationDraft,
  draft: IdentificationDraft,
  rejected: RejectedIdentification = {},
): IdentificationPatch {
  const patch: IdentificationPatch = {};
  for (const field of IDENTIFICATION_FIELDS) {
    const next = identificationValue(field, draft);
    if (next === identificationValue(field, saved)) continue;
    if (rejected[field] === next) continue;
    if (field === "contact_channels") patch[field] = contactChannels(draft.contact_channels);
    else if (field === "former_citizenships") patch[field] = countryCodes(draft.former_citizenships);
    else if (LEGAL_QUESTION_SET.has(field)) patch[field] = booleanFromAnswer(next);
    else patch[field] = next;
  }
  return patch;
}

export function withRejectedIdentification(
  rejected: RejectedIdentification,
  field: string,
  draft: IdentificationDraft,
): RejectedIdentification | null {
  if (!IDENTIFICATION_FIELD_SET.has(field)) return null;
  const key = field as IdentificationField;
  return { ...rejected, [key]: identificationValue(key, draft) };
}

export function stillRejectedIdentification(
  rejected: RejectedIdentification,
  draft: IdentificationDraft,
): RejectedIdentification {
  const next: RejectedIdentification = {};
  for (const field of IDENTIFICATION_FIELDS) {
    if (rejected[field] !== undefined && rejected[field] === identificationValue(field, draft)) next[field] = rejected[field];
  }
  return next;
}

export type IdentificationSubmitField = IdentificationField | "id_document_upload";

export type SubmitField =
  | "name_latin"
  | PersonalField
  | PayerField
  | IdentificationSubmitField
  | RepresentationSubmitField
  | RecipientSubmitField
  | BillingSubmitField;

export const SUBMIT_FIELDS: SubmitField[] = [
  "name_latin",
  "salutation",
  "first_name",
  "last_name",
  "middle_name",
  "former_names",
  "date_of_birth",
  "birth_place",
  "birth_country",
  "legal_sex",
  "citizenships",
  "street_address",
  "zip_code",
  "city",
  "country",
  "habitual_residence_country",
  "phone",
  "primary_language",
  "contact_channels",
  ...REPRESENTATION_SUBMIT_FIELDS,
  "id_document_upload",
  "has_insurance",
  "insurance_type",
  "insurance_provider",
  "insurance_number",
  "insurance_covers_germany",
  ...RECIPIENT_SUBMIT_FIELDS,
  "payer_kind",
  "payer_type",
  "payer_organisation_name",
  "payer_legal_form",
  "payer_register_number",
  "payer_contact_name",
  "payer_first_name",
  "payer_last_name",
  "payer_citizenships",
  "payer_date_of_birth",
  "payer_relationship_kind",
  "payer_relationship",
  "payer_payment_reason",
  "payer_email_or_phone",
  "payer_email",
  "payer_phone",
  "payer_messenger",
  "payer_country",
  "payer_city",
  "payer_street",
  "payer_zip",
  "payer_contact_consent",
  "payer_cost_estimate_consent",
  "payer_own_account",
  "payer_beneficial_owner",
  ...BILLING_SUBMIT_FIELDS,
  "pep_self",
  "pep_related",
  "sanctions_links",
  "request_reason",
];

export function missingForSubmit(request: Pick<LeadRequest, "progress">): SubmitField[] {
  const missing = new Set(request.progress.missing_for_submit);
  return SUBMIT_FIELDS.filter((field) => missing.has(field));
}

export type SaveState = "idle" | "saving" | "saved" | "error";

export function combinedSaveState(states: readonly SaveState[]): SaveState {
  if (states.includes("saving")) return "saving";
  if (states.includes("error")) return "error";
  return states.includes("saved") ? "saved" : "idle";
}

export function consentGiven(request: Pick<LeadRequest, "consents">, purpose: string): boolean {
  return Boolean(request.consents[purpose]?.given_at);
}

export function isReusedIdentityDocument(
  document: Pick<LeadRequestDocument, "from_other_request" | "from_patient_record" | "from_earlier_request">,
): boolean {
  return Boolean(document.from_other_request || document.from_patient_record || document.from_earlier_request);
}

export function uploadLimitReached(
  request: Pick<LeadRequest, "documents_used" | "documents" | "identity_documents" | "representation" | "max_documents">,
): boolean {
  if (typeof request.max_documents !== "number") return false;
  const used = request.documents_used ?? (request.documents?.length ?? 0)
    + (request.identity_documents ?? []).filter((document) => !isReusedIdentityDocument(document)).length
    + (request.representation?.representatives ?? []).reduce(
      (count, person) =>
        count
        + (person.identity_documents ?? []).filter((document) => !isReusedIdentityDocument(document)).length
        + (person.authority_documents?.length ?? 0),
      0,
    );
  return used >= request.max_documents;
}

export function changedSinceSubmit(
  request: Pick<LeadRequest, "submitted_at" | "changed_since_submit" | "documents">,
): boolean {
  if (!request.submitted_at) return false;
  if (typeof request.changed_since_submit === "boolean") return request.changed_since_submit;
  const sentAt = Date.parse(request.submitted_at);
  return request.documents.some((document) => Date.parse(document.uploaded_at) > sentAt);
}

export function canSubmit(request: Pick<LeadRequest, "progress" | "consents"> & Partial<Pick<LeadRequest, "follow_up" | "submitted_at" | "identification">>, inquiryPurpose: string): boolean {
  return request.progress.missing_for_submit.length === 0 && consentGiven(request, inquiryPurpose)
    && (!followUpBeforeSubmit(request) || followUpMissingAll(request).length === 0);
}

export function consentText(request: Pick<LeadRequest, "consents">, purpose: string, lang: string): string {
  const texts = request.consents[purpose]?.texts ?? {};
  return texts[lang] ?? texts.de ?? "";
}

export const MAX_UPLOAD_BYTES = 25 * 1024 * 1024;

export const LEAD_UPLOAD_ACCEPT = "application/pdf,image/jpeg,image/png,.pdf,.jpg,.jpeg,.png";

export function formatFileSize(size: number | null | undefined, lang: string): string {
  if (!size || size <= 0) return "";
  const locale = cabinetLocale(lang);
  const cyrillic = locale === "ru-RU" || locale === "uk-UA";
  if (size >= 1024 * 1024) {
    return `${(size / (1024 * 1024)).toLocaleString(locale, { maximumFractionDigits: 1 })} ${cyrillic ? "МБ" : "MB"}`;
  }
  return `${Math.max(1, Math.round(size / 1024)).toLocaleString(locale)} ${cyrillic ? "КБ" : "KB"}`;
}

export function cabinetLocale(lang: string): string {
  switch (lang) {
    case "de":
      return "de-DE";
    case "en":
      return "en-GB";
    case "uk":
      return "uk-UA";
    default:
      return "ru-RU";
  }
}

export function languageName(code: string, lang: string): string {
  const display = cachedLanguageDisplayNames(cabinetLocale(lang).slice(0, 2));
  try {
    const name = display?.of(code) ?? code;
    return name.charAt(0).toLocaleUpperCase(cabinetLocale(lang)) + name.slice(1);
  } catch {
    return code;
  }
}

export type RefusedIdentityCopy = {
  id: string;
  file_name: string | null;
  uploaded_at: string | null;
  reason: RefusedIdentityReason;
};

export function identityDocumentsInStep(
  request: Pick<LeadRequest, "follow_up">,
  documents: readonly LeadRequestDocument[],
  representativeId: string | null = null,
): { current: LeadRequestDocument[]; refused: RefusedIdentityCopy[] } {
  const entries = (request.follow_up?.refused_identity_documents ?? []).filter(
    (entry) => (entry.representative_id ?? null) === representativeId,
  );
  const refusedIds = new Set(entries.map((entry) => entry.document_id));
  const current = documents.filter((document) => !refusedIds.has(document.id));
  if (current.length > 0) return { current, refused: [] };
  const byId = new Map(documents.map((document) => [document.id, document]));
  const refused = entries.map((entry) => {
    const uploaded = byId.get(entry.document_id);
    return {
      id: entry.document_id,
      file_name: uploaded?.file_name ?? entry.file_name,
      uploaded_at: uploaded?.uploaded_at ?? null,
      reason: entry.reason,
    };
  });
  return { current, refused };
}
