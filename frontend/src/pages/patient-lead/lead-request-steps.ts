import { HEALTH_CONSENT, INQUIRY_CONSENT, type LeadRequest } from "./lead-request-api";
import { isBillingField } from "./lead-request-billing-model";
import { followUpAnswered, followUpBeforeSubmit, followUpMissingAll, followUpShown } from "./lead-request-follow-up-model";
import { SUBMIT_FIELDS, changedSinceSubmit, consentGiven, identityDocumentsInStep } from "./lead-request-model";
import { isRecipientField } from "./lead-request-recipient-model";
import { representativeSubmitPart } from "./lead-request-representation-model";
import { disclosureDraft, disclosureProblem } from "./lead-trusted-persons-model";

export const STEP_IDS = [
  "person",
  "contact",
  "identity",
  "billing",
  "declarations",
  "follow_up",
  "disclosure",
  "documents",
  "services",
  "send",
] as const;

export type StepId = (typeof STEP_IDS)[number];

export const SECTION_ANCHORS = {
  representatives: "lead-request-section-representatives",
  payer: "lead-request-section-payer",
  paymentRoute: "lead-request-section-payment-route",
  ownDocument: "lead-request-section-own-document",
} as const;

export type SectionAnchor = (typeof SECTION_ANCHORS)[keyof typeof SECTION_ANCHORS];

export const SERVER_STEPS = ["person", "contact", "identity", "billing", "declarations"] as const;

export type FormStep = Exclude<StepId, "follow_up" | "send">;

const PERSON_KEYS: ReadonlySet<string> = new Set([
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
  "has_representative",
  "under_guardianship",
  "custody",
]);

const CONTACT_KEYS: ReadonlySet<string> = new Set([
  "address_supplement",
  "street_address",
  "zip_code",
  "city",
  "country",
  "habitual_residence_country",
  "phone",
  "primary_language",
  "contact_channels",
]);

const DECLARATION_KEYS: ReadonlySet<string> = new Set([
  "pep_self",
  "pep_related",
  "sanctions_links",
  "pep_self_details",
  "pep_related_details",
  "sanctions_links_details",
]);

export function stepOfField(field: string): FormStep {
  const person = representativeSubmitPart(field);
  if (person?.part === "id_upload" && (person.slot === "rep1" || person.slot === "rep2")) return "identity";
  if (PERSON_KEYS.has(field) || person) return "person";
  if (CONTACT_KEYS.has(field)) return "contact";
  if (field === "id_document_upload" || field.startsWith("id_")) return "identity";
  if (
    field.startsWith("payer_") ||
    field === "payment_background" ||
    isRecipientField(field) ||
    field === "has_insurance" ||
    field.startsWith("insurance_") ||
    isBillingField(field)
  ) {
    return "billing";
  }
  if (DECLARATION_KEYS.has(field)) return "declarations";
  if (field === "request_reason") return "documents";
  return "person";
}

const NON_BASE_INPUT_KEYS: ReadonlySet<string> = new Set([
  "former_names",
  "birth_place",
  "birth_country",
  "habitual_residence_country",
  "payment_background",
]);

export function hasBaseFormInput(field: string): boolean {
  if (NON_BASE_INPUT_KEYS.has(field)) return false;
  if (DECLARATION_KEYS.has(field)) return false;
  if (field.startsWith("id_") && field !== "id_document_upload") return false;
  return PERSON_KEYS.has(field) || CONTACT_KEYS.has(field) || Boolean(representativeSubmitPart(field)) ||
    field === "id_document_upload" || field === "request_reason" ||
    field.startsWith("payer_") || isRecipientField(field) || isBillingField(field) ||
    field === "has_insurance" || field.startsWith("insurance_");
}

export function visibleSteps(request: Pick<LeadRequest, "follow_up" | "submitted_at" | "service_preferences">): StepId[] {
  return STEP_IDS.filter(
    (step) => step !== "contact" && step !== "declarations" && (step !== "follow_up" || followUpShown(request))
      && (step !== "services" || request.service_preferences !== undefined),
  );
}

const FORM_ORDER = new Map<string, number>((SUBMIT_FIELDS as readonly string[]).map((field, index) => [field, index]));

function byFormOrder(keys: string[]): string[] {
  return [...keys].sort((left, right) => (FORM_ORDER.get(left) ?? Infinity) - (FORM_ORDER.get(right) ?? Infinity));
}

export function refusedIdentityUploadKeys(
  request: Pick<LeadRequest, "follow_up"> & Partial<Pick<LeadRequest, "identity_documents" | "representation">>,
): string[] {
  if (!request.follow_up?.refused_identity_documents?.length) return [];
  const keys: string[] = [];
  if (identityDocumentsInStep(request, request.identity_documents ?? []).refused.length > 0) keys.push("id_document_upload");
  for (const person of request.representation?.representatives ?? []) {
    if (!person.slot) continue;
    if (identityDocumentsInStep(request, person.identity_documents ?? [], person.id).refused.length > 0) {
      keys.push(`${person.slot}_id_upload`);
    }
  }
  return keys;
}

export function missingByStep(
  request: Pick<LeadRequest, "progress" | "follow_up"> & Partial<Pick<LeadRequest, "identity_documents" | "representation">>,
): Record<StepId, string[]> {
  const result = Object.fromEntries(STEP_IDS.map((step) => [step, [] as string[]])) as Record<StepId, string[]>;
  const server = request.progress.missing_by_step;
  const placed = new Set<string>();
  if (server) {
    for (const step of STEP_IDS) {
      if (step === "follow_up" || step === "send") continue;
      for (const key of server[step] ?? []) {
        if (placed.has(key)) continue;
        placed.add(key);
        result[step].push(key);
      }
    }
  }
  for (const key of [...request.progress.missing_for_submit, ...refusedIdentityUploadKeys(request)]) {
    if (placed.has(key)) continue;
    placed.add(key);
    result[stepOfField(key)].push(key);
  }
  result.person = [...result.person, ...result.contact];
  result.contact = [];
  for (const step of STEP_IDS) result[step] = byFormOrder(result[step]);
  result.follow_up = followUpMissingAll(request).map(({ block, key }) => `${block}:${key}`);
  return result;
}

export function inquiryConsentMissing(request: Pick<LeadRequest, "consents"> & Partial<Pick<LeadRequest, "submitted_at">>): boolean {
  return !request.submitted_at && !consentGiven(request, INQUIRY_CONSENT);
}

export function healthConsentMissing(request: Pick<LeadRequest, "consents"> & Partial<Pick<LeadRequest, "submitted_at">>): boolean {
  return !request.submitted_at && !consentGiven(request, HEALTH_CONSENT);
}

export function closedByHealthConsent(
  request: Pick<LeadRequest, "consents" | "follow_up" | "submitted_at" | "service_preferences">,
  step: StepId,
): boolean {
  if (!healthConsentMissing(request)) return false;
  const order = visibleSteps(request);
  const documents = order.indexOf("documents");
  return documents >= 0 && order.indexOf(step) > documents;
}

export function stepMissingCount(
  request: Pick<LeadRequest, "progress" | "follow_up" | "consents"> & Partial<Pick<LeadRequest, "submitted_at">>,
  step: StepId,
  missing: Record<StepId, string[]> = missingByStep(request),
): number {
  const consent = step === "person" && inquiryConsentMissing(request) ? 1 : 0;
  const health = step === "documents" && healthConsentMissing(request) ? 1 : 0;
  return missing[step].length + consent + health;
}

export function stepMissingKeys(
  request: Pick<LeadRequest, "progress" | "follow_up" | "consents"> & Partial<Pick<LeadRequest, "submitted_at">>,
  step: StepId,
  missing: Record<StepId, string[]> = missingByStep(request),
): string[] {
  if (step === "person" && inquiryConsentMissing(request)) return [...missing[step], "inquiry_consent"];
  if (step === "documents" && healthConsentMissing(request)) return ["health_consent", ...missing[step]];
  return [...missing[step]];
}

export function nextIsStrict({ staff, submitted }: { staff: boolean; submitted: boolean }): boolean {
  return !staff && !submitted;
}

export function stepReadOnly(
  request: Pick<LeadRequest, "follow_up"> & Partial<Pick<LeadRequest, "submitted_at" | "identity_documents" | "representation">>,
  step: StepId,
): boolean {
  if (!request.submitted_at || step === "follow_up") return false;
  return !(step === "identity" && refusedIdentityUploadKeys(request).length > 0);
}

export function nextHoldKeys(
  request: Pick<LeadRequest, "progress" | "follow_up" | "consents"> & Partial<Pick<LeadRequest, "submitted_at">>,
  step: StepId,
  missing: Record<StepId, string[]> = missingByStep(request),
): string[] {
  return stepMissingKeys(request, step, missing).filter(
    (key) => step === "follow_up" || key === "inquiry_consent" || key === "health_consent" || hasBaseFormInput(key),
  );
}

export function nextHeldByMissing(keys: readonly string[], warned: ReadonlySet<string> | null): boolean {
  if (keys.length === 0) return false;
  return !warned || keys.some((key) => !warned.has(key));
}

export function documentsTouched(
  request: Pick<LeadRequest, "consents" | "documents"> & Partial<Pick<LeadRequest, "identification">>,
): boolean {
  return (
    consentGiven(request, HEALTH_CONSENT) ||
    Boolean(request.identification?.request_reason?.trim()) ||
    request.documents.length > 0
  );
}

export function stepDone(
  request: Pick<LeadRequest, "progress" | "follow_up" | "consents" | "submitted_at" | "changed_since_submit" | "documents" | "disclosure" | "consent_form"> &
    Partial<Pick<LeadRequest, "identification" | "service_preferences">>,
  step: StepId,
  missing: Record<StepId, string[]> = missingByStep(request),
): boolean {
  if (step === "send") return Boolean(request.submitted_at) && !changedSinceSubmit(request);
  if (step === "services") {
    const value = request.service_preferences;
    return Boolean(value && (value.services.length || value.notes.trim() || value.program_date_from));
  }
  if (step === "disclosure") return Boolean(request.disclosure) && disclosureProblem(disclosureDraft(request)) === null;
  if (step === "follow_up") return followUpBeforeSubmit(request) ? followUpMissingAll(request).length === 0 : followUpAnswered(request);
  if (stepMissingCount(request, step, missing) > 0) return false;
  return step === "documents" ? documentsTouched(request) : true;
}

export function firstIncompleteStep(
  request: Pick<LeadRequest, "progress" | "follow_up" | "consents" | "submitted_at">,
): StepId | null {
  const missing = missingByStep(request);
  return visibleSteps(request).find((step) => step !== "send" && stepMissingCount(request, step, missing) > 0) ?? null;
}

export function initialStep(request: Pick<LeadRequest, "submitted_at" | "follow_up">): StepId {
  if (!request.submitted_at) return "person";
  if (followUpShown(request) && !followUpAnswered(request)) return "follow_up";
  return "send";
}
