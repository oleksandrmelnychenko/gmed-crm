import { Download, FileSearch, FileText, Languages } from "lucide-react";

import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { SectionHeading } from "@/components/ui/section-heading";
import type { Lang } from "@/lib/i18n";
import { localizeDocumentCode } from "@/lib/required-document-labels";
import { downloadDocumentFile } from "../../data/document-api";
import {
  documentTranslationActionLabel,
  type DocumentPreviewData,
  type DocumentsLocalizer,
  type DocumentsPageTranslations,
  type TranslationDialogTarget,
} from "../../model/document-page-helpers";
import type { DocumentItem } from "../../model/types";
import { DocumentPreviewSurface } from "../document-preview-surface";
import { DocumentSignatureAction } from "../document-signature-action";
import { DetachDocumentButton } from "../floating-viewer/detach-document-button";

export type DocumentPreviewDialogProps = {
  documentPreview: DocumentPreviewData;
  documentPreviewBusy: boolean;
  canUpdateTranslation: boolean;
  documents: (Pick<DocumentItem, "id" | "auto_name" | "original_filename"> & { has_stored_file?: boolean })[];
  onClose: () => void;
  onRenderTranslationPdf: (id: string) => void;
  onOpenTranslationDialog: (target: TranslationDialogTarget) => void;
  onSignatureDone: () => void;
  lang: Lang;
  t: DocumentsPageTranslations;
  l: DocumentsLocalizer;
};

export function DocumentPreviewDialog({
  documentPreview,
  documentPreviewBusy,
  canUpdateTranslation,
  documents,
  onClose,
  onRenderTranslationPdf,
  onOpenTranslationDialog,
  onSignatureDone,
  lang,
  t,
  l,
}: DocumentPreviewDialogProps) {
  return (
    <Dialog
      open={Boolean(documentPreview)}
      onOpenChange={(open) => {
        if (!open) {
          onClose();
        }
      }}
    >
      <DialogContent
        className="flex h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] max-h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] max-w-none flex-col gap-0 overflow-hidden rounded-xl p-0 sm:h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] sm:max-h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] sm:pb-0 duration-0 data-closed:animate-none data-open:animate-none sm:w-[min(94vw,calc(100vw-2rem-var(--safe-area-left)-var(--safe-area-right)))] lg:w-[min(78vw,1500px)] sm:max-w-[1500px]"
      >
        <DialogHeader className="shrink-0 border-b border-border/70 px-4 py-3 sm:px-5 sm:py-4">
          <div className="flex min-w-0 flex-wrap items-start justify-between gap-4 pr-14">
            <div className="min-w-0">
              <DialogTitle className="truncate text-base">
                <SectionHeading icon={FileSearch}>
                  {documentPreview.title ?? t.documents_preview}
                </SectionHeading>
              </DialogTitle>
              <DialogDescription className="truncate">
                {documentPreview.contentType ?? ""}
              </DialogDescription>
            </div>
            <div className="flex flex-wrap items-center gap-2">
              {canUpdateTranslation &&
              documentPreview.contentType.toLowerCase().startsWith("text/plain") ? (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="min-h-10 shrink-0 gap-1.5 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                  disabled={documentPreviewBusy}
                  onClick={() => onRenderTranslationPdf(documentPreview.id)}
                >
                  <FileText className="size-3.5" />
                  {lang === "de" ? "PDF erstellen" : "Сформировать PDF"}
                </Button>
              ) : null}
              {canUpdateTranslation ? (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="min-h-10 shrink-0 gap-1.5 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                  onClick={() =>
                    onOpenTranslationDialog({
                      id: documentPreview.id,
                      title: documentPreview.title,
                      language: null,
                    })
                  }
                >
                  <Languages className="size-3.5" />
                  {documentTranslationActionLabel(lang)}
                </Button>
              ) : null}
              <DocumentSignatureAction
                documentId={documentPreview.id}
                title={documentPreview.title}
                onDone={onSignatureDone}
              />
              <DetachDocumentButton
                className="size-10 rounded-lg pointer-coarse:size-11 lg:pointer-fine:size-8"
                documentId={documentPreview.id}
                title={documentPreview.title}
                list={documents
                  .filter((item) => item.has_stored_file !== false)
                  .map((item) => ({
                    id: item.id,
                    title: item.original_filename ?? localizeDocumentCode(item.auto_name, l),
                  }))}
                onDetached={onClose}
              />
              <Button
                type="button"
                variant="default"
                size="sm"
                className="min-h-10 shrink-0 gap-1.5 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                onClick={() =>
                  void downloadDocumentFile(documentPreview.id, documentPreview.title)
                }
              >
                <Download className="size-3.5" />
                {t.documents_download}
              </Button>
            </div>
          </div>
        </DialogHeader>
        <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain [-webkit-overflow-scrolling:touch] bg-muted p-3 pb-[max(0.75rem,var(--safe-area-bottom,env(safe-area-inset-bottom,0px)))]">
          <DocumentPreviewSurface
            preview={documentPreview}
            title={documentPreview.title || t.documents_preview}
            className="h-full min-h-[260px] w-full lg:min-h-[560px]"
          />
        </div>
      </DialogContent>
    </Dialog>
  );
}

export default DocumentPreviewDialog;
