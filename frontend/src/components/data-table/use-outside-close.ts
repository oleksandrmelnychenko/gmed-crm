import { useEffect, useRef, type RefObject } from "react";

type ElementRef = RefObject<HTMLElement | null>;

export function useOutsideClose(
  ref: ElementRef,
  onClose: () => void,
  options?: { enabled?: boolean; panelRef?: ElementRef },
) {
  const enabled = options?.enabled ?? true;
  const panelRef = options?.panelRef;
  const onCloseRef = useRef(onClose);

  useEffect(() => {
    onCloseRef.current = onClose;
  }, [onClose]);

  useEffect(() => {
    if (!enabled) return;
    function handlePointer(event: MouseEvent) {
      const target = event.target as Node;
      if (!ref.current || ref.current.contains(target) || panelRef?.current?.contains(target)) {
        return;
      }
      onCloseRef.current();
    }
    function handleKey(event: KeyboardEvent) {
      if (event.key === "Escape") onCloseRef.current();
    }
    window.addEventListener("mousedown", handlePointer);
    window.addEventListener("keydown", handleKey);
    return () => {
      window.removeEventListener("mousedown", handlePointer);
      window.removeEventListener("keydown", handleKey);
    };
  }, [ref, panelRef, enabled]);
}
