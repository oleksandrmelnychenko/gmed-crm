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

// The top bar shows `#topbar-page-slot` from Tailwind `lg` up; below it the
// in-page title is the visible one.
const TOPBAR_TITLE_QUERY = "(min-width: 1024px)";
// Room the top-bar copy needs besides its actions: a readable (truncated)
// title, the gap and the copy's padding and border.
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
  // Lazy init covers client-side navigations (slot already in DOM); the
  // layout effect covers the very first app render where the shell commits
  // together with the page. One-time DOM sync for the portal target. It runs
  // before paint: a passive effect let the in-page actions show for a frame
  // on desktop and then hid them, so a click aimed at them could land on the
  // copy that was about to disappear.
  const [topbarSlot, setTopbarSlot] = useState<HTMLElement | null>(() =>
    typeof document === "undefined" ? null : document.getElementById("topbar-page-slot"),
  );
  const topbarTitleShown = useSyncExternalStore(
    subscribeTopbarTitleQuery,
    topbarTitleQueryMatches,
    () => false,
  );
  // Whether the actions fit next to the title in the top bar. When they do
  // not, they stay in the page (wrapping there) instead of being drawn over
  // the bell and the language switch (QA 2026-10-11, patient dashboard).
  const [actionsFitTopbar, setActionsFitTopbar] = useState(true);
  const topbarActionsRef = useRef<HTMLDivElement>(null);
  const hasActions = Boolean(actions);

  useLayoutEffect(() => {
    setTopbarSlot(document.getElementById("topbar-page-slot"));
  }, []);

  useLayoutEffect(() => {
    const actionsElement = topbarActionsRef.current;
    if (!topbarSlot || !hasActions || !actionsElement) return;
    // The slot takes the bar's free width whatever it holds, and the hidden
    // actions keep their natural width (`w-max`, out of flow): the check
    // cannot flip its own result.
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

  // Exactly one <h1> in the DOM: the copy the current viewport shows.
  const topbarOwnsHeading = !portal && Boolean(topbarSlot) && topbarTitleShown;
  const InPageTitle = topbarOwnsHeading ? "div" : "h1";
  const TopbarTitle = topbarOwnsHeading ? "h1" : "div";
  const actionsInTopbar = hasActions && actionsFitTopbar;
  // A truncated title can still be read in full on hover (QA C-7).
  const titleText = typeof title === "string" || typeof title === "number" ? String(title) : undefined;
  // The portal shows no page title: the menu names the page (owner 2026-11-28).
  // The heading stays for screen readers and the browser's outline.
  const inPageActions = Boolean(actions) && !(portal && topbarTitleShown && topbarSlot && actionsInTopbar);

  return (
    <>
      <div
        className={cn(
          "flex flex-col items-stretch gap-3 lg:flex-row lg:flex-wrap lg:items-start lg:justify-between",
          !portal && topbarSlot && (actionsInTopbar || !hasActions) && "lg:hidden",
          !portal && topbarSlot && hasActions && !actionsFitTopbar && "lg:justify-end",
          portal && !inPageActions && !pageAction && "lg:sr-only",
        )}
      >
        <div className={cn("min-w-0", pageAction && "flex w-full flex-wrap items-center justify-between gap-2", !portal && topbarSlot && "lg:hidden")}>
          <InPageTitle className={cn("min-w-0 line-clamp-2 break-words text-lg font-semibold leading-snug tracking-tight text-foreground lg:truncate", portal && "lg:sr-only")} title={titleText}>{title}</InPageTitle>
          {pageAction ? (
            <div className="flex min-w-0 max-w-full flex-wrap items-center gap-2 max-lg:[&>*]:min-w-0 max-lg:[&_:is(button,a)]:min-h-11 max-lg:[&_:is(button,a)]:h-auto max-lg:[&_:is(button,a)]:whitespace-normal max-lg:[&_:is(button,a)]:py-2 max-lg:[&_:is(button,a)]:text-center">
              {pageAction}
            </div>
          ) : null}
        </div>
        {inPageActions ? (
          <div className="grid w-full grid-cols-2 items-center gap-2 max-[380px]:grid-cols-1 lg:flex lg:w-auto lg:flex-wrap max-lg:[&>*]:min-w-0 max-lg:[&>[data-slot=badge]]:col-span-full max-lg:[&>[data-slot=badge]]:h-auto max-lg:[&>[data-slot=badge]]:min-h-6 max-lg:[&>[data-slot=badge]]:w-full max-lg:[&>[data-slot=badge]]:whitespace-normal max-lg:[&>button:only-child]:col-span-full max-lg:[&>a:only-child]:col-span-full max-lg:[&_:is(button,a)]:min-h-11 max-lg:[&>:is(button,a)]:h-auto max-lg:[&>:is(button,a)]:whitespace-normal max-lg:[&>:is(button,a)]:py-2 max-lg:[&>:is(button,a)]:text-center">{actions}</div>
        ) : null}
      </div>
      {topbarSlot && (!portal || hasActions)
        ? createPortal(
            <div
              className={cn(
                "relative flex h-9 w-fit max-w-full min-w-0 items-center",
                !portal && "gap-3 rounded-lg border border-border/50 bg-muted/25 px-2.5",
                // The hidden actions are only measured; they must not widen the bar.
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
