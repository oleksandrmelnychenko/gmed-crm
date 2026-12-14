import { apiFetch, apiFetchFile } from "@/lib/api";

export type ImportedTemplateStatus = "draft" | "active" | "disabled";

export type ImportedTemplate = {
  id: string;
  public_id: string;
  family_id: string;
  version_number: number;
  label: string;
  description: string | null;
  language: string;
  status: ImportedTemplateStatus;
  source_filename: string | null;
  created_at: string | null;
  activated_at: string | null;
  disabled_at: string | null;
  created_by_name: string | null;
  activated_by_name: string | null;
  body: string;
  preview_text: string;
  used_variables: string[];
  unknown_variables: string[];
  unclosed_variable: boolean;
  can_activate: boolean;
  exact_layout?: boolean;
};

export type ImportedTemplateVariable = { key: string; sample: string };

export type ImportedTemplatesResponse = {
  templates: ImportedTemplate[];
  variables: ImportedTemplateVariable[];
  max_file_bytes: number;
  max_body_chars: number;
  exact_layout_available?: boolean;
};

const BASE = "/documents/template-imports";

export function fetchImportedTemplates() {
  return apiFetch<ImportedTemplatesResponse>(BASE, { cache: "no-store" });
}

export function importTemplateFile(input: {
  file: File;
  label: string;
  description: string;
  language: string;
  familyId?: string | null;
}) {
  const formData = new FormData();
  formData.append("label", input.label.trim());
  formData.append("description", input.description.trim());
  formData.append("language", input.language);
  if (input.familyId) formData.append("family_id", input.familyId);
  formData.append("file", input.file);
  return apiFetch<{ template: ImportedTemplate }>(BASE, {
    method: "POST",
    body: formData,
    timeoutMs: 120_000,
  });
}

export function updateImportedTemplate(
  id: string,
  payload: { label?: string; description?: string; language?: string; body?: string },
) {
  return apiFetch<{ template: ImportedTemplate }>(`${BASE}/${id}/update`, {
    method: "POST",
    body: JSON.stringify(payload),
  });
}

export function activateImportedTemplate(id: string) {
  return apiFetch<{ template: ImportedTemplate }>(`${BASE}/${id}/activate`, {
    method: "POST",
  });
}

export function disableImportedTemplate(id: string) {
  return apiFetch<{ template: ImportedTemplate }>(`${BASE}/${id}/disable`, {
    method: "POST",
  });
}

export async function fetchImportedTemplatePreviewPdf(id: string) {
  const { blob } = await apiFetchFile(`${BASE}/${id}/preview`, { cache: "no-store" });
  return blob.arrayBuffer();
}

export const TEMPLATE_IMPORT_ACCEPT =
  ".docx,.txt,application/vnd.openxmlformats-officedocument.wordprocessingml.document,text/plain";

export function isTemplateImportFileName(name: string) {
  return /\.(docx|txt)$/i.test(name.trim());
}

export function templateLabelFromFileName(name: string) {
  return name.trim().replace(/\.[^.]+$/, "").replace(/[_]+/g, " ").trim();
}

export type TemplateLine = {
  kind: "heading" | "center" | "right" | "plain";
  bold: boolean;
  text: string;
};

export function parseTemplateLine(raw: string): TemplateLine {
  const line = raw.trim();
  let kind: TemplateLine["kind"] = "plain";
  let rest = line;
  if (line.startsWith("# ")) [kind, rest] = ["heading", line.slice(2)];
  else if (line.startsWith(">< ")) [kind, rest] = ["center", line.slice(3)];
  else if (line.startsWith(">> ")) [kind, rest] = ["right", line.slice(3)];
  rest = rest.trim();
  const inner =
    rest.length > 4 && rest.startsWith("**") && rest.endsWith("**")
      ? rest.slice(2, -2).trim()
      : "";
  return {
    kind,
    bold: Boolean(inner) || kind === "heading",
    text: inner || rest,
  };
}
