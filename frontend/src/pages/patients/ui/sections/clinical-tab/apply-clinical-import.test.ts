import { beforeEach, describe, expect, it, vi } from "vitest";

const mocks = vi.hoisted(() => ({
  toastInfo: vi.fn(),
  apiFetch: vi.fn(),
  fetchPatientMedicationImportHistory: vi.fn(),
  persistClinicalDocumentMedication: vi.fn(),
  persistClinicalDocumentVital: vi.fn(),
  createPatientRecommendation: vi.fn(),
  fetchPatientClinical: vi.fn(),
  savePatientDiagnoses: vi.fn(),
  savePatientExaminations: vi.fn(),
  savePatientNarrative: vi.fn(),
}));

vi.mock("@/components/ui/toast", () => ({
  toast: { info: mocks.toastInfo },
}));
vi.mock("@/lib/api", () => ({
  apiFetch: mocks.apiFetch,
}));
vi.mock("@/pages/patients/data/clinical-document-import", () => ({
  fetchPatientMedicationImportHistory: mocks.fetchPatientMedicationImportHistory,
  persistClinicalDocumentMedication: mocks.persistClinicalDocumentMedication,
  persistClinicalDocumentVital: mocks.persistClinicalDocumentVital,
}));
vi.mock("@/pages/patients/data/patient-clinical", () => ({
  createPatientRecommendation: mocks.createPatientRecommendation,
  fetchPatientClinical: mocks.fetchPatientClinical,
  savePatientDiagnoses: mocks.savePatientDiagnoses,
  savePatientExaminations: mocks.savePatientExaminations,
  savePatientNarrative: mocks.savePatientNarrative,
}));

import type {
  ClinicalDocumentImport,
  ClinicalDocumentImportCandidate,
} from "@/pages/patients/data/clinical-document-import";
import type {
  ClinicalDiagnosis,
  ClinicalExamination,
  ClinicalNarrative,
} from "@/pages/patients/data/patient-clinical";

import { applyClinicalDocumentCandidates } from "./apply-clinical-import";

const docImport = {
  id: "imp-1",
  document_id: "doc-1",
  document_name: "Befund.pdf",
} as unknown as ClinicalDocumentImport;

function candidate(
  id: string,
  target: ClinicalDocumentImportCandidate["target"],
  value: string,
): ClinicalDocumentImportCandidate {
  return {
    id,
    target,
    value,
    normalized: {},
    confidence: 0.9,
    selected: true,
    source: { page: 1, section: "Summary", text: value },
  };
}

describe("applyClinicalDocumentCandidates Set-indexed deduplication", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.savePatientDiagnoses.mockResolvedValue(undefined);
    mocks.savePatientExaminations.mockResolvedValue(undefined);
    mocks.savePatientNarrative.mockImplementation(
      async (_patientId: string, payload: ClinicalNarrative) => payload,
    );
  });

  it("skips already-imported diagnoses, examinations, and anamnesis paragraphs/substrings while merging new ones", async () => {
    const onDiagnosesAppend = vi.fn();
    const onExaminationsChange = vi.fn();
    const onNarrativeChange = vi.fn();
    const onVersionBump = vi.fn();

    const existingDiagnoses = [
      {
        cid: "d-existing",
        label: "Hypertension",
        note: "Import: Befund.pdf\n[clinical-import:imp-1:diag-1] [clinical-import:imp-1:diag-2]",
      },
      {
        cid: "d-other-import",
        label: "Other",
        note: "[clinical-import:imp-other:diag-3]",
      },
    ] as unknown as ClinicalDiagnosis[];

    const existingExaminations = [
      {
        title: "ECG",
        note: "Import: Befund.pdf\n[clinical-import:imp-1:exam-1]",
      },
    ] as unknown as ClinicalExamination[];

    const narrative = {
      id: "nar-1",
      case_id: null,
      anamnese_aktuelle: "Paragraph one\n\nPatient reports intermittent chest tightness",
      anamnese_vorgeschichte: null,
      anamnese_vegetative: null,
      anamnese_sozial: null,
      anamnese_familie: null,
      beurteilung: null,
      red_flags: null,
      specialization_ids: [],
      specializations: [],
      anamnese_at: "2026-12-01T00:00:00Z",
    } as unknown as ClinicalNarrative;

    const counts = await applyClinicalDocumentCandidates({
      patientId: "pat-1",
      lang: "de",
      tx: (_ru, de) => de,
      documentImport: docImport,
      candidates: [
        candidate("diag-1", "diagnosis", "Already imported 1"),
        candidate("diag-2", "diagnosis", "Already imported 2"),
        candidate("diag-3", "diagnosis", "New Diagnosis"),
        candidate("exam-1", "examination", "Already imported exam"),
        candidate("exam-2", "examination", "New Exam"),
        candidate("ana-1", "anamnesis", "Paragraph one"),
        candidate("ana-2", "anamnesis", "chest tightness"),
        candidate("ana-3", "anamnesis", "Fresh symptom note"),
      ],
      sourceCountry: "DE",
      candidatePayloads: {},
      diagnoses: existingDiagnoses,
      examinations: existingExaminations,
      labResults: [],
      narrative,
      recommendations: [],
      onDiagnosesAppend,
      onMedicationsRefresh: vi.fn(),
      onExaminationsChange,
      onVitalsChange: vi.fn(),
      onNarrativeChange,
      onRecommendationAppend: vi.fn(),
      onVersionBump,
    });

    expect(counts).toEqual({ diagnoses: 1, examinations: 1, anamnesis: 1 });
    expect(onDiagnosesAppend).toHaveBeenCalledWith([
      expect.objectContaining({ cid: "import-imp-1-diag-3", label: "New Diagnosis" }),
    ]);
    expect(onExaminationsChange).toHaveBeenCalledWith([
      ...existingExaminations,
      expect.objectContaining({ result: "New Exam" }),
    ]);
    expect(onNarrativeChange).toHaveBeenCalledWith(
      expect.objectContaining({
        anamnese_aktuelle:
          "Paragraph one\n\nPatient reports intermittent chest tightness\n\nFresh symptom note",
      }),
    );
    expect(onVersionBump).toHaveBeenCalledTimes(1);
  });

  it("tallies medication import actions and match candidates in a single pass", async () => {
    mocks.persistClinicalDocumentMedication
      .mockResolvedValueOnce({ action: "deduplicated", match_candidate_count: 2 })
      .mockResolvedValueOnce({ action: "regimen_changed", match_candidate_count: 1 })
      .mockResolvedValueOnce({ action: "status_transition", match_candidate_count: 0 });
    mocks.fetchPatientClinical.mockResolvedValue({ medications: [] });
    mocks.fetchPatientMedicationImportHistory.mockResolvedValue({ items: [], total: 0 });

    const counts = await applyClinicalDocumentCandidates({
      patientId: "pat-1",
      lang: "de",
      tx: (_ru, de) => de,
      documentImport: docImport,
      candidates: [
        candidate("med-1", "medication", "Aspirin"),
        candidate("med-2", "medication", "Ramipril"),
        candidate("med-3", "medication", "Metformin"),
      ],
      sourceCountry: "DE",
      candidatePayloads: {
        "med-1": { candidate_id: "med-1" } as never,
        "med-2": { candidate_id: "med-2" } as never,
        "med-3": { candidate_id: "med-3" } as never,
      },
      diagnoses: [],
      examinations: [],
      labResults: [],
      narrative: null,
      recommendations: [],
      onDiagnosesAppend: vi.fn(),
      onMedicationsRefresh: vi.fn(),
      onExaminationsChange: vi.fn(),
      onVitalsChange: vi.fn(),
      onNarrativeChange: vi.fn(),
      onRecommendationAppend: vi.fn(),
      onVersionBump: vi.fn(),
    });

    expect(counts).toEqual({ medications: 3 });
    expect(mocks.toastInfo).toHaveBeenCalledWith(
      "Medikation: dedupliziert 1, neue Schemata 1, Statuswechsel 1.",
      6_000,
    );
    expect(mocks.toastInfo).toHaveBeenCalledWith(
      "3 Arzneimittelkandidaten gefunden. Sie müssen separat geprüft werden.",
      6_000,
    );
  });
});
