import { apiFetch } from "@/lib/api";

export function fetchPatientPayerSummary(
  patientId: string,
  { forceFresh = true, signal }: { forceFresh?: boolean; signal?: AbortSignal } = {},
) {
  return apiFetch<unknown>(
    `/patients/${patientId}/payer-summary`,
    signal ? { forceFresh, signal } : { forceFresh },
  );
}
