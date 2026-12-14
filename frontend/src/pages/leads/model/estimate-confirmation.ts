export type EstimateDocumentState = {
  id: string;
  created_at: string;
  signed_at?: string | null;
};

export type EstimateConfirmationStep =
  | "accepted"
  | "needs_document"
  | "sign"
  | "confirm_signed";

export function currentEstimateDocument<T extends EstimateDocumentState>(documents: readonly T[]): T | null {
  return [...documents].sort((left, right) => right.created_at.localeCompare(left.created_at))[0] ?? null;
}

export function estimateConfirmationStep(
  quoteAccepted: boolean,
  document: EstimateDocumentState | null,
): EstimateConfirmationStep {
  if (quoteAccepted) return "accepted";
  if (!document) return "needs_document";
  return document.signed_at ? "confirm_signed" : "sign";
}
