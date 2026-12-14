import { isValidEmailAddress, isValidPhoneNumber } from "@/lib/contact-validation";
import { isKnownNoMailEmail } from "@/lib/email-domain-check";

import type {
  PatientContactFormState,
  PatientFormState,
  PatientTrustedContactFormState,
} from "./list-model";
import type { PatientEditFormState } from "./sheet-forms";

export type PatientProfileValidationMessages = {
  required: string;
  invalidEmail: string;
  invalidPhone: string;
  noMailEmail?: (email: string) => string;
  futureBirthDate: string;
  earlyBirthDate: string;
  today: string;
};

export function isFutureBirthDate(birthDate: string, today: string): boolean {
  const value = birthDate.trim();
  return /^\d{4}-\d{2}-\d{2}$/.test(value) && value > today;
}

export function isTooEarlyBirthDate(birthDate: string): boolean {
  const value = birthDate.trim();
  return /^\d{4}-\d{2}-\d{2}$/.test(value) && value < "1900-01-01";
}

function noMailError(email: string, messages: PatientProfileValidationMessages): string | undefined {
  return messages.noMailEmail && isKnownNoMailEmail(email) ? messages.noMailEmail(email) : undefined;
}

export type ProfileEditorFocus =
  | "citizenships"
  | "residenceCountry"
  | "languages"
  | "functionalLabels"
  | "contacts"
  | "insuranceType"
  | "insuranceProvider"
  | "insuranceNumber"
  | "addressSupplement"
  | "addressStreet"
  | "addressCity"
  | "addressZip"
  | "addressCountry";

export const patientProfileFieldKey = {
  firstName: "firstName",
  lastName: "lastName",
  birthDate: "birthDate",
  gender: "gender",
  contact: (contactId: string) => `contact:${contactId}`,
  trustedName: (contactId: string) => `trusted-name:${contactId}`,
  trustedPhone: (contactId: string) => `trusted-phone:${contactId}`,
  trustedEmail: (contactId: string) => `trusted-email:${contactId}`,
} as const;

export function validatePatientProfileForm(
  form: Pick<PatientEditFormState, "firstName" | "lastName" | "birthDate" | "gender">,
  contacts: PatientContactFormState[],
  trustedContacts: PatientTrustedContactFormState[],
  isMinor: boolean,
  messages: PatientProfileValidationMessages,
): Record<string, string> {
  const errors: Record<string, string> = {};
  if (!form.firstName.trim()) errors[patientProfileFieldKey.firstName] = messages.required;
  if (!form.lastName.trim()) errors[patientProfileFieldKey.lastName] = messages.required;
  if (!form.birthDate.trim()) errors[patientProfileFieldKey.birthDate] = messages.required;
  else if (isFutureBirthDate(form.birthDate, messages.today)) errors[patientProfileFieldKey.birthDate] = messages.futureBirthDate;
  else if (isTooEarlyBirthDate(form.birthDate)) errors[patientProfileFieldKey.birthDate] = messages.earlyBirthDate;
  if (!form.gender.trim()) errors[patientProfileFieldKey.gender] = messages.required;

  for (const contact of contacts) {
    const value = contact.value.trim();
    if (!value) continue;
    if (contact.contactKind === "email" ? !isValidEmailAddress(value) : !isValidPhoneNumber(value)) {
      errors[patientProfileFieldKey.contact(contact.id)] =
        contact.contactKind === "email" ? messages.invalidEmail : messages.invalidPhone;
    } else if (contact.contactKind === "email") {
      const noMail = noMailError(value, messages);
      if (noMail) errors[patientProfileFieldKey.contact(contact.id)] = noMail;
    }
  }

  for (const contact of trustedContacts) {
    const name = contact.name.trim();
    const phone = contact.phone.trim();
    const email = contact.email.trim();
    if (!name && !phone && !email && !contact.notes.trim()) continue;
    if (!name) errors[patientProfileFieldKey.trustedName(contact.id)] = messages.required;
    if (isMinor && !phone && !email) errors[patientProfileFieldKey.trustedPhone(contact.id)] = messages.required;
    if (phone && !isValidPhoneNumber(phone)) errors[patientProfileFieldKey.trustedPhone(contact.id)] = messages.invalidPhone;
    if (email && !isValidEmailAddress(email)) errors[patientProfileFieldKey.trustedEmail(contact.id)] = messages.invalidEmail;
    else {
      const noMail = email ? noMailError(email, messages) : undefined;
      if (noMail) errors[patientProfileFieldKey.trustedEmail(contact.id)] = noMail;
    }
  }
  return errors;
}

const GERMAN_POSTAL_CODE = /^\d{5}$/;
const POSTAL_CODE = /^[A-Za-z0-9](?:[A-Za-z0-9 -]{0,8}[A-Za-z0-9])?$/;
const GERMANY_VALUES = new Set(["de", "deu", "germany", "deutschland", "германия", "німеччина"]);

export function isGermanyCountry(country: string | null | undefined) {
  return GERMANY_VALUES.has((country ?? "").trim().toLowerCase());
}

export type PostalCodeMessages = {
  zipGermany: string;
  zipInvalid: string;
};

export function postalCodeError(
  zip: string,
  country: string | null | undefined,
  messages: PostalCodeMessages,
): string | undefined {
  const value = zip.trim();
  if (!value) return undefined;
  if (isGermanyCountry(country)) {
    return GERMAN_POSTAL_CODE.test(value) ? undefined : messages.zipGermany;
  }
  return POSTAL_CODE.test(value) ? undefined : messages.zipInvalid;
}

export function withMinorGuardianRelations(
  contacts: PatientTrustedContactFormState[],
  isMinor: boolean,
): PatientTrustedContactFormState[] {
  if (!isMinor) return contacts;
  return contacts.map((contact) =>
    ["guardian", "parent", "mother", "father"].includes(contact.relation.trim())
      ? contact
      : { ...contact, relation: "guardian" },
  );
}

export const newPatientFieldKey = {
  ...patientProfileFieldKey,
  addressZip: "addressZip",
  guardian: "guardian",
} as const;

export type NewPatientValidationMessages = PatientProfileValidationMessages &
  PostalCodeMessages & {
    minorNeedsGuardian: string;
  };

export function validateNewPatientForm(
  form: PatientFormState,
  isMinor: boolean,
  messages: NewPatientValidationMessages,
): Record<string, string> {
  const errors = validatePatientProfileForm(
    form,
    form.contacts,
    form.trustedContacts,
    isMinor,
    messages,
  );
  const zipError = postalCodeError(form.addressZip, form.addressCountry, messages);
  if (zipError) errors[newPatientFieldKey.addressZip] = zipError;
  if (
    isMinor &&
    !form.trustedContacts.some(
      (contact) =>
        ["guardian", "parent", "mother", "father"].includes(contact.relation) &&
        Boolean(contact.name.trim()) &&
        Boolean(contact.phone.trim() || contact.email.trim()),
    )
  ) {
    errors[newPatientFieldKey.guardian] = messages.minorNeedsGuardian;
  }
  return errors;
}
