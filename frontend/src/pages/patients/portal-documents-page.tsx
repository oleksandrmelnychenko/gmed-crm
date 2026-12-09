import { portalFilterClass } from "@/components/ui/portal-tab-style";
import { HeadingMarker, SectionHeading } from "@/components/ui/section-heading";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { startTransition, useCallback, useEffect, useMemo, useReducer, useRef, useState, type FormEvent } from "react";
import {
  ClipboardCheck,
  ClipboardList,
  Download,
  Eye,
  Files,
  FileSearch,
  FileText,
  FileUp,
  FileWarning,
  FlaskConical,
  FolderOpen,
  IdCard,
  Languages,
  LoaderCircle,
  Mail,
  Receipt,
  RefreshCw,
  Upload,
} from "lucide-react";

import { AdminDialogScaffold } from "@/components/admin-dialog-scaffold";
import { PortalSection as Section, PortalComplete, PortalDateChip } from "./ui/portal-page-layout";
import { Button } from "@/components/ui/button";
import { StatusChip } from "@/components/ui/status-chip";
import { FilePicker } from "@/components/ui/file-picker";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  Banner,
  CountBadge,
  EmptyCell,
  Field,
  ListItem,
  PageHeader,
  StatusBadge,
  SuccessBanner,
  TabLoader,
  TabShell,
  inputClass,
  selectClass,
  textareaClass,
  tokens,
} from "@/components/ui-shell";
import { clearApiCache } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { formatPluralCount, useLang, useLanguageBound } from "@/lib/i18n";
import { useRealtimeSubscription } from "@/lib/realtime";
import { localizeRequiredDocumentLabel } from "@/lib/required-document-labels";
import { portalRequiredDocumentProgress } from "./model/portal-required-documents";
import {
  PORTAL_TRANSLATION_LANGUAGE_KEYS,
  PORTAL_TRANSLATION_LANGUAGES,
  portalTranslationDefaultLanguage,
} from "./model/portal-translation-languages";
import {
  PORTAL_UPLOAD_ACCEPT,
  PORTAL_UPLOAD_PROBLEM_KEYS,
  portalUploadProblem,
} from "./model/portal-upload-types";
import {
  confirmPortalDocument,
  fetchPortalDocumentsWorkspace,
  requestPortalDocumentTranslation,
  uploadPortalDocument,
} from "@/pages/patients/data/portal-api";
import {
  PORTAL_DOCUMENT_CATEGORY_TABS,
  portalDocumentCategoryKey,
  type PortalDocumentCategoryKey,
} from "@/pages/patients/model/portal-document-categories";
import {
  revokeDocumentPreviewObjectUrl,
  supportsInlineDocumentPreview,
} from "@/pages/documents/data/document-api";
import { DocumentPreviewSurface } from "@/pages/documents/ui/document-preview-surface";
import {
  createPortalDocumentPreview,
  createPortalUploadPreview,
  documentTone,
  downloadPortalDocument,
  downloadPortalUpload,
  portalDocumentSourceLabel as sharedPortalDocumentSourceLabel,
  portalDocumentValueLabel as sharedPortalDocumentValueLabel,
  translationRequestTone,
  uploadedDocumentTone,
  usePortalLabels,
} from "@/pages/patients/model/portal-shared";
import type {
  PortalDocumentAlertsSummary,
  PortalDocumentItem,
  PortalTranslationRequestItem,
  PortalUploadedDocumentItem,
} from "@/pages/patients/model/portal-shared";
import { cn } from "@/lib/utils";

const PORTAL_DOCUMENT_REALTIME_EVENTS = [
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

function portalDocumentValueLabel(
  value: string | null | undefined,
) {
  return sharedPortalDocumentValueLabel(value);
}

function portalDocumentSourceLabel(
  source: string | null | undefined,
  clinic: string | null | undefined,
) {
  return sharedPortalDocumentSourceLabel(source, clinic);
}

/**
 * Upload kind for an identity document. The server stores it as a passport
 * scan in the identity category, which the required "passport" document
 * accepts; the care team still checks the file.
 */
const IDENTITY_UPLOAD_KIND = "identity_document";

/** Required-document rules that ask for the patient's passport or ID card. */
const IDENTITY_RULE_KEYS = new Set([
  "passport",
  "reisepass",
  "passport_scan",
  "identity",
  "identity_document",
  "id_card",
  "personalausweis",
]);

function isIdentityRuleKey(key: string) {
  return IDENTITY_RULE_KEYS.has(key.trim().toLowerCase().replace(/[\s-]+/g, "_"));
}

type PortalDocumentPreview = {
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

interface PatientDocumentsState {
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

type PatientDocumentsAction =
  | Partial<PatientDocumentsState>
  | ((current: PatientDocumentsState) => Partial<PatientDocumentsState>);

const INITIAL_PATIENT_DOCUMENTS_STATE: PatientDocumentsState = {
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

function patientDocumentsReducer(
  current: PatientDocumentsState,
  action: PatientDocumentsAction,
): PatientDocumentsState {
  const patch = typeof action === "function" ? action(current) : action;
  return {
    ...current,
    ...patch,
  };
}

type PatientDocumentsPageProps = {
  /** Optional preloaded workspace (used by tests to render the loaded view). */
  initialWorkspace?: Awaited<ReturnType<typeof fetchPortalDocumentsWorkspace>>;
};

function usePatientDocumentsPageContent({ initialWorkspace }: PatientDocumentsPageProps = {}) {
  const {
    formatPortalFileSize,
    portalDocumentTypeLabels,
    portalStatusLabel,
  } = usePortalLabels();
  const { portalDocumentSourceLabel, portalDocumentValueLabel } = useLanguageHelpers();
  const { lang, t } = useLang();
  const { user } = useAuth();
  // A translation is usually wanted into the patient's own language (owner
  // decision 2026-11-10): the dialog starts with it.
  const ownTranslationLanguage = portalTranslationDefaultLanguage(user?.preferred_language, lang);
  const uploadFileInputRef = useRef<HTMLInputElement>(null);
  const renameTimersRef = useRef<number[]>([]);
  const previewUrlRef = useRef<string | null>(null);
  const previewRequestRef = useRef(0);
  const [preview, setPreview] = useState<PortalDocumentPreview | null>(null);
  const [previewBusy, setPreviewBusy] = useState(false);
  const [previewError, setPreviewError] = useState("");
  // Every read of the documents workspace takes a number; only the newest
  // answer is shown. A list request that started before an upload and answers
  // after it no longer replaces the list with the new file by the old one
  // (QA B-10 d: "Meine hochgeladenen Dateien" stayed empty after sending).
  const workspaceRequestRef = useRef(0);
  useEffect(() => {
    return () => {
      for (const timerId of renameTimersRef.current) {
        window.clearTimeout(timerId);
      }
      renameTimersRef.current = [];
      previewRequestRef.current += 1;
      if (previewUrlRef.current) {
        revokeDocumentPreviewObjectUrl(previewUrlRef.current);
        previewUrlRef.current = null;
      }
    };
  }, []);
  const [documentsState, dispatchDocumentsState] = useReducer(
    patientDocumentsReducer,
    initialWorkspace,
    (workspace) =>
      workspace
        ? {
            ...INITIAL_PATIENT_DOCUMENTS_STATE,
            documents: workspace.releasedDocuments,
            documentAlerts: workspace.documentAlerts,
            uploads: workspace.uploadedDocuments,
            translationRequests: workspace.translationRequests,
            loading: false,
          }
        : INITIAL_PATIENT_DOCUMENTS_STATE,
  );
  const {
    activeCategory,
    busyId,
    documentAlerts,
    documents,
    error,
    loading,
    notice,
    refreshing,
    translationBusy,
    translationDocument,
    translationError,
    translationLanguage,
    translationNote,
    translationRequests,
    uploadOpen,
    uploadBusy,
    uploadError,
    uploadFile,
    uploadKind,
    uploadName,
    uploadNotes,
    uploads,
    version,
  } = documentsState;
  const l = useCallback((key: string) => t.uiText[key] ?? key, [t]);
  const requiredProgress = portalRequiredDocumentProgress(
    documentAlerts ?? { required_documents: [], missing_documents: [] },
  );

  useRealtimeSubscription(PORTAL_DOCUMENT_REALTIME_EVENTS, () => {
    clearApiCache("/me/documents");
    clearApiCache("/me/document-alerts");
    clearApiCache("/me/translation-requests");
    dispatchDocumentsState((current) => ({ version: current.version + 1 }));
  });

  useEffect(() => {
    let cancelled = false;

    async function load() {
      const request = ++workspaceRequestRef.current;
      dispatchDocumentsState((current) => ({
        refreshing: !current.loading,
        error: "",
      }));

      try {
        const workspace = await fetchPortalDocumentsWorkspace();
        if (cancelled || request !== workspaceRequestRef.current) return;
        startTransition(() =>
          dispatchDocumentsState({
            documents: workspace.releasedDocuments,
            documentAlerts: workspace.documentAlerts,
            uploads: workspace.uploadedDocuments,
            translationRequests: workspace.translationRequests,
            error: "",
            loading: false,
            refreshing: false,
          }),
        );
      } catch (err) {
        if (cancelled || request !== workspaceRequestRef.current) return;
        dispatchDocumentsState({
          error: err instanceof Error ? err.message : t.portal_documents_failed_to_load_documents,
          loading: false,
          refreshing: false,
        });
      }
    }

    void load();
    return () => {
      cancelled = true;
    };
  }, [t.portal_documents_failed_to_load_documents, version]);

  const pending = useMemo(
    () => documents.filter((item) => item.requires_confirmation && !item.confirmed).length,
    [documents],
  );
  const categoryCounts = useMemo(() => {
    const counts = new Map<PortalDocumentCategoryKey, number>([["all", documents.length]]);
    for (const item of documents) {
      const key = portalDocumentCategoryKey(item);
      counts.set(key, (counts.get(key) ?? 0) + 1);
    }
    return counts;
  }, [documents]);
  const visibleDocuments = useMemo(
    () =>
      activeCategory === "all"
        ? documents
        : documents.filter((item) => portalDocumentCategoryKey(item) === activeCategory),
    [activeCategory, documents],
  );

  async function handleUpload(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!uploadFile) {
      dispatchDocumentsState({ uploadError: t.portal_documents_choose_a_file_first });
      return;
    }
    // Documents only: a program, a script or an empty file is not sent at all
    // (the server refuses them too).
    const problem = portalUploadProblem(uploadFile);
    if (problem) {
      dispatchDocumentsState({ uploadError: l(PORTAL_UPLOAD_PROBLEM_KEYS[problem]) });
      return;
    }

    dispatchDocumentsState({ uploadBusy: true, uploadError: "", notice: "" });

    try {
      const formData = new FormData();
      formData.set("file", uploadFile);
      formData.set("upload_kind", uploadKind);
      if (uploadName.trim()) {
        formData.set("auto_name", uploadName.trim());
      }
      if (uploadNotes.trim()) {
        formData.set("notes", uploadNotes.trim());
      }

      await uploadPortalDocument(formData);

      // The file input is not controlled by React: clear it, or the sent file
      // stays selected and a second click sends it again.
      if (uploadFileInputRef.current) uploadFileInputRef.current.value = "";
      dispatchDocumentsState({
        uploadOpen: false,
        notice: t.portal_documents_upload_sent_to_the_care_team,
        uploadFile: null,
        uploadName: "",
        uploadNotes: "",
        uploadKind: "general",
        uploadBusy: false,
      });
      // Show the new file and the required-document state at once, past the
      // client cache and any list request that started before the upload.
      const request = ++workspaceRequestRef.current;
      try {
        const workspace = await fetchPortalDocumentsWorkspace({ forceFresh: true });
        if (request === workspaceRequestRef.current) {
          startTransition(() =>
            dispatchDocumentsState({
              documents: workspace.releasedDocuments,
              documentAlerts: workspace.documentAlerts,
              uploads: workspace.uploadedDocuments,
              translationRequests: workspace.translationRequests,
              loading: false,
              refreshing: false,
            }),
          );
        }
      } catch {
        if (request === workspaceRequestRef.current) {
          dispatchDocumentsState((current) => ({ version: current.version + 1 }));
        }
      }
      // The automatic file name arrives a little later.
      const scheduleRenameRefresh = (delayMs: number) => {
        const timerId = window.setTimeout(() => {
          renameTimersRef.current = renameTimersRef.current.filter((id) => id !== timerId);
          clearApiCache("/me/documents");
          clearApiCache("/me/uploads");
          dispatchDocumentsState((current) => ({ version: current.version + 1 }));
        }, delayMs);
        renameTimersRef.current.push(timerId);
      };
      scheduleRenameRefresh(3_500);
      scheduleRenameRefresh(10_000);
    } catch (err) {
      dispatchDocumentsState({
        uploadError: err instanceof Error ? err.message : t.portal_documents_failed_to_upload_document,
        uploadBusy: false,
      });
    }
  }

  useEffect(() => {
    if (!uploadOpen || uploadKind !== IDENTITY_UPLOAD_KIND) return;
    const frame = requestAnimationFrame(() => uploadFileInputRef.current?.focus());
    return () => cancelAnimationFrame(frame);
  }, [uploadOpen, uploadKind]);

  /** The missing passport: pick the identity category and go to the file field. */
  function startIdentityUpload() {
    dispatchDocumentsState({ uploadOpen: true, uploadKind: IDENTITY_UPLOAD_KIND, uploadError: "" });
  }

  async function handleConfirm(documentId: string) {
    dispatchDocumentsState({ busyId: documentId, notice: "", error: "" });

    try {
      await confirmPortalDocument(documentId);
      clearApiCache("/me/documents");
      clearApiCache("/me/document-alerts");
      dispatchDocumentsState((current) => ({
        busyId: null,
        notice: t.portal_documents_document_receipt_confirmed,
        version: current.version + 1,
      }));
    } catch (err) {
      dispatchDocumentsState({
        busyId: null,
        error: err instanceof Error ? err.message : t.portal_documents_failed_to_confirm_release,
      });
    }
  }

  async function handleDownload(item: PortalDocumentItem) {
    dispatchDocumentsState({ busyId: item.id, notice: "", error: "" });

    try {
      await downloadPortalDocument(item.id, item.original_filename ?? item.auto_name);
    } catch (err) {
      dispatchDocumentsState({
        error: err instanceof Error ? err.message : t.portal_documents_failed_to_download_document,
      });
    }
    dispatchDocumentsState({ busyId: null });
  }

  function openTranslationDialog(item: PortalDocumentItem) {
    dispatchDocumentsState({
      translationDocument: item,
      translationLanguage: ownTranslationLanguage,
      translationNote: "",
      translationError: "",
    });
  }

  async function handleRequestTranslation() {
    if (!translationDocument) return;

    dispatchDocumentsState({ translationBusy: true, translationError: "", notice: "" });

    try {
      await requestPortalDocumentTranslation(translationDocument.id, {
        requested_language: translationLanguage,
        note: translationNote.trim() || undefined,
      });
      clearApiCache("/me/translation-requests");
      dispatchDocumentsState((current) => ({
        notice: t.portal_documents_translation_request_sent_to_the_care_team,
        translationDocument: null,
        translationBusy: false,
        version: current.version + 1,
      }));
    } catch (err) {
      dispatchDocumentsState({
        translationError: err instanceof Error ? err.message : t.portal_documents_failed_to_request_translation,
        translationBusy: false,
      });
    }
  }

  function closePreview() {
    previewRequestRef.current += 1;
    if (previewUrlRef.current) {
      revokeDocumentPreviewObjectUrl(previewUrlRef.current);
      previewUrlRef.current = null;
    }
    setPreview(null);
    setPreviewBusy(false);
    setPreviewError("");
  }

  async function openPreview(
    target:
      | { kind: "released"; item: PortalDocumentItem }
      | { kind: "upload"; item: PortalUploadedDocumentItem },
  ) {
    const requestId = previewRequestRef.current + 1;
    previewRequestRef.current = requestId;
    if (previewUrlRef.current) {
      revokeDocumentPreviewObjectUrl(previewUrlRef.current);
      previewUrlRef.current = null;
    }

    const filename = target.item.original_filename ?? target.item.auto_name;
    const basePreview: PortalDocumentPreview =
      target.kind === "released"
        ? {
            kind: "released",
            id: target.item.id,
            title: target.item.auto_name,
            filename,
            releasedItem: target.item,
          }
        : {
            kind: "upload",
            id: target.item.id,
            title: target.item.auto_name,
            filename,
            uploadItem: target.item,
          };

    setPreview(basePreview);
    setPreviewBusy(true);
    setPreviewError("");

    try {
      const loaded =
        target.kind === "released"
          ? await createPortalDocumentPreview(target.item.id)
          : await createPortalUploadPreview(target.item.id);
      if (previewRequestRef.current !== requestId) {
        revokeDocumentPreviewObjectUrl(loaded.url);
        return;
      }
      previewUrlRef.current = loaded.url;
      setPreview({
        ...basePreview,
        contentType: loaded.contentType,
        url: loaded.url,
        pdfData: loaded.pdfData,
      });
    } catch (err) {
      if (previewRequestRef.current === requestId) {
        setPreviewError(
          err instanceof Error && err.message
            ? err.message
            : t.documents_failed_open_preview,
        );
      }
    } finally {
      if (previewRequestRef.current === requestId) {
        setPreviewBusy(false);
      }
    }
  }

  const activePreviewReleasedItem =
    preview?.kind === "released"
      ? (documents.find((doc) => doc.id === preview.id) ?? preview.releasedItem ?? null)
      : null;
  const activePreviewUploadItem =
    preview?.kind === "upload"
      ? (uploads.find((upload) => upload.id === preview.id) ?? preview.uploadItem ?? null)
      : null;

  async function handleUploadDownload(item: PortalUploadedDocumentItem) {
    dispatchDocumentsState({ busyId: item.id, notice: "", error: "" });

    try {
      await downloadPortalUpload(item.id, item.original_filename ?? item.auto_name);
    } catch (err) {
      dispatchDocumentsState({
        error: err instanceof Error ? err.message : t.portal_documents_failed_to_download_uploaded_document,
      });
    }
    dispatchDocumentsState({ busyId: null });
  }

  if (loading) {
    return (
      <div className="min-h-[320px]">
        <TabLoader />
      </div>
    );
  }

  return (
    <TabShell className="mt-0 w-full min-w-0 max-w-none space-y-3">
      <PageHeader
        pageAction={
          <Button className="h-auto min-h-11 whitespace-normal text-center sm:min-h-9 pointer-coarse:min-h-11" onClick={() => dispatchDocumentsState({ uploadOpen: true })}>
            <Upload className="size-4 shrink-0" />
            {t.portal_documents_upload_documents}
          </Button>
        }
        title={<SectionHeading icon={Files}>{t.portal_documents_my_documents}</SectionHeading>}
        actions={
          <>
            {pending > 0 || uploads.length > 0 ? (
              <div className="flex flex-wrap items-center gap-1.5 max-lg:col-span-2">
                {pending > 0 ? (
                  <CountBadge>
                    {t.portal_documents_pending_confirmations}: {pending}
                  </CountBadge>
                ) : null}
                {uploads.length > 0 ? (
                  <CountBadge>
                    {t.portal_documents_my_uploads}: {uploads.length}
                  </CountBadge>
                ) : null}
              </div>
            ) : null}
            <Button
              variant="outline"
              className="min-h-11 rounded-lg sm:h-9 sm:min-h-0 pointer-coarse:min-h-11"
              onClick={() => {
                // "Aktualisieren" asks the server again, not the 15-second client cache.
                clearApiCache("/me/documents");
                clearApiCache("/me/uploads");
                clearApiCache("/me/document-alerts");
                clearApiCache("/me/translation-requests");
                dispatchDocumentsState((current) => ({ version: current.version + 1 }));
              }}
            >
              <RefreshCw className={cn("size-4", refreshing && "animate-spin")} />
              {t.portal_documents_refresh}
            </Button>
          </>
        }
      />

      {notice ? <SuccessBanner>{notice}</SuccessBanner> : null}
      {error ? <Banner tone="error">{error}</Banner> : null}


      {documentAlerts && documentAlerts.configured_rule_count > 0 ? (
        <Section
          icon={ClipboardCheck} title={t.portal_documents_required_documents}
          className="p-3 sm:p-3"
          accessory={
            // Only what the patient uploads is counted; a consent GMED sends
            // for signing is named apart (global QA 2026-11-10).
            requiredProgress.ownTotal > 0 ? (
              <CountBadge>
                {t.portal_documents_fulfilled}: {requiredProgress.ownFulfilled}/{requiredProgress.ownTotal}
              </CountBadge>
            ) : undefined
          }
        >
          {documentAlerts.document_pack_complete || documentAlerts.missing_documents.length === 0 ? (
            <PortalComplete>{t.portal_documents_your_minimum_document_pack_is_complete}</PortalComplete>
          ) : requiredProgress.ownMissing.length === 0 ? (
            <div className="space-y-2" data-testid="portal-documents-consents-pending">
              <PortalComplete>{l("portal_documents_own_complete_consents_pending")}</PortalComplete>
              <p className="text-sm text-muted-foreground" data-testid="portal-documents-consent-hint">
                {l("portal_documents_consent_sent_by_gmed")}
              </p>
              <div className="flex flex-wrap items-center gap-2">
                {requiredProgress.consentsMissing.map((item) => (
                  <StatusBadge key={item.key} tone="neutral">
                    {localizeRequiredDocumentLabel(item.key, item.label, l)}
                  </StatusBadge>
                ))}
              </div>
            </div>
          ) : (
            <Banner tone="warning" withIcon>
              <div className="space-y-3">
                <div>
                  <p className="font-semibold">
                    {formatPluralCount(lang, requiredProgress.ownMissing.length, {
                      one: t.portal_documents_missing_required_document_one,
                      few: t.portal_documents_missing_required_document_many,
                      many: t.portal_documents_missing_required_document_many,
                    })}
                  </p>
                  <p className="mt-1 text-sm">
                    {t.portal_documents_use_the_upload_form_below_to_send_the_missing_items_to_your_care}
                  </p>
                </div>
                <div className="flex flex-wrap items-center gap-2">
                  {requiredProgress.ownMissing.map((item) => (
                    <StatusBadge key={item.key} tone="warning">
                      {localizeRequiredDocumentLabel(item.key, item.label, l)}
                    </StatusBadge>
                  ))}
                  {requiredProgress.ownMissing.some((item) => isIdentityRuleKey(item.key)) ? (
                    <Button
                      type="button"
                      variant="outline"
                      className="min-h-11 w-full rounded-lg sm:h-8 sm:min-h-0 sm:w-auto"
                      onClick={startIdentityUpload}
                    >
                      <IdCard className="size-4" />
                      {t.portal_documents_upload_identity_document}
                    </Button>
                  ) : null}
                </div>
                {requiredProgress.consentsMissing.length > 0 ? (
                  // A consent is signed, not uploaded: GMED sends it.
                  <div className="space-y-1.5">
                    <p className="text-sm" data-testid="portal-documents-consent-hint">
                      {l("portal_documents_consent_sent_by_gmed")}
                    </p>
                    <div className="flex flex-wrap items-center gap-2">
                      {requiredProgress.consentsMissing.map((item) => (
                        <StatusBadge key={item.key} tone="neutral">
                          {localizeRequiredDocumentLabel(item.key, item.label, l)}
                        </StatusBadge>
                      ))}
                    </div>
                  </div>
                ) : null}
              </div>
            </Banner>
          )}
        </Section>
      ) : null}

      {documents.length > 0 ? <div className="rounded-xl border border-border/60 bg-card p-1.5">
        <div
          role="group"
          aria-label={t.portal_documents_category}
          className="flex snap-x flex-nowrap items-center gap-1.5 overflow-x-auto overscroll-x-contain [-webkit-overflow-scrolling:touch] [scrollbar-width:none] [&::-webkit-scrollbar]:hidden sm:flex-wrap sm:justify-center sm:overflow-visible"
        >
          {PORTAL_DOCUMENT_CATEGORY_TABS.map((tab) => {
            const count = categoryCounts.get(tab.key) ?? 0;
            const label = l(tab.labelKey);
            const CategoryIcon = {
              all: Files,
              correspondence: Mail,
              consents: FileText,
              analyses: FlaskConical,
              conclusions: ClipboardList,
              invoices: Receipt,
              translations: Languages,
            }[tab.key];
            return (
              <button
                key={tab.key}
                type="button"
                aria-pressed={activeCategory === tab.key}
                onClick={() => dispatchDocumentsState({ activeCategory: tab.key })}
                className={cn(
                  portalFilterClass(activeCategory === tab.key),
                  "min-h-11 shrink-0 snap-start whitespace-nowrap px-3 sm:min-h-9 sm:px-2.5",
                )}
              >
                <CategoryIcon aria-hidden="true" className="size-4 shrink-0" />
                <span>{label}</span>
                {activeCategory === tab.key && <HeadingMarker />}
                {count > 0 ? <span className={cn("rounded-full px-1.5 font-mono text-[11px] leading-5", activeCategory === tab.key ? "bg-foreground/8 text-foreground" : "bg-muted text-muted-foreground")}>{count}</span> : null}
              </button>
            );
          })}
        </div>
      </div> : null}

      <section className="space-y-3">
        <section className="space-y-3">
          <Section
            icon={FolderOpen}
            title={t.portal_documents_released_to_me}
            className="p-3 sm:p-3"
            accessory={visibleDocuments.length > 0 ? <CountBadge>{visibleDocuments.length}</CountBadge> : undefined}
          >

            {visibleDocuments.length === 0 ? (
              <EmptyCell>
                <p className="text-base font-semibold text-foreground">
                  {t.portal_documents_no_documents_in_this_category}
                </p>
                <p className="mt-2 text-sm text-muted-foreground">
                  {t.portal_documents_your_care_team_will_publish_files_here_once_they_are_cleared_for}
                </p>
              </EmptyCell>
            ) : (
              <div className="space-y-2">
                {visibleDocuments.map((item) => {
                  const busy = busyId === item.id;
                  const documentTranslationRequests = translationRequests.filter(
                    (request) => request.document_id === item.id,
                  );

                  return (
                    <ListItem key={item.id} className="min-w-0 space-y-2 rounded-none border-0 border-b border-border/60 bg-transparent px-0 py-2 shadow-none last:border-b-0">
                      <div className="flex min-w-0 flex-col gap-2 lg:flex-row lg:items-start">
                        <button
                          type="button"
                          data-testid="portal-document-preview-trigger"
                          aria-label={`${t.documents_preview}: ${item.auto_name}`}
                          onClick={() => void openPreview({ kind: "released", item })}
                          className="group flex min-w-0 flex-1 cursor-pointer items-start gap-2 rounded-lg p-1 -m-1 text-left transition-colors hover:bg-muted/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                        >
                          <FileText aria-hidden="true" className="hidden size-5 shrink-0 text-muted-foreground transition-colors group-hover:text-primary lg:mt-0.5 lg:block" />
                          <div className="min-w-0 flex-1 space-y-1.5">
                            <h3 className="text-sm font-semibold leading-5 text-foreground transition-colors group-hover:text-primary group-hover:underline [overflow-wrap:anywhere]">{item.auto_name}</h3>
                            <div className="flex flex-wrap items-center gap-1.5">
                              <StatusBadge className={documentTone(item)}>
                                {item.confirmed ? t.portal_documents_confirmed : item.requires_confirmation ? t.portal_documents_needs_confirmation : t.portal_documents_released}
                              </StatusBadge>
                              {item.outdated ? (
                                // QA 2026-11-11, F4: an estimate the order no longer matches read «Aktiv».
                                <StatusBadge tone="neutral">{t.portal_documents_outdated}</StatusBadge>
                              ) : item.status === "draft" ? null : (
                                // «Черновик» is GMED's internal working state, never the client's (QA 2026-11-16 S3-9).
                                <StatusBadge status={item.status}>{portalStatusLabel(item.status)}</StatusBadge>
                              )}
                              <PortalDateChip title={t.portal_documents_released_at} timestamp={item.shared_at} />
                              <span className="text-xs text-muted-foreground">{formatPortalFileSize(item.file_size)}</span>
                            </div>
                            <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
                              <span>{portalDocumentTypeLabels(item.art, item.category).join(" · ")}</span>
                              <span><span className="font-mono">{t.portal_documents_source}: </span>{portalDocumentSourceLabel(item.ursprung, item.klinik)}</span>
                            </div>
                            {item.original_filename && item.original_filename !== item.auto_name ? (
                              <StatusChip title={t.portal_documents_filename} tone="neutral" className="max-w-full items-start">
                                <FileText aria-hidden="true" className="mt-0.5" />
                                <span className="min-w-0 [overflow-wrap:anywhere]">{item.original_filename}</span>
                              </StatusChip>
                            ) : null}
                          </div>
                        </button>
                      <div className="grid w-full shrink-0 grid-cols-2 gap-2 sm:flex sm:w-auto sm:flex-wrap sm:gap-1.5 lg:max-w-72 lg:justify-end">
                        <Button
                          type="button"
                          variant="outline"
                          data-testid="portal-document-preview-button"
                          className="h-auto min-h-11 w-full max-w-full whitespace-normal rounded-lg px-3 py-2 text-xs sm:min-h-8 sm:w-auto sm:px-2.5 sm:py-1 pointer-coarse:min-h-11"
                          disabled={busy}
                          onClick={() => void openPreview({ kind: "released", item })}
                        >
                          <Eye aria-hidden="true" className="size-4 shrink-0" />
                          {t.documents_preview}
                        </Button>
                        <Button
                          variant="outline"
                          className="h-auto min-h-11 w-full max-w-full whitespace-normal rounded-lg px-3 py-2 text-xs sm:min-h-8 sm:w-auto sm:px-2.5 sm:py-1 pointer-coarse:min-h-11"
                          disabled={busy}
                          onClick={() => void handleDownload(item)}
                        >
                          {busy ? <LoaderCircle className="size-4 shrink-0 animate-spin" /> : <Download className="size-4 shrink-0" />}
                          {t.portal_documents_download}
                        </Button>
                        <Button
                          variant="outline"
                          className="h-auto min-h-11 w-full max-w-full whitespace-normal rounded-lg px-3 py-2 text-xs sm:min-h-8 sm:w-auto sm:px-2.5 sm:py-1 pointer-coarse:min-h-11"
                          disabled={busy}
                          onClick={() => openTranslationDialog(item)}
                        >
                          <Languages aria-hidden="true" className="size-3.5 shrink-0" />
                          {t.portal_documents_request_translation}
                        </Button>
                        {item.requires_confirmation && !item.confirmed ? (
                          <Button
                            variant="default"
                            className="col-span-2 h-auto min-h-11 w-full max-w-full whitespace-normal rounded-lg px-3 py-2 text-xs sm:col-span-1 sm:min-h-8 sm:w-auto sm:px-2.5 sm:py-1 pointer-coarse:min-h-11"
                            disabled={busy}
                            onClick={() => void handleConfirm(item.id)}
                          >
                            {busy ? <LoaderCircle className="size-4 shrink-0 animate-spin" /> : null}
                            {t.portal_documents_confirm_receipt}
                          </Button>
                        ) : null}
                      </div>
                      </div>

                      {documentTranslationRequests.length > 0 ? (
                        <div className="space-y-2">
                          {documentTranslationRequests.map((request) => (
                            <div
                              key={request.id}
                              className={cn(
                                "flex flex-wrap items-center justify-between gap-2 rounded-lg px-3 py-2 text-xs text-muted-foreground",
                                tokens.surface.mutedCard,
                              )}
                            >
                              <span className="flex flex-wrap items-center gap-2">
                                <Languages aria-hidden="true" className="size-3.5" />
                                <span className="font-mono">{t.portal_documents_translation} {request.requested_language.toUpperCase()}</span>
                                <PortalDateChip timestamp={request.requested_at} />
                              </span>
                              <StatusBadge status={request.status} className={translationRequestTone(request.status)}>
                                {portalStatusLabel(request.status)}
                              </StatusBadge>
                            </div>
                          ))}
                        </div>
                      ) : null}
                    </ListItem>
                  );
                })}
              </div>
            )}
          </Section>
        </section>

        <section className="space-y-3">
          <Dialog open={uploadOpen} onOpenChange={(open) => {
            if (uploadBusy) return;
            dispatchDocumentsState(open ? { uploadOpen: true } : {
              uploadOpen: false, uploadError: "", uploadFile: null, uploadName: "", uploadNotes: "", uploadKind: "general",
            });
          }}>
            <AdminDialogScaffold
              icon={FileUp}
              title={t.portal_documents_upload_documents}
              description={t.portal_documents_send_files_to_the_care_team_payment_proofs_stay_internal_and_can}
              bodyClassName="bg-card [&_label]:font-mono [&_label]:text-xs"
              onSubmit={(event) => void handleUpload(event)}
              footer={
                <div className="flex justify-end px-4 py-3">
                  <Button type="submit" className="h-auto min-h-11 w-full max-w-full whitespace-normal sm:min-h-9 sm:w-auto pointer-coarse:min-h-11" disabled={uploadBusy}>
                    {uploadBusy ? <LoaderCircle className="size-4 animate-spin" /> : <Upload className="size-4" />}
                    {t.portal_documents_send_upload}
                  </Button>
                </div>
              }
            >
            <div className="grid gap-3 sm:grid-cols-2">
              <Field label={t.portal_documents_category} htmlFor="portal-document-upload-kind">
                <NativeComboboxSelect
                  id="portal-document-upload-kind"
                  value={uploadKind}
                  onChange={(event) => dispatchDocumentsState({ uploadKind: event.target.value })}
                  className={cn(selectClass, "min-h-11 text-base md:min-h-9 md:text-sm pointer-coarse:min-h-11 pointer-coarse:text-base")}
                >
                  <option value="general">{t.portal_documents_general}</option>
                  <option value="correspondence">{t.portal_documents_correspondence}</option>
                  <option value="analyses">{t.portal_documents_analyses}</option>
                  <option value="conclusions">{t.portal_documents_conclusions}</option>
                  <option value="invoices">{t.portal_documents_invoices}</option>
                  <option value="translations">{t.portal_documents_translations}</option>
                  <option value="insurance_document">{t.portal_documents_insurance_document}</option>
                  <option value={IDENTITY_UPLOAD_KIND}>{t.portal_documents_identity_document}</option>
                </NativeComboboxSelect>
              </Field>
              <Field label={t.portal_documents_title} htmlFor="portal-document-upload-title">
                <input
                  id="portal-document-upload-title"
                  value={uploadName}
                  onChange={(event) => dispatchDocumentsState({ uploadName: event.target.value })}
                  placeholder={t.portal_documents_optional_title}
                  className={cn(inputClass, "min-h-11 w-full border border-input px-3 text-base md:min-h-9 md:text-sm pointer-coarse:min-h-11 pointer-coarse:text-base")}
                />
              </Field>
            </div>
              <Field label={t.portal_documents_file} htmlFor="portal-document-upload-file">
                <FilePicker
                  ref={uploadFileInputRef}
                  id="portal-document-upload-file"
                  selected={uploadFile}
                  accept={PORTAL_UPLOAD_ACCEPT}
                  onChange={(event) => {
                    // A chosen file answers "choose a file first"; a file that
                    // cannot be sent is named at once, not after "Send".
                    const file = event.target.files?.[0] ?? null;
                    const problem = file ? portalUploadProblem(file) : null;
                    dispatchDocumentsState({
                      uploadFile: file,
                      uploadError: problem ? l(PORTAL_UPLOAD_PROBLEM_KEYS[problem]) : "",
                    });
                  }}
                />
                <span className="font-sans text-xs font-normal text-muted-foreground">
                  {l("portal_upload_types_hint")}
                </span>
              </Field>
              <Field label={t.portal_documents_note} htmlFor="portal-document-upload-note">
                <textarea
                  id="portal-document-upload-note"
                  value={uploadNotes}
                  onChange={(event) => dispatchDocumentsState({ uploadNotes: event.target.value })}
                  placeholder={t.portal_documents_optional_context_for_the_care_team}
                  className={cn(textareaClass, "min-h-24 text-base md:text-sm pointer-coarse:text-base")}
                />
              </Field>
              {uploadError ? <Banner tone="error">{uploadError}</Banner> : null}
            </AdminDialogScaffold>
          </Dialog>

          {uploads.length > 0 ? (
          <Section
            icon={FileUp} title={t.portal_documents_my_uploads}
            className="p-3 sm:p-3"
            accessory={<CountBadge>{uploads.length}</CountBadge>}
          >
            {uploads.length === 0 ? (
              <EmptyCell>
                {t.portal_documents_no_portal_uploads_yet}
              </EmptyCell>
            ) : (
              <div className="space-y-2">
                {uploads.map((item) => {
                  const busy = busyId === item.id;
                  const uploadMeta = [
                    // The badge above names the type; the category only when it says more.
                    portalDocumentTypeLabels(item.art, item.category)[1] ?? null,
                    item.order_number,
                    item.appointment_title,
                  ]
                    .filter(Boolean)
                    .join(" / ");

                  return (
                    <ListItem key={item.id} className="min-w-0 space-y-2 rounded-none border-0 border-b border-border/60 bg-transparent px-0 py-2 shadow-none last:border-b-0">
                      <div className="flex min-w-0 flex-col gap-2 sm:flex-row sm:items-start">
                        <button
                          type="button"
                          data-testid="portal-upload-preview-trigger"
                          aria-label={`${t.documents_preview}: ${item.auto_name}`}
                          onClick={() => void openPreview({ kind: "upload", item })}
                          className="group flex min-w-0 flex-1 cursor-pointer items-start gap-2 rounded-lg p-1 -m-1 text-left transition-colors hover:bg-muted/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                        >
                          <FileText aria-hidden="true" className="hidden size-5 shrink-0 text-muted-foreground transition-colors group-hover:text-primary sm:mt-0.5 sm:block" />
                          <div className="min-w-0 flex-1 space-y-1.5">
                            <h3 className="text-sm font-semibold leading-5 text-foreground transition-colors group-hover:text-primary group-hover:underline [overflow-wrap:anywhere]">{item.auto_name}</h3>
                            <div className="flex flex-wrap items-center gap-1.5">
                              <StatusBadge className={uploadedDocumentTone(item)}>
                                {portalDocumentValueLabel(item.art)}
                              </StatusBadge>
                              <PortalDateChip title={t.portal_documents_uploaded} timestamp={item.created_at} />
                              <span className="text-xs text-muted-foreground">{formatPortalFileSize(item.file_size)}</span>
                            </div>
                            {uploadMeta ? (
                              <p className="text-xs text-muted-foreground [overflow-wrap:anywhere]">
                                {uploadMeta}
                              </p>
                            ) : null}
                            {item.original_filename && item.original_filename !== item.auto_name ? (
                              <StatusChip title={t.portal_documents_filename} tone="neutral" className="max-w-full items-start">
                                <FileText aria-hidden="true" className="mt-0.5" />
                                <span className="min-w-0 [overflow-wrap:anywhere]">{item.original_filename}</span>
                              </StatusChip>
                            ) : null}
                          </div>
                        </button>
                        <div className="grid w-full shrink-0 grid-cols-2 gap-2 sm:flex sm:w-auto sm:flex-wrap sm:gap-1.5">
                          <Button
                            type="button"
                            variant="outline"
                            data-testid="portal-upload-preview-button"
                            className="min-h-11 w-full shrink-0 rounded-lg text-xs sm:h-8 sm:min-h-0 sm:w-fit pointer-coarse:h-auto pointer-coarse:min-h-11"
                            disabled={busy}
                            onClick={() => void openPreview({ kind: "upload", item })}
                          >
                            <Eye aria-hidden="true" className="size-4" />
                            {t.documents_preview}
                          </Button>
                          <Button
                            variant="outline"
                            className="min-h-11 w-full shrink-0 rounded-lg text-xs sm:h-8 sm:min-h-0 sm:w-fit pointer-coarse:h-auto pointer-coarse:min-h-11"
                            disabled={busy}
                            onClick={() => void handleUploadDownload(item)}
                          >
                            {busy ? <LoaderCircle className="size-4 animate-spin" /> : <Download className="size-4" />}
                            {t.portal_documents_download}
                          </Button>
                        </div>
                      </div>
                    </ListItem>
                  );
                })}
              </div>
            )}
          </Section>
          ) : null}
        </section>
      </section>

      <Dialog
        open={Boolean(translationDocument)}
        onOpenChange={(open) => {
          if (!open && !translationBusy) {
            dispatchDocumentsState({ translationDocument: null, translationError: "" });
          }
        }}
      >
        <AdminDialogScaffold
          icon={Languages}
          title={t.portal_documents_request_translation}
          description={<span className="[overflow-wrap:anywhere]">{translationDocument?.auto_name ?? t.portal_documents_select_document}</span>}
          maxWidthClassName="sm:max-w-lg"
          bodyClassName="bg-card [&_label]:font-mono [&_label]:text-xs"
          footer={
            <div className="flex flex-col-reverse gap-2 px-4 py-3 sm:flex-row sm:flex-wrap sm:justify-end">
              <Button type="button" variant="outline" className="h-auto min-h-11 w-full max-w-full whitespace-normal sm:min-h-9 sm:w-auto pointer-coarse:min-h-11" disabled={translationBusy} onClick={() => dispatchDocumentsState({ translationDocument: null })}>
                {t.portal_documents_cancel}
              </Button>
              <Button type="button" className="h-auto min-h-11 w-full max-w-full whitespace-normal sm:min-h-9 sm:w-auto pointer-coarse:min-h-11" disabled={translationBusy} onClick={() => void handleRequestTranslation()}>
                {translationBusy ? <LoaderCircle className="size-4 animate-spin" /> : null}
                {t.portal_documents_send_request}
              </Button>
            </div>
          }
        >
            <Field label={t.portal_documents_target_language} htmlFor="portal-translation-language">
              <NativeComboboxSelect
                id="portal-translation-language"
                value={translationLanguage}
                onChange={(event) => dispatchDocumentsState({ translationLanguage: event.target.value })}
                className={cn(selectClass, "min-h-11 text-base md:min-h-9 md:text-sm pointer-coarse:min-h-11 pointer-coarse:text-base")}
              >
                {PORTAL_TRANSLATION_LANGUAGES.map((language) => (
                  <option key={language} value={language}>
                    {l(PORTAL_TRANSLATION_LANGUAGE_KEYS[language])}
                  </option>
                ))}
              </NativeComboboxSelect>
            </Field>
            <Field label={t.portal_documents_note} htmlFor="portal-translation-note">
              <textarea
                id="portal-translation-note"
                value={translationNote}
                onChange={(event) => dispatchDocumentsState({ translationNote: event.target.value })}
                placeholder={t.portal_documents_optional_context_for_the_care_team}
                className={cn(textareaClass, "min-h-24 text-base md:text-sm pointer-coarse:text-base")}
              />
            </Field>
            {translationError ? <Banner tone="error">{translationError}</Banner> : null}
        </AdminDialogScaffold>
      </Dialog>

      <Dialog
        open={Boolean(preview)}
        onOpenChange={(open) => {
          if (!open) closePreview();
        }}
      >
        <DialogContent
          data-testid="portal-document-preview-dialog"
          className="flex h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] w-auto max-w-[calc(100vw-1rem-var(--safe-area-left)-var(--safe-area-right))] flex-col overflow-hidden rounded-xl p-0 duration-0 data-closed:animate-none data-open:animate-none sm:w-[78vw] sm:max-w-[1200px]"
        >
          <DialogHeader className="border-b border-border/70 px-4 py-3 sm:px-5 sm:py-4">
            <div className="flex min-w-0 flex-wrap items-start justify-between gap-3 pr-10">
              <div className="min-w-0">
                <DialogTitle className="truncate text-base">
                  <SectionHeading icon={FileSearch}>{preview?.title ?? t.documents_preview}</SectionHeading>
                </DialogTitle>
                <DialogDescription className="truncate">
                  {previewBusy
                    ? t.documents_loading_document
                    : preview?.contentType || t.documents_preview}
                </DialogDescription>
              </div>
              {preview ? (
                <div className="flex flex-wrap items-center gap-2">
                  {activePreviewReleasedItem &&
                  activePreviewReleasedItem.requires_confirmation &&
                  !activePreviewReleasedItem.confirmed ? (
                    <Button
                      type="button"
                      size="sm"
                      className="min-h-10 rounded-lg sm:h-8 sm:min-h-0 pointer-coarse:min-h-11"
                      disabled={busyId === activePreviewReleasedItem.id}
                      onClick={() => void handleConfirm(activePreviewReleasedItem.id)}
                    >
                      {busyId === activePreviewReleasedItem.id ? (
                        <LoaderCircle className="size-3.5 animate-spin" />
                      ) : null}
                      {t.portal_documents_confirm_receipt}
                    </Button>
                  ) : null}
                  {activePreviewReleasedItem ? (
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      className="min-h-10 gap-1.5 rounded-lg sm:h-8 sm:min-h-0 pointer-coarse:min-h-11"
                      disabled={busyId === activePreviewReleasedItem.id}
                      onClick={() => {
                        closePreview();
                        openTranslationDialog(activePreviewReleasedItem);
                      }}
                    >
                      <Languages aria-hidden="true" className="size-3.5" />
                      {t.portal_documents_request_translation}
                    </Button>
                  ) : null}
                  <Button
                    type="button"
                    size="sm"
                    className="min-h-10 shrink-0 gap-1.5 rounded-lg sm:h-8 sm:min-h-0 pointer-coarse:min-h-11"
                    disabled={busyId === preview.id}
                    onClick={() => {
                      if (activePreviewReleasedItem) {
                        void handleDownload(activePreviewReleasedItem);
                      } else if (activePreviewUploadItem) {
                        void handleUploadDownload(activePreviewUploadItem);
                      }
                    }}
                  >
                    {busyId === preview.id ? (
                      <LoaderCircle className="size-3.5 animate-spin" />
                    ) : (
                      <Download className="size-3.5" />
                    )}
                    {t.portal_documents_download}
                  </Button>
                </div>
              ) : null}
            </div>
          </DialogHeader>
          <div className="min-h-0 flex-1 bg-muted p-3 pb-[max(0.75rem,var(--safe-area-bottom))]">
            {previewBusy ? (
              <div className="flex h-full min-h-72 items-center justify-center rounded-lg border border-border bg-card text-sm text-muted-foreground">
                <LoaderCircle className="mr-2 size-4 animate-spin" />
                {t.documents_loading_document}
              </div>
            ) : previewError ? (
              <div className="flex h-full min-h-72 flex-col items-center justify-center gap-3 rounded-lg border border-destructive/30 bg-card p-6 text-center text-sm text-destructive">
                <p>{previewError}</p>
                {preview ? (
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    onClick={() => {
                      if (activePreviewReleasedItem) {
                        void handleDownload(activePreviewReleasedItem);
                      } else if (activePreviewUploadItem) {
                        void handleUploadDownload(activePreviewUploadItem);
                      }
                    }}
                  >
                    <Download className="size-3.5" />
                    {t.portal_documents_download}
                  </Button>
                ) : null}
              </div>
            ) : preview?.url && supportsInlineDocumentPreview(preview.contentType) ? (
              <DocumentPreviewSurface
                preview={preview}
                title={preview.title || t.documents_preview}
                className="h-full min-h-0 w-full lg:min-h-[560px]"
              />
            ) : preview?.url ? (
              <div
                data-testid="portal-document-preview-unsupported"
                className="flex h-full min-h-72 flex-col items-center justify-center gap-4 rounded-lg border border-border bg-card p-8 text-center"
              >
                <FileWarning className="size-8 text-muted-foreground" />
                <p className="max-w-md text-sm text-muted-foreground">
                  {lang === "de"
                    ? "Dieses Dateiformat kann nicht direkt im Browser angezeigt werden. Laden Sie die Datei herunter, um sie zu öffnen."
                    : "Этот формат нельзя показать прямо в браузере. Скачайте файл, чтобы открыть его."}
                </p>
                <Button
                  type="button"
                  size="sm"
                  className="min-h-10 gap-1.5 rounded-lg sm:h-8 sm:min-h-0 pointer-coarse:min-h-11"
                  disabled={busyId === preview.id}
                  onClick={() => {
                    if (activePreviewReleasedItem) {
                      void handleDownload(activePreviewReleasedItem);
                    } else if (activePreviewUploadItem) {
                      void handleUploadDownload(activePreviewUploadItem);
                    }
                  }}
                >
                  <Download className="size-3.5" />
                  {t.portal_documents_download}
                </Button>
              </div>
            ) : null}
          </div>
        </DialogContent>
      </Dialog>
    </TabShell>
  );
}

export function PatientDocumentsPage(...args: Parameters<typeof usePatientDocumentsPageContent>) {
  return usePatientDocumentsPageContent(...args);
}

/**
 * The helpers of this file that read the UI language themselves; its
 * components take them from `useLanguageHelpers()` (bound to the current language).
 */
const LANGUAGE_HELPERS = {
  portalDocumentSourceLabel,
  portalDocumentValueLabel,
};

function useLanguageHelpers() {
  return useLanguageBound(LANGUAGE_HELPERS);
}
