import type { FormEvent } from "react";
import { ContactRound, ScanSearch, Stethoscope } from "lucide-react";

import { AdminDialogScaffold, AdminFormSection } from "@/components/admin-dialog-scaffold";
import { SheetFormFooter } from "@/components/admin-page-patterns";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Dialog } from "@/components/ui/dialog";
import { useOpenedFormDirty } from "@/hooks/use-opened-form-dirty";
import { useLang } from "@/lib/i18n";

import { formSelectClassName } from "../../appearance/providers-page-appearance";
import { doctorIdentityValue } from "../../model/list-model";
import type { ProviderPeopleRow } from "../../model/people-types";
import { providerPeopleDoctorOptionLabel } from "../../model/providers-page-helpers";
import type {
  DoctorFormState,
  InsuranceProviderItem,
  ProviderType,
  SpecializationItem,
} from "../../model/types";
import { Banner, Field } from "../shared/provider-basic-primitives";
import {
  ContactPersonFormFields,
  DoctorFormFields,
} from "../shared/provider-people-form-fields";

export function ProviderDoctorFormSheet({
  open,
  onOpenChange,
  form,
  providerType,
  specializations,
  insuranceProviders,
  existingDoctorOptions,
  existingDoctorOptionsBusy,
  existingDoctorOptionsError,
  busy,
  error,
  onSubmit,
  onSelectExistingDoctor,
  onChange,
  onContactsChange,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  form: DoctorFormState;
  providerType: ProviderType;
  specializations: SpecializationItem[];
  insuranceProviders: InsuranceProviderItem[];
  existingDoctorOptions: ProviderPeopleRow[];
  existingDoctorOptionsBusy: boolean;
  existingDoctorOptionsError: string;
  busy: boolean;
  error: string;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
  onSelectExistingDoctor: (identityId: string) => void;
  onChange: (field: keyof DoctorFormState, value: string) => void;
  onContactsChange: (contacts: DoctorFormState["contacts"]) => void;
}) {
  const dirty = useOpenedFormDirty(open, form);
  const { t } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;
  const isMedicalProvider = providerType === "medical";
  const createLabel = isMedicalProvider
    ? t.providers_doctor_new
    : t.providers_contact_person_new;
  const detailLabel = isMedicalProvider
    ? t.providers_doctor_detail
    : t.providers_contact_person_detail;
  const submitLabel = form.id ? t.common_save : createLabel;

  return (
    <Dialog dirty={dirty} requireChanges={Boolean(form.id)} open={open} onOpenChange={onOpenChange}>
      <AdminDialogScaffold
        icon={isMedicalProvider ? Stethoscope : ContactRound}
        onSubmit={onSubmit}
        title={form.id ? detailLabel : createLabel}
        footer={
          <SheetFormFooter
            cancelLabel={t.common_cancel}
            submitLabel={submitLabel}
            submittingLabel={submitLabel}
            submitting={busy}
            onCancel={() => onOpenChange(false)}
          />
        }
      >
        <div className="space-y-3">
          {error ? <Banner tone="error">{error}</Banner> : null}
          {isMedicalProvider && !form.id ? (
            <AdminFormSection icon={ScanSearch} title={l("providers_existing_doctor_section")}>
              <Field label={l("providers_existing_doctor_select")}>
                <NativeComboboxSelect
                  value={form.sharedIdentityId || ""}
                  onChange={(event) => {
                    const identityId = event.target.value;
                    if (identityId) onSelectExistingDoctor(identityId);
                  }}
                  className={formSelectClassName}
                  disabled={busy || existingDoctorOptionsBusy}
                >
                  <option value="">
                    {existingDoctorOptionsBusy
                      ? l("providers_existing_doctor_loading")
                      : l("providers_existing_doctor_placeholder")}
                  </option>
                  {existingDoctorOptions.map((doctor) => {
                    const identityId = doctorIdentityValue(doctor);
                    return (
                      <option key={identityId} value={identityId}>
                        {providerPeopleDoctorOptionLabel(doctor)}
                      </option>
                    );
                  })}
                </NativeComboboxSelect>
              </Field>
              {existingDoctorOptionsError ? (
                <p className="text-xs text-destructive">{existingDoctorOptionsError}</p>
              ) : existingDoctorOptionsBusy ? null : existingDoctorOptions.length === 0 ? (
                <p className="text-xs text-muted-foreground">
                  {l("providers_existing_doctor_empty")}
                </p>
              ) : null}
            </AdminFormSection>
          ) : null}
          {isMedicalProvider ? (
            <DoctorFormFields
              form={form}
              specializations={specializations}
              insuranceProviders={insuranceProviders}
              onChange={onChange}
              onContactsChange={onContactsChange}
            />
          ) : (
            <ContactPersonFormFields
              form={form}
              onChange={onChange}
              onContactsChange={onContactsChange}
            />
          )}
        </div>
      </AdminDialogScaffold>
    </Dialog>
  );
}

export default ProviderDoctorFormSheet;
