/**
 * "Кто платит" — the payer declaration of a lead (owner decision 2026-10-03).
 *
 * Part of the compliance step (GwG): whether the patient pays or a third party
 * does, the beneficial owner, the source of funds and, for a third-party
 * payer, identity, residence and citizenships. A third-party payer signs a
 * Kostenübernahmeerklärung (Schuldbeitritt); GMED countersigns the contract and
 * the order only after the client and the payer (server-side gate).
 *
 * A third-party payer is a private person or a company, an organisation or an
 * insurer: those have a name and a seat instead of a personal identity.
 */
import { ApiRequestError } from "@/lib/api";
import { formatAppDate } from "@/lib/app-time-zone";
import { staffRecordedLabel } from "./lead-portal-consents";
import { normalizeCitizenships } from "@/components/ui/citizenship-multi-select";

import { normalizePayerPackageSummary, type PayerPackageSummary } from "../data/lead-payer-package-api";
import {
  normalizePayerIdentification,
  PAYER_PAPER_PATH_ID,
  payerNotIdentifiedHint,
  type PayerIdentificationStatus,
} from "./lead-payer-paper";

export type Tx = (ru: string, de: string) => string;

/**
 * `representative`: a minor's parent or legal representative pays (owner
 * decision 2026-10-19). That parent signs as the contracting party —
 * Auftraggeber in the own name for the patient (§ 328 BGB) — and is never a
 * third-party payer: no Kostenübernehmer, no Kostenübernahmeerklärung. The
 * declaration names the representative only by id; the person's data are
 * the representative block's.
 */
export type PayerKind = "self" | "third_party" | "representative";

/** A minor's parent or legal representative as the payer section shows it (read-only). */
export type PayerRepresentative = {
  id: string;
  slot: string | null;
  relation: string | null;
  /** A guardian (Vormund) rather than a parent. */
  guardian: boolean;
  name: string;
  first_name: string;
  last_name: string;
  date_of_birth: string | null;
  address_supplement?: string | null;
  street: string | null;
  zip: string | null;
  city: string | null;
  country: string | null;
  citizenships: string[];
  email: string | null;
  phone: string | null;
};

/** What a third-party payer is; every type but `person` is an organisation. */
export const PAYER_TYPES = ["person", "company", "organisation", "insurance"] as const;

export type PayerType = (typeof PAYER_TYPES)[number];

/** How the payer is related to the patient; `other` is described in free text. */
export const PAYER_RELATIONSHIP_KINDS = [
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

export type PayerRelationshipKind = (typeof PAYER_RELATIONSHIP_KINDS)[number];

export const SOURCE_OF_FUNDS = [
  "employment",
  "business_income",
  "savings",
  "asset_sale",
  "inheritance_gift",
  "other",
] as const;

export type SourceOfFunds = (typeof SOURCE_OF_FUNDS)[number];

export type PayerDeclaration = {
  payer_kind: PayerKind;
  /** The paying representative of a minor (kind `representative`); absent on an older server. */
  payer_representative_id?: string | null;
  acts_on_own_account: boolean;
  /** False until the lead cabinet or staff gave the answer; absent on an older server. */
  own_account_answered?: boolean;
  beneficial_owner_name: string | null;
  beneficial_owner_note: string | null;
  source_of_funds: SourceOfFunds | null;
  source_of_funds_description: string | null;
  source_of_funds_document_id: string | null;
  /**
   * The self-paying patient's source of funds — the one record of the
   * patient's funds (owner decision 2026-10-23): one choice of the stated
   * sources (income, savings, asset_sale, inheritance_gift, other) and the
   * description. The lead answers it in the cabinet; staff correct the same
   * record in the AML form. Absent on an older server.
   */
  self_funds_source?: string | null;
  self_funds_description?: string | null;
  /** Who wrote the patient's funds last: the lead (cabinet) or staff (AML form). */
  self_funds_entered_by?: "lead" | "staff" | null;
  /**
   * What the patient knows of a third party's funds ("soweit bekannt"): the
   * patient's statement, never the payer's declaration. Read-only.
   */
  payer_funds_source_stated?: string | null;
  payer_funds_description_stated?: string | null;
  /** Messenger / WhatsApp number of a third-party payer; absent on an older server. */
  messenger?: string | null;
  first_name: string | null;
  last_name: string | null;
  date_of_birth: string | null;
  place_of_birth: string | null;
  address_supplement?: string | null;
  street: string | null;
  zip: string | null;
  city: string | null;
  country: string | null;
  citizenships: string[];
  relationship: string | null;
  email: string | null;
  phone: string | null;
  payer_informed_at: string | null;
  payer_informed_by: string | null;
  /**
   * `link` when the payer accepted the privacy notice in its own payer link
   * (owner decision 2026-11-13; no staff member then); absent on an older
   * server, null when a person recorded it.
   */
  payer_informed_via?: "link" | null;
  /** Absent on an older server; a third party without a type is a person. */
  payer_type?: PayerType | null;
  /** Name of the company, organisation or insurer. */
  organisation_name?: string | null;
  relationship_kind?: PayerRelationshipKind | null;
  /** When the lead agreed that GMED contacts the payer; only the lead gives it. */
  contact_consent_at?: string | null;
  /**
   * When the lead agreed that GMED passes the cost estimate (service kinds
   * and amounts) on to the payer; only the lead gives it. Absent on an older
   * server.
   */
  cost_estimate_consent_at?: string | null;
  /** How staff recorded the two consents for the client (owner 2026-10-30); null for the client's own. */
  contact_consent_recorded_how?: string | null;
  contact_consent_recorded_note?: string | null;
  cost_estimate_consent_recorded_how?: string | null;
  cost_estimate_consent_recorded_note?: string | null;
  /**
   * Section 7 of the form (invoice recipient), answered by the lead in the
   * cabinet; absent on an older server. Staff do not edit it: the recipient
   * of an order or an invoice is changed there.
   */
  invoice_to?: InvoiceTo | null;
  invoice_name?: string | null;
  invoice_address_supplement?: string | null;
  invoice_street?: string | null;
  invoice_zip?: string | null;
  invoice_city?: string | null;
  invoice_country?: string | null;
  invoice_email?: string | null;
  /** The two staff fields of section 7; absent on an older server. */
  invoice_vat_id?: string | null;
  invoice_tax_number?: string | null;
  /**
   * An organisation's legal form and register number (Handelsregister-Nr.):
   * from the lead's cabinet or entered by staff (2026-10-22); absent on an
   * older server.
   */
  organisation_legal_form?: string | null;
  organisation_register_number?: string | null;
  /** The payer submitted its own answers through the payer link: the two fields above are locked. */
  organisation_details_locked?: boolean;
  /** Section 8 (payment route), answered by the payer; read in "Данные от пациента". */
  payment_method?: PaymentMethod | null;
  payment_method_details?: string | null;
  account_country?: string | null;
  account_holder?: string | null;
  bank_name?: string | null;
  via_third_party?: boolean | null;
  via_third_party_details?: string | null;
  /**
   * Who gave the route last: the payer (its link), staff (the wizard,
   * 2026-10-26) or the lead (the cabinet); null without a route, absent on
   * an older server.
   */
  payment_route_source?: "payer" | "staff" | "lead" | null;
  patient_id?: string | null;
  created_at?: string | null;
  updated_at?: string | null;
};

/** Where the invoice goes: to the patient, to the third-party payer, or to another address. */
export const INVOICE_TO_VALUES = ["self", "payer", "other"] as const;

export type InvoiceTo = (typeof INVOICE_TO_VALUES)[number];

export const PAYMENT_METHODS = ["bank_transfer", "card", "cash", "crypto", "other"] as const;

export type PaymentMethod = (typeof PAYMENT_METHODS)[number];

export type PayerDeclarationStatus = {
  complete: boolean;
  missing: string[];
  /**
   * One of the minor's legal representatives pays — named as such, or a
   * third-party row of before that names one: no separate cost assumption.
   */
  paying_parent?: boolean;
  /** The lead is a minor: the patient does not pay himself (2026-10-19). */
  minor?: boolean;
  /** The minor's current parents or legal representatives who can be named as payer. */
  representatives?: PayerRepresentative[];
  /** The representative who pays, with the data of the representative block; null otherwise. */
  payer_representative?: PayerRepresentative | null;
  /** The source of funds is required: a trigger of the enhanced check (2026-10-19); absent on an older server. */
  source_of_funds_required?: boolean;
  cost_assumption: {
    required: boolean;
    document_id: string | null;
    current: boolean;
    signed: boolean;
    signed_at: string | null;
  };
  order_id: string | null;
  order_number: string | null;
  client_signed_order: boolean;
  agency_signed_order: boolean;
  agency_may_sign: boolean;
  agency_blocking: string[];
  aml_countries: string[];
  /**
   * Whether the lead's consent to pass the contact on to the payer is needed:
   * false when the payer is a representative with an own cabinet login (a
   * parent who pays). Null on an older server (the consent line stays as before).
   */
  contact_consent_required?: boolean | null;
  /**
   * Whether the lead's consent to pass the cost estimate on to the payer is
   * needed (false for a paying parent with an own login). Absent on an older
   * server.
   */
  cost_estimate_consent_required?: boolean | null;
  /**
   * The payer's signature package (phase 3b); null while none is prepared,
   * absent on an older server.
   */
  payer_package?: PayerPackageSummary | null;
  /**
   * Whether a third-party payer must identify himself and how far he is
   * (link questionnaire or paper Selbstauskunft, and the identity document;
   * re-check V-A7). Null without a third-party payer of his own, absent on an
   * older server.
   */
  identification?: PayerIdentificationStatus | null;
};

/** Who wrote the funds of a person (server `lead_funds`). */
export type FundsEnteredBy = "lead" | "staff" | "payer";

/** The effective source of funds of one person (server `lead_funds::PersonFunds`). */
export type PersonFunds = {
  person: "patient" | "payer";
  sources: string[];
  description: string | null;
  entered_by: FundsEnteredBy | null;
  stated: boolean;
  /** The German line the documents print; null while nothing is stated. */
  text: string | null;
  proof_documents: { id: string; file_name: string | null; uploaded_at: string | null }[];
};

/**
 * One source of the source of funds per person (owner decision 2026-10-23):
 * the patient's record, the payer's sent statement (staff's entry until the
 * payer answers) and what the patient said of the payer's funds (context).
 */
export type LeadFunds = {
  payer_pays: boolean;
  relevant: "patient" | "payer";
  patient: PersonFunds;
  payer: PersonFunds | null;
  payer_stated_by_patient: PersonFunds | null;
  /**
   * Staff's earlier words on the payer's funds, printed on the enhanced
   * due-diligence PDF as "Angabe von GMED" until the payer answers; display
   * only, never the payer's data (owner 2026-10-23).
   */
  staff_note_before_payer?: string | null;
};

export type PayerDeclarationResponse = {
  declaration: PayerDeclaration | null;
  status: PayerDeclarationStatus;
  /** Absent on an older server; null without a declaration. */
  funds?: LeadFunds | null;
};

/** The funds of the person whose funds are asked (the payer when somebody else pays). */
export function relevantFunds(funds: LeadFunds | null | undefined): PersonFunds | null {
  if (!funds) return null;
  return funds.relevant === "payer" ? funds.payer : funds.patient;
}

function asRecord(value: unknown): Record<string, unknown> | null {
  return value && typeof value === "object" && !Array.isArray(value)
    ? value as Record<string, unknown>
    : null;
}

const stringList = (value: unknown) =>
  Array.isArray(value) ? value.filter((item): item is string => typeof item === "string") : [];

const textOrNull = (value: unknown) => (typeof value === "string" ? value : null);

/** A representative of the status, or `null` for anything else. */
export function normalizePayerRepresentative(value: unknown): PayerRepresentative | null {
  const record = asRecord(value);
  if (!record || typeof record.id !== "string") return null;
  return {
    id: record.id,
    slot: textOrNull(record.slot),
    relation: textOrNull(record.relation),
    guardian: record.guardian === true,
    name: typeof record.name === "string" ? record.name : "",
    first_name: typeof record.first_name === "string" ? record.first_name : "",
    last_name: typeof record.last_name === "string" ? record.last_name : "",
    date_of_birth: textOrNull(record.date_of_birth),
    address_supplement: textOrNull(record.address_supplement),
    street: textOrNull(record.street),
    zip: textOrNull(record.zip),
    city: textOrNull(record.city),
    country: textOrNull(record.country),
    citizenships: stringList(record.citizenships),
    email: textOrNull(record.email),
    phone: textOrNull(record.phone),
  };
}

function normalizePersonFunds(value: unknown): PersonFunds | null {
  const record = asRecord(value);
  if (!record) return null;
  const enteredBy = record.entered_by;
  return {
    person: record.person === "payer" ? "payer" : "patient",
    sources: stringList(record.sources),
    description: textOrNull(record.description),
    entered_by: enteredBy === "lead" || enteredBy === "staff" || enteredBy === "payer" ? enteredBy : null,
    stated: record.stated === true,
    text: textOrNull(record.text),
    proof_documents: Array.isArray(record.proof_documents)
      ? record.proof_documents.flatMap((item) => {
          const proof = asRecord(item);
          return proof && typeof proof.id === "string"
            ? [{ id: proof.id, file_name: textOrNull(proof.file_name), uploaded_at: textOrNull(proof.uploaded_at) }]
            : [];
        })
      : [],
  };
}

/**
 * `funds` of the payer declaration response (server `lead_funds::LeadFunds`):
 * the effective source of funds per person. The response was read without it,
 * so the AML form never showed the payer's own answer and asked staff for the
 * source again (QA 2026-11-10, C-F6). Null without a declaration.
 */
export function normalizeLeadFunds(value: unknown): LeadFunds | null {
  const record = asRecord(value);
  const patient = normalizePersonFunds(record?.patient);
  if (!record || !patient) return null;
  return {
    payer_pays: record.payer_pays === true,
    relevant: record.relevant === "payer" ? "payer" : "patient",
    patient,
    payer: normalizePersonFunds(record.payer),
    payer_stated_by_patient: normalizePersonFunds(record.payer_stated_by_patient),
    staff_note_before_payer: textOrNull(record.staff_note_before_payer),
  };
}

/**
 * The server response with every status field present; `null` for anything
 * that is not a payer declaration response (e.g. an unexpected proxy reply).
 */
export function normalizePayerDeclarationResponse(value: unknown): PayerDeclarationResponse | null {
  const record = asRecord(value);
  const status = asRecord(record?.status);
  if (!record || !status) return null;
  const costAssumption = asRecord(status.cost_assumption) ?? {};
  const declaration = asRecord(record.declaration);
  return {
    declaration: declaration
      ? {
          ...(declaration as unknown as PayerDeclaration),
          citizenships: stringList(declaration.citizenships),
        }
      : null,
    status: {
      complete: status.complete === true,
      missing: stringList(status.missing),
      paying_parent: status.paying_parent === true,
      minor: status.minor === true,
      representatives: Array.isArray(status.representatives)
        ? status.representatives
            .map(normalizePayerRepresentative)
            .filter((person): person is PayerRepresentative => person !== null)
        : [],
      payer_representative: normalizePayerRepresentative(status.payer_representative),
      source_of_funds_required: status.source_of_funds_required !== false,
      cost_assumption: {
        required: costAssumption.required === true,
        document_id: typeof costAssumption.document_id === "string" ? costAssumption.document_id : null,
        current: costAssumption.current === true,
        signed: costAssumption.signed === true,
        signed_at: typeof costAssumption.signed_at === "string" ? costAssumption.signed_at : null,
      },
      order_id: typeof status.order_id === "string" ? status.order_id : null,
      order_number: typeof status.order_number === "string" ? status.order_number : null,
      client_signed_order: status.client_signed_order === true,
      agency_signed_order: status.agency_signed_order === true,
      agency_may_sign: status.agency_may_sign === true,
      agency_blocking: stringList(status.agency_blocking),
      aml_countries: stringList(status.aml_countries),
      // The server sends it with the status and, when there is one, with the declaration.
      contact_consent_required:
        typeof status.contact_consent_required === "boolean"
          ? status.contact_consent_required
          : typeof declaration?.contact_consent_required === "boolean"
            ? declaration.contact_consent_required
            : null,
      // Keys of newer servers only where the server sent them (an absent key shows nothing).
      ...(typeof status.cost_estimate_consent_required === "boolean"
        ? { cost_estimate_consent_required: status.cost_estimate_consent_required }
        : typeof declaration?.cost_estimate_consent_required === "boolean"
          ? { cost_estimate_consent_required: declaration.cost_estimate_consent_required }
          : {}),
      ...(Object.hasOwn(status, "payer_package")
        ? { payer_package: normalizePayerPackageSummary(status.payer_package) }
        : {}),
      ...(Object.hasOwn(status, "identification")
        ? { identification: normalizePayerIdentification(status.identification) }
        : {}),
    },
    // Absent on an older server: the form then shows staff's own fields as before.
    ...(Object.hasOwn(record, "funds") ? { funds: normalizeLeadFunds(record.funds) } : {}),
  };
}

export type PayerDeclarationForm = {
  kind: PayerKind | "";
  /** The paying representative of a minor (kind `representative`): the trusted contact id. */
  representativeId: string;
  /**
   * The own-economic-interest answer; `null` while nobody (lead or staff)
   * answered it — the stored `acts_on_own_account` is then only the column
   * default and is neither shown as ticked nor sent back as an answer.
   */
  actsOnOwnAccount: boolean | null;
  beneficialOwnerName: string;
  beneficialOwnerNote: string;
  sourceOfFunds: SourceOfFunds | "";
  sourceOfFundsDescription: string;
  sourceOfFundsDocumentId: string;
  /**
   * The self-paying patient's funds (one choice of [`STATED_FUNDS_SOURCES`]
   * and the words): the lead's record, which staff correct in the AML form
   * (owner decision 2026-10-23).
   */
  selfFundsSource: string;
  selfFundsDescription: string;
  /**
   * Staff changed the patient's funds in this form: only then are the two
   * keys sent, so a save of another field never overwrites a newer answer of
   * the lead.
   */
  selfFundsTouched: boolean;
  firstName: string;
  lastName: string;
  birthDate: string;
  placeOfBirth: string;
  addressSupplement: string;
  street: string;
  zip: string;
  city: string;
  country: string;
  citizenships: string[];
  relationship: string;
  email: string;
  phone: string;
  /** Messenger / WhatsApp number of a third party. */
  messenger: string;
  /** Whether the server stores `messenger` (a loaded declaration carries the key). */
  messengerSupport: PayerTypeSupport;
  payerInformed: boolean;
  /** Only meaningful for a third party; a person unless stated otherwise. */
  payerType: PayerType;
  /** Name of the company, organisation or insurer. */
  organisationName: string;
  relationshipKind: PayerRelationshipKind | "";
  payerTypeSupport: PayerTypeSupport;
  /** USt-IdNr. and Steuernummer of the invoice recipient: the staff fields of section 7. */
  invoiceVatId: string;
  invoiceTaxNumber: string;
  /**
   * Whether the server stores the two fields: a loaded declaration carries
   * `invoice_vat_id` or, on an older server, does not — that server rejects
   * the unknown keys, so they are neither offered nor sent.
   */
  invoiceTaxSupport: PayerTypeSupport;
  /** An organisation's legal form and register number (staff may enter them, 2026-10-22). */
  organisationLegalForm: string;
  organisationRegisterNumber: string;
  /** Whether the server stores the two fields (a loaded declaration carries the keys). */
  organisationDetailsSupport: PayerTypeSupport;
  /** The payer submitted its own answers through the payer link: not editable, not sent. */
  organisationDetailsLocked: boolean;
};

/**
 * Whether the server stores the payer type, the organisation name and the
 * relationship kind. A loaded declaration tells: it carries `payer_type` or,
 * on an older server, does not — that server rejects the unknown keys, so
 * they are neither offered nor sent. Without a declaration it is unknown.
 */
export type PayerTypeSupport = "supported" | "unsupported" | "unknown";

export const EMPTY_PAYER_DECLARATION_FORM: PayerDeclarationForm = {
  kind: "",
  representativeId: "",
  actsOnOwnAccount: null,
  beneficialOwnerName: "",
  beneficialOwnerNote: "",
  sourceOfFunds: "",
  sourceOfFundsDescription: "",
  sourceOfFundsDocumentId: "",
  selfFundsSource: "",
  selfFundsDescription: "",
  selfFundsTouched: false,
  firstName: "",
  lastName: "",
  birthDate: "",
  placeOfBirth: "",
  addressSupplement: "",
  street: "",
  zip: "",
  city: "",
  country: "",
  citizenships: [],
  relationship: "",
  email: "",
  phone: "",
  messenger: "",
  messengerSupport: "unknown",
  payerInformed: false,
  payerType: "person",
  organisationName: "",
  relationshipKind: "",
  payerTypeSupport: "unknown",
  invoiceVatId: "",
  invoiceTaxNumber: "",
  invoiceTaxSupport: "unknown",
  organisationLegalForm: "",
  organisationRegisterNumber: "",
  organisationDetailsSupport: "unknown",
  organisationDetailsLocked: false,
};

function isSourceOfFunds(value: string | null | undefined): value is SourceOfFunds {
  return (SOURCE_OF_FUNDS as readonly string[]).includes(value ?? "");
}

function isPayerType(value: unknown): value is PayerType {
  return (PAYER_TYPES as readonly unknown[]).includes(value);
}

function isRelationshipKind(value: unknown): value is PayerRelationshipKind {
  return (PAYER_RELATIONSHIP_KINDS as readonly unknown[]).includes(value);
}

/**
 * What the third-party payer of a declaration is: `null` when the patient
 * pays (or nothing is declared), a person when no type is stored.
 */
export function declaredPayerType(
  declaration: Pick<PayerDeclaration, "payer_kind" | "payer_type"> | null | undefined,
): PayerType | null {
  if (declaration?.payer_kind !== "third_party") return null;
  return isPayerType(declaration.payer_type) ? declaration.payer_type : "person";
}

/** Whether the form describes a company, an organisation or an insurer. */
export function isOrganisationPayerForm(
  form: Pick<PayerDeclarationForm, "kind" | "payerType" | "payerTypeSupport">,
): boolean {
  return form.kind === "third_party"
    && form.payerTypeSupport !== "unsupported"
    && form.payerType !== "person";
}

/** How an organisation can be related to the patient (as the payer's link asks it). */
export const ORGANISATION_PAYER_RELATIONSHIP_KINDS = ["employer", "business_partner", "other"] as const satisfies readonly PayerRelationshipKind[];

/**
 * The relationships staff can choose for the payer: an organisation is no
 * spouse, parent or friend (live QA 2026-10-24) — the same choice as on the
 * payer's own link (`payer-link-model.ts` `relationshipKindsFor`).
 */
export function payerRelationshipKindsFor(
  form: Pick<PayerDeclarationForm, "kind" | "payerType" | "payerTypeSupport">,
): readonly PayerRelationshipKind[] {
  return isOrganisationPayerForm(form) ? ORGANISATION_PAYER_RELATIONSHIP_KINDS : PAYER_RELATIONSHIP_KINDS;
}

/**
 * Whether the free-text relationship is asked beside the kind: for "other",
 * and without a kind as long as there is a text — one staff typed before the
 * kinds existed stays visible (also while it is being cleared).
 */
export function payerRelationshipTextShown(
  form: Pick<PayerDeclarationForm, "relationship" | "relationshipKind" | "payerTypeSupport">,
  declaration?: Pick<PayerDeclaration, "relationship" | "relationship_kind"> | null,
): boolean {
  if (form.payerTypeSupport === "unsupported" || form.relationshipKind === "other") return true;
  if (form.relationshipKind !== "") return false;
  const storedWithoutKind = !declaration?.relationship_kind && Boolean(declaration?.relationship?.trim());
  return storedWithoutKind || form.relationship.trim() !== "";
}

/** The stored declaration as form values; an empty form when none exists. */
/**
 * Whether this form names another payer than the stored one: the client's consents to contact the
 * payer and to pass the cost estimate on go with the old payer (server `same_payer`), so staff are
 * asked first (QA 2026-10-31). Organisation kinds with the same name stay the same payer.
 */
export function payerChangeDropsConsents(
  declaration: PayerDeclaration | null | undefined,
  form: PayerDeclarationForm,
): boolean {
  if (!declaration?.contact_consent_at && !declaration?.cost_estimate_consent_at) return false;
  const stored = payerDeclarationToForm(declaration);
  if (form.kind !== stored.kind) return true;
  if (isOrganisationPayerForm(form) !== isOrganisationPayerForm(stored)) return true;
  const fields = isOrganisationPayerForm(form)
    ? (["organisationName"] as const)
    : (["firstName", "lastName", "birthDate"] as const);
  return fields.some((field) => form[field].trim() !== stored[field].trim());
}

/**
 * The form without what belonged to the replaced payer: the name and date of
 * birth, how to reach that person, the address and the relation to the patient.
 * The new payer is asked for them; kept, a link could go to the old address, a
 * spouse's relation would hide T5 and the new payer's link showed the old date
 * of birth (QA 2026-11-01). With `stored`, what staff already typed for the new
 * payer stays: only a value still equal to the stored one is the old payer's.
 */
export function withReplacedPayer(form: PayerDeclarationForm, stored?: PayerDeclarationForm): PayerDeclarationForm {
  const typed = (field: "firstName" | "lastName" | "birthDate") =>
    stored && form[field].trim() !== stored[field].trim() ? form[field] : "";
  return {
    ...form,
    firstName: typed("firstName"),
    lastName: typed("lastName"),
    birthDate: typed("birthDate"),
    relationship: "",
    relationshipKind: "",
    email: "",
    phone: "",
    messenger: "",
    street: "",
    zip: "",
    city: "",
    country: "",
    placeOfBirth: "",
    citizenships: [],
    organisationLegalForm: "",
    organisationRegisterNumber: "",
  };
}

/**
 * Whether the stored payer is named and reachable, so that the client's consents can
 * be recorded for it. Earlier the next name or e-mail typed would drop them again
 * (server `same_payer`) and staff recorded them twice (QA 2026-11-01).
 */
export function payerReadyForConsents(declaration: PayerDeclaration | null | undefined): boolean {
  if (!declaration) return false;
  const stored = payerDeclarationToForm(declaration);
  const named = isOrganisationPayerForm(stored)
    ? stored.organisationName.trim() !== ""
    : stored.firstName.trim() !== "" && stored.lastName.trim() !== "";
  return named && (stored.email.trim() !== "" || stored.phone.trim() !== "");
}

export function payerDeclarationToForm(
  declaration: PayerDeclaration | null | undefined,
): PayerDeclarationForm {
  if (!declaration) return { ...EMPTY_PAYER_DECLARATION_FORM };
  return {
    kind: declaration.payer_kind,
    representativeId: declaration.payer_kind === "representative" ? declaration.payer_representative_id ?? "" : "",
    // Unanswered (the stored value is only the default): nothing is ticked.
    // An older server without the flag keeps showing the stored value.
    actsOnOwnAccount: declaration.own_account_answered === false ? null : declaration.acts_on_own_account,
    beneficialOwnerName: declaration.beneficial_owner_name ?? "",
    beneficialOwnerNote: declaration.beneficial_owner_note ?? "",
    sourceOfFunds: isSourceOfFunds(declaration.source_of_funds) ? declaration.source_of_funds : "",
    sourceOfFundsDescription: declaration.source_of_funds_description ?? "",
    sourceOfFundsDocumentId: declaration.source_of_funds_document_id ?? "",
    selfFundsSource: declaration.payer_kind === "self" ? declaration.self_funds_source?.trim() ?? "" : "",
    selfFundsDescription: declaration.payer_kind === "self" ? declaration.self_funds_description ?? "" : "",
    selfFundsTouched: false,
    firstName: declaration.first_name ?? "",
    lastName: declaration.last_name ?? "",
    birthDate: declaration.date_of_birth ?? "",
    placeOfBirth: declaration.place_of_birth ?? "",
    addressSupplement: declaration.address_supplement ?? "",
    street: declaration.street ?? "",
    zip: declaration.zip ?? "",
    city: declaration.city ?? "",
    country: declaration.country ?? "",
    citizenships: normalizeCitizenships(declaration.citizenships ?? []),
    relationship: declaration.relationship ?? "",
    email: declaration.email ?? "",
    phone: declaration.phone ?? "",
    messenger: declaration.messenger ?? "",
    messengerSupport: Object.hasOwn(declaration, "messenger") ? "supported" : "unsupported",
    payerInformed: Boolean(declaration.payer_informed_at),
    payerType: declaredPayerType(declaration) ?? "person",
    organisationName: declaration.organisation_name ?? "",
    relationshipKind: isRelationshipKind(declaration.relationship_kind) ? declaration.relationship_kind : "",
    payerTypeSupport: Object.hasOwn(declaration, "payer_type") ? "supported" : "unsupported",
    invoiceVatId: declaration.invoice_vat_id ?? "",
    invoiceTaxNumber: declaration.invoice_tax_number ?? "",
    invoiceTaxSupport: Object.hasOwn(declaration, "invoice_vat_id") ? "supported" : "unsupported",
    organisationLegalForm: declaration.organisation_legal_form ?? "",
    organisationRegisterNumber: declaration.organisation_register_number ?? "",
    organisationDetailsSupport: Object.hasOwn(declaration, "organisation_legal_form") ? "supported" : "unsupported",
    organisationDetailsLocked: declaration.organisation_details_locked === true,
  };
}

/**
 * The lead whose declaration counts for a converted patient: the most recently
 * converted one (`legal_status.payer_declaration.lead_id`, written at every
 * conversion), else the patient's first source lead.
 */
export function patientDeclarationLeadId(
  patient: { legal_status?: unknown; source_lead_id?: string | null } | null | undefined,
): string | null {
  const legal = patient?.legal_status;
  const summary = legal && typeof legal === "object" && !Array.isArray(legal)
    ? (legal as Record<string, unknown>)["payer_declaration"]
    : null;
  const leadId = summary && typeof summary === "object" && !Array.isArray(summary)
    ? (summary as Record<string, unknown>)["lead_id"]
    : null;
  if (typeof leadId === "string" && leadId.trim()) return leadId.trim();
  return patient?.source_lead_id?.trim() || null;
}

/**
 * "Кто платит" of a repeat intake, prefilled from the declaration fixed when
 * the patient's last request was converted (QA B-18, 2026-10-11): who pays,
 * the own-account answer, the source of funds and a third party's data. What
 * belongs to the earlier request stays empty — "payer informed" (Art. 14
 * DSGVO is confirmed per request) and the evidence file of the earlier lead.
 * Staff check the answers and save; nothing is stored before.
 */
export function payerDeclarationPrefillForm(
  declaration: PayerDeclaration,
  /**
   * A paying parent: the earlier lead's representative (its status) and this
   * lead's representatives. The earlier lead's contact id is not this lead's,
   * so the parent is found by the same id (a repeat intake whose contacts are
   * the patient's relations), else by name and date of birth; otherwise staff
   * choose (the server would refuse the earlier id).
   */
  representatives: {
    previous?: PayerRepresentative | null;
    current?: readonly PayerRepresentative[];
  } = {},
): PayerDeclarationForm {
  const form = payerDeclarationToForm(declaration);
  if (form.kind === "representative") {
    form.representativeId = matchingRepresentativeId(form.representativeId, representatives.previous, representatives.current ?? []);
  }
  // The earlier lead's answer on the patient's own funds is not this lead's:
  // staff check it, and the first save writes it as entered by staff (one
  // source per person, 2026-10-23). Staff's own choice of before is history.
  const ownFunds = form.kind === "self" && Boolean(form.selfFundsSource || form.selfFundsDescription.trim());
  return {
    ...form,
    payerInformed: false,
    sourceOfFundsDocumentId: "",
    sourceOfFunds: form.kind === "self" ? "" : form.sourceOfFunds,
    sourceOfFundsDescription: form.kind === "self" ? "" : form.sourceOfFundsDescription,
    selfFundsTouched: ownFunds,
  };
}

/** This lead's representative that is the earlier lead's paying parent; "" when none matches. */
function matchingRepresentativeId(
  previousId: string,
  previous: PayerRepresentative | null | undefined,
  current: readonly PayerRepresentative[],
): string {
  if (previousId && current.some((person) => person.id === previousId)) return previousId;
  if (!previous) return "";
  const key = (value: string | null | undefined) => (value ?? "").trim().replace(/\s+/g, " ").toLowerCase();
  const name = (person: PayerRepresentative) =>
    key(person.first_name || person.last_name ? `${person.first_name} ${person.last_name}` : person.name);
  const matches = current.filter((person) =>
    name(person) !== "" && name(person) === name(previous)
    && (!person.date_of_birth || !previous.date_of_birth || person.date_of_birth === previous.date_of_birth));
  return matches.length === 1 ? matches[0].id : "";
}

/**
 * Whether the inputs USt-IdNr. / Steuernummer are offered: not on a server
 * known to reject them.
 */
export function invoiceTaxFieldsShown(form: Pick<PayerDeclarationForm, "invoiceTaxSupport">): boolean {
  return form.invoiceTaxSupport !== "unsupported";
}

/**
 * Whether the save body carries USt-IdNr. / Steuernummer: always for a server
 * known to store them, never for an older one. Before the first save the
 * server is unknown, so they go out only when staff entered one of them.
 */
function sendsInvoiceTax(form: Pick<PayerDeclarationForm, "invoiceTaxSupport" | "invoiceVatId" | "invoiceTaxNumber">): boolean {
  if (form.invoiceTaxSupport !== "unknown") return form.invoiceTaxSupport === "supported";
  return form.invoiceVatId.trim() !== "" || form.invoiceTaxNumber.trim() !== "";
}

/** The keys of the save body for section 7 that staff may set; an older server does not know them. */
export type InvoiceTaxPayload = {
  invoice_vat_id: string | null;
  invoice_tax_number: string | null;
};

/**
 * Whether the staff form shows an organisation's legal form and register
 * number as inputs: not for an older server that does not store them.
 */
export function organisationDetailsFieldsShown(form: Pick<PayerDeclarationForm, "organisationDetailsSupport">): boolean {
  return form.organisationDetailsSupport !== "unsupported";
}

/**
 * The organisation's legal form and register number in the save body: only
 * for an organisation, never once the payer submitted its own answers
 * (locked), never for an older server; before the first save only when
 * staff entered one of them.
 */
function organisationDetailsPayload(
  form: PayerDeclarationForm,
  organisation: boolean,
): { organisation_legal_form?: string | null; organisation_register_number?: string | null } {
  if (!organisation || form.organisationDetailsLocked) return {};
  const legalForm = form.organisationLegalForm.trim();
  const registerNumber = form.organisationRegisterNumber.trim();
  const sends = form.organisationDetailsSupport === "unknown"
    ? legalForm !== "" || registerNumber !== ""
    : form.organisationDetailsSupport === "supported";
  return sends
    ? { organisation_legal_form: legalForm || null, organisation_register_number: registerNumber || null }
    : {};
}

/** The keys of the save body an older server does not know. */
export type PayerTypePayload = {
  payer_type: PayerType | null;
  organisation_name: string | null;
  relationship_kind: PayerRelationshipKind | null;
};

/**
 * Whether the save body carries the payer type keys: always for a server
 * known to store them, never for an older one. Before the first save the
 * server is unknown, so they go out only when staff stated something an
 * older server could not keep (an organisation or a relationship kind).
 */
function sendsPayerType(form: PayerDeclarationForm): boolean {
  if (form.payerTypeSupport !== "unknown") return form.payerTypeSupport === "supported";
  return form.kind === "third_party" && (form.payerType !== "person" || form.relationshipKind !== "");
}

/**
 * Body of POST /leads/{id}/payer-declaration. Fields that do not apply are
 * sent empty; the server clears them as well (data minimization): no personal
 * identity for an organisation, no free-text relationship beside a kind that
 * says it all. The lead's contact consent and the lead's answers of sections
 * 7–8 (invoice recipient, payment route) are never part of it: of those the
 * body carries only the two staff fields USt-IdNr. / Steuernummer, and only
 * for a server that knows them (an absent key keeps the stored value).
 */
export function payerDeclarationPayload(form: PayerDeclarationForm) {
  const text = (value: string) => value.trim() || null;
  const thirdParty = form.kind === "third_party";
  const organisation = isOrganisationPayerForm(form);
  const person = thirdParty && !organisation;
  const relationshipText = form.payerTypeSupport === "unsupported"
    || form.relationshipKind === ""
    || form.relationshipKind === "other";
  const typed: Partial<PayerTypePayload> = sendsPayerType(form)
    ? {
        payer_type: thirdParty ? form.payerType : null,
        organisation_name: organisation ? text(form.organisationName) : null,
        relationship_kind: thirdParty ? form.relationshipKind || null : null,
      }
    : {};
  const invoiceTax: Partial<InvoiceTaxPayload> = sendsInvoiceTax(form)
    ? {
        invoice_vat_id: text(form.invoiceVatId),
        invoice_tax_number: text(form.invoiceTaxNumber),
      }
    : {};
  // Messenger / WhatsApp (2026-10-07): an older server rejects the key; an
  // absent key keeps the stored number of the same payer.
  const sendsMessenger = form.messengerSupport === "supported"
    || (form.messengerSupport === "unknown" && form.messenger.trim() !== "");
  const messenger: { messenger?: string | null } = sendsMessenger
    ? { messenger: thirdParty ? text(form.messenger) : null }
    : {};
  // Own economic interest: sent only once answered; a left-out key keeps the
  // question unanswered on the server (it no longer counts as a "yes").
  const ownAccount: { acts_on_own_account?: boolean } = form.actsOnOwnAccount === null
    ? {}
    : { acts_on_own_account: form.actsOnOwnAccount };
  const namesOwner = form.actsOnOwnAccount === false;
  // A paying representative is named by id only: the person's data are the
  // representative block's (owner decision 2026-10-19).
  const representative: { payer_representative_id?: string | null } = form.kind === "representative"
    ? { payer_representative_id: form.representativeId || null }
    : {};
  // One source per person (owner decision 2026-10-23): while the patient
  // pays, staff write the patient's own record (only once changed here);
  // staff's own choice stands in only for a payer who has not answered.
  const ownFunds = form.kind === "self" || form.kind === "";
  const selfFunds: { self_funds_source?: string | null; self_funds_description?: string | null } =
    ownFunds && form.selfFundsTouched
      ? { self_funds_source: form.selfFundsSource || null, self_funds_description: text(form.selfFundsDescription) }
      : {};
  return {
    payer_kind: form.kind || "self",
    ...representative,
    ...ownAccount,
    beneficial_owner_name: namesOwner ? text(form.beneficialOwnerName) : null,
    beneficial_owner_note: namesOwner ? text(form.beneficialOwnerNote) : null,
    source_of_funds: ownFunds ? null : form.sourceOfFunds || null,
    source_of_funds_description: ownFunds ? null : text(form.sourceOfFundsDescription),
    source_of_funds_document_id: form.sourceOfFundsDocumentId || null,
    ...selfFunds,
    first_name: person ? text(form.firstName) : null,
    last_name: person ? text(form.lastName) : null,
    date_of_birth: person ? form.birthDate || null : null,
    place_of_birth: person ? text(form.placeOfBirth) : null,
    address_supplement: thirdParty ? text(form.addressSupplement) : null,
    street: thirdParty ? text(form.street) : null,
    zip: thirdParty ? text(form.zip) : null,
    city: thirdParty ? text(form.city) : null,
    country: thirdParty ? form.country || null : null,
    citizenships: person ? normalizeCitizenships(form.citizenships) : [],
    relationship: thirdParty && relationshipText ? text(form.relationship) : null,
    email: thirdParty ? text(form.email) : null,
    phone: thirdParty ? text(form.phone) : null,
    payer_informed: thirdParty && form.payerInformed,
    ...messenger,
    ...typed,
    ...invoiceTax,
    ...organisationDetailsPayload(form, organisation),
  };
}

/** An Art. 14 confirmation belongs to the named payer, not the editor. */
export function withPayerDeclarationField<K extends keyof PayerDeclarationForm>(
  form: PayerDeclarationForm,
  field: K,
  value: PayerDeclarationForm[K],
): PayerDeclarationForm {
  let next = { ...form, [field]: value };
  if ((field === "selfFundsSource" || field === "selfFundsDescription") && value !== form[field]) {
    next.selfFundsTouched = true;
  }
  // A company is no spouse or parent: a relationship of a person does not
  // carry over to an organisation (the payer's own link offers only these).
  if (!payerRelationshipKindsFor(next).includes(next.relationshipKind as PayerRelationshipKind)) {
    next.relationshipKind = "";
  }
  // A person became an organisation or the reverse, or the third party went:
  // another payer, whose contact data these are not (QA 2026-11-01).
  const replaced = field === "payerType"
    ? isOrganisationPayerForm(next) !== isOrganisationPayerForm(form)
    : field === "kind" && form.kind === "third_party" && value !== form.kind;
  if (replaced) next = withReplacedPayer(next);
  // Another kind of payer: the funds entered for the person before belong
  // to that person (one source per person, 2026-10-23), never to the next.
  if (field === "kind" && value !== form.kind) {
    next = {
      ...next,
      sourceOfFunds: "",
      sourceOfFundsDescription: "",
      sourceOfFundsDocumentId: "",
      selfFundsTouched: false,
    };
  }
  const identity = (draft: PayerDeclarationForm) => {
    const body = payerDeclarationPayload(draft);
    return JSON.stringify([
      body.payer_kind, body.payer_type ?? "person", body.organisation_name ?? null,
      body.first_name, body.last_name, body.date_of_birth, body.payer_representative_id ?? null,
    ]);
  };
  return identity(next) === identity(form) ? next : { ...next, payerInformed: false };
}

/**
 * Where the invoice goes, as the lead chose it in the cabinet: "пациенту",
 * "плательщику", "по другому адресу"; "не указано" while unanswered. The
 * same words stand in the wizard and on the patient card.
 */
export function invoiceToLabel(value: InvoiceTo | string | null | undefined, tx: Tx, minor = false): string {
  switch (value) {
    case "self":
      // A minor never receives the invoice: "self" is the parent who answered
      // (legacy rows without the step-3 answer, owner decision 2026-10-22).
      return minor
        ? tx("родителю / законному представителю", "Elternteil / gesetzliche Vertretung")
        : tx("пациенту", "an die Patientin / den Patienten");
    case "payer":
      return tx("плательщику", "an die zahlende Person / Organisation");
    case "other":
      return tx("по другому адресу", "an eine andere Adresse");
    default:
      return value ? value : tx("не указано", "nicht angegeben");
  }
}

/**
 * A hint (never blocking, owner decision 2026-10-22) when a typed USt-IdNr.
 * does not look like one: two letters and 2–12 letters or digits; a German
 * one is "DE" and nine digits. Spaces are ignored; null when empty or fine.
 */
export function vatIdFormatWarning(value: string | null | undefined, tx: Tx): string | null {
  const compact = (value ?? "").replace(/\s+/g, "").toUpperCase();
  if (!compact) return null;
  const valid = compact.startsWith("DE") ? /^DE\d{9}$/.test(compact) : /^[A-Z]{2}[A-Z0-9]{2,12}$/.test(compact);
  if (valid) return null;
  return tx(
    "Похоже, USt-IdNr. указан неверно: 2 буквы страны и 2–12 букв/цифр (для Германии DE + 9 цифр). Сохранится как есть.",
    "Die USt-IdNr. sieht ungewöhnlich aus: 2 Buchstaben Länderkennung und 2–12 Buchstaben/Ziffern (Deutschland: DE + 9 Ziffern). Sie wird trotzdem gespeichert.",
  );
}

/**
 * A hint (never blocking) when a typed Steuernummer does not look like one:
 * digits with optional "/" or spaces, 10–13 digits; null when empty or fine.
 */
export function taxNumberFormatWarning(value: string | null | undefined, tx: Tx): string | null {
  const text = (value ?? "").trim();
  if (!text) return null;
  const digits = text.replace(/\D/g, "").length;
  if (/^[\d/ ]+$/.test(text) && digits >= 10 && digits <= 13) return null;
  return tx(
    "Похоже, Steuernummer указан неверно: 10–13 цифр, допускаются «/» и пробелы. Сохранится как есть.",
    "Die Steuernummer sieht ungewöhnlich aus: 10–13 Ziffern, „/“ und Leerzeichen erlaubt. Sie wird trotzdem gespeichert.",
  );
}

/**
 * "USt-IdNr. DE123456789 · Steuernummer 12/345/67890": the staff fields of
 * section 7 that are set; "" without either.
 */
export function invoiceTaxLine(
  declaration: Pick<PayerDeclaration, "invoice_vat_id" | "invoice_tax_number"> | null | undefined,
): string {
  const vatId = declaration?.invoice_vat_id?.trim();
  const taxNumber = declaration?.invoice_tax_number?.trim();
  return [vatId ? `USt-IdNr. ${vatId}` : "", taxNumber ? `Steuernummer ${taxNumber}` : ""]
    .filter(Boolean)
    .join(" · ");
}

export function payerTypeLabel(value: PayerType, tx: Tx) {
  const labels: Record<PayerType, string> = {
    person: tx("Частное лицо", "Privatperson"),
    company: tx("Компания", "Unternehmen"),
    organisation: tx("Организация", "Organisation"),
    insurance: tx("Страховая", "Versicherung"),
  };
  return labels[value];
}

export function payerRelationshipKindLabel(value: PayerRelationshipKind, tx: Tx) {
  const labels: Record<PayerRelationshipKind, string> = {
    spouse: tx("Супруг / супруга", "Ehepartner/in"),
    parent: tx("Родитель", "Elternteil"),
    child: tx("Сын / дочь", "Kind"),
    sibling: tx("Брат / сестра", "Bruder / Schwester"),
    grandparent: tx("Бабушка / дедушка", "Großmutter / Großvater"),
    relative: tx("Другой родственник", "Anderer Verwandter"),
    employer: tx("Работодатель", "Arbeitgeber"),
    friend: tx("Друг / подруга", "Freund/in"),
    business_partner: tx("Деловой партнёр", "Geschäftspartner/in"),
    other: tx("Другое (уточните)", "Sonstiges (bitte angeben)"),
  };
  return labels[value];
}

/**
 * Whether the self-paying lead stated the source of funds in the cabinet: the
 * choice and, with "other", the words (the server's `self_funds_stated`).
 */
export function leadSelfFundsStated(
  declaration: Pick<PayerDeclaration, "payer_kind" | "self_funds_source" | "self_funds_description"> | null | undefined,
): boolean {
  const source = declaration?.self_funds_source?.trim();
  if (declaration?.payer_kind !== "self" || !source) return false;
  return source !== "other" || Boolean(declaration.self_funds_description?.trim());
}

/** The choices of the cabinet's extra step for a source of funds (server `STATED_FUNDS_SOURCES`). */
export const STATED_FUNDS_SOURCES = ["income", "savings", "asset_sale", "inheritance_gift", "other"] as const;

/**
 * A source of funds the lead stated in the cabinet, in words: one of the
 * extra step's choices (Einkommen, Ersparnisse, …) or of the staff list;
 * "other" is named plainly (the description stands beside it); an unknown
 * value as it is.
 */
export function statedFundsSourceLabel(source: string | null | undefined, tx: Tx): string {
  switch (source) {
    case "income":
      return tx("Доход", "Einkommen");
    case "savings":
      return tx("Сбережения", "Ersparnisse");
    case "asset_sale":
      return tx("Продажа имущества", "Verkauf von Vermögenswerten");
    case "inheritance_gift":
      return tx("Наследство", "Erbschaft");
    case "other":
      return tx("Другое", "Sonstiges");
    default:
      return isSourceOfFunds(source) ? sourceOfFundsLabel(source, tx) : (source ?? "");
  }
}

/** Several stated sources (a future multi-select) in words, in their order. */
export function statedFundsSourcesLabel(sources: readonly string[], tx: Tx): string {
  return sources.map((source) => statedFundsSourceLabel(source, tx)).join(", ");
}

export function sourceOfFundsLabel(value: SourceOfFunds, tx: Tx) {
  const labels: Record<SourceOfFunds, string> = {
    employment: tx("Заработная плата / работа по найму", "Gehalt / nichtselbständige Arbeit"),
    business_income: tx("Доход от предпринимательской деятельности", "Einkünfte aus Unternehmen / selbständiger Tätigkeit"),
    savings: tx("Сбережения", "Ersparnisse"),
    asset_sale: tx("Продажа имущества", "Verkauf von Vermögenswerten"),
    inheritance_gift: tx("Наследство / дарение", "Erbschaft / Schenkung"),
    other: tx("Другое (опишите)", "Sonstiges (bitte beschreiben)"),
  };
  return labels[value];
}

/**
 * What "the payer's details are incomplete" asks for: the personal identity
 * of a person, the name and the seat of an organisation. Where the payer type
 * is not at hand (readiness list, signature gate) the text names both.
 */
function payerIdentityIncompleteLabel(tx: Tx, payerType?: PayerType | null) {
  if (payerType === "person") {
    return tx(
      "Заполните данные плательщика: имя, дату рождения, адрес, гражданство",
      "Angaben zur zahlenden Person ergänzen: Name, Geburtsdatum, Anschrift, Staatsangehörigkeit",
    );
  }
  if (payerType) {
    return tx(
      "Заполните данные плательщика: название и юридический адрес",
      "Angaben zur zahlenden Person ergänzen: Name und Sitz (Anschrift)",
    );
  }
  return tx(
    "Заполните данные плательщика: имя, дату рождения, адрес, гражданство (для организации — название и юридический адрес)",
    "Angaben zur zahlenden Person ergänzen: Name, Geburtsdatum, Anschrift, Staatsangehörigkeit (bei Organisationen: Name und Sitz)",
  );
}

/**
 * Localized text for a payer reason code of the server. With the payer type
 * the incomplete identity is worded for that type.
 */
/** The readiness reason / 422 `payer_not_identified` (third-party payer without questionnaire and ID document). */
export function payerNotIdentifiedText(tx: Tx): string {
  // Re-check V-A7: the link or the paper path (the wizard's payer section).
  return payerNotIdentifiedHint(tx);
}

export function payerReasonLabel(code: string, tx: Tx, payerType?: PayerType | null) {
  const labels: Record<string, string> = {
    payer_declaration_missing: tx("Заполните раздел «Кто платит»", "Angaben „Wer zahlt“ ausfüllen"),
    payer_beneficial_owner_missing: tx("Укажите, в чьих интересах действует клиент", "Wirtschaftlich Berechtigten angeben"),
    payer_source_of_funds_missing: tx("Укажите источник средств", "Herkunft der Mittel angeben"),
    payer_identity_incomplete: payerIdentityIncompleteLabel(tx, payerType),
    payer_representative_missing: tx(
      "Выберите, кто из родителей / законных представителей платит",
      "Zahlenden Elternteil / gesetzlichen Vertreter auswählen",
    ),
    payer_self_minor: tx(
      "Ребёнок не платит сам: выберите родителя / законного представителя или третье лицо",
      "Ein Kind zahlt nicht selbst: Elternteil / gesetzlichen Vertreter oder einen Dritten wählen",
    ),
    payer_not_informed: tx("Подтвердите, что плательщик проинформирован об обработке его данных", "Bestätigen, dass die zahlende Person über die Verarbeitung ihrer Daten informiert wurde"),
    payer_not_identified: payerNotIdentifiedText(tx),
    // qa-fix-117: the payer's link takes the copy only; staff enter its data.
    payer_document_data_missing: tx(
      "Данные документа плательщика не внесены — внесите их в карточке «Документ плательщика»",
      "Ausweisdaten des Zahlers fehlen – im Feld „Ausweis des Zahlers“ erfassen",
    ),
    payer_document_expired: tx(
      "Документ плательщика просрочен — нужен действующий документ («Документ плательщика»)",
      "Ausweis des Zahlers abgelaufen – ein gültiger Ausweis ist nötig („Ausweis des Zahlers“)",
    ),
    // Where it is made: the hint stood on the documents step without a button (QA 2026-11-10).
    cost_assumption_missing: tx(
      "Создайте заявление о принятии расходов (Kostenübernahmeerklärung) — на шаге «Договор и смета»",
      "Kostenübernahmeerklärung erstellen – im Schritt „Vertrag & Angebot“",
    ),
    cost_assumption_outdated: tx("Плательщик изменён — создайте новое заявление о принятии расходов", "Zahler/in geändert – neue Kostenübernahmeerklärung erstellen"),
    cost_assumption_terms_outdated: tx("Заказ или его условия изменились — создайте заявление о принятии расходов заново", "Auftrag oder Konditionen geändert – Kostenübernahmeerklärung neu erstellen"),
    cost_assumption_unsigned: tx("Получите подпись плательщика на заявлении о принятии расходов", "Unterschrift der zahlenden Person einholen"),
    client_order_signature_missing: tx("Сначала клиент подписывает заказ", "Zuerst unterschreibt der Kunde den Auftrag"),
  };
  return labels[code] ?? tx("Проверьте данные плательщика", "Angaben zum Zahler prüfen");
}

/**
 * The badge beside "Кто платит": complete; waiting for the payer's signature
 * while the payer's package is out and only the Kostenübernahmeerklärung is
 * missing; waiting only for the Kostenübernahmeerklärung (created later, in
 * the contract step, once the order exists); or still incomplete.
 */
export function payerStatusBadge(
  status: Pick<PayerDeclarationStatus, "complete" | "missing" | "payer_package"> | null | undefined,
  tx: Tx,
  /** The form shows the declaration of the earlier request, not yet confirmed. */
  prefilled = false,
): { tone: "success" | "info" | "warning"; label: string; hint?: string } {
  if (status?.complete) return { tone: "success", label: tx("Заполнено", "Vollständig") };
  // A repeat request's form already filled from the earlier declaration is not
  // «Не заполнено» (QA final-A F3): it waits for staff to confirm it.
  if (prefilled) return { tone: "info", label: tx("Из прошлого обращения — подтвердите", "Aus der früheren Anfrage – bitte bestätigen") };
  const packageOut = status?.payer_package?.status === "sending" || status?.payer_package?.status === "pending";
  if (
    packageOut
    && status
    && status.missing.length > 0
    && status.missing.every((code) => code.startsWith("cost_assumption_"))
  ) {
    return { tone: "info", label: tx("ждёт подписи плательщика", "wartet auf Unterschrift des Zahlers") };
  }
  if (status && status.missing.length > 0 && status.missing.every((code) => code === "cost_assumption_missing")) {
    return { tone: "info", label: tx("ждёт заявления о принятии расходов", "wartet auf Kostenübernahmeerklärung") };
  }
  // "Не заполнено" with every field filled said nothing (DEV QA 2026-10-30: the
  // payer was not marked informed): the badge names what is missing.
  const missing = status?.missing ?? [];
  const hint = [...new Set(missing.map((code) => payerReasonLabel(code, tx)))].join("; ");
  return hint
    ? { tone: "warning", label: tx("Не заполнено", "Unvollständig"), hint }
    : { tone: "warning", label: tx("Не заполнено", "Unvollständig") };
}

/**
 * "Согласие на передачу сметы плательщику: дано DD.MM.YYYY" in "Кто платит"
 * (contract phase 3b, 11.8): given, not yet given, or not needed (a paying
 * parent with an own login). `null` where the server knows no such consent
 * (an older server) or nobody else pays.
 */
export function costEstimateConsentLine(
  response: PayerDeclarationResponse | null | undefined,
  tx: Tx,
): { state: "given" | "missing" | "not_required"; prefix: string; value: string; way?: string | null } | null {
  const declaration = response?.declaration;
  if (declaration?.payer_kind !== "third_party") return null;
  const required = response?.status.cost_estimate_consent_required;
  const known = typeof required === "boolean" || Object.hasOwn(declaration, "cost_estimate_consent_at");
  if (!known) return null;
  const prefix = tx("Согласие на передачу сметы плательщику: ", "Einwilligung zur Weitergabe des Kostenvoranschlags: ");
  if (required === false) {
    return { state: "not_required", prefix, value: tx("не требуется (платит родитель)", "nicht nötig (Elternteil zahlt)") };
  }
  const givenAt = declaration.cost_estimate_consent_at;
  const way = staffRecordedLabel({
    recorded_how: declaration.cost_estimate_consent_recorded_how,
    recorded_note: declaration.cost_estimate_consent_recorded_note,
  }, tx);
  return givenAt
    ? { state: "given", prefix, value: tx(`дано ${formatAppDate(givenAt)}`, `erteilt am ${formatAppDate(givenAt)}`), ...(way ? { way } : {}) }
    : { state: "missing", prefix, value: tx("ещё не дано", "noch nicht erteilt") };
}

/** English readiness reasons of the server (lead readiness) → reason code. */
export const PAYER_READINESS_REASON_CODES: Record<string, string> = {
  "Payer declaration is missing": "payer_declaration_missing",
  "Beneficial owner is not named": "payer_beneficial_owner_missing",
  "Source of funds is missing": "payer_source_of_funds_missing",
  "Third-party payer details are incomplete": "payer_identity_incomplete",
  "Paying parent or legal representative is not named": "payer_representative_missing",
  "Payer is not informed about the processing of their data": "payer_not_informed",
  // Readiness check `payer_identified` (backend 2026-10-25): questionnaire and ID document of a third-party payer.
  "Third-party payer is not identified": "payer_not_identified",
  // Readiness check `payer_document_data_entered` (qa-fix-117): the person payer's ID data staff enter.
  "Payer identity document data are not entered": "payer_document_data_missing",
  "Payer identity document has expired": "payer_document_expired",
  "Cost assumption declaration is missing": "cost_assumption_missing",
  "Cost assumption declaration names another payer": "cost_assumption_outdated",
  "Cost assumption declaration is out of date": "cost_assumption_terms_outdated",
  "Cost assumption declaration is not signed": "cost_assumption_unsigned",
};

/** Labels for the wizard's readiness list (keyed by the server reason). */
export function payerReadinessReasonLabels(tx: Tx): Record<string, string> {
  return Object.fromEntries(
    Object.entries(PAYER_READINESS_REASON_CODES).map(([reason, code]) => [
      reason,
      payerReasonLabel(code, tx),
    ]),
  );
}

/** Every payer readiness reason belongs to the documents step. */
export function payerReadinessReasonSteps(): Record<string, "documents"> {
  return Object.fromEntries(
    Object.keys(PAYER_READINESS_REASON_CODES).map((reason) => [reason, "documents" as const]),
  );
}

/** Field the wizard focuses for a payer readiness reason. */
export const PAYER_SECTION_ID = "lead-wizard-payer-declaration";

/**
 * The card «Документ плательщика» where staff enter the person payer's ID
 * data (qa-fix-117). Shown once the payer sent the answers on the link; the
 * wizard falls back to {@link PAYER_SECTION_ID} while it is not there.
 */
export const PAYER_ID_DATA_CARD_ID = "lead-wizard-payer-id-data";

const PAYER_REASON_FIELDS: Record<string, string> = {
  payer_not_identified: PAYER_PAPER_PATH_ID,
  payer_document_data_missing: PAYER_ID_DATA_CARD_ID,
  payer_document_expired: PAYER_ID_DATA_CARD_ID,
};

/**
 * Every payer readiness reason focuses the payer section; the missing
 * identification of a third-party payer its paper path beside the link
 * (re-check V-A7), the person payer's missing document data the card
 * «Документ плательщика».
 */
export function payerReadinessReasonFields(): Record<string, string> {
  return Object.fromEntries(
    Object.entries(PAYER_READINESS_REASON_CODES).map(([reason, code]) => [
      reason,
      PAYER_REASON_FIELDS[code] ?? PAYER_SECTION_ID,
    ]),
  );
}

/**
 * The 409 `payer_gate_blocked` of the server (GMED tried to countersign too
 * early), as one localized sentence; `null` for other errors.
 */
export function payerGateErrorText(error: unknown, tx: Tx): string | null {
  if (!(error instanceof ApiRequestError) || error.body?.error !== "payer_gate_blocked") {
    return null;
  }
  const reasons = Array.isArray(error.body.reasons)
    ? error.body.reasons.filter((value): value is string => typeof value === "string")
    : [];
  const prefix = tx(
    "GMED подписывает последним: ",
    "GMED unterschreibt zuletzt: ",
  );
  return prefix + (reasons.length > 0
    ? reasons.map((code) => payerReasonLabel(code, tx)).join("; ")
    : tx("проверьте раздел «Кто платит»", "Angaben „Wer zahlt“ prüfen"));
}

/**
 * Countries of a third-party payer for the AML country risk. A third-party
 * row of before that names one of the minor's parents (the server's
 * `status.paying_parent`) is the parent, screened as a representative: no
 * payer countries.
 */
export function payerAmlCountries(response: PayerDeclarationResponse | null | undefined): string[] {
  const declaration = response?.declaration;
  if (!declaration || declaration.payer_kind !== "third_party" || response?.status?.paying_parent === true) return [];
  return normalizeCitizenships([
    ...(declaration.country ? [declaration.country] : []),
    ...(declaration.citizenships ?? []),
  ]);
}

export type SignatureStepState = "done" | "pending" | "blocked" | "not_required";

/**
 * The signing order shown in the commercial step:
 * client → payer (third party only) → GMED.
 */
export function payerSignatureSequence(status: PayerDeclarationStatus | null | undefined): {
  client: SignatureStepState;
  payer: SignatureStepState;
  agency: SignatureStepState;
} {
  if (!status) return { client: "pending", payer: "pending", agency: "blocked" };
  return {
    client: status.client_signed_order ? "done" : "pending",
    payer: status.cost_assumption.required
      ? (status.cost_assumption.signed ? "done" : "pending")
      : "not_required",
    agency: status.agency_signed_order ? "done" : status.agency_may_sign ? "pending" : "blocked",
  };
}

/**
 * What the form still lacks before it can be saved as complete (UI hint).
 * `fundsRequired`: the source of funds is asked only by a trigger of the
 * enhanced check (2026-10-19). `payingParent`: the stored third party is one
 * of the minor's parents (the server's `status.paying_parent`), the
 * contracting party, of whom no third party's information is asked.
 */
export function payerFormMissing(
  form: PayerDeclarationForm,
  fundsRequired = true,
  payingParent = false,
  /** The patient is a minor: a stored "patient pays himself" of before is no answer (2026-10-19). */
  minor = false,
  /** The payer sent its own statement of the funds (server `funds.payer.entered_by === "payer"`). */
  payerAnsweredFunds = false,
): string[] {
  const missing: string[] = [];
  if (!form.kind) return ["payer_declaration_missing"];
  if (minor && form.kind === "self") missing.push("payer_self_minor");
  if (form.actsOnOwnAccount === false && !form.beneficialOwnerName.trim()) {
    missing.push("payer_beneficial_owner_missing");
  }
  // One source per person (2026-10-23): the patient's own record while the
  // patient pays, else the payer's statement — staff's entry until then.
  const stated = form.kind === "self"
    ? Boolean(form.selfFundsSource)
      && (form.selfFundsSource !== "other" || Boolean(form.selfFundsDescription.trim()))
    : payerAnsweredFunds || (Boolean(form.sourceOfFunds)
      && (form.sourceOfFunds !== "other" || Boolean(form.sourceOfFundsDescription.trim())));
  if (fundsRequired && !stated) {
    missing.push("payer_source_of_funds_missing");
  }
  if (form.kind === "third_party") {
    // A person is identified personally, an organisation by its name; both
    // need the address (for an organisation the seat).
    const organisation = isOrganisationPayerForm(form);
    const identity = organisation
      ? [form.organisationName]
      : [form.firstName, form.lastName, form.birthDate];
    const address = [form.street, form.zip, form.city, form.country];
    if (
      [...identity, ...address].some((value) => !value.trim())
      || (!organisation && form.citizenships.length === 0)
    ) {
      missing.push("payer_identity_incomplete");
    }
    if (!form.payerInformed && !payingParent) missing.push("payer_not_informed");
  }
  // A paying representative is named; the data are the representative block's.
  if (form.kind === "representative" && !form.representativeId) {
    missing.push("payer_representative_missing");
  }
  return missing;
}

/**
 * The answers of "Кто платит" staff may choose (owner decision 2026-10-19):
 * for a minor a parent or legal representative pays, or a third party — the
 * patient himself only while it is the stored answer of before; for an adult
 * the patient or a third party.
 */
export function payerKindOptions(minor: boolean, current: PayerKind | "", tx: Tx): Array<[PayerKind, string]> {
  const self: [PayerKind, string] = ["self", tx("Пациент платит сам", "Patient zahlt selbst")];
  const third: [PayerKind, string] = ["third_party", tx("Платит третье лицо", "Ein Dritter zahlt")];
  if (!minor) return [self, third];
  const representative: [PayerKind, string] = [
    "representative",
    tx("Платит родитель / законный представитель", "Ein Elternteil / gesetzlicher Vertreter zahlt"),
  ];
  return current === "self" ? [representative, third, self] : [representative, third];
}

/**
 * The parent chosen in the form, with the data of the representative block:
 * one of the minor's representatives, else the one the server names.
 */
export function chosenPayerRepresentative(
  form: Pick<PayerDeclarationForm, "kind" | "representativeId">,
  status: Pick<PayerDeclarationStatus, "representatives" | "payer_representative"> | null | undefined,
): PayerRepresentative | null {
  if (form.kind !== "representative" || !form.representativeId) return null;
  return status?.representatives?.find((person) => person.id === form.representativeId)
    ?? (status?.payer_representative?.id === form.representativeId ? status.payer_representative : null);
}
