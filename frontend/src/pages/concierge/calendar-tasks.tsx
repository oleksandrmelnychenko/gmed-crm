import { useCallback, useEffect, useMemo, useState } from "react";
import type { EventClickInfo, EventDisplayInfo, EventInput } from "@fullcalendar/react";

import { WritableScope } from "@/components/read-only-scope";
import { apiFetch } from "@/lib/api";
import { useLang, type Lang } from "@/lib/i18n";
import { localizeTaskTitle } from "@/lib/task-labels";
import { escapeCalendarEventHtml } from "@/pages/appointments/model/calendar-event-content";

import {
  conciergeTaskCalendarEvents,
  conciergeTaskIdOfEvent,
  type ConciergeTaskEventProps,
} from "./calendar-tasks-model";
import type { ConciergeTask } from "./model";
import { ConciergeTaskDetailDialog } from "./task-detail-dialog";
import { useTaskRealtimeRefresh } from "./use-task-realtime";

const copy = {
  de: {
    task: "Aufgabe",
    event: "Ereignis",
    open: "Offen",
    in_progress: "In Arbeit",
    on_hold: "Pausiert",
    review: "Zur Prüfung",
    completed: "Erledigt",
  },
  ru: {
    task: "Задача",
    event: "Событие",
    open: "Открыто",
    in_progress: "В работе",
    on_hold: "На паузе",
    review: "На проверке",
    completed: "Выполнено",
  },
} as const satisfies Record<Lang, Record<string, string>>;

function taskEventHtml(arg: EventDisplayInfo, lang: Lang) {
  const labels = copy[lang];
  const props = arg.event.extendedProps as ConciergeTaskEventProps;
  const isListView = Boolean(arg.view?.type?.startsWith("list"));
  const status = (labels as Record<string, string>)[props.taskStatus] ?? props.taskStatus;
  const secondary = [isListView ? "" : arg.timeText, props.patientName, props.location]
    .filter((value) => value && value.trim())
    .join(" - ");
  const card = [
    `<div class="fc-apt-event-card group relative">`,
    `<div class="fc-apt-event-row-primary">${escapeCalendarEventHtml(localizeTaskTitle(arg.event.title, lang))}</div>`,
    secondary ? `<div class="fc-apt-event-row-secondary">${escapeCalendarEventHtml(secondary)}</div>` : "",
    `<div class="mt-auto flex flex-wrap items-center gap-1 pt-1">`,
    `<div class="fc-apt-event-tag">${escapeCalendarEventHtml(props.taskKind === "event" ? labels.event : labels.task)}</div>`,
    `<div class="fc-apt-event-tag">${escapeCalendarEventHtml(status)}</div>`,
    `</div></div>`,
  ].join("");
  if (!isListView) return { html: card };
  return {
    html: `<div class="fc-apt-event-list-row"><div class="fc-apt-event-list-time">${escapeCalendarEventHtml(arg.timeText)}</div>${card}</div>`,
  };
}

/**
 * The concierge plans his day on the appointments calendar: his own dated
 * tasks and events sit next to the appointments and open the task card.
 */
export function useConciergeCalendarTasks({
  enabled,
  userId,
  appointmentEvents,
  onAppointmentClick,
  renderAppointment,
}: {
  enabled: boolean;
  userId: string | undefined;
  appointmentEvents: EventInput[];
  onAppointmentClick: (info: EventClickInfo) => void;
  renderAppointment: (arg: EventDisplayInfo) => { html: string };
}) {
  const { lang } = useLang();
  const [tasks, setTasks] = useState<ConciergeTask[]>([]);
  const [version, setVersion] = useState(0);
  const [openTaskId, setOpenTaskId] = useState<string | null>(null);
  const active = enabled && Boolean(userId);

  const refresh = useCallback(() => setVersion((current) => current + 1), []);
  useTaskRealtimeRefresh(refresh, { enabled: active });

  useEffect(() => {
    if (!active || !userId) return;
    let cancelled = false;
    void apiFetch<ConciergeTask[]>(
      `/concierge-operational-items?assigned_to=${encodeURIComponent(userId)}`,
      { cacheTtlMs: 10_000, forceFresh: version > 0 },
    )
      .then((rows) => {
        if (!cancelled) setTasks(rows);
      })
      .catch(() => {
        if (!cancelled) setTasks([]);
      });
    return () => {
      cancelled = true;
    };
  }, [active, userId, version]);

  const events = useMemo(
    () => (active && userId
      ? [...appointmentEvents, ...conciergeTaskCalendarEvents(tasks, userId)]
      : appointmentEvents),
    [active, appointmentEvents, tasks, userId],
  );

  const onEventClick = useCallback(
    (info: EventClickInfo) => {
      const taskId = conciergeTaskIdOfEvent(info.event.id);
      if (!taskId) {
        onAppointmentClick(info);
        return;
      }
      info.jsEvent.preventDefault();
      setOpenTaskId(taskId);
    },
    [onAppointmentClick],
  );

  const renderEvent = useCallback(
    (arg: EventDisplayInfo) =>
      conciergeTaskIdOfEvent(arg.event.id) ? taskEventHtml(arg, lang) : renderAppointment(arg),
    [lang, renderAppointment],
  );

  // His own task stays writable on a screen that is otherwise read-only for him.
  const taskDialog = active ? (
    <WritableScope>
    <ConciergeTaskDetailDialog
      taskId={openTaskId}
      lang={lang}
      open={Boolean(openTaskId)}
      onOpenChange={(open) => {
        if (!open) setOpenTaskId(null);
      }}
      onChanged={refresh}
    />
    </WritableScope>
  ) : null;

  return { events, onEventClick, renderEvent, taskDialog };
}
