import type { ReactNode } from "react";
import {
  ArrowLeft,
  Check,
  CheckCircle2,
  FileText,
  FileUp,
  ListChecks,
  LoaderCircle,
  RotateCcw,
} from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { cn } from "@/lib/utils";
import { DocumentPreviewSurface } from "@/pages/documents/ui/document-preview-surface";
import { DocumentSignatureAction } from "@/pages/documents/ui/document-signature-action";
import type {
  ClinicalDocumentImport,
  ClinicalDocumentImportCandidate,
  ClinicalDocumentImportTarget,
} from "@/pages/patients/data/clinical-document-import";
import type { checkClinicalDocumentSubject } from "@/pages/patients/data/clinical-document-subject";
import {
  appliedObjectCount,
  builderTabClassName,
  importStatusLabels,
  importStatusTone,
  targetIcons,
  targetLabels,
  targetOrder,
  type Bilingual,
  type BuilderTab,
  type PreviewState,
} from "./constants-and-helpers";
import { ImportStatusGlyph } from "./import-upload-history-view";

type SubjectCheck = ReturnType<typeof checkClinicalDocumentSubject>;

export function ImportSheetFooter({
  documentImport,
  reviewReady,
  applyingReady,
  identityImportBlocked,
  subjectCheck,
  medicationReview,
  medicationSelectedCount,
  blockedSelectedCount,
  selectedCount,
  busy,
  tx,
  onClose,
  onApply,
  onReturnToHistory,
}: {
  documentImport: ClinicalDocumentImport | null;
  reviewReady: boolean;
  applyingReady: boolean;
  identityImportBlocked: boolean;
  subjectCheck: SubjectCheck;
  medicationReview: { total: number; unresolved: number };
  medicationSelectedCount: number;
  blockedSelectedCount: number;
  selectedCount: number;
  busy: boolean;
  tx: Bilingual;
  onClose: () => void;
  onApply: () => void;
  onReturnToHistory: () => void;
}) {
  if (reviewReady || applyingReady) {
    return (
      <>
        {identityImportBlocked ? (
          <p className="mr-auto text-xs font-medium text-rose-700">
            {subjectCheck.status === "hard_mismatch"
              ? tx(
                  "Импорт заблокирован: документ не соответствует выбранному пациенту",
                  "Import gesperrt: Dokument passt nicht zum ausgewählten Patienten",
                )
              : subjectCheck.status === "profile_incomplete"
                ? tx(
                    "Исправьте имя в карточке или подтвердите пациента по оригиналу документа",
                    "Name in der Akte korrigieren oder Patienten anhand des Originals bestätigen",
                  )
                : subjectCheck.status === "unavailable"
                  ? tx(
                      "Проверьте личность пациента в оригинале документа",
                      "Patientenidentität im Originaldokument prüfen",
                    )
                  : tx(
                      "Подтвердите расхождение в данных пациента",
                      "Abweichung bei der Patientenidentität bestätigen",
                    )}
          </p>
        ) : reviewReady && medicationReview.unresolved > 0 ? (
          <p className="mr-auto text-xs font-semibold text-amber-800">
            {tx(
              `${medicationReview.unresolved} медикамент(а): выберите «Добавить» или «Не добавлять»`,
              `${medicationReview.unresolved} Medikament(e): „Übernehmen“ oder „Nicht übernehmen“ wählen`,
            )}
          </p>
        ) : reviewReady && blockedSelectedCount > 0 ? (
          <p className="mr-auto text-xs font-medium text-amber-700">
            {tx(
              `${blockedSelectedCount} медикамент(а) требуют проверки перед применением`,
              `${blockedSelectedCount} Medikament(e) müssen vor der Übernahme geprüft werden`,
            )}
          </p>
        ) : applyingReady ? (
          <p className="mr-auto text-xs font-medium text-violet-700">
            {tx("Выбор зафиксирован — импорт можно безопасно продолжить", "Auswahl ist eingefroren – Import kann sicher fortgesetzt werden")}
          </p>
        ) : (
          <span className="mr-auto" />
        )}
        {medicationReview.total > 0 ? (
          <Badge
            variant="outline"
            className={cn(
              "shrink-0 bg-card text-xs",
              reviewReady && medicationReview.unresolved > 0
                ? "border-amber-300 text-amber-900"
                : "border-sky-300 text-sky-900",
            )}
          >
            {tx("Медикаменты", "Medikation")}: {medicationSelectedCount}/{medicationReview.total}
          </Badge>
        ) : null}
        <Button type="button" variant="outline" onClick={onClose}>
          {applyingReady ? tx("Закрыть", "Schließen") : tx("Отмена", "Abbrechen")}
        </Button>
        <Button
          type="button"
          disabled={
            busy ||
            identityImportBlocked ||
            (reviewReady && medicationReview.unresolved > 0) ||
            (reviewReady && selectedCount === 0)
          }
          onClick={onApply}
        >
          {busy ? <LoaderCircle className="size-4 animate-spin" /> : <CheckCircle2 className="size-4" />}
          {applyingReady
            ? tx("Продолжить и завершить", "Fortsetzen und abschließen")
            : tx("Подтвердить и добавить", "Prüfen und übernehmen")}
        </Button>
      </>
    );
  }

  if (documentImport?.status === "applied") {
    return (
      <>
        <div className="mr-auto flex min-w-0 items-center gap-2 text-xs text-emerald-800">
          <CheckCircle2 className="size-4 shrink-0" />
          <span className="truncate font-medium">
            {tx(
              `Добавлено в карту объектов: ${appliedObjectCount(documentImport)}`,
              `In die Akte übernommene Objekte: ${appliedObjectCount(documentImport)}`,
            )}
          </span>
        </div>
        {medicationReview.total > 0 ? (
          <Badge variant="outline" className="border-emerald-300 bg-white text-emerald-800">
            {tx("Медикаменты добавлены", "Medikamente übernommen")}: {documentImport.applied_counts.medications ?? 0}
          </Badge>
        ) : null}
        <Button type="button" variant="outline" onClick={onReturnToHistory}>
          <FileUp className="size-4" />
          {tx("Загрузить ещё документ", "Weiteres Dokument hochladen")}
        </Button>
        <Button type="button" onClick={onClose}>
          <Check className="size-4" />
          {tx("Закрыть", "Schließen")}
        </Button>
      </>
    );
  }

  return null;
}

export function ImportSheetTopBar({
  snapshotReady,
  documentImport,
  activeTab,
  candidatesCount,
  busy,
  lang,
  tx,
  newCount,
  onTabChange,
  onReturnToHistory,
  onRescan,
}: {
  snapshotReady: boolean;
  documentImport: ClinicalDocumentImport | null;
  activeTab: BuilderTab;
  candidatesCount: number;
  busy: boolean;
  lang: string;
  tx: Bilingual;
  newCount: (target: ClinicalDocumentImportTarget) => number;
  onTabChange: (tab: BuilderTab) => void;
  onReturnToHistory: () => void;
  onRescan: () => void;
}) {
  if (snapshotReady) {
    return (
      <div className="shrink-0 overflow-x-auto overflow-y-hidden overscroll-x-contain border-b border-border bg-card">
        <Tabs
          value={activeTab}
          onValueChange={(value) => onTabChange(value as BuilderTab)}
        >
          <div className="flex w-max min-w-full justify-center px-3 py-2">
            <TabsList
              aria-label={tx("Разделы конструктора импорта", "Bereiche des Importassistenten")}
              className="h-auto w-max max-w-none flex-nowrap gap-1 rounded-none bg-transparent p-0"
            >
              <TabsTrigger value="source" className={builderTabClassName}>
                <FileText aria-hidden="true" className="size-4" />
                <span>{tx("Полный текст", "Volltext")}</span>
              </TabsTrigger>
              <TabsTrigger value="all" className={builderTabClassName}>
                <ListChecks aria-hidden="true" className="size-4" />
                <span>{tx("Все", "Alle")}</span>
                <span
                  data-count
                  className="rounded-full bg-muted px-1.5 py-0.5 font-mono text-[10px] leading-none text-muted-foreground"
                >
                  {candidatesCount}
                </span>
              </TabsTrigger>
              {targetOrder.map((target) => {
                const TargetIcon = targetIcons[target];
                return (
                  <TabsTrigger
                    key={target}
                    value={target}
                    className={builderTabClassName}
                  >
                    <TargetIcon aria-hidden="true" className="size-4" />
                    <span>{targetLabels[target][lang === "de" ? "de" : "ru"]}</span>
                    <span
                      data-count
                      className="rounded-full bg-muted px-1.5 py-0.5 font-mono text-[10px] leading-none text-muted-foreground"
                    >
                      {newCount(target)}
                    </span>
                  </TabsTrigger>
                );
              })}
            </TabsList>
          </div>
        </Tabs>
      </div>
    );
  }

  if (documentImport) {
    return (
      <div className="flex h-12 shrink-0 items-center justify-between gap-3 border-b border-border/70 bg-background px-4">
        <Button type="button" size="sm" variant="ghost" onClick={onReturnToHistory}>
          <ArrowLeft className="size-4" />
          {tx("К истории", "Zum Verlauf")}
        </Button>
        <div className="flex min-w-0 items-center gap-2">
          <span className="hidden truncate text-xs text-muted-foreground sm:block">
            {documentImport.document_name}
          </span>
          <DocumentSignatureAction
            documentId={documentImport.document_id}
            title={documentImport.document_name || tx("Документ", "Dokument")}
            iconOnly
          />
          {documentImport.status === "review_required" ? (
            <Button type="button" size="sm" variant="outline" disabled={busy} onClick={onRescan}>
              {busy ? <LoaderCircle className="size-4 animate-spin" /> : <RotateCcw className="size-4" />}
              <span className="hidden sm:inline">
                {tx("Пересканировать документ", "Dokument neu scannen")}
              </span>
              <span className="sm:hidden">{tx("Пересканировать", "Neu scannen")}</span>
            </Button>
          ) : null}
          <Badge variant="outline" className={importStatusTone[documentImport.status]}>
            <ImportStatusGlyph status={documentImport.status} />
            {importStatusLabels[documentImport.status][lang === "de" ? "de" : "ru"]}
          </Badge>
        </div>
      </div>
    );
  }

  return null;
}

export function ImportPreviewAside({
  reviewReady,
  showSourceConstructor,
  sourceConstructorNode,
  activeCandidate,
  preview,
  previewError,
  activePage,
  documentName,
  tx,
}: {
  reviewReady: boolean;
  showSourceConstructor: boolean;
  sourceConstructorNode: ReactNode;
  activeCandidate: ClinicalDocumentImportCandidate | null;
  preview: PreviewState | null;
  previewError: string;
  activePage: number;
  documentName?: string | null;
  tx: Bilingual;
}) {
  return (
    <aside className="flex min-h-0 flex-col bg-card">
      {reviewReady && showSourceConstructor ? (
        <div
          data-clinical-import-source-constructor
          className="max-h-[70%] shrink-0 overflow-y-auto border-b border-border/70 p-3"
        >
          {sourceConstructorNode}
        </div>
      ) : null}
      {activeCandidate ? (
        <div className="shrink-0 border-b border-border/70 bg-card px-4 py-3">
          <p className="max-h-56 overflow-y-auto whitespace-pre-wrap pr-2 text-xs leading-5 text-foreground">
            {activeCandidate.source.text}
          </p>
        </div>
      ) : null}

      <div className="min-h-0 flex-1 p-3">
        {preview ? (
          preview.contentType.startsWith("image/") ? (
            <div className="flex h-full items-start justify-center overflow-auto rounded-lg border border-border bg-card p-3">
              <img src={preview.url} alt={tx("Медицинский документ", "Medizinisches Dokument")} className="max-w-full bg-white" />
            </div>
          ) : (
            <DocumentPreviewSurface
              preview={preview}
              page={activePage}
              title={documentName ?? tx("Предпросмотр документа", "Dokumentvorschau")}
              className="h-full w-full shadow-sm"
            />
          )
        ) : previewError ? (
          <div className="flex h-full items-center justify-center rounded-lg border border-dashed border-border bg-card p-6 text-center text-sm text-muted-foreground">
            {previewError}
          </div>
        ) : (
          <div className="flex h-full flex-col items-center justify-center gap-3 rounded-lg border border-dashed border-border bg-card p-6 text-center">
            <FileText className="size-10 text-muted-foreground/60" />
            <p className="text-sm font-medium">{tx("Документ появится здесь", "Dokument erscheint hier")}</p>
          </div>
        )}
      </div>
    </aside>
  );
}
