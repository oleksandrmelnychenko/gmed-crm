import { apiFetch } from "@/lib/api";
import type {
  MedicationDrugMatchResponse,
  MedicationEquivalentPayload,
} from "@/lib/api/clinical";

type JsonPayload = Record<string, unknown>;
export type ClinicalSaveMode = "replace" | "merge";

export type ClinicalEditGuard = { expected_revision: number; operation_id: string; remove_ids?: string };
function clinicalSavePath(path: string, mode: ClinicalSaveMode, guard?: ClinicalEditGuard) {
  const params = new URLSearchParams();
  if (mode === "merge") params.set("mode", mode);
  if (guard) Object.entries(guard).forEach(([key, value]) => params.set(key, String(value)));
  return params.size ? `${path}?${params}` : path;
}

function postJson<T = unknown>(path: string, payload?: JsonPayload) {
  const init: RequestInit = { method: "POST" };
  if (payload !== undefined) {
    init.body = JSON.stringify(payload);
  }
  return apiFetch<T>(path, init);
}

export type DiagnosisKind = "main" | "secondary";
export type DiagnosisStatus = "active" | "chronic" | "resolved";
export type DiagnosisLaterality = "left" | "right" | "bilateral";

export type DiagnosisNodeKind = "main" | "secondary" | "prozedur";
export type DiagnosisCertainty = "verdacht" | "bestaetigt" | "zustand_nach";
export type DiagnosisChronification = "akut" | "chronisch" | "rezidivierend";
export type MedicationCategory = "dauer" | "besondere" | "selbst";
export type MedicationStatus = "aktiv" | "pausiert" | "abgesetzt" | "geplant";
/** The id of a type in the directory «Типы обследований». */
export type ExaminationKind = string;
export type ExaminationStatus = "final" | "pending";

export type ClinicalWarningKind = "allergie" | "cave";

export type AllergyCategory =
  | "medication"
  | "plaster"
  | "contrast_media"
  | "iodine"
  | "latex"
  | "other";

export type ClinicalWarning = {
  id?: string | null;
  kind: ClinicalWarningKind;
  allergy_category?: AllergyCategory | "none" | null;
  label: string;
  reaction: string | null;
  severity: string | null;
  note: string | null;
  created_at?: string | null;
  updated_at?: string | null;
  proof_document_id?: string | null;
  proof_document_name?: string | null;
};

export type ClinicalAttribution = {
  provider_id: string | null;
  provider_name: string | null;
  doctor_id: string | null;
  doctor_name: string | null;
  doctor_title: string | null;
  doctor_fachbereich: string | null;
};

export type ClinicalDiagnosis = ClinicalAttribution & {
  id?: string | null;
  case_id?: string | null;
  cid?: string;
  parent_cid?: string | null;
  parent_id?: string | null;
  kind: DiagnosisNodeKind;
  label: string;
  specialization_ids?: string[];
  specializations?: import("@/pages/providers/model/types").SpecializationItem[];
  certainty: DiagnosisCertainty | null;
  chronifizierung: DiagnosisChronification | null;
  icd_code: string | null;
  ops_code: string | null;
  diagnosed_on: string | null;
  note: string | null;
  note_visible_to_patient?: boolean;
  /** Not shown in the patient's cabinet (a diagnosis from a video call until staff release it). */
  hidden_from_patient?: boolean;
  red_flags?: string | null;
  source_document_id?: string | null;
  source_document_name?: string | null;
  source_import_id?: string | null;
  source_candidate_id?: string | null;
  source_mode: "intern" | "extern";
  external_clinic: string | null;
  external_doctor: string | null;
  external_country: string | null;
  treating_doctor_id: string | null;
  treating_doctor_name: string | null;
  treating_doctor_title: string | null;
  treating_doctor_fachbereich?: string | null;
  treating_none: boolean;
  status?: DiagnosisStatus;
  grade?: string | null;
  laterality?: DiagnosisLaterality | null;
};

export type ClinicalMedication = ClinicalAttribution & {
  name_pair_confirmation?: { handelsname: string; wirkstoff: string } | null;
  id?: string;
  medication_series_id?: string | null;
  supersedes_medication_id?: string | null;
  regimen_fingerprint?: string | null;
  source_country?: string | null;
  source_date?: string | null;
  source_page?: number | null;
  source_document_id?: string | null;
  source_document_name?: string | null;
  source_import_id?: string | null;
  source_candidate_id?: string | null;
  category: MedicationCategory;
  wirkstoff: string | null;
  handelsname: string;
  staerke: string | null;
  form: string | null;
  einnahmeform: string | null;
  dose_morgens: string | null;
  dose_mittags: string | null;
  dose_abends: string | null;
  dose_nachts: string | null;
  einheit: string | null;
  hinweis: string | null;
  grund: string | null;
  verordnet_am: string | null;
  einnahme_von: string | null;
  einnahme_bis: string | null;
  status: MedicationStatus;
  apothekenpflichtig: boolean;
  rezeptpflichtig: boolean;
  btm: boolean;
  aut_idem_sperre: boolean;
  abgabebeschraenkung: boolean;
  sonstige_vermerke: string | null;
  on_hold: boolean;
  hold_from?: string | null;
  hold_until: string | null;
  hold_note: string | null;
  note?: string | null;
  note_visible_to_patient?: boolean;
};

export function updateClinicalMedicationLifecycle(
  medication: ClinicalMedication,
  change: { status?: MedicationStatus; onHold?: boolean },
): ClinicalMedication {
  const requestedStatus = change.status ?? medication.status;
  const status = change.onHold === true
    ? "pausiert"
    : change.onHold === false && requestedStatus === "pausiert"
      ? "aktiv"
      : requestedStatus;
  const onHold = status === "pausiert";

  return {
    ...medication,
    status,
    on_hold: onHold,
    hold_from: onHold ? medication.hold_from : null,
    hold_until: onHold ? medication.hold_until : null,
    hold_note: onHold ? medication.hold_note : null,
  };
}

export type ClinicalExamination = ClinicalAttribution & {
  id?: string;
  case_id?: string | null;
  kind: ExaminationKind | null;
  kind_name_de?: string | null;
  kind_name_ru?: string | null;
  title: string;
  performed_on: string | null;
  status: ExaminationStatus;
  result: string | null;
  note: string | null;
  red_flags?: string | null;
  source_document_id?: string | null;
  source_document_name?: string | null;
  source_import_id?: string | null;
  source_candidate_id?: string | null;
  specialization_ids?: string[];
  specializations?: import("@/pages/providers/model/types").SpecializationItem[];
};

export type ClinicalProcedure = ClinicalAttribution & {
  id?: string;
  case_id?: string | null;
  label: string;
  ops_code: string | null;
  performed_on: string | null;
  note: string | null;
};

export type ClinicalNarrative = {
  id?: string | null;
  case_id?: string | null;
  anamnese_aktuelle: string | null;
  anamnese_vorgeschichte: string | null;
  anamnese_vegetative: string | null;
  anamnese_sozial: string | null;
  anamnese_familie?: string | null;
  beurteilung: string | null;
  red_flags?: string | null;
  source_document_id?: string | null;
  source_document_name?: string | null;
  source_import_id?: string | null;
  specialization_ids?: string[];
  specializations?: ClinicalNarrativeSpecialization[];
  anamnese_at?: string | null;
  is_active: boolean;
  created_at?: string | null;
  updated_at?: string | null;
};

export type ClinicalNarrativeSpecialization =
  import("@/pages/providers/model/types").SpecializationItem & {
    narrative_text: string | null;
    assessment_text: string | null;
    checklist?: import("./specialization-checklist").SpecializationChecklist | null;
  };

export type ClinicalVerlaufEntry = ClinicalAttribution & {
  id?: string | null;
  case_id?: string | null;
  source_document_id?: string | null;
  source_document_name?: string | null;
  source_import_id?: string | null;
  source_candidate_id?: string | null;
  source_page?: number | null;
  occurred_on: string | null;
  note: string;
};

export type PatientImpfstatus = {
  status_text: string | null;
  updated_at?: string | null;
};

export type PatientClinicalProfile = {
  revision?: number;
  diagnoses: ClinicalDiagnosis[];
  medications: ClinicalMedication[];
  examinations: ClinicalExamination[];
  procedures: ClinicalProcedure[];
  verlauf: ClinicalVerlaufEntry[];
  narrative: ClinicalNarrative | null;
  allergien: ClinicalWarning[];
  cave: ClinicalWarning[];
  cave_note?: string | null;
  impfstatus?: PatientImpfstatus | null;
};

export function caveNoteLines(value: string | null | undefined): string[] {
  return (value ?? "")
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean);
}

export type RecommendationLifecycleStatus =
  | "aktiv"
  | "erfolg"
  | "nicht_erfolgt"
  | "unbekannt";

export type PatientRecommendation = {
  id: string;
  title: string;
  description: string | null;
  recommendation_type: string | null;
  source_doctor_id: string | null;
  source_doctor_name: string | null;
  source_doctor_title: string | null;
  source_doctor_fachbereich: string | null;
  due_at: string | null;
  priority: string | null;
  status: string | null;
  recommended_on: string | null;
  valid_from: string | null;
  valid_to: string | null;
  reminder_lead_days: number | null;
  reminder_at: string | null;
  lifecycle_status: RecommendationLifecycleStatus;
  outcome_note: string | null;
  outcome_at: string | null;
  note_intern: string | null;
  source_document_id?: string | null;
  source_document_name?: string | null;
};

export type PatientRecommendationInput = Partial<
  Pick<
    PatientRecommendation,
    | "title"
    | "description"
    | "recommendation_type"
    | "source_doctor_id"
    | "due_at"
    | "priority"
    | "recommended_on"
    | "valid_from"
    | "valid_to"
    | "reminder_lead_days"
    | "reminder_at"
    | "lifecycle_status"
    | "outcome_note"
    | "outcome_at"
    | "note_intern"
  >
> & {
  source_document_id?: string | null;
  source_appointment_id?: string | null;
  source_order_id?: string | null;
};

export type AllDoctorOption = {
  id: string;
  name: string;
  title: string | null;
  fachbereich: string | null;
  provider_id: string | null;
  provider_name: string | null;
  provider_links?: Array<{ id: string; name: string }>;
};

export function deduplicateAllDoctorOptions(doctors: AllDoctorOption[]): AllDoctorOption[] {
  const byId = new Map<string, {
    doctor: AllDoctorOption;
    providerLinks: Map<string, string>;
  }>();
  for (const doctor of doctors) {
    const providerLinks = doctor.provider_links?.length
      ? doctor.provider_links
      : doctor.provider_id
        ? [{ id: doctor.provider_id, name: doctor.provider_name?.trim() ?? "" }]
        : [];
    const existing = byId.get(doctor.id);
    if (!existing) {
      byId.set(doctor.id, {
        doctor,
        providerLinks: new Map(providerLinks.map((link) => [link.id, link.name])),
      });
      continue;
    }
    for (const link of providerLinks) {
      if (!existing.providerLinks.has(link.id)) {
        existing.providerLinks.set(link.id, link.name);
      }
    }
  }
  return Array.from(byId.values()).map(({ doctor, providerLinks }) => {
    const links = Array.from(providerLinks, ([id, name]) => ({ id, name }));
    const providerNames = links.map((link) => link.name).filter(Boolean);
    return {
      ...doctor,
      provider_id: doctor.provider_id ?? links[0]?.id ?? null,
      provider_name: providerNames.length > 0 ? providerNames.join(", ") : doctor.provider_name,
      provider_links: links,
    };
  });
}

export function fetchAllDoctors() {
  return apiFetch<AllDoctorOption[]>("/doctors", { cacheTtlMs: 60_000 })
    .then(deduplicateAllDoctorOptions);
}

type ClinicalReadOptions = {
  signal?: AbortSignal;
  cacheTtlMs?: number;
  forceFresh?: boolean;
};

export function fetchPatientClinical(patientId: string, options?: ClinicalReadOptions) {
  return options
    ? apiFetch<PatientClinicalProfile>(`/patients/${patientId}/clinical`, options)
    : apiFetch<PatientClinicalProfile>(`/patients/${patientId}/clinical`);
}

export function fetchPatientRecommendations(patientId: string, options?: ClinicalReadOptions) {
  return options
    ? apiFetch<PatientRecommendation[]>(`/patients/${patientId}/recommendations`, options)
    : apiFetch<PatientRecommendation[]>(`/patients/${patientId}/recommendations`);
}

export function createPatientRecommendation(
  patientId: string,
  payload: PatientRecommendationInput,
) {
  return postJson<PatientRecommendation>(
    "/patients/" + patientId + "/recommendations",
    payload,
  );
}

export function updatePatientRecommendation(
  patientId: string,
  recommendationId: string,
  payload: PatientRecommendationInput,
) {
  return postJson<PatientRecommendation>(
    "/patients/" + patientId + "/recommendations/" + recommendationId + "/update",
    payload,
  );
}

export function deletePatientRecommendation(
  patientId: string,
  recommendationId: string,
) {
  return postJson(
    "/patients/" + patientId + "/recommendations/" + recommendationId + "/delete",
  );
}

export function savePatientDiagnoses(
  patientId: string,
  items: ClinicalDiagnosis[],
  mode: ClinicalSaveMode = "replace",
  guard?: ClinicalEditGuard,
) {
  return postJson(clinicalSavePath(`/patients/${patientId}/diagnoses`, mode, guard), { items });
}

export function savePatientMedications(
  patientId: string,
  items: ClinicalMedication[],
  mode: ClinicalSaveMode = "replace",
  guard?: ClinicalEditGuard,
) {
  return postJson(clinicalSavePath(`/patients/${patientId}/medications`, mode, guard), { items });
}

export function savePatientExaminations(patientId: string, items: ClinicalExamination[]) {
  return postJson(`/patients/${patientId}/examinations`, { items });
}

export function savePatientProcedures(patientId: string, items: ClinicalProcedure[]) {
  return postJson(`/patients/${patientId}/procedures`, { items });
}

export function savePatientClinicalWarnings(
  patientId: string,
  kind: ClinicalWarningKind,
  items: ClinicalWarning[],
  mode: ClinicalSaveMode = "replace",
  guard?: ClinicalEditGuard,
) {
  return postJson(
    clinicalSavePath(`/patients/${patientId}/clinical-warnings`, mode, guard),
    { kind, items },
  );
}

export function patientNarrativePayload(narrative: ClinicalNarrative): JsonPayload {
  const selectedById = new Map(
    (narrative.specializations ?? []).map((item) => [item.id, item]),
  );
  const specializationIds =
    narrative.specialization_ids ??
    (narrative.specializations ?? []).map((item) => item.id);

  return {
    id: narrative.id ?? null,
    case_id: narrative.case_id ?? null,
    anamnese_aktuelle: narrative.anamnese_aktuelle,
    anamnese_vorgeschichte: narrative.anamnese_vorgeschichte,
    anamnese_vegetative: narrative.anamnese_vegetative,
    anamnese_sozial: narrative.anamnese_sozial,
    anamnese_familie: narrative.anamnese_familie ?? null,
    beurteilung: narrative.beurteilung,
    red_flags: narrative.red_flags ?? null,
    specialization_ids: specializationIds,
    specializations: specializationIds.map((specializationId) => {
      const item = selectedById.get(specializationId);
      return {
        specialization_id: specializationId,
        narrative_text: item?.narrative_text ?? null,
        assessment_text: item?.assessment_text ?? null,
        checklist: item?.checklist ?? null,
      };
    }),
    anamnese_at: narrative.anamnese_at ?? null,
    is_active: narrative.is_active,
  };
}

export function savePatientNarrative(patientId: string, narrative: ClinicalNarrative, guard?: ClinicalEditGuard) {
  return postJson<ClinicalNarrative>(
    clinicalSavePath(`/patients/${patientId}/narrative`, guard ? "merge" : "replace", guard),
    patientNarrativePayload(narrative),
  );
}

export function deletePatientNarrative(patientId: string, narrativeId: string) {
  return postJson<ClinicalNarrative | null>(
    `/patients/${patientId}/narrative/${narrativeId}/delete`,
  );
}

export function savePatientVerlauf(patientId: string, items: ClinicalVerlaufEntry[]) {
  return postJson(`/patients/${patientId}/verlauf`, {
    items: items.map((item) => ({
      id: item.id ?? null,
      case_id: item.case_id ?? null,
      provider_id: item.provider_id,
      doctor_id: item.doctor_id,
      occurred_on: item.occurred_on,
      note: item.note,
    })),
  });
}

export function fetchPatientImpfstatus(patientId: string) {
  return apiFetch<{ impfstatus: PatientImpfstatus | null }>(
    `/patients/${patientId}/impfstatus`,
  );
}

export function savePatientImpfstatus(patientId: string, statusText: string | null) {
  return postJson(`/patients/${patientId}/impfstatus`, {
    status_text: statusText,
  });
}

export function fetchNarrativeHistory(patientId: string) {
  return apiFetch<ClinicalNarrative[]>(`/patients/${patientId}/narrative/history`);
}

export function fetchPatientMedicationEquivalents(
  patientId: string,
  medicationId: string,
  includeCandidates = false,
) {
  const query = includeCandidates ? "?include_candidates=true" : "";
  return apiFetch<MedicationEquivalentPayload>(
    `/patients/${patientId}/medications/${medicationId}/equivalents${query}`,
  );
}

export function createPatientMedicationDrugMatch(
  patientId: string,
  medicationId: string,
  body: {
    drug_product_id: string;
    confidence?: number | null;
    note?: string | null;
  },
) {
  return postJson<MedicationDrugMatchResponse>(
    `/patients/${patientId}/medications/${medicationId}/drug-matches`,
    body,
  );
}

export function verifyPatientMedicationDrugMatch(
  patientId: string,
  medicationId: string,
  matchId: string,
  verificationStatus: "candidate" | "verified" | "rejected",
  note?: string | null,
) {
  return postJson(
    `/patients/${patientId}/medications/${medicationId}/drug-matches/${matchId}/verify`,
    { verification_status: verificationStatus, note: note ?? null },
  );
}

export function confirmPatientMedicationExpiry(
  patientId: string,
  medicationId: string,
) {
  return postJson(
    `/patients/${patientId}/medications/${medicationId}/expiry-confirm`,
  );
}

export function blankNarrative(): ClinicalNarrative {
  return {
    anamnese_aktuelle: null,
    anamnese_vorgeschichte: null,
    anamnese_vegetative: null,
    anamnese_sozial: null,
    anamnese_familie: null,
    beurteilung: null,
    anamnese_at: new Date().toISOString(),
    is_active: true,
  };
}
