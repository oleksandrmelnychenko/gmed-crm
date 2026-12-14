import type { CaseRosterItem } from "@/components/cases-roster-section";
import { apiFetch } from "@/lib/api";

import type {
  CaseDetail,
  CaseTextSnippet,
  DoctorOption,
  PatientOption,
} from "../model/types";

type JsonPayload = Record<string, unknown>;

const CASE_LOOKUPS_CACHE_TTL_MS = 60_000;
const CASE_STATIC_META_CACHE_TTL_MS = 300_000;

function postJson<T>(path: string, payload: JsonPayload = {}) {
  return apiFetch<T>(path, {
    method: "POST",
    body: JSON.stringify(payload),
  });
}

type RequestOptions = {
  signal?: AbortSignal;
};

export async function fetchCaseLookups(options?: RequestOptions) {
  const [patients, doctors] = await Promise.all([
    apiFetch<PatientOption[]>("/patients", {
      cacheTtlMs: CASE_LOOKUPS_CACHE_TTL_MS,
      signal: options?.signal,
    }).catch(() => []),
    fetchCaseDoctors(options).catch(() => []),
  ]);
  return { patients, doctors };
}

export function fetchCaseDoctors(options?: RequestOptions) {
  return apiFetch<DoctorOption[]>("/cases/meta/doctors", {
    cacheTtlMs: CASE_STATIC_META_CACHE_TTL_MS,
    signal: options?.signal,
  });
}

export function fetchCaseTextSnippets(options?: RequestOptions) {
  return apiFetch<CaseTextSnippet[]>("/cases/text-snippets", {
    cacheTtlMs: CASE_STATIC_META_CACHE_TTL_MS,
    signal: options?.signal,
  });
}

export function fetchCases(path: string, options?: RequestOptions) {
  return apiFetch<CaseRosterItem[]>(path, {
    signal: options?.signal,
  });
}

export function fetchCaseDetail(caseId: string, options?: RequestOptions) {
  return apiFetch<CaseDetail>(`/cases/${caseId}`, {
    signal: options?.signal,
  });
}

export function createCase(payload: JsonPayload) {
  return postJson<{ id: string }>("/cases", payload);
}

export function saveCaseTextSnippet(snippetId: string, payload: JsonPayload) {
  const path = snippetId
    ? `/cases/text-snippets/${snippetId}/update`
    : "/cases/text-snippets";
  return postJson<void>(path, payload);
}

export function saveCaseOverview(caseId: string, payload: JsonPayload) {
  return postJson(`/cases/${caseId}/anamnesis`, payload);
}

export function completeCaseIntake(
  caseId: string,
  completed = true,
  fields: JsonPayload = {},
) {
  return postJson<{ ok: boolean; intake_completed_at: string | null }>(
    `/cases/${caseId}/intake-completion`,
    { ...fields, completed },
  );
}

export function saveCasePain(caseId: string, payload: JsonPayload) {
  return postJson(`/cases/${caseId}/pain`, payload);
}

export function saveCaseSymptome(caseId: string, payload: JsonPayload) {
  return postJson(`/cases/${caseId}/symptome`, payload);
}

export function saveCaseCardiology(caseId: string, payload: JsonPayload) {
  return postJson(`/cases/${caseId}/cardiology`, payload);
}

export function saveCaseGastroenterology(caseId: string, payload: JsonPayload) {
  return postJson(`/cases/${caseId}/gastroenterology`, payload);
}

export function saveCaseOrthopedics(caseId: string, payload: JsonPayload) {
  return postJson(`/cases/${caseId}/orthopedics`, payload);
}

export function saveCaseNeurology(caseId: string, payload: JsonPayload) {
  return postJson(`/cases/${caseId}/neurology`, payload);
}

export function saveCasePulmonology(caseId: string, payload: JsonPayload) {
  return postJson(`/cases/${caseId}/pulmonology`, payload);
}

export function saveCaseUrology(caseId: string, payload: JsonPayload) {
  return postJson(`/cases/${caseId}/urology`, payload);
}
