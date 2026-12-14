import { X } from "lucide-react";

import {
  isAnnouncementDismissible,
  type ActiveAnnouncement,
} from "@/components/topbar-data";
import { cn } from "@/lib/utils";

export function AnnouncementBanner({
  items,
  dismissingId,
  dismissLabel,
  onDismiss,
}: {
  items: ActiveAnnouncement[];
  dismissingId: string | null;
  dismissLabel: string;
  onDismiss: (id: string) => void;
}) {
  if (items.length === 0) return null;

  return (
    <div data-testid="announcement-banner" className="shrink-0 border-b border-border">
      {items.map((announcement) => (
        <div
          key={announcement.id}
          role={announcement.variant === "error" ? "alert" : "status"}
          className={cn(
            "flex items-start gap-2 py-2 pl-[max(0.75rem,var(--safe-area-left))] pr-[max(0.75rem,var(--safe-area-right))] text-xs sm:pl-[max(1rem,var(--safe-area-left))] sm:pr-[max(1rem,var(--safe-area-right))]",
            announcement.variant === "error"
              ? "bg-red-500/10 text-red-800 dark:text-red-300"
              : "bg-amber-500/10 text-amber-800 dark:text-amber-300",
          )}
        >
          <p className="line-clamp-3 min-w-0 flex-1 break-words">
            <span className="font-semibold">{announcement.title}</span>
            <span className="mx-1.5" aria-hidden="true">·</span>
            {announcement.message}
          </p>
          {isAnnouncementDismissible(announcement) ? (
            <button
              type="button"
              className="flex size-10 shrink-0 items-center justify-center rounded-md transition-colors hover:bg-black/10 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-current disabled:opacity-50 motion-reduce:transition-none sm:size-6 pointer-coarse:size-11"
              onClick={() => onDismiss(announcement.id)}
              disabled={dismissingId === announcement.id}
              title={dismissLabel}
              aria-label={`${dismissLabel}: ${announcement.title}`}
            >
              <X aria-hidden="true" className="size-4 sm:size-3.5" />
            </button>
          ) : null}
        </div>
      ))}
    </div>
  );
}
