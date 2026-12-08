import { ApiRequestError } from "@/lib/api";

/**
 * A patient on file with the same name and birth date as the one being
 * created (QA T6-03): the server names its number and name, and its id only
 * when the caller may open it.
 */
export type PossibleDuplicatePatient = { patientId: string; name: string; id?: string };

/** The patients the server named when it refused a create as a possible duplicate. */
export function possibleDuplicatePatients(error: unknown): PossibleDuplicatePatient[] | null {
  if (!(error instanceof ApiRequestError) || error.status !== 409) return null;
  if (error.body?.error !== "patient_possible_duplicate") return null;
  const listed = Array.isArray(error.body.duplicates) ? error.body.duplicates : [];
  return listed.flatMap((entry: unknown) => {
    if (!entry || typeof entry !== "object") return [];
    const record = entry as Record<string, unknown>;
    const patientId = typeof record.patient_id === "string" ? record.patient_id : "";
    const name = typeof record.name === "string" ? record.name : "";
    if (!patientId && !name) return [];
    const id = typeof record.id === "string" ? record.id : undefined;
    return [{ patientId, name, ...(id ? { id } : {}) }];
  });
}

/** "P-0001 Mia Muster, P-0002 Mia Muster" for the warning. */
export function possibleDuplicatesLabel(patients: PossibleDuplicatePatient[]): string {
  return patients
    .map((patient) => [patient.patientId, patient.name].filter(Boolean).join(" "))
    .join(", ");
}
