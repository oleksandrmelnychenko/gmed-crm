import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { Maximize2, Minus, Plus } from "lucide-react";
import { Button } from "@/components/ui/button";

const MIN_SCALE = 1;
const MAX_SCALE = 8;
const STEP = 1.25;

const clampScale = (value: number) => Math.min(MAX_SCALE, Math.max(MIN_SCALE, value));

/**
 * An image of a lead document with zoom (owner 2026-11-30: phone photos of
 * documents must be readable): the wheel and the buttons zoom around the
 * pointer, a double click toggles 1× / 2.5×, a drag moves the zoomed image.
 */
export function ZoomableImage({ src, alt, tx }: { src: string; alt: string; tx: (ru: string, de: string) => string }) {
  const boxRef = useRef<HTMLDivElement>(null);
  const scaleRef = useRef(1);
  const dragRef = useRef<{ x: number; y: number; left: number; top: number } | null>(null);
  const [scale, setScale] = useState(1);
  const [dragging, setDragging] = useState(false);

  const zoomTo = (next: number, clientX?: number, clientY?: number) => {
    const box = boxRef.current;
    const previous = scaleRef.current;
    const target = clampScale(next);
    if (target === previous) return;
    scaleRef.current = target;
    setScale(target);
    if (!box) return;
    // Keep the point under the pointer (or the centre) where it is.
    const rect = box.getBoundingClientRect();
    const pointX = (clientX ?? rect.left + rect.width / 2) - rect.left;
    const pointY = (clientY ?? rect.top + rect.height / 2) - rect.top;
    const ratio = target / previous;
    const left = (box.scrollLeft + pointX) * ratio - pointX;
    const top = (box.scrollTop + pointY) * ratio - pointY;
    window.requestAnimationFrame(() => { box.scrollLeft = left; box.scrollTop = top; });
  };
  const zoomRef = useRef(zoomTo);
  zoomRef.current = zoomTo;

  useEffect(() => {
    const box = boxRef.current;
    if (!box) return;
    const onWheel = (event: WheelEvent) => {
      event.preventDefault();
      zoomRef.current(scaleRef.current * (event.deltaY < 0 ? STEP : 1 / STEP), event.clientX, event.clientY);
    };
    box.addEventListener("wheel", onWheel, { passive: false });
    return () => box.removeEventListener("wheel", onWheel);
  }, []);

  const onPointerDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    const box = boxRef.current;
    if (!box || scaleRef.current <= 1 || event.button !== 0) return;
    dragRef.current = { x: event.clientX, y: event.clientY, left: box.scrollLeft, top: box.scrollTop };
    box.setPointerCapture(event.pointerId);
    setDragging(true);
  };
  const onPointerMove = (event: ReactPointerEvent<HTMLDivElement>) => {
    const box = boxRef.current;
    const drag = dragRef.current;
    if (!box || !drag) return;
    box.scrollLeft = drag.left - (event.clientX - drag.x);
    box.scrollTop = drag.top - (event.clientY - drag.y);
  };
  const endDrag = () => { dragRef.current = null; setDragging(false); };

  return (
    <div className="relative m-3 flex min-h-0 flex-1 flex-col" data-testid="lead-document-image-viewer">
      <div
        ref={boxRef}
        className={`min-h-0 flex-1 overflow-hidden select-none ${scale > 1 ? (dragging ? "cursor-grabbing" : "cursor-grab") : "cursor-zoom-in"}`}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={endDrag}
        onPointerCancel={endDrag}
        onDoubleClick={(event) => zoomTo(scaleRef.current > 1 ? 1 : 2.5, event.clientX, event.clientY)}
      >
        <div style={{ width: `${scale * 100}%`, height: `${scale * 100}%` }}>
          <img src={src} alt={alt} draggable={false} className="size-full object-contain" />
        </div>
      </div>
      <div className="absolute bottom-2 left-1/2 flex -translate-x-1/2 items-center gap-1 rounded-lg border border-border bg-card/95 p-1 shadow-sm">
        <Button type="button" variant="ghost" size="icon-sm" title={tx("Уменьшить", "Verkleinern")} aria-label={tx("Уменьшить", "Verkleinern")} disabled={scale <= MIN_SCALE} onClick={() => zoomTo(scaleRef.current / STEP)}>
          <Minus aria-hidden="true" className="size-3.5" />
        </Button>
        <span className="w-12 text-center text-xs tabular-nums" aria-live="polite">{Math.round(scale * 100)}%</span>
        <Button type="button" variant="ghost" size="icon-sm" title={tx("Увеличить", "Vergrößern")} aria-label={tx("Увеличить", "Vergrößern")} disabled={scale >= MAX_SCALE} onClick={() => zoomTo(scaleRef.current * STEP)}>
          <Plus aria-hidden="true" className="size-3.5" />
        </Button>
        <Button type="button" variant="ghost" size="icon-sm" title={tx("По размеру окна", "An Fenster anpassen")} aria-label={tx("По размеру окна", "An Fenster anpassen")} disabled={scale === 1} onClick={() => zoomTo(1)}>
          <Maximize2 aria-hidden="true" className="size-3.5" />
        </Button>
      </div>
    </div>
  );
}
