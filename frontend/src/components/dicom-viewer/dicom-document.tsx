import { useEffect, useState } from "react";
import { LoaderCircle } from "lucide-react";

import { PdfPreview } from "@/components/pdf-pages-preview";
import { cn } from "@/lib/utils";

import { imagingRequestHeaders } from "./imaging-api";
import { pdfOfDicom } from "./dicom-intake";
import type { DicomViewerText } from "./viewer-types";

/** The clinic's report from the disc, beside its images. */
export function DicomDocument({ url, text, highlighted, onActivate }: {
  url: string;
  text: DicomViewerText;
  highlighted: boolean;
  onActivate: () => void;
}) {
  const [loaded, setLoaded] = useState<{ url: string; pdf: ArrayBuffer | null } | null>(null);
  useEffect(() => {
    const controller = new AbortController();
    void (async () => {
      const response = await fetch(url, { headers: await imagingRequestHeaders(), signal: controller.signal });
      if (!response.ok) throw new Error(String(response.status));
      return pdfOfDicom(new Uint8Array(await response.arrayBuffer()));
    })().then(
      (pdf) => {
        if (!controller.signal.aborted) setLoaded({ url, pdf });
      },
      () => {
        if (!controller.signal.aborted) setLoaded({ url, pdf: null });
      },
    );
    return () => controller.abort();
  }, [url]);
  const current = loaded?.url === url ? loaded : null;
  return (
    <div
      data-testid="dicom-document"
      onPointerDownCapture={onActivate}
      className={cn("flex min-h-[320px] min-w-0 flex-1 overflow-hidden rounded-lg border border-border bg-muted/40", highlighted && "ring-2 ring-primary")}
    >
      {!current ? <LoaderCircle className="m-auto size-6 animate-spin text-muted-foreground" aria-label={text.loading} /> : null}
      {current?.pdf ? <PdfPreview source={current.pdf} className="min-h-0 w-full flex-1 overflow-y-auto overscroll-y-contain p-3" /> : null}
      {current && !current.pdf ? <p role="alert" className="m-auto px-4 text-sm text-muted-foreground">{text.documentFailed}</p> : null}
    </div>
  );
}
