import type { OpenPortalRequest } from "@/lib/portal-requests";



export interface LeadsStats {
  total_this_month: number;
  total_last_month: number;
  growth_pct: number;
  growth_abs: number;
  qualified_this_month: number;
  converted_this_month: number;
  total_all: number;
}

export interface MonthlyEntry {
  month: string;
  count: number;
}

// ---------------------------------------------------------------------------
// Leads
// ---------------------------------------------------------------------------

export interface Lead {
  id: string;
  first_name: string;
  last_name: string;
  email: string | null;
  phone: string | null;
  source: string | null;
  country: string | null;
  /** Citizenships as ISO 3166-1 alpha-2 codes (several possible). */
  citizenships?: string[];
  /** YYYY-MM-DD; tells a minor's row apart when the portal state is not loaded. */
  date_of_birth?: string | null;
  intake_source: string | null;
  flow: string | null;
  lead_type?: string | null;
  /** Set when the lead is a repeat intake of an existing patient (process phase 2B). */
  repeat_patient_id?: string | null;
  console_promoted_at?: string | null;
  console_promoted_by?: string | null;
  qualification_status: string;
  /** ISO timestamp of the last status change — drives the "days in status" indicator. */
  status_changed_at?: string | null;
  /** When the unqualified-lead rule deletes this lead; null while it does not apply. */
  retention_deadline_at?: string | null;
  compliance_status?: string;
  /**
   * Mirrors the backend `LeadConversionReadiness::conversion_ready` flag on
   * list payloads so the Convert button can stay disabled when the lead is
   * missing required data, instead of waiting for a 422.
   */
  qualification_ready?: boolean;
  conversion_ready?: boolean;
  failed_outcome?: FailedLeadOutcome;
  submitted_at: string | null;
  created_at: string;
  attachment_count?: number;
  /**
   * A scan of an identity document (the lead's or a representative's) is
   * there, its number or validity is not: the documents print dashes (owner
   * 2026-11-10).
   */
  identity_data_missing?: boolean;
  /** The patient login created with the lead; null for leads without one. */
  portal_account?: LeadPortalAccountSummary | null;
  /** Open requests from the lead cabinet, oldest first (owner 2026-12-10). */
  open_portal_requests?: OpenPortalRequest[];
  /** What the patient did in the portal (step-1 fields, uploads, sent, parents' logins). */
  portal_intake?: LeadPortalIntakeSummary | null;
}

export interface LeadPortalIntakeSummary {
  filled: number;
  total: number;
  documents: number;
  guardians: number;
  submitted_at: string | null;
}

export interface LeadPortalAccountSummary {
  user_id: string;
  is_active: boolean;
  /** The one-time password has not been replaced yet. */
  password_change_pending: boolean;
  last_login_at: string | null;
  /** Last sign-in e-mail sent to the lead's own login. */
  login_emailed_at?: string | null;
  /** What the mail provider reported for that e-mail; null until the first check. */
  login_email_delivery?: LoginEmailDeliveryStatus | null;
  /** Open «Passwort vergessen?» request of the login (sign-in page). */
  access_requested_at?: string | null;
}

/** Delivery state of a sign-in e-mail, read back from the mail provider. */
export type LoginEmailDeliveryStatus =
  | "queued"
  | "sending"
  | "sent"
  | "delivered"
  | "deferred"
  | "bounced"
  | "failed"
  | "suppressed"
  | "complained"
  | "unknown";

export interface ConvertLeadResponse {
  patient_id: string;
  patient_pid: string;
}

interface LeadAttachment {
  id: string;
  file_name: string;
  content_type: string | null;
  size_bytes: number;
  uploaded_at: string;
  imported_document_id?: string | null;
  imported_at?: string | null;
  /** The import refused the file (set with the code); it stays downloadable for staff with medical access. */
  import_refused_at?: string | null;
  /** `unsupported_file_type`, `file_rejected`, … (crates/server/src/routes/leads.rs). */
  import_refusal_code?: string | null;
}

interface LeadReadinessCheck {
  key: string;
  label: string;
  passed: boolean;
  blocking_for: string | null;
  stage?: string;
  /** `self_disclosure_signed`: the patient form is required (a new patient's first onboarding) or optional (repeat order). */
  required?: boolean;
}

interface LeadReadinessStep {
  key: string;
  label: string;
  ready: boolean;
}

interface LifecycleEvent {
  from_stage: string | null;
  to_stage: string;
  transition_kind: string;
  note: string | null;
  metadata: Record<string, unknown>;
  changed_by: string | null;
  created_at: string;
}

interface FailedLeadOutcome {
  status: string;
  from_status?: string | null;
  reason: string | null;
  note?: string | null;
  processed_at: string | null;
  processed_by?: string | null;
}

interface LeadLifecycle {
  current_stage: string;
  stage_entered_at: string | null;
  can_convert: boolean;
  can_resolve_failed: boolean;
  history: LifecycleEvent[];
}

interface LeadReadiness {
  demo_onboarding?: { enabled: boolean; applied: boolean; credited_checks: string[]; request_ids: string[] };
  qualification_ready: boolean;
  conversion_ready: boolean;
  qualification_reasons: string[];
  blocking_reasons: string[];
  checks: LeadReadinessCheck[];
  steps: LeadReadinessStep[];
  /** Active cabinet consents (adult lead or parent / guardian); they count like the staff toggles. */
  cabinet_consents?: {
    privacy_practices: boolean;
    healthcare: boolean;
    /** How the client gave a consent staff recorded in the client's form (owner 2026-10-30); null for the client's own. */
    privacy_practices_recorded?: { how: string | null; note: string | null } | null;
    healthcare_recorded?: { how: string | null; note: string | null } | null;
  };
}

interface LeadPhoneEntry {
  number: string;
  type?: string;
}

export interface LeadDetail extends Lead {
  middle_name: string | null;
  suffix: string | null;
  date_of_birth: string | null;
  legal_sex: string | null;

  email_consent: boolean | null;
  primary_phone_type: string | null;
  phones: LeadPhoneEntry[] | null;
  whatsapp_consent: boolean | null;
  whatsapp_number: string | null;

  address_supplement?: string | null;
  street_address: string | null;
  city: string | null;
  state: string | null;
  zip_code: string | null;

  primary_language: string | null;
  needs_interpreter: boolean | null;

  location: string | null;
  location_detailed: string | null;
  wants_membership: boolean | null;
  selected_program: string | null;
  can_travel: boolean | null;
  has_medical_records: string | null;
  records_in_accepted_language: boolean | null;
  has_travel_documents: boolean | null;

  currently_in_treatment: boolean | null;
  has_health_risk_for_travel: boolean | null;

  primary_concern_text: string | null;
  additional_concerns: string | null;

  services: string[];
  has_insurance: boolean | null;
  insurance_covers_germany: string | null;
  insurance_provider: string | null;
  insurance_number: string | null;
  insurance_type: "private" | "public" | "self_pay" | "foreign" | null;

  trusted_contact_name: string | null;
  trusted_contact_phone: string | null;
  trusted_contact_email: string | null;
  trusted_contact_relation: string | null;
  trusted_contact_birth_date: string | null;
  trusted_contact_address: string | null;
  trusted_contacts: LeadTrustedContact[];

  requested_specialties: string[];
  wizard_state: Record<string, unknown> | null;

  preferred_location: string | null;
  visit_timing: string | null;
  message: string | null;

  consent_automated_contact: boolean;
  consent_healthcare: boolean;
  consent_opt_out: boolean;
  consent_privacy_practices: boolean;

  raw_payload: unknown;
  locale: string | null;
  converted_patient_id: string | null;
  intake_model: "legacy" | "patient_first";
  prospect_patient_id: string | null;
  /** Patient number (PT-…) of the existing patient of a repeat intake. */
  repeat_patient_pid?: string | null;
  referrer_patient_id: string | null;
  referrer_patient_pid: string | null;
  referrer_patient_name: string | null;
  prospect_patient_lifecycle: "prospective" | "active" | "inactive" | null;
  prospect_case_id: string | null;
  notes: string | null;
  /** Staff-only comment of the services step: never shown to the client (owner 2026-11-02). */
  services_internal_note?: string | null;
  user_agent: string | null;
  updated_at: string;
  readiness: LeadReadiness;
  failed_outcome: FailedLeadOutcome;
  lifecycle: LeadLifecycle;
  /**
   * «Новая заявка для этого человека»: the relation / trusted contact this
   * lead was prefilled from (leads.source_*; migration 20261025140000).
   */
  source_relation_id?: string | null;
  source_contact_lead_id?: string | null;
  source_contact_id?: string | null;
  /**
   * The source's own PEP answer (e.g. the child's questionnaire named this
   * person a PEP), recomputed on every read: a hint to ask again, never an answer.
   */
  source_pep_hint?: "yes" | "no" | null;

  attachments: LeadAttachment[];
  /**
   * Set for a role without medical access (Sales): the server left out the
   * request text, specialties, notes, questionnaire answers and uploads,
   * insurance and the wizard state, so the screens hide those blocks.
   */
  medical_fields_hidden?: boolean;
}

export interface LeadTrustedContact {
  id: string;
  related_patient_id: string | null;
  name: string;
  phone: string | null;
  email: string | null;
  relation: string | null;
  birth_date: string | null;
  address: string | null;
  /** Scope of information for the consent form (codes of `CONSENT_RECIPIENT_SCOPES`), staff-recorded. */
  scope_codes?: string[] | null;
}

export interface StatusCount {
  status: string;
  count: number;
}

/**
 * The person a new lead is prefilled from: a relation recorded on a patient or
 * a trusted contact of an open lead. The server copies identity data only
 * (never answers, scans, consents or signatures) into the empty fields.
 */
export type LeadSourcePerson =
  | { patient_id: string; relation_id: string }
  | { lead_id: string; contact_id: string };

/** What `POST /leads` filled from `source_person`; `hints` are read-only for staff. */
export interface LeadPrefilledFromSource {
  fields: string[];
  hints?: {
    pep_self?: "yes" | "no" | null;
    sanctions_links?: unknown;
    identity_document_id?: string | null;
  } | null;
}

export interface CreateLeadBody {
  creation_key?: string;
  repeat_patient_id?: string;
  source_person?: LeadSourcePerson;
  first_name: string;
  last_name: string;
  email?: string | null;
  phone?: string | null;
  date_of_birth?: string | null;
  trusted_contacts?: LeadTrustedContact[];
  source?: string | null;
  country?: string | null;
  /** Staff's own remark (`leads.services_internal_note`): the client never sees it. */
  internal_note?: string | null;
  /** A minor's custody stated by staff with the new lead (a guardian can be named only under "guardian"). */
  custody?: "joint" | "sole_parent" | "guardian";
}
