import { appDateKey } from "@/lib/app-time-zone";
import type { DocumentItem, DocumentTemplate, GenerateFormState } from "./types";
import { resolveGeneratedDocumentAccessCategory } from "./document-model";

type VersionState = {
  terms_current?: boolean | null;
  status?: string | null;
  is_latest_version?: boolean | null;
};

export function isOutdatedCurrentVersion(document: VersionState): boolean {
  return document.terms_current === false
    && document.is_latest_version !== false
    && document.status !== "archived";
}

export function outdatedDocumentIds(documents: ReadonlyArray<VersionState & { id: string }>): string[] {
  return documents.filter(isOutdatedCurrentVersion).map((document) => document.id);
}

const ONE_CLICK_TEMPLATES = new Set([
  "single_order", "order_cost_estimate", "framework_contract",
  "privacy_consents", "consent_data_release_child", "consent_data_release_single",
]);

export function regeneratesInOneClick(templateId: string | null | undefined): boolean {
  return ONE_CLICK_TEMPLATES.has(templateId ?? "");
}

const KEPT_BINDING_KEYS = ["party_sign_place", "party_city", "agency_sign_place", "cost_threshold"];

function keptBindings(persisted: Record<string, unknown> | null | undefined): Record<string, string> {
  const kept: Record<string, string> = {};
  for (const key of KEPT_BINDING_KEYS) {
    const value = persisted?.[key];
    if (typeof value === "string" && value.trim()) kept[key] = value.trim();
    else if (typeof value === "number") kept[key] = String(value);
  }
  return kept;
}

export function oneClickReplacementForm(
  document: DocumentItem,
  template: DocumentTemplate,
): GenerateFormState {
  const language = template.supported_languages.includes(document.document_language ?? "")
    ? (document.document_language as string)
    : template.supported_languages[0] ?? "de";
  return {
    templateId: template.id,
    patientId: document.patient_id ?? "",
    orderId: document.order_id ?? "",
    appointmentId: document.appointment_id ?? "",
    replaceDocumentId: document.id,
    autoName: "",
    status: document.status === "draft" ? "draft" : "active",
    visibility: (document.visibility as GenerateFormState["visibility"]) ?? template.default_visibility,
    language,
    titleOverride: "",
    introduction: "",
    closingNote: "",
    klinik: document.klinik ?? "",
    ursprung: "",
    documentDirection: "outgoing",
    documentVariant: "original",
    documentLanguage: language,
    accessCategory: (document.access_category as GenerateFormState["accessCategory"])
      ?? resolveGeneratedDocumentAccessCategory(template, "patient"),
    documentDate: appDateKey(),
    sourcePerson: document.source_person ?? "",
    sourceInstitution: document.source_institution ?? "GMED",
    addresseePerson: "",
    addresseeInstitution: "",
    financialStatus: "",
    paymentDueDate: "",
    paymentDate: "",
    paymentMethod: "",
    notes: "",
    textBlockKeys: [],
    manualText: "",
    manualTextDirty: false,
    bindings: keptBindings(document.generated_bindings),
  };
}
