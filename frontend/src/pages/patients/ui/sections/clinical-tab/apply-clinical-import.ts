import { toast } from "@/components/ui/toast";
import { apiFetch } from "@/lib/api";
import {
  fetchPatientMedicationImportHistory,
  persistClinicalDocumentMedication,
  persistClinicalDocumentVital,
  type ClinicalDocumentCandidatePayloads,
  type ClinicalDocumentImport,
  type ClinicalDocumentImportCandidate,
  type ImportedLabResultPayload,
  type ImportedMedicationPayload,
  type ImportedMedicationResponse,
  type ImportedVitalPayload,
  type MedicationImportHistoryEvent,
} from "@/pages/patients/data/clinical-document-import";
import {
  createPatientRecommendation,
  fetchPatientClinical,
  savePatientDiagnoses,
  savePatientExaminations,
  savePatientNarrative,
  type ClinicalDiagnosis,
  type ClinicalExamination,
  type ClinicalMedication,
  type ClinicalNarrative,
  type PatientRecommendation,
} from "@/pages/patients/data/patient-clinical";
import type {
  PatientLabResult,
  PatientVitalMeasurement,
} from "../../../model/detail-resource-types";

import { importedDate, type Bilingual } from "./helpers";

function collectImportedCandidateIds(
  items: ReadonlyArray<{ note?: string | null }>,
  markerPrefix: string,
): Set<string> {
  const ids = new Set<string>();
  for (const existing of items) {
    const note = existing.note;
    if (!note) continue;
    let offset = note.indexOf(markerPrefix);
    while (offset !== -1) {
      const idStart = offset + markerPrefix.length;
      const idEnd = note.indexOf("]", idStart);
      if (idEnd === -1) break;
      ids.add(note.slice(idStart, idEnd));
      offset = note.indexOf(markerPrefix, idEnd + 1);
    }
  }
  return ids;
}

export async function applyClinicalDocumentCandidates({
  patientId,
  lang,
  tx,
  documentImport,
  candidates,
  sourceCountry,
  candidatePayloads,
  diagnoses,
  examinations,
  labResults,
  narrative,
  recommendations,
  onDiagnosesAppend,
  onMedicationsRefresh,
  onExaminationsChange,
  onVitalsChange,
  onNarrativeChange,
  onRecommendationAppend,
  onVersionBump,
}: {
  patientId: string;
  lang: "de" | "ru";
  tx: Bilingual;
  documentImport: ClinicalDocumentImport;
  candidates: ClinicalDocumentImportCandidate[];
  sourceCountry: string;
  candidatePayloads: ClinicalDocumentCandidatePayloads;
  diagnoses: ClinicalDiagnosis[];
  examinations: ClinicalExamination[];
  labResults: PatientLabResult[];
  narrative: ClinicalNarrative | null;
  recommendations: PatientRecommendation[];
  onDiagnosesAppend: (items: ClinicalDiagnosis[]) => void;
  onMedicationsRefresh: (
    medications: ClinicalMedication[],
    historyItems: MedicationImportHistoryEvent[],
    historyTotal: number,
  ) => void;
  onExaminationsChange: (items: ClinicalExamination[]) => void;
  onVitalsChange: (items: PatientVitalMeasurement[]) => void;
  onNarrativeChange: (saved: ClinicalNarrative) => void;
  onRecommendationAppend: (saved: PatientRecommendation) => void;
  onVersionBump: () => void;
}): Promise<Record<string, number>> {
  const counts: Record<string, number> = {};
  const importMarkerPrefix = `[clinical-import:${documentImport.id}:`;
  const importMarker = (candidateId: string) =>
    `${importMarkerPrefix}${candidateId}]`;
  const existingDiagnosisCandidateIds = collectImportedCandidateIds(
    diagnoses,
    importMarkerPrefix,
  );
  const importedDiagnoses = candidates
    .filter((item) => item.target === "diagnosis" && item.value.trim())
    .filter((item) =>
      item.id.includes("]")
        ? !diagnoses.some((existing) => existing.note?.includes(importMarker(item.id)))
        : !existingDiagnosisCandidateIds.has(item.id),
    )
    .map((item): ClinicalDiagnosis => ({
      cid: `import-${documentImport.id}-${item.id}`,
      parent_cid: null,
      parent_id: null,
      kind: item.normalized.kind === "main" ? "main" : "secondary",
      label: item.value.trim(),
      specialization_ids: [],
      specializations: [],
      certainty: item.normalized.certainty === "verdacht" ? "verdacht" : "bestaetigt",
      chronifizierung: null,
      icd_code: typeof item.normalized.icd_code === "string" ? item.normalized.icd_code : null,
      ops_code: null,
      diagnosed_on: importedDate(item.normalized.diagnosed_on),
      note: `Import: ${documentImport.document_name ?? documentImport.document_id}\n${importMarker(item.id)}`,
      red_flags: null,
      source_mode: "extern",
      external_clinic: null,
      external_doctor: null,
      external_country: sourceCountry,
      provider_id: null,
      provider_name: null,
      doctor_id: null,
      doctor_name: null,
      doctor_title: null,
      doctor_fachbereich: null,
      treating_doctor_id: null,
      treating_doctor_name: null,
      treating_doctor_title: null,
      treating_none: true,
    }));
  if (importedDiagnoses.length > 0) {
    await savePatientDiagnoses(patientId, importedDiagnoses, "merge");
    onDiagnosesAppend(importedDiagnoses);
    counts.diagnoses = importedDiagnoses.length;
  }

  const importedMedicationResponses: ImportedMedicationResponse[] = [];
  for (const item of candidates.filter((candidate) => candidate.target === "medication")) {
    const payload = candidatePayloads[item.id];
    if (!payload || !("candidate_id" in payload) || payload.candidate_id !== item.id) {
      throw new Error(
        tx(
          "Для імпорту медикаменту потрібно вказати діючу речовину.",
          "Für den Medikamentenimport muss eine ACT-Bedeutung angegeben werden.",
        ),
      );
    }
    importedMedicationResponses.push(
      await persistClinicalDocumentMedication(
        patientId,
        documentImport.id,
        payload as ImportedMedicationPayload,
      ),
    );
  }
  if (importedMedicationResponses.length > 0) {
    const [refreshedClinical, refreshedHistory] = await Promise.all([
      fetchPatientClinical(patientId),
      fetchPatientMedicationImportHistory(patientId),
    ]);
    onMedicationsRefresh(
      refreshedClinical.medications ?? [],
      refreshedHistory.items ?? [],
      refreshedHistory.total ?? refreshedHistory.items.length,
    );
    counts.medications = importedMedicationResponses.length;
    let deduplicated = 0;
    let regimenChanged = 0;
    let statusTransitions = 0;
    let matchCandidateCount = 0;
    for (const response of importedMedicationResponses) {
      if (response.action === "deduplicated") deduplicated += 1;
      else if (response.action === "regimen_changed") regimenChanged += 1;
      else if (response.action === "status_transition") statusTransitions += 1;
      matchCandidateCount += response.match_candidate_count;
    }
    if (deduplicated > 0 || regimenChanged > 0 || statusTransitions > 0) {
      toast.info(
        tx(
          `Медикаменти: без дублювання — ${deduplicated}, нових схем — ${regimenChanged}, змін статусу — ${statusTransitions}.`,
          `Medikation: dedupliziert ${deduplicated}, neue Schemata ${regimenChanged}, Statuswechsel ${statusTransitions}.`,
        ),
        6_000,
      );
    }
    if (matchCandidateCount > 0) {
      toast.info(
        tx(
          `Знайдено ${matchCandidateCount} кандидатів у каталозі ліків. Вони потребують окремої перевірки.`,
          `${matchCandidateCount} Arzneimittelkandidaten gefunden. Sie müssen separat geprüft werden.`,
        ),
        6_000,
      );
    }
  }

  const existingExaminationCandidateIds = collectImportedCandidateIds(
    examinations,
    importMarkerPrefix,
  );
  const importedExaminations = candidates
    .filter((item) => item.target === "examination" && item.value.trim())
    .filter((item) =>
      item.id.includes("]")
        ? !examinations.some((existing) => existing.note?.includes(importMarker(item.id)))
        : !existingExaminationCandidateIds.has(item.id),
    )
    .map((item): ClinicalExamination => ({
      kind: "other",
      title:
        typeof item.normalized.title === "string" && item.normalized.title.trim()
          ? item.normalized.title.trim()
          : item.source.section,
      performed_on: importedDate(item.normalized.performed_on),
      status: "final",
      result: item.value.trim(),
      note: `Import: ${documentImport.document_name ?? documentImport.document_id}\n${importMarker(item.id)}`,
      red_flags: null,
      specialization_ids: [],
      specializations: [],
      provider_id: null,
      provider_name: null,
      doctor_id: null,
      doctor_name: null,
      doctor_title: null,
      doctor_fachbereich: null,
    }));
  if (importedExaminations.length > 0) {
    const next = [...examinations, ...importedExaminations];
    await savePatientExaminations(patientId, next);
    onExaminationsChange(next);
    counts.examinations = importedExaminations.length;
  }

  const existingLabCandidateIds = new Set(
    labResults
      .filter((existing) => existing.source_import_id === documentImport.id && existing.source_candidate_id)
      .map((existing) => existing.source_candidate_id as string),
  );
  const importedLabResults = candidates.filter(
    (item) => item.target === "lab_result" && !existingLabCandidateIds.has(item.id),
  );
  const labResultPayloads = importedLabResults.map((item) => {
    const payload = candidatePayloads[item.id];
    if (
      !payload ||
      !("analyte_name" in payload) ||
      payload.source_candidate_id !== item.id
    ) {
      throw new Error(
        tx(
          "Зафіксований payload аналізу відсутній або не збігається.",
          "Der vorbereitete Laborwert-Payload fehlt oder stimmt nicht überein.",
        ),
      );
    }
    return payload as ImportedLabResultPayload;
  });
  if (labResultPayloads.length > 0) {
    await Promise.all(
      labResultPayloads.map((payload) =>
        apiFetch(`/patients/${patientId}/lab-results`, {
          method: "POST",
          body: JSON.stringify(payload),
        }),
      ),
    );
  }
  if (importedLabResults.length > 0) {
    counts.lab_results = importedLabResults.length;
  }

  const importedVitals = candidates.filter((item) => item.target === "vital");
  const vitalPayloads = importedVitals.map((item) => {
    const payload = candidatePayloads[item.id];
    if (
      !payload
      || !("bp_systolic" in payload)
      || payload.source_import_id !== documentImport.id
      || payload.source_candidate_id !== item.id
    ) {
      throw new Error(
        tx(
          "Зафиксированный payload показателей отсутствует или не совпадает.",
          "Der vorbereitete Vitalwert-Payload fehlt oder stimmt nicht überein.",
        ),
      );
    }
    return payload as ImportedVitalPayload;
  });
  if (vitalPayloads.length > 0) {
    await Promise.all(
      vitalPayloads.map((payload) => persistClinicalDocumentVital(patientId, payload)),
    );
    const refreshedVitals = await apiFetch<{ items: PatientVitalMeasurement[] }>(
      `/patients/${patientId}/vitals`,
      { cache: "no-store" },
    );
    onVitalsChange(Array.isArray(refreshedVitals.items) ? refreshedVitals.items : []);
    counts.vitals = vitalPayloads.length;
  }

  const importedAnamnesis = Array.from(
    new Set(
      candidates
        .filter((item) => item.target === "anamnesis" && item.value.trim())
        .map((item) => item.value.trim()),
    ),
  );
  const currentAnamnesis = narrative?.anamnese_aktuelle ?? "";
  const existingAnamnesisParagraphs = currentAnamnesis
    ? new Set(
        currentAnamnesis
          .split("\n\n")
          .map((part) => part.trim())
          .filter(Boolean),
      )
    : null;
  const unseenAnamnesis = existingAnamnesisParagraphs
    ? importedAnamnesis.filter(
        (value) =>
          !existingAnamnesisParagraphs.has(value) &&
          !currentAnamnesis.includes(value),
      )
    : importedAnamnesis;
  const mergedAnamnesis = currentAnamnesis.trim()
    ? `${currentAnamnesis}\n\n${unseenAnamnesis.join("\n\n")}`
    : unseenAnamnesis.join("\n\n");
  if (unseenAnamnesis.length > 0) {
    const saved = await savePatientNarrative(patientId, {
      ...(narrative ?? {
        id: null,
        case_id: null,
        anamnese_vorgeschichte: null,
        anamnese_vegetative: null,
        anamnese_sozial: null,
        anamnese_familie: null,
        beurteilung: null,
        red_flags: null,
        specialization_ids: [],
        specializations: [],
        anamnese_at: new Date().toISOString(),
      }),
      anamnese_aktuelle: mergedAnamnesis,
      is_active: true,
    });
    onNarrativeChange(saved);
    counts.anamnesis = 1;
  }

  const existingRecommendationDescriptions = new Set(
    recommendations
      .filter((existing) => existing.source_document_id === documentImport.document_id)
      .map((existing) => existing.description),
  );
  const importedRecommendations = candidates
    .filter((item) => item.target === "recommendation" && item.value.trim())
    .filter((item) => !existingRecommendationDescriptions.has(item.value.trim()));
  if (importedRecommendations.length > 0) {
    const createdRecommendations = await Promise.all(
      importedRecommendations.map((item) =>
        createPatientRecommendation(patientId, {
          title:
            typeof item.normalized.title === "string" && item.normalized.title.trim()
              ? item.normalized.title.trim()
              : lang === "de" ? "Empfehlung aus Dokument" : "Рекомендация из документа",
          description: item.value.trim(),
          recommendation_type: "follow_up",
          priority: "normal",
          lifecycle_status: "aktiv",
          source_document_id: documentImport.document_id,
        }),
      ),
    );
    for (const saved of createdRecommendations) {
      onRecommendationAppend(saved);
    }
    counts.recommendations = createdRecommendations.length;
  }

  onVersionBump();
  return counts;
}
