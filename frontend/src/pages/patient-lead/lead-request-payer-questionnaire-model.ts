import type {
  LeadPayerAnswers,
  LeadPayerDocument,
  LeadPayerQuestionnaire,
  LeadPayerSignaturePackage,
  LeadRequestPayerQuestionnaireSummary,
  LeadRequest,
  LeadRequestFollowUp,
  PayerQuestionnairePatch,
} from "./lead-request-api";
import { followUpShown, fundsDescriptionRequired as fundsDescriptionRequiredFor, openFollowUpBlocks } from "./lead-request-follow-up-model";
import { SECTION_ANCHORS, type SectionAnchor, type StepId } from "./lead-request-steps";

export const FUNDS_SOURCES = [
  "employment",
  "business_income",
  "savings",
  "asset_sale",
  "inheritance_gift",
  "other",
] as const;

export type FundsSource = (typeof FUNDS_SOURCES)[number];

export const PAYER_LANGUAGES = ["de", "en", "ru"] as const;

export const PAYER_LEGAL_QUESTIONS = ["pep_self", "pep_related", "sanctions_links"] as const;

export type PayerLegalQuestion = (typeof PAYER_LEGAL_QUESTIONS)[number];

export const PAYER_LEGAL_DETAILS = {
  pep_self: "pep_self_details",
  pep_related: "pep_related_details",
  sanctions_links: "sanctions_links_details",
} as const satisfies Record<PayerLegalQuestion, keyof LeadPayerAnswers>;

export const PAYER_QUESTIONNAIRE_FIELDS = [
  "salutation",
  "former_names",
  "habitual_residence_country",
  "language",
  "occupation",
  "funds_sources",
  "funds_description",
  "pep_self",
  "pep_self_details",
  "pep_related",
  "pep_related_details",
  "sanctions_links",
  "sanctions_links_details",
] as const satisfies readonly (keyof LeadPayerAnswers)[];

export type PayerQuestionnaireField = (typeof PAYER_QUESTIONNAIRE_FIELDS)[number];

const ADDITIONAL_IDENTITY_BLOCKS: ReadonlySet<string> = new Set(["F", "H", "J", "K", "L"]);
const FUNDS_SOURCE_SET: ReadonlySet<string> = new Set(FUNDS_SOURCES);
const PAYER_QUESTIONNAIRE_FIELD_SET: ReadonlySet<string> = new Set(PAYER_QUESTIONNAIRE_FIELDS);

export function payerAdditionalIdentityNeeded(
  questionnaire: Pick<LeadPayerQuestionnaire, "answers" | "funds_proof_required">,
  followUp?: LeadRequestFollowUp | null,
  representativeId?: string,
): boolean {
  const answers = questionnaire.answers;
  return questionnaire.funds_proof_required
    || answers.pep_self === true || answers.pep_related === true || answers.sanctions_links === true
    || Boolean(followUp?.blocks.some((block) => ADDITIONAL_IDENTITY_BLOCKS.has(block)))
    || Boolean(representativeId && followUp?.representatives?.some((person) => person.id === representativeId));
}

export type PayerQuestionnaireDraft = {
  salutation: string;
  former_names: string;
  habitual_residence_country: string;
  language: string;
  occupation: string;
  funds_sources: string[];
  funds_description: string;
  pep_self: string;
  pep_self_details: string;
  pep_related: string;
  pep_related_details: string;
  sanctions_links: string;
  sanctions_links_details: string;
};

const MULTILINE: ReadonlySet<PayerQuestionnaireField> = new Set([
  "funds_description",
  "pep_self_details",
  "pep_related_details",
  "sanctions_links_details",
]);

const LEGAL: ReadonlySet<string> = new Set(PAYER_LEGAL_QUESTIONS);

function asRecord(value: unknown): Record<string, unknown> | null {
  return value && typeof value === "object" && !Array.isArray(value) ? (value as Record<string, unknown>) : null;
}

const textOrNull = (value: unknown) => (typeof value === "string" && value.trim() ? value : null);
const answerOrNull = (value: unknown) => (typeof value === "boolean" ? value : null);
const stringList = (value: unknown) =>
  Array.isArray(value) ? value.filter((item): item is string => typeof item === "string" && item.trim() !== "") : [];

function normalizeDocuments(value: unknown): LeadPayerDocument[] {
  if (!Array.isArray(value)) return [];
  return value.flatMap((item) => {
    const raw = asRecord(item);
    if (!raw || typeof raw.id !== "string" || !raw.id) return [];
    return [
      {
        id: raw.id,
        file_name: textOrNull(raw.file_name),
        size_bytes: typeof raw.size_bytes === "number" ? raw.size_bytes : null,
        mime_type: textOrNull(raw.mime_type),
        uploaded_at: textOrNull(raw.uploaded_at),
        reviewed: raw.reviewed === true,
        can_delete: raw.can_delete === true,
      },
    ];
  });
}

export function normalizeLeadPayerQuestionnaire(value: unknown): LeadPayerQuestionnaire | null {
  const raw = asRecord(value);
  const answers = asRecord(raw?.answers);
  if (!raw || !answers || !Array.isArray(raw.missing_for_submit)) return null;
  const privacy = asRecord(raw.privacy) ?? {};
  return {
    state: textOrNull(raw.state),
    email: textOrNull(raw.email),
    privacy: {
      acknowledged_at: textOrNull(privacy.acknowledged_at),
      text_version: textOrNull(privacy.text_version),
      contact_channels: stringList(privacy.contact_channels),
    },
    answers: {
      salutation: textOrNull(answers.salutation),
      former_names: textOrNull(answers.former_names),
      habitual_residence_country: textOrNull(answers.habitual_residence_country),
      language: textOrNull(answers.language),
      occupation: textOrNull(answers.occupation),
      funds_sources: stringList(answers.funds_sources),
      funds_description: textOrNull(answers.funds_description),
      pep_self: answerOrNull(answers.pep_self),
      pep_self_details: textOrNull(answers.pep_self_details),
      pep_related: answerOrNull(answers.pep_related),
      pep_related_details: textOrNull(answers.pep_related_details),
      sanctions_links: answerOrNull(answers.sanctions_links),
      sanctions_links_details: textOrNull(answers.sanctions_links_details),
    },
    funds_proof_documents: normalizeDocuments(raw.funds_proof_documents),
    funds_proof_required: raw.funds_proof_required === true,
    funds_required: raw.funds_required !== false,
    missing_for_submit: stringList(raw.missing_for_submit),
    declared_correct_at: textOrNull(raw.declared_correct_at),
    submitted_at: textOrNull(raw.submitted_at),
    ...("signature_package" in raw ? { signature_package: normalizePayerSignaturePackage(raw.signature_package) } : {}),
  };
}

export function normalizePayerSignaturePackage(value: unknown): LeadPayerSignaturePackage | null {
  const raw = asRecord(value);
  if (!raw) return null;
  const status =
    raw.status === "signed" ? "signed" : raw.status === "sent" || raw.status === "sending" || raw.status === "pending" ? "sent" : null;
  if (!status) return null;
  return { status, sent_at: textOrNull(raw.sent_at), signed_at: textOrNull(raw.signed_at) };
}

export function payerSignaturePackageOf(...sources: unknown[]): LeadPayerSignaturePackage | null {
  for (const source of sources) {
    const raw = asRecord(source);
    if (raw && "signature_package" in raw) return normalizePayerSignaturePackage(raw.signature_package);
  }
  return null;
}

export function payerQuestionnaireSummary(
  questionnaire: LeadPayerQuestionnaire,
  previous?: LeadRequestPayerQuestionnaireSummary | null,
): LeadRequestPayerQuestionnaireSummary {
  const signature =
    questionnaire.signature_package !== undefined ? questionnaire.signature_package : previous?.signature_package;
  return {
    available: true,
    submitted_at: questionnaire.submitted_at,
    missing_count: questionnaire.missing_for_submit.length,
    ...(signature !== undefined ? { signature_package: signature } : {}),
  };
}

const answerFrom = (value: boolean | null) => (value === null ? "" : value ? "yes" : "no");

function sortedSources(values: readonly string[]): string[] {
  const unique = new Set(values);
  const known = FUNDS_SOURCES.filter((source) => unique.has(source));
  const extra: string[] = [];
  for (const value of unique) {
    if (!FUNDS_SOURCE_SET.has(value)) extra.push(value);
  }
  return extra.length > 0 ? [...known, ...extra] : known;
}

export function draftFromPayerQuestionnaire(questionnaire: Pick<LeadPayerQuestionnaire, "answers"> | null | undefined): PayerQuestionnaireDraft {
  const answers = questionnaire?.answers;
  return {
    salutation: answers?.salutation ?? "",
    former_names: answers?.former_names ?? "",
    habitual_residence_country: answers?.habitual_residence_country ?? "",
    language: answers?.language ?? "",
    occupation: answers?.occupation ?? "",
    funds_sources: sortedSources(answers?.funds_sources ?? []),
    funds_description: answers?.funds_description ?? "",
    pep_self: answerFrom(answers?.pep_self ?? null),
    pep_self_details: answers?.pep_self_details ?? "",
    pep_related: answerFrom(answers?.pep_related ?? null),
    pep_related_details: answers?.pep_related_details ?? "",
    sanctions_links: answerFrom(answers?.sanctions_links ?? null),
    sanctions_links_details: answers?.sanctions_links_details ?? "",
  };
}

export function payerQuestionnaireValue(field: PayerQuestionnaireField, draft: PayerQuestionnaireDraft): string {
  if (field === "funds_sources") return sortedSources(draft.funds_sources).join(",");
  const value = draft[field].trim();
  return MULTILINE.has(field) ? value : value.replace(/\s+/g, " ");
}

export type RejectedPayerFields = Partial<Record<PayerQuestionnaireField, string>>;

export function payerQuestionnairePatch(
  saved: PayerQuestionnaireDraft,
  draft: PayerQuestionnaireDraft,
  rejected: RejectedPayerFields = {},
): PayerQuestionnairePatch {
  const patch: PayerQuestionnairePatch = {};
  for (const field of PAYER_QUESTIONNAIRE_FIELDS) {
    const next = payerQuestionnaireValue(field, draft);
    if (next === payerQuestionnaireValue(field, saved)) continue;
    if (rejected[field] === next) continue;
    if (field === "funds_sources") patch[field] = sortedSources(draft.funds_sources);
    else if (LEGAL.has(field)) patch[field] = next === "yes" ? true : next === "no" ? false : null;
    else patch[field] = next === "" ? null : next;
  }
  return patch;
}

export function withRejectedPayerField(
  rejected: RejectedPayerFields,
  field: string,
  draft: PayerQuestionnaireDraft,
): RejectedPayerFields | null {
  if (!PAYER_QUESTIONNAIRE_FIELD_SET.has(field)) return null;
  const key = field as PayerQuestionnaireField;
  return { ...rejected, [key]: payerQuestionnaireValue(key, draft) };
}

export function stillRejectedPayerFields(
  rejected: RejectedPayerFields,
  draft: PayerQuestionnaireDraft,
): RejectedPayerFields {
  const next: RejectedPayerFields = {};
  for (const field of PAYER_QUESTIONNAIRE_FIELDS) {
    if (rejected[field] !== undefined && rejected[field] === payerQuestionnaireValue(field, draft)) next[field] = rejected[field];
  }
  return next;
}

export function withRepresentativeLegalAnswers(
  draft: PayerQuestionnaireDraft,
  own: Partial<Record<PayerLegalQuestion, boolean | null>> | null | undefined,
): PayerQuestionnaireDraft {
  if (!own) return draft;
  let next = draft;
  for (const question of PAYER_LEGAL_QUESTIONS) {
    const answer = own[question];
    if (next[question] === "" && typeof answer === "boolean") next = { ...next, [question]: answer ? "yes" : "no" };
  }
  return next;
}

export function withPayerLegalAnswer(
  draft: PayerQuestionnaireDraft,
  question: PayerLegalQuestion,
  answer: string,
): PayerQuestionnaireDraft {
  const next: PayerQuestionnaireDraft = { ...draft, [question]: answer };
  if (answer !== "yes") next[PAYER_LEGAL_DETAILS[question]] = "";
  return next;
}

export function withFundsSource(draft: PayerQuestionnaireDraft, source: string, chosen: boolean): PayerQuestionnaireDraft {
  const rest = draft.funds_sources.filter((item) => item !== source);
  return { ...draft, funds_sources: sortedSources(chosen ? [...rest, source] : rest) };
}

export function fundsDescriptionRequired(draft: Pick<PayerQuestionnaireDraft, "funds_sources">): boolean {
  return fundsDescriptionRequiredFor(draft.funds_sources);
}

const REPRESENTATIVE_KEYS: ReadonlySet<string> = new Set([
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
  "phone",
  "id_document_type",
  "id_document_number",
  "id_issuing_authority",
  "id_issuing_country",
  "id_issued_on",
  "id_valid_until",
  "id_document_upload",
]);

const PAYER_BLOCK_KEYS: ReadonlySet<string> = new Set(["relationship_kind", "relationship"]);

const PAYMENT_ROUTE_KEYS: ReadonlySet<string> = new Set([
  "payment_method",
  "payment_method_details",
  "account_country",
  "account_holder",
  "bank_name",
  "via_third_party",
  "via_third_party_details",
]);

export type PayerMissingParts = {
  own: string[];
  representative: string[];
  payer: string[];
  paymentRoute: string[];
};

export function payerMissingParts(missing: readonly string[]): PayerMissingParts {
  const parts: PayerMissingParts = { own: [], representative: [], payer: [], paymentRoute: [] };
  for (const key of missing) {
    if (REPRESENTATIVE_KEYS.has(key)) parts.representative.push(key);
    else if (PAYER_BLOCK_KEYS.has(key)) parts.payer.push(key);
    else if (PAYMENT_ROUTE_KEYS.has(key)) parts.paymentRoute.push(key);
    else parts.own.push(key);
  }
  return parts;
}

export type PayerElsewhereTarget = { step: StepId; anchor: SectionAnchor };

export function payerElsewhereTarget(
  part: Exclude<keyof PayerMissingParts, "own">,
  request: Pick<LeadRequest, "follow_up" | "submitted_at"> & Partial<Pick<LeadRequest, "identification">>,
): PayerElsewhereTarget {
  if (part === "representative") return { step: "person", anchor: SECTION_ANCHORS.representatives };
  if (part === "payer") return { step: "billing", anchor: SECTION_ANCHORS.payer };
  const inFollowUp = followUpShown(request) && openFollowUpBlocks(request).includes("C");
  return { step: inFollowUp ? "follow_up" : "billing", anchor: SECTION_ANCHORS.paymentRoute };
}

export function payerNoticeAcknowledged(questionnaire: Pick<LeadPayerQuestionnaire, "privacy"> | null | undefined): boolean {
  return Boolean(questionnaire?.privacy.acknowledged_at);
}

export function payerQuestionnaireSubmitted(
  questionnaire: Pick<LeadPayerQuestionnaire, "submitted_at" | "state"> | null | undefined,
): boolean {
  return Boolean(questionnaire?.submitted_at) || questionnaire?.state === "submitted";
}

export function canSubmitPayerQuestionnaire(
  questionnaire: Pick<LeadPayerQuestionnaire, "missing_for_submit" | "submitted_at" | "state">,
  declared: boolean,
): boolean {
  return declared && questionnaire.missing_for_submit.length === 0 && !payerQuestionnaireSubmitted(questionnaire);
}
