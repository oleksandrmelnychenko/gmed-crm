import { describe, expect, it } from "vitest";
import { lostLabRowsText } from "./clinical-document-import/constants-and-helpers";

import type { ClinicalDocumentImport } from "../../data/clinical-document-import";
import { buildOpenedImportState } from "./clinical-document-import-sheet";

function makeImport(
  overrides: Partial<ClinicalDocumentImport> = {},
): ClinicalDocumentImport {
  return {
    id: "import-1",
    patient_id: "patient-1",
    document_id: "doc-1",
    document_name: "LAB-Laborbefund vom 13.05.2026-Max Muster",
    mime_type: "application/pdf",
    status: "queued",
    document_type: null,
    source_language: null,
    parser_version: null,
    draft: {
      document_type: "laboratory_report",
      source_language: "de",
      parser_version: "rules-v2",
      warnings: [],
      candidates: [],
    },
    reviewed_draft: null,
    prepared_source_country: null,
    prepared_patient_identity_confirmed: false,
    prepared_identity_gate_version: 0,
    prepared_at: null,
    applied_counts: {},
    error_message: null,
    created_at: "2026-05-13T10:00:00Z",
    updated_at: "2026-05-13T10:00:00Z",
    completed_at: null,
    applied_at: null,
    force_reextract: false,
    replaces_import_id: null,
    ...overrides,
  };
}

describe("buildOpenedImportState", () => {
  it("opens a freshly queued import with empty candidate state", () => {
    const state = buildOpenedImportState(makeImport({ status: "queued" }));
    expect(state).toEqual({
      candidates: [],
      activeCandidateId: null,
      sourceCountry: "",
      patientIdentityConfirmed: false,
    });
  });

  it("hydrates candidates and derived source country for an existing review_required import", () => {
    const detail = makeImport({
      status: "review_required",
      draft: {
        document_type: "laboratory_report",
        source_language: "de",
        parser_version: "rules-v2",
        warnings: [],
        candidates: [
          {
            id: "lab-1",
            target: "lab_result",
            value: "Hämoglobin: 13,8 g/dl",
            normalized: {
              analyte_name: "Hämoglobin",
              result_text: "13,8",
              unit: "g/dl",
              source_country: "DE",
            },
            confidence: 0.92,
            selected: true,
            source: {
              page: 1,
              section: "Blutbild",
              text: "Hämoglobin 13,8 g/dl",
            },
          },
        ],
      },
    });

    const state = buildOpenedImportState(detail);
    expect(state.candidates).toHaveLength(1);
    expect(state.candidates[0]?.id).toBe("lab-1");
    expect(state.activeCandidateId).toBe("lab-1");
    expect(state.sourceCountry).toBe("DE");
    expect(state.patientIdentityConfirmed).toBe(false);
  });

  it("preserves reviewed draft and prepared confirmation for applying/applied imports", () => {
    const reviewedCandidate = {
      id: "lab-2",
      target: "lab_result" as const,
      value: "CRP: 0,3 mg/dl",
      normalized: { analyte_name: "CRP", result_text: "0,3", unit: "mg/dl" },
      confidence: 0.9,
      selected: true,
      source: { page: 1, section: "Labor", text: "CRP 0,3 mg/dl" },
    };
    const detail = makeImport({
      status: "applying",
      prepared_source_country: "AT",
      prepared_patient_identity_confirmed: true,
      reviewed_draft: {
        document_type: "laboratory_report",
        source_language: "de",
        parser_version: "rules-v2",
        warnings: [],
        candidates: [reviewedCandidate],
      },
    });

    const state = buildOpenedImportState(detail);
    expect(state.candidates).toEqual([reviewedCandidate]);
    expect(state.activeCandidateId).toBe("lab-2");
    expect(state.sourceCountry).toBe("AT");
    expect(state.patientIdentityConfirmed).toBe(true);
  });
});

describe("lostLabRowsText", () => {
  const de = (_ru: string, text: string) => text;

  it("names the page and the printed rows", () => {
    expect(
      lostLabRowsText("Laboratory rows on page 1 were not taken over (2): Kalium 3.5 - 5 4.3 | Eisen 70 - 180 112", de),
    ).toBe("Seite 1: 2 Laborzeilen nicht übernommen: Kalium 3.5 - 5 4.3; Eisen 70 - 180 112");
    expect(lostLabRowsText("Something else", de)).toBeNull();
  });
});
