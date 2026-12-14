import type { ReactNode } from "react";
import { Popover } from "@base-ui/react/popover";

import { cn } from "@/lib/utils";
import { ROW_PX, topOf } from "./types";

export const POPOVER_SHELL_BASE =
  "w-auto max-w-[min(22rem,calc(100vw-1rem-var(--safe-area-left)-var(--safe-area-right)))] space-y-2 rounded-xl border border-border bg-card p-3 text-[13px] shadow-xl";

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
  children,
}: PlannerPopoverFrameProps) {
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
            "fixed inset-x-2 left-[max(0.5rem,var(--safe-area-left))] right-[max(0.5rem,var(--safe-area-right))] bottom-[max(0.75rem,var(--safe-area-bottom))] top-auto z-50 mx-auto max-h-[calc(var(--vvh,100dvh)-2rem-var(--safe-area-top)-var(--safe-area-bottom))] overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] pb-[max(0.75rem,var(--safe-area-bottom))]",
          )}
        >
          {children}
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
              collisionPadding={12}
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
                  "max-h-[var(--available-height)] overflow-y-auto overscroll-contain outline-none",
                )}
              >
                {children}
              </Popover.Popup>
            </Popover.Positioner>
          </Popover.Portal>
        </Popover.Root>
      ) : null}
    </>
  );
}
