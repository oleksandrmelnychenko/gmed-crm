import { useState } from "react";

import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import type { GermanEquivalent } from "@/lib/api/clinical";
import { MedicationEquivalentsPanel } from "@/pages/case-workspace/medication-equivalents-panel";
import {
  fetchPatientMedicationEquivalents,
  type ClinicalMedication,
} from "@/pages/patients/data/patient-clinical";

import { runWithFinally } from "../../../model/async-task";
import { Field } from "./clinical-primitives";
import { inputClass, type Bilingual } from "./helpers";

export function PatientMedicationEquivalentsBlock({
  patientId,
  medications,
  tx,
}: {
  patientId: string;
  medications: ClinicalMedication[];
  tx: Bilingual;
}) {
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [includeCandidates, setIncludeCandidates] = useState(false);
  const [candidates, setCandidates] = useState<GermanEquivalent[]>([]);
  const [searchCompleted, setSearchCompleted] = useState(false);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");

  const persisted = medications.filter((m): m is ClinicalMedication & { id: string } =>
    Boolean(m.id),
  );
  const selected = persisted.find((m) => m.id === selectedId) ?? persisted[0] ?? null;
  if (persisted.length === 0) return null;

  const resetResults = () => {
    setCandidates([]);
    setSearchCompleted(false);
    setError("");
  };

  const findEquivalents = async (include = includeCandidates) => {
    if (!selected) return;
    setLoading(true);
    setError("");
    await runWithFinally(
      async () => {
        try {
          const payload = await fetchPatientMedicationEquivalents(patientId, selected.id, include);
          setCandidates(payload.candidates);
          setSearchCompleted(true);
        } catch (findError) {
          setCandidates([]);
          setSearchCompleted(false);
          setError(
            findError instanceof Error
              ? findError.message
              : tx("Не удалось загрузить эквиваленты.", "Äquivalente konnten nicht geladen werden."),
          );
        }
      },
      () => {
        setLoading(false);
      },
    );
  };

  return (
    <section className="space-y-3">
      <div className="grid gap-2">
        <Field label={tx("Медикамент для проверки эквивалентов", "Medikament für Äquivalent-Prüfung")}>
          <NativeComboboxSelect
            value={selected?.id ?? ""}
            aria-label={tx("Медикамент для проверки эквивалентов", "Medikament für Äquivalent-Prüfung")}
            className={inputClass}
            onChange={(e) => {
              setSelectedId(e.target.value || null);
              resetResults();
            }}
          >
            {persisted.map((m) => (
              <option key={m.id} value={m.id}>
                {m.handelsname || m.wirkstoff || "—"}
              </option>
            ))}
          </NativeComboboxSelect>
        </Field>
      </div>

      <MedicationEquivalentsPanel
        medicationName={selected?.handelsname || selected?.wirkstoff || "—"}
        medicationSubstance={selected?.wirkstoff}
        candidates={candidates}
        includeCandidates={includeCandidates}
        searchCompleted={searchCompleted}
        loading={loading}
        error={error}
        verifyingEquivalentId={null}
        onFind={() => void findEquivalents()}
        onToggleCandidates={(include) => {
          setIncludeCandidates(include);
          if (searchCompleted) void findEquivalents(include);
        }}
      />
    </section>
  );
}
