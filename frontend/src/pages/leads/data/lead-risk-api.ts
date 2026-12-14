import { apiFetch } from "@/lib/api";

import { normalizeLeadRiskAssessment, type RiskDecisionKind } from "../model/lead-risk-assessment";

const base = (leadId: string) => `/leads/${encodeURIComponent(leadId)}`;

const send = (method: "POST" | "PUT", body: unknown): RequestInit => ({
  method,
  headers: { "Content-Type": "application/json" },
  body: JSON.stringify(body),
});

export async function fetchLeadRiskAssessment(leadId: string) {
  return normalizeLeadRiskAssessment(
    await apiFetch<unknown>(`${base(leadId)}/risk-assessment`, { forceFresh: true }),
  );
}

export async function postLeadRiskDecision(
  leadId: string,
  input: { decision: RiskDecisionKind; reason: string; blocks?: string[] },
) {
  const body: Record<string, unknown> = { decision: input.decision, reason: input.reason.trim() };
  if (input.decision === "request_more") body.blocks = input.blocks ?? [];
  return apiFetch<unknown>(`${base(leadId)}/risk-assessment/decisions`, send("POST", body));
}

export async function confirmLeadRiskDecision(leadId: string, decisionId: string, reason: string) {
  return apiFetch<unknown>(
    `${base(leadId)}/risk-assessment/decisions/${encodeURIComponent(decisionId)}/confirm`,
    send("POST", { reason: reason.trim() }),
  );
}

export async function withdrawLeadRiskDecision(leadId: string, decisionId: string, reason: string) {
  return apiFetch<unknown>(
    `${base(leadId)}/risk-assessment/decisions/${encodeURIComponent(decisionId)}/withdraw`,
    send("POST", { reason: reason.trim() }),
  );
}

export async function acknowledgeUncountedParent(leadId: string, representativeId: string) {
  return apiFetch<unknown>(
    `${base(leadId)}/risk-assessment/uncounted-parents/${encodeURIComponent(representativeId)}/acknowledge`,
    send("POST", {}),
  );
}

export async function restartLeadRiskAssessment(leadId: string) {
  return apiFetch<unknown>(`${base(leadId)}/risk-assessment/restart`, send("POST", {}));
}

export type IdentityDocumentDataInput = {
  id_document_type: string | null;
  id_document_number: string | null;
  id_issuing_authority: string | null;
  id_issuing_country: string | null;
  id_issued_on: string | null;
  id_valid_until: string | null;
  id_document_unreadable: boolean;
};

export type IdentityDocumentSaveOptions = { keepalive?: boolean };

export async function saveLeadIdentityDocumentData(
  leadId: string,
  input: IdentityDocumentDataInput,
  options: IdentityDocumentSaveOptions = {},
) {
  return apiFetch<unknown>(`${base(leadId)}/identity-document-data`, { ...send("PUT", input), ...options });
}

export async function saveRepresentativeIdentityDocumentData(
  leadId: string,
  representativeId: string,
  input: IdentityDocumentDataInput,
  options: IdentityDocumentSaveOptions = {},
) {
  return apiFetch<unknown>(
    `${base(leadId)}/representatives/${encodeURIComponent(representativeId)}/identity-document-data`,
    { ...send("PUT", input), ...options },
  );
}

export type RepresentativeUploadKind = "identity" | "authority";

export async function uploadRepresentativeDocument(
  leadId: string,
  representativeId: string,
  kind: RepresentativeUploadKind,
  file: File,
) {
  const form = new FormData();
  form.append("file", file);
  const part = kind === "authority" ? "authority-document" : "identity-document";
  return apiFetch<unknown>(
    `${base(leadId)}/representatives/${encodeURIComponent(representativeId)}/${part}`,
    { method: "POST", body: form },
  );
}
