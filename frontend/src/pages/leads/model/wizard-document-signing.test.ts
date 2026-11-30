import { describe, expect, it } from "vitest";
import { ApiRequestError } from "@/lib/api";
import {
  canSignWizardDocument,
  documentSignedFor,
  documentVersionExistsErrorText,
  isMedicalUpload,
  isReplaceableFormVersion,
  leadConsentFormTemplate,
  orderClientSignatureState,
  shouldReloadDocumentsAfterGenerationError,
  signatureNeedsProof,
  versionsSameForm,
} from "./wizard-document-signing";

// DEV 2026-10-24: after a network error "Создать документ" made a second v1.
describe("a failed document generation", () => {
  const refusal = (status: number, code: string) => new ApiRequestError("x", { status, code, body: { code } });
  const ru = (text: string) => text;
  it("reloads the list when the document may have been stored", () => {
    expect(shouldReloadDocumentsAfterGenerationError(new TypeError("Failed to fetch"))).toBe(true);
    expect(shouldReloadDocumentsAfterGenerationError(new ApiRequestError("x", {}))).toBe(true);
    expect(shouldReloadDocumentsAfterGenerationError(refusal(502, "bad_gateway"))).toBe(true);
    expect(shouldReloadDocumentsAfterGenerationError(refusal(409, "document_version_exists"))).toBe(true);
    // A refusal before anything was stored: nothing to reload.
    expect(shouldReloadDocumentsAfterGenerationError(refusal(422, "minor_consent_form_required"))).toBe(false);
    expect(shouldReloadDocumentsAfterGenerationError(refusal(409, "lead_request_not_sent"))).toBe(false);
  });

  it("says that the form exists and a new version changes it", () => {
    expect(documentVersionExistsErrorText(refusal(409, "document_version_exists"), ru)).toContain("создайте новую версию");
    expect(documentVersionExistsErrorText(refusal(409, "lead_request_not_sent"), ru)).toBeNull();
    expect(documentVersionExistsErrorText(new Error("x"), ru)).toBeNull();
  });
});

describe("the consent form the wizard creates (QA 2026-10-12, A2-06)", () => {
  it("creates the adult form for an adult whatever the custody says", () => {
    expect(leadConsentFormTemplate(false, null)).toBe("privacy_consents");
    expect(leadConsentFormTemplate(false, "sole_parent")).toBe("privacy_consents");
  });
  it("versions the consent form across its variants instead of adding a second one (round 3)", () => {
    expect(versionsSameForm("consent_data_release_child", "consent_data_release_single")).toBe(true);
    expect(versionsSameForm("privacy_consents", "consent_data_release_child")).toBe(true);
    expect(versionsSameForm("consent_data_release_single", "consent_data_release_single")).toBe(true);
    expect(versionsSameForm(null, "consent_data_release_child")).toBe(true);
    expect(versionsSameForm("confidentiality_release", "consent_data_release_child")).toBe(false);
    expect(versionsSameForm("privacy_consents", "enhanced_due_diligence")).toBe(false);
    expect(versionsSameForm("enhanced_due_diligence", "enhanced_due_diligence")).toBe(true);
  });
  it("creates the child's form for a minor, signed by the parents or the guardian", () => {
    expect(leadConsentFormTemplate(true, null)).toBe("consent_data_release_child");
    expect(leadConsentFormTemplate(true, undefined)).toBe("consent_data_release_child");
    expect(leadConsentFormTemplate(true, "joint")).toBe("consent_data_release_child");
    expect(leadConsentFormTemplate(true, "sole_parent")).toBe("consent_data_release_single");
    expect(leadConsentFormTemplate(true, "guardian")).toBe("consent_data_release_single");
  });
});


// Owner decision 2026-10-12 (QA C2-14): the client's signature of the order
// counts only with the signed order document, never by one click.
describe("client signature of the single order", () => {
  const order = (id: string, created_at: string, extra: { signed_at?: string | null; is_latest_version?: boolean } = {}) => ({
    id, created_at, signed_at: null as string | null, is_latest_version: true, ...extra,
  });

  it("asks for the order document first", () => {
    expect(orderClientSignatureState([], false)).toEqual({ needsDocument: true, documentToSign: null, manualOnly: false });
  });

  it("offers the scan of the newest unsigned order document", () => {
    const old = order("old", "2026-10-01T09:00:00Z", { is_latest_version: false });
    const current = order("current", "2026-10-12T09:00:00Z");
    const state = orderClientSignatureState([old, current], false);
    expect(state.needsDocument).toBe(false);
    expect(state.documentToSign?.id).toBe("current");
    expect(state.manualOnly).toBe(false);
  });

  it("shows a signature recorded by the signed document without any action", () => {
    const signed = order("signed", "2026-10-12T10:00:00Z", { signed_at: "2026-10-12T10:00:00Z" });
    const original = order("original", "2026-10-12T09:00:00Z", { is_latest_version: false });
    expect(orderClientSignatureState([original, signed], true)).toEqual({ needsDocument: false, documentToSign: null, manualOnly: false });
  });

  it("flags an order marked signed by hand before the rule and still offers the scan", () => {
    const current = order("current", "2026-10-12T09:00:00Z");
    const state = orderClientSignatureState([current], true);
    expect(state.manualOnly).toBe(true);
    expect(state.documentToSign?.id).toBe("current");
  });
});

const pdf = {
  generated_template_id: null as string | null,
  compliance_kind: null as string | null,
  art: "other", mime_type: "application/pdf", has_stored_file: true, file_deleted_at: null as string | null,
};

describe("electronic signing in the lead wizard", () => {
  it.each([
    "confidentiality_release", "framework_contract", "single_order", "order_cost_estimate", "enhanced_due_diligence",
  ])("keeps the action for %s", generated_template_id => {
    expect(canSignWizardDocument({ ...pdf, generated_template_id })).toBe(true);
  });
  it.each([
    "identity", "privacy_information", "cost_estimate", "medical_report", "medication_plan", "free_document",
  ])("hides the action for %s, even with stale consent metadata", generated_template_id => {
    expect(canSignWizardDocument({ ...pdf, generated_template_id, compliance_kind: "dsgvo" })).toBe(false);
  });
  it.each(["consent_data_release_child", "consent_data_release_single"])("supports the %s data consent variant", generated_template_id => {
    expect(canSignWizardDocument({ ...pdf, generated_template_id })).toBe(true);
  });
  it("signs the order and the release inside the contract package during lead intake", () => {
    const intake = { lead_id: "lead", patient_id: null };
    expect(canSignWizardDocument({ ...pdf, ...intake, generated_template_id: "framework_contract" })).toBe(false);
    expect(canSignWizardDocument({ ...pdf, ...intake, generated_template_id: "order_cost_estimate" })).toBe(false);
    expect(canSignWizardDocument({ ...pdf, ...intake, generated_template_id: "enhanced_due_diligence" })).toBe(true);
    expect(canSignWizardDocument({ ...pdf, ...intake, generated_template_id: "single_order" })).toBe(false);
    expect(canSignWizardDocument({ ...pdf, ...intake, generated_template_id: "confidentiality_release" })).toBe(false);
    // The lead's patient form travels in the same invitation.
    expect(canSignWizardDocument({ ...pdf, ...intake, generated_template_id: "lead_self_disclosure" })).toBe(false);
    expect(canSignWizardDocument({ ...pdf, lead_id: "lead", patient_id: "patient", generated_template_id: "lead_self_disclosure" })).toBe(true);
    // An existing patient still signs a new order on its own.
    expect(canSignWizardDocument({ ...pdf, lead_id: "lead", patient_id: "patient", generated_template_id: "single_order" })).toBe(true);
  });
  it("sends the generated adult privacy consent only inside the confidentiality package", () => {
    expect(canSignWizardDocument({ ...pdf, generated_template_id: "privacy_consents" })).toBe(false);
  });
  it("recognizes explicitly classified uploads, but not an arbitrary PDF", () => {
    expect(canSignWizardDocument({ ...pdf, art: "order_cost_estimate" })).toBe(true);
    expect(canSignWizardDocument({ ...pdf, compliance_kind: "dsgvo" })).toBe(true);
    expect(canSignWizardDocument({ ...pdf, art: "privacy_information", compliance_kind: "dsgvo" })).toBe(false);
    expect(canSignWizardDocument(pdf)).toBe(false);
  });
  it("does not offer signing for images, missing files, or deleted files", () => {
    const contract = { ...pdf, generated_template_id: "framework_contract" };
    expect(canSignWizardDocument({ ...contract, mime_type: "image/png" })).toBe(false);
    expect(canSignWizardDocument({ ...contract, has_stored_file: false })).toBe(false);
    expect(canSignWizardDocument({ ...contract, file_deleted_at: "2026-09-07T12:00:00Z" })).toBe(false);
    expect(canSignWizardDocument({ ...contract, mime_type: "application/pdf; charset=binary" })).toBe(true);
  });
});

// Owner decision 2026-10-11: a generated consent, release or contract is
// signed only with proof (scan of the signed copy or QES), never by one click.
describe("signature proof", () => {
  it.each([
    ["privacy_consents", "dsgvo"],
    ["confidentiality_release", "confidentiality_release"],
    ["framework_contract", "framework_contract"],
  ])("asks for the scan of a generated %s", (generated_template_id, kind) => {
    expect(signatureNeedsProof({ generated_template_id, signed_at: null }, kind)).toBe(true);
  });

  it.each([
    ["enhanced_due_diligence", "enhanced_due_diligence"],
    ["cost_coverage_declaration", "cost_coverage_declaration"],
    // The patient form records no compliance kind; "other" does not open the one click.
    ["lead_self_disclosure", "other"],
    ["enhanced_due_diligence", "other"],
    // The single order since the owner decision of 2026-10-12 (QA C2-14).
    ["single_order", "other"],
    // The client's estimate and the payer's documents (QA 2026-10-31).
    ["order_cost_estimate", "other"],
    ["payer_self_disclosure", "other"],
    ["patient_payer_statement", "other"],
    ["payer_cost_estimate", "other"],
  ])("asks for the scan of a generated %s confirmed as %s", (generated_template_id, kind) => {
    expect(signatureNeedsProof({ generated_template_id, signed_at: null }, kind)).toBe(true);
  });

  it("keeps the one-click confirmation of uploaded scans, signed versions and other kinds", () => {
    expect(signatureNeedsProof({ generated_template_id: null, signed_at: null }, "dsgvo")).toBe(false);
    expect(signatureNeedsProof({ generated_template_id: null, signed_at: null }, "enhanced_due_diligence")).toBe(false);
    expect(signatureNeedsProof({ generated_template_id: "privacy_consents", signed_at: "2026-10-11T10:00:00Z" }, "dsgvo")).toBe(false);
    expect(signatureNeedsProof({ generated_template_id: "lead_self_disclosure", signed_at: "2026-10-11T10:00:00Z" }, "other")).toBe(false);
    expect(signatureNeedsProof({ generated_template_id: "gwg_identification", signed_at: null }, "other")).toBe(false);
    expect(signatureNeedsProof({ generated_template_id: null, signed_at: null }, "identity")).toBe(false);
  });

  // QA 2026-11-13 F-x7: the payer's GwG sheet needs the scan like the EDD sheet.
  it("asks for the scan of the payer's GwG sheet, not of the patient's", () => {
    const sheet = (bindings: Record<string, unknown>) => ({
      generated_template_id: "gwg_identification",
      signed_at: null,
      generated_bindings: { gwg_identification: bindings },
    });
    expect(signatureNeedsProof(sheet({ subject: "payer" }), "other")).toBe(true);
    expect(signatureNeedsProof(sheet({ subject: "payer", form: "legal_entity" }), "other")).toBe(true);
    expect(signatureNeedsProof(sheet({ subject: "contract_partner" }), "other")).toBe(false);
    expect(signatureNeedsProof({ ...sheet({ subject: "payer" }), signed_at: "2026-11-12T10:00:00Z" }, "other")).toBe(false);
  });

  it("shows a paper-signed patient form as signed although it records no kind", () => {
    const signed = { signed_at: "2026-10-12T09:00:00Z", compliance_kind: null };
    expect(documentSignedFor(signed, "other")).toBe(true);
    expect(documentSignedFor(signed, "enhanced_due_diligence")).toBe(false);
    expect(documentSignedFor({ ...signed, compliance_kind: "enhanced_due_diligence" }, "enhanced_due_diligence")).toBe(true);
    expect(documentSignedFor({ signed_at: null, compliance_kind: "other" }, "other")).toBe(false);
    expect(documentSignedFor(signed, null)).toBe(false);
  });
});

describe("client uploads are never a form version", () => {
  it("does not take a client's medical upload for a form by its file name", () => {
    expect(isMedicalUpload({ art: "patient_medical_upload", category: "medical" })).toBe(true);
    expect(isMedicalUpload({ art: "other", category: "medical" })).toBe(true);
    expect(isMedicalUpload({ art: "dsgvo", category: "compliance" })).toBe(false);
    expect(isMedicalUpload({ art: "identity", category: null })).toBe(false);
  });

  it("replaces only a generated version of the same form", () => {
    expect(isReplaceableFormVersion({ generated_template_id: "privacy_consents" }, "privacy_consents")).toBe(true);
    expect(isReplaceableFormVersion({ generated_template_id: "consent_data_release_child" }, "privacy_consents")).toBe(true);
    // An uploaded scan or file has no template: the server refuses to replace it.
    expect(isReplaceableFormVersion({ generated_template_id: null }, "privacy_consents")).toBe(false);
    expect(isReplaceableFormVersion({ generated_template_id: "" }, "privacy_consents")).toBe(false);
    expect(isReplaceableFormVersion({ generated_template_id: "privacy_information" }, "privacy_consents")).toBe(false);
  });
});
