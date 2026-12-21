import { useCallback, useEffect, useMemo, useState } from "react";
import type { EventClickInfo, EventDisplayInfo, EventInput } from "@fullcalendar/react";
import { ListTodo } from "lucide-react";

import { WritableScope } from "@/components/read-only-scope";
import { Badge } from "@/components/ui/badge";
import { SectionHeading } from "@/components/ui/section-heading";
import { apiFetch } from "@/lib/api";
import { appDateKey, formatAppDate } from "@/lib/app-time-zone";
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
    myTasks: "Meine Aufgaben",
    task: "Aufgabe",
    event: "Ereignis",
    open: "Offen",
    in_progress: "In Arbeit",
    on_hold: "Pausiert",
    review: "Zur Prüfung",
    completed: "Erledigt",
  },
  ru: {
    myTasks: "Мои задачи",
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
  patientId,
  orderId,
  showList,
  appointmentEvents,
  onAppointmentClick,
  renderAppointment,
}: {
  enabled: boolean;
  userId: string | undefined;
  /** The calendar's own patient and order filters. */
  patientId?: string;
  orderId?: string;
  /** The phone agenda lists appointments only, so his tasks get a list of their own. */
  showList: boolean;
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
      ? [...appointmentEvents, ...conciergeTaskCalendarEvents(tasks, userId, { patientId, orderId })]
      : appointmentEvents),
    [active, appointmentEvents, orderId, patientId, tasks, userId],
  );

  const listRows = useMemo(() => {
    if (!active || !userId || !showList) return [];
    const today = appDateKey();
    return conciergeTaskCalendarEvents(tasks, userId, { patientId, orderId })
      .map((event) => ({
        id: conciergeTaskIdOfEvent(event.id) ?? "",
        title: String(event.title ?? ""),
        start: String(event.start ?? ""),
        props: event.extendedProps as ConciergeTaskEventProps,
      }))
      .filter((row) => row.start.slice(0, 10) >= today)
      .sort((left, right) => left.start.localeCompare(right.start));
  }, [active, orderId, patientId, showList, tasks, userId]);

  const labels = copy[lang];
  const taskList = listRows.length > 0 ? (
    <section className="mt-3 overflow-hidden rounded-xl border border-border/70 bg-card" data-testid="concierge-calendar-task-list">
      <h3 className="border-b border-border/70 px-3 py-2 text-sm font-semibold tracking-tight text-foreground">
        <SectionHeading icon={ListTodo}>{labels.myTasks}</SectionHeading>
      </h3>
      <ul className="divide-y divide-border/60">
        {listRows.map((row) => (
          <li key={row.id}>
            <button
              type="button"
              className="flex w-full flex-col gap-1 px-3 py-2 text-left transition-colors hover:bg-muted/40"
              onClick={() => setOpenTaskId(row.id)}
            >
              <span className="font-mono text-xs tabular-nums text-muted-foreground">
                {formatAppDate(row.start.slice(0, 10))} · {row.start.slice(11, 16)}
              </span>
              <span className="break-words text-sm font-semibold text-foreground">{localizeTaskTitle(row.title, lang)}</span>
              {row.props.patientName || row.props.location ? (
                <span className="break-words text-xs text-muted-foreground">
                  {[row.props.patientName, row.props.location].filter(Boolean).join(" · ")}
                </span>
              ) : null}
              <span className="flex flex-wrap gap-1">
                <Badge variant="outline" className="rounded-full text-[10px]">
                  {row.props.taskKind === "event" ? labels.event : labels.task}
                </Badge>
                <Badge variant="outline" className="rounded-full text-[10px]">
                  {(labels as Record<string, string>)[row.props.taskStatus] ?? row.props.taskStatus}
                </Badge>
              </span>
            </button>
          </li>
        ))}
      </ul>
    </section>
  ) : null;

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

  return { events, onEventClick, renderEvent, taskDialog, taskList };
}
