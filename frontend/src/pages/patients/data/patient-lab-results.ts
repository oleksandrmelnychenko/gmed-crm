import { apiFetch } from "@/lib/api";
import type { PatientLabResult } from "@/pages/patients/model/detail-resource-types";

export type PatientLabResultCorrectionPayload = {
  measured_at: string;
  panel: string | null;
  laboratory_name: string | null;
  analyte_name: string;
  result_text: string;
  numeric_result: number | null;
  comparator: "<" | "<=" | "=" | ">=" | ">" | null;
  unit: string | null;
  reference_text: string | null;
  reference_low: number | null;
  reference_high: number | null;
  interpretation_note: string | null;
  abnormal_flag: PatientLabResult["abnormal_flag"];
  correction_note: string;
};

export async function updatePatientLabResult(
  patientId: string,
  labResultId: string,
  payload: PatientLabResultCorrectionPayload,
): Promise<PatientLabResult> {
  const response = await apiFetch<{ ok: true; item: PatientLabResult }>(
    `/patients/${patientId}/lab-results/${labResultId}`,
    {
      method: "PATCH",
      body: JSON.stringify(payload),
    },
  );
  return response.item;
}

export async function deletePatientLabResult(
  patientId: string,
  labResultId: string,
  deletionNote: string,
): Promise<void> {
  await apiFetch<{ ok: true; id: string }>(
    `/patients/${patientId}/lab-results/${labResultId}`,
    {
      method: "DELETE",
      body: JSON.stringify({ deletion_note: deletionNote }),
    },
  );
}

/** Gives every value of the named lab tests the target name; returns how many were renamed. */
export async function mergePatientLabResults(
  patientId: string,
  analyteNames: readonly string[],
  targetName: string,
): Promise<number> {
  const response = await apiFetch<{ ok: true; renamed: number; target_name: string }>(
    `/patients/${patientId}/lab-results/merge`,
    {
      method: "POST",
      body: JSON.stringify({ analyte_names: analyteNames, target_name: targetName }),
    },
  );
  return response.renamed;
}
