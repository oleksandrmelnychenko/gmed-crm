import type {
  AppointmentOption,
  CategoryOption,
  DocumentAccessCategory,
  DocumentItem,
  DocumentStatus,
  DocumentTemplate,
  DocumentVisibility,
  EditFormState,
  FiltersState,
  GenerateFormState,
  PatientOption,
  TemplateTextBlock,
  UploadFormState,
} from "./types";
import { specialtyOfCategory } from "./medical-specialty";
import { appDateKey, appWallClock } from "@/lib/app-time-zone";
import { formatUnknownValue, type Lang, type Translations } from "@/lib/i18n";
import { actorRole, hasCapability, type Actor } from "@/lib/permissions";
import {
  DOCUMENT_BINDING_FIELDS,
  buildBindingsPayload,
  documentBindingFieldLabel,
  isDesignedAgencyDocumentTemplate,
  isImportedAgencyTemplateId,
} from "./document-bindings";
import { localizeTextBlock } from "./text-block-labels";

export const STATUS_OPTIONS: DocumentStatus[] = ["draft", "active", "archived"];
export const VISIBILITY_OPTIONS: DocumentVisibility[] = [
  "internal",
  "released_internal",
  "released_external",
  "patient_visible",
];

const ORDER_CONTEXT_REQUIRED_TEMPLATE_IDS = new Set([
  "single_order",
  "order_cost_estimate",
  // The payer's copy of the order's cost estimate (phase 3b).
  "payer_cost_estimate",
  // The Kostenübernahmeerklärung covers one Einzelauftrag; without an order
  // it was saved blank (QA 2026-11-11 L9).
  "cost_coverage_declaration",
]);

const ORDER_CONTEXT_SUPPORTED_TEMPLATE_IDS = new Set([
  "free_text_document",
  "treatment_plan",
  "framework_contract",
  "visa_invitation_letter",
  "single_order",
  "order_cost_estimate",
  "payer_cost_estimate",
  "cost_coverage_declaration",
  "cost_estimate",
  "appointment_confirmation",
  "enhanced_due_diligence",
]);

const APPOINTMENT_CONTEXT_SUPPORTED_TEMPLATE_IDS = new Set([
  "free_text_document",
  "treatment_plan",
  "visa_invitation_letter",
  "single_order",
  "appointment_confirmation",
]);

/** Label of a document status (draft / active / archived), shared by every document list. */
export function formatDocumentStatusLabel(
  status: string,
  tr: Translations,
) {
  switch (status) {
    case "draft":
      return tr.documents_status_draft;
    case "active":
      return tr.documents_status_active;
    case "archived":
      return tr.documents_status_archived;
    default:
      return formatUnknownValue(status, tr);
  }
}

/**
 * Label of a document visibility level, shared by every document list.
 * `patient_visible` alone shows nothing in the portal — only an active
 * portal release does — so it reads "ready for release" until a release
 * exists (QA 2026-10-11 B-13). A draft is never released (the server refuses
 * it), so a draft meant for the patient only reads "for the patient"
 * (QA 2026-11-30 D-2).
 */
export function formatVisibilityLabel(
  visibility: string,
  tr: Translations,
  portalReleased = false,
  status?: string | null,
) {
  switch (visibility) {
    case "internal":
      return tr.documents_visibility_internal;
    case "released_internal":
      return tr.documents_visibility_released_internal;
    case "released_external":
      return tr.documents_visibility_released_external;
    case "patient_visible":
      if (portalReleased) return tr.documents_visibility_patient_released;
      return status === "draft"
        ? tr.documents_visibility_patient_draft
        : tr.documents_visibility_patient_visible;
    default:
      return formatUnknownValue(visibility, tr);
  }
}

export function documentTemplateRequiresOrder(templateId?: string | null) {
  return ORDER_CONTEXT_REQUIRED_TEMPLATE_IDS.has(templateId?.trim() ?? "");
}

export function documentTemplateSupportsOrderContext(templateId?: string | null) {
  const id = templateId?.trim() ?? "";
  return (
    id.startsWith("provider_template:") ||
    isImportedAgencyTemplateId(id) ||
    ORDER_CONTEXT_SUPPORTED_TEMPLATE_IDS.has(id)
  );
}

export function documentTemplateSupportsAppointmentContext(templateId?: string | null) {
  const id = templateId?.trim() ?? "";
  return (
    id.startsWith("provider_template:") ||
    isImportedAgencyTemplateId(id) ||
    APPOINTMENT_CONTEXT_SUPPORTED_TEMPLATE_IDS.has(id)
  );
}

export function formatBusinessDocumentNumber(documentNumber?: string | null) {
  return documentNumber?.trim().replace(/-V\d+$/i, "") ?? "";
}

/**
 * The number of one version as its PDF prints it («EW-…-000631-V03»): the
 * version tables show it, so every row names its own version (QA verify2 C S3-2).
 */
export function formatVersionDocumentNumber(documentNumber?: string | null) {
  return documentNumber?.trim() ?? "";
}

export function canManageDocuments(actor?: Actor) {
  return hasCapability(actor, "documents.manage");
}

export function canUploadDocuments(actor?: Actor) {
  return hasCapability(actor, "documents.upload");
}

export function canManageDocumentIntake(actor?: Actor) {
  return hasCapability(actor, "documents.intake");
}

/**
 * Intake queue & review of draft interpreter uploads: roles with `documents.intake`
 * plus `teamlead_interpreter`, matching backend `list_document_intake_queue` and
 * `update_document` draft review in `documents.rs`.
 */
export function canAccessDocumentIntakeQueue(actor?: Actor) {
  return (
    canManageDocumentIntake(actor) ||
    (hasCapability(actor, "documents.view") &&
      actorRole(actor) === "teamlead_interpreter")
  );
}

export function canViewDocuments(actor?: Actor) {
  return hasCapability(actor, "documents.view");
}

/** Translation requests are open to every role that may upload (server: create/update gates). */
export function canRequestTranslations(actor?: Actor) {
  return hasCapability(actor, "documents.upload");
}

// Roles the backend accepts as a translation assignee (validate_translation_assignee).
// The shared /documents/meta/staff list also returns billing/it_admin, who would be
// rejected with a 422 if offered here — so the assignee dropdown is filtered to these.
const TRANSLATION_ASSIGNEE_ROLES: readonly string[] = [
  "ceo",
  "patient_manager",
  "teamlead_interpreter",
  "interpreter",
  "concierge",
];
// A medical document goes only to someone who may open it
// (refuse_medical_paper_assignment, QA 2026-11-12 A-03).
const MEDICAL_TRANSLATION_ASSIGNEE_ROLES: readonly string[] = [
  "ceo",
  "patient_manager",
  "interpreter",
];

// The order of the team lead's translator picker: the interpreters he
// distributes to first, then the other allowed roles (QA 2026-11-13 F-x9).
const TRANSLATION_ASSIGNEE_ORDER: readonly string[] = [
  "interpreter",
  "teamlead_interpreter",
  "patient_manager",
  "ceo",
  "concierge",
];

/** Allowed translation assignees, interpreters first, each role by name. */
export function sortTranslationAssignees<T extends { role: string; name: string }>(
  members: readonly T[],
): T[] {
  const rank = (role: string) => {
    const index = TRANSLATION_ASSIGNEE_ORDER.indexOf(role);
    return index === -1 ? TRANSLATION_ASSIGNEE_ORDER.length : index;
  };
  return [...members].sort(
    (left, right) =>
      rank(left.role) - rank(right.role) ||
      left.name.trim().localeCompare(right.name.trim()),
  );
}

/** Whether a staff member of this role can be given the translation. */
export function isTranslationAssigneeRole(role: string, isMedicalDocument: boolean) {
  return (isMedicalDocument ? MEDICAL_TRANSLATION_ASSIGNEE_ROLES : TRANSLATION_ASSIGNEE_ROLES).includes(
    role,
  );
}

/**
 * Data categories a staff role may receive, the same table the server checks
 * before a share to a person (domain `access::policy::check_access`). Keys are
 * the `data_sensitivity` names the document list sends.
 */
const SHARE_ROLE_SENSITIVITIES: Record<string, readonly string[] | "all"> = {
  ceo: "all",
  ceo_assistant: "all",
  patient_manager: "all",
  patient: "all",
  teamlead_interpreter: ["General", "Patient Identity", "Internal"],
  interpreter: ["General", "Patient Identity", "Medical"],
  concierge: ["General", "Patient Identity", "Service"],
  billing: ["General", "Patient Identity", "Financial"],
  sales: ["General", "Patient Identity"],
};

/**
 * Whether the server would accept sharing this document with a person of this
 * role: the role must read the document's data category, and an interpreter
 * gets a medical document only once it is released (not `internal`).
 */
export function canShareDocumentWithRole(
  role: string,
  document: Pick<DocumentItem, "data_sensitivity" | "visibility">,
) {
  const allowed = SHARE_ROLE_SENSITIVITIES[role];
  if (!allowed) return false;
  if (allowed !== "all" && !allowed.includes(document.data_sensitivity)) return false;
  if (role === "interpreter" && document.data_sensitivity === "Medical") {
    return document.visibility !== "internal";
  }
  return true;
}

/**
 * A refused upload in the user's language instead of the server's English
 * text (QA 2026-11-12 A-05). Unknown errors keep the server text.
 */
export function formatDocumentUploadError(error: unknown, lang: Lang, fallback: string) {
  const message = error instanceof Error ? error.message : "";
  if (message.includes("Interpreter document upload requires patient-linked context")) {
    return lang === "de"
      ? "Bitte wählen Sie zuerst einen zugewiesenen Patienten aus, bevor Sie das Dokument hochladen."
      : "Выберите привязанного пациента перед загрузкой документа.";
  }
  if (message.includes("Interpreter document upload is limited to assigned patients")) {
    return lang === "de"
      ? "Dokumente können nur für zugewiesene Patienten hochgeladen werden."
      : "Загружать документы можно только для привязанных пациентов.";
  }
  if (message.includes("Concierge cannot upload medical documents")) {
    return lang === "de"
      ? "Der Concierge lädt keine medizinischen Dokumente hoch. Bitte eine nicht medizinische Kategorie wählen."
      : "Консьерж не загружает медицинские документы. Выберите немедицинскую категорию.";
  }
  if (message.includes("Insufficient permissions")) {
    return lang === "de"
      ? "Keine Berechtigung, dieses Dokument hochzuladen. Den allgemeinen Upload für Ihre Rolle gibt der CEO in den Zugriffsrechten frei."
      : "Нет прав загрузить этот документ. Общую загрузку документов для вашей роли открывает CEO в правах доступа.";
  }
  return message || fallback;
}

export function canUpdateTranslations(actor?: Actor) {
  return hasCapability(actor, "documents.upload");
}

/**
 * `GET /documents/{id}/shares` (recipients, channel, cover message) needs
 * `documents.shares.view`; the server still applies the row-level rule.
 */
export function canViewDocumentShares(actor?: Actor) {
  return hasCapability(actor, "documents.shares.view");
}

export function buildDocumentsPath(filters: FiltersState) {
  const params = new URLSearchParams();
  if (filters.search.trim()) params.set("search", filters.search.trim());
  if (filters.patientId) params.set("patient_id", filters.patientId);
  if (filters.orderId) params.set("order_id", filters.orderId);
  if (filters.appointmentId) params.set("appointment_id", filters.appointmentId);
  if (filters.status) params.set("status", filters.status);
  if (filters.visibility) params.set("visibility", filters.visibility);
  if (filters.art.trim()) params.set("art", filters.art.trim());
  if (filters.category) params.set("category", filters.category);
  if (filters.dateFrom) params.set("date_from", filters.dateFrom);
  if (filters.dateTo) params.set("date_to", filters.dateTo);
  if (filters.klinik.trim()) params.set("klinik", filters.klinik.trim());
  if (filters.ursprung.trim()) params.set("ursprung", filters.ursprung.trim());
  if (filters.documentDirection)
    params.set("document_direction", filters.documentDirection);
  if (filters.documentVariant) params.set("document_variant", filters.documentVariant);
  if (filters.accessCategory) params.set("access_category", filters.accessCategory);
  if (filters.financialStatus) params.set("financial_status", filters.financialStatus);
  if (filters.validity) params.set("validity", filters.validity);
  if (filters.signatureState) params.set("signature_state", filters.signatureState);
  if (filters.sort === "document_date") params.set("sort", "document_date");
  return params.size ? `/documents?${params.toString()}` : "/documents";
}

export function patientOptionLabel(patient: PatientOption) {
  return `${patient.patient_id} · ${[patient.first_name, patient.last_name].filter(Boolean).join(" ")}`;
}

export function patientDocumentAddresseeLabel(
  patientId: string,
  patients: PatientOption[],
) {
  const patient = patients.find((item) => item.id === patientId);
  if (!patient) return "";
  const patientName = [patient.first_name, patient.last_name]
    .map((part) => part?.trim())
    .filter(Boolean)
    .join(" ");
  return patientName || patient.patient_id || "";
}

export type StandardDocumentNameInput = {
  category?: string | null;
  /** Specialty subcategory (owner 2026-12-13): its code leads the name. */
  medicalSpecialty?: string | null;
  art?: string | null;
  isMedical?: boolean | null;
  documentDate?: string | Date | null;
  source?: string | null;
  addressee?: string | null;
};

export type StandardDocumentNameMetadataInput = Omit<
  StandardDocumentNameInput,
  "documentDate" | "source" | "addressee"
> & {
  documentDate?: string | Date | null;
  fallbackDocumentDate?: string | Date | null;
  sourcePerson?: string | null;
  sourceInstitution?: string | null;
  legacySource?: string | null;
  legacySourceInstitution?: string | null;
  addresseePerson?: string | null;
  addresseeInstitution?: string | null;
  patientAddressee?: string | null;
};

const DOCUMENT_ART_LABELS: Record<string, string> = {
  aml_asset_origin_evidence: "Herkunftsnachweis (GwG)",
  appointment_confirmation: "Terminbestätigung",
  confidentiality_release: "Schweigepflichtsentbindung",
  consent_data_release: "Einverständniserklärung",
  consent_data_release_child: "Einverständniserklärung (Kind)",
  consent_data_release_single: "Einverständniserklärung (alleiniges Sorgerecht)",
  cost_coverage_declaration: "Kostenübernahmeerklärung",
  cost_estimate: "Vorläufige Kostenkalkulation",
  enhanced_due_diligence: "Durchführung verstärkter Sorgfaltspflichten",
  framework_contract: "Rahmendienstleistungsvertrag",
  // The lead's own answers of the cabinet, signed in the lead's package.
  lead_self_disclosure: "Patientenformular – Angaben und Erklärungen",
  medication_summary: "Medikamentenübersicht",
  patient_sticker: "Patientenetikett",
  privacy_information: "Informationsblatt zum Datenschutz",
  privacy_consents: "Einverständniserklärung zur Datenübermittlung",
  order_cost_estimate: "Kostenvoranschlag zum Einzelauftrag",
  // The payer's signature package (phase 3b): generated for the payer, never the patient's.
  patient_payer_statement: "Erklärung zur Kostenübernahme durch Dritte",
  payer_cost_estimate: "Kostenvoranschlag für die zahlende Person",
  payer_self_disclosure: "Selbstauskunft der zahlenden Person",
  // Uploads of the payer on the payer link: never the patient's documents.
  payer_funds_proof: "Nachweis der Mittelherkunft",
  payer_identity: "Ausweis (Zahler/in)",
  // The self-paying patient's own proof of funds from the lead cabinet.
  self_funds_proof: "Nachweis der Mittelherkunft (Patient/in)",
  // Uploads of the lead cabinet for a person who acts for the lead.
  representative_authority: "Vertretungsnachweis",
  representative_identity: "Ausweis (Vertreter/in)",
  single_order: "Einzelauftrag",
  treatment_plan: "Untersuchungsplan",
  visa_invitation: "Einladungsschreiben (Visum)",
  visa_invitation_letter: "Einladungsschreiben (Visum)",
  // Uploads: German names instead of the humanised English codes
  // («DOK-Uploaded Document vom …», QA 2026-11-16 S3-2).
  uploaded_document: "Dokument",
  document: "Dokument",
  identity: "Ausweisdokument",
  passport_scan: "Reisepass",
  passport: "Reisepass",
  personal_passport: "Reisepass",
  id_card: "Personalausweis",
  residence_permit: "Aufenthaltstitel",
  personal_residence_permit: "Aufenthaltstitel",
  arztbrief: "Arztbrief",
  befund: "Befund",
  medical_report: "Arztbericht",
  medical_document: "Medizinisches Dokument",
  pathology_report: "Pathologiebefund",
  imaging_report: "Bildgebungsbefund",
  followup_plan: "Nachsorgeplan",
  insurance_document: "Versicherungsunterlage",
  insurance_guarantee: "Kostenzusage der Versicherung",
  invoice_document: "Rechnung",
  payment_proof: "Zahlungsnachweis",
  dsgvo: "Datenschutzerklärung (DSGVO)",
  translated_document: "Übersetzung",
  patient_upload: "Upload des Patienten",
};

/** Types of identity documents: their standard name starts with PERS. */
const IDENTITY_DOCUMENT_ARTS = new Set([
  "identity",
  "passport_scan",
  "passport",
  "personal_passport",
  "id_card",
  "residence_permit",
  "personal_residence_permit",
]);

/**
 * Uploads of a person other than the patient: the payer on the payer link
 * (source "payer"), a legal representative in the lead cabinet. Their
 * category is "identity" or "administrative" like the patient's own files,
 * so lists name the person and the art instead.
 */
export type DocumentPartyUpload = "payer" | "representative";

const PARTY_UPLOAD_ARTS: Record<string, DocumentPartyUpload> = {
  payer_identity: "payer",
  payer_funds_proof: "payer",
  representative_identity: "representative",
  representative_authority: "representative",
};

/** Whose upload a document is, when it is a payer's or a representative's; null otherwise. */
export function documentPartyUpload(
  document: { art?: string | null; source_person?: string | null },
): DocumentPartyUpload | null {
  const art = document.art?.trim().toLowerCase() ?? "";
  if (Object.hasOwn(PARTY_UPLOAD_ARTS, art)) return PARTY_UPLOAD_ARTS[art] ?? null;
  return document.source_person?.trim().toLowerCase() === "payer" ? "payer" : null;
}

/** The type of such an upload from the art labels ("Ausweis (Zahler/in)", …); null for other documents. */
export function documentPartyUploadTypeLabel(art: string | null | undefined): string | null {
  const key = art?.trim().toLowerCase() ?? "";
  return Object.hasOwn(PARTY_UPLOAD_ARTS, key) ? DOCUMENT_ART_LABELS[key] ?? null : null;
}

const MEDICAL_DOCUMENT_CATEGORY_CODES: Record<string, string> = {
  medical_gastro: "GASTRO",
  medical_onko: "ONKO",
  medical_kardio: "KARDIO",
  medical_kardch: "KARDCH",
  medical_derma: "DERMA",
  medical_dermch: "DERMCH",
  medical_radiology: "RAD",
  medical_lab: "LAB",
  medical_patho_histo: "HISTO/PATHO",
  medical_neuro: "NEURO",
  medical_neurch: "NEURCH",
  medical_chir: "CHIR",
  medical_gyn: "GYN",
  medical_gynch: "GYNCH",
  medical_auge: "AUGE",
  medical_augch: "AUGCH",
  medical_hamat: "HÄMAT",
  medical_uro: "URO",
  medical_uroch: "UROCH",
  medical_schlaf: "SCHLAF",
  medical_endo: "ENDO",
  medical_endoch: "ENDOCH",
  medical_vask: "VASK",
  medical_orthol: "ORTHOL",
  medical_unfal: "UNFAL",
  medical_mkg: "MKG",
  medical_dent: "DENT",
  medical_kfo: "KFO",
  medical_plastchir: "PLASTCHIR",
  medical_pad: "PÄD",
  medical_physio_reha: "PHYSIO/REHA",
  medical_hno: "HNO",
  medical_infekt: "INFEKT",
  medical_ana: "ANA",
  medical_nephro: "NEPHRO",
  medical_psych: "PSYCH",
  medical_pneumo_resp: "PNEUMO/RESP",
  medical_prokto: "PROKTO",
  medical_rheum: "RHEUM",
  medical_ger: "GER",
  medical_allmed: "ALLMED",
};

function normalizeDocumentLookup(value?: string | null) {
  return (value ?? "")
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase();
}

export function compactDocumentParty(...parts: Array<string | null | undefined>) {
  const seen = new Set<string>();
  return parts
    .map((part) => part?.trim())
    .filter((part): part is string => Boolean(part))
    .filter((part) => {
      const key = part.toLowerCase();
      if (seen.has(key)) return false;
      seen.add(key);
      return true;
    })
    .join(", ");
}

function cleanDocumentNamePart(value?: string | null) {
  return (value ?? "")
    .replace(/\s+/g, " ")
    .replace(/\s*-\s*/g, "-")
    .trim();
}

function formatDocumentDate(value?: string | Date | null) {
  if (!value) return "";
  if (value instanceof Date) {
    if (Number.isNaN(value.getTime())) return "";
    const { year, month, day } = appWallClock(value);
    return [
      String(day).padStart(2, "0"),
      String(month).padStart(2, "0"),
      String(year).padStart(4, "0"),
    ].join(".");
  }
  const trimmed = value.trim();
  if (!trimmed) return "";
  const isoMatch = trimmed.match(/^(\d{4})-(\d{2})-(\d{2})/);
  if (isoMatch) return `${isoMatch[3]}.${isoMatch[2]}.${isoMatch[1]}`;
  const localMatch = trimmed.match(/^(\d{1,2})[./-](\d{1,2})[./-](\d{2,4})/);
  if (localMatch) {
    const year =
      localMatch[3].length === 2 ? `20${localMatch[3]}` : localMatch[3];
    return `${localMatch[1].padStart(2, "0")}.${localMatch[2].padStart(2, "0")}.${year}`;
  }
  const parsed = new Date(trimmed);
  if (Number.isNaN(parsed.getTime())) return "";
  return formatDocumentDate(parsed);
}

function medicalDocumentCode(input: StandardDocumentNameInput) {
  const specialtyCode = MEDICAL_DOCUMENT_CATEGORY_CODES[
    input.medicalSpecialty?.trim().toLowerCase() ?? ""
  ];
  if (specialtyCode) return specialtyCode;
  const categoryCode = MEDICAL_DOCUMENT_CATEGORY_CODES[
    input.category?.trim().toLowerCase() ?? ""
  ];
  if (categoryCode) return categoryCode;

  const haystack = normalizeDocumentLookup(
    [input.category, input.art, input.source].filter(Boolean).join(" "),
  );
  if (haystack.match(/\b(kardio|cardio|kardiol|cardiol|herz)/)) {
    return "KARDIO";
  }
  if (haystack.match(/\b(gastro|gastroenterolog|magen|darm)\b/)) {
    return "GASTRO";
  }
  if (haystack.match(/\b(uro|urolog)\b/)) return "URO";
  if (haystack.match(/\b(lab|labor|laborergebnis|laboranalyse)\b/)) return "LAB";
  if (haystack.match(/\b(patho|patholog|histo|histolog)\b/)) {
    return "PATHO-HISTO";
  }
  if (haystack.match(/\b(radio|radiolog|sono|sonographie|ct|mrt|rontgen|pet)\b/)) {
    return "RAD";
  }
  return "MED";
}

function standardDocumentCategoryCode(input: StandardDocumentNameInput) {
  const category = normalizeDocumentLookup(input.category);
  const art = normalizeDocumentLookup(input.art);
  if (
    input.isMedical ||
    Boolean(input.medicalSpecialty?.trim()) ||
    category.startsWith("medical") ||
    [
      "medical",
      "medical_report",
      "lab_analysis",
      "conclusion",
      "treatment_plan",
      "medication_summary",
    ].includes(category)
  ) {
    return medicalDocumentCode(input);
  }
  if (IDENTITY_DOCUMENT_ARTS.has(art)) return "PERS";
  if (art.match(/\b(visa|invitation|einladung|behoerde|amt)\b/)) return "AMT";
  if (art.match(/\b(cost|kosten|invoice|rechnung|coverage|uebernahme)\b/)) {
    return "FIN";
  }
  if (art.match(/\b(contract|vertrag|order|auftrag)\b/)) return "VERTRAG";
  if (
    category.startsWith("finance") ||
    ["finance", "financial", "invoice"].includes(category)
  ) {
    return "FIN";
  }
  if (
    category.startsWith("personal") ||
    ["identity", "personal", "personlich"].includes(category)
  ) {
    return "PERS";
  }
  if (["insurance", "versicherung"].includes(category)) return "VERS";
  if (["other", "sonstige"].includes(category)) return "SONST";
  if (category === "administrative_single_order") return "VERTRAG";
  if (
    category.startsWith("administrative") ||
    [
      "administrative",
      "admin",
      "clinic_correspondence",
      "clinic_form",
      "consent",
      "portal_upload",
    ].includes(category)
  ) {
    return "ADMIN";
  }
  if (
    category.startsWith("official") ||
    [
      "official",
      "agency",
      "behoerde",
      "amtlich",
      "vedomstvennye",
      "visa_invitation_letter",
    ].includes(category)
  ) {
    return "AMT";
  }
  if (category === "contract") return "VERTRAG";
  if (category === "translation") return "UEB";
  if (category === "generated") return "GEN";
  const compact = (input.category ?? "")
    .replace(/[^a-zA-Z0-9]+/g, "")
    .slice(0, 8)
    .toUpperCase();
  return compact || "DOK";
}

function formatDocumentArt(value?: string | null) {
  const trimmed = cleanDocumentNamePart(value);
  if (!trimmed) return "";
  const normalizedKey = normalizeDocumentLookup(trimmed).replace(/[^a-z0-9]+/g, "_");
  const mapped = DOCUMENT_ART_LABELS[normalizedKey];
  if (mapped) return mapped;
  if (trimmed.includes("_")) {
    return trimmed
      .split("_")
      .filter(Boolean)
      .map((part) => part.charAt(0).toUpperCase() + part.slice(1))
      .join(" ");
  }
  return trimmed;
}

export function buildStandardDocumentName(input: StandardDocumentNameInput) {
  const categoryCode = standardDocumentCategoryCode(input);
  const date = formatDocumentDate(input.documentDate);
  // Without a type the name says «Dokument», never just «DOK-vom …».
  const documentType = formatDocumentArt(input.art) || "Dokument";
  const typeAndDate = cleanDocumentNamePart(
    [documentType, date ? `vom ${date}` : ""].filter(Boolean).join(" "),
  );
  return [
    categoryCode,
    typeAndDate,
    cleanDocumentNamePart(input.source),
    cleanDocumentNamePart(input.addressee),
  ]
    .filter(Boolean)
    .join("-");
}

export function buildStandardDocumentNameFromMetadata(
  input: StandardDocumentNameMetadataInput,
) {
  const source =
    compactDocumentParty(input.sourcePerson, input.sourceInstitution) ||
    compactDocumentParty(input.legacySource, input.legacySourceInstitution);
  const addressee =
    compactDocumentParty(input.addresseePerson, input.addresseeInstitution) ||
    cleanDocumentNamePart(input.patientAddressee);

  return buildStandardDocumentName({
    category: input.category,
    medicalSpecialty: input.medicalSpecialty,
    art: input.art,
    isMedical: input.isMedical,
    documentDate: input.documentDate || input.fallbackDocumentDate,
    source,
    addressee,
  });
}

type DraftFormatDate = (value?: string | null) => string;

function fallbackDraftFormatDate(value?: string | null) {
  return formatDocumentDate(value) || value || "";
}

function draftValue(value: string | null | undefined) {
  return (value ?? "").trim();
}

function draftBinding(
  form: GenerateFormState,
  key: string,
  fallback = "____________",
) {
  return draftValue(form.bindings[key]) || fallback;
}

function draftDate(
  value: string | null | undefined,
  formatDisplayDate: DraftFormatDate,
  fallback = "____________",
) {
  const raw = draftValue(value);
  return raw ? formatDisplayDate(raw) : fallback;
}

function draftMultiline(value: string | null | undefined) {
  return draftValue(value)
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);
}

function draftPipeRows(value: string | null | undefined) {
  return draftMultiline(value).map((line) =>
    line.split("|").map((part) => part.trim()).filter(Boolean),
  );
}

function joinDraftLines(lines: Array<string | false | null | undefined>) {
  return lines
    .filter((line): line is string => line !== false && line !== null && line !== undefined)
    .join("\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}

/**
 * "die Patientin" / "der Patient" and the dative, from the patient's sex;
 * both forms when it is not known (as the server's Terminbestätigung).
 */
export function appointmentPatientNoun(gender?: string | null): [string, string] {
  switch (gender?.trim().toLowerCase()) {
    case "female":
      return ["die Patientin", "der Patientin"];
    case "male":
      return ["der Patient", "dem Patienten"];
    default:
      return ["die Patientin bzw. der Patient", "der Patientin bzw. dem Patienten"];
  }
}

function buildKnownGeneratedDocumentDraft(
  input: {
    template: DocumentTemplate;
    form: GenerateFormState;
    patientLabel: string;
    patientAddressee?: string;
    /** The patient's sex (`female`, `male`, …) for gendered wording. */
    patientGender?: string | null;
    orderNumber?: string | null;
    appointment?: AppointmentOption | null;
  },
  formatDisplayDate: DraftFormatDate,
) {
  const { template, form, patientLabel, patientAddressee, orderNumber, appointment } = input;
  const title = form.titleOverride.trim() || template.label;
  const patient = patientAddressee?.trim() || patientLabel || "____________";
  const signPlace = draftBinding(form, "sign_place", "München");
  const signDate = draftDate(form.bindings.sign_date || form.documentDate, formatDisplayDate);
  const recipient =
    draftMultiline(form.bindings.recipient_block).join("\n") ||
    "An die Bundespolizei / Grenzschutz";
  const clinics = draftPipeRows(form.bindings.clinics_text);
  const clinicText = clinics.length
    ? clinics.map(([name, address]) => [name, address].filter(Boolean).join(", ")).join("; ")
    : "den vereinbarten Kliniken";
  const contactPhones = draftValue(form.bindings.contact_phones);
  const passportNumber = draftValue(form.bindings.passport_number);
  const passportValidUntil = draftValue(form.bindings.passport_valid_until);
  const orderDate = draftDate(form.bindings.order_date || form.documentDate, formatDisplayDate);
  const contractDate = draftDate(form.bindings.contract_date, formatDisplayDate);
  const payerName = draftBinding(form, "payer_name", "____________");
  const serviceRows = draftPipeRows(form.bindings.service_lines_text);

  switch (template.id) {
    case "appointment_confirmation": {
      // "finden am 17.11.2026 statt" / "finden in Kürze statt", never "am in
      // Kürze"; "die Patientin" / "der Patient" from the patient's sex; no
      // technical header label (QA 2026-10-12 B3-08, as the server PDF).
      const firstExamination = draftValue(form.bindings.period_from)
        ? `am ${draftDate(form.bindings.period_from, formatDisplayDate)}`
        : "in Kürze";
      const [patientNominative, patientDative] = appointmentPatientNoun(input.patientGender);
      const passportLine = passportNumber
        ? `Reisepass-Nr.: ${passportNumber}${
            passportValidUntil
              ? `, gültig bis ${draftDate(passportValidUntil, formatDisplayDate)}`
              : ""
          }`
        : "";
      return joinDraftLines([
        `Datum: ${signDate}`,
        "Seiten: 1",
        "Ersteller: GMED",
        `Für: ${patient}`,
        "",
        recipient,
        "",
        `${signPlace}, ${signDate}`,
        "",
        `Terminbestätigung für ${patient}`,
        passportLine,
        "",
        "Sehr geehrte Damen und Herren,",
        `hiermit bestätigen wir, dass ${patient} sämtliche Termine für Diagnostik und Behandlung in ${clinicText} wahrnehmen wird.`,
        `Die ersten Untersuchungen finden ${firstExamination} statt.`,
        `Die Behandlung wurde in Deutschland begonnen und soll nun fortgesetzt werden. In München wird ${patientNominative} von unserer Agentur betreut und begleitet. Dolmetscher und Transfer sind organisiert.`,
        `Die Kostenfrage wurde mit ${patientDative} geklärt. Es fallen keine Kosten für die Bundesrepublik Deutschland an.`,
        contactPhones
          ? `Für Rückfragen stehen wir Ihnen gerne unter ${contactPhones} zur Verfügung.`
          : "Für Rückfragen stehen wir Ihnen gerne zur Verfügung.",
        "",
        "Mit freundlichen Grüßen,",
        "",
        "c/o GMED",
        "Geschäftsführer",
      ]);
    }
    case "visa_invitation_letter": {
      const appointmentText = appointment
        ? `Geplanter Termin: ${formatDisplayDate(appointment.date)}${
            appointment.time_start ? ` um ${appointment.time_start}` : ""
          }${appointment.title ? `, ${appointment.title}` : ""}.`
        : "";
      const passportClause = passportNumber
        ? `, Reisepass-Nr. ${passportNumber}${
            passportValidUntil
              ? `, gültig bis ${draftDate(passportValidUntil, formatDisplayDate)}`
              : ""
          }`
        : "";
      return joinDraftLines([
        title,
        "",
        recipient,
        "",
        `${signPlace}, ${signDate}`,
        "",
        `Hiermit bestätigen wir, dass ${patient}${passportClause} zur medizinischen Koordination und Vorstellung eingeladen ist.`,
        appointmentText,
        `Vorgesehene Einrichtung(en): ${clinicText}.`,
        orderNumber ? `Interne Koordinationsnummer: ${orderNumber}.` : "",
        "Dieses Schreiben dient zur Vorlage bei Botschaft oder Konsulat im Rahmen des Visumantrags.",
        contactPhones
          ? `Für Rückfragen stehen wir Ihnen gerne unter ${contactPhones} zur Verfügung.`
          : "Für Rückfragen stehen wir Ihnen gerne zur Verfügung.",
      ]);
    }
    case "single_order": {
      const specialties = draftBinding(form, "specialties", "den vereinbarten Fachbereichen");
      const purpose =
        draftValue(form.bindings.examination_purpose) ||
        "ausführliche medizinische Untersuchung";
      return joinDraftLines([
        title,
        orderNumber || draftValue(form.bindings.order_number)
          ? `Auftragsnummer: ${orderNumber || form.bindings.order_number}`
          : "",
        "",
        `Einzelauftrag vom ${orderDate} zum Rahmendienstleistungsvertrag vom ${contractDate}.`,
        "",
        "zwischen",
        patient,
        "und",
        "GMED",
        "",
        "§ 1 Leistungsumfang",
        `Individuelle Beratung und Informationsvermittlung für ${specialties} mit dem Zweck, sich einer ${purpose} zu unterziehen.`,
        "Administrative Unterstützung bei der Zusammenstellung und Übermittlung medizinischer Unterlagen.",
        "Koordination von Terminen, Dolmetschern, Transfer und nachgelagerten Prozessen.",
        draftValue(form.bindings.order_components),
      ]);
    }
    case "order_cost_estimate": {
      const services = serviceRows.map(([description, fee, quantity, total]) =>
        [description, fee, quantity, total].filter(Boolean).join(" | "),
      );
      return joinDraftLines([
        title,
        draftValue(form.bindings.quote_number)
          ? `Kostenvoranschlag Nr.: ${form.bindings.quote_number}`
          : "",
        orderNumber || draftValue(form.bindings.order_number)
          ? `Auftragsnummer: ${orderNumber || form.bindings.order_number}`
          : "",
        "",
        `Einzelauftrag vom: ${orderDate}`,
        `Rahmendienstleistungsvertrag vom: ${contractDate}`,
        `Auftraggeber: ${patient}`,
        services.length ? "Leistungen:" : "",
        ...services.map((line) => `- ${line}`),
      ]);
    }
    case "cost_coverage_declaration": {
      const services = serviceRows.map(([description, fee, quantity, total]) =>
        [description, fee, quantity, total].filter(Boolean).join(" | "),
      );
      return joinDraftLines([
        title,
        "",
        `Kostenübernehmer: ${payerName}`,
        `Auftraggeber: ${patient}`,
        `Einzelauftrag vom: ${orderDate}`,
        `Rahmendienstleistungsvertrag vom: ${contractDate}`,
        "",
        "Der Kostenübernehmer erklärt sich bereit, sämtliche im Zusammenhang mit dem genannten Einzelauftrag entstehenden Kosten gegenüber GMED zu übernehmen.",
        services.length ? "Leistungen:" : "",
        ...services.map((line) => `- ${line}`),
        "",
        `${signPlace}, ${signDate}`,
      ]);
    }
    case "cost_estimate": {
      const services = serviceRows.map(([description, range]) =>
        [description, range].filter(Boolean).join(" | "),
      );
      return joinDraftLines([
        title,
        "",
        `Patient: ${patient}`,
        `Datum: ${orderDate}`,
        services.length ? "Voraussichtliche Leistungen:" : "",
        ...services.map((line) => `- ${line}`),
        draftValue(form.bindings.estimate_total)
          ? `Gesamt: ${form.bindings.estimate_total}`
          : "",
      ]);
    }
    default:
      return null;
  }
}

export type GeneratedDocumentDraftLabels = {
  documentDate: string;
  sourceInstitution: string;
  addresseePerson: string;
  ordersPatient: string;
  ordersTitle: string;
  appointmentsTitle: string;
  sectionBindings: string;
  textBlocks: string;
};

export const FREE_TEXT_DOCUMENT_TEMPLATE_ID = "free_text_document";

export function isFreeTextDocumentTemplate(templateId?: string | null): boolean {
  return templateId === FREE_TEXT_DOCUMENT_TEMPLATE_ID;
}

export function buildGeneratedDocumentManualTextDraft(input: {
  template: DocumentTemplate;
  form: GenerateFormState;
  patientLabel?: string;
  patientAddressee?: string;
  patientGender?: string | null;
  orderNumber?: string | null;
  appointment?: AppointmentOption | null;
  availableTemplateBlocks?: TemplateTextBlock[];
  lang: Lang;
  labels: GeneratedDocumentDraftLabels;
  formatDisplayDate?: DraftFormatDate;
}) {
  if (isFreeTextDocumentTemplate(input.template.id)) {
    return input.form.manualText;
  }

  const formatDisplayDate = input.formatDisplayDate ?? fallbackDraftFormatDate;
  const patientLabel = input.patientLabel ?? "";
  const knownDraft = buildKnownGeneratedDocumentDraft(
    {
      template: input.template,
      form: input.form,
      patientLabel,
      patientAddressee: input.patientAddressee,
      patientGender: input.patientGender,
      orderNumber: input.orderNumber,
      appointment: input.appointment,
    },
    formatDisplayDate,
  );
  if (knownDraft) return knownDraft;

  const { form, labels, template } = input;
  const lines: string[] = [];
  const title = form.titleOverride.trim() || template.label;
  lines.push(title);
  lines.push("");
  lines.push(`${labels.documentDate}: ${form.documentDate || appDateKey()}`);
  if (patientLabel) lines.push(`${labels.ordersPatient}: ${patientLabel}`);
  if (input.orderNumber) lines.push(`${labels.ordersTitle}: ${input.orderNumber}`);
  if (input.appointment) {
    lines.push(
      `${labels.appointmentsTitle}: ${input.appointment.title} · ${formatDisplayDate(input.appointment.date)}${
        input.appointment.time_start ? ` · ${input.appointment.time_start}` : ""
      }`,
    );
  }
  const source = compactDocumentParty(
    form.sourcePerson || form.ursprung,
    form.sourceInstitution || form.klinik,
  );
  if (source) lines.push(`${labels.sourceInstitution}: ${source}`);
  const addressee =
    compactDocumentParty(form.addresseePerson, form.addresseeInstitution) ||
    input.patientAddressee ||
    patientLabel;
  if (addressee) lines.push(`${labels.addresseePerson}: ${addressee}`);

  if (form.introduction.trim()) {
    lines.push("");
    lines.push(form.introduction.trim());
  }

  const bindingFields = DOCUMENT_BINDING_FIELDS[template.id] ?? [];
  const bindingLines = bindingFields
    .map((field) => {
      const value = form.bindings[field.key]?.trim();
      return value
        ? `${documentBindingFieldLabel(field, input.lang)}: ${value}`
        : "";
    })
    .filter(Boolean);
  if (bindingLines.length > 0) {
    lines.push("");
    lines.push(labels.sectionBindings);
    lines.push(...bindingLines);
  }

  const availableTemplateBlocks = input.availableTemplateBlocks ?? [];
  const selectedBlocks = availableTemplateBlocks.filter((block) =>
    form.textBlockKeys.includes(block.key),
  );
  if (selectedBlocks.length > 0) {
    lines.push("");
    lines.push(labels.textBlocks);
    for (const block of selectedBlocks) {
      const textBlock = localizeTextBlock(block.key, input.lang, block);
      lines.push(textBlock.label);
      if (textBlock.description) lines.push(textBlock.description);
    }
  }

  if (form.closingNote.trim()) {
    lines.push("");
    lines.push(form.closingNote.trim());
  }

  return lines.join("\n").trim();
}

export function buildGenerateDocumentAutoName(input: {
  template: DocumentTemplate;
  form: GenerateFormState;
  patients?: PatientOption[];
  fallbackDate?: string | Date | null;
}) {
  const generatedStandardName = buildStandardDocumentNameFromMetadata({
    category: input.template.category,
    art: input.template.default_auto_name || input.template.art,
    isMedical: input.template.is_medical,
    documentDate: input.form.documentDate,
    fallbackDocumentDate: input.fallbackDate ?? new Date(),
    sourcePerson: input.form.sourcePerson,
    sourceInstitution: input.form.sourceInstitution,
    legacySource: input.form.ursprung,
    legacySourceInstitution:
      input.form.klinik || input.template.provider_name || "GMED",
    addresseePerson: input.form.addresseePerson,
    addresseeInstitution: input.form.addresseeInstitution,
    patientAddressee: patientDocumentAddresseeLabel(
      input.form.patientId,
      input.patients ?? [],
    ),
  });
  const explicitAutoName = input.form.autoName.trim();
  const defaultAutoName = input.template.default_auto_name.trim();
  return !explicitAutoName || explicitAutoName === defaultAutoName
    ? generatedStandardName || explicitAutoName
    : explicitAutoName;
}

export function resolveGeneratedDocumentAccessCategory(
  template: DocumentTemplate,
  fallback: DocumentAccessCategory = "patient",
): DocumentAccessCategory {
  const category = normalizeDocumentLookup(template.category);
  const templateId = normalizeDocumentLookup(template.id);
  if (
    template.is_medical ||
    category.startsWith("medical") ||
    ["treatment_plan", "medication_summary"].includes(templateId) ||
    ["treatment_plan", "medication_summary"].includes(category)
  ) {
    return "medical";
  }
  if (
    category.startsWith("finance") ||
    ["cost_coverage_declaration", "order_cost_estimate", "cost_estimate"].includes(templateId)
  ) {
    return "financial";
  }
  if (
    category.startsWith("official") ||
    category === "visa_invitation_letter" ||
    templateId === "visa_invitation_letter"
  ) {
    return "authority";
  }
  if (category.startsWith("personal")) return "patient";
  if (template.default_visibility === "patient_visible") return "patient";
  return fallback;
}

export function buildGenerateDocumentPayload(input: {
  template: DocumentTemplate;
  form: GenerateFormState;
  patients?: PatientOption[];
  displayedManualText?: string;
  fallbackDate?: string | Date | null;
}): Record<string, unknown> {
  const { form, template } = input;
  const designedAgencyTemplate = isDesignedAgencyDocumentTemplate(template.id);
  const manualText = !designedAgencyTemplate &&
    (form.manualTextDirty || isFreeTextDocumentTemplate(template.id))
    ? (input.displayedManualText ?? form.manualText).trim()
    : "";
  return {
    template_id: template.id,
    patient_id: form.patientId || null,
    order_id: form.orderId || null,
    appointment_id: form.appointmentId || null,
    auto_name: buildGenerateDocumentAutoName(input) || null,
    status: form.status,
    visibility: form.visibility,
    language: form.language || null,
    replace_document_id: form.replaceDocumentId || null,
    title_override:
      designedAgencyTemplate ? null : form.titleOverride.trim() || null,
    introduction:
      designedAgencyTemplate ? null : form.introduction.trim() || null,
    closing_note:
      designedAgencyTemplate ? null : form.closingNote.trim() || null,
    klinik: form.klinik.trim() || null,
    ursprung: form.ursprung.trim() || null,
    document_direction: form.documentDirection,
    document_variant: form.documentVariant,
    document_language: form.documentLanguage || form.language || null,
    access_category: resolveGeneratedDocumentAccessCategory(
      template,
      form.accessCategory,
    ),
    document_date: form.documentDate || null,
    source_person: form.sourcePerson.trim() || null,
    source_institution: form.sourceInstitution.trim() || null,
    addressee_person: form.addresseePerson.trim() || null,
    addressee_institution: form.addresseeInstitution.trim() || null,
    financial_status: form.financialStatus || null,
    payment_due_date: form.paymentDueDate || null,
    payment_date: form.paymentDate || null,
    payment_method: form.paymentMethod || null,
    notes: form.notes.trim() || null,
    manual_text: manualText || null,
    text_block_keys:
      template.text_block_keys.length > 0 ? form.textBlockKeys : [],
    bindings: buildBindingsPayload(template.id, form.bindings),
  };
}

export function formatConfidenceLabel(
  value: string,
  tr: Pick<
    Translations,
    | "common_unknown"
    | "common_unknown_value"
    | "documents_confidence_high"
    | "documents_confidence_medium"
    | "documents_confidence_low"
  >,
): string {
  const normalized = value.trim().toLowerCase();
  if (normalized === "high") return tr.documents_confidence_high;
  if (normalized === "medium") return tr.documents_confidence_medium;
  if (normalized === "low") return tr.documents_confidence_low;
  return formatUnknownValue(value, tr);
}

export function normalizeTemplateLanguage(value?: string | null) {
  const normalized = value?.trim().toLowerCase();
  if (!normalized) return null;
  if (
    ["de", "de-de", "de_at", "de-at", "de_ch", "de-ch"].includes(normalized)
  ) {
    return "de";
  }
  if (["uk", "uk-ua", "ua", "ukrainian"].includes(normalized)) return "uk";
  if (["en", "en-gb", "en-us", "english"].includes(normalized)) return "en";
  if (["ru", "ru-ru", "russian"].includes(normalized)) return "ru";
  if (["de-ru", "de_ru"].includes(normalized)) return "de-ru";
  return null;
}

/** The languages a document is marked with; no Ukrainian (owner 2026-12-09, QA T9-15). */
export const DOCUMENT_LANGUAGE_OPTIONS = ["de", "en", "ru"] as const;

/** A stored document language as a new choice: a Ukrainian one counts as none (owner 2026-12-09, QA T9-15). */
export function offeredDocumentLanguage(value?: string | null): string | null {
  const trimmed = value?.trim() ?? "";
  return trimmed === "" || normalizeTemplateLanguage(trimmed) === "uk" ? null : trimmed;
}

export function resolveTemplateLanguage(
  patientId: string,
  template: DocumentTemplate | null,
  patients: PatientOption[],
) {
  if (!template) return "de";
  const patient = patients.find((item) => item.id === patientId);
  const supportedLanguages = new Set(template.supported_languages);
  for (const language of patient?.languages ?? []) {
    const normalized = normalizeTemplateLanguage(language);
    if (normalized && supportedLanguages.has(normalized)) {
      return normalized;
    }
  }
  return template.supported_languages[0] ?? "de";
}

export function templateForDocument(
  templates: DocumentTemplate[],
  detail: DocumentItem | null,
) {
  if (!detail) return null;
  const generatedTemplateId =
    detail.generated_template_id?.trim() ||
    (detail.ursprung?.startsWith("template:")
      ? detail.ursprung.slice("template:".length).trim()
      : "");
  if (generatedTemplateId) {
    const exactTemplate = templates.find(
      (template) => template.id === generatedTemplateId,
    );
    if (exactTemplate) return exactTemplate;
  }
  return (
    templates.find(
      (template) =>
        (template.template_kind ?? "builtin") === "builtin" &&
        template.art === detail.art && template.category === detail.category,
    ) ?? null
  );
}

export function emptyUploadForm(patientId = ""): UploadFormState {
  return {
    file: null,
    patientId,
    orderId: "",
    appointmentId: "",
    autoName: "",
    art: "",
    category: "",
    medicalSpecialty: "",
    status: "active",
    visibility: "internal",
    isMedical: false,
    klinik: "",
    ursprung: "",
    documentDirection: "incoming",
    documentVariant: "original",
    documentLanguage: "",
    accessCategory: "internal",
    documentDate: appDateKey(),
    sourcePerson: "",
    sourceInstitution: "",
    sourceProviderId: "",
    addresseePerson: "",
    addresseeInstitution: "GMED",
    financialStatus: "",
    paymentDueDate: "",
    paymentDate: "",
    paymentMethod: "",
    notes: "",
    validUntil: "",
  };
}

export function emptyGenerateForm(patientId = ""): GenerateFormState {
  return {
    templateId: "",
    patientId,
    orderId: "",
    appointmentId: "",
    replaceDocumentId: "",
    autoName: "",
    status: "draft",
    visibility: "patient_visible",
    language: "de",
    titleOverride: "",
    introduction: "",
    closingNote: "",
    klinik: "",
    ursprung: "",
    documentDirection: "outgoing",
    documentVariant: "original",
    documentLanguage: "de",
    accessCategory: "patient",
    documentDate: appDateKey(),
    sourcePerson: "",
    sourceInstitution: "GMED",
    addresseePerson: "",
    addresseeInstitution: "",
    notes: "",
    financialStatus: "",
    paymentDueDate: "",
    paymentDate: "",
    paymentMethod: "",
    textBlockKeys: [],
    manualText: "",
    manualTextDirty: false,
    bindings: {},
  };
}

export function detailToEditForm(detail: DocumentItem): EditFormState {
  const sourcePerson =
    detail.source_person?.trim().toLowerCase() === "manual_intake"
      ? ""
      : (detail.source_person ?? "");

  return {
    patientId: detail.patient_id ?? "",
    orderId: detail.order_id ?? "",
    appointmentId: detail.appointment_id ?? "",
    autoName: detail.auto_name,
    art: detail.art,
    category: detail.category ?? "",
    medicalSpecialty: detail.medical_specialty ?? "",
    status: (detail.status as DocumentStatus) ?? "active",
    visibility: (detail.visibility as DocumentVisibility) ?? "internal",
    isMedical: detail.is_medical,
    klinik: detail.klinik ?? "",
    ursprung: detail.ursprung ?? "",
    documentDirection: detail.document_direction ?? "incoming",
    documentVariant: detail.document_variant ?? "original",
    documentLanguage: detail.document_language ?? "",
    accessCategory:
      detail.access_category ?? (detail.is_medical ? "medical" : "internal"),
    documentDate: detail.document_date ?? "",
    sourcePerson,
    sourceInstitution: detail.source_institution ?? detail.source_provider_name ?? "",
    sourceProviderId: detail.source_provider_id ?? "",
    addresseePerson: detail.addressee_person ?? "",
    addresseeInstitution: detail.addressee_institution ?? "",
    financialStatus: detail.financial_status ?? "",
    paymentDueDate: detail.payment_due_date ?? "",
    paymentDate: detail.payment_date ?? "",
    paymentMethod: detail.payment_method ?? "",
    notes: detail.notes ?? "",
    validUntil: detail.valid_until ?? "",
  };
}

/**
 * The edit form of a document under review. A manual intake upload is
 * activated by saving its review, so the form starts on "active".
 */
export function reviewEditForm(detail: DocumentItem): EditFormState {
  const form = detailToEditForm(detail);
  if (detail.ursprung === "manual_intake") form.status = "active";
  return form;
}

/**
 * What opening an intake document for review has to do. The detail loader
 * runs when the selected id changes, so reopening the same document after the
 * review was closed must not clear the loaded detail: it restarts the review
 * from it, or loads it again when it never arrived.
 */
export function intakeOpenAction(
  selectedId: string,
  loadedDetailId: string | null | undefined,
  id: string,
): "select" | "reset-form" | "reload" {
  if (id !== selectedId) return "select";
  return loadedDetailId === id ? "reset-form" : "reload";
}

/**
 * Document types that say nothing about the content ("uploaded document",
 * every portal upload kind). The server refuses to finish an intake review
 * with one of them or without a category, and keeps such documents in the
 * intake queue whatever their origin (`document_needs_categorization`,
 * `UNSPECIFIC_DOCUMENT_ARTS` in `documents.rs`).
 */
const UNSPECIFIC_DOCUMENT_ARTS = new Set([
  "",
  "document",
  "uploaded_document",
  "patient_upload",
  "patient_general_upload",
  "patient_medical_upload",
  "patient_admin_upload",
  "patient_correspondence_upload",
  "patient_analysis_upload",
  "patient_conclusion_upload",
  "patient_invoice_upload",
  "patient_translation_upload",
]);

export function isUnspecificDocumentArt(art: string | null | undefined): boolean {
  return UNSPECIFIC_DOCUMENT_ARTS.has((art ?? "").trim().toLowerCase());
}

/** Whether an intake review still lacks a specific document type or a category. */
export function intakeReviewNeedsClassification(
  art: string | null | undefined,
  category: string | null | undefined,
): boolean {
  const normalizedCategory = (category ?? "").trim().toLowerCase();
  return (
    !normalizedCategory ||
    normalizedCategory === "portal_upload" ||
    isUnspecificDocumentArt(art)
  );
}

/**
 * Whether a document category or document type is medical (mirrors the
 * server): its key is a category marked medical in the category catalogue
 * (e.g. `medical_arztbrief`, `lab_analysis`, `treatment_plan`). The server
 * stores such a document as medical data with the medical access category
 * whatever the form sends, so the form shows the flag set and locked.
 */
export function isMedicalDocumentClassification(
  categoryKey: string | null | undefined,
  art: string | null | undefined,
  categories: ReadonlyArray<Pick<CategoryOption, "key" | "is_medical">>,
): boolean {
  const keys = [categoryKey, art]
    .map((value) => (value ?? "").trim().toLowerCase())
    .filter(Boolean);
  return categories.some(
    (category) => category.is_medical && keys.includes(category.key.trim().toLowerCase()),
  );
}

/**
 * Picks a document category. A category of medical documents (doctor letter,
 * findings, radiology …) marks the document as medical data, so roles without
 * medical access (concierge, billing, …) do not see it; the server enforces the
 * same rule. Choosing another category never clears the flag.
 */
export function withDocumentCategory<T extends EditFormState | UploadFormState>(
  form: T,
  categoryKey: string,
  categories: ReadonlyArray<Pick<CategoryOption, "key" | "is_medical"> & Partial<CategoryOption>>,
): T {
  // A LAB or RAD type names its specialty when none is chosen yet.
  const impliedSpecialty = specialtyOfCategory(categoryKey, categories as readonly CategoryOption[]);
  const withSpecialty =
    impliedSpecialty && !form.medicalSpecialty ? { ...form, medicalSpecialty: impliedSpecialty } : form;
  const medical = isMedicalDocumentClassification(categoryKey, null, categories);
  if (!medical || (withSpecialty.isMedical && withSpecialty.accessCategory === "medical")) {
    return { ...withSpecialty, category: categoryKey };
  }
  const accessCategory: DocumentAccessCategory = "medical";
  return { ...withSpecialty, category: categoryKey, isMedical: true, accessCategory };
}

/** A chosen medical specialty (owner 2026-12-13) makes the document medical data. */
export function withMedicalSpecialty<T extends EditFormState | UploadFormState>(
  form: T,
  specialtyKey: string,
): T {
  if (!specialtyKey) return { ...form, medicalSpecialty: "" };
  const accessCategory: DocumentAccessCategory = "medical";
  return { ...form, medicalSpecialty: specialtyKey, isMedical: true, accessCategory };
}

/** The translation request queue is readable by every document viewer (read-only for some). */
export function canViewTranslationQueue(actor?: Actor) {
  return hasCapability(actor, "documents.view");
}
