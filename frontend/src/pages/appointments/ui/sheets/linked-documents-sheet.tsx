import { memo, useEffect, useRef, useState } from "react";
import { FileSearch, FolderOpen, LoaderCircle } from "lucide-react";

import { SectionHeading } from "@/components/ui/section-heading";
import { DocumentsGrid } from "@/components/documents-grid";
import {
  formatDocumentStatusLabel,
  formatVisibilityLabel,
} from "@/pages/documents/model/document-model";
import { DocumentSignatureAction } from "@/pages/documents/ui/document-signature-action";
import { Banner, EmptyCell } from "@/components/ui-shell";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { useLang } from "@/lib/i18n";
import { localizeDocumentCode } from "@/lib/required-document-labels";
import { runWithErrorHandling } from "@/pages/appointments/model/async-helpers";
import { useAppointmentLabels } from "@/pages/appointments/model/labels";
import type { LinkedDocumentItem } from "@/pages/appointments/model/types";
import {
  linkedDocumentSensitivityBadge,
  linkedDocumentStatusBadge,
  linkedDocumentVisibilityBadge,
} from "@/pages/appointments/appearance/linked-document-badges";
import { AppointmentPreviewSheet } from "@/pages/appointments/ui/shared/workspace-primitives";
import {
  createDocumentPreviewObjectUrl,
  revokeDocumentPreviewObjectUrl,
} from "@/pages/documents/data/document-api";
import { DocumentPreviewSurface } from "@/pages/documents/ui/document-preview-surface";
import { DetachDocumentButton } from "@/pages/documents/ui/floating-viewer/detach-document-button";

export type LinkedDocumentsSheetProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  loading: boolean;
  error: string;
  items: LinkedDocumentItem[];
  formatDateTime: (value?: string | null) => string;
};

function LinkedDocumentsSheet({
  open,
  onOpenChange,
  loading,
  error,
  items,
  formatDateTime,
}: LinkedDocumentsSheetProps) {
  const { appointmentText } = useAppointmentLabels();
  const { t } = useLang();
  const [preview, setPreview] = useState<{
    contentType: string;
    id: string;
    pdfData?: ArrayBuffer;
    title: string;
    url: string;
  } | null>(null);
  const previewBusyIdRef = useRef<string | null>(null);
  const [previewError, setPreviewError] = useState("");
  const previewUrlRef = useRef<string | null>(null);

  function closePreview() {
    if (previewUrlRef.current) {
      revokeDocumentPreviewObjectUrl(previewUrlRef.current);
      previewUrlRef.current = null;
    }
    setPreview(null);
  }

  useEffect(
    () => () => {
      if (previewUrlRef.current) {
        revokeDocumentPreviewObjectUrl(previewUrlRef.current);
      }
    },
    [],
  );

  async function openPreview(id: string, title: string) {
    if (previewBusyIdRef.current) return;
    previewBusyIdRef.current = id;
    setPreviewError("");
    await runWithErrorHandling(
      async () => {
        const nextPreview = await createDocumentPreviewObjectUrl(id);
        closePreview();
        previewUrlRef.current = nextPreview.url;
        setPreview({ ...nextPreview, id, title });
      },
      (nextError) => {
        setPreviewError(
          nextError instanceof Error
            ? nextError.message
            : t.documents_failed_open_preview,
        );
      },
      () => {
        previewBusyIdRef.current = null;
      },
    );
  }

  return (
    <>
      <AppointmentPreviewSheet
        icon={FolderOpen}
        open={open}
        onOpenChange={(nextOpen) => {
          if (!nextOpen) closePreview();
          onOpenChange(nextOpen);
        }}
        title={appointmentText("appointments_documents")}
        description={appointmentText("appointments_documents_from_the_current_appointment_context")}
        maxWidthClassName="sm:max-w-[760px]"
        bodyClassName="space-y-4 px-5 py-4"
      >
        {previewError ? <Banner tone="error" withIcon>{previewError}</Banner> : null}
        {loading ? (
          <div className="flex min-h-[220px] items-center justify-center text-sm text-muted-foreground">
            <LoaderCircle className="mr-2 size-4 animate-spin" />
            {appointmentText("appointments_loading_documents")}
          </div>
        ) : error ? (
          <Banner tone="error" withIcon>{error}</Banner>
        ) : items.length === 0 ? (
          <EmptyCell>
            {appointmentText("appointments_no_documents_in_this_context")}
          </EmptyCell>
        ) : (
          <DocumentsGrid
            documents={items.map((item) => ({
              ...item,
              is_latest_version: item.version_number >= item.version_count,
              needs_categorization: false,
              data_sensitivity: "standard",
            }))}
            showSelection={false}
            selectedDocumentIds={[]}
            selectedId={null}
            labels={{
              selectBulkShare: t.documents_select_bulk_share,
              preview: t.documents_preview,
              filename: t.documents_filename,
              patient: t.orders_patient,
              category: t.documents_category,
              status: t.users_status,
              visibility: appointmentText("appointments_visibility"),
              uploadedBy: t.documents_uploaded_by,
              unclassified: t.documents_unclassified,
              current: appointmentText("appointments_current"),
              pidFallback: "PID",
              notSet: t.common_not_set,
              unknownUploader: t.documents_unknown_uploader,
              needsCategorization: appointmentText("appointments_needs_categorization"),
            }}
            localizeCode={(value) => localizeDocumentCode(value, appointmentText)}
            onSelectionChange={() => undefined}
            onToggleSelection={() => undefined}
            onOpenDocument={() => undefined}
            onPreviewDocument={(id, title) => void openPreview(id, title)}
            statusBadge={linkedDocumentStatusBadge}
            visibilityBadge={linkedDocumentVisibilityBadge}
            sensitivityBadge={linkedDocumentSensitivityBadge}
            formatStatusLabel={(value) => formatDocumentStatusLabel(value, t)}
            formatVisibilityLabel={(value, portalReleased, status) =>
              formatVisibilityLabel(value, t, portalReleased, status)
            }
            formatSensitivityLabel={() =>
              appointmentText("appointments_standard")
            }
            formatDateTime={formatDateTime}
          />
        )}
      </AppointmentPreviewSheet>

      <Dialog open={Boolean(preview)} onOpenChange={(nextOpen) => !nextOpen && closePreview()}>
        <DialogContent className="flex h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] w-auto max-w-[calc(100vw-1rem-var(--safe-area-left)-var(--safe-area-right))] flex-col overflow-hidden rounded-xl p-0 duration-0 data-closed:animate-none data-open:animate-none sm:h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] sm:w-[min(94vw,1500px)] sm:max-w-[1500px]">
          <DialogHeader className="shrink-0 border-b border-border/70 px-4 py-3 pr-14 sm:px-5 sm:py-4">
            <DialogTitle className="truncate text-base">
              <SectionHeading icon={FileSearch}>{preview?.title ?? t.documents_preview}</SectionHeading>
            </DialogTitle>
            <DialogDescription className="truncate">
              {preview?.contentType ?? ""}
            </DialogDescription>
            {preview ? (
              <div className="flex flex-wrap items-center gap-2 pt-2">
                <DocumentSignatureAction documentId={preview.id} title={preview.title} />
                <DetachDocumentButton
                  className="size-10 rounded-lg pointer-coarse:size-11 lg:pointer-fine:size-8"
                  documentId={preview.id}
                  title={preview.title}
                  list={items.map((item) => ({
                    id: item.id,
                    title: item.original_filename ?? localizeDocumentCode(item.auto_name, appointmentText),
                  }))}
                  onDetached={closePreview}
                />
              </div>
            ) : null}
          </DialogHeader>
          <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain [-webkit-overflow-scrolling:touch] bg-muted p-3 pb-[max(0.75rem,var(--safe-area-bottom,env(safe-area-inset-bottom,0px)))]">
            {preview ? (
              <DocumentPreviewSurface
                preview={preview}
                title={preview.title || t.documents_preview}
                className="h-full min-h-[260px] w-full"
              />
            ) : null}
          </div>
        </DialogContent>
      </Dialog>
    </>
  );
}

export const MemoizedLinkedDocumentsSheet = memo(LinkedDocumentsSheet);
