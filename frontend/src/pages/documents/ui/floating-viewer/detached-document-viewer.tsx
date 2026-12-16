import { useEffect, useRef, useState } from "react";
import { LoaderCircle } from "lucide-react";
import { useLang } from "@/lib/i18n";
import {
  createDocumentPreviewObjectUrl,
  createPreviewObjectUrlFromFile,
  documentPreviewSandbox,
  revokeDocumentPreviewObjectUrl,
} from "@/pages/documents/data/document-api";
import { SignatureDocumentPreview } from "@/pages/documents/ui/signature-document-preview";
import { FloatingDocumentViewer } from "./floating-document-viewer";
import { ZoomableImage } from "./zoomable-image";
import {
  closeDetachedDocument,
  openDetachedDocument,
  type DetachedDocument,
} from "./detached-document-store";

type LoadedPreview = { id: string; url: string; contentType: string };

const ignorePreviewReady = () => undefined;

function previewKind(contentType: string): "image" | "pdf" | "other" {
  const mime = contentType.split(";", 1)[0]?.trim().toLowerCase() ?? "";
  if (mime.startsWith("image/")) return "image";
  if (mime === "application/pdf") return "pdf";
  return "other";
}

function arrowKeyIsFree(event: KeyboardEvent) {
  if (event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return false;
  const active = typeof document === "undefined" ? null : document.activeElement;
  if (active instanceof Element && active.closest("[data-overlay-floating-window]")) {
    const target = event.target as HTMLElement | null;
    return !(target && (target.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName)));
  }
  return !active || active === document.body;
}

export function DetachedDocumentViewer({
  current,
}: {
  current: DetachedDocument;
}) {
  const { lang } = useLang();
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const documentId = current.documentId;
  const file = current.file ?? null;
  const [preview, setPreview] = useState<LoadedPreview | null>(null);
  const [failedId, setFailedId] = useState<string | null>(null);
  const urlRef = useRef<string | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    const { signal } = controller;
    const loading = file
      ? createPreviewObjectUrlFromFile({ blob: file, contentType: file.type, filename: file.name })
      : createDocumentPreviewObjectUrl(documentId, signal);
    loading.then(
      (next) => {
        if (signal.aborted) {
          revokeDocumentPreviewObjectUrl(next.url);
          return;
        }
        if (urlRef.current) revokeDocumentPreviewObjectUrl(urlRef.current);
        urlRef.current = next.url;
        setFailedId(null);
        setPreview({ id: documentId, url: next.url, contentType: next.contentType });
      },
      () => {
        if (!signal.aborted) setFailedId(documentId);
      },
    );
    return () => {
      controller.abort();
    };
  }, [documentId, file]);

  useEffect(
    () => () => {
      if (urlRef.current) revokeDocumentPreviewObjectUrl(urlRef.current);
      urlRef.current = null;
    },
    [],
  );

  const list = current.list ?? null;
  const pageIndex = list ? list.findIndex((item) => item.id === current.documentId) : -1;
  const page = list && pageIndex >= 0 ? { index: pageIndex, total: list.length } : null;
  const goTo = (delta: number) => {
    if (!list || pageIndex < 0) return;
    const next = list[(pageIndex + delta + list.length) % list.length];
    openDetachedDocument({ documentId: next.id, title: next.title, list });
  };
  const goToRef = useRef(goTo);
  useEffect(() => {
    goToRef.current = goTo;
  });
  const pageable = Boolean(page);
  useEffect(() => {
    if (!pageable) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
      if (!arrowKeyIsFree(event)) return;
      event.preventDefault();
      goToRef.current(event.key === "ArrowLeft" ? -1 : 1);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [pageable]);

  const loaded = preview?.id === current.documentId ? preview : null;
  const kind = loaded ? previewKind(loaded.contentType) : null;
  return (
    <FloatingDocumentViewer
      title={current.title}
      page={page}
      busy={false}
      onPage={goTo}
      onClose={closeDetachedDocument}
      tx={tx}
    >
      {failedId === current.documentId ? (
        <p role="alert" className="m-3 text-sm text-destructive">
          {tx("Не удалось открыть документ", "Dokument konnte nicht geöffnet werden")}
        </p>
      ) : !loaded ? (
        <div className="flex flex-1 items-center justify-center text-muted-foreground">
          <LoaderCircle aria-hidden="true" className="size-5 animate-spin" />
        </div>
      ) : kind === "image" ? (
        <ZoomableImage key={loaded.url} src={loaded.url} alt={current.title} tx={tx} />
      ) : kind === "pdf" ? (
        <SignatureDocumentPreview
          key={loaded.id}
          documentId={loaded.id}
          file={file}
          selectableText
          onReady={ignorePreviewReady}
        />
      ) : (
        <iframe
          title={current.title}
          src={loaded.url}
          sandbox={documentPreviewSandbox(loaded.contentType)}
          className="m-3 min-h-0 flex-1 border border-border bg-white"
        />
      )}
    </FloatingDocumentViewer>
  );
}

export default DetachedDocumentViewer;
