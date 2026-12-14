import {
  createContext,
  useContext,
  useLayoutEffect,
  useRef,
  type KeyboardEvent,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";

const FloatingLayerInlineContext = createContext(false);

const FOCUSABLE =
  'input:not([disabled]), select:not([disabled]), textarea:not([disabled]), button:not([disabled]), [href], [tabindex]:not([tabindex="-1"])';

function focusables(root: ParentNode) {
  return [...root.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((el) => el.getClientRects().length > 0);
}

export function FloatingLayerInline({ children }: { children: ReactNode }) {
  return <FloatingLayerInlineContext.Provider value>{children}</FloatingLayerInlineContext.Provider>;
}

export function FloatingLayer({ children }: { children: ReactNode }) {
  const inline = useContext(FloatingLayerInlineContext);
  const layerRef = useRef<HTMLDivElement | null>(null);
  const openerRef = useRef<HTMLElement | null>(null);

  useLayoutEffect(() => {
    if (inline) return;
    const layer = layerRef.current;
    const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    openerRef.current = opener;
    const frame = requestAnimationFrame(() => {
      if (!layer || layer.contains(document.activeElement)) return;
      if (document.activeElement !== opener && document.activeElement !== document.body) return;
      focusables(layer)[0]?.focus({ preventScroll: true });
    });
    return () => {
      cancelAnimationFrame(frame);
      const active = document.activeElement;
      if (opener?.isConnected && (!active || active === document.body || layer?.contains(active))) {
        opener.focus({ preventScroll: true });
      }
    };
  }, [inline]);

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const layer = layerRef.current;
    const opener = openerRef.current;
    if (event.key !== "Tab" || !layer || !opener?.isConnected || opener === document.body) return;
    const items = focusables(layer);
    const edge = event.shiftKey ? items[0] : items[items.length - 1];
    if (document.activeElement !== edge) return;
    event.preventDefault();
    if (event.shiftKey) {
      opener.focus();
      return;
    }
    const page = focusables(document).filter((el) => el === opener || !layer.contains(el));
    (page[page.indexOf(opener) + 1] ?? opener).focus();
  };

  if (inline || typeof document === "undefined") return <>{children}</>;
  return createPortal(
    <div ref={layerRef} data-floating-layer className="contents" onKeyDown={onKeyDown}>
      {children}
    </div>,
    document.body,
  );
}
