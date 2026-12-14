import {
  CalendarRange,
  ClipboardList,
  Contact,
  FileBadge,
  IdCard,
  Mail,
  MessageSquareText,
  NotebookText,
  Phone,
  Tags,
  Trash2,
  WalletCards,
} from "lucide-react";

import { AdminFormSection } from "@/components/admin-dialog-scaffold";
import { EmailDomainWarning } from "@/components/email-domain-warning";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { LanguageMultiSelect } from "@/components/ui/language-multi-select";
import { MoneyInput } from "@/components/ui/money-input";
import { checkboxClass, inputClass as shellInputClassName } from "@/components/ui-shell";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { CountrySelect } from "@/pages/patients/ui/shared/patient-form-primitives";

import {
  contactAddButtonClassName,
  formSelectClassName,
  textareaClassName,
} from "../../appearance/providers-page-appearance";
import {
  composeDoctorDisplayName,
  composeStaffDisplayName,
  makeContactFormId,
  taxonomyAttributeValue,
  updateTaxonomyAttributeValue,
  useProviderListLabels,
} from "../../model/list-model";
import {
  applyContactPatch,
  contactAddLabel,
  firstSpecializationValue,
  normalizePrimaryContacts,
  taxonomyAttributeKeys,
  useProvidersPageLanguageHelpers,
} from "../../model/providers-page-helpers";
import type {
  DoctorFormState,
  InsuranceProviderItem,
  PersonContactFormState,
  ProviderStaffRoleItem,
  ProviderTaxonomyNode,
  ProviderType,
  ServiceFormState,
  SpecializationItem,
  StaffFormState,
} from "../../model/types";
import { ProviderTaxonomyCascadeSelect } from "../provider-taxonomy-cascade-select";
import { Field, FieldGroup } from "./provider-basic-primitives";
import { DoctorTitleMultiSelect, WeeklyAvailabilityEditor } from "./provider-editor-controls";
import { InsuranceProviderMultiSelect, SpecializationMultiSelect } from "./provider-filter-selects";

export function DoctorFormFields({
  form,
  specializations,
  insuranceProviders,
  onChange,
  onContactsChange,
}: {
  form: DoctorFormState;
  specializations: SpecializationItem[];
  insuranceProviders: InsuranceProviderItem[];
  onChange: (field: keyof DoctorFormState, value: string) => void;
  onContactsChange: (contacts: DoctorFormState["contacts"]) => void;
}) {
  const updateContact = (
    contactId: string,
    patch: Partial<DoctorFormState["contacts"][number]>,
  ) => {
    onContactsChange(normalizePrimaryContacts(applyContactPatch(form.contacts, contactId, patch)));
  };
  const addContact = (preferredKind?: PersonContactFormState["contactKind"]) => {
    const hasPhone = form.contacts.some((contact) => contact.contactKind === "phone");
    const contactKind = preferredKind ?? (hasPhone ? "email" : "phone");
    onContactsChange(
      normalizePrimaryContacts([
        ...form.contacts,
        {
          id: makeContactFormId("contact"),
          contactKind,
          contactType: "work",
          value: "",
          isPrimary: !form.contacts.some((contact) => contact.contactKind === contactKind),
          notes: "",
        },
      ]),
    );
  };
  const removeContact = (contactId: string) => {
    onContactsChange(
      normalizePrimaryContacts(form.contacts.filter((contact) => contact.id !== contactId)),
    );
  };

  return (
    <div className="space-y-3">
      <DoctorProfileFields
        form={form}
        specializations={specializations}
        insuranceProviders={insuranceProviders}
        onChange={onChange}
      />
      <DoctorContactFields
        contacts={form.contacts}
        onAdd={addContact}
        onRemove={removeContact}
        onUpdate={updateContact}
      />
      <DoctorLicenseFields form={form} onChange={onChange} />
      <DoctorNotesFields notes={form.notes} onChange={(value) => onChange("notes", value)} />
    </div>
  );
}

export function ContactPersonFormFields({
  form,
  onChange,
  onContactsChange,
}: {
  form: DoctorFormState;
  onChange: (field: keyof DoctorFormState, value: string) => void;
  onContactsChange: (contacts: DoctorFormState["contacts"]) => void;
}) {
  const updateContact = (
    contactId: string,
    patch: Partial<DoctorFormState["contacts"][number]>,
  ) => {
    onContactsChange(normalizePrimaryContacts(applyContactPatch(form.contacts, contactId, patch)));
  };
  const addContact = (preferredKind?: PersonContactFormState["contactKind"]) => {
    const hasPhone = form.contacts.some((contact) => contact.contactKind === "phone");
    const contactKind = preferredKind ?? (hasPhone ? "email" : "phone");
    onContactsChange(
      normalizePrimaryContacts([
        ...form.contacts,
        {
          id: makeContactFormId("contact"),
          contactKind,
          contactType: "work",
          value: "",
          isPrimary: !form.contacts.some((contact) => contact.contactKind === contactKind),
          notes: "",
        },
      ]),
    );
  };
  const removeContact = (contactId: string) => {
    onContactsChange(
      normalizePrimaryContacts(form.contacts.filter((contact) => contact.id !== contactId)),
    );
  };

  return (
    <div className="space-y-3">
      <ContactPersonProfileFields form={form} onChange={onChange} />
      <DoctorContactFields
        contacts={form.contacts}
        onAdd={addContact}
        onRemove={removeContact}
        onUpdate={updateContact}
      />
      <DoctorNotesFields notes={form.notes} onChange={(value) => onChange("notes", value)} />
    </div>
  );
}

function ContactPersonProfileFields({
  form,
  onChange,
}: {
  form: DoctorFormState;
  onChange: (field: keyof DoctorFormState, value: string) => void;
}) {
  const { t } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;

  return (
    <AdminFormSection icon={Contact} title={t.providers_contact_profile}>
      <div className="grid gap-3 md:grid-cols-2">
        <Field label={t.patients_first_name}>
          <Input
            value={form.firstName}
            onChange={(event) => onChange("firstName", event.target.value)}
            className={shellInputClassName}
          />
        </Field>
        <Field label={t.patients_last_name}>
          <Input
            value={form.lastName}
            onChange={(event) => onChange("lastName", event.target.value)}
            className={shellInputClassName}
          />
        </Field>
        <Field label={l("patients_display_name")}>
          <Input
            value={composeDoctorDisplayName(form.firstName, form.lastName, form.gender) || form.name}
            readOnly
            tabIndex={-1}
            aria-readonly
            className={cn(shellInputClassName, "bg-muted/40 text-muted-foreground")}
            placeholder={l("patients_display_name")}
          />
        </Field>
        <Field label={t.providers_contact_position}>
          <Input
            value={form.subrole}
            onChange={(event) => onChange("subrole", event.target.value)}
            className={shellInputClassName}
          />
        </Field>
        <Field label={t.patients_gender}>
          <NativeComboboxSelect
            value={form.gender}
            onChange={(event) =>
              onChange(
                "gender",
                event.target.value === "male" || event.target.value === "female"
                  ? event.target.value
                  : "unknown",
              )
            }
            className={formSelectClassName}
          >
            <option value="unknown">{t.common_unknown}</option>
            <option value="male">{t.gender_male}</option>
            <option value="female">{t.gender_female}</option>
          </NativeComboboxSelect>
        </Field>
        <Field label={l("providers_languages")}>
          <LanguageMultiSelect
            value={form.languages}
            onChange={(nextValue) => onChange("languages", nextValue)}
            className={formSelectClassName}
            placeholder={l("patients_languages_select_placeholder")}
          />
        </Field>
        <div className="md:col-span-2">
          <FieldGroup label={l("providers_opening_hours")}>
            <WeeklyAvailabilityEditor
              value={form.openingHours}
              onChange={(nextValue) => onChange("openingHours", nextValue)}
            />
          </FieldGroup>
        </div>
      </div>
    </AdminFormSection>
  );
}

function DoctorProfileFields({
  form,
  specializations,
  insuranceProviders,
  onChange,
}: {
  form: DoctorFormState;
  specializations: SpecializationItem[];
  insuranceProviders: InsuranceProviderItem[];
  onChange: (field: keyof DoctorFormState, value: string) => void;
}) {
  const { t } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;
  const doctorRoleOptions: Array<{ value: Exclude<DoctorFormState["roleCode"], "">; label: string }> = [
    { value: "clinical_director", label: l("providers_doctor_role_clinical_director") },
    { value: "chefarzt", label: l("providers_doctor_role_chefarzt") },
    { value: "oberarzt", label: l("providers_doctor_role_oberarzt") },
    { value: "facharzt", label: l("providers_doctor_role_facharzt") },
    { value: "assistenzarzt", label: l("providers_doctor_role_assistenzarzt") },
    { value: "other", label: l("providers_doctor_role_other") },
  ];

  return (
    <AdminFormSection icon={IdCard} title={l("providers_doctor_profile")}>
      <div className="grid gap-3 md:grid-cols-2">
        <Field label={t.patients_first_name}>
          <Input
            value={form.firstName}
            onChange={(event) => onChange("firstName", event.target.value)}
            className={shellInputClassName}
          />
        </Field>
        <Field label={t.patients_last_name}>
          <Input
            value={form.lastName}
            onChange={(event) => onChange("lastName", event.target.value)}
            className={shellInputClassName}
          />
        </Field>
        <Field label={l("patients_display_name")}>
          <Input
            value={composeDoctorDisplayName(form.firstName, form.lastName, form.gender) || form.name}
            readOnly
            tabIndex={-1}
            aria-readonly
            className={cn(shellInputClassName, "bg-muted/40 text-muted-foreground")}
            placeholder={l("patients_display_name")}
          />
        </Field>
        <Field label={t.providers_doctor_title}>
          <DoctorTitleMultiSelect
            value={form.title}
            onChange={(nextValue) => onChange("title", nextValue)}
          />
        </Field>
        <Field label={l("providers_doctor_role")}>
          <NativeComboboxSelect
            value={form.roleCode}
            onChange={(event) => onChange("roleCode", event.target.value)}
            className={formSelectClassName}
          >
            <option value="">{t.common_not_set}</option>
            {doctorRoleOptions.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </NativeComboboxSelect>
        </Field>
        {form.roleCode === "other" ? (
          <Field label={l("providers_doctor_role_custom")}>
            <Input
              value={form.roleLabel}
              onChange={(event) => onChange("roleLabel", event.target.value)}
              className={shellInputClassName}
            />
          </Field>
        ) : null}
        <Field label={l("providers_doctor_subrole")}>
          <Input
            value={form.subrole}
            onChange={(event) => onChange("subrole", event.target.value)}
            className={shellInputClassName}
            placeholder={l("providers_doctor_subrole_placeholder")}
          />
        </Field>
        <Field label={t.patients_gender}>
          <NativeComboboxSelect
            value={form.gender}
            onChange={(event) =>
              onChange(
                "gender",
                event.target.value === "male" || event.target.value === "female"
                  ? event.target.value
                  : "unknown",
              )
            }
            className={formSelectClassName}
          >
            <option value="unknown">{t.common_unknown}</option>
            <option value="male">{t.gender_male}</option>
            <option value="female">{t.gender_female}</option>
          </NativeComboboxSelect>
        </Field>
        <Field label={l("providers_doctor_specializations")}>
          <SpecializationMultiSelect
            value={form.specializations}
            items={specializations}
            onChange={(nextValue) => {
              onChange("specializations", nextValue);
              onChange("fachbereich", firstSpecializationValue(nextValue));
            }}
          />
        </Field>
        <Field label={l("providers_doctor_schwerpunkt")}>
          <Input
            value={form.schwerpunkt}
            onChange={(event) => onChange("schwerpunkt", event.target.value)}
            className={shellInputClassName}
            placeholder={l("providers_doctor_schwerpunkt_placeholder")}
          />
        </Field>
        <Field label={t.providers_address_supplement}>
          <Input
            value={form.addressSupplement}
            onChange={(event) => onChange("addressSupplement", event.target.value)}
            className={shellInputClassName}
            placeholder={t.providers_address_supplement_placeholder}
          />
        </Field>
        <Field label={t.patients_insurance_type}>
          <InsuranceProviderMultiSelect
            value={form.insuranceProviders}
            items={insuranceProviders}
            useInsuranceTypes
            onChange={(nextValue) => onChange("insuranceProviders", nextValue)}
          />
        </Field>
        <Field label={l("providers_doctor_website")}>
          <Input
            type="url"
            inputMode="url"
            value={form.website}
            onChange={(event) => onChange("website", event.target.value)}
            className={shellInputClassName}
            placeholder={l("providers_doctor_website_placeholder")}
          />
        </Field>
        <Field label={l("providers_languages")}>
          <LanguageMultiSelect
            value={form.languages}
            onChange={(nextValue) => onChange("languages", nextValue)}
            className={formSelectClassName}
            placeholder={l("patients_languages_select_placeholder")}
          />
        </Field>
        <div className="md:col-span-2">
          <FieldGroup label={l("providers_opening_hours")}>
            <WeeklyAvailabilityEditor
              value={form.openingHours}
              onChange={(nextValue) => onChange("openingHours", nextValue)}
            />
          </FieldGroup>
        </div>
      </div>
    </AdminFormSection>
  );
}

function PersonContactFields({
  contacts,
  onAdd,
  onRemove,
  onUpdate,
}: {
  contacts: PersonContactFormState[];
  onAdd: (contactKind?: PersonContactFormState["contactKind"]) => void;
  onRemove: (contactId: string) => void;
  onUpdate: (contactId: string, patch: Partial<PersonContactFormState>) => void;
}) {
  const { t, lang } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;
  const contactTypeLabel = (value: PersonContactFormState["contactType"]) => {
    if (value === "private") return l("providers_contact_type_private");
    if (value === "other") return l("providers_contact_type_other");
    return l("providers_contact_type_work");
  };
  const contactValueLabel = (contactKind: PersonContactFormState["contactKind"]) =>
    contactKind === "email" ? t.field_email : t.field_phone;

  return (
    <AdminFormSection icon={Phone} title={l("providers_contacts")}>
      <div className="space-y-3">
        {contacts.map((contact) => (
          <div
            key={contact.id}
            className="rounded-xl border border-border/70 bg-card/50 p-3"
          >
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex min-w-0 items-center gap-2">
                <span className="flex size-5 shrink-0 items-center justify-center text-foreground">
                  {contact.contactKind === "email" ? (
                    <Mail className="size-4" />
                  ) : (
                    <Phone className="size-4" />
                  )}
                </span>
                <div className="min-w-0">
                  <p className="truncate text-[13px] font-semibold tracking-tight text-foreground">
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
                      onUpdate(contact.id, { isPrimary: event.target.checked })
                    }
                    className={checkboxClass}
                  />
                  {l("providers_contact_primary")}
                </label>
                <Button
                  type="button"
                  variant="outline"
                  size="icon-sm"
                  title={t.common_remove}
                  aria-label={t.common_remove}
                  onClick={() => onRemove(contact.id)}
                >
                  <Trash2 className="size-3.5" />
                </Button>
              </div>
            </div>

            <div className="mt-3 grid gap-3 md:grid-cols-2 xl:grid-cols-[150px_150px_minmax(220px,1fr)]">
              <Field label={l("providers_contact_kind")}>
                <NativeComboboxSelect
                  value={contact.contactKind}
                  onChange={(event) =>
                    onUpdate(contact.id, {
                      contactKind: event.target.value === "email" ? "email" : "phone",
                    })
                  }
                  className={formSelectClassName}
                >
                  <option value="phone">{t.field_phone}</option>
                  <option value="email">{t.field_email}</option>
                </NativeComboboxSelect>
              </Field>
              <Field label={l("providers_contact_type")}>
                <NativeComboboxSelect
                  value={contact.contactType}
                  onChange={(event) =>
                    onUpdate(contact.id, {
                      contactType:
                        event.target.value === "private" || event.target.value === "other"
                          ? event.target.value
                          : "work",
                    })
                  }
                  className={formSelectClassName}
                >
                  <option value="work">{l("providers_contact_type_work")}</option>
                  <option value="private">{l("providers_contact_type_private")}</option>
                  <option value="other">{l("providers_contact_type_other")}</option>
                </NativeComboboxSelect>
              </Field>
              <Field label={contactValueLabel(contact.contactKind)}>
                <Input
                  type={contact.contactKind === "email" ? "email" : "tel"}
                  value={contact.value}
                  onChange={(event) => onUpdate(contact.id, { value: event.target.value })}
                  className={shellInputClassName}
                />
                <EmailDomainWarning email={contact.value} enabled={contact.contactKind === "email"} />
              </Field>
            </div>
          </div>
        ))}
        <div className="flex flex-wrap gap-2">
          <Button
            type="button"
            variant="outline"
            size="sm"
            className={contactAddButtonClassName}
            onClick={() => onAdd("phone")}
          >
            <Phone className="size-3.5" />
            {contactAddLabel("phone", t, lang)}
          </Button>
          <Button
            type="button"
            variant="outline"
            size="sm"
            className={contactAddButtonClassName}
            onClick={() => onAdd("email")}
          >
            <Mail className="size-3.5" />
            {contactAddLabel("email", t, lang)}
          </Button>
        </div>
      </div>
    </AdminFormSection>
  );
}

function DoctorContactFields({
  contacts,
  onAdd,
  onRemove,
  onUpdate,
}: {
  contacts: DoctorFormState["contacts"];
  onAdd: (contactKind?: PersonContactFormState["contactKind"]) => void;
  onRemove: (contactId: string) => void;
  onUpdate: (contactId: string, patch: Partial<DoctorFormState["contacts"][number]>) => void;
}) {
  return (
    <PersonContactFields
      contacts={contacts}
      onAdd={onAdd}
      onRemove={onRemove}
      onUpdate={onUpdate}
    />
  );
}

function DoctorLicenseFields({
  form,
  onChange,
}: {
  form: DoctorFormState;
  onChange: (field: keyof DoctorFormState, value: string) => void;
}) {
  const { t } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;

  return (
    <AdminFormSection icon={FileBadge} title={l("providers_license")}>
      <div className="grid gap-3 md:grid-cols-3">
        <Field label={l("providers_license_number")}>
          <Input
            value={form.licenseNumber}
            onChange={(event) => onChange("licenseNumber", event.target.value)}
            className={shellInputClassName}
          />
        </Field>
        <Field label={l("providers_licensing_country")}>
          <CountrySelect
            value={form.licensingCountry}
            onChange={(value) => onChange("licensingCountry", value)}
            placeholder={t.common_select_placeholder}
          />
        </Field>
        <Field label={l("providers_license_valid_until")}>
          <Input
            type="date"
            value={form.licensingValidUntil}
            onChange={(event) => onChange("licensingValidUntil", event.target.value)}
            className={shellInputClassName}
          />
        </Field>
      </div>
    </AdminFormSection>
  );
}

function DoctorNotesFields({
  notes,
  onChange,
}: {
  notes: string;
  onChange: (value: string) => void;
}) {
  const { t } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;

  return (
    <AdminFormSection icon={NotebookText} title={l("appointments_notes")}>
      <Field label={t.providers_notes}>
        <textarea
          value={notes}
          onChange={(event) => onChange(event.target.value)}
          className={textareaClassName}
          rows={3}
        />
      </Field>
    </AdminFormSection>
  );
}

export function StaffFormFields({
  form,
  staffRoles,
  onChange,
  onContactsChange,
}: {
  form: StaffFormState;
  staffRoles: ProviderStaffRoleItem[];
  onChange: (field: keyof StaffFormState, value: string) => void;
  onContactsChange: (contacts: StaffFormState["contacts"]) => void;
}) {
  const { staffRoleLabel } = useProvidersPageLanguageHelpers();
  const { humanizeCode } = useProviderListLabels();
  const { t, lang } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;
  const selectableRoles = staffRoles.filter((role) => role.is_active || role.code === form.role);
  const hasCustomRole =
    Boolean(form.role) && !selectableRoles.some((role) => role.code === form.role);
  const updateContact = (
    contactId: string,
    patch: Partial<StaffFormState["contacts"][number]>,
  ) => {
    onContactsChange(normalizePrimaryContacts(applyContactPatch(form.contacts, contactId, patch)));
  };
  const addContact = (preferredKind?: PersonContactFormState["contactKind"]) => {
    const hasPhone = form.contacts.some((contact) => contact.contactKind === "phone");
    const contactKind = preferredKind ?? (hasPhone ? "email" : "phone");
    onContactsChange(
      normalizePrimaryContacts([
        ...form.contacts,
        {
          id: makeContactFormId("contact"),
          contactKind,
          contactType: "work",
          value: "",
          isPrimary: !form.contacts.some((contact) => contact.contactKind === contactKind),
          notes: "",
        },
      ]),
    );
  };
  const removeContact = (contactId: string) => {
    onContactsChange(
      normalizePrimaryContacts(form.contacts.filter((contact) => contact.id !== contactId)),
    );
  };

  return (
    <div className="space-y-3">
      <AdminFormSection icon={ClipboardList} title={l("providers_staff_profile")}>
        <div className="grid gap-3 md:grid-cols-2">
          <Field label={t.patients_first_name}>
            <Input
              value={form.firstName}
              onChange={(event) => onChange("firstName", event.target.value)}
              className={shellInputClassName}
            />
          </Field>
          <Field label={t.patients_last_name}>
            <Input
              value={form.lastName}
              onChange={(event) => onChange("lastName", event.target.value)}
              className={shellInputClassName}
            />
          </Field>
          <Field label={l("patients_display_name")}>
            <Input
              value={composeStaffDisplayName(form.firstName, form.lastName, form.gender) || form.displayName}
              readOnly
              tabIndex={-1}
              aria-readonly
              className={cn(shellInputClassName, "bg-muted/40 text-muted-foreground")}
              placeholder={l("patients_display_name")}
            />
          </Field>
          <Field label={l("providers_staff_role")} required>
            <NativeComboboxSelect
              value={form.role}
              onChange={(event) => onChange("role", event.target.value)}
              className={formSelectClassName}
              required
            >
              {selectableRoles.map((role) => (
                <option key={role.id} value={role.code}>
                  {staffRoleLabel(role.code, staffRoles, lang)}
                </option>
              ))}
              {hasCustomRole ? (
                <option value={form.role}>{humanizeCode(form.role)}</option>
              ) : null}
            </NativeComboboxSelect>
          </Field>
          <Field label={l("providers_staff_department")}>
            <Input
              value={form.department}
              onChange={(event) => onChange("department", event.target.value)}
              className={shellInputClassName}
            />
          </Field>
          <Field label={t.patients_gender}>
            <NativeComboboxSelect
              value={form.gender}
              onChange={(event) =>
                onChange(
                  "gender",
                  event.target.value === "male" || event.target.value === "female"
                    ? event.target.value
                    : "unknown",
                )
              }
              className={formSelectClassName}
            >
              <option value="unknown">{t.common_unknown}</option>
              <option value="male">{t.gender_male}</option>
              <option value="female">{t.gender_female}</option>
            </NativeComboboxSelect>
          </Field>
          <Field label={l("providers_staff_status")}>
            <NativeComboboxSelect
              value={form.status}
              onChange={(event) => onChange("status", event.target.value)}
              className={formSelectClassName}
            >
              <option value="active">{t.common_active}</option>
              <option value="inactive">{t.common_inactive}</option>
              <option value="external">{l("providers_staff_external")}</option>
              <option value="unknown">{l("providers_staff_unknown")}</option>
            </NativeComboboxSelect>
          </Field>
          <div className="md:col-span-2">
            <FieldGroup label={l("providers_opening_hours")}>
              <WeeklyAvailabilityEditor
                value={form.openingHours}
                onChange={(nextValue) => onChange("openingHours", nextValue)}
              />
            </FieldGroup>
          </div>
        </div>
      </AdminFormSection>

      <PersonContactFields
        contacts={form.contacts}
        onAdd={addContact}
        onRemove={removeContact}
        onUpdate={updateContact}
      />

      <AdminFormSection icon={MessageSquareText} title={l("appointments_notes")}>
        <Field label={t.providers_notes}>
          <textarea
            value={form.notes}
            onChange={(event) => onChange("notes", event.target.value)}
            className={textareaClassName}
            rows={3}
          />
        </Field>
      </AdminFormSection>
    </div>
  );
}

export function ServiceFormFields({
  form,
  providerType,
  taxonomyNodes,
  onChange,
}: {
  form: ServiceFormState;
  providerType: ProviderType;
  taxonomyNodes: ProviderTaxonomyNode[];
  onChange: (field: keyof ServiceFormState, value: string) => void;
}) {
  const { taxonomyAttributeLabel } = useProvidersPageLanguageHelpers();
  const { t, lang } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;
  const priceType = form.priceType || "fixed";
  const selectedTaxonomyNode = taxonomyNodes.find((node) => node.id === form.taxonomyNodeId);
  const formAttributeKeys = taxonomyAttributeKeys(selectedTaxonomyNode);
  return (
    <div className="space-y-3">
      <AdminFormSection icon={Tags} title={l("providers_service")}>
        <div className="grid gap-3 md:grid-cols-2">
          <Field label={t.providers_service_name} required>
            <Input
              value={form.serviceName}
              onChange={(event) => onChange("serviceName", event.target.value)}
              className={shellInputClassName}
              required
            />
          </Field>
          <Field label={t.services_category}>
            <ProviderTaxonomyCascadeSelect
              value={form.taxonomyNodeId}
              nodes={taxonomyNodes}
              providerType={providerType}
              mode="leaf"
              placeholder={t.documents_choose_category}
              containerClassName="grid gap-2 sm:grid-cols-2"
              selectClassName={formSelectClassName}
              onChange={(nextValue) => {
                onChange("taxonomyNodeId", nextValue);
                onChange("taxonomyAttributes", "{}");
              }}
            />
          </Field>
          <Field label={t.providers_service_desc}>
            <textarea
              value={form.description}
              onChange={(event) => onChange("description", event.target.value)}
              className={textareaClassName}
              rows={3}
            />
          </Field>
        </div>
        {formAttributeKeys.length > 0 ? (
          <div className="mt-4 grid gap-3 md:grid-cols-2">
            {formAttributeKeys.map((key) => (
              <Field key={key} label={taxonomyAttributeLabel(key, lang)}>
                <Input
                  value={taxonomyAttributeValue(form.taxonomyAttributes, key)}
                  onChange={(event) =>
                    onChange(
                      "taxonomyAttributes",
                      updateTaxonomyAttributeValue(
                        form.taxonomyAttributes,
                        key,
                        event.target.value,
                      ),
                    )
                  }
                  className={shellInputClassName}
                />
              </Field>
            ))}
          </div>
        ) : null}
      </AdminFormSection>

      <AdminFormSection icon={WalletCards} title={l("providers_cost")}>
        <div className="grid gap-3 md:grid-cols-2">
          <Field label={l("providers_price_type")}>
            <NativeComboboxSelect
              value={priceType}
              onChange={(event) => onChange("priceType", event.target.value)}
              className={formSelectClassName}
            >
              <option value="fixed">{l("providers_price_fixed")}</option>
              <option value="range">{l("providers_price_range")}</option>
              <option value="on_request">{l("providers_price_on_request")}</option>
            </NativeComboboxSelect>
          </Field>
          {priceType === "fixed" ? (
            <Field label={t.providers_service_price} required>
              <MoneyInput
                allowZero
                value={form.price}
                onChange={(event) => {
                  onChange("price", event.target.value);
                  onChange("priceFrom", event.target.value);
                  onChange("priceTo", event.target.value);
                }}
                className={shellInputClassName}
                required
              />
            </Field>
          ) : null}
          {priceType === "range" ? (
            <>
              <Field label={l("providers_price_from")} required>
                <MoneyInput
                  allowZero
                  value={form.priceFrom}
                  onChange={(event) => onChange("priceFrom", event.target.value)}
                  className={shellInputClassName}
                  required
                />
              </Field>
              <Field label={l("providers_price_to")} required>
                <MoneyInput
                  allowZero
                  value={form.priceTo}
                  onChange={(event) => onChange("priceTo", event.target.value)}
                  className={shellInputClassName}
                  required
                />
              </Field>
            </>
          ) : null}
          {priceType === "on_request" ? (
            <Field label={l("providers_price_note")}>
              <Input
                value={form.priceNote}
                onChange={(event) => onChange("priceNote", event.target.value)}
                className={shellInputClassName}
                placeholder={l("providers_price_on_request")}
              />
            </Field>
          ) : null}
          <Field label={t.providers_service_currency}>
            <Input
              value={form.currency}
              onChange={(event) => onChange("currency", event.target.value.toUpperCase())}
              className={shellInputClassName}
            />
          </Field>
          {priceType !== "on_request" ? (
            <Field label={l("providers_price_note")}>
              <Input
                value={form.priceNote}
                onChange={(event) => onChange("priceNote", event.target.value)}
                className={shellInputClassName}
              />
            </Field>
          ) : null}
        </div>
      </AdminFormSection>

      <AdminFormSection icon={CalendarRange} title={l("providers_validity")}>
        <div className="grid gap-3 md:grid-cols-2">
          <Field label={t.providers_service_valid_from}>
            <Input
              type="date"
              value={form.validFrom}
              onChange={(event) => onChange("validFrom", event.target.value)}
              className={shellInputClassName}
            />
          </Field>
          <Field label={t.providers_service_valid_to}>
            <Input
              type="date"
              value={form.validTo}
              onChange={(event) => onChange("validTo", event.target.value)}
              className={shellInputClassName}
            />
          </Field>
        </div>
      </AdminFormSection>
    </div>
  );
}
