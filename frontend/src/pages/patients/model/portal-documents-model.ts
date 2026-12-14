import { useLanguageBound, type Translations } from "@/lib/i18n";
import type { PortalLang } from "@/lib/portal-i18n";
import type { fetchPortalDocumentsWorkspace } from "@/pages/patients/data/portal-api";
import {
  portalDocumentCategoryKey,
  type PortalDocumentCategoryKey,
} from "@/pages/patients/model/portal-document-categories";
import {
  portalDocumentSourceLabel as sharedPortalDocumentSourceLabel,
  portalDocumentValueLabel as sharedPortalDocumentValueLabel,
  type PortalDocumentAlertsSummary,
  type PortalDocumentItem,
  type PortalTranslationRequestItem,
  type PortalUploadedDocumentItem,
} from "@/pages/patients/model/portal-shared";

export const PORTAL_DOCUMENT_REALTIME_EVENTS = [
  "document.uploaded",
  "document.payment_proof_uploaded",
  "document.generated",
  "document.updated",
  "document.deleted",
  "document.portal_released",
  "document.portal_revoked",
  "document.confirmed",
  "document.translation_requested",
  "document.translation_updated",
] as const;

export const IDENTITY_UPLOAD_KIND = "identity_document";

const IDENTITY_RULE_KEYS = new Set([
  "passport",
  "reisepass",
  "passport_scan",
  "identity",
  "identity_document",
  "id_card",
  "personalausweis",
]);

export function isIdentityRuleKey(key: string) {
  return IDENTITY_RULE_KEYS.has(key.trim().toLowerCase().replace(/[\s-]+/g, "_"));
}

const TRANSLATED_NAME_PREFIX_RE =
  /^(?:Перевод|Переклад|Übersetzung|Uebersetzung|Translation)(?:\s+[A-Za-z]{2,3})?\s*[-–—:]\s*(.+)$/i;

export function isPortalTranslatedDocument(
  item: Pick<PortalDocumentItem, "art" | "category" | "is_medical">,
): boolean {
  return portalDocumentCategoryKey(item) === "translations";
}

export function stripTranslatedDocumentPrefix(autoName: string): string | null {
  const match = TRANSLATED_NAME_PREFIX_RE.exec(autoName.trim());
  const extracted = match?.[1]?.trim();
  return extracted ? extracted : null;
}

function normalizeDocumentTitleKey(value: string | null | undefined): string {
  return (value ?? "").trim().replace(/\s+/g, " ").toLowerCase();
}

export function findPortalOriginalDocument(
  item: PortalDocumentItem,
  documents: PortalDocumentItem[],
  translationRequests: PortalTranslationRequestItem[],
): PortalDocumentItem | null {
  if (!isPortalTranslatedDocument(item)) return null;
  const candidates = documents.filter(
    (candidate) => candidate.id !== item.id && !isPortalTranslatedDocument(candidate),
  );
  if (candidates.length === 0) return null;

  const explicitSourceId =
    (item as PortalDocumentItem & { translation_source_document_id?: string | null })
      .translation_source_document_id ??
    translationRequests.find(
      (request) =>
        (request as PortalTranslationRequestItem & { translated_document_id?: string | null })
          .translated_document_id === item.id,
    )?.document_id ??
    null;
  if (explicitSourceId) {
    const direct = candidates.find((candidate) => candidate.id === explicitSourceId);
    if (direct) return direct;
  }

  const baseTitle = stripTranslatedDocumentPrefix(item.auto_name);
  if (!baseTitle) return null;
  const normalizedBase = normalizeDocumentTitleKey(baseTitle);
  const requestedDocIds = new Set(translationRequests.map((request) => request.document_id));

  const titleMatches = candidates.filter(
    (candidate) => normalizeDocumentTitleKey(candidate.auto_name) === normalizedBase,
  );
  if (titleMatches.length > 0) {
    return (
      titleMatches.find(
        (candidate) =>
          requestedDocIds.has(candidate.id) &&
          ((item.order_id && candidate.order_id === item.order_id) ||
            (item.appointment_id && candidate.appointment_id === item.appointment_id)),
      ) ??
      titleMatches.find((candidate) => requestedDocIds.has(candidate.id)) ??
      titleMatches.find(
        (candidate) =>
          (item.order_id && candidate.order_id === item.order_id) ||
          (item.appointment_id && candidate.appointment_id === item.appointment_id),
      ) ??
      titleMatches[0]
    );
  }

  const matchedRequest = translationRequests.find(
    (request) => normalizeDocumentTitleKey(request.document_name) === normalizedBase,
  );
  if (matchedRequest) {
    return candidates.find((candidate) => candidate.id === matchedRequest.document_id) ?? null;
  }

  return null;
}

export type PortalDocumentPreview = {
  kind: "released" | "upload";
  id: string;
  title: string;
  filename: string;
  contentType?: string;
  url?: string;
  pdfData?: ArrayBuffer;
  releasedItem?: PortalDocumentItem;
  uploadItem?: PortalUploadedDocumentItem;
};

export interface PatientDocumentsState {
  documents: PortalDocumentItem[];
  documentAlerts: PortalDocumentAlertsSummary | null;
  uploads: PortalUploadedDocumentItem[];
  translationRequests: PortalTranslationRequestItem[];
  loading: boolean;
  refreshing: boolean;
  error: string;
  notice: string;
  busyId: string | null;
  uploadOpen: boolean;
  uploadBusy: boolean;
  uploadError: string;
  uploadKind: string;
  uploadName: string;
  uploadNotes: string;
  uploadFile: File | null;
  activeCategory: PortalDocumentCategoryKey;
  translationDocument: PortalDocumentItem | null;
  translationLanguage: string;
  translationNote: string;
  translationBusy: boolean;
  translationError: string;
  version: number;
}

export type PatientDocumentsAction =
  | Partial<PatientDocumentsState>
  | ((current: PatientDocumentsState) => Partial<PatientDocumentsState>);

export const INITIAL_PATIENT_DOCUMENTS_STATE: PatientDocumentsState = {
  documents: [],
  documentAlerts: null,
  uploads: [],
  translationRequests: [],
  loading: true,
  refreshing: false,
  error: "",
  notice: "",
  busyId: null,
  uploadOpen: false,
  uploadBusy: false,
  uploadError: "",
  uploadKind: "general",
  uploadName: "",
  uploadNotes: "",
  uploadFile: null,
  activeCategory: "all",
  translationDocument: null,
  translationLanguage: "de",
  translationNote: "",
  translationBusy: false,
  translationError: "",
  version: 0,
};

export type PatientDocumentsPageProps = {
  initialWorkspace?: Awaited<ReturnType<typeof fetchPortalDocumentsWorkspace>>;
};

export function createInitialPatientDocumentsState(
  workspace?: PatientDocumentsPageProps["initialWorkspace"],
): PatientDocumentsState {
  if (!workspace) return INITIAL_PATIENT_DOCUMENTS_STATE;
  return {
    ...INITIAL_PATIENT_DOCUMENTS_STATE,
    documents: workspace.releasedDocuments,
    documentAlerts: workspace.documentAlerts,
    uploads: workspace.uploadedDocuments,
    translationRequests: workspace.translationRequests,
    loading: false,
  };
}

export function patientDocumentsReducer(
  current: PatientDocumentsState,
  action: PatientDocumentsAction,
): PatientDocumentsState {
  const patch = typeof action === "function" ? action(current) : action;
  return {
    ...current,
    ...patch,
  };
}

const PORTAL_DOCUMENTS_EN: Partial<Translations> = {
  documents_failed_open_preview: "Failed to open document preview.",
  documents_loading_document: "Loading document…",
  documents_preview: "Preview",
  portal_documents_analyses: "Lab results",
  portal_documents_cancel: "Cancel",
  portal_documents_category: "Category",
  portal_documents_choose_a_file_first: "Please choose a file first.",
  portal_documents_conclusions: "Medical reports",
  portal_documents_confirm_receipt: "Confirm receipt",
  portal_documents_confirmed: "Confirmed",
  portal_documents_correspondence: "Correspondence",
  portal_documents_document_receipt_confirmed: "Document receipt confirmed.",
  portal_documents_download: "Download",
  portal_documents_failed_to_confirm_release: "Failed to confirm receipt.",
  portal_documents_failed_to_download_document: "Failed to download document.",
  portal_documents_failed_to_download_uploaded_document: "Failed to download uploaded document.",
  portal_documents_failed_to_load_documents: "Failed to load documents.",
  portal_documents_failed_to_request_translation: "Failed to request translation.",
  portal_documents_failed_to_upload_document: "Failed to upload document.",
  portal_documents_file: "File",
  portal_documents_filename: "Filename",
  portal_documents_fulfilled: "Fulfilled",
  portal_documents_general: "General",
  portal_documents_identity_document: "Identity document",
  portal_documents_insurance_document: "Insurance document",
  portal_documents_invoices: "Invoices",
  portal_documents_missing_required_document_one: "{count} required document is missing",
  portal_documents_missing_required_document_many: "{count} required documents are missing",
  portal_documents_my_documents: "My documents",
  portal_documents_my_uploads: "My uploads",
  portal_documents_needs_confirmation: "Needs confirmation",
  portal_documents_no_documents_in_this_category: "No documents in this category.",
  portal_documents_no_portal_uploads_yet: "No uploaded documents yet.",
  portal_documents_note: "Note",
  portal_documents_optional_context_for_the_care_team: "Optional context for your care team",
  portal_documents_optional_title: "Optional title",
  portal_documents_outdated: "Outdated",
  portal_documents_pending_confirmations: "Pending confirmations",
  portal_documents_refresh: "Refresh",
  portal_documents_released: "Released",
  portal_documents_released_at: "Released on",
  portal_documents_released_to_me: "Shared with me",
  portal_documents_request_translation: "Request translation",
  portal_documents_required_documents: "Required documents",
  portal_documents_select_document: "Select a document",
  portal_documents_send_files_to_the_care_team_payment_proofs_stay_internal_and_can:
    "Send files securely to your care team.",
  portal_documents_send_request: "Send request",
  portal_documents_send_upload: "Upload file",
  portal_documents_source: "Source",
  portal_documents_target_language: "Target language",
  portal_documents_title: "Title",
  portal_documents_translation: "Translation",
  portal_documents_translation_request_sent_to_the_care_team:
    "Translation request sent to your care team.",
  portal_documents_translations: "Translations",
  portal_documents_upload_documents: "Upload documents",
  portal_documents_upload_identity_document: "Upload passport / ID",
  portal_documents_upload_sent_to_the_care_team: "File sent to your care team.",
  portal_documents_uploaded: "Uploaded",
  portal_documents_use_the_upload_form_below_to_send_the_missing_items_to_your_care:
    "Use the upload form to send the missing items to your care team.",
  portal_documents_your_care_team_will_publish_files_here_once_they_are_cleared_for:
    "Your care team will publish files here once they are cleared for release.",
  portal_documents_your_minimum_document_pack_is_complete:
    "Your required document pack is complete.",
};

const PORTAL_DOCUMENTS_ES: Partial<Translations> = {
  documents_failed_open_preview: "No se pudo abrir la vista previa del documento.",
  documents_loading_document: "Cargando documento…",
  documents_preview: "Vista previa",
  portal_documents_analyses: "Análisis",
  portal_documents_cancel: "Cancelar",
  portal_documents_category: "Categoría",
  portal_documents_choose_a_file_first: "Seleccione primero un archivo.",
  portal_documents_conclusions: "Informes médicos",
  portal_documents_confirm_receipt: "Confirmar recepción",
  portal_documents_confirmed: "Confirmado",
  portal_documents_correspondence: "Correspondencia",
  portal_documents_document_receipt_confirmed: "Recepción del documento confirmada.",
  portal_documents_download: "Descargar",
  portal_documents_failed_to_confirm_release: "No se pudo confirmar la recepción.",
  portal_documents_failed_to_download_document: "No se pudo descargar el documento.",
  portal_documents_failed_to_download_uploaded_document: "No se pudo descargar el archivo subido.",
  portal_documents_failed_to_load_documents: "No se pudieron cargar los documentos.",
  portal_documents_failed_to_request_translation: "No se pudo solicitar la traducción.",
  portal_documents_failed_to_upload_document: "No se pudo subir el documento.",
  portal_documents_file: "Archivo",
  portal_documents_filename: "Nombre del archivo",
  portal_documents_fulfilled: "Completados",
  portal_documents_general: "General",
  portal_documents_identity_document: "Documento de identidad",
  portal_documents_insurance_document: "Documento de seguro",
  portal_documents_invoices: "Facturas",
  portal_documents_missing_required_document_one: "Falta {count} documento obligatorio",
  portal_documents_missing_required_document_many: "Faltan {count} documentos obligatorios",
  portal_documents_my_documents: "Mis documentos",
  portal_documents_my_uploads: "Mis archivos subidos",
  portal_documents_needs_confirmation: "Requiere confirmación",
  portal_documents_no_documents_in_this_category: "No hay documentos en esta categoría.",
  portal_documents_no_portal_uploads_yet: "Aún no ha subido archivos.",
  portal_documents_note: "Nota",
  portal_documents_optional_context_for_the_care_team: "Contexto opcional para su equipo médico",
  portal_documents_optional_title: "Título opcional",
  portal_documents_outdated: "Desactualizado",
  portal_documents_pending_confirmations: "Confirmaciones pendientes",
  portal_documents_refresh: "Actualizar",
  portal_documents_released: "Publicado",
  portal_documents_released_at: "Publicado el",
  portal_documents_released_to_me: "Documentos compartidos conmigo",
  portal_documents_request_translation: "Solicitar traducción",
  portal_documents_required_documents: "Documentos obligatorios",
  portal_documents_select_document: "Seleccione un documento",
  portal_documents_send_files_to_the_care_team_payment_proofs_stay_internal_and_can:
    "Envíe archivos de forma segura a su equipo médico.",
  portal_documents_send_request: "Enviar solicitud",
  portal_documents_send_upload: "Subir archivo",
  portal_documents_source: "Origen",
  portal_documents_target_language: "Idioma de destino",
  portal_documents_title: "Título",
  portal_documents_translation: "Traducción",
  portal_documents_translation_request_sent_to_the_care_team:
    "Solicitud de traducción enviada a su equipo médico.",
  portal_documents_translations: "Traducciones",
  portal_documents_upload_documents: "Subir documentos",
  portal_documents_upload_identity_document: "Subir pasaporte / DNI",
  portal_documents_upload_sent_to_the_care_team: "Archivo enviado a su equipo médico.",
  portal_documents_uploaded: "Subido",
  portal_documents_use_the_upload_form_below_to_send_the_missing_items_to_your_care:
    "Utilice el formulario para enviar los documentos pendientes a su equipo médico.",
  portal_documents_your_care_team_will_publish_files_here_once_they_are_cleared_for:
    "Su equipo médico publicará aquí los archivos cuando estén autorizados.",
  portal_documents_your_minimum_document_pack_is_complete:
    "Su paquete de documentos obligatorios está completo.",
};

const PORTAL_DOCUMENTS_UI_EN: Record<string, string> = {
  portal_documents_category_all: "All",
  portal_documents_category_correspondence: "Correspondence",
  portal_documents_category_consents: "Consents",
  portal_documents_category_analyses: "Lab results",
  portal_documents_category_conclusions: "Medical reports",
  portal_documents_category_invoices: "Invoices",
  portal_documents_category_translations: "Translations",
  portal_documents_own_complete_consents_pending: "All your documents have been uploaded.",
  portal_documents_consent_sent_by_gmed: "Consent forms are sent by GMED for signature.",
  portal_translation_language_ru: "Russian",
  portal_translation_language_uk: "Ukrainian",
  portal_translation_language_en: "English",
  portal_translation_language_es: "Spanish",
  portal_translation_language_de: "German",
  portal_upload_types_hint:
    "PDF, images (JPG, PNG, HEIC), Office documents, TXT, CSV, or DICOM up to 25 MB.",
  portal_upload_type_not_allowed: "This file type is not supported.",
  portal_upload_empty_file: "The selected file is empty.",
  portal_upload_too_large: "The file exceeds the 25 MB limit.",
};

const PORTAL_DOCUMENTS_UI_ES: Record<string, string> = {
  portal_documents_category_all: "Todos",
  portal_documents_category_correspondence: "Correspondencia",
  portal_documents_category_consents: "Consentimientos",
  portal_documents_category_analyses: "Análisis",
  portal_documents_category_conclusions: "Informes médicos",
  portal_documents_category_invoices: "Facturas",
  portal_documents_category_translations: "Traducciones",
  portal_documents_own_complete_consents_pending: "Todos sus documentos ya están subidos.",
  portal_documents_consent_sent_by_gmed: "GMED envía los consentimientos para su firma.",
  portal_translation_language_ru: "Ruso",
  portal_translation_language_uk: "Ucraniano",
  portal_translation_language_en: "Inglés",
  portal_translation_language_es: "Español",
  portal_translation_language_de: "Alemán",
  portal_upload_types_hint:
    "PDF, imágenes (JPG, PNG, HEIC), documentos de Office, TXT, CSV o DICOM hasta 25 MB.",
  portal_upload_type_not_allowed: "Este tipo de archivo no está permitido.",
  portal_upload_empty_file: "El archivo seleccionado está vacío.",
  portal_upload_too_large: "El archivo supera el límite de 25 MB.",
};

export function resolvePortalDocumentsTranslations(
  baseT: Translations,
  portalLang: PortalLang,
): Translations {
  if (portalLang === "en") return { ...baseT, ...PORTAL_DOCUMENTS_EN };
  if (portalLang === "es") return { ...baseT, ...PORTAL_DOCUMENTS_ES };
  return baseT;
}

export function resolvePortalDocumentsUiText(
  baseT: Translations,
  portalLang: PortalLang,
  key: string,
): string {
  if (portalLang === "en" && key in PORTAL_DOCUMENTS_UI_EN) return PORTAL_DOCUMENTS_UI_EN[key];
  if (portalLang === "es" && key in PORTAL_DOCUMENTS_UI_ES) return PORTAL_DOCUMENTS_UI_ES[key];
  return baseT.uiText[key] ?? key;
}

function portalDocumentValueLabel(value: string | null | undefined) {
  return sharedPortalDocumentValueLabel(value);
}

function portalDocumentSourceLabel(
  source: string | null | undefined,
  clinic: string | null | undefined,
) {
  return sharedPortalDocumentSourceLabel(source, clinic);
}

const PORTAL_DOCUMENTS_LANGUAGE_HELPERS = {
  portalDocumentSourceLabel,
  portalDocumentValueLabel,
};

export function usePortalDocumentLanguageHelpers() {
  return useLanguageBound(PORTAL_DOCUMENTS_LANGUAGE_HELPERS);
}
