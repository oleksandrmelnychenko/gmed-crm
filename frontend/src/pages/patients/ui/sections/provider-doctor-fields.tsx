import type { ReactNode } from "react";

import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { doctorNameWithTitle } from "@/lib/doctor-name";
import type { AllDoctorOption, ClinicalAttribution } from "@/pages/patients/data/patient-clinical";
import type { ProviderSummary } from "@/pages/providers/model/types";

import { doctorsForProviderBranch } from "./provider-doctor-selection";

const inputClass =
  "h-9 w-full rounded-lg border border-border bg-field px-3 text-sm text-foreground focus:outline-none focus:ring-2 focus:ring-ring/40";

function Field({ label, children }: { label: ReactNode; children: ReactNode }) {
  return (
    <label className="block">
      <span className="mb-1 block text-[11px] font-medium text-muted-foreground">{label}</span>
      {children}
    </label>
  );
}

/** Provider + doctor attribution selector, reused by every section's form. */
export function ProviderDoctorFields({
  value,
  providers,
  allDoctors,
  onChange,
  tx,
}: {
  value: ClinicalAttribution;
  providers: ProviderSummary[];
  allDoctors: AllDoctorOption[];
  onChange: (next: ClinicalAttribution) => void;
  tx: (ru: string, de: string) => string;
}) {
  const doctors = doctorsForProviderBranch(providers, allDoctors, value.provider_id);

  return (
    <div className="grid gap-2 md:grid-cols-2">
      <Field label={tx("Провайдер", "Anbieter")}>
        <NativeComboboxSelect
          value={value.provider_id ?? ""}
          aria-label={tx("Провайдер", "Anbieter")}
          className={inputClass}
          onChange={(event) => {
            const id = event.target.value || null;
            const name = providers.find((p) => p.id === id)?.name ?? null;
            onChange({
              provider_id: id,
              provider_name: name,
              doctor_id: null,
              doctor_name: null,
              doctor_title: null,
              doctor_fachbereich: null,
            });
          }}
        >
          <option value="">{tx("Провайдер", "Anbieter")}</option>
          {providers.map((provider) => (
            <option key={provider.id} value={provider.id}>
              {provider.name}
            </option>
          ))}
        </NativeComboboxSelect>
      </Field>
      <Field label={tx("Врач", "Arzt")}>
        <NativeComboboxSelect
          value={value.doctor_id ?? ""}
          disabled={!value.provider_id}
          aria-label={tx("Врач", "Arzt")}
          className={inputClass}
          onChange={(event) => {
            const id = event.target.value || null;
            const doctor = doctors.find((d) => d.id === id);
            // The chosen provider stays as chosen; the list is only filtered to its branch.
            onChange({
              ...value,
              doctor_id: id,
              doctor_name: doctor?.name ?? null,
              doctor_title: doctor?.title ?? null,
              doctor_fachbereich: doctor?.fachbereich ?? null,
            });
          }}
        >
          <option value="">{tx("Врач", "Arzt")}</option>
          {doctors.map((doctor) => (
            <option key={doctor.id} value={doctor.id}>
              {[
                doctorNameWithTitle(doctor.title, doctor.name),
                doctor.selected_provider_name,
              ].filter(Boolean).join(" · ")}
            </option>
          ))}
        </NativeComboboxSelect>
      </Field>
    </div>
  );
}
