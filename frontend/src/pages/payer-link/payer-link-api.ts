import { buildApiUrl } from "@/lib/api";
import type { LeadPayerSignaturePackage } from "@/pages/patient-lead/lead-request-api";

export type PayerType = "person" | "company" | "organisation" | "insurance";

export type PayerSignaturePackage = LeadPayerSignaturePackage;

export type PayerLinkInfo = {
  state: "code_required" | "active" | "submitted";
  patient_name: string;
  payer_type: PayerType;
  email_masked: string;
  language: string | null;
  expires_at: string | null;
  code_sent_at: string | null;
  code_pending?: boolean;
  session_valid: boolean;
  signature_package?: PayerSignaturePackage | null;
};

export type PayerCodeStatus = Pick<PayerLinkInfo, "code_pending" | "code_sent_at">;

export type PayerCodeSent = { sent_at: string | null; resend_after_seconds: number | null };

export type PayerBeneficialOwner = {
  first_name: string | null;
  last_name: string | null;
  date_of_birth: string | null;
  birth_place: string | null;
  citizenships?: string[] | null;
  address_supplement?: string | null;
  street: string | null;
  zip: string | null;
  city: string | null;
  country: string | null;
  share_percent: number | string | null;
};

export type PayerAnswers = {
  salutation: string | null;
  first_name: string | null;
  last_name: string | null;
  former_names: string | null;
  date_of_birth: string | null;
  birth_place: string | null;
  birth_country: string | null;
  citizenships: string[] | null;
  address_supplement?: string | null;
  street: string | null;
  zip: string | null;
  city: string | null;
  country: string | null;
  habitual_residence_country: string | null;
  phone: string | null;
  language: string | null;
  id_document_type: string | null;
  id_document_number: string | null;
  id_issuing_authority: string | null;
  id_issuing_country: string | null;
  id_issued_on: string | null;
  id_valid_until: string | null;
  organisation_name: string | null;
  legal_form?: string | null;
  vat_id?: string | null;
  payment_reason?: string | null;
  register_court: string | null;
  register_number: string | null;
  representative_first_name: string | null;
  representative_last_name: string | null;
  representative_role: string | null;
  representative_citizenships?: string[] | null;
  beneficial_owners: PayerBeneficialOwner[] | null;
  beneficial_owners_none: boolean | null;
  relationship_kind: string | null;
  relationship: string | null;
  occupation: string | null;
  industry: string | null;
  funds_sources: string[] | null;
  funds_description: string | null;
  pep_self: boolean | null;
  pep_self_details: string | null;
  pep_related: boolean | null;
  pep_related_details: string | null;
  sanctions_links: boolean | null;
  sanctions_links_details: string | null;
};

export type PayerPaymentRoute = {
  payment_method: string | null;
  payment_method_details: string | null;
  account_country: string | null;
  account_holder: string | null;
  bank_name: string | null;
  via_third_party: boolean | null;
  via_third_party_details: string | null;
  account_holder_suggestion: string | null;
  asked: boolean;
};

export type PayerDocument = {
  id: string;
  file_name: string | null;
  size_bytes: number | null;
  mime_type: string | null;
  uploaded_at: string | null;
  reviewed: boolean;
  can_delete: boolean;
  register_extract?: boolean;
};

export type PayerQuestionnaire = {
  patient_name: string;
  source: "link" | "cabinet";
  payer_type: PayerType;
  state: "draft" | "submitted";
  email: string | null;
  email_confirmed_at: string | null;
  privacy: { acknowledged_at: string | null; text_version: string | null; contact_channels: string[] | null };
  answers: PayerAnswers;
  payment_route: PayerPaymentRoute | null;
  identity_documents: PayerDocument[] | null;
  funds_proof_documents: PayerDocument[] | null;
  funds_proof_required: boolean;
  funds_required?: boolean;
  register_extract_on_file?: boolean;
  funds_source_options?: string[] | null;
  missing_for_submit: string[] | null;
  declared_correct_at: string | null;
  submitted_at: string | null;
  signature_package?: PayerSignaturePackage | null;
};

export type PayerVerified = { session: string; session_expires_at: string | null; questionnaire: PayerQuestionnaire };

export type PayerAnswersPatch = Record<string, unknown>;

export class PayerLinkError extends Error {
  readonly status: number;
  readonly code: string;
  readonly body: Record<string, unknown>;

  constructor(status: number, code: string, body: Record<string, unknown> = {}) {
    super(code || `HTTP ${status}`);
    this.name = "PayerLinkError";
    this.status = status;
    this.code = code;
    this.body = body;
  }
}

export const NETWORK_ERROR_STATUS = 0;

export type PayerCredentials = {
  link: () => string | null;
  session: () => string | null;
};

const REQUEST_TIMEOUT_MS = 30_000;
const UPLOAD_TIMEOUT_MS = 120_000;

type CallOptions = {
  method?: "GET" | "POST" | "DELETE";
  json?: unknown;
  form?: FormData;
  withSession?: boolean;
  timeoutMs?: number;
};

function parseOptionalJson(text: string): unknown {
  if (!text) return null;
  try {
    return JSON.parse(text);
  } catch {
    return null;
  }
}

function errorFromBody(status: number, body: unknown): PayerLinkError {
  const record = body && typeof body === "object" ? (body as Record<string, unknown>) : {};
  const code = typeof record.code === "string" ? record.code : "";
  return new PayerLinkError(status, code, record);
}

async function call(credentials: PayerCredentials, path: string, options: CallOptions = {}): Promise<unknown> {
  const link = credentials.link();
  if (!link) throw new PayerLinkError(401, "link_missing");
  const headers = new Headers({ Accept: "application/json", "X-Payer-Link": link });
  if (options.withSession) {
    const session = credentials.session();
    if (!session) throw new PayerLinkError(401, "session_required");
    headers.set("X-Payer-Session", session);
  }
  let body: BodyInit | undefined;
  if (options.form) body = options.form;
  else if (options.json !== undefined) {
    headers.set("Content-Type", "application/json");
    body = JSON.stringify(options.json);
  }
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), options.timeoutMs ?? REQUEST_TIMEOUT_MS);
  let response: Response;
  try {
    response = await fetch(buildApiUrl(path), {
      method: options.method ?? "GET",
      headers,
      body,
      credentials: "omit",
      cache: "no-store",
      referrerPolicy: "no-referrer",
      signal: controller.signal,
    });
  } catch {
    throw new PayerLinkError(NETWORK_ERROR_STATUS, "network");
  } finally {
    clearTimeout(timer);
  }
  if (!response.ok) {
    const errorText = await response.text().catch(() => "");
    throw errorFromBody(response.status, parseOptionalJson(errorText));
  }
  const text = await response.text().catch(() => "");
  return parseOptionalJson(text);
}

export function isQuestionnaire(value: unknown): value is PayerQuestionnaire {
  return Boolean(value && typeof value === "object" && "answers" in value && "payer_type" in value);
}

export type PayerLinkClient = ReturnType<typeof createPayerLinkClient>;

export function createPayerLinkClient(credentials: PayerCredentials) {
  const base = "/public/payer-link";

  async function questionnaire(): Promise<PayerQuestionnaire> {
    const result = await call(credentials, `${base}/questionnaire`, { withSession: true });
    if (!isQuestionnaire(result)) throw new PayerLinkError(500, "invalid_response");
    return result;
  }

  async function writeThenQuestionnaire(path: string, options: CallOptions): Promise<PayerQuestionnaire> {
    const result = await call(credentials, path, { ...options, withSession: true });
    return isQuestionnaire(result) ? result : questionnaire();
  }

  return {
    info: async (withSession: boolean): Promise<PayerLinkInfo> =>
      (await call(credentials, base, { withSession })) as PayerLinkInfo,
    requestCode: async (language?: string): Promise<PayerCodeSent> =>
      (await call(credentials, `${base}/code`, { method: "POST", json: language ? { language } : {} })) as PayerCodeSent,
    codeStatus: async (): Promise<PayerCodeStatus> =>
      (await call(credentials, `${base}/code-status`)) as PayerCodeStatus,
    verifyCode: async (code: string): Promise<PayerVerified> =>
      (await call(credentials, `${base}/verify`, { method: "POST", json: { code } })) as PayerVerified,
    questionnaire,
    consent: (contactChannels: string[], language: string) =>
      writeThenQuestionnaire(`${base}/consent`, {
        method: "POST",
        json: { acknowledged: true, contact_channels: contactChannels, language },
      }),
    saveAnswers: (patch: PayerAnswersPatch) =>
      writeThenQuestionnaire(`${base}/questionnaire`, { method: "POST", json: patch }),
    uploadIdentityDocument: (file: File) => {
      const form = new FormData();
      form.append("file", file);
      return writeThenQuestionnaire(`${base}/identity-document`, { method: "POST", form, timeoutMs: UPLOAD_TIMEOUT_MS });
    },
    canUploadRegisterExtract: true,
    uploadRegisterExtract: (file: File) => {
      const form = new FormData();
      form.append("file", file);
      return writeThenQuestionnaire(`${base}/register-extract`, { method: "POST", form, timeoutMs: UPLOAD_TIMEOUT_MS });
    },
    uploadFundsProof: (file: File) => {
      const form = new FormData();
      form.append("file", file);
      return writeThenQuestionnaire(`${base}/funds-proof`, { method: "POST", form, timeoutMs: UPLOAD_TIMEOUT_MS });
    },
    recognizeIdentityDocument: (documentId: string): Promise<unknown> =>
      call(credentials, `${base}/documents/${encodeURIComponent(documentId)}/identity-recognition`, {
        method: "POST",
        withSession: true,
        timeoutMs: UPLOAD_TIMEOUT_MS,
      }),
    withdrawDocument: (documentId: string) =>
      writeThenQuestionnaire(`${base}/documents/${encodeURIComponent(documentId)}`, { method: "DELETE" }),
    submit: () => writeThenQuestionnaire(`${base}/submit`, { method: "POST", json: { declared_correct: true } }),
  };
}
