import { apiFetch, clearApiCache } from "@/lib/api";
import type { ConsentFormChoices, ConsentRecipient, StaffConsentChannel } from "@/pages/patient-lead/lead-request-api";

export type PatientConsentHistoryEntry = {
  id: string;
  chosen_at: string;
  source: string;
  access_kind: string;
  recorded_how: StaffConsentChannel | null;
  recorded_note?: string | null;
  chosen_by_name?: string | null;
  choices: ConsentFormChoices;
  recipients_count: number;
  signed: boolean;
};

export type PatientConsentDocument = {
  id: string;
  template_id: string | null;
  title: string | null;
  signed_at: string | null;
  created_at: string;
  needs_new_version: boolean;
  awaiting_confirmation?: boolean;
};

export type PatientConsentState = {
  patient_id: string;
  version: string;
  max_recipients: number;
  minor: boolean;
  can_edit: boolean;
  requested: {
    id: string;
    choices: ConsentFormChoices;
    recipients: ConsentRecipient[];
    disclosure_consent_given: boolean;
  } | null;
  effective: { choices: ConsentFormChoices; recipients: ConsentRecipient[] };
  pending: { options: (keyof ConsentFormChoices)[]; recipients: boolean[] };
  history: PatientConsentHistoryEntry[];
  documents: PatientConsentDocument[];
  disclosure_text: string;
  saved_id?: string;
  renewed_document_ids?: string[];
};

export type PatientConsentChange = {
  choices: ConsentFormChoices;
  recipients: ConsentRecipient[];
  consent_given: boolean;
  version: string;
  language: string;
  recorded_how?: StaffConsentChannel;
  recorded_note?: string;
};

const staffPath = (patientId: string) => `/patients/${encodeURIComponent(patientId)}/consent-choices`;

export function fetchPatientConsentState(patientId: string | null, lang: string): Promise<PatientConsentState> {
  const path = patientId ? staffPath(patientId) : "/me/consent-choices";
  return apiFetch<PatientConsentState>(`${path}?lang=${encodeURIComponent(lang)}`, { forceFresh: true });
}

export async function savePatientConsentChange(patientId: string | null, change: PatientConsentChange): Promise<PatientConsentState> {
  const saved = await apiFetch<PatientConsentState>(patientId ? staffPath(patientId) : "/me/consent-choices", {
    method: "POST",
    body: JSON.stringify(change),
  });
  clearApiCache("/documents");
  clearApiCache("/patients");
  return saved;
}
