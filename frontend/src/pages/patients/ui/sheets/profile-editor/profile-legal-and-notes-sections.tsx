import { NotebookPen, Scale, TriangleAlert } from "lucide-react";

import {
  Field as FormField,
  checkboxClass,
  inputClass as formInputClassName,
  textareaClass as formTextareaClassName,
} from "@/components/ui-shell";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { cn } from "@/lib/utils";

import {
  PATIENT_CONTRACT_STATUS_OPTIONS,
  complianceRevocationText,
  type ComplianceRevocationNote,
  type PatientLegalStatus,
} from "../../../model/legal-status";
import type { PatientEditFormState } from "../../../model/sheet-forms";
import { LegalStatusPill } from "../../shared/legal-status-pill";
import { PatientFormSection as FormSection } from "../../shared/patient-form-primitives";
import type { PatientProfileDictionary } from "./profile-editor-helpers";

export function PatientProfileLegalStatusSection({
  dictionary,
  lang,
  form,
  statusLabel,
  updateLegalStatusField,
  complianceNote,
}: {
  dictionary: PatientProfileDictionary;
  lang: string;
  form: PatientEditFormState;
  statusLabel: (status: string) => string;
  updateLegalStatusField: <K extends keyof PatientLegalStatus>(
    field: K,
    value: PatientLegalStatus[K],
  ) => void;
  complianceNote: ComplianceRevocationNote | null;
}) {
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

export function PatientProfileNotesSections({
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
    <>
      <FormSection icon={TriangleAlert} title={dictionary.patient_profile_editor_cave_warnings}>
        <textarea
          aria-label={dictionary.patient_profile_editor_cave_warnings}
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
          aria-label={dictionary.patient_profile_editor_notes}
          className={formTextareaClassName}
          value={form.notes}
          onChange={(event) => updateField("notes", event.target.value)}
        />
      </FormSection>
    </>
  );
}
