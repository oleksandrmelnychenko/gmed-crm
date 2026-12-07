import { apiFetch } from "@/lib/api";

import {
  normalizeLeadRepresentation,
  type LeadCustody,
  type LeadRepresentation,
} from "./lead-portal-intake-api";

const base = (leadId: string) => `/leads/${encodeURIComponent(leadId)}`;

/** Both staff endpoints answer `{ "representation": … }`; null when the answer is not one. */
function representationOf(value: unknown): LeadRepresentation | null {
  const record = value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
  return normalizeLeadRepresentation(record?.representation);
}

/**
 * Staff state who represents a minor (both parents, one parent alone, a
 * guardian). Nobody is removed by it; the server refuses it for an adult.
 * `custodianId`: with one parent alone, the parent who keeps the custody (QA 2026-11-30, B-3).
 */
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

/**
 * Removes the GwG data of one representative (what was entered in the cabinet
 * and the links to the uploads). The trusted contact and the documents stay;
 * the contact can then be removed in the wizard as usual.
 */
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

/** A representative's data staff correct in the wizard (owner 2026-10-24). */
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

/**
 * Saves a representative's birth place and country, citizenships and address.
 * `base` is what the form loaded: a value staff left as loaded is not written,
 * so a change made in the cabinet meanwhile stays.
 */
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

/** What a representative's identity scan gives (owner 2026-11-10): the name parts and a citizenship list. */
export type RepresentativeScanDetails = {
  first_name?: string;
  last_name?: string;
  citizenships?: string[];
};

/**
 * Saves what staff took from a representative's identity scan. The name
 * goes as its parts, so a surname of several words stays whole; only what
 * differs from `loaded` is written (as in [`updateLeadRepresentativeDetails`]).
 */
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

/** Removes a contact and its access to this request in one server transaction. */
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
