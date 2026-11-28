import { useState, type ReactNode } from "react";
import { ChevronDown } from "lucide-react";

import { cn } from "@/lib/utils";

/**
 * Progressive-disclosure card built on GMed's native `.t-acc` CSS animation
 * tokens (`index.css`). Completed blocks and technical reference sections
 * collapse to a crisp one-line summary so the active task stands out clearly.
 */
export function WizardCollapsibleCard({
  id,
  testId,
  title,
  badge,
  summary,
  accessory,
  defaultOpen = false,
  open: controlledOpen,
  onOpenChange,
  className,
  children,
}: {
  id?: string;
  testId?: string;
  title: ReactNode;
  badge?: ReactNode;
  summary?: ReactNode;
  accessory?: ReactNode;
  defaultOpen?: boolean;
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  className?: string;
  children: ReactNode;
}) {
  const [uncontrolledOpen, setUncontrolledOpen] = useState(defaultOpen);
  const isOpen = controlledOpen ?? uncontrolledOpen;
  const setOpen = (next: boolean) => {
    if (controlledOpen === undefined) setUncontrolledOpen(next);
    onOpenChange?.(next);
  };

  return (
    <section
      id={id}
      tabIndex={id ? -1 : undefined}
      data-testid={testId}
      data-open={String(isOpen)}
      className={cn(
        "t-acc min-w-0 overflow-hidden rounded-xl border border-border/60 bg-card focus:outline-none",
        className,
      )}
    >
      <div className="flex flex-wrap items-center justify-between gap-2 px-3.5 py-2.5">
        <button
          type="button"
          className="t-acc-head flex min-w-0 flex-1 items-center gap-2 rounded-lg text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          aria-expanded={isOpen}
          onClick={() => setOpen(!isOpen)}
        >
          <span aria-hidden="true" className="size-2 shrink-0 rounded-full bg-orange-500" />
          <span className="min-w-0 text-sm font-semibold text-foreground">{title}</span>
          {badge ? <span className="inline-flex shrink-0 flex-wrap items-center gap-1.5">{badge}</span> : null}
          {!isOpen && summary ? (
            <span className="hidden min-w-0 truncate text-xs text-muted-foreground sm:inline">
              · {summary}
            </span>
          ) : null}
          <span className="t-acc-chevron ml-auto flex size-5 shrink-0 items-center justify-center text-muted-foreground">
            <ChevronDown aria-hidden="true" className="size-4" />
          </span>
        </button>
        {accessory ? (
          <div className="flex shrink-0 flex-wrap items-center gap-1.5">{accessory}</div>
        ) : null}
      </div>
      <div className="t-acc-panel" aria-hidden={!isOpen}>
        <div className="t-acc-panel-inner">
          <div className="space-y-3 border-t border-border/50 px-3.5 py-3">
            {children}
          </div>
        </div>
      </div>
    </section>
  );
}
