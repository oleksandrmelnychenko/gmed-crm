import { lazy, Suspense, useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { Download, Eye, Languages, LoaderCircle, Trash2, Unlink, type LucideIcon } from "lucide-react";

import { Button } from "@/components/ui/button";
import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { ApiRequestError, apiFetch, clearApiCache, downloadApiFile } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import {
  createDocumentPreviewObjectUrl,
  deleteStoredDocumentFile,
  renderDocumentTranslationPdf,
  revokeDocumentPreviewObjectUrl,
} from "@/pages/documents/data/document-api";
import { canManageDocuments, canUpdateTranslations } from "@/pages/documents/model/document-model";
import type { DocumentPreviewData, TranslationDialogTarget } from "@/pages/documents/model/document-page-helpers";
import { DocumentSignatureAction } from "@/pages/documents/ui/document-signature-action";
import { runWithErrorHandling } from "../model/async-helpers";
import type { ProviderDocument } from "./provider-documents-section";

const LazyPreviewDialog = lazy(() => import("@/pages/documents/ui/sheets/document-preview-dialog"));
const LazyDeleteDialog = lazy(() => import("@/pages/documents/ui/sheets/delete-document-file-dialog"));
const LazyTranslationDialog = lazy(() =>
  import("@/pages/documents/ui/document-translation-dialog").then((module) => ({
    default: module.DocumentTranslationDialog,
  })),
);

const copy = {
  de: {
    translate: "Übersetzen",
    unlink: "Vom Provider lösen",
    unlinkTitle: "Dokument vom Provider lösen?",
    protectedFile: "Dieses Dokument oder seine Übersetzung wurde bereits versendet oder unterschrieben und kann nicht gelöscht werden.",
    invoiceFile: "Das Dokument gehört zu einer Lieferantenrechnung und kann nicht gelöscht werden.",
  },
  ru: {
    translate: "Перевести",
    unlink: "Отвязать от провайдера",
    unlinkTitle: "Отвязать документ от провайдера?",
    protectedFile: "Этот документ или его перевод уже отправлен или подписан и не может быть удалён.",
    invoiceFile: "Документ привязан к счёту поставщика и не может быть удалён.",
  },
} as const;

const titleOf = (document: ProviderDocument) => document.original_filename || document.auto_name;

/** The row buttons of a provider's documents and the dialogs they open. */
export function useProviderDocumentActions({
  providerId,
  documents,
  canManage,
  onChanged,
  onError,
}: {
  providerId: string;
  documents: ProviderDocument[];
  canManage: boolean;
  onChanged: () => void;
  /** `null` clears the message of an earlier attempt. */
  onError: (error: unknown) => void;
}): { renderActions: (document: ProviderDocument) => ReactNode; dialogs: ReactNode } {
  const { user } = useAuth();
  const { lang, t } = useLang();
  const labels = copy[lang];
  const canTranslate = canUpdateTranslations(user);
  const canDelete = canManageDocuments(user);

  const [preview, setPreview] = useState<DocumentPreviewData | null>(null);
  const [previewBusyId, setPreviewBusyId] = useState<string | null>(null);
  const previewUrl = useRef<string | null>(null);
  const previewRequest = useRef<AbortController | null>(null);
  const [translation, setTranslation] = useState<TranslationDialogTarget | null>(null);
  const [unlinkTarget, setUnlinkTarget] = useState<ProviderDocument | null>(null);
  const [unlinkBusy, setUnlinkBusy] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<ProviderDocument | null>(null);
  const [deleteBusy, setDeleteBusy] = useState(false);
  const [deleteError, setDeleteError] = useState("");
  const [deleteReason, setDeleteReason] = useState("");

  const releasePreview = useCallback(() => {
    previewRequest.current?.abort();
    previewRequest.current = null;
    if (previewUrl.current) revokeDocumentPreviewObjectUrl(previewUrl.current);
    previewUrl.current = null;
  }, []);
  useEffect(() => releasePreview, [releasePreview]);

  const closePreview = () => {
    releasePreview();
    setPreview(null);
    setPreviewBusyId(null);
  };

  const openPreview = async (id: string, title: string) => {
    releasePreview();
    const controller = new AbortController();
    previewRequest.current = controller;
    setPreviewBusyId(id);
    onError(null);
    await runWithErrorHandling(
      async () => {
        const next = await createDocumentPreviewObjectUrl(id, controller.signal);
        if (controller.signal.aborted) {
          revokeDocumentPreviewObjectUrl(next.url);
          return;
        }
        previewUrl.current = next.url;
        setPreview({ ...next, id, title });
      },
      (error) => {
        if (!controller.signal.aborted) onError(error);
      },
      () => {
        if (!controller.signal.aborted) setPreviewBusyId(null);
      },
    );
  };

  const renderTranslationPdf = async (id: string) => {
    setPreviewBusyId(id);
    await runWithErrorHandling(
      async () => {
        const rendered = await renderDocumentTranslationPdf(id);
        clearApiCache("/documents");
        await openPreview(rendered.id, rendered.original_filename);
      },
      (error) => {
        closePreview();
        onError(error);
      },
      () => setPreviewBusyId(null),
    );
  };

  const changed = () => {
    clearApiCache("/documents");
    clearApiCache(`/providers/${providerId}/documents`);
    onChanged();
  };

  const unlink = async () => {
    if (!unlinkTarget || unlinkBusy) return;
    setUnlinkBusy(true);
    onError(null);
    await runWithErrorHandling(
      async () => {
        await apiFetch(`/providers/${providerId}/documents/${unlinkTarget.id}`, { method: "DELETE" });
        changed();
      },
      onError,
      () => {
        setUnlinkBusy(false);
        setUnlinkTarget(null);
      },
    );
  };

  const closeDelete = () => {
    setDeleteTarget(null);
    setDeleteError("");
    setDeleteReason("");
  };

  const deleteErrorText = (error: unknown) => {
    const code = error instanceof ApiRequestError ? String(error.body?.error) : "";
    if (/_(delivery|file)_protected$/.test(code)) return labels.protectedFile;
    if (code === "Invoice source document is already in use") return labels.invoiceFile;
    return error instanceof Error && error.message ? error.message : t.documents_failed_delete_file;
  };

  const deleteFile = async () => {
    if (!deleteTarget || deleteBusy) return;
    if (!deleteReason.trim()) {
      setDeleteError(t.documents_delete_file_reason_required);
      return;
    }
    setDeleteBusy(true);
    setDeleteError("");
    await runWithErrorHandling(
      async () => {
        await deleteStoredDocumentFile(deleteTarget.id, deleteReason.trim());
        closeDelete();
        changed();
      },
      (error) => setDeleteError(deleteErrorText(error)),
      () => setDeleteBusy(false),
    );
  };

  const button = (document: ProviderDocument, Icon: LucideIcon, label: string, onClick: () => void, busy = false) => (
    <Button
      type="button"
      size="icon-sm"
      variant="ghost"
      className="pointer-coarse:min-h-11 pointer-coarse:min-w-11"
      title={label}
      aria-label={`${label}: ${titleOf(document)}`}
      disabled={busy}
      onClick={onClick}
    >
      {busy ? <LoaderCircle className="animate-spin" /> : <Icon />}
    </Button>
  );

  const renderActions = (document: ProviderDocument) => {
    const title = titleOf(document);
    return (
      <>
        {button(document, Eye, t.documents_preview, () => void openPreview(document.id, title), previewBusyId === document.id)}
        <DocumentSignatureAction documentId={document.id} title={title} iconOnly onDone={onChanged} />
        {canTranslate
          ? button(document, Languages, labels.translate, () => setTranslation({ id: document.id, title, language: null }))
          : null}
        {button(document, Download, t.documents_download, () => {
          onError(null);
          void downloadApiFile(`/documents/${document.id}/download`, title).catch(onError);
        })}
        {canManage && document.can_unlink
          ? button(document, Unlink, labels.unlink, () => setUnlinkTarget(document))
          : null}
        {canDelete ? button(document, Trash2, t.documents_delete_file, () => setDeleteTarget(document)) : null}
      </>
    );
  };

  const dialogs = (
    <>
      {preview ? (
        <Suspense fallback={null}>
          <LazyPreviewDialog
            documentPreview={preview}
            documentPreviewBusy={previewBusyId !== null}
            canUpdateTranslation={canTranslate}
            documents={documents}
            onClose={closePreview}
            onRenderTranslationPdf={(id) => void renderTranslationPdf(id)}
            onOpenTranslationDialog={setTranslation}
            onSignatureDone={onChanged}
            lang={lang}
            t={t}
            l={(key) => t.uiText[key] ?? key}
          />
        </Suspense>
      ) : null}
      {translation ? (
        <Suspense fallback={null}>
          <LazyTranslationDialog
            documentId={translation.id}
            title={translation.title}
            documentLanguage={translation.language}
            editing={translation.editing ?? null}
            open
            onOpenChange={(open) => {
              if (!open) setTranslation(null);
            }}
            onSaved={changed}
          />
        </Suspense>
      ) : null}
      <DirtyDismissConfirmDialog
        open={unlinkTarget !== null}
        title={labels.unlinkTitle}
        message={unlinkTarget ? titleOf(unlinkTarget) : ""}
        cancelLabel={t.common_cancel}
        confirmLabel={labels.unlink}
        confirmDisabled={unlinkBusy}
        onCancel={() => setUnlinkTarget(null)}
        onConfirm={() => void unlink()}
      />
      {deleteTarget ? (
        <Suspense fallback={null}>
          <LazyDeleteDialog
            open
            onOpenChange={(open) => {
              if (!open && !deleteBusy) closeDelete();
            }}
            onConfirm={() => void deleteFile()}
            targetName={titleOf(deleteTarget)}
            deleteBusy={deleteBusy}
            deleteError={deleteError}
            deleteReason={deleteReason}
            onDeleteReasonChange={setDeleteReason}
            t={t}
          />
        </Suspense>
      ) : null}
    </>
  );

  return { renderActions, dialogs };
}
