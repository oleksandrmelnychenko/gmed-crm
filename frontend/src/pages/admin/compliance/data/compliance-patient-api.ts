import { apiFetch } from "@/lib/api";

import type { LoadedPatientSummary, PatientOption } from "../model/compliance-model";

interface PatientLookupRow {
  id: string;
  patient_id: string;
  first_name: string | null;
  last_name: string | null;
}

interface PatientSummaryRow {
  patient_id?: string | null;
  first_name?: string | null;
  last_name?: string | null;
}

export async function fetchCompliancePatientOptions(path: string): Promise<PatientOption[]> {
  const rows = await apiFetch<PatientLookupRow[]>(path);
  return (rows ?? []).map((row) => ({
    id: row.id,
    label: `${row.patient_id} · ${[row.first_name, row.last_name].filter(Boolean).join(" ")}`,
  }));
}

export async function fetchCompliancePatientSummary(
  patientId: string,
): Promise<LoadedPatientSummary> {
  const row = await apiFetch<PatientSummaryRow>(`/patients/${patientId}`);
  return {
    id: patientId,
    patient_pid: row?.patient_id,
    patient_name: [row?.first_name, row?.last_name].filter(Boolean).join(" "),
  };
}
