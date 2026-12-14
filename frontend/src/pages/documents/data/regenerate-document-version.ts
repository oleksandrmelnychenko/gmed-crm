import { ApiRequestError, apiFetch, clearApiCache } from "@/lib/api";
import type { DocumentItem, TemplateCatalogResponse } from "../model/types";
import { buildGenerateDocumentPayload, templateForDocument } from "../model/document-model";
import { isOutdatedCurrentVersion, oneClickReplacementForm, regeneratesInOneClick } from "../model/outdated-document-version";
import { needsValidityAttention } from "../model/document-validity";
import { generateDocument } from "./document-api";

export type RegeneratedDocument =
  | { kind: "created"; id: string; title: string; previousId: string }
  | { kind: "needs_form"; previousId: string };

export class RegenerateDocumentError extends Error {
  readonly code: "not_outdated" | "no_template";
  constructor(code: "not_outdated" | "no_template", message: string) {
    super(message);
    this.code = code;
  }
}

export async function regenerateOutdatedDocument(
  documentId: string,
  reason: "outdated" | "expired" | "consent_changed" = "outdated",
): Promise<RegeneratedDocument> {
  const [document, catalog] = await Promise.all([
    apiFetch<DocumentItem>(`/documents/${documentId}`, { forceFresh: true }),
    apiFetch<TemplateCatalogResponse>("/documents/templates", { cacheTtlMs: 300_000 }),
  ]);
  const renewable = reason === "consent_changed"
    ? document.is_latest_version !== false && document.status !== "archived"
    : reason === "expired" ? needsValidityAttention(document) : isOutdatedCurrentVersion(document);
  if (!renewable) {
    throw new RegenerateDocumentError("not_outdated", "document_not_outdated");
  }
  const template = templateForDocument(catalog.templates, document);
  if (!template || !document.patient_id) {
    throw new RegenerateDocumentError("no_template", "document_template_missing");
  }
  if (!regeneratesInOneClick(template.id)) return { kind: "needs_form", previousId: document.id };
  const form = oneClickReplacementForm(document, template);
  const patients = document.patient_name
    ? [{ id: document.patient_id, patient_id: "", first_name: document.patient_name }]
    : [];
  const created = await generateDocument(buildGenerateDocumentPayload({ template, form, patients }));
  clearApiCache("/documents");
  clearApiCache("/patients");
  return {
    kind: "created",
    id: created.id,
    title: created.original_filename || created.auto_name || template.label,
    previousId: document.id,
  };
}

export async function extendEstimateValidity(documentId: string, validUntil: string): Promise<RegeneratedDocument> {
  try {
    await apiFetch<unknown>(`/documents/${documentId}/extend-quote-validity`, {
      method: "POST",
      body: JSON.stringify({ valid_until: validUntil }),
    });
  } catch (error) {
    const code = error instanceof ApiRequestError
      ? (error.body as { error?: string } | null | undefined)?.error ?? error.code
      : undefined;
    if (code !== "estimate_quote_not_current") throw error;
  }
  clearApiCache("/quotes");
  clearApiCache("/orders");
  return regenerateOutdatedDocument(documentId, "expired");
}
