import { Download, FileSearch } from "lucide-react";

import { PdfPreview } from "@/components/pdf-pages-preview";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { SectionHeading } from "@/components/ui/section-heading";
import { useLang } from "@/lib/i18n";
import type { InvoicesPageText } from "../../model/invoices-page-helpers";
import type { InvoiceItem } from "../../model/types";
import { downloadInvoicePdf } from "../shared/invoice-downloads";

export type InvoicePdfPreviewDialogProps = {
  preview: { data: ArrayBuffer; title: string } | null;
  detail: InvoiceItem | null;
  text: InvoicesPageText;
  onClose: () => void;
  onDetailError: (message: string | null) => void;
};

export function InvoicePdfPreviewDialog({
  preview,
  detail,
  text,
  onClose,
  onDetailError,
}: InvoicePdfPreviewDialogProps) {
  const { t } = useLang();

  return (
    <Dialog
      open={Boolean(preview)}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <DialogContent className="flex h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] w-[calc(100vw-1rem)] max-w-none flex-col gap-0 overflow-hidden rounded-lg p-0 duration-0 data-closed:animate-none data-open:animate-none sm:h-[min(calc(var(--vvh,100dvh)-2rem),52rem)] sm:w-[min(96vw,84rem)] sm:max-w-[84rem]">
        <DialogHeader className="shrink-0 border-b border-border px-4 py-3 pr-14 sm:px-5 sm:pr-14">
          <div className="flex min-w-0 flex-wrap items-center justify-between gap-2 sm:gap-3">
            <div className="min-w-0 flex-1">
              <DialogTitle className="truncate text-base">
                <SectionHeading icon={FileSearch}>
                  {preview?.title ?? text.previewPdf}
                </SectionHeading>
              </DialogTitle>
              <DialogDescription className="truncate">application/pdf</DialogDescription>
            </div>
            {detail ? (
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="min-h-9 shrink-0 gap-1.5 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                onClick={() =>
                  void downloadInvoicePdf(
                    detail.id,
                    detail.invoice_number ? `${detail.invoice_number}.pdf` : "",
                    t.revenue_invoices_pdf_fallback_filename,
                  ).catch((error) =>
                    onDetailError(
                      error instanceof Error ? error.message : text.pdfDownloadError,
                    ),
                  )
                }
              >
                <Download className="size-3.5" />
                {text.downloadPdf}
              </Button>
            ) : null}
          </div>
        </DialogHeader>
        <div className="min-h-0 flex-1 bg-muted p-3 pb-[max(0.75rem,var(--safe-area-bottom))]">
          {preview ? (
            <PdfPreview
              source={preview.data}
              className="h-full overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] rounded-lg border border-border bg-muted/40 p-3"
            />
          ) : null}
        </div>
      </DialogContent>
    </Dialog>
  );
}
