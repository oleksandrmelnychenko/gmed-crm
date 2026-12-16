import { useEffect, useLayoutEffect, useRef, useState, type PointerEvent as ReactPointerEvent, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { ChevronLeft, ChevronRight, X } from "lucide-react";
import { Button } from "@/components/ui/button";

export const COMPACT_VIEWPORT_MAX_WIDTH = 767;
export const COMPACT_VIEWPORT_MAX_HEIGHT = 520;
export const FLOATING_VIEWPORT_MARGIN = 8;
export const DEFAULT_FLOATING_TOP = 72;
export const MIN_FLOATING_HEADER_HEIGHT = 48;
const DEFAULT_FLOATING_WIDTH = 672;
const MIN_WIDTH_BESIDE_FORM = 320;

const HEADER_ICON_BUTTON_CLASS =
  "min-h-10 min-w-10 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:min-h-0 lg:pointer-fine:min-w-0";

const DOCKED_PANEL_CLASS =
  "fixed z-[1000] m-0 p-0 h-auto w-auto max-w-none flex outline-none top-[max(0.5rem,var(--safe-area-top))] bottom-[max(0.5rem,var(--safe-area-bottom))] left-[max(0.5rem,var(--safe-area-left))] right-[max(0.5rem,var(--safe-area-right))] max-h-[calc(var(--vvh,100dvh)-max(0.5rem,var(--safe-area-top))-max(0.5rem,var(--safe-area-bottom)))] flex-col overflow-hidden rounded-xl border border-border bg-card text-foreground shadow-2xl";

const FLOATING_PANEL_CLASS =
  "fixed inset-auto z-[1000] m-0 p-0 flex outline-none h-[min(calc(var(--vvh,100dvh)*0.7),44rem)] max-h-[calc(var(--vvh,100dvh)-1rem-var(--safe-area-top)-var(--safe-area-bottom))] min-h-[min(16rem,calc(var(--vvh,100dvh)-1rem))] w-[min(42rem,calc(100vw-2rem-var(--safe-area-left)-var(--safe-area-right)))] max-w-[calc(100vw-1rem-var(--safe-area-left)-var(--safe-area-right))] min-w-72 pointer-fine:resize flex-col overflow-hidden rounded-xl border border-border bg-card text-foreground shadow-2xl";

function safeSetPointerCapture(target: HTMLElement, pointerId: number) {
  try {
    target.setPointerCapture(pointerId);
  } catch {
    void 0;
  }
}

function safeReleasePointerCapture(target: HTMLElement, pointerId: number) {
  try {
    if (target.hasPointerCapture?.(pointerId)) {
      target.releasePointerCapture(pointerId);
    }
  } catch {
    void 0;
  }
}

export function isCompactFloatingViewport(viewport: { width: number; height: number }): boolean {
  return viewport.width <= COMPACT_VIEWPORT_MAX_WIDTH || viewport.height <= COMPACT_VIEWPORT_MAX_HEIGHT;
}

export function clampFloatingTop(
  top: number,
  viewportHeight: number,
  headerHeight: number,
  margin = FLOATING_VIEWPORT_MARGIN,
): number {
  const safeHeader = Math.max(MIN_FLOATING_HEADER_HEIGHT, headerHeight);
  const maxY = Math.max(margin, viewportHeight - safeHeader - margin);
  return Math.min(maxY, Math.max(margin, top));
}

export function clampFloatingPosition(
  position: { x: number; y: number },
  panel: { width: number; headerHeight: number },
  viewport: { width: number; height: number },
  margin = FLOATING_VIEWPORT_MARGIN,
): { x: number; y: number } {
  const maxX = viewport.width - panel.width - margin;
  const minX = Math.min(margin, maxX);
  const x = Math.min(maxX, Math.max(minX, position.x));
  const y = clampFloatingTop(position.y, viewport.height, panel.headerHeight, margin);
  return { x, y };
}

/** Width that fits between an open form and the right edge, so the window never hides the form. */
export function widthBesideForm(formRight: number | null, viewportWidth: number): number | null {
  if (formRight === null) return null;
  const free = Math.floor(viewportWidth - formRight - 24);
  return free >= MIN_WIDTH_BESIDE_FORM && free < DEFAULT_FLOATING_WIDTH ? free : null;
}

function openFormRight(): number | null {
  const forms = document.querySelectorAll("[data-slot='dialog-content']:not([data-closed])");
  return forms[forms.length - 1]?.getBoundingClientRect().right ?? null;
}

function readViewportSize(): { width: number; height: number } {
  if (typeof window === "undefined") {
    return { width: 1280, height: 800 };
  }
  const vv = window.visualViewport;
  if (vv && (vv.scale ?? 1) < 1.05 && vv.width > 0 && vv.height > 0) {
    return { width: Math.round(vv.width), height: Math.round(vv.height) };
  }
  return { width: window.innerWidth, height: window.innerHeight };
}

export type FloatingDocumentViewerProps = {
  title: string;
  page: { index: number; total: number } | null;
  busy: boolean;
  onPage: (delta: number) => void;
  onClose: () => void;
  tx: (ru: string, de: string) => string;
  children: ReactNode;
};

export function FloatingDocumentViewerPanel({
  title,
  page,
  busy,
  onPage,
  onClose,
  tx,
  children,
  initialCompact,
}: FloatingDocumentViewerProps & { initialCompact?: boolean }) {
  const [compact, setCompact] = useState(() =>
    initialCompact ?? isCompactFloatingViewport(readViewportSize()),
  );
  const [position, setPosition] = useState({ x: 0, y: DEFAULT_FLOATING_TOP, placed: false });
  const panelRef = useRef<HTMLDialogElement>(null);
  const headerRef = useRef<HTMLDivElement>(null);
  const dragRef = useRef<{
    pointerId: number;
    x: number;
    y: number;
    left: number;
    top: number;
  } | null>(null);

  useLayoutEffect(() => {
    const viewport = readViewportSize();
    if (isCompactFloatingViewport(viewport)) return;
    const width = widthBesideForm(openFormRight(), viewport.width);
    if (width !== null && panelRef.current) panelRef.current.style.width = `${width}px`;
  }, []);

  useEffect(() => {
    if (typeof window === "undefined") return;
    let orientationRaf = 0;

    const syncViewport = () => {
      const viewport = readViewportSize();
      const nextCompact = isCompactFloatingViewport(viewport);
      setCompact(nextCompact);

      const panel = panelRef.current;
      if (!panel) return;

      if (nextCompact) {
        panel.style.width = "";
        panel.style.height = "";
        dragRef.current = null;
        return;
      }

      const maxPanelWidth = Math.max(288, viewport.width - FLOATING_VIEWPORT_MARGIN * 2);
      const maxPanelHeight = Math.max(200, viewport.height - FLOATING_VIEWPORT_MARGIN * 2);
      if (panel.style.width && panel.offsetWidth > maxPanelWidth) {
        panel.style.width = `${maxPanelWidth}px`;
      }
      if (panel.style.height && panel.offsetHeight > maxPanelHeight) {
        panel.style.height = `${maxPanelHeight}px`;
      }

      const panelWidth = Math.min(panel.offsetWidth || 672, maxPanelWidth);
      const headerHeight = headerRef.current?.offsetHeight || MIN_FLOATING_HEADER_HEIGHT;

      setPosition((prev) => {
        if (!prev.placed) {
          const clampedTop = clampFloatingTop(prev.y, viewport.height, headerHeight);
          return clampedTop === prev.y ? prev : { ...prev, y: clampedTop };
        }
        const clamped = clampFloatingPosition(
          { x: prev.x, y: prev.y },
          { width: panelWidth, headerHeight },
          viewport,
        );
        if (clamped.x === prev.x && clamped.y === prev.y) return prev;
        return { ...prev, x: clamped.x, y: clamped.y };
      });
    };

    const onOrientationChange = () => {
      syncViewport();
      window.cancelAnimationFrame(orientationRaf);
      orientationRaf = window.requestAnimationFrame(syncViewport);
    };

    syncViewport();
    window.addEventListener("resize", syncViewport);
    window.addEventListener("orientationchange", onOrientationChange);
    const vv = window.visualViewport;
    vv?.addEventListener("resize", syncViewport);
    return () => {
      window.cancelAnimationFrame(orientationRaf);
      window.removeEventListener("resize", syncViewport);
      window.removeEventListener("orientationchange", onOrientationChange);
      vv?.removeEventListener("resize", syncViewport);
    };
  }, []);

  useEffect(() => {
    if (typeof window === "undefined" || compact) return;
    const panel = panelRef.current;
    if (!panel) return;
    const viewport = readViewportSize();
    const maxPanelWidth = Math.max(288, viewport.width - FLOATING_VIEWPORT_MARGIN * 2);
    const panelWidth = Math.min(panel.offsetWidth || 672, maxPanelWidth);
    const headerHeight = headerRef.current?.offsetHeight || MIN_FLOATING_HEADER_HEIGHT;
    setPosition((prev) => {
      if (!prev.placed) {
        const clampedTop = clampFloatingTop(prev.y, viewport.height, headerHeight);
        return clampedTop === prev.y ? prev : { ...prev, y: clampedTop };
      }
      const clamped = clampFloatingPosition(
        { x: prev.x, y: prev.y },
        { width: panelWidth, headerHeight },
        viewport,
      );
      if (clamped.x === prev.x && clamped.y === prev.y) return prev;
      return { ...prev, x: clamped.x, y: clamped.y };
    });
  }, [compact]);

  const startDrag = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (compact || !event.isPrimary || event.button !== 0 || (event.target as HTMLElement).closest("button")) {
      return;
    }
    const panel = panelRef.current;
    if (!panel) return;
    const rect = panel.getBoundingClientRect();
    dragRef.current = {
      pointerId: event.pointerId,
      x: event.clientX,
      y: event.clientY,
      left: rect.left,
      top: rect.top,
    };
    safeSetPointerCapture(event.currentTarget, event.pointerId);
  };

  const moveDrag = (event: ReactPointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current;
    const panel = panelRef.current;
    if (compact || !drag || drag.pointerId !== event.pointerId || !panel) return;
    const viewport = readViewportSize();
    const headerHeight = headerRef.current?.offsetHeight || MIN_FLOATING_HEADER_HEIGHT;
    const clamped = clampFloatingPosition(
      {
        x: drag.left + event.clientX - drag.x,
        y: drag.top + event.clientY - drag.y,
      },
      { width: panel.offsetWidth, headerHeight },
      viewport,
    );
    setPosition({ x: clamped.x, y: clamped.y, placed: true });
  };

  const endDrag = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (dragRef.current?.pointerId === event.pointerId) {
      safeReleasePointerCapture(event.currentTarget, event.pointerId);
      dragRef.current = null;
    }
  };

  const floatingStyle = compact
    ? undefined
    : position.placed
      ? {
          left: position.x >= 0 ? `max(${position.x}px, var(--safe-area-left, 0px))` : position.x,
          top: `max(${position.y}px, var(--safe-area-top, 0px))`,
        }
      : {
          right: "max(1rem, var(--safe-area-right, 0px))",
          top: `max(${position.y}px, var(--safe-area-top, 0px))`,
        };

  return (
    <dialog
      open
      ref={panelRef}
      data-overlay-interaction-root=""
      data-overlay-floating-window=""
      data-floating-mode={compact ? "docked" : "floating"}
      tabIndex={-1}
      aria-modal="false"
      onKeyDown={(event) => {
        // Escape here closes this window, never the form it was opened from.
        if (event.key !== "Escape" || event.defaultPrevented) return;
        event.preventDefault();
        onClose();
      }}
      aria-label={title}
      data-testid="lead-document-floating-viewer"
      className={compact ? DOCKED_PANEL_CLASS : FLOATING_PANEL_CLASS}
      style={floatingStyle}
    >
      <div
        ref={headerRef}
        className={`flex shrink-0 touch-none select-none items-center gap-1.5 border-b border-border bg-muted/40 px-2.5 py-1.5 lg:pointer-fine:gap-2 lg:pointer-fine:px-3 lg:pointer-fine:py-2 ${compact ? "cursor-default" : "cursor-move"}`}
        onPointerDown={startDrag}
        onPointerMove={moveDrag}
        onPointerUp={endDrag}
        onPointerCancel={endDrag}
      >
        <p className="min-w-0 flex-1 truncate text-sm font-medium" title={title}>{title}</p>
        {page ? (
          <div className="flex shrink-0 items-center gap-0.5 lg:pointer-fine:gap-1">
            <Button
              type="button"
              variant="ghost"
              size="icon-sm"
              className={HEADER_ICON_BUTTON_CLASS}
              title={tx("Предыдущий", "Vorheriges")}
              aria-label={tx("Предыдущий", "Vorheriges")}
              disabled={busy}
              onClick={() => onPage(-1)}
            >
              <ChevronLeft aria-hidden="true" className="size-4 lg:pointer-fine:size-3.5" />
            </Button>
            <span className="min-w-10 text-center text-xs tabular-nums text-muted-foreground">
              {page.index + 1} / {page.total}
            </span>
            <Button
              type="button"
              variant="ghost"
              size="icon-sm"
              className={HEADER_ICON_BUTTON_CLASS}
              title={tx("Следующий", "Nächstes")}
              aria-label={tx("Следующий", "Nächstes")}
              disabled={busy}
              onClick={() => onPage(1)}
            >
              <ChevronRight aria-hidden="true" className="size-4 lg:pointer-fine:size-3.5" />
            </Button>
          </div>
        ) : null}
        <Button
          type="button"
          variant="ghost"
          size="icon-sm"
          className={HEADER_ICON_BUTTON_CLASS}
          title={tx("Закрыть", "Schließen")}
          aria-label={tx("Закрыть", "Schließen")}
          onClick={onClose}
        >
          <X aria-hidden="true" className="size-4 lg:pointer-fine:size-3.5" />
        </Button>
      </div>
      <div className="flex min-h-0 flex-1 flex-col overflow-y-auto overscroll-contain [-webkit-overflow-scrolling:touch] bg-muted/30">
        {children}
      </div>
    </dialog>
  );
}

export function FloatingDocumentViewer(props: FloatingDocumentViewerProps) {
  if (typeof document === "undefined") return null;
  return createPortal(<FloatingDocumentViewerPanel {...props} />, document.body);
}
