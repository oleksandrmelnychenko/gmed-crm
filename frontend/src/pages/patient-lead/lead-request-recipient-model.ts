import type {
  InvoiceRecipient,
  LeadRequest,
  LeadRequestBilling,
  LeadRequestPayer,
  LeadRequestPayerInput,
  LeadRequestRepresentative,
  PayerSelfTemplate,
  RecipientPatch,
  RecipientType,
} from "./lead-request-api";

export const RECIPIENT_ANSWERS = ["self", "third_party"] as const satisfies readonly InvoiceRecipient[];

export const RECIPIENT_TYPES = ["person", "organisation"] as const satisfies readonly RecipientType[];

export type RecipientDraft = {
  recipient: string;
  representative_id: string;
  is_payer: string;
  type: string;
  first_name: string;
  last_name: string;
  organisation_name: string;
  legal_form: string;
  contact_name: string;
  address_supplement: string;
  street: string;
  zip: string;
  city: string;
  country: string;
  email: string;
  phone: string;
  relationship_kind: string;
  relationship: string;
  payment_reason: string;
};

export type RecipientField = Exclude<keyof RecipientDraft, "recipient" | "is_payer">;

export const RECIPIENT_FIELDS: readonly RecipientField[] = [
  "representative_id",
  "type",
  "first_name",
  "last_name",
  "organisation_name",
  "legal_form",
  "contact_name",
  "relationship_kind",
  "relationship",
  "address_supplement",
  "street",
  "zip",
  "city",
  "country",
  "email",
  "phone",
  "payment_reason",
];

const RECIPIENT_FIELD_SET: ReadonlySet<string> = new Set(RECIPIENT_FIELDS);
const RECIPIENT_DRAFT_FIELDS: readonly (keyof RecipientDraft)[] = ["recipient", "is_payer", ...RECIPIENT_FIELDS];
const MULTILINE: ReadonlySet<RecipientField> = new Set(["payment_reason"]);

export function draftFromRecipient(billing: LeadRequestBilling | null | undefined): RecipientDraft {
  const party = billing?.recipient ?? null;
  const answer = billing?.invoice_recipient_is_payer;
  return {
    recipient: billing?.invoice_recipient ?? "",
    representative_id: party?.representative_id ?? "",
    is_payer: answer == null ? "" : answer ? "yes" : "no",
    type: party?.type ?? "",
    first_name: party?.first_name ?? "",
    last_name: party?.last_name ?? "",
    organisation_name: party?.organisation_name ?? "",
    legal_form: party?.legal_form ?? "",
    contact_name: party?.contact_name ?? "",
    address_supplement: party?.address_supplement ?? "",
    street: party?.street ?? "",
    zip: party?.zip ?? "",
    city: party?.city ?? "",
    country: party?.country ?? "",
    email: party?.email ?? "",
    phone: party?.phone ?? "",
    relationship_kind: party?.relationship_kind ?? "",
    relationship: party?.relationship ?? "",
    payment_reason: party?.payment_reason ?? "",
  };
}

export function knowsRecipient(request: Pick<LeadRequest, "billing">): boolean {
  return request.billing !== undefined && "invoice_recipient" in request.billing;
}

export function recipientValue(field: keyof RecipientDraft, draft: RecipientDraft): string {
  const value = draft[field].trim();
  return MULTILINE.has(field as RecipientField) ? value : value.replace(/\s+/g, " ");
}

export function recipientPatch(
  saved: RecipientDraft,
  draft: RecipientDraft,
  rejected: Partial<Record<keyof RecipientDraft, string>> = {},
): RecipientPatch {
  const patch: RecipientPatch = {};
  for (const field of RECIPIENT_DRAFT_FIELDS) {
    const next = recipientValue(field, draft);
    if (next === recipientValue(field, saved) || rejected[field] === next) continue;
    if (field === "recipient") patch.invoice_recipient = next;
    else if (field === "is_payer") patch.invoice_recipient_is_payer = next === "yes" ? true : next === "no" ? false : null;
    else patch[`recipient_${field}`] = next;
  }
  return patch;
}

export function recipientExpected(saved: RecipientDraft): { invoice_recipient: string | null; representative_id: string | null } {
  return { invoice_recipient: saved.recipient || null, representative_id: saved.representative_id || null };
}

export function recipientKey(field: keyof RecipientDraft): string {
  if (field === "recipient") return "invoice_recipient";
  if (field === "is_payer") return "invoice_recipient_is_payer";
  return `recipient_${field}`;
}

export function recipientFieldOf(key: string): keyof RecipientDraft | null {
  if (key === "invoice_recipient") return "recipient";
  if (key === "invoice_recipient_is_payer") return "is_payer";
  if (!key.startsWith("recipient_")) return null;
  const field = key.slice("recipient_".length);
  return RECIPIENT_FIELD_SET.has(field) ? (field as RecipientField) : null;
}

function withoutParty(draft: RecipientDraft): RecipientDraft {
  return {
    ...draft,
    representative_id: "",
    type: "",
    first_name: "",
    last_name: "",
    organisation_name: "",
    legal_form: "",
    contact_name: "",
    address_supplement: "",
    street: "",
    zip: "",
    city: "",
    country: "",
    phone: "",
    relationship_kind: "",
    relationship: "",
    payment_reason: "",
  };
}

export function withRecipientAnswer(draft: RecipientDraft, answer: string, payerOnFile = false): RecipientDraft {
  if (answer === draft.recipient) return draft;
  const isPayer = !answer ? "" : payerOnFile && answer === "self" ? "no" : draft.is_payer || "yes";
  return { ...withoutParty(draft), recipient: answer, email: "", is_payer: isPayer };
}

export function thirdPartyPayerOnFile(
  payer: LeadRequestPayer | null | undefined,
  parentPays: boolean,
  representatives: readonly Pick<LeadRequestRepresentative, "slot" | "email" | "first_name" | "last_name" | "date_of_birth">[] = [],
): LeadRequestPayer | null {
  if (!payer || payer.payer_kind !== "third_party" || parentPays) return null;
  const organisation = payer.payer_type != null && payer.payer_type !== "person";
  const address = (value: string | null | undefined) => (value ?? "").trim().toLowerCase();
  const parent = !organisation && representatives.some((person) => {
    if (person.slot !== "rep1" && person.slot !== "rep2") return false;
    if (address(person.email) && address(payer.email)) return address(person.email) === address(payer.email);
    return Boolean(person.date_of_birth) && person.date_of_birth === payer.date_of_birth
      && sameName(payerName(payer), [person.first_name, person.last_name].filter(Boolean).join(" "));
  });
  return parent ? null : payer;
}

export function payerOnFileName(payer: LeadRequestPayer | null | undefined): string {
  return payer ? payerName(payer) : "";
}

export function replacesThirdPartyPayer(
  onFile: LeadRequestPayer | null,
  input: Pick<LeadRequestPayerInput, "payer_kind">,
): boolean {
  return Boolean(onFile) && input.payer_kind !== "third_party";
}

export function withOwnParent(draft: RecipientDraft, ownId: string | null | undefined): RecipientDraft {
  if (!ownId || draft.recipient !== "self" || draft.representative_id) return draft;
  return { ...draft, representative_id: ownId };
}

export function withRecipientType(draft: RecipientDraft, type: string): RecipientDraft {
  if (type === draft.type) return draft;
  if (type === "organisation") {
    return { ...draft, type, first_name: "", last_name: "", relationship_kind: "", relationship: "" };
  }
  return { ...draft, type, organisation_name: "", legal_form: "", contact_name: "", payment_reason: "" };
}

export function withRecipientRelationship(draft: RecipientDraft, kind: string): RecipientDraft {
  return { ...draft, relationship_kind: kind, relationship: kind === "other" ? draft.relationship : "" };
}

export type RecipientFlow = {
  recipient: "" | InvoiceRecipient;
  isPayer: "" | "yes" | "no";
};

export function flowOf(draft: Pick<RecipientDraft, "recipient" | "is_payer">): RecipientFlow {
  const recipient = draft.recipient === "self" || draft.recipient === "third_party" ? draft.recipient : "";
  const isPayer = draft.is_payer === "yes" || draft.is_payer === "no" ? draft.is_payer : "";
  return { recipient, isPayer };
}

export type PayerChoice = "self" | "guardian" | "other_parent" | "person" | "organisation";

export function payerChoices(
  flow: RecipientFlow,
  request: Pick<LeadRequest, "access_kind" | "minor" | "payer">,
  template: PayerSelfTemplate | null | undefined,
): PayerChoice[] {
  const choices: PayerChoice[] = [];
  if (flow.recipient === "third_party") {
    const guardian = request.access_kind === "guardian";
    if (!request.minor || request.payer?.payer_kind === "self") choices.push("self");
    if (guardian && template) choices.push("guardian");
  }
  choices.push("person", "organisation");
  return choices;
}

export type PayerParty = "patient" | "other";

export const PAYER_PARTIES = ["patient", "other"] as const satisfies readonly PayerParty[];

export const OTHER_PAYER_CHOICES = ["person", "organisation"] as const satisfies readonly PayerChoice[];

export function payerPartyOf(payer: LeadRequestPayer | null | undefined, parentPays: boolean): PayerParty | "" {
  if (!payer) return "";
  if (payer.payer_kind === "self" || parentPays) return "patient";
  if (payer.payer_kind === "representative") return "other";
  return payer.payer_kind === "third_party" ? "other" : "";
}

export function recipientName(draft: RecipientDraft): string {
  if (draft.type === "organisation") return draft.organisation_name.trim().replace(/\s+/g, " ");
  return [draft.first_name, draft.last_name]
    .map((part) => part.trim().replace(/\s+/g, " "))
    .filter(Boolean)
    .join(" ");
}

function sameName(left: string, right: string): boolean {
  return left.trim().replace(/\s+/g, " ").toLowerCase() === right.trim().replace(/\s+/g, " ").toLowerCase();
}

function payerName(payer: LeadRequestPayer): string {
  const organisation = payer.payer_type != null && payer.payer_type !== "person";
  if (organisation) return (payer.organisation_name ?? "").trim();
  return [payer.first_name, payer.last_name]
    .map((part) => (part ?? "").trim())
    .filter(Boolean)
    .join(" ");
}

export function payerFitsFlow(
  flow: RecipientFlow,
  payer: LeadRequestPayer | null | undefined,
  recipient: RecipientDraft,
  parentPays: boolean,
  representatives: readonly Pick<LeadRequestRepresentative, "id" | "slot" | "email" | "first_name" | "last_name" | "date_of_birth">[] = [],
): boolean {
  if (!payer) return false;
  if (payer.payer_kind === "representative") {
    if (flow.recipient === "self" && recipient.representative_id) {
      const same = payer.payer_representative_id === recipient.representative_id;
      return flow.isPayer === "yes" ? same : flow.isPayer === "no" && !same;
    }
    return (flow.recipient === "self" && flow.isPayer === "yes")
      || (flow.recipient === "third_party" && flow.isPayer === "no");
  }
  const thirdParty = payer.payer_kind === "third_party";
  if (flow.recipient === "self" && recipient.representative_id) {
    const parent = representatives.find((person) => person.id === recipient.representative_id && (person.slot === "rep1" || person.slot === "rep2"));
    if (!parent) return false;
    const same = thirdParty && (payer.payer_type == null || payer.payer_type === "person")
      && (parent.email && payer.email
        ? parent.email.trim().toLowerCase() === payer.email.trim().toLowerCase()
        : Boolean(parent.date_of_birth) && parent.date_of_birth === payer.date_of_birth
          && sameName(payerName(payer), [parent.first_name, parent.last_name].filter(Boolean).join(" ")));
    return flow.isPayer === "yes" ? Boolean(same) : flow.isPayer === "no" && thirdParty && !same;
  }
  if (flow.recipient === "self" && flow.isPayer === "yes") return !thirdParty || parentPays;
  if (flow.recipient === "self" && flow.isPayer === "no") return thirdParty && !parentPays;
  if (flow.recipient === "third_party" && flow.isPayer === "yes") {
    const organisation = payer.payer_type != null && payer.payer_type !== "person";
    const completeName = recipient.type === "organisation" ? Boolean(recipient.organisation_name.trim())
      : Boolean(recipient.first_name.trim() && recipient.last_name.trim());
    return thirdParty && Boolean(recipient.type) && completeName
      && (recipient.type === "organisation") === organisation && sameName(payerName(payer), recipientName(recipient));
  }
  if (flow.recipient === "third_party" && flow.isPayer === "no") {
    if (!thirdParty) return true;
    const name = recipientName(recipient);
    return !name || !sameName(payerName(payer), name);
  }
  return false;
}

export function recipientPayerReady(recipient: RecipientDraft): boolean {
  const named = recipient.type === "organisation"
    ? Boolean(recipient.organisation_name.trim() && recipient.legal_form.trim() && recipient.contact_name.trim())
    : recipient.type === "person" && Boolean(recipient.first_name.trim() && recipient.last_name.trim()
      && recipient.relationship_kind && (recipient.relationship_kind !== "other" || recipient.relationship.trim()));
  return named && Boolean(recipient.country && recipient.street.trim() && recipient.zip.trim() && recipient.city.trim() && recipient.email.trim());
}

export function recipientPayerOpenKeys(recipient: RecipientDraft): RecipientSubmitField[] {
  const flow = flowOf(recipient);
  if (flow.recipient !== "third_party" || flow.isPayer !== "yes" || recipient.type !== "organisation") return [];
  const keys: RecipientSubmitField[] = [];
  if (!recipient.legal_form.trim()) keys.push("recipient_legal_form");
  if (!recipient.contact_name.trim()) keys.push("recipient_contact_name");
  return keys;
}

export type RecipientSubmitField =
  | "invoice_recipient"
  | "recipient_representative_id"
  | "invoice_recipient_is_payer"
  | "recipient_type"
  | "recipient_first_name"
  | "recipient_last_name"
  | "recipient_organisation_name"
  | "recipient_legal_form"
  | "recipient_contact_name"
  | "recipient_relationship_kind"
  | "recipient_relationship"
  | "recipient_street"
  | "recipient_zip"
  | "recipient_city"
  | "recipient_country"
  | "recipient_email"
  | "recipient_phone"
  | "recipient_payment_reason";

export const RECIPIENT_SUBMIT_FIELDS: RecipientSubmitField[] = [
  "invoice_recipient",
  "recipient_representative_id",
  "recipient_type",
  "recipient_first_name",
  "recipient_last_name",
  "recipient_organisation_name",
  "recipient_legal_form",
  "recipient_contact_name",
  "recipient_relationship_kind",
  "recipient_relationship",
  "recipient_street",
  "recipient_zip",
  "recipient_city",
  "recipient_country",
  "recipient_email",
  "recipient_phone",
  "recipient_payment_reason",
  "invoice_recipient_is_payer",
];

const RECIPIENT_SUBMIT_FIELD_SET: ReadonlySet<string> = new Set(RECIPIENT_SUBMIT_FIELDS);

export function isRecipientField(field: string): field is RecipientSubmitField {
  return RECIPIENT_SUBMIT_FIELD_SET.has(field);
}
