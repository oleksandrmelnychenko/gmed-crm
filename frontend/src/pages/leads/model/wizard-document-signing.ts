import { ApiRequestError } from "@/lib/api";
import type { DocumentItem } from "@/pages/documents/model/types";

const SIGNABLE_DOCUMENT_TYPES = new Set([
  "confidentiality_release",
  "consent_data_release_child",
  "consent_data_release_single",
  "framework_contract",
  "single_order",
  "order_cost_estimate",
  "enhanced_due_diligence",
  "cost_coverage_declaration",
  "lead_self_disclosure",
]);

type SigningDocument = Pick<DocumentItem,
  "generated_template_id" | "compliance_kind" | "art" | "mime_type" | "has_stored_file" | "file_deleted_at"
> & Partial<Pick<DocumentItem, "lead_id" | "patient_id">>;

const LEAD_INTAKE_PACKAGE_MEMBERS: ReadonlySet<string> = new Set([
  "framework_contract",
  "single_order",
  "order_cost_estimate",
  "lead_self_disclosure",
  "confidentiality_release",
  "privacy_consents",
  "consent_data_release_child",
  "consent_data_release_single",
]);

export function inLeadIntakeSigningPackage(
  document: Pick<DocumentItem, "generated_template_id"> & Partial<Pick<DocumentItem, "lead_id" | "patient_id">>,
): boolean {
  const templateId = document.generated_template_id?.trim().toLowerCase();
  return Boolean(templateId && document.lead_id && !document.patient_id && LEAD_INTAKE_PACKAGE_MEMBERS.has(templateId));
}

export { documentSignedFor, signatureNeedsProof } from "@/pages/documents/model/signature-proof";

export type LeadConsentFormTemplate = "privacy_consents" | "consent_data_release_child" | "consent_data_release_single";

export function leadConsentFormTemplate(
  minor: boolean,
  custody: "joint" | "sole_parent" | "guardian" | null | undefined,
): LeadConsentFormTemplate {
  if (!minor) return "privacy_consents";
  return custody === "sole_parent" || custody === "guardian"
    ? "consent_data_release_single"
    : "consent_data_release_child";
}

const LEAD_CONSENT_FORM_TEMPLATES: ReadonlySet<string> = new Set<LeadConsentFormTemplate>([
  "privacy_consents",
  "consent_data_release_child",
  "consent_data_release_single",
]);

export function isMedicalUpload(document: Pick<DocumentItem, "art" | "category">): boolean {
  return document.art?.trim().toLowerCase() === "patient_medical_upload"
    || document.category?.trim().toLowerCase() === "medical";
}

export function isReplaceableFormVersion(
  document: Pick<DocumentItem, "generated_template_id">,
  templateId: string,
): boolean {
  return Boolean(document.generated_template_id?.trim())
    && versionsSameForm(document.generated_template_id, templateId);
}

export function versionsSameForm(documentTemplateId: string | null | undefined, templateId: string): boolean {
  if (!documentTemplateId) return true;
  if (documentTemplateId === templateId) return true;
  return LEAD_CONSENT_FORM_TEMPLATES.has(documentTemplateId) && LEAD_CONSENT_FORM_TEMPLATES.has(templateId);
}

type OrderSignatureDocument = Pick<DocumentItem, "id" | "signed_at" | "is_latest_version" | "created_at">;

export type OrderClientSignatureState<T extends OrderSignatureDocument = OrderSignatureDocument> = {
  needsDocument: boolean;
  documentToSign: T | null;
  manualOnly: boolean;
};

export function orderClientSignatureState<T extends OrderSignatureDocument>(
  orderDocuments: readonly T[],
  signedPatient: boolean,
): OrderClientSignatureState<T> {
  const current = orderDocuments
    .filter((document) => document.is_latest_version)
    .sort((left, right) => (right.created_at ?? "").localeCompare(left.created_at ?? ""));
  const signedByDocument = orderDocuments.some((document) => Boolean(document.signed_at));
  const manualOnly = signedPatient && !signedByDocument;
  const unsigned = current.find((document) => !document.signed_at) ?? null;
  return {
    needsDocument: current.length === 0,
    documentToSign: !signedPatient || manualOnly ? unsigned : null,
    manualOnly,
  };
}

export function signedDocumentsRowState(
  documents: readonly Pick<DocumentItem, "signed_at" | "is_latest_version" | "status">[],
): "signed" | "current" | "missing" {
  const current = documents.filter((document) => document.is_latest_version && document.status !== "archived");
  if (current.length === 0) return "missing";
  return current.every((document) => Boolean(document.signed_at)) ? "signed" : "current";
}

export function canSignWizardDocument(document: SigningDocument): boolean {
  if (!document.has_stored_file || document.file_deleted_at) return false;
  if (document.mime_type?.split(";", 1)[0]?.trim().toLowerCase() !== "application/pdf") return false;

  const templateId = document.generated_template_id?.trim().toLowerCase();
  if (inLeadIntakeSigningPackage(document)) return false;
  if (templateId) return SIGNABLE_DOCUMENT_TYPES.has(templateId);

  const art = document.art.trim().toLowerCase();
  if (SIGNABLE_DOCUMENT_TYPES.has(art)) return true;
  if (["identity", "privacy_information", "cost_estimate"].includes(art)) return false;

  return ["confidentiality_release", "dsgvo", "framework_contract"].includes(
    document.compliance_kind?.trim().toLowerCase() ?? "",
  );
}

function errorCodes(error: ApiRequestError): unknown[] {
  return [error.body?.code, error.body?.error, error.code];
}

export function shouldReloadDocumentsAfterGenerationError(error: unknown): boolean {
  if (!(error instanceof ApiRequestError)) return true;
  if (errorCodes(error).includes("document_version_exists")) return true;
  return error.status === undefined || error.status === 0 || error.status >= 500;
}

export function documentVersionExistsErrorText(error: unknown, tx: (ru: string, de: string) => string): string | null {
  if (!(error instanceof ApiRequestError) || !errorCodes(error).includes("document_version_exists")) return null;
  return tx(
    "Этот документ уже создан — список обновлён. Чтобы изменить его, создайте новую версию.",
    "Dieses Dokument ist bereits erstellt – die Liste wurde aktualisiert. Für Änderungen eine neue Version erstellen.",
  );
}
