import { apiFetch } from "@/lib/api";
import { uploadDocument } from "@/pages/documents/data/document-api";

export type VaccinationDoseType = "primary_1" | "primary_2" | "primary_3" | "booster";
export type VaccinationSource = "vaccination_card" | "medical_certificate" | "patient_statement";
export type VaccinationStatus = "vaccinated" | "incomplete" | "not_vaccinated" | "unknown";

export type PatientVaccination = {
  id: string;
  disease: string;
  disease_other: string | null;
  vaccine_name: string | null;
  vaccinated_on: string;
  dose_type: VaccinationDoseType;
  lot_number: string | null;
  administered_by: string | null;
  administered_doctor?: string | null;
  provider_id?: string | null;
  provider_name?: string | null;
  doctor_id?: string | null;
  doctor_name?: string | null;
  doctor_title?: string | null;
  administered_country: string | null;
  source: VaccinationSource | null;
  proof_document_id: string | null;
  proof_document_name: string | null;
  next_booster_due: string | null;
  note: string | null;
  created_at: string;
  updated_at: string;
};

export type VaccinationOverviewRow = {
  disease: string;
  disease_other: string | null;
  status: VaccinationStatus;
  dose_count: number;
  primary_done: number;
  required_doses: number;
  seasonal: boolean;
  last_vaccinated_on: string | null;
  next_booster_due: string | null;
};

export type PatientVaccinations = {
  items: PatientVaccination[];
  overview: VaccinationOverviewRow[];
  updated_at: string | null;
};

export type VaccinationInput = {
  disease: string;
  disease_other: string | null;
  vaccine_name: string | null;
  vaccinated_on: string;
  dose_type: VaccinationDoseType | "";
  lot_number: string | null;
  /** «Из нашей базы»: provider and doctor from the directory; otherwise free texts. */
  from_directory: boolean;
  provider_id: string | null;
  provider_name: string | null;
  doctor_id: string | null;
  doctor_name: string | null;
  doctor_title: string | null;
  doctor_fachbereich: string | null;
  administered_by: string | null;
  administered_doctor: string | null;
  administered_country: string | null;
  source: VaccinationSource | null;
  proof_document_id: string | null;
  next_booster_due: string | null;
  note: string | null;
};

/** The body the server takes: the directory ids or the free texts, never both. */
export function vaccinationPayload(input: VaccinationInput) {
  const intern = input.from_directory;
  return {
    disease: input.disease,
    disease_other: input.disease_other,
    vaccine_name: input.vaccine_name,
    vaccinated_on: input.vaccinated_on,
    dose_type: input.dose_type,
    lot_number: input.lot_number,
    provider_id: intern ? input.provider_id : null,
    doctor_id: intern ? input.doctor_id : null,
    administered_by: intern ? null : input.administered_by,
    administered_doctor: intern ? null : input.administered_doctor,
    administered_country: input.administered_country,
    source: input.source,
    proof_document_id: input.proof_document_id,
    next_booster_due: input.next_booster_due,
    note: input.note,
  };
}

function base(patientId: string) {
  return `/patients/${encodeURIComponent(patientId)}/vaccinations`;
}

function post<T>(path: string, payload: unknown) {
  return apiFetch<T>(path, { method: "POST", body: JSON.stringify(payload) });
}

/** Tolerates a partial answer (mocked or older server): missing lists are empty. */
export function normalizePatientVaccinations(value: unknown): PatientVaccinations {
  const record = value && typeof value === "object" ? (value as Partial<PatientVaccinations>) : {};
  return {
    items: Array.isArray(record.items) ? record.items : [],
    overview: Array.isArray(record.overview) ? record.overview : [],
    updated_at: typeof record.updated_at === "string" ? record.updated_at : null,
  };
}

export async function fetchPatientVaccinations(patientId: string) {
  return normalizePatientVaccinations(await apiFetch<unknown>(base(patientId), { forceFresh: true }));
}

export function createPatientVaccination(patientId: string, input: VaccinationInput) {
  return post<{ ok: boolean; id: string }>(base(patientId), vaccinationPayload(input));
}

export function updatePatientVaccination(patientId: string, id: string, input: VaccinationInput) {
  return post<{ ok: boolean; id: string }>(`${base(patientId)}/${encodeURIComponent(id)}/update`, vaccinationPayload(input));
}

export function deletePatientVaccination(patientId: string, id: string) {
  return post<{ ok: boolean }>(`${base(patientId)}/${encodeURIComponent(id)}/delete`, {});
}

/** Stores a proof (photo of the Impfpass, certificate) as an internal medical document of the patient. */
export function uploadVaccinationProof(patientId: string, file: File) {
  const form = new FormData();
  form.set("patient_id", patientId);
  form.set("file", file);
  form.set("auto_name", `Impfnachweis · ${file.name}`);
  form.set("art", "medical_report");
  form.set("category", "medical_vaccination_record");
  form.set("status", "active");
  form.set("visibility", "internal");
  form.set("document_direction", "incoming");
  return uploadDocument(form);
}
