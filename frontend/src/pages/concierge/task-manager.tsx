import { SectionHeading } from "@/components/ui/section-heading";
import { useEffect, useMemo, useState } from "react";
import {
  CalendarDays,
  ChartNoAxesGantt,
  ChevronLeft,
  ChevronRight,
  Columns3,
  List,
  Pause,
  Search,
} from "lucide-react";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { SelectField } from "@/components/ui/select-field";
import { appDateTimeFormat, formatAppDate, formatAppDateTime } from "@/lib/app-time-zone";
import type { Lang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import { localizeTaskTitle } from "@/lib/task-labels";

import {
  conciergeTaskInterval,
  conciergeTaskWorkload,
  filterConciergeTasks,
  sortConciergeTasks,
  type ConciergeAssignee,
  type ConciergeTask,
  type ConciergeTaskFilters,
  type ConciergeTaskStatus,
} from "./model";
import {
  isSameTaskCalendarMonth,
  isoWeekNumber,
  shiftTaskCalendarFocus,
  taskCalendarDayKey,
  taskCalendarDays,
  taskCalendarWeeks,
  taskOccursOnDay,
  type TaskCalendarScale,
} from "./task-calendar";
import { boardStatuses, earlierCompletedTasks, taskPatients, taskPeople, TASK_STATUSES, taskStatusIcons } from "./task-board-model";
import { TaskCard } from "./task-card";
import { TaskTimeline } from "./task-timeline";
import { TaskWorkflowDialog } from "./task-workflow-dialog";
import { taskWorkflowCounts } from "./task-workflow";

type TaskView = "board" | "list" | "calendar" | "timeline";
type CalendarScale = TaskCalendarScale;

const TIMINGS = ["all", "overdue", "today", "upcoming"] as const;
const NO_FILTERS: ConciergeTaskFilters = {
  query: "", assignee: "all", status: "all", priority: "all", kind: "all", audience: "all", timing: "all", patient: "all", archive: "active",
};

const copy = {
  de: {
    title: "Aufgabenmanager",
    search: "Aufgaben suchen",
    allStatuses: "Alle Status",
    allPriorities: "Alle Prioritäten",
    allKinds: "Aufgaben und Termine",
    allAudiences: "Intern und extern",
    internal: "Intern",
    external: "Extern",
    period: "Zeitraum",
    allTiming: "Alle",
    today: "Heute",
    overdue: "Überfällig",
    upcoming: "Bevorstehend",
    board: "Board",
    list: "Liste",
    calendar: "Kalender",
    day: "Tag",
    week: "Woche",
    month: "Monat",
    open: "Offen",
    in_progress: "In Arbeit",
    on_hold: "Pausiert",
    begins: "Beginn",
    ends: "Ende",
    timeline: "Zeitplan",
    review: "Zur Prüfung",
    completed: "Erledigt",
    cancelled: "Storniert",
    low: "Niedrig",
    normal: "Normal",
    high: "Hoch",
    urgent: "Dringend",
    task: "Aufgabe",
    event: "Termin",
    noTasks: "Nichts gefunden",
    noActiveTasks: "Keine Aufgaben",
    more: "weitere",
    showLess: "Weniger anzeigen",
    activeTasks: "Aktiv",
    archivedTasks: "Archiv",
    allTasks: "Alle",
    team: "Team",
    allTeam: "Alle",
    teamOverdue: "überfällig {count}",
    filters: "Filter",
    allPatients: "Alle Patienten",
    withActiveOrder: "Mit aktivem Auftrag",
    activeOrder: "aktiver Auftrag",
    searchPatient: "Patient suchen",
    reset: "Zurücksetzen",
    showEarlier: "Ältere anzeigen ({count})",
    calendarWeekShort: "KW",
  },
  ru: {
    title: "Менеджер задач",
    search: "Поиск задач",
    allStatuses: "Все статусы",
    allPriorities: "Все приоритеты",
    allKinds: "Задачи и события",
    allAudiences: "Внутренние и внешние",
    internal: "Внутренняя",
    external: "Внешняя",
    period: "Срок",
    allTiming: "Все",
    today: "Сегодня",
    overdue: "Просрочено",
    upcoming: "Предстоящие",
    board: "Доска",
    list: "Список",
    calendar: "Календарь",
    day: "День",
    week: "Неделя",
    month: "Месяц",
    open: "Открыто",
    in_progress: "В работе",
    on_hold: "На паузе",
    begins: "Начало",
    ends: "Окончание",
    timeline: "Таймлайн",
    review: "На проверке",
    completed: "Выполнено",
    cancelled: "Отменено",
    low: "Низкий",
    normal: "Обычный",
    high: "Высокий",
    urgent: "Срочный",
    task: "Задача",
    event: "Событие",
    noTasks: "Ничего не найдено",
    noActiveTasks: "Задач нет",
    more: "ещё",
    showLess: "Свернуть",
    activeTasks: "Активные",
    archivedTasks: "Архив",
    allTasks: "Все",
    team: "Команда",
    allTeam: "Все",
    teamOverdue: "просрочено {count}",
    filters: "Фильтры",
    allPatients: "Все пациенты",
    withActiveOrder: "С активным заказом",
    activeOrder: "активный заказ",
    searchPatient: "Найти пациента",
    reset: "Сбросить",
    showEarlier: "Показать более ранние ({count})",
    calendarWeekShort: "Нед.",
  },
} as const;

function dateKey(date: Date) {
  return taskCalendarDayKey(date);
}

function formatDateTime(value: Date | null) {
  if (!value) return "—";
  return formatAppDateTime(value) || "—";
}

function CalendarTaskButton({ task, lang, onOpen }: { task: ConciergeTask; lang: Lang; onOpen: (task: ConciergeTask) => void }) {
  const labels = copy[lang];
  const { start, end } = conciergeTaskInterval(task);
  const period = `${labels.begins}: ${formatDateTime(start)} · ${labels.ends}: ${formatDateTime(end)}`;
  return <button type="button" className={cn("block w-full rounded border px-1.5 py-1 text-left text-[10px]", task.status === "on_hold" ? "border-dashed border-amber-400 bg-amber-50 text-amber-800" : task.kind === "event" ? "border-transparent bg-violet-100 text-violet-800" : "border-transparent bg-muted text-foreground")} title={`${localizeTaskTitle(task.title, lang)} · ${period} · ${labels[task.status]}`} onClick={() => onOpen(task)}>
    <span className="block truncate font-medium">{task.status === "on_hold" ? <Pause className="mr-1 inline size-3" /> : null}{localizeTaskTitle(task.title, lang)}</span>
    <span className="block truncate">{formatDateTime(start)} — {formatDateTime(end)}</span>
  </button>;
}

export function ConciergeTaskManager({
  tasks,
  refreshing,
  assignees,
  lang,
  now,
  canManageTeam,
  currentUserId,
  updatingTaskId,
  deletingTaskId,
  archivingTaskId,
  canModifyTask,
  canDeleteTask,
  canChangeTaskStatus,
  canAddExpenseToTask,
  availableStatusesForTask,
  onEdit,
  onDelete,
  onArchive,
  onRestore,
  onOpen,
  onExpense,
  onStatusChange,
  onCreateAt,
  initialTiming,
}: {
  tasks: ConciergeTask[];
  refreshing: boolean;
  assignees: ConciergeAssignee[];
  lang: Lang;
  now: Date;
  canManageTeam: boolean;
  currentUserId?: string;
  updatingTaskId: string | null;
  deletingTaskId: string | null;
  archivingTaskId: string | null;
  initialTiming?: ConciergeTaskFilters["timing"];
  canModifyTask: (task: ConciergeTask) => boolean;
  canDeleteTask: (task: ConciergeTask) => boolean;
  canChangeTaskStatus: (task: ConciergeTask) => boolean;
  canAddExpenseToTask: (task: ConciergeTask) => boolean;
  availableStatusesForTask: (task: ConciergeTask) => ConciergeTaskStatus[];
  onEdit: (task: ConciergeTask) => void;
  onDelete: (task: ConciergeTask) => void;
  onArchive: (task: ConciergeTask) => void;
  onRestore: (task: ConciergeTask) => void;
  onOpen: (task: ConciergeTask) => void;
  onExpense: (task: ConciergeTask) => void;
  onStatusChange: (task: ConciergeTask, status: string) => Promise<string | null>;
  onCreateAt?: (date: Date) => void;
}) {
  const labels = copy[lang];
  const [view, setView] = useState<TaskView>("board");
  const [workflowTaskId, setWorkflowTaskId] = useState<string | null>(null);
  const [focusBoardTaskId, setFocusBoardTaskId] = useState<string | null>(null);
  const [calendarScale, setCalendarScale] = useState<CalendarScale>("month");
  const [focusDate, setFocusDate] = useState(() => new Date());
  const [expandedCalendarDays, setExpandedCalendarDays] = useState<Set<string>>(
    () => new Set(),
  );
  const [clock, setClock] = useState(() => Date.now());
  const [earlierShown, setEarlierShown] = useState(false);
  const [filters, setFilters] = useState<ConciergeTaskFilters>(() => ({ ...NO_FILTERS, timing: initialTiming ?? "all" }));
  useEffect(() => {
    if (!initialTiming) return;
    setFilters((current) =>
      current.timing === initialTiming ? current : { ...current, timing: initialTiming },
    );
  }, [initialTiming]);
  const effectiveNow = useMemo(() => new Date(Math.max(now.getTime(), clock)), [clock, now]);
  const earlierCompleted = useMemo(() => earlierCompletedTasks(tasks, filters, effectiveNow), [effectiveNow, filters, tasks]);
  const filtered = useMemo(() => sortConciergeTasks([
    ...filterConciergeTasks(tasks, filters, effectiveNow),
    ...(earlierShown ? earlierCompleted : []),
  ]), [earlierCompleted, earlierShown, effectiveNow, filters, tasks]);
  const timingCounts = useMemo(() => Object.fromEntries(TIMINGS.map((timing) =>
    [timing, filterConciergeTasks(tasks, { ...filters, timing }, effectiveNow).length])), [effectiveNow, filters, tasks]);
  const tasksById = useMemo(() => new Map(tasks.map(task => [task.id, task])), [tasks]);
  const subCounts = useMemo(() => taskWorkflowCounts(tasks), [tasks]);
  useEffect(() => {
    if (!focusBoardTaskId || view !== "board") return;
    const frame = requestAnimationFrame(() => {
      const card = document.querySelector<HTMLElement>(`[data-task-card-id="${CSS.escape(focusBoardTaskId)}"]`);
      if (!card) return;
      card.scrollIntoView({ block: "center", inline: "center" });
      card.focus({ preventScroll: true });
      setFocusBoardTaskId(null);
    });
    return () => cancelAnimationFrame(frame);
  }, [focusBoardTaskId, view]);
  function showOnBoard(task: ConciergeTask) {
    setWorkflowTaskId(null);
    setView("board");
    if (!filtered.some(row => row.id === task.id)) {
      setFilters({ ...NO_FILTERS, status: task.status, archive: task.archived_at ? "archived" : "active" });
    }
    setFocusBoardTaskId(task.id);
  }
  const people = useMemo(() => taskPeople(tasks, assignees), [assignees, tasks]);
  const patients = useMemo(() => taskPatients(tasks), [tasks]);
  const workload = useMemo(() => conciergeTaskWorkload(tasks, assignees, effectiveNow), [assignees, effectiveNow, tasks]);
  const busyWorkload = useMemo(
    () =>
      workload.filter(
        (item) =>
          item.active > 0 || item.today > 0 || item.overdue > 0 || filters.assignee === item.assignee.id,
      ),
    [filters.assignee, workload],
  );
  const days = useMemo(() => taskCalendarDays(calendarScale, focusDate), [calendarScale, focusDate]);
  const calendarWeeks = useMemo(() => taskCalendarWeeks(days), [days]);
  const calendarLocale = lang === "de" ? "de-DE" : "ru-RU";
  const weekdayLabels = useMemo(() => {
    return Array.from({ length: 7 }, (_, index) => appDateTimeFormat(calendarLocale, { weekday: "short" }).format(new Date(Date.UTC(2026, 0, 5 + index, 12))));
  }, [calendarLocale]);
  const columns = boardStatuses(filtered, filters, earlierCompleted.length > 0);
  const hasCustomFilters = filters.archive !== "active" || filters.status !== "all" || filters.priority !== "all"
    || filters.kind !== "all" || filters.audience !== "all" || filters.patient !== "all"
    || Boolean(filters.query.trim()) || filters.assignee !== "all" || filters.timing !== "all";
  const nothingToShow = filtered.length === 0 && earlierCompleted.length === 0;
  const tasksByDay = useMemo(() => {
    const result = new Map<string, ConciergeTask[]>();
    days.forEach((day) => result.set(dateKey(day), filtered.filter((task) => taskOccursOnDay(task, day))));
    return result;
  }, [days, filtered]);

  useEffect(() => {
    const timer = window.setInterval(() => setClock(Date.now()), 60_000);
    return () => window.clearInterval(timer);
  }, []);

  function shiftCalendar(direction: number) {
    setFocusDate(shiftTaskCalendarFocus(focusDate, calendarScale, direction));
  }

  function toggleCalendarDay(key: string) {
    setExpandedCalendarDays((current) => {
      const next = new Set(current);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  }

  const card = (task: ConciergeTask, row = false) => (
    <TaskCard
      key={task.id}
      task={task}
      parentTask={tasksById.get(task.parent_task_id ?? "")}
      subCount={subCounts.get(task.id)}
      lang={lang}
      now={effectiveNow}
      row={row}
      showAssignee={canManageTeam || task.assigned_to !== currentUserId}
      receiptButton={!canManageTeam}
      busy={updatingTaskId === task.id || deletingTaskId === task.id || archivingTaskId === task.id}
      canModify={canModifyTask(task)}
      canDelete={canDeleteTask(task)}
      canChangeStatus={canChangeTaskStatus(task)}
      canAddExpense={canAddExpenseToTask(task)}
      availableStatuses={availableStatusesForTask(task)}
      onOpen={onOpen}
      onEdit={onEdit}
      onDelete={onDelete}
      onArchive={onArchive}
      onRestore={onRestore}
      onExpense={onExpense}
      onStatusChange={onStatusChange}
      onWorkflow={(item) => setWorkflowTaskId(item.id)}
    />
  );
  const earlierToggle = earlierCompleted.length > 0 ? (
    <Button type="button" size="sm" variant="ghost" className="h-8 w-full text-xs text-muted-foreground" aria-expanded={earlierShown} data-testid="task-earlier-completed" onClick={() => setEarlierShown((current) => !current)}>
      {earlierShown ? labels.showLess : labels.showEarlier.replace("{count}", String(earlierCompleted.length))}
    </Button>
  ) : null;

  return (
    <section className="space-y-3" aria-label={labels.title}>
      <div className="relative z-20 space-y-2.5 rounded-lg border border-border/70 bg-card p-2.5">
        <div className="flex flex-wrap items-center gap-2">
          <div className="relative min-w-0 flex-1 basis-40 sm:basis-56 lg:max-w-xs">
            <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
            <Input aria-label={labels.search} className="h-9 rounded-md bg-field pl-8 text-base pointer-coarse:h-11 lg:text-sm" value={filters.query} placeholder={labels.search} onChange={(event) => setFilters((current) => ({ ...current, query: event.target.value }))} />
          </div>
          <div role="group" aria-label={labels.period} className="order-last grid basis-full grid-cols-2 gap-1 sm:order-none sm:flex sm:basis-auto sm:flex-wrap">
            {TIMINGS.map((timing) => (
              <Button key={timing} type="button" size="sm" variant="ghost" data-workspace-tab aria-pressed={filters.timing === timing} data-testid={`task-timing-${timing}`} className="h-9 rounded-md px-2.5 text-xs pointer-coarse:h-11" onClick={() => setFilters((current) => ({ ...current, timing }))}>
                {timing === "all" ? labels.allTiming : labels[timing]}
                {timing === "all" ? null : <span className={cn("tabular-nums text-muted-foreground", timing === "overdue" && timingCounts.overdue > 0 && "font-semibold text-rose-700 dark:text-rose-300")}>{timingCounts[timing]}</span>}
              </Button>
            ))}
          </div>
          <div className="ml-auto flex flex-wrap items-center gap-2">
            {canManageTeam ? (
              <NativeComboboxSelect aria-label={labels.team} className="h-9 w-44 text-xs" value={filters.assignee} onChange={(event) => setFilters((current) => ({ ...current, assignee: event.target.value }))}>
                <option value="all">{`${labels.team}: ${labels.allTeam.toLocaleLowerCase()}`}</option>
                {people.map((person) => <option key={person.id} value={person.id}>{person.name}</option>)}
              </NativeComboboxSelect>
            ) : null}
          </div>
        </div>
        {canManageTeam && busyWorkload.length > 1 ? (
          <div role="group" aria-label={labels.team} className="hidden flex-wrap gap-1 border-t border-border/60 pt-2 md:flex" data-testid="task-team">
            {[null, ...busyWorkload].map((item) => {
              const id = item?.assignee.id ?? "all";
              return (
                <Button key={id} type="button" size="sm" variant="ghost" data-workspace-tab aria-pressed={filters.assignee === id} className="h-8 rounded-md px-2.5 text-xs" onClick={() => setFilters((current) => ({ ...current, assignee: id }))}>
                  <span className="max-w-44 truncate">{item?.assignee.name ?? labels.allTeam}</span>
                  {item ? <span className="tabular-nums text-muted-foreground">{item.active}</span> : null}
                  {item?.overdue ? <span className="text-rose-700 dark:text-rose-300">{labels.teamOverdue.replace("{count}", String(item.overdue))}</span> : null}
                </Button>
              );
            })}
          </div>
        ) : null}
          <div role="group" aria-label={labels.filters} data-testid="task-filters" className="grid grid-cols-1 gap-2 border-t border-border/60 pt-2.5 min-[26rem]:grid-cols-2 lg:grid-cols-3 xl:grid-cols-[repeat(6,minmax(0,1fr))_auto]">
            <NativeComboboxSelect aria-label={labels.allPatients} className="h-9 min-w-0 text-xs" searchPlaceholder={labels.searchPatient} data-testid="task-patient-filter" value={filters.patient} onChange={(event) => setFilters((current) => ({ ...current, patient: event.target.value }))}>
              <option value="all">{labels.allPatients}</option>
              {patients.some((patient) => patient.activeOrder) || filters.patient === "active_order" ? <option value="active_order">{labels.withActiveOrder}</option> : null}
              {patients.map((patient) => <option key={patient.id} value={patient.id}>{patient.activeOrder ? `${patient.name} · ${labels.activeOrder}` : patient.name}</option>)}
            </NativeComboboxSelect>
            <SelectField aria-label={labels.activeTasks} className="h-9 min-w-0 text-xs" value={filters.archive} options={[{ value: "active", label: labels.activeTasks }, { value: "archived", label: labels.archivedTasks }, { value: "all", label: labels.allTasks }]} onValueChange={(archive) => setFilters((current) => ({ ...current, archive: archive as ConciergeTaskFilters["archive"] }))} />
            <SelectField aria-label={labels.allStatuses} className="h-9 min-w-0 text-xs" value={filters.status} options={[{ value: "all", label: labels.allStatuses }, ...TASK_STATUSES.map((status) => ({ value: status, label: labels[status] }))]} onValueChange={(status) => setFilters((current) => ({ ...current, status }))} />
            <SelectField aria-label={labels.allPriorities} className="h-9 min-w-0 text-xs" value={filters.priority} options={[{ value: "all", label: labels.allPriorities }, ...(["low", "normal", "high", "urgent"] as const).map((priority) => ({ value: priority, label: labels[priority] }))]} onValueChange={(priority) => setFilters((current) => ({ ...current, priority }))} />
            <SelectField aria-label={labels.allKinds} className="h-9 min-w-0 text-xs" value={filters.kind} options={[{ value: "all", label: labels.allKinds }, { value: "task", label: labels.task }, { value: "event", label: labels.event }]} onValueChange={(kind) => setFilters((current) => ({ ...current, kind }))} />
            <SelectField aria-label={labels.allAudiences} className="h-9 min-w-0 text-xs" value={filters.audience} options={[{ value: "all", label: labels.allAudiences }, { value: "internal", label: labels.internal }, { value: "external", label: labels.external }]} onValueChange={(audience) => setFilters((current) => ({ ...current, audience }))} />
            <Button type="button" size="sm" variant="ghost" className="h-9 text-xs" disabled={!hasCustomFilters} onClick={() => setFilters(NO_FILTERS)}>{labels.reset}</Button>
          </div>
      </div>

      <div className="grid w-full grid-cols-2 gap-1 sm:flex sm:w-fit">
        {([ ["board", Columns3, labels.board], ["list", List, labels.list], ["calendar", CalendarDays, labels.calendar], ["timeline", ChartNoAxesGantt, labels.timeline] ] as const).map(([value, Icon, label]) => <Button key={value} type="button" size="sm" variant="ghost" data-workspace-tab aria-pressed={view === value} className="h-9 min-w-0 rounded-md px-2 text-xs sm:h-8 sm:px-3" onClick={() => setView(value)}><Icon />{label}</Button>)}
      </div>

      {nothingToShow && view !== "calendar" ? (
        <div className="rounded-lg bg-card px-4 py-8 text-center text-sm text-muted-foreground">
          <p>{hasCustomFilters ? labels.noTasks : labels.noActiveTasks}</p>
          {hasCustomFilters ? <Button type="button" size="sm" variant="outline" className="mt-3" onClick={() => setFilters(NO_FILTERS)}>{labels.reset}</Button> : null}
        </div>
      ) : null}

      {!nothingToShow && view === "board" ? (
        <div className="grid items-start gap-3 md:auto-cols-[minmax(16rem,26rem)] md:grid-flow-col md:justify-start md:overflow-x-auto md:pb-2">
          {columns.map((status) => {
            const rows = filtered.filter((task) => task.status === status);
            return (
              <section key={status} data-testid={`task-column-${status}`} className="min-w-0 rounded-lg border border-foreground/10 bg-accent p-2">
                <div className="mb-2 flex items-center justify-between px-1">
                  <h3><SectionHeading icon={taskStatusIcons[status]}>{labels[status]}</SectionHeading></h3>
                  <span className="text-xs font-semibold tabular-nums text-muted-foreground">{rows.length}</span>
                </div>
                <div className="space-y-2">
                  {rows.map((task) => card(task))}
                  {status === "completed" ? earlierToggle : null}
                </div>
              </section>
            );
          })}
        </div>
      ) : null}

      {!nothingToShow && view === "list" ? <div className="space-y-2">{filtered.map((task) => card(task, true))}{earlierToggle}</div> : null}

      {view === "timeline" ? <TaskTimeline tasks={filtered} lang={lang} now={effectiveNow} onOpen={onOpen} onStatusChange={onStatusChange} availableStatusesForTask={availableStatusesForTask} updatingTaskId={updatingTaskId} /> : null}

      {view === "calendar" ? (
        <div className="rounded-lg bg-card">
          <div className="flex flex-wrap items-center justify-between gap-2 border-b p-3">
            <div className="flex items-center gap-1"><Button type="button" size="icon-sm" variant="ghost" aria-label={lang === "ru" ? "Предыдущий период" : "Vorheriger Zeitraum"} onClick={() => shiftCalendar(-1)}><ChevronLeft /></Button><Button type="button" size="sm" variant="ghost" onClick={() => setFocusDate(new Date())}>{labels.today}</Button><Button type="button" size="icon-sm" variant="ghost" aria-label={lang === "ru" ? "Следующий период" : "Nächster Zeitraum"} onClick={() => shiftCalendar(1)}><ChevronRight /></Button></div>
            <div className="flex items-center gap-2">
              <Badge variant="secondary" className="rounded-md tabular-nums">{labels.calendarWeekShort} {isoWeekNumber(focusDate)}</Badge>
              <h3 className="text-sm font-semibold">{appDateTimeFormat(calendarLocale, { month: "long", year: "numeric" }).format(focusDate)}</h3>
            </div>
            <div className="flex gap-1">{(["day", "week", "month"] as const).map((scale) => <Button key={scale} type="button" size="sm" variant={calendarScale === scale ? "secondary" : "ghost"} className="h-8 text-xs" onClick={() => setCalendarScale(scale)}>{labels[scale]}</Button>)}</div>
          </div>
          <div className="overflow-x-auto overscroll-x-contain [-webkit-overflow-scrolling:touch]">
            {calendarScale === "day" ? (
              <div className="grid grid-cols-1">
                {days.map((day) => {
                  const key = dateKey(day);
                  const rows = tasksByDay.get(key) ?? [];
                  const visibleLimit = 12;
                  const hiddenCount = Math.max(0, rows.length - visibleLimit);
                  const expanded = expandedCalendarDays.has(key);
                  const visibleRows = expanded ? rows : rows.slice(0, visibleLimit);
                  return (
                    <div key={day.toISOString()} className="min-h-28 border-b p-1.5">
                      <button type="button" className={cn("mb-1 inline-flex min-h-9 items-center rounded px-1.5 text-xs font-medium hover:bg-primary/10 pointer-coarse:min-h-11 lg:pointer-fine:min-h-6", dateKey(day) === dateKey(effectiveNow) && "text-primary")} onClick={() => onCreateAt?.(day)}>
                        {`${appDateTimeFormat(calendarLocale, { weekday: "short" }).format(day)}, ${formatAppDate(day)}`}
                      </button>
                      <div className="space-y-1">
                        {visibleRows.map((task) => (
                          <CalendarTaskButton key={task.id} task={task} lang={lang} onOpen={onOpen} />
                        ))}
                        {hiddenCount > 0 ? (
                          <button type="button" className="flex min-h-9 w-full items-center rounded px-1.5 py-1 text-left text-[10px] font-semibold text-primary hover:bg-primary/5 pointer-coarse:min-h-11 lg:pointer-fine:min-h-6" aria-expanded={expanded} onClick={() => toggleCalendarDay(key)}>
                            {expanded ? labels.showLess : `+${hiddenCount} ${labels.more}`}
                          </button>
                        ) : null}
                      </div>
                    </div>
                  );
                })}
              </div>
            ) : (
              <div className="min-w-[760px]">
                <div className="grid grid-cols-[3.5rem_repeat(7,minmax(0,1fr))] border-b bg-muted/25 text-[11px] font-semibold text-muted-foreground">
                  <div className="flex items-center justify-center border-r px-1 py-2">{labels.calendarWeekShort}</div>
                  {weekdayLabels.map((label) => <div key={label} className="border-r px-2 py-2 text-center last:border-r-0">{label}</div>)}
                </div>
                {calendarWeeks.map((week) => (
                  <div key={week[0]?.toISOString()} className="grid grid-cols-[3.5rem_repeat(7,minmax(0,1fr))]">
                    <div className="flex min-h-28 items-start justify-center border-b border-r bg-muted/20 px-1 py-2 text-xs font-semibold tabular-nums text-muted-foreground">
                      {labels.calendarWeekShort} {isoWeekNumber(week[0] ?? focusDate)}
                    </div>
                    {week.map((day) => {
                      const key = dateKey(day);
                      const rows = tasksByDay.get(key) ?? [];
                      const visibleLimit = calendarScale === "month" ? 3 : 12;
                      const hiddenCount = Math.max(0, rows.length - visibleLimit);
                      const expanded = expandedCalendarDays.has(key);
                      const visibleRows = expanded ? rows : rows.slice(0, visibleLimit);
                      const outsideMonth = calendarScale === "month" && !isSameTaskCalendarMonth(day, focusDate);
                      return (
                        <div key={day.toISOString()} className={cn("min-h-28 border-b border-r p-1.5 last:border-r-0", outsideMonth && "bg-muted/30 text-muted-foreground")}>
                          <button type="button" className={cn("mb-1 inline-flex min-h-9 min-w-9 items-center justify-center rounded px-1.5 text-xs font-medium hover:bg-primary/10 pointer-coarse:min-h-11 pointer-coarse:min-w-11 lg:pointer-fine:min-h-6 lg:pointer-fine:min-w-6", dateKey(day) === dateKey(effectiveNow) && "text-primary")} onClick={() => onCreateAt?.(day)}>
                            {appDateTimeFormat(calendarLocale, { day: "2-digit" }).format(day)}
                          </button>
                          <div className="space-y-1">
                            {visibleRows.map((task) => (
                              <CalendarTaskButton key={task.id} task={task} lang={lang} onOpen={onOpen} />
                            ))}
                            {hiddenCount > 0 ? (
                              <button type="button" className="flex min-h-9 w-full items-center rounded px-1.5 py-1 text-left text-[10px] font-semibold text-primary hover:bg-primary/5 pointer-coarse:min-h-11 lg:pointer-fine:min-h-6" aria-expanded={expanded} onClick={() => toggleCalendarDay(key)}>
                                {expanded ? labels.showLess : `+${hiddenCount} ${labels.more}`}
                              </button>
                            ) : null}
                          </div>
                        </div>
                      );
                    })}
                  </div>
                ))}
              </div>
            )}
          </div>
        </div>
      ) : null}
      {workflowTaskId ? <TaskWorkflowDialog key={workflowTaskId} rootId={workflowTaskId} tasks={tasks} lang={lang} busy={refreshing || Boolean(updatingTaskId || deletingTaskId || archivingTaskId)} availableStatusesForTask={availableStatusesForTask} onStatusChange={onStatusChange} onOpen={onOpen} onShowOnBoard={showOnBoard} onClose={() => setWorkflowTaskId(null)} /> : null}
    </section>
  );
}
