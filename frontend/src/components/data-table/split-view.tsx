import { X } from "lucide-react";
import { useEffect, useRef, type ReactNode } from "react";

import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import type { ViewMode } from "./types";
import { useResponsiveViewMode } from "./use-responsive-view-mode";

const DEFAULT_PANE_WIDTH = 480;

export type SplitViewProps = {
  viewMode?: ViewMode;
  active: boolean;
  pane: ReactNode;
  children: ReactNode;
  onClose?: () => void;
  paneWidth?: number;
  paneLabel?: string;
  closeLabel?: string;
  className?: string;
};

export function SplitView({
  viewMode: explicitMode,
  active,
  pane,
  children,
  onClose,
  paneWidth,
  paneLabel,
  closeLabel,
  className,
}: SplitViewProps) {
  const { t } = useLang();
  const responsiveMode = useResponsiveViewMode();
  const mode = explicitMode ?? responsiveMode;
  const resolvedPaneWidth = paneWidth ?? DEFAULT_PANE_WIDTH;
  const resolvedPaneLabel = paneLabel ?? t.common_detail;
  const resolvedCloseLabel = closeLabel ?? t.common_close;
  const hasOnClose = Boolean(onClose);
  const onCloseRef = useRef(onClose);

  useEffect(() => {
    onCloseRef.current = onClose;
  }, [onClose]);

  useEffect(() => {
    if (!active || !hasOnClose) return;
    if (typeof window === "undefined") return;
    const handler = (event: KeyboardEvent) => {
      if (event.key === "Escape") onCloseRef.current?.();
    };
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, [active, hasOnClose]);

  if (mode === "split") {
    return (
      <div className={cn("flex min-h-0 flex-1 gap-3", className)}>
        <div className="flex min-w-0 flex-1 flex-col">{children}</div>
        {active ? (
          <aside
            aria-label={resolvedPaneLabel}
            className="flex min-h-0 shrink-0 flex-col overflow-hidden rounded-lg border border-border bg-card pr-[var(--safe-area-right)]"
            style={{ width: resolvedPaneWidth }}
          >
            {onClose ? (
              <div className="flex shrink-0 items-center justify-end border-b border-border px-2 py-1">
                <button
                  type="button"
                  onClick={onClose}
                  aria-label={resolvedCloseLabel}
                  title={resolvedCloseLabel}
                  className="inline-flex size-10 items-center justify-center rounded-md text-muted-foreground hover:bg-muted hover:text-foreground pointer-coarse:size-11"
                >
                  <X className="size-4" />
                </button>
              </div>
            ) : null}
            <div className="min-h-0 flex-1 overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] pb-[max(0.75rem,var(--safe-area-bottom))]">
              {pane}
            </div>
          </aside>
        ) : null}
      </div>
    );
  }

  return (
    <div className={cn("flex min-h-0 flex-1 flex-col", className)}>
      {children}
      {active ? (
        <div className="fixed inset-0 z-40 flex max-h-[var(--vvh,100dvh)] items-stretch justify-end">
          <button
            type="button"
            aria-label={resolvedCloseLabel}
            className="absolute inset-0 touch-none bg-foreground/20"
            onClick={() => onClose?.()}
          />
          <dialog
            open
            aria-label={resolvedPaneLabel}
            className="relative inset-auto m-0 flex h-full max-h-full min-h-0 w-full max-w-md flex-col overflow-hidden border-0 border-l border-border bg-card p-0 pt-[var(--safe-area-top)] pl-[var(--safe-area-left)] pr-[var(--safe-area-right)] text-foreground shadow-2xl sm:max-w-lg sm:pl-0"
          >
            {onClose ? (
              <div className="flex shrink-0 items-center justify-end border-b border-border px-2 py-1.5">
                <button
                  type="button"
                  onClick={onClose}
                  aria-label={resolvedCloseLabel}
                  title={resolvedCloseLabel}
                  className="inline-flex size-10 items-center justify-center rounded-md text-muted-foreground hover:bg-muted hover:text-foreground pointer-coarse:size-11"
                >
                  <X className="size-4" />
                </button>
              </div>
            ) : null}
            <div className="min-h-0 flex-1 overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] pb-[max(0.75rem,var(--safe-area-bottom))]">
              {pane}
            </div>
          </dialog>
        </div>
      ) : null}
    </div>
  );
}
