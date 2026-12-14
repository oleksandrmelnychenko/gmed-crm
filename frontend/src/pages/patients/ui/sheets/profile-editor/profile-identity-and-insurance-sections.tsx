import { useRef, type ChangeEvent } from "react";
import { FileText, IdCard, LoaderCircle, ShieldCheck, Upload } from "lucide-react";

import {
  Field as FormField,
  inputClass as formInputClassName,
} from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/utils";
import { RECOGNIZED_DOCUMENT_FIELDS } from "@/pages/leads/model/identity-recognition";
import { idDocumentTypeLabel } from "@/pages/leads/model/lead-gwg-statements";
import { ID_DOCUMENT_TYPES } from "@/pages/leads/model/lead-identity-document-data";
import {
  LeadIdentityRecognition,
  type RecognitionScan,
} from "@/pages/leads/ui/lead-identity-recognition";

import { identityDocumentLabels } from "../../../model/identity-document-labels";
import type { PatientEditFormState } from "../../../model/sheet-forms";
import {
  CountrySelect,
  PatientFormSection as FormSection,
} from "../../shared/patient-form-primitives";
import type { PatientProfileDictionary } from "./profile-editor-helpers";

const EMPTY_IDENTITY_SCANS: readonly RecognitionScan[] = [];

export function PatientProfileIdentitySection(props: {
  dictionary: PatientProfileDictionary;
  lang: string;
  idDocumentType?: string | null;
  identityScans?: readonly RecognitionScan[];
  onUploadIdentityScans?: (files: FileList) => void;
  uploadingIdentityScan?: boolean;
  identityScanUploadError?: string;
  form: PatientEditFormState;
  updateField: <K extends keyof PatientEditFormState>(
    field: K,
    value: PatientEditFormState[K],
  ) => void;
}) {
  const {
    dictionary,
    lang,
    idDocumentType,
    onUploadIdentityScans,
    form,
    updateField,
  } = props;
  const identityScans = props.identityScans ?? EMPTY_IDENTITY_SCANS;
  const uploadingIdentityScan = props.uploadingIdentityScan ?? false;
  const identityScanUploadError = props.identityScanUploadError ?? "";
  const identityUploadInputRef = useRef<HTMLInputElement | null>(null);
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const identityLabels = identityDocumentLabels(form.idDocumentType || idDocumentType, lang, {
    patient_profile_editor_passport: dictionary.patient_profile_editor_passport,
    patient_profile_editor_passport_number: dictionary.patient_profile_editor_passport_number,
  });

  return (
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
  );
}

export function PatientProfileInsuranceSection({
  dictionary,
  form,
  updateField,
}: {
  dictionary: PatientProfileDictionary;
  form: PatientEditFormState;
  updateField: <K extends keyof PatientEditFormState>(
    field: K,
    value: PatientEditFormState[K],
  ) => void;
}) {
  return (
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
        <FormField label={dictionary.patient_profile_editor_insurance_number}>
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
              onChange={(event) =>
                updateField(
                  "insuranceType",
                  event.target.value === "__unset__" ? "" : event.target.value ?? "",
                )
              }
              className={cn("w-full", formInputClassName)}
            >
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
  );
}
