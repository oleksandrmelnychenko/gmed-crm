import { normalizeCitizenships } from "@/components/ui/citizenship-multi-select";
import { cabinetScopeSummary, normalizeScopeCodes, type ConsentRecipientScope } from "@/lib/consent-recipient-scope";
import { appDateKey } from "@/lib/app-time-zone";
import { isValidEmailAddress, isValidPhoneNumber } from "@/lib/contact-validation";
import { isValidPersonPhone, oneLine } from "@/lib/person-fields";
import { CONSENT_RECIPIENT_RELATIONS, DISCLOSURE_VERSION, MAX_CONSENT_RECIPIENTS, type ConsentRecipient, type ConsentRecipientRelation, type LeadDisclosureInput, type LeadRequest } from "./lead-request-api";
import { mergeSavedDraft } from "./lead-request-autosave";

export type RecipientDraft = {
  name: string; relation: ConsentRecipientRelation | ""; phone: string; birthDate: string;
  contact: string; scope: string; scopeCodes: ConsentRecipientScope[]; stored?: ConsentRecipient;
  citizenships?: string[];
};
export type DisclosureDraft = { allowDisclosure: boolean | null; consentGiven: boolean; persons: RecipientDraft[]; answered?: boolean };

export function blankRecipient(): RecipientDraft {
  return { name: "", relation: "", phone: "", birthDate: "", contact: "", scope: "", scopeCodes: [] };
}

export function personCitizenships(values: readonly string[] | null | undefined): string[] {
  return normalizeCitizenships(values ?? []);
}

export function isInstitution(relation: string): boolean {
  return relation === "family_doctor" || relation === "clinic";
}

const ISO_DATE_RE = /^(\d{4})-(\d{2})-(\d{2})$/;
const WHITESPACE_RE = /\s+/g;
const PHONE_CHARS_RE = /^[0-9+\-()/. ]+$/;
const CONSENT_RECIPIENT_RELATION_SET: ReadonlySet<string> = new Set(CONSENT_RECIPIENT_RELATIONS);

export function formatBirthDate(value: string | null | undefined): string {
  const match = ISO_DATE_RE.exec(value?.trim() ?? "");
  return match ? `${match[3]}.${match[2]}.${match[1]}` : "";
}

export function birthDateValid(value: string, today = appDateKey()): boolean {
  const key = value.trim();
  const match = ISO_DATE_RE.exec(key);
  if (!match) return false;
  const [year, month, day] = [Number(match[1]), Number(match[2]), Number(match[3])];
  const date = new Date(Date.UTC(year, month - 1, day));
  if (date.getUTCFullYear() !== year || date.getUTCMonth() !== month - 1 || date.getUTCDate() !== day) return false;
  return key >= "1900-01-01" && key <= today;
}

export function recipientDrafts(saved: readonly ConsentRecipient[] | undefined): RecipientDraft[] {
  return (saved ?? []).map((person) => ({
    name: person.name, relation: person.relation, phone: person.phone ?? "", birthDate: person.birth_date ?? "",
    contact: person.contact ?? "", scope: person.scope ?? "", scopeCodes: normalizeScopeCodes(person.scope_codes), stored: person,
    ...withCitizenships(personCitizenships(person.citizenships)),
  }));
}

function withCitizenships(codes: string[]): { citizenships?: string[] } {
  return codes.length ? { citizenships: codes } : {};
}

export function personScope(person: Pick<ConsentRecipient, "scope" | "scope_codes">, lang: string): string {
  const codes = normalizeScopeCodes(person.scope_codes);
  return codes.length > 0 ? cabinetScopeSummary(codes, lang) : person.scope?.trim() ?? "";
}

const normalizedName = (name: string) => name.trim().replace(WHITESPACE_RE, " ");

export function contactValid(contact: string): boolean {
  const value = contact.trim();
  if (!value) return true;
  if ([...value].length > 120) return false;
  if (value.includes("@")) return isValidEmailAddress(value);
  return PHONE_CHARS_RE.test(value) && isValidPhoneNumber(value);
}

export function unchangedStored(person: RecipientDraft): ConsentRecipient | null {
  const stored = person.stored;
  if (!stored) return null;
  const same = normalizedName(person.name) === stored.name && person.relation === stored.relation &&
    oneLine(person.phone) === (stored.phone ?? "") && person.birthDate.trim() === (stored.birth_date ?? "") &&
    personCitizenships(person.citizenships).join() === personCitizenships(stored.citizenships).join() &&
    normalizeScopeCodes(person.scopeCodes).join() === normalizeScopeCodes(stored.scope_codes).join() &&
    normalizeScopeCodes(stored.scope_codes).length > 0 && contactValid(stored.contact ?? "");
  return same ? stored : null;
}

export function typedRecipient(person: RecipientDraft): boolean {
  return Boolean(person.name.trim() || person.relation || person.phone.trim() || person.birthDate.trim() || person.contact.trim() || person.scopeCodes.length > 0
    || (person.citizenships?.length ?? 0) > 0);
}
const typedPersons = (drafts: readonly RecipientDraft[]) => drafts.filter(typedRecipient);

export function recipientsToSend(drafts: readonly RecipientDraft[]): LeadDisclosureInput["persons"] {
  return typedPersons(drafts).map((person) => {
    const stored = unchangedStored(person);
    if (stored) {
      return {
        name: stored.name, relation: stored.relation, contact: stored.contact ?? null, phone: stored.phone ?? null,
        birth_date: stored.birth_date ?? null, ...withCitizenships(personCitizenships(stored.citizenships)),
        scope_codes: normalizeScopeCodes(stored.scope_codes),
      };
    }
    return {
      name: normalizedName(person.name), relation: person.relation as ConsentRecipientRelation, contact: null,
      phone: oneLine(person.phone) || null, birth_date: isInstitution(person.relation) ? null : person.birthDate.trim() || null,
      ...withCitizenships(isInstitution(person.relation) ? [] : personCitizenships(person.citizenships)),
      scope_codes: normalizeScopeCodes(person.scopeCodes),
    };
  });
}

export type RecipientField = "name" | "relation" | "phone" | "birth_date" | "scope";

export function recipientProblems(person: RecipientDraft, today = appDateKey()): RecipientField[] {
  const problems: RecipientField[] = [];
  const name = normalizedName(person.name);
  if (!name || [...name].length > 120) problems.push("name");
  if (!CONSENT_RECIPIENT_RELATION_SET.has(person.relation)) problems.push("relation");
  const legacy = unchangedStored(person) !== null;
  if (!legacy && !isValidPersonPhone(person.phone)) problems.push("phone");
  if (!legacy && !isInstitution(person.relation) && !birthDateValid(person.birthDate, today)) problems.push("birth_date");
  if (normalizeScopeCodes(person.scopeCodes).length === 0) problems.push("scope");
  return problems;
}

export function draftIndexOfSent(drafts: readonly RecipientDraft[], sentIndex: unknown): number | null {
  if (typeof sentIndex !== "number") return null;
  let seen = -1;
  for (let index = 0; index < drafts.length; index += 1) {
    if (typedRecipient(drafts[index]) && ++seen === sentIndex) return index;
  }
  return null;
}

export function recipientFieldOfServer(field: unknown): RecipientField | null {
  if (field === "phone" || field === "contact") return "phone";
  if (field === "birth_date") return "birth_date";
  if (field === "scope_codes") return "scope";
  if (field === "name" || field === "relation") return field;
  return null;
}

export function trustedPersonsProblem(drafts: readonly RecipientDraft[]): "invalid" | null {
  const people = typedPersons(drafts);
  return people.length > MAX_CONSENT_RECIPIENTS || people.some((person) => recipientProblems(person).length > 0) ? "invalid" : null;
}

export function samePersons(left: readonly ConsentRecipient[], right: readonly ConsentRecipient[]): boolean {
  return left.length === right.length && left.every((person, index) =>
    person.name === right[index].name && person.relation === right[index].relation && (person.contact || null) === (right[index].contact || null) &&
    (person.phone || null) === (right[index].phone || null) && (person.birth_date || null) === (right[index].birth_date || null) &&
    (person.scope || null) === (right[index].scope || null) &&
    normalizeScopeCodes(person.scope_codes).join() === normalizeScopeCodes(right[index].scope_codes).join(),
  );
}

export function storedTrustedPersons(request: Pick<LeadRequest, "trusted_persons" | "consent_form">): ConsentRecipient[] {
  return request.trusted_persons ?? request.consent_form?.recipients ?? [];
}

export function trustedPersonsPath(leadId: string): string {
  return `/request?lead=${encodeURIComponent(leadId)}&step=disclosure`;
}

export function requestForLead(requests: readonly LeadRequest[], selected: string | null): LeadRequest | null {
  return requests.find((request) => request.lead_id === selected) ?? requests[0] ?? null;
}

export function disclosureDefaultsToNo(request: Pick<LeadRequest, "disclosure" | "consent_form">): boolean {
  return !request.disclosure && request.consent_form?.choices?.named_recipients !== true;
}

export function disclosureDraft(request: Pick<LeadRequest, "disclosure" | "disclosure_company_name" | "trusted_persons" | "consent_form">, viewerId?: string): DisclosureDraft {
  return {
    allowDisclosure: request.disclosure?.allow_disclosure ?? (disclosureDefaultsToNo(request) ? false : null),
    consentGiven: request.disclosure?.allow_disclosure === true && request.disclosure.consent_given === true && request.disclosure.version === DISCLOSURE_VERSION &&
      (!viewerId || request.disclosure.chosen_by === viewerId) && (!request.disclosure_company_name || request.disclosure_company_name === request.disclosure.company_name),
    persons: recipientDrafts(storedTrustedPersons(request)),
  };
}

export function disclosureProblem(draft: DisclosureDraft): "decision" | "required" | "invalid" | "consent" | null {
  if (draft.allowDisclosure === null) return "decision";
  if (!draft.allowDisclosure) return null;
  if (trustedPersonsProblem(draft.persons)) return "invalid";
  if (recipientsToSend(draft.persons).length === 0) return "required";
  return draft.consentGiven ? null : "consent";
}

export function acceptedDefaultNo(draft: DisclosureDraft, request: Pick<LeadRequest, "disclosure" | "consent_form" | "submitted_at">): DisclosureDraft {
  return !request.submitted_at && !request.disclosure && draft.allowDisclosure === false && !draft.answered && disclosureDefaultsToNo(request)
    ? { ...draft, answered: true }
    : draft;
}

export function disclosureChangedFromSaved(
  draft: DisclosureDraft,
  saved: DisclosureDraft,
  savedSentPersons: readonly ConsentRecipient[],
  hasStoredDisclosure: boolean,
): boolean {
  if (draft.answered && !hasStoredDisclosure && draft.allowDisclosure !== null) return true;
  return draft.allowDisclosure !== saved.allowDisclosure || draft.consentGiven !== saved.consentGiven ||
    (draft.allowDisclosure !== false && !samePersons(recipientsToSend(draft.persons), savedSentPersons));
}

export function disclosureChanged(draft: DisclosureDraft, request: Pick<LeadRequest, "disclosure" | "disclosure_company_name" | "trusted_persons" | "consent_form">, viewerId?: string): boolean {
  const saved = disclosureDraft(request, viewerId);
  return disclosureChangedFromSaved(draft, saved, recipientsToSend(saved.persons), Boolean(request.disclosure));
}

export function mergeDisclosureDraft(current: DisclosureDraft, sent: DisclosureDraft, fresh: DisclosureDraft, baseline: DisclosureDraft): DisclosureDraft {
  return mergeSavedDraft(current, sent, fresh, baseline, Object.keys(fresh));
}

export function disclosureToSend(draft: DisclosureDraft, language: LeadDisclosureInput["language"]): LeadDisclosureInput {
  if (disclosureProblem(draft)) throw new Error("Incomplete disclosure decision");
  return {
    persons: draft.allowDisclosure ? recipientsToSend(draft.persons) : [],
    allow_disclosure: draft.allowDisclosure === true,
    consent_given: draft.allowDisclosure === true && draft.consentGiven,
    version: DISCLOSURE_VERSION,
    language,
  };
}

export function onlyWithdraws(draft: DisclosureDraft, request: Pick<LeadRequest, "trusted_persons" | "consent_form">): boolean {
  if (draft.allowDisclosure !== true) return true;
  const stored = storedTrustedPersons(request);
  return recipientsToSend(draft.persons).every((sent) => stored.some((person) => samePersons([{ ...person, scope_codes: normalizeScopeCodes(person.scope_codes) }], [sent])));
}
