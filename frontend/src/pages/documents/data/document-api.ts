import { apiFetch, apiFetchFile } from "@/lib/api";
import { trackSessionObjectUrl, trackSessionWindow, untrackSessionObjectUrl } from "@/lib/session-bound-resources";

import type {
  AppointmentOption,
  CategoriesResponse,
  DocumentItem,
  DocumentShare,
  DocumentTextExtraction,
  FrameworkContractOption,
  DocumentTranslation,
  DocumentTranslationPreview,
  GenerateDocumentResponse,
  MachineTranslationCapability,
  MachineTranslationDraft,
  OrderOption,
  PatientOption,
  ProviderOption,
  StaffOption,
  TemplateCatalogResponse,
  TemplateTextBlock,
  TranslationRequest,
  UploadDocumentResponse,
} from "../model/types";
import type { DocumentRelationSource } from "../model/document-bindings";

type JsonPayload = Record<string, unknown>;

const DOCUMENT_LOOKUPS_CACHE_TTL_MS = 60_000;
const DOCUMENT_STATIC_META_CACHE_TTL_MS = 300_000;
const OBJECT_URL_REVOCATION_DELAY_MS = 60_000;

export type DocumentLookups = {
  patients: PatientOption[];
  providers: ProviderOption[];
  staff: StaffOption[];
  categories: CategoriesResponse["categories"];
  arts: string[];
  templates: TemplateCatalogResponse["templates"];
  textBlocks: TemplateTextBlock[];
};

export type PatientDocumentContext = {
  orders: OrderOption[];
  appointments: AppointmentOption[];
  frameworkContracts: FrameworkContractOption[] | null;
  profile: PatientDocumentProfile | null;
  relations: DocumentRelationSource[];
};

export type PatientDocumentProfile = {
  birth_date?: string | null;
  gender?: string | null;
  address_city?: string | null;
  address_country?: string | null;
  address_supplement?: string | null;
  address_street?: string | null;
  address_zip?: string | null;
  email?: string | null;
  intake_profile?: {
    trusted_contacts?: unknown;
  } | null;
  nationality?: string | null;
  phone_primary?: string | null;
  residence_country?: string | null;
};

export type DocumentDetailBundle = {
  detail: DocumentItem;
  shares: DocumentShare[];
  versions: DocumentItem[];
  translationRequests: TranslationRequest[];
  textExtraction: DocumentTextExtraction | null;
};

export type DocumentPreviewObjectUrl = {
  contentType: string;
  url: string;
  pdfData?: ArrayBuffer;
};

function normalizedMime(contentType?: string | null) {
  return contentType?.split(";", 1)[0]?.trim().toLowerCase() ?? "";
}

const INLINE_PREVIEW_IMAGE_TYPES = new Set([
  "image/png",
  "image/jpeg",
  "image/gif",
  "image/webp",
  "image/bmp",
  "image/avif",
  "image/tiff",
  "image/heic",
  "image/heif",
]);

function isTextualPreviewType(mime: string) {
  return (
    mime.startsWith("text/") ||
    mime.endsWith("/xml") ||
    mime.endsWith("+xml") ||
    mime === "application/json" ||
    mime === "application/javascript" ||
    mime === "application/ecmascript"
  );
}

export function supportsInlineDocumentPreview(contentType?: string | null) {
  const mime = normalizedMime(contentType);
  return mime === "application/pdf" || mime === "text/plain" || INLINE_PREVIEW_IMAGE_TYPES.has(mime);
}

export function documentPreviewSandbox(contentType?: string) {
  const mime = normalizedMime(contentType);
  if (mime === "application/pdf") return undefined;
  return mime === "text/plain" || INLINE_PREVIEW_IMAGE_TYPES.has(mime) ? "" : "allow-downloads";
}

export async function pdfPreviewBlob(blob: Blob): Promise<Blob | null> {
  const head = await blob.slice(0, 1024).text();
  return head.includes("%PDF-") ? new Blob([blob], { type: "application/pdf" }) : null;
}

function postJson<T>(path: string, payload: JsonPayload, timeoutMs?: number) {
  return apiFetch<T>(path, {
    method: "POST",
    body: JSON.stringify(payload),
    ...(timeoutMs ? { timeoutMs } : {}),
  });
}

const MACHINE_TRANSLATION_TIMEOUT_MS = 180_000;

function post(path: string) {
  return apiFetch<{ ok: boolean }>(path, { method: "POST" });
}

export async function fetchDocumentBlob(
  id: string,
  noStore = false,
  signal?: AbortSignal,
) {
  const options: { cache?: RequestCache; signal?: AbortSignal } = {};
  if (noStore) options.cache = "no-store";
  if (signal) options.signal = signal;
  return apiFetchFile(`/documents/${id}/download`, options);
}

async function safePreviewBlob(blob: Blob, contentType: string, filename?: string | null) {
  const mime = normalizedMime(contentType);
  if (mime === "application/pdf") {
    return (await pdfPreviewBlob(blob)) ?? new Blob([blob], { type: "application/octet-stream" });
  }
  if (INLINE_PREVIEW_IMAGE_TYPES.has(mime)) return new Blob([blob], { type: mime });
  const charset = mime === "text/plain" ? /charset=([\w-]+)/i.exec(contentType)?.[1] : undefined;
  if (charset) return new Blob([blob], { type: `text/plain;charset=${charset.toLowerCase()}` });
  const invoiceXmlDownload = mime === "application/octet-stream"
    && filename?.toLowerCase().endsWith(".xml");
  if (isTextualPreviewType(mime) || invoiceXmlDownload) {
    return new Blob([await blob.text()], { type: "text/plain;charset=utf-8" });
  }
  return new Blob([blob], { type: "application/octet-stream" });
}

function navigateWindowToBlob(openedWindow: Window, blob: Blob) {
  const url = URL.createObjectURL(blob);
  try {
    trackSessionObjectUrl(url);
    openedWindow.location.href = url;
  } catch (error) {
    untrackSessionObjectUrl(url);
    URL.revokeObjectURL(url);
    throw error;
  } finally {
    window.setTimeout(() => {
      untrackSessionObjectUrl(url);
      URL.revokeObjectURL(url);
    }, OBJECT_URL_REVOCATION_DELAY_MS);
  }
}

function openBlobPreviewWindow(previewWindow: Window | null, blob: Blob) {
  const openedWindow = previewWindow ?? window.open("", "_blank");
  if (!openedWindow) return false;
  openedWindow.opener = null;
  trackSessionWindow(openedWindow);
  navigateWindowToBlob(openedWindow, blob);
  return true;
}

function downloadFilename(filename: string, contentType: string) {
  const normalizedFilename = filename.trim() || "document";
  const normalizedContentType = contentType
    .split(";", 1)[0]
    ?.trim()
    .toLowerCase();
  if (normalizedContentType !== "application/pdf") return normalizedFilename;
  if (/\.pdf$/i.test(normalizedFilename)) return normalizedFilename;

  const filenameWithoutExtension = normalizedFilename.replace(
    /\.[a-z0-9]{1,10}$/i,
    "",
  );
  return `${filenameWithoutExtension || "document"}.pdf`;
}

export async function downloadDocumentFile(id: string, filename: string) {
  const { blob, contentType } = await fetchDocumentBlob(id, true);
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = downloadFilename(filename, contentType);
  document.body.appendChild(link);
  link.click();
  link.remove();
  window.setTimeout(
    () => URL.revokeObjectURL(url),
    OBJECT_URL_REVOCATION_DELAY_MS,
  );
}

export async function openDocumentPreview(
  id: string,
  popupBlockedMessage: string,
  previewWindow?: Window | null,
) {
  const targetWindow = previewWindow ?? window.open("", "_blank");
  if (!targetWindow) {
    throw new Error(popupBlockedMessage);
  }
  try {
    const { blob, contentType, filename } = await fetchDocumentBlob(id, true);
    const opened = openBlobPreviewWindow(
      targetWindow,
      await safePreviewBlob(blob, contentType, filename ?? undefined),
    );
    if (!opened) {
      targetWindow.close();
      throw new Error(popupBlockedMessage);
    }
  } catch (error) {
    targetWindow.close();
    throw error;
  }
}

export async function createPreviewObjectUrlFromFile(file: {
  blob: Blob;
  contentType: string;
  filename?: string | null;
}): Promise<DocumentPreviewObjectUrl> {
  const previewBlob = await safePreviewBlob(
    file.blob,
    file.contentType,
    file.filename ?? undefined,
  );
  const previewType = previewBlob.type || "application/octet-stream";
  const pdfData = previewType === "application/pdf"
    ? await previewBlob.arrayBuffer()
    : undefined;
  // Owned by callers via revokeDocumentPreviewObjectUrl() and tracked for session teardown via trackSessionObjectUrl().
  // react-doctor-disable-next-line react-doctor/no-create-object-url-without-revoke
  const url = URL.createObjectURL(previewBlob);
  try {
    trackSessionObjectUrl(url);
  } catch (error) {
    URL.revokeObjectURL(url);
    throw error;
  }

  return {
    contentType: previewType,
    url,
    ...(pdfData !== undefined ? { pdfData } : {}),
  };
}

export async function createDocumentPreviewObjectUrl(
  id: string,
  signal?: AbortSignal,
): Promise<DocumentPreviewObjectUrl> {
  return createPreviewObjectUrlFromFile(await fetchDocumentBlob(id, true, signal));
}

export function revokeDocumentPreviewObjectUrl(url: string) {
  untrackSessionObjectUrl(url);
  URL.revokeObjectURL(url);
}

export async function fetchDocumentLookups(
  canManage: boolean,
  canViewProviders: boolean = canManage,
): Promise<DocumentLookups> {
  const [
    patients,
    providers,
    staff,
    categoriesResponse,
    templateCatalogResponse,
  ] = await Promise.all([
    apiFetch<PatientOption[]>("/patients?active_only=true", {
      cacheTtlMs: DOCUMENT_LOOKUPS_CACHE_TTL_MS,
    }).catch(() => []),
    canViewProviders
      ? apiFetch<ProviderOption[]>("/providers?active_only=true", {
          cacheTtlMs: DOCUMENT_LOOKUPS_CACHE_TTL_MS,
        }).catch(() => [])
      : Promise.resolve([]),
    apiFetch<StaffOption[]>("/documents/meta/staff", {
      cacheTtlMs: DOCUMENT_STATIC_META_CACHE_TTL_MS,
    }).catch(() => []),
    apiFetch<CategoriesResponse>("/documents/meta/categories", {
      cacheTtlMs: DOCUMENT_STATIC_META_CACHE_TTL_MS,
    }).catch(() => ({
      categories: [],
      arts: [],
    })),
    canManage
      ? apiFetch<TemplateCatalogResponse>("/documents/templates", {
          cacheTtlMs: DOCUMENT_STATIC_META_CACHE_TTL_MS,
        }).catch(() => ({
          templates: [],
          text_blocks: [],
        }))
      : Promise.resolve({ templates: [], text_blocks: [] }),
  ]);
  return {
    patients,
    providers,
    staff,
    categories: categoriesResponse.categories,
    arts: categoriesResponse.arts,
    templates: templateCatalogResponse.templates,
    textBlocks: templateCatalogResponse.text_blocks,
  };
}

export function fetchDocumentCategories() {
  return apiFetch<CategoriesResponse>("/documents/meta/categories", {
    cacheTtlMs: DOCUMENT_STATIC_META_CACHE_TTL_MS,
  });
}

export function fetchDocuments(path: string) {
  return apiFetch<DocumentItem[]>(path);
}

export const DOCUMENT_LIST_PAGE_SIZE = 300;

export type DocumentListPage = {
  items: DocumentItem[];
  offset: number;
  has_more: boolean;
};

export async function fetchDocumentListPage(
  path: string,
  offset: number,
  signal?: AbortSignal,
): Promise<DocumentListPage> {
  const separator = path.includes("?") ? "&" : "?";
  const params = new URLSearchParams({
    paged: "true",
    offset: String(offset),
    limit: String(DOCUMENT_LIST_PAGE_SIZE),
  });
  const url = `${path}${separator}${params.toString()}`;
  const page = signal
    ? await apiFetch<DocumentListPage | DocumentItem[]>(url, { signal })
    : await apiFetch<DocumentListPage | DocumentItem[]>(url);
  if (Array.isArray(page)) return { items: page, offset, has_more: false };
  return {
    items: Array.isArray(page.items) ? page.items : [],
    offset: page.offset ?? offset,
    has_more: page.has_more === true,
  };
}

export function fetchDocumentIntakeQueue(signal?: AbortSignal) {
  return signal
    ? apiFetch<DocumentItem[]>("/documents/intake-queue", { signal })
    : apiFetch<DocumentItem[]>("/documents/intake-queue");
}

export async function fetchDocumentDetailBundle(
  id: string,
  canViewShares: boolean,
  signal?: AbortSignal,
): Promise<DocumentDetailBundle> {
  const opts = signal ? { signal } : undefined;
  const [detail, shares, versions, translationRequests, textExtraction] =
    await Promise.all([
      apiFetch<DocumentItem>(`/documents/${id}`, opts),
      canViewShares
        ? apiFetch<DocumentShare[]>(`/documents/${id}/shares`, opts).catch(() => [])
        : Promise.resolve([]),
      apiFetch<DocumentItem[]>(`/documents/${id}/versions`, opts).catch(() => []),
      apiFetch<TranslationRequest[]>(
        `/documents/${id}/translation-requests`,
        opts,
      ).catch(() => []),
      apiFetch<DocumentTextExtraction>(
        `/documents/${id}/text-extraction`,
        opts,
      ).catch(() => null),
    ]);
  return { detail, shares, versions, translationRequests, textExtraction };
}

export async function fetchPatientDocumentContext(
  patientId: string,
  signal?: AbortSignal,
): Promise<PatientDocumentContext> {
  const opts = signal ? { signal } : undefined;
  const [orders, appointments, frameworkContracts, profile, relations] = await Promise.all(
    [
      apiFetch<OrderOption[]>(`/orders?patient_id=${patientId}`, opts).catch(
        () => [],
      ),
      apiFetch<AppointmentOption[]>(
        `/appointments?patient_id=${patientId}`,
        opts,
      ).catch(() => []),
      apiFetch<FrameworkContractOption[]>(
        `/patients/${patientId}/framework-contracts`,
        opts,
      ).catch(() => null),
      apiFetch<PatientDocumentProfile>(`/patients/${patientId}`, opts).catch(
        () => null,
      ),
      apiFetch<DocumentRelationSource[]>(`/patients/${patientId}/relations`, opts).catch(
        () => [] as DocumentRelationSource[],
      ),
    ],
  );
  return {
    orders,
    appointments,
    frameworkContracts,
    profile,
    relations: Array.isArray(relations) ? relations : [],
  };
}

export function uploadDocument(formData: FormData) {
  return apiFetch<UploadDocumentResponse>("/documents/upload", {
    method: "POST",
    body: formData,
    timeoutMs: 120_000,
  });
}

export function updateDocument(id: string, payload: JsonPayload) {
  return postJson<{ ok: boolean }>(`/documents/${id}/update`, payload);
}

export type DocumentComplianceKind =
  | "dsgvo"
  | "confidentiality_release"
  | "identity"
  | "framework_contract"
  | "enhanced_due_diligence"
  | "cost_coverage_declaration"
  | "other";

export type MarkDocumentSignedResponse = {
  ok: boolean;
  document_id: string;
  signed_at: string;
  compliance_kind: DocumentComplianceKind;
  patient_id: string | null;
  lead_id?: string | null;
  compliance_updated: boolean;
};

export function markDocumentSigned(
  id: string,
  complianceKind: DocumentComplianceKind,
  signedAt?: string,
) {
  return postJson<MarkDocumentSignedResponse>(`/documents/${id}/mark-signed`, {
    compliance_kind: complianceKind,
    ...(signedAt ? { signed_at: signedAt } : {}),
  });
}

export function generateDocument(payload: JsonPayload) {
  return postJson<GenerateDocumentResponse>("/documents/generate", payload);
}

export function fetchDocument(id: string) {
  return apiFetch<DocumentItem>(`/documents/${id}`);
}

export function fetchDocumentShares(id: string) {
  return apiFetch<DocumentShare[]>(`/documents/${id}/shares`);
}

export function fetchDocumentVersions(id: string) {
  return apiFetch<DocumentItem[]>(`/documents/${id}/versions`);
}

export function fetchTranslationRequests(documentId: string) {
  return apiFetch<TranslationRequest[]>(
    `/documents/${documentId}/translation-requests`,
  );
}

export type TranslationQueueStatusFilter = "open" | "completed" | "cancelled" | "all";

const translationQueueStatusParams: Record<TranslationQueueStatusFilter, string> = {
  open: "pending,in_progress",
  completed: "completed",
  cancelled: "cancelled",
  all: "pending,in_progress,completed,cancelled",
};

export function fetchTranslationRequestQueue(
  status: TranslationQueueStatusFilter = "open",
  signal?: AbortSignal,
) {
  const url = `/documents/translation-requests?status=${translationQueueStatusParams[status]}`;
  return signal
    ? apiFetch<TranslationRequest[]>(url, { signal })
    : apiFetch<TranslationRequest[]>(url);
}

export function fetchDocumentUploadAccess(signal?: AbortSignal) {
  return apiFetch<{ can_upload: boolean }>("/documents/meta/upload-access", {
    cache: "no-store",
    ...(signal ? { signal } : {}),
  });
}

export function createTranslationRequest(
  documentId: string,
  payload: JsonPayload,
) {
  return postJson<void>(
    `/documents/${documentId}/translation-requests`,
    payload,
  );
}

export function runDocumentTextExtraction(documentId: string) {
  return postJson<DocumentTextExtraction>(
    `/documents/${documentId}/text-extraction/run`,
    {},
  );
}

export function updateTranslationRequest(
  requestId: string,
  payload: JsonPayload,
) {
  return postJson<TranslationRequest>(
    `/documents/translation-requests/${requestId}/update`,
    payload,
  );
}

export function fetchDocumentTranslations(documentId: string) {
  return apiFetch<DocumentTranslation[]>(`/documents/${documentId}/translations`, {
    cache: "no-store",
  });
}

export function previewDocumentTranslation(
  documentId: string,
  payload: { source_language: string | null; target_language: string },
) {
  return postJson<DocumentTranslationPreview>(
    `/documents/${documentId}/translations/preview`,
    payload,
    MACHINE_TRANSLATION_TIMEOUT_MS,
  );
}

export function createDocumentTranslation(
  documentId: string,
  payload: {
    source_language: string | null;
    target_language: string;
    source_text: string | null;
    translated_text: string;
    provider: "local" | "manual";
    auto_name?: string | null;
  },
) {
  return postJson<DocumentTranslation>(
    `/documents/${documentId}/translations`,
    payload,
  );
}

export function renderDocumentTranslationPdf(
  documentId: string,
  payload: { translated_text?: string } = {},
) {
  return postJson<{ id: string; translation_id: string; replaces_document_id: string; auto_name: string; original_filename: string }>(
    `/documents/${documentId}/translations/render-pdf`,
    payload,
  );
}

export function fetchMachineTranslationCapability() {
  return apiFetch<MachineTranslationCapability>(
    "/documents/translation-requests/machine-translation",
  );
}

export function createMachineTranslationDraft(
  requestId: string,
  payload: { source_text: string | null; source_language: string | null },
) {
  return postJson<MachineTranslationDraft>(
    `/documents/translation-requests/${requestId}/machine-draft`,
    payload,
    MACHINE_TRANSLATION_TIMEOUT_MS,
  );
}

export function createBulkDocumentShares(
  documentIds: string[],
  payload: JsonPayload,
) {
  return postJson<{ ok: boolean }>("/documents/shares/bulk", {
    document_ids: documentIds,
    ...payload,
  });
}

export function createDocumentShare(documentId: string, payload: JsonPayload) {
  return postJson<{ ok: boolean }>(`/documents/${documentId}/shares`, payload);
}

export function revokeDocumentShare(documentId: string, shareId: string) {
  return post(`/documents/${documentId}/shares/${shareId}/revoke`);
}

export function confirmDocumentShare(documentId: string, shareId: string) {
  return post(`/documents/${documentId}/shares/${shareId}/confirm`);
}

export function releaseDocumentToPortal(documentId: string) {
  return postJson<void>(`/documents/${documentId}/portal-release`, {
    channel: "patient_portal",
    requires_confirmation: true,
  });
}

export function revokeDocumentPortalRelease(documentId: string) {
  return post(`/documents/${documentId}/portal-release/revoke`);
}

export function deleteStoredDocumentFile(documentId: string, reason: string) {
  return postJson<{ ok: boolean; document: DocumentItem }>(
    `/documents/${documentId}/delete`,
    { reason },
  );
}
