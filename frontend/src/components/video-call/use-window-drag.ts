import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";

import {
  MINI_WINDOW_DRAG_THRESHOLD,
  clampMiniWindowPosition,
  readMiniWindowPosition,
  storeMiniWindowPosition,
  type MiniWindowPosition,
} from "@/lib/video-call/mini-window-position";

type Size = { width: number; height: number };
type Drag = { pointerId: number; startX: number; startY: number; originX: number; originY: number; moved: boolean };

function viewportSize() {
  return { width: window.innerWidth, height: window.innerHeight };
}

/**
 * Pointer drag (mouse, touch, pen) by the window's body, clamped inside the
 * viewport and kept for the session. A press that starts on a button or a
 * field never drags, and a drag never ends in a button's click.
 */
export function useWindowDrag(initialSize: Size, storageKey?: string, onTap?: () => void) {
  const [position, setPosition] = useState<MiniWindowPosition | null>(() => readMiniWindowPosition(storageKey));
  const [viewport, setViewport] = useState(() => (typeof window === "undefined" ? null : viewportSize()));
  const [size, setSize] = useState<Size>(initialSize);
  const drag = useRef<Drag | null>(null);
  const latest = useRef<MiniWindowPosition | null>(position);

  useEffect(() => {
    const onResize = () => setViewport(viewportSize());
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  const onPointerDown = (event: ReactPointerEvent<HTMLElement>) => {
    if (event.button !== 0 || (event.target as Element).closest("button, a, input, select, textarea")) return;
    const rect = event.currentTarget.getBoundingClientRect();
    setSize({ width: rect.width, height: rect.height });
    drag.current = {
      pointerId: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      originX: rect.left,
      originY: rect.top,
      moved: false,
    };
    event.currentTarget.setPointerCapture?.(event.pointerId);
  };
  const onPointerMove = (event: ReactPointerEvent<HTMLElement>) => {
    const current = drag.current;
    if (!current || current.pointerId !== event.pointerId) return;
    const dx = event.clientX - current.startX;
    const dy = event.clientY - current.startY;
    if (!current.moved && Math.hypot(dx, dy) < MINI_WINDOW_DRAG_THRESHOLD) return;
    current.moved = true;
    const next = clampMiniWindowPosition({ x: current.originX + dx, y: current.originY + dy }, viewportSize(), size);
    latest.current = next;
    setPosition(next);
  };
  const onPointerEnd = (event: ReactPointerEvent<HTMLElement>) => {
    const current = drag.current;
    if (!current || current.pointerId !== event.pointerId) return;
    drag.current = null;
    if (current.moved) {
      if (latest.current) storeMiniWindowPosition(latest.current, storageKey);
    } else if (event.type === "pointerup" &&
      Math.hypot(event.clientX - current.startX, event.clientY - current.startY) < MINI_WINDOW_DRAG_THRESHOLD) {
      onTap?.();
    }
  };

  const placed = position && viewport ? clampMiniWindowPosition(position, viewport, size) : null;
  return {
    style: placed ? { left: placed.x, top: placed.y, right: "auto", bottom: "auto" } : undefined,
    handlers: { onPointerDown, onPointerMove, onPointerUp: onPointerEnd, onPointerCancel: onPointerEnd },
  };
}
