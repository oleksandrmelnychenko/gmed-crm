import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
  type RefObject,
} from "react";

import {
  allDayPlacement,
  slotRangePlacement,
  timeToMinutes,
  type SlotPlacement,
} from "../../model/order-visit-planner";

const EDGE_PX = 28;
const EDGE_STEP_PX = 14;

type GridPoint = { kind: "time"; date: string; start: number } | { kind: "day"; date: string };

function pointOf(element: Element): GridPoint | null {
  const allDay = element.closest<HTMLElement>("[data-all-day-slot]")?.dataset.allDaySlot;
  if (allDay) return { kind: "day", date: allDay };
  const slot = element.closest<HTMLElement>("[data-slot-time]");
  const date = slot?.closest<HTMLElement>("[data-date]")?.dataset.date;
  const start = timeToMinutes(slot?.dataset.slotTime);
  return date && start !== null ? { kind: "time", date, start } : null;
}

/** The slot under the pointer, also when a visit lies on top of it. */
function pointAt(x: number, y: number, kind: GridPoint["kind"]): GridPoint | null {
  for (const element of document.elementsFromPoint(x, y)) {
    const point = pointOf(element);
    if (point?.kind === kind) return point;
  }
  return null;
}

function samePoint(a: GridPoint, b: GridPoint): boolean {
  if (a.date !== b.date) return false;
  return a.kind === "time" && b.kind === "time" ? a.start === b.start : true;
}

function rangeOf(from: GridPoint, to: GridPoint): SlotPlacement | null {
  if (from.kind === "day") return allDayPlacement(from.date, to.date);
  return to.kind === "time" ? slotRangePlacement(from, to) : null;
}

/** Dragging over free slots or over the all-day row picks a range, like in the main calendar. */
export function useSlotRange({
  gridRef,
  disabled,
  onPick,
}: {
  gridRef: RefObject<HTMLElement | null>;
  disabled: boolean;
  onPick: (range: SlotPlacement) => void;
}) {
  const [range, setRange] = useState<SlotPlacement | null>(null);
  const stopRef = useRef<(() => void) | null>(null);
  useEffect(() => () => stopRef.current?.(), []);

  const onPointerDown = useCallback(
    (event: ReactPointerEvent<HTMLElement>) => {
      if (disabled || event.pointerType !== "mouse" || event.button !== 0) return;
      const target = event.target as Element;
      // The popup is a portal: its events reach the grid through React, not through the page.
      if (!gridRef.current?.contains(target) || target.closest("[aria-disabled]")) return;
      const from = pointOf(target);
      if (!from) return;
      stopRef.current?.();
      let picked: SlotPlacement | null = null;
      let last = from;

      const onMove = (move: PointerEvent) => {
        const grid = gridRef.current;
        if (grid && from.kind === "time") {
          const box = grid.getBoundingClientRect();
          const head = grid.querySelector<HTMLElement>("[data-planner-head]")?.offsetHeight ?? 0;
          if (move.clientY > box.bottom - EDGE_PX) grid.scrollTop += EDGE_STEP_PX;
          else if (move.clientY < box.top + head + EDGE_PX / 2) grid.scrollTop -= EDGE_STEP_PX;
        }
        const to = pointAt(move.clientX, move.clientY, from.kind);
        if (!to || samePoint(to, last)) return;
        last = to;
        picked = samePoint(to, from) ? null : rangeOf(from, to);
        setRange(picked);
      };
      const stop = () => {
        window.removeEventListener("pointermove", onMove);
        window.removeEventListener("pointerup", onUp);
        window.removeEventListener("pointercancel", stop);
        window.removeEventListener("keydown", onKey, true);
        stopRef.current = null;
        setRange(null);
      };
      const onUp = () => {
        const result = picked;
        stop();
        if (result) onPick(result);
      };
      const onKey = (key: KeyboardEvent) => {
        if (key.key === "Escape") stop();
      };
      window.addEventListener("pointermove", onMove);
      window.addEventListener("pointerup", onUp);
      window.addEventListener("pointercancel", stop);
      window.addEventListener("keydown", onKey, true);
      stopRef.current = stop;
    },
    [disabled, gridRef, onPick],
  );

  return { range, onPointerDown };
}
