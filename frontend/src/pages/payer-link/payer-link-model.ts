import { normalizeCitizenships } from "@/components/ui/citizenship-multi-select";
import {
  PAYMENT_ROUTE_FIELDS,
  billingValue,
  type BillingDraft,
  type BillingField,
} from "@/pages/patient-lead/lead-request-billing-model";

import type { PayerAnswers, PayerAnswersPatch, PayerBeneficialOwner, PayerQuestionnaire, PayerType } from "./payer-link-api";

export const ORGANISATION_TYPES = ["company", "organisation", "insurance"] as const;
export type OrganisationType = (typeof ORGANISATION_TYPES)[number];

export function isOrganisation(payerType: PayerType): payerType is OrganisationType {
  return payerType !== "person";
}

export const SALUTATIONS = ["mr", "ms", "none"] as const;
export type Salutation = (typeof SALUTATIONS)[number];

export const CONTACT_CHANNELS = ["email", "phone", "messenger"] as const;
export type ContactChannel = (typeof CONTACT_CHANNELS)[number];

export const ID_DOCUMENT_TYPES = ["passport", "id_card", "residence_permit"] as const;
export type IdDocumentType = (typeof ID_DOCUMENT_TYPES)[number];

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

export const ORGANISATION_RELATIONSHIP_KINDS = ["employer", "business_partner", "other"] as const satisfies readonly RelationshipKind[];

export function relationshipKindsFor(payerType: PayerType): readonly RelationshipKind[] {
  return isOrganisation(payerType) ? ORGANISATION_RELATIONSHIP_KINDS : RELATIONSHIP_KINDS;
}

export const FUNDS_SOURCES = ["employment", "business_income", "savings", "asset_sale", "inheritance_gift", "other"] as const;
export const ORGANISATION_FUNDS_SOURCES = ["business_revenue", "equity", "loan", "insurance_benefit", "donation", "other"] as const;
export type FundsSource = (typeof FUNDS_SOURCES)[number] | (typeof ORGANISATION_FUNDS_SOURCES)[number];

export const ALL_FUNDS_SOURCES: readonly FundsSource[] = [
  ...FUNDS_SOURCES,
  ...ORGANISATION_FUNDS_SOURCES.filter((source) => source !== "other"),
];

export function fundsSourceOptions(questionnaire: { funds_source_options?: unknown } | null | undefined): FundsSource[] {
  const options = questionnaire?.funds_source_options;
  if (!Array.isArray(options)) return [...FUNDS_SOURCES];
  const known = options.filter(
    (option, index): option is FundsSource =>
      typeof option === "string" && ALL_FUNDS_SOURCES.includes(option as FundsSource) && options.indexOf(option) === index,
  );
  return known.length > 0 ? known : [...FUNDS_SOURCES];
}

export const LEGAL_QUESTIONS = ["pep_self", "pep_related", "sanctions_links"] as const;
export type LegalQuestion = (typeof LEGAL_QUESTIONS)[number];

export const LEGAL_DETAILS = {
  pep_self: "pep_self_details",
  pep_related: "pep_related_details",
  sanctions_links: "sanctions_links_details",
} as const satisfies Record<LegalQuestion, string>;

export const PAYER_TEXT_FIELDS = [
  "salutation",
  "first_name",
  "last_name",
  "former_names",
  "date_of_birth",
  "birth_place",
  "birth_country",
  "address_supplement",
  "street",
  "zip",
  "city",
  "country",
  "habitual_residence_country",
  "phone",
  "language",
  "id_document_type",
  "id_document_number",
  "id_issuing_authority",
  "id_issuing_country",
  "id_issued_on",
  "id_valid_until",
  "organisation_name",
  "legal_form",
  "vat_id",
  "register_court",
  "register_number",
  "representative_first_name",
  "representative_last_name",
  "representative_role",
  "relationship_kind",
  "relationship",
  "payment_reason",
  "occupation",
  "industry",
  "funds_description",
  "pep_self_details",
  "pep_related_details",
  "sanctions_links_details",
] as const;
export type PayerTextField = (typeof PAYER_TEXT_FIELDS)[number];

export const PAYER_CHOICE_FIELDS = [...LEGAL_QUESTIONS, "beneficial_owners_none"] as const;
export type PayerChoiceField = (typeof PAYER_CHOICE_FIELDS)[number];

export type PayerListField = "citizenships" | "representative_citizenships" | "funds_sources";

export type PaymentRouteField = Exclude<BillingField, "invoice_to" | "invoice_name" | "invoice_address_supplement" | "invoice_street" | "invoice_zip" | "invoice_city" | "invoice_country" | "invoice_email">;
export const PAYMENT_ROUTE_KEYS = PAYMENT_ROUTE_FIELDS as readonly PaymentRouteField[];

export type PayerField = PayerTextField | PayerChoiceField | PayerListField | "beneficial_owners" | PaymentRouteField;

export const PAYER_FIELDS: readonly PayerField[] = [
  "salutation",
  "first_name",
  "last_name",
  "former_names",
  "date_of_birth",
  "birth_place",
  "birth_country",
  "citizenships",
  "address_supplement",
  "street",
  "zip",
  "city",
  "country",
  "habitual_residence_country",
  "phone",
  "language",
  "id_document_type",
  "id_document_number",
  "id_issuing_authority",
  "id_issuing_country",
  "id_issued_on",
  "id_valid_until",
  "organisation_name",
  "legal_form",
  "vat_id",
  "register_court",
  "register_number",
  "representative_first_name",
  "representative_last_name",
  "representative_role",
  "representative_citizenships",
  "beneficial_owners",
  "beneficial_owners_none",
  "relationship_kind",
  "relationship",
  "payment_reason",
  "occupation",
  "industry",
  "funds_sources",
  "funds_description",
  "pep_self",
  "pep_self_details",
  "pep_related",
  "pep_related_details",
  "sanctions_links",
  "sanctions_links_details",
  ...PAYMENT_ROUTE_KEYS,
];

const PERSON_ONLY: ReadonlySet<PayerField> = new Set([
  "salutation",
  "first_name",
  "last_name",
  "former_names",
  "date_of_birth",
  "birth_place",
  "birth_country",
  "citizenships",
  "habitual_residence_country",
  "occupation",
]);

const ORGANISATION_ONLY: ReadonlySet<PayerField> = new Set([
  "organisation_name",
  "legal_form",
  "vat_id",
  "payment_reason",
  "register_court",
  "register_number",
  "representative_first_name",
  "representative_last_name",
  "representative_role",
  "representative_citizenships",
  "beneficial_owners",
  "beneficial_owners_none",
  "industry",
]);

export function fieldOfPayerType(field: PayerField, payerType: PayerType): boolean {
  return isOrganisation(payerType) ? !PERSON_ONLY.has(field) : !ORGANISATION_ONLY.has(field);
}

export function isPaymentRouteField(field: string): field is PaymentRouteField {
  return (PAYMENT_ROUTE_KEYS as readonly string[]).includes(field);
}

export function isPayerField(field: string): field is PayerField {
  return (PAYER_FIELDS as readonly string[]).includes(field);
}

const MULTILINE_FIELDS: ReadonlySet<PayerField> = new Set([
  "funds_description",
  "pep_self_details",
  "pep_related_details",
  "sanctions_links_details",
  "via_third_party_details",
  "payment_reason",
]);

export const OWNER_FIELDS = [
  "first_name",
  "last_name",
  "date_of_birth",
  "birth_place",
  "citizenships",
  "address_supplement",
  "street",
  "zip",
  "city",
  "country",
  "share_percent",
] as const;
export type OwnerField = (typeof OWNER_FIELDS)[number];

export function ownerCitizenships(value: string): string[] {
  return normalizeCitizenships(value.split(","));
}
export type OwnerDraft = Record<OwnerField, string>;

export const MAX_OWNERS = 10;

export type PayerDraft = Record<PayerTextField | PayerChoiceField | PaymentRouteField, string> & {
  citizenships: string[];
  representative_citizenships: string[];
  funds_sources: string[];
  beneficial_owners: OwnerDraft[];
};

function text(value: unknown): string {
  if (value === null || value === undefined) return "";
  return String(value);
}

function choice(value: boolean | null | undefined): string {
  return value === true ? "yes" : value === false ? "no" : "";
}

function shareText(value: number | string | null | undefined): string {
  if (value === null || value === undefined || value === "") return "";
  const number = typeof value === "number" ? value : Number(String(value).replace(",", "."));
  return Number.isFinite(number) ? String(number) : String(value);
}

export function emptyOwner(): OwnerDraft {
  return {
    first_name: "",
    last_name: "",
    date_of_birth: "",
    birth_place: "",
    citizenships: "",
    address_supplement: "",
    street: "",
    zip: "",
    city: "",
    country: "",
    share_percent: "",
  };
}

function ownerDraft(owner: PayerBeneficialOwner): OwnerDraft {
  return {
    first_name: text(owner.first_name),
    last_name: text(owner.last_name),
    date_of_birth: text(owner.date_of_birth),
    birth_place: text(owner.birth_place),
    citizenships: normalizeCitizenships(owner.citizenships ?? []).join(","),
    address_supplement: text(owner.address_supplement),
    street: text(owner.street),
    zip: text(owner.zip),
    city: text(owner.city),
    country: text(owner.country),
    share_percent: shareText(owner.share_percent),
  };
}

export function draftFromQuestionnaire(questionnaire: Pick<PayerQuestionnaire, "answers" | "payment_route">): PayerDraft {
  const answers: Partial<PayerAnswers> = questionnaire.answers ?? {};
  const route = questionnaire.payment_route;
  const draft = {} as PayerDraft;
  for (const field of PAYER_TEXT_FIELDS) draft[field] = text(answers[field]);
  for (const field of LEGAL_QUESTIONS) draft[field] = choice(answers[field]);
  draft.beneficial_owners_none = answers.beneficial_owners_none ? "yes" : "";
  draft.citizenships = [...(answers.citizenships ?? [])];
  draft.representative_citizenships = [...(answers.representative_citizenships ?? [])];
  draft.funds_sources = [...(answers.funds_sources ?? [])];
  draft.beneficial_owners = (answers.beneficial_owners ?? []).map(ownerDraft);
  draft.payment_method = text(route?.payment_method);
  draft.payment_method_details = text(route?.payment_method_details);
  draft.account_country = text(route?.account_country);
  draft.account_holder = text(route?.account_holder);
  draft.bank_name = text(route?.bank_name);
  draft.via_third_party = choice(route?.via_third_party);
  draft.via_third_party_details = text(route?.via_third_party_details);
  return draft;
}

export function routeDraft(draft: PayerDraft): BillingDraft {
  return {
    invoice_to: "",
    invoice_name: "",
    invoice_address_supplement: "",
    invoice_street: "",
    invoice_zip: "",
    invoice_city: "",
    invoice_country: "",
    invoice_email: "",
    payment_method: draft.payment_method,
    payment_method_details: draft.payment_method_details,
    account_country: draft.account_country,
    account_holder: draft.account_holder,
    bank_name: draft.bank_name,
    via_third_party: draft.via_third_party,
    via_third_party_details: draft.via_third_party_details,
  };
}

export function withRoute(draft: PayerDraft, route: BillingDraft): PayerDraft {
  const next = { ...draft };
  for (const field of PAYMENT_ROUTE_KEYS) next[field] = route[field];
  return next;
}

function collapse(value: string): string {
  return value.trim().replace(/\s+/g, " ");
}

function normalizedShare(value: string): string {
  const trimmed = value.trim().replace(",", ".");
  if (!trimmed) return "";
  const number = Number(trimmed);
  return Number.isFinite(number) ? String(number) : trimmed;
}

function ownerValue(owner: OwnerDraft): string {
  return OWNER_FIELDS.map((field) => (field === "share_percent" ? normalizedShare(owner[field]) : collapse(owner[field]))).join("\u001f");
}

export function fieldValue(field: PayerField, draft: PayerDraft): string {
  if (field === "citizenships" || field === "representative_citizenships" || field === "funds_sources") return draft[field].join(",");
  if (field === "beneficial_owners") return draft.beneficial_owners.map(ownerValue).join("\u001e");
  if (isPaymentRouteField(field)) return billingValue(field, routeDraft(draft));
  const value = draft[field].trim();
  return MULTILINE_FIELDS.has(field) ? value : value.replace(/\s+/g, " ");
}

export function parseShare(value: string): number | null {
  const trimmed = value.trim().replace(",", ".");
  if (!/^\d{1,3}(\.\d{1,2})?$/.test(trimmed)) return null;
  const number = Number(trimmed);
  return number > 0 && number <= 100 ? number : null;
}

export type OwnerProblem = "incomplete" | "share" | "low";

export const OWNER_SHARE_ABOVE = 25;

export function ownerProblems(owners: readonly OwnerDraft[]): { rows: (OwnerProblem | null)[]; total: boolean } {
  const rows = owners.map((owner): OwnerProblem | null => {
    if (!collapse(owner.first_name) || !collapse(owner.last_name)) return "incomplete";
    const share = parseShare(owner.share_percent);
    if (share === null) return "share";
    return share <= OWNER_SHARE_ABOVE ? "low" : null;
  });
  const sum = owners.reduce((total, owner) => total + (parseShare(owner.share_percent) ?? 0), 0);
  return { rows, total: Math.round(sum * 100) > 100 * 100 };
}

export function ownersReady(owners: readonly OwnerDraft[]): boolean {
  const problems = ownerProblems(owners);
  return !problems.total && problems.rows.every((problem) => problem === null);
}

export type OwnersBlocker = { problem: OwnerProblem | "total"; index: number | null };

export function ownersBlocker(draft: Pick<PayerDraft, "beneficial_owners" | "beneficial_owners_none">): OwnersBlocker | null {
  if (draft.beneficial_owners_none === "yes") return null;
  const problems = ownerProblems(draft.beneficial_owners);
  const index = problems.rows.findIndex((problem) => problem !== null);
  const problem = index === -1 ? null : problems.rows[index];
  if (problem) return { problem, index };
  return problems.total ? { problem: "total", index: null } : null;
}

export function vatIdLooksUnusual(value: string): boolean {
  const compact = value.replace(/[\s.-]/g, "").toUpperCase();
  return compact !== "" && !/^[A-Z]{2}[A-Z0-9]{2,12}$/.test(compact);
}

export function splitIdentityDocuments<Document extends { register_extract?: boolean }>(
  documents: readonly Document[] | null | undefined,
): { identity: Document[]; extract: Document[] } {
  const all = documents ?? [];
  return {
    identity: all.filter((document) => document.register_extract !== true),
    extract: all.filter((document) => document.register_extract === true),
  };
}

export function ownersPayload(owners: readonly OwnerDraft[]): PayerBeneficialOwner[] {
  return owners.map((owner) => {
    const value = (field: Exclude<OwnerField, "share_percent" | "citizenships">) => collapse(owner[field]) || null;
    const citizenships = ownerCitizenships(owner.citizenships);
    return {
      first_name: value("first_name"),
      last_name: value("last_name"),
      date_of_birth: value("date_of_birth"),
      birth_place: value("birth_place"),
      ...(citizenships.length ? { citizenships } : {}),
      address_supplement: value("address_supplement"),
      street: value("street"),
      zip: value("zip"),
      city: value("city"),
      country: value("country"),
      share_percent: parseShare(owner.share_percent),
    };
  });
}

export type RejectedFields = Partial<Record<PayerField, string>>;

export type PatchContext = {
  payerType: PayerType;
  routeAsked: boolean;
};

export function sendsField(field: PayerField, context: PatchContext): boolean {
  if (isPaymentRouteField(field)) return context.routeAsked;
  return fieldOfPayerType(field, context.payerType);
}

export function answersPatch(
  saved: PayerDraft,
  draft: PayerDraft,
  context: PatchContext,
  rejected: RejectedFields = {},
): PayerAnswersPatch {
  const patch: PayerAnswersPatch = {};
  for (const field of PAYER_FIELDS) {
    if (!sendsField(field, context)) continue;
    const next = fieldValue(field, draft);
    if (next === fieldValue(field, saved)) continue;
    if (rejected[field] === next) continue;
    if (field === "beneficial_owners") {
      if (!ownersReady(draft.beneficial_owners)) continue;
      patch[field] = ownersPayload(draft.beneficial_owners);
    } else if (field === "citizenships" || field === "representative_citizenships" || field === "funds_sources") {
      patch[field] = [...draft[field]];
    } else if (field === "beneficial_owners_none") {
      patch[field] = next === "yes";
    } else if ((LEGAL_QUESTIONS as readonly string[]).includes(field) || field === "via_third_party") {
      patch[field] = next === "yes" ? true : next === "no" ? false : null;
    } else {
      patch[field] = next;
    }
  }
  return patch;
}

export function withRejectedField(rejected: RejectedFields, field: string, draft: PayerDraft): RejectedFields | null {
  if (!isPayerField(field)) return null;
  return { ...rejected, [field]: fieldValue(field, draft) };
}

export function stillRejected(rejected: RejectedFields, draft: PayerDraft): RejectedFields {
  const next: RejectedFields = {};
  for (const field of PAYER_FIELDS) {
    const value = rejected[field];
    if (value !== undefined && value === fieldValue(field, draft)) next[field] = value;
  }
  return next;
}

export function refusedField(code: string, body: Record<string, unknown>): string {
  if (typeof body.field === "string" && body.field) return body.field;
  return code === "id_document_expired" ? "id_valid_until" : "";
}

export function reconcileDraft(
  current: PayerDraft,
  snapshot: PayerDraft,
  previousSaved: PayerDraft,
  saved: PayerDraft,
  sentFields: readonly string[],
  rejected: RejectedFields = {},
): PayerDraft {
  let next: PayerDraft | null = null;
  for (const field of PAYER_FIELDS) {
    if (rejected[field] !== undefined) continue;
    const typed = fieldValue(field, snapshot);
    if (fieldValue(field, current) !== typed) continue;
    const stored = fieldValue(field, saved);
    const changed = sentFields.includes(field) ? stored !== typed : stored !== fieldValue(field, previousSaved);
    if (!changed || stored === typed) continue;
    next ??= { ...current };
    (next as Record<string, unknown>)[field] = saved[field];
  }
  return next ?? current;
}

export function refilledFields(sent: readonly string[], snapshot: PayerDraft, stored: PayerDraft): PayerField[] {
  return sent.filter(
    (field): field is PayerField => isPayerField(field) && fieldValue(field, snapshot) === "" && fieldValue(field, stored) !== "",
  );
}

export function keptEmpty(fields: Iterable<PayerField>, draft: PayerDraft): RejectedFields {
  const kept: RejectedFields = {};
  for (const field of fields) if (fieldValue(field, draft) === "") kept[field] = "";
  return kept;
}

export function withEmptiedKept(merged: PayerDraft, current: PayerDraft, fields: Iterable<PayerField>): PayerDraft {
  let next: PayerDraft | null = null;
  for (const field of fields) {
    if (fieldValue(field, current) !== "" || fieldValue(field, merged) === "") continue;
    next ??= { ...merged };
    (next as Record<string, unknown>)[field] = current[field];
  }
  return next ?? merged;
}

export function changedOnServer(saved: PayerDraft, incoming: PayerDraft): PayerField[] {
  return PAYER_FIELDS.filter((field) => fieldValue(field, saved) !== fieldValue(field, incoming));
}

export function withLegalAnswer(draft: PayerDraft, question: LegalQuestion, answer: string): PayerDraft {
  const next: PayerDraft = { ...draft, [question]: answer };
  if (answer !== "yes") next[LEGAL_DETAILS[question]] = "";
  return next;
}

export function withRelationshipKind(draft: PayerDraft, kind: string): PayerDraft {
  return { ...draft, relationship_kind: kind, relationship: kind === "other" ? draft.relationship : "" };
}

export function withFundsSource(
  draft: PayerDraft,
  source: FundsSource,
  chosen: boolean,
  options: readonly FundsSource[] = FUNDS_SOURCES,
): PayerDraft {
  const next = new Set(draft.funds_sources);
  if (chosen) next.add(source);
  else next.delete(source);
  return { ...draft, funds_sources: options.filter((item) => next.has(item)) };
}

export function withOwnersNone(draft: PayerDraft, none: boolean): PayerDraft {
  return { ...draft, beneficial_owners_none: none ? "yes" : "", beneficial_owners: none ? [] : draft.beneficial_owners };
}

export function withContactChannel(channels: readonly string[], channel: ContactChannel, chosen: boolean): string[] {
  const next = new Set(channels);
  if (chosen) next.add(channel);
  else next.delete(channel);
  return CONTACT_CHANNELS.filter((item) => next.has(item));
}

export const PAYER_STEPS = ["privacy", "details", "identity", "owners", "funds", "payment", "declarations", "summary"] as const;
export type PayerStep = (typeof PAYER_STEPS)[number];

export function payerSteps(payerType: PayerType, routeAsked: boolean): PayerStep[] {
  return PAYER_STEPS.filter((step) => {
    if (step === "owners") return isOrganisation(payerType);
    if (step === "payment") return routeAsked;
    return true;
  });
}

const PAYMENT_ROUTE_MISSING = [
  "payment_method",
  "payment_method_details",
  "account_country",
  "account_holder",
  "bank_name",
  "via_third_party",
  "via_third_party_details",
] as const;

const DECLARATIONS_MISSING = [
  "pep_self",
  "pep_self_details",
  "pep_related",
  "pep_related_details",
  "sanctions_links",
  "sanctions_links_details",
] as const;

export const ID_DOCUMENT_DATA_FIELDS = [
  "id_document_type",
  "id_document_number",
  "id_issuing_authority",
  "id_issuing_country",
  "id_issued_on",
  "id_valid_until",
] as const satisfies readonly PayerField[];

export function isIdDocumentDataField(field: string): boolean {
  return (ID_DOCUMENT_DATA_FIELDS as readonly string[]).includes(field);
}

const ID_MISSING = [
  "id_document_type",
  "id_document_number",
  "id_issuing_authority",
  "id_issuing_country",
  "id_issued_on",
  "id_valid_until",
  "id_document_upload",
] as const;

const FUNDS_MISSING = ["funds_sources", "funds_description", "funds_proof_upload"] as const;

export const PERSON_MISSING_ORDER: readonly string[] = [
  "privacy_ack",
  "first_name",
  "last_name",
  "date_of_birth",
  "birth_place",
  "birth_country",
  "citizenships",
  "street",
  "zip",
  "city",
  "country",
  ...ID_MISSING,
  "relationship_kind",
  "relationship",
  "occupation",
  ...FUNDS_MISSING,
  ...PAYMENT_ROUTE_MISSING,
  ...DECLARATIONS_MISSING,
];

export const ORGANISATION_MISSING_ORDER: readonly string[] = [
  "privacy_ack",
  "organisation_name",
  "legal_form",
  "street",
  "zip",
  "city",
  "country",
  "register_court",
  "register_number",
  "vat_id",
  "representative_first_name",
  "representative_last_name",
  ...ID_MISSING,
  "beneficial_owners",
  "relationship_kind",
  "relationship",
  "payment_reason",
  "industry",
  ...FUNDS_MISSING,
  ...PAYMENT_ROUTE_MISSING,
  ...DECLARATIONS_MISSING,
];

export function stepOfMissing(key: string): PayerStep {
  if (key === "privacy_ack") return "privacy";
  if ((ID_MISSING as readonly string[]).includes(key)) return "identity";
  if (key === "beneficial_owners" || key === "beneficial_owners_none") return "owners";
  if (["relationship_kind", "relationship", "occupation", "industry", "payment_reason", ...FUNDS_MISSING].includes(key)) return "funds";
  if ((PAYMENT_ROUTE_MISSING as readonly string[]).includes(key)) return "payment";
  if ((DECLARATIONS_MISSING as readonly string[]).includes(key)) return "declarations";
  if (isPayerField(key) || key === "email") return "details";
  return "summary";
}

export function sortMissing(missing: readonly string[], payerType: PayerType): string[] {
  const order = isOrganisation(payerType) ? ORGANISATION_MISSING_ORDER : PERSON_MISSING_ORDER;
  const unique = Array.from(new Set(missing));
  const rank = (key: string) => {
    const index = order.indexOf(key);
    return index === -1 ? order.length : index;
  };
  return unique
    .map((key, index) => ({ key, index }))
    .sort((a, b) => rank(a.key) - rank(b.key) || a.index - b.index)
    .map((item) => item.key);
}

export function requiredFields(payerType: PayerType): ReadonlySet<string> {
  const required = new Set(isOrganisation(payerType) ? ORGANISATION_MISSING_ORDER : PERSON_MISSING_ORDER);
  required.delete("id_issued_on");
  required.delete("vat_id");
  if (payerType !== "company") {
    required.delete("register_court");
    required.delete("register_number");
  }
  if (!beneficialOwnersRequired(payerType)) required.delete("beneficial_owners");
  return required;
}

export function occupationRequired(questionnaire: Pick<PayerQuestionnaire, "funds_required" | "missing_for_submit">): boolean {
  return questionnaire.funds_required !== false || (questionnaire.missing_for_submit ?? []).includes("occupation");
}

export function industryRequired(questionnaire: Pick<PayerQuestionnaire, "funds_required" | "missing_for_submit">): boolean {
  return questionnaire.funds_required !== false || (questionnaire.missing_for_submit ?? []).includes("industry");
}

export function beneficialOwnersRequired(payerType: PayerType): boolean {
  return payerType === "company" || payerType === "organisation";
}

export function missingByStep(
  missing: readonly string[],
  payerType: PayerType,
  steps: readonly PayerStep[],
): { step: PayerStep; keys: string[] }[] {
  const stepSet = new Set(steps);
  const groups = new Map<PayerStep, string[]>();
  for (const key of sortMissing(missing, payerType)) {
    const own = stepOfMissing(key);
    const step = stepSet.has(own) ? own : "summary";
    groups.set(step, [...(groups.get(step) ?? []), key]);
  }
  return [...steps, ...(stepSet.has("summary") ? [] : (["summary"] as PayerStep[]))]
    .filter((step) => groups.has(step))
    .map((step) => ({ step, keys: groups.get(step) ?? [] }));
}
