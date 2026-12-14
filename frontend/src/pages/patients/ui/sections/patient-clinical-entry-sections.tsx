import { ClipboardList, TriangleAlert } from "lucide-react";

import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { Input } from "@/components/ui/input";
import type { ClinicalWarning, ClinicalWarningKind } from "@/pages/patients/data/patient-clinical";

import {
  ClinicalListSection,
  Field,
  blankToNull,
  clinicalEntryInputClass,
  type Bilingual,
} from "./clinical-entry/clinical-entry-shared";
import { PatientAllergySection } from "./clinical-entry/patient-allergy-section";

export { PatientAllergySection } from "./clinical-entry/patient-allergy-section";
export {
  PatientMedicationSection,
  PatientMedicationTable,
} from "./clinical-entry/patient-medication-section";

function blankWarning(kind: ClinicalWarningKind): ClinicalWarning {
  return {
    kind,
    allergy_category: null,
    label: "",
    reaction: null,
    severity: null,
    note: null,
  };
}

export function PatientClinicalWarningSection({
  kind,
  items,
  canManage,
  lang,
  onSave,
  patientId,
}: {
  kind: ClinicalWarningKind;
  items: ClinicalWarning[];
  canManage: boolean;
  lang: string;
  onSave: (next: ClinicalWarning[]) => Promise<unknown>;
  patientId?: string;
}) {
  if (kind === "allergie") {
    return (
      <PatientAllergySection
        items={items}
        canManage={canManage}
        lang={lang}
        onSave={onSave}
        variant="compact"
        patientId={patientId}
      />
    );
  }

  const tx: Bilingual = (ru, de) => (lang === "de" ? de : ru);
  return (
    <ClinicalListSection<ClinicalWarning>
      icon={TriangleAlert}
      title="CAVE"
      items={items}
      blank={() => blankWarning("cave")}
      isValid={(warning) => warning.label.trim() !== ""}
      canManage={canManage}
      tone="danger"
      tx={tx}
      onSave={onSave}
      rowView={(warning) => (
        <div className="min-w-0 space-y-1">
          <div className="flex min-w-0 flex-wrap items-center gap-1.5">
            <span className="min-w-0 max-w-full break-words text-sm font-medium text-rose-950">
              {warning.label}
            </span>
          </div>
          {warning.note ? (
            <p className="min-w-0 max-w-full break-words text-[11px] text-rose-800">
              {warning.note}
            </p>
          ) : null}
        </div>
      )}
      form={(draft, set) => (
        <div className="min-w-0 space-y-3 rounded-xl border border-border/50 bg-card p-3.5">
          <AdminSectionTitle icon={ClipboardList}>{tx("Общие сведения", "Allgemeine Angaben")}</AdminSectionTitle>
          <Field required label="CAVE">
            <Input
              required
              value={draft.label}
              onChange={(event) => set({ label: event.target.value })}
              className={clinicalEntryInputClass}
              placeholder={tx("Антикоагуляция", "Antikoagulation")}
            />
          </Field>
          <Field label={tx("Примечание", "Notiz")}>
            <Input
              value={draft.note ?? ""}
              onChange={(event) => set({ note: blankToNull(event.target.value) })}
              className={clinicalEntryInputClass}
            />
          </Field>
        </div>
      )}
    />
  );
}
