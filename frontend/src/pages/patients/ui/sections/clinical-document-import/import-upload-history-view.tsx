import type { RefObject } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  ChevronRight,
  CircleAlert,
  Clock3,
  FileInput,
  FileText,
  FileUp,
  History,
  LoaderCircle,
  RefreshCw,
  RotateCcw,
  Trash2,
  XCircle,
} from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { SectionHeading } from "@/components/ui/section-heading";
import { StatusChip } from "@/components/ui/status-chip";
import { cn } from "@/lib/utils";
import type {
  ClinicalDocumentImportStatus,
  ClinicalDocumentImportSummary,
} from "@/pages/patients/data/clinical-document-import";
import {
  appliedObjectCount,
  formatImportDate,
  importStatusLabels,
  importStatusTone,
  type Bilingual,
} from "./constants-and-helpers";

export function ImportStatusGlyph({ status }: { status: ClinicalDocumentImportStatus }) {
  if (status === "processing") return <LoaderCircle className="size-4 animate-spin" />;
  if (status === "queued") return <Clock3 className="size-4" />;
  if (status === "failed" || status === "abandoned") return <AlertTriangle className="size-4" />;
  return <CheckCircle2 className="size-4" />;
}

export function ImportUploadHistoryView({
  lang,
  tx,
  file,
  fileRef,
  busy,
  importRefused,
  imports,
  historyLoading,
  historyError,
  historyBusyId,
  deleteBusy,
  onFileSelected,
  onStartImport,
  onRefreshHistory,
  onOpenImportSnapshot,
  onRescanHistoryItem,
  onAbandonHistoryImport,
  onRequestDelete,
}: {
  lang: string;
  tx: Bilingual;
  file: File | null;
  fileRef: RefObject<HTMLInputElement | null>;
  busy: boolean;
  importRefused: boolean;
  imports: ClinicalDocumentImportSummary[];
  historyLoading: boolean;
  historyError: string;
  historyBusyId: string | null;
  deleteBusy: boolean;
  onFileSelected: (file: File | null) => void;
  onStartImport: () => void;
  onRefreshHistory: () => void;
  onOpenImportSnapshot: (item: ClinicalDocumentImportSummary) => void;
  onRescanHistoryItem: (item: ClinicalDocumentImportSummary) => void;
  onAbandonHistoryImport: (item: ClinicalDocumentImportSummary) => void;
  onRequestDelete: (item: ClinicalDocumentImportSummary) => void;
}) {
  return (
    <div className="min-h-0 flex-1 overflow-y-auto p-5">
      <div className="mx-auto w-full max-w-3xl space-y-4">
        <section className="space-y-3">
          <div className="flex items-center gap-2">
            <h3 className="text-sm font-semibold text-foreground">
              <SectionHeading icon={FileInput}>
                {tx("Добавить данные из документа", "Daten aus Dokument übernehmen")}
              </SectionHeading>
            </h3>
          </div>

          <button
            type="button"
            className={cn(
              "flex min-h-36 w-full cursor-pointer flex-col items-center justify-center rounded-xl border-2 border-dashed bg-card px-5 py-5 text-center transition-colors",
              "hover:border-[var(--brand)]/60 hover:bg-muted/10 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--brand)]/35 focus-visible:ring-offset-2",
              file ? "border-[var(--brand)]/60" : "border-border",
            )}
            onClick={() => fileRef.current?.click()}
            onDragOver={(event) => {
              event.preventDefault();
              event.dataTransfer.dropEffect = "copy";
            }}
            onDrop={(event) => {
              event.preventDefault();
              onFileSelected(event.dataTransfer.files?.[0] ?? null);
            }}
          >
            {file ? (
              <FileText className="size-5 text-emerald-600" />
            ) : (
              <FileUp className="size-5 text-[var(--brand)]" />
            )}
            <span className="mt-2 max-w-full break-words text-xs font-semibold text-foreground">
              {file?.name ?? tx("Выберите PDF или изображение", "PDF oder Bild auswählen")}
            </span>
            <span className="mt-0.5 text-[11px] leading-4 text-muted-foreground">
              {file
                ? tx("Файл готов к обработке", "Datei ist zur Verarbeitung bereit")
                : tx(
                    "Нажмите или перетащите файл в эту область",
                    "Klicken oder Datei in diesen Bereich ziehen",
                  )}
            </span>
            <span className="mt-2 text-[10px] font-medium text-muted-foreground">
              PDF · PNG · JPG · {tx("до 25 МБ", "bis 25 MB")}
            </span>
          </button>
          <input
            ref={fileRef}
            hidden
            type="file"
            accept="application/pdf,image/png,image/jpeg"
            onChange={(event) => onFileSelected(event.target.files?.[0] ?? null)}
          />
          <Button
            type="button"
            size="sm"
            className="h-9 w-full rounded-lg text-xs"
            disabled={!file || busy || importRefused}
            onClick={onStartImport}
          >
            {busy ? <LoaderCircle className="size-4 animate-spin" /> : <FileUp className="size-4" />}
            {tx("Загрузить и построить черновик", "Hochladen und Entwurf erstellen")}
          </Button>
          {importRefused ? (
            <StatusChip role="status" tone="warning" className="flex items-start">
              <CircleAlert aria-hidden="true" className="mt-0.5 size-3.5" />
              <span>
                {tx(
                  "Распознавание для этого пациента вам недоступно, поэтому файл не загружается.",
                  "Die Erkennung ist für diesen Patienten für Sie nicht verfügbar, daher wird keine Datei hochgeladen.",
                )}
              </span>
            </StatusChip>
          ) : null}
        </section>

        <section className="overflow-hidden rounded-xl border border-border/70 bg-card">
          <header className="flex items-center justify-between gap-3 border-b border-border/60 px-4 py-3">
            <div className="flex min-w-0 items-center gap-3">
              <History className="size-4 shrink-0 text-muted-foreground" />
              <div className="min-w-0">
                <h4 className="text-sm font-semibold">
                  <SectionHeading icon={History}>{tx("История обработки", "Verarbeitungsverlauf")}</SectionHeading>
                </h4>
              </div>
            </div>
            <Button
              type="button"
              size="icon-sm"
              variant="ghost"
              disabled={historyLoading}
              onClick={onRefreshHistory}
              aria-label={tx("Обновить историю", "Verlauf aktualisieren")}
            >
              <RefreshCw className={cn("size-4", historyLoading && "animate-spin")} />
            </Button>
          </header>

          {historyError ? (
            <div className="m-3 rounded-lg border border-destructive/25 bg-destructive/5 px-3 py-2 text-xs text-destructive">
              {historyError}
            </div>
          ) : null}

          {historyLoading && imports.length === 0 ? (
            <div className="flex items-center justify-center gap-2 px-4 py-8 text-sm text-muted-foreground">
              <LoaderCircle className="size-4 animate-spin" />
              {tx("Загружаем историю…", "Verlauf wird geladen…")}
            </div>
          ) : imports.length === 0 ? (
            <div className="px-4 py-8 text-center">
              <FileText className="mx-auto size-8 text-muted-foreground/50" />
              <p className="mt-2 text-sm font-medium">
                {tx("Обработок пока нет", "Noch keine Verarbeitungen")}
              </p>
            </div>
          ) : (
            <div className="divide-y divide-border/60">
              {imports.map((item) => {
                const appliedCount = appliedObjectCount(item);
                return (
                  <div key={item.id} className="flex items-center transition-colors hover:bg-muted/25">
                    <button
                      type="button"
                      className="flex min-w-0 flex-1 items-center gap-3 px-4 py-3 text-left disabled:cursor-wait"
                      disabled={historyBusyId === item.id}
                      onClick={() => onOpenImportSnapshot(item)}
                    >
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-2">
                          <p className="max-w-full truncate text-sm font-medium">
                            {item.document_name ?? tx("Медицинский документ", "Medizinisches Dokument")}
                          </p>
                          <Badge variant="outline" className={importStatusTone[item.status]}>
                            {importStatusLabels[item.status][lang === "de" ? "de" : "ru"]}
                          </Badge>
                        </div>
                        <div className="mt-1 flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground">
                          <span className="inline-flex h-5 items-center gap-1 rounded-full border border-orange-200 bg-orange-50 px-2 text-[10px] font-medium tabular-nums text-orange-700">
                            <Clock3 className="size-3" />
                            {formatImportDate(item.created_at)}
                          </span>
                          <span>
                            {item.candidate_count} {tx("объектов найдено", "Objekte erkannt")}
                            {item.status === "applied"
                              ? ` · ${appliedCount} ${tx("добавлено", "übernommen")}`
                              : ""}
                          </span>
                        </div>
                      </div>
                      <ChevronRight className="size-4 shrink-0 text-muted-foreground" />
                    </button>
                    {["review_required", "failed", "applied"].includes(item.status) ? (
                      <Button
                        type="button"
                        size="icon-sm"
                        variant="ghost"
                        className="shrink-0 text-orange-700 hover:bg-orange-50 hover:text-orange-800"
                        disabled={deleteBusy || historyBusyId === item.id}
                        onClick={() => onRescanHistoryItem(item)}
                        aria-label={tx("Пересканировать документ", "Dokument neu scannen")}
                        title={
                          item.status === "applied"
                            ? tx(
                                "Пересканировать документ, сохранив предыдущий импорт",
                                "Dokument neu scannen und vorherigen Import behalten",
                              )
                            : tx("Пересканировать документ", "Dokument neu scannen")
                        }
                      >
                        <RotateCcw className={cn("size-4", historyBusyId === item.id && "animate-spin")} />
                      </Button>
                    ) : null}
                    {item.status === "applying" ? (
                      <Button
                        type="button"
                        size="icon-sm"
                        variant="ghost"
                        className="shrink-0 text-muted-foreground hover:bg-destructive/10 hover:text-destructive"
                        disabled={deleteBusy || historyBusyId === item.id}
                        onClick={() => onAbandonHistoryImport(item)}
                        aria-label={tx("Прервать применение", "Übernahme abbrechen")}
                        title={tx("Прервать зависшее применение с указанием причины", "Hängende Übernahme mit Begründung abbrechen")}
                      >
                        <XCircle className="size-4" />
                      </Button>
                    ) : null}
                    <Button
                      type="button"
                      size="icon-sm"
                      variant="ghost"
                      className="mr-3 shrink-0 text-muted-foreground hover:bg-destructive/10 hover:text-destructive"
                      disabled={deleteBusy || historyBusyId === item.id || item.status === "applying"}
                      onClick={() => {
                        if (item.status !== "applying") onRequestDelete(item);
                      }}
                      aria-label={tx("Удалить обработку", "Verarbeitung löschen")}
                      title={
                        item.status === "applying"
                          ? tx("Сначала завершите зафиксированный импорт", "Vorbereitete Übernahme zuerst abschließen")
                          : tx("Удалить обработку", "Verarbeitung löschen")
                      }
                    >
                      <Trash2 className="size-4" />
                    </Button>
                  </div>
                );
              })}
            </div>
          )}
        </section>
      </div>
    </div>
  );
}
