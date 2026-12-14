import { ApiRequestError, apiFetch as request } from "@/lib/api";
import type { ConsentRecipientScope } from "@/lib/consent-recipient-scope";

export const LEAD_REQUEST_ACCESS_CHANGED = "gmed:lead-request-access-changed";
export const LEAD_REQUEST_SENT_REFUSED = "gmed:lead-request-sent-refused";
export const REQUEST_ALREADY_SENT = "request_already_sent";

export function refusedBecauseSent(error: unknown): boolean {
  return error instanceof ApiRequestError && error.status === 409
    && (error.code === REQUEST_ALREADY_SENT || error.body?.code === REQUEST_ALREADY_SENT);
}

async function apiFetch<T>(path: string, options?: Parameters<typeof request>[1]): Promise<T> {
  try {
    return await request<T>(path, options);
  } catch (error) {
    if (refusedBecauseSent(error)) window.dispatchEvent(new Event(LEAD_REQUEST_SENT_REFUSED));
    const gone = error instanceof ApiRequestError && error.status === 404 && /^\/me\/lead-requests\/[^/]+(\/|$)/.test(path);
    if (gone || (error instanceof ApiRequestError && (error.code === "lead_request_guardian_only" || error.body?.code === "lead_request_guardian_only"))) {
      window.dispatchEvent(new Event(LEAD_REQUEST_ACCESS_CHANGED));
    }
    throw error;
  }
}

export const HEALTH_CONSENT = "health_data_processing";
export const INQUIRY_CONSENT = "lead_inquiry_processing";

export type LeadRequestPersonalData = {
  first_name: string;
  middle_name: string | null;
  last_name: string;
  date_of_birth: string | null;
  legal_sex: string | null;
  citizenships: string[];
  address_supplement?: string | null;
  street_address: string | null;
  zip_code: string | null;
  city: string | null;
  country: string | null;
  phone: string | null;
  primary_language: string | null;
  has_insurance: boolean | null;
  insurance_type: string | null;
  insurance_provider: string | null;
  insurance_number: string | null;
  insurance_covers_germany: string | null;
};

export type PayerType = "person" | "company" | "organisation" | "insurance";

export type LeadRequestPayer = {
  payer_kind: "self" | "third_party" | "representative";
  payer_representative_id?: string | null;
  first_name: string | null;
  last_name: string | null;
  date_of_birth: string | null;
  address_supplement?: string | null;
  street: string | null;
  zip: string | null;
  city: string | null;
  country: string | null;
  citizenships: string[];
  relationship: string | null;
  email: string | null;
  phone: string | null;
  messenger?: string | null;
  acts_on_own_account?: boolean | null;
  beneficial_owner?: string | null;
  payer_type?: PayerType | null;
  organisation_name?: string | null;
  organisation_legal_form?: string | null;
  organisation_register_number?: string | null;
  organisation_contact_name?: string | null;
  relationship_kind?: string | null;
  contact_consent_at?: string | null;
  answered_by_payer?: boolean;
  cost_estimate_consent_at?: string | null;
};

export type LeadRequestPayerInput = {
  payer_kind: "self" | "third_party" | "representative";
  payer_representative_id?: string;
  first_name?: string;
  last_name?: string;
  date_of_birth?: string;
  address_supplement?: string;
  street?: string;
  zip?: string;
  city?: string;
  country?: string;
  citizenships?: string[];
  relationship?: string;
  email?: string;
  phone?: string;
  messenger?: string;
  acts_on_own_account?: boolean;
  beneficial_owner?: string;
  payer_type?: PayerType;
  organisation_name?: string;
  organisation_legal_form?: string;
  organisation_register_number?: string;
  organisation_contact_name?: string;
  relationship_kind?: string;
  contact_consent?: boolean;
};

export type PayerSelfTemplate = {
  representative_id?: string | null;
  first_name: string | null;
  last_name: string | null;
  date_of_birth: string | null;
  email: string | null;
  phone: string | null;
  citizenships?: string[] | null;
  address_supplement?: string | null;
  street?: string | null;
  zip?: string | null;
  city?: string | null;
  country?: string | null;
};

export type LeadRequestIdentification = {
  salutation: string | null;
  former_names: string | null;
  birth_place: string | null;
  birth_country: string | null;
  habitual_residence_country: string | null;
  contact_channels: string[];
  id_document_type?: string | null;
  id_document_number?: string | null;
  id_issuing_authority?: string | null;
  id_issuing_country?: string | null;
  id_issued_on?: string | null;
  id_valid_until?: string | null;
  pep_self: boolean | null;
  pep_related: boolean | null;
  sanctions_links: boolean | null;
  payment_background: string | null;
  relationship_since?: string | null;
  residence_since?: string | null;
  other_residences?: string | null;
  former_citizenships?: string[];
  stay_reason?: string | null;
  stay_reason_details?: string | null;
  pep_office?: string | null;
  pep_country?: string | null;
  pep_period?: string | null;
  pep_relationship?: string | null;
  pep_wealth_origin?: string | null;
  sanctions_link_name?: string | null;
  sanctions_link_kind?: string | null;
  sanctions_link_since_extent?: string | null;
  request_reason?: string | null;
  declared_correct_at: string | null;
};

export type IdentificationPatch = Partial<
  Record<Exclude<keyof LeadRequestIdentification, "declared_correct_at">, string | string[] | boolean | null>
>;

export type LeadRequestConsent = {
  type: string;
  version: string;
  texts: Record<string, string>;
  given_at: string | null;
  withdrawn_at?: string | null;
};

export type ConsentFormChoices = {
  agency_processing: boolean;
  doctors_to_agency: boolean;
  data_system: boolean;
  named_recipients: boolean;
  channel_email: boolean;
  channel_threema: boolean;
  channel_whatsapp: boolean;
  channel_telegram: boolean;
};

export const CONSENT_FORM_OPTIONS: readonly (keyof ConsentFormChoices)[] = [
  "agency_processing",
  "doctors_to_agency",
  "data_system",
  "named_recipients",
];

export const CONSENT_FORM_CHANNELS: readonly (keyof ConsentFormChoices)[] = [
  "channel_email",
  "channel_threema",
  "channel_whatsapp",
  "channel_telegram",
];

export const CONSENT_FORM_CORE: readonly (keyof ConsentFormChoices)[] = [
  "agency_processing",
  "doctors_to_agency",
  "data_system",
];

export function hasCoreConsents(choices: ConsentFormChoices): boolean {
  return CONSENT_FORM_CORE.every((key) => choices[key]);
}

export const NO_CONSENT_FORM_CHOICES: ConsentFormChoices = {
  agency_processing: false,
  doctors_to_agency: false,
  data_system: false,
  named_recipients: false,
  channel_email: false,
  channel_threema: false,
  channel_whatsapp: false,
  channel_telegram: false,
};

export const CONSENT_RECIPIENT_RELATIONS = ["spouse", "child", "relative", "friend", "family_doctor", "clinic", "other"] as const;
export type ConsentRecipientRelation = (typeof CONSENT_RECIPIENT_RELATIONS)[number];

export type ConsentRecipient = {
  name: string; relation: ConsentRecipientRelation;
  contact?: string | null;
  phone?: string | null;
  birth_date?: string | null;
  citizenships?: string[] | null;
  scope?: string | null;
  scope_codes?: ConsentRecipientScope[] | null;
};

export type TrustedPerson = ConsentRecipient;

export const DISCLOSURE_VERSION = "2026-10-14";
export type LeadDisclosure = {
  allow_disclosure: boolean;
  consent_given: boolean;
  version: string;
  language: string;
  chosen_at: string;
  chosen_by: string;
  access_kind: "self" | "guardian";
  company_name: string;
  consent_text?: string;
  chosen_by_name?: string | null;
};
export type LeadDisclosureInput = {
  persons: (Omit<ConsentRecipient, "scope" | "scope_codes"> & { scope_codes: ConsentRecipientScope[] })[];
  allow_disclosure: boolean;
  consent_given: boolean;
  version: typeof DISCLOSURE_VERSION;
  language: "de" | "en" | "uk" | "ru";
};

export const MAX_CONSENT_RECIPIENTS = 5;
export const CONSENT_RECIPIENTS_REQUIRED = "consent_recipients_required";
export const CONSENT_RECIPIENTS_INVALID = "consent_recipients_invalid";

export type LeadRequestConsentForm = {
  version: string;
  choices: ConsentFormChoices | null;
  recipients?: ConsentRecipient[];
  chosen_at: string | null;
  chosen_by_me?: boolean | null;
  chosen_by_staff?: boolean | null;
};

export type LeadRequestDocument = {
  id: string;
  file_name: string | null;
  size_bytes: number | null;
  mime_type: string | null;
  uploaded_at: string;
  uploaded_by_me: boolean;
  reviewed: boolean;
  can_delete: boolean;
  added_after_submit?: boolean;
  from_earlier_request?: boolean;
  from_other_request?: boolean;
  from_patient_record?: boolean;
};

export type RepresentativeSlot = "rep1" | "rep2" | "agent" | "guardian";

export type RepresentativeRole = "legal_representative" | "authorised_representative" | "legal_guardian";

export type Custody = "joint" | "sole_parent" | "guardian";

export type LeadRequestRepresentative = {
  id: string;
  slot: RepresentativeSlot | null;
  role: RepresentativeRole;
  relation: string | null;
  mine: boolean;
  email_locked: boolean;
  email_locked_reason?: "login" | "staff" | null;
  can_remove: boolean;
  identity_locked?: boolean;
  first_name: string | null;
  last_name: string | null;
  date_of_birth: string | null;
  birth_place: string | null;
  birth_country: string | null;
  citizenships: string[];
  address_supplement?: string | null;
  street: string | null;
  zip: string | null;
  city: string | null;
  country: string | null;
  email: string | null;
  phone: string | null;
  id_document_type?: string | null;
  id_document_number?: string | null;
  id_issuing_authority?: string | null;
  id_issuing_country?: string | null;
  id_issued_on?: string | null;
  id_valid_until?: string | null;
  id_data_by_staff?: boolean;
  identity_documents: LeadRequestDocument[];
  authority_documents: LeadRequestDocument[];
  country_questions?: Partial<RepresentativeCountryAnswers>;
};

export type LeadRequestRepresentation = {
  document_stage?: boolean;
  has_representative: boolean | null;
  under_guardianship: boolean | null;
  custody: Custody | null;
  custody_stated: boolean;
  custody_set_by_staff?: boolean;
  representatives: LeadRequestRepresentative[];
};

export type RepresentationPatch = {
  has_representative?: boolean | null;
  under_guardianship?: boolean | null;
  custody?: Custody;
};

export type RepresentativePatch = Partial<
  Record<
    Exclude<
      keyof LeadRequestRepresentative,
      | "id"
      | "slot"
      | "role"
      | "relation"
      | "mine"
      | "email_locked"
      | "email_locked_reason"
      | "can_remove"
      | "id_data_by_staff"
      | "citizenships"
      | "identity_documents"
      | "authority_documents"
      | "country_questions"
    >,
    string
  >
> & {
  citizenships?: string[];
  role?: RepresentativeRole;
  relation?: ParentRelation;
};

export const PARENT_RELATIONS = ["mother", "father"] as const;
export type ParentRelation = (typeof PARENT_RELATIONS)[number];

export type RepresentativeUploadKind = "identity" | "authority";

export type InvoiceTo = "self" | "payer" | "other";

export type PaymentMethod = "bank_transfer" | "card" | "cash" | "crypto" | "other";

export type PaymentRouteBy = "patient" | "guardian" | "payer";

export type LeadRequestBilling = {
  invoice_to: InvoiceTo | null;
  invoice_name: string | null;
  invoice_address_supplement?: string | null;
  invoice_street: string | null;
  invoice_zip: string | null;
  invoice_city: string | null;
  invoice_country: string | null;
  invoice_email: string | null;
  payer_declared: boolean;
  payment_route_by: PaymentRouteBy;
  payment_method: PaymentMethod | null;
  payment_method_details: string | null;
  account_country: string | null;
  account_holder: string | null;
  bank_name: string | null;
  via_third_party: boolean | null;
  via_third_party_details: string | null;
  account_holder_suggestion: string | null;
  via_third_party_kind?: "person" | "psp" | null;
  expected_total_eur?: number | string | null;
  invoice_recipient?: InvoiceRecipient | null;
  invoice_recipient_is_payer?: boolean | null;
  recipient?: LeadRequestRecipient | null;
};

export type InvoiceRecipient = "self" | "third_party";

export type RecipientType = "person" | "organisation";

export type LeadRequestRecipient = {
  representative_id?: string | null;
  type: RecipientType | null;
  name: string | null;
  first_name: string | null;
  last_name: string | null;
  organisation_name: string | null;
  legal_form: string | null;
  contact_name: string | null;
  address_supplement?: string | null;
  street: string | null;
  zip: string | null;
  city: string | null;
  country: string | null;
  email: string | null;
  phone: string | null;
  relationship_kind: string | null;
  relationship: string | null;
  payment_reason: string | null;
};

export type RecipientPatch = Partial<
  Record<
    | "invoice_recipient"
    | "recipient_representative_id"
    | "recipient_type"
    | "recipient_first_name"
    | "recipient_last_name"
    | "recipient_organisation_name"
    | "recipient_legal_form"
    | "recipient_contact_name"
    | "recipient_address_supplement"
    | "recipient_street"
    | "recipient_zip"
    | "recipient_city"
    | "recipient_country"
    | "recipient_email"
    | "recipient_phone"
    | "recipient_relationship_kind"
    | "recipient_relationship"
    | "recipient_payment_reason",
    string
  > & { invoice_recipient_is_payer: boolean | null }
>;

export type BillingExtrasPatch = {
  via_third_party_kind?: string | null;
  expected_total_eur?: number | null;
};

export type LeadRequestPayerQuestionnaireSummary = {
  available: boolean;
  submitted_at: string | null;
  missing_count: number;
  signature_package?: LeadPayerSignaturePackage | null;
};

export type LeadPayerSignaturePackage = {
  status: "sent" | "signed";
  sent_at: string | null;
  signed_at: string | null;
};

export type LeadPayerDocument = {
  id: string;
  file_name: string | null;
  size_bytes: number | null;
  mime_type: string | null;
  uploaded_at: string | null;
  reviewed: boolean;
  can_delete: boolean;
};

export type LeadPayerAnswers = {
  salutation: string | null;
  former_names: string | null;
  habitual_residence_country: string | null;
  language: string | null;
  occupation: string | null;
  funds_sources: string[];
  funds_description: string | null;
  pep_self: boolean | null;
  pep_self_details: string | null;
  pep_related: boolean | null;
  pep_related_details: string | null;
  sanctions_links: boolean | null;
  sanctions_links_details: string | null;
};

export type LeadPayerQuestionnaire = {
  state: string | null;
  email: string | null;
  privacy: { acknowledged_at: string | null; text_version: string | null; contact_channels: string[] };
  answers: LeadPayerAnswers;
  funds_proof_documents: LeadPayerDocument[];
  funds_proof_required: boolean;
  funds_required: boolean;
  missing_for_submit: string[];
  declared_correct_at: string | null;
  submitted_at: string | null;
  signature_package?: LeadPayerSignaturePackage | null;
};

export type PayerQuestionnairePatch = Partial<Record<keyof LeadPayerAnswers, string | string[] | boolean | null>>;

export type FollowUpBlock = "A" | "B" | "C" | "F" | "G" | "H" | "I" | "J" | "K" | "L" | "R";

export type RepresentativeCountryAnswers = {
  birth_place?: string | null;
  birth_country?: string | null;
  residence_since: string | null;
  stay_reason: string | null;
  stay_reason_details: string | null;
  pep_self: boolean | null;
  pep_related: boolean | null;
  sanctions_links: boolean | null;
  pep_office: string | null;
  pep_country: string | null;
  pep_period: string | null;
  pep_relationship: string | null;
  pep_wealth_origin: string | null;
  sanctions_link_name: string | null;
  sanctions_link_kind: string | null;
  sanctions_link_since_extent: string | null;
};

export type RepresentativeCountryQuestions = {
  id: string;
  name: string;
  fields: Partial<RepresentativeCountryAnswers>;
  country_questions: boolean;
  missing: string[];
};

export type RepresentativeCountryPatch = Partial<RepresentativeCountryAnswers>;

export type LeadRequestFollowUp = {
  representatives?: RepresentativeCountryQuestions[];
  before_submit?: boolean;
  changed_since_answer?: boolean;
  required: boolean;
  blocks: string[];
  missing: Record<string, string[]>;
  answered_at: string | null;
  requested_at?: string | null;
  answers?: Partial<ExtraAnswers>;
  funds_asked?: boolean;
  funds_source_options?: string[];
  funds_proof_documents?: LeadRequestDocument[];
  relationship_proof_documents?: LeadRequestDocument[];
  identity_documents?: LeadRequestDocument[];
  refused_identity_documents?: LeadRequestRefusedIdentityDocument[];
};

export type RefusedIdentityReason = "unreadable" | "expired";

export type LeadRequestRefusedIdentityDocument = {
  document_id: string;
  file_name: string | null;
  reason: RefusedIdentityReason;
  representative_id: string | null;
};

export type ExtraQuestionAsks = {
  payer_funds: boolean;
  funds: boolean;
  occupation: boolean;
  sector: boolean;
  funds_proof: boolean;
  payer_states_funds: boolean;
};

export type ExtraAnswers = {
  funds_source: string | null;
  funds_description: string | null;
  payer_funds_source: string | null;
  payer_funds_description: string | null;
  occupation: string | null;
  sector: string | null;
};

export type EnhancedDetailsPatch = Partial<Record<keyof ExtraAnswers, string>>;

export type BillingKey = Exclude<
  keyof LeadRequestBilling,
  | "payer_declared"
  | "payment_route_by"
  | "account_holder_suggestion"
  | "invoice_recipient"
  | "invoice_recipient_is_payer"
  | "recipient"
>;

export type BillingPatch = Partial<Record<BillingKey, string | boolean | null>>;

export type LeadServicePreferences = {
  services: string[];
  service_comments: Record<string, string>;
  program_date_from: string;
  notes: string;
};

export type LeadRequest = {
  lead_id: string;
  access_kind: "self" | "guardian" | "staff";
  created_at: string;
  personal_data: LeadRequestPersonalData;
  service_preferences?: LeadServicePreferences;
  progress: {
    filled: number;
    total: number;
    missing_for_submit: string[];
    missing_by_step?: Partial<Record<string, string[]>>;
  };
  payer?: LeadRequestPayer | null;
  payer_self_template?: PayerSelfTemplate | null;
  identification?: LeadRequestIdentification;
  identity_documents?: LeadRequestDocument[];
  representation?: LeadRequestRepresentation;
  billing?: LeadRequestBilling;
  payer_questionnaire?: LeadRequestPayerQuestionnaireSummary | null;
  follow_up?: LeadRequestFollowUp;
  review_notice?: boolean;
  minor: boolean;
  documents: LeadRequestDocument[];
  max_documents: number;
  documents_used?: number;
  consents: Record<string, LeadRequestConsent>;
  consent_form?: LeadRequestConsentForm;
  trusted_persons?: TrustedPerson[];
  disclosure?: LeadDisclosure | null;
  disclosure_company_name?: string | null;
  submitted_at: string | null;
  changed_since_submit?: boolean;
  retention_deadline_at: string | null;
};

export type PersonalDataPatch = Partial<Record<keyof LeadRequestPersonalData, string | string[]>>;

const base = (leadId: string) => `/me/lead-requests/${encodeURIComponent(leadId)}`;

export function saveLeadServices(leadId: string, patch: Partial<LeadServicePreferences>): Promise<LeadRequest> {
  return apiFetch<LeadRequest>(`${base(leadId)}/services`, {
    method: "POST",
    body: JSON.stringify(patch),
  });
}

export function fetchMyLeadRequest(leadId: string): Promise<LeadRequest> {
  return apiFetch<LeadRequest>(base(leadId), { forceFresh: true });
}

export async function fetchMyLeadRequests(): Promise<LeadRequest[]> {
  return (await fetchMyLeadRequestList()).requests;
}

export async function saveCabinetLanguage(lang: "de" | "ru" | "uk" | "en"): Promise<void> {
  await request("/me/profile", { method: "PUT", body: JSON.stringify({ preferred_language: lang }) });
}

export async function fetchMyLeadRequestList(): Promise<{
  requests: LeadRequest[];
  ownAccessClosed: boolean;
  guardianAccessEnded: boolean;
  guardianAccessEndedReason: string | null;
  requestArchived: boolean;
}> {
  const result = await apiFetch<{
    requests?: LeadRequest[];
    own_access_closed?: boolean;
    guardian_access_ended?: boolean;
    guardian_access_ended_reason?: string | null;
    request_archived?: boolean;
  }>("/me/lead-requests", {
    forceFresh: true,
  });
  const reason = result.guardian_access_ended_reason;
  return {
    requests: result.requests ?? [],
    ownAccessClosed: result.own_access_closed === true,
    guardianAccessEnded: result.guardian_access_ended === true,
    guardianAccessEndedReason: typeof reason === "string" && reason.trim() ? reason : null,
    requestArchived: result.request_archived === true,
  };
}

export const LEAD_REQUEST_GUARDIAN_ONLY = "lead_request_guardian_only";
export const CONSENT_CHOICE_BY_GUARDIAN = "consent_choice_by_guardian";

export function saveLeadPersonalData(leadId: string, patch: PersonalDataPatch): Promise<LeadRequest> {
  return apiFetch<LeadRequest>(`${base(leadId)}/personal-data`, {
    method: "POST",
    body: JSON.stringify(patch),
  });
}

export const PAYER_ANSWERED_BY_PAYER = "payer_answered_by_payer";

let payerContactConsentRecord: StaffConsentRecord | null = null;

export function rememberPayerContactConsentRecord(recorded: StaffConsentRecord | null): void {
  payerContactConsentRecord = recorded;
}

export const PAYER_REPLACEMENT_UNCONFIRMED = "payer_replacement_unconfirmed";

export async function saveLeadPayer(leadId: string, payer: LeadRequestPayerInput, replacementConfirmed = false): Promise<LeadRequest> {
  const recorded = payer.contact_consent === true ? payerContactConsentRecord : null;
  const answer = recorded
    ? {
      ...payer,
      contact_consent_recorded_how: recorded.how,
      contact_consent_recorded_note: recorded.note.trim().slice(0, STAFF_CONSENT_NOTE_MAX) || null,
    }
    : payer;
  const saved = await apiFetch<LeadRequest>(`${base(leadId)}/payer`, {
    method: "POST",
    body: JSON.stringify(replacementConfirmed ? { ...answer, payer_replacement_confirmed: true } : answer),
  });
  if (recorded && payerContactConsentRecord === recorded) payerContactConsentRecord = null;
  return saved;
}

export const NO_THIRD_PARTY_PAYER = "no_third_party_payer";

export function saveLeadPayerCostEstimateConsent(
  leadId: string,
  consent: boolean,
  recorded?: StaffConsentRecord | null,
): Promise<LeadRequest> {
  return apiFetch<LeadRequest>(`${base(leadId)}/payer/cost-estimate-consent`, {
    method: "POST",
    body: JSON.stringify({ consent, ...staffConsentRecordBody(consent ? recorded : null) }),
  });
}

export function saveLeadPayerContactConsent(leadId: string, recorded: StaffConsentRecord): Promise<LeadRequest> {
  return apiFetch<LeadRequest>(`${base(leadId)}/payer/contact-consent`, {
    method: "POST",
    body: JSON.stringify(staffConsentRecordBody(recorded)),
  });
}

export function saveLeadIdentification(leadId: string, patch: IdentificationPatch): Promise<LeadRequest> {
  return apiFetch<LeadRequest>(`${base(leadId)}/identification`, {
    method: "POST",
    body: JSON.stringify(patch),
  });
}

export function giveLeadConsent(
  leadId: string,
  purpose: string,
  version: string,
  language: string,
  recorded?: StaffConsentRecord | null,
): Promise<{ purpose: string; given_at: string; version: string }> {
  return apiFetch(`${base(leadId)}/consent`, {
    method: "POST",
    body: JSON.stringify({ purpose, version, language, ...staffConsentRecordBody(recorded) }),
  });
}

export const STAFF_CONSENT_CHANNELS = ["phone", "in_person", "email", "paper"] as const;
export type StaffConsentChannel = (typeof STAFF_CONSENT_CHANNELS)[number];
export type StaffConsentRecord = { how: StaffConsentChannel; note: string };
export const STAFF_CONSENT_NOTE_MAX = 500;

export function staffConsentRecordBody(
  recorded?: StaffConsentRecord | null,
): { recorded_how?: StaffConsentChannel; recorded_note?: string | null } {
  if (!recorded) return {};
  return { recorded_how: recorded.how, recorded_note: recorded.note.trim().slice(0, STAFF_CONSENT_NOTE_MAX) || null };
}

export function saveLeadConsentFormChoices(
  leadId: string,
  choices: ConsentFormChoices,
  version: string,
  language: string,
  recipients: ConsentRecipient[] = [],
  recorded?: StaffConsentRecord | null,
): Promise<LeadRequestConsentForm> {
  return apiFetch<LeadRequestConsentForm>(`${base(leadId)}/consent-choices`, {
    method: "POST",
    body: JSON.stringify({ choices, recipients, version, language, ...staffConsentRecordBody(recorded) }),
  });
}

export async function saveLeadConsentFormChoicesAndRefresh(
  ...args: Parameters<typeof saveLeadConsentFormChoices>
): Promise<LeadRequest> {
  await saveLeadConsentFormChoices(...args);
  return fetchMyLeadRequest(args[0]);
}

export function saveLeadTrustedPersons(
  leadId: string,
  disclosure: LeadDisclosureInput,
  recorded?: StaffConsentRecord | null,
): Promise<LeadRequest> {
  return apiFetch<LeadRequest>(`${base(leadId)}/trusted-persons`, {
    method: "POST",
    body: JSON.stringify({ ...disclosure, ...staffConsentRecordBody(recorded) }),
  });
}

export function revokeLeadConsent(leadId: string, purpose: string): Promise<{ revoked: boolean }> {
  return apiFetch(`${base(leadId)}/consent/revoke`, {
    method: "POST",
    body: JSON.stringify({ purpose }),
  });
}

export function uploadLeadDocument(leadId: string, file: File): Promise<LeadRequest> {
  const form = new FormData();
  form.append("file", file);
  return apiFetch<LeadRequest>(`${base(leadId)}/documents`, { method: "POST", body: form });
}

export function uploadLeadIdentityDocument(leadId: string, file: File): Promise<LeadRequest> {
  const form = new FormData();
  form.append("file", file);
  return apiFetch<LeadRequest>(`${base(leadId)}/identity-document`, { method: "POST", body: form });
}

export function saveLeadRepresentation(leadId: string, patch: RepresentationPatch): Promise<LeadRequest> {
  return apiFetch<LeadRequest>(`${base(leadId)}/representation`, {
    method: "POST",
    body: JSON.stringify(patch),
  });
}

const representative = (leadId: string, representativeId: string) =>
  `${base(leadId)}/representatives/${encodeURIComponent(representativeId)}`;

export function saveLeadRepresentative(
  leadId: string,
  representativeId: string,
  patch: RepresentativePatch,
): Promise<LeadRequest> {
  return apiFetch<LeadRequest>(representative(leadId, representativeId), {
    method: "POST",
    body: JSON.stringify(patch),
  });
}

export function saveRepresentativeCountryQuestions(
  leadId: string,
  representativeId: string,
  patch: RepresentativeCountryPatch,
): Promise<LeadRequest> {
  return apiFetch<LeadRequest>(`${representative(leadId, representativeId)}/country-questions`, {
    method: "POST",
    body: JSON.stringify(patch),
  });
}

export function removeLeadRepresentative(leadId: string, representativeId: string): Promise<LeadRequest> {
  return apiFetch<LeadRequest>(representative(leadId, representativeId), { method: "DELETE" });
}

export function uploadLeadRepresentativeDocument(
  leadId: string,
  representativeId: string,
  kind: RepresentativeUploadKind,
  file: File,
): Promise<LeadRequest> {
  const form = new FormData();
  form.append("file", file);
  return apiFetch<LeadRequest>(`${representative(leadId, representativeId)}/${kind}-document`, {
    method: "POST",
    body: form,
  });
}

export function saveLeadBilling(leadId: string, patch: BillingPatch): Promise<LeadRequest> {
  return apiFetch<LeadRequest>(`${base(leadId)}/billing`, {
    method: "POST",
    body: JSON.stringify(patch),
  });
}

export type RecipientExpected = { invoice_recipient: string | null; representative_id: string | null };

export function saveLeadInvoiceRecipient(
  leadId: string,
  patch: RecipientPatch,
  expected?: RecipientExpected,
  payerReplacementConfirmed = false,
): Promise<LeadRequest> {
  return apiFetch<LeadRequest>(`${base(leadId)}/billing`, {
    method: "POST",
    body: JSON.stringify({
      ...patch,
      ...(expected ? { recipient_expected: expected } : {}),
      ...(payerReplacementConfirmed ? { payer_replacement_confirmed: true } : {}),
    }),
  });
}

export function saveLeadBillingExtras(leadId: string, patch: BillingExtrasPatch): Promise<LeadRequest> {
  return apiFetch<LeadRequest>(`${base(leadId)}/billing`, {
    method: "POST",
    body: JSON.stringify(patch),
  });
}

export const PAYER_NOT_SELF = "payer_not_self";
export const PAYER_NOT_THIRD_PARTY = "payer_not_third_party";

export function saveLeadEnhancedDetails(leadId: string, patch: EnhancedDetailsPatch): Promise<LeadRequest> {
  return apiFetch<LeadRequest>(`${base(leadId)}/enhanced-details`, {
    method: "POST",
    body: JSON.stringify(patch),
  });
}

export function uploadLeadFundsProof(leadId: string, file: File): Promise<LeadRequest> {
  const form = new FormData();
  form.append("file", file);
  return apiFetch<LeadRequest>(`${base(leadId)}/funds-proof`, { method: "POST", body: form });
}

export function uploadLeadRelationshipProof(leadId: string, file: File): Promise<LeadRequest> {
  const form = new FormData();
  form.append("file", file);
  return apiFetch<LeadRequest>(`${base(leadId)}/relationship-proof`, { method: "POST", body: form });
}

export const FOLLOW_UP_INCOMPLETE = "follow_up_incomplete";

export function submitLeadFollowUp(
  leadId: string,
  recorded?: StaffConsentRecord | null,
): Promise<LeadRequest> {
  return apiFetch<LeadRequest>(`${base(leadId)}/follow-up/submit`, recorded
    ? { method: "POST", body: JSON.stringify(staffConsentRecordBody(recorded)) }
    : { method: "POST" });
}

export function withdrawLeadDocument(leadId: string, documentId: string): Promise<LeadRequest> {
  return apiFetch<LeadRequest>(`${base(leadId)}/documents/${encodeURIComponent(documentId)}`, {
    method: "DELETE",
  });
}

export function recognizeLeadIdentityDocument(leadId: string, documentId: string): Promise<unknown> {
  return apiFetch<unknown>(`${base(leadId)}/documents/${encodeURIComponent(documentId)}/identity-recognition`, {
    method: "POST",
    timeoutMs: 90_000,
  });
}

const payerQuestionnaire = (leadId: string) => `${base(leadId)}/payer-questionnaire`;

export function fetchLeadPayerQuestionnaire(leadId: string): Promise<unknown> {
  return apiFetch<unknown>(payerQuestionnaire(leadId), { forceFresh: true });
}

export function saveLeadPayerQuestionnaire(leadId: string, patch: PayerQuestionnairePatch): Promise<unknown> {
  return apiFetch<unknown>(payerQuestionnaire(leadId), { method: "POST", body: JSON.stringify(patch) });
}

export function acknowledgeLeadPayerNotice(leadId: string, contactChannels: string[]): Promise<unknown> {
  return apiFetch<unknown>(`${payerQuestionnaire(leadId)}/consent`, {
    method: "POST",
    body: JSON.stringify({ acknowledged: true, contact_channels: contactChannels }),
  });
}

export function uploadLeadPayerFundsProof(leadId: string, file: File): Promise<unknown> {
  const form = new FormData();
  form.append("file", file);
  return apiFetch<unknown>(`${payerQuestionnaire(leadId)}/funds-proof`, { method: "POST", body: form });
}

export function submitLeadPayerQuestionnaire(leadId: string): Promise<unknown> {
  return apiFetch<unknown>(`${payerQuestionnaire(leadId)}/submit`, {
    method: "POST",
    body: JSON.stringify({ declared_correct: true }),
  });
}

export function submitLeadRequest(
  leadId: string,
  declaredCorrect: boolean,
  recorded?: StaffConsentRecord | null,
): Promise<LeadRequest> {
  const body = { ...(declaredCorrect ? { declared_correct: true } : {}), ...staffConsentRecordBody(recorded) };
  return apiFetch<LeadRequest>(`${base(leadId)}/submit`, {
    method: "POST",
    ...(Object.keys(body).length ? { body: JSON.stringify(body) } : {}),
  });
}
