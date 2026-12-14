import { normalizeCitizenships } from "@/components/ui/citizenship-multi-select";
import { PERSON_CITY_MAX, oneLine } from "@/lib/person-fields";

import type { LeadRepresentative } from "../data/lead-portal-intake-api";
import type { RepresentativeDetails } from "../data/lead-representation-api";
import type { LeadGuardianCandidate } from "../data/leads-api";

export function representativeDetailsOf(person: Pick<LeadRepresentative, "birth_place" | "birth_country" | "citizenships" | "address_supplement" | "street" | "zip" | "city" | "country">): RepresentativeDetails {
  return {
    birth_place: person.birth_place ?? "",
    birth_country: person.birth_country ?? "",
    citizenships: normalizeCitizenships(person.citizenships ?? []),
    address_supplement: person.address_supplement ?? "",
    street: person.street ?? "",
    zip: person.zip ?? "",
    city: person.city ?? "",
    country: person.country ?? "",
  };
}

const TEXT_KEYS = ["birth_place", "birth_country", "address_supplement", "street", "zip", "city", "country"] as const;

function sameDetail(key: keyof RepresentativeDetails, a: RepresentativeDetails, b: RepresentativeDetails): boolean {
  return key === "citizenships"
    ? normalizeCitizenships(a.citizenships).join() === normalizeCitizenships(b.citizenships).join()
    : oneLine(a[key] ?? "") === oneLine(b[key] ?? "");
}

export function representativeDetailsChanged(draft: RepresentativeDetails, loaded: RepresentativeDetails): boolean {
  return TEXT_KEYS.some((key) => !sameDetail(key, draft, loaded)) || !sameDetail("citizenships", draft, loaded);
}

export function mergeRepresentativeDetails(
  draft: RepresentativeDetails,
  loaded: RepresentativeDetails,
  fresh: RepresentativeDetails,
): { draft: RepresentativeDetails; loaded: RepresentativeDetails; changedMeanwhile: boolean; conflict: boolean } {
  const nextDraft = { ...draft };
  const nextLoaded = { ...loaded };
  let changedMeanwhile = false;
  let conflict = false;
  for (const key of [...TEXT_KEYS, "citizenships"] as const) {
    const serverChanged = !sameDetail(key, loaded, fresh);
    if (serverChanged) changedMeanwhile = true;
    if (sameDetail(key, draft, loaded)) {
      (nextDraft as Record<string, unknown>)[key] = fresh[key];
      (nextLoaded as Record<string, unknown>)[key] = fresh[key];
    } else if (serverChanged) {
      conflict = true;
    }
  }
  return { draft: nextDraft, loaded: nextLoaded, changedMeanwhile, conflict };
}

export function representativeDetailsErrors(draft: RepresentativeDetails, loaded: RepresentativeDetails): Partial<Record<keyof RepresentativeDetails, "too_long">> {
  const errors: Partial<Record<keyof RepresentativeDetails, "too_long">> = {};
  if (oneLine(draft.city) !== oneLine(loaded.city) && oneLine(draft.city).length > PERSON_CITY_MAX) errors.city = "too_long";
  if (oneLine(draft.birth_place) !== oneLine(loaded.birth_place) && oneLine(draft.birth_place).length > 200) errors.birth_place = "too_long";
  if (oneLine(draft.address_supplement ?? "") !== oneLine(loaded.address_supplement ?? "") && oneLine(draft.address_supplement ?? "").length > 200) errors.address_supplement = "too_long";
  if (oneLine(draft.street) !== oneLine(loaded.street) && oneLine(draft.street).length > 200) errors.street = "too_long";
  if (oneLine(draft.zip) !== oneLine(loaded.zip) && oneLine(draft.zip).length > 20) errors.zip = "too_long";
  return errors;
}

export function guardianCandidateDetails(candidate: Pick<LeadGuardianCandidate, "contact_hidden" | "address_supplement" | "street" | "zip" | "city" | "country" | "citizenships" | "birth_place" | "birth_country">): RepresentativeDetails | null {
  if (candidate.contact_hidden) return null;
  const details = representativeDetailsOf({
    birth_place: candidate.birth_place ?? null,
    birth_country: candidate.birth_country ?? null,
    citizenships: candidate.citizenships ?? [],
    address_supplement: candidate.address_supplement ?? null,
    street: candidate.street ?? null,
    zip: candidate.zip ?? null,
    city: candidate.city ?? null,
    country: candidate.country ?? null,
  });
  return representativeDetailsChanged(details, EMPTY_REPRESENTATIVE_DETAILS) ? details : null;
}

export function fillEmptyRepresentativeDetails(
  current: RepresentativeDetails,
  values: RepresentativeDetails,
  previous?: RepresentativeDetails | null,
): { details: RepresentativeDetails; filled: (keyof RepresentativeDetails)[] } {
  const details = { ...current };
  const filled: (keyof RepresentativeDetails)[] = [];
  for (const key of [...TEXT_KEYS, "citizenships"] as const) {
    const empty = key === "citizenships" ? current.citizenships.length === 0 : oneLine(current[key] ?? "") === "";
    const fromPrevious = Boolean(previous) && !empty && sameDetail(key, current, previous!);
    if (!empty && !fromPrevious) continue;
    const hasValue = key === "citizenships" ? values.citizenships.length > 0 : oneLine(values[key] ?? "") !== "";
    if (!hasValue) {
      if (fromPrevious) {
        (details as Record<string, unknown>)[key] = EMPTY_REPRESENTATIVE_DETAILS[key];
      }
      continue;
    }
    (details as Record<string, unknown>)[key] = key === "citizenships" ? normalizeCitizenships(values.citizenships) : values[key];
    filled.push(key);
  }
  return { details, filled };
}

export const EMPTY_REPRESENTATIVE_DETAILS: RepresentativeDetails = {
  birth_place: "",
  birth_country: "",
  citizenships: [],
  address_supplement: "",
  street: "",
  zip: "",
  city: "",
  country: "",
};

export type PendingRepresentativeDetails = { id: string; values: RepresentativeDetails; base: RepresentativeDetails };

export function pendingRepresentativeDetailsReady(
  pending: ReadonlyMap<string, RepresentativeDetails>,
  representatives: readonly LeadRepresentative[],
): PendingRepresentativeDetails[] {
  if (pending.size === 0 || representatives.length === 0) return [];
  const representativesById = new Map<string, LeadRepresentative>();
  for (const item of representatives) {
    representativesById.set(item.id, item);
  }
  const ready: PendingRepresentativeDetails[] = [];
  for (const [id, values] of pending) {
    const person = representativesById.get(id);
    if (!person) continue;
    const base = representativeDetailsOf(person);
    if (!representativeDetailsChanged(values, base)) continue;
    ready.push({ id, values, base });
  }
  return ready;
}
