import { FileText, Languages, TriangleAlert } from "lucide-react";

import { autoTranslationLegalCopy } from "@/components/screen-translation";
import { Button } from "@/components/ui/button";
import type { PortalDocumentItem } from "@/pages/patients/model/portal-shared";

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
