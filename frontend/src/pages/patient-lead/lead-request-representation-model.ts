import type {
  Custody,
  LeadRequestPersonalData,
  LeadRequestRepresentation,
  LeadRequestRepresentative,
  RepresentationPatch,
  RepresentativePatch,
  RepresentativeRole,
  RepresentativeSlot,
} from "./lead-request-api";

export const REPRESENTATIVE_SLOTS = ["agent", "guardian", "rep1", "rep2"] as const satisfies readonly RepresentativeSlot[];

export const ROLE_OF_SLOT: Record<RepresentativeSlot, RepresentativeRole> = {
  agent: "authorised_representative",
  guardian: "legal_guardian",
  rep1: "legal_representative",
  rep2: "legal_representative",
};

export const CUSTODIES = ["joint", "sole_parent", "guardian"] as const satisfies readonly Custody[];

export type RepresentationDraft = {
  has_representative: string;
  under_guardianship: string;
  custody: Custody | "";
};

function answerOf(value: boolean | null | undefined): string {
  return value == null ? "" : value ? "yes" : "no";
}

function booleanOf(answer: string): boolean | null {
  return answer === "yes" ? true : answer === "no" ? false : null;
}

export function draftFromRepresentation(
  representation: LeadRequestRepresentation | null | undefined,
): RepresentationDraft {
  return {
    has_representative: answerOf(representation?.has_representative),
    under_guardianship: answerOf(representation?.under_guardianship),
    custody: representation?.custody_stated ? representation.custody ?? "" : "",
  };
}

export function representationPatch(
  saved: RepresentationDraft,
  draft: RepresentationDraft,
  minor: boolean,
): RepresentationPatch {
  const patch: RepresentationPatch = {};
  if (minor) {
    if (draft.custody && draft.custody !== saved.custody) patch.custody = draft.custody;
    return patch;
  }
  if (draft.has_representative !== saved.has_representative) {
    patch.has_representative = booleanOf(draft.has_representative);
  }
  if (draft.under_guardianship !== saved.under_guardianship) {
    patch.under_guardianship = booleanOf(draft.under_guardianship);
  }
  return patch;
}

export function asksGuardianshipQuestion(draft: RepresentationDraft): boolean {
  return draft.has_representative === "yes" || draft.under_guardianship === "yes";
}

export function withRepresentativeAnswer(draft: RepresentationDraft, answer: string): RepresentationDraft {
  return { ...draft, has_representative: answer, under_guardianship: answer === "yes" ? draft.under_guardianship : "" };
}

export function shownSlots(
  minor: boolean,
  draft: RepresentationDraft,
  representation: LeadRequestRepresentation | null | undefined = null,
): RepresentativeSlot[] {
  if (minor) return !draft.custody || draft.custody === "joint" ? ["rep1", "rep2"] : ["rep1"];
  const agentOnFile = draft.has_representative === "yes" && representativeInSlot(representation, "agent") !== null;
  return [
    ...((draft.has_representative === "yes" && draft.under_guardianship === "no") || agentOnFile ? (["agent"] as const) : []),
    ...(draft.under_guardianship === "yes" ? (["guardian"] as const) : []),
  ];
}

export function representativeInSlot(
  representation: LeadRequestRepresentation | null | undefined,
  slot: RepresentativeSlot,
): LeadRequestRepresentative | null {
  return representation?.representatives.find((person) => person.slot === slot) ?? null;
}

export function representativesOnFile(
  representation: LeadRequestRepresentation | null | undefined,
): LeadRequestRepresentative[] {
  return (representation?.representatives ?? []).filter((person) => person.slot === null && !person.mine);
}

export function removedByAnswers(
  representation: LeadRequestRepresentation | null | undefined,
  minor: boolean,
  next: RepresentationDraft,
): LeadRequestRepresentative[] {
  const persons = representation?.representatives ?? [];
  if (minor) {
    if (!next.custody || next.custody === "joint" || next.custody === (representation?.custody ?? "joint")) return [];
    return persons.filter((person) => person.slot !== "rep1" && person.can_remove);
  }
  const stays = new Set(shownSlots(false, next));
  return persons.filter((person) => {
    if (!person.can_remove) return false;
    if (person.slot === "guardian") return !stays.has("guardian");
    if (person.slot !== "agent" || stays.has("agent")) return false;
    if (next.has_representative !== "yes") return true;
    return next.under_guardianship === "yes" && representation?.under_guardianship !== true && person.can_remove;
  });
}

export function representativeName(person: Pick<LeadRequestRepresentative, "first_name" | "last_name">): string {
  return [person.first_name, person.last_name]
    .map((part) => (part ?? "").trim())
    .filter(Boolean)
    .join(" ");
}

export function newRepresentativeId(): string {
  if (typeof crypto.randomUUID === "function") return crypto.randomUUID();
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  bytes[6] = (bytes[6] & 0x0f) | 0x40;
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  const hex = Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

export type RepresentativeDraft = {
  first_name: string;
  last_name: string;
  date_of_birth: string;
  birth_place: string;
  birth_country: string;
  citizenships: string[];
  address_supplement: string;
  street: string;
  zip: string;
  city: string;
  country: string;
  email: string;
  phone: string;
};

export type RepresentativeField = keyof RepresentativeDraft;

export const REPRESENTATIVE_FIELDS: RepresentativeField[] = [
  "first_name",
  "last_name",
  "date_of_birth",
  "birth_place",
  "birth_country",
  "citizenships",
  "address_supplement",
  "street",
  "zip",
  "city",
  "country",
  "email",
  "phone",
];

export const REPRESENTATIVE_FIELD_SET: ReadonlySet<string> = new Set(REPRESENTATIVE_FIELDS);

export const BASE_REPRESENTATIVE_FIELDS: readonly RepresentativeField[] = ["first_name", "last_name", "email", "phone", "country", "citizenships", "address_supplement", "street", "zip", "city"];
export const BASE_REPRESENTATIVE_FIELD_SET: ReadonlySet<RepresentativeField> = new Set(BASE_REPRESENTATIVE_FIELDS);

export function draftFromRepresentative(person: LeadRequestRepresentative | null | undefined): RepresentativeDraft {
  return {
    first_name: person?.first_name ?? "",
    last_name: person?.last_name ?? "",
    date_of_birth: person?.date_of_birth ?? "",
    birth_place: person?.birth_place ?? "",
    birth_country: person?.birth_country ?? "",
    citizenships: [...(person?.citizenships ?? [])],
    address_supplement: person?.address_supplement ?? "",
    street: person?.street ?? "",
    zip: person?.zip ?? "",
    city: person?.city ?? "",
    country: person?.country ?? "",
    email: person?.email ?? "",
    phone: person?.phone ?? "",
  };
}

export function representativeValue(field: RepresentativeField, draft: RepresentativeDraft): string {
  if (field === "citizenships") return draft.citizenships.join(",");
  return draft[field].trim().replace(/\s+/g, " ");
}

export function hasRepresentativeEntries(draft: RepresentativeDraft): boolean {
  return REPRESENTATIVE_FIELDS.some((field) => representativeValue(field, draft) !== "");
}

export function asksRepresentativeField(slot: RepresentativeSlot, field: RepresentativeField): boolean {
  void slot;
  return field !== "birth_country" && field !== "birth_place";
}

const ADULT_REQUIRED: ReadonlySet<RepresentativeField> = new Set([
  "first_name",
  "last_name",
  "date_of_birth",
  "street",
  "zip",
  "city",
  "country",
]);

const MINOR_REQUIRED: ReadonlySet<RepresentativeField> = new Set([
  ...ADULT_REQUIRED,
  "citizenships",
  "email",
  "phone",
]);

export function requiresRepresentativeField(slot: RepresentativeSlot, field: RepresentativeField): boolean {
  return (slot === "rep1" || slot === "rep2" ? MINOR_REQUIRED : ADULT_REQUIRED).has(field);
}

export type RejectedRepresentative = Partial<Record<RepresentativeField, string>>;

export function representativePatch(
  saved: RepresentativeDraft,
  draft: RepresentativeDraft,
  options: { rejected?: RejectedRepresentative; create?: RepresentativeRole | null; emailLocked?: boolean } = {},
): RepresentativePatch | null {
  const patch: RepresentativePatch = {};
  for (const field of REPRESENTATIVE_FIELDS) {
    const next = representativeValue(field, draft);
    if (next === representativeValue(field, saved)) continue;
    if (options.rejected?.[field] === next) continue;
    if (field === "last_name" && !next) continue;
    if (field === "email" && options.emailLocked) continue;
    if (field === "citizenships") patch.citizenships = [...draft.citizenships];
    else patch[field] = next;
  }
  if (options.create) {
    if (!patch.last_name) return null;
    patch.role = options.create;
  }
  return Object.keys(patch).length > 0 ? patch : null;
}

export function refusedRepresentativeField(code: string, field: unknown): RepresentativeField | null {
  if (code === "representative_email_is_login" || code === "representative_email_duplicate") return "email";
  if (typeof field !== "string") return null;
  const key = representativeSubmitPart(field)?.part ?? field;
  return REPRESENTATIVE_FIELD_SET.has(key) ? (key as RepresentativeField) : null;
}

export function withRejectedRepresentative(
  rejected: RejectedRepresentative,
  field: RepresentativeField,
  draft: RepresentativeDraft,
): RejectedRepresentative {
  return { ...rejected, [field]: representativeValue(field, draft) };
}

export function stillRejectedRepresentative(
  rejected: RejectedRepresentative,
  draft: RepresentativeDraft,
): RejectedRepresentative {
  const next: RejectedRepresentative = {};
  for (const field of REPRESENTATIVE_FIELDS) {
    if (rejected[field] !== undefined && rejected[field] === representativeValue(field, draft)) next[field] = rejected[field];
  }
  return next;
}

export function withChildAddress(
  draft: RepresentativeDraft,
  child: Pick<LeadRequestPersonalData, "address_supplement" | "street_address" | "zip_code" | "city" | "country">,
): RepresentativeDraft {
  return {
    ...draft,
    address_supplement: child.address_supplement?.trim() || draft.address_supplement,
    street: child.street_address?.trim() || draft.street,
    zip: child.zip_code?.trim() || draft.zip,
    city: child.city?.trim() || draft.city,
    country: child.country?.trim() || draft.country,
  };
}

export function hasChildAddress(
  child: Pick<LeadRequestPersonalData, "address_supplement" | "street_address" | "zip_code" | "city" | "country">,
): boolean {
  return [child.address_supplement, child.street_address, child.zip_code, child.city, child.country].some((value) => Boolean(value?.trim()));
}

export type AuthorityProof = "power_of_attorney" | "guardianship_certificate" | "appointment_certificate" | "sole_custody";

export function authorityProofOf(
  slot: RepresentativeSlot,
  custody: Custody | null | undefined,
): { proof: AuthorityProof; required: boolean } | null {
  if (slot === "agent") return { proof: "power_of_attorney", required: true };
  if (slot === "guardian") return { proof: "guardianship_certificate", required: true };
  if (slot === "rep1" && custody === "guardian") return { proof: "appointment_certificate", required: true };
  if (slot === "rep1" && custody === "sole_parent") return { proof: "sole_custody", required: false };
  return null;
}

export const REPRESENTATIVE_PEP_PARTS = [
  "pep_self", "pep_related", "sanctions_links",
  "pep_office", "pep_country", "pep_period", "pep_relationship", "pep_wealth_origin",
  "sanctions_link_name", "sanctions_link_kind", "sanctions_link_since_extent",
] as const;
export type RepresentativePepPart = (typeof REPRESENTATIVE_PEP_PARTS)[number];

const REPRESENTATIVE_PEP_PART_SET: ReadonlySet<string> = new Set(REPRESENTATIVE_PEP_PARTS);

export function isRepresentativePepPart(part: string): part is RepresentativePepPart {
  return REPRESENTATIVE_PEP_PART_SET.has(part);
}

export type RepresentativeSubmitPart = RepresentativeField | RepresentativePepPart | "id_upload" | "authority_upload" | "name_latin";

export type RepresentationSubmitField =
  | "has_representative"
  | "under_guardianship"
  | "custody"
  | `${RepresentativeSlot}_${RepresentativeSubmitPart}`;

function slotSubmitFields(slot: RepresentativeSlot): RepresentationSubmitField[] {
  return [
    ...REPRESENTATIVE_FIELDS.filter((field) => requiresRepresentativeField(slot, field)).map(
      (field): RepresentationSubmitField => `${slot}_${field}`,
    ),
    `${slot}_id_upload`,
    `${slot}_name_latin`,
    ...(slot === "rep2" ? [] : ([`${slot}_authority_upload`] as const)),
  ];
}

export const REPRESENTATION_SUBMIT_FIELDS: RepresentationSubmitField[] = [
  "has_representative",
  "under_guardianship",
  "custody",
  ...slotSubmitFields("agent"),
  ...slotSubmitFields("guardian"),
  ...slotSubmitFields("rep1"),
  ...slotSubmitFields("rep2"),
];

export function representativeSubmitPart(
  field: string,
): { slot: RepresentativeSlot; part: RepresentativeSubmitPart } | null {
  for (const slot of REPRESENTATIVE_SLOTS) {
    if (!field.startsWith(`${slot}_`)) continue;
    const part = field.slice(slot.length + 1);
    if (part === "id_upload" || part === "authority_upload" || part === "name_latin" || isRepresentativePepPart(part) || REPRESENTATIVE_FIELD_SET.has(part)) {
      return { slot, part: part as RepresentativeSubmitPart };
    }
  }
  return null;
}
