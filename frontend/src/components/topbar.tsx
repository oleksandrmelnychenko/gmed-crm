import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import { useLocation, useNavigate } from "react-router-dom";
import { Popover } from "@base-ui/react/popover";
import {
  Bell,
  ChevronRight,
  Globe,
  Info,
  Menu,
  MoreHorizontal,
  Palette,
  PanelLeft,
  Paperclip,
  X,
  Send,
  MessageSquare,
  LoaderCircle,
  Search,
  UserRoundPlus,
  Users,
} from "lucide-react";
import { useAuth } from "@/lib/auth";
import { apiFetch, clearApiCache } from "@/lib/api";
import { useNavState } from "@/lib/nav-state";
import { canAccessStaffRoute, isLeadPortalUser, staffHrefIfAllowed } from "@/lib/staff-route-access";
import { useLeadCabinetLang } from "@/pages/patient-lead/lead-cabinet-language";
import { leadShellText } from "@/pages/patient-lead/lead-shell-text";
import { useNewLeadCounter } from "@/lib/use-nav-counters";
import { useAppearanceTheme } from "@/lib/use-appearance-theme";
import { cn } from "@/lib/utils";
import { formatUnknownValue, useLang, type Translations } from "@/lib/i18n";
import {
  persistPortalLanguage,
  PORTAL_LANGUAGE_LABELS,
  PORTAL_LANGUAGES,
  portalText,
  usePortalLang,
  type PortalLang,
} from "@/lib/portal-i18n";
import { formatCount, type PluralWords } from "@/lib/i18n/plural";
import { formatAppDateTime, isoToBerlinLocalInput } from "@/lib/app-time-zone";
import {
  useDebouncedRealtimeSubscription,
  useRealtimeConnectionStatus,
  useRealtimeSubscription,
  type RealtimeConnectionStatus,
} from "@/lib/realtime";
import {
  bannerAnnouncements,
  fetchActiveAnnouncements,
  fetchNotificationPanelWorkspace,
  groupNotificationEntries,
  readSeenAnnouncementIds,
  unseenAnnouncementCount,
  writeSeenAnnouncementIds,
  fetchTopbarChatMessages,
  fetchTopbarPresence,
  fetchUnreadNotificationCount,
  markAllNotificationsRead,
  markNotificationRead,
  markTopbarChatRead,
  notificationHrefForRole,
  sendTopbarChatMessage,
  type ActiveAnnouncement,
  type ActiveSession,
  type ChatMessage,
  type Notification,
  type NotificationEntry,
  dismissActiveAnnouncement,
  fetchNewLeadQueue,
  isAnnouncementDismissible,
  type NewLeadQueueItem,
  useTopbarLabels,
} from "@/components/topbar-data";
import { GmedWordmark } from "@/components/gmed-wordmark";
import {
  BUILD_RELEASE_CHANNEL_LABEL,
  BuildReleaseWidget,
  buildReleaseDialogTitle,
} from "@/components/build-release-widget";
import { APPEARANCE_MENU_TEXT, AppearanceMenu } from "@/components/appearance-menu";
import { BirthdaysHeaderPill } from "@/components/birthdays-header-pill";
import { openCommandPalette } from "@/components/command-palette";
import { PortalRequestsHeaderPill } from "@/components/portal-requests-header-pill";
import { VideoCallHeaderPanel } from "@/components/video-call/video-call-header-panel";
import { AiMark } from "@/components/ui/ai-mark";
import { OverflowMenu } from "@/components/ui/overflow-menu";
import { countryNameForDisplay } from "@/components/ui/country-select";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";

/** «1 новый лид», «2 новых лида», «5 новых лидов» (release QA E F-2). */
const NEW_LEAD_WORDS: PluralWords = {
  ru: ["новый лид", "новых лида", "новых лидов"],
  de: ["neuer Lead", "neue Leads"],
};

const TOPBAR_REALTIME_EVENTS = [
  "notification.created",
  "notification.read",
  "notification.deleted",
  "notifications.read_all",
  "announcement.created",
  "announcement.updated",
  "announcement.deleted",
  // Hidden in another tab or the bell panel: the banner and count follow.
  "announcement.dismissed",
  "realtime.resync_required",
] as const;

function initials(name: string) {
  return name
    .split(/\s+/)
    .slice(0, 2)
    .map((w) => w[0]?.toUpperCase() ?? "")
    .join("");
}

function compactDt(dt: string) {
  return formatAppDateTime(dt) || "—";
}

function compactTime(dt: string) {
  // Message timestamps are UTC instants; show the German wall-clock time.
  const berlin = isoToBerlinLocalInput(dt);
  if (berlin) return berlin.slice(11, 16);
  const idx = dt.indexOf("T");
  return idx >= 0 ? dt.slice(idx + 1, idx + 6) : dt.slice(0, 5);
}

function roleDisplay(role: string, translations: Translations) {
  const labels = translations as unknown as Record<string, string>;
  return labels[`role_${role}`] ?? formatUnknownValue(role, translations);
}

type RealtimeStatusTranslations = Pick<
  Translations,
  | "topbar_realtime_connected"
  | "topbar_realtime_connecting"
  | "topbar_realtime_reconnecting"
  | "topbar_realtime_disconnected"
>;

function realtimeStatusLabel(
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

function realtimeStatusTone(status: RealtimeConnectionStatus) {
  if (status === "connected") return "bg-emerald-500";
  if (status === "disconnected") return "bg-rose-500";
  return "bg-amber-500 animate-pulse motion-reduce:animate-none";
}

function RealtimeConnectionIndicator({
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

export function Topbar() {
  const { user, refreshUser } = useAuth();
  const location = useLocation();
  const navigate = useNavigate();
  const { lang, setLang, t } = useLang();
  const { portalLang, setPortalLang } = usePortalLang();
  const { collapsed: navCollapsed, compactViewport, toggle: toggleNav } = useNavState();
  const { theme } = useAppearanceTheme();
  const realtimeConnection = useRealtimeConnectionStatus();
  const navDrawerOpen = compactViewport && !navCollapsed;
  const [unread, setUnread] = useState(0);
  const [onlineUsers, setOnlineUsers] = useState<ActiveSession[]>([]);
  const isPatientPortal = user?.role === "patient";
  // The lead cabinet has no notifications (owner decision 2026-10-03).
  const leadCabinet = isLeadPortalUser(user);
  // The lead cabinet speaks DE, EN, UA and RU; its shell follows (QA 2026-10-24, A-7).
  const cabinetLang = useLeadCabinetLang(user, lang);
  const leadShell = leadCabinet ? leadShellText(cabinetLang) : null;
  const portalShellCopy = portalText(portalLang, {
    de: {
      portalName: t.portal_dashboard_patient_portal,
      menu: "Menü",
      toggleSidebar: t.ui_toggle_sidebar,
      notifications: t.topbar_notifications,
      languageSwitcher: "Sprache wählen",
    },
    ru: {
      portalName: t.portal_dashboard_patient_portal,
      menu: "Меню",
      toggleSidebar: t.ui_toggle_sidebar,
      notifications: t.topbar_notifications,
      languageSwitcher: "Выбрать язык",
    },
    en: {
      portalName: "Patient Portal",
      menu: "Menu",
      toggleSidebar: "Toggle menu",
      notifications: "Notifications",
      languageSwitcher: "Select language",
    },
    es: {
      portalName: "Portal del paciente",
      menu: "Menú",
      toggleSidebar: "Mostrar u ocultar menú",
      notifications: "Notificaciones",
      languageSwitcher: "Seleccionar idioma",
    },
  });
  const portalName = leadShell?.portalName ?? portalShellCopy.portalName;
  // Notifications need no order tariff (owner decision 9, 2026-11-13); only
  // the lead cabinet has none.
  const notificationsLocked = leadCabinet;
  const showLeadShortcut = Boolean(
    user && !isPatientPortal && canAccessStaffRoute(user.role, "/leads", user.capabilities),
  );
  const newLeads = useNewLeadCounter(showLeadShortcut);
  const [leadShortcutBusy, setLeadShortcutBusy] = useState(false);
  const [leadQueueMounted, setLeadQueueMounted] = useState(false);
  const [leadQueueOpen, setLeadQueueOpen] = useState(false);
  const [leadQueueClosing, setLeadQueueClosing] = useState(false);
  const [leadQueue, setLeadQueue] = useState<NewLeadQueueItem[]>([]);
  const [leadQueueError, setLeadQueueError] = useState(false);
  const leadQueueCloseTimer = useRef<number | null>(null);
  const canOpenLeadWizard = user?.role === "ceo" || user?.role === "patient_manager";
  const leadQueueCopy = lang === "de"
    ? {
        title: "Neue Leads",
        choose: "Lead auswählen",
        oldest: "Ältesten öffnen",
        all: "Alle Leads",
        empty: "Keine neuen Leads",
        failed: "Lead-Liste konnte nicht geladen werden.",
      }
    : {
        title: "Новые лиды",
        choose: "Выберите лида",
        oldest: "Открыть самого раннего",
        all: "Все лиды",
        empty: "Новых лидов нет",
        failed: "Не удалось загрузить список лидов.",
      };
  const leadShortcutTitle = newLeads > 0
    ? lang === "de"
      ? `${formatCount("de", newLeads, NEW_LEAD_WORDS)}. Lead auswählen`
      : `${formatCount("ru", newLeads, NEW_LEAD_WORDS)}. Выбрать лида`
    : t.leads_title;
  const onlineUsersWithSelf =
    !isPatientPortal && user
      ? [
          {
            user_id: user.id,
            user_name: user.name,
            user_email: user.email,
            role: user.role,
          },
          ...onlineUsers.filter((onlineUser) => onlineUser.user_id !== user.id),
        ]
      : onlineUsers;
  const showAppointmentsBadge =
    !isPatientPortal && location.pathname.startsWith("/appointments");

  const requestAppointmentsRefresh = () => {
    window.dispatchEvent(new CustomEvent("appointments:refresh-request"));
  };

  const requestAppointmentCreate = () => {
    window.dispatchEvent(new CustomEvent("appointments:create-request"));
  };
  void showAppointmentsBadge;
  void requestAppointmentsRefresh;
  void requestAppointmentCreate;

  // Panels
  const [notifOpen, setNotifOpen] = useState(false);
  const [usersOpen, setUsersOpen] = useState(false);
  const [releaseOpen, setReleaseOpen] = useState(false);
  const [appearanceOpen, setAppearanceOpen] = useState(false);
  const [realtimeOpen, setRealtimeOpen] = useState(false);

  // Active announcements: an unseen one raises the bell count, a warning or
  // error one also stays in a banner under the bar (QA 2026-11-12 system-A S3-3).
  const [announcements, setAnnouncements] = useState<ActiveAnnouncement[]>([]);
  const [seenAnnouncementIds, setSeenAnnouncementIds] = useState<string[]>([]);
  const [bannerDismissingId, setBannerDismissingId] = useState<string | null>(null);
  const userId = user?.id;
  useEffect(() => {
    setSeenAnnouncementIds(readSeenAnnouncementIds(userId));
  }, [userId]);
  const loadAnnouncements = useCallback(() => {
    if (notificationsLocked) {
      setAnnouncements([]);
      return;
    }
    void fetchActiveAnnouncements()
      // A partial or unexpected answer must never take the shell down.
      .then((items) => setAnnouncements(Array.isArray(items) ? items : []))
      .catch(() => undefined);
  }, [notificationsLocked]);
  useEffect(() => {
    loadAnnouncements();
    const timer = window.setInterval(loadAnnouncements, 60_000);
    return () => window.clearInterval(timer);
  }, [loadAnnouncements]);
  // Opening the bell shows every active announcement: they stop counting.
  useEffect(() => {
    if (!notifOpen || announcements.length === 0) return;
    const ids = announcements.map((announcement) => announcement.id);
    if (unseenAnnouncementCount(announcements, seenAnnouncementIds) === 0) return;
    setSeenAnnouncementIds(ids);
    writeSeenAnnouncementIds(userId, ids);
  }, [announcements, notifOpen, seenAnnouncementIds, userId]);
  const bellCount = notificationsLocked
    ? 0
    : unread + unseenAnnouncementCount(announcements, seenAnnouncementIds);
  const bannerItems = notificationsLocked ? [] : bannerAnnouncements(announcements);
  const dismissBannerAnnouncement = (id: string) => {
    setBannerDismissingId(id);
    void dismissActiveAnnouncement(id)
      .then(() => {
        clearApiCache("/announcements/active");
        setAnnouncements((current) => current.filter((announcement) => announcement.id !== id));
      })
      .catch(() => undefined)
      .finally(() => setBannerDismissingId(null));
  };

  const openLead = useCallback((leadId: string) => {
    const query = new URLSearchParams({ lead: leadId });
    if (canOpenLeadWizard) query.set("view", "wizard");
    navigate(`/leads?${query.toString()}`);
  }, [canOpenLeadWizard, navigate]);

  const closeLeadQueue = useCallback(() => {
    setLeadQueueOpen(false);
    setLeadQueueClosing(true);
    if (leadQueueCloseTimer.current !== null) {
      window.clearTimeout(leadQueueCloseTimer.current);
    }
    const configuredDuration = Number.parseFloat(
      getComputedStyle(document.documentElement).getPropertyValue("--dropdown-close-dur"),
    );
    leadQueueCloseTimer.current = window.setTimeout(() => {
      setLeadQueueMounted(false);
      setLeadQueueClosing(false);
      leadQueueCloseTimer.current = null;
    }, Number.isFinite(configuredDuration) ? configuredDuration : 150);
  }, []);

  const showLeadQueue = useCallback(() => {
    if (leadQueueCloseTimer.current !== null) {
      window.clearTimeout(leadQueueCloseTimer.current);
      leadQueueCloseTimer.current = null;
    }
    setLeadQueueMounted(true);
    setLeadQueueClosing(false);
    window.requestAnimationFrame(() => setLeadQueueOpen(true));
    setLeadShortcutBusy(true);
    setLeadQueueError(false);
    void fetchNewLeadQueue()
      .then(setLeadQueue)
      .catch(() => {
        setLeadQueue([]);
        setLeadQueueError(true);
      })
      .finally(() => setLeadShortcutBusy(false));
  }, []);

  useEffect(() => () => {
    if (leadQueueCloseTimer.current !== null) {
      window.clearTimeout(leadQueueCloseTimer.current);
    }
  }, []);

  useEffect(() => {
    if (!notifOpen && !usersOpen && !leadQueueMounted) return;

    const closePanelsOnEscape = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      setNotifOpen(false);
      setUsersOpen(false);
      if (leadQueueMounted) closeLeadQueue();
    };

    document.addEventListener("keydown", closePanelsOnEscape);
    return () => document.removeEventListener("keydown", closePanelsOnEscape);
  }, [closeLeadQueue, leadQueueMounted, notifOpen, usersOpen]);

  useEffect(() => {
    let cancelled = false;

    function load() {
      if (cancelled || notificationsLocked) return;
      if (isPatientPortal) {
        void fetchUnreadNotificationCount().then((count) => {
          if (!cancelled) setUnread(count);
        });
        return;
      }
      void fetchTopbarPresence().then((presence) => {
        if (cancelled) return;
        setUnread(presence.unreadCount);
        setOnlineUsers(presence.onlineUsers);
      });
    }

    load();
    const timer = window.setInterval(() => {
      load();
    }, 20_000);

    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [isPatientPortal, notificationsLocked]);

  useDebouncedRealtimeSubscription(TOPBAR_REALTIME_EVENTS, (_event, events) => {
    if (events.some((event) => event.type.startsWith("announcement."))) {
      clearApiCache("/announcements/active");
      // A new or changed announcement arrives live: bell count and banner.
      loadAnnouncements();
    }
    if (events.every((event) => event.type.startsWith("announcement."))) return;
    if (notificationsLocked) return;

    clearApiCache("/notifications");
    clearApiCache("/notifications/unread-count");
    if (isPatientPortal) {
      void fetchUnreadNotificationCount().then(setUnread);
      return;
    }
    void fetchTopbarPresence().then((presence) => {
      setUnread(presence.unreadCount);
      setOnlineUsers(presence.onlineUsers);
    });
  }, 150);

  const selectPatientPortalLang = (next: PortalLang) => {
    setPortalLang(next);
    if (user && user.preferred_language !== next) {
      void persistPortalLanguage(next)
        .then(() => {
          clearApiCache();
          return refreshUser();
        })
        .catch(() => undefined);
    }
  };

  const toggleLang = () => {
    const next = lang === "de" ? "ru" : "de";
    setLang(next);
    // A language saved on the profile wins at the next sign-in or reload, so
    // the switch saves it there too, as the account page does (release QA B
    // S3-1). Without a saved language the local choice already persists.
    if (user?.preferred_language && user.preferred_language !== next) {
      void apiFetch("/me/profile", {
        method: "PUT",
        body: JSON.stringify({ preferred_language: next }),
      })
        .then(() => {
          clearApiCache();
          return refreshUser();
        })
        .catch(() => undefined);
    }
  };

  const closeTopbarPanels = useCallback(() => {
    setNotifOpen(false);
    setUsersOpen(false);
    setReleaseOpen(false);
    setAppearanceOpen(false);
    setRealtimeOpen(false);
    if (leadQueueMounted) closeLeadQueue();
  }, [closeLeadQueue, leadQueueMounted]);

  const handleToggleNav = useCallback(() => {
    if (compactViewport && navCollapsed) {
      closeTopbarPanels();
    }
    toggleNav();
  }, [closeTopbarPanels, compactViewport, navCollapsed, toggleNav]);

  const realtimeLabel = realtimeStatusLabel(
    realtimeConnection.status,
    realtimeConnection.attempt,
    t,
  );
  const realtimeTone = realtimeStatusTone(realtimeConnection.status);
  const appearanceMenuText = APPEARANCE_MENU_TEXT[lang];
  const releaseTitle = buildReleaseDialogTitle(lang);

  return (
    <>
      <header
        className={cn(
          "relative z-30 flex shrink-0 items-center justify-between border-b border-border bg-card pt-[var(--safe-area-top)] pl-[max(0.5rem,var(--safe-area-left))] pr-[max(0.5rem,var(--safe-area-right))] sm:pl-[max(0.75rem,var(--safe-area-left))] sm:pr-[max(0.75rem,var(--safe-area-right))]",
          isPatientPortal
            ? "min-h-[calc(3.5rem+var(--safe-area-top))] lg:min-h-[calc(3rem+var(--safe-area-top))]"
            : "min-h-[calc(3.25rem+var(--safe-area-top))] lg:min-h-[calc(3rem+var(--safe-area-top))] pointer-coarse:min-h-[calc(3.5rem+var(--safe-area-top))]",
        )}
      >
        <div className="flex min-w-0 items-center gap-1 xl:shrink-0">
          {isPatientPortal ? (
            // Patients and leads on a phone: a labelled menu button; the bare
            // panel icon was not obvious (owner 2026-10-27). Wide screens keep the icon.
            <button
              type="button"
              onClick={handleToggleNav}
              title={leadShell?.toggleSidebar ?? portalShellCopy.toggleSidebar}
              aria-label={leadShell?.toggleSidebar ?? portalShellCopy.toggleSidebar}
              aria-expanded={compactViewport ? !navCollapsed : undefined}
              data-testid="portal-menu-button"
              className="flex h-11 min-w-11 items-center gap-1.5 rounded-lg border border-border/70 px-3 text-sm font-medium text-foreground transition-colors hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring motion-reduce:transition-none lg:size-8 lg:min-w-0 lg:justify-center lg:border-transparent lg:px-0 lg:text-muted-foreground pointer-coarse:h-11 pointer-coarse:min-w-11"
            >
              <Menu aria-hidden="true" className="size-[18px] lg:hidden" />
              <PanelLeft aria-hidden="true" className="hidden size-[17px] lg:block" />
              <span className="lg:sr-only">{leadShell?.menu ?? portalShellCopy.menu}</span>
            </button>
          ) : (
            <TopbarIconButton
              onClick={handleToggleNav}
              title={leadShell?.toggleSidebar ?? t.ui_toggle_sidebar}
              testId="portal-menu-button"
              ariaExpanded={compactViewport ? !navCollapsed : undefined}
            >
              <Menu aria-hidden="true" className="size-[18px] lg:hidden" />
              <PanelLeft aria-hidden="true" className="hidden size-[17px] lg:block" />
            </TopbarIconButton>
          )}
          <div aria-hidden="true" className="mx-1 hidden h-4 w-px bg-border sm:block" />
          <div className="flex min-w-0 items-center gap-2 px-1 sm:px-2">
            {/* "CONSOLE" is the staff workspace; patients see their portal. */}
            <span className="sr-only">
              {isPatientPortal ? `GMED ${portalName}` : t.app_name}
            </span>
            <GmedWordmark
              className={cn(
                "w-auto shrink-0 text-foreground",
                isPatientPortal ? "h-6" : "h-5 sm:h-6",
              )}
            />
            <span
              aria-hidden="true"
              className="hidden self-end truncate text-[12px] font-semibold leading-none tracking-normal text-foreground sm:inline"
            >
              {isPatientPortal ? portalName : "CONSOLE"}
            </span>
          </div>
        </div>

        {/* Page title + primary actions portal here from PageHeader (lg+). From xl
            it keeps the readable title PageHeader plans for (120 px + 34 px
            chrome): the online avatars give way first, then the call panel. */}
        <div
          id="topbar-page-slot"
          className="ml-8 mr-3 hidden min-w-0 flex-1 items-center lg:flex sm:ml-12 sm:mr-5 xl:min-w-[154px]"
        />

        <div className="flex shrink-0 items-center gap-0.5 sm:gap-1.5 lg:gap-2 xl:min-w-0 xl:shrink [&>*:not([data-topbar-gives-way])]:shrink-0">
          {/* A running call stays here while the person moves through the app. */}
          <VideoCallHeaderPanel />

          {!isPatientPortal ? (
            <BuildReleaseWidget
              open={releaseOpen && !navDrawerOpen}
              onOpenChange={setReleaseOpen}
              triggerClassName="hidden sm:flex"
              onOpen={() => {
                setNotifOpen(false);
                setUsersOpen(false);
                setAppearanceOpen(false);
                setRealtimeOpen(false);
                if (leadQueueMounted) closeLeadQueue();
              }}
            />
          ) : null}

          {!isPatientPortal ? (
            <RealtimeConnectionIndicator
              status={realtimeConnection.status}
              attempt={realtimeConnection.attempt}
              translations={t}
              open={realtimeOpen && !navDrawerOpen}
              onOpenChange={(nextOpen) => {
                if (nextOpen) {
                  setNotifOpen(false);
                  setUsersOpen(false);
                  setReleaseOpen(false);
                  setAppearanceOpen(false);
                  if (leadQueueMounted) closeLeadQueue();
                }
                setRealtimeOpen(nextOpen);
              }}
              className="hidden sm:inline-flex"
            />
          ) : null}

          {/* Online users avatars; below lg they live in the "more" menu. In a full
              bar (from xl) they give way, clipped, so the page
              title keeps its room. */}
          {!isPatientPortal && onlineUsersWithSelf.length > 0 && (
            <div data-topbar-gives-way className="hidden min-w-0 overflow-hidden lg:flex">
              <OnlineAvatars
                users={onlineUsersWithSelf}
                onToggle={() => {
                  const next = !usersOpen;
                  closeTopbarPanels();
                  setUsersOpen(next);
                }}
              />
            </div>
          )}

          {/* Global search, also on phones: Ctrl+K alone hid it (QA 2026-11-12, B S3-5). */}
          {!isPatientPortal && user ? (
            <TopbarIconButton
              onClick={() => {
                closeTopbarPanels();
                openCommandPalette();
              }}
              title={`${t.common_search} (${lang === "de" ? "Strg" : "Ctrl"}+K)`}
            >
              <Search aria-hidden="true" className="size-[18px] lg:size-[17px]" />
            </TopbarIconButton>
          ) : null}

          {!isPatientPortal && user ? (
            <PortalRequestsHeaderPill role={user.role} lang={lang} />
          ) : null}

          {!isPatientPortal && user ? (
            <BirthdaysHeaderPill user={user} lang={lang} />
          ) : null}

          {showLeadShortcut ? (
            <TopbarIconButton
              onClick={() => {
                setNotifOpen(false);
                setUsersOpen(false);
                setReleaseOpen(false);
                setAppearanceOpen(false);
                setRealtimeOpen(false);
                if (newLeads <= 0) {
                  navigate("/leads");
                  return;
                }
                if (leadQueueMounted && leadQueueOpen) {
                  closeLeadQueue();
                  return;
                }
                showLeadQueue();
              }}
              title={leadShortcutTitle}
            >
              {leadShortcutBusy ? (
                <LoaderCircle aria-hidden="true" className="size-[18px] animate-spin motion-reduce:animate-none lg:size-[17px]" />
              ) : (
                <UserRoundPlus aria-hidden="true" className="size-[18px] lg:size-[17px]" />
              )}
              {newLeads > 0 ? (
                <span className="absolute right-1 top-1 flex h-[16px] min-w-[16px] items-center justify-center rounded-full bg-[var(--badge,var(--brand))] px-1 text-[10px] font-semibold text-[var(--badge-foreground,#fff)] lg:right-0.5 lg:top-0.5 pointer-coarse:right-1 pointer-coarse:top-1">
                  {newLeads > 99 ? "99+" : newLeads}
                </span>
              ) : null}
            </TopbarIconButton>
          ) : null}

          {/* Notifications */}
          {notificationsLocked ? null : (
            <TopbarIconButton
              portalTouch={isPatientPortal}
              onClick={() => {
                const next = !notifOpen;
                closeTopbarPanels();
                setNotifOpen(next);
              }}
              title={isPatientPortal ? portalShellCopy.notifications : t.topbar_notifications}
            >
              <Bell aria-hidden="true" className="size-[18px] lg:size-[17px]" />
              {bellCount > 0 && (
                <span className="absolute top-1.5 right-1.5 flex h-[16px] min-w-[16px] items-center justify-center rounded-full bg-[var(--badge,var(--brand))] px-1 text-[10px] font-semibold text-[var(--badge-foreground,#fff)] lg:top-0.5 lg:right-0.5 pointer-coarse:top-1.5 pointer-coarse:right-1.5">
                  {bellCount > 99 ? "99+" : bellCount}
                </span>
              )}
            </TopbarIconButton>
          )}

          {user ? (
            <AppearanceMenu
              portalTouch={isPatientPortal}
              open={appearanceOpen && !navDrawerOpen}
              onOpenChange={setAppearanceOpen}
              triggerClassName={isPatientPortal ? undefined : "hidden sm:inline-flex"}
              onOpen={() => {
                setNotifOpen(false);
                setUsersOpen(false);
                setReleaseOpen(false);
                setRealtimeOpen(false);
                if (leadQueueMounted) closeLeadQueue();
              }}
            />
          ) : null}

          {/* Lang; patients switch across DE/RU/EN/ES directly, staff keep DE/RU
              (and below lg reach it through the "more" menu). The lead cabinet has
              its own four-language switch (owner 2026-10-23). */}
          {leadCabinet ? null : isPatientPortal ? (
            <div
              role="group"
              aria-label={portalShellCopy.languageSwitcher}
              data-testid="portal-language-switcher"
              className="inline-flex items-center rounded-lg border border-border/70 bg-muted/40 p-0.5"
            >
              {PORTAL_LANGUAGES.map((code) => {
                const active = portalLang === code;
                const info = PORTAL_LANGUAGE_LABELS[code];
                return (
                  <button
                    key={code}
                    type="button"
                    aria-pressed={active}
                    aria-label={info.native}
                    title={info.native}
                    data-testid={`portal-lang-${code}`}
                    onClick={() => selectPatientPortalLang(code)}
                    className={cn(
                      "inline-flex min-h-9 cursor-pointer items-center justify-center rounded-md px-1.5 font-mono text-[11px] font-semibold transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring sm:h-7 sm:min-h-0 sm:px-2 pointer-coarse:min-h-10",
                      active
                        ? "bg-card text-foreground shadow-xs ring-1 ring-border/70"
                        : "text-muted-foreground hover:text-foreground",
                    )}
                  >
                    {info.short}
                  </button>
                );
              })}
            </div>
          ) : (
            <button
              type="button"
              onClick={toggleLang}
              title={t.topbar_language_toggle}
              aria-label={t.topbar_language_toggle}
              className="hidden h-8 items-center justify-center gap-1.5 rounded-lg px-2 text-[12px] text-muted-foreground transition-colors hover:bg-muted hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring motion-reduce:transition-none sm:px-2.5 lg:flex pointer-coarse:min-h-11"
            >
              <Globe aria-hidden="true" className="size-4 lg:size-3.5" />
              {t.common_lang_native}
            </button>
          )}

          {/* Staff top bar on phones and tablets: secondary controls move into
              this overflow menu so Search, Leads, Notifications and More fit
              comfortably even on 320-360 px viewports with touch-safe targets. */}
          {!isPatientPortal ? (
            <div className="flex lg:hidden">
              <OverflowMenu
                label={t.topbar_more}
                triggerClassName="relative size-10 sm:size-10 pointer-coarse:size-11 border-0 bg-transparent px-0 text-muted-foreground hover:text-foreground [&_svg]:size-[18px]"
                triggerContent={
                  <>
                    <MoreHorizontal aria-hidden="true" />
                    {realtimeConnection.status !== "connected" ? (
                      <span
                        aria-hidden="true"
                        className={cn(
                          "absolute right-2 top-2 size-2 rounded-full border border-background sm:hidden",
                          realtimeTone,
                        )}
                      />
                    ) : null}
                  </>
                }
                items={[
                  ...(onlineUsersWithSelf.length > 0
                    ? [{
                        key: "online-users",
                        label: t.topbar_online_users,
                        icon: <Users aria-hidden="true" />,
                        detail: onlineUsersWithSelf.length,
                        onSelect: () => {
                          closeTopbarPanels();
                          setUsersOpen(true);
                        },
                      }]
                    : []),
                  ...(user
                    ? [{
                        key: "appearance",
                        label: appearanceMenuText.title,
                        icon: <Palette aria-hidden="true" />,
                        detail: theme.name,
                        className: "sm:hidden",
                        onSelect: () => {
                          closeTopbarPanels();
                          navigate("/account?section=appearance");
                        },
                      }]
                    : []),
                  {
                    key: "build-release",
                    label: releaseTitle,
                    icon: <Info aria-hidden="true" />,
                    detail: BUILD_RELEASE_CHANNEL_LABEL,
                    className: "sm:hidden",
                    onSelect: () => {
                      closeTopbarPanels();
                      setReleaseOpen(true);
                    },
                  },
                  {
                    key: "realtime-status",
                    label: realtimeLabel,
                    icon: (
                      <span
                        aria-hidden="true"
                        className={cn("inline-block size-2.5 shrink-0 rounded-full", realtimeTone)}
                      />
                    ),
                    className: "sm:hidden",
                  },
                  {
                    key: "language",
                    label: t.topbar_language_toggle,
                    icon: <Globe aria-hidden="true" />,
                    detail: t.common_lang_native,
                    onSelect: toggleLang,
                  },
                ]}
              />
            </div>
          ) : null}
        </div>
      </header>

      {bannerItems.length > 0 ? (
        <div data-testid="announcement-banner" className="shrink-0 border-b border-border">
          {bannerItems.map((announcement) => (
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
                  onClick={() => dismissBannerAnnouncement(announcement.id)}
                  disabled={bannerDismissingId === announcement.id}
                  title={t.common_dismiss}
                  aria-label={`${t.common_dismiss}: ${announcement.title}`}
                >
                  <X aria-hidden="true" className="size-4 sm:size-3.5" />
                </button>
              ) : null}
            </div>
          ))}
        </div>
      ) : null}

      {/* New leads queue panel */}
      {showLeadShortcut && leadQueueMounted && !navDrawerOpen ? (
        <div data-overlay-escape-panel="" className="contents">
          <button
            type="button"
            aria-label={t.common_close}
            className="fixed inset-0 z-40 cursor-default touch-none border-0 bg-transparent p-0"
            onClick={closeLeadQueue}
          />
          <div
            role="dialog"
            aria-label={leadQueueCopy.title}
            data-origin="top-right"
            className={cn(
              "t-dropdown fixed left-[max(0.75rem,var(--safe-area-left))] right-[max(0.75rem,var(--safe-area-right))] top-[calc(3.5rem+var(--safe-area-top))] z-40 flex max-h-[calc(var(--vvh,100dvh)-4.5rem-var(--safe-area-top)-var(--safe-area-bottom))] flex-col overflow-hidden rounded-xl border border-border bg-background shadow-xl sm:left-auto sm:right-[max(1rem,var(--safe-area-right))] sm:top-[calc(3.5rem+var(--safe-area-top))] sm:w-[min(22rem,calc(100vw-2rem-var(--safe-area-left)-var(--safe-area-right)))]",
              leadQueueOpen && "is-open",
              leadQueueClosing && "is-closing",
            )}
          >
            <div className="flex shrink-0 items-center justify-between border-b border-border px-4 py-3">
              <div>
                <p className="text-sm font-semibold">{leadQueueCopy.title}</p>
                <p className="text-[11px] text-muted-foreground">{leadQueueCopy.choose}</p>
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
                  closeLeadQueue();
                  openLead(lead.id);
                }}
              >
                {leadQueueCopy.oldest}
                <ChevronRight aria-hidden="true" className="size-4" />
              </button>
            ) : null}

            <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain [-webkit-overflow-scrolling:touch] sm:max-h-72">
              {leadShortcutBusy ? (
                <div className="flex items-center justify-center gap-2 px-4 py-8 text-sm text-muted-foreground">
                  <LoaderCircle aria-hidden="true" className="size-4 animate-spin motion-reduce:animate-none" />
                  {t.common_loading}
                </div>
              ) : leadQueueError ? (
                <p className="px-4 py-8 text-center text-sm text-destructive">
                  {leadQueueCopy.failed}
                </p>
              ) : leadQueue.length === 0 ? (
                <p className="px-4 py-8 text-center text-sm text-muted-foreground">
                  {leadQueueCopy.empty}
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
                        closeLeadQueue();
                        openLead(lead.id);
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
                closeLeadQueue();
                navigate("/leads");
              }}
            >
              {leadQueueCopy.all}
              <ChevronRight aria-hidden="true" className="size-3.5" />
            </button>
          </div>
        </div>
      ) : null}

      {/* Notification panel */}
      {notifOpen && !notificationsLocked && !navDrawerOpen && (
        <div data-overlay-escape-panel="" className="contents">
          <NotificationPanel
            onClose={() => setNotifOpen(false)}
            onUnreadChange={setUnread}
            staffRole={user?.role ?? ""}
            staffCapabilities={user?.capabilities ?? null}
          />
        </div>
      )}

      {/* Users panel */}
      {usersOpen && !navDrawerOpen && (
        <div data-overlay-escape-panel="" className="contents">
          <UsersPanel
            users={onlineUsersWithSelf}
            currentUserId={user?.id}
            onClose={() => setUsersOpen(false)}
          />
        </div>
      )}
    </>
  );
}

/* ── Shared icon button ── */

function TopbarIconButton({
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
  children: React.ReactNode;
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

/* ── Online Avatars ── */

function OnlineAvatars({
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

/* ── Notification Panel ── */

function NotificationPanel({
  onClose,
  onUnreadChange,
  staffRole,
  staffCapabilities,
}: {
  onClose: () => void;
  onUnreadChange: (n: number) => void;
  staffRole: string;
  staffCapabilities: readonly string[] | null;
}) {
  const { localizedNotificationCopy } = useTopbarLabels();
  const navigate = useNavigate();
  const { lang, t } = useLang();
  const [notifs, setNotifs] = useState<Notification[]>([]);
  const [announcements, setAnnouncements] = useState<ActiveAnnouncement[]>([]);
  const [selectedAnnouncement, setSelectedAnnouncement] =
    useState<ActiveAnnouncement | null>(null);
  const [dismissingAnnouncementId, setDismissingAnnouncementId] = useState<
    string | null
  >(null);
  const [announcementActionError, setAnnouncementActionError] = useState(false);
  // Until the first load answers, "no notifications" would be a false claim.
  const [notificationsLoaded, setNotificationsLoaded] = useState(false);

  const loadWorkspace = useCallback(() => {
    fetchNotificationPanelWorkspace()
      .then((workspace) => {
        // A partial or unexpected answer must never take the shell down.
        setNotifs(Array.isArray(workspace.notifications) ? workspace.notifications : []);
        setAnnouncements(Array.isArray(workspace.announcements) ? workspace.announcements : []);
      })
      .catch(() => {})
      .finally(() => setNotificationsLoaded(true));
  }, []);

  useEffect(() => {
    loadWorkspace();
  }, [loadWorkspace]);

  useDebouncedRealtimeSubscription(TOPBAR_REALTIME_EVENTS, (_event, events) => {
    if (events.some((event) => event.type.startsWith("announcement."))) {
      clearApiCache("/announcements/active");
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
      .catch(() => {});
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
        .catch(() => {});
    }
    const href = notificationHrefForRole(entry.item, staffRole);
    if (href) {
      navigate(staffHrefIfAllowed(staffRole, href, staffCapabilities));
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
        aria-label={t.topbar_notifications}
        className="fixed left-[max(0.75rem,var(--safe-area-left))] right-[max(0.75rem,var(--safe-area-right))] top-[calc(3.5rem+var(--safe-area-top))] z-40 flex max-h-[calc(var(--vvh,100dvh)-4.5rem-var(--safe-area-top)-var(--safe-area-bottom))] flex-col overflow-hidden rounded-xl border border-border bg-background shadow-xl animate-in fade-in slide-in-from-top-2 duration-200 motion-reduce:animate-none sm:left-auto sm:right-[max(1rem,var(--safe-area-right))] sm:top-[calc(3.5rem+var(--safe-area-top))] sm:w-[min(24rem,calc(100vw-2rem-var(--safe-area-left)-var(--safe-area-right)))]"
      >
        <div className="flex shrink-0 items-center justify-between gap-2 border-b border-border px-4 py-2.5 sm:py-3">
          <h3 className="text-sm font-semibold">{t.topbar_notifications}</h3>
          <button
            type="button"
            onClick={markAll}
            className="inline-flex min-h-11 items-center rounded-md px-2 text-xs font-medium text-primary hover:bg-muted/60 hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring sm:min-h-0 sm:px-1 pointer-coarse:min-h-11"
          >
            {t.topbar_mark_all_read}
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
              {t.common_loading}
            </div>
          ) : notifs.length === 0 ? (
            <div className="py-10 text-center text-sm text-muted-foreground">
              {t.topbar_no_notifications}
            </div>
          ) : (
            groupNotificationEntries(notifs).map((entry) => {
              const n = entry.item;
              const copy = localizedNotificationCopy(n, lang, staffRole);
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
        {staffRole === "patient" ? (
          <button
            type="button"
            className="flex min-h-11 w-full shrink-0 items-center justify-center gap-1.5 border-t border-border px-4 py-3 text-xs font-medium text-primary transition-colors hover:bg-muted/40 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring sm:min-h-0 pointer-coarse:min-h-11"
            onClick={() => {
              navigate("/notifications");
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

/* ── Users Panel + Chat ── */

type QuickChatSession = ActiveSession & {
  can_chat?: boolean;
};

type QuickChatMessage = ChatMessage & {
  id?: string;
  attachment_filename?: string | null;
  attachment_key?: string | null;
};

function UsersPanel({
  users,
  currentUserId,
  onClose,
}: {
  users: QuickChatSession[];
  currentUserId?: string;
  onClose: () => void;
}) {
  const { t, lang } = useLang();
  const [chatUser, setChatUser] = useState<QuickChatSession | null>(null);
  const [chatMsgs, setChatMsgs] = useState<QuickChatMessage[]>([]);
  const [chatInput, setChatInput] = useState("");
  const [sending, setSending] = useState(false);
  const [chatError, setChatError] = useState<string | null>(null);
  const bodyRef = useRef<HTMLDivElement>(null);
  const requestSeqRef = useRef(0);
  const activePeerIdRef = useRef<string | null>(null);
  const sendingRef = useRef(false);

  useEffect(() => {
    return () => {
      requestSeqRef.current += 1;
      activePeerIdRef.current = null;
    };
  }, []);

  const closeChat = () => {
    requestSeqRef.current += 1;
    activePeerIdRef.current = null;
    sendingRef.current = false;
    setSending(false);
    setChatUser(null);
    setChatMsgs([]);
    setChatInput("");
    setChatError(null);
  };

  const openChat = (u: QuickChatSession) => {
    if (u.can_chat === false) return;
    const peerId = u.user_id;
    const seq = ++requestSeqRef.current;
    activePeerIdRef.current = peerId;
    sendingRef.current = false;
    setSending(false);
    setChatUser(u);
    setChatMsgs([]);
    setChatInput("");
    setChatError(null);
    (fetchTopbarChatMessages(peerId) as Promise<QuickChatMessage[]>)
      .then((msgs) => {
        if (requestSeqRef.current !== seq || activePeerIdRef.current !== peerId) return;
        setChatMsgs(msgs);
      })
      .catch(() => {
        if (requestSeqRef.current !== seq || activePeerIdRef.current !== peerId) return;
        setChatError(t.chat_load_failed);
      });
    markTopbarChatRead(peerId).catch(() => {});
  };

  const sendMsg = async (e: FormEvent) => {
    e.preventDefault();
    if (!chatUser || sendingRef.current || !chatInput.trim()) return;
    const peerId = chatUser.user_id;
    const msg = chatInput;
    sendingRef.current = true;
    setSending(true);
    setChatError(null);
    setChatInput("");
    try {
      await sendTopbarChatMessage(peerId, msg);
    } catch {
      if (activePeerIdRef.current === peerId) {
        setChatInput((current) => current || msg);
        setChatError(t.chat_message_send_failed);
        sendingRef.current = false;
        setSending(false);
      }
      return;
    }
    if (activePeerIdRef.current !== peerId) return;
    sendingRef.current = false;
    setSending(false);
    const seq = ++requestSeqRef.current;
    try {
      const msgs = (await fetchTopbarChatMessages(peerId)) as QuickChatMessage[];
      if (requestSeqRef.current !== seq || activePeerIdRef.current !== peerId) return;
      setChatMsgs(msgs);
    } catch {
      if (requestSeqRef.current !== seq || activePeerIdRef.current !== peerId) return;
      setChatError(t.chat_load_failed);
    }
  };

  useRealtimeSubscription(TOPBAR_REALTIME_EVENTS, (event) => {
    const peerId = activePeerIdRef.current;
    if (!peerId || event.type !== "notification.created") return;
    if (
      event.payload?.entity_type !== "message_peer" ||
      event.payload?.entity_id !== peerId
    ) {
      return;
    }

    const seq = ++requestSeqRef.current;
    clearApiCache(`/messages/${peerId}`);
    (fetchTopbarChatMessages(peerId) as Promise<QuickChatMessage[]>)
      .then((msgs) => {
        if (requestSeqRef.current !== seq || activePeerIdRef.current !== peerId) return;
        setChatMsgs(msgs);
        return markTopbarChatRead(peerId);
      })
      .catch(() => {});
  });

  useEffect(() => {
    bodyRef.current?.scrollTo(0, bodyRef.current.scrollHeight);
  }, [chatMsgs]);

  if (chatUser) {
    return (
      <>
        <button
          type="button"
          aria-label={t.common_cancel}
          className="fixed inset-0 z-40 cursor-default touch-none border-0 bg-transparent p-0"
          onClick={onClose}
        />
        <div
          role="dialog"
          aria-label={chatUser.user_name}
          className="fixed left-[max(0.75rem,var(--safe-area-left))] right-[max(0.75rem,var(--safe-area-right))] top-[calc(3.5rem+var(--safe-area-top))] z-40 flex max-h-[calc(var(--vvh,100dvh)-4.5rem-var(--safe-area-top)-var(--safe-area-bottom))] flex-col overflow-hidden rounded-lg border border-border bg-background shadow-xl animate-in fade-in slide-in-from-top-2 duration-200 motion-reduce:animate-none sm:left-auto sm:right-[max(1rem,var(--safe-area-right))] sm:top-[calc(3.5rem+var(--safe-area-top))] sm:w-[min(24rem,calc(100vw-2rem-var(--safe-area-left)-var(--safe-area-right)))] sm:max-h-[min(30rem,calc(var(--vvh,100dvh)-4.5rem-var(--safe-area-top)-var(--safe-area-bottom)))]"
        >
          {/* Chat header */}
          <div className="flex shrink-0 items-center justify-between gap-2 border-b border-border px-4 py-2.5">
            <div className="flex min-w-0 items-center gap-2">
              <div className="flex size-8 shrink-0 items-center justify-center rounded-full bg-muted text-xs font-medium">
                {initials(chatUser.user_name)}
              </div>
              <div className="min-w-0">
                <p className="truncate text-sm font-semibold">{chatUser.user_name}</p>
                <p className="truncate text-[10px] text-muted-foreground">
                  {roleDisplay(chatUser.role, t)}
                </p>
              </div>
            </div>
            <button
              type="button"
              onClick={closeChat}
              title={t.common_close}
              aria-label={t.common_close}
              className="flex size-10 shrink-0 items-center justify-center rounded-lg text-muted-foreground transition-colors hover:bg-muted hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring motion-reduce:transition-none pointer-coarse:size-11"
            >
              <X aria-hidden="true" className="size-4" />
            </button>
          </div>

          {/* Chat messages */}
          <div ref={bodyRef} className="min-h-0 flex-1 space-y-2 overflow-y-auto overscroll-contain [-webkit-overflow-scrolling:touch] p-4">
            {chatMsgs
              .slice()
              .reverse()
              .map((m, index) => {
                const mine = m.from_user === currentUserId;
                const text = (m.message ?? "").trim();
                const hasAttachment = Boolean(m.attachment_filename || m.attachment_key);
                const attachmentLabel = m.attachment_filename || (lang === "de" ? "Anhang" : "Вложение");
                return (
                  <div
                    key={m.id ?? `${m.from_user}:${m.created_at}:${index}`}
                    className={`flex flex-col ${mine ? "items-end" : "items-start"}`}
                  >
                    <div
                      className={`max-w-[75%] rounded-2xl px-3 py-2 text-sm ${
                        mine
                          ? "bg-foreground text-background"
                          : "bg-muted text-foreground"
                      }`}
                    >
                      {text ? <span>{text}</span> : null}
                      {hasAttachment ? (
                        <span className={cn("inline-flex items-center gap-1 text-xs opacity-80", text && "mt-1 block")}>
                          <Paperclip aria-hidden="true" className="size-3 shrink-0" />
                          <span className="truncate">{attachmentLabel}</span>
                        </span>
                      ) : null}
                    </div>
                    <span className="text-[10px] text-muted-foreground mt-0.5">
                      {compactTime(m.created_at)}
                    </span>
                  </div>
                );
              })}
          </div>

          {chatError ? (
            <p role="alert" className="shrink-0 border-t border-destructive/30 bg-destructive/5 px-3 py-1.5 text-xs text-destructive">
              {chatError}
            </p>
          ) : null}

          {/* Chat input */}
          <form
            onSubmit={(e) => void sendMsg(e)}
            className="flex shrink-0 items-center gap-2 border-t border-border px-3 py-2"
          >
            <input
              type="text"
              name="chat_message"
              autoComplete="off"
              aria-label={t.topbar_message_placeholder}
              value={chatInput}
              onChange={(e) => setChatInput(e.target.value)}
              placeholder={t.topbar_message_placeholder}
              disabled={sending}
              className="h-10 min-w-0 flex-1 rounded-full bg-muted px-4 text-base outline-none placeholder:text-[var(--control-placeholder,var(--muted-foreground))] focus-visible:ring-2 focus-visible:ring-ring disabled:opacity-60 lg:h-9 lg:text-sm pointer-coarse:h-11 pointer-coarse:text-base"
            />
            <button
              type="submit"
              disabled={sending || !chatInput.trim()}
              title={t.chat_send}
              aria-label={t.chat_send}
              className="flex size-10 shrink-0 items-center justify-center rounded-full bg-foreground text-background transition-opacity hover:opacity-80 disabled:cursor-not-allowed disabled:opacity-40 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 pointer-coarse:size-11"
            >
              {sending ? <LoaderCircle aria-hidden="true" className="size-4 animate-spin" /> : <Send aria-hidden="true" className="size-4" />}
            </button>
          </form>
        </div>
      </>
    );
  }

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
        aria-label={t.topbar_online_users}
        className="fixed left-[max(0.75rem,var(--safe-area-left))] right-[max(0.75rem,var(--safe-area-right))] top-[calc(3.5rem+var(--safe-area-top))] z-40 flex max-h-[calc(var(--vvh,100dvh)-4.5rem-var(--safe-area-top)-var(--safe-area-bottom))] flex-col overflow-hidden rounded-lg border border-border bg-background shadow-xl animate-in fade-in slide-in-from-top-2 duration-200 motion-reduce:animate-none sm:left-auto sm:right-[max(1rem,var(--safe-area-right))] sm:top-[calc(3.5rem+var(--safe-area-top))] sm:w-[min(20rem,calc(100vw-2rem-var(--safe-area-left)-var(--safe-area-right)))]"
      >
        <div className="flex shrink-0 items-center justify-between gap-2 border-b border-border px-4 py-2.5">
          <h3 className="text-sm font-semibold">
            {t.topbar_online} ({users.length})
          </h3>
          <button
            type="button"
            onClick={onClose}
            title={t.common_close}
            aria-label={t.common_close}
            className="flex size-10 shrink-0 items-center justify-center rounded-lg text-muted-foreground transition-colors hover:bg-muted hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring motion-reduce:transition-none pointer-coarse:size-11"
          >
            <X aria-hidden="true" className="size-4" />
          </button>
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain [-webkit-overflow-scrolling:touch] sm:max-h-80">
          {users.map((u) => {
            const isCurrentUser = u.user_id === currentUserId;
            const canChat = !isCurrentUser && u.can_chat !== false;
            return (
              <button
                key={u.user_id}
                type="button"
                disabled={!canChat}
                onClick={() => {
                  if (canChat) openChat(u);
                }}
                className={cn(
                  "flex min-h-11 w-full items-center gap-3 px-4 py-2.5 text-left transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring motion-reduce:transition-none",
                  isCurrentUser
                    ? "cursor-default bg-primary/5"
                    : canChat
                      ? "cursor-pointer hover:bg-muted"
                      : "cursor-default opacity-75",
                )}
              >
                <div className="flex size-8 shrink-0 items-center justify-center rounded-full bg-muted text-xs font-medium">
                  {initials(u.user_name)}
                </div>
                <div className="min-w-0 flex-1">
                  <p className="truncate text-sm font-medium">
                    {u.user_name}
                    {isCurrentUser ? (
                      <span className="ml-1.5 font-normal text-primary">· {t.chat_you}</span>
                    ) : null}
                  </p>
                  <p className="text-xs text-muted-foreground">
                    {roleDisplay(u.role, t)}
                  </p>
                </div>
                {canChat ? (
                  <MessageSquare aria-hidden="true" className="size-4 shrink-0 text-primary" />
                ) : null}
              </button>
            );
          })}
        </div>
      </div>
    </>
  );
}
