import {
  Suspense,
  lazy,
  startTransition,
  useCallback,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
} from "react";
import { Files, RefreshCw, Upload } from "lucide-react";

import { Button } from "@/components/ui/button";
import { SectionHeading } from "@/components/ui/section-heading";
import {
  Banner,
  CountBadge,
  PageHeader,
  SuccessBanner,
  TabLoader,
  TabShell,
} from "@/components/ui-shell";
import { clearApiCache } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { usePortalLang } from "@/lib/portal-i18n";
import { useRealtimeSubscription } from "@/lib/realtime";
import { cn } from "@/lib/utils";
import { revokeDocumentPreviewObjectUrl } from "@/pages/documents/data/document-api";
import {
  confirmPortalDocument,
  fetchPortalDocumentsWorkspace,
  runWithFinally,
} from "@/pages/patients/data/portal-api";
import {
  portalDocumentCategoryKey,
  type PortalDocumentCategoryKey,
} from "@/pages/patients/model/portal-document-categories";
import {
  createPortalDocumentPreview,
  createPortalUploadPreview,
  downloadPortalDocument,
  downloadPortalUpload,
  type PortalDocumentItem,
  type PortalUploadedDocumentItem,
} from "@/pages/patients/model/portal-shared";

import {
  IDENTITY_UPLOAD_KIND,
  PORTAL_DOCUMENT_REALTIME_EVENTS,
  createInitialPatientDocumentsState,
  findPortalOriginalDocument,
  isPortalTranslatedDocument,
  patientDocumentsReducer,
  resolvePortalDocumentsTranslations,
  resolvePortalDocumentsUiText,
  stripTranslatedDocumentPrefix,
  type PatientDocumentsPageProps,
  type PortalDocumentPreview,
} from "./model/portal-documents-model";
import { portalRequiredDocumentProgress } from "./model/portal-required-documents";
import { portalTranslationDefaultLanguage } from "./model/portal-translation-languages";
import {
  PortalReleasedDocumentsSection,
  PortalUploadedDocumentsSection,
} from "./ui/sections/portal-document-lists";
import {
  PortalDocumentCategoryBar,
  PortalDocumentRequiredSection,
} from "./ui/sections/portal-document-required-section";
import { PortalDocumentTranslationNotice } from "./ui/sections/portal-document-translation-notice";

const LazyPortalDocumentUploadDialog = lazy(() =>
  import("./ui/sections/portal-document-dialogs").then((module) => ({
    default: module.PortalDocumentUploadDialog,
  })),
);

const LazyPortalDocumentTranslationDialog = lazy(() =>
  import("./ui/sections/portal-document-dialogs").then((module) => ({
    default: module.PortalDocumentTranslationDialog,
  })),
);

const LazyPortalDocumentPreviewDialog = lazy(() =>
  import("./ui/sections/portal-document-preview-dialog").then((module) => ({
    default: module.PortalDocumentPreviewDialog,
  })),
);

export {
  findPortalOriginalDocument,
  isPortalTranslatedDocument,
  PortalDocumentTranslationNotice,
  stripTranslatedDocumentPrefix,
};

export function PatientDocumentsPage({ initialWorkspace }: PatientDocumentsPageProps = {}) {
  const { lang, t: baseT } = useLang();
  const { portalLang } = usePortalLang();
  const t = useMemo(
    () => resolvePortalDocumentsTranslations(baseT, portalLang),
    [baseT, portalLang],
  );
  const { user } = useAuth();
  const ownTranslationLanguage = portalTranslationDefaultLanguage(
    user?.preferred_language,
    portalLang,
  );
  const renameTimersRef = useRef<number[]>([]);
  const previewUrlRef = useRef<string | null>(null);
  const previewRequestRef = useRef(0);
  const workspaceRequestRef = useRef(0);
  const [preview, setPreview] = useState<PortalDocumentPreview | null>(null);
  const [previewBusy, setPreviewBusy] = useState(false);
  const [previewError, setPreviewError] = useState("");
  const [previewOriginTranslation, setPreviewOriginTranslation] =
    useState<PortalDocumentItem | null>(null);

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
    createInitialPatientDocumentsState,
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
    translationDocument,
    translationRequests,
    uploadInitialKind,
    uploadOpen,
    uploads,
    version,
  } = documentsState;

  const l = useCallback(
    (key: string) => resolvePortalDocumentsUiText(baseT, portalLang, key),
    [baseT, portalLang],
  );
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
        if (cancelled) return;
        if (request !== workspaceRequestRef.current) return;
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
        if (cancelled) return;
        if (request !== workspaceRequestRef.current) return;
        dispatchDocumentsState({
          error:
            err instanceof Error ? err.message : t.portal_documents_failed_to_load_documents,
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

  async function handleUploaded() {
    dispatchDocumentsState({
      uploadOpen: false,
      uploadInitialKind: "general",
      notice: t.portal_documents_upload_sent_to_the_care_team,
    });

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
  }

  function startIdentityUpload() {
    dispatchDocumentsState({ uploadOpen: true, uploadInitialKind: IDENTITY_UPLOAD_KIND });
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
        error:
          err instanceof Error ? err.message : t.portal_documents_failed_to_confirm_release,
      });
    }
  }

  async function handleDownload(item: PortalDocumentItem) {
    const filename = item.original_filename ?? item.auto_name;
    dispatchDocumentsState({ busyId: item.id, notice: "", error: "" });

    try {
      await downloadPortalDocument(item.id, filename);
    } catch (err) {
      dispatchDocumentsState({
        error:
          err instanceof Error ? err.message : t.portal_documents_failed_to_download_document,
      });
    }
    dispatchDocumentsState({ busyId: null });
  }

  function openTranslationDialog(item: PortalDocumentItem) {
    dispatchDocumentsState({ translationDocument: item, notice: "" });
  }

  function closePreview() {
    previewRequestRef.current += 1;
    if (previewUrlRef.current) {
      revokeDocumentPreviewObjectUrl(previewUrlRef.current);
      previewUrlRef.current = null;
    }
    setPreview(null);
    setPreviewOriginTranslation(null);
    setPreviewBusy(false);
    setPreviewError("");
  }

  async function openPreview(
    target:
      | { kind: "released"; item: PortalDocumentItem; fromTranslation?: PortalDocumentItem | null }
      | { kind: "upload"; item: PortalUploadedDocumentItem },
  ) {
    const requestId = previewRequestRef.current + 1;
    previewRequestRef.current = requestId;
    if (previewUrlRef.current) {
      revokeDocumentPreviewObjectUrl(previewUrlRef.current);
      previewUrlRef.current = null;
    }
    setPreviewOriginTranslation(
      target.kind === "released" ? (target.fromTranslation ?? null) : null,
    );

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

    const loadPreview =
      target.kind === "released" ? createPortalDocumentPreview : createPortalUploadPreview;
    const targetId = target.item.id;

    await runWithFinally(
      async () => {
        try {
          const loaded = await loadPreview(targetId);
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
              err instanceof Error && err.message ? err.message : t.documents_failed_open_preview,
            );
          }
        }
      },
      () => {
        if (previewRequestRef.current === requestId) {
          setPreviewBusy(false);
        }
      },
    );
  }

  const activePreviewReleasedItem =
    preview?.kind === "released"
      ? (documents.find((doc) => doc.id === preview.id) ?? preview.releasedItem ?? null)
      : null;
  const activePreviewUploadItem =
    preview?.kind === "upload"
      ? (uploads.find((upload) => upload.id === preview.id) ?? preview.uploadItem ?? null)
      : null;
  const activePreviewIsTranslated = activePreviewReleasedItem
    ? isPortalTranslatedDocument(activePreviewReleasedItem)
    : false;
  const activePreviewOriginalDocument = useMemo(
    () =>
      activePreviewReleasedItem && activePreviewIsTranslated
        ? findPortalOriginalDocument(activePreviewReleasedItem, documents, translationRequests)
        : null,
    [activePreviewIsTranslated, activePreviewReleasedItem, documents, translationRequests],
  );
  const activePreviewReturnTranslation =
    previewOriginTranslation &&
    activePreviewReleasedItem &&
    activePreviewReleasedItem.id !== previewOriginTranslation.id
      ? previewOriginTranslation
      : null;

  async function handleUploadDownload(item: PortalUploadedDocumentItem) {
    const filename = item.original_filename ?? item.auto_name;
    dispatchDocumentsState({ busyId: item.id, notice: "", error: "" });

    try {
      await downloadPortalUpload(item.id, filename);
    } catch (err) {
      dispatchDocumentsState({
        error:
          err instanceof Error
            ? err.message
            : t.portal_documents_failed_to_download_uploaded_document,
      });
    }
    dispatchDocumentsState({ busyId: null });
  }

  // One upload button, in the head of the first card of the page.
  const requiredShown = Boolean(documentAlerts && documentAlerts.configured_rule_count > 0);
  const uploadAction = (
    <Button
      className="h-auto min-h-11 whitespace-normal rounded-lg text-center text-xs sm:h-8 sm:min-h-0 sm:whitespace-nowrap pointer-coarse:min-h-11"
      onClick={() => dispatchDocumentsState({ uploadOpen: true })}
    >
      <Upload className="size-4 shrink-0" />
      {t.portal_documents_upload_documents}
    </Button>
  );

  if (loading) {
    return (
      <div className="min-h-[320px]">
        <TabLoader />
      </div>
    );
  }

  return (
    <TabShell className="mt-0 w-full min-h-0 min-w-0 max-w-none space-y-3">
      <PageHeader
        title={<SectionHeading icon={Files}>{t.portal_documents_my_documents}</SectionHeading>}
        actions={
          <>
            {pending > 0 || uploads.length > 0 ? (
              <div className="flex flex-wrap items-center gap-1.5 max-lg:col-span-full">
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
        <PortalDocumentRequiredSection
          documentAlerts={documentAlerts}
          requiredProgress={requiredProgress}
          lang={lang}
          portalLang={portalLang}
          t={t}
          l={l}
          onStartIdentityUpload={startIdentityUpload}
          uploadAction={uploadAction}
        />
      ) : null}

      {documents.length > 0 ? (
        <PortalDocumentCategoryBar
          activeCategory={activeCategory}
          categoryCounts={categoryCounts}
          t={t}
          l={l}
          onSelectCategory={(category) => dispatchDocumentsState({ activeCategory: category })}
        />
      ) : null}

      <section className="space-y-3">
        <section className="space-y-3">
          <PortalReleasedDocumentsSection
            documents={documents}
            visibleDocuments={visibleDocuments}
            translationRequests={translationRequests}
            busyId={busyId}
            portalLang={portalLang}
            t={t}
            uploadAction={requiredShown ? undefined : uploadAction}
            onOpenPreview={(item, fromTranslation) =>
              void openPreview({ kind: "released", item, fromTranslation })
            }
            onDownload={(item) => void handleDownload(item)}
            onRequestTranslation={openTranslationDialog}
            onConfirm={(documentId) => void handleConfirm(documentId)}
          />
        </section>

        <section className="space-y-3">
          {uploadOpen ? (
            <Suspense fallback={null}>
              <LazyPortalDocumentUploadDialog
                open
                initialUploadKind={uploadInitialKind}
                t={t}
                l={l}
                onOpenChange={(open) =>
                  dispatchDocumentsState(
                    open ? { uploadOpen: true } : { uploadOpen: false, uploadInitialKind: "general" },
                  )
                }
                onUploaded={handleUploaded}
              />
            </Suspense>
          ) : null}

          {uploads.length > 0 ? (
            <PortalUploadedDocumentsSection
              uploads={uploads}
              busyId={busyId}
              t={t}
              onOpenPreview={(item) => void openPreview({ kind: "upload", item })}
              onDownload={(item) => void handleUploadDownload(item)}
            />
          ) : null}
        </section>
      </section>

      {translationDocument ? (
        <Suspense fallback={null}>
          <LazyPortalDocumentTranslationDialog
            key={translationDocument.id}
            translationDocument={translationDocument}
            defaultLanguage={ownTranslationLanguage}
            t={t}
            l={l}
            onClose={() => dispatchDocumentsState({ translationDocument: null })}
            onSubmitted={() =>
              dispatchDocumentsState((current) => ({
                notice: t.portal_documents_translation_request_sent_to_the_care_team,
                translationDocument: null,
                version: current.version + 1,
              }))
            }
          />
        </Suspense>
      ) : null}

      {preview ? (
        <Suspense fallback={null}>
          <LazyPortalDocumentPreviewDialog
            preview={preview}
            previewBusy={previewBusy}
            previewError={previewError}
            busyId={busyId}
            activePreviewReleasedItem={activePreviewReleasedItem}
            activePreviewUploadItem={activePreviewUploadItem}
            activePreviewIsTranslated={activePreviewIsTranslated}
            activePreviewOriginalDocument={activePreviewOriginalDocument}
            activePreviewReturnTranslation={activePreviewReturnTranslation}
            portalLang={portalLang}
            t={t}
            onClose={closePreview}
            onConfirm={(documentId) => void handleConfirm(documentId)}
            onRequestTranslation={openTranslationDialog}
            onDownloadReleased={(item) => void handleDownload(item)}
            onDownloadUpload={(item) => void handleUploadDownload(item)}
            onOpenOriginal={(original) =>
              void openPreview({
                kind: "released",
                item: original,
                fromTranslation: activePreviewReleasedItem,
              })
            }
            onReturnToTranslation={(translation) =>
              void openPreview({ kind: "released", item: translation })
            }
          />
        </Suspense>
      ) : null}
    </TabShell>
  );
}
