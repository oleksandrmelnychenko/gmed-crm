import {
  createContext,
  useContext,
  useLayoutEffect,
  useRef,
  type KeyboardEvent,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";

// Fixed dropdowns render into document.body: a stacking context around their trigger
// (the table toolbar's `relative z-30`) otherwise keeps them under the side navigation
// (z-40) wherever they overlap it (client report 2026-12-13). Inside a modal dialog or
// sheet they stay in place, because the dialog dismisses on a press outside its popup.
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

  // At the end of <body> the panel is no longer next to its trigger in the tab order:
  // move focus into it once it is visible, and back to the trigger when it closes.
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

  // Tab past the last control continues after the trigger; Shift+Tab before the first returns to it.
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
