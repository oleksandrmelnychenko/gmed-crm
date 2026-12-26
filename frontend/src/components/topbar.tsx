import { lazy, Suspense, useCallback, useEffect, useRef, useState } from "react";
import { useLocation, useNavigate } from "react-router-dom";
import {
  Bell,
  Globe,
  Info,
  LoaderCircle,
  Menu,
  MoreHorizontal,
  Palette,
  PanelLeft,
  Search,
  UserRoundPlus,
  Users,
} from "lucide-react";
import { useAuth } from "@/lib/auth";
import { apiFetch, clearApiCache } from "@/lib/api";
import { useNavState } from "@/lib/nav-state";
import { canAccessStaffRoute, isLeadPortalUser } from "@/lib/staff-route-access";
import { useLeadCabinetLang } from "@/pages/patient-lead/lead-cabinet-language";
import { leadShellText } from "@/pages/patient-lead/lead-shell-text";
import { useNewLeadCounter } from "@/lib/use-nav-counters";
import { useAppearanceTheme } from "@/lib/use-appearance-theme";
import { formatAppDateTime } from "@/lib/app-time-zone";
import { cn } from "@/lib/utils";
import { useLang } from "@/lib/i18n";
import {
  persistPortalLanguage,
  PORTAL_LANGUAGE_LABELS,
  PORTAL_LANGUAGES,
  portalText,
  usePortalLang,
  type PortalLang,
} from "@/lib/portal-i18n";
import { formatCount, type PluralWords } from "@/lib/i18n/plural";
import {
  useDebouncedRealtimeSubscription,
  useRealtimeConnectionStatus,
} from "@/lib/realtime";
import {
  bannerAnnouncements,
  dismissActiveAnnouncement,
  fetchActiveAnnouncements,
  fetchNewLeadQueue,
  fetchTopbarPresence,
  fetchUnreadNotificationCount,
  readSeenAnnouncementIds,
  unseenAnnouncementCount,
  writeSeenAnnouncementIds,
  type ActiveAnnouncement,
  type ActiveSession,
  type NewLeadQueueItem,
} from "@/components/topbar-data";
import { GmedWordmark } from "@/components/gmed-wordmark";
import { BirthdaysHeaderPill } from "@/components/birthdays-header-pill";
import { openCommandPalette } from "@/components/command-palette";
import { PortalRequestsHeaderPill } from "@/components/portal-requests-header-pill";
import { useVideoCall } from "@/components/video-call/video-call-provider";
import type { VideoCallLang } from "@/lib/video-call/texts";
import { OverflowMenu } from "@/components/ui/overflow-menu";

import { AnnouncementBanner } from "./topbar/announcement-banner";
// Opening the bell must not fetch an old JS chunk after a deployment during a call.
import { NotificationPanel } from "./topbar/notification-panel";
import {
  OnlineAvatars,
  RealtimeConnectionIndicator,
  realtimeStatusLabel,
  realtimeStatusTone,
  TOPBAR_REALTIME_EVENTS,
  TopbarIconButton,
} from "./topbar/topbar-shared";

const BuildReleaseWidget = lazy(() =>
  import("@/components/build-release-widget").then((module) => ({
    default: module.BuildReleaseWidget,
  })),
);
const AppearanceMenu = lazy(() =>
  import("@/components/appearance-menu").then((module) => ({
    default: module.AppearanceMenu,
  })),
);
const LeadQueuePopover = lazy(() =>
  import("./topbar/lead-queue-popover").then((module) => ({
    default: module.LeadQueuePopover,
  })),
);
const UsersPanel = lazy(() =>
  import("./topbar/users-panel").then((module) => ({
    default: module.UsersPanel,
  })),
);
const VideoCallHeaderPanel = lazy(() =>
  import("@/components/video-call/video-call-header-panel").then((module) => ({
    default: module.VideoCallHeaderPanel,
  })),
);

const APPEARANCE_MENU_TITLE = {
  ru: "Темы",
  de: "Themes",
  en: "Themes",
  uk: "Теми",
  es: "Temas",
} as const;

const requestedReleaseChannel = import.meta.env.VITE_RELEASE_CHANNEL?.trim().toLowerCase();
const isDevelopmentRelease =
  requestedReleaseChannel === "production" || requestedReleaseChannel === "prod"
    ? false
    : requestedReleaseChannel === "development" || requestedReleaseChannel === "dev"
      ? true
      : !import.meta.env.PROD;
const BUILD_RELEASE_CHANNEL_LABEL = isDevelopmentRelease ? "DEV" : "PROD";
const BUILD_RELEASE_NUMBER =
  import.meta.env.VITE_BUILD_NUMBER?.trim() || (isDevelopmentRelease ? "local" : "unversioned");
const BUILD_RELEASE_TIME = formatAppDateTime(import.meta.env.VITE_BUILD_TIMESTAMP?.trim() || "");

function buildReleaseDialogTitle(lang: "de" | "ru") {
  return lang === "de" ? "Wichtige Neuerungen" : "Главные обновления";
}

const NEW_LEAD_WORDS: PluralWords = {
  ru: ["новый лид", "новых лида", "новых лидов"],
  de: ["neuer Lead", "neue Leads"],
};

export function Topbar() {
  const { user, refreshUser } = useAuth();
  const location = useLocation();
  const navigate = useNavigate();
  const { lang, setLang, t } = useLang();
  const { portalLang, setPortalLang } = usePortalLang();
  const { collapsed: navCollapsed, compactViewport, toggle: toggleNav } = useNavState();
  const { theme } = useAppearanceTheme();
  const realtimeConnection = useRealtimeConnectionStatus();
  const videoCall = useVideoCall();
  const showVideoCallPanel =
    videoCall.enabled &&
    (videoCall.snapshot.phase !== "idle" || videoCall.snapshot.resumable !== null);
  // During a call the bar makes room: first the online avatars, then the build
  // badge, and on a portal phone the theme and the language. The logo stays.
  const releaseTriggerClass = showVideoCallPanel ? "hidden min-[1536px]:flex" : "hidden sm:flex";
  const appearanceTriggerClass = user?.role === "patient" && !showVideoCallPanel ? undefined : "hidden sm:inline-flex";
  const navDrawerOpen = compactViewport && !navCollapsed;
  const [unread, setUnread] = useState(0);
  const [onlineUsers, setOnlineUsers] = useState<ActiveSession[]>([]);
  const isPatientPortal = user?.role === "patient";
  const leadCabinet = isLeadPortalUser(user);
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
  const announcementsLocked = leadCabinet;
  const notificationVideoLang: VideoCallLang = leadCabinet
    ? cabinetLang === "uk"
      ? "ru"
      : cabinetLang
    : isPatientPortal
      ? portalLang
      : lang;
  const notificationsLabel = leadCabinet
    ? cabinetLang === "en"
      ? "Notifications"
      : t.topbar_notifications
    : isPatientPortal
      ? portalShellCopy.notifications
      : t.topbar_notifications;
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

  const [notifOpen, setNotifOpen] = useState(false);
  const [usersOpen, setUsersOpen] = useState(false);
  const [releaseOpen, setReleaseOpen] = useState(false);
  const [releaseActivated, setReleaseActivated] = useState(false);
  const [appearanceOpen, setAppearanceOpen] = useState(false);
  const [appearanceActivated, setAppearanceActivated] = useState(false);
  const [realtimeOpen, setRealtimeOpen] = useState(false);

  const [announcements, setAnnouncements] = useState<ActiveAnnouncement[]>([]);
  const [seenAnnouncementIds, setSeenAnnouncementIds] = useState<string[]>([]);
  const [bannerDismissingId, setBannerDismissingId] = useState<string | null>(null);
  const userId = user?.id;
  useEffect(() => {
    setSeenAnnouncementIds(readSeenAnnouncementIds(userId));
  }, [userId]);
  const loadAnnouncements = useCallback(() => {
    if (announcementsLocked) {
      setAnnouncements([]);
      return;
    }
    void fetchActiveAnnouncements()
      .then((items) => setAnnouncements(Array.isArray(items) ? items : []))
      .catch(() => undefined);
  }, [announcementsLocked]);
  useEffect(() => {
    loadAnnouncements();
    const timer = window.setInterval(loadAnnouncements, 60_000);
    return () => window.clearInterval(timer);
  }, [loadAnnouncements]);
  useEffect(() => {
    if (!notifOpen || announcements.length === 0) return;
    const ids = announcements.map((announcement) => announcement.id);
    if (unseenAnnouncementCount(announcements, seenAnnouncementIds) === 0) return;
    setSeenAnnouncementIds(ids);
    writeSeenAnnouncementIds(userId, ids);
  }, [announcements, notifOpen, seenAnnouncementIds, userId]);
  const bellCount =
    unread + (announcementsLocked ? 0 : unseenAnnouncementCount(announcements, seenAnnouncementIds));
  const bannerItems = announcementsLocked ? [] : bannerAnnouncements(announcements);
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
      if (cancelled) return;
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
  }, [isPatientPortal]);

  useDebouncedRealtimeSubscription(TOPBAR_REALTIME_EVENTS, (_event, events) => {
    if (!announcementsLocked && events.some((event) => event.type.startsWith("announcement."))) {
      clearApiCache("/announcements/active");
      loadAnnouncements();
    }
    if (events.every((event) => event.type.startsWith("announcement."))) return;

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
  const interfaceLang = leadCabinet ? cabinetLang : isPatientPortal ? portalLang : lang;
  const appearanceTitle = APPEARANCE_MENU_TITLE[interfaceLang];
  const releaseTitle = buildReleaseDialogTitle(lang);
  const releaseButtonLabel = lang === "de" ? "Neu" : "Новое";
  const releaseBuildTime =
    BUILD_RELEASE_TIME ||
    (lang === "de" ? "Zeitpunkt nicht verfügbar" : "Время сборки не указано");

  const closePanelsForRelease = () => {
    setNotifOpen(false);
    setUsersOpen(false);
    setAppearanceOpen(false);
    setRealtimeOpen(false);
    if (leadQueueMounted) closeLeadQueue();
  };

  const closePanelsForAppearance = () => {
    setNotifOpen(false);
    setUsersOpen(false);
    setReleaseOpen(false);
    setRealtimeOpen(false);
    if (leadQueueMounted) closeLeadQueue();
  };

  const releaseTriggerFallback = (
    <div className="relative">
      <button
        type="button"
        aria-expanded={releaseOpen && !navDrawerOpen}
        aria-haspopup="dialog"
        aria-label={`${releaseTitle}: ${BUILD_RELEASE_CHANNEL_LABEL}, ${BUILD_RELEASE_NUMBER}, ${releaseBuildTime}`}
        title={`${BUILD_RELEASE_CHANNEL_LABEL} · ${BUILD_RELEASE_NUMBER} · ${releaseBuildTime}`}
        onClick={() => {
          const next = !releaseOpen;
          if (next) {
            closePanelsForRelease();
            setReleaseActivated(true);
          }
          setReleaseOpen(next);
        }}
        className={cn(
          "flex min-h-10 items-center gap-1.5 rounded-md bg-[#111111] px-2.5 font-mono text-[10.5px] font-semibold tracking-[0.02em] text-[#789487] transition-colors hover:bg-black hover:text-[#8fa99c] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 motion-reduce:transition-none lg:h-7 lg:min-h-0 pointer-coarse:min-h-11",
          releaseTriggerClass,
        )}
      >
        <span>{BUILD_RELEASE_CHANNEL_LABEL}</span>
        <span aria-hidden="true" className="hidden text-[#566b62] lg:inline">·</span>
        <span className="hidden xl:inline">{releaseButtonLabel}</span>
        <span className="hidden tracking-normal lg:inline">{releaseBuildTime}</span>
      </button>
    </div>
  );

  const appearanceTriggerFallback = (
    <button
      type="button"
      aria-haspopup="menu"
      aria-expanded={appearanceOpen && !navDrawerOpen}
      aria-label={`${appearanceTitle}: ${theme.name}`}
      title={`${appearanceTitle}: ${theme.name}`}
      onClick={() => {
        const next = !appearanceOpen;
        if (next) {
          closePanelsForAppearance();
          setAppearanceActivated(true);
        }
        setAppearanceOpen(next);
      }}
      onKeyDown={(event) => {
        if (event.key === "ArrowDown") {
          event.preventDefault();
          closePanelsForAppearance();
          setAppearanceActivated(true);
          setAppearanceOpen(true);
        }
      }}
      className={cn(
        isPatientPortal
          ? "inline-flex size-11 shrink-0 items-center justify-center gap-1.5 rounded-lg border-0 bg-transparent px-0 text-xs text-foreground hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring data-popup-open:bg-muted lg:h-8 lg:w-auto lg:px-2 pointer-coarse:size-11 lg:pointer-coarse:h-11 lg:pointer-coarse:w-auto lg:pointer-coarse:px-2.5"
          : "inline-flex size-10 shrink-0 items-center justify-center gap-1.5 rounded-lg border-0 bg-transparent px-0 text-xs text-foreground hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring data-popup-open:bg-muted lg:h-8 lg:w-auto lg:px-2 pointer-coarse:size-11 lg:pointer-coarse:h-11 lg:pointer-coarse:w-auto lg:pointer-coarse:px-2.5",
        appearanceTriggerClass,
      )}
    >
      <Palette aria-hidden="true" className="size-[18px] lg:size-[17px]" />
      <span className="hidden xl:inline">{appearanceTitle}</span>
    </button>
  );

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
        <div className={cn("flex min-w-0 items-center gap-1 xl:shrink-0", showVideoCallPanel && "shrink-0")}>
          {isPatientPortal ? (
            <button
              type="button"
              onClick={handleToggleNav}
              title={leadShell?.toggleSidebar ?? portalShellCopy.toggleSidebar}
              aria-label={leadShell?.toggleSidebar ?? portalShellCopy.toggleSidebar}
              aria-expanded={compactViewport ? !navCollapsed : undefined}
              data-testid="portal-menu-button"
              className="flex size-11 items-center justify-center rounded-lg text-sm font-medium text-foreground transition-colors hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring motion-reduce:transition-none lg:size-8 lg:min-w-0 lg:justify-center lg:border-transparent lg:px-0 lg:text-muted-foreground pointer-coarse:h-11 pointer-coarse:min-w-11"
            >
              <Menu aria-hidden="true" className="size-[18px] lg:hidden" />
              <PanelLeft aria-hidden="true" className="hidden size-[17px] lg:block" />
              <span className="sr-only">{leadShell?.menu ?? portalShellCopy.menu}</span>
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
              className={cn(
                "hidden self-end truncate text-[12px] font-semibold leading-none tracking-normal text-foreground",
                showVideoCallPanel ? "xl:inline" : "sm:inline",
              )}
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
          {showVideoCallPanel ? (
            <Suspense fallback={null}>
              <VideoCallHeaderPanel />
            </Suspense>
          ) : null}

          {!isPatientPortal ? (
            releaseActivated ? (
              <Suspense fallback={releaseTriggerFallback}>
                <BuildReleaseWidget
                  open={releaseOpen && !navDrawerOpen}
                  onOpenChange={setReleaseOpen}
                  triggerClassName={releaseTriggerClass}
                  onOpen={closePanelsForRelease}
                />
              </Suspense>
            ) : (
              releaseTriggerFallback
            )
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
            <div
              data-topbar-gives-way
              className={cn("hidden min-w-0 overflow-hidden", showVideoCallPanel ? "xl:flex" : "lg:flex")}
            >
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

          <TopbarIconButton
            portalTouch={isPatientPortal}
            onClick={() => {
              const next = !notifOpen;
              closeTopbarPanels();
              setNotifOpen(next);
            }}
            testId="topbar-notifications"
            ariaExpanded={notifOpen && !navDrawerOpen}
            title={notificationsLabel}
          >
            <Bell aria-hidden="true" className="size-[18px] lg:size-[17px]" />
            {bellCount > 0 && (
              <span className="absolute top-1.5 right-1.5 flex h-[16px] min-w-[16px] items-center justify-center rounded-full bg-[var(--badge,var(--brand))] px-1 text-[10px] font-semibold text-[var(--badge-foreground,#fff)] lg:top-0.5 lg:right-0.5 pointer-coarse:top-1.5 pointer-coarse:right-1.5">
                {bellCount > 99 ? "99+" : bellCount}
              </span>
            )}
          </TopbarIconButton>

          {user ? (
            appearanceActivated ? (
              <Suspense fallback={appearanceTriggerFallback}>
                <AppearanceMenu
                  portalTouch={isPatientPortal}
                  open={appearanceOpen && !navDrawerOpen}
                  onOpenChange={setAppearanceOpen}
                  triggerClassName={appearanceTriggerClass}
                  onOpen={closePanelsForAppearance}
                />
              </Suspense>
            ) : (
              appearanceTriggerFallback
            )
          ) : null}

          {leadCabinet ? null : isPatientPortal ? (
            <div
              role="group"
              aria-label={portalShellCopy.languageSwitcher}
              data-testid="portal-language-switcher"
              className={cn(
                "items-center rounded-lg border border-border/70 bg-muted/40 p-0.5",
                showVideoCallPanel ? "hidden sm:inline-flex" : "inline-flex",
              )}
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
                      "inline-flex h-7 min-w-7 cursor-pointer items-center justify-center rounded-md px-1.5 font-mono text-[11px] font-semibold transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring sm:h-7 sm:min-h-0 sm:px-2",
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
                        label: appearanceTitle,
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
                    className: showVideoCallPanel ? undefined : "sm:hidden",
                    onSelect: () => {
                      closeTopbarPanels();
                      setReleaseActivated(true);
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

      <AnnouncementBanner
        items={bannerItems}
        dismissingId={bannerDismissingId}
        dismissLabel={t.common_dismiss}
        onDismiss={dismissBannerAnnouncement}
      />

      {showLeadShortcut && leadQueueMounted && !navDrawerOpen ? (
        <Suspense fallback={null}>
          <LeadQueuePopover
            open={leadQueueOpen}
            closing={leadQueueClosing}
            busy={leadShortcutBusy}
            error={leadQueueError}
            newLeads={newLeads}
            leadQueue={leadQueue}
            copy={leadQueueCopy}
            closeLabel={t.common_close}
            loadingLabel={t.common_loading}
            lang={lang}
            onClose={closeLeadQueue}
            onSelectLead={openLead}
            onOpenAllLeads={() => navigate("/leads")}
          />
        </Suspense>
      ) : null}

      {notifOpen && !navDrawerOpen && (
        <div data-overlay-escape-panel="" className="contents">
          <NotificationPanel
            onClose={() => setNotifOpen(false)}
            onUnreadChange={setUnread}
            onOpenHref={(href) => navigate(href)}
            staffRole={user?.role ?? ""}
            staffCapabilities={user?.capabilities ?? null}
            skipAnnouncements={announcementsLocked}
            leadCabinet={leadCabinet}
            videoCallLang={notificationVideoLang}
          />
        </div>
      )}

      {usersOpen && !navDrawerOpen && (
        <div data-overlay-escape-panel="" className="contents">
          <Suspense fallback={null}>
            <UsersPanel
              users={onlineUsersWithSelf}
              currentUserId={user?.id}
              onClose={() => setUsersOpen(false)}
            />
          </Suspense>
        </div>
      )}
    </>
  );
}
