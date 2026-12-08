import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { LoaderCircle } from "lucide-react";
import type { PDFDocumentLoadingTask, PDFDocumentProxy, PDFPageProxy, RenderTask } from "pdfjs-dist";
import workerUrl from "pdfjs-dist/legacy/build/pdf.worker.min.mjs?url";
import { useLang } from "@/lib/i18n";

const MAX_MOBILE_RENDERED_CANVASES = 6;
const MAX_DESKTOP_RENDERED_CANVASES = 16;

function releaseCanvas(canvas: HTMLCanvasElement) {
  canvas.width = 0;
  canvas.height = 0;
}

function clearSlotCanvas(slot: HTMLElement) {
  slot.querySelectorAll("canvas").forEach((canvas) => {
    releaseCanvas(canvas);
    canvas.remove();
  });
}

function clearContainerCanvases(container: HTMLElement | null) {
  if (!container) return;
  container.querySelectorAll("canvas").forEach((canvas) => {
    releaseCanvas(canvas);
  });
  container.replaceChildren();
}

function resolveCanvasBudget() {
  if (typeof window === "undefined") return MAX_MOBILE_RENDERED_CANVASES;
  const coarseOrNarrow = Boolean(window.matchMedia?.("(pointer: coarse)").matches) || window.innerWidth < 1024;
  return coarseOrNarrow ? MAX_MOBILE_RENDERED_CANVASES : MAX_DESKTOP_RENDERED_CANVASES;
}

function isScrollableHost(element: HTMLElement | null) {
  if (!element || typeof window === "undefined") return false;
  const { overflowY } = window.getComputedStyle(element);
  return overflowY === "auto" || overflowY === "scroll";
}

interface PdfPreviewSessionOptions {
  data: ArrayBuffer;
  pageLabel: string;
  width: number;
  host: HTMLDivElement | null;
  container: HTMLDivElement;
  initialTargetPage: number | undefined;
  onEnqueueReady: (enqueue: ((pageNumber: number) => void) | null) => void;
  onStatus: (status: "ready" | "failed") => void;
}

function mountPdfPreviewSession({
  data,
  pageLabel,
  width,
  host,
  container,
  initialTargetPage,
  onEnqueueReady,
  onStatus,
}: PdfPreviewSessionOptions) {
  let cancelled = false;
  let loadingTask: PDFDocumentLoadingTask | null = null;
  let intersectionObserver: IntersectionObserver | null = null;
  const activeTasks = new Map<number, RenderTask>();
  const inFlightPages = new Set<number>();
  const slots = new Map<number, HTMLDivElement>();
  const activeVisible = new Set<number>();
  const renderedOrder: number[] = [];
  const pendingQueue: number[] = [];
  let draining = false;

  clearContainerCanvases(container);

  const touchRendered = (pageNumber: number) => {
    const index = renderedOrder.indexOf(pageNumber);
    if (index !== -1) renderedOrder.splice(index, 1);
    renderedOrder.push(pageNumber);
  };

  const evictOverflow = (maxCanvases: number) => {
    while (renderedOrder.length > maxCanvases) {
      const evictIndex = renderedOrder.findIndex((candidate) => !activeVisible.has(candidate));
      if (evictIndex === -1) break;
      const [evictedPage] = renderedOrder.splice(evictIndex, 1);
      const running = activeTasks.get(evictedPage);
      if (running) {
        running.cancel();
        activeTasks.delete(evictedPage);
      }
      const slot = slots.get(evictedPage);
      if (slot) clearSlotCanvas(slot);
    }
  };

  const renderPageIntoSlot = async (
    pdf: PDFDocumentProxy,
    pageNumber: number,
    maxCanvases: number,
    cachedFirstPage?: PDFPageProxy,
  ) => {
    if (cancelled || inFlightPages.has(pageNumber)) return;
    const slot = slots.get(pageNumber);
    if (!slot) return;
    const existingCanvas = slot.querySelector("canvas");
    if (existingCanvas && existingCanvas.width > 0 && existingCanvas.height > 0) {
      touchRendered(pageNumber);
      return;
    }

    inFlightPages.add(pageNumber);
    try {
      const pdfPage = pageNumber === 1 && cachedFirstPage ? cachedFirstPage : await pdf.getPage(pageNumber);
      if (cancelled) return;

      const natural = pdfPage.getViewport({ scale: 1 });
      const viewport = pdfPage.getViewport({ scale: width / natural.width });
      slot.style.width = `${viewport.width}px`;
      slot.style.minHeight = `${Math.round(viewport.height)}px`;
      slot.style.aspectRatio = `${natural.width} / ${natural.height}`;

      // Cap DPR (<= 2) and pixel area to prevent iOS Safari canvas memory crashes.
      const ratio = Math.min(
        window.devicePixelRatio || 1,
        2,
        Math.sqrt(12_000_000 / Math.max(1, viewport.width * viewport.height)),
      );
      const canvas = document.createElement("canvas");
      canvas.width = Math.max(1, Math.floor(viewport.width * ratio));
      canvas.height = Math.max(1, Math.floor(viewport.height * ratio));
      canvas.style.width = "100%";
      canvas.style.height = "auto";
      canvas.className = "block";
      canvas.dataset.pdfPage = String(pageNumber);
      canvas.setAttribute("aria-hidden", "true");

      const task = pdfPage.render({ canvas, viewport, transform: [ratio, 0, 0, ratio, 0, 0] });
      activeTasks.set(pageNumber, task);
      try {
        await task.promise;
      } catch (err) {
        releaseCanvas(canvas);
        const name = err && typeof err === "object" && "name" in err ? String(err.name) : "";
        if (name === "RenderingCancelledException" || cancelled) return;
        throw err;
      } finally {
        if (activeTasks.get(pageNumber) === task) {
          activeTasks.delete(pageNumber);
        }
      }

      if (cancelled) {
        releaseCanvas(canvas);
        return;
      }

      clearSlotCanvas(slot);
      slot.append(canvas);
      touchRendered(pageNumber);
      evictOverflow(maxCanvases);
    } finally {
      inFlightPages.delete(pageNumber);
    }
  };

  void (async () => {
    const pdfjs = await import("pdfjs-dist/legacy/build/pdf.mjs");
    pdfjs.GlobalWorkerOptions.workerSrc = workerUrl;
    const resourcePath = import.meta.env.DEV
      ? "/node_modules/pdfjs-dist/"
      : `${import.meta.env.BASE_URL}pdfjs/${pdfjs.version}/`;
    const resources = new URL(resourcePath, window.location.href).href;
    loadingTask = pdfjs.getDocument({
      // pdf.js takes the buffer over: give it a copy, the caller keeps its own.
      data: data.slice(0),
      cMapUrl: `${resources}cmaps/`,
      cMapPacked: true,
      standardFontDataUrl: `${resources}standard_fonts/`,
      wasmUrl: `${resources}wasm/`,
      iccUrl: `${resources}iccs/`,
    });
    const pdf = await loadingTask.promise;
    if (cancelled) return;

    const maxCanvases = resolveCanvasBudget();
    const firstPage = await pdf.getPage(1);
    if (cancelled) return;

    const firstNatural = firstPage.getViewport({ scale: 1 });
    const firstViewport = firstPage.getViewport({ scale: width / firstNatural.width });
    const defaultHeight = Math.max(1, Math.round(firstViewport.height));

    for (let pageNumber = 1; pageNumber <= pdf.numPages; pageNumber += 1) {
      const slot = document.createElement("div");
      slot.style.width = `${firstViewport.width}px`;
      slot.style.maxWidth = "100%";
      slot.style.minHeight = `${defaultHeight}px`;
      slot.style.aspectRatio = `${firstNatural.width} / ${firstNatural.height}`;
      slot.className = "relative block overflow-hidden bg-white shadow-sm";
      slot.setAttribute("role", "img");
      slot.setAttribute("aria-label", `${pageLabel} ${pageNumber}`);
      slot.dataset.pdfPageSlot = String(pageNumber);
      slots.set(pageNumber, slot);
      container.append(slot);
    }

    const drainQueue = async () => {
      if (draining || cancelled) return;
      draining = true;
      try {
        while (!cancelled && pendingQueue.length > 0) {
          const visibleIdx = pendingQueue.findIndex((p) => activeVisible.has(p));
          const nextPage = visibleIdx !== -1
            ? pendingQueue.splice(visibleIdx, 1)[0]
            : pendingQueue.shift()!;
          await renderPageIntoSlot(pdf, nextPage, maxCanvases, firstPage);
        }
      } catch {
        if (!cancelled) onStatus("failed");
      } finally {
        draining = false;
      }
    };

    const enqueuePage = (pageNumber: number) => {
      if (cancelled || pageNumber < 1 || pageNumber > pdf.numPages) return;
      if (inFlightPages.has(pageNumber)) return;
      const slot = slots.get(pageNumber);
      const existing = slot?.querySelector("canvas");
      if (existing && existing.width > 0 && existing.height > 0) {
        touchRendered(pageNumber);
        return;
      }
      if (!pendingQueue.includes(pageNumber)) {
        pendingQueue.push(pageNumber);
      }
      void drainQueue();
    };

    onEnqueueReady(enqueuePage);

    const initialPages = new Set<number>([1]);
    if (initialTargetPage && initialTargetPage >= 1 && initialTargetPage <= pdf.numPages) {
      initialPages.add(initialTargetPage);
    }
    if (typeof IntersectionObserver === "undefined") {
      const upper = Math.min(pdf.numPages, maxCanvases);
      for (let pageNumber = 1; pageNumber <= upper; pageNumber += 1) {
        initialPages.add(pageNumber);
      }
    }

    await Array.from(initialPages).reduce(
      (chain, pageNumber) =>
        chain.then(async () => {
          if (cancelled) return;
          activeVisible.add(pageNumber);
          await renderPageIntoSlot(pdf, pageNumber, maxCanvases, firstPage);
        }),
      Promise.resolve(),
    );
    if (cancelled) return;

    if (typeof IntersectionObserver !== "undefined") {
      intersectionObserver = new IntersectionObserver(
        (entries) => {
          if (cancelled) return;
          for (const entry of entries) {
            const target = entry.target as HTMLElement;
            const pageNumber = Number(target.dataset.pdfPageSlot);
            if (!Number.isInteger(pageNumber)) continue;
            if (entry.isIntersecting) {
              activeVisible.add(pageNumber);
              enqueuePage(pageNumber);
            } else {
              activeVisible.delete(pageNumber);
              const queueIdx = pendingQueue.indexOf(pageNumber);
              if (queueIdx !== -1) pendingQueue.splice(queueIdx, 1);
            }
          }
          evictOverflow(maxCanvases);
        },
        {
          root: isScrollableHost(host) ? host : null,
          rootMargin: "600px 0px",
        },
      );
      slots.forEach((slot) => intersectionObserver?.observe(slot));
    }

    onStatus("ready");
  })().catch(() => {
    if (!cancelled) onStatus("failed");
  });

  return () => {
    cancelled = true;
    onEnqueueReady(null);
    intersectionObserver?.disconnect();
    activeTasks.forEach((task) => task.cancel());
    activeTasks.clear();
    clearContainerCanvases(container);
    if (loadingTask) void loadingTask.destroy();
  };
}

/**
 * The pages of a PDF drawn by the app itself (pdf.js), one under another.
 *
 * An `<iframe>` with a PDF depends on the browser's built-in viewer: where it
 * is missing or switched off the frame stays an empty white box (owner
 * report 2026-11-10, template import preview). This never does.
 */
export function PdfPagesPreview({
  data,
  pageLabel,
  failedLabel,
  className,
  page,
}: {
  /** The bytes of the PDF. A new buffer redraws the pages. */
  data: ArrayBuffer;
  /** Accessible name of a page, e.g. "PDF, страница". */
  pageLabel: string;
  failedLabel: string;
  className?: string;
  /** Scrolls the (scrollable) host to this page, e.g. where a recognised line came from. */
  page?: number;
}) {
  const hostRef = useRef<HTMLDivElement>(null);
  const pagesRef = useRef<HTMLDivElement>(null);
  const requestedPageRef = useRef<number | undefined>(page);
  const enqueuePageRef = useRef<((pageNumber: number) => void) | null>(null);
  const [containerWidth, setContainerWidth] = useState<number>(0);
  const [renderResult, setRenderResult] = useState<{
    data: ArrayBuffer;
    width: number;
    pageLabel: string;
    status: "ready" | "failed";
  } | null>(null);

  const state: "loading" | "ready" | "failed" =
    containerWidth > 0 &&
    renderResult !== null &&
    renderResult.data === data &&
    renderResult.width === containerWidth &&
    renderResult.pageLabel === pageLabel
      ? renderResult.status
      : "loading";

  useEffect(() => {
    requestedPageRef.current = page;
  }, [page]);

  useLayoutEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    let timer: number | undefined;
    let measured = false;
    const measure = () => {
      const clientWidth = host.clientWidth;
      if (clientWidth <= 0) {
        if (typeof ResizeObserver === "undefined") {
          measured = true;
          setContainerWidth((current) => (current === 0 ? 584 : current));
        }
        return;
      }
      measured = true;
      const next = Math.max(1, Math.floor(clientWidth - 16));
      setContainerWidth((current) => (Math.abs(current - next) >= 16 || current === 0 ? next : current));
    };
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => {
      if (!measured && host.clientWidth > 0) {
        measure();
        return;
      }
      window.clearTimeout(timer);
      timer = window.setTimeout(measure, 120);
    });
    observer.observe(host);
    return () => {
      window.clearTimeout(timer);
      observer.disconnect();
    };
  }, []);

  useEffect(() => {
    const container = pagesRef.current;
    if (containerWidth === 0 || !container) return;
    return mountPdfPreviewSession({
      data,
      pageLabel,
      width: containerWidth,
      host: hostRef.current,
      container,
      initialTargetPage: requestedPageRef.current,
      onEnqueueReady: (enqueue) => {
        enqueuePageRef.current = enqueue;
      },
      onStatus: (status) => {
        setRenderResult({ data, width: containerWidth, pageLabel, status });
      },
    });
  }, [containerWidth, data, pageLabel]);

  useEffect(() => {
    if (!page || state !== "ready") return;
    enqueuePageRef.current?.(page);
    const host = hostRef.current;
    const target = host?.querySelector<HTMLElement>(`[data-pdf-page-slot="${page}"], [data-pdf-page="${page}"]`);
    if (!host || !target) return;
    host.scrollTop += target.getBoundingClientRect().top - host.getBoundingClientRect().top - 12;
  }, [page, state]);

  return (
    <div
      ref={hostRef}
      data-testid="pdf-pages-preview"
      data-state={state}
      className={className}
    >
      {state === "loading" ? (
        <p className="flex items-center justify-center gap-2 py-6 text-sm text-muted-foreground">
          <LoaderCircle className="size-4 animate-spin" />
        </p>
      ) : null}
      {state === "failed" ? (
        <p role="alert" className="px-3 py-6 text-center text-sm text-rose-700">
          {failedLabel}
        </p>
      ) : null}
      <div ref={pagesRef} className="flex flex-col items-center gap-3" />
    </div>
  );
}

const LABELS = {
  ru: { page: "PDF, страница", failed: "Не удалось показать PDF. Файл можно скачать." },
  de: {
    page: "PDF, Seite",
    failed: "Das PDF kann nicht angezeigt werden. Die Datei kann heruntergeladen werden.",
  },
} as const;

/** The RU/DE texts of a PDF preview. */
export function usePdfPreviewLabels() {
  const { lang } = useLang();
  return lang === "de" ? LABELS.de : LABELS.ru;
}

/**
 * A PDF preview with the app's RU/DE texts. Takes the bytes or the blob
 * itself: a blob URL cannot be read back under the CSP (`connect-src 'self'`).
 */
export function PdfPreview({
  source,
  className,
  page,
}: {
  source: Blob | ArrayBuffer;
  className?: string;
  page?: number;
}) {
  const labels = usePdfPreviewLabels();
  const [read, setRead] = useState<{ blob: Blob; data: ArrayBuffer | null } | null>(null);
  useEffect(() => {
    if (source instanceof ArrayBuffer) return;
    let cancelled = false;
    source.arrayBuffer().then(
      (data) => { if (!cancelled) setRead({ blob: source, data }); },
      () => { if (!cancelled) setRead({ blob: source, data: null }); },
    );
    return () => { cancelled = true; };
  }, [source]);
  const current = source instanceof ArrayBuffer || read?.blob !== source ? null : read;
  const data = source instanceof ArrayBuffer ? source : current?.data;
  if (!data) {
    const failed = current?.data === null;
    return (
      <div data-testid="pdf-pages-preview" data-state={failed ? "failed" : "loading"} className={className}>
        {failed ? (
          <p role="alert" className="px-3 py-6 text-center text-sm text-rose-700">{labels.failed}</p>
        ) : (
          <p className="flex items-center justify-center gap-2 py-6 text-sm text-muted-foreground">
            <LoaderCircle className="size-4 animate-spin" />
          </p>
        )}
      </div>
    );
  }
  return (
    <PdfPagesPreview
      data={data}
      pageLabel={labels.page}
      failedLabel={labels.failed}
      className={className}
      page={page}
    />
  );
}
