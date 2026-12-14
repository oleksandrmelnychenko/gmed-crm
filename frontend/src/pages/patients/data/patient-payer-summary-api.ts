import { apiFetch } from "@/lib/api";

export function fetchPatientPayerSummary(
  patientId: string,
  { forceFresh = true }: { forceFresh?: boolean } = {},
) {
  return apiFetch<unknown>(`/patients/${patientId}/payer-summary`, { forceFresh });
}
