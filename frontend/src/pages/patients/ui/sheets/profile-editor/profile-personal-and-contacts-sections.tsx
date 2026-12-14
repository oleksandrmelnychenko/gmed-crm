import { ContactRound, Mail, MapPin, Phone, Trash2 } from "lucide-react";

import { EmailDomainWarning } from "@/components/email-domain-warning";
import {
  Field as FormField,
  checkboxClass,
  inputClass as formInputClassName,
} from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import {
  CitizenshipMultiSelect,
  citizenshipFieldLabel,
} from "@/components/ui/citizenship-multi-select";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";

import {
  computeAge,
  makePatientContactFormId,
  normalizePatientContactForms,
  patientTitleOptions,
  type PatientContactFormState,
} from "../../../model/list-model";
import { patientProfileFieldKey } from "../../../model/profile-validation";
import type { PatientEditFormState } from "../../../model/sheet-forms";
import {
  CountrySelect,
  PatientFormSection as FormSection,
  FunctionalLabelChips,
  LanguageChips,
} from "../../shared/patient-form-primitives";
import {
  ProfileFieldError,
  contactAddButtonClassName,
  contactAddLabel,
  isGuardianOrParentRelation,
  patientEditFormContacts,
  profileFieldDomId,
  profileFieldProps,
  type PatientProfileDictionary,
} from "./profile-editor-helpers";

export function PatientProfilePersonalSection({
  dictionary,
  lang,
  form,
  fieldErrors,
  isMinor,
  updateField,
}: {
  dictionary: PatientProfileDictionary;
  lang: string;
  form: PatientEditFormState;
  fieldErrors: Record<string, string>;
  isMinor: boolean;
  updateField: <K extends keyof PatientEditFormState>(
    field: K,
    value: PatientEditFormState[K],
  ) => void;
}) {
  const text = dictionary.uiText ?? {};

  function handleBirthDateChange(value: string) {
    updateField("birthDate", value);
    const nextAge = computeAge(value);
    if (
      nextAge !== null &&
      nextAge < 18 &&
      !isGuardianOrParentRelation(form.emergencyContactRelation)
    ) {
      updateField("emergencyContactRelation", "guardian");
    }
  }

  return (
    <FormSection icon={ContactRound} title={dictionary.patient_profile_editor_personal_data}>
      <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-6">
        <FormField label={dictionary.patient_profile_editor_title} className="lg:col-span-2">
          <NativeComboboxSelect
            value={form.title}
            onChange={(event) => updateField("title", event.target.value ?? "")}
            className={cn("w-full", formInputClassName)}
          >
            <option value="">{dictionary.common_not_set}</option>
            {patientTitleOptions(form.title).map((title) => (
              <option key={title} value={title}>{title}</option>
            ))}
          </NativeComboboxSelect>
        </FormField>
        <FormField label={dictionary.patient_profile_editor_first_name} htmlFor={profileFieldDomId(patientProfileFieldKey.firstName)} required className="lg:col-span-2">
          <Input
            {...profileFieldProps(patientProfileFieldKey.firstName, fieldErrors)}
            value={form.firstName}
            onChange={(event) => updateField("firstName", event.target.value)}
            required
            className={formInputClassName}
          />
          <ProfileFieldError fieldKey={patientProfileFieldKey.firstName} message={fieldErrors[patientProfileFieldKey.firstName]} />
        </FormField>
        <FormField label={dictionary.patient_profile_editor_last_name} htmlFor={profileFieldDomId(patientProfileFieldKey.lastName)} required className="lg:col-span-2">
          <Input
            {...profileFieldProps(patientProfileFieldKey.lastName, fieldErrors)}
            value={form.lastName}
            onChange={(event) => updateField("lastName", event.target.value)}
            required
            className={formInputClassName}
          />
          <ProfileFieldError fieldKey={patientProfileFieldKey.lastName} message={fieldErrors[patientProfileFieldKey.lastName]} />
        </FormField>
        <FormField label={dictionary.patients_birth_date} htmlFor={profileFieldDomId(patientProfileFieldKey.birthDate)} required className="lg:col-span-3">
          <Input
            {...profileFieldProps(patientProfileFieldKey.birthDate, fieldErrors)}
            type="date"
            value={form.birthDate}
            onChange={(event) => handleBirthDateChange(event.target.value)}
            required
            className={formInputClassName}
          />
          <ProfileFieldError fieldKey={patientProfileFieldKey.birthDate} message={fieldErrors[patientProfileFieldKey.birthDate]} />
        </FormField>
        <FormField label={dictionary.patients_gender} htmlFor={profileFieldDomId(patientProfileFieldKey.gender)} required className="lg:col-span-3">
          <NativeComboboxSelect
            {...profileFieldProps(patientProfileFieldKey.gender, fieldErrors)}
            value={form.gender}
            onChange={(event) => updateField("gender", event.target.value)}
            required
            className={cn("w-full", formInputClassName)}
          >
            <option value="male">{text.patients_gender_male ?? dictionary.gender_male}</option>
            <option value="female">{text.patients_gender_female ?? dictionary.gender_female}</option>
            <option value="diverse">{text.patients_gender_diverse ?? dictionary.gender_diverse}</option>
          </NativeComboboxSelect>
          <ProfileFieldError fieldKey={patientProfileFieldKey.gender} message={fieldErrors[patientProfileFieldKey.gender]} />
        </FormField>
      </div>
      {isMinor ? (
        <div className="rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-sm text-amber-800">
          {text.patients_minor_guardian_notice ?? dictionary.patient_profile_editor_emergency_contact}
        </div>
      ) : null}
      <div className="grid gap-2.5 md:grid-cols-2">
        <FormField label={citizenshipFieldLabel(lang)}>
          <div data-profile-focus="citizenships">
            <CitizenshipMultiSelect
              value={form.citizenships}
              onChange={(value) => updateField("citizenships", value)}
              className={cn("w-full", formInputClassName)}
            />
          </div>
        </FormField>
        <FormField label={dictionary.patient_profile_editor_residence_country}>
          <div data-profile-focus="residenceCountry">
            <CountrySelect
              value={form.residenceCountry}
              onChange={(value) => updateField("residenceCountry", value)}
              placeholder={dictionary.common_not_set}
            />
          </div>
        </FormField>
      </div>
      <FormField label={dictionary.patient_profile_editor_languages}>
        <div data-profile-focus="languages">
          <LanguageChips
            value={form.languages}
            onChange={(next) => updateField("languages", next)}
            placeholder={
              dictionary.uiText?.patients_languages_select_placeholder ??
              "patients_languages_select_placeholder"
            }
          />
        </div>
      </FormField>
      <FormField label={dictionary.patient_profile_editor_functional_labels}>
        <div data-profile-focus="functionalLabels">
          <FunctionalLabelChips
            value={form.functionalLabels}
            onChange={(next) => updateField("functionalLabels", next)}
          />
        </div>
      </FormField>
    </FormSection>
  );
}

export function PatientProfileContactsSection({
  dictionary,
  lang,
  form,
  fieldErrors,
  updateContacts,
}: {
  dictionary: PatientProfileDictionary;
  lang: string;
  form: PatientEditFormState;
  fieldErrors: Record<string, string>;
  updateContacts: (contacts: PatientContactFormState[]) => void;
}) {
  const text = dictionary.uiText ?? {};
  const label = (key: string, fallback: string) => text[key] ?? dictionary[key] ?? fallback;
  const contactTypeLabel = (value: PatientContactFormState["contactType"]) => {
    if (value === "work") return label("providers_contact_type_work", dictionary.common_not_set);
    if (value === "other") return label("providers_contact_type_other", dictionary.common_not_set);
    return label("providers_contact_type_private", dictionary.common_not_set);
  };
  const contactValueLabel = (contactKind: PatientContactFormState["contactKind"]) =>
    contactKind === "email" ? dictionary.field_email : dictionary.field_phone;
  const contacts = patientEditFormContacts(form);

  function updateContact(
    contactId: string,
    patch: Partial<PatientContactFormState>,
  ) {
    const changedContact = contacts.find((contact) => contact.id === contactId);
    const changedContactKind = patch.contactKind ?? changedContact?.contactKind;
    const changedContacts = contacts.map((contact) => {
      const nextContact =
        contact.id === contactId ? { ...contact, ...patch } : contact;
      if (
        patch.isPrimary &&
        contact.id !== contactId &&
        changedContactKind &&
        nextContact.contactKind === changedContactKind
      ) {
        return { ...nextContact, isPrimary: false };
      }
      return nextContact;
    });
    updateContacts(normalizePatientContactForms(changedContacts));
  }

  function addContact(preferredKind?: PatientContactFormState["contactKind"]) {
    const hasPhone = contacts.some((contact) => contact.contactKind === "phone");
    const contactKind = preferredKind ?? (hasPhone ? "email" : "phone");
    updateContacts(
      normalizePatientContactForms([
        ...contacts,
        {
          id: makePatientContactFormId("patient-contact"),
          contactKind,
          contactType: "private",
          value: "",
          isPrimary: !contacts.some((contact) => contact.contactKind === contactKind),
          notes: "",
        },
      ]),
    );
  }

  function removeContact(contactId: string) {
    updateContacts(
      normalizePatientContactForms(
        contacts.filter((contact) => contact.id !== contactId),
      ),
    );
  }

  return (
    <FormSection icon={Phone} title={dictionary.patient_profile_editor_contact} focusKey="contacts">
      <div className="space-y-2.5">
        {contacts.map((contact) => (
          <div
            key={contact.id}
            className="min-w-0 rounded-lg border border-border bg-muted/10 p-3"
          >
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex min-w-0 items-center gap-2">
                <span className="flex size-8 shrink-0 items-center justify-center rounded-lg bg-muted text-muted-foreground">
                  {contact.contactKind === "email" ? (
                    <Mail className="size-4" />
                  ) : (
                    <Phone className="size-4" />
                  )}
                </span>
                <div className="min-w-0">
                  <p className="min-w-0 max-w-full break-words text-[13px] font-semibold tracking-tight text-foreground">
                    {contactValueLabel(contact.contactKind)}
                  </p>
                  <p className="mt-0.5 text-xs text-muted-foreground">
                    {contactTypeLabel(contact.contactType)}
                  </p>
                </div>
              </div>
              <div className="flex flex-wrap items-center gap-2">
                <label className="flex items-center gap-2 text-xs text-muted-foreground">
                  <input
                    type="checkbox"
                    checked={contact.isPrimary}
                    onChange={(event) =>
                      updateContact(contact.id, {
                        isPrimary: event.target.checked,
                      })
                    }
                    className={checkboxClass}
                  />
                  {label("providers_contact_primary", dictionary.common_not_set)}
                </label>
                <Button
                  type="button"
                  variant="outline"
                  size="icon-sm"
                  className="text-destructive hover:bg-destructive/10 hover:text-destructive"
                  title={dictionary.common_remove}
                  aria-label={dictionary.common_remove}
                  onClick={() => removeContact(contact.id)}
                >
                  <Trash2 className="size-3.5" />
                </Button>
              </div>
            </div>

            <div className="mt-3 grid gap-3 sm:grid-cols-2 xl:grid-cols-[minmax(200px,1fr)_minmax(140px,0.8fr)_minmax(220px,1.4fr)]">
              <FormField label={label("providers_contact_kind", dictionary.common_not_set)}>
                <NativeComboboxSelect
                  value={contact.contactKind}
                  onChange={(event) =>
                    updateContact(contact.id, {
                      contactKind:
                        event.target.value === "email" ? "email" : "phone",
                    })
                  }
                  className={cn("w-full", formInputClassName)}
                >
                  <option value="phone">{dictionary.field_phone}</option>
                  <option value="email">{dictionary.field_email}</option>
                </NativeComboboxSelect>
              </FormField>
              <FormField label={label("providers_contact_type", dictionary.common_not_set)}>
                <NativeComboboxSelect
                  value={contact.contactType}
                  onChange={(event) =>
                    updateContact(contact.id, {
                      contactType:
                        event.target.value === "work" ||
                        event.target.value === "other"
                          ? event.target.value
                          : "private",
                    })
                  }
                  className={cn("w-full", formInputClassName)}
                >
                  <option value="private">
                    {label("providers_contact_type_private", dictionary.common_not_set)}
                  </option>
                  <option value="work">
                    {label("providers_contact_type_work", dictionary.common_not_set)}
                  </option>
                  <option value="other">
                    {label("providers_contact_type_other", dictionary.common_not_set)}
                  </option>
                </NativeComboboxSelect>
              </FormField>
              <FormField label={contactValueLabel(contact.contactKind)} htmlFor={profileFieldDomId(patientProfileFieldKey.contact(contact.id))} className="sm:col-span-2 xl:col-span-1">
                <Input
                  {...profileFieldProps(patientProfileFieldKey.contact(contact.id), fieldErrors)}
                  type={contact.contactKind === "email" ? "email" : "tel"}
                  value={contact.value}
                  onChange={(event) =>
                    updateContact(contact.id, { value: event.target.value })
                  }
                  className={formInputClassName}
                />
                <ProfileFieldError
                  fieldKey={patientProfileFieldKey.contact(contact.id)}
                  message={fieldErrors[patientProfileFieldKey.contact(contact.id)]}
                />
                <EmailDomainWarning
                  email={contact.value}
                  lang={lang}
                  enabled={contact.contactKind === "email" && !fieldErrors[patientProfileFieldKey.contact(contact.id)]}
                />
              </FormField>
            </div>
          </div>
        ))}
        <div className="flex flex-wrap gap-2">
          <Button
            type="button"
            size="sm"
            className={contactAddButtonClassName}
            onClick={() => addContact("phone")}
          >
            <Phone className="size-3.5" />
            {contactAddLabel("phone", dictionary, lang)}
          </Button>
          <Button
            type="button"
            size="sm"
            className={contactAddButtonClassName}
            onClick={() => addContact("email")}
          >
            <Mail className="size-3.5" />
            {contactAddLabel("email", dictionary, lang)}
          </Button>
        </div>
      </div>
    </FormSection>
  );
}

export function PatientProfileAddressSection({
  dictionary,
  lang,
  form,
  updateField,
}: {
  dictionary: PatientProfileDictionary;
  lang: string;
  form: PatientEditFormState;
  updateField: <K extends keyof PatientEditFormState>(
    field: K,
    value: PatientEditFormState[K],
  ) => void;
}) {
  return (
    <FormSection icon={MapPin} title={dictionary.patient_profile_editor_address}>
      <FormField label={dictionary.patient_profile_editor_address_supplement}>
        <Input
          data-profile-focus="addressSupplement"
          value={form.addressSupplement}
          onChange={(event) => updateField("addressSupplement", event.target.value)}
          placeholder={lang === "de" ? "z. B. Internat, Klinik & Abteilung, c/o" : "напр. название школы, клиника и отделение, c/o"}
          className={formInputClassName}
        />
      </FormField>
      <FormField label={dictionary.patient_profile_editor_street}>
        <Input
          data-profile-focus="addressStreet"
          value={form.addressStreet}
          onChange={(event) => updateField("addressStreet", event.target.value)}
          className={formInputClassName}
        />
      </FormField>
      <div className="grid gap-2.5 md:grid-cols-3">
        <FormField label={dictionary.patient_profile_editor_city}>
          <Input
            data-profile-focus="addressCity"
            value={form.addressCity}
            onChange={(event) => updateField("addressCity", event.target.value)}
            className={formInputClassName}
          />
        </FormField>
        <FormField label={dictionary.patient_profile_editor_zip}>
          <Input
            data-profile-focus="addressZip"
            value={form.addressZip}
            onChange={(event) => updateField("addressZip", event.target.value)}
            className={formInputClassName}
          />
        </FormField>
        <FormField label={dictionary.patient_profile_editor_address_country}>
          <div data-profile-focus="addressCountry">
            <CountrySelect
              value={form.addressCountry}
              onChange={(value) => updateField("addressCountry", value)}
              placeholder={dictionary.common_not_set}
            />
          </div>
        </FormField>
      </div>
    </FormSection>
  );
}
