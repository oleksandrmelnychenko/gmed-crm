import { useRef, useState, type PointerEvent as ReactPointerEvent, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { ChevronLeft, ChevronRight, PictureInPicture2, X } from "lucide-react";
import { Button } from "@/components/ui/button";

/**
 * The document preview as a movable window over the whole screen (owner
 * 2026-11-30): staff read a client's photo while they type the diagnosis,
 * also in a dialog opened from the wizard. It lives on the page, above every
 * dialog, and is marked as an auxiliary overlay so a click in it never
 * dismisses the dialog underneath. The header moves it, the corner resizes it.
 */
export function FloatingDocumentViewer({
  title,
  page,
  busy,
  onPage,
  onDock,
  onClose,
  tx,
  children,
}: {
  title: string;
  page: { index: number; total: number } | null;
  busy: boolean;
  onPage: (delta: number) => void;
  onDock: () => void;
  onClose: () => void;
  tx: (ru: string, de: string) => string;
  children: ReactNode;
}) {
  const [position, setPosition] = useState({ x: 0, y: 72, placed: false });
  const panelRef = useRef<HTMLDivElement>(null);
  const dragRef = useRef<{ x: number; y: number; left: number; top: number } | null>(null);

  const startDrag = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0 || (event.target as HTMLElement).closest("button")) return;
    const panel = panelRef.current;
    if (!panel) return;
    const rect = panel.getBoundingClientRect();
    dragRef.current = { x: event.clientX, y: event.clientY, left: rect.left, top: rect.top };
    event.currentTarget.setPointerCapture(event.pointerId);
  };
  const moveDrag = (event: ReactPointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current;
    const panel = panelRef.current;
    if (!drag || !panel) return;
    const maxX = Math.max(0, window.innerWidth - 80);
    const maxY = Math.max(0, window.innerHeight - 40);
    setPosition({
      x: Math.min(maxX, Math.max(-panel.offsetWidth + 80, drag.left + event.clientX - drag.x)),
      y: Math.min(maxY, Math.max(0, drag.top + event.clientY - drag.y)),
      placed: true,
    });
  };
  const endDrag = () => { dragRef.current = null; };

  if (typeof document === "undefined") return null;
  return createPortal(
    <div
      ref={panelRef}
      data-overlay-interaction-root=""
      role="dialog"
      aria-modal="false"
      aria-label={title}
      data-testid="lead-document-floating-viewer"
      className="fixed z-[1000] flex h-[min(70vh,44rem)] min-h-64 w-[min(42rem,calc(100vw-1rem))] min-w-72 resize flex-col overflow-hidden rounded-xl border border-border bg-card shadow-2xl"
      style={position.placed ? { left: position.x, top: position.y } : { right: 16, top: position.y }}
    >
      <div
        className="flex shrink-0 cursor-move touch-none select-none items-center gap-2 border-b border-border bg-muted/40 px-3 py-2"
        onPointerDown={startDrag}
        onPointerMove={moveDrag}
        onPointerUp={endDrag}
        onPointerCancel={endDrag}
      >
        <p className="min-w-0 flex-1 truncate text-sm font-medium" title={title}>{title}</p>
        {page ? (
          <div className="flex items-center gap-1">
            <Button type="button" variant="ghost" size="icon-sm" title={tx("Предыдущий", "Vorheriges")} aria-label={tx("Предыдущий", "Vorheriges")} disabled={busy} onClick={() => onPage(-1)}>
              <ChevronLeft aria-hidden="true" className="size-3.5" />
            </Button>
            <span className="min-w-10 text-center text-xs tabular-nums text-muted-foreground">{page.index + 1} / {page.total}</span>
            <Button type="button" variant="ghost" size="icon-sm" title={tx("Следующий", "Nächstes")} aria-label={tx("Следующий", "Nächstes")} disabled={busy} onClick={() => onPage(1)}>
              <ChevronRight aria-hidden="true" className="size-3.5" />
            </Button>
          </div>
        ) : null}
        <Button type="button" variant="ghost" size="icon-sm" title={tx("Закрепить окно", "Fenster andocken")} aria-label={tx("Закрепить окно", "Fenster andocken")} onClick={onDock}>
          <PictureInPicture2 aria-hidden="true" className="size-3.5" />
        </Button>
        <Button type="button" variant="ghost" size="icon-sm" title={tx("Закрыть", "Schließen")} aria-label={tx("Закрыть", "Schließen")} onClick={onClose}>
          <X aria-hidden="true" className="size-3.5" />
        </Button>
      </div>
      <div className="flex min-h-0 flex-1 flex-col bg-muted/30">{children}</div>
    </div>,
    document.body,
  );
}
