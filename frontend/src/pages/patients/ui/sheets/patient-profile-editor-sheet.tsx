import { hasFormChanges } from "@/lib/form-changes";
import {
  memo,
  useCallback,
  useEffect,
  useRef,
  useState,
  type ChangeEvent,
  type FormEvent,
} from "react";
import {
  ContactRound,
  FileText,
  IdCard,
  LoaderCircle,
  Mail,
  MapPin,
  NotebookPen,
  Phone,
  PhoneCall,
  Plus,
  Save,
  Scale,
  ShieldCheck,
  Trash2,
  TriangleAlert,
  Upload,
  UserRoundPen,
} from "lucide-react";

import {
  CountrySelect,
  PatientFormSection as FormSection,
  FunctionalLabelChips,
  LanguageChips,
  parseFunctionalLabels,
} from "../shared/patient-form-primitives";
import { Button } from "@/components/ui/button";
import {
  CitizenshipMultiSelect,
  citizenshipFieldLabel,
  normalizeCitizenships,
} from "@/components/ui/citizenship-multi-select";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { EmailDomainWarning, emailDomainWarningText } from "@/components/email-domain-warning";
import { toast } from "@/components/ui/toast";
import {
  Field as FormField,
  checkboxClass,
  inputClass as formInputClassName,
  textareaClass as formTextareaClassName,
} from "@/components/ui-shell";
import { apiFetch, clearApiCache } from "@/lib/api";
import { appDateKey } from "@/lib/app-time-zone";
import { cn } from "@/lib/utils";
import { RECOGNIZED_DOCUMENT_FIELDS } from "@/pages/leads/model/identity-recognition";
import { idDocumentTypeLabel } from "@/pages/leads/model/lead-gwg-statements";
import { ID_DOCUMENT_TYPES } from "@/pages/leads/model/lead-identity-document-data";
import { LeadIdentityRecognition, type RecognitionScan } from "@/pages/leads/ui/lead-identity-recognition";

import type { DocumentItem } from "../../model/detail-tab-types";
import { isPatientIdentityDocument } from "../../model/patient-identity-documents";

import { updatePatient } from "../../data/patient-mutations";
import {
  deletePatientRelation,
  fetchPatientRelations,
  PATIENT_RELATIONS_UPDATED_EVENT,
  uploadPatientDocument,
  upsertPatientRelation,
} from "../../data/patient-detail-mutations";
import {
  computeAge,
  makePatientContactFormId,
  makePatientTrustedContactForm,
  normalizePatientContactForms,
  normalizePatientTrustedContactRelation,
  parseLanguages,
  patientContactFormsToPayload,
  patientTitleOptions,
  patientTrustedContactIdentityPayload,
  patientTrustedContactsFromRelations,
  type PatientContactFormState,
  type PatientDetail,
  type PatientTrustedContactFormState,
} from "../../model/list-model";
import { identityDocumentLabels } from "../../model/identity-document-labels";
import { createPatientLeadOrigin } from "../../model/patient-lead-origin";
import {
  patientProfileFieldKey,
  validatePatientProfileForm,
  type ProfileEditorFocus,
} from "../../model/profile-validation";
import {
  buildPatientIdentityDocumentUploadFormData,
  patientToEditForm,
  type PatientEditFormState,
} from "../../model/sheet-forms";
import {
  PATIENT_CONTRACT_STATUS_OPTIONS,
  complianceRevocationNote,
  complianceRevocationText,
  serializePatientLegalStatus,
  type ComplianceRevocationNote,
  type PatientLegalStatus,
} from "../../model/legal-status";
import { LegalStatusPill } from "../shared/legal-status-pill";
import { TrustedContactIdentityFields } from "../shared/trusted-contact-identity-fields";
import { PatientSheetScaffold } from "../shared/patient-sheet-scaffold";

type PatientProfileEditorSheetProps = {
  open: boolean;
  patientId: string | undefined;
  detail: PatientDetail | null;
  dictionary: Record<string, string> & { uiText?: Record<string, string> };
  lang: string;
  statusLabel: (status: string) => string;
  onOpenChange: (open: boolean) => void;
  onSaved: () => void;
  onError: (message: string) => void;
  /** The field or section the dialog opens at (a pencil of the profile card, QA T6-12). */
  initialFocus?: ProfileEditorFocus | null;
};

const PROFILE_FOCUSABLE =
  "input:not([type=hidden]):not([disabled]), select:not([disabled]), textarea:not([disabled]), button:not([disabled]), [role=combobox]";

/**
 * Scrolls the dialog to the field a pencil named and focuses its control;
 * false while it is not rendered yet.
 */
function revealProfileEditorFocus(focus: ProfileEditorFocus): boolean {
  const target = document.querySelector<HTMLElement>(`[data-profile-focus="${focus}"]`);
  if (!target) return false;
  target.scrollIntoView({ block: "center" });
  const control = target.matches(PROFILE_FOCUSABLE)
    ? target
    : target.querySelector<HTMLElement>(PROFILE_FOCUSABLE);
  control?.focus({ preventScroll: true });
  return true;
}

const contactAddButtonClassName =
  "h-8 rounded-lg px-3 shadow-sm"; // primary «add» buttons (QA T6-22: the outline variant drew them as outline)

function trustedContactRecordString(
  record: Record<string, unknown>,
  key: string,
) {
  const value = record[key];
  return typeof value === "string" ? value.trim() : "";
}

function trustedContactsFromDetail(detail: PatientDetail): PatientTrustedContactFormState[] {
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

function contactAddLabel(
  contactKind: PatientContactFormState["contactKind"],
  dictionary: Record<string, string> & { uiText?: Record<string, string> },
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

function isGuardianOrParentRelation(value: string) {
  return ["guardian", "parent", "mother", "father"].includes(value.trim());
}

function normalizeMinorGuardianRelation(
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

function patientEditFormContacts(form: PatientEditFormState): PatientContactFormState[] {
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

function ensurePatientEditFormContacts(form: PatientEditFormState): PatientEditFormState {
  const contacts = patientEditFormContacts(form);
  return contacts === form.contacts ? form : { ...form, contacts };
}

function PatientProfileEditorSheet(props: PatientProfileEditorSheetProps) {
  return (
    <PatientProfileEditorSheetContent
      key={`${props.open ? "open" : "closed"}:${props.detail?.id ?? "none"}`}
      {...props}
    />
  );
}

/** DOM id of a profile field, so an error can name and focus it. */
function profileFieldDomId(fieldKey: string) {
  return `patient-profile-${fieldKey.replace(/[^a-zA-Z0-9-]/g, "-")}`;
}

function ProfileFieldError({ fieldKey, message }: { fieldKey: string; message?: string }) {
  if (!message) return null;
  return (
    <p id={`${profileFieldDomId(fieldKey)}-error`} className="text-xs text-destructive">
      {message}
    </p>
  );
}

/** The profile checks of the lead wizard, with this editor's messages. */
function patientProfileFieldErrors(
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

/** id and ARIA state of a field that may carry a validation error. */
function profileFieldProps(fieldKey: string, fieldErrors: Record<string, string>) {
  const invalid = Boolean(fieldErrors[fieldKey]);
  return {
    id: profileFieldDomId(fieldKey),
    "aria-invalid": invalid || undefined,
    "aria-describedby": invalid ? `${profileFieldDomId(fieldKey)}-error` : undefined,
  };
}

type PatientProfileEditorFormSectionsProps = {
  dictionary: Record<string, string> & { uiText?: Record<string, string> };
  lang: string;
  form: PatientEditFormState;
  fieldErrors: Record<string, string>;
  trustedContacts: PatientTrustedContactFormState[];
  trustedContactsLoading: boolean;
  statusLabel: (status: string) => string;
  updateField: <K extends keyof PatientEditFormState>(field: K, value: PatientEditFormState[K]) => void;
  updateContacts: (contacts: PatientContactFormState[]) => void;
  updateTrustedContacts: (contacts: PatientTrustedContactFormState[]) => void;
  updateLegalStatusField: <K extends keyof PatientLegalStatus>(field: K, value: PatientLegalStatus[K]) => void;
  /** Why "compliance completed" is off after a revoked consent. */
  complianceNote: ComplianceRevocationNote | null;
  /** Type of the stored identity document (`id_document_type`), for its labels. */
  idDocumentType?: string | null;
  /** The patient's own identity scans, offered for «Распознать со скана». */
  identityScans?: readonly RecognitionScan[];
  /** Upload one or more passport/identity scans directly from the profile editor. */
  onUploadIdentityScans?: (files: FileList) => void;
  uploadingIdentityScan?: boolean;
  identityScanUploadError?: string;
};

/**
 * The patient's own identity scans while the editor is open (owner
 * 2026-11-13: recognition wherever ID data are typed). A role that may not
 * list the documents gets none, and no reading is offered.
 */
export function usePatientIdentityScans(
  open: boolean,
  patientId: string | undefined,
  revision = 0,
): RecognitionScan[] {
  const [scans, setScans] = useState<RecognitionScan[]>([]);
  useEffect(() => {
    if (!open || !patientId) {
      setScans([]);
      return;
    }
    let active = true;
    apiFetch<DocumentItem[]>(`/patients/${encodeURIComponent(patientId)}/documents`)
      .then((documents) => {
        if (!active) return;
        setScans(
          (Array.isArray(documents) ? documents : [])
            .filter(isPatientIdentityDocument)
            .map((document) => ({ id: document.id, name: document.filename || document.auto_name || "" })),
        );
      })
      .catch(() => {
        if (active) setScans([]);
      });
    return () => {
      active = false;
    };
  }, [open, patientId, revision]);
  return scans;
}

function PatientProfileEditorFormSections({
  dictionary,
  lang,
  idDocumentType,
  identityScans = [],
  onUploadIdentityScans,
  uploadingIdentityScan = false,
  identityScanUploadError = "",
  form,
  fieldErrors,
  trustedContacts,
  trustedContactsLoading,
  statusLabel,
  updateField,
  updateContacts,
  updateTrustedContacts,
  updateLegalStatusField,
  complianceNote,
}: PatientProfileEditorFormSectionsProps) {
  const identityUploadInputRef = useRef<HTMLInputElement | null>(null);
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const age = computeAge(form.birthDate);
  const isMinor = age !== null && age < 18;
  const identityLabels = identityDocumentLabels(form.idDocumentType || idDocumentType, lang, {
    patient_profile_editor_passport: dictionary.patient_profile_editor_passport,
    patient_profile_editor_passport_number: dictionary.patient_profile_editor_passport_number,
  });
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
  const label = (key: string, fallback: string) => text[key] ?? dictionary[key] ?? fallback;
  const contactTypeLabel = (value: PatientContactFormState["contactType"]) => {
    if (value === "work") return label("providers_contact_type_work", dictionary.common_not_set);
    if (value === "other") return label("providers_contact_type_other", dictionary.common_not_set);
    return label("providers_contact_type_private", dictionary.common_not_set);
  };
  const contactValueLabel = (contactKind: PatientContactFormState["contactKind"]) =>
    contactKind === "email" ? dictionary.field_email : dictionary.field_phone;
  const contacts = patientEditFormContacts(form);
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

  return (        <div className="space-y-4">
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
                      // The picker's own prompt, as in "New patient" — not the
                      // free-text hint "e.g. de, uk" (QA 2026-10-12 B2-13).
                      placeholder={
                        dictionary.uiText?.patients_languages_select_placeholder ??
                        "patients_languages_select_placeholder"
                      }
                    />
                  </div>
                </FormField>
                <FormField
                  label={dictionary.patient_profile_editor_functional_labels}
                >
                  <div data-profile-focus="functionalLabels">
                    <FunctionalLabelChips
                      value={form.functionalLabels}
                      onChange={(next) => updateField("functionalLabels", next)}
                    />
                  </div>
                </FormField>
              </FormSection>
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
              <FormSection icon={IdCard} title={identityLabels.title}>
                {onUploadIdentityScans ? (
                  <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border/60 bg-muted/20 px-3 py-2">
                    <div className="min-w-0 flex-1 text-xs text-muted-foreground">
                      {identityScans.length > 0 ? (
                        <span className="inline-flex max-w-full items-center gap-1.5 text-foreground">
                          <FileText className="size-3.5 shrink-0 text-muted-foreground" />
                          <span className="truncate">
                            {identityScans.map((scan) => scan.name).filter(Boolean).join(", ")}
                          </span>
                        </span>
                      ) : (
                        <span>
                          {tx(
                            "Скан паспорта или удостоверения личности пока не загружен",
                            "Noch kein Ausweis- oder Passscan hochgeladen",
                          )}
                        </span>
                      )}
                      {identityScanUploadError ? (
                        <p className="mt-1 text-destructive">{identityScanUploadError}</p>
                      ) : null}
                    </div>
                    <input
                      ref={identityUploadInputRef}
                      type="file"
                      accept="application/pdf,image/jpeg,image/png,image/webp"
                      multiple
                      className="hidden"
                      data-testid="patient-profile-identity-upload-input"
                      onChange={(event: ChangeEvent<HTMLInputElement>) => {
                        const files = event.target.files;
                        if (files && files.length > 0) {
                          onUploadIdentityScans(files);
                        }
                        event.target.value = "";
                      }}
                    />
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      className="h-8 gap-1.5 rounded-lg"
                      disabled={uploadingIdentityScan}
                      data-testid="patient-profile-identity-upload-button"
                      onClick={() => identityUploadInputRef.current?.click()}
                    >
                      {uploadingIdentityScan ? (
                        <LoaderCircle className="size-3.5 animate-spin" />
                      ) : (
                        <Upload className="size-3.5" />
                      )}
                      {tx("Загрузить скан паспорта", "Ausweisscan hochladen")}
                    </Button>
                  </div>
                ) : null}
                {/* A proposal from the scan's machine readable zone: nothing is taken
                    before «Подставить отмеченное», the editor's own save stores it. */}
                <LeadIdentityRecognition
                  scans={identityScans}
                  draft={{
                    type: form.idDocumentType,
                    number: form.passportNumber,
                    authority: form.idIssuingAuthority,
                    country: form.idIssuingCountry,
                    issuedOn: form.idIssuedOn,
                    validUntil: form.passportExpiry,
                    unreadable: false,
                  }}
                  documentFields={RECOGNIZED_DOCUMENT_FIELDS}
                  onApply={(patch) => {
                    if (patch.type !== undefined) updateField("idDocumentType", patch.type);
                    if (patch.number !== undefined) updateField("passportNumber", patch.number);
                    if (patch.authority !== undefined) updateField("idIssuingAuthority", patch.authority);
                    if (patch.country !== undefined) updateField("idIssuingCountry", patch.country);
                    if (patch.issuedOn !== undefined) updateField("idIssuedOn", patch.issuedOn);
                    if (patch.validUntil !== undefined) updateField("passportExpiry", patch.validUntil);
                  }}
                  holder={{
                    lastName: form.lastName,
                    firstName: form.firstName,
                    birthDate: form.birthDate,
                    citizenships: form.citizenships,
                  }}
                  tx={tx}
                  lang={lang}
                  testId="patient-profile-id-recognition"
                />
                <div className="grid gap-2.5 md:grid-cols-2">
                  <FormField label={tx("Вид документа", "Dokumentart")}>
                    <NativeComboboxSelect
                      value={form.idDocumentType || "__unset__"}
                      onChange={(event) =>
                        updateField(
                          "idDocumentType",
                          event.target.value === "__unset__" ? "" : event.target.value ?? "",
                        )
                      }
                      className={cn("w-full", formInputClassName)}
                    >
                      <option value="__unset__">{dictionary.common_not_set}</option>
                      {ID_DOCUMENT_TYPES.map((type) => (
                        <option key={type} value={type}>
                          {idDocumentTypeLabel(type, tx)}
                        </option>
                      ))}
                    </NativeComboboxSelect>
                  </FormField>
                  <FormField label={identityLabels.number}>
                    <Input
                      value={form.passportNumber}
                      onChange={(event) =>
                        updateField("passportNumber", event.target.value)
                      }
                      className={formInputClassName}
                    />
                  </FormField>
                  <FormField label={tx("Кем выдан", "Ausstellende Behörde")}>
                    <Input
                      value={form.idIssuingAuthority}
                      maxLength={200}
                      onChange={(event) =>
                        updateField("idIssuingAuthority", event.target.value)
                      }
                      className={formInputClassName}
                    />
                  </FormField>
                  <FormField label={tx("Страна выдачи", "Ausstellungsstaat")}>
                    <CountrySelect
                      value={form.idIssuingCountry}
                      onChange={(value) => updateField("idIssuingCountry", value)}
                      placeholder={dictionary.common_not_set}
                    />
                  </FormField>
                  <FormField label={tx("Дата выдачи", "Ausstellungsdatum")}>
                    <Input
                      type="date"
                      value={form.idIssuedOn}
                      onChange={(event) =>
                        updateField("idIssuedOn", event.target.value)
                      }
                      className={formInputClassName}
                    />
                  </FormField>
                  <FormField label={dictionary.patient_profile_editor_passport_expiry}>
                    <Input
                      type="date"
                      value={form.passportExpiry}
                      onChange={(event) =>
                        updateField("passportExpiry", event.target.value)
                      }
                      className={formInputClassName}
                    />
                  </FormField>
                </div>
              </FormSection>
              <FormSection icon={ShieldCheck} title={dictionary.patient_profile_editor_insurance}>
                <div className="grid gap-2.5 md:grid-cols-3">
                  <FormField label={dictionary.patient_profile_editor_insurance_provider}>
                    <Input
                      data-profile-focus="insuranceProvider"
                      value={form.insuranceProvider}
                      onChange={(event) =>
                        updateField("insuranceProvider", event.target.value)
                      }
                      className={formInputClassName}
                    />
                  </FormField>
                  <FormField
                    label={dictionary.patient_profile_editor_insurance_number}
                  >
                    <Input
                      data-profile-focus="insuranceNumber"
                      value={form.insuranceNumber}
                      onChange={(event) =>
                        updateField("insuranceNumber", event.target.value)
                      }
                      className={formInputClassName}
                    />
                  </FormField>
                  <FormField label={dictionary.patient_profile_editor_insurance_type}>
                    <div data-profile-focus="insuranceType">
                    <NativeComboboxSelect
                      value={form.insuranceType || "__unset__"}


                      onChange={(event) => updateField(
                          "insuranceType",
                          event.target.value === "__unset__" ? "" : event.target.value ?? ""
                        )} className={cn("w-full", formInputClassName)}>
                        <option value="__unset__">{dictionary.common_not_set}</option>
                        <option value="private">{dictionary.patient_profile_editor_private}</option>
                        <option value="public">{dictionary.patient_profile_editor_public}</option>
                        <option value="self_pay">{dictionary.patient_profile_editor_self_pay}</option>
                        <option value="foreign">{dictionary.patient_profile_editor_foreign}</option>
                      </NativeComboboxSelect>
                    </div>
                  </FormField>
                </div>
              </FormSection>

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
                        {/* A separate person's identity data (client decision 2026-11-02); a linked record keeps its own. */}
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

              <PatientProfileLegalStatusSection
                dictionary={dictionary}
                lang={lang}
                form={form}
                statusLabel={statusLabel}
                updateLegalStatusField={updateLegalStatusField}
                complianceNote={complianceNote}
              />

              <PatientProfileNotesSections
                dictionary={dictionary}
                form={form}
                updateField={updateField}
              />
        </div>
  );
}

function PatientProfileLegalStatusSection({
  dictionary,
  lang,
  form,
  statusLabel,
  updateLegalStatusField,
  complianceNote,
}: {
  dictionary: Record<string, string> & { uiText?: Record<string, string> };
  lang: string;
  form: PatientEditFormState;
  statusLabel: (status: string) => string;
  updateLegalStatusField: <K extends keyof PatientLegalStatus>(
    field: K,
    value: PatientLegalStatus[K],
  ) => void;
  complianceNote: ComplianceRevocationNote | null;
}) {
  // "Compliance completed" waits for a consent signed after a revocation
  // (QA 2026-10-12 B2-13); the server refuses it too.
  const complianceBlocked =
    complianceNote?.state === "blocked" && !form.legalStatus.complianceCompleted;
  const complianceNoteText =
    complianceNote && !form.legalStatus.complianceCompleted
      ? complianceRevocationText(complianceNote, lang === "de" ? "de" : "ru")
      : "";
  type PatientLegalStatusFlag =
    | "dsgvoSigned"
    | "confidentialityReleaseSigned"
    | "identityVerified"
    | "documentPackComplete"
    | "complianceCompleted";
  // DSGVO consent and the confidentiality release follow signed documents
  // only (owner decision 2026-10-12): shown, never edited, never sent.
  const legalStatusItems: Array<{
    key: PatientLegalStatusFlag;
    label: string;
    documentBound?: boolean;
  }> = [
    {
      key: "dsgvoSigned",
      label: dictionary.patient_profile_editor_dsgvo_signed,
      documentBound: true,
    },
    {
      key: "confidentialityReleaseSigned",
      label: dictionary.patient_profile_editor_confidentiality_released,
      documentBound: true,
    },
    {
      key: "identityVerified",
      label: dictionary.patient_profile_editor_identity_verified,
    },
    {
      key: "documentPackComplete",
      label: dictionary.patient_profile_editor_document_pack_complete,
    },
    {
      key: "complianceCompleted",
      label: dictionary.patient_profile_editor_readiness_confirmed,
    },
  ];
  const readOnlyHint =
    dictionary.uiText?.patient_legal_doc_read_only_hint ?? "";

  return (
    <FormSection
      icon={Scale}
      title={dictionary.patients_legal_status}
      accessory={<LegalStatusPill status={form.legalStatus} />}
    >
      <div className="grid gap-2 md:grid-cols-2 xl:grid-cols-3">
        {legalStatusItems.map((item) => {
          const locked =
            item.documentBound || (item.key === "complianceCompleted" && complianceBlocked);
          const note = item.key === "complianceCompleted" ? complianceNoteText : "";
          return (
            <label
              key={item.key}
              title={item.documentBound ? readOnlyHint : note || undefined}
              className={cn(
                "flex items-center gap-2 rounded-lg border border-border/50 bg-card px-2.5 py-2 text-[12.5px] text-foreground transition-colors",
                locked
                  ? "cursor-not-allowed bg-muted/30 text-muted-foreground"
                  : "cursor-pointer hover:bg-muted/40",
              )}
            >
              <input
                type="checkbox"
                checked={Boolean(form.legalStatus[item.key])}
                disabled={locked}
                aria-readonly={locked ? true : undefined}
                onChange={(event) => {
                  if (locked) return;
                  updateLegalStatusField(item.key, event.target.checked);
                }}
                className={checkboxClass}
              />
              <span className="min-w-0">
                <span className="block">{item.label}</span>
                {note ? (
                  <span className="block text-[11px] leading-4 text-muted-foreground">{note}</span>
                ) : null}
              </span>
            </label>
          );
        })}
      </div>
      <FormField label={dictionary.patient_profile_editor_contract_status}>
        <NativeComboboxSelect
          value={form.legalStatus.contractStatus}
          disabled={form.legalStatus.contractStatusFromContracts === true}
          onChange={(event) =>
            updateLegalStatusField("contractStatus", event.target.value ?? "")
          }
          className={cn("w-full", formInputClassName)}
        >
          {PATIENT_CONTRACT_STATUS_OPTIONS.map((status) => (
            <option key={status} value={status}>
              {statusLabel(status)}
            </option>
          ))}
        </NativeComboboxSelect>
      </FormField>
      <FormField label={dictionary.patient_profile_editor_notes}>
        <textarea
          className={formTextareaClassName}
          value={form.legalStatus.notes}
          onChange={(event) => updateLegalStatusField("notes", event.target.value)}
          placeholder={
            dictionary.patient_profile_editor_pending_signatures_missing_ids_open_compliance_questions
          }
        />
      </FormField>
    </FormSection>
  );
}

function PatientProfileNotesSections({
  dictionary,
  form,
  updateField,
}: {
  dictionary: Record<string, string> & { uiText?: Record<string, string> };
  form: PatientEditFormState;
  updateField: <K extends keyof PatientEditFormState>(
    field: K,
    value: PatientEditFormState[K],
  ) => void;
}) {
  return (
    <>
      <FormSection icon={TriangleAlert} title={dictionary.patient_profile_editor_cave_warnings}>
        <textarea
          className={formTextareaClassName}
          value={form.clinicalWarnings}
          onChange={(event) => updateField("clinicalWarnings", event.target.value)}
          placeholder={
            dictionary.patient_profile_editor_persistent_clinical_warnings_or_safety_alerts
          }
        />
      </FormSection>

      <FormSection icon={NotebookPen} title={dictionary.patient_profile_editor_notes}>
        <textarea
          className={formTextareaClassName}
          value={form.notes}
          onChange={(event) => updateField("notes", event.target.value)}
        />
      </FormSection>
    </>
  );
}

function PatientProfileEditorSheetContent({
  open,
  patientId,
  detail,
  dictionary,
  lang,
  statusLabel,
  onOpenChange,
  onSaved,
  onError,
  initialFocus = null,
}: PatientProfileEditorSheetProps) {
  // A pencil of the profile card opens the dialog at its field, not at the top (QA T6-12).
  useEffect(() => {
    if (!open || !initialFocus) return;
    // The dialog moves focus to its own first field when it opens, at a moment
    // of its own: for a short while the named field takes the focus back,
    // until the user clicks, types or scrolls.
    let frames = 0;
    let frame = 0;
    let userActed = false;
    const stop = () => {
      userActed = true;
    };
    document.addEventListener("pointerdown", stop, true);
    document.addEventListener("keydown", stop, true);
    document.addEventListener("wheel", stop, { capture: true, passive: true });
    document.addEventListener("touchstart", stop, { capture: true, passive: true });
    const reveal = () => {
      if (userActed) return;
      const target = document.querySelector<HTMLElement>(`[data-profile-focus="${initialFocus}"]`);
      if (!target?.contains(document.activeElement)) revealProfileEditorFocus(initialFocus);
      if (++frames < 45) frame = window.requestAnimationFrame(reveal);
    };
    frame = window.requestAnimationFrame(reveal);
    return () => {
      window.cancelAnimationFrame(frame);
      document.removeEventListener("pointerdown", stop, true);
      document.removeEventListener("keydown", stop, true);
      document.removeEventListener("wheel", stop, true);
      document.removeEventListener("touchstart", stop, true);
    };
  }, [initialFocus, open]);
  const [form, setForm] = useState<PatientEditFormState | null>(() =>
    open && detail
      ? normalizeMinorGuardianRelation(
          ensurePatientEditFormContacts(patientToEditForm(detail)),
        )
      : null,
  );
  const [trustedContacts, setTrustedContacts] = useState<PatientTrustedContactFormState[]>(() =>
    open && detail ? trustedContactsFromDetail(detail) : [],
  );
  const [initialForm] = useState(form);
  const [initialTrustedContacts, setInitialTrustedContacts] = useState(trustedContacts);
  const dirty = hasFormChanges(form, initialForm) || hasFormChanges(trustedContacts, initialTrustedContacts);
  const [initialTrustedContactIds, setInitialTrustedContactIds] = useState<string[]>([]);
  const [trustedContactsLoading, setTrustedContactsLoading] = useState(Boolean(open && patientId));
  const [busy, setBusy] = useState(false);
  const [saveError, setSaveError] = useState("");
  const [scansRevision, setScansRevision] = useState(0);
  const [uploadingIdentityScan, setUploadingIdentityScan] = useState(false);
  const [identityScanUploadError, setIdentityScanUploadError] = useState("");
  // Field errors appear after the first save attempt and then follow the input.
  const [validationAttempted, setValidationAttempted] = useState(false);
  const fieldErrors = validationAttempted && form
    ? patientProfileFieldErrors(form, trustedContacts, dictionary, lang)
    : {};
  const identityScans = usePatientIdentityScans(open, patientId, scansRevision);

  const handleUploadIdentityScans = useCallback(
    async (files: FileList) => {
      if (!patientId || uploadingIdentityScan) return;
      const list = Array.from(files);
      if (list.length === 0) return;
      setUploadingIdentityScan(true);
      setIdentityScanUploadError("");
      let uploadedCount = 0;
      const errors: string[] = [];
      try {
        for (const file of list) {
          if (file.size > 25 * 1024 * 1024) {
            errors.push(
              `${file.name}: ${lang === "de" ? "die Datei darf höchstens 25 MB groß sein" : "размер файла не должен превышать 25 МБ"}`,
            );
            continue;
          }
          try {
            const formData = buildPatientIdentityDocumentUploadFormData(patientId, file);
            await uploadPatientDocument(formData);
            uploadedCount += 1;
          } catch (error) {
            const message =
              error instanceof Error
                ? error.message
                : lang === "de"
                  ? "Scan konnte nicht hochgeladen werden"
                  : "Не удалось загрузить скан";
            errors.push(`${file.name}: ${message}`);
          }
        }
        if (uploadedCount > 0) {
          clearApiCache("/documents");
          clearApiCache(`/patients/${patientId}/documents`);
          setScansRevision((current) => current + 1);
          toast.success(
            lang === "de" ? "Ausweisscan hochgeladen" : "Скан документа загружен",
          );
          onSaved();
        }
        if (errors.length > 0) {
          setIdentityScanUploadError(errors.join("; "));
        }
      } finally {
        setUploadingIdentityScan(false);
      }
    },
    [lang, onSaved, patientId, uploadingIdentityScan],
  );

  useEffect(() => {
    if (!open || !patientId) {
      setTrustedContactsLoading(false);
      return;
    }
    let active = true;
    setTrustedContactsLoading(true);
    fetchPatientRelations(patientId)
      .then((relations) => {
        if (!active) return;
        const loadedContacts = patientTrustedContactsFromRelations(relations);
        if (loadedContacts.length > 0) {
          setTrustedContacts(loadedContacts);
          setInitialTrustedContacts(loadedContacts);
        }
        setInitialTrustedContactIds(loadedContacts.flatMap((contact) => (
          contact.persistedId ? [contact.persistedId] : []
        )));
      })
      .catch(() => {
        // Keep contacts transferred in the lead snapshot as a safe fallback.
      })
      .finally(() => {
        if (active) setTrustedContactsLoading(false);
      });
    return () => {
      active = false;
    };
  }, [open, patientId]);

  function updateField<K extends keyof PatientEditFormState>(
    field: K,
    value: PatientEditFormState[K]
  ) {
    setForm((current) => (current ? { ...current, [field]: value } : current));
  }

  function updateContacts(contacts: PatientContactFormState[]) {
    setForm((current) => (current ? { ...current, contacts } : current));
  }

  function updateLegalStatusField<K extends keyof PatientLegalStatus>(
    field: K,
    value: PatientLegalStatus[K]
  ) {
    setForm((current) =>
      current
        ? {
            ...current,
            legalStatus: { ...current.legalStatus, [field]: value },
          }
        : current
    );
  }

  const handleSubmit = useCallback(
    async (event: FormEvent<HTMLFormElement>) => {
      event.preventDefault();
      if (!patientId || !form || !dirty || busy || trustedContactsLoading) return;
      const firstInvalidField = Object.keys(
        patientProfileFieldErrors(form, trustedContacts, dictionary, lang),
      )[0];
      if (firstInvalidField) {
        setValidationAttempted(true);
        setSaveError(dictionary.patient_profile_editor_check_fields);
        document.getElementById(profileFieldDomId(firstInvalidField))?.focus();
        return;
      }
      setBusy(true);
      setSaveError("");
      onError("");
      try {
        const normalizedTrustedContacts = trustedContacts.flatMap((contact) => {
          const name = contact.name.trim();
          const phone = contact.phone.trim();
          const email = contact.email.trim();
          const relation = contact.relation.trim() || "other";
          const notes = contact.notes.trim();
          if (!name && !phone && !email && !notes) return [];
          if (!name) {
            throw new Error(
              lang === "de"
                ? "Namen des Kontakts bzw. der Vertretung angeben"
                : "Укажите имя контакта или представителя",
            );
          }
          return [{ ...contact, name, phone, email, relation, notes }];
        });
        const patientAge = computeAge(form.birthDate);
        const isMinor = patientAge !== null && patientAge < 18;
        if (isMinor && normalizedTrustedContacts.length === 0) {
          throw new Error(
            lang === "de"
              ? "Für Minderjährige ist ein Elternteil oder Vormund erforderlich"
              : "Для несовершеннолетнего укажите родителя или опекуна",
          );
        }
        const primaryTrustedContact = normalizedTrustedContacts[0];
        const contactPayload = patientContactFormsToPayload(
          patientEditFormContacts(form),
        );
        await updatePatient(patientId, {
          title: form.title,
          first_name: form.firstName,
          last_name: form.lastName,
          birth_date: form.birthDate,
          gender: form.gender,
          phone_primary: contactPayload.phonePrimary,
          phone_secondary: contactPayload.phoneSecondary,
          email: contactPayload.email,
          contacts: contactPayload.contacts,
          // Several citizenships; `nationality` keeps the first for older readers.
          nationality: form.citizenships[0] ?? form.nationality,
          citizenships: form.citizenships,
          residence_country: form.residenceCountry,
          // The same picker and normalisation as "New patient".
          languages: parseLanguages(form.languages),
          functional_labels: parseFunctionalLabels(form.functionalLabels),
          address_supplement: form.addressSupplement,
          address_street: form.addressStreet,
          address_city: form.addressCity,
          address_zip: form.addressZip,
          address_country: form.addressCountry,
          insurance_provider: form.insuranceProvider,
          insurance_number: form.insuranceNumber,
          insurance_type: form.insuranceType,
          emergency_contact_name: primaryTrustedContact?.name ?? "",
          emergency_contact_phone: primaryTrustedContact?.phone ?? "",
          emergency_contact_relation: primaryTrustedContact?.relation ?? "",
          passport_number: form.passportNumber,
          passport_expiry: form.passportExpiry,
          id_document_type: form.idDocumentType,
          id_issuing_authority: form.idIssuingAuthority,
          id_issuing_country: form.idIssuingCountry,
          id_issued_on: form.idIssuedOn,
          legal_status: serializePatientLegalStatus(form.legalStatus),
          clinical_warnings: form.clinicalWarnings,
          notes: form.notes,
        });
        const persistedTrustedContacts: PatientTrustedContactFormState[] = [];
        for (const contact of normalizedTrustedContacts) {
          const persisted = await upsertPatientRelation(
            patientId,
            {
              ...(contact.persistedId ? {} : { related_patient_id: contact.relatedPatientId }),
              related_name: contact.name,
              relation_type: contact.relation,
              is_emergency_contact: true,
              phone: contact.phone || null,
              email: contact.email,
              notes: contact.notes || null,
              ...patientTrustedContactIdentityPayload(contact),
            },
            contact.persistedId,
          );
          const persistedContact = {
            ...contact,
            id: persisted.id,
            persistedId: persisted.id,
          };
          persistedTrustedContacts.push(persistedContact);
          setTrustedContacts((current) => current.map((currentContact) => (
            currentContact.id === contact.id ? persistedContact : currentContact
          )));
          setInitialTrustedContactIds((current) => Array.from(new Set([
            ...current,
            persisted.id,
          ])));
        }
        const retainedIds = new Set(persistedTrustedContacts.flatMap((contact) => (
          contact.persistedId ? [contact.persistedId] : []
        )));
        for (const relationId of initialTrustedContactIds) {
          if (!retainedIds.has(relationId)) {
            await deletePatientRelation(patientId, relationId);
          }
        }
        window.dispatchEvent(new CustomEvent(PATIENT_RELATIONS_UPDATED_EVENT, {
          detail: { patientId },
        }));
        toast.success(dictionary.common_active);
        onOpenChange(false);
        onSaved();
      } catch (error) {
        const message = error instanceof Error ? error.message : dictionary.common_failed_update;
        setSaveError(message);
        onError(message);
      } finally {
        setBusy(false);
      }
    },
    [
      busy,
      dirty,
      trustedContactsLoading,
      dictionary,
      form,
      initialTrustedContactIds,
      lang,
      onError,
      onOpenChange,
      onSaved,
      patientId,
      trustedContacts,
    ]
  );

  return (
    <PatientSheetScaffold icon={UserRoundPen} presentation="dialog" requireChanges dirty={dirty}
      open={open}
      onOpenChange={onOpenChange}
      width="detail-wide"
      onSubmit={handleSubmit}
      noValidate
      title={dictionary.patient_profile_editor_edit_patient_profile}
      description={detail ? (
        <span className="flex flex-wrap items-center gap-x-2 gap-y-1">
          <span className="font-medium text-foreground">{detail.first_name} {detail.last_name}</span>
          <span className="font-mono text-xs">{detail.patient_id}</span>
        </span>
      ) : undefined}
      headerClassName="border-b border-border"
      footerError={saveError ? <div className="max-h-24 overflow-y-auto break-words">{saveError}</div> : undefined}
      footer={
        form ? (
          <>
            <Button
              type="button"
              variant="outline"
              className="h-9 rounded-lg"
              onClick={() => onOpenChange(false)}
            >
              {dictionary.patient_profile_editor_cancel}
            </Button>
            <Button
              type="submit"
              className="h-9 rounded-lg gap-1.5 px-3.5"
              disabled={busy || trustedContactsLoading || !dirty}
            >
              {busy ? <LoaderCircle className="size-4 animate-spin" /> : <Save className="size-4" />}
              {dictionary.patient_profile_editor_save_patient}
            </Button>
          </>
        ) : undefined
      }
    >
      {form ? (
        <fieldset disabled={busy} className="min-w-0">
        <PatientProfileEditorFormSections
          dictionary={dictionary}
          lang={lang}
          form={form}
          fieldErrors={fieldErrors}
          trustedContacts={trustedContacts}
          trustedContactsLoading={trustedContactsLoading}
          statusLabel={statusLabel}
          updateField={updateField}
          updateContacts={updateContacts}
          updateTrustedContacts={setTrustedContacts}
          updateLegalStatusField={updateLegalStatusField}
          complianceNote={detail ? complianceRevocationNote(detail.legal_status) : null}
          idDocumentType={detail?.id_document_type}
          identityScans={identityScans}
          onUploadIdentityScans={patientId ? handleUploadIdentityScans : undefined}
          uploadingIdentityScan={uploadingIdentityScan}
          identityScanUploadError={identityScanUploadError}
        />
        </fieldset>
      ) : null}
    </PatientSheetScaffold>
  );
}

export const MemoizedPatientProfileEditorSheet = memo(PatientProfileEditorSheet);
