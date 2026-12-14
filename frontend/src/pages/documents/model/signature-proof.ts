import type { DocumentItem } from "./types";

const PROOF_REQUIRED_SIGNATURE_KINDS = new Set([
  "dsgvo",
  "confidentiality_release",
  "framework_contract",
  "enhanced_due_diligence",
  "cost_coverage_declaration",
]);

const PROOF_REQUIRED_SIGNATURE_TEMPLATES = new Set([
  "privacy_consents",
  "consent_data_release",
  "consent_data_release_child",
  "consent_data_release_single",
  "confidentiality_release",
  "framework_contract",
  "enhanced_due_diligence",
  "cost_coverage_declaration",
  "lead_self_disclosure",
  "single_order",
  "order_cost_estimate",
  "payer_self_disclosure",
  "patient_payer_statement",
  "payer_cost_estimate",
]);

export function signatureNeedsProof(
  document: Pick<DocumentItem, "generated_template_id" | "signed_at"> &
    Partial<Pick<DocumentItem, "generated_bindings">>,
  kind: string | null | undefined,
): boolean {
  const template = document.generated_template_id?.trim();
  return Boolean(
    kind
    && template
    && !document.signed_at
    && (
      PROOF_REQUIRED_SIGNATURE_KINDS.has(kind)
      || PROOF_REQUIRED_SIGNATURE_TEMPLATES.has(template)
      || isPayerGwgSheet(template, document.generated_bindings)
    ),
  );
}

export function isPayerGwgSheet(
  template: string | null | undefined,
  bindings: Record<string, unknown> | null | undefined,
): boolean {
  if (template?.trim() !== "gwg_identification") return false;
  const sheet = bindings?.gwg_identification;
  if (!sheet || typeof sheet !== "object") return false;
  return (sheet as { subject?: unknown }).subject === "payer";
}

export function documentSignedFor(
  document: Pick<DocumentItem, "signed_at" | "compliance_kind">,
  kind: string | null | undefined,
): boolean {
  if (!kind || !document.signed_at) return false;
  return kind === "other" || document.compliance_kind === kind;
}
