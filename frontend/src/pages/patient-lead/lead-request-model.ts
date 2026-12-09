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

/** The step-1 form as the patient types it (strings, citizenships as codes). */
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
  /** "yes", "no" or "" (not stated). */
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
    // A Ukrainian one counts as none (owner 2026-12-09, QA T9-15).
    primary_language: offeredPreferredLanguage(data.primary_language),
    has_insurance: data.has_insurance == null ? "" : data.has_insurance ? "yes" : "no",
    insurance_type: data.insurance_type ?? "",
    insurance_provider: data.insurance_provider ?? "",
    insurance_number: data.insurance_number ?? "",
    insurance_covers_germany: data.insurance_covers_germany ?? "",
  };
}

/**
 * The draft after the answer "is there an insurance?". "No" means self-payer,
 * as in the staff wizard: the details of an insurance go (the server does the
 * same). An insured person is never the self-payer type.
 */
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
  return Array.isArray(value) ? value.join(",") : value.trim().replace(/\s+/g, " ");
}

/** A value the server refused; it is not sent again until the patient changes it. */
export type RejectedValue = { field: PersonalField; value: string };
export type RejectedPersonal = Partial<Record<PersonalField, string>>;

/**
 * Only the fields that differ from the last saved state, so a concurrent edit
 * by staff to another field is not overwritten. Empty names are not sent
 * (both are required) and a refused value is not repeated.
 */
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
  if (!PERSONAL_FIELDS.includes(field as PersonalField)) return null;
  return { field: field as PersonalField, value: normalized(field as PersonalField, draft) };
}

/**
 * What an insured person still has to name (owner 2026-11-11, the server's
 * `insurance_details_missing` and the staff wizard's rule): with "yes" the type of insurance and,
 * unless it is self-payment, the company and the policy number. "No" or no answer asks nothing.
 */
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

/**
 * An address in Germany with a postal code that is not five digits (QA 2026-11-10, finding 10:
 * "ABCDE!!" was taken). Other countries keep their own formats; an empty code is "missing", not this.
 */
export function germanZipRefused(draft: Pick<PersonalDraft, "country" | "zip_code">): boolean {
  const zip = draft.zip_code.trim();
  return draft.country === "DE" && zip !== "" && !/^\d{5}$/.test(zip);
}

/** The cabinet's own refusal of a payer's date of birth; no code of the server. */
export const PAYER_BORN_AFTER_PATIENT = "payer_born_after_patient";

/**
 * A payer named as the patient's parent or grandparent who is not older than the patient
 * (QA 2026-11-10, finding 10: a "mother / father" born after the patient was taken).
 */
export function payerBornAfterPatient(
  payer: { payer_kind?: string | null; relationship_kind?: string | null; date_of_birth?: string | null },
  patientBirthDate: string | null | undefined,
): boolean {
  if (payer.payer_kind !== "third_party") return false;
  if (payer.relationship_kind !== "parent" && payer.relationship_kind !== "grandparent") return false;
  return Boolean(payer.date_of_birth && patientBirthDate && payer.date_of_birth >= patientBirthDate);
}

/** What a third-party payer can be, in the order of the form. */
export const PAYER_TYPES = ["person", "company", "organisation", "insurance"] as const satisfies readonly PayerType[];

/** A payer that is not a natural person. */
export type OrganisationPayerType = Exclude<PayerType, "person">;

/** How the payer is related to the patient, in the order of the form; `other` asks for a text. */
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

/**
 * The first answer of the block as the form offers it. A parent's login with
 * its own data on file gets the third answer "I pay (as a parent)", which is
 * stored as a third party: a person, the patient's parent.
 */
export type PayerAnswer = "" | "self" | "guardian" | "third_party";

/** The "who pays" block as the patient types it. */
export type PayerDraft = {
  /** "self", "third_party" or "" (not answered yet). */
  payer_kind: string;
  /** A parent's answer "I pay": the payer named below is the parent, not another person. */
  guardian_pays: boolean;
  /**
   * With `guardian_pays`: which parent of the minor pays (trusted contact id
   * of the template). The answer is then saved as that representative, the
   * contracting party — never as a third party (owner decision 2026-10-19).
   */
  representative_id?: string;
  /** "person", "company", "organisation" or "insurance"; "" counts as a person, as on the server. */
  payer_type: string;
  /** Name of the company, organisation or insurer. */
  organisation_name: string;
  /** The organisation mask: legal form, register number and contact person. */
  organisation_legal_form: string;
  organisation_register_number: string;
  organisation_contact_name: string;
  first_name: string;
  last_name: string;
  date_of_birth: string;
  citizenships: string[];
  /** One of `RELATIONSHIP_KINDS` or "" (not chosen yet). */
  relationship_kind: string;
  /** The relationship in words; asked with the kind "other". */
  relationship: string;
  address_supplement: string;
  street: string;
  zip: string;
  city: string;
  country: string;
  phone: string;
  email: string;
  /** WhatsApp / messenger number (optional). */
  messenger: string;
  /** The lead agrees that GMED contacts the payer and tells them the lead's name. */
  contact_consent: boolean;
  /** Own economic interest: "yes", "no" or "" (not answered yet). */
  acts_on_own_account: string;
  /** In whose interest the patient acts; asked with the answer "no". */
  beneficial_owner: string;
};

/** Keys of the payer block in `progress.missing_for_submit` and in field errors. */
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
  /** Step 3 (2026-10-11): why an organisation pays, stored as `payment_background`. */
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

/** The key of the payer block (its field id `lead-request-<key>`) a field of the draft is shown under. */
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

/** A stored yes/no answer as the value of its select: "yes", "no" or "". */
export function answerFromBoolean(value: boolean | null | undefined): string {
  return value == null ? "" : value ? "yes" : "no";
}

function booleanFromAnswer(answer: string): boolean | null {
  return answer === "yes" ? true : answer === "no" ? false : null;
}

/** A one-line text as it is sent and compared: trimmed, runs of spaces as one. */
function oneLine(value: string | null | undefined): string {
  return (value ?? "").trim().replace(/\s+/g, " ");
}

/**
 * Whether the server knows the payer type, the relationship list and the
 * consent to contact the payer. An answered question shows it by its keys;
 * before that, the template key does, which every such server sends. An older
 * server refuses keys it does not know, so the cabinet then asks as before.
 */
export function knowsPayerType(request: Pick<LeadRequest, "payer" | "payer_self_template">): boolean {
  return request.payer ? request.payer.payer_type !== undefined : request.payer_self_template !== undefined;
}

/**
 * Whether the server knows the organisation mask (legal form, register
 * number, contact person; trigger flow 2026-10-07): a stored payer carries
 * its keys; before that, the follow-up object shows a server of that kind.
 */
export function knowsOrganisationMask(request: Pick<LeadRequest, "payer" | "follow_up">): boolean {
  if (request.payer) return request.payer.organisation_legal_form !== undefined;
  return request.follow_up !== undefined;
}

/** The kind of organisation that pays; `null` for a natural person, also while the type is not stated. */
export function organisationPayerType(type: string | null | undefined): OrganisationPayerType | null {
  return type === "company" || type === "organisation" || type === "insurance" ? type : null;
}

/** The payer type of a third party: not stated counts as a person, as on the server. */
export function payerTypeOf(payer: { payer_type?: string | null }): PayerType {
  return organisationPayerType(payer.payer_type) ?? "person";
}

/**
 * Which first answer a stored payer is shown as. "I pay (as a parent)" is not
 * stored as such: it is a person, the patient's parent, with the name of the
 * parent's own data (`template`). Anybody else is "another person or
 * organisation", also the parent after the name was changed.
 */
export function payerAnswer(
  payer: LeadRequestPayer | null | undefined,
  template: PayerSelfTemplate | null | undefined = null,
): PayerAnswer {
  if (!payer) return "";
  if (payer.payer_kind === "representative") {
    // The parent named as payer: "I pay (as a parent)" when it is the parent
    // of the template (by id, else by name); without a template a parent pays.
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

/**
 * Whether "the patient pays" is offered: a child does not pay, so for a
 * minor only while it is the stored answer of an older request.
 */
export function payerSelfOffered(request: Pick<LeadRequest, "minor" | "payer">): boolean {
  return !request.minor || payerAnswer(request.payer) === "self";
}

/**
 * Whether a third party's contact field is required to send: the e-mail its
 * own link goes to and the country, not of the parent who pays (the own data
 * are known). Phone and city the payer states on its own link (owner
 * 2026-10-24); a server that lists a field as missing gets the mark in any case.
 */
export function payerContactRequired(
  draft: Pick<PayerDraft, "guardian_pays">,
  request: Pick<LeadRequest, "progress"> & Partial<Pick<LeadRequest, "payer">>,
  field: "payer_email" | "payer_phone" | "payer_country" | "payer_city",
): boolean {
  if (request.progress.missing_for_submit.includes(field)) return true;
  // A parent of the minor named as payer (also the other parent, seen from
  // this login) is the contracting party: the server never asks the contact
  // (owner decision 2026-10-19).
  if (field === "payer_phone" || field === "payer_city") return false;
  return !draft.guardian_pays && request.payer?.payer_kind !== "representative";
}

/**
 * Whether the consent that GMED sends the payer the cost estimate is asked
 * (contract phase 3b, 11.7). It is the lead's own word about the third party
 * the server has stored, given on its own (not with the answer): asked by a
 * server that knows it (the key is there, also as `null`), not about the
 * parent who pays (`parentPays`, the answer "I pay (as a parent)"). A server
 * that lists it as missing gets the box in any case, or the request could not
 * be sent.
 */
export function costEstimateConsentAsked(request: Pick<LeadRequest, "payer" | "progress">, parentPays: boolean): boolean {
  const payer = request.payer;
  if (payer?.payer_kind !== "third_party") return false;
  if (request.progress.missing_for_submit.includes("payer_cost_estimate_consent")) return true;
  return payer.cost_estimate_consent_at !== undefined && !parentPays;
}

/** The first answer as chosen in the form. */
export function draftAnswer(draft: Pick<PayerDraft, "payer_kind" | "guardian_pays">): PayerAnswer {
  if (draft.payer_kind === "third_party") return draft.guardian_pays ? "guardian" : "third_party";
  return draft.payer_kind === "self" ? "self" : "";
}

/** `template`: the own data of a parent's login, for the answer "I pay (as a parent)". */
export function draftFromPayer(
  payer: LeadRequestPayer | null | undefined,
  template: PayerSelfTemplate | null | undefined = null,
): PayerDraft {
  const guardianPays = payerAnswer(payer, template) === "guardian";
  return {
    // A paying parent is answered in the form like before ("I pay (as a
    // parent)", or the parent as the person who pays); the save names the
    // representative again.
    payer_kind: payer?.payer_kind === "representative" ? "third_party" : payer?.payer_kind ?? "",
    guardian_pays: guardianPays,
    // The other parent named as payer keeps the id too: re-saving the
    // unchanged answer names that representative again, never a third party.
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

/** Nobody named: what the block holds about a third party, empty. */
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

/**
 * The draft after the first answer. Another answer names another payer, so
 * the consent to contact the payer is asked again. "I pay (as a parent)"
 * fills the parent's own data in — name, birth date, contact and, where the
 * parent entered them as representative, citizenships and address — which
 * stay editable; "another person or organisation" does not keep them. What
 * was typed about another person stays while "I pay myself" hides it, as before.
 */
export function withPayerAnswer(
  draft: PayerDraft,
  answer: string,
  template: PayerSelfTemplate | null | undefined = null,
): PayerDraft {
  if (answer === draftAnswer(draft)) return draft;
  const next: PayerDraft = { ...draft, contact_consent: false };
  if (answer === "guardian" && template) {
    // Back from another answer the parent's own entries are still there.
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

/**
 * The draft after "who is the payer?". A company, organisation or insurer has
 * the organisation mask (name, legal form, register number, contact person)
 * and no data of a natural person, and the other way round: what does not
 * apply goes, and so does the consent, which was given for the payer named
 * before (the server does the same).
 */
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

/** The draft after the relationship was chosen: the text belongs to "other" only. */
export function withRelationshipKind(draft: PayerDraft, kind: string): PayerDraft {
  return { ...draft, relationship_kind: kind, relationship: kind === "other" ? draft.relationship : "" };
}

/**
 * "Who pays" not answered for the flow of step 3 (owner spec 2026-10-11):
 * the stored payer does not fit the recipient's answers, so the form starts
 * empty; the own economic interest (block L) stays as stored.
 */
export function unansweredPayerDraft(payer: LeadRequestPayer | null | undefined): PayerDraft {
  return { ...withoutPayerParty(draftFromPayer(payer)), payer_kind: "", contact_consent: false };
}

/**
 * What GMED needs of an invoice recipient who pays (step 3, owner spec
 * 2026-10-11) besides the recipient's own data: a person's birth date and
 * citizenships, the messenger number, an organisation's register number, and
 * the consent that GMED contacts the payer.
 */
export type RecipientPayerExtras = {
  date_of_birth: string;
  citizenships: string[];
  messenger: string;
  register_number: string;
  contact_consent: boolean;
};

/**
 * What the person entered about the recipient who pays, kept while the recipient's name is
 * corrected (QA 2026-11-10, finding 11: one changed letter wiped citizenship, date of birth and
 * messenger). `name` is the name the entries were made or stored for.
 */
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

/**
 * Whether `current` reads as the same name with a correction (a typo, a letter more or less),
 * not as another person: at most a fifth of the letters differ, three at most. Another name is
 * another payer, whose data are asked anew.
 */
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

/**
 * The payer's answer when the invoice recipient pays: the third party named
 * as recipient — a person or an organisation (a company, organisation or
 * insurer stored before keeps its type) — with the recipient's data and the
 * payer's extras. The own economic interest of `base` (block L) stays.
 */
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
    // An insurer staff named stays one: the cabinet's lists know "organisation" only (QA 2026-10-31).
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

/** The other parent of a minor as the answer "the other parent pays" names it. */
export type OtherParentPayer = Pick<
  LeadRequestRepresentative,
  "id" | "first_name" | "last_name" | "date_of_birth" | "citizenships" | "address_supplement" | "street" | "zip" | "city" | "country" | "phone" | "email"
>;

/**
 * The other parent of a minor whose login this is: the representative in the
 * other place of joint custody (`rep1` / `rep2`), or null. Staff on a minor's
 * form are none of the parents (owner 2026-10-30): for them the other parent
 * is the one besides `besides`, the parent named as invoice recipient.
 */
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

/**
 * The one answer of "who pays" in step 3 (owner spec 2026-10-11): the
 * patient, the paying parent, a person or an organisation (a company, an
 * organisation or an insurer stored before counts as an organisation).
 */
export function payerChoiceOf(
  draft: Pick<PayerDraft, "payer_kind" | "guardian_pays" | "payer_type"> & Pick<Partial<PayerDraft>, "representative_id">,
): PayerChoice | "" {
  if (draft.payer_kind === "self") return "self";
  if (draft.payer_kind !== "third_party") return "";
  if (draft.guardian_pays) return "guardian";
  // The other parent of the minor, named by id (owner decision 2026-10-19: a representative, never a third party).
  if (draft.representative_id && payerTypeOf(draft) === "person") return "other_parent";
  return organisationPayerType(draft.payer_type) ? "organisation" : "person";
}

/**
 * The draft after the answer of "who pays": the patient, the paying parent
 * (with the parent's own data, `template`), a person or an organisation. An
 * organisation stored as a company or insurer keeps its type; another
 * answer drops what belongs to the one before, as before.
 */
export function withPayerChoice(
  draft: PayerDraft,
  choice: string,
  template: PayerSelfTemplate | null | undefined = null,
  /** The other parent of the minor, for the answer "the other parent pays". */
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
  // Another answer than the stored other parent: no representative id.
  const other = { ...third, representative_id: "" };
  if (choice === "organisation") return organisationPayerType(other.payer_type) ? other : withPayerType(other, "organisation");
  return withPayerType(other, "person");
}

/**
 * What is sent for the payer block: nothing until the question is answered,
 * only the answer for "I pay myself" (the server drops another person's data),
 * and for a third party every filled value: the name of an organisation or
 * the data of a person, never both. The consent to contact the payer always
 * goes with a third party, given or not. The own economic interest goes with
 * either answer once it is stated; "no" always carries the named person (also
 * empty, so a removed text is removed on the server).
 *
 * `typed` is false for a server that does not know the payer type yet (see
 * `knowsPayerType`): it gets the answer of before, a person with the
 * relationship in words. `withConsent` false leaves the consent out (a parent
 * who pays is not asked for it): the server then keeps what it has.
 */
export function payerInput(draft: PayerDraft, typed = true, withConsent = true): LeadRequestPayerInput | null {
  if (draft.payer_kind !== "self" && draft.payer_kind !== "third_party") return null;
  // "I pay (as a parent)" / the other parent pays: that representative, the
  // contracting party — named by id, never as a third party with data
  // (owner decision 2026-10-19).
  // The other parent stays named by id while the person's data are unchanged
  // (`withPayerField` and `withPayerChoice` drop the id with another identity).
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
      // The organisation mask exists on a server that knows the payer type only.
      if (typed) {
        put("organisation_legal_form");
        put("organisation_register_number");
        put("organisation_contact_name");
      }
    }
    if (typed && draft.relationship_kind) input.relationship_kind = draft.relationship_kind;
    // In words for "other"; a text stored before the list existed stays until a kind is chosen.
    if (!typed || !draft.relationship_kind || draft.relationship_kind === "other") put("relationship");
    put("address_supplement");
    put("street");
    put("zip");
    put("city");
    put("country");
    put("phone");
    put("email");
    // Always with a server that knows the payer type: `""` clears a number.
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

/**
 * Whether a third party of the draft has a name yet: a person's first or last
 * name, an organisation's name.
 */
export function thirdPartyPayerNamed(draft: PayerDraft, typed = true): boolean {
  if (draft.payer_kind !== "third_party") return false;
  if (draft.guardian_pays) return true;
  const type = typed ? payerTypeOf(draft) : "person";
  return type === "person"
    ? Boolean(oneLine(draft.first_name) || oneLine(draft.last_name))
    : Boolean(oneLine(draft.organisation_name));
}

/** The named payer identity used to bind consent and guard autosave replacements. */
export function payerIdentityKey(draft: PayerDraft): string {
  // A company, an organisation or an insurer of one name is the same payer (QA 2026-10-31, as the server).
  return JSON.stringify([draft.payer_kind, payerTypeOf(draft) === "person" ? "person" : "organisation", oneLine(draft.organisation_name), oneLine(draft.first_name), oneLine(draft.last_name), draft.date_of_birth]);
}

/** Consent belongs to the identity the patient named, not the form itself. */
export function withPayerField<K extends keyof PayerDraft>(draft: PayerDraft, field: K, value: PayerDraft[K]): PayerDraft {
  const next = { ...draft, [field]: value };
  if (payerIdentityKey(next) === payerIdentityKey(draft)) return next;
  // Another person than the other parent named as payer: a third party now.
  return { ...next, contact_consent: false, ...(next.guardian_pays ? {} : { representative_id: "" }) };
}

export function payerAnswerSavable(saved: PayerDraft, draft: PayerDraft, typed = true): boolean {
  if (draft.payer_kind !== "third_party" || !saved.payer_kind || payerIdentityKey(saved) === payerIdentityKey(draft)) return true;
  if (saved.payer_kind === "third_party" && !thirdPartyPayerNamed(saved, typed)) return true;
  if (draft.guardian_pays) return Boolean(oneLine(draft.first_name) && oneLine(draft.last_name));
  // The other parent is named by id: the representative's own data, nothing to check here.
  if (draft.representative_id) return true;
  const named = (typed ? payerTypeOf(draft) : "person") === "person"
    ? Boolean(oneLine(draft.first_name) && oneLine(draft.last_name)) : Boolean(oneLine(draft.organisation_name));
  return named && Boolean(draft.country && (payerTypeOf(draft) !== "person" || oneLine(draft.city)));
}

/**
 * The legal yes/no questions (GwG, trigger flow 2026-10-07), in form order.
 * Only the answer is asked here; the details of a "yes" are follow-up blocks
 * H (public office) and J (sanctions), asked when GMED needs them.
 */
export const LEGAL_QUESTIONS = ["pep_self", "pep_related", "sanctions_links"] as const;

export type LegalQuestion = (typeof LEGAL_QUESTIONS)[number];

/** The statements for the identification as the patient types them. */
export type IdentificationDraft = {
  /** "mr", "ms", "none" or "". */
  salutation: string;
  former_names: string;
  birth_place: string;
  birth_country: string;
  habitual_residence_country: string;
  contact_channels: string[];
  /** The own identity document (owner 2026-11-10, optional). */
  id_document_type: string;
  id_document_number: string;
  id_issuing_authority: string;
  id_issuing_country: string;
  id_issued_on: string;
  id_valid_until: string;
  /** The legal questions: "yes", "no" or "" (not answered yet). */
  pep_self: string;
  pep_related: string;
  sanctions_links: string;
  /** Block B: why another person pays, and since when they know each other. */
  payment_background: string;
  relationship_since: string;
  /** Block F: residence and citizenships. */
  residence_since: string;
  other_residences: string;
  former_citizenships: string[];
  stay_reason: string;
  stay_reason_details: string;
  /** Block H: the public office. */
  pep_office: string;
  pep_country: string;
  pep_period: string;
  pep_relationship: string;
  pep_wealth_origin: string;
  /** Block J: the link to a sanctioned person or company. */
  sanctions_link_name: string;
  sanctions_link_kind: string;
  sanctions_link_since_extent: string;
  /** "Grund der Anfrage" (13.1). */
  request_reason: string;
};

export type IdentificationField = keyof IdentificationDraft;

/** The statements typed as text, a date, a country or one choice (not a list). */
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

export const CONTACT_CHANNELS = ["email", "phone", "messenger"] as const;

export type ContactChannel = (typeof CONTACT_CHANNELS)[number];

/** Why the patient lives in the country of residence (block F), in form order. */
// A citizen of the country or a person born there has an answer of its own (QA 2026-10-10).
export const STAY_REASONS = ["citizenship_or_birth", "work", "study", "family", "other"] as const;

/** What links the patient to a sanctioned person or company (block J), in form order. */
export const SANCTIONS_LINK_KINDS = ["family", "business", "ownership", "other"] as const;

/** Free texts that may run over several lines: only the ends are trimmed. */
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

/** The chosen channels without duplicates, in the order of the form. */
function contactChannels(values: readonly string[]): string[] {
  return CONTACT_CHANNELS.filter((channel) => values.includes(channel));
}

/** Country codes without duplicates, in the order chosen. */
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

/** The draft after the answer to a legal question: only the answer (the details are follow-up blocks). */
export function withLegalAnswer(draft: IdentificationDraft, question: LegalQuestion, answer: string): IdentificationDraft {
  return { ...draft, [question]: answer };
}

/** A contact channel switched on or off. */
export function withContactChannel(draft: IdentificationDraft, channel: ContactChannel, chosen: boolean): IdentificationDraft {
  const rest = draft.contact_channels.filter((item) => item !== channel);
  return { ...draft, contact_channels: contactChannels(chosen ? [...rest, channel] : rest) };
}

/**
 * The draft after one statement changed. The words on the reason of the stay
 * belong to "other" only (asked only then): with another reason they go, as
 * for a parent's answers and on the server — the staff view and the
 * Patientenformular printed "Arbeit – <old words>" before.
 */
export function withIdentificationField<Field extends IdentificationField>(
  draft: IdentificationDraft,
  field: Field,
  value: IdentificationDraft[Field],
): IdentificationDraft {
  const next = { ...draft, [field]: value };
  if (field === "stay_reason" && next.stay_reason !== "other") next.stay_reason_details = "";
  return next;
}

/** The comparable form of a field: what would be sent, as text. */
export function identificationValue(field: IdentificationField, draft: IdentificationDraft): string {
  if (field === "contact_channels") return contactChannels(draft.contact_channels).join(",");
  if (field === "former_citizenships") return countryCodes(draft.former_citizenships).join(",");
  const value = draft[field].trim();
  return MULTILINE_FIELDS.has(field) ? value : value.replace(/\s+/g, " ");
}

/** Values the server refused, by field; none of them is sent again until the patient changes it. */
export type RejectedIdentification = Partial<Record<IdentificationField, string>>;

/**
 * Only the statements that differ from the last saved state. A cleared text
 * is sent as `""`, a legal answer as `true`, `false` or `null`, and a refused
 * value is not repeated.
 */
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
    else if ((LEGAL_QUESTIONS as readonly string[]).includes(field)) patch[field] = booleanFromAnswer(next);
    else patch[field] = next;
  }
  return patch;
}

/** Notes that the server refused the current value of `field`; other fields keep their entry. */
export function withRejectedIdentification(
  rejected: RejectedIdentification,
  field: string,
  draft: IdentificationDraft,
): RejectedIdentification | null {
  if (!IDENTIFICATION_FIELDS.includes(field as IdentificationField)) return null;
  const key = field as IdentificationField;
  return { ...rejected, [key]: identificationValue(key, draft) };
}

/** The refusals that still apply: a value the patient changed since may be sent again. */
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

/**
 * Keys of the identification in `progress.missing_for_submit`: its fields
 * and the upload of the identity document.
 */
export type IdentificationSubmitField = IdentificationField | "id_document_upload";

/**
 * A field of the personal data, of the payer block, of the identification, of
 * the representation or of the billing.
 */
export type SubmitField =
  | "name_latin"
  | PersonalField
  | PayerField
  | IdentificationSubmitField
  | RepresentationSubmitField
  | RecipientSubmitField
  | BillingSubmitField;

/**
 * Everything `progress.missing_for_submit` can name, in the order of the
 * steps (trigger flow 2026-10-07; step 3 since 2026-10-11): person and
 * representation, contact and residence, identity document (upload only),
 * insurance, the invoice recipient, who pays and the payment method,
 * declarations, the reason of the request. The payment route (section 8) is
 * a follow-up block now; its keys stay for an older server.
 */
export const SUBMIT_FIELDS: SubmitField[] = [
  "name_latin",
  // Person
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
  // Address and residence
  "street_address",
  "zip_code",
  "city",
  "country",
  "habitual_residence_country",
  // Contact
  "phone",
  "primary_language",
  "contact_channels",
  // Who acts for the lead: the answers and the persons, below the contact in step 1
  ...REPRESENTATION_SUBMIT_FIELDS,
  // Identity document: the copy only, the data are entered by GMED
  "id_document_upload",
  // Insurance
  "has_insurance",
  "insurance_type",
  "insurance_provider",
  "insurance_number",
  "insurance_covers_germany",
  // Step 3: who receives the invoice, whether that recipient pays
  ...RECIPIENT_SUBMIT_FIELDS,
  // Who pays (when the recipient does not, or the recipient who pays)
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
  // The payer's residence or seat: country and city, then street and ZIP
  "payer_country",
  "payer_city",
  "payer_street",
  "payer_zip",
  "payer_contact_consent",
  "payer_cost_estimate_consent",
  "payer_own_account",
  "payer_beneficial_owner",
  // Section 7 of an older server, the payment method (and, from an older server, the payment route)
  ...BILLING_SUBMIT_FIELDS,
  // Declarations
  "pep_self",
  "pep_related",
  "sanctions_links",
  // The reason of the request (13.1)
  "request_reason",
];

/** Fields still missing for "send to the manager", in form order. */
export function missingForSubmit(request: Pick<LeadRequest, "progress">): SubmitField[] {
  const missing = new Set(request.progress.missing_for_submit);
  return SUBMIT_FIELDS.filter((field) => missing.has(field));
}

/** The autosave state of one part of the form. */
export type SaveState = "idle" | "saving" | "saved" | "error";

/**
 * The one save indicator of the step: the parts of the form save on their
 * own, and a part that could not be saved is not hidden by another that was.
 */
export function combinedSaveState(states: readonly SaveState[]): SaveState {
  if (states.includes("saving")) return "saving";
  if (states.includes("error")) return "error";
  return states.includes("saved") ? "saved" : "idle";
}

export function consentGiven(request: Pick<LeadRequest, "consents">, purpose: string): boolean {
  return Boolean(request.consents[purpose]?.given_at);
}

/** Whether an identity document was reused from another request or an existing record. */
export function isReusedIdentityDocument(
  document: Pick<LeadRequestDocument, "from_other_request" | "from_patient_record" | "from_earlier_request">,
): boolean {
  return Boolean(document.from_other_request || document.from_patient_record || document.from_earlier_request);
}

/**
 * The request holds as many files as the cabinet may upload
 * (`max_documents`): medical documents, identity copies and the
 * representatives' files count together, the payer's and staff's do not
 * (`documents_used`). An older server does not send the count.
 */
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

/**
 * Something changed after the request was sent: only then "send again" is
 * offered. An older server does not say so; documents uploaded later still count.
 */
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

/** The consent text in the cabinet language, German as fallback. */
export function consentText(request: Pick<LeadRequest, "consents">, purpose: string, lang: string): string {
  const texts = request.consents[purpose]?.texts ?? {};
  return texts[lang] ?? texts.de ?? "";
}

export const MAX_UPLOAD_BYTES = 25 * 1024 * 1024;

/**
 * The file types of every upload of a lead's request and of the payer: the
 * server takes exactly these MIME types (`IDENTITY_DOCUMENT_MIME_TYPES` and
 * `LEAD_UPLOAD_ACCEPT` in `lead_portal_intake.rs`, owner 2026-10-24; server
 * explicitly refuses HEIC/HEIF). Including both MIME types and extensions lets
 * iOS auto-convert HEIC -> JPEG on pick and keeps Android native Camera open.
 */
export const LEAD_UPLOAD_ACCEPT = "application/pdf,image/jpeg,image/png,.pdf,.jpg,.jpeg,.png";

export function formatFileSize(size: number | null | undefined, lang: string): string {
  if (!size || size <= 0) return "";
  const locale = cabinetLocale(lang);
  // The units of the page's language, as in "bis 25 MB" / "до 25 МБ" (QA 2026-10-10).
  const cyrillic = locale === "ru-RU" || locale === "uk-UA";
  if (size >= 1024 * 1024) {
    return `${(size / (1024 * 1024)).toLocaleString(locale, { maximumFractionDigits: 1 })} ${cyrillic ? "МБ" : "MB"}`;
  }
  return `${Math.max(1, Math.round(size / 1024)).toLocaleString(locale)} ${cyrillic ? "КБ" : "KB"}`;
}

/** Number and name locale of a cabinet language (DE, EN, UA, RU). */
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

/** A language code as a name in the cabinet language, e.g. "uk" → "українська". */
export function languageName(code: string, lang: string): string {
  const display = cachedLanguageDisplayNames(cabinetLocale(lang).slice(0, 2));
  try {
    const name = display?.of(code) ?? code;
    return name.charAt(0).toLocaleUpperCase(cabinetLocale(lang)) + name.slice(1);
  } catch {
    return code;
  }
}

/** A copy of an identity document GMED could not use, as the step shows it: greyed, with the reason. */
export type RefusedIdentityCopy = {
  id: string;
  file_name: string | null;
  uploaded_at: string | null;
  reason: RefusedIdentityReason;
};

/**
 * One person's identity copies split for the step (QA 2026-10-25, G F-G4): the copies the server
 * lists in `follow_up.refused_identity_documents` for that person (`representativeId` null = the
 * lead's own) are refused, each with its reason (unreadable / expired); the rest are current.
 * A new copy replaces the refused ones — the server withdraws them — so they show only while
 * the person has no current copy. Name and date come from the uploaded copy when it is listed.
 */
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
