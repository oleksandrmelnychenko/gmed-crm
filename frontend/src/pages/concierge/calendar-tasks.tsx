import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { EventClickInfo, EventDisplayInfo, EventDropInfo, EventInput } from "@fullcalendar/react";
import { Plus } from "lucide-react";

import { WritableScope } from "@/components/read-only-scope";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { apiFetch, clearApiCache } from "@/lib/api";
import { parseBerlinLocalInput } from "@/lib/app-time-zone";
import { useOptionalAuthUser } from "@/lib/auth";
import { hasCapability } from "@/lib/permissions";
import type { PatientSummary } from "@/pages/patients/model/list-model";
import { formatInterpreterMobileAgendaDateLabel } from "@/pages/appointments/model/selectors";
import type { MobileAgendaSection } from "@/pages/appointments/ui/scheduler/interpreter-mobile-agenda";
import { useLang, type Lang } from "@/lib/i18n";
import { localizeTaskTitle } from "@/lib/task-labels";
import { escapeCalendarEventHtml } from "@/pages/appointments/model/calendar-event-content";

import {
  canMoveConciergeTask,
  conciergeTaskAgendaDays,
  conciergeTaskCalendarEvents,
  conciergeTaskIdOfEvent,
  rescheduledTaskFields,
  type ConciergeTaskEventProps,
} from "./calendar-tasks-model";
import {
  assignableConciergeTaskUsers,
  conciergeTaskErrorMessage,
  type ConciergeAssignee,
  type ConciergeProvider,
  type ConciergeTask,
} from "./model";
import { ConciergeTaskDetailDialog } from "./task-detail-dialog";
import {
  ConciergeTaskEventDialog,
  type ConciergeTaskPatientOption,
  type ConciergeTaskProjectOption,
  type SaveConciergeOperationalItemInput,
} from "./task-event-dialog";
import { useTaskRealtimeRefresh } from "./use-task-realtime";

const copy = {
  de: {
    addTask: "Aufgabe hinzufügen",
    saveFailed: "Die Aufgabe konnte nicht gespeichert werden",
    moveFailed: "Die Aufgabe konnte nicht verschoben werden",
    task: "Aufgabe",
    event: "Ereignis",
    open: "Offen",
    in_progress: "In Arbeit",
    on_hold: "Pausiert",
    review: "Zur Prüfung",
    completed: "Erledigt",
  },
  ru: {
    addTask: "Добавить задачу",
    saveFailed: "Не удалось сохранить задачу",
    moveFailed: "Не удалось перенести задачу",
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

type CreateSeed = { date: Date | null; hasTime: boolean; end?: Date | null };
type DateClick = { dateStr: string; allDay: boolean };
type TaskLists = {
  assignees: ConciergeAssignee[];
  patients: ConciergeTaskPatientOption[];
  providers: ConciergeProvider[];
  projects: ConciergeTaskProjectOption[];
};

/**
 * The concierge plans his day on the appointments calendar: his own dated
 * tasks and events sit next to the appointments and open the task card. A
 * click on a free day or hour starts a task there, and he drags a task of his
 * to another day or hour.
 */
export function useConciergeCalendarTasks({
  enabled,
  userId,
  patientId,
  orderId,
  todayDate,
  todayLabel,
  agendaSections,
  agendaRange,
  appointmentEvents,
  onAppointmentClick,
  onAppointmentDrop,
  renderAppointment,
  onError,
}: {
  enabled: boolean;
  userId: string | undefined;
  /** The calendar's own patient and order filters. */
  patientId?: string;
  orderId?: string;
  todayDate: string;
  /** The phone's list of appointments by day; his tasks join it by the clock. */
  agendaSections: MobileAgendaSection[];
  todayLabel: string;
  /** The days the phone list covers; null when its filter leaves no place for tasks. */
  agendaRange: { from?: string | null; to?: string | null } | null;
  appointmentEvents: EventInput[];
  onAppointmentClick: (info: EventClickInfo) => void;
  onAppointmentDrop: (info: EventDropInfo) => void | Promise<void>;
  renderAppointment: (arg: EventDisplayInfo) => { html: string };
  onError: (message: string) => void;
}) {
  const { lang } = useLang();
  const user = useOptionalAuthUser();
  const [tasks, setTasks] = useState<ConciergeTask[]>([]);
  const [version, setVersion] = useState(0);
  const [openTaskId, setOpenTaskId] = useState<string | null>(null);
  const [openWithExpense, setOpenWithExpense] = useState(false);
  const [createSeed, setCreateSeed] = useState<CreateSeed | null>(null);
  const [lists, setLists] = useState<TaskLists | null>(null);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState("");
  const createRequestIdRef = useRef<string | null>(null);
  const active = enabled && Boolean(userId);
  const labels = copy[lang];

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

  // What the task form offers is loaded when he first starts a task here.
  const creating = createSeed !== null;
  useEffect(() => {
    if (!active || !creating || lists || !user) return;
    let cancelled = false;
    const self: ConciergeAssignee = { id: user.id, name: user.name, email: user.email, role: user.role, is_active: true };
    void Promise.all([
      apiFetch<ConciergeAssignee[]>("/concierge-operational-items/assignees", { cacheTtlMs: 30_000 })
        .then((rows) => assignableConciergeTaskUsers(rows, user.id, user.role))
        .catch(() => [self]),
      hasCapability(user, "patients.view")
        ? apiFetch<PatientSummary[]>("/patients?active_only=true", { cacheTtlMs: 30_000 }).catch(() => [])
        : Promise.resolve<PatientSummary[]>([]),
      hasCapability(user, "providers.view")
        ? apiFetch<ConciergeProvider[]>("/providers?active_only=true", { cacheTtlMs: 30_000 }).catch(() => [])
        : Promise.resolve<ConciergeProvider[]>([]),
      apiFetch<(ConciergeTaskProjectOption & { status: string; created_by?: string | null })[]>("/projects", { cacheTtlMs: 30_000 })
        .catch(() => []),
    ]).then(([assignees, patients, providers, projects]) => {
      if (cancelled) return;
      setLists({
        assignees: assignees.some((person) => person.id === self.id) ? assignees : [self, ...assignees],
        patients: patients
          .map((patient) => ({
            id: patient.id,
            name: [patient.first_name, patient.last_name].filter(Boolean).join(" ") || patient.patient_id,
          }))
          .sort((left, right) => left.name.localeCompare(right.name)),
        providers: providers.sort((left, right) => left.name.localeCompare(right.name)),
        projects: projects.filter((project) =>
          !["completed", "cancelled"].includes(project.status) && project.created_by === self.id),
      });
    });
    return () => {
      cancelled = true;
    };
  }, [active, creating, lists, user]);

  const taskEvents = useMemo(
    () => (active && userId ? conciergeTaskCalendarEvents(tasks, userId, { patientId, orderId }) : []),
    [active, orderId, patientId, tasks, userId],
  );
  const events = useMemo(
    () => (taskEvents.length > 0 ? [...appointmentEvents, ...taskEvents] : appointmentEvents),
    [appointmentEvents, taskEvents],
  );

  const mergedAgendaSections = useMemo(() => {
    if (taskEvents.length === 0 || !agendaRange) return agendaSections;
    const first = agendaSections[0]?.date;
    const from = agendaRange.from || (first && first < todayDate ? first : todayDate);
    const to = agendaRange.to || "9999-12-31";
    const byDay = new Map<string, NonNullable<MobileAgendaSection["extras"]>>();
    for (const event of taskEvents) {
      const id = conciergeTaskIdOfEvent(event.id) ?? "";
      if (!id) continue;
      const props = event.extendedProps as ConciergeTaskEventProps;
      const card = (time: string) => (
          <button
            type="button"
            className="flex w-full flex-col gap-1 rounded-xl border border-border/70 bg-card px-3 py-2.5 text-left transition-colors hover:bg-muted/40"
            data-testid="concierge-agenda-task"
            onClick={() => { setOpenWithExpense(false); setOpenTaskId(id); }}
          >
            <span className="font-mono text-xs tabular-nums text-muted-foreground">{time}</span>
            <span className="break-words text-sm font-semibold text-foreground">{localizeTaskTitle(String(event.title ?? ""), lang)}</span>
            {props.patientName || props.location ? (
              <span className="break-words text-xs text-muted-foreground">
                {[props.patientName, props.location].filter(Boolean).join(" · ")}
              </span>
            ) : null}
            <span className="flex flex-wrap gap-1">
              <Badge variant="outline" className="rounded-full text-[10px]">
                {props.taskKind === "event" ? labels.event : labels.task}
              </Badge>
              <Badge variant="outline" className="rounded-full text-[10px]">
                {(labels as Record<string, string>)[props.taskStatus] ?? props.taskStatus}
              </Badge>
            </span>
          </button>
      );
      for (const { day, time } of conciergeTaskAgendaDays(event, from, to)) {
        const rows = byDay.get(day) ?? [];
        rows.push({ key: `task:${id}`, time, node: card(time) });
        byDay.set(day, rows);
      }
    }
    if (byDay.size === 0) return agendaSections;
    const merged = agendaSections.map((section) => {
      const extras = byDay.get(section.date);
      byDay.delete(section.date);
      return extras ? { ...section, extras } : section;
    });
    for (const [date, extras] of byDay) {
      merged.push({
        date,
        label: formatInterpreterMobileAgendaDateLabel(date, todayDate, todayLabel),
        itemCount: 0,
        pendingResponseCount: 0,
        items: [],
        extras,
      });
    }
    return merged.sort((left, right) => left.date.localeCompare(right.date));
  }, [agendaRange, agendaSections, labels, lang, taskEvents, todayDate, todayLabel]);

  const onEventClick = useCallback(
    (info: EventClickInfo) => {
      const taskId = conciergeTaskIdOfEvent(info.event.id);
      if (!taskId) {
        onAppointmentClick(info);
        return;
      }
      info.jsEvent.preventDefault();
      setOpenWithExpense(false);
      setOpenTaskId(taskId);
    },
    [onAppointmentClick],
  );

  const onEventDrop = useCallback(
    async (info: EventDropInfo) => {
      const taskId = conciergeTaskIdOfEvent(info.event.id);
      if (!taskId) {
        await onAppointmentDrop(info);
        return;
      }
      const task = tasks.find((row) => row.id === taskId);
      if (!task || !userId || !canMoveConciergeTask(task, userId)) {
        info.revert();
        return;
      }
      try {
        const saved = await apiFetch<ConciergeTask>(`/concierge-operational-items/${task.id}/update`, {
          method: "POST",
          body: JSON.stringify({ ...rescheduledTaskFields(task, info.delta), expected_updated_at: task.updated_at }),
        });
        clearApiCache("/concierge-operational-items");
        setTasks((current) => current.map((row) => (row.id === saved.id ? saved : row)));
      } catch (error) {
        info.revert();
        onError(conciergeTaskErrorMessage(error, lang, labels.moveFailed));
        refresh();
      }
    },
    [labels.moveFailed, lang, onAppointmentDrop, onError, refresh, tasks, userId],
  );

  const startTask = useCallback((seed: CreateSeed) => {
    createRequestIdRef.current = null;
    setSaveError("");
    setCreateSeed(seed);
  }, []);

  const onDateClick = useCallback(
    (info: DateClick) => {
      // The calendar shows the Berlin clock; the clicked slot is read as such.
      const local = info.allDay ? `${info.dateStr.slice(0, 10)}T09:00` : info.dateStr.slice(0, 16);
      startTask({ date: parseBerlinLocalInput(local), hasTime: true });
    },
    [startTask],
  );

  const startTaskAt = useCallback(
    (date: string, time: string | null | undefined, endTime?: string | null) =>
      startTask({
        date: parseBerlinLocalInput(`${date}T${(time || "09:00").slice(0, 5)}`),
        hasTime: true,
        end: time && endTime ? parseBerlinLocalInput(`${date}T${endTime.slice(0, 5)}`) : null,
      }),
    [startTask],
  );

  const saveTask = useCallback(
    async (input: SaveConciergeOperationalItemInput): Promise<ConciergeTask> => {
      if (saving) throw new Error(labels.saveFailed);
      setSaving(true);
      setSaveError("");
      try {
        // A new task starts open; the form's status is for changing an existing one.
        const fields: Partial<SaveConciergeOperationalItemInput> = { ...input };
        delete fields.status;
        const requestId = createRequestIdRef.current ?? crypto.randomUUID();
        createRequestIdRef.current = requestId;
        const saved = await apiFetch<ConciergeTask>("/concierge-operational-items", {
          method: "POST",
          body: JSON.stringify({ ...fields, request_id: requestId }),
        });
        clearApiCache("/concierge-operational-items");
        setTasks((current) => (current.some((row) => row.id === saved.id) ? current : [...current, saved]));
        return saved;
      } catch (error) {
        setSaveError(conciergeTaskErrorMessage(error, lang, labels.saveFailed));
        throw error;
      } finally {
        setSaving(false);
      }
    },
    [labels.saveFailed, lang, saving],
  );

  const renderEvent = useCallback(
    (arg: EventDisplayInfo) =>
      conciergeTaskIdOfEvent(arg.event.id) ? taskEventHtml(arg, lang) : renderAppointment(arg),
    [lang, renderAppointment],
  );

  const addTaskButton = active ? (
    <WritableScope>
      <div className="mb-2 flex justify-end">
        <Button type="button" className="h-9 rounded-lg px-3.5" data-testid="concierge-calendar-add-task" onClick={() => startTask({ date: null, hasTime: false })}>
          <Plus />{labels.addTask}
        </Button>
      </div>
    </WritableScope>
  ) : null;

  // His own task stays writable on a screen that is otherwise read-only for him.
  const taskDialog = active ? (
    <WritableScope>
      <ConciergeTaskDetailDialog
        taskId={openTaskId}
        lang={lang}
        open={Boolean(openTaskId)}
        openExpenseOnLoad={openWithExpense}
        onOpenChange={(open) => {
          if (!open) setOpenTaskId(null);
        }}
        onChanged={refresh}
      />
      <ConciergeTaskEventDialog
        item={null}
        services={[]}
        showServiceLink={false}
        assignees={lists?.assignees ?? []}
        currentUserId={userId ?? null}
        canAssign={(lists?.assignees.length ?? 0) > 0}
        initialAssigneeId={userId ?? null}
        initialPatientId={patientId ?? null}
        initialDate={createSeed?.date ?? null}
        initialDateHasTime={createSeed?.hasTime ?? false}
        initialEndDate={createSeed?.end ?? null}
        patients={lists?.patients ?? []}
        providers={lists?.providers ?? []}
        projects={lists?.projects ?? []}
        lang={lang}
        open={creating && lists !== null}
        submitting={saving}
        error={saveError}
        onOpenChange={(open) => {
          if (!open) setCreateSeed(null);
        }}
        onSave={saveTask}
        onCreatedWithExpenses={(task) => {
          setOpenWithExpense(true);
          setOpenTaskId(task.id);
        }}
      />
    </WritableScope>
  ) : null;

  return {
    events,
    agendaSections: mergedAgendaSections,
    onEventClick,
    onEventDrop,
    onDateClick: active ? onDateClick : undefined,
    startTaskAt: active ? startTaskAt : undefined,
    renderEvent,
    taskDialog,
    addTaskButton,
  };
}
