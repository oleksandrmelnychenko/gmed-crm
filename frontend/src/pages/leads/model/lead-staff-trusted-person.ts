import { normalizeScopeCodes } from "@/lib/consent-recipient-scope";
import type { ConsentRecipient, ConsentRecipientRelation } from "@/pages/patient-lead/lead-request-api";
import { blankRecipient, contactValid, recipientDrafts, recipientProblems, recipientsToSend, type RecipientDraft } from "@/pages/patient-lead/lead-trusted-persons-model";

import type { LeadPortalConsentRecipient } from "./lead-portal-consents";
import { isParentOrGuardianRelation, type TrustedContactDraft } from "./lead-trusted-contacts";

export function actsForLeadRelation(relation: string): boolean {
  return isParentOrGuardianRelation(relation) || relation.trim().toLowerCase() === "representative";
}

function cabinetRelation(relation: string): ConsentRecipientRelation | "" {
  switch (relation.trim().toLowerCase()) {
    case "spouse":
      return "spouse";
    case "relative":
      return "relative";
    case "other":
      return "other";
    default:
      return "";
  }
}

export function trustedPersonDraftFromContact(contact: Pick<TrustedContactDraft, "name" | "relation" | "phone" | "email" | "birthDate" | "scopeCodes">): RecipientDraft {
  return {
    ...blankRecipient(),
    name: contact.name.trim(),
    relation: cabinetRelation(contact.relation),
    phone: contact.phone.trim(),
    birthDate: contact.birthDate.trim(),
    contact: contactValid(contact.email) ? contact.email.trim() : "",
    scopeCodes: normalizeScopeCodes(contact.scopeCodes ?? []),
  };
}

export function trustedPersonDraftFromStored(person: LeadPortalConsentRecipient): RecipientDraft {
  return recipientDrafts([person as ConsentRecipient])[0];
}

export function trustedPersonToSend(draft: RecipientDraft): LeadPortalConsentRecipient | null {
  if (recipientProblems(draft).length > 0) return null;
  const [person] = recipientsToSend([draft]);
  const contact = person?.contact ?? (contactValid(draft.contact) ? draft.contact.trim() : "");
  return person ? { ...person, contact: contact || null } : null;
}

export function staffTrustedPersonError(code: string | undefined, field: string | undefined, tx: (ru: string, de: string) => string): string {
  if (code === "trusted_person_exists") return tx("Этот человек уже есть в списке.", "Diese Person ist bereits in der Liste.");
  if (code === "trusted_person_changed") return tx("Запись изменилась — обновите мастер и повторите.", "Der Eintrag wurde geändert – laden Sie den Assistenten neu und wiederholen Sie es.");
  if (code === "consent_recorded_how_required") return tx("Укажите, как клиент дал согласие.", "Geben Sie an, wie der Kunde eingewilligt hat.");
  if (field === "persons") return tx("Не больше пяти доверенных лиц.", "Höchstens fünf Vertrauenspersonen.");
  if (field === "phone" || field === "contact") return tx("Укажите телефон, с которого человек будет звонить.", "Geben Sie die Telefonnummer an, von der die Person anruft.");
  if (field === "birth_date") return tx("Укажите дату рождения.", "Geben Sie das Geburtsdatum an.");
  if (field === "scope_codes") return tx("Выберите объём информации.", "Wählen Sie den Auskunftsumfang.");
  return tx("Не удалось сохранить.", "Speichern fehlgeschlagen.");
}
