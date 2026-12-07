import { useEffect, useRef, useState } from "react";
import { LoaderCircle } from "lucide-react";
import type { PDFDocumentLoadingTask, RenderTask } from "pdfjs-dist";
import workerUrl from "pdfjs-dist/legacy/build/pdf.worker.min.mjs?url";
import { useLang } from "@/lib/i18n";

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
  const [state, setState] = useState<"loading" | "ready" | "failed">("loading");
  const [containerWidth, setContainerWidth] = useState<number>(0);

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    let timer: number | undefined;
    const measure = () => {
      const next = Math.max(1, Math.floor(host.clientWidth - 16));
      setContainerWidth((current) => (Math.abs(current - next) >= 16 || current === 0 ? next : current));
    };
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => {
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
    let cancelled = false;
    let loadingTask: PDFDocumentLoadingTask | null = null;
    const tasks = new Set<RenderTask>();
    const container = pagesRef.current;
    container?.replaceChildren();
    setState("loading");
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
      const width = containerWidth || Math.max(1, Math.floor((hostRef.current?.clientWidth ?? 600) - 16));
      for (let pageNumber = 1; pageNumber <= pdf.numPages; pageNumber += 1) {
        const page = await pdf.getPage(pageNumber);
        if (cancelled) return;
        const natural = page.getViewport({ scale: 1 });
        const viewport = page.getViewport({ scale: width / natural.width });
        // Cap DPR (<= 2) and pixel area to prevent iOS Safari canvas memory crashes.
        const ratio = Math.min(
          window.devicePixelRatio || 1,
          2,
          Math.sqrt(12_000_000 / Math.max(1, viewport.width * viewport.height)),
        );
        const canvas = document.createElement("canvas");
        canvas.width = Math.max(1, Math.floor(viewport.width * ratio));
        canvas.height = Math.max(1, Math.floor(viewport.height * ratio));
        canvas.style.width = `${viewport.width}px`;
        canvas.style.maxWidth = "100%";
        canvas.style.height = "auto";
        canvas.className = "block bg-white shadow-sm";
        canvas.setAttribute("role", "img");
        canvas.setAttribute("aria-label", `${pageLabel} ${pageNumber}`);
        canvas.dataset.pdfPage = String(pageNumber);
        container?.append(canvas);
        const task = page.render({ canvas, viewport, transform: [ratio, 0, 0, ratio, 0, 0] });
        tasks.add(task);
        await task.promise;
        tasks.delete(task);
        if (cancelled) return;
      }
      setState("ready");
    })().catch(() => {
      if (!cancelled) setState("failed");
    });
    return () => {
      cancelled = true;
      tasks.forEach((task) => task.cancel());
      if (loadingTask) void loadingTask.destroy();
    };
  }, [containerWidth, data, pageLabel]);

  useEffect(() => {
    if (!page || state !== "ready") return;
    const host = hostRef.current;
    const canvas = host?.querySelector<HTMLElement>(`[data-pdf-page="${page}"]`);
    if (!host || !canvas) return;
    host.scrollTop += canvas.getBoundingClientRect().top - host.getBoundingClientRect().top - 12;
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
