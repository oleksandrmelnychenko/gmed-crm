import { apiFetch } from "@/lib/api";

export type PatientPortalAccessIssued = {
  user_id: string;
  email: string | null;
  created: boolean;
  reused?: boolean;
  password_changed?: boolean;
  one_time_password: string | null;
};

export function issuePatientPortalAccess(patientId: string) {
  return apiFetch<PatientPortalAccessIssued>(`/patients/${patientId}/portal-account`, {
    method: "POST",
    body: JSON.stringify({}),
  });
}
