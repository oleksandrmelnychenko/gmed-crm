import { useRef, type ReactNode } from "react";
import { Popover } from "@base-ui/react/popover";

import { formatAppDateTime, isoToBerlinLocalInput } from "@/lib/app-time-zone";
import { formatUnknownValue, useLang, type Translations } from "@/lib/i18n";
import type { RealtimeConnectionStatus } from "@/lib/realtime";
import { cn } from "@/lib/utils";
import type { ActiveSession } from "@/components/topbar-data";

export const TOPBAR_REALTIME_EVENTS = [
  "notification.created",
  "notification.read",
  "notification.deleted",
  "notifications.read_all",
  "announcement.created",
  "announcement.updated",
  "announcement.deleted",
  "announcement.dismissed",
  "realtime.resync_required",
] as const;

export function initials(name: string) {
  return name
    .split(/\s+/)
    .slice(0, 2)
    .map((w) => w[0]?.toUpperCase() ?? "")
    .join("");
}

export function compactDt(dt: string) {
  return formatAppDateTime(dt) || "—";
}

export function compactTime(dt: string) {
  const berlin = isoToBerlinLocalInput(dt);
  if (berlin) return berlin.slice(11, 16);
  const idx = dt.indexOf("T");
  return idx >= 0 ? dt.slice(idx + 1, idx + 6) : dt.slice(0, 5);
}

export function roleDisplay(role: string, translations: Translations) {
  const labels = translations as unknown as Record<string, string>;
  return labels[`role_${role}`] ?? formatUnknownValue(role, translations);
}

export type RealtimeStatusTranslations = Pick<
  Translations,
  | "topbar_realtime_connected"
  | "topbar_realtime_connecting"
  | "topbar_realtime_reconnecting"
  | "topbar_realtime_disconnected"
>;

export function realtimeStatusLabel(
  status: RealtimeConnectionStatus,
  attempt: number,
  translations: RealtimeStatusTranslations,
) {
  if (status === "connected") {
    return translations.topbar_realtime_connected;
  }
  if (status === "connecting") {
    return translations.topbar_realtime_connecting;
  }
  if (status === "reconnecting") {
    return translations.topbar_realtime_reconnecting.replace(
      "{attempt}",
      String(attempt),
    );
  }
  return translations.topbar_realtime_disconnected;
}

export function realtimeStatusTone(status: RealtimeConnectionStatus) {
  if (status === "connected") return "bg-emerald-500";
  if (status === "disconnected") return "bg-rose-500";
  return "bg-amber-500 animate-pulse motion-reduce:animate-none";
}

export function RealtimeConnectionIndicator({
  status,
  attempt,
  translations,
  open,
  onOpenChange,
  className,
}: {
  status: RealtimeConnectionStatus;
  attempt: number;
  translations: RealtimeStatusTranslations;
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  className?: string;
}) {
  const tone = realtimeStatusTone(status);
  const label = realtimeStatusLabel(status, attempt, translations);

  return (
    <Popover.Root open={open} onOpenChange={onOpenChange}>
      <Popover.Trigger
        aria-label={label}
        title={label}
        className={cn(
          "inline-flex size-10 shrink-0 cursor-pointer items-center justify-center rounded-lg transition-colors hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring data-popup-open:bg-muted motion-reduce:transition-none lg:size-8 pointer-coarse:size-11",
          className,
        )}
      >
        <span
          aria-hidden="true"
          className={cn("size-2.5 rounded-full border border-background shadow-sm", tone)}
        />
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Positioner
          data-overlay-interaction-root=""
          align="end"
          sideOffset={6}
          collisionPadding={12}
          className="isolate z-40"
        >
          <Popover.Popup
            data-overlay-interaction-root=""
            aria-label={label}
            className="max-w-[min(20rem,calc(100vw-1.5rem-var(--safe-area-left)-var(--safe-area-right)))] rounded-lg border border-border bg-card px-3 py-2 text-xs font-medium text-foreground shadow-lg outline-none"
          >
            <div className="flex items-center gap-2">
              <span
                aria-hidden="true"
                className={cn("size-2.5 shrink-0 rounded-full border border-background shadow-sm", tone)}
              />
              <Popover.Description>{label}</Popover.Description>
            </div>
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}

export function TopbarIconButton({
  onClick,
  title,
  portalTouch = false,
  testId,
  ariaExpanded,
  children,
}: {
  onClick: () => void;
  title?: string;
  portalTouch?: boolean;
  testId?: string;
  ariaExpanded?: boolean;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      title={title}
      aria-label={title}
      aria-expanded={ariaExpanded}
      data-testid={testId}
      className={cn(
        "relative flex shrink-0 items-center justify-center rounded-lg text-muted-foreground transition-colors hover:bg-muted hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring motion-reduce:transition-none",
        portalTouch
          ? "size-11 lg:size-8 pointer-coarse:size-11"
          : "size-10 lg:size-8 pointer-coarse:size-11",
      )}
    >
      {children}
    </button>
  );
}

export function OnlineAvatars({
  users,
  onToggle,
}: {
  users: ActiveSession[];
  onToggle: () => void;
}) {
  const { t } = useLang();
  const maxShow = 8;
  const show = users.slice(0, maxShow);
  const overflow = Math.max(0, users.length - maxShow);
  const rootRef = useRef<HTMLButtonElement>(null);

  const setAvatarShifts = (
    activeIndex: number | null,
    phase: "in" | "out",
  ) => {
    const elements = rootRef.current?.querySelectorAll<HTMLElement>(
      "[data-online-avatar]",
    );
    if (!elements) return;

    const easing =
      phase === "out"
        ? "cubic-bezier(0.34, 3.85, 0.64, 1)"
        : "cubic-bezier(0.22, 1, 0.36, 1)";

    elements.forEach((element, index) => {
      element.style.transitionTimingFunction = easing;
      if (activeIndex === null) {
        element.style.setProperty("--avatar-shift", "0px");
        element.style.setProperty("--avatar-scale-active", "1");
        return;
      }

      const distance = Math.abs(index - activeIndex);
      const shift = -4 * Math.pow(0.45, distance);
      element.style.setProperty("--avatar-shift", `${shift.toFixed(3)}px`);
      element.style.setProperty(
        "--avatar-scale-active",
        index === activeIndex ? "1.05" : "1",
      );
    });
  };

  return (
    <button
      ref={rootRef}
      type="button"
      className="flex min-h-8 cursor-pointer items-center rounded-lg px-0.5 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:min-h-11 [&>*+*]:-ml-1.5"
      onClick={onToggle}
      onMouseLeave={() => setAvatarShifts(null, "out")}
      aria-label={t.topbar_online_users}
    >
      {show.map((u, index) => (
        <span
          key={u.user_id}
          data-online-avatar
          aria-hidden="true"
          className="topbar-avatar-hover-item flex size-7 items-center justify-center rounded-full border-2 border-background bg-muted text-[10px] font-medium text-foreground"
          onMouseEnter={() => setAvatarShifts(index, "in")}
        >
          {initials(u.user_name)}
        </span>
      ))}
      {overflow > 0 && (
        <span
          data-online-avatar
          aria-hidden="true"
          className="topbar-avatar-hover-item flex size-7 items-center justify-center rounded-full border-2 border-background bg-muted-foreground text-[10px] font-medium text-background"
          onMouseEnter={() => setAvatarShifts(show.length, "in")}
        >
          +{overflow}
        </span>
      )}
    </button>
  );
}
