import { PhoneCall, Plus, Trash2 } from "lucide-react";

import { EmailDomainWarning } from "@/components/email-domain-warning";
import {
  Field as FormField,
  inputClass as formInputClassName,
  textareaClass as formTextareaClassName,
} from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";

import {
  makePatientTrustedContactForm,
  type PatientTrustedContactFormState,
} from "../../../model/list-model";
import { patientProfileFieldKey } from "../../../model/profile-validation";
import { PatientFormSection as FormSection } from "../../shared/patient-form-primitives";
import { TrustedContactIdentityFields } from "../../shared/trusted-contact-identity-fields";
import {
  ProfileFieldError,
  contactAddButtonClassName,
  isGuardianOrParentRelation,
  profileFieldDomId,
  profileFieldProps,
  type PatientProfileDictionary,
} from "./profile-editor-helpers";

export function PatientProfileTrustedContactsSection({
  dictionary,
  lang,
  isMinor,
  fieldErrors,
  trustedContacts,
  trustedContactsLoading,
  updateTrustedContacts,
}: {
  dictionary: PatientProfileDictionary;
  lang: string;
  isMinor: boolean;
  fieldErrors: Record<string, string>;
  trustedContacts: PatientTrustedContactFormState[];
  trustedContactsLoading: boolean;
  updateTrustedContacts: (contacts: PatientTrustedContactFormState[]) => void;
}) {
  const text = dictionary.uiText ?? {};
  const guardianLabel =
    dictionary.patient_relation_type_guardian ??
    text.patients_detail_guardian ??
    dictionary.common_not_set;
  const parentLabel =
    dictionary.patient_relation_type_parent ??
    text.patients_detail_parent ??
    dictionary.common_not_set;
  const trustedRelationOptions = [
    ["spouse", dictionary.patient_relation_type_spouse],
    ["wife", dictionary.patient_relation_type_wife],
    ["husband", dictionary.patient_relation_type_husband],
    ["parent", parentLabel],
    ["mother", dictionary.patient_relation_type_mother],
    ["father", dictionary.patient_relation_type_father],
    ["child", dictionary.patient_relation_type_child],
    ["sibling", dictionary.patient_relation_type_sibling],
    ["relative", dictionary.patient_relation_type_relative],
    ["guardian", guardianLabel],
    ["ward", dictionary.patient_relation_type_ward],
    ["caregiver", dictionary.patient_relation_type_caregiver],
    ["friend", dictionary.patient_relation_type_friend],
    ["other", dictionary.patient_relation_type_other],
  ] as const;

  const addTrustedContact = () => {
    updateTrustedContacts([
      ...trustedContacts,
      makePatientTrustedContactForm(isMinor ? "guardian" : "other"),
    ]);
  };
  const patchTrustedContact = (
    contactId: string,
    patch: Partial<PatientTrustedContactFormState>,
  ) => {
    updateTrustedContacts(trustedContacts.map((contact) => (
      contact.id === contactId ? { ...contact, ...patch } : contact
    )));
  };
  const removeTrustedContact = (contactId: string) => {
    updateTrustedContacts(trustedContacts.filter((contact) => contact.id !== contactId));
  };

  return (
    <FormSection
      icon={PhoneCall}
      className={isMinor ? "border-amber-200 bg-amber-50/60" : undefined}
      title={
        isMinor
          ? (text.patients_guardian_parent_contact ?? dictionary.patient_profile_editor_emergency_contact)
          : dictionary.patient_profile_editor_emergency_contact
      }
    >
      <div className="flex flex-wrap items-center justify-end gap-3">
        <Button
          type="button"
          size="sm"
          className={cn(contactAddButtonClassName, "shrink-0 gap-1.5")}
          onClick={addTrustedContact}
          disabled={trustedContactsLoading}
        >
          <Plus className="size-3.5" />
          {lang === "de" ? "Kontakt hinzufügen" : "Добавить контакт"}
        </Button>
      </div>
      {trustedContactsLoading ? (
        <div className="py-4 text-center text-sm text-muted-foreground">
          {dictionary.common_loading}
        </div>
      ) : trustedContacts.length === 0 ? (
        <div className="rounded-lg border border-dashed border-border px-3 py-5 text-center text-sm text-muted-foreground">
          {lang === "de"
            ? "Noch keine Kontakte oder Vertretungen hinzugefügt."
            : "Контакты и представители пока не добавлены."}
        </div>
      ) : (
        <div className="space-y-2.5">
          {trustedContacts.map((contact, index) => (
            <div key={contact.id} className="rounded-lg border border-border/70 bg-card p-3">
              <div className="mb-2.5 flex items-center justify-between gap-3">
                <p className="text-xs font-semibold text-foreground">
                  {lang === "de" ? "Kontakt / Vertretung" : "Контакт / представитель"} {index + 1}
                </p>
                <Button
                  type="button"
                  variant="ghost"
                  size="icon"
                  className="size-7 text-destructive hover:bg-destructive/10 hover:text-destructive"
                  aria-label={lang === "de" ? "Kontakt entfernen" : "Удалить контакт"}
                  onClick={() => removeTrustedContact(contact.id)}
                >
                  <Trash2 className="size-3.5" />
                </Button>
              </div>
              <div className="grid gap-2.5 md:grid-cols-3">
                <FormField label={dictionary.patient_profile_editor_contact_2} htmlFor={profileFieldDomId(patientProfileFieldKey.trustedName(contact.id))}>
                  <Input
                    {...profileFieldProps(patientProfileFieldKey.trustedName(contact.id), fieldErrors)}
                    value={contact.name}
                    onChange={(event) => patchTrustedContact(contact.id, { name: event.target.value })}
                    required={isMinor || Boolean(contact.phone || contact.relation || contact.notes)}
                    className={formInputClassName}
                  />
                  <ProfileFieldError
                    fieldKey={patientProfileFieldKey.trustedName(contact.id)}
                    message={fieldErrors[patientProfileFieldKey.trustedName(contact.id)]}
                  />
                </FormField>
                <FormField label={dictionary.patient_profile_editor_phone} htmlFor={profileFieldDomId(patientProfileFieldKey.trustedPhone(contact.id))}>
                  <Input
                    {...profileFieldProps(patientProfileFieldKey.trustedPhone(contact.id), fieldErrors)}
                    value={contact.phone}
                    onChange={(event) => patchTrustedContact(contact.id, { phone: event.target.value })}
                    required={isMinor && !contact.email.trim()}
                    className={formInputClassName}
                  />
                  <ProfileFieldError
                    fieldKey={patientProfileFieldKey.trustedPhone(contact.id)}
                    message={fieldErrors[patientProfileFieldKey.trustedPhone(contact.id)]}
                  />
                </FormField>
                <FormField label={dictionary.patient_profile_editor_relation}>
                  <NativeComboboxSelect
                    value={isMinor && !isGuardianOrParentRelation(contact.relation) ? "guardian" : contact.relation}
                    onChange={(event) => patchTrustedContact(contact.id, { relation: event.target.value ?? (isMinor ? "guardian" : "other") })}
                    required
                    className={cn("w-full", formInputClassName)}
                  >
                    {(isMinor
                      ? trustedRelationOptions.filter(([value]) => isGuardianOrParentRelation(value))
                      : trustedRelationOptions
                    ).map(([value, optionLabel]) => (
                      <option key={value} value={value}>{optionLabel}</option>
                    ))}
                  </NativeComboboxSelect>
                </FormField>
                <FormField label={dictionary.field_email} htmlFor={profileFieldDomId(patientProfileFieldKey.trustedEmail(contact.id))}>
                  <Input
                    {...profileFieldProps(patientProfileFieldKey.trustedEmail(contact.id), fieldErrors)}
                    type="email"
                    value={contact.email}
                    onChange={(event) => patchTrustedContact(contact.id, { email: event.target.value })}
                    className={formInputClassName}
                  />
                  <ProfileFieldError
                    fieldKey={patientProfileFieldKey.trustedEmail(contact.id)}
                    message={fieldErrors[patientProfileFieldKey.trustedEmail(contact.id)]}
                  />
                  <EmailDomainWarning
                    email={contact.email}
                    lang={lang}
                    enabled={!fieldErrors[patientProfileFieldKey.trustedEmail(contact.id)]}
                  />
                </FormField>
              </div>
              {contact.relatedPatientId ? null : (
                <TrustedContactIdentityFields
                  contact={contact}
                  lang={lang}
                  inputClassName={formInputClassName}
                  onChange={(patch) => patchTrustedContact(contact.id, patch)}
                />
              )}
              <FormField label={dictionary.patient_profile_editor_notes}>
                <textarea
                  className={cn(formTextareaClassName, "min-h-20")}
                  value={contact.notes}
                  onChange={(event) => patchTrustedContact(contact.id, { notes: event.target.value })}
                />
              </FormField>
            </div>
          ))}
        </div>
      )}
    </FormSection>
  );
}
