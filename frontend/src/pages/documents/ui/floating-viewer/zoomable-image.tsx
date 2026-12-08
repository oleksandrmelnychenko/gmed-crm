import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { Maximize2, Minus, Plus } from "lucide-react";
import { Button } from "@/components/ui/button";

export const MIN_ZOOM_SCALE = 1;
export const MAX_ZOOM_SCALE = 8;
export const ZOOM_STEP = 1.25;
export const DOUBLE_TAP_ZOOM_SCALE = 2.5;
export const DOUBLE_TAP_MAX_DELAY_MS = 300;
export const DOUBLE_TAP_MAX_DISTANCE_PX = 32;
export const TAP_MAX_MOVE_PX = 16;
export const TAP_MAX_DURATION_MS = 300;

const SYNTHETIC_DBLCLICK_SUPPRESS_MS = 500;

const ZOOM_CONTROL_BUTTON_CLASS =
  "min-h-10 min-w-10 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:min-h-0 lg:pointer-fine:min-w-0";

export type PointerPoint = { x: number; y: number };
export type TapRecord = { x: number; y: number; time: number };

type PinchSession = {
  initialDistance: number;
  initialScale: number;
  anchorContentX: number;
  anchorContentY: number;
};

export function clampZoomScale(value: number): number {
  if (!Number.isFinite(value)) return MIN_ZOOM_SCALE;
  return Math.min(MAX_ZOOM_SCALE, Math.max(MIN_ZOOM_SCALE, value));
}

export function pointerDistance(a: PointerPoint, b: PointerPoint): number {
  return Math.hypot(b.x - a.x, b.y - a.y);
}

export function pointerMidpoint(a: PointerPoint, b: PointerPoint): PointerPoint {
  return { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 };
}

export function computePinchZoom(params: {
  initialScale: number;
  initialDistance: number;
  currentDistance: number;
  anchorContentX: number;
  anchorContentY: number;
  midpointRelativeX: number;
  midpointRelativeY: number;
}): { scale: number; scrollLeft: number; scrollTop: number } {
  const {
    initialScale,
    initialDistance,
    currentDistance,
    anchorContentX,
    anchorContentY,
    midpointRelativeX,
    midpointRelativeY,
  } = params;
  const scale =
    initialDistance > 0 && currentDistance > 0
      ? clampZoomScale(initialScale * (currentDistance / initialDistance))
      : clampZoomScale(initialScale);
  if (scale <= MIN_ZOOM_SCALE) {
    return { scale: MIN_ZOOM_SCALE, scrollLeft: 0, scrollTop: 0 };
  }
  return {
    scale,
    scrollLeft: Math.max(0, anchorContentX * scale - midpointRelativeX),
    scrollTop: Math.max(0, anchorContentY * scale - midpointRelativeY),
  };
}

export function isSingleTouchTap(start: TapRecord, end: TapRecord): boolean {
  const duration = end.time - start.time;
  if (duration < 0 || duration > TAP_MAX_DURATION_MS) return false;
  return pointerDistance(start, end) <= TAP_MAX_MOVE_PX;
}

export function isTouchDoubleTap(previous: TapRecord | null, current: TapRecord): boolean {
  if (!previous) return false;
  const elapsed = current.time - previous.time;
  if (elapsed < 0 || elapsed > DOUBLE_TAP_MAX_DELAY_MS) return false;
  return pointerDistance(previous, current) <= DOUBLE_TAP_MAX_DISTANCE_PX;
}

export function resolveImageTouchAction(scale: number, activePointerCount: number): "none" | "pan-x pan-y" {
  return scale > MIN_ZOOM_SCALE || activePointerCount >= 2 ? "none" : "pan-x pan-y";
}

function safeSetPointerCapture(element: HTMLElement, pointerId: number) {
  try {
    element.setPointerCapture(pointerId);
  } catch {
    // Ignore synthetic events or pointers that are no longer active.
  }
}

function safeReleasePointerCapture(element: HTMLElement, pointerId: number) {
  try {
    if (element.hasPointerCapture?.(pointerId)) {
      element.releasePointerCapture(pointerId);
    }
  } catch {
    // Ignore synthetic events without active pointer capture.
  }
}

/**
 * An image of a lead document with zoom (owner 2026-11-30: phone photos of
 * documents must be readable): wheel, pinch-to-zoom, and buttons zoom around
 * the pointer/midpoint, double click or touch double-tap toggles 1× / 2.5×,
 * and dragging pans the zoomed image without fighting browser scroll.
 */
export function ZoomableImage({ src, alt, tx }: { src: string; alt: string; tx: (ru: string, de: string) => string }) {
  const boxRef = useRef<HTMLDivElement>(null);
  const scaleRef = useRef(MIN_ZOOM_SCALE);
  const activePointersRef = useRef<Map<number, PointerPoint>>(new Map());
  const pinchRef = useRef<PinchSession | null>(null);
  const dragRef = useRef<{ pointerId: number; x: number; y: number; left: number; top: number } | null>(null);
  const tapStartRef = useRef<(TapRecord & { pointerId: number }) | null>(null);
  const lastTapRef = useRef<TapRecord | null>(null);
  const gestureHadMultiTouchRef = useRef(false);
  const lastTouchToggleAtRef = useRef(0);
  const scrollRafRef = useRef<number | null>(null);

  const [scale, setScale] = useState(MIN_ZOOM_SCALE);
  const [dragging, setDragging] = useState(false);
  const [multiTouch, setMultiTouch] = useState(false);

  const applyScrollPosition = (left: number, top: number) => {
    if (typeof window === "undefined") return;
    if (scrollRafRef.current !== null) {
      window.cancelAnimationFrame(scrollRafRef.current);
    }
    scrollRafRef.current = window.requestAnimationFrame(() => {
      scrollRafRef.current = null;
      const target = boxRef.current;
      if (!target) return;
      target.scrollLeft = Math.max(0, left);
      target.scrollTop = Math.max(0, top);
    });
  };

  const zoomTo = (next: number, clientX?: number, clientY?: number) => {
    const box = boxRef.current;
    const previous = scaleRef.current;
    const target = clampZoomScale(next);
    if (target === previous) return;
    scaleRef.current = target;
    setScale(target);
    if (!box) return;
    if (target <= MIN_ZOOM_SCALE) {
      if (activePointersRef.current.size < 2) {
        box.style.touchAction = "pan-x pan-y";
      }
      applyScrollPosition(0, 0);
      return;
    }
    box.style.touchAction = "none";
    // Keep the point under the pointer (or the centre) where it is.
    const rect = box.getBoundingClientRect();
    const pointX = (clientX ?? rect.left + rect.width / 2) - rect.left;
    const pointY = (clientY ?? rect.top + rect.height / 2) - rect.top;
    const ratio = target / previous;
    const left = (box.scrollLeft + pointX) * ratio - pointX;
    const top = (box.scrollTop + pointY) * ratio - pointY;
    applyScrollPosition(left, top);
  };

  const zoomRef = useRef(zoomTo);
  zoomRef.current = zoomTo;

  useEffect(() => {
    const box = boxRef.current;
    if (!box) return;
    const onWheel = (event: WheelEvent) => {
      event.preventDefault();
      zoomRef.current(scaleRef.current * (event.deltaY < 0 ? ZOOM_STEP : 1 / ZOOM_STEP), event.clientX, event.clientY);
    };
    // Prevent iOS Safari proprietary pinch gestures from zooming the page instead of the image.
    const preventSafariGesture = (event: Event) => {
      event.preventDefault();
    };
    box.addEventListener("wheel", onWheel, { passive: false });
    box.addEventListener("gesturestart", preventSafariGesture, { passive: false });
    box.addEventListener("gesturechange", preventSafariGesture, { passive: false });
    return () => {
      box.removeEventListener("wheel", onWheel);
      box.removeEventListener("gesturestart", preventSafariGesture);
      box.removeEventListener("gesturechange", preventSafariGesture);
      if (scrollRafRef.current !== null) {
        window.cancelAnimationFrame(scrollRafRef.current);
        scrollRafRef.current = null;
      }
    };
  }, []);

  const startPinchSession = (box: HTMLDivElement) => {
    const iterator = activePointersRef.current.values();
    const first = iterator.next().value;
    const second = iterator.next().value;
    if (!first || !second) return;
    const rect = box.getBoundingClientRect();
    const midpoint = pointerMidpoint(first, second);
    const currentScale = scaleRef.current;
    pinchRef.current = {
      initialDistance: pointerDistance(first, second),
      initialScale: currentScale,
      anchorContentX: (box.scrollLeft + (midpoint.x - rect.left)) / currentScale,
      anchorContentY: (box.scrollTop + (midpoint.y - rect.top)) / currentScale,
    };
  };

  const onPointerDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    const box = boxRef.current;
    if (!box) return;
    if (event.pointerType === "mouse" && event.button !== 0) return;

    activePointersRef.current.set(event.pointerId, { x: event.clientX, y: event.clientY });

    if (activePointersRef.current.size >= 2) {
      gestureHadMultiTouchRef.current = true;
      tapStartRef.current = null;
      lastTapRef.current = null;
      dragRef.current = null;
      setDragging(false);
      box.style.touchAction = "none";
      setMultiTouch(true);
      for (const pointerId of activePointersRef.current.keys()) {
        safeSetPointerCapture(box, pointerId);
      }
      startPinchSession(box);
      return;
    }

    gestureHadMultiTouchRef.current = false;
    if (event.pointerType === "touch") {
      tapStartRef.current = {
        pointerId: event.pointerId,
        x: event.clientX,
        y: event.clientY,
        time: event.timeStamp || Date.now(),
      };
    } else {
      tapStartRef.current = null;
    }

    if (scaleRef.current > MIN_ZOOM_SCALE) {
      dragRef.current = {
        pointerId: event.pointerId,
        x: event.clientX,
        y: event.clientY,
        left: box.scrollLeft,
        top: box.scrollTop,
      };
      safeSetPointerCapture(box, event.pointerId);
      setDragging(true);
    }
  };

  const onPointerMove = (event: ReactPointerEvent<HTMLDivElement>) => {
    const box = boxRef.current;
    if (!box) return;

    if (activePointersRef.current.has(event.pointerId)) {
      activePointersRef.current.set(event.pointerId, { x: event.clientX, y: event.clientY });
    }

    const pinch = pinchRef.current;
    if (pinch && activePointersRef.current.size >= 2) {
      const iterator = activePointersRef.current.values();
      const first = iterator.next().value;
      const second = iterator.next().value;
      if (!first || !second) return;
      const rect = box.getBoundingClientRect();
      const currentDistance = pointerDistance(first, second);
      const midpoint = pointerMidpoint(first, second);
      const result = computePinchZoom({
        initialScale: pinch.initialScale,
        initialDistance: pinch.initialDistance,
        currentDistance,
        anchorContentX: pinch.anchorContentX,
        anchorContentY: pinch.anchorContentY,
        midpointRelativeX: midpoint.x - rect.left,
        midpointRelativeY: midpoint.y - rect.top,
      });
      if (result.scale !== scaleRef.current) {
        scaleRef.current = result.scale;
        setScale(result.scale);
      }
      applyScrollPosition(result.scrollLeft, result.scrollTop);
      return;
    }

    const drag = dragRef.current;
    if (!drag || drag.pointerId !== event.pointerId) return;
    box.scrollLeft = drag.left - (event.clientX - drag.x);
    box.scrollTop = drag.top - (event.clientY - drag.y);
  };

  const finishPointer = (event: ReactPointerEvent<HTMLDivElement>, cancelled: boolean) => {
    const box = boxRef.current;
    activePointersRef.current.delete(event.pointerId);
    if (box) {
      safeReleasePointerCapture(box, event.pointerId);
    }

    const tapStart = tapStartRef.current;
    if (tapStart && tapStart.pointerId === event.pointerId) {
      tapStartRef.current = null;
      if (
        !cancelled &&
        !gestureHadMultiTouchRef.current &&
        event.pointerType === "touch" &&
        activePointersRef.current.size === 0
      ) {
        const tapEnd: TapRecord = {
          x: event.clientX,
          y: event.clientY,
          time: event.timeStamp || Date.now(),
        };
        if (isSingleTouchTap(tapStart, tapEnd)) {
          if (isTouchDoubleTap(lastTapRef.current, tapEnd)) {
            lastTapRef.current = null;
            lastTouchToggleAtRef.current = Date.now();
            zoomTo(
              scaleRef.current > MIN_ZOOM_SCALE ? MIN_ZOOM_SCALE : DOUBLE_TAP_ZOOM_SCALE,
              event.clientX,
              event.clientY,
            );
          } else {
            lastTapRef.current = tapEnd;
          }
        } else {
          lastTapRef.current = null;
        }
      } else if (cancelled) {
        lastTapRef.current = null;
      }
    }

    if (activePointersRef.current.size >= 2 && box) {
      startPinchSession(box);
      return;
    }

    pinchRef.current = null;
    setMultiTouch(false);

    if (activePointersRef.current.size === 1 && box && scaleRef.current > MIN_ZOOM_SCALE) {
      const entry = activePointersRef.current.entries().next().value;
      if (entry) {
        const [remainingId, remainingPoint] = entry;
        dragRef.current = {
          pointerId: remainingId,
          x: remainingPoint.x,
          y: remainingPoint.y,
          left: box.scrollLeft,
          top: box.scrollTop,
        };
        safeSetPointerCapture(box, remainingId);
        setDragging(true);
        return;
      }
    }

    dragRef.current = null;
    setDragging(false);

    if (activePointersRef.current.size === 0) {
      gestureHadMultiTouchRef.current = false;
      if (box && scaleRef.current <= MIN_ZOOM_SCALE) {
        box.style.touchAction = "pan-x pan-y";
      }
    }
  };

  const onPointerUp = (event: ReactPointerEvent<HTMLDivElement>) => finishPointer(event, false);
  const onPointerCancel = (event: ReactPointerEvent<HTMLDivElement>) => finishPointer(event, true);
  const onLostPointerCapture = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (activePointersRef.current.has(event.pointerId)) {
      finishPointer(event, true);
    }
  };

  const touchAction = resolveImageTouchAction(scale, multiTouch ? 2 : 0);

  return (
    <div className="relative m-2 flex min-h-0 flex-1 flex-col sm:m-3" data-testid="lead-document-image-viewer">
      <div
        ref={boxRef}
        data-zoom-scale={scale.toFixed(2)}
        className={`min-h-0 flex-1 overflow-hidden overscroll-contain select-none ${
          touchAction === "none" ? "touch-none" : "[touch-action:pan-x_pan-y]"
        } ${scale > MIN_ZOOM_SCALE ? (dragging ? "cursor-grabbing" : "cursor-grab") : "cursor-zoom-in"}`}
        style={{ touchAction }}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onPointerCancel={onPointerCancel}
        onLostPointerCapture={onLostPointerCapture}
        onDoubleClick={(event) => {
          if (Date.now() - lastTouchToggleAtRef.current < SYNTHETIC_DBLCLICK_SUPPRESS_MS) return;
          zoomTo(scaleRef.current > MIN_ZOOM_SCALE ? MIN_ZOOM_SCALE : DOUBLE_TAP_ZOOM_SCALE, event.clientX, event.clientY);
        }}
      >
        <div style={{ width: `${scale * 100}%`, height: `${scale * 100}%` }}>
          <img src={src} alt={alt} draggable={false} className="size-full object-contain" />
        </div>
      </div>
      <div className="absolute bottom-2 left-1/2 z-10 flex max-w-[calc(100%-1rem)] -translate-x-1/2 items-center gap-0.5 rounded-lg border border-border bg-card/95 p-1 shadow-sm lg:pointer-fine:gap-1">
        <Button
          type="button"
          variant="ghost"
          size="icon-sm"
          className={ZOOM_CONTROL_BUTTON_CLASS}
          title={tx("Уменьшить", "Verkleinern")}
          aria-label={tx("Уменьшить", "Verkleinern")}
          disabled={scale <= MIN_ZOOM_SCALE}
          onClick={() => zoomTo(scaleRef.current / ZOOM_STEP)}
        >
          <Minus aria-hidden="true" className="size-4 lg:pointer-fine:size-3.5" />
        </Button>
        <span className="w-12 text-center text-xs tabular-nums" aria-live="polite">{Math.round(scale * 100)}%</span>
        <Button
          type="button"
          variant="ghost"
          size="icon-sm"
          className={ZOOM_CONTROL_BUTTON_CLASS}
          title={tx("Увеличить", "Vergrößern")}
          aria-label={tx("Увеличить", "Vergrößern")}
          disabled={scale >= MAX_ZOOM_SCALE}
          onClick={() => zoomTo(scaleRef.current * ZOOM_STEP)}
        >
          <Plus aria-hidden="true" className="size-4 lg:pointer-fine:size-3.5" />
        </Button>
        <Button
          type="button"
          variant="ghost"
          size="icon-sm"
          className={ZOOM_CONTROL_BUTTON_CLASS}
          title={tx("По размеру окна", "An Fenster anpassen")}
          aria-label={tx("По размеру окна", "An Fenster anpassen")}
          disabled={scale === MIN_ZOOM_SCALE}
          onClick={() => zoomTo(MIN_ZOOM_SCALE)}
        >
          <Maximize2 aria-hidden="true" className="size-4 lg:pointer-fine:size-3.5" />
        </Button>
      </div>
    </div>
  );
}
