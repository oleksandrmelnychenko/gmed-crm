export type AssetOriginEvidence = {
  documentId: string;
  filename: string;
};

export const AML_ASSET_ORIGIN_EVIDENCE_ART = "aml_asset_origin_evidence";

export const MAX_ASSET_ORIGIN_EVIDENCE = 20;

export function parseAssetOriginEvidence(value: unknown): AssetOriginEvidence[] {
  let source = value;
  if (typeof source === "string") {
    if (!source.trim()) return [];
    try {
      source = JSON.parse(source);
    } catch {
      return [];
    }
  }
  if (!Array.isArray(source)) return [];
  const seen = new Set<string>();
  const items: AssetOriginEvidence[] = [];
  for (const entry of source) {
    if (!entry || typeof entry !== "object") continue;
    const record = entry as Record<string, unknown>;
    const documentId = typeof record.documentId === "string" ? record.documentId.trim() : "";
    if (!documentId || seen.has(documentId)) continue;
    seen.add(documentId);
    items.push({ documentId, filename: typeof record.filename === "string" ? record.filename : "" });
  }
  return items;
}

export function serializeAssetOriginEvidence(items: AssetOriginEvidence[]): string {
  return items.length > 0 ? JSON.stringify(items) : "";
}

export const MAX_ASSET_ORIGIN_EVIDENCE_FILE_SIZE = 25 * 1024 * 1024;

export type AssetOriginEvidenceSubject = {
  patientId?: string | null;
  leadId?: string | null;
};

export function assetOriginEvidenceUploadForm(
  file: File,
  subject: AssetOriginEvidenceSubject,
): FormData | null {
  const patientId = subject.patientId?.trim() ?? "";
  const leadId = subject.leadId?.trim() ?? "";
  if (!patientId && !leadId) return null;
  const form = new FormData();
  if (patientId) form.set("patient_id", patientId);
  else form.set("lead_id", leadId);
  form.set("file", file);
  form.set("auto_name", `Herkunftsnachweis (GwG) · ${file.name}`);
  form.set("art", AML_ASSET_ORIGIN_EVIDENCE_ART);
  form.set("category", "compliance_aml");
  form.set("status", "active");
  form.set("visibility", "internal");
  form.set("document_direction", "incoming");
  return form;
}
