import type { LeadPortalConsentForm, LeadPortalConsentRecipient } from "./lead-portal-consents";
import { isParentOrGuardianRelation } from "./lead-trusted-contacts";

export type CabinetPerson = LeadPortalConsentRecipient & {
  phone?: string | null;
  birth_date?: string | null;
  citizenships?: string[] | null;
};

type StaffContact = { id: string; name: string; relation: string };

export type LeadPersonRow<T extends StaffContact> = {
  key: string;
  name: string;
  contact: T | null;
  cabinet: CabinetPerson | null;
};

export function personNameKey(name: string): string {
  return name
    .normalize("NFKC")
    .toLocaleLowerCase("de-DE")
    .replace(/[,;.]/g, " ")
    .split(/\s+/)
    .filter(Boolean)
    .sort()
    .join(" ");
}

export function mergeLeadPeople<T extends StaffContact>(
  contacts: readonly T[],
  cabinetPersons: readonly CabinetPerson[],
): LeadPersonRow<T>[] {
  const rows: LeadPersonRow<T>[] = contacts.map((contact) => ({
    key: `staff:${contact.id}`,
    name: contact.name,
    contact,
    cabinet: null,
  }));
  const seen = new Set<string>();
  cabinetPersons.forEach((person, index) => {
    const nameKey = personNameKey(person.name);
    if (!nameKey || seen.has(nameKey)) return;
    seen.add(nameKey);
    const row = rows.find((candidate) => candidate.contact && !candidate.cabinet && personNameKey(candidate.name) === nameKey);
    if (row) row.cabinet = person;
    else rows.push({ key: `cabinet:${index}:${nameKey}`, name: person.name.trim(), contact: null, cabinet: person });
  });
  return rows;
}

export function cabinetPeople(
  trustedPersons: readonly CabinetPerson[] | null | undefined,
  consentForm: LeadPortalConsentForm | null | undefined,
): CabinetPerson[] {
  const result: CabinetPerson[] = [];
  const seen = new Set<string>();
  for (const person of [...(trustedPersons ?? []), ...(consentForm?.recipients ?? [])]) {
    const key = personNameKey(person.name);
    if (!key || seen.has(key)) continue;
    seen.add(key);
    result.push(person);
  }
  return result;
}

export type ConsentFormRecipients = {
  source: "cabinet" | "staff";
  names: string[];
};

export function consentFormRecipients(
  consentForm: LeadPortalConsentForm | null | undefined,
  contacts: readonly StaffContact[],
  minor: boolean,
): ConsentFormRecipients {
  if (consentForm?.choices) {
    const names = consentForm.choices.named_recipients === true
      ? consentForm.recipients.map((recipient) => recipient.name.trim()).filter(Boolean)
      : [];
    return { source: "cabinet", names };
  }
  const names = contacts
    .filter((contact) => !minor || !isParentOrGuardianRelation(contact.relation))
    .map((contact) => contact.name.trim())
    .filter(Boolean);
  return { source: "staff", names };
}
