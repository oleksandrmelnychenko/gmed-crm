import { cn } from "@/lib/utils";
import { useLang } from "@/lib/i18n";
import { PdfPreview } from "@/components/pdf-pages-preview";

import { ZoomableImage } from "./floating-viewer/zoomable-image";

import { documentPreviewSandbox } from "../data/document-api";

export function DocumentPreviewSurface({
  preview,
  title,
  className,
  page,
}: {
  preview: { url?: string; contentType?: string; pdfData?: ArrayBuffer };
  title: string;
  className?: string;
  page?: number;
}) {
  const { lang } = useLang();
  const mimeType = preview.contentType?.split(";", 1)[0]?.trim().toLowerCase() ?? "";
  if (preview.url && mimeType.startsWith("image/")) {
    return (
      <div className={cn("flex min-h-0 flex-col rounded-lg border border-border bg-muted/40", className)}>
        <ZoomableImage key={preview.url} src={preview.url} alt={title} tx={(ru, de) => (lang === "de" ? de : ru)} />
      </div>
    );
  }
  if (preview.pdfData) {
    return (
      <PdfPreview
        source={preview.pdfData}
        page={page}
        className={cn("overflow-y-auto rounded-lg border border-border bg-muted/40 p-3", className)}
      />
    );
  }
  return (
    <iframe
      title={title}
      src={preview.url}
      sandbox={documentPreviewSandbox(preview.contentType)}
      className={cn("rounded-lg border border-border bg-white", className)}
    />
  );
}
