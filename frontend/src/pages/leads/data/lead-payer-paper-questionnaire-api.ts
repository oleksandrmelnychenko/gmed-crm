import { apiFetch, ApiRequestError } from "@/lib/api";
import {
  isQuestionnaire,
  PayerLinkError,
  type PayerAnswersPatch,
  type PayerLinkClient,
  type PayerQuestionnaire,
} from "@/pages/payer-link/payer-link-api";

export type StaffPayerQuestionnaire = PayerQuestionnaire & {
  entered_by_staff?: boolean;
  check_level?: number;
  updated_at?: string | null;
};

const UPLOAD_TIMEOUT_MS = 120_000;

function base(leadId: string) {
  return `/leads/${encodeURIComponent(leadId)}/payer-questionnaire`;
}

export function asPayerLinkError(cause: unknown): PayerLinkError {
  if (cause instanceof PayerLinkError) return cause;
  if (cause instanceof ApiRequestError) {
    const body = (cause.body ?? {}) as Record<string, unknown>;
    const code = typeof body.code === "string" ? body.code : cause.code ?? "";
    return new PayerLinkError(cause.status ?? 500, code, body);
  }
  return new PayerLinkError(0, "network");
}

async function call(path: string, init: Parameters<typeof apiFetch>[1] = {}): Promise<StaffPayerQuestionnaire> {
  try {
    const result = await apiFetch<unknown>(path, { forceFresh: true, ...init });
    if (!isQuestionnaire(result)) throw new PayerLinkError(500, "invalid_response");
    return result as StaffPayerQuestionnaire;
  } catch (cause) {
    throw asPayerLinkError(cause);
  }
}

function upload(path: string, file: File) {
  const form = new FormData();
  form.append("file", file);
  return call(path, { method: "POST", body: form, timeoutMs: UPLOAD_TIMEOUT_MS });
}

export function fetchStaffPayerQuestionnaire(leadId: string) {
  return call(base(leadId));
}

export function reopenStaffPayerQuestionnaire(leadId: string) {
  return call(`${base(leadId)}/reopen`, { method: "POST" });
}

export function saveStaffPayerAnswers(leadId: string, patch: PayerAnswersPatch) {
  return call(base(leadId), { method: "POST", body: JSON.stringify(patch) });
}

export function saveStaffPayerIdentityDocumentData(
  leadId: string,
  input: Record<string, string | boolean | null>,
  options: { keepalive?: boolean } = {},
) {
  return apiFetch<unknown>(`${base(leadId)}/identity-document-data`, { method: "PUT", body: JSON.stringify(input), ...options });
}

export function createStaffPayerClient(leadId: string): PayerLinkClient {
  const unavailable = () => Promise.reject(new PayerLinkError(400, "not_available"));
  return {
    info: unavailable,
    requestCode: unavailable,
    codeStatus: unavailable,
    verifyCode: unavailable,
    questionnaire: () => fetchStaffPayerQuestionnaire(leadId),
    consent: (contactChannels: string[], language: string) =>
      call(`${base(leadId)}/consent`, {
        method: "POST",
        body: JSON.stringify({ acknowledged: true, contact_channels: contactChannels, language }),
      }),
    saveAnswers: (patch: PayerAnswersPatch) => saveStaffPayerAnswers(leadId, patch),
    uploadIdentityDocument: (file: File) => upload(`${base(leadId)}/identity-document`, file),
    uploadFundsProof: (file: File) => upload(`${base(leadId)}/funds-proof`, file),
    canUploadRegisterExtract: false,
    uploadRegisterExtract: unavailable,
    recognizeIdentityDocument: (documentId: string) =>
      apiFetch<unknown>(`/documents/${encodeURIComponent(documentId)}/identity-recognition`, {
        method: "POST",
        timeoutMs: 90_000,
      }),
    withdrawDocument: unavailable,
    submit: () => call(`${base(leadId)}/submit`, { method: "POST", body: JSON.stringify({ declared_correct: true }) }),
  } as PayerLinkClient;
}
