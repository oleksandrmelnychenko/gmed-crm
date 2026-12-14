import type { LeadRequest, RepresentativeCountryAnswers, RepresentativeCountryPatch } from "./lead-request-api";

export function representativeAnswersLocked(
  request: Pick<LeadRequest, "access_kind" | "representation">,
  representativeId: string,
): boolean {
  if (request.access_kind !== "guardian") return false;
  const known = request.representation?.representatives.find((value) => value.id === representativeId);
  return Boolean(known && !known.mine && known.email_locked_reason === "login");
}

export const REPRESENTATIVE_COUNTRY_FIELDS = [
  "birth_place", "birth_country",
  "residence_since", "stay_reason", "stay_reason_details", "pep_self", "pep_related", "sanctions_links",
  "pep_office", "pep_country", "pep_period", "pep_relationship", "pep_wealth_origin",
  "sanctions_link_name", "sanctions_link_kind", "sanctions_link_since_extent",
] as const satisfies readonly (keyof RepresentativeCountryAnswers)[];

export type RepresentativeCountryField = (typeof REPRESENTATIVE_COUNTRY_FIELDS)[number];
export type RepresentativeCountryDraft = Record<RepresentativeCountryField, string>;
export const REPRESENTATIVE_QUESTIONS = ["pep_self", "pep_related", "sanctions_links"] as const;

export function representativeCountryDraft(answers: Partial<RepresentativeCountryAnswers> = {}): RepresentativeCountryDraft {
  return Object.fromEntries(REPRESENTATIVE_COUNTRY_FIELDS.map((field) => {
    const value = answers[field];
    return [field, typeof value === "boolean" ? value ? "yes" : "no" : value ?? ""];
  })) as RepresentativeCountryDraft;
}

export function updateRepresentativeCountryDraft(draft: RepresentativeCountryDraft, field: RepresentativeCountryField, value: string): RepresentativeCountryDraft {
  const next = { ...draft, [field]: value };
  if (next.stay_reason !== "other") next.stay_reason_details = "";
  if (next.pep_related === "no") next.pep_relationship = "";
  if (next.pep_self === "no" && next.pep_related === "no") {
    for (const key of ["pep_office", "pep_country", "pep_period", "pep_relationship", "pep_wealth_origin"] as const) next[key] = "";
  }
  if (next.sanctions_links === "no") {
    for (const key of ["sanctions_link_name", "sanctions_link_kind", "sanctions_link_since_extent"] as const) next[key] = "";
  }
  return next;
}

export function representativeCountryPatch(before: RepresentativeCountryDraft, after: RepresentativeCountryDraft): RepresentativeCountryPatch {
  return Object.fromEntries(REPRESENTATIVE_COUNTRY_FIELDS.flatMap((field) => before[field] === after[field] ? [] : [[
    field, (REPRESENTATIVE_QUESTIONS as readonly string[]).includes(field)
      ? after[field] === "yes" ? true : after[field] === "no" ? false : null
      : after[field] || null,
  ]])) as RepresentativeCountryPatch;
}

export function withKnownBirth(
  draft: RepresentativeCountryDraft,
  known: { birth_place?: string | null; birth_country?: string | null } | null | undefined,
): RepresentativeCountryDraft {
  if (!known) return draft;
  return {
    ...draft,
    birth_place: draft.birth_place || known.birth_place?.trim() || "",
    birth_country: draft.birth_country || known.birth_country?.trim() || "",
  };
}
