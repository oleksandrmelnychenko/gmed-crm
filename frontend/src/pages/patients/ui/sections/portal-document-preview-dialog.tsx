import {
  Download,
  FileSearch,
  FileText,
  FileWarning,
  Languages,
  LoaderCircle,
  TriangleAlert,
} from "lucide-react";

import { autoTranslationLegalCopy } from "@/components/screen-translation";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { SectionHeading } from "@/components/ui/section-heading";
import type { Translations } from "@/lib/i18n";
import { usePortalLang, type PortalLang } from "@/lib/portal-i18n";
import { supportsInlineDocumentPreview } from "@/pages/documents/data/document-api";
import { DocumentPreviewSurface } from "@/pages/documents/ui/document-preview-surface";
import type {
  PortalDocumentItem,
  PortalUploadedDocumentItem,
} from "@/pages/patients/model/portal-shared";

import type { PortalDocumentPreview } from "../../model/portal-documents-model";

export function PortalDocumentTranslationNotice({
  isTranslated,
  originalDocument,
  returnToTranslation,
  lang,
  onOpenOriginal,
  onReturnToTranslation,
}: {
  isTranslated: boolean;
  originalDocument: PortalDocumentItem | null;
  returnToTranslation: PortalDocumentItem | null;
  lang: string;
  onOpenOriginal: (original: PortalDocumentItem) => void;
  onReturnToTranslation: (translation: PortalDocumentItem) => void;
}) {
  const copy = autoTranslationLegalCopy(lang);

  if (isTranslated) {
    return (
      <div
        role="note"
        data-testid="portal-document-preview-translation-disclaimer"
        className="flex shrink-0 flex-col gap-2 border-b border-amber-200 bg-amber-50/90 px-4 py-2.5 text-xs leading-relaxed text-amber-950 sm:flex-row sm:items-center sm:justify-between sm:px-5 dark:border-amber-900/70 dark:bg-amber-950/35 dark:text-amber-100"
      >
        <div className="flex min-w-0 items-start gap-2">
          <TriangleAlert
            aria-hidden="true"
            className="mt-0.5 size-4 shrink-0 text-amber-700 dark:text-amber-300"
          />
          <p className="min-w-0">{copy.disclaimer}</p>
        </div>
        {originalDocument ? (
          <Button
            type="button"
            variant="outline"
            size="sm"
            data-testid="portal-document-preview-open-original"
            onClick={() => onOpenOriginal(originalDocument)}
            className="min-h-10 shrink-0 gap-1.5 rounded-lg border-amber-300 bg-background/90 text-xs text-amber-950 hover:bg-amber-100 sm:h-8 sm:min-h-0 dark:border-amber-800 dark:bg-amber-950/60 dark:text-amber-100 dark:hover:bg-amber-900/50 pointer-coarse:min-h-11"
          >
            <FileText aria-hidden="true" className="size-3.5 shrink-0" />
            {copy.openOriginalWithLang}
          </Button>
        ) : null}
      </div>
    );
  }

  if (returnToTranslation) {
    return (
      <div
        role="status"
        data-testid="portal-document-preview-original-bar"
        className="flex shrink-0 flex-col gap-2 border-b border-sky-200 bg-sky-50/80 px-4 py-2 text-xs text-sky-950 sm:flex-row sm:items-center sm:justify-between sm:px-5 dark:border-sky-900/70 dark:bg-sky-950/35 dark:text-sky-100"
      >
        <span className="inline-flex items-center gap-1.5 font-medium">
          <FileText aria-hidden="true" className="size-3.5 shrink-0" />
          {copy.viewingOriginalLabel}
        </span>
        <Button
          type="button"
          variant="outline"
          size="sm"
          data-testid="portal-document-preview-back-to-translation"
          onClick={() => onReturnToTranslation(returnToTranslation)}
          className="min-h-10 shrink-0 gap-1.5 rounded-lg text-xs sm:h-8 sm:min-h-0 pointer-coarse:min-h-11"
        >
          <Languages aria-hidden="true" className="size-3.5 shrink-0" />
          {copy.backToTranslation}
        </Button>
      </div>
    );
  }

  return null;
}

export function PortalDocumentPreviewDialog({
  preview,
  previewBusy,
  previewError,
  busyId,
  activePreviewReleasedItem,
  activePreviewUploadItem,
  activePreviewIsTranslated,
  activePreviewOriginalDocument,
  activePreviewReturnTranslation,
  portalLang,
  t,
  onClose,
  onConfirm,
  onRequestTranslation,
  onDownloadReleased,
  onDownloadUpload,
  onOpenOriginal,
  onReturnToTranslation,
}: {
  preview: PortalDocumentPreview | null;
  previewBusy: boolean;
  previewError: string;
  busyId: string | null;
  activePreviewReleasedItem: PortalDocumentItem | null;
  activePreviewUploadItem: PortalUploadedDocumentItem | null;
  activePreviewIsTranslated: boolean;
  activePreviewOriginalDocument: PortalDocumentItem | null;
  activePreviewReturnTranslation: PortalDocumentItem | null;
  portalLang: PortalLang;
  t: Translations;
  onClose: () => void;
  onConfirm: (documentId: string) => void;
  onRequestTranslation: (item: PortalDocumentItem) => void;
  onDownloadReleased: (item: PortalDocumentItem) => void;
  onDownloadUpload: (item: PortalUploadedDocumentItem) => void;
  onOpenOriginal: (original: PortalDocumentItem) => void;
  onReturnToTranslation: (translation: PortalDocumentItem) => void;
}) {
  const { ptx } = usePortalLang();

  const handleDownloadActive = () => {
    if (activePreviewReleasedItem) {
      onDownloadReleased(activePreviewReleasedItem);
    } else if (activePreviewUploadItem) {
      onDownloadUpload(activePreviewUploadItem);
    }
  };

  return (
    <Dialog
      open={Boolean(preview)}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <DialogContent
        data-testid="portal-document-preview-dialog"
        className="flex h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] w-auto max-w-[calc(100vw-1rem-var(--safe-area-left)-var(--safe-area-right))] flex-col overflow-hidden rounded-xl p-0 duration-0 data-closed:animate-none data-open:animate-none sm:w-[78vw] sm:max-w-[1200px]"
      >
        <DialogHeader className="shrink-0 border-b border-border/70 px-4 py-3 sm:px-5 sm:py-4">
          <div className="flex min-w-0 flex-wrap items-start justify-between gap-3 pr-10">
            <div className="min-w-0">
              <DialogTitle className="truncate text-base">
                <SectionHeading icon={FileSearch}>
                  {preview?.title ?? t.documents_preview}
                </SectionHeading>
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
                    onClick={() => onConfirm(activePreviewReleasedItem.id)}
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
                      onClose();
                      onRequestTranslation(activePreviewReleasedItem);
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
                  onClick={handleDownloadActive}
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
        <PortalDocumentTranslationNotice
          isTranslated={activePreviewIsTranslated}
          originalDocument={activePreviewOriginalDocument}
          returnToTranslation={activePreviewReturnTranslation}
          lang={portalLang}
          onOpenOriginal={onOpenOriginal}
          onReturnToTranslation={onReturnToTranslation}
        />
        <div className="min-h-0 flex-1 overflow-hidden bg-muted p-3">
          {previewBusy ? (
            <div className="flex h-full min-h-72 items-center justify-center rounded-lg border border-border bg-card text-sm text-muted-foreground">
              <LoaderCircle className="mr-2 size-4 animate-spin" />
              {t.documents_loading_document}
            </div>
          ) : previewError ? (
            <div className="flex h-full min-h-72 flex-col items-center justify-center gap-3 rounded-lg border border-destructive/30 bg-card p-6 text-center text-sm text-destructive">
              <p>{previewError}</p>
              {preview ? (
                <Button type="button" variant="outline" size="sm" onClick={handleDownloadActive}>
                  <Download className="size-3.5" />
                  {t.portal_documents_download}
                </Button>
              ) : null}
            </div>
          ) : preview?.url && supportsInlineDocumentPreview(preview.contentType) ? (
            <DocumentPreviewSurface
              preview={preview}
              title={preview.title || t.documents_preview}
              className="h-full min-h-0 w-full"
            />
          ) : preview?.url ? (
            <div
              data-testid="portal-document-preview-unsupported"
              className="flex h-full min-h-72 flex-col items-center justify-center gap-4 rounded-lg border border-border bg-card p-8 text-center"
            >
              <FileWarning className="size-8 text-muted-foreground" />
              <p className="max-w-md text-sm text-muted-foreground">
                {ptx({
                  de: "Dieses Dateiformat kann nicht direkt im Browser angezeigt werden. Laden Sie die Datei herunter, um sie zu öffnen.",
                  ru: "Этот формат нельзя показать прямо в браузере. Скачайте файл, чтобы открыть его.",
                  en: "This file format cannot be displayed directly in the browser. Download the file to open it.",
                  es: "Este formato de archivo no se puede mostrar directamente en el navegador. Descargue el archivo para abrirlo.",
                })}
              </p>
              <Button
                type="button"
                size="sm"
                className="min-h-10 gap-1.5 rounded-lg sm:h-8 sm:min-h-0 pointer-coarse:min-h-11"
                disabled={busyId === preview.id}
                onClick={handleDownloadActive}
              >
                <Download className="size-3.5" />
                {t.portal_documents_download}
              </Button>
            </div>
          ) : null}
        </div>
      </DialogContent>
    </Dialog>
  );
}
