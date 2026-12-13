import { createContext, useContext, type ReactNode } from "react";
import { createPortal } from "react-dom";

// Fixed dropdowns render into document.body: a stacking context around their trigger
// (the table toolbar's `relative z-30`) otherwise keeps them under the side navigation
// (z-40) wherever they overlap it (client report 2026-12-13). Inside a modal dialog or
// sheet they stay in place, because the dialog dismisses on a press outside its popup.
const FloatingLayerInlineContext = createContext(false);

export function FloatingLayerInline({ children }: { children: ReactNode }) {
  return <FloatingLayerInlineContext.Provider value>{children}</FloatingLayerInlineContext.Provider>;
}

export function FloatingLayer({ children }: { children: ReactNode }) {
  const inline = useContext(FloatingLayerInlineContext);
  if (inline || typeof document === "undefined") return <>{children}</>;
  return createPortal(children, document.body);
}
