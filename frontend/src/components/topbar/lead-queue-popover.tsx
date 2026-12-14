import { ChevronRight, LoaderCircle } from "lucide-react";

import type { NewLeadQueueItem } from "@/components/topbar-data";
import { countryNameForDisplay } from "@/components/ui/country-select";
import { cn } from "@/lib/utils";

import { compactDt, initials } from "./topbar-shared";

export type LeadQueueCopy = {
  title: string;
  choose: string;
  oldest: string;
  all: string;
  empty: string;
  failed: string;
};

export function LeadQueuePopover({
  open,
  closing,
  busy,
  error,
  newLeads,
  leadQueue,
  copy,
  closeLabel,
  loadingLabel,
  lang,
  onClose,
  onSelectLead,
  onOpenAllLeads,
}: {
  open: boolean;
  closing: boolean;
  busy: boolean;
  error: boolean;
  newLeads: number;
  leadQueue: NewLeadQueueItem[];
  copy: LeadQueueCopy;
  closeLabel: string;
  loadingLabel: string;
  lang: string;
  onClose: () => void;
  onSelectLead: (leadId: string) => void;
  onOpenAllLeads: () => void;
}) {
  return (
    <div data-overlay-escape-panel="" className="contents">
      <button
        type="button"
        aria-label={closeLabel}
        className="fixed inset-0 z-40 cursor-default touch-none border-0 bg-transparent p-0"
        onClick={onClose}
      />
      <div
        role="dialog"
        aria-label={copy.title}
        data-origin="top-right"
        className={cn(
          "t-dropdown fixed left-[max(0.75rem,var(--safe-area-left))] right-[max(0.75rem,var(--safe-area-right))] top-[calc(3.5rem+var(--safe-area-top))] z-40 flex max-h-[calc(var(--vvh,100dvh)-4.5rem-var(--safe-area-top)-var(--safe-area-bottom))] flex-col overflow-hidden rounded-xl border border-border bg-background shadow-xl sm:left-auto sm:right-[max(1rem,var(--safe-area-right))] sm:top-[calc(3.5rem+var(--safe-area-top))] sm:w-[min(22rem,calc(100vw-2rem-var(--safe-area-left)-var(--safe-area-right)))]",
          open && "is-open",
          closing && "is-closing",
        )}
      >
        <div className="flex shrink-0 items-center justify-between border-b border-border px-4 py-3">
          <div>
            <p className="text-sm font-semibold">{copy.title}</p>
            <p className="text-[11px] text-muted-foreground">{copy.choose}</p>
          </div>
          <span className="rounded-full bg-[var(--brand-soft)] px-2 py-0.5 text-xs font-semibold text-[var(--brand)]">
            {newLeads}
          </span>
        </div>

        {leadQueue.length > 0 ? (
          <button
            type="button"
            className="flex min-h-11 w-full shrink-0 items-center justify-between gap-3 border-b border-border px-4 py-2.5 text-left text-xs font-semibold text-[var(--brand)] transition-colors hover:bg-[var(--brand-soft)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring motion-reduce:transition-none sm:min-h-0 pointer-coarse:min-h-11"
            onClick={() => {
              const lead = leadQueue[0];
              onClose();
              onSelectLead(lead.id);
            }}
          >
            {copy.oldest}
            <ChevronRight aria-hidden="true" className="size-4" />
          </button>
        ) : null}

        <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain [-webkit-overflow-scrolling:touch] sm:max-h-72">
          {busy ? (
            <div className="flex items-center justify-center gap-2 px-4 py-8 text-sm text-muted-foreground">
              <LoaderCircle aria-hidden="true" className="size-4 animate-spin motion-reduce:animate-none" />
              {loadingLabel}
            </div>
          ) : error ? (
            <p className="px-4 py-8 text-center text-sm text-destructive">
              {copy.failed}
            </p>
          ) : leadQueue.length === 0 ? (
            <p className="px-4 py-8 text-center text-sm text-muted-foreground">
              {copy.empty}
            </p>
          ) : (
            leadQueue.map((lead) => {
              const fullName = [lead.first_name, lead.last_name].filter(Boolean).join(" ");
              const country = countryNameForDisplay(lead.country, lang);
              return (
                <button
                  key={lead.id}
                  type="button"
                  className="flex min-h-11 w-full items-center gap-3 border-b border-border px-4 py-3 text-left transition-colors last:border-b-0 hover:bg-muted/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring motion-reduce:transition-none"
                  onClick={() => {
                    onClose();
                    onSelectLead(lead.id);
                  }}
                >
                  <span className="flex size-8 shrink-0 items-center justify-center rounded-full bg-[var(--brand-soft)] text-xs font-semibold text-[var(--brand)]">
                    {initials(fullName)}
                  </span>
                  <span className="min-w-0 flex-1">
                    <span className="block truncate text-sm font-medium">{fullName || "—"}</span>
                    <span className="mt-0.5 flex items-center gap-1.5 text-[11px] text-muted-foreground">
                      {country ? <span>{country}</span> : null}
                      {country ? <span aria-hidden="true">·</span> : null}
                      <span>{compactDt(lead.created_at)}</span>
                    </span>
                  </span>
                  <ChevronRight aria-hidden="true" className="size-4 shrink-0 text-muted-foreground" />
                </button>
              );
            })
          )}
        </div>

        <button
          type="button"
          className="flex min-h-11 w-full shrink-0 items-center justify-center gap-1.5 border-t border-border px-4 py-3 text-xs font-medium text-foreground transition-colors hover:bg-muted/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring motion-reduce:transition-none sm:min-h-0 pointer-coarse:min-h-11"
          onClick={() => {
            onClose();
            onOpenAllLeads();
          }}
        >
          {copy.all}
          <ChevronRight aria-hidden="true" className="size-3.5" />
        </button>
      </div>
    </div>
  );
}
