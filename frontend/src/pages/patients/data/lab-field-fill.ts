import type { ClinicalDocumentImportCandidate } from "./clinical-document-import";

export type LabFillField = "measured_on" | "laboratory_name";

function fieldValue(candidate: ClinicalDocumentImportCandidate, field: LabFillField): string {
  const value = candidate.normalized[field];
  return typeof value === "string" ? value.trim() : "";
}

/**
 * The other lab rows that take over this row's date or laboratory: the empty ones, and all
 * others while they share one value (a report of one day). Rows of a sheet with several
 * days or laboratories keep what they have.
 */
export function labFillTargets(
  candidates: readonly ClinicalDocumentImportCandidate[],
  sourceId: string,
  field: LabFillField,
): Set<string> {
  const source = candidates.find((candidate) => candidate.id === sourceId);
  const value = source ? fieldValue(source, field) : "";
  if (!value) return new Set();
  const others = candidates.filter(
    (candidate) => candidate.target === "lab_result" && candidate.id !== sourceId,
  );
  const present = new Set(others.map((candidate) => fieldValue(candidate, field)).filter(Boolean));
  return new Set(
    others
      .filter((candidate) => {
        const current = fieldValue(candidate, field);
        return current !== value && (!current || present.size === 1);
      })
      .map((candidate) => candidate.id),
  );
}

export function fillLabField(
  candidates: readonly ClinicalDocumentImportCandidate[],
  sourceId: string,
  field: LabFillField,
): ClinicalDocumentImportCandidate[] {
  const targets = labFillTargets(candidates, sourceId, field);
  const value = candidates.find((candidate) => candidate.id === sourceId)?.normalized[field];
  return candidates.map((candidate) =>
    targets.has(candidate.id)
      ? { ...candidate, normalized: { ...candidate.normalized, [field]: value } }
      : candidate,
  );
}
