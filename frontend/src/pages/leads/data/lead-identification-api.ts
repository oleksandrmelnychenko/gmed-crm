import { apiFetch } from "@/lib/api";

import {
  normalizeLeadIdentificationStatus,
  type IdentificationSubject,
} from "../model/lead-identification";

export async function fetchLeadIdentificationStatus(leadId: string) {
  return normalizeLeadIdentificationStatus(
    await apiFetch<unknown>(`/leads/${leadId}/identification-status`, { forceFresh: true }),
  );
}

export function identificationSubjectPath(subject: IdentificationSubject): string {
  return subject.split(":").map(encodeURIComponent).join(":");
}

export async function setLeadOwnAccountPayment(
  leadId: string,
  subject: IdentificationSubject,
  confirmed: boolean,
) {
  return normalizeLeadIdentificationStatus(
    await apiFetch<unknown>(
      `/leads/${leadId}/identification-status/${identificationSubjectPath(subject)}/own-account-payment`,
      {
        method: "POST",
        body: JSON.stringify({ confirmed }),
      },
    ),
  );
}
