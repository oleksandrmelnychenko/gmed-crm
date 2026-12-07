import { ApiRequestError, apiFetch as request } from "@/lib/api";
import type { ConsentRecipientScope } from "@/lib/consent-recipient-scope";

export const LEAD_REQUEST_ACCESS_CHANGED = "gmed:lead-request-access-changed";
/**
 * A write was refused because the request is already with GMED (409 `request_already_sent`):
 * the page reads the request again, shows its sent state and never keeps the person on the step
 * for an entry that cannot be saved any more (QA 2026-11-10, A-1).
 */
export const LEAD_REQUEST_SENT_REFUSED = "gmed:lead-request-sent-refused";
export const REQUEST_ALREADY_SENT = "request_already_sent";

/** Whether the server refused a write because the request is sent. */
export function refusedBecauseSent(error: unknown): boolean {
  return error instanceof ApiRequestError && error.status === 409
    && (error.code === REQUEST_ALREADY_SENT || error.body?.code === REQUEST_ALREADY_SENT);
}

// Autosave handlers consume validation errors inside the write queue. Notify the
// cabinet at the API boundary so an access change also reaches those handlers.
async function apiFetch<T>(path: string, options?: Parameters<typeof request>[1]): Promise<T> {
  try {
    return await request<T>(path, options);
  } catch (error) {
    if (refusedBecauseSent(error)) window.dispatchEvent(new Event(LEAD_REQUEST_SENT_REFUSED));
    // A request that is gone for this login (404: the child came of age, staff
    // took it over) also reloads the list, instead of failing every save.
    const gone = error instanceof ApiRequestError && error.status === 404 && /^\/me\/lead-requests\/[^/]+(\/|$)/.test(path);
    if (gone || (error instanceof ApiRequestError && (error.code === "lead_request_guardian_only" || error.body?.code === "lead_request_guardian_only"))) {
      window.dispatchEvent(new Event(LEAD_REQUEST_ACCESS_CHANGED));
    }
    throw error;
  }
}

/** Consent to process the uploaded health documents (Art. 9 DSGVO), before the first upload. */
export const HEALTH_CONSENT = "health_data_processing";
/** Consent to process the entered data for the request, before "send to the manager". */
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
  /** The insurance block of wizard step 1 (owner request 2026-10-05). */
  has_insurance: boolean | null;
  insurance_type: string | null;
  insurance_provider: string | null;
  insurance_number: string | null;
  insurance_covers_germany: string | null;
};

/** What a third-party payer is: a natural person, or a company, organisation or insurer. */
export type PayerType = "person" | "company" | "organisation" | "insurance";

/**
 * Who pays, as stated in the cabinet (owner request 2026-10-05). A third
 * party is named with identity and citizenships; staff complete the rest.
 */
export type LeadRequestPayer = {
  /**
   * `representative`: a parent or legal representative of the minor pays
   * (owner decision 2026-10-19) — the contracting party, never a third
   * party. The server shows that parent with the representative's own data
   * (name, date of birth, address, citizenships, relationship `parent`).
   */
  payer_kind: "self" | "third_party" | "representative";
  /** The paying representative (trusted contact id), only with the kind `representative`. */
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
  /** Free text; with `relationship_kind` only for the kind `other`. */
  relationship: string | null;
  email: string | null;
  phone: string | null;
  /** WhatsApp / messenger number of a third party (2026-10-07); absent while none is stored. */
  messenger?: string | null;
  /**
   * Own economic interest (GwG): `null` until answered, absent on an older
   * server. On "no" the person in whose interest the patient acts is named.
   */
  acts_on_own_account?: boolean | null;
  beneficial_owner?: string | null;
  /**
   * The payer block of the owner spec, sections 5 and 6: what the third party
   * is (`null` for "I pay myself"), the name of a company, organisation or
   * insurer, the relationship from the list, and when the lead agreed that
   * GMED contacts the payer. All four are absent on an older server.
   */
  payer_type?: PayerType | null;
  organisation_name?: string | null;
  /**
   * The organisation mask (trigger flow, 2026-10-07): legal form, register
   * number and the contact person of a company, organisation or insurer.
   * `null` for a person; absent on an older server.
   */
  organisation_legal_form?: string | null;
  organisation_register_number?: string | null;
  organisation_contact_name?: string | null;
  /**
   * `spouse`, `parent`, `child`, `sibling`, `grandparent`, `relative`,
   * `employer`, `friend`, `business_partner` or `other`.
   */
  relationship_kind?: string | null;
  contact_consent_at?: string | null;
  /**
   * The payer answered on the own link (phase 3a): the cabinet shows only the
   * name, what the payer is, the relationship and the consent — every other
   * identity, address and contact key is `null` — and "who pays" is read-only
   * (`POST …/payer` answers 409 `payer_answered_by_payer`). Absent on an older
   * server.
   */
  answered_by_payer?: boolean;
  /**
   * When the lead agreed that GMED sends the third-party payer the cost
   * estimate (types of services and amounts only; contract phase 3b, 11).
   * Saved on its own (`saveLeadPayerCostEstimateConsent`), also while
   * `answered_by_payer` is true; cleared by the server with a change of the
   * payer. Absent on an older server, which does not ask for it.
   */
  cost_estimate_consent_at?: string | null;
};

/** What the cabinet sends: the whole answer, empty values left out. */
export type LeadRequestPayerInput = {
  payer_kind: "self" | "third_party" | "representative";
  /** With `representative`: which parent of the minor pays; nothing of the person is sent. */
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
  /** Always sent with a third party: `""` clears it. */
  messenger?: string;
  /** Left out until answered: the server then keeps the stored answer. */
  acts_on_own_account?: boolean;
  /** Sent with the answer "no" only. */
  beneficial_owner?: string;
  /** Sent with a third party to a server that knows the payer type. */
  payer_type?: PayerType;
  organisation_name?: string;
  /** The organisation mask; sent with a company, organisation or insurer only. */
  organisation_legal_form?: string;
  organisation_register_number?: string;
  organisation_contact_name?: string;
  relationship_kind?: string;
  /** `true` records the consent (the first time stays), `false` removes it. */
  contact_consent?: boolean;
};

/**
 * A parent's own data for the answer "I pay (as a parent)", taken from the
 * lead's trusted contact the login is linked to. A single-word name is the
 * last name: the first name is then empty. Citizenships and address come
 * from the parent's own representative data when the parent entered them;
 * an older server does not send these keys.
 */
export type PayerSelfTemplate = {
  /** The parent the answer "I pay (as a parent)" names (trusted contact id); absent on an older server. */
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

/**
 * The lead's own statements for the GwG identification sheet (owner spec
 * "Patientenformular", 2026-10-05). Everything is optional until the request
 * is sent. Since the trigger flow (2026-10-07) the identity document's data
 * are staff's (`id_*` are gone; a write answers 422 `staff_only`), the legal
 * questions are yes/no only, and the details of a "yes" are asked in the
 * follow-up blocks (F, B, H, J). Keys of the follow-up are absent on an older
 * server.
 */
export type LeadRequestIdentification = {
  /** `mr`, `ms` or `none`. */
  salutation: string | null;
  former_names: string | null;
  birth_place: string | null;
  birth_country: string | null;
  /** Only when it differs from the country of residence. */
  habitual_residence_country: string | null;
  /** Subset of `email`, `phone`, `messenger`. */
  contact_channels: string[];
  /**
   * The lead's own identity document as typed next to the scan (owner
   * 2026-11-10, optional): printed on the documents; staff check and correct
   * them in the wizard. `passport`, `id_card` or `residence_permit`.
   */
  id_document_type?: string | null;
  id_document_number?: string | null;
  id_issuing_authority?: string | null;
  /** ISO code. */
  id_issuing_country?: string | null;
  /** YYYY-MM-DD. */
  id_issued_on?: string | null;
  id_valid_until?: string | null;
  pep_self: boolean | null;
  pep_related: boolean | null;
  sanctions_links: boolean | null;
  /** Why another person pays (block B). */
  payment_background: string | null;
  /** Block B: since when the patient and the payer know each other (≤ 100). */
  relationship_since?: string | null;
  /** Block F: residence and citizenships. */
  residence_since?: string | null;
  other_residences?: string | null;
  /** ISO codes. */
  former_citizenships?: string[];
  /** `work`, `study`, `family` or `other`. */
  stay_reason?: string | null;
  stay_reason_details?: string | null;
  /** Block H: the public office (the patient's own "yes"). */
  pep_office?: string | null;
  /** ISO code. */
  pep_country?: string | null;
  pep_period?: string | null;
  pep_relationship?: string | null;
  pep_wealth_origin?: string | null;
  /** Block J: the link to a sanctioned person or company. */
  sanctions_link_name?: string | null;
  /** `family`, `business`, `ownership` or `other`. */
  sanctions_link_kind?: string | null;
  sanctions_link_since_extent?: string | null;
  /** "Grund der Anfrage" (owner 2026-10-07, 13.1): the lead's own words, ≤ 4000. */
  request_reason?: string | null;
  /** Set by the server when the request is sent with the confirmation. */
  declared_correct_at: string | null;
};

/** Only the changed keys: `""` clears a text, date or choice, `null` an answer. */
export type IdentificationPatch = Partial<
  Record<Exclude<keyof LeadRequestIdentification, "declared_correct_at">, string | string[] | boolean | null>
>;

export type LeadRequestConsent = {
  type: string;
  version: string;
  /** The exact text per language (de, ru, uk, en); what is shown is what is stored. */
  texts: Record<string, string>;
  given_at: string | null;
  /** When this login last withdrew the consent, while none is given; absent on an older server. */
  withdrawn_at?: string | null;
};

/**
 * The options of the consent form «Einverständniserklärung zur Datenübermittlung» (Anlage 1) the
 * person chooses in the cabinet (2026-10-12): the generated form ticks only these, and only with
 * such a choice GMED can send it for an electronic signature.
 */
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

/**
 * The three consents GMED's service runs on (QA 2026-10-12, A2-02): a choice without them is no
 * consent, so the cabinet saves a choice only with all three (the server answers 422
 * `consent_core_required` otherwise). Recipients and channels stay free.
 */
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

/** Who a named recipient (a trusted person) is to the person (owner 2026-10-12; `friend` 2026-10-14). */
export const CONSENT_RECIPIENT_RELATIONS = ["spouse", "child", "relative", "friend", "family_doctor", "clinic", "other"] as const;
export type ConsentRecipientRelation = (typeof CONSENT_RECIPIENT_RELATIONS)[number];

/**
 * A person or institution named for "named recipients": part of the choice, printed on the form
 * while that option is chosen; not sanctions-screened (owner 2026-10-12). Since 2026-10-14 the
 * list is the lead's trusted persons (own menu item of the cabinet, `TrustedPerson`).
 */
export type ConsentRecipient = {
  name: string; relation: ConsentRecipientRelation;
  /** Phone or e-mail of a person named before 2026-10-26: read-only, kept until the person is edited. */
  contact?: string | null;
  /** The phone number this person calls GMED from (owner 2026-10-26); required for a new or edited person. */
  phone?: string | null;
  /** The person's date of birth ("YYYY-MM-DD", owner 2026-10-26); never of an institution (family doctor, clinic). */
  birth_date?: string | null;
  /**
   * The person's citizenships as ISO codes, optional (client decision 2026-11-02: several may be
   * entered); never of an institution. Never sanctions-screened (owner decision 2026-10-12).
   */
  citizenships?: string[] | null;
  /** Free-text scope of persons named before 2026-10-19; shown as typed until codes are chosen. */
  scope?: string | null;
  /** The chosen scope (owner 2026-10-19); `["all"]` covers everything. */
  scope_codes?: ConsentRecipientScope[] | null;
};

/**
 * A trusted person of the cabinet (owner 2026-10-14): somebody GMED may tell about the person —
 * information only, never acting for the person. Same shape and rules as a recipient.
 */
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

/** At most this many recipients (the server answers 422 `consent_recipients_invalid` otherwise). */
export const MAX_CONSENT_RECIPIENTS = 5;
/** "Named recipients" ticked without anybody named. */
export const CONSENT_RECIPIENTS_REQUIRED = "consent_recipients_required";
export const CONSENT_RECIPIENTS_INVALID = "consent_recipients_invalid";

/** The person's saved choice; `choices` is null until they saved one. */
export type LeadRequestConsentForm = {
  version: string;
  choices: ConsentFormChoices | null;
  /** The named recipients of the saved choice; absent on an older server. */
  recipients?: ConsentRecipient[];
  chosen_at: string | null;
  /**
   * Whether this login saved the choice; `false` when the other parent or guardian did (QA
   * 2026-10-12, A3-01). `null` without a choice, absent on an older server.
   */
  chosen_by_me?: boolean | null;
  /** GMED recorded the choice for the client. */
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
  /** Added to the sent request («Dokumente nachreichen», owner 2026-10-26). */
  added_after_submit?: boolean;
  /** A repeat request: the checked copy of the same valid document from an earlier request (owner 2026-11-13). */
  from_earlier_request?: boolean;
  /** Reused from another active request of the same login (e.g. own request ↔ child's request). */
  from_other_request?: boolean;
  /** Reused from an existing patient record at GMED. */
  from_patient_record?: boolean;
};

/**
 * The place a person has in the form: the first and second legal
 * representative of a minor, an adult's representative, an adult's legal
 * guardian (Betreuer).
 */
export type RepresentativeSlot = "rep1" | "rep2" | "agent" | "guardian";

export type RepresentativeRole = "legal_representative" | "authorised_representative" | "legal_guardian";

/** Who represents a minor: both parents, one parent alone, or a guardian. */
export type Custody = "joint" | "sole_parent" | "guardian";

/** A person who acts for the lead, with the own identity document and uploads. */
export type LeadRequestRepresentative = {
  id: string;
  /** `null`: on file at GMED, but not asked for in the form (a second parent with sole custody). */
  slot: RepresentativeSlot | null;
  role: RepresentativeRole;
  relation: string | null;
  /** The person the caller's login was issued for. */
  mine: boolean;
  /** The e-mail is a sign-in address: only staff change it. */
  email_locked: boolean;
  /** Why: the sign-in address of a login, or the address GMED entered for a parent without a login (2026-10-23). */
  email_locked_reason?: "login" | "staff" | null;
  can_remove: boolean;
  /**
   * Name and date of birth are read-only here: another person's login, one
   * staff entered or whose files staff use. An older server does not say it:
   * then everybody but the caller counts as locked.
   */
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
  /** The data of this person's identity document, typed next to the copy (owner 2026-11-10). */
  id_document_type?: string | null;
  id_document_number?: string | null;
  id_issuing_authority?: string | null;
  id_issuing_country?: string | null;
  id_issued_on?: string | null;
  id_valid_until?: string | null;
  /** Staff saved the document's data in the wizard: read-only here. */
  id_data_by_staff?: boolean;
  /** Photos or scans of this person's identity document. */
  identity_documents: LeadRequestDocument[];
  /** Proof that this person may act: power of attorney, appointment, sole custody. */
  authority_documents: LeadRequestDocument[];
  /** The person's own answers about countries, PEP and sanctions (absent on an older server). */
  country_questions?: Partial<RepresentativeCountryAnswers>;
};

/**
 * Who acts for the lead (owner spec "Patientenformular", section 3). An adult
 * answers the two questions and `custody` is `null`; for a minor the answers
 * are `null` and `custody` is never `null` (not stated counts as `joint`).
 */
export type LeadRequestRepresentation = {
  /** Staff has requested the full representative details for contract preparation. */
  document_stage?: boolean;
  has_representative: boolean | null;
  under_guardianship: boolean | null;
  custody: Custody | null;
  custody_stated: boolean;
  /**
   * GMED staff stated the minor's custody (owner decision 2026-10-22): the
   * cabinet shows it as text and may not change it. Absent on an older server.
   */
  custody_set_by_staff?: boolean;
  representatives: LeadRequestRepresentative[];
};

/** Only the changed answers: the two questions of an adult, or the custody of a minor. */
export type RepresentationPatch = {
  has_representative?: boolean | null;
  under_guardianship?: boolean | null;
  custody?: Custody;
};

/**
 * Only the changed keys of a person: `""` clears a text, date or choice.
 * `role` goes with the first save of a person, which creates it.
 */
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
  /** A minor's parent is the mother or the father (owner 2026-10-30); the wizard reads it. */
  relation?: ParentRelation;
};

export const PARENT_RELATIONS = ["mother", "father"] as const;
export type ParentRelation = (typeof PARENT_RELATIONS)[number];

/** The two uploads of a representative: a copy of the identity document, and the proof of authority. */
export type RepresentativeUploadKind = "identity" | "authority";

/** Where the invoice goes: to the patient, to the declared payer, or to another address. */
export type InvoiceTo = "self" | "payer" | "other";

export type PaymentMethod = "bank_transfer" | "card" | "cash" | "crypto" | "other";

/**
 * Who answers how GMED's services are paid (contract phase 2, D6): the patient
 * (nobody else pays), the paying parent whose login fills in the request, or
 * the payer, whom GMED asks on its own — the cabinet then asks nothing.
 */
export type PaymentRouteBy = "patient" | "guardian" | "payer";

/**
 * Invoice recipient and payment route (owner spec "Patientenformular",
 * sections 7 and 8). Both live on the payer declaration; the server clears
 * what does not belong to the chosen answer. Absent on an older server.
 */
export type LeadRequestBilling = {
  invoice_to: InvoiceTo | null;
  /** The address the invoice goes to; only with `other`. */
  invoice_name: string | null;
  invoice_address_supplement?: string | null;
  invoice_street: string | null;
  invoice_zip: string | null;
  invoice_city: string | null;
  invoice_country: string | null;
  /** Only with `self` or `other`; the contact address is used when empty. */
  invoice_email: string | null;
  /** A third party is declared as payer: the answer `payer` is offered only then. */
  payer_declared: boolean;
  payment_route_by: PaymentRouteBy;
  payment_method: PaymentMethod | null;
  /** Only with the method `other`. */
  payment_method_details: string | null;
  /** The account the payment comes from; only with a bank transfer or a card. */
  account_country: string | null;
  account_holder: string | null;
  bank_name: string | null;
  /** The payment goes through a third person or a payment service provider. */
  via_third_party: boolean | null;
  via_third_party_details: string | null;
  /** The name of the person who pays, offered for the account holder; `null` for `payer`. */
  account_holder_suggestion: string | null;
  /**
   * Block C of the follow-up (trigger flow): through whom the payment goes
   * (`person` or `psp`, only with `via_third_party`), and the expected total
   * in EUR. Absent on an older server.
   */
  via_third_party_kind?: "person" | "psp" | null;
  expected_total_eur?: number | string | null;
  /**
   * Step 3 (owner spec 2026-10-11): who receives the invoice — the patient
   * side or a third party — and whether that recipient pays. Answered
   * before the payer; section 7 above is derived from them by the server.
   * Absent on an older server.
   */
  invoice_recipient?: InvoiceRecipient | null;
  invoice_recipient_is_payer?: boolean | null;
  /** A third-party recipient's data (all `null` for the patient side). */
  recipient?: LeadRequestRecipient | null;
};

/** "Кто является получателем счёта?": the patient side, or a third party. */
export type InvoiceRecipient = "self" | "third_party";

/** A third-party recipient: a natural person or an organisation. */
export type RecipientType = "person" | "organisation";

/** The data of a third-party invoice recipient as stored for step 3. */
export type LeadRequestRecipient = {
  representative_id?: string | null;
  type: RecipientType | null;
  /** "First Last" or the organisation's name, also of an older request's "another address". */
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
  /** The e-mail for invoices: the patient side's or the recipient's. */
  email: string | null;
  phone: string | null;
  relationship_kind: string | null;
  relationship: string | null;
  /** Why the invoice goes through an organisation that does not pay. */
  payment_reason: string | null;
};

/** The keys of step 3's recipient on the billing route; `""` clears a text, `null` an answer. */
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

/** What the block-C extras of the billing route take: `null` clears a value. */
export type BillingExtrasPatch = {
  via_third_party_kind?: string | null;
  expected_total_eur?: number | null;
};

/**
 * The paying parent's own questionnaire in short (contract phase 3a, 4.5):
 * sent only to the login of the parent who pays for the child; `null` (or
 * absent on an older server) for everybody else.
 */
export type LeadRequestPayerQuestionnaireSummary = {
  available: boolean;
  submitted_at: string | null;
  missing_count: number;
  /** The payer's signature package (phase 3b); absent on an older server. */
  signature_package?: LeadPayerSignaturePackage | null;
};

/**
 * Where the payer's signature package stands, as the payer and the paying
 * parent see it (contract phase 3b, 4.4 and 6.3): `sent` while the payer is
 * to sign, `signed` once it came back; `null` without such a package. No
 * titles, ids or request data.
 */
export type LeadPayerSignaturePackage = {
  status: "sent" | "signed";
  sent_at: string | null;
  signed_at: string | null;
};

/** An upload of the paying person (proof of the source of funds, identity document). */
export type LeadPayerDocument = {
  id: string;
  file_name: string | null;
  size_bytes: number | null;
  mime_type: string | null;
  uploaded_at: string | null;
  reviewed: boolean;
  can_delete: boolean;
};

/**
 * The answers of the paying person the cabinet reads (contract 3.5): the keys
 * the paying parent writes here, as the server holds them. Name, address and
 * identity document are the parent's representative data and stay there.
 */
export type LeadPayerAnswers = {
  salutation: string | null;
  former_names: string | null;
  habitual_residence_country: string | null;
  /** `de`, `en`, `uk` or `ru`. */
  language: string | null;
  occupation: string | null;
  /** Subset of the sources of funds. */
  funds_sources: string[];
  funds_description: string | null;
  pep_self: boolean | null;
  pep_self_details: string | null;
  pep_related: boolean | null;
  pep_related_details: string | null;
  sanctions_links: boolean | null;
  sanctions_links_details: string | null;
};

/** `GET /me/lead-requests/{lead_id}/payer-questionnaire`: the paying parent's questionnaire (contract 3.5). */
export type LeadPayerQuestionnaire = {
  /** `draft` or `submitted`. */
  state: string | null;
  email: string | null;
  privacy: { acknowledged_at: string | null; text_version: string | null; contact_channels: string[] };
  answers: LeadPayerAnswers;
  funds_proof_documents: LeadPayerDocument[];
  funds_proof_required: boolean;
  /** The source of funds is asked only by a trigger of the enhanced check (2026-10-19); an older server asks it. */
  funds_required: boolean;
  /** What is still missing for "send", in the order of the form (contract 3.5). */
  missing_for_submit: string[];
  declared_correct_at: string | null;
  submitted_at: string | null;
  /** The signature package, when the server sends it with the questionnaire; absent otherwise. */
  signature_package?: LeadPayerSignaturePackage | null;
};

/** Only the changed keys the paying parent may write; `null` clears a text, a choice or an answer. */
export type PayerQuestionnairePatch = Partial<Record<keyof LeadPayerAnswers, string | string[] | boolean | null>>;

/**
 * The follow-up blocks the cabinet asks (trigger flow, contract 3.1): A
 * funds, B relationship to the payer, C payment route, F residence and
 * citizenships, G representation, H public office, I identity document, J
 * links to sanctioned persons. D and E belong to the payer's own link.
 */
export type FollowUpBlock = "A" | "B" | "C" | "F" | "G" | "H" | "I" | "J" | "K" | "L" | "R";

/** Answers belong to the named contracting parent, separately from the child. */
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

/**
 * "Wir benötigen ergänzende Angaben" (contract 3.1): which blocks are open,
 * in letter order, and what each still misses; with the answers of block A
 * and the proofs of blocks A and B. The cabinet learns nothing else — never
 * why (no points, level, trigger or reason). Absent on an older server.
 */
export type LeadRequestFollowUp = {
  representatives?: RepresentativeCountryQuestions[];
  /** Live country-based questions available before the first submission. */
  before_submit?: boolean;
  changed_since_answer?: boolean;
  required: boolean;
  blocks: string[];
  missing: Record<string, string[]>;
  answered_at: string | null;
  /**
   * When GMED last asked for (more) details; `answered_at` is null again after
   * a renewed request. Absent on an older server.
   */
  requested_at?: string | null;
  /** Block A's answers as saved through `…/enhanced-details`. */
  answers?: Partial<ExtraAnswers>;
  /**
   * Block A asks the own source of funds and its proof (owner 2026-10-19:
   * only with the enhanced check or a staff request); `false` = profession
   * and sector only. Absent on an older server (then asked as before).
   */
  funds_asked?: boolean;
  /** The source list the server offers, in form order. */
  funds_source_options?: string[];
  /** Block A: the uploaded proofs of the own funds (bank statement, salary slip …). */
  funds_proof_documents?: LeadRequestDocument[];
  /** Block B: proofs of the relationship to the payer. */
  relationship_proof_documents?: LeadRequestDocument[];
  /**
   * Block I: the copies of the identity document that answer it — those
   * uploaded since GMED took the document's data down; an older copy is no
   * answer (QA 2026-10-10). Absent on an older server.
   */
  identity_documents?: LeadRequestDocument[];
  /**
   * The copies of an identity document GMED could not use, oldest first
   * (F-G4, QA 2026-10-25): the lead's own (`representative_id` null) and the
   * representatives'. A new copy of the same person replaces them; empty when none.
   */
  refused_identity_documents?: LeadRequestRefusedIdentityDocument[];
};

/** Why GMED could not use a copy: only about the document, never about the check. */
export type RefusedIdentityReason = "unreadable" | "expired";

export type LeadRequestRefusedIdentityDocument = {
  document_id: string;
  file_name: string | null;
  reason: RefusedIdentityReason;
  /** The representative whose copy it is; `null` for the lead's own. */
  representative_id: string | null;
};

/** Which questions of block A this login is asked (from who pays and what the server misses). */
export type ExtraQuestionAsks = {
  /** What the patient knows of the third party's funds. */
  payer_funds: boolean;
  /** The self-payer's own source of funds and its words. */
  funds: boolean;
  occupation: boolean;
  sector: boolean;
  /** The proofs of the own funds (at least one file). */
  funds_proof: boolean;
  /** A note: the paying person states its funds and proofs through the own link. */
  payer_states_funds: boolean;
};

/**
 * The answers of block A, saved through `…/enhanced-details`: one source
 * (`income`, `savings`, `asset_sale`, `inheritance_gift`, `other`) with the
 * words, profession and sector.
 */
export type ExtraAnswers = {
  funds_source: string | null;
  funds_description: string | null;
  payer_funds_source: string | null;
  payer_funds_description: string | null;
  occupation: string | null;
  sector: string | null;
};

/** Only the changed keys: `""` clears one. */
export type EnhancedDetailsPatch = Partial<Record<keyof ExtraAnswers, string>>;

/** The keys of the billing the cabinet writes: everything but what the server computes. */
export type BillingKey = Exclude<
  keyof LeadRequestBilling,
  | "payer_declared"
  | "payment_route_by"
  | "account_holder_suggestion"
  | "invoice_recipient"
  | "invoice_recipient_is_payer"
  | "recipient"
>;

/** Only the changed keys: `""` clears a text or a choice, `null` an answer. */
export type BillingPatch = Partial<Record<BillingKey, string | boolean | null>>;

/** The optional questionnaire shared with the staff service-history step. */
export type LeadServicePreferences = {
  services: string[];
  service_comments: Record<string, string>;
  program_date_from: string;
  notes: string;
};

/** One request (lead) the login fills in: its own or, as a parent, a child's. */
export type LeadRequest = {
  lead_id: string;
  /** `staff`: staff fill in the client's form from the wizard (owner decision 2026-10-29). */
  access_kind: "self" | "guardian" | "staff";
  created_at: string;
  personal_data: LeadRequestPersonalData;
  /** Programme and requested services, shared with the staff wizard; absent on older servers. */
  service_preferences?: LeadServicePreferences;
  progress: {
    filled: number;
    total: number;
    missing_for_submit: string[];
    /**
     * The same keys by the step of the cabinet they are answered in (contract
     * 3.1): `person`, `contact`, `identity`, `payer`, `billing`,
     * `declarations`. Absent on an older server: the cabinet then maps the keys itself.
     */
    missing_by_step?: Partial<Record<string, string[]>>;
  };
  /** `null` until the question is answered; absent on an older server. */
  payer?: LeadRequestPayer | null;
  /**
   * For a parent's login linked to a trusted contact of the lead; otherwise
   * `null`. Absent on a server that does not know the payer type yet.
   */
  payer_self_template?: PayerSelfTemplate | null;
  /** The statements for the identification; absent on an older server. */
  identification?: LeadRequestIdentification;
  /** Photos or scans of the identity document; never among `documents` (medical). */
  identity_documents?: LeadRequestDocument[];
  /** Who acts for the lead; absent on an older server. `minor` says which of the two blocks applies. */
  representation?: LeadRequestRepresentation;
  /** Invoice recipient and payment route; absent on an older server. */
  billing?: LeadRequestBilling;
  /** The paying parent's own questionnaire; set only for the parent who pays (phase 3a). */
  payer_questionnaire?: LeadRequestPayerQuestionnaireSummary | null;
  /** The follow-up blocks to answer; never why. Absent on an older server. */
  follow_up?: LeadRequestFollowUp;
  /**
   * True from sending until GMED sends the first document for signature, for
   * every request alike: "Ihre Angaben werden geprüft". Absent on an older server.
   */
  review_notice?: boolean;
  minor: boolean;
  documents: LeadRequestDocument[];
  max_documents: number;
  /** All active cabinet uploads, including identity and representative files. */
  documents_used?: number;
  consents: Record<string, LeadRequestConsent>;
  /** The person's own choice of the consent form options; absent on an older server. */
  consent_form?: LeadRequestConsentForm;
  /** The trusted persons of the menu item (2026-10-14); absent on an older server. */
  trusted_persons?: TrustedPerson[];
  /** Explicit disclosure decision; a legacy list is not an explicit consent. */
  disclosure?: LeadDisclosure | null;
  /** Configured agency name shown in the consent being granted now. */
  disclosure_company_name?: string | null;
  submitted_at: string | null;
  /** Data or documents changed after sending; absent on an older server. */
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

/**
 * Keeps the cabinet language on the account (owner decision 2026-10-24): the
 * e-mails to this person (sign-in data, deletion reminder) use it.
 */
export async function saveCabinetLanguage(lang: "de" | "ru" | "uk" | "en"): Promise<void> {
  await request("/me/profile", { method: "PUT", body: JSON.stringify({ preferred_language: lang }) });
}

/**
 * The requests of the login and whether it is the own login of a minor whose parents have access
 * (QA 2026-10-12, A3-01): such a login reaches no request; the cabinet then says, neutrally, that
 * the parents or the legal representative fill it in. `ownAccessClosed` is false on an older server.
 */
export async function fetchMyLeadRequestList(): Promise<{
  requests: LeadRequest[];
  ownAccessClosed: boolean;
  /** A parent's access reaches a request no more (QA 2026-10-23). */
  guardianAccessEnded: boolean;
  /**
   * Why it ended, as the server names it: `came_of_age`, `custody_changed`,
   * `contact_removed`, `relation_changed`, `revoked_by_staff` … (QA
   * 2026-10-24, B-2); null on an older server, which ended the access only
   * when the child came of age.
   */
  guardianAccessEndedReason: string | null;
  /** The login's only request was archived by GMED (QA 2026-11-30, A-18/B-2). */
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

/** The refusal of every request call of a minor's own login while the parents have access. */
export const LEAD_REQUEST_GUARDIAN_ONLY = "lead_request_guardian_only";
/** The refusal of a consent choice of a minor's own login: a parent or the guardian chooses. */
export const CONSENT_CHOICE_BY_GUARDIAN = "consent_choice_by_guardian";

export function saveLeadPersonalData(leadId: string, patch: PersonalDataPatch): Promise<LeadRequest> {
  return apiFetch<LeadRequest>(`${base(leadId)}/personal-data`, {
    method: "POST",
    body: JSON.stringify(patch),
  });
}

/** The refusal of "who pays" once the payer answered on the own link: only GMED changes the payer then. */
export const PAYER_ANSWERED_BY_PAYER = "payer_answered_by_payer";

/**
 * How the client gave the consent that GMED contacts the payer, as staff just recorded it in the
 * client's form (owner 2026-10-30). The box is ticked in a step whose answer saves on its own
 * later, so the record waits here for the next answer that carries the consent; the server needs
 * it only when the consent is newly recorded (422 `consent_recorded_how_required` otherwise).
 */
let payerContactConsentRecord: StaffConsentRecord | null = null;

export function rememberPayerContactConsentRecord(recorded: StaffConsentRecord | null): void {
  payerContactConsentRecord = recorded;
}

/**
 * The refusal of a save that would replace the third party on file as payer (named by the lead,
 * entered by staff, or answered on the payer's link or paper questionnaire) without the person's
 * confirmation (release QA 2026-11-11, F2). The confirmed save carries `payer_replacement_confirmed`.
 */
export const PAYER_REPLACEMENT_UNCONFIRMED = "payer_replacement_unconfirmed";

/**
 * Saves the answer "who pays"; 409 `payer_answered_by_payer` after the payer answered on the own
 * link, 409 `payer_replacement_unconfirmed` when another payer with answers, files or prepared
 * papers is on file and `replacementConfirmed` is not set.
 */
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

/** The refusal of the cost estimate consent when no third party pays (any more). */
export const NO_THIRD_PARTY_PAYER = "no_third_party_payer";

/**
 * The lead's consent that GMED sends the third-party payer the cost estimate
 * (contract phase 3b, 11.2): `true` records it (the first time stays), `false`
 * removes it. Saved at once and on its own, also while "who pays" is
 * read-only; 409 `no_third_party_payer` without a third party.
 */
export function saveLeadPayerCostEstimateConsent(
  leadId: string,
  consent: boolean,
  /** Staff record the consent the client gave them (owner 2026-10-29); a withdrawal carries none. */
  recorded?: StaffConsentRecord | null,
): Promise<LeadRequest> {
  return apiFetch<LeadRequest>(`${base(leadId)}/payer/cost-estimate-consent`, {
    method: "POST",
    body: JSON.stringify({ consent, ...staffConsentRecordBody(consent ? recorded : null) }),
  });
}

/**
 * Staff record the client's consent that GMED contacts the payer, with how the client gave it:
 * another payer named on a sent form drops it and the form stays locked (QA 2026-10-31).
 */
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
  /** Staff record a consent the client gave them (owner decision 2026-10-29): how, and a note. */
  recorded?: StaffConsentRecord | null,
): Promise<{ purpose: string; given_at: string; version: string }> {
  return apiFetch(`${base(leadId)}/consent`, {
    method: "POST",
    body: JSON.stringify({ purpose, version, language, ...staffConsentRecordBody(recorded) }),
  });
}

/** How the client gave a consent staff record (server: `STAFF_CONSENT_CHANNELS`). */
export const STAFF_CONSENT_CHANNELS = ["phone", "in_person", "email", "paper"] as const;
export type StaffConsentChannel = (typeof STAFF_CONSENT_CHANNELS)[number];
/** A consent staff record for the client (owner decision 2026-10-29): how it was given, and a note. */
export type StaffConsentRecord = { how: StaffConsentChannel; note: string };
/** The server keeps a note of a staff record up to this many characters. */
export const STAFF_CONSENT_NOTE_MAX = 500;

/**
 * The body fields of a consent staff record (`recorded_how`, `recorded_note`); nothing for the
 * client's own consent, so the cabinet sends exactly what it sent before. The server requires
 * `recorded_how` from staff (422 `consent_recorded_how_required`).
 */
export function staffConsentRecordBody(
  recorded?: StaffConsentRecord | null,
): { recorded_how?: StaffConsentChannel; recorded_note?: string | null } {
  if (!recorded) return {};
  return { recorded_how: recorded.how, recorded_note: recorded.note.trim().slice(0, STAFF_CONSENT_NOTE_MAX) || null };
}

/**
 * Saves the person's own choice of the consent form options (every save is a new record; the
 * newest counts). 409 `consent_version_outdated` when the texts changed meanwhile. Since
 * 2026-10-14 the cabinet sends no recipients: with "named recipients" the server takes the stored
 * trusted persons (422 `consent_recipients_required` while there are none).
 */
export function saveLeadConsentFormChoices(
  leadId: string,
  choices: ConsentFormChoices,
  version: string,
  language: string,
  recipients: ConsentRecipient[] = [],
  /** Staff record the client's choice (owner 2026-10-29): how the client gave it, and a note. */
  recorded?: StaffConsentRecord | null,
): Promise<LeadRequestConsentForm> {
  return apiFetch<LeadRequestConsentForm>(`${base(leadId)}/consent-choices`, {
    method: "POST",
    body: JSON.stringify({ choices, recipients, version, language, ...staffConsentRecordBody(recorded) }),
  });
}

/** Keep this whole operation in the write queue: the choice also changes submission state. */
export async function saveLeadConsentFormChoicesAndRefresh(
  ...args: Parameters<typeof saveLeadConsentFormChoices>
): Promise<LeadRequest> {
  await saveLeadConsentFormChoices(...args);
  return fetchMyLeadRequest(args[0]);
}

/**
 * Saves the explicit third-party disclosure decision, scoped recipients and consent receipt.
 * No sends an empty list; Yes requires at least one complete person and explicit consent.
 * Each successful save records the actor, language and current text version.
 */
export function saveLeadTrustedPersons(
  leadId: string,
  disclosure: LeadDisclosureInput,
  /** Staff record the client's decision (owner 2026-10-29): how the client gave it, and a note. */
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

/** A photo or scan of the identity document; the server needs the request consent first. */
export function uploadLeadIdentityDocument(leadId: string, file: File): Promise<LeadRequest> {
  const form = new FormData();
  form.append("file", file);
  return apiFetch<LeadRequest>(`${base(leadId)}/identity-document`, { method: "POST", body: form });
}

/** The answers about who acts for the lead; an answer taken back removes the person named for it. */
export function saveLeadRepresentation(leadId: string, patch: RepresentationPatch): Promise<LeadRequest> {
  return apiFetch<LeadRequest>(`${base(leadId)}/representation`, {
    method: "POST",
    body: JSON.stringify(patch),
  });
}

const representative = (leadId: string, representativeId: string) =>
  `${base(leadId)}/representatives/${encodeURIComponent(representativeId)}`;

/** Saves the changed keys of a representative; an id the server does not know creates the person. */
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

/** Autosaves only the named representative's additional answers. */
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

/** Removes a representative the cabinet created, with the uploads; the server refuses anybody else. */
export function removeLeadRepresentative(leadId: string, representativeId: string): Promise<LeadRequest> {
  return apiFetch<LeadRequest>(representative(leadId, representativeId), { method: "DELETE" });
}

/** An upload of a representative; like the lead's identity document it needs the request consent first. */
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

/**
 * Saves the changed keys of the invoice recipient and the payment route. The
 * server answers 422 `invalid_field` with the key it refuses, and 409
 * `payment_route_by_payer` when the payment route is the payer's to answer.
 */
export function saveLeadBilling(leadId: string, patch: BillingPatch): Promise<LeadRequest> {
  return apiFetch<LeadRequest>(`${base(leadId)}/billing`, {
    method: "POST",
    body: JSON.stringify(patch),
  });
}

/**
 * Step 3's invoice recipient on the billing route (owner spec 2026-10-11):
 * answered before anybody is named as payer, so no 409 `payer_not_declared`.
 */
/** The recipient the cabinet shows while it saves (QA 2026-11-03, F2). */
export type RecipientExpected = { invoice_recipient: string | null; representative_id: string | null };

/**
 * Saves the recipient; `expected` is the recipient the cabinet shows, so that
 * a tab opened before another parent was named is refused (409
 * `recipient_changed`) instead of writing onto that parent.
 */
export function saveLeadInvoiceRecipient(
  leadId: string,
  patch: RecipientPatch,
  expected?: RecipientExpected,
  /** The person confirmed that the recipient who pays replaces the third party on file as payer. */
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

/** Block C: through whom the payment goes and the expected total, on the billing route. */
export function saveLeadBillingExtras(leadId: string, patch: BillingExtrasPatch): Promise<LeadRequest> {
  return apiFetch<LeadRequest>(`${base(leadId)}/billing`, {
    method: "POST",
    body: JSON.stringify(patch),
  });
}

/** The refusal of the own source of funds when somebody else pays (any more). */
export const PAYER_NOT_SELF = "payer_not_self";
/** The refusal of the payer's funds when nobody else pays (any more). */
export const PAYER_NOT_THIRD_PARTY = "payer_not_third_party";

/**
 * Saves the changed keys of block A. The server answers 422
 * `invalid_field` with the key it refuses, and 409 `payer_not_self` /
 * `payer_not_third_party` / `payer_not_declared` when who pays changed.
 */
export function saveLeadEnhancedDetails(leadId: string, patch: EnhancedDetailsPatch): Promise<LeadRequest> {
  return apiFetch<LeadRequest>(`${base(leadId)}/enhanced-details`, {
    method: "POST",
    body: JSON.stringify(patch),
  });
}

/** A proof of the own funds; like the identity document it needs the request consent first. */
export function uploadLeadFundsProof(leadId: string, file: File): Promise<LeadRequest> {
  const form = new FormData();
  form.append("file", file);
  return apiFetch<LeadRequest>(`${base(leadId)}/funds-proof`, { method: "POST", body: form });
}

/** Block B: a proof of the relationship to the payer; needs the request consent first. */
export function uploadLeadRelationshipProof(leadId: string, file: File): Promise<LeadRequest> {
  const form = new FormData();
  form.append("file", file);
  return apiFetch<LeadRequest>(`${base(leadId)}/relationship-proof`, { method: "POST", body: form });
}

/** The refusal of "send the follow-up" while a block misses something; the body carries `missing`. */
export const FOLLOW_UP_INCOMPLETE = "follow_up_incomplete";

/**
 * Sends the answers of the follow-up blocks (contract 3.2). 422
 * `follow_up_incomplete` with `missing` (by block) while a block misses
 * something; otherwise the request with `follow_up.answered_at` set.
 */
export function submitLeadFollowUp(
  leadId: string,
  /** Staff send for the client saying how the client confirmed the answers (owner 2026-10-30). */
  recorded?: StaffConsentRecord | null,
): Promise<LeadRequest> {
  return apiFetch<LeadRequest>(`${base(leadId)}/follow-up/submit`, recorded
    ? { method: "POST", body: JSON.stringify(staffConsentRecordBody(recorded)) }
    : { method: "POST" });
}

/** Withdraws an own upload: a medical document, a copy of an identity document or a proof of authority. */
export function withdrawLeadDocument(leadId: string, documentId: string): Promise<LeadRequest> {
  return apiFetch<LeadRequest>(`${base(leadId)}/documents/${encodeURIComponent(documentId)}`, {
    method: "DELETE",
  });
}

/**
 * Has the machine readable zone of an own identity copy read. The answer is
 * a proposal for the form: nothing is stored by the reading.
 */
export function recognizeLeadIdentityDocument(leadId: string, documentId: string): Promise<unknown> {
  return apiFetch<unknown>(`${base(leadId)}/documents/${encodeURIComponent(documentId)}/identity-recognition`, {
    method: "POST",
    timeoutMs: 90_000,
  });
}

const payerQuestionnaire = (leadId: string) => `${base(leadId)}/payer-questionnaire`;

// The paying parent's own questionnaire (contract phase 3a, 5.2). Every call
// answers with the questionnaire (contract 3.5); the caller normalizes it,
// because the cabinet must not break on an answer of another shape.

export function fetchLeadPayerQuestionnaire(leadId: string): Promise<unknown> {
  return apiFetch<unknown>(payerQuestionnaire(leadId), { forceFresh: true });
}

/** Saves the changed keys; the server refuses a key the parent may not write (422 `invalid_field`). */
export function saveLeadPayerQuestionnaire(leadId: string, patch: PayerQuestionnairePatch): Promise<unknown> {
  return apiFetch<unknown>(payerQuestionnaire(leadId), { method: "POST", body: JSON.stringify(patch) });
}

/** The acknowledgement of the payer notice, with how the parent may be contacted; nothing is writable before it. */
export function acknowledgeLeadPayerNotice(leadId: string, contactChannels: string[]): Promise<unknown> {
  return apiFetch<unknown>(`${payerQuestionnaire(leadId)}/consent`, {
    method: "POST",
    body: JSON.stringify({ acknowledged: true, contact_channels: contactChannels }),
  });
}

/** A proof of the source of funds; withdrawn through `withdrawLeadDocument`. */
export function uploadLeadPayerFundsProof(leadId: string, file: File): Promise<unknown> {
  const form = new FormData();
  form.append("file", file);
  return apiFetch<unknown>(`${payerQuestionnaire(leadId)}/funds-proof`, { method: "POST", body: form });
}

/** Sends the questionnaire with the confirmation that it is complete and correct. */
export function submitLeadPayerQuestionnaire(leadId: string): Promise<unknown> {
  return apiFetch<unknown>(`${payerQuestionnaire(leadId)}/submit`, {
    method: "POST",
    body: JSON.stringify({ declared_correct: true }),
  });
}

/**
 * Sends the request. `declaredCorrect` is the confirmation that the statements
 * are complete and true; a server that knows the identification requires it.
 */
export function submitLeadRequest(
  leadId: string,
  declaredCorrect: boolean,
  /** Staff send for the client (owner 2026-10-29): how the client confirmed, and a note. */
  recorded?: StaffConsentRecord | null,
): Promise<LeadRequest> {
  const body = { ...(declaredCorrect ? { declared_correct: true } : {}), ...staffConsentRecordBody(recorded) };
  return apiFetch<LeadRequest>(`${base(leadId)}/submit`, {
    method: "POST",
    ...(Object.keys(body).length ? { body: JSON.stringify(body) } : {}),
  });
}
