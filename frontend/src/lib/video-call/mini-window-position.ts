/** Where the user dragged the mini window: its top-left corner in CSS pixels. */
export type MiniWindowPosition = { x: number; y: number };

export const MINI_WINDOW_SIZE = { width: 240, height: 135 } as const;
/** Kept free around the window when it is clamped into the viewport. */
export const MINI_WINDOW_MARGIN = 8;
/** Pointer travel (px) before a press on the window counts as a drag. */
export const MINI_WINDOW_DRAG_THRESHOLD = 4;

const STORAGE_KEY = "gmed_video_mini_window_position";

/** The position moved inside the viewport, `margin` away from every edge where there is room. */
export function clampMiniWindowPosition(
  position: MiniWindowPosition,
  viewport: { width: number; height: number },
  size: { width: number; height: number } = MINI_WINDOW_SIZE,
  margin = MINI_WINDOW_MARGIN,
): MiniWindowPosition {
  const clamp = (value: number, room: number) => {
    const max = Math.max(margin, room - margin);
    return Math.round(Math.min(Math.max(value, margin), max));
  };
  return {
    x: clamp(position.x, viewport.width - size.width),
    y: clamp(position.y, viewport.height - size.height),
  };
}

/** The position kept for this browser tab's session, or null (default place). */
export function readMiniWindowPosition(storageKey = STORAGE_KEY): MiniWindowPosition | null {
  try {
    if (typeof window === "undefined") return null;
    const raw = window.sessionStorage.getItem(storageKey);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as { x?: unknown; y?: unknown };
    if (typeof parsed.x !== "number" || typeof parsed.y !== "number") return null;
    if (!Number.isFinite(parsed.x) || !Number.isFinite(parsed.y)) return null;
    return { x: parsed.x, y: parsed.y };
  } catch {
    return null;
  }
}

export function storeMiniWindowPosition(position: MiniWindowPosition, storageKey = STORAGE_KEY) {
  try {
    window.sessionStorage.setItem(storageKey, JSON.stringify({ x: position.x, y: position.y }));
  } catch {
    // Storage full or blocked: the position then lasts only until the window unmounts.
  }
}
