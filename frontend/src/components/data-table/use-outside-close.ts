import { useEffect, type RefObject } from "react";

type ElementRef = RefObject<HTMLElement | null>;

/**
 * Closes on a press outside `ref` and on Escape. A dropdown rendered through
 * `FloatingLayer` sits in document.body, outside `ref`: pass it as `panelRef`.
 */
export function useOutsideClose(
  ref: ElementRef,
  onClose: () => void,
  options?: { enabled?: boolean; panelRef?: ElementRef },
) {
  const panelRef = options?.panelRef;
  useEffect(() => {
    if (options?.enabled === false) return;
    function handlePointer(event: MouseEvent) {
      const target = event.target as Node;
      if (!ref.current || ref.current.contains(target) || panelRef?.current?.contains(target)) return;
      onClose();
    }
    function handleKey(event: KeyboardEvent) {
      if (event.key === "Escape") onClose();
    }
    window.addEventListener("mousedown", handlePointer);
    window.addEventListener("keydown", handleKey);
    return () => {
      window.removeEventListener("mousedown", handlePointer);
      window.removeEventListener("keydown", handleKey);
    };
  }, [ref, panelRef, onClose, options?.enabled]);
}
