import { useLayoutEffect, useRef, useState, useSyncExternalStore, type ReactNode } from "react";
import { createPortal } from "react-dom";

import { useOptionalAuthUser } from "@/lib/auth";
import { cn } from "@/lib/utils";

type PageHeaderProps = {
  title: ReactNode;
  description?: ReactNode;
  actions?: ReactNode;
  pageAction?: ReactNode;
};

const TOPBAR_TITLE_QUERY = "(min-width: 1024px)";
const TOPBAR_MIN_TITLE_WIDTH = 120;
const TOPBAR_COPY_CHROME_WIDTH = 34;

function subscribeTopbarTitleQuery(onChange: () => void) {
  const query = typeof window === "undefined" ? undefined : window.matchMedia?.(TOPBAR_TITLE_QUERY);
  query?.addEventListener?.("change", onChange);
  return () => query?.removeEventListener?.("change", onChange);
}

function topbarTitleQueryMatches() {
  return typeof window !== "undefined" && Boolean(window.matchMedia?.(TOPBAR_TITLE_QUERY).matches);
}

export function PageHeader({ title, actions, pageAction }: PageHeaderProps) {
  const portal = useOptionalAuthUser()?.role === "patient";
  const [topbarSlot, setTopbarSlot] = useState<HTMLElement | null>(() =>
    typeof document === "undefined" ? null : document.getElementById("topbar-page-slot"),
  );
  const topbarTitleShown = useSyncExternalStore(
    subscribeTopbarTitleQuery,
    topbarTitleQueryMatches,
    () => false,
  );
  const [actionsFitTopbar, setActionsFitTopbar] = useState(true);
  const topbarActionsRef = useRef<HTMLDivElement>(null);
  const hasActions = Boolean(actions);

  useLayoutEffect(() => {
    setTopbarSlot(document.getElementById("topbar-page-slot"));
  }, []);

  useLayoutEffect(() => {
    const actionsElement = topbarActionsRef.current;
    if (!topbarSlot || !hasActions || !actionsElement) return;
    const measure = () => {
      const needed = actionsElement.scrollWidth + (portal ? 0 : TOPBAR_MIN_TITLE_WIDTH + TOPBAR_COPY_CHROME_WIDTH);
      setActionsFitTopbar(needed <= topbarSlot.clientWidth);
    };
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(topbarSlot);
    observer.observe(actionsElement);
    return () => observer.disconnect();
  }, [hasActions, portal, topbarSlot]);

  const topbarOwnsHeading = !portal && Boolean(topbarSlot) && topbarTitleShown;
  const InPageTitle = topbarOwnsHeading ? "div" : "h1";
  const TopbarTitle = topbarOwnsHeading ? "h1" : "div";
  const actionsInTopbar = hasActions && actionsFitTopbar;
  const titleText = typeof title === "string" || typeof title === "number" ? String(title) : undefined;
  const inPageActions = Boolean(actions) && !(portal && topbarTitleShown && topbarSlot && actionsInTopbar);

  return (
    <>
      <div
        className={cn(
          "flex flex-col items-stretch lg:flex-row lg:flex-wrap lg:items-start lg:justify-between",
          portal ? "gap-0" : "gap-3",
          !portal && topbarSlot && (actionsInTopbar || !hasActions) && "lg:hidden",
          !portal && topbarSlot && hasActions && !actionsFitTopbar && "lg:justify-end",
          portal && !inPageActions && !pageAction && "lg:sr-only",
        )}
      >
        <div className={cn("min-w-0", pageAction && "flex w-full flex-wrap items-center justify-between gap-2", !portal && topbarSlot && "lg:hidden")}>
          <InPageTitle className={cn("min-w-0 line-clamp-2 break-words text-lg font-semibold leading-snug tracking-tight text-foreground lg:truncate", portal && "sr-only")} title={titleText}>{title}</InPageTitle>
          {pageAction ? (
            <div className="flex min-w-0 max-w-full flex-wrap items-center gap-2 max-lg:[&>*]:min-w-0 max-lg:[&_:is(button,a)]:min-h-11 max-lg:[&_:is(button,a)]:h-auto max-lg:[&_:is(button,a)]:whitespace-normal max-lg:[&_:is(button,a)]:py-2 max-lg:[&_:is(button,a)]:text-center">
              {pageAction}
            </div>
          ) : null}
        </div>
        {inPageActions ? (
          <div className={portal ? "flex w-full flex-wrap items-center gap-1.5 lg:w-auto lg:gap-2 max-lg:[&_:is(button,a)]:h-8 max-lg:[&_:is(button,a)]:px-2.5 max-lg:[&_:is(button,a)]:text-xs" : "grid w-full grid-cols-2 items-center gap-2 max-[380px]:grid-cols-1 lg:flex lg:w-auto lg:flex-wrap max-lg:[&>*]:min-w-0 max-lg:[&>[data-slot=badge]]:col-span-full max-lg:[&>[data-slot=badge]]:h-auto max-lg:[&>[data-slot=badge]]:min-h-6 max-lg:[&>[data-slot=badge]]:w-full max-lg:[&>[data-slot=badge]]:whitespace-normal max-lg:[&>button:only-child]:col-span-full max-lg:[&>a:only-child]:col-span-full max-lg:[&_:is(button,a)]:min-h-11 max-lg:[&>:is(button,a)]:h-auto max-lg:[&>:is(button,a)]:whitespace-normal max-lg:[&>:is(button,a)]:py-2 max-lg:[&>:is(button,a)]:text-center"}>{actions}</div>
        ) : null}
      </div>
      {topbarSlot && (!portal || hasActions)
        ? createPortal(
            <div
              className={cn(
                "relative flex h-9 w-fit max-w-full min-w-0 items-center",
                !portal && "gap-3 rounded-lg border border-border/50 bg-muted/25 px-2.5",
                hasActions && !actionsInTopbar && "overflow-hidden",
              )}
            >
              {!portal && <TopbarTitle className="min-w-0 truncate text-[15px] font-medium tracking-tight text-foreground" title={titleText}>
                {title}
              </TopbarTitle>}
              {actions ? (
                <div
                  ref={topbarActionsRef}
                  aria-hidden={actionsInTopbar ? undefined : true}
                  inert={!actionsInTopbar}
                  className={cn(
                    "flex w-max shrink-0 items-center gap-2 [&_:is(button,a,select)]:h-7 [&_:is(button,a,select)]:rounded-md [&_:is(button,a,select)]:text-xs [&_:is(button,a)]:px-2.5 [&_:is(button,a)_svg]:size-3.5 [&_select]:py-0",
                    !actionsInTopbar && "pointer-events-none invisible absolute left-0 top-0",
                  )}
                >
                  {actions}
                </div>
              ) : null}
            </div>,
            topbarSlot,
          )
        : null}
    </>
  );
}
