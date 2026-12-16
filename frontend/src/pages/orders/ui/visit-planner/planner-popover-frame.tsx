import type { ReactNode } from "react";
import { Popover } from "@base-ui/react/popover";
import { X } from "lucide-react";

import { cn } from "@/lib/utils";
import { ROW_PX, topOf } from "./types";

export const POPOVER_SHELL_BASE =
  "w-auto max-w-[min(22rem,calc(100vw-1rem-var(--safe-area-left)-var(--safe-area-right)))] flex flex-col overflow-hidden rounded-xl border border-border bg-card text-[13px] shadow-xl";

export type PlannerPopoverFrameProps = {
  testId: string;
  className: string;
  isMobile: boolean;
  popoverInHeader: boolean;
  popoverAnchorStart: number | null;
  popoverStart: number;
  popoverAnchor: HTMLElement | null;
  dayIndex: number;
  dayCount: number;
  bindPopover: (element: HTMLDivElement | null) => void;
  bindPopoverAnchor: (element: HTMLElement | null) => void;
  keepPopoverOpen: () => void;
  onClose: () => void;
  lang: string;
  header: ReactNode;
  footer?: ReactNode;
  children: ReactNode;
};

export function PlannerPopoverFrame({
  testId,
  className,
  isMobile,
  popoverInHeader,
  popoverAnchorStart,
  popoverStart,
  popoverAnchor,
  dayIndex,
  dayCount,
  bindPopover,
  bindPopoverAnchor,
  keepPopoverOpen,
  onClose,
  lang,
  header,
  footer,
  children,
}: PlannerPopoverFrameProps) {
  const content = (
    <>
      <div className="flex shrink-0 items-start gap-2 border-b border-border/70 px-3 py-2.5">
        <div className="min-w-0 flex-1">{header}</div>
        <button
          type="button"
          aria-label={lang === "de" ? "Schließen" : "Закрыть"}
          onClick={onClose}
          className="-mr-1 inline-flex size-7 shrink-0 items-center justify-center rounded-md text-muted-foreground hover:bg-muted hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:size-11"
        >
          <X aria-hidden="true" className="size-4" />
        </button>
      </div>
      <div className="min-h-0 flex-1 space-y-3 overflow-y-auto overscroll-contain p-3 [-webkit-overflow-scrolling:touch]">
        {children}
      </div>
      {footer ? <div className="shrink-0 border-t border-border/70 px-3 py-2.5">{footer}</div> : null}
    </>
  );
  const anchor = popoverInHeader ? null : (
    <div
      ref={bindPopoverAnchor}
      aria-hidden="true"
      className="pointer-events-none absolute inset-x-0"
      style={{ top: topOf(popoverAnchorStart ?? popoverStart), height: ROW_PX }}
    />
  );

  if (isMobile) {
    return (
      <>
        {anchor}
        <div
          aria-hidden="true"
          className="fixed inset-0 z-40 bg-black/30 touch-none"
          onClick={onClose}
        />
        <div
          data-testid={testId}
          ref={bindPopover}
          className={cn(
            className,
            "fixed inset-x-2 left-[max(0.5rem,var(--safe-area-left))] right-[max(0.5rem,var(--safe-area-right))] bottom-[max(0.75rem,var(--safe-area-bottom))] top-auto z-50 mx-auto max-h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))]",
          )}
        >
          {content}
        </div>
      </>
    );
  }

  return (
    <>
      {anchor}
      {popoverAnchor ? (
        <Popover.Root open modal={false} onOpenChange={keepPopoverOpen}>
          <Popover.Portal>
            <Popover.Positioner
              data-overlay-interaction-root=""
              anchor={popoverAnchor}
              side={dayIndex < Math.ceil(dayCount / 2) ? "right" : "left"}
              align="start"
              sideOffset={6}
              collisionPadding={{ top: 56, right: 12, bottom: 12, left: 12 }}
              className="isolate z-[300]"
            >
              <Popover.Popup
                data-overlay-interaction-root=""
                data-testid={testId}
                ref={bindPopover}
                initialFocus={false}
                finalFocus={false}
                className={cn(
                  className,
                  "max-h-[var(--available-height)] outline-none",
                )}
              >
                {content}
              </Popover.Popup>
            </Popover.Positioner>
          </Popover.Portal>
        </Popover.Root>
      ) : null}
    </>
  );
}
