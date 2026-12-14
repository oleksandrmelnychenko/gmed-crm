import { isValidEmailAddress } from "@/lib/contact-validation";
import { normalizeScopeCodes, type ConsentRecipientScope } from "@/lib/consent-recipient-scope";
import { isAdultOn } from "@/lib/person-fields";

import type { ContactEmailLoginOwner } from "../data/leads-api";

export const TRUSTED_CONTACT_RELATIONS = ["mother", "father", "guardian", "representative", "spouse", "relative", "other"] as const;

function relationKind(relation: string): "spouse" | "mother" | "father" | "parent" | "child" | "sibling" | "guardian" | "other" {
  const value = relation.trim().toLowerCase();
  const has = (...parts: string[]) => parts.some((part) => value.includes(part));
  if (has("spouse", "partner", "ehe", "супруг", "чолов", "друж")) return "spouse";
  if (has("mother", "mutter", "мать", "мам", "мати")) return "mother";
  if (has("father", "vater", "отец", "пап", "батьк")) return "father";
  if (has("parent", "eltern", "родител", "бать")) return "parent";
  if (has("child", "son", "daughter", "kind", "сын", "доч", "син")) return "child";
  if (has("sibling", "brother", "sister", "bruder", "schwester", "брат", "сестр")) return "sibling";
  if (has("guardian", "vormund", "опек", "піклув")) return "guardian";
  return "other";
}

export function isParentOrGuardianRelation(relation: string): boolean {
  return ["mother", "father", "parent", "guardian"].includes(relationKind(relation));
}

export function isLegalGuardianRelation(relation: string): boolean {
  return relationKind(relation) === "guardian";
}

export function trustedContactRelationLabel(relation: string, tx: (ru: string, de: string) => string): string {
  switch (relation.trim().toLowerCase()) {
    case "mother":
    case "mutter":
    case "мать":
    case "мати":
      return tx("Мать", "Mutter");
    case "father":
    case "vater":
    case "отец":
    case "батько":
      return tx("Отец", "Vater");
    case "parent":
      return tx("Родитель — роль не уточнена", "Elternteil — Rolle nicht angegeben");
    case "guardian":
      return tx("Опекун", "Vormund/Betreuer");
    case "representative":
      return tx("Уполномоченный представитель", "Bevollmächtigte Person");
    case "spouse":
      return tx("Супруг / супруга", "Ehepartner/in");
    case "relative":
      return tx("Родственник", "Verwandte Person");
    case "other":
      return tx("Другое", "Sonstiges");
    default:
      return relation;
  }
}

export function guardianRelationOptionLabel(
  relation: string,
  tx: (ru: string, de: string) => string,
  minor = true,
): string {
  switch (relation) {
    case "mother":
      return minor ? tx("Мать (родитель)", "Mutter (Elternteil)") : tx("Мать", "Mutter");
    case "father":
      return minor ? tx("Отец (родитель)", "Vater (Elternteil)") : tx("Отец", "Vater");
    case "guardian":
      return minor
        ? tx("Опекун по решению суда (не родитель)", "Vormund, vom Gericht bestellt (kein Elternteil)")
        : tx("Опекун / Betreuer по решению суда", "Betreuer/in, vom Gericht bestellt");
    case "representative":
      return tx("Уполномоченный по доверенности", "Bevollmächtigte Person (Vollmacht)");
    default:
      return trustedContactRelationLabel(relation, tx);
  }
}

function actsForLead(relation: string): boolean {
  return isParentOrGuardianRelation(relation) || relation.trim().toLowerCase() === "representative";
}

export function representativeMinorOnSave(
  contact: Pick<TrustedContactDraft, "relation" | "birthDate">,
  stored: Pick<TrustedContactDraft, "relation" | "birthDate"> | undefined,
  today: string,
): boolean {
  const birthDate = contact.birthDate.trim();
  if (!birthDate || !actsForLead(contact.relation)) return false;
  const changed = !stored || stored.birthDate.trim() !== birthDate || actsForLead(stored.relation) !== actsForLead(contact.relation);
  return changed && !isAdultOn(birthDate, today);
}

export function emailChangedOnSave(next: string, stored: string | null | undefined): boolean {
  const nextValue = next.trim().toLowerCase();
  if (!nextValue) return false;
  return nextValue !== (stored ?? "").trim().toLowerCase();
}

export type RepresentativeAddressParts = {
  address_supplement?: string | null;
  street: string | null;
  zip: string | null;
  city: string | null;
  country: string | null;
};

export function representativeCabinetAddress(
  person: RepresentativeAddressParts | null | undefined,
  countryName: (code: string) => string,
): string | null {
  if (!person) return null;
  const clean = (value: string | null | undefined) => (value ?? "").trim();
  const locality = [clean(person.zip), clean(person.city)].filter(Boolean).join(" ");
  const country = clean(person.country);
  const line = [clean(person.address_supplement), clean(person.street), locality, country ? countryName(country) : ""].filter(Boolean).join(", ");
  return line || null;
}

export type TrustedContactDraft = {
  id: string;
  relatedPatientId: string;
  relatedPatientLabel: string;
  name: string;
  phone: string;
  email: string;
  relation: string;
  birthDate: string;
  address: string;
  scopeCodes?: ConsentRecipientScope[];
  representativeDetails?: TrustedContactRepresentativeDetails;
};

export type TrustedContactRepresentativeDetails = {
  citizenships?: string[];
  birth_place?: string | null;
  birth_country?: string | null;
};

export type TrustedContactPayload = {
  id: string;
  related_patient_id: string | null;
  name: string;
  phone: string | null;
  email: string | null;
  relation: string | null;
  birth_date: string | null;
  address: string | null;
  scope_codes?: ConsentRecipientScope[];
} & TrustedContactRepresentativeDetails;

export function trustedContactsPayload(contacts: readonly TrustedContactDraft[]): TrustedContactPayload[] {
  return contacts.map((contact) => ({
    id: contact.id,
    related_patient_id: contact.relatedPatientId || null,
    name: contact.name.trim(),
    phone: contact.phone.trim() || null,
    email: contact.email.trim() || null,
    relation: contact.relation.trim() || null,
    birth_date: contact.birthDate || null,
    address: contact.address.trim() || null,
    ...scopePayload(contact.scopeCodes),
    ...representativeDetailsPayload(contact.representativeDetails),
  }));
}

function scopePayload(codes: readonly ConsentRecipientScope[] | undefined): { scope_codes?: ConsentRecipientScope[] } {
  const scope = normalizeScopeCodes(codes ?? []);
  return scope.length > 0 ? { scope_codes: scope } : {};
}

function representativeDetailsPayload(details: TrustedContactRepresentativeDetails | undefined): TrustedContactRepresentativeDetails {
  if (!details) return {};
  const result: TrustedContactRepresentativeDetails = {};
  if (details.citizenships !== undefined) result.citizenships = [...details.citizenships];
  if (details.birth_place !== undefined) result.birth_place = details.birth_place?.trim() || null;
  if (details.birth_country !== undefined) result.birth_country = details.birth_country?.trim().toUpperCase() || null;
  return result;
}

export function changedRepresentativeDetails(
  draft: { citizenships: readonly string[]; birth_place: string; birth_country: string },
  loaded: { citizenships: readonly string[]; birth_place: string; birth_country: string },
): TrustedContactRepresentativeDetails | undefined {
  const codes = (values: readonly string[]) => values.map((value) => value.trim().toUpperCase()).filter(Boolean);
  const text = (value: string) => value.trim().split(/\s+/).join(" ");
  const result: TrustedContactRepresentativeDetails = {};
  if (codes(draft.citizenships).join() !== codes(loaded.citizenships).join()) result.citizenships = codes(draft.citizenships);
  if (text(draft.birth_place) !== text(loaded.birth_place)) result.birth_place = text(draft.birth_place) || null;
  if (draft.birth_country.trim().toUpperCase() !== loaded.birth_country.trim().toUpperCase()) {
    result.birth_country = draft.birth_country.trim().toUpperCase() || null;
  }
  return Object.keys(result).length > 0 ? result : undefined;
}

export function storedTrustedContactDrafts<T extends TrustedContactDraft>(
  stored: ReadonlyArray<{ id?: string | null }> | null | undefined,
  loaded: readonly T[],
): T[] {
  const ids = new Set((Array.isArray(stored) ? stored : []).flatMap((contact) => (contact?.id ? [contact.id] : [])));
  return loaded.filter((contact) => ids.has(contact.id));
}

function sameContact(left: TrustedContactPayload, right: TrustedContactPayload): boolean {
  return (
    left.id === right.id
    && left.related_patient_id === right.related_patient_id
    && left.name === right.name
    && left.phone === right.phone
    && left.email === right.email
    && left.relation === right.relation
    && left.birth_date === right.birth_date
    && left.address === right.address
    && (left.scope_codes ?? []).join() === (right.scope_codes ?? []).join()
    && REPRESENTATIVE_DETAIL_KEYS.every((key) => sentDetail(left, key) === sentDetail(right, key))
  );
}

const REPRESENTATIVE_DETAIL_KEYS = ["citizenships", "birth_place", "birth_country"] as const;

function sentDetail(contact: TrustedContactPayload, key: (typeof REPRESENTATIVE_DETAIL_KEYS)[number]): string {
  return key in contact && contact[key] !== undefined ? JSON.stringify(contact[key]) : "-";
}

export function trustedContactsChanged(
  current: readonly TrustedContactPayload[],
  stored: readonly TrustedContactPayload[],
): boolean {
  return current.length !== stored.length || current.some((contact, index) => !sameContact(contact, stored[index]));
}

export function withoutTrustedContacts<T extends Record<string, unknown>>(payload: T): Omit<T, "trusted_contacts"> {
  const rest: Record<string, unknown> = { ...payload };
  delete rest.trusted_contacts;
  return rest as Omit<T, "trusted_contacts">;
}

export function leadUpdateWithChangedContacts<T extends Record<string, unknown>>(
  payload: T,
  draftContacts: readonly TrustedContactDraft[],
  stored: readonly TrustedContactPayload[],
): { body: T | Omit<T, "trusted_contacts">; contacts: TrustedContactPayload[] | null } {
  const contacts = trustedContactsPayload(draftContacts);
  return trustedContactsChanged(contacts, stored)
    ? { body: { ...payload, trusted_contacts: contacts, trusted_contacts_base: [...stored] }, contacts }
    : { body: withoutTrustedContacts(payload), contacts: null };
}

export function mergeTrustedContacts<T extends TrustedContactDraft>(
  current: readonly T[],
  stored: readonly TrustedContactPayload[],
  fresh: readonly T[],
): T[] {
  const storedById = new Map(stored.map((contact) => [contact.id, contact]));
  const currentById = new Map(current.map((contact) => [contact.id, contact]));
  const freshIds = new Set(fresh.map((contact) => contact.id));
  const editedByStaff = (contact: T) => {
    const base = storedById.get(contact.id);
    return !base || !sameContact(trustedContactsPayload([contact])[0], base);
  };

  const merged: T[] = [];
  for (const contact of fresh) {
    const mine = currentById.get(contact.id);
    if (mine) merged.push(editedByStaff(mine) ? mine : contact);
    else if (!storedById.has(contact.id)) merged.push(contact);
  }
  for (const contact of current) {
    if (!freshIds.has(contact.id) && editedByStaff(contact)) merged.push(contact);
  }
  return merged;
}

export type PatientRelationForContact = {
  id: string;
  related_patient_id?: string | null;
  related_name: string;
  related_display_name?: string | null;
  relation_type: string;
  phone?: string | null;
  email?: string | null;
  address_supplement?: string | null;
  address_street?: string | null;
  address_zip?: string | null;
  address_city?: string | null;
  address_country?: string | null;
  birth_date?: string | null;
};

export function repeatIntakeParentContacts(relations: readonly PatientRelationForContact[]): TrustedContactDraft[] {
  const text = (value: string | null | undefined) => (value ?? "").trim();
  return relations.flatMap((relation) => {
    if (!["parent", "mother", "father", "guardian"].includes(text(relation.relation_type).toLowerCase())) return [];
    const name = text(relation.related_display_name) || text(relation.related_name);
    if (!name) return [];
    const locality = [text(relation.address_zip), text(relation.address_city)].filter(Boolean).join(" ");
    return [{
      id: relation.id,
      relatedPatientId: text(relation.related_patient_id),
      relatedPatientLabel: relation.related_patient_id ? name : "",
      name,
      phone: text(relation.phone),
      email: text(relation.email),
      relation: text(relation.relation_type),
      birthDate: text(relation.birth_date),
      address: [text(relation.address_supplement), text(relation.address_street), locality, text(relation.address_country)].filter(Boolean).join(", "),
    }];
  });
}

export function duplicateTrustedContact<T extends Pick<TrustedContactDraft, "id" | "relatedPatientId" | "name" | "birthDate">>(
  contact: Pick<TrustedContactDraft, "id" | "relatedPatientId" | "name" | "birthDate">,
  contacts: readonly T[],
): T | null {
  const name = (value: string) => value.trim().split(/\s+/).join(" ").toLowerCase();
  return contacts.find((other) => {
    if (other.id === contact.id) return false;
    if (contact.relatedPatientId && other.relatedPatientId) return contact.relatedPatientId === other.relatedPatientId;
    return Boolean(contact.birthDate && name(contact.name))
      && contact.birthDate === other.birthDate
      && name(contact.name) === name(other.name);
  }) ?? null;
}

export const CONTACT_EMAIL_CHECK_DEBOUNCE_MS = 400;

export function contactEmailToCheck(email: string, storedEmail?: string | null): string | null {
  const value = email.trim();
  if (!value || !isValidEmailAddress(value)) return null;
  if (storedEmail && storedEmail.trim().toLowerCase() === value.toLowerCase()) return null;
  return value;
}

export function contactEmailLoginWarning(
  owner: ContactEmailLoginOwner | null,
  tx: (ru: string, de: string) => string,
  pickedLeadId: string | null = null,
): string | null {
  if (!owner) return null;
  if (owner.kind === "lead" && pickedLeadId && owner.lead_id === pickedLeadId) return null;
  if (owner.kind === "staff") {
    return tx(
      "Этот адрес — логин сотрудника GMED.",
      "Diese Adresse ist der Login eines GMED-Mitarbeiters.",
    );
  }
  const who = [owner.patient_number, owner.display_name].filter(Boolean).join(", ");
  const suffix = who ? ` (${who})` : "";
  if (owner.kind === "patient") {
    return tx(
      `Этот адрес — логин другого пациента${suffix}.`,
      `Diese Adresse ist der Login einer anderen Person${suffix}.`,
    );
  }
  return tx(
    `Этот адрес — логин другого человека${suffix}.`,
    `Diese Adresse ist der Login einer anderen Person${suffix}.`,
  );
}

export function createContactEmailLoginCheck(
  lookup: (email: string) => Promise<ContactEmailLoginOwner | null>,
  onOwner: (owner: ContactEmailLoginOwner | null) => void,
  delayMs = CONTACT_EMAIL_CHECK_DEBOUNCE_MS,
) {
  let timer: ReturnType<typeof setTimeout> | null = null;
  let generation = 0;
  const stop = () => {
    generation += 1;
    if (timer !== null) clearTimeout(timer);
    timer = null;
  };
  return {
    update(email: string, storedEmail?: string | null) {
      stop();
      onOwner(null);
      const target = contactEmailToCheck(email, storedEmail);
      if (!target) return;
      const mine = generation;
      timer = setTimeout(() => {
        timer = null;
        lookup(target).then(
          (owner) => { if (mine === generation) onOwner(owner); },
          () => { if (mine === generation) onOwner(null); },
        );
      }, delayMs);
    },
    cancel: stop,
  };
}
