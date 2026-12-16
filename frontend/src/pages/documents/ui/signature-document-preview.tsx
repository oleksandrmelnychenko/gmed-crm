import { useEffect, useId, useRef, useState } from "react";
import { ChevronLeft, ChevronRight, FileText, LoaderCircle, Minus, Plus } from "lucide-react";
import type { PDFDocumentLoadingTask, PDFDocumentProxy, RenderTask } from "pdfjs-dist";
import workerUrl from "pdfjs-dist/legacy/build/pdf.worker.min.mjs?url";
import { StatusChip } from "@/components/ui/status-chip";
import { Button } from "@/components/ui/button";
import { apiFetchFile } from "@/lib/api";
import { useLang } from "@/lib/i18n";
import {
  signaturePreviewError,
  signaturePreviewErrorMessage,
  type SignaturePreviewError,
} from "./signature-preview-error";
import "./pdf-text-layer.css";

export type SignaturePreviewSource = { id: string; title: string; kind: "signing" | "review" };
type Props = {
  documentId: string;
  onReady: (id: string) => void;
  packageDocuments?: SignaturePreviewSource[];
  /** A file that is not stored yet; shown instead of downloading `documentId`. */
  file?: Blob | null;
  /** Lays the PDF text over the page so that it can be selected and copied. */
  selectableText?: boolean;
};
type LoadedPdf = { source: SignaturePreviewSource | null; id: string; pdf: PDFDocumentProxy };

const DEFAULT_ZOOM = 0.85;
const MIN_ZOOM = 0.5;
const MAX_ZOOM = 1.75;
const ZOOM_STEP = 0.15;

function loadPdfJs() {
  return import("pdfjs-dist/legacy/build/pdf.mjs");
}

function sourceKindLabel(kind: SignaturePreviewSource["kind"], lang: string) {
  if (kind === "signing") return lang === "de" ? "zur Unterschrift" : "на подпись";
  return lang === "de" ? "zur Kenntnisnahme" : "для ознакомления";
}

async function loadSignaturePdfs(params: {
  documentId: string;
  file: Blob | null;
  sources: SignaturePreviewSource[] | null;
  signal: AbortSignal;
  loadingTasks: PDFDocumentLoadingTask[];
  onPassword: () => void;
}): Promise<LoadedPdf[]> {
  const pdfjs = await loadPdfJs();
  pdfjs.GlobalWorkerOptions.workerSrc = workerUrl;
  const resourcePath = import.meta.env.DEV
    ? "/node_modules/pdfjs-dist/"
    : `${import.meta.env.BASE_URL}pdfjs/${pdfjs.version}/`;
  const resources = new URL(resourcePath, window.location.href).href;
  const targets =
    params.sources?.map((source) => ({ source, id: source.id })) ?? [
      { source: null, id: params.documentId },
    ];
  return Promise.all(
    targets.map(async (target) => {
      const blob = params.file ?? (await apiFetchFile(`/documents/${target.id}/download`, {
        cache: "no-store",
        signal: params.signal,
      })).blob;
      const data = await blob.arrayBuffer();
      if (params.signal.aborted) throw new DOMException("aborted", "AbortError");
      const loadingTask = pdfjs.getDocument({
        data,
        cMapUrl: `${resources}cmaps/`,
        cMapPacked: true,
        standardFontDataUrl: `${resources}standard_fonts/`,
        wasmUrl: `${resources}wasm/`,
        iccUrl: `${resources}iccs/`,
      });
      params.loadingTasks.push(loadingTask);
      loadingTask.onPassword = () => {
        if (!params.signal.aborted) params.onPassword();
        void loadingTask.destroy();
      };
      return { ...target, pdf: await loadingTask.promise };
    }),
  );
}

type PageEntry = {
  loaded: LoadedPdf;
  index: number;
  documentPage: number;
};

function extendSelectionToLineEdge(layer: HTMLDivElement, x: number, y: number) {
  let nearest: { text: Node; rect: DOMRect; distance: number } | null = null;
  for (const span of layer.querySelectorAll("span")) {
    const text = span.firstChild;
    if (text?.nodeType !== Node.TEXT_NODE) continue;
    const rect = span.getBoundingClientRect();
    const distance = Math.max(rect.top - y, y - rect.bottom, 0) * 1000 + Math.max(rect.left - x, x - rect.right, 0);
    if (!nearest || distance < nearest.distance) nearest = { text, rect, distance };
  }
  const selection = window.getSelection();
  if (!nearest || !selection || selection.rangeCount === 0) return;
  if (x >= nearest.rect.right) selection.extend(nearest.text, nearest.text.textContent?.length ?? 0);
  else if (x <= nearest.rect.left) selection.extend(nearest.text, 0);
}

/** A drag past the end of a line takes the whole line and nothing of the next ones. */
function keepSelectionOnLine(layer: HTMLDivElement) {
  const end = document.createElement("div");
  end.className = "pdf-text-layer-end";
  layer.append(end);
  layer.addEventListener("pointerdown", () => {
    layer.classList.add("selecting");
    let dragged = false;
    const follow = (event: PointerEvent) => {
      dragged ||= event.type === "pointermove";
      if (dragged && (event.target === end || event.target === layer)) {
        extendSelectionToLineEdge(layer, event.clientX, event.clientY);
      }
    };
    const stop = (event: PointerEvent) => {
      if (event.type === "pointerup") follow(event);
      layer.classList.remove("selecting");
      layer.removeEventListener("pointermove", follow);
      window.removeEventListener("pointerup", stop);
      window.removeEventListener("pointercancel", stop);
    };
    layer.addEventListener("pointermove", follow);
    window.addEventListener("pointerup", stop);
    window.addEventListener("pointercancel", stop);
  });
}

async function renderSingleSignaturePdfPage(params: {
  entry: PageEntry;
  pageIndex: number;
  totalPdfs: number;
  width: number;
  zoom: number;
  lang: string;
  textId: string;
  selectableText: boolean;
  container: HTMLDivElement | null;
  tasks: Set<RenderTask>;
  isCancelled: () => boolean;
  textByPage: string[];
}): Promise<void> {
  const {
    entry,
    pageIndex,
    totalPdfs,
    width,
    zoom,
    lang,
    textId,
    selectableText,
    container,
    tasks,
    isCancelled,
    textByPage,
  } = params;
  if (isCancelled()) return;
  const { loaded, index, documentPage } = entry;
  const currentPage = pageIndex + 1;
  if (loaded.source && documentPage === 1) {
    const header = document.createElement("div");
    header.className =
      "w-full rounded-md border border-border/70 bg-card px-3 py-2 text-xs font-medium text-foreground shadow-xs";
    header.dataset.pdfDocument = loaded.id;
    header.textContent = `${index + 1} / ${totalPdfs} · ${loaded.source.title} · ${sourceKindLabel(loaded.source.kind, lang)}`;
    container?.append(header);
  }
  const page = await loaded.pdf.getPage(documentPage);
  if (isCancelled()) return;
  const natural = page.getViewport({ scale: 1 });
  const viewport = page.getViewport({ scale: (width / natural.width) * zoom });
  const ratio = Math.min(
    window.devicePixelRatio || 1,
    2,
    Math.sqrt(16_000_000 / (viewport.width * viewport.height)),
  );
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.floor(viewport.width * ratio));
  canvas.height = Math.max(1, Math.floor(viewport.height * ratio));
  canvas.style.width = `${viewport.width}px`;
  canvas.style.height = `${viewport.height}px`;
  canvas.className = "block bg-white shadow-sm";
  canvas.setAttribute("role", "img");
  canvas.setAttribute(
    "aria-label",
    `${loaded.source ? `${loaded.source.title}. ` : ""}${lang === "de" ? `PDF, Seite ${currentPage}` : `PDF, страница ${currentPage}`}`,
  );
  canvas.setAttribute("aria-describedby", textId);
  canvas.dataset.documentId = loaded.id;

  const pageContainer = document.createElement("div");
  pageContainer.className = "flex w-full justify-center";
  pageContainer.dataset.pdfPage = String(currentPage);
  const sheet = document.createElement("div");
  sheet.className = "relative";
  sheet.append(canvas);
  pageContainer.append(sheet);
  container?.append(pageContainer);

  const task = page.render({
    canvas,
    viewport,
    transform: [ratio, 0, 0, ratio, 0, 0],
  });
  tasks.add(task);
  await task.promise;
  tasks.delete(task);
  if (isCancelled()) return;

  const text = await page.getTextContent().catch(() => null);
  if (text) {
    textByPage.push(
      text.items.map((item) => ("str" in item ? item.str : "")).join(" "),
    );
    if (selectableText) {
      const layer = document.createElement("div");
      layer.className = "pdf-text-layer";
      layer.setAttribute("aria-hidden", "true");
      layer.style.setProperty("--total-scale-factor", String(viewport.scale));
      layer.style.setProperty("--scale-round-x", "1px");
      layer.style.setProperty("--scale-round-y", "1px");
      const { TextLayer } = await loadPdfJs();
      if (isCancelled()) return;
      sheet.append(layer);
      await new TextLayer({ textContentSource: text, container: layer, viewport })
        .render()
        .then(() => keepSelectionOnLine(layer))
        .catch(() => layer.remove());
    }
  }
}

async function renderSignaturePdfPages(params: {
  pdfs: LoadedPdf[];
  width: number;
  zoom: number;
  lang: string;
  textId: string;
  selectableText: boolean;
  container: HTMLDivElement | null;
  tasks: Set<RenderTask>;
  isCancelled: () => boolean;
}): Promise<string> {
  const { pdfs, width, zoom, lang, textId, selectableText, container, tasks, isCancelled } = params;
  const pages: PageEntry[] = pdfs.flatMap((loaded, index) =>
    Array.from({ length: loaded.pdf.numPages }, (_, offset) => ({
      loaded,
      index,
      documentPage: offset + 1,
    })),
  );
  const textByPage: string[] = [];

  async function renderNext(pageIndex: number): Promise<void> {
    if (pageIndex >= pages.length || isCancelled()) return;
    await renderSingleSignaturePdfPage({
      entry: pages[pageIndex],
      pageIndex,
      totalPdfs: pdfs.length,
      width,
      zoom,
      lang,
      textId,
      selectableText,
      container,
      tasks,
      isCancelled,
      textByPage,
    });
    return renderNext(pageIndex + 1);
  }

  await renderNext(0);
  return textByPage.join(" ");
}

export function SignatureDocumentPreview(props: Props) {
  const [revision, setRevision] = useState(0);
  const sourceKey =
    props.packageDocuments?.map((source) => source.id).join(",") ?? props.documentId;
  return (
    <PdfPreview
      key={`${sourceKey}:${revision}`}
      {...props}
      onRetry={() => setRevision((value) => value + 1)}
    />
  );
}

function PdfPreview({
  documentId,
  packageDocuments,
  onReady,
  onRetry,
  file = null,
  selectableText = false,
}: Props & { onRetry: () => void }) {
  const { lang } = useLang();
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const [pdfs, setPdfs] = useState<LoadedPdf[] | null>(null);
  const [loadError, setLoadError] = useState<SignaturePreviewError | null>(null);
  const [renderResult, setRenderResult] = useState<{
    key: string;
    text: string;
    error: SignaturePreviewError | null;
  } | null>(null);
  const [pageNumber, setPageNumber] = useState(1);
  const [zoom, setZoom] = useState(selectableText ? 1 : DEFAULT_ZOOM);
  const [width, setWidth] = useState(0);
  const viewportRef = useRef<HTMLDivElement>(null);
  const pageRef = useRef<HTMLDivElement>(null);
  const currentPageRef = useRef(1);
  const onReadyRef = useRef(onReady);
  const textId = useId();
  const [sources] = useState<SignaturePreviewSource[] | null>(() =>
    packageDocuments && packageDocuments.length > 1 ? packageDocuments : null,
  );
  const pageCount = pdfs?.reduce((total, loaded) => total + loaded.pdf.numPages, 0) ?? 0;

  useEffect(() => {
    onReadyRef.current = onReady;
  }, [onReady]);

  useEffect(() => {
    let cancelled = false;
    const controller = new AbortController();
    const loadingTasks: PDFDocumentLoadingTask[] = [];
    void loadSignaturePdfs({
      documentId,
      file,
      sources,
      signal: controller.signal,
      loadingTasks,
      onPassword: () => {
        if (!cancelled) setLoadError("password");
      },
    })
      .then((loaded) => {
        if (!cancelled) setPdfs(loaded);
      })
      .catch((cause) => {
        if (!cancelled) {
          setLoadError((current) => current ?? signaturePreviewError(cause, "load"));
        }
      });
    return () => {
      cancelled = true;
      controller.abort();
      loadingTasks.forEach((task) => {
        void task.destroy();
      });
    };
  }, [documentId, file, sources]);

  useEffect(() => {
    const viewport = viewportRef.current;
    if (!viewport) return;
    const observer = new ResizeObserver(() =>
      setWidth(Math.max(1, Math.floor(viewport.clientWidth - 32))),
    );
    observer.observe(viewport);
    return () => observer.disconnect();
  }, []);

  const renderKey = pdfs && width > 0 ? `${width}:${zoom}:${lang}:${textId}` : "";

  useEffect(() => {
    if (!pdfs || width <= 0 || !renderKey) return;
    let cancelled = false;
    const tasks = new Set<RenderTask>();
    const container = pageRef.current;
    const pageToRestore = currentPageRef.current;
    container?.replaceChildren();

    void renderSignaturePdfPages({
      pdfs,
      width,
      zoom,
      lang,
      textId,
      selectableText,
      container,
      tasks,
      isCancelled: () => cancelled,
    })
      .then((joinedText) => {
        if (cancelled) return;
        setRenderResult({ key: renderKey, text: joinedText, error: null });
        pdfs.forEach((loaded) => onReadyRef.current(loaded.id));
        window.requestAnimationFrame(() => {
          const viewport = viewportRef.current;
          const restoredPage = container?.querySelector<HTMLElement>(
            `[data-pdf-page="${pageToRestore}"]`,
          );
          if (!viewport || !restoredPage || pageToRestore === 1) return;
          const top =
            viewport.scrollTop +
            restoredPage.getBoundingClientRect().top -
            viewport.getBoundingClientRect().top -
            12;
          viewport.scrollTo({ top });
        });
      })
      .catch((cause) => {
        if (!cancelled) {
          setRenderResult({
            key: renderKey,
            text: "",
            error: signaturePreviewError(cause, "render"),
          });
        }
      });

    return () => {
      cancelled = true;
      tasks.forEach((task) => task.cancel());
      container?.replaceChildren();
    };
  }, [pdfs, width, zoom, lang, textId, selectableText, renderKey]);

  const currentRender = renderResult?.key === renderKey ? renderResult : null;
  const error = loadError ?? currentRender?.error ?? null;
  const rendering = !error && (!pdfs || !renderKey || currentRender === null);
  const pageText = currentRender?.text ?? "";

  useEffect(() => {
    const viewport = viewportRef.current;
    const container = pageRef.current;
    if (!viewport || !container || rendering) return;

    const updateCurrentPage = () => {
      const pages = container.querySelectorAll<HTMLElement>("[data-pdf-page]");
      if (pages.length === 0) return;
      const marker =
        viewport.getBoundingClientRect().top +
        Math.min(120, viewport.clientHeight * 0.25);
      let nextPage = 1;
      for (const page of pages) {
        if (page.getBoundingClientRect().top <= marker) {
          nextPage = Number(page.dataset.pdfPage) || nextPage;
        } else {
          break;
        }
      }
      currentPageRef.current = nextPage;
      setPageNumber((current) => (current === nextPage ? current : nextPage));
    };

    updateCurrentPage();
    viewport.addEventListener("scroll", updateCurrentPage, { passive: true });
    return () => viewport.removeEventListener("scroll", updateCurrentPage);
  }, [rendering, zoom]);

  const goToPage = (nextPage: number) => {
    const viewport = viewportRef.current;
    const page = pageRef.current?.querySelector<HTMLElement>(
      `[data-pdf-page="${nextPage}"]`,
    );
    if (!viewport || !page) return;
    const top =
      viewport.scrollTop +
      page.getBoundingClientRect().top -
      viewport.getBoundingClientRect().top -
      12;
    viewport.scrollTo({ top, behavior: "smooth" });
  };

  const goToDocument = (id: string) => {
    const viewport = viewportRef.current;
    const header = pageRef.current?.querySelector<HTMLElement>(
      `[data-pdf-document="${id}"]`,
    );
    if (!viewport || !header) return;
    const top =
      viewport.scrollTop +
      header.getBoundingClientRect().top -
      viewport.getBoundingClientRect().top -
      12;
    viewport.scrollTo({ top, behavior: "smooth" });
  };

  return (
    <div
      aria-label={tx("PDF для подписи", "PDF zur Unterschrift")}
      className="m-3 flex min-h-0 flex-1 flex-col overflow-hidden rounded-lg border border-border/70 bg-muted/30 shadow-sm"
    >
      {sources ? (
        <nav
          aria-label={tx("Документы пакета", "Dokumente des Pakets")}
          className="grid max-h-48 shrink-0 gap-1.5 overflow-y-auto border-b border-border/70 bg-card p-2"
        >
          {sources.map((source, index) => (
            <Button
              key={source.id}
              type="button"
              variant="outline"
              size="sm"
              className="h-auto min-h-8 w-full justify-start gap-2 bg-card px-2.5 py-1.5 text-left text-xs hover:bg-muted/60"
              title={source.title}
              disabled={rendering || Boolean(error)}
              onClick={() => goToDocument(source.id)}
            >
              <span className="shrink-0 font-mono text-muted-foreground">
                {index + 1}.
              </span>
              <FileText aria-hidden="true" className="size-3.5 shrink-0" />
              <span className="min-w-0 flex-1 truncate">{source.title}</span>
              <StatusChip
                tone={source.kind === "signing" ? "warning" : "info"}
                className="shrink-0 text-[11px]"
              >
                {sourceKindLabel(source.kind, lang)}
              </StatusChip>
            </Button>
          ))}
        </nav>
      ) : null}
      <div className="flex shrink-0 flex-wrap items-center justify-between gap-1 border-b border-border/70 bg-card px-2 py-1.5">
        <div className="flex items-center gap-1">
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            className="min-h-10 min-w-10 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:min-h-0 lg:pointer-fine:min-w-0"
            aria-label={tx("Предыдущая страница", "Vorherige Seite")}
            disabled={!pdfs || pageNumber === 1 || Boolean(error)}
            onClick={() => goToPage(pageNumber - 1)}
          >
            <ChevronLeft className="size-4" />
          </Button>
          <span aria-live="polite" className="min-w-12 text-center text-xs tabular-nums">
            {pdfs ? `${pageNumber} / ${pageCount}` : "—"}
          </span>
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            className="min-h-10 min-w-10 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:min-h-0 lg:pointer-fine:min-w-0"
            aria-label={tx("Следующая страница", "Nächste Seite")}
            disabled={!pdfs || pageNumber === pageCount || Boolean(error)}
            onClick={() => goToPage(pageNumber + 1)}
          >
            <ChevronRight className="size-4" />
          </Button>
        </div>
        <div className="flex items-center gap-1">
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            className="min-h-10 min-w-10 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:min-h-0 lg:pointer-fine:min-w-0"
            aria-label={tx("Уменьшить", "Verkleinern")}
            disabled={!pdfs || zoom <= MIN_ZOOM || Boolean(error)}
            onClick={() =>
              setZoom((value) =>
                Math.max(MIN_ZOOM, Number((value - ZOOM_STEP).toFixed(2))),
              )
            }
          >
            <Minus className="size-4" />
          </Button>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="min-h-10 pointer-coarse:min-h-11 lg:pointer-fine:min-h-0"
            title={tx("Подогнать по ширине", "An Breite anpassen")}
            disabled={!pdfs || Boolean(error)}
            onClick={() => setZoom(1)}
          >
            {zoom === 1 ? tx("По ширине", "Seitenbreite") : `${Math.round(zoom * 100)}%`}
          </Button>
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            className="min-h-10 min-w-10 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:min-h-0 lg:pointer-fine:min-w-0"
            aria-label={tx("Увеличить", "Vergrößern")}
            disabled={!pdfs || zoom >= MAX_ZOOM || Boolean(error)}
            onClick={() =>
              setZoom((value) =>
                Math.min(MAX_ZOOM, Number((value + ZOOM_STEP).toFixed(2))),
              )
            }
          >
            <Plus className="size-4" />
          </Button>
        </div>
      </div>
      <div
        ref={viewportRef}
        className="relative h-[min(22rem,calc(var(--vvh,100dvh)*0.45))] min-h-[12rem] overflow-auto overscroll-contain [-webkit-overflow-scrolling:touch] lg:h-auto lg:min-h-0 lg:flex-1"
      >
        <div ref={pageRef} className="flex w-max min-w-full flex-col items-center gap-4 p-4" />
        <p id={textId} className="sr-only">
          {pageText}
        </p>
        {rendering || error ? (
          <div className="absolute inset-0 flex flex-col items-center justify-center gap-3 bg-muted/30 p-5 text-center text-xs leading-5 text-muted-foreground">
            {error ? (
              <>
                <FileText className="size-7" />
                <p role="alert">{signaturePreviewErrorMessage(error, lang)}</p>
                <Button type="button" size="sm" variant="outline" onClick={onRetry}>
                  {tx("Повторить загрузку", "Erneut laden")}
                </Button>
              </>
            ) : (
              <>
                <LoaderCircle aria-hidden="true" className="size-5 animate-spin" />
                <p role="status">{tx("Загрузка PDF…", "PDF wird geladen…")}</p>
              </>
            )}
          </div>
        ) : null}
      </div>
    </div>
  );
}
