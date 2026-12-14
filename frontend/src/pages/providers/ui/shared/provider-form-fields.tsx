import {
  BadgeCheck,
  Building2,
  FileSignature,
  Mail,
  MapPin,
  Phone,
  Trash2,
} from "lucide-react";

import { EmailDomainWarning } from "@/components/email-domain-warning";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { countryNameForDisplay } from "@/components/ui/country-select";
import { Input } from "@/components/ui/input";
import {
  Section,
  checkboxClass,
  inputClass as shellInputClassName,
} from "@/components/ui-shell";
import { useLang } from "@/lib/i18n";
import { numberValidityProps } from "@/lib/number-validity";
import { CountrySelect } from "@/pages/patients/ui/shared/patient-form-primitives";

import {
  contactAddButtonClassName,
  formSelectClassName,
  textareaClassName,
} from "../../appearance/providers-page-appearance";
import {
  makeContactFormId,
  taxonomyAttributeValue,
  updateTaxonomyAttributeValue,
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
  InsuranceProviderItem,
  ProviderContactFormState,
  ProviderFormState,
  ProviderSummary,
  ProviderTaxonomyNode,
  SpecializationItem,
} from "../../model/types";
import { ProviderTaxonomyCascadeSelect } from "../provider-taxonomy-cascade-select";
import { Field, FieldGroup } from "./provider-basic-primitives";
import { WeeklyAvailabilityEditor } from "./provider-editor-controls";
import { InsuranceProviderMultiSelect, SpecializationMultiSelect } from "./provider-filter-selects";

export function ProviderFormFields(props: {
  form: ProviderFormState;
  specializations: SpecializationItem[];
  insuranceProviders: InsuranceProviderItem[];
  taxonomyNodes: ProviderTaxonomyNode[];
  parentProviderOptions: ProviderSummary[];
  currentProviderId?: string;
  onChange: (field: keyof ProviderFormState, value: string) => void;
  onContactsChange?: (contacts: ProviderFormState["contacts"]) => void;
  forceNonMedical: boolean;
  disabled?: boolean;
  onManageSpecializations?: () => void;
  grouped?: boolean;
}) {
  const {
    form,
    specializations,
    insuranceProviders,
    taxonomyNodes,
    parentProviderOptions,
    currentProviderId,
    onChange,
    onContactsChange,
    forceNonMedical,
    onManageSpecializations,
  } = props;
  const disabled = props.disabled ?? false;
  const grouped = props.grouped ?? false;
  const { t } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;
  const parentOptions = parentProviderOptions.filter(
    (provider) => provider.id !== currentProviderId,
  );
  const providerType = forceNonMedical ? "non_medical" : form.providerType;
  const isMedicalProvider = providerType === "medical";
  const canManageSpecializations = Boolean(onManageSpecializations) && !disabled && isMedicalProvider;

  const updateProviderContact = (
    contactId: string,
    patch: Partial<ProviderContactFormState>,
  ) => {
    if (!onContactsChange) return;
    onContactsChange(normalizePrimaryContacts(applyContactPatch(form.contacts, contactId, patch)));
  };
  const addProviderContact = (preferredKind?: ProviderContactFormState["contactKind"]) => {
    if (!onContactsChange) return;
    const hasPhone = form.contacts.some((contact) => contact.contactKind === "phone");
    const contactKind = preferredKind ?? (hasPhone ? "email" : "phone");
    onContactsChange(
      normalizePrimaryContacts([
        ...form.contacts,
        {
          id: makeContactFormId("provider-contact"),
          contactKind,
          contactType: "work",
          label: "",
          department: "",
          value: "",
          isPrimary: !form.contacts.some((contact) => contact.contactKind === contactKind),
          notes: "",
        },
      ]),
    );
  };
  const removeProviderContact = (contactId: string) => {
    if (!onContactsChange) return;
    onContactsChange(
      normalizePrimaryContacts(form.contacts.filter((contact) => contact.id !== contactId)),
    );
  };

  const profileFields = (
    <ProviderProfileFields
      canManageSpecializations={canManageSpecializations}
      disabled={disabled}
      forceNonMedical={forceNonMedical}
      form={form}
      isMedicalProvider={isMedicalProvider}
      parentOptions={parentOptions}
      providerType={providerType}
      specializations={specializations}
      insuranceProviders={insuranceProviders}
      taxonomyNodes={taxonomyNodes}
      onChange={onChange}
      onManageSpecializations={onManageSpecializations}
    />
  );
  const addressFields = (
    <ProviderAddressFields form={form} disabled={disabled} onChange={onChange} />
  );
  const contactFields = (
    <ProviderContactFields
      contacts={form.contacts}
      disabled={disabled}
      onAdd={addProviderContact}
      onRemove={removeProviderContact}
      onUpdate={updateProviderContact}
    />
  );
  const contractFields = (
    <ProviderContractFields form={form} disabled={disabled} onChange={onChange} />
  );

  if (grouped) {
    return (
      <div className="space-y-3">
        <Section icon={Building2} title={l("providers_provider_profile")}>
          {profileFields}
        </Section>
        <Section icon={MapPin} title={l("patients_address")}>
          {addressFields}
        </Section>
        <Section icon={Phone} title={l("patients_contact")}>
          {contactFields}
        </Section>
        <Section icon={FileSignature} title={l("providers_contract_and_notes")}>
          {contractFields}
        </Section>
      </div>
    );
  }

  return (
    <div className="space-y-4">
      {profileFields}
      {addressFields}
      {contactFields}
      {contractFields}
    </div>
  );
}

function ProviderProfileFields({
  canManageSpecializations,
  disabled,
  forceNonMedical,
  form,
  isMedicalProvider,
  parentOptions,
  providerType,
  specializations,
  insuranceProviders,
  taxonomyNodes,
  onChange,
  onManageSpecializations,
}: {
  canManageSpecializations: boolean;
  disabled: boolean;
  forceNonMedical: boolean;
  form: ProviderFormState;
  isMedicalProvider: boolean;
  parentOptions: ProviderSummary[];
  providerType: ProviderFormState["providerType"];
  specializations: SpecializationItem[];
  insuranceProviders: InsuranceProviderItem[];
  taxonomyNodes: ProviderTaxonomyNode[];
  onChange: (field: keyof ProviderFormState, value: string) => void;
  onManageSpecializations?: () => void;
}) {
  const { taxonomyAttributeLabel } = useProvidersPageLanguageHelpers();
  const { t, lang } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;
  const selectedTaxonomyNode = taxonomyNodes.find((node) => node.id === form.taxonomyNodeId);
  const formAttributeKeys = taxonomyAttributeKeys(selectedTaxonomyNode);
  const namePlaceholder = forceNonMedical
    ? lang === "de"
      ? "Servicepartner"
      : "Сервисный партнёр"
    : t.providers_name_placeholder;

  return (
    <>
      <div className="grid gap-3 md:grid-cols-2">
        <Field label={l("patients_display_name")} required>
          <Input
            value={form.name}
            onChange={(event) => onChange("name", event.target.value)}
            className={shellInputClassName}
            placeholder={namePlaceholder}
            required
            disabled={disabled}
          />
        </Field>

        <Field label={l("providers_legal_name")}>
          <Input
            value={form.legalName}
            onChange={(event) => onChange("legalName", event.target.value)}
            className={shellInputClassName}
            placeholder={l("providers_legal_entity_contract_name")}
            disabled={disabled}
          />
        </Field>
      </div>

      <div className="grid gap-3 md:grid-cols-2">
        <Field label={t.providers_type}>
          <NativeComboboxSelect
            value={providerType}
            onChange={(event) => {
              const nextProviderType = event.target.value === "non_medical" ? "non_medical" : "medical";
              onChange("providerType", nextProviderType);
              onChange("taxonomyNodeId", "");
              onChange("taxonomyAttributes", "{}");
              if (nextProviderType !== "medical") {
                onChange("specializations", "");
                onChange("fachbereich", "");
                onChange("insuranceProviders", "");
              }
            }}
            disabled={disabled || forceNonMedical}
            className={formSelectClassName}
          >
            <option value="medical">{t.providers_type_medical}</option>
            <option value="non_medical">{t.providers_type_non_medical}</option>
          </NativeComboboxSelect>
        </Field>

        <Field label={t.providers_category}>
          <ProviderTaxonomyCascadeSelect
            value={form.taxonomyNodeId}
            nodes={taxonomyNodes}
            providerType={providerType}
            mode="leaf"
            disabled={disabled}
            placeholder={t.providers_choose_category}
            containerClassName="w-full"
            selectClassName={formSelectClassName}
            onChange={(nextValue) => {
              onChange("taxonomyNodeId", nextValue);
              onChange("taxonomyAttributes", "{}");
            }}
          />
        </Field>
      </div>

      <div className="grid gap-3 md:grid-cols-2">
        <Field label={lang === "ru" ? "Внутренний рейтинг" : "Interne Bewertung"}>
          <Input
            type="number"
            {...numberValidityProps(lang)}
            min="0"
            max="5"
            step="0.5"
            value={form.internalRating}
            onChange={(event) => onChange("internalRating", event.target.value)}
            className={shellInputClassName}
            disabled={disabled}
          />
        </Field>
        <Field label={lang === "ru" ? "Заметка к рейтингу" : "Bewertungsnotiz"}>
          <Input
            value={form.internalRatingNote}
            onChange={(event) => onChange("internalRatingNote", event.target.value)}
            className={shellInputClassName}
            disabled={disabled}
          />
        </Field>
      </div>

      {formAttributeKeys.length > 0 ? (
        <div className="grid gap-3 md:grid-cols-3">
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
                disabled={disabled}
              />
            </Field>
          ))}
        </div>
      ) : null}

      <div className="grid gap-3 md:grid-cols-2">
        <Field label={l("providers_tax_id")}>
          <Input
            value={form.taxId}
            onChange={(event) => onChange("taxId", event.target.value)}
            className={shellInputClassName}
            placeholder={l("providers_vat_tax_id")}
            disabled={disabled}
          />
        </Field>

        <Field label={t.providers_website}>
          <Input
            value={form.website}
            onChange={(event) => onChange("website", event.target.value)}
            className={shellInputClassName}
            placeholder={l("providers_https")}
            disabled={disabled}
          />
        </Field>
      </div>

      <FieldGroup label={l("providers_opening_hours")}>
        <WeeklyAvailabilityEditor
          value={form.openingHours}
          onChange={(nextValue) => onChange("openingHours", nextValue)}
          disabled={disabled}
        />
      </FieldGroup>

      <div className="grid gap-3 md:grid-cols-2">
        <Field label={l("providers_organization_level")}>
          <NativeComboboxSelect
            value={form.organizationLevel}
            onChange={(event) => onChange("organizationLevel", event.target.value)}
            disabled={disabled}
            className={formSelectClassName}
          >
            <option value="organization">{l("providers_level_organization")}</option>
            <option value="clinic">{l("providers_level_clinic")}</option>
            <option value="department">{l("providers_level_department")}</option>
            <option value="unit">{l("providers_level_unit")}</option>
          </NativeComboboxSelect>
        </Field>
        <Field label={l("providers_parent_provider")}>
          <NativeComboboxSelect
            value={form.parentProviderId}
            onChange={(event) => onChange("parentProviderId", event.target.value)}
            className={formSelectClassName}
            disabled={disabled}
          >
            <option value="">{l("providers_no_parent")}</option>
            {parentOptions.map((provider) => (
              <option key={provider.id} value={provider.id}>
                {[
                  provider.name,
                  provider.address_city,
                  countryNameForDisplay(provider.address_country, lang),
                ]
                  .filter(Boolean)
                  .join(" - ")}
              </option>
            ))}
          </NativeComboboxSelect>
        </Field>
      </div>

      {isMedicalProvider ? (
        <div className="grid gap-3 md:grid-cols-2">
          <Field label={t.providers_fachbereich}>
            <SpecializationMultiSelect
              value={form.specializations}
              items={specializations}
              disabled={disabled}
              onChange={(nextValue) => {
                onChange("specializations", nextValue);
                onChange("fachbereich", firstSpecializationValue(nextValue));
              }}
            />
          </Field>
          {canManageSpecializations ? (
            <div className="flex justify-start pt-[20px]">
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="h-9 justify-center rounded-lg bg-muted/20"
                onClick={onManageSpecializations}
              >
                <BadgeCheck className="size-3.5" />
                {l("providers_specializations_manage")}
              </Button>
            </div>
          ) : null}
          <Field label={t.patients_insurance_type}>
            <InsuranceProviderMultiSelect
              value={form.insuranceProviders}
              items={insuranceProviders}
              disabled={disabled}
              useInsuranceTypes
              onChange={(nextValue) => onChange("insuranceProviders", nextValue)}
            />
          </Field>
        </div>
      ) : null}
    </>
  );
}

function ProviderAddressFields({
  form,
  disabled,
  onChange,
}: {
  form: ProviderFormState;
  disabled: boolean;
  onChange: (field: keyof ProviderFormState, value: string) => void;
}) {
  const { t } = useLang();

  return (
    <>
      <Field label={t.providers_address_supplement}>
        <Input
          value={form.addressSupplement}
          onChange={(event) => onChange("addressSupplement", event.target.value)}
          placeholder={t.providers_address_supplement_placeholder}
          className={shellInputClassName}
          disabled={disabled}
        />
      </Field>

      <Field label={t.providers_street}>
        <Input
          value={form.addressStreet}
          onChange={(event) => onChange("addressStreet", event.target.value)}
          className={shellInputClassName}
          disabled={disabled}
        />
      </Field>

      <div className="grid gap-3 md:grid-cols-3">
        <Field label={t.providers_city}>
          <Input
            value={form.addressCity}
            onChange={(event) => onChange("addressCity", event.target.value)}
            className={shellInputClassName}
            disabled={disabled}
          />
        </Field>
        <Field label={t.providers_zip}>
          <Input
            value={form.addressZip}
            onChange={(event) => onChange("addressZip", event.target.value)}
            className={shellInputClassName}
            disabled={disabled}
          />
        </Field>
        <Field label={t.providers_country}>
          <CountrySelect
            value={form.addressCountry}
            onChange={(value) => onChange("addressCountry", value)}
            placeholder={t.common_select_placeholder}
            disabled={disabled}
          />
        </Field>
      </div>
    </>
  );
}

function ProviderContactFields({
  contacts,
  disabled,
  onAdd,
  onRemove,
  onUpdate,
}: {
  contacts: ProviderFormState["contacts"];
  disabled: boolean;
  onAdd: (contactKind?: ProviderContactFormState["contactKind"]) => void;
  onRemove: (contactId: string) => void;
  onUpdate: (contactId: string, patch: Partial<ProviderContactFormState>) => void;
}) {
  const { t, lang } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;
  const contactTypeLabel = (value: ProviderContactFormState["contactType"]) => {
    if (value === "department") return l("providers_contact_type_department");
    if (value === "other") return l("providers_contact_type_other");
    return l("providers_contact_type_work");
  };
  const contactValueLabel = (contactKind: ProviderContactFormState["contactKind"]) =>
    contactKind === "email" ? t.field_email : t.field_phone;

  return (
    <div className="space-y-3">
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
                    disabled={disabled}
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
                  disabled={disabled}
                >
                  <Trash2 className="size-3.5" />
                </Button>
              </div>
            </div>

            <div className="mt-3 grid gap-3 md:grid-cols-2 xl:grid-cols-[150px_150px_minmax(220px,1fr)_minmax(180px,0.8fr)]">
              <Field label={l("providers_contact_kind")}>
                <NativeComboboxSelect
                  value={contact.contactKind}
                  onChange={(event) =>
                    onUpdate(contact.id, {
                      contactKind: event.target.value === "email" ? "email" : "phone",
                    })
                  }
                  className={formSelectClassName}
                  disabled={disabled}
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
                        event.target.value === "department" || event.target.value === "other"
                          ? event.target.value
                          : "work",
                    })
                  }
                  className={formSelectClassName}
                  disabled={disabled}
                >
                  <option value="work">{l("providers_contact_type_work")}</option>
                  <option value="department">{l("providers_contact_type_department")}</option>
                  <option value="other">{l("providers_contact_type_other")}</option>
                </NativeComboboxSelect>
              </Field>
              <Field label={contactValueLabel(contact.contactKind)}>
                <Input
                  type={contact.contactKind === "email" ? "email" : "tel"}
                  value={contact.value}
                  onChange={(event) => onUpdate(contact.id, { value: event.target.value })}
                  className={shellInputClassName}
                  disabled={disabled}
                />
                <EmailDomainWarning email={contact.value} enabled={contact.contactKind === "email"} />
              </Field>
              <Field label={l("providers_contact_label")}>
                <Input
                  value={contact.label}
                  onChange={(event) => onUpdate(contact.id, { label: event.target.value })}
                  className={shellInputClassName}
                  disabled={disabled}
                />
              </Field>
              {contact.contactType === "department" ? (
                <div className="md:col-span-2 xl:col-span-1">
                  <Field label={l("providers_staff_department")}>
                    <Input
                      value={contact.department}
                      onChange={(event) => onUpdate(contact.id, { department: event.target.value })}
                      className={shellInputClassName}
                      disabled={disabled}
                    />
                  </Field>
                </div>
              ) : null}
            </div>
          </div>
        ))}
        {!disabled ? (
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
        ) : null}
      </div>
    </div>
  );
}

function ProviderContractFields({
  form,
  disabled,
  onChange,
}: {
  form: ProviderFormState;
  disabled: boolean;
  onChange: (field: keyof ProviderFormState, value: string) => void;
}) {
  const { t } = useLang();

  return (
    <>
      <Field label={t.providers_notes}>
        <textarea
          value={form.notes}
          onChange={(event) => onChange("notes", event.target.value)}
          className={textareaClassName}
          rows={4}
          placeholder={t.providers_notes}
          disabled={disabled}
        />
      </Field>
    </>
  );
}
