import { normalizeCitizenships } from "@/components/ui/citizenship-multi-select";
import { emailDomainWarningText } from "@/components/email-domain-warning";
import { appDateKey } from "@/lib/app-time-zone";

import {
  computeAge,
  makePatientContactFormId,
  makePatientTrustedContactForm,
  normalizePatientContactForms,
  normalizePatientTrustedContactRelation,
  type PatientContactFormState,
  type PatientDetail,
  type PatientTrustedContactFormState,
} from "../../../model/list-model";
import { createPatientLeadOrigin } from "../../../model/patient-lead-origin";
import {
  validatePatientProfileForm,
  type ProfileEditorFocus,
} from "../../../model/profile-validation";
import type { PatientEditFormState } from "../../../model/sheet-forms";

export type PatientProfileDictionary = Record<string, string> & {
  uiText?: Record<string, string>;
};

const PROFILE_FOCUSABLE =
  "input:not([type=hidden]):not([disabled]), select:not([disabled]), textarea:not([disabled]), button:not([disabled]), [role=combobox]";

export const contactAddButtonClassName = "h-8 rounded-lg px-3 shadow-sm";

export function revealProfileEditorFocus(focus: ProfileEditorFocus): boolean {
  const target = document.querySelector<HTMLElement>(`[data-profile-focus="${focus}"]`);
  if (!target) return false;
  target.scrollIntoView({ block: "center" });
  const control = target.matches(PROFILE_FOCUSABLE)
    ? target
    : target.querySelector<HTMLElement>(PROFILE_FOCUSABLE);
  control?.focus({ preventScroll: true });
  return true;
}

function trustedContactRecordString(
  record: Record<string, unknown>,
  key: string,
) {
  const value = record[key];
  return typeof value === "string" ? value.trim() : "";
}

export function trustedContactsFromDetail(detail: PatientDetail): PatientTrustedContactFormState[] {
  const leadOrigin = createPatientLeadOrigin(detail);
  const leadContacts = leadOrigin.records("trusted_contacts").flatMap((contact) => {
    const name = trustedContactRecordString(contact, "name");
    if (!name) return [];
    const extraNotes = [
      trustedContactRecordString(contact, "email")
        ? `Email: ${trustedContactRecordString(contact, "email")}`
        : "",
      trustedContactRecordString(contact, "birth_date")
        ? `Geburtsdatum: ${trustedContactRecordString(contact, "birth_date")}`
        : "",
      trustedContactRecordString(contact, "address")
        ? `Adresse: ${trustedContactRecordString(contact, "address")}`
        : "",
    ].filter(Boolean).join("\n");
    return [{
      id: makePatientContactFormId("trusted-contact-lead"),
      persistedId: null,
      relatedPatientId: trustedContactRecordString(contact, "related_patient_id") || null,
      name,
      phone: trustedContactRecordString(contact, "phone"),
      email: trustedContactRecordString(contact, "email"),
      relation: normalizePatientTrustedContactRelation(trustedContactRecordString(contact, "relation")),
      notes: extraNotes,
      birthDate: /^\d{4}-\d{2}-\d{2}$/.test(trustedContactRecordString(contact, "birth_date"))
        ? trustedContactRecordString(contact, "birth_date")
        : "",
      citizenships: Array.isArray(contact.citizenships)
        ? normalizeCitizenships(contact.citizenships.filter((code): code is string => typeof code === "string"))
        : [],
    }];
  });
  if (leadContacts.length > 0) return leadContacts;

  const legacyName = detail.emergency_contact_name?.trim() ?? "";
  const legacyPhone = detail.emergency_contact_phone?.trim() ?? "";
  const legacyRelation = detail.emergency_contact_relation?.trim() ?? "";
  if (!legacyName && !legacyPhone && !legacyRelation) return [];
  return [{
    ...makePatientTrustedContactForm(normalizePatientTrustedContactRelation(legacyRelation)),
    name: legacyName,
    phone: legacyPhone,
  }];
}

export function contactAddLabel(
  contactKind: PatientContactFormState["contactKind"],
  dictionary: PatientProfileDictionary,
  lang: string,
) {
  const addLabel = dictionary.uiText?.patients_add ?? dictionary.patients_add ?? "Добавить";
  if (lang === "de") {
    return `${contactKind === "email" ? dictionary.field_email : dictionary.field_phone} ${addLabel}`;
  }
  return contactKind === "email"
    ? `${addLabel} электронную почту`
    : `${addLabel} телефон`;
}

export function isGuardianOrParentRelation(value: string) {
  return ["guardian", "parent", "mother", "father"].includes(value.trim());
}

export function normalizeMinorGuardianRelation(
  form: PatientEditFormState,
): PatientEditFormState {
  const age = computeAge(form.birthDate);
  if (age === null || age >= 18 || isGuardianOrParentRelation(form.emergencyContactRelation)) {
    return form;
  }
  return { ...form, emergencyContactRelation: "guardian" };
}

function contactFromLegacyField(
  contactKind: PatientContactFormState["contactKind"],
  value: string,
  isPrimary: boolean,
): PatientContactFormState {
  return {
    id: makePatientContactFormId(`patient-${contactKind}`),
    contactKind,
    contactType: "private",
    value,
    isPrimary,
    notes: "",
  };
}

export function patientEditFormContacts(form: PatientEditFormState): PatientContactFormState[] {
  const contacts = (form as { contacts?: PatientContactFormState[] }).contacts;
  if (Array.isArray(contacts)) return contacts;

  const fallbackContacts: PatientContactFormState[] = [];
  if (form.phonePrimary.trim()) {
    fallbackContacts.push(contactFromLegacyField("phone", form.phonePrimary, true));
  }
  if (form.phoneSecondary.trim()) {
    fallbackContacts.push(contactFromLegacyField("phone", form.phoneSecondary, false));
  }
  if (form.email.trim()) {
    fallbackContacts.push(contactFromLegacyField("email", form.email, true));
  }

  return normalizePatientContactForms(
    fallbackContacts.length > 0
      ? fallbackContacts
      : [
          contactFromLegacyField("phone", "", true),
          contactFromLegacyField("email", "", true),
        ],
  );
}

export function ensurePatientEditFormContacts(form: PatientEditFormState): PatientEditFormState {
  const contacts = patientEditFormContacts(form);
  return contacts === form.contacts ? form : { ...form, contacts };
}

export function profileFieldDomId(fieldKey: string) {
  return `patient-profile-${fieldKey.replace(/[^a-zA-Z0-9-]/g, "-")}`;
}

export function ProfileFieldError({ fieldKey, message }: { fieldKey: string; message?: string }) {
  if (!message) return null;
  return (
    <p id={`${profileFieldDomId(fieldKey)}-error`} className="text-xs text-destructive">
      {message}
    </p>
  );
}

export function patientProfileFieldErrors(
  form: PatientEditFormState,
  trustedContacts: PatientTrustedContactFormState[],
  dictionary: Record<string, string>,
  lang: string,
) {
  const age = computeAge(form.birthDate);
  return validatePatientProfileForm(
    form,
    patientEditFormContacts(form),
    trustedContacts,
    age !== null && age < 18,
    {
      required: dictionary.patient_profile_editor_required_field,
      invalidEmail: dictionary.patient_profile_editor_invalid_email,
      invalidPhone: dictionary.patient_profile_editor_invalid_phone,
      noMailEmail: (email) => emailDomainWarningText(email, lang),
      futureBirthDate: dictionary.patient_form_birth_date_future,
      earlyBirthDate: dictionary.patient_form_birth_date_too_early,
      today: appDateKey(),
    },
  );
}

export function profileFieldProps(fieldKey: string, fieldErrors: Record<string, string>) {
  const invalid = Boolean(fieldErrors[fieldKey]);
  return {
    id: profileFieldDomId(fieldKey),
    "aria-invalid": invalid || undefined,
    "aria-describedby": invalid ? `${profileFieldDomId(fieldKey)}-error` : undefined,
  };
}
