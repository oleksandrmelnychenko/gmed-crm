import { useEffect, useMemo, useRef, useState } from "react";
import { FileText, FolderOpen, LoaderCircle, ScanLine, X } from "lucide-react";

import { Button, buttonVariants } from "@/components/ui/button";
import { FilePicker } from "@/components/ui/file-picker";
import { Input } from "@/components/ui/input";
import { Field } from "@/components/ui-shell";
import { formatAppDate } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import {
  ScanBridgeError,
  fetchScanBridgeStatus,
  scanBridgeErrorMessage,
  scanViaBridge,
} from "@/pages/documents/data/scan-bridge";
import {
  closeDetachedDocumentOf,
  openDetachedDocument,
  openDetachedFile,
} from "@/pages/documents/ui/floating-viewer/detached-document-store";

import { fetchBasketDocuments, type BasketDocument } from "../../data/order-basket-api";
import { runWithFinally } from "../../model/async-task";
import { NUMBER, OUTLAY_RECEIPT_ACCEPT, type Tx } from "./basket-shared";

export type AttachedDocument = { id: string; name: string };

function documentLabel(document: BasketDocument, tx: Tx) {
  return document.name || document.file_name || tx("Документ", "Dokument");
}

export function basketDocumentMatches(document: BasketDocument, query: string) {
  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  const text = [
    document.name,
    document.file_name,
    formatAppDate(document.document_date ?? document.created_at),
  ].filter(Boolean).join(" ").toLowerCase();
  return words.every((word) => text.includes(word));
}

async function scanReceipt(signal: AbortSignal) {
  const status = await fetchScanBridgeStatus();
  if (!status) throw new ScanBridgeError("unreachable", "");
  if (!status.scanner) throw new ScanBridgeError("no_scanner", "");
  if (status.busy) throw new ScanBridgeError("busy", "");
  signal.throwIfAborted();
  return scanViaBridge({}, signal);
}

function BasketDocumentPicker({
  orderId,
  ownDocumentId,
  tx,
  onChoose,
}: {
  orderId: string;
  ownDocumentId: string | null;
  tx: Tx;
  onChoose: (document: AttachedDocument) => void;
}) {
  const [documents, setDocuments] = useState<BasketDocument[] | null>(null);
  const [failed, setFailed] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const [query, setQuery] = useState("");

  useEffect(() => {
    const controller = new AbortController();
    fetchBasketDocuments(orderId, controller.signal).then(
      (payload) => {
        if (!controller.signal.aborted) setDocuments(payload.items);
      },
      () => {
        if (!controller.signal.aborted) setFailed(true);
      },
    );
    return () => controller.abort();
  }, [orderId, attempt]);

  const shown = useMemo(
    () => (documents ?? []).filter((document) => basketDocumentMatches(document, query)),
    [documents, query],
  );

  if (failed) {
    return (
      <div role="alert" className="flex flex-wrap items-center gap-2 text-xs text-destructive" data-testid="basket-documents-failed">
        {tx("Документы не загружены.", "Dokumente nicht geladen.")}
        <Button
          type="button"
          size="sm"
          variant="outline"
          onClick={() => {
            setFailed(false);
            setAttempt((value) => value + 1);
          }}
        >
          {tx("Повторить", "Erneut versuchen")}
        </Button>
      </div>
    );
  }
  if (!documents) {
    return (
      <p role="status" className="flex items-center gap-1.5 text-xs text-muted-foreground">
        <LoaderCircle aria-hidden className="size-3.5 animate-spin" />
        {tx("Загрузка документов…", "Dokumente werden geladen…")}
      </p>
    );
  }
  if (documents.length === 0) {
    return (
      <p role="status" className="text-xs text-muted-foreground" data-testid="basket-documents-empty">
        {tx("Подходящих документов нет.", "Keine passenden Dokumente vorhanden.")}
      </p>
    );
  }
  const searchLabel = tx("Поиск документа", "Dokument suchen");
  return (
    <div className="space-y-1.5 rounded-lg border border-border/70 p-2" data-testid="basket-documents">
      <Input
        value={query}
        aria-label={searchLabel}
        placeholder={searchLabel}
        onChange={(event) => setQuery(event.target.value)}
      />
      {shown.length === 0 ? (
        <p role="status" className="px-1 text-xs text-muted-foreground">
          {tx("Ничего не найдено.", "Nichts gefunden.")}
        </p>
      ) : (
        <ul className="max-h-52 divide-y divide-border/60 overflow-y-auto overscroll-contain">
          {shown.map((document) => {
            const name = documentLabel(document, tx);
            const taken = document.in_use && document.id !== ownDocumentId;
            return (
              <li key={document.id}>
                <button
                  type="button"
                  disabled={taken}
                  data-testid={`basket-document-${document.id}`}
                  className="flex w-full min-w-0 items-start gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-muted/60 disabled:cursor-not-allowed disabled:text-muted-foreground disabled:hover:bg-transparent"
                  onClick={() => onChoose({ id: document.id, name })}
                >
                  <FileText aria-hidden className="mt-0.5 size-4 shrink-0" />
                  <span className="min-w-0 flex-1">
                    <span className="block break-words font-medium">{name}</span>
                    {document.file_name && document.file_name !== name ? (
                      <span className="block break-all text-xs text-muted-foreground">{document.file_name}</span>
                    ) : null}
                    {taken ? (
                      <span className="block text-xs">
                        {document.in_use_invoice_number
                          ? `${tx("Уже в счёте поставщика №", "Bereits in Lieferantenrechnung Nr.")} ${document.in_use_invoice_number}`
                          : tx("Уже в счёте поставщика", "Bereits in einer Lieferantenrechnung")}
                      </span>
                    ) : null}
                  </span>
                  <span className={cn(NUMBER, "shrink-0 text-xs text-muted-foreground")}>
                    {formatAppDate(document.document_date ?? document.created_at)}
                  </span>
                </button>
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}

/** The paid invoice behind an outlay: uploaded, taken from the stored documents or scanned. */
export function OutlayReceiptField({
  id,
  orderId,
  lang,
  tx,
  disabled,
  file,
  document,
  existing,
  fileTooLarge,
  filePickerKey,
  onChooseFile,
  onChooseDocument,
  onRemove,
  onScanningChange,
}: {
  id: string;
  orderId: string;
  lang: Lang;
  tx: Tx;
  disabled: boolean;
  file: File | null;
  document: AttachedDocument | null;
  existing: AttachedDocument | null;
  fileTooLarge: boolean;
  filePickerKey: number;
  onChooseFile: (file: File | null) => void;
  onChooseDocument: (document: AttachedDocument) => void;
  onRemove: () => void;
  onScanningChange: (scanning: boolean) => void;
}) {
  const [picking, setPicking] = useState(false);
  const [scanning, setScanning] = useState(false);
  const [scanError, setScanError] = useState<string | null>(null);
  const scan = useRef<AbortController | null>(null);
  const openedWindow = useRef<string | null>(null);

  function closeOpenedWindow() {
    if (openedWindow.current) closeDetachedDocumentOf(openedWindow.current);
    openedWindow.current = null;
  }

  useEffect(
    () => () => {
      scan.current?.abort();
      if (openedWindow.current) closeDetachedDocumentOf(openedWindow.current);
    },
    [],
  );

  const stored = file ? null : document ?? existing;
  const attachedName = file?.name ?? stored?.name ?? null;

  function openAttached() {
    if (file) {
      openedWindow.current = openDetachedFile(file);
    } else if (stored) {
      openDetachedDocument({ documentId: stored.id, title: stored.name });
      openedWindow.current = stored.id;
    }
  }

  function chooseFile(chosen: File | null) {
    closeOpenedWindow();
    setPicking(false);
    setScanError(null);
    onChooseFile(chosen);
  }

  function finishScan(controller: AbortController) {
    if (scan.current !== controller) return;
    scan.current = null;
    setScanning(false);
    onScanningChange(false);
  }

  async function startScan() {
    if (scan.current) return;
    const controller = new AbortController();
    scan.current = controller;
    setPicking(false);
    setScanError(null);
    setScanning(true);
    onScanningChange(true);
    await runWithFinally(
      async () => {
        try {
          const scanned = await scanReceipt(controller.signal);
          if (!controller.signal.aborted) chooseFile(scanned);
        } catch (reason) {
          if (!controller.signal.aborted) setScanError(scanBridgeErrorMessage(reason, lang));
        }
      },
      () => finishScan(controller),
    );
  }

  function cancelScan() {
    const controller = scan.current;
    if (!controller) return;
    controller.abort();
    finishScan(controller);
  }

  const removeLabel = document ? tx("Убрать документ", "Dokument entfernen") : tx("Убрать файл", "Datei entfernen");
  const openLabel = tx("Открыть в плавающем окне", "In schwebendem Fenster öffnen");
  return (
    <Field htmlFor={id} label={tx("Счёт / чек (PDF, JPG, PNG)", "Rechnung / Beleg (PDF, JPG, PNG)")} className="sm:col-span-2">
      <div className="space-y-2">
        {attachedName ? (
          <div className="flex min-w-0 items-center gap-1.5" data-testid="basket-outlay-receipt">
            <button
              type="button"
              className="inline-flex min-w-0 items-center gap-1.5 text-left text-sm font-medium text-sky-700 hover:underline dark:text-sky-400"
              title={openLabel}
              aria-label={`${openLabel}: ${attachedName}`}
              data-testid="basket-outlay-receipt-open"
              onClick={openAttached}
            >
              <FileText aria-hidden className="size-4 shrink-0" />
              <span className="min-w-0 break-all">{attachedName}</span>
            </button>
            {file || document ? (
              <Button
                type="button"
                variant="ghost"
                size="icon-sm"
                className="shrink-0"
                disabled={disabled}
                aria-label={removeLabel}
                title={removeLabel}
                data-testid="basket-outlay-receipt-remove"
                onClick={() => {
                  closeOpenedWindow();
                  onRemove();
                }}
              >
                <X className="size-3.5" />
              </Button>
            ) : null}
          </div>
        ) : null}
        <div className="flex flex-wrap items-center gap-2">
          <FilePicker
            key={filePickerKey}
            id={id}
            accept={OUTLAY_RECEIPT_ACCEPT}
            selected={file}
            showSelection={false}
            disabled={disabled || scanning}
            buttonClassName={cn(buttonVariants({ variant: "default" }), "font-sans! sm:h-[30px] sm:text-[13px]!")}
            onChange={(event) => {
              const chosen = event.target.files?.[0];
              if (chosen) chooseFile(chosen);
            }}
          />
          <Button
            type="button"
            disabled={disabled || scanning}
            aria-expanded={picking}
            data-testid="basket-outlay-receipt-pick"
            onClick={() => setPicking((open) => !open)}
          >
            <FolderOpen aria-hidden />
            {tx("Выбрать из документов", "Aus Dokumenten wählen")}
          </Button>
          <Button
            type="button"
            disabled={disabled || scanning}
            data-testid="basket-outlay-receipt-scan"
            onClick={() => void startScan()}
          >
            <ScanLine aria-hidden />
            {tx("Сканировать", "Scannen")}
          </Button>
        </div>
        {scanning ? (
          <div role="status" className="flex items-center gap-2 text-xs text-muted-foreground" data-testid="basket-outlay-scanning">
            <LoaderCircle aria-hidden className="size-3.5 animate-spin" />
            {tx("Идёт сканирование…", "Wird gescannt…")}
            <Button type="button" size="sm" variant="outline" data-testid="basket-outlay-scan-cancel" onClick={cancelScan}>
              {tx("Отменить сканирование", "Scan abbrechen")}
            </Button>
          </div>
        ) : null}
        {scanError ? (
          <p role="alert" className="text-xs text-destructive" data-testid="basket-outlay-scan-error">{scanError}</p>
        ) : null}
        {picking && !disabled ? (
          <BasketDocumentPicker
            orderId={orderId}
            ownDocumentId={existing?.id ?? null}
            tx={tx}
            onChoose={(chosen) => {
              closeOpenedWindow();
              setPicking(false);
              setScanError(null);
              onChooseDocument(chosen);
            }}
          />
        ) : null}
        {fileTooLarge ? (
          <p role="alert" className="text-xs text-destructive" data-testid="basket-outlay-receipt-too-large">
            {tx("Файл больше 25 МБ.", "Die Datei ist größer als 25 MB.")}
          </p>
        ) : null}
      </div>
    </Field>
  );
}
