import { apiFetch } from "@/lib/api";

import {
  normalizeLeadRepresentation,
  type LeadCustody,
  type LeadRepresentation,
} from "./lead-portal-intake-api";

const base = (leadId: string) => `/leads/${encodeURIComponent(leadId)}`;

function representationOf(value: unknown): LeadRepresentation | null {
  const record = value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
  return normalizeLeadRepresentation(record?.representation);
}

export async function setLeadCustody(
  leadId: string,
  custody: LeadCustody,
  custodianId?: string | null,
): Promise<LeadRepresentation | null> {
  return representationOf(
    await apiFetch<unknown>(`${base(leadId)}/representation`, {
      method: "POST",
      body: JSON.stringify(custody === "sole_parent" && custodianId ? { custody, custodian_id: custodianId } : { custody }),
    }),
  );
}

export async function removeLeadRepresentativeData(
  leadId: string,
  representativeId: string,
): Promise<LeadRepresentation | null> {
  return representationOf(
    await apiFetch<unknown>(`${base(leadId)}/representatives/${encodeURIComponent(representativeId)}`, {
      method: "DELETE",
    }),
  );
}

export type RepresentativeDetails = {
  birth_place: string;
  birth_country: string;
  citizenships: string[];
  address_supplement?: string;
  street: string;
  zip: string;
  city: string;
  country: string;
};

export async function updateLeadRepresentativeDetails(
  leadId: string,
  representativeId: string,
  values: RepresentativeDetails,
  loaded: RepresentativeDetails,
): Promise<LeadRepresentation | null> {
  return representationOf(
    await apiFetch<unknown>(`${base(leadId)}/representatives/${encodeURIComponent(representativeId)}/details`, {
      method: "PUT",
      body: JSON.stringify({ values, base: loaded }),
    }),
  );
}

export type RepresentativeScanDetails = {
  first_name?: string;
  last_name?: string;
  citizenships?: string[];
};

export async function updateLeadRepresentativeFromScan(
  leadId: string,
  representativeId: string,
  values: RepresentativeScanDetails,
  loaded: RepresentativeScanDetails,
): Promise<LeadRepresentation | null> {
  return representationOf(
    await apiFetch<unknown>(`${base(leadId)}/representatives/${encodeURIComponent(representativeId)}/details`, {
      method: "PUT",
      body: JSON.stringify({ values, base: loaded }),
    }),
  );
}

export async function removeLeadTrustedContact(
  leadId: string,
  contactId: string,
): Promise<LeadRepresentation | null> {
  return representationOf(
    await apiFetch<unknown>(`${base(leadId)}/trusted-contacts/${encodeURIComponent(contactId)}`, {
      method: "DELETE",
    }),
  );
}
