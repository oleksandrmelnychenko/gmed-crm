import { ArrowLeftRight, CheckCircle2, LoaderCircle, UsersRound } from "lucide-react";
import type { KeyboardEvent } from "react";

import { StatusChip } from "@/components/ui/status-chip";
import { cn } from "@/lib/utils";

import type { LeadRequest } from "./lead-request-api";
import type { AutosaveFlush } from "./lead-request-parts";
import { actsAsVormund, type LeadRequestText } from "./lead-request-text";

/**
 * Flushes any registered autosave handlers of the current request before
 * switching to another family member's request. Valid edits are persisted,
 * while an incomplete, held, or rejected draft never traps the user on the
 * current request. Returns `false` if no switch should occur (same request or
 * superseded by a newer click).
 */
export async function flushAndSwitchRequest({
  fromLeadId,
  toLeadId,
  flushers,
  isCurrent,
  onSwitch,
}: {
  fromLeadId: string;
  toLeadId: string;
  flushers: Iterable<Pick<AutosaveFlush, "save">>;
  isCurrent: () => boolean;
  onSwitch: (targetLeadId: string) => void;
}): Promise<boolean> {
  if (fromLeadId === toLeadId) return false;
  await Promise.allSettled(Array.from(flushers, (flush) => flush.save()));
  if (!isCurrent()) return false;
  onSwitch(toLeadId);
  return true;
}

function personInitials(name: string): string {
  return (
    name
      .split(/\s+/)
      .filter((part) => /\p{L}/u.test(part))
      .slice(0, 2)
      .map((part) => part.match(/\p{L}/u)?.[0]?.toUpperCase() ?? "")
      .join("") || "?"
  );
}

/** Full display name of the person a lead request belongs to. */
export function requestPersonName(request: Pick<LeadRequest, "personal_data">): string {
  return [request.personal_data.first_name, request.personal_data.last_name]
    .map((part) => part?.trim())
    .filter(Boolean)
    .join(" ");
}

/** Role badge text explaining whether a request is the login's own or for a child / represented person. */
export function requestRoleLabel(
  request: Pick<LeadRequest, "access_kind" | "minor" | "representation">,
  text: LeadRequestText,
): string {
  if (request.access_kind === "guardian") {
    if (!request.minor) return text.requestSwitcher.roleRepresented;
    return actsAsVormund(request)
      ? text.requestSwitcher.roleVormundChild
      : text.requestSwitcher.roleChild;
  }
  return text.requestSwitcher.roleOwn;
}

/** Contextual heading for the multi-request switcher bar. */
export function requestSwitcherHeading(
  requests: readonly Pick<LeadRequest, "access_kind" | "minor" | "representation">[],
  text: LeadRequestText,
): string {
  const hasSelf = requests.some((item) => item.access_kind !== "guardian");
  const hasParentChild = requests.some(
    (item) => item.access_kind === "guardian" && item.minor && !actsAsVormund(item),
  );
  if (hasSelf && hasParentChild) return text.requestSwitcher.headingSelfAndChild;
  if (
    !hasSelf &&
    hasParentChild &&
    requests.every((item) => item.access_kind === "guardian" && item.minor && !actsAsVormund(item))
  ) {
    return text.requestSwitcher.headingChildren;
  }
  return text.requestSwitcher.headingGeneric;
}

/**
 * Prominent 1-click switcher for family / multi-request logins in the Lead Cabinet
 * (e.g. a parent's own request alongside one or more minor children's requests).
 *
 * Preserves `role="tablist"` / `role="tab"` with the person's exact name as
 * accessible `aria-label` while clearly distinguishing own vs child requests.
 */
export function LeadRequestSwitcher({
  requests,
  selectedLeadId,
  switchingToId = null,
  text,
  onSelect,
}: {
  requests: readonly LeadRequest[];
  selectedLeadId: string;
  switchingToId?: string | null;
  text: LeadRequestText;
  onSelect: (leadId: string) => void;
}) {
  if (requests.length <= 1) return null;

  const heading = requestSwitcherHeading(requests, text);

  const onTabKeyDown = (event: KeyboardEvent<HTMLButtonElement>, index: number) => {
    if (event.key !== "ArrowRight" && event.key !== "ArrowLeft" && event.key !== "Home" && event.key !== "End") {
      return;
    }
    event.preventDefault();
    const last = requests.length - 1;
    const nextIndex =
      event.key === "Home"
        ? 0
        : event.key === "End"
          ? last
          : event.key === "ArrowRight"
            ? (index + 1) % requests.length
            : (index - 1 + requests.length) % requests.length;
    const nextRequest = requests[nextIndex];
    if (!nextRequest) return;
    const container = event.currentTarget.parentElement;
    const targetButton = container?.querySelector<HTMLButtonElement>(
      `[data-testid="lead-request-switch-${CSS.escape(nextRequest.lead_id)}"]`,
    );
    targetButton?.focus();
    onSelect(nextRequest.lead_id);
  };

  return (
    <section
      aria-label={heading}
      data-testid="lead-request-switcher"
      className="min-w-0 max-w-full rounded-xl border border-primary/25 bg-primary/[0.04] px-3 py-2.5 shadow-xs sm:px-3.5 sm:py-3"
    >
      <div className="flex min-w-0 flex-wrap items-center gap-2">
        <UsersRound aria-hidden="true" className="size-4 shrink-0 text-primary" />
        <span className="min-w-0 break-words text-[13px] font-semibold leading-snug text-foreground">{heading}</span>
        <StatusChip tone="neutral" className="py-0 text-[11px] leading-5 tabular-nums">
          {requests.length}
        </StatusChip>
      </div>

      <div
        role="tablist"
        aria-label={text.requestFor}
        className="mt-2.5 grid min-w-0 gap-2 sm:grid-cols-2 lg:flex lg:flex-wrap"
      >
        {requests.map((item, index) => {
          const active = item.lead_id === selectedLeadId;
          const switching = switchingToId === item.lead_id;
          const isGuardian = item.access_kind === "guardian";
          const name = requestPersonName(item);
          const roleLabel = requestRoleLabel(item, text);
          const displayName = name || roleLabel;
          return (
            <button
              key={item.lead_id}
              type="button"
              role="tab"
              aria-selected={active}
              aria-label={displayName}
              aria-description={roleLabel}
              data-testid={`lead-request-switch-${item.lead_id}`}
              data-lead-id={item.lead_id}
              onClick={() => onSelect(item.lead_id)}
              onKeyDown={(event) => onTabKeyDown(event, index)}
              className={cn(
                "group flex min-h-14 w-full min-w-0 max-w-full cursor-pointer touch-manipulation items-center gap-2.5 rounded-xl border px-3 py-2.5 text-left transition-[background-color,border-color,box-shadow] duration-150 [-webkit-tap-highlight-color:transparent] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring sm:min-h-12 sm:py-2 lg:w-auto lg:min-w-[15rem]",
                active
                  ? "border-primary bg-card shadow-sm ring-2 ring-primary/20"
                  : "border-border/80 bg-card/90 hover:border-primary/60 hover:bg-card",
              )}
            >
              <span
                aria-hidden="true"
                className={cn(
                  "flex size-8 shrink-0 items-center justify-center rounded-full text-xs font-semibold",
                  active
                    ? "bg-primary text-primary-foreground"
                    : isGuardian
                      ? "bg-sky-100 text-sky-800 dark:bg-sky-950/60 dark:text-sky-200"
                      : "bg-muted text-foreground/80",
                )}
              >
                {personInitials(displayName)}
              </span>

              <span className="min-w-0 flex-1">
                <span className="block truncate text-[13px] font-semibold leading-tight text-foreground">
                  {displayName}
                </span>
                <span className="mt-0.5 inline-flex max-w-full flex-wrap items-center gap-1.5">
                  <span
                    className={cn(
                      "inline-flex max-w-full items-center rounded-full border px-1.5 py-0 text-[10.5px] font-medium leading-4 whitespace-normal",
                      isGuardian
                        ? "border-sky-200 bg-sky-50 text-sky-800 dark:border-sky-900/60 dark:bg-sky-950/40 dark:text-sky-200"
                        : "border-border/60 bg-muted/40 text-muted-foreground",
                    )}
                  >
                    {roleLabel}
                  </span>
                  {item.submitted_at ? (
                    <span className="inline-flex max-w-full items-center rounded-full border border-emerald-200 bg-emerald-50 px-1.5 py-0 text-[10.5px] font-medium leading-4 whitespace-normal text-emerald-800 dark:border-emerald-900/60 dark:bg-emerald-950/40 dark:text-emerald-200">
                      {text.stepSent}
                    </span>
                  ) : null}
                </span>
              </span>

              {active ? (
                <CheckCircle2 aria-hidden="true" className="size-4 shrink-0 text-primary" />
              ) : switching ? (
                <LoaderCircle aria-hidden="true" className="size-4 shrink-0 animate-spin text-primary" />
              ) : (
                <span
                  aria-hidden="true"
                  className="inline-flex shrink-0 items-center gap-1 rounded-md px-1.5 py-0.5 text-[11px] font-medium text-primary/90 transition-colors group-hover:bg-primary/10"
                >
                  <ArrowLeftRight className="size-3" />
                  <span>{text.requestSwitcher.open}</span>
                </span>
              )}
            </button>
          );
        })}
      </div>
    </section>
  );
}
