import { AlertTriangle, FileText, Plus, ScanText } from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { SectionHeading } from "@/components/ui/section-heading";
import { cn } from "@/lib/utils";
import type {
  ClinicalDocumentImportTarget,
  clinicalDocumentTextPages,
} from "@/pages/patients/data/clinical-document-import";
import {
  targetIcons,
  targetLabels,
  targetOrder,
  type Bilingual,
  type ConstructorDraftState,
} from "./constants-and-helpers";

type SourceTextPage = ReturnType<typeof clinicalDocumentTextPages>[number];

export function ImportSourceTextView({
  lang,
  tx,
  reviewReady,
  sourcePages,
  selectedSourcePage,
  pageSelection,
  selectionToAppend,
  constructorDraft,
  onSelectPage,
  onOpenConstructor,
  onAppendSelection,
  onSelectionChange,
}: {
  lang: string;
  tx: Bilingual;
  reviewReady: boolean;
  sourcePages: SourceTextPage[];
  selectedSourcePage: SourceTextPage | null;
  pageSelection: string;
  selectionToAppend: string;
  constructorDraft: ConstructorDraftState | null;
  onSelectPage: (pageNumber: number) => void;
  onOpenConstructor: (
    target: ClinicalDocumentImportTarget,
    anchor: "source" | ClinicalDocumentImportTarget,
    fromSelection: boolean,
  ) => void;
  onAppendSelection: () => void;
  onSelectionChange: (selection: { text: string; page: number } | null) => void;
}) {
  return (
    <section className="space-y-4">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <h4 className="text-sm font-semibold">
          <SectionHeading icon={ScanText}>
            {tx("Распознанный текст по страницам", "Erkannter Text nach Seiten")}
          </SectionHeading>
        </h4>
        {selectedSourcePage?.extraction ? (
          <div className="flex flex-wrap items-center gap-1.5 text-[11px]">
            <Badge variant="outline" className="rounded-full bg-card font-normal">
              {selectedSourcePage.extraction.source === "ocr"
                ? "OCR"
                : tx("Текст PDF", "PDF-Text")}
            </Badge>
            {selectedSourcePage.extraction.ocr_confidence !== null ? (
              <Badge variant="outline" className="rounded-full bg-blue-50 font-normal text-blue-700">
                {`OCR ${Math.round(selectedSourcePage.extraction.ocr_confidence * 100)}%`}
              </Badge>
            ) : null}
          </div>
        ) : null}
      </div>

      {sourcePages.length > 0 ? (
        <div className="overflow-x-auto overscroll-x-contain pb-1">
          <div
            className="flex w-max min-w-full justify-center gap-1.5"
            role="group"
            aria-label={tx("Страницы документа", "Dokumentseiten")}
          >
            {sourcePages.map((page) => {
              const selected = page.pageNumber === selectedSourcePage?.pageNumber;
              const hasText = page.text.trim().length > 0;
              return (
                <button
                  key={page.pageNumber}
                  type="button"
                  data-workspace-tab
                  className="inline-flex h-9 shrink-0 items-center gap-2 rounded-lg border px-3 text-xs font-medium transition-colors"
                  aria-pressed={selected}
                  onClick={() => onSelectPage(page.pageNumber)}
                >
                  <span>{tx(`Страница ${page.pageNumber}`, `Seite ${page.pageNumber}`)}</span>
                  <span
                    aria-label={hasText
                      ? tx("Текст распознан", "Text erkannt")
                      : tx("Текст не распознан", "Kein Text erkannt")}
                    className={cn(
                      "size-1.5 rounded-full",
                      selected
                        ? hasText ? "bg-primary-foreground" : "bg-primary-foreground/55"
                        : hasText ? "bg-emerald-500" : "bg-slate-300",
                    )}
                  />
                </button>
              );
            })}
          </div>
        </div>
      ) : null}

      {selectedSourcePage?.textScope === "document" ? (
        <div className="flex gap-2 rounded-lg border border-amber-200 bg-amber-50 p-3 text-xs text-amber-900">
          <AlertTriangle className="size-4 shrink-0" />
          <span>
            {tx(
              "Это старый снимок: текст сохранён целиком без границ страниц. Для точной привязки запустите повторное распознавание.",
              "Dies ist ein älterer Snapshot: Der Text wurde ohne Seitengrenzen gespeichert. Für eine genaue Zuordnung erneut erkennen lassen.",
            )}
          </span>
        </div>
      ) : null}

      {reviewReady ? (
        <div
          data-clinical-import-selection-actions
          className="sticky top-0 z-10 space-y-3 rounded-xl border border-border/70 bg-card/95 p-3 shadow-sm backdrop-blur"
        >
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-xs font-semibold">
              {pageSelection
                ? tx("Создать блок из выделенного как", "Block aus Auswahl erstellen als")
                : tx("Выделите текст ниже или добавьте блок", "Text unten markieren oder Block hinzufügen")}
            </span>
            {targetOrder.map((target) => {
              const TargetIcon = targetIcons[target];
              return (
                <Button
                  key={target}
                  type="button"
                  size="sm"
                  variant="ghost"
                  data-workspace-tab
                  aria-pressed={constructorDraft?.anchor === "source" && constructorDraft.target === target}
                  className="h-8 gap-1.5 rounded-full text-xs"
                  onClick={() => onOpenConstructor(target, "source", Boolean(pageSelection))}
                >
                  <TargetIcon aria-hidden="true" className="size-3.5" />
                  {targetLabels[target][lang === "de" ? "de" : "ru"]}
                </Button>
              );
            })}
          </div>
          {selectionToAppend && constructorDraft ? (
            <Button
              type="button"
              size="sm"
              className="h-8 gap-1.5 text-xs"
              onClick={onAppendSelection}
            >
              <Plus aria-hidden="true" className="size-3.5" />
              {tx(
                `Добавить выделенное в открытый блок «${targetLabels[constructorDraft.target].ru}»`,
                `Auswahl zum offenen Block „${targetLabels[constructorDraft.target].de}“ hinzufügen`,
              )}
            </Button>
          ) : null}
        </div>
      ) : null}

      {selectedSourcePage?.text.trim() ? (
        <textarea
          readOnly
          value={selectedSourcePage.text}
          className="min-h-[16rem] max-h-[calc(var(--vvh,100dvh)*0.72)] w-full resize-y rounded-xl border border-border/70 bg-muted/70 p-4 font-mono text-base leading-6 text-foreground outline-none selection:bg-accent focus:border-ring focus:ring-2 focus:ring-ring sm:min-h-[24rem] sm:p-5 lg:min-h-[560px] lg:text-[13px] pointer-coarse:text-base"
          onSelect={(event) => {
            if (!reviewReady) return;
            const field = event.currentTarget;
            const fragment = field.value
              .slice(field.selectionStart, field.selectionEnd)
              .trim();
            onSelectionChange(fragment ? { text: fragment, page: selectedSourcePage.pageNumber } : null);
          }}
          aria-label={tx(
            `Распознанный текст страницы ${selectedSourcePage.pageNumber}`,
            `Erkannter Text der Seite ${selectedSourcePage.pageNumber}`,
          )}
        />
      ) : selectedSourcePage ? (
        <div className="flex min-h-[360px] flex-col items-center justify-center rounded-xl border border-dashed border-border bg-muted/20 px-4 py-10 text-center">
          <FileText className="size-8 text-muted-foreground/50" />
          <p className="mt-2 text-sm font-medium">
            {tx(
              `На странице ${selectedSourcePage.pageNumber} текст не распознан`,
              `Auf Seite ${selectedSourcePage.pageNumber} wurde kein Text erkannt`,
            )}
          </p>
          <p className="mt-1 max-w-md text-xs text-muted-foreground">
            {tx(
              "Страница не потеряна: оригинал открыт справа. Проверьте его визуально или запустите повторное распознавание.",
              "Die Seite ist nicht verloren: Das Original ist rechts geöffnet. Visuell prüfen oder erneut erkennen lassen.",
            )}
          </p>
        </div>
      ) : (
        <div className="rounded-xl border border-dashed border-border bg-muted/20 px-4 py-10 text-center">
          <FileText className="mx-auto size-8 text-muted-foreground/50" />
          <p className="mt-2 text-sm font-medium">
            {tx("Полный текст ещё не сохранён", "Gesamttext ist noch nicht gespeichert")}
          </p>
          <p className="mt-1 text-xs text-muted-foreground">
            {tx("Перезапустите обработку этого снимка.", "Diesen Snapshot erneut verarbeiten.")}
          </p>
        </div>
      )}
    </section>
  );
}
