import { useCallback, useEffect, useState } from "react";
import { Bell, ChevronRight, LoaderCircle, X } from "lucide-react";

import { clearApiCache } from "@/lib/api";
import { useLang } from "@/lib/i18n";
import { useDebouncedRealtimeSubscription } from "@/lib/realtime";
import { staffHrefIfAllowed } from "@/lib/staff-route-access";
import type { VideoCallLang } from "@/lib/video-call/texts";
import {
  dismissActiveAnnouncement,
  fetchNotificationPanelWorkspace,
  fetchUnreadNotificationCount,
  groupNotificationEntries,
  isAnnouncementDismissible,
  markAllNotificationsRead,
  markNotificationRead,
  notificationHrefForRole,
  useTopbarLabels,
  type ActiveAnnouncement,
  type Notification,
  type NotificationEntry,
} from "@/components/topbar-data";
import { AiMark } from "@/components/ui/ai-mark";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";

import { compactDt, TOPBAR_REALTIME_EVENTS } from "./topbar-shared";

export function NotificationPanel({
  onClose,
  onUnreadChange,
  onOpenHref,
  staffRole,
  staffCapabilities,
  skipAnnouncements = false,
  leadCabinet = false,
  videoCallLang,
}: {
  onClose: () => void;
  onUnreadChange: (n: number) => void;
  onOpenHref: (href: string) => void;
  staffRole: string;
  staffCapabilities: readonly string[] | null;
  skipAnnouncements?: boolean;
  leadCabinet?: boolean;
  videoCallLang?: VideoCallLang;
}) {
  const { localizedNotificationCopy } = useTopbarLabels();
  const { lang, t } = useLang();
  const panelHeading =
    videoCallLang === "en"
      ? "Notifications"
      : videoCallLang === "es"
        ? "Notificaciones"
        : t.topbar_notifications;
  const markAllLabel =
    videoCallLang === "en"
      ? "Mark all read"
      : videoCallLang === "es"
        ? "Marcar todo como leído"
        : t.topbar_mark_all_read;
  const emptyLabel =
    videoCallLang === "en"
      ? "No notifications"
      : videoCallLang === "es"
        ? "No hay notificaciones"
        : t.topbar_no_notifications;
  const loadingLabel =
    videoCallLang === "en"
      ? "Loading…"
      : videoCallLang === "es"
        ? "Cargando…"
        : t.common_loading;
  const [notifs, setNotifs] = useState<Notification[]>([]);
  const [announcements, setAnnouncements] = useState<ActiveAnnouncement[]>([]);
  const [selectedAnnouncement, setSelectedAnnouncement] =
    useState<ActiveAnnouncement | null>(null);
  const [dismissingAnnouncementId, setDismissingAnnouncementId] = useState<
    string | null
  >(null);
  const [announcementActionError, setAnnouncementActionError] = useState(false);
  const [notificationsLoaded, setNotificationsLoaded] = useState(false);

  const loadWorkspace = useCallback(() => {
    fetchNotificationPanelWorkspace({ skipAnnouncements })
      .then((workspace) => {
        setNotifs(Array.isArray(workspace.notifications) ? workspace.notifications : []);
        setAnnouncements(Array.isArray(workspace.announcements) ? workspace.announcements : []);
      })
      .catch(() => undefined)
      .finally(() => setNotificationsLoaded(true));
  }, [skipAnnouncements]);

  useEffect(() => {
    loadWorkspace();
  }, [loadWorkspace]);

  useDebouncedRealtimeSubscription(TOPBAR_REALTIME_EVENTS, (_event, events) => {
    if (!skipAnnouncements && events.some((event) => event.type.startsWith("announcement."))) {
      clearApiCache("/announcements/active");
    }
    if (skipAnnouncements && events.every((event) => event.type.startsWith("announcement."))) {
      return;
    }
    if (events.some((event) => !event.type.startsWith("announcement."))) {
      clearApiCache("/notifications");
    }
    loadWorkspace();
  }, 150);

  const markAll = () => {
    void markAllNotificationsRead()
      .then(() => {
        clearApiCache("/notifications");
        clearApiCache("/notifications/unread-count");
        onUnreadChange(0);
        setNotifs((prev) => prev.map((n) => ({ ...n, is_read: true })));
      })
      .catch(() => undefined);
  };

  const handleOpen = (entry: NotificationEntry) => {
    if (entry.unreadIds.length > 0) {
      const ids = new Set(entry.unreadIds);
      void Promise.all(entry.unreadIds.map((id) => markNotificationRead(id)))
        .then(() => {
          clearApiCache("/notifications");
          clearApiCache("/notifications/unread-count");
          setNotifs((prev) => prev.map((n) => (ids.has(n.id) ? { ...n, is_read: true } : n)));
          return fetchUnreadNotificationCount().then(onUnreadChange);
        })
        .catch(() => undefined);
    }
    const href = notificationHrefForRole(entry.item, staffRole);
    if (href) {
      onOpenHref(staffHrefIfAllowed(staffRole, href, staffCapabilities));
      onClose();
    }
  };

  const dismissAnnouncement = (id: string) => {
    setAnnouncementActionError(false);
    setDismissingAnnouncementId(id);
    void dismissActiveAnnouncement(id)
      .then(() => {
        clearApiCache("/announcements/active");
        setAnnouncements((current) =>
          current.filter((announcement) => announcement.id !== id),
        );
        setSelectedAnnouncement((current) =>
          current?.id === id ? null : current,
        );
      })
      .catch(() => setAnnouncementActionError(true))
      .finally(() => setDismissingAnnouncementId(null));
  };

  return (
    <>
      <button
        type="button"
        aria-label={t.common_close}
        className="fixed inset-0 z-40 cursor-default touch-none border-0 bg-transparent p-0"
        onClick={onClose}
      />
      <div
        role="dialog"
        aria-label={panelHeading}
        className="fixed left-[max(0.75rem,var(--safe-area-left))] right-[max(0.75rem,var(--safe-area-right))] top-[calc(3.5rem+var(--safe-area-top))] z-40 flex max-h-[calc(var(--vvh,100dvh)-4.5rem-var(--safe-area-top)-var(--safe-area-bottom))] flex-col overflow-hidden rounded-xl border border-border bg-background shadow-xl animate-in fade-in slide-in-from-top-2 duration-200 motion-reduce:animate-none sm:left-auto sm:right-[max(1rem,var(--safe-area-right))] sm:top-[calc(3.5rem+var(--safe-area-top))] sm:w-[min(24rem,calc(100vw-2rem-var(--safe-area-left)-var(--safe-area-right)))]"
      >
        <div className="flex shrink-0 items-center justify-between gap-2 border-b border-border px-4 py-2.5 sm:py-3">
          <h3 className="text-sm font-semibold">{panelHeading}</h3>
          <button
            type="button"
            onClick={markAll}
            className="inline-flex min-h-11 items-center rounded-md px-2 text-xs font-medium text-primary hover:bg-muted/60 hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring sm:min-h-0 sm:px-1 pointer-coarse:min-h-11"
          >
            {markAllLabel}
          </button>
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain [-webkit-overflow-scrolling:touch] sm:max-h-96">
          {announcements.length > 0 && (
            <div className="border-b border-border">
              {announcements.map((a) => {
                const colors =
                  a.variant === "warning"
                    ? "bg-amber-500/10 text-amber-800 dark:text-amber-300"
                    : a.variant === "error"
                      ? "bg-red-500/10 text-red-800 dark:text-red-300"
                      : a.variant === "success"
                        ? "bg-green-500/10 text-green-800 dark:text-green-300"
                        : "bg-blue-500/10 text-blue-800 dark:text-blue-300";
                return (
                  <div
                    key={a.id}
                    className={`flex items-start gap-2 px-4 py-2.5 text-xs ${colors}`}
                  >
                    <button
                      type="button"
                      className="min-w-0 flex-1 rounded-sm py-1 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-current"
                      onClick={() => setSelectedAnnouncement(a)}
                      title={t.providers_open}
                    >
                      <span className="block truncate font-semibold">{a.title}</span>
                      <span className="mt-0.5 line-clamp-2 opacity-90">{a.message}</span>
                    </button>
                    {isAnnouncementDismissible(a) ? (
                      <button
                        type="button"
                        className="flex size-10 shrink-0 items-center justify-center rounded-md transition-colors hover:bg-black/10 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-current disabled:opacity-50 motion-reduce:transition-none sm:mt-0.5 sm:size-6 pointer-coarse:size-11"
                        onClick={() => dismissAnnouncement(a.id)}
                        disabled={dismissingAnnouncementId === a.id}
                        title={t.common_dismiss}
                        aria-label={`${t.common_dismiss}: ${a.title}`}
                      >
                        <X aria-hidden="true" className="size-4 sm:size-3.5" />
                      </button>
                    ) : null}
                  </div>
                );
              })}
            </div>
          )}
          {announcementActionError ? (
            <p className="border-b border-border bg-destructive/10 px-4 py-2 text-xs text-destructive">
              {t.topbar_announcement_dismiss_failed}
            </p>
          ) : null}
          {notifs.length === 0 && !notificationsLoaded ? (
            <div
              role="status"
              data-testid="notifications-loading"
              className="flex items-center justify-center gap-2 py-10 text-sm text-muted-foreground"
            >
              <LoaderCircle className="size-4 animate-spin" aria-hidden />
              {loadingLabel}
            </div>
          ) : notifs.length === 0 ? (
            <div className="py-10 text-center text-sm text-muted-foreground">
              {emptyLabel}
            </div>
          ) : (
            groupNotificationEntries(notifs).map((entry) => {
              const n = entry.item;
              const copy = localizedNotificationCopy(n, lang, staffRole, videoCallLang);
              return (
                <button
                  key={n.id}
                  type="button"
                  onClick={() => handleOpen(entry)}
                  className={`flex min-h-11 w-full cursor-pointer gap-3 border-b border-border px-4 py-3 text-left transition-colors last:border-0 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring ${
                    n.is_read
                      ? "opacity-60"
                      : "bg-primary/5 hover:bg-primary/10"
                  }`}
                >
                  {n.kind.startsWith("medication_ai_") ? (
                    <AiMark className="mt-0.5 size-4 text-foreground" />
                  ) : (
                    <Bell aria-hidden="true" className="mt-0.5 size-4 shrink-0 text-muted-foreground" />
                  )}
                  <div className="min-w-0 flex-1">
                    <p className="flex min-w-0 items-center gap-1.5 text-sm font-medium">
                      <span className="truncate">{copy.title}</span>
                      {entry.count > 1 ? (
                        <span className="shrink-0 rounded-full bg-muted px-1.5 text-[10px] font-semibold text-muted-foreground">
                          {entry.count}
                        </span>
                      ) : null}
                    </p>
                    {copy.body && (
                      <p className="text-xs text-muted-foreground truncate">
                        {copy.body}
                      </p>
                    )}
                    <p className="text-[10px] text-muted-foreground mt-1">
                      {compactDt(n.created_at)}
                    </p>
                  </div>
                </button>
              );
            })
          )}
        </div>
        {staffRole === "patient" && !leadCabinet ? (
          <button
            type="button"
            className="flex min-h-11 w-full shrink-0 items-center justify-center gap-1.5 border-t border-border px-4 py-3 text-xs font-medium text-primary transition-colors hover:bg-muted/40 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring sm:min-h-0 pointer-coarse:min-h-11"
            onClick={() => {
              onOpenHref("/notifications");
              onClose();
            }}
          >
            {t.nav_my_notifications}
            <ChevronRight className="size-3.5" />
          </button>
        ) : null}
      </div>
      <Dialog
        open={selectedAnnouncement !== null}
        onOpenChange={(open) => {
          if (!open) setSelectedAnnouncement(null);
        }}
      >
        <DialogContent className="sm:max-w-lg">
          <DialogHeader>
            <DialogTitle>{selectedAnnouncement?.title}</DialogTitle>
            <DialogDescription className="sr-only">
              {t.topbar_notifications}
            </DialogDescription>
          </DialogHeader>
          <p className="whitespace-pre-wrap break-words text-sm leading-6">
            {selectedAnnouncement?.message}
          </p>
          {selectedAnnouncement && isAnnouncementDismissible(selectedAnnouncement) ? (
            <div className="flex justify-end gap-2">
              <button
                type="button"
                className="inline-flex min-h-11 items-center justify-center gap-2 rounded-lg border border-border px-3 text-sm font-medium transition-colors hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring motion-reduce:transition-none sm:min-h-9 pointer-coarse:min-h-11"
                onClick={() => dismissAnnouncement(selectedAnnouncement.id)}
                disabled={dismissingAnnouncementId === selectedAnnouncement.id}
              >
                <X aria-hidden="true" className="size-4" />
                {t.common_dismiss}
              </button>
            </div>
          ) : null}
        </DialogContent>
      </Dialog>
    </>
  );
}
