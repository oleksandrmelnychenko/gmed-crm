import { portalFilterClass } from "@/components/ui/portal-tab-style";
import { useEffect, useMemo, useState } from "react";
import { Bell, CheckCheck, ExternalLink, Inbox, LoaderCircle, Mail, RefreshCw } from "lucide-react";

import {
  fetchUserNotifications,
  markAllNotificationsRead,
  markNotificationRead,
  notificationHrefForRole,
  type Notification,
  useTopbarLabels,
} from "@/components/topbar-data";
import { Button } from "@/components/ui/button";
import { StatusChip } from "@/components/ui/status-chip";
import { PortalDateChip } from "./ui/portal-page-layout";
import {
  Banner,
  CountBadge,
  EmptyCell,
  PageHeader,
  TabLoader,
  TabShell,
  tokens,
} from "@/components/ui-shell";
import { clearApiCache } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { patientEventFamily } from "@/lib/patient-event-notifications";
import { useRealtimeSubscription } from "@/lib/realtime";
import { useStaffNavigate } from "@/lib/use-staff-navigate";
import { cn } from "@/lib/utils";

const PORTAL_NOTIFICATION_EVENTS = [
  "notification.created",
  "notification.read",
  "notification.deleted",
  "notifications.read_all",
  "realtime.resync_required",
] as const;

type ReadFilter = "all" | "unread" | "read";

const COPY = {
  de: {
    title: "Meine Benachrichtigungen",
    unread: "Ungelesen",
    refresh: "Aktualisieren",
    markAll: "Alle als gelesen markieren",
    markAllShort: "Alle gelesen",
    all: "Alle",
    onlyUnread: "Ungelesen",
    onlyRead: "Gelesen",
    filterLabel: "Benachrichtigungen filtern",
    empty: "Für diesen Filter gibt es keine Benachrichtigungen.",
    open: "Öffnen",
    markRead: "Als gelesen markieren",
    read: "Gelesen",
    new: "Neu",
    loadError: "Benachrichtigungen konnten nicht geladen werden.",
    actionError: "Die Benachrichtigung konnte nicht aktualisiert werden.",
  },
  ru: {
    title: "Мои уведомления",
    unread: "Непрочитанные",
    refresh: "Обновить",
    markAll: "Отметить все прочитанными",
    markAllShort: "Все прочитаны",
    all: "Все",
    onlyUnread: "Непрочитанные",
    onlyRead: "Прочитанные",
    filterLabel: "Фильтр уведомлений",
    empty: "Для этого фильтра уведомлений нет.",
    open: "Открыть",
    markRead: "Отметить прочитанным",
    read: "Прочитано",
    new: "Новое",
    loadError: "Не удалось загрузить уведомления.",
    actionError: "Не удалось обновить уведомление.",
  },
} as const;

function notificationCategory(item: Notification, lang: "de" | "ru") {
  const labels: Record<string, [string, string]> = {
    appointment: ["Termin", "Визит"],
    appointment_request: ["Terminanfrage", "Запрос визита"],
    concierge_service: ["Concierge-Service", "Консьерж-сервис"],
    document: ["Dokument", "Документ"],
    translation_request: ["Übersetzung", "Перевод"],
    invoice: ["Rechnung", "Счёт"],
    recommendation: ["Empfehlung", "Рекомендация"],
    service_package: ["Abonnement", "Подписка"],
    patient_service_package: ["Abonnement", "Подписка"],
    privacy_request: ["Datenschutz", "Конфиденциальность"],
    feedback: ["Feedback", "Отзыв"],
    message_peer: ["Nachricht", "Сообщение"],
  };
  // A notice of a new entity type (or none) carries the label of its
  // family: a visit, a service, an invoice.
  const family = patientEventFamily(item);
  const familyType = family === "appointment" ? "appointment" : family === "service" ? "concierge_service" : family === "money" ? "invoice" : "";
  const label = labels[item.entity_type ?? ""] ?? labels[familyType];
  return label ? label[lang === "de" ? 0 : 1] : lang === "de" ? "Portal" : "Портал";
}

export function PatientNotificationsPage() {
  const { localizedNotificationCopy } = useTopbarLabels();
  const { user } = useAuth();
  const { lang } = useLang();
  const { staffGo } = useStaffNavigate();
  const copy = COPY[lang === "de" ? "de" : "ru"];
  const portalLang = lang === "de" ? "de" : "ru";
  const isPatient = user?.role === "patient";
  const [notifications, setNotifications] = useState<Notification[]>([]);
  const [filter, setFilter] = useState<ReadFilter>("all");
  const [loading, setLoading] = useState(true);
  const [refreshing, setRefreshing] = useState(false);
  const [busyId, setBusyId] = useState("");
  const [error, setError] = useState("");
  const [version, setVersion] = useState(0);

  useRealtimeSubscription(PORTAL_NOTIFICATION_EVENTS, () => {
    clearApiCache("/notifications");
    clearApiCache("/notifications/unread-count");
    setVersion((current) => current + 1);
  });

  useEffect(() => {
    let cancelled = false;

    async function load() {
      if (!isPatient) {
        setNotifications([]);
        setLoading(false);
        setRefreshing(false);
        return;
      }
      setRefreshing(!loading);
      setError("");
      try {
        const rows = await fetchUserNotifications({ forceFresh: true });
        if (!cancelled) setNotifications(rows);
      } catch {
        if (!cancelled) setError(copy.loadError);
      } finally {
        if (!cancelled) {
          setLoading(false);
          setRefreshing(false);
        }
      }
    }

    void load();
    return () => {
      cancelled = true;
    };
  }, [copy.loadError, isPatient, version]);

  const unreadCount = useMemo(
    () => notifications.filter((item) => !item.is_read).length,
    [notifications],
  );
  const visibleNotifications = useMemo(
    () => notifications.filter((item) => (
      filter === "all" || (filter === "unread" ? !item.is_read : item.is_read)
    )),
    [filter, notifications],
  );

  async function markOneRead(item: Notification) {
    if (item.is_read) return true;
    setBusyId(item.id);
    setError("");
    try {
      await markNotificationRead(item.id);
      clearApiCache("/notifications");
      clearApiCache("/notifications/unread-count");
      setNotifications((current) => current.map((candidate) => (
        candidate.id === item.id ? { ...candidate, is_read: true } : candidate
      )));
      return true;
    } catch {
      setError(copy.actionError);
      return false;
    } finally {
      setBusyId("");
    }
  }

  async function openNotification(item: Notification) {
    const href = notificationHrefForRole(item, "patient");
    await markOneRead(item);
    if (href) staffGo(href);
  }

  async function markAllRead() {
    if (unreadCount === 0) return;
    setBusyId("all");
    setError("");
    try {
      await markAllNotificationsRead();
      clearApiCache("/notifications");
      clearApiCache("/notifications/unread-count");
      setNotifications((current) => current.map((item) => ({ ...item, is_read: true })));
    } catch {
      setError(copy.actionError);
    } finally {
      setBusyId("");
    }
  }

  if (loading) return <TabLoader />;

  return (
    <TabShell className="mt-0 w-full min-w-0 min-h-0 max-w-none space-y-3">
      <PageHeader
        title={copy.title}
        actions={
          <>
            <span className="self-center max-lg:col-span-2 max-lg:justify-self-start"><CountBadge>{copy.unread}: {unreadCount}</CountBadge></span>
            <Button
              type="button"
              variant="outline"
              className={cn(tokens.control.primaryButton, "min-h-11 sm:min-h-9")}
              disabled={refreshing}
              onClick={() => setVersion((current) => current + 1)}
            >
              {refreshing ? <LoaderCircle className="size-4 animate-spin" /> : <RefreshCw className="size-4" />}
              {copy.refresh}
            </Button>
            <Button
              type="button"
              variant="outline"
              className={cn(tokens.control.primaryButton, "min-h-11 sm:min-h-9")}
              disabled={unreadCount === 0 || busyId === "all"}
              onClick={() => void markAllRead()}
              // A phone shows the short label; the full one stays the button's name (QA 2026-11-10, A-9).
              aria-label={copy.markAll}
              title={copy.markAll}
            >
              {busyId === "all" ? <LoaderCircle className="size-4 animate-spin" /> : <CheckCheck className="size-4" />}
              <span className="sm:hidden">{copy.markAllShort}</span>
              <span className="hidden sm:inline">{copy.markAll}</span>
            </Button>
          </>
        }
      />

      {error ? <Banner tone="error" withIcon>{error}</Banner> : null}

      <section className="space-y-3">
        <div
          className="flex flex-nowrap gap-1 overflow-x-auto overscroll-x-contain rounded-xl border border-border/60 bg-card p-1.5 [-webkit-overflow-scrolling:touch] [scrollbar-width:none] [&::-webkit-scrollbar]:hidden sm:flex-wrap sm:justify-center sm:overflow-visible"
          role="group"
          aria-label={copy.filterLabel}
        >
          {([['all', copy.all], ['unread', copy.onlyUnread], ['read', copy.onlyRead]] as const).map(([value, label]) => (
            <button
              key={value}
              type="button"
              aria-pressed={filter === value}
              onClick={() => setFilter(value)}
              className={cn(portalFilterClass(filter === value), "min-h-11 shrink-0 sm:min-h-9")}
            >
              {value === 'read' ? <CheckCheck className="size-4 shrink-0" aria-hidden="true" /> : value === "unread" ? <Mail className="size-4 shrink-0" aria-hidden="true" /> : <Inbox className="size-4 shrink-0" aria-hidden="true" />}{label}
            </button>
          ))}
        </div>

        {visibleNotifications.length === 0 ? (
          <EmptyCell>{copy.empty}</EmptyCell>
        ) : (
          <div className="grid gap-3 xl:grid-cols-2">
            {visibleNotifications.map((item) => {
              const href = notificationHrefForRole(item, "patient");
              // Server notifications are worded in the portal language.
              const text = localizedNotificationCopy(item, portalLang, "patient");
              return (
                <article
                  key={item.id}
                  className={cn(
                    "min-w-0 rounded-xl border p-3 [overflow-wrap:anywhere]",
                    item.is_read ? "border-border/60 bg-card" : "border-amber-200 bg-card dark:border-amber-900/50",
                  )}
                >
                  <div className="flex items-start gap-3">
                    <span className="mt-0.5 hidden shrink-0 text-foreground sm:inline-flex">
                      <Bell aria-hidden="true" className="size-[22px]" />
                    </span>
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-1.5 sm:gap-2">
                        <Bell aria-hidden="true" className="size-4 shrink-0 text-muted-foreground sm:hidden" />
                        <p className="text-sm font-semibold text-foreground">{text.title}</p>
                        <StatusChip>{notificationCategory(item, portalLang)}</StatusChip>
                        <StatusChip tone={item.is_read ? "neutral" : "warning"}>{item.is_read ? copy.read : copy.new}</StatusChip>
                      </div>
                      {text.body ? <p className="mt-2 text-sm leading-6 text-foreground">{text.body}</p> : null}
                      <div className="mt-2"><PortalDateChip timestamp={item.created_at} /></div>
                    </div>
                  </div>

                  {(!item.is_read || href) ? (
                  <div className="mt-3 flex flex-wrap justify-end gap-2">
                    {!item.is_read ? (
                      <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        className="min-h-11 flex-1 sm:h-8 sm:min-h-0 sm:flex-none"
                        disabled={busyId === item.id}
                        onClick={() => void markOneRead(item)}
                      >
                        {busyId === item.id ? <LoaderCircle className="size-4 animate-spin" /> : <CheckCheck className="size-4" />}
                        {copy.markRead}
                      </Button>
                    ) : null}
                    {href ? (
                      <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        className="min-h-11 flex-1 sm:h-8 sm:min-h-0 sm:flex-none"
                        disabled={busyId === item.id}
                        onClick={() => void openNotification(item)}
                      >
                        <ExternalLink className="size-4" />
                        {copy.open}
                      </Button>
                    ) : null}
                  </div>
                  ) : null}
                </article>
              );
            })}
          </div>
        )}
      </section>
    </TabShell>
  );
}
