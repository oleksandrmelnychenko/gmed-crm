/** Main diagnoses before secondary ones, then the rest (owner 2026-12-13). */
export function diagnosisKindRank(kind: string | null | undefined): number {
  return kind === "main" ? 0 : kind === "secondary" ? 1 : 2;
}

/** The items ordered by kind, keeping the entered order within each kind. */
export function mainDiagnosesFirst<T extends { kind?: string | null }>(items: readonly T[]): T[] {
  return [...items].sort((a, b) => diagnosisKindRank(a.kind) - diagnosisKindRank(b.kind));
}
