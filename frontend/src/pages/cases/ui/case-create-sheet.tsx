import { useState, type FormEvent } from "react";
import { BriefcaseMedical, ContactRound, History, Stethoscope } from "lucide-react";

import {
  AdminSheetScaffold,
  SheetFormFooter,
} from "@/components/admin-page-patterns";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import {
  inputClass as inputClassName,
  selectClass as selectClassName,
  textareaClass as textareaClassName,
} from "@/components/ui-shell";
import { useLang, useLanguageBound } from "@/lib/i18n";

import { createCase } from "../data/case-api";
import { runWithErrorHandling } from "../model/async-runner";
import {
  bannerText,
  caseDoctorOptionValue,
  caseDoctorPayloadId,
  caseDoctorSelectValue,
  caseText,
  doctorOptionLabel,
  doctorOptionSearchText,
  findCaseDoctorBySelection,
  patientLabel,
  toOptionalText,
} from "../model/case-page-helpers";
import type { DoctorOption, PatientOption } from "../model/types";
import { Banner, Field, Panel } from "./case-page-primitives";

type CaseCreateFormState = {
  patientId: string;
  hauptanfragegrund: string;
  aktuelleAnamnese: string;
  zuweiserDoctorId: string;
  zuweiser: string;
};

type CaseCreateSheetProps = {
  open: boolean;
  initialPatientId: string;
  patients: PatientOption[];
  doctors: DoctorOption[];
  onOpenChange: (open: boolean) => void;
  onCreated: (caseId: string) => void;
};

const CREATE_SHEET_LANGUAGE_HELPERS = {
  patientLabel,
};

function createInitialForm(initialPatientId: string): CaseCreateFormState {
  return {
    patientId: initialPatientId,
    hauptanfragegrund: "",
    aktuelleAnamnese: "",
    zuweiserDoctorId: "",
    zuweiser: "",
  };
}

export function CaseCreateSheet({
  open,
  initialPatientId,
  patients,
  doctors,
  onOpenChange,
  onCreated,
}: CaseCreateSheetProps) {
  const { t, lang } = useLang();
  const { patientLabel: formatPatientLabel } = useLanguageBound(
    CREATE_SHEET_LANGUAGE_HELPERS,
  );
  const [form, setForm] = useState<CaseCreateFormState>(() =>
    createInitialForm(initialPatientId),
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setBusy(true);
    setError("");

    await runWithErrorHandling(
      async () => {
        const created = await createCase({
          patient_id: form.patientId,
          hauptanfragegrund: toOptionalText(form.hauptanfragegrund),
          aktuelle_anamnese: toOptionalText(form.aktuelleAnamnese),
          zuweiser_doctor_id: caseDoctorPayloadId(
            form.zuweiserDoctorId,
            doctors,
          ),
          zuweiser: toOptionalText(form.zuweiser),
        });
        onOpenChange(false);
        onCreated(created.id);
      },
      (cause) => {
        setError(bannerText(cause, caseText("cases_failed_to_create_case")));
      },
      () => {
        setBusy(false);
      },
    );
  }

  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent
        side="right"
        className="w-full overflow-y-auto border-l border-border p-0 sm:max-w-[640px]"
      >
        <form
          onSubmit={(event) => void handleSubmit(event)}
          className="flex min-h-0 flex-1 flex-col"
        >
          <AdminSheetScaffold
            icon={BriefcaseMedical}
            title={t.cases_new}
            description={t.cases_subtitle}
            footer={
              <SheetFormFooter
                cancelLabel={t.common_cancel}
                submitLabel={t.cases_new}
                submittingLabel={t.patients_creating}
                submitting={busy}
                submitDisabled={!form.patientId}
                onCancel={() => onOpenChange(false)}
              />
            }
          >
            {error ? <Banner tone="error">{error}</Banner> : null}
            <Panel icon={ContactRound} title={t.patients_profile}>
              <Field label={t.cases_patient} required>
                <NativeComboboxSelect
                  value={form.patientId || "__none__"}
                  onChange={(event) => {
                    const patientId =
                      event.target.value && event.target.value !== "__none__"
                        ? event.target.value
                        : "";
                    setForm((current) => ({ ...current, patientId }));
                  }}
                  className={selectClassName}
                >
                  <option value="__none__">{t.cases_patient}</option>
                  {patients.map((patient) => (
                    <option key={patient.id} value={patient.id}>
                      {formatPatientLabel(patient)}
                    </option>
                  ))}
                </NativeComboboxSelect>
              </Field>
            </Panel>

            <Panel icon={History} title={t.cases_core_anamnesis}>
              <Field label={t.cases_reason}>
                <Input
                  value={form.hauptanfragegrund}
                  onChange={(event) =>
                    setForm((current) => ({
                      ...current,
                      hauptanfragegrund: event.target.value,
                    }))
                  }
                  required
                  className={inputClassName}
                />
              </Field>

              <Field label={t.cases_anamnesis} required>
                <textarea
                  value={form.aktuelleAnamnese}
                  onChange={(event) =>
                    setForm((current) => ({
                      ...current,
                      aktuelleAnamnese: event.target.value,
                    }))
                  }
                  required
                  className={textareaClassName}
                  rows={4}
                />
              </Field>
            </Panel>

            <Panel icon={Stethoscope} title={t.common_doctor}>
              <Field label={t.cases_referrer}>
                <NativeComboboxSelect
                  value={caseDoctorSelectValue(
                    form.zuweiserDoctorId,
                    null,
                    doctors,
                  )}
                  onChange={(event) => {
                    const selectedDoctor = findCaseDoctorBySelection(
                      event.target.value,
                      doctors,
                    );
                    setForm((current) => ({
                      ...current,
                      zuweiserDoctorId: selectedDoctor
                        ? caseDoctorOptionValue(selectedDoctor)
                        : "",
                      zuweiser: selectedDoctor
                        ? doctorOptionLabel(selectedDoctor, lang)
                        : current.zuweiser,
                    }));
                  }}
                  className={selectClassName}
                >
                  <option value="__none__">{t.common_not_set}</option>
                  {doctors.map((doctor) => {
                    const value = caseDoctorOptionValue(doctor);
                    const label = doctorOptionLabel(doctor, lang);
                    return (
                      <option
                        key={value}
                        value={value}
                        data-search-text={doctorOptionSearchText(doctor, lang)}
                      >
                        {label}
                      </option>
                    );
                  })}
                </NativeComboboxSelect>
              </Field>

              <Field label={t.cases_clinical_referrer_label}>
                <Input
                  value={form.zuweiser}
                  onChange={(event) =>
                    setForm((current) => ({
                      ...current,
                      zuweiser: event.target.value,
                    }))
                  }
                  className={inputClassName}
                />
              </Field>
            </Panel>
          </AdminSheetScaffold>
        </form>
      </SheetContent>
    </Sheet>
  );
}

export default CaseCreateSheet;
