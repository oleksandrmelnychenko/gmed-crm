import { describe, expect, it } from "vitest";

import type { PatientLabResult } from "../model/detail-resource-types";
import type { ClinicalDocumentImportCandidate } from "./clinical-document-import";
import { matchLabCandidates } from "./lab-import-match";

const stored = (name: string, day: string, value: number, more: Partial<PatientLabResult> = {}): PatientLabResult => ({
  id: `${name}-${day}`, analyte_name: name, measured_at: `${day}T10:00:00Z`, created_at: `${day}T10:00:00Z`,
  result_text: String(value), numeric_result: value, unit: "mg/dl", abnormal_flag: "normal", source_import_id: "first", ...more,
});
const found = (id: string, name: string, day: string | null, value: number, more: Record<string, unknown> = {}): ClinicalDocumentImportCandidate => ({
  id, target: "lab_result", value: name, confidence: 1, selected: true, source: { page: 1, section: "", text: "" },
  normalized: { analyte_name: name, measured_on: day, result_text: String(value), numeric_result: value, unit: "mg/dl", ...more },
});

describe("a document that repeats earlier ones", () => {
  it("leaves only what is new and points at what differs", () => {
    const matches = matchLabCandidates([
      found("a", "eisen ", "2026-06-17", 64), found("b", "Eisen", "2026-06-23", 80), found("c", "Kreatinin", "2026-06-17", 1.1), found("d", "CRP", "2026-06-17", 5),
    ], [stored("Eisen", "2026-06-17", 64), stored("Kreatinin", "2026-06-17", 0.9)]);
    expect(matches.get("a")).toEqual({ status: "known" });
    expect(matches.get("b")).toEqual({ status: "new" });
    expect(matches.get("c")).toEqual({ status: "different", stored: "0.9 mg/dl" });
    expect(matches.get("d")).toEqual({ status: "new" });
  });

  it("takes a row printed twice in one document once", () => {
    const matches = matchLabCandidates([found("a", "Eisen", "2026-06-17", 64), found("b", "Eisen", "2026-06-17", 64)], []);
    expect([matches.get("a")?.status, matches.get("b")?.status]).toEqual(["new", "known"]);
  });

  it("knows the value in other writing but not a limit, and another unit is another measurement", () => {
    const own = [stored("X", "2026-06-17", 5, { unit: "µg/l", result_text: "5,0" })];
    expect(matchLabCandidates([found("a", "X", "2026-06-17", 5, { unit: "ug/L" })], own).get("a")?.status).toBe("known");
    expect(matchLabCandidates([found("a", "X", "2026-06-17", 5, { unit: null })], own).get("a")?.status).toBe("known");
    expect(matchLabCandidates([found("a", "X", "2026-06-17", 5, { unit: "mg/l" })], own).get("a")?.status).toBe("new");
    expect(matchLabCandidates([found("a", "X", "2026-06-17", 5, { unit: "ug/l", comparator: "<" })], own).get("a")?.status).toBe("different");
  });

  it("does not hold results against the import that replaces them", () => {
    const own = [stored("Eisen", "2026-06-17", 64)];
    expect(matchLabCandidates([found("a", "Eisen", "2026-06-17", 64)], own, ["first"]).get("a")?.status).toBe("new");
    expect(matchLabCandidates([found("a", "Eisen", null, 64)], own).get("a")?.status).toBe("new");
  });
});
